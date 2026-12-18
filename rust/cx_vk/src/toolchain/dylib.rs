//! Opening a shared library by path and resolving its exports: `dlopen`/`dlsym` on Linux,
//! `LoadLibraryW`/`GetProcAddress` on Windows. `cx_host` has no public loader (it finds exports in the
//! process image only), so this is the one place cx_vk opens a library.
//!
//! A [`Library`] is never closed: the toolchain keeps every library for the session, so a symbol resolved
//! from it stays valid for `'static`.
//!
//! Under Miri nothing is opened (there is no loader to call): [`Library::open`] and
//! [`Library::open_by_name`] answer `None`.

use core::ffi::{c_void, CStr};
use core::ptr::NonNull;

/// An opened shared library. `Send + Sync`: the handle is an immutable token the OS accepts from any thread.
pub struct Library {
    handle: NonNull<c_void>,
}

// SAFETY: a dlopen/LoadLibrary handle is a process-wide token; resolving symbols from it is thread-safe.
unsafe impl Send for Library {}
// SAFETY: as above; `Library` has no interior mutability.
unsafe impl Sync for Library {}

impl Library {
    /// Opens the library at the absolute `path` (UTF-8; converted to the OS's encoding without allocating past
    /// one buffer), or `None` when the OS refuses it. Linux: `RTLD_NOW | RTLD_LOCAL`. Windows:
    /// `LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH` so the library's own dependencies resolve beside it.
    /// A path holding a NUL is refused without calling the OS.
    pub fn open(path: &str) -> Option<Library> {
        if path.is_empty() || path.bytes().any(|b| b == 0) {
            return None;
        }
        os::open_path(path).map(|handle| Library { handle })
    }

    /// Opens a library by leaf name through the OS search (the Vulkan loader: `libvulkan.so.1`,
    /// `vulkan-1.dll`).
    pub fn open_by_name(name: &CStr) -> Option<Library> {
        if name.is_empty() {
            return None;
        }
        os::open_name(name).map(|handle| Library { handle })
    }

    /// The address of export `name`, or `None` when the library has none.
    pub fn sym(&self, name: &CStr) -> Option<NonNull<c_void>> {
        os::sym(self.handle, name)
    }

    /// The OS's last loader error, for a refusal message (`dlerror`; `GetLastError` formatted as a number).
    /// Writes nothing when the OS has none to give.
    pub fn last_error(out: &mut crate::error::LineBuf) {
        os::last_error(out);
    }
}

/// Writes `bytes` as text, each invalid UTF-8 sequence as U+FFFD (a loader message is in the C locale's bytes).
#[cfg_attr(any(windows, miri), allow(dead_code))]
fn write_lossy(out: &mut crate::error::LineBuf, bytes: &[u8]) {
    use core::fmt::Write;
    for chunk in bytes.utf8_chunks() {
        let _ = out.write_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            let _ = out.write_char(char::REPLACEMENT_CHARACTER);
        }
    }
}

#[cfg(all(not(windows), not(miri)))]
mod os {
    use alloc::vec::Vec;
    use core::ffi::{c_char, c_int, c_void, CStr};
    use core::ptr::NonNull;

    /// `dlfcn.h` on glibc and musl.
    const RTLD_NOW: c_int = 2;
    const RTLD_LOCAL: c_int = 0;

    #[link(name = "c")]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    pub(super) fn open_path(path: &str) -> Option<NonNull<c_void>> {
        let mut z: Vec<u8> = Vec::with_capacity(path.len() + 1);
        z.extend_from_slice(path.as_bytes());
        z.push(0);
        // SAFETY: `z` is NUL-terminated with no interior NUL (`Library::open` refused those) and outlives the
        // call; dlopen copies what it keeps.
        NonNull::new(unsafe { dlopen(z.as_ptr().cast(), RTLD_NOW | RTLD_LOCAL) })
    }

    pub(super) fn open_name(name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: `name` is a valid C string for the call's duration.
        NonNull::new(unsafe { dlopen(name.as_ptr(), RTLD_NOW | RTLD_LOCAL) })
    }

    pub(super) fn sym(handle: NonNull<c_void>, name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: `handle` came from a successful dlopen and is never closed; `name` is a valid C string.
        NonNull::new(unsafe { dlsym(handle.as_ptr(), name.as_ptr()) })
    }

    pub(super) fn last_error(out: &mut crate::error::LineBuf) {
        // SAFETY: dlerror takes no argument; it returns null or a NUL-terminated string valid until the next
        // dl* call on this thread, and it is read before any.
        let p = unsafe { dlerror() };
        if p.is_null() {
            return;
        }
        // SAFETY: non-null, NUL-terminated (dlerror's contract) and not freed while borrowed here.
        let text = unsafe { CStr::from_ptr(p) };
        super::write_lossy(out, text.to_bytes());
    }
}

