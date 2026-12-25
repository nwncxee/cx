use super::*;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use cx_core::alloy::assets::model_jobs::Verdict;
use std::sync::{Mutex, MutexGuard, PoisonError};

const JOBS: usize = 1500;

struct SeenState {
    /// One test at a time has the workers.
    turn: Mutex<()>,
    /// Jobs wait in a worker's hands while it is set.
    slow: AtomicBool,
    /// Every job queues one more before it ends.
    endless: AtomicBool,
    at_once: AtomicU32,
    most: AtomicU32,
    /// Jobs whose thread had more CPUs than the one that starts the workers was kept to.
    roomy: AtomicU32,
    ran: [AtomicU32; JOBS],
}

static SEEN: SeenState = SeenState {
    turn: Mutex::new(()),
    slow: AtomicBool::new(false),
    endless: AtomicBool::new(false),
    at_once: AtomicU32::new(0),
    most: AtomicU32::new(0),
    roomy: AtomicU32::new(0),
    ran: [const { AtomicU32::new(0) }; JOBS],
};

extern "C" fn run(seat: i32) {
    let n = SEEN.at_once.fetch_add(1, Ordering::SeqCst) + 1;
    SEEN.most.fetch_max(n, Ordering::SeqCst);
    #[cfg(all(not(miri), target_os = "linux"))]
    SEEN.roomy.fetch_add(u32::from(std::thread::available_parallelism().unwrap().get() > 1), Ordering::SeqCst);
    while SEEN.slow.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    // Only the test's own thread gives seats back: while it is held up, a job waits rather than queue past `ran`.
    while SEEN.endless.load(Ordering::SeqCst) && gate().jobs.seats() > JOBS / 2 {
        std::thread::yield_now();
    }
    if SEEN.endless.load(Ordering::SeqCst) {
        let next = gate().jobs.read() as usize * 4 + n as usize;
        queue(next, false);
    }
    SEEN.ran[seat as usize].fetch_add(1, Ordering::SeqCst);
    SEEN.at_once.fetch_sub(1, Ordering::SeqCst);
}

/// No job anywhere, every worker idle, nothing counted.
fn fresh() -> MutexGuard<'static, ()> {
    let turn = SEEN.turn.lock().unwrap_or_else(PoisonError::into_inner);
    // Miri starts none
    assert_eq!(start(4, run), if cfg!(miri) { 0 } else { 4 });
    SEEN.slow.store(false, Ordering::SeqCst);
    SEEN.endless.store(false, Ordering::SeqCst);
    by_hand(false);
    until(|| {
        let g = gate();
        g.busy == 0 && !g.jobs.waits()
    });
    gate().jobs = ModelJobs::new();
    frame_edge(true);
    until(settle);
    frame_edge(true);
    SEEN.most.store(0, Ordering::SeqCst);
    SEEN.ran.iter().for_each(|r| r.store(0, Ordering::SeqCst));
    turn
}

fn until(mut done: impl FnMut() -> bool) {
    while !done() {
        std::thread::yield_now();
    }
}

fn queue(i: usize, urgent: bool) -> i32 {
    let name = std::format!("m{i}");
    queued(|j| {
        let seat = j.rent();
        j.queue(seat, name.as_bytes(), urgent);
        seat
    })
}

fn ran(seat: i32) -> u32 {
    SEEN.ran[seat as usize].load(Ordering::SeqCst)
}

#[test]
fn every_job_is_read_once_and_comes_back() {
    let _turn = fresh();
    let n = if cfg!(miri) { 40 } else { JOBS };
    let seats: Vec<i32> = (0..n).map(|i| queue(i, i % 7 == 0)).collect();
    assert!(wait(seats[n - 1], 60_000));
    for &seat in &seats {
        assert!(wait(seat, 60_000) && ran(seat) == 1);
    }
    let mut back = 0;
    while let Some(done) = gate().jobs.next_done() {
        assert_eq!(done.verdict, Verdict::File);
        back += 1;
    }
    let jobs = &gate().jobs;
    assert_eq!((back, jobs.seats(), jobs.read()), (n, 0, n as i64));
}

