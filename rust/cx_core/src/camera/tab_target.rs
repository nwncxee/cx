//! Verified tab-target candidate filtering, stable ring cycle, cast verdicts, queue cleanup,
//! and layout geometry (`TabTargetCore.cs`).

use crate::math::{clamp_f32, max_f32, round_ties_even_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CANDIDATES: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7f00_0000;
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

/// Bitmask width covering `actions.2da` rows `0..64` (stock table has 44 rows).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CANCEL_MASK_BITS: u16 = 64;

/// Maximum gap (ms) between two clicks on the same hostile target to count as a double-click attack
/// while `tabtarget.clickattack` is off.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOUBLE_CLICK_MS: u64 = 500;

/// Hold duration (ms) at or above which releasing a target-selection key without casting does not
/// cycle targets (prevents accidental cycling when holding Tab to highlight objects).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELECT_HOLD_MS: u64 = 300;

pub const FRAME_BASE_W: f32 = 240.0;
pub const FRAME_BASE_H: f32 = 58.0;
pub const FRAME_DEFAULT_TOP: f32 = 24.0;
pub const FRAME_PAD: f32 = 7.0;
pub const FRAME_ACCENT_W: f32 = 3.0;
pub const FRAME_CLOSE_BASE: f32 = 18.0;
pub const FRAME_PORTRAIT_BASE_H: f32 = 44.0;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFilter {
    Hostile = 0,
    All = 1,
    Party = 2,
    Friendly = 3,
}

impl TargetFilter {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::All,
            2 => Self::Party,
            3 => Self::Friendly,
            _ => Self::Hostile,
        }
    }

    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::All,
            2 => Self::Party,
            3 => Self::Friendly,
            _ => Self::Hostile,
        }
    }
}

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
    pub party: u8,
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
pub struct ExTargetFilter(TargetFilter);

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
        filter == TargetFilter::Hostile ==> (r <==> hostile),
        filter == TargetFilter::All ==> r,
        filter == TargetFilter::Party ==> (r <==> (party && !hostile)),
        filter == TargetFilter::Friendly ==> (r <==> !hostile),
))]
pub const fn passes_creature_filter(hostile: bool, party: bool, filter: TargetFilter) -> bool {
    match filter {
        TargetFilter::Hostile => hostile,
        TargetFilter::All => true,
        TargetFilter::Party => party && !hostile,
        TargetFilter::Friendly => !hostile,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (last_id != 0 && last_id == id && elapsed_ms <= window_ms),
))]
pub const fn is_double_click_hit(last_id: u32, id: u32, elapsed_ms: u64, window_ms: u64) -> bool {
    last_id != 0 && last_id == id && elapsed_ms <= window_ms
}

/// Temporary cast-mode flip while holding a target-selection key (`CycleKey` or `AllyKey`):
/// automatic modes (`Quick`, `Preview`) drop to `Normal` (manual targeting without breaking lock),
/// and `Normal` promotes to `Quick` (auto-cast at lock).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !select_key_held ==> r == mode,
        select_key_held && mode == CastMode::Normal ==> r == CastMode::Quick,
        select_key_held && (mode == CastMode::Quick || mode == CastMode::Preview) ==> r == CastMode::Normal,
))]
pub const fn effective_cast_mode(mode: CastMode, select_key_held: bool) -> CastMode {
    if !select_key_held {
        return mode;
    }
    match mode {
        CastMode::Normal => CastMode::Quick,
        CastMode::Quick | CastMode::Preview => CastMode::Normal,
    }
}

