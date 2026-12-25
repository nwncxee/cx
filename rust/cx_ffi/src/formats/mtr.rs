//! Material files for C#: a parsed one lies in Rust, and C# looks at it until it gives it back.

use alloc::boxed::Box;

use cx_core::alloy::renderer_batches::types::ParamRowPod;
use cx_core::formats::budget::Budget;
use cx_core::formats::mtr::{Facts, Material, Param};

use crate::bytes_from_raw;

/// Where the parts of a [`Material`] lie, good for as long as it is.
#[repr(C)]
pub struct MtrView {
    facts: *const Facts,
    text: *const u8,
    params: *const Param,
    values: *const f32,
    text_len: u32,
    param_count: u32,
    value_count: u32,
    cut_short: u32,
}

/// Parses the `len` bytes of a material file at `data`; null, and nothing written, where the machine has no memory for it.
/// [`cxrs_mtr_free`] takes back what it answers.
///
/// # Safety
/// `data` must be valid for `len` bytes and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_parse(data: *const u8, len: usize, out: *mut MtrView) -> *mut Material {
    let file = unsafe { bytes_from_raw(data, len) };
    let made = Material::parse(file).and_then(|m| Budget::endless().boxed(m).ok());
    let Some(made) = made else { return core::ptr::null_mut() };
    // the box is let go of first: what was borrowed through it before is no longer to be read after
    let at = Box::into_raw(made);
    let m = unsafe { &*at };
    let view = MtrView {
        facts: &m.facts,
        text: m.text.as_ptr(),
        params: m.params.as_ptr(),
        values: m.values.as_ptr(),
        text_len: m.text.len() as u32,
        param_count: m.params.len() as u32,
        value_count: m.values.len() as u32,
        cut_short: m.cut_short as u32,
    };
    unsafe { out.write(view) };
    at
}

/// # Safety
/// `m` must be null or what [`cxrs_mtr_parse`] answered, given back once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_free(m: *mut Material) {
    if !m.is_null() {
        drop(unsafe { Box::from_raw(m) });
    }
}

/// Puts what the material's `parameter` lines say of a draw into `row`.
///
/// # Safety
/// `m` must be null or a material that is not given back while this runs, `row` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_fold(m: *const Material, row: *mut ParamRowPod) {
    if let (Some(m), Some(row)) = unsafe { (m.as_ref(), row.as_mut()) } {
        m.fold(row);
    }
}
