//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 16 Slice 3:
//! - `Rhi/Bounds`: overflow-free range & word-alignment arithmetic (`managed/Rhi/Bounds.cs`).
//! - `LooseBlock`: std140 alignment, ring capacity, type classification, and member write bounds
//!   (`managed/Graphics/Vulkan/LooseBlock.cs`).
//! - `VkGlsl`: comment/whitespace scanner, identifier/integer lexer, opaque declaration scanner,
//!   and full GL 4.6 -> Vulkan 1.3 GLSL graphics/compute/mesh translator
//!   (`managed/Graphics/Vulkan/VkGlsl*.cs`).
//! - `VulkanToolchain`: API version packing/comparison, vendor classification, physical device
//!   ranking/scoring & UUID matching, required feature/extension/limit refusal checks,
//!   unresolved `#include` scanning, ASCII sanitization, worker clamping, and SPIR-V header validation
//!   (`managed/Graphics/Vulkan/VulkanToolchain.cs`).

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// Binding kinds matching `CX.Graphics.Rhi.VkBindKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BIND_SAMPLED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BIND_STORAGE_IMAGE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BIND_UNIFORM_BLOCK: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BIND_STORAGE_BLOCK: u8 = 3;

/// Descriptor set 0 binding bases matching `VulkanToolchain`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_SAMPLED_BASE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_UNIFORM_BASE: u32 = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_STORAGE_BASE: u32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_IMAGE_BASE: u32 = 80;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_BINDLESS_SET: u32 = 1;

/// `VkGlsl` layout & push-constant limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_LOOSE_BINDING: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_BINDLESS_CAP_CONST: u32 = 1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_VIZ_ON_CONST: u32 = 1001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_MAX_LOCATIONS: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_PUSH_WORD: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_PUSH_FIXED_COUNT: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_PUSH_TAIL_AT: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLSL_PUSH_MAX_BYTES: i32 = 128;

/// Push-tail CLR fill type tags.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PUSH_FILL_OTHER: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PUSH_FILL_INT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PUSH_FILL_UINT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PUSH_FILL_FLOAT: u8 = 3;

/// Vulkan API version constants and PCI vendor IDs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_API_VERSION_1_0: u32 = 1u32 << 22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_API_VERSION_1_3: u32 = (1u32 << 22) | (3u32 << 12);

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_NVIDIA: u32 = 0x10DE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_AMD: u32 = 0x1002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_INTEL: u32 = 0x8086;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_KIND_NVIDIA: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_KIND_AMD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_KIND_INTEL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_VENDOR_KIND_OTHER: u8 = 4;

/// `VkPhysicalDeviceType` constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_DEV_TYPE_OTHER: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_DEV_TYPE_INTEGRATED: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_DEV_TYPE_DISCRETE: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_DEV_TYPE_VIRTUAL: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_DEV_TYPE_CPU: u32 = 4;

/// `VkResult` codes indicating no usable Vulkan driver on the host.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_INITIALIZATION_FAILED: i32 = -3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_INCOMPATIBLE_DRIVER: i32 = -9;

/// SPIR-V header magic and Vulkan 1.3 (SPIR-V 1.6) version words.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_MAGIC: u32 = 0x0723_0203;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPIRV_VERSION_1_6: u32 = 0x0001_0600;

/// Toolchain precompile worker ceiling (`VulkanToolchain.PrecompileBatch`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_MAX_PRECOMPILE_WORKERS: usize = 12;

/// Device requirement refusal codes (`tc_check_device_refusal`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_API_VERSION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_SWAPCHAIN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_VK13_FEATURES: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_DRAW_PARAMETERS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_DRAW_INDIRECT_COUNT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_TIMELINE_SEMAPHORE: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_SHADER_OUTPUT_LAYER: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_DESCRIPTOR_INDEXING: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_MULTI_DRAW_INDIRECT: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_DRAW_INDIRECT_FIRST_INSTANCE: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_TEXTURE_COMPRESSION_BC: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_IMAGE_CUBE_ARRAY: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_INDEPENDENT_BLEND: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_ROBUST_BUFFER_ACCESS: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_GEOMETRY_SHADER: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_QUEUE_FAMILY: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_PUSH_LIMIT: u8 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TC_REFUSE_BINDLESS_LIMIT: u8 = 18;

// ===========================================================================
// C-ABI Structs (Verus-verified)
// ===========================================================================

/// One opaque (`sampler*`, `image*`, `texture*`) declaration span found by `glsl_scan_opaques`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GlslOpaqueSpan {
    pub type_start: u32,
    pub type_len: u32,
    pub name_start: u32,
    pub name_len: u32,
    pub set: u32,
    pub binding: u32,
    pub array_len: i32,
    pub has_set: u8,
    pub has_binding: u8,
    pub bind_kind: u8,
    pub _pad: u8,
}

/// Physical device capabilities/limits checked by `tc_check_device_refusal`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TcDeviceRequirements {
    pub api_version: u32,
    pub max_push_constants_size: u32,
    pub max_bindless_samplers: u32,
    pub has_swapchain: u8,
    pub has_vk13_core: u8,
    pub has_draw_parameters: u8,
    pub has_draw_indirect_count: u8,
    pub has_timeline_semaphore: u8,
    pub has_shader_output_layer: u8,
    pub has_descriptor_indexing: u8,
    pub has_multi_draw_indirect: u8,
    pub has_draw_indirect_first_instance: u8,
    pub has_texture_compression_bc: u8,
    pub has_image_cube_array: u8,
    pub has_independent_blend: u8,
    pub has_robust_buffer_access: u8,
    pub has_geometry_shader: u8,
    pub has_graphics_compute_queue: u8,
    pub _pad: u8,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGlslOpaqueSpan(GlslOpaqueSpan);

    #[verifier::external_type_specification]
    pub struct ExTcDeviceRequirements(TcDeviceRequirements);

    pub open spec fn spec_vk_major(v: u32) -> u32 {
        (v >> 22u32) & 0x7Fu32
    }

    pub open spec fn spec_vk_minor(v: u32) -> u32 {
        (v >> 12u32) & 0x3FFu32
    }

    pub open spec fn spec_vk_patch(v: u32) -> u32 {
        v & 0xFFFu32
    }

    pub open spec fn spec_vk_at_least(api: u32, maj: u32, min: u32, pat: u32) -> bool {
        spec_vk_major(api) > maj
            || (spec_vk_major(api) == maj && (
                spec_vk_minor(api) > min
                    || (spec_vk_minor(api) == min && spec_vk_patch(api) >= pat)
            ))
    }

    pub open spec fn glsl_opaque_span_wf(s: &GlslOpaqueSpan, src_len: int) -> bool {
        s.type_len > 0
            && s.name_len > 0
            && (s.type_start as int) + (s.type_len as int) <= src_len
            && (s.name_start as int) + (s.name_len as int) <= src_len
            && (s.bind_kind == BIND_SAMPLED || s.bind_kind == BIND_STORAGE_IMAGE)
    }

    pub open spec fn spec_req_all_ok(r: TcDeviceRequirements) -> bool {
        spec_vk_at_least(r.api_version, 1, 3, 0)
            && r.has_swapchain != 0
            && r.has_vk13_core != 0
            && r.has_draw_parameters != 0
            && r.has_draw_indirect_count != 0
            && r.has_timeline_semaphore != 0
            && r.has_shader_output_layer != 0
            && r.has_descriptor_indexing != 0
            && r.has_multi_draw_indirect != 0
            && r.has_draw_indirect_first_instance != 0
            && r.has_texture_compression_bc != 0
            && r.has_image_cube_array != 0
            && r.has_independent_blend != 0
            && r.has_robust_buffer_access != 0
            && r.has_geometry_shader != 0
            && r.has_graphics_compute_queue != 0
            && r.max_push_constants_size >= 128
            && r.max_bindless_samplers > 0
    }
}

// ===========================================================================
// 1. Rhi/Bounds — overflow-free range & word-alignment checks
// ===========================================================================

/// True iff `[at, at + n)` lies inside `[0, size)` without unsigned wrap.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at <= size && n <= size - at),
))]
pub const fn bounds_inside(at: u64, n: u64, size: u64) -> bool {
    at <= size && n <= size - at
}

/// Signed counterpart matching `CX.Rhi.Bounds.Inside(long, long, long)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at >= 0 && n >= 0 && at <= size && n <= size - at),
))]
pub const fn bounds_inside_i64(at: i64, n: i64, size: i64) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

/// True iff `[at, at + n)` lies inside `[0, size)` and starts & ends on a 4-byte word boundary.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at <= size && n <= size - at && (at & 3u64) == 0 && (n & 3u64) == 0),
))]
pub const fn bounds_in_words(at: u64, n: u64, size: u64) -> bool {
    bounds_inside(at, n, size) && (at & 3u64) == 0 && (n & 3u64) == 0
}

/// Signed word-aligned range check matching `CX.Rhi.Bounds.InWords(long, long, long)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at >= 0 && n >= 0 && at <= size && n <= size - at && (at & 3i64) == 0 && (n & 3i64) == 0),
))]
pub const fn bounds_in_words_i64(at: i64, n: i64, size: i64) -> bool {
    bounds_inside_i64(at, n, size) && (at & 3i64) == 0 && (n & 3i64) == 0
}

// ===========================================================================
// 2. LooseBlock — std140 alignment, ring capacity & uniform staging bounds
// ===========================================================================

/// Round `offset` up to a multiple of `align` (`align > 0`), or `None` on zero align or overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        align == 0 ==> res.is_none(),
        res.is_some() ==> (
            align > 0
            && res.unwrap() >= offset
            && res.unwrap() - offset < align
            && res.unwrap() % align == 0
        ),
))]
pub fn loose_align_up(offset: usize, align: usize) -> Option<usize> {
    if align == 0 {
        return None;
    }
    let rem = offset % align;
    if rem == 0 {
        return Some(offset);
    }
    let add = align - rem;
    if offset > usize::MAX - add {
        return None;
    }
    let aligned = offset + add;
    #[cfg(verus_keep_ghost)]
    proof! {
        let q = (offset as int) / (align as int);
        assert((offset as int) == q * (align as int) + (rem as int)) by (nonlinear_arith)
            requires
                align > 0,
                rem == (offset as int) % (align as int),
                q == (offset as int) / (align as int);
        assert((aligned as int) == (q + 1) * (align as int)) by (nonlinear_arith)
            requires
                (offset as int) == q * (align as int) + (rem as int),
                add == (align as int) - (rem as int),
                aligned == (offset as int) + add;
        vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q + 1, align as int);
    }
    Some(aligned)
}

/// Compute grown ring/staging capacity `>= max(current, needed)` via doubling, capped at `usize::MAX / 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        needed > usize::MAX / 2 ==> res.is_none(),
        res.is_some() ==> (res.unwrap() >= needed && res.unwrap() >= current),
))]
pub fn loose_ring_capacity(current: usize, needed: usize) -> Option<usize> {
    let limit = usize::MAX / 2;
    if needed > limit {
        return None;
    }
    if needed <= current {
        return Some(current);
    }
    let mut cap: usize = if current == 0 { 16 } else { current };
    let half_limit = usize::MAX / 4;
    while cap < needed {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                cap >= 1,
                cap >= current,
                needed <= limit,
                limit == usize::MAX / 2,
                half_limit == usize::MAX / 4,
            ]);
            verus_builtin::decreases(if needed > cap { needed - cap } else { 0 });
        });
        if cap <= half_limit {
            cap = cap + cap;
        } else {
            cap = needed;
        }
    }
    Some(cap)
}

/// Round a loose uniform block size up to 16-byte UBO alignment (`-1` on negative or overflow).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes < 0 ==> r == -1,
        r >= 0 ==> (r >= bytes && r % 16 == 0 && r - bytes < 16),
))]
pub fn loose_block_align_bytes(bytes: i32) -> i32 {
    if bytes < 0 || bytes > i32::MAX - 15 {
        return -1;
    }
    ((bytes + 15) / 16) * 16
}

/// Compute element write offset inside a loose uniform block, or `-1` on OOB / strideless array / overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (
            elem >= 0
            && write_bytes > 0
            && offset >= 0
            && r >= offset
            && (r as int) + (write_bytes as int) <= (block_len as int)
            && (elem == 0 || stride > 0)
        ),
))]
pub fn loose_member_write_offset(
    offset: i32,
    bytes: i32,
    stride: i32,
    elem: i32,
    write_bytes: i32,
    block_len: i32,
) -> i32 {
    if elem < 0 || write_bytes <= 0 || block_len < 0 || offset < 0 || bytes < 0 || stride < 0 {
        return -1;
    }
    if elem > 0 && stride == 0 {
        return -1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (elem as i64) * (stride as i64) <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
            requires
                0 <= elem <= i32::MAX,
                0 <= stride <= i32::MAX;
    }
    let delta: i64 = (elem as i64) * (stride as i64);
    let off: i64 = (offset as i64) + delta;
    let limit: i64 = if bytes > write_bytes { bytes as i64 } else { write_bytes as i64 };
    if delta + (write_bytes as i64) > limit {
        return -1;
    }
    if off + (write_bytes as i64) > (block_len as i64) {
        return -1;
    }
    if off > (i32::MAX as i64) {
        return -1;
    }
    off as i32
}

/// Per-element array stride matching `LooseBlock.Members`: `size / count` when `count > 1`, else `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        (count <= 1 || size < 0) ==> r == 0,
        (count > 1 && size >= 0) ==> r == size / count,
))]
pub const fn loose_array_stride(size: i32, count: i32) -> i32 {
    if size < 0 || count <= 1 {
        0
    } else {
        size / count
    }
}

/// True iff GLSL type `ty` is integer-stored (`int`, `uint`, `bool`, `ivec*`, `uvec*`, `bvec*`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() < 3 ==> !r,
))]
pub fn loose_is_int_kind(ty: &[u8]) -> bool {
    let n = ty.len();
    if n == 3 && ty[0] == b'i' && ty[1] == b'n' && ty[2] == b't' {
        return true;
    }
    if n == 4 && ty[0] == b'u' && ty[1] == b'i' && ty[2] == b'n' && ty[3] == b't' {
        return true;
    }
    if n == 4 && ty[0] == b'b' && ty[1] == b'o' && ty[2] == b'o' && ty[3] == b'l' {
        return true;
    }
    if n >= 4
        && (ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'b')
        && ty[1] == b'v'
        && ty[2] == b'e'
        && ty[3] == b'c'
    {
        return true;
    }
    false
}

