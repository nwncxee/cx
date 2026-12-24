//! The threads that build programs while the game draws: jobs in queues, taken best first by a worker that starts with
//! the first job and is joined before its device goes ([`stop`]); and [`each`], for work a caller waits for, on threads
//! that have ended when it returns.
//!
//! A job is given all it needs as plain text ([`Job`]) and no resource chain, so nothing here reaches the engine. What it
//! made it leaves with whoever queued it, who looks for it on the game's thread.
//!
//! **Threads:** [`push`], [`end_warm`] and [`stop`] are the game's; [`each`] is anyone's. **Locks:** [`POOL`] is held for a
//! queue's push or pop alone, never while a job runs or a thread is joined.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use cx_core::graphics::vk::glsl::tc_precompile_workers;
use cx_host::platform::sync::SpinMutex;
use cx_host::platform::thread::{self, Cpus, Joinable, Wake};
use cx_host::runtime::log;

use super::build::{Compiler, Quiet};

/// A piece of work.
pub trait Job: Send {
    fn run(self: Box<Self>, with: &dyn Compiler);
}

/// How soon a job is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rank {
    /// A part on screen draws the plain program until it is done.
    First,
    Then,
    /// Nobody waits for it: the warm-up. It looks at [`going`] between its pieces.
    Warm,
}

const QUEUES: usize = Rank::Warm as usize + 1;

struct PoolState {
    queues: [VecDeque<Box<dyn Job>>; QUEUES],
    threads: Vec<Joinable>,
    stop: bool,
    /// A warm job runs, and it is to end early.
    warming: bool,
    enough: bool,
    /// [`attach`] has run: the wake-ups are made.
    attached: bool,
    /// The CPUs a worker runs on: the main thread is pinned to one, which its children inherit. None where the OS names
    /// none, as on Windows, which pins nothing.
    cpus: Option<Cpus>,
    /// The OS gave no thread, which has been said: jobs run where they are looked for.
    refused: bool,
}

static POOL: SpinMutex<PoolState> = SpinMutex::new(PoolState {
    queues: [const { VecDeque::new() }; QUEUES],
    threads: Vec::new(),
    stop: false,
    warming: false,
    enough: false,
    attached: false,
    cpus: None,
    refused: false,
});

/// Wakes the worker.
static WAKE: Wake = Wake::new();
/// Wakes [`end_warm`].
static WARMED: Wake = Wake::new();

/// Keeps the calling thread's CPUs for the workers. The extender's start calls it, before the frame pins the main thread;
/// a later call changes nothing.
pub fn attach() {
    keep(Cpus::here());
}

fn keep(here: Option<Cpus>) {
    let mut p = POOL.lock();
    if !core::mem::replace(&mut p.attached, true) {
        p.cpus = here;
        WAKE.init();
        WARMED.init();
    }
}

/// The next job of the first `queues`, and whether it is a warm one.
fn next(queues: usize) -> Option<(Box<dyn Job>, bool)> {
    let mut p = POOL.lock();
    if p.stop {
        return None;
    }
    let (rank, job) = p.queues[..queues].iter_mut().enumerate().find_map(|(i, q)| Some((i, q.pop_front()?)))?;
    let warm = rank == Rank::Warm as usize;
    p.warming |= warm;
    Some((job, warm))
}

/// Runs the next job on the calling thread. False when there is none.
pub fn step(with: &dyn Compiler) -> bool {
    step_of(QUEUES, with)
}

fn step_of(queues: usize, with: &dyn Compiler) -> bool {
    let Some((job, warm)) = next(queues) else { return false };
    job.run(with);
    if warm {
        POOL.lock().warming = false;
        WARMED.post();
    }
    true
}

/// Whether a warm job may take its next piece.
pub fn going() -> bool {
    let p = POOL.lock();
    !p.stop && !p.enough
}

/// Drops the warm jobs that wait and returns once none runs: the one that does ends after the pieces it is at.
pub fn end_warm() {
    let dropped = {
        let mut p = POOL.lock();
        p.enough = true;
        core::mem::take(&mut p.queues[Rank::Warm as usize])
    };
    drop(dropped);
    while POOL.lock().warming {
        WARMED.wait(50);
    }
    POOL.lock().enough = false;
}

/// Gives the calling thread, a worker's, the CPUs the game's was kept to one of.
pub(crate) fn unpin() {
    let cpus = POOL.lock().cpus;
    if cpus.is_some_and(|c| !c.take()) {
        log::global_always("Alloy: the kernel refused to unpin a worker thread -- it shares the pinned main thread's core");
    }
}

fn main() {
    unpin();
    thread::prio_lower();
    while !POOL.lock().stop {
        if !step(&Quiet) {
            WAKE.wait(60_000);
        }
    }
}

/// Calls `f` with each number below `n`, on the calling thread and as many beside it as `n` and the machine's `cpus` are
/// good for, while `going` says so. All have ended when it returns.
pub fn each(n: usize, cpus: usize, going: &(dyn Fn() -> bool + Sync), f: &(dyn Fn(usize) + Sync)) {
    let at = AtomicUsize::new(0);
    let run = || {
        while going() {
            let i = at.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            f(i);
        }
    };
    let side = || {
        unpin();
        run();
    };
    thread::beside(b"cx-shaderc\0", tc_precompile_workers(n, cpus) - 1, &side, run);
}

/// Queues `job`; the worker starts with the first one. A warm job is dropped where the OS has given no thread.
pub fn push(job: Box<dyn Job>, rank: Rank) {
    let start = {
        let mut p = POOL.lock();
        if rank == Rank::Warm && p.refused {
            return;
        }
        p.queues[rank as usize].push_back(job);
        p.threads.is_empty() && !p.refused
    };
    // a unit test steps the queue itself
    if start && !cfg!(test) {
        self::start(main);
    }
    WAKE.post();
}

fn start(main: fn()) {
    let made = Joinable::spawn(b"cx-shaders\0", main);
    if made.is_none() {
        log::global_always("Alloy: the OS gave no thread to compile shaders on -- the game's own compiles them as they are asked for");
    }
    let mut p = POOL.lock();
    p.refused = made.is_none();
    p.threads.extend(made);
}

/// Where there is no worker, does one job that is asked for on the calling thread, so that it comes.
pub fn help() {
    if POOL.lock().refused {
        step_of(Rank::Warm as usize, &Quiet);
    }
}

/// Drops every queued job and returns once no worker runs. The next [`push`] starts one again.
pub fn stop() {
    let (threads, dropped) = {
        let mut p = POOL.lock();
        p.stop = true;
        (core::mem::take(&mut p.threads), core::mem::take(&mut p.queues))
    };
    drop(dropped);
    for t in threads {
        WAKE.post();
        t.join();
    }
    POOL.lock().stop = false;
}

/// How many jobs of `rank` wait.
#[cfg(test)]
pub(super) fn waiting(rank: Rank) -> usize {
    POOL.lock().queues[rank as usize].len()
}

#[cfg(test)]
mod tests;
