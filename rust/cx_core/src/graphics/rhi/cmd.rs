//! Verus-verified RHI `CommandList` arena reservation, doubling growth, pending-span
//! cursor, validation rules, and aligned reader stepping (`managed/Rhi/CommandList.cs`).
//!
//! Guarantees 8-byte alignment of `len`, `sent`, and `cap`, `sent <= len <= cap`,
//! doubling growth on overflow without integer wrap, single-handoff `take_pending`,
//! and overflow-free command-stream framing.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN: usize = 8;

/// Maximum arena size representable in C# `int` byte arrays, aligned down to 8 bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ARENA_BYTES: usize = 0x7FFF_FFF8;

#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ReservePlan {
    pub ok: u8,
    pub grew: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub write_off: i32,
    pub new_cap: i32,
    pub new_len: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PendingSpan {
    pub start: i32,
    pub len: i32,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CommandArena {
    pub cap: usize,
    pub len: usize,
    pub sent: usize,
    pub growths: u32,
    pub faulted: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExReservePlan(ReservePlan);

    #[verifier::external_type_specification]
    pub struct ExPendingSpan(PendingSpan);

    #[verifier::external_type_specification]
    pub struct ExCommandArena(CommandArena);

    pub open spec fn spec_align8(n: int) -> int {
        ((n + 7) / 8) * 8
    }

    pub open spec fn arena_wf(a: &CommandArena) -> bool {
        ALIGN <= a.cap
            && a.cap <= MAX_ARENA_BYTES
            && a.cap % ALIGN == 0
            && a.len <= a.cap
            && a.len % ALIGN == 0
            && a.sent <= a.len
            && a.sent % ALIGN == 0
    }
}

/// Round `bytes` up to an 8-byte boundary, or `None` if it exceeds `MAX_ARENA_BYTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            bytes <= r.unwrap()
            && r.unwrap() <= MAX_ARENA_BYTES
            && r.unwrap() % ALIGN == 0
            && r.unwrap() as int == spec_align8(bytes as int)
        ),
        bytes <= MAX_ARENA_BYTES ==> r.is_some(),
))]
pub const fn align8(bytes: usize) -> Option<usize> {
    if bytes > MAX_ARENA_BYTES {
        return None;
    }
    Some(((bytes + 7) / 8) * 8)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        arena_wf(&r),
        r.len == 0 && r.sent == 0 && r.growths == 0 && !r.faulted,
))]
pub fn new_command_arena(initial_bytes: usize) -> CommandArena {
    let clamped = if initial_bytes < ALIGN {
        ALIGN
    } else if initial_bytes > MAX_ARENA_BYTES {
        MAX_ARENA_BYTES
    } else {
        initial_bytes
    };
    let cap = match align8(clamped) {
        Some(v) => v,
        None => MAX_ARENA_BYTES,
    };
    CommandArena {
        cap,
        len: 0,
        sent: 0,
        growths: 0,
        faulted: false,
    }
}

impl CommandArena {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(initial_bytes: usize) -> Self {
        new_command_arena(initial_bytes)
    }

    /// Reserve `bytes` (padded up to 8-byte alignment), growing the arena by at least 2x when needed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(plan =>
        requires
            arena_wf(old(self)),
        ensures
            arena_wf(final(self)),
            plan.ok == 1u8 ==> (
                plan.write_off as usize == old(self).len
                && plan.new_cap as usize == final(self).cap
                && plan.new_len as usize == final(self).len
                && (plan.write_off as usize) + bytes <= final(self).len
                && final(self).len <= final(self).cap
                && (plan.grew == 1u8 ==> (final(self).cap > old(self).cap && final(self).cap >= final(self).len))
                && (plan.grew == 0u8 ==> final(self).cap == old(self).cap)
            ),
            plan.ok == 0u8 ==> (
                final(self).len == old(self).len
                && final(self).cap == old(self).cap
            ),
    ))]
    pub fn reserve(&mut self, bytes: usize) -> ReservePlan {
        let padded = match align8(bytes) {
            Some(v) => v,
            None => {
                return ReservePlan {
                    ok: 0,
                    grew: 0,
                    _pad0: 0,
                    _pad1: 0,
                    write_off: 0,
                    new_cap: self.cap as i32,
                    new_len: self.len as i32,
                };
            }
        };
        if padded > MAX_ARENA_BYTES - self.len {
            return ReservePlan {
                ok: 0,
                grew: 0,
                _pad0: 0,
                _pad1: 0,
                write_off: 0,
                new_cap: self.cap as i32,
                new_len: self.len as i32,
            };
        }
        let need = self.len + padded;
        let mut grew: u8 = 0;
        if need > self.cap {
            let doubled = if self.cap <= MAX_ARENA_BYTES / 2 {
                self.cap * 2
            } else {
                MAX_ARENA_BYTES
            };
            let new_cap = if doubled >= need { doubled } else { need };
            self.cap = new_cap;
            if self.growths < u32::MAX {
                self.growths = self.growths + 1;
            }
            grew = 1;
        }
        let write_off = self.len;
        self.len = need;
        ReservePlan {
            ok: 1,
            grew,
            _pad0: 0,
            _pad1: 0,
            write_off: write_off as i32,
            new_cap: self.cap as i32,
            new_len: self.len as i32,
        }
    }

    /// Hand out `[sent..len)` exactly once and advance `sent = len`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(span =>
        requires
            arena_wf(old(self)),
        ensures
            arena_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).len == old(self).len,
            final(self).sent == final(self).len,
            span.start as usize == old(self).sent,
            span.len as usize == old(self).len - old(self).sent,
            (span.start as usize) + (span.len as usize) <= final(self).cap,
    ))]
    pub fn take_pending(&mut self) -> PendingSpan {
        let start = self.sent;
        let count = self.len - self.sent;
        self.sent = self.len;
        PendingSpan {
            start: start as i32,
            len: count as i32,
        }
    }

    /// Forget recorded commands while keeping arena capacity and growth count.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_wf(old(self)),
        ensures
            arena_wf(final(self)),
            final(self).len == 0,
            final(self).sent == 0,
            !final(self).faulted,
            final(self).cap == old(self).cap,
            final(self).growths == old(self).growths,
    ))]
    pub fn reset(&mut self) {
        self.len = 0;
        self.sent = 0;
        self.faulted = false;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_wf(old(self)),
        ensures
            arena_wf(final(self)),
            final(self).faulted == v,
    ))]
    pub fn set_faulted(&mut self, v: bool) {
        self.faulted = v;
    }
}

