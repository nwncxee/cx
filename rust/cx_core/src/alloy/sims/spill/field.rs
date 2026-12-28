//! The film on the ground. A sheet is a captured piece of floor, [`SHEET`] cells a side; a page is [`PAGE`] cells of one
//! that hold fluid. Each page keeps a rim of one cell round its own, copied from its neighbours between the phases of a
//! step, so the phases never look past the page they work on.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::prints::Step;
use super::table::Matter;
use crate::math::scalar::{floor_f32, sqrt_f32};

/// A cell's side, m.
pub const CELL: f32 = 0.01;
/// Cells a page is wide.
pub const PAGE: usize = 128;
/// A page's row with its rim.
pub const ROW: usize = PAGE + 2;
/// Cells of a page with its rim.
pub const CELLS: usize = ROW * ROW;
/// Pages a sheet is wide.
const SHEET_PAGES: i32 = 4;
/// Cells a captured sheet is wide.
pub const SHEET: usize = PAGE * SHEET_PAGES as usize;
/// How far a sheet looks over the fluid that asked for it, and how far down it sees, m.
pub const SHEET_HEAD: f32 = 0.4;
pub const SHEET_DEPTH: f32 = 12.0;
pub const SHEETS_MAX: usize = 32;
/// Pages the ground may take, and each wall; the renderer counts them on from one another.
pub const FLOOR_PAGES: usize = 160;
pub const WALL_PAGES: usize = 12;
pub const WALL_SHEETS: usize = 4;
pub const WALLS_MAX: usize = 8;
pub const PAGES_MAX: usize = FLOOR_PAGES + WALLS_MAX * WALL_PAGES;

const GRAVITY: f32 = 9.81;
/// The farthest the film runs in one of its steps, m.
const FASTEST: f32 = 0.8 * CELL;
/// The film moves once this much time has passed, s: every other step of what flies.
const FLOWS: f32 = 1.0 / 70.0;
/// A cell with less than this is dry, m.
const DRY: f32 = 1e-5;
/// A film this deep has a surface of its own, m; a thinner one follows the stone.
const HAS_SKIN: f32 = 5e-5;
/// The film a stain is left by, m.
const STAINS: f32 = 2e-5;
/// A page whose fluxes all stay under this for [`QUIET`] seconds sleeps, m2/s.
const STILL: f32 = 6e-7;
const QUIET: f32 = 0.75;
/// Drying, soaking and fading run this often, s.
const SLOW: f32 = 0.25;
/// The bed where the capture met nothing, and the bed of a rim with no page behind it.
const VOID: f32 = -1e3;
const CLIFF: f32 = 1e6;

/// Half the width of the widest gap that counts as a crevice, in cells.
const GAP: usize = 5;
/// How far from a crevice the ground is a stone's top, in cells.
const STONE: usize = 24;
/// How fast a stone sheds the stain of what ran off it, 1/s, and the film it counts as run off by, m.
const SHEDS: f32 = 0.08;
const RUN_OFF: f32 = 4e-4;
/// Where the floor under a gap's rim starts to be a crevice, and from where on it is wholly one, m.
const CREVICE: [f32; 2] = [0.0015, 0.005];
/// What the sides of a joint and the grain of the stone take off a flow beyond its own friction, 1/s: a puddle does not slosh.
const SLOSHES: f32 = 3.0;
/// What a crevice takes off the fluid's drag, and off the head its front needs.
const LEADS: f32 = 0.97;
const DRAWS: f32 = 0.5;
/// The head a fluid needs over a stone's edge to climb it out of a crevice, m: it runs on along the crevice first.
const CLIMB: f32 = 0.004;

/// How far a sole gives, m: that far into a crevice it still touches what stands there.
const GIVES: f32 = 0.008;
/// The share of the film under a sole that it presses out from under itself.
const PRESSES: f32 = 0.7;
/// How far the floor may lie from where a foot is said to be, m.
const STANDS: f32 = 0.3;
/// Pages that marks leave to what is poured.
const SPARED: usize = 32;

/// What a foot came down in.
#[derive(Clone, Copy, Debug)]
pub(super) struct Dip {
    /// The film it met, m, where it met most of it.
    pub deep: f32,
    /// The share of the sole that is wet.
    pub share: f32,
    pub row: u8,
}

/// What became of a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Trod {
    Done,
    /// Its floor is being captured.
    Waits,
}

/// A triangle, in world metres.
pub type Tri = [[f32; 3]; 3];
/// A steep triangle is a wall where it starts under this and ends over that above the floor, m.
const WALL_FOOT: f32 = 0.03;
const WALL_HEAD: f32 = 0.10;

/// On a wall the film's own weight pulls it along the surface. What evens it out there is the pull of its skin, which acts as
/// this share of the weight across it.
const EVENS: f32 = 0.12;
/// How much of a front's head a film needs on a wall to run on down, and to spread sideways.
const RUNS: f32 = 0.34;
const WIDENS: f32 = 1.1;
/// How much harder it runs there than its viscosity says: it dries as it goes. And how unevenly it wets one, by the hand's
/// breadth of cells, which is what parts a sheet into runs.
const DRAGS: f32 = 3.0;
const UNEVEN: (f32, f32) = (0.45, 2.1);
/// What a stone that stands out of a wall holds back, by how far it does.
const LEDGE: f32 = 0.25;
/// The film that stays on a wall, in those that stay on the ground.
const CLINGS: f32 = 1.8;
/// What gathers under an edge before it falls, m3.
const HANGS: f32 = 4e-8;
/// Squares a side of a sheet its walls are sorted into.
const BINS: usize = 16;

/// A piece of floor to capture from above: [`SHEET`] cells a side from `x`, `y`, from `top` down [`SHEET_DEPTH`]. For a wall
/// `over` is the way out of it, and x, y and top count from `origin`: to the right along it, up, and out.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetAsk {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub top: f32,
    pub origin: [f32; 3],
    pub over: [f32; 2],
}

/// What ran off a wall: the cell it left, how far out that stands, m, and what it is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fall {
    pub cell: [i32; 2],
    pub out: f32,
    pub volume: f32,
    pub row: u8,
}

/// What lies under a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Floor {
    /// The fluid's surface, or the ground's where there is none.
    At(f32),
    Void,
    /// Not captured yet, or no room to.
    Unknown,
}

/// One cell as the renderer reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// World height of the fluid's surface; under the ground where the cell is dry, so the shore falls between cells.
    pub surface: f32,
    /// Film in 1/64 mm in the low 16 bits, then the stain in 8 bits and the row in 8.
    pub packed: u32,
}

/// How long a captured floor is taken for what stands there, once somebody pours anew, s.
const STALE: f32 = 1.0;
/// Ground kinds a side of a sheet, each for the square of [`SHEET`] / [`KINDS`] cells round its middle.
pub const KINDS: usize = 16;
/// How fast sand takes a film in, m/s, and by how much sooner a stain on it is gone.
const DRINKS: f32 = 1.6e-4;
const BLEACHES: f32 = 4.0;

/// How a piece of ground takes a fluid in, 255 for sand, 0 for stone. The kinds are the footprints' (C# `PrintKind`), and
/// `GRASS` for the grass, which takes none.
fn thirst(kind: u8) -> u8 {
    use crate::alloy::pass::env::types::{PRINT_KIND_DIRT, PRINT_KIND_MUD, PRINT_KIND_SAND, PRINT_KIND_SNOW};
    match kind {
        PRINT_KIND_SAND => 255,
        PRINT_KIND_DIRT => 180,
        PRINT_KIND_SNOW => 150,
        GRASS => 130,
        PRINT_KIND_MUD => 50,
        _ => 0,
    }
}

/// See [`thirst`].
pub const GRASS: u8 = 250;

struct Sheet {
    id: u32,
    at: [i32; 2],
    top: f32,
    asked: bool,
    /// How far along it on its second axis whoever asked for it was, m.
    by: f32,
    /// Empty until the capture lands.
    bed: Vec<f32>,
    /// See [`crevices`].
    gap: Vec<i8>,
    /// See [`thirst`]; empty where nothing is thirsty.
    dry: Vec<u8>,
    /// Seconds since it landed.
    old: f32,
    /// The steep triangles there, and which of them reach into each of its [`BINS`] squared squares.
    walls: Vec<Tri>,
    bins: Vec<Vec<u32>>,
}

impl Sheet {
    /// How thirsty a cell is, run on evenly between the middles of the squares.
    fn thirst_at(&self, x: usize, y: usize) -> u8 {
        const SQUARE: f32 = (SHEET / KINDS) as f32;
        let along = |v: usize| {
            let t = ((v as f32 + 0.5) / SQUARE - 0.5).clamp(0.0, (KINDS - 1) as f32);
            (t as usize, (t as usize + 1).min(KINDS - 1), t - (t as usize) as f32)
        };
        let ((x0, x1, tx), (y0, y1, ty)) = (along(x), along(y));
        let of = |x: usize, y: usize| self.dry[y * KINDS + x] as f32;
        let row = |y: usize| of(x0, y) + (of(x1, y) - of(x0, y)) * tx;
        (row(y0) + (row(y1) - row(y0)) * ty + 0.5) as u8
    }

