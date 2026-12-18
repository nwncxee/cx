//! The C ABI of reflected programs (\`cx_alloy::reflect\`): a pass's content-overridable stage handed over as its
//! two SPIR-V modules and the translator's declarations, for the pass to reflect, plan and build.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::reflect::{LooseFfi, OpaqueFfi, Source};
use cx_vk::Device;

use super::pass::{bytes_in, dev_in};

/// One program as the shim hands it over (C# mirror \`RustAlloyReflectedFfi\`): each pointer valid for its count
/// (bytes, or elements for \`loose\` and \`opaques\`) for the call only; a count of 0 accepts null.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ReflectedFfi {
    pub vs: *const u8,
    pub vs_len: usize,
    pub fs: *const u8,
    pub fs_len: usize,
    pub loose: *const LooseFfi,
    pub loose_n: usize,
    pub opaques: *const OpaqueFfi,
    pub opaque_n: usize,
    pub names: *const u8,
    pub names_len: usize,
    pub label: *const u8,
    pub label_len: usize,
}

/// \`n\` elements at \`p\`: 0 accepts null; else non-null, aligned, no size overflow.
///
/// # Safety
/// When accepted, \`p\` is valid for reads of \`n\` elements for \`'a\`.
unsafe fn slice_in<'a, T>(p: *const T, n: usize) -> Option<&'a [T]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(size_of::<T>())? > isize::MAX as usize {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// Loads slot \`slot\` of pass \`pass\` (\`cx_alloy::PASS_*\`) from \`*src\`; an empty \`vs\` is the shim saying its text
/// did not translate or compile. \`last\` 1: the shim has no other text for the slot, so a refusal is final. 0, a
/// refusal code, or \`cx_alloy::status::BAD_SLOT\`. The shim wakes the pipeline linker after a record that made a
/// pipeline.
///
/// # Safety
/// \`dev\` as [\`dev_in\`]; \`src\` readable and aligned, its pointers as [\`ReflectedFfi\`] says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_program_load_reflected(
    dev: *const Device,
    pass: u8,
    slot: u8,
    src: *const ReflectedFfi,
    last: u8,
) -> u8 {
    const BAD: u8 = cx_vk::error::Refusal::BadArg.code();
    let Some(d) = (unsafe { dev_in(dev) }) else { return BAD };
    if src.is_null() || !src.is_aligned() {
        return BAD;
    }
    let s = unsafe { src.read() };
    let parts = unsafe {
        (
            bytes_in(s.vs, s.vs_len),
            bytes_in(s.fs, s.fs_len),
            slice_in(s.loose, s.loose_n),
            slice_in(s.opaques, s.opaque_n),
            bytes_in(s.names, s.names_len),
            bytes_in(s.label, s.label_len),
        )
    };
    let (Some(vs), Some(fs), Some(loose), Some(opaques), Some(names), Some(label)) = parts else { return BAD };
    let Ok(label) = core::str::from_utf8(label) else { return BAD };
    cx_alloy::load_reflected(d, pass, slot, &Source { vs, fs, loose, opaques, names, label }, last != 0)
}

/// The byte size of a shared struct, for the shim's mirror check: 0 \`ReflectedFfi\`, 1 \`LooseFfi\`, 2 \`OpaqueFfi\`;
/// 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_reflected_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<ReflectedFfi>(),
        1 => size_of::<LooseFfi>(),
        2 => size_of::<OpaqueFfi>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let bad = cx_vk::error::Refusal::BadArg.code();
        let one = [0u8; 4];
        let s = ReflectedFfi {
            vs: one.as_ptr(),
            vs_len: 4,
            fs: one.as_ptr(),
            fs_len: 4,
            loose: core::ptr::null(),
            loose_n: 0,
            opaques: core::ptr::null(),
            opaque_n: 0,
            names: core::ptr::null(),
            names_len: 0,
            label: core::ptr::null(),
            label_len: 0,
        };
        assert_eq!(unsafe { cxrs_alloy_program_load_reflected(core::ptr::null(), 3, 0, &s, 1) }, bad);
        assert_eq!(unsafe { slice_in::<LooseFfi>(core::ptr::null(), 2) }, None);
        assert_eq!(unsafe { slice_in::<LooseFfi>(core::ptr::null(), 0) }.map(<[_]>::len), Some(0));
        assert_eq!(cxrs_alloy_reflected_abi_size(0), 96);
        assert_eq!(cxrs_alloy_reflected_abi_size(1), 20);
        assert_eq!(cxrs_alloy_reflected_abi_size(2), 28);
        assert_eq!(cxrs_alloy_reflected_abi_size(3), 0);
    }
}
