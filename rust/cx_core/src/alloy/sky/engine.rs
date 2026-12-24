//! The sky engine's state: what the server's `sky.*` lines said, and the block they pack into each frame.
//!
//! One policy line is one call to [`SkyEngine::apply`]: a key under `sky.` and its text value, refused with a reason
//! when anything in it is unknown, malformed or out of range (the line then changes nothing). An empty value releases
//! that key. [`SkyEngine::pack`] writes the whole block for a monotonic time and allocates nothing.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::looks::{LookSet, count_fits, outside, packed_defaults, takes, to_f32, valid_id, writable};
use super::schema_gen::{FIELDS, SKY_FLOATS, off};
use super::lightning::{self, Live, REQUEST_FRESH_SECONDS, StrikeRequest, WANT_ANY, WANT_BOLT, WANT_SHEET};
use super::{Blend, Field, Group, field};
use crate::alloy::pass::env::types::pow_f32;
use crate::math::{asin_f32, atan2_f32, sin_f64, sqrt_f64};
use crate::nui::cx_windows::{JsonKind, JsonNode, parse_json};

mod direct;
mod drift;
mod over;
mod pace;
mod strays;
pub use direct::DirectSky;
use direct::Direct;
use drift::{Shower, Wind};
pub use over::MAX_OVERLAYS;
use over::{Fading, Given, Overlay};
use pace::Paces;

/// The most profiles a session holds at once.
pub const MAX_PROFILES: usize = 16;
/// The longest profile id, in bytes (ids are `[a-z0-9_]`).
pub const MAX_PROFILE_ID: usize = 32;

const DAY_SECONDS: f64 = 86_400.0;
const TAU: f64 = core::f64::consts::TAU;
/// A flash with no `seconds` lasts this long.
const FLASH_SECONDS: f64 = 0.5;
/// The display gamma a colour blend decodes and re-encodes at, as the shader's `ApplyColorSpace` does.
const GAMMA: f32 = 2.2;
/// No cloud, no storm, nothing falling, a neutral tint: cover, storm, rain, snow, dust, r, g, b.
const CALM: Wx = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
/// The weather at one moment: cover, storm, rain, snow, dust, then the tint.
type Wx = [f32; 8];
/// Where the tint stands in it.
const TINT: core::ops::Range<usize> = 5..8;
/// The first of it are what the area's own weather says while no line does: cover, storm, rain, snow.
const FROM_AREA: usize = 4;
/// Two clocks this near (s) are one: a line sent again does not nudge the sky's clock by its time on the wire.
const SAME_CLOCK: f64 = 0.5;
/// The fastest wind a line may give (m/s), the furthest way (km: past it a float loses the metres) and the most meteors
/// a minute.
const MAX_WIND: f64 = 120.0;
const MAX_WAY: f64 = 4096.0;
const MAX_METEORS: f64 = 240.0;
/// The hour the built-in sky is at its noon, and the hour the engine's clock holds until `sky.clock` says otherwise.
const NOON: f64 = 12.0;
/// The built-in sky's turn: a full turn per 24 game hours.
const DAY_RATE: f64 = TAU / 24.0;
/// The built-in sun at noon, 60 degrees up in the south: the schema's `SKY_SUN_DIR` default.
const NOON_SUN: V3 = [0.0, -0.5, 0.866_025_4];
/// The built-in moon at noon, the schema's `SKY_MOON_DIR` default: opposite `NOON_SUN` but 5 degrees nearer the pole,
/// as a real moon's tilted path keeps her off the point opposite the sun. Exactly there she would stand in Toril's
/// shadow every night: a full moon on the built-in path would be a total lunar eclipse.
const NOON_MOON: V3 = [0.0, 0.573_576_4, -0.819_152_0];
/// A `sky.moon` line with no phase, and the moon with no line at all: full.
const FULL: f32 = 0.5;
/// The pole the built-in sky turns about: at right angles to the noon sun in the north-south plane, 30 degrees up in
/// the north. The stars' default axis (the schema's `SKY_STAR_AXIS` default): the shader turns its lookup ray, not
/// the stars, so a positive turn about the north pole carries them east to west.
const NORTH_POLE: V3 = [0.0, 0.866_025_4, 0.5];
/// The sun's and moon's default axis, the same pole's other end: a positive rate about it carries a body east to west.
const SOUTH_POLE: V3 = [0.0, -0.866_025_4, -0.5];
/// The built-in day: noon at hour 12, a turn every 24 game hours.
const DAY_SPIN: Spin = Spin { axis: SOUTH_POLE, rate: DAY_RATE, at: NOON };
/// The sun with no `sky.sun` line: noon's direction, turned by the clock.
const SUN_PATH: Body = Body { dir: NOON_SUN, spin: DAY_SPIN };
/// The moon with no `sky.moon` line (or one with no `dir`): nearly opposite the built-in sun.
const MOON_PATH: Body = Body { dir: NOON_MOON, spin: DAY_SPIN };
/// The star field with no `sky.stars` line (or one with no `angle`): unturned at noon, a turn a day.
const STAR_PATH: Stars = Stars { angle: 0.0, spin: Spin { axis: NORTH_POLE, rate: DAY_RATE, at: NOON } };
/// A `sky.scene` body's turn: none.
const STILL: Spin = Spin { axis: SOUTH_POLE, rate: 0.0, at: NOON };
/// Degrees to radians.
const DEG: f64 = core::f64::consts::PI / 180.0;

/// The layer switches, in the order [`SkyEngine::pack`] keeps their weights, and the group each one weighs.
const LAYERS: [(usize, Group); 5] = [
    (off::CLOUDS, Group::Clouds),
    (off::STARS, Group::Stars),
    (off::BORDERTEXTURE, Group::Horizon),
    (off::SUNDISC, Group::Sun),
    (off::MOONDISC, Group::Moon),
];

type V3 = [f64; 3];

#[derive(Clone)]
struct Profile {
    id: String,
    vals: Vec<f32>,
}

/// `sky.blend`: which two profiles draw, and how far from the first to the second.
#[derive(Clone)]
struct Drawn {
    a: String,
    b: String,
    w: f32,
    fading: Option<Fading>,
}

/// `sky.clock`, anchored to the monotonic second it arrived: hours(now) = hour + rate * (now - arrival).
#[derive(Copy, Clone)]
struct Clock {
    hour: f64,
    rate: f64,
    arrival: f64,
}

impl Clock {
    const NOON: Clock = Clock { hour: NOON, rate: 0.0, arrival: 0.0 };

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn hours(&self, now: f64) -> f64 {
        self.hour + self.rate * (now - self.arrival)
    }
}

/// A turn about a unit axis at `rate` radians per game hour, zero at game hour `at`.
#[derive(Copy, Clone)]
struct Spin {
    axis: V3,
    rate: f64,
    at: f64,
}

impl Spin {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn angle(&self, hours: f64) -> f64 {
        self.rate * (hours - self.at)
    }
}

/// `sky.moon`: where Selune goes, her phase (negative: no moon), and whether the sun lights her where it stands: a
/// line that places her (`dir`) and gives her phase says both, so the disc shows what the two bodies make of it,
/// eclipses and all. Any other moon is lit from her phase wherever she stands.
#[derive(Copy, Clone)]
struct Moon {
    body: Body,
    phase: f32,
    sunlit: bool,
}

/// What the scene's simple fields stand at at one moment, wherever each comes from (the `sky.scene` field, else
/// the fine line, else the built-in sky): what photo mode shows on a control the player has not moved. Degrees as
/// `sky.scene` takes them, azimuth in [0, 360).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SceneNow {
    pub hour: f32,
    pub sun: [f32; 2],
    pub moon: [f32; 2],
    /// Negative: no moon.
    pub phase: f32,
    pub stars: f32,
    pub cover: f32,
    pub storm: f32,
    pub tint: [f32; 3],
    pub tears: bool,
    pub seed: f32,
}

/// `sky.sun` / `sky.moon`: a unit direction at game hour `spin.at` and the turn that carries it.
#[derive(Copy, Clone)]
struct Body {
    dir: V3,
    spin: Spin,
}

impl Body {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn at(&self, hours: f64) -> V3 {
        rotate(self.dir, self.spin.axis, self.spin.angle(hours))
    }
}

/// `sky.stars`: the star frame's rotation, `angle` at game hour `spin.at`.
#[derive(Copy, Clone)]
struct Stars {
    angle: f64,
    spin: Spin,
}

/// `sky.weather`: cover, storm, what falls and the tint, eased from `from` to `to` over `fade` seconds from `start`.
#[derive(Copy, Clone)]
struct Weather {
    from: Wx,
    to: Wx,
    start: f64,
    fade: f64,
    /// Which of cover, storm, rain and snow a line named: the rest come from the area's weather.
    set: [bool; FROM_AREA],
}

