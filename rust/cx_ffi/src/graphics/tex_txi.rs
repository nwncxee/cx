//! C ABI of a texture's `.txi` (`cx_core::graphics::tex_txi`), C# side `managed/Alloy/Db/TexTxi.cs`.

use cx_core::alloy::assets::tables::{ArturoTxiParse, TxiCycleParse};
use cx_core::graphics::tex_txi::read;

use crate::bytes_from_raw;

/// What a `.txi` says, as C# lays it out. A name it does not give has no length.
#[repr(C)]
pub struct TxiView {
    words: TxiCycleParse,
    arturo: ArturoTxiParse,
    bumpy_at: i32,
    bumpy_len: i32,
    env_at: i32,
    env_len: i32,
    which: u8,
    sampler: u8,
    cube: u8,
    procedural: u8,
}

/// Reads the `len` bytes of UTF-8 at `text`; none of it when they are not that.
///
/// # Safety
/// `text` is readable for `len` bytes, or null for no text, and `out` has room for the answer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_txi_read(text: *const u8, len: usize, out: *mut TxiView) {
    // SAFETY: the caller's.
    let bytes = unsafe { bytes_from_raw(text, len) };
    let t = read(core::str::from_utf8(bytes).unwrap_or_default());
    let (bumpy, env) = (t.bumpy.clone().unwrap_or_default(), t.env_map.clone().unwrap_or_default());
    let view = TxiView {
        words: t.words,
        arturo: t.arturo,
        bumpy_at: bumpy.start as i32,
        bumpy_len: bumpy.len() as i32,
        env_at: env.start as i32,
        env_len: env.len() as i32,
        which: t.which,
        sampler: t.sampler.0,
        cube: t.cube.into(),
        procedural: t.procedural().into(),
    };
    // SAFETY: the caller's.
    unsafe { out.write(view) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_txi_is_read_through_the_c_call() {
        let of = |text: &[u8]| {
            let mut v = core::mem::MaybeUninit::uninit();
            // SAFETY: the text is the slice's, and there is room for one answer.
            unsafe {
                cxrs_txi_read(text.as_ptr(), text.len(), v.as_mut_ptr());
                v.assume_init()
            }
        };
        let t: TxiView = of(b"clamp 1\nfilter 1\nbumpyshinytexture env\ncube 1\nenvmaptexture e\nnumx 2\nproceduretype arturo\ndistort 3");
        assert_eq!((t.which, t.sampler, t.env_at, t.env_len, t.cube, t.procedural), (3, 1, 60, 1, 1, 1));
        assert_eq!((t.bumpy_at, t.bumpy_len, t.words.num_x, t.arturo.distort), (35, 3, 2, 3));
        assert_eq!((of(b"").bumpy_len + of(b"").env_len, of(b"cube 1\n\xff").cube, size_of::<TxiView>()), (0, 0, 64));
    }
}
