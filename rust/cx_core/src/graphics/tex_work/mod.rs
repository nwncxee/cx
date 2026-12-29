//! The texture registry's work on its way: loads queued for the decode workers and back from them, slots waiting for a
//! place among them, uploads the device is still moving, and results waiting for the game thread to file.
//!
//! Three lanes: what a visible panel wants, a first small pass over every new texture, and the whole images. Each entry
//! names the slot with its generation and the image revision it was made for, so whoever takes it can tell a former
//! tenant's from the present one's.
//!
//! One thread at a time is in here: the gate the workers wait at is its owner's (`cx_host`'s `tex_workers`), and so is waking
//! them. Nothing here waits, calls out or touches the device.

#[cfg(test)]
mod tests;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Whole-image loads under way at once. Past it a slot waits, and is offered again when one is done.
pub const MAX_PENDING: i32 = 128;

const MIB: i64 = 1 << 20;

/// Which lane a job goes through, both ways.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Urgent,
    /// A first pass, which leaves a preview unless the whole image is as small. Not bounded by [`MAX_PENDING`]: what it
    /// holds is a few KB each.
    Fast,
    Full,
}

pub const LANES: [Lane; 3] = [Lane::Urgent, Lane::Fast, Lane::Full];

/// A job in a queue.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ticket {
    /// What its upload costs.
    pub bytes: i64,
    /// What its buffers hold in memory until then.
    pub queue_bytes: i64,
    pub id: u32,
    pub revision: u32,
    /// The caller's number for the job itself.
    pub job: i32,
    /// Which device the job was offered under, by count. Filled in at the offer.
    pub device: u32,
    pub lane: Lane,
}

/// What an upload came to. `note` is the caller's number for the words that go with it, or -1.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Landed {
    pub handle: u64,
    pub bytes: i64,
    pub id: u32,
    pub revision: u32,
    /// The image, or 0 for one that failed.
    pub name: u32,
    pub note: i32,
    pub plt_layers: u16,
    pub coverage: u8,
    pub holes: u8,
    pub graded: u8,
    pub env_map: u8,
    pub preview: u8,
    pub failed: u8,
    /// Asking again may help, and the registry asks again by itself.
    /// What kind of failure, as `tex_slots::Failure` numbers it.
    pub failure: u8,
}

/// An upload the device has not finished, and what it will have come to.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Moving {
    pub result: Landed,
    pub mean: [f32; 3],
    pub mean_ok: i32,
}

/// The next decoded job of a lane.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Ready {
    pub bytes: i64,
    /// The device's transfer lane has to have room for it first.
    pub ask_room: i32,
}

/// One entry of any queue, for a check to read.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Seen {
    pub id: u32,
    pub revision: u32,
    /// The image of a result, the tag of an upload under way.
    pub name: u32,
    /// 1 failed, 2 preview.
    pub what: u32,
}

/// What the lanes add up to, for a check to read.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Flow {
    pub out_bytes: [i64; 3],
    pub pending: [i32; 3],
    pub yielded: [i32; 3],
}

/// What one drain may spend on a lane.
struct Allowance {
    uploads: i32,
    bytes: i64,
}

const fn allowance(lane: Lane, hold: bool) -> Allowance {
    let (uploads, mib) = match (lane, hold) {
        (Lane::Urgent | Lane::Fast, true) => (256, 128),
        (Lane::Full, true) => (64, 128),
        // A panel settles in one frame without waiting behind a burst of map tiles.
        (Lane::Urgent, false) => (32, 12),
        // Previews are tiny, but a small texture decoded whole on this lane is not.
        (Lane::Fast, false) => (64, 12),
        // Well inside the staging budget, so an upload never has to wait for staging.
        (Lane::Full, false) => (32, 12),
    };
    Allowance { uploads, bytes: mib * MIB }
}

const fn total_allowance(hold: bool) -> i64 {
    if hold { 256 * MIB } else { 16 * MIB }
}

