//! Verus-verified pure-Rust Cassowary/Kiwi constraint solver for NUI layouts.
//!
//! Replaces the quadratic `Loki::AssocVector` tableau scans in NWN:EE's vendored
//! Kiwi solver (`SolverImpl::substitute`, `optimize::getLeavingRow`,
//! `addWithArtificialVariable::removeColumn`, `removeConstraint::getMarkerLeavingRow`,
//! `suggestValue`, and `Row::insert`) with:
//! - Dense `u32` symbol IDs and parallel `(syms, vals)` sorted row storage
//! - A column-to-row inverted index shared by all five tableau operations
//! - Linear $O(m + n)$ two-pointer row merging into reusable scratch buffers
//! - Constant-variable pre-folding for trivial `REQUIRED var == const` pins
//! - Canonical algebraic deduplication for duplicate `REQUIRED ==` constraints
//! - Open-addressed hash maps (zero `Loki::AssocVector` $O(N^2)$ shifts)
//! - Dirty-variable tracking for $O(\text{touched})$ writeback to engine `VariableData`

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ============================================================================
// Verus-verified constants, predicates, binary search, sorted merge, and
// solver-ownership state machine.
// ============================================================================

/// Kiwi symbol types (exact match with `kiwi::impl::Symbol::Type`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SYM_INVALID: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SYM_EXTERNAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SYM_SLACK: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SYM_ERROR: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SYM_DUMMY: u8 = 4;

/// Kiwi relational operators (exact match with `kiwi::RelationalOperator`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_LE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_GE: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_EQ: u32 = 2;

/// Sentinel symbol ID representing "no symbol".
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INVALID_SYM: u32 = u32::MAX;

/// Sentinel row index representing "symbol is non-basic".
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NONE_ROW: u32 = u32::MAX;

/// Sentinel variable index for non-external symbols.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NONE_VAR: u32 = u32::MAX;

/// Sentinel written to `SolverImpl::m_id_tick` while Rust owns a NUI solver.
/// `LayoutGroup::SetChildren` resets `m_id_tick = 1`, which immediately signals a reset.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUST_ID_TICK_SENTINEL: u64 = 0x4358_4B57_0000_0002;

/// Hard upper bound on simplex pivots per optimize/dualOptimize call to guarantee termination.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PIVOTS: usize = 500_000;

/// Maximum constraints accepted before falling back to stock (prevents pathological memory).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CONSTRAINTS: usize = 1_048_576;

/// Maximum variables tracked per solver (well below `MAX_HASH_CAP` so `u32` indices never overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_VARS: usize = 1_048_576;

/// Maximum edit variables tracked per solver.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_EDITS: usize = 262_144;

/// Maximum tableau row slots allocated per solver.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ROWS: usize = 2_097_152;

/// Maximum power-of-two capacity of [`PtrMap`] (`16,777,216`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_HASH_CAP: usize = 16_777_216;

/// Sentinel key for an unoccupied slot in [`PtrMap`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PTR_EMPTY_KEY: usize = 0;

/// Sentinel key for a deleted (tombstone) slot in [`PtrMap`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PTR_TOMB_KEY: usize = usize::MAX;

/// Kiwi `strength::required` = `create(1000, 1000, 1000, 1) = 1_001_001_000.0`.
pub const STRENGTH_REQUIRED: f64 = 1_001_001_000.0;

/// Kiwi `nearZero` epsilon (`1e-8`).
pub const NEAR_ZERO_EPS: f64 = 1.0e-8;

/// Canonical duplicate-equality match tolerance (`1e-12`, 10,000x tighter than `NEAR_ZERO_EPS`).
pub const DEDUP_EPS: f64 = 1.0e-12;

/// Generation-stamped dirty-slot tracker with O(1) mark, O(dirty) drain,
/// duplicate-free output, and verified `u32::MAX` generation wraparound.
#[derive(Clone, Debug)]
pub struct VerifiedDirtyTracker {
    pub dirty_vars: Vec<u32>,
    pub dirty_mark: Vec<u32>,
    pub dirty_gen: u32,
}

/// Verified open-addressed power-of-two hash map (`usize` non-sentinel pointer keys -> `u32`)
/// with tombstone reuse, guaranteed probe termination (`used < cap`), and ghost `Map<usize, u32>` model.
#[derive(Clone, Debug)]
pub struct PtrMap {
    pub keys: Vec<usize>,
    pub vals: Vec<u32>,
    pub len: usize,
    pub used: usize,
}

/// Whether a symbol type is pivotable (`Slack` or `Error`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (kind == SYM_SLACK || kind == SYM_ERROR),
))]
pub const fn sym_is_pivotable(kind: u8) -> bool {
    kind == SYM_SLACK || kind == SYM_ERROR
}

/// Whether a symbol type is restricted (`!= External && != Invalid`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (kind != SYM_EXTERNAL && kind != SYM_INVALID),
))]
pub const fn sym_is_restricted(kind: u8) -> bool {
    kind != SYM_EXTERNAL && kind != SYM_INVALID
}

/// Whether a relational operator code is valid (`OP_LE`, `OP_GE`, or `OP_EQ`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (op == OP_LE || op == OP_GE || op == OP_EQ),
))]
pub const fn op_is_valid(op: u32) -> bool {
    op <= OP_EQ
}

/// Deterministic Bland-style leaving-row comparison: smaller ratio wins, ties broken
/// by smaller basic symbol ID (matching stock Kiwi's ascending `m_rows` scan order).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        !(ratio_lt && ratio_eq),
    ensures
        r == (ratio_lt || (ratio_eq && basic_sym < best_basic_sym)),
))]
pub const fn is_better_leaving_candidate(
    ratio_lt: bool,
    ratio_eq: bool,
    basic_sym: u32,
    best_basic_sym: u32,
) -> bool {
    ratio_lt || (ratio_eq && basic_sym < best_basic_sym)
}

/// Validate a raw engine `[t0, t_end)` element range with byte stride `stride` and cap `max_n`.
/// Rejects zero stride, inverted unsigned bounds, NULL `t0` with non-zero `t_end`, misaligned
/// byte span, and element counts exceeding `max_n`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(n) => stride > 0
                && t0 <= t_end
                && (t0 != 0 || t_end == 0)
                && ((t_end as int) - (t0 as int)) % (stride as int) == 0
                && ((t_end as int) - (t0 as int)) / (stride as int) <= max_n as int
                && n as int == ((t_end as int) - (t0 as int)) / (stride as int),
            None => stride == 0
                || t0 > t_end
                || (t0 == 0 && t_end != 0)
                || ((t_end as int) - (t0 as int)) % (stride as int) != 0
                || ((t_end as int) - (t0 as int)) / (stride as int) > max_n as int,
        },
))]
pub fn parse_term_count(t0: usize, t_end: usize, stride: usize, max_n: usize) -> Option<usize> {
    if stride == 0 || t_end < t0 || (t0 == 0 && t_end != 0) {
        return None;
    }
    let bytes = t_end - t0;
    if bytes % stride != 0 {
        return None;
    }
    let n = bytes / stride;
    if n > max_n {
        return None;
    }
    Some(n)
}

/// Binary search a strictly ascending `u32` symbol slice.
/// Returns `Ok(idx)` when `syms[idx] == target`, or `Err(pos)` with the sorted insertion index.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|i: int, j: int| 0 <= i < j < syms.len() ==> syms[i] < syms[j],
    ensures
        match r {
            Ok(idx) => idx < syms.len() && syms[idx as int] == target,
            Err(pos) => pos <= syms.len()
                && (forall|k: int| 0 <= k < pos ==> syms[k] < target)
                && (forall|k: int| pos <= k < syms.len() ==> target < syms[k]),
        },
))]
pub fn binary_search_sym(syms: &[u32], target: u32) -> Result<usize, usize> {
    let mut lo: usize = 0;
    let mut hi: usize = syms.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi,
                hi <= syms@.len(),
                forall|i: int, j: int| 0 <= i < j < syms@.len() ==> syms@[i] < syms@[j],
                forall|k: int| 0 <= k < lo ==> syms@[k] < target,
                forall|k: int| hi <= k < syms@.len() ==> target < syms@[k],
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let v = syms[mid];
        if v < target {
            lo = mid + 1;
        } else if v > target {
            hi = mid;
        } else {
            return Ok(mid);
        }
    }
    Err(lo)
}

/// Binary search a `u64` row-ID slice (stock Kiwi's `m_rows` keys).
/// Returns `Some(idx)` with `ids[idx] == target`, guaranteed complete whenever `ids` is non-decreasing.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(idx) => idx < ids.len() && ids[idx as int] == target,
            None => true,
        },
        (forall|i: int, j: int| 0 <= i < j < ids.len() ==> ids[i] <= ids[j]) ==> (
            r.is_some() <==> exists|k: int| 0 <= k < ids.len() && ids[k] == target
        ),
))]
pub fn binary_search_row_id(ids: &[u64], target: u64) -> Option<usize> {
    let n = ids.len();
    let mut lo: usize = 0;
    let mut hi: usize = n;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == ids@.len(),
                lo <= hi <= n,
                (forall|i: int, j: int| 0 <= i < j < n ==> ids@[i] <= ids@[j]) ==> (
                    (forall|i: int| 0 <= i < lo ==> ids@[i] < target)
                    && (forall|j: int| hi <= j < n ==> ids@[j] >= target)
                ),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        if ids[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < n && ids[lo] == target {
        Some(lo)
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            if forall|i: int, j: int| 0 <= i < j < ids@.len() ==> ids@[i] <= ids@[j] {
                if exists|k: int| 0 <= k < ids@.len() && ids@[k] == target {
                    let k = choose|k: int| 0 <= k < ids@.len() && ids@[k] == target;
                    if k < lo as int {
                        assert(ids@[k] < target);
                        assert(false);
                    } else if k == lo as int {
                        assert((lo as int) < (n as int) && ids@[lo as int] == target);
                        assert(false);
                    } else {
                        assert((lo as int) < k && k < (n as int));
                        assert(ids@[lo as int] >= target);
                        assert(ids@[lo as int] <= ids@[k]);
                        assert(ids@[lo as int] == target);
                        assert(false);
                    }
                }
            }
        }
        None
    }
}

/// Check whether every symbol kind in `kinds` is `SYM_DUMMY` (including empty slice).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (forall|k: int| 0 <= k < kinds.len() ==> kinds[k] == SYM_DUMMY),
))]
pub fn all_dummies_kinds(kinds: &[u8]) -> bool {
    let n = kinds.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == kinds@.len(),
                i <= n,
                forall|k: int| 0 <= k < i ==> kinds@[k] == SYM_DUMMY,
            ]);
            verus_builtin::decreases(n - i);
        });
        if kinds[i] != SYM_DUMMY {
            return false;
        }
        i += 1;
    }
    true
}

/// Find the first pivotable (`Slack` or `Error`) symbol in `syms` (parallel with `kinds`),
/// or `INVALID_SYM` if none exists. Exact match for `SolverImpl::anyPivotableSymbol`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        syms.len() == kinds.len(),
        forall|k: int| 0 <= k < syms.len() ==> syms[k] != INVALID_SYM,
    ensures
        (r == INVALID_SYM) <==> (forall|k: int| 0 <= k < kinds.len() ==> !(kinds[k] == SYM_SLACK || kinds[k] == SYM_ERROR)),
        r != INVALID_SYM ==> (exists|k: int| 0 <= k < syms.len()
            && syms[k] == r
            && (kinds[k] == SYM_SLACK || kinds[k] == SYM_ERROR)
            && (forall|j: int| 0 <= j < k ==> !(kinds[j] == SYM_SLACK || kinds[j] == SYM_ERROR))),
))]
pub fn first_pivotable_sym(syms: &[u32], kinds: &[u8]) -> u32 {
    let n = syms.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == syms@.len(),
                n == kinds@.len(),
                i <= n,
                forall|k: int| 0 <= k < n ==> syms@[k] != INVALID_SYM,
                forall|k: int| 0 <= k < i ==> !(kinds@[k] == SYM_SLACK || kinds@[k] == SYM_ERROR),
            ]);
            verus_builtin::decreases(n - i);
        });
        if sym_is_pivotable(kinds[i]) {
            #[cfg(verus_keep_ghost)]
            proof! {
                let k = i as int;
                assert(0 <= k < syms@.len()
                    && syms@[k] == syms@[i as int]
                    && (kinds@[k] == SYM_SLACK || kinds@[k] == SYM_ERROR));
            }
            return syms[i];
        }
        i += 1;
    }
    INVALID_SYM
}

/// Exact Kiwi `chooseSubject` rule:
/// 1. First `External` symbol in ascending `syms` order.
/// 2. Else `marker` if pivotable and its row coefficient is strictly negative.
/// 3. Else `other` if pivotable and its row coefficient is strictly negative.
/// 4. Else `INVALID_SYM`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        syms.len() == kinds.len(),
        forall|k: int| 0 <= k < syms.len() ==> syms[k] != INVALID_SYM,
    ensures
        (exists|k: int| 0 <= k < kinds.len() && kinds[k] == SYM_EXTERNAL) ==> (
            exists|k: int| 0 <= k < syms.len() && syms[k] == r && kinds[k] == SYM_EXTERNAL
                && (forall|j: int| 0 <= j < k ==> kinds[j] != SYM_EXTERNAL)
        ),
        (forall|k: int| 0 <= k < kinds.len() ==> kinds[k] != SYM_EXTERNAL) ==> (
            r == if (marker_kind == SYM_SLACK || marker_kind == SYM_ERROR) && marker_neg {
                marker
            } else if (other_kind == SYM_SLACK || other_kind == SYM_ERROR) && other_neg {
                other
            } else {
                INVALID_SYM
            }
        ),
))]
pub fn choose_subject_sym(
    syms: &[u32],
    kinds: &[u8],
    marker: u32,
    marker_kind: u8,
    marker_neg: bool,
    other: u32,
    other_kind: u8,
    other_neg: bool,
) -> u32 {
    let n = syms.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == syms@.len(),
                n == kinds@.len(),
                i <= n,
                forall|k: int| 0 <= k < n ==> syms@[k] != INVALID_SYM,
                forall|k: int| 0 <= k < i ==> kinds@[k] != SYM_EXTERNAL,
            ]);
            verus_builtin::decreases(n - i);
        });
        if kinds[i] == SYM_EXTERNAL {
            return syms[i];
        }
        i += 1;
    }
    if sym_is_pivotable(marker_kind) && marker_neg {
        return marker;
    }
    if sym_is_pivotable(other_kind) && other_neg {
        return other;
    }
    INVALID_SYM
}

/// Ownership decision codes for a `SolverImpl*` entering one of the 5 lifecycle hooks.
/// Adopt a clean NUI solver into Rust (replacing any stale entry for this address).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OWN_ADOPT_FRESH: u8 = 0;
/// Continue servicing an already-adopted Rust solver.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OWN_USE_RUST: u8 = 1;
/// Forward directly to stock C++ `SolverImpl`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OWN_PASS_STOCK: u8 = 2;

