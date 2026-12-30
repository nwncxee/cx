//! Quickcast's island mode: the widget has no size of its own. It is as large as its spells and grows from one corner,
//! which is what a drag moves and the settings keep.

use super::spellbook::quickcast_measure_content_height;

/// Space between the island's edge and its content, before scale.
const PAD: f32 = 6.0;
/// Space around the spells inside the content, before scale.
const INNER: f32 = 4.0;
/// The level label beside a line of icons and the gap after it, before scale.
const LABEL: f32 = 26.0;
const TILE: f32 = 34.0;
const GAP: f32 = 4.0;
/// Added to a measured length, so a sum taken in another order never comes out one column or one pixel short.
const SLACK: f32 = 0.5;

/// Which way the island grows from its corner (stable FFI ints); any other value is `GROW_AUTO`.
pub const GROW_AUTO: u32 = 0;
pub const GROW_DOWN_RIGHT: u32 = 1;
pub const GROW_DOWN_LEFT: u32 = 2;
pub const GROW_UP_RIGHT: u32 = 3;
pub const GROW_UP_LEFT: u32 = 4;

/// What the island is measured from. Lengths are pixels, already scaled.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandIn {
    /// The most it may cover.
    pub max_w: f32,
    pub max_h: f32,
    pub scale: f32,
    /// Width of the widest row of the list view.
    pub row_w: f32,
    /// Height of the drag strip, 0 while locked.
    pub head_h: f32,
    /// Height of the metamagic pills, 0 without them.
    pub meta_h: f32,
    pub min_w: f32,
    pub bar_w: f32,
    /// Icons on a line of the grid, 0 for as many as fit.
    pub per_line: u32,
    pub compact: u32,
}

/// The island's size, all zero when it has nothing to show.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandSize {
    pub w: f32,
    pub h: f32,
    /// Width the spells take of it.
    pub spell_w: f32,
}

/// Where the island is and which way it grew to get there.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandPlace {
    pub x: f32,
    pub y: f32,
    pub left: u32,
    pub up: u32,
}

/// Measures the island for the spells of each level. Past `max_h` it stops growing and the spells scroll.
pub fn island_size(level_counts: &[u32], i: &IslandIn) -> IslandSize {
    let s = if i.scale.is_finite() { i.scale.max(0.5) } else { 0.5 };
    let widest = level_counts.iter().copied().max().unwrap_or(0);
    if widest == 0 && i.head_h <= 0.0 && i.meta_h <= 0.0 {
        return IslandSize::default();
    }
    let sides = 2.0 * (PAD + INNER) * s;
    let room = i.max_w - sides;
    let spell_w = if widest == 0 {
        0.0
    } else if i.compact != 0 {
        let fit = ((room - SLACK - (LABEL - GAP) * s) / ((TILE + GAP) * s)).max(1.0) as u32;
        let line = if i.per_line == 0 { widest } else { widest.min(i.per_line) };
        (LABEL - GAP + line.min(fit) as f32 * (TILE + GAP)) * s + SLACK
    } else {
        i.row_w.min(room).max((LABEL + TILE) * s)
    };
    let content_h = quickcast_measure_content_height(level_counts, i.compact != 0, spell_w, s);
    let meta = if i.meta_h > 0.0 { i.meta_h + GAP * s } else { 0.0 };
    let h = i.head_h.max(0.0) + 2.0 * PAD * s + meta + content_h + SLACK;
    let bar = if content_h > 0.0 && h > i.max_h { (i.bar_w + (2.0 - INNER) * s).max(0.0) } else { 0.0 };
    IslandSize { w: (spell_w + sides + bar).max(i.min_w).min(i.max_w), h: h.min(i.max_h), spell_w }
}

/// (left, up): `GROW_AUTO` grows away from the nearer side of the screen.
fn growth(grow: u32, x: f32, y: f32, screen: [f32; 2]) -> (bool, bool) {
    match grow {
        GROW_DOWN_RIGHT => (false, false),
        GROW_DOWN_LEFT => (true, false),
        GROW_UP_RIGHT => (false, true),
        GROW_UP_LEFT => (true, true),
        _ => (x > screen[0] * 0.5, y > screen[1] * 0.5),
    }
}

/// Puts an island of `size` at its corner. One that would leave `bounds` (min x, min y, max x, max y) is pushed back in,
/// so it fills the screen before anything has to scroll.
pub fn island_place(grow: u32, corner: [f32; 2], size: [f32; 2], bounds: [f32; 4], screen: [f32; 2]) -> IslandPlace {
    let (left, up) = growth(grow, corner[0], corner[1], screen);
    let x = if left { corner[0] - size[0] } else { corner[0] };
    let y = if up { corner[1] - size[1] } else { corner[1] };
    IslandPlace {
        x: x.min(bounds[2] - size[0]).max(bounds[0]),
        y: y.min(bounds[3] - size[1]).max(bounds[1]),
        left: left as u32,
        up: up as u32,
    }
}

