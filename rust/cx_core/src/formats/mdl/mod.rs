//! The model parser: a `.mdl` file, text or compiled, to the [`Model`] the renderer keeps, post-processed as the
//! engine does it. A file is untrusted: every index is checked, every size a file states is bounded before anything
//! is reserved for it, and nothing here panics on what a file says. [`pack`] writes a model as one block of bytes.

mod ascii;
mod ascii_arrays;
mod ascii_fields;
mod ascii_tree;
mod binary;
mod binary_payload;
mod edges;
mod lex;
mod list;
pub mod pack;
mod plain;
mod post;
mod table;
mod room;
pub mod tangents;
#[cfg(test)]
mod tests;
mod weld;

use alloc::boxed::Box;
use core::fmt;

use super::budget::{Budget, Short};
use list::List;

/// The largest file accepted.
pub const MAX_MODEL_BYTES: usize = 256 * 1024 * 1024;

/// Bytes one parse may ask for per input byte, all it ever asks for taken together. What an exporter writes takes up to
/// twenty: a mesh of one-digit coordinates, thousands of frames of one. A file that means harm, every node aiming at one
/// shared vertex pool or thousands of frames over thousands of faces, takes more by orders of magnitude.
const DECODE_BYTES_PER_INPUT_BYTE: u64 = 32;

/// The floor of that. A mesh of one triangle takes more than its few lines do, and a file may hold a node limit of them.
const DECODE_BYTES_FLOOR: u64 = 512 << 20;

/// Steps the work of one parse may take per input byte, and their floor. Most searches are over at once in any file; what
/// is left looks through the faces at a vertex or the events before a time: a few in a real model, but all of them in
/// one made for it.
const STEPS_PER_INPUT_BYTE: u64 = 96;
const STEPS_FLOOR: u64 = 1 << 30;

pub(crate) type Vec2 = [f32; 2];
pub(crate) type Vec3 = [f32; 3];
pub(crate) type Vec4 = [f32; 4];

/// A name as the file spells it, one byte a letter (Latin-1).
pub type Name = Box<[u8]>;

/// The kinds in the order of the C# enum, which the block carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Dummy,
    Light,
    Emitter,
    Camera,
    Reference,
    TriMesh,
    Skin,
    AnimMesh,
    Dangly,
    Aabb,
    Trigger,
}

impl Kind {
    /// The node-type bits a compiled file states for the kind.
    pub fn flags(self) -> u32 {
        match self {
            Kind::Dummy => 1,
            Kind::Light => 3,
            Kind::Emitter => 5,
            Kind::Camera => 9,
            Kind::Reference => 0x11,
            Kind::TriMesh => 0x21,
            Kind::Skin => 0x61,
            Kind::AnimMesh => 0xa1,
            Kind::Dangly => 0x121,
            Kind::Aabb => 0x221,
            Kind::Trigger => 0x421,
        }
    }

    /// The class the engine makes for a compiled node's bits; a set it does not know is a plain node.
    pub fn of_flags(flags: u32) -> Kind {
        const ALL: [Kind; 11] = [
            Kind::Dummy, Kind::Light, Kind::Emitter, Kind::Camera, Kind::Reference, Kind::TriMesh, Kind::Skin,
            Kind::AnimMesh, Kind::Dangly, Kind::Aabb, Kind::Trigger,
        ];
        ALL.into_iter().find(|k| k.flags() == flags).unwrap_or_default()
    }

    fn is_mesh(self) -> bool {
        matches!(self, Kind::TriMesh | Kind::Skin | Kind::AnimMesh | Kind::Dangly | Kind::Aabb)
    }
}

/// Controller ids the reader itself looks at, in the engine's numbering.
pub(crate) mod ctl {
    pub const POSITION: i32 = 8;
    pub const ORIENTATION: i32 = 20;
    pub const SCALE: i32 = 36;
}

#[derive(Default, Debug)]
pub struct Model {
    pub stated_name: Name,
    pub super_name: Name,
    pub classification: u8,
    pub fog: bool,
    pub anim_scale: f32,
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub radius: f32,
    pub node_id_next: i32,
    pub from_ascii: bool,
    pub content_hash: u64,
    pub refusals: i32,
    pub refusal_note: Note,
    pub nodes: List<Node>,
    pub anims: List<Anim>,
    /// The keys of every track, for a model has tens of thousands: a [`Track`] says which are its own.
    pub floats: List<f32>,
}

