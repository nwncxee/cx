//! Minimal `no_std` synchronization primitives for host singletons and service state.

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Test-and-test-and-set spin mutex usable in `#![no_std]` statics.
/// Callers must keep critical sections short and never invoke hooks or callbacks while locked.
pub struct SpinMutex<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for SpinMutex<T> {}
unsafe impl<T: Send> Send for SpinMutex<T> {}

pub struct SpinGuard<'a, T> {
    mutex: &'a SpinMutex<T>,
}

impl<T> SpinMutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> SpinGuard<'_, T> {
        loop {
            if self
                .locked
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                return SpinGuard { mutex: self };
            }
            while self.locked.load(Ordering::Relaxed) {
                #[cfg(all(miri, any(test, debug_assertions)))]
                std::thread::yield_now();
                #[cfg(not(all(miri, any(test, debug_assertions))))]
                core::hint::spin_loop();
            }
        }
    }

    pub fn try_lock(&self) -> Option<SpinGuard<'_, T>> {
        if self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            Some(SpinGuard { mutex: self })
        } else {
            None
        }
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.data.get_mut()
    }

    pub fn into_inner(self) -> T {
        self.data.into_inner()
    }
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: SpinGuard is only constructed after acquiring `locked == true` until Drop.
        unsafe { &*self.mutex.data.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: SpinGuard grants exclusive mutable access until Drop releases `locked`.
        unsafe { &mut *self.mutex.data.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.mutex.locked.store(false, Ordering::Release);
    }
}

const LAZY_UNINIT: u8 = 0;
const LAZY_INITING: u8 = 1;
const LAZY_READY: u8 = 2;

/// One-time lazy static initializer usable in `#![no_std]` statics.
pub struct LazyGlobal<T> {
    state: AtomicU8,
    value: UnsafeCell<MaybeUninit<T>>,
}

unsafe impl<T: Send + Sync> Sync for LazyGlobal<T> {}
unsafe impl<T: Send> Send for LazyGlobal<T> {}

struct ResetOnUnwind<'a>(&'a AtomicU8);

impl Drop for ResetOnUnwind<'_> {
    fn drop(&mut self) {
        self.0.store(LAZY_UNINIT, Ordering::Release);
    }
}

impl<T> Default for LazyGlobal<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> LazyGlobal<T> {
    pub const fn new() -> Self {
        Self {
            state: AtomicU8::new(LAZY_UNINIT),
            value: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }

    pub fn get(&self) -> Option<&T> {
        if self.state.load(Ordering::Acquire) == LAZY_READY {
            // SAFETY: LAZY_READY is only stored after `value` is initialized and never mutated again.
            Some(unsafe { (*self.value.get()).assume_init_ref() })
        } else {
            None
        }
    }

    pub fn get_or_init<F: FnOnce() -> T>(&self, init: F) -> &T {
        if let Some(v) = self.get() {
            return v;
        }
        loop {
            match self.state.compare_exchange(
                LAZY_UNINIT,
                LAZY_INITING,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    let guard = ResetOnUnwind(&self.state);
                    let val = init();
                    // SAFETY: Only this winner holds LAZY_INITING.
                    unsafe { (*self.value.get()).write(val) };
                    core::mem::forget(guard);
                    self.state.store(LAZY_READY, Ordering::Release);
                    // SAFETY: Initialized right above before publishing LAZY_READY.
                    return unsafe { (*self.value.get()).assume_init_ref() };
                }
                Err(LAZY_READY) => {
                    // SAFETY: Another caller finished initializing `value`.
                    return unsafe { (*self.value.get()).assume_init_ref() };
                }
                Err(_) => {
                    while self.state.load(Ordering::Acquire) == LAZY_INITING {
                        #[cfg(all(miri, any(test, debug_assertions)))]
                        std::thread::yield_now();
                        #[cfg(not(all(miri, any(test, debug_assertions))))]
                        core::hint::spin_loop();
                    }
                    if let Some(v) = self.get() {
                        return v;
                    }
                }
            }
        }
    }
}

impl<T> Drop for LazyGlobal<T> {
    fn drop(&mut self) {
        if *self.state.get_mut() == LAZY_READY {
            // SAFETY: Exclusive &mut self guarantees no concurrent readers; state==LAZY_READY means initialized.
            unsafe { self.value.get_mut().assume_init_drop() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use core::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn spin_mutex_locks_unlocks_and_reads_writes() {
        let m = SpinMutex::new(10u32);
        {
            let mut g = m.lock();
            assert_eq!(*g, 10);
            *g = 42;
            assert!(m.try_lock().is_none());
        }
        let g2 = m.try_lock().expect("unlocked after guard drop");
        assert_eq!(*g2, 42);
        drop(g2);
        assert_eq!(m.into_inner(), 42);
    }

    #[test]
    fn lazy_global_initializes_once_and_drops() {
        let lazy = LazyGlobal::new();
        assert!(lazy.get().is_none());
        let calls = AtomicUsize::new(0);
        let first = lazy.get_or_init(|| {
            calls.fetch_add(1, Ordering::Relaxed);
            String::from("initialized")
        });
        let second = lazy.get_or_init(|| {
            calls.fetch_add(1, Ordering::Relaxed);
            String::from("never")
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(first, "initialized");
        assert_eq!(second, "initialized");
        assert_eq!(lazy.get().map(String::as_str), Some("initialized"));
    }
}
