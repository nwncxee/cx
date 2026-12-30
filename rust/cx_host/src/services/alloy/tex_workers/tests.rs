use super::*;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use cx_core::graphics::tex_work::{LANES, Lane};
use std::sync::{Mutex, MutexGuard, PoisonError};

const JOBS: usize = 1500;
type Counts = [AtomicU32; JOBS];
const NONE: Counts = [const { AtomicU32::new(0) }; JOBS];

struct SeenState {
    /// One test at a time has the workers.
    turn: Mutex<()>,
    /// Jobs wait in a worker's hands while it is set, and how many do.
    slow: AtomicBool,
    held: AtomicI32,
    /// Jobs whose thread had more CPUs than the one the test was kept to.
    roomy: AtomicU32,
    /// How often each job ran, was let go of by a worker, and was taken by the last drains.
    ran: Counts,
    let_go: Counts,
    late: Counts,
}

static SEEN: SeenState = SeenState { turn: Mutex::new(()), slow: AtomicBool::new(false), held: AtomicI32::new(0), roomy: AtomicU32::new(0), ran: NONE, let_go: NONE, late: NONE };

std::thread_local! {
    /// Set on a test's own thread, which no job holds up.
    static GAME: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

extern "C" fn run(ticket: *mut Ticket) {
    SEEN.held.fetch_add(1, Ordering::SeqCst);
    #[cfg(all(not(miri), target_os = "linux"))]
    SEEN.roomy.fetch_add(u32::from(std::thread::available_parallelism().unwrap().get() > 1), Ordering::SeqCst);
    while SEEN.slow.load(Ordering::SeqCst) && !GAME.get() {
        std::thread::yield_now();
    }
    // SAFETY: the worker's own ticket.
    let t = unsafe { &mut *ticket };
    t.bytes = 1000;
    t.queue_bytes = 1000;
    SEEN.ran[t.job as usize].fetch_add(1, Ordering::SeqCst);
    SEEN.held.fetch_sub(1, Ordering::SeqCst);
}

extern "C" fn let_go(job: i32) {
    SEEN.let_go[job as usize].fetch_add(1, Ordering::SeqCst);
}

const HANDS: Hands = Hands { run, drop: let_go };

/// The queues empty, every worker idle, nothing counted.
fn fresh() -> MutexGuard<'static, ()> {
    let turn = SEEN.turn.lock().unwrap_or_else(PoisonError::into_inner);
    // Miri starts none
    let threads = start(4, HANDS);
    assert_eq!(threads, if cfg!(miri) { 0 } else { 4 });
    SEEN.slow.store(false, Ordering::SeqCst);
    gate().work = TexWork::new();
    until(|| SEEN.held.load(Ordering::SeqCst) == 0);
    SEEN.ran.iter().chain(&SEEN.let_go).for_each(|c| c.store(0, Ordering::SeqCst));
    turn
}

fn until(done: impl Fn() -> bool) {
    let t0 = std::time::Instant::now();
    while !done() {
        assert!(t0.elapsed().as_secs() < 20, "it hangs");
        std::thread::yield_now();
    }
}

fn job(job: usize, lane: Lane) -> Ticket {
    Ticket { bytes: 0, queue_bytes: 0, id: job as u32 + 1, revision: 0, job: job as i32, device: 0, lane, store: 0 }
}

/// Takes all a drain may: the jobs, in order.
fn drain() -> Vec<i32> {
    begin_drain(false, false, 0, i64::MAX);
    let mut got = Vec::new();
    for lane in LANES {
        while gate().work.ready(lane, 0).is_some() {
            let Some(t) = gate().work.take(lane, 0) else { break };
            got.push(t.job);
        }
    }
    wake_all();
    got
}

