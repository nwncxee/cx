//! Verus-verified `TextSlotPool` generational handle allocator, `TextObjects` & `TextSlots`
//! permutation/scroll/caret logic, and NaN/Inf-safe GUI pixel alignment & caret-alpha math
//! (`managed/Alloy/Db/TextObjects.cs`, `TextSlots.cs`).

extern crate alloc;

use alloc::vec::Vec;

use crate::math::{cos_f32, floor_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::TEXT_POOL_MAX_CAP;
use super::types::{
    TextCaretWalkResult, TextDeletePlan, TextPermVerdict, TextQuadBounds, TextScrollPlan,
    SAFE_MAX_POW2_I32, TEXT_DEFAULT_MAX_LINES, TEXT_HANDLE_INDEX_MASK, TEXT_MAX_COLOR_INDEX,
    TEXT_VERTS_PER_QUAD,
};

/// Generational handle + freelist allocator (`TextSlots` / `TextObjects`) preventing
/// double-free corruption and ABA handle reuse across recycled text slots.
#[derive(Clone, Debug)]
pub struct TextSlotPool {
    pub cap: usize,
    pub gens: Vec<u16>,
    pub live: Vec<bool>,
    pub free_list: Vec<usize>,
    pub in_free: Vec<bool>,
    pub high: usize,
    pub live_count: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTextSlotPool(TextSlotPool);

    pub open spec fn count_live_bool(live: Seq<bool>, lo: int, hi: int) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            count_live_bool(live, lo, hi - 1) + if live[hi - 1] { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_live_bool_nonneg(live: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= live.len(),
        ensures
            count_live_bool(live, lo, hi) >= 0,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_bool_nonneg(live, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_bool_has_true(live: Seq<bool>, lo: int, hi: int, idx: int)
        requires
            0 <= lo <= idx < hi <= live.len(),
            live[idx],
        ensures
            count_live_bool(live, lo, hi) >= 1,
        decreases hi - lo,
    {
        if idx == hi - 1 {
            lemma_count_live_bool_nonneg(live, lo, hi - 1);
        } else {
            lemma_count_live_bool_has_true(live, lo, hi - 1, idx);
        }
    }

    pub proof fn lemma_count_live_bool_ext(a: Seq<bool>, b: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= a.len(),
            hi <= b.len(),
            forall|i: int| lo <= i < hi ==> a[i] == b[i],
        ensures
            count_live_bool(a, lo, hi) == count_live_bool(b, lo, hi),
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_bool_ext(a, b, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_bool_update(live: Seq<bool>, lo: int, hi: int, idx: int, val: bool)
        requires
            0 <= lo <= idx < hi <= live.len(),
        ensures
            count_live_bool(live.update(idx, val), lo, hi)
                == count_live_bool(live, lo, hi)
                    + (if val { 1int } else { 0int })
                    - (if live[idx] { 1int } else { 0int }),
        decreases hi - lo,
    {
        let u = live.update(idx, val);
        if idx == hi - 1 {
            lemma_count_live_bool_ext(u, live, lo, hi - 1);
        } else {
            lemma_count_live_bool_update(live, lo, hi - 1, idx, val);
        }
    }

    pub open spec fn text_pool_wf(p: &TextSlotPool) -> bool {
        1 <= p.cap <= TEXT_POOL_MAX_CAP
            && 1 <= p.high <= p.cap
            && p.gens@.len() == p.cap as int
            && p.live@.len() == p.cap as int
            && p.in_free@.len() == p.cap as int
            && !p.live@[0]
            && !p.in_free@[0]
            && (forall|i: int| 1 <= i < p.high as int ==>
                !(p.live@[i] && p.in_free@[i])
                    && (p.live@[i] ==> p.gens@[i] >= 1u16)
                    && (p.in_free@[i] ==> p.gens@[i] >= 1u16))
            && (forall|i: int| p.high as int <= i < p.cap as int ==>
                !p.live@[i] && !p.in_free@[i])
            && (forall|k: int| 0 <= k < p.free_list@.len() ==> {
                let idx = #[trigger] p.free_list@[k] as int;
                1 <= idx < p.high as int && p.in_free@[idx]
            })
            && (forall|a: int, b: int| 0 <= a < b < p.free_list@.len() ==>
                p.free_list@[a] != p.free_list@[b])
            && (p.live_count as int) == count_live_bool(p.live@, 1, p.high as int)
            && (p.live_count as int) + p.free_list@.len() == (p.high as int) - 1
    }

    pub open spec fn spec_text_handle_valid(p: &TextSlotPool, h: u32) -> bool {
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as int;
        let g = (h >> 16u32) as u16;
        1 <= idx < p.high as int && p.live@[idx] && p.gens@[idx] == g
    }
}

// ===========================================================================
// 5. TextObjects & TextSlots (Verus-verified)
// ===========================================================================

/// Advance a 16-bit slot generation counter without ever landing on `0` or staying equal to `g`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1u16,
        r != g,
))]
pub const fn text_next_gen(g: u16) -> u16 {
    if g == 0 || g == u16::MAX {
        1
    } else {
        g + 1
    }
}

/// Pack `(idx, generation)` into a non-zero generational handle `((generation << 16) | idx)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    requires
        1 <= idx && idx < TEXT_POOL_MAX_CAP,
        generation >= 1u16,
    ensures
        (h & TEXT_HANDLE_INDEX_MASK) == idx as u32,
        (h >> 16u32) == generation as u32,
        h != 0u32,
))]
pub fn text_make_handle(idx: usize, generation: u16) -> u32 {
    let i32_part = idx as u32;
    let g32_part = (generation as u32) << 16u32;
    let h = g32_part | i32_part;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((h & 0x0000_FFFFu32) == i32_part) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
        assert((h >> 16u32) == (generation as u32)) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
        assert(h != 0u32) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
    }
    h
}

