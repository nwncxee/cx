//! Timeline semaphores, recording slots, the frame hold and the WhenDone ledger.
//!
//! The pure parts are `cx_core::graphics::vk::sync` (`TimelineState`, `SlotLane`, the submit plans),
//! `frame_hold::FrameHold` and `when_done::WhenDoneBook`; this file binds them to semaphores and queues.
//!
//! WhenDone (invariant 9 in the crate docs): the shim hands opaque `u32` tokens in with a submit
//! ([`WhenDoneLedger::carry`]) or a stamp ([`WhenDoneLedger::at_stamp`]); each token comes back exactly once
//! through [`WhenDoneLedger::drain`], `ran = 1` when its lane's timeline passed the stamp, `ran = 0` when
//! the submit was refused or failed or the device was lost or closed. No callback runs inside Rust, so a
//! completion can never re-enter the backend mid-submit. The async lane's tokens complete on the async
//! timeline, as ran once it passes their stamp.
//!
//! Submits (the hooks `execute` calls): [`take_slot`] picks a recording slot, [`submit_graphics`],
//! [`submit_async`] and [`submit_transfer`] queue one command buffer. The timeline plan is committed only
//! after `vkQueueSubmit2` succeeded, so a failed submit leaves the counters, the slot and the acquire state as
//! they were. The caller then completes the list's
//! tokens with [`settle_tokens`].

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use ash::vk;
use core::fmt::Write;
use cx_core::graphics::vk::backend::vk_ticks_to_ms;
use cx_core::graphics::vk::frame_hold::FrameHold;
use cx_core::graphics::vk::sync::{SlotLane, TimelineState, ACQUIRE_OFF_TIMELINE, SLOT_ALLOC, SLOT_REUSE};
use cx_core::graphics::vk::when_done::{WhenDoneBook, TAKE_DONE, TAKE_WAITING};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};

use crate::backend::{Backend, Shared};
use crate::device::{interlude, pacer, slow};
use crate::device::stall::{self, SubmitNote};
use crate::error::{LineBuf, Outcome};
use crate::execute::record::SlotCmd;
use crate::types::WhenDoneDone;
use crate::Refusal;

/// A queue lane: each has its own timeline semaphore and completed value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lane {
    Graphics = 0,
    Async = 1,
    Transfer = 2,
}

impl Lane {
    /// Every lane, in index order.
    pub const ALL: [Lane; LANES] = [Lane::Graphics, Lane::Async, Lane::Transfer];

    /// The lane's index into per-lane arrays.
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Lanes.
pub const LANES: usize = 3;

/// How long one wait on a semaphore or an acquire may take before it is a stall.
pub const WAIT_TIMEOUT_NS: u64 = 2_000_000_000;

/// How many times in a row a wait on submitted work may run out [`WAIT_TIMEOUT_NS`] before it is refused: 10 s in
/// all. A shader compile, another program or a driver recovering can hold the GPU for seconds.
pub const WAIT_ROUNDS: u32 = 5;

/// `wait` until it answers anything but a timeout, or has timed out for all the rounds `stall` of `s` allows
/// ([`stall::StallCheck::rounds`]): its last answer, and how many times it timed out. `wait` is handed the timeouts
/// before it. A lost device ends it at once. Notes whether the GPU was given up on, for the next wait's rounds.
pub(crate) fn wait_rounds<S, T>(
    s: &mut S,
    stall: impl Fn(&mut S) -> &mut stall::StallCheck,
    mut wait: impl FnMut(&mut S, u32) -> Result<T, vk::Result>,
) -> (Result<T, vk::Result>, u32) {
    let rounds = stall(s).rounds();
    let mut timeouts = 0;
    loop {
        let r = wait(s, timeouts);
        let late = matches!(r, Err(vk::Result::TIMEOUT));
        timeouts += u32::from(late);
        if !late || timeouts >= rounds {
            stall(s).gave_up = late;
            return (r, timeouts);
        }
    }
}

/// Room reserved per WhenDone queue at open, so the per-frame path does not allocate in steady state.
pub const WHEN_DONE_RESERVE: usize = 256;

/// One token waiting for its lane's timeline to reach `stamp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub stamp: u64,
    pub token: u32,
}

/// The exactly-once WhenDone ledger. Every token is in exactly one place: a lane's `waiting` queue (stamps
/// non-decreasing per lane), or `done` (not yet drained), or already drained (gone). `book` counts the same
/// places and is moved with every queue (`cx_core::graphics::vk::when_done`), so each queue's length is
/// the book's count for it.
pub struct WhenDoneLedger {
    pub(crate) waiting: [VecDeque<Waiting>; LANES],
    pub(crate) done: VecDeque<WhenDoneDone>,
    pub(crate) book: WhenDoneBook,
}

/// A completion record for `token`.
#[inline]
fn completion(token: u32, ran: bool) -> WhenDoneDone {
    WhenDoneDone { token, ran: u8::from(ran), _pad: [0; 3] }
}

impl WhenDoneLedger {
    /// An empty ledger.
    pub const fn new() -> Self {
        Self {
            waiting: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
            done: VecDeque::new(),
            book: WhenDoneBook { taken: 0, delivered: 0, waiting: [0; LANES], done: 0, closed: false },
        }
    }

    /// Reserves room for `n` tokens per queue (open).
    pub fn reserve(&mut self, n: usize) {
        for q in &mut self.waiting {
            q.reserve(n.saturating_sub(q.len()));
        }
        self.done.reserve(n.saturating_sub(self.done.len()));
    }

    /// Enters one token on `lane` at `stamp`, in stamp order (a later stamp goes last in O(1)).
    fn enter(&mut self, lane: Lane, stamp: u64, token: u32) {
        match self.book.take(lane.index()) {
            TAKE_WAITING => {
                let q = &mut self.waiting[lane.index()];
                if q.back().is_none_or(|w| w.stamp <= stamp) {
                    q.push_back(Waiting { stamp, token });
                } else {
                    let at = q.partition_point(|w| w.stamp <= stamp);
                    q.insert(at, Waiting { stamp, token });
                }
            }
            TAKE_DONE => self.done.push_back(completion(token, false)),
            _ => {
                // TAKE_FULL: 2^60 tokens live, which no queue can hold; the token is still answered once.
                debug_assert!(false, "WhenDone book full");
                self.done.push_back(completion(token, false));
            }
        }
    }

    /// Binds `tokens` to the submit that signals `lane` at `stamp`. Precondition: `stamp` is at least every
    /// stamp already waiting on `lane` (a lower one is still placed in order).
    pub fn carry(&mut self, lane: Lane, stamp: u64, tokens: &[u32]) {
        for &t in tokens {
            self.enter(lane, stamp, t);
        }
    }

