//! The faces that one hanging cloth may touch: of what stands around it, those a joint hangs in front of and may reach, and how near each joint
//! may come before a vertex it carries is through.

use alloc::boxed::Box;
use alloc::vec;

use super::sorted::sort_with;
use crate::alloy::db::skins::{least, most, placed};
use crate::alloy::db::transforms::{Mat, V3, abs, sub};
use crate::alloy::sims::{DANGLY_COLLIDER_EDGE_SLACK, DANGLY_MAX_FACES, DANGLY_MAX_JOINTS, DANGLY_MAX_PAIRS, Vec4F};
use crate::math::{max_f32, min_f32, sqrt_f32};

/// The gap a joint's nearest vertex keeps from a face unless it was made nearer, and how far behind a face a vertex may rest and still hold its
/// joint back: one deeper was made inside it. In metres.
pub const SKIN: f32 = 0.01;
const REST_SLOP: f32 = 0.02;
/// Faces and pairs a search holds before the nearest are kept, and the vertices it asks of a cloth. A vertex past them holds no joint back; the
/// joint itself still does.
pub const FACES: usize = 1024;
pub const PAIRS: usize = 8192;
pub const VERTS: usize = 4096;

/// What a cloth keeps clear of: faces, each a plane and its three edges, and by joint a run of pairs of a face and the least distance from it.
#[derive(Clone, Debug)]
#[repr(C)]
pub struct Faces {
    pub plane: [Vec4F; DANGLY_MAX_FACES],
    pub edges: [[Vec4F; DANGLY_MAX_FACES]; 3],
    pub first: [i32; DANGLY_MAX_JOINTS],
    pub count: [i32; DANGLY_MAX_JOINTS],
    pub pair_face: [i32; DANGLY_MAX_PAIRS],
    pub pair_clear: [f32; DANGLY_MAX_PAIRS],
    pub faces: i32,
    pub pairs: i32,
}

impl Faces {
    pub const NONE: Self = {
        let none = Vec4F { x: 0.0, y: 0.0, z: 0.0, w: 0.0 };
        Self {
            plane: [none; DANGLY_MAX_FACES],
            edges: [[none; DANGLY_MAX_FACES]; 3],
            first: [0; DANGLY_MAX_JOINTS],
            count: [0; DANGLY_MAX_JOINTS],
            pair_face: [0; DANGLY_MAX_PAIRS],
            pair_clear: [0.0; DANGLY_MAX_PAIRS],
            faces: 0,
            pairs: 0,
        }
    };
}

/// A cloth as a search needs it: its joints at rest, and which of its vertices each carries.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hangs<'a> {
    pub rest: &'a [V3],
    pub parent: &'a [i32],
    pub bone_joint: &'a [i32],
    pub verts: &'a [V3],
    pub weights: &'a [[f32; 4]],
    /// Four to a vertex.
    pub bones: &'a [u16],
}

#[derive(Clone, Copy, Default)]
struct Joint {
    at: V3,
    root: V3,
    reach: f32,
    /// Its run of [`Near::verts`].
    first: usize,
    end: usize,
}

/// Eight joints side by side, for a face is asked of all of them: where each is and its root, and how far from that it may come, with the box of it.
/// A place that no joint has, or one that does not reach, has a box of no numbers, which nothing touches.
#[derive(Clone, Copy)]
struct Eight {
    at: [[f32; 8]; 3],
    root: [[f32; 8]; 3],
    r: [f32; 8],
    lo: [[f32; 8]; 3],
    hi: [[f32; 8]; 3],
}

impl Eight {
    const NONE: Self = Self { at: [[0.0; 8]; 3], root: [[0.0; 8]; 3], r: [0.0; 8], lo: [[f32::NAN; 8]; 3], hi: [[f32::NAN; 8]; 3] };

