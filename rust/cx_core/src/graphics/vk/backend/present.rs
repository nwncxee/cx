//! Present, swapchain, resize, and screen (`VkBackend.Present`, `VkBackend.Screen`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// Map engine swap interval (`0` off, `< 0` adaptive, `> 0` vsync) to `VkPresentModeKHR`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        interval == 0 ==> r == VK_PRESENT_MODE_IMMEDIATE,
        interval < 0 ==> r == VK_PRESENT_MODE_FIFO_RELAXED,
        interval > 0 ==> r == VK_PRESENT_MODE_FIFO,
))]
pub const fn vk_present_mode_for_interval(interval: i32) -> i32 {
    if interval == 0 {
        VK_PRESENT_MODE_IMMEDIATE
    } else if interval < 0 {
        VK_PRESENT_MODE_FIFO_RELAXED
    } else {
        VK_PRESENT_MODE_FIFO
    }
}

/// Select the actual surface present mode with Mailbox fallback for Immediate and FIFO universal
/// fallback (`VkBackend.MakeSwapchain`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        has_want ==> r == want,
        (!has_want && want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox) ==> r == VK_PRESENT_MODE_MAILBOX,
        (!has_want && !(want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox)) ==> r == VK_PRESENT_MODE_FIFO,
))]
pub const fn vk_select_present_mode(want: i32, has_want: bool, has_mailbox: bool) -> i32 {
    if has_want {
        want
    } else if want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox {
        VK_PRESENT_MODE_MAILBOX
    } else {
        VK_PRESENT_MODE_FIFO
    }
}

/// Whether a swapchain create error holds for the session (`VkBackend.CreateRefusalHolds`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (waits >= SWAP_MAX_WAITS || !spec_is_transient_create_err(vk_result)),
))]
pub const fn vk_create_refusal_holds(vk_result: i32, waits: i32) -> bool {
    waits >= SWAP_MAX_WAITS
        || !(vk_result == VK_ERROR_NATIVE_WINDOW_IN_USE_KHR
            || vk_result == VK_ERROR_SURFACE_LOST_KHR
            || vk_result == VK_ERROR_OUT_OF_DATE_KHR)
}

/// Whether the existing swapchain still satisfies `(want_mode, want_w, want_h)`
/// (`VkBackend.ChainFits`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (live && !stale && have_mode == want_mode && (dictated || (have_w == want_w && have_h == want_h))),
))]
pub const fn vk_chain_fits(
    live: bool,
    stale: bool,
    dictated: bool,
    have_mode: i32,
    have_w: i32,
    have_h: i32,
    want_mode: i32,
    want_w: i32,
    want_h: i32,
) -> bool {
    live && !stale && have_mode == want_mode && (dictated || (have_w == want_w && have_h == want_h))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        min_v <= max_v,
    ensures
        min_v <= r && r <= max_v,
))]
const fn clamp_i32_to_u32_range(want: i32, min_v: u32, max_v: u32) -> u32 {
    if want <= 0 {
        min_v
    } else {
        let u = want as u32;
        if u < min_v {
            min_v
        } else if u > max_v {
            max_v
        } else {
            u
        }
    }
}

/// Resolve swapchain extent from surface capabilities (`VkBackend.SurfaceExtent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (cur_w != u32::MAX) <==> (r.dictated == 1),
        (cur_w != u32::MAX) ==> (r.width == cur_w && r.height == cur_h),
        (cur_w == u32::MAX && min_w <= max_w) ==> (min_w <= r.width && r.width <= max_w),
        (cur_w == u32::MAX && min_h <= max_h) ==> (min_h <= r.height && r.height <= max_h),
        (r.width == 0 || r.height == 0) <==> (r.empty == 1),
))]
pub const fn vk_surface_extent(
    cur_w: u32,
    cur_h: u32,
    min_w: u32,
    min_h: u32,
    max_w: u32,
    max_h: u32,
    want_w: i32,
    want_h: i32,
) -> SurfaceExtentPlan {
    let dictated = cur_w != u32::MAX;
    let (w, h) = if dictated {
        (cur_w, cur_h)
    } else {
        let ew = if min_w <= max_w {
            clamp_i32_to_u32_range(want_w, min_w, max_w)
        } else {
            min_w
        };
        let eh = if min_h <= max_h {
            clamp_i32_to_u32_range(want_h, min_h, max_h)
        } else {
            min_h
        };
        (ew, eh)
    };
    let empty = if w == 0 || h == 0 { 1u8 } else { 0u8 };
    SurfaceExtentPlan {
        width: w,
        height: h,
        dictated: if dictated { 1 } else { 0 },
        empty,
        _pad: [0; 2],
    }
}