/// Decoded bytes a lane may hold before the workers leave it alone, so they do not fill memory ahead of the device.
const fn decoded_cap(lane: Lane, hold: bool) -> i64 {
    match (lane, hold) {
        (Lane::Urgent, _) => i64::MAX,
        (Lane::Fast, true) => 256 * MIB,
        (Lane::Fast, false) => 64 * MIB,
        (Lane::Full, true) => 128 * MIB,
        (Lane::Full, false) => 32 * MIB,
    }
}

/// The entries `first` names before the rest, both in the order they had.
fn ahead<T>(q: &mut VecDeque<T>, first: impl Fn(&T) -> bool) {
    q.make_contiguous().sort_by_key(|t| !first(t));
}

struct Queues {
    todo: VecDeque<Ticket>,
    done: VecDeque<Ticket>,
    /// Jobs between their offer and their upload, in a queue or in a worker's hands.
    pending: i32,
    /// The bytes `done` holds.
    out_bytes: i64,
    /// The last drain left the lane for the others' sake. It does so once in a row.
    yielded: bool,
}

/// One drain's spending.
#[derive(Default)]
struct Drain {
    hold: bool,
    transfers: bool,
    start: i64,
    budget: i64,
    total: i64,
    taken: i32,
    lanes: [(i32, i64); 3],
}

pub struct TexWork {
    lanes: [Queues; 3],
    /// Slots that found no place in the full lane.
    waiting: VecDeque<(u32, u32)>,
    landed: VecDeque<Landed>,
    /// Results the game thread took to file, since the start.
    filed: i64,
    /// Slots whose handle was made anew: a record staged while it had none drew black.
    reminted: VecDeque<u32>,
    /// Uploads under way, each in a place of its own; one that is done leaves its place to the next.
    moving: Vec<Option<(u32, Moving)>>,
    moving_free: Vec<usize>,
    last_tag: u32,
    /// Devices lost so far.
    device: u32,
    /// Notes of results nobody will file, and jobs nobody will upload.
    dropped: Vec<i32>,
    dropped_jobs: Vec<i32>,
    drain: Drain,
}

impl Default for TexWork {
    fn default() -> Self {
        Self::new()
    }
}

impl Queues {
    const fn new() -> Self {
        Self { todo: VecDeque::new(), done: VecDeque::new(), pending: 0, out_bytes: 0, yielded: false }
    }
}

impl TexWork {
    pub const fn new() -> Self {
        Self {
            lanes: [const { Queues::new() }; 3],
            waiting: VecDeque::new(),
            landed: VecDeque::new(),
            filed: 0,
            reminted: VecDeque::new(),
            moving: Vec::new(),
            moving_free: Vec::new(),
            last_tag: 0,
            device: 0,
            dropped: Vec::new(),
            dropped_jobs: Vec::new(),
            drain: Drain { hold: false, transfers: false, start: 0, budget: 0, total: 0, taken: 0, lanes: [(0, 0); 3] },
        }
    }

    // ---- the game thread's side ----

    /// May another whole image load?
    pub fn room(&self) -> bool {
        self.lanes[Lane::Full as usize].pending < MAX_PENDING
    }

    pub fn wait(&mut self, id: u32, revision: u32) {
        self.waiting.push_back((id, revision));
    }

    /// The slot that waited longest, once there is room.
    pub fn next_waiting(&mut self) -> Option<u32> {
        if self.room() { self.waiting.pop_front().map(|(id, _)| id) } else { None }
    }

    pub fn offer(&mut self, ticket: Ticket) {
        let lane = &mut self.lanes[ticket.lane as usize];
        lane.pending += 1;
        lane.todo.push_back(Ticket { device: self.device, ..ticket });
    }

    pub fn next_landed(&mut self) -> Option<Landed> {
        let next = self.landed.pop_front();
        self.filed += i64::from(next.is_some());
        next
    }

    /// Results taken by [`next_landed`](Self::next_landed) so far, failures too: it grows for as long as textures arrive.
    pub fn filed(&self) -> i64 {
        self.filed
    }

