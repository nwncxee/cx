//! The tangent frame a normal-mapped mesh needs, as the engine derives it: one direction a triangle from how its
//! texture coordinates run, summed up at each vertex, a vertex whose triangles disagree on handedness split in two, and
//! the sum squared to the normal.

use super::list::List;
use super::{Budget, Mesh, Node, Skin, Stop, Tally, Vec2, Vec3, Vec4};
use crate::alloy::assets::mdl_normalize_vec3;

/// The engine multiplies by this and does not divide by three, which rounds otherwise.
const THIRD: f32 = 0.333_333_34;

/// The dot product in the engine's order of summation, which is part of the result.
#[inline]
pub(super) fn dot(a: Vec3, b: Vec3) -> f32 {
    a[1] * b[1] + a[0] * b[0] + a[2] * b[2]
}

#[inline]
pub(super) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub(super) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub(super) fn scale(a: Vec3, s: f32) -> Vec3 {
    a.map(|v| v * s)
}

/// What a mesh's tangents are made of. `one_side` is a morphing mesh, whose vertices are never split.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub positions: &'a [Vec3],
    pub normals: &'a [Vec3],
    pub uv: &'a [Vec2],
    pub indices: &'a [u32],
    pub one_side: bool,
}

/// A tangent and a handedness for each vertex, those of the split ones behind the mesh's own.
#[derive(Default, Debug)]
pub struct Tangents {
    pub tangents: List<Vec4>,
    /// For each new vertex the one it is a copy of.
    pub copies: List<u32>,
    /// The places of the index list that name a new vertex now, and which.
    pub moved: List<[u32; 2]>,
}

/// An index a mesh states, and the counter for one it does not hold.
struct Reads<'t>(&'t mut Tally);

impl Reads<'_> {
    #[inline]
    fn at<T: Copy + Default>(&mut self, a: &[T], i: usize) -> T {
        match a.get(i) {
            Some(v) => *v,
            None => {
                self.0.out_of_range = self.0.out_of_range.wrapping_add(1);
                T::default()
            }
        }
    }
}

/// The tangents of `s`, or none where it has no texture coordinates, normals or triangle.
pub fn tangents(s: Source, tally: &mut Tally, b: &Budget) -> Result<Option<Tangents>, Stop> {
    let (tris, _) = s.indices.as_chunks::<3>();
    if s.uv.is_empty() || s.normals.is_empty() || tris.is_empty() {
        return Ok(None);
    }
    let mut r = Reads(tally);
    let nv = s.positions.len();
    let mut hand: List<f32> = List::zeroed(nv, b)?;
    let mut sum: List<Vec3> = List::zeroed(nv, b)?;
    // the copy a vertex has for its other handedness; it needs at most one, for there are two
    let mut other: List<u32> = List::default();
    let mut out = Tangents::default();

    // the counter runs over the triangles before the vertices are looked at, so the two passes stay apart
    let mut faces: List<(Vec3, f32)> = List::room(tris.len(), b)?;
    for t in tris {
        faces.push(face(&s, t.map(|i| i as usize), &mut r), b)?;
    }
    for (t, (corners, (dir, sign))) in tris.iter().zip(faces.all(b)?).enumerate() {
        for (c, v) in corners.iter().enumerate() {
            let v = *v as usize;
            let (Some(h), Some(own)) = (hand.get_mut(v), sum.get_mut(v)) else { continue };
            if *h == 0.0 || s.one_side {
                (*h, *own) = (*sign, *dir);
            } else if *h == *sign {
                *own = add(*own, *dir);
            } else {
                if other.is_empty() {
                    other = List::zeroed(nv, b)?;
                }
                let Some(copy) = other.get_mut(v) else { continue };
                if *copy == 0 {
                    out.copies.push(v as u32, b)?;
                    hand.push(*sign, b)?;
                    sum.push(*dir, b)?;
                    *copy = (hand.len() - 1) as u32;
                } else if let Some(theirs) = sum.get_mut(*copy as usize) {
                    *theirs = add(*theirs, *dir);
                }
                out.moved.push([(t * 3 + c) as u32, *copy], b)?;
            }
        }
    }
    drop(faces);

    out.tangents = List::room(hand.len(), b)?;
    for (v, (t, h)) in sum.all(b)?.iter().zip(hand.all(b)?).enumerate() {
        // a copy has the normal of the vertex it was made of
        let of = v.checked_sub(nv).and_then(|k| out.copies.get(k)).map_or(v, |c| *c as usize);
        let n = r.at(s.normals, of);
        let [x, y, z] = mdl_normalize_vec3(sub(*t, scale(n, dot(*t, n))));
        out.tangents.push([x, y, z, *h], b)?;
    }
    Ok(Some(out))
}

