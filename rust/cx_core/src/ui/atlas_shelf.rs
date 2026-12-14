//! Verus-verified 2D row-shelf glyph atlas packer (`managed/Ui/AtlasSheet.cs` `Shelf`).
//!
//! Proves every placed glyph box lies strictly inside `[0..side) x [0..side)` and
//! is separated from every previously placed box by at least `pad` texels on either
//! X (same shelf) or Y (earlier shelf), so mipmap box filters never bleed across glyphs.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ShelfPlace {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ShelfPacker {
    pub side: i32,
    pub pad: i32,
    pub x: i32,
    pub y: i32,
    pub row_h: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExShelfPlace(ShelfPlace);

    #[verifier::external_type_specification]
    pub struct ExShelfPacker(ShelfPacker);

    pub open spec fn box_in_bounds(bx: int, by: int, bw: int, bh: int, side: int) -> bool {
        0 <= bx && 0 <= by && 0 <= bw && 0 <= bh
            && bx + bw <= side
            && by + bh <= side
    }

    pub open spec fn boxes_padded_disjoint(
        ax: int, ay: int, aw: int, ah: int,
        bx: int, by: int, bw: int, bh: int,
        pad: int,
    ) -> bool {
        ax + aw + pad <= bx
            || bx + bw + pad <= ax
            || ay + ah + pad <= by
            || by + bh + pad <= ay
    }

    /// Any box previously placed under cursor `(x, y, row_h)` lies either strictly
    /// above `y` by `pad` or on shelf `y` strictly left of `x` by `pad` with height `<= row_h`.
    pub open spec fn prev_box_respects_cursor(
        px: int, py: int, pw: int, ph: int,
        s: &ShelfPacker,
    ) -> bool {
        box_in_bounds(px, py, pw, ph, s.side as int)
            && (py + ph + (s.pad as int) <= s.y as int
                || (py == s.y as int
                    && px + pw + (s.pad as int) <= s.x as int
                    && ph <= s.row_h as int))
    }

    pub open spec fn shelf_wf(s: &ShelfPacker) -> bool {
        0 <= s.side
            && s.side <= 16_384
            && 0 <= s.pad
            && s.pad <= 64
            && 0 <= s.x
            && s.x <= s.side + s.pad
            && 0 <= s.y
            && s.y <= s.side + s.pad
            && 0 <= s.row_h
            && s.y + s.row_h <= s.side
    }

    /// Inductive non-overlap theorem: every previous box respecting `old_s` is padded-disjoint
    /// from any newly placed box `(nx, ny, w, h)` and continues to respect `new_s`.
    pub proof fn lemma_place_preserves_disjointness(
        old_s: &ShelfPacker,
        new_s: &ShelfPacker,
        px: int, py: int, pw: int, ph: int,
        nx: int, ny: int, w: int, h: int,
    )
        requires
            shelf_wf(old_s),
            shelf_wf(new_s),
            new_s.side == old_s.side,
            new_s.pad == old_s.pad,
            prev_box_respects_cursor(px, py, pw, ph, old_s),
            box_in_bounds(nx, ny, w, h, old_s.side as int),
            (ny == old_s.y as int && nx == old_s.x as int
                && new_s.y == old_s.y
                && new_s.x == nx + w + old_s.pad
                && new_s.row_h >= old_s.row_h
                && new_s.row_h >= h)
            || (ny == old_s.y + old_s.row_h + old_s.pad && nx == 0
                && new_s.y == ny
                && new_s.x == w + old_s.pad
                && new_s.row_h == h),
        ensures
            boxes_padded_disjoint(px, py, pw, ph, nx, ny, w, h, old_s.pad as int),
            prev_box_respects_cursor(px, py, pw, ph, new_s),
            prev_box_respects_cursor(nx, ny, w, h, new_s),
    {
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    requires
        0 <= side && side <= 16_384,
        0 <= pad && pad <= 64,
    ensures
        shelf_wf(&s),
))]
pub fn new_shelf_packer(side: i32, pad: i32) -> ShelfPacker {
    ShelfPacker {
        side,
        pad,
        x: 0,
        y: 0,
        row_h: 0,
    }
}

impl ShelfPacker {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(side: i32, pad: i32) -> Self {
        new_shelf_packer(side, pad)
    }

    /// Place a `w x h` glyph box on the current or next row shelf; returns `(ok=1, x, y)` on fit.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            shelf_wf(old(self)),
            0 <= w && w <= 16_384,
            0 <= h && h <= 16_384,
        ensures
            shelf_wf(final(self)),
            final(self).side == old(self).side,
            final(self).pad == old(self).pad,
            r.ok == 1u8 ==> (
                box_in_bounds(r.x as int, r.y as int, w as int, h as int, old(self).side as int)
                && (forall|px: int, py: int, pw: int, ph: int|
                    prev_box_respects_cursor(px, py, pw, ph, old(self)) ==> (
                        boxes_padded_disjoint(px, py, pw, ph, r.x as int, r.y as int, w as int, h as int, old(self).pad as int)
                        && prev_box_respects_cursor(px, py, pw, ph, final(self))
                    ))
                && prev_box_respects_cursor(r.x as int, r.y as int, w as int, h as int, final(self))
            ),
    ))]
    pub fn try_place(&mut self, w: i32, h: i32) -> ShelfPlace {
        if w < 0 || h < 0 || w > self.side || h > self.side {
            return ShelfPlace { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, x: 0, y: 0 };
        }
        let mut cx = self.x;
        let mut cy = self.y;
        let mut crow_h = self.row_h;
        if cx > self.side - w {
            cx = 0;
            cy = cy + crow_h + self.pad;
            crow_h = 0;
        }
        if cy > self.side - h {
            return ShelfPlace { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, x: cx, y: cy };
        }
        self.x = cx + w + self.pad;
        self.y = cy;
        self.row_h = if h > crow_h { h } else { crow_h };
        ShelfPlace { ok: 1, _pad0: 0, _pad1: 0, _pad2: 0, x: cx, y: cy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_packing_wrap_and_overflow() {
        let mut s = ShelfPacker::new(64, 8);
        let p0 = s.try_place(20, 10);
        assert_eq!((p0.ok, p0.x, p0.y), (1, 0, 0));
        let p1 = s.try_place(30, 12);
        assert_eq!((p1.ok, p1.x, p1.y), (1, 28, 0));
        let p2 = s.try_place(40, 20);
        assert_eq!((p2.ok, p2.x, p2.y), (1, 0, 20));
        let p3 = s.try_place(30, 20);
        assert_eq!(p3.ok, 0);
    }
}
