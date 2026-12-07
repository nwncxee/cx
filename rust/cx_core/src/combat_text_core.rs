//! Verus-verified floating combat-text classifier, slot admission / eviction
//! state machine, ring-index arithmetic, and animation curves
//! (`managed/Services/CombatText/CombatTextNative.cs`, `FloatyTable.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Hard ceiling on live combat-text slots across all targets (`FloatyTable.MaxSlots`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SLOTS: usize = 96;

/// Fixed ring capacity between the cold hook and the render thread (`FloatyTable.Ring`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RING_CAP: usize = 128;

/// Engine font resref identifying damage numbers (`CombatTextNative.DamageFont`).
pub const DAMAGE_FONT: &[u8] = b"fnt_floaty_smal";

/// Spawn punch duration in ms (`FloatyAnim.PopMs`).
pub const POP_MS: f32 = 120.0;

/// Initial spawn scale multiplier (`FloatyAnim.PopFrom`).
pub const POP_FROM: f32 = 1.75;

/// Fraction of lifetime spent at full opacity (`FloatyAnim.HoldFraction`).
pub const HOLD_FRACTION: f32 = 0.6;

/// Captured floaty text classification (`FloatyKind`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum FloatyKind {
    #[default]
    Damage = 0,
    Banner = 1,
}

/// Decision returned by `choose_admit_slot` for admitting a captured floaty element.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AdmitDecision {
    /// Non-zero when a slot was selected (`0` = table full of other targets -> overflow).
    pub accepted: u8,
    /// Non-zero when an existing slot on this target/class was evicted at `max_per_target`.
    pub evicted: u8,
    pub _pad: [u8; 2],
    /// Selected slot index in `0..MAX_SLOTS` (when `accepted != 0`).
    pub slot_index: u32,
    /// Assigned vertical stack row for the admitted element.
    pub stack: i32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExFloatyKind(FloatyKind);

#[verifier::external_type_specification]
pub struct ExAdmitDecision(AdmitDecision);

pub open spec fn spec_ascii_lower(b: u8) -> u8 {
    if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
}

pub open spec fn spec_damage_font_byte(k: int) -> u8 {
    if k == 0 {
        b'f'
    } else if k == 1 {
        b'n'
    } else if k == 2 {
        b't'
    } else if k == 3 {
        b'_'
    } else if k == 4 {
        b'f'
    } else if k == 5 {
        b'l'
    } else if k == 6 {
        b'o'
    } else if k == 7 {
        b'a'
    } else if k == 8 {
        b't'
    } else if k == 9 {
        b'y'
    } else if k == 10 {
        b'_'
    } else if k == 11 {
        b's'
    } else if k == 12 {
        b'm'
    } else if k == 13 {
        b'a'
    } else {
        b'l'
    }
}

} // verus!

/// Lowercase one ASCII byte (`A..=Z` -> `a..=z`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
        (b >= b'A' && b <= b'Z') ==> r == b + 32,
        !(b >= b'A' && b <= b'Z') ==> r == b,
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i < 15,
    ensures
        r == spec_damage_font_byte(i as int),
))]
const fn damage_font_byte(i: usize) -> u8 {
    if i == 0 {
        b'f'
    } else if i == 1 {
        b'n'
    } else if i == 2 {
        b't'
    } else if i == 3 {
        b'_'
    } else if i == 4 {
        b'f'
    } else if i == 5 {
        b'l'
    } else if i == 6 {
        b'o'
    } else if i == 7 {
        b'a'
    } else if i == 8 {
        b't'
    } else if i == 9 {
        b'y'
    } else if i == 10 {
        b'_'
    } else if i == 11 {
        b's'
    } else if i == 12 {
        b'm'
    } else if i == 13 {
        b'a'
    } else {
        b'l'
    }
}

/// Whether `font` ASCII-case-insensitively equals `fnt_floaty_smal` (`CombatTextNative.IsDamageFont`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (font.len() == 15
            && forall|k: int| 0 <= k < 15 ==> spec_ascii_lower(#[trigger] font@[k]) == spec_damage_font_byte(k)),
))]
pub fn is_damage_font(font: &[u8]) -> bool {
    if font.len() != 15 {
        return false;
    }
    let mut i: usize = 0;
    while i < 15 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 15,
                font@.len() == 15,
                forall|k: int| 0 <= k < (i as int) ==> spec_ascii_lower(#[trigger] font@[k]) == spec_damage_font_byte(k),
            ]);
            verus_builtin::decreases(15 - i);
        });
        if ascii_lower(font[i]) != damage_font_byte(i) {
            return false;
        }
        i += 1;
    }
    true
}