/// Compute `(base_align, total_bytes, array_stride)` for a GLSL built-in type under std140 layout.
/// `array_len == 0` or `1` denotes a non-array scalar/vector/matrix (`stride == 0`); `array_len > 1`
/// applies std140 16-byte array element stride rounding.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() ==> (
            res.unwrap().0 > 0
            && (res.unwrap().0 == 4 || res.unwrap().0 == 8 || res.unwrap().0 == 16 || res.unwrap().0 == 32)
            && res.unwrap().1 > 0
        ),
))]
pub fn loose_std140_type_layout(ty: &[u8], array_len: u32) -> Option<(u32, u32, u32)> {
    let n = ty.len();
    #[allow(unused_assignments)]
    let (mut base_align, mut elem_size): (u32, u32) = (0, 0);

    if (n == 4 && ty[0] == b'b' && ty[1] == b'o' && ty[2] == b'o' && ty[3] == b'l')
        || (n == 3 && ty[0] == b'i' && ty[1] == b'n' && ty[2] == b't')
        || (n == 4 && ty[0] == b'u' && ty[1] == b'i' && ty[2] == b'n' && ty[3] == b't')
        || (n == 5 && ty[0] == b'f' && ty[1] == b'l' && ty[2] == b'o' && ty[3] == b'a' && ty[4] == b't')
    {
        base_align = 4;
        elem_size = 4;
    } else if n == 6
        && ty[0] == b'd'
        && ty[1] == b'o'
        && ty[2] == b'u'
        && ty[3] == b'b'
        && ty[4] == b'l'
        && ty[5] == b'e'
    {
        base_align = 8;
        elem_size = 8;
    } else if (n == 4 || n == 5)
        && ((n == 4 && ty[0] == b'v' && ty[1] == b'e' && ty[2] == b'c')
            || (n == 5
                && (ty[0] == b'b' || ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'd')
                && ty[1] == b'v'
                && ty[2] == b'e'
                && ty[3] == b'c'))
    {
        let comp_b = ty[n - 1];
        if comp_b < b'2' || comp_b > b'4' {
            return None;
        }
        let comps: u32 = (comp_b - b'0') as u32;
        let is_d = n == 5 && ty[0] == b'd';
        let lane: u32 = if is_d { 8 } else { 4 };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(2u32 <= comps && comps <= 4u32);
            assert(lane == 4u32 || lane == 8u32);
            assert(comps * lane >= 8u32 && comps * lane <= 32u32) by (nonlinear_arith)
                requires 2u32 <= comps && comps <= 4u32 && (lane == 4u32 || lane == 8u32);
        }
        elem_size = comps * lane;
        base_align = if comps == 2 {
            2 * lane
        } else {
            4 * lane
        };
    } else if n >= 4 && n <= 7 {
        let is_d = ty[0] == b'd';
        let m0: usize = if is_d { 1 } else { 0 };
        if n >= m0 + 4 && ty[m0] == b'm' && ty[m0 + 1] == b'a' && ty[m0 + 2] == b't' {
            let c_b = ty[m0 + 3];
            if c_b < b'2' || c_b > b'4' {
                return None;
            }
            let cols: u32 = (c_b - b'0') as u32;
            let rows: u32 = if n == m0 + 4 {
                cols
            } else if n == m0 + 6 && ty[m0 + 4] == b'x' && ty[m0 + 5] >= b'2' && ty[m0 + 5] <= b'4' {
                (ty[m0 + 5] - b'0') as u32
            } else {
                return None;
            };
            let lane: u32 = if is_d { 8 } else { 4 };
            let col_align: u32 = if is_d && rows > 2 { 32 } else { 16 };
            let col_stride: u32 = if is_d && rows > 2 { 32 } else { 16 };
            let _ = lane;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(2u32 <= cols && cols <= 4u32);
                assert(col_stride == 16u32 || col_stride == 32u32);
                assert(cols * col_stride >= 32u32 && cols * col_stride <= 128u32) by (nonlinear_arith)
                    requires 2u32 <= cols && cols <= 4u32 && (col_stride == 16u32 || col_stride == 32u32);
            }
            base_align = col_align;
            elem_size = cols * col_stride;
        } else {
            return None;
        }
    } else {
        return None;
    }

    if array_len <= 1 {
        return Some((base_align, elem_size, 0));
    }
    let arr_align: u32 = if base_align < 16 { 16 } else { base_align };
    let rem = elem_size % arr_align;
    let stride: u32 = if rem == 0 {
        elem_size
    } else {
        elem_size + (arr_align - rem)
    };
    if stride == 0 || stride > 256 {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((array_len as u64) * (stride as u64) <= (u32::MAX as u64) * 256u64) by (nonlinear_arith)
            requires
                array_len <= u32::MAX,
                stride <= 256;
    }
    let total = (array_len as u64) * (stride as u64);
    if total == 0 || total > (i32::MAX as u64) {
        return None;
    }
    Some((arr_align, total as u32, stride))
}

/// Advance a std140 block cursor by one member, returning `(aligned_offset, next_offset)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        base_align == 0 ==> res.is_none(),
        res.is_some() ==> (
            base_align > 0
            && res.unwrap().0 >= cur_offset
            && res.unwrap().0 % base_align == 0
            && res.unwrap().1 == res.unwrap().0 + byte_size
        ),
))]
pub fn loose_std140_pack_member(
    cur_offset: usize,
    base_align: usize,
    byte_size: usize,
) -> Option<(usize, usize)> {
    let aligned = match loose_align_up(cur_offset, base_align) {
        Some(v) => v,
        None => return None,
    };
    if aligned > usize::MAX - byte_size {
        return None;
    }
    Some((aligned, aligned + byte_size))
}

// ===========================================================================
// 3. VkGlsl — Verus-verified GLSL lexer, comment masker & opaque scanner
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c),
))]
const fn is_glsl_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b == b' ' || b == b'\t' || b == b'\r'),
))]
const fn is_horiz_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || b == b'_'),
))]
const fn is_ident_start(b: u8) -> bool {
    (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || b == b'_'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || (b >= b'0' && b <= b'9') || b == b'_'),
))]
const fn is_ident_cont(b: u8) -> bool {
    (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || (b >= b'0' && b <= b'9') || b == b'_'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b >= b'0' && b <= b'9'),
))]
const fn is_ascii_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

/// Skip ASCII whitespace, `//` line comments, and `/* ... */` block comments starting at `pos`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        pos <= r <= src.len(),
))]
pub fn glsl_skip_ws_and_comments(src: &[u8], pos: usize) -> usize {
    let n = src.len();
    let mut i = pos;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= i <= n,
                n == src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = src[i];
        if is_glsl_ws(b) {
            i += 1;
        } else if b == b'/' && i + 1 < n && src[i + 1] == b'/' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while i < n && src[i] != b'\n' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= start_i,
                        start_i + 2 <= i <= n,
                        n == src.len(),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                i += 1;
            }
        } else if b == b'/' && n - i >= 2 && src[i + 1] == b'*' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while n - i >= 2 && !(src[i] == b'*' && src[i + 1] == b'/') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= start_i,
                        start_i + 2 <= i <= n,
                        n == src.len(),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                i += 1;
            }
            if n - i >= 2 {
                i += 2;
            } else {
                i = n;
            }
        } else {
            break;
        }
    }
    i
}

/// Blank all GLSL `//` and `/* ... */` comments to ASCII spaces while preserving newlines and length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src@.len(),
        forall|k: int| 0 <= k < src@.len() ==> (src@[k] == b'\n' ==> out@[k] == b'\n'),
))]
pub fn glsl_mask_comments(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n == src.len(),
                out@.len() == k as int,
                forall|j: int| 0 <= j < k as int ==> out@[j] == src@[j],
            ]);
            verus_builtin::decreases(n - k);
        });
        out.push(src[k]);
        k += 1;
    }

    let mut i: usize = 0;
    while n - i >= 2 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                out@.len() == n as int,
                forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
            ]);
            verus_builtin::decreases(n - i);
        });
        if out[i] == b'/' && out[i + 1] == b'/' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while i < n && out[i] != b'\n' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        start_i + 2 <= i <= n,
                        n == src.len(),
                        out@.len() == n as int,
                        forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                out[i] = b' ';
                i += 1;
            }
            if i < n {
                i += 1;
            }
        } else if out[i] == b'/' && out[i + 1] == b'*' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while n - i >= 2 && !(out[i] == b'*' && out[i + 1] == b'/') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        start_i + 2 <= i <= n,
                        n == src.len(),
                        out@.len() == n as int,
                        forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                if out[i] != b'\n' {
                    out[i] = b' ';
                }
                i += 1;
            }
            if n - i >= 2 {
                out[i] = b' ';
                out[i + 1] = b' ';
                i += 2;
            } else {
                if i < n && out[i] != b'\n' {
                    out[i] = b' ';
                }
                i = n;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Lex an ASCII identifier `[A-Za-z_][A-Za-z0-9_]*` starting at `pos`; returns end index (`pos` if none).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        pos <= r <= src.len(),
))]
pub fn glsl_lex_ident(src: &[u8], pos: usize) -> usize {
    let n = src.len();
    if pos >= n || !is_ident_start(src[pos]) {
        return pos;
    }
    let mut i = pos + 1;
    while i < n && is_ident_cont(src[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos < i <= n,
                n == src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Lex an unsigned decimal integer `[0-9]+` fitting in `u32` starting at `pos`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        r.is_some() ==> pos < r.unwrap().1 <= src.len(),
))]
pub fn glsl_lex_uint(src: &[u8], pos: usize) -> Option<(u32, usize)> {
    let n = src.len();
    if pos >= n || !is_ascii_digit(src[pos]) {
        return None;
    }
    let mut i = pos;
    let mut acc: u64 = 0;
    while i < n && is_ascii_digit(src[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= i <= n,
                n == src.len(),
                acc <= u32::MAX as u64,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (src[i] - b'0') as u64;
        let next = acc * 10 + d;
        if next > u32::MAX as u64 {
            return None;
        }
        acc = next;
        i += 1;
    }
    Some((acc as u32, i))
}

/// Find the matching closing delimiter (`close_ch`) for `open_ch` starting at `open`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        open <= src.len(),
    ensures
        r.is_some() ==> open <= r.unwrap() < src.len(),
))]
pub fn glsl_find_close_delim(src: &[u8], open: usize, open_ch: u8, close_ch: u8) -> Option<usize> {
    let n = src.len();
    let mut depth: usize = 0;
    let mut i = open;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                open <= i <= n,
                n == src.len(),
                depth <= i - open,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = src[i];
        if c == open_ch {
            depth += 1;
        } else if c == close_ch && depth > 0 {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        r ==> (end - start == lit.len()),
))]
fn range_eq_lit(buf: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    let len = end - start;
    if len != lit.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == end - start,
                start <= end <= buf.len(),
                len == lit.len(),
            ]);
            verus_builtin::decreases(len - i);
        });
        if buf[start + i] != lit[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= end <= buf.len(),
    ensures
        r ==> pos + lit.len() <= end,
))]
fn range_starts_with(buf: &[u8], pos: usize, end: usize, lit: &[u8]) -> bool {
    let rem = end - pos;
    if rem < lit.len() {
        return false;
    }
    range_eq_lit(buf, pos, pos + lit.len(), lit)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
fn range_all_ident_cont(buf: &[u8], start: usize, end: usize) -> bool {
    let mut i = start;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - i);
        });
        if !is_ident_cont(buf[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        start >= end ==> !r,
))]
fn range_is_opaque_type(buf: &[u8], start: usize, end: usize) -> bool {
    if start >= end {
        return false;
    }
    let direct = (range_starts_with(buf, start, end, b"sampler") && range_all_ident_cont(buf, start + 7, end))
        || (range_starts_with(buf, start, end, b"image") && range_all_ident_cont(buf, start + 5, end))
        || (range_starts_with(buf, start, end, b"texture") && range_all_ident_cont(buf, start + 7, end));
    if direct {
        return true;
    }
    let b0 = buf[start];
    if (b0 == b'i' || b0 == b'u') && start + 1 < end {
        let p = start + 1;
        return (range_starts_with(buf, p, end, b"sampler") && range_all_ident_cont(buf, p + 7, end))
            || (range_starts_with(buf, p, end, b"image") && range_all_ident_cont(buf, p + 5, end))
            || (range_starts_with(buf, p, end, b"texture") && range_all_ident_cont(buf, p + 7, end));
    }
    false
}

/// True iff `ty` matches GLSL opaque types `^[iu]?(sampler|image|texture)\w*$`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() == 0 ==> !r,
))]
pub fn glsl_is_opaque_type(ty: &[u8]) -> bool {
    range_is_opaque_type(ty, 0, ty.len())
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        r == BIND_SAMPLED || r == BIND_STORAGE_IMAGE,
))]
fn range_opaque_bind_kind(buf: &[u8], start: usize, end: usize) -> u8 {
    let mut i = start;
    while end - i >= 5 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - i);
        });
        if buf[i] == b'i'
            && buf[i + 1] == b'm'
            && buf[i + 2] == b'a'
            && buf[i + 3] == b'g'
            && buf[i + 4] == b'e'
        {
            return BIND_STORAGE_IMAGE;
        }
        i += 1;
    }
    BIND_SAMPLED
}

/// Bind kind for an opaque GLSL type: `BIND_STORAGE_IMAGE` if it contains `"image"`, else `BIND_SAMPLED`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == BIND_SAMPLED || r == BIND_STORAGE_IMAGE,
))]
pub fn glsl_opaque_bind_kind(ty: &[u8]) -> u8 {
    range_opaque_bind_kind(ty, 0, ty.len())
}

/// True iff `ty` matches GLSL built-in scalar, vector, or matrix types.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() < 3 ==> !r,
))]
pub fn glsl_is_builtin_type(ty: &[u8]) -> bool {
    let n = ty.len();
    if range_eq_lit(ty, 0, n, b"bool")
        || range_eq_lit(ty, 0, n, b"int")
        || range_eq_lit(ty, 0, n, b"uint")
        || range_eq_lit(ty, 0, n, b"float")
        || range_eq_lit(ty, 0, n, b"double")
    {
        return true;
    }
    if n == 4 && ty[0] == b'v' && ty[1] == b'e' && ty[2] == b'c' && ty[3] >= b'2' && ty[3] <= b'4' {
        return true;
    }
    if n == 5
        && (ty[0] == b'b' || ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'd')
        && ty[1] == b'v'
        && ty[2] == b'e'
        && ty[3] == b'c'
        && ty[4] >= b'2'
        && ty[4] <= b'4'
    {
        return true;
    }
    if n >= 4 && n <= 7 {
        let m0: usize = if ty[0] == b'd' { 1 } else { 0 };
        if n >= m0 + 4
            && ty[m0] == b'm'
            && ty[m0 + 1] == b'a'
            && ty[m0 + 2] == b't'
            && ty[m0 + 3] >= b'2'
            && ty[m0 + 3] <= b'4'
        {
            if n == m0 + 4 {
                return true;
            }
            if n == m0 + 6 && ty[m0 + 4] == b'x' && ty[m0 + 5] >= b'2' && ty[m0 + 5] <= b'4' {
                return true;
            }
        }
    }
    false
}

