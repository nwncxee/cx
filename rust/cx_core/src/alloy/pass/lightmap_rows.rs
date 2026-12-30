//! Where the lightmap's rects go on its pages, and which of them make room for others
//! (`managed/Alloy/Pass/LightmapBake.Pack.cs`).
//!
//! Rects are packed into open rows, shelf by shelf. When those are full, others are opened: rows of one or more columns of
//! a page, where no rect is that has to stay. The baseline and the detail have rows of their own on the same pages.
//! Detail that was freed by whole pages could not follow the player in a pool of two or three: something they
//! still stand close to is on every page of it.

use super::lightmap_pack::{BLOCK, GUTTER, MAX_PAGES, PAGE_SIZE, cell};
#[cfg(verus_keep_ghost)]
use super::lightmap_pack::spec_cell;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The columns of a page, whose rows are opened on their own: the detail of a few steps then lies together, and the rows
/// that are encoded and read back with it hold little else.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLUMNS: i32 = 4;
/// Texels across a column.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLUMN: i32 = 1024;
/// Rows opened at a time where rects have to go for it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OPEN_ROWS: i32 = 256;

/// The kinds of rects that have rows of their own: the baseline, which the whole area has, and the detail round the player.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_BASE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_FINE: u8 = 1;

/// Where `RowPacker::place` put a rect: its page and its first texel there, inside the gutter.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceOutcome {
    pub placed: u8,
    pub page: i32,
    pub x: i32,
    pub y: i32,
}

/// Rows of a page that rects are packed into: `y..end` of the texels `x0..x1`. The shelf that is being filled is the first
/// `h` of them, up to `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenRows {
    pub page: i32,
    pub x0: i32,
    pub x1: i32,
    pub x: i32,
    pub y: i32,
    pub h: i32,
    pub end: i32,
}

/// The cell of a rect that is on a page, and how far past its reach the rect is (`past_reach`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldCell {
    pub page: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub past: i32,
}

/// The open rows of the two kinds, and how many rects each page holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowPacker {
    pub base: OpenRows,
    pub fine: OpenRows,
    pub rects: [i32; MAX_PAGES],
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPlaceOutcome(PlaceOutcome);

    #[verifier::external_type_specification]
    pub struct ExOpenRows(OpenRows);

    #[verifier::external_type_specification]
    pub struct ExHeldCell(HeldCell);

    #[verifier::external_type_specification]
    pub struct ExRowPacker(RowPacker);

    /// A rect's cell on a page.
    pub ghost struct Placed {
        pub page: int,
        pub x: int,
        pub y: int,
        pub w: int,
        pub h: int,
    }

    pub open spec fn whole_cell(c: Placed) -> bool {
        0 <= c.page < MAX_PAGES as int
        && 0 <= c.x && c.w > 0 && c.x + c.w <= PAGE_SIZE as int
        && 0 <= c.y && c.h > 0 && c.y + c.h <= PAGE_SIZE as int
        && c.x % (BLOCK as int) == 0
        && c.y % (BLOCK as int) == 0
        && c.w % (BLOCK as int) == 0
        && c.h % (BLOCK as int) == 0
    }

    pub open spec fn cells_apart(a: Placed, b: Placed) -> bool {
        a.page != b.page
        || a.x + a.w <= b.x
        || b.x + b.w <= a.x
        || a.y + a.h <= b.y
        || b.y + b.h <= a.y
    }

    /// Has `c` a part of the rows `y0..y1` of the texels `x0..x1`?
    pub open spec fn meets(c: Placed, page: int, x0: int, x1: int, y0: int, y1: int) -> bool {
        c.page == page && c.x < x1 && x0 < c.x + c.w && c.y < y1 && y0 < c.y + c.h
    }

    pub open spec fn in_rows(c: Placed, o: OpenRows) -> bool {
        meets(c, o.page as int, o.x0 as int, o.x1 as int, o.y as int, o.end as int)
    }

    /// `c` has no part of what is free of `o`: the rest of its shelf, and all below that.
    pub open spec fn clear_of(c: Placed, o: OpenRows) -> bool {
        !meets(c, o.page as int, o.x as int, o.x1 as int, o.y as int, o.y + o.h)
        && !meets(c, o.page as int, o.x0 as int, o.x1 as int, o.y + o.h, o.end as int)
    }

    pub open spec fn rows_ok(o: OpenRows) -> bool {
        0 <= o.page < MAX_PAGES as int
        && 0 <= o.x0 && o.x0 <= o.x && o.x <= o.x1 && o.x1 <= PAGE_SIZE
        && 0 <= o.y && 0 <= o.h && o.y + o.h <= o.end && o.end <= PAGE_SIZE
        && o.x0 % BLOCK == 0
        && o.x1 % BLOCK == 0
        && o.x % BLOCK == 0
        && o.y % BLOCK == 0
        && o.h % BLOCK == 0
        && o.end % BLOCK == 0
    }

    pub open spec fn rows_apart(a: OpenRows, b: OpenRows) -> bool {
        a.page != b.page || a.x1 <= b.x0 || b.x1 <= a.x0 || a.end <= b.y || b.end <= a.y
    }

    pub open spec fn packer_ok(p: &RowPacker) -> bool {
        rows_ok(p.base) && rows_ok(p.fine) && rows_apart(p.base, p.fine)
    }

    /// The rects on the pages: whole cells, no two of which share a texel, and none of which has a part of what is free of
    /// the open rows.
    pub open spec fn packed(p: &RowPacker, cells: Seq<Placed>) -> bool {
        packer_ok(p)
        && (forall|i: int| 0 <= i < cells.len() ==>
            whole_cell(#[trigger] cells[i]) && clear_of(cells[i], p.base) && clear_of(cells[i], p.fine))
        && (forall|i: int, j: int| 0 <= i < j < cells.len() ==> cells_apart(cells[i], cells[j]))
    }

    pub open spec fn cell_of(c: HeldCell) -> Placed {
        Placed { page: c.page as int, x: c.x as int, y: c.y as int, w: c.w as int, h: c.h as int }
    }

    pub open spec fn rows_of(p: &RowPacker, kind: u8) -> OpenRows {
        if kind == KIND_FINE { p.fine } else { p.base }
    }
}

/// No rows at all.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const CLOSED: OpenRows = OpenRows { page: 0, x0: 0, x1: 0, x: 0, y: 0, h: 0, end: 0 };

/// Has the cell a part of the open rows?
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == in_rows(cell_of(*c), *o),
))]
pub fn has_part_of(c: &HeldCell, o: &OpenRows) -> bool {
    c.page == o.page
        && c.x < o.x1
        && (o.x0 as i64) < c.x as i64 + c.w as i64
        && c.y < o.end
        && (o.y as i64) < c.y as i64 + c.h as i64
}

