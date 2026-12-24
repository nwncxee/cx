//! Photo mode's Sky tab: the player's own sky, layered over a look or over the server's sky, drawn by this client
//! only. Every edit is kept here, in one place, and reaches the engine through the same local lines a player's
//! `/sky key=value` makes (`sky.driver`, `sky.look`, `sky.profile.photomode` with `sky.blend`, `sky.clock`, `sky.scene`,
//! the one-shot events), so there is no second way in. A field the player moved is held at its own value; the rest
//! follow the base, so another look keeps what the player changed. Leaving photo mode drops every line it holds and
//! keeps the edits for the session; entering again puts them back. Values are clamped to the schema's ranges, the
//! ranges the wire refuses past.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use super::looks::{packed_defaults, writable};
use super::{FIELDS, Field, Group, SKY_FLOATS, SceneNow, SkySession, off};

pub use super::photo_ui_gen::{TAPERED, UI};

pub mod animate;
pub mod saved;
use animate::{Anim, History};

/// How the Sky tab draws a field.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum UiKind {
    /// A feature's own amount (the field named after its group): its section's first row.
    Amount = 0,
    /// One number, one slider.
    Number = 1,
    /// An rgb colour: three sliders and a swatch.
    Colour = 2,
    /// A vec2..4 that is not a colour: a slider per component.
    Vector = 3,
    /// A `float[N]`: a slider per element, folded.
    Array = 4,
}

/// One row of the Sky tab: generated from the schema (`tools/sky/gen.py`).
#[derive(Copy, Clone, Debug)]
pub struct UiField {
    /// Its index in [`FIELDS`].
    pub field: usize,
    pub name: &'static str,
    pub group: Group,
    pub kind: UiKind,
    /// The schema's description: the row's tooltip.
    pub desc: &'static str,
}

/// A section's title in the Sky tab; the global fields sit behind "Advanced".
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn group_title(g: Group) -> &'static str {
    match g {
        Group::State => "State",
        Group::Global => "Advanced",
        Group::Atmosphere => "Atmosphere",
        Group::Clouds => "Clouds",
        Group::Sun => "Sun",
        Group::Moon => "Selune's look",
        Group::Stars => "Stars",
        Group::Horizon => "Horizon",
        Group::Veins => "Veins",
        Group::Tears => "Tears",
        Group::Motes => "Motes",
        Group::Nebula => "Nebula",
        Group::Nebulae => "Great nebulae",
        Group::Suns => "More suns",
        Group::Moons => "More Selunes",
        Group::Planets => "Planets",
        Group::Aurora => "Aurora",
        Group::Eclipse => "Eclipse",
        Group::Optics => "Rainbows and halos",
        Group::Fogbank => "Fog bank",
        Group::Shafts => "Light shafts",
        Group::Lightning => "Lightning",
        Group::Strays => "Strays",
    }
}

/// The profile id photo mode sends its edits under.
pub const PROFILE: &str = "photomode";
const PROFILE_KEY: &str = "sky.profile.photomode";
/// The id a copied 2DA row carries.
pub const EXPORT_ID: &str = "photo";

/// The scene's slots: the hour, or the sun, moon and stars placed by hand; and the weather.
pub const SCENE_HOUR: usize = 0;
pub const SCENE_SUN_AZ: usize = 1;
pub const SCENE_SUN_EL: usize = 2;
pub const SCENE_MOON_AZ: usize = 3;
pub const SCENE_MOON_EL: usize = 4;
pub const SCENE_PHASE: usize = 5;
pub const SCENE_STARS: usize = 6;
pub const SCENE_COVER: usize = 7;
pub const SCENE_STORM: usize = 8;
pub const SCENE_TINT_R: usize = 9;
pub const SCENE_TINT_G: usize = 10;
pub const SCENE_TINT_B: usize = 11;
pub const SCENE_SLOTS: usize = 12;