    /// Sorts the walls by where they stand.
    fn sort(&mut self, walls: &[Tri]) {
        self.walls = walls.to_vec();
        self.bins = alloc::vec![Vec::new(); if walls.is_empty() { 0 } else { BINS * BINS }];
        let (from, side) = (self.at.map(|v| v as f32 * SHEET as f32 * CELL), (SHEET / BINS) as f32 * CELL);
        for (i, t) in walls.iter().enumerate() {
            let of = |k: usize, v: f32| floor_f32((v - from[k]) / side).clamp(0.0, (BINS - 1) as f32) as usize;
            let (x0, x1) = (of(0, t[0][0].min(t[1][0]).min(t[2][0]) - 0.01), of(0, t[0][0].max(t[1][0]).max(t[2][0]) + 0.01));
            let (y0, y1) = (of(1, t[0][1].min(t[1][1]).min(t[2][1]) - 0.01), of(1, t[0][1].max(t[1][1]).max(t[2][1]) + 0.01));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.bins[y * BINS + x].push(i as u32);
                }
            }
        }
    }

    /// Closes the cells a steep triangle stands in: those where it reaches from the floor to over a step's height.
    fn wall(&mut self, t: &Tri) {
        let from = self.at.map(|v| v as f32 * SHEET as f32 * CELL);
        let flat = |a: [f32; 3], b: [f32; 3]| [b[0] - a[0], b[1] - a[1]];
        let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
        let length = |d: [f32; 2]| sqrt_f32(d[0] * d[0] + d[1] * d[1]);
        let Some(d) = edges.iter().map(|&(a, b)| flat(a, b)).max_by(|a, b| length(*a).total_cmp(&length(*b))) else { return };
        let l = length(d);
        if !(l > 1e-6 && l < 1e3) {
            return;
        }
        let d = [d[0] / l, d[1] / l];
        let along = |p: [f32; 3]| (p[0] - t[0][0]) * d[0] + (p[1] - t[0][1]) * d[1];
        let ends = t.map(along);
        let (lo, hi) = (ends[0].min(ends[1]).min(ends[2]), ends[0].max(ends[1]).max(ends[2]));
        // half a cell at a time, so the row of closed cells has no gap a face could pass
        let steps = ((hi - lo) / (0.5 * CELL)) as usize + 1;
        for k in 0..=steps {
            let at = lo + (hi - lo) * k as f32 / steps as f32;
            let (mut low, mut high) = (None::<[f32; 3]>, None::<[f32; 3]>);
            for (a, b) in edges {
                let (sa, sb) = (along(a), along(b));
                if (at - sa) * (at - sb) > 1e-9 {
                    continue;
                }
                let part = if (sb - sa).abs() < 1e-6 { [0.0, 1.0] } else { [((at - sa) / (sb - sa)).clamp(0.0, 1.0); 2] };
                for f in part {
                    let p: [f32; 3] = core::array::from_fn(|i| a[i] + (b[i] - a[i]) * f);
                    low = low.filter(|q| q[2] <= p[2]).or(Some(p));
                    high = high.filter(|q| q[2] >= p[2]).or(Some(p));
                }
            }
            let (Some(low), Some(high)) = (low, high) else { continue };
            for p in [low, high] {
                let (x, y) = (index(p[0] - from[0]), index(p[1] - from[1]));
                let side = 0..SHEET as i32;
                if !side.contains(&x) || !side.contains(&y) {
                    continue;
                }
                let bed = &mut self.bed[y as usize * SHEET + x as usize];
                if *bed < CLIFF && (*bed <= VOID || low[2] <= *bed + WALL_FOOT && high[2] >= *bed + WALL_HEAD) {
                    *bed = CLIFF;
                }
            }
        }
    }
}

/// For every cell of a sheet how much of a crevice it is: 1 to 100, below 0 on the stones between, down to -100 at their
/// edge, and 0 on open floor. A crevice lies under a line drawn over it from side to side, so a slope or a stair is none.
pub(super) fn crevices(bed: &[f32]) -> Vec<i8> {
    let over = spread(&spread(bed, GAP, f32::max), GAP, f32::min);
    let deep: Vec<f32> = bed.iter().zip(&over).map(|(b, o)| if *b <= VOID || *b >= CLIFF { 0.0 } else { ((o - b - CREVICE[0]) / (CREVICE[1] - CREVICE[0])).clamp(0.0, 1.0) }).collect();
    let (edge, stone) = (spread(&deep, GAP, f32::max), spread(&deep, STONE, f32::max));
    let own = |k: usize| if deep[k] > 0.0 { (deep[k] * 100.0).max(1.0) } else if stone[k] > 0.5 { (edge[k] * -100.0).min(-1.0) } else { 0.0 };
    (0..bed.len()).map(|k| own(k) as i8).collect()
}

/// `of` over the cells within `far` of each, along both sides.
fn spread(from: &[f32], far: usize, of: fn(f32, f32) -> f32) -> Vec<f32> {
    let line = |a: &[f32], step: usize, at: fn(usize) -> usize| -> Vec<f32> {
        (0..a.len())
            .map(|k| {
                let c = at(k);
                (c.saturating_sub(far)..=(c + far).min(SHEET - 1)).fold(a[k], |m, j| of(m, a[k + j * step - c * step]))
            })
            .collect()
    };
    line(&line(from, 1, |k| k % SHEET), SHEET, |k| k / SHEET)
}

/// Where the way from `a` to `b` goes in through the front of `t`: how far along, and the way out.
fn pierced(t: &Tri, a: [f32; 3], b: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let cross = |p: [f32; 3], q: [f32; 3]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (e, g, d) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(b, a));
    let n = cross(e, g);
    let into = -dot(d, n);
    if !(into > 1e-12) {
        return None;
    }
    let from = sub(a, t[0]);
    let far = dot(from, n) / into;
    let m = cross(from, d);
    let (u, v) = (dot(g, m) / into, -dot(e, m) / into);
    let l = sqrt_f32(dot(n, n));
    (l > 1e-9 && (0.0..=1.0).contains(&far) && u >= -1e-4 && v >= -1e-4 && u + v <= 1.0002).then(|| (far, n.map(|v| v / l)))
}

/// Is a triangle too steep for a view from above to show where it stands?
pub fn steep(t: &Tri) -> bool {
    let [a, b]: [[f32; 3]; 2] = [1, 2].map(|k| core::array::from_fn(|i| t[k][i] - t[0][i]));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let l = sqrt_f32(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
    l > 1e-9 && n[2].abs() < 0.35 * l
}

/// A page in squares of so many cells a side, one bit each, a row of them a number. Only those where something flows, and
/// those round them, are worked on.
const SQUARE: usize = 8;
const SQUARES: usize = PAGE / SQUARE;
type Squares = [u16; SQUARES];
/// A square whose fluxes stay under this for [`QUIET`] seconds sleeps, m2/s.
const CALM: f32 = 1.2e-6;
/// One whose fluxes stay under this for [`LINGERS`] seconds only creeps, m2/s, on the ground and on a wall: it moves one step in
/// [`TURNS`], by all the time since its last. Nobody sees the difference, and most of what lies about creeps for minutes.
const BRISK: (f32, f32) = (1.5e-5, 3e-6);
const LINGERS: f32 = 0.12;
const TURNS: usize = 2;
/// What was laid longer ago than this may go for something new when there is no room left, s.
const SETTLED: f32 = 2.0;

/// The squares of `s` along a side.
fn along(s: &Squares, side: usize) -> u16 {
    let column = |x: usize| (0..SQUARES).fold(0, |m, y| m | (s[y] >> x & 1) << y);
    match side {
        W => column(0),
        E => column(SQUARES - 1),
        S => s[0],
        _ => s[SQUARES - 1],
    }
}

fn squares(s: Squares) -> impl Iterator<Item = (usize, usize)> {
    (0..SQUARES * SQUARES).map(|i| (i % SQUARES, i / SQUARES)).filter(move |&(x, y)| s[y] >> x & 1 != 0)
}

/// The cells of the squares set in `s`.
fn cells(s: Squares) -> impl Iterator<Item = (usize, usize)> {
    squares(s).flat_map(|(sx, sy)| (0..SQUARE * SQUARE).map(move |i| (sx * SQUARE + i % SQUARE, sy * SQUARE + i / SQUARE)))
}

/// The sides in link order: west, east, south, north.
const SIDES: [[i32; 2]; 4] = [[-1, 0], [1, 0], [0, -1], [0, 1]];
const W: usize = 0;
const E: usize = 1;
const S: usize = 2;
const N: usize = 3;

struct Page {
    at: [i32; 2],
    sheet: u32,
    links: [Option<usize>; 4],
    bed: Vec<f32>,
    gap: Vec<i8>,
    /// Its sheet's, by cell; empty where nothing is thirsty.
    dry: Vec<u8>,
    film: Vec<f32>,
    /// Flux through each cell's east and north face, m2/s.
    qx: Vec<f32>,
    qy: Vec<f32>,
    /// The share of what a cell gives that it has.
    keep: Vec<f32>,
    stain: Vec<f32>,
    /// Stained by a foot: that stain is no run-off, a stone does not shed it.
    trod: Vec<bool>,
    row: Vec<u8>,
    run: bool,
    /// How long nothing flowed to speak of in each square, s, and which are up for it.
    calm: Vec<f32>,
    up: Squares,
    /// As `calm` and `up`, of what runs at more than a creep.
    crept: Vec<f32>,
    brisk: Squares,
    /// The squares whose turn it is in this pass, and those it leaves to the other one.
    now: Squares,
    skip: Squares,
    /// What this pass works on, and what the neighbours do along their near sides.
    on: Squares,
    past: [u16; 4],
    /// Where in it something does flow, a square beside such a one with it.
    flows: Squares,
    awake: bool,
    still: f32,
    /// The most that flowed since its last turn, m2/s.
    peak: f32,
    /// How long ago something was laid here, s.
    rested: f32,
    changed: bool,
    /// Turns since then that it was not shown in.
    waits: u32,
    /// It runs ahead of the clock and is shown when it rests: nobody saw what lies on it come.
    hidden: bool,
}

fn cell(x: usize, y: usize) -> usize {
    (y + 1) * ROW + x + 1
}

/// The cells of a side: a page's own (`rim` false) or the rim past them, as first index and stride.
fn strip(side: usize, rim: bool) -> (usize, usize) {
    let (own, past) = (PAGE, PAGE + 1);
    match (side, rim) {
        (W, false) => (ROW + 1, ROW),
        (W, true) => (ROW, ROW),
        (E, false) => (ROW + own, ROW),
        (E, true) => (ROW + past, ROW),
        (S, false) => (ROW + 1, 1),
        (S, true) => (1, 1),
        (_, false) => (own * ROW + 1, 1),
        (_, true) => (past * ROW + 1, 1),
    }
}

/// A steady number in 0..1 for a cell of the world: the grain that keeps a shore from being a ruled line.
fn grain(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841);
    h = (h ^ (h >> 13)).wrapping_mul(0x5BD1_E995);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65_535.0
}

