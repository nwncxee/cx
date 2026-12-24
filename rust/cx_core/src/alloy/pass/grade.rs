//! Photo mode's Color tab: a colour look the player builds from sliders, curves and an optional starting LUT, baked into
//! the same `N³` volume a `.cube` asset decodes to ([`super::lut`]) and written as one ([`file`]). Everything here works on
//! display colours in 0..1, which is where the resolve applies a LUT.
//!
//! A look is a [`Recipe`]: the numbers of [`PARAMS`], four [`Curve`]s and the name of the LUT it starts from. A neutral recipe
//! is the identity to the bit, so a control that was not moved costs the picture nothing.

use alloc::sync::Arc;
use alloc::vec::Vec;

use super::lighting::lut_scale_bias;
use super::lut::{LutDecodeOut, TEXEL_BYTES, half_f32, put};
use crate::math::{clamp_f32, exp_f32, floor_f32, pow_f32};

pub mod file;
pub mod mix;
use mix::{Look, MIX_MAX};

/// The side of the volume a look bakes to and is saved as. Miri's is small: it takes a quarter of an hour over 33.
pub const SIDE: usize = if cfg!(miri) { 5 } else { 33 };
/// The side while the timeline changes the look every frame: a seventh of the work, and the same picture to about one step
/// of a screen's 255.
pub const SIDE_MOVING: usize = if cfg!(miri) { 5 } else { 17 };

/// The sections of the Color tab, in order ([`GROUP_TITLES`]).
pub const G_LIGHT: u8 = 0;
pub const G_COLOR: u8 = 1;
pub const G_TONES: u8 = 2;
pub const G_HUES: u8 = 3;
pub const G_BASE: u8 = 4;
pub const GROUP_TITLES: [&str; 5] = ["Light", "Color", "Shadows, midtones, highlights", "One color at a time", "Starting LUT"];

/// The tones [`G_TONES`] splits the picture into, and the colours [`G_HUES`] picks out, with their place on the wheel.
pub const TONES: usize = 3;
pub const TONE_NAMES: [&str; TONES] = ["Shadows", "Midtones", "Highlights"];
pub const BANDS: usize = 8;
pub const BAND_NAMES: [&str; BANDS] = ["Red", "Orange", "Yellow", "Green", "Cyan", "Blue", "Purple", "Magenta"];
pub const BAND_DEGREES: [f32; BANDS] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0];

/// Where each number sits in [`Recipe::v`].
pub const P_BRIGHTNESS: usize = 0;
pub const P_CONTRAST: usize = 1;
pub const P_FADE: usize = 2;
pub const P_TEMPERATURE: usize = 3;
pub const P_TINT: usize = 4;
pub const P_SATURATION: usize = 5;
pub const P_VIBRANCE: usize = 6;
/// Three a tone: its hue, how much of it, how much lighter.
pub const P_TONES: usize = 7;
/// Three a colour: turned along the wheel, saturation, brightness.
pub const P_BANDS: usize = P_TONES + 3 * TONES;
/// How much of the starting LUT is mixed in.
pub const P_BASE: usize = P_BANDS + 3 * BANDS;
pub const COUNT: usize = P_BASE + 1;

