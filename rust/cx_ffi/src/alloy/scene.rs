//! C ABI of the scene database (`cx_host::services::alloy::scene`), C# side `managed/Framework/RustHost.Scene.cs`.

use core::ffi::c_void;

use cx_core::alloy::db::scene_columns::COLUMNS;
use cx_host::services::alloy::scene::scene;

/// One lent column: its C# field's name, zero-padded, where it starts, and its shape.
#[repr(C)]
pub struct SceneColumnDesc {
    pub name: [u8; 32],
    pub at: *mut c_void,
    pub len: i32,
    pub bytes: i32,
}

/// Describes every column into `out` and returns how many there are; with `cap` too small it writes none of them.
///
/// # Safety
/// `out` is null or has room for `cap` descriptors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_columns(out: *mut SceneColumnDesc, cap: i32) -> i32 {
    let held = scene();
    if !out.is_null() && usize::try_from(cap).is_ok_and(|n| n >= COLUMNS.len()) {
        for (k, c) in COLUMNS.iter().enumerate() {
            let mut name = [0u8; 32];
            name[..c.name.len()].copy_from_slice(c.name.as_bytes());
            let at = held.column(k).unwrap_or(core::ptr::null_mut()).cast();
            // SAFETY: `k` is below `cap`, which the caller vouches for.
            unsafe { out.add(k).write(SceneColumnDesc { name, at, len: c.len() as i32, bytes: c.bytes as i32 }) };
        }
    }
    COLUMNS.len() as i32
}
