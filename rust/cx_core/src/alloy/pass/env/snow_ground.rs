//! What an area's snow lies on, baked into one square RGBA8 map over the whole of it ("cx_wx_snowmap.glsl" reads it):
//! - **r** how well the ground holds snow: 1 in the open, about 0.3 to 0.45 on a road,
//! - **g** the drifts: scoured at 0, even at 0.5, deep at 1, with the banks along the roads,
//! - **b** how trodden the snow is: along roads and their banks, at doors and round fires,
//! - **a** how much a fire or a doorway melts it.
//!
//! Every player of an area has to get the same bytes, so what goes in is the area's own (tiles, walkmesh, still objects, the seeds of
//! its pattern), it is rounded before it is used, and where two things meet in a texel the larger counts, whichever came first.
//!
//! The work is cut into rows ([`SnowGround::step`]): a frame does as many as it has time for, and how many makes no difference.

use alloc::vec::Vec;

use crate::alloy::sims::fluid_water::next_2da_token;
use crate::math::scalar::{clamp_f32, cos_f32, floor_f32, pow_f32, round_ties_even_f32, sin_f32, sqrt_f32};

/// Metres of a tile's side.
const TILE_M: i32 = 10;
/// Metres the map goes on past the area, where its roads run out and everything turns even.
pub const MARGIN_M: i32 = if cfg!(miri) { 2 } else { 20 };
/// Fewer under Miri, and a narrower margin: it takes minutes over a map of full size and finds the same faults in a small one.
const TEXELS_PER_M: i32 = if cfg!(miri) { 1 } else { 3 };
pub const SIDE_MAX: i32 = 1024;
/// Tiles along a side, twice what the game allows.
pub const CELLS_MAX: i32 = 64;
/// Door places read of one tileset, and fires of one area.
const HOOKS_MAX: usize = 1 << 14;
const FIRES_MAX: usize = 1 << 12;
/// Faces kept of materials that name their own share of the snow.
const MARKS_MAX: usize = 1 << 18;

/// What a floor is made of. Of two at one height the higher number is kept.
pub mod kind {
    /// Nobody walks on it.
    pub const NONE: u8 = 0;
    pub const WATER: u8 = 1;
    /// Grass, leaves, sand or snow: the ground a road stands out from.
    pub const SOFT: u8 = 2;
    pub const DIRT: u8 = 3;
    pub const WOOD: u8 = 4;
    pub const STONE: u8 = 5;
    /// The table calls it a road.
    pub const ROAD: u8 = 6;
    pub const COUNT: usize = 7;
}

/// What a name of a tile's side or corner says ([`word`]).
pub mod says {
    pub const ROAD: u32 = 1;
    pub const TREES: u32 = 2;
}

const ROAD_WORDS: [&[u8]; 5] = [b"road", b"street", b"path", b"trail", b"lane"];
const TREE_WORDS: [&[u8]; 2] = [b"tree", b"forest"];

fn has_any(name: &[u8], words: &[&[u8]]) -> bool {
    words.iter().any(|w| name.windows(w.len()).any(|at| at.eq_ignore_ascii_case(w)))
}

/// What the name a tileset gives a tile's side or corner says of the snow there. There is a tree in every street.
pub fn word(name: &[u8]) -> u32 {
    if has_any(name, &ROAD_WORDS) {
        says::ROAD
    } else if has_any(name, &TREE_WORDS) {
        says::TREES
    } else {
        0
    }
}

/// The kinds of the rows of "surfacemat.2da". A module may bring its own, so the names say it first and the step's sound second.
pub struct Surfaces([u8; 256]);

impl Default for Surfaces {
    /// The game's own table.
    fn default() -> Self {
        let mut of = [kind::NONE; 256];
        for (k, rows) in [
            (kind::DIRT, &[1][..]),
            (kind::SOFT, &[3, 14, 19, 20]),
            (kind::STONE, &[4, 9, 10, 18, 21, 22, 30]),
            (kind::WOOD, &[5]),
            (kind::WATER, &[6, 11, 12, 13]),
        ] {
            rows.iter().for_each(|&r: &usize| of[r] = k);
        }
        Surfaces(of)
    }
}

impl Surfaces {
    /// The table of a file, or the game's own where it has no names or nothing of it can be walked on.
    pub fn parse(file: &[u8]) -> Surfaces {
        let mut lines = file.split(|&b| b == b'\n').filter(|l| next_2da_token(l, &mut 0).is_some()).skip(1).peekable();
        lines.next_if(|l| next_2da_token(l, &mut 0).is_some_and(|w| w.len() >= 8 && w[..8].eq_ignore_ascii_case(b"default:")));
        let names = lines.next().unwrap_or(&[]);
        let column = |name: &[u8]| words(names).position(|w| w.eq_ignore_ascii_case(name));
        let (Some(label), Some(walk)) = (column(b"label"), column(b"walk")) else { return Surfaces::default() };
        let (name, sound) = (column(b"name"), column(b"sound"));
        let mut of = [kind::NONE; 256];
        for (row, line) in of.iter_mut().zip(lines) {
            // behind the row's own number
            let cell = |c: Option<usize>| c.and_then(|c| words(line).nth(c + 1)).unwrap_or(b"");
            if cell(Some(walk)) == b"1" {
                *row = Self::kind(cell(Some(label)), cell(name), cell(sound));
            }
        }
        if of.iter().all(|&k| k == kind::NONE) { Surfaces::default() } else { Surfaces(of) }
    }

