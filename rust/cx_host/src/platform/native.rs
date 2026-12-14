//! Native engine C++/CRT data structure bridges (mirrors `managed/Framework/Native.cs`).

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;

/// Decoded parts of a callee-allocated C++ `std::string` (`sret` buffer).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StdStringParts {
    pub buf: *const u8,
    pub len: u32,
    pub _pad: u32,
    pub heap: *mut u8,
}

/// Unpack an MSVC x64 `std::string` (`{sso|ptr@0, len@0x10, cap@0x18}`, big blocks >= 4096 park raw at `ptr[-1]`).
///
/// # Safety
/// `s` must point to an initialized 32-byte MSVC `std::string` representation.
pub unsafe fn std_string_parts_msvc(s: *const u8) -> StdStringParts {
    if s.is_null() {
        return StdStringParts {
            buf: core::ptr::null(),
            len: 0,
            _pad: 0,
            heap: core::ptr::null_mut(),
        };
    }
    // SAFETY: Caller guarantees `s` points to a valid 32-byte MSVC std::string.
    let cap = unsafe { core::ptr::read_unaligned(s.add(0x18).cast::<u64>()) };
    let len = unsafe { core::ptr::read_unaligned(s.add(0x10).cast::<u64>()) } as u32;
    if cap < 16 {
        return StdStringParts {
            buf: s,
            len,
            _pad: 0,
            heap: core::ptr::null_mut(),
        };
    }
    // SAFETY: Non-SSO MSVC string stores data pointer at offset 0.
    let p = unsafe { core::ptr::read_unaligned(s.cast::<*mut u8>()) };
    let heap = if cap.saturating_add(1) >= 4096 && !p.is_null() {
        // SAFETY: MSVC big-block allocations (>4095) store the base allocation pointer at `p[-1]`.
        unsafe { core::ptr::read_unaligned(p.cast::<*mut u8>().sub(1)) }
    } else {
        p
    };
    StdStringParts {
        buf: p,
        len,
        _pad: 0,
        heap,
    }
}

/// Unpack a libstdc++ x64 `std::string` (`{ptr@0, len@8, sso@0x10}`).
///
/// # Safety
/// `s` must point to an initialized 32-byte libstdc++ `std::string` representation.
pub unsafe fn std_string_parts_libstdcxx(s: *const u8) -> StdStringParts {
    if s.is_null() {
        return StdStringParts {
            buf: core::ptr::null(),
            len: 0,
            _pad: 0,
            heap: core::ptr::null_mut(),
        };
    }
    // SAFETY: Caller guarantees `s` points to a valid 32-byte libstdc++ std::string.
    let q = unsafe { core::ptr::read_unaligned(s.cast::<*mut u8>()) };
    let len = unsafe { core::ptr::read_unaligned(s.add(8).cast::<u64>()) } as u32;
    let inline_buf = unsafe { s.add(0x10) };
    let heap = if q == inline_buf as *mut u8 {
        core::ptr::null_mut()
    } else {
        q
    };
    StdStringParts {
        buf: q,
        len,
        _pad: 0,
        heap,
    }
}

/// Unpack a target-native `std::string` using MSVC layout on Windows and libstdc++ elsewhere.
///
/// # Safety
/// `s` must point to an initialized 32-byte `std::string` matching `is_windows`.
pub unsafe fn std_string_parts(s: *const u8, is_windows: bool) -> StdStringParts {
    if is_windows {
        unsafe { std_string_parts_msvc(s) }
    } else {
        unsafe { std_string_parts_libstdcxx(s) }
    }
}

/// Default `MaxExoLen` bound (10 MiB) matching `Native.cs`.
pub const MAX_EXO_LEN: usize = 10 * 1024 * 1024;

/// Bounded NUL-terminated engine char reader (`slice`, `was_cut`).
///
/// # Safety
/// If `text` is non-null, it must be readable up to its first NUL byte or `max_len` bytes.
pub unsafe fn c_chars<'a>(text: *const u8, max_len: usize) -> (&'a [u8], bool) {
    if text.is_null() {
        return (&[], false);
    }
    let mut n = 0usize;
    // SAFETY: Caller guarantees readable bytes up to NUL or `max_len`.
    while n < max_len && unsafe { *text.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: Measured `n` non-NUL readable bytes.
    (unsafe { core::slice::from_raw_parts(text, n) }, n == max_len)
}

/// Read the raw codepage bytes of a `CExoString` `{char* buf@0; u32 len@8}`, clamped at `max_len`.
///
/// # Safety
/// If `exo` is non-null, it must point to a readable `CExoString` whose buffer covers `min(len, max_len)`.
pub unsafe fn read_exo_bytes<'a>(exo: *const u8, max_len: usize) -> (&'a [u8], bool) {
    if exo.is_null() {
        return (&[], false);
    }
    // SAFETY: CExoString stores buf pointer at 0 and u32 length at 8.
    let buf = unsafe { core::ptr::read_unaligned(exo.cast::<*const u8>()) };
    let raw_len = unsafe { core::ptr::read_unaligned(exo.add(8).cast::<u32>()) } as usize;
    if buf.is_null() || raw_len == 0 {
        return (&[], false);
    }
    let was_cut = raw_len > max_len;
    let clamped = if was_cut { max_len } else { raw_len };
    // SAFETY: Caller guarantees `buf` is valid for `clamped` bytes.
    (unsafe { core::slice::from_raw_parts(buf, clamped) }, was_cut)
}

