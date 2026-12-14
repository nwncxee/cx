use cx_core::ui::atlas_shelf::{ShelfPacker, ShelfPlace};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_shelf_init(side: i32, pad: i32, out: *mut ShelfPacker) -> u8 {
    if side < 0 || side > 16_384 || pad < 0 || pad > 64 || out.is_null() {
        return 0;
    }
    unsafe {
        *out = ShelfPacker::new(side, pad);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shelf_try_place(
    s: *mut ShelfPacker,
    w: i32,
    h: i32,
    out: *mut ShelfPlace,
) -> u8 {
    let fail = ShelfPlace::default();
    if s.is_null() || w < 0 || w > 16_384 || h < 0 || h > 16_384 {
        if !out.is_null() {
            unsafe { *out = fail; }
        }
        return 0;
    }
    let st = unsafe { &mut *s };
    if st.side < 0 || st.side > 16_384 || st.pad < 0 || st.pad > 64
        || st.x < 0 || st.x > st.side + st.pad
        || st.y < 0 || st.y > st.side + st.pad
        || st.row_h < 0 || st.y + st.row_h > st.side
    {
        if !out.is_null() {
            unsafe { *out = fail; }
        }
        return 0;
    }
    let res = st.try_place(w, h);
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_shelf_pack_roundtrip() {
        unsafe {
            let mut s = ShelfPacker::new(0, 0);
            assert_eq!(cxrs_shelf_init(64, 8, &mut s), 1);
            let mut p = ShelfPlace::default();
            assert_eq!(cxrs_shelf_try_place(&mut s, 20, 10, &mut p), 1);
            assert_eq!((p.x, p.y), (0, 0));
            assert_eq!(cxrs_shelf_try_place(&mut s, 30, 12, &mut p), 1);
            assert_eq!((p.x, p.y), (28, 0));
        }
    }
}