    fn kind(label: &[u8], name: &[u8], sound: &[u8]) -> u8 {
        const WORDS: [(u8, &[&[u8]]); 6] = [
            (kind::ROAD, &ROAD_WORDS),
            (kind::WATER, &[b"water", b"puddle", b"swamp", b"mud"]),
            (kind::SOFT, &[b"grass", b"leaves", b"snow", b"sand", b"moss"]),
            (kind::DIRT, &[b"dirt", b"earth", b"gravel"]),
            (kind::STONE, &[b"stone", b"rock", b"cobble", b"brick", b"marble", b"carpet", b"metal"]),
            (kind::WOOD, &[b"wood", b"plank"]),
        ];
        const SOUNDS: [(u8, &[&[u8]]); 5] = [
            (kind::SOFT, &[b"gr", b"lv", b"sw", b"sd"]),
            (kind::DIRT, &[b"dt"]),
            (kind::STONE, &[b"st", b"cp", b"mt"]),
            (kind::WOOD, &[b"wd"]),
            (kind::WATER, &[b"wt"]),
        ];
        let of = |text: &[u8], table: &[(u8, &[&[u8]])]| table.iter().find(|(_, w)| has_any(text, w)).map(|t| t.0);
        of(label, &WORDS).or_else(|| of(name, &WORDS)).or_else(|| of(sound, &SOUNDS)).unwrap_or(kind::STONE)
    }

    /// The kind of a face's surface material.
    pub fn of(&self, surface: u32) -> u8 {
        self.0.get(surface as usize).copied().unwrap_or(kind::NONE)
    }
}

fn words(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    core::iter::from_fn(move || next_2da_token(line, &mut at))
}

/// Where a tileset lets a door stand, in metres from the middle of its tile before the tile is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hook {
    pub tile: i32,
    pub at: [f32; 2],
}

/// The door places of a ".set" file, by tile: its sections "[TILEnDOORk]".
pub fn hooks(file: &[u8]) -> Vec<Hook> {
    let mut out: Vec<Hook> = Vec::new();
    let mut open = false;
    for line in file.split(|&b| b == b'\n') {
        let line = line.trim_ascii();
        if let [b'[', name @ .., b']'] = line {
            let tile = section_tile(name);
            open = tile.is_some() && out.len() < HOOKS_MAX;
            if let (true, Some(tile)) = (open, tile) {
                out.push(Hook { tile, at: [0.0; 2] });
            }
        } else if open
            && let Some(eq) = line.iter().position(|&b| b == b'=')
            && let [axis @ (b'x' | b'X' | b'y' | b'Y')] = line[..eq].trim_ascii()
            && let Some(v) = core::str::from_utf8(line[eq + 1..].trim_ascii()).ok().and_then(|s| s.parse::<f32>().ok())
            && let Some(hook) = out.last_mut()
        {
            hook.at[usize::from(axis.eq_ignore_ascii_case(&b'y'))] = if v.is_finite() { clamp_f32(v, -5.0, 5.0) } else { 0.0 };
        }
    }
    out.sort_by_key(|h| h.tile);
    out
}

/// The tile a section "TILE12DOOR0" is about.
fn section_tile(name: &[u8]) -> Option<i32> {
    let rest = name.strip_prefix(b"TILE").or_else(|| name.strip_prefix(b"Tile"))?;
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if !rest[digits..].get(..4)?.eq_ignore_ascii_case(b"door") {
        return None;
    }
    core::str::from_utf8(&rest[..digits]).ok()?.parse().ok()
}

/// One tile of the area as its tileset has it: sides in the engine's order (top, bottom, left, right), corners in its order
/// (top left, top right, bottom left, bottom right), each as [`says`] has them, and the quarter turns against the clock.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    pub id: i32,
    pub turns: i32,
    pub sides: [u32; 4],
    pub corners: [u32; 4],
}

/// A triangle of the area's ground in metres, and its row of "surfacemat.2da".
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Face {
    pub p: [[f32; 3]; 3],
    pub surface: u32,
}

/// The topmost floor of a texel.
#[derive(Clone, Copy)]
struct Floor {
    /// Centimetres.
    z: i16,
    kind: u8,
    /// How much of a road it is.
    road: u8,
}

const NO_FLOOR: Floor = Floor { z: i16::MIN, kind: kind::NONE, road: 0 };

/// What is next to a texel in its own row, in texels: the nearest road with its weight, and the nearest place that is none.
#[derive(Clone, Copy, Default)]
struct Near {
    road: u8,
    weight: u8,
    open: u8,
}

/// Texels around a road's edge that know of it.
const REACH: usize = 6;
const FAR: u8 = REACH as u8 + 1;

/// The pattern of the drifts, rounded: nobody is a step ahead for having come earlier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    lays: [Lay; 2],
    /// Of [`MIX_STEPS`].
    mix: i32,
}

/// One pattern and how it lies: the heading of the wind that laid it, of [`WIND_STEPS`] to the turn, and the area's own offset
/// in centimetres. A wind that turned would sweep what lies already over the ground, so each keeps its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Lay {
    seed: u32,
    wind: i32,
    offset: [i32; 2],
}

pub const MIX_STEPS: i32 = 24;
const WIND_STEPS: f32 = 64.0;

/// The drifts of one seed at every fourth texel, from one node before the map's first texel on. What lies between is a smooth
/// curve through them: the lit stage shades their slope, and where straight lines met the snow showed their squares.
#[derive(Default)]
struct Field {
    of: Option<Lay>,
    v: Vec<i16>,
}

const FIELD_STEP: usize = 4;
const FIELD_ONE: f32 = 2048.0;
/// Metres across the wind, and share, of each size of drift; along the wind they are longer by [`STRETCH`].
const DRIFTS: [(f32, f32); 3] = [(38.0, 1.0), (17.0, 0.62), (7.0, 0.3)];
const STRETCH: f32 = 2.2;
/// Brings the sum of [`DRIFTS`] to a spread of about 1.
const DRIFT_GAIN: f32 = 3.3;
/// How little of the drifts is left where a tile's corner is wooded.
const TREES_TAKE: f32 = 0.14;