    /// The whole images of `ids` go ahead of the others, in the lane and among the slots that wait for a place in it. Each
    /// group keeps the order it had.
    pub fn prefer(&mut self, ids: &[u32]) {
        if ids.is_empty() {
            return;
        }
        let mut wanted: Vec<u32> = ids.into();
        wanted.sort_unstable();
        ahead(&mut self.waiting, |&(id, _)| wanted.binary_search(&id).is_ok());
        ahead(&mut self.lanes[Lane::Full as usize].todo, |t| wanted.binary_search(&t.id).is_ok());
    }

    pub fn next_reminted(&mut self) -> Option<u32> {
        self.reminted.pop_front()
    }

    /// Textures on their way in.
    pub fn in_flight(&self) -> i32 {
        self.lanes.iter().map(|l| l.pending).sum::<i32>() + self.waiting.len() as i32
            + self.moving_len()
    }

    /// Those that keep a loading screen up, with the results still to be filed.
    pub fn fast_in_flight(&self) -> i32 {
        self.lanes[Lane::Fast as usize].pending
            + self.lanes[Lane::Urgent as usize].pending
            + self.landed.len() as i32
            + self.moving_len()
    }

    // ---- the workers' side ----

    /// The next job a worker may start. A world lane with enough decoded already is left alone.
    pub fn start(&mut self, hold: bool) -> Option<Ticket> {
        let lane = self.startable(hold)?;
        self.lanes[lane as usize].todo.pop_front()
    }

    /// The lane [`start`](Self::start) would take from.
    pub fn startable(&self, hold: bool) -> Option<Lane> {
        let may = |l: &Queues, cap| !l.todo.is_empty() && l.out_bytes < cap;
        LANES.into_iter().find(|&l| may(&self.lanes[l as usize], decoded_cap(l, hold)))
    }

    /// The job is decoded, and waits for the drain. False when the device it was offered under is gone: its slot was
    /// queued again, and the job is the caller's to let go of.
    pub fn hand_back(&mut self, ticket: Ticket) -> bool {
        if ticket.device != self.device {
            return false;
        }
        let lane = &mut self.lanes[ticket.lane as usize];
        lane.out_bytes += ticket.queue_bytes;
        lane.done.push_back(ticket);
        true
    }

    // ---- the drain ----

    /// A drain starts at `start` and may take `budget` of the same clock. With `transfers` the world lanes go to the
    /// device's transfer lane.
    pub fn begin_drain(&mut self, hold: bool, transfers: bool, start: i64, budget: i64) {
        self.drain = Drain { hold, transfers, start, budget: if hold { i64::MAX } else { budget }, ..Drain::default() };
    }

    /// The lane's next job, if this drain can still take one. [`take`](Self::take) takes it: a worker in between only
    /// adds behind it.
    pub fn ready(&mut self, lane: Lane, now: i64) -> Option<Ready> {
        let (d, moving) = (&self.drain, self.moving_len() > 0);
        let (n, bytes) = d.lanes[lane as usize];
        let may = allowance(lane, d.hold);
        if n >= may.uploads || bytes >= may.bytes || d.total >= total_allowance(d.hold) || n > 0 && now - d.start >= d.budget {
            return None;
        }
        let q = &mut self.lanes[lane as usize];
        let Some(first) = q.done.front() else {
            q.yielded = false;
            return None;
        };
        let ask = d.transfers && lane != Lane::Urgent && (n > 0 || moving);
        Some(Ready { bytes: first.bytes, ask_room: i32::from(ask) })
    }

    /// Takes the job [`ready`](Self::ready) told of. A world lane passes once when the lanes before it spent the drain,
    /// but not twice in a row, and never with nothing else uploaded.
    pub fn take(&mut self, lane: Lane, now: i64) -> Option<Ticket> {
        let (d, q) = (&mut self.drain, &mut self.lanes[lane as usize]);
        let bytes = q.done.front()?.bytes;
        let first = d.lanes[lane as usize].0 == 0;
        let spent = now - d.start >= d.budget || bytes > total_allowance(d.hold) - d.total;
        if lane != Lane::Urgent && !d.hold && !(first && q.yielded) && d.taken > 0 && spent {
            q.yielded |= first;
            return None;
        }
        q.yielded = false;
        let ticket = q.done.pop_front()?;
        q.pending -= 1;
        q.out_bytes = (q.out_bytes - ticket.queue_bytes).max(0);
        d.lanes[lane as usize].0 += 1;
        d.lanes[lane as usize].1 += ticket.bytes;
        d.total += ticket.bytes;
        d.taken += 1;
        Some(ticket)
    }

