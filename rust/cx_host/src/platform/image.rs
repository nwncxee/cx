//! Platform-specific image identity, `/proc/self/maps` parsing, and dynamic export resolution.

use alloc::string::String;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImageIdentity {
    pub key: String,
    pub image_lo: u64,
    pub image_hi: u64,
    pub pe_stamp: u32,
    pub base: usize,
}

/// Pure Linux identity extraction from ELF bytes, `/proc/self/maps` bytes, and resolved exe path.
pub fn parse_linux_identity_from_parts(exe: &[u8], maps: &[u8], exe_path: &[u8]) -> ImageIdentity {
    let range = cx_core::framework::image_id::parse_maps_image_range(maps, exe_path);
    let mut id = ImageIdentity {
        key: String::from("no-elf-header"),
        image_lo: range.lo,
        image_hi: range.hi,
        pe_stamp: 0,
        base: range.lo as usize,
    };

    let Some(hdr) = cx_core::framework::image_id::parse_elf64_header(exe) else {
        return id;
    };
    id.key = String::from("no-build-id");

    let ph_off = hdr.phoff as usize;
    let ph_size = hdr.phentsize as usize;
    for i in 0..(hdr.phnum as usize) {
        let Some(off) = i.checked_mul(ph_size).and_then(|d| ph_off.checked_add(d)) else {
            break;
        };
        let Some(end) = off.checked_add(ph_size) else {
            break;
        };
        let Some(ph) = exe.get(off..end) else {
            break;
        };
        let Some(note) = cx_core::framework::image_id::parse_elf64_pt_note(ph) else {
            continue;
        };
        let n_off = note.offset as usize;
        let n_len = note.size as usize;
        if let Some(n_end) = n_off.checked_add(n_len)
            && let Some(notes) = exe.get(n_off..n_end)
            && let Some(build_id) = cx_core::framework::image_id::parse_gnu_build_id(notes)
            && let Ok(s) = String::from_utf8(build_id)
        {
            id.key = s;
            return id;
        }
    }
    id
}

/// Pure PE32+ identity extraction from a mapped (or synthetic) PE image slice and load base.
pub fn parse_pe_identity_from_bytes(image: &[u8], base: usize) -> ImageIdentity {
    let mut id = ImageIdentity {
        key: String::from("no-codeview"),
        image_lo: base as u64,
        image_hi: base as u64,
        pe_stamp: 0,
        base,
    };
    let Some(hdr) = cx_core::framework::image_id::parse_pe32_plus_header(image) else {
        return id;
    };
    id.image_hi = (base as u64).saturating_add(hdr.size_of_image as u64);
    id.pe_stamp = hdr.time_date_stamp;
    if let Some(key) = cx_core::framework::image_id::parse_pe_codeview_rsds(image, hdr.debug_rva, hdr.debug_size)
        && let Ok(s) = String::from_utf8(key)
    {
        id.key = s;
    }
    id
}

#[cfg(miri)]
pub fn detect_image_identity() -> ImageIdentity {
    ImageIdentity {
        key: String::from("miri"),
        image_lo: 0,
        image_hi: 0,
        pe_stamp: 0,
        base: 0,
    }
}

#[cfg(miri)]
pub fn find_export(_name: &str) -> isize {
    0
}

#[cfg(miri)]
pub fn sleep_ms(_ms: u32) {}

#[cfg(miri)]
pub fn current_thread_id() -> u64 {
    1
}

#[cfg(miri)]
pub unsafe fn try_read_ptr(addr: isize) -> Option<isize> {
    if addr == 0 {
        None
    } else {
        Some(unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(addr as usize))
        })
    }
}