/// Whether releasing a target-selection key should cycle targets: only short taps that were not
/// consumed as a manual/auto cast modifier while held.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!used_as_modifier && held_ms < hold_threshold_ms),
))]
pub const fn should_cycle_on_release(
    used_as_modifier: bool,
    held_ms: u64,
    hold_threshold_ms: u64,
) -> bool {
    !used_as_modifier && held_ms < hold_threshold_ms
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == TYPE_CREATURE && dead ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Hostile && !hostile ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Party && (!party || hostile) ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Friendly && hostile ==> r == ClickVerdict::Vanilla,
        kind == TYPE_CREATURE && !dead && hostile && (filter == TargetFilter::Hostile || filter == TargetFilter::All) ==> (
            r == if action_held || click_attack || (already_locked && double_click) { ClickVerdict::LockAndVanilla } else { ClickVerdict::LockOnly }
        ),
        kind == TYPE_CREATURE && !dead && !hostile && (filter == TargetFilter::All || filter == TargetFilter::Friendly || (filter == TargetFilter::Party && party)) ==> (
            r == if already_locked {
                ClickVerdict::Vanilla
            } else if action_held {
                ClickVerdict::LockAndVanilla
            } else {
                ClickVerdict::LockOnly
            }
        ),
        (kind == TYPE_PLACEABLE || kind == TYPE_DOOR) ==> (
            r == if !objects || already_locked {
                ClickVerdict::Vanilla
            } else if action_held {
                ClickVerdict::LockAndVanilla
            } else {
                ClickVerdict::LockOnly
            }
        ),
        (kind != TYPE_CREATURE && kind != TYPE_PLACEABLE && kind != TYPE_DOOR) ==> r == ClickVerdict::Vanilla,
))]
pub const fn click(
    kind: u8,
    dead: bool,
    hostile: bool,
    party: bool,
    filter: TargetFilter,
    objects: bool,
    already_locked: bool,
    double_click: bool,
    action_held: bool,
    click_attack: bool,
) -> ClickVerdict {
    if kind == TYPE_CREATURE {
        if dead || !passes_creature_filter(hostile, party, filter) {
            return ClickVerdict::Vanilla;
        }
        if hostile {
            return if action_held || click_attack || (already_locked && double_click) {
                ClickVerdict::LockAndVanilla
            } else {
                ClickVerdict::LockOnly
            };
        }
        if already_locked {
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
            r == if ev == CastEvent::Open && has_lock && takes_object && !(manual_area && allows_ground) {
                CastVerdict::FireAtLock
            } else {
                CastVerdict::LeaveUp
            }
        ),
        ev != CastEvent::Cancel && mode == CastMode::Preview ==> (
            r == if ev == CastEvent::Release {
                if has_lock && takes_object && !(manual_area && allows_ground) {
                    CastVerdict::FireAtLock
                } else {
                    CastVerdict::FireAtCursor
                }
            } else {
                CastVerdict::LeaveUp
            }
        ),
))]
pub const fn decide(
    mode: CastMode,
    has_lock: bool,
    takes_object: bool,
    allows_ground: bool,
    manual_area: bool,
    ev: CastEvent,
) -> CastVerdict {
    let fire_object = takes_object && !(manual_area && allows_ground);
    match ev {
        CastEvent::Cancel => CastVerdict::Cancel,
        _ => match mode {
            CastMode::Quick => match ev {
                CastEvent::Open if has_lock && fire_object => CastVerdict::FireAtLock,
                _ => CastVerdict::LeaveUp,
            },
            CastMode::Preview => match ev {
                CastEvent::Release if has_lock && fire_object => CastVerdict::FireAtLock,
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
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Hostile && !hostile ==> r == DropReason::Filter,
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Party && (!party || hostile) ==> r == DropReason::Filter,
        kind == TYPE_CREATURE && !dead && filter == TargetFilter::Friendly && hostile ==> r == DropReason::Filter,
        allow_offscreen ==> r != DropReason::OffScreen,
        !allow_offscreen && !in_view && !(kind == TYPE_CREATURE && dead) && !(kind == TYPE_CREATURE && ((filter == TargetFilter::Hostile && !hostile) || (filter == TargetFilter::Party && (!party || hostile)) || (filter == TargetFilter::Friendly && hostile))) ==> r == DropReason::OffScreen,
        (allow_offscreen || in_view) && timed_out && !(kind == TYPE_CREATURE && dead) && !(kind == TYPE_CREATURE && ((filter == TargetFilter::Hostile && !hostile) || (filter == TargetFilter::Party && (!party || hostile)) || (filter == TargetFilter::Friendly && hostile))) ==> r == DropReason::OutOfCombat,
        (r == DropReason::None) <==> (
            !(kind == TYPE_CREATURE && dead)
                && !(kind == TYPE_CREATURE && ((filter == TargetFilter::Hostile && !hostile) || (filter == TargetFilter::Party && (!party || hostile)) || (filter == TargetFilter::Friendly && hostile)))
                && (allow_offscreen || in_view)
                && !timed_out
        ),
))]
pub const fn should_drop_with_timeout(
    kind: u8,
    dead: bool,
    hostile: bool,
    party: bool,
    filter: TargetFilter,
    in_view: bool,
    allow_offscreen: bool,
    timed_out: bool,
) -> DropReason {
    if kind == TYPE_CREATURE && dead {
        return DropReason::Dead;
    }
    if kind == TYPE_CREATURE && !passes_creature_filter(hostile, party, filter) {
        return DropReason::Filter;
    }
    if !allow_offscreen && !in_view {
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
    party: bool,
    filter: TargetFilter,
    in_view: bool,
    allow_offscreen: bool,
    in_combat: bool,
    idle_ms: i64,
    clear_after_sec: f32,
) -> DropReason {
    let timed_out = !in_combat && clear_after_sec > 0.0 && idle_ms >= (clear_after_sec * 1000.0) as i64;
    should_drop_with_timeout(kind, dead, hostile, party, filter, in_view, allow_offscreen, timed_out)
}

/// Whether the player's current attack target (`ai_target`) should take the tab-target lock.
///
/// Fires only on an attack-target transition (`ai_target != prev_ai_target`) when `auto_target`
/// is enabled, the filter permits hostile targeting (`Hostile` or `All`), and `ai_target` passes
/// kind/filter rules. Replaces the lock only when nothing is locked, the lock still holds
/// `prev_ai_target`, or the current lock was itself auto-acquired — preserving any explicit
/// manual lock (such as an ally or secondary spell target) and any manual Clear on the same
/// attack target.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !auto_target ==> r == 0,
        ai_target == 0 || ai_target == OBJECT_INVALID ==> r == 0,
        ai_target == cur_lock ==> r == 0,
        ai_target == prev_ai_target ==> r == 0,
        (filter != TargetFilter::Hostile && filter != TargetFilter::All) ==> r == 0,
        (ai_target_kind == TYPE_CREATURE && filter == TargetFilter::Hostile && !ai_target_hostile) ==> r == 0,
        (ai_target_kind != TYPE_CREATURE && !(objects && (ai_target_kind == TYPE_PLACEABLE || ai_target_kind == TYPE_DOOR))) ==> r == 0,
        (cur_lock != 0 && cur_lock != prev_ai_target && !cur_lock_auto) ==> r == 0,
        (auto_target
            && ai_target != 0
            && ai_target != OBJECT_INVALID
            && ai_target != cur_lock
            && ai_target != prev_ai_target
            && (filter == TargetFilter::Hostile || filter == TargetFilter::All)
            && ((ai_target_kind == TYPE_CREATURE && (filter == TargetFilter::All || ai_target_hostile))
                || (ai_target_kind != TYPE_CREATURE && objects && (ai_target_kind == TYPE_PLACEABLE || ai_target_kind == TYPE_DOOR)))
            && (cur_lock == 0 || cur_lock == prev_ai_target || cur_lock_auto))
            ==> r == ai_target,
))]
pub const fn follow_attack_target(
    auto_target: bool,
    filter: TargetFilter,
    objects: bool,
    cur_lock: u32,
    cur_lock_auto: bool,
    prev_ai_target: u32,
    ai_target: u32,
    ai_target_kind: u8,
    ai_target_hostile: bool,
) -> u32 {
    if !auto_target || ai_target == 0 || ai_target == OBJECT_INVALID {
        return 0;
    }
    if ai_target == cur_lock || ai_target == prev_ai_target {
        return 0;
    }
    match filter {
        TargetFilter::Hostile | TargetFilter::All => {}
        TargetFilter::Party | TargetFilter::Friendly => return 0,
    }
    if !passes_kind(ai_target, ai_target_kind, ai_target_hostile, false, filter, objects) {
        return 0;
    }
    if cur_lock != 0 && cur_lock != prev_ai_target && !cur_lock_auto {
        return 0;
    }
    ai_target
}