impl Weather {
    const CALM: Weather = Weather { from: CALM, to: CALM, start: 0.0, fade: 0.0, set: [false; FROM_AREA] };

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn now(&self, now: f64) -> Wx {
        if self.fade <= 0.0 || now >= self.start + self.fade {
            return self.to;
        }
        if now <= self.start {
            return self.from;
        }
        let t = ((now - self.start) / self.fade) as f32;
        let s = t * t * (3.0 - 2.0 * t);
        let mut out = CALM;
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.from[i] + (self.to[i] - self.from[i]) * s;
        }
        out
    }
}

/// `sky.flash`: a request for a strike (`strike`), which the storm system takes; untaken, `power` falling as
/// (1 - t)^2 over `seconds` from `start`. `hold` freezes the storm's strike at its brightest.
#[derive(Copy, Clone)]
struct Flash {
    power: f32,
    azimuth: f32,
    start: f64,
    seconds: f64,
    aimed: bool,
    want: u8,
    thunder: bool,
    hold: bool,
    strike: bool,
    seed: f64,
}

impl Flash {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn power(&self, now: f64) -> f32 {
        let t = (now - self.start) / self.seconds;
        if !(0.0..1.0).contains(&t) {
            return 0.0;
        }
        let left = (1.0 - t) as f32;
        self.power * left * left
    }
}

/// `sky.comet`: under way from monotonic second `begin` for `seconds`.
#[derive(Copy, Clone)]
struct Comet {
    seed: f32,
    brightness: f32,
    begin: f64,
    seconds: f64,
}

/// `sky.tears`: whether they are out, their scatter, how far they trail Selune along her path (degrees; before her when
/// negative), how far apart they lie and how brightly they shine, the last two over what the look says.
#[derive(Copy, Clone)]
struct Tears {
    on: bool,
    seed: f32,
    trail: f64,
    spread: f32,
    light: f32,
}

impl Tears {
    const OUT: Tears = Tears { on: true, seed: 0.0, trail: 0.0, spread: 1.0, light: 1.0 };
}

/// `sky.scene`: the simple key's fields, each overriding the fine line it names while the scene line is held. The
/// degrees are kept for `/sky`; the bodies are resolved once, when the line arrives.
#[derive(Copy, Clone, Default)]
struct Scene {
    /// Azimuth and elevation in degrees, and the still body they resolve to.
    sun: Option<([f64; 2], Body)>,
    moon: Option<([f64; 2], Body)>,
    phase: Option<f32>,
    /// The star field's turn in degrees.
    stars: Option<f64>,
    cover: Option<f32>,
    storm: Option<f32>,
    tint: Option<[f32; 3]>,
}

/// The sky engine's session state. Built empty, it packs the defaults: the clock held at noon, the sun on the built-in
/// arc (so high in the south and still), a full moon on hers with her Tears, no cloud, the schema's default profile.
pub struct SkyEngine {
    driver: bool,
    /// The schema defaults, packed: the profile a missing or unnamed side draws.
    defaults: Vec<f32>,
    /// The looks: profiles held without a server sending them, read from `cx_skylooks.2da`. Shared, as one file's
    /// read serves every engine the session builds.
    looks: Arc<LookSet>,
    profiles: Vec<Profile>,
    drawn: Option<Drawn>,
    /// `sky.over.<id>`, in the order they are laid.
    over: Vec<Overlay>,
    /// `sky.wind`.
    wind: Option<Wind>,
    /// `sky.meteors`.
    meteors: Option<Shower>,
    /// What the server's clock (`sky.clock`'s `seconds`) is ahead of this machine's, s.
    ahead: f64,
    /// `sky.look`: the look's id. While held it draws instead of `sky.blend`; an id the looks lost since (a reload
    /// of the file) draws the defaults.
    look: Option<String>,
    clock: Clock,
    sun: Option<Body>,
    moon: Option<Moon>,
    stars: Option<Stars>,
    weather: Weather,
    flash: Option<Flash>,
    /// The storm's state that is not a line (lightning.rs).
    pub(super) live: Live,
    /// `sky.tears`. None draws them round Selune, seed 0.
    tears: Option<Tears>,
    comet: Option<Comet>,
    scene: Scene,
    /// Photo mode's animation: what it draws in place of the lines, and the sky's clock while it runs it.
    direct: Direct,
    /// How far each drifting pattern the lines draw has come, so a blend that changes its speed does not sweep it along.
    paces: Paces,
}

impl Default for SkyEngine {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl SkyEngine {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    /// An engine holding CX's own looks.
    pub fn new() -> Self {
        Self::with_looks(Arc::new(LookSet::shipped()))
    }

    /// An engine holding `looks`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_looks(looks: Arc<LookSet>) -> Self {
        Self {
            driver: false,
            defaults: packed_defaults(),
            looks,
            profiles: Vec::new(),
            drawn: None,
            over: Vec::new(),
            wind: None,
            meteors: None,
            ahead: 0.0,
            look: None,
            clock: Clock::NOON,
            sun: None,
            moon: None,
            stars: None,
            weather: Weather::CALM,
            flash: None,
            live: Live::default(),
            tears: None,
            comet: None,
            scene: Scene::default(),
            direct: Direct::default(),
            paces: Paces::default(),
        }
    }