/// Each scene slot's range, and its value when nothing at all is in force (the panel shows the value in force).
pub const SCENE_RANGE: [(f32, f32, f32); SCENE_SLOTS] = [
    (0.0, 24.0, 12.0),
    (0.0, 360.0, 180.0),
    (-90.0, 90.0, 45.0),
    (0.0, 360.0, 0.0),
    (-90.0, 90.0, 30.0),
    (0.0, 1.0, 0.5),
    (0.0, 360.0, 0.0),
    (0.0, 1.0, 0.0),
    (0.0, 1.0, 0.0),
    (0.0, 2.0, 1.0),
    (0.0, 2.0, 1.0),
    (0.0, 2.0, 1.0),
];

/// The one-shot events: a strike of the storm's choosing, a comet, a bolt, a sheet; and Hold, a switch that freezes the
/// storm's strike at its brightest (the one on screen, or the next).
pub const EVENT_FLASH: u8 = 0;
pub const EVENT_COMET: u8 = 1;
pub const EVENT_BOLT: u8 = 2;
pub const EVENT_SHEET: u8 = 3;
pub const EVENT_HOLD: u8 = 4;

/// Why Selune, switched on, does not show now: [`Photo::moon_hint`]'s codes, [`moon_hint_text`]'s lines.
pub const HINT_NONE: u8 = 0;
pub const HINT_NO_DISC: u8 = 1;
pub const HINT_BELOW: u8 = 2;
pub const HINT_DAY: u8 = 3;
pub const HINT_CLOUD: u8 = 4;
pub const HINT_NEW: u8 = 5;

/// Cloud cover from which the hint says she is hidden: the deck is near full and lets almost nothing through.
const HINT_COVER: f32 = 0.9;
/// How near new (either side) her phase is before the hint says her face is dark.
const HINT_NEW_PHASE: f32 = 0.05;

/// The panel's one line for a [`Photo::moon_hint`] code; empty for none.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn moon_hint_text(code: u8) -> &'static str {
    match code {
        HINT_NO_DISC => "Selune is on, but this look does not draw her.",
        HINT_BELOW => "Selune is on, but below the horizon now.",
        HINT_DAY => "Selune is on, but it is day: pale, and no Tears.",
        HINT_CLOUD => "Selune is on, but behind near-full cloud.",
        HINT_NEW => "Selune is on, but near new: her face is dark.",
        _ => "",
    }
}

/// A field's index in [`FIELDS`] by name; the names asked for here are the schema's own.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn field(name: &str) -> usize {
    FIELDS.iter().position(|f| f.name == name).unwrap_or(0)
}

/// The scene slot a slot is shown and sent with (a place's other half, a tint's other channels).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn partners(slot: usize) -> &'static [usize] {
    match slot {
        SCENE_SUN_AZ | SCENE_SUN_EL => &[SCENE_SUN_AZ, SCENE_SUN_EL],
        SCENE_MOON_AZ | SCENE_MOON_EL => &[SCENE_MOON_AZ, SCENE_MOON_EL],
        SCENE_TINT_R | SCENE_TINT_G | SCENE_TINT_B => &[SCENE_TINT_R, SCENE_TINT_G, SCENE_TINT_B],
        _ => &[],
    }
}

/// Slot `slot` of what the scene stands at.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn scene_slot(n: &SceneNow, slot: usize) -> f32 {
    match slot {
        SCENE_HOUR => n.hour,
        SCENE_SUN_AZ => n.sun[0],
        SCENE_SUN_EL => n.sun[1],
        SCENE_MOON_AZ => n.moon[0],
        SCENE_MOON_EL => n.moon[1],
        SCENE_PHASE => n.phase,
        SCENE_STARS => n.stars,
        SCENE_COVER => n.cover,
        SCENE_STORM => n.storm,
        SCENE_TINT_R => n.tint[0],
        SCENE_TINT_G => n.tint[1],
        SCENE_TINT_B => n.tint[2],
        _ => 0.0,
    }
}

