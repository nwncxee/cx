//! Quarantine clock, retirement policy, FIFO quarantine ring, and `PartShell` slot/range arithmetic.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. Quarantine Clock, Policy & FIFO Ring (Verus-verified)
// ===========================================================================

/// Monotonic saturating 64-bit frame-clock step.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= frame,
        frame < u64::MAX ==> r == frame + 1,
        frame == u64::MAX ==> r == u64::MAX,
))]
pub const fn advance_frame(frame: u64) -> u64 {
    if frame < u64::MAX { frame + 1 } else { u64::MAX }
}

/// Monotonic saturating 32-bit frame-clock step (`SeamShell.FrameNo`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= frame,
        frame < u32::MAX ==> r == frame + 1,
        frame == u32::MAX ==> r == u32::MAX,
))]
pub const fn advance_frame_u32(frame: u32) -> u32 {
    if frame < u32::MAX { frame + 1 } else { u32::MAX }
}

/// True iff `current_frame >= retired_frame` and at least `window` frames have elapsed.
/// Never wraps around: if `current_frame < retired_frame`, returns `false` (zero premature reuse).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quarantine_elapsed(current_frame, retired_frame, window),
        current_frame < retired_frame ==> !r,
))]
pub const fn quarantine_elapsed(current_frame: u64, retired_frame: u64, window: u64) -> bool {
    current_frame >= retired_frame && (current_frame - retired_frame) >= window
}

/// 32-bit frame-clock quarantine check against `QUARANTINE_FRAMES` (`1800`).
/// Replaces unchecked wrapping `FrameNo - RetiredAt >= QuarantineFrames` in C#.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quarantine_elapsed_u32(current_frame, retired_frame),
        current_frame < retired_frame ==> !r,
))]
pub const fn quarantine_elapsed_u32(current_frame: u32, retired_frame: u32) -> bool {
    current_frame >= retired_frame && (current_frame - retired_frame) >= QUARANTINE_FRAMES
}

/// True iff a shell with scene history `scenes` must be held for the session rather than recycled.
/// Only world-exclusively-joined shells (`scenes == SCENE_IN_WORLD`) may enter the reuse ring.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (scenes != SCENE_IN_WORLD),
        scenes == SCENE_NONE ==> r,
        scenes == SCENE_IN_GUI ==> r,
        scenes == (SCENE_IN_GUI + SCENE_IN_WORLD) ==> r,
        scenes == SCENE_IN_WORLD ==> !r,
))]
pub const fn should_hold_shell(scenes: u8) -> bool {
    scenes != SCENE_IN_WORLD
}

/// True iff a non-scene shell retired without ever joining any scene (`SeamShell.Unmarked`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (kind != FACADE_KIND_SCENE && scenes == SCENE_NONE),
        kind == FACADE_KIND_SCENE ==> !r,
))]
pub const fn is_unmarked_shell(kind: u8, scenes: u8) -> bool {
    kind != FACADE_KIND_SCENE && scenes == SCENE_NONE
}

/// Decide the top-level shell retirement route:
/// - Rejects already-retired / non-live shells (prevents double-retire) and invalid kinds (prevents
///   cross-size ring corruption).
/// - Routes any non-world-exclusive shell to permanent hold (`SHELL_RETIRE_HELD`).
/// - Routes world-only shells to the per-kind quarantine ring (`SHELL_RETIRE_RING`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        state != STATE_LIVE ==> r == SHELL_RETIRE_IGNORED,
        (kind as usize) >= FACADE_KIND_COUNT ==> r == SHELL_RETIRE_IGNORED,
        (state == STATE_LIVE && (kind as usize) < FACADE_KIND_COUNT && scenes != SCENE_IN_WORLD)
            ==> r == SHELL_RETIRE_HELD,
        (state == STATE_LIVE && (kind as usize) < FACADE_KIND_COUNT && scenes == SCENE_IN_WORLD)
            ==> r == SHELL_RETIRE_RING,
))]
pub const fn retire_shell_policy(state: u8, kind: u8, scenes: u8) -> u8 {
    if state != STATE_LIVE || (kind as usize) >= FACADE_KIND_COUNT {
        return SHELL_RETIRE_IGNORED;
    }
    if should_hold_shell(scenes) {
        SHELL_RETIRE_HELD
    } else {
        SHELL_RETIRE_RING
    }
}

