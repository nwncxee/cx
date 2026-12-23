//! The frame's uniform arena over the C ABI (`cx_alloy::frame::arena`): opened once per device, then rewound, given
//! back to and staged into by the rules the shim's own appends do not have.
//!
//! **Thread:** every export is the game thread's and answers its refusal on another. None is called per bind: a bind
//! reads the memos out of the head it was lent and calls only when they do not answer -- a pass block its writer
//! staged anew, the frame's first engine block.

use cx_alloy::frame::arena::{ARENAS, ArenaHead};
use cx_alloy::programs::source::on_game_thread;
use cx_vk::Device;
use cx_vk::types::BufferId;

use super::pass::{bytes_in, dev_in};

/// The arena of `dev`, on a buffer made on it and rewound (`ArenaState::open_on`); with a null `dev`, the one of a
/// check's device, on `buffer`. The head stays readable for the life of the process; null when refused, and its
/// `buffer` null when the device had no room for it. Retired by `cxrs_vk_dev_destroy`.
///
/// # Safety
/// `dev` null or alive for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_arena_open(dev: *const Device, buffer: BufferId, align: i32) -> *mut ArenaHead {
    if !on_game_thread() {
        return core::ptr::null_mut();
    }
    if dev.is_null() {
        return ARENAS.lock().open(0, buffer, align);
    }
    match unsafe { dev_in(dev) } {
        Some(d) => ARENAS.lock().open_on(d, align),
        None => core::ptr::null_mut(),
    }
}

/// Everything staged is gone (`ArenaHead::rewind`). `key` is the device's address, or 0. Once a frame.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_arena_rewind(key: usize) {
    if on_game_thread() {
        ARENAS.lock().head(key, ArenaHead::rewind);
    }
}

/// The pass block's offset (`ArenaHead::pass`), or -1.
///
/// # Safety
/// `block` valid for reads of `len` bytes, outside the arena.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_arena_pass(key: usize, block: *const u8, len: usize, stamp: i64, mips: f32, since: i32) -> i32 {
    let Some(b) = (unsafe { bytes_in(block, len) }).filter(|_| on_game_thread()) else { return -1 };
    ARENAS.lock().head(key, |h| h.pass(b, stamp, mips, since)).unwrap_or(-1)
}

/// The engine block's offset (`ArenaHead::engine`), negative when it did not fit.
///
/// # Safety
/// `block` valid for reads of `len` bytes, outside the arena.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_arena_engine(key: usize, block: *const u8, len: usize) -> i32 {
    let Some(b) = (unsafe { bytes_in(block, len) }).filter(|_| on_game_thread()) else { return -1 };
    ARENAS.lock().head(key, |h| h.engine(b)).unwrap_or(-1)
}

/// What was staged from `from` on is never uploaded (`ArenaHead::abandon`). Cold: a pass given up.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_arena_abandon(key: usize, from: i32) {
    if on_game_thread() {
        ARENAS.lock().head(key, |h| h.abandon(from));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_no_arena_answers_is_refused() {
        // a key no test opens
        let key = 0x7711;
        let b = [1u8; 16];
        assert_eq!(unsafe { cxrs_alloy_arena_pass(key, b.as_ptr(), 16, 1, 0.0, 0) }, -1);
        assert_eq!(unsafe { cxrs_alloy_arena_engine(key, b.as_ptr(), 16) }, -1);
        assert_eq!(unsafe { cxrs_alloy_arena_engine(key, core::ptr::null(), 16) }, -1);
        cxrs_alloy_arena_rewind(key);
        cxrs_alloy_arena_abandon(key, 0);
        assert!(unsafe { cxrs_alloy_arena_open(core::ptr::null(), BufferId(1), 24) }.is_null());
        assert!(unsafe { cxrs_alloy_arena_open(1 as *const Device, BufferId(1), 256) }.is_null());
    }
}
