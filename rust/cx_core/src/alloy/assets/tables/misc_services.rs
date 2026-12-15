//! Verus-verified pure domain cores for the 3 closed `IExtenderService`s:
//! - `DebugStringService` (`managed/Alloy/DebugStringService.cs`): 10x14 grid clamping,
//!   `MaxStrings=128` / `MaxBytes=256` ring & truncation (`Full >= Len`), NaN-safe color/face px,
//!   and dirty-diff comparison.
//! - `DrawFunnelService` (`managed/Alloy/DrawFunnelService.cs`): boot draw-mode parser & decision.
//! - `MovieService` (`managed/Alloy/MovieService.cs`): `MoviePlate::fit` with explicit `<= 0` guard
//!   fixing C# div-by-zero/NaN, saturating `OnScreen` idle counter, and frame dispatch decision.

use crate::math::round_ties_even_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. DebugStringService Pure Core
// ===========================================================================

/// Verus-verified integer grid clamping for `AurPrintString` (`DebugStringService.Place`,
/// `DebugStringService.cs:141-145`).
/// **Fixes C# `DebugStringService.cs:143-144` signed `i32` overflow** when `col = i32::MAX` or
/// `i32::MIN` (which wrapped `col + len` negative and bypassed right-edge clamping!) by performing
/// clamping in `i64` and proving `0 <= out_col < cols && 0 <= out_row < rows`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cols > 0,
        rows > 0,
    ensures
        0 <= r.0 && r.0 < cols,
        0 <= r.1 && r.1 < rows,
        (col < 0 && len >= 0 && cols + col - len + 1 >= 0 && cols + col + 1 <= cols && cols + col - len + 1 < cols)
            ==> r.0 == cols + col - len + 1,
        (row < 0 && row + rows >= 0 && row + rows < rows)
            ==> r.1 == row + rows,
))]
pub const fn debug_clamp_grid_cell(col: i32, row: i32, len: i32, cols: i32, rows: i32) -> (i32, i32) {
    let cols64 = cols as i64;
    let rows64 = rows as i64;
    let len64: i64 = if len < 0 { 0 } else { len as i64 };

    let mut r64 = row as i64;
    if r64 >= rows64 {
        r64 = rows64 - 1;
    }
    if r64 < 0 {
        r64 = r64 + rows64;
        if r64 < 0 {
            r64 = 0;
        }
    }

    let mut c64 = col as i64;
    if c64 < 0 {
        c64 = cols64 + c64 - len64 + 1;
    }
    if c64 + len64 > cols64 {
        c64 = cols64 - len64;
    }
    if c64 < 0 {
        c64 = 0;
    }
    if c64 >= cols64 {
        c64 = cols64 - 1;
    }
    (c64 as i32, r64 as i32)
}

/// `DebugStringService.Place`: 10x14 logical-px character grid placement (`DebugStringService.cs:132-149`).
/// Guards non-finite `vw`/`vh`/`gui`, `gui <= 0`, viewports `< 300x100`, and `col`/`row` overflow.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_place(
    col: i32,
    row: i32,
    len: i32,
    vw: f32,
    vh: f32,
    gui: f32,
) -> DebugPlaceResult {
    let cell_h = if gui.is_finite() { DEBUG_CELL_H * gui } else { 0.0 };
    let miss = DebugPlaceResult {
        x: 0.0,
        y_top: 0.0,
        cell_h,
        clamped_col: 0,
        clamped_row: 0,
        ok: 0,
        _pad: [0; 3],
    };
    if !vw.is_finite()
        || !vh.is_finite()
        || !gui.is_finite()
        || gui <= 0.0
        || vw < DEBUG_MIN_W
        || vh < DEBUG_MIN_H
    {
        return miss;
    }
    let cell_w = DEBUG_CELL_W * gui;
    if !cell_w.is_finite() || !cell_h.is_finite() || cell_w <= 0.0 || cell_h <= 0.0 {
        return miss;
    }
    let rows_f = vh / cell_h;
    let cols_f = vw / cell_w;
    if !rows_f.is_finite()
        || !cols_f.is_finite()
        || rows_f < 1.0
        || cols_f < 1.0
        || rows_f >= 2_147_483_648.0f32
        || cols_f >= 2_147_483_648.0f32
    {
        return miss;
    }
    let rows = rows_f as i32;
    let cols = cols_f as i32;
    if rows <= 0 || cols <= 0 {
        return miss;
    }
    let (cc, cr) = debug_clamp_grid_cell(col, row, len, cols, rows);
    let x = (cc as f32) * cell_w;
    let y_top = (cr as f32) * cell_h;
    if !x.is_finite() || !y_top.is_finite() {
        return miss;
    }
    DebugPlaceResult {
        x,
        y_top,
        cell_h,
        clamped_col: cc,
        clamped_row: cr,
        ok: 1,
        _pad: [0; 3],
    }
}

