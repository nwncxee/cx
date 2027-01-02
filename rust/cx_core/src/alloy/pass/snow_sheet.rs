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
pub const MAX_DEPTH_M: f32 = 0.25;
/// The lumps: one to a cell at most, this many cells a side, and the triangles of one.
pub const LUMP_SIDE: i32 = 56;
pub const LUMP_TRIS: i32 = 8;
/// What the one draw runs over: six vertices to a cell of each grid, then the lumps'.
pub const VERTICES: i32 = 2 * CELLS * CELLS * 6 + LUMP_SIDE * LUMP_SIDE * LUMP_TRIS * 3;

/// The most places it keeps clear of snow, and the most heights of water. One spell lays down a dozen effects and more.
pub const ITEMS: usize = 64;
pub const WATERS: usize = 4;

/// Snow thinner than this has no surface of its own: the ground's shading shows it.
const MIN_DEPTH_M: f32 = 0.015;
/// Under this cover not even the deepest hollow closes, and nothing rises over the ground (`CxSnowRise`).
const MIN_COVER: f32 = 0.1;
/// What lies in a full hollow on the bank beside a road, as a share of what lies on even ground (`CxSnowMetres`).
const DEEPEST: f32 = 2.1;
/// Water planes this close in height are one plane.
const SAME_WATER_M: f32 = 0.05;
/// What is no taller than this and no wider (from its middle) lies about on the ground, and the snow would bury it.
const LOW_M: f32 = 0.6;
const SMALL_M: f32 = 0.8;
/// What ends under this height over its foot the snow covers whole, however wide it is.
const BURIED_M: f32 = 0.2;
/// Something flat and wider than this (from its middle) is a floor: the snow lies on it as on any ground.
const FLOOR_M: f32 = 12.0;
/// The map of the ground's height the vertices stand on: its texels and metres a side (`CX_SHEET_GROUND_M`), six texels to a cell
/// of the outer grid, which it moves by, so that a place keeps its texels when the map moves; how far down it reaches; and how
/// far over the focus, which is under most eaves and over all the ground the surface goes up to.
pub const GROUND_TEXELS: i32 = 1024;
pub const GROUND_SIDE_M: f32 = 38.4;
pub const GROUND_DEEP_M: f32 = 24.0;
const GROUND_OVER_M: f32 = 3.5;
/// How far the focus goes, along the ground and up or down, before the map is drawn anew.
const GROUND_SLACK_M: [f32; 2] = [4.0, 0.75];
/// Frames until it is drawn again where it lies, soon at first and then seldom, as a tile's mesh comes up after the tile does; and
/// how many it lies at least when the scenery changes.
const GROUND_AGAIN: [i64; 2] = [30, 960];
const GROUND_STIRRED: i64 = 8;
/// Sprites that cover less than this (from their middle) are not to be seen, or stand in the air.
const SPECK_M: f32 = 0.05;
/// A place that reaches no further than this out of another one needs no room of its own.
const INSIDE_M: f32 = 0.1;
/// A door sweeps at least this much of the snow away, and no more than that.
const DOOR_M: [f32; 2] = [0.4, 2.0];
/// A plane of water is flat to within this.
const FLAT_M: f32 = 0.5;
/// How far from the focus the surface is whole: half the outer grid, less its last cell and what it runs out over
/// (`CX_SHEET_FADE_M`).
const WHOLE_M: f32 = (0.5 * CELLS as f32 - 1.0) * OUTER_M - 1.2;
/// How far from the eye the grass counts on it (`CX_SNOW_SHEET_M`).
const EYE_M: f32 = 6.0;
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
    /// Where the camera stands.
    pub eye: [f32; 2],
}

/// What a [`SheetBox`] is of (C# mirror `RustAlloySheetKind`): a thing that can move, a door, and the sprites an effect's emitter
/// throws. Scenery is not among them, for snow buries what is low of it, nor an effect's own mesh, which rides on the snow.
pub const THING: u32 = 0;
pub const DOOR: u32 = 1;
pub const SPRITES: u32 = 2;

/// The world box of something on the ground, or of a part that is water (C# mirror `RustAlloySheetBox`, 28 bytes). That of
/// [`SPRITES`] runs from the foot of the object they belong to up to their emitter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SheetBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub kind: u32,
}

/// Where the surface lies this frame, as its compute stage takes it (C# mirror `RustAlloySheetPlan`, 1432 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// What is to stay clear of snow, seen from above: its middle and half its sides; and the heights of their feet.
    pub items: [[f32; 4]; ITEMS],
    pub item_z: [f32; ITEMS],
    /// How many of the items and of the waters there are.
    pub count: [i32; 2],
}