impl Model {
    /// The material each node names, in node order: a mesh's `materialname` or first texture, an emitter's texture.
    pub fn materials(&self, b: &Budget) -> Result<impl Iterator<Item = &[u8]>, Stop> {
        let named = self.nodes.all(b)?.iter()
            .filter_map(|n| match (&n.mesh, &n.emitter) {
                (Some(m), _) => Some(m.material_or_texture()),
                (None, Some(e)) => Some(&*e.texture),
                (None, None) => None,
            })
            .filter(|name| !name.is_empty());
        Ok(named)
    }
}

#[derive(Debug)]
pub struct Node {
    pub name: Name,
    pub kind: Kind,
    pub parent: i32,
    pub part_number: i32,
    pub file_index: i32,
    pub content_flags: u32,
    pub inherit_color: bool,
    pub children: List<i32>,
    pub position: Vec3,
    pub orientation: Vec4,
    pub scale: f32,
    pub tracks: List<Track>,
    pub mesh: Option<Box<Mesh>>,
    pub skin: Option<Box<Skin>>,
    pub dangly: Option<Box<Dangly>>,
    pub anim_mesh: Option<Box<AnimMesh>>,
    /// A walkmesh's tree, pre-order.
    pub aabb: Option<List<AabbNode>>,
    pub light: Option<Box<Light>>,
    pub emitter: Option<Box<Emitter>>,
    pub reference: Option<Box<Reference>>,
}

impl Default for Node {
    fn default() -> Self {
        Node {
            name: Name::default(),
            kind: Kind::Dummy,
            parent: -1,
            part_number: 0,
            file_index: 0,
            content_flags: 0,
            inherit_color: false,
            children: List::default(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            tracks: List::default(),
            mesh: None,
            skin: None,
            dangly: None,
            anim_mesh: None,
            aabb: None,
            light: None,
            emitter: None,
            reference: None,
        }
    }
}

impl Node {
    /// The rest pose the scene reads: key 0 of the first position, orientation and scale track.
    fn rest_pose(&mut self, floats: &List<f32>, b: &Budget) -> Result<(), Stop> {
        let (mut position, mut orientation, mut scale) = (None, None, None);
        for t in self.tracks.all(b)? {
            match t.id {
                ctl::POSITION => _ = position.get_or_insert(t),
                ctl::ORIENTATION => _ = orientation.get_or_insert(t),
                ctl::SCALE => _ = scale.get_or_insert(t),
                _ => {}
            }
        }
        if let Some([x, y, z]) = position.and_then(|t| t.key0(floats)) {
            self.position = [x, y, z];
        }
        if let Some([x, y, z, w]) = orientation.and_then(|t| t.key0(floats)) {
            self.orientation = [x, y, z, w];
        }
        if let Some([s]) = scale.and_then(|t| t.key0(floats)) {
            self.scale = s;
        }
        Ok(())
    }
}

/// One controller: a time a key, and `columns` floats a key, three times that for a Bezier one.
#[derive(Default, Debug)]
pub struct Track {
    pub id: i32,
    pub columns: i32,
    pub bezier: bool,
    pub empty_single: bool,
    /// Its times are `keys` of the model's floats from `at` on, its values the next `values`.
    at: usize,
    keys: usize,
    values: usize,
}

impl Track {
    pub fn times<'f>(&self, floats: &'f List<f32>, b: &Budget) -> Result<&'f [f32], Stop> {
        floats.run(self.at, self.keys, b)
    }

    pub fn values<'f>(&self, floats: &'f List<f32>, b: &Budget) -> Result<&'f [f32], Stop> {
        floats.run(self.at + self.keys, self.values, b)
    }

    /// Its first `N` values, where it has as many.
    fn key0<const N: usize>(&self, floats: &List<f32>) -> Option<[f32; N]> {
        let mut key = [0.0; N];
        for (i, v) in key.iter_mut().enumerate() {
            *v = *floats.get(self.at + self.keys + i).filter(|_| i < self.values)?;
        }
        Some(key)
    }
}