#[cfg(all(target_os = "linux", not(miri)))]
mod os_impl {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicIsize, Ordering};

    const O_RDONLY: i32 = 0;
    const RTLD_LAZY: i32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }

    #[repr(C)]
    struct IoVec {
        iov_base: *mut c_void,
        iov_len: usize,
    }

    #[link(name = "c")]
    unsafe extern "C" {
        fn open(path: *const u8, oflag: i32, ...) -> i32;
        fn read(fd: i32, buf: *mut u8, count: usize) -> isize;
        fn pread(fd: i32, buf: *mut u8, count: usize, offset: i64) -> isize;
        fn close(fd: i32) -> i32;
        fn readlink(path: *const u8, buf: *mut u8, bufsiz: usize) -> isize;
        fn dlopen(filename: *const u8, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
        fn nanosleep(req: *const Timespec, rem: *mut Timespec) -> i32;
        fn __errno_location() -> *mut i32;
        fn getpid() -> i32;
        fn pthread_self() -> usize;
        fn process_vm_readv(
            pid: i32,
            local_iov: *const IoVec,
            liovcnt: usize,
            remote_iov: *const IoVec,
            riovcnt: usize,
            flags: usize,
        ) -> isize;
    }

    pub unsafe fn try_read_ptr(addr: isize) -> Option<isize> {
        if addr == 0 {
            return None;
        }
        let mut v: isize = 0;
        let local = IoVec {
            iov_base: (&mut v as *mut isize).cast::<c_void>(),
            iov_len: core::mem::size_of::<isize>(),
        };
        let remote = IoVec {
            iov_base: core::ptr::with_exposed_provenance_mut::<c_void>(addr as usize),
            iov_len: core::mem::size_of::<isize>(),
        };
        let got = unsafe { process_vm_readv(getpid(), &local, 1, &remote, 1, 0) };
        if got == core::mem::size_of::<isize>() as isize {
            Some(v)
        } else {
            None
        }
    }

    pub fn sleep_ms(ms: u32) {
        if ms == 0 {
            return;
        }
        const EINTR: i32 = 4;
        let mut req = Timespec {
            tv_sec: (ms / 1000) as i64,
            tv_nsec: ((ms % 1000) as i64) * 1_000_000,
        };
        let mut rem = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        loop {
            let rc = unsafe { nanosleep(&req, &mut rem) };
            if rc == 0 {
                break;
            }
            if unsafe { *__errno_location() } != EINTR {
                break;
            }
            req = rem;
        }
    }

    pub fn current_thread_id() -> u64 {
        let id = unsafe { pthread_self() } as u64;
        if id == 0 { 1 } else { id }
    }

    struct Fd(i32);
    impl Drop for Fd {
        fn drop(&mut self) {
            if self.0 >= 0 {
                unsafe { close(self.0) };
            }
        }
    }

    fn readlink_self_exe() -> Vec<u8> {
        let mut buf = vec![0u8; 4096];
        let n = unsafe { readlink(b"/proc/self/exe\0".as_ptr(), buf.as_mut_ptr(), buf.len()) };
        if n <= 0 {
            return Vec::new();
        }
        buf.truncate(n as usize);
        buf
    }

    fn read_maps() -> Vec<u8> {
        let fd = unsafe { open(b"/proc/self/maps\0".as_ptr(), O_RDONLY) };
        if fd < 0 {
            return Vec::new();
        }
        let _guard = Fd(fd);
        let mut out = Vec::new();
        let mut chunk = [0u8; 4096];
        while out.len() < 16 * 1024 * 1024 {
            let r = unsafe { read(fd, chunk.as_mut_ptr(), chunk.len()) };
            if r <= 0 {
                break;
            }
            out.extend_from_slice(&chunk[..r as usize]);
        }
        out
    }

    fn pread_exact(fd: i32, offset: i64, dst: &mut [u8]) -> bool {
        let mut done = 0usize;
        while done < dst.len() {
            let r = unsafe {
                pread(
                    fd,
                    dst[done..].as_mut_ptr(),
                    dst.len() - done,
                    offset + done as i64,
                )
            };
            if r <= 0 {
                return false;
            }
            done += r as usize;
        }
        true
    }

    pub fn detect_image_identity() -> ImageIdentity {
        let exe_path = readlink_self_exe();
        let maps = read_maps();
        let range = cx_core::framework::image_id::parse_maps_image_range(&maps, &exe_path);
        let mut id = ImageIdentity {
            key: String::from("no-elf-header"),
            image_lo: range.lo,
            image_hi: range.hi,
            pe_stamp: 0,
            base: range.lo as usize,
        };

        let fd = unsafe { open(b"/proc/self/exe\0".as_ptr(), O_RDONLY) };
        if fd < 0 {
            id.key = String::from("unreadable:open");
            return id;
        }
        let _guard = Fd(fd);

        let mut hdr_bytes = [0u8; 64];
        if !pread_exact(fd, 0, &mut hdr_bytes) {
            return id;
        }
        let Some(hdr) = cx_core::framework::image_id::parse_elf64_header(&hdr_bytes) else {
            return id;
        };
        id.key = String::from("no-build-id");

        let ph_size = hdr.phentsize as usize;
        if ph_size == 0 || ph_size > 256 {
            return id;
        }
        let mut ph_buf = vec![0u8; ph_size];
        for i in 0..(hdr.phnum as u64) {
            let Some(off) = hdr.phoff.checked_add(i.saturating_mul(hdr.phentsize as u64)) else {
                break;
            };
            if !pread_exact(fd, off as i64, &mut ph_buf) {
                break;
            }
            let Some(note) = cx_core::framework::image_id::parse_elf64_pt_note(&ph_buf) else {
                continue;
            };
            let n_size = note.size as usize;
            if n_size == 0 || n_size > 65536 {
                continue;
            }
            let mut notes = vec![0u8; n_size];
            if !pread_exact(fd, note.offset as i64, &mut notes) {
                continue;
            }
            if let Some(build_id) = cx_core::framework::image_id::parse_gnu_build_id(&notes)
                && let Ok(s) = String::from_utf8(build_id)
            {
                id.key = s;
                return id;
            }
        }
        id
    }

    static MAIN_HANDLE: AtomicIsize = AtomicIsize::new(0);

    pub fn find_export(name: &str) -> isize {
        let bytes = name.as_bytes();
        if bytes.is_empty() || bytes.contains(&0) {
            return 0;
        }
        let mut main = MAIN_HANDLE.load(Ordering::Acquire);
        if main == 0 {
            main = unsafe { dlopen(core::ptr::null(), RTLD_LAZY) } as isize;
            if main != 0 {
                let _ = MAIN_HANDLE.compare_exchange(0, main, Ordering::AcqRel, Ordering::Acquire);
                main = MAIN_HANDLE.load(Ordering::Acquire);
            }
        }

        let mut stack = [0u8; 512];
        let mut heap = Vec::new();
        let cstr_ptr = if bytes.len() < stack.len() {
            stack[..bytes.len()].copy_from_slice(bytes);
            stack[bytes.len()] = 0;
            stack.as_ptr()
        } else {
            heap.reserve_exact(bytes.len() + 1);
            heap.extend_from_slice(bytes);
            heap.push(0);
            heap.as_ptr()
        };

        if main != 0 {
            let p = (unsafe { dlsym(main as *mut c_void, cstr_ptr) }) as isize;
            if p != 0 {
                return p;
            }
        }
        (unsafe { dlsym(core::ptr::null_mut(), cstr_ptr) }) as isize
    }
}