    /// As [`WhenDoneLedger::carry`] for one token; a stamp already passed completes it as
    /// ran at the next [`WhenDoneLedger::advance`].
    pub fn at_stamp(&mut self, lane: Lane, stamp: u64, token: u32) {
        self.enter(lane, stamp, token);
    }

    /// Completes `tokens` as never-ran (their submit was refused before it reached the queue).
    pub fn refuse(&mut self, tokens: &[u32]) {
        for &t in tokens {
            let _counted = self.book.refuse();
            debug_assert!(_counted, "WhenDone book full");
            self.done.push_back(completion(t, false));
        }
    }

    /// Moves every token on `lane` with `stamp <= completed` to `done` as ran.
    pub fn advance(&mut self, lane: Lane, completed: u64) {
        let q = &mut self.waiting[lane.index()];
        while let Some(w) = q.front().copied() {
            if w.stamp > completed {
                break;
            }
            q.pop_front();
            self.book.fire(lane.index());
            self.done.push_back(completion(w.token, true));
        }
    }

    /// Completes every waiting token as never-ran (device lost; close after a failed wait), oldest lane
    /// first, each lane in stamp order.
    pub fn refuse_all(&mut self) {
        let _moved = self.book.fail_all();
        for q in &mut self.waiting {
            while let Some(w) = q.pop_front() {
                self.done.push_back(completion(w.token, false));
            }
        }
    }

    /// Closes the ledger: every waiting token is done never-ran and every later one is done at once.
    pub fn close(&mut self) {
        self.refuse_all();
        let _ = self.book.close();
    }

    /// Moves completions into `out` oldest first; returns how many. Each completion is delivered once.
    pub fn drain(&mut self, out: &mut [WhenDoneDone]) -> usize {
        let n = out.len().min(self.done.len());
        for slot in out.iter_mut().take(n) {
            if let Some(d) = self.done.pop_front() {
                *slot = d;
            }
        }
        let _ = self.book.drain(n as u64);
        n
    }

    /// Tokens not yet drained (waiting + done).
    pub fn pending(&self) -> usize {
        self.waiting.iter().map(VecDeque::len).sum::<usize>() + self.done.len()
    }
}

impl Default for WhenDoneLedger {
    fn default() -> Self {
        Self::new()
    }
}

/// The binds' own timeline, made with the first of them: they are no submit of any lane, and nothing's lifetime waits
/// on them alone.
struct Binds {
    sem: vk::Semaphore,
    /// The last bind queued, and the last one seen done.
    sent: u64,
    done: u64,
}

/// Timeline and slot state with the semaphores behind it.
pub struct SyncState {
    pub(crate) timeline: TimelineState,
    /// Recording slots per [`Lane`]; slot `i` of a lane is `execute::record::Recorder::slots[lane][i]`.
    pub(crate) slots: [SlotLane; LANES],
    pub(crate) hold: FrameHold,
    /// The open frame's hold closes when the held list is submitted.
    pub(crate) rides_held: bool,
    /// Timeline semaphores per [`Lane`] (null when the lane does not exist).
    pub(crate) sems: [vk::Semaphore; LANES],
    /// The last value each lane's semaphore was read at (completed; the graphics one as the frame hold shows it).
    pub(crate) completed: [u64; LANES],
    /// The memory binds of growing buffers ([`bind_sparse`]).
    binds: Binds,
    pub(crate) ledger: WhenDoneLedger,
    /// FNV-1a hashes of the list names already said to be submitted mid-frame (logged once per name).
    pub(crate) mid_frame_said: Vec<u64>,
}

impl SyncState {
    /// No semaphores yet.
    pub fn new() -> Self {
        Self {
            timeline: TimelineState::new(),
            slots: [SlotLane::new(), SlotLane::new(), SlotLane::new()],
            hold: FrameHold::new(),
            rides_held: false,
            sems: [vk::Semaphore::null(); LANES],
            completed: [0; LANES],
            binds: Binds { sem: vk::Semaphore::null(), sent: 0, done: 0 },
            ledger: WhenDoneLedger::new(),
            mid_frame_said: Vec::new(),
        }
    }
}

impl Default for SyncState {
    fn default() -> Self {
        Self::new()
    }
}

/// The queue `lane` submits to: the graphics queue always, the async and transfer queues when the device has
/// them.
pub(crate) fn queue_of(sh: &Shared, lane: Lane) -> Option<crate::device::open::QueueRef> {
    match lane {
        Lane::Graphics => Some(sh.gpu.queues.graphics),
        Lane::Async => sh.gpu.queues.async_compute,
        Lane::Transfer => sh.gpu.queues.transfer,
    }
}

/// Signalled submits on `lane` so far.
pub(crate) fn submits(b: &Backend, lane: Lane) -> u64 {
    let t = &b.dev.sync.timeline;
    let v = match lane {
        Lane::Graphics => t.submits,
        Lane::Async => t.async_submits,
        Lane::Transfer => t.transfer_submits,
    };
    v.max(0) as u64
}

/// Has `lane`'s timeline passed `stamp` as last read (0 always has)? No Vulkan call.
pub(crate) fn passed(b: &Backend, lane: Lane, stamp: u64) -> bool {
    stamp <= b.dev.sync.completed[lane.index()]
}

/// Creates a timeline semaphore at 0.
pub(crate) fn make_timeline(sh: &Shared) -> Outcome<vk::Semaphore> {
    let mut ty = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE).initial_value(0);
    let ci = vk::SemaphoreCreateInfo::default().push_next(&mut ty);
    // SAFETY: `ci` and its chained `ty` live across the call; the device is open.
    unsafe { sh.gpu.device.create_semaphore(&ci, None) }.map_err(|_| Refusal::Driver)
}

/// Creates a binary semaphore.
pub(crate) fn make_binary(sh: &Shared) -> Outcome<vk::Semaphore> {
    let ci = vk::SemaphoreCreateInfo::default();
    // SAFETY: `ci` lives across the call; the device is open.
    unsafe { sh.gpu.device.create_semaphore(&ci, None) }.map_err(|_| Refusal::Driver)
}

/// The GPU still runs graphics work already submitted. Read off the semaphore itself: what [`refresh_lane`] answers
/// stands still while a frame is recorded.
pub(crate) fn graphics_busy(sh: &Shared, b: &Backend) -> bool {
    let sem = b.dev.sync.sems[Lane::Graphics.index()];
    // SAFETY: `sem` is a live timeline semaphore of this device (created at open, destroyed at close), asked only when made.
    sem != vk::Semaphore::null() && unsafe { sh.gpu.device.get_semaphore_counter_value(sem) }.is_ok_and(|v| v < submits(b, Lane::Graphics))
}

