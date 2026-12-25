//! What each kind of node adds in a compiled file. A compiled mesh is already post-processed: welded vertices, and
//! faces with their neighbours and planes, which is what the post-process makes of a text one.

use super::binary::{byte, float, half, int, letters, resref, uint, vec3, File};
use super::list::List;
use super::plain::{self, Plain};
use super::{
    lex, AabbNode, AnimMesh, Budget, Dangly, Emitter, Face, Light, Mesh, Node, Reference, Skin, Stop, Vec3, Vec4,
};
use crate::formats::mdl_binary::{
    fits_span, fits_u32_span, walk_aabb_tree, PAYLOAD_AABB, PAYLOAD_ANIMMESH, PAYLOAD_DANGLY,
    PAYLOAD_EMITTER, PAYLOAD_LIGHT, PAYLOAD_MESH, PAYLOAD_REFERENCE, PAYLOAD_SKIN,
};

/// The file's offset for an array that is not there.
const NONE: u32 = 0xFFFF_FFFF;

/// Longest bone map kept: one entry per node of a skeleton, and no model holds more nodes than the walk keeps.
const MAX_BONE_MAP: i32 = 65_536;

const FACE_BYTES: usize = 0x20;

/// Steps to look at one face of the file, and to gather one vertex of one frame of a pool.
const FACE_STEPS: u64 = 4;
const POOL_STEPS: u64 = 8;

// Where a node block states what, from its start.
mod mesh_at {
    pub const FACES: usize = 0x78;
    pub const FACE_COUNT: usize = 0x7c;
    pub const BMIN: usize = 0x84;
    pub const BMAX: usize = 0x90;
    pub const RADIUS: usize = 0x9c;
    pub const AVERAGE: usize = 0xa0;
    pub const DIFFUSE: usize = 0xac;
    pub const AMBIENT: usize = 0xb8;
    pub const SPECULAR: usize = 0xc4;
    pub const SHININESS: usize = 0xd0;
    pub const SHADOW: usize = 0xd4;
    pub const BEAMING: usize = 0xd8;
    pub const RENDER: usize = 0xdc;
    pub const TRANSPARENCY_HINT: usize = 0xe0;
    pub const RENDER_HINT: usize = 0xe4;
    pub const TEXTURES: [usize; 3] = [0xe8, 0x128, 0x168];
    pub const MATERIAL: usize = 0x1a8;
    pub const TILE_FADE: usize = 0x1e8;
    pub const LEFTOVER: usize = 0x1f8;
    pub const LEFTOVER_COUNT: usize = 0x1fc;
    pub const GROUP_SIZES: usize = 0x204;
    pub const GROUP_SIZES_COUNT: usize = 0x208;
    pub const GROUPS: usize = 0x210;
    pub const GROUP_COUNT: usize = 0x214;
    pub const INDICES: usize = 0x21c;
    pub const INDEX_COUNT: usize = 0x220;
    pub const POSITIONS: usize = 0x22c;
    pub const VERTEX_COUNT: usize = 0x230;
    pub const UV_SET_COUNT: usize = 0x232;
    pub const UV: [usize; 4] = [0x234, 0x238, 0x23c, 0x240];
    pub const NORMALS: usize = 0x244;
    pub const COLORS: usize = 0x248;
    pub const TANGENTS: usize = 0x258;
    pub const HANDEDNESS: usize = 0x260;
    pub const ROTATE_TEXTURE: usize = 0x265;
    pub const SURFACE_AREA: usize = 0x268;
}