    /// An engine of its own that holds what this one's lines say and has come to: every ease, the server's clock, the
    /// storm. Photo mode's animation and the ways the patterns have come stay with this one.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn twin(&self) -> Self {
        Self {
            driver: self.driver,
            defaults: self.defaults.clone(),
            looks: self.looks.clone(),
            profiles: self.profiles.clone(),
            drawn: self.drawn.clone(),
            over: self.over.clone(),
            wind: self.wind,
            meteors: self.meteors,
            ahead: self.ahead,
            look: self.look.clone(),
            clock: self.clock,
            sun: self.sun,
            moon: self.moon,
            stars: self.stars,
            weather: self.weather,
            flash: self.flash,
            live: self.live,
            tears: self.tears,
            comet: self.comet,
            scene: self.scene,
            direct: Direct::default(),
            paces: Paces::default(),
        }
    }

    /// Let go of what chooses the drawn profiles and of what lies over them.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn forget_drawn(&mut self) {
        self.look = None;
        self.drawn = None;
        self.over.clear();
    }

    /// Let go of `key` (lowercased) alone. The server's seconds stay: they are not the hour a `sky.clock` line sets.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn forget(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("sky.profile.") {
            self.profiles.retain(|p| p.id != id);
        } else if let Some(id) = key.strip_prefix("sky.over.") {
            self.over.retain(|o| o.id != id);
        } else if key == "sky.clock" {
            self.clock = Clock::NOON;
        } else {
            self.release(key);
        }
    }

    /// The looks this engine draws by id.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn looks(&self) -> &Arc<LookSet> {
        &self.looks
    }

    /// Swaps the looks for a reread file's. A held `sky.look` stays held by id: it draws the new file's look of that
    /// id, or the defaults when the file lost it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_looks(&mut self, looks: Arc<LookSet>) {
        self.looks = looks;
    }

    /// Holds `sky.look` at `id` whether or not a look has it: a session replaying a line the engine took before its
    /// looks were reread keeps the line, and the status says the look is missing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn hold_look(&mut self, id: &str) {
        self.look = Some(id.trim().to_ascii_lowercase());
    }

    /// The server switched the engine on (`sky.driver=server`).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn driver_on(&self) -> bool {
        self.driver
    }

    /// Everything back to what [`SkyEngine::new`] holds: policy was cleared.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.release("");
    }

    /// Releases every key that starts with `prefix` (ASCII case ignored, as the policy channel matches): `""` releases
    /// all, `"sky.profile."` every profile, `"sky.sun"` the sun.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn release(&mut self, prefix: &str) {
        let hit = |key: &str| key_starts(&[key], prefix);
        if hit("sky.driver") {
            self.driver = false;
        }
        self.profiles.retain(|p| !key_starts(&["sky.profile.", &p.id], prefix));
        if hit("sky.blend") {
            self.drawn = None;
        }
        self.over.retain(|o| !key_starts(&["sky.over.", &o.id], prefix));
        if hit("sky.wind") {
            self.wind = None;
        }
        if hit("sky.meteors") {
            self.meteors = None;
        }
        if hit("sky.look") {
            self.look = None;
        }
        if hit("sky.clock") {
            self.clock = Clock::NOON;
            self.ahead = 0.0;
        }
        if hit("sky.sun") {
            self.sun = None;
        }
        if hit("sky.moon") {
            self.moon = None;
        }
        if hit("sky.stars") {
            self.stars = None;
        }
        if hit("sky.weather") {
            self.weather = Weather::CALM;
        }
        if hit("sky.flash") {
            self.flash = None;
        }
        if hit("sky.tears") {
            self.tears = None;
        }
        if hit("sky.comet") {
            self.comet = None;
        }
        if hit("sky.scene") {
            self.scene = Scene::default();
        }
    }

    /// Applies one `sky.*` policy line at monotonic second `now`. An empty (or blank) value releases the key. On a
    /// refusal nothing changes and the reason names the key.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn apply(&mut self, key: &str, value: &str, now: f64) -> Result<(), String> {
        if !now.is_finite() {
            return Err(format!("{key}: the clock is not finite"));
        }
        let value = value.trim();
        let Some(rest) = key.strip_prefix("sky.") else {
            return Err(format!("unknown key {key}"));
        };
        if let Some(id) = rest.strip_prefix("profile.") {
            return self.apply_profile(key, id, value);
        }
        if let Some(id) = rest.strip_prefix("over.") {
            return self.apply_over(key, id, value, now);
        }
        if !matches!(
            rest,
            "driver"
                | "blend"
                | "look"
                | "clock"
                | "sun"
                | "moon"
                | "stars"
                | "weather"
                | "flash"
                | "tears"
                | "comet"
                | "scene"
                | "wind"
                | "meteors"
        ) {
            return Err(format!("unknown key {key}"));
        }
        if value.is_empty() {
            self.release(key);
            return Ok(());
        }
        if rest == "driver" {
            return match value {
                "server" => {
                    self.driver = true;
                    Ok(())
                }
                "none" => {
                    self.driver = false;
                    Ok(())
                }
                _ => Err(format!("{key}: '{value}' is not server or none")),
            };
        }
        if rest == "look" {
            let Some(id) = self.looks.find(value) else {
                return Err(format!("{key}: unknown look '{value}'; the looks are {}", self.looks.ids()));
            };
            self.look = Some(String::from(id));
            return Ok(());
        }
        let root = parse_json(value).map_err(|_| format!("{key}: not valid JSON"))?;
        let JsonKind::Obj(entries) = &root.kind else {
            return Err(format!("{key}: not a JSON object"));
        };
        let o = Obj { key, src: value, entries };
        o.check_fields(match rest {
            "blend" => &["a", "b", "w", "fade"],
            "clock" => &["hour", "rate", "seconds"],
            "sun" => &["dir", "axis", "rate", "at"],
            "moon" => &["dir", "axis", "rate", "at", "phase"],
            "stars" => &["axis", "angle", "rate", "at"],
            "weather" => &["cover", "storm", "rain", "snow", "dust", "tint", "fade"],
            "flash" => &["power", "azimuth", "seconds", "kind", "thunder", "hold", "seed"],
            "tears" => &["on", "seed", "trail", "spread", "light"],
            "wind" => &["from", "speed", "way", "was", "fade"],
            "meteors" => &["rate", "radiant", "light", "seed", "count", "fade"],
            "scene" => &["sun", "moon", "phase", "stars", "cover", "storm", "tint"],
            _ => &["seed", "brightness", "start", "seconds"],
        })?;
        let hours = self.clock.hours(now);
        match rest {
            "blend" => {
                let a = o.id("a")?.ok_or_else(|| format!("{key}: a is missing"))?;
                let b = o.id("b")?.unwrap_or_else(|| a.clone());
                let w = o.num_in("w", 0.0, 1.0)?.unwrap_or(0.0) as f32;
                let fade = o.num_at_least("fade", 0.0)?.unwrap_or(0.0);
                let fading = (fade > 0.0).then(|| {
                    let mut from = self.defaults.clone();
                    self.mix(now, &mut from);
                    Fading { from, start: now, fade }
                });
                self.drawn = Some(Drawn { a, b, w, fading });
            }
            "clock" => {
                let hour = o.num("hour")?.ok_or_else(|| format!("{key}: hour is missing"))?;
                let rate = o.num("rate")?.unwrap_or(0.0);
                if let Some(s) = o.num_at_least("seconds", 0.0)? {
                    let ahead = wrap(s - now, DAY_SECONDS);
                    let off = (ahead - self.ahead).abs();
                    if off.min(DAY_SECONDS - off) > SAME_CLOCK {
                        self.ahead = ahead;
                    }
                }
                self.clock = Clock { hour, rate, arrival: now };
            }
            "sun" => self.sun = Some(o.body(hours, SUN_PATH)?),
            "moon" => {
                let body = o.body(hours, MOON_PATH)?;
                let phase = o.phase()?;
                let sunlit = o.get("dir").is_some() && phase.is_some();
                self.moon = Some(Moon { body, phase: phase.unwrap_or(FULL), sunlit });
            }
            "stars" => self.stars = Some(o.stars(hours)?),
            "scene" => self.scene = o.scene()?,
            "weather" => {
                let mut to = self.weather.to;
                let mut set = self.weather.set;
                if let Some(c) = o.num_in("cover", 0.0, 1.0)? {
                    to[0] = c as f32;
                    set[0] = true;
                }
                if let Some(s) = o.num_in("storm", 0.0, 1.0)? {
                    to[1] = s as f32;
                    set[1] = true;
                }
                for (i, name) in [(2, "rain"), (3, "snow"), (4, "dust")] {
                    if let Some(v) = o.num_in(name, 0.0, 1.0)? {
                        to[i] = v as f32;
                        if let Some(s) = set.get_mut(i) {
                            *s = true;
                        }
                    }
                }
                if let Some(t) = o.tint()? {
                    to[TINT].copy_from_slice(&t);
                }
                let fade = o.num_at_least("fade", 0.0)?.unwrap_or(0.0);
                let from = self.weather_now(now);
                self.weather = Weather { from, to, start: now, fade, set };
            }
            "flash" => {
                let hold = o.flag("hold")?;
                let power = o.num_at_least("power", 0.0)?;
                if power.is_none() && hold.is_none() {
                    return Err(format!("{key}: power is missing"));
                }
                let azimuth = o.num("azimuth")?;
                let seconds = o.num_positive("seconds")?.unwrap_or(FLASH_SECONDS);
                let want = match o.get("kind").map(|n| &n.kind) {
                    None => WANT_ANY,
                    Some(JsonKind::Str(s)) if s == "any" => WANT_ANY,
                    Some(JsonKind::Str(s)) if s == "bolt" => WANT_BOLT,
                    Some(JsonKind::Str(s)) if s == "sheet" => WANT_SHEET,
                    Some(_) => return Err(format!("{key}: kind is not bolt, sheet or any")),
                };
                let thunder = o.flag("thunder")?.unwrap_or(true);
                let seed = o.num("seed")?.unwrap_or(0.0);
                let mut f = Flash {
                    power: power.unwrap_or(0.0) as f32,
                    azimuth: azimuth.unwrap_or(0.0) as f32,
                    start: now,
                    seconds,
                    aimed: azimuth.is_some(),
                    want,
                    thunder,
                    hold: hold.unwrap_or(false),
                    strike: power.is_some(),
                    seed,
                };
                // the same strike again, with a hold on either side or while it still shows, is not a new one (photo
                // mode's Hold, a line sent again); after it has faded, the same line strikes anew
                if let Some(p) = self.flash {
                    let same = p.strike && f.strike && p.power == f.power && p.azimuth == f.azimuth && p.aimed == f.aimed
                        && p.seconds == f.seconds && p.want == f.want && p.thunder == f.thunder && p.seed == f.seed
                        && (p.hold || f.hold || now - p.start <= p.seconds);
                    if same {
                        f.start = p.start;
                    }
                }
                self.flash = Some(f);
            }
            "tears" => {
                let on = o.flag("on")?.unwrap_or(true);
                let seed = finite_f32(key, "seed", Some(o.num("seed")?.unwrap_or(0.0)))?;
                let trail = o.num_in("trail", -180.0, 180.0)?.unwrap_or(0.0);
                let spread = o.num_in("spread", 0.1, 12.0)?.unwrap_or(1.0) as f32;
                let light = o.num_in("light", 0.0, 4.0)?.unwrap_or(1.0) as f32;
                self.tears = Some(Tears { on, seed, trail, spread, light });
            }
            "wind" => {
                let from = o.num("from")?.ok_or_else(|| format!("{key}: from is missing"))?;
                let speed = o.num_in("speed", 0.0, MAX_WIND)?.ok_or_else(|| format!("{key}: speed is missing"))?;
                let blow = |from: f64, speed: f64| [wrap(from + 180.0, 360.0), speed / 1000.0];
                let was = match o.pair("was")? {
                    Some([_, s]) if !(0.0..=MAX_WIND).contains(&s) => {
                        return Err(format!("{key}: was speed {s} is outside 0..{MAX_WIND}"));
                    }
                    w => w.map(|[f, s]| blow(f, s)),
                };
                let way = o.num_in("way", -MAX_WAY, MAX_WAY)?;
                let fade = o.num_at_least("fade", 0.0)?.unwrap_or(0.0);
                let at = self.sky_now(now);
                self.wind = Some(Wind::new(blow(from, speed), was, way, fade, self.wind.as_ref(), at));
            }
            "meteors" => {
                let rate = o.num_in("rate", 0.0, MAX_METEORS)?.ok_or_else(|| format!("{key}: rate is missing"))? / 60.0;
                let light = o.num_in("light", 0.0, 4.0)?.unwrap_or(1.0) as f32;
                let seed = finite_f32(key, "seed", Some(o.num("seed")?.unwrap_or(0.0)))?;
                let radiant = o.unit("radiant")?;
                let count = o.num_at_least("count", 0.0)?;
                let fade = o.num_at_least("fade", 0.0)?.unwrap_or(0.0);
                let at = self.sky_now(now);
                let old = self.meteors;
                // a shower no line counted yet has fallen at this rate since the sky's clock began, on every client
                let count = count.or(old.map(|m| m.count(at))).unwrap_or_else(|| rate * wrap(at + self.ahead, DAY_SECONDS));
                self.meteors = Some(Shower {
                    was: old.map_or(if fade > 0.0 { 0.0 } else { rate }, |m| m.rate(at)),
                    to: rate,
                    start: at,
                    fade,
                    count,
                    light: [old.map_or(light, |m| m.light(at)), light],
                    radiant,
                    seed,
                });
            }
            _ => {
                let seed = o.num("seed")?.ok_or_else(|| format!("{key}: seed is missing"))?;
                let seconds = o.num_positive("seconds")?.ok_or_else(|| format!("{key}: seconds is missing"))?;
                let brightness = o.num_at_least("brightness", 0.0)?.unwrap_or(1.0);
                let start = o.num("start")?.unwrap_or(0.0);
                self.comet = Some(Comet { seed: seed as f32, brightness: brightness as f32, begin: now + start, seconds });
            }
        }
        Ok(())
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn apply_profile(&mut self, key: &str, id: &str, value: &str) -> Result<(), String> {
        if !valid_id(id) {
            return Err(format!("{key}: profile id must be 1..{MAX_PROFILE_ID} of a-z, 0-9 and _"));
        }
        let at = self.profiles.iter().position(|p| p.id == id);
        if value.is_empty() {
            if let Some(i) = at {
                self.profiles.remove(i);
            }
            return Ok(());
        }
        if at.is_none() && self.profiles.len() >= MAX_PROFILES {
            return Err(format!("{key}: {MAX_PROFILES} profiles are held already"));
        }
        let root = parse_json(value).map_err(|_| format!("{key}: not valid JSON"))?;
        let JsonKind::Obj(entries) = &root.kind else {
            return Err(format!("{key}: not a JSON object"));
        };
        let o = Obj { key, src: value, entries };
        o.check_duplicates()?;
        let mut vals = self.defaults.clone();
        for (name, node) in entries {
            let f = o.settable(name)?;
            o.values(name, node, f, &mut vals[f.offset..f.offset + f.width])?;
        }
        match at {
            Some(i) => self.profiles[i].vals = vals,
            None => self.profiles.push(Profile { id: String::from(id), vals }),
        }
        Ok(())
    }

    /// `sky.over.<id>`: `{"fields":{...},"weight":0..1,"fade":s,"order":n,"ease":"smooth"|"linear"}`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn apply_over(&mut self, key: &str, id: &str, value: &str, now: f64) -> Result<(), String> {
        if !valid_id(id) {
            return Err(format!("{key}: overlay id must be 1..{MAX_PROFILE_ID} of a-z, 0-9 and _"));
        }
        if value.is_empty() {
            self.over.retain(|o| o.id != id);
            return Ok(());
        }
        let at = self.over.iter().position(|o| o.id == id);
        if at.is_none() && self.over.len() >= MAX_OVERLAYS {
            return Err(format!("{key}: {MAX_OVERLAYS} overlays are held already"));
        }
        let root = parse_json(value).map_err(|_| format!("{key}: not valid JSON"))?;
        let JsonKind::Obj(entries) = &root.kind else {
            return Err(format!("{key}: not a JSON object"));
        };
        let o = Obj { key, src: value, entries };
        o.check_fields(&["fields", "weight", "fade", "order", "ease"])?;
        let weight = o.num_in("weight", 0.0, 1.0)?.unwrap_or(1.0) as f32;
        let fade = o.num_at_least("fade", 0.0)?.unwrap_or(0.0);
        let order = o.num("order")?.unwrap_or(0.0);
        let linear = match o.get("ease").map(|n| &n.kind) {
            None => false,
            Some(JsonKind::Str(s)) if s == "smooth" => false,
            Some(JsonKind::Str(s)) if s == "linear" => true,
            Some(_) => return Err(format!("{key}: ease is not smooth or linear")),
        };
        let mut given = Vec::new();
        if let Some(n) = o.get("fields") {
            let JsonKind::Obj(fields) = &n.kind else {
                return Err(format!("{key}: fields is not a JSON object"));
            };
            let of = Obj { key, src: value, entries: fields };
            of.check_duplicates()?;
            for (name, node) in fields {
                let f = of.settable(name)?;
                let mut vals = f.defaults.to_vec();
                of.values(name, node, f, &mut vals)?;
                let Some(field) = FIELDS.iter().position(|x| core::ptr::eq(x, f)) else {
                    continue;
                };
                given.push(Given { field, vals });
            }
        }
        let was = at.map(|i| self.over.remove(i));
        let next = Overlay::new(String::from(id), given, weight, order, fade, linear, was.as_ref(), now);
        // where it stood, unless its order changed; a new one after the others of its order
        let stays = was.as_ref().filter(|w| w.order == order).and(at);
        let i = stays.unwrap_or_else(|| self.over.iter().position(|x| x.order > order).unwrap_or(self.over.len()));
        self.over.insert(i, next);
        Ok(())
    }

    /// The values profile `id` draws: a profile the server sent under that id, else the look of that id, else `None`
    /// (the side draws the defaults).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn profile(&self, id: &str) -> Option<&[f32]> {
        if let Some(p) = self.profiles.iter().find(|p| p.id == id) {
            return Some(&p.vals[..]);
        }
        self.looks.get(id)
    }

    /// Whether profile `id` draws a look: no profile was sent under that id and a look has it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn built_in(&self, id: &str) -> bool {
        !self.profiles.iter().any(|p| p.id == id) && self.looks.get(id).is_some()
    }

    /// The two drawn profiles' values (`None`: the defaults) and the weight. A held `sky.look` draws alone, as a
    /// blend of that look with weight 0 would, whatever `sky.blend` says.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn drawn(&self) -> (Option<&[f32]>, Option<&[f32]>, f32) {
        if let Some(p) = self.direct.vals() {
            return (Some(p), Some(p), 0.0);
        }
        if let Some(id) = &self.look {
            let p = self.profile(id);
            return (p, p, 0.0);
        }
        match &self.drawn {
            None => (None, None, 0.0),
            Some(d) => (self.profile(&d.a), self.profile(&d.b), d.w),
        }
    }

    /// Writes the whole block for monotonic second `now` into `out`'s first [`SKY_FLOATS`] floats; false (and
    /// nothing written) when `out` is shorter. Allocates nothing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn pack(&self, now: f64, out: &mut [f32]) -> bool {
        if out.len() < SKY_FLOATS {
            return false;
        }
        let out = &mut out[..SKY_FLOATS];
        // the defaults first, so the padding lanes no field owns are written too
        out.copy_from_slice(&self.defaults);
        let now = if now.is_finite() { now } else { 0.0 };
        self.mix(now, out);
        if !self.direct.on() {
            for o in self.over.iter() {
                o.lay(now, out);
            }
        }
        self.pack_state(now, out);
        true
    }

    /// [`SkyEngine::pack`] with every fade of the profiles and overlays run to its end: what the lines ask for, not how
    /// far it has got.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn pack_settled(&self, out: &mut [f32]) -> bool {
        if out.len() < SKY_FLOATS {
            return false;
        }
        let out = &mut out[..SKY_FLOATS];
        out.copy_from_slice(&self.defaults);
        self.mix(f64::MAX, out);
        for o in self.over.iter() {
            o.lay(f64::MAX, out);
        }
        self.pack_state(0.0, out);
        true
    }

    /// The two drawn profiles blended into `out`, which holds the defaults, and `sky.blend`'s fade from the sky before.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn mix(&self, now: f64, out: &mut [f32]) {
        let (pa, pb, w) = self.drawn();
        let a: &[f32] = pa.unwrap_or(&self.defaults[..]);
        let b: &[f32] = pb.unwrap_or(&self.defaults[..]);
        blend_profiles(a, b, w, out);
        if self.look.is_some() || self.direct.on() {
            return;
        }
        if let Some(f) = self.drawn.as_ref().and_then(|d| d.fading.as_ref()) {
            let k = over::eased(now, f.start, f.fade, false);
            if k < 1.0 {
                let mut new = [0.0f32; SKY_FLOATS];
                new.copy_from_slice(out);
                blend_profiles(&f.from, &new, k, out);
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn pack_state(&self, now: f64, out: &mut [f32]) {
        let hours = self.direct.hours().unwrap_or_else(|| self.clock.hours(now));
        let sc = self.direct.scene().unwrap_or(&self.scene);
        // each value: the scene's field, else the fine line, else the built-in sky the clock drives
        let sun = sc.sun.map(|(_, b)| b).or(self.sun).unwrap_or(SUN_PATH);
        put3(out, off::SKY_SUN_DIR, sun.at(hours));
        let line = self.moon.unwrap_or(Moon { body: MOON_PATH, phase: FULL, sunlit: false });
        let moon = sc.moon.map_or(line.body, |(_, b)| b).at(hours);
        let phase = sc.phase.unwrap_or(line.phase);
        put3(out, off::SKY_MOON_DIR, moon);
        out[off::SKY_MOON_PHASE] = phase;
        // the light on her face: the sun's own for a line that placed her and gave her phase (unless the scene moved
        // her or changed her phase), else turned about her so her face shows her phase wherever she stands
        let sunlit = line.sunlit && sc.moon.is_none() && sc.phase.is_none();
        put3(out, off::SKY_MOON_LIT, if sunlit { sun.at(hours) } else { lit_by_phase(moon, phase) });
        let stars = self.stars.unwrap_or(STAR_PATH);
        put3(out, off::SKY_STAR_AXIS, stars.spin.axis);
        let turn = sc.stars.map_or(stars.angle + stars.spin.angle(hours), |d| d * DEG);
        out[off::SKY_STAR_ANGLE] = wrap(turn, TAU) as f32;
        let wx = self.weather_under(sc, now);
        out[off::SKY_COVER] = wx[0];
        out[off::SKY_STORM] = wx[1];
        out[off::SKY_CLOUD_TINT..off::SKY_CLOUD_TINT + 3].copy_from_slice(&wx[TINT]);
        // the storm system's live strike; else a sky.flash no storm system took, on its own envelope
        if let Some(f) = self.live.fed(now) {
            lightning::put_strike(out, &f);
        } else if let Some(flash) = self.flash.filter(|f| f.strike && self.live.taken != Some(f.start)) {
            let power = if flash.hold { flash.power } else { flash.power(now) };
            if power > 0.0 {
                lightning::put_strike(out, &lightning::fallback_strike(out, power, flash.azimuth));
            }
        }
        if let Some(c) = &self.comet {
            let p = (now - c.begin) / c.seconds;
            let active = (0.0..=1.0).contains(&p);
            let p = if p < 0.0 { 0.0 } else if p > 1.0 { 1.0 } else { p };
            out[off::SKY_COMET..off::SKY_COMET + 4].copy_from_slice(&[
                if active { 1.0 } else { 0.0 },
                p as f32,
                c.seed,
                c.brightness,
            ]);
        }
        let tears = self.tears.unwrap_or(Tears::OUT);
        let (on, seed) = self.direct.tears().unwrap_or((tears.on, tears.seed));
        out[off::SKY_TEARS..off::SKY_TEARS + 2].copy_from_slice(&[if on { 1.0 } else { 0.0 }, seed]);
        out[off::SKY_TEARS_LIGHT] = tears.light;
        // they trail her on the path she takes across the sky: a turn back along it
        let place = if tears.trail == 0.0 { [0.0; 3] } else { rotate(moon, line.body.spin.axis, -tears.trail * DEG) };
        put3(out, off::SKY_TEARS_PLACE, place);
        out[off::SKY_TEARS_PLACE + 3] = tears.spread;
        let at = self.sky_now(now);
        if let Some(m) = &self.meteors {
            m.put(at, out);
        }
        out[off::SKY_TIME] = self.seconds(now) as f32;
        out[off::SKY_LAPSE..off::SKY_LAPSE + 2].copy_from_slice(&self.direct.lapse());
        out[off::SKY_CLOUD_QUALITY] = self.live.cloud_quality();
        out[off::SKY_PRECIP..off::SKY_PRECIP + 3].copy_from_slice(&wx[2..5]);
        let rates = pace::Rates { wind: self.direct.wind_true(), ..pace::Rates::of(out) };
        self.put_drift(at, &rates, out);
        put_spans(out);
        strays::put(out);
    }

    /// Where the clouds lie: by `sky.wind`, else by the look's own wind as `rates` and the block's speeds say it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn put_drift(&self, at: f64, rates: &pace::Rates, out: &mut [f32]) {
        let t = out[off::SKY_TIME];
        let lie = match &self.wind {
            Some(w) => drift::laid(&w.at(at), rates.boil),
            None => {
                let gone = out[off::CLOUD_WIND_KMS] * t;
                let field = [out[off::CLOUD_WIND_DIR] * gone, out[off::CLOUD_WIND_DIR + 1] * gone];
                let [x, y, kms] = rates.wind.unwrap_or(rates.blow);
                drift::still([x, y], kms, rates.boil, field)
            }
        };
        drift::put(out, &lie, out[off::CLOUD_BOIL_KMS] * t);
        if out[off::SKY_PRECIP..off::SKY_PRECIP + 3].iter().any(|v| *v > 0.0) {
            out[off::SKY_PRECIP + 3] = drift::slant(out);
        }
    }

    /// [`SkyEngine::pack`] for the frame drawn at `now`, the frame after the last: a drifting pattern whose speed the
    /// lines change goes on from where it had got to.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn pack_frame(&mut self, now: f64, out: &mut [f32]) -> bool {
        if !self.pack(now, out) {
            return false;
        }
        if self.direct.on() {
            self.paces.reset();
            return true;
        }
        let mut paces = core::mem::take(&mut self.paces);
        self.carry(now, &mut paces, out);
        self.paces = paces;
        true
    }

    /// The sky as the frame at `now` shows it, drift and all, for whoever asks between frames.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn pack_shown(&self, now: f64, out: &mut [f32]) -> bool {
        if !self.pack(now, out) {
            return false;
        }
        if !self.direct.on() {
            self.carry(now, &mut self.paces.clone(), out);
        }
        true
    }

    /// Bring `paces` on to `now` and write the way each pattern has come over the packed block's speeds.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn carry(&self, now: f64, paces: &mut Paces, out: &mut [f32]) {
        let now = if now.is_finite() { now } else { 0.0 };
        let rates = pace::Rates::of(out);
        paces.take(out);
        paces.run(out, self.seconds(now));
        self.put_drift(self.sky_now(now), &rates, out);
    }

    /// The sky's clock at `now`, s: the animation's while it runs one, else this machine's or the server's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn seconds(&self, now: f64) -> f64 {
        self.direct.time().unwrap_or_else(|| wrap(now + self.ahead, DAY_SECONDS))
    }

    /// `now` as the sky's own clock counts it: later or earlier than the machine's by what an animation has run on or
    /// held back.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn sky_now(&self, now: f64) -> f64 {
        match self.direct.time() {
            Some(t) => now - (wrap(now + self.ahead - t + 0.5 * DAY_SECONDS, DAY_SECONDS) - 0.5 * DAY_SECONDS),
            None => now,
        }
    }

    /// Take over from the engine a rebuild replaces what its lines alone do not say: every ease the same line began
    /// goes on from where it was.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn keep_eases(&mut self, old: &mut SkyEngine) {
        for o in self.over.iter_mut() {
            if let Some(i) = old.over.iter().position(|p| p.id == o.id && p.start == o.start) {
                core::mem::swap(o, &mut old.over[i]);
            }
        }
        if let (Some(d), Some(p)) = (&mut self.drawn, &mut old.drawn)
            && let (Some(f), Some(g)) = (&mut d.fading, &mut p.fading)
            && f.start == g.start
        {
            core::mem::swap(f, g);
        }
        if self.weather.start == old.weather.start {
            self.weather = old.weather;
        }
        if self.wind.map(|w| w.start) == old.wind.map(|w| w.start) {
            self.wind = old.wind;
        }
        if self.meteors.map(|m| m.start) == old.meteors.map(|m| m.start) {
            self.meteors = old.meteors;
        }
        self.paces = core::mem::take(&mut old.paces);
    }

    /// One line for `/sky` and the logs: the driver, the profiles drawn, the clock and the live state at `now`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn status(&self, now: f64) -> String {
        let now = if now.is_finite() { now } else { 0.0 };
        let mark = |id: &str| if self.built_in(id) { " (built-in)" } else { "" };
        let drawn = match (&self.look, &self.drawn) {
            (Some(id), d) => {
                let under = d.as_ref().map_or(String::new(), |d| format!(", over sky.blend {}>{}", d.a, d.b));
                let from = if self.built_in(id) {
                    " (built-in)"
                } else if self.profile(id).is_some() {
                    " (sent profile)"
                } else {
                    " (missing: defaults)"
                };
                format!("look {id}{from}{under}")
            }
            (None, None) => String::from("defaults"),
            (None, Some(d)) => {
                let (pa, pb, _) = self.drawn();
                let missing = if pa.is_none() || pb.is_none() { " (missing: defaults)" } else { "" };
                if d.a == d.b {
                    format!("{}{}>{} w={:.2}{missing}", d.a, mark(&d.a), d.b, d.w)
                } else {
                    format!("{}{}>{}{} w={:.2}{missing}", d.a, mark(&d.a), d.b, mark(&d.b), d.w)
                }
            }
        };
        let wx = self.weather.now(now);
        let moon = match &self.moon {
            None => format!("phase {FULL:.2} (default)"),
            Some(m) if m.phase < 0.0 => String::from("off"),
            Some(m) if m.sunlit => format!("phase {:.2} lit by the sun", m.phase),
            Some(m) => format!("phase {:.2}", m.phase),
        };
        let tears = match self.tears {
            None => String::from("on seed 0 (default)"),
            Some(t) if !t.on => String::from("off"),
            Some(t) if t.trail != 0.0 => format!("on seed {} trailing {}", t.seed, t.trail),
            Some(t) => format!("on seed {}", t.seed),
        };
        let mut over = String::new();
        for o in self.over.iter() {
            over.push_str(&format!(" {} ({} fields, {:.2})", o.id, o.fields(), o.weight(now)));
        }
        if over.is_empty() {
            over.push_str(" none");
        }
        let at = self.sky_now(now);
        let wind = match self.wind.as_ref().map(|w| w.at(at)) {
            None => String::from("the look's"),
            Some(b) => format!("from {:.0} at {:.1} m/s, {:.1} km on", wrap(b.toward + 180.0, 360.0), b.kms * 1000.0, b.way),
        };
        let meteors = self.meteors.as_ref().map_or(String::from("none"), |m| format!("{:.1} a minute", m.rate(at) * 60.0));
        let sc = &self.scene;
        let mut scene = String::new();
        if let Some(([az, el], _)) = sc.sun {
            scene.push_str(&format!(" sun {az}/{el}"));
        }
        if let Some(([az, el], _)) = sc.moon {
            scene.push_str(&format!(" moon {az}/{el}"));
        }
        match sc.phase {
            Some(p) if p < 0.0 => scene.push_str(" moon off"),
            Some(p) => scene.push_str(&format!(" phase {p:.2}")),
            None => {}
        }
        if let Some(d) = sc.stars {
            scene.push_str(&format!(" stars {d}"));
        }
        if let Some(c) = sc.cover {
            scene.push_str(&format!(" cover {c:.2}"));
        }
        if let Some(s) = sc.storm {
            scene.push_str(&format!(" storm {s:.2}"));
        }
        if let Some([r, g, b]) = sc.tint {
            scene.push_str(&format!(" tint {r:.2},{g:.2},{b:.2}"));
        }
        if scene.is_empty() {
            scene.push_str(" none");
        }
        let comet = match &self.comet {
            None => "none",
            Some(c) if (0.0..=1.0).contains(&((now - c.begin) / c.seconds)) => "active",
            Some(_) => "idle",
        };
        format!(
            "driver {}; {} profile(s); drawn {drawn}; looks {}; clock {:.2}h x{}; sun {}; moon {moon}; stars {}; cover {:.2} storm {:.2} rain {:.2} snow {:.2} dust {:.2}; wind {wind}; tears {}; comet {comet}; meteors {meteors}; over{over}; scene{scene}",
            if self.driver { "server" } else { "none" },
            self.profiles.len(),
            self.looks.summary(),
            wrap(self.clock.hours(now), 24.0),
            self.clock.rate,
            if self.sun.is_some() { "set" } else { "default" },
            if self.stars.is_some() { "set" } else { "default" },
            wx[0],
            wx[1],
            wx[2],
            wx[3],
            wx[4],
            tears,
        )
    }

    /// `sky.weather` now, the fields no line named taken from the area's weather.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn weather_now(&self, now: f64) -> Wx {
        let mut wx = self.weather.now(now);
        let area = self.live.area(now);
        for i in 0..FROM_AREA {
            if !self.weather.set[i] {
                wx[i] = area[i];
            }
        }
        wx
    }

    /// Cover, storm and tint under scene `sc`: its field, else the `sky.weather` line's, else the area's weather.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn weather_under(&self, sc: &Scene, now: f64) -> Wx {
        let mut wx = self.weather_now(now);
        if let Some(c) = sc.cover {
            wx[0] = c;
        }
        if let Some(s) = sc.storm {
            wx[1] = s;
        }
        if let Some(t) = sc.tint {
            wx[TINT].copy_from_slice(&t);
        }
        wx
    }

    /// The storm's state that is not a line: the area's weather and the fed strike go in here.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn live_mut(&mut self) -> &mut Live {
        &mut self.live
    }

    /// The sky's storm was set (a scene's storm, `sky.weather`'s), not taken from the area: it brings lightning.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn storm_set(&self) -> bool {
        self.direct.scene().unwrap_or(&self.scene).storm.is_some() || self.weather.set[1]
    }

    /// `sky.flash` holds the storm's strike at its brightest.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn hold(&self) -> bool {
        self.flash.is_some_and(|f| f.hold)
    }

    /// A `sky.flash` strike not taken yet, within [`REQUEST_FRESH_SECONDS`] of its arrival; `take` marks it taken, so
    /// the storm system strikes once for it and the engine does not draw its own envelope too.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn strike_request(&mut self, now: f64, take: bool) -> Option<StrikeRequest> {
        let f = self.flash.filter(|f| f.strike)?;
        let age = now - f.start;
        if self.live.taken == Some(f.start) || !(0.0..=REQUEST_FRESH_SECONDS).contains(&age) {
            return None;
        }
        if take {
            self.live.taken = Some(f.start);
        }
        Some(StrikeRequest { want: f.want, power: f.power, azimuth: f.aimed.then_some(f.azimuth), thunder: f.thunder, at: f.start })
    }

    /// What the scene's simple fields stand at at monotonic second `now`. See [`SceneNow`].
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn scene_now(&self, now: f64) -> SceneNow {
        let now = if now.is_finite() { now } else { 0.0 };
        let hours = self.clock.hours(now);
        let sc = &self.scene;
        let place = |held: Option<([f64; 2], Body)>, body: Body| match held {
            Some(([az, el], _)) => [wrap(az, 360.0) as f32, el as f32],
            None => az_el_of(body.at(hours)),
        };
        let line = self.moon.unwrap_or(Moon { body: MOON_PATH, phase: FULL, sunlit: false });
        let stars = self.stars.unwrap_or(STAR_PATH);
        let turn = sc.stars.unwrap_or((stars.angle + stars.spin.angle(hours)) / DEG);
        let wx = self.weather_under(sc, now);
        let Tears { on: tears, seed, .. } = self.tears.unwrap_or(Tears::OUT);
        SceneNow {
            hour: wrap(hours, 24.0) as f32,
            sun: place(sc.sun, self.sun.unwrap_or(SUN_PATH)),
            moon: place(sc.moon, line.body),
            phase: sc.phase.unwrap_or(line.phase),
            stars: wrap(turn, 360.0) as f32,
            cover: wx[0],
            storm: wx[1],
            tint: [wx[5], wx[6], wx[7]],
            tears,
            seed,
        }
    }
}