/// Reads `lane`'s semaphore and moves what it passed: the timeline's cached counter, the WhenDone tokens and
/// the retire queue. Returns the completed value (cached when the read failed or the lane has no semaphore).
/// The graphics value is the one the frame hold shows.
pub(crate) fn refresh_lane(sh: &Shared, b: &mut Backend, lane: Lane) -> u64 {
    let i = lane.index();
    let sem = b.dev.sync.sems[i];
    if sem == vk::Semaphore::null() || sh.is_lost() {
        return b.dev.sync.completed[i];
    }
    // SAFETY: `sem` is a live timeline semaphore of this device (created at open, destroyed at close).
    let read = unsafe { sh.gpu.device.get_semaphore_counter_value(sem) };
    let v = match read {
        Ok(v) => i64::try_from(v).unwrap_or(i64::MAX),
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            mark_lost(sh, b);
            return b.dev.sync.completed[i];
        }
        Err(r) => {
            b.faults.note(Refusal::Driver, format_args!("vkGetSemaphoreCounterValue returned {r:?}"));
            return b.dev.sync.completed[i];
        }
    };
    let s = &mut b.dev.sync;
    let c = match lane {
        Lane::Graphics => {
            let shown = s.hold.visible(v);
            s.timeline.note_completed(shown)
        }
        Lane::Async => s.timeline.note_async_completed(v),
        Lane::Transfer => s.timeline.note_transfer_completed(v),
    };
    let c = c.max(0) as u64;
    s.completed[i] = c;
    s.ledger.advance(lane, c);
    let res = &mut b.res;
    let _ = crate::resources::retire::retire(sh, &mut res.retire, &mut res.bindless, lane, c);
    if lane == Lane::Graphics {
        crate::resources::retire::bury(sh, b, c);
    }
    c
}

/// Reads every lane's semaphore, advances the ledger and the retire queues (`resources::retire::retire`).
/// Called at the top of each submit and by `exec_when_done_drain`. A device loss sets `Shared::lost` and
/// completes every token as never-ran.
pub(crate) fn refresh(sh: &Shared, b: &mut Backend) {
    if sh.is_lost() {
        b.dev.sync.ledger.refuse_all();
        return;
    }
    for lane in Lane::ALL {
        refresh_lane(sh, b, lane);
    }
}

/// Waits until `lane`'s timeline reaches `value`: returns at once when the cached or a
/// fresh reading covers it, else `vkWaitSemaphores` for [`stall::StallCheck::rounds`] times [`WAIT_TIMEOUT_NS`]; the time
/// waited counts as GPU wait. The first timeout says the stall report, the last refuses; a device loss marks the
/// device lost and refuses at once. Waiting again is safe for every caller: the value belongs to a submit already on
/// its queue, the wait changes nothing, and all that a caller holds meanwhile (a slot, a staging block, a scratch
/// buffer) is held because that submit still runs.
pub(crate) fn wait_lane(sh: &Shared, b: &mut Backend, lane: Lane, value: u64) -> Outcome<()> {
    if value == 0 || passed(b, lane, value) {
        return Ok(());
    }
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let sem = b.dev.sync.sems[lane.index()];
    if sem == vk::Semaphore::null() {
        return Ok(());
    }
    // The graphics reading the frame hold shows can sit below the semaphore's own: wait the semaphore itself.
    let t0 = monotonic_ticks();
    let sems = [sem];
    let values = [value];
    let wi = vk::SemaphoreWaitInfo::default().semaphores(&sems).values(&values);
    let (r, timeouts) = wait_rounds(b, |b| &mut b.dev.stall, |b, timeouts| {
        if timeouts == 1 {
            stall::say_waiting(sh, b, lane, value);
        }
        // SAFETY: `wi` points at the two one-element arrays above, alive across the call; `sem` is live.
        unsafe { sh.gpu.device.wait_semaphores(&wi, WAIT_TIMEOUT_NS) }
    });
    let waited = vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency());
    b.dev.timing.wait.gpu += waited;
    refresh_lane(sh, b, lane);
    match r {
        Ok(()) => {
            if timeouts > 0 {
                stall::say_over(b, waited);
            }
            Ok(())
        }
        // a stuck GPU: said when its first wait ran out
        Err(vk::Result::TIMEOUT) => Err(b.faults.note(
            Refusal::Driver,
            format_args!("the {lane:?} timeline did not reach {value} within {waited:.0} ms"),
        )),
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            mark_lost(sh, b);
            Err(Refusal::DeviceLost)
        }
        Err(e) => Err(b.faults.note(Refusal::Driver, format_args!("vkWaitSemaphores returned {e:?}"))),
    }
}

/// Waits for graphics value `value`, queueing the held list first when the value is past every submit made.
pub(crate) fn wait_for(sh: &Shared, b: &mut Backend, value: u64) -> Outcome<()> {
    if value > submits(b, Lane::Graphics) {
        crate::execute::record::submit_held(sh, b, None)?;
    }
    wait_lane(sh, b, Lane::Graphics, value)
}

/// Waits until everything submitted has completed: the held list is queued, then each
/// lane's last submit is waited (waiting only the graphics lane would leave async and transfer WhenDone
/// work pending after it).
pub(crate) fn wait_submitted(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    crate::execute::record::submit_held(sh, b, None)?;
    for lane in Lane::ALL {
        let v = submits(b, lane);
        if let Err(e) = wait_lane(sh, b, lane, v) {
            if e == Refusal::DeviceLost {
                return Err(e);
            }
            return Err(b.faults.note(e, format_args!("WaitSubmitted: the GPU did not finish ({lane:?} value {v})")));
        }
    }
    Ok(())
}

/// Waits for everything in flight and moves every completion into the ledger.
pub(crate) fn finish_in_flight(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    wait_submitted(sh, b)?;
    refresh(sh, b);
    Ok(())
}

/// The graphics timeline value a resource freed now can be reused after.
pub(crate) fn free_stamp(b: &Backend) -> u64 {
    b.dev.sync.timeline.next_free_stamp().max(0) as u64
}

/// Opens a frame (`FrameHold::open`).
pub(crate) fn frame_begin(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let s = &mut b.dev.sync;
    s.hold.open(s.timeline.submits);
    s.rides_held = false;
    Ok(())
}

/// Closes a frame: a submitted frame whose list is held for the present keeps its
/// hold until that submit ([`held_submitted`]); otherwise the hold closes at the last submit, or is
/// abandoned when `submitted` is false.
pub(crate) fn frame_end(sh: &Shared, b: &mut Backend, submitted: bool) -> Outcome<()> {
    let _ = sh;
    if submitted && b.exec.record.holds() {
        b.dev.sync.rides_held = true;
        return Ok(());
    }
    let end = if submitted { b.dev.sync.timeline.submits } else { -1 };
    close_frame_hold(b, end);
    Ok(())
}

/// Closes the open frame hold at `end` (negative: abandoned).
pub(crate) fn close_frame_hold(b: &mut Backend, end: i64) {
    let s = &mut b.dev.sync;
    s.hold.close(end);
    s.rides_held = false;
}

