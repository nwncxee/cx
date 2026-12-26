//! The owner between threads. What the arena decides is tested where it is, in `cx_core`.

use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

use cx_core::alloy::db::arena::RunIn;
use cx_core::alloy::db::arena::layout::{Mesh, content_key};
use cx_core::alloy::db::arena::shortcuts::Key;

use super::*;

/// Hands out ever higher places: nothing here fills it.
struct Tape(u32);
impl Space for Tape {
    fn make(_: u64) -> Option<Self> {
        Some(Self(0))
    }
    fn place(&mut self, n: u32) -> Option<(u64, u32)> {
        self.0 += n;
        Some((u64::from(self.0), self.0 - n))
    }
    fn free(&mut self, _: u64) {}
    fn used(&self) -> u64 {
        0
    }
}

fn load(on: &Owner<Tape>, seed: u32) -> i32 {
    on.with(|a| file(a, seed))
}
fn file(a: &mut Arena<Tape>, seed: u32) -> i32 {
    let positions = [[seed as f32; 3], [0.0; 3], [1.0; 3], [2.0; 3]];
    let mesh = Mesh { positions: &positions, indices: &[0, 1, 2, 1, 2, 3], ..Mesh::default() };
    let runs = [RunIn { indices: &[0, 1, 2, 1, 2, 3], gain: 0 }, RunIn::default(), RunIn::default()];
    a.file(&mesh, content_key(&mesh), runs, true, &mut Key(0)).unwrap()
}

/// A level that says whose it is: the seed the first position holds.
unsafe extern "C" fn stamp(
    _: *const u16, n: i32, positions: *const [f32; 3], _: i32, _: *const [f32; 2], _: i32, _: *const f32, _: i32, one: *mut u16, _: *mut u16, sizes: *mut CutSizes,
) {
    // SAFETY: a mesh of `load` has four positions, and `one` has room for its `n` indices.
    unsafe {
        let seed = (*positions)[0] as u16;
        core::slice::from_raw_parts_mut(one, n as usize)[..3].fill(seed);
        (*sizes).count[0] = 3;
    }
}

