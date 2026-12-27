//! Verus-verified Vulkan 3-queue timeline synchronization, submit coordination,
//! acquire semaphore ring, recording-slot selection, and queue-family pickers
//! (`managed/Graphics/Vulkan/VkBackend.Sync.cs`, `VkBackend.Async.cs`, `VkBackend.Transfer.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAMES_IN_FLIGHT: usize = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SLOTS: usize = 16;

/// Acquire semaphores: a frame acquires up to two window images (a generated frame's and its own), so the frames in
/// flight hold two each and one more is always free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACQUIRE_RING: usize = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACQUIRE_OFF_TIMELINE: i64 = i64::MAX;

/// Safe ceiling for monotone timeline counters (leaves room for `submits + 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TIMELINE: i64 = 1_152_921_504_606_846_976;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_GRAPHICS_BIT: u32 = 0x0000_0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_COMPUTE_BIT: u32 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_TRANSFER_BIT: u32 = 0x0000_0004;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_REUSE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_ALLOC: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_WAIT: u8 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsSubmitPlan {
    pub signal_value: i64,
    pub join_async: i64,
    pub join_transfer: i64,
    pub beside: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsyncSubmitPlan {
    pub wait_graphics: i64,
    pub signal_async: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotPick {
    pub kind: u8,
    pub idx: u32,
    pub wait_value: i64,
}

#[derive(Clone, Debug)]
pub struct SlotLane {
    pub done: [i64; MAX_SLOTS],
    pub len: usize,
}

#[derive(Clone, Debug)]
pub struct TimelineState {
    pub submits: i64,
    pub completed: i64,
    pub frame_ends: [i64; FRAMES_IN_FLIGHT],
    pub frames: i64,
    pub async_submits: i64,
    pub async_completed: i64,
    pub unjoined: i64,
    pub beside: bool,
    pub on_async: bool,
    pub beside_now: bool,
    pub async_waits: i64,
    pub transfer_submits: i64,
    pub transfer_completed: i64,
    pub shipped_join: i64,
    pub acquire_waited_by: [i64; ACQUIRE_RING],
    pub acquire_slot: usize,
    pub acquire_pending: bool,
    pub acquire_touched: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGraphicsSubmitPlan(GraphicsSubmitPlan);

    #[verifier::external_type_specification]
    pub struct ExAsyncSubmitPlan(AsyncSubmitPlan);

    #[verifier::external_type_specification]
    pub struct ExSlotPick(SlotPick);

    #[verifier::external_type_specification]
    pub struct ExSlotLane(SlotLane);

    #[verifier::external_type_specification]
    pub struct ExTimelineState(TimelineState);

    pub open spec fn slot_lane_wf(s: &SlotLane) -> bool {
        s.len <= MAX_SLOTS
            && (forall|i: int| 0 <= i < s.len as int ==> s.done[i] >= 0)
    }

    pub open spec fn timeline_wf(t: &TimelineState) -> bool {
        0 <= t.completed && t.completed <= t.submits && t.submits <= MAX_TIMELINE
            && 0 <= t.frames && t.frames <= MAX_TIMELINE
            && 0 <= t.frame_ends[0] && t.frame_ends[0] <= t.submits
            && 0 <= t.frame_ends[1] && t.frame_ends[1] <= t.submits
            && 0 <= t.async_completed && t.async_completed <= t.async_submits && t.async_submits <= MAX_TIMELINE
            && 0 <= t.unjoined && t.unjoined <= t.async_submits
            && (t.unjoined == 0 ==> !t.beside)
            && 0 <= t.async_waits && t.async_waits <= t.submits
            && 0 <= t.transfer_completed && t.transfer_completed <= t.transfer_submits && t.transfer_submits <= MAX_TIMELINE
            && 0 <= t.shipped_join && t.shipped_join <= t.transfer_submits
            && t.acquire_slot < ACQUIRE_RING
            && 0 <= t.acquire_waited_by[0]
            && 0 <= t.acquire_waited_by[1]
            && 0 <= t.acquire_waited_by[2]
            && 0 <= t.acquire_waited_by[3]
            && 0 <= t.acquire_waited_by[4]
    }

    pub open spec fn spec_next_stamp(t: &TimelineState) -> int {
        t.submits as int + if t.on_async || (t.unjoined != 0 && !t.beside) { 2int } else { 1int }
    }

    pub open spec fn is_async_family(flags: u32, count: u32) -> bool {
        count > 0 && (flags & (QUEUE_GRAPHICS_BIT | QUEUE_COMPUTE_BIT)) == QUEUE_COMPUTE_BIT
    }

    pub open spec fn is_transfer_family(flags: u32, count: u32, gw: u32, gh: u32, gd: u32) -> bool {
        count > 0
            && (flags & (QUEUE_GRAPHICS_BIT | QUEUE_COMPUTE_BIT | QUEUE_TRANSFER_BIT)) == QUEUE_TRANSFER_BIT
            && gw == 1 && gh == 1 && gd == 1
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        slot_lane_wf(&r),
        r.len == 0,
))]
pub fn new_slot_lane() -> SlotLane {
    SlotLane {
        done: [0; MAX_SLOTS],
        len: 0,
    }
}