/// What is shown of a film's surface, pulled smooth the way the skin of a fluid does it over a centimetre or two: while it
/// runs, each cell stands a little higher or lower than the next, and the sun would sparkle on every one of them.
pub(super) fn calm(out: &mut [Shown; CELLS], bed: &[f32], film: &[f32]) {
    if !film.iter().any(|&h| h > HAS_SKIN) {
        return;
    }
    let mut was = alloc::vec![0.0f32; CELLS];
    for _ in 0..2 {
        was.iter_mut().zip(out.iter()).for_each(|(w, o)| *w = o.surface);
        for k in (0..CELLS).filter(|&k| film[k] > HAS_SKIN) {
            let (x, y) = (k % ROW, k / ROW);
            // from the cell's own height, so that no digit is lost far from sea level
            let (mut sum, mut n) = (0.0, 0.0);
            for j in y.saturating_sub(1)..=(y + 1).min(ROW - 1) {
                for i in (x.saturating_sub(1)..=(x + 1).min(ROW - 1)).map(|i| j * ROW + i).filter(|&i| film[i] > HAS_SKIN) {
                    sum += was[i] - was[k];
                    n += 1.0;
                }
            }
            out[k].surface = hi(was[k] + sum / n, bed[k] + lo(film[k], 2e-4));
        }
    }
}

/// A square root to a few parts in a million: every wet cell asks for one, each step.
#[inline(always)]
fn root(x: f32) -> f32 {
    let mut y = f32::from_bits(0x5F37_59DF_u32.wrapping_sub(x.to_bits() >> 1));
    y *= 1.5 - 0.5 * x * y * y;
    y *= 1.5 - 0.5 * x * y * y;
    x * y
}