/// One number of a look: its name in a saved file, its label, section and part of it (a tone, a colour), its range and
/// its neutral value.
#[derive(Copy, Clone, Debug)]
pub struct Param {
    pub key: &'static str,
    pub label: &'static str,
    pub group: u8,
    pub sub: u8,
    pub lo: f32,
    pub hi: f32,
    pub def: f32,
    pub tip: &'static str,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
const fn pct(key: &'static str, label: &'static str, group: u8, sub: u8, tip: &'static str) -> Param {
    Param { key, label, group, sub, lo: -100.0, hi: 100.0, def: 0.0, tip }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
const fn amount(key: &'static str, label: &'static str, group: u8, sub: u8, def: f32, tip: &'static str) -> Param {
    Param { key, label, group, sub, lo: 0.0, hi: 100.0, def, tip }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
const fn hue(key: &'static str, sub: u8, def: f32) -> Param {
    const TIP: &str = "The color to push toward, around the wheel: 0 red, 120 green, 240 blue. It shows once Amount is up.";
    Param { key, label: "Hue", group: G_TONES, sub, lo: 0.0, hi: 360.0, def, tip: TIP }
}

const T_AMOUNT: &str = "How much of that color goes into this part of the picture.";
const T_LEVEL: &str = "Lighten or darken this part of the picture.";
const B_HUE: &str = "Turn this color toward its neighbors on the wheel.";
const B_SAT: &str = "How strong this color is. -100 turns it grey.";
const B_LIGHT: &str = "How bright this color is. Greys stay as they are.";

pub const PARAMS: [Param; COUNT] = [
    pct("brightness", "Brightness", G_LIGHT, 0, "Lifts or lowers the middle of the picture. Black stays black and white stays white."),
    pct("contrast", "Contrast", G_LIGHT, 0, "Pushes dark and light apart, or pulls them together."),
    amount("fade", "Black fade", G_LIGHT, 0, 0.0, "Turns black into dark grey, as in an old print."),
    pct("temperature", "Temperature", G_COLOR, 0, "Colder and bluer to the left, warmer and more orange to the right."),
    pct("tint", "Tint", G_COLOR, 0, "Greener to the left, pinker to the right."),
    pct("saturation", "Saturation", G_COLOR, 0, "The strength of every color. -100 is black and white."),
    pct("vibrance", "Vibrance", G_COLOR, 0, "As Saturation, but it leaves colors that are already strong mostly alone."),
    hue("shadow_hue", 0, 220.0),
    amount("shadow_amount", "Amount", G_TONES, 0, 0.0, T_AMOUNT),
    pct("shadow_level", "Brightness", G_TONES, 0, T_LEVEL),
    hue("midtone_hue", 1, 40.0),
    amount("midtone_amount", "Amount", G_TONES, 1, 0.0, T_AMOUNT),
    pct("midtone_level", "Brightness", G_TONES, 1, T_LEVEL),
    hue("highlight_hue", 2, 40.0),
    amount("highlight_amount", "Amount", G_TONES, 2, 0.0, T_AMOUNT),
    pct("highlight_level", "Brightness", G_TONES, 2, T_LEVEL),
    pct("red_hue", "Hue", G_HUES, 0, B_HUE),
    pct("red_saturation", "Saturation", G_HUES, 0, B_SAT),
    pct("red_brightness", "Brightness", G_HUES, 0, B_LIGHT),
    pct("orange_hue", "Hue", G_HUES, 1, B_HUE),
    pct("orange_saturation", "Saturation", G_HUES, 1, B_SAT),
    pct("orange_brightness", "Brightness", G_HUES, 1, B_LIGHT),
    pct("yellow_hue", "Hue", G_HUES, 2, B_HUE),
    pct("yellow_saturation", "Saturation", G_HUES, 2, B_SAT),
    pct("yellow_brightness", "Brightness", G_HUES, 2, B_LIGHT),
    pct("green_hue", "Hue", G_HUES, 3, B_HUE),
    pct("green_saturation", "Saturation", G_HUES, 3, B_SAT),
    pct("green_brightness", "Brightness", G_HUES, 3, B_LIGHT),
    pct("cyan_hue", "Hue", G_HUES, 4, B_HUE),
    pct("cyan_saturation", "Saturation", G_HUES, 4, B_SAT),
    pct("cyan_brightness", "Brightness", G_HUES, 4, B_LIGHT),
    pct("blue_hue", "Hue", G_HUES, 5, B_HUE),
    pct("blue_saturation", "Saturation", G_HUES, 5, B_SAT),
    pct("blue_brightness", "Brightness", G_HUES, 5, B_LIGHT),
    pct("purple_hue", "Hue", G_HUES, 6, B_HUE),
    pct("purple_saturation", "Saturation", G_HUES, 6, B_SAT),
    pct("purple_brightness", "Brightness", G_HUES, 6, B_LIGHT),
    pct("magenta_hue", "Hue", G_HUES, 7, B_HUE),
    pct("magenta_saturation", "Saturation", G_HUES, 7, B_SAT),
    pct("magenta_brightness", "Brightness", G_HUES, 7, B_LIGHT),
    amount("base_amount", "Amount", G_BASE, 0, 100.0, "How much of the LUT you started from is mixed in, under everything else."),
];

/// A starting point: a name and the numbers it moves.
pub struct Preset {
    pub name: &'static str,
    pub tip: &'static str,
    pub set: &'static [(usize, f32)],
}

const SHADOW: usize = P_TONES;
const MID: usize = P_TONES + 3;
const HIGH: usize = P_TONES + 6;

pub const PRESETS: [Preset; 8] = [
    Preset {
        name: "Golden hour",
        tip: "Warm light and soft amber highlights.",
        set: &[(P_TEMPERATURE, 35.0), (P_CONTRAST, 10.0), (P_VIBRANCE, 15.0), (HIGH, 42.0), (HIGH + 1, 25.0)],
    },
    Preset {
        name: "Moonlit",
        tip: "Cold, quiet and a little darker.",
        set: &[(P_TEMPERATURE, -40.0), (P_BRIGHTNESS, -12.0), (P_SATURATION, -20.0), (SHADOW, 225.0), (SHADOW + 1, 25.0)],
    },
    Preset {
        name: "Teal, orange",
        tip: "Teal shadows under orange highlights, as in films.",
        set: &[(P_CONTRAST, 20.0), (SHADOW, 190.0), (SHADOW + 1, 35.0), (HIGH, 32.0), (HIGH + 1, 35.0), (P_VIBRANCE, 10.0)],
    },
    Preset {
        name: "Faded film",
        tip: "Grey blacks and soft colors, as in an old print.",
        set: &[(P_FADE, 35.0), (P_CONTRAST, -12.0), (P_SATURATION, -18.0), (P_TEMPERATURE, 10.0), (SHADOW, 200.0), (SHADOW + 1, 15.0)],
    },
    Preset {
        name: "Grim",
        tip: "Drained, hard and cold.",
        set: &[(P_SATURATION, -45.0), (P_CONTRAST, 30.0), (P_TEMPERATURE, -10.0), (P_BRIGHTNESS, -8.0)],
    },
    Preset {
        name: "Vivid",
        tip: "Stronger colors and a little more contrast.",
        set: &[(P_VIBRANCE, 45.0), (P_SATURATION, 10.0), (P_CONTRAST, 15.0)],
    },
    Preset {
        name: "Swamp",
        tip: "Sickly green, low and murky.",
        set: &[(P_TINT, -30.0), (P_SATURATION, -25.0), (MID, 95.0), (MID + 1, 25.0), (P_FADE, 10.0)],
    },
    Preset {
        name: "Sepia",
        tip: "One brown tone, light to dark.",
        set: &[(P_SATURATION, -100.0), (SHADOW, 30.0), (SHADOW + 1, 30.0), (MID, 35.0), (MID + 1, 55.0), (HIGH, 45.0), (HIGH + 1, 30.0)],
    },
];

/// The most points a curve has, and how far apart they stay from left to right.
pub const CURVE_MAX: usize = 8;
const CURVE_GAP: f32 = 0.02;

/// A tone curve through its points, left to right from x 0 to x 1, smooth and never overshooting a point.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Curve {
    n: usize,
    p: [[f32; 2]; CURVE_MAX],
}

impl Curve {
    /// The straight line that changes nothing.
    pub const STRAIGHT: Self = {
        let mut p = [[0.0f32; 2]; CURVE_MAX];
        p[1] = [1.0, 1.0];
        Self { n: 2, p }
    };

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn points(&self) -> &[[f32; 2]] {
        &self.p[..self.n]
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn is_straight(&self) -> bool {
        self.points().iter().all(|p| p[0] == p[1])
    }

    /// The curve through `pts`, or `None` for points no curve can have: too few or many, out of 0..1, out of order, or
    /// not reaching both ends.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn of(pts: &[[f32; 2]]) -> Option<Self> {
        if pts.len() < 2 || pts.len() > CURVE_MAX || pts[0][0] != 0.0 || pts[pts.len() - 1][0] != 1.0 {
            return None;
        }
        let inside = pts.iter().all(|p| p.iter().all(|c| (0.0..=1.0).contains(c)));
        if !inside || !pts.windows(2).all(|w| w[1][0] - w[0][0] >= CURVE_GAP * 0.5) {
            return None;
        }
        let mut c = Self::STRAIGHT;
        c.n = pts.len();
        c.p[..pts.len()].copy_from_slice(pts);
        Some(c)
    }

    /// A point at `(x, y)`: its index, or `None` when the curve is full or another point is as good as there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn add(&mut self, x: f32, y: f32) -> Option<usize> {
        if self.n >= CURVE_MAX || !x.is_finite() || !y.is_finite() {
            return None;
        }
        let at = self.points().iter().position(|p| p[0] > x)?;
        if at == 0 || x - self.p[at - 1][0] < CURVE_GAP || self.p[at][0] - x < CURVE_GAP {
            return None;
        }
        self.p.copy_within(at..self.n, at + 1);
        self.p[at] = [x, clamp_f32(y, 0.0, 1.0)];
        self.n += 1;
        Some(at)
    }

    /// Point `i` to `(x, y)`, kept between its neighbours; the two ends keep their x.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_to(&mut self, i: usize, x: f32, y: f32) -> bool {
        if i >= self.n || !x.is_finite() || !y.is_finite() {
            return false;
        }
        if i > 0 && i + 1 < self.n {
            self.p[i][0] = clamp_f32(x, self.p[i - 1][0] + CURVE_GAP, self.p[i + 1][0] - CURVE_GAP);
        }
        self.p[i][1] = clamp_f32(y, 0.0, 1.0);
        true
    }

