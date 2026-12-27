//! `no_std` monotonic wall-clock helper for deadlines and telemetry.

/// Return a monotonic timestamp in milliseconds (relative to an unspecified epoch).
#[inline]
pub fn monotonic_ms() -> u64 {
    imp::monotonic_ms()
}

/// Return a monotonic timestamp in seconds as `f64`.
#[inline]
pub fn monotonic_secs_f64() -> f64 {
    imp::monotonic_secs_f64()
}

/// Return a high-resolution monotonic timestamp in ticks compatible with .NET `Stopwatch.GetTimestamp()`.
#[inline]
pub fn monotonic_ticks() -> i64 {
    imp::monotonic_ticks()
}

/// Return the tick frequency of [`monotonic_ticks`] in ticks per second (compatible with .NET `Stopwatch.Frequency`).
#[inline]
pub fn tick_frequency() -> i64 {
    imp::tick_frequency()
}

/// Return a stable non-zero identifier for the calling OS thread.
#[inline]
pub fn current_tid() -> u64 {
    imp::current_tid()
}

/// Waits for a moment closer than the scheduler's own sleep gets to it: sleeps most of the way and spins the rest.
/// One thread's.
pub struct Sleeper(imp::RawTimer);

impl Sleeper {
    pub fn new() -> Self {
        Self(imp::make_timer())
    }

    /// Returns once [`monotonic_ticks`] reaches `at`; at once when it has, or where there is no clock (it reads 0).
    pub fn until(&self, at: i64) {
        let per_us = (tick_frequency() / 1_000_000).max(1);
        loop {
            let now = monotonic_ticks();
            let left = at.saturating_sub(now);
            if left <= 0 || now == 0 {
                return;
            }
            let us = left / per_us;
            if us > imp::SPIN_US {
                imp::sleep_us(&self.0, us - imp::SPIN_US);
            } else {
                core::hint::spin_loop();
            }
        }
    }
}

impl Default for Sleeper {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        imp::drop_timer(&self.0);
    }
}

#[cfg(miri)]
pub use imp::{advance_miri_ms, set_miri_ms};

#[cfg(miri)]
mod imp {
    use core::sync::atomic::{AtomicU64, Ordering};

    static MIRI_NOW_MS: AtomicU64 = AtomicU64::new(1_000);

    pub fn set_miri_ms(ms: u64) {
        MIRI_NOW_MS.store(ms, Ordering::Release);
    }

    pub fn advance_miri_ms(delta: u64) -> u64 {
        MIRI_NOW_MS.fetch_add(delta, Ordering::AcqRel).wrapping_add(delta)
    }

    pub fn monotonic_ms() -> u64 {
        MIRI_NOW_MS.load(Ordering::Acquire)
    }

    pub fn monotonic_secs_f64() -> f64 {
        monotonic_ms() as f64 * 1e-3
    }

    pub fn monotonic_ticks() -> i64 {
        MIRI_NOW_MS.load(Ordering::Acquire).min((i64::MAX / 1_000_000) as u64) as i64 * 1_000_000
    }

    pub const fn tick_frequency() -> i64 {
        1_000_000_000
    }

    pub type RawTimer = ();
    pub const SPIN_US: i64 = 0;
    pub fn make_timer() {}
    pub fn drop_timer(_: &RawTimer) {}
    pub fn sleep_us(_: &RawTimer, us: i64) {
        advance_miri_ms(us.max(0) as u64 / 1000 + 1);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn current_tid() -> u64 {
        static NEXT_TID: AtomicU64 = AtomicU64::new(1);
        std::thread_local! {
            static THIS_TID: u64 = NEXT_TID.fetch_add(1, Ordering::Relaxed);
        }
        THIS_TID.with(|t| *t)
    }

    #[cfg(not(any(test, debug_assertions)))]
    pub const fn current_tid() -> u64 {
        1
    }
}

#[cfg(all(not(miri), target_os = "linux"))]
mod imp {
    const CLOCK_MONOTONIC: i32 = 1;

    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }

    unsafe extern "C" {
        fn clock_gettime(clk_id: i32, tp: *mut Timespec) -> i32;
        fn pthread_self() -> usize;
        fn nanosleep(req: *const Timespec, rem: *mut Timespec) -> i32;
    }

    pub type RawTimer = ();
    /// The kernel's default timer slack is 50 us.
    pub const SPIN_US: i64 = 80;
    pub fn make_timer() {}
    pub fn drop_timer(_: &RawTimer) {}
    /// May return early, on a signal.
    pub fn sleep_us(_: &RawTimer, us: i64) {
        let req = Timespec { tv_sec: us / 1_000_000, tv_nsec: us % 1_000_000 * 1000 };
        // SAFETY: `req` lives across the call; the remainder is not asked for.
        unsafe { nanosleep(&req, core::ptr::null_mut()) };
    }

    #[inline]
    fn sample() -> Timespec {
        let mut ts = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        if unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) } == 0 {
            ts
        } else {
            Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            }
        }
    }

    pub fn monotonic_ms() -> u64 {
        let ts = sample();
        let sec = if ts.tv_sec < 0 { 0 } else { ts.tv_sec as u64 };
        let nsec = if ts.tv_nsec < 0 { 0 } else { ts.tv_nsec as u64 };
        sec.saturating_mul(1000).saturating_add(nsec / 1_000_000)
    }

    pub fn monotonic_secs_f64() -> f64 {
        let ts = sample();
        if ts.tv_sec < 0 {
            0.0
        } else {
            (ts.tv_sec as f64) + (ts.tv_nsec.max(0) as f64) * 1e-9
        }
    }

    #[inline]
    pub fn monotonic_ticks() -> i64 {
        let ts = sample();
        if ts.tv_sec < 0 {
            0
        } else {
            ts.tv_sec.saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec.max(0))
        }
    }

    #[inline]
    pub const fn tick_frequency() -> i64 {
        1_000_000_000
    }

    #[inline]
    pub fn current_tid() -> u64 {
        let tid = unsafe { pthread_self() as u64 };
        if tid == 0 { 1 } else { tid }
    }
}

#[cfg(all(not(miri), target_os = "windows"))]
mod imp {
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicI64, Ordering};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
        fn QueryPerformanceCounter(lp_performance_count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(lp_frequency: *mut i64) -> i32;
        fn GetCurrentThreadId() -> u32;
        fn CreateWaitableTimerExW(attr: *mut c_void, name: *const u16, flags: u32, access: u32) -> *mut c_void;
        fn SetWaitableTimer(
            timer: *mut c_void,
            due: *const i64,
            period: i32,
            done: *mut c_void,
            arg: *mut c_void,
            resume: i32,
        ) -> i32;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn Sleep(ms: u32);
    }

    /// A high-resolution waitable timer, or null where Windows has none (before 10 1803).
    pub type RawTimer = *mut c_void;
    /// A high-resolution timer fires within about half a millisecond.
    pub const SPIN_US: i64 = 600;
    const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 2;
    const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
    const INFINITE: u32 = u32::MAX;

    pub fn make_timer() -> RawTimer {
        // SAFETY: no attributes and no name; a refusal answers null.
        unsafe {
            CreateWaitableTimerExW(core::ptr::null_mut(), core::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
        }
    }
    pub fn drop_timer(t: &RawTimer) {
        if !t.is_null() {
            // SAFETY: the handle make_timer made, given up by its owner's drop.
            unsafe { CloseHandle(*t) };
        }
    }
    pub fn sleep_us(t: &RawTimer, us: i64) {
        // relative, in 100 ns
        let due = -us.saturating_mul(10);
        // SAFETY: a live timer handle or null, which the first test keeps from the calls; `due` lives across them.
        unsafe {
            if !t.is_null() && SetWaitableTimer(*t, &due, 0, core::ptr::null_mut(), core::ptr::null_mut(), 0) != 0 {
                WaitForSingleObject(*t, INFINITE);
            } else {
                // the scheduler's own tick can overshoot by one: a millisecond short, and the caller asks again
                Sleep((us / 1000 - 1).clamp(0, 1000) as u32);
            }
        }
    }

    static QPF: AtomicI64 = AtomicI64::new(0);

    pub fn monotonic_ms() -> u64 {
        unsafe { GetTickCount64() }
    }

    pub fn monotonic_secs_f64() -> f64 {
        monotonic_ms() as f64 * 1e-3
    }

    #[inline]
    pub fn monotonic_ticks() -> i64 {
        let mut count = 0i64;
        unsafe { QueryPerformanceCounter(&mut count) };
        count
    }

    #[inline]
    pub fn tick_frequency() -> i64 {
        let cached = QPF.load(Ordering::Acquire);
        if cached > 0 {
            return cached;
        }
        let mut freq = 0i64;
        if unsafe { QueryPerformanceFrequency(&mut freq) } != 0 && freq > 0 {
            QPF.store(freq, Ordering::Release);
            freq
        } else {
            10_000_000
        }
    }

    #[inline]
    pub fn current_tid() -> u64 {
        let tid = unsafe { GetCurrentThreadId() as u64 };
        if tid == 0 { 1 } else { tid }
    }
}