#[inline(always)]
fn hi(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline(always)]
fn lo(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

fn index(v: f32) -> i32 {
    floor_f32(v / CELL).clamp(-1e8, 1e8) as i32
}

impl Page {
    fn new(at: [i32; 2], sheet: &Sheet) -> Self {
        let zero = || alloc::vec![0.0f32; CELLS];
        let mut p = Self {
            at,
            sheet: sheet.id,
            links: [None; 4],
            bed: alloc::vec![CLIFF; CELLS],
            gap: alloc::vec![0; CELLS],
            dry: Vec::new(),
            film: zero(),
            qx: zero(),
            qy: zero(),
            keep: zero(),
            stain: zero(),
            trod: alloc::vec![false; CELLS],
            row: alloc::vec![0; CELLS],
            run: false,
            calm: alloc::vec![QUIET; SQUARES * SQUARES],
            up: [0; SQUARES],
            crept: alloc::vec![LINGERS; SQUARES * SQUARES],
            brisk: [0; SQUARES],
            now: [0; SQUARES],
            skip: [0; SQUARES],
            on: [0; SQUARES],
            past: [0; 4],
            flows: [0; SQUARES],
            awake: true,
            still: 0.0,
            peak: 0.0,
            rested: 0.0,
            changed: true,
            waits: 0,
            hidden: false,
        };
        let (px, py) = (at[0].rem_euclid(SHEET_PAGES) as usize * PAGE, at[1].rem_euclid(SHEET_PAGES) as usize * PAGE);
        for y in 0..PAGE {
            let from = (py + y) * SHEET + px;
            p.bed[cell(0, y)..cell(0, y) + PAGE].copy_from_slice(&sheet.bed[from..from + PAGE]);
            p.gap[cell(0, y)..cell(0, y) + PAGE].copy_from_slice(&sheet.gap[from..from + PAGE]);
        }
        if !sheet.dry.is_empty() {
            p.dry = alloc::vec![0; CELLS];
            for y in 0..PAGE {
                for x in 0..PAGE {
                    p.dry[cell(x, y)] = sheet.thirst_at(px + x, py + y);
                }
            }
        }
        p
    }

    fn volume(&self) -> f64 {
        (0..PAGE).flat_map(|y| (0..PAGE).map(move |x| cell(x, y))).map(|k| self.film[k] as f64).sum::<f64>() * (CELL * CELL) as f64
    }

    /// The level a dry cell's wet neighbours stand at: the fluid's surface runs on flat into the stone it lies against.
    fn shore(&self, k: usize) -> Option<f32> {
        let mut sum = [0.0f32; 2];
        for o in [1, ROW - 1, ROW, ROW + 1] {
            for n in [k + o, k.wrapping_sub(o)] {
                if let (Some(&h), Some(&z)) = (self.film.get(n), self.bed.get(n)) && h > DRY && z < CLIFF {
                    sum = [sum[0] + z + h, sum[1] + 1.0];
                }
            }
        }
        (sum[1] > 0.0).then(|| sum[0] / sum[1])
    }

    /// How deep cell `k` lies under a line laid over it from side to side, m: a joint's depth in one, 0 on a slope.
    fn sunk(&self, k: usize) -> f32 {
        let own = self.bed[k];
        let top = |step: isize, room: usize| (1..=GAP.min(room)).filter_map(|n| self.bed.get(k.wrapping_add_signed(step * n as isize))).filter(|b| **b < CLIFF).fold(own, |m, b| m.max(*b));
        let (x, y, row) = (k % ROW, k / ROW, ROW as isize);
        let over = top(-1, x).min(top(1, ROW - 1 - x)).max(top(-row, y).min(top(row, ROW - 1 - y)));
        over - own
    }

    /// The film a sole meets that comes down on cell `k`.
    fn meets(&self, k: usize) -> f32 {
        let h = self.film[k];
        if h <= DRY { 0.0 } else { (h - (self.sunk(k) - GIVES).max(0.0)).clamp(0.0, h) }
    }

    fn side_wet(&self, side: usize, rim: bool) -> bool {
        let (at, by) = strip(side, rim);
        (0..PAGE).any(|k| self.film[at + k * by] > DRY)
    }

    /// Something was put into cell `k`, or taken from it.
    fn stir(&mut self, k: usize) {
        let (x, y) = ((k % ROW).clamp(1, PAGE) - 1, (k / ROW).clamp(1, PAGE) - 1);
        let (x, y) = (x / SQUARE, y / SQUARE);
        (self.calm[y * SQUARES + x], self.crept[y * SQUARES + x]) = (0.0, 0.0);
        self.up[y] |= 1 << x;
        self.brisk[y] |= 1 << x;
        (self.awake, self.still, self.rested, self.changed) = (true, 0.0, 0.0, true);
    }

    /// Does any fluid stand along that side of a square?
    fn edge_wet(&self, x: usize, y: usize, side: usize) -> bool {
        let last = SQUARE - 1;
        (0..SQUARE).any(|i| {
            let (dx, dy) = [(0, i), (last, i), (i, 0), (i, last)][side];
            self.film[cell(x * SQUARE + dx, y * SQUARE + dy)] > DRY
        })
    }

    /// Says which squares this pass works on: those whose turn it is, and beside them those that fluid can cross into or out of,
    /// but for what the other pass moves. `past` are the ones whose turn it is along the near sides of the neighbours, in link
    /// order. Nothing flows out of a square that was worked on and is not any more, nor in it when it sleeps.
    fn wake(&mut self, past: &[u16; 4]) {
        let mut on = self.now;
        let last = SQUARES - 1;
        for (x, y) in squares(self.now) {
            let beside = [(x > 0).then(|| (x - 1, y)), (x < last).then_some((x + 1, y)), (y > 0).then(|| (x, y - 1)), (y < last).then_some((x, y + 1))];
            for (side, to) in beside.into_iter().enumerate() {
                let Some((bx, by)) = to.filter(|&(bx, by)| on[by] >> bx & 1 == 0) else { continue };
                if self.edge_wet(x, y, side) || self.edge_wet(bx, by, side ^ 1) {
                    on[by] |= 1 << bx;
                }
            }
        }
        for i in 0..SQUARES {
            on[i] |= u16::from(past[W] >> i & 1 != 0) | u16::from(past[E] >> i & 1 != 0) << last;
        }
        (on[0], on[last]) = (on[0] | past[S], on[last] | past[N]);
        for (on, skip) in on.iter_mut().zip(&self.skip) {
            *on &= !skip;
        }
        let gone: Squares = core::array::from_fn(|y| self.on[y] & !on[y]);
        for (x, y) in squares(gone) {
            let sleeps = self.up[y] >> x & 1 == 0;
            for i in 0..SQUARE * SQUARE {
                let (dx, dy) = (i % SQUARE, i / SQUARE);
                let k = cell(x * SQUARE + dx, y * SQUARE + dy);
                if sleeps || dx + 1 == SQUARE {
                    self.qx[k] = 0.0;
                }
                if sleeps || dy + 1 == SQUARE {
                    self.qy[k] = 0.0;
                }
            }
        }
        self.on = on;
    }

    /// The fluxes out of this page's east and north faces, west and south ones being a neighbour's. Nothing crosses into a
    /// square that is not worked on.
    fn flow(&mut self, matter: &[Matter], lean: bool, dt: f32) -> f32 {
        let base = [self.at[0] * PAGE as i32, self.at[1] * PAGE as i32];
        let is_on = |x: usize, y: usize| if x == SQUARES { self.past[E] >> y & 1 != 0 } else if y == SQUARES { self.past[N] >> x & 1 != 0 } else { self.on[y] >> x & 1 != 0 };
        let opens = |dx: usize, dy: usize| -> Squares {
            core::array::from_fn(|y| (0..SQUARES).fold(0, |m, x| m | u16::from(is_on(x + dx, y + dy)) << x))
        };
        let (easts, norths) = (opens(1, 0), opens(0, 1));
        let mut most = 0.0f32;
        self.flows = [0; SQUARES];
        for (sx, sy) in squares(self.on) {
            let (east, north) = (easts[sy] >> sx & 1 != 0, norths[sy] >> sx & 1 != 0);
            let mut own = 0.0f32;
            for i in 0..SQUARE * SQUARE {
                let (dx, dy) = (i % SQUARE, i / SQUARE);
                let (x, y) = (sx * SQUARE + dx, sy * SQUARE + dy);
                let k = cell(x, y);
                if self.film[k] <= DRY && self.film[k + 1] <= DRY && self.film[k + ROW] <= DRY {
                    (self.qx[k], self.qy[k]) = (0.0, 0.0);
                    continue;
                }
                let g = [base[0] + x as i32, base[1] + y as i32];
                let qx = if east || dx + 1 < SQUARE { self.face([k, k + 1, ROW], g, [g[0] + 1, g[1]], self.qx[k], matter, lean, dt) } else { 0.0 };
                let qy = if north || dy + 1 < SQUARE { self.face([k, k + ROW, 1], g, [g[0], g[1] + 1], self.qy[k], matter, lean, dt) } else { 0.0 };
                self.qx[k] = qx;
                self.qy[k] = qy;
                own = hi(own, hi(qx.abs(), qy.abs()));
            }
            most = most.max(own);
            if own > 0.0 {
                self.flows[sy] |= 1 << sx | (1 << sx) << 1;
                if sy + 1 < SQUARES {
                    self.flows[sy + 1] |= 1 << sx;
                }
            }
            let calm = &mut self.calm[sy * SQUARES + sx];
            *calm = if own > CALM * if lean { 4.0 } else { 1.0 } { 0.0 } else { (*calm + dt).min(QUIET) };
            let bit = 1 << sx;
            self.up[sy] = if *calm < QUIET { self.up[sy] | bit } else { self.up[sy] & !bit };
            let crept = &mut self.crept[sy * SQUARES + sx];
            *crept = if own > if lean { BRISK.1 } else { BRISK.0 } { 0.0 } else { (*crept + dt).min(LINGERS) };
            self.brisk[sy] = if *crept < LINGERS { self.brisk[sy] | bit } else { self.brisk[sy] & !bit };
        }
        most
    }

    /// How far the fluid's surface falls across a face per cell, along the face: `o` is the stride that way, and a dry
    /// neighbour stands level.
    fn aslant(&self, k: usize, o: usize, own: f32) -> f32 {
        let level = |n: usize| match (self.film.get(n), self.bed.get(n)) {
            (Some(&h), Some(&z)) if h > DRY => z + h,
            _ => own,
        };
        level(k + o) - level(k.wrapping_sub(o))
    }

    /// The flux from cell `a` to its neighbour `b` at the step's end; `o` is the stride along the face. On a wall (`lean`)
    /// what lies higher up pushes down the wall with its whole weight, and across it only the skin does.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn face(&self, [a, b, o]: [usize; 3], ga: [i32; 2], gb: [i32; 2], q: f32, matter: &[Matter], lean: bool, dt: f32) -> f32 {
        let (ha, hb) = (self.film[a], self.film[b]);
        if ha <= DRY && hb <= DRY {
            return 0.0;
        }
        let (za, zb) = (self.bed[a], self.bed[b]);
        let (press, rise) = if lean { (EVENS, if o == 1 { CELL } else { 0.0 }) } else { (1.0, 0.0) };
        let (ea, eb) = (za + ha, zb + hb);
        let (pa, pb) = if lean { (press * ea.min(CLIFF * 1e-3), press * eb.min(CLIFF * 1e-3) + rise) } else { (ea, eb) };
        let a_gives = pa >= pb;
        let (from, to, gto) = if a_gives { (a, b, gb) } else { (b, a, ga) };
        let have = self.film[from];
        let over = if !lean {
            hi(ea, eb) - hi(za, zb)
        } else if self.bed[from] <= VOID || self.bed[to] >= CLIFF {
            0.0
        } else {
            have - LEDGE * hi(self.bed[to] - self.bed[from], 0.0)
        };
        if over <= 1e-7 {
            return 0.0;
        }
        let film = lo(over, have);
        let Some(m) = matter.get(self.row[from] as usize) else { return 0.0 };
        if film <= m.stick * if lean { CLINGS } else { 1.0 } {
            return 0.0;
        }
        if self.film[to] <= DRY {
            // surface tension holds the rim: less where the shore bends in round the dry cell, more at a lone tip, and
            // less over ground that was wet before
            let h = &self.film;
            let near = [to - ROW - 1, to - ROW, to - ROW + 1, to - 1, to + 1, to + ROW - 1, to + ROW, to + ROW + 1];
            let wet = near.iter().filter(|&&n| h.get(n).is_some_and(|&v| v > DRY)).count() as f32;
            let old = if self.stain[to] > 0.0 { 0.6 } else { 1.0 };
            let pin = m.pin * old * (1.42 - 0.14 * wet).max(0.3) * (0.82 + 0.36 * grain(gto[0], gto[1]));
            // a crevice leads it on, a stone's edge over one keeps it in
            let gap = self.gap[to] as f32 * 0.01;
            let climbs = if self.bed[to] <= self.bed[from] { 0.0 } else if gap > 0.0 { 1.0 - gap } else { -gap };
            let v = q / film;
            let head = if lean { film } else { ea.max(eb) - self.bed[to] } + v * v * (0.5 / GRAVITY);
            let pin = if !lean {
                pin * (1.0 - DRAWS * gap.max(0.0)) + CLIMB * climbs
            } else {
                // past an edge it only hangs on
                pin * (1.0 - DRAWS * gap.max(0.0)) * if self.bed[to] <= VOID {
                        0.2
                    } else if o == 1 {
                        RUNS * (UNEVEN.0 + (UNEVEN.1 - UNEVEN.0) * grain(gto[0].div_euclid(2), gto[1].div_euclid(24)))
                    } else {
                        WIDENS
                    }
            };
            if head < pin {
                return 0.0;
            }
        }
        let slope = (pa - pb) / CELL;
        // a clinging fluid holds against the whole slope, not the face's share of it: else a puddle spreads as a diamond
        let across = press * (self.aslant(a, o, ea) + self.aslant(b, o, eb)) / (4.0 * CELL) + if lean && o == ROW { 1.0 } else { 0.0 };
        let push = film * root(slope * slope + across * across);
        if push <= m.hold {
            return 0.0;
        }
        let slope = slope * (1.0 - m.hold / push);
        let gap = 0.01 * self.gap[a].min(self.gap[b]).max(0) as f32;
        let nu = if lean { DRAGS * m.nu } else { m.nu } * (1.0 - LEADS * gap);
        let q = (q + dt * GRAVITY * film * slope) / (1.0 + dt * (SLOSHES * gap + 3.0 * nu / (film * film)));
        let most = film * FASTEST / dt;
        q.clamp(-most, most)
    }

    /// How much of what each cell gives it has.
    fn limit(&mut self, matter: &[Matter], dt: f32) {
        // out of a neighbour to the west or the south something may come too
        for y in 0..SQUARES {
            self.flows[y] = (self.flows[y] | 1 | if y == 0 { u16::MAX } else { 0 }) & self.on[y];
        }
        for (x, y) in cells(self.flows) {
            let k = cell(x, y);
            let out = hi(self.qx[k], 0.0) + hi(self.qy[k], 0.0) + hi(-self.qx[k - 1], 0.0) + hi(-self.qy[k - ROW], 0.0);
            let stick = matter.get(self.row[k] as usize).map_or(0.0, |m| m.stick);
            let have = hi(self.film[k] - stick, 0.0) * CELL;
            let want = out * dt;
            self.keep[k] = if want > have { have / want } else { 1.0 };
        }
    }

    fn cut(&mut self) {
        for (x, y) in cells(self.flows) {
            let k = cell(x, y);
            let (qx, qy) = (self.qx[k], self.qy[k]);
            self.qx[k] = qx * self.keep[if qx > 0.0 { k } else { k + 1 }];
            self.qy[k] = qy * self.keep[if qy > 0.0 { k } else { k + ROW }];
        }
    }

    /// Moves the volume; answers what fell where there is no floor, m3, which off a wall goes to `falls`.
    fn fill(&mut self, lean: bool, falls: &mut Vec<Fall>, dt: f32) -> f64 {
        let by = dt / CELL;
        let mut lost = 0.0f64;
        for (x, y) in cells(self.flows) {
            let k = cell(x, y);
            let (w, e, s, n) = (self.qx[k - 1], self.qx[k], self.qy[k - ROW], self.qy[k]);
            let had = self.film[k];
            let into = [(w, k - 1), (-e, k + 1), (s, k - ROW), (-n, k + ROW)];
            // a cell is the fluid most of it came as
            let (most, from) = into.iter().fold((0.0f32, k), |b, &(q, j)| if q > b.0 { (q, j) } else { b });
            if most * by > had {
                self.row[k] = self.row[from];
            }
            let h = hi(had + (w - e + s - n) * by, 0.0);
            if self.bed[k] <= VOID {
                let volume = h * CELL * CELL;
                if !lean {
                    lost += volume as f64;
                } else if volume < HANGS {
                    self.film[k] = h;
                    continue;
                } else {
                    let out = [k + ROW, k + 1, k - 1].map(|j| self.bed[j]).into_iter().find(|b| (VOID + 1.0..CLIFF).contains(b)).unwrap_or(0.0);
                    falls.push(Fall { cell: [self.at[0] * PAGE as i32 + x as i32, self.at[1] * PAGE as i32 + y as i32], out, volume, row: self.row[k] });
                }
                self.film[k] = 0.0;
                continue;
            }
            self.film[k] = h;
            if h > DRY {
                // a stone that shed it is not stained anew by the skin it kept, nor a footprint by its own film
                if h > STAINS && (self.gap[k] >= 0 && !self.trod[k] || h > RUN_OFF || self.stain[k] <= 0.0) {
                    (self.stain[k], self.trod[k]) = (1.0, false);
                }
            }
        }
        lost
    }

    /// Drying, soaking and fading over `dt`; false when nothing is left to show.
    fn age(&mut self, matter: &[Matter], dt: f32) -> bool {
        let mut any = false;
        for y in 0..PAGE {
            for x in 0..PAGE {
                let k = cell(x, y);
                let (h, st) = (self.film[k], self.stain[k]);
                if h <= 0.0 && st <= 0.0 {
                    continue;
                }
                let Some(m) = matter.get(self.row[k] as usize) else { continue };
                let thirst = self.dry.get(k).map_or(0.0, |&t| t as f32 / 255.0);
                let left = h - (m.dry + m.soak + DRINKS * thirst) * dt;
                let left = if left > 1e-6 { left } else { 0.0 };
                let shed = if self.gap[k] < 0 && !self.trod[k] && left < RUN_OFF && st > m.coats { (st - SHEDS * dt).max(m.coats) } else { st };
                let faded = if left > STAINS { shed } else { (shed - m.fade * (1.0 + BLEACHES * thirst) * dt).max(0.0) };
                if left != h || faded != st {
                    self.changed = true;
                }
                (self.film[k], self.stain[k]) = (left, faded);
                any |= left > 0.0 || faded > 0.0;
            }
        }
        any
    }
}