/// `DebugStringService.FacePx`: rounded `14 * gui`, clamped to `[8, atlas_max_px]`.
/// **Fixes C# `DebugStringService.cs:153-157` NaN leak** when `gui` is `NaN` or non-finite!
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_face_px(gui: f32, atlas_max_px: f32) -> f32 {
    let max_px = if atlas_max_px.is_finite() && atlas_max_px >= DEBUG_FACE_MIN_PX {
        atlas_max_px
    } else {
        DEBUG_FACE_MIN_PX
    };
    if !gui.is_finite() || gui <= 0.0 {
        return DEBUG_FACE_MIN_PX;
    }
    let px = round_ties_even_f32(DEBUG_CELL_H * gui);
    if !px.is_finite() || px < DEBUG_FACE_MIN_PX {
        DEBUG_FACE_MIN_PX
    } else if px > max_px {
        max_px
    } else {
        px
    }
}

/// Clamp posted-string alpha into `[0.0, 1.0]` (`DebugStringService.cs:118`).
/// **Fixes C# `a < 0f ? 0f : a > 1f ? 1f : a` NaN leak!**
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_clamp_alpha(a: f32) -> f32 {
    if !a.is_finite() || a <= 0.0 {
        0.0
    } else if a >= 1.0 {
        1.0
    } else {
        a
    }
}

/// Sanitize an RGB color channel (non-finite -> `0.0`, preventing `Changed()` infinite re-bake on `NaN`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_sanitize_channel(c: f32) -> f32 {
    if c.is_finite() { c } else { 0.0 }
}

/// Scan a NUL-terminated debug string up to `DEBUG_POSTED_TEXT_CAP (0x3FF)` and compute
/// `(stored_len, full_len)` where `stored_len = min(full_len, DEBUG_MAX_BYTES)`.
/// Formally verifies the truncation invariant:
/// `stored_len <= full_len && full_len <= DEBUG_POSTED_TEXT_CAP && stored_len <= DEBUG_MAX_BYTES && stored_len <= raw.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.0 <= out.1,
        out.1 <= DEBUG_POSTED_TEXT_CAP,
        out.0 <= DEBUG_MAX_BYTES,
        out.1 <= raw.len(),
        out.0 <= raw.len(),
        out.1 <= DEBUG_MAX_BYTES ==> out.0 == out.1,
        out.1 > DEBUG_MAX_BYTES ==> out.0 == DEBUG_MAX_BYTES,
))]
pub fn debug_slice_text_len(raw: &[u8]) -> (usize, usize) {
    let limit = if raw.len() < DEBUG_POSTED_TEXT_CAP {
        raw.len()
    } else {
        DEBUG_POSTED_TEXT_CAP
    };
    let mut full: usize = 0;
    while full < limit && raw[full] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                full <= limit,
                limit <= raw.len(),
                limit <= DEBUG_POSTED_TEXT_CAP,
            ]);
            verus_builtin::decreases(limit - full);
        });
        full += 1;
    }
    let stored = if full < DEBUG_MAX_BYTES {
        full
    } else {
        DEBUG_MAX_BYTES
    };
    (stored, full)
}