/// Advance a ring index modulo `RING_CAP`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        idx < RING_CAP,
    ensures
        r < RING_CAP,
        idx + 1 == RING_CAP ==> r == 0,
        idx + 1 < RING_CAP ==> r == idx + 1,
))]
pub const fn ring_next(idx: usize) -> usize {
    if idx + 1 == RING_CAP { 0 } else { idx + 1 }
}

/// Whether pushing into a single-producer/single-consumer ring at `(head, tail)` would overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        head < RING_CAP,
        tail < RING_CAP,
    ensures
        r <==> ((if head + 1 == RING_CAP { 0 } else { head + 1 }) == tail),
))]
pub const fn ring_is_full(head: usize, tail: usize) -> bool {
    ring_next(head) == tail
}

/// Choose a slot for admitting a new floaty element on `(target_id, kind)` under per-target,
/// per-class cap `max_per_target` (`FloatyTable.Admit`).
///
/// Enforces:
/// - Damage numbers and banners compete only within their own class on the same target.
/// - At `on_target >= max_per_target`, the oldest matching slot (minimum `seq`) is evicted and
///   its `stack` row is inherited so survivors stay on distinct rows.
/// - Below the cap, the first free slot is chosen with `stack = on_target`.
/// - When no slot is free and the target is below cap (or `max_per_target <= 0` with no matching
///   oldest slot), returns `accepted = 0` (overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dec =>
    requires
        used.len() == MAX_SLOTS,
        ids.len() == MAX_SLOTS,
        kinds.len() == MAX_SLOTS,
        seqs.len() == MAX_SLOTS,
        stacks.len() == MAX_SLOTS,
    ensures
        dec.accepted <= 1,
        dec.evicted <= 1,
        dec.accepted == 1 ==> (dec.slot_index as usize) < MAX_SLOTS,
        dec.evicted == 1 ==> dec.accepted == 1,
        (dec.accepted == 1 && dec.evicted == 0) ==> used@[dec.slot_index as int] == 0,
        (dec.accepted == 1 && dec.evicted == 1) ==> (
            used@[dec.slot_index as int] != 0
            && ids@[dec.slot_index as int] == target_id
            && (kinds@[dec.slot_index as int] == 0) == (kind == 0)
            && dec.stack == stacks@[dec.slot_index as int]
        ),
))]
pub fn choose_admit_slot(
    used: &[u8],
    ids: &[u32],
    kinds: &[u8],
    seqs: &[i64],
    stacks: &[i32],
    target_id: u32,
    kind: u8,
    max_per_target: i32,
) -> AdmitDecision {
    let want_damage = kind == 0;
    let mut on_target: i32 = 0;
    let mut has_free = false;
    let mut free_idx: usize = 0;
    let mut has_oldest = false;
    let mut oldest_idx: usize = 0;
    let mut oldest_seq: i64 = 0;

    let mut i: usize = 0;
    while i < MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= MAX_SLOTS,
                used@.len() == MAX_SLOTS,
                ids@.len() == MAX_SLOTS,
                kinds@.len() == MAX_SLOTS,
                seqs@.len() == MAX_SLOTS,
                stacks@.len() == MAX_SLOTS,
                0 <= on_target && (on_target as usize) <= i,
                has_free ==> (free_idx < MAX_SLOTS && used@[free_idx as int] == 0),
                has_oldest ==> (
                    oldest_idx < MAX_SLOTS
                    && used@[oldest_idx as int] != 0
                    && ids@[oldest_idx as int] == target_id
                    && (kinds@[oldest_idx as int] == 0) == want_damage
                    && seqs@[oldest_idx as int] == oldest_seq
                ),
            ]);
            verus_builtin::decreases(MAX_SLOTS - i);
        });
        if used[i] == 0 {
            if !has_free {
                has_free = true;
                free_idx = i;
            }
        } else if ids[i] == target_id && (kinds[i] == 0) == want_damage {
            on_target += 1;
            if !has_oldest || seqs[i] < oldest_seq {
                has_oldest = true;
                oldest_idx = i;
                oldest_seq = seqs[i];
            }
        }
        i += 1;
    }

    if on_target >= max_per_target {
        if has_oldest {
            AdmitDecision {
                accepted: 1,
                evicted: 1,
                _pad: [0; 2],
                slot_index: oldest_idx as u32,
                stack: stacks[oldest_idx],
            }
        } else {
            AdmitDecision {
                accepted: 0,
                evicted: 0,
                _pad: [0; 2],
                slot_index: 0,
                stack: 0,
            }
        }
    } else if has_free {
        AdmitDecision {
            accepted: 1,
            evicted: 0,
            _pad: [0; 2],
            slot_index: free_idx as u32,
            stack: on_target,
        }
    } else {
        AdmitDecision {
            accepted: 0,
            evicted: 0,
            _pad: [0; 2],
            slot_index: 0,
            stack: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Float animation curves (`#[cfg_attr(verus_keep_ghost, verifier::external)]`)
// ---------------------------------------------------------------------------

/// Normalized age clamped to `0..=1` (`FloatyAnim.T`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_t(age_ms: i64, life_ms: f32) -> f32 {
    if !(life_ms > 0.0) {
        return 1.0;
    }
    let t = (age_ms as f32) / life_ms;
    if t < 0.0 {
        0.0
    } else if t > 1.0 {
        1.0
    } else {
        t
    }
}

/// Ease-out cubic (`FloatyAnim.EaseOut`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u * u
}

