//! C ABI of `cx_host`'s `load_builds`, C# side `managed/Alloy/Core/LoadProgress.cs`.

use core::fmt::{self, Display, Formatter, Write};

use cx_host::services::alloy::load_builds;
use cx_vk::error::TextOut;

use super::pass::bytes_out;

/// A string of C#'s, written out without allocating.
struct Utf16<'a>(&'a [u16]);

impl Display for Utf16<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        char::decode_utf16(self.0.iter().copied()).try_for_each(|c| f.write_char(c.unwrap_or(char::REPLACEMENT_CHARACTER)))
    }
}

/// One draw or pass sits this frame out until `what`, a string of `len` UTF-16 units, is built.
///
/// # Safety
/// `what` null or readable for `len` units.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_load_build_waits(what: *const u16, len: i32) {
    let what = match usize::try_from(len) {
        Ok(n) if !what.is_null() => unsafe { core::slice::from_raw_parts(what, n) },
        _ => &[],
    };
    load_builds::waits(format_args!("{}", Utf16(what)));
}

/// How many sit this frame out so far.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_builds_so_far() -> i32 {
    load_builds::so_far()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_frame_ends() {
    load_builds::frame_ends();
}

/// How many sat the last frame out.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_builds() -> i32 {
    load_builds::count()
}

/// What the first to sit out waits for ([`load_builds::named`]), as UTF-8: the length of the text, of which `cap` bytes at most
/// go to `out`.
///
/// # Safety
/// `out` valid for writes of `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_load_build_named(out: *mut u8, cap: usize) -> usize {
    let Some(out) = (unsafe { bytes_out(out, cap) }) else { return 0 };
    load_builds::named(|what| TextOut::put(out, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_named_as_csharp_named_it() {
        let named = |cap: usize| {
            let mut out = [b'-'; 16];
            let n = unsafe { cxrs_load_build_named(out.as_mut_ptr(), cap) };
            (n, out)
        };
        cxrs_load_frame_ends();
        cxrs_load_frame_ends();
        assert_eq!((cxrs_load_builds(), named(16).0), (0, 0));
        let what: Vec<u16> = "Ägir/sea".encode_utf16().collect();
        unsafe {
            cxrs_load_build_waits(what.as_ptr(), what.len() as i32);
            cxrs_load_build_waits(core::ptr::null(), 4);
        }
        assert_eq!((cxrs_load_builds(), cxrs_load_builds_so_far()), (0, 2));
        let (n, out) = named(16);
        assert_eq!(&out[..n], "Ägir/sea".as_bytes());
        assert_eq!((n, out[9]), (9, b'-'), "nothing is written past the text");
        assert_eq!(&named(3).1[..4], "Äg-".as_bytes(), "and nothing past the room for it");
        assert_eq!(unsafe { cxrs_load_build_named(core::ptr::null_mut(), 16) }, 0);
        cxrs_load_frame_ends();
        cxrs_load_frame_ends();
    }
}