    /// Without point `i`; the two ends stay.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn remove(&mut self, i: usize) -> bool {
        if i == 0 || i + 1 >= self.n {
            return false;
        }
        self.p.copy_within(i + 1..self.n, i);
        self.n -= 1;
        self.p[self.n] = [0.0; 2];
        true
    }

    /// The slope through each point: 0 at a turn, else the harmonic mean of its two sides (Fritsch and Butland), which
    /// is what keeps the curve between its points.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn slopes(&self) -> [f32; CURVE_MAX] {
        let (n, p) = (self.n, &self.p);
        let mut d = [0.0f32; CURVE_MAX];
        for i in 0..n - 1 {
            d[i] = (p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]);
        }
        let mut m = [0.0f32; CURVE_MAX];
        (m[0], m[n - 1]) = (d[0], d[n - 2]);
        for i in 1..n - 1 {
            if d[i - 1] * d[i] > 0.0 {
                let (h0, h1) = (p[i][0] - p[i - 1][0], p[i + 1][0] - p[i][0]);
                let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
                m[i] = (w0 + w1) / (w0 / d[i - 1] + w1 / d[i]);
            }
        }
        m
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn at(&self, m: &[f32; CURVE_MAX], x: f32) -> f32 {
        let x = clamp_f32(x, 0.0, 1.0);
        let i = self.p[1..self.n - 1].iter().filter(|p| p[0] <= x).count();
        let ([x0, y0], [x1, y1]) = (self.p[i], self.p[i + 1]);
        let h = x1 - x0;
        let t = (x - x0) / h;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * y0
            + (t3 - 2.0 * t2 + t) * h * m[i]
            + (3.0 * t2 - 2.0 * t3) * y1
            + (t3 - t2) * h * m[i + 1];
        clamp_f32(y, 0.0, 1.0)
    }

    /// The curve at `out.len()` even steps from x 0 to x 1.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn sample(&self, out: &mut [f32]) {
        let m = self.slopes();
        let last = out.len().saturating_sub(1).max(1) as f32;
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.at(&m, i as f32 / last);
        }
    }
}

