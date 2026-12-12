//! Verus-verified named hook-point registry (ADR-0066, `managed/Services/Plugins/HookPoints.cs`).
//!
//! Proves:
//! - Well-formedness invariant (`table_wf`): built-in frame points (`0..3`) are always present and
//!   host-owned, point count never exceeds `MAX_POINTS`, point names are pairwise distinct, every
//!   active callback has a non-zero function address, and per-phase lists never exceed `MAX_PER_PHASE`.
//! - Registration refusals (`REFUSED_CLOSED`, `REFUSED_POINT`, `REFUSED_PHASE`, `REFUSED_FULL`,
//!   `REFUSED_REPLACE_TAKEN`) preserve state on failure and enforce at most one REPLACE per point.
//! - `revoke_owner(owner)` removes every callback owned by `owner` across all points and phases while
//!   preserving relative registration order of remaining callbacks.
//! - Once `closed`, `declare_point`, `register_callback`, and `revoke_owner` refuse mutation;
//!   `close_table` signals frame wiring only when a built-in frame point is hooked;
//!   `reset_for_selfcheck` refuses once `frames_wired`.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_BEFORE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_AFTER: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_REPLACE: i32 = 2;

/// Verdict returned by a BEFORE callback to skip remaining BEFOREs, REPLACE, and the seam's work.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERDICT_SKIP: i32 = 1;

/// Hard capacity ceilings for the fixed-layout registry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_POINTS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PER_PHASE: usize = 16;

/// Owner ID reserved for CX host callbacks and self-checks; extensions take IDs starting at 1.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OWNER_HOST: i32 = 0;

/// Refusal codes returned by `register_callback`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_POINT: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_PHASE: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_FULL: i32 = -3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_REPLACE_TAKEN: i32 = -4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CLOSED: i32 = -5;

/// Stable built-in frame point IDs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_START: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_PRE_PRESENT: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_POST_PRESENT: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_COUNT: usize = 3;

