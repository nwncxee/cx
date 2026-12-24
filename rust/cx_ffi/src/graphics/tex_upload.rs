//! A decoded picture as C# lays it out for its upload (`cx_core::graphics::tex_upload`), C# side
//! `managed/Alloy/Db/TexRegistry.Vk.cs`.

use cx_alloy::tex_device::jobs;
use cx_core::graphics::tex_upload::{Picture, Texels};

/// A picture: its texels a number, its yes-or-no a byte.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PictureView {
    pub(crate) bytes: i64,
    w: i32,
    h: i32,
    levels: i32,
    channels: i32,
    row: i32,
    gl_fmt: u32,
    texels: u8,
    gen_mips: u8,
}

impl From<PictureView> for Picture {
    fn from(v: PictureView) -> Self {
        Self {
            bytes: v.bytes,
            w: v.w,
            h: v.h,
            levels: v.levels,
            channels: v.channels,
            row: v.row,
            gl_fmt: v.gl_fmt,
            texels: match v.texels {
                1 => Texels::Blocks,
                2 => Texels::Pairs,
                3 => Texels::Chain,
                _ => Texels::Raw,
            },
            gen_mips: v.gen_mips != 0,
        }
    }
}

/// 1 when every level of the picture goes up as it is, so that the transfer lane can take it.
///
/// # Safety
/// `picture` is a picture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_upload_whole(picture: *const PictureView) -> u8 {
    // SAFETY: the caller's.
    jobs::whole(&unsafe { *picture }.into()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_is_whole_and_a_level_to_mip_is_not() {
        // SAFETY: one picture.
        let whole = |v: PictureView| unsafe { cxrs_tex_upload_whole(&v) };
        assert_eq!(whole(PictureView { bytes: 10, w: 2, h: 2, levels: 2, channels: 1, texels: 2, ..Default::default() }), 1);
        let raw = PictureView { bytes: 16, w: 2, h: 2, levels: 2, channels: 4, gen_mips: 1, ..Default::default() };
        assert_eq!((whole(raw), whole(PictureView { gen_mips: 0, ..raw }), whole(PictureView { channels: 3, gen_mips: 0, ..raw })), (0, 1, 0));
    }
}
