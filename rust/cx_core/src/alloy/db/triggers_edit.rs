//! Verus-verified `DbTriggers` registry, `EditSelect` bounds/word/state-machine logic,
//! and NaN-safe Moller-Trumbore segment-vs-mesh math
//! (`managed/Alloy/Db/DbTriggers.cs`, `managed/Alloy/Db/EditSelect.cs`).

extern crate alloc;

use alloc::vec::Vec;

use crate::math::abs_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::TRIGGER_MAX_SLOTS;
use super::types::{
    EditLineCol, EditSelectState, EditSelectionRange, EditWordSpan, TriggerHitF32,
    ENGINE_BACKSPACE_LINUX, SAFE_MAX_POW2_I32, TRIGGER_SURFACE_BIT, VK_BACKSPACE_WIN,
};

/// Bounded trigger polygon registry (`DbTriggers`) with distinct non-null keys,
/// validated multiple-of-3 vertex counts, and monotonic version tracking.
#[derive(Clone, Debug)]
pub struct TriggerRegistry {
    pub ptrs: Vec<usize>,
    pub tri_verts: Vec<i32>,
    pub highlighted: Vec<bool>,
    pub cap: usize,
    pub version: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTriggerRegistry(TriggerRegistry);

    pub open spec fn spec_is_space_byte(b: u8) -> bool {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
    }