/// How far past its outermost star a constellation still draws, rad: the star's own glow.
const FIGURE_EDGE: f64 = 0.03;

/// Where each constellation's stars and lines begin and end in the drawn profile's lists, and how far it reaches from
/// its centre (never under `CONST_REACH`), so a pixel near one figure reads no other's.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_spans(out: &mut [f32]) {
    const FIGURES: usize = 32;
    let cos_f64 = |a: f64| sin_f64(a + core::f64::consts::FRAC_PI_2);
    let span = |spans: &mut [f32; 2 * FIGURES], fig: f32, i: usize| {
        let f = (fig + 0.5) as usize;
        if f < FIGURES {
            let s = &mut spans[2 * f..2 * f + 2];
            s[0] = if s[1] == 0.0 { i as f32 } else { s[0] };
            s[1] = (i + 1) as f32;
        }
    };
    let (mut stars, mut lines) = ([0.0f32; 2 * FIGURES], [0.0f32; 2 * FIGURES]);
    let mut near = [0.0f32; FIGURES];
    let n = (out[off::SKY_CONST_COUNT] as usize).min(192);
    for i in 0..n {
        let star = &out[off::SKY_CONST_STARS + 3 * i..off::SKY_CONST_STARS + 3 * i + 3];
        span(&mut stars, star[2], i);
        let f = (star[2] + 0.5) as usize;
        if f < FIGURES {
            // the star as SkyConstStarDir lays it on the tangent plane at the figure's centre
            let tan = |a: f32, c: f32| {
                let t = ((a - c) as f64 * (core::f64::consts::PI / 5.0)).clamp(-1.4, 1.4);
                sin_f64(t) / cos_f64(t)
            };
            let ctr = off::SKY_CONST_CENTRES + 2 * f;
            let (x, y) = (tan(star[0], out[ctr]), tan(star[1], out[ctr + 1]));
            // the cosine of the star's angle from the centre, and of a little more
            let c = 1.0 / sqrt_f64(1.0 + x * x + y * y);
            let s = sqrt_f64((1.0 - c * c).max(0.0));
            let least = if near[f] == 0.0 { out[off::CONST_REACH] } else { near[f] };
            near[f] = least.min((c * cos_f64(FIGURE_EDGE) - s * sin_f64(FIGURE_EDGE)) as f32);
        }
    }
    for i in 0..(out[off::SKY_CONST_LINE_COUNT] as usize).min(240) {
        let a = (out[off::SKY_CONST_LINES + 2 * i] + 0.5) as usize;
        if a < n {
            span(&mut lines, out[off::SKY_CONST_STARS + 3 * a + 2], i);
        }
    }
    out[off::SKY_CONST_NEAR..off::SKY_CONST_NEAR + FIGURES].copy_from_slice(&near);
    out[off::SKY_CONST_SPAN..off::SKY_CONST_SPAN + 2 * FIGURES].copy_from_slice(&stars);
    out[off::SKY_CONST_LINE_SPAN..off::SKY_CONST_LINE_SPAN + 2 * FIGURES].copy_from_slice(&lines);
}

