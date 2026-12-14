use cx_core::formats::plt::{self, PltErr, PltHeader};

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Compute byte size of a PLT RG8 mip chain.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plt_chain_bytes(w: i32, h: i32, levels: i32) -> i64 {
    plt::chain_bytes(w, h, levels)
}

/// Parse PLT header into `*out`. Returns `1` on success, `0` on refusal.
///
/// # Safety
/// `out` must be non-null and writable; when `raw_len > 0`, `raw` must be valid for `raw_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_parse(raw: *const u8, raw_len: usize, out: *mut PltHeader) -> i32 {
    if out.is_null() {
        return 0;
    }
    let bytes = unsafe { bytes_from_raw(raw, raw_len) };
    let h = plt::parse_plt(bytes);
    let ok = h.err == PltErr::Ok as u8;
    unsafe { out.write(h) };
    i32::from(ok)
}

/// Decode RLE-packed PLT bytes from `src` into caller-owned `dst`.
/// Returns `0` (`PltErr::Ok`) on success or non-zero `PltErr` code on failure, writing diagnostics to `out_a`/`out_b`.
///
/// # Safety
/// `src` and `dst` must not overlap and must be valid for their lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_unrle(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_len: usize,
    out_a: *mut i64,
    out_b: *mut i64,
) -> u8 {
    let s = unsafe { bytes_from_raw(src, src_len) };
    let d = unsafe { bytes_from_raw_mut(dst, dst_len) };
    match plt::unrle(s, d) {
        Ok(()) => PltErr::Ok as u8,
        Err((err, a, b)) => {
            if !out_a.is_null() {
                unsafe { out_a.write(a) };
            }
            if !out_b.is_null() {
                unsafe { out_b.write(b) };
            }
            err as u8
        }
    }
}

/// Compute layer bitmask (< 10) and optionally write maximum layer index seen into `*out_max`.
///
/// # Safety
/// When `len > 0`, `pairs` must be valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_layer_mask(pairs: *const u8, len: usize, out_max: *mut u8) -> i32 {
    let p = unsafe { bytes_from_raw(pairs, len) };
    let (mask, max_l) = plt::layer_mask_and_max(p);
    if !out_max.is_null() {
        unsafe { out_max.write(max_l) };
    }
    mask
}

/// Build PLT mip chain in place in caller-owned `chain`. Returns `1` on success, `0` on invalid bounds.
///
/// # Safety
/// When `len > 0`, `chain` must be valid for reads and writes of `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_build_mips(
    chain: *mut u8,
    len: usize,
    w: i32,
    h: i32,
    levels: i32,
) -> i32 {
    let buf = unsafe { bytes_from_raw_mut(chain, len) };
    i32::from(plt::build_mips(buf, w, h, levels))
}

/// Resolve one `(intensity, layer)` texel against the master palette.
///
/// # Safety
/// `master` and `rows` must be valid for their respective lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_resolve(
    master: *const u8,
    master_len: usize,
    rows: *const u16,
    rows_len: usize,
    intensity: u8,
    layer: u8,
) -> u32 {
    let m = unsafe { bytes_from_raw(master, master_len) };
    let r = if rows_len == 0 || rows.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(rows, rows_len) }
    };
    plt::resolve_texel(m, r, intensity, layer)
}

/// Find the first pixel whose layer >= `layers`, or `-1`.
///
/// # Safety
/// When `len > 0`, `pairs` must be valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_strays(pairs: *const u8, len: usize, layers: i32) -> i32 {
    let p = unsafe { bytes_from_raw(pairs, len) };
    plt::plt_strays(p, layers)
}

/// Composite PLT `(intensity, layer)` pairs into RGBA8 `dst` via `palette` and `rows`.
/// Returns `1` on success, `0` if any index/row is out of bounds.
///
/// # Safety
/// All slices must be valid for their respective element counts when non-zero and `dst` must not alias inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_composite(
    pairs: *const u8,
    pairs_len: usize,
    palette: *const u8,
    palette_len: usize,
    rows: *const i32,
    rows_len: usize,
    dst: *mut u32,
    dst_len: usize,
) -> i32 {
    let p = unsafe { bytes_from_raw(pairs, pairs_len) };
    let pal = unsafe { bytes_from_raw(palette, palette_len) };
    let r = if rows_len == 0 || rows.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(rows, rows_len) }
    };
    let d = if dst_len == 0 || dst.is_null() {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(dst, dst_len) }
    };
    i32::from(plt::decode_plt_composite(p, pal, r, d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_plt_null_and_roundtrip() {
        let mut h = PltHeader::default();
        assert_eq!(unsafe { cxrs_plt_parse(ptr::null(), 0, &mut h) }, 0);
        assert_eq!(unsafe { cxrs_plt_strays(ptr::null(), 0, 10) }, -1);
        assert_eq!(unsafe { cxrs_plt_layer_mask(ptr::null(), 0, ptr::null_mut()) }, 0);
        let mut dst = [0u8; 4];
        assert_eq!(
            unsafe { cxrs_plt_unrle(ptr::null(), 0, dst.as_mut_ptr(), dst.len(), ptr::null_mut(), ptr::null_mut()) },
            PltErr::RleEndedEarly as u8
        );
    }
}
