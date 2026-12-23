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

/// Translated-stage layout & push-constant limits.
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
