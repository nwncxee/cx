//! The near snow surface's decisions (`cx_alloy::snow_sheet` records its stage; this is what it decides with): whether a
//! frame draws it, where its two grids of vertices lie, and which small objects and planes of water near it it keeps clear
//! of. The shaders' side of these numbers is `cx_snowsheet.glsl` and `cx_snowsheet_v.glsl`. Plain floats, so the tests here
//! hold it rather than Verus.

/// Cells and vertices along a grid's side (`CX_SHEET_CELLS`, `CX_SHEET_VERTS`).
pub const CELLS: i32 = 126;
pub const VERTS: i32 = CELLS + 1;
/// The image the vertices are worked out into: the two grids side by side, and under them a row that says where they lie.
pub const IMAGE_W: i32 = 2 * VERTS;
pub const IMAGE_H: i32 = VERTS + 1;
/// Texels one workgroup of the stage covers along each side.
pub const GROUP: i32 = 8;
/// A cell of the inner grid and of the outer one, in metres: 9.45 m and 28.35 m across.
pub const INNER_M: f32 = 0.075;
pub const OUTER_M: f32 = 0.225;
/// The deepest the snow stands over the ground, in metres.
pub const MAX_DEPTH_M: f32 = 0.15;
/// The lumps: one to a cell at most, this many cells a side, and the triangles of one.
pub const LUMP_SIDE: i32 = 56;
pub const LUMP_TRIS: i32 = 8;
/// What the one draw runs over: six vertices to a cell of each grid, then the lumps'.
pub const VERTICES: i32 = 2 * CELLS * CELLS * 6 + LUMP_SIDE * LUMP_SIDE * LUMP_TRIS * 3;

/// The most small objects and heights of water the surface keeps clear of.
pub const ITEMS: usize = 24;
pub const WATERS: usize = 4;

/// Snow thinner than this has no surface of its own: the ground's shading shows it.
const MIN_DEPTH_M: f32 = 0.015;
/// The cover the surface begins to rise at (`CX_SHEET_RISE`).
const MIN_COVER: f32 = 0.35;
/// Water planes this close in height are one plane.
const SAME_WATER_M: f32 = 0.05;
/// What is no taller than this and no wider (from its middle) lies about on the ground, and the snow would bury it.
const LOW_M: f32 = 0.6;
const SMALL_M: f32 = 0.8;
/// A door sweeps at least this much of the snow away, and no more than that.
const DOOR_M: [f32; 2] = [0.4, 2.0];
/// A plane of water is flat to within this.
const FLAT_M: f32 = 0.5;
/// How far from the focus anything can matter: half the outer grid, along its diagonal.
const REACH_M: f32 = 0.5 * 1.4143 * (CELLS as f32) * OUTER_M;

/// What the shim asks with (C# mirror `RustAlloySheetAsk`, 40 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SheetAsk {
    /// What the camera looks at, which the grids follow.
    pub focus: [f32; 3],
    /// How much of the ground the snow covers, and how deep it lies at full cover (m).
    pub cover: f32,
    pub full_m: f32,
    /// The area's far corner; its near one is the origin.
    pub extent: [f32; 2],
    /// The setting is on.
    pub on: u8,
    /// The frame is the player's own view of a lit world, with a depth prepass to lay the surface into.
    pub view: u8,
    /// The cover map and the snow field hold this frame's.
    pub maps: u8,
    pub _pad: u8,
    pub _pad2: [u32; 2],
}

/// The world box of a thing that can move, or of a part that is water (C# mirror `RustAlloySheetBox`, 28 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SheetBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// It is a door.
    pub door: u32,
}

/// Where the surface lies this frame, as its compute stage takes it (C# mirror `RustAlloySheetPlan`, 536 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SheetPlan {
    /// The inner and the outer grid: the corner (xy) and the side of a cell.
    pub grid: [[f32; 4]; 2],
    /// The focus, and the deepest the snow stands (m).
    pub focus: [f32; 4],
    /// The area's two corners.
    pub area: [f32; 4],
    /// The boxes water lies in (two corners each), and its height in each.
    pub water: [[f32; 4]; WATERS],
    pub water_z: [f32; WATERS],
    /// What lies nearest the focus and is to stay clear of snow: its foot and its radius.
    pub items: [[f32; 4]; ITEMS],
    /// How many of the items and of the waters there are.
    pub count: [i32; 2],
}

/// Does a frame asked for as `a` draw the surface?
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn draws(a: &SheetAsk) -> bool {
    let finite = a.focus.iter().chain(&a.extent).all(|v| v.is_finite());
    let deep = a.cover > MIN_COVER && a.cover * a.full_m >= MIN_DEPTH_M;
    a.on != 0 && a.view != 0 && a.maps != 0 && finite && a.extent[0] > 0.0 && a.extent[1] > 0.0 && deep
}

/// The cell of the outer grid's lattice `at` lies in.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lattice(at: f32) -> i32 {
    let q = at / OUTER_M;
    let n = q as i32;
    if (n as f32) > q { n - 1 } else { n }
}

