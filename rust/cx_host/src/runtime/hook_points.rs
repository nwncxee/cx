//! Live host runtime for named hook points (ADR-0066, replacing `managed/Services/Plugins/HookPoints.cs`).
//!
//! Registration (`declare`, `declare_host`, `on`, `revoke`, `close`) mutates the verified
//! `cx_core::framework::hook_points::HookPointTable` under a short `SpinMutex`. On `close`, the table is
//! copied into static `.bss` storage and published via `CLOSED_FLAG` (`Release`/`Acquire`), so
//! hot-path `hooked`, `before`, and `after` take zero locks and perform zero heap allocations.

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};

use cx_core::framework::hook_points::{
    self, FRAME_POST_PRESENT, FRAME_PRE_PRESENT, FRAME_START, HookCallback, HookPointTable,
    MAX_PER_PHASE, MAX_POINTS, VERDICT_SKIP,
};

use crate::runtime::frame::FrameHost;
use crate::platform::sync::SpinMutex;

/// C-ABI extension callback signature: `int (*fn)(void* user, void* ctx)`.
pub type HookPointFn = unsafe extern "C" fn(user: *mut c_void, ctx: *mut c_void) -> i32;

/// Context passed to built-in frame hook points (`frame.start`, `frame.prepresent`, `frame.postpresent`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FrameCtx {
    pub frame: u64,
    pub dt: f64,
}

#[derive(Copy, Clone)]
struct FrozenPoint {
    before: [HookCallback; MAX_PER_PHASE],
    befores: usize,
    after: [HookCallback; MAX_PER_PHASE],
    afters: usize,
    replace: HookCallback,
}

impl FrozenPoint {
    const fn empty() -> Self {
        Self {
            before: [HookCallback {
                fn_addr: 0,
                user: 0,
                owner: 0,
                _pad: 0,
            }; MAX_PER_PHASE],
            befores: 0,
            after: [HookCallback {
                fn_addr: 0,
                user: 0,
                owner: 0,
                _pad: 0,
            }; MAX_PER_PHASE],
            afters: 0,
            replace: HookCallback {
                fn_addr: 0,
                user: 0,
                owner: 0,
                _pad: 0,
            },
        }
    }

    fn from_point(p: &hook_points::HookPoint) -> Self {
        let mut fp = Self::empty();
        let nb = p.before.len().min(MAX_PER_PHASE);
        fp.before[..nb].copy_from_slice(&p.before[..nb]);
        fp.befores = nb;
        let na = p.after.len().min(MAX_PER_PHASE);
        fp.after[..na].copy_from_slice(&p.after[..na]);
        fp.afters = na;
        fp.replace = p.replace;
        fp
    }
}

struct FrozenStorage {
    count: usize,
    points: [FrozenPoint; MAX_POINTS],
}

impl FrozenStorage {
    const fn empty() -> Self {
        Self {
            count: 0,
            points: [FrozenPoint::empty(); MAX_POINTS],
        }
    }
}

/// Static `.bss` snapshot written only under `TABLE` while `CLOSED_FLAG == false`, then read
/// lock-free once `CLOSED_FLAG` transitions `false -> true` with `Release`/`Acquire`.
struct SyncFrozen(UnsafeCell<FrozenStorage>);
unsafe impl Sync for SyncFrozen {}

struct FrameClockState {
    frame: u64,
    last: i64,
    dt: f64,
}

impl FrameClockState {
    const fn new() -> Self {
        Self {
            frame: 0,
            last: 0,
            dt: 0.0,
        }
    }
}

static TABLE: SpinMutex<Option<HookPointTable>> = SpinMutex::new(None);
static FROZEN: SyncFrozen = SyncFrozen(UnsafeCell::new(FrozenStorage::empty()));
static CLOSED_FLAG: AtomicBool = AtomicBool::new(false);
static HOOKED_FLAGS: [AtomicBool; MAX_POINTS] = [const { AtomicBool::new(false) }; MAX_POINTS];
static FRAME_CLOCK: SpinMutex<FrameClockState> = SpinMutex::new(FrameClockState::new());

fn with_table<R>(f: impl FnOnce(&mut HookPointTable) -> R) -> R {
    let mut guard = TABLE.lock();
    let tbl = guard.get_or_insert_with(hook_points::new_hook_point_table);
    f(tbl)
}

#[inline]
fn sync_hooked_flags(tbl: &HookPointTable) {
    let n = tbl.points.len().min(MAX_POINTS);
    for i in 0..n {
        let h = hook_points::is_hooked(tbl, i as i32);
        HOOKED_FLAGS[i].store(h, Ordering::Release);
    }
    for flag in &HOOKED_FLAGS[n..MAX_POINTS] {
        flag.store(false, Ordering::Release);
    }
}

