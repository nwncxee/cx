//! The owner between threads. What the arena decides is tested where it is, in `cx_core`.

use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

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
    let positions = [[seed as f32; 3], [0.0; 3], [1.0; 3], [2.0; 3]];
    let mesh = Mesh { positions: &positions, indices: &[0, 1, 2, 1, 2, 3], ..Mesh::default() };
    let runs = [RunIn { indices: &[0, 1, 2, 1, 2, 3], gain: 0 }, RunIn::default(), RunIn::default()];
    on.with(|a| a.file(&mesh, content_key(&mesh), runs, true, &mut Key(0))).unwrap()
}

/// A level that says whose it is: the seed the first position holds.
unsafe extern "C" fn stamp(
    _: *const u16, n: i32, positions: *const [f32; 3], _: i32, _: *const [f32; 2], _: i32, one: *mut u16, _: *mut u16, sizes: *mut CutSizes,
) {
    // SAFETY: a mesh of `load` has four positions, and `one` has room for its `n` indices.
    unsafe {
        let seed = (*positions)[0] as u16;
        core::slice::from_raw_parts_mut(one, n as usize)[..3].fill(seed);
        (*sizes).count[0] = 3;
    }
}

/// Three workers on one wake-up, while ranges come and go under them: all jobs are done, each range that stayed has its
/// own level, and no job is left when nobody posts again.
#[test]
fn a_burst_wakes_every_worker_and_each_level_reaches_its_own_range() {
    let on = Owner::<Tape>::default();
    on.wake.init();
    let (n, going) = (if cfg!(miri) { 12 } else { 400 }, AtomicBool::new(true));
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| on.work(|| going.load(Acquire)));
        }
        on.cut_with(stamp, 3);
        on.started.store(3, Release);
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
        while on.with(|a| a.cuts_waiting()) > 0 {
            std::thread::yield_now();
        }
        going.store(false, Release);
        for _ in 0..3 {
            // the wake-up holds one post, so each is waited for
            on.wake.post();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // a worker may still wait its minute for a post that two of them shared
        let poke = s.spawn(|| (0..200).for_each(|_| { on.wake.post(); std::thread::sleep(std::time::Duration::from_millis(1)); }));
        poke.join().unwrap();
        on.with(|a| a.pump(0));
        for (k, r) in ids.iter().enumerate().filter(|(k, _)| k % 3 != 0) {
            let (mut v, mut i) = ([0.0; 12], [0; 6]);
            let shape = on.with(|a| a.read(*r, true, true, &mut v, &mut i)).unwrap();
            assert_eq!((shape.indices, i[0]), (3, k as u16 + 1));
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