    pub open spec fn trigger_reg_wf(r: &TriggerRegistry) -> bool {
        r.cap <= TRIGGER_MAX_SLOTS
            && r.ptrs@.len() <= r.cap as int
            && r.tri_verts@.len() == r.ptrs@.len()
            && r.highlighted@.len() == r.ptrs@.len()
            && (forall|i: int| 0 <= i < r.ptrs@.len() ==>
                (#[trigger] r.ptrs@[i]) != 0usize
                    && r.tri_verts@[i] >= 0i32
                    && r.tri_verts@[i] % 3i32 == 0i32)
            && (forall|a: int, b: int| 0 <= a < b < r.ptrs@.len() ==>
                (#[trigger] r.ptrs@[a]) != (#[trigger] r.ptrs@[b]))
    }

    pub proof fn lemma_trigger_reg_wf_push(
        old_r: &TriggerRegistry,
        new_r: &TriggerRegistry,
        ptr: usize,
        tv: i32,
        hl: bool,
    )
        requires
            trigger_reg_wf(old_r),
            new_r.cap == old_r.cap,
            old_r.ptrs@.len() < old_r.cap as int,
            ptr != 0usize,
            tv >= 0i32 && tv % 3i32 == 0i32,
            forall|k: int| 0 <= k < old_r.ptrs@.len() ==> old_r.ptrs@[k] != ptr,
            new_r.ptrs@ == old_r.ptrs@.push(ptr),
            new_r.tri_verts@ == old_r.tri_verts@.push(tv),
            new_r.highlighted@ == old_r.highlighted@.push(hl),
        ensures
            trigger_reg_wf(new_r),
    {
        let n = old_r.ptrs@.len();
        assert forall|i: int| 0 <= i < new_r.ptrs@.len() implies
            (#[trigger] new_r.ptrs@[i]) != 0usize
                && new_r.tri_verts@[i] >= 0i32
                && new_r.tri_verts@[i] % 3i32 == 0i32
        by {
            if i < n {
                assert(new_r.ptrs@[i] == old_r.ptrs@[i]);
                assert(new_r.tri_verts@[i] == old_r.tri_verts@[i]);
            } else {
                assert(i == n);
                assert(new_r.ptrs@[i] == ptr);
                assert(new_r.tri_verts@[i] == tv);
            }
        };
        assert forall|a: int, b: int| 0 <= a < b < new_r.ptrs@.len() implies
            (#[trigger] new_r.ptrs@[a]) != (#[trigger] new_r.ptrs@[b])
        by {
            if b < n {
                assert(new_r.ptrs@[a] == old_r.ptrs@[a]);
                assert(new_r.ptrs@[b] == old_r.ptrs@[b]);
            } else {
                assert(b == n);
                assert(new_r.ptrs@[a] == old_r.ptrs@[a]);
                assert(new_r.ptrs@[b] == ptr);
                assert(old_r.ptrs@[a] != ptr);
            }
        };
    }

    pub proof fn lemma_trigger_reg_wf_remove(
        old_r: &TriggerRegistry,
        new_r: &TriggerRegistry,
        idx: int,
    )
        requires
            trigger_reg_wf(old_r),
            new_r.cap == old_r.cap,
            0 <= idx < old_r.ptrs@.len(),
            new_r.ptrs@.len() == old_r.ptrs@.len() - 1,
            new_r.tri_verts@.len() == new_r.ptrs@.len(),
            new_r.highlighted@.len() == new_r.ptrs@.len(),
            forall|i: int| 0 <= i < new_r.ptrs@.len() ==> {
                let src: int = if idx < new_r.ptrs@.len() as int && i == idx { new_r.ptrs@.len() as int } else { i };
                (#[trigger] new_r.ptrs@[i]) == old_r.ptrs@[src]
                    && new_r.tri_verts@[i] == old_r.tri_verts@[src]
            },
        ensures
            trigger_reg_wf(new_r),
    {
        let last: int = new_r.ptrs@.len() as int;
        assert forall|i: int| 0 <= i < last implies
            (#[trigger] new_r.ptrs@[i]) != 0usize
                && new_r.tri_verts@[i] >= 0i32
                && new_r.tri_verts@[i] % 3i32 == 0i32
        by {
            let src = if idx < last && i == idx { last } else { i };
            assert(0 <= src < old_r.ptrs@.len());
            assert(new_r.ptrs@[i] == old_r.ptrs@[src]);
            assert(new_r.tri_verts@[i] == old_r.tri_verts@[src]);
            assert(old_r.ptrs@[src] != 0usize);
        };
        assert forall|a: int, b: int| 0 <= a < b < last implies
            (#[trigger] new_r.ptrs@[a]) != (#[trigger] new_r.ptrs@[b])
        by {
            let oa = if idx < last && a == idx { last } else { a };
            let ob = if idx < last && b == idx { last } else { b };
            assert(oa != ob);
            assert(0 <= oa < old_r.ptrs@.len());
            assert(0 <= ob < old_r.ptrs@.len());
            assert(new_r.ptrs@[a] == old_r.ptrs@[oa]);
            assert(new_r.ptrs@[b] == old_r.ptrs@[ob]);
            if oa < ob {
                assert(old_r.ptrs@[oa] != old_r.ptrs@[ob]);
            } else {
                assert(old_r.ptrs@[ob] != old_r.ptrs@[oa]);
            }
        };
    }
}

// ===========================================================================
// 1. DbTriggers & EditSelect (Verus-verified)
// ===========================================================================

/// Normalize raw engine `TriVerts` to a safe non-negative multiple of 3.
/// Fixes C# `DbTriggers.Add` crashing with `OverflowException` on negative `trig.TriVerts`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        r % 3 == 0,
        raw_verts <= 0 ==> r == 0,
        raw_verts > 0 ==> r <= raw_verts && raw_verts - r < 3,
))]
pub const fn trigger_tri_vert_count(raw_verts: i32) -> i32 {
    if raw_verts <= 0 {
        0
    } else {
        (raw_verts / 3) * 3
    }
}

/// Whether a raycast `surface_mask` admits `HitTest.TriggerSurface` (bit 30).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((surface_mask & TRIGGER_SURFACE_BIT) != 0u64),
))]
pub const fn trigger_surface_admits(surface_mask: u64) -> bool {
    (surface_mask & TRIGGER_SURFACE_BIT) != 0u64
}

/// Allocate the next monotonic negative synthetic trigger pointer (`DbTriggers.AddForCheck`).
/// Fixes C# `-1 - _live.Count` pointer collisions after trigger removals.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        *old(counter) > i64::MIN,
    ensures
        *final(counter) == *old(counter) - 1,
        r == *final(counter),
        *old(counter) <= 0 ==> r < 0,
))]
pub fn trigger_next_synthetic_id(counter: &mut i64) -> i64 {
    *counter -= 1;
    *counter
}

/// Construct an empty bounded trigger registry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cap <= TRIGGER_MAX_SLOTS,
    ensures
        trigger_reg_wf(&r),
        r.cap == cap,
        r.ptrs@.len() == 0,
        r.version == 0,
))]
pub fn new_trigger_registry(cap: usize) -> TriggerRegistry {
    TriggerRegistry {
        ptrs: Vec::new(),
        tri_verts: Vec::new(),
        highlighted: Vec::new(),
        cap,
        version: 0,
    }
}

