//! Upscale (FSR 3.1) and DoF (`VkBackend.Upscale`, `VkBackend.Dof`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// True when `PrewarmFsr` should kick off background context creation (`VkBackend.PrewarmFsr`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (max_w > 0 && max_h > 0 && disp_w > 0 && disp_h > 0 && !has_ctx && !has_refusal && !has_warm_thread),
))]
pub const fn vk_fsr_prewarm_allowed(
    max_w: i32,
    max_h: i32,
    disp_w: i32,
    disp_h: i32,
    has_ctx: bool,
    has_refusal: bool,
    has_warm_thread: bool,
) -> bool {
    max_w > 0 && max_h > 0 && disp_w > 0 && disp_h > 0 && !has_ctx && !has_refusal && !has_warm_thread
}

/// Decide lifecycle state transition for an FSR or DoF context (`VkBackend.FsrReady` / `DofReady`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == FFX_READY_REFUSED || r == FFX_READY_KEEP || r == FFX_READY_NEED_CREATE || r == FFX_READY_NEED_REPLACE,
        has_refusal <==> r == FFX_READY_REFUSED,
        (!has_refusal && has_ctx && cur_a == want_a && cur_b == want_b && cur_c == want_c && cur_d == want_d) <==> r == FFX_READY_KEEP,
        (!has_refusal && !has_ctx) <==> r == FFX_READY_NEED_CREATE,
))]
pub const fn vk_ffx_ready_decision(
    has_refusal: bool,
    has_ctx: bool,
    cur_a: i32,
    cur_b: i32,
    cur_c: i32,
    cur_d: i32,
    want_a: i32,
    want_b: i32,
    want_c: i32,
    want_d: i32,
) -> u8 {
    if has_refusal {
        FFX_READY_REFUSED
    } else if has_ctx && cur_a == want_a && cur_b == want_b && cur_c == want_c && cur_d == want_d {
        FFX_READY_KEEP
    } else if has_ctx {
        FFX_READY_NEED_REPLACE
    } else {
        FFX_READY_NEED_CREATE
    }
}

/// True when a prewarmed FSR context matches the requested sizes (`VkBackend.FsrReady`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!has_ctx && warm_max_w == want_max_w && warm_max_h == want_max_h
            && warm_disp_w == want_disp_w && warm_disp_h == want_disp_h),
))]
pub const fn vk_fsr_warm_matches(
    has_ctx: bool,
    warm_max_w: i32,
    warm_max_h: i32,
    warm_disp_w: i32,
    warm_disp_h: i32,
    want_max_w: i32,
    want_max_h: i32,
    want_disp_w: i32,
    want_disp_h: i32,
) -> bool {
    !has_ctx
        && warm_max_w == want_max_w
        && warm_max_h == want_max_h
        && warm_disp_w == want_disp_w
        && warm_disp_h == want_disp_h
}

/// Compute FFX constant/descriptor ring slot index (`dispatches % ring_len`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        dispatches >= 0,
        ring_len > 0,
    ensures
        0 <= r && r < ring_len,
))]
pub const fn vk_ffx_ring_slot(dispatches: i64, ring_len: i32) -> i32 {
    (dispatches % (ring_len as i64)) as i32
}

/// Validate FSR render-to-display resolution relation (`0 < render <= display`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (render_w > 0 && render_h > 0 && disp_w > 0 && disp_h > 0
            && render_w <= disp_w && render_h <= disp_h),
))]
pub const fn vk_fsr_render_display_valid(
    render_w: i32,
    render_h: i32,
    disp_w: i32,
    disp_h: i32,
) -> bool {
    render_w > 0 && render_h > 0 && disp_w > 0 && disp_h > 0 && render_w <= disp_w && render_h <= disp_h
}

