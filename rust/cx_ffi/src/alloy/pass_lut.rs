//! The 3D colour LUT's C ABI (`cx_alloy::lut`), for the shim's `LutPass`: each asset decoded once into a cube the
//! frame names by id, then one call a frame for the resolve's two volumes.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::lut::{LUT, LutFrame, LutLoadOut, LutOut, decode};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Decodes one LUT asset (`raw`, `raw_len` bytes; `kind` `cx_core::alloy::pass::lut::KIND_CUBE` or `KIND_TGA`)
/// named `name` (`name_len` bytes, the volume's label) and keeps it: the cube's id (never 0), or 0 with why in
/// `out.decode`. Cold: allocates the texels.
///
/// # Safety
/// `name` readable for `name_len` bytes and `raw` for `raw_len` (either null when 0); `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lut_load(
    name: *const u8,
    name_len: usize,
    raw: *const u8,
    raw_len: usize,
    kind: u8,
    out: *mut LutLoadOut,
) -> u32 {
    if !out_ok(out) || (name.is_null() && name_len != 0) || (raw.is_null() && raw_len != 0) {
        return 0;
    }
    let name: &[u8] = if name_len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(name, name_len) } };
    let raw: &[u8] = if raw_len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(raw, raw_len) } };
    let (d, texels) = decode(raw, kind);
    let id = LUT.lock().insert(name, &d, texels);
    unsafe { out.write(LutLoadOut { decode: d, id }) };
    id
}

/// Forgets cube `id` (a volume made of it serves on until evicted).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_lut_drop(id: u32) {
    LUT.lock().drop_cube(id);
}

/// Forgets every cube (the content changed).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_lut_clear() {
    LUT.lock().clear();
}

/// This frame's volumes for `frame.lane`, answered in `*out` (its `cx_alloy::status` code also returned): READY
/// with the volumes and their terms, IDLE for none, NEED_ROOM (make room and call again with `last_try`).
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lut_prepare(dev: *const Device, frame: *const LutFrame, out: *mut LutOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = LutOut::default();
    LUT.lock().prepare(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Destroys the volumes `lane` holds on `dev` and starts its fade over (the GPU golden's cleanup).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_lut_release(dev: *const Device, lane: u8) {
    if let Some(d) = unsafe { dev_in(dev) } {
        LUT.lock().release(d, lane);
    }
}

/// The byte size of a mirrored struct, for the shim's mirror check: 0 `LutFrame`, 1 `LutOut`, 2 `LutLoadOut`; 0 for
/// another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_lut_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<LutFrame>(),
        1 => size_of::<LutOut>(),
        2 => size_of::<LutLoadOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = LutFrame::default();
        let mut o = LutOut::default();
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_lut_prepare(null, &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_lut_prepare(null, &f, core::ptr::null_mut()) }, cx_alloy::status::FAILED);
        let mut l = LutLoadOut::default();
        assert_eq!(unsafe { cxrs_alloy_lut_load(null_name(), 0, null_name(), 4, 0, &mut l) }, 0);
        assert_eq!(unsafe { cxrs_alloy_lut_load(null_name(), 0, null_name(), 0, 0, core::ptr::null_mut()) }, 0);
        unsafe { cxrs_alloy_lut_release(null, 0) };
        let sizes = [0, 1, 2, 3].map(|w| cxrs_alloy_lut_abi_size(w));
        assert_eq!(sizes, [32, 76, 52, 0]);
    }

    #[test]
    fn a_bad_asset_answers_why() {
        let mut l = LutLoadOut::default();
        let raw = b"LUT_3D_SIZE 2\n";
        assert_eq!(unsafe { cxrs_alloy_lut_load(null_name(), 0, raw.as_ptr(), raw.len(), 0, &mut l) }, 0);
        assert_eq!(l.decode.err, cx_core::alloy::pass::lighting::LUT_ERR_TRUNCATED);
    }

    fn null_name() -> *const u8 {
        core::ptr::null()
    }
}