impl TriggerRegistry {
    /// Construct an empty bounded trigger registry.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        new_trigger_registry(cap)
    }

    /// Find `ptr` in the registry, returning its index or `self.ptrs.len()` if absent.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
        requires
            trigger_reg_wf(self),
        ensures
            idx <= self.ptrs@.len(),
            idx < self.ptrs@.len() ==> self.ptrs@[idx as int] == ptr,
            idx == self.ptrs@.len() ==> forall|k: int| 0 <= k < self.ptrs@.len() ==> self.ptrs@[k] != ptr,
    ))]
    pub fn find(&self, ptr: usize) -> usize {
        let n = self.ptrs.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.ptrs@.len(),
                    forall|k: int| 0 <= k < i as int ==> self.ptrs@[k] != ptr,
                ]);
                verus_builtin::decreases(n - i);
            });
            if self.ptrs[i] == ptr {
                return i;
            }
            i += 1;
        }
        n
    }

    /// Insert or update a trigger entry (`ptr != 0`), normalizing `raw_verts` to a safe multiple of 3.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            ptr == 0 ==> !ok && final(self).ptrs@ == old(self).ptrs@,
            ok ==> exists|k: int| 0 <= k < final(self).ptrs@.len() && final(self).ptrs@[k] == ptr,
    ))]
    pub fn upsert(&mut self, ptr: usize, raw_verts: i32, highlight: bool) -> bool {
        if ptr == 0 {
            return false;
        }
        let tv = trigger_tri_vert_count(raw_verts);
        let idx = self.find(ptr);
        if idx < self.ptrs.len() {
            self.tri_verts[idx] = tv;
            self.highlighted[idx] = highlight;
            self.version = self.version.wrapping_add(1);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.ptrs@ == old(self).ptrs@);
                assert(self.ptrs@[idx as int] == ptr);
                assert forall|i: int| 0 <= i < self.ptrs@.len() implies
                    self.ptrs@[i] != 0usize
                        && self.tri_verts@[i] >= 0i32
                        && self.tri_verts@[i] % 3i32 == 0i32
                by {
                    if i == idx as int {
                        assert(self.tri_verts@[i] == tv);
                    } else {
                        assert(self.tri_verts@[i] == old(self).tri_verts@[i]);
                    }
                };
            }
            return true;
        }
        if self.ptrs.len() >= self.cap {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        let new_idx = self.ptrs.len();
        self.ptrs.push(ptr);
        self.tri_verts.push(tv);
        self.highlighted.push(highlight);
        self.version = self.version.wrapping_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.ptrs@[new_idx as int] == ptr);
            lemma_trigger_reg_wf_push(old(self), self, ptr, tv, highlight);
        }
        true
    }

    /// Remove a trigger by pointer (O(1) swap-remove), preserving distinctness and version monotonicity.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            removed ==> final(self).ptrs@.len() + 1 == old(self).ptrs@.len(),
            !removed ==> final(self).ptrs@ == old(self).ptrs@,
            forall|k: int| 0 <= k < final(self).ptrs@.len() ==> final(self).ptrs@[k] != ptr,
    ))]
    pub fn remove(&mut self, ptr: usize) -> bool {
        let n = self.ptrs.len();
        let idx = self.find(ptr);
        if idx == n {
            return false;
        }
        let last = n - 1;
        if idx < last {
            let moved_ptr = self.ptrs[last];
            let moved_tv = self.tri_verts[last];
            let moved_hl = self.highlighted[last];
            self.ptrs[idx] = moved_ptr;
            self.tri_verts[idx] = moved_tv;
            self.highlighted[idx] = moved_hl;
        }
        let _ = self.ptrs.pop();
        let _ = self.tri_verts.pop();
        let _ = self.highlighted.pop();
        self.version = self.version.wrapping_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|i: int| 0 <= i < self.ptrs@.len() implies {
                let src: int = if (idx as int) < self.ptrs@.len() as int && i == idx as int { self.ptrs@.len() as int } else { i };
                (#[trigger] self.ptrs@[i]) == old(self).ptrs@[src]
                    && self.tri_verts@[i] == old(self).tri_verts@[src]
            } by {
                if idx < last && i == idx as int {
                    assert(self.ptrs@[i] == old(self).ptrs@[last as int]);
                    assert(self.tri_verts@[i] == old(self).tri_verts@[last as int]);
                } else {
                    assert(self.ptrs@[i] == old(self).ptrs@[i]);
                    assert(self.tri_verts@[i] == old(self).tri_verts@[i]);
                }
            };
            lemma_trigger_reg_wf_remove(old(self), self, idx as int);
            assert forall|k: int| 0 <= k < self.ptrs@.len() implies self.ptrs@[k] != ptr by {
                let src = if idx < last && k == idx as int { last as int } else { k };
                assert(src != idx as int);
                assert(self.ptrs@[k] == old(self).ptrs@[src]);
                assert(old(self).ptrs@[idx as int] == ptr);
                if src < idx as int {
                    assert(old(self).ptrs@[src] != old(self).ptrs@[idx as int]);
                } else {
                    assert(old(self).ptrs@[idx as int] != old(self).ptrs@[src]);
                }
            };
        }
        true
    }

    /// Toggle highlight state on a tracked trigger.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(found =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).ptrs@ == old(self).ptrs@,
            found ==> exists|k: int| 0 <= k < final(self).ptrs@.len()
                && final(self).ptrs@[k] == ptr
                && final(self).highlighted@[k] == enabled,
    ))]
    pub fn set_highlight(&mut self, ptr: usize, enabled: bool) -> bool {
        let idx = self.find(ptr);
        if idx == self.ptrs.len() {
            return false;
        }
        self.highlighted[idx] = enabled;
        self.version = self.version.wrapping_add(1);
        true
    }

    /// Clear all triggers on area/scene reset, bumping `version`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).ptrs@.len() == 0,
    ))]
    pub fn clear(&mut self) {
        self.ptrs = Vec::new();
        self.tri_verts = Vec::new();
        self.highlighted = Vec::new();
        self.version = self.version.wrapping_add(1);
    }
}