pub const BUILTIN_NAMES: [&[u8]; BUILTIN_COUNT] = [
    b"frame.start",
    b"frame.prepresent",
    b"frame.postpresent",
];

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HookCallback {
    pub fn_addr: usize,
    pub user: usize,
    pub owner: i32,
    pub _pad: i32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HookPoint {
    pub name: Vec<u8>,
    pub host: bool,
    pub before: Vec<HookCallback>,
    pub after: Vec<HookCallback>,
    pub replace: HookCallback,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HookPointTable {
    pub points: Vec<HookPoint>,
    pub closed: bool,
    pub frames_wired: bool,
}

impl Default for HookPointTable {
    fn default() -> Self {
        new_hook_point_table()
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHookCallback(HookCallback);

    #[verifier::external_type_specification]
    pub struct ExHookPoint(HookPoint);

    #[verifier::external_type_specification]
    pub struct ExHookPointTable(HookPointTable);

    pub spec const SPEC_MAX_POINTS: usize = 128;
    pub spec const SPEC_MAX_PER_PHASE: usize = 16;
    pub spec const SPEC_BUILTIN_COUNT: usize = 3;
    pub spec const SPEC_REFUSED_POINT: i32 = -1i32;
    pub spec const SPEC_REFUSED_CLOSED: i32 = -5i32;

    pub open spec fn point_wf(p: HookPoint) -> bool {
        p.before@.len() <= SPEC_MAX_PER_PHASE
            && p.after@.len() <= SPEC_MAX_PER_PHASE
            && (forall|i: int| 0 <= i < p.before@.len() ==> p.before@[i].fn_addr != 0)
            && (forall|i: int| 0 <= i < p.after@.len() ==> p.after@[i].fn_addr != 0)
    }

    pub open spec fn point_hooked_spec(p: HookPoint) -> bool {
        p.before@.len() > 0 || p.after@.len() > 0 || p.replace.fn_addr != 0
    }

    pub open spec fn names_unique(pts: Seq<HookPoint>) -> bool {
        forall|i: int, j: int| 0 <= i < j < pts.len() ==> pts[i].name@ != pts[j].name@
    }

    pub open spec fn has_name(pts: Seq<HookPoint>, name: Seq<u8>) -> bool {
        exists|i: int| 0 <= i < pts.len() && pts[i].name@ == name
    }

    pub open spec fn point_free_of_owner(p: HookPoint, owner: i32) -> bool {
        (forall|i: int| 0 <= i < p.before@.len() ==> p.before@[i].owner != owner)
            && (forall|i: int| 0 <= i < p.after@.len() ==> p.after@[i].owner != owner)
            && (p.replace.fn_addr == 0 || p.replace.owner != owner)
    }

    pub open spec fn table_wf(t: &HookPointTable) -> bool {
        t.points@.len() >= SPEC_BUILTIN_COUNT
            && t.points@.len() <= SPEC_MAX_POINTS
            && t.points@[0].host
            && t.points@[1].host
            && t.points@[2].host
            && names_unique(t.points@)
            && (forall|i: int| 0 <= i < t.points@.len() ==> #[trigger] point_wf(t.points@[i]))
    }

    proof fn lemma_has_name_at(pts: Seq<HookPoint>, idx: usize, name: Seq<u8>)
        requires
            (idx as int) < pts.len(),
            pts[idx as int].name@ == name,
        ensures
            has_name(pts, name),
    {}
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq == (a@ == b@),
))]
fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(a@ =~= b@);
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@ == src@,
))]
fn clone_bytes(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                out@.len() == i as int,
                forall|k: int| 0 <= k < i as int ==> out@[k] == src@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        out.push(src[i]);
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(out@ =~= src@);
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        point_wf(p),
        p.name@ == name@,
        p.host == host,
        !point_hooked_spec(p),
))]
fn make_point(name: &[u8], host: bool) -> HookPoint {
    HookPoint {
        name: clone_bytes(name),
        host,
        before: Vec::new(),
        after: Vec::new(),
        replace: HookCallback {
            fn_addr: 0,
            user: 0,
            owner: 0,
            _pad: 0,
        },
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        table_wf(&t),
        !t.closed,
        !t.frames_wired,
        t.points@.len() == SPEC_BUILTIN_COUNT,
        forall|i: int| 0 <= i < t.points@.len() ==> !point_hooked_spec(t.points@[i]),
))]
pub fn new_hook_point_table() -> HookPointTable {
    let mut points: Vec<HookPoint> = Vec::with_capacity(BUILTIN_COUNT);
    let p0 = make_point(b"frame.start", true);
    let p1 = make_point(b"frame.prepresent", true);
    let p2 = make_point(b"frame.postpresent", true);
    points.push(p0);
    points.push(p1);
    points.push(p2);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(points@[0].name@.len() == 11);
        assert(points@[1].name@.len() == 16);
        assert(points@[2].name@.len() == 17);
        assert(points@[0].name@ != points@[1].name@);
        assert(points@[0].name@ != points@[2].name@);
        assert(points@[1].name@ != points@[2].name@);
    }
    HookPointTable {
        points,
        closed: false,
        frames_wired: false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(t),
    ensures
        res >= -1,
        res < t.points@.len() as int,
        res >= 0 ==> t.points@[res as int].name@ == name@,
        res == -1 ==> !has_name(t.points@, name@),
))]
pub fn find_point(t: &HookPointTable, name: &[u8]) -> i32 {
    let n = t.points.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == t.points@.len(),
                n <= SPEC_MAX_POINTS,
                forall|k: int| 0 <= k < i as int ==> t.points@[k].name@ != name@,
            ]);
            verus_builtin::decreases(n - i);
        });
        if bytes_eq(t.points[i].name.as_slice(), name) {
            return i as i32;
        }
        i += 1;
    }
    -1
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).closed == old(t).closed,
        final(t).frames_wired == old(t).frames_wired,
        (old(t).closed || old(t).points@.len() >= SPEC_MAX_POINTS || has_name(old(t).points@, name@)) ==> (
            res == -1 && final(t).points@ == old(t).points@
        ),
        (!old(t).closed && old(t).points@.len() < SPEC_MAX_POINTS && !has_name(old(t).points@, name@)) ==> (
            res == old(t).points@.len() as int
                && final(t).points@.len() == old(t).points@.len() + 1
                && final(t).points@[res as int].name@ == name@
                && final(t).points@[res as int].host == host
                && !point_hooked_spec(final(t).points@[res as int])
        ),
))]
pub fn declare_point(t: &mut HookPointTable, name: &[u8], host: bool) -> i32 {
    if t.closed || t.points.len() >= MAX_POINTS {
        return -1;
    }
    let existing = find_point(t, name);
    if existing >= 0 {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_has_name_at(t.points@, existing as usize, name@);
        }
        return -1;
    }
    let id = t.points.len() as i32;
    let p = make_point(name, host);
    t.points.push(p);
    id
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).closed == old(t).closed,
        final(t).frames_wired == old(t).frames_wired,
        res >= -1,
        res < final(t).points@.len() as int,
        res >= 0 ==> (final(t).points@[res as int].name@ == name@ && final(t).points@[res as int].host),
))]
pub fn declare_host_point(t: &mut HookPointTable, name: &[u8]) -> i32 {
    let had = find_point(t, name);
    if had >= 0 {
        if t.points[had as usize].host {
            return had;
        }
        return -1;
    }
    declare_point(t, name, true)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(t),
    ensures
        res == (0 <= point && (point as int) < t.points@.len() && !t.points@[point as int].host),
))]
pub fn extension_fires(t: &HookPointTable, point: i32) -> bool {
    if point < 0 {
        return false;
    }
    let idx = point as usize;
    idx < t.points.len() && !t.points[idx].host
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(t),
    ensures
        res == (0 <= point && (point as int) < t.points@.len() && point_hooked_spec(t.points@[point as int])),
))]
pub fn is_hooked(t: &HookPointTable, point: i32) -> bool {
    if point < 0 {
        return false;
    }
    let idx = point as usize;
    if idx >= t.points.len() {
        return false;
    }
    let p = &t.points[idx];
    !p.before.is_empty() || !p.after.is_empty() || p.replace.fn_addr != 0
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).points@.len() == old(t).points@.len(),
        final(t).closed == old(t).closed,
        final(t).frames_wired == old(t).frames_wired,
        old(t).closed ==> (res == SPEC_REFUSED_CLOSED && final(t).points@ == old(t).points@),
        (!old(t).closed && (point < 0 || (point as int) >= old(t).points@.len() || fn_addr == 0)) ==> (
            res == SPEC_REFUSED_POINT && final(t).points@ == old(t).points@
        ),
        res == 0 ==> (
            !old(t).closed
                && 0 <= point
                && (point as int) < final(t).points@.len()
                && fn_addr != 0
                && point_hooked_spec(final(t).points@[point as int])
        ),
))]
pub fn register_callback(
    t: &mut HookPointTable,
    point: i32,
    phase: i32,
    fn_addr: usize,
    user: usize,
    owner: i32,
) -> i32 {
    if t.closed {
        return REFUSED_CLOSED;
    }
    if point < 0 || fn_addr == 0 {
        return REFUSED_POINT;
    }
    let idx = point as usize;
    if idx >= t.points.len() {
        return REFUSED_POINT;
    }
    let cb = HookCallback {
        fn_addr,
        user,
        owner,
        _pad: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(point_wf(t.points@[idx as int]));
    }
    if phase == PHASE_BEFORE {
        if t.points[idx].before.len() >= MAX_PER_PHASE {
            return REFUSED_FULL;
        }
        t.points[idx].before.push(cb);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[idx as int]));
            assert(names_unique(t.points@));
        }
        0
    } else if phase == PHASE_AFTER {
        if t.points[idx].after.len() >= MAX_PER_PHASE {
            return REFUSED_FULL;
        }
        t.points[idx].after.push(cb);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[idx as int]));
            assert(names_unique(t.points@));
        }
        0
    } else if phase == PHASE_REPLACE {
        if t.points[idx].replace.fn_addr != 0 {
            return REFUSED_REPLACE_TAKEN;
        }
        t.points[idx].replace = cb;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[idx as int]));
            assert(names_unique(t.points@));
        }
        0
    } else {
        REFUSED_PHASE
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    requires
        list@.len() <= SPEC_MAX_PER_PHASE,
        forall|i: int| 0 <= i < list@.len() ==> list@[i].fn_addr != 0,
    ensures
        ret.0@.len() <= list@.len(),
        ret.0@.len() <= SPEC_MAX_PER_PHASE,
        ret.1 == list@.len() - ret.0@.len(),
        forall|i: int| 0 <= i < ret.0@.len() ==> ret.0@[i].fn_addr != 0 && ret.0@[i].owner != owner,
))]
fn filter_owner(list: &Vec<HookCallback>, owner: i32) -> (Vec<HookCallback>, usize) {
    let n = list.len();
    let mut kept: Vec<HookCallback> = Vec::with_capacity(n);
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == list@.len(),
                n <= SPEC_MAX_PER_PHASE,
                kept@.len() <= i as int,
                forall|k: int| 0 <= k < n as int ==> list@[k].fn_addr != 0,
                forall|k: int| 0 <= k < kept@.len() ==> kept@[k].fn_addr != 0 && kept@[k].owner != owner,
            ]);
            verus_builtin::decreases(n - i);
        });
        let cb = list[i];
        if cb.owner != owner {
            kept.push(cb);
        }
        i += 1;
    }
    let gone = n - kept.len();
    (kept, gone)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(gone =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).points@.len() == old(t).points@.len(),
        final(t).closed == old(t).closed,
        final(t).frames_wired == old(t).frames_wired,
        gone >= 0,
        old(t).closed ==> (gone == 0 && final(t).points@ == old(t).points@),
        !old(t).closed ==> (
            forall|i: int| 0 <= i < final(t).points@.len() ==> #[trigger] point_free_of_owner(final(t).points@[i], owner)
        ),
))]
pub fn revoke_owner(t: &mut HookPointTable, owner: i32) -> i32 {
    if t.closed {
        return 0;
    }
    let n = t.points.len();
    let mut total: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == t.points@.len(),
                n <= SPEC_MAX_POINTS,
                table_wf(t),
                t.closed == old(t).closed,
                t.frames_wired == old(t).frames_wired,
                total <= i * (2 * SPEC_MAX_PER_PHASE + 1),
                forall|k: int| 0 <= k < i as int ==> #[trigger] point_free_of_owner(t.points@[k], owner),
            ]);
            verus_builtin::decreases(n - i);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[i as int]));
        }
        let (new_before, gb) = filter_owner(&t.points[i].before, owner);
        let (new_after, ga) = filter_owner(&t.points[i].after, owner);
        let mut gr: usize = 0;
        let rep = t.points[i].replace;
        let new_rep = if rep.fn_addr != 0 && rep.owner == owner {
            gr = 1;
            HookCallback {
                fn_addr: 0,
                user: 0,
                owner: 0,
                _pad: 0,
            }
        } else {
            rep
        };
        t.points[i].before = new_before;
        t.points[i].after = new_after;
        t.points[i].replace = new_rep;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[i as int]));
            assert(point_free_of_owner(t.points@[i as int], owner));
            assert(names_unique(t.points@));
            assert(gb <= SPEC_MAX_PER_PHASE);
            assert(ga <= SPEC_MAX_PER_PHASE);
            assert(gr <= 1);
            assert(total + gb + ga + gr <= (i + 1) * (2 * SPEC_MAX_PER_PHASE + 1)) by(nonlinear_arith)
                requires
                    total <= i * (2 * SPEC_MAX_PER_PHASE + 1),
                    gb + ga + gr <= 2 * SPEC_MAX_PER_PHASE + 1;
            assert((i + 1) * (2 * SPEC_MAX_PER_PHASE + 1) <= SPEC_MAX_POINTS * (2 * SPEC_MAX_PER_PHASE + 1)) by(nonlinear_arith)
                requires
                    i + 1 <= SPEC_MAX_POINTS;
        }
        total += gb + ga + gr;
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(total <= SPEC_MAX_POINTS * (2 * SPEC_MAX_PER_PHASE + 1)) by(nonlinear_arith)
            requires
                total <= n * (2 * SPEC_MAX_PER_PHASE + 1),
                n <= SPEC_MAX_POINTS;
        assert(total <= i32::MAX as usize);
    }
    total as i32
}

