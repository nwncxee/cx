//! The decode workers and the gate they wait at: the texture registry's work on its way ([`TexWork`]), the numbers of the
//! jobs C# keeps, and up to [`MOST`] threads that take a job, have it read and decoded, and hand it back.
//!
//! **Threads:** the game's queues and drains; the workers, `cx-tex` and `cx-tex-1` on, start and hand back. They are
//! detached and live as long as the process: nothing waits for one, so none can hold the game or its exit up. **Lock:** the
//! gate is held for one step of the queues, never over a job, a wait, a call into C# or the device. A caller may hold the
//! registry's own lock when it takes the gate, never the other way round.

use alloc::vec::Vec;

use cx_core::alloy::assets::nwsync::nwsync_effective_bg_cap;
use cx_core::graphics::tex_work::{TexWork, Ticket};

use crate::platform::thread::{self, Cpus, OsMutex, OsMutexGuard, Wake};
use crate::runtime::log;

/// Threads there may be.
pub const MOST: usize = 8;

const NAMES: [&[u8]; MOST] = [
    b"cx-tex\0", b"cx-tex-1\0", b"cx-tex-2\0", b"cx-tex-3\0", b"cx-tex-4\0", b"cx-tex-5\0", b"cx-tex-6\0", b"cx-tex-7\0",
];

/// What does a job, which only C# can: the game's resources are read there. Neither may unwind.
#[derive(Clone, Copy)]
pub struct Hands {
    /// Reads and decodes the ticket's job, and writes what it came to into the ticket.
    pub run: extern "C" fn(*mut Ticket),
    /// Lets go of a job nobody will upload.
    pub drop: extern "C" fn(i32),
}

/// What the gate guards.
pub struct Gate {
    pub work: TexWork,
    /// Loading screen rules apply, as the game last said.
    hold: bool,
    /// A check plays the workers itself, and no thread starts a job.
    by_hand: bool,
    hands: Option<Hands>,
    threads: usize,
    /// Workers that have taken their number.
    numbered: usize,
    /// What the game's thread could run on before the frame pins it to one, which its children inherit. None where the OS
    /// names none.
    cpus: Option<Cpus>,
    /// The workers that wait, a bit each.
    asleep: u32,
    /// Job numbers handed out so far, and the ones nothing holds.
    seats: i32,
    free: Vec<i32>,
}

static GATE: OsMutex<Gate> = OsMutex::new(Gate {
    work: TexWork::new(),
    hold: false,
    by_hand: false,
    hands: None,
    threads: 0,
    numbered: 0,
    cpus: None,
    asleep: 0,
    seats: 0,
    free: Vec::new(),
});
static WAKES: [Wake; MOST] = [const { Wake::new() }; MOST];

impl Gate {
    /// The workers of `asleep` that are to wake, no longer counted as waiting.
    fn rouse(&mut self, all: bool) -> u32 {
        let who = if all { self.asleep } else { self.asleep & self.asleep.wrapping_neg() };
        self.asleep &= !who;
        who
    }

    /// How many may read the NWSync store at once. Never all of them: a file of its own waits for no turn.
    fn readers(&self) -> usize {
        let most = nwsync_effective_bg_cap(0, self.hold || self.work.loading()) as usize;
        most.min(self.threads.saturating_sub(1)).max(1)
    }

    fn startable(&self) -> bool {
        !self.by_hand && self.work.startable(self.hold, self.readers()).is_some()
    }

    fn start(&mut self) -> Option<(Ticket, Hands)> {
        let (hands, readers) = (self.hands.filter(|_| !self.by_hand)?, self.readers());
        Some((self.work.start(self.hold, readers)?, hands))
    }

    /// Worker `me` is about to wait, and is to be woken from here on. False when it has no need to: a job queued since it last
    /// looked is one nobody was woken for.
    fn lie_down(&mut self, me: usize) -> bool {
        let idle = !self.startable();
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

/// Queues a job, and wakes a worker for it.
pub fn offer(ticket: Ticket, hold: bool) {
    let who = {
        let mut g = gate();
        g.hold = hold;
        g.work.offer(ticket);
        g.rouse(false)
    };
    wake(who);
}

/// A drain begins: the rules it goes by are the workers' too. Where the OS gave no thread at all it does a job itself first, so
/// that textures still come.
pub fn begin_drain(hold: bool, transfers: bool, start: i64, budget: i64) {
    let alone = {
        let g = gate();
        g.hands.is_some() && g.threads == 0
    };
    if alone {
        step();
    }
    let mut g = gate();
    g.hold = hold;
    g.work.begin_drain(hold, transfers, start, budget);
}

/// The job is through with the store: a worker may start on the next one that reads it.
pub fn has_read(job: i32) {
    let who = {
        let mut g = gate();
        g.work.has_read(job);
        if g.startable() { g.rouse(false) } else { 0 }
    };
    wake(who);
}

/// The game starts to load an area, or has loaded it: more may read the store from here on, so all that wait look again.
pub fn area_loads(starts: bool) {
    let who = {
        let mut g = gate();
        g.work.area_loads(starts);
        g.rouse(true)
    };
    wake(who);
}

/// Wakes every worker that waits: there may be room again for what they decode.
pub fn wake_all() {
    let who = gate().rouse(true);
    wake(who);
}

/// The script of a check takes the workers' place, or gives it back.
pub fn by_hand(on: bool) {
    gate().by_hand = on;
    if !on {
        wake_all();
    }
}

/// A number for a job: one nothing holds, else the next.
pub fn rent() -> i32 {
    let mut g = gate();
    let g = &mut *g;
    g.free.pop().unwrap_or_else(|| {
        g.seats += 1;
        // Room for every number there is, so giving one back never allocates.
        g.free.reserve(g.seats as usize);
        g.seats - 1
    })
}

pub fn give_back(seat: i32) {
    gate().free.push(seat);
}

/// Numbers that are out.
pub fn rented() -> i32 {
    let g = gate();
    g.seats - g.free.len() as i32
}

/// Keeps the calling thread's CPUs for the workers: the extender's start calls it, before the frame pins that thread.
pub fn attach() {
    let here = Cpus::here();
    gate().cpus = here;
}

/// What [`attach`] kept, for the other threads the pinned one starts.
pub fn cpus() -> Option<Cpus> {
    gate().cpus
}

/// Starts up to `n` workers, once a process: how many there are now.
pub fn start(n: usize, hands: Hands) -> usize {
    {
        let mut g = gate();
        if g.hands.replace(hands).is_some() {
            return g.threads;
        }
    }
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

/// Does the next job on the calling thread. False when there is none it may start.
pub fn step() -> bool {
    let Some((mut ticket, hands)) = gate().start() else { return false };
    let job = ticket.job;
    (hands.run)(&mut ticket);
    if !gate().work.hand_back(ticket) {
        (hands.drop)(job);
    }
    true
}

fn main() {
    let (me, cpus) = {
        let mut g = gate();
        g.numbered += 1;
        ((g.numbered - 1) % MOST, g.cpus)
    };
    if cpus.is_some_and(|c| !c.take()) {
        log::global_always("TexRegistry: the kernel refused to unpin a decode worker -- it shares the pinned main thread's core");
    }
    thread::name_this(NAMES[me]);
    thread::prio_lower();
    loop {
        while step() {}
        if !gate().lie_down(me) {
            continue;
        }
        WAKES[me].wait(60_000);
        gate().asleep &= !(1 << me);
    }
}

#[cfg(test)]
mod tests;
