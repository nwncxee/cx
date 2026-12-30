//! The texture registry's owner: one [`TexSlots`] and one budget [`Period`] for the process, reached by C# through the calls
//! of `cx_ffi::alloy::textures`. Its work on its way is [`tex_workers`](super::tex_workers)'.
//!
//! The slots' lock is held for one call at a time, by the game thread or a decode worker, and nothing is asked of C#, the
//! device or the workers' gate while it is.

use cx_core::alloy::db::recipe_class::Diffuse;
use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::graphics::tex_budget::Period;
use cx_core::graphics::tex_slots::shared::{Cell, Shared};
use cx_core::graphics::tex_slots::{TexSlots, slot_of};
use cx_core::graphics::tex_table::STATE_LOADING;

use super::scene::scene;
use crate::platform::sync::LazyGlobal;
use crate::platform::thread::{OsMutex, OsMutexGuard};

/// `Dirty.Texture` of the scene database.
const DIRTY_TEXTURE: u32 = 1 << 5;

/// Lifetime owner of the texture registry.
pub struct TextureState {
    slots: OsMutex<TexSlots>,
    /// What `slots` lends: it never moves, and is read without the lock.
    lent: *const Shared,
    budget: Period,
}

// SAFETY: `lent` is memory of atomics alone, and the slots are behind their lock.
unsafe impl Sync for TextureState {}
// SAFETY: it owns all it points at, and nothing in it is a thread's own.
unsafe impl Send for TextureState {}

static TEXTURES: LazyGlobal<TextureState> = LazyGlobal::new();

fn state() -> &'static TextureState {
    TEXTURES.get_or_init(|| {
        let slots = TexSlots::new();
        TextureState {
            lent: slots.lent(),
            slots: OsMutex::new(slots),
            budget: Period::new(),
        }
    })
}

/// The registry's columns, from any thread and without its lock.
pub fn lent() -> &'static Shared {
    // SAFETY: the slots own it for as long as the process lives, and it is only ever reached by shared reference.
    unsafe { &*state().lent }
}

/// The registry's slots, for one call. A decode worker's may not end a slot's list: the inbox is the game thread's to read.
pub fn slots() -> OsMutexGuard<'static, TexSlots> {
    state().slots.lock()
}

/// What the registry knows of a diffuse, without its lock; nothing of an id whose texture went.
pub fn diffuse(id: u32) -> Diffuse {
    let (c, i) = (lent(), slot_of(id));
    if !c.names(id) {
        return Diffuse::default();
    }
    Diffuse {
        coverage: c.coverage[i].get(),
        blend: c.txi_blend[i].get(),
        decal: c.txi_decal[i].get() != 0,
        bumpy: c.bumpy[i].get() != 0,
        env_map: c.env_map[i].get() != 0,
    }
}

/// Is this texture's image still on its way?
pub fn loading(id: u32) -> bool {
    lent().names(id) && lent().state[slot_of(id)].get() == STATE_LOADING
}

/// The texture budget's current period.
pub fn budget() -> &'static Period {
    &state().budget
}

/// Marks a live part whose texture changed. Game thread, as every caller of what tells the parts is.
pub fn mark_part(part: u32) -> bool {
    let Some(parts) = scene().table(SceneTable::Parts as usize) else { return false };
    // SAFETY: the table lives as long as the process, and the one thread that changes it is in this call.
    unsafe {
        let live = (*parts).live_at(part as usize);
        if live {
            (*parts).mark(part as usize, DIRTY_TEXTURE);
        }
        live
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::tex_slots::shared::Cell;
    use cx_core::graphics::tex_slots::{Image, Place, Sampler, WorkerTxi, slot_of};
    use std::sync::mpsc;

    const LAPS: u32 = if cfg!(miri) { 10 } else { 20_000 };
    const NAMES: u32 = 7;
    const PARTS: u32 = if cfg!(miri) { 3 } else { 16 };
    /// Every so many laps the game thread waits for a worker to file its word. Workers that fell behind catch up there: until
    /// they do, every image they read for is gone.
    const MEET: u32 = if cfg!(miri) { 5 } else { 100 };

    /// The game thread acquires, leaves parts, lands, resets and lets go while two workers file what they read for images that may
    /// be gone by then: the parts all arrive, the columns keep saying what the table does, and no worker's word outlives its image.
    #[test]
    fn workers_and_the_game_thread_share_the_slots() {
        let had = slots().set_aside();
        let (to, from) = mpsc::channel::<(u32, u32, Option<mpsc::Sender<bool>>)>();
        let from = std::sync::Mutex::new(from);
        let mut told = 0;
        std::thread::scope(|s| {
            let worker = || {
                loop {
                    let Ok((id, revision, met)) = from.lock().unwrap().recv() else { return };
                    let mut taken = false;
                    let path = [id as u16; 5];
                    let file = Place { kind: 2, res_type: 3, table: id, offset: 0, stored: 1, plain: 1, path: &path, stamp: 0 };
                    let txi = WorkerTxi { which: 7, sampler: Sampler(3), blend: 2, decal: true };
                    if slots().wants(id, revision) {
                        let got = slots().worker_txi(id, revision, txi, Some(file));
                        assert!(matches!(got, None | Some(Sampler(3))));
                        taken = got.is_some();
                    }
                    if let Some(met) = met {
                        met.send(taken).unwrap();
                    }
                }
            };
            s.spawn(worker);
            s.spawn(worker);
            for lap in 0..LAPS {
                let name = [u16::from(b'a') + (lap % NAMES) as u16];
                let id = slots().acquire(&name, 0, 1, false, 0).id;
                let (i, columns) = (slot_of(id), lent());
                let revision = columns.revision[i].get();
                if lap % MEET == 0 {
                    let (met, meeting) = mpsc::channel();
                    to.send((id, revision, Some(met))).unwrap();
                    assert_eq!(meeting.recv(), Ok(true), "a worker's word for an image still on its way is taken");
                } else {
                    to.send((id, revision, None)).unwrap();
                }
                for part in 1..=PARTS {
                    let n = columns.head.inbox.get();
                    columns.inbox[2 * n as usize].set(id);
                    columns.inbox[2 * n as usize + 1].set(part);
                    columns.head.inbox.set(n + 1);
                }
                let mut tell = |_| {
                    told += 1;
                    true
                };
                if lap % 3 == 0 {
                    slots().reset(i, &mut tell);
                    let t = slots();
                    let words = (t.source_at(i).is_some(), t.sampler_of(i), columns.txi_blend[i].get());
                    assert_eq!(words, (false, Sampler(4), 0), "a worker's word for the image that went");
                }
                let image = Image { name: 1 + lap, handle: 1, bytes: 4, ..Image::default() };
                slots().land(id, &image, &mut tell);
                assert!(slots().agrees(i));
                slots().release(id);
                assert!(slots().forget(&name, 0));
                let mut t = slots();
                assert!(t.source_at(i).is_none() && t.waits_for(i).next().is_none());
                while t.next_grave().is_some() {}
                t.take_dying(&mut [0; 4]);
            }
            drop(to);
        });
        assert_eq!(told, LAPS * PARTS, "a part is told once, at its image's reset or landing");
        slots().put_back(had);
    }
}