/// Reads the payloads whose bits `mask` has, which the walk found to lie inside the block.
pub(super) fn read(f: &mut File, at: usize, mask: u32, n: &mut Node) -> Result<(), Stop> {
    let b = f.b;
    if mask & PAYLOAD_MESH != 0 {
        n.mesh = Some(b.boxed(mesh(f, at)?)?);
    }
    let verts = n.mesh.as_ref().map_or(0, |m| m.positions.len());
    if mask & PAYLOAD_SKIN != 0 {
        n.skin = Some(b.boxed(skin(f, at, verts)?)?);
    }
    if mask & PAYLOAD_ANIMMESH != 0 {
        n.anim_mesh = Some(b.boxed(anim_mesh(f, at, verts)?)?);
    }
    if mask & PAYLOAD_DANGLY != 0 {
        n.dangly = Some(b.boxed(Dangly {
            displacement: float(f.model, at + 0x27c),
            tightness: float(f.model, at + 0x280),
            period: float(f.model, at + 0x284),
            constraints: f.model_array(at + 0x270, at + 0x274)?,
        })?);
    }
    if mask & PAYLOAD_AABB != 0 {
        if let Some(m) = n.mesh.as_deref_mut() {
            // only ever drawn as a debug view, whatever the file says
            (m.walk_mesh, m.render, m.shadow) = (true, false, false);
        }
        n.aabb = Some(aabb(f, at)?);
    }
    if mask & PAYLOAD_LIGHT != 0 {
        n.light = Some(b.boxed(light(f, at)?)?);
    }
    if mask & PAYLOAD_EMITTER != 0 {
        n.emitter = Some(b.boxed(emitter(f.model, at, b)?)?);
    }
    if mask & PAYLOAD_REFERENCE != 0 {
        n.reference = Some(b.boxed(Reference {
            model: resref(f.model, at + 0x70, 64, b)?,
            reattachable: int(f.model, at + 0xb0) != 0,
        })?);
    }
    Ok(())
}

impl File<'_> {
    /// Whether `count` elements at `at` of the model block are there, counted where they are not. Being in the file is
    /// not enough, for every node may aim at the same bytes: what is made of them is charged.
    fn fits(&mut self, at: i32, count: i32, stride: usize) -> bool {
        if count <= 0 {
            return false;
        }
        let fits = fits_span(i64::from(at), i64::from(count), stride as i64, self.model.len());
        self.clamped = self.clamped.wrapping_add(i32::from(!fits));
        fits
    }

    /// The same for `count` elements of the raw block, where one that is missing is not counted.
    fn fits_raw(&self, at: u32, count: usize, stride: usize) -> bool {
        i32::try_from(count).is_ok_and(|n| fits_u32_span(at, n, stride as i64, self.raw.len()))
    }

    /// The array whose offset and count the block states at those two places; nothing where it is not there.
    fn model_array<T: Plain>(&mut self, at: usize, count: usize) -> Result<List<T>, Stop> {
        let (at, count, stride) = (int(self.model, at), int(self.model, count), size_of::<T>());
        if !self.fits(at, count, stride) {
            return Ok(List::default());
        }
        plain::list(self.model, at as usize, count as usize, self.b)
    }

    /// One stream of the raw block, an element a vertex.
    fn stream<T: Plain>(&mut self, at: u32, verts: usize) -> Result<List<T>, Stop> {
        if !self.fits_raw(at, verts, size_of::<T>()) {
            return Ok(List::default());
        }
        plain::list(self.raw, at as usize, verts, self.b)
    }

    /// A stream the file should have: one it states and cannot supply is counted.
    fn stated_stream<T: Plain>(&mut self, at: u32, verts: usize) -> Result<List<T>, Stop> {
        let v = self.stream(at, verts)?;
        if v.is_empty() && at != NONE && verts > 0 {
            self.clamped = self.clamped.wrapping_add(1);
        }
        Ok(v)
    }

    /// `count` indices of the raw block. A compiled mesh can have good faces and stale indices, so each list is held
    /// to the mesh's own vertices. The one list a mesh draws with falls back to its faces; another keeps the triangles
    /// that are whole.
    fn indices(&mut self, at: usize, count: usize, m: &Mesh, primary: bool) -> Result<List<u32>, Stop> {
        let b = self.b;
        let (shorts, _) = self.raw.get(at..).unwrap_or_default().as_chunks::<2>();
        let shorts = shorts.get(..count).unwrap_or_default();
        let v = List::of(shorts.iter().map(|i| u32::from(u16::from_le_bytes(*i))), b)?;
        let bad = |i: &u32| *i as usize >= m.positions.len();
        let last = v.all(b)?.iter().fold(0, |last, i| last.max(*i));
        if count % 3 == 0 && (v.is_empty() || !bad(&last)) {
            return Ok(v);
        }
        if primary && !m.faces.is_empty() {
            return corners(&m.faces, b);
        }
        let mut whole = List::room(v.len(), b)?;
        let (triangles, _) = v.all(b)?.as_chunks::<3>();
        for t in triangles.iter().filter(|t| !t.iter().any(bad)) {
            whole.extend(t.iter().copied(), b)?;
        }
        Ok(whole)
    }
}