/// Every job that goes in comes out once: uploaded, or let go of because its device was lost, whoever held it then. With
/// the workers' own threads, and a few of the test's beside them.
#[test]
fn no_job_is_lost_or_done_twice_whatever_happens_to_the_device() {
    let _turn = fresh();
    let jobs = if cfg!(miri) { 60 } else { JOBS };
    let stop = AtomicBool::new(false);
    let mut out = vec![0u32; jobs];
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    if !step() {
                        std::thread::yield_now();
                    }
                }
            });
        }
        let lost = |out: &mut Vec<u32>| {
            gate().work.device_lost();
            while let Some(j) = { gate().work.next_dropped_job() } {
                out[j as usize] += 1;
            }
        };
        for k in 0..jobs {
            offer(job(k, LANES[k % 3]), k % 7 == 0);
            if k % 5 == 0 {
                drain().into_iter().for_each(|j| out[j as usize] += 1);
            }
            if k % 211 == 40 {
                lost(&mut out);
            }
        }
        until(|| {
            let ran: u32 = SEEN.ran[..jobs].iter().map(|c| c.load(Ordering::SeqCst)).sum();
            let left = gate().work.startable(false, usize::MAX).is_some();
            SEEN.held.load(Ordering::SeqCst) == 0 && !left && ran > 0
        });
        stop.store(true, Ordering::SeqCst);
    });
    // What a worker held at the last look comes back a moment later; of a lost device's nothing but that says it is out.
    until(|| {
        for j in drain() {
            SEEN.late[j as usize].fetch_add(1, Ordering::SeqCst);
        }
        let seen = |(k, n): (usize, &u32)| n + SEEN.let_go[k].load(Ordering::SeqCst) + SEEN.late[k].load(Ordering::SeqCst) > 0;
        gate().work.in_flight() == 0 && out.iter().enumerate().all(seen)
    });
    for (k, n) in out.iter().enumerate() {
        let once = n + SEEN.let_go[k].load(Ordering::SeqCst) + SEEN.late[k].swap(0, Ordering::SeqCst);
        assert_eq!(once, 1, "job {k}");
        assert!(SEEN.ran[k].load(Ordering::SeqCst) <= 1);
    }
}

/// Workers stuck in their jobs hold nobody else up: the game queues, drains and loses its device meanwhile, and what they
/// held goes when it comes back.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_stuck_worker_holds_nobody_up() {
    let _turn = fresh();
    SEEN.slow.store(true, Ordering::SeqCst);
    (0..10).for_each(|k| offer(job(k, Lane::Full), false));
    until(|| SEEN.held.load(Ordering::SeqCst) == 4);
    assert_eq!((drain(), gate().work.in_flight()), (vec![], 10));
    gate().work.device_lost();
    let dropped = std::iter::from_fn(|| gate().work.next_dropped_job()).count();
    assert_eq!((dropped, gate().work.in_flight()), (6, 0));
    // The reload of the slot whose job is still out: the workers get to it when they are free.
    offer(job(20, Lane::Urgent), false);
    SEEN.slow.store(false, Ordering::SeqCst);
    until(|| SEEN.ran[20].load(Ordering::SeqCst) == 1 && SEEN.held.load(Ordering::SeqCst) == 0);
    until(|| SEEN.let_go.iter().map(|c| c.load(Ordering::SeqCst)).sum::<u32>() == 4);
    until(|| drain() == [20]);
}

/// In play one job reads the NWSync store at a time, whatever the others wait for; a file of its own goes past them, and the
/// next reads as soon as the first has its bytes out, while that is still being decoded. An area's load lets more of them in.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn the_store_has_few_readers_and_keeps_no_other_file_waiting() {
    let _turn = fresh();
    SEEN.slow.store(true, Ordering::SeqCst);
    (0..5).for_each(|k| offer(Ticket { store: 1, ..job(k, Lane::Full) }, false));
    offer(job(5, Lane::Full), false);
    let left = || {
        let mut left = Vec::new();
        gate().work.listed(2, &mut |s| left.push(s.id as usize - 1));
        left
    };
    until(|| left() == [1, 2, 3, 4]);
    until(|| SEEN.held.load(Ordering::SeqCst) == 2);
    has_read(0);
    until(|| left() == [2, 3, 4]);
    area_loads(true);
    until(|| left() == [3, 4]);
    SEEN.slow.store(false, Ordering::SeqCst);
    until(|| left().is_empty() && SEEN.held.load(Ordering::SeqCst) == 0);
    until(|| drain().is_empty() && gate().work.in_flight() == 0);
}

/// With no thread to do them, jobs are done where the game asks; and with a check at the wheel nobody does any.
#[test]
fn the_game_helps_where_there_is_no_worker() {
    let _turn = fresh();
    // Every real worker is stuck in a job. One that only sleeps may have a wake of an earlier test left, and be first.
    let real = gate().threads;
    GAME.set(true);
    SEEN.slow.store(true, Ordering::SeqCst);
    (0..real).for_each(|k| offer(job(10 + k, Lane::Full), false));
    until(|| SEEN.held.load(Ordering::SeqCst) == real as i32);
    by_hand(true);
    gate().work.offer(job(1, Lane::Fast));
    assert!(!step());
    let threads = core::mem::take(&mut gate().threads);
    assert_eq!(drain(), []);
    assert_eq!(SEEN.ran[1].load(Ordering::SeqCst), 0);
    gate().by_hand = false;
    assert_eq!(drain(), [1], "the drain that finds nobody at work does the job, and takes it");
    assert_eq!(SEEN.ran[1].load(Ordering::SeqCst), 1);
    gate().threads = threads;
    SEEN.slow.store(false, Ordering::SeqCst);
    until(|| drain().is_empty() && gate().work.in_flight() == 0);
}