/// Profile `a` toward profile `b` by `w` into `out`, field by field.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn blend_profiles(a: &[f32], b: &[f32], w: f32, out: &mut [f32]) {
    let same = core::ptr::eq(a, b);
    // Each layer's weight: a layer both profiles have (or both lack) blends by the profile weight; a layer only one has
    // comes whole from that one while the switch itself fades by the weight. Between two skies that hold some of it
    // (either end of a fade may be a blend already), each side counts for as much of the layer as it brings.
    let mut layer = [w; 5];
    if !same {
        for (lw, (sw, _)) in layer.iter_mut().zip(LAYERS.iter()) {
            if a[*sw] != b[*sw] {
                let (from_a, from_b) = ((1.0 - w) * a[*sw], w * b[*sw]);
                let whole = from_a + from_b;
                *lw = if whole > 0.0 { from_b / whole } else { f32::from(b[*sw] > a[*sw]) };
            }
        }
    }
    for f in FIELDS.iter() {
        let r = f.offset..f.offset + f.width;
        let wt = match f.group {
            Group::State => continue,
            Group::Global
            | Group::Atmosphere
            | Group::Veins
            | Group::Tears
            | Group::Motes
            | Group::Nebula
            | Group::Aurora
            | Group::Eclipse
            | Group::Optics
            | Group::Fogbank
            | Group::Shafts
            | Group::Lightning => w,
            // a body only one profile has keeps that one's place, size and colours while its amount fades
            Group::Nebulae | Group::Suns | Group::Moons | Group::Planets | Group::Strays => match f.amount {
                Some(i) if i != f.offset && (a[i] > 0.0) != (b[i] > 0.0) => f32::from(b[i] > 0.0),
                _ => w,
            },
            g => LAYERS.iter().zip(layer.iter()).find(|((_, lg), _)| *lg == g).map_or(w, |(_, lw)| *lw),
        };
        blend_field(f, same, wt, &a[r.clone()], &b[r.clone()], &mut out[r]);
    }
}