#[derive(Debug)]
pub struct Mesh {
    pub positions: List<Vec3>,
    pub normals: List<Vec3>,
    pub tangents: List<Vec4>,
    pub uv: [List<Vec2>; 4],
    pub colors: List<u32>,
    /// How far the surface may move at each vertex before it meets another of the model ([`room`]), or none.
    pub room: Option<Box<List<f32>>>,
    pub indices: List<u32>,
    pub faces: List<Face>,
    pub textures: [Name; 3],
    pub material: Name,
    pub render_hint: Name,
    pub render_hint_id: i32,
    pub diffuse: Vec3,
    pub ambient: Vec3,
    pub specular: Vec3,
    pub shininess: f32,
    pub transparency_hint: i32,
    pub tile_fade: i32,
    pub render: bool,
    pub shadow: bool,
    pub beaming: bool,
    pub lightmapped: bool,
    pub rotate_texture: bool,
    pub walk_mesh: bool,
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub average: Vec3,
    pub radius: f32,
    pub surface_area: f32,
    pub uv_set_count: i32,
    pub group_counts: List<i32>,
    pub groups: List<List<u32>>,
    /// The first group is the index list itself, one array and not two equal ones; `groups[0]` is empty then.
    pub indices_are_group0: bool,
    pub leftover_faces: List<u32>,
    /// What a text file authored, which the post-process welds and keeps.
    pub raw: Option<Box<Raw>>,
}

impl Default for Mesh {
    fn default() -> Self {
        Mesh {
            positions: List::default(),
            normals: List::default(),
            tangents: List::default(),
            uv: Default::default(),
            colors: List::default(),
            room: None,
            indices: List::default(),
            faces: List::default(),
            textures: Default::default(),
            material: Name::default(),
            render_hint: Name::default(),
            render_hint_id: 0,
            diffuse: [1.0; 3],
            ambient: [1.0; 3],
            specular: [0.0; 3],
            shininess: 0.0,
            transparency_hint: 0,
            tile_fade: 0,
            render: true,
            shadow: true,
            beaming: false,
            lightmapped: false,
            rotate_texture: false,
            walk_mesh: false,
            bmin: [0.0; 3],
            bmax: [0.0; 3],
            average: [0.0; 3],
            radius: 0.0,
            surface_area: 0.0,
            uv_set_count: 0,
            group_counts: List::default(),
            groups: List::default(),
            indices_are_group0: false,
            leftover_faces: List::default(),
            raw: None,
        }
    }
}

impl Mesh {
    /// The material whose render hint a mesh without its own takes: `materialname`, or its first texture.
    fn material_or_texture(&self) -> &[u8] {
        if self.material.is_empty() { &self.textures[0] } else { &self.material }
    }
}