/// The Sky tab's state, for the session.
pub struct Photo {
    /// Photo mode is up.
    active: bool,
    /// The "CX sky" switch as it stands: the player's, or until they press it whether the sky engine draws without photo
    /// mode (a server that drives it, or `sky.engine=on`).
    sky: bool,
    sky_set: Option<bool>,
    /// The sky engine draws without photo mode.
    sky_given: bool,
    /// The look the edits lie over; `None`: the server's sky.
    base: Option<String>,
    /// The server's sky as it draws, refreshed when the server's lines change.
    server: Vec<f32>,
    server_seen: Option<u32>,
    defaults: Vec<f32>,
    /// The values of the fields the player moved (meaningful where `touched`), block-shaped.
    vals: Vec<f32>,
    /// Per [`FIELDS`] index.
    touched: Vec<bool>,
    scene: [f32; SCENE_SLOTS],
    scene_touched: [bool; SCENE_SLOTS],
    /// The sun, moon and stars placed by hand, not by the hour.
    place: bool,
    /// The Moon switch: `None` follows what is in force; off sends a phase of -1, on the phase slot's.
    moon: Option<bool>,
    /// The Tears switch and the scatter shown: `None` follows what is in force.
    tears: Option<(bool, f32)>,
    flash: Option<u32>,
    /// The strike's kind (`sky.flash` kind): 0 the storm's choice, 1 a bolt, 2 a sheet.
    strike: u8,
    hold: bool,
    comet: Option<u32>,
    shots: u32,
    /// The monotonic second of the last flush: what the scene stands at is read at it.
    now: f64,
    /// The lines photo mode holds in the session, as it applied them.
    held: Vec<(&'static str, String)>,
    dirty: bool,
    /// The last refusal, for the panel.
    error: String,
    /// The animation: its timeline, transport and clock.
    anim: Anim,
    /// What the last save or load left in a file ([`saved`]); `None` before either.
    filed: Option<String>,
    history: History,
}

impl Default for Photo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// `v` as JSON and 2DA both read it back: the f32's shortest text, unless the reader's f64 step would round it elsewhere.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_num(out: &mut String, v: f32) {
    let start = out.len();
    let _ = write!(out, "{v}");
    let back = out[start..].parse::<f64>().map(|d| d as f32);
    if back != Ok(v) {
        out.truncate(start);
        let _ = write!(out, "{}", v as f64);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn clamp_to(f: &Field, v: f32) -> f32 {
    match f.range {
        Some((lo, hi)) => v.clamp(lo, hi),
        None => v,
    }
}

impl Photo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        let defaults = packed_defaults();
        Self {
            active: false,
            sky: false,
            sky_set: None,
            sky_given: false,
            base: None,
            server: defaults.clone(),
            server_seen: None,
            vals: defaults.clone(),
            defaults,
            touched: vec![false; FIELDS.len()],
            scene: SCENE_RANGE.map(|(_, _, d)| d),
            scene_touched: [false; SCENE_SLOTS],
            place: false,
            moon: None,
            tears: None,
            flash: None,
            strike: 0,
            hold: false,
            comet: None,
            shots: 0,
            now: 0.0,
            held: Vec::new(),
            dirty: false,
            error: String::new(),
            anim: Anim::new(),
            filed: None,
            history: History::default(),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn active(&self) -> bool {
        self.active
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn sky(&self) -> bool {
        self.sky
    }

    /// The look the edits lie over, or `None` for the server's sky.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn base(&self) -> Option<&str> {
        self.base.as_deref()
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn place(&self) -> bool {
        self.place
    }

    /// Whether photo mode holds any line in the session.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn holds(&self) -> bool {
        !self.held.is_empty()
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn error(&self) -> &str {
        &self.error
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn touched_count(&self) -> usize {
        self.touched.iter().filter(|t| **t).count()
    }

    /// The session's local lines were dropped from outside (`/sky clear`): nothing is held any more, and the next
    /// change puts back what the panel says.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn forget_lines(&mut self) {
        self.held.clear();
    }

    /// Photo mode came up: the edits kept from last time draw again on the next flush.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn enter(&mut self) {
        self.active = true;
        self.wind_up();
        self.dirty = true;
    }

    /// Photo mode went: every line it holds is dropped now. The edits stay for the next time; an event does not.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn leave(&mut self, s: &mut SkySession, now: f64) {
        self.active = false;
        self.flash = None;
        self.hold = false;
        self.comet = None;
        self.halt();
        self.dirty = true;
        self.flush(s, now);
    }

    /// The "CX sky" switch. Off releases everything the panel draws, and the sky engine rests also where the server
    /// drives it; the edits are kept.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_sky(&mut self, on: bool) {
        self.sky_set = Some(on);
        self.turn_sky(on);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn turn_sky(&mut self, on: bool) {
        if self.sky != on {
            self.sky = on;
            self.flash = None;
            self.comet = None;
            self.dirty = true;
        }
    }

    /// Draw over look `id` (matched without case), or over the server's sky for an empty id. The fields the player moved
    /// keep their values. False for a look the loaded file does not have.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_base(&mut self, s: &SkySession, id: &str) -> bool {
        let id = id.trim();
        let base = if id.is_empty() {
            None
        } else {
            match s.engine().looks().find(id) {
                Some(found) => Some(String::from(found)),
                None => return false,
            }
        };
        if base != self.base {
            self.base = base;
            self.dirty = true;
        }
        true
    }