/// Metres from the middle of a road that only its tile's sides tell of to its edge.
const PATH_HALF_M: f32 = 1.45;
/// What a full road holds, and how far it goes either way.
const ROAD_HOLDS: f32 = 0.375;
const ROAD_VARIES: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
enum Stage {
    /// Takes what it is fed.
    Open,
    Marks,
    Cells,
    Margin,
    Across,
    Down,
    Stamps,
    FieldA,
    FieldB,
    Compose,
    Done,
}

/// The map of one area while it is made, and after: a new pattern needs only its second half again.
pub struct SnowGround {
    cells: [usize; 2],
    /// Texels and metres of a side.
    side: usize,
    metres: i32,
    surfaces: Surfaces,
    hooks: Vec<Hook>,
    tiles: Vec<Tile>,
    /// How wooded each corner between tiles is, 0 or 1.
    trees: Vec<u8>,
    marks: Vec<(Face, u8)>,
    fires: Vec<[f32; 3]>,
    doors: Vec<[f32; 2]>,
    floor: Vec<Floor>,
    near: Vec<Near>,
    /// How much of a bank, and of a road, each texel is: what the drifts give way to.
    bank: Vec<u8>,
    road: Vec<u8>,
    fields: [Field; 2],
    look: Look,
    out: Vec<u8>,
    roots: [f32; REACH * REACH + 1],
    stage: Stage,
    row: usize,
}

fn filled<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
    let mut out = Vec::new();
    out.try_reserve_exact(n).ok()?;
    out.resize(n, v);
    Some(out)
}

/// Texels and metres of the side of an area's map.
pub fn fit(w: i32, h: i32) -> Option<(i32, i32)> {
    if !(1..=CELLS_MAX).contains(&w) || !(1..=CELLS_MAX).contains(&h) {
        return None;
    }
    let metres = w.max(h) * TILE_M + 2 * MARGIN_M;
    Some(((metres * TEXELS_PER_M).min(SIDE_MAX), metres))
}

impl SnowGround {
    /// A map for an area of `w` by `h` tiles that waits for them, or `None` for a size no area has or without the memory for it.
    pub fn new(w: i32, h: i32) -> Option<SnowGround> {
        let (side, metres) = fit(w, h)?;
        let (w, h, side) = (w as usize, h as usize, side as usize);
        let n = side * side;
        Some(SnowGround {
            cells: [w, h],
            side,
            metres,
            surfaces: Surfaces::default(),
            hooks: Vec::new(),
            tiles: filled(w * h, Tile { id: -1, ..Tile::default() })?,
            trees: filled((w + 1) * (h + 1), 0)?,
            marks: Vec::new(),
            fires: Vec::new(),
            doors: Vec::new(),
            floor: filled(n, NO_FLOOR)?,
            near: filled(n, Near::default())?,
            bank: filled(n, 0)?,
            road: filled(n, 0)?,
            fields: Default::default(),
            look: Look::default(),
            out: filled(n * 4, 0)?,
            roots: core::array::from_fn(|k| sqrt_f32(k as f32)),
            stage: Stage::Open,
            row: 0,
        })
    }

    pub fn side(&self) -> usize {
        self.side
    }

    /// Where the map lies: the place of its corner, its share of a metre, and 1. What a shader takes to find a place on it.
    pub fn lies(&self) -> [f32; 4] {
        [-MARGIN_M as f32, -MARGIN_M as f32, 1.0 / self.metres as f32, 1.0]
    }

    /// The map, once [`SnowGround::step`] says it is done: rows from the south, four bytes a texel.
    pub fn pixels(&self) -> Option<&[u8]> {
        (self.stage == Stage::Done).then_some(&self.out[..])
    }

    /// About the most snow that stands at a place, in metres: what rides on top of it is raised by so much. `cover`, `full_m` and
    /// `roads` are the stage's `uWeather.y`, `uSnowForm.z` and `uSnowForm.y`. Open ground where the map has nothing to say.
    pub fn stands(&self, at: [f32; 2], cover: f32, full_m: f32, roads: f32) -> f32 {
        let texel = at.map(|v| floor_f32((v + MARGIN_M as f32) / self.texel_m()));
        let inside = texel.iter().all(|t| (0.0..self.side as f32).contains(t));
        let here = self.pixels().filter(|_| inside).map(|p| {
            let k = 4 * (texel[1] as usize * self.side + texel[0] as usize);
            [p[k], p[k + 1], p[k + 3]].map(|v| f32::from(v) / 255.0)
        });
        let [holds, drift, heat] = here.unwrap_or([1.0, 0.5, 0.0]);
        stands(1.0 + (holds - 1.0) * clamp_f32(roads, 0.0, 1.0), drift, heat, clamp_f32(cover, 0.0, 1.0), full_m)
    }

    /// "surfacemat.2da", before any face.
    pub fn surfaces(&mut self, file: &[u8]) {
        self.surfaces = Surfaces::parse(file);
    }

    /// The area's ".set" file, before any tile. Gives the number of its door places.
    pub fn tileset(&mut self, file: &[u8]) -> usize {
        self.hooks = hooks(file);
        self.hooks.len()
    }

