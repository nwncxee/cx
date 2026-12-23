//! The queues' order, and that a stopped pool has no thread and no job left.

use alloc::vec;

use super::super::slots::tests::Picky;
use super::*;
use crate::as_game;

struct DidState(Vec<u32>);

static DID: SpinMutex<DidState> = SpinMutex::new(DidState(Vec::new()));

struct Note(u32);

impl Job for Note {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        DID.lock().0.push(self.0);
    }
}

fn did() -> Vec<u32> {
    core::mem::take(&mut DID.lock().0)
}

#[test]
fn the_first_queue_goes_first_and_a_stop_drops_the_rest() {
    let _g = as_game();
    stop();
    did();
    for (n, rank) in [(1, Rank::Then), (2, Rank::First), (3, Rank::Then), (4, Rank::First)] {
        push(Box::new(Note(n)), rank);
    }
    let with = Picky::default();
    for _ in 0..3 {
        assert!(step(&with));
    }
    assert_eq!(did(), [2, 4, 1]);
    stop();
    assert!(!step(&with) && did().is_empty());
    push(Box::new(Note(5)), Rank::Then);
    assert!(step(&with), "a stopped pool takes work again");
    assert_eq!(did(), vec![5]);
}

/// Oracle: the job each start is given is done by the thread, and none is left running after the stop.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_worker_runs_what_is_queued_and_is_joined() {
    let _g = as_game();
    attach();
    for round in 0..3 {
        did();
        push(Box::new(Note(round)), Rank::Then);
        start(main);
        for _ in 0..500 {
            if !DID.lock().0.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(did(), [round]);
        assert_eq!(POOL.lock().threads.len(), 1);
        stop();
        let p = POOL.lock();
        assert!(p.threads.is_empty() && !p.stop);
    }
}

/// Oracle: every number once, whatever the threads.
#[test]
fn each_number_is_called_once_until_told_to_end() {
    for (n, cpus) in [(0, 4), (1, 4), (40, 1), (40, 6)] {
        let seen = SpinMutex::new(DidState(Vec::new()));
        each(n, cpus, &|| true, &|i| seen.lock().0.push(i as u32));
        let mut seen = seen.into_inner().0;
        seen.sort_unstable();
        assert_eq!(seen, (0..n as u32).collect::<Vec<_>>());
    }
    let left = AtomicUsize::new(3);
    let ran = AtomicUsize::new(0);
    let going = || left.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1)).is_ok();
    each(40, 6, &going, &|_| {
        ran.fetch_add(1, Ordering::AcqRel);
    });
    assert_eq!(ran.load(Ordering::Acquire), 3);
}

/// Runs until it is told to end.
struct Long;

impl Job for Long {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        DID.lock().0.push(1);
        while going() {
            std::thread::yield_now();
        }
        DID.lock().0.push(2);
    }
}

/// Oracle: a wake-up posted between two attaches is there after the second, which a semaphore made anew would have lost.
/// `None` is what Windows names. Not under Miri, whose semaphores count nothing.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_later_attach_changes_nothing_where_the_os_names_no_cpus() {
    let _g = as_game();
    stop();
    let held = core::mem::replace(&mut POOL.lock().cpus, None);
    POOL.lock().attached = false;
    keep(None);
    WAKE.post();
    keep(None);
    let from = std::time::Instant::now();
    WAKE.wait(5_000);
    let waited = from.elapsed();
    POOL.lock().cpus = held;
    assert!(waited < std::time::Duration::from_secs(4), "the wake-up was lost: {waited:?}");
}

/// Oracle: the marks a job leaves as it starts and as it ends.
#[cfg(all(not(miri), target_os = "linux"))]
#[test]
fn a_warm_job_goes_last_and_has_ended_when_it_is_told_to_or_its_device_goes() {
    let _g = as_game();
    attach();
    for ends in [end_warm, stop, crate::leave_device] {
        did();
        push(Box::new(Long), Rank::Warm);
        push(Box::new(Note(7)), Rank::Then);
        start(main);
        while DID.lock().0.len() < 2 {
            std::thread::yield_now();
        }
        ends();
        assert_eq!(did(), [7, 1, 2]);
        assert!(going(), "the next warm job may run");
        stop();
    }
}