/// Trim trailing NUL bytes from a fixed-width engine char field (`CResRef`, GFF label).
pub fn fixed_text_bytes(field: &[u8]) -> &[u8] {
    match field.iter().position(|&b| b == 0) {
        Some(n) => &field[..n],
        None => field,
    }
}

/// Transcode UTF-8 bytes into the engine's active codepage via `Encoding::FromUTF8` when resolved.
pub fn engine_bytes(utf8: &[u8]) -> Vec<u8> {
    let Some(from_utf8) = crate::engine::engine_gen::fns::encoding_from_utf8() else {
        return utf8.to_vec();
    };
    let Some(op_delete) = crate::engine::engine_gen::fns::operator_delete() else {
        return utf8.to_vec();
    };
    let mut nul = Vec::with_capacity(utf8.len() + 1);
    nul.extend_from_slice(utf8);
    nul.push(0);
    let mut s = AlignedStdString([0u8; 32]);
    unsafe { from_utf8(s.0.as_mut_ptr(), nul.as_mut_ptr(), 0) };
    let parts = unsafe { std_string_parts(s.0.as_ptr(), cfg!(target_os = "windows")) };
    let out = if !parts.buf.is_null() && parts.len > 0 {
        unsafe { core::slice::from_raw_parts(parts.buf, parts.len as usize) }.to_vec()
    } else {
        Vec::new()
    };
    if !parts.heap.is_null() {
        unsafe { op_delete(parts.heap as usize as isize) };
    }
    out
}

/// Decode engine codepage bytes to UTF-8 via `Encoding::SingleCharToUTF8` (or UTF-8 when valid on POSIX).
pub fn decode_engine_bytes_to_utf8(raw: &[u8]) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if raw.is_ascii() {
        return String::from(core::str::from_utf8(raw).unwrap_or(""));
    }
    if !cfg!(target_os = "windows")
        && let Ok(utf8) = core::str::from_utf8(raw)
    {
        return String::from(utf8);
    }
    if let Some(to_cp) = crate::engine::engine_gen::fns::encoding_single_char_to_utf8() {
        let mut out = String::with_capacity(raw.len() * 2);
        for &b in raw {
            if b < 0x80 {
                out.push(b as char);
            } else {
                let cp = unsafe { to_cp(b, 0) } as u32;
                out.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
        }
        return out;
    }
    if let Ok(utf8) = core::str::from_utf8(raw) {
        String::from(utf8)
    } else {
        raw.iter().map(|&b| b as char).collect()
    }
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MultiByteToWideChar(
        code_page: u32,
        dw_flags: u32,
        lp_multi_byte_str: *const u8,
        cb_multi_byte: i32,
        lp_wide_char_str: *mut u16,
        cch_wide_char: i32,
    ) -> i32;
}

/// Decode an engine filesystem path (`CExoBase::UserDir`, `GetAliasPath`, etc.) to UTF-8.
///
/// Tries valid UTF-8 first on both OSes; on Windows falls back to `CP_ACP` via `MultiByteToWideChar`,
/// otherwise falls back to `Encoding::SingleCharToUTF8` / Latin-1.
pub fn decode_engine_path_to_utf8(raw: &[u8]) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = core::str::from_utf8(raw) {
        return String::from(utf8);
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(len) = i32::try_from(raw.len()) {
            let need = unsafe {
                MultiByteToWideChar(0, 0, raw.as_ptr(), len, core::ptr::null_mut(), 0)
            };
            if need > 0 {
                let mut wide = alloc::vec![0u16; need as usize];
                let got = unsafe {
                    MultiByteToWideChar(0, 0, raw.as_ptr(), len, wide.as_mut_ptr(), need)
                };
                if got > 0 {
                    return String::from_utf16_lossy(&wide[..got as usize]);
                }
            }
        }
    }
    decode_engine_bytes_to_utf8(raw)
}

