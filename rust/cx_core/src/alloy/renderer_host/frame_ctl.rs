//! Verus-verified frame control, stand-down/edge transitions, `ScreenOwner`, `PresentTarget`,
//! target-extent clamping, VRAM sampling cadence, and NaN-safe float sanitization for
//! `AlloyRendererHost`.

use crate::math::{clamp_f32, max_f32, round_ties_even_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    CLEAR_ACT_PASS, CLEAR_ACT_SWALLOW, CoverageRectOut, EndFrameEdgeIn, EndFrameEdgeOut,
    PRESENT_ACT_INVALID, PRESENT_ACT_NOOP, PRESENT_ACT_RESIZE, PresentEnsurePlan, ProbeSettleOut,
    RENDERER_LOG_EVERY, RENDERER_MAX_TARGET_EXTENT, RENDERER_MAX_WIND_UNIFORMS,
    RENDERER_PROBE_DARK_FLOOR, RENDERER_PROBE_SETTLE_EPS_SQ, RENDERER_SCALE_MAX,
    RENDERER_SCALE_MIN, RENDERER_VRAM_SAMPLE_EVERY, STAND_MISSING_SYMS, STAND_NONE, STAND_NO_SEAM,
    STAND_OPTED_OUT, STAND_SELFCHECK_FAIL, StepTraceVerdict, TargetExtentOut, VramCadenceOut,
};

// ===========================================================================
// 1. Monotonic FrameSeq & PassGen Clocks (Overflow-Safe Wrap)
// ===========================================================================

/// Advance `FrameSeq` monotonically, wrapping safely to `1` on `i32::MAX` or negative corruption
/// so frame sequence numbers are never `<= 0` once ticked.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        (0 <= cur && cur < i32::MAX) ==> r == cur + 1,
        (cur < 0 || cur == i32::MAX) ==> r == 1,
))]
pub const fn renderer_step_frame_seq(cur: i32) -> i32 {
    if cur < 0 || cur == i32::MAX {
        1
    } else {
        cur + 1
    }
}

/// Advance `PassGen` monotonically, wrapping safely to `1` on `i32::MAX` or `<= 0` so `PassGen`
/// never collides with the `0` ("unowned / never drawn") sentinel.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        (0 <= cur && cur < i32::MAX) ==> r == cur + 1,
        (cur < 0 || cur == i32::MAX) ==> r == 1,
))]
pub const fn renderer_step_pass_gen(cur: i32) -> i32 {
    if cur < 0 || cur == i32::MAX {
        1
    } else {
        cur + 1
    }
}

// ===========================================================================
// 2. Stand-Down & EndFrame Edge-State Transition Machine (ADR 0010 / 0033)
// ===========================================================================

/// Evaluate boot prerequisites in ADR 0010 report order: user opt-out first, then scene seam,
/// then contract self-checks, then required engine symbols. Returns `STAND_NONE` iff arming may proceed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        opted_out ==> r == STAND_OPTED_OUT,
        (!opted_out && !seam_on) ==> r == STAND_NO_SEAM,
        (!opted_out && seam_on && !checks_ok) ==> r == STAND_SELFCHECK_FAIL,
        (!opted_out && seam_on && checks_ok && !syms_ok) ==> r == STAND_MISSING_SYMS,
        (!opted_out && seam_on && checks_ok && syms_ok) ==> r == STAND_NONE,
))]
pub const fn renderer_stand_down_can_arm(
    opted_out: bool,
    seam_on: bool,
    checks_ok: bool,
    syms_ok: bool,
) -> u8 {
    if opted_out {
        STAND_OPTED_OUT
    } else if !seam_on {
        STAND_NO_SEAM
    } else if !checks_ok {
        STAND_SELFCHECK_FAIL
    } else if !syms_ok {
        STAND_MISSING_SYMS
    } else {
        STAND_NONE
    }
}

