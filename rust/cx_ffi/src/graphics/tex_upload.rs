//! C ABI of a texture's upload plan (`cx_core::graphics::tex_upload`), C# side `managed/Alloy/Db/TexRegistry.Vk.cs`.

use cx_core::graphics::tex_upload::{LEVELS, Picture, Plan, Texels, plan};

/// A picture as C# lays it out: its texels a number, its yes-or-no a byte.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PictureView {
    bytes: i64,
    w: i32,
    h: i32,
    levels: i32,
    channels: i32,
    row: i32,
    gl_fmt: u32,
    texels: u8,
    gen_mips: u8,
}

/// The plan as C# lays it out.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PlanView {
    at: [i64; LEVELS + 1],
    mips: i32,
    given: i32,
    fmt: u8,
    grey: u8,
    pack: u8,
    fits: u8,
    whole: u8,
}

/// # Safety
/// `picture` is a picture and `out` has room for its plan.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_upload_plan(picture: *const PictureView, out: *mut PlanView) {
    // SAFETY: the caller's.
    let v = unsafe { *picture };
    let texels = match v.texels {
        1 => Texels::Blocks,
        2 => Texels::Pairs,
        3 => Texels::Chain,
        _ => Texels::Raw,
    };
    let p = plan(&Picture {
        bytes: v.bytes,
        w: v.w,
        h: v.h,
        levels: v.levels,
        channels: v.channels,
        row: v.row,
        gl_fmt: v.gl_fmt,
        texels,
        gen_mips: v.gen_mips != 0,
    });
    let whole = p.whole().into();
    let Plan { at, mips, given, fmt, grey, pack, fits } = p;
    // SAFETY: the caller's.
    unsafe { out.write(PlanView { at, mips, given, fmt, grey: grey.into(), pack: pack.into(), fits: fits.into(), whole }) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_asked_through_the_c_call() {
        let of = |v: PictureView| {
            let mut o = core::mem::MaybeUninit::uninit();
            // SAFETY: one picture, and room for one plan.
            unsafe {
                cxrs_tex_upload_plan(&v, o.as_mut_ptr());
                o.assume_init()
            }
        };
        let pairs = of(PictureView { bytes: 10, w: 2, h: 2, levels: 2, channels: 1, texels: 2, ..Default::default() });
        assert_eq!((pairs.at[1], pairs.at[2], pairs.mips, pairs.given, pairs.fmt, pairs.fits, pairs.whole), (8, 10, 2, 2, 2, 1, 1));
        let raw = of(PictureView { bytes: 12, w: 2, h: 2, levels: 2, channels: 3, gen_mips: 1, ..Default::default() });
        assert_eq!((raw.mips, raw.fmt, raw.pack, raw.fits, raw.whole), (2, 3, 1, 1, 0));
    }
}
