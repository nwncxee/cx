//! The threads that build programs while the game draws: jobs in two queues, taken best first by workers that start with
//! the first job and are joined before their device goes ([`stop`]).
//!
//! A job is given all it needs as plain text ([`Job`]) and no resource chain, so nothing here reaches the engine. What it
//! made it leaves with whoever queued it, who looks for it on the game's thread.
//!
//! **Threads:** [`push`] and [`stop`] are the game's. **Locks:** [`POOL`] is held for a queue's push or pop alone, never while
//! a job runs or a thread is joined.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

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
}

struct PoolState {
    queues: [VecDeque<Box<dyn Job>>; 2],
    threads: Vec<Joinable>,
    stop: bool,
    /// The CPUs a worker runs on: the main thread is pinned to one, which its children inherit.
    cpus: Option<Cpus>,
    /// The OS gave no thread, which has been said: jobs run where they are looked for.
    refused: bool,
}

static POOL: SpinMutex<PoolState> = SpinMutex::new(PoolState {
    queues: [VecDeque::new(), VecDeque::new()],
    threads: Vec::new(),
    stop: false,
    cpus: None,
    refused: false,
});

/// Wakes the worker.
static WAKE: Wake = Wake::new();

/// Keeps the calling thread's CPUs for the workers. The extender's start calls it, before the frame pins the main thread;
/// a later call changes nothing.
pub fn attach() {
    let here = Cpus::here();
    let mut p = POOL.lock();
    if p.cpus.is_none() {
        p.cpus = here;
        WAKE.init();
    }
}

fn next() -> Option<Box<dyn Job>> {
    let mut p = POOL.lock();
    if p.stop {
        return None;
    }
    p.queues.iter_mut().find_map(VecDeque::pop_front)
}

/// Runs the next job on the calling thread. False when there is none.
pub fn step(with: &dyn Compiler) -> bool {
    let job = next();
    let any = job.is_some();
    if let Some(job) = job {
        job.run(with);
    }
    any
}

fn main() {
    let cpus = POOL.lock().cpus;
    if cpus.is_some_and(|c| !c.take()) {
        log::global_always("Alloy: the kernel refused to unpin a shader worker -- it shares the pinned main thread's core");
    }
    thread::prio_lower();
    while !POOL.lock().stop {
        if !step(&Quiet) {
            WAKE.wait(60_000);
        }
    }
}

/// Queues `job`; the worker starts with the first one.
pub fn push(job: Box<dyn Job>, rank: Rank) {
    let start = {
        let mut p = POOL.lock();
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

/// Where there is no worker, does one job of the queue on the calling thread, so that what is asked for comes.
pub fn help() {
    if POOL.lock().refused {
        step(&Quiet);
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

#[cfg(test)]
mod tests;