/// True iff uniform type `ty` belongs in the loose uniform block (`!opaque && != "atomic_uint"`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn glsl_is_loose_type(ty: &[u8]) -> bool {
    !glsl_is_opaque_type(ty) && !range_eq_lit(ty, 0, ty.len(), b"atomic_uint")
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
fn is_decl_lead_qual(buf: &[u8], start: usize, end: usize) -> bool {
    range_eq_lit(buf, start, end, b"flat")
        || range_eq_lit(buf, start, end, b"smooth")
        || range_eq_lit(buf, start, end, b"noperspective")
        || range_eq_lit(buf, start, end, b"invariant")
        || range_eq_lit(buf, start, end, b"centroid")
        || range_eq_lit(buf, start, end, b"sample")
        || range_eq_lit(buf, start, end, b"precise")
        || range_eq_lit(buf, start, end, b"highp")
        || range_eq_lit(buf, start, end, b"mediump")
        || range_eq_lit(buf, start, end, b"lowp")
        || range_eq_lit(buf, start, end, b"readonly")
        || range_eq_lit(buf, start, end, b"writeonly")
        || range_eq_lit(buf, start, end, b"coherent")
        || range_eq_lit(buf, start, end, b"volatile")
        || range_eq_lit(buf, start, end, b"restrict")
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
fn range_starts_decl(buf: &[u8], start: usize, end: usize) -> bool {
    let mut sp = start;
    while sp < end
        && ((buf[sp] >= b'a' && buf[sp] <= b'z')
            || (buf[sp] >= b'A' && buf[sp] <= b'Z')
            || buf[sp] == b'_')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= sp <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - sp);
        });
        sp += 1;
    }
    range_eq_lit(buf, start, sp, b"layout")
        || range_eq_lit(buf, start, sp, b"uniform")
        || range_eq_lit(buf, start, sp, b"in")
        || range_eq_lit(buf, start, sp, b"out")
        || range_eq_lit(buf, start, sp, b"buffer")
        || range_eq_lit(buf, start, sp, b"flat")
        || range_eq_lit(buf, start, sp, b"smooth")
        || range_eq_lit(buf, start, sp, b"noperspective")
        || range_eq_lit(buf, start, sp, b"centroid")
        || range_eq_lit(buf, start, sp, b"sample")
        || range_eq_lit(buf, start, sp, b"readonly")
        || range_eq_lit(buf, start, sp, b"writeonly")
        || range_eq_lit(buf, start, sp, b"coherent")
        || range_eq_lit(buf, start, sp, b"volatile")
        || range_eq_lit(buf, start, sp, b"restrict")
        || range_eq_lit(buf, start, sp, b"highp")
        || range_eq_lit(buf, start, sp, b"mediump")
        || range_eq_lit(buf, start, sp, b"lowp")
}

/// Extract a literal `u32` qualifier value `\b<key>\s*=\s*(\w+)` inside `buf[start..end]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
        key.len() > 0,
))]
fn find_layout_qual_u32(buf: &[u8], start: usize, end: usize, key: &[u8]) -> Option<u32> {
    let klen = key.len();
    let mut i = start;
    while end - i >= klen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
                klen == key.len(),
                klen > 0,
            ]);
            verus_builtin::decreases(end - i);
        });
        let prev_ok = i == start || !is_ident_cont(buf[i - 1]);
        let next_pos = i + klen;
        let next_ok = next_pos == end || !is_ident_cont(buf[next_pos]);
        if prev_ok && next_ok && range_eq_lit(buf, i, next_pos, key) {
            let mut j = next_pos;
            while j < end && is_glsl_ws(buf[j]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        next_pos <= j <= end <= buf.len(),
                    ]);
                    verus_builtin::decreases(end - j);
                });
                j += 1;
            }
            if j < end && buf[j] == b'=' {
                j += 1;
                while j < end && is_glsl_ws(buf[j]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            next_pos <= j <= end <= buf.len(),
                        ]);
                        verus_builtin::decreases(end - j);
                    });
                    j += 1;
                }
                let val_start = j;
                while j < end && is_ident_cont(buf[j]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            val_start <= j <= end <= buf.len(),
                        ]);
                        verus_builtin::decreases(end - j);
                    });
                    j += 1;
                }
                if j > val_start {
                    match glsl_lex_uint(buf, val_start) {
                        Some((v, v_end)) if v_end == j => return Some(v),
                        _ => return None,
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// First file-scope non-preprocessor line outside `#if..#endif` conditionals (`VkGlsl.BodyStart`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= src@.len(),
))]
pub fn glsl_body_start(src: &[u8]) -> usize {
    let mask = glsl_mask_comments(src);
    let n = mask.len();
    let mut depth: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == mask@.len(),
                n == src@.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut eol = i;
        while eol < n && mask[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= eol <= n,
                    n == mask@.len(),
                ]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(mask[ts]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= ts <= eol <= n,
                    n == mask@.len(),
                ]);
                verus_builtin::decreases(eol - ts);
            });
            ts += 1;
        }
        if ts < eol && mask[ts] == b'#' {
            let mut d = ts + 1;
            while d < eol && is_glsl_ws(mask[d]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        ts < d <= eol <= n,
                        n == mask@.len(),
                    ]);
                    verus_builtin::decreases(eol - d);
                });
                d += 1;
            }
            if range_starts_with(mask.as_slice(), d, eol, b"if") {
                if depth < i32::MAX {
                    depth += 1;
                }
            } else if range_starts_with(mask.as_slice(), d, eol, b"endif") {
                if depth > i32::MIN {
                    depth -= 1;
                }
            }
        } else if ts < eol && depth == 0 {
            return i;
        }
        i = if eol < n { eol + 1 } else { n };
    }
    n
}

/// Scan every file-scope opaque (`sampler*`, `image*`, `texture*`) uniform declaration in `src`,
/// matching `VkGlsl.Opaques`: handles single-line & block comments, doubled spaces, leading/trailing
/// qualifiers, multiple declarators on one line, array types, and `layout(set = S, binding = N)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], src@.len() as int),
))]
pub fn glsl_scan_opaques(src: &[u8]) -> Vec<GlslOpaqueSpan> {
    let mut out: Vec<GlslOpaqueSpan> = Vec::new();
    let n = src.len();
    if n > i32::MAX as usize {
        return out;
    }
    let mask = glsl_mask_comments(src);
    let m = mask.as_slice();
    let mut brace: i32 = 0;
    let mut paren: i32 = 0;
    let mut i: usize = 0;

    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src@.len(),
                n == mask@.len(),
                m.len() == n,
                n <= i32::MAX as usize,
                forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], n as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut eol = i;
        while eol < n && m[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= eol <= n,
                    n == m.len(),
                ]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(m[ts]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= ts <= eol <= n,
                    n == m.len(),
                ]);
                verus_builtin::decreases(eol - ts);
            });
            ts += 1;
        }
        if ts < eol && m[ts] == b'#' {
            i = if eol < n { eol + 1 } else { n };
            continue;
        }
        let mut jumped = false;
        let mut next_i = if eol < n { eol + 1 } else { n };

        if brace == 0 && paren == 0 && range_starts_decl(m, ts, eol) {
            let mut term = i;
            while term < n && m[term] != b';' && m[term] != b'{' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= term <= n,
                        n == m.len(),
                    ]);
                    verus_builtin::decreases(n - term);
                });
                term += 1;
            }
            if term < n && term > 0 {
                if m[term] == b';' {
                    parse_opaque_stmt_into(m, i, term, &mut out);
                    if term > eol {
                        let mut nl = term;
                        while nl < n && m[nl] != b'\n' {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([
                                    i <= eol < term <= nl <= n,
                                    n == m.len(),
                                ]);
                                verus_builtin::decreases(n - nl);
                            });
                            nl += 1;
                        }
                        next_i = if nl < n { nl + 1 } else { n };
                        jumped = true;
                    }
                } else {
                    // Block statement '{': skip past matching '}' and trailing ';'.
                    if let Some(close) = glsl_find_close_delim(m, term, b'{', b'}') {
                        let mut semi = close;
                        while semi < n && m[semi] != b';' {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([
                                    i <= term <= close <= semi <= n,
                                    n == m.len(),
                                ]);
                                verus_builtin::decreases(n - semi);
                            });
                            semi += 1;
                        }
                        if semi < n && semi > 0 {
                            let mut nl = semi;
                            while nl < n && m[nl] != b'\n' {
                                #[cfg(verus_keep_ghost)]
                                verus_builtin_macros::verus_proof_expr!({
                                    verus_builtin::invariant([
                                        i <= semi <= nl <= n,
                                        n == m.len(),
                                    ]);
                                    verus_builtin::decreases(n - nl);
                                });
                                nl += 1;
                            }
                            next_i = if nl < n { nl + 1 } else { n };
                            jumped = true;
                        }
                    }
                }
            }
        }

        if !jumped {
            let mut p = i;
            while p < eol {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= p <= eol <= n,
                        n == m.len(),
                    ]);
                    verus_builtin::decreases(eol - p);
                });
                let c = m[p];
                if c == b'{' && brace < i32::MAX {
                    brace += 1;
                } else if c == b'}' && brace > i32::MIN {
                    brace -= 1;
                } else if c == b'(' && paren < i32::MAX {
                    paren += 1;
                } else if c == b')' && paren > i32::MIN {
                    paren -= 1;
                }
                p += 1;
            }
        }
        i = next_i;
    }

    out
}

/// Parse one `;`-terminated masked statement `m[stmt_start..stmt_end]` and push any opaque
/// declarators into `out`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        stmt_start <= stmt_end <= m.len(),
        m.len() <= i32::MAX as usize,
        forall|k: int| 0 <= k < old(out)@.len() ==> glsl_opaque_span_wf(&old(out)@[k], m@.len() as int),
    ensures
        forall|k: int| 0 <= k < final(out)@.len() ==> glsl_opaque_span_wf(&final(out)@[k], m@.len() as int),
))]
fn parse_opaque_stmt_into(
    m: &[u8],
    stmt_start: usize,
    stmt_end: usize,
    out: &mut Vec<GlslOpaqueSpan>,
) {
    let mut p = stmt_start;
    while p < stmt_end && is_glsl_ws(m[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([stmt_start <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        p += 1;
    }

    // Optional `layout(...)`
    let mut lq_start: usize = 0;
    let mut lq_end: usize = 0;
    let mut has_layout = false;
    if range_starts_with(m, p, stmt_end, b"layout") {
        let mut q = p + 6;
        while q < stmt_end && is_glsl_ws(m[q]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([p + 6 <= q <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - q);
            });
            q += 1;
        }
        if q < stmt_end && m[q] == b'(' {
            let mut r = q + 1;
            while r < stmt_end && m[r] != b'(' && m[r] != b')' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([q + 1 <= r <= stmt_end <= m.len()]);
                    verus_builtin::decreases(stmt_end - r);
                });
                r += 1;
            }
            if r < stmt_end && m[r] == b')' {
                lq_start = q + 1;
                lq_end = r;
                has_layout = true;
                p = r + 1;
                while p < stmt_end && is_glsl_ws(m[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([r + 1 <= p <= stmt_end <= m.len()]);
                        verus_builtin::decreases(stmt_end - p);
                    });
                    p += 1;
                }
            } else {
                return;
            }
        }
    }

    // Optional qualifiers before storage keyword
    while p < stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([stmt_start <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        let p0 = p;
        let w_end = glsl_lex_ident(m, p);
        if w_end <= p0 || w_end >= stmt_end || !is_glsl_ws(m[w_end]) {
            break;
        }
        if !is_decl_lead_qual(m, p0, w_end) {
            break;
        }
        p = w_end;
        while p < stmt_end && is_glsl_ws(m[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([stmt_start <= p0 < w_end <= p <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - p);
            });
            p += 1;
        }
    }

    // Storage keyword must be `uniform`
    let st_end = glsl_lex_ident(m, p);
    if st_end <= p || st_end > stmt_end || !range_eq_lit(m, p, st_end, b"uniform") {
        return;
    }
    p = st_end;
    if p < stmt_end && is_ident_cont(m[p]) {
        return;
    }

    // Skip whitespace and any post-storage lead qualifiers (`uniform readonly image2D ...`)
    while p < stmt_end && is_glsl_ws(m[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([st_end <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        p += 1;
    }
    while p < stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([st_end <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        let p0 = p;
        let w_end = glsl_lex_ident(m, p);
        if w_end <= p0 || w_end >= stmt_end || !is_glsl_ws(m[w_end]) {
            break;
        }
        if !is_decl_lead_qual(m, p0, w_end) {
            break;
        }
        p = w_end;
        while p < stmt_end && is_glsl_ws(m[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([st_end <= p0 < w_end <= p <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - p);
            });
            p += 1;
        }
    }

    // Type token
    let ty_start = p;
    let mut ty_end = p;
    while ty_end < stmt_end && is_ident_cont(m[ty_end]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ty_start <= ty_end <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - ty_end);
        });
        ty_end += 1;
    }
    if ty_end <= ty_start || !range_is_opaque_type(m, ty_start, ty_end) {
        return;
    }
    let kind = range_opaque_bind_kind(m, ty_start, ty_end);

    let (has_binding, binding) = if has_layout {
        match find_layout_qual_u32(m, lq_start, lq_end, b"binding") {
            Some(v) => (1u8, v),
            None => (0u8, 0u32),
        }
    } else {
        (0u8, 0u32)
    };
    let (has_set, set) = if has_layout {
        match find_layout_qual_u32(m, lq_start, lq_end, b"set") {
            Some(v) => (1u8, v),
            None => (0u8, 0u32),
        }
    } else {
        (0u8, 0u32)
    };

    // Split remaining declarator list on top-level commas (outside `()` and `[]`)
    let mut part_start = ty_end;
    let mut cursor = ty_end;
    let mut depth: usize = 0;
    let mut staged: Vec<GlslOpaqueSpan> = Vec::new();
    let mut all_valid = true;

    while cursor <= stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ty_start < ty_end <= part_start <= cursor <= stmt_end <= m.len(),
                m.len() <= i32::MAX as usize,
                kind == BIND_SAMPLED || kind == BIND_STORAGE_IMAGE,
                forall|k: int| 0 <= k < staged@.len() ==> glsl_opaque_span_wf(&staged@[k], m@.len() as int),
            ]);
            verus_builtin::decreases((stmt_end as int) + 1 - (cursor as int));
        });
        let at_end = cursor == stmt_end;
        let is_split = at_end || (m[cursor] == b',' && depth == 0);
        if is_split {
            let mut dp = part_start;
            while dp < cursor && is_glsl_ws(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let name_start = dp;
            while dp < cursor && is_ident_cont(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([name_start <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let name_end = dp;
            if name_end <= name_start {
                all_valid = false;
                break;
            }
            while dp < cursor && is_glsl_ws(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([name_end <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let mut array_len: i32 = -1;
            if dp < cursor && m[dp] == b'[' {
                dp += 1;
                let mut inner_s = dp;
                while inner_s < cursor && is_glsl_ws(m[inner_s]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([dp <= inner_s <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - inner_s);
                    });
                    inner_s += 1;
                }
                while dp < cursor && m[dp] != b']' {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - dp);
                    });
                    dp += 1;
                }
                if dp >= cursor {
                    all_valid = false;
                    break;
                }
                let arr_close = dp;
                if let Some((v, ve)) = glsl_lex_uint(m, inner_s) {
                    if ve <= arr_close && v <= i32::MAX as u32 {
                        let mut tail = ve;
                        while tail < arr_close && is_glsl_ws(m[tail]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([ve <= tail <= arr_close <= cursor <= stmt_end <= m.len()]);
                                verus_builtin::decreases(arr_close - tail);
                            });
                            tail += 1;
                        }
                        if tail == arr_close {
                            array_len = v as i32;
                        }
                    }
                }
                dp = arr_close + 1;
                while dp < cursor && is_glsl_ws(m[dp]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([arr_close < dp <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - dp);
                    });
                    dp += 1;
                }
            }
            if dp < cursor {
                if m[dp] == b'=' {
                    dp += 1;
                    while dp < cursor && is_glsl_ws(m[dp]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                            verus_builtin::decreases(cursor - dp);
                        });
                        dp += 1;
                    }
                    if dp >= cursor {
                        all_valid = false;
                        break;
                    }
                } else {
                    all_valid = false;
                    break;
                }
            }
            staged.push(GlslOpaqueSpan {
                type_start: ty_start as u32,
                type_len: (ty_end - ty_start) as u32,
                name_start: name_start as u32,
                name_len: (name_end - name_start) as u32,
                set,
                binding,
                array_len,
                has_set,
                has_binding,
                bind_kind: kind,
                _pad: 0,
            });
            if at_end {
                break;
            }
            cursor += 1;
            part_start = cursor;
        } else {
            let c = m[cursor];
            if (c == b'(' || c == b'[') && depth < usize::MAX {
                depth += 1;
            } else if (c == b')' || c == b']') && depth > 0 {
                depth -= 1;
            }
            cursor += 1;
        }
    }

    if all_valid && !staged.is_empty() {
        let mut s_idx: usize = 0;
        let slen = staged.len();
        while s_idx < slen {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s_idx <= slen,
                    slen == staged@.len(),
                    forall|k: int| 0 <= k < slen as int ==> glsl_opaque_span_wf(&staged@[k], m@.len() as int),
                    forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], m@.len() as int),
                ]);
                verus_builtin::decreases(slen - s_idx);
            });
            out.push(staged[s_idx]);
            s_idx += 1;
        }
    }
}

