//! Per-process secrets for hash tables keyed by server-supplied data.

/// 16 bytes from the OS random source: `/dev/urandom` on Linux, `RtlGenRandom` on Windows.
#[cfg(all(target_os = "linux", not(miri)))]
pub fn os_random_16() -> Option<[u8; 16]> {
    // `fs_os` reads regular files only, so the device is read here.
    const O_RDONLY_CLOEXEC: i32 = 0o2_000_000;
    #[link(name = "c")]
    unsafe extern "C" {
        fn open(path: *const u8, oflag: i32, ...) -> i32;
        fn read(fd: i32, buf: *mut u8, count: usize) -> isize;
        fn close(fd: i32) -> i32;
    }
    let fd = unsafe { open(c"/dev/urandom".as_ptr().cast(), O_RDONLY_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let mut out = [0u8; 16];
    let mut filled = 0usize;
    // A short or failed read (a signal included) leaves the caller on its fallback.
    while filled < out.len() {
        let got = unsafe { read(fd, out.as_mut_ptr().add(filled), out.len() - filled) };
        if got <= 0 {
            break;
        }
        filled += got as usize;
    }
    unsafe { close(fd) };
    (filled == out.len()).then_some(out)
}

#[cfg(all(target_os = "windows", not(miri)))]
pub fn os_random_16() -> Option<[u8; 16]> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        /// `RtlGenRandom`.
        fn SystemFunction036(random_buffer: *mut u8, random_buffer_length: u32) -> u8;
    }
    let mut out = [0u8; 16];
    (unsafe { SystemFunction036(out.as_mut_ptr(), 16) } != 0).then_some(out)
}

#[cfg(not(all(any(target_os = "linux", target_os = "windows"), not(miri))))]
pub fn os_random_16() -> Option<[u8; 16]> {
    None
}

#[inline]
fn splitmix64(x: u64) -> u64 {
    let a = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let b = (a ^ (a >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    b ^ (b >> 31)
}

/// A fresh 128-bit seed a game server cannot know. Callers keep it for the life of the process.
pub fn fresh_seed() -> (u64, u64) {
    if let Some(bytes) = os_random_16() {
        let (lo, hi) = bytes.split_at(8);
        if let (Ok(lo), Ok(hi)) = (<[u8; 8]>::try_from(lo), <[u8; 8]>::try_from(hi)) {
            return (u64::from_le_bytes(lo), u64::from_le_bytes(hi));
        }
    }
    // No OS source: mix what a server cannot observe (randomized addresses, clock, thread).
    // Weaker than the OS source; callers bound their probing either way.
    let on_stack = 0u8;
    let stack = (&raw const on_stack).addr() as u64;
    let image = (fresh_seed as fn() -> (u64, u64)) as usize as u64;
    let ticks = crate::platform::clock::monotonic_ticks() as u64;
    let tid = crate::platform::clock::current_tid();
    (
        splitmix64(stack ^ ticks.rotate_left(32)),
        splitmix64(image ^ tid.rotate_left(17) ^ ticks),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_differ_between_draws() {
        #[cfg(not(miri))]
        {
            let a = os_random_16().expect("OS random source");
            let b = os_random_16().expect("OS random source");
            assert_ne!(a, b);
        }
        assert_ne!(fresh_seed(), fresh_seed());
    }
}