impl Default for SheetPlan {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            grid: [[0.0; 4]; 2],
            focus: [0.0; 4],
            area: [0.0; 4],
            water: [[0.0; 4]; WATERS],
            water_z: [0.0; WATERS],
            items: [[0.0; 4]; ITEMS],
            item_z: [0.0; ITEMS],
            count: [0; 2],
        }
    }
}

/// Does a frame asked for as `a` draw the surface?
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn draws(a: &SheetAsk) -> bool {
    let finite = a.focus.iter().chain(&a.extent).all(|v| v.is_finite());
    let deep = a.cover > MIN_COVER && a.cover * a.full_m * DEEPEST >= MIN_DEPTH_M;
    a.on != 0 && a.view != 0 && a.maps != 0 && finite && a.extent[0] > 0.0 && a.extent[1] > 0.0 && deep
}

/// Does the surface of a frame that [`draws`] it reach everywhere near the eye? The grass there is then left to it (`uSnowForm.w`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn round_eye(a: &SheetAsk) -> bool {
    let (x, y, room) = (a.eye[0] - a.focus[0], a.eye[1] - a.focus[1], WHOLE_M - EYE_M);
    x * x + y * y <= room * room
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

/// A place to keep clear of snow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spot {
    /// Seen from above: its middle and half its sides.
    at: [f32; 4],
    /// The height of its foot.
    z: f32,
    /// Large, so that it gives way to what was dropped and to what a spell laid down.
    late: bool,
    /// How far its edge is from the focus, squared.
    away: f32,
}

impl Spot {
    /// Is all of `o` in this one, or as good as all, and in the list no longer than it?
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn covers(&self, o: &Spot) -> bool {
        let inside = (0..2).all(|k| (self.at[k] - o.at[k]).abs() + o.at[k + 2] <= self.at[k + 2] + INSIDE_M);
        inside && (self.z - o.z).abs() < BURIED_M && (!self.late || o.late)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn before(&self, o: &Spot) -> bool {
        if self.late == o.late { self.away < o.away } else { o.late }
    }
}

/// The place `b` keeps clear of snow: a door's, or that of what the snow would cover whole. Nothing for what stands in the snow as
/// a tree does, for a floor, and for what is out of reach of `focus`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn spot(b: &SheetBox, focus: [f32; 3]) -> Option<Spot> {
    let mut half = [0.5 * (b.max[0] - b.min[0]), 0.5 * (b.max[1] - b.min[1])];
    let (wide, tall) = (half[0].max(half[1]), b.max[2] - b.min[2]);
    if !(half[0] >= 0.0 && half[1] >= 0.0 && wide > 0.0 && tall >= 0.0 && (wide + tall).is_finite()) {
        return None;
    }
    let small = wide <= SMALL_M;
    let flat = tall <= BURIED_M && wide <= FLOOR_M;
    let buried = match b.kind {
        DOOR => true,
        SPRITES => flat && wide >= SPECK_M,
        _ => flat || (small && tall <= LOW_M),
    };
    if b.kind == DOOR {
        // it sweeps as far as it is wide, to either side
        half = [wide.clamp(DOOR_M[0], DOOR_M[1]); 2];
    }
    let at = [b.min[0] + 0.5 * (b.max[0] - b.min[0]), b.min[1] + 0.5 * (b.max[1] - b.min[1]), half[0], half[1]];
    let gap = |k: usize| ((at[k] - focus[k]).abs() - half[k]).max(0.0);
    let away = gap(0) * gap(0) + gap(1) * gap(1);
    let late = b.kind == THING && !small;
    (buried && away < REACH_M * REACH_M).then_some(Spot { at, z: b.min[2], late, away })
}

/// Works out where the surface of a frame that [`draws`] it lies: round the focus, clear of the nearest of `things`, large
/// ones last, and of `waters`. Hot: allocates nothing.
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
    let mut kept = [Spot::default(); ITEMS];
    for o in things.iter().filter_map(|b| spot(b, a.focus)) {
        n = keep(&mut kept, n, o);
    }
    for (i, k) in kept[..n].iter().enumerate() {
        (p.items[i], p.item_z[i]) = (k.at, k.z);
    }
    for b in waters.iter().filter(|b| b.max[2] - b.min[2] < FLAT_M) {
        let area = [b.min[0], b.min[1], b.max[0], b.max[1]];
        w = join_water(&mut p.water, &mut p.water_z, w, area, 0.5 * (b.min[2] + b.max[2]), [x, y]);
    }
    p.count = [n as i32, w as i32];
    p
}