#[inline]
unsafe fn invoke(cb: HookCallback, ctx: *mut c_void) -> i32 {
    if cb.fn_addr == 0 {
        return 0;
    }
    let fp = core::ptr::with_exposed_provenance::<()>(cb.fn_addr);
    let f: HookPointFn = unsafe { core::mem::transmute::<*const (), HookPointFn>(fp) };
    let user = core::ptr::with_exposed_provenance_mut::<c_void>(cb.user);
    unsafe { f(user, ctx) }
}

/// Returns the ID of the hook point named `name`, or `-1`.
pub fn find(name: &[u8]) -> i32 {
    with_table(|t| hook_points::find_point(t, name))
}

/// Declares an extension-fired point; returns its ID or `-1` if taken, full, or closed.
pub fn declare(name: &[u8]) -> i32 {
    with_table(|t| hook_points::declare_point(t, name, false))
}

/// Declares a CX host-fired point; idempotent for an existing host point, `-1` on conflict/full/closed.
pub fn declare_host(name: &[u8]) -> i32 {
    with_table(|t| hook_points::declare_host_point(t, name))
}

/// Returns `true` when `point` is declared and not host-owned.
pub fn extension_fires(point: i32) -> bool {
    with_table(|t| hook_points::extension_fires(t, point))
}

/// Registers a callback on `point` for `phase`; returns `0` or a `REFUSED_*` code.
pub fn on(point: i32, phase: i32, fn_addr: usize, user: usize, owner: i32) -> i32 {
    with_table(|t| {
        let rc = hook_points::register_callback(t, point, phase, fn_addr, user, owner);
        if rc == 0 && point >= 0 && (point as usize) < MAX_POINTS {
            HOOKED_FLAGS[point as usize].store(true, Ordering::Release);
        }
        rc
    })
}

/// Revokes all callbacks owned by `owner` while registration is open; returns count removed.
pub fn revoke(owner: i32) -> i32 {
    with_table(|t| {
        let gone = hook_points::revoke_owner(t, owner);
        if gone > 0 {
            sync_hooked_flags(t);
        }
        gone
    })
}

/// Closes registration for good and freezes hot-path callback arrays.
/// Wires the three built-in frame points onto `frames` only if at least one frame point is hooked.
pub fn close(frames: Option<&mut FrameHost>) -> bool {
    let wire_frames = with_table(|t| {
        if t.closed {
            return false;
        }
        let wire = hook_points::close_table(t);
        let n = t.points.len().min(MAX_POINTS);
        // SAFETY: `TABLE` is locked and `CLOSED_FLAG` is still `false`, so no reader reads `FROZEN`.
        unsafe {
            let dst = &mut *FROZEN.0.get();
            dst.count = n;
            for i in 0..n {
                dst.points[i] = FrozenPoint::from_point(&t.points[i]);
            }
        }
        sync_hooked_flags(t);
        CLOSED_FLAG.store(true, Ordering::Release);
        wire
    });
    if wire_frames {
        if let Some(fh) = frames {
            fh.register_native(0, 0, fire_frame_native, FRAME_START as usize, "hooks.frame.start");
            fh.register_native(
                1,
                0,
                fire_frame_native,
                FRAME_PRE_PRESENT as usize,
                "hooks.frame.prepresent",
            );
            fh.register_native(
                2,
                0,
                fire_frame_native,
                FRAME_POST_PRESENT as usize,
                "hooks.frame.postpresent",
            );
        }
    }
    wire_frames
}

/// Returns `true` once registration has closed.
#[inline]
pub fn closed() -> bool {
    CLOSED_FLAG.load(Ordering::Acquire)
}

/// Lock-free hot-path check: true iff `point` has at least one callback registered.
#[inline]
pub fn hooked(point: i32) -> bool {
    if point < 0 || (point as usize) >= MAX_POINTS {
        return false;
    }
    HOOKED_FLAGS[point as usize].load(Ordering::Acquire)
}

