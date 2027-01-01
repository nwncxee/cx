//! What the snow in an area is like (`Weather.SnowArea`): how much lies, the patterns its drifts lie in, the wind that
//! laid it, and how far it has turned from powder to crust.
//!
//! Every client in an area works out the same answer, because it all comes from the area's resref and the module date,
//! which the server sends with the area and again whenever it changes. A client that holds no date yet gets the answer
//! of one fixed day. Nothing here reads a clock or a random number.
//!
//! A server may direct any of it, field by field: `cx_snow.2da` (a row for one area, one tileset, or `*`), and its live
//! lines `snow.ground` (wherever the player is) and `snow.area.<resref>` (one area) over that. What no row and no line
//! says stays automatic.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::f32::consts::{PI, TAU};

use crate::alloy::sims::fluid_water::{next_2da_token, trim_ascii_ws};
use crate::nui::cx_windows::{JsonKind, parse_json};
use crate::nui::tails::fnv1a_32;

use super::types::{clamp01_finite, clamp_finite};

/// The live keys: the snow wherever the player is, and the snow of one area.
pub const KEY_GROUND: &str = "snow.ground";
pub const KEY_AREA: &str = "snow.area.";
/// The most areas the live lines may direct at once.
pub const MAX_LIVE_AREAS: usize = 256;
/// The most rows and bytes of `cx_snow.2da` that are read.
pub const MAX_ROWS: usize = 4096;
pub const MAX_TABLE_BYTES: usize = 4 << 20;

/// How much snow lies at the least, usually, and at the most, as a share of full cover.
const COVER_LO: f32 = 0.35;
const COVER_MID: f32 = 0.70;
const COVER_HI: f32 = 0.95;
/// How far an area alone may move the day's amount: little, so that snowy neighbours match.
const COVER_NUDGE: f32 = 0.04;
/// How far into the tiling patterns an area may start, in metres.
const OFFSET_M: f32 = 256.0;
/// How crusted snow is once it has lain a while after the last flake.
const AGED: f32 = 0.7;
/// Seconds in which powder turns to crust, one drift pattern gives way to another, and buried roads are cleared.
const CRUST_SEC: f32 = 100.0;
const LAY_SEC: f32 = 40.0;
const ROADS_SEC: f32 = 20.0;

/// The module calendar.
const MONTHS: i32 = 12;
const DAYS: i32 = 28;
const HOURS: i32 = 24;
const LAST_YEAR: i32 = 32_767;
/// The day a date that cannot be one stands for.
const NO_DAY: u32 = u32::MAX;

/// Keeps the draws from one day or one area apart.
const SALT_COVER: u32 = 0x5e0_c0a1;
const SALT_SEED: u32 = 0x5e0_5eed;
const SALT_WIND: u32 = 0x5e0_714d;
const SALT_NUDGE: u32 = 0x5e0_4d6e;
const SALT_EAST: u32 = 0x5e0_ea57;
const SALT_NORTH: u32 = 0x5e0_4047;

/// A resref as the game holds it: lowercase, zero padded.
pub type ResRef = [u8; 16];
/// The place of a row that answers for every area.
const ANYWHERE: ResRef = *b"*\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

/// The module date as this client holds it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SnowDate {
    pub year: i32,
    /// 1..12.
    pub month: i32,
    /// 1..28.
    pub day: i32,
    /// 0..23.
    pub hour: i32,
    /// How far into the hour, 0..1; 0 where that is not known.
    pub hour_part: f32,
}

/// What one frame asks with.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SnowAreaIn {
    /// The game's own resref records: 16 characters and the terminator.
    pub area: [u8; 17],
    pub tileset: [u8; 17],
    pub date: SnowDate,
    /// Seconds since the last ask.
    pub dt: f32,
    /// The player's own melt time, in seconds.
    pub melt_sec: f32,
    /// The cover on the ground now, 0..1.
    pub ground: f32,
    /// Snow is falling.
    pub snowing: u8,
    /// The area is an interior.
    pub indoors: u8,
    /// The player has only just arrived: take everything as it is meant to be rather than ease there.
    pub settle: u8,
    pub _pad: u8,
}