/// Platform backspace key code (`EditSelect.BackspaceKey`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        is_windows ==> k == VK_BACKSPACE_WIN,
        !is_windows ==> k == ENGINE_BACKSPACE_LINUX,
))]
pub const fn edit_backspace_key(is_windows: bool) -> i32 {
    if is_windows {
        VK_BACKSPACE_WIN
    } else {
        ENGINE_BACKSPACE_LINUX
    }
}

/// Clear a collapsed selection anchor (`EditSelect.ClearCollapsedAnchor`).
/// Clamps `anchor` against `max(total, 0)` before comparing to `caret`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        anchor < 0 ==> r == anchor,
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if anchor > t { t } else { anchor };
            anchor >= 0 && eff == caret ==> r == -1
        }),
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if anchor > t { t } else { anchor };
            anchor >= 0 && eff != caret ==> r == anchor
        }),
))]
pub const fn edit_clear_collapsed_anchor(anchor: i32, caret: i32, total: i32) -> i32 {
    if anchor < 0 {
        return anchor;
    }
    let t = if total > 0 { total } else { 0 };
    let eff = if anchor > t { t } else { anchor };
    if eff == caret { -1 } else { anchor }
}

/// Compute ordered selection range `[lo, hi)` clamped into `[0, max(total, 0)]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.has_sel == 0 || r.has_sel == 1,
        r.has_sel == 1 ==> 0 <= r.lo && r.lo < r.hi && r.hi <= total,
        r.has_sel == 0 ==> r.lo == 0 && r.hi == 0,
))]
pub const fn edit_selection_range(anchor: i32, caret: i32, total: i32) -> EditSelectionRange {
    if total <= 0 || anchor < 0 {
        return EditSelectionRange {
            has_sel: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: 0,
            hi: 0,
        };
    }
    let a = if anchor > total { total } else { anchor };
    let c = if caret < 0 {
        0
    } else if caret > total {
        total
    } else {
        caret
    };
    if a == c {
        EditSelectionRange {
            has_sel: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: 0,
            hi: 0,
        }
    } else if a < c {
        EditSelectionRange {
            has_sel: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: a,
            hi: c,
        }
    } else {
        EditSelectionRange {
            has_sel: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: c,
            hi: a,
        }
    }
}