    /// The tile at `x`, `y`.
    pub fn tile(&mut self, x: i32, y: i32, tile: Tile) {
        let [w, h] = self.cells;
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return };
        if self.stage != Stage::Open || x >= w || y >= h {
            return;
        }
        self.tiles[y * w + x] = tile;
        let turns = tile.turns.rem_euclid(4) as usize;
        for (k, [dx, dy]) in [[1, 1], [0, 1], [0, 0], [1, 0]].into_iter().enumerate() {
            // against the clock from the corner up and to the right
            let says = tile.corners[[1, 0, 2, 3][(k + 4 - turns) % 4]];
            let at = &mut self.trees[(y + dy) * (w + 1) + x + dx];
            *at = (*at).max(u8::from(says & says::TREES != 0));
        }
        let from = self.hooks.partition_point(|h| h.tile < tile.id);
        for hook in self.hooks[from..].iter().take_while(|h| h.tile == tile.id) {
            if self.doors.len() == HOOKS_MAX {
                break;
            }
            let [a, b] = hook.at;
            let [a, b] = [[a, b], [-b, a], [-a, -b], [b, -a]][turns];
            let mid = |cell: usize| (cell as i32 * TILE_M + TILE_M / 2) as f32;
            self.doors.push([mid(x) + a, mid(y) + b]);
        }
    }

    /// Faces of the area's walkmesh, in any order and as often as they come.
    pub fn faces(&mut self, faces: &[Face]) {
        if self.stage != Stage::Open {
            return;
        }
        for f in faces {
            let of = self.surfaces.of(f.surface);
            if of == kind::NONE {
                continue;
            }
            let floor = &mut self.floor;
            raster(self.side, self.metres, &f.p, |at, z| {
                let t = &mut floor[at];
                if (z, of) > (t.z, t.kind) {
                    *t = Floor { z, kind: of, road: 0 };
                }
            });
        }
    }

    /// Faces drawn with a material that names the share of the snow it holds: a road, as far as that share is less.
    pub fn marks(&mut self, faces: &[Face], holds: f32) {
        let weight = (clamp_f32((1.0 - holds) / (1.0 - ROAD_HOLDS), 0.0, 1.0) * 255.0 + 0.5) as u8;
        let room = MARKS_MAX - self.marks.len().min(MARKS_MAX);
        if self.stage != Stage::Open || weight == 0 || self.marks.try_reserve(faces.len().min(room)).is_err() {
            return;
        }
        self.marks.extend(faces.iter().take(room).map(|f| (*f, weight)));
    }

    /// A flame that is always there.
    pub fn fire(&mut self, at: [f32; 3]) {
        if self.stage == Stage::Open && self.fires.len() < FIRES_MAX && at.iter().all(|v| v.abs() < 4096.0) {
            self.fires.push(at);
        }
    }

    /// No more is fed: the map can be worked out.
    pub fn close(&mut self) {
        if self.stage == Stage::Open {
            (self.stage, self.row) = (Stage::Marks, 0);
        }
    }

    /// The pattern of the drifts: two seeds, each with the way its wind blew in radians, how far it has gone from the first to the second,
    /// and the area's own offset in metres. True when it is another than the map has, whose drifts are then worked out again.
    pub fn look(&mut self, seeds: [u32; 2], winds: [f32; 2], mix: f32, offset: [f32; 2]) -> bool {
        let sane = |v: f32, most: f32| if v.is_finite() { clamp_f32(v, -most, most) } else { 0.0 };
        let offset = offset.map(|v| round_ties_even_f32(sane(v, 20_000.0) * 100.0) as i32);
        let lay = |k: usize| Lay {
            seed: seeds[k],
            wind: (round_ties_even_f32(sane(winds[k], 1000.0) / core::f32::consts::TAU * WIND_STEPS) as i32).rem_euclid(WIND_STEPS as i32),
            offset,
        };
        let want = Look {
            lays: [lay(0), lay(1)],
            mix: round_ties_even_f32(clamp_f32(sane(mix, 1.0), 0.0, 1.0) * MIX_STEPS as f32) as i32,
        };
        if want == self.look {
            return false;
        }
        // a day on, the second seed is the first
        if self.fields[1].of == Some(want.lays[0]) || self.fields[0].of == Some(want.lays[1]) {
            self.fields.swap(0, 1);
        }
        self.look = want;
        if self.stage >= Stage::FieldA {
            (self.stage, self.row) = (Stage::FieldA, 0);
        }
        true
    }

    /// Does `rows` rows more, and says whether the map is done.
    pub fn step(&mut self, rows: usize) -> bool {
        let mut left = rows;
        while left > 0 && !matches!(self.stage, Stage::Open | Stage::Done) {
            if self.row < self.rows() {
                self.work(self.row);
                (self.row, left) = (self.row + 1, left - 1);
            } else {
                self.next();
            }
        }
        if left == 0 && self.stage != Stage::Open && self.row >= self.rows() {
            self.next();
        }
        self.stage == Stage::Done
    }

    /// Pieces of about one row's work that the stage has.
    fn rows(&self) -> usize {
        match self.stage {
            Stage::Open | Stage::Done => 0,
            Stage::Marks => self.marks.len(),
            Stage::Cells => self.tiles.len(),
            Stage::Margin | Stage::Across | Stage::Down | Stage::Compose => self.side,
            Stage::Stamps => self.doors.len() + self.fires.len(),
            Stage::FieldA => self.field_rows(0),
            Stage::FieldB => self.field_rows(1),
        }
    }

    fn nodes(&self) -> usize {
        self.side.div_ceil(FIELD_STEP) + 3
    }

    fn field_rows(&self, k: usize) -> usize {
        if self.fields[k].of == Some(self.look.lays[k]) { 0 } else { self.nodes() }
    }

    fn next(&mut self) {
        let now = self.stage;
        for (k, stage) in [Stage::FieldA, Stage::FieldB].into_iter().enumerate() {
            if now == stage {
                self.fields[k].of = Some(self.look.lays[k]);
            }
        }
        self.row = 0;
        self.stage = match now {
            Stage::Open => Stage::Open,
            Stage::Marks => Stage::Cells,
            Stage::Cells => Stage::Margin,
            Stage::Margin => Stage::Across,
            Stage::Across => Stage::Down,
            Stage::Down => Stage::Stamps,
            Stage::Stamps => Stage::FieldA,
            Stage::FieldA => Stage::FieldB,
            Stage::FieldB => Stage::Compose,
            Stage::Compose | Stage::Done => Stage::Done,
        };
        if now == Stage::Stamps {
            // nothing after this asks what the map was made of
            (self.marks, self.fires, self.doors, self.hooks) = Default::default();
            (self.floor, self.near) = Default::default();
        }
    }

    fn work(&mut self, at: usize) {
        match self.stage {
            Stage::Open | Stage::Done => (),
            Stage::Marks => self.mark(at),
            Stage::Cells => self.cell(at),
            Stage::Margin => self.margin(at),
            Stage::Across => self.across(at),
            Stage::Down => self.down(at),
            Stage::Stamps => match at.checked_sub(self.doors.len()) {
                None => self.door(at),
                Some(k) => self.melt(k),
            },
            Stage::FieldA => self.field(0, at),
            Stage::FieldB => self.field(1, at),
            Stage::Compose => self.compose(at),
        }
    }

    fn mark(&mut self, at: usize) {
        let (face, weight) = self.marks[at];
        let floor = &mut self.floor;
        raster(self.side, self.metres, &face.p, |at, z| {
            let t = &mut floor[at];
            if t.kind != kind::NONE && (i32::from(t.z) - i32::from(z)).abs() <= 50 {
                t.road = t.road.max(weight);
            }
        });
    }

    /// The first texel whose middle is at `metres` of the area or past it.
    fn texel_from(&self, metres: i32) -> usize {
        let (m, n) = (i64::from(metres + MARGIN_M), self.side as i64);
        let side = i64::from(self.metres);
        // (i + 1/2) * side / n >= m
        ((2 * m * n - side + 2 * side - 1).div_euclid(2 * side)).clamp(0, n) as usize
    }

    /// The area's metres at the middle of a texel.
    fn metre_at(&self, texel: usize) -> f32 {
        (texel as f32 + 0.5) * self.texel_m() - MARGIN_M as f32
    }

    fn texel_m(&self) -> f32 {
        self.metres as f32 / self.side as f32
    }

    /// Finds the road of a tile: what its walkmesh sets off from the rest of it, or else the way between the sides its tileset calls a road.
    /// A tile that is all dirt or all stone is a field or a square.
    fn cell(&mut self, at: usize) {
        let (cx, cy) = (at % self.cells[0], at / self.cells[0]);
        let span = |c: usize| self.texel_from(c as i32 * TILE_M)..self.texel_from((c as i32 + 1) * TILE_M);
        let (xs, ys) = (span(cx), span(cy));
        let mut n = [0u32; kind::COUNT];
        for y in ys.clone() {
            for t in &self.floor[y * self.side + xs.start..y * self.side + xs.end] {
                n[t.kind as usize] += 1;
            }
        }
        let tile = self.tiles[at];
        let sides = world_sides(&tile);
        let (weights, path) = road_of(&n, sides != 0);
        if weights == [0; kind::COUNT] && !path {
            return;
        }
        let mid = |c: usize| (c as i32 * TILE_M + TILE_M / 2) as f32;
        for y in ys {
            for x in xs.clone() {
                let k = y * self.side + x;
                let t = self.floor[k];
                let mut road = weights[t.kind as usize];
                if path
                    && !matches!(t.kind, kind::NONE | kind::WATER)
                    && way_m(sides, self.metre_at(x) - mid(cx), self.metre_at(y) - mid(cy)) < PATH_HALF_M
                {
                    road = 255;
                }
                self.floor[k].road = t.road.max(road);
            }
        }
    }

    /// Past the area its edge goes on, so that a road runs out straight.
    fn margin(&mut self, y: usize) {
        let inside = |cells: usize| (self.texel_from(0), self.texel_from(cells as i32 * TILE_M) - 1);
        let (xs, ys) = (inside(self.cells[0]), inside(self.cells[1]));
        let from = y.clamp(ys.0, ys.1);
        for x in 0..self.side {
            let to = y * self.side + x;
            let of = from * self.side + x.clamp(xs.0, xs.1);
            if of != to {
                self.floor[to].road = self.floor[of].road;
            }
        }
    }

    fn across(&mut self, y: usize) {
        let row = y * self.side..(y + 1) * self.side;
        let (floor, near) = (&self.floor[row.clone()], &mut self.near[row]);
        let reach = |from: &mut Option<(usize, u8)>, x: usize, t: &Floor, n: &mut Near| {
            if t.road != 0 {
                *from = Some((x, t.road));
            }
            if let Some((at, weight)) = *from {
                let d = x.abs_diff(at).min(FAR as usize) as u8;
                if (d, u8::MAX - weight) < (n.road, u8::MAX - n.weight) {
                    (n.road, n.weight) = (d, weight);
                }
            }
        };
        let open = |from: &mut Option<usize>, x: usize, t: &Floor, n: &mut Near| {
            if t.road == 0 {
                *from = Some(x);
            }
            n.open = n.open.min(from.map_or(FAR as usize, |at| x.abs_diff(at).min(FAR as usize)) as u8);
        };
        let (mut road, mut bare) = (None, None);
        for (x, (t, n)) in floor.iter().zip(near.iter_mut()).enumerate() {
            *n = Near { road: FAR, weight: 0, open: FAR };
            reach(&mut road, x, t, n);
            open(&mut bare, x, t, n);
        }
        (road, bare) = (None, None);
        for (x, (t, n)) in floor.iter().zip(near.iter_mut()).enumerate().rev() {
            reach(&mut road, x, t, n);
            open(&mut bare, x, t, n);
        }
    }

    /// The road, its banks and how trodden both are, from how far it is to the road's edge.
    fn down(&mut self, y: usize) {
        let n = self.side;
        let limit = REACH * REACH;
        let sq = |v: u8| v as usize * v as usize;
        let rows = y.saturating_sub(REACH)..(y + REACH + 1).min(n);
        for x in 0..n {
            let (mut road, mut weight, mut open) = (limit + 1, 0u8, limit + 1);
            for from in rows.clone() {
                let (near, dy) = (self.near[from * n + x], from.abs_diff(y));
                let d = sq(near.road) + dy * dy;
                if near.road < FAR && (d < road || (d == road && near.weight > weight)) {
                    (road, weight) = (d, near.weight);
                }
                if near.open < FAR {
                    open = open.min(sq(near.open) + dy * dy);
                }
            }
            let at = y * n + x;
            let (mut holds, mut trodden) = (1.0, 0.0);
            if road <= limit {
                let texel = self.texel_m();
                // from the edge, which is half way between two texels: outside more than 0
                let off = if road > 0 { self.roots[road] - 0.5 } else { 0.5 - self.roots[open.min(limit)] };
                let p = [self.metre_at(x), self.metre_at(y)];
                let off = off * texel + 0.45 * noise(p, 1.9, EDGE_SEED) + 0.2 * noise(p, 0.8, EDGE_SEED + 1);
                let fade = self.fade(x, y);
                let w = f32::from(weight) / 255.0;
                let beside = smooth(-0.4, 0.45, off);
                // a material that holds a little less than the ground has no banks
                let strong = smooth(0.35, 0.8, w) * fade;
                let bank = strong * smooth(0.05, 0.45, off) * (1.0 - smooth(0.6, 1.25, off)) * (0.75 + 0.5 * noise(p, 2.7, EDGE_SEED + 2));
                let road = w * (1.0 - beside) * fade;
                holds = 1.0 - road * (1.0 - ROAD_HOLDS - ROAD_VARIES * clamp_f32(1.6 * noise(p, 3.3, EDGE_SEED + 3), -1.0, 1.0));
                trodden = (strong * smooth(-0.1, 0.8, -off)).max(bank);
                (self.bank[at], self.road[at]) = (byte(bank), byte(road));
            }
            self.out[4 * at..4 * at + 4].copy_from_slice(&[byte(holds), 128, byte(trodden), 0]);
        }
    }

    /// 1 inside the area, 0 on the map's own edge, past which the last texel goes on for ever.
    fn fade(&self, x: usize, y: usize) -> f32 {
        let last = self.side - 1;
        let rim = x.min(y).min(last - x).min(last - y);
        clamp_f32(rim as f32 * self.texel_m() / (MARGIN_M / 2) as f32, 0.0, 1.0)
    }

    /// Calls `f` with each texel within `reach` metres, and how far it is.
    fn around(&mut self, at: [f32; 2], reach: f32, mut f: impl FnMut(&mut [u8], f32, [f32; 2])) {
        let texel = |v: f32| clamp_f32((v + MARGIN_M as f32) / self.texel_m(), 0.0, self.side as f32) as usize;
        let [xs, ys] = at.map(|v| texel(v - reach)..(texel(v + reach) + 1).min(self.side));
        for y in ys {
            for x in xs.clone() {
                let p = [self.metre_at(x), self.metre_at(y)];
                let d = sqrt_f32((p[0] - at[0]) * (p[0] - at[0]) + (p[1] - at[1]) * (p[1] - at[1]));
                if d < reach {
                    let k = 4 * (y * self.side + x);
                    f(&mut self.out[k..k + 4], d, p);
                }
            }
        }
    }

    /// A worn place before a door, and a little warmth on its step.
    fn door(&mut self, k: usize) {
        self.around(self.doors[k], 2.4, |t, d, p| {
            let d = d * (1.0 + 0.3 * noise(p, 1.3, EDGE_SEED + 4));
            let worn = 1.0 - smooth(0.7, 2.2, d);
            t[0] = t[0].min(byte(1.0 - 0.3 * worn));
            t[2] = t[2].max(byte(worn));
            t[3] = t[3].max(byte(0.35 * (1.0 - smooth(0.3, 1.1, d))));
        });
    }

    /// The bare ring round a fire, and the feet of those who sat at it. A lamp on a post melts nothing.
    fn melt(&mut self, k: usize) {
        let [x, y, z] = self.fires[k];
        let Some(under) = self.floor_under([x, y, z]) else { return };
        let warm = 1.0 - smooth(0.6, 2.5, z - under);
        if warm <= 0.0 {
            return;
        }
        self.around([x, y], 3.6, |t, d, p| {
            let d = d * (1.0 + 0.35 * noise(p, 1.1, EDGE_SEED + 5));
            t[3] = t[3].max(byte(warm * (1.0 - smooth(0.9, 2.1, d))));
            t[2] = t[2].max(byte(0.6 * warm * smooth(1.2, 1.9, d) * (1.0 - smooth(2.2, 3.2, d))));
        });
    }

    /// The highest floor within a step of a place that is not over it.
    fn floor_under(&self, p: [f32; 3]) -> Option<f32> {
        let at = |v: f32| ((v + MARGIN_M as f32) / self.texel_m()) as i64;
        let (x, y, top) = (at(p[0]), at(p[1]), (p[2] + 0.5) * 100.0);
        let n = self.side as i64;
        let of = |x: i64, y: i64| (0..n).contains(&x) && (0..n).contains(&y);
        let floors = (-4..=4).flat_map(|dy| (-4..=4).map(move |dx| (x + dx, y + dy))).filter(|&(x, y)| of(x, y));
        let highest = floors.map(|(x, y)| self.floor[(y * n + x) as usize]).filter(|t| t.kind != kind::NONE && f32::from(t.z) <= top);
        highest.map(|t| t.z).max().map(|z| f32::from(z) / 100.0)
    }

    fn field(&mut self, k: usize, row: usize) {
        let nodes = self.nodes();
        let m = self.texel_m();
        let lay = self.look.lays[k];
        let field = &mut self.fields[k];
        if row == 0 {
            field.of = None;
            field.v.clear();
            if field.v.try_reserve_exact(nodes * nodes).is_err() {
                return;
            }
            field.v.resize(nodes * nodes, 0);
        }
        let Some(out) = field.v.get_mut(row * nodes..(row + 1) * nodes) else { return };
        let turn = lay.wind as f32 / WIND_STEPS * core::f32::consts::TAU;
        let (cos, sin) = (cos_f32(turn), sin_f32(turn));
        let metre = |node: usize, offset: i32| ((node * FIELD_STEP) as f32 - FIELD_STEP as f32 + 0.5) * m - MARGIN_M as f32 + offset as f32 / 100.0;
        let y = metre(row, lay.offset[1]);
        for (i, v) in out.iter_mut().enumerate() {
            let x = metre(i, lay.offset[0]);
            let p = [(x * cos + y * sin) / STRETCH, y * cos - x * sin];
            let sum: f32 = DRIFTS.iter().zip(1u32..).map(|(&(size, share), k)| share * noise(p, size, lay.seed ^ k.wrapping_mul(0x9E37_79B9))).sum();
            *v = clamp_f32(sum * DRIFT_GAIN * FIELD_ONE, -32_000.0, 32_000.0) as i16;
        }
    }

    /// Lays the drifts of both seeds over each other, under the roads and their banks.
    fn compose(&mut self, y: usize) {
        let n = self.side;
        let nodes = self.nodes();
        let turn = self.look.mix as f32 / MIX_STEPS as f32 * core::f32::consts::FRAC_PI_2;
        // as much contrast half way as at either end: the squares of the shares add up to 1
        let share = match self.look.mix {
            0 => [1.0, 0.0],
            MIX_STEPS => [0.0, 1.0],
            _ => [cos_f32(turn), sin_f32(turn)],
        }
        .map(|s| s / FIELD_ONE);
        let (j, v) = (y / FIELD_STEP, curve((y % FIELD_STEP) as f32 / FIELD_STEP as f32));
        let [w, h] = self.cells;
        let corner = |metres: f32, cells: usize| {
            let t = clamp_f32(metres / TILE_M as f32, 0.0, cells as f32);
            let i = (t as usize).min(cells - 1);
            (i, smooth(0.0, 1.0, t - i as f32))
        };
        let (ty, tv) = corner(self.metre_at(y), h);
        let curves: [[f32; 4]; FIELD_STEP] = core::array::from_fn(|k| curve(k as f32 / FIELD_STEP as f32));
        for x in 0..n {
            let (i, u) = (x / FIELD_STEP, curves[x % FIELD_STEP]);
            let mut d = 0.0;
            for (f, share) in self.fields.iter().zip(share) {
                for (row, v) in v.iter().enumerate() {
                    let from = (j + row) * nodes + i;
                    let Some(four) = f.v.get(from..from + 4) else { continue };
                    d += share * v * four.iter().zip(&u).map(|(&a, u)| f32::from(a) * u).sum::<f32>();
                }
            }
            let (tx, tu) = corner(self.metre_at(x), w);
            let tree = |dx: usize, dy: usize| f32::from(self.trees[(ty + dy) * (w + 1) + tx + dx]);
            let wooded = lerp(lerp(tree(0, 0), tree(1, 0), tu), lerp(tree(0, 1), tree(1, 1), tu), tv);
            let at = y * n + x;
            let [road, bank] = [self.road[at], self.bank[at]].map(|v| f32::from(v) / 255.0);
            // a road is swept of its drifts, and what was swept lies along it
            let drift = spread(d) * (1.0 - 0.6 * road) - TREES_TAKE * wooded + 0.34 * bank;
            self.out[4 * at + 1] = byte(0.5 + clamp_f32(drift, -0.5, 0.5) * self.fade(x, y));
        }
    }
}

