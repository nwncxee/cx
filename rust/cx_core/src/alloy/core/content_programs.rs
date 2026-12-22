#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::content_stage::{ac_find_subslice, ac_stock_shaped, ac_to_ascii_lower};
use super::types::*;

// ===========================================================================
// 3. Verus-Verified ContentPrograms Planner & Lookup Bounds
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
const fn wrap_mul_u64(a: u64, b: u64) -> u64 {
    a.wrapping_mul(b)
}

/// Case-insensitive ASCII FNV-1a 64-bit pair hash for `(vs + "\n" + fs)` (never returns `0`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures h != 0u64,
))]
pub fn ac_content_pair_hash(vs: &[u8], fs: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let vn = vs.len();
    let mut i: usize = 0;
    while i < vn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= vn, vn == vs.len()]);
            verus_builtin::decreases(vn - i);
        });
        let b = ac_to_ascii_lower(vs[i]) as u64;
        h = wrap_mul_u64(h ^ b, 0x0000_0100_0000_01b3);
        i += 1;
    }
    h = wrap_mul_u64(h ^ (b'\n' as u64), 0x0000_0100_0000_01b3);
    let fn_len = fs.len();
    let mut j: usize = 0;
    while j < fn_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([j <= fn_len, fn_len == fs.len()]);
            verus_builtin::decreases(fn_len - j);
        });
        let b = ac_to_ascii_lower(fs[j]) as u64;
        h = wrap_mul_u64(h ^ b, 0x0000_0100_0000_01b3);
        j += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Overflow-safe capacity doubling for `ContentPrograms.RegistryState.ById`, capped at `max_content`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires max_content > 0,
    ensures
        next <= max_content,
        cur_cap < max_content ==> next > cur_cap,
        cur_cap >= max_content ==> next == max_content,
))]
pub const fn ac_content_grow_cap(cur_cap: usize, max_content: usize) -> usize {
    if cur_cap >= max_content {
        max_content
    } else if cur_cap == 0 {
        if CONTENT_INITIAL_CAP < max_content {
            CONTENT_INITIAL_CAP
        } else {
            max_content
        }
    } else if cur_cap > max_content / 2 {
        max_content
    } else {
        cur_cap + cur_cap
    }
}

/// Map a feature id `feat` to a slot index in `[0, min(count, cap))`, or `-1` if out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        content0 >= 0,
        max_content <= i32::MAX as usize - content0 as usize,
    ensures
        idx >= -1,
        idx >= 0 ==> (
            (idx as usize) < count
            && (idx as usize) < cap
            && (idx as usize) < max_content
            && feat == content0 + idx
        ),
        (feat < content0 || count == 0 || cap == 0) ==> idx == -1,
))]
pub const fn ac_content_slot_of_feat(
    feat: i32,
    content0: i32,
    max_content: usize,
    count: usize,
    cap: usize,
) -> i32 {
    if feat < content0 {
        return -1;
    }
    let rel = (feat - content0) as usize;
    if rel < max_content && rel < count && rel < cap {
        rel as i32
    } else {
        -1
    }
}

/// Monotonic non-overflowing epoch bump (saturates at `i32::MAX` rather than wrapping negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        epoch < 0 ==> next == 1,
        (epoch >= 0 && epoch < i32::MAX) ==> next == epoch + 1,
        epoch == i32::MAX ==> next == i32::MAX,
        next >= 1,
))]
pub const fn ac_epoch_bump(epoch: i32) -> i32 {
    if epoch < 0 {
        1
    } else if epoch < i32::MAX {
        epoch + 1
    } else {
        i32::MAX
    }
}

/// Evaluate all `ContentPrograms` routing & settling predicates from stage flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        (v.settled != 0) <==> spec_pair_settled(f),
        (v.is_plain != 0) <==> spec_pair_is_plain(f),
        f.exists == 0 ==> (
            v.settled == 0 && v.is_plain == 1 && v.own_depth == 0
            && v.may_move == 0 && v.may_alter_alpha == 0 && v.is_forward_wanted == 0
            && v.has_deferred == 0 && v.is_forward_only == 0 && v.writes_decal == 0
        ),
        (f.exists != 0 && f.cover_wanted != 0) ==> v.is_forward_wanted == 1,
        (f.exists != 0 && f.fwd != 0 && f.def != 0) ==> v.has_deferred == 1,
        (v.has_deferred != 0 && v.is_forward_only != 0) == false,
        (v.writes_decal != 0) <==> (
            f.exists != 0 && f.fwd != 0 && f.def != 0 && f.surface_only != 0
            && f.vs_stock != 0 && f.moves == 0 && f.writes_depth == 0
        ),
))]
pub const fn ac_content_pair_verdict(f: ContentPairFlags) -> ContentPairVerdict {
    if f.exists == 0 {
        return ContentPairVerdict {
            settled: 0,
            is_plain: 1,
            own_depth: 0,
            may_move: 0,
            may_alter_alpha: 0,
            is_forward_wanted: 0,
            has_deferred: 0,
            is_forward_only: 0,
            writes_decal: 0,
        };
    }
    let settled_b = f.failed != 0 || f.plain != 0 || f.fwd != 0;
    let is_plain_b = f.plain != 0 || f.failed != 0;
    let own_depth_b = f.fwd != 0
        && (f.cuts != 0 || f.sets_alpha != 0 || f.moves != 0 || f.writes_depth != 0);
    let may_move_b = f.failed == 0 && f.vs_stock == 0;
    let may_alter_alpha_b = !settled_b || (f.fwd != 0 && (f.cuts != 0 || f.sets_alpha != 0));
    let is_forward_wanted_b = f.water_wanted != 0
        || f.cover_wanted != 0
        || (f.fwd != 0
            && (f.def == 0 || (f.blend_wanted != 0 && (f.cuts != 0 || f.sets_alpha != 0))));
    let has_deferred_b = f.fwd != 0 && f.def != 0;
    let is_forward_only_b = f.fwd != 0 && f.def == 0;
    let writes_decal_b = has_deferred_b
        && f.surface_only != 0
        && f.vs_stock != 0
        && f.moves == 0
        && f.writes_depth == 0;
    ContentPairVerdict {
        settled: if settled_b { 1 } else { 0 },
        is_plain: if is_plain_b { 1 } else { 0 },
        own_depth: if own_depth_b { 1 } else { 0 },
        may_move: if may_move_b { 1 } else { 0 },
        may_alter_alpha: if may_alter_alpha_b { 1 } else { 0 },
        is_forward_wanted: if is_forward_wanted_b { 1 } else { 0 },
        has_deferred: if has_deferred_b { 1 } else { 0 },
        is_forward_only: if is_forward_only_b { 1 } else { 0 },
        writes_decal: if writes_decal_b { 1 } else { 0 },
    }
}