/// Saturating sum of line byte lengths (`EditSelect.Total`), fixing unchecked `int` overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        total >= 0,
))]
pub fn edit_total_bytes(line_lens: &[i32]) -> i32 {
    let n = line_lens.len();
    let mut i: usize = 0;
    let mut sum: i32 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == line_lens.len(),
                sum >= 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        let len = line_lens[i];
        if len > 0 {
            if sum > i32::MAX - len {
                sum = i32::MAX;
            } else {
                sum += len;
            }
        }
        i += 1;
    }
    sum
}

/// Convert `(caret_line, caret_col)` into a joined byte offset (`EditSelect.CaretAt`).
/// Fixes C# negative `caret_line` indexing crash (`d.Lines[line]`) and sum overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pos =>
    ensures
        pos >= 0,
))]
pub fn edit_caret_at(line_lens: &[i32], caret_line: i32, caret_col: i32) -> i32 {
    let n = line_lens.len();
    let line_clamped: usize = if caret_line <= 0 {
        0
    } else if (caret_line as usize) >= n {
        n
    } else {
        caret_line as usize
    };
    let mut pos: i32 = 0;
    let mut i: usize = 0;
    while i < line_clamped {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= line_clamped,
                line_clamped <= n,
                n == line_lens.len(),
                pos >= 0,
            ]);
            verus_builtin::decreases(line_clamped - i);
        });
        let len = line_lens[i];
        if len > 0 {
            if pos > i32::MAX - len {
                pos = i32::MAX;
            } else {
                pos += len;
            }
        }
        i += 1;
    }
    if line_clamped < n {
        let len = if line_lens[line_clamped] > 0 {
            line_lens[line_clamped]
        } else {
            0
        };
        let col = if caret_col < 0 {
            0
        } else if caret_col > len {
            len
        } else {
            caret_col
        };
        if pos > i32::MAX - col {
            pos = i32::MAX;
        } else {
            pos += col;
        }
    }
    pos
}

/// Map a joined byte offset back to `(line, col)` (`EditSelect.Locate`).
/// Matches `EditSelect.Locate` contract verbatim (including trailing `\n` opening line `n`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        line_lens.len() <= i32::MAX as usize,
    ensures
        0 <= r.line,
        r.line as usize <= line_lens.len(),
        r.col >= 0,
        line_lens.len() == 0 ==> r.line == 0 && r.col == 0,
        pos <= 0 ==> r.line == 0 && r.col == 0,
))]
pub fn edit_locate(line_lens: &[i32], last_ends_newline: bool, pos: i32) -> EditLineCol {
    let n = line_lens.len();
    if n == 0 || pos <= 0 {
        return EditLineCol { line: 0, col: 0 };
    }
    let mut rem: i32 = pos;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos > 0,
                i <= n,
                n == line_lens.len(),
                n <= i32::MAX as usize,
                rem >= 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        let len = if line_lens[i] > 0 { line_lens[i] } else { 0 };
        if rem < len {
            return EditLineCol {
                line: i as i32,
                col: rem,
            };
        }
        rem -= len;
        i += 1;
    }
    if last_ends_newline {
        EditLineCol {
            line: n as i32,
            col: 0,
        }
    } else {
        let last_len = if line_lens[n - 1] > 0 {
            line_lens[n - 1]
        } else {
            0
        };
        EditLineCol {
            line: (n - 1) as i32,
            col: last_len,
        }
    }
}

/// Whitespace predicate matching `EditSelect.Space` (`' '`, `'\t'`, `'\n'`, `'\r'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_space_byte(b),
))]
pub const fn edit_is_space_byte(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
}