/// Capture admission status for the 128-slot debug string ring (`DebugStringService.Capture`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        full_len == 0 ==> r == DEBUG_CAP_EMPTY,
        (full_len > 0 && cur_n >= DEBUG_MAX_STRINGS) ==> r == DEBUG_CAP_OVERFLOW,
        (full_len > 0 && cur_n < DEBUG_MAX_STRINGS) ==> r == DEBUG_CAP_ACCEPTED,
))]
pub const fn debug_ring_admission(cur_n: usize, full_len: usize) -> u8 {
    if full_len == 0 {
        DEBUG_CAP_EMPTY
    } else if cur_n >= DEBUG_MAX_STRINGS {
        DEBUG_CAP_OVERFLOW
    } else {
        DEBUG_CAP_ACCEPTED
    }
}

/// Bitwise-exact post metadata comparison (immune to `NaN != NaN` infinite re-bake).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_post_meta_eq(a: &DebugPostRecord, b: &DebugPostRecord) -> bool {
    a.col == b.col
        && a.row == b.row
        && a.len == b.len
        && a.full == b.full
        && a.r.to_bits() == b.r.to_bits()
        && a.g.to_bits() == b.g.to_bits()
        && a.b.to_bits() == b.b.to_bits()
        && a.a.to_bits() == b.a.to_bits()
}

/// Dirty-diff comparison of two captured debug-string layers (`DebugStringService.Changed`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn debug_layer_unchanged(
    cur_n: usize,
    was_n: i32,
    cur_posts: &[DebugPostRecord],
    was_posts: &[DebugPostRecord],
    cur_text: &[u8],
    was_text: &[u8],
) -> bool {
    if was_n < 0 || (was_n as usize) != cur_n || cur_n > DEBUG_MAX_STRINGS {
        return false;
    }
    if cur_posts.len() < cur_n
        || was_posts.len() < cur_n
        || cur_text.len() < cur_n * DEBUG_MAX_BYTES
        || was_text.len() < cur_n * DEBUG_MAX_BYTES
    {
        return false;
    }
    for i in 0..cur_n {
        let a = &cur_posts[i];
        let b = &was_posts[i];
        if !debug_post_meta_eq(a, b) {
            return false;
        }
        let len = (a.len as usize).min(DEBUG_MAX_BYTES);
        let at = i * DEBUG_MAX_BYTES;
        if cur_text[at..at + len] != was_text[at..at + len] {
            return false;
        }
    }
    true
}

// ===========================================================================
// 2. DrawFunnelService Pure Core
// ===========================================================================

/// Parse `cx.cfg` `alloy.drawhooks` value (`DrawFunnelService.cs:12,24`).
/// Exact match: `"batch"` -> `DRAW_MODE_BATCH (1)`, `"stats"` -> `DRAW_MODE_STATS (2)`,
/// anything else -> `DRAW_MODE_NONE (0)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == DRAW_MODE_NONE || r == DRAW_MODE_BATCH || r == DRAW_MODE_STATS,
        mode.len() != 5 ==> r == DRAW_MODE_NONE,
))]
pub const fn draw_funnel_parse_mode(mode: &[u8]) -> u8 {
    if mode.len() != 5 {
        return DRAW_MODE_NONE;
    }
    if mode[0] == b'b'
        && mode[1] == b'a'
        && mode[2] == b't'
        && mode[3] == b'c'
        && mode[4] == b'h'
    {
        DRAW_MODE_BATCH
    } else if mode[0] == b's'
        && mode[1] == b't'
        && mode[2] == b'a'
        && mode[3] == b't'
        && mode[4] == b's'
    {
        DRAW_MODE_STATS
    } else {
        DRAW_MODE_NONE
    }
}