/// Pure, Verus-verified ownership transition rule for `SolverImpl` hooks.
///
/// Guarantees exact biconditionals for all three return codes:
/// - Non-NUI solvers (`!is_nui_group`) always pass straight to stock.
/// - A solver in stock bypass (`in_bypass`) never re-adopts during `addConstraint`/etc.;
///   only a fresh `addEditVariable` on an empty, reset (`id_tick == 1`) solver clears bypass.
/// - A Rust-owned solver whose `id_tick` was reset back to `1` (`SetChildren` reset)
///   never returns `OWN_USE_RUST`: it either re-adopts fresh or passes to stock.
/// - `solve_enabled` (server-settable knobs) is read only at the reset/adoption point: a solver
///   Rust already owns (`id_tick == RUST_ID_TICK_SENTINEL`) stays `OWN_USE_RUST` whatever the knob
///   says, so a knob flip never moves a live solver's state into stock mid-layout.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= OWN_PASS_STOCK,
        (r == OWN_USE_RUST) <==> (
            is_nui_group && has_rust_entry && id_tick == RUST_ID_TICK_SENTINEL
        ),
        (r == OWN_ADOPT_FRESH) <==> (
            is_nui_group
            && !(has_rust_entry && id_tick == RUST_ID_TICK_SENTINEL)
            && solve_enabled
            && (!in_bypass || is_add_edit)
            && cns_empty && edits_empty && id_tick == 1
        ),
        (r == OWN_PASS_STOCK) <==> (
            !is_nui_group
            || (
                !(has_rust_entry && id_tick == RUST_ID_TICK_SENTINEL)
                && (
                    !solve_enabled
                    || (in_bypass && !is_add_edit)
                    || !(cns_empty && edits_empty && id_tick == 1)
                )
            )
        ),
        (has_rust_entry && id_tick == 1u64) ==> r != OWN_USE_RUST,
))]
pub const fn decide_ownership(
    is_nui_group: bool,
    solve_enabled: bool,
    has_rust_entry: bool,
    in_bypass: bool,
    is_add_edit: bool,
    cns_empty: bool,
    edits_empty: bool,
    id_tick: u64,
) -> u8 {
    if !is_nui_group {
        return OWN_PASS_STOCK;
    }
    if has_rust_entry && id_tick == RUST_ID_TICK_SENTINEL {
        return OWN_USE_RUST;
    }
    if !solve_enabled {
        return OWN_PASS_STOCK;
    }
    if in_bypass && !is_add_edit {
        return OWN_PASS_STOCK;
    }
    if cns_empty && edits_empty && id_tick == 1 {
        OWN_ADOPT_FRESH
    } else {
        OWN_PASS_STOCK
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExVerifiedDirtyTracker(VerifiedDirtyTracker);

    #[verifier::external_type_specification]
    pub struct ExPtrMap(PtrMap);

    pub open spec fn spec_in_prefix(s: Seq<u32>, n: int, x: u32) -> bool {
        exists|i: int| 0 <= i < n && i < s.len() && #[trigger] s[i] == x
    }

    pub open spec fn spec_filter_u32(items: Seq<u32>, keep: Seq<bool>, n: int) -> Seq<u32>
        decreases (if n > 0 { n } else { 0 }),
    {
        if n <= 0 {
            Seq::empty()
        } else if keep[n - 1] {
            spec_filter_u32(items, keep, n - 1).push(items[n - 1])
        } else {
            spec_filter_u32(items, keep, n - 1)
        }
    }

    pub proof fn lemma_filter_u32_contains(items: Seq<u32>, keep: Seq<bool>, n: int)
        requires
            0 <= n <= items.len(),
            items.len() == keep.len(),
        ensures
            forall|x: u32| #[trigger] spec_filter_u32(items, keep, n).contains(x) <==> (
                exists|i: int| 0 <= i < n && keep[i] && items[i] == x
            ),
        decreases n,
    {
        if n > 0 {
            lemma_filter_u32_contains(items, keep, n - 1);
            let prev = spec_filter_u32(items, keep, n - 1);
            let cur = spec_filter_u32(items, keep, n);
            assert forall|x: u32| cur.contains(x) <==> (exists|i: int| 0 <= i < n && keep[i] && items[i] == x) by {
                if keep[n - 1] {
                    assert(cur == prev.push(items[n - 1]));
                    if cur.contains(x) {
                        let k = choose|k: int| 0 <= k < cur.len() && cur[k] == x;
                        if k < prev.len() {
                            assert(prev[k] == x);
                            assert(prev.contains(x));
                            let i = choose|i: int| 0 <= i < n - 1 && keep[i] && items[i] == x;
                            assert(0 <= i < n && keep[i] && items[i] == x);
                        } else {
                            assert(k == prev.len());
                            assert(items[n - 1] == x);
                            assert(0 <= n - 1 && n - 1 < n && keep[n - 1] && items[n - 1] == x);
                        }
                    }
                    if exists|i: int| 0 <= i < n && keep[i] && items[i] == x {
                        let i = choose|i: int| 0 <= i < n && keep[i] && items[i] == x;
                        if i < n - 1 {
                            assert(prev.contains(x));
                            let k = choose|k: int| 0 <= k < prev.len() && prev[k] == x;
                            assert(cur[k] == x);
                        } else {
                            assert(i == n - 1);
                            assert(cur[prev.len() as int] == x);
                        }
                    }
                } else {
                    assert(cur == prev);
                    if cur.contains(x) {
                        let i = choose|i: int| 0 <= i < n - 1 && keep[i] && items[i] == x;
                        assert(0 <= i < n && keep[i] && items[i] == x);
                    }
                    if exists|i: int| 0 <= i < n && keep[i] && items[i] == x {
                        let i = choose|i: int| 0 <= i < n && keep[i] && items[i] == x;
                        assert(i != n - 1);
                        assert(0 <= i < n - 1 && keep[i] && items[i] == x);
                        assert(prev.contains(x));
                    }
                }
            }
        }
    }

    pub open spec fn spec_is_pow2(cap: usize) -> bool {
        cap >= 16usize
            && cap <= MAX_HASH_CAP
            && (cap & sub(cap, 1usize)) == 0usize
    }

    proof fn lemma_pow2_init16()
        ensures
            spec_is_pow2(16usize),
    {
        assert(
            16usize >= 16usize
                && 16usize <= 16_777_216usize
                && (16usize & sub(16usize, 1usize)) == 0usize
        ) by (bit_vector);
    }

    proof fn lemma_pow2_32()
        ensures
            spec_is_pow2(32usize),
    {
        assert(
            32usize >= 16usize
                && 32usize <= 16_777_216usize
                && (32usize & sub(32usize, 1usize)) == 0usize
        ) by (bit_vector);
    }

    proof fn lemma_pow2_shl1(x: usize)
        requires
            spec_is_pow2(x),
            x < MAX_HASH_CAP,
        ensures
            spec_is_pow2(x << 1usize),
            (x << 1usize) > x,
            ((x << 1usize) >> 1usize) == x,
    {
        let nx = x << 1usize;
        assert(
            nx >= 16usize
                && nx <= 16_777_216usize
                && (nx & sub(nx, 1usize)) == 0usize
                && nx > x
                && (nx >> 1usize) == x
        ) by (bit_vector)
            requires
                x >= 16usize,
                x < 16_777_216usize,
                (x & sub(x, 1usize)) == 0usize,
                nx == (x << 1usize);
    }

    proof fn lemma_pow2_lt_max_double(cap: usize)
        requires
            spec_is_pow2(cap),
            cap < MAX_HASH_CAP,
        ensures
            cap <= 8_388_608usize,
            (cap as int) * 2 <= MAX_HASH_CAP as int,
    {
        assert(cap <= 8_388_608usize) by (bit_vector)
            requires
                cap >= 16usize,
                cap < 16_777_216usize,
                (cap & sub(cap, 1usize)) == 0usize;
    }

    pub open spec fn spec_no_dup_u32(s: Seq<u32>) -> bool {
        forall|i: int, j: int| 0 <= i < j < s.len() ==> s[i] != s[j]
    }

    pub open spec fn dirty_wf(t: &VerifiedDirtyTracker) -> bool {
        &&& t.dirty_gen != 0u32
        &&& t.dirty_mark@.len() <= MAX_VARS
        &&& (forall|k: int| 0 <= k < t.dirty_vars@.len() ==>
                (t.dirty_vars@[k] as usize) < t.dirty_mark@.len())
        &&& spec_no_dup_u32(t.dirty_vars@)
        &&& (forall|idx: int| 0 <= idx < t.dirty_mark@.len() ==>
                t.dirty_mark@[idx] <= t.dirty_gen)
        &&& (forall|idx: int| 0 <= idx < t.dirty_mark@.len() ==> (
                (t.dirty_mark@[idx] == t.dirty_gen) <==> t.dirty_vars@.contains(idx as u32)
            ))
    }

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_ptr_hash(key: usize) -> u64 {
        let k64 = key as u64;
        let x0 = (k64 >> 3u64) ^ spec_mul64(k64, 0x9e37_79b9_7f4a_7c15u64);
        let x1 = x0 ^ (x0 >> 33u64);
        let x2 = spec_mul64(x1, 0xff51_afd7_ed55_8ccdu64);
        x2 ^ (x2 >> 33u64)
    }

    pub open spec fn spec_ptr_home(key: usize, mask: usize) -> int {
        (spec_ptr_hash(key) & (mask as u64)) as int
    }

    pub open spec fn spec_cyc_idx(start: int, step: int, cap: int) -> int {
        if start + step < cap {
            start + step
        } else {
            start + step - cap
        }
    }

    pub open spec fn spec_probe_dist(home: int, pos: int, cap: int) -> int {
        if pos >= home {
            pos - home
        } else {
            pos + cap - home
        }
    }

    pub open spec fn spec_probe_key(keys: Seq<usize>, start: int, step: int) -> usize {
        keys[spec_cyc_idx(start, step, keys.len() as int)]
    }

    pub open spec fn spec_ptr_key_valid(k: usize) -> bool {
        k != PTR_EMPTY_KEY && k != PTR_TOMB_KEY
    }

    pub open spec fn spec_ptr_unique(keys: Seq<usize>) -> bool {
        forall|i: int, j: int| #![trigger keys[i], keys[j]]
            0 <= i < keys.len() && 0 <= j < keys.len() && i != j
                && spec_ptr_key_valid(keys[i]) && spec_ptr_key_valid(keys[j])
            ==> keys[i] != keys[j]
    }

    pub open spec fn spec_ptr_reachable(keys: Seq<usize>, mask: usize, pos: int) -> bool {
        let cap = keys.len() as int;
        let home = spec_ptr_home(keys[pos], mask);
        let dist = spec_probe_dist(home, pos, cap);
        forall|d: int| 0 <= d < dist ==> (#[trigger] spec_probe_key(keys, home, d)) != PTR_EMPTY_KEY
    }

    pub open spec fn spec_count_live(keys: Seq<usize>, hi: int) -> int
        decreases (if hi > 0 { hi } else { 0 }),
    {
        if hi <= 0 {
            0
        } else {
            spec_count_live(keys, hi - 1)
                + if spec_ptr_key_valid(keys[hi - 1]) { 1int } else { 0int }
        }
    }

    pub open spec fn spec_count_used(keys: Seq<usize>, hi: int) -> int
        decreases (if hi > 0 { hi } else { 0 }),
    {
        if hi <= 0 {
            0
        } else {
            spec_count_used(keys, hi - 1)
                + if keys[hi - 1] != PTR_EMPTY_KEY { 1int } else { 0int }
        }
    }

    pub open spec fn spec_ptr_contains(keys: Seq<usize>, k: usize) -> bool {
        exists|i: int| #![trigger keys[i]]
            0 <= i < keys.len() && spec_ptr_key_valid(keys[i]) && keys[i] == k
    }

    pub open spec fn spec_ptr_has_kv(keys: Seq<usize>, vals: Seq<u32>, k: usize, v: u32) -> bool {
        exists|i: int| #![trigger keys[i]]
            0 <= i < keys.len() && i < vals.len()
            && spec_ptr_key_valid(keys[i])
            && keys[i] == k
            && vals[i] == v
    }

    pub open spec fn spec_ptr_model_prefix(keys: Seq<usize>, vals: Seq<u32>, hi: int) -> Map<usize, u32>
        decreases (if hi > 0 { hi } else { 0 }),
    {
        if hi <= 0 {
            Map::<usize, u32>::empty()
        } else {
            let prev = spec_ptr_model_prefix(keys, vals, hi - 1);
            if spec_ptr_key_valid(keys[hi - 1]) {
                prev.insert(keys[hi - 1], vals[hi - 1])
            } else {
                prev
            }
        }
    }

    pub open spec fn spec_ptr_model(keys: Seq<usize>, vals: Seq<u32>) -> Map<usize, u32> {
        spec_ptr_model_prefix(keys, vals, keys.len() as int)
    }

    pub open spec fn ptr_map_model(m: &PtrMap) -> Map<usize, u32> {
        spec_ptr_model(m.keys@, m.vals@)
    }

    pub open spec fn ptr_map_wf(m: &PtrMap) -> bool {
        let cap = m.keys@.len() as int;
        &&& m.keys@.len() == m.vals@.len()
        &&& (cap == 0 ==> m.len == 0 && m.used == 0)
        &&& (cap > 0 ==> (
            16 <= cap <= MAX_HASH_CAP as int
            && spec_is_pow2(cap as usize)
            && (m.used as int) < cap
            && m.len <= m.used
            && (m.len as int) == spec_count_live(m.keys@, cap)
            && (m.used as int) == spec_count_used(m.keys@, cap)
            && spec_ptr_unique(m.keys@)
            && (forall|p: int| #![trigger m.keys@[p]]
                0 <= p < cap && spec_ptr_key_valid(m.keys@[p])
                ==> spec_ptr_reachable(m.keys@, (cap - 1) as usize, p))
        ))
    }

    proof fn lemma_ptr_home_lt_cap(key: usize, mask: usize)
        requires
            mask < MAX_HASH_CAP,
        ensures
            0 <= spec_ptr_home(key, mask) <= mask as int,
    {
        let h = spec_ptr_hash(key);
        let m = mask as u64;
        assert((h & m) <= m) by (bit_vector);
    }

    proof fn lemma_cyc_surjective(start: int, cap: int, target: int)
        requires
            cap > 0,
            0 <= start < cap,
            0 <= target < cap,
        ensures
            0 <= spec_probe_dist(start, target, cap) < cap,
            spec_cyc_idx(start, spec_probe_dist(start, target, cap), cap) == target,
    {}

    proof fn lemma_probe_dist_cyc(start: int, d: int, cap: int)
        requires
            cap > 0,
            0 <= start < cap,
            0 <= d < cap,
        ensures
            0 <= spec_cyc_idx(start, d, cap) < cap,
            spec_probe_dist(start, spec_cyc_idx(start, d, cap), cap) == d,
    {}

    proof fn lemma_count_bounds(keys: Seq<usize>, hi: int)
        requires
            0 <= hi <= keys.len(),
        ensures
            0 <= spec_count_live(keys, hi) <= spec_count_used(keys, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_bounds(keys, hi - 1);
        }
    }

    proof fn lemma_count_live_mono(keys: Seq<usize>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= keys.len(),
        ensures
            spec_count_live(keys, lo) <= spec_count_live(keys, hi),
        decreases hi - lo,
    {
        if lo < hi {
            lemma_count_live_mono(keys, lo, hi - 1);
        }
    }

    proof fn lemma_count_all_empty(keys: Seq<usize>, hi: int)
        requires
            0 <= hi <= keys.len(),
            forall|k: int| 0 <= k < hi ==> keys[k] == PTR_EMPTY_KEY,
        ensures
            spec_count_live(keys, hi) == 0,
            spec_count_used(keys, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_all_empty(keys, hi - 1);
        }
    }

    proof fn lemma_count_update(keys: Seq<usize>, hi: int, pos: int, val: usize)
        requires
            0 <= pos < keys.len(),
            0 <= hi <= keys.len(),
        ensures
            pos < hi ==> spec_count_live(keys.update(pos, val), hi)
                == spec_count_live(keys, hi)
                    + (if spec_ptr_key_valid(val) { 1int } else { 0int })
                    - (if spec_ptr_key_valid(keys[pos]) { 1int } else { 0int }),
            pos >= hi ==> spec_count_live(keys.update(pos, val), hi) == spec_count_live(keys, hi),
            pos < hi ==> spec_count_used(keys.update(pos, val), hi)
                == spec_count_used(keys, hi)
                    + (if val != PTR_EMPTY_KEY { 1int } else { 0int })
                    - (if keys[pos] != PTR_EMPTY_KEY { 1int } else { 0int }),
            pos >= hi ==> spec_count_used(keys.update(pos, val), hi) == spec_count_used(keys, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_count_update(keys, hi - 1, pos, val);
        }
    }

    proof fn lemma_count_used_lt_implies_empty(keys: Seq<usize>, hi: int)
        requires
            0 <= hi <= keys.len(),
            spec_count_used(keys, hi) < hi,
        ensures
            exists|e: int| #![trigger keys[e]] 0 <= e < hi && keys[e] == PTR_EMPTY_KEY,
        decreases hi,
    {
        if hi > 0 {
            if keys[hi - 1] == PTR_EMPTY_KEY {
                assert(0 <= hi - 1 < hi && keys[hi - 1] == PTR_EMPTY_KEY);
            } else {
                lemma_count_used_lt_implies_empty(keys, hi - 1);
            }
        }
    }

    proof fn lemma_no_tombs_used_eq_live(keys: Seq<usize>, hi: int)
        requires
            0 <= hi <= keys.len(),
            forall|k: int| 0 <= k < hi ==> keys[k] != PTR_TOMB_KEY,
        ensures
            spec_count_used(keys, hi) == spec_count_live(keys, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_no_tombs_used_eq_live(keys, hi - 1);
        }
    }

    proof fn lemma_valid_key_implies_count_live_pos(keys: Seq<usize>, hi: int, idx: int)
        requires
            0 <= idx < hi <= keys.len(),
            spec_ptr_key_valid(keys[idx]),
        ensures
            spec_count_live(keys, hi) >= 1,
        decreases hi,
    {
        lemma_count_bounds(keys, hi - 1);
        if idx < hi - 1 {
            lemma_valid_key_implies_count_live_pos(keys, hi - 1, idx);
        }
    }

    proof fn lemma_ptr_empty_not_contains(
        keys: Seq<usize>,
        mask: usize,
        start: usize,
        steps: usize,
        idx: usize,
        key: usize,
    )
        requires
            16 <= keys.len() <= MAX_HASH_CAP as int,
            mask as int == keys.len() - 1,
            spec_ptr_key_valid(key),
            forall|p: int| #![trigger keys[p]]
                0 <= p < keys.len() && spec_ptr_key_valid(keys[p])
                ==> spec_ptr_reachable(keys, mask, p),
            (start as int) < keys.len(),
            (start as int) == spec_ptr_home(key, mask),
            (steps as int) < keys.len(),
            (idx as int) < keys.len(),
            (idx as int) == spec_cyc_idx(start as int, steps as int, keys.len() as int),
            keys[idx as int] == PTR_EMPTY_KEY,
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(keys, start as int, d)) != PTR_EMPTY_KEY,
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(keys, start as int, d)) != key,
        ensures
            !spec_ptr_contains(keys, key),
    {
        let cap = keys.len() as int;
        if spec_ptr_contains(keys, key) {
            let p = choose|p: int| 0 <= p < cap && spec_ptr_key_valid(keys[p]) && keys[p] == key;
            assert(spec_ptr_reachable(keys, mask, p));
            lemma_cyc_surjective(start as int, cap, p);
            let dist = spec_probe_dist(start as int, p, cap);
            if dist < steps as int {
                assert(spec_probe_key(keys, start as int, dist) != key);
                assert(false);
            } else if dist == steps as int {
                assert(p == idx as int);
                assert(false);
            } else {
                assert(spec_probe_key(keys, start as int, steps as int) != PTR_EMPTY_KEY);
                assert(keys[idx as int] != PTR_EMPTY_KEY);
                assert(false);
            }
        }
    }

    proof fn lemma_ptr_insert_slot_ok(
        old_keys: Seq<usize>,
        old_vals: Seq<u32>,
        new_keys: Seq<usize>,
        new_vals: Seq<u32>,
        mask: usize,
        start: usize,
        steps: usize,
        dst_steps: usize,
        dst: usize,
        key: usize,
        val: u32,
    )
        requires
            old_keys.len() == old_vals.len(),
            16 <= old_keys.len() <= MAX_HASH_CAP as int,
            mask as int == old_keys.len() - 1,
            spec_ptr_key_valid(key),
            spec_ptr_unique(old_keys),
            forall|p: int| #![trigger old_keys[p]]
                0 <= p < old_keys.len() && spec_ptr_key_valid(old_keys[p])
                ==> spec_ptr_reachable(old_keys, mask, p),
            !spec_ptr_contains(old_keys, key),
            (start as int) < old_keys.len(),
            (start as int) == spec_ptr_home(key, mask),
            (dst_steps as int) <= (steps as int),
            (steps as int) < old_keys.len(),
            (dst as int) < old_keys.len(),
            (dst as int) == spec_cyc_idx(start as int, dst_steps as int, old_keys.len() as int),
            !spec_ptr_key_valid(old_keys[dst as int]),
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(old_keys, start as int, d)) != PTR_EMPTY_KEY,
            new_keys == old_keys.update(dst as int, key),
            new_vals == old_vals.update(dst as int, val),
        ensures
            spec_ptr_unique(new_keys),
            forall|p: int| #![trigger new_keys[p]]
                0 <= p < new_keys.len() && spec_ptr_key_valid(new_keys[p])
                ==> spec_ptr_reachable(new_keys, mask, p),
            spec_ptr_has_kv(new_keys, new_vals, key, val),
            forall|k: usize, v: u32|
                #![trigger spec_ptr_has_kv(new_keys, new_vals, k, v)]
                #![trigger spec_ptr_has_kv(old_keys, old_vals, k, v)]
                k != key ==> (spec_ptr_has_kv(new_keys, new_vals, k, v) <==> spec_ptr_has_kv(old_keys, old_vals, k, v)),
    {
        let cap = old_keys.len() as int;
        assert forall|i: int, j: int| #![trigger new_keys[i], new_keys[j]]
            0 <= i < cap && 0 <= j < cap && i != j
                && spec_ptr_key_valid(new_keys[i]) && spec_ptr_key_valid(new_keys[j])
            implies new_keys[i] != new_keys[j] by
        {
            if i == dst as int {
                assert(spec_ptr_key_valid(old_keys[j]));
                if old_keys[j] == key {
                    assert(spec_ptr_contains(old_keys, key));
                }
            } else if j == dst as int {
                assert(spec_ptr_key_valid(old_keys[i]));
                if old_keys[i] == key {
                    assert(spec_ptr_contains(old_keys, key));
                }
            }
        }
        assert forall|p: int| #![trigger new_keys[p]]
            0 <= p < cap && spec_ptr_key_valid(new_keys[p])
            implies spec_ptr_reachable(new_keys, mask, p) by
        {
            if p == dst as int {
                lemma_probe_dist_cyc(start as int, dst_steps as int, cap);
                let home = spec_ptr_home(key, mask);
                assert(home == start as int);
                let dist = spec_probe_dist(home, p, cap);
                assert(dist == dst_steps as int);
                assert forall|d: int| 0 <= d < dist implies (#[trigger] spec_probe_key(new_keys, home, d)) != PTR_EMPTY_KEY by {
                    let q = spec_cyc_idx(home, d, cap);
                    if q == dst as int {
                        assert(new_keys[q] == key);
                    } else {
                        assert(spec_probe_key(old_keys, start as int, d) != PTR_EMPTY_KEY);
                        assert(new_keys[q] == old_keys[q]);
                    }
                }
            } else {
                assert(spec_ptr_key_valid(old_keys[p]));
                assert(spec_ptr_reachable(old_keys, mask, p));
                let home = spec_ptr_home(new_keys[p], mask);
                let dist = spec_probe_dist(home, p, cap);
                assert forall|d: int| 0 <= d < dist implies (#[trigger] spec_probe_key(new_keys, home, d)) != PTR_EMPTY_KEY by {
                    let q = spec_cyc_idx(home, d, cap);
                    if q == dst as int {
                        assert(new_keys[q] == key);
                    } else {
                        assert(spec_probe_key(old_keys, home, d) != PTR_EMPTY_KEY);
                        assert(new_keys[q] == old_keys[q]);
                    }
                }
            }
        }
        assert(0 <= (dst as int) && (dst as int) < new_keys.len()
            && spec_ptr_key_valid(new_keys[dst as int])
            && new_keys[dst as int] == key
            && new_vals[dst as int] == val);
        assert forall|k: usize, v: u32| k != key
            implies (spec_ptr_has_kv(new_keys, new_vals, k, v) <==> spec_ptr_has_kv(old_keys, old_vals, k, v)) by
        {
            if spec_ptr_has_kv(new_keys, new_vals, k, v) {
                let p = choose|p: int| 0 <= p < cap && spec_ptr_key_valid(new_keys[p])
                    && new_keys[p] == k && new_vals[p] == v;
                assert(p != dst as int);
                assert(old_keys[p] == new_keys[p] && old_vals[p] == new_vals[p]);
            }
            if spec_ptr_has_kv(old_keys, old_vals, k, v) {
                let p = choose|p: int| 0 <= p < cap && spec_ptr_key_valid(old_keys[p])
                    && old_keys[p] == k && old_vals[p] == v;
                assert(p != dst as int);
                assert(new_keys[p] == old_keys[p] && new_vals[p] == old_vals[p]);
            }
        }
    }

    proof fn lemma_ptr_model_prefix_dom(keys: Seq<usize>, vals: Seq<u32>, hi: int, k: usize)
        requires
            keys.len() == vals.len(),
            0 <= hi <= keys.len(),
        ensures
            spec_ptr_model_prefix(keys, vals, hi).dom().contains(k)
                <==> (exists|i: int| 0 <= i < hi && spec_ptr_key_valid(keys[i]) && keys[i] == k),
        decreases hi,
    {
        if hi > 0 {
            lemma_ptr_model_prefix_dom(keys, vals, hi - 1, k);
            let prev = spec_ptr_model_prefix(keys, vals, hi - 1);
            let cur = spec_ptr_model_prefix(keys, vals, hi);
            if cur.dom().contains(k) {
                if spec_ptr_key_valid(keys[hi - 1]) && keys[hi - 1] == k {
                    assert(0 <= hi - 1 < hi && spec_ptr_key_valid(keys[hi - 1]) && keys[hi - 1] == k);
                } else {
                    assert(prev.dom().contains(k));
                    let i = choose|i: int| 0 <= i < hi - 1 && spec_ptr_key_valid(keys[i]) && keys[i] == k;
                    assert(0 <= i < hi && spec_ptr_key_valid(keys[i]) && keys[i] == k);
                }
            }
            if exists|i: int| 0 <= i < hi && spec_ptr_key_valid(keys[i]) && keys[i] == k {
                let i = choose|i: int| 0 <= i < hi && spec_ptr_key_valid(keys[i]) && keys[i] == k;
                if i == hi - 1 {
                    assert(cur.dom().contains(k));
                } else {
                    assert(0 <= i < hi - 1 && spec_ptr_key_valid(keys[i]) && keys[i] == k);
                    assert(prev.dom().contains(k));
                    assert(cur.dom().contains(k));
                }
            }
        }
    }

    proof fn lemma_ptr_model_prefix_at(keys: Seq<usize>, vals: Seq<u32>, hi: int, idx: int)
        requires
            keys.len() == vals.len(),
            0 <= idx < hi <= keys.len(),
            spec_ptr_key_valid(keys[idx]),
            spec_ptr_unique(keys),
        ensures
            spec_ptr_model_prefix(keys, vals, hi).dom().contains(keys[idx]),
            spec_ptr_model_prefix(keys, vals, hi)[keys[idx]] == vals[idx],
        decreases hi,
    {
        if idx == hi - 1 {
        } else {
            lemma_ptr_model_prefix_at(keys, vals, hi - 1, idx);
            if spec_ptr_key_valid(keys[hi - 1]) {
                assert(keys[hi - 1] != keys[idx]);
            }
        }
    }

    proof fn lemma_ptr_model_at(keys: Seq<usize>, vals: Seq<u32>, idx: int)
        requires
            keys.len() == vals.len(),
            0 <= idx < keys.len(),
            spec_ptr_key_valid(keys[idx]),
            spec_ptr_unique(keys),
        ensures
            spec_ptr_model(keys, vals).dom().contains(keys[idx]),
            spec_ptr_model(keys, vals)[keys[idx]] == vals[idx],
    {
        lemma_ptr_model_prefix_at(keys, vals, keys.len() as int, idx);
    }

    proof fn lemma_ptr_model_empty(keys: Seq<usize>, vals: Seq<u32>)
        requires
            keys.len() == vals.len(),
            forall|i: int| 0 <= i < keys.len() ==> !spec_ptr_key_valid(keys[i]),
        ensures
            spec_ptr_model(keys, vals) == Map::<usize, u32>::empty(),
    {
        let m = spec_ptr_model(keys, vals);
        let e = Map::<usize, u32>::empty();
        assert forall|k: usize| !m.dom().contains(k) by {
            lemma_ptr_model_prefix_dom(keys, vals, keys.len() as int, k);
            if m.dom().contains(k) {
                let i = choose|i: int| 0 <= i < keys.len() && spec_ptr_key_valid(keys[i]) && keys[i] == k;
                assert(!spec_ptr_key_valid(keys[i]));
            }
        }
        assert(m.dom() =~= e.dom());
        assert(m =~= e);
    }

    proof fn lemma_ptr_model_insert(
        old_keys: Seq<usize>,
        old_vals: Seq<u32>,
        new_keys: Seq<usize>,
        new_vals: Seq<u32>,
        key: usize,
        val: u32,
    )
        requires
            old_keys.len() == old_vals.len(),
            new_keys.len() == new_vals.len(),
            spec_ptr_unique(old_keys),
            spec_ptr_unique(new_keys),
            spec_ptr_has_kv(new_keys, new_vals, key, val),
            forall|k: usize, v: u32|
                #![trigger spec_ptr_has_kv(new_keys, new_vals, k, v)]
                #![trigger spec_ptr_has_kv(old_keys, old_vals, k, v)]
                k != key ==> (spec_ptr_has_kv(new_keys, new_vals, k, v) <==> spec_ptr_has_kv(old_keys, old_vals, k, v)),
        ensures
            spec_ptr_model(new_keys, new_vals) == spec_ptr_model(old_keys, old_vals).insert(key, val),
    {
        let nm = spec_ptr_model(new_keys, new_vals);
        let om = spec_ptr_model(old_keys, old_vals);
        let target = om.insert(key, val);
        assert forall|k: usize| nm.dom().contains(k) <==> target.dom().contains(k) by {
            lemma_ptr_model_prefix_dom(new_keys, new_vals, new_keys.len() as int, k);
            lemma_ptr_model_prefix_dom(old_keys, old_vals, old_keys.len() as int, k);
            if k == key {
                let p = choose|p: int| 0 <= p < new_keys.len()
                    && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == key && new_vals[p] == val;
                lemma_ptr_model_at(new_keys, new_vals, p);
            } else {
                if nm.dom().contains(k) {
                    let p = choose|p: int| 0 <= p < new_keys.len()
                        && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k;
                    let v = new_vals[p];
                    assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
                    assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
                    let q = choose|q: int| 0 <= q < old_keys.len()
                        && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k && old_vals[q] == v;
                    lemma_ptr_model_at(old_keys, old_vals, q);
                }
                if target.dom().contains(k) {
                    assert(om.dom().contains(k));
                    let q = choose|q: int| 0 <= q < old_keys.len()
                        && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k;
                    let v = old_vals[q];
                    assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
                    assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
                    let p = choose|p: int| 0 <= p < new_keys.len()
                        && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k && new_vals[p] == v;
                    lemma_ptr_model_at(new_keys, new_vals, p);
                }
            }
        }
        assert(nm.dom() =~= target.dom());
        assert forall|k: usize| nm.dom().contains(k) implies nm[k] == target[k] by {
            lemma_ptr_model_prefix_dom(new_keys, new_vals, new_keys.len() as int, k);
            if k == key {
                let p = choose|p: int| 0 <= p < new_keys.len()
                    && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == key && new_vals[p] == val;
                lemma_ptr_model_at(new_keys, new_vals, p);
                assert(nm[key] == val);
                assert(target[key] == val);
            } else {
                let p = choose|p: int| 0 <= p < new_keys.len()
                    && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k;
                let v = new_vals[p];
                lemma_ptr_model_at(new_keys, new_vals, p);
                assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
                assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
                let q = choose|q: int| 0 <= q < old_keys.len()
                    && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k && old_vals[q] == v;
                lemma_ptr_model_at(old_keys, old_vals, q);
                assert(nm[k] == v && om[k] == v && target[k] == v);
            }
        }
        assert(nm =~= target);
    }

    proof fn lemma_ptr_model_remove(
        old_keys: Seq<usize>,
        old_vals: Seq<u32>,
        new_keys: Seq<usize>,
        new_vals: Seq<u32>,
        key: usize,
    )
        requires
            old_keys.len() == old_vals.len(),
            new_keys.len() == new_vals.len(),
            spec_ptr_unique(old_keys),
            spec_ptr_unique(new_keys),
            !spec_ptr_contains(new_keys, key),
            forall|k: usize, v: u32|
                #![trigger spec_ptr_has_kv(new_keys, new_vals, k, v)]
                #![trigger spec_ptr_has_kv(old_keys, old_vals, k, v)]
                k != key ==> (spec_ptr_has_kv(new_keys, new_vals, k, v) <==> spec_ptr_has_kv(old_keys, old_vals, k, v)),
        ensures
            spec_ptr_model(new_keys, new_vals) == spec_ptr_model(old_keys, old_vals).remove(key),
    {
        let nm = spec_ptr_model(new_keys, new_vals);
        let om = spec_ptr_model(old_keys, old_vals);
        let target = om.remove(key);
        assert forall|k: usize| nm.dom().contains(k) <==> target.dom().contains(k) by {
            lemma_ptr_model_prefix_dom(new_keys, new_vals, new_keys.len() as int, k);
            lemma_ptr_model_prefix_dom(old_keys, old_vals, old_keys.len() as int, k);
            if k == key {
                assert(!nm.dom().contains(key));
                assert(!target.dom().contains(key));
            } else {
                if nm.dom().contains(k) {
                    let p = choose|p: int| 0 <= p < new_keys.len()
                        && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k;
                    let v = new_vals[p];
                    assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
                    assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
                    let q = choose|q: int| 0 <= q < old_keys.len()
                        && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k && old_vals[q] == v;
                    lemma_ptr_model_at(old_keys, old_vals, q);
                }
                if target.dom().contains(k) {
                    assert(om.dom().contains(k));
                    let q = choose|q: int| 0 <= q < old_keys.len()
                        && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k;
                    let v = old_vals[q];
                    assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
                    assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
                    let p = choose|p: int| 0 <= p < new_keys.len()
                        && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k && new_vals[p] == v;
                    lemma_ptr_model_at(new_keys, new_vals, p);
                }
            }
        }
        assert(nm.dom() =~= target.dom());
        assert forall|k: usize| nm.dom().contains(k) implies nm[k] == target[k] by {
            lemma_ptr_model_prefix_dom(new_keys, new_vals, new_keys.len() as int, k);
            assert(k != key);
            let p = choose|p: int| 0 <= p < new_keys.len()
                && spec_ptr_key_valid(new_keys[p]) && new_keys[p] == k;
            let v = new_vals[p];
            lemma_ptr_model_at(new_keys, new_vals, p);
            assert(spec_ptr_has_kv(new_keys, new_vals, k, v));
            assert(spec_ptr_has_kv(old_keys, old_vals, k, v));
            let q = choose|q: int| 0 <= q < old_keys.len()
                && spec_ptr_key_valid(old_keys[q]) && old_keys[q] == k && old_vals[q] == v;
            lemma_ptr_model_at(old_keys, old_vals, q);
            assert(nm[k] == v && om[k] == v && target[k] == v);
        }
        assert(nm =~= target);
    }

    proof fn lemma_ptr_model_eq(
        k1: Seq<usize>,
        v1: Seq<u32>,
        k2: Seq<usize>,
        v2: Seq<u32>,
    )
        requires
            k1.len() == v1.len(),
            k2.len() == v2.len(),
            spec_ptr_unique(k1),
            spec_ptr_unique(k2),
            forall|k: usize, v: u32|
                #![trigger spec_ptr_has_kv(k1, v1, k, v)]
                #![trigger spec_ptr_has_kv(k2, v2, k, v)]
                spec_ptr_has_kv(k1, v1, k, v) <==> spec_ptr_has_kv(k2, v2, k, v),
        ensures
            spec_ptr_model(k1, v1) == spec_ptr_model(k2, v2),
    {
        let m1 = spec_ptr_model(k1, v1);
        let m2 = spec_ptr_model(k2, v2);
        assert forall|k: usize| m1.dom().contains(k) <==> m2.dom().contains(k) by {
            lemma_ptr_model_prefix_dom(k1, v1, k1.len() as int, k);
            lemma_ptr_model_prefix_dom(k2, v2, k2.len() as int, k);
            if m1.dom().contains(k) {
                let p = choose|p: int| 0 <= p < k1.len() && spec_ptr_key_valid(k1[p]) && k1[p] == k;
                let v = v1[p];
                assert(spec_ptr_has_kv(k1, v1, k, v));
                assert(spec_ptr_has_kv(k2, v2, k, v));
                let q = choose|q: int| 0 <= q < k2.len() && spec_ptr_key_valid(k2[q]) && k2[q] == k && v2[q] == v;
                lemma_ptr_model_at(k2, v2, q);
            }
            if m2.dom().contains(k) {
                let q = choose|q: int| 0 <= q < k2.len() && spec_ptr_key_valid(k2[q]) && k2[q] == k;
                let v = v2[q];
                assert(spec_ptr_has_kv(k2, v2, k, v));
                assert(spec_ptr_has_kv(k1, v1, k, v));
                let p = choose|p: int| 0 <= p < k1.len() && spec_ptr_key_valid(k1[p]) && k1[p] == k && v1[p] == v;
                lemma_ptr_model_at(k1, v1, p);
            }
        }
        assert(m1.dom() =~= m2.dom());
        assert forall|k: usize| m1.dom().contains(k) implies m1[k] == m2[k] by {
            lemma_ptr_model_prefix_dom(k1, v1, k1.len() as int, k);
            let p = choose|p: int| 0 <= p < k1.len() && spec_ptr_key_valid(k1[p]) && k1[p] == k;
            let v = v1[p];
            lemma_ptr_model_at(k1, v1, p);
            assert(spec_ptr_has_kv(k1, v1, k, v));
            assert(spec_ptr_has_kv(k2, v2, k, v));
            let q = choose|q: int| 0 <= q < k2.len() && spec_ptr_key_valid(k2[q]) && k2[q] == k && v2[q] == v;
            lemma_ptr_model_at(k2, v2, q);
            assert(m1[k] == v && m2[k] == v);
        }
        assert(m1 =~= m2);
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(out)@ == old(out)@.push(val),
        forall|x: u32| #[trigger] final(out)@.contains(x) <==> (old(out)@.contains(x) || x == val),
))]
fn vec_push_u32(out: &mut Vec<u32>, val: u32) {
    out.push(val);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|x: u32| out@.contains(x) <==> (old(out)@.contains(x) || x == val) by {
            if out@.contains(x) {
                let k = choose|k: int| 0 <= k < out@.len() && out@[k] == x;
                if k < old(out)@.len() {
                    assert(old(out)@[k] == x);
                } else {
                    assert(k == old(out)@.len());
                    assert(x == val);
                }
            }
            if old(out)@.contains(x) {
                let k = choose|k: int| 0 <= k < old(out)@.len() && old(out)@[k] == x;
                assert(out@[k] == x);
            }
            if x == val {
                assert(out@[old(out)@.len() as int] == val);
            }
        }
    }
}

/// Verified two-pointer union of strictly ascending symbol ID slices `a` and `b`,
/// excluding `exclude`. Proves strict ascending order, uniqueness, exclusion of
/// `exclude`, exact set membership `<==>`, and bounded output length (`<= a.len() + b.len()`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        forall|i: int, j: int| 0 <= i < j < a.len() ==> a[i] < a[j],
        forall|i: int, j: int| 0 <= i < j < b.len() ==> b[i] < b[j],
        a.len() + b.len() <= usize::MAX,
    ensures
        forall|i: int, j: int| 0 <= i < j < final(out).len() ==> final(out)[i] < final(out)[j],
        forall|i: int| 0 <= i < final(out).len() ==> final(out)[i] != exclude,
        final(out).len() <= a.len() + b.len(),
        forall|x: u32| #[trigger] final(out)@.contains(x) <==> ((a@.contains(x) || b@.contains(x)) && x != exclude),
))]
pub fn merge_sorted_syms_excluding(a: &[u32], b: &[u32], exclude: u32, out: &mut Vec<u32>) {
    out.clear();
    let na = a.len();
    let nb = b.len();
    let mut ia: usize = 0;
    let mut ib: usize = 0;
    while ia < na || ib < nb {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                na == a@.len(),
                nb == b@.len(),
                ia <= na,
                ib <= nb,
                na + nb <= usize::MAX,
                out@.len() <= ia + ib,
                forall|i: int, j: int| 0 <= i < j < na ==> a@[i] < a@[j],
                forall|i: int, j: int| 0 <= i < j < nb ==> b@[i] < b@[j],
                forall|i: int, j: int| 0 <= i < j < out@.len() ==> out@[i] < out@[j],
                forall|i: int| 0 <= i < out@.len() ==> out@[i] != exclude,
                out@.len() > 0 && ia < na ==> out@[out@.len() - 1] < a@[ia as int],
                out@.len() > 0 && ib < nb ==> out@[out@.len() - 1] < b@[ib as int],
                forall|x: u32| #[trigger] out@.contains(x) <==> (
                    (spec_in_prefix(a@, ia as int, x) || spec_in_prefix(b@, ib as int, x))
                    && x != exclude
                ),
            ]);
            verus_builtin::decreases((na - ia) + (nb - ib));
        });
        #[cfg(verus_keep_ghost)]
        let prev_ia = ia;
        #[cfg(verus_keep_ghost)]
        let prev_ib = ib;
        let pick: u32;
        if ia < na && (ib >= nb || a[ia] < b[ib]) {
            pick = a[ia];
            ia += 1;
        } else if ib < nb && (ia >= na || b[ib] < a[ia]) {
            pick = b[ib];
            ib += 1;
        } else {
            pick = a[ia];
            ia += 1;
            ib += 1;
        }
        if pick != exclude {
            vec_push_u32(out, pick);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|x: u32|
                out@.contains(x) <==> (
                    (spec_in_prefix(a@, ia as int, x) || spec_in_prefix(b@, ib as int, x))
                    && x != exclude
                ) by
            {
                if spec_in_prefix(a@, ia as int, x) {
                    let p = choose|p: int| 0 <= p < ia as int && p < a@.len() && a@[p] == x;
                    if p < prev_ia as int {
                        assert(spec_in_prefix(a@, prev_ia as int, x));
                    } else {
                        assert(p == prev_ia as int);
                        assert(x == pick);
                    }
                }
                if spec_in_prefix(b@, ib as int, x) {
                    let q = choose|q: int| 0 <= q < ib as int && q < b@.len() && b@[q] == x;
                    if q < prev_ib as int {
                        assert(spec_in_prefix(b@, prev_ib as int, x));
                    } else {
                        assert(q == prev_ib as int);
                        assert(x == pick);
                    }
                }
                if spec_in_prefix(a@, prev_ia as int, x) {
                    let p = choose|p: int| 0 <= p < prev_ia as int && p < a@.len() && a@[p] == x;
                    assert(0 <= p < ia as int && a@[p] == x);
                }
                if spec_in_prefix(b@, prev_ib as int, x) {
                    let q = choose|q: int| 0 <= q < prev_ib as int && q < b@.len() && b@[q] == x;
                    assert(0 <= q < ib as int && b@[q] == x);
                }
                if x == pick {
                    if ia > prev_ia {
                        assert(0 <= prev_ia as int && (prev_ia as int) < ia as int && a@[prev_ia as int] == pick);
                    } else {
                        assert(0 <= prev_ib as int && (prev_ib as int) < ib as int && b@[prev_ib as int] == pick);
                    }
                }
            }
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|x: u32| out@.contains(x) <==> ((a@.contains(x) || b@.contains(x)) && x != exclude) by {
            assert(spec_in_prefix(a@, na as int, x) <==> a@.contains(x)) by {
                if spec_in_prefix(a@, na as int, x) {
                    let p = choose|p: int| 0 <= p < na as int && p < a@.len() && a@[p] == x;
                    assert(a@[p] == x);
                }
                if a@.contains(x) {
                    let p = choose|p: int| 0 <= p < a@.len() && a@[p] == x;
                    assert(0 <= p < na as int && p < a@.len() && a@[p] == x);
                }
            }
            assert(spec_in_prefix(b@, nb as int, x) <==> b@.contains(x)) by {
                if spec_in_prefix(b@, nb as int, x) {
                    let q = choose|q: int| 0 <= q < nb as int && q < b@.len() && b@[q] == x;
                    assert(b@[q] == x);
                }
                if b@.contains(x) {
                    let q = choose|q: int| 0 <= q < b@.len() && b@[q] == x;
                    assert(0 <= q < nb as int && q < b@.len() && b@[q] == x);
                }
            }
        }
    }
}