    /// How far each hangs in front of the plane `n`, `d` of a face in the box from `lo` to `hi`, and no number for one that is behind it or does not reach it.
    #[inline(always)]
    fn before(&self, n: V3, d: f32, lo: V3, hi: V3) -> [f32; 8] {
        core::array::from_fn(|i| {
            let far = abs(dot(n, [0, 1, 2].map(|k| self.root[k][i])) + d) > self.r[i];
            let met = (0..3).fold(true, |met, k| met & (lo[k] <= self.hi[k][i]) & (hi[k] >= self.lo[k][i]));
            let s = dot(n, [0, 1, 2].map(|k| self.at[k][i])) + d;
            if !far & met & !(s < 0.0) { s } else { f32::NAN }
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Face {
    plane: Vec4F,
    corners: [V3; 3],
    key: f32,
    keep: i32,
}

#[derive(Clone, Copy, Default)]
struct Pair {
    joint: u32,
    face: u32,
    clear: f32,
    room: f32,
}

const EIGHTS: usize = DANGLY_MAX_JOINTS.div_ceil(8);

/// A search, with room for one at a time.
pub struct Near {
    joints: [Joint; DANGLY_MAX_JOINTS],
    eights: [Eight; EIGHTS],
    nj: usize,
    /// The vertices, those of each joint together.
    verts: Box<[V3]>,
    faces: Box<[Face]>,
    faces_n: usize,
    pairs: Box<[Pair]>,
    pairs_n: usize,
    keys: Box<[f32]>,
    order: Box<[i32]>,
    /// All the joints may reach.
    pub lo: V3,
    pub hi: V3,
    /// Faces, pairs and vertices there was no room for.
    pub dropped: i32,
}

impl Default for Near {
    fn default() -> Self {
        Self {
            joints: [Joint::default(); DANGLY_MAX_JOINTS],
            eights: [Eight::NONE; EIGHTS],
            nj: 0,
            verts: vec![[0.0; 3]; VERTS].into(),
            faces: vec![Face::default(); FACES].into(),
            faces_n: 0,
            pairs: vec![Pair::default(); PAIRS].into(),
            pairs_n: 0,
            keys: vec![0.0; PAIRS].into(),
            order: vec![0; PAIRS].into(),
            lo: [0.0; 3],
            hi: [0.0; 3],
            dropped: 0,
        }
    }
}

/// `Vector3.Dot`, which adds a fourth lane of nought: it never comes to a negative one.
#[inline(always)]
fn dot(a: V3, b: V3) -> f32 {
    crate::alloy::db::transforms::dot(a, b) + 0.0
}

#[inline(always)]
fn len(v: V3) -> f32 {
    sqrt_f32(dot(v, v))
}

#[inline(always)]
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline(always)]
pub fn touch(alo: V3, ahi: V3, blo: V3, bhi: V3) -> bool {
    (0..3).all(|k| alo[k] <= bhi[k] && ahi[k] >= blo[k])
}

/// The plane through the edge from `a` to `b` that looks into a face with normal `n`, which goes round it against the clock.
fn edge(n: V3, a: V3, b: V3) -> Vec4F {
    let m = cross(n, sub(b, a));
    let l = len(m);
    let m = if l > 1e-12 { m.map(|c| c / l) } else { [0.0; 3] };
    Vec4F { x: m[0], y: m[1], z: m[2], w: -dot(m, a) }
}

/// The bits that are set, from the lowest on.
#[inline(always)]
fn each(mut of: u32) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let at = of.trailing_zeros();
        of &= of.wrapping_sub(1);
        (at < u32::BITS).then_some(at as usize)
    })
}