/// The held list was queued (`ran`) or dropped: a frame hold riding it closes at its submit.
/// `execute` calls this after submitting the held list.
pub(crate) fn held_submitted(b: &mut Backend, ran: bool) {
    if b.dev.sync.rides_held {
        let end = if ran { b.dev.sync.timeline.submits } else { -1 };
        close_frame_hold(b, end);
    }
}

/// Is the loading-screen hold on (kept by the tally)? Not the frame hold.
pub(crate) fn under_hold(b: &Backend) -> bool {
    b.dev.tally.under_hold
}

/// Logs once per list name that `name` was submitted while the frame was still being recorded.
/// `execute` calls it for a graphics submit while [`FrameHold::is_open`]. The frame's own list, held for the present,
/// goes out under the hold that rides it, and is not one.
pub(crate) fn note_mid_frame_submit(b: &mut Backend, name: &str) {
    if !b.dev.sync.hold.is_open() || b.dev.sync.rides_held {
        return;
    }
    let h = cx_core::graphics::vk::backend::vk_fnv1a_64_trim_nul(name.as_bytes()).hash;
    if b.dev.sync.mid_frame_said.contains(&h) {
        return;
    }
    b.dev.sync.mid_frame_said.push(h);
    let mut l = LineBuf::new();
    let _ = write!(
        l,
        "VkBackend: list {name} was submitted while the frame was still being recorded -- what the frame destroyed before it waits for the frame's own submit (logged once per list)"
    );
    cx_host::runtime::log::global_always(l.as_str());
}

/// Marks the device lost: sets `Shared::lost`, completes every waiting token as never-ran, and records the
/// fault report (`device::fault::capture`). Idempotent.
pub(crate) fn mark_lost(sh: &Shared, b: &mut Backend) {
    let first = !sh.lost.swap(true, core::sync::atomic::Ordering::AcqRel);
    b.dev.sync.ledger.refuse_all();
    if first {
        crate::device::fault::capture(sh, b, true);
    }
}

/// For [`crate::backend::Device::close`]: the pacer and the interlude end, `vkDeviceWaitIdle` (skipped once lost), then a final
/// [`refresh`]; tokens still waiting afterwards are completed as never-ran and the ledger closes.
pub(crate) fn wait_idle_for_close(sh: &Shared, b: &mut Backend) {
    pacer::stop(b);
    interlude::stop(sh, b);
    if !sh.is_lost() {
        // SAFETY: the device is open; no other thread records or submits (workers have left, the pacer and the interlude have ended).
        match unsafe { sh.gpu.device.device_wait_idle() } {
            Ok(()) => {}
            Err(vk::Result::ERROR_DEVICE_LOST) => mark_lost(sh, b),
            Err(r) => {
                b.faults.note(Refusal::Driver, format_args!("vkDeviceWaitIdle returned {r:?} at close"));
            }
        }
        // A frame still holding the graphics counter would keep its tokens from running: release it.
        while b.dev.sync.hold.is_open() {
            close_frame_hold(b, -1);
        }
        refresh(sh, b);
    }
    let rec = &mut b.exec.record;
    refuse_held(&mut b.dev.sync.ledger, &mut rec.held, &mut rec.held_tokens);
    b.dev.sync.ledger.close();
}

/// A list still held for a present that never came will not be submitted: its tokens, which the hold reported
/// taken, complete as never-ran, and the list goes so no later close answers them twice.
fn refuse_held(ledger: &mut WhenDoneLedger, held: &mut Vec<u8>, tokens: &mut Vec<u32>) {
    ledger.refuse(tokens);
    tokens.clear();
    held.clear();
}

/// Tokens never drained (for destroy's log).
pub(crate) fn undrained(b: &Backend) -> u32 {
    u32::try_from(b.dev.sync.ledger.pending()).unwrap_or(u32::MAX)
}

/// The list's WhenDone `tokens` after its submit: carried on `lane` at the stamp the submit signalled when it
/// reached the queue, else completed never-ran (the async lane is carried on its own
/// timeline). `execute` calls this once per submit, refused or not.
pub(crate) fn settle_tokens(b: &mut Backend, lane: Lane, submitted: Outcome<u64>, tokens: &[u32]) {
    match submitted {
        Ok(stamp) => b.dev.sync.ledger.carry(lane, stamp, tokens),
        Err(_) => b.dev.sync.ledger.refuse(tokens),
    }
}

/// Starts recording on `lane`: returns whether the submit goes beside the
/// unjoined async work (`beside_asked` and possible).
pub(crate) fn begin_recording(b: &mut Backend, lane: Lane, beside_asked: bool) -> bool {
    b.dev.sync.timeline.begin_recording(lane == Lane::Async, beside_asked)
}

/// Ends recording (submitted or not).
pub(crate) fn end_recording(b: &mut Backend) {
    b.dev.sync.timeline.end_recording_flags();
}

/// A recording slot on `lane`: the least recently submitted finished slot, else a new one
/// (its command pool and buffer made here and appended to `execute::record::Recorder::slots`), else the oldest
/// waited out. Returns the slot's index and command objects; the caller resets the pool before recording.
pub(crate) fn take_slot(sh: &Shared, b: &mut Backend, lane: Lane) -> Outcome<(usize, SlotCmd)> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let Some(q) = queue_of(sh, lane) else {
        return Err(b.faults.note(Refusal::Unsupported, format_args!("no {lane:?} queue to record for")));
    };
    let li = lane.index();
    let completed = refresh_lane(sh, b, lane) as i64;
    let pick = b.dev.sync.slots[li].pick_slot(completed);
    let idx = pick.idx as usize;
    if pick.kind == SLOT_REUSE {
        return b.exec.record.slots[li].get(idx).copied().map(|s| (idx, s)).ok_or(Refusal::Stale);
    }
    if pick.kind == SLOT_ALLOC {
        debug_assert_eq!(b.exec.record.slots[li].len(), b.dev.sync.slots[li].len);
        let pci = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(q.family);
        // SAFETY: `pci` lives across the call; the device is open.
        let pool = match unsafe { sh.gpu.device.create_command_pool(&pci, None) } {
            Ok(p) => p,
            Err(r) => {
                return Err(b.faults.note(Refusal::Driver, format_args!("a recording slot's command buffer was refused ({r:?})")))
            }
        };
        let ai = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: `ai` names the pool just made; cold (a slot is made at most `MAX_SLOTS` times per lane).
        let cmd = match unsafe { sh.gpu.device.allocate_command_buffers(&ai) } {
            Ok(v) if !v.is_empty() => v[0],
            other => {
                // SAFETY: the pool was just made and holds nothing in use.
                unsafe { sh.gpu.device.destroy_command_pool(pool, None) };
                let r = other.err().unwrap_or(vk::Result::ERROR_UNKNOWN);
                return Err(b.faults.note(Refusal::Driver, format_args!("a recording slot's command buffer was refused ({r:?})")));
            }
        };
        let slot = SlotCmd { pool, cmd };
        b.exec.record.slots[li].push(slot);
        let at = b.dev.sync.slots[li].push_slot();
        return Ok((at, slot));
    }
    // SLOT_WAIT: every slot is in flight; wait the oldest.
    let waited = wait_lane(sh, b, lane, pick.wait_value.max(0) as u64);
    match waited {
        Ok(()) => b.exec.record.slots[li].get(idx).copied().map(|s| (idx, s)).ok_or(Refusal::Stale),
        Err(Refusal::DeviceLost) => Err(b.faults.note(
            Refusal::DeviceLost,
            format_args!("the device was LOST running an earlier submit -- a GPU fault in a recorded pass"),
        )),
        Err(e) => Err(b.faults.note(
            e,
            format_args!("no recording slot came free ({e:?}) -- a semaphore never signalled, or the GPU is stuck"),
        )),
    }
}