/// Verified in-place compaction of column-index row IDs keeping every index `i` where `keep[i]`
/// is true while preserving relative order. Proves `w <= i <= items.len()`, zero OOB, exact
/// filtered subsequence equality, and exact element-preservation biconditional.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(w =>
    requires
        old(items).len() == keep.len(),
    ensures
        final(items).len() == old(items).len(),
        w <= final(items).len(),
        final(items)@.subrange(0, w as int) == spec_filter_u32(old(items)@, keep@, old(items).len() as int),
        forall|x: u32| #[trigger] final(items)@.subrange(0, w as int).contains(x) <==> (
            exists|i: int| 0 <= i < old(items).len() && keep[i] && old(items)[i] == x
        ),
))]
pub fn compact_live_col_rows(items: &mut [u32], keep: &[bool]) -> usize {
    let n = items.len();
    let mut w: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == old(items)@.len(),
                n == items@.len(),
                n == keep@.len(),
                w <= i,
                i <= n,
                items@.subrange(0, w as int) == spec_filter_u32(old(items)@, keep@, i as int),
                forall|p: int| i as int <= p < n as int ==> items@[p] == old(items)@[p],
            ]);
            verus_builtin::decreases(n - i);
        });
        if keep[i] {
            let v = items[i];
            items[w] = v;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(v == old(items)@[i as int]);
                assert(items@.subrange(0, (w + 1) as int) =~= spec_filter_u32(old(items)@, keep@, (i + 1) as int));
            }
            w += 1;
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(items@.subrange(0, w as int) =~= spec_filter_u32(old(items)@, keep@, (i + 1) as int));
            }
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_filter_u32_contains(old(items)@, keep@, n as int);
    }
    w
}

/// Compute next power-of-two hash table capacity >= `min_cap.max(16)`, capped at `1 << 24`.
/// Proves power-of-two, exact minimality (`r > 16 ==> (r >> 1) < min_cap`), and cap clamping.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 16,
        r <= MAX_HASH_CAP,
        spec_is_pow2(r),
        min_cap <= MAX_HASH_CAP ==> r >= min_cap,
        min_cap > MAX_HASH_CAP ==> r == MAX_HASH_CAP,
        r > 16 ==> (r >> 1usize) < min_cap,
))]
pub fn next_pow2_cap(min_cap: usize) -> usize {
    let mut cap: usize = 16;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pow2_init16();
    }
    while cap < min_cap && cap < MAX_HASH_CAP {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                spec_is_pow2(cap),
                cap > 16 ==> (cap >> 1usize) < min_cap,
            ]);
            verus_builtin::decreases(MAX_HASH_CAP - cap);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_shl1(cap);
        }
        cap = cap << 1usize;
    }
    cap
}

/// Construct an empty dirty-variable tracker (`dirty_gen == 1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        dirty_wf(&r),
        r.dirty_vars@.len() == 0,
        r.dirty_mark@.len() == 0,
        r.dirty_gen == 1,
))]
pub fn new_dirty_tracker() -> VerifiedDirtyTracker {
    VerifiedDirtyTracker {
        dirty_vars: Vec::new(),
        dirty_mark: Vec::new(),
        dirty_gen: 1,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for VerifiedDirtyTracker {
    fn default() -> Self {
        new_dirty_tracker()
    }
}

impl VerifiedDirtyTracker {
    /// Construct an empty dirty-variable tracker (`dirty_gen == 1`).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_dirty_tracker()
    }

    /// Clear all slots and reset generation to `1`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            dirty_wf(final(self)),
            final(self).dirty_vars@.len() == 0,
            final(self).dirty_mark@.len() == 0,
            final(self).dirty_gen == 1,
    ))]
    pub fn reset(&mut self) {
        self.dirty_vars.clear();
        self.dirty_mark.clear();
        self.dirty_gen = 1;
    }

    /// Append a clean slot (`mark == 0`) corresponding to a newly registered variable.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_wf(old(self)),
            old(self).dirty_mark@.len() < MAX_VARS,
        ensures
            dirty_wf(final(self)),
            final(self).dirty_mark@.len() == old(self).dirty_mark@.len() + 1,
            final(self).dirty_vars@ == old(self).dirty_vars@,
            final(self).dirty_gen == old(self).dirty_gen,
    ))]
    pub fn push_slot(&mut self) {
        self.dirty_mark.push(0);
        #[cfg(verus_keep_ghost)]
        proof! {
            let new_idx = old(self).dirty_mark@.len();
            assert(!self.dirty_vars@.contains(new_idx as u32)) by {
                if self.dirty_vars@.contains(new_idx as u32) {
                    let k = choose|k: int|
                        0 <= k < self.dirty_vars@.len() && self.dirty_vars@[k] == new_idx as u32;
                    assert((self.dirty_vars@[k] as usize) < new_idx);
                    assert(false);
                }
            }
        }
    }

    /// Mark variable slot `var_idx` dirty in O(1) without duplicates.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_wf(old(self)),
            (var_idx as usize) < old(self).dirty_mark@.len(),
        ensures
            dirty_wf(final(self)),
            final(self).dirty_mark@.len() == old(self).dirty_mark@.len(),
            final(self).dirty_gen == old(self).dirty_gen,
            final(self).dirty_vars@.contains(var_idx),
            forall|v: u32| #[trigger] final(self).dirty_vars@.contains(v) <==> (
                old(self).dirty_vars@.contains(v) || v == var_idx
            ),
    ))]
    pub fn mark(&mut self, var_idx: u32) {
        let idx = var_idx as usize;
        if self.dirty_mark[idx] != self.dirty_gen {
            self.dirty_mark[idx] = self.dirty_gen;
            vec_push_u32(&mut self.dirty_vars, var_idx);
            #[cfg(verus_keep_ghost)]
            proof! {
                let old_len = old(self).dirty_vars@.len();
                assert(MAX_VARS <= u32::MAX as usize);
                assert((idx as int) as u32 == var_idx);
                assert(!old(self).dirty_vars@.contains(var_idx));
                assert forall|i: int, j: int| 0 <= i < j < self.dirty_vars@.len()
                    implies self.dirty_vars@[i] != self.dirty_vars@[j] by
                {
                    if j < old_len {
                        assert(self.dirty_vars@[i] == old(self).dirty_vars@[i]);
                        assert(self.dirty_vars@[j] == old(self).dirty_vars@[j]);
                    } else {
                        assert(j == old_len);
                        assert(self.dirty_vars@[j] == var_idx);
                        assert(self.dirty_vars@[i] == old(self).dirty_vars@[i]);
                        if old(self).dirty_vars@[i] == var_idx {
                            assert(old(self).dirty_vars@.contains(var_idx));
                        }
                    }
                }
                assert forall|p: int| 0 <= p < self.dirty_mark@.len()
                    implies ((self.dirty_mark@[p] == self.dirty_gen) <==> self.dirty_vars@.contains(p as u32)) by
                {
                    if p == idx as int {
                        assert(p as u32 == var_idx);
                        assert(self.dirty_mark@[p] == self.dirty_gen);
                        assert(self.dirty_vars@.contains(var_idx));
                    } else {
                        assert(p as u32 != var_idx);
                        assert(self.dirty_mark@[p] == old(self).dirty_mark@[p]);
                    }
                }
            }
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((idx as int) as u32 == var_idx);
                assert(self.dirty_vars@.contains(var_idx));
            }
        }
    }

    /// Finish draining `dirty_vars` and advance `dirty_gen` (clearing `dirty_mark` cleanly on `u32::MAX` wraparound).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_wf(old(self)),
        ensures
            dirty_wf(final(self)),
            final(self).dirty_vars@.len() == 0,
            final(self).dirty_mark@.len() == old(self).dirty_mark@.len(),
            final(self).dirty_gen == (if old(self).dirty_gen == u32::MAX { 1u32 } else { (old(self).dirty_gen + 1) as u32 }),
    ))]
    pub fn finish_drain(&mut self) {
        self.dirty_vars.clear();
        if self.dirty_gen == u32::MAX {
            let n = self.dirty_mark.len();
            let mut i: usize = 0;
            while i < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= n,
                        n == self.dirty_mark@.len(),
                        n == old(self).dirty_mark@.len(),
                        n <= MAX_VARS,
                        self.dirty_vars@.len() == 0,
                        forall|k: int| 0 <= k < i as int ==> self.dirty_mark@[k] == 0u32,
                    ]);
                    verus_builtin::decreases(n - i);
                });
                self.dirty_mark[i] = 0;
                i += 1;
            }
            self.dirty_gen = 1;
        } else {
            self.dirty_gen = self.dirty_gen + 1;
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_mul64(a, b),
))]
fn mul64_wrap(a: u64, b: u64) -> u64 {
    let a128: u128 = a as u128;
    let b128: u128 = b as u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((a128 as int) * (b128 as int) <= u128::MAX as int) by (nonlinear_arith)
            requires 0 <= a128 <= u64::MAX as u128, 0 <= b128 <= u64::MAX as u128;
    }
    let prod: u128 = a128 * b128;
    let rem: u128 = prod % 0x1_0000_0000_0000_0000u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0x1_0000_0000_0000_0000u128 as int == (u64::MAX as int) + 1);
    }
    rem as u64
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        mask < MAX_HASH_CAP,
    ensures
        r <= mask,
        r as int == spec_ptr_home(key, mask),
))]
fn ptr_hash_idx(key: usize, mask: usize) -> usize {
    let k64: u64 = key as u64;
    let x0 = (k64 >> 3u64) ^ mul64_wrap(k64, 0x9e37_79b9_7f4a_7c15u64);
    let x1 = x0 ^ (x0 >> 33u64);
    let x2 = mul64_wrap(x1, 0xff51_afd7_ed55_8ccdu64);
    let h = x2 ^ (x2 >> 33u64);
    let m: u64 = mask as u64;
    let idx64: u64 = h & m;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((h & m) <= m) by (bit_vector);
    }
    idx64 as usize
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_is_pow2(new_cap),
    ensures
        ptr_map_wf(&r),
        r.keys@.len() == new_cap,
        r.vals@.len() == new_cap,
        r.len == 0,
        r.used == 0,
        ptr_map_model(&r) == Map::<usize, u32>::empty(),
        forall|p: int| 0 <= p < r.keys@.len() ==> r.keys@[p] == PTR_EMPTY_KEY,
))]
fn ptr_map_with_exact_cap(new_cap: usize) -> PtrMap {
    let mut keys: Vec<usize> = Vec::with_capacity(new_cap);
    let mut vals: Vec<u32> = Vec::with_capacity(new_cap);
    let mut z: usize = 0;
    while z < new_cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= new_cap,
                spec_is_pow2(new_cap),
                keys@.len() == z,
                vals@.len() == z,
                forall|k: int| 0 <= k < z as int ==> keys@[k] == PTR_EMPTY_KEY,
            ]);
            verus_builtin::decreases(new_cap - z);
        });
        keys.push(PTR_EMPTY_KEY);
        vals.push(0);
        z += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_all_empty(keys@, new_cap as int);
        lemma_ptr_model_empty(keys@, vals@);
    }
    PtrMap {
        keys,
        vals,
        len: 0,
        used: 0,
    }
}

/// Construct an empty unallocated [`PtrMap`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ptr_map_wf(&r),
        ptr_map_model(&r) == Map::<usize, u32>::empty(),
        r.len == 0,
        r.used == 0,
))]
pub fn new_ptr_map() -> PtrMap {
    let keys: Vec<usize> = Vec::new();
    let vals: Vec<u32> = Vec::new();
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_ptr_model_empty(keys@, vals@);
    }
    PtrMap {
        keys,
        vals,
        len: 0,
        used: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for PtrMap {
    fn default() -> Self {
        new_ptr_map()
    }
}

impl PtrMap {
    /// Construct an empty unallocated [`PtrMap`].
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_ptr_map()
    }

    /// Number of live entries currently stored.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(self),
        ensures
            r == self.len,
    ))]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the map holds zero live entries.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(self),
        ensures
            r == (self.len == 0),
    ))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Clear all slots and tombstones in place while preserving allocated capacity.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            ptr_map_wf(old(self)),
        ensures
            ptr_map_wf(final(self)),
            ptr_map_model(final(self)) == Map::<usize, u32>::empty(),
            final(self).len == 0,
            final(self).used == 0,
            final(self).keys@.len() == old(self).keys@.len(),
    ))]
    pub fn clear(&mut self) {
        let cap = self.keys.len();
        let mut i: usize = 0;
        while i < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= cap,
                    cap == self.keys@.len(),
                    cap == self.vals@.len(),
                    cap == old(self).keys@.len(),
                    cap == 0 || spec_is_pow2(cap),
                    forall|k: int| 0 <= k < i as int ==> self.keys@[k] == PTR_EMPTY_KEY,
                ]);
                verus_builtin::decreases(cap - i);
            });
            self.keys[i] = PTR_EMPTY_KEY;
            i += 1;
        }
        self.len = 0;
        self.used = 0;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_all_empty(self.keys@, cap as int);
            lemma_ptr_model_empty(self.keys@, self.vals@);
        }
    }

    /// Look up `key` in O(1) expected time.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(self),
        ensures
            match r {
                Some(v) => spec_ptr_key_valid(key)
                    && ptr_map_model(self).dom().contains(key)
                    && ptr_map_model(self)[key] == v,
                None => !ptr_map_model(self).dom().contains(key),
            },
    ))]
    pub fn get(&self, key: usize) -> Option<u32> {
        let cap = self.keys.len();
        if cap == 0 || key == PTR_EMPTY_KEY || key == PTR_TOMB_KEY {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!spec_ptr_contains(self.keys@, key));
                lemma_ptr_model_prefix_dom(self.keys@, self.vals@, self.keys@.len() as int, key);
            }
            return None;
        }
        let mask = cap - 1;
        let start = ptr_hash_idx(key, mask);
        let mut idx = start;
        let mut steps: usize = 0;
        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ptr_map_wf(self),
                    spec_ptr_key_valid(key),
                    cap == self.keys@.len(),
                    16 <= cap <= MAX_HASH_CAP,
                    mask == cap - 1,
                    steps <= cap,
                    start < cap,
                    start as int == spec_ptr_home(key, mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != PTR_EMPTY_KEY,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != key,
                ]);
                verus_builtin::decreases(cap - steps);
            });
            let k = self.keys[idx];
            if k == key {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_ptr_model_at(self.keys@, self.vals@, idx as int);
                }
                return Some(self.vals[idx]);
            }
            if k == PTR_EMPTY_KEY {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_ptr_empty_not_contains(self.keys@, mask, start, steps, idx, key);
                    lemma_ptr_model_prefix_dom(self.keys@, self.vals@, self.keys@.len() as int, key);
                }
                return None;
            }
            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_used_lt_implies_empty(self.keys@, cap as int);
            let e = choose|e: int| 0 <= e < cap as int && self.keys@[e] == PTR_EMPTY_KEY;
            lemma_cyc_surjective(start as int, cap as int, e);
            let d = spec_probe_dist(start as int, e, cap as int);
            assert(spec_probe_key(self.keys@, start as int, d) != PTR_EMPTY_KEY);
            assert(self.keys@[e] != PTR_EMPTY_KEY);
            assert(false);
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(old(self)),
            spec_ptr_key_valid(key),
            old(self).keys@.len() >= 16,
            old(self).used + 1 < old(self).keys@.len(),
        ensures
            ptr_map_wf(final(self)),
            final(self).keys@.len() == old(self).keys@.len(),
            ptr_map_model(final(self)) == ptr_map_model(old(self)).insert(key, val),
            spec_ptr_has_kv(final(self).keys@, final(self).vals@, key, val),
            forall|k2: usize, v2: u32|
                #![trigger spec_ptr_has_kv(final(self).keys@, final(self).vals@, k2, v2)]
                #![trigger spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2)]
                k2 != key ==> (
                    spec_ptr_has_kv(final(self).keys@, final(self).vals@, k2, v2)
                    <==> spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2)
                ),
            match r {
                Some(prev) => ptr_map_model(old(self)).dom().contains(key)
                    && ptr_map_model(old(self))[key] == prev
                    && final(self).len == old(self).len,
                None => !ptr_map_model(old(self)).dom().contains(key)
                    && final(self).len == old(self).len + 1,
            },
            (forall|p: int| 0 <= p < old(self).keys@.len() ==> old(self).keys@[p] != PTR_TOMB_KEY) ==> (
                (forall|p: int| 0 <= p < final(self).keys@.len() ==> final(self).keys@[p] != PTR_TOMB_KEY)
                && final(self).used == final(self).len
            ),
    ))]
    fn insert_no_grow(&mut self, key: usize, val: u32) -> Option<u32> {
        let cap = self.keys.len();
        let mask = cap - 1;
        let start = ptr_hash_idx(key, mask);
        let mut idx = start;
        let mut steps: usize = 0;
        let mut has_tomb = false;
        let mut tomb_idx: usize = 0;
        #[cfg(verus_keep_ghost)]
        let mut tomb_steps: usize = 0;

        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ptr_map_wf(self),
                    self.keys@ == old(self).keys@,
                    self.vals@ == old(self).vals@,
                    self.len == old(self).len,
                    self.used == old(self).used,
                    spec_ptr_key_valid(key),
                    cap == self.keys@.len(),
                    16 <= cap <= MAX_HASH_CAP,
                    mask == cap - 1,
                    self.used + 1 < cap,
                    steps <= cap,
                    start < cap,
                    start as int == spec_ptr_home(key, mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != PTR_EMPTY_KEY,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != key,
                    has_tomb ==> (
                        tomb_steps < steps
                        && tomb_idx < cap
                        && tomb_idx as int == spec_cyc_idx(start as int, tomb_steps as int, cap as int)
                        && self.keys@[tomb_idx as int] == PTR_TOMB_KEY
                    ),
                ]);
                verus_builtin::decreases(cap - steps);
            });
            let k = self.keys[idx];
            if k == key {
                let prev = self.vals[idx];
                self.vals[idx] = val;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_ptr_model_at(old(self).keys@, old(self).vals@, idx as int);
                    assert(0 <= idx as int && (idx as int) < self.keys@.len()
                        && spec_ptr_key_valid(self.keys@[idx as int])
                        && self.keys@[idx as int] == key
                        && self.vals@[idx as int] == val);
                    assert forall|k2: usize, v2: u32| k2 != key
                        implies (spec_ptr_has_kv(self.keys@, self.vals@, k2, v2)
                            <==> spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2)) by
                    {
                        if spec_ptr_has_kv(self.keys@, self.vals@, k2, v2) {
                            let p = choose|p: int| 0 <= p < cap as int && spec_ptr_key_valid(self.keys@[p])
                                && self.keys@[p] == k2 && self.vals@[p] == v2;
                            assert(p != idx as int);
                            assert(old(self).keys@[p] == self.keys@[p] && old(self).vals@[p] == self.vals@[p]);
                        }
                        if spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2) {
                            let p = choose|p: int| 0 <= p < cap as int && spec_ptr_key_valid(old(self).keys@[p])
                                && old(self).keys@[p] == k2 && old(self).vals@[p] == v2;
                            assert(p != idx as int);
                            assert(self.keys@[p] == old(self).keys@[p] && self.vals@[p] == old(self).vals@[p]);
                        }
                    }
                    lemma_ptr_model_insert(old(self).keys@, old(self).vals@, self.keys@, self.vals@, key, val);
                    lemma_ptr_model_prefix_dom(old(self).keys@, old(self).vals@, old(self).keys@.len() as int, key);
                    if forall|p: int| 0 <= p < old(self).keys@.len() ==> old(self).keys@[p] != PTR_TOMB_KEY {
                        lemma_no_tombs_used_eq_live(self.keys@, cap as int);
                    }
                }
                return Some(prev);
            }
            if k == PTR_TOMB_KEY {
                if !has_tomb {
                    has_tomb = true;
                    tomb_idx = idx;
                    #[cfg(verus_keep_ghost)]
                    {
                        tomb_steps = steps;
                    }
                }
            } else if k == PTR_EMPTY_KEY {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_ptr_empty_not_contains(old(self).keys@, mask, start, steps, idx, key);
                }
                let dst = if has_tomb { tomb_idx } else { idx };
                #[cfg(verus_keep_ghost)]
                let dst_steps = if has_tomb { tomb_steps } else { steps };
                if !has_tomb {
                    self.used += 1;
                }
                self.keys[dst] = key;
                self.vals[dst] = val;
                self.len += 1;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_count_update(old(self).keys@, cap as int, dst as int, key);
                    lemma_count_bounds(self.keys@, cap as int);
                    lemma_ptr_insert_slot_ok(
                        old(self).keys@,
                        old(self).vals@,
                        self.keys@,
                        self.vals@,
                        mask,
                        start,
                        steps,
                        dst_steps,
                        dst,
                        key,
                        val,
                    );
                    lemma_ptr_model_insert(old(self).keys@, old(self).vals@, self.keys@, self.vals@, key, val);
                    lemma_ptr_model_prefix_dom(old(self).keys@, old(self).vals@, old(self).keys@.len() as int, key);
                    if forall|p: int| 0 <= p < old(self).keys@.len() ==> old(self).keys@[p] != PTR_TOMB_KEY {
                        assert(!has_tomb);
                        lemma_no_tombs_used_eq_live(self.keys@, cap as int);
                    }
                }
                return None;
            }
            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps += 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_used_lt_implies_empty(self.keys@, cap as int);
            let e = choose|e: int| 0 <= e < cap as int && self.keys@[e] == PTR_EMPTY_KEY;
            lemma_cyc_surjective(start as int, cap as int, e);
            let d = spec_probe_dist(start as int, e, cap as int);
            assert(spec_probe_key(self.keys@, start as int, d) != PTR_EMPTY_KEY);
            assert(self.keys@[e] != PTR_EMPTY_KEY);
            assert(false);
        }
        None
    }

    /// Rehash all live entries into a clean power-of-two table of size `new_cap`, discarding tombstones.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            ptr_map_wf(old(self)),
            spec_is_pow2(new_cap),
            old(self).len < new_cap,
        ensures
            ptr_map_wf(final(self)),
            ptr_map_model(final(self)) == ptr_map_model(old(self)),
            final(self).len == old(self).len,
            final(self).used == old(self).len,
            final(self).keys@.len() == new_cap,
    ))]
    pub fn rehash(&mut self, new_cap: usize) {
        let mut next = ptr_map_with_exact_cap(new_cap);
        let old_cap = self.keys.len();
        let mut i: usize = 0;
        while i < old_cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ptr_map_wf(self),
                    ptr_map_wf(&next),
                    old_cap == self.keys@.len(),
                    new_cap == next.keys@.len(),
                    16 <= new_cap <= MAX_HASH_CAP,
                    self.len < new_cap,
                    i <= old_cap,
                    next.len == next.used,
                    next.len as int == spec_count_live(self.keys@, i as int),
                    forall|p: int| 0 <= p < next.keys@.len() ==> next.keys@[p] != PTR_TOMB_KEY,
                    forall|k: usize, v: u32|
                        #![trigger spec_ptr_has_kv(next.keys@, next.vals@, k, v)]
                        spec_ptr_has_kv(next.keys@, next.vals@, k, v) <==> (
                            exists|j: int| #![trigger self.keys@[j]]
                                0 <= j < i as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k
                                && self.vals@[j] == v
                        ),
                ]);
                verus_builtin::decreases(old_cap - i);
            });
            let k = self.keys[i];
            let v = self.vals[i];
            if k != PTR_EMPTY_KEY && k != PTR_TOMB_KEY {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_count_live_mono(self.keys@, (i + 1) as int, old_cap as int);
                    assert(spec_count_live(self.keys@, (i + 1) as int) == spec_count_live(self.keys@, i as int) + 1);
                    assert((next.used as int) + 1 <= self.len as int);
                    assert((next.used as int) + 1 < new_cap as int);
                    assert(!spec_ptr_contains(next.keys@, k)) by {
                        if spec_ptr_contains(next.keys@, k) {
                            let p = choose|p: int| 0 <= p < next.keys@.len()
                                && spec_ptr_key_valid(next.keys@[p]) && next.keys@[p] == k;
                            let pv = next.vals@[p];
                            assert(spec_ptr_has_kv(next.keys@, next.vals@, k, pv));
                            let j = choose|j: int| 0 <= j < i as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k && self.vals@[j] == pv;
                            assert(j != i as int);
                            assert(self.keys@[j] != self.keys@[i as int]);
                            assert(false);
                        }
                    }
                    lemma_ptr_model_prefix_dom(next.keys@, next.vals@, next.keys@.len() as int, k);
                    assert(!ptr_map_model(&next).dom().contains(k));
                }
                let _ = next.insert_no_grow(k, v);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k2: usize, v2: u32|
                        spec_ptr_has_kv(next.keys@, next.vals@, k2, v2) <==> (
                            exists|j: int| #![trigger self.keys@[j]]
                                0 <= j < (i + 1) as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k2
                                && self.vals@[j] == v2
                        ) by
                    {
                        if k2 == k {
                            if spec_ptr_has_kv(next.keys@, next.vals@, k2, v2) {
                                let p = choose|p: int| 0 <= p < next.keys@.len()
                                    && spec_ptr_key_valid(next.keys@[p])
                                    && next.keys@[p] == k2 && next.vals@[p] == v2;
                                let p2 = choose|p2: int| 0 <= p2 < next.keys@.len()
                                    && spec_ptr_key_valid(next.keys@[p2])
                                    && next.keys@[p2] == k && next.vals@[p2] == v;
                                assert(p == p2);
                                assert(v2 == v);
                                assert(0 <= i as int && (i as int) < (i + 1) as int
                                    && spec_ptr_key_valid(self.keys@[i as int])
                                    && self.keys@[i as int] == k2 && self.vals@[i as int] == v2);
                            }
                            if exists|j: int| 0 <= j < (i + 1) as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k2 && self.vals@[j] == v2
                            {
                                let j = choose|j: int| 0 <= j < (i + 1) as int
                                    && spec_ptr_key_valid(self.keys@[j])
                                    && self.keys@[j] == k2 && self.vals@[j] == v2;
                                assert(j == i as int);
                                assert(v2 == v);
                                assert(spec_ptr_has_kv(next.keys@, next.vals@, k2, v2));
                            }
                        } else {
                            if exists|j: int| 0 <= j < (i + 1) as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k2 && self.vals@[j] == v2
                            {
                                let j = choose|j: int| 0 <= j < (i + 1) as int
                                    && spec_ptr_key_valid(self.keys@[j])
                                    && self.keys@[j] == k2 && self.vals@[j] == v2;
                                assert(j < i as int);
                            }
                        }
                    }
                }
            } else {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k2: usize, v2: u32|
                        spec_ptr_has_kv(next.keys@, next.vals@, k2, v2) <==> (
                            exists|j: int| #![trigger self.keys@[j]]
                                0 <= j < (i + 1) as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k2
                                && self.vals@[j] == v2
                        ) by
                    {
                        if exists|j: int| 0 <= j < (i + 1) as int
                            && spec_ptr_key_valid(self.keys@[j])
                            && self.keys@[j] == k2 && self.vals@[j] == v2
                        {
                            let j = choose|j: int| 0 <= j < (i + 1) as int
                                && spec_ptr_key_valid(self.keys@[j])
                                && self.keys@[j] == k2 && self.vals@[j] == v2;
                            assert(j < i as int);
                        }
                    }
                }
            }
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if old_cap == 0 {
                assert(next.len == 0 && self.len == 0);
                assert forall|p: int| 0 <= p < next.keys@.len() implies !spec_ptr_key_valid(next.keys@[p]) by {
                    if spec_ptr_key_valid(next.keys@[p]) {
                        let pk = next.keys@[p];
                        let pv = next.vals@[p];
                        assert(spec_ptr_has_kv(next.keys@, next.vals@, pk, pv));
                    }
                }
                lemma_ptr_model_empty(self.keys@, self.vals@);
                lemma_ptr_model_empty(next.keys@, next.vals@);
            } else {
                assert(next.len == self.len);
                assert forall|k: usize, v: u32|
                    spec_ptr_has_kv(next.keys@, next.vals@, k, v)
                    <==> spec_ptr_has_kv(self.keys@, self.vals@, k, v) by {}
                lemma_ptr_model_eq(next.keys@, next.vals@, self.keys@, self.vals@);
            }
        }
        *self = next;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            ptr_map_wf(old(self)),
            old(self).len + 1 < MAX_HASH_CAP,
        ensures
            ptr_map_wf(final(self)),
            ptr_map_model(final(self)) == ptr_map_model(old(self)),
            final(self).len == old(self).len,
            final(self).keys@.len() >= 16,
            final(self).used + 1 < final(self).keys@.len(),
    ))]
    fn reserve_one(&mut self) {
        let cap = self.keys.len();
        if cap == 0 || (self.used + 1) * 10 >= cap * 6 || self.used + 1 >= cap {
            let target = if cap == 0 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_pow2_32();
                }
                32
            } else if self.len * 4 < cap {
                cap
            } else if cap < MAX_HASH_CAP {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_pow2_lt_max_double(cap);
                }
                next_pow2_cap(cap * 2)
            } else {
                cap
            };
            self.rehash(target);
        }
    }

    /// Insert or update `(key, val)`, returning the previous value if `key` was present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(old(self)),
            spec_ptr_key_valid(key),
            old(self).len + 1 < MAX_HASH_CAP,
        ensures
            ptr_map_wf(final(self)),
            ptr_map_model(final(self)) == ptr_map_model(old(self)).insert(key, val),
            match r {
                Some(prev) => ptr_map_model(old(self)).dom().contains(key)
                    && ptr_map_model(old(self))[key] == prev
                    && final(self).len == old(self).len,
                None => !ptr_map_model(old(self)).dom().contains(key)
                    && final(self).len == old(self).len + 1,
            },
    ))]
    pub fn insert(&mut self, key: usize, val: u32) -> Option<u32> {
        self.reserve_one();
        self.insert_no_grow(key, val)
    }

    /// Remove `key` (writing a tombstone to preserve probe chains), returning its previous value if present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ptr_map_wf(old(self)),
        ensures
            ptr_map_wf(final(self)),
            ptr_map_model(final(self)) == ptr_map_model(old(self)).remove(key),
            match r {
                Some(prev) => ptr_map_model(old(self)).dom().contains(key)
                    && ptr_map_model(old(self))[key] == prev
                    && final(self).len == old(self).len - 1,
                None => !ptr_map_model(old(self)).dom().contains(key)
                    && final(self).len == old(self).len,
            },
    ))]
    pub fn remove(&mut self, key: usize) -> Option<u32> {
        let cap = self.keys.len();
        if cap == 0 || key == PTR_EMPTY_KEY || key == PTR_TOMB_KEY {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!spec_ptr_contains(self.keys@, key));
                lemma_ptr_model_prefix_dom(self.keys@, self.vals@, self.keys@.len() as int, key);
                assert(!ptr_map_model(self).dom().contains(key));
                assert(ptr_map_model(self).remove(key) =~= ptr_map_model(self));
            }
            return None;
        }
        let mask = cap - 1;
        let start = ptr_hash_idx(key, mask);
        let mut idx = start;
        let mut steps: usize = 0;
        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ptr_map_wf(self),
                    self.keys@ == old(self).keys@,
                    self.vals@ == old(self).vals@,
                    self.len == old(self).len,
                    self.used == old(self).used,
                    spec_ptr_key_valid(key),
                    cap == self.keys@.len(),
                    16 <= cap <= MAX_HASH_CAP,
                    mask == cap - 1,
                    steps <= cap,
                    start < cap,
                    start as int == spec_ptr_home(key, mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != PTR_EMPTY_KEY,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_key(self.keys@, start as int, d)) != key,
                ]);
                verus_builtin::decreases(cap - steps);
            });
            let k = self.keys[idx];
            if k == key {
                let prev = self.vals[idx];
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_valid_key_implies_count_live_pos(old(self).keys@, cap as int, idx as int);
                    lemma_ptr_model_at(old(self).keys@, old(self).vals@, idx as int);
                }
                self.keys[idx] = PTR_TOMB_KEY;
                self.len = self.len - 1;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_count_update(old(self).keys@, cap as int, idx as int, PTR_TOMB_KEY);
                    assert(spec_ptr_unique(self.keys@)) by {
                        assert forall|a: int, b: int| #![trigger self.keys@[a], self.keys@[b]]
                            0 <= a < cap as int && 0 <= b < cap as int && a != b
                                && spec_ptr_key_valid(self.keys@[a]) && spec_ptr_key_valid(self.keys@[b])
                            implies self.keys@[a] != self.keys@[b] by
                        {
                            assert(a != idx as int && b != idx as int);
                            assert(self.keys@[a] == old(self).keys@[a] && self.keys@[b] == old(self).keys@[b]);
                        }
                    }
                    assert(!spec_ptr_contains(self.keys@, key)) by {
                        if spec_ptr_contains(self.keys@, key) {
                            let p = choose|p: int| 0 <= p < cap as int
                                && spec_ptr_key_valid(self.keys@[p]) && self.keys@[p] == key;
                            assert(p != idx as int);
                            assert(old(self).keys@[p] == key && old(self).keys@[idx as int] == key);
                            assert(false);
                        }
                    }
                    assert forall|p: int| #![trigger self.keys@[p]]
                        0 <= p < cap as int && spec_ptr_key_valid(self.keys@[p])
                        implies spec_ptr_reachable(self.keys@, mask, p) by
                    {
                        assert(p != idx as int);
                        assert(spec_ptr_key_valid(old(self).keys@[p]));
                        assert(spec_ptr_reachable(old(self).keys@, mask, p));
                        let home = spec_ptr_home(self.keys@[p], mask);
                        let dist = spec_probe_dist(home, p, cap as int);
                        assert forall|d: int| 0 <= d < dist
                            implies (#[trigger] spec_probe_key(self.keys@, home, d)) != PTR_EMPTY_KEY by
                        {
                            let q = spec_cyc_idx(home, d, cap as int);
                            if q == idx as int {
                                assert(self.keys@[q] == PTR_TOMB_KEY);
                            } else {
                                assert(spec_probe_key(old(self).keys@, home, d) != PTR_EMPTY_KEY);
                                assert(self.keys@[q] == old(self).keys@[q]);
                            }
                        }
                    }
                    assert forall|k2: usize, v2: u32| k2 != key
                        implies (spec_ptr_has_kv(self.keys@, self.vals@, k2, v2)
                            <==> spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2)) by
                    {
                        if spec_ptr_has_kv(self.keys@, self.vals@, k2, v2) {
                            let p = choose|p: int| 0 <= p < cap as int && spec_ptr_key_valid(self.keys@[p])
                                && self.keys@[p] == k2 && self.vals@[p] == v2;
                            assert(p != idx as int);
                            assert(old(self).keys@[p] == self.keys@[p] && old(self).vals@[p] == self.vals@[p]);
                        }
                        if spec_ptr_has_kv(old(self).keys@, old(self).vals@, k2, v2) {
                            let p = choose|p: int| 0 <= p < cap as int && spec_ptr_key_valid(old(self).keys@[p])
                                && old(self).keys@[p] == k2 && old(self).vals@[p] == v2;
                            assert(p != idx as int);
                            assert(self.keys@[p] == old(self).keys@[p] && self.vals@[p] == old(self).vals@[p]);
                        }
                    }
                    lemma_ptr_model_remove(old(self).keys@, old(self).vals@, self.keys@, self.vals@, key);
                }
                return Some(prev);
            }
            if k == PTR_EMPTY_KEY {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_ptr_empty_not_contains(self.keys@, mask, start, steps, idx, key);
                    lemma_ptr_model_prefix_dom(self.keys@, self.vals@, self.keys@.len() as int, key);
                    assert(!ptr_map_model(self).dom().contains(key));
                    assert(ptr_map_model(self).remove(key) =~= ptr_map_model(self));
                }
                return None;
            }
            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_used_lt_implies_empty(self.keys@, cap as int);
            let e = choose|e: int| 0 <= e < cap as int && self.keys@[e] == PTR_EMPTY_KEY;
            lemma_cyc_surjective(start as int, cap as int, e);
            let d = spec_probe_dist(start as int, e, cap as int);
            assert(spec_probe_key(self.keys@, start as int, d) != PTR_EMPTY_KEY);
            assert(self.keys@[e] != PTR_EMPTY_KEY);
            assert(false);
        }
        None
    }
}