/// The curves of a look: over every channel, then red, green and blue.
pub const CURVES: usize = 4;
pub const CURVE_NAMES: [&str; CURVES] = ["All", "Red", "Green", "Blue"];

/// The LUT a look starts from: the name it is found by, and what its bytes summed to ([`file::sum`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub name: Arc<str>,
    pub sum: u64,
}

/// A colour look.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub v: [f32; COUNT],
    pub curves: [Curve; CURVES],
    pub start: Option<Start>,
}

impl Default for Recipe {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self { v: PARAMS.map(|p| p.def), curves: [Curve::STRAIGHT; CURVES], start: None }
    }
}

impl Recipe {
    /// Number `i` to `v`, held to its range; false for a number that is not one, or no such place.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set(&mut self, i: usize, v: f32) -> bool {
        let Some(p) = PARAMS.get(i).filter(|_| v.is_finite()) else { return false };
        self.v[i] = clamp_f32(v, p.lo, p.hi);
        true
    }

    /// Preset `i`'s numbers with everything else neutral, over the same starting LUT.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn preset(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else { return false };
        let (start, amount) = (self.start.take(), self.v[P_BASE]);
        *self = Self { start, ..Self::default() };
        self.v[P_BASE] = amount;
        for &(at, v) in p.set {
            self.v[at] = v;
        }
        true
    }
}