/// Construct a generational text-slot pool of capacity `cap` (`1 <= cap <= 65536`; slot 0 is null).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    requires
        1 <= cap && cap <= TEXT_POOL_MAX_CAP,
    ensures
        text_pool_wf(&p),
        p.cap == cap,
        p.high == 1,
        p.live_count == 0,
))]
pub fn new_text_slot_pool(cap: usize) -> TextSlotPool {
    let gens: Vec<u16> = alloc::vec![0u16; cap];
    let live: Vec<bool> = alloc::vec![false; cap];
    let in_free: Vec<bool> = alloc::vec![false; cap];
    TextSlotPool {
        cap,
        gens,
        live,
        free_list: Vec::new(),
        in_free,
        high: 1,
        live_count: 0,
    }
}

impl TextSlotPool {
    /// Construct a generational text-slot pool of capacity `cap` (`1 <= cap <= 65536`; slot 0 is null).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        new_text_slot_pool(cap)
    }

    /// Check whether generational handle `h` refers to a currently live slot.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            text_pool_wf(self),
        ensures
            ok == spec_text_handle_valid(self, h),
    ))]
    pub fn valid(&self, h: u32) -> bool {
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as usize;
        if idx == 0 || idx >= self.high {
            return false;
        }
        let g = (h >> 16u32) as u16;
        self.live[idx] && self.gens[idx] == g
    }

    /// Allocate a slot handle (reusing from `free_list` first, then advancing `high`), or `0` if full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
        requires
            text_pool_wf(old(self)),
        ensures
            text_pool_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high >= old(self).high,
            forall|i: int| 1 <= i < old(self).high as int && old(self).gens@[i] >= 1u16 ==>
                final(self).gens@[i] == old(self).gens@[i],
            h == 0u32 ==> final(self).live_count == old(self).live_count,
            (old(self).free_list@.len() > 0 || old(self).high < old(self).cap) ==> h != 0u32,
            h != 0u32 ==> (
                spec_text_handle_valid(final(self), h)
                    && final(self).live_count == old(self).live_count + 1
            ),
    ))]
    pub fn alloc(&mut self) -> u32 {
        if let Some(idx) = self.free_list.pop() {
            self.in_free[idx] = false;
            self.live[idx] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_bool_update(old(self).live@, 1, self.high as int, idx as int, true);
            }
            let g = if self.gens[idx] == 0 {
                let ng = text_next_gen(0);
                self.gens[idx] = ng;
                ng
            } else {
                self.gens[idx]
            };
            self.live_count += 1;
            return text_make_handle(idx, g);
        }
        if self.high >= self.cap {
            return 0;
        }
        let idx = self.high;
        self.high += 1;
        let g = text_next_gen(self.gens[idx]);
        self.gens[idx] = g;
        self.live[idx] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_ext(self.live@, old(self).live@, 1, idx as int);
        }
        self.live_count += 1;
        text_make_handle(idx, g)
    }

    /// Free handle `h`, bumping its slot's generation so double-free and stale/ABA reuse are rejected.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(freed =>
        requires
            text_pool_wf(old(self)),
        ensures
            text_pool_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            freed == spec_text_handle_valid(old(self), h),
            !spec_text_handle_valid(final(self), h),
            freed ==> final(self).live_count + 1 == old(self).live_count,
            !freed ==> final(self).live_count == old(self).live_count && final(self).gens@ == old(self).gens@,
            freed ==> {
                let idx = (h & TEXT_HANDLE_INDEX_MASK) as int;
                final(self).gens@[idx] != old(self).gens@[idx]
                    && final(self).gens@[idx] >= 1u16
            },
    ))]
    pub fn free(&mut self, h: u32) -> bool {
        if !self.valid(h) {
            return false;
        }
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_has_true(old(self).live@, 1, self.high as int, idx as int);
        }
        self.live[idx] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_update(old(self).live@, 1, self.high as int, idx as int, false);
        }
        self.gens[idx] = text_next_gen(self.gens[idx]);
        self.in_free[idx] = true;
        self.free_list.push(idx);
        self.live_count -= 1;
        true
    }
}

