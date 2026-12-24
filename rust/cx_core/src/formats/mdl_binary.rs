//! Verus-verified binary `.mdl` wrapper, node-tree walker, controller validator,
//! AABB tree walker, and overflow-free stream span checks.
//!
//! Guarantees termination on cyclic or exponential node/AABB offset graphs,
//! bounds-checked node/animation/controller/stream spans, and zero panics on
//! arbitrary untrusted bytes.

extern crate alloc;

use alloc::vec::Vec;

use crate::formats::budget::{Budget, Short};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_WRAPPER: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_ROOT: usize = 0x48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_GEOM_TYPE: usize = 0x6c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_ANIM_OFFSETS: usize = 0x78;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_ANIM_COUNT: usize = 0x7c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const M_SUPER_END: usize = 0xa8 + 64; // 0xe8

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_HEADER_BYTES: usize = 0xc0; // AnimEventCount at 0xbc + 4
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_EVENT_OFFSET: usize = 0xb8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANIM_EVENT_COUNT: usize = 0xbc;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EVENT_BYTES: usize = 0x24;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_HEADER: usize = 0x70;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CHILD_OFFSET: usize = 0x48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CHILD_COUNT: usize = 0x4c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CTL_OFFSET: usize = 0x54;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CTL_COUNT: usize = 0x58;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CTL_DATA_OFFSET: usize = 0x60;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_CTL_DATA_COUNT: usize = 0x64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const N_TYPE: usize = 0x6c;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_BYTES: usize = 0x0c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_BEZIER: u8 = 0x10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CTL_COLUMNS: u8 = 0x0f;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AABB_BYTES: usize = 0x28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AB_LEFT: usize = 0x18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AB_RIGHT: usize = 0x1c;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_NODES: usize = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEPTH: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AABB_DEPTH: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AABB_NODES: usize = 1_048_576;

/// Payload validity bitmask on `MdlNodePlan.payload_mask`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_MESH: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_SKIN: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_ANIMMESH: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_DANGLY: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_AABB: u32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_LIGHT: u32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_EMITTER: u32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAYLOAD_REFERENCE: u32 = 128;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_MESH_BYTES: usize = 0x26c;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_SKIN_BYTES: usize = 0x2ac;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_ANIMMESH_BYTES: usize = 0x2a8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_DANGLY_BYTES: usize = 0x288;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_AABB_BYTES: usize = 0x274;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_LIGHT_BYTES: usize = 0xcc;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_EMITTER_BYTES: usize = 0x148;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_REFERENCE_BYTES: usize = 0xb4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WRAP_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WRAP_BAD_SIZE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WRAP_BAD_GEOM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WRAP_BAD_ROOT: u8 = 3;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlWrapperInfo {
    pub err: u8,
    pub geom_type: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub model_size: i32,
    pub raw_size: i32,
    pub root_off: i32,
    pub anim_at: i32,
    pub anim_count: i32,
    pub clamped: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlAnimPlan {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub root_at: i32,
    pub event_off: i32,
    pub event_count: i32,
    pub clamped: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlNodePlan {
    pub at: i32,
    pub parent: i32,
    pub node_type: u32,
    pub payload_mask: u32,
    pub child_start: i32,
    pub child_count: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlControllerPlan {
    pub ctl_type: i32,
    pub columns: i32,
    pub bezier: u8,
    pub has_data: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub keys: i32,
    pub per: i32,
    pub time_byte_off: i32,
    pub val_byte_off: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlAabbPlan {
    pub at: i32,
    pub left: i32,
    pub right: i32,
}

/// Open-addressed set of visited node offsets (shared across model + anim walks). It grows with what it holds, and is full
/// with one less than `most`. Every seat looked at is charged: which offsets want the same one is the file's to choose.
pub struct SeenOffsets {
    pub keys: Vec<i32>,
    pub used: Vec<bool>,
    pub count: usize,
    pub most: usize,
}

/// Result of one iterative DFS tree walk.
pub struct MdlWalkOutput {
    pub bad_offset: i32,
    pub has_error: bool,
    pub nodes: Vec<MdlNodePlan>,
    pub children: Vec<i32>,
}

struct WalkFrame {
    node_idx: usize,
    child_off: usize,
    child_count: usize,
    child_cursor: usize,
    depth: usize,
}

struct AabbFrame {
    node_idx: usize,
    left_off: i32,
    right_off: i32,
    state: u8, // 0 = visit left, 1 = visit right, 2 = done
    depth: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExMdlWrapperInfo(MdlWrapperInfo);

    #[verifier::external_type_specification]
    pub struct ExMdlAnimPlan(MdlAnimPlan);

    #[verifier::external_type_specification]
    pub struct ExMdlNodePlan(MdlNodePlan);

    #[verifier::external_type_specification]
    pub struct ExMdlControllerPlan(MdlControllerPlan);

    #[verifier::external_type_specification]
    pub struct ExMdlAabbPlan(MdlAabbPlan);

    #[verifier::external_type_specification]
    pub struct ExSeenOffsets(SeenOffsets);

    #[verifier::external_type_specification]
    pub struct ExMdlWalkOutput(MdlWalkOutput);

    #[verifier::external_type_specification]
    struct ExWalkFrame(WalkFrame);

    #[verifier::external_type_specification]
    struct ExAabbFrame(AabbFrame);

    /// Nodes that lie in the file, each with its children among them.
    pub open spec fn walk_wf(out: &MdlWalkOutput, len: usize) -> bool {
        out.nodes.len() <= MAX_NODES
            && (forall|k: int| 0 <= k < out.nodes.len() as int ==> (
                0 <= #[trigger] out.nodes[k].at
                && (out.nodes[k].at as usize) + N_HEADER <= len
                && 0 <= out.nodes[k].child_start
                && 0 <= out.nodes[k].child_count
                && (out.nodes[k].child_start as usize) + (out.nodes[k].child_count as usize) <= out.children.len()
            ))
            && (forall|k: int| 0 <= k < out.children.len() as int ==> (
                0 <= #[trigger] out.children[k] && (out.children[k] as usize) < out.nodes.len()
            ))
    }

    pub open spec fn seen_wf(s: &SeenOffsets) -> bool {
        s.keys.len() == s.used.len()
            && s.keys.len() <= 524_288
            && s.most <= 131_072
            && (s.count == 0 || s.count < s.keys.len())
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_i32_le(b: &[u8], off: usize) -> i32 {
    read_u32_le(b, off) as i32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        true,
))]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

/// Overflow-free span check.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (count > 0 && at >= 0 && stride > 0
            && (at as int) + (count as int) * (stride as int) <= len as int),
))]
pub fn fits_span(at: i64, count: i64, stride: i64, len: usize) -> bool {
    if count <= 0 || at < 0 || stride <= 0 {
        return false;
    }
    let at_u = at as u64;
    let len_u = len as u64;
    if at_u > len_u {
        return false;
    }
    let rem = len_u - at_u;
    let c_u = count as u64;
    let s_u = stride as u64;
    let ok = c_u <= rem / s_u;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((c_u <= rem / s_u) <==> ((c_u as int) * (s_u as int) <= rem as int)) by (nonlinear_arith)
            requires s_u >= 1, c_u >= 1, rem >= 0;
    }
    ok
}