/// Swapchain image count clamped to `[min_image_count, max_image_count]` (with `0` meaning no
/// upper bound), aiming for `max(min_image_count + 1, desired)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_image_count != 0 ==> r <= max_image_count,
        (max_image_count == 0 && min_image_count < u32::MAX) ==> (r >= min_image_count + 1 && r >= desired),
        (max_image_count != 0 && min_image_count <= max_image_count) ==> r >= min_image_count,
))]
pub const fn vk_swapchain_image_count(
    min_image_count: u32,
    max_image_count: u32,
    desired: u32,
) -> u32 {
    let plus1 = if min_image_count < u32::MAX {
        min_image_count + 1
    } else {
        u32::MAX
    };
    let count = if plus1 > desired { plus1 } else { desired };
    if max_image_count != 0 && count > max_image_count {
        max_image_count
    } else {
        count
    }
}

/// Check surface usage flags for color attachment + transfer destination (`VkBackend.SurfaceRefusal`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == SURFACE_OK || r == SURFACE_NO_COLOR_ATTACHMENT || r == SURFACE_NO_TRANSFER_DST,
        ((usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) == 0) <==> (r == SURFACE_NO_COLOR_ATTACHMENT),
        ((usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) != 0 && (usage_flags & VK_IMAGE_USAGE_TRANSFER_DST_BIT) == 0)
            <==> (r == SURFACE_NO_TRANSFER_DST),
))]
pub const fn vk_surface_refusal(usage_flags: u32) -> u8 {
    if (usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) == 0 {
        SURFACE_NO_COLOR_ATTACHMENT
    } else if (usage_flags & VK_IMAGE_USAGE_TRANSFER_DST_BIT) == 0 {
        SURFACE_NO_TRANSFER_DST
    } else {
        SURFACE_OK
    }
}

/// Classify `vkQueuePresentKHR` return code (`VkBackend.ShowScreen`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == PRESENT_RESULT_OK || r == PRESENT_RESULT_STALE || r == PRESENT_RESULT_FAULT,
        vk_result == VK_SUCCESS <==> r == PRESENT_RESULT_OK,
        (vk_result == VK_ERROR_OUT_OF_DATE_KHR || vk_result == VK_SUBOPTIMAL_KHR) <==> r == PRESENT_RESULT_STALE,
))]
pub const fn vk_present_result_action(vk_result: i32) -> u8 {
    if vk_result == VK_ERROR_OUT_OF_DATE_KHR || vk_result == VK_SUBOPTIMAL_KHR {
        PRESENT_RESULT_STALE
    } else if vk_result == VK_SUCCESS {
        PRESENT_RESULT_OK
    } else {
        PRESENT_RESULT_FAULT
    }
}

/// Whether a `(VkFormat, VkColorSpaceKHR)` pair is an acceptable 8-bit UNORM sRGB-nonlinear
/// swapchain surface format (`VkBackend.PickFormat`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((vk_format == VK_FORMAT_B8G8R8A8_UNORM || vk_format == VK_FORMAT_R8G8B8A8_UNORM)
            && color_space == VK_COLOR_SPACE_SRGB_NONLINEAR),
))]
pub const fn vk_surface_format_ok(vk_format: i32, color_space: i32) -> bool {
    (vk_format == VK_FORMAT_B8G8R8A8_UNORM || vk_format == VK_FORMAT_R8G8B8A8_UNORM)
        && color_space == VK_COLOR_SPACE_SRGB_NONLINEAR
}