/// One graphics-queue submit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GraphicsSubmit<'a> {
    /// The command buffer (null: a submit that only waits and signals).
    pub cmd: vk::CommandBuffer,
    /// The recording slot `cmd` came from ([`take_slot`]); marked busy until the submit's value passes.
    pub slot: Option<usize>,
    /// A binary semaphore to wait at the acquire stages (the window image's acquire), or null.
    pub wait: vk::Semaphore,
    /// `wait` is the pending acquire: once queued the acquire slot is waited by this submit.
    pub waits_acquire: bool,
    /// A binary semaphore to signal (the window image's ready semaphore), or null.
    pub signal: vk::Semaphore,
    /// Signals the graphics timeline (every submit but an unused acquire's).
    pub counted: bool,
    /// Asked to go beside the unjoined async work rather than join it.
    pub beside_asked: bool,
    /// The list's name, for the stall note and the failure line.
    pub name: &'a str,
}

impl<'a> GraphicsSubmit<'a> {
    /// A counted submit of `cmd` from `slot` with no binary semaphores.
    pub const fn plain(cmd: vk::CommandBuffer, slot: Option<usize>, name: &'a str) -> Self {
        Self {
            cmd,
            slot,
            wait: vk::Semaphore::null(),
            waits_acquire: false,
            signal: vk::Semaphore::null(),
            counted: true,
            beside_asked: false,
            name,
        }
    }
}

/// The pipeline stages that wait a window image's acquire.
const ACQUIRE_STAGES: vk::PipelineStageFlags2 =
    vk::PipelineStageFlags2::from_raw(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT.as_raw() | vk::PipelineStageFlags2::ALL_TRANSFER.as_raw());

/// Maps a failed submit's result: a device loss marks the device lost; anything else is a logged driver
/// refusal.
fn submit_failed(sh: &Shared, b: &mut Backend, r: vk::Result, queue: &str, name: &str) -> Refusal {
    if r == vk::Result::ERROR_DEVICE_LOST {
        mark_lost(sh, b);
        return b.faults.note(Refusal::DeviceLost, format_args!("vkQueueSubmit2 on the {queue} queue lost the device ({name})"));
    }
    b.faults.note(Refusal::Driver, format_args!("vkQueueSubmit2 on the {queue} queue returned {r:?} ({name})"))
}

/// Queues `binds`, which give `buffer` memory; every submit on any lane from here on waits for them. The caller keeps
/// the memory until the buffer is destroyed. A failure binds nothing.
pub(crate) fn bind_sparse(sh: &Shared, b: &mut Backend, buffer: vk::Buffer, binds: &[vk::SparseMemoryBind]) -> Outcome<()> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    if b.dev.sync.binds.sem == vk::Semaphore::null() {
        b.dev.sync.binds.sem = match make_timeline(sh) {
            Ok(s) => s,
            Err(e) => return Err(b.faults.note(e, format_args!("vkCreateSemaphore refused the memory binds' timeline"))),
        };
        crate::device::labels::name_object(sh, b.dev.sync.binds.sem, "memory binds timeline");
    }
    let value = b.dev.sync.binds.sent + 1;
    let (signals, values) = ([b.dev.sync.binds.sem], [value]);
    let buffers = [vk::SparseBufferMemoryBindInfo::default().buffer(buffer).binds(binds)];
    let mut timeline = vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&values);
    let info = vk::BindSparseInfo::default().buffer_binds(&buffers).signal_semaphores(&signals).push_next(&mut timeline);
    let r = {
        let _one = sh.graphics.lock();
        // SAFETY: every array `info` points at lives across the call; the buffer, its memory and the semaphore are
        // live; the graphics family binds sparse memory (`probe::growing_most`); the lock makes this the queue's only
        // caller.
        unsafe { sh.gpu.device.queue_bind_sparse(sh.gpu.queues.graphics.queue, core::slice::from_ref(&info), vk::Fence::null()) }
    };
    match r {
        Ok(()) => {
            b.dev.sync.binds.sent = value;
            Ok(())
        }
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            mark_lost(sh, b);
            Err(b.faults.note(Refusal::DeviceLost, format_args!("vkQueueBindSparse lost the device")))
        }
        Err(r) => Err(b.faults.note(Refusal::Driver, format_args!("vkQueueBindSparse returned {r:?}"))),
    }
}

/// The wait a submit makes for the last memory bind; `None` once that is done. No Vulkan call when none is under way.
fn bind_wait(sh: &Shared, b: &mut Backend) -> Option<vk::SemaphoreSubmitInfo<'static>> {
    let k = &mut b.dev.sync.binds;
    if k.done == k.sent {
        return None;
    }
    // SAFETY: `sem` is a live timeline semaphore of this device: a bind was sent.
    if let Ok(v) = unsafe { sh.gpu.device.get_semaphore_counter_value(k.sem) } {
        k.done = v.min(k.sent);
    }
    (k.done != k.sent).then(|| {
        vk::SemaphoreSubmitInfo::default().semaphore(k.sem).value(k.sent).stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
    })
}