/// Unsigned-offset stream check (`off != 0xFFFFFFFF && n > 0 && off + n * stride <= len`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (off != 0xFFFF_FFFFu32 && count > 0 && stride > 0
            && (off as int) + (count as int) * (stride as int) <= len as int),
))]
pub fn fits_u32_span(off: u32, count: i32, stride: i64, len: usize) -> bool {
    if off == 0xFFFF_FFFFu32 || count <= 0 || stride <= 0 {
        return false;
    }
    fits_span(off as i64, count as i64, stride, len)
}

/// Validate the 12-byte wrapper `{0, modelSize, rawSize}` and model header fields.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.err == WRAP_OK ==> (
            r.model_size >= M_SUPER_END as i32
            && r.raw_size >= 0
            && M_WRAPPER + (r.model_size as usize) + (r.raw_size as usize) <= data.len()
            && r.geom_type == 2u8
            && 0 < r.root_off && r.root_off < r.model_size
            && (r.anim_count > 0 ==> (
                r.anim_at > 0
                && (r.anim_at as int) + (r.anim_count as int) * 4 <= r.model_size as int
            ))
        ),
))]
pub fn parse_mdl_wrapper(data: &[u8]) -> MdlWrapperInfo {
    let mut info = MdlWrapperInfo {
        err: WRAP_BAD_SIZE,
        geom_type: 0,
        _pad0: 0,
        _pad1: 0,
        model_size: 0,
        raw_size: 0,
        root_off: 0,
        anim_at: 0,
        anim_count: 0,
        clamped: 0,
    };
    if data.len() < M_WRAPPER {
        return info;
    }
    let model_size = read_i32_le(data, 4);
    let raw_size = read_i32_le(data, 8);
    info.model_size = model_size;
    info.raw_size = raw_size;

    if model_size < M_SUPER_END as i32 || raw_size < 0 {
        return info;
    }
    let ms = model_size as usize;
    let rs = raw_size as usize;
    if ms > data.len() - M_WRAPPER || rs > data.len() - M_WRAPPER - ms {
        return info;
    }

    let geom = data[M_WRAPPER + M_GEOM_TYPE];
    info.geom_type = geom;
    if geom != 2 {
        info.err = WRAP_BAD_GEOM;
        return info;
    }

    let root = read_i32_le(data, M_WRAPPER + M_ROOT);
    info.root_off = root;
    if root <= 0 || root >= model_size {
        info.err = WRAP_BAD_ROOT;
        return info;
    }

    let anim_count = read_i32_le(data, M_WRAPPER + M_ANIM_COUNT);
    let anim_at = read_i32_le(data, M_WRAPPER + M_ANIM_OFFSETS);
    if anim_count > 0 {
        if anim_at > 0 && fits_span(anim_at as i64, anim_count as i64, 4, ms) {
            info.anim_at = anim_at;
            info.anim_count = anim_count;
        } else {
            info.anim_at = 0;
            info.anim_count = 0;
            info.clamped = 1;
        }
    }
    info.err = WRAP_OK;
    info
}

/// Validate one animation block at `at` inside `model` (checks `at + 0xc0 <= model.len()`
/// and validates its event array bounds).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 1u8 ==> (
            0 <= at
            && (at as usize) + ANIM_HEADER_BYTES <= model.len()
            && (r.event_count > 0 ==> (
                r.event_off > 0
                && (r.event_off as int) + (r.event_count as int) * (EVENT_BYTES as int) <= model.len() as int
            ))
        ),
))]
pub fn validate_anim(model: &[u8], at: i32) -> MdlAnimPlan {
    let mut plan = MdlAnimPlan {
        ok: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        root_at: 0,
        event_off: 0,
        event_count: 0,
        clamped: 0,
    };
    if at < 0 || model.len() < ANIM_HEADER_BYTES {
        plan.clamped = 1;
        return plan;
    }
    let at_u = at as usize;
    if at_u > model.len() - ANIM_HEADER_BYTES {
        plan.clamped = 1;
        return plan;
    }
    plan.ok = 1;
    plan.root_at = read_i32_le(model, at_u + M_ROOT);
    let ec = read_i32_le(model, at_u + ANIM_EVENT_COUNT);
    let eo = read_i32_le(model, at_u + ANIM_EVENT_OFFSET);
    if ec > 0 {
        if eo > 0 && fits_span(eo as i64, ec as i64, EVENT_BYTES as i64, model.len()) {
            plan.event_off = eo;
            plan.event_count = ec;
        } else {
            plan.clamped = 1;
        }
    }
    plan
}

