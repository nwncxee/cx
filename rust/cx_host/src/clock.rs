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
}

#[cfg(all(not(miri), target_os = "windows"))]
mod imp {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }

    pub fn monotonic_ms() -> u64 {
        unsafe { GetTickCount64() }
    }

    pub fn monotonic_secs_f64() -> f64 {
        monotonic_ms() as f64 * 1e-3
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_clock_is_non_decreasing() {
        #[cfg(miri)]
        {
            set_miri_ms(5_000);
            assert_eq!(monotonic_ms(), 5_000);
            assert!((monotonic_secs_f64() - 5.0).abs() < 1e-6);
            assert_eq!(advance_miri_ms(250), 5_250);
            assert_eq!(monotonic_ms(), 5_250);
        }
        #[cfg(not(miri))]
        {
            let a = monotonic_ms();
            let s = monotonic_secs_f64();
            let b = monotonic_ms();
            assert!(b >= a);
            assert!(s >= 0.0);
        }
    }
}