/// The three corners of every face, which is what a mesh without indices draws.
pub(super) fn corners(faces: &List<Face>, b: &Budget) -> Result<List<u32>, Stop> {
    let mut v = List::room(faces.len() * 3, b)?;
    let to = v.room_for(faces.len() * 3, b)?;
    faces.all(b)?.iter().for_each(|f| to.extend(f.v.map(|c| c as u32)));
    Ok(v)
}

fn mesh(f: &mut File, at: usize) -> Result<Mesh, Stop> {
    use mesh_at as T;
    let (s, b) = (f.model, f.b);
    let name = |o: usize| resref(s, at + o, 64, b);
    let [t0, t1, t2] = T::TEXTURES;
    let mut m = Mesh {
        bmin: vec3(s, at + T::BMIN),
        bmax: vec3(s, at + T::BMAX),
        radius: float(s, at + T::RADIUS),
        average: vec3(s, at + T::AVERAGE),
        diffuse: vec3(s, at + T::DIFFUSE),
        ambient: vec3(s, at + T::AMBIENT),
        specular: vec3(s, at + T::SPECULAR),
        shininess: float(s, at + T::SHININESS),
        shadow: int(s, at + T::SHADOW) != 0,
        beaming: int(s, at + T::BEAMING) != 0,
        render: int(s, at + T::RENDER) != 0,
        transparency_hint: int(s, at + T::TRANSPARENCY_HINT),
        render_hint_id: int(s, at + T::RENDER_HINT),
        tile_fade: int(s, at + T::TILE_FADE),
        rotate_texture: byte(s, at + T::ROTATE_TEXTURE) != 0,
        surface_area: float(s, at + T::SURFACE_AREA),
        textures: [name(t0)?, name(t1)?, name(t2)?],
        material: name(T::MATERIAL)?,
        ..Mesh::default()
    };
    let (faces, face_count) = (int(s, at + T::FACES), int(s, at + T::FACE_COUNT));
    let has_faces = f.fits(faces, face_count, FACE_BYTES);
    let verts = usize::from(half(s, at + T::VERTEX_COUNT));
    if verts == 0 {
        return Ok(m);
    }
    m.positions = f.stated_stream(uint(s, at + T::POSITIONS), verts)?;
    if has_faces {
        // a face outside the vertices would be read outside them by whatever tests a hit
        let inside = |f: &Face| f.v.iter().all(|c| (*c as usize) < m.positions.len());
        let block = s.get(faces as usize..).unwrap_or_default();
        let (all, _) = block.as_chunks::<FACE_BYTES>();
        let count = face_count as usize;
        // a node may state more faces than are good, and every node the same ones
        b.steps(count as u64 * FACE_STEPS)?;
        m.faces = List::room(count, b)?;
        m.faces.room_for(count, b)?.extend(all.iter().take(count).map(face).filter(inside));
    }
    m.normals = f.stated_stream(uint(s, at + T::NORMALS), verts)?;
    let tangents: List<Vec3> = f.stream(uint(s, at + T::TANGENTS), verts)?;
    if !tangents.is_empty() {
        let hand = f.stream(uint(s, at + T::HANDEDNESS), verts)?;
        let hand = |i| hand.get(i).copied().unwrap_or(1.0);
        m.tangents = List::of(tangents.all(b)?.iter().enumerate().map(|(i, [x, y, z])| [*x, *y, *z, hand(i)]), b)?;
    }
    for (set, o) in m.uv.iter_mut().zip(T::UV) {
        *set = f.stated_stream(uint(s, at + o), verts)?;
    }
    m.colors = f.stream(uint(s, at + T::COLORS), verts)?;

    m.group_counts = f.model_array(at + T::GROUP_SIZES, at + T::GROUP_SIZES_COUNT)?;
    m.leftover_faces = f.model_array(at + T::LEFTOVER, at + T::LEFTOVER_COUNT)?;
    let (groups, group_count) = (int(s, at + T::GROUPS), int(s, at + T::GROUP_COUNT));
    if f.fits(groups, group_count, 4) && m.group_counts.len() >= group_count as usize {
        let n = group_count as usize;
        let mut lists = List::room(n, b)?;
        let mut sizes = core::mem::take(&mut m.group_counts);
        for (g, size) in sizes.all_mut(b)?.iter_mut().take(n).enumerate() {
            let off = uint(s, groups as usize + g * 4);
            let count = (*size).max(0) as usize;
            let list = if f.fits_raw(off, count, 2) { f.indices(off as usize, count, &m, n == 1)? } else { List::default() };
            *size = list.len() as i32;
            lists.push(list, b)?;
        }
        m.group_counts = sizes;
        m.groups = lists;
        // one array, held twice
        m.indices = m.groups.get_mut(0).map(core::mem::take).unwrap_or_default();
        m.indices_are_group0 = !m.indices.is_empty();
    }
    if m.indices.is_empty() {
        let (off, count) = (uint(s, at + T::INDICES), int(s, at + T::INDEX_COUNT).max(0) as usize);
        if f.fits_raw(off, count, 2) {
            m.indices = f.indices(off as usize, count, &m, true)?;
        }
    }
    if m.indices.is_empty() {
        m.indices = corners(&m.faces, b)?;
    }
    if m.groups.len() == 1 && !m.indices_are_group0 {
        m.indices_are_group0 = !m.indices.is_empty();
        if let Some(size) = m.group_counts.get_mut(0) {
            *size = m.indices.len() as i32;
        }
    }
    m.uv_set_count = i32::from(half(s, at + T::UV_SET_COUNT));
    Ok(m)
}