/// Compute which subclass payload blocks are both flagged by `node_type` AND fit within `model_len - at`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= model_len,
    ensures
        (r.0 & PAYLOAD_MESH) != 0 ==> at + MIN_MESH_BYTES <= model_len,
        (r.0 & PAYLOAD_SKIN) != 0 ==> at + MIN_SKIN_BYTES <= model_len,
        (r.0 & PAYLOAD_ANIMMESH) != 0 ==> at + MIN_ANIMMESH_BYTES <= model_len,
        (r.0 & PAYLOAD_DANGLY) != 0 ==> at + MIN_DANGLY_BYTES <= model_len,
        (r.0 & PAYLOAD_AABB) != 0 ==> at + MIN_AABB_BYTES <= model_len,
        (r.0 & PAYLOAD_LIGHT) != 0 ==> at + MIN_LIGHT_BYTES <= model_len,
        (r.0 & PAYLOAD_EMITTER) != 0 ==> at + MIN_EMITTER_BYTES <= model_len,
        (r.0 & PAYLOAD_REFERENCE) != 0 ==> at + MIN_REFERENCE_BYTES <= model_len,
        r.1 <= 8,
))]
pub fn node_payload_mask(at: usize, node_type: u32, model_len: usize) -> (u32, i32) {
    let rem = model_len - at;
    let mut clamped: i32 = 0;

    let b0: u32 = if node_type != 0x421 && (node_type & 0x21) == 0x21 {
        if rem >= MIN_MESH_BYTES { 1 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b1: u32 = if (node_type & 0x61) == 0x61 {
        if rem >= MIN_SKIN_BYTES { 2 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b2: u32 = if (node_type & 0xa1) == 0xa1 {
        if rem >= MIN_ANIMMESH_BYTES { 4 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b3: u32 = if (node_type & 0x121) == 0x121 {
        if rem >= MIN_DANGLY_BYTES { 8 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b4: u32 = if (node_type & 0x221) == 0x221 {
        if rem >= MIN_AABB_BYTES { 16 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b5: u32 = if (node_type & 3) == 3 {
        if rem >= MIN_LIGHT_BYTES { 32 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b6: u32 = if (node_type & 5) == 5 {
        if rem >= MIN_EMITTER_BYTES { 64 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let b7: u32 = if (node_type & 0x11) == 0x11 {
        if rem >= MIN_REFERENCE_BYTES { 128 } else { clamped = clamped + 1; 0 }
    } else { 0 };
    let mask = b0 | b1 | b2 | b3 | b4 | b5 | b6 | b7;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            ((mask & 1u32) != 0 ==> b0 == 1u32)
            && ((mask & 2u32) != 0 ==> b1 == 2u32)
            && ((mask & 4u32) != 0 ==> b2 == 4u32)
            && ((mask & 8u32) != 0 ==> b3 == 8u32)
            && ((mask & 16u32) != 0 ==> b4 == 16u32)
            && ((mask & 32u32) != 0 ==> b5 == 32u32)
            && ((mask & 64u32) != 0 ==> b6 == 64u32)
            && ((mask & 128u32) != 0 ==> b7 == 128u32)
        ) by (bit_vector)
            requires
                (b0 == 0u32 || b0 == 1u32),
                (b1 == 0u32 || b1 == 2u32),
                (b2 == 0u32 || b2 == 4u32),
                (b3 == 0u32 || b3 == 8u32),
                (b4 == 0u32 || b4 == 16u32),
                (b5 == 0u32 || b5 == 32u32),
                (b6 == 0u32 || b6 == 64u32),
                (b7 == 0u32 || b7 == 128u32),
                mask == (b0 | b1 | b2 | b3 | b4 | b5 | b6 | b7);
    }
    (mask, clamped)
}

/// Steps a look at one seat takes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const SEAT_STEPS: u64 = 2;

/// Steps to follow one offset of a tree: what it names lies anywhere in the file.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const LINK_STEPS: u64 = 16;

/// Steps to check one controller.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const CTL_STEPS: u64 = 8;

/// Puts `key` on the first free seat from its own on; `false` where it sits already, or no seat is free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(keys).len() == old(used).len(),
        old(keys).len() > 0,
    ensures
        final(keys).len() == old(keys).len(),
        final(used).len() == old(used).len(),
))]
fn take_seat(keys: &mut Vec<i32>, used: &mut Vec<bool>, key: i32, b: &Budget) -> Result<bool, Short> {
    let cap = keys.len();
    let h = ((key as u32).wrapping_mul(0x9E37_79B9u32) as usize) % cap;
    let mut step: usize = 0;
    while step < cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                step <= cap,
                cap == keys.len(),
                cap == used.len(),
                cap == old(keys).len(),
                cap == old(used).len(),
                h < cap,
            ]);
            verus_builtin::decreases(cap - step);
        });
        b.steps(SEAT_STEPS)?;
        let idx = if step < cap - h { h + step } else { step - (cap - h) };
        if !used[idx] {
            used[idx] = true;
            keys[idx] = key;
            return Ok(true);
        }
        if keys[idx] == key {
            return Ok(false);
        }
        step = step + 1;
    }
    Ok(false)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    requires
        1 <= most && most <= 131_072,
    ensures
        seen_wf(&s),
        s.count == 0,
))]
pub fn new_seen_offsets(most: usize) -> SeenOffsets {
    SeenOffsets { keys: Vec::new(), used: Vec::new(), count: 0, most }
}

impl SeenOffsets {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(most: usize) -> Self {
        new_seen_offsets(most)
    }

    /// Insert `key`; returns `true` if newly inserted, `false` if already present or table full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            seen_wf(old(self)),
        ensures
            seen_wf(final(self)),
            r == Ok::<bool, Short>(true) ==> final(self).count == old(self).count + 1,
            r != Ok::<bool, Short>(true) ==> final(self).count == old(self).count,
    ))]
    pub fn insert(&mut self, key: i32, b: &Budget) -> Result<bool, Short> {
        if self.count + 1 >= self.most {
            return Ok(false);
        }
        if self.count >= self.keys.len() / 2 {
            self.grow(b)?;
        }
        let new = take_seat(&mut self.keys, &mut self.used, key, b)?;
        if new {
            self.count = self.count + 1;
        }
        Ok(new)
    }

    /// Twice the seats, and everyone seated anew.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            seen_wf(old(self)),
            old(self).count + 1 < old(self).most,
            old(self).count >= old(self).keys.len() / 2,
        ensures
            seen_wf(final(self)),
            final(self).count == old(self).count,
            final(self).most == old(self).most,
            r.is_ok() ==> final(self).count + 1 < final(self).keys.len(),
    ))]
    fn grow(&mut self, b: &Budget) -> Result<(), Short> {
        let old_cap = self.keys.len();
        let cap = if old_cap < 32 { 64 } else { old_cap * 2 };
        let mut keys = b.filled(cap, 0i32)?;
        let mut used = b.filled(cap, false)?;
        let mut i: usize = 0;
        while i < old_cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= old_cap,
                    old_cap == self.keys.len(),
                    old_cap == self.used.len(),
                    cap > 0,
                    cap == keys.len(),
                    cap == used.len(),
                    self.count == old(self).count,
                    self.most == old(self).most,
                    seen_wf(self),
                    cap <= 524_288,
                    self.count + 1 < cap,
                ]);
                verus_builtin::decreases(old_cap - i);
            });
            if self.used[i] {
                take_seat(&mut keys, &mut used, self.keys[i], b)?;
            }
            i = i + 1;
        }
        self.keys = keys;
        self.used = used;
        Ok(())
    }
}

