//! The texture registry's owner: one [`TexSlots`], one [`TexWork`] and one budget [`Period`] for the process, reached by
//! C# through the calls of `cx_ffi::alloy::textures` and `cx_ffi::alloy::tex_work`.
//!
//! The locks are the C#'s until the decode workers are Rust's: they wait on a monitor of its. Lock order, before and
//! after this moved here: `_lock` (all of [`TexSlots`]), then `_gate` (all of [`TexWork`]), never the other way. Nothing
//! in here takes a lock, waits, calls C# or touches the device, so no third one can come between them.

use core::cell::UnsafeCell;

use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::graphics::tex_budget::Period;
use cx_core::graphics::tex_slots::TexSlots;
use cx_core::graphics::tex_slots::shared::Shared;
use cx_core::graphics::tex_work::TexWork;

use super::scene::scene;
use crate::platform::sync::LazyGlobal;

/// `Dirty.Texture` of the scene database.
const DIRTY_TEXTURE: u32 = 1 << 5;

/// Lifetime owner of the texture registry.
pub struct TextureState {
    slots: UnsafeCell<TexSlots>,
    /// What `slots` lends: it never moves, and is read without the lock.
    lent: *const Shared,
    work: UnsafeCell<TexWork>,
    budget: Period,
}

// SAFETY: `lent` is memory of atomics alone; the slots are reached only through `slots` and the work only through `work`, whose callers hold the lock of each.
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
            work: UnsafeCell::new(TexWork::new()),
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

/// The work on its way, for one call.
///
/// # Safety
/// The caller holds the gate (or is a test with one thread) and no other result of this is alive.
#[allow(clippy::mut_from_ref)]
pub unsafe fn work() -> &'static mut TexWork {
    // SAFETY: the caller's.
    unsafe { &mut *state().work.get() }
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
