//! Pure-Rust NWN:EE binary `.mdl` serializer (`IODispatcher::Write` parity).
//!
//! Produces the exact `{0, model_data_size, raw_data_size}` container, model/animation headers,
//! node headers, controller records + float pools, raw vertex/index streams, and every node
//! payload type (`Dummy`, `Light`, `Emitter`, `Camera`, `Reference`, `TriMesh`, `Skin`,
//! `AnimMesh`, `Dangly`, `Aabb`, `Trigger`) so both vanilla `nwmain` and Alloy's parser
//! load the output cleanly.

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::formats::mdl_binary::{
    AABB_BYTES, AB_LEFT, AB_RIGHT, ANIM_EVENT_COUNT, ANIM_EVENT_OFFSET, CTL_BEZIER, CTL_BYTES,
    CTL_COLUMNS, EVENT_BYTES, MAX_AABB_DEPTH, MAX_AABB_NODES, MAX_DEPTH, MAX_NODES, M_ANIM_COUNT,
    M_ANIM_OFFSETS, M_GEOM_TYPE, M_ROOT, M_WRAPPER, N_CHILD_COUNT, N_CHILD_OFFSET, N_CTL_COUNT,
    N_CTL_DATA_COUNT, N_CTL_DATA_OFFSET, N_CTL_OFFSET, N_HEADER, N_TYPE,
};

/// Binary MDL geometry type bytes (`Model+0x88` / `Animation+0x88`).
pub const GEOM_MODEL: u8 = 2;
pub const GEOM_ANIMATION: u8 = 5;

/// Binary MDL node type bitmasks (`MdlNode+0x98`, file `N_TYPE` at `+0x6c`).
pub const NODE_DUMMY: u32 = 0x01;
pub const NODE_LIGHT: u32 = 0x03;
pub const NODE_EMITTER: u32 = 0x05;
pub const NODE_CAMERA: u32 = 0x09;
pub const NODE_REFERENCE: u32 = 0x11;
pub const NODE_TRIMESH: u32 = 0x21;
pub const NODE_SKIN: u32 = 0x61;
pub const NODE_ANIMMESH: u32 = 0xa1;
pub const NODE_DANGLY: u32 = 0x121;
pub const NODE_AABB: u32 = 0x221;
pub const NODE_TRIGGER: u32 = 0x421;

/// Fixed struct header sizes inside `model_data`.
const MODEL_HEADER_BYTES: usize = 0xe8;
const ANIM_HEADER_FULL_BYTES: usize = 0xc4;
const LIGHT_HEADER_BYTES: usize = 0xcc;
const EMITTER_HEADER_BYTES: usize = 0x148;
const REFERENCE_HEADER_BYTES: usize = 0xb4;
const TRIMESH_HEADER_BYTES: usize = 0x270;
const SKIN_HEADER_BYTES: usize = 0x330;
const ANIMMESH_HEADER_BYTES: usize = 0x2a8;
const DANGLY_HEADER_BYTES: usize = 0x288;
const AABB_HEADER_BYTES: usize = 0x274;
const FACE_BYTES: usize = 0x20;

/// Sentinel stored in optional raw-stream offset fields when the stream is absent.
const RAW_NONE: u32 = 0xffff_ffff;
/// Aurora `VertexPrimitive` triangle-list primitive type written by `MdlNodeTriMesh::BuildVertexIndices`.
const PRIM_TRIANGLES: u32 = 3;

/// Errors returned by [`serialize_mdl`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MdlWriteError {
    EmptyModel,
    TooManyNodes,
    DepthExceeded,
    CycleDetected,
    InvalidChildIndex,
    TooManyVertices,
    TooManyControllerFloats,
    TooManyAabbNodes,
    OffsetOverflow,
}

impl MdlWriteError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EmptyModel => "model has no nodes",
            Self::TooManyNodes => "node count exceeds binary MDL limit",
            Self::DepthExceeded => "node or AABB tree exceeds maximum depth",
            Self::CycleDetected => "cyclic node or AABB reference",
            Self::InvalidChildIndex => "child node index out of range",
            Self::TooManyVertices => "mesh vertex count exceeds 65535",
            Self::TooManyControllerFloats => "node controller float pool exceeds 65535 floats",
            Self::TooManyAabbNodes => "AABB tree exceeds maximum node count",
            Self::OffsetOverflow => "serialized model exceeds 32-bit binary MDL offset range",
        }
    }
}

/// Mode constants shared between `cx_core`, `cx_host`, `cx_ffi`, and managed `ModelCompile`.
pub const COMPILE_MODE_NONE: u8 = 255;
pub const COMPILE_MODE_LOADED_ASCII: u8 = 0;
pub const COMPILE_MODE_LOADED_ALL: u8 = 1;
pub const COMPILE_MODE_SINGLE: u8 = 2;
pub const COMPILE_MODE_ALL_ASCII: u8 = 3;
pub const COMPILE_MODE_ALL_VISIBLE: u8 = 4;

/// Match all CX-handled model compile console commands on a raw `FuncInterp` input line:
/// `compileloadedasciimodels`, `compileloadedmodels`, `compilemodel <name>`,
/// `compileallasciimodels`, and `compileallmodels`.
///
/// Routing all five through `FuncInterp` avoids patching `_Z12compilemodelPc`'s 5-byte short-jump
/// prologue (which funchook refuses to relocate) while working identically for both `~` console and
/// `##` chat on Linux and Windows.
pub fn match_console_cmd(raw: &str) -> Option<(u8, &str)> {
    let trimmed = raw.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let tok_end = trimmed
        .bytes()
        .position(|b| b.is_ascii_whitespace() || b == b'=')
        .unwrap_or(trimmed.len());
    let cmd = &trimmed[..tok_end];
    let rest = trimmed[tok_end..]
        .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '=')
        .trim_end();
    if cmd.eq_ignore_ascii_case("compileloadedasciimodels") {
        Some((COMPILE_MODE_LOADED_ASCII, rest))
    } else if cmd.eq_ignore_ascii_case("compileloadedmodels") {
        Some((COMPILE_MODE_LOADED_ALL, rest))
    } else if cmd.eq_ignore_ascii_case("compilemodel") {
        Some((COMPILE_MODE_SINGLE, rest))
    } else if cmd.eq_ignore_ascii_case("compileallasciimodels") {
        Some((COMPILE_MODE_ALL_ASCII, rest))
    } else if cmd.eq_ignore_ascii_case("compileallmodels") {
        Some((COMPILE_MODE_ALL_VISIBLE, rest))
    } else {
        None
    }
}

/// Parsed headless compile request from process CLI arguments.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HeadlessCompilePlan {
    pub mode: u8,
    pub models: Vec<String>,
    pub out_dir: Option<String>,
}

impl HeadlessCompilePlan {
    pub fn active(&self) -> bool {
        self.mode != COMPILE_MODE_NONE
    }
}