/// Which of the sides of the world a tile's road leaves by, a bit each: east, north, west, south.
fn world_sides(tile: &Tile) -> u32 {
    let turns = tile.turns.rem_euclid(4) as usize;
    // top, bottom, left, right
    (0..4).filter(|&k| tile.sides[k] & says::ROAD != 0).map(|k| 1 << (([1, 3, 2, 0][k] + turns) % 4)).sum()
}

/// How much of a road each kind of floor is in a tile with so many texels of each, and whether the way between its sides is one.
fn road_of(n: &[u32; kind::COUNT], sides: bool) -> ([u8; kind::COUNT], bool) {
    let mut of = [0; kind::COUNT];
    of[kind::ROAD as usize] = 255;
    let count = |k: u8| n[k as usize];
    let walked: u32 = n[1..].iter().sum();
    let hard = count(kind::DIRT) + count(kind::WOOD) + count(kind::STONE);
    let share = |part: u32, percent: u32| part * 100 >= walked * percent;
    if walked == 0 {
        return (of, false);
    }
    if share(count(kind::ROAD), 2) {
        return (of, false);
    }
    if share(count(kind::SOFT), 15) && share(hard, 2) && !share(hard, 85) {
        // a strip of dirt is a path whatever its sides say; stone may be a floor somebody laid, and wood alone is a porch
        let [dirt, stone, wood] = if sides { [255; 3] } else { [200, 130, 0] };
        (of[kind::DIRT as usize], of[kind::STONE as usize], of[kind::WOOD as usize]) = (dirt, stone, wood);
        return (of, false);
    }
    if sides && share(count(kind::STONE), 5) && !share(count(kind::STONE), 60) && share(count(kind::DIRT), 30) {
        of[kind::STONE as usize] = 255;
        return (of, false);
    }
    (of, sides)
}