// ===========================================================================
// 4. VulkanToolchain — Verus-verified probe, scoring, refusal & compiler cores
// ===========================================================================

/// Pack a Vulkan API version word `(variant, major, minor, patch)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub const fn vk_make_api_version(variant: u32, major: u32, minor: u32, patch: u32) -> u32 {
    ((variant & 0x7u32) << 29)
        | ((major & 0x7Fu32) << 22)
        | ((minor & 0x3FFu32) << 12)
        | (patch & 0xFFFu32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_vk_major(v),
))]
pub const fn vk_version_major(v: u32) -> u32 {
    (v >> 22u32) & 0x7Fu32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_vk_minor(v),
))]
pub const fn vk_version_minor(v: u32) -> u32 {
    (v >> 12u32) & 0x3FFu32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_vk_patch(v),
))]
pub const fn vk_version_patch(v: u32) -> u32 {
    v & 0xFFFu32
}

/// Lexicographic Vulkan API version comparison `(major, minor, patch) >= (min_major, min_minor, min_patch)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_vk_at_least(api, min_major, min_minor, min_patch),
))]
pub const fn vk_version_at_least(api: u32, min_major: u32, min_minor: u32, min_patch: u32) -> bool {
    let maj = vk_version_major(api);
    let min = vk_version_minor(api);
    let pat = vk_version_patch(api);
    if maj != min_major {
        maj > min_major
    } else if min != min_minor {
        min > min_minor
    } else {
        pat >= min_patch
    }
}

/// Classify a Vulkan PCI vendor ID (`0x10DE` NVIDIA, `0x1002` AMD, `0x8086` Intel, `0` none, else other).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= VK_VENDOR_KIND_OTHER,
        vendor_id == 0 ==> r == VK_VENDOR_KIND_NONE,
        vendor_id == VK_VENDOR_NVIDIA ==> r == VK_VENDOR_KIND_NVIDIA,
        vendor_id == VK_VENDOR_AMD ==> r == VK_VENDOR_KIND_AMD,
        vendor_id == VK_VENDOR_INTEL ==> r == VK_VENDOR_KIND_INTEL,
))]
pub const fn tc_classify_vendor(vendor_id: u32) -> u8 {
    match vendor_id {
        0 => VK_VENDOR_KIND_NONE,
        VK_VENDOR_NVIDIA => VK_VENDOR_KIND_NVIDIA,
        VK_VENDOR_AMD => VK_VENDOR_KIND_AMD,
        VK_VENDOR_INTEL => VK_VENDOR_KIND_INTEL,
        _ => VK_VENDOR_KIND_OTHER,
    }
}

/// Known vendor GL-style name (`""` for 0 or unknown — callers format `"Vulkan vendor 0x{:04x}"` for other).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn tc_vendor_name(vendor_id: u32) -> &'static [u8] {
    match tc_classify_vendor(vendor_id) {
        VK_VENDOR_KIND_NVIDIA => b"NVIDIA Corporation",
        VK_VENDOR_KIND_AMD => b"AMD",
        VK_VENDOR_KIND_INTEL => b"Intel",
        _ => b"",
    }
}

/// Physical device preference rank: discrete (3) > integrated (2) > virtual (1) > other/CPU (0).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= 3,
        dev_type == VK_DEV_TYPE_DISCRETE ==> r == 3,
        dev_type == VK_DEV_TYPE_INTEGRATED ==> r == 2,
        dev_type == VK_DEV_TYPE_VIRTUAL ==> r == 1,
        (dev_type != VK_DEV_TYPE_DISCRETE && dev_type != VK_DEV_TYPE_INTEGRATED && dev_type != VK_DEV_TYPE_VIRTUAL) ==> r == 0,
))]
pub const fn tc_device_type_rank(dev_type: u32) -> i32 {
    match dev_type {
        VK_DEV_TYPE_DISCRETE => 3,
        VK_DEV_TYPE_INTEGRATED => 2,
        VK_DEV_TYPE_VIRTUAL => 1,
        _ => 0,
    }
}

/// True iff `a` and `b` are both 16-byte Vulkan device UUIDs with identical bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a@.len() == 16 && b@.len() == 16 && forall|k: int| 0 <= k < 16 ==> a@[k] == b@[k]),
))]
pub fn tc_uuid_matches(a: &[u8], b: &[u8]) -> bool {
    if a.len() != 16 || b.len() != 16 {
        return false;
    }
    let mut i: usize = 0;
    while i < 16 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 16,
                a.len() == 16,
                b.len() == 16,
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(16 - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Score a candidate physical device (`-1` if ineligible; UUID-matched devices outrank all non-matched).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!has_required || !spec_vk_at_least(api_version, 1, 3, 0)) <==> r == -1,
        (has_required && spec_vk_at_least(api_version, 1, 3, 0) && uuid_matched) ==> 100 <= r <= 103,
        (has_required && spec_vk_at_least(api_version, 1, 3, 0) && !uuid_matched) ==> 0 <= r <= 3,
))]
pub const fn tc_score_device(
    dev_type: u32,
    api_version: u32,
    uuid_matched: bool,
    has_required: bool,
) -> i32 {
    if !has_required || !vk_version_at_least(api_version, 1, 3, 0) {
        return -1;
    }
    let base = tc_device_type_rank(dev_type);
    if uuid_matched { base + 100 } else { base }
}

/// Evaluate required Vulkan 1.3 version, extensions, features, queue family, and limits.
/// Returns `TC_REFUSE_NONE (0)` iff every requirement is satisfied, otherwise the first refusal code.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= TC_REFUSE_BINDLESS_LIMIT,
        (r == TC_REFUSE_NONE) <==> spec_req_all_ok(req),
))]
pub const fn tc_check_device_refusal(req: TcDeviceRequirements) -> u8 {
    if !vk_version_at_least(req.api_version, 1, 3, 0) {
        TC_REFUSE_API_VERSION
    } else if req.has_swapchain == 0 {
        TC_REFUSE_SWAPCHAIN
    } else if req.has_vk13_core == 0 {
        TC_REFUSE_VK13_FEATURES
    } else if req.has_draw_parameters == 0 {
        TC_REFUSE_DRAW_PARAMETERS
    } else if req.has_draw_indirect_count == 0 {
        TC_REFUSE_DRAW_INDIRECT_COUNT
    } else if req.has_timeline_semaphore == 0 {
        TC_REFUSE_TIMELINE_SEMAPHORE
    } else if req.has_shader_output_layer == 0 {
        TC_REFUSE_SHADER_OUTPUT_LAYER
    } else if req.has_descriptor_indexing == 0 {
        TC_REFUSE_DESCRIPTOR_INDEXING
    } else if req.has_multi_draw_indirect == 0 {
        TC_REFUSE_MULTI_DRAW_INDIRECT
    } else if req.has_draw_indirect_first_instance == 0 {
        TC_REFUSE_DRAW_INDIRECT_FIRST_INSTANCE
    } else if req.has_texture_compression_bc == 0 {
        TC_REFUSE_TEXTURE_COMPRESSION_BC
    } else if req.has_image_cube_array == 0 {
        TC_REFUSE_IMAGE_CUBE_ARRAY
    } else if req.has_independent_blend == 0 {
        TC_REFUSE_INDEPENDENT_BLEND
    } else if req.has_robust_buffer_access == 0 {
        TC_REFUSE_ROBUST_BUFFER_ACCESS
    } else if req.has_geometry_shader == 0 {
        TC_REFUSE_GEOMETRY_SHADER
    } else if req.has_graphics_compute_queue == 0 {
        TC_REFUSE_QUEUE_FAMILY
    } else if req.max_push_constants_size < 128 {
        TC_REFUSE_PUSH_LIMIT
    } else if req.max_bindless_samplers == 0 {
        TC_REFUSE_BINDLESS_LIMIT
    } else {
        TC_REFUSE_NONE
    }
}

/// True iff `vk_result` is one of the host no-usable-driver results (`VulkanToolchain.SelfCheck`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            vk_result == VK_ERROR_INCOMPATIBLE_DRIVER
            || vk_result == VK_ERROR_INITIALIZATION_FAILED
            || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY
            || vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY
        ),
))]
pub const fn tc_is_no_usable_driver_result(vk_result: i32) -> bool {
    vk_result == VK_ERROR_INCOMPATIBLE_DRIVER
        || vk_result == VK_ERROR_INITIALIZATION_FAILED
        || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY
        || vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY
}

/// True when `src` contains a preprocessor `#include` directive outside GLSL line/block comments
/// (`VulkanToolchain.HasUnresolvedInclude`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        src@.len() < 8 ==> !r,
))]
pub fn tc_has_unresolved_include(src: &[u8]) -> bool {
    let len = src.len();
    if len < 8 {
        return false;
    }
    let mut at_line_start = true;
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == src@.len(),
            ]);
            verus_builtin::decreases(len - i);
        });
        let c = src[i];
        if c == b'/' && i + 1 < len && src[i + 1] == b'/' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while i < len && src[i] != b'\n' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([start_i + 2 <= i <= len, len == src@.len()]);
                    verus_builtin::decreases(len - i);
                });
                i += 1;
            }
            continue;
        }
        if c == b'/' && len - i >= 2 && src[i + 1] == b'*' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while len - i >= 2 && !(src[i] == b'*' && src[i + 1] == b'/') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([start_i + 2 <= i <= len, len == src@.len()]);
                    verus_builtin::decreases(len - i);
                });
                if src[i] == b'\n' {
                    at_line_start = true;
                }
                i += 1;
            }
            i = if len - i >= 2 { i + 2 } else { len };
            continue;
        }
        if c == b'\n' {
            at_line_start = true;
            i += 1;
            continue;
        }
        if is_horiz_ws(c) {
            i += 1;
            continue;
        }
        if c == b'\\' && i + 1 < len {
            if src[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if src[i + 1] == b'\r' && i + 2 < len && src[i + 2] == b'\n' {
                i += 3;
                continue;
            }
        }
        if at_line_start && c == b'#' {
            let mut j = i + 1;
            while j < len {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([i < j <= len, len == src@.len()]);
                    verus_builtin::decreases(len - j);
                });
                let d = src[j];
                if is_horiz_ws(d) {
                    j += 1;
                    continue;
                }
                if d == b'\\' && j + 1 < len {
                    if src[j + 1] == b'\n' {
                        j += 2;
                        continue;
                    }
                    if src[j + 1] == b'\r' && j + 2 < len && src[j + 2] == b'\n' {
                        j += 3;
                        continue;
                    }
                }
                if d == b'/' && len - j >= 2 && src[j + 1] == b'*' {
                    #[cfg(verus_keep_ghost)]
                    let start_j = j;
                    j += 2;
                    while len - j >= 2 && !(src[j] == b'*' && src[j + 1] == b'/') {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([i < start_j, start_j + 2 <= j <= len, len == src@.len()]);
                            verus_builtin::decreases(len - j);
                        });
                        j += 1;
                    }
                    j = if len - j >= 2 { j + 2 } else { len };
                    continue;
                }
                break;
            }
            if len - j >= 7
                && src[j] == b'i'
                && src[j + 1] == b'n'
                && src[j + 2] == b'c'
                && src[j + 3] == b'l'
                && src[j + 4] == b'u'
                && src[j + 5] == b'd'
                && src[j + 6] == b'e'
            {
                let after = j + 7;
                if after == len || !is_ident_cont(src[after]) {
                    return true;
                }
            }
            at_line_start = false;
            i += 1;
            continue;
        }
        at_line_start = false;
        i += 1;
    }
    false
}

/// Replace every non-ASCII byte (`>= 0x80`) with an ASCII space (`0x20`) in place.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(buf)@.len() == old(buf)@.len(),
        forall|k: int| 0 <= k < final(buf)@.len() ==> final(buf)@[k] < 128,
        forall|k: int| 0 <= k < final(buf)@.len() ==> (old(buf)@[k] < 128 ==> final(buf)@[k] == old(buf)@[k]),
))]
pub fn tc_sanitize_ascii_in_place(buf: &mut [u8]) {
    let n = buf.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == buf@.len(),
                buf@.len() == old(buf)@.len(),
                forall|k: int| 0 <= k < i as int ==> buf@[k] < 128,
                forall|k: int| 0 <= k < i as int ==> (old(buf)@[k] < 128 ==> buf@[k] == old(buf)@[k]),
                forall|k: int| i as int <= k < n as int ==> buf@[k] == old(buf)@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if buf[i] >= 128 {
            buf[i] = b' ';
        }
        i += 1;
    }
}