/// Frame-start-only refusal predicate (ADR 0033 / M4 G5): clean frame refusal is permitted
/// strictly at frame start before the shim claims the frame and while no hard failure is latched.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (in_frame_start && !already_failed),
))]
pub const fn renderer_frame_refusal_allowed(in_frame_start: bool, already_failed: bool) -> bool {
    in_frame_start && !already_failed
}

/// Evaluate `EndFrame` lifecycle edges:
/// - `device_lost_edge`: fires strictly on the `available: 1 -> 0` falling edge
/// - `revoke_device_lost`: active whenever `!available`
/// - `module_unload_edge`: fires strictly on the `in_module: 1 -> 0` falling edge
/// - `content_edge_changed`: fires strictly after initial observation whenever either
///   `content_edge` or `in_module` changes (eliminates C# `ContentEdge * 2` overflow!)
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.device_lost_edge == (if input.was_available != 0 && input.available == 0 { 1u8 } else { 0u8 }),
        out.revoke_device_lost == (if input.available == 0 { 1u8 } else { 0u8 }),
        out.module_unload_edge == (if input.was_in_module != 0 && input.in_module == 0 { 1u8 } else { 0u8 }),
        out.next_was_available == (if input.available != 0 { 1u8 } else { 0u8 }),
        out.next_was_in_module == (if input.in_module != 0 { 1u8 } else { 0u8 }),
        out.next_has_content_edge == 1u8,
        out.next_content_edge == input.content_edge,
        out.next_content_in_module == (if input.in_module != 0 { 1u8 } else { 0u8 }),
        input.has_content_edge == 0 ==> out.content_edge_changed == 0u8,
        input.has_content_edge != 0 ==> (
            out.content_edge_changed == (if input.content_edge != input.prev_content_edge
                || (input.in_module != 0) != (input.prev_content_in_module != 0) { 1u8 } else { 0u8 })
        ),
))]
pub const fn renderer_eval_end_frame_edges(input: EndFrameEdgeIn) -> EndFrameEdgeOut {
    let avail = input.available != 0;
    let in_mod = input.in_module != 0;
    let was_avail = input.was_available != 0;
    let was_in_mod = input.was_in_module != 0;
    let prev_in_mod = input.prev_content_in_module != 0;

    let device_lost_edge = if was_avail && !avail { 1 } else { 0 };
    let revoke_device_lost = if !avail { 1 } else { 0 };
    let module_unload_edge = if was_in_mod && !in_mod { 1 } else { 0 };

    let content_edge_changed = if input.has_content_edge != 0
        && (input.content_edge != input.prev_content_edge || in_mod != prev_in_mod)
    {
        1
    } else {
        0
    };

    EndFrameEdgeOut {
        next_content_edge: input.content_edge,
        next_was_available: if avail { 1 } else { 0 },
        next_was_in_module: if in_mod { 1 } else { 0 },
        device_lost_edge,
        revoke_device_lost,
        module_unload_edge,
        content_edge_changed,
        next_has_content_edge: 1,
        next_content_in_module: if in_mod { 1 } else { 0 },
    }
}

