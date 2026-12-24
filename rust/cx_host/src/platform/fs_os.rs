//! Minimal `no_std` + `alloc` cross-platform filesystem, environment, and Windows registry helpers
//! for Steam Workshop discovery and exact-case loose file resolution.

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mtime_ns: i64,
}

/// Stable regular-file identity (`(st_dev, st_ino)` on Linux; `(volume_serial, file_index)` on
/// Windows), preserved across in-directory renames and close/reopen so a logger that closes its
/// handle between flushes can relocate its own part if another client rotates it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileIdentity {
    pub volume: u64,
    pub index: u64,
}

#[inline]
pub fn file_identity_of_path(path: &str) -> Option<FileIdentity> {
    imp::file_identity_of_path(path)
}

#[inline]
pub fn file_identity_of_handle(handle: isize) -> Option<FileIdentity> {
    imp::file_identity_of_handle(handle)
}

#[inline]
pub fn read_file_bytes(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    imp::read_file_bytes(path, max_bytes)
}

#[inline]
pub fn read_file_range(path: &str, offset: u64, len: usize) -> Option<Vec<u8>> {
    imp::read_file_range(path, offset, len)
}

#[inline]
pub fn file_mtime_ns(path: &str) -> Option<i64> {
    imp::file_mtime_ns(path)
}

#[inline]
pub fn file_stat(path: &str) -> Option<(i64, u64)> {
    imp::file_stat(path)
}

#[inline]
pub fn create_dir_all(path: &str) -> bool {
    imp::create_dir_all(path)
}

#[inline]
pub fn write_file_atomic(path: &str, data: &[u8]) -> bool {
    imp::write_file_atomic(path, data)
}

/// Append `data` to `path`, creating it with private (`0600` on Linux) permissions if missing.
/// Refuses symlinks on Linux (`O_NOFOLLOW`). Returns `true` only when all bytes are written.
#[inline]
pub fn append_file_private(path: &str, data: &[u8]) -> bool {
    imp::append_file_private(path, data)
}

/// Create a brand-new file at `path` with private (`0600` on Linux) permissions and write `data`.
/// Fails with `Err(EEXIST)` (`17` on Linux) / `Err(ERROR_FILE_EXISTS)` (`80` on Windows) if `path`
/// already exists, without modifying the existing file. On write failure the newly created file is
/// removed before returning `Err(os_err)`. Miri runs no file system and returns `Err(0)`.
#[inline]
pub fn create_file_private_new(path: &str, data: &[u8]) -> Result<(), i32> {
    imp::create_file_private_new(path, data)
}

/// Deletes the file at `path`. `Err` carries the OS error (`errno`, or `GetLastError` on Windows) for the
/// caller's log line; a file that is already gone is an error like any other. Miri runs no file system and
/// answers `Err(0)`.
#[inline]
pub fn remove_file(path: &str) -> Result<(), i32> {
    imp::remove_file(path)
}

/// Copy the regular file `src` to `dst`, keeping its modification time. `dst` appears whole or not at all (the
/// bytes go through `dst.part`), and one that already exists is left alone: `Err(EEXIST)` on Linux,
/// `ERROR_FILE_EXISTS` or `ERROR_ALREADY_EXISTS` on Windows. Miri runs no file system and answers `Err(0)`.
#[inline]
pub fn copy_file_new(src: &str, dst: &str) -> Result<(), i32> {
    imp::copy_file_new(src, dst)
}

#[inline]
pub fn read_dir(path: &str) -> Option<Vec<DirEntry>> {
    imp::read_dir(path)
}

#[inline]
pub fn path_exists(path: &str) -> bool {
    imp::path_exists(path)
}

#[inline]
pub fn is_dir(path: &str) -> bool {
    imp::is_dir(path)
}

#[inline]
pub fn canonicalize_dir(path: &str) -> String {
    imp::canonicalize_dir(path)
}

#[inline]
pub fn current_exe_dir() -> Option<String> {
    imp::current_exe_dir()
}

#[inline]
pub fn get_env(name: &str) -> Option<String> {
    imp::get_env(name)
}

#[inline]
pub fn windows_steam_registry_paths() -> Vec<String> {
    imp::windows_steam_registry_paths()
}

#[inline]
pub fn engine_fs_path(path: &str) -> String {
    imp::engine_fs_path(path)
}

#[inline]
pub fn engine_fs_path_bytes(path: &str) -> Vec<u8> {
    imp::engine_fs_path_bytes(path)
}

#[cfg(not(miri))]
fn raw_join_sep(dir: &str, name: &str, sep: char) -> String {
    let mut out = String::with_capacity(dir.len() + 1 + name.len());
    out.push_str(dir);
    if !dir.is_empty() && !dir.ends_with('/') && !dir.ends_with('\\') {
        out.push(sep);
    }
    out.push_str(name);
    out
}

#[cfg(all(target_os = "linux", not(miri)))]
#[inline]
fn raw_join_posix(dir: &str, name: &str) -> String {
    raw_join_sep(dir, name, '/')
}

#[cfg(all(target_os = "windows", not(miri)))]
#[inline]
fn raw_join_win(dir: &str, name: &str) -> String {
    raw_join_sep(dir, name, '\\')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchEventKind {
    Changed,
    Removed,
    DirStructureChanged,
    Overflow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEvent {
    pub dir: String,
    pub name: String,
    pub is_dir: bool,
    pub kind: WatchEventKind,
}

pub struct DirWatcher {
    inner: imp::DirWatcherImp,
}

impl DirWatcher {
    pub fn new() -> Option<Self> {
        imp::DirWatcherImp::new().map(|inner| Self { inner })
    }

    pub fn backend_name(&self) -> &'static str {
        self.inner.backend_name()
    }

    pub fn sync_roots(&mut self, roots: &[String], max_depth: u8) {
        let mut paired = Vec::with_capacity(roots.len());
        for r in roots {
            paired.push((r.clone(), max_depth));
        }
        self.inner.sync_roots_with_depths(&paired);
    }

    pub fn sync_roots_with_depths(&mut self, roots: &[(String, u8)]) {
        self.inner.sync_roots_with_depths(roots);
    }

    /// Wait up to `timeout_ms` for directory changes. Returns `true` if one or more events were pushed into `out`.
    pub fn wait_events(&mut self, timeout_ms: i32, out: &mut Vec<WatchEvent>) -> bool {
        self.inner.wait_events(timeout_ms, out)
    }
}

#[cfg(miri)]
mod imp {
    use super::*;

    pub struct DirWatcherImp;

    impl DirWatcherImp {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn backend_name(&self) -> &'static str {
            "none"
        }

        pub fn sync_roots_with_depths(&mut self, _roots: &[(String, u8)]) {}

        pub fn wait_events(&mut self, _timeout_ms: i32, _out: &mut Vec<WatchEvent>) -> bool {
            false
        }
    }

    pub fn read_file_bytes(_path: &str, _max_bytes: usize) -> Option<Vec<u8>> {
        None
    }

    pub fn read_file_range(_path: &str, _offset: u64, _len: usize) -> Option<Vec<u8>> {
        None
    }

    pub fn file_mtime_ns(_path: &str) -> Option<i64> {
        None
    }

    pub fn file_stat(_path: &str) -> Option<(i64, u64)> {
        None
    }

    pub fn file_identity_of_path(_path: &str) -> Option<FileIdentity> {
        None
    }

    pub fn file_identity_of_handle(_handle: isize) -> Option<FileIdentity> {
        None
    }

    pub fn create_dir_all(_path: &str) -> bool {
        false
    }

    pub fn write_file_atomic(_path: &str, _data: &[u8]) -> bool {
        false
    }

    pub fn append_file_private(_path: &str, _data: &[u8]) -> bool {
        false
    }

    pub fn create_file_private_new(_path: &str, _data: &[u8]) -> Result<(), i32> {
        Err(0)
    }

    pub fn read_dir(_path: &str) -> Option<Vec<DirEntry>> {
        None
    }

    pub fn remove_file(_path: &str) -> Result<(), i32> {
        Err(0)
    }

    pub fn copy_file_new(_src: &str, _dst: &str) -> Result<(), i32> {
        Err(0)
    }

    pub fn path_exists(_path: &str) -> bool {
        false
    }

    pub fn is_dir(_path: &str) -> bool {
        false
    }

    pub fn canonicalize_dir(path: &str) -> String {
        cx_core::services::workshop::normalize_path(path, false)
    }

    pub fn current_exe_dir() -> Option<String> {
        None
    }

    pub fn get_env(_name: &str) -> Option<String> {
        None
    }

    pub fn windows_steam_registry_paths() -> Vec<String> {
        Vec::new()
    }

    pub fn engine_fs_path(path: &str) -> String {
        String::from(path)
    }

    pub fn engine_fs_path_bytes(path: &str) -> Vec<u8> {
        path.as_bytes().to_vec()
    }
}

#[cfg(all(target_os = "linux", not(miri)))]
mod imp {
    #[cfg(not(target_arch = "x86_64"))]
    compile_error!("fs_os Linux ABI struct layouts require x86_64");