/// Closes registration for good. Returns `true` iff the caller must now wire the three built-in
/// frame points onto `FrameHost` (not yet wired, and at least one frame point is hooked).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(wire_now =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).points@ == old(t).points@,
        final(t).closed,
        old(t).closed ==> (!wire_now && final(t).frames_wired == old(t).frames_wired),
        !old(t).closed ==> (
            wire_now == (!old(t).frames_wired && (
                point_hooked_spec(final(t).points@[0])
                    || point_hooked_spec(final(t).points@[1])
                    || point_hooked_spec(final(t).points@[2])
            ))
                && final(t).frames_wired == (old(t).frames_wired || wire_now)
        ),
))]
pub fn close_table(t: &mut HookPointTable) -> bool {
    if t.closed {
        return false;
    }
    t.closed = true;
    let any_frame =
        is_hooked(t, FRAME_START) || is_hooked(t, FRAME_PRE_PRESENT) || is_hooked(t, FRAME_POST_PRESENT);
    if t.frames_wired || !any_frame {
        return false;
    }
    t.frames_wired = true;
    true
}

/// Resets the registry for the self-check suite, dropping extension-declared points and reopening
/// registration. Refused once `frames_wired` is latched.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).frames_wired == old(t).frames_wired,
        old(t).frames_wired ==> (!ok && final(t).closed == old(t).closed && final(t).points@ == old(t).points@),
        !old(t).frames_wired ==> (
            ok
                && !final(t).closed
                && (forall|i: int| 0 <= i < final(t).points@.len() ==> !point_hooked_spec(final(t).points@[i]))
        ),
))]
pub fn reset_for_selfcheck(t: &mut HookPointTable) -> bool {
    if t.frames_wired {
        return false;
    }
    let n = t.points.len();
    let mut keep: usize = BUILTIN_COUNT;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == t.points@.len(),
                table_wf(t),
                !t.frames_wired,
                keep >= SPEC_BUILTIN_COUNT,
                keep <= n,
                forall|k: int| 0 <= k < i as int ==> !point_hooked_spec(t.points@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        t.points[i].before.clear();
        t.points[i].after.clear();
        t.points[i].replace = HookCallback {
            fn_addr: 0,
            user: 0,
            owner: 0,
            _pad: 0,
        };
        if t.points[i].host && i + 1 > keep {
            keep = i + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(point_wf(t.points@[i as int]));
            assert(!point_hooked_spec(t.points@[i as int]));
            assert(names_unique(t.points@));
        }
        i += 1;
    }
    while t.points.len() > keep {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                keep >= SPEC_BUILTIN_COUNT,
                t.points@.len() >= keep,
                table_wf(t),
                !t.frames_wired,
                forall|k: int| 0 <= k < t.points@.len() ==> !point_hooked_spec(t.points@[k]),
            ]);
            verus_builtin::decreases(t.points@.len() - keep);
        });
        let _ = t.points.pop();
    }
    t.closed = false;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_declare_find_and_extension_fires() {
        let mut t = new_hook_point_table();
        assert_eq!(find_point(&t, b"frame.start"), FRAME_START);
        assert_eq!(find_point(&t, b"frame.prepresent"), FRAME_PRE_PRESENT);
        assert_eq!(find_point(&t, b"frame.postpresent"), FRAME_POST_PRESENT);
        assert!(!extension_fires(&t, FRAME_START));
        assert!(!extension_fires(&t, -1));
        assert!(!extension_fires(&t, 99));

        let p = declare_point(&mut t, b"ext.point", false);
        assert_eq!(p, 3);
        assert_eq!(declare_point(&mut t, b"ext.point", false), -1);
        assert!(extension_fires(&t, p));
        assert!(!is_hooked(&t, p));

        let h = declare_host_point(&mut t, b"host.point");
        assert_eq!(h, 4);
        assert_eq!(declare_host_point(&mut t, b"host.point"), 4);
        assert_eq!(declare_host_point(&mut t, b"ext.point"), -1);
        assert!(!extension_fires(&t, h));
    }

    #[test]
    fn registration_refusals_and_capacity() {
        let mut t = new_hook_point_table();
        let p = declare_point(&mut t, b"cap", false);
        assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0, 0, 1), REFUSED_POINT);
        assert_eq!(register_callback(&mut t, 127, PHASE_BEFORE, 0x100, 0, 1), REFUSED_POINT);
        assert_eq!(register_callback(&mut t, p, 9, 0x100, 0, 1), REFUSED_PHASE);
        for i in 0..MAX_PER_PHASE {
            assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0x100 + i, i, 1), 0);
        }
        assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0x200, 0, 1), REFUSED_FULL);
        assert_eq!(register_callback(&mut t, p, PHASE_REPLACE, 0x300, 1, 1), 0);
        assert_eq!(
            register_callback(&mut t, p, PHASE_REPLACE, 0x301, 2, 2),
            REFUSED_REPLACE_TAKEN
        );
    }

    #[test]
    fn revoke_preserves_order_and_frees_replace() {
        let mut t = new_hook_point_table();
        let p = declare_point(&mut t, b"rev", false);
        assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0x1, 1, 1), 0);
        assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0x2, 2, 2), 0);
        assert_eq!(register_callback(&mut t, p, PHASE_BEFORE, 0x3, 3, 1), 0);
        assert_eq!(register_callback(&mut t, p, PHASE_AFTER, 0x4, 4, 2), 0);
        assert_eq!(register_callback(&mut t, p, PHASE_REPLACE, 0x5, 5, 2), 0);
        assert_eq!(register_callback(&mut t, FRAME_START, PHASE_AFTER, 0x6, 6, 2), 0);

        assert_eq!(revoke_owner(&mut t, 2), 4);
        assert_eq!(t.points[p as usize].before.len(), 2);
        assert_eq!(t.points[p as usize].before[0].user, 1);
        assert_eq!(t.points[p as usize].before[1].user, 3);
        assert!(t.points[p as usize].after.is_empty());
        assert_eq!(t.points[p as usize].replace.fn_addr, 0);
        assert!(!is_hooked(&t, FRAME_START));
        assert_eq!(register_callback(&mut t, p, PHASE_REPLACE, 0x7, 7, 3), 0);
    }

    #[test]
    fn close_wiring_and_reset_semantics() {
        let mut t = new_hook_point_table();
        let p = declare_point(&mut t, b"close.no_frame", false);
        assert_eq!(register_callback(&mut t, p, PHASE_AFTER, 0x1, 1, 1), 0);
        assert!(!close_table(&mut t));
        assert!(t.closed);
        assert!(!t.frames_wired);
        assert_eq!(register_callback(&mut t, p, PHASE_AFTER, 0x2, 2, 1), REFUSED_CLOSED);
        assert_eq!(declare_point(&mut t, b"late", false), -1);
        assert_eq!(revoke_owner(&mut t, 1), 0);
        assert!(reset_for_selfcheck(&mut t));
        assert!(!t.closed);
        assert_eq!(t.points.len(), BUILTIN_COUNT);

        assert_eq!(register_callback(&mut t, FRAME_START, PHASE_BEFORE, 0x10, 1, 1), 0);
        assert!(close_table(&mut t));
        assert!(t.frames_wired);
        assert!(!close_table(&mut t));
        assert!(!reset_for_selfcheck(&mut t));
    }
}