/// The two grids round `focus`. Both move a whole cell of the outer one at a time, so that a vertex is at one place of the
/// world for as long as it is in reach, and the inner one's edge runs along vertices of the outer.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grids(focus: [f32; 2]) -> [[f32; 4]; 2] {
    let at = |half: i32, cell: f32| {
        [(lattice(focus[0]) - half) as f32 * OUTER_M, (lattice(focus[1]) - half) as f32 * OUTER_M, cell, 0.0]
    };
    [at(CELLS / 6, INNER_M), at(CELLS / 2, OUTER_M)]
}

/// The foot and the radius `b` keeps clear of snow: a door, or what lies about on the ground. Nothing for a thing that stands in
/// the snow as a tree does.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn foot(b: &SheetBox) -> Option<[f32; 4]> {
    let half = [0.5 * (b.max[0] - b.min[0]), 0.5 * (b.max[1] - b.min[1])];
    let (wide, tall) = (half[0].max(half[1]), b.max[2] - b.min[2]);
    let whole = half[0] >= 0.0 && half[1] >= 0.0 && tall >= 0.0 && (wide + tall).is_finite();
    let radius = if b.door != 0 { wide.clamp(DOOR_M[0], DOOR_M[1]) } else { wide };
    let low = b.door != 0 || (tall <= LOW_M && wide <= SMALL_M);
    (whole && low).then_some([b.min[0] + half[0], b.min[1] + half[1], b.min[2], radius])
}

/// Works out where the surface of a frame that [`draws`] it lies: round the focus, clear of the nearest of `things` and of
/// `waters`. Hot: allocates nothing.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn plan(a: &SheetAsk, things: &[SheetBox], waters: &[SheetBox]) -> SheetPlan {
    let [x, y, z] = a.focus;
    let mut p = SheetPlan {
        grid: grids([x, y]),
        focus: [x, y, z, MAX_DEPTH_M],
        area: [0.0, 0.0, a.extent[0], a.extent[1]],
        ..SheetPlan::default()
    };
    let (mut n, mut w) = (0, 0);
    for o in things.iter().filter_map(foot) {
        n = keep_nearest(&mut p.items, n, o, a.focus);
    }
    for b in waters.iter().filter(|b| b.max[2] - b.min[2] < FLAT_M) {
        let area = [b.min[0], b.min[1], b.max[0], b.max[1]];
        w = join_water(&mut p.water, &mut p.water_z, w, area, 0.5 * (b.min[2] + b.max[2]), [x, y]);
    }
    p.count = [n as i32, w as i32];
    p
}

/// How far `o` lies from `focus`, squared, or nothing when it is out of reach.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn away(o: [f32; 4], focus: [f32; 3]) -> Option<f32> {
    let (x, y, far) = (o[0] - focus[0], o[1] - focus[1], REACH_M + o[3]);
    let d = x * x + y * y;
    (d < far * far).then_some(d)
}

/// Puts `o` among the `n` of `kept`, which stay in order of their distance from `focus`; the farthest goes when there is no
/// room. How many there are now.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn keep_nearest(kept: &mut [[f32; 4]], n: usize, o: [f32; 4], focus: [f32; 3]) -> usize {
    let Some(d) = away(o, focus) else { return n };
    let at = kept[..n].iter().position(|k| away(*k, focus).is_none_or(|e| d < e)).unwrap_or(n);
    if at == kept.len() {
        return n;
    }
    let end = (n + 1).min(kept.len());
    kept.copy_within(at..end - 1, at + 1);
    kept[at] = o;
    end
}