/// Opacity curve: full until `HOLD_FRACTION`, then linear to zero (`FloatyAnim.Fade`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fade(t: f32) -> f32 {
    if t <= HOLD_FRACTION {
        return 1.0;
    }
    let u = (1.0 - t) / (1.0 - HOLD_FRACTION);
    if u < 0.0 {
        0.0
    } else if u > 1.0 {
        1.0
    } else {
        u
    }
}

/// Spawn punch scale multiplier (`FloatyAnim.Pop`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pop(age_ms: i64) -> f32 {
    if (age_ms as f32) >= POP_MS || !(POP_MS > 0.0) {
        return 1.0;
    }
    let u = if age_ms < 0 {
        0.0
    } else {
        (age_ms as f32) / POP_MS
    };
    1.0 + (POP_FROM - 1.0) * (1.0 - ease_out(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_font_classifier() {
        assert!(is_damage_font(b"fnt_floaty_smal"));
        assert!(is_damage_font(b"FNT_FLOATY_SMAL"));
        assert!(is_damage_font(b"Fnt_Floaty_Smal"));
        assert!(!is_damage_font(b""));
        assert!(!is_damage_font(b"fnt_galahad14"));
        assert!(!is_damage_font(b"fnt_floaty_small"));
    }

    #[test]
    fn anim_curves_match_selfcheck() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert_eq!(anim_t(0, 1000.0), 0.0);
        assert!(near(anim_t(500, 1000.0), 0.5));
        assert_eq!(anim_t(5000, 1000.0), 1.0);
        assert_eq!(anim_t(10, 0.0), 1.0);
        assert!(near(ease_out(0.0), 0.0));
        assert!(near(ease_out(1.0), 1.0));
        assert!(ease_out(0.5) > 0.5);
        assert_eq!(fade(0.0), 1.0);
        assert_eq!(fade(HOLD_FRACTION), 1.0);
        assert!(near(fade(1.0), 0.0));
        let mid_fade = fade((1.0 + HOLD_FRACTION) * 0.5);
        assert!(mid_fade > 0.4 && mid_fade < 0.6);
        assert!(near(pop(0), POP_FROM));
        assert_eq!(pop(POP_MS as i64), 1.0);
        assert_eq!(pop(99999), 1.0);
        assert!(pop(60) > 1.0);
    }

    #[test]
    fn admit_slot_enforces_cap_eviction_and_stack_inheritance() {
        let mut used = [0u8; MAX_SLOTS];
        let mut ids = [0u32; MAX_SLOTS];
        let mut kinds = [0u8; MAX_SLOTS];
        let mut seqs = [0i64; MAX_SLOTS];
        let mut stacks = [0i32; MAX_SLOTS];

        for seq in 0..5i64 {
            let dec = choose_admit_slot(&used, &ids, &kinds, &seqs, &stacks, 7, 0, 3);
            assert_eq!(dec.accepted, 1);
            let idx = dec.slot_index as usize;
            used[idx] = 1;
            ids[idx] = 7;
            kinds[idx] = 0;
            seqs[idx] = seq;
            stacks[idx] = dec.stack;
        }
        // Only 3 slots used on target 7, holding seqs 2, 3, 4 on distinct stacks 0, 1, 2.
        let active: alloc::vec::Vec<(i64, i32)> = (0..MAX_SLOTS)
            .filter(|&i| used[i] != 0)
            .map(|i| (seqs[i], stacks[i]))
            .collect();
        assert_eq!(active.len(), 3);
        assert_ne!(active[0].1, active[1].1);
        assert_ne!(active[1].1, active[2].1);
        assert_ne!(active[0].1, active[2].1);

        // Banner on same target does not compete with damage cap and opens stack 0.
        let bdec = choose_admit_slot(&used, &ids, &kinds, &seqs, &stacks, 7, 1, 3);
        assert_eq!(bdec.accepted, 1);
        assert_eq!(bdec.evicted, 0);
        assert_eq!(bdec.stack, 0);
    }

    #[test]
    fn ring_wrap_and_full_detection() {
        assert_eq!(ring_next(0), 1);
        assert_eq!(ring_next(RING_CAP - 1), 0);
        assert!(ring_is_full(RING_CAP - 1, 0));
        assert!(!ring_is_full(0, 0));
    }
}