/// Boot decision for `DrawFunnelService.Initialize` (`DrawFunnelService.cs:21-32`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.armed == 0 || out.armed == 1,
        (out.armed == 1) <==> (alloy_enabled && mode_code == DRAW_MODE_BATCH && symbols_resolved),
        out.armed == 1 ==> out.reason == DRAW_VERDICT_ARMED,
        !alloy_enabled ==> (out.armed == 0 && out.reason == DRAW_VERDICT_ALLOY_DISABLED),
        (alloy_enabled && mode_code != DRAW_MODE_BATCH) ==> (out.armed == 0 && out.reason == DRAW_VERDICT_MODE_NOT_BATCH),
        (alloy_enabled && mode_code == DRAW_MODE_BATCH && !symbols_resolved) ==> (out.armed == 0 && out.reason == DRAW_VERDICT_SYMBOLS_MISSING),
))]
pub const fn draw_funnel_boot_verdict(
    alloy_enabled: bool,
    mode_code: u8,
    symbols_resolved: bool,
) -> DrawFunnelVerdict {
    if !alloy_enabled {
        return DrawFunnelVerdict {
            armed: 0,
            mode: mode_code,
            reason: DRAW_VERDICT_ALLOY_DISABLED,
            _pad: 0,
        };
    }
    if mode_code != DRAW_MODE_BATCH {
        return DrawFunnelVerdict {
            armed: 0,
            mode: mode_code,
            reason: DRAW_VERDICT_MODE_NOT_BATCH,
            _pad: 0,
        };
    }
    if !symbols_resolved {
        return DrawFunnelVerdict {
            armed: 0,
            mode: mode_code,
            reason: DRAW_VERDICT_SYMBOLS_MISSING,
            _pad: 0,
        };
    }
    DrawFunnelVerdict {
        armed: 1,
        mode: mode_code,
        reason: DRAW_VERDICT_ARMED,
        _pad: 0,
    }
}

// ===========================================================================
// 3. MovieService Pure Core (`MoviePlate::fit`, `OnScreen`, Dispatch)
// ===========================================================================

/// Verus-verified positive-dimension gate for `MoviePlate::fit`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (frame_w > 0 && frame_h > 0 && screen_w > 0 && screen_h > 0),
))]
pub const fn movie_plate_dims_valid(
    frame_w: i32,
    frame_h: i32,
    screen_w: i32,
    screen_h: i32,
) -> bool {
    frame_w > 0 && frame_h > 0 && screen_w > 0 && screen_h > 0
}

/// Aspect-preserving NDC quad fit (`MoviePlate.Fit`, `MovieService.cs:26-31`).
///
/// **Fixes C# `MovieService.cs:26-31` div-by-zero / NaN / negative-extent bug**:
/// when `frameW <= 0 || frameH <= 0 || screenW <= 0 || screenH <= 0`, C# computed
/// `a / m` with `m == 0` (`NaN`) or `Inf / Inf` (`NaN`) or negative extents!
/// Here invalid dims return `{ sx: 0.0, sy: 0.0, valid: 0 }`; valid dims compute in `f64`
/// and guarantee `valid == 1`, `0.0 < sx <= 1.0`, `0.0 < sy <= 1.0`, and `max(sx, sy) == 1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn movie_plate_fit(
    frame_w: i32,
    frame_h: i32,
    screen_w: i32,
    screen_h: i32,
) -> MoviePlateFit {
    if !movie_plate_dims_valid(frame_w, frame_h, screen_w, screen_h) {
        return MoviePlateFit {
            sx: 0.0,
            sy: 0.0,
            valid: 0,
            _pad: [0; 3],
        };
    }
    let a = (frame_w as f64) / (screen_w as f64);
    let b = (frame_h as f64) / (screen_h as f64);
    let (sx, sy) = if a >= b {
        (1.0f32, ((b / a) as f32).clamp(0.0, 1.0))
    } else {
        (((a / b) as f32).clamp(0.0, 1.0), 1.0f32)
    };
    MoviePlateFit {
        sx,
        sy,
        valid: 1,
        _pad: [0; 3],
    }
}