/// Joins a plane of water to the `n` there are: to the box of the same height, or as one of its own while there is room. How
/// many there are now. One out of reach of the focus is left out.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn join_water(boxes: &mut [[f32; 4]], z: &mut [f32], n: usize, b: [f32; 4], height: f32, focus: [f32; 2]) -> usize {
    let near = |lo: f32, hi: f32, f: f32| lo < f + REACH_M && hi > f - REACH_M;
    if !(near(b[0], b[2], focus[0]) && near(b[1], b[3], focus[1]) && height.is_finite()) {
        return n;
    }
    if let Some(i) = z[..n].iter().position(|&have| (have - height).abs() < SAME_WATER_M) {
        let o = boxes[i];
        boxes[i] = [o[0].min(b[0]), o[1].min(b[1]), o[2].max(b[2]), o[3].max(b[3])];
        return n;
    }
    if n == boxes.len() {
        return n;
    }
    (boxes[n], z[n]) = (b, height);
    n + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASK: SheetAsk = SheetAsk {
        focus: [40.0, 31.0, 2.0],
        cover: 1.0,
        full_m: 0.1,
        extent: [80.0, 80.0],
        on: 1,
        view: 1,
        maps: 1,
        _pad: 0,
        _pad2: [0; 2],
    };

    #[test]
    fn a_frame_draws_the_surface_only_with_everything_it_needs() {
        assert!(draws(&ASK));
        for a in [
            SheetAsk { on: 0, ..ASK },
            SheetAsk { view: 0, ..ASK },
            SheetAsk { maps: 0, ..ASK },
            SheetAsk { cover: 0.3, ..ASK },
            SheetAsk { full_m: 0.01, ..ASK },
            SheetAsk { cover: f32::NAN, ..ASK },
            SheetAsk { focus: [f32::NAN, 0.0, 0.0], ..ASK },
            SheetAsk { extent: [0.0, 80.0], ..ASK },
            SheetAsk::default(),
        ] {
            assert!(!draws(&a), "{a:?}");
        }
    }

    #[test]
    fn the_grids_stand_still_within_a_cell_and_move_whole_cells() {
        let at = grids([10.0, -3.0]);
        assert_eq!(at, grids([10.05, -3.05]), "the focus has not left its cell");
        for step in 1..200 {
            let moved = grids([10.0 + step as f32 * 0.031, -3.0]);
            for (was, now) in at.iter().zip(moved) {
                let cells = (now[0] - was[0]) / OUTER_M;
                assert!((cells - cells.round()).abs() < 1e-3, "{cells} cells");
                assert_eq!(was[1], now[1]);
            }
        }
    }

    #[test]
    fn the_focus_is_in_the_middle_of_both_grids_on_either_side_of_the_origin() {
        for f in [0.0, 0.1, -0.1, 7.03, -12.4, 311.9] {
            for g in grids([f, f]) {
                let middle = g[0] + 0.5 * CELLS as f32 * g[2];
                assert!((f - middle).abs() <= OUTER_M + 1e-3, "{f} against {middle}");
            }
        }
    }

    #[test]
    fn the_inner_grid_ends_on_vertices_of_the_outer() {
        let [inner, outer] = grids([123.4, 56.7]);
        for k in 0..2 {
            for edge in [inner[k], inner[k] + CELLS as f32 * inner[2]] {
                let cells = (edge - outer[k]) / outer[2];
                assert!((cells - cells.round()).abs() < 1e-3, "{cells}");
            }
        }
    }

    #[test]
    fn the_plan_holds_the_depth_cap_and_the_area() {
        let p = plan(&ASK, &[], &[]);
        assert_eq!(p.focus, [40.0, 31.0, 2.0, 0.15]);
        assert_eq!(p.area, [0.0, 0.0, 80.0, 80.0]);
        assert_eq!(p.count, [0, 0]);
    }

    #[test]
    fn of_too_many_objects_the_nearest_are_kept_nearest_first() {
        // forty in a line, the far ones first
        let line: [SheetBox; 40] = core::array::from_fn(|i| thing(40.0 + (40 - i) as f32 * 0.25, 0.1, 0.2));
        let p = plan(&ASK, &line, &[]);
        assert_eq!(p.count[0], ITEMS as i32);
        for (i, o) in p.items.iter().enumerate() {
            assert!((o[0] - (40.0 + (i + 1) as f32 * 0.25)).abs() < 1e-4, "{i}: {o:?}");
        }
        assert_eq!(plan(&ASK, &[thing(70.0, 0.1, 0.2)], &[]).count[0], 0, "out of reach");
    }

    #[test]
    fn a_bag_and_a_door_stay_clear_and_a_barrel_stands_in_the_snow() {
        let door = SheetBox { door: 1, ..thing(41.0, 1.1, 2.6) };
        let p = plan(&ASK, &[thing(40.5, 0.3, 0.4), thing(40.6, 0.4, 1.2), thing(40.7, 3.0, 0.1), door], &[]);
        assert_eq!(p.count[0], 2);
        for (got, want) in p.items.iter().zip([[40.5, 31.0, 2.0, 0.3], [41.0, 31.0, 2.0, 1.1]]) {
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4), "{got:?}");
        }
        // a thing with no geometry has its box inside out
        let none = SheetBox { min: [1.0e9; 3], max: [-1.0e9; 3], door: 1 };
        assert_eq!(plan(&ASK, &[none, SheetBox { max: [f32::NAN; 3], ..none }], &[]).count[0], 0);
    }

    /// A thing `half` wide from its middle at `x`, `tall` high, standing at the focus's height.
    fn thing(x: f32, half: f32, tall: f32) -> SheetBox {
        SheetBox { min: [x - half, 31.0 - half, 2.0], max: [x + half, 31.0 + half, 2.0 + tall], door: 0 }
    }

    #[test]
    fn water_of_one_height_is_one_box_and_a_fifth_height_has_no_room() {
        let tile = |x: f32, z: f32| SheetBox { min: [x, 20.0, z], max: [x + 10.0, 30.0, z], door: 0 };
        let fall = SheetBox { max: [50.0, 30.0, 8.0], ..tile(40.0, 2.0) };
        let p = plan(&ASK, &[], &[tile(30.0, -1.0), tile(40.0, -1.01), tile(40.0, 0.5), tile(900.0, 3.0), fall]);
        assert_eq!(p.count[1], 2);
        assert_eq!((p.water[0], p.water_z[0]), ([30.0, 20.0, 50.0, 30.0], -1.0));
        assert_eq!(p.water_z[1], 0.5);
        let many: [_; 6] = core::array::from_fn(|i| tile(40.0, i as f32));
        assert_eq!(plan(&ASK, &[], &many).count[1], WATERS as i32);
    }
}