/// Plane, surface, three neighbours and three corners. A compiled face has no smoothing group left.
fn face(s: &[u8; FACE_BYTES]) -> Face {
    Face {
        normal: vec3(s, 0),
        distance: float(s, 0xc),
        surface: int(s, 0x10),
        adjacent: core::array::from_fn(|i| i32::from(half(s, 0x14 + i * 2) as i16)),
        v: core::array::from_fn(|i| i32::from(half(s, 0x1a + i * 2))),
        smooth_group: 0,
    }
}

fn skin(f: &mut File, at: usize, verts: usize) -> Result<Skin, Stop> {
    let (s, b) = (f.model, f.b);
    let mut k = Skin {
        weights: f.stream(uint(s, at + 0x27c), verts)?,
        slots: f.stream(uint(s, at + 0x280), verts)?,
        ..Skin::default()
    };
    let packed = |v: &[u16; 4]| u32::from_le_bytes(v.map(|slot| if slot < 64 { slot as u8 } else { 0 }));
    k.bones = List::of(k.slots.all(b)?.iter().map(packed), b)?;
    let (map, map_count) = (int(s, at + 0x284), int(s, at + 0x288));
    if map_count > MAX_BONE_MAP {
        f.clamped = f.clamped.wrapping_add(1);
    } else if f.fits(map, map_count, 2) {
        k.bone_nodes_are_map = true;
        let map = plain::list::<i16>(s, map as usize, map_count as usize, b)?;
        k.bone_nodes = List::of(map.all(b)?.iter().map(|n| i32::from(*n)), b)?;
    }
    // the engine's quaternion is w first
    k.bind_rotation = f.model_array::<Vec4>(at + 0x28c, at + 0x290)?;
    k.bind_rotation.all_mut(b)?.iter_mut().for_each(|q| q.rotate_left(1));
    k.bind_translation = f.model_array(at + 0x298, at + 0x29c)?;
    k.bone_constants = f.model_array(at + 0x2a4, at + 0x2a8)?;
    Ok(k)
}

