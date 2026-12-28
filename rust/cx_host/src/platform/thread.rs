//! OS threads for the sound core: a real mutex with a try (a real-time thread must never spin on a holder the
//! scheduler has put to sleep), a one-shot wake-up, named threads, detached or joined, the CPUs and the priority a worker
//! runs on, the priority tiers the render thread walks, and exports resolved from a library the loader already opened.
//! Linux: pthreads and POSIX semaphores. Windows: SRW locks and kernel32.
//!
//! Under Miri and on other targets the lock spins, the wake-up is a flag and no thread starts.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::UnsafeCell;

/// A mutex over nothing: the sound core guards tables it reaches through its own cells.
pub struct OsLock {
    raw: UnsafeCell<imp::RawLock>,
}

// SAFETY: the OS primitive is made to be shared between threads.
unsafe impl Sync for OsLock {}
// SAFETY: as above; an unlocked primitive may move.
unsafe impl Send for OsLock {}

/// Unlocks on drop.
pub struct OsLockGuard<'a> {
    lock: &'a OsLock,
}

impl OsLock {
    pub const fn new() -> Self {
        Self { raw: UnsafeCell::new(imp::RAW_LOCK_INIT) }
    }

    pub fn lock(&self) -> OsLockGuard<'_> {
        // SAFETY: raw points at a statically initialised primitive that is never moved while shared.
        unsafe { imp::lock(self.raw.get()) };
        OsLockGuard { lock: self }
    }

    /// `None` when another thread holds it. Only defined against another thread's hold.
    pub fn try_lock(&self) -> Option<OsLockGuard<'_>> {
        // SAFETY: as in lock.
        if unsafe { imp::try_lock(self.raw.get()) } { Some(OsLockGuard { lock: self }) } else { None }
    }
}

impl Default for OsLock {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for OsLockGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard is the proof the calling thread holds the lock.
        unsafe { imp::unlock(self.lock.raw.get()) };
    }
}

/// A value that only the holder of its lock reaches. Not re-entrant, as [`OsLock`] is not.
pub struct OsMutex<T> {
    lock: OsLock,
    value: UnsafeCell<T>,
}

// SAFETY: the lock lets one thread at a time at the value, which may move between threads.
unsafe impl<T: Send> Sync for OsMutex<T> {}

/// The value, until it is dropped.
pub struct OsMutexGuard<'a, T> {
    value: *mut T,
    _held: OsLockGuard<'a>,
}

impl<T> OsMutex<T> {
    pub const fn new(value: T) -> Self {
        Self { lock: OsLock::new(), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> OsMutexGuard<'_, T> {
        OsMutexGuard { _held: self.lock.lock(), value: self.value.get() }
    }

    /// `None` when another thread holds it, as [`OsLock::try_lock`].
    pub fn try_lock(&self) -> Option<OsMutexGuard<'_, T>> {
        Some(OsMutexGuard { _held: self.lock.try_lock()?, value: self.value.get() })
    }
}

impl<T> core::ops::Deref for OsMutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard holds the value's lock.
        unsafe { &*self.value }
    }
}

impl<T> core::ops::DerefMut for OsMutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as in deref, and this borrow is the guard's only one.
        unsafe { &mut *self.value }
    }
}

/// A wake-up for one waiting thread: at most one pending, so a burst of posts cannot make the waiter spin.
pub struct Wake {
    raw: UnsafeCell<imp::RawWake>,
}

// SAFETY: the OS primitive is made to be shared between threads.
unsafe impl Sync for Wake {}
// SAFETY: as above.
unsafe impl Send for Wake {}

impl Wake {
    pub const fn new() -> Self {
        Self { raw: UnsafeCell::new(imp::RAW_WAKE_INIT) }
    }

    /// Once, before the first post or wait, with no other thread using it yet, and where it stays: a semaphore that is made
    /// may not move, so keep it in a static or a box.
    pub fn init(&self) {
        // SAFETY: the caller's contract: nothing else touches the primitive during init.
        unsafe { imp::wake_init(self.raw.get()) };
    }

    pub fn post(&self) {
        // SAFETY: initialised by init; the primitive is thread-safe.
        unsafe { imp::wake_post(self.raw.get()) };
    }

    /// Returns at a post or after `ms`, whichever is first.
    pub fn wait(&self, ms: u32) {
        // SAFETY: as in post.
        unsafe { imp::wake_wait(self.raw.get(), ms) };
    }

    /// As [`Self::wait`], on the thread that owns the game's window: messages other threads send it are answered meanwhile,
    /// and answering some may end the wait early ([`crate::platform::window_wait`]).
    pub fn wait_answering(&self, ms: u32) {
        // SAFETY: as in post.
        unsafe { imp::wake_wait_answering(self.raw.get(), ms) };
    }
}

impl Default for Wake {
    fn default() -> Self {
        Self::new()
    }
}

/// Starts `main` on a detached thread named `name` (NUL-terminated, at most 15 characters before the NUL).
/// False when the OS refuses.
pub fn spawn_detached(name: &'static [u8], main: fn()) -> bool {
    debug_assert!(name.last() == Some(&0) && name.len() <= 16);
    imp::spawn(name, main)
}