/// Whether dropping a locked target should automatically acquire the next hostile enemy.
///
/// Only triggers when `auto_target` is enabled, the drop reason is `Dead`, the dropped target
/// was a hostile creature, and the active filter permits hostile creatures (`Hostile` or `All`).
/// Never triggers on off-screen drops, out-of-combat timeouts, filter changes, or dead allies.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (auto_target
            && drop_reason == DropReason::Dead
            && kind == TYPE_CREATURE
            && hostile
            && (filter == TargetFilter::Hostile || filter == TargetFilter::All)),
))]
pub const fn should_auto_retarget_on_drop(
    auto_target: bool,
    drop_reason: DropReason,
    kind: u8,
    hostile: bool,
    filter: TargetFilter,
) -> bool {
    if !auto_target || kind != TYPE_CREATURE || !hostile {
        return false;
    }
    match drop_reason {
        DropReason::Dead => match filter {
            TargetFilter::Hostile | TargetFilter::All => true,
            TargetFilter::Party | TargetFilter::Friendly => false,
        },
        _ => false,
    }
}

/// Choose the next hostile creature to auto-lock when the current hostile target dies.
///
/// Candidates must be living hostile creatures within `max_range` (excluding `exclude_id`).
/// Bit `i` of `combat_mask` indicates that `live[i]` is currently in combat: enemies already
/// engaged in combat win over idle ones, breaking ties by closest world `range` and then
/// closest `screen_dist`. Returns `0` when no hostile candidate qualifies.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pick_nearest_hostile(
    live: &[Candidate],
    combat_mask: u64,
    max_range: f32,
    exclude_id: u32,
) -> u32 {
    let mut best_id: u32 = 0;
    let mut best_combat = false;
    let mut best_range = f32::INFINITY;
    let mut best_screen = f32::INFINITY;
    let mut i: usize = 0;
    while i < live.len() {
        let c = &live[i];
        if c.id != 0
            && c.id != OBJECT_INVALID
            && c.id != exclude_id
            && c.kind == TYPE_CREATURE
            && c.hostile != 0
            && c.range <= max_range
        {
            let in_combat = i < 64 && ((combat_mask >> (i as u64)) & 1u64) != 0;
            let better = if best_id == 0 {
                true
            } else if in_combat != best_combat {
                in_combat
            } else if c.range != best_range {
                c.range < best_range
            } else {
                c.screen_dist < best_screen || best_screen.is_nan()
            };
            if better {
                best_id = c.id;
                best_combat = in_combat;
                best_range = c.range;
                best_screen = c.screen_dist;
            }
        }
        i += 1;
    }
    best_id
}