impl SlotLane {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_slot_lane()
    }

    /// Choose the least recently submitted recording slot once finished (`SLOT_REUSE`),
    /// else allocate a new one while below `MAX_SLOTS` (`SLOT_ALLOC`), else wait on the
    /// oldest slot (`SLOT_WAIT`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            slot_lane_wf(self),
        ensures
            r.kind == SLOT_REUSE || r.kind == SLOT_ALLOC || r.kind == SLOT_WAIT,
            r.kind == SLOT_REUSE ==> (
                (r.idx as usize) < self.len
                    && self.done[r.idx as int] <= completed
                    && (forall|j: int| 0 <= j < self.len as int ==> self.done[r.idx as int] <= #[trigger] self.done[j])
            ),
            r.kind == SLOT_ALLOC ==> (
                self.len < MAX_SLOTS
                    && (r.idx as usize) == self.len
                    && (forall|j: int| 0 <= j < self.len as int ==> #[trigger] self.done[j] > completed)
            ),
            r.kind == SLOT_WAIT ==> (
                self.len == MAX_SLOTS
                    && (r.idx as usize) < MAX_SLOTS
                    && r.wait_value == self.done[r.idx as int]
                    && r.wait_value > completed
                    && (forall|j: int| 0 <= j < MAX_SLOTS as int ==> self.done[r.idx as int] <= #[trigger] self.done[j])
            ),
    ))]
    pub fn pick_slot(&self, completed: i64) -> SlotPick {
        if self.len == 0 {
            return SlotPick {
                kind: SLOT_ALLOC,
                idx: 0,
                wait_value: 0,
            };
        }
        let mut oldest: usize = 0;
        let mut i: usize = 1;
        while i < self.len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    slot_lane_wf(self),
                    self.len > 0,
                    oldest < i,
                    i <= self.len,
                    forall|j: int| 0 <= j < i as int ==> self.done[oldest as int] <= #[trigger] self.done[j],
                ]);
                verus_builtin::decreases(self.len - i);
            });
            if self.done[i] < self.done[oldest] {
                oldest = i;
            }
            i += 1;
        }
        if self.done[oldest] <= completed {
            SlotPick {
                kind: SLOT_REUSE,
                idx: oldest as u32,
                wait_value: 0,
            }
        } else if self.len < MAX_SLOTS {
            SlotPick {
                kind: SLOT_ALLOC,
                idx: self.len as u32,
                wait_value: 0,
            }
        } else {
            SlotPick {
                kind: SLOT_WAIT,
                idx: oldest as u32,
                wait_value: self.done[oldest],
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            slot_lane_wf(old(self)),
            old(self).len < MAX_SLOTS,
        ensures
            slot_lane_wf(final(self)),
            r == old(self).len,
            final(self).len == old(self).len + 1,
            final(self).done[r as int] == 0,
    ))]
    pub fn push_slot(&mut self) -> usize {
        let idx = self.len;
        self.done[idx] = 0;
        self.len = idx + 1;
        idx
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            slot_lane_wf(old(self)),
            idx < old(self).len,
            value >= 0,
        ensures
            slot_lane_wf(final(self)),
            final(self).len == old(self).len,
            final(self).done[idx as int] == value,
    ))]
    pub fn mark_done(&mut self, idx: usize, value: i64) {
        self.done[idx] = value;
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for SlotLane {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        timeline_wf(&r),
        r.submits == 0,
        r.completed == 0,
        r.unjoined == 0,
        !r.beside,
        r.shipped_join == 0,
))]
pub fn new_timeline_state() -> TimelineState {
    TimelineState {
        submits: 0,
        completed: 0,
        frame_ends: [0; FRAMES_IN_FLIGHT],
        frames: 0,
        async_submits: 0,
        async_completed: 0,
        unjoined: 0,
        beside: false,
        on_async: false,
        beside_now: false,
        async_waits: 0,
        transfer_submits: 0,
        transfer_completed: 0,
        shipped_join: 0,
        acquire_waited_by: [0; ACQUIRE_RING],
        acquire_slot: 0,
        acquire_pending: false,
        acquire_touched: false,
    }
}