/// The snow this frame.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SnowAreaNow {
    /// The cover the ground heads for, 0..1; 0 where nothing keeps snow on it.
    pub cover: f32,
    /// Seconds a full cover takes to melt.
    pub melt_sec: f32,
    /// The drift patterns of the day that ends and the day that begins, and how far the one has become the other.
    pub seed_a: u32,
    pub seed_b: u32,
    pub mix: f32,
    /// The area's own start in the tiling patterns, in metres.
    pub offset: [f32; 2],
    /// 0 powder .. 1 crust.
    pub crust: f32,
    /// The heading the wind blew to as it laid each pattern, and between the two, in radians from east towards north.
    pub wind_a: f32,
    pub wind_b: f32,
    pub wind: f32,
    /// How clear roads are kept, 0..1.
    pub roads: f32,
    /// Something keeps snow on the ground: it is snowing, or a server holds it there.
    pub lies: u8,
    /// A server holds this amount here, snowfall or not.
    pub told: u8,
    /// A server changed what it asks for since the last frame.
    pub changed: u8,
    pub _pad: u8,
}

impl Default for SnowAreaNow {
    fn default() -> Self {
        SnowAreaNow {
            cover: 0.0,
            melt_sec: 0.0,
            seed_a: 0,
            seed_b: 0,
            mix: 0.0,
            offset: [0.0; 2],
            crust: 0.0,
            wind_a: 0.0,
            wind_b: 0.0,
            wind: 0.0,
            roads: 1.0,
            lies: 0,
            told: 0,
            changed: 0,
            _pad: 0,
        }
    }
}

// ===========================================================================
// The automatic answer
// ===========================================================================

/// Turns any number into one that shares no pattern with its neighbours'.
fn scramble(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^ (x >> 16)
}

/// The draw called `salt` of the day or area `key`.
fn draw(key: u32, salt: u32) -> u32 {
    scramble(scramble(key ^ salt).wrapping_add(salt))
}

/// A draw as 0..1, 1 excluded.
fn share(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

/// An angle as 0..TAU.
fn turn(a: f32) -> f32 {
    if !a.is_finite() {
        return 0.0;
    }
    let r = a % TAU;
    let r = if r < 0.0 { r + TAU } else { r };
    if r >= TAU { 0.0 } else { r }
}

/// From heading `a` towards `b` the short way round.
fn between(a: f32, b: f32, t: f32) -> f32 {
    let d = turn(b - a);
    let short = if d > PI { d - TAU } else { d };
    turn(a + short * t)
}

/// `cur` moved towards `goal` by at most `step`.
fn approach(cur: f32, goal: f32, step: f32) -> f32 {
    if (goal - cur).abs() <= step { goal } else if goal > cur { cur + step } else { cur - step }
}

/// A resref's bytes, cut at the first zero, lowercased.
pub fn resref(raw: &[u8]) -> ResRef {
    let mut out = [0; 16];
    for (o, b) in out.iter_mut().zip(raw.iter().take_while(|b| **b != 0)) {
        *o = b.to_ascii_lowercase();
    }
    out
}

/// A resref's bytes without the padding.
fn name(r: &ResRef) -> &[u8] {
    let n = r.iter().position(|b| *b == 0).unwrap_or(r.len());
    &r[..n]
}

/// A resref a content author or a server wrote: 1..16 letters, digits or `_`.
fn valid_resref(raw: &[u8]) -> Option<ResRef> {
    let ok = (1..=16).contains(&raw.len()) && raw.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_');
    ok.then(|| resref(raw))
}

/// Which day a date is, and how much of it has passed.
fn day_of(d: &SnowDate) -> (u32, f32) {
    let known = (0..=LAST_YEAR).contains(&d.year)
        && (1..=MONTHS).contains(&d.month)
        && (1..=DAYS).contains(&d.day)
        && (0..HOURS).contains(&d.hour);
    if !known {
        return (NO_DAY, 0.0);
    }
    let day = (d.year * MONTHS + d.month - 1) * DAYS + d.day - 1;
    (day as u32, clamp01_finite((d.hour as f32 + clamp01_finite(d.hour_part)) / HOURS as f32))
}

/// The amount of snow one day asks for: mostly near the middle, now and then a dusting or a heavy fall.
fn day_cover(day: u32) -> f32 {
    let u = share(draw(day, SALT_COVER)) * 2.0 - 1.0;
    let s = (u + u * u * u) * 0.5;
    let reach = if s < 0.0 { COVER_MID - COVER_LO } else { COVER_HI - COVER_MID };
    COVER_MID + s * (reach - COVER_NUDGE)
}

/// One way for the drifts to lie: the pattern, and the wind that laid it.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct Lay {
    seed: u32,
    wind: f32,
}