    use super::*;
    use alloc::collections::{BTreeMap, BTreeSet};
    use alloc::format;
    use alloc::vec;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicU64, Ordering};

    static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const O_RDONLY: i32 = 0;
    const O_WRONLY: i32 = 1;
    const O_CREAT: i32 = 0o100;
    const O_EXCL: i32 = 0o200;
    const O_APPEND: i32 = 0o2000;
    const O_NOFOLLOW: i32 = 0o400000;
    const O_CLOEXEC: i32 = 0o2000000;
    const EINTR: i32 = 4;
    const EIO: i32 = 5;
    const EEXIST: i32 = 17;
    const EINVAL: i32 = 22;
    const ENOSPC: i32 = 28;
    const EROFS: i32 = 30;
    const SEEK_SET: i32 = 0;

    const IN_NONBLOCK: i32 = 0x800;
    const IN_CLOEXEC: i32 = 0x80000;
    const POLLIN: i16 = 1;

    const IN_MODIFY: u32 = 0x0000_0002;
    const IN_ATTRIB: u32 = 0x0000_0004;
    const IN_CLOSE_WRITE: u32 = 0x0000_0008;
    const IN_MOVED_FROM: u32 = 0x0000_0040;
    const IN_MOVED_TO: u32 = 0x0000_0080;
    const IN_CREATE: u32 = 0x0000_0100;
    const IN_DELETE: u32 = 0x0000_0200;
    const IN_DELETE_SELF: u32 = 0x0000_0400;
    const IN_MOVE_SELF: u32 = 0x0000_0800;
    const IN_Q_OVERFLOW: u32 = 0x0000_4000;
    const IN_IGNORED: u32 = 0x0000_8000;
    const IN_ISDIR: u32 = 0x4000_0000;

    const IN_WATCH_MASK: u32 = IN_CLOSE_WRITE
        | IN_MODIFY
        | IN_ATTRIB
        | IN_MOVED_TO
        | IN_MOVED_FROM
        | IN_CREATE
        | IN_DELETE
        | IN_DELETE_SELF
        | IN_MOVE_SELF;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    const S_IFMT: u32 = 0o170000;
    const S_IFDIR: u32 = 0o040000;
    const S_IFREG: u32 = 0o100000;
    const S_IFLNK: u32 = 0o120000;
    const O_NONBLOCK: i32 = 0o4000;

    const DT_UNKNOWN: u8 = 0;
    const DT_LNK: u8 = 10;

    #[repr(C, align(8))]
    struct StatBuf {
        raw: [u8; 144],
    }

    impl StatBuf {
        const fn zeroed() -> Self {
            Self { raw: [0u8; 144] }
        }

        fn st_dev(&self) -> u64 {
            u64::from_ne_bytes([
                self.raw[0],
                self.raw[1],
                self.raw[2],
                self.raw[3],
                self.raw[4],
                self.raw[5],
                self.raw[6],
                self.raw[7],
            ])
        }

        fn st_ino(&self) -> u64 {
            u64::from_ne_bytes([
                self.raw[8],
                self.raw[9],
                self.raw[10],
                self.raw[11],
                self.raw[12],
                self.raw[13],
                self.raw[14],
                self.raw[15],
            ])
        }

        fn st_mode(&self) -> u32 {
            u32::from_ne_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]])
        }

        fn st_size(&self) -> u64 {
            let s = i64::from_ne_bytes([
                self.raw[48],
                self.raw[49],
                self.raw[50],
                self.raw[51],
                self.raw[52],
                self.raw[53],
                self.raw[54],
                self.raw[55],
            ]);
            if s < 0 { 0 } else { s as u64 }
        }

        fn st_mtime_ns(&self) -> i64 {
            let sec = i64::from_ne_bytes([
                self.raw[88],
                self.raw[89],
                self.raw[90],
                self.raw[91],
                self.raw[92],
                self.raw[93],
                self.raw[94],
                self.raw[95],
            ]);
            let nsec = i64::from_ne_bytes([
                self.raw[96],
                self.raw[97],
                self.raw[98],
                self.raw[99],
                self.raw[100],
                self.raw[101],
                self.raw[102],
                self.raw[103],
            ]);
            sec.saturating_mul(1_000_000_000).saturating_add(nsec)
        }
    }

    /// x86_64 `struct timespec`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }

    #[link(name = "c")]
    unsafe extern "C" {
        fn open(path: *const u8, oflag: i32, ...) -> i32;
        fn read(fd: i32, buf: *mut u8, count: usize) -> isize;
        fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
        fn write(fd: i32, buf: *const u8, count: usize) -> isize;
        fn fsync(fd: i32) -> i32;
        fn close(fd: i32) -> i32;
        fn getpid() -> i32;
        fn rename(old: *const u8, new: *const u8) -> i32;
        fn unlink(path: *const u8) -> i32;
        fn mkdir(path: *const u8, mode: u32) -> i32;
        fn futimens(fd: i32, times: *const [Timespec; 2]) -> i32;
        fn syscall(num: i64, ...) -> i64;
        fn opendir(name: *const u8) -> *mut c_void;
        fn readdir64(dirp: *mut c_void) -> *const u8;
        fn closedir(dirp: *mut c_void) -> i32;
        fn realpath(path: *const u8, resolved_path: *mut u8) -> *mut u8;
        fn readlink(path: *const u8, buf: *mut u8, bufsiz: usize) -> isize;
        fn getenv(name: *const u8) -> *const u8;
        fn __errno_location() -> *mut i32;
        fn inotify_init1(flags: i32) -> i32;
        fn inotify_add_watch(fd: i32, pathname: *const u8, mask: u32) -> i32;
        fn inotify_rm_watch(fd: i32, wd: i32) -> i32;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
    }

    struct Fd(i32);
    impl Drop for Fd {
        fn drop(&mut self) {
            if self.0 >= 0 {
                unsafe { close(self.0) };
            }
        }
    }

    struct DirGuard(*mut c_void);
    impl Drop for DirGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { closedir(self.0) };
            }
        }
    }

    fn with_cstr<R>(s: &str, f: impl FnOnce(*const u8) -> R) -> Option<R> {
        let bytes = s.as_bytes();
        if bytes.contains(&0) {
            return None;
        }
        let mut stack = [0u8; 512];
        if bytes.len() < stack.len() {
            stack[..bytes.len()].copy_from_slice(bytes);
            stack[bytes.len()] = 0;
            Some(f(stack.as_ptr()))
        } else {
            let mut heap = Vec::with_capacity(bytes.len() + 1);
            heap.extend_from_slice(bytes);
            heap.push(0);
            Some(f(heap.as_ptr()))
        }
    }

    #[cfg(target_arch = "x86_64")]
    const SYS_STAT: i64 = 4;
    #[cfg(target_arch = "x86_64")]
    const SYS_FSTAT: i64 = 5;
    #[cfg(target_arch = "x86_64")]
    const SYS_LSTAT: i64 = 6;

    fn linux_stat(path: &str) -> Option<StatBuf> {
        let mut st = StatBuf::zeroed();
        let rc = with_cstr(path, |p| unsafe { syscall(SYS_STAT, p, &mut st) as i32 })?;
        if rc == 0 { Some(st) } else { None }
    }

    fn linux_fstat(fd: i32) -> Option<StatBuf> {
        let mut st = StatBuf::zeroed();
        let rc = unsafe { syscall(SYS_FSTAT, fd, &mut st) as i32 };
        if rc == 0 { Some(st) } else { None }
    }

    fn linux_lstat(path: &str) -> Option<StatBuf> {
        let mut st = StatBuf::zeroed();
        let rc = with_cstr(path, |p| unsafe { syscall(SYS_LSTAT, p, &mut st) as i32 })?;
        if rc == 0 { Some(st) } else { None }
    }

    pub fn read_file_bytes(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        read_file_range(path, 0, max_bytes)
    }

    fn open_cloexec(path: &str, flags: i32, mode: u32) -> Option<i32> {
        with_cstr(path, |p| loop {
            let fd = unsafe { open(p, flags | O_CLOEXEC, mode) };
            if fd < 0 && unsafe { *__errno_location() } == EINTR {
                continue;
            }
            return fd;
        })
    }

    pub fn read_file_range(path: &str, offset: u64, max_bytes: usize) -> Option<Vec<u8>> {
        // Open with O_NONBLOCK and verify S_IFREG on the opened fd so FIFOs/devices can never hang or block.
        let fd = open_cloexec(path, O_RDONLY | O_NONBLOCK, 0)?;
        if fd < 0 {
            return None;
        }
        let _guard = Fd(fd);
        let st = linux_fstat(fd)?;
        if (st.st_mode() & S_IFMT) != S_IFREG {
            return None;
        }
        if offset > 0 {
            let off_i64 = i64::try_from(offset).ok()?;
            if unsafe { lseek(fd, off_i64, SEEK_SET) } < 0 {
                return None;
            }
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        while out.len() < max_bytes {
            let want = (max_bytes - out.len()).min(chunk.len());
            let r = unsafe { read(fd, chunk.as_mut_ptr(), want) };
            if r < 0 {
                if unsafe { *__errno_location() } == EINTR {
                    continue;
                }
                return None;
            }
            if r == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..r as usize]);
        }
        Some(out)
    }

    pub fn file_stat(path: &str) -> Option<(i64, u64)> {
        linux_stat(path).map(|st| {
            let is_dir = (st.st_mode() & S_IFMT) == S_IFDIR;
            (st.st_mtime_ns(), if is_dir { 0 } else { st.st_size() })
        })
    }

    pub fn file_mtime_ns(path: &str) -> Option<i64> {
        file_stat(path).map(|(m, _)| m)
    }

    fn stat_identity(st: StatBuf) -> Option<FileIdentity> {
        if (st.st_mode() & S_IFMT) != S_IFREG {
            return None;
        }
        let volume = st.st_dev();
        let index = st.st_ino();
        if volume == 0 && index == 0 {
            return None;
        }
        Some(FileIdentity { volume, index })
    }

    pub fn file_identity_of_path(path: &str) -> Option<FileIdentity> {
        linux_stat(path).and_then(stat_identity)
    }

    pub fn file_identity_of_handle(handle: isize) -> Option<FileIdentity> {
        let fd = i32::try_from(handle).ok()?;
        if fd < 0 {
            return None;
        }
        linux_fstat(fd).and_then(stat_identity)
    }

    pub fn create_dir_all(path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() {
            return is_dir("/");
        }
        let b = trimmed.as_bytes();
        let mut idx = if b[0] == b'/' { 1 } else { 0 };
        while idx <= b.len() {
            if idx == b.len() || b[idx] == b'/' {
                let prefix = &trimmed[..idx];
                if !prefix.is_empty() && !is_dir(prefix) {
                    let rc = with_cstr(prefix, |p| unsafe { mkdir(p, 0o755) }).unwrap_or(-1);
                    if rc != 0 && unsafe { *__errno_location() } != EEXIST && !is_dir(prefix) {
                        return false;
                    }
                }
            }
            idx += 1;
        }
        is_dir(trimmed)
    }

    pub fn write_file_atomic(path: &str, data: &[u8]) -> bool {
        let pid = unsafe { getpid() };
        let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = format!("{path}.tmp.{pid}.{seq}");
        let Some(fd) = open_cloexec(&tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o644) else {
            return false;
        };
        if fd < 0 {
            return false;
        }
        let mut ok = true;
        {
            let _guard = Fd(fd);
            let mut off = 0usize;
            while off < data.len() {
                let r = unsafe { write(fd, data[off..].as_ptr(), data.len() - off) };
                if r < 0 {
                    if unsafe { *__errno_location() } == EINTR {
                        continue;
                    }
                    ok = false;
                    break;
                }
                if r == 0 {
                    ok = false;
                    break;
                }
                off += r as usize;
            }
            while ok {
                if unsafe { fsync(fd) } == 0 {
                    break;
                }
                let e = unsafe { *__errno_location() };
                if e == EINTR {
                    continue;
                }
                if e != EINVAL && e != EROFS {
                    ok = false;
                }
                break;
            }
        }
        if !ok {
            let _ = with_cstr(&tmp, |p| unsafe { unlink(p) });
            return false;
        }
        let rc = with_cstr(&tmp, |old_p| {
            with_cstr(path, |new_p| unsafe { rename(old_p, new_p) }).unwrap_or(-1)
        })
        .unwrap_or(-1);
        if rc != 0 {
            let _ = with_cstr(&tmp, |p| unsafe { unlink(p) });
            return false;
        }
        true
    }

    fn write_all_fd(fd: i32, data: &[u8]) -> Result<(), i32> {
        let mut off = 0usize;
        while off < data.len() {
            let r = unsafe { write(fd, data[off..].as_ptr(), data.len() - off) };
            if r < 0 {
                let err = unsafe { *__errno_location() };
                if err == EINTR {
                    continue;
                }
                return Err(err);
            }
            if r == 0 {
                return Err(EIO);
            }
            off += r as usize;
        }
        Ok(())
    }

    pub fn append_file_private(path: &str, data: &[u8]) -> bool {
        let Some(fd) = open_cloexec(path, O_WRONLY | O_CREAT | O_APPEND | O_NOFOLLOW, 0o600) else {
            return false;
        };
        if fd < 0 {
            return false;
        }
        let _guard = Fd(fd);
        write_all_fd(fd, data).is_ok()
    }

    pub fn create_file_private_new(path: &str, data: &[u8]) -> Result<(), i32> {
        let Some(fd) = open_cloexec(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600) else {
            return Err(EINVAL);
        };
        if fd < 0 {
            return Err(unsafe { *__errno_location() });
        }
        let res = {
            let _guard = Fd(fd);
            write_all_fd(fd, data)
        };
        if let Err(err) = res {
            let _ = with_cstr(path, |p| unsafe { unlink(p) });
            return Err(err);
        }
        Ok(())
    }

    pub fn remove_file(path: &str) -> Result<(), i32> {
        // SAFETY: `with_cstr` hands `unlink` a NUL-terminated copy of `path` that outlives the call, which only
        // reads it; a path holding a NUL of its own names no file.
        let Some(rc) = with_cstr(path, |p| unsafe { unlink(p) }) else {
            return Err(EINVAL);
        };
        if rc == 0 {
            return Ok(());
        }
        // SAFETY: glibc's thread-local errno slot, a valid pointer on the calling thread.
        Err(unsafe { *__errno_location() })
    }

    pub fn copy_file_new(src: &str, dst: &str) -> Result<(), i32> {
        // SAFETY: glibc's thread-local errno slot, a valid pointer on the calling thread.
        let errno = || unsafe { *__errno_location() };
        let from = open_cloexec(src, O_RDONLY | O_NONBLOCK, 0).ok_or(EINVAL)?;
        if from < 0 {
            return Err(errno());
        }
        let _from = Fd(from);
        let st = linux_fstat(from).ok_or(EIO)?;
        if (st.st_mode() & S_IFMT) != S_IFREG {
            return Err(EINVAL);
        }
        if path_exists(dst) {
            return Err(EEXIST);
        }
        let tmp = format!("{dst}.part");
        let _ = remove_file(&tmp);
        let to = open_cloexec(&tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600).ok_or(EINVAL)?;
        if to < 0 {
            return Err(errno());
        }
        let copied = {
            let _to = Fd(to);
            copy_fd(from, to).map(|()| {
                let ns = st.st_mtime_ns();
                let t = Timespec { sec: ns.div_euclid(1_000_000_000), nsec: ns.rem_euclid(1_000_000_000) };
                // SAFETY: `to` is open and the two-element array outlives the call. A file system that keeps no
                // times leaves the copy's own, which costs only its place in the list.
                unsafe { futimens(to, &[t, t]) };
            })
        };
        let placed = copied.and_then(|()| {
            if path_exists(dst) {
                return Err(EEXIST);
            }
            let rc = with_cstr(&tmp, |old_p| {
                // SAFETY: both paths are NUL-terminated copies that outlive the call.
                with_cstr(dst, |new_p| unsafe { rename(old_p, new_p) }).unwrap_or(-1)
            });
            if rc == Some(0) { Ok(()) } else { Err(errno()) }
        });
        if placed.is_err() {
            let _ = remove_file(&tmp);
        }
        placed
    }

    fn copy_fd(from: i32, to: i32) -> Result<(), i32> {
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            // SAFETY: `chunk` is writable for the length passed and `from` is open.
            let r = unsafe { read(from, chunk.as_mut_ptr(), chunk.len()) };
            if r < 0 {
                // SAFETY: glibc's thread-local errno slot, a valid pointer on the calling thread.
                let err = unsafe { *__errno_location() };
                if err == EINTR {
                    continue;
                }
                return Err(err);
            }
            if r == 0 {
                return Ok(());
            }
            write_all_fd(to, &chunk[..r as usize])?;
        }
    }

    pub fn read_dir(path: &str) -> Option<Vec<DirEntry>> {
        let dirp = with_cstr(path, |p| unsafe { opendir(p) })?;
        if dirp.is_null() {
            return None;
        }
        let _guard = DirGuard(dirp);
        let mut out = Vec::new();
        loop {
            let ent = unsafe { readdir64(dirp) };
            if ent.is_null() {
                break;
            }
            let d_type = unsafe { *ent.add(18) };
            let name_ptr = unsafe { ent.add(19) };
            let mut len = 0usize;
            while len < 4096 && unsafe { *name_ptr.add(len) } != 0 {
                len += 1;
            }
            let name_bytes = unsafe { core::slice::from_raw_parts(name_ptr, len) };
            if name_bytes == b"." || name_bytes == b".." || name_bytes.is_empty() {
                continue;
            }
            let Ok(name) = core::str::from_utf8(name_bytes) else {
                continue;
            };
            let full = raw_join_posix(path, name);
            let is_symlink = if d_type == DT_LNK {
                true
            } else if d_type == DT_UNKNOWN {
                linux_lstat(&full).is_some_and(|lst| (lst.st_mode() & S_IFMT) == S_IFLNK)
            } else {
                false
            };
            let Some(st) = linux_stat(&full) else {
                // Skip broken symlinks or un-stat-able entries rather than pushing phantom zeroes.
                continue;
            };
            let is_dir = (st.st_mode() & S_IFMT) == S_IFDIR;
            let size = if is_dir { 0 } else { st.st_size() };
            out.push(DirEntry {
                name: String::from(name),
                is_dir,
                is_symlink,
                size,
                mtime_ns: st.st_mtime_ns(),
            });
        }
        Some(out)
    }

    pub fn path_exists(path: &str) -> bool {
        linux_stat(path).is_some()
    }

    pub fn is_dir(path: &str) -> bool {
        linux_stat(path).is_some_and(|st| (st.st_mode() & S_IFMT) == S_IFDIR)
    }

    pub fn canonicalize_dir(path: &str) -> String {
        let mut buf = vec![0u8; 4096];
        let hit = with_cstr(path, |p| unsafe { realpath(p, buf.as_mut_ptr()) });
        if let Some(ptr) = hit
            && !ptr.is_null()
        {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            if let Ok(s) = core::str::from_utf8(&buf[..end]) {
                return cx_core::services::workshop::normalize_path(s, false);
            }
        }
        cx_core::services::workshop::normalize_path(path, false)
    }

    pub fn current_exe_dir() -> Option<String> {
        let mut buf = vec![0u8; 4096];
        let n = unsafe { readlink(b"/proc/self/exe\0".as_ptr(), buf.as_mut_ptr(), buf.len()) };
        if n <= 0 {
            return None;
        }
        buf.truncate(n as usize);
        let exe = core::str::from_utf8(&buf).ok()?;
        cx_core::services::workshop::parent_dir(exe, false)
    }

    pub fn get_env(name: &str) -> Option<String> {
        let ptr = with_cstr(name, |p| unsafe { getenv(p) })?;
        if ptr.is_null() {
            return None;
        }
        let mut n = 0usize;
        while n < 32768 && unsafe { *ptr.add(n) } != 0 {
            n += 1;
        }
        let slice = unsafe { core::slice::from_raw_parts(ptr, n) };
        core::str::from_utf8(slice).ok().map(String::from)
    }

    pub fn windows_steam_registry_paths() -> Vec<String> {
        Vec::new()
    }

    pub fn engine_fs_path(path: &str) -> String {
        String::from(path)
    }

    pub fn engine_fs_path_bytes(path: &str) -> Vec<u8> {
        path.as_bytes().to_vec()
    }

    const DT_DIR: u8 = 4;

    struct WatchEntry {
        dir: String,
        canon: String,
        depth: u8,
        max_depth: u8,
    }

    pub struct DirWatcherImp {
        fd: i32,
        enospc_logged: bool,
        wd_to_info: BTreeMap<i32, WatchEntry>,
        canon_to_wd: BTreeMap<String, i32>,
        watched_canons: BTreeSet<String>,
    }

    impl Drop for DirWatcherImp {
        fn drop(&mut self) {
            if self.fd >= 0 {
                unsafe { close(self.fd) };
                self.fd = -1;
            }
        }
    }

    fn list_subdirs_fast(dir: &str) -> Vec<(String, String)> {
        let Some(dirp) = with_cstr(dir, |p| unsafe { opendir(p) }) else {
            return Vec::new();
        };
        if dirp.is_null() {
            return Vec::new();
        }
        let _guard = DirGuard(dirp);
        let mut out = Vec::new();
        loop {
            let ent = unsafe { readdir64(dirp) };
            if ent.is_null() {
                break;
            }
            let d_type = unsafe { *ent.add(18) };
            if d_type != DT_DIR && d_type != DT_UNKNOWN && d_type != DT_LNK {
                continue;
            }
            let name_ptr = unsafe { ent.add(19) };
            let mut len = 0usize;
            while len < 4096 && unsafe { *name_ptr.add(len) } != 0 {
                len += 1;
            }
            let name_bytes = unsafe { core::slice::from_raw_parts(name_ptr, len) };
            if name_bytes == b"." || name_bytes == b".." || name_bytes.is_empty() {
                continue;
            }
            let Ok(name) = core::str::from_utf8(name_bytes) else {
                continue;
            };
            if cx_core::services::mod_manifest::is_ignored_dir_name(name) {
                continue;
            }
            let full = raw_join_posix(dir, name);
            if d_type == DT_DIR || is_dir(&full) {
                out.push((String::from(name), full));
            }
        }
        out
    }

    impl DirWatcherImp {
        pub fn new() -> Option<Self> {
            let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
            if fd < 0 {
                return None;
            }
            Some(Self {
                fd,
                enospc_logged: false,
                wd_to_info: BTreeMap::new(),
                canon_to_wd: BTreeMap::new(),
                watched_canons: BTreeSet::new(),
            })
        }

        pub fn backend_name(&self) -> &'static str {
            "inotify"
        }

        fn ensure_watch(&mut self, dir: &str, canon: &str, depth: u8, max_depth: u8) {
            if let Some(&wd) = self.canon_to_wd.get(canon) {
                if let Some(ent) = self.wd_to_info.get_mut(&wd) {
                    ent.dir = String::from(dir);
                    ent.depth = depth;
                    ent.max_depth = max_depth;
                }
                return;
            }
            let Some(wd) = with_cstr(dir, |p| unsafe { inotify_add_watch(self.fd, p, IN_WATCH_MASK) }) else {
                return;
            };
            if wd < 0 {
                if unsafe { *__errno_location() } == ENOSPC && !self.enospc_logged {
                    self.enospc_logged = true;
                    crate::runtime::log::global_always(
                        "Mods: inotify watch limit reached (ENOSPC); increase fs.inotify.max_user_watches or disable some dev folders",
                    );
                }
                return;
            }
            if let Some(old) = self.wd_to_info.insert(
                wd,
                WatchEntry {
                    dir: String::from(dir),
                    canon: String::from(canon),
                    depth,
                    max_depth,
                },
            ) && old.canon != canon
            {
                self.canon_to_wd.remove(&old.canon);
            }
            self.canon_to_wd.insert(String::from(canon), wd);
        }

        fn collect_recursive(
            dir: &str,
            depth: u8,
            max_depth: u8,
            seen_rem: &mut BTreeMap<String, u8>,
            desired: &mut BTreeMap<String, (String, u8, u8)>,
        ) {
            if depth > max_depth || !is_dir(dir) {
                return;
            }
            let canon = canonicalize_dir(dir);
            let rem = max_depth.saturating_sub(depth);
            if seen_rem.get(&canon).is_some_and(|&prev| prev >= rem) {
                return;
            }
            seen_rem.insert(canon.clone(), rem);
            desired.insert(canon, (String::from(dir), depth, max_depth));
            if depth >= max_depth {
                return;
            }
            for (_name, sub) in list_subdirs_fast(dir) {
                Self::collect_recursive(&sub, depth + 1, max_depth, seen_rem, desired);
            }
        }

        fn add_recursive(&mut self, dir: &str, depth: u8, max_depth: u8) {
            let mut seen_rem: BTreeMap<String, u8> = self
                .wd_to_info
                .values()
                .map(|ent| (ent.canon.clone(), ent.max_depth.saturating_sub(ent.depth)))
                .collect();
            let mut desired = BTreeMap::new();
            Self::collect_recursive(dir, depth, max_depth, &mut seen_rem, &mut desired);
            for (canon, (d, dp, md)) in desired {
                self.watched_canons.insert(canon.clone());
                self.ensure_watch(&d, &canon, dp, md);
            }
        }

        pub fn sync_roots_with_depths(&mut self, roots: &[(String, u8)]) {
            let mut seen_rem = BTreeMap::new();
            let mut desired = BTreeMap::new();
            for (root, max_depth) in roots {
                if is_dir(root) {
                    Self::collect_recursive(root, 0, *max_depth, &mut seen_rem, &mut desired);
                }
            }
            let stale: Vec<i32> = self
                .wd_to_info
                .iter()
                .filter(|(_, ent)| !desired.contains_key(&ent.canon))
                .map(|(&wd, _)| wd)
                .collect();
            for wd in stale {
                if let Some(ent) = self.wd_to_info.remove(&wd) {
                    self.canon_to_wd.remove(&ent.canon);
                }
                unsafe { inotify_rm_watch(self.fd, wd) };
            }
            for (canon, (dir, depth, max_depth)) in &desired {
                self.ensure_watch(dir, canon, *depth, *max_depth);
            }
            self.watched_canons = desired.into_keys().collect();
        }

        pub fn wait_events(&mut self, timeout_ms: i32, out: &mut Vec<WatchEvent>) -> bool {
            let start_len = out.len();
            let mut pfd = PollFd {
                fd: self.fd,
                events: POLLIN,
                revents: 0,
            };
            let prc = loop {
                let r = unsafe { poll(&mut pfd, 1, timeout_ms.max(0)) };
                if r < 0 && unsafe { *__errno_location() } == EINTR {
                    continue;
                }
                break r;
            };
            if prc <= 0 || (pfd.revents & POLLIN) == 0 {
                return false;
            }

            let mut buf = [0u8; 16384];
            loop {
                let n = unsafe { read(self.fd, buf.as_mut_ptr(), buf.len()) };
                if n < 0 {
                    let err = unsafe { *__errno_location() };
                    if err == EINTR {
                        continue;
                    }
                    let _ = err;
                    break;
                }
                if n == 0 {
                    break;
                }
                let bytes = &buf[..n as usize];
                let mut pos = 0usize;
                while pos + 16 <= bytes.len() {
                    let wd = i32::from_ne_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
                    let mask = u32::from_ne_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]);
                    let name_len = u32::from_ne_bytes([bytes[pos + 12], bytes[pos + 13], bytes[pos + 14], bytes[pos + 15]]) as usize;
                    let step = 16usize.saturating_add(name_len);
                    if pos + step > bytes.len() {
                        break;
                    }
                    let name = if name_len > 0 {
                        let raw = &bytes[pos + 16..pos + step];
                        let nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                        core::str::from_utf8(&raw[..nul]).unwrap_or("")
                    } else {
                        ""
                    };
                    pos += step;

                    if (mask & IN_Q_OVERFLOW) != 0 {
                        out.push(WatchEvent {
                            dir: String::new(),
                            name: String::new(),
                            is_dir: true,
                            kind: WatchEventKind::Overflow,
                        });
                        continue;
                    }
                    if (mask & IN_IGNORED) != 0 {
                        if let Some(ent) = self.wd_to_info.remove(&wd) {
                            self.canon_to_wd.remove(&ent.canon);
                            self.watched_canons.remove(&ent.canon);
                        }
                        continue;
                    }

                    let (dir, depth, entry_max_depth) = match self.wd_to_info.get(&wd) {
                        Some(ent) => (ent.dir.clone(), ent.depth, ent.max_depth),
                        None => continue,
                    };

                    if (mask & (IN_DELETE_SELF | IN_MOVE_SELF)) != 0 {
                        out.push(WatchEvent {
                            dir,
                            name: String::new(),
                            is_dir: true,
                            kind: WatchEventKind::DirStructureChanged,
                        });
                        continue;
                    }

                    let created_or_moved_sub =
                        if !name.is_empty() && (mask & (IN_CREATE | IN_MOVED_TO)) != 0 {
                            Some(raw_join_posix(&dir, name))
                        } else {
                            None
                        };
                    let is_dir_ev = (mask & IN_ISDIR) != 0
                        || created_or_moved_sub.as_deref().is_some_and(is_dir);
                    if is_dir_ev {
                        if !name.is_empty() && !cx_core::services::mod_manifest::is_ignored_dir_name(name) {
                            if let Some(sub) = created_or_moved_sub {
                                if depth < entry_max_depth {
                                    self.add_recursive(&sub, depth + 1, entry_max_depth);
                                }
                                out.push(WatchEvent {
                                    dir,
                                    name: String::from(name),
                                    is_dir: true,
                                    kind: WatchEventKind::DirStructureChanged,
                                });
                            } else if (mask & (IN_DELETE | IN_MOVED_FROM)) != 0 {
                                out.push(WatchEvent {
                                    dir,
                                    name: String::from(name),
                                    is_dir: true,
                                    kind: WatchEventKind::DirStructureChanged,
                                });
                            }
                        }
                        continue;
                    }

                    if name.is_empty() {
                        continue;
                    }
                    if (mask & (IN_DELETE | IN_MOVED_FROM)) != 0 {
                        out.push(WatchEvent {
                            dir,
                            name: String::from(name),
                            is_dir: false,
                            kind: WatchEventKind::Removed,
                        });
                    } else if (mask & (IN_CLOSE_WRITE | IN_MODIFY | IN_ATTRIB | IN_CREATE | IN_MOVED_TO)) != 0 {
                        out.push(WatchEvent {
                            dir,
                            name: String::from(name),
                            is_dir: false,
                            kind: WatchEventKind::Changed,
                        });
                    }
                }
            }
            out.len() > start_len
        }
    }
}

