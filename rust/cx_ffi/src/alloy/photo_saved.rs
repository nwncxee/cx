//! C ABI for the skies saved in photo mode (`rust/cx_host/src/services/alloy/photo_saved.rs`): the list, and saving,
//! loading and deleting by name.

use cx_host::services::alloy::sky_engine::{photo_saved_do, photo_saved_name, photo_saved_open, photo_saved_said};

use super::sky_engine::write_out;
use crate::bytes_from_raw;

/// The skies saved in the folder at the UTF-8 path `ptr`, read again: how many. 0 for a path that is not UTF-8.
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_saved_open(ptr: *const u8, len: usize) -> u32 {
    core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }).map_or(0, |dir| photo_saved_open(dir) as u32)
}

/// Saved sky `i`'s name: its length, with as much as fits written to `buf`; 0 past the end.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_saved_name(i: u32, buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(photo_saved_name(i as usize).as_bytes(), buf, cap) }
}

/// Save (`cmd` 0), load (1) or delete (2) the sky called `ptr`: 1 done, 0 refused, 2 when it would lose something and
/// `sure` is 0 (`cxrs_photo_saved_said` says what).
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_saved_do(cmd: u8, ptr: *const u8, len: usize, sure: u8) -> u8 {
    core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }).map_or(0, |name| photo_saved_do(cmd, name, sure != 0))
}

/// What the last `cxrs_photo_saved_do` has to say: its length, with as much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_saved_said(buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(photo_saved_said().as_bytes(), buf, cap) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(cmd: u8, name: &str, sure: u8) -> (u8, String) {
        let r = unsafe { cxrs_photo_saved_do(cmd, name.as_ptr(), name.len(), sure) };
        let mut buf = [0u8; 256];
        let n = unsafe { cxrs_photo_saved_said(buf.as_mut_ptr(), buf.len()) };
        (r, String::from_utf8_lossy(&buf[..n.min(256)]).into_owned())
    }

    #[test]
    fn a_name_that_is_no_file_name_is_refused_and_told_why() {
        let _lock = super::super::sky_engine::SKY_TEST_LOCK.lock();
        for bad in ["", "../x", "nul"] {
            let (r, said) = act(0, bad, 1);
            assert!(r == 0 && !said.is_empty(), "{bad}: {said}");
        }
        assert_eq!(unsafe { cxrs_photo_saved_do(0, [0xffu8].as_ptr(), 1, 1) }, 0);
        assert_eq!(unsafe { cxrs_photo_saved_open([0xffu8].as_ptr(), 1) }, 0);
        assert_eq!(unsafe { cxrs_photo_saved_name(u32::MAX, core::ptr::null_mut(), 0) }, 0);
    }

    #[cfg(not(miri))]
    #[test]
    fn a_sky_is_saved_loaded_and_deleted_and_each_loss_is_asked_about() {
        let _lock = super::super::sky_engine::SKY_TEST_LOCK.lock();
        let tmp = std::env::temp_dir().join(format!("cx-photo-ffi-{}", std::process::id()));
        let dir = tmp.to_string_lossy().into_owned();
        let open = || unsafe { cxrs_photo_saved_open(dir.as_ptr(), dir.len()) };
        use super::super::photo_mode::*;
        cxrs_photo_reset_all();
        assert_eq!(open(), 0);
        cxrs_photo_set_scene(7, 0.5);
        assert_eq!(act(0, "Dawn", 0).0, 1);
        assert_eq!(open(), 1);
        assert_eq!(act(0, "dawn", 0).0, 2, "a sky of that name, in any case, is asked about");
        assert_eq!(act(1, "Dawn", 0).0, 1, "nothing unsaved: no question");
        cxrs_photo_set_scene(7, 0.9);
        assert_eq!(act(1, "Dawn", 0).0, 2);
        assert_eq!(act(1, "Dawn", 1), (1, "Loaded Dawn.".into()));
        let (mut v, mut t) = ([0f32; 12], [0u8; 12]);
        unsafe { cxrs_photo_scene_view(v.as_mut_ptr(), t.as_mut_ptr(), 12) };
        assert_eq!((v[7], t[7]), (0.5, 1));
        assert_eq!(act(1, "Dusk", 1).0, 0);
        assert_eq!((act(2, "Dawn", 0).0, act(2, "Dawn", 1).0, open()), (2, 1, 0));
        cxrs_photo_reset_all();
        cxrs_photo_set_sky(0);
        unsafe { cxrs_photo_saved_open(core::ptr::null(), 0) };
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