/// Metres from a place, told from the middle of its tile, to the way between those sides.
fn way_m(sides: u32, x: f32, y: f32) -> f32 {
    const HALF: f32 = TILE_M as f32 / 2.0;
    let far = |x: f32, y: f32| sqrt_f32(x * x + y * y);
    // round the corner between two neighbours
    for (pair, [cx, cy]) in [(0b0011, [1.0, 1.0]), (0b0110, [-1.0, 1.0]), (0b1100, [-1.0, -1.0]), (0b1001, [1.0, -1.0])] {
        if sides == pair {
            return (far(x - cx * HALF, y - cy * HALF) - HALF).abs();
        }
    }
    let to = |k: u32, along: f32, across: f32| if sides >> k & 1 != 0 { far(along - clamp_f32(along, 0.0, HALF), across) } else { f32::MAX };
    to(0, x, y).min(to(1, y, x)).min(to(2, -x, y)).min(to(3, -y, x))
}

/// Calls `f` with every texel whose middle the triangle covers, edges and all, and the height there in centimetres. In whole numbers, so that
/// two faces that share an edge agree on it.
fn raster(side: usize, metres: i32, p: &[[f32; 3]; 3], mut f: impl FnMut(usize, i16)) {
    const ONE: i64 = 256;
    if !p.iter().flatten().all(|v| v.abs() < 4096.0) {
        return;
    }
    let scale = side as f32 / metres as f32 * ONE as f32;
    let fixed = |v: f32| round_ties_even_f32((v + MARGIN_M as f32) * scale) as i64;
    let mut v = p.map(|[x, y, z]| [fixed(x), fixed(y), round_ties_even_f32(clamp_f32(z, -327.0, 327.0) * 100.0) as i64]);
    let cross = |a: [i64; 3], b: [i64; 3], x: i64, y: i64| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let mut area = cross(v[0], v[1], v[2][0], v[2][1]);
    if area < 0 {
        v.swap(1, 2);
        area = -area;
    }
    if area == 0 {
        return;
    }
    let [a, b, c] = v;
    let span = |k: usize| {
        let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
        // the middle of texel i is at (i + 1/2) * ONE
        let from = (lo - ONE / 2 + ONE - 1).div_euclid(ONE).max(0);
        let to = (hi - ONE / 2).div_euclid(ONE).min(side as i64 - 1);
        from..=to
    };
    for j in span(1) {
        let y = j * ONE + ONE / 2;
        for i in span(0) {
            let x = i * ONE + ONE / 2;
            let w = [cross(b, c, x, y), cross(c, a, x, y), cross(a, b, x, y)];
            if w.iter().all(|&w| w >= 0) {
                let z = (w[0] * a[2] + w[1] * b[2] + w[2] * c[2]).div_euclid(area);
                f(j as usize * side + i as usize, z as i16);
            }
        }
    }
}

