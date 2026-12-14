//! Latency pacing (`VkBackend.Latency`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// Choose at most one low-latency extension from the device's vendor and verified extension/feature
/// matrix (`VkBackend.PickLowLatency`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == LOW_LATENCY_NONE || r == LOW_LATENCY_NV2 || r == LOW_LATENCY_AMD,
        r == LOW_LATENCY_NV2 ==> (has_nv_ext && has_present_id_ext && has_present_id_feature),
        r == LOW_LATENCY_AMD ==> (has_amd_ext && has_amd_feature),
        (vendor_id == VENDOR_AMD && has_amd_ext && has_amd_feature) ==> r == LOW_LATENCY_AMD,
        (vendor_id == VENDOR_NVIDIA && has_nv_ext && has_present_id_ext && has_present_id_feature) ==> r == LOW_LATENCY_NV2,
        (!(has_nv_ext && has_present_id_ext && has_present_id_feature) && !(has_amd_ext && has_amd_feature)) ==> r == LOW_LATENCY_NONE,
))]
pub const fn vk_pick_low_latency(
    vendor_id: u32,
    has_nv_ext: bool,
    has_present_id_ext: bool,
    has_present_id_feature: bool,
    has_amd_ext: bool,
    has_amd_feature: bool,
) -> u8 {
    let nv_ok = has_nv_ext && has_present_id_ext && has_present_id_feature;
    let amd_ok = has_amd_ext && has_amd_feature;
    if vendor_id == VENDOR_AMD {
        if amd_ok {
            LOW_LATENCY_AMD
        } else if nv_ok {
            LOW_LATENCY_NV2
        } else {
            LOW_LATENCY_NONE
        }
    } else if nv_ok {
        LOW_LATENCY_NV2
    } else if amd_ok {
        LOW_LATENCY_AMD
    } else {
        LOW_LATENCY_NONE
    }
}

/// Next strictly increasing non-zero `VkPresentIdKHR` value (`VkBackend.NextPresentId`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        frame_id > last_present_id ==> r == frame_id,
        (frame_id <= last_present_id && last_present_id < u64::MAX) ==> r == last_present_id + 1,
        last_present_id < u64::MAX ==> r > last_present_id,
))]
pub const fn vk_next_present_id(frame_id: u64, last_present_id: u64) -> u64 {
    if frame_id > last_present_id {
        frame_id
    } else if last_present_id < u64::MAX {
        last_present_id + 1
    } else {
        u64::MAX
    }
}

/// Next monotonically non-decreasing non-zero `VkLatencySubmissionPresentIdNV` value
/// (`VkBackend.NextSubmitPresentId`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        r >= last_submit_id,
        (frame_id >= last_submit_id && frame_id > 0) ==> r == frame_id,
))]
pub const fn vk_next_submit_present_id(frame_id: u64, last_submit_id: u64) -> u64 {
    if frame_id >= last_submit_id && frame_id > 0 {
        frame_id
    } else if last_submit_id > 1 {
        last_submit_id
    } else {
        1
    }
}

/// Minimum frame interval in microseconds for an FPS cap (`0` = uncapped).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_fps == 0 ==> r == 0,
        max_fps > 0 ==> r == 1_000_000u32 / max_fps,
))]
pub const fn vk_min_interval_us(max_fps: u32) -> u32 {
    if max_fps == 0 {
        0
    } else {
        1_000_000u32 / max_fps
    }
}