/// Worker thread count for `VulkanToolchain.PrecompileBatch`, clamped to `[1, 12]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r <= TC_MAX_PRECOMPILE_WORKERS,
))]
pub const fn tc_precompile_workers(misses: usize, cpu_count: usize) -> usize {
    let m = if misses < cpu_count { misses } else { cpu_count };
    if m < 1 {
        1
    } else if m > TC_MAX_PRECOMPILE_WORKERS {
        TC_MAX_PRECOMPILE_WORKERS
    } else {
        m
    }
}

/// Validate a SPIR-V 1.6 module header (`>= 20` bytes, 4-byte aligned, magic, version 1.6, id bound > 0).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (bytes@.len() >= 20 && bytes@.len() % 4 == 0),
))]
pub fn tc_spirv_header_valid(bytes: &[u8]) -> bool {
    let n = bytes.len();
    if n < 20 || n % 4 != 0 {
        return false;
    }
    let magic: u32 = (bytes[0] as u32)
        | ((bytes[1] as u32) << 8)
        | ((bytes[2] as u32) << 16)
        | ((bytes[3] as u32) << 24);
    let version: u32 = (bytes[4] as u32)
        | ((bytes[5] as u32) << 8)
        | ((bytes[6] as u32) << 16)
        | ((bytes[7] as u32) << 24);
    let id_bound: u32 = (bytes[12] as u32)
        | ((bytes[13] as u32) << 8)
        | ((bytes[14] as u32) << 16)
        | ((bytes[15] as u32) << 24);
    magic == SPIRV_MAGIC && version == SPIRV_VERSION_1_6 && id_bound > 0
}

/// Write the 8-byte little-endian `(cache_version, shader_kind)` header for `VulkanToolchain.CacheKey`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        final(out8)@.len() == old(out8)@.len(),
        r <==> old(out8)@.len() >= 8,
))]
pub fn tc_cache_key_header(cache_version: u32, shader_kind: u32, out8: &mut [u8]) -> bool {
    if out8.len() < 8 {
        return false;
    }
    out8[0] = (cache_version & 0xFF) as u8;
    out8[1] = ((cache_version >> 8) & 0xFF) as u8;
    out8[2] = ((cache_version >> 16) & 0xFF) as u8;
    out8[3] = ((cache_version >> 24) & 0xFF) as u8;
    out8[4] = (shader_kind & 0xFF) as u8;
    out8[5] = ((shader_kind >> 8) & 0xFF) as u8;
    out8[6] = ((shader_kind >> 16) & 0xFF) as u8;
    out8[7] = ((shader_kind >> 24) & 0xFF) as u8;
    true
}

// ===========================================================================
// 5. VkGlsl — Full GL 4.6 -> Vulkan 1.3 GLSL Translator (external to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
const FIXED_PUSH: [(&str, &str); 8] = [
    ("int", "uDrawBase"),
    ("float", "uAlphaCut"),
    ("int", "uSsaoOn"),
    ("float", "uAoDirect"),
    ("int", "uDecal"),
    ("int", "uSolid"),
    ("int", "uOitGob"),
    ("float", "uPull"),
];