/// Queues one graphics submit: waits the acquire, the unjoined async work and the shipped
/// transfer join as planned, signals the graphics timeline when counted and `signal` when set. The plan, the
/// slot and the acquire are committed only after `vkQueueSubmit2` succeeded; a failure changes none of them,
/// so the caller rolls back only its own recording state. Returns the stamp the submit signals (the current
/// submits when not counted).
pub(crate) fn submit_graphics(sh: &Shared, b: &mut Backend, s: &GraphicsSubmit<'_>) -> Outcome<u64> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let has_cb = s.cmd != vk::CommandBuffer::null();
    let before = b.dev.sync.timeline.submits;
    let plan = b.dev.sync.timeline.plan_graphics_submit(has_cb, s.counted, s.beside_asked);
    let sems = b.dev.sync.sems;
    let mut waits: ArrayVec<vk::SemaphoreSubmitInfo<'static>, 4> = ArrayVec::new();
    waits.extend(bind_wait(sh, b));
    if s.wait != vk::Semaphore::null() {
        waits.push(vk::SemaphoreSubmitInfo::default().semaphore(s.wait).stage_mask(ACQUIRE_STAGES));
    }
    if plan.join_async != 0 && sems[Lane::Async.index()] != vk::Semaphore::null() {
        waits.push(
            vk::SemaphoreSubmitInfo::default()
                .semaphore(sems[Lane::Async.index()])
                .value(plan.join_async as u64)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
        );
    }
    if plan.join_transfer != 0 && sems[Lane::Transfer.index()] != vk::Semaphore::null() {
        waits.push(
            vk::SemaphoreSubmitInfo::default()
                .semaphore(sems[Lane::Transfer.index()])
                .value(plan.join_transfer as u64)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
        );
    }
    let mut signals: ArrayVec<vk::SemaphoreSubmitInfo<'static>, 2> = ArrayVec::new();
    if plan.signal_value != 0 {
        signals.push(
            vk::SemaphoreSubmitInfo::default()
                .semaphore(sems[Lane::Graphics.index()])
                .value(plan.signal_value as u64)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
        );
    }
    if s.signal != vk::Semaphore::null() {
        signals.push(vk::SemaphoreSubmitInfo::default().semaphore(s.signal).stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS));
    }
    let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(s.cmd)];
    let mut info = vk::SubmitInfo2::default().wait_semaphore_infos(&waits).signal_semaphore_infos(&signals);
    if has_cb {
        info = info.command_buffer_infos(&cmds);
    }
    let present_id = if s.counted && has_cb { crate::device::latency::submit_present_id(b) } else { 0 };
    let mut lat = vk::LatencySubmissionPresentIdNV::default().present_id(present_id);
    if present_id != 0 {
        info = info.push_next(&mut lat);
    }
    let queue = sh.gpu.queues.graphics.queue;
    let asked = monotonic_ticks();
    let (r, since) = {
        let _one = sh.graphics.lock();
        let since = monotonic_ticks();
        // SAFETY: every array `info` points at (waits, signals, cmds, the chained `lat`) lives across the call;
        // the semaphores and the command buffer are live; the lock makes this the queue's only caller.
        (unsafe { sh.gpu.device.queue_submit2(queue, core::slice::from_ref(&info), vk::Fence::null()) }, since)
    };
    slow::note_submit(b, asked, since);
    if let Err(r) = r {
        if let Some(i) = s.slot {
            // The slot's timestamps were never written: its next begin must not read them.
            crate::device::timing::submit_failed(b, i);
        }
        return Err(submit_failed(sh, b, r, "graphics", s.name));
    }
    let t = &mut b.dev.sync.timeline;
    t.commit_graphics_submit(plan);
    if s.waits_acquire {
        t.note_acquire_waited();
    }
    let after = t.submits;
    // An uncounted submit's slot is free once the next counted one passes (queue order).
    let busy_until = if plan.signal_value != 0 { plan.signal_value } else { after + 1 };
    if let Some(i) = s.slot {
        b.dev.sync.slots[Lane::Graphics.index()].mark_done(i, busy_until);
    }
    stall::note_submit(
        b,
        SubmitNote::new(plan.signal_value, before, s.wait != vk::Semaphore::null(), plan.join_async, plan.join_transfer, s.name),
    );
    Ok(after.max(0) as u64)
}

/// Queues one async-compute submit: waits the graphics timeline at the submits made so far
/// and signals the async timeline. Committed only after success. Returns the async stamp.
pub(crate) fn submit_async(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, slot: Option<usize>, name: &str) -> Outcome<u64> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let Some(q) = sh.gpu.queues.async_compute else {
        return Err(b.faults.note(Refusal::Unsupported, format_args!("list {name} asked for the async queue, which this device lacks")));
    };
    let plan = b.dev.sync.timeline.plan_async_submit();
    let sems = b.dev.sync.sems;
    let mut waits: ArrayVec<vk::SemaphoreSubmitInfo<'static>, 2> = ArrayVec::new();
    waits.extend(bind_wait(sh, b));
    if plan.wait_graphics > 0 {
        waits.push(
            vk::SemaphoreSubmitInfo::default()
                .semaphore(sems[Lane::Graphics.index()])
                .value(plan.wait_graphics as u64)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
        );
    }
    let signals = [vk::SemaphoreSubmitInfo::default()
        .semaphore(sems[Lane::Async.index()])
        .value(plan.signal_async as u64)
        .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
    let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
    let info = vk::SubmitInfo2::default().wait_semaphore_infos(&waits).command_buffer_infos(&cmds).signal_semaphore_infos(&signals);
    // SAFETY: the arrays `info` points at live across the call; the semaphores and `cmd` are live.
    let r = unsafe { sh.gpu.device.queue_submit2(q.queue, core::slice::from_ref(&info), vk::Fence::null()) };
    if let Err(r) = r {
        return Err(submit_failed(sh, b, r, "async", name));
    }
    let v = b.dev.sync.timeline.commit_async_submit();
    if let Some(i) = slot {
        b.dev.sync.slots[Lane::Async.index()].mark_done(i, v);
    }
    Ok(v.max(0) as u64)
}

/// Queues one transfer submit: signals
/// the transfer timeline; a joined one is waited by the next graphics submit that records commands. Committed
/// only after success. Returns the transfer stamp.
pub(crate) fn submit_transfer(
    sh: &Shared,
    b: &mut Backend,
    cmd: vk::CommandBuffer,
    slot: Option<usize>,
    joined: bool,
    name: &str,
) -> Outcome<u64> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let Some(q) = sh.gpu.queues.transfer else {
        return Err(b.faults.note(Refusal::Unsupported, format_args!("list {name} asked for the transfer queue, which this device lacks")));
    };
    let value = b.dev.sync.timeline.plan_transfer_submit();
    let signals = [vk::SemaphoreSubmitInfo::default()
        .semaphore(b.dev.sync.sems[Lane::Transfer.index()])
        .value(value as u64)
        .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
    let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
    let waits: ArrayVec<vk::SemaphoreSubmitInfo<'static>, 1> = bind_wait(sh, b).into_iter().collect();
    let info = vk::SubmitInfo2::default().wait_semaphore_infos(&waits).command_buffer_infos(&cmds).signal_semaphore_infos(&signals);
    // SAFETY: the arrays `info` points at live across the call; the semaphores and `cmd` are live.
    let r = unsafe { sh.gpu.device.queue_submit2(q.queue, core::slice::from_ref(&info), vk::Fence::null()) };
    if let Err(r) = r {
        return Err(submit_failed(sh, b, r, "transfer", name));
    }
    let t = &mut b.dev.sync.timeline;
    let v = if joined { t.commit_transfer_submit() } else { t.commit_async_transfer_submit() };
    if let Some(i) = slot {
        b.dev.sync.slots[Lane::Transfer.index()].mark_done(i, v);
    }
    Ok(v.max(0) as u64)
}