/// Destroy an engine-allocated `CExoString` and zero its 16-byte shell.
///
/// # Safety
/// `exo` must be null or point to a valid 16-byte `CExoString`.
pub unsafe fn destroy_exo_string(exo: *mut c_void) {
    if exo.is_null() {
        return;
    }
    if let Some(dtor) = crate::engine::engine_gen::fns::exo_string_dtor() {
        unsafe { dtor(exo as usize as isize) };
        unsafe { core::ptr::write_bytes(exo.cast::<u8>(), 0, 16) };
    }
}

/// Scratch allocation size for one heap-allocated `CExoString` shell (`sizeof == 16` + 16 bytes slack).
pub const EXO_SCRATCH: usize = 32;

#[repr(C, align(8))]
struct AlignedStdString([u8; 32]);

#[repr(C, align(8))]
struct AlignedExoScratch([u8; EXO_SCRATCH]);

/// Initialize a pre-allocated 16-byte `CExoString` shell from raw engine bytes without codepage transcoding.
///
/// # Safety
/// `exo` must be null or point to at least 16 writable bytes.
pub unsafe fn init_exo_raw_bytes(exo: *mut c_void, raw: &[u8]) {
    if exo.is_null() {
        return;
    }
    unsafe { core::ptr::write_bytes(exo.cast::<u8>(), 0, 16) };
    let Some(init) = crate::engine::engine_gen::fns::exo_string_init() else {
        return;
    };
    if raw.is_empty() {
        let mut empty = [0u8; 1];
        unsafe { init(exo as usize as isize, empty.as_mut_ptr(), 0) };
    } else {
        unsafe { init(exo as usize as isize, raw.as_ptr().cast_mut(), raw.len() as u32) };
    }
}

/// Build a heap-allocated `CExoString` shell initialized from raw bytes without codepage transcoding.
/// Caller owns the returned pointer and must release it with [`free_exo_string`] or [`free_exo_string_shell_only`].
pub fn new_exo_raw_string(raw: &[u8]) -> *mut c_void {
    let exo = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(AlignedExoScratch([0u8; EXO_SCRATCH])))
        .cast::<c_void>();
    unsafe { init_exo_raw_bytes(exo, raw) };
    exo
}

/// Build a heap-allocated `CExoString` shell initialized via `Encoding::FromUTF8` + `ExoStringInit`.
/// Caller owns the returned pointer and must release it with [`free_exo_string`] or [`free_exo_string_shell_only`].
pub fn new_exo_string(utf8: &[u8]) -> *mut c_void {
    let bytes = engine_bytes(utf8);
    new_exo_raw_string(&bytes)
}

/// Destroy an owned `CExoString` via `ExoStringDtor` (when resolved) and free its scratch allocation.
///
/// # Safety
/// `exo` must be null or a live pointer returned by [`new_exo_string`].
pub unsafe fn free_exo_string(exo: *mut c_void) {
    if exo.is_null() {
        return;
    }
    if let Some(dtor) = crate::engine::engine_gen::fns::exo_string_dtor() {
        unsafe { dtor(exo as usize as isize) };
    }
    drop(unsafe { alloc::boxed::Box::from_raw(exo.cast::<AlignedExoScratch>()) });
}

/// Free only the [`new_exo_string`] shell allocation without running `ExoStringDtor`.
///
/// Used on Win64 after passing a `CExoString` by value to an engine callee that destroys its copy.
///
/// # Safety
/// `exo` must be null or a live pointer returned by [`new_exo_string`] whose internal buffer was already freed.
pub unsafe fn free_exo_string_shell_only(exo: *mut c_void) {
    if exo.is_null() {
        return;
    }
    drop(unsafe { alloc::boxed::Box::from_raw(exo.cast::<AlignedExoScratch>()) });
}

/// RAII handle around a [`new_exo_string`] allocation.
pub struct OwnedExoString(*mut c_void);

impl OwnedExoString {
    #[inline]
    pub fn new(utf8: &[u8]) -> Self {
        Self(new_exo_string(utf8))
    }

    #[inline]
    pub fn new_raw(raw: &[u8]) -> Self {
        Self(new_exo_raw_string(raw))
    }

    #[inline]
    pub fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    #[inline]
    pub fn as_isize(&self) -> isize {
        self.0 as usize as isize
    }

    #[inline]
    pub fn into_raw(mut self) -> *mut c_void {
        let p = self.0;
        self.0 = core::ptr::null_mut();
        p
    }