/// Decide whether a retired `PartShell` is permanently held or enters the part quarantine list.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (scene_kinds != SCENE_IN_WORLD) ==> r == PART_RETIRE_HOLD,
        (scene_kinds == SCENE_IN_WORLD) ==> r == PART_RETIRE_QUARANTINE,
))]
pub const fn retire_part_policy(scene_kinds: u8) -> u8 {
    if should_hold_shell(scene_kinds) {
        PART_RETIRE_HOLD
    } else {
        PART_RETIRE_QUARANTINE
    }
}

/// True iff `n` is a positive power of two (used by `SeamShell`, `PartShell`, `Facade` log throttling).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n == 0 ==> !r,
        r == (n > 0 && (n & ((n - 1) as u64)) == 0),
))]
pub const fn is_power_of_two_u64(n: u64) -> bool {
    n > 0 && (n & (n - 1)) == 0
}

/// True iff a held-shell set reaching `count` should emit a doubling runaway warning (`SeamShell.HeldRunaway`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        count < HELD_WARN_FLOOR ==> !r,
        r == (count >= HELD_WARN_FLOOR && (count & ((count - 1) as u64)) == 0),
))]
pub const fn held_runaway(count: u64) -> bool {
    count >= HELD_WARN_FLOOR && is_power_of_two_u64(count)
}

/// True iff joining a scene of `target_is_world` crosses the world/GUI boundary (`Facade.Crosses`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        target_is_world ==> (r == ((scene_history & SCENE_IN_GUI) != 0)),
        !target_is_world ==> (r == ((scene_history & SCENE_IN_WORLD) != 0)),
))]
pub const fn crosses_scene_boundary(scene_history: u8, target_is_world: bool) -> bool {
    if target_is_world {
        (scene_history & SCENE_IN_GUI) != 0
    } else {
        (scene_history & SCENE_IN_WORLD) != 0
    }
}

/// Test-and-set the slot-group bit in a shell's `Reported` mask (`SeamShell.FirstReport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_first == 0 || r.is_first == 1,
        ({
            let bit: u32 = 1u32 << ((logical as u32) % 32u32);
            (r.is_first == 0 <==> (reported_mask & bit) != 0u32)
                && (r.is_first == 0 ==> r.new_mask == reported_mask)
                && (r.is_first == 1 ==> r.new_mask == (reported_mask | bit))
        }),
))]
pub const fn first_report_bit(reported_mask: u32, logical: i32) -> FirstReportOutcome {
    let shift: u32 = (logical as u32) % 32;
    let bit: u32 = 1u32 << shift;
    if (reported_mask & bit) != 0 {
        FirstReportOutcome {
            new_mask: reported_mask,
            is_first: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        FirstReportOutcome {
            new_mask: reported_mask | bit,
            is_first: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Collision-free 64-bit key packing `(retired_by: 24b, caller: 24b, logical: 16b)`.
/// Fixes C#'s `((long)by << 40) ^ ((long)now << 16) ^ (uint)logical` XOR collision when `logical == -1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r & 0xFFFFu64) == (((logical as u32) % 65536u32) as u64),
        ((r >> 16u64) & 0xFF_FFFFu64) == (((caller as u32) % 16_777_216u32) as u64),
        (r >> 40u64) == (((retired_by as u32) % 16_777_216u32) as u64),
))]
pub const fn dangler_key(retired_by: i32, caller: i32, logical: i32) -> u64 {
    let lo: u64 = ((logical as u32) % 65536) as u64;
    let mid: u64 = ((caller as u32) % 16_777_216) as u64;
    let hi: u64 = ((retired_by as u32) % 16_777_216) as u64;
    let r = (hi << 40) | (mid << 16) | lo;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0xFFFFu64) == lo) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
        assert(((r >> 16u64) & 0xFF_FFFFu64) == mid) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
        assert((r >> 40u64) == hi) by (bit_vector)
            requires lo < 65536u64, mid < 16_777_216u64, hi < 16_777_216u64, r == ((hi << 40u64) | (mid << 16u64) | lo);
    }
    r
}

/// Advance a ring index modulo `RING_SIZE` without division.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        idx < RING_SIZE,
    ensures
        r < RING_SIZE,
        idx + 1 < RING_SIZE ==> r == idx + 1,
        idx + 1 == RING_SIZE ==> r == 0,
))]
pub const fn next_ring_index(idx: usize) -> usize {
    if idx + 1 < RING_SIZE { idx + 1 } else { 0 }
}

