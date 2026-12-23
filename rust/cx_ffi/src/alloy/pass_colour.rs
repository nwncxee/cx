//! The colour machinery's C ABI (`cx_alloy::colour`), for the shim's `AlloyRenderer.VkRustProg` and `VkProgFree`:
//! register a built colour program with its bind plan, and remove it.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::{COLOUR, FrameBinds, PlanEntry};
use cx_alloy::frame::arena::ArenaHead;
use cx_vk::Device;
use cx_vk::types::ShaderId;

use super::pass::{bytes_in, dev_in};

/// Registers the program built of the shim's modules `vs` and `fs` binding as its `n` plan entries say; `label`
/// (UTF-8, `label_len` bytes) names its pipelines. Its handle, or 0 when refused (a bad argument, a null module,
/// a plan the bind cannot place). The modules stay the shim's.
///
/// # Safety
/// `dev` as [`dev_in`]; `plan` valid for `n` aligned entries; `label` valid for `label_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_prog_add(
    dev: *const Device,
    vs: u32,
    fs: u32,
    plan: *const PlanEntry,
    n: usize,
    label: *const u8,
    label_len: usize,
) -> u64 {
    unsafe { cxrs_alloy_colour_prog_add_gs(dev, vs, 0, fs, plan, n, label, label_len) }
}

/// [`cxrs_alloy_colour_prog_add`] with a geometry stage `gs` between the two (0 for none): the lightmap bake's.
///
/// # Safety
/// As [`cxrs_alloy_colour_prog_add`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_alloy_colour_prog_add_gs(
    dev: *const Device,
    vs: u32,
    gs: u32,
    fs: u32,
    plan: *const PlanEntry,
    n: usize,
    label: *const u8,
    label_len: usize,
) -> u64 {
    let (Some(d), Some(l)) = (unsafe { dev_in(dev) }, unsafe { bytes_in(label, label_len) }) else { return 0 };
    let plan: &[PlanEntry] = if n == 0 {
        &[]
    } else if plan.is_null() || !plan.is_aligned() || n > 4096 {
        return 0;
    } else {
        unsafe { core::slice::from_raw_parts(plan, n) }
    };
    let label = core::str::from_utf8(l).unwrap_or("colour");
    COLOUR.lock().add_with(d, ShaderId(vs), ShaderId(gs), ShaderId(fs), plan, label)
}

/// Removes program `h`, destroying its pipelines. 1 when it was registered on `dev`.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_prog_remove(dev: *const Device, h: u64) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    u8::from(COLOUR.lock().remove(d, h))
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `PlanEntry`, 1 `FrameBinds`, 2 `ArenaHead`;
/// 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_colour_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<PlanEntry>(),
        1 => size_of::<FrameBinds>(),
        2 => size_of::<ArenaHead>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let e = PlanEntry::default();
        assert_eq!(unsafe { cxrs_alloy_colour_prog_add(core::ptr::null(), 1, 2, &e, 1, core::ptr::null(), 0) }, 0);
        assert_eq!(unsafe { cxrs_alloy_colour_prog_remove(core::ptr::null(), 1) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_colour_abi_size(0), 8);
        assert_eq!(cxrs_alloy_colour_abi_size(1), 1192);
        assert_eq!(cxrs_alloy_colour_abi_size(2), 56);
        assert_eq!(cxrs_alloy_colour_abi_size(3), 0);
    }
}