/// Puts `o` among the `n` of `kept`, which stay in order, in place of those it covers; the last goes when there is no room.
/// How many there are now.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn keep(kept: &mut [Spot], n: usize, o: Spot) -> usize {
    if kept[..n].iter().any(|k| k.covers(&o)) {
        return n;
    }
    let mut left = 0;
    for i in 0..n {
        if !o.covers(&kept[i]) {
            kept[left] = kept[i];
            left += 1;
        }
    }
    let at = kept[..left].iter().position(|k| o.before(k)).unwrap_or(left);
    if at == kept.len() {
        return left;
    }
    let end = (left + 1).min(kept.len());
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

/// Where the map of the ground's height lies and when it was drawn (C# mirror `RustAlloySheetGround`, 20 bytes); no draws is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SheetGround {
    /// Its corner, and the height its depths count from.
    pub at: [f32; 3],
    pub frame: i32,
    pub draws: i32,
}

/// Where the map of the ground goes for a surface round `focus` in frame `frame`, when `was` does not do: there is none, the
/// focus left its middle, the scenery changed (`stirred`), or it is due again.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ground_next(was: &SheetGround, focus: [f32; 3], frame: i32, stirred: bool) -> Option<SheetGround> {
    if !focus.iter().all(|v| v.is_finite()) {
        return None;
    }
    const HALF_M: f32 = 0.5 * GROUND_SIDE_M;
    const UNDER_M: f32 = GROUND_DEEP_M - GROUND_OVER_M;
    let away = |k: usize, mid: f32, slack: f32| !((focus[k] - was.at[k] - mid).abs() <= slack);
    let [along, up] = GROUND_SLACK_M;
    let moved = was.draws <= 0 || away(0, HALF_M, along) || away(1, HALF_M, along) || away(2, UNDER_M, up);
    let every = (GROUND_AGAIN[0] << (was.draws.clamp(1, 16) - 1)).min(GROUND_AGAIN[1]);
    let lain = i64::from(frame) - i64::from(was.frame);
    if !moved && (0..if stirred { GROUND_STIRRED } else { every }).contains(&lain) {
        return None;
    }
    let corner = |v: f32| lattice(v - HALF_M) as f32 * OUTER_M;
    // where it lies already it stays: only a move needs another place
    let at = if moved { [corner(focus[0]), corner(focus[1]), focus[2] - UNDER_M] } else { was.at };
    Some(SheetGround { at, frame, draws: was.draws.max(0).saturating_add(1) })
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
        eye: [35.0, 31.0],
    };

    #[test]
    fn a_frame_draws_the_surface_only_with_everything_it_needs() {
        assert!(draws(&ASK));
        assert!(draws(&SheetAsk { cover: 0.12, ..ASK }), "the hollows alone");
        for a in [
            SheetAsk { on: 0, ..ASK },
            SheetAsk { view: 0, ..ASK },
            SheetAsk { maps: 0, ..ASK },
            SheetAsk { cover: 0.08, ..ASK },
            SheetAsk { full_m: 0.007, ..ASK },
            SheetAsk { cover: f32::NAN, ..ASK },
            SheetAsk { focus: [f32::NAN, 0.0, 0.0], ..ASK },
            SheetAsk { extent: [0.0, 80.0], ..ASK },
            SheetAsk::default(),
        ] {
            assert!(!draws(&a), "{a:?}");
        }
    }

    #[test]
    fn the_surface_is_round_the_eye_only_when_all_of_that_is_in_reach() {
        assert!(round_eye(&ASK), "five metres behind the focus");
        assert!(round_eye(&SheetAsk { eye: [40.0, 24.3], ..ASK }));
        for eye in [[40.0, 24.0], [33.0, 31.0], [45.0, 36.0], [15.0, 31.0], [f32::NAN, 31.0]] {
            assert!(!round_eye(&SheetAsk { eye, ..ASK }), "{eye:?}");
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
        assert_eq!(p.focus, [40.0, 31.0, 2.0, MAX_DEPTH_M]);
        assert_eq!(p.area, [0.0, 0.0, 80.0, 80.0]);
        assert_eq!(p.count, [0, 0]);
    }

    #[test]
    fn of_too_many_objects_the_nearest_are_kept_nearest_first() {
        // eighty in a line, the far ones first
        let line: [SheetBox; 80] = core::array::from_fn(|i| thing(40.0 + (80 - i) as f32 * 0.25, 0.1, 0.3));
        let p = plan(&ASK, &line, &[]);
        assert_eq!(p.count[0], ITEMS as i32);
        for (i, o) in p.items.iter().enumerate() {
            assert!((o[0] - (40.0 + (i + 1) as f32 * 0.25)).abs() < 1e-4, "{i}: {o:?}");
        }
        assert_eq!(plan(&ASK, &[thing(70.0, 0.1, 0.2)], &[]).count[0], 0, "out of reach");
    }

    #[test]
    fn what_is_large_gives_way_to_what_was_dropped_and_to_spells() {
        // more rugs than there is room for, then a bag and a spell further off than all of them
        let mut all: [SheetBox; ITEMS + 2] = core::array::from_fn(|i| thing(40.0 + i as f32 * 0.2, 1.0, 0.02));
        all[ITEMS] = thing(56.0, 0.3, 0.3);
        all[ITEMS + 1] = SheetBox { kind: SPRITES, ..thing(58.5, 1.5, 0.04) };
        let p = plan(&ASK, &all, &[]);
        assert_eq!(p.count[0], ITEMS as i32);
        let first = [56.0, 58.5, 40.0];
        assert!(p.items.iter().zip(first).all(|(o, x)| (o[0] - x).abs() < 1e-3), "{:?}", &p.items[..3]);
    }

    #[test]
    fn what_lies_in_another_takes_no_room() {
        let (wide, in_it) = (SheetBox { kind: SPRITES, ..thing(41.0, 3.0, 0.04) }, thing(42.0, 0.3, 0.3));
        for both in [[wide, in_it], [in_it, wide]] {
            let p = plan(&ASK, &both, &[]);
            assert_eq!((p.count[0], p.items[0]), (1, [41.0, 31.0, 3.0, 3.0]));
        }
        let rug = SheetBox { kind: THING, ..wide };
        assert_eq!(plan(&ASK, &[rug, in_it], &[]).count[0], 2, "the rug may yet give way, and the bag stays");
        let above = SheetBox { min: [41.7, 30.7, 5.0], max: [42.3, 31.3, 5.3], kind: THING };
        assert_eq!(plan(&ASK, &[wide, above], &[]).count[0], 2, "another storey");
    }

    #[test]
    fn a_bag_and_a_door_stay_clear_and_a_barrel_stands_in_the_snow() {
        let door = SheetBox { min: [43.9, 31.0, 2.0], max: [44.1, 33.2, 4.6], kind: DOOR };
        assert_eq!(clear(&[thing(40.5, 0.3, 0.4), thing(40.6, 0.4, 1.2), door]), [[40.5, 31.0, 0.3, 0.3], [44.0, 32.1, 1.1, 1.1]]);
        // a thing with no geometry has its box inside out, or none yet
        let none = SheetBox { min: [1.0; 3], max: [-1.0; 3], kind: DOOR };
        assert!(clear(&[none, SheetBox { max: [f32::NAN; 3], ..none }, SheetBox::default()]).is_empty());
    }

    #[test]
    fn what_is_nearly_flat_stays_clear_however_wide_and_a_floor_does_not() {
        // a rune circle eight metres wide; a rug; a low wall; a whole floor
        assert_eq!(clear(&[thing(40.0, 4.0, 0.01)]), [[40.0, 31.0, 4.0, 4.0]]);
        let rug = SheetBox { min: [38.0, 30.5, 2.0], max: [42.0, 31.5, 2.02], kind: THING };
        assert_eq!(clear(&[rug]), [[40.0, 31.0, 2.0, 0.5]]);
        assert!(clear(&[thing(40.0, 4.0, 0.5), thing(40.0, 15.0, 0.01)]).is_empty());
    }

    #[test]
    fn sprites_near_the_ground_stay_clear_and_those_over_it_do_not_ask() {
        // grease, seven metres of sprite four centimetres up; a glow at a man's knee; a point of light
        let sprites = |half: f32, up: f32| SheetBox { kind: SPRITES, ..thing(41.0, half, up) };
        assert_eq!(clear(&[sprites(3.0, 0.04)]), [[41.0, 31.0, 3.0, 3.0]]);
        assert!(clear(&[sprites(0.5, 0.45), sprites(0.0, 0.0), sprites(0.02, 0.0)]).is_empty());
        let sunk = SheetBox { min: [40.0, 30.0, 1.99], max: [42.0, 32.0, 2.0], kind: SPRITES };
        assert_eq!(clear(&[sunk]), [[41.0, 31.0, 1.0, 1.0]], "dust that starts a hair under the floor");
    }

    /// What the plan keeps clear of `things`, to the millimetre.
    fn clear(things: &[SheetBox]) -> Vec<[f32; 4]> {
        let p = plan(&ASK, things, &[]);
        assert!(p.item_z[..p.count[0] as usize].iter().all(|z| (z - 2.0).abs() < 0.02));
        p.items[..p.count[0] as usize].iter().map(|o| o.map(|v| (v * 1000.0).round() / 1000.0)).collect()
    }

    /// A thing `half` wide from its middle at `x`, `tall` high, standing at the focus's height.
    fn thing(x: f32, half: f32, tall: f32) -> SheetBox {
        SheetBox { min: [x - half, 31.0 - half, 2.0], max: [x + half, 31.0 + half, 2.0 + tall], kind: THING }
    }

    #[test]
    fn water_of_one_height_is_one_box_and_a_fifth_height_has_no_room() {
        let tile = |x: f32, z: f32| SheetBox { min: [x, 20.0, z], max: [x + 10.0, 30.0, z], kind: THING };
        let fall = SheetBox { max: [50.0, 30.0, 8.0], ..tile(40.0, 2.0) };
        let p = plan(&ASK, &[], &[tile(30.0, -1.0), tile(40.0, -1.01), tile(40.0, 0.5), tile(900.0, 3.0), fall]);
        assert_eq!(p.count[1], 2);
        assert_eq!((p.water[0], p.water_z[0]), ([30.0, 20.0, 50.0, 30.0], -1.0));
        assert_eq!(p.water_z[1], 0.5);
        let many: [_; 6] = core::array::from_fn(|i| tile(40.0, i as f32));
        assert_eq!(plan(&ASK, &[], &many).count[1], WATERS as i32);
    }

    /// A map drawn at `ASK`'s focus in frame 100.
    fn drawn() -> SheetGround {
        ground_next(&SheetGround::default(), ASK.focus, 100, false).expect("there was none")
    }

    #[test]
    fn the_map_of_the_ground_is_drawn_again_only_for_a_reason() {
        let was = drawn();
        assert_eq!((was.frame, was.draws), (100, 1));
        let next = |by: [f32; 3], frame: i32, stirred: bool| ground_next(&was, core::array::from_fn(|k| ASK.focus[k] + by[k]), frame, stirred);
        assert_eq!(next([3.0, -3.0, 0.5], 101, false), None, "within its slack");
        for by in [[4.5, 0.0, 0.0], [0.0, -4.5, 0.0], [0.0, 0.0, 0.9], [0.0, 0.0, -0.9], [500.0, 0.0, 0.0]] {
            assert!(next(by, 101, false).is_some_and(|n| n.at != was.at), "{by:?}");
        }
        assert_eq!((next([0.0; 3], 103, true), next([0.0; 3], 129, false)), (None, None), "it waits for the scenery to settle");
        for (frame, stirred) in [(108, true), (130, false), (3, false)] {
            assert_eq!(next([1.0, 1.0, 0.1], frame, stirred), Some(SheetGround { at: was.at, frame, draws: 2 }), "where it lies");
        }
        assert_eq!(next([f32::NAN, 0.0, 0.0], 500, true), None);
        let late = SheetGround { draws: i32::MAX, ..was };
        assert_eq!(ground_next(&late, ASK.focus, 1059, false), None);
        assert_eq!(ground_next(&late, ASK.focus, 1060, false), Some(SheetGround { frame: 1060, ..late }));
    }

    #[test]
    fn the_map_of_the_ground_holds_all_the_surface_reads_and_moves_by_whole_texels() {
        let (was, texel) = (drawn(), GROUND_SIDE_M / GROUND_TEXELS as f32);
        assert!((OUTER_M / texel - 6.0).abs() < 1e-3);
        // as far from its middle as the focus gets, with the three cells a vertex looks past itself for a ledge
        for by in [-GROUND_SLACK_M[0], GROUND_SLACK_M[0]] {
            let [_, outer] = grids([ASK.focus[0] + by, ASK.focus[1]]);
            assert!(outer[0] - 3.0 * OUTER_M > was.at[0] && outer[0] + (CELLS + 3) as f32 * OUTER_M < was.at[0] + GROUND_SIDE_M, "{by}");
        }
        let (foot, top) = (was.at[2], was.at[2] + GROUND_DEEP_M);
        assert!(top - GROUND_SLACK_M[1] > ASK.focus[2] + 1.5 + 0.08 * WHOLE_M && foot < ASK.focus[2] - 10.0);
        let moved = ground_next(&was, [ASK.focus[0] + 7.1, ASK.focus[1], ASK.focus[2]], 101, false).expect("it left the middle");
        let texels = (moved.at[0] - was.at[0]) / texel;
        assert!((texels - texels.round()).abs() < 1e-2 && texels > 100.0, "{texels}");
    }
}