/// Construct an empty, well-formed per-kind `QuarantineRing` of capacity `RING_SIZE`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ring_wf(&r),
        r.live == 0,
        r.head == 0,
        r.tail == 0,
))]
pub fn new_quarantine_ring() -> QuarantineRing {
    let mut entries: Vec<QuarantineEntry> = Vec::with_capacity(RING_SIZE);
    let mut i: usize = 0;
    while i < RING_SIZE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= RING_SIZE,
                entries.len() == i,
            ]);
            verus_builtin::decreases(RING_SIZE - i);
        });
        entries.push(QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        });
        i += 1;
    }
    QuarantineRing {
        entries,
        head: 0,
        tail: 0,
        live: 0,
    }
}

impl QuarantineRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_quarantine_ring()
    }

    /// Attempt to reuse the oldest quarantined shell in a FULL ring.
    /// Proven by Verus: a block is returned ONLY when `live == RING_SIZE` AND
    /// `current_frame >= retired_at && current_frame - retired_at >= QUARANTINE_FRAMES`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
        ensures
            ring_wf(final(self)),
            r.reused == 0 || r.reused == 1,
            (old(self).live == RING_SIZE && spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)) <==> r.reused == 1,
            r.reused == 1 ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE - 1
                    && r.shell != 0
                    && r.shell == old(self).entries[old(self).tail as int].shell
                    && r.retired_at == old(self).entries[old(self).tail as int].retired_at
                    && spec_quarantine_elapsed_u32(current_frame, r.retired_at)
            ),
            r.reused == 0 ==> (
                final(self).live == old(self).live
                    && final(self).head == old(self).head
                    && final(self).tail == old(self).tail
                    && r.shell == 0
            ),
    ))]
    pub fn try_reuse(&mut self, current_frame: u32) -> RingReuseResult {
        if self.live < RING_SIZE {
            return RingReuseResult {
                shell: 0,
                retired_at: 0,
                reused: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let old_tail = self.tail;
        let oldest = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(oldest.shell != 0);
        }
        if !quarantine_elapsed_u32(current_frame, oldest.retired_at) {
            return RingReuseResult {
                shell: 0,
                retired_at: 0,
                reused: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        self.entries[old_tail] = QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        };
        self.tail = next_ring_index(old_tail);
        self.live -= 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
            assert forall|k: int| 0 <= k < self.live as int implies
                self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
            by {
                let idx = ring_slot_index(self.tail as int, k);
                assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                assert(idx != old_tail as int);
                assert(self.entries[idx] == old(self).entries[idx]);
                assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
            };
        }
        RingReuseResult {
            shell: oldest.shell,
            retired_at: oldest.retired_at,
            reused: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }

    /// Push a newly retired shell into the ring.
    /// - When the ring has room (`live < RING_SIZE`), appends at `head` (`SHELL_RETIRE_RING`).
    /// - When full and the oldest entry has completed its quarantine, evicts that oldest entry
    ///   for the caller to free and inserts `shell` (`SHELL_RETIRE_EVICTED_AND_RING`).
    /// - When full and the oldest entry is still inside its quarantine, leaves the ring untouched
    ///   and signals `SHELL_RETIRE_OVERFLOW` so the caller routes `shell` to the overflow list
    ///   rather than freeing any entry prematurely.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
            shell != 0,
        ensures
            ring_wf(final(self)),
            r.action == SHELL_RETIRE_RING
                || r.action == SHELL_RETIRE_EVICTED_AND_RING
                || r.action == SHELL_RETIRE_OVERFLOW,
            r.action == SHELL_RETIRE_RING <==> old(self).live < RING_SIZE,
            r.action == SHELL_RETIRE_EVICTED_AND_RING <==> (
                old(self).live == RING_SIZE
                    && spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)
            ),
            r.action == SHELL_RETIRE_OVERFLOW <==> (
                old(self).live == RING_SIZE
                    && !spec_quarantine_elapsed_u32(current_frame, old(self).entries[old(self).tail as int].retired_at)
            ),
            r.action == SHELL_RETIRE_RING ==> (
                old(self).live < RING_SIZE
                    && final(self).live == old(self).live + 1
                    && final(self).entries[old(self).head as int].shell == shell
                    && r.evicted_shell == 0
            ),
            r.action == SHELL_RETIRE_EVICTED_AND_RING ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE
                    && r.evicted_shell != 0
                    && r.evicted_shell == old(self).entries[old(self).tail as int].shell
                    && r.evicted_retired_at == old(self).entries[old(self).tail as int].retired_at
                    && spec_quarantine_elapsed_u32(current_frame, r.evicted_retired_at)
            ),
            r.action == SHELL_RETIRE_OVERFLOW ==> (
                old(self).live == RING_SIZE
                    && final(self).live == RING_SIZE
                    && final(self).head == old(self).head
                    && final(self).tail == old(self).tail
                    && r.evicted_shell == 0
            ),
    ))]
    pub fn push_or_evict(&mut self, shell: usize, current_frame: u32) -> RingRetireResult {
        if self.live < RING_SIZE {
            let slot = self.head;
            let old_live = self.live;
            #[cfg(verus_keep_ghost)]
            let old_tail = self.tail;
            self.entries[slot] = QuarantineEntry {
                shell,
                retired_at: current_frame,
                _pad: 0,
            };
            self.head = next_ring_index(slot);
            self.live = old_live + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(slot as int == ring_slot_index(old_tail as int, old_live as int));
                assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
                assert forall|k: int| 0 <= k < self.live as int implies
                    self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
                by {
                    let idx = ring_slot_index(self.tail as int, k);
                    if k == old_live as int {
                        assert(idx == slot as int);
                        assert(self.entries[slot as int].shell == shell);
                    } else {
                        assert(idx == ring_slot_index(old(self).tail as int, k));
                        assert(idx != slot as int);
                        assert(self.entries[idx] == old(self).entries[idx]);
                        assert(old(self).entries[ring_slot_index(old(self).tail as int, k)].shell != 0);
                    }
                };
            }
            return RingRetireResult {
                evicted_shell: 0,
                evicted_retired_at: 0,
                action: SHELL_RETIRE_RING,
                warn_overflow: 0,
                warn_held: 0,
                unmarked: 0,
            };
        }

        let old_tail = self.tail;
        let oldest = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(oldest.shell != 0);
        }
        if !quarantine_elapsed_u32(current_frame, oldest.retired_at) {
            return RingRetireResult {
                evicted_shell: 0,
                evicted_retired_at: 0,
                action: SHELL_RETIRE_OVERFLOW,
                warn_overflow: 0,
                warn_held: 0,
                unmarked: 0,
            };
        }

        self.entries[old_tail] = QuarantineEntry {
            shell,
            retired_at: current_frame,
            _pad: 0,
        };
        let next = next_ring_index(old_tail);
        self.tail = next;
        self.head = next;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
            assert forall|k: int| 0 <= k < self.live as int implies
                self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
            by {
                let idx = ring_slot_index(self.tail as int, k);
                if k == (RING_SIZE - 1) as int {
                    assert(idx == old_tail as int);
                    assert(self.entries[old_tail as int].shell == shell);
                } else {
                    assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                    assert(idx != old_tail as int);
                    assert(self.entries[idx] == old(self).entries[idx]);
                    assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
                }
            };
        }
        RingRetireResult {
            evicted_shell: oldest.shell,
            evicted_retired_at: oldest.retired_at,
            action: SHELL_RETIRE_EVICTED_AND_RING,
            warn_overflow: 0,
            warn_held: 0,
            unmarked: 0,
        }
    }

    /// Pop the oldest entry unconditionally for shutdown/self-check teardown (`SeamShell.DropAll`).
    /// When the ring becomes empty, resets BOTH `head = 0` AND `tail = 0`, preserving `ring_wf`
    /// (fixes the C# `DropAll` bug that reset `_ringHead[k] = 0` while leaving `_ringTail[k]` shifted).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ring_wf(old(self)),
        ensures
            ring_wf(final(self)),
            old(self).live == 0 ==> (r.shell == 0 && final(self).live == 0 && final(self).head == 0 && final(self).tail == 0),
            old(self).live > 0 ==> (
                r.shell != 0
                    && r.shell == old(self).entries[old(self).tail as int].shell
                    && r.retired_at == old(self).entries[old(self).tail as int].retired_at
                    && final(self).live == old(self).live - 1
            ),
            final(self).live == 0 ==> (final(self).head == 0 && final(self).tail == 0),
    ))]
    pub fn pop_any(&mut self) -> QuarantineEntry {
        if self.live == 0 {
            self.head = 0;
            self.tail = 0;
            return QuarantineEntry {
                shell: 0,
                retired_at: 0,
                _pad: 0,
            };
        }
        let old_tail = self.tail;
        let entry = self.entries[old_tail];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ring_slot_index(old(self).tail as int, 0) == old(self).tail as int);
            assert(entry.shell != 0);
        }
        self.entries[old_tail] = QuarantineEntry {
            shell: 0,
            retired_at: 0,
            _pad: 0,
        };
        self.live -= 1;
        if self.live == 0 {
            self.head = 0;
            self.tail = 0;
        } else {
            self.tail = next_ring_index(old_tail);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.head as int == ring_slot_index(self.tail as int, self.live as int));
                assert forall|k: int| 0 <= k < self.live as int implies
                    self.entries[#[trigger] ring_slot_index(self.tail as int, k)].shell != 0
                by {
                    let idx = ring_slot_index(self.tail as int, k);
                    assert(idx == ring_slot_index(old(self).tail as int, k + 1));
                    assert(idx != old_tail as int);
                    assert(self.entries[idx] == old(self).entries[idx]);
                    assert(old(self).entries[ring_slot_index(old(self).tail as int, k + 1)].shell != 0);
                };
            }
        }
        entry
    }
}