/// One triangle's direction and handedness.
fn face(s: &Source, [i0, i1, i2]: [usize; 3], r: &mut Reads) -> (Vec3, f32) {
    let (a0, a1, a2) = (r.at(s.uv, i0), r.at(s.uv, i1), r.at(s.uv, i2));
    let (du1, du2) = (a1[0] - a0[0], a2[0] - a0[0]);
    let (dv1, dv2) = (a1[1] - a0[1], a2[1] - a0[1]);
    let det = du1 * dv2 - du2 * dv1;
    let sign = if det >= 0.0 { 1.0 } else { -1.0 };
    if det != 0.0 {
        let p0 = r.at(s.positions, i0);
        let e1 = sub(r.at(s.positions, i1), p0);
        // the engine's reads: the first corner again for the second edge
        let e2 = sub(r.at(s.positions, i2), r.at(s.positions, i0));
        return (sub(scale(e1, dv2 / det), scale(e2, dv1 / det)), sign);
    }
    // no gradient to go by: the mean of the normals, its axes one place on, as the engine stores them
    let (n0, n1, n2) = (r.at(s.normals, i0), r.at(s.normals, i1), r.at(s.normals, i2));
    let mean = |k: usize| (n0[k] + n1[k] + n2[k]) * THIRD;
    ([mean(1), mean(2), mean(0)], sign)
}

/// Appends to `v`, a list of one entry a vertex, those of the copies. A list of another length is not one of them.
fn split<T: Copy>(v: &mut List<T>, verts: usize, copies: &List<u32>, b: &Budget) -> Result<(), Stop> {
    if v.len() == verts {
        v.reserve(copies.len(), b)?;
        for c in copies.all(b)? {
            if let Some(x) = v.get(*c as usize).copied() {
                v.push(x, b)?;
            }
        }
    }
    Ok(())
}

impl Skin {
    fn split(&mut self, verts: usize, copies: &List<u32>, b: &Budget) -> Result<(), Stop> {
        split(&mut self.weights, verts, copies, b)?;
        split(&mut self.bones, verts, copies, b)?;
        split(&mut self.slots, verts, copies, b)?;
        split(&mut self.influences, verts, copies, b)
    }
}

impl Node {
    /// Gives the mesh its tangents, and every list that has an entry a vertex those of the split ones.
    pub(super) fn wear(&mut self, t: Tangents, b: &Budget) -> Result<(), Stop> {
        let Some(m) = self.mesh.as_deref_mut() else { return Ok(()) };
        let nv = m.positions.len();
        if !t.copies.is_empty() {
            let Mesh { positions, normals, uv, colors, indices, .. } = m;
            split(positions, nv, &t.copies, b)?;
            split(normals, nv, &t.copies, b)?;
            for set in uv {
                split(set, nv, &t.copies, b)?;
            }
            split(colors, nv, &t.copies, b)?;
            if let Some(d) = self.dangly.as_deref_mut() {
                split(&mut d.constraints, nv, &t.copies, b)?;
            }
            if let Some(s) = self.skin.as_deref_mut() {
                s.split(nv, &t.copies, b)?;
            }
            for [at, to] in t.moved.all(b)? {
                if let Some(i) = indices.get_mut(*at as usize) {
                    *i = *to;
                }
            }
        }
        m.tangents = t.tangents;
        Ok(())
    }
}