fn day_lay(day: u32) -> Lay {
    Lay { seed: pattern(day), wind: share(draw(day, SALT_WIND)) * TAU }
}

/// The pattern a day or a server's number picks; never 0.
fn pattern(key: u32) -> u32 {
    draw(key, SALT_SEED) | 1
}

/// One lay on its way to becoming another.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct Lays {
    a: Lay,
    b: Lay,
    mix: f32,
}

impl Lays {
    /// Move towards `goal` by at most `step` of a whole change. Only a lay that does not show is ever swapped for
    /// another, so the ground never jumps.
    fn ease(&mut self, goal: Lays, step: f32) {
        if self.a == goal.a && self.b == goal.b {
            self.mix = approach(self.mix, goal.mix, step);
            return;
        }
        let wanted = |l: Lay| l == goal.a || l == goal.b;
        let end = if wanted(self.b) {
            1.0
        } else if wanted(self.a) || self.mix < 0.5 {
            0.0
        } else {
            1.0
        };
        self.mix = approach(self.mix, end, step);
        if self.mix != end {
            return;
        }
        let shown = if end > 0.5 { self.b } else { self.a };
        *self = if shown == goal.a {
            Lays { mix: 0.0, ..goal }
        } else if shown == goal.b {
            Lays { mix: 1.0, ..goal }
        } else {
            Lays { a: shown, b: if goal.mix < 0.5 { goal.a } else { goal.b }, mix: 0.0 }
        };
    }
}

/// What the date and the area ask for with nobody directing.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Auto {
    cover: f32,
    lays: Lays,
    offset: [f32; 2],
}

fn automatic(area: &ResRef, date: &SnowDate) -> Auto {
    let (day, t) = day_of(date);
    let next = day.wrapping_add(1);
    let id = fnv1a_32(name(area));
    let cover = day_cover(day) * (1.0 - t) + day_cover(next) * t + (share(draw(id, SALT_NUDGE)) * 2.0 - 1.0) * COVER_NUDGE;
    Auto {
        cover: clamp_finite(cover, COVER_LO, COVER_HI, COVER_MID),
        lays: Lays { a: day_lay(day), b: day_lay(next), mix: t },
        offset: [share(draw(id, SALT_EAST)) * OFFSET_M, share(draw(id, SALT_NORTH)) * OFFSET_M],
    }
}

// ===========================================================================
// What a server asks for
// ===========================================================================

/// The fields a row or a line may set, and the range of each. `wind` is where it blows from, in degrees clockwise from
/// north, as `sky.wind` has it; `melt` is in seconds.
const FIELDS: [(&str, f64, f64); 6] = [
    ("cover", 0.0, 1.0),
    ("seed", 0.0, 2_147_483_647.0),
    ("wind", -360.0, 360.0),
    ("roads", 0.0, 1.0),
    ("condition", 0.0, 1.0),
    ("melt", 10.0, 86_400.0),
];
const COVER: usize = 0;
const SEED: usize = 1;
const WIND: usize = 2;
const ROADS: usize = 3;
const CONDITION: usize = 4;
const MELT: usize = 5;