    /// The base's values: the look's, or the server's sky as it last drew.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn base_vals<'a>(&'a self, s: &'a SkySession) -> &'a [f32] {
        match &self.base {
            Some(id) => s.engine().looks().get(id).unwrap_or(&self.defaults[..]),
            None => &self.server[..],
        }
    }

    /// Component `comp` of field `i` (a [`FIELDS`] index) as the panel shows it: the player's value, else the base's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get(&self, s: &SkySession, i: usize, comp: usize) -> f32 {
        let Some(f) = FIELDS.get(i) else { return 0.0 };
        if comp >= f.width {
            return 0.0;
        }
        let at = f.offset + comp;
        if self.touched[i] { self.vals[at] } else { self.base_vals(s)[at] }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn touched(&self, i: usize) -> bool {
        self.touched.get(i).copied().unwrap_or(false)
    }

    /// Move component `comp` of field `i` to `v`, clamped to the field's range. The field's other components keep
    /// what they showed. A state field, a component past the width or a value that is not finite changes nothing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set(&mut self, s: &SkySession, i: usize, comp: usize, v: f32) -> bool {
        let Some(f) = FIELDS.get(i) else { return false };
        if !writable(f) || comp >= f.width || !v.is_finite() {
            return false;
        }
        let r = f.offset..f.offset + f.width;
        if !self.touched[i] {
            let from: Vec<f32> = self.base_vals(s)[r.clone()].to_vec();
            self.vals[r].copy_from_slice(&from);
            self.touched[i] = true;
            self.dirty = true;
        }
        let v = clamp_to(f, v);
        if self.vals[f.offset + comp] != v {
            self.vals[f.offset + comp] = v;
            self.dirty = true;
        }
        true
    }

    /// Field `i` follows the base again.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn reset(&mut self, i: usize) {
        if let Some(t) = self.touched.get_mut(i) {
            self.dirty |= *t;
            *t = false;
        }
    }

    /// Every field follows the base again and the scene is the server's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn reset_all(&mut self) {
        self.touched.iter_mut().for_each(|t| *t = false);
        self.scene_touched = [false; SCENE_SLOTS];
        self.scene = SCENE_RANGE.map(|(_, _, d)| d);
        self.moon = None;
        self.tears = None;
        self.dirty = true;
    }

    /// What the scene stands at as the last flush saw it: the server's lines, photo mode's own, or the built-in sky.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn in_force(&self, s: &SkySession) -> SceneNow {
        s.engine().scene_now(self.now)
    }

    /// The scene slot's value: the player's where moved, else the value in force, never one made up here.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn scene(&self, s: &SkySession, slot: usize) -> f32 {
        if slot >= SCENE_SLOTS {
            return 0.0;
        }
        if self.scene_touched[slot] {
            return self.scene[slot];
        }
        let (lo, hi, _) = SCENE_RANGE[slot];
        let v = scene_slot(&self.in_force(s), slot);
        // a phase in force below 0 is no moon: the slider shows where it would start (the Moon switch says off)
        if slot == SCENE_PHASE && v < 0.0 { SCENE_RANGE[slot].2 } else { v.clamp(lo, hi) }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn scene_touched(&self, slot: usize) -> bool {
        self.scene_touched.get(slot).copied().unwrap_or(false)
    }

    /// Move a scene slot, clamped to its range. The slots sent with it (a place's other half, a tint's other
    /// channels) are held at what they showed. Moving her phase or her place shows Selune.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_scene(&mut self, s: &SkySession, slot: usize, v: f32) -> bool {
        if slot >= SCENE_SLOTS || !v.is_finite() {
            return false;
        }
        for &p in partners(slot) {
            if !self.scene_touched[p] {
                let shown = self.scene(s, p);
                self.scene[p] = shown;
                self.scene_touched[p] = true;
            }
        }
        let (lo, hi, _) = SCENE_RANGE[slot];
        self.scene[slot] = v.clamp(lo, hi);
        self.scene_touched[slot] = true;
        self.dirty = true;
        if matches!(slot, SCENE_PHASE | SCENE_MOON_AZ | SCENE_MOON_EL) && !self.moon_on(s) {
            self.set_moon(s, true);
        }
        true
    }

    /// The slot (and the slots sent with it) follows what is in force again; her phase takes the Moon switch along.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn reset_scene(&mut self, slot: usize) {
        if slot < SCENE_SLOTS {
            for &p in partners(slot).iter().chain(core::iter::once(&slot)) {
                self.scene_touched[p] = false;
                self.scene[p] = SCENE_RANGE[p].2;
            }
            if slot == SCENE_PHASE {
                self.moon = None;
            }
            self.dirty = true;
        }
    }

    /// Whether Selune draws by what the panel says: the Moon switch, else a phase in force, and a moon disc.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn moon_on(&self, s: &SkySession) -> bool {
        let on = self.moon.unwrap_or_else(|| self.scene_touched[SCENE_PHASE] || self.in_force(s).phase >= 0.0);
        on && self.get(s, field("MOONDISC"), 0) > 0.0
    }

    /// The Moon switch. On holds her phase at what the slot shows (full when none was in force) and gives a look that
    /// draws no moon disc one (MOONDISC 1); off sends a phase of -1, which draws no moon and no Tears.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_moon(&mut self, s: &SkySession, on: bool) {
        if on {
            if !self.scene_touched[SCENE_PHASE] {
                let shown = self.scene(s, SCENE_PHASE);
                self.scene[SCENE_PHASE] = shown;
                self.scene_touched[SCENE_PHASE] = true;
            }
            let disc = field("MOONDISC");
            if self.get(s, disc, 0) <= 0.0 {
                self.set(s, disc, 0, 1.0);
            }
        }
        self.moon = Some(on);
        self.dirty = true;
    }

    /// Whether the Tears draw by what the panel says: the Tears switch, else what is in force, and a look with Tears.
    /// They show only with Selune; [`Self::moon_on`] says that.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn tears_on(&self, s: &SkySession) -> bool {
        let on = self.tears.map_or_else(|| self.in_force(s).tears, |(on, _)| on);
        on && self.get(s, field("TEARS"), 0) > 0.0
    }

    /// The scatter of the Tears shown (their seed).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn tears_seed(&self, s: &SkySession) -> f32 {
        self.tears.map_or_else(|| self.in_force(s).seed, |(_, seed)| seed)
    }

    /// The Tears switch, keeping the scatter shown. On gives a look without Tears its Tears (TEARS 1).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_tears(&mut self, s: &SkySession, on: bool) {
        if on {
            let amount = field("TEARS");
            if self.get(s, amount, 0) <= 0.0 {
                self.set(s, amount, 0, 1.0);
            }
        }
        self.tears = Some((on, self.tears_seed(s)));
        self.dirty = true;
    }

    /// "Shuffle": the Tears on, scattered anew.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn shuffle_tears(&mut self, s: &SkySession) {
        self.set_tears(s, true);
        self.shots = self.shots.wrapping_add(1);
        let seed = self.shots as f32;
        self.tears = Some((true, if seed == self.tears_seed(s) { seed + 1.0 } else { seed }));
    }

    /// Why Selune, switched on, does not show at the last flush: a `HINT_*` code, [`HINT_NONE`] when she shows or
    /// is off. Read from the block as the engine packs it, so it says what the sky draws.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn moon_hint(&self, s: &SkySession) -> u8 {
        let mut b = [0f32; SKY_FLOATS];
        if !self.moon_on(s) || !s.engine().pack(self.now, &mut b) || b[off::SKY_MOON_PHASE] < 0.0 {
            return HINT_NONE;
        }
        // 0..1 (1 is new again)
        let phase = b[off::SKY_MOON_PHASE] % 1.0;
        if b[off::MOONDISC] <= 0.0 {
            HINT_NO_DISC
        } else if b[off::SKY_MOON_DIR + 2] < -b[off::MOON_ANG_RADIUS] {
            HINT_BELOW
        } else if b[off::SKY_SUN_DIR + 2] >= b[off::SKY_STARS_ELEV] {
            HINT_DAY
        } else if b[off::SKY_COVER] >= HINT_COVER {
            HINT_CLOUD
        } else if !(HINT_NEW_PHASE..=1.0 - HINT_NEW_PHASE).contains(&phase) {
            HINT_NEW
        } else {
            HINT_NONE
        }
    }

    /// Place the sun, moon and stars by hand (true) or by the hour (false).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_place(&mut self, place: bool) {
        if self.place != place {
            self.place = place;
            self.dirty = true;
        }
    }

    /// Hold is on: the storm's strike stays at its brightest.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn hold(&self) -> bool {
        self.hold
    }

    /// A strike (any, a bolt or a sheet), a comet, or Hold toggled. Nothing while the switch is off.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn event(&mut self, kind: u8) -> bool {
        if !self.sky {
            return false;
        }
        self.shots = self.shots.wrapping_add(1);
        match kind {
            EVENT_FLASH | EVENT_BOLT | EVENT_SHEET => {
                self.flash = Some(self.shots);
                self.strike = kind.saturating_sub(1);
            }
            EVENT_HOLD => self.hold = !self.hold,
            EVENT_COMET => self.comet = Some(self.shots),
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// The effective value of every writable float that differs from the schema default, as `(field, values)`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn changed<'a>(&'a self, s: &'a SkySession) -> impl Iterator<Item = (&'static Field, &'a [f32])> + 'a {
        let base = self.base_vals(s);
        FIELDS.iter().enumerate().filter(|(_, f)| writable(f)).filter_map(move |(i, f)| {
            let r = f.offset..f.offset + f.width;
            let v = if self.touched[i] { &self.vals[r.clone()] } else { &base[r.clone()] };
            (v != &self.defaults[r]).then_some((f, v))
        })
    }

    /// The profile line: every field that differs from the defaults, the player's or the base's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn profile_json(&self, s: &SkySession) -> String {
        let mut out = String::from("{");
        for (f, v) in self.changed(s) {
            if out.len() > 1 {
                out.push(',');
            }
            let _ = write!(out, "\"{}\":", f.name);
            if f.width == 1 && !f.array {
                put_num(&mut out, clamp_to(f, v[0]));
            } else {
                out.push('[');
                for (k, x) in v.iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    put_num(&mut out, clamp_to(f, *x));
                }
                out.push(']');
            }
        }
        out.push('}');
        out
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn scene_json(&self) -> Option<String> {
        let t = &self.scene_touched;
        let v = &self.scene;
        let mut out = String::from("{");
        let put = |out: &mut String, k: &str| {
            if out.len() > 1 {
                out.push(',');
            }
            let _ = write!(out, "\"{k}\":");
        };
        if self.place {
            if t[SCENE_SUN_AZ] || t[SCENE_SUN_EL] {
                put(&mut out, "sun");
                let _ = write!(out, "[{},{}]", v[SCENE_SUN_AZ], v[SCENE_SUN_EL]);
            }
            if t[SCENE_MOON_AZ] || t[SCENE_MOON_EL] {
                put(&mut out, "moon");
                let _ = write!(out, "[{},{}]", v[SCENE_MOON_AZ], v[SCENE_MOON_EL]);
            }
            if t[SCENE_STARS] {
                put(&mut out, "stars");
                put_num(&mut out, v[SCENE_STARS]);
            }
        }
        // her phase goes in whether the bodies are placed by hand or by the hour: it does not move her
        if self.moon == Some(false) {
            put(&mut out, "phase");
            out.push_str("-1");
        } else if t[SCENE_PHASE] {
            put(&mut out, "phase");
            put_num(&mut out, v[SCENE_PHASE]);
        }
        for (slot, k) in [(SCENE_COVER, "cover"), (SCENE_STORM, "storm")] {
            if t[slot] {
                put(&mut out, k);
                put_num(&mut out, v[slot]);
            }
        }
        if t[SCENE_TINT_R] || t[SCENE_TINT_G] || t[SCENE_TINT_B] {
            put(&mut out, "tint");
            let _ = write!(out, "[{},{},{}]", v[SCENE_TINT_R], v[SCENE_TINT_G], v[SCENE_TINT_B]);
        }
        out.push('}');
        (out.len() > 2).then_some(out)
    }

    /// The lines photo mode should hold now, in the order they go in.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn wanted(&self, s: &SkySession) -> Vec<(&'static str, String)> {
        let mut want: Vec<(&'static str, String)> = Vec::new();
        if !self.active || !self.sky {
            return want;
        }
        if !self.sky_given {
            want.push(("sky.driver", String::from("server")));
        }
        if self.driving() {
            // the animation hands the engine its whole sky; the events still go by line
            self.want_events(&mut want);
            return want;
        }
        if self.touched.iter().any(|t| *t) {
            want.push((PROFILE_KEY, self.profile_json(s)));
            want.push(("sky.blend", format!("{{\"a\":\"{PROFILE}\"}}")));
        } else if let Some(id) = &self.base {
            want.push(("sky.look", id.clone()));
        }
        if !self.place && self.scene_touched[SCENE_HOUR] {
            let mut v = String::from("{\"hour\":");
            put_num(&mut v, self.scene[SCENE_HOUR]);
            v.push_str(",\"rate\":0}");
            want.push(("sky.clock", v));
        }
        if let Some(scene) = self.scene_json() {
            want.push(("sky.scene", scene));
        }
        if let Some((on, seed)) = self.tears {
            let mut v = format!("{{\"on\":{on},\"seed\":");
            put_num(&mut v, seed);
            v.push('}');
            want.push(("sky.tears", v));
        }
        self.want_events(&mut want);
        want
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn want_events(&self, want: &mut Vec<(&'static str, String)>) {
        if self.flash.is_some() || self.hold {
            let kind = ["any", "bolt", "sheet"][self.strike.min(2) as usize];
            let strike = self.flash.map_or(String::new(), |n| format!("\"power\":1,\"kind\":\"{kind}\",\"seed\":{n},"));
            want.push(("sky.flash", format!("{{{strike}\"hold\":{}}}", self.hold)));
        }
        if let Some(n) = self.comet {
            want.push(("sky.comet", format!("{{\"seed\":{n},\"seconds\":30}}")));
        }
    }

    /// Bring the session's lines to what the panel says: drop the lines no longer wanted, apply the ones that
    /// changed. Does nothing unless something changed since the last flush (a field, the base, the switch, or the
    /// server's own lines under a server base). True when a line went in or out.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn flush(&mut self, s: &mut SkySession, now: f64) -> bool {
        if now.is_finite() {
            self.now = now;
        }
        let given = s.draws_unasked();
        if given != self.sky_given {
            self.sky_given = given;
            self.dirty = true;
        }
        self.turn_sky(self.sky_set.unwrap_or(given));
        let generation = s.server_generation();
        if self.base.is_none() && self.server_seen != Some(generation) {
            s.server_values(&mut self.server);
            self.server_seen = Some(generation);
            self.dirty = true;
        }
        self.animate(s, self.now);
        // the finer clouds are for a sky the player works on: one that is only the server's stays as it was in play
        s.engine_mut().live_mut().photo = self.active && self.sky && (self.sky_set.is_some() || self.holds() || self.driving());
        s.set_muted(self.active && !self.sky);
        if !self.dirty {
            return false;
        }
        self.dirty = false;
        let want = self.wanted(s);
        let mut moved = false;
        let mut i = 0;
        while i < self.held.len() {
            let key = self.held[i].0;
            if want.iter().any(|(k, _)| *k == key) {
                i += 1;
                continue;
            }
            self.held.remove(i);
            // a line the player dropped by chat is gone already: nothing to do
            let _ = s.local_apply(key, "", now);
            moved = true;
        }
        self.error.clear();
        for (key, value) in want {
            if self.held.iter().any(|(k, v)| *k == key && *v == value) {
                continue;
            }
            self.held.retain(|(k, _)| *k != key);
            match s.local_apply(key, &value, now) {
                Ok(()) => self.held.push((key, value)),
                Err(e) => self.error = e,
            }
            moved = true;
        }
        moved
    }

    /// The edits as a look: a 2DA header line naming only the columns that differ from the schema defaults, and
    /// one row (id [`EXPORT_ID`]) with their values. Put it under a `cx_skylooks.2da`'s header, renumbered.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn export(&self, s: &SkySession) -> String {
        let mut head = String::from("Label Description");
        let over = match &self.base {
            Some(id) => format!("look {id}"),
            None => String::from("the server's sky"),
        };
        let mut row = format!("0 {EXPORT_ID} \"Made in photo mode over {over}.\"");
        for (f, v) in self.changed(s) {
            head.push(' ');
            head.push_str(f.name);
            row.push(' ');
            for (k, x) in v.iter().enumerate() {
                if k > 0 {
                    row.push(',');
                }
                put_num(&mut row, clamp_to(f, *x));
            }
        }
        head.push('\n');
        head.push_str(&row);
        head.push('\n');
        head
    }

    /// The fields `SKY_FLOATS`-shaped as they would draw unblended: for the tests and the export's check.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn effective(&self, s: &SkySession) -> Vec<f32> {
        let mut out = self.base_vals(s).to_vec();
        out.resize(SKY_FLOATS, 0.0);
        for (i, f) in FIELDS.iter().enumerate() {
            if self.touched[i] {
                out[f.offset..f.offset + f.width].copy_from_slice(&self.vals[f.offset..f.offset + f.width]);
            }
        }
        out
    }
}
