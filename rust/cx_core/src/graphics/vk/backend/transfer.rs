//! Transfer, copy, and readback (`VkBackend.{Transfer,Copy,Readback}`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// True when the async transfer staging lane can accept `want_bytes` without blocking
/// (`VkBackend.HasAsyncStagingRoom`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_transfer ==> !r,
        (has_transfer && in_flight_count == 0 && open_block_count == 0) ==> r,
        (has_transfer && (in_flight_count > 0 || open_block_count > 0) && want_bytes >= 0) ==> (
            r <==> ((in_flight_bytes as int) + (open_bytes as int) + (want_bytes as int) <= (ASYNC_STAGING_SOFT_CAP as int))
        ),
))]
pub const fn vk_has_async_staging_room(
    has_transfer: bool,
    in_flight_count: usize,
    open_block_count: usize,
    in_flight_bytes: u64,
    open_bytes: u64,
    want_bytes: i64,
) -> bool {
    if !has_transfer {
        return false;
    }
    if in_flight_count == 0 && open_block_count == 0 {
        return true;
    }
    let want = if want_bytes > 0 { want_bytes as u64 } else { 0 };
    if in_flight_bytes > ASYNC_STAGING_SOFT_CAP {
        return false;
    }
    let rem1 = ASYNC_STAGING_SOFT_CAP - in_flight_bytes;
    if open_bytes > rem1 {
        return false;
    }
    let rem2 = rem1 - open_bytes;
    want <= rem2
}

/// Advance a staging-block bump cursor by `len` bytes aligned up to `UPLOAD_ALIGN` (16 bytes)
/// (`VkBackend.StageAsync` / `VkBackend.Stage`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((at as int) + (len as int) + 15 <= u64::MAX as int) ==> (
            r >= at + len
                && (r % UPLOAD_ALIGN) == 0
                && r < at + len + UPLOAD_ALIGN
        ),
))]
pub const fn vk_align_upload_cursor(at: u64, len: u64) -> u64 {
    if at > u64::MAX - len {
        return u64::MAX;
    }
    let end = at + len;
    let mask = UPLOAD_ALIGN - 1;
    if end > u64::MAX - mask {
        u64::MAX
    } else {
        ((end + mask) / UPLOAD_ALIGN) * UPLOAD_ALIGN
    }
}

/// True when a buffer update qualifies for inline `vkCmdUpdateBuffer` (`0 < bytes <= 65536`,
/// 4-byte aligned size & offset).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (bytes > 0 && bytes <= MAX_INLINE_UPDATE && offset >= 0 && ((bytes | offset) & 3) == 0),
))]
pub const fn vk_use_inline_buffer_update(offset: i64, bytes: i64) -> bool {
    bytes > 0 && bytes <= MAX_INLINE_UPDATE && offset >= 0 && ((bytes | offset) & 3) == 0
}

/// True when an image may enter the async streaming transfer queue (`VkBackend.UploadAsync`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!has_group && (image_use & IMAGE_USE_ASYNC) == 0 && !spec_is_depth_fmt(fmt) && layout == VK_IMAGE_LAYOUT_UNDEFINED),
))]
pub const fn vk_async_upload_image_eligible(
    has_group: bool,
    image_use: u16,
    fmt: u8,
    layout: u32,
) -> bool {
    !has_group
        && (image_use & IMAGE_USE_ASYNC) == 0
        && !fmt_is_depth(fmt)
        && layout == VK_IMAGE_LAYOUT_UNDEFINED
}

/// True when a pending sync upload is eligible to ship on the dedicated transfer queue
/// (`VkBackend.FirstFill`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        is_mips ==> !r,
        (!is_mips && is_buffer) ==> (r <==> (buf_found && buf_epoch < 0 && buf_memory != MEMORY_KIND_READBACK)),
        (!is_mips && !is_buffer) ==> (r <==> (
            !img_mipped && img_found && img_layout == VK_IMAGE_LAYOUT_UNDEFINED
                && (img_use & IMAGE_USE_ASYNC) == 0 && !spec_is_depth_fmt(img_fmt)
        )),
))]
pub const fn vk_first_fill_eligible(
    is_mips: bool,
    is_buffer: bool,
    buf_found: bool,
    buf_epoch: i64,
    buf_memory: u8,
    img_mipped: bool,
    img_found: bool,
    img_layout: u32,
    img_use: u16,
    img_fmt: u8,
) -> bool {
    if is_mips {
        return false;
    }
    if is_buffer {
        return buf_found && buf_epoch < 0 && buf_memory != MEMORY_KIND_READBACK;
    }
    !img_mipped
        && img_found
        && img_layout == VK_IMAGE_LAYOUT_UNDEFINED
        && (img_use & IMAGE_USE_ASYNC) == 0
        && !fmt_is_depth(img_fmt)
}