/// Whether `done` came true before `LIMIT` ran out: no test here waits for ever on a worker that does not come.
fn soon(mut done: impl FnMut() -> bool) -> bool {
    const LIMIT: Duration = Duration::from_secs(20);
    let began = Instant::now();
    while !done() {
        if began.elapsed() > LIMIT {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

/// `f` beside three workers of `on`, which have ended when it returns, also where `f` panics.
fn beside_three<R>(on: &Owner<Tape>, f: impl FnOnce() -> R) -> R {
    let going = AtomicBool::new(true);
    let out = std::thread::scope(|s| {
        let all: [_; 3] = core::array::from_fn(|_| s.spawn(|| on.work(|| going.load(Acquire))));
        let out = catch_unwind(AssertUnwindSafe(f));
        going.store(false, Release);
        while !all.iter().all(|t| t.is_finished()) {
            // the wake-up holds one post, so two of them may share one
            on.wake.post();
            std::thread::sleep(Duration::from_millis(1));
        }
        out
    });
    out.unwrap_or_else(|e| resume_unwind(e))
}

/// Three workers on one wake-up, while ranges come and go under them: all jobs are done, each range that stayed has its
/// own level, and no job is left when nobody posts again.
#[test]
fn a_burst_wakes_every_worker_and_each_level_reaches_its_own_range() {
    let on = Owner::<Tape>::default();
    let n = if cfg!(miri) { 12 } else { 400 };
    on.cut_with(stamp, 3);
    on.started.store(3, Release);
    let ids = beside_three(&on, || {
        let ids: Vec<i32> = (1..=n)
            .map(|k| {
                let r = load(&on, k);
                on.jobs_wait(|| {});
                r
            })
            .collect();
        for r in ids.iter().step_by(3) {
            on.with(|a| a.release(*r));
        }
        on.with(|a| while a.drain(-1).is_some() {});
        assert!(soon(|| on.with(|a| a.cuts_waiting()) == 0), "jobs wait and nobody comes");
        ids
    });
    on.with(|a| a.pump(0));
    for (k, r) in ids.iter().enumerate().filter(|(k, _)| k % 3 != 0) {
        let (mut v, mut i) = ([0.0; 12], [0; 6]);
        let shape = on.with(|a| a.read(*r, true, true, &mut v, &mut i)).unwrap();
        assert_eq!((shape.indices, i[0]), (3, k as u16 + 1));
    }
}

/// Three jobs and one post, as when three posts fall together: each worker that takes a job wakes the next.
#[test]
#[cfg_attr(miri, ignore = "its wake-up is a flag that lets every waiter through")]
fn one_post_for_three_jobs_wakes_three_workers() {
    static CUTTING: AtomicU32 = AtomicU32::new(0);

    /// Comes back once three are in here at once, or none may come any more.
    unsafe extern "C" fn cut_as_three(
        _: *const u16, _: i32, _: *const [f32; 3], _: i32, _: *const [f32; 2], _: i32, _: *const f32, _: i32, _: *mut u16, _: *mut u16, _: *mut CutSizes,
    ) {
        CUTTING.fetch_add(1, AcqRel);
        soon(|| CUTTING.load(Acquire) >= 3);
    }

    let on = Owner::<Tape>::default();
    on.cut_with(cut_as_three, 3);
    let three = beside_three(&on, || {
        // they find nothing and go to wait
        std::thread::sleep(Duration::from_millis(100));
        on.with(|a| (1..=3).for_each(|k| _ = file(a, k)));
        on.wake.post();
        soon(|| CUTTING.load(Acquire) == 3)
    });
    assert!(three, "only {} of three cut at once", CUTTING.load(Acquire));
}

/// Threads of the OS, which end at once here. Miri has none, and then no place is taken for them.
#[test]
fn no_more_threads_start_than_are_wanted() {
    static CAME: AtomicU32 = AtomicU32::new(0);
    let on = Owner::<Tape>::default();
    let mut all = 0;
    for (wanted, are) in [(0, 0), (2, 2), (1, 2), (9, 4)] {
        on.cut_with(stamp, wanted);
        (0..3).for_each(|_| on.jobs_wait(|| _ = CAME.fetch_add(1, AcqRel)));
        all = if cfg!(miri) { 0 } else { are };
        assert_eq!(on.started.load(Acquire), all, "{wanted} wanted");
    }
    assert!(soon(|| CAME.load(Acquire) == all));
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(CAME.load(Acquire), all);
}

/// A range moves under a reader that takes no lock: each box it gets is one move's, and none is older than the last. Here
/// for Miri, which shows a write that misses its fence; a PC's memory never does.
#[test]
fn a_reader_beside_a_moving_range_gets_one_box_whole() {
    let on = Owner::<Tape>::default();
    let mesh = Mesh { positions: &[[0.0; 3]; 3], indices: &[0, 1, 2], ..Mesh::default() };
    let r = on.with(|a| a.moving(&mesh, 1, &mut Key(0))).unwrap();
    let moves = if cfg!(miri) { 40 } else { 20_000 };
    std::thread::scope(|s| {
        s.spawn(|| (1..=moves).for_each(|n| assert!(on.with(|a| a.write_moving(r, &[[n as f32; 3]; 3], None)))));
        for _ in 0..2 {
            s.spawn(|| {
                let mut last = 0.0;
                assert!(soon(|| {
                    if let Some(v) = on.lent().row(r as usize).read() {
                        let b = v.bound;
                        assert_eq!([b.min, b.max, b.center], [[b.min[0]; 3]; 3], "a torn row");
                        assert!(b.min[0] >= last);
                        last = b.min[0];
                    }
                    last == moves as f32
                }));
            });
        }
    });
}

#[test]
fn without_a_cutter_a_job_waits() {
    let on = Owner::<Tape>::default();
    load(&on, 1);
    assert!(!on.cut_one(0));
    assert_eq!(on.with(|a| a.cuts_waiting()), 1);
    on.cut_with(stamp, 0);
    assert!(on.cut_one(0) && !on.cut_one(0));
}
