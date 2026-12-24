//! Photo mode's animation path into the engine: a whole evaluated sky copied in once a frame, in place of the lines
//! that would say the same. It goes through no text and builds no profile, allocates nothing after the first frame, and
//! keeps the ranges the wire refuses past by clamping to them. The lines stay as they were underneath, so clearing it
//! gives back exactly what they draw. The server's own turning bodies still apply wherever the direct sky names no
//! place for them.

use alloc::vec::Vec;

use super::pace::Paces;
use super::{DEG, MOON_PATH, STAR_PATH, STILL, SUN_PATH, SkyEngine, Scene, az_el, az_el_of, Body, wrap};
use crate::alloy::sky::looks::writable;
use crate::alloy::sky::schema_gen::{FIELDS, SKY_FLOATS};

/// One sky as photo mode's animation evaluated it. A `None` is whatever the lines say.
#[derive(Clone, Debug, Default)]
pub struct DirectSky {
    /// Every profile value, block-shaped ([`SKY_FLOATS`]).
    pub vals: Vec<f32>,
    /// The game hour, days counted on past 24.
    pub hours: Option<f64>,
    /// Azimuth and elevation in degrees.
    pub sun: Option<[f32; 2]>,
    pub moon: Option<[f32; 2]>,
    /// Negative: no moon.
    pub phase: Option<f32>,
    /// The star field's turn in degrees.
    pub stars: Option<f32>,
    pub cover: Option<f32>,
    pub storm: Option<f32>,
    pub tint: Option<[f32; 3]>,
    /// On, and the scatter.
    pub tears: Option<(bool, f32)>,
}

/// The engine's copy, resolved: `drives` false leaves everything but the clock to the lines.
#[derive(Default)]
pub(super) struct Direct {
    drives: bool,
    vals: Vec<f32>,
    hours: Option<f64>,
    scene: Scene,
    tears: Option<(bool, f32)>,
    time: Option<f64>,
    lapse: [f32; 2],
    paces: Paces,
}

impl Direct {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn vals(&self) -> Option<&[f32]> {
        self.drives.then_some(&self.vals[..])
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn hours(&self) -> Option<f64> {
        if self.drives { self.hours } else { None }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn scene(&self) -> Option<&Scene> {
        self.drives.then_some(&self.scene)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn tears(&self) -> Option<(bool, f32)> {
        if self.drives { self.tears } else { None }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn time(&self) -> Option<f64> {
        self.time
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn lapse(&self) -> [f32; 2] {
        self.lapse
    }

    /// Whether the animation draws in place of the lines.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn on(&self) -> bool {
        self.drives
    }

    /// The wind that blows (its direction and its speed) while the block's own says how far it has come.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn wind_true(&self) -> Option<[f32; 3]> {
        if self.drives { self.paces.wind_true } else { None }
    }
}

/// `v` in `lo..hi`; `lo` when it is not a number.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn held(v: f32, lo: f32, hi: f32) -> f32 {
    if v >= lo { if v > hi { hi } else { v } } else { lo }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn placed(p: [f32; 2]) -> ([f64; 2], Body) {
    let (az, el) = (held(p[0], -3600.0, 3600.0) as f64, held(p[1], -90.0, 90.0) as f64);
    ([az, el], Body { dir: az_el(az, el), spin: STILL })
}

impl SkyEngine {
    /// Draw `d` instead of the lines from the next [`SkyEngine::pack`] on; false (nothing changed) for a block of the
    /// wrong length. Allocates only the first time.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_direct(&mut self, d: &DirectSky) -> bool {
        if d.vals.len() != SKY_FLOATS {
            return false;
        }
        let me = &mut self.direct;
        me.vals.clear();
        me.vals.extend_from_slice(&self.defaults);
        for f in FIELDS.iter().filter(|f| writable(f)) {
            let r = f.offset..f.offset + f.width;
            for (o, v) in me.vals[r.clone()].iter_mut().zip(&d.vals[r]) {
                match f.range {
                    Some((lo, hi)) => *o = held(*v, lo, hi),
                    None if v.is_finite() => *o = *v,
                    None => {}
                }
            }
        }
        me.paces.take(&me.vals);
        me.hours = d.hours.filter(|h| h.is_finite());
        me.scene = Scene {
            sun: d.sun.map(placed),
            moon: d.moon.map(placed),
            phase: d.phase.map(|p| if p < 0.0 { -1.0 } else { held(p, 0.0, 1.0) }),
            stars: d.stars.filter(|s| s.is_finite()).map(|s| s as f64),
            cover: d.cover.map(|c| held(c, 0.0, 1.0)),
            storm: d.storm.map(|c| held(c, 0.0, 1.0)),
            tint: d.tint.map(|t| t.map(|c| held(c, 0.0, f32::MAX))),
        };
        me.tears = d.tears.filter(|(_, seed)| seed.is_finite());
        me.drives = true;
        true
    }

    /// The lines draw again, as if [`SkyEngine::set_direct`] had never been called.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear_direct(&mut self) {
        self.direct.drives = false;
        self.direct.paces.reset();
    }

    /// Whether the animation draws in place of the lines.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn direct_on(&self) -> bool {
        self.direct.drives
    }

    /// SKY_TIME while the animation runs the sky's clock (`None`: the engine's own), and SKY_LAPSE.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_sky_clock(&mut self, time: Option<f64>, lapse: [f32; 2]) {
        // the animation counts on this machine's clock; the sky's may be the server's
        let ahead = self.ahead;
        self.direct.time = time.filter(|t| t.is_finite()).map(|t| t + ahead);
        self.direct.lapse = if lapse.iter().all(|v| v.is_finite()) { lapse } else { [0.0; 2] };
        let me = &mut self.direct;
        match me.time {
            Some(t) if me.drives => me.paces.run(&mut me.vals, t),
            _ => me.paces.reset(),
        }
    }

    /// Where the lines put the sun and the moon (azimuth and elevation, degrees) and how far the stars have turned
    /// (degrees) at game hour `hours`, with nothing placed by hand.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn bodies_at(&self, hours: f64) -> ([f32; 2], [f32; 2], f32) {
        let stars = self.stars.unwrap_or(STAR_PATH);
        (
            az_el_of(self.sun.unwrap_or(SUN_PATH).at(hours)),
            az_el_of(self.moon.map_or(MOON_PATH, |m| m.body).at(hours)),
            wrap((stars.angle + stars.spin.angle(hours)) / DEG, 360.0) as f32,
        )
    }

    /// Move the animation's sky over from the engine a rebuild replaces.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(in crate::alloy::sky) fn keep_direct(&mut self, from: &mut SkyEngine) {
        self.direct = core::mem::take(&mut from.direct);
    }
}
