//! `cx_fluids.2da`: the models CX pours as a fluid instead of drawing, and how each one pours, flies and settles.
//! The bytes come from the module, so a server sends them: a bad cell takes its column's default, never the row's end.

use alloc::vec::Vec;

use crate::alloy::sims::fluid_water::{next_2da_token, trim_ascii_ws};
use crate::math::scalar::{clamp_f32, pow_f32};

/// The longest model name, a resref's.
pub const MODEL_BYTES: usize = 16;
/// Rows kept of one table: a cell names its fluid in a byte, and the three bloods of a hit follow the table's own.
pub const MAX_ROWS: usize = 252;
/// The largest table read.
pub const TABLE_BYTES_MAX: usize = 1024 * 1024;
/// The most one object pours, in liters.
pub const LITERS_MAX: f32 = 200.0;
/// The fastest a fluid is thrown, in m/s.
pub const POWER_MAX: f32 = 20.0;

/// Which way and how hard a fluid is thrown.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    /// Launch speed, m/s; 0 lets it fall.
    pub power: f32,
    /// Degrees counterclockwise from the way the object faces.
    pub direction: f32,
    /// Degrees above the horizon; -90 is straight down.
    pub pitch: f32,
    /// Half angle of the cone the throw spreads into, degrees.
    pub scatter: f32,
}

impl Impact {
    /// The same throw inside the ranges the simulation takes; a number that is none becomes 0.
    pub fn sane(self) -> Self {
        let f = |v: f32, lo: f32, hi: f32| if v.is_finite() { clamp_f32(v, lo, hi) } else { 0.0 };
        Self {
            power: f(self.power, 0.0, POWER_MAX),
            direction: f(self.direction, -360.0, 360.0),
            pitch: f(self.pitch, -90.0, 90.0),
            scatter: f(self.scatter, 0.0, 90.0),
        }
    }
}

/// One row: a model and the fluid it stands for.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FluidRow {
    /// Lower case, zero padded.
    pub model: [u8; MODEL_BYTES],
    pub liters: f32,
    /// Radius of the disc it is poured from, m.
    pub radius: f32,
    /// Seconds the pour takes.
    pub pour: f32,
    /// Height above the object it starts from, m.
    pub height: f32,
    pub impact: Impact,
    /// 0 water to 1 syrup, as `cx_fluid_viscosity`.
    pub viscosity: f32,
    /// 0 runs clean off to 1 clings.
    pub stickiness: f32,
    /// How thick the rim stands before it creeps on, mm.
    pub edge: f32,
    /// 0 sealed ground to 1 thirsty ground.
    pub soak: f32,
    /// Seconds a settled film takes to dry, and its stain to fade after it; 0 never.
    pub dry: f32,
    /// 0 clear to 1 hides the ground under a millimetre of it.
    pub opacity: f32,
    /// 0 matt to 1 mirror wet.
    pub gloss: f32,
    /// Red, green and blue, display encoded, 0..1.
    pub colour: [f32; 3],
    /// Not 0: nobody sees it poured, it lies there spread as soon as it comes up.
    pub instant: u32,
}

impl Default for FluidRow {
    fn default() -> Self {
        Self {
            model: [0; MODEL_BYTES],
            liters: 1.0,
            radius: 0.08,
            pour: 0.4,
            height: 0.5,
            impact: Impact { power: 0.0, direction: 0.0, pitch: 0.0, scatter: 12.0 },
            viscosity: 0.0,
            stickiness: 0.1,
            edge: 2.5,
            soak: 0.0,
            dry: 120.0,
            opacity: 0.1,
            gloss: 1.0,
            colour: [0.55, 0.62, 0.65],
            instant: 0,
        }
    }
}

/// What a creature bleeds whose hit no row names, by its `BLOODCOLR`: red, green and yellow.
pub fn blood_rows() -> [FluidRow; 3] {
    [[0.40, 0.025, 0.025], [0.13, 0.30, 0.04], [0.58, 0.46, 0.06]].map(|colour| FluidRow {
        liters: 0.04,
        viscosity: 0.25,
        stickiness: 0.2,
        edge: 3.0,
        dry: 240.0,
        opacity: 0.9,
        gloss: 0.8,
        colour,
        ..FluidRow::default()
    })
}

/// The row `model` pours as: the last one that names it.
pub fn row_of(rows: &[FluidRow], model: &[u8]) -> Option<u8> {
    let n = model.len();
    let same = |r: &FluidRow| n <= r.model.len() && r.model[..n].eq_ignore_ascii_case(model) && r.model[n..].iter().all(|&b| b == 0);
    rows.iter().rposition(|r| n > 0 && same(r)).and_then(|i| u8::try_from(i).ok())
}

/// What the solver reads of a fluid, in metres and seconds.
#[derive(Clone, Copy, Debug)]
pub struct Matter {
    /// Kinematic viscosity, m2/s.
    pub nu: f32,
    /// The head a rim needs to creep onto dry ground, m.
    pub pin: f32,
    /// The film that never leaves, m.
    pub stick: f32,
    /// Film times slope below which nothing moves, m.
    pub hold: f32,
    /// What the ground drinks, m/s.
    pub soak: f32,
    /// What the air takes, m/s.
    pub dry: f32,
    /// How fast a stain fades, 1/s.
    pub fade: f32,
    /// The stain a stone keeps of what ran off it into the crevices, 0 to 1.
    pub coats: f32,
}