/// Saturating `PostPresent` idle counter for `MovieService.AgePresent` (`MovieService.cs:75`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next <= MOVIE_STALE_PRESENTS,
        idle < MOVIE_STALE_PRESENTS ==> next == idle + 1,
        idle >= MOVIE_STALE_PRESENTS ==> next == MOVIE_STALE_PRESENTS,
))]
pub const fn movie_age_present(idle: u32) -> u32 {
    if idle < MOVIE_STALE_PRESENTS {
        idle + 1
    } else {
        MOVIE_STALE_PRESENTS
    }
}

/// `MovieService.OnScreen` (`MovieService.cs:73`): true while `idle < MOVIE_STALE_PRESENTS (2)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (idle < MOVIE_STALE_PRESENTS),
))]
pub const fn movie_is_on_screen(idle: u32) -> bool {
    idle < MOVIE_STALE_PRESENTS
}

/// Validate decoder frame vs texture dimensions (`MovieService.Draw`, `MovieService.cs:171`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (frame_w > 0 && frame_h > 0 && tex_w >= frame_w && tex_h >= frame_h),
))]
pub const fn movie_validate_frame_dims(
    frame_w: i32,
    frame_h: i32,
    tex_w: i32,
    tex_h: i32,
) -> bool {
    frame_w > 0 && frame_h > 0 && tex_w >= frame_w && tex_h >= frame_h
}

