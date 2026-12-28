//! Material files for C#: a parsed one lies in Rust, and C# looks at it until it gives it back.

use alloc::boxed::Box;

use cx_core::alloy::renderer_batches::types::ParamRowPod;
use cx_core::formats::budget::Budget;
use cx_core::formats::mtr::effect::Look;
use cx_core::formats::mtr::{Facts, Material, Param, Word};

use crate::{bytes_from_raw, laid_out, layout};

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

/// Every struct of this ABI, as `MtrDef.LaidOut` measures it.
const LAYOUT: [usize; 49] = layout! {
    MtrView { text params values text_len param_count value_count cut_short }
    Facts { shaders render_hint alpha_mode sample_framebuffer flow_space fluid_mode bits flow turbulence foam viscosity thickness clarity
        texture emissive }
    Word { len }
    Param { first count int }
    ParamRowPod { roughness metallicness slot_flags custom_r custom_declared ext0 displacement_offset glass look }
    Look { heat erode soot churn volume frames size soft }
};

/// Whether C# lays the structs out as they are here: `theirs` are its numbers for [`LAYOUT`]. Asked before the first parse.
///
/// # Safety
/// `theirs` must be null or valid for `n` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_laid_out(theirs: *const i32, n: i32) -> i32 {
    i32::from(unsafe { laid_out(theirs, n, &LAYOUT) })
}

/// Parses the `len` bytes of a material file at `data`; null, and nothing written, where the machine has no memory for it.
/// [`cxrs_mtr_free`] takes back what it answers.
///
/// # Safety
/// `data` must be valid for `len` bytes and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_parse(data: *const u8, len: usize, out: *mut MtrView) -> *mut Material {
    unsafe { hand_over(Material::parse(bytes_from_raw(data, len)), out) }
}

/// Parses the `own_len` bytes of a mesh's own material file with those of another laid over it, or where `over` is null without its
/// words of glass. As [`cxrs_mtr_parse`] otherwise.
///
/// # Safety
/// `own` and `over` must be valid for as many bytes as are said of them, `over` or null, and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_parse_over(own: *const u8, own_len: usize, over: *const u8, over_len: usize, out: *mut MtrView) -> *mut Material {
    let own = unsafe { bytes_from_raw(own, own_len) };
    let made = if over.is_null() {
        Material::parse_without_glass(own)
    } else {
        Material::parse_over(own, unsafe { bytes_from_raw(over, over_len) })
    };
    unsafe { hand_over(made, out) }
}

/// # Safety
/// `out` must be writable.
unsafe fn hand_over(made: Option<Material>, out: *mut MtrView) -> *mut Material {
    let made = made.and_then(|m| Budget::endless().boxed(m).ok());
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

/// How the particles of an emitter that draws with the material look, into `look`; `adds` is whether the emitter adds its light in
/// vanilla. 0, and nothing written, for a material that does not ask for one.
///
/// # Safety
/// `m` must be null or a material that is not given back while this runs, `look` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mtr_effect(m: *const Material, adds: i32, look: *mut Look) -> i32 {
    let found = unsafe { m.as_ref() }.and_then(|m| m.effect(adds != 0));
    let (Some(found), Some(look)) = (found, unsafe { look.as_mut() }) else { return 0 };
    *look = found;
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;
    use core::ptr::{null, null_mut};

    #[test]
    fn the_structs_of_a_material_are_told_apart_by_every_number() {
        let laid = || LAYOUT.iter().map(|&n| n as i32).collect::<alloc::vec::Vec<_>>();
        // SAFETY: as many numbers as are said.
        let same = |at: &[i32]| unsafe { cxrs_mtr_laid_out(at.as_ptr(), at.len() as i32) };
        assert_eq!((same(&laid()), same(&laid()[1..]), unsafe { cxrs_mtr_laid_out(null(), LAYOUT.len() as i32) }), (1, 0, 0));
        for k in 0..LAYOUT.len() {
            let mut other = laid();
            other[k] ^= 4;
            assert_eq!(same(&other), 0, "number {k}");
        }
    }

    #[test]
    fn a_material_lies_where_its_view_says_until_it_is_given_back() {
        let file = b"texture0 wood\nparameter float fA 1 2\nparameter float Specularity 0.5\n".to_vec().into_boxed_slice();
        let mut view = MaybeUninit::<MtrView>::uninit();
        // SAFETY: a file as long as it says; the view is read while its material is there.
        unsafe {
            let m = cxrs_mtr_parse(file.as_ptr(), file.len(), view.as_mut_ptr());
            let v = view.assume_init_ref();
            let text = core::slice::from_raw_parts(v.text, v.text_len as usize);
            let (params, values) = (core::slice::from_raw_parts(v.params, v.param_count as usize), core::slice::from_raw_parts(v.values, v.value_count as usize));
            let word = |w: Word| &text[w.at as usize..][..w.len as usize];
            assert_eq!((word((*v.facts).textures[0]), word(params[0].name), &values[params[0].first as usize..][..2], v.cut_short), (&b"wood"[..], &b"fA"[..], &[1.0, 2.0][..], 0));

            let mut row = ParamRowPod::default();
            cxrs_mtr_fold(null(), &mut row);
            assert_eq!(row, ParamRowPod::default());
            cxrs_mtr_fold(m, null_mut());
            cxrs_mtr_fold(m, &mut row);
            assert_eq!(row.specularity, 0.5);
            cxrs_mtr_free(m);

            let glass = b"parameter float CxTransmission 1\n";
            for (over, len, params) in [(glass.as_ptr(), glass.len(), 3), (glass.as_ptr(), 0, 2), (null(), 0, 2)] {
                let m = cxrs_mtr_parse_over(file.as_ptr(), file.len(), over, len, view.as_mut_ptr());
                assert_eq!(view.assume_init_ref().param_count, params);
                cxrs_mtr_free(m);
            }

            let fire = b"parameter int CxEffect 1\nparameter float CxEffectGlow 4\n";
            let mut look = Look::default();
            for (file, asks) in [(&fire[..], 1), (&glass[..], 0)] {
                let m = cxrs_mtr_parse(file.as_ptr(), file.len(), view.as_mut_ptr());
                assert_eq!((cxrs_mtr_effect(m, 1, &mut look), cxrs_mtr_effect(m, 1, null_mut())), (asks, 0));
                cxrs_mtr_free(m);
            }
            assert_eq!((look.body, cxrs_mtr_effect(null(), 1, &mut look)), ([4.0, 0.0, 1.0, 0.0], 0));

            let none = cxrs_mtr_parse(null(), 0, view.as_mut_ptr());
            assert_eq!((view.assume_init_ref().param_count, none.is_null()), (0, false));
            cxrs_mtr_free(none);
            cxrs_mtr_free(null_mut());
        }
    }
}