/// Move left to previous whitespace-delimited word boundary (`EditSelect.WordLeft`), clamping OOB `p`.
/// Fixes C# `IndexOutOfRangeException` when `p > s.Length`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        r as usize <= bytes.len(),
        p <= 0 ==> r == 0,
        0 <= p && (p as usize) <= bytes.len() ==> r <= p,
))]
pub fn edit_word_left(bytes: &[u8], p: i32) -> i32 {
    let n = bytes.len();
    let mut idx: usize = if p <= 0 {
        0
    } else if (p as usize) > n {
        n
    } else {
        p as usize
    };
    while idx > 0 && edit_is_space_byte(bytes[idx - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx <= p as usize,
                p <= 0 ==> idx == 0,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
    }
    while idx > 0 && !edit_is_space_byte(bytes[idx - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx <= p as usize,
                p <= 0 ==> idx == 0,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
    }
    idx as i32
}

/// Move right to next whitespace-delimited word boundary (`EditSelect.WordRight`), clamping OOB `p`.
/// Fixes C# `IndexOutOfRangeException` when `p < 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        r as usize <= bytes.len(),
        0 <= p && (p as usize) <= bytes.len() ==> r >= p,
))]
pub fn edit_word_right(bytes: &[u8], p: i32) -> i32 {
    let n = bytes.len();
    let mut idx: usize = if p <= 0 {
        0
    } else if (p as usize) > n {
        n
    } else {
        p as usize
    };
    while idx < n && edit_is_space_byte(bytes[idx]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx >= p as usize,
            ]);
            verus_builtin::decreases(n - idx);
        });
        idx += 1;
    }
    while idx < n && !edit_is_space_byte(bytes[idx]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx >= p as usize,
            ]);
            verus_builtin::decreases(n - idx);
        });
        idx += 1;
    }
    idx as i32
}

/// Expand the contiguous whitespace or non-whitespace run covering `p` (`EditSelect.WordAt`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r.start,
        r.start <= r.end,
        r.end as usize <= bytes.len(),
        bytes.len() == 0 ==> r.start == 0 && r.end == 0,
        bytes.len() > 0 ==> r.start < r.end,
))]
pub fn edit_word_at(bytes: &[u8], p: i32) -> EditWordSpan {
    let n = bytes.len();
    if n == 0 {
        return EditWordSpan { start: 0, end: 0 };
    }
    let clamped: usize = if p <= 0 {
        0
    } else if (p as usize) >= n {
        n - 1
    } else {
        p as usize
    };
    let ws = edit_is_space_byte(bytes[clamped]);
    let mut lo: usize = clamped;
    while lo > 0 && edit_is_space_byte(bytes[lo - 1]) == ws {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= clamped,
                clamped < n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(lo);
        });
        lo -= 1;
    }
    let mut hi: usize = clamped + 1;
    while hi < n && edit_is_space_byte(bytes[hi]) == ws {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                clamped + 1 <= hi,
                hi <= n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(n - hi);
        });
        hi += 1;
    }
    EditWordSpan {
        start: lo as i32,
        end: hi as i32,
    }
}

/// Overflow-safe buffer growth for `EditSelect.Joined` (fixes `_joined.Length * 2` wrap).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        need <= 0 ==> r == (if cur > 0 { cur } else { 0 }),
        need > 0 ==> r >= need,
))]
pub const fn edit_next_buf_cap(cur: i32, need: i32) -> i32 {
    let c = if cur > 0 { cur } else { 0 };
    if need <= 0 {
        return c;
    }
    if c >= need {
        return c;
    }
    let doubled = if c >= SAFE_MAX_POW2_I32 {
        i32::MAX
    } else {
        c * 2
    };
    if doubled >= need { doubled } else { need }
}

/// Reset selection state on edit-box focus change (`EditSelect.OnFocus`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).anchor == -1,
        final(st).dragging == 0,
))]
pub fn edit_state_on_focus_change(st: &mut EditSelectState) {
    st.anchor = -1;
    st.dragging = 0;
}

/// Begin drag / shift-click selection on mouse down (`EditSelect.OnLMouseDown`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        caret >= 0,
    ensures
        final(st).dragging == 1,
        !shift ==> final(st).anchor == caret,
        shift && old(st).anchor < 0 ==> final(st).anchor == caret,
        shift && old(st).anchor >= 0 ==> final(st).anchor == old(st).anchor,
))]
pub fn edit_state_on_mouse_down(st: &mut EditSelectState, caret: i32, shift: bool) {
    if !shift || st.anchor < 0 {
        st.anchor = caret;
    }
    st.dragging = 1;
}

/// Finish drag on mouse up, collapsing anchor when effective anchor equals caret.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).dragging == 0,
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if old(st).anchor > t { t } else { old(st).anchor };
            old(st).anchor >= 0 && eff == caret ==> final(st).anchor == -1
        }),
))]
pub fn edit_state_on_mouse_up(st: &mut EditSelectState, caret: i32, total: i32) {
    st.dragging = 0;
    st.anchor = edit_clear_collapsed_anchor(st.anchor, caret, total);
}