/// Evaluate one `alloy.gpudebug` step-trace check without mutating budget when `debug == false`
/// or when already tracing `cur_frame`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        !debug ==> (out.should_log == 0u8 && out.next_frames_left == frames_left && out.next_last_frame == last_frame),
        (debug && cur_frame == last_frame) ==> (out.should_log == 1u8 && out.next_frames_left == frames_left && out.next_last_frame == last_frame),
        (debug && cur_frame != last_frame && frames_left <= 0) ==> (out.should_log == 0u8 && out.next_frames_left == 0 && out.next_last_frame == last_frame),
        (debug && cur_frame != last_frame && frames_left > 0) ==> (out.should_log == 1u8 && out.next_frames_left == frames_left - 1 && out.next_last_frame == cur_frame),
))]
pub const fn renderer_step_trace_verdict(
    debug: bool,
    cur_frame: i32,
    last_frame: i32,
    frames_left: i32,
) -> StepTraceVerdict {
    if !debug {
        return StepTraceVerdict {
            next_frames_left: frames_left,
            next_last_frame: last_frame,
            should_log: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if cur_frame == last_frame {
        return StepTraceVerdict {
            next_frames_left: frames_left,
            next_last_frame: last_frame,
            should_log: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if frames_left <= 0 {
        return StepTraceVerdict {
            next_frames_left: 0,
            next_last_frame: last_frame,
            should_log: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    StepTraceVerdict {
        next_frames_left: frames_left - 1,
        next_last_frame: cur_frame,
        should_log: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// 3. ScreenOwner & PresentTarget Resolution / Clamping
// ===========================================================================

/// Whether Alloy owns screen clears and present (`ScreenOwner.Owned`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (armed && renderer_on && pump_available),
))]
pub const fn screen_owner_owned(armed: bool, renderer_on: bool, pump_available: bool) -> bool {
    armed && renderer_on && pump_available
}

/// Classification for `RenderInterface::Clear` (`ScreenOwner.OnClear`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if owned && !engine_frame && draw_fbo == default_fbo { CLEAR_ACT_SWALLOW } else { CLEAR_ACT_PASS }),
))]
pub const fn screen_owner_clear_action(
    owned: bool,
    engine_frame: bool,
    draw_fbo: u32,
    default_fbo: u32,
) -> u8 {
    if owned && !engine_frame && draw_fbo == default_fbo {
        CLEAR_ACT_SWALLOW
    } else {
        CLEAR_ACT_PASS
    }
}

/// Clamp a single framebuffer extent to `[0, RENDERER_MAX_TARGET_EXTENT]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= RENDERER_MAX_TARGET_EXTENT,
        v <= 0 ==> r == 0,
        v >= RENDERER_MAX_TARGET_EXTENT ==> r == RENDERER_MAX_TARGET_EXTENT,
        (0 <= v && v <= RENDERER_MAX_TARGET_EXTENT) ==> r == v,
))]
pub const fn renderer_clamp_extent(v: i32) -> i32 {
    if v <= 0 {
        0
    } else if v > RENDERER_MAX_TARGET_EXTENT {
        RENDERER_MAX_TARGET_EXTENT
    } else {
        v
    }
}

/// Clamp a positive render dimension to `[1, RENDERER_MAX_TARGET_EXTENT]` (never zero/negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= RENDERER_MAX_TARGET_EXTENT,
        v <= 1 ==> r == 1,
        v >= RENDERER_MAX_TARGET_EXTENT ==> r == RENDERER_MAX_TARGET_EXTENT,
        (1 <= v && v <= RENDERER_MAX_TARGET_EXTENT) ==> r == v,
))]
pub const fn renderer_clamp_render_dim(v: i32) -> i32 {
    if v <= 1 {
        1
    } else if v > RENDERER_MAX_TARGET_EXTENT {
        RENDERER_MAX_TARGET_EXTENT
    } else {
        v
    }
}