/// What a thread of its own runs, sharing it with whoever started the thread ([`Joinable::spawn_worker`]).
pub trait Worker: Send + Sync + 'static {
    /// The thread's body; the thread ends when it returns.
    fn run(&self);
}

/// A thread its owner waits for. Dropping it without [`Self::join`] leaves the thread running, detached.
pub struct Joinable(imp::RawThread);

// SAFETY: a thread's handle may be waited on from any other thread.
unsafe impl Send for Joinable {}

impl Joinable {
    /// Starts `main` on a thread named `name`, as [`spawn_detached`] takes one. `None` when the OS refuses.
    pub fn spawn(name: &'static [u8], main: fn()) -> Option<Self> {
        debug_assert!(name.last() == Some(&0) && name.len() <= 16);
        imp::spawn_joinable(name, main).map(Self)
    }

    /// Starts `worker`'s [`Worker::run`] on a thread named `name`, as [`spawn_detached`] takes one. `None` when the OS
    /// refuses.
    pub fn spawn_worker<W: Worker>(name: &'static [u8], worker: Arc<W>) -> Option<Self> {
        debug_assert!(name.last() == Some(&0) && name.len() <= 16);
        imp::spawn_worker(name, worker).map(Self)
    }

    /// Returns once the thread has ended. Never from that thread itself.
    pub fn join(self) {
        let raw = self.0;
        core::mem::forget(self);
        // SAFETY: the handle spawn made, given up here.
        unsafe { imp::join(raw) };
    }
}

impl Drop for Joinable {
    fn drop(&mut self) {
        // SAFETY: the handle spawn made, neither joined nor detached yet.
        unsafe { imp::detach(self.0) };
    }
}

/// Runs `own` on the calling thread with up to `n` threads named `name` running `side` beside it, and returns once all have
/// ended. Where the OS gives fewer threads, or none, `own` still runs.
pub fn beside(name: &'static [u8], n: usize, side: &(dyn Fn() + Sync), own: impl FnOnce()) {
    struct All(Vec<imp::RawThread>);
    impl Drop for All {
        fn drop(&mut self) {
            for t in self.0.drain(..) {
                // SAFETY: the handle spawn_side made, given up here.
                unsafe { imp::join(t) };
            }
        }
    }
    debug_assert!(name.last() == Some(&0) && name.len() <= 16);
    let mut all = All(Vec::with_capacity(n));
    for _ in 0..n {
        // SAFETY: `side` outlives `all`, whose drop joins every thread, on an unwind too; it may be shared (`Sync`).
        let Some(t) = (unsafe { imp::spawn_side(name, &side) }) else { break };
        all.0.push(t);
    }
    own();
}

/// The CPUs a thread may run on.
#[derive(Clone, Copy)]
pub struct Cpus(#[allow(dead_code)] imp::RawCpus);

impl Cpus {
    /// The calling thread's. `None` when the OS would not say, and where the client pins no thread.
    pub fn here() -> Option<Self> {
        imp::cpus().map(Self)
    }

    /// Lets the calling thread run on them: a thread a pinned one started has inherited its one CPU. False when refused.
    pub fn take(&self) -> bool {
        imp::set_cpus(&self.0)
    }
}

/// Names the calling thread, which on Linux its start has done already. `name` as [`spawn_detached`] takes it.
pub fn name_this(name: &'static [u8]) {
    imp::name_this(name);
}

/// Puts the calling thread behind the game's own, where a process may say so of one thread.
pub fn prio_lower() {
    imp::prio_lower();
}

/// The address of export `name` in a library the OS loader opened (`dlopen` / `LoadLibrary` handle), or null.
///
/// # Safety
/// `lib` is a live loader handle.
pub unsafe fn lib_sym(lib: *mut core::ffi::c_void, name: &core::ffi::CStr) -> *mut core::ffi::c_void {
    if lib.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the caller's contract; name is NUL-terminated.
    unsafe { imp::lib_sym(lib, name) }
}

/// One way of raising the calling thread's priority; true when the OS granted it.
#[derive(Copy, Clone)]
pub struct PrioTier {
    pub name: &'static str,
    pub raise: fn() -> bool,
}

/// The index of the first tier that takes, best first; `None` when every tier refused.
pub fn prio_walk(tiers: &[PrioTier]) -> Option<usize> {
    tiers.iter().position(|t| (t.raise)())
}

/// The tiers an audio render thread tries, best first. Linux: SCHED_FIFO, a negative nice, then RTKit's
/// MakeThreadHighPriority (desktops give a plain user no RLIMIT_RTPRIO or RLIMIT_NICE, so that is the tier most of
/// them reach; it can block for up to a second). Windows: MMCSS "Audio" as OpenAL's own WASAPI mixer registers
/// (wasapi.cpp:1259-1276, 1.25.2), then time-critical.
pub fn audio_tiers() -> &'static [PrioTier] {
    imp::AUDIO_TIERS
}

/// Back to an ordinary thread, whichever tier raised it: lowering its own priority needs no privilege.
pub fn prio_drop() {
    imp::prio_drop();
}

#[cfg(all(not(miri), target_os = "linux"))]
mod imp {
    use super::PrioTier;
    use alloc::sync::Arc;
    use core::ffi::{c_char, c_int, c_long, c_void};

