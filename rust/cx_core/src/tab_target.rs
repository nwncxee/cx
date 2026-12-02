//! Verified tab-target candidate filtering, stable ring cycle, cast verdicts, and layout geometry (`TabTargetCore.cs`).

use crate::camera_drive::{clamp_f32, max_f32, round_ties_even_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CANDIDATES: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_CREATURE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_ITEM: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_TRIGGER: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_PLACEABLE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_DOOR: u8 = 10;

pub const FRAME_BASE_W: f32 = 240.0;
pub const FRAME_BASE_H: f32 = 58.0;
pub const FRAME_DEFAULT_TOP: f32 = 24.0;
pub const FRAME_PAD: f32 = 7.0;
pub const FRAME_ACCENT_W: f32 = 3.0;
pub const FRAME_CLOSE_BASE: f32 = 18.0;
pub const FRAME_PORTRAIT_BASE_H: f32 = 44.0;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastMode {
    Normal = 0,
    Quick = 1,
    Preview = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastEvent {
    Open = 0,
    Release = 1,
    Cancel = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastVerdict {
    LeaveUp = 0,
    FireAtLock = 1,
    FireAtCursor = 2,
    Cancel = 3,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickVerdict {
    Vanilla = 0,
    LockOnly = 1,
    LockAndVanilla = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReason {
    None = 0,
    Dead = 1,
    Filter = 2,
    OffScreen = 3,
    OutOfCombat = 4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Candidate {
    pub id: u32,
    pub screen_dist: f32,
    pub range: f32,
    pub hostile: u8,
    pub kind: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameRects {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub accent_x0: f32,
    pub accent_x1: f32,
    pub portrait_x: f32,
    pub portrait_y: f32,
    pub portrait_w: f32,
    pub portrait_h: f32,
    pub text_x: f32,
    pub text_right: f32,
    pub close_x: f32,
    pub close_y: f32,
    pub close_size: f32,
    pub has_portrait: u8,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExCastMode(CastMode);

#[verifier::external_type_specification]
pub struct ExCastEvent(CastEvent);

#[verifier::external_type_specification]
pub struct ExCastVerdict(CastVerdict);

#[verifier::external_type_specification]
pub struct ExClickVerdict(ClickVerdict);

#[verifier::external_type_specification]
pub struct ExDropReason(DropReason);

#[verifier::external_type_specification]
pub struct ExCandidate(Candidate);

#[verifier::external_type_specification]
pub struct ExFrameRects(FrameRects);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == TYPE_CREATURE && dead ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && hostile_only && !hostile ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && !(hostile_only && !hostile) && !hostile && already_locked ==> r == ClickVerdict::Vanilla,
        (kind == TYPE_PLACEABLE || kind == TYPE_DOOR) && (!objects || already_locked) ==> r == ClickVerdict::Vanilla,
        (kind != TYPE_CREATURE && kind != TYPE_PLACEABLE && kind != TYPE_DOOR) ==> r == ClickVerdict::Vanilla,
        r != ClickVerdict::Vanilla ==> (r == if action_held { ClickVerdict::LockAndVanilla } else { ClickVerdict::LockOnly }),
))]
pub const fn click(
    kind: u8,
    dead: bool,
    hostile: bool,
    hostile_only: bool,
    objects: bool,
    already_locked: bool,
    action_held: bool,
) -> ClickVerdict {
    if kind == TYPE_CREATURE {
        if dead || (hostile_only && !hostile) || (!hostile && already_locked) {
            return ClickVerdict::Vanilla;
        }
        return if action_held {
            ClickVerdict::LockAndVanilla
        } else {
            ClickVerdict::LockOnly
        };
    }
    if kind == TYPE_PLACEABLE || kind == TYPE_DOOR {
        if !objects || already_locked {
            return ClickVerdict::Vanilla;
        }
        return if action_held {
            ClickVerdict::LockAndVanilla
        } else {
            ClickVerdict::LockOnly
        };
    }
    ClickVerdict::Vanilla
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ev == CastEvent::Cancel ==> r == CastVerdict::Cancel,
        ev != CastEvent::Cancel && mode == CastMode::Normal ==> r == CastVerdict::LeaveUp,
        ev != CastEvent::Cancel && mode == CastMode::Quick ==> (
            r == if ev == CastEvent::Open && has_lock && takes_object { CastVerdict::FireAtLock } else { CastVerdict::LeaveUp }
        ),
        ev != CastEvent::Cancel && mode == CastMode::Preview ==> (
            r == if ev == CastEvent::Release {
                if has_lock && takes_object { CastVerdict::FireAtLock } else { CastVerdict::FireAtCursor }
            } else {
                CastVerdict::LeaveUp
            }
        ),
))]
pub const fn decide(
    mode: CastMode,
    has_lock: bool,
    takes_object: bool,
    ev: CastEvent,
) -> CastVerdict {
    match ev {
        CastEvent::Cancel => CastVerdict::Cancel,
        _ => match mode {
            CastMode::Quick => match ev {
                CastEvent::Open if has_lock && takes_object => CastVerdict::FireAtLock,
                _ => CastVerdict::LeaveUp,
            },
            CastMode::Preview => match ev {
                CastEvent::Release if has_lock && takes_object => CastVerdict::FireAtLock,
                CastEvent::Release => CastVerdict::FireAtCursor,
                _ => CastVerdict::LeaveUp,
            },
            CastMode::Normal => CastVerdict::LeaveUp,
        },
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == TYPE_CREATURE && dead ==> r == DropReason::Dead,
        !(kind == TYPE_CREATURE && dead) && kind == TYPE_CREATURE && hostile_only && !hostile ==> r == DropReason::Filter,
        !(kind == TYPE_CREATURE && (dead || (hostile_only && !hostile))) && !in_view ==> r == DropReason::OffScreen,
        (r == DropReason::None) <==> (!(kind == TYPE_CREATURE && dead) && !(kind == TYPE_CREATURE && hostile_only && !hostile) && in_view && !timed_out),
))]
pub const fn should_drop_with_timeout(
    kind: u8,
    dead: bool,
    hostile: bool,
    hostile_only: bool,
    in_view: bool,
    timed_out: bool,
) -> DropReason {
    if kind == TYPE_CREATURE && dead {
        return DropReason::Dead;
    }
    if kind == TYPE_CREATURE && hostile_only && !hostile {
        return DropReason::Filter;
    }
    if !in_view {
        return DropReason::OffScreen;
    }
    if timed_out {
        return DropReason::OutOfCombat;
    }
    DropReason::None
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn should_drop(
    kind: u8,
    dead: bool,
    hostile: bool,
    hostile_only: bool,
    in_view: bool,
    in_combat: bool,
    idle_ms: i64,
    clear_after_sec: f32,
) -> DropReason {
    let timed_out = !in_combat && clear_after_sec > 0.0 && idle_ms >= (clear_after_sec * 1000.0) as i64;
    should_drop_with_timeout(kind, dead, hostile, hostile_only, in_view, timed_out)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        id == 0 ==> !r,
        id != 0 && kind == TYPE_CREATURE ==> (r <==> (!hostile_only || hostile)),
        id != 0 && kind != TYPE_CREATURE ==> (r <==> (objects && (kind == TYPE_PLACEABLE || kind == TYPE_DOOR))),
))]
pub const fn passes_kind(
    id: u32,
    kind: u8,
    hostile: bool,
    hostile_only: bool,
    objects: bool,
) -> bool {
    if id == 0 {
        return false;
    }
    if kind == TYPE_CREATURE {
        return !hostile_only || hostile;
    }
    objects && (kind == TYPE_PLACEABLE || kind == TYPE_DOOR)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn passes(c: &Candidate, hostile_only: bool, objects: bool, max_range: f32) -> bool {
    c.range <= max_range && passes_kind(c.id, c.kind, c.hostile != 0, hostile_only, objects)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        id == 0 ==> r == -1,
        r >= -1,
        r >= 0 ==> (r as usize) < ring@.len(),
        r >= 0 ==> ring[r as int] == id,
))]
pub fn index_of_ring(ring: &[u32], count: usize, id: u32) -> i32 {
    if id == 0 {
        return -1;
    }
    let len = ring.len();
    let limit = if count < len { count } else { len };
    let mut i: usize = 0;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit <= ring@.len(),
                len == ring@.len(),
                id != 0,
            ]);
            verus_builtin::decreases(limit - i);
        });
        if ring[i] == id {
            return if i <= (i32::MAX as usize) {
                i as i32
            } else {
                -1
            };
        }
        i += 1;
    }
    -1
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cycle(
    live: &[Candidate],
    hostile_only: bool,
    objects: bool,
    max_range: f32,
    held: u32,
    reverse: bool,
    ring: &mut [u32],
    ring_count: &mut usize,
) -> u32 {
    let mut ok = [Candidate::default(); MAX_CANDIDATES];
    let mut n: usize = 0;
    let mut i: usize = 0;
    while i < live.len() && n < MAX_CANDIDATES {
        if passes(&live[i], hostile_only, objects, max_range) {
            ok[n] = live[i];
            n += 1;
        }
        i += 1;
    }
    if n == 0 {
        return held;
    }
    for i in 1..n {
        let c = ok[i];
        let mut j = i as isize - 1;
        while j >= 0 && ok[j as usize].screen_dist > c.screen_dist {
            ok[(j + 1) as usize] = ok[j as usize];
            j -= 1;
        }
        ok[(j + 1) as usize] = c;
    }

    if *ring_count > ring.len() {
        *ring_count = ring.len();
    }
    let mut at = index_of_ring(ring, *ring_count, held);
    if held == 0 || at < 0 {
        *ring_count = 0;
        let mut k = 0;
        while k < n && *ring_count < ring.len() {
            ring[*ring_count] = ok[k].id;
            *ring_count += 1;
            k += 1;
        }
        at = index_of_ring(ring, *ring_count, held);
        if at < 0 {
            return if *ring_count > 0 { ring[0] } else { held };
        }
    } else {
        let mut k = 0;
        while k < n && *ring_count < ring.len() {
            if index_of_ring(ring, *ring_count, ok[k].id) < 0 {
                ring[*ring_count] = ok[k].id;
                *ring_count += 1;
            }
            k += 1;
        }
    }

    let rc = *ring_count;
    if rc == 0 {
        return held;
    }
    let rc_i = rc as i32;
    let mut step = 1usize;
    while step < rc {
        let s = step as i32;
        let raw = if reverse { at - s } else { at + s };
        let idx = ((raw % rc_i) + rc_i) % rc_i;
        let id = ring[idx as usize];
        let mut m = 0;
        while m < n {
            if ok[m].id == id {
                return id;
            }
            m += 1;
        }
        step += 1;
    }
    held
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn idle_remaining(in_combat: bool, idle_ms: i64, clear_after_sec: f32) -> f32 {
    if in_combat || clear_after_sec <= 0.0 || idle_ms <= 0 {
        return 1.0;
    }
    let total = clear_after_sec * 1000.0;
    clamp_f32(1.0 - (idle_ms as f32) / total, 0.0, 1.0)
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn layout_frame(
    vw: f32,
    vh: f32,
    scale: f32,
    placed: bool,
    saved_x: f32,
    saved_y: f32,
    has_portrait: bool,
    portrait_aspect: f32,
) -> FrameRects {
    let s = if scale > 0.0 { scale } else { 1.0 };
    let mut w = round_ties_even_f32(FRAME_BASE_W * s);
    let mut h = round_ties_even_f32(FRAME_BASE_H * s);
    if vw > 0.0 && w > vw {
        w = vw;
    }
    if vh > 0.0 && h > vh {
        h = vh;
    }
    let pad = round_ties_even_f32(FRAME_PAD * s);
    let accent = max_f32(2.0, round_ties_even_f32(FRAME_ACCENT_W * s));
    let close = round_ties_even_f32(FRAME_CLOSE_BASE * s);
    let mut x = if placed {
        saved_x
    } else {
        round_ties_even_f32((vw - w) * 0.5)
    };
    let mut y = if placed {
        saved_y
    } else {
        round_ties_even_f32(FRAME_DEFAULT_TOP * s)
    };
    x = clamp_f32(x, 0.0, max_f32(0.0, vw - w));
    y = clamp_f32(y, 0.0, max_f32(0.0, vh - h));
    let accent_x0 = x + 3.0;
    let accent_x1 = accent_x0 + accent;
    let content_left = accent_x1 + pad;
    let ph = round_ties_even_f32(FRAME_PORTRAIT_BASE_H * s);
    let pw = round_ties_even_f32(ph * portrait_aspect);
    let px = content_left;
    let py = y + round_ties_even_f32((h - ph) * 0.5);
    let text_x = if has_portrait { px + pw + pad } else { content_left };
    let close_x = x + w - pad - close;
    let close_y = y + pad;
    let text_right = close_x - round_ties_even_f32(4.0 * s);
    FrameRects {
        x,
        y,
        w,
        h,
        accent_x0,
        accent_x1,
        portrait_x: px,
        portrait_y: py,
        portrait_w: pw,
        portrait_h: ph,
        text_x,
        text_right,
        close_x,
        close_y,
        close_size: close,
        has_portrait: u8::from(has_portrait),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: u32, px: f32, range: f32, hostile: bool, kind: u8) -> Candidate {
        Candidate {
            id,
            screen_dist: px,
            range,
            hostile: u8::from(hostile),
            kind,
        }
    }

    #[test]
    fn tab_target_core_matches_selfcheck() {
        let mut ring = [0u32; MAX_CANDIDATES];
        let mut rc = 0usize;
        let live1 = [
            c(30, 300.0, 5.0, true, TYPE_CREATURE),
            c(10, 100.0, 5.0, true, TYPE_CREATURE),
            c(20, 200.0, 5.0, true, TYPE_CREATURE),
        ];
        assert_eq!(cycle(&live1, true, false, 100.0, 0, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&live1, true, false, 100.0, 10, false, &mut ring, &mut rc), 20);
        assert_eq!(cycle(&live1, true, false, 100.0, 20, false, &mut ring, &mut rc), 30);
        assert_eq!(cycle(&live1, true, false, 100.0, 30, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&live1, true, false, 100.0, 10, true, &mut ring, &mut rc), 30);

        let live2 = [
            c(20, 50.0, 5.0, true, TYPE_CREATURE),
            c(30, 300.0, 5.0, true, TYPE_CREATURE),
            c(10, 100.0, 5.0, true, TYPE_CREATURE),
            c(40, 20.0, 5.0, true, TYPE_CREATURE),
        ];
        assert_eq!(cycle(&live2, true, false, 100.0, 30, false, &mut ring, &mut rc), 40);
        assert_eq!(cycle(&live2, true, false, 100.0, 40, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&[], true, false, 100.0, 10, false, &mut ring, &mut rc), 10);

        assert_eq!(decide(CastMode::Normal, true, true, CastEvent::Open), CastVerdict::LeaveUp);
        assert_eq!(decide(CastMode::Quick, true, true, CastEvent::Open), CastVerdict::FireAtLock);
        assert_eq!(decide(CastMode::Preview, false, false, CastEvent::Release), CastVerdict::FireAtCursor);
        assert_eq!(decide(CastMode::Preview, true, true, CastEvent::Cancel), CastVerdict::Cancel);

        assert_eq!(click(TYPE_CREATURE, false, false, true, false, false, false), ClickVerdict::Vanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, true, false, false, true), ClickVerdict::LockAndVanilla);
        assert_eq!(click(TYPE_DOOR, false, false, true, true, false, false), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_DOOR, false, false, true, true, true, false), ClickVerdict::Vanilla);

        assert_eq!(should_drop(TYPE_CREATURE, true, true, true, true, true, 0, 5.0), DropReason::Dead);
        assert_eq!(should_drop(TYPE_CREATURE, false, true, true, true, false, 5000, 5.0), DropReason::OutOfCombat);
        assert!((idle_remaining(false, 2500, 5.0) - 0.5).abs() < 1e-5);

        let def = layout_frame(1920.0, 1080.0, 1.0, false, 0.0, 0.0, true, 0.64);
        assert_eq!((def.x, def.y, def.w, def.h, def.portrait_w, def.portrait_h), (840.0, 24.0, 240.0, 58.0, 28.0, 44.0));
        let clamped = layout_frame(800.0, 600.0, 1.0, true, 900.0, -50.0, false, 0.64);
        assert_eq!((clamped.x, clamped.y), (560.0, 0.0));
    }
}