    /// Drop only the shell allocation without running `ExoStringDtor`.
    #[inline]
    pub fn drop_shell_only(mut self) {
        let p = self.0;
        self.0 = core::ptr::null_mut();
        unsafe { free_exo_string_shell_only(p) };
    }
}

impl Drop for OwnedExoString {
    #[inline]
    fn drop(&mut self) {
        let p = self.0;
        self.0 = core::ptr::null_mut();
        unsafe { free_exo_string(p) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_and_libstdcxx_std_string_layouts_work_under_miri() {
        assert_eq!(core::mem::size_of::<StdStringParts>(), 24);
        unsafe {
            let mut s = [0u8; 32];
            // MSVC SSO
            s[0] = b'a';
            s[1] = b'b';
            core::ptr::write_unaligned(s.as_mut_ptr().add(0x10).cast::<u64>(), 2);
            core::ptr::write_unaligned(s.as_mut_ptr().add(0x18).cast::<u64>(), 15);
            let p = std_string_parts(s.as_ptr(), true);
            assert_eq!(p.buf, s.as_ptr());
            assert_eq!(p.len, 2);
            assert!(p.heap.is_null());

            // MSVC normal heap
            let mut heap_buf = [0u8; 24];
            let heap_ptr = (&raw mut heap_buf).cast::<u8>();
            let s_ptr = (&raw mut s).cast::<u8>();
            core::ptr::write_unaligned(s_ptr.cast::<*mut u8>(), heap_ptr);
            core::ptr::write_unaligned(s_ptr.add(0x10).cast::<u64>(), 20);
            core::ptr::write_unaligned(s_ptr.add(0x18).cast::<u64>(), 31);
            let p = std_string_parts(s_ptr, true);
            assert_eq!(p.buf, heap_ptr);
            assert_eq!(p.len, 20);
            assert_eq!(p.heap, heap_ptr);

            // MSVC >= 4096 un-adjusts base pointer via ptr[-1]
            let mut raw = [0u8; 16];
            let raw_ptr = (&raw mut raw).cast::<u8>();
            let mut big = [0u8; 16];
            let big_ptr = (&raw mut big).cast::<u8>();
            let adj = big_ptr.add(8);
            core::ptr::write_unaligned(big_ptr.cast::<*mut u8>(), raw_ptr);
            core::ptr::write_unaligned(s_ptr.cast::<*mut u8>(), adj);
            core::ptr::write_unaligned(s_ptr.add(0x10).cast::<u64>(), 4095);
            core::ptr::write_unaligned(s_ptr.add(0x18).cast::<u64>(), 4095);
            let p = std_string_parts(s_ptr, true);
            assert_eq!(p.buf, adj);
            assert_eq!(p.len, 4095);
            assert_eq!(p.heap, raw_ptr);

            // libstdc++ SSO
            let inline_ptr = s_ptr.add(0x10);
            core::ptr::write_unaligned(s_ptr.cast::<*mut u8>(), inline_ptr);
            core::ptr::write_unaligned(s_ptr.add(8).cast::<u64>(), 2);
            *inline_ptr = b'a';
            *inline_ptr.add(1) = b'b';
            let p = std_string_parts(s_ptr, false);
            assert_eq!(p.buf, inline_ptr);
            assert_eq!(p.len, 2);
            assert!(p.heap.is_null());

            // libstdc++ heap
            core::ptr::write_unaligned(s_ptr.cast::<*mut u8>(), heap_ptr);
            core::ptr::write_unaligned(s_ptr.add(8).cast::<u64>(), 20);
            let p = std_string_parts(s_ptr, false);
            assert_eq!(p.buf, heap_ptr);
            assert_eq!(p.len, 20);
            assert_eq!(p.heap, heap_ptr);

            // C strings + CExoString clamp
            let nul = *b"NWN\0!";
            let (slice, cut) = c_chars(nul.as_ptr(), MAX_EXO_LEN);
            assert_eq!(slice, b"NWN");
            assert!(!cut);
            let (_, cut2) = c_chars(nul.as_ptr(), 2);
            assert!(cut2);

            // OwnedExoString + shell_only drop cleanly without engine symbols resolved.
            let exo_a = OwnedExoString::new(b"CX_ENABLED");
            assert!(!exo_a.as_ptr().is_null());
            assert_eq!(exo_a.as_isize(), exo_a.as_ptr() as usize as isize);
            drop(exo_a);

            let exo_b = OwnedExoString::new(b"");
            exo_b.drop_shell_only();

            let raw = new_exo_string(b"raw");
            free_exo_string(raw);
            free_exo_string(core::ptr::null_mut());
            free_exo_string_shell_only(core::ptr::null_mut());
        }
    }
}