    /// pthread_mutex_t is 40 bytes on x86_64 glibc and 48 on aarch64; all-zero is PTHREAD_MUTEX_INITIALIZER.
    #[repr(C, align(8))]
    pub struct RawLock([u64; 8]);
    pub const RAW_LOCK_INIT: RawLock = RawLock([0; 8]);
    /// sem_t is 32 bytes on 64-bit glibc.
    #[repr(C, align(8))]
    pub struct RawWake([u64; 8]);
    pub const RAW_WAKE_INIT: RawWake = RawWake([0; 8]);

    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }

    #[repr(C)]
    struct SchedParam {
        sched_priority: c_int,
    }

    const CLOCK_REALTIME: c_int = 0;
    const SCHED_OTHER: c_int = 0;
    const SCHED_FIFO: c_int = 1;
    const SCHED_RESET_ON_FORK: c_int = 0x4000_0000;
    const PRIO_PROCESS: c_int = 0;
    const RTLD_NOW: c_int = 2;
    #[cfg(target_arch = "x86_64")]
    const SYS_GETTID: c_long = 186;
    #[cfg(target_arch = "aarch64")]
    const SYS_GETTID: c_long = 178;
    /// The niceness asked of the kernel or of RTKit when SCHED_FIFO is refused; RTKit's stock floor is -15.
    const NICE_BOOST: c_int = -10;

    unsafe extern "C" {
        fn pthread_mutex_lock(m: *mut RawLock) -> c_int;
        fn pthread_mutex_trylock(m: *mut RawLock) -> c_int;
        fn pthread_mutex_unlock(m: *mut RawLock) -> c_int;
        fn sem_init(s: *mut RawWake, pshared: c_int, value: u32) -> c_int;
        fn sem_getvalue(s: *mut RawWake, value: *mut c_int) -> c_int;
        fn sem_post(s: *mut RawWake) -> c_int;
        fn sem_timedwait(s: *mut RawWake, abs: *const Timespec) -> c_int;
        fn clock_gettime(clk: c_int, tp: *mut Timespec) -> c_int;
        fn pthread_create(
            thread: *mut usize,
            attr: *const c_void,
            start: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
            arg: *mut c_void,
        ) -> c_int;
        fn pthread_detach(thread: usize) -> c_int;
        fn pthread_join(thread: usize, out: *mut *mut c_void) -> c_int;
        fn sched_getaffinity(pid: c_int, size: usize, mask: *mut RawCpus) -> c_int;
        fn sched_setaffinity(pid: c_int, size: usize, mask: *const RawCpus) -> c_int;
        fn pthread_setname_np(thread: usize, name: *const c_char) -> c_int;
        fn pthread_self() -> usize;
        fn pthread_setschedparam(thread: usize, policy: c_int, param: *const SchedParam) -> c_int;
        fn setpriority(which: c_int, who: u32, prio: c_int) -> c_int;
        fn syscall(num: c_long, ...) -> c_long;
        fn dlopen(path: *const u8, flags: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const u8) -> *mut c_void;
    }

    pub unsafe fn lock(m: *mut RawLock) {
        unsafe { pthread_mutex_lock(m) };
    }
    pub unsafe fn try_lock(m: *mut RawLock) -> bool {
        unsafe { pthread_mutex_trylock(m) == 0 }
    }
    pub unsafe fn unlock(m: *mut RawLock) {
        unsafe { pthread_mutex_unlock(m) };
    }

    pub unsafe fn wake_init(s: *mut RawWake) {
        unsafe { sem_init(s, 0, 0) };
    }
    pub unsafe fn wake_post(s: *mut RawWake) {
        let mut v: c_int = 0;
        unsafe {
            sem_getvalue(s, &mut v);
            if v == 0 {
                sem_post(s);
            }
        }
    }
    pub unsafe fn wake_wait(s: *mut RawWake, ms: u32) {
        let mut t = Timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { clock_gettime(CLOCK_REALTIME, &mut t) };
        t.tv_nsec += ms as i64 * 1_000_000;
        t.tv_sec += t.tv_nsec / 1_000_000_000;
        t.tv_nsec %= 1_000_000_000;
        unsafe { sem_timedwait(s, &t) };
    }
    /// No thread's call waits for another to answer a window here.
    pub unsafe fn wake_wait_answering(s: *mut RawWake, ms: u32) {
        unsafe { wake_wait(s, ms) };
    }

    unsafe extern "C" fn trampoline(arg: *mut c_void) -> *mut c_void {
        // SAFETY: spawn passed a fn() as the argument, and nothing else.
        let main: fn() = unsafe { core::mem::transmute::<*mut c_void, fn()>(arg) };
        main();
        core::ptr::null_mut()
    }

    unsafe extern "C" fn side_trampoline(arg: *mut c_void) -> *mut c_void {
        // SAFETY: spawn_side passed this reference, which outlives the thread.
        let side = unsafe { *arg.cast::<&(dyn Fn() + Sync)>() };
        side();
        core::ptr::null_mut()
    }

    unsafe extern "C" fn worker_trampoline<W: super::Worker>(arg: *mut c_void) -> *mut c_void {
        // SAFETY: spawn_worker passed one share of the worker, which this thread now holds.
        let worker = unsafe { Arc::from_raw(arg.cast_const().cast::<W>()) };
        worker.run();
        core::ptr::null_mut()
    }

    pub type RawThread = usize;

    /// # Safety
    /// `arg` is what `main` takes and lives as long as it needs it.
    unsafe fn start(
        name: &'static [u8],
        main: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> Option<usize> {
        let mut t = 0usize;
        // SAFETY: the caller's contract; a null attr is the default thread.
        if unsafe { pthread_create(&mut t, core::ptr::null(), main, arg) } != 0 {
            return None;
        }
        // SAFETY: t is the thread just created, joined or detached by nobody yet; name is NUL-terminated.
        unsafe { pthread_setname_np(t, name.as_ptr().cast()) };
        Some(t)
    }

    pub fn spawn(name: &'static [u8], main: fn()) -> bool {
        let t = spawn_joinable(name, main);
        if let Some(t) = t {
            // SAFETY: as in start.
            unsafe { pthread_detach(t) };
        }
        t.is_some()
    }

    pub fn spawn_joinable(name: &'static [u8], main: fn()) -> Option<RawThread> {
        // SAFETY: the trampoline takes a fn(), which is 'static.
        unsafe { start(name, trampoline, main as *mut c_void) }
    }
    pub fn spawn_worker<W: super::Worker>(name: &'static [u8], worker: Arc<W>) -> Option<RawThread> {
        let arg = Arc::into_raw(worker);
        // SAFETY: the trampoline takes the share of the worker given up above.
        let t = unsafe { start(name, worker_trampoline::<W>, arg.cast_mut().cast()) };
        if t.is_none() {
            // SAFETY: no thread took the share.
            drop(unsafe { Arc::from_raw(arg) });
        }
        t
    }
    /// # Safety
    /// `side` lives until the thread is joined.
    pub unsafe fn spawn_side(name: &'static [u8], side: &&(dyn Fn() + Sync)) -> Option<RawThread> {
        unsafe { start(name, side_trampoline, core::ptr::from_ref(side).cast_mut().cast()) }
    }
    pub unsafe fn join(t: RawThread) {
        unsafe { pthread_join(t, core::ptr::null_mut()) };
    }
    pub unsafe fn detach(t: RawThread) {
        unsafe { pthread_detach(t) };
    }

    /// glibc's cpu_set_t: 1024 CPUs.
    pub type RawCpus = [u64; 16];

    pub fn cpus() -> Option<RawCpus> {
        let mut m = [0; 16];
        // SAFETY: the mask is as long as said; 0 is the calling thread.
        let ok = unsafe { sched_getaffinity(0, size_of::<RawCpus>(), &mut m) } == 0;
        ok.then_some(m)
    }
    pub fn set_cpus(m: &RawCpus) -> bool {
        // SAFETY: as in cpus.
        unsafe { sched_setaffinity(0, size_of::<RawCpus>(), m) == 0 }
    }
    pub fn name_this(_: &'static [u8]) {}
    /// The process's niceness is the engine's own business, and a thread's cannot be raised again without privilege.
    pub fn prio_lower() {}

    pub unsafe fn lib_sym(lib: *mut c_void, name: &core::ffi::CStr) -> *mut c_void {
        unsafe { dlsym(lib, name.as_ptr().cast()) }
    }

    fn gettid() -> u32 {
        // SAFETY: gettid takes no arguments and cannot fail.
        unsafe { syscall(SYS_GETTID) as u32 }
    }

    fn raise_fifo() -> bool {
        let p = SchedParam { sched_priority: 1 };
        // SAFETY: the calling thread's own handle and a valid parameter block.
        unsafe { pthread_setschedparam(pthread_self(), SCHED_FIFO | SCHED_RESET_ON_FORK, &p) == 0 }
    }

    fn raise_nice() -> bool {
        // SAFETY: plain integers.
        unsafe { setpriority(PRIO_PROCESS, gettid(), NICE_BOOST) == 0 }
    }

    /// RTKit's MakeThreadHighPriority over libdbus, opened by name since the game does not link it.
    fn raise_rtkit() -> bool {
        type BusGet = unsafe extern "C" fn(c_int, *mut c_void) -> *mut c_void;
        type NoExit = unsafe extern "C" fn(*mut c_void, u32);
        type ConnFn = unsafe extern "C" fn(*mut c_void);
        type NewCall =
            unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, *const c_char) -> *mut c_void;
        type AppendArgs = unsafe extern "C" fn(*mut c_void, c_int, ...) -> u32;
        type SendBlock = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void) -> *mut c_void;
        const BUS_SYSTEM: c_int = 1;
        const TYPE_INVALID: c_int = 0;
        const TYPE_INT32: c_int = b'i' as c_int;
        const TYPE_UINT64: c_int = b't' as c_int;
        // SAFETY: every name is NUL-terminated; each symbol is checked before its one cast to the signature
        // libdbus-1 documents for it; the connection is private, so closing it here affects nobody else.
        unsafe {
            let lib = dlopen(c"libdbus-1.so.3".as_ptr().cast(), RTLD_NOW);
            if lib.is_null() {
                return false;
            }
            let s = |n: &core::ffi::CStr| dlsym(lib, n.as_ptr().cast());
            let (bus_get, no_exit, close, conn_unref, call, args, send, msg_unref) = (
                s(c"dbus_bus_get_private"),
                s(c"dbus_connection_set_exit_on_disconnect"),
                s(c"dbus_connection_close"),
                s(c"dbus_connection_unref"),
                s(c"dbus_message_new_method_call"),
                s(c"dbus_message_append_args"),
                s(c"dbus_connection_send_with_reply_and_block"),
                s(c"dbus_message_unref"),
            );
            if bus_get.is_null()
                || no_exit.is_null()
                || close.is_null()
                || conn_unref.is_null()
                || call.is_null()
                || args.is_null()
                || send.is_null()
                || msg_unref.is_null()
            {
                return false;
            }
            let bus_get: BusGet = core::mem::transmute(bus_get);
            let no_exit: NoExit = core::mem::transmute(no_exit);
            let close: ConnFn = core::mem::transmute(close);
            let conn_unref: ConnFn = core::mem::transmute(conn_unref);
            let call: NewCall = core::mem::transmute(call);
            let args: AppendArgs = core::mem::transmute(args);
            let send: SendBlock = core::mem::transmute(send);
            let msg_unref: ConnFn = core::mem::transmute(msg_unref);
            let conn = bus_get(BUS_SYSTEM, core::ptr::null_mut());
            if conn.is_null() {
                return false;
            }
            no_exit(conn, 0);
            let m = call(
                c"org.freedesktop.RealtimeKit1".as_ptr(),
                c"/org/freedesktop/RealtimeKit1".as_ptr(),
                c"org.freedesktop.RealtimeKit1".as_ptr(),
                c"MakeThreadHighPriority".as_ptr(),
            );
            let tid: u64 = gettid() as u64;
            let nice: i32 = NICE_BOOST;
            let mut ok = false;
            if !m.is_null()
                && args(m, TYPE_UINT64, &tid as *const u64, TYPE_INT32, &nice as *const i32, TYPE_INVALID) != 0
            {
                let reply = send(conn, m, 1000, core::ptr::null_mut());
                if !reply.is_null() {
                    ok = true;
                    msg_unref(reply);
                }
            }
            if !m.is_null() {
                msg_unref(m);
            }
            close(conn);
            conn_unref(conn);
            ok
        }
    }

    pub const AUDIO_TIERS: &[PrioTier] = &[
        PrioTier { name: "SCHED_FIFO", raise: raise_fifo },
        PrioTier { name: "nice", raise: raise_nice },
        PrioTier { name: "RTKit nice", raise: raise_rtkit },
    ];

    pub fn prio_drop() {
        let p = SchedParam { sched_priority: 0 };
        // SAFETY: the calling thread's own handle; SCHED_OTHER at nice 0 is always permitted.
        unsafe {
            pthread_setschedparam(pthread_self(), SCHED_OTHER, &p);
            setpriority(PRIO_PROCESS, gettid(), 0);
        }
    }
}