/// Fold one completed `VkLatencyTimingsFrameReportNV` into period accumulators without
/// double-counting, underflowing queue wait, or mixing pre-toggle frames
/// (`VkBackend.AccumulateNvTimingReport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(accepted =>
    ensures
        (present_id == 0 || present_id <= old(acc).last_present_id || present_id <= min_present_id
            || sim_start_us == 0 || gpu_end_us <= sim_start_us) ==> (
            !accepted
                && final(acc).last_present_id == old(acc).last_present_id
                && final(acc).render_us_sum == old(acc).render_us_sum
                && final(acc).queue_us_sum == old(acc).queue_us_sum
                && final(acc).sample_count == old(acc).sample_count
        ),
        accepted ==> (
            final(acc).last_present_id == present_id
                && final(acc).last_present_id > old(acc).last_present_id
                && final(acc).last_present_id > min_present_id
                && final(acc).render_us_sum >= old(acc).render_us_sum
                && final(acc).queue_us_sum >= old(acc).queue_us_sum
                && (old(acc).sample_count < i32::MAX ==> final(acc).sample_count == old(acc).sample_count + 1)
        ),
))]
pub fn vk_accumulate_nv_timing(
    present_id: u64,
    sim_start_us: u64,
    render_submit_end_us: u64,
    gpu_start_us: u64,
    gpu_end_us: u64,
    min_present_id: u64,
    acc: &mut NvTimingAccum,
) -> bool {
    if present_id == 0 || present_id <= acc.last_present_id || present_id <= min_present_id {
        return false;
    }
    if sim_start_us == 0 || gpu_end_us <= sim_start_us {
        return false;
    }
    let render_us = gpu_end_us - sim_start_us;
    let queue_us = if render_submit_end_us > 0 && gpu_start_us > render_submit_end_us {
        gpu_start_us - render_submit_end_us
    } else {
        0
    };
    acc.last_present_id = present_id;
    acc.render_us_sum = if acc.render_us_sum <= u64::MAX - render_us {
        acc.render_us_sum + render_us
    } else {
        u64::MAX
    };
    acc.queue_us_sum = if acc.queue_us_sum <= u64::MAX - queue_us {
        acc.queue_us_sum + queue_us
    } else {
        u64::MAX
    };
    if acc.sample_count < i32::MAX {
        acc.sample_count += 1;
    }
    true
}

/// Decide the render-thread action when syncing the `alloy.lowlatency` knob (`VkBackend.SyncLowLatency`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == LAT_SYNC_NOP || r == LAT_SYNC_MARK_SWAP_STALE || r == LAT_SYNC_APPLY_NV_MODE || r == LAT_SYNC_SEND_AMD_OFF,
        kind == LOW_LATENCY_NONE ==> r == LAT_SYNC_NOP,
        (kind == LOW_LATENCY_NV2 && !has_swapchain) ==> r == LAT_SYNC_NOP,
        (kind == LOW_LATENCY_NV2 && has_swapchain && enabled && !swapchain_armed) ==> r == LAT_SYNC_MARK_SWAP_STALE,
        (kind == LOW_LATENCY_AMD && !enabled && applied_mode == 1) ==> r == LAT_SYNC_SEND_AMD_OFF,
))]
pub const fn vk_latency_sync_plan(
    kind: u8,
    enabled: bool,
    has_swapchain: bool,
    swapchain_armed: bool,
    applied_mode: i32,
) -> u8 {
    if kind == LOW_LATENCY_NONE {
        return LAT_SYNC_NOP;
    }
    if kind == LOW_LATENCY_NV2 {
        if !has_swapchain {
            return LAT_SYNC_NOP;
        }
        if enabled && !swapchain_armed {
            return LAT_SYNC_MARK_SWAP_STALE;
        }
        let want = if enabled { 1 } else { 0 };
        if swapchain_armed && applied_mode != want {
            return LAT_SYNC_APPLY_NV_MODE;
        }
        return LAT_SYNC_NOP;
    }
    if kind == LOW_LATENCY_AMD && !enabled && applied_mode == 1 {
        LAT_SYNC_SEND_AMD_OFF
    } else {
        LAT_SYNC_NOP
    }
}

/// Compute state updates after `vkSetLatencySleepModeNV` succeeds (`VkBackend.ApplyNvSleepMode`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.new_applied_mode == (if enabled { 1i32 } else { 0i32 }),
        r.reset_timings == 0 || r.reset_timings == 1,
        (applied_mode != -1 && applied_mode != r.new_applied_mode) <==> r.reset_timings == 1,
        r.reset_timings == 1 ==> r.new_min_present_id == frame_id,
))]
pub const fn vk_latency_nv_mode_applied(
    applied_mode: i32,
    enabled: bool,
    frame_id: u64,
) -> NvModeApplied {
    let want = if enabled { 1 } else { 0 };
    let changed = applied_mode != -1 && applied_mode != want;
    NvModeApplied {
        new_min_present_id: if changed { frame_id } else { 0 },
        new_applied_mode: want,
        reset_timings: if changed { 1 } else { 0 },
        _pad: [0; 3],
    }
}

