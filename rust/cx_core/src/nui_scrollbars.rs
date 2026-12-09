//! Verus-verified NUI scrollbar thumb sizing, smooth wheel glide, and
//! auto-hide / hover-fade state machines
//! (`managed/Services/Nui/NuiScrollbars.cs`, `managed/Services/Nui/NuiScrollbarHide.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// `nk_widget_state` ACTIVED bit (`NuiScrollbars.StateActived`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_ACTIVED: u32 = 0x20;

/// Exponential smooth-scroll time constant in seconds (~63% step in 60ms).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLIDE_TAU: f32 = 0.06;

/// Linear fade-in duration in seconds (`NuiScrollbarHide.FadeIn`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FADE_IN_SECS: f32 = 0.12;

/// Linear fade-out duration in seconds (`NuiScrollbarHide.FadeOut`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FADE_OUT_SECS: f32 = 0.35;

/// Unseen scrollbar slot idle expiration in nanoseconds (0.5 s).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_IDLE_NS: u64 = 500_000_000;

/// Smooth glide slot count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GLIDE_SLOTS: usize = 8;

/// Hover fade slot count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FADE_SLOTS: usize = 16;

/// Highest known `nk_command_type` (`NK_COMMAND_CUSTOM`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_CMD_LAST_TYPE: i32 = 18;

/// Per-scrollbar smooth wheel glide slot.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GlideSlot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub cur: f32,
    pub dest: f32,
    pub axis: i32,
    pub seen_ns: u64,
    pub live: bool,
}

/// Per-scrollbar hover fade slot.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FadeSlot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub alpha: f32,
    pub axis: i32,
    pub seen_ns: u64,
}

/// Classify how many `NkColor` values live in an `nk_command` of `cmd_type`:
/// `1` for stroke/fill primitives & images, `4` for multicolor rect (`6`), `2` for text (`16`),
/// `0` for `NOP` (`0`), `SCISSOR` (`1`), `CUSTOM` (`18`), or `-1` when unknown.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        cmd_type == 6 ==> r == 4,
        cmd_type == 16 ==> r == 2,
        (cmd_type == 0 || cmd_type == 1 || cmd_type == 18) ==> r == 0,
        (cmd_type < 0 || cmd_type > NK_CMD_LAST_TYPE) ==> r == -1,
        (cmd_type >= 2 && cmd_type <= 17 && cmd_type != 6 && cmd_type != 16) ==> r == 1,
        r == -1 || r == 0 || r == 1 || r == 2 || r == 4,
))]
pub const fn nk_cmd_color_count(cmd_type: i32) -> i32 {
    if cmd_type < 0 || cmd_type > NK_CMD_LAST_TYPE {
        -1
    } else if cmd_type == 0 || cmd_type == 1 || cmd_type == 18 {
        0
    } else if cmd_type == 6 {
        4
    } else if cmd_type == 16 {
        2
    } else {
        1
    }
}

/// Select an existing matching idle-active glide slot or evict the oldest slot (index only,
/// separating pure slot-selection proof from float matching).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        GLIDE_SLOTS == 8,
    ensures
        idx < GLIDE_SLOTS,
))]
pub fn choose_evict_index(seen: &[u64; GLIDE_SLOTS]) -> usize {
    let mut free: usize = 0;
    let mut oldest: u64 = u64::MAX;
    let mut i: usize = 0;
    while i < GLIDE_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= GLIDE_SLOTS,
                free < GLIDE_SLOTS,
            ]);
            verus_builtin::decreases(GLIDE_SLOTS - i);
        });
        if seen[i] < oldest {
            oldest = seen[i];
            free = i;
        }
        i += 1;
    }
    free
}

/// Choose the oldest fade slot index to reuse when no live fade slot matches.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        FADE_SLOTS == 16,
    ensures
        idx < FADE_SLOTS,
))]
pub fn choose_fade_evict_index(seen: &[u64; FADE_SLOTS]) -> usize {
    let mut free: usize = 0;
    let mut oldest: u64 = u64::MAX;
    let mut i: usize = 0;
    while i < FADE_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= FADE_SLOTS,
                free < FADE_SLOTS,
            ]);
            verus_builtin::decreases(FADE_SLOTS - i);
        });
        if seen[i] < oldest {
            oldest = seen[i];
            free = i;
        }
        i += 1;
    }
    free
}

/// Split 64 bits representing two packed `f32` values into low and high 32-bit patterns.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == (bits & 0xFFFF_FFFF) as u32,
        r.1 == (bits >> 32) as u32,
))]
pub const fn unpack_f32_pair_bits(bits: u64) -> (u32, u32) {
    ((bits & 0xFFFF_FFFF) as u32, (bits >> 32) as u32)
}

/// IEEE-754 single-precision floor matching `MathF.Floor` in `#![no_std]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn floor_f32(x: f32) -> f32 {
    if !x.is_finite() || x >= 8_388_608.0 || x <= -8_388_608.0 {
        return x;
    }
    let trunc = (x as i32) as f32;
    if x < trunc { trunc - 1.0 } else { trunc }
}