/// Iterative pre-order DFS walk of a binary MDL node tree rooted at `root_at`.
/// Shares `seen` and `(cycles, clamped)` counters across the model and animation trees.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        seen_wf(old(seen)),
        model.len() <= i32::MAX as usize,
    ensures
        seen_wf(final(seen)),
        r matches Ok(out) ==> walk_wf(&out, model.len()),
))]
pub fn walk_node_tree(
    model: &[u8],
    root_at: i32,
    seen: &mut SeenOffsets,
    cycles: &mut i32,
    clamped: &mut i32,
    b: &Budget,
) -> Result<MdlWalkOutput, Short> {
    let mut nodes: Vec<MdlNodePlan> = Vec::new();
    let mut child_lists: Vec<Vec<i32>> = Vec::new();
    let mut stack: Vec<WalkFrame> = Vec::new();

    if root_at < 0 || model.len() < N_HEADER || (root_at as usize) > model.len() - N_HEADER {
        return Ok(MdlWalkOutput {
            bad_offset: root_at,
            has_error: true,
            nodes,
            children: Vec::new(),
        });
    }

    if !seen.insert(root_at, b)? {
        if *cycles < i32::MAX {
            *cycles = *cycles + 1;
        }
        return Ok(MdlWalkOutput {
            bad_offset: 0,
            has_error: false,
            nodes,
            children: Vec::new(),
        });
    }

    let root_u = root_at as usize;
    let root_type = read_u32_le(model, root_u + N_TYPE);
    let (root_mask, root_clamp) = node_payload_mask(root_u, root_type, model.len());
    if root_clamp > 0 && *clamped <= i32::MAX - root_clamp {
        *clamped = *clamped + root_clamp;
    }
    let mut root_cc = read_i32_le(model, root_u + N_CHILD_COUNT);
    let root_co = read_i32_le(model, root_u + N_CHILD_OFFSET);
    if root_cc > 0 && (root_co <= 0 || !fits_span(root_co as i64, root_cc as i64, 4, model.len())) {
        if *clamped < i32::MAX {
            *clamped = *clamped + 1;
        }
        root_cc = 0;
    }
    let root_cc_u = if root_cc > 0 { root_cc as usize } else { 0usize };
    let root_co_u = if root_cc > 0 { root_co as usize } else { 0usize };

    b.push(&mut nodes, MdlNodePlan {
        at: root_at,
        parent: -1,
        node_type: root_type,
        payload_mask: root_mask,
        child_start: 0,
        child_count: 0,
    })?;
    b.push(&mut child_lists, Vec::new())?;
    b.push(&mut stack, WalkFrame {
        node_idx: 0,
        child_off: root_co_u,
        child_count: root_cc_u,
        child_cursor: 0,
        depth: 0,
    })?;

    // Bound total loop steps explicitly: at most MAX_NODES pushes + child array visits bounded by model.len().
    // Every accepted node adds at most model.len()/4 child edges, and each edge is visited once.
    let mut bad_offset: i32 = 0;
    let mut has_error = false;
    let max_steps: usize = MAX_NODES.saturating_mul(64);
    let mut step: usize = 0;

    while stack.len() > 0 && step < max_steps {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                seen_wf(seen),
                step <= max_steps,
                nodes.len() <= MAX_NODES,
                child_lists.len() == nodes.len(),
                model.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < nodes.len() as int ==> (
                    0 <= nodes[k].at && (nodes[k].at as usize) + N_HEADER <= model.len()
                ),
                forall|k: int, j: int|
                    0 <= k < child_lists.len() as int && 0 <= j < child_lists[k].len() as int ==> (
                        0 <= #[trigger] child_lists[k][j] && (child_lists[k][j] as usize) < nodes.len()
                    ),
                forall|k: int| 0 <= k < stack.len() as int ==> (
                    stack[k].node_idx < nodes.len()
                    && stack[k].child_cursor <= stack[k].child_count
                    && stack[k].depth <= MAX_DEPTH
                    && (stack[k].child_count > 0 ==>
                        stack[k].child_off + stack[k].child_count * 4 <= model.len())
                ),
            ]);
            verus_builtin::decreases(max_steps - step);
        });
        step = step + 1;
        b.steps(LINK_STEPS)?;
        let top = stack.len() - 1;
        if stack[top].child_cursor >= stack[top].child_count {
            let _ = stack.pop();
            continue;
        }
        let parent_idx = stack[top].node_idx;
        let cur = stack[top].child_cursor;
        let child_off = stack[top].child_off;
        let depth = stack[top].depth;

        let mut frame = stack.pop().unwrap();
        frame.child_cursor = cur + 1;
        b.push(&mut stack, frame)?;

        let kid_at = read_i32_le(model, child_off + cur * 4);
        if kid_at < 0 || model.len() < N_HEADER || (kid_at as usize) > model.len() - N_HEADER {
            bad_offset = kid_at;
            has_error = true;
            break;
        }
        let next_depth = depth + 1;
        if next_depth > MAX_DEPTH || nodes.len() >= MAX_NODES || !seen.insert(kid_at, b)? {
            if *cycles < i32::MAX {
                *cycles = *cycles + 1;
            }
            continue;
        }

        let kid_idx = nodes.len();
        let kid_u = kid_at as usize;
        let kid_type = read_u32_le(model, kid_u + N_TYPE);
        let (kid_mask, kid_clamp) = node_payload_mask(kid_u, kid_type, model.len());
        if kid_clamp > 0 && *clamped <= i32::MAX - kid_clamp {
            *clamped = *clamped + kid_clamp;
        }
        let mut kid_cc = read_i32_le(model, kid_u + N_CHILD_COUNT);
        let kid_co = read_i32_le(model, kid_u + N_CHILD_OFFSET);
        if kid_cc > 0 && (kid_co <= 0 || !fits_span(kid_co as i64, kid_cc as i64, 4, model.len())) {
            if *clamped < i32::MAX {
                *clamped = *clamped + 1;
            }
            kid_cc = 0;
        }
        let kid_cc_u = if kid_cc > 0 { kid_cc as usize } else { 0usize };
        let kid_co_u = if kid_cc > 0 { kid_co as usize } else { 0usize };

        b.push(&mut nodes, MdlNodePlan {
            at: kid_at,
            parent: parent_idx as i32,
            node_type: kid_type,
            payload_mask: kid_mask,
            child_start: 0,
            child_count: 0,
        })?;
        b.push(&mut child_lists, Vec::new())?;
        b.push(&mut child_lists[parent_idx], kid_idx as i32)?;
        b.push(&mut stack, WalkFrame {
            node_idx: kid_idx,
            child_off: kid_co_u,
            child_count: kid_cc_u,
            child_cursor: 0,
            depth: next_depth,
        })?;
    }

    // Flatten child_lists into `children` and stamp `(child_start, child_count)` onto each node.
    let mut children: Vec<i32> = Vec::new();
    let mut ni: usize = 0;
    while ni < nodes.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                seen_wf(seen),
                ni <= nodes.len(),
                nodes.len() <= MAX_NODES,
                child_lists.len() == nodes.len(),
                children.len() <= MAX_NODES,
                forall|k: int| 0 <= k < nodes.len() as int ==> (
                    0 <= nodes[k].at && (nodes[k].at as usize) + N_HEADER <= model.len()
                ),
                forall|k: int| 0 <= k < ni as int ==> (
                    0 <= nodes[k].child_start
                    && 0 <= nodes[k].child_count
                    && (nodes[k].child_start as usize) + (nodes[k].child_count as usize) <= children.len()
                ),
                forall|k: int, j: int|
                    0 <= k < child_lists.len() as int && 0 <= j < child_lists[k].len() as int ==> (
                        0 <= #[trigger] child_lists[k][j] && (child_lists[k][j] as usize) < nodes.len()
                    ),
                forall|k: int| 0 <= k < children.len() as int ==> (
                    0 <= children[k] && (children[k] as usize) < nodes.len()
                ),
            ]);
            verus_builtin::decreases(nodes.len() - ni);
        });
        let start = children.len();
        let list_len = child_lists[ni].len();
        let mut added: usize = 0;
        let mut j: usize = 0;
        while j < list_len && children.len() < MAX_NODES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    seen_wf(seen),
                    j <= list_len,
                    ni < nodes.len(),
                    nodes.len() <= MAX_NODES,
                    child_lists.len() == nodes.len(),
                    list_len == child_lists[ni as int].len(),
                    start + added == children.len(),
                    children.len() <= MAX_NODES,
                    forall|k: int| 0 <= k < child_lists[ni as int].len() as int ==> (
                        0 <= child_lists[ni as int][k] && (child_lists[ni as int][k] as usize) < nodes.len()
                    ),
                    forall|k: int| 0 <= k < children.len() as int ==> (
                        0 <= children[k] && (children[k] as usize) < nodes.len()
                    ),
                ]);
                verus_builtin::decreases(list_len - j);
            });
            b.push(&mut children, child_lists[ni][j])?;
            added = added + 1;
            j = j + 1;
        }
        let mut np = nodes[ni];
        np.child_start = start as i32;
        np.child_count = added as i32;
        nodes[ni] = np;
        ni = ni + 1;
    }

    Ok(MdlWalkOutput { bad_offset, has_error, nodes, children })
}