/// Plan NV simulation-end & render-submit-start markers (`VkBackend.BeginRenderSubmit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !nv_swap_armed ==> (r.emit_sim_end == 0 && r.emit_render_start == 0),
        nv_swap_armed ==> (r.new_in_sim == 0 && r.new_in_render == 1),
        (nv_swap_armed && in_sim) ==> (r.emit_sim_end == 1 && r.sim_end_id == frame_id),
        (nv_swap_armed && !in_render) ==> r.emit_render_start == 1,
        (nv_swap_armed && in_render) ==> r.emit_render_start == 0,
))]
pub const fn vk_latency_begin_render_submit(
    nv_swap_armed: bool,
    in_sim: bool,
    in_render: bool,
    frame_id: u64,
    last_present_id: u64,
) -> BeginRenderSubmitPlan {
    if !nv_swap_armed {
        return BeginRenderSubmitPlan {
            sim_end_id: 0,
            new_frame_id: frame_id,
            emit_sim_end: 0,
            emit_render_start: 0,
            new_in_sim: if in_sim { 1 } else { 0 },
            new_in_render: if in_render { 1 } else { 0 },
            _pad: [0; 4],
        };
    }
    let emit_sim_end = if in_sim { 1u8 } else { 0u8 };
    let sim_end_id = if in_sim { frame_id } else { 0u64 };
    let next_fid = if !in_sim && !in_render {
        vk_next_present_id(frame_id, last_present_id)
    } else {
        frame_id
    };
    let emit_render_start = if !in_render { 1u8 } else { 0u8 };
    BeginRenderSubmitPlan {
        sim_end_id,
        new_frame_id: next_fid,
        emit_sim_end,
        emit_render_start,
        new_in_sim: 0,
        new_in_render: 1,
        _pad: [0; 4],
    }
}

/// Plan pre-present markers and `VkPresentIdKHR` (`VkBackend.BeforeQueuePresent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.action == LAT_BEFORE_NONE || r.action == LAT_BEFORE_AMD_PRESENT || r.action == LAT_BEFORE_NV_PRESENT_START,
        r.action == LAT_BEFORE_NV_PRESENT_START ==> (r.present_id >= 1 && r.new_frame_id == r.present_id),
        r.action != LAT_BEFORE_NV_PRESENT_START ==> r.present_id == 0,
        r.action == LAT_BEFORE_AMD_PRESENT ==> r.new_amd_input_sent == 0,
))]
pub const fn vk_latency_before_present(
    kind: u8,
    enabled: bool,
    amd_input_sent: bool,
    nv_swap_armed: bool,
    frame_id: u64,
    last_present_id: u64,
) -> BeforePresentPlan {
    if kind == LOW_LATENCY_AMD && enabled && amd_input_sent {
        return BeforePresentPlan {
            present_id: 0,
            new_frame_id: frame_id,
            action: LAT_BEFORE_AMD_PRESENT,
            new_amd_input_sent: 0,
            _pad: [0; 6],
        };
    }
    if nv_swap_armed {
        let pid = vk_next_present_id(frame_id, last_present_id);
        return BeforePresentPlan {
            present_id: pid,
            new_frame_id: pid,
            action: LAT_BEFORE_NV_PRESENT_START,
            new_amd_input_sent: if amd_input_sent { 1 } else { 0 },
            _pad: [0; 6],
        };
    }
    BeforePresentPlan {
        present_id: 0,
        new_frame_id: frame_id,
        action: LAT_BEFORE_NONE,
        new_amd_input_sent: if amd_input_sent { 1 } else { 0 },
        _pad: [0; 6],
    }
}

