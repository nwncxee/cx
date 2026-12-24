//! What the engine derives once a model is parsed, so that a text model comes out as the engine's own compiled file of
//! it: normals, bounds, the weld, the purge of flat faces, neighbours and planes, tangents, surface area. The engine's
//! order of summation and its slips are kept, for the compiled files carry them.

use super::binary_payload::corners;
use super::list::List;
use super::tangents::{add, dot, scale, sub, tangents, Source};
use super::weld::{Key, Weld, Welder};
use super::{lex, AnimMesh, Budget, Ctx, Face, Kind, Mesh, Model, Node, Raw, RawFace, Skin, Stop, Vec3};
use crate::alloy::assets::{
    mdl_build_touch_counts, mdl_build_touch_fill, mdl_normalize_vec3, mdl_pack_color_rgb, mdl_purge_degenerate_faces,
};
use crate::alloy::db::arena::layout::sqrt;
use crate::formats::budget::Short;
use crate::formats::mdl_skin::sanitize_skin_vertices;

/// Runs over every node of a parsed model.
pub(super) fn run(m: &mut Model, ctx: &mut Ctx) -> Result<(), Stop> {
    let mut emitter = false;
    for n in m.nodes.all_mut(ctx.budget)? {
        if let Some(md) = n.mesh.as_deref_mut() {
            // a lightmap is the second texture, named and not the file's word for none
            md.lightmapped = !md.textures[1].is_empty() && !lex::is_null(&md.textures[1]);
            if !md.positions.is_empty() {
                // a compiled mesh without tangents gets them here as well
                self::wear_tangents(n, ctx)?;
            } else if md.raw.is_some() {
                mesh(n, ctx)?;
            }
            sanitize_skin(n, ctx.budget)?;
        }
        n.rest_pose(&m.floats, ctx.budget)?;
        emitter |= n.kind == Kind::Emitter;
    }
    // particles are not to be culled by the geometry they hang on
    if emitter && m.from_ascii && m.radius < 40.0 {
        m.radius = 40.0;
    }
    Ok(())
}

/// The frames of an animation's morphing node, which states the mesh once more and is welded as that one is: vertex
/// `i` of a frame is vertex `i` of the part.
pub(super) fn anim_frames(n: &mut Node, ctx: &mut Ctx) -> Result<(), Stop> {
    match n.mesh.as_deref() {
        Some(m) if n.anim_mesh.is_some() && m.raw.is_some() && m.positions.is_empty() => mesh(n, ctx),
        _ => Ok(()),
    }
}

/// Weights that add up to one and bones that exist, for a compiled file can carry what was in memory behind them.
fn sanitize_skin(n: &mut Node, b: &Budget) -> Result<(), Stop> {
    let (Some(m), Some(s)) = (n.mesh.as_deref(), n.skin.as_deref_mut()) else { return Ok(()) };
    let nv = m.positions.len();
    let Skin { weights, slots, bones, influences, bone_nodes, bone_nodes_are_map, .. } = s;
    if nv == 0 || weights.len() < nv || slots.len() < nv {
        return Ok(());
    }
    if bones.len() < nv {
        *bones = List::zeroed(nv, b)?;
    }
    let from_faces;
    let triangles = if (m.groups.len() > 1 || m.indices.is_empty()) && !m.faces.is_empty() {
        from_faces = corners(&m.faces, b)?;
        &from_faces
    } else {
        &m.indices
    };
    sanitize_skin_vertices(
        weights.all_mut(b)?.get_mut(..nv).unwrap_or_default(),
        slots.all_mut(b)?.get_mut(..nv).unwrap_or_default(),
        bones.all_mut(b)?.get_mut(..nv).unwrap_or_default(),
        Some(m.positions.all(b)?),
        triangles.all(b)?,
        influences.all_mut(b)?.get_mut(..nv),
        bone_nodes.all(b)?,
        *bone_nodes_are_map,
        b,
    )?;
    Ok(())
}

/// Steps of a question to the host, who looks a material up by its name.
const ASK: u64 = 512;