#[test]
fn each_wait_ends_with_its_own_job() {
    let _turn = fresh();
    for i in 0..if cfg!(miri) { 20 } else { 20_000 } {
        let seat = queue(i, true);
        assert!(wait(seat, 60_000));
        let done = gate().jobs.next_done().unwrap();
        assert_eq!((done.seat, gate().jobs.seats()), (seat, 0));
    }
}

#[test]
#[cfg_attr(miri, ignore = "no worker threads there")]
fn the_game_waits_no_longer_than_it_said_each_time_it_asks() {
    let _turn = fresh();
    SEEN.slow.store(true, Ordering::SeqCst);
    let seat = queue(0, true);
    for _ in 0..2 {
        let from = clock::monotonic_ms();
        assert!(!wait(seat, 30));
        assert!((30..5000).contains(&(clock::monotonic_ms() - from)));
        assert_eq!(gate().jobs.join(b"m0", true), Some(seat));
    }
    // A module edge meanwhile: the worker keeps its job, and it comes back stale
    gate().jobs.abandon();
    let next = queue(0, true);
    assert_ne!(next, seat);
    SEEN.slow.store(false, Ordering::SeqCst);
    assert!(wait(next, 60_000));
    until(|| gate().jobs.finished() == 2);
    let first = gate().jobs.next_done().unwrap();
    let second = gate().jobs.next_done().unwrap();
    let verdict = |seat| if first.seat == seat { first.verdict } else { second.verdict };
    assert_eq!((verdict(seat), verdict(next)), (Verdict::Stale, Verdict::File));
}

#[test]
#[cfg_attr(miri, ignore = "no worker threads there")]
fn by_hand_the_workers_take_one_job_at_a_time_and_only_while_the_game_waits() {
    let _turn = fresh();
    by_hand(true);
    let seats: Vec<i32> = (0..40).map(|i| queue(i, false)).collect();
    std::thread::sleep(core::time::Duration::from_millis(30));
    assert_eq!(gate().jobs.finished(), 0);
    assert!(step() && ran(seats[0]) == 1);
    assert!(wait(seats[20], 60_000));
    until(|| gate().busy == 0);
    std::thread::sleep(core::time::Duration::from_millis(30));
    assert_eq!((gate().jobs.finished(), SEEN.most.load(Ordering::SeqCst)), (21, 1));
    by_hand(false);
    until(|| gate().jobs.finished() == 40);
}

/// What is read ahead is waited for by nobody, so queueing it has to wake a worker.
#[test]
#[cfg_attr(miri, ignore = "no worker threads there")]
fn a_job_nobody_waits_for_wakes_a_worker_that_sleeps() {
    let _turn = fresh();
    for i in 0..50 {
        until(|| gate().asleep == 0b1111);
        let (seat, from) = (queue(i, false), clock::monotonic_ms());
        until(|| gate().jobs.finished() == i + 1 || clock::monotonic_ms() - from > 20_000);
        assert_eq!(ran(seat), 1, "job {i}");
    }
}

#[test]
fn a_worker_sleeps_over_no_job_and_by_hand_a_second_one_gets_none() {
    let jobs = ModelJobs::new();
    let mut g = Gate { jobs, blocks: Blocks::new(), by_hand: false, awaited: None, run: Some(run), threads: 0, numbered: 0, busy: 0, asleep: 0, hung: Hung::NOT };
    let seats = [b"a", b"b"].map(|name| {
        let seat = g.jobs.rent();
        g.jobs.queue(seat, name, false);
        seat
    });
    assert!(!g.lie_down(2) && g.asleep == 0);
    g.by_hand = true;
    assert!(g.lie_down(2) && g.asleep == 0b100 && g.start().is_none());
    g.awaited = Some(seats[1]);
    assert_eq!((g.start().map(|j| j.0), g.start().map(|j| j.0)), (Some(seats[0]), None));
    assert!(g.lie_down(0) && g.rouse(false) == 0b001 && g.rouse(true) == 0b100 && g.asleep == 0);
    let (at, len) = Block::hand_out(vec![7; 10]);
    // SAFETY: what was just handed out.
    g.blocks.dead(unsafe { Block::back(at, len) });
    assert!(g.lie_down(1) && g.rouse(true) == 0b10, "one the game did not let go of is no work");
    g.blocks.let_go();
    assert!(!g.lie_down(1) && g.asleep == 0);
}