/// The two pools of morph frames the engine generated, not the lists the text file stated. They hold every frame of
/// vertex 0, then of vertex 1.
fn anim_mesh(f: &mut File, at: usize, verts: usize) -> Result<AnimMesh, Stop> {
    let (s, b) = (f.model, f.b);
    let frames = |pool: usize, count: usize, stride: usize| {
        let (at, frames) = (int(s, at + pool), int(s, at + count));
        let all = verts as i64 * i64::from(frames);
        let fits = at > 0 && fits_span(i64::from(at), all, stride as i64, s.len());
        fits.then_some((at as usize, frames as usize))
    };
    let positions = frames(0x298, 0x2a0, size_of::<Vec3>());
    let mut a = AnimMesh { sample_period: float(s, at + 0x270), ..AnimMesh::default() };
    a.positions = pool(s, positions, verts, b)?;
    let uvs = frames(0x29c, 0x2a4, 8);
    a.uvs = pool(s, uvs, verts, b)?;
    Ok(a)
}

type Frames<const N: usize> = List<List<[f32; N]>>;

fn pool<const N: usize>(s: &[u8], at: Option<(usize, usize)>, verts: usize, b: &Budget) -> Result<Frames<N>, Stop> {
    let Some((at, frames)) = at else { return Ok(List::default()) };
    let mut all = List::room(frames, b)?;
    for f in 0..frames {
        let one = |v: usize| core::array::from_fn(|i| float(s, at + ((v * frames + f) * N + i) * 4));
        // a frame's vertices lie far apart
        b.steps(verts as u64 * POOL_STEPS)?;
        all.push(List::of((0..verts).map(one), b)?, b)?;
    }
    Ok(all)
}

fn aabb(f: &mut File, at: usize) -> Result<List<AabbNode>, Stop> {
    let s = f.model;
    let plan = walk_aabb_tree(s, int(s, at + 0x270), f.b)?;
    List::of(plan.iter().map(|p| {
        let at = p.at.max(0) as usize;
        AabbNode {
            bmin: vec3(s, at),
            bmax: vec3(s, at + 0xc),
            left: p.left,
            right: p.right,
            face: int(s, at + 0x20),
            plane: int(s, at + 0x24),
        }
    }), f.b)
}

fn light(f: &mut File, at: usize) -> Result<Light, Stop> {
    let (s, b) = (f.model, f.b);
    let on = |o: usize| int(s, at + o) != 0;
    let mut l = Light {
        flare_radius: float(s, at + 0x70),
        priority: int(s, at + 0xb0),
        ambient_only: on(0xb4),
        dynamic: on(0xb8),
        affect_dynamic: on(0xbc),
        shadow: on(0xc0),
        generate_flare: on(0xc4),
        fading: on(0xc8),
        flare_sizes: f.model_array(at + 0x80, at + 0x84)?,
        flare_positions: f.model_array(at + 0x8c, at + 0x90)?,
        flare_colors: f.model_array(at + 0x98, at + 0x9c)?,
        flare_textures: List::default(),
    };
    let names: List<i32> = f.model_array(at + 0xa4, at + 0xa8)?;
    l.flare_textures = List::room(names.len(), b)?;
    for &o in names.all(b)? {
        // a name runs to its NUL, however far that is, and all may aim at the same long one; an offset of 0 is none
        let name = if o > 0 { letters(s, o as usize, usize::MAX) } else { &[] };
        l.flare_textures.push(lex::lower(name, b)?, b)?;
    }
    Ok(l)
}

fn emitter(s: &[u8], at: usize, b: &Budget) -> Result<Emitter, Stop> {
    Ok(Emitter {
        dead_space: float(s, at + 0x70),
        blast_radius: float(s, at + 0x74),
        blast_length: float(s, at + 0x78),
        xgrid: int(s, at + 0x7c),
        ygrid: int(s, at + 0x80),
        spawn_type: int(s, at + 0x84),
        update: resref(s, at + 0x88, 32, b)?,
        render: resref(s, at + 0xa8, 32, b)?,
        blend: resref(s, at + 0xc8, 32, b)?,
        texture: resref(s, at + 0xe8, 64, b)?,
        chunk: resref(s, at + 0x128, 16, b)?,
        two_sided: int(s, at + 0x138) != 0,
        looping: int(s, at + 0x13c) != 0,
        render_order: i32::from(half(s, at + 0x140) as i16),
        flags: uint(s, at + 0x144),
    })
}