/// The fields one row or line sets, by [`FIELDS`]; the rest are left to whoever stands below it.
type Asked = [Option<f64>; FIELDS.len()];

/// One row of `cx_snow.2da`.
struct Row {
    /// An area's resref, a tileset's, or [`ANYWHERE`].
    place: ResRef,
    asked: Asked,
}

/// The rows of a `cx_snow.2da`. A row with no place is skipped, a cell that is no number is left out, and a number past
/// its field's range is brought into it.
fn read_rows(bytes: &[u8]) -> Vec<Row> {
    let mut rows = Vec::new();
    if bytes.len() > MAX_TABLE_BYTES {
        return rows;
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut lines = bytes.split(|b| *b == b'\n').map(trim_ascii_ws).filter(|l| !l.is_empty());
    lines.next(); // "2DA V2.0"
    let mut lines = lines.skip_while(|l| l.get(..8).is_some_and(|h| h.eq_ignore_ascii_case(b"default:")));
    let Some(header) = lines.next() else { return rows };
    // Column -> 0 for the area, 1 + field for a field.
    let mut cols: Vec<Option<usize>> = Vec::new();
    let mut at = 0;
    while let Some(tok) = next_2da_token(header, &mut at) {
        cols.push(if tok.eq_ignore_ascii_case(b"area") {
            Some(0)
        } else {
            FIELDS.iter().position(|f| tok.eq_ignore_ascii_case(f.0.as_bytes())).map(|f| f + 1)
        });
    }
    for line in lines.take(MAX_ROWS) {
        let mut at = 0;
        let _number = next_2da_token(line, &mut at);
        let (mut place, mut asked) = (None, Asked::default());
        for col in &cols {
            let Some(cell) = next_2da_token(line, &mut at) else { break };
            match col {
                Some(0) => place = if cell == b"*" { Some(ANYWHERE) } else { valid_resref(cell) },
                Some(c) => asked[c - 1] = read_cell(c - 1, cell),
                None => {}
            }
        }
        if let Some(place) = place {
            rows.push(Row { place, asked });
        }
    }
    rows
}

fn read_cell(field: usize, cell: &[u8]) -> Option<f64> {
    let v = core::str::from_utf8(cell).ok()?.parse::<f64>().ok().filter(|v| v.is_finite())?;
    let (_, lo, hi) = FIELDS[field];
    let v = v.clamp(lo, hi);
    Some(if field == SEED { (v as u32).into() } else { v })
}

/// The fields of a live line, or why it is refused.
fn read_line(key: &str, value: &str) -> Result<Asked, String> {
    let root = parse_json(value).map_err(|()| format!("{key}: not a JSON object"))?;
    let JsonKind::Obj(entries) = &root.kind else {
        return Err(format!("{key}: not a JSON object"));
    };
    let mut asked = Asked::default();
    for (i, (name, node)) in entries.iter().enumerate() {
        let Some(f) = FIELDS.iter().position(|f| f.0 == name) else {
            return Err(format!("{key}: unknown field {name}"));
        };
        if entries[..i].iter().any(|(e, _)| e == name) {
            return Err(format!("{key}: {name} is given twice"));
        }
        let v = match node.kind {
            JsonKind::Null => continue,
            JsonKind::Num => node.raw(value).parse::<f64>().ok().filter(|v| v.is_finite()),
            _ => None,
        };
        let Some(v) = v else { return Err(format!("{key}: {name} is not a finite number")) };
        let (_, lo, hi) = FIELDS[f];
        if !(lo..=hi).contains(&v) {
            return Err(format!("{key}: {name} {v} is outside {lo}..{hi}"));
        }
        if f == SEED && v != f64::from(v as u32) {
            return Err(format!("{key}: {name} {v} is not a whole number"));
        }
        asked[f] = Some(v);
    }
    Ok(asked)
}

/// Where snow that somebody asked for stays on the ground although none is falling.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
enum Keeps {
    /// Nowhere: the amount is for when it snows.
    #[default]
    No,
    /// Anywhere but in an interior.
    Outdoors,
    Yes,
}

/// What everybody who directs this area's snow comes to.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct Told {
    asked: Asked,
    keeps: Keeps,
}