/// One face, in the field order of the C# struct.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
#[repr(C)]
pub struct Face {
    pub v: [i32; 3],
    pub smooth_group: i32,
    pub surface: i32,
    pub adjacent: [i32; 3],
    pub normal: Vec3,
    pub distance: f32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
#[repr(C)]
pub struct RawFace {
    pub v: [i32; 3],
    pub smooth_group: i32,
    pub t: [i32; 3],
    pub surface: i32,
}

#[derive(Default, Debug)]
pub struct Raw {
    pub verts: List<Vec3>,
    pub tverts: [List<Vec3>; 4],
    pub tex_indices: [List<Vec3>; 3],
    pub colors: List<Vec3>,
    pub normals: List<Vec3>,
    pub tangents: List<Vec4>,
    pub faces: List<RawFace>,
    pub mirror: List<i32>,
}

#[derive(Default, Debug)]
pub struct Skin {
    pub weights: List<Vec4>,
    pub bones: List<u32>,
    pub slots: List<[u16; 4]>,
    pub influences: List<i32>,
    pub bone_nodes: List<i32>,
    pub bone_nodes_are_map: bool,
    pub bone_names: List<Name>,
    pub bone_constants: List<i32>,
    pub bind_rotation: List<Vec4>,
    pub bind_translation: List<Vec3>,
    /// A text file's `weights` block named the bones, and [`Self::bone_nodes`] waits for the tree.
    named: bool,
}

#[derive(Default, Debug)]
pub struct Dangly {
    pub constraints: List<f32>,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
}

/// Morph frames, one list of vertices each.
#[derive(Default, Debug)]
pub struct AnimMesh {
    pub sample_period: f32,
    pub positions: List<List<Vec3>>,
    pub uvs: List<List<Vec2>>,
    pub normals: List<List<Vec3>>,
}

/// One node of a walkmesh's tree, in the field order of the C# struct.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
#[repr(C)]
pub struct AabbNode {
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub left: i32,
    pub right: i32,
    pub face: i32,
    pub plane: i32,
}

#[derive(Debug)]
pub struct Light {
    pub flare_radius: f32,
    pub priority: i32,
    pub ambient_only: bool,
    pub dynamic: bool,
    pub affect_dynamic: bool,
    pub shadow: bool,
    pub generate_flare: bool,
    pub fading: bool,
    pub flare_textures: List<Name>,
    pub flare_sizes: List<f32>,
    pub flare_positions: List<f32>,
    pub flare_colors: List<Vec3>,
}

impl Default for Light {
    fn default() -> Self {
        Light {
            flare_radius: 0.0,
            priority: 5,
            ambient_only: false,
            dynamic: true,
            affect_dynamic: true,
            shadow: true,
            generate_flare: false,
            fading: true,
            flare_textures: List::default(),
            flare_sizes: List::default(),
            flare_positions: List::default(),
            flare_colors: List::default(),
        }
    }
}

#[derive(Default, Debug)]
pub struct Emitter {
    pub update: Name,
    pub render: Name,
    pub blend: Name,
    pub texture: Name,
    pub chunk: Name,
    pub xgrid: i32,
    pub ygrid: i32,
    pub spawn_type: i32,
    pub render_order: i32,
    pub flags: u32,
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub two_sided: bool,
    pub looping: bool,
}

#[derive(Default, Debug)]
pub struct Reference {
    pub model: Name,
    pub reattachable: bool,
}

#[derive(Default, Debug)]
pub struct Anim {
    pub name: Name,
    pub length: f32,
    pub trans_time: f32,
    pub root: Name,
    pub raw_node_count: i32,
    pub events: List<Event>,
    pub nodes: List<AnimNode>,
}

#[derive(Default, Debug)]
pub struct Event {
    pub time: f32,
    pub name: Name,
}

#[derive(Debug)]
pub struct AnimNode {
    pub name: Name,
    pub kind: Kind,
    pub declared_index: i32,
    pub part_number: i32,
    pub parent: i32,
    pub tracks: List<Track>,
    pub anim_mesh: Option<Box<AnimMesh>>,
}

/// What [`Model::refusals`] counts, in words once they are written: they take no memory before.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Note {
    #[default]
    Nothing,
    Text { clamped: i32, orphans: i32 },
    Compiled { cycles: i32, clamped: i32 },
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Note::Nothing => Ok(()),
            Note::Text { clamped, orphans } => write!(
                f,
                "{clamped} count(s)/depth(s) the file cannot supply, {orphans} node(s) with an unresolvable parent"
            ),
            Note::Compiled { cycles, clamped } => write!(
                f,
                "{cycles} cyclic/out-of-range node link(s), {clamped} count(s) the file cannot supply"
            ),
        }
    }
}

/// Why a file is no model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Short,
    Large(usize),
    Wrapper { model: i32, raw: i32, of: usize },
    Geometry(u8),
    Root(i32),
    Node(i32),
    NoNodes,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::Short => f.write_str("shorter than a model header"),
            Why::Large(bytes) => write!(f, "model exceeds {MAX_MODEL_BYTES} byte ceiling ({bytes} bytes)"),
            Why::Wrapper { model, raw, of } => write!(f, "wrapper claims {model}+{raw} of {of}"),
            Why::Geometry(kind) => write!(f, "geometry type {kind} is not a model"),
            Why::Root(at) => write!(f, "root node offset {at} outside the model block"),
            Why::Node(at) => write!(f, "node offset {at} outside the model block"),
            Why::NoNodes => f.write_str("no nodes"),
        }
    }
}

/// Why a parse ended without a model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// The file is no model this parser accepts.
    Refused(Why),
    /// The file decodes to more than its budget.
    Budget,
    /// The file's searches take more steps than any real model's.
    Steps,
    /// The file names an element no array can have.
    Index,
    /// There is no memory for what the file states.
    NoRoom,
    /// The host's answer to a question ended the parse; it knows why.
    Host,
}