/// Gives a mesh a tangent frame where the file or its material asks for one and the file has none.
fn wear_tangents(n: &mut Node, ctx: &mut Ctx) -> Result<(), Stop> {
    let Some(m) = n.mesh.as_deref() else { return Ok(()) };
    if !m.tangents.is_empty() {
        return Ok(());
    }
    let mut hint = m.render_hint_id;
    if hint == 0 {
        let material = m.material_or_texture();
        if material.is_empty() {
            return Ok(());
        }
        ctx.budget.steps(ASK)?;
        hint = ctx.host.hint(material)?;
        ctx.tally.hint_misses = ctx.tally.hint_misses.wrapping_add(u32::from(hint == 0));
    }
    if !matches!(hint, 2 | 3) {
        return Ok(());
    }
    let b = ctx.budget;
    let source = Source {
        positions: m.positions.all(b)?,
        normals: m.normals.all(b)?,
        uv: m.uv[0].all(b)?,
        indices: m.indices.all(b)?,
        one_side: n.kind == Kind::AnimMesh,
    };
    match tangents(source, &mut ctx.tally, b)? {
        Some(t) => n.wear(t, b),
        None => Ok(()),
    }
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1]]
}

fn len2(v: Vec3) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

/// The smaller of two, NaN where either is one, and -0 below 0.
fn least(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// Grows the box `min..max` by `v`.
fn enclose(min: &mut Vec3, max: &mut Vec3, v: Vec3) {
    for ((lo, hi), x) in min.iter_mut().zip(max).zip(v) {
        *lo = least(*lo, x);
        *hi = -least(-*hi, -x);
    }
}

/// Steps to look at a face by its number: it may be anywhere in memory.
const FACE: u64 = 5;

/// Which faces touch each authored vertex, in ascending order. The engine looks through all faces instead.
struct Touch {
    at: List<i32>,
    faces: List<i32>,
}

impl Touch {
    fn new(faces: &List<RawFace>, verts: usize, b: &Budget) -> Result<Touch, Stop> {
        let corner = |c: usize| List::of(faces.all(b)?.iter().map(|f| f.v[c]), b);
        let [v0, v1, v2] = [corner(0)?, corner(1)?, corner(2)?];
        let (v0, v1, v2) = (v0.all(b)?, v1.all(b)?, v2.all(b)?);
        let mut at = List::zeroed(verts + 1, b)?;
        if let Some(total) = mdl_build_touch_counts(v0, v1, v2, verts, at.all_mut(b)?) {
            let mut list = List::zeroed(total, b)?;
            if mdl_build_touch_fill(v0, v1, v2, verts, at.all(b)?, list.all_mut(b)?, b)? {
                return Ok(Touch { at, faces: list });
            }
        }
        Ok(Touch { at: List::zeroed(verts + 1, b)?, faces: List::default() })
    }

    /// How many faces are at `v`, or nothing where no such vertex is.
    fn count(&self, v: i32) -> Option<i32> {
        let v = usize::try_from(v).ok()?;
        Some(self.at.get(v + 1)? - self.at.get(v)?)
    }

    /// The faces at `v`: none for a vertex that is not there, but the last number there is ends the parse.
    fn of<'a>(&'a self, v: i32, b: &'a Budget) -> Result<impl Iterator<Item = Result<usize, Short>> + 'a, Stop> {
        if v == i32::MAX {
            return Err(Stop::Index);
        }
        // the look itself, also where no face is
        b.steps(1)?;
        let range = usize::try_from(v).ok().and_then(|v| Some(*self.at.get(v)? as usize..*self.at.get(v + 1)? as usize));
        let r = range.unwrap_or_default();
        Ok(self.faces.search(r.start, r.len(), FACE, b).map(|f| f.map(|f| *f as usize)))
    }
}

/// Steps to look up what a face found by a search has at its corners, beside the look at the face.
const CORNERS: u64 = 8;

/// The edges' cross product at a face, twice its area long.
#[inline]
fn spread(ctx: &mut Ctx, verts: &List<Vec3>, [a, b, c]: [i32; 3]) -> Result<Vec3, Short> {
    ctx.budget.steps(CORNERS)?;
    let (vb, va) = (ctx.at(verts, b), ctx.at(verts, a));
    let (vc, vb2) = (ctx.at(verts, c), ctx.at(verts, b));
    Ok(cross(sub(vb, va), sub(vc, vb2)))
}

/// A normal for each corner of each face: the file's own, one a vertex, or the engine's from smoothing groups.
struct Normals {
    list: List<Vec3>,
    of: List<[i32; 3]>,
}

fn normals(raw: &Raw, touch: &Touch, ctx: &mut Ctx) -> Result<Normals, Stop> {
    let b = ctx.budget;
    let faces = raw.faces.all(b)?;
    if !raw.normals.is_empty() {
        let list = List::of(raw.normals.all(b)?.iter().copied(), b)?;
        return Ok(Normals { list, of: List::of(faces.iter().map(|f| f.v), b)? });
    }
    let mut n = Normals { list: List::default(), of: List::room(faces.len(), b)? };
    for (i, f) in faces.iter().enumerate() {
        n.of.push([-1; 3], b)?;
        let before = ctx.tally.out_of_range;
        let own = spread(ctx, &raw.verts, f.v)?;
        let flat = mdl_normalize_vec3(own);
        let outside = ctx.tally.out_of_range.wrapping_sub(before);
        for (c, v) in f.v.into_iter().enumerate() {
            if c > 0 {
                // the face is the same at each of its corners, and the counter counts it at each
                ctx.tally.out_of_range = ctx.tally.out_of_range.wrapping_add(outside);
            }
            let mut sum = own;
            let mut shared = None;
            if f.smooth_group != 0 {
                for j in touch.of(v, b)? {
                    let j = j?;
                    let Some(g) = raw.faces.get(j).filter(|g| j != i && g.smooth_group & f.smooth_group != 0) else { continue };
                    // the engine tests the last corner first, which tells where a face names a vertex twice
                    let Some(k) = g.v.iter().rposition(|w| *w == v) else { continue };
                    if j > i {
                        sum = add(sum, spread(ctx, &raw.verts, g.v)?);
                        continue;
                    }
                    b.steps(CORNERS)?;
                    // only a nearly opposite normal is turned down, so the first face of an island makes the normal
                    // and the rest share it
                    let theirs = n.of.get(j).map_or(-1, |of| of[k]);
                    let normal = usize::try_from(theirs).ok().and_then(|t| n.list.get(t));
                    if normal.is_some_and(|m| dot(*m, flat) >= -0.99) {
                        shared = Some(theirs);
                        break;
                    }
                }
            }
            let normal = match shared {
                Some(s) => s,
                None => {
                    n.list.push(if len2(sum) != 0.0 { mdl_normalize_vec3(sum) } else { flat }, b)?;
                    (n.list.len() - 1) as i32
                }
            };
            if let Some(of) = n.of.last_mut() {
                of[c] = normal;
            }
        }
    }
    Ok(n)
}

/// The whole post-process of one authored mesh.
fn mesh(n: &mut Node, ctx: &mut Ctx) -> Result<(), Stop> {
    let b = ctx.budget;
    let Some(md) = n.mesh.as_deref_mut() else { return Ok(()) };
    let Some(raw) = md.raw.take() else { return Ok(()) };
    let mut frames = n.anim_mesh.as_deref_mut().filter(|_| n.kind == Kind::AnimMesh);
    if let Some(a) = frames.as_deref_mut() {
        a.positions = reshape(core::mem::take(&mut a.positions), raw.verts.len(), b)?;
        a.uvs = reshape(core::mem::take(&mut a.uvs), raw.tverts[0].len(), b)?;
    }
    let touch = Touch::new(&raw.faces, raw.verts.len(), b)?;
    let normals = normals(&raw, &touch, ctx)?;
    bounds(md, raw.verts.all(b)?);
    if let Some(a) = frames.as_deref_mut() {
        a.frame_normals(&raw.faces, &normals, &touch, ctx)?;
        for frame in a.positions.all(b)? {
            frame.all(b)?.iter().for_each(|v| enclose(&mut md.bmin, &mut md.bmax, *v));
        }
    }
    if raw.faces.is_empty() {
        md.raw = Some(raw);
        return Ok(());
    }

    let mut welder = Welder {
        raw: &raw,
        normals: &normals.list,
        constraints: n.dangly.as_deref().map(|d| &d.constraints),
        skin: n.skin.as_deref(),
        frames: n.kind == Kind::AnimMesh,
        ctx,
        b,
    };
    let Weld { keys, mut faces } = welder.weld(&normals.of, n.kind == Kind::Aabb)?;
    purge(&mut faces, b)?;

    let each = keys.all(b)?;
    let of = |list: &List<Vec3>, i: i32| usize::try_from(i).ok().and_then(|i| list.get(i)).copied().unwrap_or_default();
    md.positions = List::of(each.iter().map(|k| of(&raw.verts, k.vert)), b)?;
    md.normals = List::of(each.iter().map(|k| of(&normals.list, k.normal)), b)?;
    for (set, authored) in md.uv.iter_mut().zip(&raw.tverts) {
        *set = List::default();
        if !authored.is_empty() {
            // all sets are named by the first one's corners
            let first = !raw.tverts[0].is_empty();
            *set = List::of(each.iter().map(|k| {
                let [u, v, _] = of(authored, if first { k.tvert } else { 0 });
                [u, v]
            }), b)?;
        }
    }
    md.colors = List::default();
    if !raw.colors.is_empty() {
        md.colors = List::of(each.iter().map(|k| mdl_pack_color_rgb(of(&raw.colors, k.vert))), b)?;
    }
    if !raw.tangents.is_empty() {
        let tangent = |k: &Key| usize::try_from(k.normal).ok().and_then(|i| raw.tangents.get(i)).copied();
        md.tangents = List::of(each.iter().map(|k| tangent(k).unwrap_or_default()), b)?;
    }
    let vert = |k: &Key| usize::try_from(k.vert).unwrap_or(usize::MAX);
    if let Some(d) = n.dangly.as_deref_mut() {
        d.constraints = List::of(each.iter().map(|k| d.constraints.get(vert(k)).copied().unwrap_or(0.0)), b)?;
    }
    if let Some(s) = n.skin.as_deref_mut() {
        s.weights = List::of(each.iter().map(|k| s.weights.get(vert(k)).copied().unwrap_or_default()), b)?;
        s.bones = List::of(each.iter().map(|k| s.bones.get(vert(k)).copied().unwrap_or(0)), b)?;
        s.slots = List::of(each.iter().map(|k| s.slots.get(vert(k)).copied().unwrap_or_default()), b)?;
        s.influences = List::of(each.iter().map(|k| s.influences.get(vert(k)).copied().unwrap_or(0)), b)?;
    }
    if let Some(a) = frames_of(&mut n.anim_mesh, n.kind) {
        reseat(&mut a.positions, &keys, |k| k.vert, ctx)?;
        reseat(&mut a.uvs, &keys, |k| k.tvert, ctx)?;
        reseat(&mut a.normals, &keys, |k| k.normal, ctx)?;
    }

    neighbours(&mut faces, &raw, &touch, ctx)?;
    md.indices = corners(&faces, b)?;
    md.faces = faces;
    md.raw = Some(raw);
    wear_tangents(n, ctx)?;

    // of the engine's kinds only the plain mesh and the walkmesh sum their area
    if let (Some(md), Kind::TriMesh | Kind::Aabb) = (n.mesh.as_deref_mut(), n.kind) {
        let mut area = 0.0;
        for f in md.faces.all(b)? {
            let [a, b, c] = f.v.map(|v| ctx.at(&md.positions, v));
            let l = len2(cross(sub(c, a), sub(b, a)));
            area += 0.5 * if l > 0.0 { sqrt(l) } else { 0.0 };
        }
        md.surface_area = area;
    }
    Ok(())
}

fn frames_of(a: &mut Option<alloc::boxed::Box<AnimMesh>>, kind: Kind) -> Option<&mut AnimMesh> {
    a.as_deref_mut().filter(|_| kind == Kind::AnimMesh)
}

/// Bounds, centre and radius. The bounds grow from the file's own, zero when it states none, so such a mesh always
/// holds the origin.
fn bounds(md: &mut Mesh, verts: &[Vec3]) {
    let mut sum = [0.0; 3];
    for v in verts {
        enclose(&mut md.bmin, &mut md.bmax, *v);
        sum = add(sum, *v);
    }
    // the engine multiplies by the reciprocal
    md.average = if verts.is_empty() { sum } else { scale(sum, 1.0 / verts.len() as f32) };
    let far = |far: f32, v: &Vec3| {
        let d = len2(sub(*v, md.average));
        if d > far { d } else { far }
    };
    md.radius = sqrt(verts.iter().fold(0.0, far));
}

/// Drops the faces with a corner twice. The authored list keeps its length, and the engine then reads the two side by
/// side: [`neighbours`] keeps that slip.
fn purge(faces: &mut List<Face>, b: &Budget) -> Result<(), Stop> {
    let corner = |c: usize| List::of(faces.all(b)?.iter().map(|f| f.v[c]), b);
    let [v0, v1, v2] = [corner(0)?, corner(1)?, corner(2)?];
    let mut keep = List::zeroed(faces.len(), b)?;
    let kept = mdl_purge_degenerate_faces(v0.all(b)?, v1.all(b)?, v2.all(b)?, keep.all_mut(b)?);
    if kept < faces.len() {
        *faces = List::of(keep.run(0, kept, b)?.iter().map(|k| faces.get(*k as usize).copied().unwrap_or_default()), b)?;
    }
    Ok(())
}

/// Each face's plane, and across each of its edges the first other face that has it, over the authored corners.
fn neighbours(faces: &mut List<Face>, raw: &Raw, touch: &Touch, ctx: &mut Ctx) -> Result<(), Stop> {
    let b = ctx.budget;
    let count = faces.len();
    for (i, (face, f)) in faces.all_mut(b)?.iter_mut().zip(raw.faces.all(b)?).enumerate() {
        let p0 = ctx.at(&raw.verts, f.v[0]);
        let e0 = sub(ctx.at(&raw.verts, f.v[1]), p0);
        let e1 = sub(ctx.at(&raw.verts, f.v[2]), ctx.at(&raw.verts, f.v[1]));
        face.normal = mdl_normalize_vec3(cross(e0, e1));
        face.distance = -dot(face.normal, p0);
        for (e, adjacent) in face.adjacent.iter_mut().enumerate() {
            let (from, to) = (f.v[e], f.v[(e + 1) % 3]);
            let has_edge = |g: &RawFace| (0..3).any(|k| g.v[k] == from && (g.v[(k + 1) % 3] == to || g.v[(k + 2) % 3] == to));
            let across = |j: &usize| *j != i && *j < count && raw.faces.get(*j).is_some_and(has_edge);
            // a face with the edge is at both its ends, so the end with fewer faces has the same first one
            let fewer = touch.count(from).zip(touch.count(to)).is_some_and(|(from, to)| to < from);
            for j in touch.of(if fewer { to } else { from }, b)? {
                let j = j?;
                if across(&j) {
                    *adjacent = j as i32;
                    break;
                }
            }
        }
    }
    Ok(())
}

/// A morphing mesh states its frames as one flat list; how many it has is that list's length over the authored
/// vertices, or texture corners.
fn reshape<T: Copy>(stated: List<List<T>>, each: usize, b: &Budget) -> Result<List<List<T>>, Stop> {
    let (Some(flat), 1, 1..) = (stated.get(0), stated.len(), each) else { return Ok(stated) };
    let frames = flat.all(b)?.chunks_exact(each.max(1));
    let mut all = List::room(frames.len(), b)?;
    for f in frames {
        all.push(List::of(f.iter().copied(), b)?, b)?;
    }
    Ok(all)
}

/// Puts each frame in the order of the welded vertices.
fn reseat<T: Copy + Default>(frames: &mut List<List<T>>, keys: &List<Key>, of: fn(&Key) -> i32, ctx: &mut Ctx) -> Result<(), Stop> {
    let b = ctx.budget;
    for f in frames.all_mut(b)? {
        *f = List::of(keys.all(b)?.iter().map(|k| ctx.at(f, of(k))), b)?;
    }
    Ok(())
}

impl AnimMesh {
    /// A normal in each frame for each normal of the mesh: the plain sum over the faces at the vertex that share a
    /// group with the face, and the face itself.
    fn frame_normals(&mut self, faces: &List<RawFace>, normals: &Normals, touch: &Touch, ctx: &mut Ctx) -> Result<(), Stop> {
        let (b, count) = (ctx.budget, normals.list.len());
        if self.positions.is_empty() || count == 0 {
            return Ok(());
        }
        b.fits(self.positions.len(), count.saturating_mul(size_of::<Vec3>()))?;
        self.normals = List::room(self.positions.len(), b)?;
        for frame in self.positions.all(b)? {
            let mut out = List::zeroed(count, b)?;
            for (i, (f, of)) in faces.all(b)?.iter().zip(normals.of.all(b)?).enumerate() {
                for (v, normal) in f.v.into_iter().zip(of) {
                    let mut sum = [0.0; 3];
                    for j in touch.of(v, b)? {
                        let j = j?;
                        let Some(g) = faces.get(j) else { continue };
                        if j == i || g.smooth_group & f.smooth_group != 0 {
                            sum = add(sum, spread(ctx, frame, g.v)?);
                        }
                    }
                    if let Some(o) = usize::try_from(*normal).ok().and_then(|n| out.get_mut(n)) {
                        *o = mdl_normalize_vec3(sum);
                    }
                }
            }
            self.normals.push(out, b)?;
        }
        Ok(())
    }
}