/// Unpack a SysV XMM `f64` argument carrying two packed `f32` values (`(x, y)` or `(w, h)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn unpack_f32_pair(d: f64) -> (f32, f32) {
    let (lo, hi) = unpack_f32_pair_bits(d.to_bits());
    (f32::from_bits(lo), f32::from_bits(hi))
}

/// Compute 8-byte aligned next offset matching `nk_command_buffer_push`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        mem_ptr as int + allocated as int + 7 <= u64::MAX as int,
    ensures
        r >= allocated,
        r <= allocated + 7,
))]
pub const fn aligned_cmd_offset(mem_ptr: u64, allocated: u64) -> u64 {
    let sum = mem_ptr + allocated + 7;
    let aligned = sum - (sum % 8);
    aligned - mem_ptr
}

/// Scale an 8-bit color alpha channel by `alpha` (`[0, 1]`), matching C# `(byte)(a * alpha + 0.5f)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn scale_alpha_u8(a: u8, alpha: f32) -> u8 {
    let v = (a as f32) * alpha + 0.5f32;
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        v as u8
    }
}

/// Upstream nuklear auto-hide guard: true when content fits within the track along `axis`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn fits(axis: i32, w: f32, h: f32, target: f32) -> bool {
    if axis == 0 {
        target <= if h > 0.0 { h } else { 0.0 }
    } else {
        let two_h = 2.0 * if h > 1.0 { h } else { 1.0 };
        target <= if w > two_h { w } else { two_h }
    }
}

/// Grow an undersized thumb rect in place and re-cut the two page-click rects around it.
/// Returns `Some((start, span, len))` if grown.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn grow_thumb(
    knob_thumb: f32,
    s: &[f32; 4],
    c: &mut [f32; 4],
    e0: &mut [f32; 4],
    e1: &mut [f32; 4],
    p: usize,
    l: usize,
    offset: f32,
    target: f32,
    range: f32,
) -> Option<(f32, f32, f32)> {
    if knob_thumb <= 0.0 || range <= 0.0 || target <= 0.0 {
        return None;
    }
    let pad = c[p] - s[p] - (offset / target) * s[l];
    let inner = s[l] - 2.0 * pad;
    let thick_idx = if l == 3 { 2 } else { 3 };
    let len = (knob_thumb * c[thick_idx]).min(inner);
    if c[l] >= len || inner <= 0.0 {
        return None;
    }
    let start = s[p] + pad;
    let span = inner - len;
    let frac = (offset / range).clamp(0.0, 1.0);
    c[p] = start + frac * span;
    c[l] = len;
    e0[l] = (c[p] - s[p]).max(0.0);
    e1[p] = c[p] + len;
    e1[l] = (s[p] + s[l] - e1[p]).max(0.0);
    Some((start, span, len))
}

/// Find or reset a glide slot matching track `[x, y, w, h]` and `axis`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn acquire_glide_slot(
    slots: &mut [GlideSlot; GLIDE_SLOTS],
    s: &[f32; 4],
    axis: i32,
    now_ns: u64,
) -> usize {
    let mut i = 0;
    while i < GLIDE_SLOTS {
        let g = &mut slots[i];
        if g.axis == axis
            && g.x == s[0]
            && g.y == s[1]
            && g.w == s[2]
            && g.h == s[3]
            && now_ns.saturating_sub(g.seen_ns) < SLOT_IDLE_NS
        {
            if !g.live {
                g.seen_ns = now_ns;
            }
            return i;
        }
        i += 1;
    }
    let seen = [
        slots[0].seen_ns,
        slots[1].seen_ns,
        slots[2].seen_ns,
        slots[3].seen_ns,
        slots[4].seen_ns,
        slots[5].seen_ns,
        slots[6].seen_ns,
        slots[7].seen_ns,
    ];
    let free = choose_evict_index(&seen);
    slots[free] = GlideSlot {
        x: s[0],
        y: s[1],
        w: s[2],
        h: s[3],
        cur: 0.0,
        dest: 0.0,
        axis,
        seen_ns: now_ns,
        live: false,
    };
    free
}

/// Advance one frame of smooth scroll glide (exponential decay, snap inside 0.5 px).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glide_advance(g: &mut GlideSlot, range: f32, now_ns: u64) -> f32 {
    glide_advance_scaled(g, range, now_ns, 1.0)
}