impl TimelineState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_timeline_state()
    }

    /// Graphics timeline value that a resource freed now waits out:
    /// strictly greater than `submits`, and `submits + 2` whenever an async submit
    /// is recording or unjoined without a `beside` submit already spent.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
        ensures
            r as int == spec_next_stamp(self),
            r > self.submits,
            (self.on_async || (self.unjoined != 0 && !self.beside)) ==> r == self.submits + 2,
            !(self.on_async || (self.unjoined != 0 && !self.beside)) ==> r == self.submits + 1,
    ))]
    pub fn next_free_stamp(&self) -> i64 {
        let delta: i64 = if self.on_async || (self.unjoined != 0 && !self.beside) {
            2
        } else {
            1
        };
        self.submits + delta
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
        ensures
            r == (value <= self.completed),
            r ==> value <= self.submits,
    ))]
    pub fn passed(&self, value: i64) -> bool {
        value <= self.completed
    }

    /// Update cached graphics completed counter from `vkGetSemaphoreCounterValue`.
    /// Clamped to `[0, submits]` so a driver anomaly cannot violate `completed <= submits`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            r == final(self).completed,
            0 <= value && value <= old(self).submits ==> final(self).completed == value,
    ))]
    pub fn note_completed(&mut self, value: i64) -> i64 {
        if value >= 0 && value <= self.submits {
            self.completed = value;
        }
        self.completed
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            r == final(self).async_completed,
    ))]
    pub fn note_async_completed(&mut self, value: i64) -> i64 {
        if value >= 0 && value <= self.async_submits {
            self.async_completed = value;
        }
        self.async_completed
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            r == final(self).transfer_completed,
    ))]
    pub fn note_transfer_completed(&mut self, value: i64) -> i64 {
        if value >= 0 && value <= self.transfer_submits {
            self.transfer_completed = value;
        }
        self.transfer_completed
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            final(self).on_async == on_async,
            final(self).beside_now == r,
            r == (beside_asked && !on_async && old(self).unjoined != 0 && !old(self).beside),
            on_async ==> !r,
    ))]
    pub fn begin_recording(&mut self, on_async: bool, beside_asked: bool) -> bool {
        self.on_async = on_async;
        self.beside_now = beside_asked && !on_async && self.unjoined != 0 && !self.beside;
        self.beside_now
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            !final(self).on_async,
            !final(self).beside_now,
    ))]
    pub fn end_recording_flags(&mut self) {
        self.on_async = false;
        self.beside_now = false;
    }

    /// Compute the semaphore waits and signal for a graphics queue submit.
    /// Guarantees that `beside` and `join_async` are mutually exclusive, and that
    /// an unjoined async submit with `beside == true` ALWAYS joins on the next counted submit.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
            self.submits < MAX_TIMELINE,
        ensures
            counted ==> r.signal_value == self.submits + 1,
            !counted ==> r.signal_value == 0,
            r.beside != 0 ==> r.join_async == 0,
            (counted && self.unjoined != 0 && self.beside) ==> (r.beside == 0 && r.join_async == self.unjoined),
            (counted && self.unjoined != 0 && !beside_asked) ==> (r.beside == 0 && r.join_async == self.unjoined),
            (counted && self.unjoined == 0) ==> (r.beside == 0 && r.join_async == 0),
            (!counted) ==> (r.beside == 0 && r.join_async == 0),
            (has_cb && self.shipped_join != 0) ==> r.join_transfer == self.shipped_join,
            !(has_cb && self.shipped_join != 0) ==> r.join_transfer == 0,
    ))]
    pub fn plan_graphics_submit(
        &self,
        has_cb: bool,
        counted: bool,
        beside_asked: bool,
    ) -> GraphicsSubmitPlan {
        let beside = counted && beside_asked && self.unjoined != 0 && !self.beside;
        let join_async = if counted && self.unjoined != 0 && !beside {
            self.unjoined
        } else {
            0
        };
        let join_transfer = if has_cb && self.shipped_join != 0 {
            self.shipped_join
        } else {
            0
        };
        let signal_value = if counted { self.submits + 1 } else { 0 };
        GraphicsSubmitPlan {
            signal_value,
            join_async,
            join_transfer,
            beside: if beside { 1 } else { 0 },
        }
    }

    /// Commit a succeeded graphics queue submit produced by `plan_graphics_submit`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            timeline_wf(old(self)),
            old(self).submits < MAX_TIMELINE,
            plan.signal_value == 0 || plan.signal_value == old(self).submits + 1,
            plan.beside != 0 ==> (plan.signal_value != 0 && plan.join_async == 0 && old(self).unjoined != 0 && !old(self).beside),
            plan.join_async != 0 ==> (plan.signal_value != 0 && plan.beside == 0 && plan.join_async == old(self).unjoined),
            plan.join_transfer == 0 || plan.join_transfer == old(self).shipped_join,
        ensures
            timeline_wf(final(self)),
            plan.join_transfer != 0 ==> final(self).shipped_join == 0,
            plan.signal_value != 0 ==> final(self).submits == old(self).submits + 1,
            plan.signal_value == 0 ==> final(self).submits == old(self).submits,
            plan.beside != 0 ==> (final(self).beside && final(self).unjoined == old(self).unjoined),
            plan.join_async != 0 ==> (final(self).unjoined == 0 && !final(self).beside),
    ))]
    pub fn commit_graphics_submit(&mut self, plan: GraphicsSubmitPlan) {
        if plan.join_transfer != 0 {
            self.shipped_join = 0;
        }
        if plan.signal_value == 0 {
            return;
        }
        self.submits = plan.signal_value;
        if plan.beside != 0 {
            self.beside = true;
        } else if plan.join_async != 0 {
            self.unjoined = 0;
            self.beside = false;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
            self.async_submits < MAX_TIMELINE,
        ensures
            r.wait_graphics == self.submits,
            r.signal_async == self.async_submits + 1,
    ))]
    pub fn plan_async_submit(&self) -> AsyncSubmitPlan {
        AsyncSubmitPlan {
            wait_graphics: self.submits,
            signal_async: self.async_submits + 1,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
            old(self).async_submits < MAX_TIMELINE,
        ensures
            timeline_wf(final(self)),
            r == final(self).async_submits,
            final(self).async_submits == old(self).async_submits + 1,
            final(self).unjoined == final(self).async_submits,
            final(self).async_waits == old(self).submits,
    ))]
    pub fn commit_async_submit(&mut self) -> i64 {
        self.async_submits += 1;
        self.unjoined = self.async_submits;
        self.async_waits = self.submits;
        self.async_submits
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
            self.transfer_submits < MAX_TIMELINE,
        ensures
            r == self.transfer_submits + 1,
    ))]
    pub fn plan_transfer_submit(&self) -> i64 {
        self.transfer_submits + 1
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
            old(self).transfer_submits < MAX_TIMELINE,
        ensures
            timeline_wf(final(self)),
            r == final(self).transfer_submits,
            final(self).transfer_submits == old(self).transfer_submits + 1,
            final(self).shipped_join == final(self).transfer_submits,
    ))]
    pub fn commit_transfer_submit(&mut self) -> i64 {
        self.transfer_submits += 1;
        self.shipped_join = self.transfer_submits;
        self.transfer_submits
    }

    /// Commit an asynchronous transfer submit whose copies will be joined by a future graphics submit
    /// only after the transfer timeline has passed (via `request_transfer_join`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
            old(self).transfer_submits < MAX_TIMELINE,
        ensures
            timeline_wf(final(self)),
            r == final(self).transfer_submits,
            final(self).transfer_submits == old(self).transfer_submits + 1,
            final(self).shipped_join == old(self).shipped_join,
    ))]
    pub fn commit_async_transfer_submit(&mut self) -> i64 {
        self.transfer_submits += 1;
        self.transfer_submits
    }

    /// Schedule the next graphics submit to join the transfer timeline up to `value`
    /// (for queue-family ownership acquire barriers on already-completed async transfers).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            r == final(self).shipped_join,
            (0 < value && value <= old(self).transfer_submits && value > old(self).shipped_join)
                ==> final(self).shipped_join == value,
            !(0 < value && value <= old(self).transfer_submits && value > old(self).shipped_join)
                ==> final(self).shipped_join == old(self).shipped_join,
    ))]
    pub fn request_transfer_join(&mut self, value: i64) -> i64 {
        if value > 0 && value <= self.transfer_submits && value > self.shipped_join {
            self.shipped_join = value;
        }
        self.shipped_join
    }

    /// Timeline value of the frame `FRAMES_IN_FLIGHT` back to wait on before present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
        ensures
            0 <= r && r <= self.submits,
            r == self.frame_ends[(self.frames % 2) as int],
    ))]
    pub fn wait_frame_value(&self) -> i64 {
        let idx = (self.frames % (FRAMES_IN_FLIGHT as i64)) as usize;
        self.frame_ends[idx]
    }

    /// Record the current submit as the end of this frame and advance the frame counter.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
            old(self).frames < MAX_TIMELINE,
        ensures
            timeline_wf(final(self)),
            r == final(self).frames,
            final(self).frames == old(self).frames + 1,
            final(self).frame_ends[(old(self).frames % 2) as int] == old(self).submits,
    ))]
    pub fn end_frame(&mut self) -> i64 {
        let idx = (self.frames % (FRAMES_IN_FLIGHT as i64)) as usize;
        self.frame_ends[idx] = self.submits;
        self.frames += 1;
        self.frames
    }

    /// Next acquire semaphore ring slot and the timeline value its previous wait must pass
    /// (`ACQUIRE_OFF_TIMELINE` when waited off the timeline, requiring `vkQueueWaitIdle`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(self),
        ensures
            r.0 < ACQUIRE_RING,
            r.0 as int == (self.acquire_slot as int + 1) % (ACQUIRE_RING as int),
            r.1 == self.acquire_waited_by[r.0 as int],
            r.1 >= 0,
    ))]
    pub fn next_acquire_slot(&self) -> (usize, i64) {
        let slot = (self.acquire_slot + 1) % ACQUIRE_RING;
        (slot, self.acquire_waited_by[slot])
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            timeline_wf(old(self)),
            slot < ACQUIRE_RING,
        ensures
            timeline_wf(final(self)),
            final(self).acquire_waited_by[slot as int] == 0,
    ))]
    pub fn clear_acquire_waited(&mut self, slot: usize) {
        self.acquire_waited_by[slot] = 0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            timeline_wf(old(self)),
            slot < ACQUIRE_RING,
        ensures
            timeline_wf(final(self)),
            final(self).acquire_slot == slot,
            final(self).acquire_pending,
    ))]
    pub fn note_acquired(&mut self, slot: usize) {
        self.acquire_slot = slot;
        self.acquire_pending = true;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            !final(self).acquire_touched,
            !final(self).acquire_pending,
            final(self).acquire_waited_by[final(self).acquire_slot as int] == final(self).submits,
    ))]
    pub fn note_acquire_waited(&mut self) {
        self.acquire_touched = false;
        self.acquire_pending = false;
        let s = self.acquire_slot;
        self.acquire_waited_by[s] = self.submits;
    }

    /// Consume a pending unused acquire semaphore, marking its slot as off-timeline so
    /// the next reuse waits the queue idle. Returns `true` if an off-timeline wait submit is needed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            timeline_wf(old(self)),
        ensures
            timeline_wf(final(self)),
            r == old(self).acquire_pending,
            !final(self).acquire_pending,
            r ==> final(self).acquire_waited_by[final(self).acquire_slot as int] == ACQUIRE_OFF_TIMELINE,
    ))]
    pub fn begin_unacquire(&mut self) -> bool {
        if !self.acquire_pending {
            return false;
        }
        self.acquire_pending = false;
        let s = self.acquire_slot;
        self.acquire_waited_by[s] = ACQUIRE_OFF_TIMELINE;
        true
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for TimelineState {
    fn default() -> Self {
        Self::new()
    }
}

/// First queue family that computes without drawing and has at least one queue; `-1` if none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        flags.len() == counts.len(),
        flags.len() <= i32::MAX as usize,
    ensures
        r == -1 ==> (forall|j: int| 0 <= j < flags.len() as int ==> !is_async_family(flags[j], counts[j])),
        r >= 0 ==> (
            (r as int) < flags.len() as int
                && is_async_family(flags[r as int], counts[r as int])
                && (forall|j: int| 0 <= j < r as int ==> !is_async_family(flags[j], counts[j]))
        ),
))]
pub fn pick_async_family(flags: &[u32], counts: &[u32]) -> i32 {
    let mut k: usize = 0;
    while k < flags.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                flags.len() == counts.len(),
                flags.len() <= i32::MAX as usize,
                k <= flags.len(),
                forall|j: int| 0 <= j < k as int ==> !is_async_family(flags[j], counts[j]),
            ]);
            verus_builtin::decreases(flags.len() - k);
        });
        if counts[k] > 0 && (flags[k] & (QUEUE_GRAPHICS_BIT | QUEUE_COMPUTE_BIT)) == QUEUE_COMPUTE_BIT {
            return k as i32;
        }
        k += 1;
    }
    -1
}