/// One field's blend (lerp, colour or pick, as its schema row says): `same` when both sides are one profile.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn blend_field(f: &Field, same: bool, w: f32, a: &[f32], b: &[f32], out: &mut [f32]) {
    match f.blend {
        Blend::Bearing => {
            let lo = f.range.map_or(0.0, |(lo, _)| lo);
            for (i, ((o, x), y)) in out.iter_mut().zip(a).zip(b).enumerate() {
                *o = if same || w <= 0.0 || x == y {
                    *x
                } else if w >= 1.0 {
                    *y
                } else if i == 0 {
                    over::turned(*x, *y, w, lo)
                } else {
                    x + (y - x) * w
                };
            }
        }
        Blend::Pick => out.copy_from_slice(if w < 0.5 { a } else { b }),
        Blend::Lerp => {
            for ((o, x), y) in out.iter_mut().zip(a).zip(b) {
                *o = if same || w <= 0.0 || x == y {
                    *x
                } else if w >= 1.0 {
                    *y
                } else {
                    x + (y - x) * w
                };
            }
        }
        Blend::Colour => {
            if same || w <= 0.0 || a == b {
                out.copy_from_slice(a);
            } else if w >= 1.0 {
                out.copy_from_slice(b);
            } else {
                for ((o, x), y) in out.iter_mut().zip(a).zip(b) {
                    let (dx, dy) = (gamma(*x, GAMMA), gamma(*y, GAMMA));
                    *o = gamma(dx + (dy - dx) * w, 1.0 / GAMMA);
                }
            }
        }
    }
}