/// True when a spare staging block has sat idle for at least `STAGING_IDLE_SUBMITS` submits
/// (`VkBackend.TrimAsyncStaging`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (submits >= spare_at && (submits as int) - (spare_at as int) >= STAGING_IDLE_SUBMITS as int) <==> r,
))]
pub const fn vk_staging_spare_idle(submits: i64, spare_at: i64) -> bool {
    if submits < spare_at {
        false
    } else if spare_at >= 0 || submits <= i64::MAX + spare_at {
        submits - spare_at >= STAGING_IDLE_SUBMITS
    } else {
        true
    }
}

/// Underflow-safe subtraction when retiring an async transfer batch's staging bytes
/// (`VkBackend.PollAsyncTransfers`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        in_flight >= block_bytes ==> r == in_flight - block_bytes,
        in_flight < block_bytes ==> r == 0,
))]
pub const fn vk_async_inflight_bytes_sub(in_flight: u64, block_bytes: u64) -> u64 {
    if in_flight >= block_bytes {
        in_flight - block_bytes
    } else {
        0
    }
}

/// Stage/access scope for queue-family transfer->graphics ownership handover
/// (`VkBackend.Handover`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !acquire ==> (r.src_stage == VK_PIPELINE_STAGE_2_ALL_TRANSFER
            && r.src_access == VK_ACCESS_2_TRANSFER_WRITE
            && r.dst_stage == 0 && r.dst_access == 0),
        (acquire && settled_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) ==> (
            r.src_stage == 0 && r.src_access == 0
                && r.dst_stage == (shader_stages | mesh_stages)
                && r.dst_access == VK_ACCESS_2_SHADER_SAMPLED_READ
        ),
        (acquire && settled_layout != VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) ==> (
            r.src_stage == 0 && r.src_access == 0
                && r.dst_stage == VK_PIPELINE_STAGE_2_ALL_TRANSFER
                && r.dst_access == VK_ACCESS_2_TRANSFER_WRITE
        ),
))]
pub const fn vk_handover_barrier_scope(
    acquire: bool,
    settled_layout: u32,
    shader_stages: u64,
    mesh_stages: u64,
) -> HandoverScope {
    if !acquire {
        HandoverScope {
            src_stage: VK_PIPELINE_STAGE_2_ALL_TRANSFER,
            src_access: VK_ACCESS_2_TRANSFER_WRITE,
            dst_stage: 0,
            dst_access: 0,
        }
    } else if settled_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL {
        HandoverScope {
            src_stage: 0,
            src_access: 0,
            dst_stage: shader_stages | mesh_stages,
            dst_access: VK_ACCESS_2_SHADER_SAMPLED_READ,
        }
    } else {
        HandoverScope {
            src_stage: 0,
            src_access: 0,
            dst_stage: VK_PIPELINE_STAGE_2_ALL_TRANSFER,
            dst_access: VK_ACCESS_2_TRANSFER_WRITE,
        }
    }
}

/// Classify texel-for-texel format size compatibility (`VkBackend.CopySizeMismatch`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == COPY_SIZE_OK || r == COPY_SIZE_BLOCK_VS_TEXEL || r == COPY_SIZE_DIFF_BLOCKS || r == COPY_SIZE_DIFF_TEXELS,
))]
pub const fn vk_copy_size_mismatch(src_fmt: u8, dst_fmt: u8) -> u8 {
    if fmt_texel_or_block_bytes(src_fmt) == fmt_texel_or_block_bytes(dst_fmt) {
        COPY_SIZE_OK
    } else if fmt_is_compressed(src_fmt) != fmt_is_compressed(dst_fmt) {
        COPY_SIZE_BLOCK_VS_TEXEL
    } else if fmt_is_compressed(src_fmt) {
        COPY_SIZE_DIFF_BLOCKS
    } else {
        COPY_SIZE_DIFF_TEXELS
    }
}

/// Does this device take its D32F-to-D32F copies as blits? NVIDIA's driver leaves garbage in the destination of a
/// `vkCmdCopyImage` between two D32F images that follows a compute dispatch, when the destination shares its memory
/// with other resources (seen on 595.112.07). A nearest blit of the same block writes the same bits and has no such fault.
/// `can_blit` = the device offers D32F as a blit source and destination.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (vendor_id == VENDOR_NVIDIA && can_blit),
))]
pub const fn vk_d32_copies_blit(vendor_id: u32, can_blit: bool) -> bool {
    vendor_id == VENDOR_NVIDIA && can_blit
}

