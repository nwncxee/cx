//! What the engine derives once a model is parsed, so that a text model comes out as the engine's own compiled file of
//! it: normals, bounds, the weld, the purge of flat faces, neighbours and planes, tangents, surface area. The engine's
//! order of summation and its slips are kept, for the compiled files carry them.

use super::binary_payload::corners;
use super::edges::meet;
use super::list::List;
use super::tangents::{add, dot, scale, sub, tangents, Source};
use super::weld::{Key, Weld, Welder};
use super::{lex, AnimMesh, Budget, Ctx, Face, Kind, Mesh, Model, Node, Raw, RawFace, Skin, Stop, Vec3};
use crate::alloy::assets::{
    mdl_build_touch_counts, mdl_build_touch_fill, mdl_normalize_vec3, mdl_pack_color_rgb, mdl_purge_degenerate_faces,
};
use crate::alloy::db::arena::layout::sqrt;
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

/// Steps to look whether a face at a vertex shares a smoothing group: the groups lie side by side.
const GROUP: u64 = 2;

/// Steps for a face that does: its number, and the numbers of what it has at its corners, lead anywhere in memory.
const FACE: u64 = 8;

/// Which faces touch each authored vertex, in ascending order. The engine looks through all faces instead.
#[derive(Default)]
struct Touch {
    at: List<i32>,
    faces: List<i32>,
    /// The smoothing groups of each of [`Self::faces`].
    groups: List<i32>,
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
                b.steps(total as u64 * FACE)?;
                let group = |f: &i32| usize::try_from(*f).ok().and_then(|f| faces.get(f)).map_or(0, |f| f.smooth_group);
                let groups = List::of(list.all(b)?.iter().map(group), b)?;
                return Ok(Touch { at, faces: list, groups });
            }
        }
        Ok(Touch { at: List::zeroed(verts + 1, b)?, faces: List::default(), groups: List::default() })
    }

    /// Where in [`Self::faces`] those at `v` lie; nowhere for a vertex that is not there.
    #[inline]
    fn range(&self, v: i32) -> core::ops::Range<usize> {
        let range = usize::try_from(v).ok().and_then(|v| Some(*self.at.get(v)? as usize..*self.at.get(v + 1)? as usize));
        range.unwrap_or_default()
    }

    /// Hands `with` the faces at `v` that share one of `groups`, and where in [`Self::faces`] each lies, until it says to
    /// stop. None are at a vertex that is not there, but the last number there is ends the parse.
    #[inline]
    fn sharing(&self, v: i32, groups: i32, b: &Budget, mut with: impl FnMut(usize, usize) -> bool) -> Result<(), Stop> {
        const AT_ONCE: usize = 16;
        if v == i32::MAX {
            return Err(Stop::Index);
        }
        // the look itself, also where no face is
        b.steps(FACE)?;
        let r = self.range(v);
        let (faces, of) = (self.faces.part(r.clone()), self.groups.part(r.clone()));
        for (first, (faces, of)) in r.step_by(AT_ONCE).zip(faces.chunks(AT_ONCE).zip(of.chunks(AT_ONCE))) {
            b.steps(of.len() as u64 * GROUP)?;
            for (at, (face, _)) in (first..).zip(faces.iter().zip(of)).filter(|(_, (_, of))| **of & groups != 0) {
                b.steps(FACE)?;
                if !with(*face as usize, at) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// Steps to look up what a face has at its corners.
const CORNERS: u64 = 8;

/// Writes the edges' cross product at each face, twice its area long, to `to`. It counts nothing: see [`misses`].
fn spread(faces: &List<RawFace>, verts: &List<Vec3>, to: &mut List<Vec3>, b: &Budget) -> Result<(), Stop> {
    b.steps(faces.len() as u64 * CORNERS)?;
    let at = |i: i32| usize::try_from(i).ok().and_then(|i| verts.get(i)).copied().unwrap_or_default();
    for (to, f) in to.all_mut(b)?.iter_mut().zip(faces.all(b)?) {
        let [a, b, c] = f.v.map(at);
        *to = cross(sub(b, a), sub(c, b));
    }
    Ok(())
}

/// How many corners a face names in vain when it is spread, for the counter: the engine reads the middle one twice.
fn misses(f: &RawFace, verts: usize) -> u32 {
    let [a, b, c] = f.v.map(|v| u32::from(usize::try_from(v).is_ok_and(|v| v < verts)) ^ 1);
    a + 2 * b + c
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
    let verts = raw.verts.len();
    let mut spreads = List::zeroed(faces.len(), b)?;
    spread(&raw.faces, &raw.verts, &mut spreads, b)?;
    let astray = |f: &RawFace| misses(f, verts);
    let any_astray = faces.iter().any(|f| astray(f) != 0);
    let mut n = Normals { list: List::default(), of: List::room(faces.len(), b)? };
    // the normal each face got at a vertex, side by side as the faces there are, and how many of them have theirs
    let mut got = List::filled(touch.faces.len(), -1, b)?;
    let mut have = List::filled(if touch.faces.is_empty() { 0 } else { verts }, 0u32, b)?;
    for (i, (f, own)) in faces.iter().zip(spreads.all(b)?).enumerate() {
        n.of.push([-1; 3], b)?;
        let flat = mdl_normalize_vec3(*own);
        for (c, v) in f.v.into_iter().enumerate() {
            // the face is the same at each of its corners, and the counter counts it at each
            ctx.tally.count(astray(f));
            let mut sum = *own;
            let mut shared = None;
            if f.smooth_group != 0 {
                touch.sharing(v, f.smooth_group, b, |j, at| {
                    if j > i {
                        sum = add(sum, spreads.get(j).copied().unwrap_or_default());
                        if any_astray {
                            ctx.tally.count(raw.faces.get(j).map_or(0, astray));
                        }
                    } else if j < i {
                        let theirs = got.get(at).copied().unwrap_or(-1);
                        // only a nearly opposite normal is turned down, so the first face of an island makes the normal
                        // and the rest share it
                        let normal = usize::try_from(theirs).ok().and_then(|t| n.list.get(t));
                        if normal.is_some_and(|m| dot(*m, flat) >= -0.99) {
                            shared = Some(theirs);
                        }
                    }
                    shared.is_none()
                })?;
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
        // the engine tests the last corner first, which tells where a face names a vertex twice
        let of = n.of.last_mut().copied().unwrap_or_default();
        for (c, v) in f.v.into_iter().enumerate().filter(|(c, v)| !f.v[c + 1..].contains(v)) {
            if let Some(have) = usize::try_from(v).ok().and_then(|v| have.get_mut(v)) {
                if let Some(got) = got.get_mut(touch.range(v).start + *have as usize) {
                    *got = of[c];
                }
                *have += 1;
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
    // a mesh without frames asks for a face by its vertex only for the normals it does not state, and by a group
    let asks = raw.normals.is_empty() && raw.faces.all(b)?.iter().any(|f| f.smooth_group != 0);
    let touch = match asks || frames.is_some() {
        true => Touch::new(&raw.faces, raw.verts.len(), b)?,
        false => Touch::default(),
    };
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

    neighbours(&mut faces, &raw, ctx)?;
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
fn neighbours(faces: &mut List<Face>, raw: &Raw, ctx: &mut Ctx) -> Result<(), Stop> {
    let b = ctx.budget;
    for (face, f) in faces.all_mut(b)?.iter_mut().zip(raw.faces.all(b)?) {
        let p0 = ctx.at(&raw.verts, f.v[0]);
        let e0 = sub(ctx.at(&raw.verts, f.v[1]), p0);
        let e1 = sub(ctx.at(&raw.verts, f.v[2]), ctx.at(&raw.verts, f.v[1]));
        face.normal = mdl_normalize_vec3(cross(e0, e1));
        face.distance = -dot(face.normal, p0);
        // the engine looks up the faces at each corner, and for the last number there is it has no list
        if f.v.contains(&i32::MAX) {
            return Err(Stop::Index);
        }
    }
    let (count, verts) = (faces.len(), raw.verts.len());
    meet(&raw.faces, |f| f.v, verts, b, |i, e, other| {
        let Some((face, f)) = faces.get_mut(i).zip(raw.faces.get(i)) else { return };
        // the engine looks at the faces of the edge's first end, and a vertex that is not there has none
        if other < count && usize::try_from(f.v[e]).is_ok_and(|v| v < verts) {
            face.adjacent[e] = other as i32;
        }
    })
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

/// A sum over the faces at a vertex, and the normal it makes. The order brings those together that are one sum.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Sum {
    at: i32,
    /// The smoothing groups the faces share one of. With none it is the one face alone.
    groups: i32,
    face: i32,
    normal: i32,
}

impl Sum {
    fn new(f: &RawFace, face: usize, corner: usize, normal: i32) -> Sum {
        Sum { at: f.v[corner], groups: f.smooth_group, face: if f.smooth_group == 0 { face as i32 } else { -1 }, normal }
    }

    fn like(&self, other: &Sum) -> bool {
        (self.at, self.groups, self.face) == (other.at, other.groups, other.face)
    }

    /// Hands `with` each of the faces.
    #[inline]
    fn faces(&self, touch: &Touch, b: &Budget, mut with: impl FnMut(usize)) -> Result<(), Stop> {
        if self.groups != 0 {
            return touch.sharing(self.at, self.groups, b, |j, _| {
                with(j);
                true
            });
        }
        b.steps(FACE)?;
        if usize::try_from(self.at).is_ok_and(|v| v + 1 < touch.at.len()) {
            with(self.face as usize);
        }
        Ok(())
    }
}

/// Steps to put one element in its place among `n` when they are sorted.
fn sorting(n: usize) -> u64 {
    2 * u64::from(n.max(2).ilog2())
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
        let known = faces.all(b)?.iter().zip(normals.of.all(b)?);
        let corners = known.enumerate().flat_map(|(i, (f, of))| (0..3).map(move |c| (f, i, c, of[c])));
        // the engine has no list for the last number there is
        let ends = corners.clone().any(|(f, _, c, _)| f.v[c] == i32::MAX);
        let corners = corners.take_while(|(f, _, c, _)| f.v[*c] != i32::MAX);

        // each corner makes its normal anew, so the last one's stands
        let mut sums = List::filled(count, Sum { at: -1, groups: 0, face: -1, normal: -1 }, b)?;
        b.steps(faces.len() as u64 * CORNERS)?;
        for (f, i, c, normal) in corners.clone() {
            if let Some(s) = usize::try_from(normal).ok().and_then(|n| sums.get_mut(n)) {
                *s = Sum::new(f, i, c, normal);
            }
        }
        b.steps(count as u64 * sorting(count))?;
        sums.all_mut(b)?.sort_unstable();

        // what one frame counts: they are all as long as the mesh has vertices
        let verts = touch.at.len().saturating_sub(1);
        let astray = |j: usize| faces.get(j).map_or(0, |f| misses(f, verts));
        let mut missed = 0u32;
        if faces.all(b)?.iter().any(|f| misses(f, verts) != 0) {
            let n = faces.len() * 3;
            let mut all = List::room(n, b)?;
            for (f, i, c, _) in corners {
                all.push(Sum::new(f, i, c, -1), b)?;
            }
            b.steps(n as u64 * sorting(n))?;
            all.all_mut(b)?.sort_unstable();
            for same in all.all(b)?.chunk_by(Sum::like) {
                let mut once = 0u32;
                if let Some(s) = same.first() {
                    s.faces(touch, b, |j| once = once.wrapping_add(astray(j)))?;
                }
                missed = missed.wrapping_add(once.wrapping_mul(same.len() as u32));
            }
        }

        let mut spreads = List::zeroed(faces.len(), b)?;
        self.normals = List::room(self.positions.len(), b)?;
        for frame in self.positions.all(b)? {
            ctx.tally.count(missed);
            if ends {
                return Err(Stop::Index);
            }
            spread(faces, frame, &mut spreads, b)?;
            let mut out = List::zeroed(count, b)?;
            for same in sums.all(b)?.chunk_by(Sum::like) {
                let Some(s) = same.first().filter(|s| s.normal >= 0) else { continue };
                let mut sum = [0.0; 3];
                s.faces(touch, b, |j| sum = add(sum, spreads.get(j).copied().unwrap_or_default()))?;
                let normal = mdl_normalize_vec3(sum);
                for s in same {
                    if let Some(o) = out.get_mut(s.normal as usize) {
                        *o = normal;
                    }
                }
            }
            self.normals.push(out, b)?;
        }
        Ok(())
    }
}
