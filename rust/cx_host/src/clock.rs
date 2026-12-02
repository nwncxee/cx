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
    use core::sync::atomic::{AtomicI64, Ordering};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
        fn QueryPerformanceCounter(lp_performance_count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(lp_frequency: *mut i64) -> i32;
        fn GetCurrentThreadId() -> u32;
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

    #[test]
    fn current_tid_is_non_zero_and_distinct_across_threads() {
        let main_tid = current_tid();
        assert_ne!(main_tid, 0);
        let worker_tid = std::thread::spawn(current_tid).join().unwrap();
        assert_ne!(worker_tid, 0);
        assert_ne!(main_tid, worker_tid);
    }
}