/// Data-driven classification of `actions.2da` `LABEL` entries whose queued actions should cancel
/// when their locked target dies or becomes invalid.
///
/// `AttackObject` is intentionally excluded: the server updates `ACTION_ATTACKOBJECT` targets
/// in-place via `ChangeAttackTarget` for Cleave, Great Cleave, Circle Kick, and melee auto-retarget
/// without refreshing the client action-queue button's `targetId`, and cancelling `AttackObject`
/// calls `CNWSCombatRound::RemoveAllActions`/`ClearAllAttacks`. Server `AIActionAttackObject`
/// already validates target death and visibility before moving or swinging. Special-attack queue
/// buttons are likewise server-owned (`UpdateSpecialAttacks` leaves `targetId` as `OBJECT_INVALID`,
/// and `ChangeAttackTarget(OBJECT_INVALID)` clears them when combat ends).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_cancelable_action_label(label: &[u8]) -> bool {
    const CANCELABLE_LABELS: [&[u8]; 6] = [
        b"CastSpell",
        b"AnimalEmpathy",
        b"Taunt",
        b"ItemCastSpell",
        b"CounterSpell",
        b"Heal",
    ];
    let mut i = 0usize;
    while i < CANCELABLE_LABELS.len() {
        if label.eq_ignore_ascii_case(CANCELABLE_LABELS[i]) {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!cancelable || row >= CANCEL_MASK_BITS) ==> r == mask,
        (cancelable && row < CANCEL_MASK_BITS) ==> r == (mask | (1u64 << (row as u64))),
))]
pub const fn cancel_mask_with_row(mask: u64, row: u16, cancelable: bool) -> u64 {
    if cancelable && row < CANCEL_MASK_BITS {
        mask | (1u64 << (row as u64))
    } else {
        mask
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cancel_mask_add_label(mask: u64, row: u16, label: &[u8]) -> u64 {
    cancel_mask_with_row(mask, row, is_cancelable_action_label(label))
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        invalid_target_id == 0 || invalid_target_id == OBJECT_INVALID ==> !r,
        target_id != invalid_target_id ==> !r,
        (invalid_target_id != 0 && invalid_target_id != OBJECT_INVALID && target_id == invalid_target_id) ==> (
            r <==> (action_type < CANCEL_MASK_BITS && ((cancel_mask >> (action_type as u64)) & 1u64) != 0)
        ),
))]
pub const fn should_cancel_queued_action(
    action_type: u16,
    cancel_mask: u64,
    target_id: u32,
    invalid_target_id: u32,
) -> bool {
    if invalid_target_id == 0 || invalid_target_id == OBJECT_INVALID || target_id != invalid_target_id {
        return false;
    }
    action_type < CANCEL_MASK_BITS && ((cancel_mask >> (action_type as u64)) & 1u64) != 0
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        id == 0 ==> !r,
        id != 0 && kind == TYPE_CREATURE && filter == TargetFilter::Hostile ==> (r <==> hostile),
        id != 0 && kind == TYPE_CREATURE && filter == TargetFilter::All ==> r,
        id != 0 && kind == TYPE_CREATURE && filter == TargetFilter::Party ==> (r <==> (party && !hostile)),
        id != 0 && kind == TYPE_CREATURE && filter == TargetFilter::Friendly ==> (r <==> !hostile),
        id != 0 && kind != TYPE_CREATURE ==> (r <==> (objects && (kind == TYPE_PLACEABLE || kind == TYPE_DOOR))),
))]
pub const fn passes_kind(
    id: u32,
    kind: u8,
    hostile: bool,
    party: bool,
    filter: TargetFilter,
    objects: bool,
) -> bool {
    if id == 0 {
        return false;
    }
    if kind == TYPE_CREATURE {
        return passes_creature_filter(hostile, party, filter);
    }
    objects && (kind == TYPE_PLACEABLE || kind == TYPE_DOOR)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn passes(c: &Candidate, filter: TargetFilter, objects: bool, max_range: f32) -> bool {
    c.range <= max_range && passes_kind(c.id, c.kind, c.hostile != 0, c.party != 0, filter, objects)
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
    filter: TargetFilter,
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
        if passes(&live[i], filter, objects, max_range) {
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
        let mut compacted = false;
        let mut k = 0;
        while k < n {
            let cand_id = ok[k].id;
            if index_of_ring(ring, *ring_count, cand_id) < 0 {
                if *ring_count >= ring.len() && !compacted {
                    compacted = true;
                    let mut w = 0usize;
                    let mut r = 0usize;
                    while r < *ring_count {
                        let rid = ring[r];
                        let mut alive = rid == held;
                        if !alive {
                            let mut m = 0usize;
                            while m < n {
                                if ok[m].id == rid {
                                    alive = true;
                                    break;
                                }
                                m += 1;
                            }
                        }
                        if alive {
                            ring[w] = rid;
                            w += 1;
                        }
                        r += 1;
                    }
                    *ring_count = w;
                    at = index_of_ring(ring, *ring_count, held);
                    if at < 0 {
                        return if *ring_count > 0 { ring[0] } else { held };
                    }
                }
                if *ring_count >= ring.len() {
                    break;
                }
                ring[*ring_count] = cand_id;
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

/// Target-frame layout in screen px. `text_h` is the text block's height: one the base frame has no room for grows it.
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
    text_h: f32,
) -> FrameRects {
    let s = if scale > 0.0 { scale } else { 1.0 };
    let mut w = round_ties_even_f32(FRAME_BASE_W * s);
    let pad = round_ties_even_f32(FRAME_PAD * s);
    let mut h = max_f32(round_ties_even_f32(FRAME_BASE_H * s), text_h + 2.0 * pad);
    if vw > 0.0 && w > vw {
        w = vw;
    }
    if vh > 0.0 && h > vh {
        h = vh;
    }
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

    fn c(id: u32, px: f32, range: f32, hostile: bool, kind: u8, party: bool) -> Candidate {
        Candidate {
            id,
            screen_dist: px,
            range,
            hostile: u8::from(hostile),
            kind,
            party: u8::from(party),
        }
    }

    #[test]
    fn tab_target_core_matches_selfcheck() {
        let mut ring = [0u32; MAX_CANDIDATES];
        let mut rc = 0usize;
        let live1 = [
            c(30, 300.0, 5.0, true, TYPE_CREATURE, false),
            c(10, 100.0, 5.0, true, TYPE_CREATURE, false),
            c(20, 200.0, 5.0, true, TYPE_CREATURE, false),
        ];
        assert_eq!(cycle(&live1, TargetFilter::Hostile, false, 100.0, 0, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&live1, TargetFilter::Hostile, false, 100.0, 10, false, &mut ring, &mut rc), 20);
        assert_eq!(cycle(&live1, TargetFilter::Hostile, false, 100.0, 20, false, &mut ring, &mut rc), 30);
        assert_eq!(cycle(&live1, TargetFilter::Hostile, false, 100.0, 30, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&live1, TargetFilter::Hostile, false, 100.0, 10, true, &mut ring, &mut rc), 30);

        let live2 = [
            c(20, 50.0, 5.0, true, TYPE_CREATURE, false),
            c(30, 300.0, 5.0, true, TYPE_CREATURE, false),
            c(10, 100.0, 5.0, true, TYPE_CREATURE, false),
            c(40, 20.0, 5.0, true, TYPE_CREATURE, false),
        ];
        assert_eq!(cycle(&live2, TargetFilter::Hostile, false, 100.0, 30, false, &mut ring, &mut rc), 40);
        assert_eq!(cycle(&live2, TargetFilter::Hostile, false, 100.0, 40, false, &mut ring, &mut rc), 10);
        assert_eq!(cycle(&[], TargetFilter::Hostile, false, 100.0, 10, false, &mut ring, &mut rc), 10);

        // Party and Friendly filter cycling
        let mixed = [
            c(1, 10.0, 5.0, true, TYPE_CREATURE, false),
            c(2, 20.0, 5.0, false, TYPE_CREATURE, false),
            c(3, 30.0, 5.0, false, TYPE_CREATURE, true),
            c(4, 40.0, 5.0, true, TYPE_CREATURE, true),
        ];
        rc = 0;
        assert_eq!(cycle(&mixed, TargetFilter::Party, false, 100.0, 0, false, &mut ring, &mut rc), 3);
        rc = 0;
        assert_eq!(cycle(&mixed, TargetFilter::Friendly, false, 100.0, 0, false, &mut ring, &mut rc), 2);
        assert_eq!(cycle(&mixed, TargetFilter::Friendly, false, 100.0, 2, false, &mut ring, &mut rc), 3);
        assert_eq!(cycle(&mixed, TargetFilter::Friendly, false, 100.0, 3, false, &mut ring, &mut rc), 2);

        // Cast verdicts including hybrid ground+object AoE spells
        assert_eq!(decide(CastMode::Normal, true, true, false, false, CastEvent::Open), CastVerdict::LeaveUp);
        assert_eq!(decide(CastMode::Quick, true, true, false, false, CastEvent::Open), CastVerdict::FireAtLock);
        assert_eq!(decide(CastMode::Quick, true, true, true, false, CastEvent::Open), CastVerdict::FireAtLock);
        assert_eq!(decide(CastMode::Quick, true, true, true, true, CastEvent::Open), CastVerdict::LeaveUp);
        assert_eq!(decide(CastMode::Quick, true, true, false, true, CastEvent::Open), CastVerdict::FireAtLock);
        assert_eq!(decide(CastMode::Preview, false, false, true, false, CastEvent::Release), CastVerdict::FireAtCursor);
        assert_eq!(decide(CastMode::Preview, true, true, true, true, CastEvent::Release), CastVerdict::FireAtCursor);
        assert_eq!(decide(CastMode::Preview, true, true, false, true, CastEvent::Release), CastVerdict::FireAtLock);
        assert_eq!(decide(CastMode::Preview, true, true, false, false, CastEvent::Cancel), CastVerdict::Cancel);

        // Cast-mode temporary override while holding a target-selection key, plus tap-vs-hold cycle gate
        assert_eq!(effective_cast_mode(CastMode::Normal, false), CastMode::Normal);
        assert_eq!(effective_cast_mode(CastMode::Quick, false), CastMode::Quick);
        assert_eq!(effective_cast_mode(CastMode::Preview, false), CastMode::Preview);
        assert_eq!(effective_cast_mode(CastMode::Normal, true), CastMode::Quick);
        assert_eq!(effective_cast_mode(CastMode::Quick, true), CastMode::Normal);
        assert_eq!(effective_cast_mode(CastMode::Preview, true), CastMode::Normal);
        assert!(should_cycle_on_release(false, 80, SELECT_HOLD_MS));
        assert!(!should_cycle_on_release(false, SELECT_HOLD_MS, SELECT_HOLD_MS));
        assert!(!should_cycle_on_release(true, 40, SELECT_HOLD_MS));
        assert!(is_double_click_hit(42, 42, 180, DOUBLE_CLICK_MS));
        assert!(is_double_click_hit(42, 42, DOUBLE_CLICK_MS, DOUBLE_CLICK_MS));
        assert!(!is_double_click_hit(42, 42, DOUBLE_CLICK_MS + 1, DOUBLE_CLICK_MS));
        assert!(!is_double_click_hit(42, 43, 100, DOUBLE_CLICK_MS));
        assert!(!is_double_click_hit(0, 0, 100, DOUBLE_CLICK_MS));

        // Click verdicts: click-attack native parity vs pure-caster lock-only + double-click attack
        assert_eq!(click(TYPE_CREATURE, false, false, false, TargetFilter::Hostile, false, false, false, false, true), ClickVerdict::Vanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, false, false, false, true), ClickVerdict::LockAndVanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, true, false, false, true), ClickVerdict::LockAndVanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, false, false, false, false), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, true, false, false, false), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, true, true, false, false), ClickVerdict::LockAndVanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, false, true, false, false), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, false, false, true, false), ClickVerdict::LockAndVanilla);
        assert_eq!(click(TYPE_CREATURE, false, true, false, TargetFilter::Party, false, false, false, false, true), ClickVerdict::Vanilla);
        assert_eq!(click(TYPE_CREATURE, false, false, true, TargetFilter::Party, false, false, false, false, true), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_CREATURE, false, false, true, TargetFilter::Party, false, true, false, false, true), ClickVerdict::Vanilla);
        assert_eq!(click(TYPE_DOOR, false, false, false, TargetFilter::Hostile, true, false, false, false, true), ClickVerdict::LockOnly);
        assert_eq!(click(TYPE_DOOR, false, false, false, TargetFilter::Hostile, true, true, false, false, true), ClickVerdict::Vanilla);

        // Drop reasons including off-screen allowance for locked allies
        assert_eq!(should_drop(TYPE_CREATURE, true, true, false, TargetFilter::Hostile, true, false, true, 0, 5.0), DropReason::Dead);
        assert_eq!(should_drop(TYPE_CREATURE, false, false, true, TargetFilter::Party, false, true, true, 0, 5.0), DropReason::None);
        assert_eq!(should_drop(TYPE_CREATURE, false, true, true, TargetFilter::Party, true, true, true, 0, 5.0), DropReason::Filter);
        assert_eq!(should_drop(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, false, false, true, 0, 5.0), DropReason::OffScreen);
        assert_eq!(should_drop(TYPE_CREATURE, false, true, false, TargetFilter::Hostile, true, false, false, 5000, 5.0), DropReason::OutOfCombat);
        assert!((idle_remaining(false, 2500, 5.0) - 0.5).abs() < 1e-5);

        // Data-driven action queue cleanup: mask derived from actions.2da labels (AttackObject excluded)
        let mut mask = 0u64;
        for &(row, label) in &[
            (0u16, b"MoveToPoint" as &[u8]),
            (3, b"AttackObject"),
            (4, b"CastSpell"),
            (7, b"DialogObject"),
            (15, b"UseObject"),
            (16, b"AnimalEmpathy"),
            (18, b"Taunt"),
            (19, b"ItemCastSpell"),
            (31, b"counterspell"), // case-insensitive
            (33, b"Heal"),
            (34, b"PickPocket"),
            (35, b"Follow"),
            (38, b"Barter"),
            (42, b"DefensiveStance"),
            (43, b"RandomWalk"),
            (55, b"CastSpell"), // arbitrary remapped row index proves no hardcoded row numbers
        ] {
            mask = cancel_mask_add_label(mask, row, label);
        }
        assert!(should_cancel_queued_action(4, mask, 42, 42));
        assert!(should_cancel_queued_action(16, mask, 42, 42));
        assert!(should_cancel_queued_action(18, mask, 42, 42));
        assert!(should_cancel_queued_action(19, mask, 42, 42));
        assert!(should_cancel_queued_action(31, mask, 42, 42));
        assert!(should_cancel_queued_action(33, mask, 42, 42));
        assert!(should_cancel_queued_action(55, mask, 42, 42));
        // AttackObject is never cancelled so server Cleave / Circle Kick / melee auto-retarget stay intact
        assert!(!should_cancel_queued_action(3, mask, 42, 42));
        // Unmasked and out-of-range action types are never cancelled
        assert!(!should_cancel_queued_action(20, mask, 42, 42));
        assert!(!should_cancel_queued_action(99, mask, 42, 42));
        // Different target or ground target preserved
        assert!(!should_cancel_queued_action(4, mask, 43, 42));
        assert!(!should_cancel_queued_action(4, mask, OBJECT_INVALID, OBJECT_INVALID));
        // Non-combat actions from actions.2da are never cancelled
        assert!(!should_cancel_queued_action(0, mask, 42, 42));
        assert!(!should_cancel_queued_action(7, mask, 42, 42));
        assert!(!should_cancel_queued_action(15, mask, 42, 42));
        assert!(!should_cancel_queued_action(34, mask, 42, 42));
        assert!(!should_cancel_queued_action(35, mask, 42, 42));
        assert!(!should_cancel_queued_action(38, mask, 42, 42));
        assert!(!should_cancel_queued_action(42, mask, 42, 42));
        assert!(!should_cancel_queued_action(43, mask, 42, 42));

        let def = layout_frame(1920.0, 1080.0, 1.0, false, 0.0, 0.0, true, 0.64, 0.0);
        assert_eq!((def.x, def.y, def.w, def.h, def.portrait_w, def.portrait_h), (840.0, 24.0, 240.0, 58.0, 28.0, 44.0));
        let clamped = layout_frame(800.0, 600.0, 1.0, true, 900.0, -50.0, false, 0.64, 0.0);
        assert_eq!((clamped.x, clamped.y), (560.0, 0.0));
        let tall = layout_frame(1920.0, 1080.0, 1.0, false, 0.0, 0.0, true, 0.64, 86.0);
        assert_eq!((tall.y, tall.w, tall.h, tall.close_y), (24.0, 240.0, 100.0, def.close_y));
        let capped = layout_frame(800.0, 600.0, 1.0, false, 0.0, 0.0, true, 0.64, 900.0);
        assert_eq!((capped.y, capped.h), (0.0, 600.0));
    }

    #[test]
    fn auto_target_follow_and_dead_retarget() {
        // Following attack target: locks on 0 -> B, A -> B when holding A, and overrides auto-acquired C -> B
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 0, false, 0, 20, TYPE_CREATURE, true), 20);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 10, false, 10, 20, TYPE_CREATURE, true), 20);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 30, true, 10, 20, TYPE_CREATURE, true), 20);
        // Preserves manual Clear (cur_lock == 0) and manual lock on another target when ai_target has not changed
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 0, false, 20, 20, TYPE_CREATURE, true), 0);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 99, false, 20, 20, TYPE_CREATURE, true), 0);
        // Preserves distinct manual lock (e.g. ally or secondary spell target) even when melee switches A -> B
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 99, false, 10, 20, TYPE_CREATURE, true), 0);
        // Already locked on target -> no-op
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 20, false, 10, 20, TYPE_CREATURE, true), 0);
        // Toggle off -> never follows
        assert_eq!(follow_attack_target(false, TargetFilter::Hostile, false, 0, false, 0, 20, TYPE_CREATURE, true), 0);
        // Filter & object gating
        assert_eq!(follow_attack_target(true, TargetFilter::Party, false, 0, false, 0, 20, TYPE_CREATURE, true), 0);
        assert_eq!(follow_attack_target(true, TargetFilter::Friendly, false, 0, false, 0, 20, TYPE_CREATURE, true), 0);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 0, false, 0, 20, TYPE_CREATURE, false), 0);
        assert_eq!(follow_attack_target(true, TargetFilter::All, false, 0, false, 0, 20, TYPE_CREATURE, false), 20);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 0, false, 0, 20, TYPE_DOOR, false), 0);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, true, 0, false, 0, 20, TYPE_DOOR, false), 20);
        assert_eq!(follow_attack_target(true, TargetFilter::Hostile, false, 0, false, 0, OBJECT_INVALID, TYPE_CREATURE, true), 0);

        // Dead-target auto-retarget gating
        assert!(should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_CREATURE, true, TargetFilter::Hostile));
        assert!(should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_CREATURE, true, TargetFilter::All));
        assert!(!should_auto_retarget_on_drop(false, DropReason::Dead, TYPE_CREATURE, true, TargetFilter::Hostile));
        assert!(!should_auto_retarget_on_drop(true, DropReason::OffScreen, TYPE_CREATURE, true, TargetFilter::Hostile));
        assert!(!should_auto_retarget_on_drop(true, DropReason::OutOfCombat, TYPE_CREATURE, true, TargetFilter::Hostile));
        assert!(!should_auto_retarget_on_drop(true, DropReason::Filter, TYPE_CREATURE, true, TargetFilter::Hostile));
        assert!(!should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_CREATURE, false, TargetFilter::All));
        assert!(!should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_DOOR, true, TargetFilter::Hostile));
        assert!(!should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_CREATURE, true, TargetFilter::Party));
        assert!(!should_auto_retarget_on_drop(true, DropReason::Dead, TYPE_CREATURE, true, TargetFilter::Friendly));

        // Nearest hostile picker: prefers in-combat hostiles, then smallest range, then screen_dist
        let pack = [
            c(10, 50.0, 2.0, true, TYPE_CREATURE, false),   // dead/excluded target
            c(20, 200.0, 6.0, true, TYPE_CREATURE, false),  // farther but in combat
            c(30, 10.0, 4.0, true, TYPE_CREATURE, false),   // closer but idle
            c(40, 5.0, 1.0, false, TYPE_CREATURE, false),   // friendly: ignored
            c(50, 5.0, 1.0, true, TYPE_DOOR, false),        // door: ignored
            c(60, 15.0, 4.0, true, TYPE_CREATURE, false),   // same range as 30, slightly farther from center
        ];
        // With combat_mask = bit 1 (id 20 in combat), 20 wins over idle 30 despite larger range
        assert_eq!(pick_nearest_hostile(&pack, 1u64 << 1, 30.0, 10), 20);
        // With no combat flags, closest range wins and screen_dist breaks ties (30 beats 60)
        assert_eq!(pick_nearest_hostile(&pack, 0, 30.0, 10), 30);
        // Range cutoff drops candidates past max_range
        assert_eq!(pick_nearest_hostile(&pack, 1u64 << 1, 5.0, 10), 30);
        assert_eq!(pick_nearest_hostile(&pack, 0, 3.0, 10), 0);
        // Empty list returns 0
        assert_eq!(pick_nearest_hostile(&[], 0, 30.0, 10), 0);
    }

    #[test]
    fn cycle_compacts_departed_ids_when_ring_fills() {
        let mut ring = [0u32; MAX_CANDIDATES];
        let mut rc = 0usize;

        // Acquire ID 1, then step through overlapping pairs [1,2]..[63,64] so the ring fills to 64.
        let mut held = cycle(
            &[c(1, 10.0, 5.0, true, TYPE_CREATURE, false)],
            TargetFilter::Hostile,
            false,
            30.0,
            0,
            false,
            &mut ring,
            &mut rc,
        );
        assert_eq!(held, 1);
        for id in 1u32..64 {
            let pair = [
                c(id, 10.0, 5.0, true, TYPE_CREATURE, false),
                c(id + 1, 20.0, 5.0, true, TYPE_CREATURE, false),
            ];
            held = cycle(&pair, TargetFilter::Hostile, false, 30.0, held, false, &mut ring, &mut rc);
            assert_eq!(held, id + 1);
        }
        assert_eq!(rc, MAX_CANDIDATES);

        // With 64 held and newcomer 65 live, both forward and reverse cycling must compact departed IDs and select 65.
        let pair_fwd = [
            c(64, 10.0, 5.0, true, TYPE_CREATURE, false),
            c(65, 20.0, 5.0, true, TYPE_CREATURE, false),
        ];
        let mut ring_rev = ring;
        let mut rc_rev = rc;
        assert_eq!(cycle(&pair_fwd, TargetFilter::Hostile, false, 30.0, 64, false, &mut ring, &mut rc), 65);
        assert_eq!(&ring[..rc], &[64, 65]);
        assert_eq!(cycle(&pair_fwd, TargetFilter::Hostile, false, 30.0, 64, true, &mut ring_rev, &mut rc_rev), 65);
        assert_eq!(&ring_rev[..rc_rev], &[64, 65]);

        // Compaction preserves the relative order of surviving live targets and anchors held even if held is no longer in ok.
        let mut full = [0u32; MAX_CANDIDATES];
        for i in 0..MAX_CANDIDATES {
            full[i] = (i as u32) + 1;
        }
        let mut full_rc = MAX_CANDIDATES;
        let survivors = [
            c(10, 30.0, 5.0, true, TYPE_CREATURE, false),
            c(30, 10.0, 5.0, true, TYPE_CREATURE, false),
            c(64, 20.0, 5.0, true, TYPE_CREATURE, false),
            c(65, 40.0, 5.0, true, TYPE_CREATURE, false),
        ];
        assert_eq!(cycle(&survivors, TargetFilter::Hostile, false, 30.0, 30, false, &mut full, &mut full_rc), 64);
        assert_eq!(&full[..full_rc], &[10, 30, 64, 65]);
        assert_eq!(cycle(&survivors, TargetFilter::Hostile, false, 30.0, 30, true, &mut full, &mut full_rc), 10);

        // Full ring with held absent from live candidates still anchors held and selects newcomer.
        let mut offscreen = [0u32; MAX_CANDIDATES];
        for i in 0..MAX_CANDIDATES {
            offscreen[i] = (i as u32) + 1;
        }
        let mut off_rc = MAX_CANDIDATES;
        let only_new = [c(65, 10.0, 5.0, true, TYPE_CREATURE, false)];
        assert_eq!(cycle(&only_new, TargetFilter::Hostile, false, 30.0, 64, false, &mut offscreen, &mut off_rc), 65);
        assert_eq!(&offscreen[..off_rc], &[64, 65]);

        // Full ring of all-live targets (smaller caller ring) terminates cleanly without panicking or looping.
        let mut tiny = [1u32, 2u32];
        let mut tiny_rc = 2usize;
        let three = [
            c(1, 10.0, 5.0, true, TYPE_CREATURE, false),
            c(2, 20.0, 5.0, true, TYPE_CREATURE, false),
            c(3, 30.0, 5.0, true, TYPE_CREATURE, false),
        ];
        assert_eq!(cycle(&three, TargetFilter::Hostile, false, 30.0, 1, false, &mut tiny, &mut tiny_rc), 2);
        assert_eq!(&tiny[..tiny_rc], &[1, 2]);
    }
}