/// Advance one frame of smooth scroll glide scaled by `rate_scale` (`1.0` Full, `2.0` Crisp, `<= 0.0` instant snap).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glide_advance_scaled(g: &mut GlideSlot, range: f32, now_ns: u64, rate_scale: f32) -> f32 {
    let dt_secs = ((now_ns.saturating_sub(g.seen_ns)) as f64) * 1e-9;
    let dt = dt_secs.clamp(0.0, 0.1);
    g.seen_ns = now_ns;
    let max_dest = if range > 0.0 { range } else { 0.0 };
    g.dest = g.dest.clamp(0.0, max_dest);
    if rate_scale <= 0.0 {
        g.cur = g.dest;
        g.live = false;
        return g.cur;
    }
    let tau = (GLIDE_TAU as f64) / (rate_scale as f64);
    let factor = (1.0 - crate::sound_core::exp_f64(-dt / tau)) as f32;
    g.cur += (g.dest - g.cur) * factor;
    if (g.dest - g.cur).abs() < 0.5 {
        g.cur = g.dest;
        g.live = false;
    }
    g.cur
}

/// Find or allocate a fade slot matching `(x, y, w, h, axis)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn acquire_fade_slot(
    slots: &mut [FadeSlot; FADE_SLOTS],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    axis: i32,
    now_ns: u64,
) -> usize {
    let mut i = 0;
    while i < FADE_SLOTS {
        let f = &slots[i];
        if f.seen_ns != 0
            && f.axis == axis
            && f.x == x
            && f.y == y
            && f.w == w
            && f.h == h
            && now_ns.saturating_sub(f.seen_ns) < SLOT_IDLE_NS
        {
            return i;
        }
        i += 1;
    }
    let mut seen = [0u64; FADE_SLOTS];
    let mut k = 0;
    while k < FADE_SLOTS {
        seen[k] = slots[k].seen_ns;
        k += 1;
    }
    let free = choose_fade_evict_index(&seen);
    slots[free] = FadeSlot {
        x,
        y,
        w,
        h,
        alpha: 0.0,
        axis,
        seen_ns: 0,
    };
    free
}

/// Advance linear hover-bar fade alpha for one frame.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fade_advance(f: &mut FadeSlot, wanted: bool, now_ns: u64) -> f32 {
    fade_advance_scaled(f, wanted, now_ns, 1.0)
}

/// Advance linear hover-bar fade alpha scaled by `dur_scale` (`1.0` Full, `0.5` Crisp, `<= 0.0` instant snap).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fade_advance_scaled(f: &mut FadeSlot, wanted: bool, now_ns: u64, dur_scale: f32) -> f32 {
    if dur_scale <= 0.0 {
        f.seen_ns = now_ns;
        f.alpha = if wanted { 1.0 } else { 0.0 };
        return f.alpha;
    }
    if f.seen_ns == 0 {
        f.alpha = if wanted { 1.0 } else { 0.0 };
    }
    let dt = if f.seen_ns == 0 {
        0.0
    } else {
        (((now_ns.saturating_sub(f.seen_ns)) as f64) * 1e-9).clamp(0.0, 0.1) as f32
    };
    f.seen_ns = now_ns;
    if wanted {
        f.alpha = (f.alpha + dt / (FADE_IN_SECS * dur_scale)).min(1.0);
    } else {
        f.alpha = (f.alpha - dt / (FADE_OUT_SECS * dur_scale)).max(0.0);
    }
    f.alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_advance_handles_negative_range_without_panic() {
        let mut slot = GlideSlot {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 100.0,
            cur: 20.0,
            dest: 50.0,
            axis: 1,
            seen_ns: 0,
            live: true,
        };
        let _ = glide_advance(&mut slot, -10.0, 16_000_000);
        assert_eq!(slot.dest, 0.0);
    }

    #[test]
    fn glide_and_fade_respect_motion_scaling() {
        let mut full = GlideSlot { cur: 0.0, dest: 100.0, seen_ns: 0, live: true, ..Default::default() };
        let mut crisp = full;
        let mut off = full;
        let f_pos = glide_advance_scaled(&mut full, 500.0, 16_000_000, 1.0);
        let c_pos = glide_advance_scaled(&mut crisp, 500.0, 16_000_000, 2.0);
        let o_pos = glide_advance_scaled(&mut off, 500.0, 16_000_000, 0.0);
        assert!(c_pos > f_pos, "Crisp (2x) converges faster than Full (1x)");
        assert_eq!(o_pos, 100.0);
        assert!(!off.live);

        let mut f_full = FadeSlot::default();
        let mut f_crisp = FadeSlot::default();
        let mut f_off = FadeSlot::default();
        assert_eq!(fade_advance_scaled(&mut f_full, false, 1_000_000_000, 1.0), 0.0);
        assert_eq!(fade_advance_scaled(&mut f_crisp, false, 1_000_000_000, 0.5), 0.0);
        assert_eq!(fade_advance_scaled(&mut f_off, false, 1_000_000_000, 0.0), 0.0);
        let a_full = fade_advance_scaled(&mut f_full, true, 1_030_000_000, 1.0);
        let a_crisp = fade_advance_scaled(&mut f_crisp, true, 1_030_000_000, 0.5);
        let a_off = fade_advance_scaled(&mut f_off, true, 1_030_000_000, 0.0);
        assert!(a_crisp > a_full, "Crisp (0.5x duration) fades in faster than Full");
        assert_eq!(a_off, 1.0, "Off snaps fade alpha immediately");
    }
}