// ============================================================================
// Pure-Rust Cassowary/Kiwi Solver Engine (compiled outside Verus ghost mode)
// ============================================================================

#[cfg(not(verus_keep_ghost))]
mod engine {
    use super::*;
    use alloc::vec;

    #[inline]
    fn abs_f64(x: f64) -> f64 {
        if x < 0.0 { -x } else { x }
    }

    #[inline]
    pub fn near_zero(x: f64) -> bool {
        abs_f64(x) < NEAR_ZERO_EPS
    }

    #[inline]
    pub fn clip_strength(s: f64) -> f64 {
        if s <= 0.0 {
            0.0
        } else if s >= STRENGTH_REQUIRED {
            STRENGTH_REQUIRED
        } else {
            s
        }
    }

    /// Errors returned by `KiwiSolver`; every error triggers a safe fallback or rebuild.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum SolveError {
        DuplicateConstraint,
        UnsatisfiableConstraint,
        UnknownConstraint,
        DuplicateEditVariable,
        BadRequiredStrength,
        UnknownEditVariable,
        UnboundedObjective,
        DualOptimizeFailed,
        PivotLimitExceeded,
        InvalidInput,
        CapacityExceeded,
        /// Removing a folded/deduped constraint or editing an already-pinned variable:
        /// host should rebuild a clean `KiwiSolver` from its active edits + constraints.
        NeedsRebuild,
    }

    /// Per-solver diagnostic counters.
    #[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
    pub struct SolverStats {
        pub constraints_added: u64,
        pub folded_pins: u64,
        pub folded_consts: u64,
        pub deduped_eqs: u64,
        pub pivots: u64,
        pub dual_pivots: u64,
        pub suggest_calls: u64,
    }

    // ------------------------------------------------------------------------
    // Sorted sparse row (`syms` strictly ascending `u32`, parallel `vals: f64`)
    // ------------------------------------------------------------------------
    #[derive(Clone, Default)]
    struct RowBuf {
        constant: f64,
        syms: Vec<u32>,
        vals: Vec<f64>,
    }

    impl RowBuf {
        fn with_constant(constant: f64) -> Self {
            Self {
                constant,
                syms: Vec::new(),
                vals: Vec::new(),
            }
        }

        #[inline]
        fn clear_with_constant(&mut self, constant: f64) {
            self.constant = constant;
            self.syms.clear();
            self.vals.clear();
        }

        #[inline]
        fn coeff(&self, sym: u32) -> f64 {
            match binary_search_sym(&self.syms, sym) {
                Ok(i) => self.vals[i],
                Err(_) => 0.0,
            }
        }

        fn reverse_sign(&mut self) {
            self.constant = -self.constant;
            for v in &mut self.vals {
                *v = -*v;
            }
        }

        fn add_sym(&mut self, sym: u32, delta: f64) {
            match binary_search_sym(&self.syms, sym) {
                Ok(i) => {
                    let nv = self.vals[i] + delta;
                    if near_zero(nv) {
                        self.syms.remove(i);
                        self.vals.remove(i);
                    } else {
                        self.vals[i] = nv;
                    }
                }
                Err(pos) => {
                    if !near_zero(delta) {
                        self.syms.insert(pos, sym);
                        self.vals.insert(pos, delta);
                    }
                }
            }
        }

        fn remove_sym(&mut self, sym: u32) -> Option<f64> {
            match binary_search_sym(&self.syms, sym) {
                Ok(i) => {
                    self.syms.remove(i);
                    Some(self.vals.remove(i))
                }
                Err(_) => None,
            }
        }

        fn solve_for(&mut self, sym: u32) -> Result<(), SolveError> {
            let Some(coeff) = self.remove_sym(sym) else {
                return Err(SolveError::UnboundedObjective);
            };
            if near_zero(coeff) {
                return Err(SolveError::UnboundedObjective);
            }
            let recip = -1.0 / coeff;
            let nc = self.constant * recip;
            if !recip.is_finite() || !nc.is_finite() {
                return Err(SolveError::InvalidInput);
            }
            for &v in &self.vals {
                if !(v * recip).is_finite() {
                    return Err(SolveError::InvalidInput);
                }
            }
            self.constant = nc;
            for v in &mut self.vals {
                *v *= recip;
            }
            Ok(())
        }

        fn solve_for_symbols(&mut self, lhs: u32, rhs: u32) -> Result<(), SolveError> {
            self.add_sym(lhs, -1.0);
            self.solve_for(rhs)
        }

        /// Linear $O(m + n)$ two-pointer merge: `self += factor * other` into `scratch`.
        fn add_row_scaled(
            &mut self,
            other_const: f64,
            other_syms: &[u32],
            other_vals: &[f64],
            factor: f64,
            m_syms: &mut Vec<u32>,
            m_vals: &mut Vec<f64>,
        ) {
            self.constant += other_const * factor;
            m_syms.clear();
            m_vals.clear();
            let na = self.syms.len();
            let nb = other_syms.len();
            let mut ia = 0usize;
            let mut ib = 0usize;
            while ia < na || ib < nb {
                if ia < na && (ib >= nb || self.syms[ia] < other_syms[ib]) {
                    m_syms.push(self.syms[ia]);
                    m_vals.push(self.vals[ia]);
                    ia += 1;
                } else if ib < nb && (ia >= na || other_syms[ib] < self.syms[ia]) {
                    let nv = other_vals[ib] * factor;
                    if !near_zero(nv) {
                        m_syms.push(other_syms[ib]);
                        m_vals.push(nv);
                    }
                    ib += 1;
                } else {
                    let nv = self.vals[ia] + other_vals[ib] * factor;
                    if !near_zero(nv) {
                        m_syms.push(self.syms[ia]);
                        m_vals.push(nv);
                    }
                    ia += 1;
                    ib += 1;
                }
            }
            core::mem::swap(&mut self.syms, m_syms);
            core::mem::swap(&mut self.vals, m_vals);
        }

        /// Linear $O(m + n)$ substitute: remove `sym` (at `sym_pos` with `coeff`) and add
        /// `coeff * other`, pushing `row_idx` to `col_rows[s]` for each newly introduced symbol `s`.
        fn substitute_into(
            &mut self,
            sym_pos: usize,
            coeff: f64,
            other_const: f64,
            other_syms: &[u32],
            other_vals: &[f64],
            row_idx: u32,
            col_rows: &mut [Vec<u32>],
            m_syms: &mut Vec<u32>,
            m_vals: &mut Vec<f64>,
        ) {
            self.constant += other_const * coeff;
            m_syms.clear();
            m_vals.clear();
            let na = self.syms.len();
            let nb = other_syms.len();
            let mut ia = 0usize;
            let mut ib = 0usize;
            while ia < na || ib < nb {
                if ia == sym_pos {
                    ia += 1;
                    continue;
                }
                if ia < na && (ib >= nb || self.syms[ia] < other_syms[ib]) {
                    m_syms.push(self.syms[ia]);
                    m_vals.push(self.vals[ia]);
                    ia += 1;
                } else if ib < nb && (ia >= na || other_syms[ib] < self.syms[ia]) {
                    let s = other_syms[ib];
                    let nv = other_vals[ib] * coeff;
                    if !near_zero(nv) {
                        m_syms.push(s);
                        m_vals.push(nv);
                        let col = &mut col_rows[s as usize];
                        if col.last() != Some(&row_idx) {
                            col.push(row_idx);
                        }
                    }
                    ib += 1;
                } else {
                    let s = self.syms[ia];
                    let nv = self.vals[ia] + other_vals[ib] * coeff;
                    if !near_zero(nv) {
                        m_syms.push(s);
                        m_vals.push(nv);
                    }
                    ia += 1;
                    ib += 1;
                }
            }
            core::mem::swap(&mut self.syms, m_syms);
            core::mem::swap(&mut self.vals, m_vals);
        }

        /// Linear $O(m + n)$ substitute into objective/artificial row (no `col_rows` tracking).
        fn substitute_no_index(
            &mut self,
            sym: u32,
            other_const: f64,
            other_syms: &[u32],
            other_vals: &[f64],
            m_syms: &mut Vec<u32>,
            m_vals: &mut Vec<f64>,
        ) {
            let Ok(pos) = binary_search_sym(&self.syms, sym) else {
                return;
            };
            let coeff = self.vals[pos];
            self.constant += other_const * coeff;
            m_syms.clear();
            m_vals.clear();
            let na = self.syms.len();
            let nb = other_syms.len();
            let mut ia = 0usize;
            let mut ib = 0usize;
            while ia < na || ib < nb {
                if ia == pos {
                    ia += 1;
                    continue;
                }
                if ia < na && (ib >= nb || self.syms[ia] < other_syms[ib]) {
                    m_syms.push(self.syms[ia]);
                    m_vals.push(self.vals[ia]);
                    ia += 1;
                } else if ib < nb && (ia >= na || other_syms[ib] < self.syms[ia]) {
                    let nv = other_vals[ib] * coeff;
                    if !near_zero(nv) {
                        m_syms.push(other_syms[ib]);
                        m_vals.push(nv);
                    }
                    ib += 1;
                } else {
                    let nv = self.vals[ia] + other_vals[ib] * coeff;
                    if !near_zero(nv) {
                        m_syms.push(self.syms[ia]);
                        m_vals.push(nv);
                    }
                    ia += 1;
                    ib += 1;
                }
            }
            core::mem::swap(&mut self.syms, m_syms);
            core::mem::swap(&mut self.vals, m_vals);
        }
    }

    #[derive(Clone, Default)]
    struct RowSlot {
        alive: bool,
        basic: u32,
        buf: RowBuf,
    }

    #[derive(Copy, Clone)]
    struct PinInfo {
        val: f64,
        referenced: bool,
    }

    #[derive(Copy, Clone)]
    struct VarEntry {
        var_ptr: usize,
        sym: u32,
        pinned: Option<PinInfo>,
        unpinnable: bool,
    }

    #[derive(Copy, Clone)]
    enum CnKind {
        Tableau {
            marker: u32,
            other: u32,
            strength: f64,
        },
        Pinned {
            var_idx: u32,
        },
        ConstOnly,
        Deduped,
    }

    #[derive(Copy, Clone)]
    struct CnEntry {
        alive: bool,
        kind: CnKind,
        /// Whether this constraint is referenced in `dedup_eq` (so removing it needs rebuild).
        in_dedup: bool,
    }

    #[derive(Copy, Clone)]
    struct EditEntry {
        var_ptr: usize,
        alive: bool,
        marker: u32,
        other: u32,
        strength: f64,
        constant: f64,
    }

    /// Canonicalized `REQUIRED OP_EQ` entry for exact algebraic duplicate detection.
    #[derive(Clone)]
    struct CanonEq {
        hash: u64,
        constant: f64,
        terms: Vec<(usize, f64)>,
    }

    #[derive(Clone)]
    struct DedupTable {
        buckets: Vec<Vec<u32>>,
        entries: Vec<CanonEq>,
    }

    impl DedupTable {
        fn new() -> Self {
            Self {
                buckets: Vec::new(),
                entries: Vec::new(),
            }
        }

        fn clear(&mut self) {
            for b in &mut self.buckets {
                b.clear();
            }
            self.entries.clear();
        }

        fn hash_shape(terms: &[(usize, f64)]) -> u64 {
            let mut h: u64 = (terms.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            for &(vp, _) in terms {
                h ^= (vp as u64).wrapping_shr(3).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                h = h.rotate_left(17).wrapping_mul(0x94d0_49bb_1331_11eb);
            }
            h
        }

        fn contains(&self, terms: &[(usize, f64)], norm_const: f64) -> bool {
            if self.buckets.is_empty() {
                return false;
            }
            let h = Self::hash_shape(terms);
            let b = &self.buckets[(h as usize) & (self.buckets.len() - 1)];
            for &idx in b {
                let e = &self.entries[idx as usize];
                if e.hash == h
                    && e.terms.len() == terms.len()
                    && abs_f64(e.constant - norm_const) <= DEDUP_EPS
                {
                    let mut eq = true;
                    for i in 0..terms.len() {
                        if e.terms[i].0 != terms[i].0
                            || !(abs_f64(e.terms[i].1 - terms[i].1) <= DEDUP_EPS)
                        {
                            eq = false;
                            break;
                        }
                    }
                    if eq {
                        return true;
                    }
                }
            }
            false
        }

        fn insert(&mut self, terms: &[(usize, f64)], norm_const: f64) {
            if self.buckets.is_empty() || self.entries.len() * 2 >= self.buckets.len() {
                let ncap = if self.buckets.is_empty() {
                    64
                } else {
                    next_pow2_cap(self.buckets.len().saturating_mul(2))
                };
                let mut nb = vec![Vec::new(); ncap];
                let mask = ncap - 1;
                for (i, e) in self.entries.iter().enumerate() {
                    nb[(e.hash as usize) & mask].push(i as u32);
                }
                self.buckets = nb;
            }
            let h = Self::hash_shape(terms);
            let idx = self.entries.len() as u32;
            self.entries.push(CanonEq {
                hash: h,
                constant: norm_const,
                terms: terms.to_vec(),
            });
            let mask = self.buckets.len() - 1;
            self.buckets[(h as usize) & mask].push(idx);
        }
    }

    #[derive(Copy, Clone, PartialEq, Eq)]
    enum OptTarget {
        Objective,
        Artificial,
    }

    /// Complete pure-Rust Cassowary/Kiwi solver instance.
    #[derive(Clone)]
    pub struct KiwiSolver {
        // Variables & symbol tables
        vars: Vec<VarEntry>,
        var_map: PtrMap,
        sym_kind: Vec<u8>,
        sym_to_row: Vec<u32>,
        sym_to_var: Vec<u32>,

        // Tableau rows + inverted column index
        rows: Vec<RowSlot>,
        free_rows: Vec<u32>,
        col_rows: Vec<Vec<u32>>,

        // Simplex objectives & dual-simplex queue
        objective: RowBuf,
        artificial: Option<RowBuf>,
        infeasible: Vec<u32>,

        // Active constraints & edit variables
        cns: Vec<CnEntry>,
        cn_map: PtrMap,
        edits: Vec<EditEntry>,
        edit_map: PtrMap,

        // Replay log (exact active edits & constraints for fallback or rebuild)
        recorded_edits: Vec<(usize, f64)>,
        recorded_cns: Vec<usize>,

        // Deduplication table for REQUIRED OP_EQ
        dedup_eq: DedupTable,

        // Verified dirty-variable writeback tracker
        dirty: VerifiedDirtyTracker,

        // Reusable scratch buffers (zero steady-state allocs)
        visit_mark: Vec<u32>,
        visit_gen: u32,
        merge_syms: Vec<u32>,
        merge_vals: Vec<f64>,
        scratch_terms: Vec<(usize, f64)>,
        scratch_canon: Vec<(usize, f64)>,
        scratch_kinds: Vec<u8>,
        scratch_row_syms: Vec<u32>,
        scratch_row_vals: Vec<f64>,
        scratch_keep: Vec<bool>,
        scratch_folded_pins: Vec<u32>,

        // Counters
        stats: SolverStats,
    }

    impl Default for KiwiSolver {
        fn default() -> Self {
            Self::new()
        }
    }

    impl KiwiSolver {
        pub fn new() -> Self {
            Self {
                vars: Vec::new(),
                var_map: PtrMap::new(),
                sym_kind: Vec::new(),
                sym_to_row: Vec::new(),
                sym_to_var: Vec::new(),
                rows: Vec::new(),
                free_rows: Vec::new(),
                col_rows: Vec::new(),
                objective: RowBuf::default(),
                artificial: None,
                infeasible: Vec::new(),
                cns: Vec::new(),
                cn_map: PtrMap::new(),
                edits: Vec::new(),
                edit_map: PtrMap::new(),
                recorded_edits: Vec::new(),
                recorded_cns: Vec::new(),
                dedup_eq: DedupTable::new(),
                dirty: VerifiedDirtyTracker::new(),
                visit_mark: Vec::new(),
                visit_gen: 1,
                merge_syms: Vec::new(),
                merge_vals: Vec::new(),
                scratch_terms: Vec::new(),
                scratch_canon: Vec::new(),
                scratch_kinds: Vec::new(),
                scratch_row_syms: Vec::new(),
                scratch_row_vals: Vec::new(),
                scratch_keep: Vec::new(),
                scratch_folded_pins: Vec::new(),
                stats: SolverStats::default(),
            }
        }

        /// Reset solver state while keeping heap allocations for fast reuse.
        pub fn reset(&mut self) {
            self.vars.clear();
            self.var_map.clear();
            self.sym_kind.clear();
            self.sym_to_row.clear();
            self.sym_to_var.clear();
            self.rows.clear();
            self.free_rows.clear();
            self.col_rows.clear();
            self.objective.clear_with_constant(0.0);
            self.artificial = None;
            self.infeasible.clear();
            self.cns.clear();
            self.cn_map.clear();
            self.edits.clear();
            self.edit_map.clear();
            self.recorded_edits.clear();
            self.recorded_cns.clear();
            self.dedup_eq.clear();
            self.dirty.reset();
            self.visit_mark.clear();
            self.visit_gen = 1;
            self.scratch_keep.clear();
            self.scratch_folded_pins.clear();
            self.stats = SolverStats::default();
        }

        #[cfg(test)]
        pub fn set_gens_for_test(&mut self, dirty_gen: u32, visit_gen: u32) {
            let dg = if dirty_gen == 0 { 1 } else { dirty_gen };
            self.dirty.dirty_vars.clear();
            self.dirty.dirty_mark.fill(0);
            self.dirty.dirty_gen = dg;
            self.visit_mark.fill(0);
            self.visit_gen = if visit_gen == 0 { 1 } else { visit_gen };
        }

        /// Pre-mark a variable as unpinnable (used when rebuilding after an out-of-order edit var).
        pub fn mark_unpinnable(&mut self, var_ptr: usize) {
            if var_ptr == PTR_EMPTY_KEY || var_ptr == PTR_TOMB_KEY {
                return;
            }
            if let Some(vi) = self.var_map.get(var_ptr) {
                self.vars[vi as usize].unpinnable = true;
            } else if self.vars.len() < MAX_VARS {
                let vi = self.vars.len() as u32;
                self.vars.push(VarEntry {
                    var_ptr,
                    sym: INVALID_SYM,
                    pinned: None,
                    unpinnable: true,
                });
                self.dirty.push_slot();
                self.var_map.insert(var_ptr, vi);
            }
        }

        #[inline]
        pub fn stats(&self) -> SolverStats {
            self.stats
        }

        #[inline]
        pub fn recorded_edits(&self) -> &[(usize, f64)] {
            &self.recorded_edits
        }

        #[inline]
        pub fn recorded_cns(&self) -> &[usize] {
            &self.recorded_cns
        }

        /// Populate `out` with `(var_ptr, suggested_val)` for active edit variables whose
        /// current suggestion is non-zero (for exact replay into stock or fresh Rust solver).
        pub fn collect_active_suggestions(&self, out: &mut Vec<(usize, f64)>) {
            out.clear();
            for e in &self.edits {
                if e.alive && e.constant != 0.0 {
                    out.push((e.var_ptr, e.constant));
                }
            }
        }

        /// Current solved value of variable `var_ptr` (`0.0` if unknown or non-basic).
        pub fn value_of(&self, var_ptr: usize) -> f64 {
            let Some(vi) = self.var_map.get(var_ptr) else {
                return 0.0;
            };
            self.var_value(vi)
        }

        #[inline]
        fn var_value(&self, var_idx: u32) -> f64 {
            let v = &self.vars[var_idx as usize];
            if let Some(pin) = v.pinned {
                return pin.val;
            }
            if v.sym != INVALID_SYM {
                let r = self.sym_to_row[v.sym as usize];
                if r != NONE_ROW {
                    return self.rows[r as usize].buf.constant;
                }
            }
            0.0
        }

        /// Drain every `(var_ptr, solved_value)` modified since the previous drain.
        pub fn drain_dirty_values(&mut self, out: &mut Vec<(usize, f64)>) {
            out.clear();
            let n = self.dirty.dirty_vars.len();
            for i in 0..n {
                let vi = self.dirty.dirty_vars[i];
                let vp = self.vars[vi as usize].var_ptr;
                let val = self.var_value(vi);
                out.push((vp, val));
            }
            self.dirty.finish_drain();
        }

        /// Collect every known variable's `(var_ptr, solved_value)` (for `solvecheck` or rebuild flush).
        pub fn collect_all_values(&self, out: &mut Vec<(usize, f64)>) {
            out.clear();
            for i in 0..self.vars.len() {
                let vp = self.vars[i].var_ptr;
                out.push((vp, self.var_value(i as u32)));
            }
        }

        #[inline]
        fn mark_var_dirty(&mut self, var_idx: u32) {
            self.dirty.mark(var_idx);
        }

        #[inline]
        fn mark_sym_dirty(&mut self, sym: u32) {
            if sym != INVALID_SYM && self.sym_kind[sym as usize] == SYM_EXTERNAL {
                let vi = self.sym_to_var[sym as usize];
                if vi != NONE_VAR {
                    self.mark_var_dirty(vi);
                }
            }
        }

        #[inline]
        fn next_visit_gen(&mut self) -> u32 {
            self.visit_gen = self.visit_gen.wrapping_add(1);
            if self.visit_gen == 0 {
                self.visit_mark.fill(0);
                self.visit_gen = 1;
            }
            if self.visit_mark.len() < self.rows.len() {
                self.visit_mark.resize(self.rows.len(), 0);
            }
            self.visit_gen
        }

        fn alloc_sym(&mut self, kind: u8, var_idx: u32) -> Result<u32, SolveError> {
            let id = self.sym_kind.len();
            if id >= (u32::MAX as usize) - 1 {
                return Err(SolveError::CapacityExceeded);
            }
            self.sym_kind.push(kind);
            self.sym_to_row.push(NONE_ROW);
            self.sym_to_var.push(var_idx);
            self.col_rows.push(Vec::new());
            Ok(id as u32)
        }

        fn get_or_alloc_var_sym(&mut self, var_ptr: usize) -> Result<u32, SolveError> {
            if let Some(vi) = self.var_map.get(var_ptr) {
                let sym = self.vars[vi as usize].sym;
                if sym != INVALID_SYM {
                    return Ok(sym);
                }
                let ns = self.alloc_sym(SYM_EXTERNAL, vi)?;
                self.vars[vi as usize].sym = ns;
                self.mark_var_dirty(vi);
                return Ok(ns);
            }
            if self.vars.len() >= MAX_VARS {
                return Err(SolveError::CapacityExceeded);
            }
            let vi = self.vars.len() as u32;
            let ns = self.alloc_sym(SYM_EXTERNAL, vi)?;
            self.vars.push(VarEntry {
                var_ptr,
                sym: ns,
                pinned: None,
                unpinnable: false,
            });
            self.dirty.push_slot();
            self.var_map.insert(var_ptr, vi);
            self.mark_var_dirty(vi);
            Ok(ns)
        }

        /// Push `row_idx` into `col_rows[sym]` avoiding back-to-back duplicates.
        #[inline]
        fn push_col_row(&mut self, sym: u32, row_idx: u32) {
            let col = &mut self.col_rows[sym as usize];
            if col.last() != Some(&row_idx) {
                col.push(row_idx);
            }
        }

        fn insert_tableau_row(&mut self, basic: u32, buf: RowBuf) -> Result<u32, SolveError> {
            let r = if let Some(slot) = self.free_rows.pop() {
                self.rows[slot as usize] = RowSlot {
                    alive: true,
                    basic,
                    buf,
                };
                slot
            } else {
                if self.rows.len() >= MAX_ROWS {
                    return Err(SolveError::CapacityExceeded);
                }
                let slot = self.rows.len() as u32;
                self.rows.push(RowSlot {
                    alive: true,
                    basic,
                    buf,
                });
                self.visit_mark.push(0);
                slot
            };
            self.sym_to_row[basic as usize] = r;
            let n = self.rows[r as usize].buf.syms.len();
            for i in 0..n {
                let s = self.rows[r as usize].buf.syms[i];
                self.push_col_row(s, r);
            }
            self.mark_sym_dirty(basic);
            Ok(r)
        }

        fn remove_tableau_row(&mut self, basic: u32) -> Option<RowBuf> {
            let r = self.sym_to_row[basic as usize];
            if r == NONE_ROW {
                return None;
            }
            self.sym_to_row[basic as usize] = NONE_ROW;
            let slot = &mut self.rows[r as usize];
            slot.alive = false;
            slot.basic = INVALID_SYM;
            let buf = core::mem::take(&mut slot.buf);
            self.free_rows.push(r);
            self.mark_sym_dirty(basic);
            Some(buf)
        }

        /// Substitute `sym` with `sub_row` across every tableau row containing `sym`
        /// (using `col_rows[sym]`), plus `objective` and `artificial`.
        fn substitute_row(&mut self, sym: u32, sub_const: f64, sub_syms: &[u32], sub_vals: &[f64]) {
            let mut cand = core::mem::take(&mut self.col_rows[sym as usize]);
            let vgen = self.next_visit_gen();

            for &r in &cand {
                let ru = r as usize;
                if !self.rows[ru].alive || self.visit_mark[ru] == vgen {
                    continue;
                }
                self.visit_mark[ru] = vgen;
                let Ok(pos) = binary_search_sym(&self.rows[ru].buf.syms, sym) else {
                    continue;
                };
                let coeff = self.rows[ru].buf.vals[pos];
                let basic = self.rows[ru].basic;
                self.rows[ru].buf.substitute_into(
                    pos,
                    coeff,
                    sub_const,
                    sub_syms,
                    sub_vals,
                    r,
                    &mut self.col_rows,
                    &mut self.merge_syms,
                    &mut self.merge_vals,
                );
                let new_const = self.rows[ru].buf.constant;
                if sym_is_restricted(self.sym_kind[basic as usize]) {
                    if new_const < 0.0 {
                        self.infeasible.push(basic);
                    }
                } else {
                    self.mark_sym_dirty(basic);
                }
            }

            // Reclaim cand buffer if small enough; sym now appears in zero tableau rows.
            cand.clear();
            self.col_rows[sym as usize] = cand;

            self.objective.substitute_no_index(
                sym,
                sub_const,
                sub_syms,
                sub_vals,
                &mut self.merge_syms,
                &mut self.merge_vals,
            );
            if let Some(ref mut art) = self.artificial {
                art.substitute_no_index(
                    sym,
                    sub_const,
                    sub_syms,
                    sub_vals,
                    &mut self.merge_syms,
                    &mut self.merge_vals,
                );
            }
        }

        fn remove_column(&mut self, sym: u32) {
            let mut cand = core::mem::take(&mut self.col_rows[sym as usize]);
            let vgen = self.next_visit_gen();
            for &r in &cand {
                let ru = r as usize;
                if !self.rows[ru].alive || self.visit_mark[ru] == vgen {
                    continue;
                }
                self.visit_mark[ru] = vgen;
                self.rows[ru].buf.remove_sym(sym);
            }
            cand.clear();
            self.col_rows[sym as usize] = cand;
            self.objective.remove_sym(sym);
            if let Some(ref mut art) = self.artificial {
                art.remove_sym(sym);
            }
        }

        fn get_entering_symbol(&self, target: OptTarget) -> u32 {
            let row = match target {
                OptTarget::Objective => &self.objective,
                OptTarget::Artificial => self.artificial.as_ref().expect("artificial row active"),
            };
            // The engine's own choice (`SolverImpl::optimize`): the lowest id of the symbols that lower the objective, in
            // both phases. Layouts are full of ties, and which of the equal optima a widget lands on is decided by
            // the pivots alone, so a rule that gets there in fewer of them shows a different window. It is also
            // Bland's rule, which never cycles.
            for i in 0..row.syms.len() {
                let s = row.syms[i];
                if row.vals[i] < 0.0 && self.sym_kind[s as usize] != SYM_DUMMY {
                    return s;
                }
            }
            INVALID_SYM
        }

        /// Column-indexed leaving-row selection with verified in-place compaction and Bland tie-breaking.
        fn get_leaving_row(&mut self, entering: u32) -> u32 {
            let vgen = self.next_visit_gen();
            let mut min_ratio = f64::MAX;
            let mut best_basic = INVALID_SYM;

            let mut list = core::mem::take(&mut self.col_rows[entering as usize]);
            self.scratch_keep.clear();
            self.scratch_keep.resize(list.len(), false);
            for i in 0..list.len() {
                let r = list[i];
                let ru = r as usize;
                if !self.rows[ru].alive || self.visit_mark[ru] == vgen {
                    continue;
                }
                self.visit_mark[ru] = vgen;
                let Ok(pos) = binary_search_sym(&self.rows[ru].buf.syms, entering) else {
                    continue;
                };
                self.scratch_keep[i] = true;

                let basic = self.rows[ru].basic;
                if sym_is_restricted(self.sym_kind[basic as usize]) {
                    let c = self.rows[ru].buf.vals[pos];
                    if c < 0.0 {
                        let ratio = -self.rows[ru].buf.constant / c;
                        if is_better_leaving_candidate(
                            ratio < min_ratio,
                            ratio == min_ratio,
                            basic,
                            best_basic,
                        ) {
                            min_ratio = ratio;
                            best_basic = basic;
                        }
                    }
                }
            }
            let w = compact_live_col_rows(&mut list, &self.scratch_keep);
            list.truncate(w);
            self.col_rows[entering as usize] = list;
            best_basic
        }

        /// Substitute `sym` with `row` using reusable scratch buffers (zero heap allocations).
        fn substitute_with_row(&mut self, sym: u32, row: &RowBuf) {
            let sub_const = row.constant;
            let mut sub_syms = core::mem::take(&mut self.scratch_row_syms);
            let mut sub_vals = core::mem::take(&mut self.scratch_row_vals);
            sub_syms.clear();
            sub_syms.extend_from_slice(&row.syms);
            sub_vals.clear();
            sub_vals.extend_from_slice(&row.vals);
            self.substitute_row(sym, sub_const, &sub_syms, &sub_vals);
            self.scratch_row_syms = sub_syms;
            self.scratch_row_vals = sub_vals;
        }

        fn optimize(&mut self, target: OptTarget) -> Result<(), SolveError> {
            let mut pivots = 0usize;
            loop {
                let entering = self.get_entering_symbol(target);
                if entering == INVALID_SYM {
                    return Ok(());
                }
                if pivots >= MAX_PIVOTS {
                    return Err(SolveError::PivotLimitExceeded);
                }
                pivots += 1;
                self.stats.pivots += 1;

                let leaving = self.get_leaving_row(entering);
                if leaving == INVALID_SYM {
                    return Err(SolveError::UnboundedObjective);
                }
                let mut row = self
                    .remove_tableau_row(leaving)
                    .ok_or(SolveError::UnboundedObjective)?;
                row.solve_for_symbols(leaving, entering)?;
                self.substitute_with_row(entering, &row);
                self.insert_tableau_row(entering, row)?;
            }
        }

        fn get_dual_entering_symbol(&self, row: &RowBuf) -> u32 {
            let mut entering = INVALID_SYM;
            let mut min_ratio = f64::MAX;
            for i in 0..row.syms.len() {
                let s = row.syms[i];
                let c = row.vals[i];
                if c > 0.0 && self.sym_kind[s as usize] != SYM_DUMMY {
                    let obj_c = self.objective.coeff(s);
                    let ratio = obj_c / c;
                    if ratio < min_ratio {
                        min_ratio = ratio;
                        entering = s;
                    }
                }
            }
            entering
        }

        /// The infeasible row the engine would take next: it walks every row in id order after each pivot, pushes the
        /// negative ones and pops the last, so always the highest id. The list here holds them in column order.
        fn pop_infeasible(&mut self) -> Option<u32> {
            let at = (0..self.infeasible.len()).max_by_key(|&i| self.infeasible[i])?;
            Some(self.infeasible.swap_remove(at))
        }

        fn dual_optimize(&mut self) -> Result<(), SolveError> {
            let mut pivots = 0usize;
            while let Some(leaving) = self.pop_infeasible() {
                let r = self.sym_to_row[leaving as usize];
                if r == NONE_ROW {
                    continue;
                }
                let c = self.rows[r as usize].buf.constant;
                if !(c < 0.0 && !near_zero(c)) {
                    continue;
                }
                if pivots >= MAX_PIVOTS {
                    return Err(SolveError::PivotLimitExceeded);
                }
                pivots += 1;
                self.stats.dual_pivots += 1;

                let entering = self.get_dual_entering_symbol(&self.rows[r as usize].buf);
                if entering == INVALID_SYM {
                    return Err(SolveError::DualOptimizeFailed);
                }
                let mut row = self
                    .remove_tableau_row(leaving)
                    .ok_or(SolveError::DualOptimizeFailed)?;
                row.solve_for_symbols(leaving, entering)?;
                self.substitute_with_row(entering, &row);
                self.insert_tableau_row(entering, row)?;
            }
            Ok(())
        }

        fn add_with_artificial_variable(&mut self, row: RowBuf) -> Result<bool, SolveError> {
            let art = self.alloc_sym(SYM_SLACK, NONE_VAR)?;
            let art_obj = row.clone();
            self.insert_tableau_row(art, row)?;
            self.artificial = Some(art_obj);

            self.optimize(OptTarget::Artificial)?;
            let success = near_zero(self.artificial.as_ref().unwrap().constant);
            self.artificial = None;

            if let Some(mut art_row) = self.remove_tableau_row(art) {
                if art_row.syms.is_empty() {
                    return Ok(success);
                }
                self.scratch_kinds.clear();
                for &s in &art_row.syms {
                    self.scratch_kinds.push(self.sym_kind[s as usize]);
                }
                let entering = first_pivotable_sym(&art_row.syms, &self.scratch_kinds);
                if entering == INVALID_SYM {
                    return Ok(false);
                }
                art_row.solve_for_symbols(art, entering)?;
                self.substitute_with_row(entering, &art_row);
                self.insert_tableau_row(entering, art_row)?;
            }
            self.remove_column(art);
            Ok(success)
        }

        fn get_marker_leaving_row(&mut self, marker: u32) -> u32 {
            let vgen = self.next_visit_gen();
            let mut r1 = f64::MAX;
            let mut r2 = f64::MAX;
            let mut dummy = INVALID_SYM;
            let mut first = INVALID_SYM;
            let mut second = INVALID_SYM;
            let mut third = INVALID_SYM;

            let mut list = core::mem::take(&mut self.col_rows[marker as usize]);
            self.scratch_keep.clear();
            self.scratch_keep.resize(list.len(), false);
            for i in 0..list.len() {
                let r = list[i];
                let ru = r as usize;
                if !self.rows[ru].alive || self.visit_mark[ru] == vgen {
                    continue;
                }
                self.visit_mark[ru] = vgen;
                let Ok(pos) = binary_search_sym(&self.rows[ru].buf.syms, marker) else {
                    continue;
                };
                self.scratch_keep[i] = true;

                let basic = self.rows[ru].basic;
                let c = self.rows[ru].buf.vals[pos];
                if c == 0.0 {
                    continue;
                }
                let kind = self.sym_kind[basic as usize];
                if kind == SYM_DUMMY {
                    // A basic dummy row represents an active required equality (`== 0`, constant 0).
                    // Pivoting out a non-zero-ratio slack/error would shift this dummy's constant
                    // away from 0 and violate that required equality; pivoting out the dummy itself
                    // has ratio 0 and preserves all other rows' constants and all required equalities.
                    if dummy == INVALID_SYM || basic < dummy {
                        dummy = basic;
                    }
                } else if !sym_is_restricted(kind) {
                    // Stock Kiwi overwrites `third` on each external row in ascending basic order,
                    // so the largest basic ID wins.
                    if third == INVALID_SYM || basic > third {
                        third = basic;
                    }
                } else if c < 0.0 {
                    let ratio = -self.rows[ru].buf.constant / c;
                    if is_better_leaving_candidate(ratio < r1, ratio == r1, basic, first) {
                        r1 = ratio;
                        first = basic;
                    }
                } else {
                    let ratio = self.rows[ru].buf.constant / c;
                    if is_better_leaving_candidate(ratio < r2, ratio == r2, basic, second) {
                        r2 = ratio;
                        second = basic;
                    }
                }
            }
            let w = compact_live_col_rows(&mut list, &self.scratch_keep);
            list.truncate(w);
            self.col_rows[marker as usize] = list;

            if dummy != INVALID_SYM {
                dummy
            } else if first != INVALID_SYM {
                first
            } else if second != INVALID_SYM {
                second
            } else {
                third
            }
        }

        fn remove_marker_effects(&mut self, marker: u32, strength: f64) {
            let r = self.sym_to_row[marker as usize];
            if r != NONE_ROW {
                let slot = &self.rows[r as usize].buf;
                self.objective.add_row_scaled(
                    slot.constant,
                    &slot.syms,
                    &slot.vals,
                    -strength,
                    &mut self.merge_syms,
                    &mut self.merge_vals,
                );
            } else {
                self.objective.add_sym(marker, -strength);
            }
        }

        fn remove_tableau_tag(
            &mut self,
            marker: u32,
            other: u32,
            strength: f64,
        ) -> Result<(), SolveError> {
            if marker != INVALID_SYM && self.sym_kind[marker as usize] == SYM_ERROR {
                self.remove_marker_effects(marker, strength);
            }
            if other != INVALID_SYM && self.sym_kind[other as usize] == SYM_ERROR {
                self.remove_marker_effects(other, strength);
            }

            if self.remove_tableau_row(marker).is_none() {
                let leaving = self.get_marker_leaving_row(marker);
                if leaving == INVALID_SYM {
                    return Err(SolveError::UnboundedObjective);
                }
                let mut row = self
                    .remove_tableau_row(leaving)
                    .ok_or(SolveError::UnboundedObjective)?;
                row.solve_for_symbols(leaving, marker)?;
                self.substitute_with_row(marker, &row);
            }
            self.optimize(OptTarget::Objective)
        }

        /// Add an edit variable (exact Kiwi `SolverImpl::addEditVariable` semantics).
        pub fn add_edit_variable(
            &mut self,
            var_ptr: usize,
            strength: f64,
        ) -> Result<(), SolveError> {
            if var_ptr == PTR_EMPTY_KEY || var_ptr == PTR_TOMB_KEY || !strength.is_finite() {
                return Err(SolveError::InvalidInput);
            }
            if self.edit_map.get(var_ptr).is_some() {
                return Err(SolveError::DuplicateEditVariable);
            }
            if self.edits.len() >= MAX_EDITS {
                return Err(SolveError::CapacityExceeded);
            }
            let strength = clip_strength(strength);
            if strength == STRENGTH_REQUIRED {
                return Err(SolveError::BadRequiredStrength);
            }
            if let Some(vi) = self.var_map.get(var_ptr) {
                if self.vars[vi as usize].pinned.is_some() {
                    return Err(SolveError::NeedsRebuild);
                }
                self.vars[vi as usize].unpinnable = true;
            }

            // Build internal stay constraint `var == 0` with non-required `strength`.
            let sym = self.get_or_alloc_var_sym(var_ptr)?;
            let mut row = RowBuf::with_constant(0.0);
            let r_existing = self.sym_to_row[sym as usize];
            if r_existing != NONE_ROW {
                let slot = &self.rows[r_existing as usize].buf;
                row.add_row_scaled(
                    slot.constant,
                    &slot.syms,
                    &slot.vals,
                    1.0,
                    &mut self.merge_syms,
                    &mut self.merge_vals,
                );
            } else {
                row.add_sym(sym, 1.0);
            }

            let eplus = self.alloc_sym(SYM_ERROR, NONE_VAR)?;
            let eminus = self.alloc_sym(SYM_ERROR, NONE_VAR)?;
            row.add_sym(eplus, -1.0);
            row.add_sym(eminus, 1.0);
            self.objective.add_sym(eplus, strength);
            self.objective.add_sym(eminus, strength);
            if row.constant < 0.0 {
                row.reverse_sign();
            }

            self.insert_row_and_optimize(row, eplus, eminus)?;

            let ei = self.edits.len() as u32;
            self.edits.push(EditEntry {
                var_ptr,
                alive: true,
                marker: eplus,
                other: eminus,
                strength,
                constant: 0.0,
            });
            self.edit_map.insert(var_ptr, ei);
            self.recorded_edits.push((var_ptr, strength));
            Ok(())
        }

        /// Remove an edit variable (exact Kiwi `SolverImpl::removeEditVariable` semantics).
        pub fn remove_edit_variable(&mut self, var_ptr: usize) -> Result<(), SolveError> {
            let Some(ei) = self.edit_map.get(var_ptr) else {
                return Err(SolveError::UnknownEditVariable);
            };
            let e = self.edits[ei as usize];
            self.remove_tableau_tag(e.marker, e.other, e.strength)?;
            self.edit_map.remove(var_ptr);
            self.edits[ei as usize].alive = false;
            if let Some(pos) = self.recorded_edits.iter().position(|&(vp, _)| vp == var_ptr) {
                self.recorded_edits.remove(pos);
            }
            Ok(())
        }

        /// Suggest a value for an edit variable (exact Kiwi `SolverImpl::suggestValue` semantics).
        pub fn suggest_value(&mut self, var_ptr: usize, value: f64) -> Result<(), SolveError> {
            if !value.is_finite() {
                return Err(SolveError::InvalidInput);
            }
            let Some(ei) = self.edit_map.get(var_ptr) else {
                return Err(SolveError::UnknownEditVariable);
            };
            let prev_const = self.edits[ei as usize].constant;
            let delta = value - prev_const;
            if !delta.is_finite() {
                return Err(SolveError::InvalidInput);
            }
            self.stats.suggest_calls += 1;
            let marker = self.edits[ei as usize].marker;
            let other = self.edits[ei as usize].other;

            if delta == 0.0 {
                return Ok(());
            }

            let rm = self.sym_to_row[marker as usize];
            if rm != NONE_ROW {
                let new_const = self.rows[rm as usize].buf.constant - delta;
                if !new_const.is_finite() {
                    return Err(SolveError::InvalidInput);
                }
                self.rows[rm as usize].buf.constant = new_const;
                if new_const < 0.0 {
                    self.infeasible.push(marker);
                }
            } else {
                let ro = self.sym_to_row[other as usize];
                if ro != NONE_ROW {
                    let new_const = self.rows[ro as usize].buf.constant + delta;
                    if !new_const.is_finite() {
                        return Err(SolveError::InvalidInput);
                    }
                    self.rows[ro as usize].buf.constant = new_const;
                    if new_const < 0.0 {
                        self.infeasible.push(other);
                    }
                } else {
                    let vgen = self.next_visit_gen();
                    let mut list = core::mem::take(&mut self.col_rows[marker as usize]);
                    self.scratch_keep.clear();
                    self.scratch_keep.resize(list.len(), false);
                    let mut all_finite = true;
                    for i in 0..list.len() {
                        let r = list[i];
                        let ru = r as usize;
                        if !self.rows[ru].alive || self.visit_mark[ru] == vgen {
                            continue;
                        }
                        self.visit_mark[ru] = vgen;
                        let Ok(pos) = binary_search_sym(&self.rows[ru].buf.syms, marker) else {
                            continue;
                        };
                        self.scratch_keep[i] = true;
                        let c = self.rows[ru].buf.vals[pos];
                        if c != 0.0 {
                            let new_const = self.rows[ru].buf.constant + delta * c;
                            if !new_const.is_finite() {
                                all_finite = false;
                            }
                        }
                    }
                    let w = compact_live_col_rows(&mut list, &self.scratch_keep);
                    list.truncate(w);
                    if !all_finite {
                        self.col_rows[marker as usize] = list;
                        return Err(SolveError::InvalidInput);
                    }
                    for i in 0..list.len() {
                        let ru = list[i] as usize;
                        if let Ok(pos) = binary_search_sym(&self.rows[ru].buf.syms, marker) {
                            let c = self.rows[ru].buf.vals[pos];
                            if c != 0.0 {
                                let new_const = self.rows[ru].buf.constant + delta * c;
                                self.rows[ru].buf.constant = new_const;
                                let basic = self.rows[ru].basic;
                                if sym_is_restricted(self.sym_kind[basic as usize]) {
                                    if new_const < 0.0 {
                                        self.infeasible.push(basic);
                                    }
                                } else {
                                    self.mark_sym_dirty(basic);
                                }
                            }
                        }
                    }
                    self.col_rows[marker as usize] = list;
                }
            }

            self.edits[ei as usize].constant = value;
            if let Err(err) = self.dual_optimize() {
                self.edits[ei as usize].constant = prev_const;
                return Err(err);
            }
            Ok(())
        }

        #[inline]
        fn commit_folded_pins(&mut self) {
            for i in 0..self.scratch_folded_pins.len() {
                let vi = self.scratch_folded_pins[i];
                if let Some(ref mut pin) = self.vars[vi as usize].pinned {
                    pin.referenced = true;
                }
            }
            self.scratch_folded_pins.clear();
        }

        /// Add a constraint (exact Kiwi `SolverImpl::addConstraint` semantics, with constant-pin
        /// pre-folding and canonical `REQUIRED OP_EQ` deduplication).
        pub fn add_constraint(
            &mut self,
            cn_ptr: usize,
            terms: &[(usize, f64)],
            constant: f64,
            op: u32,
            strength: f64,
        ) -> Result<(), SolveError> {
            if cn_ptr == PTR_EMPTY_KEY
                || cn_ptr == PTR_TOMB_KEY
                || !op_is_valid(op)
                || !constant.is_finite()
                || !strength.is_finite()
            {
                return Err(SolveError::InvalidInput);
            }
            if self.cn_map.get(cn_ptr).is_some() {
                return Err(SolveError::DuplicateConstraint);
            }
            if self.cns.len() >= MAX_CONSTRAINTS {
                return Err(SolveError::CapacityExceeded);
            }
            let strength = clip_strength(strength);
            let is_required = strength >= STRENGTH_REQUIRED;
            self.stats.constraints_added += 1;

            // 1. Combine duplicate variables in `terms` and fold already-pinned variables.
            self.scratch_terms.clear();
            for &(vp, c) in terms {
                if vp == PTR_EMPTY_KEY || vp == PTR_TOMB_KEY || !c.is_finite() {
                    return Err(SolveError::InvalidInput);
                }
                if !near_zero(c) {
                    self.scratch_terms.push((vp, c));
                }
            }
            if self.scratch_terms.len() > 1 {
                self.scratch_terms.sort_unstable_by_key(|&(vp, _)| vp);
                let mut w = 0usize;
                let mut i = 0usize;
                let n = self.scratch_terms.len();
                while i < n {
                    let vp = self.scratch_terms[i].0;
                    let mut sum = self.scratch_terms[i].1;
                    i += 1;
                    while i < n && self.scratch_terms[i].0 == vp {
                        sum += self.scratch_terms[i].1;
                        i += 1;
                    }
                    if !near_zero(sum) {
                        self.scratch_terms[w] = (vp, sum);
                        w += 1;
                    }
                }
                self.scratch_terms.truncate(w);
            }

            let mut folded_const = constant;
            self.scratch_folded_pins.clear();
            let mut w = 0usize;
            for i in 0..self.scratch_terms.len() {
                let (vp, c) = self.scratch_terms[i];
                if let Some(vi) = self.var_map.get(vp) {
                    if let Some(pin) = self.vars[vi as usize].pinned {
                        folded_const += c * pin.val;
                        self.scratch_folded_pins.push(vi);
                        continue;
                    }
                }
                self.scratch_terms[w] = (vp, c);
                w += 1;
            }
            self.scratch_terms.truncate(w);
            if !folded_const.is_finite() {
                self.scratch_folded_pins.clear();
                return Err(SolveError::InvalidInput);
            }

            // 2. Fast path A: constant-only constraint (all terms cancelled or folded).
            if self.scratch_terms.is_empty() {
                if is_required {
                    let sat = match op {
                        OP_EQ => near_zero(folded_const),
                        OP_LE => folded_const < NEAR_ZERO_EPS,
                        OP_GE => folded_const > -NEAR_ZERO_EPS,
                        _ => false,
                    };
                    if !sat {
                        self.scratch_folded_pins.clear();
                        return Err(SolveError::UnsatisfiableConstraint);
                    }
                }
                self.commit_folded_pins();
                self.record_cn(cn_ptr, CnKind::ConstOnly, false);
                self.stats.folded_consts += 1;
                return Ok(());
            }

            // 3. Fast path B: single-variable `REQUIRED var == const` pin on a brand-new variable.
            if is_required && op == OP_EQ && self.scratch_terms.len() == 1 {
                let (vp, c) = self.scratch_terms[0];
                let existing = self.var_map.get(vp);
                let can_pin = match existing {
                    None => true,
                    Some(vi) => {
                        let ve = &self.vars[vi as usize];
                        ve.sym == INVALID_SYM && ve.pinned.is_none() && !ve.unpinnable
                    }
                };
                if can_pin {
                    let val = -folded_const / c;
                    if !val.is_finite() {
                        self.scratch_folded_pins.clear();
                        return Err(SolveError::InvalidInput);
                    }
                    let vi = match existing {
                        Some(vi) => {
                            self.vars[vi as usize].pinned = Some(PinInfo {
                                val,
                                referenced: false,
                            });
                            vi
                        }
                        None => {
                            if self.vars.len() >= MAX_VARS {
                                self.scratch_folded_pins.clear();
                                return Err(SolveError::CapacityExceeded);
                            }
                            let vi = self.vars.len() as u32;
                            self.vars.push(VarEntry {
                                var_ptr: vp,
                                sym: INVALID_SYM,
                                pinned: Some(PinInfo {
                                    val,
                                    referenced: false,
                                }),
                                unpinnable: false,
                            });
                            self.dirty.push_slot();
                            self.var_map.insert(vp, vi);
                            vi
                        }
                    };
                    self.commit_folded_pins();
                    self.mark_var_dirty(vi);
                    self.record_cn(cn_ptr, CnKind::Pinned { var_idx: vi }, false);
                    self.stats.folded_pins += 1;
                    return Ok(());
                }
            }

            // 4. Fast path C: canonical algebraic deduplication for `REQUIRED OP_EQ` constraints
            // (eliminates vanilla NWN:EE `Span::BuildConstraintDependants`'s duplicate minor-axis
            // constraint per child widget). Scale-bounded to `[1e-3, 1e3]` and finite-checked so
            // large leading coefficients never mask small constant residuals or overflow to NaN.
            let mut has_canon = false;
            let mut norm_const = 0.0;
            if is_required && op == OP_EQ {
                let lead = self.scratch_terms[0].1;
                let abs_lead = abs_f64(lead);
                if abs_lead >= 1.0e-3 && abs_lead <= 1.0e3 {
                    let inv = 1.0 / lead;
                    norm_const = folded_const * inv;
                    if inv.is_finite() && norm_const.is_finite() {
                        self.scratch_canon.clear();
                        let mut all_finite = true;
                        for &(vp, c) in &self.scratch_terms {
                            let nc = c * inv;
                            if !nc.is_finite() {
                                all_finite = false;
                                break;
                            }
                            self.scratch_canon.push((vp, nc));
                        }
                        if all_finite {
                            if self.dedup_eq.contains(&self.scratch_canon, norm_const) {
                                self.commit_folded_pins();
                                self.record_cn(cn_ptr, CnKind::Deduped, false);
                                self.stats.deduped_eqs += 1;
                                return Ok(());
                            }
                            has_canon = true;
                        }
                    }
                }
            }

            // 5. General Cassowary simplex path (exact Kiwi `createRow` + `addConstraint`).
            let mut row = RowBuf::with_constant(folded_const);
            let n_terms = self.scratch_terms.len();
            for i in 0..n_terms {
                let (vp, c) = self.scratch_terms[i];
                let sym = self.get_or_alloc_var_sym(vp)?;
                let r_existing = self.sym_to_row[sym as usize];
                if r_existing != NONE_ROW {
                    let slot = &self.rows[r_existing as usize].buf;
                    row.add_row_scaled(
                        slot.constant,
                        &slot.syms,
                        &slot.vals,
                        c,
                        &mut self.merge_syms,
                        &mut self.merge_vals,
                    );
                } else {
                    row.add_sym(sym, c);
                }
            }

            let marker: u32;
            let mut other: u32 = INVALID_SYM;
            if op == OP_LE || op == OP_GE {
                let coeff = if op == OP_LE { 1.0 } else { -1.0 };
                let slack = self.alloc_sym(SYM_SLACK, NONE_VAR)?;
                marker = slack;
                row.add_sym(slack, coeff);
                if !is_required {
                    let err = self.alloc_sym(SYM_ERROR, NONE_VAR)?;
                    other = err;
                    row.add_sym(err, -coeff);
                    self.objective.add_sym(err, strength);
                }
            } else if is_required {
                let dummy = self.alloc_sym(SYM_DUMMY, NONE_VAR)?;
                marker = dummy;
                row.add_sym(dummy, 1.0);
            } else {
                let eplus = self.alloc_sym(SYM_ERROR, NONE_VAR)?;
                let eminus = self.alloc_sym(SYM_ERROR, NONE_VAR)?;
                marker = eplus;
                other = eminus;
                row.add_sym(eplus, -1.0);
                row.add_sym(eminus, 1.0);
                self.objective.add_sym(eplus, strength);
                self.objective.add_sym(eminus, strength);
            }

            if row.constant < 0.0 {
                row.reverse_sign();
            }

            if let Err(err) = self.insert_row_and_optimize(row, marker, other) {
                self.scratch_folded_pins.clear();
                return Err(err);
            }

            self.commit_folded_pins();
            if has_canon {
                self.dedup_eq.insert(&self.scratch_canon, norm_const);
            }
            self.record_cn(
                cn_ptr,
                CnKind::Tableau {
                    marker,
                    other,
                    strength,
                },
                has_canon,
            );
            Ok(())
        }

        fn insert_row_and_optimize(
            &mut self,
            mut row: RowBuf,
            marker: u32,
            other: u32,
        ) -> Result<(), SolveError> {
            self.scratch_kinds.clear();
            for &s in &row.syms {
                self.scratch_kinds.push(self.sym_kind[s as usize]);
            }
            let marker_kind = if marker != INVALID_SYM {
                self.sym_kind[marker as usize]
            } else {
                SYM_INVALID
            };
            let other_kind = if other != INVALID_SYM {
                self.sym_kind[other as usize]
            } else {
                SYM_INVALID
            };
            let marker_neg = marker != INVALID_SYM && row.coeff(marker) < 0.0;
            let other_neg = other != INVALID_SYM && row.coeff(other) < 0.0;

            let mut subject = choose_subject_sym(
                &row.syms,
                &self.scratch_kinds,
                marker,
                marker_kind,
                marker_neg,
                other,
                other_kind,
                other_neg,
            );

            if subject == INVALID_SYM && all_dummies_kinds(&self.scratch_kinds) {
                if !near_zero(row.constant) {
                    return Err(SolveError::UnsatisfiableConstraint);
                }
                subject = marker;
            }

            if subject == INVALID_SYM {
                if !self.add_with_artificial_variable(row)? {
                    return Err(SolveError::UnsatisfiableConstraint);
                }
            } else {
                row.solve_for(subject)?;
                self.substitute_with_row(subject, &row);
                self.insert_tableau_row(subject, row)?;
            }

            self.optimize(OptTarget::Objective)
        }

        fn record_cn(&mut self, cn_ptr: usize, kind: CnKind, in_dedup: bool) {
            let ci = self.cns.len() as u32;
            self.cns.push(CnEntry {
                alive: true,
                kind,
                in_dedup,
            });
            self.cn_map.insert(cn_ptr, ci);
            self.recorded_cns.push(cn_ptr);
        }

        /// Remove a constraint (exact Kiwi `SolverImpl::removeConstraint` semantics).
        /// Returns `Err(NeedsRebuild)` if a referenced pin or deduplicated equality is removed,
        /// letting the host rebuild a clean `KiwiSolver` from its remaining active constraints.
        pub fn remove_constraint(&mut self, cn_ptr: usize) -> Result<(), SolveError> {
            let Some(ci) = self.cn_map.get(cn_ptr) else {
                return Err(SolveError::UnknownConstraint);
            };
            let entry = self.cns[ci as usize];
            match entry.kind {
                CnKind::ConstOnly | CnKind::Deduped => {
                    self.cn_map.remove(cn_ptr);
                    self.cns[ci as usize].alive = false;
                    self.remove_recorded_cn(cn_ptr);
                    Ok(())
                }
                CnKind::Pinned { var_idx } => {
                    if let Some(pin) = self.vars[var_idx as usize].pinned {
                        if pin.referenced {
                            return Err(SolveError::NeedsRebuild);
                        }
                    }
                    self.cn_map.remove(cn_ptr);
                    self.cns[ci as usize].alive = false;
                    self.remove_recorded_cn(cn_ptr);
                    self.vars[var_idx as usize].pinned = None;
                    self.mark_var_dirty(var_idx);
                    Ok(())
                }
                CnKind::Tableau {
                    marker,
                    other,
                    strength,
                } => {
                    if entry.in_dedup {
                        // A duplicate constraint may have relied on this canonical entry.
                        return Err(SolveError::NeedsRebuild);
                    }
                    self.remove_tableau_tag(marker, other, strength)?;
                    self.cn_map.remove(cn_ptr);
                    self.cns[ci as usize].alive = false;
                    self.remove_recorded_cn(cn_ptr);
                    Ok(())
                }
            }
        }

        fn remove_recorded_cn(&mut self, cn_ptr: usize) {
            if let Some(pos) = self.recorded_cns.iter().rposition(|&p| p == cn_ptr) {
                self.recorded_cns.remove(pos);
            }
        }
    }
}