/// The floors captured and the pages that hold fluid.
#[derive(Default)]
pub struct Field {
    matter: Vec<Matter>,
    sheets: Vec<Sheet>,
    pages: Vec<Option<Box<Page>>>,
    next: u32,
    slow: f32,
    /// As `slow`, of the pages that run ahead.
    slow_ahead: f32,
    /// The time the film has yet to move by, s, and what nobody saw come.
    due: f32,
    due_ahead: f32,
    /// Which share of what creeps has its turn, and the time each share has yet to move by, s; the same of what runs ahead.
    turn: [(usize, [f32; TURNS]); 2],
    /// What is laid now, nobody saw come.
    pub(super) hides: bool,
    /// It hangs on a wall: `y` is up, a height is how far out of the wall. What ran off it lies in `falls`.
    lean: bool,
    pub(super) falls: Vec<Fall>,
    /// What fell where there is no floor, m3.
    lost: f64,
    splat: Vec<(usize, usize, f32)>,
}

impl Field {
    pub(super) fn on_a_wall(matter: Vec<Matter>) -> Self {
        Self { matter, lean: true, ..Self::default() }
    }

    fn room(&self) -> (usize, usize) {
        if self.lean { (WALL_SHEETS, WALL_PAGES) } else { (SHEETS_MAX, FLOOR_PAGES) }
    }

    /// Nothing lies here, and nothing is asked for.
    pub(super) fn idle(&self) -> bool {
        self.pages().next().is_none() && !self.waiting()
    }

