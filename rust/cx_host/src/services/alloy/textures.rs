//! The texture registry's owner: one [`TexSlots`] for the process, reached by C# through the calls of
//! `cx_ffi::alloy::textures`.
//!
//! The lock is the C#'s until the decode workers are Rust's: they wait on a monitor of its. Lock order, before and
//! after this moved here: `_lock` (all of [`TexSlots`]), then `_gate` (the work queues), never the other way. Nothing in
//! here takes a lock, waits, calls C# or touches the device, so no third one can come between them.

use core::cell::UnsafeCell;

use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::graphics::tex_slots::TexSlots;

use super::scene::scene;
use crate::platform::sync::LazyGlobal;

/// `Dirty.Texture` of the scene database.
const DIRTY_TEXTURE: u32 = 1 << 5;

/// Lifetime owner of the texture registry.
pub struct TextureState {
    slots: UnsafeCell<TexSlots>,
}

// SAFETY: the slots are reached only through `slots`, whose caller holds the registry's lock.
unsafe impl Sync for TextureState {}

static TEXTURES: LazyGlobal<TextureState> = LazyGlobal::new();

/// The registry's slots, for one call.
///
/// # Safety
/// The caller holds the registry's lock (or is a test with one thread) and no other result of this is alive.
#[allow(clippy::mut_from_ref)]
pub unsafe fn slots() -> &'static mut TexSlots {
    let state = TEXTURES.get_or_init(|| TextureState { slots: UnsafeCell::new(TexSlots::new()) });
    // SAFETY: the caller's.
    let slots = unsafe { &mut *state.slots.get() };
    slots.take_inbox();
    slots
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