/// The words of the refusal, as the log has always had them.
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Stop::Refused(why) => return why.fmt(f),
            Stop::Budget => "InvalidDataException: decoded size passes the per-parse decode budget",
            Stop::Steps => "InvalidDataException: the model takes more work than the per-parse limit",
            Stop::Index => "IndexOutOfRangeException: Index was outside the bounds of the array.",
            Stop::NoRoom => "OutOfMemoryException: Insufficient memory to continue the execution of the program.",
            Stop::Host => "",
        })
    }
}

impl From<Short> for Stop {
    fn from(short: Short) -> Stop {
        match short {
            Short::Bytes => Stop::Budget,
            Short::Steps => Stop::Steps,
            Short::Memory => Stop::NoRoom,
        }
    }
}

/// What a parse asks of whoever runs it. Either answer may end the parse.
pub trait Host {
    /// The materials the parsed nodes name, one per node that names one and in node order, before the post-process.
    fn named(&mut self, model: &Model, b: &Budget) -> Result<(), Stop>;
    /// The render hint `material` states, 0 for none or not known yet.
    fn hint(&mut self, material: &[u8]) -> Result<i32, Stop>;
}

/// One parse's budget, counters and host.
pub(crate) struct Ctx<'h> {
    host: &'h mut dyn Host,
    budget: &'h Budget,
    pub tally: Tally,
}

/// What a parse counts beside the model, also when it refuses.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Tally {
    /// Indices the file states that its own arrays do not hold.
    pub out_of_range: u32,
    /// Meshes whose material had no render hint to give.
    pub hint_misses: u32,
}

impl Tally {
    /// Counts `n` indices that lead nowhere.
    fn count(&mut self, n: u32) {
        self.out_of_range = self.out_of_range.wrapping_add(n);
    }
}

impl Ctx<'_> {
    /// The element `i`, or the default for an index the file made up, which is counted.
    #[inline]
    fn at<T: Copy + Default>(&mut self, a: &List<T>, i: i32) -> T {
        match usize::try_from(i).ok().and_then(|i| a.get(i)) {
            Some(v) => *v,
            None => {
                self.tally.count(1);
                T::default()
            }
        }
    }
}

/// What a file of `bytes` bytes may take, from the first look at it to the block its model is written to.
pub fn budget(bytes: usize) -> Budget {
    let each = |floor: u64, each: u64| floor.max(each.saturating_mul(bytes as u64));
    Budget::new(each(DECODE_BYTES_FLOOR, DECODE_BYTES_PER_INPUT_BYTE), each(STEPS_FLOOR, STEPS_PER_INPUT_BYTE))
}

/// Parses `data`, text or compiled: a compiled model opens with a zero word, a text one with its first keyword.
pub fn parse(data: &[u8], host: &mut dyn Host, budget: &Budget) -> (Result<Model, Stop>, Tally) {
    let mut ctx = Ctx { host, budget, tally: Tally::default() };
    let model = parse_in(data, &mut ctx);
    (model, ctx.tally)
}

fn parse_in(data: &[u8], ctx: &mut Ctx) -> Result<Model, Stop> {
    if data.len() < 12 {
        return Err(Stop::Refused(Why::Short));
    }
    if data.len() > MAX_MODEL_BYTES {
        return Err(Stop::Refused(Why::Large(data.len())));
    }
    let compiled = data.starts_with(&[0; 4]);
    let mut m = if compiled { binary::read(data, ctx.budget)? } else { ascii::read(data, ctx)? };
    m.from_ascii = !compiled;
    m.content_hash = content_hash(data);
    ctx.host.named(&m, ctx.budget)?;
    post::run(&mut m, ctx)?;
    room::run(&mut m, ctx.budget)?;
    Ok(m)
}

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const SEED: u64 = 0x27D4_EB2F_1656_67C5;

/// murmur3's final mix.
fn fmix(mut z: u64) -> u64 {
    z = (z ^ (z >> 33)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    z = (z ^ (z >> 33)).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    z ^ (z >> 33)
}

/// A 64-bit hash of a model's source bytes: its identity, whatever container served it.
pub fn content_hash(src: &[u8]) -> u64 {
    let (words, rest) = src.as_chunks::<8>();
    let h = words.iter().fold(SEED ^ u64::from(src.len() as u32), |h, w| {
        (h ^ fmix(u64::from_le_bytes(*w))).rotate_left(27).wrapping_mul(GOLDEN).wrapping_add(SEED)
    });
    let tail = rest.iter().fold(0u64, |t, b| (t << 8) | u64::from(*b));
    fmix(h ^ tail)
}