/// Normalize `maxLines` (`TextObjects.Reset`: `< 0` means `1 << 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        max_lines < 0 ==> r == TEXT_DEFAULT_MAX_LINES,
        max_lines >= 0 ==> r == max_lines,
))]
pub const fn text_max_lines_norm(max_lines: i32) -> i32 {
    if max_lines < 0 {
        TEXT_DEFAULT_MAX_LINES
    } else {
        max_lines
    }
}

/// Overflow-checked quad vertex count (`glyph_count * 6`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        r.ok == 1 ==> r.verts == glyph_count * TEXT_VERTS_PER_QUAD,
        r.ok == 0 ==> r.verts == 0,
))]
pub const fn text_quad_vert_count(glyph_count: usize) -> TextQuadBounds {
    if glyph_count > usize::MAX / TEXT_VERTS_PER_QUAD {
        TextQuadBounds {
            verts: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        }
    } else {
        TextQuadBounds {
            verts: glyph_count * TEXT_VERTS_PER_QUAD,
            ok: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        }
    }
}

/// Overflow-safe colour-table float length `(index + 1) * 4` (`TextObjects.SetIndexedColour`),
/// returning `0` if `index < 0` or `index > TEXT_MAX_COLOR_INDEX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    ensures
        len >= 0,
        (index < 0 || index > TEXT_MAX_COLOR_INDEX) ==> len == 0,
        (0 <= index && index <= TEXT_MAX_COLOR_INDEX) ==> len == (index + 1) * 4,
))]
pub const fn text_indexed_color_len(index: i32) -> i32 {
    if index < 0 || index > TEXT_MAX_COLOR_INDEX {
        0
    } else {
        (index + 1) * 4
    }
}

/// Overflow-free power-of-two capacity (`>= 4`) for `TextSlots.ItemArray`.
/// Fixes C# infinite loop (`while (cap < n) cap <<= 1`) when `n > (1 << 30)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= 4,
        n > 0 ==> cap >= n,
        n <= SAFE_MAX_POW2_I32 ==> cap <= SAFE_MAX_POW2_I32,
))]
pub fn text_item_array_cap(n: i32) -> i32 {
    if n <= 4 {
        return 4;
    }
    if n > SAFE_MAX_POW2_I32 {
        return n;
    }
    let mut cap: i32 = 4;
    while cap < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                4 <= cap,
                cap <= SAFE_MAX_POW2_I32,
                n <= SAFE_MAX_POW2_I32,
            ]);
            verus_builtin::decreases(SAFE_MAX_POW2_I32 - cap);
        });
        if cap > SAFE_MAX_POW2_I32 / 2 {
            cap = SAFE_MAX_POW2_I32;
        } else {
            cap *= 2;
        }
    }
    cap
}