/// Is this copy recorded as a blit on a device whose [`vk_d32_copies_blit`] is `d32_blits`? Only what a blit may do:
/// one slice of two single-sampled images of one format, on a queue that draws.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (d32_blits && !on_async && src_fmt == FMT_D32F && dst_fmt == FMT_D32F && src_samples == 1
            && dst_samples == 1 && slices == 1),
))]
pub const fn vk_copy_takes_blit(
    d32_blits: bool,
    on_async: bool,
    src_fmt: u8,
    dst_fmt: u8,
    src_samples: i32,
    dst_samples: i32,
    slices: i32,
) -> bool {
    d32_blits
        && !on_async
        && src_fmt == FMT_D32F
        && dst_fmt == FMT_D32F
        && src_samples == 1
        && dst_samples == 1
        && slices == 1
}

/// Convert copy extent from source texel space to destination texel space for block-compressed <->
/// uncompressed size-compatible copies (`VkBackend.CopyImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (spec_is_compressed_fmt(src_fmt) == spec_is_compressed_fmt(dst_fmt)) ==> (r.w == w && r.h == h),
))]
pub const fn vk_copy_dst_extent(src_fmt: u8, dst_fmt: u8, w: i32, h: i32) -> CopyDstExtent {
    let sc = fmt_is_compressed(src_fmt);
    let dc = fmt_is_compressed(dst_fmt);
    let dw = if sc == dc {
        w
    } else if dc {
        if w > i32::MAX / 4 {
            i32::MAX
        } else if w < i32::MIN / 4 {
            i32::MIN
        } else {
            w * 4
        }
    } else {
        w / 4
    };
    let dh = if sc == dc {
        h
    } else if dc {
        if h > i32::MAX / 4 {
            i32::MAX
        } else if h < i32::MIN / 4 {
            i32::MIN
        } else {
            h * 4
        }
    } else {
        h / 4
    };
    CopyDstExtent { w: dw, h: dh }
}

/// Validate a 2D/3D/array/cube image subresource copy block against the image dimensions
/// (`VkBackend.Inside`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        img_w >= 0 && img_h >= 0 && img_d >= 0,
        layers >= 0 && layers <= i32::MAX / 6,
    ensures
        r.code == REGION_OK
            || r.code == REGION_BAD_MIP
            || r.code == REGION_BAD_SLICE
            || r.code == REGION_BAD_LAYER
            || r.code == REGION_BAD_XY,
        r.code == REGION_OK ==> (
            mip >= 0 && mip < mips
                && spec_inside_i32(x as int, w as int, r.lw as int)
                && spec_inside_i32(y as int, h as int, r.lh as int)
                && (kind == IMAGE_KIND_TEX3D ==> spec_inside_i32(z as int, d as int, r.ld as int))
                && (kind != IMAGE_KIND_TEX3D ==> (z >= 0 && z < r.eff_layers && d == 1))
        ),
))]
pub const fn vk_image_region_inside(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mips: i32,
    layers: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
) -> ImageRegionCheck {
    if mip < 0 || mip >= mips {
        return ImageRegionCheck {
            lw: 0,
            lh: 0,
            ld: 0,
            eff_layers: 0,
            code: REGION_BAD_MIP,
            _pad: [0; 3],
        };
    }
    let eff_layers = image_effective_layers(kind, layers);
    let lw = mip_dim(img_w, mip);
    let lh = mip_dim(img_h, mip);
    let ld = if kind == IMAGE_KIND_TEX3D {
        mip_dim(img_d, mip)
    } else {
        1
    };
    if kind == IMAGE_KIND_TEX3D {
        if !bounds_inside_i32(z, d, ld) {
            return ImageRegionCheck {
                lw,
                lh,
                ld,
                eff_layers,
                code: REGION_BAD_SLICE,
                _pad: [0; 3],
            };
        }
    } else if z < 0 || z >= eff_layers || d != 1 {
        return ImageRegionCheck {
            lw,
            lh,
            ld,
            eff_layers,
            code: REGION_BAD_LAYER,
            _pad: [0; 3],
        };
    }
    if !bounds_inside_i32(x, w, lw) || !bounds_inside_i32(y, h, lh) {
        return ImageRegionCheck {
            lw,
            lh,
            ld,
            eff_layers,
            code: REGION_BAD_XY,
            _pad: [0; 3],
        };
    }
    ImageRegionCheck {
        lw,
        lh,
        ld,
        eff_layers,
        code: REGION_OK,
        _pad: [0; 3],
    }
}

