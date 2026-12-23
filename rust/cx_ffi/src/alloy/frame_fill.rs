//! The world programs' loose blocks' C ABI (`cx_alloy::frame::fill`), for the shim's `AlloyRenderer.VkStageLoose`.
//!
//! **Calls:** one per block filled; a bind whose terms compare equal to its program's last reuses the slice without one.
//! **Thread:** every export is the game thread's.

use cx_alloy::frame::feat::{FeatTerms, NativeTerms};
use cx_alloy::frame::fill::{BindTerms, FILLS, LitTerms, Terms};
use cx_alloy::programs::source::on_game_thread;
use cx_alloy::reflect::{Loose, LooseField, mismatch_first_said};
use cx_vk::Device;

use super::pass::{bytes_in, dev_in, slice_in};
use super::pass_gui::read_in;

/// A block's size that no uniform binding takes.
const BLOCK_MAX: usize = 1 << 20;

/// The layout of a program's loose block, `bytes` long, for its fills: `n` members named in the blob `names`. Its handle,
/// or 0 when refused. `dev` null for a check's.
///
/// # Safety
/// `dev` null or alive for the call; the others null or valid for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_add(
    dev: *const Device,
    label: *const u8,
    label_len: usize,
    names: *const u8,
    names_len: usize,
    fields: *const LooseField,
    n: usize,
    bytes: usize,
) -> u64 {
    if !on_game_thread() || bytes > BLOCK_MAX || (!dev.is_null() && unsafe { dev_in(dev) }.is_none()) {
        return 0;
    }
    let (label, names, fields) = unsafe { (bytes_in(label, label_len), bytes_in(names, names_len), slice_in(fields, n)) };
    let (Some(label), Some(names), Some(fields)) = (label, names, fields) else { return 0 };
    let (Ok(label), Ok(names)) = (core::str::from_utf8(label), core::str::from_utf8(names)) else { return 0 };
    Loose::of_shim(label, names, fields, bytes).map_or(0, |l| FILLS.lock().add(dev as usize, l))
}

/// The program behind `h` was freed. 1 when `key`'s device had it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_loose_remove(key: usize, h: u64) -> u8 {
    u8::from(on_game_thread() && FILLS.lock().remove(key, h))
}

/// Fills program `h`'s block and stages it (`FillState::stage`): its offset in the arena of `key`, or -1.
///
/// # Safety
/// Each pointer null or readable; `bind` and `feat` are needed, `lit` by a lit program, `native` by one built from a
/// native stage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_stage(
    key: usize,
    h: u64,
    bind: *const BindTerms,
    feat: *const FeatTerms,
    lit: *const LitTerms,
    native: *const NativeTerms,
    reuse: i32,
) -> i32 {
    if !on_game_thread() {
        return -1;
    }
    let (Some(bind), Some(feat)) = (unsafe { (read_in(bind), read_in(feat)) }) else { return -1 };
    let (lit, native) = unsafe { (read_in(lit), read_in(native)) };
    FILLS.lock().stage(key, h, &Terms { bind: &bind, feat: &feat, lit: lit.as_ref(), native: native.as_ref() }, reuse)
}

/// 1 when a mismatched write into a member of this name was not said yet by either side; asking says it.
///
/// # Safety
/// `name` null or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_mismatch_first(name: *const u8, len: usize) -> u8 {
    let name = unsafe { bytes_in(name, len) }.and_then(|b| core::str::from_utf8(b).ok());
    u8::from(on_game_thread() && name.is_some_and(mismatch_first_said))
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `BindTerms`, 1 `LitTerms`, 2 `NativeTerms`,
/// 3 `LooseField`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_loose_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<BindTerms>(),
        1 => size_of::<LitTerms>(),
        2 => size_of::<NativeTerms>(),
        3 => size_of::<LooseField>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_and_unknown_programs_are_refused() {
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 3, core::ptr::null(), 0, core::ptr::null(), 0, 16) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 2, 16) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, BLOCK_MAX + 1) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(1 as *const Device, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, 16) }, 0);
        let (p, q, r) = (core::ptr::null(), core::ptr::null(), core::ptr::null());
        assert_eq!(unsafe { cxrs_alloy_loose_stage(0, 1, p, q, r, core::ptr::null(), -1) }, -1);
        assert_eq!(cxrs_alloy_loose_remove(0, u64::MAX), 0);
        assert_eq!(unsafe { cxrs_alloy_loose_mismatch_first(core::ptr::null(), 4) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0, 1, 2, 3, 4].map(|k| cxrs_alloy_loose_abi_size(k)), [144, 400, 164, 24, 0]);
    }
}