/// Atomically validate a 1-based sentinel permutation (`TextSlots.ApplyItemOrder`) BEFORE mutating
/// `d.Lines`, fixing the C# partial-corruption bug on duplicate sentinels.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sentinels.len() <= isize::MAX as usize,
        seen_scratch.len() >= sentinels.len(),
    ensures
        r.valid == 0 || r.valid == 1,
        r.moved == 0 || r.moved == 1,
        r.valid == 0 ==> r.moved == 0,
        r.valid == 1 ==> (
            (forall|k: int| 0 <= k < sentinels.len() ==>
                1 <= sentinels@[k] as int && sentinels@[k] as int <= sentinels.len() as int)
            && (forall|a: int, b: int| 0 <= a < b < sentinels.len() ==>
                sentinels@[a] != sentinels@[b])
            && (r.moved == 0u8 <==> (forall|k: int| 0 <= k < sentinels.len() ==> sentinels@[k] as int == k + 1))
        ),
))]
pub fn text_validate_permutation(sentinels: &[isize], seen_scratch: &mut [u8]) -> TextPermVerdict {
    let n = sentinels.len();
    let mut z: usize = 0;
    while z < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= n,
                n == sentinels.len(),
                seen_scratch.len() >= n,
                forall|k: int| 0 <= k < z as int ==> seen_scratch@[k] == 0u8,
            ]);
            verus_builtin::decreases(n - z);
        });
        seen_scratch[z] = 0;
        z += 1;
    }
    let mut moved: u8 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == sentinels.len(),
                seen_scratch.len() >= n,
                moved == 0u8 || moved == 1u8,
                forall|k: int| 0 <= k < i as int ==>
                    1 <= sentinels@[k] as int && sentinels@[k] as int <= n as int,
                forall|k: int| 0 <= k < i as int ==>
                    seen_scratch@[(sentinels@[k] as int) - 1] != 0u8,
                forall|a: int, b: int| 0 <= a < b < i as int ==>
                    sentinels@[a] != sentinels@[b],
                moved == 0u8 <==> (forall|k: int| 0 <= k < i as int ==> sentinels@[k] as int == k + 1),
            ]);
            verus_builtin::decreases(n - i);
        });
        let s = sentinels[i];
        if s < 1 || (s as usize) > n {
            return TextPermVerdict {
                valid: 0,
                moved: 0,
                _pad0: 0,
                _pad1: 0,
            };
        }
        let idx = (s as usize) - 1;
        if seen_scratch[idx] != 0 {
            return TextPermVerdict {
                valid: 0,
                moved: 0,
                _pad0: 0,
                _pad1: 0,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int| 0 <= a < i as int implies sentinels@[a] != s by {
                if sentinels@[a] == s {
                    assert(seen_scratch@[idx as int] != 0u8);
                }
            };
        }
        seen_scratch[idx] = 1;
        if idx != i {
            moved = 1;
        }
        i += 1;
    }
    TextPermVerdict {
        valid: 1,
        moved,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Bounds check for line indices (`TextObjects.WrapLines` / `UnWrapLines`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (0 <= at && at < count),
))]
pub const fn text_index_in_bounds(at: i32, count: i32) -> bool {
    at >= 0 && at < count
}

/// Plan `TopLine` / `VisibleLines` after `DeleteLine(at)` (`TextObjects.DeleteLine`).
/// Fixes C# negative `VisibleLines` when `top > new_line_count` and signed `VisibleLines + top` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    requires
        new_line_count >= 0,
    ensures
        0 <= p.top_line && p.top_line <= new_line_count,
        0 <= p.visible_lines,
        (p.top_line as int) + (p.visible_lines as int) <= new_line_count as int,
))]
pub const fn text_delete_line_scroll_fixup(
    at: i32,
    new_line_count: i32,
    cur_top: i32,
    cur_visible: i32,
) -> TextScrollPlan {
    let mut top: i64 = cur_top as i64;
    if at >= 0 && (at as i64) < top {
        top -= 1;
    }
    if top < 0 {
        top = 0;
    }
    let n64 = new_line_count as i64;
    if top > n64 {
        top = n64;
    }
    let avail = n64 - top;
    let vis64 = if cur_visible < 0 {
        0
    } else if (cur_visible as i64) > avail {
        avail
    } else {
        cur_visible as i64
    };
    TextScrollPlan {
        top_line: top as i32,
        visible_lines: vis64 as i32,
    }
}