impl Default for QuarantineRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        new_quarantine_ring()
    }
}

// ===========================================================================
// 2. PartShell Slot Validation & Range Arithmetic (Verus-verified)
// ===========================================================================

/// Convert `EngineLayout.PartGetWorldSlot` (byte offset) to a validated `Part` vtable slot index.
/// Requires positive 8-byte alignment and strict bounds `1 <= slot < PART_VTABLE_SLOTS`
/// (slot 0 is always the destructor on both Linux and Windows). Returns `-1` on refusal.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (1 <= r && (r as usize) < PART_VTABLE_SLOTS && r * 8 == byte_offset),
        byte_offset <= 0 ==> r == -1,
        (byte_offset % 8) != 0 ==> r == -1,
))]
pub const fn part_get_world_slot_from_offset(byte_offset: i32) -> i32 {
    if byte_offset <= 0 || (byte_offset % 8) != 0 {
        return -1;
    }
    let slot = byte_offset / 8;
    if slot <= 0 || (slot as usize) >= PART_VTABLE_SLOTS {
        -1
    } else {
        slot
    }
}

/// Overflow-free half-open range membership test `part in [first, first + count)` for `PartShell.SnapshotForPartRange`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (count > 0 && (part as int) >= (first as int) && (part as int) < (first as int) + (count as int)),
))]
pub const fn part_in_range(part: i32, first: i32, count: i32) -> bool {
    count > 0 && part >= first && ((part as i64) - (first as i64)) < (count as i64)
}