/// The corner an island drawn at `rect` (x, y, w, h) grows from: `island_place` puts it back on the same rect.
pub fn island_corner(grow: u32, rect: [f32; 4], screen: [f32; 2]) -> [f32; 2] {
    let [x, y, w, h] = rect;
    let (left, up) = growth(grow, x + w * 0.5, y + h * 0.5, screen);
    [if left { x + w } else { x }, if up { y + h } else { y }]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [f32; 2] = [1280.0, 720.0];
    const FULL: [f32; 4] = [0.0, 0.0, 1280.0, 720.0];

    fn grid() -> IslandIn {
        IslandIn { max_w: 1280.0, max_h: 720.0, scale: 1.0, bar_w: 10.0, per_line: 8, compact: 1, ..IslandIn::default() }
    }

    #[test]
    fn grows_with_its_spells_up_to_a_line_and_then_down() {
        let size = |n: u32| island_size(&[0, n], &grid());
        // Pads 20, label 22 with its gap, 38 an icon with its gap.
        assert_eq!(size(1), IslandSize { w: 80.5, h: 54.5, spell_w: 60.5 });
        assert_eq!(size(3).w, 80.5 + 2.0 * 38.0);
        assert_eq!((size(9).w, size(9).h), (size(8).w, size(8).h + 38.0));
        assert_eq!(island_size(&[0, 9], &IslandIn { per_line: 0, ..grid() }).h, size(1).h);
        assert_eq!(island_size(&[1, 1], &grid()).h, size(1).h + 40.0);
    }

    #[test]
    fn the_spells_width_holds_exactly_the_columns_it_was_made_for() {
        for scale in [0.5, 0.75, 1.0, 1.15, 1.3, 1.75, 2.9] {
            for n in 1..=30u32 {
                let i = IslandIn { scale, per_line: 0, max_w: 1.0e5, ..grid() };
                let w = island_size(&[n], &i).spell_w;
                let one = quickcast_measure_content_height(&[1], true, w, scale);
                assert_eq!(quickcast_measure_content_height(&[n], true, w, scale), one, "{n} at {scale}");
                assert!(quickcast_measure_content_height(&[n + 1], true, w, scale) > one, "{n} at {scale}");
            }
        }
    }

    #[test]
    fn nothing_to_show_has_no_size_but_a_strip_or_pills_do() {
        assert_eq!(island_size(&[0; 10], &grid()), IslandSize::default());
        assert_eq!(island_size(&[], &grid()), IslandSize::default());
        let strip = island_size(&[0; 10], &IslandIn { head_h: 8.0, min_w: 40.0, ..grid() });
        assert_eq!((strip.w, strip.h, strip.spell_w), (40.0, 20.5, 0.0));
        assert!(island_size(&[0; 10], &IslandIn { meta_h: 19.0, min_w: 120.0, ..grid() }).h > 19.0);
    }

    #[test]
    fn stays_on_the_screen_and_makes_room_for_the_scrollbar() {
        let many = island_size(&[40; 10], &grid());
        assert_eq!(many.h, 720.0);
        assert_eq!(many.w, island_size(&[8], &grid()).w + 8.0);
        let narrow = island_size(&[40], &IslandIn { max_w: 200.0, per_line: 0, ..grid() });
        assert!(narrow.w <= 200.0 && narrow.h > island_size(&[1], &grid()).h);
        let list = IslandIn { compact: 0, row_w: 900.0, max_w: 300.0, ..grid() };
        assert_eq!(island_size(&[2], &list).w, 300.0);
    }

    #[test]
    fn the_corner_holds_still_while_the_island_grows() {
        for (grow, corner) in [(GROW_DOWN_RIGHT, [100.0, 100.0]), (GROW_DOWN_LEFT, [900.0, 100.0]),
                               (GROW_UP_RIGHT, [100.0, 600.0]), (GROW_UP_LEFT, [900.0, 600.0])] {
            for size in [[80.0, 50.0], [320.0, 240.0]] {
                let p = island_place(grow, corner, size, FULL, SCREEN);
                assert_eq!(p, island_place(GROW_AUTO, corner, size, FULL, SCREEN), "auto grows away from the near side");
                assert_eq!(island_corner(grow, [p.x, p.y, size[0], size[1]], SCREEN), corner);
                assert_eq!(island_corner(GROW_AUTO, [p.x, p.y, size[0], size[1]], SCREEN), corner);
            }
        }
    }

    #[test]
    fn is_pushed_back_from_the_edge_it_would_cross() {
        let p = island_place(GROW_DOWN_RIGHT, [1200.0, 500.0], [300.0, 400.0], [0.0, 0.0, 1280.0, 660.0], SCREEN);
        assert_eq!((p.x, p.y), (980.0, 260.0));
        let p = island_place(GROW_UP_LEFT, [100.0, 100.0], [300.0, 720.0], FULL, SCREEN);
        assert_eq!((p.x, p.y), (0.0, 0.0));
    }
}