/// Flip GL bottom-up scissor rows `[y, y + h)` into top-down rows of an image `height` tall,
/// clipped at row `0` (`VkBackend.FlipRows`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.y >= 0 && r.h >= 0,
        (height >= 0 && y >= 0 && h >= 0 && (y as i64) + (h as i64) <= (height as i64)) ==> (
            r.y as int == (height as int) - ((y as int) + (h as int)) && r.h == h
        ),
        (height >= 0 && y >= 0 && h >= 0 && (y as i64) <= (height as i64) && (y as i64) + (h as i64) > (height as i64)) ==> (
            r.y == 0 && r.h as int == (height as int) - (y as int)
        ),
))]
pub const fn vk_flip_rows(height: i32, y: i32, h: i32) -> FlipRowsResult {
    let hi = height as i64;
    let yi = y as i64;
    let h_len = h as i64;
    let top_raw = hi - (yi + h_len);
    let top = if top_raw > 0 { top_raw } else { 0 };
    let out_h_raw = hi - yi - top;
    let out_h = if out_h_raw > 0 { out_h_raw } else { 0 };
    let out_y_i32 = if top > i32::MAX as i64 {
        i32::MAX
    } else {
        top as i32
    };
    let out_h_i32 = if out_h > i32::MAX as i64 {
        i32::MAX
    } else {
        out_h as i32
    };
    FlipRowsResult {
        y: out_y_i32,
        h: out_h_i32,
    }
}

/// Compute viewport rectangle with optional top-down Y flip (`VkBackend.Viewport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.x == x && r.w == w,
        flip_h == 0 ==> (r.y == y && r.h == h),
))]
pub const fn vk_viewport_flip(x: i32, y: i32, w: i32, h: i32, flip_h: i32) -> ViewportFlipI32 {
    if flip_h == 0 {
        ViewportFlipI32 { x, y, w, h }
    } else {
        let fy = (flip_h as i64) - (y as i64);
        let fh = -(h as i64);
        let fy_clamped = if fy > i32::MAX as i64 {
            i32::MAX
        } else if fy < i32::MIN as i64 {
            i32::MIN
        } else {
            fy as i32
        };
        let fh_clamped = if fh > i32::MAX as i64 {
            i32::MAX
        } else if fh < i32::MIN as i64 {
            i32::MIN
        } else {
            fh as i32
        };
        ViewportFlipI32 {
            x,
            y: fy_clamped,
            w,
            h: fh_clamped,
        }
    }
}

/// Advance resize-hold / wobble debounce counter (`VkBackend.SizeSettle.Held`).
/// Any change in `(a, b, c, d)` resets the streak to `1`; returns `true` once `SETTLE_FRAMES`
/// consecutive frames ask for the same size.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ready =>
    ensures
        final(s).want_a == a && final(s).want_b == b && final(s).want_c == c && final(s).want_d == d,
        (old(s).want_a != a || old(s).want_b != b || old(s).want_c != c || old(s).want_d != d) ==> (
            final(s).held == 1 && !ready
        ),
        ready <==> final(s).held >= SETTLE_FRAMES,
))]
pub fn vk_size_settle_step(s: &mut SizeSettleState, a: i32, b: i32, c: i32, d: i32) -> bool {
    if s.want_a != a || s.want_b != b || s.want_c != c || s.want_d != d {
        s.want_a = a;
        s.want_b = b;
        s.want_c = c;
        s.want_d = d;
        s.held = 0;
    }
    if s.held < i32::MAX {
        s.held += 1;
    }
    s.held >= SETTLE_FRAMES
}

/// Reset resize settle streak when the active context's own size is requested again
/// (`VkBackend.SizeSettle.Clear`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(s).held == 0,
))]
pub fn vk_size_settle_clear(s: &mut SizeSettleState) {
    s.held = 0;
}