impl Near {
    /// Begins a search for `c`, which hangs at `world`. False when nothing of it moves.
    pub fn begin(&mut self, c: &Hangs, world: &Mat) -> bool {
        (self.faces_n, self.pairs_n, self.dropped, self.nj) = (0, 0, 0, 0);
        let nj = c.rest.len();
        let scale = len([world[0], world[1], world[2]]);
        if nj == 0 || nj > DANGLY_MAX_JOINTS || c.parent.len() < nj || !(scale > 1e-6) {
            return false;
        }
        (self.lo, self.hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for j in 0..nj {
            let at = placed(c.rest[j], world);
            let Some(up) = usize::try_from(c.parent[j]).ok().filter(|&up| up < j) else {
                self.joints[j] = Joint { at, root: at, ..Joint::default() };
                continue;
            };
            let Joint { root, reach, .. } = self.joints[up];
            let reach = reach + len(sub(c.rest[j], c.rest[up])) * scale;
            self.joints[j] = Joint { at, root, reach, ..Joint::default() };
            let r = reach + SKIN + DANGLY_COLLIDER_EDGE_SLACK;
            self.lo = least(self.lo, root.map(|v| v - r));
            self.hi = most(self.hi, root.map(|v| v + r));
        }
        if self.lo[0] > self.hi[0] {
            return false;
        }
        self.nj = nj;
        self.eights = [Eight::NONE; EIGHTS];
        for (j, joint) in self.joints[..nj].iter().enumerate() {
            let (eight, i) = (&mut self.eights[j / 8], j % 8);
            let r = joint.reach + SKIN + DANGLY_COLLIDER_EDGE_SLACK;
            eight.r[i] = r;
            for k in 0..3 {
                (eight.at[k][i], eight.root[k][i]) = (joint.at[k], joint.root[k]);
                if joint.reach > 0.0 {
                    (eight.lo[k][i], eight.hi[k][i]) = (joint.root[k] - r, joint.root[k] + r);
                }
            }
        }
        self.carried(c, world);
        true
    }

    /// Which vertices each joint carries, and where they are at rest.
    fn carried(&mut self, c: &Hangs, world: &Mat) {
        let nv = c.verts.len().min(c.weights.len()).min(c.bones.len() / 4);
        let joint = |v: usize, e: usize| {
            let b = usize::from(c.bones[v * 4 + e]);
            if !(c.weights[v][e] > 0.0) || b == 0 {
                return None;
            }
            c.bone_joint.get(b).and_then(|&j| usize::try_from(j).ok()).filter(|&j| j < self.nj)
        };
        let all = || (0..nv).flat_map(|v| (0..4).map(move |e| (v, e))).filter_map(|(v, e)| Some((v, joint(v, e)?)));
        let (mut count, mut n) = ([0; DANGLY_MAX_JOINTS], 0);
        for (_, j) in all() {
            if n < VERTS {
                count[j] += 1;
            }
            n += 1;
        }
        let (mut next, mut at) = ([0; DANGLY_MAX_JOINTS], 0);
        for j in 0..self.nj {
            next[j] = at;
            at += count[j];
        }
        let firsts = next;
        for (v, j) in all().take(VERTS) {
            self.verts[next[j]] = placed(c.verts[v], world);
            next[j] += 1;
        }
        for j in 0..self.nj {
            (self.joints[j].first, self.joints[j].end) = (firsts[j], next[j]);
        }
        self.dropped += n.saturating_sub(VERTS) as i32;
    }

    /// There is no room for another face or pair: whoever offers them may stop.
    pub fn full(&self) -> bool {
        self.faces_n >= FACES || self.pairs_n >= PAIRS
    }

    /// Offers a face, which goes round against the clock. It is kept for every joint that hangs in front of it and may reach it; of the vertices
    /// the joint carries, those that were not made inside it say how near it may come.
    pub fn offer(&mut self, a: V3, b: V3, c: V3) {
        if self.nj == 0 {
            return;
        }
        let g = cross(sub(b, a), sub(c, a));
        let l = len(g);
        if !(l > 1e-8) {
            return;
        }
        let n = g.map(|c| c / l);
        let d = -dot(n, a);
        let (lo, hi) = (least(a, least(b, c)), most(a, most(b, c)));
        if !touch(lo, hi, self.lo, self.hi) {
            return;
        }
        // (none for a joint that does not mind it)
        let mut near = [[f32::NAN; 8]; EIGHTS];
        let mut minds = 0u32;
        for (k, (near, eight)) in near.iter_mut().zip(&self.eights[..self.nj.div_ceil(8)]).enumerate() {
            *near = eight.before(n, d, lo, hi);
            minds |= (0..8).fold(0, |all, i| all | u32::from(!near[i].is_nan()) << i) << (8 * k);
        }
        if minds == 0 {
            return;
        }
        let near = near.as_flattened_mut();
        for j in each(minds) {
            let Joint { first, end, .. } = self.joints[j];
            for &v in &self.verts[first..end] {
                let s = dot(n, v) + d;
                if s >= -REST_SLOP && s < near[j] {
                    near[j] = s;
                }
            }
        }
        let (mut f, mut key) = (None, f32::MAX);
        for j in each(minds) {
            let f = match f {
                Some(f) => f,
                None if self.faces_n >= FACES => {
                    self.dropped += 1;
                    return;
                }
                None => {
                    self.faces[self.faces_n] = Face { plane: Vec4F { x: n[0], y: n[1], z: n[2], w: d }, corners: [a, b, c], ..Face::default() };
                    self.faces_n += 1;
                    *f.insert(self.faces_n - 1)
                }
            };
            if self.pairs_n >= PAIRS {
                self.dropped += 1;
                break;
            }
            let room = max_f32(0.0, near[j] - SKIN);
            self.pairs[self.pairs_n] = Pair { joint: j as u32, face: f as u32, clear: dot(n, self.joints[j].at) + d - room, room };
            self.pairs_n += 1;
            key = min_f32(key, room);
        }
        if let Some(f) = f {
            self.faces[f].key = key;
        }
    }

    /// Writes what was found: where it is too much, the faces and the pairs that a joint is nearest to.
    pub fn finish(&mut self, to: &mut Faces) {
        let (found, mut nf) = (self.faces_n, self.faces_n);
        for (f, face) in self.faces[..found].iter_mut().enumerate() {
            face.keep = f as i32;
        }
        if nf > DANGLY_MAX_FACES {
            for (f, face) in self.faces[..found].iter().enumerate() {
                (self.keys[f], self.order[f]) = (face.key, f as i32);
            }
            sort_with(&mut self.keys[..found], &mut self.order[..found]);
            for (k, &f) in self.order[..found].iter().enumerate() {
                self.faces[f as usize].keep = if k < DANGLY_MAX_FACES { k as i32 } else { -1 };
            }
            self.dropped += (found - DANGLY_MAX_FACES) as i32;
            nf = DANGLY_MAX_FACES;
        }
        for face in &self.faces[..found] {
            let Ok(k) = usize::try_from(face.keep) else { continue };
            let ([a, b, c], n) = (face.corners, [face.plane.x, face.plane.y, face.plane.z]);
            to.plane[k] = face.plane;
            for (edges, (from, to)) in to.edges.iter_mut().zip([(a, b), (b, c), (c, a)]) {
                edges[k] = edge(n, from, to);
            }
        }
        to.faces = nf as i32;

        let mut np = 0;
        for k in 0..self.pairs_n {
            if self.faces[self.pairs[k].face as usize].keep >= 0 {
                self.order[np] = k as i32;
                np += 1;
            }
        }
        if np > DANGLY_MAX_PAIRS {
            for (key, &k) in self.keys.iter_mut().zip(&self.order[..np]) {
                *key = self.pairs[k as usize].room;
            }
            sort_with(&mut self.keys[..np], &mut self.order[..np]);
            self.dropped += (np - DANGLY_MAX_PAIRS) as i32;
            np = DANGLY_MAX_PAIRS;
        }
        to.count = [0; DANGLY_MAX_JOINTS];
        for &k in &self.order[..np] {
            to.count[self.pairs[k as usize].joint as usize] += 1;
        }
        let mut at = 0;
        for (first, count) in to.first.iter_mut().zip(&to.count) {
            *first = at;
            at += count;
        }
        let mut next = to.first;
        for &k in &self.order[..np] {
            let p = self.pairs[k as usize];
            let at = &mut next[p.joint as usize];
            to.pair_face[*at as usize] = self.faces[p.face as usize].keep;
            to.pair_clear[*at as usize] = p.clear;
            *at += 1;
        }
        to.pairs = np as i32;
    }
}

/// The corners of a box `lo` to `hi` under `m`: the box around them.
pub fn box_under(lo: V3, hi: V3, m: &Mat) -> (V3, V3) {
    let (mut to_lo, mut to_hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for c in 0..8 {
        let v = placed(core::array::from_fn(|k| if c >> k & 1 == 0 { lo[k] } else { hi[k] }), m);
        (to_lo, to_hi) = (least(to_lo, v), most(to_hi, v));
    }
    (to_lo, to_hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    const HERE: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

    /// What a strand of four joints that hangs down half a metre at a time in the plane y = 0 keeps clear of. Each joint carries a vertex beside
    /// it, `off` from it.
    fn kept(off: V3, offer: impl FnOnce(&mut Near)) -> (Faces, i32) {
        let rest: Vec<V3> = (0..4).map(|j| [0.0, 0.0, -0.5 * j as f32]).collect();
        let verts: Vec<V3> = rest.iter().map(|r| [r[0] + off[0], r[1] + off[1], r[2] + off[2]]).collect();
        let bones: Vec<u16> = (0..4).flat_map(|j| [j + 1, 0, 0, 0]).collect();
        let c = Hangs { rest: &rest, parent: &[-1, 0, 1, 2], bone_joint: &[-1, 0, 1, 2, 3], verts: &verts, weights: &[[1.0, 0.0, 0.0, 0.0]; 4], bones: &bones };
        let mut near = Near::default();
        assert!(near.begin(&c, &HERE));
        offer(&mut near);
        let mut to = Faces::NONE;
        near.finish(&mut to);
        (to, near.dropped)
    }

    /// A wall of 6 by 4 metres in the plane y = `y` whose front looks along y when `front`, and against it otherwise.
    fn wall(near: &mut Near, y: f32, front: bool) {
        let [a, b, c, d] = [[-3.0, y, -3.0], [3.0, y, -3.0], [3.0, y, 1.0], [-3.0, y, 1.0]];
        if front {
            near.offer(a, c, b);
            near.offer(a, d, c);
        } else {
            near.offer(a, b, c);
            near.offer(a, c, d);
        }
    }

    #[test]
    fn a_cloth_keeps_a_centimetre_from_the_wall_it_hangs_at() {
        let (to, dropped) = kept([0.0; 3], |n| wall(n, -0.03, true));
        // (the first joint is its root and never moves)
        assert_eq!((to.faces, to.pairs, to.count[0], dropped), (2, 6, 0, 0));
        assert_eq!((to.plane[0].y, to.plane[1].y), (1.0, 1.0));
        for &clear in &to.pair_clear[..6] {
            assert!((clear - 0.01).abs() < 1e-5, "{clear}");
        }
    }

    #[test]
    fn what_it_hangs_behind_or_never_reaches_is_no_wall() {
        // the wall's back, a face behind which it hangs, a floor below its reach, and a wall too far off
        assert_eq!(kept([0.0; 3], |n| wall(n, -0.03, false)).0.faces, 0);
        assert_eq!(kept([0.0; 3], |n| wall(n, 0.03, true)).0.faces, 0);
        assert_eq!(kept([0.0; 3], |n| n.offer([-3.0, -3.0, -2.0], [3.0, -3.0, -2.0], [0.0, 3.0, -2.0])).0.faces, 0);
        assert_eq!(kept([0.0; 3], |n| wall(n, -2.0, true)).0.faces, 0);
    }

    /// A face that lies slantwise may share a box with what the cloth reaches and be further off than that.
    #[test]
    fn how_far_it_reaches_is_measured_to_the_face() {
        let slant = |far: f32| {
            let d = far * core::f32::consts::SQRT_2;
            kept([0.0; 3], |n| n.offer([d, 0.0, -4.0], [d, 0.0, 4.0], [0.0, d, 0.0])).0.faces + kept([0.0; 3], |n| n.offer([d, 0.0, 4.0], [d, 0.0, -4.0], [0.0, d, 0.0])).0.faces
        };
        assert_eq!((slant(1.4), slant(1.9)), (1, 0));
    }

    #[test]
    fn one_twice_as_large_reaches_twice_as_far() {
        let (rest, twice) = ([[0.0; 3], [0.0, 0.0, -1.0]], [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let c = Hangs { rest: &rest, parent: &[-1, 0], ..Hangs::default() };
        for (world, faces) in [(&HERE, 0), (&twice, 1)] {
            let (mut near, mut to) = (Near::default(), Faces::NONE);
            assert!(near.begin(&c, world));
            near.offer([-9.0, -1.5, -9.0], [0.0, -1.5, 9.0], [9.0, -1.5, -9.0]);
            near.finish(&mut to);
            assert_eq!(to.faces, faces);
        }
    }

    #[test]
    fn the_nearest_vertex_says_how_near_a_joint_may_come() {
        // 2 cm nearer the wall than its joint; and one made 5 cm inside it, which does not count
        let (near, _) = kept([0.0, -0.05, 0.0], |n| wall(n, -0.07, true));
        let (sunk, _) = kept([0.0, -0.12, 0.0], |n| wall(n, -0.07, true));
        assert!((near.pair_clear[0] - 0.06).abs() < 1e-5, "{}", near.pair_clear[0]);
        assert!((sunk.pair_clear[0] - 0.01).abs() < 1e-5, "{}", sunk.pair_clear[0]);
    }

    #[test]
    fn of_too_many_faces_the_nearest_are_kept() {
        let (to, dropped) = kept([0.0; 3], |n| {
            for k in (0..DANGLY_MAX_FACES + 5).rev() {
                let y = -0.02 - 0.001 * k as f32;
                n.offer([-3.0, y, -3.0], [3.0, y, 1.0], [3.0, y, -3.0]);
            }
        });
        assert_eq!(to.faces as usize, DANGLY_MAX_FACES);
        assert!(dropped >= 5);
        assert!(to.pairs > 0 && to.pair_face[..to.pairs as usize].iter().all(|&f| (0..to.faces).contains(&f)), "none is of a face that was let go");
        let far = to.plane.iter().map(|p| p.w).fold(0.0, f32::max);
        assert!((far - (0.02 + 0.001 * (DANGLY_MAX_FACES - 1) as f32)).abs() < 1e-5, "{far}");
    }

    #[test]
    fn what_cannot_hang_is_not_searched_for() {
        let c = Hangs { rest: &[[0.0; 3]], parent: &[-1], ..Hangs::default() };
        let mut near = Near::default();
        assert!(!near.begin(&c, &HERE));
        near.offer([-3.0, 0.0, -3.0], [3.0, 0.0, 1.0], [3.0, 0.0, -3.0]);
        assert!(!near.begin(&Hangs { rest: &[[0.0; 3], [0.0, 0.0, -1.0]], parent: &[-1], ..Hangs::default() }, &HERE));
        let c = Hangs { rest: &[[0.0; 3], [0.0, 0.0, -1.0]], parent: &[-1, 0], ..Hangs::default() };
        assert!(!near.begin(&c, &[0.0; 16]) && !near.begin(&c, &[f32::NAN; 16]));
        assert!(near.begin(&c, &HERE));
    }
}