    pub fn publish(&mut self, landed: Landed) {
        self.landed.push_back(landed);
    }

    pub fn remint(&mut self, id: u32) {
        self.reminted.push_back(id);
    }

    // ---- what the device is moving ----

    fn moving_len(&self) -> i32 {
        (self.moving.len() - self.moving_free.len()) as i32
    }

    /// A number for the next upload, never 0.
    pub fn next_tag(&mut self) -> u32 {
        self.last_tag = self.last_tag.wrapping_add(1).max(1);
        self.last_tag
    }

    pub fn moves(&mut self, tag: u32, moving: Moving) {
        match self.moving_free.pop() {
            Some(at) => self.moving[at] = Some((tag, moving)),
            None => self.moving.push(Some((tag, moving))),
        }
    }

    pub fn moved(&mut self, tag: u32) -> Option<Moving> {
        let at = self.moving.iter().position(|m| matches!(m, Some((t, _)) if *t == tag))?;
        self.moving_free.push(at);
        self.moving[at].take().map(|(_, m)| m)
    }

    /// The device that was moving them is gone.
    pub fn drop_moving(&mut self) {
        self.dropped.extend(self.moving.drain(..).flatten().map(|(_, m)| m.result.note).filter(|&n| n >= 0));
        self.moving_free.clear();
    }

    /// As above, with everything else that is queued: the caller queues every slot in use again, so an old entry would
    /// only load it twice. A result names an image of the lost device under a revision its slot still has, and filing it
    /// would leave the slot resident on a dead image with its reload called off.
    pub fn device_lost(&mut self) {
        self.device = self.device.wrapping_add(1);
        for lane in &mut self.lanes {
            self.dropped_jobs.extend(lane.todo.drain(..).chain(lane.done.drain(..)).map(|t| t.job));
            *lane = Queues::new();
        }
        self.waiting.clear();
        self.reminted.clear();
        self.drop_moving();
        self.dropped.extend(self.landed.drain(..).map(|l| l.note).filter(|&n| n >= 0));
    }

    /// A note whose result was dropped, for the caller to let go of.
    pub fn next_dropped(&mut self) -> Option<i32> {
        self.dropped.pop()
    }

    /// A job that was dropped, likewise.
    pub fn next_dropped_job(&mut self) -> Option<i32> {
        self.dropped_jobs.pop()
    }

    // ---- for a check ----

    /// The queues by number: to do and done of each lane, moving, waiting, landed, reminted.
    pub fn listed(&self, which: usize, each: &mut dyn FnMut(Seen)) {
        let ticket = |t: &Ticket| Seen { id: t.id, revision: t.revision, ..Seen::default() };
        let landed = |l: &Landed| Seen {
            id: l.id,
            revision: l.revision,
            name: l.name,
            what: if l.failed != 0 { 1 } else { u32::from(l.preview) * 2 },
        };
        match which {
            0..=2 => self.lanes[which].todo.iter().map(ticket).for_each(each),
            3..=5 => self.lanes[which - 3].done.iter().map(ticket).for_each(each),
            6 => self.moving.iter().flatten().map(|(tag, m)| Seen { name: *tag, ..landed(&m.result) }).for_each(each),
            7 => self.waiting.iter().map(|&(id, revision)| Seen { id, revision, ..Seen::default() }).for_each(each),
            8 => self.landed.iter().map(landed).for_each(each),
            9 => self.reminted.iter().map(|&id| Seen { id, ..Seen::default() }).for_each(each),
            _ => {}
        }
    }

    pub fn flow(&self) -> Flow {
        let mut f = Flow::default();
        for (k, l) in self.lanes.iter().enumerate() {
            f.out_bytes[k] = l.out_bytes;
            f.pending[k] = l.pending;
            f.yielded[k] = i32::from(l.yielded);
        }
        f
    }
}