#[cfg(all(target_os = "windows", not(miri)))]
mod imp {
    use super::*;
    use alloc::collections::{BTreeMap, BTreeSet};
    use alloc::format;
    use alloc::vec;
    use core::sync::atomic::{AtomicU64, Ordering};

    static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const INVALID_HANDLE_VALUE: isize = -1;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const WAIT_FAILED: u32 = 0xFFFF_FFFF;
    const MAXIMUM_WAIT_OBJECTS: usize = 64;
    const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
    const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 0x0000_0002;
    const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0000_0008;
    const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;
    const FILE_NOTIFY_CHANGE_CREATION: u32 = 0x0000_0040;
    const WIN_WATCH_MASK: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_CREATION;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_APPEND_DATA: u32 = 0x0000_0004;
    const FILE_READ_ATTRIBUTES: u32 = 0x0000_0080;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const FILE_SHARE_DELETE: u32 = 4;
    const FILE_BEGIN: u32 = 0;
    const CREATE_NEW: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    const OPEN_ALWAYS: u32 = 4;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_NAME_NORMALIZED: u32 = 0x0;
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    const MOVEFILE_REPLACE_EXISTING: u32 = 1;
    const MOVEFILE_WRITE_THROUGH: u32 = 8;
    const CP_ACP: u32 = 0;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const ERROR_SHARING_VIOLATION: u32 = 32;
    const ERROR_LOCK_VIOLATION: u32 = 33;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const WIN_FILETIME_TO_UNIX_TICKS: u64 = 116_444_736_000_000_000;

    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const KEY_READ: u32 = 0x20019;
    const KEY_WOW64_32KEY: u32 = 0x0200;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    #[repr(C, align(4))]
    struct Win32FindDataW {
        raw: [u8; 592],
    }