/// Complete per-frame dispatch decision for `MovieService.DrawPending` + `Draw`
/// (`MovieService.cs:100-180`).
#[allow(clippy::too_many_arguments)]
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.action <= MOVIE_DECISION_NOT_YET_NO_SCREEN,
        out.warn_knob_ignored == 0 || out.warn_knob_ignored == 1,
        !due ==> out.action == MOVIE_DECISION_SKIP,
        (due && on_vulkan_null_gl && !knob_movie) ==> out.warn_knob_ignored == 1,
        (due && !on_vulkan_null_gl && (!screen_owner_armed || !knob_movie)) ==> out.action == MOVIE_DECISION_FALLBACK_ENGINE,
))]
pub const fn movie_draw_decision(
    due: bool,
    stood: bool,
    has_screen_syms: bool,
    screen_w: i32,
    screen_h: i32,
    frame_w: i32,
    frame_h: i32,
    tex_w: i32,
    tex_h: i32,
    on_vulkan_null_gl: bool,
    screen_owner_armed: bool,
    knob_movie: bool,
) -> MovieDrawDecision {
    if !due {
        return MovieDrawDecision {
            action: MOVIE_DECISION_SKIP,
            warn_knob_ignored: 0,
            _pad: [0; 2],
        };
    }
    let warn_knob = if on_vulkan_null_gl && !knob_movie { 1 } else { 0 };
    if !on_vulkan_null_gl && (!screen_owner_armed || !knob_movie) {
        return MovieDrawDecision {
            action: MOVIE_DECISION_FALLBACK_ENGINE,
            warn_knob_ignored: 0,
            _pad: [0; 2],
        };
    }
    if stood {
        return MovieDrawDecision {
            action: if on_vulkan_null_gl {
                MOVIE_DECISION_SKIP
            } else {
                MOVIE_DECISION_FALLBACK_ENGINE
            },
            warn_knob_ignored: warn_knob,
            _pad: [0; 2],
        };
    }
    if !movie_validate_frame_dims(frame_w, frame_h, tex_w, tex_h) {
        return MovieDrawDecision {
            action: MOVIE_DECISION_STAND_BAD_DIMS,
            warn_knob_ignored: warn_knob,
            _pad: [0; 2],
        };
    }
    if !has_screen_syms {
        return MovieDrawDecision {
            action: MOVIE_DECISION_STAND_NO_SYMS,
            warn_knob_ignored: warn_knob,
            _pad: [0; 2],
        };
    }
    if screen_w <= 0 || screen_h <= 0 {
        return MovieDrawDecision {
            action: MOVIE_DECISION_NOT_YET_NO_SCREEN,
            warn_knob_ignored: warn_knob,
            _pad: [0; 2],
        };
    }
    MovieDrawDecision {
        action: MOVIE_DECISION_DRAW_ALLOY,
        warn_knob_ignored: warn_knob,
        _pad: [0; 2],
    }
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof verifying `DebugStringService` grid & truncation invariants,
    /// `DrawFunnelService` boot verdicts, and `MovieService` saturating idle counter & dim guards.
    pub fn prove_misc_services_invariants() {
        // DebugString grid clamping: extreme i32::MAX / i32::MIN stay strictly within [0, cols) x [0, rows).
        let (c_max, r_max) = debug_clamp_grid_cell(i32::MAX, i32::MAX, 10, 80, 32);
        assert(0 <= c_max && c_max < 80 && 0 <= r_max && r_max < 32);
        let (c_min, r_min) = debug_clamp_grid_cell(i32::MIN, i32::MIN, 5, 80, 32);
        assert(0 <= c_min && c_min < 80 && 0 <= r_min && r_min < 32);
        let (c_neg1, r_neg1) = debug_clamp_grid_cell(-1, -1, 5, 80, 32);
        assert(c_neg1 == 75 && r_neg1 == 31);

        let a0 = debug_ring_admission(0, 0);
        let a1 = debug_ring_admission(0, 3);
        let a2 = debug_ring_admission(DEBUG_MAX_STRINGS, 3);
        assert(a0 == DEBUG_CAP_EMPTY && a1 == DEBUG_CAP_ACCEPTED && a2 == DEBUG_CAP_OVERFLOW);

        // DrawFunnel boot verdicts.
        let v_arm = draw_funnel_boot_verdict(true, DRAW_MODE_BATCH, true);
        assert(v_arm.armed == 1 && v_arm.reason == DRAW_VERDICT_ARMED);
        let v_off = draw_funnel_boot_verdict(false, DRAW_MODE_BATCH, true);
        assert(v_off.armed == 0 && v_off.reason == DRAW_VERDICT_ALLOY_DISABLED);
        let v_stats = draw_funnel_boot_verdict(true, DRAW_MODE_STATS, true);
        assert(v_stats.armed == 0 && v_stats.reason == DRAW_VERDICT_MODE_NOT_BATCH);
        let v_nosym = draw_funnel_boot_verdict(true, DRAW_MODE_BATCH, false);
        assert(v_nosym.armed == 0 && v_nosym.reason == DRAW_VERDICT_SYMBOLS_MISSING);

        // MovieService saturating idle counter & dim validation.
        let i0 = 0u32;
        let on0 = movie_is_on_screen(i0);
        assert(on0);
        let i1 = movie_age_present(i0);
        let on1 = movie_is_on_screen(i1);
        assert(i1 == 1 && on1);
        let i2 = movie_age_present(i1);
        let on2 = movie_is_on_screen(i2);
        assert(i2 == 2 && !on2);
        let i3 = movie_age_present(i2);
        let on3 = movie_is_on_screen(i3);
        assert(i3 == 2 && !on3);

        let d0 = movie_plate_dims_valid(0, 720, 1280, 720);
        let d1 = movie_plate_dims_valid(1280, 720, 0, 720);
        let d2 = movie_plate_dims_valid(-10i32, 720, 1280, 720);
        let d3 = movie_plate_dims_valid(1280, 720, 1920, 1080);
        let f0 = movie_validate_frame_dims(640, 480, 1024, 512);
        let f1 = movie_validate_frame_dims(640, 480, 512, 512);
        assert(!d0 && !d1 && !d2 && d3 && f0 && !f1);
    }
}
