//! `sky.over.<id>`: a few profile fields laid over whatever the blend draws, each overlay with a weight of its own, and
//! `sky.blend`'s own fade. An overlay eases from what it shows to what a new line says, so a body, an eclipse or an
//! aurora can be moved by small lines while the profiles under them stay as they are.

use alloc::string::String;
use alloc::vec::Vec;

use super::{blend_field, wrap};
use crate::alloy::sky::schema_gen::{FIELDS, SKY_FLOATS};
use crate::alloy::sky::{Field, timeline};

/// The most overlays held at once.
pub const MAX_OVERLAYS: usize = 16;
/// The widest field an overlay copies while it eases.
const WIDEST: usize = 384;

/// How far an ease has come at `now`: 0 at `start`, 1 from `start + fade` on; smooth, or even for `linear`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn eased(now: f64, start: f64, fade: f64, linear: bool) -> f32 {
    if fade <= 0.0 || now >= start + fade {
        return 1.0;
    }
    if now <= start {
        return 0.0;
    }
    let t = ((now - start) / fade) as f32;
    if linear { t } else { t * t * (3.0 - 2.0 * t) }
}

/// One field an overlay holds: its place in the overlay's `from` and `to`, and its weight at either end of the ease.
#[derive(Copy, Clone)]
struct Laid {
    field: usize,
    at: usize,
    w: [f32; 2],
}

/// One field's values and weight, as a line gives them.
pub(super) struct Given {
    pub field: usize,
    pub vals: Vec<f32>,
}

#[derive(Clone)]
pub(super) struct Overlay {
    pub id: String,
    /// Overlays are laid from the lowest order up, those of one order as they first came.
    pub order: f64,
    pub start: f64,
    pub fade: f64,
    pub linear: bool,
    laid: Vec<Laid>,
    from: Vec<f32>,
    to: Vec<f32>,
}

impl Overlay {
    /// The overlay `given` says, eased to from what `was` shows at `now`. A field `was` has and the line does not
    /// fades out where it stands.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn new(id: String, mut given: Vec<Given>, weight: f32, order: f64, fade: f64, linear: bool, was: Option<&Overlay>, now: f64) -> Self {
        let mut o = Overlay { id, order, start: now, fade, linear, laid: Vec::new(), from: Vec::new(), to: Vec::new() };
        // a feature's amount goes last, so the fields it fades can still ask what lay under it
        given.sort_by_key(|g| (is_amount(&FIELDS[g.field]), g.field));
        for g in &given {
            let at = o.to.len();
            o.to.extend_from_slice(&g.vals);
            let before = was.and_then(|w| w.shows(g.field, now, &mut o.from)).filter(|w| *w > 0.0);
            if before.is_none() {
                // new, or faded away: it comes in where the line puts it, not from where it last was
                o.from.truncate(at);
                o.from.extend_from_slice(&g.vals);
            }
            o.laid.push(Laid { field: g.field, at, w: [before.unwrap_or(0.0), weight] });
        }
        if let Some(was) = was.filter(|_| fade > 0.0) {
            for l in was.laid.iter().filter(|l| !given.iter().any(|g| g.field == l.field)) {
                let at = o.from.len();
                if let Some(w) = was.shows(l.field, now, &mut o.from).filter(|w| *w > 0.0) {
                    let stay = at..o.from.len();
                    o.to.extend_from_slice(&o.from[stay]);
                    o.laid.push(Laid { field: l.field, at, w: [w, 0.0] });
                } else {
                    o.from.truncate(at);
                }
            }
            o.laid.sort_by_key(|l| (is_amount(&FIELDS[l.field]), l.field));
        }
        o
    }

    /// Field `field`'s weight at `now`, its values then appended to `out`; `None` (nothing appended) when it is not here.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn shows(&self, field: usize, now: f64, out: &mut Vec<f32>) -> Option<f32> {
        let l = self.laid.iter().find(|l| l.field == field)?;
        let f = &FIELDS[field];
        let k = eased(now, self.start, self.fade, self.linear);
        let at = out.len();
        out.resize(at + f.width, 0.0);
        let r = l.at..l.at + f.width;
        blend_field(f, false, k, &self.from[r.clone()], &self.to[r], &mut out[at..]);
        Some(l.w[0] + (l.w[1] - l.w[0]) * k)
    }

    /// Lay the overlay over block `out` as it stands at `now`. Allocates nothing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn lay(&self, now: f64, out: &mut [f32]) {
        let k = eased(now, self.start, self.fade, self.linear);
        let (mut val, mut under) = ([0.0f32; WIDEST], [0.0f32; WIDEST]);
        for l in self.laid.iter() {
            let f = &FIELDS[l.field];
            let mut w = l.w[0] + (l.w[1] - l.w[0]) * k;
            if w <= 0.0 {
                continue;
            }
            // a feature the sky under this one lacks is this one's alone: its place and colours come whole, and only
            // its amount fades
            if let Some(i) = timeline::amount(f).filter(|i| *i != f.offset)
                && out[i] <= 0.0
            {
                w = 1.0;
            }
            let (r, n) = (l.at..l.at + f.width, f.width);
            blend_field(f, false, k, &self.from[r.clone()], &self.to[r], &mut val[..n]);
            let slot = &mut out[f.offset..f.offset + n];
            under[..n].copy_from_slice(slot);
            blend_field(f, false, w, &under[..n], &val[..n], slot);
        }
    }

    /// The largest weight any of its fields has at `now`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn weight(&self, now: f64) -> f32 {
        let k = eased(now, self.start, self.fade, self.linear);
        self.laid.iter().map(|l| l.w[0] + (l.w[1] - l.w[0]) * k).fold(0.0, f32::max)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn fields(&self) -> usize {
        self.laid.len()
    }
}

/// Whether `f` is the amount that fades a feature, not one of the values it fades.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_amount(f: &Field) -> bool {
    timeline::amount(f) == Some(f.offset)
}

/// `sky.blend`'s fade: the sky that drew when the line came, and how far the new pair has taken over from it.
#[derive(Clone)]
pub(super) struct Fading {
    pub from: Vec<f32>,
    pub start: f64,
    pub fade: f64,
}

/// Degrees from bearing `a` to `b` the short way round, -180..180.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn short_way(a: f64, b: f64) -> f64 {
    wrap(b - a + 180.0, 360.0) - 180.0
}

/// `a` angle degrees turned `w` of the way to `b`, the short way round, kept in the turn that `lo` begins.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn turned(a: f32, b: f32, w: f32, lo: f32) -> f32 {
    let step = short_way(a as f64, b as f64);
    let v = a as f64 + step * w as f64;
    (wrap(v - lo as f64, 360.0) + lo as f64) as f32
}

/// Every field a profile sets fits the overlay's own buffer, and the block what a frame lays over.
const _: () = {
    let mut i = 0;
    while i < FIELDS.len() {
        assert!(FIELDS[i].width <= WIDEST && FIELDS[i].offset + FIELDS[i].width <= SKY_FLOATS);
        i += 1;
    }
};