/// Plan `PresentTarget.Ensure(req_w, req_h)` without mutating stored dimensions prior to resize.
/// Rejects `<= 0` extents, clamps positive extents to `RENDERER_MAX_TARGET_EXTENT`, and requests
/// resize strictly when clamped dimensions differ from `(cur_w, cur_h)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        (req_w <= 0 || req_h <= 0) ==> (out.action == PRESENT_ACT_INVALID && out.clamped_w == 0 && out.clamped_h == 0),
        (req_w > 0 && req_h > 0) ==> (
            1 <= out.clamped_w && out.clamped_w <= RENDERER_MAX_TARGET_EXTENT
            && 1 <= out.clamped_h && out.clamped_h <= RENDERER_MAX_TARGET_EXTENT
            && (if out.clamped_w == cur_w && out.clamped_h == cur_h {
                out.action == PRESENT_ACT_NOOP
            } else {
                out.action == PRESENT_ACT_RESIZE
            })
        ),
))]
pub const fn present_target_plan_ensure(
    cur_w: i32,
    cur_h: i32,
    req_w: i32,
    req_h: i32,
) -> PresentEnsurePlan {
    if req_w <= 0 || req_h <= 0 {
        return PresentEnsurePlan {
            clamped_w: 0,
            clamped_h: 0,
            action: PRESENT_ACT_INVALID,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let cw = renderer_clamp_render_dim(req_w);
    let ch = renderer_clamp_render_dim(req_h);
    let action = if cw == cur_w && ch == cur_h {
        PRESENT_ACT_NOOP
    } else {
        PRESENT_ACT_RESIZE
    };
    PresentEnsurePlan {
        clamped_w: cw,
        clamped_h: ch,
        action,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Overflow-safe viewport pixel count (`w * h`), returning `0` on non-positive extents and
/// saturating at `i32::MAX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        (w <= 0 || h <= 0) ==> r == 0,
        (w > 0 && h > 0) ==> r >= 1,
        (w > 0 && h > 0 && (w as i64) * (h as i64) <= i32::MAX as i64) ==> r == ((w as i64) * (h as i64)) as i32,
        (w > 0 && h > 0 && (w as i64) * (h as i64) > i32::MAX as i64) ==> r == i32::MAX,
))]
pub fn renderer_viewport_pixels(w: i32, h: i32) -> i32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    let w64: i64 = w as i64;
    let h64: i64 = h as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(1 <= w64 * h64 && w64 * h64 <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
            requires 1 <= w64 <= i32::MAX as i64, 1 <= h64 <= i32::MAX as i64;
    }
    let prod: i64 = w64 * h64;
    if prod > i32::MAX as i64 {
        i32::MAX
    } else {
        prod as i32
    }
}

/// Resolve world target extents from camera viewport with fallback to window screen dimensions.
/// Clamps valid extents to `[1, RENDERER_MAX_TARGET_EXTENT]` and computes overflow-safe pixel count.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.valid == 1u8 ==> (
            1 <= out.width && out.width <= RENDERER_MAX_TARGET_EXTENT
            && 1 <= out.height && out.height <= RENDERER_MAX_TARGET_EXTENT
            && out.render_w == out.width && out.render_h == out.height
            && out.pixels >= 1
        ),
        out.valid == 0u8 ==> (
            out.width == 0 && out.height == 0 && out.render_w == 0 && out.render_h == 0 && out.pixels == 0
        ),
))]
pub fn renderer_resolve_target_extents(
    cam_w: i32,
    cam_h: i32,
    screen_w: i32,
    screen_h: i32,
    has_screen: bool,
) -> TargetExtentOut {
    let (raw_w, raw_h) = if cam_w > 0 && cam_h > 0 {
        (cam_w, cam_h)
    } else if has_screen && screen_w > 0 && screen_h > 0 {
        (screen_w, screen_h)
    } else {
        return TargetExtentOut {
            width: 0,
            height: 0,
            render_w: 0,
            render_h: 0,
            pixels: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    };
    let w = renderer_clamp_render_dim(raw_w);
    let h = renderer_clamp_render_dim(raw_h);
    let pixels = renderer_viewport_pixels(w, h);
    TargetExtentOut {
        width: w,
        height: h,
        render_w: w,
        render_h: h,
        pixels,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Whether the periodic target-latch self-check fires on `frame_seq`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (frame_seq >= 0 && frame_seq % RENDERER_LOG_EVERY == 0),
))]
pub const fn renderer_target_should_self_check(frame_seq: i32) -> bool {
    frame_seq >= 0 && frame_seq % RENDERER_LOG_EVERY == 0
}

