//! The threads that read models and the gate they wait at: the reads on their way ([`ModelJobs`]) and up to [`MOST`] threads
//! that take a job, have C# read and parse it, and hand it back.
//!
//! **Threads:** the game's queues, files and, for a model it needs now, waits, for so long and no longer; the workers,
//! `cx-model-0` on, start and hand back. They are detached and live as long as the process. **Lock:** the gate is held for one
//! step of the queues, never over a job, a wait or a call into C#.

use cx_core::alloy::assets::model_jobs::ModelJobs;

use crate::platform::clock;
use crate::platform::thread::{self, OsMutex, OsMutexGuard, Wake};
use crate::runtime::log;
use crate::services::alloy::tex_workers;

/// Threads there may be.
pub const MOST: usize = 6;

const NAMES: [&[u8]; MOST] = [b"cx-model-0\0", b"cx-model-1\0", b"cx-model-2\0", b"cx-model-3\0", b"cx-model-4\0", b"cx-model-5\0"];

/// Reads and parses the job of that seat, which only C# can. It may not unwind.
pub type Run = extern "C" fn(i32);

/// What the gate guards.
pub struct Gate {
    pub jobs: ModelJobs,
    /// A check plays the workers: they take a job only while the game waits for one, and one at a time.
    by_hand: bool,
    /// The seat the game waits for.
    awaited: Option<i32>,
    run: Option<Run>,
    threads: usize,
    /// Workers that have taken their number.
    numbered: usize,
    /// Workers that have a job.
    busy: usize,
    /// The workers that wait, a bit each.
    asleep: u32,
}

static GATE: OsMutex<Gate> = OsMutex::new(Gate {
    jobs: ModelJobs::new(),
    by_hand: false,
    awaited: None,
    run: None,
    threads: 0,
    numbered: 0,
    busy: 0,
    asleep: 0,
});
static WAKES: [Wake; MOST] = [const { Wake::new() }; MOST];
/// Wakes the game's thread when the job it waits for is read.
static READ: Wake = Wake::new();

impl Gate {
    fn resting(&self) -> bool {
        self.by_hand && (self.busy > 0 || !self.awaited.is_some_and(|seat| self.jobs.unread(seat)))
    }

    /// The next job for a worker, which has it from here on.
    fn start(&mut self) -> Option<(i32, Run)> {
        let run = self.run.filter(|_| !self.resting())?;
        let seat = self.jobs.take()?;
        self.busy += 1;
        Some((seat, run))
    }

    /// One of the workers that wait, or all, no longer counted as waiting.
    fn rouse(&mut self, all: bool) -> u32 {
        let who = if all { self.asleep } else { self.asleep & self.asleep.wrapping_neg() };
        self.asleep &= !who;
        who
    }

    /// Worker `me` is about to wait, and is to be woken from here on. False when it has no need to: a job queued since it last
    /// looked is one nobody was woken for.
    fn lie_down(&mut self, me: usize) -> bool {
        let idle = self.resting() || !self.jobs.waits();
        self.asleep |= u32::from(idle) << me;
        idle
    }
}

/// The gate, taken.
pub fn gate() -> OsMutexGuard<'static, Gate> {
    GATE.lock()
}

fn wake(mut who: u32) {
    while who != 0 {
        WAKES[who.trailing_zeros() as usize].post();
        who &= who - 1;
    }
}

/// Steps the queues, then wakes a worker for what was queued.
pub fn queued<R>(step: impl FnOnce(&mut ModelJobs) -> R) -> R {
    let (r, who) = {
        let mut g = gate();
        (step(&mut g.jobs), g.rouse(false))
    };
    wake(who);
    r
}

/// The script of a check takes the workers' place, or gives it back.
pub fn by_hand(on: bool) {
    let who = {
        let mut g = gate();
        g.by_hand = on;
        g.rouse(!on)
    };
    wake(who);
}

/// Starts up to `n` workers, once a process: how many there are now.
pub fn start(n: usize, run: Run) -> usize {
    {
        let mut g = gate();
        if g.run.replace(run).is_some() {
            return g.threads;
        }
    }
    READ.init();
    let mut threads = 0;
    for (name, wake) in NAMES.iter().zip(&WAKES).take(n) {
        wake.init();
        if !thread::spawn_detached(name, main) {
            break;
        }
        threads += 1;
    }
    gate().threads = threads;
    threads
}

/// Does the next job on the calling thread, whatever the workers may. False when there is none.
pub fn step() -> bool {
    let job = {
        let mut g = gate();
        g.run.and_then(|run| Some((g.jobs.take()?, run)))
    };
    let Some((seat, run)) = job else { return false };
    run(seat);
    gate().jobs.finish(seat);
    true
}

/// THE GAME'S THREAD: waits until the job of `seat` is read, for `limit_ms` at most. False when it was not in that time. Where
/// the OS gave no thread at all it reads what is queued itself, so that models still come.
pub fn wait(seat: i32, limit_ms: u32) -> bool {
    let (alone, who) = {
        let mut g = gate();
        g.awaited = Some(seat);
        (g.threads == 0, g.rouse(false))
    };
    wake(who);
    while alone && gate().jobs.unread(seat) && step() {}
    let deadline = clock::monotonic_ms().saturating_add(u64::from(limit_ms));
    loop {
        {
            let mut g = gate();
            let unread = g.jobs.unread(seat);
            if !unread || clock::monotonic_ms() >= deadline {
                g.awaited = None;
                return !unread;
            }
        }
        READ.wait(deadline.saturating_sub(clock::monotonic_ms()).min(u64::from(limit_ms)).max(1) as u32);
    }
}

/// A worker's next job, if it may have one.
fn work() -> bool {
    let Some((seat, run)) = gate().start() else { return false };
    run(seat);
    let awaited = {
        let mut g = gate();
        g.jobs.finish(seat);
        g.busy -= 1;
        g.awaited == Some(seat)
    };
    if awaited {
        READ.post();
    }
    true
}

fn main() {
    let me = {
        let mut g = gate();
        g.numbered += 1;
        (g.numbered - 1) % MOST
    };
    // The frame pins the game's thread to one core, and what that thread starts inherits it
    if tex_workers::cpus().is_some_and(|c| !c.take()) {
        log::global_always("ModelCache: the kernel refused to unpin a model worker -- it shares the pinned main thread's core");
    }
    thread::name_this(NAMES[me]);
    loop {
        while work() {}
        if !gate().lie_down(me) {
            continue;
        }
        WAKES[me].wait(60_000);
        gate().asleep &= !(1 << me);
    }
}

#[cfg(test)]
mod tests;