/// Parse process command-line arguments (skipping `argv[0]`) for headless model compilation flags.
///
/// Recognizes both CX flags (`--compile-model <name>`, `--compile-all-ascii`, `--compile-all`,
/// `--compile-loaded-ascii`, `--compile-loaded`, `--compile-out <dir>`) and stock console-command
/// names (`compilemodel <name>`, `compileallasciimodels`, `compileallmodels`,
/// `compileloadedasciimodels`, `compileloadedmodels`).
pub fn parse_headless_compile_args<I, S>(args: I) -> HeadlessCompilePlan
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = args
        .into_iter()
        .map(|s| String::from(s.as_ref()))
        .collect();
    let mut plan = HeadlessCompilePlan {
        mode: COMPILE_MODE_NONE,
        models: Vec::new(),
        out_dir: None,
    };
    let mut i = 1usize; // skip argv[0]
    while i < items.len() {
        let a = items[i].as_str();
        if let Some(rest) = a
            .strip_prefix("--compile-out=")
            .or_else(|| a.strip_prefix("-compile-out="))
        {
            if !rest.is_empty() {
                plan.out_dir = Some(String::from(rest));
            }
            i += 1;
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-out") || a.eq_ignore_ascii_case("-compile-out") {
            if i + 1 < items.len() && !items[i + 1].is_empty() {
                plan.out_dir = Some(items[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(rest) = a
            .strip_prefix("--compile-model=")
            .or_else(|| a.strip_prefix("-compile-model="))
        {
            plan.mode = COMPILE_MODE_SINGLE;
            if !rest.is_empty() {
                plan.models.push(String::from(rest));
            }
            i += 1;
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-model")
            || a.eq_ignore_ascii_case("-compile-model")
            || a.eq_ignore_ascii_case("compilemodel")
        {
            plan.mode = COMPILE_MODE_SINGLE;
            if i + 1 < items.len() && !items[i + 1].starts_with('-') {
                plan.models.push(items[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-all-ascii")
            || a.eq_ignore_ascii_case("-compile-all-ascii")
            || a.eq_ignore_ascii_case("compileallasciimodels")
        {
            plan.mode = COMPILE_MODE_ALL_ASCII;
            i += 1;
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-all")
            || a.eq_ignore_ascii_case("-compile-all")
            || a.eq_ignore_ascii_case("compileallmodels")
        {
            plan.mode = COMPILE_MODE_ALL_VISIBLE;
            i += 1;
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-loaded-ascii")
            || a.eq_ignore_ascii_case("-compile-loaded-ascii")
            || a.eq_ignore_ascii_case("compileloadedasciimodels")
        {
            plan.mode = COMPILE_MODE_LOADED_ASCII;
            i += 1;
            continue;
        }
        if a.eq_ignore_ascii_case("--compile-loaded")
            || a.eq_ignore_ascii_case("-compile-loaded")
            || a.eq_ignore_ascii_case("compileloadedmodels")
        {
            plan.mode = COMPILE_MODE_LOADED_ALL;
            i += 1;
            continue;
        }
        i += 1;
    }
    plan
}

/// Sanitize a model name or user argument into a safe lowercase filename stem (no `.mdl`, no path
/// separators or traversal, non-empty, not `"null"`, at most 64 ASCII bytes).
pub fn sanitize_mdl_stem(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    // Strip a single trailing ".mdl" (case-insensitive) if the caller supplied one.
    if s.len() > 4 && s[s.len() - 4..].eq_ignore_ascii_case(".mdl") {
        s = &s[..s.len() - 4];
    }
    if s.is_empty() || s.len() > 64 || s == "." || s == ".." || s.eq_ignore_ascii_case("null") {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b < 0x20
            || b == 0x7f
            || matches!(
                b,
                b'/' | b'\\' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|'
            )
        {
            return None;
        }
        out.push(b.to_ascii_lowercase() as char);
    }
    Some(out)
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteModel {
    /// Raw single-byte MDL string (Latin-1/CP1252, MDL-BIN-007).
    pub stated_name: Vec<u8>,
    pub super_name: Vec<u8>,
    pub classification: u8,
    pub fog: bool,
    pub anim_scale: f32,
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub radius: f32,
    pub node_id_next: u32,
    pub nodes: Vec<MdlWriteNode>,
    pub anims: Vec<MdlWriteAnim>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteAnim {
    pub name: Vec<u8>,
    pub length: f32,
    pub trans_time: f32,
    pub anim_root: Vec<u8>,
    /// Pre-pruning node count written to the animation geometry header (MDL-NODE-042 / MDL-NODE-045).
    /// When 0, falls back to `nodes.len()`.
    pub node_count: u32,
    pub events: Vec<MdlWriteEvent>,
    pub nodes: Vec<MdlWriteNode>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteEvent {
    pub time: f32,
    pub name: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteNode {
    pub name: Vec<u8>,
    pub inherit_color: bool,
    pub part_number: i32,
    pub content_flags: u32,
    pub children: Vec<usize>,
    pub controllers: Vec<MdlWriteController>,
    pub mesh: Option<MdlWriteMesh>,
    pub skin: Option<MdlWriteSkin>,
    pub dangly: Option<MdlWriteDangly>,
    pub anim_mesh: Option<MdlWriteAnimMesh>,
    pub aabb: Option<MdlWriteAabb>,
    pub light: Option<MdlWriteLight>,
    pub emitter: Option<MdlWriteEmitter>,
    pub reference: Option<MdlWriteReference>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteController {
    pub ctl_type: u32,
    pub columns: u8,
    pub bezier: bool,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct MdlWriteFace {
    pub plane_normal: [f32; 3],
    pub plane_distance: f32,
    pub surface: i32,
    pub adj: [i16; 3],
    pub v: [u16; 3],
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteMesh {
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub radius: f32,
    pub average: [f32; 3],
    pub diffuse: [f32; 3],
    pub ambient: [f32; 3],
    pub specular: [f32; 3],
    pub shininess: f32,
    pub shadow: bool,
    pub beaming: bool,
    pub render: bool,
    pub transparency_hint: i32,
    pub render_hint_id: i32,
    pub tile_fade: i32,
    pub rotate_texture: bool,
    pub surface_area: f32,
    pub textures: [Vec<u8>; 3],
    pub material_name: Vec<u8>,
    pub faces: Vec<MdlWriteFace>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Tangent xyz + handedness w.
    pub tangents: Vec<[f32; 4]>,
    pub uvs: [Vec<[f32; 2]>; 4],
    pub colors: Vec<u32>,
    pub index_groups: Vec<Vec<u16>>,
    pub leftover_faces: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct MdlWriteSkin {
    pub weights: Vec<[f32; 4]>,
    pub bone_indices: Vec<[i16; 4]>,
    pub bone_map: Vec<i16>,
    /// Inverse bind rotations in standard `[x, y, z, w]` order (converted to engine `{w, x, y, z}` on write).
    pub qbone_ref_inv: Vec<[f32; 4]>,
    pub tbone_ref_inv: Vec<[f32; 3]>,
    pub bone_constant_indices: Vec<i32>,
    /// Reverse table `bone_slot -> part_index` written at `skin + 0x2b0..0x330`.
    pub slot_to_part: [i16; 64],
}

impl Default for MdlWriteSkin {
    fn default() -> Self {
        Self {
            weights: Vec::new(),
            bone_indices: Vec::new(),
            bone_map: Vec::new(),
            qbone_ref_inv: Vec::new(),
            tbone_ref_inv: Vec::new(),
            bone_constant_indices: Vec::new(),
            slot_to_part: [0i16; 64],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteDangly {
    pub constraints: Vec<f32>,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteAnimMesh {
    pub sample_period: f32,
    pub vert_frames: u32,
    pub uv_frames: u32,
    /// Vertex-major flattened positions: `verts * vert_frames` entries.
    pub flat_verts: Vec<[f32; 3]>,
    /// Vertex-major flattened UVs: `verts * uv_frames` entries.
    pub flat_uvs: Vec<[f32; 2]>,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct MdlWriteAabbNode {
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub left: i32,
    pub right: i32,
    pub face: i32,
    pub plane: i32,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteAabb {
    pub nodes: Vec<MdlWriteAabbNode>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteLight {
    pub flare_radius: f32,
    pub priority: i32,
    pub ambient_only: bool,
    pub dynamic: bool,
    pub affect_dynamic: bool,
    pub shadow: bool,
    pub generate_flare: bool,
    pub fading: bool,
    pub flare_sizes: Vec<f32>,
    pub flare_positions: Vec<f32>,
    pub flare_colors: Vec<[f32; 3]>,
    pub flare_textures: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteEmitter {
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub x_grid: i32,
    pub y_grid: i32,
    pub spawn_type: i32,
    pub update: Vec<u8>,
    pub render: Vec<u8>,
    pub blend: Vec<u8>,
    pub texture: Vec<u8>,
    pub chunk_name: Vec<u8>,
    pub two_sided_tex: bool,
    pub loop_flag: bool,
    pub render_order: i16,
    pub flags: u32,
}

#[derive(Clone, Debug, Default)]
pub struct MdlWriteReference {
    pub model: Vec<u8>,
    pub reattachable: bool,
}

struct Writer {
    model: Vec<u8>,
    raw: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self {
            model: Vec::new(),
            raw: Vec::new(),
        }
    }

    fn model_pos(&self) -> Result<u32, MdlWriteError> {
        u32::try_from(self.model.len()).map_err(|_| MdlWriteError::OffsetOverflow)
    }

    fn raw_pos(&self) -> Result<u32, MdlWriteError> {
        u32::try_from(self.raw.len()).map_err(|_| MdlWriteError::OffsetOverflow)
    }

    fn alloc_model(&mut self, bytes: usize) -> Result<usize, MdlWriteError> {
        let start = self.model.len();
        let end = start.checked_add(bytes).ok_or(MdlWriteError::OffsetOverflow)?;
        if end > i32::MAX as usize {
            return Err(MdlWriteError::OffsetOverflow);
        }
        self.model.resize(end, 0);
        Ok(start)
    }

    fn push_model_bytes(&mut self, data: &[u8]) -> Result<u32, MdlWriteError> {
        let pos = self.model_pos()?;
        let end = self
            .model
            .len()
            .checked_add(data.len())
            .ok_or(MdlWriteError::OffsetOverflow)?;
        if end > i32::MAX as usize {
            return Err(MdlWriteError::OffsetOverflow);
        }
        self.model.extend_from_slice(data);
        Ok(pos)
    }

    fn push_raw_bytes(&mut self, data: &[u8]) -> Result<u32, MdlWriteError> {
        let pos = self.raw_pos()?;
        let end = self
            .raw
            .len()
            .checked_add(data.len())
            .ok_or(MdlWriteError::OffsetOverflow)?;
        if end > i32::MAX as usize {
            return Err(MdlWriteError::OffsetOverflow);
        }
        self.raw.extend_from_slice(data);
        Ok(pos)
    }

    fn put_u8(&mut self, off: usize, v: u8) {
        self.model[off] = v;
    }

    fn put_u16(&mut self, off: usize, v: u16) {
        self.model[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_i16(&mut self, off: usize, v: i16) {
        self.model[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u32(&mut self, off: usize, v: u32) {
        self.model[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_i32(&mut self, off: usize, v: i32) {
        self.model[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_f32(&mut self, off: usize, v: f32) {
        self.model[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_vec3(&mut self, off: usize, v: [f32; 3]) {
        self.put_f32(off, v[0]);
        self.put_f32(off + 4, v[1]);
        self.put_f32(off + 8, v[2]);
    }

    fn put_fixed_bytes(&mut self, off: usize, width: usize, bytes: &[u8]) {
        let dst = &mut self.model[off..off + width];
        dst.fill(0);
        // Reserve one trailing NUL byte when width > 0 so C string readers never overrun (MDL-BIN-007).
        let max_copy = width.saturating_sub(1);
        let n = bytes.len().min(max_copy);
        dst[..n].copy_from_slice(&bytes[..n]);
    }

    /// Write a fixed-width byte field that may fill all `width` bytes with no trailing NUL
    /// (required for emitter `chunkName`, MDL-BIN-006).
    fn put_fixed_bytes_full(&mut self, off: usize, width: usize, bytes: &[u8]) {
        let dst = &mut self.model[off..off + width];
        dst.fill(0);
        let n = bytes.len().min(width);
        dst[..n].copy_from_slice(&bytes[..n]);
    }

    fn put_array_header(&mut self, off: usize, data_off: u32, count: u32) {
        self.put_u32(off, data_off);
        self.put_u32(off + 4, count);
        self.put_u32(off + 8, count);
    }

    fn write_model(&mut self, m: &MdlWriteModel) -> Result<(), MdlWriteError> {
        if m.nodes.is_empty() {
            return Err(MdlWriteError::EmptyModel);
        }
        if m.nodes.len() > MAX_NODES {
            return Err(MdlWriteError::TooManyNodes);
        }

        let hdr = self.alloc_model(MODEL_HEADER_BYTES)?;
        self.put_fixed_bytes(hdr + 0x08, 64, &m.stated_name);
        let node_count = if m.node_id_next > 0 {
            m.node_id_next
        } else {
            m.nodes.len() as u32
        };
        self.put_u32(hdr + 0x4c, node_count);
        self.put_u8(hdr + M_GEOM_TYPE, GEOM_MODEL);
        self.put_u8(hdr + 0x72, m.classification);
        self.put_u8(hdr + 0x73, u8::from(m.fog));
        self.put_u32(hdr + 0x74, 0);

        let anim_count = u32::try_from(m.anims.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
        let anim_table = self.alloc_model(m.anims.len() * 4)?;
        self.put_array_header(hdr + M_ANIM_OFFSETS, anim_table as u32, anim_count);
        debug_assert_eq!(M_ANIM_OFFSETS + 4, M_ANIM_COUNT);

        self.put_vec3(hdr + 0x88, m.bmin);
        self.put_vec3(hdr + 0x94, m.bmax);
        self.put_f32(hdr + 0xa0, m.radius);
        self.put_f32(hdr + 0xa4, m.anim_scale);
        let super_bytes: &[u8] = if m.super_name.is_empty() {
            b"NULL"
        } else {
            m.super_name.as_slice()
        };
        self.put_fixed_bytes(hdr + 0xa8, 64, super_bytes);

        for (i, anim) in m.anims.iter().enumerate() {
            let anim_off = self.write_anim(anim)?;
            self.put_u32(anim_table + i * 4, anim_off);
        }

        let mut visited = vec![false; m.nodes.len()];
        let root_off = self.write_node_tree(&m.nodes, 0, &mut visited, 0)?;
        self.put_u32(hdr + M_ROOT, root_off);
        Ok(())
    }

    fn write_anim(&mut self, anim: &MdlWriteAnim) -> Result<u32, MdlWriteError> {
        if anim.nodes.len() > MAX_NODES {
            return Err(MdlWriteError::TooManyNodes);
        }
        let hdr = self.alloc_model(ANIM_HEADER_FULL_BYTES)?;
        self.put_fixed_bytes(hdr + 0x08, 64, &anim.name);
        let hdr_node_count = if anim.node_count > 0 {
            anim.node_count
        } else {
            anim.nodes.len() as u32
        };
        self.put_u32(hdr + 0x4c, hdr_node_count);
        self.put_u8(hdr + M_GEOM_TYPE, GEOM_ANIMATION);
        self.put_f32(hdr + 0x70, anim.length);
        self.put_f32(hdr + 0x74, anim.trans_time);
        self.put_fixed_bytes(hdr + 0x78, 64, &anim.anim_root);

        if !anim.events.is_empty() {
            let ev_count =
                u32::try_from(anim.events.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let ev_off = self.alloc_model(anim.events.len() * EVENT_BYTES)?;
            self.put_array_header(hdr + ANIM_EVENT_OFFSET, ev_off as u32, ev_count);
            debug_assert_eq!(ANIM_EVENT_OFFSET + 4, ANIM_EVENT_COUNT);
            for (i, ev) in anim.events.iter().enumerate() {
                let r = ev_off + i * EVENT_BYTES;
                self.put_f32(r, ev.time);
                self.put_fixed_bytes(r + 4, 32, &ev.name);
            }
        }

        if !anim.nodes.is_empty() {
            let mut visited = vec![false; anim.nodes.len()];
            let root_off = self.write_node_tree(&anim.nodes, 0, &mut visited, 0)?;
            self.put_u32(hdr + M_ROOT, root_off);
        }

        Ok(hdr as u32)
    }

    fn write_node_tree(
        &mut self,
        nodes: &[MdlWriteNode],
        idx: usize,
        visited: &mut [bool],
        depth: usize,
    ) -> Result<u32, MdlWriteError> {
        if depth > MAX_DEPTH {
            return Err(MdlWriteError::DepthExceeded);
        }
        if idx >= nodes.len() {
            return Err(MdlWriteError::InvalidChildIndex);
        }
        if visited[idx] {
            return Err(MdlWriteError::CycleDetected);
        }
        visited[idx] = true;

        let n = &nodes[idx];
        let kind = normalized_node_type(n);
        let hdr_size = match kind {
            NODE_DUMMY | NODE_CAMERA | NODE_TRIGGER => N_HEADER,
            NODE_REFERENCE => REFERENCE_HEADER_BYTES,
            NODE_LIGHT => LIGHT_HEADER_BYTES,
            NODE_EMITTER => EMITTER_HEADER_BYTES,
            NODE_TRIMESH => TRIMESH_HEADER_BYTES,
            NODE_SKIN => SKIN_HEADER_BYTES,
            NODE_ANIMMESH => ANIMMESH_HEADER_BYTES,
            NODE_DANGLY => DANGLY_HEADER_BYTES,
            NODE_AABB => AABB_HEADER_BYTES,
            _ => N_HEADER,
        };
        let base = self.alloc_model(hdr_size)?;

        // Common node header (0x70 bytes).
        self.put_u32(base + 0x18, u32::from(n.inherit_color));
        self.put_i32(base + 0x1c, n.part_number);
        self.put_fixed_bytes(base + 0x20, 32, &n.name);
        self.put_u32(base + N_TYPE, kind);

        // Node-type-specific header fields and payloads (matching FUN_005bb790).
        match kind {
            NODE_REFERENCE => {
                if let Some(r) = n.reference.as_ref() {
                    self.put_fixed_bytes(base + 0x70, 64, &r.model);
                    self.put_u32(base + 0xb0, u32::from(r.reattachable));
                }
            }
            NODE_LIGHT => {
                if let Some(l) = n.light.as_ref() {
                    self.write_light_payload(base, l)?;
                }
            }
            NODE_EMITTER => {
                if let Some(e) = n.emitter.as_ref() {
                    self.write_emitter_payload(base, e);
                }
            }
            NODE_TRIMESH | NODE_SKIN | NODE_ANIMMESH | NODE_DANGLY | NODE_AABB => {
                // Subclass extra data first (matches engine writer layout order), then TriMesh shared block.
                let vert_count = self.resolve_mesh_vert_count(n)?;
                match kind {
                    NODE_AABB => {
                        if let Some(aabb) = n.aabb.as_ref() {
                            if !aabb.nodes.is_empty() {
                                if aabb.nodes.len() > MAX_AABB_NODES {
                                    return Err(MdlWriteError::TooManyAabbNodes);
                                }
                                let mut ab_vis = vec![false; aabb.nodes.len()];
                                let root_off =
                                    self.write_aabb_tree(&aabb.nodes, 0, &mut ab_vis, 0)?;
                                self.put_u32(base + 0x270, root_off);
                            }
                        }
                    }
                    NODE_ANIMMESH => {
                        if let Some(am) = n.anim_mesh.as_ref() {
                            self.write_animmesh_payload(base, am, vert_count)?;
                        }
                    }
                    NODE_DANGLY => {
                        if let Some(d) = n.dangly.as_ref() {
                            self.write_dangly_payload(base, d)?;
                        }
                    }
                    NODE_SKIN => {
                        if let Some(s) = n.skin.as_ref() {
                            self.write_skin_payload(base, s, vert_count)?;
                        } else {
                            self.put_u32(base + 0x27c, RAW_NONE);
                            self.put_u32(base + 0x280, RAW_NONE);
                        }
                    }
                    _ => {}
                }
                if let Some(mesh) = n.mesh.as_ref() {
                    self.write_mesh_payload(base, mesh)?;
                } else {
                    self.write_empty_mesh_payload(base, vert_count)?;
                }
            }
            _ => {}
        }

        // Children offset array + recursive children (matches FUN_005ba070).
        if !n.children.is_empty() {
            let child_count =
                u32::try_from(n.children.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let child_table = self.alloc_model(n.children.len() * 4)?;
            self.put_array_header(base + N_CHILD_OFFSET, child_table as u32, child_count);
            debug_assert_eq!(N_CHILD_OFFSET + 4, N_CHILD_COUNT);
            for (i, &child_idx) in n.children.iter().enumerate() {
                let child_off = self.write_node_tree(nodes, child_idx, visited, depth + 1)?;
                self.put_u32(child_table + i * 4, child_off);
            }
        }

        // Controller records + float pool (matches FUN_005ba070).
        self.write_controllers(base, &n.controllers)?;

        Ok(base as u32)
    }

    fn resolve_mesh_vert_count(&self, n: &MdlWriteNode) -> Result<u16, MdlWriteError> {
        let count = if let Some(m) = n.mesh.as_ref() {
            m.positions.len()
        } else if let Some(am) = n.anim_mesh.as_ref() {
            if am.vert_frames > 0 && !am.flat_verts.is_empty() {
                am.flat_verts.len() / (am.vert_frames as usize)
            } else if am.uv_frames > 0 && !am.flat_uvs.is_empty() {
                am.flat_uvs.len() / (am.uv_frames as usize)
            } else {
                0
            }
        } else {
            0
        };
        u16::try_from(count).map_err(|_| MdlWriteError::TooManyVertices)
    }

    fn write_light_payload(&mut self, base: usize, l: &MdlWriteLight) -> Result<(), MdlWriteError> {
        self.put_f32(base + 0x70, l.flare_radius);
        self.put_i32(base + 0xb0, l.priority);
        self.put_u32(base + 0xb4, u32::from(l.ambient_only));
        self.put_u32(base + 0xb8, u32::from(l.dynamic));
        self.put_u32(base + 0xbc, u32::from(l.affect_dynamic));
        self.put_u32(base + 0xc0, u32::from(l.shadow));
        self.put_u32(base + 0xc4, u32::from(l.generate_flare));
        self.put_u32(base + 0xc8, u32::from(l.fading));

        if !l.flare_textures.is_empty() {
            let n = u32::try_from(l.flare_textures.len())
                .map_err(|_| MdlWriteError::OffsetOverflow)?;
            let tbl = self.alloc_model(l.flare_textures.len() * 4)?;
            self.put_array_header(base + 0xa4, tbl as u32, n);
            for (i, tex) in l.flare_textures.iter().enumerate() {
                let s_off = self.push_model_bytes(tex.as_slice())?;
                self.push_model_bytes(&[0u8])?;
                self.put_u32(tbl + i * 4, s_off);
            }
        }
        if !l.flare_sizes.is_empty() {
            let n =
                u32::try_from(l.flare_sizes.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(l.flare_sizes.len() * 4)?;
            self.put_array_header(base + 0x80, off as u32, n);
            for (i, &v) in l.flare_sizes.iter().enumerate() {
                self.put_f32(off + i * 4, v);
            }
        }
        if !l.flare_positions.is_empty() {
            let n = u32::try_from(l.flare_positions.len())
                .map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(l.flare_positions.len() * 4)?;
            self.put_array_header(base + 0x8c, off as u32, n);
            for (i, &v) in l.flare_positions.iter().enumerate() {
                self.put_f32(off + i * 4, v);
            }
        }
        if !l.flare_colors.is_empty() {
            let n =
                u32::try_from(l.flare_colors.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(l.flare_colors.len() * 12)?;
            self.put_array_header(base + 0x98, off as u32, n);
            for (i, &c) in l.flare_colors.iter().enumerate() {
                self.put_vec3(off + i * 12, c);
            }
        }
        Ok(())
    }

    fn write_emitter_payload(&mut self, base: usize, e: &MdlWriteEmitter) {
        self.put_f32(base + 0x70, e.dead_space);
        self.put_f32(base + 0x74, e.blast_radius);
        self.put_f32(base + 0x78, e.blast_length);
        self.put_i32(base + 0x7c, e.x_grid);
        self.put_i32(base + 0x80, e.y_grid);
        self.put_i32(base + 0x84, e.spawn_type);
        self.put_fixed_bytes(base + 0x88, 32, &e.update);
        self.put_fixed_bytes(base + 0xa8, 32, &e.render);
        self.put_fixed_bytes(base + 0xc8, 32, &e.blend);
        self.put_fixed_bytes(base + 0xe8, 64, &e.texture);
        self.put_fixed_bytes_full(base + 0x128, 16, &e.chunk_name);
        self.put_u32(base + 0x138, u32::from(e.two_sided_tex));
        self.put_u32(base + 0x13c, u32::from(e.loop_flag));
        self.put_i16(base + 0x140, e.render_order);
        self.put_u32(base + 0x144, e.flags);
    }

    fn write_aabb_tree(
        &mut self,
        tree: &[MdlWriteAabbNode],
        idx: usize,
        visited: &mut [bool],
        depth: usize,
    ) -> Result<u32, MdlWriteError> {
        if depth > MAX_AABB_DEPTH {
            return Err(MdlWriteError::DepthExceeded);
        }
        if idx >= tree.len() {
            return Err(MdlWriteError::InvalidChildIndex);
        }
        if visited[idx] {
            return Err(MdlWriteError::CycleDetected);
        }
        visited[idx] = true;

        let ab = tree[idx];
        let at = self.alloc_model(AABB_BYTES)?;
        self.put_vec3(at, ab.bmin);
        self.put_vec3(at + 0x0c, ab.bmax);
        self.put_i32(at + 0x20, ab.face);
        self.put_i32(at + 0x24, ab.plane);

        if ab.left >= 0 {
            let l_off = self.write_aabb_tree(tree, ab.left as usize, visited, depth + 1)?;
            self.put_u32(at + AB_LEFT, l_off);
        }
        if ab.right >= 0 {
            let r_off = self.write_aabb_tree(tree, ab.right as usize, visited, depth + 1)?;
            self.put_u32(at + AB_RIGHT, r_off);
        }
        Ok(at as u32)
    }

    fn write_animmesh_payload(
        &mut self,
        base: usize,
        am: &MdlWriteAnimMesh,
        verts: u16,
    ) -> Result<(), MdlWriteError> {
        self.put_f32(base + 0x270, am.sample_period);
        let nv = verts as usize;
        let vf = am.vert_frames as usize;
        let tf = am.uv_frames as usize;

        if nv > 0 && vf > 0 && am.flat_verts.len() >= nv.saturating_mul(vf) {
            let total = nv
                .checked_mul(vf)
                .ok_or(MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(total * 12)?;
            self.put_u32(base + 0x298, off as u32);
            self.put_u32(base + 0x2a0, am.vert_frames);
            for (i, &p) in am.flat_verts[..total].iter().enumerate() {
                self.put_vec3(off + i * 12, p);
            }
        }
        if nv > 0 && tf > 0 && am.flat_uvs.len() >= nv.saturating_mul(tf) {
            let total = nv
                .checked_mul(tf)
                .ok_or(MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(total * 8)?;
            self.put_u32(base + 0x29c, off as u32);
            self.put_u32(base + 0x2a4, am.uv_frames);
            for (i, &uv) in am.flat_uvs[..total].iter().enumerate() {
                self.put_f32(off + i * 8, uv[0]);
                self.put_f32(off + i * 8 + 4, uv[1]);
            }
        }
        Ok(())
    }

    fn write_dangly_payload(
        &mut self,
        base: usize,
        d: &MdlWriteDangly,
    ) -> Result<(), MdlWriteError> {
        self.put_f32(base + 0x27c, d.displacement);
        self.put_f32(base + 0x280, d.tightness);
        self.put_f32(base + 0x284, d.period);
        if !d.constraints.is_empty() {
            let n =
                u32::try_from(d.constraints.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(d.constraints.len() * 4)?;
            self.put_array_header(base + 0x270, off as u32, n);
            for (i, &v) in d.constraints.iter().enumerate() {
                self.put_f32(off + i * 4, v);
            }
        }
        Ok(())
    }

    fn write_skin_payload(
        &mut self,
        base: usize,
        s: &MdlWriteSkin,
        verts: u16,
    ) -> Result<(), MdlWriteError> {
        let nv = verts as usize;
        if nv == 0 {
            self.put_u32(base + 0x27c, RAW_NONE);
            self.put_u32(base + 0x280, RAW_NONE);
        } else {
            let w_off = self.raw_pos()?;
            for i in 0..nv {
                let w = s.weights.get(i).copied().unwrap_or([0.0; 4]);
                for f in w {
                    self.push_raw_bytes(&f.to_le_bytes())?;
                }
            }
            self.put_u32(base + 0x27c, w_off);

            let b_off = self.raw_pos()?;
            for i in 0..nv {
                let bi = s.bone_indices.get(i).copied().unwrap_or([-1i16; 4]);
                for b in bi {
                    self.push_raw_bytes(&b.to_le_bytes())?;
                }
            }
            self.put_u32(base + 0x280, b_off);
        }

        if !s.bone_map.is_empty() {
            let n = u32::try_from(s.bone_map.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(s.bone_map.len() * 2)?;
            self.put_u32(base + 0x284, off as u32);
            self.put_u32(base + 0x288, n);
            for (i, &bm) in s.bone_map.iter().enumerate() {
                self.put_i16(off + i * 2, bm);
            }
        }
        if !s.qbone_ref_inv.is_empty() {
            let n =
                u32::try_from(s.qbone_ref_inv.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(s.qbone_ref_inv.len() * 16)?;
            self.put_array_header(base + 0x28c, off as u32, n);
            for (i, &q) in s.qbone_ref_inv.iter().enumerate() {
                // Engine Quaternion is {w, x, y, z}; input is [x, y, z, w].
                let r = off + i * 16;
                self.put_f32(r, q[3]);
                self.put_f32(r + 4, q[0]);
                self.put_f32(r + 8, q[1]);
                self.put_f32(r + 12, q[2]);
            }
        }
        if !s.tbone_ref_inv.is_empty() {
            let n =
                u32::try_from(s.tbone_ref_inv.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(s.tbone_ref_inv.len() * 12)?;
            self.put_array_header(base + 0x298, off as u32, n);
            for (i, &t) in s.tbone_ref_inv.iter().enumerate() {
                self.put_vec3(off + i * 12, t);
            }
        }
        if !s.bone_constant_indices.is_empty() {
            let n = u32::try_from(s.bone_constant_indices.len())
                .map_err(|_| MdlWriteError::OffsetOverflow)?;
            let off = self.alloc_model(s.bone_constant_indices.len() * 4)?;
            self.put_array_header(base + 0x2a4, off as u32, n);
            for (i, &c) in s.bone_constant_indices.iter().enumerate() {
                self.put_i32(off + i * 4, c);
            }
        }
        for (i, &part_idx) in s.slot_to_part.iter().enumerate() {
            self.put_i16(base + 0x2b0 + i * 2, part_idx);
        }
        Ok(())
    }

    fn write_empty_mesh_payload(&mut self, base: usize, verts: u16) -> Result<(), MdlWriteError> {
        self.init_mesh_raw_sentinels(base);
        self.put_u32(base + 0x224, PRIM_TRIANGLES);
        self.put_u16(base + 0x230, verts);
        let nv = verts as usize;
        if nv > 0 {
            let pos_off = self.raw_pos()?;
            let zeros = vec![0u8; nv * 12];
            self.push_raw_bytes(&zeros)?;
            self.put_u32(base + 0x22c, pos_off);
            let nrm_off = self.raw_pos()?;
            for _ in 0..nv {
                self.push_raw_bytes(&0.0f32.to_le_bytes())?;
                self.push_raw_bytes(&0.0f32.to_le_bytes())?;
                self.push_raw_bytes(&1.0f32.to_le_bytes())?;
            }
            self.put_u32(base + 0x244, nrm_off);
        }
        Ok(())
    }

    fn init_mesh_raw_sentinels(&mut self, base: usize) {
        self.put_u32(base + 0x21c, RAW_NONE); // index_buf
        self.put_u32(base + 0x22c, RAW_NONE); // positions
        self.put_u32(base + 0x234, RAW_NONE); // uv0
        self.put_u32(base + 0x238, RAW_NONE); // uv1
        self.put_u32(base + 0x23c, RAW_NONE); // uv2
        self.put_u32(base + 0x240, RAW_NONE); // uv3
        self.put_u32(base + 0x244, RAW_NONE); // normals
        self.put_u32(base + 0x248, RAW_NONE); // colors
        self.put_u32(base + 0x24c, RAW_NONE); // reserved0
        self.put_u32(base + 0x250, RAW_NONE); // reserved1
        self.put_u32(base + 0x254, RAW_NONE); // reserved2
        self.put_u32(base + 0x258, RAW_NONE); // tangents
        self.put_u32(base + 0x25c, RAW_NONE); // reserved3
        self.put_u32(base + 0x260, RAW_NONE); // handedness
    }

    fn write_mesh_payload(&mut self, base: usize, m: &MdlWriteMesh) -> Result<(), MdlWriteError> {
        let nv = m.positions.len();
        let vert_count = u16::try_from(nv).map_err(|_| MdlWriteError::TooManyVertices)?;

        self.init_mesh_raw_sentinels(base);
        self.put_vec3(base + 0x84, m.bmin);
        self.put_vec3(base + 0x90, m.bmax);
        self.put_f32(base + 0x9c, m.radius);
        self.put_vec3(base + 0xa0, m.average);
        self.put_vec3(base + 0xac, m.diffuse);
        self.put_vec3(base + 0xb8, m.ambient);
        self.put_vec3(base + 0xc4, m.specular);
        self.put_f32(base + 0xd0, m.shininess);
        self.put_u32(base + 0xd4, u32::from(m.shadow));
        self.put_u32(base + 0xd8, u32::from(m.beaming));
        self.put_u32(base + 0xdc, u32::from(m.render));
        self.put_i32(base + 0xe0, m.transparency_hint);
        self.put_i32(base + 0xe4, m.render_hint_id);
        self.put_fixed_bytes(base + 0xe8, 64, &m.textures[0]);
        self.put_fixed_bytes(base + 0x128, 64, &m.textures[1]);
        self.put_fixed_bytes(base + 0x168, 64, &m.textures[2]);
        self.put_fixed_bytes(base + 0x1a8, 64, &m.material_name);
        self.put_i32(base + 0x1e8, m.tile_fade);
        self.put_u32(base + 0x224, PRIM_TRIANGLES);
        self.put_u16(base + 0x230, vert_count);
        self.put_u8(base + 0x265, u8::from(m.rotate_texture));
        self.put_f32(base + 0x268, m.surface_area);

        // Faces (MaxFace, 0x20 bytes each).
        if !m.faces.is_empty() {
            let fc = u32::try_from(m.faces.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let f_off = self.alloc_model(m.faces.len() * FACE_BYTES)?;
            self.put_array_header(base + 0x78, f_off as u32, fc);
            for (i, f) in m.faces.iter().enumerate() {
                let r = f_off + i * FACE_BYTES;
                self.put_vec3(r, f.plane_normal);
                self.put_f32(r + 0x0c, f.plane_distance);
                self.put_i32(r + 0x10, f.surface);
                self.put_i16(r + 0x14, f.adj[0]);
                self.put_i16(r + 0x16, f.adj[1]);
                self.put_i16(r + 0x18, f.adj[2]);
                self.put_u16(r + 0x1a, f.v[0]);
                self.put_u16(r + 0x1c, f.v[1]);
                self.put_u16(r + 0x1e, f.v[2]);
            }
        }

        // Leftover faces.
        if !m.leftover_faces.is_empty() {
            let lc =
                u32::try_from(m.leftover_faces.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let l_off = self.alloc_model(m.leftover_faces.len() * 4)?;
            self.put_array_header(base + 0x1f8, l_off as u32, lc);
            for (i, &lf) in m.leftover_faces.iter().enumerate() {
                self.put_u32(l_off + i * 4, lf);
            }
        }

        // Vertex index groups: use stated groups, or synthesize one triangle list from faces.
        let mut synthesized: Vec<u16> = Vec::new();
        let group_slices: Vec<&[u16]> = if !m.index_groups.is_empty() {
            m.index_groups.iter().map(|g| g.as_slice()).collect()
        } else if !m.faces.is_empty() {
            synthesized.reserve(m.faces.len() * 3);
            for f in &m.faces {
                synthesized.push(f.v[0]);
                synthesized.push(f.v[1]);
                synthesized.push(f.v[2]);
            }
            vec![synthesized.as_slice()]
        } else {
            Vec::new()
        };

        if !group_slices.is_empty() {
            let gc =
                u32::try_from(group_slices.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let cnt_off = self.alloc_model(group_slices.len() * 4)?;
            self.put_array_header(base + 0x204, cnt_off as u32, gc);
            let grp_off = self.alloc_model(group_slices.len() * 4)?;
            self.put_array_header(base + 0x210, grp_off as u32, gc);
            for (g, indices) in group_slices.iter().enumerate() {
                let ic = u32::try_from(indices.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
                self.put_u32(cnt_off + g * 4, ic);
                let raw_off = self.raw_pos()?;
                for &ix in *indices {
                    self.push_raw_bytes(&ix.to_le_bytes())?;
                }
                self.put_u32(grp_off + g * 4, raw_off);
            }
        }

        // Raw vertex streams (always emit positions + normals offsets matching FUN_005ba3d0).
        let pos_off = self.raw_pos()?;
        for p in &m.positions {
            for f in p {
                self.push_raw_bytes(&f.to_le_bytes())?;
            }
        }
        self.put_u32(base + 0x22c, pos_off);

        // Determine highest populated UV set so 0..uv_sets are all emitted contiguously.
        let mut uv_sets = 0usize;
        if nv > 0 {
            for s in 0..4 {
                if !m.uvs[s].is_empty() {
                    uv_sets = s + 1;
                }
            }
        }
        self.put_u16(base + 0x232, uv_sets as u16);
        const UV_FIELD: [usize; 4] = [0x234, 0x238, 0x23c, 0x240];
        for s in 0..uv_sets {
            let uv_off = self.raw_pos()?;
            let src = &m.uvs[s];
            for i in 0..nv {
                let uv = src.get(i).copied().unwrap_or([0.0, 0.0]);
                self.push_raw_bytes(&uv[0].to_le_bytes())?;
                self.push_raw_bytes(&uv[1].to_le_bytes())?;
            }
            self.put_u32(base + UV_FIELD[s], uv_off);
        }

        let nrm_off = self.raw_pos()?;
        for i in 0..nv {
            let nrm = m.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]);
            for f in nrm {
                self.push_raw_bytes(&f.to_le_bytes())?;
            }
        }
        self.put_u32(base + 0x244, nrm_off);

        if nv > 0 && !m.colors.is_empty() {
            let col_off = self.raw_pos()?;
            for i in 0..nv {
                let c = m.colors.get(i).copied().unwrap_or(0xffff_ffff);
                self.push_raw_bytes(&c.to_le_bytes())?;
            }
            self.put_u32(base + 0x248, col_off);
        }

        if nv > 0 && !m.tangents.is_empty() {
            let tan_off = self.raw_pos()?;
            for i in 0..nv {
                let t = m.tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);
                self.push_raw_bytes(&t[0].to_le_bytes())?;
                self.push_raw_bytes(&t[1].to_le_bytes())?;
                self.push_raw_bytes(&t[2].to_le_bytes())?;
            }
            self.put_u32(base + 0x258, tan_off);

            let hand_off = self.raw_pos()?;
            for i in 0..nv {
                let t = m.tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);
                self.push_raw_bytes(&t[3].to_le_bytes())?;
            }
            self.put_u32(base + 0x260, hand_off);
        }

        Ok(())
    }

    fn write_controllers(
        &mut self,
        base: usize,
        controllers: &[MdlWriteController],
    ) -> Result<(), MdlWriteError> {
        if controllers.is_empty() {
            return Ok(());
        }
        let mut records: Vec<[u8; CTL_BYTES]> = Vec::with_capacity(controllers.len());
        let mut floats: Vec<f32> = Vec::new();

        for ctl in controllers {
            // Static bare `detonate` lines encode column byte 0xff with zero value floats (MDL-CTRL-012).
            let is_empty_single = ctl.columns == 0xff && !ctl.bezier;
            let cols = if is_empty_single {
                0usize
            } else {
                (ctl.columns & CTL_COLUMNS) as usize
            };
            let per = if ctl.bezier { cols * 3 } else { cols };
            let keys = ctl.times.len();
            let keys_u16 = u16::try_from(keys).map_err(|_| MdlWriteError::TooManyControllerFloats)?;
            if keys > 0 && ctl.values.len() < keys.saturating_mul(per) {
                continue;
            }
            let time_start =
                u16::try_from(floats.len()).map_err(|_| MdlWriteError::TooManyControllerFloats)?;
            floats.extend_from_slice(&ctl.times);
            let data_start =
                u16::try_from(floats.len()).map_err(|_| MdlWriteError::TooManyControllerFloats)?;
            let val_count = keys.saturating_mul(per);
            if val_count > 0 {
                floats.extend_from_slice(&ctl.values[..val_count]);
            }
            if floats.len() > u16::MAX as usize + 1 {
                return Err(MdlWriteError::TooManyControllerFloats);
            }

            let mut rec = [0u8; CTL_BYTES];
            rec[0..4].copy_from_slice(&ctl.ctl_type.to_le_bytes());
            rec[4..6].copy_from_slice(&keys_u16.to_le_bytes());
            rec[6..8].copy_from_slice(&time_start.to_le_bytes());
            rec[8..10].copy_from_slice(&data_start.to_le_bytes());
            rec[10] = if is_empty_single {
                0xff
            } else {
                (ctl.columns & CTL_COLUMNS) | if ctl.bezier { CTL_BEZIER } else { 0 }
            };
            rec[11] = 0;
            records.push(rec);
        }

        if !records.is_empty() {
            let n = u32::try_from(records.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let rec_off = self.alloc_model(records.len() * CTL_BYTES)?;
            self.put_array_header(base + N_CTL_OFFSET, rec_off as u32, n);
            debug_assert_eq!(N_CTL_OFFSET + 4, N_CTL_COUNT);
            for (i, rec) in records.iter().enumerate() {
                self.model[rec_off + i * CTL_BYTES..rec_off + (i + 1) * CTL_BYTES]
                    .copy_from_slice(rec);
            }
        }
        if !floats.is_empty() {
            let n = u32::try_from(floats.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
            let f_off = self.alloc_model(floats.len() * 4)?;
            self.put_array_header(base + N_CTL_DATA_OFFSET, f_off as u32, n);
            debug_assert_eq!(N_CTL_DATA_OFFSET + 4, N_CTL_DATA_COUNT);
            for (i, &f) in floats.iter().enumerate() {
                self.put_f32(f_off + i * 4, f);
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<Vec<u8>, MdlWriteError> {
        let model_len = u32::try_from(self.model.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
        let raw_len = u32::try_from(self.raw.len()).map_err(|_| MdlWriteError::OffsetOverflow)?;
        let total = M_WRAPPER
            .checked_add(self.model.len())
            .and_then(|v| v.checked_add(self.raw.len()))
            .ok_or(MdlWriteError::OffsetOverflow)?;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&model_len.to_le_bytes());
        out.extend_from_slice(&raw_len.to_le_bytes());
        out.extend_from_slice(&self.model);
        out.extend_from_slice(&self.raw);
        Ok(out)
    }
}

fn normalized_node_type(n: &MdlWriteNode) -> u32 {
    if n.content_flags != 0 {
        return n.content_flags;
    }
    if n.aabb.is_some() {
        NODE_AABB
    } else if n.anim_mesh.is_some() {
        NODE_ANIMMESH
    } else if n.dangly.is_some() {
        NODE_DANGLY
    } else if n.skin.is_some() {
        NODE_SKIN
    } else if n.mesh.is_some() {
        NODE_TRIMESH
    } else if n.emitter.is_some() {
        NODE_EMITTER
    } else if n.light.is_some() {
        NODE_LIGHT
    } else if n.reference.is_some() {
        NODE_REFERENCE
    } else {
        NODE_DUMMY
    }
}

/// Serialize `model` into a complete NWN:EE binary `.mdl` payload (`{0, model_size, raw_size} || model || raw`).
pub fn serialize_mdl(model: &MdlWriteModel) -> Result<Vec<u8>, MdlWriteError> {
    let mut w = Writer::new();
    w.write_model(model)?;
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::budget::Budget;
    use crate::formats::mdl_binary::{
        parse_mdl_wrapper, validate_anim, validate_controllers, walk_aabb_tree, walk_node_tree,
        PAYLOAD_AABB, PAYLOAD_ANIMMESH, PAYLOAD_DANGLY, PAYLOAD_EMITTER, PAYLOAD_LIGHT,
        PAYLOAD_MESH, PAYLOAD_REFERENCE, PAYLOAD_SKIN, SeenOffsets, WRAP_OK,
    };

    fn le_u32(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    fn le_i32(b: &[u8], off: usize) -> i32 {
        i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    fn le_i16(b: &[u8], off: usize) -> i16 {
        i16::from_le_bytes([b[off], b[off + 1]])
    }

    fn le_f32(b: &[u8], off: usize) -> f32 {
        f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    fn sample_mesh() -> MdlWriteMesh {
        MdlWriteMesh {
            bmin: [-1.0, -2.0, 0.0],
            bmax: [1.0, 2.0, 3.0],
            radius: 3.5,
            average: [0.0, 0.0, 1.5],
            diffuse: [0.8, 0.7, 0.6],
            ambient: [0.2, 0.2, 0.2],
            specular: [0.1, 0.1, 0.1],
            shininess: 16.0,
            shadow: true,
            beaming: false,
            render: true,
            transparency_hint: 1,
            render_hint_id: 2,
            tile_fade: 0,
            rotate_texture: true,
            surface_area: 4.5,
            textures: [
                b"tex_diff".to_vec(),
                b"tex_nrm".to_vec(),
                b"tex_spec".to_vec(),
            ],
            material_name: b"mat_custom".to_vec(),
            faces: vec![MdlWriteFace {
                plane_normal: [0.0, 0.0, 1.0],
                plane_distance: 0.0,
                surface: 3,
                adj: [-1, -1, -1],
                v: [0, 1, 2],
            }],
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            tangents: vec![[1.0, 0.0, 0.0, -1.0]; 3],
            uvs: [
                vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                vec![[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]],
                Vec::new(),
                Vec::new(),
            ],
            colors: vec![0xff11_2233, 0xff44_5566, 0xff77_8899],
            index_groups: Vec::new(),
            leftover_faces: vec![],
        }
    }

    #[test]
    fn round_trip_all_node_kinds_and_anims() {
        let mut model = MdlWriteModel {
            stated_name: b"cx_test_all".to_vec(),
            super_name: b"c_super".to_vec(),
            classification: 2,
            fog: true,
            anim_scale: 1.25,
            bmin: [-2.0, -2.0, -2.0],
            bmax: [2.0, 2.0, 2.0],
            radius: 4.0,
            node_id_next: 11,
            nodes: vec![
                MdlWriteNode {
                    name: b"root".to_vec(),
                    part_number: 0,
                    content_flags: NODE_DUMMY,
                    children: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                    controllers: vec![
                        MdlWriteController {
                            ctl_type: 8,
                            columns: 3,
                            bezier: false,
                            times: vec![0.0],
                            values: vec![1.0, 2.0, 3.0],
                        },
                        MdlWriteController {
                            ctl_type: 20,
                            columns: 4,
                            bezier: false,
                            times: vec![0.0],
                            values: vec![0.0, 0.0, 0.0, 1.0],
                        },
                    ],
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"mesh_node".to_vec(),
                    part_number: 1,
                    content_flags: NODE_TRIMESH,
                    mesh: Some(sample_mesh()),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"skin_node".to_vec(),
                    part_number: 2,
                    content_flags: NODE_SKIN,
                    mesh: Some(sample_mesh()),
                    skin: Some(MdlWriteSkin {
                        weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                        bone_indices: vec![[0, -1, -1, -1]; 3],
                        bone_map: vec![0, -1],
                        qbone_ref_inv: vec![[0.1, 0.2, 0.3, 0.9]],
                        tbone_ref_inv: vec![[4.0, 5.0, 6.0]],
                        bone_constant_indices: vec![0, 1],
                        slot_to_part: {
                            let mut a = [0i16; 64];
                            a[0] = 0;
                            a
                        },
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"dangly_node".to_vec(),
                    part_number: 3,
                    content_flags: NODE_DANGLY,
                    mesh: Some(sample_mesh()),
                    dangly: Some(MdlWriteDangly {
                        constraints: vec![0.0, 128.0, 255.0],
                        displacement: 0.5,
                        tightness: 1.5,
                        period: 2.0,
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"animmesh_node".to_vec(),
                    part_number: 4,
                    content_flags: NODE_ANIMMESH,
                    mesh: Some(sample_mesh()),
                    anim_mesh: Some(MdlWriteAnimMesh {
                        sample_period: 0.1,
                        vert_frames: 2,
                        uv_frames: 2,
                        flat_verts: vec![[1.0, 2.0, 3.0]; 6],
                        flat_uvs: vec![[0.25, 0.75]; 6],
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"aabb_node".to_vec(),
                    part_number: 5,
                    content_flags: NODE_AABB,
                    mesh: Some(sample_mesh()),
                    aabb: Some(MdlWriteAabb {
                        nodes: vec![
                            MdlWriteAabbNode {
                                bmin: [-1.0, -1.0, 0.0],
                                bmax: [1.0, 1.0, 1.0],
                                left: 1,
                                right: -1,
                                face: -1,
                                plane: 1,
                            },
                            MdlWriteAabbNode {
                                bmin: [0.0, 0.0, 0.0],
                                bmax: [1.0, 1.0, 0.0],
                                left: -1,
                                right: -1,
                                face: 0,
                                plane: 0,
                            },
                        ],
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"light_node".to_vec(),
                    part_number: 6,
                    content_flags: NODE_LIGHT,
                    light: Some(MdlWriteLight {
                        flare_radius: 5.0,
                        priority: 3,
                        ambient_only: false,
                        dynamic: true,
                        affect_dynamic: true,
                        shadow: true,
                        generate_flare: true,
                        fading: true,
                        flare_sizes: vec![1.0, 2.0],
                        flare_positions: vec![0.0, 0.5],
                        flare_colors: vec![[1.0, 0.5, 0.25], [0.2, 0.4, 0.8]],
                        flare_textures: vec![b"fx_flare0".to_vec(), b"fx_flare1".to_vec()],
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"emit_node".to_vec(),
                    part_number: 7,
                    content_flags: NODE_EMITTER,
                    emitter: Some(MdlWriteEmitter {
                        dead_space: 0.2,
                        blast_radius: 3.0,
                        blast_length: 0.5,
                        x_grid: 2,
                        y_grid: 2,
                        spawn_type: 1,
                        update: b"Fountain".to_vec(),
                        render: b"Normal".to_vec(),
                        blend: b"Additive".to_vec(),
                        texture: b"fx_spark".to_vec(),
                        chunk_name: b"zspec_chunk_abcd".to_vec(),
                        two_sided_tex: true,
                        loop_flag: true,
                        render_order: 4,
                        flags: 0x15,
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"ref_node".to_vec(),
                    part_number: 8,
                    content_flags: NODE_REFERENCE,
                    reference: Some(MdlWriteReference {
                        model: b"plc_torch".to_vec(),
                        reattachable: true,
                    }),
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"pesta\xf1as".to_vec(),
                    part_number: 9,
                    content_flags: NODE_CAMERA,
                    ..Default::default()
                },
                MdlWriteNode {
                    name: b"trig_node".to_vec(),
                    part_number: 10,
                    content_flags: NODE_TRIGGER,
                    ..Default::default()
                },
            ],
            anims: vec![MdlWriteAnim {
                name: b"cwalk".to_vec(),
                length: 1.5,
                trans_time: 0.25,
                anim_root: b"ROOT".to_vec(),
                node_count: 4,
                events: vec![MdlWriteEvent {
                    time: 0.4,
                    name: b"snd_footstep".to_vec(),
                }],
                nodes: vec![MdlWriteNode {
                    name: b"root".to_vec(),
                    part_number: 0,
                    content_flags: NODE_DUMMY,
                    controllers: vec![MdlWriteController {
                        ctl_type: 8,
                        columns: 3,
                        bezier: true,
                        times: vec![0.0, 1.5],
                        values: vec![
                            0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.2, 0.0, 0.0, 1.0, 0.0, 0.0, 0.9, 0.0,
                            0.0, 1.0, 0.0, 0.0,
                        ],
                    }],
                    ..Default::default()
                }],
            }],
        };

        let bytes = serialize_mdl(&model).expect("serialize should succeed");
        let wrap = parse_mdl_wrapper(&bytes);
        assert_eq!(wrap.err, WRAP_OK);
        assert_eq!(wrap.geom_type, GEOM_MODEL);
        assert_eq!(wrap.anim_count, 1);
        assert_eq!(wrap.clamped, 0);

        let mdata = &bytes[M_WRAPPER..M_WRAPPER + wrap.model_size as usize];
        let rdata = &bytes[M_WRAPPER + wrap.model_size as usize..];
        assert_eq!(rdata.len(), wrap.raw_size as usize);

        let b = Budget::endless();
        let mut seen = SeenOffsets::new(1024);
        let mut cycles = 0;
        let mut clamped = 0;
        let walk = walk_node_tree(mdata, wrap.root_off, &mut seen, &mut cycles, &mut clamped, &b).unwrap();
        assert!(!walk.has_error);
        assert_eq!(cycles, 0);
        assert_eq!(clamped, 0);
        assert_eq!(walk.nodes.len(), 11);

        // Verify payload masks match every single node type.
        assert_eq!(walk.nodes[0].payload_mask, 0);
        assert_eq!(walk.nodes[1].payload_mask, PAYLOAD_MESH);
        assert_eq!(walk.nodes[2].payload_mask, PAYLOAD_MESH | PAYLOAD_SKIN);
        assert_eq!(walk.nodes[3].payload_mask, PAYLOAD_MESH | PAYLOAD_DANGLY);
        assert_eq!(walk.nodes[4].payload_mask, PAYLOAD_MESH | PAYLOAD_ANIMMESH);
        assert_eq!(walk.nodes[5].payload_mask, PAYLOAD_MESH | PAYLOAD_AABB);
        assert_eq!(walk.nodes[6].payload_mask, PAYLOAD_LIGHT);
        assert_eq!(walk.nodes[7].payload_mask, PAYLOAD_EMITTER);
        assert_eq!(walk.nodes[8].payload_mask, PAYLOAD_REFERENCE);
        assert_eq!(walk.nodes[9].payload_mask, 0);
        assert_eq!(walk.nodes[10].payload_mask, 0);

        // Verify root controllers.
        let ctls = validate_controllers(mdata, walk.nodes[0].at as usize, &mut clamped, Vec::new(), &b).unwrap();
        assert_eq!(clamped, 0);
        assert_eq!(ctls.len(), 2);
        assert_eq!(ctls[0].ctl_type, 8);
        assert_eq!(ctls[0].columns, 3);
        assert_eq!(le_f32(mdata, ctls[0].val_byte_off as usize), 1.0);
        assert_eq!(ctls[1].ctl_type, 20);
        assert_eq!(ctls[1].columns, 4);

        // Verify skin engine quaternion {w, x, y, z} order and bone_map.
        let skin_at = walk.nodes[2].at as usize;
        let q_off = le_u32(mdata, skin_at + 0x28c) as usize;
        assert_eq!(le_f32(mdata, q_off), 0.9); // w first!
        assert_eq!(le_f32(mdata, q_off + 4), 0.1);
        assert_eq!(le_f32(mdata, q_off + 8), 0.2);
        assert_eq!(le_f32(mdata, q_off + 12), 0.3);
        let bm_off = le_u32(mdata, skin_at + 0x284) as usize;
        assert_eq!(le_i16(mdata, bm_off), 0);
        assert_eq!(le_i16(mdata, bm_off + 2), -1);

        // Verify AABB tree walk.
        let aabb_at = walk.nodes[5].at as usize;
        let aabb_root = le_i32(mdata, aabb_at + 0x270);
        let aabb_plan = walk_aabb_tree(mdata, aabb_root, &b).unwrap();
        assert_eq!(aabb_plan.len(), 2);
        assert_eq!(aabb_plan[0].left, 1);
        assert_eq!(aabb_plan[0].right, -1);

        // Verify 16-byte emitter chunkName without NUL truncation (MDL-BIN-006),
        // raw Latin-1 node name preservation (MDL-BIN-007), and animation node_count (MDL-NODE-045).
        let emit_at = walk.nodes[7].at as usize;
        assert_eq!(&mdata[emit_at + 0x128..emit_at + 0x138], b"zspec_chunk_abcd");
        assert_eq!(le_u32(mdata, emit_at + 0x138), 1); // two_sided_tex intact right after chunk_name
        let lat_at = walk.nodes[9].at as usize;
        assert_eq!(&mdata[lat_at + 0x20..lat_at + 0x28], b"pesta\xf1as");
        assert_eq!(mdata[lat_at + 0x28], 0);

        // Verify animation header + event + bezier controller.
        let anim_at = le_i32(mdata, wrap.anim_at as usize);
        assert_eq!(le_u32(mdata, anim_at as usize + 0x4c), 4);
        assert_eq!(&mdata[anim_at as usize + 0x78..anim_at as usize + 0x7c], b"ROOT");
        let aplan = validate_anim(mdata, anim_at);
        assert_eq!(aplan.ok, 1);
        assert_eq!(aplan.event_count, 1);
        assert_eq!(aplan.clamped, 0);
        let awalk = walk_node_tree(mdata, aplan.root_at, &mut seen, &mut cycles, &mut clamped, &b).unwrap();
        assert!(!awalk.has_error);
        assert_eq!(awalk.nodes.len(), 1);
        let actls = validate_controllers(mdata, awalk.nodes[0].at as usize, &mut clamped, Vec::new(), &b).unwrap();
        assert_eq!(actls.len(), 1);
        assert_eq!(actls[0].bezier, 1);
        assert_eq!(actls[0].keys, 2);

        // Also verify cycle refusal.
        model.nodes[0].children.push(0);
        assert_eq!(serialize_mdl(&model), Err(MdlWriteError::CycleDetected));
    }

    #[test]
    fn sanitize_mdl_stem_rejects_unsafe_names() {
        assert_eq!(sanitize_mdl_stem("  PMH0_Chest001.MDL  ").as_deref(), Some("pmh0_chest001"));
        assert_eq!(sanitize_mdl_stem("c_dragon").as_deref(), Some("c_dragon"));
        assert_eq!(sanitize_mdl_stem(""), None);
        assert_eq!(sanitize_mdl_stem("NULL"), None);
        assert_eq!(sanitize_mdl_stem("../evil"), None);
        assert_eq!(sanitize_mdl_stem("a/b"), None);
        assert_eq!(sanitize_mdl_stem("a\\b"), None);
        assert_eq!(sanitize_mdl_stem(".."), None);
        assert_eq!(sanitize_mdl_stem("foo:bar"), None);
    }

    #[test]
    fn match_console_cmd_recognizes_all_compile_commands() {
        assert_eq!(
            match_console_cmd("compileloadedasciimodels"),
            Some((COMPILE_MODE_LOADED_ASCII, ""))
        );
        assert_eq!(
            match_console_cmd("compileloadedmodels"),
            Some((COMPILE_MODE_LOADED_ALL, ""))
        );
        assert_eq!(
            match_console_cmd("compilemodel c_drgred "),
            Some((COMPILE_MODE_SINGLE, "c_drgred"))
        );
        assert_eq!(
            match_console_cmd("CompileModel=pmh0_chest001"),
            Some((COMPILE_MODE_SINGLE, "pmh0_chest001"))
        );
        assert_eq!(
            match_console_cmd("compilemodel"),
            Some((COMPILE_MODE_SINGLE, ""))
        );
        assert_eq!(
            match_console_cmd("  CompileAllAsciiModels  "),
            Some((COMPILE_MODE_ALL_ASCII, ""))
        );
        assert_eq!(
            match_console_cmd("compileallmodels"),
            Some((COMPILE_MODE_ALL_VISIBLE, ""))
        );
        assert_eq!(match_console_cmd("DebugMode 1"), None);
        assert_eq!(match_console_cmd(""), None);
    }

    #[test]
    fn parse_headless_compile_args_handles_flags_and_stock_syntax() {
        let p = parse_headless_compile_args([
            "nwmain-linux",
            "-userdirectory",
            "/tmp/u",
            "--compile-all-ascii",
            "--compile-out",
            "/tmp/out",
        ]);
        assert!(p.active());
        assert_eq!(p.mode, COMPILE_MODE_ALL_ASCII);
        assert_eq!(p.out_dir.as_deref(), Some("/tmp/out"));

        let p2 = parse_headless_compile_args([
            "nwmain.exe",
            "compilemodel",
            "c_dragon",
            "--compile-model=plc_torch",
            "--compile-out=/tmp/o2",
        ]);
        assert!(p2.active());
        assert_eq!(p2.mode, COMPILE_MODE_SINGLE);
        assert_eq!(p2.models, vec!["c_dragon", "plc_torch"]);
        assert_eq!(p2.out_dir.as_deref(), Some("/tmp/o2"));

        let p3 = parse_headless_compile_args(["nwmain-linux", "-dmc"]);
        assert!(!p3.active());
        assert_eq!(p3.mode, COMPILE_MODE_NONE);
    }
}