// Formal Verus proof exercising the quarantine ring & frame clock contract end-to-end:
// verifies that a retired shell cannot be reused or evicted at frame `retired`, `retired + 1799`,
// or a regressed/wrapped frame `50`, and becomes eligible strictly at `retired + QUARANTINE_FRAMES`.
#[cfg(verus_keep_ghost)]
verus! {
    pub fn prove_quarantine_contract() {
        let mut ring = new_quarantine_ring();
        assert(ring_wf(&ring));
        assert(ring.live == 0);

        let r0 = ring.try_reuse(100);
        assert(r0.reused == 0);

        let retired_at: u32 = 100;
        let push = ring.push_or_evict(0x1000, retired_at);
        assert(push.action == SHELL_RETIRE_RING);
        assert(ring.live == 1);

        let e0 = quarantine_elapsed_u32(100, retired_at);
        let e1 = quarantine_elapsed_u32(1899, retired_at);
        let e2 = quarantine_elapsed_u32(50, retired_at);
        let e3 = quarantine_elapsed_u32(1900, retired_at);
        assert(!e0);
        assert(!e1);
        assert(!e2);
        assert(e3);

        // Double-retire is always refused; GUI/unmarked shells are always held.
        let p0 = retire_shell_policy(STATE_RETIRED, FACADE_KIND_OBJECT, SCENE_IN_WORLD);
        let p1 = retire_shell_policy(STATE_LIVE, 9, SCENE_IN_WORLD);
        let p2 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI);
        let p3 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_NONE);
        let p4 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI + SCENE_IN_WORLD);
        let p5 = retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_WORLD);
        assert(p0 == SHELL_RETIRE_IGNORED);
        assert(p1 == SHELL_RETIRE_IGNORED);
        assert(p2 == SHELL_RETIRE_HELD);
        assert(p3 == SHELL_RETIRE_HELD);
        assert(p4 == SHELL_RETIRE_HELD);
        assert(p5 == SHELL_RETIRE_RING);

        // Popping to empty restores head == 0 && tail == 0.
        let popped = ring.pop_any();
        assert(popped.shell != 0);
        assert(ring.live == 0);
        assert(ring.head == 0 && ring.tail == 0);
    }
}