/// Classify FidelityFX DoF device capability refusal (`VkBackend.DofRefusalOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == DOF_OK || r == DOF_NO_SUBGROUP_OPS || r == DOF_NO_LINEAR_DEPTH,
        !waves <==> r == DOF_NO_SUBGROUP_OPS,
        (waves && !linear_depth) <==> r == DOF_NO_LINEAR_DEPTH,
        (waves && linear_depth) <==> r == DOF_OK,
))]
pub const fn vk_dof_refusal(waves: bool, linear_depth: bool) -> u8 {
    if !waves {
        DOF_NO_SUBGROUP_OPS
    } else if !linear_depth {
        DOF_NO_LINEAR_DEPTH
    } else {
        DOF_OK
    }
}

/// True when Vulkan 1.1 subgroup properties satisfy DoF compute requirements
/// (`VkBackend.DofDeviceRefusal`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((subgroup_ops & VK_SUBGROUP_WANT_OPS) == VK_SUBGROUP_WANT_OPS
            && (subgroup_stages & VK_SHADER_STAGE_COMPUTE_BIT) != 0),
))]
pub const fn vk_dof_subgroup_caps_ok(subgroup_ops: u32, subgroup_stages: u32) -> bool {
    (subgroup_ops & VK_SUBGROUP_WANT_OPS) == VK_SUBGROUP_WANT_OPS
        && (subgroup_stages & VK_SHADER_STAGE_COMPUTE_BIT) != 0
}

/// Clamp FSR dispatch parameters into safe finite ranges (`VkBackend.Upscale`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_fsr_clamp_params(
    jitter_x: f32,
    jitter_y: f32,
    frame_ms: f32,
    fov_y: f32,
    sharpness: f32,
    reactive_scale: f32,
) -> FsrClampedParams {
    let clamp = |v: f32, lo: f32, hi: f32, def: f32| -> f32 {
        if v.is_finite() { v.clamp(lo, hi) } else { def }
    };
    FsrClampedParams {
        jitter_x: clamp(jitter_x, -0.5, 0.5, 0.0),
        jitter_y: clamp(jitter_y, -0.5, 0.5, 0.0),
        frame_ms: clamp(frame_ms, 0.01, 1000.0, 16.6667),
        fov_y: clamp(fov_y, 0.01, 3.13, 1.0472),
        sharpness: clamp(sharpness, 0.0, 1.0, 0.0),
        reactive_scale: clamp(reactive_scale, 0.0, 1.0, 1.0),
    }
}

/// Do the depth and motion FSR dilated from `fsr` (`None`: from nothing known) serve frame
/// generation in place of a pass of its own over `own`? Only when FSR read the same images at the
/// same size and scale in this very recording, and nothing has been drawn into either since.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (fsr matches Some(f) && f.recording == own.recording
            && f.render_w == own.render_w && f.render_h == own.render_h
            && f.mv_scale_x == own.mv_scale_x && f.mv_scale_y == own.mv_scale_y
            && f.depth == own.depth && f.depth_writes == own.depth_writes
            && f.motion == own.motion && f.motion_writes == own.motion_writes),
))]
pub const fn vk_fsr_dilated_serves(fsr: Option<DilateInputs>, own: DilateInputs) -> bool {
    match fsr {
        Some(f) => {
            f.recording == own.recording
                && f.render_w == own.render_w
                && f.render_h == own.render_h
                && f.mv_scale_x == own.mv_scale_x
                && f.mv_scale_y == own.mv_scale_y
                && f.depth == own.depth
                && f.depth_writes == own.depth_writes
                && f.motion == own.motion
                && f.motion_writes == own.motion_writes
        }
        None => false,
    }
}

/// Validate FidelityFX DoF CoC, focus band, and depth decode bounds (`VkBackend.Dof`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_dof_params_valid(
    coc_scale: f32,
    focus_near: f32,
    focus_far: f32,
    depth_min: f32,
    depth_max: f32,
) -> bool {
    coc_scale.is_finite()
        && focus_near.is_finite()
        && focus_far.is_finite()
        && depth_min.is_finite()
        && depth_max.is_finite()
        && coc_scale >= 0.0
        && focus_near >= 0.0
        && focus_far >= focus_near
        && depth_min >= 0.0
        && depth_max > depth_min
}