/// A packer with nothing on its pages.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        packed(&p, Seq::empty()),
))]
pub fn new_row_packer() -> RowPacker {
    RowPacker { base: CLOSED, fine: CLOSED, rects: [0; MAX_PAGES] }
}

impl RowPacker {
    /// Places a rect of `w` x `h` texels in the open rows of its kind, on a page below `pages`. Its cell is whole blocks inside
    /// the page and shares no texel with a rect that was placed before. One that finds no room there changes nothing.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            packer_ok(old(self)),
            0 <= w <= PAGE_SIZE - 2 * GUTTER,
            0 <= h <= PAGE_SIZE - 2 * GUTTER,
        ensures
            packer_ok(final(self)),
            out.placed == 0u8 || out.placed == 1u8,
            out.placed == 0u8 ==> *final(self) == *old(self),
            out.placed == 1u8 ==> ({
                let c = Placed {
                    page: out.page as int,
                    x: (out.x as int) - (GUTTER as int),
                    y: (out.y as int) - (GUTTER as int),
                    w: spec_cell(w as int),
                    h: spec_cell(h as int),
                };
                0 <= out.page < pages
                && (forall|cells: Seq<Placed>| packed(old(self), cells) ==> packed(final(self), cells.push(c)))
            }),
    ))]
    pub fn place(&mut self, w: i32, h: i32, kind: u8, pages: i32) -> PlaceOutcome {
        let cw = cell(w);
        let ch = cell(h);
        let was = if kind == KIND_FINE { self.fine } else { self.base };
        let mut o = was;
        let next = cw > o.x1 - o.x || ch > o.h;
        if o.page >= pages || (next && (cw > o.x1 - o.x0 || ch > o.end - o.y - o.h)) {
            return PlaceOutcome { placed: 0, page: -1, x: 0, y: 0 };
        }
        if next {
            o.y += o.h;
            o.h = ch;
            o.x = o.x0;
        }
        let out = PlaceOutcome { placed: 1, page: o.page, x: o.x + GUTTER, y: o.y + GUTTER };
        o.x += cw;
        if kind == KIND_FINE {
            self.fine = o;
        } else {
            self.base = o;
        }
        self.hold(o.page);
        #[cfg(verus_keep_ghost)]
        proof! {
            let c = Placed { page: o.page as int, x: o.x - cw, y: o.y as int, w: cw as int, h: ch as int };
            let other = if kind == KIND_FINE { old(self).base } else { old(self).fine };
            lemma_one_more_fits(was, o, other, c);
            assert forall|cells: Seq<Placed>| packed(old(self), cells) implies packed(self, cells.push(c)) by {
                lemma_one_more(was, o, other, c, cells);
            }
        }
        out
    }

    /// Opens the rows `o` for `kind` in the place of those it had, whose rest is given up. No: they are no whole rows, the other
    /// kind has a part of them open, or a rect in `held` has whose `past` is below `least`. Then nothing changes.
    /// The rects that do have a part of them are no more: their place is given to others.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            packer_ok(old(self)),
        ensures
            packer_ok(final(self)),
            !ok ==> *final(self) == *old(self),
            ok ==> rows_of(final(self), kind) == *o,
            ok ==> (forall|i: int| 0 <= i < held@.len() && in_rows(cell_of(#[trigger] held@[i]), *o) ==> held@[i].past >= least),
            ok ==> (forall|cells: Seq<Placed>| packed(old(self), cells) ==>
                packed(final(self), cells.filter(|c: Placed| !in_rows(c, *o)))),
    ))]
    pub fn open(&mut self, o: &OpenRows, kind: u8, held: &[HeldCell], least: i32) -> bool {
        let other = if kind == KIND_FINE { self.base } else { self.fine };
        if o.page < 0
            || o.page >= MAX_PAGES as i32
            || o.x0 < 0
            || o.x != o.x0
            || o.x1 < o.x0
            || o.x1 > PAGE_SIZE
            || o.y < 0
            || o.h != 0
            || o.end < o.y
            || o.end > PAGE_SIZE
            || o.x0 % BLOCK != 0
            || o.x1 % BLOCK != 0
            || o.y % BLOCK != 0
            || o.end % BLOCK != 0
        {
            return false;
        }
        if other.page == o.page && other.x0 < o.x1 && o.x0 < other.x1 && other.y < o.end && o.y < other.end {
            return false;
        }
        let mut i: usize = 0;
        while i < held.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= held.len(),
                    *self == *old(self),
                    packer_ok(old(self)),
                    rows_ok(*o),
                    rows_apart(*o, other),
                    other == (if kind == KIND_FINE { old(self).base } else { old(self).fine }),
                    forall|j: int| 0 <= j < i as int && in_rows(cell_of(#[trigger] held@[j]), *o) ==> held@[j].past >= least,
                ]);
                verus_builtin::decreases(held.len() - i);
            });
            if held[i].past < least && has_part_of(&held[i], o) {
                return false;
            }
            i += 1;
        }
        if kind == KIND_FINE {
            self.fine = *o;
        } else {
            self.base = *o;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|cells: Seq<Placed>| packed(old(self), cells) implies
                packed(self, cells.filter(|c: Placed| !in_rows(c, *o))) by {
                let stays = |c: Placed| !in_rows(c, *o);
                let kept = cells.filter(stays);
                assert forall|i: int| 0 <= i < kept.len() implies
                    whole_cell(#[trigger] kept[i]) && clear_of(kept[i], self.base) && clear_of(kept[i], self.fine) by {
                    lemma_kept_is_of_the_old(cells, stays, i);
                    let k = choose|k: int| 0 <= k < cells.len() && cells[k] == kept[i] && stays(cells[k]);
                    assert(whole_cell(cells[k]) && clear_of(cells[k], old(self).base) && clear_of(cells[k], old(self).fine));
                }
                assert forall|i: int, j: int| 0 <= i < j < kept.len() implies cells_apart(kept[i], kept[j]) by {
                    lemma_kept_stay_apart(cells, stays, i, j);
                }
            }
        }
        true
    }

    /// Gives up what lies below the shelf of `kind`: rows that the other kind may open.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            packer_ok(old(self)),
        ensures
            packer_ok(final(self)),
            forall|cells: Seq<Placed>| packed(old(self), cells) ==> packed(final(self), cells),
    ))]
    pub fn close(&mut self, kind: u8) {
        if kind == KIND_FINE {
            self.fine.end = self.fine.y + self.fine.h;
        } else {
            self.base.end = self.base.y + self.base.h;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|cells: Seq<Placed>| packed(old(self), cells) implies packed(self, cells) by {
                assert forall|i: int| 0 <= i < cells.len() implies
                    whole_cell(#[trigger] cells[i]) && clear_of(cells[i], self.base) && clear_of(cells[i], self.fine) by {
                    assert(clear_of(cells[i], old(self).base) && clear_of(cells[i], old(self).fine));
                }
            }
        }
    }

    /// Gives up the rows of `kind` with their shelf: the other kind may have the places of what is on it.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            packer_ok(old(self)),
        ensures
            packer_ok(final(self)),
            forall|cells: Seq<Placed>| packed(old(self), cells) ==> packed(final(self), cells),
    ))]
    pub fn give_up(&mut self, kind: u8) {
        if kind == KIND_FINE {
            self.fine = CLOSED;
        } else {
            self.base = CLOSED;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|cells: Seq<Placed>| packed(old(self), cells) implies packed(self, cells) by {
                assert forall|i: int| 0 <= i < cells.len() implies
                    whole_cell(#[trigger] cells[i]) && clear_of(cells[i], self.base) && clear_of(cells[i], self.fine) by {
                    assert(clear_of(cells[i], old(self).base) && clear_of(cells[i], old(self).fine));
                }
            }
        }
    }

    /// One more rect is on `page`: placed there, or read off an area's plan.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).base == old(self).base,
            final(self).fine == old(self).fine,
    ))]
    pub fn hold(&mut self, page: i32) {
        if page >= 0 && page < MAX_PAGES as i32 && self.rects[page as usize] < i32::MAX {
            self.rects[page as usize] += 1;
        }
    }

    /// One rect less is on `page`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).base == old(self).base,
            final(self).fine == old(self).fine,
    ))]
    pub fn forget(&mut self, page: i32) {
        if page >= 0 && page < MAX_PAGES as i32 && self.rects[page as usize] > 0 {
            self.rects[page as usize] -= 1;
        }
    }

    /// The pages up to the last that holds a rect.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        ensures
            0 <= n <= MAX_PAGES as i32,
            forall|i: int| n as int <= i < MAX_PAGES as int ==> self.rects@[i] <= 0,
            n > 0 ==> self.rects@[n as int - 1] > 0,
    ))]
    pub fn pages_used(&self) -> i32 {
        let mut n: usize = MAX_PAGES;
        while n > 0 && self.rects[n - 1] <= 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n <= MAX_PAGES,
                    forall|i: int| n as int <= i < MAX_PAGES as int ==> self.rects@[i] <= 0,
                ]);
                verus_builtin::decreases(n);
            });
            n -= 1;
        }
        n as i32
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// The open rows `o` are `was` with the cell `c` more: on its shelf, or the first on the shelf below.
    pub open spec fn took(was: OpenRows, o: OpenRows, c: Placed) -> bool {
        o.page == was.page && o.x0 == was.x0 && o.x1 == was.x1 && o.end == was.end
        && c.page == o.page && c.x + c.w == o.x && c.y == o.y && c.h <= o.h && c.w > 0 && c.h > 0
        && ((o.y == was.y && o.h == was.h && c.x == was.x) || (o.y == was.y + was.h && c.x == was.x0))
    }

    proof fn lemma_one_more_fits(was: OpenRows, o: OpenRows, other: OpenRows, c: Placed)
        requires
            rows_ok(was),
            rows_apart(was, other),
            took(was, o, c),
            o.x <= o.x1,
            o.y + o.h <= o.end,
            c.w % (BLOCK as int) == 0,
            c.h % (BLOCK as int) == 0,
            o.h == was.h || o.h == c.h,
        ensures
            rows_ok(o),
            rows_apart(o, other),
            whole_cell(c),
    {
    }

    proof fn lemma_one_more(was: OpenRows, o: OpenRows, other: OpenRows, c: Placed, cells: Seq<Placed>)
        requires
            rows_ok(was),
            rows_ok(o),
            rows_ok(other),
            rows_apart(was, other),
            took(was, o, c),
            whole_cell(c),
            forall|i: int| 0 <= i < cells.len() ==>
                whole_cell(#[trigger] cells[i]) && clear_of(cells[i], was) && clear_of(cells[i], other),
            forall|i: int, j: int| 0 <= i < j < cells.len() ==> cells_apart(cells[i], cells[j]),
        ensures
            forall|i: int| 0 <= i < cells.push(c).len() ==>
                whole_cell(#[trigger] cells.push(c)[i]) && clear_of(cells.push(c)[i], o) && clear_of(cells.push(c)[i], other),
            forall|i: int, j: int| 0 <= i < j < cells.push(c).len() ==> cells_apart(cells.push(c)[i], cells.push(c)[j]),
    {
        let all = cells.push(c);
        assert forall|i: int| 0 <= i < all.len() implies
            whole_cell(#[trigger] all[i]) && clear_of(all[i], o) && clear_of(all[i], other) by {
            if i < cells.len() {
                assert(all[i] == cells[i]);
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < all.len() implies cells_apart(all[i], all[j]) by {
            assert(all[i] == cells[i]);
            if j < cells.len() {
                assert(all[j] == cells[j]);
            }
        }
    }

    proof fn lemma_kept_is_of_the_old(s: Seq<Placed>, stays: spec_fn(Placed) -> bool, i: int)
        requires
            0 <= i < s.filter(stays).len(),
        ensures
            exists|k: int| 0 <= k < s.len() && s[k] == s.filter(stays)[i] && stays(s[k]),
        decreases s.len(),
    {
        if s.len() > 0 {
            let init = s.drop_last();
            let last = s.last();
            reveal(Seq::filter);
            if stays(last) {
                let kept = init.filter(stays);
                assert(s.filter(stays) == kept.push(last));
                if i < kept.len() {
                    lemma_kept_is_of_the_old(init, stays, i);
                    let k = choose|k: int| 0 <= k < init.len() && init[k] == kept[i] && stays(init[k]);
                    assert(0 <= k < s.len() && s[k] == s.filter(stays)[i] && stays(s[k]));
                } else {
                    let k = s.len() - 1;
                    assert(0 <= k < s.len() && s[k] == s.filter(stays)[i] && stays(s[k]));
                }
            } else {
                assert(s.filter(stays) == init.filter(stays));
                lemma_kept_is_of_the_old(init, stays, i);
                let k = choose|k: int| 0 <= k < init.len() && init[k] == init.filter(stays)[i] && stays(init[k]);
                assert(0 <= k < s.len() && s[k] == s.filter(stays)[i] && stays(s[k]));
            }
        }
    }

    /// Two places of `s.filter(stays)` come from two of `s`.
    proof fn lemma_kept_stay_apart(s: Seq<Placed>, stays: spec_fn(Placed) -> bool, i: int, j: int)
        requires
            0 <= i < j < s.filter(stays).len(),
            forall|a: int, b: int| 0 <= a < b < s.len() ==> cells_apart(s[a], s[b]),
        ensures
            cells_apart(s.filter(stays)[i], s.filter(stays)[j]),
        decreases s.len(),
    {
        if s.len() > 0 {
            let init = s.drop_last();
            let last = s.last();
            reveal(Seq::filter);
            if stays(last) {
                let kept = init.filter(stays);
                assert(s.filter(stays) == kept.push(last));
                if j < kept.len() {
                    lemma_kept_stay_apart(init, stays, i, j);
                } else {
                    assert(s.filter(stays)[j] == last);
                    lemma_kept_is_of_the_old(init, stays, i);
                    let k = choose|k: int| 0 <= k < init.len() && init[k] == kept[i] && stays(init[k]);
                    assert(cells_apart(s[k], s[s.len() - 1]));
                }
            } else {
                assert(s.filter(stays) == init.filter(stays));
                lemma_kept_stay_apart(init, stays, i, j);
            }
        }
    }
}

/// Nobody reads the rect, or draws with it still: its place is anybody's.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const USE_NONE: i32 = 0;
/// It is a surface's light, or the one the surface falls back to.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const USE_READ: i32 = 1;
/// Its place is nobody else's yet: it is being baked, or its surface has nothing else to draw with.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const USE_KEPT: i32 = 2;

/// A rect that is on a page, as the bake knows it: its cell, its density tier, what it is to the surfaces (`USE_*`), and the
/// sphere round the one it belongs to.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub struct HeldRect {
    pub page: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub tier: i32,
    pub used: i32,
    pub at: [f32; 3],
    pub r: f32,
}

/// Where the player stands, and how far things reach: the full density `near` metres, each tier after it twice as far as the one
/// before, and the baseline, which is tier `baseline`, `keep` metres round `window`; 0 = everywhere.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub struct Reach {
    pub player: [f32; 3],
    pub window: [f32; 3],
    pub keep: f32,
    pub near: f32,
    pub baseline: i32,
}

/// Detail that the player does not stand close to asks for room: from what is out of its own reach.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const ASK_FAR: i32 = 0;
/// Detail that they do stand close to: from all detail that they do not, whatever its density.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const ASK_CLOSE: i32 = 1;
/// The baseline of a few surfaces in an area whose light is on the screen: not from the detail round the player.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const ASK_FEW: i32 = 2;
/// The baseline of an area, or of a surface that has waited while the player walked on: from any detail.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const ASK_BASE: i32 = 3;

#[cfg_attr(verus_keep_ghost, verifier::external)]
const ASKERS: usize = 4;

/// `past_reach` of a rect that makes no room, and of one that anybody may have the place of.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const STAYS: i32 = -1;
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const FREE: i32 = i32::MAX;

/// `past_reach` at the edge of its reach.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const EDGE: i32 = 1000;
/// Half of the way: none of the detail there is to have its density any more.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const UNWANTED: i32 = 250;
/// A fifth of the way past that: the detail there goes first, so that a step back asks for little of it again.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const LEFT_BEHIND: i32 = 360;
/// Half as far again: detail that goes before one more page is taken for the new.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const FAR_OFF: i32 = 2250;
/// What is left once all of that is gone goes in this order, the farther first.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const STEPS: [i32; 6] = [FAR_OFF, EDGE, LEFT_BEHIND, UNWANTED, 90, 0];

/// How far past its reach a rect is for the one that asks: the square of its distance over that of its reach, in thousandths.
/// Detail reaches as far as the tier after its own, and for what the player stands close to all of it as far as the first
/// one does.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn past_reach(rect: &HeldRect, reach: &Reach, ask: i32) -> i32 {
    match rect.used {
        USE_NONE => return FREE,
        USE_READ => {}
        _ => return STAYS,
    }
    let far = |from: &[f32; 3]| -> f32 { rect.at.iter().zip(from).map(|(a, b)| (a - b) * (a - b)).sum() };
    let parts = |far: f32, reach: f32| (far / (reach * reach) * EDGE as f32) as i32;
    if rect.tier >= reach.baseline {
        let past = parts(far(&reach.window), reach.keep + rect.r);
        return if reach.keep > 0.0 && past >= EDGE { past.min(FREE - 1) } else { STAYS };
    }
    let tier = if ask == ASK_CLOSE { 0 } else { rect.tier.clamp(0, 8) };
    parts(far(&reach.player), reach.near * (2 << tier) as f32).clamp(0, FREE - 1)
}

