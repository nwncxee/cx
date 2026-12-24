//! The frame's uniform arena over the C ABI (`cx_alloy::frame::arena`): opened once per device, then rewound, given
//! back to and staged into by the rules the shim's own appends do not have.
//!
//! **Thread:** every export is the game thread's and answers its refusal on another. None is called per bind: a bind
//! reads the memos out of the head it was lent and calls only when they do not answer -- a pass block its writer
//! staged anew, the frame's first engine block.

use cx_alloy::device::PassDevice;
use cx_alloy::frame::arena::{ARENAS, ArenaHead};
use cx_alloy::frame::engine::{EngineTerms, STD140_BYTES};
use cx_alloy::programs::source::on_game_thread;
use cx_vk::Device;
use cx_vk::types::BufferId;

use super::pass::{bytes_in, bytes_out, dev_in};
use super::pass_gui::read_in;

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

/// `block` appended (`ArenaHead::stage`): its offset, or -1 (said) when the arena is full. For the lightmap bake's own
/// pass block, once a bake pass, and the checks.
///
/// # Safety
/// `block` null or valid for reads of `len` bytes, outside the arena.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_arena_stage(key: usize, block: *const u8, len: usize) -> i32 {
    let Some(b) = (unsafe { bytes_in(block, len) }).filter(|_| on_game_thread()) else { return -1 };
    ARENAS.lock().head(key, |h| h.stage(b)).unwrap_or(-1)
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

/// The frame's engine block in the arena of `dev` (null for a check's device): `terms` with their noise as a bindless
/// index (`null_index` when it has none), laid out as a stage of this session reads them, staged by the frame's first
/// reader (`ArenaHead::engine`). Its offset, negative when it did not fit.
///
/// # Safety
/// `dev` null or alive for the call; `terms` null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_engine_terms(dev: *const Device, terms: *const EngineTerms, null_index: u32, scalar: u8) -> i32 {
    let Some(mut t) = (unsafe { read_in(terms) }).filter(|_| on_game_thread()) else { return -1 };
    let d = unsafe { dev_in(dev) };
    if d.is_none() && !dev.is_null() {
        return -1;
    }
    t.index_noise(null_index, d.map(PassDevice::frame));
    let mut block = [0u8; STD140_BYTES];
    let n = t.write(scalar != 0, &mut block);
    ARENAS.lock().head(dev as usize, |h| h.engine(&block[..n])).unwrap_or(-1)
}

/// `terms` as a stage reads them in either layout (`EngineTerms::write`), their noise as it stands, for a check's own
/// buffer. How many bytes, 0 when `out` has no room.
///
/// # Safety
/// `terms` null or readable; `out` null or valid for writes of `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_engine_block(terms: *const EngineTerms, scalar: u8, out: *mut u8, cap: usize) -> usize {
    match unsafe { (read_in(terms), bytes_out(out, cap)) } {
        (Some(t), Some(out)) => t.write(scalar != 0, out),
        _ => 0,
    }
}

/// What was staged from `from` on is never uploaded (`ArenaHead::abandon`). Cold: a pass given up.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_arena_abandon(key: usize, from: i32) {
    if on_game_thread() {
        ARENAS.lock().head(key, |h| h.abandon(from));
    }
}

/// Pass `pass` (`cx_alloy::frame::arena::SITTERS`) sits this frame out over the block refused last, said once an episode
/// with its reason (`ArenaHead::sits`): 1 for no room, 2 for a refused block, 0 when nothing was said. Cold: a pass given up.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_arena_sits(key: usize, pass: u8) -> u8 {
    if !on_game_thread() {
        return 0;
    }
    ARENAS.lock().head(key, |h| h.sits(pass)).flatten().map_or(0, |w| w as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_no_arena_answers_is_refused() {
        // a key no test opens
        let key = 0x7711;
        let b = [1u8; 16];
        assert_eq!(unsafe { cxrs_alloy_arena_stage(key, b.as_ptr(), 16) }, -1);
        assert_eq!(unsafe { cxrs_alloy_arena_pass(key, b.as_ptr(), 16, 1, 0.0, 0) }, -1);
        assert_eq!(unsafe { cxrs_alloy_engine_terms(1 as *const Device, core::ptr::null(), 0, 0) }, -1);
        assert_eq!(unsafe { cxrs_alloy_engine_terms(core::ptr::null(), core::ptr::null(), 0, 0) }, -1);
        cxrs_alloy_arena_rewind(key);
        cxrs_alloy_arena_abandon(key, 0);
        assert_eq!(cxrs_alloy_arena_sits(key, 0), 0);
        assert_eq!(unsafe { cxrs_alloy_engine_block(core::ptr::null(), 0, core::ptr::null_mut(), 0) }, 0);
        assert!(unsafe { cxrs_alloy_arena_open(core::ptr::null(), BufferId(1), 24) }.is_null());
        assert!(unsafe { cxrs_alloy_arena_open(1 as *const Device, BufferId(1), 256) }.is_null());
    }
}