/// Validate a push-constant range: non-negative, 4-byte aligned offset & length, inside `max_bytes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (
            offset >= 0
            && len >= 0
            && max_bytes >= 0
            && (offset & 3i32) == 0
            && (len & 3i32) == 0
            && (offset as int) + (len as int) <= (max_bytes as int)
        ),
))]
pub const fn check_push_constants(offset: i32, len: i32, max_bytes: i32) -> bool {
    if offset < 0 || len < 0 || max_bytes < 0 {
        return false;
    }
    if (offset & 3) != 0 || (len & 3) != 0 {
        return false;
    }
    if offset > max_bytes {
        return false;
    }
    len <= max_bytes - offset
}

/// Validate a multi-draw command's three parallel spans: equal, non-negative lengths.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (n0 >= 0 && n0 == n1 && n0 == n2),
))]
pub const fn check_multi_draw(n0: i32, n1: i32, n2: i32) -> bool {
    n0 >= 0 && n0 == n1 && n0 == n2
}

/// Advance a `CommandReader` cursor by `bytes` (padded to 8-byte alignment), returning the next
/// cursor or `None` if `at + bytes > total` or `at + padded > total`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            at <= total
            && bytes <= total - at
            && r.unwrap() <= total
            && r.unwrap() >= at + bytes
            && (bytes > 0 ==> r.unwrap() > at)
        ),
))]
pub const fn reader_step(at: usize, bytes: usize, total: usize) -> Option<usize> {
    if at > total || bytes > total - at {
        return None;
    }
    let padded = match align8(bytes) {
        Some(v) => v,
        None => return None,
    };
    if padded > total - at {
        return None;
    }
    Some(at + padded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubling_growth_matches_selfcheck() {
        let mut a = CommandArena::new(64);
        assert_eq!(a.cap, 64);
        for _ in 0..100 {
            let p1 = a.reserve(8); // opcode
            assert_eq!(p1.ok, 1);
            let p2 = a.reserve(16); // DrawCmd
            assert_eq!(p2.ok, 1);
        }
        assert!(a.len <= 25_600);
        assert!(a.growths <= 9);
        let span = a.take_pending();
        assert_eq!(span.start, 0);
        assert_eq!(span.len as usize, a.len);
        let span2 = a.take_pending();
        assert_eq!(span2.len, 0);
        a.reset();
        assert_eq!(a.len, 0);
        assert_eq!(a.sent, 0);
        assert!(!a.faulted);
    }

    #[test]
    fn alignment_and_validation_edges() {
        assert_eq!(align8(0), Some(0));
        assert_eq!(align8(1), Some(8));
        assert_eq!(align8(8), Some(8));
        assert_eq!(align8(9), Some(16));
        assert_eq!(align8(MAX_ARENA_BYTES + 1), None);

        assert!(check_push_constants(0, 128, 128));
        assert!(!check_push_constants(-4, 4, 128));
        assert!(!check_push_constants(2, 4, 128));
        assert!(!check_push_constants(0, 6, 128));
        assert!(!check_push_constants(124, 8, 128));
        assert!(!check_push_constants(i32::MAX, 4, 128));

        assert!(check_multi_draw(3, 3, 3));
        assert!(!check_multi_draw(3, 2, 3));
        assert!(!check_multi_draw(-1, -1, -1));

        assert_eq!(reader_step(0, 4, 8), Some(8));
        assert_eq!(reader_step(0, 9, 12), None);
    }
}