/// The least `past_reach` of what goes for the one that asks.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn least_for(ask: i32) -> i32 {
    match ask {
        ASK_BASE => 0,
        ASK_CLOSE => UNWANTED,
        ASK_FEW => LEFT_BEHIND,
        _ => EDGE,
    }
}

/// Texels of page the baseline takes that has to stay.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn kept_texels(held: &[HeldRect], reach: &Reach) -> i64 {
    let stays = |r: &&HeldRect| r.tier >= reach.baseline && past_reach(r, reach, ASK_BASE) == STAYS;
    held.iter().filter(stays).map(|r| i64::from(r.w) * i64::from(r.h)).sum()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
const LANES: usize = COLUMNS as usize;
/// Rows of blocks on a page.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const ROWS: usize = (PAGE_SIZE / BLOCK) as usize;

/// The light on the lightmap's pages: the packer, and what looks for rows it can open. The packer is proven and the search is
/// not: whatever it finds, `RowPacker::open` checks.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub struct LightmapPages {
    rows: RowPacker,
    cells: Vec<HeldCell>,
    /// Per page, column and row of blocks, the least `past` of a rect that has a part of it.
    least: Vec<i32>,
    /// Per asker and number of columns, the most rows of blocks this pass can still open for it, as far as that is known.
    room: [[usize; LANES]; ASKERS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for LightmapPages {
    fn default() -> Self {
        Self { rows: new_row_packer(), cells: Vec::new(), least: Vec::new(), room: [[ROWS; LANES]; ASKERS] }
    }
}

/// Columns a cell of `w` texels takes, and rows of blocks one of `h`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn span(w: i32, h: i32) -> (usize, usize) {
    let up = |n: i32, by: i32| (n.max(1) as usize).div_ceil(by as usize);
    (up(w, COLUMN).min(LANES), up(h, BLOCK))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl LightmapPages {
    /// A pass over the rects that wait begins. Rects may have gone since the last one, and the player may have moved.
    pub fn pass(&mut self) {
        self.room = [[ROWS; LANES]; ASKERS];
    }

    /// The packer: a caller places in it, counts its pages, and clears it.
    pub fn rows(&mut self) -> &mut RowPacker {
        &mut self.rows
    }

    /// Is it known already that this pass opens no rows for a rect of `w` x `h` texels?
    pub fn refuses(&self, w: i32, h: i32, ask: i32) -> bool {
        let (lanes, rows) = span(cell(w), cell(h));
        self.room[ask.clamp(0, ASKERS as i32 - 1) as usize][..lanes].iter().any(|&room| rows > room)
    }

    /// Opens rows for a rect of `w` x `h` texels on a page below `pages`, and writes to `gone` the places in `held` of the
    /// rects that had a part of them. None = it has to go without: everything there stays, for the one that asks.
    pub fn open(&mut self, held: &[HeldRect], reach: &Reach, w: i32, h: i32, ask: i32, pages: i32, gone: &mut [i32]) -> Option<usize> {
        if self.refuses(w, h, ask) || gone.len() < held.len() {
            return None;
        }
        let (kind, other) = if ask == ASK_FAR || ask == ASK_CLOSE { (KIND_FINE, KIND_BASE) } else { (KIND_BASE, KIND_FINE) };
        self.rows.close(other);
        self.cells.clear();
        self.cells.extend(held.iter().map(|r| HeldCell { page: r.page, x: r.x, y: r.y, w: r.w, h: r.h, past: past_reach(r, reach, ask) }));
        let want = span(cell(w), cell(h));
        let mut found = self.find(want, kind, ask, pages);
        if found.is_none() && ask == ASK_BASE {
            // the shelf that the detail is on goes last
            self.rows.give_up(other);
            self.room[ask as usize] = [ROWS; LANES];
            found = self.find(want, kind, ask, pages);
        }
        let (open, least) = found?;
        if !self.rows.open(&open, kind, &self.cells, least) {
            return None;
        }
        let mut n = 0;
        for i in (0..self.cells.len()).filter(|&i| has_part_of(&self.cells[i], &open)) {
            gone[n] = i as i32;
            n += 1;
        }
        Some(n)
    }

    /// The rows for a cell of so many columns and rows of blocks, and the least `past` of what is in them. First those that hold
    /// nothing but what is far off, on the pages there are; then on one more; and then the farther the rects are the sooner
    /// they go. Of several the one nearest to the rows before is taken, so that what is packed together lies together.
    fn find(&mut self, (lanes, rows): (usize, usize), kind: u8, ask: i32, pages: i32) -> Option<(OpenRows, i32)> {
        let pages = pages.clamp(0, MAX_PAGES as i32) as usize;
        self.least.clear();
        self.least.resize(pages * LANES * ROWS, FREE);
        let mut used = 1.min(pages);
        for c in &self.cells {
            let Ok(page) = usize::try_from(c.page) else { continue };
            used = used.max((page + 1).min(pages));
            if c.past != FREE {
                Self::mark(&mut self.least, page, (c.x, c.x.saturating_add(c.w)), (c.y, c.y.saturating_add(c.h)), c.past);
            }
        }
        let (own, other) = if kind == KIND_FINE { (self.rows.fine, self.rows.base) } else { (self.rows.base, self.rows.fine) };
        Self::mark(&mut self.least, other.page as usize, (other.x0, other.x1), (other.y, other.end), STAYS);
        let last = least_for(ask);
        let steps = STEPS.iter().copied().filter(|&s| s >= last);
        let tries = core::iter::once((FAR_OFF, used)).chain(steps.map(|s| (s, pages)));
        for (least, pages) in tries {
            if let Some(open) = self.nearest(least, pages, lanes, rows, &own).0 {
                return Some((open, least));
            }
        }
        self.room[ask.clamp(0, ASKERS as i32 - 1) as usize][lanes - 1] = self.nearest(last, pages, lanes, ROWS + 1, &own).1;
        None
    }

    fn mark(least: &mut [i32], page: usize, (x0, x1): (i32, i32), (y0, y1): (i32, i32), past: i32) {
        let at = |n: i32, by: i32, most: usize| (n.max(0) as usize / by as usize).min(most);
        let to = |n: i32, by: i32, most: usize| (n.max(0) as usize).div_ceil(by as usize).min(most);
        for lane in at(x0, COLUMN, LANES)..to(x1, COLUMN, LANES) {
            let first = (page * LANES + lane) * ROWS;
            let (from, end) = (first + at(y0, BLOCK, ROWS), first + to(y1, BLOCK, ROWS));
            for row in least.get_mut(from..end).unwrap_or_default() {
                *row = past.min(*row);
            }
        }
    }

    /// The run of at least `rows` rows of blocks over `lanes` columns, all with a `past` of `least` or more, that begins nearest to
    /// where `from` ends; and the length of the longest there is.
    fn nearest(&self, least: i32, pages: usize, lanes: usize, rows: usize, from: &OpenRows) -> (Option<OpenRows>, usize) {
        let (mut best, mut longest) = (None, 0);
        let (after, lane0) = ((from.y + from.h) / BLOCK, from.x0 / COLUMN);
        for page in 0..pages {
            let ahead = (page + pages - from.page as usize % pages) % pages;
            for lane in 0..=LANES - lanes {
                let over = |y: usize, past: i32| (lane..lane + lanes).all(|l| self.least[(page * LANES + l) * ROWS + y] >= past);
                let mut y = 0;
                while y < ROWS {
                    let first = y;
                    while y < ROWS && over(y, least) {
                        y += 1;
                    }
                    longest = longest.max(y - first);
                    // a wide run that begins in the middle of a page leaves no place beside it for another
                    let rank = (ahead, lane % lanes, (first as i32 - after).abs() + (lane as i32 - lane0).abs() * 2);
                    if y - first >= rows.max(1) && best.as_ref().is_none_or(|&(b, _)| rank < b) {
                        // no more rows than are asked for where rects go for them, and all there are where nobody is
                        let mut end = y.min(first + rows.max((OPEN_ROWS / BLOCK) as usize));
                        while end < y && over(end, FREE) {
                            end += 1;
                        }
                        let (x0, x1) = (lane as i32 * COLUMN, (lane + lanes) as i32 * COLUMN);
                        let open = OpenRows { page: page as i32, x0, x1, x: x0, y: first as i32 * BLOCK, h: 0, end: end as i32 * BLOCK };
                        best = Some((rank, open));
                    }
                    y += 1;
                }
            }
        }
        (best.map(|(_, open)| open), longest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages with their rects, as the bake keeps them.
    struct Pool {
        pages: LightmapPages,
        held: Vec<HeldRect>,
        reach: Reach,
        limit: i32,
        gone: usize,
    }

    impl Pool {
        fn new(limit: i32) -> Self {
            let reach = Reach { player: [0.0; 3], window: [0.0; 3], keep: 0.0, near: 40.0, baseline: 2 };
            Self { pages: LightmapPages::default(), held: Vec::new(), reach, limit, gone: 0 }
        }

        /// A rect of `w` x `h` texels `at` metres east of where the area begins: where it was put.
        fn put(&mut self, w: i32, h: i32, tier: i32, at: f32, ask: i32) -> Option<(i32, i32, i32)> {
            let kind = if tier < self.reach.baseline { KIND_FINE } else { KIND_BASE };
            let mut out = self.pages.rows().place(w, h, kind, self.limit);
            if out.placed == 0 {
                let mut gone = vec![0; self.held.len()];
                let n = self.pages.open(&self.held, &self.reach, w, h, ask, self.limit, &mut gone)?;
                self.gone += n;
                for &i in gone[..n].iter().rev() {
                    let page = self.held.remove(i as usize).page;
                    self.pages.rows().forget(page);
                }
                out = self.pages.rows().place(w, h, kind, self.limit);
                assert_eq!(out.placed, 1, "the rows opened for a rect of {w} x {h} do not take it");
            }
            let r = HeldRect {
                page: out.page,
                x: out.x - GUTTER,
                y: out.y - GUTTER,
                w: cell(w),
                h: cell(h),
                tier,
                used: USE_READ,
                at: [at, 0.0, 0.0],
                r: 1.0,
            };
            assert!(r.x + r.w <= PAGE_SIZE && r.y + r.h <= PAGE_SIZE && r.page < self.limit, "{r:?} is off its page");
            assert!([r.x, r.y, r.w, r.h].iter().all(|n| n % BLOCK == 0), "{r:?} is not whole blocks");
            let apart = |o: &HeldRect| o.page != r.page || o.x + o.w <= r.x || r.x + r.w <= o.x || o.y + o.h <= r.y || r.y + r.h <= o.y;
            assert!(self.held.iter().all(apart), "{r:?} is on another's place");
            self.held.push(r);
            Some((out.page, out.x, out.y))
        }

        fn at(&self, tier: i32) -> Vec<f32> {
            self.held.iter().filter(|r| r.tier == tier).map(|r| r.at[0]).collect()
        }

        fn walk_to(&mut self, x: f32) {
            self.reach.player = [x, 0.0, 0.0];
            self.reach.window = self.reach.player;
            self.pages.pass();
        }
    }

    #[test]
    fn rects_fill_the_open_rows_shelf_by_shelf() {
        let mut p = Pool::new(1);
        assert_eq!(p.put(500, 100, 2, 0.0, ASK_BASE), Some((0, 2, 2)));
        assert_eq!(p.put(500, 60, 2, 0.0, ASK_BASE), Some((0, 506, 2)), "beside the first, in the same column");
        assert_eq!(p.put(20, 20, 2, 0.0, ASK_BASE), Some((0, 2, 106)), "16 texels are left of the shelf: the one below");
        assert_eq!(p.put(20, 100, 2, 0.0, ASK_BASE), Some((0, 2, 130)), "higher than that shelf: one more");
        assert_eq!(p.put(20, 20, 0, 0.0, ASK_CLOSE), Some((0, 1026, 2)), "the detail has rows of its own, in a column of its own");
        assert_eq!(p.put(20, 20, 2, 0.0, ASK_BASE), Some((0, 26, 130)), "the shelf goes on for the baseline");
        assert_eq!(p.put(3000, 2000, 2, 0.0, ASK_BASE), Some((0, 2, 234)), "a rect of three columns has rows over three, below the shelf");
        assert_eq!((p.gone, p.pages.rows().pages_used()), (0, 1));
    }

    #[test]
    fn rects_of_two_columns_fill_a_page_beside_each_other() {
        let mut p = Pool::new(1);
        p.put(28, 28, 2, 0.0, ASK_BASE).unwrap();
        let at: Vec<_> = (0..4).map(|_| p.put(1800, 1700, 0, 0.0, ASK_CLOSE).map(|at| (at.1, at.2))).collect();
        assert_eq!(at, [Some((2050, 2)), Some((2050, 1706)), Some((2, 34)), Some((2, 1738))], "none in the two columns in the middle");
        assert_eq!(p.put(1800, 1700, 0, 0.0, ASK_CLOSE), None);
    }

    #[test]
    fn the_baseline_takes_whole_columns_of_an_empty_page() {
        let mut p = Pool::new(2);
        let mut opened = 0;
        for _ in 0..2 * 4 * 4 * 16 {
            let rows = p.pages.rows().base;
            p.put(252, 252, 2, 0.0, ASK_BASE).expect("two pages hold 4 x 16 cells a column");
            let now = p.pages.rows().base;
            opened += i32::from((rows.page, rows.x0, rows.end) != (now.page, now.x0, now.end));
        }
        assert_eq!((opened, p.gone), (8, 0), "a column of an empty page is opened once");
        assert_eq!(p.put(28, 28, 2, 0.0, ASK_BASE), None, "every block is taken");
        assert_eq!(p.pages.rows().pages_used(), 2);
    }

    #[test]
    fn detail_goes_once_the_player_is_past_its_reach() {
        let reach = Reach { player: [0.0; 3], window: [100.0, 0.0, 0.0], keep: 200.0, near: 40.0, baseline: 2 };
        let rect = |tier, x: f32| HeldRect { page: 0, x: 0, y: 0, w: 4, h: 4, tier, used: USE_READ, at: [x, 0.0, 0.0], r: 10.0 };
        assert_eq!(past_reach(&rect(0, 80.0), &reach, ASK_FAR), 1000, "the full density reaches as far as the tier after it");
        assert_eq!(past_reach(&rect(1, 80.0), &reach, ASK_FAR), 250, "each tier twice as far as the one before");
        assert_eq!(past_reach(&rect(1, 80.0), &reach, ASK_CLOSE), 1000, "but not for what the player stands close to");
        assert_eq!(past_reach(&rect(2, 309.0), &reach, ASK_BASE), STAYS, "the baseline inside the window stays, for anybody");
        assert_eq!(past_reach(&rect(2, 311.0), &reach, ASK_BASE), 1009, "past it, it goes");
        assert_eq!(past_reach(&rect(2, 9e9), &Reach { keep: 0.0, ..reach }, ASK_BASE), STAYS, "with no window it all stays");
        assert_eq!(past_reach(&HeldRect { used: USE_NONE, ..rect(2, 0.0) }, &reach, ASK_FAR), FREE, "what nobody reads is free");
        assert_eq!(past_reach(&HeldRect { used: USE_KEPT, ..rect(0, 9e9) }, &reach, ASK_BASE), STAYS, "what is being baked stays");
        assert_eq!(past_reach(&rect(0, f32::NAN), &reach, ASK_BASE), 0, "a place that is no number is not far off");
        assert_eq!(kept_texels(&[rect(2, 309.0), rect(2, 311.0), rect(0, 0.0)], &reach), 16);
    }

    /// Two columns of a page for the baseline and two of detail, a rect a row: the detail 0, 1, 2 ... metres off.
    fn full(limit: i32) -> Pool {
        let mut p = Pool::new(limit);
        for _ in 0..32 {
            p.put(1020, 252, 2, 0.0, ASK_BASE).unwrap();
        }
        for i in 0..(limit * 64 - 32) {
            p.put(1020, 252, 0, i as f32, ASK_CLOSE).unwrap();
        }
        p
    }

    #[test]
    fn the_detail_of_the_place_behind_makes_room_a_few_rows_at_a_time() {
        let mut p = full(1);
        assert_eq!(p.held.len(), 64);
        p.walk_to(80.0);
        // 0..31 are the metres of the detail: from 80 m on, all of it is past 0.6 of its reach
        for i in 0..8 {
            p.put(1020, 252, 0, 80.0 + i as f32, ASK_CLOSE).expect("what lies behind makes room");
            assert_eq!(p.gone, i + 1, "no more goes than the new detail needs");
        }
        assert_eq!(p.held.iter().filter(|r| r.tier == 2).count(), 32, "the baseline is all there");
        assert_eq!(p.at(0).iter().filter(|&&x| x < 32.0).count(), 24, "and so is the rest of the place behind");
    }

    #[test]
    fn detail_farther_off_takes_nothing_from_what_is_in_its_reach() {
        let mut p = full(1);
        p.walk_to(60.0);
        assert_eq!(p.put(1020, 252, 1, 120.0, ASK_FAR), None, "29 to 60 m: all of it inside the reach of 80");
        assert!(p.pages.refuses(1020, 252, ASK_FAR) && !p.pages.refuses(1020, 252, ASK_CLOSE), "and this pass knows that");
        assert!(!p.pages.refuses(20, 20, ASK_FAR) || p.put(20, 20, 1, 120.0, ASK_FAR).is_none());
        assert!(p.put(1020, 252, 0, 60.0, ASK_CLOSE).is_some(), "what the player stands close to takes the place of the farthest");
        assert!(p.at(0).iter().all(|&x| x > 0.0), "which was at 0 m");
        p.walk_to(120.0);
        assert!(p.put(1020, 252, 1, 160.0, ASK_FAR).is_some(), "past its reach it goes for that too");
    }

    #[test]
    fn far_off_detail_goes_before_a_further_page_is_taken_and_nearer_detail_after() {
        let mut p = full(1);
        p.limit = 2;
        p.walk_to(150.0);
        assert_eq!(p.put(1020, 252, 0, 150.0, ASK_CLOSE).map(|at| at.0), Some(0), "121 to 150 m, one and a half times the reach");
        let mut p = full(1);
        p.limit = 2;
        p.walk_to(110.0);
        assert_eq!(p.put(1020, 252, 0, 110.0, ASK_CLOSE).map(|at| at.0), Some(1), "80 to 110 m: that is kept while there is a page");
        assert_eq!(p.gone, 0);
    }

    #[test]
    fn a_few_late_surfaces_leave_the_player_their_detail_and_a_whole_area_does_not() {
        let mut p = full(1);
        p.walk_to(0.0);
        assert_eq!(p.put(1020, 252, 2, 0.0, ASK_FEW), None, "all of the detail is within 32 m");
        assert!(p.put(1020, 252, 2, 0.0, ASK_BASE).is_some());
        assert_eq!((p.gone, p.at(0).iter().filter(|&&x| x < 24.0).count()), (1, 24), "one of the farther ones went for it");
        for _ in 0..31 {
            p.put(1020, 252, 2, 0.0, ASK_BASE).expect("any detail goes for the baseline");
        }
        assert!(p.at(0).is_empty(), "the shelf that it was on too");
        assert_eq!(p.put(1020, 252, 2, 0.0, ASK_BASE), None, "and none of the baseline");
    }

    #[test]
    fn a_pass_remembers_what_it_found_no_rows_for() {
        let mut p = full(1);
        p.held[40].used = USE_NONE;
        assert_eq!(p.put(1020, 508, 0, 0.0, ASK_CLOSE), None, "two rects high, and one is free");
        assert!(p.pages.refuses(1020, 508, ASK_CLOSE) && p.pages.refuses(2000, 508, ASK_CLOSE), "a wider one has no more room");
        assert!(!p.pages.refuses(1020, 252, ASK_CLOSE), "a lower one may");
        assert!(p.put(1020, 252, 0, 0.0, ASK_CLOSE).is_some());
        p.pages.pass();
        assert!(!p.pages.refuses(1020, 508, ASK_CLOSE), "a new pass looks again");
    }

    #[test]
    fn a_rect_that_is_being_baked_and_the_open_rows_of_the_other_kind_are_left_alone() {
        let mut p = full(1);
        p.walk_to(1000.0);
        p.held.iter_mut().filter(|r| r.tier == 0).for_each(|r| r.used = USE_KEPT);
        assert_eq!(p.put(1020, 252, 0, 1000.0, ASK_CLOSE), None);

        let mut p = Pool::new(1);
        assert_eq!(p.put(500, 100, 2, 0.0, ASK_BASE), Some((0, 2, 2)));
        while p.put(1020, 252, 0, 0.0, ASK_CLOSE).is_some() {}
        assert_eq!(p.at(0).len(), 63, "all of the page but the shelf of the baseline, and what is too low for one more");
        assert_eq!(p.put(500, 100, 2, 0.0, ASK_BASE), Some((0, 506, 2)), "which goes on");
        assert_eq!(p.gone, 0);
    }

    #[test]
    fn rects_never_overlap_whatever_comes_and_goes() {
        const STEPS: usize = 3000;
        let mut seed = 0x2545_f491_u32;
        let mut rnd = |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % n as u32) as i32
        };
        for limit in 1..=3 {
            let mut p = Pool::new(limit);
            let mut placed = 0;
            for step in 0..STEPS {
                if step % 25 == 0 {
                    p.walk_to(rnd(600) as f32);
                    p.held.iter_mut().filter(|r| r.used == USE_KEPT).for_each(|r| r.used = USE_READ);
                }
                let tier = rnd(3);
                let side = |n: i32| 1 + n * n / 900;
                let (w, h) = (side(rnd(1300)), side(rnd(1000)));
                let at = p.reach.player[0] + (rnd(200) - 100) as f32;
                let ask = if tier == 2 { ASK_FEW + rnd(2) } else { rnd(2) };
                p.reach.keep = if rnd(4) == 0 { 0.0 } else { 160.0 };
                placed += usize::from(p.put(w, h, tier, at, ask).is_some());
                if !p.held.is_empty() && rnd(5) == 0 {
                    let k = rnd(p.held.len() as i32) as usize;
                    p.held[k].used = rnd(3);
                }
            }
            assert!(placed > STEPS / 4 && p.gone > STEPS / 20, "{limit} pages: {placed} of {STEPS} placed, {} gone", p.gone);
            let used = p.held.iter().map(|r| r.page + 1).max().unwrap_or(0);
            assert_eq!(p.pages.rows().pages_used(), used);
        }
    }
}
