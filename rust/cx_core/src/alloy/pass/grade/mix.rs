//! A whole look (the recipe with the LUTs it starts from), and the look between two keys of photo mode's timeline.
//!
//! The numbers run as the sky's do ([`Span::number`]), so every slider shows the moment it is. A tone's hue goes the
//! short way round the wheel, and a tone only one of two keys uses keeps that key's hue. Curves go point by point. Two
//! keys that start from different LUTs have both in the look between them, one fading out as the other fades in.

use alloc::sync::Arc;
use alloc::vec::Vec;

use super::{BaseCube, COUNT, CURVE_MAX, Curve, P_BASE, P_TONES, PARAMS, Recipe, Start, TONES};
use crate::alloy::sky::timeline::{Same, Span, Track, short_way};
use crate::math::clamp_f32;

/// The most starting LUTs one look mixes: two keys of two each.
pub const MIX_MAX: usize = 4;

/// A LUT a look starts from besides its recipe's own, and how much of it, 0 to 100.
#[derive(Clone, Debug)]
pub struct Other {
    pub start: Start,
    pub base: Option<Arc<BaseCube>>,
    pub amount: f32,
}

/// A look whole: what the bake takes, and what a key holds.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub recipe: Recipe,
    /// The LUT [`Recipe::start`] names; `None` for none, or for one that is not to be had.
    pub base: Option<Arc<BaseCube>>,
    /// Only between two keys that start from different LUTs, and in a key made there.
    pub others: Vec<Other>,
}

impl Same for Look {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn same(&self, o: &Self) -> bool {
        let alike = |(a, b): (&Other, &Other)| a.start == b.start && a.amount == b.amount && a.base.is_some() == b.base.is_some();
        self.recipe == o.recipe
            && self.base.is_some() == o.base.is_some()
            && self.others.len() == o.others.len()
            && self.others.iter().zip(&o.others).all(alike)
    }
}

impl Look {
    /// How much of the LUT `start` is in it, 0 to 100.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn amount_of(&self, start: &Start) -> f32 {
        if self.recipe.start.as_ref() == Some(start) {
            return self.recipe.v[P_BASE];
        }
        self.others.iter().find(|o| o.start == *start).map_or(0.0, |o| o.amount)
    }

    /// Takes `o`'s values into this one's own memory.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn copy(&mut self, o: &Look) {
        self.recipe.clone_from(&o.recipe);
        self.base.clone_from(&o.base);
        self.others.clone_from(&o.others);
    }

    /// The LUTs it starts from: the recipe's own first.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn starts(&self) -> impl Iterator<Item = (&Start, &Option<Arc<BaseCube>>)> {
        let own = self.recipe.start.iter().map(|s| (s, &self.base));
        own.chain(self.others.iter().map(|o| (&o.start, &o.base)))
    }

    /// The names of the starting LUTs it has no cube for.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn wanting(&self) -> impl Iterator<Item = &Start> {
        self.starts().filter(|(_, b)| b.is_none()).map(|(s, _)| s)
    }

    /// Gives it the cube of the starting LUT `start` where it has none.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn give(&mut self, start: &Start, cube: &Arc<BaseCube>) {
        if self.recipe.start.as_ref() == Some(start) && self.base.is_none() {
            self.base = Some(cube.clone());
        }
        for o in self.others.iter_mut().filter(|o| o.start == *start && o.base.is_none()) {
            o.base = Some(cube.clone());
        }
    }
}

/// The curve `w` (0 to 1) of the way from `a` to `b`: point by point, or where they have different points, at those of
/// the one with more.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn curve_between(a: &Curve, b: &Curve, w: f32) -> Curve {
    if w <= 0.0 || a == b {
        return *a;
    }
    if w >= 1.0 {
        return *b;
    }
    let mut out = if a.n >= b.n { *a } else { *b };
    let slopes: [[f32; CURVE_MAX]; 2] = [a.slopes(), b.slopes()];
    for i in 0..out.n {
        let ends = if a.n == b.n {
            [a.p[i], b.p[i]]
        } else {
            let x = out.p[i][0];
            [[x, a.at(&slopes[0], x)], [x, b.at(&slopes[1], x)]]
        };
        out.p[i] = [0, 1].map(|c| clamp_f32(ends[0][c] + (ends[1][c] - ends[0][c]) * w, 0.0, 1.0));
    }
    out
}

/// Whether number `i` is a tone's hue.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_hue(i: usize) -> bool {
    (P_TONES..P_TONES + 3 * TONES).contains(&i) && (i - P_TONES) % 3 == 0
}

/// Tone hue `i` in the span, the short way round; a key with none of the colour has no say in it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn hue_between(s: &Span<'_, Look>, i: usize) -> f64 {
    let (a, b) = (&s.a.state.recipe.v, &s.b.state.recipe.v);
    if a[i + 1] == 0.0 {
        return b[i] as f64;
    }
    if b[i + 1] == 0.0 {
        return a[i] as f64;
    }
    let deg = a[i] as f64 + s.turned(|k| k.recipe.v[i] as f64, short_way);
    if deg < 0.0 { deg + 360.0 } else if deg >= 360.0 { deg - 360.0 } else { deg }
}

/// The look at moment `t` of `track`, into `out`'s own memory; false with no keys. `ring` is a looping timeline's length.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn look_at(track: &Track<Look>, t: f64, ring: Option<f64>, out: &mut Look) -> bool {
    let Some(s) = track.span(t, ring) else { return false };
    let (a, b) = (&s.a.state, &s.b.state);
    let w = s.part() as f32;
    if s.secs <= 0.0 || w <= 0.0 {
        out.copy(a);
        return true;
    }
    if w >= 1.0 {
        out.copy(b);
        return true;
    }
    for (i, p) in PARAMS.iter().enumerate().take(COUNT) {
        let v = if is_hue(i) { hue_between(&s, i) } else { s.number(|k| k.recipe.v[i] as f64) };
        out.recipe.v[i] = clamp_f32(v as f32, p.lo, p.hi);
    }
    for (c, o) in out.recipe.curves.iter_mut().enumerate() {
        *o = curve_between(&a.recipe.curves[c], &b.recipe.curves[c], w);
    }
    // the nearer key's own LUT is the look's, so an edit made here goes on from it; the rest beside it
    let (near, far) = if w < 0.5 { (a, b) } else { (b, a) };
    let own = if near.recipe.start.is_some() { near } else { far };
    out.recipe.start.clone_from(&own.recipe.start);
    out.base.clone_from(&own.base);
    out.others.clear();
    let Some(first) = &own.recipe.start else { return true };
    let amount = |x: &Start| clamp_f32(s.number(|k| k.amount_of(x) as f64) as f32, 0.0, 100.0);
    out.recipe.v[P_BASE] = amount(first);
    for (start, base) in a.starts().chain(b.starts()) {
        let new = start != first && !out.others.iter().any(|o| o.start == *start);
        if new && out.others.len() + 1 < MIX_MAX {
            out.others.push(Other { start: start.clone(), base: base.clone(), amount: amount(start) });
        }
    }
    true
}

#[cfg(test)]
#[path = "mix_tests.rs"]
mod tests;