/// First copy-only queue family with 1x1x1 transfer granularity and at least one queue; `-1` if none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        flags.len() == counts.len(),
        flags.len() == gran_w.len(),
        flags.len() == gran_h.len(),
        flags.len() == gran_d.len(),
        flags.len() <= i32::MAX as usize,
    ensures
        r == -1 ==> (forall|j: int| 0 <= j < flags.len() as int ==> !is_transfer_family(flags[j], counts[j], gran_w[j], gran_h[j], gran_d[j])),
        r >= 0 ==> (
            (r as int) < flags.len() as int
                && is_transfer_family(flags[r as int], counts[r as int], gran_w[r as int], gran_h[r as int], gran_d[r as int])
                && (forall|j: int| 0 <= j < r as int ==> !is_transfer_family(flags[j], counts[j], gran_w[j], gran_h[j], gran_d[j]))
        ),
))]
pub fn pick_transfer_family(
    flags: &[u32],
    counts: &[u32],
    gran_w: &[u32],
    gran_h: &[u32],
    gran_d: &[u32],
) -> i32 {
    let mut k: usize = 0;
    while k < flags.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                flags.len() == counts.len(),
                flags.len() == gran_w.len(),
                flags.len() == gran_h.len(),
                flags.len() == gran_d.len(),
                flags.len() <= i32::MAX as usize,
                k <= flags.len(),
                forall|j: int| 0 <= j < k as int ==> !is_transfer_family(flags[j], counts[j], gran_w[j], gran_h[j], gran_d[j]),
            ]);
            verus_builtin::decreases(flags.len() - k);
        });
        if counts[k] > 0
            && (flags[k] & (QUEUE_GRAPHICS_BIT | QUEUE_COMPUTE_BIT | QUEUE_TRANSFER_BIT))
                == QUEUE_TRANSFER_BIT
            && gran_w[k] == 1
            && gran_h[k] == 1
            && gran_d[k] == 1
        {
            return k as i32;
        }
        k += 1;
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_async_beside_and_join_protocol() {
        let mut t = TimelineState::new();
        assert_eq!(t.next_free_stamp(), 1);

        // Async submit starts -> unjoined = 1, beside = false -> FreeStamp jumps to submits + 2
        let ap = t.plan_async_submit();
        assert_eq!(ap.wait_graphics, 0);
        assert_eq!(ap.signal_async, 1);
        assert_eq!(t.commit_async_submit(), 1);
        assert_eq!(t.next_free_stamp(), 2);

        // First graphics submit asks beside -> runs beside, does NOT join yet
        assert!(t.begin_recording(false, true));
        let gp1 = t.plan_graphics_submit(true, true, true);
        assert_eq!(gp1.beside, 1);
        assert_eq!(gp1.join_async, 0);
        assert_eq!(gp1.signal_value, 1);
        t.commit_graphics_submit(gp1);
        t.end_recording_flags();
        assert!(t.beside);
        assert_eq!(t.unjoined, 1);
        // Now beside is spent, so next graphics submit will join -> FreeStamp is submits + 1 = 2
        assert_eq!(t.next_free_stamp(), 2);

        // Second graphics submit asks beside again -> MUST join anyway!
        assert!(!t.begin_recording(false, true));
        let gp2 = t.plan_graphics_submit(true, true, true);
        assert_eq!(gp2.beside, 0);
        assert_eq!(gp2.join_async, 1);
        assert_eq!(gp2.signal_value, 2);
        t.commit_graphics_submit(gp2);
        assert_eq!(t.unjoined, 0);
        assert!(!t.beside);
        assert_eq!(t.submits, 2);
    }

    #[test]
    fn slot_lane_selection_and_family_pickers() {
        let mut lane = SlotLane::new();
        assert_eq!(lane.pick_slot(0).kind, SLOT_ALLOC);
        let s0 = lane.push_slot();
        lane.mark_done(s0, 5);
        assert_eq!(lane.pick_slot(4).kind, SLOT_ALLOC);
        let p_reuse = lane.pick_slot(5);
        assert_eq!(p_reuse.kind, SLOT_REUSE);
        assert_eq!(p_reuse.idx, 0);

        for i in 1..MAX_SLOTS {
            let s = lane.push_slot();
            lane.mark_done(s, (i as i64) + 10);
        }
        let p_wait = lane.pick_slot(4);
        assert_eq!(p_wait.kind, SLOT_WAIT);
        assert_eq!(p_wait.idx, 0);
        assert_eq!(p_wait.wait_value, 5);

        let g = QUEUE_GRAPHICS_BIT | QUEUE_COMPUTE_BIT | QUEUE_TRANSFER_BIT;
        let c = QUEUE_COMPUTE_BIT | QUEUE_TRANSFER_BIT;
        assert_eq!(pick_async_family(&[g, QUEUE_TRANSFER_BIT, c], &[16, 2, 8]), 2);
        assert_eq!(pick_async_family(&[g, c], &[1, 0]), -1);
        assert_eq!(
            pick_transfer_family(&[g, c, QUEUE_TRANSFER_BIT], &[2, 2, 2], &[1, 1, 1], &[1, 1, 1], &[1, 1, 1]),
            2
        );
    }

    #[test]
    fn timeline_async_transfer_submit_and_deferred_join() {
        let mut t = TimelineState::new();

        // Async transfer submits advance transfer_submits without forcing shipped_join
        assert_eq!(t.plan_transfer_submit(), 1);
        assert_eq!(t.commit_async_transfer_submit(), 1);
        assert_eq!(t.transfer_submits, 1);
        assert_eq!(t.shipped_join, 0);

        // Next graphics submit does NOT stall waiting on the in-flight async transfer
        let gp1 = t.plan_graphics_submit(true, true, false);
        assert_eq!(gp1.join_transfer, 0);
        t.commit_graphics_submit(gp1);

        // Second async transfer submitted while first is still completing
        assert_eq!(t.commit_async_transfer_submit(), 2);
        assert_eq!(t.shipped_join, 0);

        // Once batch 1 completes, requesting a join schedules it for the next graphics submit
        assert_eq!(t.request_transfer_join(1), 1);
        assert_eq!(t.request_transfer_join(0), 1);
        assert_eq!(t.request_transfer_join(99), 1);
        let gp2 = t.plan_graphics_submit(true, true, false);
        assert_eq!(gp2.join_transfer, 1);
        t.commit_graphics_submit(gp2);
        assert_eq!(t.shipped_join, 0);

        // Batch 2 completes later and joins cleanly
        assert_eq!(t.request_transfer_join(2), 2);
        let gp3 = t.plan_graphics_submit(true, true, false);
        assert_eq!(gp3.join_transfer, 2);
        t.commit_graphics_submit(gp3);
        assert_eq!(t.shipped_join, 0);
    }
}