/// Validate and decode a node's controller headers and float-array bounds. `room` is a list no longer needed, such as the
/// last node's: a model has a node for each bone of each animation, and a list a node costs more than what it holds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at + N_HEADER <= model.len(),
        model.len() <= i32::MAX as usize,
    ensures
        r matches Ok(out) ==> forall|k: int| 0 <= k < out.len() as int ==> (
            (#[trigger] out[k]).has_data == 1u8 ==> (
                out[k].keys > 0
                && out[k].per > 0
                && 0 <= out[k].time_byte_off
                && 0 <= out[k].val_byte_off
                && (out[k].time_byte_off as int) + (out[k].keys as int) * 4 <= model.len() as int
                && (out[k].val_byte_off as int) + (out[k].keys as int) * (out[k].per as int) * 4 <= model.len() as int
            )
        ),
))]
pub fn validate_controllers(
    model: &[u8],
    at: usize,
    clamped: &mut i32,
    room: Vec<MdlControllerPlan>,
    b: &Budget,
) -> Result<Vec<MdlControllerPlan>, Short> {
    let mut out = room;
    out.clear();
    let cn = read_i32_le(model, at + N_CTL_COUNT);
    let co = read_i32_le(model, at + N_CTL_OFFSET);
    let mut dn = read_i32_le(model, at + N_CTL_DATA_COUNT);
    let dof = read_i32_le(model, at + N_CTL_DATA_OFFSET);
    if cn <= 0 || co <= 0 {
        return Ok(out);
    }
    if !fits_span(co as i64, cn as i64, CTL_BYTES as i64, model.len()) {
        if *clamped < i32::MAX {
            *clamped = *clamped + 1;
        }
        return Ok(out);
    }
    if dn < 0 || dof < 0 || (dn > 0 && !fits_span(dof as i64, dn as i64, 4, model.len())) {
        if *clamped < i32::MAX {
            *clamped = *clamped + 1;
        }
        dn = 0;
    }

    let co_u = co as usize;
    let cn_u = cn as usize;
    let dn_u = dn as usize;
    let dof_u = if dof > 0 { dof as usize } else { 0usize };
    // Per-node controller float budget: cap total decoded floats at max(4096, dn_u * 4) so aliased
    // controller headers cannot amplify a small float pool into gigabytes of allocations.
    let node_float_cap: usize = if dn_u > 1024 {
        if dn_u <= usize::MAX / 4 { dn_u * 4 } else { usize::MAX }
    } else {
        4096
    };
    let mut float_used: usize = 0;
    b.steps((cn_u as u64).saturating_mul(CTL_STEPS))?;
    b.reserve(&mut out, cn_u)?;
    let mut i: usize = 0;
    while i < cn_u {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= cn_u,
                co_u + cn_u * CTL_BYTES <= model.len(),
                dn_u > 0 ==> dof_u + dn_u * 4 <= model.len(),
                model.len() <= i32::MAX as usize,
                float_used <= node_float_cap,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    out[k].has_data == 1u8 ==> (
                        out[k].keys > 0
                        && out[k].per > 0
                        && 0 <= out[k].time_byte_off
                        && 0 <= out[k].val_byte_off
                        && (out[k].time_byte_off as int) + (out[k].keys as int) * 4 <= model.len() as int
                        && (out[k].val_byte_off as int) + (out[k].keys as int) * (out[k].per as int) * 4 <= model.len() as int
                    )
                ),
            ]);
            verus_builtin::decreases(cn_u - i);
        });
        let r = co_u + i * CTL_BYTES;
        let ctl_type = read_i32_le(model, r);
        let keys = read_u16_le(model, r + 4) as usize;
        let tk = read_u16_le(model, r + 6) as usize;
        let vk = read_u16_le(model, r + 8) as usize;
        let fmt = model[r + 10];
        let bez = (fmt & CTL_BEZIER) != 0;
        let cols = (fmt & CTL_COLUMNS) as usize;
        let per = if bez { cols * 3 } else { cols };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((fmt & 0x0fu8) <= 15u8) by (bit_vector);
            assert(per <= 45);
            assert((keys as int) * (per as int) <= 65535 * 45) by (nonlinear_arith)
                requires keys <= 65535, per <= 45;
        }
        let val_floats = keys * per;
        let need_floats = keys + val_floats;
        let has_data = keys > 0
            && cols > 0
            && dof > 0
            && tk <= dn_u
            && keys <= dn_u - tk
            && vk <= dn_u
            && val_floats <= dn_u - vk;
        if has_data && need_floats <= node_float_cap - float_used {
            float_used = float_used + need_floats;
            let time_off = dof_u + tk * 4;
            let val_off = dof_u + vk * 4;
            b.push(&mut out, MdlControllerPlan {
                ctl_type,
                columns: cols as i32,
                bezier: if bez { 1 } else { 0 },
                has_data: 1,
                _pad0: 0,
                _pad1: 0,
                keys: keys as i32,
                per: per as i32,
                time_byte_off: time_off as i32,
                val_byte_off: val_off as i32,
            })?;
        } else {
            if has_data && *clamped < i32::MAX {
                *clamped = *clamped + 1;
            }
            b.push(&mut out, MdlControllerPlan {
                ctl_type,
                columns: cols as i32,
                bezier: if bez { 1 } else { 0 },
                has_data: 0,
                _pad0: 0,
                _pad1: 0,
                keys: 0,
                per: per as i32,
                time_byte_off: 0,
                val_byte_off: 0,
            })?;
        }
        i = i + 1;
    }
    Ok(out)
}