/// A job queued between a worker's last job and its wait is not slept on: whoever offered it saw nobody waiting to wake.
#[test]
fn a_worker_looks_once_more_before_it_sleeps() {
    let mut g = Gate { work: TexWork::new(), hold: false, by_hand: false, hands: None, threads: 0, numbered: 0, cpus: None, asleep: 0, seats: 0, free: Vec::new() };
    assert_eq!((g.lie_down(3), g.asleep), (true, 1 << 3));
    g.work.offer(job(1, Lane::Full));
    assert_eq!((g.lie_down(1), g.asleep), (false, 1 << 3), "it takes the job and is not counted as waiting");
    assert_eq!((g.rouse(true), g.asleep), (1 << 3, 0));
}

/// Forty MiB of whole images decoded and not taken: past what play allows to pile up, and within what a loading screen does.
/// An offer brings the rule it is made under, with no drain in between.
#[test]
fn an_offer_says_whether_a_loading_screen_is_up() {
    let _turn = fresh();
    by_hand(true);
    let piled = Ticket { queue_bytes: 40 << 20, ..job(0, Lane::Full) };
    gate().work.offer(piled);
    gate().work.start(true, 1);
    gate().work.hand_back(piled);
    begin_drain(false, false, 0, 0);
    offer(job(1, Lane::Full), false);
    gate().by_hand = false;
    assert!(!step(), "the lane is full");
    offer(job(2, Lane::Full), true);
    until(|| {
        step();
        // A worker may be at the first still when the second is done.
        [1, 2].iter().all(|k: &usize| SEEN.ran[*k].load(Ordering::SeqCst) == 1)
    });
    until(|| drain().is_empty() && gate().work.in_flight() == 0);
}

#[test]
fn a_number_given_back_is_the_next_one_out() {
    let _turn = fresh();
    let (a, b) = (rent(), rent());
    assert_ne!(a, b);
    give_back(a);
    assert_eq!(rent(), a);
    give_back(b);
    give_back(a);
}

/// The workers get the CPUs the extender started with, though the thread that starts them has been pinned to one since. In a
/// process of its own: the workers start once.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_worker_does_not_share_the_pinned_threads_core() {
    const ME: &str = "services::alloy::tex_workers::tests::a_worker_does_not_share_the_pinned_threads_core";
    unsafe extern "C" {
        fn sched_setaffinity(pid: i32, size: usize, mask: *const [u64; 16]) -> i32;
        fn sched_getcpu() -> i32;
    }
    if std::env::var_os("CX_TEX_WORKERS_PIN").is_none() {
        let mut me = std::process::Command::new(std::env::current_exe().unwrap());
        let out = me.args(["--exact", ME]).env("CX_TEX_WORKERS_PIN", "1").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        return;
    }
    if std::thread::available_parallelism().unwrap().get() < 2 {
        return;
    }
    attach();
    let mut one = [0u64; 16];
    // SAFETY: the calling thread's own mask, of the size given.
    unsafe {
        let cpu = sched_getcpu() as usize;
        one[cpu / 64] = 1 << (cpu % 64);
        assert_eq!(sched_setaffinity(0, size_of_val(&one), &one), 0);
    }
    let _turn = fresh();
    offer(job(0, Lane::Full), false);
    until(|| SEEN.ran[0].load(Ordering::SeqCst) == 1);
    assert_eq!(SEEN.roomy.load(Ordering::SeqCst), 1);
}

/// The process ends while every worker is in the middle of a job, and none of them can stop it.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn the_process_ends_with_workers_mid_job() {
    const ME: &str = "services::alloy::tex_workers::tests::the_process_ends_with_workers_mid_job";
    if std::env::var_os("CX_TEX_WORKERS_EXIT").is_some() {
        let _turn = fresh();
        SEEN.slow.store(true, Ordering::SeqCst);
        (0..10).for_each(|k| offer(job(k, Lane::Full), false));
        until(|| SEEN.held.load(Ordering::SeqCst) == 4);
        std::process::exit(7);
    }
    let mut me = std::process::Command::new(std::env::current_exe().unwrap());
    let mut child = me.args(["--exact", ME]).env("CX_TEX_WORKERS_EXIT", "1").stdout(std::process::Stdio::null()).spawn().unwrap();
    let t0 = std::time::Instant::now();
    let code = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s.code();
        }
        if t0.elapsed().as_secs() > 20 {
            child.kill().unwrap();
            panic!("the process does not end");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(code, Some(7));
}