/// Runs BEFORE callbacks in registration order, then REPLACE if no BEFORE returned `VERDICT_SKIP`.
/// Returns `true` when the seam must skip its own work.
///
/// After `close`, takes zero locks and performs zero heap allocations.
pub fn before(point: i32, ctx: *mut c_void) -> bool {
    if !hooked(point) {
        return false;
    }
    let idx = point as usize;
    if CLOSED_FLAG.load(Ordering::Acquire) {
        // SAFETY: `CLOSED_FLAG == true` publishes an immutable `FROZEN` snapshot.
        let frozen = unsafe { &*FROZEN.0.get() };
        if idx >= frozen.count {
            return false;
        }
        let p = &frozen.points[idx];
        for cb in &p.before[..p.befores] {
            if unsafe { invoke(*cb, ctx) } == VERDICT_SKIP {
                return true;
            }
        }
        if p.replace.fn_addr == 0 {
            return false;
        }
        let _ = unsafe { invoke(p.replace, ctx) };
        return true;
    }

    // Registration still open (self-check path): snapshot onto the stack, release lock, then invoke.
    let snap = with_table(|t| t.points.get(idx).map(FrozenPoint::from_point));
    let Some(p) = snap else {
        return false;
    };
    for cb in &p.before[..p.befores] {
        if unsafe { invoke(*cb, ctx) } == VERDICT_SKIP {
            return true;
        }
    }
    if p.replace.fn_addr == 0 {
        return false;
    }
    let _ = unsafe { invoke(p.replace, ctx) };
    true
}

/// Runs AFTER callbacks in registration order.
///
/// After `close`, takes zero locks and performs zero heap allocations.
pub fn after(point: i32, ctx: *mut c_void) {
    if !hooked(point) {
        return;
    }
    let idx = point as usize;
    if CLOSED_FLAG.load(Ordering::Acquire) {
        // SAFETY: `CLOSED_FLAG == true` publishes an immutable `FROZEN` snapshot.
        let frozen = unsafe { &*FROZEN.0.get() };
        if idx >= frozen.count {
            return;
        }
        let p = &frozen.points[idx];
        for cb in &p.after[..p.afters] {
            let _ = unsafe { invoke(*cb, ctx) };
        }
        return;
    }

    let snap = with_table(|t| t.points.get(idx).map(FrozenPoint::from_point));
    let Some(p) = snap else {
        return;
    };
    for cb in &p.after[..p.afters] {
        let _ = unsafe { invoke(*cb, ctx) };
    }
}

/// Resets the registry for self-checks. Refused once frame points have been wired.
pub fn reset_for_selfcheck() -> bool {
    let ok = with_table(|t| {
        if !hook_points::reset_for_selfcheck(t) {
            return false;
        }
        CLOSED_FLAG.store(false, Ordering::Release);
        sync_hooked_flags(t);
        true
    });
    if ok {
        let mut clk = FRAME_CLOCK.lock();
        *clk = FrameClockState::new();
    }
    ok
}

/// Native frame callback wired onto `FrameHost` when any built-in frame point is hooked.
pub unsafe extern "C" fn fire_frame_native(point: usize) {
    fire_frame(point as i32);
}

/// The number of the frame `FRAME_START` last began.
pub fn current_frame() -> i64 {
    FRAME_CLOCK.lock().frame as i64
}