#[cfg(all(target_os = "windows", not(miri)))]
mod os_impl {
    use super::*;
    use alloc::vec::Vec;

    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_READ_MASK: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        mem_type: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lp_module_name: *const u8) -> isize;
        fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> isize;
        fn Sleep(dw_milliseconds: u32);
        fn GetCurrentThreadId() -> u32;
        fn VirtualQuery(
            lp_address: usize,
            lp_buffer: *mut MemoryBasicInformation,
            dw_length: usize,
        ) -> usize;
    }

    pub unsafe fn try_read_ptr(addr: isize) -> Option<isize> {
        if addr == 0 {
            return None;
        }
        let uaddr = addr as usize;
        let end = uaddr.checked_add(core::mem::size_of::<isize>())?;
        let mut info = core::mem::MaybeUninit::<MemoryBasicInformation>::zeroed();
        let ret = unsafe {
            VirtualQuery(
                uaddr,
                info.as_mut_ptr(),
                core::mem::size_of::<MemoryBasicInformation>(),
            )
        };
        if ret == 0 {
            return None;
        }
        let m = unsafe { info.assume_init() };
        let region_end = m.base_address.checked_add(m.region_size)?;
        if m.state != MEM_COMMIT
            || (m.protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0
            || (m.protect & PAGE_READ_MASK) == 0
            || uaddr < m.base_address
            || end > region_end
        {
            return None;
        }
        Some(unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(uaddr))
        })
    }

    pub fn sleep_ms(ms: u32) {
        unsafe { Sleep(ms) };
    }

    pub fn current_thread_id() -> u64 {
        let id = unsafe { GetCurrentThreadId() } as u64;
        if id == 0 { 1 } else { id }
    }

    pub fn detect_image_identity() -> ImageIdentity {
        let base = unsafe { GetModuleHandleA(core::ptr::null()) };
        if base == 0 {
            return ImageIdentity {
                key: String::from("no-codeview"),
                ..ImageIdentity::default()
            };
        }
        let bptr = base as *const u8;
        let dos_sig = unsafe { core::ptr::read_unaligned(bptr as *const u16) };
        if dos_sig != 0x5A4D {
            return ImageIdentity {
                key: String::from("no-codeview"),
                image_lo: base as u64,
                image_hi: base as u64,
                base: base as usize,
                pe_stamp: 0,
            };
        }
        let lfanew = unsafe { core::ptr::read_unaligned(bptr.add(0x3c) as *const i32) };
        if lfanew < 0 || lfanew > 0x10000 {
            return ImageIdentity {
                key: String::from("no-codeview"),
                image_lo: base as u64,
                image_hi: base as u64,
                base: base as usize,
                pe_stamp: 0,
            };
        }
        let hdr_len = (lfanew as usize) + 264;
        let hdr_slice = unsafe { core::slice::from_raw_parts(bptr, hdr_len) };
        let Some(hdr) = cx_core::framework::image_id::parse_pe32_plus_header(hdr_slice) else {
            return ImageIdentity {
                key: String::from("no-codeview"),
                image_lo: base as u64,
                image_hi: base as u64,
                base: base as usize,
                pe_stamp: 0,
            };
        };
        let img_len = (hdr.size_of_image as usize).max(hdr_len);
        let full = unsafe { core::slice::from_raw_parts(bptr, img_len) };
        parse_pe_identity_from_bytes(full, base as usize)
    }

    pub fn find_export(name: &str) -> isize {
        let bytes = name.as_bytes();
        if bytes.is_empty() || bytes.contains(&0) {
            return 0;
        }
        let base = unsafe { GetModuleHandleA(core::ptr::null()) };
        if base == 0 {
            return 0;
        }
        let mut stack = [0u8; 512];
        let mut heap = Vec::new();
        let cstr_ptr = if bytes.len() < stack.len() {
            stack[..bytes.len()].copy_from_slice(bytes);
            stack[bytes.len()] = 0;
            stack.as_ptr()
        } else {
            heap.reserve_exact(bytes.len() + 1);
            heap.extend_from_slice(bytes);
            heap.push(0);
            heap.as_ptr()
        };
        unsafe { GetProcAddress(base, cstr_ptr) }
    }
}

