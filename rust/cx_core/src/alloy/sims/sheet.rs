//! A strand as wide as a cloak, worn on the shoulders (docs/spec/dangly-motions.md, section 5c).
//!
//! Its joints are few, one or two chains down the middle of the cloth, and a leg comes through well beside them. So the cloth is looked at where a limb
//! is: along the line down the sheet that lies over it, from joint to joint, and as far from the joints as the cloth itself is there. What is done about
//! it is what a cloak that swings does ([`super::cloak`]), and the joints are moved by it.

use super::cloak::{Capsule, PARTS, V3, lerp, nearest, out_of};
use super::dangly::{dangly_arc_xyzw, mat4_transform_normal};
use super::types::{DANGLY_MAX_COLUMNS, DANGLY_MAX_SEGMENTS, Mat4F, QuatXyzw, Vec3F};
use crate::alloy::db::arena::layout::sqrt;
use crate::math::{clamp_f32, max_f32, min_f32, quat_transform, v3_add, v3_cross, v3_dot, v3_scale, v3_sub};

/// How many places across the cloth its own shape is known at, and down it: every end of a segment.
pub const ACROSS: usize = 7;
pub const DOWN: usize = DANGLY_MAX_SEGMENTS + 1;

/// The cloth at rest, as its joints do not say it. In the node's own space.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Shape {
    /// From one edge to the other, and the way that is across both that and the chains, which is as long as 1.
    pub across: Vec3F,
    pub out: Vec3F,
    /// How far that way the cloth lies from the plane of its joints.
    pub deep: [[f32; ACROSS]; DOWN],
}

impl Shape {
    /// The one that those numbers are, in the order they lie in it, when they are as many.
    pub fn of(numbers: &[f32]) -> Option<Self> {
        let (&[x, y, z, u, v, w], deep) = numbers.split_first_chunk()?;
        let (rows, []) = deep.as_chunks() else { return None };
        Some(Self { across: vec3([x, y, z]), out: vec3([u, v, w]), deep: rows.try_into().ok()? })
    }
}

/// Where the joints of a sheet hang.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Grid {
    /// The middle of what does not move, which every chain begins as high as.
    pub anchor: V3,
    /// The ways down and across, as long as 1, and how long and wide it is.
    pub hang: V3,
    pub lateral: V3,
    pub length: f32,
    pub width: f32,
    /// How far across one edge is from [`Self::anchor`].
    pub from: f32,
    pub segments: u32,
}

/// How `places`, the vertices of such a cloth, lie about its joints: at each of the places that are kept, as those near it do.
pub fn shape(places: &[Vec3F], g: &Grid) -> Shape {
    let out = v3_cross(g.hang, g.lateral);
    let mut to = Shape { across: vec3(v3_scale(g.lateral, g.width)), out: vec3(out), deep: [[0.0; ACROSS]; DOWN] };
    let tall = g.length / (g.segments.max(1) as f32);
    for (j, row) in to.deep.iter_mut().enumerate() {
        for (k, deep) in row.iter_mut().enumerate() {
            let (side, down) = (g.from + g.width * k as f32 / (ACROSS - 1) as f32, tall * j.min(g.segments as usize) as f32);
            let (mut sum, mut all) = (0.0, 0.0);
            for p in places {
                let d = v3_sub(arr(*p), g.anchor);
                let (x, y) = (v3_dot(d, g.lateral) - side, v3_dot(d, g.hang) - down);
                // (two centimetres away counts a fourth of what lies right there)
                let near = 1.0 / (x * x + y * y + 4e-4);
                let w = near * near;
                if w.is_finite() {
                    (sum, all) = (sum + w * v3_dot(d, out), all + w);
                }
            }
            *deep = if all > 0.0 && sum.is_finite() { sum / all } else { 0.0 };
        }
    }
    to
}

/// What a sheet is kept out of, besides the capsules themselves.
#[derive(Clone, Copy, Debug)]
pub struct Sheet<'a> {
    pub shape: &'a Shape,
    /// By capsule, whether it is a leg: the cloth is out of those wherever it hangs, and goes to where `back` says. Anything else gives way to where
    /// the cloth hangs at rest.
    pub firm: u32,
    pub back: V3,
    /// Where the capsules were a frame ago. None when they did not move, or are others.
    pub was: Option<(&'a [Vec3F], &'a [Vec3F])>,
}

