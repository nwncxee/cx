//! The machine's Vulkan loader.
//!
//! Linux: `libvulkan.so.1` by name (then `libvulkan.so`, the development link), then each of [`LOADER_PATHS`] by
//! absolute path (a nix build shell's glibc resolves no soname). Windows: `vulkan-1.dll` by name only, and its
//! first answer is final.

use super::dylib::Library;
use ash::vk;
use core::ffi::CStr;

/// Where Linux distributions keep the loader, most common first.
pub const LOADER_PATHS: [&str; 4] = [
    "/usr/lib/libvulkan.so.1",
    "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
    "/usr/lib64/libvulkan.so.1",
    "/run/opengl-driver/lib/libvulkan.so.1",
];

/// The loader's leaf names, tried through the OS search before any absolute path.
#[cfg(windows)]
const LOADER_NAMES: [&CStr; 1] = [c"vulkan-1.dll"];
/// The loader's leaf names, tried through the OS search before any absolute path.
#[cfg(not(windows))]
const LOADER_NAMES: [&CStr; 2] = [c"libvulkan.so.1", c"libvulkan.so"];

/// The opened loader: the ash entry built from its `vkGetInstanceProcAddr` (`ash::Entry::from_static_fn`; ash's
/// `loaded` feature is off). The library behind it is not held: a [`Library`] is never closed, so the entry's
/// function pointers stay good for the session.
pub struct Vulkan {
    pub(crate) entry: ash::Entry,
}

/// Opens the loader and resolves `vkGetInstanceProcAddr`; `Err` carries `ERROR_INITIALIZATION_FAILED` when no
/// loader opens, or the result `vkEnumerateInstanceVersion` refused with.
///
/// The first attempt's result is the one reported when every attempt fails, and Windows stops at the first
/// attempt whatever it answered. A path that does not exist is skipped without a load.
pub fn open() -> Result<Vulkan, vk::Result> {
    let mut first: Option<vk::Result> = None;
    for name in LOADER_NAMES {
        match attempt(Library::open_by_name(name)) {
            Ok(v) => return Ok(v),
            Err(e) => {
                first.get_or_insert(e);
            }
        }
        if cfg!(windows) {
            return Err(first.unwrap_or(vk::Result::ERROR_INITIALIZATION_FAILED));
        }
    }
    if !cfg!(windows) {
        for path in LOADER_PATHS {
            if !cx_host::platform::fs_os::path_exists(path) {
                continue;
            }
            if let Ok(v) = attempt(Library::open(path)) {
                return Ok(v);
            }
        }
    }
    Err(first.unwrap_or(vk::Result::ERROR_INITIALIZATION_FAILED))
}

/// One initialize attempt over an opened (or refused) library: a missing library or export is
/// `ERROR_INITIALIZATION_FAILED`.
fn attempt(lib: Option<Library>) -> Result<Vulkan, vk::Result> {
    let lib = lib.ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
    let gipa = lib.sym(c"vkGetInstanceProcAddr").ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
    // SAFETY: `gipa` is the loader's exported `vkGetInstanceProcAddr`, whose C prototype is
    // `PFN_vkGetInstanceProcAddr` (system ABI); a data pointer and a function pointer have one size here.
    let get_instance_proc_addr = unsafe {
        core::mem::transmute::<*mut core::ffi::c_void, vk::PFN_vkGetInstanceProcAddr>(gipa.as_ptr())
    };
    // SAFETY: the function pointer comes from a library that is never closed (`Library` has no close), so it
    // outlives the entry; ash resolves the global commands through it.
    let entry = unsafe { ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr }) };
    // SAFETY: a global command with no precondition, resolved through the loader's own `vkGetInstanceProcAddr`;
    // a loader older than 1.1 has no such command, which ash answers with `Ok(None)`.
    unsafe { entry.try_enumerate_instance_version() }?;
    Ok(Vulkan { entry })
}

/// The loader's instance version (`vkEnumerateInstanceVersion`; 1.0 when the loader predates it).
pub fn instance_version(v: &Vulkan) -> u32 {
    // SAFETY: a global command with no precondition, through the entry `open` built from a live loader.
    match unsafe { v.entry.try_enumerate_instance_version() } {
        Ok(Some(version)) => version,
        _ => vk::API_VERSION_1_0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_paths_are_absolute_loader_sonames() {
        for p in LOADER_PATHS {
            assert!(p.starts_with('/'));
            assert!(p.ends_with("/libvulkan.so.1"));
        }
    }

    #[test]
    fn a_missing_library_is_initialization_failed() {
        assert_eq!(attempt(None).err(), Some(vk::Result::ERROR_INITIALIZATION_FAILED));
    }

    /// Host state, not our code: a machine with no loader answers `ERROR_INITIALIZATION_FAILED`, one with a
    /// loader answers a 1.x version.
    #[cfg(not(miri))]
    #[test]
    fn the_loader_opens_or_reports_initialization_failed() {
        match open() {
            Ok(v) => assert!(vk::api_version_major(instance_version(&v)) >= 1),
            Err(e) => assert_eq!(e, vk::Result::ERROR_INITIALIZATION_FAILED),
        }
    }
}