/// True when the destination region covers every texel of `mip` (and every slice for 3D)
/// (`VkBackend.CoversWholeMip`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        img_w >= 0 && img_h >= 0 && img_d >= 0 && mip >= 0,
    ensures
        r ==> (x == 0 && y == 0),
))]
pub const fn vk_covers_whole_mip(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
) -> bool {
    let lw = mip_dim(img_w, mip);
    let lh = mip_dim(img_h, mip);
    let ld = if kind == IMAGE_KIND_TEX3D {
        mip_dim(img_d, mip)
    } else {
        1
    };
    x == 0
        && y == 0
        && w == lw
        && h == lh
        && (kind != IMAGE_KIND_TEX3D || (z == 0 && d == ld))
}

/// True when an aliased destination image requires full-mip initialization before a partial write
/// (`VkBackend.NeedsFullAliasInit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (has_group && (group_owner != member_id || layout == VK_IMAGE_LAYOUT_UNDEFINED)),
))]
pub const fn vk_needs_full_alias_init(
    has_group: bool,
    group_owner: u32,
    member_id: u32,
    layout: u32,
) -> bool {
    has_group && (group_owner != member_id || layout == VK_IMAGE_LAYOUT_UNDEFINED)
}

/// True when a blit should use linear filtering (depth blits always force nearest)
/// (`VkBackend.BlitImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (requested_linear && !spec_is_depth_fmt(src_fmt)),
))]
pub const fn vk_blit_filter_is_linear(requested_linear: bool, src_fmt: u8) -> bool {
    requested_linear && !fmt_is_depth(src_fmt)
}

/// Validate depth-array layer range for `Op.ClearDepthLayers` (`VkBackend.ClearDepthLayersImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (layer_count > 0 && spec_inside_i32(first_layer as int, layer_count as int, total_layers as int)),
))]
pub const fn vk_clear_depth_layers_valid(
    first_layer: i32,
    layer_count: i32,
    total_layers: i32,
) -> bool {
    layer_count > 0 && bounds_inside_i32(first_layer, layer_count, total_layers)
}

/// Validate host readback slice bounds (`VkBackend.ReadMapped`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (memory_kind == MEMORY_KIND_READBACK && spec_inside_i64(offset as int, dst_len as int, buf_bytes as int)),
))]
pub const fn vk_read_mapped_valid(
    memory_kind: u8,
    offset: i64,
    dst_len: i64,
    buf_bytes: i64,
) -> bool {
    memory_kind == MEMORY_KIND_READBACK && bounds_inside_i64(offset, dst_len, buf_bytes)
}

/// Validate word-aligned buffer-to-buffer copy ranges (`VkBackend.CopyBuf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (bytes > 0
            && spec_inside_i64(src_offset as int, bytes as int, src_bytes as int)
            && spec_inside_i64(dst_offset as int, bytes as int, dst_bytes as int)),
))]
pub const fn vk_copy_buf_range_valid(
    src_offset: i64,
    dst_offset: i64,
    bytes: i64,
    src_bytes: i64,
    dst_bytes: i64,
) -> bool {
    bytes > 0
        && bounds_in_words_i64(src_offset, bytes, src_bytes)
        && bounds_in_words_i64(dst_offset, bytes, dst_bytes)
}

/// Compute timeline stamp for a list's `WhenDone` callbacks (`VkBackend.CarryWhenDone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (ran && !on_async_lane) ==> r == submits,
        !(ran && !on_async_lane) ==> r == -1,
))]
pub const fn vk_when_done_stamp(ran: bool, on_async_lane: bool, submits: i64) -> i64 {
    if ran && !on_async_lane { submits } else { -1 }
}

/// Decide whether a queued `WhenDone` callback stays queued, fires as ran, or fires as never-ran
/// (`VkBackend.RunWhenDone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == WHEN_DONE_KEEP || r == WHEN_DONE_FIRE_RAN || r == WHEN_DONE_FIRE_NEVER_RAN,
        (at < 0) <==> r == WHEN_DONE_FIRE_NEVER_RAN,
        (at >= 0 && at <= completed) <==> r == WHEN_DONE_FIRE_RAN,
        (at >= 0 && at > completed) <==> r == WHEN_DONE_KEEP,
))]
pub const fn vk_when_done_decision(at: i64, completed: i64) -> u8 {
    if at < 0 {
        WHEN_DONE_FIRE_NEVER_RAN
    } else if at <= completed {
        WHEN_DONE_FIRE_RAN
    } else {
        WHEN_DONE_KEEP
    }
}
