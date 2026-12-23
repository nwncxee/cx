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