/// Bitmask of twins (`TWIN_BIT_DEFERRED`..`TWIN_BIT_CASTER_LAYER`) required for a content pair.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mask =>
    ensures
        mask <= 15u8,
        (!forward_only && lit_deferred && own_depth) ==> mask == 15u8,
        (!forward_only && lit_deferred && !own_depth) ==> mask == 1u8,
        ((forward_only || !lit_deferred) && own_depth) ==> mask == 14u8,
        ((forward_only || !lit_deferred) && !own_depth) ==> mask == 0u8,
))]
pub const fn ac_content_twin_mask(forward_only: bool, own_depth: bool, lit_deferred: bool) -> u8 {
    let d: u8 = if !forward_only && lit_deferred {
        TWIN_BIT_DEFERRED
    } else {
        0
    };
    let o: u8 = if own_depth {
        TWIN_BIT_DEPTH + TWIN_BIT_CASTER + TWIN_BIT_CASTER_LAYER
    } else {
        0
    };
    d + o
}

/// Compute `ContentPrograms.SelfCheckSettle` slot assignments and derived flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        (plain || failed) ==> (p.fwd == 0 && p.def == 0 && p.depth == 0 && p.cast == 0 && p.cast_layer == 0),
        (!plain && !failed) ==> p.fwd == CONTENT_VK_READY,
        (!plain && !failed && (forward_only || writes_depth)) ==> p.def == 0,
        (!plain && !failed && !forward_only && !writes_depth) ==> p.def == CONTENT_VK_READY,
))]
pub const fn ac_content_settle_plan(
    vs_stock: bool,
    cuts: bool,
    sets_alpha: bool,
    plain: bool,
    failed: bool,
    writes_depth: bool,
    forward_only: bool,
) -> ContentSettlePlan {
    let no_def = forward_only || writes_depth;
    let own_depth = cuts || sets_alpha || !vs_stock || writes_depth;
    if plain || failed {
        ContentSettlePlan {
            no_def: if no_def { 1 } else { 0 },
            own_depth: if own_depth { 1 } else { 0 },
            moves: if !vs_stock { 1 } else { 0 },
            _pad: 0,
            fwd: 0,
            def: 0,
            depth: 0,
            cast: 0,
            cast_layer: 0,
        }
    } else {
        ContentSettlePlan {
            no_def: if no_def { 1 } else { 0 },
            own_depth: if own_depth { 1 } else { 0 },
            moves: if !vs_stock { 1 } else { 0 },
            _pad: 0,
            fwd: CONTENT_VK_READY,
            def: if no_def { 0 } else { CONTENT_VK_READY },
            depth: if own_depth { CONTENT_VK_READY } else { 0 },
            cast: if own_depth { CONTENT_VK_READY } else { 0 },
            cast_layer: if own_depth { CONTENT_VK_READY } else { 0 },
        }
    }
}

/// Locate the `[open_mark .. close_mark]` library span in `lit` (`ContentPrograms.WithRegion`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lit.len() <= u32::MAX as usize,
    ensures
        r.found != 0 ==> (
            (r.open_start as usize) + open_mark.len() <= (r.close_end as usize)
            && (r.close_end as usize) <= lit.len()
        ),
        r.found == 0 ==> (r.open_start == 0 && r.close_end == 0),
))]
pub fn ac_find_lib_region(lit: &[u8], open_mark: &[u8], close_mark: &[u8]) -> LibRegionSpan {
    if open_mark.len() == 0 || close_mark.len() == 0 {
        return LibRegionSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            open_start: 0,
            close_end: 0,
        };
    }
    let a = match ac_find_subslice(lit, 0, open_mark) {
        Some(p) => p,
        None => {
            return LibRegionSpan {
                found: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                open_start: 0,
                close_end: 0,
            };
        }
    };
    let search_from = a + open_mark.len();
    let b = match ac_find_subslice(lit, search_from, close_mark) {
        Some(p) => p,
        None => {
            return LibRegionSpan {
                found: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                open_start: 0,
                close_end: 0,
            };
        }
    };
    LibRegionSpan {
        found: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        open_start: a as u32,
        close_end: (b + close_mark.len()) as u32,
    }
}

/// Combined stock-pair verdict (`ContentPrograms.StockPair`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_is_stock_pair(
    has_native_vs: bool,
    has_native_fs: bool,
    vs_text: Option<&str>,
    fs_text: Option<&str>,
) -> bool {
    if has_native_vs || has_native_fs {
        return false;
    }
    match (vs_text, fs_text) {
        (Some(v), Some(f)) => ac_stock_shaped(v, false) && ac_stock_shaped(f, true),
        _ => false,
    }
}