#[cfg(not(miri))]
pub fn detect_image_identity() -> ImageIdentity {
    os_impl::detect_image_identity()
}

#[cfg(not(miri))]
pub fn find_export(name: &str) -> isize {
    os_impl::find_export(name)
}

#[cfg(not(miri))]
pub fn sleep_ms(ms: u32) {
    os_impl::sleep_ms(ms);
}

#[cfg(not(miri))]
pub fn current_thread_id() -> u64 {
    os_impl::current_thread_id()
}

#[cfg(not(miri))]
pub unsafe fn try_read_ptr(addr: isize) -> Option<isize> {
    unsafe { os_impl::try_read_ptr(addr) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn pure_linux_and_pe_parsers_work_under_miri() {
        let mut exe = vec![0u8; 0x300];
        exe[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        exe[4] = 2;
        exe[5] = 1;
        exe[0x20..0x28].copy_from_slice(&64u64.to_le_bytes());
        exe[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
        exe[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
        exe[64..68].copy_from_slice(&4u32.to_le_bytes());
        exe[72..80].copy_from_slice(&0x200u64.to_le_bytes());
        exe[96..104].copy_from_slice(&24u64.to_le_bytes());
        exe[0x200..0x204].copy_from_slice(&4u32.to_le_bytes());
        exe[0x204..0x208].copy_from_slice(&4u32.to_le_bytes());
        exe[0x208..0x20c].copy_from_slice(&3u32.to_le_bytes());
        exe[0x20c..0x210].copy_from_slice(b"GNU\0");
        exe[0x210..0x214].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);

        let maps = b"00400000-00500000 r-xp 00000000 08:01 1 /opt/nwmain\n\
                     00500000-00510000 rw-p 00000000 00:00 0\n";
        let id = parse_linux_identity_from_parts(&exe, maps, b"/opt/nwmain");
        assert_eq!(id.key, "deadbeef");
        assert_eq!(id.image_lo, 0x0040_0000);
        assert_eq!(id.image_hi, 0x0051_0000);

        let mut pe = vec![0u8; 0x800];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x88..0x8c].copy_from_slice(&0x68E4_08BCu32.to_le_bytes());
        let opt = 0x80 + 24;
        pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        pe[opt + 56..opt + 60].copy_from_slice(&0x800u32.to_le_bytes());
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        pe[opt + 160..opt + 164].copy_from_slice(&0x300u32.to_le_bytes());
        pe[opt + 164..opt + 168].copy_from_slice(&28u32.to_le_bytes());
        pe[0x30c..0x310].copy_from_slice(&2u32.to_le_bytes());
        pe[0x314..0x318].copy_from_slice(&0x400u32.to_le_bytes());
        pe[0x400..0x404].copy_from_slice(b"RSDS");
        pe[0x404..0x408].copy_from_slice(&0x2943_1F05u32.to_le_bytes());
        pe[0x408..0x40a].copy_from_slice(&0xE0F2u16.to_le_bytes());
        pe[0x40a..0x40c].copy_from_slice(&0x461Au16.to_le_bytes());
        pe[0x40c..0x414].copy_from_slice(&[0x8B, 0xEC, 0xCF, 0xC9, 0xE8, 0x0D, 0x8F, 0x27]);
        pe[0x414..0x418].copy_from_slice(&1u32.to_le_bytes());
        let pe_id = parse_pe_identity_from_bytes(&pe, 0x10000);
        assert_eq!(pe_id.key, "29431F05E0F2461A8BECCFC9E80D8F271");
        assert_eq!(pe_id.pe_stamp, 0x68E4_08BC);
        assert_eq!(pe_id.image_hi, 0x10800);
    }

    #[cfg(all(target_os = "linux", not(miri)))]
    #[test]
    fn live_linux_identity_reads_maps_and_build_id() {
        let id = detect_image_identity();
        assert!(!id.key.is_empty());
        assert!(id.image_hi > id.image_lo);
    }
}
