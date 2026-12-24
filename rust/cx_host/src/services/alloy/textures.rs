//! The texture registry's owner: one [`TexSlots`] and one budget [`Period`] for the process, reached by C# through the calls
//! of `cx_ffi::alloy::textures`. Its work on its way is [`tex_workers`](super::tex_workers)'.
//!
//! The slots' lock is the C#'s `_lock`; it comes before the workers' gate, never after. Nothing in here takes a lock, waits,
//! calls C# or touches the device.

use core::cell::UnsafeCell;

use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::graphics::tex_budget::Period;
use cx_core::graphics::tex_slots::TexSlots;
use cx_core::graphics::tex_slots::shared::Shared;

use super::scene::scene;
use crate::platform::sync::LazyGlobal;

/// `Dirty.Texture` of the scene database.
const DIRTY_TEXTURE: u32 = 1 << 5;

/// Lifetime owner of the texture registry.
pub struct TextureState {
    slots: UnsafeCell<TexSlots>,
    /// What `slots` lends: it never moves, and is read without the lock.
    lent: *const Shared,
    budget: Period,
}

// SAFETY: `lent` is memory of atomics alone; the slots are reached only through `slots`, whose callers hold their lock.
unsafe impl Sync for TextureState {}
// SAFETY: it owns all it points at, and nothing in it is a thread's own.
unsafe impl Send for TextureState {}

static TEXTURES: LazyGlobal<TextureState> = LazyGlobal::new();

fn state() -> &'static TextureState {
    TEXTURES.get_or_init(|| {
        let slots = TexSlots::new();
        TextureState {
            lent: slots.lent(),
            slots: UnsafeCell::new(slots),
            budget: Period::new(),
        }
    })
}

/// The registry's columns, from any thread and without its lock.
pub fn lent() -> &'static Shared {
    // SAFETY: the slots own it for as long as the process lives, and it is only ever reached by shared reference.
    unsafe { &*state().lent }
}

/// The registry's slots, for one call.
///
/// # Safety
/// The caller holds the registry's lock (or is a test with one thread) and no other result of this is alive.
#[allow(clippy::mut_from_ref)]
pub unsafe fn slots() -> &'static mut TexSlots {
    // SAFETY: the caller's.
    let slots = unsafe { &mut *state().slots.get() };
    slots.take_inbox();
    slots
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