/// The ragged edge of roads, doorsteps and melted rings is the same everywhere: the seeds are of the drifts alone.
const EDGE_SEED: u32 = 0x5A0D_1E55;

const GRADIENTS: [[f32; 2]; 16] = {
    const A: f32 = 0.923_879_5;
    const B: f32 = 0.382_683_43;
    const C: f32 = core::f32::consts::FRAC_1_SQRT_2;
    [
        [1.0, 0.0], [A, B], [C, C], [B, A], [0.0, 1.0], [-B, A], [-C, C], [-A, B],
        [-1.0, 0.0], [-A, -B], [-C, -C], [-B, -A], [0.0, -1.0], [B, -A], [C, -C], [A, -B],
    ]
};

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Gradient noise of hills `size` metres across: about 0, and hardly ever past 0.7 either way.
fn noise(p: [f32; 2], size: f32, seed: u32) -> f32 {
    let [x, y] = p.map(|v| v / size);
    let (fx, fy) = (floor_f32(x), floor_f32(y));
    let (u, v) = (x - fx, y - fy);
    let corner = |dx: i32, dy: i32| {
        let g = GRADIENTS[(hash((fx as i32).wrapping_add(dx), (fy as i32).wrapping_add(dy), seed) >> 28) as usize];
        g[0] * (u - dx as f32) + g[1] * (v - dy as f32)
    };
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    lerp(lerp(corner(0, 0), corner(1, 0), ease(u)), lerp(corner(0, 1), corner(1, 1), ease(u)), ease(v))
}