/// A decoded LUT as numbers, to grade on top of.
#[derive(Debug)]
pub struct BaseCube {
    n: usize,
    rgb: Vec<[f32; 3]>,
    scale: [f32; 3],
    bias: [f32; 3],
}

impl BaseCube {
    /// The cube [`super::lut::lut_decode`] made of an asset.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(d: &LutDecodeOut, texels: &[u8]) -> Option<Self> {
        let n = usize::try_from(d.size).ok().filter(|n| *n >= 2)?;
        if d.err != 0 || texels.len() != n * n * n * TEXEL_BYTES {
            return None;
        }
        let half = |t: &[u8], c: usize| half_f32(u16::from_le_bytes([t[2 * c], t[2 * c + 1]]));
        let rgb = texels.chunks_exact(TEXEL_BYTES).map(|t| [half(t, 0), half(t, 1), half(t, 2)]).collect();
        Some(Self { n, rgb, scale: d.scale, bias: d.bias })
    }

    /// The colour the volume's trilinear sampler answers for `c`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn sample(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.n;
        let (mut at, mut f) = ([0usize; 3], [0.0f32; 3]);
        for k in 0..3 {
            let u = clamp_f32((c[k] * self.scale[k] + self.bias[k]) * n as f32 - 0.5, 0.0, (n - 1) as f32);
            at[k] = (floor_f32(u) as usize).min(n - 2);
            f[k] = u - at[k] as f32;
        }
        let mut out = [0.0f32; 3];
        for corner in 0..8usize {
            let (mut w, mut i) = (1.0f32, 0usize);
            for k in (0..3).rev() {
                let up = corner >> k & 1;
                w *= if up == 1 { f[k] } else { 1.0 - f[k] };
                i = i * n + at[k] + up;
            }
            for (o, t) in out.iter_mut().zip(self.rgb[i]) {
                *o += w * t;
            }
        }
        out
    }
}

/// How bright a display colour looks.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The pure colour at `deg` on the wheel.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wheel(deg: f32) -> [f32; 3] {
    let h = deg / 60.0;
    [0.0f32, 4.0, 2.0].map(|shift| {
        let k = h + shift;
        let k = k - 6.0 * floor_f32(k / 6.0);
        clamp_f32((if k > 3.0 { k - 3.0 } else { 3.0 - k }) - 1.0, 0.0, 1.0)
    })
}

/// The two colours of [`BAND_DEGREES`] either side of `deg` (0..360), and how far it is to the second.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn band_mix(deg: f32) -> (usize, usize, f32) {
    let i = BAND_DEGREES.iter().rposition(|d| *d <= deg).unwrap_or(0);
    let j = (i + 1) % BANDS;
    let end = if j == 0 { 360.0 } else { BAND_DEGREES[j] };
    let t = clamp_f32((deg - BAND_DEGREES[i]) / (end - BAND_DEGREES[i]), 0.0, 1.0);
    (i, j, t * t * (3.0 - 2.0 * t))
}

/// Steps of a channel's table; [`SIDE`]'s colours fall on them exactly.
const STEPS: usize = 1024;