#[cfg(not(verus_keep_ghost))]
pub use engine::{KiwiSolver, SolveError, SolverStats, clip_strength, near_zero};

#[cfg(all(test, not(verus_keep_ghost)))]
mod tests {
    use super::*;
    use alloc::vec;

    fn approx(a: f64, b: f64) -> bool {
        let d = if a > b { a - b } else { b - a };
        d < 1e-6
    }

    #[test]
    fn basic_layout_span_chain_and_equalize() {
        let mut s = KiwiSolver::new();
        // Simulate a LayoutGroup with editWidth=1000, editHeight=600, guiScale=1.0,
        // and a horizontal row of 100 children with constant margins/pads and equal widths.
        let w_var: usize = 0x1000;
        let h_var: usize = 0x1008;
        let scale_var: usize = 0x1010;
        s.add_edit_variable(w_var, 1_000_000.0).unwrap();
        s.add_edit_variable(h_var, 1_000_000.0).unwrap();

        let mut cn_id: usize = 0x2000;
        let mut next_cn = || {
            cn_id += 8;
            cn_id
        };

        // scale == 1.0 (pinned!)
        s.add_constraint(next_cn(), &[(scale_var, 1.0)], -1.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();

        let n = 100usize;
        let mut xs = Vec::with_capacity(n);
        let mut ys = Vec::with_capacity(n);
        let mut ws = Vec::with_capacity(n);
        let mut hs = Vec::with_capacity(n);
        for i in 0..n {
            let base = 0x10000 + i * 0x100;
            let x = base;
            let y = base + 8;
            let w = base + 16;
            let h = base + 24;
            let ml = base + 32;
            let mr = base + 40;
            let mt = base + 48;
            let mb = base + 56;
            xs.push(x);
            ys.push(y);
            ws.push(w);
            hs.push(h);

            // Pin margins to 2.0 (simulating Layoutable::SetMargin)
            for m in [ml, mr, mt, mb] {
                s.add_constraint(next_cn(), &[(m, 1.0)], -2.0, OP_EQ, STRENGTH_REQUIRED)
                    .unwrap();
                s.add_constraint(next_cn(), &[(m, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED)
                    .unwrap();
            }
            // Non-negative geometry
            for g in [x, y, w, h] {
                s.add_constraint(next_cn(), &[(g, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED)
                    .unwrap();
            }
            // Minor-axis alignment emitted TWICE (replicating vanilla Span bug!)
            for _ in 0..2 {
                s.add_constraint(
                    next_cn(),
                    &[(y, 1.0), (mt, -1.0)],
                    0.0,
                    OP_EQ,
                    STRENGTH_REQUIRED,
                )
                .unwrap();
            }
            // Minor-axis height == group_h - mt - mb (strong)
            s.add_constraint(
                next_cn(),
                &[(h, 1.0), (h_var, -1.0), (mt, 1.0), (mb, 1.0)],
                0.0,
                OP_EQ,
                1_000_000.0,
            )
            .unwrap();

            // Major-axis chain
            if i == 0 {
                s.add_constraint(
                    next_cn(),
                    &[(x, 1.0), (ml, -1.0)],
                    0.0,
                    OP_EQ,
                    STRENGTH_REQUIRED,
                )
                .unwrap();
            } else {
                let prev_x = xs[i - 1];
                let prev_w = ws[i - 1];
                let prev_mr = 0x10000 + (i - 1) * 0x100 + 40;
                s.add_constraint(
                    next_cn(),
                    &[(x, 1.0), (prev_x, -1.0), (prev_w, -1.0), (prev_mr, -1.0), (ml, -1.0)],
                    0.0,
                    OP_EQ,
                    STRENGTH_REQUIRED,
                )
                .unwrap();
                // Equalize adjacent widths (medium)
                s.add_constraint(next_cn(), &[(w, 1.0), (ws[i - 1], -1.0)], 0.0, OP_EQ, 1000.0)
                    .unwrap();
            }
        }
        // Mega-sum constraint: sum(w_i + ml_i + mr_i) == w_var
        let mut sum_terms = Vec::new();
        for i in 0..n {
            let base = 0x10000 + i * 0x100;
            sum_terms.push((ws[i], 1.0));
            sum_terms.push((base + 32, 1.0));
            sum_terms.push((base + 40, 1.0));
        }
        sum_terms.push((w_var, -1.0));
        s.add_constraint(next_cn(), &sum_terms, 0.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();

        // Suggest viewport (1000, 600)
        s.suggest_value(w_var, 1000.0).unwrap();
        s.suggest_value(h_var, 600.0).unwrap();

        // Expected: each child has margin_l + margin_r = 4, total margins = 400,
        // remaining width = 600 / 100 = 6.0 each; x[i] = 2 + 10*i; y[i] = 2; h[i] = 596.
        for i in 0..n {
            assert!(approx(s.value_of(ws[i]), 6.0), "w[{i}]={}", s.value_of(ws[i]));
            assert!(
                approx(s.value_of(xs[i]), 2.0 + 10.0 * (i as f64)),
                "x[{i}]={}",
                s.value_of(xs[i])
            );
            assert!(approx(s.value_of(ys[i]), 2.0), "y[{i}]={}", s.value_of(ys[i]));
            assert!(approx(s.value_of(hs[i]), 596.0), "h[{i}]={}", s.value_of(hs[i]));
        }

        // Verify optimizations actually fired!
        let st = s.stats();
        assert_eq!(st.folded_pins, (4 * n + 1) as u64);
        assert!(st.folded_consts >= (4 * n) as u64);
        assert!(st.deduped_eqs >= n as u64);

        // Resize to (2000, 400) via suggest_value and check dirty writeback!
        let mut dirty = Vec::new();
        s.drain_dirty_values(&mut dirty);
        s.suggest_value(w_var, 2000.0).unwrap();
        s.suggest_value(h_var, 400.0).unwrap();
        s.drain_dirty_values(&mut dirty);
        assert!(!dirty.is_empty());
        for i in 0..n {
            assert!(approx(s.value_of(ws[i]), 16.0));
            assert!(approx(s.value_of(hs[i]), 396.0));
        }
    }

    #[test]
    fn unsatisfiable_and_duplicate_errors() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x100;
        let y: usize = 0x108;
        s.add_constraint(0x200, &[(x, 1.0)], -10.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        // Duplicate constraint pointer
        assert_eq!(
            s.add_constraint(0x200, &[(x, 1.0)], -10.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::DuplicateConstraint)
        );
        // Contradictory constant pin
        assert_eq!(
            s.add_constraint(0x208, &[(x, 1.0)], -20.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        // Contradictory inequality on non-pinned variable (y >= 100 && y <= 50)
        s.add_constraint(0x210, &[(y, 1.0)], -100.0, OP_GE, STRENGTH_REQUIRED)
            .unwrap();
        assert_eq!(
            s.add_constraint(0x218, &[(y, 1.0)], -50.0, OP_LE, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
    }

    #[test]
    fn edit_variable_errors_and_remove() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x100;
        assert_eq!(
            s.add_edit_variable(x, STRENGTH_REQUIRED),
            Err(SolveError::BadRequiredStrength)
        );
        s.add_edit_variable(x, 1_000_000.0).unwrap();
        assert_eq!(
            s.add_edit_variable(x, 1_000_000.0),
            Err(SolveError::DuplicateEditVariable)
        );
        s.suggest_value(x, 42.0).unwrap();
        assert!(approx(s.value_of(x), 42.0));
        s.remove_edit_variable(x).unwrap();
        assert_eq!(
            s.suggest_value(x, 50.0),
            Err(SolveError::UnknownEditVariable)
        );
    }

    #[test]
    fn remove_constraint_restores_solution_and_signals_rebuild_for_referenced_pin() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x100;
        let y: usize = 0x108;
        s.add_edit_variable(x, 1_000_000.0).unwrap();
        s.suggest_value(x, 100.0).unwrap();
        // Clamp x <= 40 with required constraint
        s.add_constraint(0x300, &[(x, 1.0)], -40.0, OP_LE, STRENGTH_REQUIRED)
            .unwrap();
        assert!(approx(s.value_of(x), 40.0));
        s.remove_constraint(0x300).unwrap();
        assert!(approx(s.value_of(x), 100.0));

        // Pin y == 5, reference y in x >= y, then removing y's pin requests NeedsRebuild
        s.add_constraint(0x310, &[(y, 1.0)], -5.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s.add_constraint(0x318, &[(x, 1.0), (y, -1.0)], 0.0, OP_GE, STRENGTH_REQUIRED)
            .unwrap();
        assert_eq!(s.remove_constraint(0x310), Err(SolveError::NeedsRebuild));
    }

    #[test]
    fn duplicate_terms_and_strength_hierarchy() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x100;
        // x + x - 20 == 0 => x == 10
        s.add_constraint(0x400, &[(x, 1.0), (x, 1.0)], -20.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        assert!(approx(s.value_of(x), 10.0));

        // Strength hierarchy: strong beats medium beats weak
        let y: usize = 0x108;
        s.add_constraint(0x408, &[(y, 1.0)], -10.0, OP_EQ, 1.0).unwrap(); // weak: 10
        assert!(approx(s.value_of(y), 10.0));
        s.add_constraint(0x410, &[(y, 1.0)], -50.0, OP_EQ, 1000.0).unwrap(); // medium: 50
        assert!(approx(s.value_of(y), 50.0));
        s.add_constraint(0x418, &[(y, 1.0)], -80.0, OP_EQ, 1_000_000.0).unwrap(); // strong: 80
        assert!(approx(s.value_of(y), 80.0));
        s.remove_constraint(0x418).unwrap();
        assert!(approx(s.value_of(y), 50.0));
    }

    #[test]
    fn verified_helpers_unit_check() {
        let mut out = Vec::new();
        merge_sorted_syms_excluding(&[1, 3, 5, 9], &[2, 3, 6, 9, 10], 3, &mut out);
        assert_eq!(out, vec![1, 2, 5, 6, 9, 10]);
        assert_eq!(binary_search_sym(&out, 6), Ok(3));
        assert_eq!(binary_search_sym(&out, 4), Err(2));
        assert_eq!(
            decide_ownership(true, true, false, false, true, true, true, 1),
            OWN_ADOPT_FRESH
        );
        assert_eq!(
            decide_ownership(true, false, true, false, false, true, true, RUST_ID_TICK_SENTINEL),
            OWN_USE_RUST
        );
        assert_eq!(
            decide_ownership(true, true, false, true, false, true, true, 1),
            OWN_PASS_STOCK
        );
        assert_eq!(
            decide_ownership(true, true, false, true, true, true, true, 1),
            OWN_ADOPT_FRESH
        );
    }

    #[test]
    fn benchmark_600_widget_appearance_editor_tree() {
        // Simulate a 600-widget Appearance Editor (20 rows of 30 swatches/buttons each)
        let mut s = KiwiSolver::new();
        let w_var: usize = 0x1000;
        let h_var: usize = 0x1008;
        let scale_var: usize = 0x1010;
        s.add_edit_variable(w_var, 1_000_000.0).unwrap();
        s.add_edit_variable(h_var, 1_000_000.0).unwrap();
        let mut cn_id: usize = 0x2000;
        let mut next_cn = || {
            cn_id += 8;
            cn_id
        };
        s.add_constraint(next_cn(), &[(scale_var, 1.0)], -1.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();

        let n_rows = 20usize;
        let n_cols = 30usize;
        let mut row_vars = Vec::new();
        for r in 0..n_rows {
            let rb = 0x10000 + r * 0x100;
            let (rx, ry, rw, rh) = (rb, rb + 8, rb + 16, rb + 24);
            let (rml, rmr, rmt, rmb) = (rb + 32, rb + 40, rb + 48, rb + 56);
            row_vars.push((rx, ry, rw, rh, rml, rmr, rmt, rmb));
            for m in [rml, rmr, rmt, rmb] {
                s.add_constraint(next_cn(), &[(m, 1.0)], -2.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
                s.add_constraint(next_cn(), &[(m, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
            }
            for g in [rx, ry, rw, rh] {
                s.add_constraint(next_cn(), &[(g, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
            }
            // Row sits in outer col
            for _ in 0..2 {
                s.add_constraint(next_cn(), &[(rx, 1.0), (rml, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
            }
            s.add_constraint(next_cn(), &[(rw, 1.0), (w_var, -1.0), (rml, 1.0), (rmr, 1.0)], 0.0, OP_EQ, 1_000_000.0).unwrap();
            s.add_constraint(next_cn(), &[(rh, 1.0)], -28.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
            if r == 0 {
                s.add_constraint(next_cn(), &[(ry, 1.0), (rmt, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
            } else {
                let (_, py, _, ph, _, _, _, pmb) = row_vars[r - 1];
                s.add_constraint(next_cn(), &[(ry, 1.0), (py, -1.0), (ph, -1.0), (pmb, -1.0), (rmt, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
            }

            // 30 widgets inside this row
            let mut sum_terms = Vec::new();
            let mut prev: Option<(usize, usize, usize)> = None;
            for c in 0..n_cols {
                let wb = 0x100000 + (r * n_cols + c) * 0x100;
                let (x, y, w, h) = (wb, wb + 8, wb + 16, wb + 24);
                let (ml, mr, mt, mb) = (wb + 32, wb + 40, wb + 48, wb + 56);
                let (pl, pr, pt, pb) = (wb + 64, wb + 72, wb + 80, wb + 88);
                for pm in [ml, mr, mt, mb, pl, pr, pt, pb] {
                    s.add_constraint(next_cn(), &[(pm, 1.0)], -1.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
                    s.add_constraint(next_cn(), &[(pm, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
                }
                for g in [x, y, w, h] {
                    s.add_constraint(next_cn(), &[(g, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
                }
                for _ in 0..2 {
                    s.add_constraint(next_cn(), &[(y, 1.0), (ry, -1.0), (mt, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
                }
                s.add_constraint(next_cn(), &[(h, 1.0), (rh, -1.0), (mt, 1.0), (mb, 1.0)], 0.0, OP_EQ, 1_000_000.0).unwrap();
                if let Some((px, pw, pmr)) = prev {
                    s.add_constraint(next_cn(), &[(x, 1.0), (px, -1.0), (pw, -1.0), (pmr, -1.0), (ml, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
                    s.add_constraint(next_cn(), &[(w, 1.0), (pw, -1.0)], 0.0, OP_EQ, 1000.0).unwrap();
                } else {
                    s.add_constraint(next_cn(), &[(x, 1.0), (rx, -1.0), (ml, -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
                }
                prev = Some((x, w, mr));
                sum_terms.push((w, 1.0));
                sum_terms.push((ml, 1.0));
                sum_terms.push((mr, 1.0));
            }
            sum_terms.push((rw, -1.0));
            s.add_constraint(next_cn(), &sum_terms, 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        }

        s.suggest_value(w_var, 904.0).unwrap();
        s.suggest_value(h_var, 700.0).unwrap();

        // Outer width = 904 -> row rw = 900 -> 30 widgets with 2px margins each -> 60px margins -> w = 840/30 = 28.0
        for r in 0..n_rows {
            for c in 0..n_cols {
                let wb = 0x100000 + (r * n_cols + c) * 0x100;
                assert!(approx(s.value_of(wb + 16), 28.0), "r={r} c={c} w={}", s.value_of(wb + 16));
                assert!(approx(s.value_of(wb + 24), 26.0), "r={r} c={c} h={}", s.value_of(wb + 24));
                assert!(approx(s.value_of(wb), 2.0 + 1.0 + 30.0 * (c as f64)));
                assert!(approx(s.value_of(wb + 8), 2.0 + 1.0 + 32.0 * (r as f64)));
            }
        }
        assert!(s.stats().constraints_added > 14_000);
    }

    // ------------------------------------------------------------------------
    // Textbook stock-Kiwi reference oracle (no folding, no dedup, strict Bland)
    // used to differentially fuzz `KiwiSolver` on hundreds of randomized LPs
    // and verify dirty-writeback equivalence at every step.
    // ------------------------------------------------------------------------
    mod oracle {
        use super::*;
        use alloc::collections::BTreeMap;

        #[derive(Clone, Default)]
        struct ORow {
            constant: f64,
            cells: BTreeMap<u64, (u8, f64)>,
        }

        impl ORow {
            fn abs(x: f64) -> f64 { if x < 0.0 { -x } else { x } }
            fn nz(x: f64) -> bool { Self::abs(x) < NEAR_ZERO_EPS }
            fn reverse(&mut self) {
                self.constant = -self.constant;
                for (_, v) in self.cells.values_mut() { *v = -*v; }
            }
            fn add_sym(&mut self, sym: u64, kind: u8, d: f64) {
                let nv = self.cells.get(&sym).map(|x| x.1).unwrap_or(0.0) + d;
                if Self::nz(nv) { self.cells.remove(&sym); } else { self.cells.insert(sym, (kind, nv)); }
            }
            fn add_row(&mut self, other: &ORow, f: f64) {
                self.constant += other.constant * f;
                for (&s, &(k, v)) in &other.cells {
                    self.add_sym(s, k, v * f);
                }
            }
            fn solve_for(&mut self, sym: u64) {
                let (_, c) = self.cells.remove(&sym).expect("solve_for missing");
                let r = -1.0 / c;
                self.constant *= r;
                for (_, v) in self.cells.values_mut() { *v *= r; }
            }
            fn solve_for_pair(&mut self, lhs: u64, lhs_k: u8, rhs: u64) {
                self.add_sym(lhs, lhs_k, -1.0);
                self.solve_for(rhs);
            }
            fn substitute(&mut self, sym: u64, row: &ORow) {
                if let Some((_, c)) = self.cells.remove(&sym) {
                    self.add_row(row, c);
                }
            }
        }

        #[derive(Clone)]
        pub struct StockKiwi {
            tick: u64,
            vars: BTreeMap<usize, u64>,
            rows: BTreeMap<u64, (u8, ORow)>,
            obj: ORow,
            art: Option<ORow>,
            infeas: Vec<(u64, u8)>,
            edits: BTreeMap<usize, (u64, u64, f64, f64)>,
            cns: BTreeMap<usize, (u64, u8, u64, u8, f64)>,
        }

        impl StockKiwi {
            pub fn new() -> Self {
                Self {
                    tick: 1,
                    vars: BTreeMap::new(),
                    rows: BTreeMap::new(),
                    obj: ORow::default(),
                    art: None,
                    infeas: Vec::new(),
                    edits: BTreeMap::new(),
                    cns: BTreeMap::new(),
                }
            }
            fn next_id(&mut self) -> u64 { let t = self.tick; self.tick += 1; t }
            fn get_var(&mut self, vp: usize) -> u64 {
                if let Some(&s) = self.vars.get(&vp) { return s; }
                let s = self.next_id();
                self.vars.insert(vp, s);
                s
            }
            pub fn value_of(&self, vp: usize) -> f64 {
                let Some(&s) = self.vars.get(&vp) else { return 0.0; };
                self.rows.get(&s).map(|r| r.1.constant).unwrap_or(0.0)
            }
            pub fn objective_value(&self) -> f64 {
                self.obj.constant
            }
            fn substitute(&mut self, sym: u64, row: &ORow) {
                for (&bs, (bk, br)) in &mut self.rows {
                    br.substitute(sym, row);
                    if *bk != SYM_EXTERNAL && br.constant < 0.0 {
                        self.infeas.push((bs, *bk));
                    }
                }
                self.obj.substitute(sym, row);
                if let Some(ref mut a) = self.art { a.substitute(sym, row); }
            }
            fn optimize(&mut self, is_art: bool) -> Result<(), ()> {
                for _ in 0..200_000 {
                    let obj = if is_art { self.art.as_ref().unwrap() } else { &self.obj };
                    let entering = obj.cells.iter().find(|&(_, &(k, v))| k != SYM_DUMMY && v < 0.0).map(|(&s, &(k, _))| (s, k));
                    let Some((es, ek)) = entering else { return Ok(()); };
                    let mut min_r = f64::MAX;
                    let mut leaving = None;
                    for (&bs, &(bk, ref br)) in &self.rows {
                        if bk != SYM_EXTERNAL {
                            if let Some(&(_, c)) = br.cells.get(&es) {
                                if c < 0.0 {
                                    let r = -br.constant / c;
                                    if r < min_r { min_r = r; leaving = Some((bs, bk)); }
                                }
                            }
                        }
                    }
                    let Some((ls, lk)) = leaving else { return Err(()); };
                    let (_, mut row) = self.rows.remove(&ls).unwrap();
                    row.solve_for_pair(ls, lk, es);
                    self.substitute(es, &row);
                    self.rows.insert(es, (ek, row));
                }
                Err(())
            }
            fn dual_optimize(&mut self) -> Result<(), ()> {
                while let Some((ls, lk)) = self.infeas.pop() {
                    let need = self.rows.get(&ls).map(|r| r.1.constant < 0.0 && !ORow::nz(r.1.constant)).unwrap_or(false);
                    if !need { continue; }
                    let mut min_r = f64::MAX;
                    let mut entering = None;
                    for (&s, &(k, c)) in &self.rows.get(&ls).unwrap().1.cells {
                        if c > 0.0 && k != SYM_DUMMY {
                            let oc = self.obj.cells.get(&s).map(|x| x.1).unwrap_or(0.0);
                            let r = oc / c;
                            if r < min_r { min_r = r; entering = Some((s, k)); }
                        }
                    }
                    let Some((es, ek)) = entering else { return Err(()); };
                    let (_, mut row) = self.rows.remove(&ls).unwrap();
                    row.solve_for_pair(ls, lk, es);
                    self.substitute(es, &row);
                    self.rows.insert(es, (ek, row));
                }
                Ok(())
            }
            fn add_with_art(&mut self, row: ORow) -> Result<bool, ()> {
                let art = self.next_id();
                self.rows.insert(art, (SYM_SLACK, row.clone()));
                self.art = Some(row);
                self.optimize(true)?;
                let ok = ORow::nz(self.art.as_ref().unwrap().constant);
                self.art = None;
                if let Some((_, mut ar)) = self.rows.remove(&art) {
                    if ar.cells.is_empty() { return Ok(ok); }
                    let ent = ar.cells.iter().find(|&(_, &(k, _))| k == SYM_SLACK || k == SYM_ERROR).map(|(&s, &(k, _))| (s, k));
                    let Some((es, ek)) = ent else { return Ok(false); };
                    ar.solve_for_pair(art, SYM_SLACK, es);
                    self.substitute(es, &ar);
                    self.rows.insert(es, (ek, ar));
                }
                for (_, br) in self.rows.values_mut() { br.cells.remove(&art); }
                self.obj.cells.remove(&art);
                Ok(ok)
            }
            pub fn add_edit(&mut self, vp: usize, strength: f64) -> Result<(), ()> {
                if self.edits.contains_key(&vp) { return Err(()); }
                let s = clip_strength(strength);
                if s == STRENGTH_REQUIRED { return Err(()); }
                let vs = self.get_var(vp);
                let mut row = ORow::default();
                if let Some((_, r)) = self.rows.get(&vs).cloned() { row.add_row(&r, 1.0); } else { row.add_sym(vs, SYM_EXTERNAL, 1.0); }
                let ep = self.next_id();
                let em = self.next_id();
                row.add_sym(ep, SYM_ERROR, -1.0);
                row.add_sym(em, SYM_ERROR, 1.0);
                self.obj.add_sym(ep, SYM_ERROR, s);
                self.obj.add_sym(em, SYM_ERROR, s);
                if row.constant < 0.0 { row.reverse(); }
                self.insert_row(row, (ep, SYM_ERROR), (em, SYM_ERROR))?;
                self.edits.insert(vp, (ep, em, s, 0.0));
                Ok(())
            }
            pub fn add_cn(&mut self, id: usize, terms: &[(usize, f64)], constant: f64, op: u32, strength: f64) -> Result<(), ()> {
                if self.cns.contains_key(&id) { return Err(()); }
                let s = clip_strength(strength);
                let req = s >= STRENGTH_REQUIRED;
                let mut row = ORow { constant, cells: BTreeMap::new() };
                for &(vp, c) in terms {
                    if ORow::nz(c) { continue; }
                    let vs = self.get_var(vp);
                    if let Some((_, r)) = self.rows.get(&vs).cloned() { row.add_row(&r, c); } else { row.add_sym(vs, SYM_EXTERNAL, c); }
                }
                let (m, o) = if op == OP_LE || op == OP_GE {
                    let c = if op == OP_LE { 1.0 } else { -1.0 };
                    let sl = self.next_id();
                    row.add_sym(sl, SYM_SLACK, c);
                    if !req {
                        let er = self.next_id();
                        row.add_sym(er, SYM_ERROR, -c);
                        self.obj.add_sym(er, SYM_ERROR, s);
                        ((sl, SYM_SLACK), (er, SYM_ERROR))
                    } else {
                        ((sl, SYM_SLACK), (0, SYM_INVALID))
                    }
                } else if req {
                    let dm = self.next_id();
                    row.add_sym(dm, SYM_DUMMY, 1.0);
                    ((dm, SYM_DUMMY), (0, SYM_INVALID))
                } else {
                    let ep = self.next_id();
                    let em = self.next_id();
                    row.add_sym(ep, SYM_ERROR, -1.0);
                    row.add_sym(em, SYM_ERROR, 1.0);
                    self.obj.add_sym(ep, SYM_ERROR, s);
                    self.obj.add_sym(em, SYM_ERROR, s);
                    ((ep, SYM_ERROR), (em, SYM_ERROR))
                };
                if row.constant < 0.0 { row.reverse(); }
                self.insert_row(row, m, o)?;
                self.cns.insert(id, (m.0, m.1, o.0, o.1, s));
                Ok(())
            }
            fn insert_row(&mut self, mut row: ORow, m: (u64, u8), o: (u64, u8)) -> Result<(), ()> {
                let mut subj = row.cells.iter().find(|&(_, &(k, _))| k == SYM_EXTERNAL).map(|(&s, &(k, _))| (s, k));
                if subj.is_none() && (m.1 == SYM_SLACK || m.1 == SYM_ERROR) && row.cells.get(&m.0).map(|x| x.1 < 0.0).unwrap_or(false) {
                    subj = Some(m);
                }
                if subj.is_none() && (o.1 == SYM_SLACK || o.1 == SYM_ERROR) && row.cells.get(&o.0).map(|x| x.1 < 0.0).unwrap_or(false) {
                    subj = Some(o);
                }
                if subj.is_none() && row.cells.values().all(|&(k, _)| k == SYM_DUMMY) {
                    if !ORow::nz(row.constant) { return Err(()); }
                    if m.1 != SYM_INVALID { subj = Some(m); }
                }
                if let Some((ss, sk)) = subj {
                    row.solve_for(ss);
                    self.substitute(ss, &row);
                    self.rows.insert(ss, (sk, row));
                } else if !self.add_with_art(row)? {
                    return Err(());
                }
                self.optimize(false)
            }
            pub fn suggest(&mut self, vp: usize, val: f64) -> Result<(), ()> {
                let Some(&(m, o, _, prev)) = self.edits.get(&vp) else { return Err(()); };
                let d = val - prev;
                self.edits.get_mut(&vp).unwrap().3 = val;
                if let Some((bk, br)) = self.rows.get_mut(&m) {
                    br.constant -= d;
                    if br.constant < 0.0 { self.infeas.push((m, *bk)); }
                } else if let Some((bk, br)) = self.rows.get_mut(&o) {
                    br.constant += d;
                    if br.constant < 0.0 { self.infeas.push((o, *bk)); }
                } else {
                    for (&bs, (bk, br)) in &mut self.rows {
                        if let Some(&(_, c)) = br.cells.get(&m) {
                            br.constant += d * c;
                            if *bk != SYM_EXTERNAL && br.constant < 0.0 { self.infeas.push((bs, *bk)); }
                        }
                    }
                }
                self.dual_optimize()
            }
            fn remove_marker_effects(&mut self, sym: u64, strength: f64) {
                if let Some((_, r)) = self.rows.get(&sym).cloned() {
                    self.obj.add_row(&r, -strength);
                } else {
                    self.obj.add_sym(sym, SYM_ERROR, -strength);
                }
            }
            fn get_marker_leaving_row(&self, marker: u64) -> Option<(u64, u8)> {
                let mut r1 = f64::MAX;
                let mut r2 = f64::MAX;
                let mut dummy = None;
                let mut first = None;
                let mut second = None;
                let mut third = None;
                for (&bs, &(bk, ref br)) in &self.rows {
                    if let Some(&(_, c)) = br.cells.get(&marker) {
                        if c == 0.0 { continue; }
                        if bk == SYM_DUMMY {
                            if dummy.is_none() { dummy = Some((bs, bk)); }
                        } else if bk == SYM_EXTERNAL {
                            third = Some((bs, bk));
                        } else if c < 0.0 {
                            let ratio = -br.constant / c;
                            if ratio < r1 { r1 = ratio; first = Some((bs, bk)); }
                        } else {
                            let ratio = br.constant / c;
                            if ratio < r2 { r2 = ratio; second = Some((bs, bk)); }
                        }
                    }
                }
                dummy.or(first).or(second).or(third)
            }
            fn remove_tag(&mut self, m: (u64, u8), o: (u64, u8), strength: f64) -> Result<(), ()> {
                if m.1 == SYM_ERROR { self.remove_marker_effects(m.0, strength); }
                if o.1 == SYM_ERROR { self.remove_marker_effects(o.0, strength); }
                if self.rows.remove(&m.0).is_none() {
                    let Some((ls, lk)) = self.get_marker_leaving_row(m.0) else { return Err(()); };
                    let (_, mut row) = self.rows.remove(&ls).unwrap();
                    row.solve_for_pair(ls, lk, m.0);
                    self.substitute(m.0, &row);
                }
                self.optimize(false)
            }
            pub fn remove_cn(&mut self, id: usize) -> Result<(), ()> {
                let Some((m0, m1, o0, o1, s)) = self.cns.remove(&id) else { return Err(()); };
                self.remove_tag((m0, m1), (o0, o1), s)
            }
            pub fn remove_edit(&mut self, vp: usize) -> Result<(), ()> {
                let Some((ep, em, s, _)) = self.edits.remove(&vp) else { return Err(()); };
                self.remove_tag((ep, SYM_ERROR), (em, SYM_ERROR), s)
            }
        }
    }

    /// Independent Gaussian elimination with partial pivoting (zero simplex/Kiwi code).
    fn solve_linear_system(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
        let n = b.len();
        for col in 0..n {
            let mut piv_row = col;
            let mut piv_abs = a[col][col].abs();
            for r in (col + 1)..n {
                let v = a[r][col].abs();
                if v > piv_abs {
                    piv_abs = v;
                    piv_row = r;
                }
            }
            if !(piv_abs > 1e-11) {
                return None;
            }
            if piv_row != col {
                a.swap(col, piv_row);
                b.swap(col, piv_row);
            }
            let piv = a[col][col];
            for r in (col + 1)..n {
                let factor = a[r][col] / piv;
                if factor != 0.0 {
                    for c in col..n {
                        a[r][c] -= factor * a[col][c];
                    }
                    b[r] -= factor * b[col];
                }
            }
        }
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let mut rhs = b[i];
            for j in (i + 1)..n {
                rhs -= a[i][j] * x[j];
            }
            let xi = rhs / a[i][i];
            if !xi.is_finite() {
                return None;
            }
            x[i] = xi;
        }
        Some(x)
    }

    /// Enumerate all `C(hyperplanes.len(), n)` active hyperplane intersections via Gaussian
    /// elimination and return the exact global minimum L1 objective over all feasible vertices.
    fn exact_lp_vertex_optimum(
        n: usize,
        req_cns: &[(Vec<f64>, f64, u32)],
        soft_cns: &[(Vec<f64>, f64, u32, f64)],
        edits: &[(usize, f64, f64)],
    ) -> Option<f64> {
        let mut planes: Vec<(Vec<f64>, f64)> = Vec::new();
        for (a, c, _) in req_cns {
            planes.push((a.clone(), -*c));
        }
        for (a, c, _, _) in soft_cns {
            planes.push((a.clone(), -*c));
        }
        for &(var_i, _, target) in edits {
            let mut a = vec![0.0; n];
            a[var_i] = 1.0;
            planes.push((a, target));
        }
        let h = planes.len();
        if h < n {
            return None;
        }

        let eval_if_feasible = |x: &[f64]| -> Option<f64> {
            for (a, c, op) in req_cns {
                let mut lhs = *c;
                for k in 0..n {
                    lhs += a[k] * x[k];
                }
                let ok = match *op {
                    OP_EQ => lhs.abs() <= 1e-7,
                    OP_LE => lhs <= 1e-7,
                    OP_GE => lhs >= -1e-7,
                    _ => false,
                };
                if !ok {
                    return None;
                }
            }
            let mut obj = 0.0;
            for (a, c, op, strength) in soft_cns {
                let mut lhs = *c;
                for k in 0..n {
                    lhs += a[k] * x[k];
                }
                let viol = match *op {
                    OP_EQ => lhs.abs(),
                    OP_LE => if lhs > 0.0 { lhs } else { 0.0 },
                    OP_GE => if lhs < 0.0 { -lhs } else { 0.0 },
                    _ => 0.0,
                };
                obj += viol * *strength;
            }
            for &(var_i, strength, target) in edits {
                obj += (x[var_i] - target).abs() * strength;
            }
            Some(obj)
        };

        let mut best: Option<f64> = None;
        let mut comb: Vec<usize> = (0..n).collect();
        loop {
            let mut a = Vec::with_capacity(n);
            let mut b = Vec::with_capacity(n);
            for &idx in &comb {
                a.push(planes[idx].0.clone());
                b.push(planes[idx].1);
            }
            if let Some(x) = solve_linear_system(a, b) {
                if let Some(val) = eval_if_feasible(&x) {
                    best = Some(match best {
                        Some(cur) if cur <= val => cur,
                        _ => val,
                    });
                }
            }
            // Next n-combination in lexicographic order
            let mut pos = n;
            while pos > 0 {
                pos -= 1;
                if comb[pos] < h - n + pos {
                    comb[pos] += 1;
                    for j in (pos + 1)..n {
                        comb[j] = comb[j - 1] + 1;
                    }
                    break;
                }
                if pos == 0 {
                    return best;
                }
            }
        }
    }

    #[test]
    fn simplex_independent_exact_lp_optimality_and_algebraic_invariance() {
        let mut seed: u64 = 0x1337_beef_4242_cafe;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        #[cfg(miri)]
        const CASES: usize = 12;
        #[cfg(not(miri))]
        const CASES: usize = 60;

        let mut feasible_count = 0usize;
        let mut infeasible_count = 0usize;

        for case in 0..CASES {
            // Cover n in 2..=5 systematically so every dimension gets exact vertex verification.
            let n = 2 + (case % 4);
            let vars: Vec<usize> = (0..n).map(|i| 0x40000 + i * 8).collect();
            let mut req_cns: Vec<(Vec<f64>, f64, u32)> = Vec::new();
            let mut soft_cns: Vec<(Vec<f64>, f64, u32, f64)> = Vec::new();

            // Compact bounding box: x_k >= 0 and sum(x_k) <= 100
            for k in 0..n {
                let mut a = vec![0.0; n];
                a[k] = 1.0;
                req_cns.push((a, 0.0, OP_GE));
            }
            req_cns.push((vec![1.0; n], -100.0, OP_LE));

            // 1..=2 edit variables with arbitrary targets
            let n_edits = if n >= 4 && case % 2 == 0 { 2 } else { 1 };
            let mut edits: Vec<(usize, f64, f64)> = Vec::new();
            for e in 0..n_edits {
                let strength = if e == 0 { 1000.0 } else { 50.0 };
                let target = ((next_u64() % 120) as i32 - 20) as f64;
                edits.push((e, strength, target));
            }

            // Guarantee at least one deterministically infeasible LP even under Miri's 12-case cap.
            if case == 1 {
                let mut a0 = vec![0.0; n];
                a0[0] = 1.0;
                let mut a1 = vec![0.0; n];
                a1[1] = 1.0;
                req_cns.push((a0, -60.0, OP_GE));
                req_cns.push((a1, -60.0, OP_GE));
            }

            // 4..=7 random mixed required/soft constraints (keep H <= 14 for n=5)
            let max_extra = if n == 5 { 5 } else { 7 };
            let n_extra = 4 + (next_u64() as usize % (max_extra - 3));
            for j in 0..n_extra {
                let mut a = vec![0.0; n];
                let mut nonzero = false;
                for k in 0..n {
                    let v = ((next_u64() % 7) as i32 - 3) as f64;
                    a[k] = v;
                    if v != 0.0 {
                        nonzero = true;
                    }
                }
                if !nonzero {
                    a[j % n] = 1.0;
                }
                let c = ((next_u64() % 41) as i32 - 20) as f64;
                let op = (next_u64() % 3) as u32;
                let is_req = (next_u64() % 4) == 0;
                if is_req {
                    req_cns.push((a, c, op));
                } else {
                    let strength = match next_u64() % 3 {
                        0 => 10_000.0,
                        1 => 100.0,
                        _ => 1.0,
                    };
                    soft_cns.push((a, c, op, strength));
                }
            }

            let exact_opt = exact_lp_vertex_optimum(n, &req_cns, &soft_cns, &edits);

            let run_solver = |scale_req: f64, reverse_terms: bool, split_terms: bool| -> Result<(Vec<f64>, f64), SolveError> {
                let mut s = KiwiSolver::new();
                for &(vi, strength, _) in &edits {
                    s.add_edit_variable(vars[vi], strength)?;
                }
                let mut cn_id = 0x50000usize;
                for (a, c, op) in &req_cns {
                    cn_id += 8;
                    let mut t = Vec::new();
                    for k in 0..n {
                        let coeff = a[k] * scale_req;
                        if coeff != 0.0 {
                            if split_terms {
                                t.push((vars[k], coeff * 0.37));
                                t.push((vars[k], coeff * 0.63));
                            } else {
                                t.push((vars[k], coeff));
                            }
                        }
                    }
                    if split_terms {
                        // Inject exact zero-sum pair to verify duplicate-term combining
                        t.push((vars[0], 5.0));
                        t.push((vars[0], -5.0));
                    }
                    if reverse_terms {
                        t.reverse();
                    }
                    let mapped_op = if scale_req < 0.0 {
                        match *op {
                            OP_LE => OP_GE,
                            OP_GE => OP_LE,
                            other => other,
                        }
                    } else {
                        *op
                    };
                    s.add_constraint(cn_id, &t, *c * scale_req, mapped_op, STRENGTH_REQUIRED)?;
                }
                for (a, c, op, strength) in &soft_cns {
                    cn_id += 8;
                    // Scaling a soft constraint by k scales its residual by |k|, so dividing
                    // strength by |k| preserves the exact L1 objective function.
                    let k_scale = scale_req.abs();
                    let mut t = Vec::new();
                    for k in 0..n {
                        let coeff = a[k] * scale_req;
                        if coeff != 0.0 {
                            if split_terms {
                                t.push((vars[k], coeff * 0.25));
                                t.push((vars[k], coeff * 0.75));
                            } else {
                                t.push((vars[k], coeff));
                            }
                        }
                    }
                    if reverse_terms {
                        t.reverse();
                    }
                    let mapped_op = if scale_req < 0.0 {
                        match *op {
                            OP_LE => OP_GE,
                            OP_GE => OP_LE,
                            other => other,
                        }
                    } else {
                        *op
                    };
                    s.add_constraint(cn_id, &t, *c * scale_req, mapped_op, *strength / k_scale)?;
                }
                for &(vi, _, target) in &edits {
                    s.suggest_value(vars[vi], target)?;
                }
                let x: Vec<f64> = vars.iter().map(|&vp| s.value_of(vp)).collect();
                // Evaluate objective on original unscaled constraints
                let mut obj = 0.0;
                for (a, c, op, strength) in &soft_cns {
                    let mut lhs = *c;
                    for k in 0..n {
                        lhs += a[k] * x[k];
                    }
                    let viol = match *op {
                        OP_EQ => lhs.abs(),
                        OP_LE => if lhs > 0.0 { lhs } else { 0.0 },
                        OP_GE => if lhs < 0.0 { -lhs } else { 0.0 },
                        _ => 0.0,
                    };
                    obj += viol * *strength;
                }
                for &(vi, strength, target) in &edits {
                    obj += (x[vi] - target).abs() * strength;
                }
                Ok((x, obj))
            };

            let res = run_solver(1.0, false, false);
            match exact_opt {
                None => {
                    infeasible_count += 1;
                    assert_eq!(
                        res,
                        Err(SolveError::UnsatisfiableConstraint),
                        "case={case} n={n}: vertex oracle found infeasible LP, solver returned {res:?}"
                    );
                }
                Some(opt) => {
                    feasible_count += 1;
                    let (x, fast_obj) = res.unwrap_or_else(|e| {
                        panic!("case={case} n={n}: vertex oracle found feasible opt={opt}, solver failed with {e:?}")
                    });
                    // Verify every required constraint < 1e-7
                    for (a, c, op) in &req_cns {
                        let mut lhs = *c;
                        for k in 0..n {
                            lhs += a[k] * x[k];
                        }
                        match *op {
                            OP_EQ => assert!(lhs.abs() < 1e-7, "case={case} req == violated: {lhs}"),
                            OP_LE => assert!(lhs < 1e-7, "case={case} req <= violated: {lhs}"),
                            OP_GE => assert!(lhs > -1e-7, "case={case} req >= violated: {lhs}"),
                            _ => unreachable!(),
                        }
                    }
                    // Verify global L1 optimality < 1e-6 * (1 + |opt|)
                    let tol = 1e-6 * (1.0 + opt.abs());
                    assert!(
                        (fast_obj - opt).abs() <= tol,
                        "case={case} n={n}: non-optimal L1 objective fast={fast_obj} exact_opt={opt}"
                    );

                    // Algebraic invariance checks on a subset of feasible cases:
                    // negative scale (-3.7) + term permutation, small scale (1e-4) + term splitting.
                    if case % 3 == 0 {
                        let (x2, obj2) = run_solver(-3.7, true, false).unwrap();
                        let (x3, obj3) = run_solver(1e-4, true, true).unwrap();
                        for (tag, xv, ov) in [("scale_-3.7_perm", x2, obj2), ("scale_1e-4_split", x3, obj3)] {
                            for (a, c, op) in &req_cns {
                                let mut lhs = *c;
                                for k in 0..n {
                                    lhs += a[k] * xv[k];
                                }
                                match *op {
                                    OP_EQ => assert!(lhs.abs() < 1e-6, "case={case} {tag} req == violated: {lhs}"),
                                    OP_LE => assert!(lhs < 1e-6, "case={case} {tag} req <= violated: {lhs}"),
                                    OP_GE => assert!(lhs > -1e-6, "case={case} {tag} req >= violated: {lhs}"),
                                    _ => unreachable!(),
                                }
                            }
                            assert!(
                                (ov - opt).abs() <= 1e-5 * (1.0 + opt.abs()),
                                "case={case} {tag}: invariance drift ov={ov} opt={opt}"
                            );
                        }
                    }
                }
            }
        }
        assert!(feasible_count > 0 && infeasible_count > 0, "expected both feasible and infeasible LPs");
    }

    #[test]
    fn differential_fuzz_against_stock_kiwi_oracle_and_dirty_writeback() {
        use alloc::collections::BTreeMap;

        let mut seed: u64 = 0x51a7_c0de_cafe_babe;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        #[cfg(miri)]
        const FUZZ_CASES: usize = 16;
        #[cfg(not(miri))]
        const FUZZ_CASES: usize = 120;

        let check_state = |case: usize,
                           step: &str,
                           check_oracle_obj_const: bool,
                           vars: &[usize],
                           fast: &mut KiwiSolver,
                           stock: &oracle::StockKiwi,
                           simulated_mem: &mut BTreeMap<usize, f64>,
                           dirty_buf: &mut Vec<(usize, f64)>,
                           active_cns: &BTreeMap<usize, (Vec<(usize, f64)>, f64, u32, f64)>,
                           active_edits: &BTreeMap<usize, (f64, f64)>| {
            fast.drain_dirty_values(dirty_buf);
            for &(vp, val) in dirty_buf.iter() {
                simulated_mem.insert(vp, val);
            }
            // 1. Dirty writeback exact completeness for EVERY variable (including returns to 0.0)
            for &vp in vars {
                let mem = *simulated_mem.get(&vp).unwrap_or(&0.0);
                let cur = fast.value_of(vp);
                assert!(
                    approx(mem, cur),
                    "case={case} {step} dirty drift on 0x{vp:x}: mem={mem} cur={cur}"
                );
            }
            // 2. Every active required constraint satisfied
            for (terms, c, op, strength) in active_cns.values() {
                if *strength < STRENGTH_REQUIRED {
                    continue;
                }
                let mut lhs = *c;
                for &(vp, coeff) in terms {
                    lhs += coeff * fast.value_of(vp);
                }
                match *op {
                    OP_EQ => assert!(lhs.abs() < 1e-4, "case={case} {step} req == violated: {lhs}"),
                    OP_LE => assert!(lhs < 1e-4, "case={case} {step} req <= violated: {lhs}"),
                    OP_GE => assert!(lhs > -1e-4, "case={case} {step} req >= violated: {lhs}"),
                    _ => unreachable!(),
                }
            }
            // 3. Ground-truth L1 objective matches stock (and stock.objective_value() before suggest)
            let eval_obj = |get_v: &dyn Fn(usize) -> f64| -> f64 {
                let mut total = 0.0;
                for (terms, c, op, strength) in active_cns.values() {
                    if *strength >= STRENGTH_REQUIRED {
                        continue;
                    }
                    let mut lhs = *c;
                    for &(vp, coeff) in terms {
                        lhs += coeff * get_v(vp);
                    }
                    let viol = match *op {
                        OP_EQ => lhs.abs(),
                        OP_LE => if lhs > 0.0 { lhs } else { 0.0 },
                        OP_GE => if lhs < 0.0 { -lhs } else { 0.0 },
                        _ => 0.0,
                    };
                    total += viol * *strength;
                }
                for (&vp, &(s, target)) in active_edits {
                    total += (get_v(vp) - target).abs() * s;
                }
                total
            };
            let fast_total = eval_obj(&|vp| fast.value_of(vp));
            let stock_total = eval_obj(&|vp| stock.value_of(vp));
            assert!(
                (fast_total - stock_total).abs() <= 1e-5 * (1.0 + stock_total.abs()),
                "case={case} {step} objective mismatch: fast={fast_total} stock={stock_total}"
            );
            if check_oracle_obj_const {
                let stock_obj = stock.objective_value();
                assert!(
                    (fast_total - stock_obj).abs() <= 1e-5 * (1.0 + stock_obj.abs()),
                    "case={case} {step} vs stock.objective_value mismatch: fast={fast_total} oracle_obj={stock_obj}"
                );
            }
        };

        for case in 0..FUZZ_CASES {
            let n_vars = 4 + (next_u64() as usize % 8);
            let vars: Vec<usize> = (0..n_vars).map(|i| 0x10000 + i * 8).collect();
            let mut fast = KiwiSolver::new();
            let mut stock = oracle::StockKiwi::new();
            let mut simulated_mem: BTreeMap<usize, f64> = BTreeMap::new();
            let mut dirty_buf = Vec::new();
            let mut active_cns: BTreeMap<usize, (Vec<(usize, f64)>, f64, u32, f64)> = BTreeMap::new();
            let mut active_edits: BTreeMap<usize, (f64, f64)> = BTreeMap::new();

            // Add 1..2 edit variables
            let n_edits = 1 + (next_u64() as usize % 2);
            for e in 0..n_edits {
                let s = if e == 0 { 1_000_000.0 } else { 1000.0 };
                fast.add_edit_variable(vars[e], s).unwrap();
                stock.add_edit(vars[e], s).unwrap();
                active_edits.insert(vars[e], (s, 0.0));
                check_state(case, "add_edit", true, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
            }

            // Optionally pin a few trailing vars (exercising CnKind::Pinned + folding)
            let mut cn_id: usize = 0x80000;
            for v in (n_vars.saturating_sub(3))..n_vars {
                if next_u64() % 2 == 0 {
                    cn_id += 8;
                    let pin_val = ((next_u64() % 20) as f64) - 5.0;
                    let terms = vec![(vars[v], 1.0)];
                    fast.add_constraint(cn_id, &terms, -pin_val, OP_EQ, STRENGTH_REQUIRED).unwrap();
                    stock.add_cn(cn_id, &terms, -pin_val, OP_EQ, STRENGTH_REQUIRED).unwrap();
                    active_cns.insert(cn_id, (terms, -pin_val, OP_EQ, STRENGTH_REQUIRED));
                    check_state(case, "pin", true, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
                }
            }

            // Add 15..28 random constraints (including exact, scaled, and permuted duplicates!)
            let n_cns = 15 + (next_u64() as usize % 14);
            let mut last_req_eq: Option<(Vec<(usize, f64)>, f64)> = None;
            for _ in 0..n_cns {
                cn_id += 8;
                let (terms, constant, op, strength) = if next_u64() % 6 == 0 && last_req_eq.is_some() {
                    let (mut t, mut c) = last_req_eq.as_ref().unwrap().clone();
                    // Alternate exact, scaled (-2.5), and reversed duplicates to stress DedupTable!
                    match next_u64() % 3 {
                        0 => {}
                        1 => {
                            for (_, coeff) in &mut t {
                                *coeff *= -2.5;
                            }
                            c *= -2.5;
                        }
                        _ => {
                            t.reverse();
                            for (_, coeff) in &mut t {
                                *coeff *= 3.0;
                            }
                            c *= 3.0;
                        }
                    }
                    (t, c, OP_EQ, STRENGTH_REQUIRED)
                } else {
                    let k = 1 + (next_u64() as usize % 3);
                    let mut t = Vec::with_capacity(k);
                    for _ in 0..k {
                        let vi = next_u64() as usize % n_vars;
                        let coeff = ((next_u64() % 7) as i32 - 3) as f64;
                        let coeff = if coeff == 0.0 { 1.0 } else { coeff };
                        t.push((vars[vi], coeff));
                    }
                    let c = ((next_u64() % 41) as i32 - 20) as f64;
                    let op = (next_u64() % 3) as u32;
                    let strength = match next_u64() % 5 {
                        0 => STRENGTH_REQUIRED,
                        1 => 1_000_000.0,
                        2 => 1000.0,
                        3 => 1.0,
                        _ => STRENGTH_REQUIRED,
                    };
                    (t, c, op, strength)
                };

                // Clone BOTH solvers before testing candidate so unsatisfiable candidates never abort the case!
                let mut cand_fast = fast.clone();
                let mut cand_stock = stock.clone();
                let r_fast = cand_fast.add_constraint(cn_id, &terms, constant, op, strength);
                let r_stock = cand_stock.add_cn(cn_id, &terms, constant, op, strength);
                assert_eq!(
                    r_fast.is_ok(),
                    r_stock.is_ok(),
                    "case={case} sat mismatch: fast={r_fast:?} stock={r_stock:?}"
                );
                if r_fast.is_err() {
                    continue;
                }
                fast = cand_fast;
                stock = cand_stock;
                if strength >= STRENGTH_REQUIRED && op == OP_EQ {
                    last_req_eq = Some((terms.clone(), constant));
                }
                active_cns.insert(cn_id, (terms, constant, op, strength));
                check_state(case, "add_cn", true, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
            }

            // Suggest values and assert STRICT ok/err parity (never swallow errors!)
            for _ in 0..4 {
                let edit_keys: Vec<usize> = active_edits.keys().copied().collect();
                if edit_keys.is_empty() {
                    break;
                }
                let vp = edit_keys[next_u64() as usize % edit_keys.len()];
                let sv = ((next_u64() % 200) as i32 - 50) as f64;
                let r_fast = fast.suggest_value(vp, sv);
                let r_stock = stock.suggest(vp, sv);
                assert_eq!(
                    r_fast.is_ok(),
                    r_stock.is_ok(),
                    "case={case} suggest parity mismatch: fast={r_fast:?} stock={r_stock:?}"
                );
                assert!(r_fast.is_ok(), "case={case} unexpected suggest failure: {r_fast:?}");
                active_edits.get_mut(&vp).unwrap().1 = sv;
                check_state(case, "suggest", false, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
            }

            // Remove several constraints (exercising all 4 CnKinds + NeedsRebuild recovery!)
            let mut cn_ids: Vec<usize> = active_cns.keys().copied().collect();
            let n_rem = cn_ids.len().min(6);
            for _ in 0..n_rem {
                let idx = next_u64() as usize % cn_ids.len();
                let cid = cn_ids.swap_remove(idx);
                active_cns.remove(&cid);
                let r_stock = stock.remove_cn(cid);
                assert!(r_stock.is_ok(), "case={case} stock remove_cn failed");
                match fast.remove_constraint(cid) {
                    Ok(()) => {}
                    Err(SolveError::NeedsRebuild) => {
                        let mut prev_vals = Vec::new();
                        fast.collect_all_values(&mut prev_vals);
                        fast.reset();
                        for (&vp, &(s, _)) in &active_edits {
                            fast.mark_unpinnable(vp);
                            fast.add_edit_variable(vp, s).unwrap();
                        }
                        for (&rcid, (t, c, op, s)) in &active_cns {
                            fast.add_constraint(rcid, t, *c, *op, *s).unwrap();
                        }
                        for (&vp, &(_, target)) in &active_edits {
                            if target != 0.0 {
                                fast.suggest_value(vp, target).unwrap();
                            }
                        }
                        let mut all_vals = Vec::new();
                        fast.collect_all_values(&mut all_vals);
                        fast.drain_dirty_values(&mut dirty_buf);
                        for &(vp, _) in &prev_vals {
                            simulated_mem.insert(vp, 0.0);
                        }
                        for &(vp, val) in &all_vals {
                            simulated_mem.insert(vp, val);
                        }
                    }
                    Err(e) => panic!("case={case} fast remove_constraint unexpected error: {e:?}"),
                }
                check_state(case, "remove_cn", false, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
            }

            // Remove all remaining edit variables and verify exact parity + return to 0.0 dirty tracking
            let edit_keys: Vec<usize> = active_edits.keys().copied().collect();
            for vp in edit_keys {
                active_edits.remove(&vp);
                let r_fast = fast.remove_edit_variable(vp);
                let r_stock = stock.remove_edit(vp);
                assert_eq!(r_fast.is_ok(), r_stock.is_ok(), "case={case} remove_edit parity mismatch");
                assert!(r_fast.is_ok(), "case={case} remove_edit failed: {r_fast:?}");
                check_state(case, "remove_edit", false, &vars, &mut fast, &stock, &mut simulated_mem, &mut dirty_buf, &active_cns, &active_edits);
            }
        }
    }

    /// Ties are the rule in a layout, not the exception: a sibling that keeps a row tall lets a nested group's height
    /// trade one for one with its children's, and every split costs the same. The stock client shows the one its pivots
    /// reach, so the values must agree, not only the objective.
    #[test]
    fn a_layouts_ties_settle_where_the_stock_client_settles_them() {
        struct Node {
            /// x, y, w, h, margin
            v: [usize; 5],
            margin: f64,
            row: bool,
            kids: Vec<Node>,
            size: [Option<f64>; 2],
        }
        fn build(rng: &mut impl FnMut() -> u64, depth: usize, next: &mut usize) -> Node {
            let v = [*next, *next + 8, *next + 16, *next + 24, *next + 32];
            *next += 40;
            let n = if depth == 0 { 0 } else { rng() as usize % 4 };
            let mut size = [None; 2];
            for s in &mut size {
                if rng() % 5 < 2 {
                    *s = Some((20 + rng() % 12 * 10) as f64);
                }
            }
            let row = rng() % 2 == 0;
            let margin = (rng() % 3 * 4) as f64;
            Node { v, margin, row, kids: (0..n).map(|_| build(rng, depth - 1, next)).collect(), size }
        }
        type Cn = (Vec<(usize, f64)>, f64, u32, f64);
        const MEDIUM: f64 = 1000.0;
        const WEAK: f64 = 1.0;
        fn emit(n: &Node, explicit: f64, out: &mut Vec<Cn>) {
            // the margin is a pin, folded away by the fast path, and still held to zero or more
            out.push((vec![(n.v[4], 1.0)], -n.margin, OP_EQ, STRENGTH_REQUIRED));
            for k in [4, 0, 1, 2, 3] {
                out.push((vec![(n.v[k], 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED));
            }
            for (k, s) in n.size.iter().enumerate() {
                if let Some(s) = s {
                    out.push((vec![(n.v[2 + k], 1.0)], -s, OP_EQ, explicit));
                }
            }
            // main and cross axis: 0 is x/w, 1 is y/h
            let (m, c) = if n.row { (0, 1) } else { (1, 0) };
            let mut sum = vec![(n.v[2 + m], 1.0)];
            for (i, k) in n.kids.iter().enumerate() {
                // the stock client states the cross-axis place twice; the second is deduplicated
                for _ in 0..2 {
                    out.push((vec![(k.v[c], 1.0), (n.v[c], -1.0), (k.v[4], -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED));
                }
                let across = vec![(n.v[2 + c], 1.0), (k.v[2 + c], -1.0), (k.v[4], -2.0)];
                out.push((across.clone(), 0.0, OP_GE, STRENGTH_REQUIRED));
                out.push((across, 0.0, OP_EQ, MEDIUM));
                match i.checked_sub(1).map(|p| &n.kids[p]) {
                    None => {
                        out.push((vec![(k.v[m], 1.0), (n.v[m], -1.0), (k.v[4], -1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED));
                    }
                    Some(p) => {
                        out.push((
                            vec![(k.v[m], 1.0), (p.v[m], -1.0), (p.v[2 + m], -1.0), (p.v[4], -1.0), (k.v[4], -1.0)],
                            0.0,
                            OP_EQ,
                            STRENGTH_REQUIRED,
                        ));
                        if k.size[m].is_none() && p.size[m].is_none() {
                            out.push((vec![(k.v[2 + m], 1.0), (p.v[2 + m], -1.0)], 0.0, OP_EQ, WEAK));
                        }
                    }
                }
                sum.push((k.v[2 + m], -1.0));
                sum.push((k.v[4], -2.0));
            }
            if !n.kids.is_empty() {
                out.push((sum, 0.0, OP_EQ, STRENGTH_REQUIRED));
            }
            for k in &n.kids {
                emit(k, explicit, out);
            }
        }

        let mut seed: u64 = 0x0b0e_57a9_1dea_1234;
        let mut rng = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut trees, mut solved, mut off) = (0usize, 0usize, 0usize);
        let (mut folded, mut deduped) = (0, 0);
        for case in 0..if cfg!(miri) { 12 } else { 900 } {
            let mut next = 0x10000usize;
            let root = build(&mut rng, 3, &mut next);
            let mut cns: Vec<Cn> = Vec::new();
            emit(&root, [MEDIUM, 1_000_000.0, STRENGTH_REQUIRED][case % 3], &mut cns);
            trees += 1;
            let (mut fast, mut stock) = (KiwiSolver::new(), oracle::StockKiwi::new());
            for k in [2, 3] {
                fast.mark_unpinnable(root.v[k]);
                fast.add_edit_variable(root.v[k], 1_000_000.0).unwrap();
                stock.add_edit(root.v[k], 1_000_000.0).unwrap();
            }
            let mut ok = true;
            for (i, (terms, c, op, s)) in cns.iter_mut().enumerate() {
                // the engine reduces an expression through a map keyed by the variable's address
                terms.sort_by_key(|t| t.0);
                let a = fast.add_constraint(0x90_0000 + i * 8, terms, *c, *op, *s).is_ok();
                let b = stock.add_cn(0x90_0000 + i * 8, terms, *c, *op, *s).is_ok();
                assert_eq!(a, b, "case={case} cn={i}");
                if !a {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            for (k, to) in [(2, 400.0), (3, 300.0)] {
                fast.suggest_value(root.v[k], to).unwrap();
                stock.suggest(root.v[k], to).unwrap();
            }
            solved += 1;
            folded += fast.stats().folded_pins;
            deduped += fast.stats().deduped_eqs;
            if (0x10000..next).step_by(8).any(|v| (fast.value_of(v) - stock.value_of(v)).abs() > 1e-6) {
                off += 1;            }
        }
        assert!(solved * 2 > trees, "most trees can be laid out: {solved} of {trees}");
        assert!(folded > 0 && deduped > 0, "the shortcuts are taken: {folded} pins, {deduped} duplicates");
        assert_eq!(off, 0, "{off} of {solved} layouts put a widget elsewhere than the stock solver");
    }

    #[test]
    fn remove_linearly_dependent_required_eq_preserves_remaining_required_eqs() {
        // Construct a linearly-dependent triple of required equalities (not scalar multiples,
        // so DedupTable cannot collapse them):
        //   c1: x + y == 10   (dummy d1)
        //   c2: y + z == 12   (dummy d2)
        //   c3: x - z == -2   (dummy d3 = d1 - d2, basic SYM_DUMMY row!)
        // Add an edit pushing z = 0 and a slack constraint `x <= 15` (`s = 15 - x = 17 - z - d2 + d1`
        // or `x >= -10`, so `s` has a negative coeff on `d1` with non-zero ratio).
        // Removing c1 (`d1`) MUST pivot out the basic dummy row `d3` (ratio 0) rather than the
        // slack row `s`, preserving both `y + z == 12` and `x - z == -2` with zero violation.
        let mut s = KiwiSolver::new();
        let x: usize = 0x1000;
        let y: usize = 0x1008;
        let z: usize = 0x1010;
        s.add_edit_variable(z, 1000.0).unwrap();
        s.add_constraint(0x2000, &[(x, 1.0), (y, 1.0)], -10.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s.add_constraint(0x2008, &[(y, 1.0), (z, 1.0)], -12.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s.add_constraint(0x2010, &[(x, 1.0), (z, -1.0)], 2.0, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s.add_constraint(0x2018, &[(x, 1.0)], 10.0, OP_GE, STRENGTH_REQUIRED)
            .unwrap();
        s.add_constraint(0x2020, &[(x, 1.0)], -15.0, OP_LE, STRENGTH_REQUIRED)
            .unwrap();
        s.suggest_value(z, 3.0).unwrap();

        // Remove c1 (not in dedup or in dedup: test direct tableau removal with scale > 1e3 so
        // DedupTable is bypassed and `remove_tableau_tag` runs directly!).
        let mut s2 = KiwiSolver::new();
        s2.add_edit_variable(z, 1000.0).unwrap();
        s2.add_constraint(0x3000, &[(x, 1.0e4), (y, 1.0e4)], -1.0e5, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s2.add_constraint(0x3008, &[(y, 1.0e4), (z, 1.0e4)], -1.2e5, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s2.add_constraint(0x3010, &[(x, 1.0e4), (z, -1.0e4)], 2.0e4, OP_EQ, STRENGTH_REQUIRED)
            .unwrap();
        s2.add_constraint(0x3018, &[(x, 1.0)], 10.0, OP_GE, STRENGTH_REQUIRED)
            .unwrap();
        s2.add_constraint(0x3020, &[(x, 1.0)], -15.0, OP_LE, STRENGTH_REQUIRED)
            .unwrap();
        s2.suggest_value(z, 3.0).unwrap();
        s2.remove_constraint(0x3000).unwrap();

        let xv = s2.value_of(x);
        let yv = s2.value_of(y);
        let zv = s2.value_of(z);
        assert!(((yv + zv) - 12.0).abs() < 1e-6, "y+z != 12: y={yv} z={zv}");
        assert!(((xv - zv) + 2.0).abs() < 1e-6, "x-z != -2: x={xv} z={zv}");
        assert!(xv >= -10.0 - 1e-6 && xv <= 15.0 + 1e-6, "x out of bounds: {xv}");
    }

    #[test]
    fn phase1_small_residual_no_premature_exit() {
        // Without the Phase-I early-exit fix, `1e-5 * x - 1e-5 * y == 5e-9` starts with
        // artificial constant `5e-9 < NEAR_ZERO_EPS`, exits Phase-I early, and solving out
        // the artificial variable divides by `1e-5`, amplifying `5e-9` into `-5e-4` (primal infeasible).
        let mut s = KiwiSolver::new();
        let x: usize = 0x1000;
        let y: usize = 0x1008;
        s.add_constraint(0x2000, &[(x, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(0x2008, &[(y, 1.0)], 0.0, OP_GE, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(0x2010, &[(x, 1.0)], -10.0, OP_LE, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(
            0x2018,
            &[(x, 1.0e-5), (y, -1.0e-5)],
            -5.0e-9,
            OP_EQ,
            STRENGTH_REQUIRED,
        )
        .unwrap();
        // Add an edit pushing y down to 0 so x must cleanly satisfy x - y == 5e-4 with x >= 0, y >= 0.
        s.add_edit_variable(y, 1000.0).unwrap();
        s.suggest_value(y, 0.0).unwrap();
        let xv = s.value_of(x);
        let yv = s.value_of(y);
        assert!(xv >= -1e-7 && xv <= 10.0 + 1e-7, "x out of bounds: {xv}");
        assert!(yv >= -1e-7, "y negative (primal infeasible): {yv}");
        assert!(((xv - yv) - 5.0e-4).abs() < 1e-7, "x-y residual drifted: xv={xv} yv={yv}");
    }

    #[test]
    fn dedup_scale_guard_and_nan_safety() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x1000;
        let y: usize = 0x1008;

        // Large leading coefficient: dividing `5e-7` by `1e6` would yield `5e-13 < DEDUP_EPS`,
        // falsely collapsing a contradictory equality if the [1e-3, 1e3] scale guard were absent.
        s.add_constraint(
            0x2000,
            &[(x, 1.0e6), (y, 1.0)],
            0.0,
            OP_EQ,
            STRENGTH_REQUIRED,
        )
        .unwrap();
        assert_eq!(
            s.add_constraint(
                0x2008,
                &[(x, 1.0e6), (y, 1.0)],
                5.0e-7,
                OP_EQ,
                STRENGTH_REQUIRED,
            ),
            Err(SolveError::UnsatisfiableConstraint)
        );

        // Overflowing normalized term `1e306 / 1e-3 = inf` must NEVER enter DedupTable, produce
        // `inf - inf = NaN` false dedup hits, or poison the simplex tableau via `solve_for`.
        let mut s2 = KiwiSolver::new();
        let a: usize = 0x1100;
        let b: usize = 0x1108;
        assert_eq!(
            s2.add_constraint(
                0x2100,
                &[(a, 1.0e-3), (b, 1.0e306)],
                0.0,
                OP_EQ,
                STRENGTH_REQUIRED,
            ),
            Err(SolveError::InvalidInput)
        );
        assert_eq!(s2.stats().deduped_eqs, 0);

        // Well-scaled equivalent equality MUST still deduplicate cleanly.
        let mut s3 = KiwiSolver::new();
        s3.add_constraint(0x2200, &[(x, 2.0), (y, -4.0)], -6.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        s3.add_constraint(0x2208, &[(y, 12.0), (x, -6.0)], 18.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        assert_eq!(s3.stats().deduped_eqs, 1);
    }

    #[test]
    fn suggest_value_delta_overflow_and_replay_atomicity() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x1000;
        s.add_edit_variable(x, 1000.0).unwrap();
        s.suggest_value(x, -1.0e308).unwrap();

        let mut sugs = Vec::new();
        s.collect_active_suggestions(&mut sugs);
        assert_eq!(sugs, vec![(x, -1.0e308)]);

        // `value - prev_const = +1e308 - (-1e308) = +inf` must fail BEFORE mutating e.constant!
        assert_eq!(s.suggest_value(x, 1.0e308), Err(SolveError::InvalidInput));
        assert_eq!(s.suggest_value(x, f64::NAN), Err(SolveError::InvalidInput));
        assert_eq!(s.suggest_value(x, f64::INFINITY), Err(SolveError::InvalidInput));

        s.collect_active_suggestions(&mut sugs);
        assert_eq!(sugs, vec![(x, -1.0e308)]);
        assert_eq!(s.recorded_edits(), &[(x, 1000.0)]);

        // Failed unknown removals leave replay logs untouched.
        assert_eq!(s.remove_edit_variable(0x9998), Err(SolveError::UnknownEditVariable));
        assert_eq!(s.remove_constraint(0x9998), Err(SolveError::UnknownConstraint));
        assert_eq!(s.recorded_edits(), &[(x, 1000.0)]);
    }

    #[test]
    fn pin_chain_folding_and_failed_constraint_does_not_poison_pin_referenced() {
        // Pin chain: a == 2, a + b == 5 -> b == 3, b + c == 10 -> c == 7.
        let mut s = KiwiSolver::new();
        let a: usize = 0x1000;
        let b: usize = 0x1008;
        let c: usize = 0x1010;
        s.add_constraint(0x2000, &[(a, 1.0)], -2.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(0x2008, &[(a, 1.0), (b, 1.0)], -5.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(0x2010, &[(b, 1.0), (c, 1.0)], -10.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        assert!(approx(s.value_of(a), 2.0));
        assert!(approx(s.value_of(b), 3.0));
        assert!(approx(s.value_of(c), 7.0));
        assert_eq!(s.stats().folded_pins, 3);

        // Failed constraints referencing a pinned var MUST NOT set pin.referenced = true!
        let mut s2 = KiwiSolver::new();
        let p: usize = 0x3000;
        let x: usize = 0x3008;
        s2.add_constraint(0x4000, &[(p, 1.0)], -10.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        s2.add_constraint(0x4008, &[(x, 1.0)], -100.0, OP_GE, STRENGTH_REQUIRED).unwrap();

        // 1. Constant-only contradiction referencing p
        assert_eq!(
            s2.add_constraint(0x4010, &[(p, 1.0)], -20.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        // 2. Simplex contradiction referencing p: p + x == 50 requires x == 40, contradicting x >= 100
        assert_eq!(
            s2.add_constraint(0x4018, &[(p, 1.0), (x, 1.0)], -50.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        // 3. Invalid NaN constraint referencing p
        assert_eq!(
            s2.add_constraint(0x4020, &[(p, 1.0), (x, f64::NAN)], 0.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::InvalidInput)
        );

        // Drain before removing pin; then removing pin MUST return Ok(()) (NOT NeedsRebuild!)
        // and dirty_vars MUST report (p, 0.0).
        let mut dirty = Vec::new();
        s2.drain_dirty_values(&mut dirty);
        assert_eq!(s2.remove_constraint(0x4000), Ok(()));
        assert!(approx(s2.value_of(p), 0.0));
        s2.drain_dirty_values(&mut dirty);
        assert_eq!(dirty, vec![(p, 0.0)]);
    }

    #[test]
    fn ptr_map_500_key_tombstone_storm_vs_btreemap() {
        use alloc::collections::BTreeMap;

        let mut map = PtrMap::new();
        let mut oracle: BTreeMap<usize, u32> = BTreeMap::new();
        assert!(map.is_empty());
        assert_eq!(map.get(PTR_EMPTY_KEY), None);
        assert_eq!(map.get(PTR_TOMB_KEY), None);
        assert_eq!(map.remove(PTR_EMPTY_KEY), None);
        assert_eq!(map.remove(PTR_TOMB_KEY), None);

        let mut seed: u64 = 0xdead_beef_9876_5432;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        let keys: Vec<usize> = (1..=500usize).map(|i| i * 16).collect();

        #[cfg(miri)]
        const OPS: usize = 800;
        #[cfg(not(miri))]
        const OPS: usize = 4000;

        for step in 0..OPS {
            let k = keys[next_u64() as usize % keys.len()];
            match next_u64() % 10 {
                0..=4 => {
                    let v = (step as u32).wrapping_mul(37);
                    assert_eq!(map.insert(k, v), oracle.insert(k, v));
                }
                5..=7 => {
                    assert_eq!(map.remove(k), oracle.remove(&k));
                }
                8 => {
                    assert_eq!(map.get(k), oracle.get(&k).copied());
                }
                _ => {
                    if step % 300 == 0 {
                        map.clear();
                        oracle.clear();
                    } else {
                        assert_eq!(map.get(k), oracle.get(&k).copied());
                    }
                }
            }
            assert_eq!(map.len(), oracle.len());
            assert_eq!(map.is_empty(), oracle.is_empty());
        }
        // Exhaustive final verification against oracle across all 500 keys + absent keys
        for &k in &keys {
            assert_eq!(map.get(k), oracle.get(&k).copied());
        }
        assert_eq!(map.get(0x9999_9998), None);
        assert_eq!(map.get(PTR_EMPTY_KEY), None);
        assert_eq!(map.get(PTR_TOMB_KEY), None);
    }

    #[test]
    fn dirty_tracker_and_solver_gen_wraparound_at_u32_max() {
        // 1. Direct VerifiedDirtyTracker u32::MAX wraparound + deduplication test
        let mut dt = VerifiedDirtyTracker::new();
        for _ in 0..8 {
            dt.push_slot();
        }
        dt.dirty_gen = u32::MAX - 1;
        dt.mark(3);
        dt.mark(3);
        dt.mark(7);
        assert_eq!(dt.dirty_vars, vec![3, 7]);
        dt.finish_drain();
        assert_eq!(dt.dirty_gen, u32::MAX);
        assert!(dt.dirty_vars.is_empty());

        dt.mark(1);
        dt.mark(3);
        dt.mark(1);
        assert_eq!(dt.dirty_vars, vec![1, 3]);
        dt.finish_drain();
        // Wrapped from u32::MAX -> 1 and cleared dirty_mark!
        assert_eq!(dt.dirty_gen, 1);
        assert!(dt.dirty_mark.iter().all(|&m| m == 0));

        dt.mark(1);
        dt.mark(3);
        assert_eq!(dt.dirty_vars, vec![1, 3]);

        // 2. Live KiwiSolver wraparound of both dirty_gen and visit_gen at u32::MAX
        let mut s = KiwiSolver::new();
        let x: usize = 0x1000;
        let y: usize = 0x1008;
        s.add_edit_variable(x, 1_000_000.0).unwrap();
        s.add_constraint(0x2000, &[(y, 1.0), (x, -2.0)], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        s.suggest_value(x, 5.0).unwrap();

        let mut dirty = Vec::new();
        s.drain_dirty_values(&mut dirty);
        s.set_gens_for_test(u32::MAX, u32::MAX);

        s.suggest_value(x, 12.0).unwrap();
        s.drain_dirty_values(&mut dirty);
        assert!(dirty.iter().any(|&(vp, v)| vp == x && approx(v, 12.0)));
        assert!(dirty.iter().any(|&(vp, v)| vp == y && approx(v, 24.0)));

        // Post-wraparound suggest + drain must STILL report both variables cleanly
        s.suggest_value(x, 20.0).unwrap();
        s.drain_dirty_values(&mut dirty);
        assert!(dirty.iter().any(|&(vp, v)| vp == x && approx(v, 20.0)));
        assert!(dirty.iter().any(|&(vp, v)| vp == y && approx(v, 40.0)));
    }

    #[test]
    fn decide_ownership_exhaustive_512_cases() {
        let ticks = [0u64, 1u64, 2u64, RUST_ID_TICK_SENTINEL];
        let mut count = 0usize;
        for bits in 0u8..128u8 {
            let is_nui = (bits & 1) != 0;
            let solve_en = (bits & 2) != 0;
            let has_rust = (bits & 4) != 0;
            let in_bypass = (bits & 8) != 0;
            let is_add_edit = (bits & 16) != 0;
            let cns_empty = (bits & 32) != 0;
            let edits_empty = (bits & 64) != 0;
            for &tick in &ticks {
                count += 1;
                let got = decide_ownership(
                    is_nui,
                    solve_en,
                    has_rust,
                    in_bypass,
                    is_add_edit,
                    cns_empty,
                    edits_empty,
                    tick,
                );
                assert!(got == OWN_ADOPT_FRESH || got == OWN_USE_RUST || got == OWN_PASS_STOCK);
                // The knob is honoured from the next reset on: off never adopts.
                if !solve_en {
                    assert_ne!(got, OWN_ADOPT_FRESH);
                }
                // Critical safety invariant: reset solver (id_tick == 1) NEVER returns OWN_USE_RUST
                if has_rust && tick == 1 {
                    assert_ne!(got, OWN_USE_RUST);
                }
                // Independent oracle matching biconditional specification
                let expected = if !is_nui {
                    OWN_PASS_STOCK
                } else if has_rust && tick == RUST_ID_TICK_SENTINEL {
                    // The knob never evicts a live Rust-owned solver.
                    OWN_USE_RUST
                } else if solve_en && (!in_bypass || is_add_edit) && cns_empty && edits_empty && tick == 1 {
                    OWN_ADOPT_FRESH
                } else {
                    OWN_PASS_STOCK
                };
                assert_eq!(got, expected, "bits={bits:#x} tick={tick:#x}");
            }
        }
        assert_eq!(count, 512);
    }

    #[test]
    fn removed_constraint_pointer_is_forgotten_for_every_kind() {
        // A ConstraintData freed after removeConstraint may be reallocated at the same address;
        // the new constraint must not be reported as a duplicate of the removed one.
        let (x, y) = (0x1000usize, 0x2000usize);
        let cases: [(&[(usize, f64)], f64, u32, f64); 3] = [
            (&[], 0.0, OP_EQ, STRENGTH_REQUIRED),              // ConstOnly
            (&[(y, 1.0)], -5.0, OP_EQ, STRENGTH_REQUIRED),     // Pinned (unreferenced)
            (&[(x, 1.0), (y, -1.0)], 0.0, OP_GE, STRENGTH_REQUIRED), // Tableau
        ];
        for (terms, constant, op, strength) in cases {
            let mut s = KiwiSolver::new();
            s.add_edit_variable(x, 1000.0).unwrap();
            let cn = 0xC0DE_0000usize;
            s.add_constraint(cn, terms, constant, op, strength).unwrap();
            assert_eq!(
                s.add_constraint(cn, terms, constant, op, strength),
                Err(SolveError::DuplicateConstraint)
            );
            s.remove_constraint(cn).unwrap();
            assert!(!s.recorded_cns().contains(&cn));
            assert_eq!(s.remove_constraint(cn), Err(SolveError::UnknownConstraint));
            // Same address, different constraint.
            s.add_constraint(cn, &[(x, 1.0)], -3.0, OP_GE, STRENGTH_REQUIRED).unwrap();
            assert_eq!(s.recorded_cns().iter().filter(|&&p| p == cn).count(), 1);
            s.remove_constraint(cn).unwrap();
        }
    }

    #[test]
    fn verified_primitives_boundary_tests() {
        // parse_term_count
        assert_eq!(parse_term_count(0, 0, 16, 100), Some(0));
        assert_eq!(parse_term_count(0, 16, 16, 100), None); // NULL ptr with non-zero end
        assert_eq!(parse_term_count(0x100, 0x100, 0, 100), None); // zero stride
        assert_eq!(parse_term_count(0x200, 0x100, 16, 100), None); // inverted bounds
        assert_eq!(parse_term_count(0x100, 0x108, 16, 100), None); // misaligned
        assert_eq!(parse_term_count(0x100, 0x100 + 16 * 100, 16, 100), Some(100));
        assert_eq!(parse_term_count(0x100, 0x100 + 16 * 101, 16, 100), None);
        assert_eq!(parse_term_count(usize::MAX - 15, usize::MAX, 16, 100), None);

        // binary_search_row_id
        assert_eq!(binary_search_row_id(&[], 1), None);
        assert_eq!(binary_search_row_id(&[42], 42), Some(0));
        assert_eq!(binary_search_row_id(&[42], 41), None);
        let ids = [1u64, 5, 5, 10, 99, u64::MAX];
        assert_eq!(binary_search_row_id(&ids, 0), None);
        assert_eq!(binary_search_row_id(&ids, 1), Some(0));
        assert_eq!(binary_search_row_id(&ids, 5), Some(1));
        assert_eq!(binary_search_row_id(&ids, 6), None);
        assert_eq!(binary_search_row_id(&ids, u64::MAX), Some(5));

        // compact_live_col_rows
        let mut items = vec![10u32, 20, 30, 40, 50];
        let keep = [false, true, false, true, true];
        let w = compact_live_col_rows(&mut items, &keep);
        assert_eq!(&items[..w], &[20, 40, 50]);
        let mut empty: Vec<u32> = Vec::new();
        assert_eq!(compact_live_col_rows(&mut empty, &[]), 0);

        // first_pivotable_sym
        let syms = [10u32, 20, 30, 40, 50];
        let kinds = [SYM_EXTERNAL, SYM_DUMMY, SYM_SLACK, SYM_ERROR, SYM_SLACK];
        assert_eq!(first_pivotable_sym(&syms, &kinds), 30);
        assert_eq!(first_pivotable_sym(&[1, 2], &[SYM_EXTERNAL, SYM_DUMMY]), INVALID_SYM);

        // next_pow2_cap minimality & clamp
        for &n in &[0usize, 1, 15, 16, 17, 31, 32, 33, 65535, 65536, 65537, MAX_HASH_CAP - 1, MAX_HASH_CAP, MAX_HASH_CAP + 1, usize::MAX] {
            let r = next_pow2_cap(n);
            assert!(r >= 16 && r <= MAX_HASH_CAP && (r & (r - 1)) == 0);
            if n <= MAX_HASH_CAP {
                assert!(r >= n);
            } else {
                assert_eq!(r, MAX_HASH_CAP);
            }
            if r > 16 {
                assert!((r >> 1) < n, "not minimal: n={n} r={r}");
            }
        }
    }

    #[test]
    fn adversarial_inputs_nan_inf_null_and_tombstone_reuse() {
        let mut s = KiwiSolver::new();
        let x: usize = 0x100;
        // Null / tombstone / NaN / Inf never panic and return InvalidInput
        assert_eq!(s.add_edit_variable(0, 100.0), Err(SolveError::InvalidInput));
        assert_eq!(s.add_edit_variable(usize::MAX, 100.0), Err(SolveError::InvalidInput));
        assert_eq!(s.add_edit_variable(x, f64::NAN), Err(SolveError::InvalidInput));
        assert_eq!(s.add_edit_variable(x, f64::INFINITY), Err(SolveError::InvalidInput));
        assert_eq!(
            s.add_constraint(0, &[(x, 1.0)], 0.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::InvalidInput)
        );
        assert_eq!(
            s.add_constraint(0x200, &[(x, f64::NAN)], 0.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::InvalidInput)
        );
        assert_eq!(
            s.add_constraint(0x200, &[(x, 1.0)], f64::NEG_INFINITY, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::InvalidInput)
        );
        assert_eq!(
            s.add_constraint(0x200, &[(x, 1.0)], 0.0, 99, STRENGTH_REQUIRED),
            Err(SolveError::InvalidInput)
        );
        // Constant-only required constraints
        s.add_constraint(0x200, &[], 0.0, OP_EQ, STRENGTH_REQUIRED).unwrap();
        assert_eq!(
            s.add_constraint(0x208, &[], 1.0, OP_EQ, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        assert_eq!(
            s.add_constraint(0x210, &[], 1.0, OP_LE, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        assert_eq!(
            s.add_constraint(0x218, &[], -1.0, OP_GE, STRENGTH_REQUIRED),
            Err(SolveError::UnsatisfiableConstraint)
        );
        s.add_constraint(0x220, &[], -5.0, OP_LE, STRENGTH_REQUIRED).unwrap();
        s.add_constraint(0x228, &[], 5.0, OP_GE, STRENGTH_REQUIRED).unwrap();

        // Repeated add/remove of same cn_ptr exercises PtrMap tombstone handling + rehash
        for iter in 0..200usize {
            let cn = 0x3000 + (iter % 16) * 8;
            let val = (iter as f64) * 0.5;
            s.add_constraint(cn, &[(x, 1.0)], -val, OP_EQ, 100.0).unwrap();
            assert!(approx(s.value_of(x), val));
            s.remove_constraint(cn).unwrap();
        }
        assert!(approx(s.value_of(x), 0.0));

        // Reset leaves clean reusable solver
        s.reset();
        s.add_edit_variable(x, 1000.0).unwrap();
        s.suggest_value(x, 77.0).unwrap();
        assert!(approx(s.value_of(x), 77.0));
    }
}