#[cfg(all(not(miri), target_os = "windows"))]
mod imp {
    use super::PrioTier;
    use alloc::sync::Arc;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicPtr, Ordering};

    /// SRWLOCK: one pointer, all-zero is SRWLOCK_INIT.
    #[repr(C)]
    pub struct RawLock(usize);
    pub const RAW_LOCK_INIT: RawLock = RawLock(0);
    /// A semaphore handle with a maximum count of one.
    #[repr(C)]
    pub struct RawWake(*mut c_void);
    pub const RAW_WAKE_INIT: RawWake = RawWake(core::ptr::null_mut());

    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    const THREAD_PRIORITY_NORMAL: i32 = 0;
    const INFINITE: u32 = u32::MAX;
    const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    const QS_SENDMESSAGE: u32 = 0x0040;
    const MWMO_INPUTAVAILABLE: u32 = 0x0004;
    const PM_NOREMOVE: u32 = 0;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MsgWaitForMultipleObjectsEx(count: u32, handles: *const *mut c_void, ms: u32, wake: u32, flags: u32) -> u32;
        fn PeekMessageW(msg: *mut c_void, wnd: *mut c_void, min: u32, max: u32, remove: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AcquireSRWLockExclusive(l: *mut RawLock);
        fn TryAcquireSRWLockExclusive(l: *mut RawLock) -> u8;
        fn ReleaseSRWLockExclusive(l: *mut RawLock);
        fn CreateSemaphoreW(attr: *mut c_void, initial: i32, max: i32, name: *const u16) -> *mut c_void;
        fn ReleaseSemaphore(h: *mut c_void, count: i32, prev: *mut i32) -> i32;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
        fn CreateThread(
            attr: *mut c_void,
            stack: usize,
            start: unsafe extern "system" fn(*mut c_void) -> u32,
            arg: *mut c_void,
            flags: u32,
            id: *mut u32,
        ) -> *mut c_void;
        fn CloseHandle(h: isize) -> i32;
        fn Sleep(ms: u32);
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> isize;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub unsafe fn lock(l: *mut RawLock) {
        unsafe { AcquireSRWLockExclusive(l) };
    }
    pub unsafe fn try_lock(l: *mut RawLock) -> bool {
        unsafe { TryAcquireSRWLockExclusive(l) != 0 }
    }
    pub unsafe fn unlock(l: *mut RawLock) {
        unsafe { ReleaseSRWLockExclusive(l) };
    }

    pub unsafe fn wake_init(w: *mut RawWake) {
        unsafe { (*w).0 = CreateSemaphoreW(core::ptr::null_mut(), 0, 1, core::ptr::null()) };
    }
    pub unsafe fn wake_post(w: *mut RawWake) {
        unsafe {
            if !(*w).0.is_null() {
                ReleaseSemaphore((*w).0, 1, core::ptr::null_mut());
            }
        }
    }
    pub unsafe fn wake_wait(w: *mut RawWake, ms: u32) {
        unsafe {
            if (*w).0.is_null() {
                Sleep(ms);
            } else {
                WaitForSingleObject((*w).0, ms);
            }
        }
    }
    pub unsafe fn wake_wait_answering(w: *mut RawWake, ms: u32) {
        // SAFETY: the handle, where there is one, is live, and `msg` is as large as a MSG. Asked for sent messages alone,
        // PeekMessageW calls their window procedures and leaves the queue's own messages where they are.
        unsafe {
            let handle = (*w).0;
            let count = u32::from(!handle.is_null());
            if MsgWaitForMultipleObjectsEx(count, &handle, ms, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE) == count {
                let mut msg = [0u64; 6];
                PeekMessageW(msg.as_mut_ptr().cast(), core::ptr::null_mut(), 0, 0, PM_NOREMOVE | (QS_SENDMESSAGE << 16));
            }
        }
    }

    unsafe extern "system" fn trampoline(arg: *mut c_void) -> u32 {
        // SAFETY: spawn passed a fn() as the argument, and nothing else.
        let main: fn() = unsafe { core::mem::transmute::<*mut c_void, fn()>(arg) };
        main();
        0
    }

    unsafe extern "system" fn worker_trampoline<W: super::Worker>(arg: *mut c_void) -> u32 {
        // SAFETY: spawn_worker passed one share of the worker, which this thread now holds.
        let worker = unsafe { Arc::from_raw(arg.cast_const().cast::<W>()) };
        worker.run();
        0
    }

    pub type RawThread = *mut c_void;

    unsafe extern "system" fn side_trampoline(arg: *mut c_void) -> u32 {
        // SAFETY: spawn_side passed this reference, which outlives the thread.
        let side = unsafe { *arg.cast::<&(dyn Fn() + Sync)>() };
        side();
        0
    }

    /// # Safety
    /// `arg` is what `main` takes and lives as long as it needs it.
    unsafe fn start(main: unsafe extern "system" fn(*mut c_void) -> u32, arg: *mut c_void) -> Option<RawThread> {
        let t = unsafe { CreateThread(core::ptr::null_mut(), 0, main, arg, 0, core::ptr::null_mut()) };
        Some(t).filter(|t| !t.is_null())
    }

    pub fn spawn(name: &'static [u8], main: fn()) -> bool {
        let Some(t) = spawn_joinable(name, main) else { return false };
        // SAFETY: the handle just made.
        unsafe { CloseHandle(t as isize) };
        true
    }

    pub fn spawn_joinable(_name: &'static [u8], main: fn()) -> Option<RawThread> {
        // SAFETY: the trampoline takes a fn(), which is 'static.
        unsafe { start(trampoline, main as *mut c_void) }
    }
    pub fn spawn_worker<W: super::Worker>(_name: &'static [u8], worker: Arc<W>) -> Option<RawThread> {
        let arg = Arc::into_raw(worker);
        // SAFETY: the trampoline takes the share of the worker given up above.
        let t = unsafe { start(worker_trampoline::<W>, arg.cast_mut().cast()) };
        if t.is_none() {
            // SAFETY: no thread took the share.
            drop(unsafe { Arc::from_raw(arg) });
        }
        t
    }
    /// # Safety
    /// `side` lives until the thread is joined.
    pub unsafe fn spawn_side(_name: &'static [u8], side: &&(dyn Fn() + Sync)) -> Option<RawThread> {
        unsafe { start(side_trampoline, core::ptr::from_ref(side).cast_mut().cast()) }
    }
    pub unsafe fn join(t: RawThread) {
        unsafe {
            WaitForSingleObject(t, INFINITE);
            CloseHandle(t as isize);
        }
    }
    pub unsafe fn detach(t: RawThread) {
        unsafe { CloseHandle(t as isize) };
    }

    /// The client pins its main thread on Linux alone.
    pub type RawCpus = ();
    pub fn cpus() -> Option<RawCpus> {
        None
    }
    pub fn set_cpus(_: &RawCpus) -> bool {
        true
    }
    pub fn name_this(name: &'static [u8]) {
        type Describe = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
        let mut wide = [0u16; 16];
        for (to, b) in wide.iter_mut().zip(name).take(15) {
            *to = u16::from(*b);
        }
        let library: [u16; 13] = core::array::from_fn(|i| u16::from(b"kernel32.dll\0"[i]));
        // SAFETY: both names end in a NUL, and the export has this signature where there is one: Windows 10 1607 and on.
        unsafe {
            let at = GetProcAddress(GetModuleHandleW(library.as_ptr()), c"SetThreadDescription".as_ptr().cast());
            if at != 0 {
                core::mem::transmute::<isize, Describe>(at)(GetCurrentThread(), wide.as_ptr());
            }
        }
    }
    pub fn prio_lower() {
        // SAFETY: the calling thread's pseudo-handle.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }

    pub unsafe fn lib_sym(lib: *mut c_void, name: &core::ffi::CStr) -> *mut c_void {
        unsafe { GetProcAddress(lib as isize, name.as_ptr().cast()) as *mut c_void }
    }

    type AvSetMm = unsafe extern "system" fn(*const u16, *mut u32) -> *mut c_void;
    type AvRevertMm = unsafe extern "system" fn(*mut c_void) -> i32;

    /// The MMCSS registration and its revert, kept so prio_drop can hand the thread back. One render thread.
    struct MmcssHooks {
        task: AtomicPtr<c_void>,
        revert: AtomicPtr<c_void>,
    }
    static MMCSS: MmcssHooks =
        MmcssHooks { task: AtomicPtr::new(core::ptr::null_mut()), revert: AtomicPtr::new(core::ptr::null_mut()) };

    const AVRT: [u16; 9] = [b'a' as u16, b'v' as u16, b'r' as u16, b't' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    const AUDIO: [u16; 6] = [b'A' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, 0];

    fn raise_mmcss() -> bool {
        // SAFETY: NUL-terminated names; each export is checked before its cast to the avrt.h signature.
        unsafe {
            let avrt = LoadLibraryExW(AVRT.as_ptr(), core::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if avrt.is_null() {
                return false;
            }
            let set = GetProcAddress(avrt as isize, c"AvSetMmThreadCharacteristicsW".as_ptr().cast()) as *mut c_void;
            let mut index = 0u32;
            let task = if set.is_null() {
                core::ptr::null_mut()
            } else {
                core::mem::transmute::<*mut c_void, AvSetMm>(set)(AUDIO.as_ptr(), &mut index)
            };
            if task.is_null() {
                FreeLibrary(avrt);
                return false;
            }
            MMCSS.task.store(task, Ordering::Release);
            MMCSS
                .revert
                .store(
                    GetProcAddress(avrt as isize, c"AvRevertMmThreadCharacteristics".as_ptr().cast()) as *mut c_void,
                    Ordering::Release,
                );
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
        true
    }

    fn raise_critical() -> bool {
        // SAFETY: the calling thread's pseudo-handle.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) != 0 }
    }

    pub const AUDIO_TIERS: &[PrioTier] = &[
        PrioTier { name: "MMCSS", raise: raise_mmcss },
        PrioTier { name: "time-critical", raise: raise_critical },
    ];

    pub fn prio_drop() {
        let task = MMCSS.task.swap(core::ptr::null_mut(), Ordering::AcqRel);
        let revert = MMCSS.revert.load(Ordering::Acquire);
        // SAFETY: revert is avrt's export, stored with the task it reverts.
        unsafe {
            if !task.is_null() && !revert.is_null() {
                core::mem::transmute::<*mut c_void, AvRevertMm>(revert)(task);
            }
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL);
        }
    }
}

#[cfg(any(miri, not(any(target_os = "linux", target_os = "windows"))))]
mod imp {
    use super::PrioTier;
    use core::sync::atomic::{AtomicBool, Ordering};

    pub struct RawLock(AtomicBool);
    pub const RAW_LOCK_INIT: RawLock = RawLock(AtomicBool::new(false));
    pub struct RawWake(AtomicBool);
    pub const RAW_WAKE_INIT: RawWake = RawWake(AtomicBool::new(false));

    fn relax() {
        #[cfg(any(test, debug_assertions))]
        std::thread::yield_now();
        #[cfg(not(any(test, debug_assertions)))]
        core::hint::spin_loop();
    }

    pub unsafe fn lock(l: *mut RawLock) {
        while !unsafe { try_lock(l) } {
            relax();
        }
    }
    pub unsafe fn try_lock(l: *mut RawLock) -> bool {
        unsafe { (*l).0.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok() }
    }
    pub unsafe fn unlock(l: *mut RawLock) {
        unsafe { (*l).0.store(false, Ordering::Release) };
    }
    pub unsafe fn wake_init(_w: *mut RawWake) {}
    pub unsafe fn wake_post(w: *mut RawWake) {
        unsafe { (*w).0.store(true, Ordering::Release) };
    }
    pub unsafe fn wake_wait(w: *mut RawWake, _ms: u32) {
        unsafe { (*w).0.store(false, Ordering::Release) };
        relax();
    }
    pub unsafe fn wake_wait_answering(w: *mut RawWake, ms: u32) {
        unsafe { wake_wait(w, ms) };
    }
    pub fn spawn(_name: &'static [u8], _main: fn()) -> bool {
        false
    }
    pub type RawThread = ();
    pub fn spawn_joinable(_name: &'static [u8], _main: fn()) -> Option<RawThread> {
        None
    }
    pub fn spawn_worker<W: super::Worker>(_name: &'static [u8], _worker: alloc::sync::Arc<W>) -> Option<RawThread> {
        None
    }
    pub unsafe fn spawn_side(_name: &'static [u8], _side: &&(dyn Fn() + Sync)) -> Option<RawThread> {
        None
    }
    pub unsafe fn join(_: RawThread) {}
    pub unsafe fn detach(_: RawThread) {}
    pub type RawCpus = ();
    pub fn cpus() -> Option<RawCpus> {
        None
    }
    pub fn set_cpus(_: &RawCpus) -> bool {
        true
    }
    pub fn name_this(_: &'static [u8]) {}
    pub fn prio_lower() {}
    pub unsafe fn lib_sym(_lib: *mut core::ffi::c_void, _name: &core::ffi::CStr) -> *mut core::ffi::c_void {
        core::ptr::null_mut()
    }
    pub const AUDIO_TIERS: &[PrioTier] = &[];
    pub fn prio_drop() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicU32, Ordering};

    fn no() -> bool {
        false
    }
    fn yes() -> bool {
        true
    }

    /// Oracle: literal tier positions.
    #[test]
    fn the_first_tier_that_takes_wins() {
        let no_yes = [
            PrioTier { name: "a", raise: no },
            PrioTier { name: "b", raise: yes },
            PrioTier { name: "c", raise: no },
        ];
        let all_no = [PrioTier { name: "a", raise: no }, PrioTier { name: "b", raise: no }];
        assert_eq!(prio_walk(&no_yes), Some(1));
        assert_eq!(prio_walk(&all_no), None);
    }

    /// Oracle: a held lock refuses another thread's try, and takes it once released.
    #[test]
    fn a_held_lock_refuses_another_threads_try() {
        static L: OsLock = OsLock::new();
        let g = L.lock();
        assert!(!std::thread::spawn(|| L.try_lock().is_some()).join().unwrap());
        drop(g);
        assert!(std::thread::spawn(|| L.try_lock().is_some()).join().unwrap());
    }

    /// Oracle: the sum of what every thread added, which a lost update would lower.
    #[test]
    fn a_value_is_one_threads_at_a_time() {
        static V: OsMutex<u32> = OsMutex::new(0);
        let n = if cfg!(miri) { 20 } else { 2000 };
        let all: Vec<_> = (0..4).map(|_| std::thread::spawn(move || (0..n).for_each(|_| *V.lock() += 1))).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(*V.lock(), 4 * n);
    }

    /// Oracle: the counter each side bumps, read as soon as the call returns; and that `own` ran on the calling thread.
    #[test]
    fn threads_beside_have_ended_when_it_returns() {
        let (ran, here) = (AtomicU32::new(0), std::thread::current().id());
        for n in [0, 1, 5] {
            ran.store(0, Ordering::Release);
            let side = || {
                std::thread::yield_now();
                ran.fetch_add(1, Ordering::AcqRel);
            };
            let mut own = None;
            beside(b"cx-test\0", n, &side, || own = Some(std::thread::current().id()));
            assert_eq!(own, Some(here));
            // Miri's threads here are none
            assert_eq!(ran.load(Ordering::Acquire), if cfg!(miri) { 0 } else { n as u32 });
        }
    }

    /// Oracle: a detached thread ran its body once (the counter it bumps).
    #[cfg(all(not(miri), target_os = "linux"))]
    #[test]
    fn a_detached_thread_runs_and_a_post_ends_the_wait() {
        static RAN: AtomicU32 = AtomicU32::new(0);
        static W: Wake = Wake::new();
        fn body() {
            RAN.fetch_add(1, Ordering::AcqRel);
            W.post();
        }
        W.init();
        assert!(spawn_detached(b"cx test\0", body));
        for _ in 0..200 {
            if RAN.load(Ordering::Acquire) == 1 {
                break;
            }
            W.wait(10);
        }
        assert_eq!(RAN.load(Ordering::Acquire), 1);
        // two posts leave one pending: the second wait times out instead of returning at once twice
        W.post();
        W.post();
        W.wait(1000);
        let t0 = crate::platform::clock::monotonic_ms();
        W.wait(30);
        assert!(crate::platform::clock::monotonic_ms() - t0 >= 20);
    }
    /// Oracle: the count the worker leaves, and that the thread gave its share back.
    #[cfg(all(not(miri), target_os = "linux"))]
    #[test]
    fn a_worker_runs_on_what_it_shares() {
        struct Adds(AtomicU32);
        impl Worker for Adds {
            fn run(&self) {
                self.0.fetch_add(3, Ordering::AcqRel);
            }
        }
        let w = Arc::new(Adds(AtomicU32::new(4)));
        Joinable::spawn_worker(b"cx test\0", w.clone()).expect("started").join();
        assert_eq!(w.0.load(Ordering::Acquire), 7);
        assert_eq!(Arc::strong_count(&w), 1);
    }
    /// Oracle: the counter the body bumps after a pause, read once join is back.
    #[cfg(all(not(miri), target_os = "linux"))]
    #[test]
    fn a_joined_thread_has_ended_and_may_take_other_cpus() {
        static RAN: AtomicU32 = AtomicU32::new(0);
        fn body() {
            let cpus = Cpus::here().expect("the kernel says");
            std::thread::sleep(std::time::Duration::from_millis(20));
            prio_lower();
            RAN.fetch_add(u32::from(cpus.take()), Ordering::AcqRel);
        }
        Joinable::spawn(b"cx test\0", body).expect("started").join();
        assert_eq!(RAN.load(Ordering::Acquire), 1);
        drop(Joinable::spawn(b"cx test\0", body).expect("started"));
    }
}