// ===========================================================================
// NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// Sanitize trigger highlight height (`DbTriggers.OnSetHighlight`): finite `abs(h)`, else `0.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn trigger_sanitize_height(height: f32) -> f32 {
    if height.is_finite() {
        abs_f32(height)
    } else {
        0.0
    }
}

/// NaN-safe Moller-Trumbore segment-vs-triangle test (`DbTriggers.Segment`).
/// Fixes C# bug where NaN inputs satisfied all `<`/`>` guards and returned `hit = true` with NaN coords.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn trigger_segment_tri(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    v0x: f32,
    v0y: f32,
    v0z: f32,
    v1x: f32,
    v1y: f32,
    v1z: f32,
    v2x: f32,
    v2y: f32,
    v2z: f32,
    eps: f32,
) -> TriggerHitF32 {
    let miss = TriggerHitF32::default();
    if !ax.is_finite()
        || !ay.is_finite()
        || !az.is_finite()
        || !bx.is_finite()
        || !by.is_finite()
        || !bz.is_finite()
        || !v0x.is_finite()
        || !v0y.is_finite()
        || !v0z.is_finite()
        || !v1x.is_finite()
        || !v1y.is_finite()
        || !v1z.is_finite()
        || !v2x.is_finite()
        || !v2y.is_finite()
        || !v2z.is_finite()
        || !eps.is_finite()
        || eps < 0.0
    {
        return miss;
    }
    let dx = bx - ax;
    let dy = by - ay;
    let dz = bz - az;
    let e1x = v1x - v0x;
    let e1y = v1y - v0y;
    let e1z = v1z - v0z;
    let e2x = v2x - v0x;
    let e2y = v2y - v0y;
    let e2z = v2z - v0z;

    // p = d x e2
    let px = dy * e2z - dz * e2y;
    let py = dz * e2x - dx * e2z;
    let pz = dx * e2y - dy * e2x;
    let det = e1x * px + e1y * py + e1z * pz;
    if !(det.is_finite() && abs_f32(det) >= 1e-12) {
        return miss;
    }
    let inv = 1.0 / det;
    let sx = ax - v0x;
    let sy = ay - v0y;
    let sz = az - v0z;
    let u = (sx * px + sy * py + sz * pz) * inv;
    if !(u >= -eps && u <= 1.0 + eps) {
        return miss;
    }
    // q = s x e1
    let qx = sy * e1z - sz * e1y;
    let qy = sz * e1x - sx * e1z;
    let qz = sx * e1y - sy * e1x;
    let v = (dx * qx + dy * qy + dz * qz) * inv;
    if !(v >= -eps && u + v <= 1.0 + eps) {
        return miss;
    }
    let t = (e2x * qx + e2y * qy + e2z * qz) * inv;
    if !(t >= 0.0 && t <= 1.0) {
        return miss;
    }
    let hx = ax + dx * t;
    let hy = ay + dy * t;
    let hz = az + dz * t;
    if !hx.is_finite() || !hy.is_finite() || !hz.is_finite() {
        return miss;
    }
    TriggerHitF32 {
        hit: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        t,
        hx,
        hy,
        hz,
    }
}

/// NaN-safe segment-vs-triangle-soup test (`DbTriggers.Segment`), returning the closest hit on `[a, b]`.
/// `verts` holds flat `[x0, y0, z0, x1, y1, z1, ...]` (9 floats per triangle).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn trigger_segment_mesh(a: [f32; 3], b: [f32; 3], verts: &[f32], eps: f32) -> TriggerHitF32 {
    let mut best = TriggerHitF32::default();
    let mut best_t = 2.0f32;
    let tri_floats = (verts.len() / 9) * 9;
    let mut i = 0usize;
    while i < tri_floats {
        let h = trigger_segment_tri(
            a[0],
            a[1],
            a[2],
            b[0],
            b[1],
            b[2],
            verts[i],
            verts[i + 1],
            verts[i + 2],
            verts[i + 3],
            verts[i + 4],
            verts[i + 5],
            verts[i + 6],
            verts[i + 7],
            verts[i + 8],
            eps,
        );
        if h.hit != 0 && h.t < best_t {
            best_t = h.t;
            best = h;
        }
        i += 9;
    }
    best
}