    #[repr(C, align(4))]
    struct Win32FileAttributeData {
        raw: [u8; 36],
    }

    impl Win32FileAttributeData {
        fn zeroed() -> Self {
            Self { raw: [0u8; 36] }
        }

        fn attrs(&self) -> u32 {
            u32::from_le_bytes([self.raw[0], self.raw[1], self.raw[2], self.raw[3]])
        }

        fn mtime_ns(&self) -> i64 {
            let lo = u32::from_le_bytes([self.raw[20], self.raw[21], self.raw[22], self.raw[23]]);
            let hi = u32::from_le_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]]);
            filetime_to_unix_ns(lo, hi)
        }

        fn size(&self) -> u64 {
            let hi = u32::from_le_bytes([self.raw[28], self.raw[29], self.raw[30], self.raw[31]]);
            let lo = u32::from_le_bytes([self.raw[32], self.raw[33], self.raw[34], self.raw[35]]);
            ((hi as u64) << 32) | (lo as u64)
        }
    }

    #[repr(C, align(4))]
    struct Win32ByHandleFileInfo {
        raw: [u8; 52],
    }

    impl Win32ByHandleFileInfo {
        fn zeroed() -> Self {
            Self { raw: [0u8; 52] }
        }

        fn attrs(&self) -> u32 {
            u32::from_le_bytes([self.raw[0], self.raw[1], self.raw[2], self.raw[3]])
        }

        fn mtime_ns(&self) -> i64 {
            let lo = u32::from_le_bytes([self.raw[20], self.raw[21], self.raw[22], self.raw[23]]);
            let hi = u32::from_le_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]]);
            filetime_to_unix_ns(lo, hi)
        }

        fn size(&self) -> u64 {
            let hi = u32::from_le_bytes([self.raw[32], self.raw[33], self.raw[34], self.raw[35]]);
            let lo = u32::from_le_bytes([self.raw[36], self.raw[37], self.raw[38], self.raw[39]]);
            ((hi as u64) << 32) | (lo as u64)
        }

        fn volume_serial(&self) -> u32 {
            u32::from_le_bytes([self.raw[28], self.raw[29], self.raw[30], self.raw[31]])
        }

        fn file_index(&self) -> u64 {
            let hi = u32::from_le_bytes([self.raw[44], self.raw[45], self.raw[46], self.raw[47]]);
            let lo = u32::from_le_bytes([self.raw[48], self.raw[49], self.raw[50], self.raw[51]]);
            ((hi as u64) << 32) | (lo as u64)
        }
    }

    impl Win32FindDataW {
        fn zeroed() -> Self {
            Self { raw: [0u8; 592] }
        }

        fn attrs(&self) -> u32 {
            u32::from_le_bytes([self.raw[0], self.raw[1], self.raw[2], self.raw[3]])
        }

        fn reserved0(&self) -> u32 {
            u32::from_le_bytes([self.raw[36], self.raw[37], self.raw[38], self.raw[39]])
        }

        fn size(&self) -> u64 {
            let hi = u32::from_le_bytes([self.raw[28], self.raw[29], self.raw[30], self.raw[31]]);
            let lo = u32::from_le_bytes([self.raw[32], self.raw[33], self.raw[34], self.raw[35]]);
            ((hi as u64) << 32) | (lo as u64)
        }

        fn mtime_ns(&self) -> i64 {
            let lo = u32::from_le_bytes([self.raw[20], self.raw[21], self.raw[22], self.raw[23]]);
            let hi = u32::from_le_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]]);
            filetime_to_unix_ns(lo, hi)
        }

        fn file_name(&self) -> String {
            let mut wchars = [0u16; 260];
            let mut n = 0usize;
            while n < 260 {
                let off = 44 + n * 2;
                let u = u16::from_le_bytes([self.raw[off], self.raw[off + 1]]);
                if u == 0 {
                    break;
                }
                wchars[n] = u;
                n += 1;
            }
            String::from_utf16_lossy(&wchars[..n])
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn WriteFile(
            h_file: isize,
            lp_buffer: *const u8,
            n_number_of_bytes_to_write: u32,
            lp_number_of_bytes_written: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn SetFilePointerEx(
            h_file: isize,
            li_distance_to_move: i64,
            lp_new_file_pointer: *mut i64,
            dw_move_method: u32,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetFileType(h_file: isize) -> u32;
        fn DeleteFileW(lp_file_name: *const u16) -> i32;
        fn CreateDirectoryW(lp_path_name: *const u16, lp_security_attributes: *mut core::ffi::c_void) -> i32;
        fn CopyFileW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            b_fail_if_exists: i32,
        ) -> i32;
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
        fn FindFirstFileW(lp_file_name: *const u16, lp_find_file_data: *mut Win32FindDataW)
        -> isize;
        fn FindNextFileW(h_find_file: isize, lp_find_file_data: *mut Win32FindDataW) -> i32;
        fn FindClose(h_find_file: isize) -> i32;
        fn GetFileAttributesW(lp_file_name: *const u16) -> u32;
        fn GetFileAttributesExW(
            lp_file_name: *const u16,
            f_info_level_id: u32,
            lp_file_information: *mut u8,
        ) -> i32;
        fn GetLastError() -> u32;
        fn FlushFileBuffers(h_file: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn GetFileInformationByHandle(
            h_file: isize,
            lp_file_information: *mut Win32ByHandleFileInfo,
        ) -> i32;
        fn GetFinalPathNameByHandleW(
            h_file: isize,
            lpsz_file_path: *mut u16,
            cch_file_path: u32,
            dw_flags: u32,
        ) -> u32;
        fn ExpandEnvironmentStringsW(
            lp_src: *const u16,
            lp_dst: *mut u16,
            n_size: u32,
        ) -> u32;
        fn GetFullPathNameW(
            lp_file_name: *const u16,
            n_buffer_length: u32,
            lp_buffer: *mut u16,
            lp_file_part: *mut *mut u16,
        ) -> u32;
        fn GetModuleFileNameW(h_module: isize, lp_filename: *mut u16, n_size: u32) -> u32;
        fn GetEnvironmentVariableW(lp_name: *const u16, lp_buffer: *mut u16, n_size: u32) -> u32;
        fn GetShortPathNameW(
            lpsz_long_path: *const u16,
            lpsz_short_path: *mut u16,
            cch_buffer: u32,
        ) -> u32;
        fn WideCharToMultiByte(
            code_page: u32,
            dw_flags: u32,
            lp_wide_char_str: *const u16,
            cch_wide_char: i32,
            lp_multi_byte_str: *mut u8,
            cb_multi_byte: i32,
            lp_default_char: *const u8,
            lp_used_default_char: *mut i32,
        ) -> i32;
        fn FindFirstChangeNotificationW(
            lp_path_name: *const u16,
            b_watch_subtree: i32,
            dw_notify_filter: u32,
        ) -> isize;
        fn FindNextChangeNotification(h_change_handle: isize) -> i32;
        fn FindCloseChangeNotification(h_change_handle: isize) -> i32;
        fn WaitForMultipleObjects(
            n_count: u32,
            lp_handles: *const isize,
            b_wait_all: i32,
            dw_milliseconds: u32,
        ) -> u32;
        fn Sleep(dw_milliseconds: u32);
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(h_key: isize) -> i32;
    }

    struct HandleGuard(isize);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    struct FindGuard(isize);
    impl Drop for FindGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe { FindClose(self.0) };
            }
        }
    }

    struct RegGuard(isize);
    impl Drop for RegGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn to_wide_long_nul(s: &str) -> Vec<u16> {
        if s.bytes().any(|b| b == 0) {
            return vec![0];
        }
        let norm: String = s.chars().map(|c| if c == '/' { '\\' } else { c }).collect();
        let mut out: Vec<u16> = norm.encode_utf16().collect();
        if norm.starts_with("\\\\?\\") {
            out.push(0);
            return out;
        }
        if out.len() > 240 {
            if let Some(unc_tail) = norm.strip_prefix("\\\\") {
                let mut prefixed: Vec<u16> = "\\\\?\\UNC\\".encode_utf16().collect();
                prefixed.extend(unc_tail.encode_utf16());
                prefixed.push(0);
                return prefixed;
            }
            let nb = norm.as_bytes();
            if nb.len() >= 3 && nb[0].is_ascii_alphabetic() && nb[1] == b':' && nb[2] == b'\\' {
                let mut prefixed: Vec<u16> = "\\\\?\\".encode_utf16().collect();
                prefixed.extend_from_slice(&out);
                prefixed.push(0);
                return prefixed;
            }
        }
        out.push(0);
        out
    }

    fn strip_win_extended_prefix(s: &str) -> String {
        if let Some(tail) = s.strip_prefix("\\\\?\\") {
            if let Some(prefix) = tail.get(..4)
                && prefix.eq_ignore_ascii_case("UNC\\")
            {
                return format!("\\\\{}", &tail[4..]);
            }
            return String::from(tail);
        }
        String::from(s)
    }

    fn filetime_to_unix_ns(lo: u32, hi: u32) -> i64 {
        let ticks = ((hi as u64) << 32) | (lo as u64);
        if ticks <= WIN_FILETIME_TO_UNIX_TICKS {
            0
        } else {
            ticks
                .saturating_sub(WIN_FILETIME_TO_UNIX_TICKS)
                .saturating_mul(100)
                .min(i64::MAX as u64) as i64
        }
    }

    pub fn read_file_bytes(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        read_file_range(path, 0, max_bytes)
    }

    const FILE_TYPE_DISK: u32 = 1;

    pub fn read_file_range(path: &str, offset: u64, max_bytes: usize) -> Option<Vec<u8>> {
        let wide = to_wide_long_nul(path);
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return None;
        }
        let _guard = HandleGuard(h);
        if unsafe { GetFileType(h) } != FILE_TYPE_DISK {
            return None;
        }
        if offset > 0 {
            let off_i64 = i64::try_from(offset).ok()?;
            if unsafe { SetFilePointerEx(h, off_i64, core::ptr::null_mut(), FILE_BEGIN) } == 0 {
                return None;
            }
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        while out.len() < max_bytes {
            let want = (max_bytes - out.len()).min(chunk.len()) as u32;
            let mut got = 0u32;
            let ok = unsafe {
                ReadFile(
                    h,
                    chunk.as_mut_ptr(),
                    want,
                    &mut got,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return None;
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..got as usize]);
        }
        Some(out)
    }

    pub fn file_stat(path: &str) -> Option<(i64, u64)> {
        let wide = to_wide_long_nul(path);
        let mut attr = Win32FileAttributeData::zeroed();
        let ok = unsafe { GetFileAttributesExW(wide.as_ptr(), 0, attr.raw.as_mut_ptr()) };
        if ok == 0 {
            return None;
        }
        if (attr.attrs() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            let h = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    core::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    0,
                )
            };
            if h != INVALID_HANDLE_VALUE && h != 0 {
                let _guard = HandleGuard(h);
                let mut info = Win32ByHandleFileInfo::zeroed();
                if unsafe { GetFileInformationByHandle(h, &mut info) } != 0 {
                    let is_dir = (info.attrs() & FILE_ATTRIBUTE_DIRECTORY) != 0;
                    return Some((info.mtime_ns(), if is_dir { 0 } else { info.size() }));
                }
            }
            return None;
        }
        let is_dir = (attr.attrs() & FILE_ATTRIBUTE_DIRECTORY) != 0;
        Some((attr.mtime_ns(), if is_dir { 0 } else { attr.size() }))
    }

    pub fn file_mtime_ns(path: &str) -> Option<i64> {
        file_stat(path).map(|(m, _)| m)
    }

    pub fn file_identity_of_handle(handle: isize) -> Option<FileIdentity> {
        if handle == 0 || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
            return None;
        }
        let mut info = Win32ByHandleFileInfo::zeroed();
        if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
            return None;
        }
        if (info.attrs() & FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return None;
        }
        let volume = info.volume_serial() as u64;
        let index = info.file_index();
        if volume == 0 && index == 0 {
            return None;
        }
        Some(FileIdentity { volume, index })
    }

    pub fn file_identity_of_path(path: &str) -> Option<FileIdentity> {
        let wide = to_wide_long_nul(path);
        // FILE_READ_ATTRIBUTES queries metadata without claiming read/write/delete share bits, so
        // it succeeds even when another process holds an exclusive or read-only sharing lock.
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return None;
        }
        let _guard = HandleGuard(h);
        file_identity_of_handle(h)
    }

    pub fn create_dir_all(path: &str) -> bool {
        let stripped = strip_win_extended_prefix(path);
        let norm = cx_core::services::workshop::normalize_path(&stripped, true);
        let trimmed = norm.trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            return false;
        }
        let b = trimmed.as_bytes();
        // Skip drive prefix "C:" or UNC "\\server\share" root prefix.
        let mut idx = if b.len() >= 2 && b[1] == b':' {
            2
        } else if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
            let mut p = 2usize;
            while p < b.len() && (b[p] == b'\\' || b[p] == b'/') {
                p += 1;
            }
            while p < b.len() && b[p] != b'\\' && b[p] != b'/' {
                p += 1;
            }
            while p < b.len() && (b[p] == b'\\' || b[p] == b'/') {
                p += 1;
            }
            while p < b.len() && b[p] != b'\\' && b[p] != b'/' {
                p += 1;
            }
            p
        } else {
            0
        };
        while idx <= b.len() {
            if idx == b.len() || b[idx] == b'\\' || b[idx] == b'/' {
                let prefix = &trimmed[..idx];
                if !prefix.is_empty() && !prefix.ends_with(':') && !is_dir(prefix) {
                    let wide = to_wide_long_nul(prefix);
                    let ok = unsafe { CreateDirectoryW(wide.as_ptr(), core::ptr::null_mut()) };
                    if ok == 0 && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS && !is_dir(prefix) {
                        return false;
                    }
                }
            }
            idx += 1;
        }
        is_dir(trimmed)
    }

    pub fn write_file_atomic(path: &str, data: &[u8]) -> bool {
        let pid = unsafe { GetCurrentProcessId() };
        let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = format!("{path}.tmp.{pid}.{seq}");
        let wide_tmp = to_wide_long_nul(&tmp);
        let h = unsafe {
            CreateFileW(
                wide_tmp.as_ptr(),
                GENERIC_WRITE,
                0,
                core::ptr::null_mut(),
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return false;
        }
        let mut ok = true;
        {
            let _guard = HandleGuard(h);
            let mut off = 0usize;
            while off < data.len() {
                let want = (data.len() - off).min(u32::MAX as usize) as u32;
                let mut written = 0u32;
                let res = unsafe {
                    WriteFile(
                        h,
                        data[off..].as_ptr(),
                        want,
                        &mut written,
                        core::ptr::null_mut(),
                    )
                };
                if res == 0 || written == 0 {
                    ok = false;
                    break;
                }
                off += written as usize;
            }
            if ok && unsafe { FlushFileBuffers(h) } == 0 {
                ok = false;
            }
        }
        if !ok {
            unsafe { DeleteFileW(wide_tmp.as_ptr()) };
            return false;
        }
        let wide_dst = to_wide_long_nul(path);
        let mut moved = 0;
        for attempt in 0..5u32 {
            moved = unsafe {
                MoveFileExW(
                    wide_tmp.as_ptr(),
                    wide_dst.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if moved != 0 {
                break;
            }
            let err = unsafe { GetLastError() };
            if !matches!(
                err,
                ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED | ERROR_LOCK_VIOLATION
            ) || attempt == 4
            {
                break;
            }
            unsafe { Sleep(10) };
        }
        if moved == 0 {
            unsafe { DeleteFileW(wide_tmp.as_ptr()) };
            return false;
        }
        true
    }

    fn write_all_handle(h: isize, data: &[u8]) -> Result<(), i32> {
        const ERROR_WRITE_FAULT: i32 = 29;
        let mut off = 0usize;
        while off < data.len() {
            let want = (data.len() - off).min(u32::MAX as usize) as u32;
            let mut written = 0u32;
            let res = unsafe {
                WriteFile(
                    h,
                    data[off..].as_ptr(),
                    want,
                    &mut written,
                    core::ptr::null_mut(),
                )
            };
            if res == 0 {
                return Err(unsafe { GetLastError() } as i32);
            }
            if written == 0 {
                return Err(ERROR_WRITE_FAULT);
            }
            off += written as usize;
        }
        Ok(())
    }

    pub fn append_file_private(path: &str, data: &[u8]) -> bool {
        if path.is_empty() || path.contains('\0') {
            return false;
        }
        let wide = to_wide_long_nul(path);
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_APPEND_DATA,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null_mut(),
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return false;
        }
        let _guard = HandleGuard(h);
        write_all_handle(h, data).is_ok()
    }

    pub fn create_file_private_new(path: &str, data: &[u8]) -> Result<(), i32> {
        const ERROR_INVALID_NAME: i32 = 123;
        if path.is_empty() || path.contains('\0') {
            return Err(ERROR_INVALID_NAME);
        }
        let wide = to_wide_long_nul(path);
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null_mut(),
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return Err(unsafe { GetLastError() } as i32);
        }
        let res = {
            let _guard = HandleGuard(h);
            write_all_handle(h, data)
        };
        if let Err(err) = res {
            unsafe { DeleteFileW(wide.as_ptr()) };
            return Err(err);
        }
        Ok(())
    }

    pub fn remove_file(path: &str) -> Result<(), i32> {
        /// `ERROR_INVALID_NAME`: an empty path, or one holding a NUL, names no file.
        const INVALID_NAME: i32 = 123;
        if path.is_empty() || path.contains('\0') {
            return Err(INVALID_NAME);
        }
        let wide = to_wide_long_nul(path);
        // SAFETY: `wide` is NUL-terminated and outlives the call, which only reads it.
        if unsafe { DeleteFileW(wide.as_ptr()) } != 0 {
            return Ok(());
        }
        // SAFETY: reads this thread's last-error value; no preconditions.
        Err(unsafe { GetLastError() } as i32)
    }

    pub fn copy_file_new(src: &str, dst: &str) -> Result<(), i32> {
        const ERROR_FILE_EXISTS: i32 = 80;
        const ERROR_INVALID_NAME: i32 = 123;
        if src.is_empty() || dst.is_empty() || src.contains('\0') || dst.contains('\0') {
            return Err(ERROR_INVALID_NAME);
        }
        if path_exists(dst) {
            return Err(ERROR_FILE_EXISTS);
        }
        let tmp = format!("{dst}.part");
        let _ = remove_file(&tmp);
        let (wide_src, wide_tmp, wide_dst) = (to_wide_long_nul(src), to_wide_long_nul(&tmp), to_wide_long_nul(dst));
        // SAFETY: every path is NUL-terminated and outlives the calls, which only read them. CopyFileW carries the
        // modification time over, and MoveFileExW without MOVEFILE_REPLACE_EXISTING refuses an existing target.
        let done = unsafe {
            CopyFileW(wide_src.as_ptr(), wide_tmp.as_ptr(), 1) != 0
                && MoveFileExW(wide_tmp.as_ptr(), wide_dst.as_ptr(), 0) != 0
        };
        if done {
            return Ok(());
        }
        // SAFETY: reads this thread's last-error value; no preconditions.
        let err = unsafe { GetLastError() } as i32;
        let _ = remove_file(&tmp);
        Err(err)
    }

    pub fn read_dir(path: &str) -> Option<Vec<DirEntry>> {
        let pattern = raw_join_win(path, "*");
        let wide = to_wide_long_nul(&pattern);
        let mut data = Win32FindDataW::zeroed();
        let h = unsafe { FindFirstFileW(wide.as_ptr(), &mut data) };
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return None;
        }
        let _guard = FindGuard(h);
        let mut out = Vec::new();
        loop {
            let name = data.file_name();
            if name != "." && name != ".." && !name.is_empty() {
                let attrs = data.attrs();
                let is_symlink = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
                    && matches!(
                        data.reserved0(),
                        IO_REPARSE_TAG_SYMLINK | IO_REPARSE_TAG_MOUNT_POINT
                    );
                if is_symlink {
                    let full = raw_join_win(path, &name);
                    let wfull = to_wide_long_nul(&full);
                    let fh = unsafe {
                        CreateFileW(
                            wfull.as_ptr(),
                            0,
                            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                            core::ptr::null_mut(),
                            OPEN_EXISTING,
                            FILE_FLAG_BACKUP_SEMANTICS,
                            0,
                        )
                    };
                    if fh != INVALID_HANDLE_VALUE && fh != 0 {
                        let _fh_guard = HandleGuard(fh);
                        let mut info = Win32ByHandleFileInfo::zeroed();
                        if unsafe { GetFileInformationByHandle(fh, &mut info) } != 0 {
                            let is_dir = (info.attrs() & FILE_ATTRIBUTE_DIRECTORY) != 0;
                            let size = if is_dir { 0 } else { info.size() };
                            out.push(DirEntry {
                                name,
                                is_dir,
                                is_symlink: true,
                                size,
                                mtime_ns: info.mtime_ns(),
                            });
                        }
                    }
                } else {
                    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
                    let size = if is_dir { 0 } else { data.size() };
                    let mtime_ns = data.mtime_ns();
                    out.push(DirEntry {
                        name,
                        is_dir,
                        is_symlink: false,
                        size,
                        mtime_ns,
                    });
                }
            }
            if unsafe { FindNextFileW(h, &mut data) } == 0 {
                break;
            }
        }
        Some(out)
    }

    pub fn path_exists(path: &str) -> bool {
        let wide = to_wide_long_nul(path);
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if attrs == INVALID_FILE_ATTRIBUTES {
            return false;
        }
        if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            let h = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    core::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    0,
                )
            };
            if h == INVALID_HANDLE_VALUE || h == 0 {
                return false;
            }
            let _guard = HandleGuard(h);
        }
        true
    }

    pub fn is_dir(path: &str) -> bool {
        let wide = to_wide_long_nul(path);
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if attrs == INVALID_FILE_ATTRIBUTES || (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return false;
        }
        if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            let h = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    core::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    0,
                )
            };
            if h == INVALID_HANDLE_VALUE || h == 0 {
                return false;
            }
            let _guard = HandleGuard(h);
            let mut info = Win32ByHandleFileInfo::zeroed();
            return unsafe { GetFileInformationByHandle(h, &mut info) } != 0
                && (info.attrs() & FILE_ATTRIBUTE_DIRECTORY) != 0;
        }
        true
    }

    pub fn canonicalize_dir(path: &str) -> String {
        let norm = cx_core::services::workshop::normalize_path(path, true);
        let wide = to_wide_long_nul(&norm);
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                0,
            )
        };
        if h != INVALID_HANDLE_VALUE && h != 0 {
            let _guard = HandleGuard(h);
            let mut buf = vec![0u16; 4096];
            let n = unsafe {
                GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, FILE_NAME_NORMALIZED)
            };
            if n > 0 && (n as usize) < buf.len() {
                let s = String::from_utf16_lossy(&buf[..n as usize]);
                let stripped = strip_win_extended_prefix(&s);
                return cx_core::services::workshop::normalize_path(&stripped, true);
            }
        }
        let mut buf = vec![0u16; 4096];
        let n = unsafe {
            GetFullPathNameW(
                wide.as_ptr(),
                buf.len() as u32,
                buf.as_mut_ptr(),
                core::ptr::null_mut(),
            )
        };
        if n > 0 && (n as usize) < buf.len() {
            let s = String::from_utf16_lossy(&buf[..n as usize]);
            let stripped = strip_win_extended_prefix(&s);
            return cx_core::services::workshop::normalize_path(&stripped, true);
        }
        norm
    }

    pub fn current_exe_dir() -> Option<String> {
        let mut buf = vec![0u16; 4096];
        let n = unsafe { GetModuleFileNameW(0, buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 || (n as usize) >= buf.len() {
            return None;
        }
        let exe = String::from_utf16_lossy(&buf[..n as usize]);
        cx_core::services::workshop::parent_dir(&exe, true)
    }

    pub fn get_env(name: &str) -> Option<String> {
        let wname = to_wide_nul(name);
        let mut buf = vec![0u16; 2048];
        let n = unsafe { GetEnvironmentVariableW(wname.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 {
            return None;
        }
        if (n as usize) >= buf.len() {
            buf = vec![0u16; (n as usize) + 1];
            let n2 = unsafe {
                GetEnvironmentVariableW(wname.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
            };
            if n2 == 0 || (n2 as usize) >= buf.len() {
                return None;
            }
            return Some(String::from_utf16_lossy(&buf[..n2 as usize]));
        }
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }

    fn reg_read_sz(root: isize, subkey: &str, value_name: &str, wow32: bool) -> Option<String> {
        let wk = to_wide_nul(subkey);
        let wv = to_wide_nul(value_name);
        let mut hkey = 0isize;
        let sam = KEY_READ | if wow32 { KEY_WOW64_32KEY } else { 0 };
        if unsafe { RegOpenKeyExW(root, wk.as_ptr(), 0, sam, &mut hkey) } != 0 || hkey == 0 {
            return None;
        }
        let _guard = RegGuard(hkey);
        let mut reg_type = 0u32;
        let mut bytes_len = 4096u32;
        let mut buf = vec![0u8; bytes_len as usize];
        let rc = unsafe {
            RegQueryValueExW(
                hkey,
                wv.as_ptr(),
                core::ptr::null_mut(),
                &mut reg_type,
                buf.as_mut_ptr(),
                &mut bytes_len,
            )
        };
        if rc != 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) || bytes_len < 2 {
            return None;
        }
        let count = (bytes_len as usize).min(buf.len()) / 2;
        let mut wchars = Vec::with_capacity(count);
        for i in 0..count {
            let u = u16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]);
            if u == 0 {
                break;
            }
            wchars.push(u);
        }
        if wchars.is_empty() {
            return None;
        }
        let val = if reg_type == REG_EXPAND_SZ {
            wchars.push(0);
            let mut exp = vec![0u16; 4096];
            let n = unsafe { ExpandEnvironmentStringsW(wchars.as_ptr(), exp.as_mut_ptr(), exp.len() as u32) };
            if n > 0 && (n as usize) <= exp.len() {
                String::from_utf16_lossy(&exp[..(n as usize).saturating_sub(1)])
            } else {
                wchars.pop();
                String::from_utf16_lossy(&wchars)
            }
        } else {
            String::from_utf16_lossy(&wchars)
        };
        Some(cx_core::services::workshop::normalize_path(&val, true))
    }

    pub fn windows_steam_registry_paths() -> Vec<String> {
        let mut out = Vec::new();
        if let Some(p) = reg_read_sz(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath", false) {
            out.push(p);
        }
        if let Some(p) = reg_read_sz(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "InstallPath",
            false,
        ) {
            out.push(p);
        }
        if let Some(p) = reg_read_sz(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Valve\\Steam",
            "InstallPath",
            false,
        ) {
            out.push(p);
        }
        out
    }

    pub fn engine_fs_path(path: &str) -> String {
        let norm = cx_core::services::workshop::normalize_path(path, true);
        if norm.is_ascii() {
            return norm;
        }
        let wide = to_wide_long_nul(&norm);
        if wide.len() <= 1 {
            return norm;
        }
        let mut short = vec![0u16; 1024];
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
        if n > 0 && (n as usize) < short.len() {
            let s = String::from_utf16_lossy(&short[..n as usize]);
            return strip_win_extended_prefix(&s);
        }
        norm
    }

    pub fn engine_fs_path_bytes(path: &str) -> Vec<u8> {
        let fs = engine_fs_path(path);
        if fs.is_ascii() {
            return fs.into_bytes();
        }
        let wide: Vec<u16> = fs.encode_utf16().collect();
        let Ok(wide_len) = i32::try_from(wide.len()) else {
            return fs.into_bytes();
        };
        if wide_len == 0 {
            return Vec::new();
        }
        let need = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                0,
                wide.as_ptr(),
                wide_len,
                core::ptr::null_mut(),
                0,
                core::ptr::null(),
                core::ptr::null_mut(),
            )
        };
        if need <= 0 {
            return fs.into_bytes();
        }
        let mut out = vec![0u8; need as usize];
        let written = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                0,
                wide.as_ptr(),
                wide_len,
                out.as_mut_ptr(),
                need,
                core::ptr::null(),
                core::ptr::null_mut(),
            )
        };
        if written <= 0 {
            return fs.into_bytes();
        }
        out.truncate(written as usize);
        out
    }

    struct WinWatchEntry {
        handle: isize,
        dir: String,
        canon_key: String,
        watch_subtree: bool,
    }

    pub struct DirWatcherImp {
        entries: Vec<WinWatchEntry>,
        truncated_logged: bool,
        truncated_overflow_pending: bool,
        was_truncated: bool,
    }

    impl Drop for DirWatcherImp {
        fn drop(&mut self) {
            for ent in self.entries.drain(..) {
                if ent.handle != 0 && ent.handle != INVALID_HANDLE_VALUE {
                    unsafe { FindCloseChangeNotification(ent.handle) };
                }
            }
        }
    }

    fn has_watched_ancestor(seen_canons: &BTreeSet<String>, canon_key: &str) -> bool {
        let cb = canon_key.as_bytes();
        for anc in seen_canons {
            let ab = anc.as_bytes();
            if !ab.is_empty()
                && ab.len() <= cb.len()
                && cb[..ab.len()].eq_ignore_ascii_case(ab)
                && (ab.len() == cb.len()
                    || anc.ends_with('\\')
                    || anc.ends_with('/')
                    || cb[ab.len()] == b'\\'
                    || cb[ab.len()] == b'/')
            {
                return true;
            }
        }
        false
    }

    fn scan_win_symlinks(
        dir: &str,
        depth: u8,
        max_depth: u8,
        seen_subtree_canons: &mut BTreeSet<String>,
        seen_exact: &mut BTreeSet<String>,
        out: &mut Vec<(String, String, bool)>,
        truncated: &mut bool,
    ) {
        if depth >= max_depth.min(6) {
            return;
        }
        let Some(entries) = read_dir(dir) else {
            return;
        };
        for ent in entries {
            if !ent.is_dir || cx_core::services::mod_manifest::is_ignored_dir_name(&ent.name) {
                continue;
            }
            let sub = raw_join_win(dir, &ent.name);
            if ent.is_symlink {
                let canon_key = cx_core::services::workshop::dedup_key(&canonicalize_dir(&sub), true);
                if has_watched_ancestor(seen_subtree_canons, &canon_key)
                    || !seen_exact.insert(canon_key.clone())
                {
                    continue;
                }
                if out.len() >= MAXIMUM_WAIT_OBJECTS {
                    *truncated = true;
                    return;
                }
                seen_subtree_canons.insert(canon_key.clone());
                out.push((sub.clone(), canon_key, true));
                scan_win_symlinks(
                    &sub,
                    depth + 1,
                    max_depth,
                    seen_subtree_canons,
                    seen_exact,
                    out,
                    truncated,
                );
            } else {
                scan_win_symlinks(
                    &sub,
                    depth + 1,
                    max_depth,
                    seen_subtree_canons,
                    seen_exact,
                    out,
                    truncated,
                );
            }
        }
    }

    impl DirWatcherImp {
        pub fn new() -> Option<Self> {
            Some(Self {
                entries: Vec::new(),
                truncated_logged: false,
                truncated_overflow_pending: false,
                was_truncated: false,
            })
        }

        pub fn backend_name(&self) -> &'static str {
            "FindFirstChangeNotificationW"
        }

        pub fn sync_roots_with_depths(&mut self, roots: &[(String, u8)]) {
            let mut merged: BTreeMap<String, (String, u8)> = BTreeMap::new();
            for (r, max_depth) in roots {
                if !is_dir(r) {
                    continue;
                }
                let canon_key = cx_core::services::workshop::dedup_key(&canonicalize_dir(r), true);
                match merged.get_mut(&canon_key) {
                    Some((dir_slot, prev_d)) => {
                        if *max_depth > *prev_d {
                            *prev_d = *max_depth;
                            *dir_slot = r.clone();
                        }
                    }
                    None => {
                        merged.insert(canon_key, (r.clone(), *max_depth));
                    }
                }
            }

            let mut candidates: Vec<(String, String, u8)> = merged
                .into_iter()
                .map(|(canon_key, (r, d))| (r, canon_key, d))
                .collect();
            candidates.sort_by(|a, b| {
                let a_sub = a.2 > 0;
                let b_sub = b.2 > 0;
                b_sub
                    .cmp(&a_sub)
                    .then_with(|| a.1.len().cmp(&b.1.len()))
                    .then_with(|| a.1.cmp(&b.1))
            });

            let mut seen_subtree_canons = BTreeSet::new();
            let mut seen_exact = BTreeSet::new();
            let mut desired: Vec<(String, String, bool)> = Vec::new();
            let mut truncated = false;
            for (root, canon_key, root_depth) in candidates {
                if has_watched_ancestor(&seen_subtree_canons, &canon_key) {
                    continue;
                }
                if desired.len() >= MAXIMUM_WAIT_OBJECTS {
                    truncated = true;
                    break;
                }
                if !seen_exact.insert(canon_key.clone()) {
                    continue;
                }
                let watch_subtree = root_depth > 0;
                desired.push((root.clone(), canon_key.clone(), watch_subtree));
                if watch_subtree {
                    seen_subtree_canons.insert(canon_key);
                    scan_win_symlinks(
                        &root,
                        0,
                        root_depth,
                        &mut seen_subtree_canons,
                        &mut seen_exact,
                        &mut desired,
                        &mut truncated,
                    );
                }
            }
            if truncated {
                if !self.was_truncated {
                    self.truncated_overflow_pending = true;
                }
                if !self.truncated_logged {
                    self.truncated_logged = true;
                    crate::runtime::log::global_always(
                        "Mods: Windows directory watch limit (64 handles) reached; extra links/symlinks will require manual refresh",
                    );
                }
            }
            self.was_truncated = truncated;

            let desired_map: BTreeMap<String, bool> =
                desired.iter().map(|(_, c, ws)| (c.clone(), *ws)).collect();
            let mut i = self.entries.len();
            while i > 0 {
                i -= 1;
                let remove = match desired_map.get(&self.entries[i].canon_key) {
                    None => true,
                    Some(&ws) => self.entries[i].watch_subtree != ws,
                };
                if remove {
                    let removed = self.entries.remove(i);
                    if removed.handle != 0 && removed.handle != INVALID_HANDLE_VALUE {
                        unsafe { FindCloseChangeNotification(removed.handle) };
                    }
                }
            }

            for (dir, canon_key, watch_subtree) in desired {
                if let Some(ent) = self.entries.iter_mut().find(|e| e.canon_key == canon_key) {
                    ent.dir = dir;
                    continue;
                }
                if self.entries.len() >= MAXIMUM_WAIT_OBJECTS {
                    break;
                }
                let wide = to_wide_long_nul(&dir);
                let handle = unsafe {
                    FindFirstChangeNotificationW(wide.as_ptr(), i32::from(watch_subtree), WIN_WATCH_MASK)
                };
                if handle != 0 && handle != INVALID_HANDLE_VALUE {
                    self.entries.push(WinWatchEntry {
                        handle,
                        dir,
                        canon_key,
                        watch_subtree,
                    });
                }
            }
        }

        pub fn wait_events(&mut self, timeout_ms: i32, out: &mut Vec<WatchEvent>) -> bool {
            let start_len = out.len();
            if self.truncated_overflow_pending {
                self.truncated_overflow_pending = false;
                out.push(WatchEvent {
                    dir: String::new(),
                    name: String::new(),
                    is_dir: true,
                    kind: WatchEventKind::Overflow,
                });
                return true;
            }
            if self.entries.is_empty() {
                unsafe { Sleep(timeout_ms.clamp(0, 500) as u32) };
                return false;
            }
            let handles: Vec<isize> = self.entries.iter().map(|e| e.handle).collect();
            let rc = unsafe {
                WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, timeout_ms.max(0) as u32)
            };
            if rc == WAIT_TIMEOUT {
                return false;
            }
            if rc < WAIT_OBJECT_0 || rc >= WAIT_OBJECT_0 + handles.len() as u32 {
                let mut dead = Vec::new();
                for (idx, &h) in handles.iter().enumerate() {
                    if unsafe { WaitForMultipleObjects(1, &h, 0, 0) } == WAIT_FAILED {
                        dead.push(idx);
                        out.push(WatchEvent {
                            dir: self.entries[idx].dir.clone(),
                            name: String::new(),
                            is_dir: true,
                            kind: WatchEventKind::DirStructureChanged,
                        });
                    }
                }
                if dead.is_empty() {
                    unsafe { Sleep(50) };
                    return false;
                }
                for idx in dead.into_iter().rev() {
                    let removed = self.entries.remove(idx);
                    if removed.handle != 0 && removed.handle != INVALID_HANDLE_VALUE {
                        unsafe { FindCloseChangeNotification(removed.handle) };
                    }
                }
                return out.len() > start_len;
            }

            let first_idx = (rc - WAIT_OBJECT_0) as usize;
            let mut dead = Vec::new();
            for (idx, &h) in handles.iter().enumerate() {
                let single = if idx == first_idx {
                    WAIT_OBJECT_0
                } else {
                    unsafe { WaitForMultipleObjects(1, &h, 0, 0) }
                };
                if single == WAIT_FAILED {
                    dead.push(idx);
                    out.push(WatchEvent {
                        dir: self.entries[idx].dir.clone(),
                        name: String::new(),
                        is_dir: true,
                        kind: WatchEventKind::DirStructureChanged,
                    });
                    continue;
                }
                if single != WAIT_OBJECT_0 {
                    continue;
                }
                out.push(WatchEvent {
                    dir: self.entries[idx].dir.clone(),
                    name: String::new(),
                    is_dir: true,
                    kind: WatchEventKind::Overflow,
                });
                if unsafe { FindNextChangeNotification(h) } == 0 {
                    dead.push(idx);
                    out.push(WatchEvent {
                        dir: self.entries[idx].dir.clone(),
                        name: String::new(),
                        is_dir: true,
                        kind: WatchEventKind::DirStructureChanged,
                    });
                }
            }
            for idx in dead.into_iter().rev() {
                let removed = self.entries.remove(idx);
                if removed.handle != 0 && removed.handle != INVALID_HANDLE_VALUE {
                    unsafe { FindCloseChangeNotification(removed.handle) };
                }
            }
            out.len() > start_len
        }
    }
}