/// `vkQueueWaitIdle` on the graphics queue, timed as GPU wait; a device loss marks the device lost.
pub(crate) fn queue_idle(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let t0 = monotonic_ticks();
    let r = {
        let _one = sh.graphics.lock();
        // SAFETY: the graphics queue is live, and the lock makes this its only caller.
        unsafe { sh.gpu.device.queue_wait_idle(sh.gpu.queues.graphics.queue) }
    };
    b.dev.timing.wait.gpu += vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency());
    match r {
        Ok(()) => {
            refresh(sh, b);
            Ok(())
        }
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            mark_lost(sh, b);
            Err(Refusal::DeviceLost)
        }
        Err(e) => Err(b.faults.note(Refusal::Driver, format_args!("vkQueueWaitIdle returned {e:?}"))),
    }
}

/// Waits the frame [`cx_core::graphics::vk::sync::FRAMES_IN_FLIGHT`] back.
pub(crate) fn wait_frame(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let v = b.dev.sync.timeline.wait_frame_value().max(0) as u64;
    wait_for(sh, b, v)
}

/// Ends the frame: the timeline's frame counter, VMA's frame index, the alias groups' frame
/// end and the residency move-back check.
pub(crate) fn end_frame(sh: &Shared, b: &mut Backend) {
    let frames = b.dev.sync.timeline.end_frame();
    sh.gpu.vma.set_frame_index(frames as u32);
    crate::resources::alias::end_frame(sh, b);
    let _ = crate::resources::residency::move_back_check(sh, b);
}

/// Makes the acquire ring's next semaphore free to acquire with: an unused acquire's
/// semaphore is waited out by idling the queue, a used one by the graphics value that waited it. Returns the
/// ring slot.
pub(crate) fn acquire_free(sh: &Shared, b: &mut Backend) -> Outcome<usize> {
    let (slot, waited_by) = b.dev.sync.timeline.next_acquire_slot();
    if waited_by == ACQUIRE_OFF_TIMELINE {
        queue_idle(sh, b)?;
    } else if waited_by > 0 {
        wait_lane(sh, b, Lane::Graphics, waited_by as u64)?;
    }
    b.dev.sync.timeline.clear_acquire_waited(slot);
    Ok(slot)
}

/// The pending acquire's semaphore (acquired and not yet waited by a submit), or null.
pub(crate) fn acquire_wait(b: &Backend) -> vk::Semaphore {
    let t = &b.dev.sync.timeline;
    if !t.acquire_pending {
        return vk::Semaphore::null();
    }
    b.dev.swap.acquire_sems.get(t.acquire_slot).copied().unwrap_or(vk::Semaphore::null())
}

/// Waits out an acquire no submit used: an off-timeline submit that only waits its
/// semaphore, so the semaphore can be acquired with again.
pub(crate) fn unacquire(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let sem = acquire_wait(b);
    let before = AcquireMark::of(&b.dev.sync.timeline);
    if !b.dev.sync.timeline.begin_unacquire() || sem == vk::Semaphore::null() {
        return Ok(());
    }
    let s = GraphicsSubmit {
        wait: sem,
        counted: false,
        ..GraphicsSubmit::plain(vk::CommandBuffer::null(), None, "unused acquire")
    };
    match submit_graphics(sh, b, &s) {
        Ok(_) => Ok(()),
        Err(e) => {
            // Nothing waited the semaphore: it is still signalled, so the acquire stays pending and a later call
            // waits it out before the ring hands it to an acquire again.
            before.restore(&mut b.dev.sync.timeline);
            Err(if e == Refusal::DeviceLost { e } else { b.faults.note(e, format_args!("the unused acquire could not be waited out")) })
        }
    }
}

/// An acquire is pending: its semaphore was signalled by an acquire and no submit has waited it yet.
pub(crate) fn acquire_pending(b: &Backend) -> bool {
    b.dev.sync.timeline.acquire_pending
}

/// The pending acquire as the timeline holds it, taken before [`unacquire`] plans its wait so a submit that never
/// reached the queue leaves the timeline as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AcquireMark {
    slot: usize,
    pending: bool,
    waited_by: i64,
}

impl AcquireMark {
    fn of(t: &TimelineState) -> Self {
        Self { slot: t.acquire_slot, pending: t.acquire_pending, waited_by: t.acquire_waited_by[t.acquire_slot] }
    }

    fn restore(self, t: &mut TimelineState) {
        t.acquire_slot = self.slot;
        t.acquire_pending = self.pending;
        t.acquire_waited_by[self.slot] = self.waited_by;
    }
}