#[cfg(all(not(miri), not(any(target_os = "linux", target_os = "windows"))))]
mod imp {
    pub fn monotonic_ms() -> u64 {
        0
    }

    pub fn monotonic_secs_f64() -> f64 {
        0.0
    }

    pub const fn monotonic_ticks() -> i64 {
        0
    }

    pub const fn tick_frequency() -> i64 {
        1_000_000_000
    }

    pub type RawTimer = ();
    pub const SPIN_US: i64 = 0;
    pub fn make_timer() {}
    pub fn drop_timer(_: &RawTimer) {}
    pub fn sleep_us(_: &RawTimer, _: i64) {}

    pub const fn current_tid() -> u64 {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_clock_is_non_decreasing() {
        assert!(tick_frequency() > 0);
        #[cfg(miri)]
        {
            set_miri_ms(5_000);
            assert_eq!(monotonic_ms(), 5_000);
            assert!((monotonic_secs_f64() - 5.0).abs() < 1e-6);
            assert_eq!(monotonic_ticks(), 5_000_000_000);
            assert_eq!(advance_miri_ms(250), 5_250);
            assert_eq!(monotonic_ms(), 5_250);
            assert_eq!(monotonic_ticks(), 5_250_000_000);
        }
        #[cfg(not(miri))]
        {
            let a = monotonic_ms();
            let ta = monotonic_ticks();
            let s = monotonic_secs_f64();
            let b = monotonic_ms();
            let tb = monotonic_ticks();
            assert!(b >= a);
            assert!(tb >= ta);
            assert!(s >= 0.0);
        }
    }

    /// Oracle: the clock itself, read before and after.
    #[test]
    fn a_sleeper_returns_at_its_moment_and_at_once_past_it() {
        let s = Sleeper::new();
        let at = monotonic_ticks() + tick_frequency() / 200;
        s.until(at);
        let woke = monotonic_ticks();
        assert!(woke >= at);
        s.until(at);
        #[cfg(not(miri))]
        assert!(monotonic_ticks() - woke < tick_frequency() / 200);
    }

    #[test]
    fn current_tid_is_non_zero_and_distinct_across_threads() {
        let main_tid = current_tid();
        assert_ne!(main_tid, 0);
        let worker_tid = std::thread::spawn(current_tid).join().unwrap();
        assert_ne!(worker_tid, 0);
        assert_ne!(main_tid, worker_tid);
    }
}