/// Iterative pre-order walk of an AABB walkmesh binary tree with depth cap `<= 128`,
/// node cap `<= 1 << 20`, and cycle/DAG protection via a visited-offset table.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        model.len() <= i32::MAX as usize,
    ensures
        r matches Ok(out) ==> forall|k: int| 0 <= k < out.len() as int ==> (
            0 < #[trigger] out[k].at
            && (out[k].at as usize) + AABB_BYTES <= model.len()
            && (-1 <= out[k].left && out[k].left < out.len() as i32)
            && (-1 <= out[k].right && out[k].right < out.len() as i32)
        ),
))]
pub fn walk_aabb_tree(model: &[u8], root_at: i32, b: &Budget) -> Result<Vec<MdlAabbPlan>, Short> {
    let mut out: Vec<MdlAabbPlan> = Vec::new();
    if root_at <= 0 || model.len() < AABB_BYTES || (root_at as usize) > model.len() - AABB_BYTES {
        return Ok(out);
    }
    let mut seen = new_seen_offsets(65_536);
    if !seen.insert(root_at, b)? {
        return Ok(out);
    }
    let root_u = root_at as usize;
    let l0 = read_i32_le(model, root_u + AB_LEFT);
    let r0 = read_i32_le(model, root_u + AB_RIGHT);
    b.push(&mut out, MdlAabbPlan { at: root_at, left: -1, right: -1 })?;
    let mut stack: Vec<AabbFrame> = Vec::new();
    b.push(&mut stack, AabbFrame { node_idx: 0, left_off: l0, right_off: r0, state: 0, depth: 0 })?;

    let max_steps: usize = 262_144;
    let mut step: usize = 0;
    while stack.len() > 0 && step < max_steps {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                seen_wf(&seen),
                step <= max_steps,
                out.len() <= MAX_AABB_NODES,
                model.len() >= AABB_BYTES,
                model.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    0 < out[k].at
                    && (out[k].at as usize) + AABB_BYTES <= model.len()
                    && (-1 <= out[k].left && out[k].left < out.len() as i32)
                    && (-1 <= out[k].right && out[k].right < out.len() as i32)
                ),
                forall|k: int| 0 <= k < stack.len() as int ==> (
                    stack[k].node_idx < out.len()
                    && stack[k].depth <= MAX_AABB_DEPTH
                ),
            ]);
            verus_builtin::decreases(max_steps - step);
        });
        step = step + 1;
        b.steps(LINK_STEPS)?;
        let mut frame = stack.pop().unwrap();
        if frame.state >= 2 {
            continue;
        }
        let is_left = frame.state == 0;
        let child_at = if is_left { frame.left_off } else { frame.right_off };
        let parent_idx = frame.node_idx;
        let next_depth = frame.depth + 1;
        frame.state = frame.state + 1;
        b.push(&mut stack, frame)?;

        if child_at <= 0
            || (child_at as usize) > model.len() - AABB_BYTES
            || next_depth > MAX_AABB_DEPTH
            || out.len() >= MAX_AABB_NODES
            || !seen.insert(child_at, b)?
        {
            continue;
        }
        let child_idx = out.len();
        let cu = child_at as usize;
        let cl = read_i32_le(model, cu + AB_LEFT);
        let cr = read_i32_le(model, cu + AB_RIGHT);
        b.push(&mut out, MdlAabbPlan { at: child_at, left: -1, right: -1 })?;
        let mut parent = out[parent_idx];
        if is_left {
            parent.left = child_idx as i32;
        } else {
            parent.right = child_idx as i32;
        }
        out[parent_idx] = parent;
        b.push(&mut stack, AabbFrame {
            node_idx: child_idx,
            left_off: cl,
            right_off: cr,
            state: 0,
            depth: next_depth,
        })?;
    }
    Ok(out)
}