/// Destroys the timeline semaphores and every recording slot's command pool (close; idempotent). The
/// slots are `execute`'s objects; whichever close runs first frees them and empties the lists.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend) {
    for lane in 0..LANES {
        for s in b.exec.record.slots[lane].drain(..) {
            // SAFETY: the device is idle (close waited it); destroying the pool frees its command buffer.
            unsafe { sh.gpu.device.destroy_command_pool(s.pool, None) };
        }
        b.dev.sync.slots[lane] = SlotLane::new();
        let sem = core::mem::replace(&mut b.dev.sync.sems[lane], vk::Semaphore::null());
        if sem != vk::Semaphore::null() {
            // SAFETY: the device is idle; nothing waits or signals `sem` any more.
            unsafe { sh.gpu.device.destroy_semaphore(sem, None) };
        }
    }
    let binds = core::mem::replace(&mut b.dev.sync.binds, Binds { sem: vk::Semaphore::null(), sent: 0, done: 0 });
    if binds.sem != vk::Semaphore::null() {
        // SAFETY: as the lanes' semaphores.
        unsafe { sh.gpu.device.destroy_semaphore(binds.sem, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: hand-written answers of a semaphore, and how often it may be asked: five times, once while the GPU is
    /// given up on, and five again after a wait that ended.
    #[test]
    fn a_wait_that_times_out_is_asked_again_up_to_its_rounds() {
        let mut st = stall::StallCheck::new();
        let mut ask = |answers: &[Result<(), vk::Result>]| {
            let mut seen = Vec::new();
            let (r, timeouts) = wait_rounds(&mut st, |st| st, |_, before| {
                seen.push(before);
                answers[before as usize]
            });
            (r, timeouts, seen)
        };
        let (late, lost) = (Err(vk::Result::TIMEOUT), Err(vk::Result::ERROR_DEVICE_LOST));
        assert_eq!(ask(&[Ok(())]), (Ok(()), 0, alloc::vec![0]), "a wait that ends in time is asked once");
        assert_eq!(ask(&[late, late, Ok(())]), (Ok(()), 2, alloc::vec![0, 1, 2]), "a stall that ends is no refusal");
        assert_eq!(ask(&[late, lost, Ok(())]), (lost, 1, alloc::vec![0, 1]), "a lost device is not waited for");
        assert_eq!(ask(&[late; 9]), (late, 5, alloc::vec![0, 1, 2, 3, 4]), "one that does not end is refused after its rounds");
        assert_eq!(ask(&[late; 9]), (late, 1, alloc::vec![0]), "a stuck GPU costs its rounds once, not at every wait after");
        assert_eq!(ask(&[Ok(())]), (Ok(()), 0, alloc::vec![0]), "it answers again");
        assert_eq!(ask(&[late; 9]), (late, 5, alloc::vec![0, 1, 2, 3, 4]), "and the next stall is waited out in full");
        assert_eq!(WAIT_TIMEOUT_NS * u64::from(WAIT_ROUNDS), 10_000_000_000);
    }

    fn drain_all(l: &mut WhenDoneLedger) -> Vec<(u32, u8)> {
        let mut out = [WhenDoneDone { token: 0, ran: 0, _pad: [0; 3] }; 4];
        let mut got = Vec::new();
        loop {
            let n = l.drain(&mut out);
            if n == 0 {
                break;
            }
            got.extend(out[..n].iter().map(|d| (d.token, d.ran)));
        }
        got
    }

    fn book_matches(l: &WhenDoneLedger) -> bool {
        (0..LANES).all(|i| l.book.waiting[i] as usize == l.waiting[i].len())
            && l.book.done as usize == l.done.len()
            && l.book.live() as usize == l.pending()
            && l.book.taken == l.book.delivered + l.book.live()
    }

    #[test]
    fn a_list_held_at_close_answers_its_tokens_once_as_never_ran() {
        let mut l = WhenDoneLedger::new();
        l.reserve(8);
        l.carry(Lane::Graphics, 5, &[1]);
        let (mut held, mut tokens) = (Vec::from([0u8; 16]), Vec::from([7u32, 8]));
        refuse_held(&mut l, &mut held, &mut tokens);
        assert!(held.is_empty() && tokens.is_empty());
        refuse_held(&mut l, &mut held, &mut tokens);
        l.close();
        assert!(book_matches(&l));
        assert_eq!(drain_all(&mut l), [(7, 0), (8, 0), (1, 0)]);
        assert_eq!(l.pending(), 0);
    }

    #[test]
    fn a_failed_unacquire_leaves_the_acquire_pending() {
        let mut t = TimelineState::new();
        t.note_acquired(1);
        let before = AcquireMark::of(&t);
        assert!(t.begin_unacquire());
        assert!(!t.acquire_pending);
        assert_eq!(t.acquire_waited_by[1], ACQUIRE_OFF_TIMELINE);
        // the submit never reached the queue: the semaphore is still signalled and still owed a wait
        before.restore(&mut t);
        assert!(t.acquire_pending);
        assert_eq!((t.acquire_slot, t.acquire_waited_by[1]), (1, 0));
        assert_eq!(AcquireMark::of(&t), before);
        assert!(t.begin_unacquire(), "the next call plans the wait again");
    }

    #[test]
    fn carried_tokens_run_when_their_lane_passes() {
        let mut l = WhenDoneLedger::new();
        l.reserve(8);
        l.carry(Lane::Graphics, 3, &[1, 2]);
        l.carry(Lane::Async, 1, &[3]);
        assert!(book_matches(&l));
        l.advance(Lane::Graphics, 2);
        assert_eq!(l.pending(), 3);
        l.advance(Lane::Async, 1);
        assert_eq!(drain_all(&mut l), [(3, 1)]);
        l.advance(Lane::Graphics, 3);
        assert_eq!(drain_all(&mut l), [(1, 1), (2, 1)]);
        assert_eq!(l.pending(), 0);
        assert!(book_matches(&l));
    }

    #[test]
    fn at_stamp_keeps_stamp_order() {
        let mut l = WhenDoneLedger::new();
        l.carry(Lane::Graphics, 10, &[1]);
        l.at_stamp(Lane::Graphics, 4, 2);
        l.at_stamp(Lane::Graphics, 10, 3);
        let stamps: Vec<u64> = l.waiting[0].iter().map(|w| w.stamp).collect();
        assert_eq!(stamps, [4, 10, 10]);
        l.advance(Lane::Graphics, 5);
        assert_eq!(drain_all(&mut l), [(2, 1)]);
        assert!(book_matches(&l));
    }

    #[test]
    fn refused_and_lost_tokens_never_ran_once() {
        let mut l = WhenDoneLedger::new();
        l.refuse(&[7]);
        l.carry(Lane::Transfer, 2, &[8]);
        l.carry(Lane::Graphics, 1, &[9]);
        l.refuse_all();
        assert!(book_matches(&l));
        let got = drain_all(&mut l);
        assert_eq!(got, [(7, 0), (9, 0), (8, 0)]);
        l.advance(Lane::Graphics, 100);
        assert!(drain_all(&mut l).is_empty());
        assert!(book_matches(&l));
    }

    #[test]
    fn closed_ledger_answers_late_tokens_at_once() {
        let mut l = WhenDoneLedger::new();
        l.carry(Lane::Graphics, 5, &[1]);
        l.close();
        l.carry(Lane::Async, 1, &[2]);
        l.at_stamp(Lane::Graphics, 1, 3);
        assert_eq!(l.waiting.iter().map(VecDeque::len).sum::<usize>(), 0);
        assert_eq!(drain_all(&mut l), [(1, 0), (2, 0), (3, 0)]);
        assert!(book_matches(&l));
    }

    #[test]
    fn settle_tokens_carries_or_refuses() {
        let mut l = WhenDoneLedger::new();
        // The Backend-free half of settle_tokens: the two arms it takes.
        let ok: Outcome<u64> = Ok(4);
        let failed: Outcome<u64> = Err(Refusal::Driver);
        match ok {
            Ok(s) => l.carry(Lane::Graphics, s, &[1]),
            Err(_) => l.refuse(&[1]),
        }
        match failed {
            Ok(s) => l.carry(Lane::Graphics, s, &[2]),
            Err(_) => l.refuse(&[2]),
        }
        assert_eq!(drain_all(&mut l), [(2, 0)]);
        l.advance(Lane::Graphics, 4);
        assert_eq!(drain_all(&mut l), [(1, 1)]);
    }

    #[test]
    fn drain_respects_a_short_out() {
        let mut l = WhenDoneLedger::new();
        l.refuse(&[1, 2, 3]);
        let mut out = [WhenDoneDone { token: 0, ran: 9, _pad: [0; 3] }; 2];
        assert_eq!(l.drain(&mut out), 2);
        assert_eq!((out[0].token, out[1].token), (1, 2));
        assert_eq!(l.pending(), 1);
        assert!(book_matches(&l));
        assert_eq!(l.drain(&mut []), 0);
    }
}