/// `n` blocks that died, of `bytes` each.
fn die(n: usize, bytes: usize) {
    for _ in 0..n {
        let (at, len) = Block::hand_out(vec![7; bytes]);
        // SAFETY: what was just handed out.
        dead(unsafe { Block::back(at, len) });
    }
}

/// A block may be read for as long as a thread the game waits for is at work, so none goes before the game says it may, and
/// the bytes are said to be gone once they are, and once.
#[test]
fn a_dead_block_goes_behind_a_quiet_frame_edge_and_its_bytes_are_told_once() {
    let _turn = fresh();
    die(3, 100);
    assert_eq!((frame_edge(false), settle(), gate().blocks.dead_ones()), (0, true, 3));
    let mut gone = frame_edge(true);
    die(2, 10);
    until(settle);
    assert_eq!(gate().blocks.dead_ones(), 2, "those that died since the edge wait for the next one");
    gone += frame_edge(false);
    assert_eq!((gone, frame_edge(false)), (300, 0));
    frame_edge(true);
    until(settle);
    assert_eq!((frame_edge(true), gate().blocks.dead_ones()), (20, 0));
}

/// A thread the game waits for that never comes back would let memory grow for the session without a word.
#[test]
fn a_hang_that_keeps_the_dead_is_said_once_and_so_is_its_end() {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    unsafe extern "C" fn say(_: usize, always: u8, msg: *const u8, len: usize) {
        // SAFETY: the log hands out a string's bytes.
        let msg = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(msg, len) });
        if always == 1 && msg.contains("stage worker") {
            SAID.lock().unwrap().push(msg.into_owned());
        }
    }
    let said = || core::mem::take(&mut *SAID.lock().unwrap());
    let _turn = fresh();
    log::set_global_log(Some(say), 0);
    for from in [1_000_000, 2_000_000] {
        edge(false, from);
        edge(false, from + HUNG_MS);
        assert!(said().is_empty(), "nothing waits");
        die(3, 500_000);
        edge(false, from + HUNG_MS + 1);
        let hangs = said();
        assert!(hangs.len() == 1 && hangs[0].contains(" 1.5 MB"), "{hangs:?}");
        die(1, 500_000);
        edge(false, from + 10 * HUNG_MS);
        assert!(said().is_empty(), "once");
        edge(true, from + 11 * HUNG_MS);
        let goes_on = said();
        assert!(goes_on.len() == 1 && goes_on[0].contains(" 2.0 MB"), "{goes_on:?}");
        edge(true, from + 12 * HUNG_MS);
    }
    // One that is late, again and again, does not hang
    die(1, 10);
    for ms in (0..4 * HUNG_MS).step_by(100) {
        edge(ms % 500 == 0, 3_000_000 + ms);
    }
    log::set_global_log(None, 0);
    assert!(said().is_empty());
    until(settle);
}

/// The game's thread wakes a worker for them and gives none back itself.
#[test]
#[cfg_attr(miri, ignore = "no worker threads there")]
fn a_worker_that_sleeps_gives_the_blocks_back() {
    let _turn = fresh();
    for _ in 0..50 {
        until(|| gate().asleep == 0b1111);
        die(4, 1000);
        let (mut gone, from) = (frame_edge(true), clock::monotonic_ms());
        until(|| {
            gone += frame_edge(false);
            gone == 4000 || clock::monotonic_ms() - from > 20_000
        });
        assert_eq!(gone, 4000);
    }
}

