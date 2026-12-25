//! The threads that read models and the gate they wait at: the reads on their way ([`ModelJobs`]) and up to [`MOST`] threads
//! that take a job, have C# read and parse it, and hand it back. They also give back the memory of the models nobody holds any
//! more ([`Blocks`]), which costs more than a frame has: when no job waits, and a few blocks behind each job while many do.
//!
//! **Threads:** the game's queues, files and, for a model it needs now, waits, for so long and no longer; the workers,
//! `cx-model-0` on, start and hand back; any thread says that a block died. They are detached and live as
//! long as the process. **Lock:** the gate is held for one step of the queues, never over a job, a wait, a call into C# or the
//! end of a block.

use cx_core::alloy::assets::model_jobs::ModelJobs;

use super::model_blocks::{Block, Blocks};
use crate::platform::clock;
use crate::platform::thread::{self, OsMutex, OsMutexGuard, Wake};
use crate::runtime::log;
use crate::services::alloy::tex_workers;

/// Threads there may be.
pub const MOST: usize = 6;
/// Bytes of dead blocks that may wait for as long as jobs do.
const BACKLOG: usize = 32 << 20;
/// Blocks a worker gives back behind a job while more than [`BACKLOG`] waits: more than a job makes.
const BEHIND: usize = 8;
/// A frame's worker that is out for this long has hung.
const HUNG_MS: u64 = 5_000;

const NAMES: [&[u8]; MOST] = [b"cx-model-0\0", b"cx-model-1\0", b"cx-model-2\0", b"cx-model-3\0", b"cx-model-4\0", b"cx-model-5\0"];

/// Reads and parses the job of that seat, which only C# can. It may not unwind.
pub type Run = extern "C" fn(i32);

/// What the gate guards.
pub struct Gate {
    pub jobs: ModelJobs,
    pub blocks: Blocks,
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
    hung: Hung,
}

/// A thread the game waits for that does not come back: nothing is given back until it does, which the log says once.
struct Hung {
    /// The first of the edges since the last quiet one, in ms.
    since: Option<u64>,
    told: bool,
}

/// What there is to say of it, with the bytes that wait.
#[derive(Debug, PartialEq)]
enum Say {
    Hangs(usize),
    GoesOn(usize),
}

impl Hung {
    const NOT: Self = Self { since: None, told: false };

    fn edge(&mut self, quiet: bool, blocks: &Blocks, now: u64) -> Option<Say> {
        if quiet {
            self.since = None;
            return core::mem::take(&mut self.told).then(|| Say::GoesOn(blocks.held()));
        }
        let since = *self.since.get_or_insert(now);
        if self.told || now.saturating_sub(since) < HUNG_MS || blocks.held() == 0 {
            return None;
        }
        self.told = true;
        Some(Say::Hangs(blocks.held()))
    }
}

impl Say {
    fn log(&self) {
        let mb = |bytes: usize| bytes as f64 / 1e6;
        log::global_always(&match *self {
            Self::Hangs(bytes) => alloc::format!(
                "ModelCache: a stage worker hangs -- the memory of models nobody needs any more is not given back until it goes on, {:.1} MB so far",
                mb(bytes)
            ),
            Self::GoesOn(bytes) => {
                alloc::format!("ModelCache: the stage worker goes on -- the memory of models nobody needs any more is given back again, {:.1} MB of it now", mb(bytes))
            }
        });
    }
}

static GATE: OsMutex<Gate> = OsMutex::new(Gate {
    jobs: ModelJobs::new(),
    blocks: Blocks::new(),
    by_hand: false,
    awaited: None,
    run: None,
    threads: 0,
    numbered: 0,
    busy: 0,
    asleep: 0,
    hung: Hung::NOT,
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
    /// looked, or a block let go of, is one nobody was woken for.
    fn lie_down(&mut self, me: usize) -> bool {
        let idle = (self.resting() || !self.jobs.waits()) && !self.blocks.waits();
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

// ---- the memory of models nobody holds any more ----

/// THE GAME'S THREAD, once a frame before it reads a model. `quiet`: no thread it waits for is at work, so nobody reads the
/// blocks that are dead by now, and the workers may give them back. Returns the bytes given back since the last call. Where no
/// worker runs, this thread, which reads the models there too, gives them back itself.
pub fn frame_edge(quiet: bool) -> i64 {
    edge(quiet, clock::monotonic_ms())
}

fn edge(quiet: bool, now: u64) -> i64 {
    let (gone, alone, who, say) = {
        let mut guard = gate();
        let g = &mut *guard;
        let say = g.hung.edge(quiet, &g.blocks, now);
        if quiet {
            g.blocks.let_go();
        }
        let who = if g.blocks.waits() { g.rouse(false) } else { 0 };
        (g.blocks.gone(), g.threads == 0, who, say)
    };
    wake(who);
    if let Some(say) = say {
        say.log();
    }
    while alone && give_back() {}
    gone
}

/// Gives one block back on the calling thread. False when none waits.
fn give_back() -> bool {
    let Some(block) = gate().blocks.take() else { return false };
    let bytes = block.bytes();
    drop(block);
    gate().blocks.given(bytes);
    true
}

/// Gives back what waits, on the calling thread. False when a worker has a block in hand still.
pub fn settle() -> bool {
    while give_back() {}
    gate().blocks.settled()
}

/// The process ends: no thread gives a block back from here on but the one it has in hand.
pub fn end() {
    gate().blocks.end();
}

/// Behind a job: the backlog stays bounded though the jobs never end.
fn catch_up() {
    for _ in 0..BEHIND {
        if gate().blocks.waiting() <= BACKLOG || !give_back() {
            return;
        }
    }
}

/// Nobody holds this block any more.
pub fn dead(block: Block) {
    gate().blocks.dead(block);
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
        while work() {
            catch_up();
        }
        if give_back() {
            continue;
        }
        if !gate().lie_down(me) {
            continue;
        }
        WAKES[me].wait(60_000);
        gate().asleep &= !(1 << me);
    }
}

#[cfg(test)]
mod tests;