#[cfg(all(target_os = "linux", not(miri)))]
#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn linux_fs_atomic_write_read_dir_and_env_work() {
        let base = format!("/tmp/cx-fs-os-test-{}", crate::platform::clock::monotonic_ticks());
        let sub = format!("{base}/SubDir");
        std::fs::create_dir_all(&sub).unwrap();
        let file = format!("{base}/Hello.TGA");
        let data = b"hello workshop\nline2\n";
        assert!(write_file_atomic(&file, data));
        assert!(path_exists(&file));
        assert!(!is_dir(&file));
        let got = read_file_bytes(&file, 4096).unwrap();
        assert_eq!(got, data);
        let sub_range = read_file_range(&file, 6, 8).unwrap();
        assert_eq!(&sub_range, b"workshop");
        let eof_range = read_file_range(&file, 15, 64).unwrap();
        assert_eq!(&eof_range, b"line2\n");
        assert!(file_mtime_ns(&file).unwrap_or(0) > 0);

        let nested = format!("{base}/a/b/c");
        assert!(create_dir_all(&nested));
        assert!(is_dir(&nested));
        assert!(create_dir_all(&nested));

        let link_dir = format!("{base}/LinkedSub");
        std::os::unix::fs::symlink(&sub, &link_dir).unwrap();

        let entries = read_dir(&base).unwrap();
        let f_ent = entries.iter().find(|e| e.name == "Hello.TGA").unwrap();
        assert!(!f_ent.is_dir);
        assert_eq!(f_ent.size, data.len() as u64);
        assert!(f_ent.mtime_ns > 0);

        let d_ent = entries.iter().find(|e| e.name == "SubDir").unwrap();
        assert!(d_ent.is_dir);

        let l_ent = entries.iter().find(|e| e.name == "LinkedSub").unwrap();
        assert!(l_ent.is_dir);
        assert!(l_ent.is_symlink);

        let _ = std::fs::remove_dir_all(&base);
        assert!(!path_exists(&file));

        assert!(is_dir("/tmp"));
        let exe_dir = current_exe_dir();
        assert!(exe_dir.is_some());
        assert!(is_dir(exe_dir.as_deref().unwrap()));
        assert!(!canonicalize_dir("/tmp/.").is_empty());
        assert!(get_env("PATH").is_some());
    }

    #[test]
    fn copy_file_new_keeps_time_and_never_overwrites() {
        let base = format!("/tmp/cx-fs-os-copy-{}", crate::platform::clock::monotonic_ticks());
        std::fs::create_dir_all(&base).unwrap();
        let (src, dst) = (format!("{base}/a.txt"), format!("{base}/b.txt"));
        let data = alloc::vec![b'x'; 200_000];
        std::fs::write(&src, &data).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&src).unwrap().set_modified(old).unwrap();

        assert_eq!(copy_file_new(&src, &dst), Ok(()));
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert_eq!(file_mtime_ns(&dst), Some(1_700_000_000_000_000_000));
        assert!(!path_exists(&format!("{dst}.part")));

        std::fs::write(&dst, b"mine").unwrap();
        assert_eq!(copy_file_new(&src, &dst), Err(17));
        assert_eq!(std::fs::read(&dst).unwrap(), b"mine");
        assert!(copy_file_new(&format!("{base}/none"), &format!("{base}/c")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn linux_dir_watcher_detects_edits_and_new_subdirs() {
        let base = format!("/tmp/cx-dir-watch-test-{}", crate::platform::clock::monotonic_ticks());
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let mut watcher = DirWatcher::new().expect("inotify watcher");
        assert_eq!(watcher.backend_name(), "inotify");
        watcher.sync_roots(&[base.clone()], 8);

        let mut evs = Vec::new();
        let mtr = format!("{base}/hero.mtr");
        std::fs::write(&mtr, b"renderhint normalandspecmapped\n").unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(
            evs.iter().any(|e| !e.is_dir && e.name == "hero.mtr" && e.kind == WatchEventKind::Changed),
            "expected Changed event for hero.mtr, got {evs:?}"
        );

        evs.clear();
        std::fs::remove_file(&mtr).unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(
            evs.iter().any(|e| !e.is_dir && e.name == "hero.mtr" && e.kind == WatchEventKind::Removed),
            "expected Removed event for hero.mtr, got {evs:?}"
        );

        evs.clear();
        let sub = format!("{base}/nested_pack");
        std::fs::create_dir_all(&sub).unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(
            evs.iter().any(|e| e.is_dir && e.name == "nested_pack" && e.kind == WatchEventKind::DirStructureChanged),
            "expected DirStructureChanged for nested_pack, got {evs:?}"
        );

        // Creating a file inside the newly created subdir works immediately without re-syncing.
        evs.clear();
        let mdl = format!("{sub}/blade.mdl");
        std::fs::write(&mdl, b"model dummy\n").unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(
            evs.iter().any(|e| !e.is_dir && e.name == "blade.mdl" && e.kind == WatchEventKind::Changed),
            "expected Changed for file inside newly created subdir, got {evs:?}"
        );

        // Regression: empty create_dir_all returns false, raw_join preserves spaces, per-root depth + dir symlink creation works.
        assert!(!create_dir_all(""));
        assert_eq!(raw_join_posix("/a", " b "), "/a/ b ");
        assert_eq!(engine_fs_path_bytes("/tmp/caf\u{00E9}"), b"/tmp/caf\xC3\xA9");

        let inactive_pack = format!("{base}/disabled_pack");
        let active_pack = format!("{base}/active_pack");
        std::fs::create_dir_all(&inactive_pack).unwrap();
        std::fs::create_dir_all(&active_pack).unwrap();
        let target_pack = format!("{base}_link_target");
        let _ = std::fs::remove_dir_all(&target_pack);
        std::fs::create_dir_all(&target_pack).unwrap();

        watcher.sync_roots_with_depths(&[(base.clone(), 0), (active_pack.clone(), 8)]);
        while watcher.wait_events(10, &mut evs) {}
        evs.clear();
        std::fs::write(format!("{inactive_pack}/ignored.mdl"), b"x").unwrap();
        assert!(!watcher.wait_events(40, &mut evs));
        std::fs::write(format!("{active_pack}/watched.mdl"), b"y").unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(evs.iter().any(|e| e.name == "watched.mdl" && e.kind == WatchEventKind::Changed));

        evs.clear();
        let sym_sub = format!("{active_pack}/linked_sub");
        std::os::unix::fs::symlink(&target_pack, &sym_sub).unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(
            evs.iter().any(|e| e.is_dir && e.name == "linked_sub" && e.kind == WatchEventKind::DirStructureChanged),
            "expected DirStructureChanged for created dir symlink, got {evs:?}"
        );
        evs.clear();
        std::fs::write(format!("{target_pack}/from_sym.tga"), b"z").unwrap();
        assert!(watcher.wait_events(250, &mut evs));
        assert!(evs.iter().any(|e| !e.is_dir && e.name == "from_sym.tga" && e.kind == WatchEventKind::Changed));

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&target_pack);
    }

    #[test]
    fn linux_file_identity_survives_rename_and_rejects_dirs_and_missing() {
        use std::os::fd::AsRawFd;
        use std::os::linux::fs::MetadataExt;

        let base = format!("/tmp/cx-file-id-test-{}", crate::platform::clock::monotonic_ticks());
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let p1 = format!("{base}/cx.log");
        let p2 = format!("{base}/cx.1.log");
        std::fs::write(&p1, b"first\n").unwrap();
        let meta = std::fs::metadata(&p1).unwrap();
        let expected = FileIdentity {
            volume: meta.st_dev(),
            index: meta.st_ino(),
        };

        assert_eq!(file_identity_of_path(&p1), Some(expected));
        {
            let f = std::fs::File::open(&p1).unwrap();
            assert_eq!(file_identity_of_handle(f.as_raw_fd() as isize), Some(expected));
        }

        // Rename cx.log -> cx.1.log and create a fresh cx.log: identity follows the original file.
        std::fs::rename(&p1, &p2).unwrap();
        std::fs::write(&p1, b"second\n").unwrap();
        assert_eq!(file_identity_of_path(&p2), Some(expected));
        let fresh = file_identity_of_path(&p1).expect("new cx.log identity");
        assert_ne!(fresh, expected);

        // Directories, missing files, and invalid handles return None.
        assert_eq!(file_identity_of_path(&base), None);
        assert_eq!(file_identity_of_path(&format!("{base}/missing.log")), None);
        assert_eq!(file_identity_of_handle(-1), None);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn linux_private_create_and_append_enforce_mode_and_excl() {
        use std::os::unix::fs::PermissionsExt;

        let base = format!(
            "/tmp/cx-fs-private-test-{}",
            crate::platform::clock::monotonic_ticks()
        );
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let p = format!("{base}/session.txt");
        assert_eq!(create_file_private_new(&p, b"header\n"), Ok(()));
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Second create_file_private_new must fail with EEXIST without clobbering.
        assert_eq!(create_file_private_new(&p, b"overwrite"), Err(17));
        assert_eq!(std::fs::read(&p).unwrap(), b"header\n");

        // Append extends cleanly and preserves 0600 mode.
        assert!(append_file_private(&p, b"line1\n"));
        assert!(append_file_private(&p, b"line2\n"));
        assert_eq!(std::fs::read(&p).unwrap(), b"header\nline1\nline2\n");
        let mode_after = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode_after, 0o600);

        // Append on a brand-new file creates it with 0600.
        let p2 = format!("{base}/created_by_append.txt");
        assert!(append_file_private(&p2, b"first\n"));
        assert_eq!(std::fs::read(&p2).unwrap(), b"first\n");
        let mode2 = std::fs::metadata(&p2).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode2, 0o600);

        // Symlink refusal (O_NOFOLLOW).
        let link = format!("{base}/link.txt");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        assert!(!append_file_private(&link, b"nope\n"));
        assert!(create_file_private_new(&link, b"nope\n").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}