#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_UNIFORM: &str = "uViz";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_MEMBER: &str = "cxVizLive";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_ON: &str = "cxVizOn";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const LAYOUT_MACRO: &str = "CX_ENGBLK";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const GL_FRAG_Z: &str = "cxGlFragZ";

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushTailMember<'a> {
    pub glsl_type: &'a str,
    pub name: &'a str,
    pub at: i32,
    pub fill_kind: u8,
    pub fill_name: &'a str,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlslLooseOut {
    pub ty: String,
    pub name: String,
    pub array: String,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlslOpaqueOut {
    pub name: String,
    pub ty: String,
    pub set: u32,
    pub binding: u32,
    pub kind: u8,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GlslProgramOut {
    pub vs: String,
    pub fs: String,
    pub cs: String,
    pub ts: String,
    pub ms: String,
    pub loose: Vec<GlslLooseOut>,
    pub opaques: Vec<GlslOpaqueOut>,
    pub initializers: Vec<String>,
    pub error: Option<String>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct Stmt {
    start: usize,
    end: usize,
    masked: String,
    term: u8,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct Decl {
    layout_inner: String,
    has_layout: bool,
    quals: String,
    storage: String,
    ty: String,
    names: Vec<(String, String, Option<String>)>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn spelling(name: &str) -> &str {
    if name == VIZ_UNIFORM { VIZ_MEMBER } else { name }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn tail_error(members: &[PushTailMember<'_>], tail_bytes: i32) -> Option<String> {
    for (i, m) in members.iter().enumerate() {
        let valid_type = matches!(m.glsl_type, "int" | "uint" | "float" | "bool");
        if !valid_type {
            return Some(format!(
                "push member {} is {}; the block carries scalars only",
                m.name, m.glsl_type
            ));
        }
        let fill_ok = match m.glsl_type {
            "int" => m.fill_kind == PUSH_FILL_INT,
            "uint" => m.fill_kind == PUSH_FILL_UINT,
            "float" => m.fill_kind == PUSH_FILL_FLOAT,
            "bool" => m.fill_kind == PUSH_FILL_INT || m.fill_kind == PUSH_FILL_UINT,
            _ => false,
        };
        if !fill_ok {
            return Some(format!(
                "push member {} is {} in the block and {} in the struct that stages it",
                m.name, m.glsl_type, m.fill_name
            ));
        }
        if FIXED_PUSH.iter().any(|&(_, n)| n == m.name) {
            return Some(format!(
                "push member {} is already one of the fixed per-batch values",
                m.name
            ));
        }
        for prev in &members[..i] {
            if prev.name == m.name {
                return Some(format!("push member {} is declared twice in the tail", m.name));
            }
        }
        let expected_at = (i as i32).saturating_mul(GLSL_PUSH_WORD);
        if m.at != expected_at {
            return Some(format!(
                "push member {} is member {} of the tail, at {}, and its field stages {}",
                m.name, i, expected_at, m.at
            ));
        }
    }
    let tail_sz = (members.len() as i64) * (GLSL_PUSH_WORD as i64);
    if !members.is_empty() && (tail_bytes as i64) != tail_sz {
        return Some(format!(
            "the push tail's {} members are {} bytes, the struct staging them {}",
            members.len(),
            tail_sz,
            tail_bytes
        ));
    }
    let total = (GLSL_PUSH_TAIL_AT as i64) + tail_sz;
    if !bounds_inside_i64(GLSL_PUSH_TAIL_AT as i64, tail_sz, GLSL_PUSH_MAX_BYTES as i64) {
        return Some(format!(
            "the push block would be {} bytes, past the {} the pipeline layout declares",
            total, GLSL_PUSH_MAX_BYTES
        ));
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_bindless_ext(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let line_start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        let line_end = if i < bytes.len() { i + 1 } else { i };
        let line = &bytes[line_start..line_end];

        let mut p = 0usize;
        while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
            p += 1;
        }
        let mut is_ext = false;
        if line[p..].starts_with(b"#extension") {
            p += 10;
            let ws_start = p;
            while p < line.len() && is_horiz_ws(line[p]) {
                p += 1;
            }
            if p > ws_start && line[p..].starts_with(b"GL_ARB_bindless_texture") {
                let after = p + 23;
                if after == line.len() || !is_ident_cont(line[after]) {
                    is_ext = true;
                }
            }
        }
        if !is_ext {
            out.push_str(&src[line_start..line_end]);
        }
        i = line_end;
    }
    out
}

/// Rewrite every `sampler2D(handle)` construction into a nonuniform bindless array access and
/// strip `#extension GL_ARB_bindless_texture`, matching `VkGlsl.Bindless`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_bindless_rewrite(src: &str) -> Result<(String, bool, Option<String>), String> {
    let mut used = false;
    let s = strip_bindless_ext(src);
    let mask = glsl_mask_comments(s.as_bytes());
    let mut sb = String::with_capacity(s.len() + 256);
    let mut at = 0usize;

    let mut pos = 0usize;
    while pos < mask.len() {
        let prev_ok = pos == 0 || !is_ident_cont(mask[pos - 1]);
        if prev_ok && mask[pos..].starts_with(b"sampler2D") {
            let mut q = pos + 9;
            while q < mask.len() && is_glsl_ws(mask[q]) {
                q += 1;
            }
            if q < mask.len() && mask[q] == b'(' {
                let open = q;
                let Some(close) = glsl_find_close_delim(&mask, open, b'(', b')') else {
                    return Err(format!("an unclosed sampler2D( construction at {}", pos));
                };
                sb.push_str(&s[at..pos]);
                sb.push_str("cxTex2D[nonuniformEXT(cxTex2DAt((");
                sb.push_str(&s[open + 1..close]);
                sb.push_str(").x))]");
                at = close + 1;
                pos = at;
                used = true;
                continue;
            }
        }
        pos += 1;
    }
    sb.push_str(&s[at..]);

    let mask_o = glsl_mask_comments(sb.as_bytes());
    let mut err: Option<String> = None;
    let mut k = 0usize;
    while k < mask_o.len() {
        let prev_ok = k == 0 || !is_ident_cont(mask_o[k - 1]);
        if prev_ok {
            let base = if (mask_o[k] == b'i' || mask_o[k] == b'u') && k + 1 < mask_o.len() {
                k + 1
            } else {
                k
            };
            if mask_o[base..].starts_with(b"sampler") {
                let after_s = base + 7;
                let mut w_end = after_s;
                while w_end < mask_o.len() && is_ident_cont(mask_o[w_end]) {
                    w_end += 1;
                }
                if w_end > after_s {
                    let mut q = w_end;
                    while q < mask_o.len() && is_glsl_ws(mask_o[q]) {
                        q += 1;
                    }
                    if q < mask_o.len() && mask_o[q] == b'(' {
                        let raw_name = &sb[k..=q];
                        let trimmed = raw_name.trim_end_matches(|c| c == '(' || c == ' ');
                        err = Some(format!(
                            "a bindless construction of {}: set {} holds 2D samplers only",
                            trimmed, VK_BINDLESS_SET
                        ));
                        break;
                    }
                }
            }
        }
        k += 1;
    }

    Ok((sb, used, err))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_word(src: &str, needle: &str, repl: &str) -> String {
    let b = src.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || b.len() < nb.len() {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut last = 0usize;
    let mut i = 0usize;
    while i + nb.len() <= b.len() {
        let prev_ok = i == 0 || !is_ident_cont(b[i - 1]);
        let next_pos = i + nb.len();
        let next_ok = next_pos == b.len() || !is_ident_cont(b[next_pos]);
        if prev_ok && next_ok && &b[i..next_pos] == nb {
            out.push_str(&src[last..i]);
            out.push_str(repl);
            last = next_pos;
            i = next_pos;
        } else {
            i += 1;
        }
    }
    out.push_str(&src[last..]);
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn builtins_rewrite(src: &str) -> (String, bool) {
    let s = replace_word(src, "gl_DrawID", "gl_DrawIDARB");
    let s = replace_word(&s, "gl_BaseInstance", "gl_BaseInstanceARB");
    let s = replace_word(&s, "gl_BaseVertex", "gl_BaseVertexARB");
    let s = replace_word(&s, "gl_InstanceID", "(gl_InstanceIndex - gl_BaseInstanceARB)");
    let s = replace_word(&s, "gl_VertexID", "gl_VertexIndex");
    let draw_params = s.contains("gl_DrawIDARB")
        || s.contains("gl_BaseInstanceARB")
        || s.contains("gl_BaseVertexARB");
    (s, draw_params)
}

/// Resolve a decimal literal, `#define NAME N`, or `const u?int NAME = N` inside `src`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_resolve_int(expr: &str, src: &str) -> Option<i32> {
    let e = expr.trim().trim_end_matches(|c| c == 'u' || c == 'U');
    if let Ok(v) = e.parse::<i32>() {
        return Some(v);
    }
    let eb = e.as_bytes();
    if eb.is_empty() || !eb.iter().all(|&b| is_ident_cont(b)) {
        return None;
    }
    let sb = src.as_bytes();
    let n = sb.len();
    let mut i = 0usize;
    while i < n {
        // Pattern 1: `#define\s+<e>\s+(\d+)u?\b`
        if sb[i] == b'#' && sb[i..].starts_with(b"#define") {
            let mut p = i + 7;
            let ws1 = p;
            while p < n && is_glsl_ws(sb[p]) {
                p += 1;
            }
            if p > ws1 && sb[p..].starts_with(eb) {
                p += eb.len();
                let ws2 = p;
                while p < n && is_glsl_ws(sb[p]) {
                    p += 1;
                }
                if p > ws2 {
                    let d_start = p;
                    while p < n && is_ascii_digit(sb[p]) {
                        p += 1;
                    }
                    if p > d_start {
                        let d_end = p;
                        if p < n && sb[p] == b'u' {
                            p += 1;
                        }
                        if p == n || !is_ident_cont(sb[p]) {
                            return src[d_start..d_end].parse::<i32>().ok();
                        }
                    }
                }
            }
        }
        // Pattern 2: `const\s+u?int\s+<e>\s*=\s*(\d+)u?\s*[;,]`
        if sb[i] == b'c' && sb[i..].starts_with(b"const") {
            let mut p = i + 5;
            let ws1 = p;
            while p < n && is_glsl_ws(sb[p]) {
                p += 1;
            }
            if p > ws1 {
                if p < n && sb[p] == b'u' {
                    p += 1;
                }
                if sb[p..].starts_with(b"int") {
                    p += 3;
                    let ws2 = p;
                    while p < n && is_glsl_ws(sb[p]) {
                        p += 1;
                    }
                    if p > ws2 && sb[p..].starts_with(eb) {
                        p += eb.len();
                        while p < n && is_glsl_ws(sb[p]) {
                            p += 1;
                        }
                        if p < n && sb[p] == b'=' {
                            p += 1;
                            while p < n && is_glsl_ws(sb[p]) {
                                p += 1;
                            }
                            let d_start = p;
                            while p < n && is_ascii_digit(sb[p]) {
                                p += 1;
                            }
                            if p > d_start {
                                let d_end = p;
                                if p < n && sb[p] == b'u' {
                                    p += 1;
                                }
                                while p < n && is_glsl_ws(sb[p]) {
                                    p += 1;
                                }
                                if p < n && (sb[p] == b';' || sb[p] == b',') {
                                    return src[d_start..d_end].parse::<i32>().ok();
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn statements(src: &str) -> Vec<Stmt> {
    let mask_bytes = glsl_mask_comments(src.as_bytes());
    let m = mask_bytes.as_slice();
    let n = m.len();
    let mut list = Vec::new();
    let mut brace: i32 = 0;
    let mut paren: i32 = 0;
    let mut i = 0usize;

    while i < n {
        let mut eol = i;
        while eol < n && m[eol] != b'\n' {
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(m[ts]) {
            ts += 1;
        }
        if ts < eol && m[ts] == b'#' {
            i = if eol < n { eol + 1 } else { n };
            continue;
        }
        if brace == 0 && paren == 0 && range_starts_decl(m, ts, eol) {
            let mut term = i;
            while term < n && m[term] != b';' && m[term] != b'{' {
                term += 1;
            }
            if term < n && term > 0 {
                let masked_str = core::str::from_utf8(&m[i..term]).unwrap_or("").to_string();
                let ch = m[term];
                list.push(Stmt {
                    start: i,
                    end: term + 1,
                    masked: masked_str,
                    term: ch,
                });
                if ch == b'{' {
                    if let Some(close) = glsl_find_close_delim(m, term, b'{', b'}') {
                        let mut semi = close;
                        while semi < n && m[semi] != b';' {
                            semi += 1;
                        }
                        if semi < n && semi > 0 {
                            let mut nl = semi;
                            while nl < n && m[nl] != b'\n' {
                                nl += 1;
                            }
                            i = if nl < n { nl + 1 } else { n };
                            continue;
                        }
                    }
                } else if eol < n && term > eol {
                    let mut nl = term;
                    while nl < n && m[nl] != b'\n' {
                        nl += 1;
                    }
                    i = if nl < n { nl + 1 } else { n };
                    continue;
                }
            }
        }
        for &c in &m[i..eol] {
            match c {
                b'{' => brace += 1,
                b'}' => brace -= 1,
                b'(' => paren += 1,
                b')' => paren -= 1,
                _ => {}
            }
        }
        i = if eol < n { eol + 1 } else { n };
    }
    list
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn split_top(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut from = 0usize;
    let b = s.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            parts.push(&s[from..i]);
            from = i + 1;
        }
    }
    parts.push(&s[from..]);
    parts
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_decl(st: &Stmt) -> Option<Decl> {
    let s = st.masked.as_str();
    let b = s.as_bytes();
    let n = b.len();
    let mut p = 0usize;
    while p < n && is_glsl_ws(b[p]) {
        p += 1;
    }

    let mut has_layout = false;
    let mut lq = "";
    if b[p..].starts_with(b"layout") {
        let mut q = p + 6;
        while q < n && is_glsl_ws(b[q]) {
            q += 1;
        }
        if q < n && b[q] == b'(' {
            let mut r = q + 1;
            while r < n && b[r] != b'(' && b[r] != b')' {
                r += 1;
            }
            if r < n && b[r] == b')' {
                has_layout = true;
                lq = s[q + 1..r].trim();
                p = r + 1;
                while p < n && is_glsl_ws(b[p]) {
                    p += 1;
                }
            } else {
                return None;
            }
        }
    }

    let q_start = p;
    while p < n {
        let w_end = glsl_lex_ident(b, p);
        if w_end <= p || w_end >= n || !is_glsl_ws(b[w_end]) {
            break;
        }
        if !is_decl_lead_qual(b, p, w_end) {
            break;
        }
        p = w_end;
        while p < n && is_glsl_ws(b[p]) {
            p += 1;
        }
    }
    let mut quals = s[q_start..p].to_string();

    let st_end = glsl_lex_ident(b, p);
    if st_end <= p {
        return None;
    }
    let storage = &s[p..st_end];
    if !matches!(storage, "uniform" | "in" | "out" | "buffer") {
        return None;
    }
    let mut rest = &s[st_end..];
    loop {
        let rb = rest.as_bytes();
        let mut k = 0usize;
        while k < rb.len() && is_glsl_ws(rb[k]) {
            k += 1;
        }
        let w_end = glsl_lex_ident(rb, k);
        if w_end <= k || w_end >= rb.len() || !is_glsl_ws(rb[w_end]) {
            break;
        }
        if !is_decl_lead_qual(rb, k, w_end) {
            break;
        }
        quals.push_str(&rest[k..w_end]);
        quals.push(' ');
        let mut after = w_end;
        while after < rb.len() && is_glsl_ws(rb[after]) {
            after += 1;
        }
        rest = &rest[after..];
    }
    let rest = rest.trim();

    if st.term == b'{' {
        if rest.is_empty() {
            return None;
        }
        return Some(Decl {
            layout_inner: lq.to_string(),
            has_layout,
            quals,
            storage: storage.to_string(),
            ty: rest.to_string(),
            names: Vec::new(),
        });
    }
    if rest.is_empty() {
        return Some(Decl {
            layout_inner: lq.to_string(),
            has_layout,
            quals,
            storage: storage.to_string(),
            ty: String::new(),
            names: Vec::new(),
        });
    }

    let rb = rest.as_bytes();
    let mut sp = 0usize;
    while sp < rb.len() && is_ident_cont(rb[sp]) {
        sp += 1;
    }
    let ty = &rest[..sp];
    if ty.is_empty() {
        return None;
    }

    let mut names = Vec::new();
    for part in split_top(&rest[sp..]) {
        let pb = part.as_bytes();
        let mut k = 0usize;
        while k < pb.len() && is_glsl_ws(pb[k]) {
            k += 1;
        }
        let n_start = k;
        while k < pb.len() && is_ident_cont(pb[k]) {
            k += 1;
        }
        if k <= n_start {
            return None;
        }
        let name = part[n_start..k].to_string();
        while k < pb.len() && is_glsl_ws(pb[k]) {
            k += 1;
        }
        let mut arr = String::new();
        if k < pb.len() && pb[k] == b'[' {
            let a_start = k;
            k += 1;
            while k < pb.len() && pb[k] != b']' {
                k += 1;
            }
            if k >= pb.len() {
                return None;
            }
            for ch in part[a_start..=k].chars() {
                if ch != ' ' {
                    arr.push(ch);
                }
            }
            k += 1;
            while k < pb.len() && is_glsl_ws(pb[k]) {
                k += 1;
            }
        }
        let mut init: Option<String> = None;
        if k < pb.len() {
            if pb[k] == b'=' {
                k += 1;
                while k < pb.len() && is_glsl_ws(pb[k]) {
                    k += 1;
                }
                if k >= pb.len() {
                    return None;
                }
                init = Some(part[k..].to_string());
            } else {
                return None;
            }
        }
        names.push((name, arr, init));
    }

    if names.is_empty() {
        return None;
    }
    Some(Decl {
        layout_inner: lq.to_string(),
        has_layout,
        quals,
        storage: storage.to_string(),
        ty: ty.to_string(),
        names,
    })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn extract_layout_qual_word<'a>(layout_inner: &'a str, key: &str) -> Option<&'a str> {
    let b = layout_inner.as_bytes();
    let kb = key.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i + kb.len() <= n {
        let prev_ok = i == 0 || !is_ident_cont(b[i - 1]);
        let next_pos = i + kb.len();
        let next_ok = next_pos == n || !is_ident_cont(b[next_pos]);
        if prev_ok && next_ok && &b[i..next_pos] == kb {
            let mut j = next_pos;
            while j < n && is_glsl_ws(b[j]) {
                j += 1;
            }
            if j < n && b[j] == b'=' {
                j += 1;
                while j < n && is_glsl_ws(b[j]) {
                    j += 1;
                }
                let vs = j;
                while j < n && is_ident_cont(b[j]) {
                    j += 1;
                }
                if j > vs {
                    return Some(&layout_inner[vs..j]);
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn push_type_of<'a>(tail: &'a [PushTailMember<'a>], name: &str) -> Option<&'a str> {
    for &(t, n) in &FIXED_PUSH {
        if n == name {
            return Some(t);
        }
    }
    for m in tail {
        if m.name == name {
            return Some(m.glsl_type);
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn add_opaque(r: &mut GlslProgramOut, o: GlslOpaqueOut) {
    if !r.opaques.contains(&o) {
        r.opaques.push(o);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn gather(
    stmts: &[Stmt],
    both: &str,
    tail: &[PushTailMember<'_>],
    r: &mut GlslProgramOut,
    idx: &mut BTreeMap<String, usize>,
) -> Result<(), String> {
    for st in stmts {
        if st.term != b';' {
            continue;
        }
        let Some(d) = parse_decl(st) else {
            continue;
        };
        if d.storage != "uniform" || !glsl_is_loose_type(d.ty.as_bytes()) {
            continue;
        }
        for (name, arr, init) in d.names {
            let a = if arr.is_empty() {
                String::new()
            } else {
                let inner = &arr[1..arr.len() - 1];
                let Some(v) = glsl_resolve_int(inner, both) else {
                    return Err(format!(
                        "loose uniform {}{}: the size does not resolve to a literal",
                        name, arr
                    ));
                };
                format!("[{}]", v)
            };
            if let Some(init_text) = init {
                r.initializers.push(format!("{} = {}", name, init_text.trim()));
            }
            if let Some(pt) = push_type_of(tail, &name) {
                if pt != d.ty || !a.is_empty() {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "{} is {}{}, the push block's is {}",
                            name, d.ty, a, pt
                        ));
                    }
                }
                continue;
            }
            if let Some(&i) = idx.get(&name) {
                if r.loose[i].ty != d.ty || r.loose[i].array != a {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "loose uniform {} is declared as both {}{} and {}{}",
                            name, r.loose[i].ty, r.loose[i].array, d.ty, a
                        ));
                    }
                }
                continue;
            }
            if !glsl_is_builtin_type(d.ty.as_bytes()) {
                if r.error.is_none() {
                    r.error = Some(format!(
                        "loose uniform {} is of type {}, which a block cannot carry ahead of its declaration",
                        name, d.ty
                    ));
                }
            }
            idx.insert(name.clone(), r.loose.len());
            r.loose.push(GlslLooseOut {
                ty: d.ty.clone(),
                name,
                array: a,
            });
        }
    }
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_viz(r: &GlslProgramOut, tail: &[PushTailMember<'_>]) -> bool {
    r.loose.iter().any(|l| l.name == VIZ_UNIFORM) || tail.iter().any(|m| m.name == VIZ_UNIFORM)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn viz_decl(r: &GlslProgramOut, tail: &[PushTailMember<'_>]) -> String {
    if has_viz(r, tail) {
        format!(
            "layout(constant_id = {}) const bool {} = false;\n#define {} ({} ? {} : 0)\n",
            GLSL_VIZ_ON_CONST, VIZ_ON, VIZ_UNIFORM, VIZ_ON, VIZ_MEMBER
        )
    } else {
        String::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn shared_decls(bindless: bool, tail: &[PushTailMember<'_>], r: &mut GlslProgramOut) -> String {
    let mut sb = String::from("// VkGlsl: declarations shared by both stages\n");
    if bindless {
        sb.push_str(&format!(
            "layout(set = {}, binding = 0) uniform sampler2D cxTex2D[];\n",
            VK_BINDLESS_SET
        ));
        sb.push_str(&format!(
            "layout(constant_id = {}) const uint cxBindlessCap = 1u;\n",
            GLSL_BINDLESS_CAP_CONST
        ));
        sb.push_str("uint cxTex2DAt(uint i) { return i < cxBindlessCap ? i : 0u; }\n");
    }
    sb.push_str("layout(push_constant) uniform CxBatch {");
    for &(t, n) in &FIXED_PUSH {
        sb.push(' ');
        sb.push_str(t);
        sb.push(' ');
        sb.push_str(n);
        sb.push(';');
    }
    for m in tail {
        sb.push(' ');
        sb.push_str(m.glsl_type);
        sb.push(' ');
        sb.push_str(spelling(m.name));
        sb.push(';');
    }
    sb.push_str(" };\n");
    if !r.loose.is_empty() {
        add_opaque(
            r,
            GlslOpaqueOut {
                name: String::from("CxLoose"),
                ty: String::from("CxLoose"),
                set: 0,
                binding: GLSL_LOOSE_BINDING,
                kind: BIND_UNIFORM_BLOCK,
            },
        );
        sb.push_str(&format!(
            "layout(std140, binding = {}) uniform CxLoose {{\n",
            GLSL_LOOSE_BINDING
        ));
        for l in &r.loose {
            sb.push_str("    ");
            sb.push_str(&l.ty);
            sb.push(' ');
            sb.push_str(spelling(&l.name));
            sb.push_str(&l.array);
            sb.push_str(";\n");
        }
        sb.push_str("};\n");
    }
    sb.push_str(&viz_decl(r, tail));
    sb
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn slots_for(ty: &str, arr: &str, src: &str) -> Result<i32, String> {
    let tb = ty.as_bytes();
    let cols: i32 = if ty.starts_with("mat") && tb.len() >= 4 && is_ascii_digit(tb[3]) {
        (tb[3] - b'0') as i32
    } else if ty.starts_with("dmat") && tb.len() >= 5 && is_ascii_digit(tb[4]) {
        (tb[4] - b'0') as i32
    } else {
        1
    };
    let n: i32 = if arr.is_empty() {
        1
    } else {
        glsl_resolve_int(&arr[1..arr.len() - 1], src).unwrap_or(1)
    };
    if n < 1 || n > GLSL_MAX_LOCATIONS {
        return Err(format!(
            "an array of {} varyings: a stage may use {} locations",
            n, GLSL_MAX_LOCATIONS
        ));
    }
    Ok(cols * n)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn taken_any(used: &BTreeSet<i32>, at: i32, n: i32) -> bool {
    for k in 0..n {
        if used.contains(&(at + k)) {
            return true;
        }
    }
    false
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn after_version(src: &str, lines: &str) -> String {
    if lines.is_empty() {
        return src.to_string();
    }
    if let Some(v) = src.find("#version") {
        if let Some(rel_e) = src[v..].find('\n') {
            let split = v + rel_e + 1;
            let mut out = String::with_capacity(src.len() + lines.len());
            out.push_str(&src[..split]);
            out.push_str(lines);
            out.push_str(&src[split..]);
            return out;
        }
    }
    let mut out = String::with_capacity(src.len() + lines.len());
    out.push_str(lines);
    out.push_str(src);
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_viz_redefines(src: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        let line_start = i;
        let mut p = i;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if b[p..].starts_with(b"#define") {
            p += 7;
            let ws = p;
            while p < n && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            if p > ws && b[p..].starts_with(VIZ_UNIFORM.as_bytes()) {
                let after = p + VIZ_UNIFORM.len();
                if after == n || !is_ident_cont(b[after]) {
                    hits.push(line_start);
                }
            }
        }
        while i < n && b[i] != b'\n' {
            i += 1;
        }
        if i < n {
            i += 1;
        }
    }
    hits
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
fn emit_stage(
    src: &str,
    stmts: &[Stmt],
    vertex: bool,
    bindless: bool,
    draw_params: bool,
    scalar_blocks: bool,
    units: &BTreeMap<String, u32>,
    tail: &[PushTailMember<'_>],
    out_loc: &mut BTreeMap<String, i32>,
    r: &mut GlslProgramOut,
) -> Result<String, String> {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut reserved: BTreeSet<i32> = BTreeSet::new();
    let mut pending: Vec<(Stmt, Decl)> = Vec::new();

    for st in stmts {
        let Some(d) = parse_decl(st) else {
            continue;
        };
        if st.term == b'{' {
            if d.storage == "uniform" || d.storage == "buffer" {
                let name = d.ty.clone();
                let b_val = extract_layout_qual_word(&d.layout_inner, "binding")
                    .and_then(|w| w.parse::<u32>().ok());
                let Some(b) = b_val else {
                    if r.error.is_none() {
                        r.error = Some(format!("block {} has no literal binding", name));
                    }
                    continue;
                };
                let set = extract_layout_qual_word(&d.layout_inner, "set")
                    .and_then(|w| w.parse::<u32>().ok())
                    .unwrap_or(0);
                let kind = if d.storage == "buffer" {
                    BIND_STORAGE_BLOCK
                } else {
                    BIND_UNIFORM_BLOCK
                };
                add_opaque(
                    r,
                    GlslOpaqueOut {
                        name: name.clone(),
                        ty: name,
                        set,
                        binding: b,
                        kind,
                    },
                );
            }
            continue;
        }
        if d.storage == "uniform" && glsl_is_loose_type(d.ty.as_bytes()) {
            edits.push((st.start, st.end, String::new()));
        } else if d.storage == "uniform" {
            let kind = glsl_opaque_bind_kind(d.ty.as_bytes());
            let bm = extract_layout_qual_word(&d.layout_inner, "binding");
            let set = extract_layout_qual_word(&d.layout_inner, "set")
                .and_then(|w| w.parse::<u32>().ok())
                .unwrap_or(0);
            let mut sb = String::new();
            let mut failed = false;
            for (name, arr, _) in &d.names {
                let (b, inner): (u32, String) = if let Some(b_word) = bm {
                    let Ok(bv) = b_word.parse::<u32>() else {
                        if r.error.is_none() {
                            r.error = Some(format!("{}'s binding {} is not a literal", name, b_word));
                        }
                        failed = true;
                        break;
                    };
                    (bv, d.layout_inner.clone())
                } else {
                    let Some(&bv) = units.get(name) else {
                        if r.error.is_none() {
                            r.error = Some(format!(
                                "{} {} has no binding and the unit table does not name it",
                                d.ty, name
                            ));
                        }
                        failed = true;
                        break;
                    };
                    let inn = if d.has_layout {
                        format!("{}, binding = {}", d.layout_inner, bv)
                    } else {
                        format!("binding = {}", bv)
                    };
                    (bv, inn)
                };
                add_opaque(
                    r,
                    GlslOpaqueOut {
                        name: name.clone(),
                        ty: d.ty.clone(),
                        set,
                        binding: b,
                        kind,
                    },
                );
                sb.push_str(&format!(
                    "layout({}) {}uniform {} {}{}; ",
                    inner, d.quals, d.ty, name, arr
                ));
            }
            edits.push((
                st.start,
                st.end,
                if failed {
                    String::new()
                } else {
                    sb.trim_end().to_string()
                },
            ));
        } else if (d.storage == "in" || d.storage == "out")
            && !d.names.is_empty()
            && (!vertex || d.storage == "out")
        {
            if let Some(lm) = extract_layout_qual_word(&d.layout_inner, "location") {
                let at = glsl_resolve_int(lm, src).unwrap_or(0);
                if at < 0 || at > GLSL_MAX_LOCATIONS {
                    return Err(format!(
                        "{} is at location {}, past the {} a stage may use",
                        d.names[0].0, at, GLSL_MAX_LOCATIONS
                    ));
                }
                let one_slots = slots_for(&d.ty, &d.names[0].1, src)?;
                let span = (one_slots as i64) * (d.names.len() as i64);
                if span > GLSL_MAX_LOCATIONS as i64 {
                    return Err(format!(
                        "{} and its row take {} locations, past the {} a stage may use",
                        d.names[0].0, span, GLSL_MAX_LOCATIONS
                    ));
                }
                for k in 0..(span as i32) {
                    reserved.insert(at + k);
                }
                if vertex {
                    for (name, _, _) in &d.names {
                        out_loc.insert(name.clone(), at);
                    }
                }
            } else {
                pending.push((st.clone(), d));
            }
        }
    }

    let mut next: i32 = 0;
    let mut unlocated_outs: i32 = 0;
    let mut taken_in: BTreeSet<i32> = reserved.clone();
    if !vertex && !out_loc.is_empty() {
        for &vl in out_loc.values() {
            taken_in.insert(vl);
        }
        for (_, d) in &pending {
            if d.storage != "out" {
                for (name, arr, _) in &d.names {
                    if let Some(&l) = out_loc.get(name) {
                        let n = slots_for(&d.ty, arr, src)?;
                        for k in 0..n {
                            taken_in.insert(l + k);
                        }
                    }
                }
            }
        }
    }
    for (_, d) in &pending {
        if !vertex && d.storage == "out" {
            unlocated_outs += 1;
        }
    }
    for (st, d) in &pending {
        let mut sb = String::new();
        for (name, arr, _) in &d.names {
            let loc: i32;
            if !vertex && d.storage == "out" {
                if unlocated_outs > 1 || reserved.contains(&0) {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "fragment output {} has no location and is not the stage's only output",
                            name
                        ));
                    }
                    return Ok(src.to_string());
                }
                loc = 0;
            } else if !vertex && out_loc.contains_key(name) {
                loc = out_loc[name];
            } else {
                let n = slots_for(&d.ty, arr, src)?;
                let slots_set = if d.storage == "out" {
                    &mut reserved
                } else {
                    &mut taken_in
                };
                while taken_any(slots_set, next, n) {
                    next += 1;
                }
                loc = next;
                for k in 0..n {
                    slots_set.insert(loc + k);
                }
                if vertex {
                    out_loc.insert(name.clone(), loc);
                }
            }
            let lq = if d.has_layout {
                format!("{}, ", d.layout_inner)
            } else {
                String::new()
            };
            sb.push_str(&format!(
                "layout({}location = {}) {}{} {} {}{}; ",
                lq, loc, d.quals, d.storage, d.ty, name, arr
            ));
        }
        edits.push((st.start, st.end, sb.trim_end().to_string()));
    }

    let bs = glsl_body_start(src.as_bytes());
    let shared = shared_decls(bindless, tail, r);
    edits.push((bs, bs, shared));
    if has_viz(r, tail) {
        for idx in find_viz_redefines(src) {
            edits.push((idx, idx, format!("#undef {}\n", VIZ_UNIFORM)));
        }
    }
    edits.sort_by(|a, b| {
        if a.0 != b.0 {
            b.0.cmp(&a.0)
        } else {
            (b.1 - b.0).cmp(&(a.1 - a.0))
        }
    });
    let mut o = src.to_string();
    for (s, e, t) in edits {
        o.replace_range(s..e, &t);
    }

    let mut ext = String::new();
    if bindless {
        ext.push_str("#extension GL_EXT_nonuniform_qualifier : require\n");
    }
    if draw_params {
        ext.push_str("#extension GL_ARB_shader_draw_parameters : require\n");
    }
    if scalar_blocks && src.contains(LAYOUT_MACRO) {
        ext.push_str("#extension GL_EXT_scalar_block_layout : require\n#define ");
        ext.push_str(LAYOUT_MACRO);
        ext.push_str(" scalar\n");
    }
    Ok(after_version(&o, &ext))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_main_decl(masked: &[u8]) -> Option<(usize, usize)> {
    let n = masked.len();
    let mut i = 0usize;
    while i + 4 <= n {
        let prev_ok = i == 0 || !is_ident_cont(masked[i - 1]);
        if prev_ok && &masked[i..i + 4] == b"void" {
            let mut p = i + 4;
            let ws1 = p;
            while p < n && is_glsl_ws(masked[p]) {
                p += 1;
            }
            if p > ws1 && masked[p..].starts_with(b"main") {
                p += 4;
                while p < n && is_glsl_ws(masked[p]) {
                    p += 1;
                }
                if p < n && masked[p] == b'(' {
                    p += 1;
                    while p < n && is_glsl_ws(masked[p]) {
                        p += 1;
                    }
                    if masked[p..].starts_with(b"void")
                        && (p + 4 == n || !is_ident_cont(masked[p + 4]))
                    {
                        p += 4;
                        while p < n && is_glsl_ws(masked[p]) {
                            p += 1;
                        }
                    }
                    if p < n && masked[p] == b')' {
                        return Some((i, p + 1));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn after_main(vs: &str, inner: &str, step: &str, what: &str, r: &mut GlslProgramOut) -> String {
    let mask = glsl_mask_comments(vs.as_bytes());
    let Some((start, end)) = find_main_decl(&mask) else {
        if r.error.is_none() {
            r.error = Some(format!("the vertex stage has no main to follow with {}", what));
        }
        return vs.to_string();
    };
    format!(
        "{}void {}(){}\nvoid main()\n{{\n    {}();\n    {}\n}}\n",
        &vs[..start],
        inner,
        &vs[end..],
        inner,
        step
    )
}

/// Translate a vertex + fragment program from GL 4.6 GLSL to Vulkan 1.3 GLSL (`VkGlsl.Translate`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn glsl_translate_graphics(
    vs: &str,
    fs: &str,
    units: &BTreeMap<String, u32>,
    gl_depth: bool,
    tail: &[PushTailMember<'_>],
    tail_bytes: i32,
    pull: bool,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    if let Some(te) = tail_error(tail, tail_bytes) {
        r.error = Some(te);
        return r;
    }
    let (bv_text, bv, bv_err) = match glsl_bindless_rewrite(vs) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bv_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tv, dv) = builtins_rewrite(&bv_text);

    let fs_depth = fs.replace(
        GL_FRAG_Z,
        if gl_depth { "gl_FragCoord.z" } else { "(1.0 - gl_FragCoord.z)" },
    );
    let (bf_text, bf, bf_err) = match glsl_bindless_rewrite(&fs_depth) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bf_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tf, df) = builtins_rewrite(&bf_text);
    if r.error.is_some() {
        return r;
    }

    let sv = statements(&tv);
    let sf = statements(&tf);
    let both = format!("{}\n{}", tv, tf);
    let mut loose_idx = BTreeMap::new();
    if let Err(e) = gather(&sv, &both, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sf, &both, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }

    let mut out_loc = BTreeMap::new();
    r.vs = match emit_stage(&tv, &sv, true, bv, dv, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.fs = match emit_stage(&tf, &sf, false, bf, df, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if pull && r.error.is_none() {
        let cur = core::mem::take(&mut r.vs);
        r.vs = after_main(&cur, "cxPullMain", "gl_Position.z += uPull;", "the eye pull", &mut r);
    }
    if gl_depth && r.error.is_none() {
        let cur = core::mem::take(&mut r.vs);
        r.vs = after_main(
            &cur,
            "cxGlMain",
            "gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;",
            "the depth remap",
            &mut r,
        );
    }
    r
}

/// Translate a compute stage from GL 4.6 GLSL to Vulkan 1.3 GLSL (`VkGlsl.TranslateCompute`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_translate_compute(
    cs: &str,
    units: &BTreeMap<String, u32>,
    tail: &[PushTailMember<'_>],
    tail_bytes: i32,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    if let Some(te) = tail_error(tail, tail_bytes) {
        r.error = Some(te);
        return r;
    }
    let (b_text, bindless, b_err) = match glsl_bindless_rewrite(cs) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = b_err {
        r.error = Some(e);
        return r;
    }
    let (t, draw_params) = builtins_rewrite(&b_text);
    if r.error.is_some() {
        return r;
    }
    let stmts = statements(&t);
    let mut loose_idx = BTreeMap::new();
    if let Err(e) = gather(&stmts, &t, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }
    if has_viz(&r, tail) {
        r.error = Some(format!(
            "{} in a compute stage: the diagnostic-view selector is a specialization constant the graphics pipelines carry, and a compute pipeline would keep whichever value it was built with",
            VIZ_UNIFORM
        ));
        return r;
    }
    let mut out_loc = BTreeMap::new();
    r.cs = match emit_stage(&t, &stmts, false, bindless, draw_params, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r
}

/// Translate task + mesh + fragment stages from GL 4.6 GLSL to Vulkan 1.3 GLSL (`VkGlsl.TranslateMesh`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_translate_mesh(
    ts: &str,
    ms: &str,
    fs: &str,
    units: &BTreeMap<String, u32>,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    let (bt_text, bt, bt_err) = match glsl_bindless_rewrite(ts) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bt_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tt, dt) = builtins_rewrite(&bt_text);

    let (bm_text, bm, bm_err) = match glsl_bindless_rewrite(ms) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bm_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tm, dm) = builtins_rewrite(&bm_text);

    let fs_depth = fs.replace(GL_FRAG_Z, "(1.0 - gl_FragCoord.z)");
    let (bf_text, bf, bf_err) = match glsl_bindless_rewrite(&fs_depth) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bf_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tf, df) = builtins_rewrite(&bf_text);
    if r.error.is_some() {
        return r;
    }

    let st = statements(&tt);
    let sm = statements(&tm);
    let sf = statements(&tf);
    let all = format!("{}\n{}\n{}", tt, tm, tf);
    let mut loose_idx = BTreeMap::new();
    let empty_tail: [PushTailMember<'_>; 0] = [];
    if let Err(e) = gather(&st, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sm, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sf, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }

    let mut ts_loc = BTreeMap::new();
    let mut out_loc = BTreeMap::new();
    r.ts = match emit_stage(&tt, &st, true, bt, dt, scalar_blocks, units, &empty_tail, &mut ts_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.ms = match emit_stage(&tm, &sm, true, bm, dm, scalar_blocks, units, &empty_tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.fs = match emit_stage(&tf, &sf, false, bf, df, scalar_blocks, units, &empty_tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_overflow_and_words() {
        assert!(bounds_inside(96, 4, 100));
        assert!(!bounds_inside(97, 4, 100));
        assert!(bounds_inside(100, 0, 100));
        assert!(!bounds_inside(101, 0, 100));
        assert!(!bounds_inside(u64::MAX - 3, 8, 100));

        assert!(!bounds_inside_i64(i64::MAX - 3, 8, 100));
        assert!(!bounds_inside_i64(-4, 4, 100));
        assert!(!bounds_inside_i64(0, -1, 100));

        assert!(bounds_in_words(8, 16, 100));
        assert!(!bounds_in_words(2, 4, 100));
        assert!(!bounds_in_words(4, 6, 100));
        assert!(bounds_in_words_i64(8, 16, 100));
        assert!(!bounds_in_words_i64(-4, 4, 100));
    }

    #[test]
    fn loose_block_math_and_std140() {
        assert_eq!(loose_align_up(0, 16), Some(0));
        assert_eq!(loose_align_up(1, 16), Some(16));
        assert_eq!(loose_align_up(16, 16), Some(16));
        assert_eq!(loose_align_up(17, 16), Some(32));
        assert_eq!(loose_align_up(5, 0), None);
        assert_eq!(loose_align_up(usize::MAX, 16), None);

        assert_eq!(loose_ring_capacity(0, 5), Some(16));
        assert_eq!(loose_ring_capacity(16, 16), Some(16));
        assert_eq!(loose_ring_capacity(16, 17), Some(32));
        assert_eq!(loose_ring_capacity(16, 100), Some(128));
        assert_eq!(loose_ring_capacity(16, usize::MAX), None);

        assert_eq!(loose_block_align_bytes(0), 0);
        assert_eq!(loose_block_align_bytes(4), 16);
        assert_eq!(loose_block_align_bytes(-1), -1);
        assert_eq!(loose_array_stride(32, 2), 16);
        assert_eq!(loose_array_stride(4, 1), 0);

        assert!(loose_is_int_kind(b"int"));
        assert!(loose_is_int_kind(b"uint"));
        assert!(loose_is_int_kind(b"bool"));
        assert!(loose_is_int_kind(b"ivec3"));
        assert!(loose_is_int_kind(b"uvec2"));
        assert!(loose_is_int_kind(b"bvec4"));
        assert!(!loose_is_int_kind(b"float"));
        assert!(!loose_is_int_kind(b"vec4"));

        // Verify LayoutFs hand-computed std140 offsets: float a(0), vec3 b(16), mat4 m(32, 64B),
        // vec4 arr[3](96, 48B), float c(144), vec2 d(152), total 160B.
        let mut cur = 0usize;
        let (a_al, a_sz, _) = loose_std140_type_layout(b"float", 1).unwrap();
        let (a_off, n1) = loose_std140_pack_member(cur, a_al as usize, a_sz as usize).unwrap();
        assert_eq!((a_off, a_sz), (0, 4));
        cur = n1;
        let (b_al, b_sz, _) = loose_std140_type_layout(b"vec3", 1).unwrap();
        let (b_off, n2) = loose_std140_pack_member(cur, b_al as usize, b_sz as usize).unwrap();
        assert_eq!((b_off, b_sz), (16, 12));
        cur = n2;
        let (m_al, m_sz, _) = loose_std140_type_layout(b"mat4", 1).unwrap();
        let (m_off, n3) = loose_std140_pack_member(cur, m_al as usize, m_sz as usize).unwrap();
        assert_eq!((m_off, m_sz), (32, 64));
        cur = n3;
        let (ar_al, ar_sz, ar_st) = loose_std140_type_layout(b"vec4", 3).unwrap();
        let (ar_off, n4) = loose_std140_pack_member(cur, ar_al as usize, ar_sz as usize).unwrap();
        assert_eq!((ar_off, ar_sz, ar_st), (96, 48, 16));
        cur = n4;
        let (c_al, c_sz, _) = loose_std140_type_layout(b"float", 1).unwrap();
        let (c_off, n5) = loose_std140_pack_member(cur, c_al as usize, c_sz as usize).unwrap();
        assert_eq!((c_off, c_sz), (144, 4));
        cur = n5;
        let (d_al, d_sz, _) = loose_std140_type_layout(b"vec2", 1).unwrap();
        let (d_off, n6) = loose_std140_pack_member(cur, d_al as usize, d_sz as usize).unwrap();
        assert_eq!((d_off, d_sz), (152, 8));
        assert_eq!(loose_align_up(n6, 16), Some(160));
    }

    #[test]
    fn glsl_lexer_and_opaques_fixture() {
        let fs = "#version 460 core\n\
            flat in int vDraw;\n\
            in vec2 vUV;\n\
            uniform float uAlphaCut;\n\
            uniform sampler2D uTex;\n\
            uniform  sampler2D  uNrmTex, uSpecTex;\n\
            layout(set = 0, binding = 26) uniform usampler2D uLightRec;\n\
            layout(binding = 5) uniform readonly image2D uImg[4];\n\
            /* uniform sampler2D uGone; */\n\
            // layout(binding = 9) uniform image2D uGoneToo;\n";
        let ops = glsl_scan_opaques(fs.as_bytes());
        assert_eq!(ops.len(), 5);
        assert_eq!(&fs[ops[0].type_start as usize..(ops[0].type_start + ops[0].type_len) as usize], "sampler2D");
        assert_eq!(&fs[ops[0].name_start as usize..(ops[0].name_start + ops[0].name_len) as usize], "uTex");
        assert_eq!(ops[0].has_binding, 0);
        assert_eq!(ops[0].bind_kind, BIND_SAMPLED);

        assert_eq!(&fs[ops[1].name_start as usize..(ops[1].name_start + ops[1].name_len) as usize], "uNrmTex");
        assert_eq!(&fs[ops[2].name_start as usize..(ops[2].name_start + ops[2].name_len) as usize], "uSpecTex");

        assert_eq!(&fs[ops[3].type_start as usize..(ops[3].type_start + ops[3].type_len) as usize], "usampler2D");
        assert_eq!(&fs[ops[3].name_start as usize..(ops[3].name_start + ops[3].name_len) as usize], "uLightRec");
        assert_eq!(ops[3].has_binding, 1);
        assert_eq!(ops[3].binding, 26);
        assert_eq!(ops[3].has_set, 1);
        assert_eq!(ops[3].set, 0);

        assert_eq!(&fs[ops[4].type_start as usize..(ops[4].type_start + ops[4].type_len) as usize], "image2D");
        assert_eq!(&fs[ops[4].name_start as usize..(ops[4].name_start + ops[4].name_len) as usize], "uImg");
        assert_eq!(ops[4].has_binding, 1);
        assert_eq!(ops[4].binding, 5);
        assert_eq!(ops[4].bind_kind, BIND_STORAGE_IMAGE);
        assert_eq!(ops[4].array_len, 4);

        assert_eq!(glsl_skip_ws_and_comments(b"  /* hi */ // line\n  foo", 0), 21);
        assert_eq!(glsl_lex_ident(b"  foo_12 bar", 2), 8);
        assert_eq!(glsl_lex_uint(b"  42u", 2), Some((42, 4)));
    }

    #[test]
    fn glsl_translate_matches_selfcheck_fixtures() {
        let mut units = BTreeMap::new();
        units.insert("uTex".to_string(), 0);
        units.insert("uNrmTex".to_string(), 3);
        units.insert("uSpecTex".to_string(), 4);

        let loose_vs = "#version 460 core\n\
            layout(location = 0) in vec3 aPos;\n\
            uniform mat4 uVP;\n\
            uniform int uDrawBase;\n\
            uniform vec4 uPlanes[6], uTint;   // a comma list with an array\n\
            out vec2 vUV;\n\
            flat out int vDraw;\n\
            void main() { vDraw = gl_DrawID + uDrawBase; vUV = uPlanes[0].xy + uTint.xy; gl_Position = uVP * vec4(aPos, 1.0); }\n";
        let loose_fs = "#version 460 core\n\
            flat in int vDraw;\n\
            in vec2 vUV;\n\
            uniform float uAlphaCut;\n\
            uniform vec4 uTint;\n\
            uniform float uGain = 2.0;\n\
            uniform sampler2D uTex;\n\
            uniform sampler2D uNrmTex, uSpecTex;\n\
            layout(binding = 26) uniform usampler2D uLightRec;\n\
            out vec4 frag;\n\
            void main() { frag = texture(uTex, vUV) * uTint * uGain + texture(uNrmTex, vUV) + texture(uSpecTex, vUV); if (frag.a < uAlphaCut) discard; }\n";

        let r = glsl_translate_graphics(loose_vs, loose_fs, &units, true, &[], 0, false, false);
        assert_eq!(r.error, None);
        let blk = "layout(std140, binding = 4) uniform CxLoose {\n    mat4 uVP;\n    vec4 uPlanes[6];\n    vec4 uTint;\n    float uGain;\n};";
        let push_blk = "layout(push_constant) uniform CxBatch { int uDrawBase; float uAlphaCut; int uSsaoOn; float uAoDirect; int uDecal; int uSolid; int uOitGob; float uPull; };";
        assert!(r.vs.contains(blk) && r.fs.contains(blk));
        assert!(r.vs.contains(push_blk) && r.fs.contains(push_blk));
        assert!(!r.vs.contains("\nuniform ") && !r.fs.contains("\nuniform "));
        assert_eq!(r.loose.len(), 4);
        assert_eq!(r.loose[1].array, "[6]");
        assert!(r.initializers.iter().any(|s| s == "uGain = 2.0"));
        assert!(r.vs.contains("layout(location = 0) out vec2 vUV;"));
        assert!(r.vs.contains("layout(location = 1) flat out int vDraw;"));
        assert!(r.fs.contains("layout(location = 1) flat in int vDraw;"));
        assert!(r.fs.contains("layout(location = 0) in vec2 vUV;"));
        assert!(r.fs.contains("layout(location = 0) out vec4 frag;"));
        assert!(r.fs.contains("layout(binding = 0) uniform sampler2D uTex;"));
        assert!(r.fs.contains("layout(binding = 3) uniform sampler2D uNrmTex;"));
        assert!(r.fs.contains("layout(binding = 4) uniform sampler2D uSpecTex;"));
        assert!(r.vs.starts_with("#version 460 core\n#extension GL_ARB_shader_draw_parameters : require\n"));
        assert!(r.vs.contains("void cxGlMain()"));

        assert_eq!(glsl_resolve_int("N", "#define N 99999999999\n"), None);
        assert_eq!(glsl_resolve_int("N", "#define N 7\n"), Some(7));
    }

    #[test]
    fn glsl_viz_bindless_and_compute_refusals() {
        let units = BTreeMap::new();
        let vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
        let viz_fs = "#version 460 core\nuniform int uViz;\nuniform vec4 uTint;\nlayout(location = 0) out vec4 frag;\n#ifdef CX_DECAL_WRITE\n#define uViz 0\n#endif\nvoid main() { frag = uTint; }\n";
        let r = glsl_translate_graphics(vs, viz_fs, &units, true, &[], 0, false, false);
        assert_eq!(r.error, None);
        assert!(r.fs.contains("    int cxVizLive;\n"));
        assert!(r.fs.contains("layout(constant_id = 1001) const bool cxVizOn = false;\n#define uViz (cxVizOn ? cxVizLive : 0)\n"));
        assert!(r.fs.contains("#undef uViz\n#define uViz 0"));

        let cs = glsl_translate_compute(
            "#version 460\nlayout(local_size_x = 1) in;\nuniform int uViz;\nvoid main() {}\n",
            &units,
            &[],
            0,
            false,
        );
        assert!(cs.error.as_deref().unwrap_or("").contains("uViz"));
    }

    #[test]
    fn toolchain_probe_policy_and_include_scanner() {
        let v13 = vk_make_api_version(0, 1, 3, 0);
        assert_eq!(v13, VK_API_VERSION_1_3);
        assert!(vk_version_at_least(v13, 1, 3, 0));
        assert!(!vk_version_at_least(VK_API_VERSION_1_0, 1, 3, 0));
        assert!(vk_version_at_least(vk_make_api_version(0, 1, 4, 0), 1, 3, 250));

        assert_eq!(tc_classify_vendor(VK_VENDOR_NVIDIA), VK_VENDOR_KIND_NVIDIA);
        assert_eq!(tc_classify_vendor(VK_VENDOR_AMD), VK_VENDOR_KIND_AMD);
        assert_eq!(tc_classify_vendor(VK_VENDOR_INTEL), VK_VENDOR_KIND_INTEL);
        assert_eq!(tc_vendor_name(VK_VENDOR_NVIDIA), b"NVIDIA Corporation");

        assert!(tc_device_type_rank(VK_DEV_TYPE_DISCRETE) > tc_device_type_rank(VK_DEV_TYPE_INTEGRATED));
        assert!(tc_score_device(VK_DEV_TYPE_INTEGRATED, v13, true, true) > tc_score_device(VK_DEV_TYPE_DISCRETE, v13, false, true));
        assert_eq!(tc_score_device(VK_DEV_TYPE_DISCRETE, VK_API_VERSION_1_0, true, true), -1);

        let uuid = [7u8; 16];
        assert!(tc_uuid_matches(&uuid, &uuid));
        assert!(!tc_uuid_matches(&uuid, &[8u8; 16]));
        assert!(!tc_uuid_matches(&uuid[..15], &uuid[..15]));

        let ok_req = TcDeviceRequirements {
            api_version: VK_API_VERSION_1_3,
            max_push_constants_size: 128,
            max_bindless_samplers: 4096,
            has_swapchain: 1,
            has_vk13_core: 1,
            has_draw_parameters: 1,
            has_draw_indirect_count: 1,
            has_timeline_semaphore: 1,
            has_shader_output_layer: 1,
            has_descriptor_indexing: 1,
            has_multi_draw_indirect: 1,
            has_draw_indirect_first_instance: 1,
            has_texture_compression_bc: 1,
            has_image_cube_array: 1,
            has_independent_blend: 1,
            has_robust_buffer_access: 1,
            has_geometry_shader: 1,
            has_graphics_compute_queue: 1,
            _pad: 0,
        };
        assert_eq!(tc_check_device_refusal(ok_req), TC_REFUSE_NONE);
        let mut bad_req = ok_req;
        bad_req.has_swapchain = 0;
        assert_eq!(tc_check_device_refusal(bad_req), TC_REFUSE_SWAPCHAIN);

        assert!(tc_is_no_usable_driver_result(VK_ERROR_INCOMPATIBLE_DRIVER));
        assert!(!tc_is_no_usable_driver_result(0));

        assert!(tc_has_unresolved_include(b"#version 450\n#include \"a.h\"\nvoid main(){}"));
        assert!(tc_has_unresolved_include(b"#version 450\n#include\"a.h\"\nvoid main(){}"));
        assert!(tc_has_unresolved_include(b"#version 450\n  #  include <a.h>\nvoid main(){}"));
        assert!(tc_has_unresolved_include(b"#version 450\n/*\n*/ #include \"a.h\"\nvoid main(){}"));
        assert!(!tc_has_unresolved_include(b"/*\n * #include \"SMAA.h\"\n */\n#version 450\nvoid main(){}"));
        assert!(!tc_has_unresolved_include(b"#version 450\n#include_next \"a.h\"\n"));

        let mut txt = *b"// dawn \xe2\x80\x94 dusk\n";
        tc_sanitize_ascii_in_place(&mut txt);
        assert!(txt.iter().all(|&b| b < 128));
        assert_eq!(tc_precompile_workers(100, 32), 12);
        assert_eq!(tc_precompile_workers(0, 8), 1);

        let mut hdr = [0u8; 20];
        hdr[0..4].copy_from_slice(&SPIRV_MAGIC.to_le_bytes());
        hdr[4..8].copy_from_slice(&SPIRV_VERSION_1_6.to_le_bytes());
        hdr[12..16].copy_from_slice(&10u32.to_le_bytes());
        assert!(tc_spirv_header_valid(&hdr));
        hdr[0] = 0;
        assert!(!tc_spirv_header_valid(&hdr));
    }
}