/// `sign(c) * |c|^e`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn gamma(c: f32, e: f32) -> f32 {
    let m = pow_f32(if c < 0.0 { -c } else { c }, e);
    if c < 0.0 { -m } else { m }
}

/// `v` turned `angle` radians about unit `k`, right-handed (Rodrigues). No turn is `v` exactly.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn rotate(v: V3, k: V3, angle: f64) -> V3 {
    let t = wrap(angle, TAU);
    if t == 0.0 {
        return v;
    }
    let (s, c) = (sin_f64(t), sin_f64(t + core::f64::consts::FRAC_PI_2));
    let kv = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
    let x = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = v[i] * c + x[i] * s + k[i] * kv * (1.0 - c);
    }
    out
}

/// The direction the sun lights a moon at unit `m` from so that her face shows `phase` (0 new, 0.5 full): turned
/// from straight behind her (new) through her right-hand side as the viewer sees her (first quarter, as an evening
/// moon shows in the north of the world) to straight behind the viewer (full), and on round her left back to new.
/// The viewer's right is `MoonBasis`'s -right (cx_se_lib.glsl), so the lit limb is where the shader draws the disc.
/// A negative phase draws no moon: full light, never read.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lit_by_phase(m: V3, phase: f32) -> V3 {
    let e = if phase < 0.0 { core::f64::consts::PI } else { TAU * phase as f64 };
    let refx = if m[2] > 0.97 || m[2] < -0.97 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let r = [refx[1] * m[2] - refx[2] * m[1], refx[2] * m[0] - refx[0] * m[2], refx[0] * m[1] - refx[1] * m[0]];
    let len = sqrt_f64(r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
    let (s, c) = (sin_f64(e), sin_f64(e + core::f64::consts::FRAC_PI_2));
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = c * m[i] - s * r[i] / len;
    }
    out
}

/// A unit direction's azimuth (degrees clockwise from north, in [0, 360)) and elevation (degrees above the horizon).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn az_el_of(v: V3) -> [f32; 2] {
    let az = atan2_f32(v[0] as f32, v[1] as f32) as f64 / DEG;
    let el = asin_f32(v[2] as f32) as f64 / DEG;
    [wrap(az, 360.0) as f32, el as f32]
}

/// `x` in `[0, period)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn wrap(x: f64, period: f64) -> f64 {
    let r = x % period;
    if r < 0.0 { r + period } else { r }
}

/// The unit direction at `az` degrees clockwise from north and `el` degrees above the horizon.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn az_el(az: f64, el: f64) -> V3 {
    let (a, e) = (wrap(az * DEG, TAU), el * DEG);
    let cos = |x: f64| sin_f64(x + core::f64::consts::FRAC_PI_2);
    let flat = cos(e);
    [flat * sin_f64(a), flat * cos(a), sin_f64(e)]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put3(out: &mut [f32], at: usize, v: V3) {
    for (i, c) in v.iter().enumerate() {
        out[at + i] = *c as f32;
    }
}

/// Whether the key `parts` spell out starts with `prefix`, ASCII case ignored.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn key_starts(parts: &[&str], prefix: &str) -> bool {
    let mut want = prefix.bytes();
    for b in parts.iter().flat_map(|p| p.bytes()) {
        match want.next() {
            None => return true,
            Some(c) if c.eq_ignore_ascii_case(&b) => {}
            Some(_) => return false,
        }
    }
    want.next().is_none()
}

/// A JSON number's value, or `None` for anything else (or a number `f64` cannot hold).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn number(n: &JsonNode, src: &str) -> Option<f64> {
    match n.kind {
        JsonKind::Num => n.raw(src).parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn finite_f32(key: &str, name: &str, v: Option<f64>) -> Result<f32, String> {
    match v {
        Some(v) => to_f32(v).ok_or_else(|| format!("{key}: {name} is too large")),
        None => Err(format!("{key}: {name} holds something that is not a finite number")),
    }
}

/// One line's JSON object, for reading its fields with refusals that name the key.
struct Obj<'a> {
    key: &'a str,
    src: &'a str,
    entries: &'a [(String, JsonNode)],
}