/// Clamp a coverage scissor rect `[x0, x1) x [y0, y1)` against viewport `(vx, vy, vw, vh)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        (vw <= 0 || vh <= 0) ==> (out.x == 0 && out.y == 0 && out.w == 0 && out.h == 0),
        out.w >= 0 && out.h >= 0,
        vw > 0 ==> out.w <= vw,
        vh > 0 ==> out.h <= vh,
))]
pub const fn renderer_clamp_coverage_rect(
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> CoverageRectOut {
    if vw <= 0 || vh <= 0 {
        return CoverageRectOut {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
    }
    let cx0 = if x0 < 0 {
        0
    } else if x0 > vw {
        vw
    } else {
        x0
    };
    let cy0 = if y0 < 0 {
        0
    } else if y0 > vh {
        vh
    } else {
        y0
    };
    let cx1 = if x1 < 0 {
        0
    } else if x1 > vw {
        vw
    } else {
        x1
    };
    let cy1 = if y1 < 0 {
        0
    } else if y1 > vh {
        vh
    } else {
        y1
    };
    if cx1 <= cx0 || cy1 <= cy0 {
        return CoverageRectOut {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
    }
    let w = cx1 - cx0;
    let h = cy1 - cy0;
    let rx = (vx as i64) + (cx0 as i64);
    let ry = (vy as i64) + (cy0 as i64);
    let ox = if rx > i32::MAX as i64 {
        i32::MAX
    } else if rx < i32::MIN as i64 {
        i32::MIN
    } else {
        rx as i32
    };
    let oy = if ry > i32::MAX as i64 {
        i32::MAX
    } else if ry < i32::MIN as i64 {
        i32::MIN
    } else {
        ry as i32
    };
    CoverageRectOut { x: ox, y: oy, w, h }
}

// ===========================================================================
// 4. VRAM Sampling Cadence & Clamped KiB Arithmetic
// ===========================================================================

/// Convert a byte count to non-negative KiB, clamped to `[0, i32::MAX]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= i32::MAX,
        bytes <= 0 ==> r == 0,
))]
pub const fn renderer_vram_kib(bytes: i64) -> i32 {
    if bytes <= 0 {
        return 0;
    }
    let kib = bytes / 1024;
    if kib > i32::MAX as i64 {
        i32::MAX
    } else {
        kib as i32
    }
}

/// Compute overflow-safe free VRAM in KiB (`max(budget - usage, 0) / 1024`), clamped to `[0, i32::MAX]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= i32::MAX,
        budget <= usage ==> r == 0,
))]
pub const fn renderer_vram_free_kib(budget: i64, usage: i64) -> i32 {
    if budget <= usage {
        return 0;
    }
    let diff = if usage < 0 && budget > i64::MAX + usage {
        i64::MAX
    } else {
        budget - usage
    };
    renderer_vram_kib(diff)
}