/// A drift of spread 1 as -0.5 to 0.5: most of it goes to either side, and no end of it is cut off flat.
fn spread(d: f32) -> f32 {
    let x = 1.6 * d;
    clamp_f32(0.575 * x / (1.0 + x.abs()), -0.5, 0.5)
}

/// What four nodes in a row count for at `t` between the middle two: a uniform cubic B-spline, whose slope has no corners.
fn curve(t: f32) -> [f32; 4] {
    let (s, t2, t3) = (1.0 - t, t * t, t * t * t);
    [s * s * s / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (3.0 * (t + t2 - t3) + 1.0) / 6.0, t3 / 6.0]
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `CxSnowMetres` of `cx_wx_snowlay.glsl`, for ground the noise, which is the stage's alone, lays as deep as it does nearly anywhere.
pub fn stands(holds: f32, drift: f32, heat: f32, cover: f32, full_m: f32) -> f32 {
    const NOISE: f32 = 0.25;
    let lie = clamp_f32(drift + NOISE, 0.0, 1.0);
    let margin = cover * pow_f32(holds, 1.5) * (1.0 - heat) - 0.8 * pow_f32(1.0 - lie, 1.2);
    let bank = holds + 3.6 * holds * holds * (1.0 - holds);
    full_m * cover * lerp(0.35, 1.65, lie) * bank * (1.0 - heat) * smooth(1.0, 2.2, margin / 0.09)
}

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = clamp_f32((v - from) / (to - from), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn byte(v: f32) -> u8 {
    (clamp_f32(v, 0.0, 1.0) * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests;