/// A recipe made ready to grade colours with. What each channel does on its own (white balance, brightness, contrast,
/// the curves) is one table a channel, so a bake costs a few operations a texel whatever is set.
pub struct Grader<'a> {
    /// The starting LUTs with how much of each; the empty places are last.
    bases: [Option<(&'a BaseCube, f32)>; MIX_MAX],
    /// Empty when no channel changes on its own.
    table: Vec<[f32; 3]>,
    saturation: f32,
    vibrance: f32,
    /// Degrees turned, saturation and brightness a colour; `None` when none is set.
    bands: Option<[[f32; 3]; BANDS]>,
    /// What each tone adds; `None` when none is set.
    tones: Option<[[f32; 3]; TONES]>,
    fade: f32,
}

impl<'a> Grader<'a> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(r: &Recipe, base: Option<&'a BaseCube>) -> Self {
        let mut bases = [None; MIX_MAX];
        bases[0] = base.map(|b| (b, r.v[P_BASE] / 100.0)).filter(|(_, a)| *a > 0.0);
        Self::reuse(r, bases, Vec::new())
    }

    /// As [`Grader::new`] for a whole look, over the table of a grader done with, whatever it holds.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn over(l: &'a Look, table: Vec<[f32; 3]>) -> Self {
        let own = l.base.as_deref().map(|b| (b, l.recipe.v[P_BASE]));
        let others = l.others.iter().filter_map(|o| Some((o.base.as_deref()?, o.amount)));
        let mut bases = [None; MIX_MAX];
        for (at, (b, a)) in bases.iter_mut().zip(own.into_iter().chain(others).filter(|(_, a)| *a > 0.0)) {
            *at = Some((b, a / 100.0));
        }
        Self::reuse(&l.recipe, bases, table)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn reuse(r: &Recipe, bases: [Option<(&'a BaseCube, f32)>; MIX_MAX], mut table: Vec<[f32; 3]>) -> Self {
        Self::fill(r, &mut table);
        let v = |i: usize| r.v[i] / 100.0;
        let set = |from: usize, n: usize| r.v[from..from + n].iter().any(|x| *x != 0.0);
        let bands = set(P_BANDS, 3 * BANDS).then(|| {
            core::array::from_fn(|b| {
                let at = P_BANDS + 3 * b;
                [v(at) * 45.0, 1.0 + v(at + 1), v(at + 2) * 0.5]
            })
        });
        let toned = (0..TONES).any(|t| set(P_TONES + 3 * t + 1, 2));
        let tones = toned.then(|| {
            core::array::from_fn(|t| {
                let at = P_TONES + 3 * t;
                let c = wheel(r.v[at]);
                let l = luma(c);
                c.map(|x| (x - l) * v(at + 1) * 0.35 + v(at + 2) * 0.25)
            })
        });
        Self {
            bases,
            table,
            saturation: 1.0 + v(P_SATURATION),
            vibrance: v(P_VIBRANCE),
            bands,
            tones,
            fade: v(P_FADE) * 0.3,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn fill(r: &Recipe, out: &mut Vec<[f32; 3]>) {
        out.clear();
        let [bright, contrast, _, warm, pink] = [0, 1, 2, 3, 4].map(|i| r.v[i] / 100.0);
        if bright == 0.0 && contrast == 0.0 && warm == 0.0 && pink == 0.0 && r.curves.iter().all(Curve::is_straight) {
            return;
        }
        let gain = [0.22 * warm + 0.08 * pink, -0.16 * pink, -0.22 * warm + 0.08 * pink].map(exp_f32);
        // a grey keeps its brightness, whatever colour it takes
        let keep = 1.0 / luma(gain);
        let power = pow_f32(2.0, -bright);
        let steep = 1.0 + 1.5 * contrast;
        let slopes = r.curves.map(|c| c.slopes());
        out.resize(STEPS + 1, [0.0; 3]);
        for (i, row) in out.iter_mut().enumerate() {
            for (c, y) in row.iter_mut().enumerate() {
                let mut x = clamp_f32(i as f32 / STEPS as f32 * gain[c] * keep, 0.0, 1.0);
                if bright != 0.0 {
                    x = pow_f32(x, power);
                }
                if contrast > 0.0 {
                    let (dark, d) = (x < 0.5, if x < 0.5 { 2.0 * x } else { 2.0 - 2.0 * x });
                    let s = 0.5 * pow_f32(d, steep);
                    x = if dark { s } else { 1.0 - s };
                } else if contrast < 0.0 {
                    x = 0.5 + (x - 0.5) * (1.0 + 0.8 * contrast);
                }
                for k in [0, c + 1] {
                    if !r.curves[k].is_straight() {
                        x = r.curves[k].at(&slopes[k], x);
                    }
                }
                *y = x;
            }
        }
    }

    /// `c` graded, in 0..1.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn apply(&self, mut c: [f32; 3]) -> [f32; 3] {
        let from = c;
        for (i, (b, a)) in self.bases.iter().map_while(|b| *b).enumerate() {
            let g = b.sample(from);
            c = core::array::from_fn(|k| if a == 1.0 && i == 0 { g[k] } else { c[k] + (g[k] - from[k]) * a });
        }
        if self.bases[0].is_some() {
            c = c.map(|x| clamp_f32(x, 0.0, 1.0));
        }
        if !self.table.is_empty() {
            c = core::array::from_fn(|k| {
                let x = c[k] * STEPS as f32;
                let i = (x as usize).min(STEPS - 1);
                let (lo, hi) = (self.table[i][k], self.table[i + 1][k]);
                lo + (hi - lo) * (x - i as f32)
            });
        }
        let chroma = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
        if self.saturation != 1.0 || self.vibrance != 0.0 {
            let l = luma(c);
            let k = self.saturation * (1.0 + self.vibrance * (1.0 - chroma(c)));
            c = c.map(|x| clamp_f32(l + (x - l) * k, 0.0, 1.0));
        }
        if let Some(bands) = &self.bands {
            c = one_colour(bands, c, chroma(c));
        }
        if let Some(t) = &self.tones {
            let l = clamp_f32(luma(c), 0.0, 1.0);
            let w = [(1.0 - l) * (1.0 - l), 2.0 * l * (1.0 - l), l * l];
            c = core::array::from_fn(|k| c[k] + w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]);
        }
        c.map(|x| clamp_f32(self.fade + clamp_f32(x, 0.0, 1.0) * (1.0 - self.fade), 0.0, 1.0))
    }
}

/// `c`, whose strongest and weakest channels are `chroma` apart, moved as its own colour's sliders say: turned at the
/// brightness it has, so a turn is not also a dimming.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn one_colour(bands: &[[f32; 3]; BANDS], c: [f32; 3], chroma: f32) -> [f32; 3] {
    if chroma <= 1e-6 {
        return c;
    }
    let [r, g, b] = c;
    let sector = if r >= g && r >= b {
        (g - b) / chroma
    } else if g >= b {
        2.0 + (b - r) / chroma
    } else {
        4.0 + (r - g) / chroma
    };
    let deg = if sector < 0.0 { sector + 6.0 } else { sector } * 60.0;
    let (i, j, t) = band_mix(deg);
    let [turn, sat, light] = core::array::from_fn(|k| bands[i][k] + (bands[j][k] - bands[i][k]) * t);
    if turn == 0.0 && sat == 1.0 && light == 0.0 {
        return c;
    }
    let to = wheel(deg + turn);
    let (lt, l) = (luma(to), luma(c) + light * chroma);
    to.map(|x| clamp_f32(l + (x - lt) * chroma * sat, 0.0, 1.0))
}

/// Calls `put` with each texel's index and colour of the `n`-sided cube `g` grades to, red fastest.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn each(g: &Grader, n: usize, mut put: impl FnMut(usize, [f32; 3])) {
    let k = (n - 1) as f32;
    for i in 0..n * n * n {
        put(i, g.apply([(i % n) as f32 / k, (i / n % n) as f32 / k, (i / (n * n)) as f32 / k]));
    }
}

/// The look as the volume the resolve samples, `side` texels a side ([`SIDE`] or [`SIDE_MOVING`]): `texels` filled, and its
/// size, scale and bias. `table` is room to work in: with the last bake's buffers this allocates nothing.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bake(l: &Look, side: usize, texels: &mut Vec<u8>, table: &mut Vec<[f32; 3]>) -> LutDecodeOut {
    let side = side.max(2);
    texels.resize(side * side * side * TEXEL_BYTES, 0);
    let g = Grader::over(l, core::mem::take(table));
    each(&g, side, |i, c| put(texels, i, c));
    *table = g.table;
    let (scale, bias) = lut_scale_bias(side as i32, [0.0; 3], [1.0; 3]).unwrap_or(([1.0; 3], [0.0; 3]));
    LutDecodeOut { size: side as i32, scale, bias, ..LutDecodeOut::default() }
}

#[cfg(test)]
#[path = "grade_tests.rs"]
mod tests;
