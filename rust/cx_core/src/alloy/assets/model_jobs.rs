//! The model reads on their way: queued, in a worker's hands, or read and not yet filed. One read per name, the ones the game
//! waits for first.
//!
//! **Seats:** a job is a number C# keeps the rest of the job under. The number is free again once [`ModelJobs::next_done`] gave
//! it out, or [`ModelJobs::cancel`] or [`ModelJobs::abandon`] dropped a job no worker has. A queue may still name a seat that
//! went that way: the entry's serial says so.
//! **Threads:** the caller has a lock around it.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Free,
    /// Nobody has it yet.
    Waits,
    Taken,
    Read,
}

struct Job {
    name: Vec<u8>,
    stage: Stage,
    serial: u32,
    /// What the world was when it was queued.
    world: u32,
    /// It is, or was, in the lane that goes first.
    urgent: bool,
    cancelled: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// To be filed, or refused when nothing came of it.
    File = 0,
    /// A reload took its name back.
    Cancelled = 1,
    /// It was read of a source, or for a module, that is gone.
    Stale = 2,
}

/// A job that came back.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done {
    pub seat: i32,
    pub verdict: Verdict,
    pub urgent: u8,
}

#[derive(Default)]
pub struct ModelJobs {
    jobs: Vec<Job>,
    free: Vec<i32>,
    /// By name, the job a request joins.
    flight: BTreeMap<Vec<u8>, i32>,
    first: VecDeque<(i32, u32)>,
    rest: VecDeque<(i32, u32)>,
    done: VecDeque<i32>,
    world: u32,
    read: i64,
}

impl ModelJobs {
    pub const fn new() -> Self {
        Self {
            jobs: Vec::new(),
            free: Vec::new(),
            flight: BTreeMap::new(),
            first: VecDeque::new(),
            rest: VecDeque::new(),
            done: VecDeque::new(),
            world: 0,
            read: 0,
        }
    }

    fn get(&self, seat: i32) -> Option<&Job> {
        self.jobs.get(usize::try_from(seat).ok()?).filter(|j| j.stage != Stage::Free)
    }

    /// A seat for a job that [`Self::queue`] is about to queue.
    pub fn rent(&mut self) -> i32 {
        self.free.pop().unwrap_or(self.jobs.len() as i32)
    }

    /// Queues the job of a seat that was just rented.
    pub fn queue(&mut self, seat: i32, name: &[u8], urgent: bool) {
        let Ok(at) = usize::try_from(seat) else { return };
        let serial = self.jobs.get(at).map_or(0, |j| j.serial.wrapping_add(1));
        let job = Job { name: name.to_vec(), stage: Stage::Waits, serial, world: self.world, urgent, cancelled: false };
        if at < self.jobs.len() {
            self.jobs[at] = job;
        } else if at == self.jobs.len() {
            self.jobs.push(job);
        } else {
            return;
        }
        self.flight.insert(name.to_vec(), seat);
        (if urgent { &mut self.first } else { &mut self.rest }).push_back((seat, serial));
    }

    /// The seat of the job that reads `name` already, if one does. An urgent request puts it among the first.
    pub fn join(&mut self, name: &[u8], urgent: bool) -> Option<i32> {
        let seat = *self.flight.get(name)?;
        let job = &mut self.jobs[seat as usize];
        if urgent && !job.urgent {
            job.urgent = true;
            if job.stage == Stage::Waits {
                self.first.push_back((seat, job.serial));
            }
        }
        Some(seat)
    }

    /// Is something queued? It may have been taken since.
    pub fn waits(&self) -> bool {
        !self.first.is_empty() || !self.rest.is_empty()
    }

    /// The next job, which is the caller's to read.
    pub fn take(&mut self) -> Option<i32> {
        while let Some((seat, serial)) = self.first.pop_front().or_else(|| self.rest.pop_front()) {
            let job = &mut self.jobs[seat as usize];
            if job.serial == serial && job.stage == Stage::Waits {
                job.stage = Stage::Taken;
                return Some(seat);
            }
        }
        None
    }

    /// The caller read what it took.
    pub fn finish(&mut self, seat: i32) {
        let Some(job) = self.jobs.get_mut(seat as usize).filter(|j| j.stage == Stage::Taken) else { return };
        job.stage = Stage::Read;
        self.done.push_back(seat);
        self.read += 1;
    }

    /// Jobs that were read and nobody asked for yet.
    pub fn finished(&self) -> usize {
        self.done.len()
    }

    /// Jobs read so far.
    pub fn read(&self) -> i64 {
        self.read
    }

    pub fn reset_read(&mut self) {
        self.read = 0;
    }

    /// Does this seat's job still wait to be read?
    pub fn unread(&self, seat: i32) -> bool {
        self.get(seat).is_some_and(|j| j.stage != Stage::Read)
    }

    /// Is the seat a job's?
    pub fn used(&self, seat: i32) -> bool {
        self.get(seat).is_some()
    }

    /// Seats that are a job's.
    pub fn seats(&self) -> usize {
        self.jobs.iter().filter(|j| j.stage != Stage::Free).count()
    }

    /// The next job that was read, in the order they were; its seat is free.
    pub fn next_done(&mut self) -> Option<Done> {
        let seat = self.done.pop_front()?;
        let job = &self.jobs[seat as usize];
        if self.flight.get(&job.name) == Some(&seat) {
            self.flight.remove(&job.name);
        }
        let verdict = match job {
            j if j.cancelled => Verdict::Cancelled,
            j if j.world != self.world => Verdict::Stale,
            _ => Verdict::File,
        };
        let urgent = u8::from(job.urgent);
        self.let_go(seat);
        Some(Done { seat, verdict, urgent })
    }

    fn let_go(&mut self, seat: i32) {
        let job = &mut self.jobs[seat as usize];
        job.stage = Stage::Free;
        job.name = Vec::new();
        self.free.push(seat);
    }

    /// The file behind `name` is another now: what is read of the old one is dropped. False when nothing was on its way.
    pub fn cancel(&mut self, name: &[u8]) -> bool {
        let flying = self.flight.remove(name);
        let mut any = flying.is_some();
        for seat in 0..self.jobs.len() as i32 {
            let job = &mut self.jobs[seat as usize];
            match job.stage {
                Stage::Free => {}
                // One of a world that is gone comes back stale.
                Stage::Taken => job.cancelled |= flying == Some(seat),
                Stage::Waits | Stage::Read if job.name == name => {
                    any = true;
                    self.done.retain(|&s| s != seat);
                    self.let_go(seat);
                }
                Stage::Waits | Stage::Read => {}
            }
        }
        any
    }

    /// The source or the module is another now: what waits is dropped, and what a worker has comes back stale.
    pub fn abandon(&mut self) {
        self.world = self.world.wrapping_add(1);
        self.flight.clear();
        self.first.clear();
        self.rest.clear();
        self.done.clear();
        for seat in 0..self.jobs.len() as i32 {
            if matches!(self.jobs[seat as usize].stage, Stage::Waits | Stage::Read) {
                self.let_go(seat);
            }
        }
    }

    /// Entries the two queues hold, taken jobs' among them.
    pub fn entries(&self) -> usize {
        self.first.len() + self.rest.len()
    }
}

#[cfg(test)]
mod tests;
