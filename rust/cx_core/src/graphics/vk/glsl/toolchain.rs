#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::lexer::{is_horiz_ws, is_ident_cont};
use super::types::*;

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
