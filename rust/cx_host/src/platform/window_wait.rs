//! Waiting on the thread that owns the game's window. On Windows a present, an acquire or a swapchain call made on another
//! thread may send that window a message and block until its own thread takes it (the Vulkan specification's note on
//! `VkWin32SurfaceCreateInfoKHR`). If the window's thread waits meanwhile for what the other thread holds, neither goes
//! on. So each of its waits goes on answering sent messages; posted ones (input, paint) stay for the engine's own loop.
//! Elsewhere no window works so, and these are plain waits.

use core::sync::atomic::{fence, AtomicBool, Ordering};

use crate::platform::thread::{OsMutex, OsMutexGuard, Wake};

/// How long one wait lasts before the lock is tried again whatever was heard.
const LOOK_MS: u32 = 10;

/// A value that only the holder of its lock reaches, shared between the window's thread and threads that may block on the
/// window while they hold it. Not re-entrant.
pub struct WindowMutex<T> {
    value: OsMutex<T>,
    /// The window's thread waits for the lock.
    wanted: AtomicBool,
    freed: Wake,
}

/// The value, until it is dropped.
pub struct WindowMutexGuard<'a, T> {
    // dropped in this order: the lock is free before the waiting thread hears of it
    value: OsMutexGuard<'a, T>,
    _tell: Tell<'a>,
}

struct Tell<'a> {
    wanted: &'a AtomicBool,
    freed: &'a Wake,
}

impl Drop for Tell<'_> {
    fn drop(&mut self) {
        // either this load sees the wait, or the waiting thread's second try sees the lock free
        fence(Ordering::SeqCst);
        if self.wanted.load(Ordering::Relaxed) {
            self.freed.post();
        }
    }
}

impl<T> WindowMutex<T> {
    pub const fn new(value: T) -> Self {
        Self { value: OsMutex::new(value), wanted: AtomicBool::new(false), freed: Wake::new() }
    }

    /// Once, before the first lock, where it stays, as [`Wake::init`].
    pub fn init(&self) {
        self.freed.init();
    }

    fn guard<'a>(&'a self, value: OsMutexGuard<'a, T>) -> WindowMutexGuard<'a, T> {
        WindowMutexGuard { value, _tell: Tell { wanted: &self.wanted, freed: &self.freed } }
    }

    /// For the window's thread, and only for it: answers the messages sent to its windows while it waits.
    pub fn lock(&self) -> WindowMutexGuard<'_, T> {
        loop {
            if let Some(g) = self.try_lock() {
                return g;
            }
            self.wanted.store(true, Ordering::Relaxed);
            fence(Ordering::SeqCst);
            let got = self.try_lock();
            if got.is_none() {
                self.freed.wait_answering(LOOK_MS);
            }
            self.wanted.store(false, Ordering::Relaxed);
            if let Some(g) = got {
                return g;
            }
        }
    }

    /// For any other thread, which has no window to answer for.
    pub fn lock_off_window(&self) -> WindowMutexGuard<'_, T> {
        self.guard(self.value.lock())
    }

    /// `None` when another thread holds it, as [`OsMutex::try_lock`]. Any thread.
    pub fn try_lock(&self) -> Option<WindowMutexGuard<'_, T>> {
        self.value.try_lock().map(|v| self.guard(v))
    }
}

impl<T> core::ops::Deref for WindowMutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> core::ops::DerefMut for WindowMutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: the sum of what every thread added, which a lost update would lower.
    #[test]
    fn a_value_is_one_threads_at_a_time_whichever_way_it_waits() {
        static V: WindowMutex<u32> = WindowMutex::new(0);
        V.init();
        let n = if cfg!(miri) { 20 } else { 2000 };
        let others: Vec<_> = (0..3).map(|_| std::thread::spawn(move || (0..n).for_each(|_| *V.lock_off_window() += 1))).collect();
        (0..n).for_each(|_| *V.lock() += 1);
        others.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(*V.lock(), 4 * n);
    }

    /// The freeze: another thread holds the lock and sends this thread's window a message, which only this thread can
    /// answer. Oracle: the message's answer, and that both threads come back.
    #[cfg(all(windows, not(miri)))]
    #[test]
    fn a_thread_that_waits_answers_what_the_holder_sends_its_window() {
        use core::ffi::c_void;
        use std::sync::mpsc::channel;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn CreateWindowExW(
                ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                parent: isize, menu: isize, module: isize, param: *const c_void,
            ) -> isize;
            fn SendMessageTimeoutW(wnd: isize, msg: u32, w: usize, l: isize, flags: u32, ms: u32, out: *mut usize) -> isize;
        }
        const HWND_MESSAGE: isize = -3;
        const WM_GETTEXTLENGTH: u32 = 0x000E;
        static L: WindowMutex<()> = WindowMutex::new(());
        static OUT: Wake = Wake::new();
        L.init();
        OUT.init();
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let name: Vec<u16> = "four\0".encode_utf16().collect();
        // SAFETY: a system class, NUL-terminated names, and a window that only takes messages.
        let wnd = unsafe { CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, core::ptr::null()) };
        assert_ne!(wnd, 0);
        // SAFETY: a live window of the test's thread; the answer lives across the call.
        let ask = move || unsafe {
            let mut out = 0usize;
            (SendMessageTimeoutW(wnd, WM_GETTEXTLENGTH, 0, 0, 0, 5000, &mut out) != 0).then_some(out)
        };
        let (held, is_held) = channel();
        let holder = std::thread::spawn(move || {
            let _one = L.lock_off_window();
            held.send(()).unwrap();
            ask()
        });
        is_held.recv().unwrap();
        drop(L.lock());
        assert_eq!(holder.join().unwrap(), Some(4), "the lock's holder got its answer");
        // the same with a wake-up, which the pacer's waits use
        let poster = std::thread::spawn(move || {
            let got = ask();
            OUT.post();
            got
        });
        while !poster.is_finished() {
            OUT.wait_answering(10);
        }
        assert_eq!(poster.join().unwrap(), Some(4), "the poster got its answer");
    }
}