/// The joints of a sheet in a piece of a step.
pub(super) struct Hangs<'a> {
    pub columns: usize,
    pub segments: usize,
    /// How its node is turned, and how large it is.
    pub turned: &'a Mat4F,
    pub scale: f32,
    /// Where they were before, and where they are at rest.
    pub old: &'a [Vec3F],
    pub rest: &'a [Vec3F],
}

/// A line down the sheet: between which chains and how far from one to the other, how much further to the side as a share of the whole width, and where
/// that is from edge to edge.
struct Line {
    c: usize,
    d: usize,
    t: f32,
    aside: f32,
    u: f32,
}

impl Line {
    fn at(u: f32, columns: usize) -> Self {
        let k = u * columns as f32 - 0.5;
        let on = clamp_f32(k, 0.0, (columns - 1) as f32);
        let c = (on as usize).min(columns.saturating_sub(2));
        Self { c, d: (c + 1).min(columns - 1), t: on - c as f32, aside: (k - on) / columns as f32, u }
    }

    fn deep(&self, s: &Shape, j: usize) -> f32 {
        let k = self.u * (ACROSS - 1) as f32;
        let c = (k as usize).min(ACROSS - 2);
        let row = &s.deep[j.min(DOWN - 1)];
        row[c] + (row[c + 1] - row[c]) * (k - c as f32)
    }
}

/// What the squares of two shares come to at the least, when they are of one segment: nothing under it moves its one free end further for what is near
/// the other, which is pinned.
const LEAST: f32 = 0.5;