#[cfg(all(windows, not(miri)))]
mod os {
    use alloc::vec::Vec;
    use core::ffi::{c_char, c_void, CStr};
    use core::ptr::NonNull;

    /// Resolve the library's own dependencies from its folder first (`libloaderapi.h`).
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(lp_lib_file_name: *const u16, h_file: *mut c_void, dw_flags: u32) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        let mut w: Vec<u16> = Vec::with_capacity(s.len() + 1);
        w.extend(s.encode_utf16());
        w.push(0);
        w
    }

    pub(super) fn open_path(path: &str) -> Option<NonNull<c_void>> {
        // ALTERED_SEARCH_PATH requires an absolute path; a backslash path is what the flag documents.
        let w = wide(path);
        // SAFETY: `w` is NUL-terminated UTF-16 with no interior NUL and outlives the call; `h_file` must be null.
        NonNull::new(unsafe { LoadLibraryExW(w.as_ptr(), core::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) })
    }

    pub(super) fn open_name(name: &CStr) -> Option<NonNull<c_void>> {
        let Ok(text) = name.to_str() else { return None };
        let w = wide(text);
        // SAFETY: as `open_path`; flags 0 is the standard search, which a bare leaf name gets.
        NonNull::new(unsafe { LoadLibraryExW(w.as_ptr(), core::ptr::null_mut(), 0) })
    }

    pub(super) fn sym(handle: NonNull<c_void>, name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: `handle` is a module LoadLibraryExW returned and nothing frees; `name` is a valid C string.
        NonNull::new(unsafe { GetProcAddress(handle.as_ptr(), name.as_ptr()) })
    }

    pub(super) fn last_error(out: &mut crate::error::LineBuf) {
        use core::fmt::Write;
        // SAFETY: GetLastError reads this thread's last-error value; no argument, no precondition.
        let code = unsafe { GetLastError() };
        if code != 0 {
            let _ = write!(out, "Windows error {code}");
        }
    }
}

#[cfg(miri)]
mod os {
    use core::ffi::{c_void, CStr};
    use core::ptr::NonNull;

    pub(super) fn open_path(_path: &str) -> Option<NonNull<c_void>> {
        None
    }

    pub(super) fn open_name(_name: &CStr) -> Option<NonNull<c_void>> {
        None
    }

    pub(super) fn sym(_handle: NonNull<c_void>, _name: &CStr) -> Option<NonNull<c_void>> {
        None
    }

    pub(super) fn last_error(_out: &mut crate::error::LineBuf) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LineBuf;

    #[test]
    fn a_path_with_a_nul_or_nothing_is_refused_before_the_os() {
        assert!(Library::open("").is_none());
        assert!(Library::open("/nowhere/lib\0x.so").is_none());
        assert!(Library::open_by_name(c"").is_none());
    }

    #[test]
    fn lossy_text_keeps_valid_runs_and_marks_bad_bytes() {
        let mut out = LineBuf::new();
        write_lossy(&mut out, b"no such file\xff: x");
        assert_eq!(out.as_str(), "no such file\u{fffd}: x");
    }

    #[cfg(not(miri))]
    #[test]
    fn a_missing_library_is_none_and_names_why() {
        #[cfg(windows)]
        let path = "C:\\cx-no-such-folder\\cx-no-such-library.dll";
        #[cfg(not(windows))]
        let path = "/cx-no-such-folder/libcx-no-such-library.so";
        assert!(Library::open(path).is_none());
        let mut why = LineBuf::new();
        Library::last_error(&mut why);
        assert!(!why.as_str().is_empty());
    }

    #[cfg(all(not(miri), not(windows)))]
    #[test]
    fn libc_opens_by_name_and_resolves_an_export() {
        let Some(lib) = Library::open_by_name(c"libc.so.6") else { return };
        assert!(lib.sym(c"strlen").is_some());
        assert!(lib.sym(c"cx_no_such_export").is_none());
    }

    #[cfg(all(not(miri), windows))]
    #[test]
    fn kernel32_opens_by_name_and_resolves_an_export() {
        let lib = Library::open_by_name(c"kernel32.dll").expect("kernel32 is always present");
        assert!(lib.sym(c"GetLastError").is_some());
        assert!(lib.sym(c"cx_no_such_export").is_none());
    }
}