    /// The first wall on the way from `a` to `b`: where, and the way out of it.
    pub(super) fn hit(&self, a: [f32; 3], b: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
        let mut best: Option<(f32, [f32; 3])> = None;
        let mut looked = [u32::MAX; 4];
        // no longer than a square, or it might pass one unseen
        let l = sqrt_f32((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1]));
        let n = (l / 0.3) as usize + 1;
        for k in 0..=n {
            let p: [f32; 3] = core::array::from_fn(|i| a[i] + (b[i] - a[i]) * k as f32 / n as f32);
            let c = [index(p[0]), index(p[1])];
            let Some(s) = self.sheet_at(c, a[2]).filter(|s| !s.bins.is_empty()) else { continue };
            let bin = c.map(|v| v.rem_euclid(SHEET as i32) as usize / (SHEET / BINS));
            let bin = bin[1] * BINS + bin[0];
            let mark = s.id.wrapping_mul(1024) ^ bin as u32;
            if looked.contains(&mark) {
                continue;
            }
            looked[k % 4] = mark;
            for t in s.bins[bin].iter().filter_map(|&i| s.walls.get(i as usize)) {
                if let Some(h) = pierced(t, a, b).filter(|h| best.is_none_or(|w| h.0 < w.0)) {
                    best = Some(h);
                }
            }
        }
        best.map(|(f, n)| (core::array::from_fn(|i| a[i] + (b[i] - a[i]) * f), n))
    }

    /// The cells of wall sheet `id` that lie under the ground before it are none of the wall's. `ground` says how high it is
    /// by the place along the wall, the height it is looked for from, and how far out.
    pub(super) fn foot(&mut self, id: u32, ground: &dyn Fn(f32, f32, f32) -> Option<f32>) {
        let Some(s) = self.sheets.iter_mut().find(|s| s.id == id && !s.bed.is_empty()) else { return };
        let from = s.at.map(|v| v * SHEET as i32);
        let mut near = None;
        let mut feet: Vec<Option<f32>> = (0..SHEET)
            .map(|x| {
                // how far out the wall stands there: the middle of its column's upper half
                let mut out: Vec<f32> = (SHEET / 2..SHEET).step_by(16).map(|y| s.bed[y * SHEET + x]).filter(|b| (VOID + 1.0..CLIFF).contains(b)).collect();
                out.sort_by(f32::total_cmp);
                ground((from[0] + x as i32) as f32 * CELL + 0.5 * CELL, s.by, out.get(out.len() / 2).copied()?)
            })
            .collect();
        for x in (0..SHEET).chain((0..SHEET).rev()) {
            near = feet[x].or(near);
            feet[x] = near;
        }
        for (x, foot) in feet.iter().enumerate() {
            let Some(foot) = *foot else { continue };
            for y in 0..SHEET {
                if (from[1] + y as i32) as f32 * CELL + 0.5 * CELL < foot {
                    s.bed[y * SHEET + x] = VOID;
                } else {
                    break;
                }
            }
        }
        s.gap = crevices(&s.bed);
    }

    pub(super) fn set_matter(&mut self, m: Vec<Matter>) {
        self.matter = m;
    }

    pub(super) fn clear(&mut self) {
        self.sheets.clear();
        self.pages.clear();
        (self.slow, self.slow_ahead, self.due, self.due_ahead) = (0.0, 0.0, 0.0, 0.0);
        self.turn = Default::default();
        self.falls.clear();
        self.lost = 0.0;
    }

    pub fn lost(&self) -> f64 {
        self.lost
    }

    pub fn awake(&self) -> bool {
        self.sheets.iter().any(|s| s.bed.is_empty()) || self.pages().any(|(_, p)| p.awake)
    }

    fn pages(&self) -> impl Iterator<Item = (usize, &Page)> {
        self.pages.iter().enumerate().filter_map(|(i, p)| p.as_deref().map(|p| (i, p)))
    }

    /// The sheet that shows the floor under a point at height `z`: the lowest one looking down past it.
    fn sheet_at(&self, c: [i32; 2], z: f32) -> Option<&Sheet> {
        let side = SHEET as i32;
        let at = [c[0].div_euclid(side), c[1].div_euclid(side)];
        let k = c[1].rem_euclid(side) as usize * SHEET + c[0].rem_euclid(side) as usize;
        let sees = |s: &&Sheet| {
            let over = s.top - z;
            let near = (-1e-3..=SHEET_HEAD + 0.1).contains(&over);
            s.at == at && (near || over > 0.0 && over < SHEET_DEPTH && s.bed.get(k).is_none_or(|&b| b <= z + 0.3))
        };
        self.sheets.iter().filter(sees).min_by(|a, b| a.top.total_cmp(&b.top))
    }

    /// Has the floor under a point captured, unless it is or there is no room for it.
    pub(super) fn want(&mut self, at: [f32; 2], z: f32) {
        let c = at.map(index);
        if !z.is_finite() || self.sheet_at(c, z).is_some() || !self.room_for_sheet() {
            return;
        }
        // the byte over it says which wall it is
        self.next = (self.next + 1) & 0xFF_FFFF;
        let by = at[1];
        let at = c.map(|v| v.div_euclid(SHEET as i32));
        self.sheets.push(Sheet { id: self.next, at, top: z + SHEET_HEAD, asked: false, by, bed: Vec::new(), gap: Vec::new(), dry: Vec::new(), old: 0.0, walls: Vec::new(), bins: Vec::new() });
    }

    /// Has the floor round a point captured anew where nothing lies on it: something may stand there by now. `all` of it, or
    /// what is no longer fresh.
    pub(super) fn renew(&mut self, at: [f32; 2], all: bool) {
        let at = at.map(|v| index(v).div_euclid(SHEET as i32));
        let used: Vec<u32> = self.pages().map(|(_, p)| p.sheet).collect();
        let near = |s: &Sheet| (s.at[0] - at[0]).abs() <= 1 && (s.at[1] - at[1]).abs() <= 1;
        self.sheets.retain(|s| s.bed.is_empty() || !near(s) || used.contains(&s.id) || !all && s.old < STALE);
    }

    fn has_room(&self) -> bool {
        self.sheets.len() < self.room().0 || self.sheets.iter().any(|s| !s.bed.is_empty() && self.pages().all(|(_, p)| p.sheet != s.id))
    }

    /// Room for one more sheet: one no page lies on makes way, or else the one something was laid on longest ago.
    fn room_for_sheet(&mut self) -> bool {
        if self.sheets.len() < self.room().0 {
            return true;
        }
        let rested = |s: &Sheet| self.pages().filter(|(_, p)| p.sheet == s.id).map(|(_, p)| if p.hidden { 0.0 } else { p.rested }).fold(f32::MAX, f32::min);
        let oldest = self.sheets.iter().enumerate().filter(|(_, s)| !s.bed.is_empty()).map(|(i, s)| (i, rested(s))).max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = oldest.filter(|o| o.1 > SETTLED) else { return false };
        let id = self.sheets.swap_remove(i).id;
        for k in 0..self.pages.len() {
            if self.pages[k].as_deref().is_some_and(|p| p.sheet == id) {
                self.close(k);
            }
        }
        true
    }

    pub(super) fn take_ask(&mut self) -> Option<SheetAsk> {
        let s = self.sheets.iter_mut().find(|s| s.bed.is_empty() && !s.asked)?;
        s.asked = true;
        let at = s.at.map(|v| v as f32 * SHEET as f32 * CELL);
        Some(SheetAsk { id: s.id, x: at[0], y: at[1], top: s.top, origin: [0.0; 3], over: [0.0; 2] })
    }

    /// A capture came back: `depth` is 1 at the sheet's top and 0 at its bottom, where nothing was met. `walls` are the
    /// steep triangles there, which a view from above does not see, `kinds` what the ground is made of (see [`thirst`]). False when it is not the sheet's size; `None` of a
    /// capture that failed has it asked again.
    pub fn land_sheet(&mut self, id: u32, depth: Option<&[f32]>, walls: &[Tri], kinds: &[u8]) -> bool {
        let Some(s) = self.sheets.iter_mut().find(|s| s.id == id && s.bed.is_empty()) else { return false };
        let Some(depth) = depth.filter(|d| d.len() == SHEET * SHEET) else {
            s.asked = false;
            return false;
        };
        let bottom = s.top - SHEET_DEPTH;
        s.bed = depth.iter().map(|&d| if d > 0.0 && d <= 1.0 { bottom + d * SHEET_DEPTH } else { VOID }).collect();
        for t in walls {
            s.wall(t);
        }
        s.sort(walls);
        s.gap = crevices(&s.bed);
        s.dry = kinds.iter().map(|&k| thirst(k)).collect();
        if s.dry.len() != KINDS * KINDS || s.dry.iter().all(|&t| t == 0) {
            s.dry = Vec::new();
        }
        true
    }

    fn page_at(&self, at: [i32; 2], sheet: u32) -> Option<usize> {
        self.pages().find(|(_, p)| p.at == at && p.sheet == sheet).map(|(i, _)| i)
    }

    /// The page holding cell `c` at height `z`, made when its floor is known and there is room.
    fn page_for(&mut self, c: [i32; 2], z: f32) -> Option<usize> {
        let at = c.map(|v| v.div_euclid(PAGE as i32));
        let s = self.sheet_at(c, z)?;
        if s.bed.is_empty() {
            return None;
        }
        if let Some(i) = self.page_at(at, s.id) {
            return Some(i);
        }
        let page = Box::new(Page::new(at, s));
        let i = match self.pages.iter().position(Option::is_none) {
            Some(i) => i,
            None if self.pages.len() < self.room().1 => {
                self.pages.push(None);
                self.pages.len() - 1
            }
            None => return None,
        };
        self.pages[i] = Some(page);
        Some(i)
    }

    /// Joins page `a` to `b` on its `side`, both ways, and gives each the other's floor in its rim.
    fn link(&mut self, a: usize, side: usize, b: usize) {
        let Some(mut p) = self.pages[a].take() else { return };
        if let Some(q) = self.pages[b].as_deref_mut().filter(|q| q.links[side ^ 1].is_none()) {
            p.links[side] = Some(b);
            q.links[side ^ 1] = Some(a);
            let (own, by) = strip(side, false);
            let (rim, _) = strip(side, true);
            let (their, _) = strip(side ^ 1, false);
            let (their_rim, _) = strip(side ^ 1, true);
            for k in 0..PAGE {
                p.bed[rim + k * by] = q.bed[their + k * by];
                q.bed[their_rim + k * by] = p.bed[own + k * by];
                p.gap[rim + k * by] = q.gap[their + k * by];
                q.gap[their_rim + k * by] = p.gap[own + k * by];
            }
        }
        self.pages[a] = Some(p);
    }

    /// The highest surface along a side of page `i`, and the cell it is at.
    fn side_top(&self, i: usize, side: usize) -> Option<([i32; 2], f32)> {
        let p = self.pages[i].as_deref()?;
        let (at, by) = strip(side, false);
        let top = (0..PAGE).map(|k| at + k * by).filter(|&k| p.film[k] > DRY && p.bed[k] > VOID).max_by(|&a, &b| (p.bed[a] + p.film[a]).total_cmp(&(p.bed[b] + p.film[b])))?;
        let c = [(top % ROW) as i32 - 1 + p.at[0] * PAGE as i32, (top / ROW) as i32 - 1 + p.at[1] * PAGE as i32];
        Some((c, p.bed[top] + p.film[top]))
    }

    /// Opens the pages the fluid is about to run onto, of those that keep the clock or those that run ahead of it.
    fn open(&mut self, ahead: bool) {
        let moves = |p: &&Page| p.awake && p.hidden == ahead;
        for i in 0..self.pages.len() {
            if self.pages[i].as_deref().filter(moves).is_none() {
                continue;
            }
            for side in 0..4 {
                if self.pages[i].as_deref().is_none_or(|p| p.links[side].is_some() || along(&p.up, side) == 0) {
                    continue;
                }
                let Some((c, z)) = self.side_top(i, side) else { continue };
                let to = [c[0] + SIDES[side][0], c[1] + SIDES[side][1]];
                match self.page_for(to, z) {
                    Some(j) => {
                        self.link(i, side, j);
                        if let Some(q) = self.pages[j].as_deref_mut().filter(|q| ahead && q.film.iter().all(|&h| h <= DRY)) {
                            q.hidden = true;
                        }
                    }
                    None if self.has_room() => self.want(to.map(|v| (v as f32 + 0.5) * CELL), z),
                    // what only spreads takes no room from what lies
                    None => {}
                }
            }
        }
    }

    /// Says which pages this pass moves: those with something whose turn it is, and beside them those it can run onto.
    /// `turn` is the share of the creeping ones, none for what runs faster.
    fn choose(&mut self, ahead: bool, turn: Option<usize>) -> bool {
        let mut any = false;
        for (i, p) in self.pages.iter_mut().enumerate() {
            let Some(p) = p.as_deref_mut() else { continue };
            let its = p.awake && p.hidden == ahead;
            (p.now, p.skip) = match turn {
                None => (if its { p.brisk } else { [0; SQUARES] }, [0; SQUARES]),
                Some(t) => (if its && i % TURNS == t { core::array::from_fn(|y| p.up[y] & !p.brisk[y]) } else { [0; SQUARES] }, p.brisk),
            };
            p.run = p.now != [0; SQUARES];
            any |= p.run;
        }
        for i in 0..self.pages.len() {
            let Some(p) = self.pages[i].as_deref().filter(|p| p.now != [0; SQUARES]) else { continue };
            for (side, j) in p.links.into_iter().enumerate() {
                let Some(j) = j else { continue };
                let its = self.pages[i].as_deref().map_or(0, |p| along(&p.now, side));
                if its == 0 || self.pages[j].as_deref().is_none_or(|q| q.run) {
                    continue;
                }
                let wet = |i: usize, side: usize| self.pages[i].as_deref().is_some_and(|p| p.side_wet(side, false));
                let run = wet(i, side) || wet(j, side ^ 1);
                if let Some(q) = self.pages[j].as_deref_mut() {
                    q.run = run;
                }
            }
        }
        any
    }

    /// Copies `of`'s cells along the neighbours' near side into every running page's rim on `sides`, where a square beside it is
    /// worked on.
    fn rim(&mut self, sides: &[usize], of: fn(&mut Page) -> &mut [f32]) {
        for i in 0..self.pages.len() {
            let Some(mut p) = self.pages[i].take_if(|p| p.run) else { continue };
            for &side in sides {
                let on = along(&p.on, side);
                if on == 0 {
                    continue;
                }
                let Some(q) = p.links[side].and_then(|j| self.pages[j].as_deref_mut()) else { continue };
                let (rim, by) = strip(side, true);
                let (own, _) = strip(side ^ 1, false);
                let (to, from) = (of(&mut p), of(q));
                for k in (0..PAGE).filter(|k| on >> (k / SQUARE) & 1 != 0) {
                    to[rim + k * by] = from[own + k * by];
                }
            }
            self.pages[i] = Some(p);
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        self.rest(dt);
        self.due += dt;
        if self.due > FLOWS {
            self.join();
            let dt = core::mem::take(&mut self.due);
            self.run(dt, false);
        }
    }

    /// What touches a puddle that runs ahead is one puddle with it: it runs along, and shows what it last did till then.
    fn join(&mut self) {
        let mut more = self.hiding();
        while core::mem::take(&mut more) {
            for i in 0..self.pages.len() {
                let Some(links) = self.pages[i].as_deref().filter(|p| p.hidden).map(|p| p.links) else { continue };
                for (side, j) in links.into_iter().enumerate() {
                    let Some(j) = j else { continue };
                    let wet = self.pages[i].as_deref().is_some_and(|p| p.side_wet(side, false));
                    if let Some(q) = self.pages[j].as_deref_mut().filter(|q| !q.hidden && (wet || q.side_wet(side ^ 1, false))) {
                        q.hidden = true;
                        more = true;
                    }
                }
            }
        }
    }

    pub(super) fn hiding(&self) -> bool {
        self.pages().any(|(_, p)| p.hidden)
    }

    /// Does what nobody saw come still move?
    pub(super) fn stirs(&self) -> bool {
        self.pages().any(|(_, p)| p.hidden && p.awake)
    }

    /// One step of what nobody saw come, the same as any other's.
    pub(super) fn step_hidden(&mut self, dt: f32) {
        self.slow_ahead += dt;
        if self.slow_ahead >= SLOW {
            let dt = core::mem::take(&mut self.slow_ahead);
            self.age(dt, true);
        }
        self.due_ahead += dt;
        if self.due_ahead > FLOWS {
            self.join();
            let dt = core::mem::take(&mut self.due_ahead);
            self.run(dt, true);
        }
    }

    /// It is there to be seen.
    pub(super) fn reveal(&mut self) {
        self.pages.iter_mut().flatten().filter(|p| p.hidden).for_each(|p| (p.hidden, p.changed) = (false, true));
    }

    fn run(&mut self, dt: f32, ahead: bool) {
        if !self.pages().any(|(_, p)| p.awake && p.hidden == ahead) {
            return;
        }
        self.open(ahead);
        let (n, owed) = &mut self.turn[usize::from(ahead)];
        *n = (*n + 1) % TURNS;
        owed.iter_mut().for_each(|o| *o += dt);
        let (turn, late) = (*n, core::mem::take(&mut owed[*n]));
        if self.choose(ahead, None) {
            self.pass(dt);
        }
        if self.choose(ahead, Some(turn)) {
            self.pass(late);
        }
        for p in self.pages.iter_mut().skip(turn).step_by(TURNS).flatten().filter(|p| p.awake && p.hidden == ahead) {
            p.still = if core::mem::take(&mut p.peak) > STILL { 0.0 } else { p.still + late };
            if p.still > QUIET {
                (p.awake, p.changed) = (false, true);
                (p.up, p.brisk, p.on) = ([0; SQUARES], [0; SQUARES], [0; SQUARES]);
                p.calm.fill(QUIET);
                p.crept.fill(LINGERS);
                p.qx.fill(0.0);
                p.qy.fill(0.0);
            }
        }
    }

    /// Moves the chosen pages by `dt`.
    fn pass(&mut self, dt: f32) {
        for on in [false, true] {
            for i in 0..self.pages.len() {
                let Some(p) = self.pages[i].as_deref().filter(|p| p.run) else { continue };
                let of = |side: usize| p.links[side].and_then(|j| self.pages[j].as_deref()).filter(|q| q.run).map_or(0, |q| along(if on { &q.on } else { &q.now }, side ^ 1));
                let past = [of(W), of(E), of(S), of(N)];
                let Some(p) = self.pages[i].as_deref_mut() else { continue };
                if on { p.past = past } else { p.wake(&past) }
            }
        }
        self.rim(&[W, E, S, N], |p| &mut p.film);
        self.rim_rows();
        for p in self.pages.iter_mut().flatten().filter(|p| p.run) {
            let most = p.flow(&self.matter, self.lean, dt);
            p.peak = p.peak.max(most);
            if most > STILL {
                (p.still, p.awake, p.changed) = (0.0, true, true);
            }
        }
        self.rim(&[W], |p| &mut p.qx);
        self.rim(&[S], |p| &mut p.qy);
        for p in self.pages.iter_mut().flatten().filter(|p| p.run) {
            p.limit(&self.matter, dt);
        }
        self.rim(&[E, N], |p| &mut p.keep);
        for p in self.pages.iter_mut().flatten().filter(|p| p.run) {
            p.cut();
        }
        self.rim(&[W], |p| &mut p.qx);
        self.rim(&[S], |p| &mut p.qy);
        for p in self.pages.iter_mut().flatten().filter(|p| p.run) {
            self.lost += p.fill(self.lean, &mut self.falls, dt);
        }
    }

    /// The rows behind each running page's rim, for a cell that is taken over from past it.
    fn rim_rows(&mut self) {
        for i in 0..self.pages.len() {
            let Some(mut p) = self.pages[i].take_if(|p| p.run) else { continue };
            for side in 0..4 {
                let on = along(&p.on, side);
                let Some(q) = p.links[side].filter(|_| on != 0).and_then(|j| self.pages[j].as_deref()) else { continue };
                let ((rim, by), (own, _)) = (strip(side, true), strip(side ^ 1, false));
                for k in (0..PAGE).filter(|k| on >> (k / SQUARE) & 1 != 0) {
                    p.row[rim + k * by] = q.row[own + k * by];
                }
            }
            self.pages[i] = Some(p);
        }
    }

    /// Is a floor asked for that has not landed?
    pub(super) fn waiting(&self) -> bool {
        self.sheets.iter().any(|s| s.bed.is_empty())
    }

    /// Lets `dt` seconds pass over a film that does not move.
    pub(super) fn rest(&mut self, dt: f32) {
        self.slow += dt;
        if self.slow >= SLOW {
            let dt = core::mem::take(&mut self.slow);
            self.sheets.iter_mut().filter(|s| !s.bed.is_empty()).for_each(|s| s.old += dt);
            self.age(dt, false);
        }
    }

    fn age(&mut self, dt: f32, ahead: bool) {
        for i in 0..self.pages.len() {
            let Some(p) = self.pages[i].as_deref_mut().filter(|p| p.hidden == ahead) else { continue };
            p.rested += dt;
            if !p.age(&self.matter, dt) && !p.awake {
                self.close(i);
            }
        }
    }

    /// Takes page `i` away, with what is left on it.
    fn close(&mut self, i: usize) {
        let Some(p) = self.pages[i].take() else { return };
        self.lost += p.volume();
        for (side, j) in p.links.into_iter().enumerate() {
            let Some(q) = j.and_then(|j| self.pages[j].as_deref_mut()) else { continue };
            q.links[side ^ 1] = None;
            let (rim, by) = strip(side ^ 1, true);
            for k in 0..PAGE {
                (q.bed[rim + k * by], q.film[rim + k * by]) = (CLIFF, 0.0);
                (q.qx[rim + k * by], q.qy[rim + k * by]) = (0.0, 0.0);
            }
        }
    }

    /// Room for the pages `from` to `to` that are not there yet: when all are taken, those something was laid on longest ago go.
    fn room_for_pages(&mut self, from: [i32; 2], to: [i32; 2]) {
        let within = |p: &Page| (0..2).all(|k| (from[k]..=to[k]).contains(&p.at[k]));
        let free = self.room().1 - self.pages().count();
        let most = ((to[0] - from[0] + 1) * (to[1] - from[1] + 1)) as usize;
        if free >= most {
            return;
        }
        let there = self.pages().filter(|(_, p)| within(p)).count();
        for _ in free..most.saturating_sub(there) {
            let may = |p: &Page| !p.hidden && p.rested > SETTLED && !within(p);
            let Some(i) = self.pages().filter(|(_, p)| may(p)).max_by(|a, b| a.1.rested.total_cmp(&b.1.rested)).map(|(i, _)| i) else { return };
            self.close(i);
        }
    }

    pub(super) fn floor(&self, at: [f32; 2], z: f32) -> Floor {
        let c = at.map(index);
        let Some(s) = self.sheet_at(c, z) else {
            return Floor::Unknown;
        };
        let side = SHEET as i32;
        let Some(&bed) = s.bed.get(c[1].rem_euclid(side) as usize * SHEET + c[0].rem_euclid(side) as usize) else { return Floor::Unknown };
        if bed <= VOID {
            return Floor::Void;
        }
        let page = c.map(|v| v.div_euclid(PAGE as i32));
        // hardly any film is this deep, and most of what asks is in the air
        if z > bed + 0.1 {
            return Floor::At(bed);
        }
        let film = self.page_at(page, s.id).and_then(|i| self.pages[i].as_deref()).map_or(0.0, |p| {
            let [x, y] = c.map(|v| v.rem_euclid(PAGE as i32) as usize);
            p.film[cell(x, y)]
        });
        Floor::At(bed + film)
    }

    /// Lays `volume` m3 down as an ellipse about `at`, `long` by `wide` metres half across, moving at `v`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lay(&mut self, at: [f32; 2], z: f32, along: [f32; 2], long: f32, wide: f32, volume: f32, v: [f32; 2], row: u8) {
        let (long, wide) = (long.min(0.6), wide.min(0.4));
        let (long, wide) = (long.max(CELL * 0.6), wide.max(CELL * 0.6));
        let reach = (long / CELL) as i32 + 1;
        let mid = at.map(index);
        self.room_for_pages(mid.map(|v| (v - reach).div_euclid(PAGE as i32)), mid.map(|v| (v + reach).div_euclid(PAGE as i32)));
        let mut splat = core::mem::take(&mut self.splat);
        splat.clear();
        let mut sum = 0.0;
        for y in mid[1] - reach..=mid[1] + reach {
            for x in mid[0] - reach..=mid[0] + reach {
                let d = [(x as f32 + 0.5) * CELL - at[0], (y as f32 + 0.5) * CELL - at[1]];
                let (l, w) = ((d[0] * along[0] + d[1] * along[1]) / long, (d[1] * along[0] - d[0] * along[1]) / wide);
                let r = (l * l + w * w) * (0.75 + 0.5 * grain(x, y));
                if r >= 1.0 && [x, y] != mid {
                    continue;
                }
                let Some(i) = self.page_for([x, y], z + 0.05) else { continue };
                let k = cell(x.rem_euclid(PAGE as i32) as usize, y.rem_euclid(PAGE as i32) as usize);
                let bed = self.pages[i].as_deref().map_or(CLIFF, |p| p.bed[k]);
                // not onto the top of what it ran into, nor where there is no floor
                if bed > z + 0.03 || bed <= VOID || self.lean && bed < z - 0.08 {
                    continue;
                }
                // what lands across a crevice runs into it
                let gap = self.pages[i].as_deref().map_or(0, |p| p.gap[k]);
                let w = (1.0 - r).max(0.1) * if gap < -1 { 0.1 } else { 1.0 };
                sum += w;
                splat.push((i, k, w));
            }
        }
        if splat.is_empty() {
            self.lost += volume as f64;
        }
        for &(i, k, w) in &splat {
            let Some(p) = self.pages[i].as_deref_mut() else { continue };
            let h = volume * w / (sum * CELL * CELL);
            if h > p.film[k] {
                p.row[k] = row;
            }
            p.film[k] += h;
            p.qx[k] += h * v[0] * 0.6;
            p.qy[k] += h * v[1] * 0.6;
            p.stir(k);
            p.hidden |= self.hides;
        }
        self.splat = splat;
    }

    /// The cells a foot comes down on, or with `ring` those close round it: page, cell and how firmly. `make` opens the pages
    /// it needs. Answers the whole of it, cells with no page included.
    fn under(&mut self, s: &Step, ring: bool, make: bool, out: &mut Vec<(usize, usize, f32)>) -> f32 {
        out.clear();
        let by = if ring { 1.35 } else { 1.0 };
        let reach = (s.long.max(s.wide) * by / CELL) as i32 + 1;
        let (mid, z) = ([s.at[0], s.at[1]].map(index), s.at[2] + 0.05);
        let mut all = 0.0;
        for y in mid[1] - reach..=mid[1] + reach {
            for x in mid[0] - reach..=mid[0] + reach {
                let d = [(x as f32 + 0.5) * CELL - s.at[0], (y as f32 + 0.5) * CELL - s.at[1]];
                let w = s.press(d, by);
                if w <= 0.0 || ring && s.press(d, 1.0) > 0.0 {
                    continue;
                }
                all += w;
                let c = [x, y];
                let i = if make { self.page_for(c, z) } else { self.sheet_at(c, z).map(|s| s.id).and_then(|id| self.page_at(c.map(|v| v.div_euclid(PAGE as i32)), id)) };
                let Some(i) = i else { continue };
                let k = cell(x.rem_euclid(PAGE as i32) as usize, y.rem_euclid(PAGE as i32) as usize);
                if self.pages[i].as_deref().is_some_and(|p| (p.bed[k] - s.at[2]).abs() < STANDS) {
                    out.push((i, k, w));
                }
            }
        }
        all
    }

    /// A foot comes down: what it stands in then, some of which it presses out to its sides. `None` on dry ground.
    pub(super) fn dip(&mut self, s: &Step) -> Option<Dip> {
        let mut cells = core::mem::take(&mut self.splat);
        let all = self.under(s, false, false, &mut cells);
        let (mut wet, mut sum, mut square, mut most, mut row) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0);
        for &(i, k, w) in &cells {
            let Some(p) = self.pages[i].as_deref() else { continue };
            let d = p.meets(k);
            if d > DRY {
                (wet, sum, square) = (wet + w, sum + d * w, square + d * d * w);
                if d > most {
                    (most, row) = (d, p.row[k]);
                }
            }
        }
        let dip = (sum > 0.0 && wet > 0.04 * all).then(|| Dip { deep: square / sum, share: wet / all, row });
        if dip.is_some() {
            let mut round = Vec::new();
            self.under(s, true, false, &mut round);
            // out to the sides, into the joints first
            for (i, k, w) in &mut round {
                *w *= self.pages[*i].as_deref().map_or(0.0, |p| if p.gap[*k] < -1 { 0.1 } else { 1.0 });
            }
            let room: f32 = round.iter().map(|c| c.2).sum();
            let mut out = 0.0;
            for &(i, k, w) in cells.iter().filter(|_| room > 0.0) {
                let Some(p) = self.pages[i].as_deref_mut() else { continue };
                let t = p.meets(k) * w * PRESSES;
                p.film[k] -= t;
                out += t;
                p.stir(k);
            }
            for &(i, k, w) in &round {
                let Some(p) = self.pages[i].as_deref_mut() else { continue };
                let h = out * w / room;
                if h > p.film[k] {
                    p.row[k] = row;
                }
                p.film[k] += h;
                p.stir(k);
            }
        }
        self.splat = cells;
        dip
    }

    /// Takes up to `volume` m3 from under a foot and close round it: how much that was.
    pub(super) fn soak_up(&mut self, s: &Step, volume: f32) -> f32 {
        let mut cells = core::mem::take(&mut self.splat);
        let mut took = 0.0;
        for ring in [false, true] {
            self.under(s, ring, false, &mut cells);
            let there = cells.iter().map(|&(i, k, _)| self.pages[i].as_deref().map_or(0.0, |p| p.film[k])).sum::<f32>() * CELL * CELL;
            let part = if there > 0.0 { ((volume - took) / there).clamp(0.0, 0.5) } else { 0.0 };
            for &(i, k, _) in &cells {
                let Some(p) = self.pages[i].as_deref_mut() else { continue };
                took += p.film[k] * part * CELL * CELL;
                p.film[k] *= 1.0 - part;
                p.changed = true;
            }
        }
        self.splat = cells;
        took
    }

    /// A wet foot leaves its mark on what it touches: the stones' tops, not the joints between them.
    pub(super) fn mark(&mut self, s: &Step, row: u8, strong: f32, volume: f32) -> Trod {
        let (at, z) = ([s.at[0], s.at[1]], s.at[2] + 0.05);
        if self.sheet_at(at.map(index), z).is_none() {
            self.want(at, s.at[2]);
        }
        match self.sheet_at(at.map(index), z) {
            Some(s) if s.bed.is_empty() => return Trod::Waits,
            Some(_) => {}
            None => return Trod::Done,
        }
        let make = self.pages().count() + SPARED < FLOOR_PAGES;
        let mut cells = core::mem::take(&mut self.splat);
        self.under(s, false, make, &mut cells);
        for (i, k, w) in &mut cells {
            *w *= self.pages[*i].as_deref().filter(|p| p.film[*k] < RUN_OFF).map_or(0.0, |p| ((GIVES - p.sunk(*k)) / (0.5 * GIVES)).clamp(0.0, 1.0));
        }
        cells.retain(|c| c.2 > 0.0);
        let sum: f32 = cells.iter().map(|c| c.2).sum();
        let stick = self.matter.get(row as usize).map_or(0.0, |m| m.stick);
        for &(i, k, w) in &cells {
            let Some(p) = self.pages[i].as_deref_mut() else { continue };
            // no more than clings there: a print does not run
            let h = (volume * w / (sum * CELL * CELL)).min(stick - p.film[k]).max(0.0);
            let (x, y) = (k % ROW, k / ROW);
            let stain = (0.45 + 0.55 * strong * w * (0.8 + 0.4 * grain(x as i32 + p.at[0], y as i32 + p.at[1]))).min(1.0);
            if stain <= p.stain[k] {
                continue;
            }
            (p.stain[k], p.row[k], p.trod[k]) = (stain, row, true);
            p.film[k] += h;
            p.changed = true;
        }
        self.splat = cells;
        Trod::Done
    }

    pub(super) fn wipe(&mut self, at: [f32; 2], radius: f32) {
        for p in self.pages.iter_mut().flatten() {
            for y in 0..PAGE {
                for x in 0..PAGE {
                    let w = [(p.at[0] * PAGE as i32 + x as i32) as f32, (p.at[1] * PAGE as i32 + y as i32) as f32];
                    let d = [(w[0] + 0.5) * CELL - at[0], (w[1] + 0.5) * CELL - at[1]];
                    if sqrt_f32(d[0] * d[0] + d[1] * d[1]) <= radius {
                        let k = cell(x, y);
                        (p.film[k], p.stain[k], p.qx[k], p.qy[k]) = (0.0, 0.0, 0.0, 0.0);
                        p.changed = true;
                    }
                }
            }
        }
    }

    /// Has page `i` shown again though nothing changed.
    pub fn again(&mut self, i: usize) {
        if let Some(p) = self.pages.get_mut(i).and_then(Option::as_deref_mut) {
            p.changed = true;
        }
    }

    pub fn volume(&self) -> f64 {
        self.pages().map(|(_, p)| p.volume()).sum()
    }

    /// The least corner of page `i`, m; `None` of a slot with none.
    pub fn page_corner(&self, i: usize) -> Option<[f32; 2]> {
        self.pages.get(i)?.as_deref().map(|p| p.at.map(|v| v as f32 * PAGE as f32 * CELL))
    }

    pub fn slots(&self) -> usize {
        self.pages.len()
    }

    /// Another turn in which some changed pages may be shown.
    pub(super) fn wait(&mut self) {
        self.pages.iter_mut().flatten().filter(|p| p.changed).for_each(|p| p.waits += 1);
    }

    /// How much page `i` wants to be shown: the more moves on it and the longer it waited the more, 0 for one that did not change.
    pub(super) fn urges(&self, i: usize) -> u32 {
        let p = self.pages.get(i).and_then(Option::as_deref).filter(|p| p.changed && !p.hidden);
        p.map_or(0, |p| (p.waits + 1) * (1 + p.brisk.iter().map(|b| b.count_ones()).sum::<u32>()))
    }

    /// Page `i` with its rim as the renderer reads it, when it changed since it was last taken. Answers its lowest and
    /// highest shown height.
    pub fn show(&mut self, i: usize, out: &mut [Shown; CELLS]) -> Option<[f32; 2]> {
        let mut p = self.pages.get_mut(i)?.take_if(|p| p.changed && !p.hidden)?;
        (p.changed, p.waits) = (false, 0);
        let mut span = [f32::MAX, f32::MIN];
        for side in 0..4 {
            let Some(q) = p.links[side].and_then(|j| self.pages[j].as_deref()) else { continue };
            let ((rim, by), (own, _)) = (strip(side, true), strip(side ^ 1, false));
            for k in 0..PAGE {
                let (to, from) = (rim + k * by, own + k * by);
                (p.film[to], p.stain[to], p.row[to]) = (q.film[from], q.stain[from], q.row[from]);
            }
        }
        // the rows with a wet one beside them: elsewhere there is no shore to look for
        let wet: Vec<bool> = p.film.chunks_exact(ROW).map(|r| r.iter().any(|&h| h > DRY)).collect();
        let near = |y: usize| wet[y.saturating_sub(1)..(y + 2).min(ROW)].contains(&true);
        let near: Vec<bool> = (0..ROW).map(near).collect();
        for (k, o) in out.iter_mut().enumerate() {
            // what hangs under an edge is no film
            let (h, st) = if p.bed[k] > VOID { (p.film[k], p.stain[k]) } else { (0.0, 0.0) };
            let bed = if p.bed[k] >= CLIFF { VOID } else { p.bed[k] };
            let surface = if h > DRY { bed + h } else { Some(k).filter(|k| near[k / ROW]).and_then(|k| p.shore(k)).map_or(bed - 2e-3, |level| level.min(bed - 5e-4)) };
            if h > 0.0 || st > 0.0 {
                span = [lo(span[0], surface), hi(span[1], surface)];
            }
            let film = lo(h * 64_000.0, 65_535.0) as u32;
            *o = Shown { surface, packed: film | ((st * 255.0) as u32) << 16 | (p.row[k] as u32) << 24 };
        }
        calm(out, &p.bed, &p.film);
        self.pages[i] = Some(p);
        Some(span)
    }
}