/// Step the VRAM sampling cadence (`VramSampleEvery = 60`).
/// Always samples on the first unprobed frame; thereafter samples every 60th frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        0 <= out.next_skip && out.next_skip < RENDERER_VRAM_SAMPLE_EVERY,
        !probed ==> (out.should_sample == 1u8 && out.next_skip == 0),
        (probed && (skip < 0 || skip >= RENDERER_VRAM_SAMPLE_EVERY - 1)) ==> (out.should_sample == 1u8 && out.next_skip == 0),
        (probed && 0 <= skip && skip < RENDERER_VRAM_SAMPLE_EVERY - 1) ==> (out.should_sample == 0u8 && out.next_skip == skip + 1),
))]
pub const fn renderer_vram_cadence_step(probed: bool, skip: i32) -> VramCadenceOut {
    if !probed || skip < 0 || skip >= RENDERER_VRAM_SAMPLE_EVERY - 1 {
        VramCadenceOut {
            next_skip: 0,
            should_sample: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        VramCadenceOut {
            next_skip: skip + 1,
            should_sample: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Clamp `AlloyWind.PointSources` count to `[0, RENDERER_MAX_WIND_UNIFORMS]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= RENDERER_MAX_WIND_UNIFORMS,
        count <= 0 ==> r == 0,
        count >= RENDERER_MAX_WIND_UNIFORMS ==> r == RENDERER_MAX_WIND_UNIFORMS,
        (0 <= count && count <= RENDERER_MAX_WIND_UNIFORMS) ==> r == count,
))]
pub const fn renderer_clamp_wind_count(count: i32) -> i32 {
    if count <= 0 {
        0
    } else if count > RENDERER_MAX_WIND_UNIFORMS {
        RENDERER_MAX_WIND_UNIFORMS
    } else {
        count
    }
}

// ===========================================================================
// 5. Float Sanitization & Scale Clamping (External to Verus)
// ===========================================================================

/// Return `v` if finite, else `fallback`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn renderer_sanitize_f32(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Convert a float extent (e.g. `CamViewW`) safely to `[0, RENDERER_MAX_TARGET_EXTENT]`, rejecting NaN/Inf/negative.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn renderer_float_extent_to_i32(v: f32) -> i32 {
    if !v.is_finite() || v <= 0.0 {
        return 0;
    }
    if v >= RENDERER_MAX_TARGET_EXTENT as f32 {
        return RENDERER_MAX_TARGET_EXTENT;
    }
    renderer_clamp_extent(v as i32)
}

/// Scale a display dimension by a render scale clamped to `[RENDERER_SCALE_MIN, RENDERER_SCALE_MAX]`,
/// returning a dimension in `[1, RENDERER_MAX_TARGET_EXTENT]` (never zero or negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn renderer_scale_render_size(display: i32, scale: f32) -> i32 {
    let clamped_disp = renderer_clamp_render_dim(display);
    let safe_scale = if scale.is_finite() {
        clamp_f32(scale, RENDERER_SCALE_MIN, RENDERER_SCALE_MAX)
    } else {
        1.0
    };
    let scaled = round_ties_even_f32((clamped_disp as f32) * safe_scale);
    if !scaled.is_finite() || scaled <= 1.0 {
        1
    } else if scaled >= RENDERER_MAX_TARGET_EXTENT as f32 {
        RENDERER_MAX_TARGET_EXTENT
    } else {
        renderer_clamp_render_dim(scaled as i32)
    }
}

/// NaN-safe area-light settle detector (`AlloyRenderer.ProbeLightSettled`).
/// Rejects non-finite light inputs without latching NaN into `was`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn renderer_probe_light_settle(
    lx: f32,
    ly: f32,
    lz: f32,
    was_x: f32,
    was_y: f32,
    was_z: f32,
    has_sky: bool,
) -> ProbeSettleOut {
    if !lx.is_finite() || !ly.is_finite() || !lz.is_finite() {
        return ProbeSettleOut {
            next_x: renderer_sanitize_f32(was_x, 0.0),
            next_y: renderer_sanitize_f32(was_y, 0.0),
            next_z: renderer_sanitize_f32(was_z, 0.0),
            settled: 0,
            sanitized: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let wx = renderer_sanitize_f32(was_x, 0.0);
    let wy = renderer_sanitize_f32(was_y, 0.0);
    let wz = renderer_sanitize_f32(was_z, 0.0);
    let dx = lx - wx;
    let dy = ly - wy;
    let dz = lz - wz;
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let bright = max_f32(lx, max_f32(ly, lz));
    let settled = dist_sq < RENDERER_PROBE_SETTLE_EPS_SQ && (has_sky || bright > RENDERER_PROBE_DARK_FLOOR);
    ProbeSettleOut {
        next_x: lx,
        next_y: ly,
        next_z: lz,
        settled: u8::from(settled),
        sanitized: 0,
        _pad0: 0,
        _pad1: 0,
    }
}