impl Obj<'_> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn check_duplicates(&self) -> Result<(), String> {
        for (i, (k, _)) in self.entries.iter().enumerate() {
            if self.entries[..i].iter().any(|(e, _)| e == k) {
                return Err(format!("{}: {k} is given twice", self.key));
            }
        }
        Ok(())
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn check_fields(&self, known: &[&str]) -> Result<(), String> {
        self.check_duplicates()?;
        match self.entries.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            Some((k, _)) => Err(format!("{}: unknown field {k}", self.key)),
            None => Ok(()),
        }
    }

    /// The field `name` names, if a line may set it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn settable(&self, name: &str) -> Result<&'static Field, String> {
        let Some(f) = field(name) else {
            return Err(format!("{}: unknown field {name}", self.key));
        };
        if !writable(f) {
            return Err(format!("{}: {name} is the engine's to write", self.key));
        }
        Ok(f)
    }

    /// Field `f`'s values off `node` into `slot`: a scalar is a bare number, a vector or an array a JSON array; the
    /// count rule is a look cell's too, and a short array keeps the rest of `slot`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn values(&self, name: &str, node: &JsonNode, f: &Field, slot: &mut [f32]) -> Result<(), String> {
        let key = self.key;
        let set = match &node.kind {
            JsonKind::Num if f.width == 1 && !f.array => {
                slot[0] = finite_f32(key, name, number(node, self.src))?;
                1
            }
            JsonKind::Arr(items) if (f.array || f.width > 1) && count_fits(f, items.len()) => {
                for (s, n) in slot.iter_mut().zip(items) {
                    *s = finite_f32(key, name, number(n, self.src))?;
                }
                items.len()
            }
            _ => return Err(format!("{key}: {name} {}", takes(f))),
        };
        if let (Some(v), Some((lo, hi))) = (outside(f, &slot[..set]), f.range) {
            return Err(format!("{key}: {name} {v} is outside {lo}..{hi}"));
        }
        Ok(())
    }

    /// Two finite numbers.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn pair(&self, name: &str) -> Result<Option<[f64; 2]>, String> {
        let Some(n) = self.get(name) else {
            return Ok(None);
        };
        let bad = || format!("{}: {name} takes an array of 2 finite numbers", self.key);
        let JsonKind::Arr(items) = &n.kind else {
            return Err(bad());
        };
        let [a, b] = items.as_slice() else {
            return Err(bad());
        };
        Ok(Some([number(a, self.src).ok_or_else(bad)?, number(b, self.src).ok_or_else(bad)?]))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn get(&self, name: &str) -> Option<&JsonNode> {
        self.entries.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn num(&self, name: &str) -> Result<Option<f64>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(n) => number(n, self.src)
                .map(Some)
                .ok_or_else(|| format!("{}: {name} is not a finite number", self.key)),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn num_in(&self, name: &str, lo: f64, hi: f64) -> Result<Option<f64>, String> {
        match self.num(name)? {
            Some(v) if v < lo || v > hi => Err(format!("{}: {name} {v} is outside {lo}..{hi}", self.key)),
            v => Ok(v),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn num_at_least(&self, name: &str, lo: f64) -> Result<Option<f64>, String> {
        match self.num(name)? {
            Some(v) if v < lo => Err(format!("{}: {name} {v} is below {lo}", self.key)),
            v => Ok(v),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn num_positive(&self, name: &str) -> Result<Option<f64>, String> {
        match self.num(name)? {
            Some(v) if v <= 0.0 => Err(format!("{}: {name} must be above 0", self.key)),
            v => Ok(v),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn vec3(&self, name: &str) -> Result<Option<V3>, String> {
        let Some(n) = self.get(name) else {
            return Ok(None);
        };
        let bad = || format!("{}: {name} takes an array of 3 finite numbers", self.key);
        let JsonKind::Arr(items) = &n.kind else {
            return Err(bad());
        };
        if items.len() != 3 {
            return Err(bad());
        }
        let mut v = [0.0; 3];
        for (o, i) in v.iter_mut().zip(items) {
            *o = number(i, self.src).ok_or_else(bad)?;
        }
        Ok(Some(v))
    }

    /// A direction: `name` as a unit vector; refused when it has no length.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn unit(&self, name: &str) -> Result<Option<V3>, String> {
        let Some(v) = self.vec3(name)? else {
            return Ok(None);
        };
        let len = sqrt_f64(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        if !(len > 1e-9) || !len.is_finite() {
            return Err(format!("{}: {name} has no direction", self.key));
        }
        Ok(Some([v[0] / len, v[1] / len, v[2] / len]))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn id(&self, name: &str) -> Result<Option<String>, String> {
        match self.get(name).map(|n| &n.kind) {
            None => Ok(None),
            Some(JsonKind::Str(s)) if valid_id(s) => Ok(Some(s.clone())),
            Some(_) => Err(format!("{}: {name} is not a profile id", self.key)),
        }
    }

    /// The turn a line names. `placed`: the line says where its body is, so `rate` defaults to 0 and `at` to `hours`
    /// (the clock's hour on arrival); else every field it leaves out is `path`'s. `axis` is `path`'s either way.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn spin(&self, hours: f64, placed: bool, path: Spin) -> Result<Spin, String> {
        Ok(Spin {
            axis: self.unit("axis")?.unwrap_or(path.axis),
            rate: self.num("rate")?.unwrap_or(if placed { 0.0 } else { path.rate }),
            at: self.num("at")?.unwrap_or(if placed { hours } else { path.at }),
        })
    }

    /// `sky.sun` / `sky.moon`: at `dir` if the line gives one, else on the built-in `path` with the fields it gives.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn body(&self, hours: f64, path: Body) -> Result<Body, String> {
        let dir = self.unit("dir")?;
        Ok(Body { dir: dir.unwrap_or(path.dir), spin: self.spin(hours, dir.is_some(), path.spin)? })
    }

    /// `sky.stars`: turned `angle` if the line gives one, else on the built-in turn with the fields it gives.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn stars(&self, hours: f64) -> Result<Stars, String> {
        let angle = self.num("angle")?;
        Ok(Stars { angle: angle.unwrap_or(STAR_PATH.angle), spin: self.spin(hours, angle.is_some(), STAR_PATH.spin)? })
    }

    /// A moon's `phase`: 0..1 (0 new, 0.5 full), or any negative number for no moon (read as -1).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn phase(&self) -> Result<Option<f32>, String> {
        match self.num("phase")? {
            Some(p) if p > 1.0 => Err(format!("{}: phase {p} is past 1 (0..1, or negative for no moon)", self.key)),
            Some(p) if p < 0.0 => Ok(Some(-1.0)),
            p => Ok(p.map(|p| p as f32)),
        }
    }

    /// A true or false field.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn flag(&self, name: &str) -> Result<Option<bool>, String> {
        match self.get(name).map(|n| &n.kind) {
            None => Ok(None),
            Some(JsonKind::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(format!("{}: {name} is not true or false", self.key)),
        }
    }

    /// `tint`: three numbers, none negative.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn tint(&self) -> Result<Option<[f32; 3]>, String> {
        let Some(t) = self.vec3("tint")? else {
            return Ok(None);
        };
        if t.iter().any(|c| *c < 0.0) {
            return Err(format!("{}: tint is negative", self.key));
        }
        Ok(Some([t[0] as f32, t[1] as f32, t[2] as f32]))
    }

    /// `[azimuth, elevation]` in degrees (azimuth clockwise from north, elevation -90..90), and the still body there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn place(&self, name: &str) -> Result<Option<([f64; 2], Body)>, String> {
        let Some(n) = self.get(name) else {
            return Ok(None);
        };
        let bad = || format!("{}: {name} takes [azimuth, elevation], two finite numbers of degrees", self.key);
        let JsonKind::Arr(items) = &n.kind else {
            return Err(bad());
        };
        let [az, el] = items.as_slice() else {
            return Err(bad());
        };
        let (az, el) = (number(az, self.src).ok_or_else(bad)?, number(el, self.src).ok_or_else(bad)?);
        if !(-90.0..=90.0).contains(&el) {
            return Err(format!("{}: {name} elevation {el} is outside -90..90", self.key));
        }
        Ok(Some(([az, el], Body { dir: az_el(az, el), spin: STILL })))
    }

    /// `sky.scene`: every field optional, each checked as its fine line checks it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn scene(&self) -> Result<Scene, String> {
        let f32_in = |name: &str| Ok::<_, String>(self.num_in(name, 0.0, 1.0)?.map(|v| v as f32));
        Ok(Scene {
            sun: self.place("sun")?,
            moon: self.place("moon")?,
            phase: self.phase()?,
            stars: self.num("stars")?,
            cover: f32_in("cover")?,
            storm: f32_in("storm")?,
            tint: self.tint()?,
        })
    }
}