/// Jobs that never end leave no more than the backlog and what a job makes.
#[test]
#[cfg_attr(miri, ignore = "no worker threads there")]
fn blocks_do_not_pile_up_behind_jobs_that_never_end() {
    let _turn = fresh();
    let (mut most, mut made) = (0, 0);
    SEEN.endless.store(true, Ordering::SeqCst);
    for i in 0..8 {
        queue(1_000_000 + i, false);
    }
    while made < 6 * BACKLOG {
        die(2, 1 << 20);
        made += 2 << 20;
        let ended = gate().jobs.read();
        frame_edge(true);
        most = most.max(gate().blocks.waiting());
        until(|| {
            while gate().jobs.next_done().is_some() {}
            gate().jobs.read() >= ended + 4
        });
    }
    SEEN.endless.store(false, Ordering::SeqCst);
    assert!(most > BACKLOG && most < 2 * BACKLOG, "{most} bytes waited of {made}");
}

#[test]
fn a_block_in_hand_is_not_given_back_yet() {
    let mut g = Blocks::new();
    for _ in 0..3 {
        let (at, len) = Block::hand_out(vec![7; 10]);
        // SAFETY: what was just handed out.
        g.dead(unsafe { Block::back(at, len) });
    }
    assert!(!g.waits() && g.take().is_none());
    g.let_go();
    let one = g.take().unwrap();
    assert_eq!((g.waiting(), g.settled(), one.bytes()), (20, false, 10));
    drop(one);
    g.given(10);
    drop((g.take(), g.take()));
    assert!(!g.waits() && !g.settled() && g.take().is_none());
    g.given(10);
    g.given(10);
    assert_eq!((g.settled(), g.gone(), g.gone()), (true, 30, 0));
}

/// Giving back what the process is about to drop only makes the player wait for its end.
#[test]
fn nothing_is_given_back_once_the_process_ends() {
    let mut g = Blocks::new();
    let die = |g: &mut Blocks| {
        let (at, len) = Block::hand_out(vec![7; 10]);
        // SAFETY: what was just handed out.
        g.dead(unsafe { Block::back(at, len) });
        g.let_go();
    };
    die(&mut g);
    die(&mut g);
    let in_hand = g.take().unwrap();
    g.end();
    assert!(!g.waits() && g.take().is_none() && !g.settled());
    g.given(in_hand.bytes());
    die(&mut g);
    assert!(!g.waits() && g.take().is_none() && g.settled());
    assert_eq!((g.dead_ones(), g.gone()), (2, 10));
}

#[test]
fn a_seat_nobody_has_is_not_waited_for() {
    let _turn = fresh();
    assert!(wait(-1, 60_000) && wait(700, 60_000));
}

/// The workers get the CPUs the extender started with, though the thread that starts them has been pinned to one since. In a
/// process of its own: the workers start once.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_worker_does_not_share_the_pinned_threads_core() {
    const ME: &str = "services::alloy::model_workers::tests::a_worker_does_not_share_the_pinned_threads_core";
    unsafe extern "C" {
        fn sched_setaffinity(pid: i32, size: usize, mask: *const [u64; 16]) -> i32;
        fn sched_getcpu() -> i32;
    }
    if std::env::var_os("CX_MODEL_WORKERS_PIN").is_none() {
        let mut me = std::process::Command::new(std::env::current_exe().unwrap());
        let out = me.args(["--exact", ME]).env("CX_MODEL_WORKERS_PIN", "1").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        return;
    }
    if std::thread::available_parallelism().unwrap().get() < 2 {
        return;
    }
    tex_workers::attach();
    let mut one = [0u64; 16];
    // SAFETY: the calling thread's own mask, of the size given.
    unsafe {
        let cpu = sched_getcpu() as usize;
        one[cpu / 64] = 1 << (cpu % 64);
        assert_eq!(sched_setaffinity(0, size_of_val(&one), &one), 0);
    }
    let _turn = fresh();
    let seat = queue(0, true);
    assert!(wait(seat, 60_000));
    assert_eq!(SEEN.roomy.load(Ordering::SeqCst), 1);
}