/// Overflow-safe clamped range for `TextSlots.DeleteTextAtCaret` (fixes `len < col + count` wrap).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        p.delete_whole_line == 0 || p.delete_whole_line == 1,
        0 <= p.start,
        0 <= p.count,
        line_len <= 0 ==> p.start == 0 && p.count == 0,
        line_len > 0 ==> p.start <= line_len && (p.start as int) + (p.count as int) <= line_len as int,
        p.delete_whole_line == 1 ==> p.start == 0 && p.count == (if line_len > 0 { line_len } else { 0 }),
))]
pub const fn text_delete_at_caret_clamp(line_len: i32, col: i32, count: i32) -> TextDeletePlan {
    let len = if line_len > 0 { line_len } else { 0 };
    let start = if col < 0 {
        0
    } else if col > len {
        len
    } else {
        col
    };
    let rem = len - start;
    let clamped_count = if count <= 0 {
        0
    } else if count > rem {
        rem
    } else {
        count
    };
    let whole = start == 0 && clamped_count == len;
    TextDeletePlan {
        start,
        count: clamped_count,
        delete_whole_line: if whole { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Iterative caret column walk across wrapped/newline lines (`TextSlots.SetCaretColumnPos`).
/// Replaces unbounded recursion and fixes negative `start_line` crash.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        line_lens.len() == ends_newline.len(),
        line_lens.len() <= i32::MAX as usize,
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> 0 <= r.line && (r.line as usize) <= line_lens.len() && r.col >= 0,
))]
pub fn text_caret_column_walk(
    line_lens: &[i32],
    ends_newline: &[u8],
    start_line: i32,
    column: i32,
    max_lines: i32,
) -> TextCaretWalkResult {
    let n = line_lens.len();
    if start_line < 0 {
        return TextCaretWalkResult {
            line: 0,
            col: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if (start_line as usize) >= n {
        let clamped_line = if start_line < (n as i32) {
            start_line
        } else {
            n as i32
        };
        return TextCaretWalkResult {
            line: clamped_line,
            col: 0,
            valid: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let mut line: usize = start_line as usize;
    let mut col: i64 = column as i64;
    // Walk backward if col < 0 (bounded by `line` steps).
    while col < 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                line < n,
                n == line_lens.len(),
                n == ends_newline.len(),
                n <= i32::MAX as usize,
                col >= i32::MIN as i64,
            ]);
            verus_builtin::decreases(line);
        });
        if line == 0 {
            return TextCaretWalkResult {
                line: 0,
                col: 0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        line -= 1;
        let prev_len = if line_lens[line] > 0 {
            line_lens[line] as i64
        } else {
            0
        };
        col += prev_len;
    }
    // Walk forward while past end of current line (bounded by `n - line` steps).
    while line < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                line <= n,
                n == line_lens.len(),
                n == ends_newline.len(),
                n <= i32::MAX as usize,
                col >= 0,
            ]);
            verus_builtin::decreases(n - line);
        });
        let len_i32 = if line_lens[line] > 0 {
            line_lens[line]
        } else {
            0
        };
        let len = len_i32 as i64;
        let has_nl = ends_newline[line] != 0;
        let past = col > len || (col == len && col > 0 && has_nl);
        if !past {
            return TextCaretWalkResult {
                line: line as i32,
                col: col as i32,
                valid: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let next_line = line + 1;
        if next_line == n {
            if has_nl && (n as i32) < max_lines {
                return TextCaretWalkResult {
                    line: n as i32,
                    col: 0,
                    valid: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                };
            } else {
                return TextCaretWalkResult {
                    line: line as i32,
                    col: len_i32,
                    valid: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                };
            }
        }
        col -= len;
        line = next_line;
    }
    TextCaretWalkResult {
        line: n as i32,
        col: 0,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `TextSlotPool` rejects double-free and prevents ABA handle reuse on recycled slots.
    pub fn prove_text_slot_pool_aba_and_double_free() {
        let mut p = new_text_slot_pool(8);
        let h1 = p.alloc();
        assert(h1 != 0u32);
        let v1 = p.valid(h1);
        assert(v1);
        assert(p.live_count == 1);

        let f1 = p.free(h1);
        assert(f1);
        let v1_after = p.valid(h1);
        assert(!v1_after);
        assert(p.live_count == 0);

        let f2 = p.free(h1);
        assert(!f2);
        assert(p.live_count == 0);

        let h2 = p.alloc();
        assert(h2 != 0u32);
        let v2 = p.valid(h2);
        let v1_aba = p.valid(h1);
        assert(v2);
        assert(!v1_aba);
        assert(h2 != h1);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// Sanitize `TextObjects.SetGuiToPixel` input (fixes C# accepting `+Infinity`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_gui_to_pixel_valid(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// `TextObjects.AlignToPixel`: `floor(v / gui_to_pixel + 0.5) * gui_to_pixel` with NaN/Inf safety.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_align_to_pixel(v: f32, gui_to_pixel: f32) -> f32 {
    if !v.is_finite() || !gui_to_pixel.is_finite() || gui_to_pixel <= 0.0 {
        return 0.0;
    }
    let out = floor_f32(v / gui_to_pixel + 0.5) * gui_to_pixel;
    if out.is_finite() { out } else { 0.0 }
}

/// `TextObjects.CaretAlpha`: `0.25 * cos(2*pi*(ms % 1000)/1000) + 0.75` in `[0.5, 1.0]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_caret_alpha(milliseconds: u32) -> f32 {
    let phase_ms = (milliseconds % 1000) as f32;
    let rad = core::f32::consts::TAU * (phase_ms / 1000.0);
    let a = cos_f32(rad) * 0.25 + 0.75;
    if !a.is_finite() {
        0.75
    } else if a < 0.5 {
        0.5
    } else if a > 1.0 {
        1.0
    } else {
        a
    }
}