/// Plan post-present marker, `last_present_id` advance, and periodic timing poll
/// (`VkBackend.AfterQueuePresent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (vk_result == VK_SUCCESS || vk_result == VK_SUBOPTIMAL_KHR) <==> r.presented == 1,
        (present_id != 0 && nv_swap_armed) <==> r.emit_present_end == 1,
        (present_id != 0 && r.presented == 1) ==> r.new_last_present_id == present_id,
        !(present_id != 0 && r.presented == 1) ==> r.new_last_present_id == last_present_id,
        r.poll_timings == 1 ==> (r.presented == 1 && nv_swap_armed && can_timings),
))]
pub const fn vk_latency_after_present(
    nv_swap_armed: bool,
    can_timings: bool,
    present_id: u64,
    vk_result: i32,
    last_present_id: u64,
    poll_tick: i32,
) -> AfterPresentPlan {
    let presented = vk_result == VK_SUCCESS || vk_result == VK_SUBOPTIMAL_KHR;
    let new_last_id = if present_id != 0 && presented {
        present_id
    } else {
        last_present_id
    };
    let emit_present_end = if present_id != 0 && nv_swap_armed {
        1u8
    } else {
        0u8
    };
    let (new_tick, poll_timings) = if presented && nv_swap_armed && can_timings {
        let next_tick = if poll_tick < i32::MAX {
            poll_tick + 1
        } else {
            0
        };
        (next_tick, if (next_tick & 31) == 0 { 1u8 } else { 0u8 })
    } else {
        (poll_tick, 0u8)
    };
    AfterPresentPlan {
        new_last_present_id: new_last_id,
        new_poll_tick: new_tick,
        presented: if presented { 1 } else { 0 },
        emit_present_end,
        poll_timings,
        _pad: 0,
    }
}

/// Plan post-present low-latency sleep & next frame ID (`VkBackend.LowLatencySleep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.action == LAT_SLEEP_NOP
            || r.action == LAT_SLEEP_NV_SIM_ONLY
            || r.action == LAT_SLEEP_NV_SLEEP_AND_SIM
            || r.action == LAT_SLEEP_AMD_INPUT,
        (!swap_ready || !presented_since_sleep || kind == LOW_LATENCY_NONE) ==> r.action == LAT_SLEEP_NOP,
        (r.action == LAT_SLEEP_NV_SIM_ONLY || r.action == LAT_SLEEP_NV_SLEEP_AND_SIM) ==> r.new_frame_id >= 1,
        r.action == LAT_SLEEP_NV_SLEEP_AND_SIM ==> (sleep_val < u64::MAX ==> r.next_sleep_val == sleep_val + 1),
))]
pub const fn vk_latency_sleep_plan(
    kind: u8,
    low_latency: bool,
    swap_ready: bool,
    swapchain_armed: bool,
    nv_sleep_active: bool,
    presented_since_sleep: bool,
    frame_id: u64,
    last_present_id: u64,
    sleep_val: u64,
) -> SleepPlan {
    if kind == LOW_LATENCY_NONE || !swap_ready || !presented_since_sleep {
        return SleepPlan {
            new_frame_id: frame_id,
            next_sleep_val: sleep_val,
            action: LAT_SLEEP_NOP,
            _pad: [0; 7],
        };
    }
    if kind == LOW_LATENCY_NV2 {
        if !swapchain_armed {
            return SleepPlan {
                new_frame_id: frame_id,
                next_sleep_val: sleep_val,
                action: LAT_SLEEP_NOP,
                _pad: [0; 7],
            };
        }
        let bumped = if frame_id < u64::MAX {
            frame_id + 1
        } else {
            u64::MAX
        };
        let next_fid = vk_next_present_id(bumped, last_present_id);
        let next_sleep = if sleep_val < u64::MAX {
            sleep_val + 1
        } else {
            u64::MAX
        };
        return SleepPlan {
            new_frame_id: next_fid,
            next_sleep_val: if nv_sleep_active { next_sleep } else { sleep_val },
            action: if nv_sleep_active {
                LAT_SLEEP_NV_SLEEP_AND_SIM
            } else {
                LAT_SLEEP_NV_SIM_ONLY
            },
            _pad: [0; 7],
        };
    }
    if low_latency && kind == LOW_LATENCY_AMD {
        let next_fid = if frame_id < u64::MAX {
            frame_id + 1
        } else {
            u64::MAX
        };
        return SleepPlan {
            new_frame_id: next_fid,
            next_sleep_val: sleep_val,
            action: LAT_SLEEP_AMD_INPUT,
            _pad: [0; 7],
        };
    }
    SleepPlan {
        new_frame_id: frame_id,
        next_sleep_val: sleep_val,
        action: LAT_SLEEP_NOP,
        _pad: [0; 7],
    }
}
