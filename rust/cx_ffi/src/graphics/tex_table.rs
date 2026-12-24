//! The names of textures, as C# has them, for the calls that need a key or the engine's own form of one.

use cx_core::graphics::tex_table::key_of_utf16;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_key_of(chars: *const u16, len: i32, cell: i32) -> u64 {
    let slice = if len <= 0 || chars.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(chars, len as usize) }
    };
    key_of_utf16(slice, cell)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_resref_fold(
    chars: *const u16,
    char_len: i32,
    dst: *mut u8,
    dst_len: i32,
    max_bytes: i32,
) {
    if dst.is_null() || dst_len <= 0 {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(dst, dst_len as usize) };
    out.fill(0);
    if chars.is_null() || char_len <= 0 || max_bytes <= 0 || dst_len <= 1 {
        return;
    }
    let src = unsafe { core::slice::from_raw_parts(chars, char_len as usize) };
    let n = src.len().min((dst_len as usize) - 1).min(max_bytes as usize);
    for i in 0..n {
        let mut c = src[i] as u32;
        if c >= 65 && c <= 90 {
            c += 32;
        }
        out[i] = c as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_folds_to_the_engines_form_and_keys_without_case() {
        let upper: [u16; 5] = [b'T' as u16, b'E' as u16, b'X' as u16, b'0' as u16, b'5' as u16];
        let lower: [u16; 5] = [b't' as u16, b'e' as u16, b'x' as u16, b'0' as u16, b'5' as u16];
        let mut folded = [0xFFu8; 17];
        // SAFETY: each length is its array's own.
        unsafe {
            cxrs_tex_resref_fold(upper.as_ptr(), 5, folded.as_mut_ptr(), 17, 16);
            assert_eq!(&folded[..6], b"tex05\0");
            assert_eq!(cxrs_tex_key_of(upper.as_ptr(), 5, 0), cxrs_tex_key_of(lower.as_ptr(), 5, 0));
            assert_ne!(cxrs_tex_key_of(upper.as_ptr(), 5, 0), cxrs_tex_key_of(upper.as_ptr(), 5, 1));
        }
    }
}