impl Told {
    /// Take from `asked` what nobody above it has set.
    fn under(&mut self, asked: &Asked, keeps: Keeps) {
        if self.asked[COVER].is_none() && asked[COVER].is_some() {
            self.keeps = keeps;
        }
        for (have, given) in self.asked.iter_mut().zip(asked) {
            *have = have.or(*given);
        }
    }

    fn get(&self, field: usize) -> Option<f32> {
        self.asked[field].map(|v| v as f32)
    }
}

/// Does the key that `parts` spell start with `prefix`? ASCII case is ignored, as the policy channel does.
fn key_starts(parts: [&[u8]; 2], prefix: &str) -> bool {
    let mut key = parts.iter().flat_map(|p| p.iter());
    prefix.bytes().all(|p| key.next().is_some_and(|k| k.eq_ignore_ascii_case(&p)))
}

// ===========================================================================
// The area's snow, frame by frame
// ===========================================================================

/// One client's view of the snow in the area it is in.
#[derive(Default)]
pub struct SnowArea {
    rows: Vec<Row>,
    ground: Option<Asked>,
    areas: Vec<(ResRef, Asked)>,
    /// Counts what the rows and the lines changed, and the count the last frame saw.
    edits: u32,
    seen: u32,
    /// The area and tileset `told` was worked out for; none before the first frame.
    at: Option<(ResRef, ResRef)>,
    told: Told,
    lays: Lays,
    crust: f32,
    roads: f32,
}

impl SnowArea {
    /// The content's `cx_snow.2da`, whole; no bytes where there is none. How many rows it gave.
    pub fn load_table(&mut self, bytes: &[u8]) -> usize {
        let had = !self.rows.is_empty();
        self.rows = read_rows(bytes);
        if had || !self.rows.is_empty() {
            self.edits = self.edits.wrapping_add(1);
        }
        self.rows.len()
    }

    /// One live line. Each line is the whole of what its key asks for; an empty value releases the key.
    pub fn set_line(&mut self, key: &str, value: &str) -> Result<(), String> {
        let lower = key.to_ascii_lowercase();
        if lower == KEY_GROUND {
            self.ground = if value.is_empty() { None } else { Some(read_line(&lower, value)?) };
        } else if let Some(raw) = lower.strip_prefix(KEY_AREA) {
            let area = valid_resref(raw.as_bytes())
                .ok_or_else(|| format!("{KEY_AREA}<area>: an area's resref is 1..16 letters, digits or _"))?;
            let asked = if value.is_empty() { None } else { Some(read_line(&lower, value)?) };
            let held = self.areas.iter().position(|(a, _)| *a == area);
            match (held, asked) {
                (Some(i), Some(asked)) => self.areas[i].1 = asked,
                (Some(i), None) => {
                    self.areas.swap_remove(i);
                }
                (None, Some(_)) if self.areas.len() >= MAX_LIVE_AREAS => {
                    return Err(format!("{lower}: {MAX_LIVE_AREAS} areas are held already"));
                }
                (None, Some(asked)) => self.areas.push((area, asked)),
                (None, None) => return Ok(()),
            }
        } else {
            return Err(format!("{lower}: no such key"));
        }
        self.edits = self.edits.wrapping_add(1);
        Ok(())
    }

    /// Release every live line whose key starts with `prefix`; an empty one releases all.
    pub fn release(&mut self, prefix: &str) {
        let had = (self.ground.is_some(), self.areas.len());
        if key_starts([KEY_GROUND.as_bytes(), b""], prefix) {
            self.ground = None;
        }
        self.areas.retain(|(a, _)| !key_starts([KEY_AREA.as_bytes(), name(a)], prefix));
        if had != (self.ground.is_some(), self.areas.len()) {
            self.edits = self.edits.wrapping_add(1);
        }
    }