/// Fires one of the three built-in frame points, updating the frame counter and delta on `FRAME_START`.
pub fn fire_frame(point: i32) {
    if point != FRAME_START && !hooked(point) {
        return;
    }
    let mut ctx = if point == FRAME_START {
        let now = crate::platform::clock::monotonic_ticks();
        let freq = crate::platform::clock::tick_frequency().max(1) as f64;
        let mut clk = FRAME_CLOCK.lock();
        clk.frame = clk.frame.wrapping_add(1);
        if clk.last == 0 {
            clk.last = now;
        }
        clk.dt = (now.wrapping_sub(clk.last) as f64) / freq;
        clk.last = now;
        FrameCtx {
            frame: clk.frame,
            dt: clk.dt,
        }
    } else {
        let clk = FRAME_CLOCK.lock();
        FrameCtx {
            frame: clk.frame,
            dt: clk.dt,
        }
    };
    if !hooked(point) {
        return;
    }
    let ctx_ptr = (&mut ctx as *mut FrameCtx).cast::<c_void>();
    let _ = before(point, ctx_ptr);
    after(point, ctx_ptr);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, AtomicU64};
    use cx_core::framework::hook_points::{
        PHASE_AFTER, PHASE_BEFORE, PHASE_REPLACE, REFUSED_CLOSED, REFUSED_PHASE, REFUSED_POINT,
        REFUSED_REPLACE_TAKEN,
    };

    static TEST_GUARD: SpinMutex<()> = SpinMutex::new(());
    static LOG_LEN: AtomicI32 = AtomicI32::new(0);
    static LOG_SEQ: AtomicU64 = AtomicU64::new(0);
    static SKIP_FROM: AtomicI32 = AtomicI32::new(-1);

    unsafe extern "C" fn test_cb(user: *mut c_void, ctx: *mut c_void) -> i32 {
        let id = user as usize as i32;
        let prev = LOG_SEQ.load(Ordering::Relaxed);
        LOG_SEQ.store(prev * 10 + id as u64, Ordering::Relaxed);
        LOG_LEN.fetch_add(1, Ordering::Relaxed);
        if !ctx.is_null() {
            unsafe {
                *(ctx.cast::<i32>()) += 1;
            }
        }
        if id == SKIP_FROM.load(Ordering::Relaxed) {
            VERDICT_SKIP
        } else {
            0
        }
    }

    #[test]
    fn host_order_skip_revoke_and_close_semantics() {
        let _g = TEST_GUARD.lock();
        assert!(reset_for_selfcheck());
        let cb = test_cb as *const () as usize;

        let p = declare(b"host.point");
        assert!(p >= 3);
        assert_eq!(declare(b"host.point"), -1);
        assert!(!hooked(p));
        assert!(extension_fires(p));
        assert!(!extension_fires(FRAME_START));

        assert_eq!(on(p, PHASE_BEFORE, cb, 1, 1), 0);
        assert_eq!(on(p, PHASE_BEFORE, cb, 2, 1), 0);
        assert_eq!(on(p, PHASE_AFTER, cb, 3, 1), 0);
        assert_eq!(on(p, PHASE_REPLACE, cb, 4, 1), 0);
        assert_eq!(on(p, PHASE_REPLACE, cb, 5, 2), REFUSED_REPLACE_TAKEN);
        assert_eq!(on(p, 9, cb, 0, 1), REFUSED_PHASE);
        assert_eq!(on(MAX_POINTS as i32 - 1, PHASE_BEFORE, cb, 0, 1), REFUSED_POINT);

        let mut ctx_val: i32 = 0;
        LOG_SEQ.store(0, Ordering::Relaxed);
        LOG_LEN.store(0, Ordering::Relaxed);
        SKIP_FROM.store(-1, Ordering::Relaxed);
        let skip = before(p, (&mut ctx_val as *mut i32).cast::<c_void>());
        after(p, (&mut ctx_val as *mut i32).cast::<c_void>());
        assert!(skip);
        assert_eq!(LOG_SEQ.load(Ordering::Relaxed), 1243);
        assert_eq!(ctx_val, 4);

        SKIP_FROM.store(1, Ordering::Relaxed);
        LOG_SEQ.store(0, Ordering::Relaxed);
        let skip2 = before(p, core::ptr::null_mut());
        assert!(skip2);
        assert_eq!(LOG_SEQ.load(Ordering::Relaxed), 1);
        SKIP_FROM.store(-1, Ordering::Relaxed);

        // Close without frame hooks -> frozen path runs lock-free, reset still allowed.
        let mut fh = FrameHost::new();
        assert!(!close(Some(&mut fh)));
        assert!(closed());
        assert!(fh.ordered_names(0).is_empty());
        assert_eq!(on(p, PHASE_AFTER, cb, 9, 1), REFUSED_CLOSED);
        assert_eq!(declare(b"late"), -1);
        assert_eq!(revoke(1), 0);

        LOG_SEQ.store(0, Ordering::Relaxed);
        let mut ctx2: i32 = 0;
        assert!(before(p, (&mut ctx2 as *mut i32).cast::<c_void>()));
        after(p, (&mut ctx2 as *mut i32).cast::<c_void>());
        assert_eq!(LOG_SEQ.load(Ordering::Relaxed), 1243);
        assert_eq!(ctx2, 4);

        assert!(reset_for_selfcheck());
        assert!(!closed());
        assert!(!hooked(p));
    }

    #[test]
    fn host_revoke_preserves_order_and_frees_replace() {
        let _g = TEST_GUARD.lock();
        assert!(reset_for_selfcheck());
        let cb = test_cb as *const () as usize;

        let p = declare(b"host.revoke");
        assert_eq!(on(p, PHASE_BEFORE, cb, 1, 1), 0);
        assert_eq!(on(p, PHASE_BEFORE, cb, 2, 2), 0);
        assert_eq!(on(p, PHASE_BEFORE, cb, 3, 1), 0);
        assert_eq!(on(p, PHASE_AFTER, cb, 4, 2), 0);
        assert_eq!(on(p, PHASE_REPLACE, cb, 5, 2), 0);
        assert_eq!(on(FRAME_START, PHASE_AFTER, cb, 6, 2), 0);

        assert_eq!(revoke(2), 4);
        LOG_SEQ.store(0, Ordering::Relaxed);
        SKIP_FROM.store(-1, Ordering::Relaxed);
        let skip = before(p, core::ptr::null_mut());
        after(p, core::ptr::null_mut());
        assert!(!skip);
        assert_eq!(LOG_SEQ.load(Ordering::Relaxed), 13);
        assert!(!hooked(FRAME_START));
        assert_eq!(on(p, PHASE_REPLACE, cb, 7, 3), 0);

        assert!(reset_for_selfcheck());
    }
}