impl Matter {
    pub fn of(r: &FluidRow) -> Self {
        let s = r.stickiness;
        let pin = r.edge * 1e-3;
        let per_s = if r.dry > 0.0 { 1.0 / r.dry } else { 0.0 };
        Self {
            nu: 1e-6 * pow_f32(10.0, 4.0 * r.viscosity),
            pin,
            stick: 5e-5 + 2e-3 * s * s,
            hold: 2.5e-4 * s * s * s,
            soak: 2e-4 * r.soak * r.soak,
            dry: pin * per_s,
            fade: per_s,
            coats: 0.4 + 0.6 * s,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Model,
    Liters,
    Radius,
    Pour,
    Height,
    Power,
    Direction,
    Pitch,
    Scatter,
    Viscosity,
    Stickiness,
    Edge,
    Soak,
    Dry,
    Opacity,
    Gloss,
    Colour,
    Instant,
    Other,
}

const COLS: [(&[u8], Col); 19] = [
    (b"model", Col::Model),
    (b"liters", Col::Liters),
    (b"radius", Col::Radius),
    (b"pour", Col::Pour),
    (b"height", Col::Height),
    (b"power", Col::Power),
    (b"direction", Col::Direction),
    (b"pitch", Col::Pitch),
    (b"scatter", Col::Scatter),
    (b"viscosity", Col::Viscosity),
    (b"stickiness", Col::Stickiness),
    (b"edge", Col::Edge),
    (b"soak", Col::Soak),
    (b"dry", Col::Dry),
    (b"opacity", Col::Opacity),
    (b"gloss", Col::Gloss),
    (b"colour", Col::Colour),
    (b"color", Col::Colour),
    (b"instant", Col::Instant),
];

/// A finite number in `cell`, held to `lo..hi`.
fn number(cell: &[u8], lo: f32, hi: f32) -> Option<f32> {
    let v = core::str::from_utf8(cell).ok()?.parse::<f32>().ok()?;
    v.is_finite().then(|| clamp_f32(v, lo, hi))
}

/// `0xRRGGBB`, `#RRGGBB` or `RRGGBB`.
fn colour(cell: &[u8]) -> Option<[f32; 3]> {
    let hex = cell.strip_prefix(b"0x").or_else(|| cell.strip_prefix(b"0X")).or_else(|| cell.strip_prefix(b"#")).unwrap_or(cell);
    if hex.len() != 6 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let v = u32::from_str_radix(core::str::from_utf8(hex).ok()?, 16).ok()?;
    Some([16, 8, 0].map(|s| ((v >> s) & 255) as f32 / 255.0))
}

fn set(r: &mut FluidRow, col: Col, cell: &[u8]) {
    let put = |to: &mut f32, lo: f32, hi: f32| {
        if let Some(v) = number(cell, lo, hi) {
            *to = v;
        }
    };
    match col {
        Col::Liters => put(&mut r.liters, 0.0, LITERS_MAX),
        Col::Radius => put(&mut r.radius, 0.01, 2.0),
        Col::Pour => put(&mut r.pour, 0.0, 120.0),
        Col::Height => put(&mut r.height, 0.0, 20.0),
        Col::Power => put(&mut r.impact.power, 0.0, POWER_MAX),
        Col::Direction => put(&mut r.impact.direction, -360.0, 360.0),
        Col::Pitch => put(&mut r.impact.pitch, -90.0, 90.0),
        Col::Scatter => put(&mut r.impact.scatter, 0.0, 90.0),
        Col::Viscosity => put(&mut r.viscosity, 0.0, 1.0),
        Col::Stickiness => put(&mut r.stickiness, 0.0, 1.0),
        Col::Edge => put(&mut r.edge, 0.5, 20.0),
        Col::Soak => put(&mut r.soak, 0.0, 1.0),
        Col::Dry => put(&mut r.dry, 0.0, 86_400.0),
        Col::Opacity => put(&mut r.opacity, 0.0, 1.0),
        Col::Gloss => put(&mut r.gloss, 0.0, 1.0),
        Col::Colour => {
            if let Some(c) = colour(cell) {
                r.colour = c;
            }
        }
        Col::Instant => {
            if let Some(v) = number(cell, 0.0, 1.0) {
                r.instant = (v > 0.0) as u32;
            }
        }
        Col::Model | Col::Other => {}
    }
}

/// The rows of a table by the game's row number; none without a `Model` column. One that names no model is poured only by a
/// script that asks for it.
pub fn parse(bytes: &[u8]) -> Vec<FluidRow> {
    let mut rows = Vec::new();
    if bytes.len() > TABLE_BYTES_MAX {
        return rows;
    }
    let data = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut lines = data.split(|&b| b == b'\n').map(trim_ascii_ws).filter(|l| !l.is_empty()).skip(1);
    let Some(head) = lines.find(|l| !l.get(..8).is_some_and(|w| w.eq_ignore_ascii_case(b"default:"))) else { return rows };
    let mut cols: Vec<Col> = Vec::new();
    let mut at = 0;
    while let Some(tok) = next_2da_token(head, &mut at) {
        cols.push(COLS.iter().find(|(n, _)| tok.eq_ignore_ascii_case(n)).map_or(Col::Other, |c| c.1));
    }
    if !cols.contains(&Col::Model) {
        return rows;
    }
    for line in lines {
        if rows.len() == MAX_ROWS {
            break;
        }
        let mut at = 0;
        if next_2da_token(line, &mut at).is_none() {
            continue;
        }
        let mut row = FluidRow::default();
        for &col in &cols {
            let Some(tok) = next_2da_token(line, &mut at) else { break };
            let cell = trim_ascii_ws(tok);
            if cell.is_empty() || cell == b"****" {
                continue;
            }
            if col == Col::Model && cell.len() <= MODEL_BYTES {
                for (to, b) in row.model.iter_mut().zip(cell) {
                    *to = b.to_ascii_lowercase();
                }
            }
            set(&mut row, col, cell);
        }
        rows.push(row);
    }
    rows
}