/// Engine controller ID piecewise remap.
/// `kind_class`: 0 = generic/dummy, 1 = light, 2 = mesh family (incl. trigger), 3 = emitter.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn engine_controller_id(file: i32, kind_class: u8) -> i32 {
    if kind_class == 3 {
        if file >= 0x1b4 { return file.wrapping_add(0x5c); }
        if file >= 0x188 { return file.wrapping_add(0x48); }
        if file >= 0x164 { return file.wrapping_add(0x38); }
        if file >= 0x148 { return file.wrapping_add(0x30); }
        if file >= 0x114 { return file.wrapping_add(0x24); }
        if file >= 0xe4 { return file.wrapping_add(0x1c); }
        return if file >= 0x4c { file.wrapping_add(0x18) } else if file >= 8 { file.wrapping_add(8) } else { file };
    }
    if kind_class == 2 {
        if file >= 0x80 { return file.wrapping_add(0x20); }
        if file >= 0x74 { return file.wrapping_add(0x1c); }
        return if file >= 0x4c { file.wrapping_add(0x18) } else if file >= 8 { file.wrapping_add(8) } else { file };
    }
    if kind_class == 1 {
        return if file >= 0x4c { file.wrapping_add(0x18) } else if file >= 8 { file.wrapping_add(8) } else { file };
    }
    if file >= 0x48 {
        file.wrapping_add(0x18)
    } else if file >= 8 {
        file.wrapping_add(8)
    } else {
        file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn w32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn wrapper_and_cyclic_node_tree() {
        let model_size = M_SUPER_END + N_HEADER * 2 + 8;
        let mut data = vec![0u8; M_WRAPPER + model_size];
        w32(&mut data, 4, model_size as u32);
        w32(&mut data, 8, 0);
        data[M_WRAPPER + M_GEOM_TYPE] = 2;
        let root = M_SUPER_END;
        let child = root + N_HEADER;
        let child_arr = child + N_HEADER;
        w32(&mut data, M_WRAPPER + M_ROOT, root as u32);

        // Root node (dummy, type 1) -> child -> self-cycle back to root
        w32(&mut data, M_WRAPPER + root + N_TYPE, 1);
        w32(&mut data, M_WRAPPER + root + N_CHILD_OFFSET, child_arr as u32);
        w32(&mut data, M_WRAPPER + root + N_CHILD_COUNT, 1);
        w32(&mut data, M_WRAPPER + child_arr, child as u32);

        w32(&mut data, M_WRAPPER + child + N_TYPE, 1);
        w32(&mut data, M_WRAPPER + child + N_CHILD_OFFSET, (child_arr + 4) as u32);
        w32(&mut data, M_WRAPPER + child + N_CHILD_COUNT, 1);
        w32(&mut data, M_WRAPPER + child_arr + 4, root as u32);

        let w = parse_mdl_wrapper(&data);
        assert_eq!(w.err, WRAP_OK);
        let model = &data[M_WRAPPER..M_WRAPPER + w.model_size as usize];
        let mut seen = SeenOffsets::new(64);
        let mut cycles = 0;
        let mut clamped = 0;
        let walk = walk_node_tree(model, w.root_off, &mut seen, &mut cycles, &mut clamped, &Budget::endless()).unwrap();
        assert!(!walk.has_error);
        assert_eq!(walk.nodes.len(), 2);
        assert_eq!(cycles, 1);
        assert_eq!(walk.nodes[0].child_count, 1);
        assert_eq!(walk.children[0], 1);
        assert_eq!(walk.nodes[1].child_count, 0);
    }

    #[test]
    fn truncated_mesh_node_clamped_not_panicked() {
        let model_size = M_SUPER_END + N_HEADER;
        let mut data = vec![0u8; M_WRAPPER + model_size];
        w32(&mut data, 4, model_size as u32);
        data[M_WRAPPER + M_GEOM_TYPE] = 2;
        w32(&mut data, M_WRAPPER + M_ROOT, M_SUPER_END as u32);
        w32(&mut data, M_WRAPPER + M_SUPER_END + N_TYPE, 0x21); // TriMesh, but only 0x70 bytes present!
        let w = parse_mdl_wrapper(&data);
        assert_eq!(w.err, WRAP_OK);
        let model = &data[M_WRAPPER..M_WRAPPER + w.model_size as usize];
        let mut seen = SeenOffsets::new(64);
        let mut cycles = 0;
        let mut clamped = 0;
        let walk = walk_node_tree(model, w.root_off, &mut seen, &mut cycles, &mut clamped, &Budget::endless()).unwrap();
        assert!(!walk.has_error);
        assert_eq!(walk.nodes.len(), 1);
        assert_eq!(walk.nodes[0].payload_mask & PAYLOAD_MESH, 0);
        assert_eq!(clamped, 1);
    }

    #[test]
    fn aliased_controllers_capped_by_float_budget() {
        let mut model = vec![0u8; 4096];
        let at = 0usize;
        let ctl_off = 0x100usize;
        let ctl_cnt = 100usize;
        let data_off = 0x800usize;
        let data_cnt = 400usize; // 400 floats -> per-node cap = 4096 floats
        w32(&mut model, at + N_CTL_OFFSET, ctl_off as u32);
        w32(&mut model, at + N_CTL_COUNT, ctl_cnt as u32);
        w32(&mut model, at + N_CTL_DATA_OFFSET, data_off as u32);
        w32(&mut model, at + N_CTL_DATA_COUNT, data_cnt as u32);
        for i in 0..ctl_cnt {
            let r = ctl_off + i * CTL_BYTES;
            w32(&mut model, r, 8);
            model[r + 4..r + 6].copy_from_slice(&100u16.to_le_bytes()); // keys = 100
            model[r + 6..r + 8].copy_from_slice(&0u16.to_le_bytes()); // tk = 0
            model[r + 8..r + 10].copy_from_slice(&0u16.to_le_bytes()); // vk = 0
            model[r + 10] = 3; // cols = 3 -> 400 floats each -> 100 * 400 = 40,000 floats if uncapped
        }
        let mut clamped = 0;
        let plans = validate_controllers(&model, at, &mut clamped, Vec::new(), &Budget::endless()).unwrap();
        assert_eq!(plans.len(), ctl_cnt);
        let with_data = plans.iter().filter(|p| p.has_data != 0).count();
        assert_eq!(with_data, 10); // 10 * 400 = 4000 <= 4096
        assert_eq!(clamped, 90);
    }
}