/// Moves the joints `x` so that the cloth is out of the capsules `(a, b, r)`, or on its way out, over the piece of a step from `from` to `to` of it that
/// takes `h`; what was moved is added to `shove`.
pub(super) fn keeps_out(s: &Sheet, g: &Hangs, (a, b, r): (&[Vec3F], &[Vec3F], &[f32]), [from, to]: [f32; 2], h: f32, x: &mut [Vec3F], shove: &mut [Vec3F]) {
    let (columns, segments) = (g.columns.clamp(1, DANGLY_MAX_COLUMNS), g.segments.clamp(1, DANGLY_MAX_SEGMENTS));
    let joint = |c: usize, j: usize| c * (segments + 1) + j;
    let n = columns * (segments + 1);
    if x.len() < n || shove.len() < n || g.old.len() < n || g.rest.len() < n {
        return;
    }
    let way = |v: Vec3F| v3_scale(arr(mat4_transform_normal(v, g.turned)), g.scale);
    let hangs = (way(s.shape.across), way(s.shape.out));
    let (across, out) = hangs;
    let wide = v3_dot(across, across);
    if !(wide > 1e-6) {
        return;
    }
    // (by chain and segment, which way the cloth goes across and out of it as it hangs now)
    let mut ways = [[(across, out); DANGLY_MAX_SEGMENTS]; DANGLY_MAX_COLUMNS];
    for (c, ways) in ways.iter_mut().enumerate().take(columns) {
        for (j, way) in ways.iter_mut().enumerate().take(segments) {
            let bone = |x: &[Vec3F]| vec3(v3_sub(arr(x[joint(c, j + 1)]), arr(x[joint(c, j)])));
            let QuatXyzw { x, y, z, w } = dangly_arc_xyzw(bone(g.rest), bone(x));
            *way = (quat_transform([x, y, z, w], across), quat_transform([x, y, z, w], out));
        }
    }
    for i in 0..a.len().min(b.len()).min(r.len()) {
        let (a1, b1) = (arr(a[i]), arr(b[i]));
        let (a0, b0) = s.was.and_then(|(p, q)| Some((arr(*p.get(i)?), arr(*q.get(i)?)))).unwrap_or((a1, b1));
        let limb = Capsule { a: lerp(a0, a1, to), b: lerp(b0, b1, to), r: r[i], firm: s.firm >> i & 1 != 0, solid: false };
        let before = (lerp(a0, a1, from), lerp(b0, b1, from));
        let (goes, slack) = (v3_sub(limb.b, limb.a), limb.r / sqrt(wide));
        let long = max_f32(v3_dot(goes, goes), 1e-12);
        for j in 1..=segments {
            // (by the collar it lies on the shoulders and arms as it was made to, and only a lever would lift it off them)
            if j == 1 && !limb.firm {
                continue;
            }
            // How far across it is beside this piece of the cloth, as the nearest chain has it. (Two that hang differently do not agree on whose it is, so
            // nobody but the nearest is asked. And a leg is long: cloth that swings to the side is over another part of it at the hem than at its middle.)
            let (mut c, mut u, mut off) = (0, 0.0, f32::INFINITY);
            for k in 0..columns {
                let (root, end) = (arr(x[joint(k, j - 1)]), arr(x[joint(k, j)]));
                let beside = lerp(limb.a, limb.b, clamp_f32(v3_dot(v3_sub(lerp(root, end, 0.5), limb.a), goes) / long, 0.0, 1.0));
                let side = v3_dot(v3_sub(beside, root), ways[k][j - 1].0) / wide;
                if side * side < off {
                    (c, u, off) = (k, (k as f32 + 0.5) / columns as f32 + side, side * side);
                }
            }
            if !(u > -slack && u < 1.0 + slack) {
                continue;
            }
            let (wide_way, out) = ways[c][j - 1];
            let u = clamp_f32(u, 0.0, 1.0);
            let l = Line::at(u, columns);
            let on = |x: &[Vec3F], j: usize| lerp(arr(x[joint(l.c, j)]), arr(x[joint(l.d, j)]), l.t);
            let off = |(across, out): (V3, V3), j: usize| v3_add(v3_scale(across, l.aside), v3_scale(out, l.deep(s.shape, j)));
            let (p, q) = (v3_add(on(x, j - 1), off((wide_way, out), j - 1)), v3_add(on(x, j), off((wide_way, out), j)));
            let (along, t) = nearest(p, q, limb.a, limb.b);
            let (at, spot) = (lerp(p, q, along), lerp(limb.a, limb.b, t));
            let rest = lerp(v3_add(on(g.rest, j - 1), off(hangs, j - 1)), v3_add(on(g.rest, j), off(hangs, j)), along);
            let Some(by) = out_of(&limb, spot, at, rest, s.back) else { continue };
            let deep = sqrt(v3_dot(by, by));
            if !(deep > 1e-6) {
                continue;
            }
            let way = v3_scale(by, 1.0 / deep);
            // what came in just now goes at once, and what was in there before not faster than somebody would pull it out
            let went = v3_dot(v3_sub(spot, lerp(before.0, before.1, t)), way);
            let came = v3_dot(v3_sub(lerp(on(g.old, j - 1), on(g.old, j), along), lerp(on(x, j - 1), on(x, j), along)), way);
            let by = v3_scale(way, min_f32(deep, max_f32(went + came, 0.0) + PARTS * h));
            let above = if j == 1 { 0.0 } else { 1.0 - along };
            let share = [(l.c, j - 1, (1.0 - l.t) * above), (l.d, j - 1, l.t * above), (l.c, j, (1.0 - l.t) * along), (l.d, j, l.t * along)];
            let all = max_f32(share.iter().map(|s| s.2 * s.2).sum(), LEAST);
            for (c, j, w) in share {
                if w > 0.0 {
                    let (k, by) = (joint(c, j), v3_scale(by, w / all));
                    (x[k], shove[k]) = (vec3(v3_add(arr(x[k]), by)), vec3(v3_add(arr(shove[k]), by)));
                }
            }
        }
    }
    // A chain is as long as it was. What that takes is a part of the push: left to the next piece of the step it would be speed.
    for (c, j) in (0..columns).flat_map(|c| (1..=segments).map(move |j| (c, j))) {
        let (up, at) = (joint(c, j - 1), joint(c, j));
        let (is, was) = (v3_sub(arr(x[at]), arr(x[up])), v3_sub(arr(g.rest[at]), arr(g.rest[up])));
        let (is2, was2) = (v3_dot(is, is), v3_dot(was, was));
        if is2 > 1e-12 && is2.is_finite() && was2.is_finite() {
            let by = v3_scale(is, sqrt(was2 / is2) - 1.0);
            (x[at], shove[at]) = (vec3(v3_add(arr(x[at]), by)), vec3(v3_add(arr(shove[at]), by)));
        }
    }
}

fn arr(v: Vec3F) -> V3 {
    [v.x, v.y, v.z]
}

fn vec3([x, y, z]: V3) -> Vec3F {
    Vec3F { x, y, z }
}

#[cfg(test)]
mod tests;