    /// How many live lines are held.
    pub fn held(&self) -> usize {
        self.areas.len() + usize::from(self.ground.is_some())
    }

    /// Everybody who directs the snow here, the nearest word first: the live line for this area, the live line for
    /// wherever the player is, then the table's rows for the area, for its tileset and for every area. Of two rows for
    /// one place the later wins.
    fn ask_all(&self, area: &ResRef, tileset: &ResRef) -> Told {
        let mut told = Told::default();
        if let Some((_, asked)) = self.areas.iter().find(|(a, _)| a == area) {
            told.under(asked, Keeps::Yes);
        }
        if let Some(asked) = &self.ground {
            told.under(asked, Keeps::Outdoors);
        }
        for (place, keeps) in [(area, Keeps::Yes), (tileset, Keeps::No), (&ANYWHERE, Keeps::No)] {
            for row in self.rows.iter().rev().filter(|r| r.place == *place) {
                told.under(&row.asked, keeps);
            }
        }
        told
    }

    /// The snow this frame. Allocates nothing.
    pub fn tick(&mut self, i: &SnowAreaIn) -> SnowAreaNow {
        let at = (resref(&i.area), resref(&i.tileset));
        let changed = self.seen != self.edits;
        let moved = self.at != Some(at);
        if changed || moved {
            self.told = self.ask_all(&at.0, &at.1);
            self.seen = self.edits;
            self.at = Some(at);
        }
        let auto = automatic(&at.0, &i.date);
        let told = &self.told;
        let snowing = i.snowing != 0;
        let keeps = match told.keeps {
            Keeps::No => false,
            Keeps::Outdoors => i.indoors == 0,
            Keeps::Yes => true,
        };
        let lies = snowing || keeps;
        let bare = !(i.ground > 0.0);

        let seed = told.asked[SEED].map(|s| pattern(s as u32));
        // from degrees clockwise from north, where the wind comes from, to the heading it blows to
        let wind = told.get(WIND).map(|from| turn(-PI / 2.0 - from * (PI / 180.0)));
        let lay = |l: Lay| Lay { seed: seed.unwrap_or(l.seed), wind: wind.unwrap_or(l.wind) };
        let mut lays = Lays { a: lay(auto.lays.a), b: lay(auto.lays.b), mix: auto.lays.mix };
        if lays.a == lays.b {
            lays.mix = 0.0;
        }
        let aged = if snowing || (bare && !lies) { 0.0 } else { AGED };
        let crust = told.get(CONDITION).unwrap_or(aged);
        let roads = told.get(ROADS).unwrap_or(1.0);

        let settle = moved || i.settle != 0;
        let dt = if i.dt.is_finite() && i.dt > 0.0 { i.dt } else { 0.0 };
        if settle {
            (self.lays, self.roads) = (lays, roads);
        } else {
            self.lays.ease(lays, dt / LAY_SEC);
            self.roads = approach(self.roads, roads, dt / ROADS_SEC);
        }
        self.crust = if settle || bare { crust } else { approach(self.crust, crust, dt / CRUST_SEC) };

        let melt_sec = if i.melt_sec.is_finite() { i.melt_sec } else { 0.0 };
        SnowAreaNow {
            cover: if lies { told.get(COVER).unwrap_or(auto.cover) } else { 0.0 },
            melt_sec: told.get(MELT).unwrap_or(melt_sec),
            seed_a: self.lays.a.seed,
            seed_b: self.lays.b.seed,
            mix: self.lays.mix,
            offset: auto.offset,
            crust: self.crust,
            wind_a: self.lays.a.wind,
            wind_b: self.lays.b.wind,
            wind: between(self.lays.a.wind, self.lays.b.wind, self.lays.mix),
            roads: self.roads,
            lies: lies.into(),
            told: keeps.into(),
            changed: changed.into(),
            _pad: 0,
        }
    }
}

#[cfg(test)]
#[path = "snow_area_tests.rs"]
mod tests;
