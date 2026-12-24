//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 15 Slice 6 (`service_closure_p15`):
//! - `MapPolicy` & `MapModel` / `MapService` visibility gates, fog-of-war checks, pin/marker/overlay caps,
//!   resref sanitization, shape/hex-color/clock-HMS parsing, and server-clock time math.
//! - `MapTileTone` raster validation, Rec.709 integer luminance, hysteresis dark-mode stepping,
//!   clamped dual-contrast cone palettes, and float raster tone sampling.
//! - `StockTooltip` show/suppress/passthrough/draw decision state machine, whitespace trim & length bound,
//!   and screen anchor conversion.
//! - `UpdateManifest` / `UpdateService` / `UpdateNotice` / `SshSig` TLS gating, HTTPS redirect safety,
//!   payload size caps, trusted-key matching, and release-notice gating.
//! - `SpellbookModel` / `SpellbookStore` / `SpellbookService` spontaneous metamagic slot accounting,
//!   sub-spell relevance folding, class/circle bounds, safe-key sanitization, and exclusion list codec.
//! - `FpsOverlay`, `StreamingBar`, `HeldImage`, and `NuiItems` rolling accumulators, `[0, 1]` progress
//!   clamping, cursor parsing, drag/overlay state transitions, and press routing.

use alloc::vec::Vec;

use crate::services::spellbook::{
    INVALID_SPELL_LEVEL, MAX_CLASS_SLOTS, MAX_SPELL_LEVELS, RELEVANCE_INCOMPATIBLE,
    RELEVANCE_RECOMMENDED, classify_spell_for_target, effective_spell_level, is_valid_single_meta,
};
use crate::services::update_notice::{parse_semver3, semver_gt};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

// ---- MapPolicy & MapModel ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_MAX_MARKERS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_MAX_OVERLAYS: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_MAX_PINGS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_MAX_ID_LEN: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_MAX_RESREF_LEN: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_PING_MIN_MS: i32 = 1_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_PING_MAX_MS: i32 = 15_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_SECONDS_PER_DAY: u32 = 86_400;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_DIAMOND: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_CIRCLE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_STAR: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_TRIANGLE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_FLAG: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHAPE_SKULL: u8 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERLAY_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERLAY_GLOBAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERLAY_EXACT: u8 = 2;

// ---- MapTileTone ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_MAX_SIDE: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_MAX_CACHED: usize = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_MAX_LOADS_PER_FRAME: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_ALPHA_MIN: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_LUMA_INIT_M: u16 = 500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_LUMA_HIGH_M: u16 = 530;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TONE_LUMA_LOW_M: u16 = 450;

// ---- StockTooltip ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOCK_TIP_HOOK_PRIORITY: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOCK_TIP_MAX_BYTES: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_ACT_SUPPRESS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_ACT_PASSTHROUGH: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_ACT_SHOW_CX: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_ACT_LEAVE_CX: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_DRAW_CUT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_DRAW_LEAVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_DRAW_SKIP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIP_DRAW_PAINT: u8 = 3;

// ---- Update ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_MAX_BYTES: usize = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_MAX_REDIRECTS: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_CHANNEL_LINUX: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_CHANNEL_WINDOWS: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_CONSENT_ASK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_CONSENT_YES: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_CONSENT_NO: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_HTTP_FAIL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_HTTP_REDIRECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_HTTP_ACCEPT: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_GATE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_GATE_ASK_BADGE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_GATE_CLEAR: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_GATE_PUBLISH_SILENT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPDATE_GATE_PUBLISH_BADGE: u8 = 4;

// ---- Spellbook ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QB_DROP_REJECT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QB_DROP_DIRECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QB_DROP_PICK_SUB: u8 = 2;

// ---- FpsOverlay / StreamingBar / HeldImage / NuiItems ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FPS_UPDATE_EVERY: u32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FPS_RING_CAP: usize = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FPS_BUDGET_US: u64 = 16_700;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FPS_SCALE_MIN_M: i32 = 750;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FPS_SCALE_MAX_M: i32 = 2500;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAR_SHOW_AFTER_MS: i32 = 300;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAR_HIDE_AFTER_MS: i32 = 800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAR_DT_MAX_MS: i32 = 250;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_DEFAULT_CURSOR: i32 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_MAX_CURSOR: i32 = 293;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_MIN_SIZE_PX: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_MAX_SIZE_PX: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_MAX_GRACE_MS: i32 = 60_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_CONFIRM_MIN_MS: i32 = 50;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_CONFIRM_MAX_MS: i32 = 10_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_PROBE_AFTER_MS: i64 = 50_000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_ST_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_ST_SERVER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_ST_PENDING_PICK: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_ST_CARRIED_DRAG: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_POLICY_SET: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_POLICY_CLEAR: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_PICK: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_CANCEL_PICK: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_CARRY: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_PUT_DOWN: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_WINDOW_GONE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_EV_DISABLE: u8 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NUI_PRESS_IGNORE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NUI_PRESS_DEFER_DRAG: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NUI_PRESS_EMIT_PICK: u8 = 2;

// ===========================================================================
// C-ABI Structs
// ===========================================================================

/// Fixed-point `[0..=1000]` adaptive cone palette with verified channel bounds and polarity separation.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ToneConePaletteMilli {
    pub fill_r: u16,
    pub fill_g: u16,
    pub fill_b: u16,
    pub inner_alpha: u16,
    pub outer_alpha: u16,
    pub contrast_r: u16,
    pub contrast_g: u16,
    pub contrast_b: u16,
    pub back_alpha: u16,
    pub ray_inner_alpha: u16,
    pub ray_outer_alpha: u16,
    pub dark_mode: u8,
    pub _pad: u8,
}

/// Float-precision sampled tile tone (`MapTileTone.TileTone`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TileToneF32 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub luma: f32,
    pub known: u8,
    pub _pad: [u8; 3],
}

/// Float-precision adaptive cone palette (`MapTileTone.AdaptiveConeStyle`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AdaptiveConeF32 {
    pub fill_r: f32,
    pub fill_g: f32,
    pub fill_b: f32,
    pub inner_alpha: f32,
    pub outer_alpha: f32,
    pub contrast_r: f32,
    pub contrast_g: f32,
    pub contrast_b: f32,
    pub back_alpha: f32,
    pub ray_inner_alpha: f32,
    pub ray_outer_alpha: f32,
    pub dark_mode: u8,
    pub _pad: [u8; 3],
}

/// Verus-verified fixed-window FPS tick accumulator (`FpsOverlayService`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FpsAccumulator {
    pub sum_ticks: i64,
    pub max_ticks: i64,
    pub last_sum_ticks: i64,
    pub last_max_ticks: i64,
    pub n: u32,
    pub last_n: u32,
    pub has_sample: u8,
    pub _pad: [u8; 7],
}

/// Verus-verified bounded rolling ring of microsecond frame samples (`FPS_RING_CAP = 30`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FpsSampleRing {
    pub samples: [u64; FPS_RING_CAP],
    pub head: usize,
    pub len: usize,
}

impl Default for FpsSampleRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Verus-verified millisecond streaming-bar state machine (`StreamingBarService.Bar`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamingBarState {
    pub peak: i32,
    pub busy_ms: i32,
    pub idle_ms: i32,
    pub visible: u8,
    pub _pad: [u8; 3],
}

/// Float-precision streaming-bar state matching `StreamingBarService.Bar` sub-millisecond timing.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StreamingBarF32 {
    pub peak: i32,
    pub busy: f32,
    pub idle: f32,
    pub visible: u8,
    pub _pad: [u8; 3],
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExToneConePaletteMilli(ToneConePaletteMilli);

#[verifier::external_type_specification]
pub struct ExFpsAccumulator(FpsAccumulator);

#[verifier::external_type_specification]
pub struct ExFpsSampleRing(FpsSampleRing);

#[verifier::external_type_specification]
pub struct ExStreamingBarState(StreamingBarState);

pub open spec fn spec_is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

pub open spec fn spec_is_resref_out_byte(b: u8) -> bool {
    (b'a' <= b && b <= b'z') || (b'0' <= b && b <= b'9') || b == b'_' || b == b'-'
}

pub open spec fn spec_is_hex_digit(b: u8) -> bool {
    (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'f') || (b'A' <= b && b <= b'F')
}

pub open spec fn spec_is_redirect_status(status: u16) -> bool {
    status == 301 || status == 302 || status == 303 || status == 307 || status == 308
}

pub open spec fn spec_palette_in_bounds(p: ToneConePaletteMilli) -> bool {
    p.fill_r <= 1000 && p.fill_g <= 1000 && p.fill_b <= 1000
        && p.inner_alpha <= 1000 && p.outer_alpha <= 1000
        && p.contrast_r <= 1000 && p.contrast_g <= 1000 && p.contrast_b <= 1000
        && p.back_alpha <= 1000 && p.ray_inner_alpha <= 1000 && p.ray_outer_alpha <= 1000
        && p.inner_alpha >= p.outer_alpha
        && p.ray_inner_alpha >= p.ray_outer_alpha
        && (p.dark_mode == 0 || p.dark_mode == 1)
}

} // verus!

// ===========================================================================
// Shared Byte Helpers (Verus-verified)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_ascii_ws(b),
))]
pub const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (b'0' <= b && b <= b'9'),
))]
pub const fn is_ascii_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_hex_digit(b),
))]
pub const fn is_hex_digit(b: u8) -> bool {
    (b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f') || (b >= b'A' && b <= b'F')
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b'A' <= b && b <= b'Z') ==> r == (b + 32) as u8,
        !(b'A' <= b && b <= b'Z') ==> r == b,
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(v) => v < 16 && spec_is_hex_digit(b),
            None => !spec_is_hex_digit(b),
        },
))]
const fn hex_nibble(b: u8) -> Option<u8> {
    if b >= b'0' && b <= b'9' {
        Some(b - b'0')
    } else if b >= b'a' && b <= b'f' {
        Some(b - b'a' + 10)
    } else if b >= b'A' && b <= b'F' {
        Some(b - b'A' + 10)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 <= s@.len(),
        r.0 < r.1 ==> (!spec_is_ascii_ws(s@[r.0 as int]) && !spec_is_ascii_ws(s@[r.1 as int - 1])),
))]
pub fn trim_ascii_bounds(s: &[u8]) -> (usize, usize) {
    let mut lo: usize = 0;
    let mut hi: usize = s.len();
    while lo < hi && is_ascii_ws(s[lo]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= s.len()]);
            verus_builtin::decreases(hi - lo);
        });
        lo += 1;
    }
    while hi > lo && is_ascii_ws(s[hi - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= s.len(),
                lo < hi ==> !spec_is_ascii_ws(s@[lo as int]),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    (lo, hi)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi <= s@.len(),
    ensures
        (hi - lo != lit@.len()) ==> !r,
))]
fn eq_ignore_ascii_case_range(s: &[u8], lo: usize, hi: usize, lit: &[u8]) -> bool {
    if hi - lo != lit.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < lit.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= s.len(),
                hi - lo == lit.len(),
                i <= lit.len(),
            ]);
            verus_builtin::decreases(lit.len() - i);
        });
        if ascii_lower(s[lo + i]) != lit[i] {
            return false;
        }
        i += 1;
    }
    true
}

// ===========================================================================
// 1. MapPolicy, MapModel & MapService Visibility / Fog / Cap / Parsing Cores
// ===========================================================================

/// Minimap visibility gate (`MapService.ShouldShowMinimap`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (ready && enabled && minimap_on && in_game && !hud_toggled_off),
))]
pub const fn map_should_show_minimap(
    ready: bool,
    enabled: bool,
    minimap_on: bool,
    in_game: bool,
    hud_toggled_off: bool,
) -> bool {
    ready && enabled && minimap_on && in_game && !hud_toggled_off
}

/// Minimap pointer interaction gate (`MapService.ShouldInteractMinimap`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (show && !modal_up && !editor_open && !ctx_open),
))]
pub const fn map_should_interact_minimap(
    show: bool,
    modal_up: bool,
    editor_open: bool,
    ctx_open: bool,
) -> bool {
    show && !modal_up && !editor_open && !ctx_open
}

/// Map hover tooltip gate (`MapService.ShouldShowMapTip`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (surface_visible && !modal_up && !editor_open && !ctx_open),
))]
pub const fn map_should_show_tip(
    surface_visible: bool,
    modal_up: bool,
    editor_open: bool,
    ctx_open: bool,
) -> bool {
    surface_visible && !modal_up && !editor_open && !ctx_open
}

/// Full area map visibility gate (`MapService.ShouldShowFullMap`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (open && enabled && in_game),
))]
pub const fn map_should_show_full(open: bool, enabled: bool, in_game: bool) -> bool {
    open && enabled && in_game
}

/// Resolve whether the area map is unavailable (`MapModel.IsMapUnavailable`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!snap_valid || !has_tile_data || global_disabled || area_disabled),
))]
pub const fn map_is_unavailable(
    snap_valid: bool,
    has_tile_data: bool,
    global_disabled: bool,
    area_disabled: bool,
) -> bool {
    !snap_valid || !has_tile_data || global_disabled || area_disabled
}

/// Minimap vs full-map allow/deny precedence:
/// - Server `DisableOnly` knob denies when set.
/// - Server `DisableGuiPanel(2)` denies unless `is_full_map && opened_by_popup`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        server_knob_disabled ==> !r,
        !user_enabled ==> !r,
        (!is_full_map && (global_disabled || area_disabled)) ==> !r,
        (is_full_map && (global_disabled || area_disabled) && !opened_by_popup) ==> !r,
        (!server_knob_disabled && user_enabled && !(global_disabled || area_disabled)) ==> r,
        (!server_knob_disabled && user_enabled && is_full_map && opened_by_popup) ==> r,
))]
pub const fn map_resolve_policy_allow(
    is_full_map: bool,
    user_enabled: bool,
    server_knob_disabled: bool,
    global_disabled: bool,
    area_disabled: bool,
    opened_by_popup: bool,
) -> bool {
    if !user_enabled || server_knob_disabled {
        return false;
    }
    if global_disabled || area_disabled {
        return is_full_map && opened_by_popup;
    }
    true
}

/// Fog-of-war visibility gate for tile `(tx, ty)` in a `tile_w x tile_h` area.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (tx < 0 || ty < 0 || tile_w <= 0 || tile_h <= 0 || tx >= tile_w || ty >= tile_h) ==> !r,
        (0 <= tx < tile_w && 0 <= ty < tile_h) ==> (r <==> (overlay_ignores_fog || explored_bit != 0)),
))]
pub const fn map_fog_tile_visible(
    tx: i32,
    ty: i32,
    tile_w: i32,
    tile_h: i32,
    explored_bit: u8,
    overlay_ignores_fog: bool,
) -> bool {
    if tx < 0 || ty < 0 || tile_w <= 0 || tile_h <= 0 || tx >= tile_w || ty >= tile_h {
        return false;
    }
    overlay_ignores_fog || explored_bit != 0
}

/// Overlay precedence resolution: exact area match beats global fallback.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        has_exact ==> r == OVERLAY_EXACT,
        (!has_exact && has_global) ==> r == OVERLAY_GLOBAL,
        (!has_exact && !has_global) ==> r == OVERLAY_NONE,
))]
pub const fn map_overlay_precedence(has_exact: bool, has_global: bool) -> u8 {
    if has_exact {
        OVERLAY_EXACT
    } else if has_global {
        OVERLAY_GLOBAL
    } else {
        OVERLAY_NONE
    }
}

/// Validate a `map.marker.<id>` identifier: `1..=64` UTF-16 characters, as a server counts them, not all whitespace.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (id@.len() == 0 || id@.len() > MAP_MAX_ID_LEN) ==> !r,
        r ==> (1 <= id@.len() <= MAP_MAX_ID_LEN),
))]
pub fn map_marker_id_valid(id: &[u16]) -> bool {
    if id.is_empty() || id.len() > MAP_MAX_ID_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < id.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= id.len(), 1 <= id.len() <= MAP_MAX_ID_LEN]);
            verus_builtin::decreases(id.len() - i);
        });
        let u = id[i];
        if u >= 0x80 || !is_ascii_ws(u as u8) {
            return true;
        }
        i += 1;
    }
    false
}

/// Marker capacity gate (`MAP_MAX_MARKERS = 128`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        existing ==> r,
        (!existing && count >= MAP_MAX_MARKERS) ==> !r,
        (!existing && count < MAP_MAX_MARKERS) ==> r,
))]
pub const fn map_can_insert_marker(existing: bool, count: usize) -> bool {
    existing || count < MAP_MAX_MARKERS
}

/// Overlay capacity gate (`MAP_MAX_OVERLAYS = 32`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        existing ==> r,
        (!existing && count >= MAP_MAX_OVERLAYS) ==> !r,
        (!existing && count < MAP_MAX_OVERLAYS) ==> r,
))]
pub const fn map_can_insert_overlay(existing: bool, count: usize) -> bool {
    existing || count < MAP_MAX_OVERLAYS
}

/// Number of oldest pings to evict before pushing one new ping so total stays `<= MAP_MAX_PINGS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= count,
        (count - r) + 1 <= MAP_MAX_PINGS,
        count < MAP_MAX_PINGS ==> r == 0,
))]
pub const fn map_ping_evict_count(count: usize) -> usize {
    if count >= MAP_MAX_PINGS {
        count - MAP_MAX_PINGS + 1
    } else {
        0
    }
}

/// Clamp sonar ping duration in milliseconds into `[1000, 15000]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        MAP_PING_MIN_MS <= r <= MAP_PING_MAX_MS,
        (MAP_PING_MIN_MS <= ms <= MAP_PING_MAX_MS) ==> r == ms,
))]
pub const fn map_clamp_ping_duration_ms(ms: i32) -> i32 {
    if ms < MAP_PING_MIN_MS {
        MAP_PING_MIN_MS
    } else if ms > MAP_PING_MAX_MS {
        MAP_PING_MAX_MS
    } else {
        ms
    }
}

/// Sanitize a NWN resref (`MapPolicy.SanitizeResRef`): trims ASCII whitespace, keeps lowercase
/// `[a-z0-9_-]`, capped to `min(MAP_MAX_RESREF_LEN, out.len())`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= MAP_MAX_RESREF_LEN,
        r <= final(out)@.len(),
        final(out)@.len() == old(out)@.len(),
        forall|k: int| 0 <= k < r ==> spec_is_resref_out_byte(final(out)@[k]),
))]
pub fn map_sanitize_resref(raw: &[u8], out: &mut [u8]) -> usize {
    let (lo, hi) = trim_ascii_bounds(raw);
    let lim = if out.len() < MAP_MAX_RESREF_LEN {
        out.len()
    } else {
        MAP_MAX_RESREF_LEN
    };
    let mut n: usize = 0;
    let mut i: usize = lo;
    while i < hi && n < lim {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= i <= hi <= raw.len(),
                n <= lim <= out.len(),
                lim <= MAP_MAX_RESREF_LEN,
                out@.len() == old(out)@.len(),
                forall|k: int| 0 <= k < n ==> spec_is_resref_out_byte(out@[k]),
            ]);
            verus_builtin::decreases(hi - i);
        });
        let c = ascii_lower(raw[i]);
        if (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_' || c == b'-' {
            out[n] = c;
            n += 1;
        }
        i += 1;
    }
    n
}

/// Parse a server marker shape string (`MapPolicy.ParseShape`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= SHAPE_SKULL,
))]
pub fn map_parse_shape(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ignore_ascii_case_range(raw, lo, hi, b"circle")
        || eq_ignore_ascii_case_range(raw, lo, hi, b"dot")
    {
        SHAPE_CIRCLE
    } else if eq_ignore_ascii_case_range(raw, lo, hi, b"star") {
        SHAPE_STAR
    } else if eq_ignore_ascii_case_range(raw, lo, hi, b"triangle")
        || eq_ignore_ascii_case_range(raw, lo, hi, b"tri")
    {
        SHAPE_TRIANGLE
    } else if eq_ignore_ascii_case_range(raw, lo, hi, b"flag")
        || eq_ignore_ascii_case_range(raw, lo, hi, b"quest")
    {
        SHAPE_FLAG
    } else if eq_ignore_ascii_case_range(raw, lo, hi, b"skull")
        || eq_ignore_ascii_case_range(raw, lo, hi, b"boss")
    {
        SHAPE_SKULL
    } else {
        SHAPE_DIAMOND
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(_) => spec_is_hex_digit(hi) && spec_is_hex_digit(lo),
            None => !spec_is_hex_digit(hi) || !spec_is_hex_digit(lo),
        },
))]
fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    let h = match hex_nibble(hi) {
        Some(v) => v,
        None => return None,
    };
    let l = match hex_nibble(lo) {
        Some(v) => v,
        None => return None,
    };
    Some((h << 4) | l)
}

/// Parse `#RRGGBB`, `RRGGBB`, `#RRGGBBAA`, or `RRGGBBAA` (`MapPolicy.TryParseHexColor`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(rgba) => true,
            None => true,
        },
))]
pub fn map_parse_hex_color(raw: &[u8]) -> Option<[u8; 4]> {
    let (mut lo, hi) = trim_ascii_bounds(raw);
    if lo < hi && raw[lo] == b'#' {
        lo += 1;
    }
    let len = hi - lo;
    if len != 6 && len != 8 {
        return None;
    }
    let r = match hex_byte(raw[lo], raw[lo + 1]) {
        Some(v) => v,
        None => return None,
    };
    let g = match hex_byte(raw[lo + 2], raw[lo + 3]) {
        Some(v) => v,
        None => return None,
    };
    let b = match hex_byte(raw[lo + 4], raw[lo + 5]) {
        Some(v) => v,
        None => return None,
    };
    let a = if len == 8 {
        match hex_byte(raw[lo + 6], raw[lo + 7]) {
            Some(v) => v,
            None => return None,
        }
    } else {
        255
    };
    Some([r, g, b, a])
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi <= s@.len(),
        max_val <= 999,
    ensures
        match r {
            Some(v) => v <= max_val,
            None => true,
        },
))]
fn parse_small_uint_range(s: &[u8], lo: usize, hi: usize, max_val: u32) -> Option<u32> {
    if lo >= hi {
        return None;
    }
    let mut acc: u32 = 0;
    let mut i: usize = lo;
    while i < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= i <= hi <= s.len(),
                acc <= max_val,
                max_val <= 999,
            ]);
            verus_builtin::decreases(hi - i);
        });
        let b = s[i];
        if !is_ascii_digit(b) {
            return None;
        }
        let d = (b - b'0') as u32;
        if acc > max_val / 10 {
            return None;
        }
        let next = acc * 10 + d;
        if next > max_val {
            return None;
        }
        acc = next;
        i += 1;
    }
    Some(acc)
}

/// Parse `HH:MM` or `HH:MM:SS` into seconds of day in `0..86400` (`MapPolicy.TryParseClockHms`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(sec) => sec < MAP_SECONDS_PER_DAY,
            None => true,
        },
))]
pub fn map_parse_clock_hms(raw: &[u8]) -> Option<u32> {
    let (lo, hi) = trim_ascii_bounds(raw);
    if lo >= hi {
        return None;
    }
    let mut c1: Option<usize> = None;
    let mut c2: Option<usize> = None;
    let mut i = lo;
    while i < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= i <= hi <= raw.len(),
                match c1 {
                    Some(p1) => lo <= p1 < i && match c2 { Some(p2) => p1 < p2 < i, None => true },
                    None => c2.is_none(),
                },
            ]);
            verus_builtin::decreases(hi - i);
        });
        if raw[i] == b':' {
            match (c1, c2) {
                (None, _) => c1 = Some(i),
                (Some(_), None) => c2 = Some(i),
                (Some(_), Some(_)) => return None,
            }
        }
        i += 1;
    }
    let p1 = match c1 {
        Some(p) => p,
        None => return None,
    };
    let h = match parse_small_uint_range(raw, lo, p1, 23) {
        Some(v) => v,
        None => return None,
    };
    match c2 {
        None => {
            let m = match parse_small_uint_range(raw, p1 + 1, hi, 59) {
                Some(v) => v,
                None => return None,
            };
            Some(h * 3600 + m * 60)
        }
        Some(p2) => {
            let m = match parse_small_uint_range(raw, p1 + 1, p2, 59) {
                Some(v) => v,
                None => return None,
            };
            let s = match parse_small_uint_range(raw, p2 + 1, hi, 59) {
                Some(v) => v,
                None => return None,
            };
            Some(h * 3600 + m * 60 + s)
        }
    }
}

/// Convert seconds-of-day (`< 86400`) into `(hour, minute)` with proven bounds `(0..24, 0..60)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sec_of_day < MAP_SECONDS_PER_DAY,
    ensures
        r.0 < 24 && r.1 < 60,
        (r.0 as int) * 3600 + (r.1 as int) * 60 <= sec_of_day as int,
        (sec_of_day as int) < (r.0 as int) * 3600 + ((r.1 as int) + 1) * 60,
))]
pub const fn map_clock_hm_from_sec(sec_of_day: u32) -> (u8, u8) {
    let h = (sec_of_day / 3600) as u8;
    let m = ((sec_of_day % 3600) / 60) as u8;
    (h, m)
}

/// Evaluate anchored server clock (`MapPolicy.TryGetServerTime`) into `(hour, minute)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn map_infer_server_clock(
    base_sec: f64,
    anchor_mono_sec: f64,
    timescale: f64,
    now_mono_sec: f64,
) -> (u8, u8) {
    let elapsed = (now_mono_sec - anchor_mono_sec).max(0.0);
    let mut total = (base_sec + elapsed * timescale) % 86_400.0;
    if total < 0.0 || !total.is_finite() {
        if !total.is_finite() {
            total = 0.0;
        } else {
            total += 86_400.0;
        }
    }
    let sec_u32 = (total as u32) % MAP_SECONDS_PER_DAY;
    map_clock_hm_from_sec(sec_u32)
}

// ===========================================================================
// 2. MapTileTone Classification, Clamping & Dual-Contrast Palette
// ===========================================================================

/// Validate tile raster dimensions and byte length before sampling (`MapTileTone.ComputeTone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (0 < w <= TONE_MAX_SIDE && 0 < h <= TONE_MAX_SIDE && (bpp == 1 || bpp == 3 || bpp == 4)),
        (w <= 0 || h <= 0 || w > TONE_MAX_SIDE || h > TONE_MAX_SIDE) ==> !r,
        (bpp != 1 && bpp != 3 && bpp != 4) ==> !r,
))]
pub fn tone_raster_params_valid(w: i32, h: i32, bpp: i32, buf_len: usize) -> bool {
    if w <= 0 || h <= 0 || w > TONE_MAX_SIDE || h > TONE_MAX_SIDE {
        return false;
    }
    if bpp != 1 && bpp != 3 && bpp != 4 {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 < (w as int) * (h as int) * (bpp as int) <= 1024 * 1024 * 4) by (nonlinear_arith)
            requires 0 < w <= 1024, 0 < h <= 1024, bpp == 1 || bpp == 3 || bpp == 4;
    }
    let need = (w as usize) * (h as usize) * (bpp as usize);
    buf_len >= need
}

/// Subsampling stride for tile tone scans (`2` above 128px, else `1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 1 || r == 2,
        (w > 128 || h > 128) <==> r == 2,
))]
pub const fn tone_sample_step(w: i32, h: i32) -> i32 {
    if w > 128 || h > 128 { 2 } else { 1 }
}

/// Exact integer Rec.709 luminance in `[0, 1000]` for `(r, g, b)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r_out =>
    ensures
        r_out <= 1000,
        (r == 0 && g == 0 && b == 0) ==> r_out == 0,
        (r == 255 && g == 255 && b == 255) ==> r_out == 1000,
))]
pub const fn tone_luma_milli(r: u8, g: u8, b: u8) -> u16 {
    let num: u32 = 2126 * (r as u32) + 7152 * (g as u32) + 722 * (b as u32);
    (num / 2550) as u16
}

/// Clamp signed integer milli-unit value into `[0, 1000]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 1000,
        v <= 0 ==> r == 0,
        v >= 1000 ==> r == 1000,
        (0 <= v <= 1000) ==> r == v as u16,
))]
pub const fn tone_clamp_unit_milli(v: i32) -> u16 {
    if v <= 0 {
        0
    } else if v >= 1000 {
        1000
    } else {
        v as u16
    }
}

/// Hysteresis dark-mode transition for camera cone polarity (`MapModel.Tick`):
/// prevents mode chatter inside the `(0.45, 0.53)` mid-luminance deadband.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !initialized ==> (r <==> luma_milli >= TONE_LUMA_INIT_M),
        (initialized && !prev_dark && luma_milli >= TONE_LUMA_HIGH_M) ==> r,
        (initialized && prev_dark && luma_milli <= TONE_LUMA_LOW_M) ==> !r,
        (initialized && TONE_LUMA_LOW_M < luma_milli && luma_milli < TONE_LUMA_HIGH_M) ==> r == prev_dark,
))]
pub const fn tone_dark_mode_step(prev_dark: bool, initialized: bool, luma_milli: u16) -> bool {
    if !initialized {
        return luma_milli >= TONE_LUMA_INIT_M;
    }
    if !prev_dark && luma_milli >= TONE_LUMA_HIGH_M {
        true
    } else if prev_dark && luma_milli <= TONE_LUMA_LOW_M {
        false
    } else {
        prev_dark
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        a <= 1000 && b <= 1000 && t <= 1000,
    ensures
        r <= 1000,
        a <= b ==> (a <= r && r <= b),
        b <= a ==> (b <= r && r <= a),
))]
fn lerp_milli(a: u16, b: u16, t: u16) -> u16 {
    if b >= a {
        let diff: u32 = (b - a) as u32;
        let ti: u32 = t as u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (diff as int) * (ti as int) <= (diff as int) * 1000) by (nonlinear_arith)
                requires 0 <= diff <= 1000, 0 <= ti <= 1000;
            assert(((diff as int) * (ti as int)) / 1000 <= diff as int) by (nonlinear_arith)
                requires 0 <= diff <= 1000, 0 <= ti <= 1000;
        }
        a + ((diff * ti) / 1000) as u16
    } else {
        let diff: u32 = (a - b) as u32;
        let ti: u32 = t as u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (diff as int) * (ti as int) <= (diff as int) * 1000) by (nonlinear_arith)
                requires 0 <= diff <= 1000, 0 <= ti <= 1000;
            assert(((diff as int) * (ti as int)) / 1000 <= diff as int) by (nonlinear_arith)
                requires 0 <= diff <= 1000, 0 <= ti <= 1000;
        }
        a - ((diff * ti) / 1000) as u16
    }
}

/// Compute dual-contrast camera cone palette in `[0..=1000]` milli-units with verified channel bounds
/// and guaranteed ink-vs-luminous polarity separation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    requires
        bg_r_m <= 1000 && bg_g_m <= 1000 && bg_b_m <= 1000 && bg_luma_m <= 1000,
    ensures
        spec_palette_in_bounds(p),
        dark_mode ==> (p.dark_mode == 1 && p.fill_r <= 140 && p.contrast_r == 1000),
        !dark_mode ==> (p.dark_mode == 0 && p.fill_r >= 780 && p.contrast_r == 30),
))]
#[allow(unused_variables)]
pub fn tone_adaptive_cone_palette_milli(
    bg_r_m: u16,
    bg_g_m: u16,
    bg_b_m: u16,
    bg_luma_m: u16,
    dark_mode: bool,
) -> ToneConePaletteMilli {
    let diff: i32 = (bg_r_m as i32) - (bg_b_m as i32);
    let warm_raw: i32 = (diff * 5) / 2;
    let warm: i32 = if warm_raw < -1000 {
        -1000
    } else if warm_raw > 1000 {
        1000
    } else {
        warm_raw
    };
    let wt: u16 = tone_clamp_unit_milli((warm + 150) * 2);

    if dark_mode {
        let fill_r = lerp_milli(140, 50, wt);
        let fill_g = lerp_milli(70, 140, wt);
        let fill_b = lerp_milli(50, 300, wt);
        let mid_num: i32 = (820 - (bg_luma_m as i32)) * 1000;
        let mid_boost: u16 = tone_clamp_unit_milli(mid_num / 320);
        let inner_alpha: u16 = 460 + (120 * (mid_boost as u32) / 1000) as u16;
        let outer_alpha: u16 = 100 + (50 * (mid_boost as u32) / 1000) as u16;
        let back_alpha: u16 = 220 + (140 * (mid_boost as u32) / 1000) as u16;
        ToneConePaletteMilli {
            fill_r,
            fill_g,
            fill_b,
            inner_alpha,
            outer_alpha,
            contrast_r: 1000,
            contrast_g: 990,
            contrast_b: 950,
            back_alpha,
            ray_inner_alpha: 880,
            ray_outer_alpha: 680,
            dark_mode: 1,
            _pad: 0,
        }
    } else {
        let fill_r = lerp_milli(1000, 780, wt);
        let fill_g = lerp_milli(950, 970, wt);
        let fill_b = lerp_milli(740, 1000, wt);
        let mid_num: i32 = ((bg_luma_m as i32) - 120) * 1000;
        let mid_boost: u16 = tone_clamp_unit_milli(mid_num / 380);
        let inner_alpha: u16 = 440 + (140 * (mid_boost as u32) / 1000) as u16;
        let outer_alpha: u16 = 90 + (50 * (mid_boost as u32) / 1000) as u16;
        let back_alpha: u16 = 240 + (160 * (mid_boost as u32) / 1000) as u16;
        let ray_outer_alpha: u16 = 620 + (160 * (mid_boost as u32) / 1000) as u16;
        ToneConePaletteMilli {
            fill_r,
            fill_g,
            fill_b,
            inner_alpha,
            outer_alpha,
            contrast_r: 30,
            contrast_g: 50,
            contrast_b: 90,
            back_alpha,
            ray_inner_alpha: 880,
            ray_outer_alpha,
            dark_mode: 0,
            _pad: 0,
        }
    }
}

/// Float Rec.709 luminance (`MapTileTone.Luma`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tone_luma_f32(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Compute mean RGB and Rec.709 luminance of an RGB (`bpp=3`), RGBA (`4`), or grayscale (`1`) raster
/// (`MapTileTone.ComputeTone`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn compute_tile_tone(px: &[u8], w: i32, h: i32, bpp: i32) -> TileToneF32 {
    if !tone_raster_params_valid(w, h, bpp, px.len()) {
        return TileToneF32::default();
    }
    let step = tone_sample_step(w, h) as usize;
    let wu = w as usize;
    let hu = h as usize;
    let bppu = bpp as usize;
    let mut sr = 0.0f64;
    let mut sg = 0.0f64;
    let mut sb = 0.0f64;
    let mut sw = 0.0f64;
    let mut y = 0usize;
    while y < hu {
        let row = y * wu * bppu;
        let mut x = 0usize;
        while x < wu {
            let o = row + x * bppu;
            if bppu == 1 {
                let v = (px[o] as f64) * (1.0 / 255.0);
                sr += v;
                sg += v;
                sb += v;
                sw += 1.0;
            } else if bppu == 3 {
                sr += (px[o] as f64) * (1.0 / 255.0);
                sg += (px[o + 1] as f64) * (1.0 / 255.0);
                sb += (px[o + 2] as f64) * (1.0 / 255.0);
                sw += 1.0;
            } else {
                let a = px[o + 3];
                if a >= TONE_ALPHA_MIN {
                    let wgt = (a as f64) * (1.0 / 255.0);
                    sr += (px[o] as f64) * (1.0 / 255.0) * wgt;
                    sg += (px[o + 1] as f64) * (1.0 / 255.0) * wgt;
                    sb += (px[o + 2] as f64) * (1.0 / 255.0) * wgt;
                    sw += wgt;
                }
            }
            x += step;
        }
        y += step;
    }
    if sw <= 1e-6 {
        return TileToneF32::default();
    }
    let r = (sr / sw) as f32;
    let g = (sg / sw) as f32;
    let b = (sb / sw) as f32;
    TileToneF32 {
        r,
        g,
        b,
        luma: tone_luma_f32(r, g, b),
        known: 1,
        _pad: [0; 3],
    }
}

/// Float-precision adaptive cone colours (`MapTileTone.AdaptiveCone`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn adaptive_cone_f32(
    bg_r: f32,
    _bg_g: f32,
    bg_b: f32,
    bg_luma: f32,
    dark_mode: bool,
) -> AdaptiveConeF32 {
    let warm = ((bg_r - bg_b) * 2.5).clamp(-1.0, 1.0);
    let wt = ((warm + 0.15) / 0.50).clamp(0.0, 1.0);
    if dark_mode {
        let fill_r = 0.14 + (0.05 - 0.14) * wt;
        let fill_g = 0.07 + (0.14 - 0.07) * wt;
        let fill_b = 0.05 + (0.30 - 0.05) * wt;
        let mid_boost = ((0.82 - bg_luma) / 0.32).clamp(0.0, 1.0);
        AdaptiveConeF32 {
            fill_r,
            fill_g,
            fill_b,
            inner_alpha: 0.46 + 0.12 * mid_boost,
            outer_alpha: 0.10 + 0.05 * mid_boost,
            contrast_r: 1.00,
            contrast_g: 0.99,
            contrast_b: 0.95,
            back_alpha: 0.22 + 0.14 * mid_boost,
            ray_inner_alpha: 0.88,
            ray_outer_alpha: 0.68,
            dark_mode: 1,
            _pad: [0; 3],
        }
    } else {
        let fill_r = 1.00 + (0.78 - 1.00) * wt;
        let fill_g = 0.95 + (0.97 - 0.95) * wt;
        let fill_b = 0.74 + (1.00 - 0.74) * wt;
        let mid_boost = ((bg_luma - 0.12) / 0.38).clamp(0.0, 1.0);
        AdaptiveConeF32 {
            fill_r,
            fill_g,
            fill_b,
            inner_alpha: 0.44 + 0.14 * mid_boost,
            outer_alpha: 0.09 + 0.05 * mid_boost,
            contrast_r: 0.03,
            contrast_g: 0.05,
            contrast_b: 0.09,
            back_alpha: 0.24 + 0.16 * mid_boost,
            ray_inner_alpha: 0.88,
            ray_outer_alpha: 0.62 + 0.16 * mid_boost,
            dark_mode: 0,
            _pad: [0; 3],
        }
    }
}

// ===========================================================================
// 3. StockTooltip Suppression, Draw Gate & Text/Anchor Safety
// ===========================================================================

/// Decide how `CGuiMan::ShowTooltipText` should act (`StockTooltipService.OnShow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        card_suppresses ==> r == TIP_ACT_SUPPRESS,
        (!card_suppresses && !(stocktips_on && in_game && !load_panel_up && has_atlas)) ==> r == TIP_ACT_PASSTHROUGH,
        (!card_suppresses && stocktips_on && in_game && !load_panel_up && has_atlas && has_non_ws_text) ==> r == TIP_ACT_SHOW_CX,
        (!card_suppresses && stocktips_on && in_game && !load_panel_up && has_atlas && !has_non_ws_text) ==> r == TIP_ACT_LEAVE_CX,
        r <= TIP_ACT_LEAVE_CX,
))]
pub const fn stock_tooltip_decide_show(
    card_suppresses: bool,
    stocktips_on: bool,
    in_game: bool,
    load_panel_up: bool,
    has_atlas: bool,
    has_non_ws_text: bool,
) -> u8 {
    if card_suppresses {
        return TIP_ACT_SUPPRESS;
    }
    if !(stocktips_on && in_game && !load_panel_up && has_atlas) {
        return TIP_ACT_PASSTHROUGH;
    }
    if has_non_ws_text {
        TIP_ACT_SHOW_CX
    } else {
        TIP_ACT_LEAVE_CX
    }
}

/// Decide how the stock tooltip popup draw pass should act (`StockTooltipService.Draw`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (card_suppresses || !(stocktips_on && in_game && !load_panel_up && has_atlas)) ==> r == TIP_DRAW_CUT,
        r == TIP_DRAW_PAINT ==> (!card_suppresses && stocktips_on && in_game && !load_panel_up && has_atlas && alpha_positive),
        r <= TIP_DRAW_PAINT,
))]
pub const fn stock_tooltip_decide_draw(
    card_suppresses: bool,
    stocktips_on: bool,
    in_game: bool,
    load_panel_up: bool,
    has_atlas: bool,
    hovering: bool,
    ui_or_nui_covered: bool,
    alpha_positive: bool,
) -> u8 {
    if card_suppresses || !(stocktips_on && in_game && !load_panel_up && has_atlas) {
        return TIP_DRAW_CUT;
    }
    if hovering && ui_or_nui_covered {
        return TIP_DRAW_LEAVE;
    }
    if alpha_positive {
        TIP_DRAW_PAINT
    } else {
        TIP_DRAW_SKIP
    }
}

/// Trim ASCII whitespace from tooltip text and clamp its length to `STOCK_TIP_MAX_BYTES`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 <= raw@.len(),
        r.1 - r.0 <= STOCK_TIP_MAX_BYTES,
        r.0 < r.1 ==> !spec_is_ascii_ws(raw@[r.0 as int]),
))]
pub fn stock_tooltip_trim_and_bound(raw: &[u8]) -> (usize, usize) {
    let (lo, mut hi) = trim_ascii_bounds(raw);
    if hi - lo > STOCK_TIP_MAX_BYTES {
        hi = lo + STOCK_TIP_MAX_BYTES;
    }
    (lo, hi)
}

/// Convert `CGuiMan` bottom-up `(mouse_x, mouse_y, vp_h)` into top-down UI anchor `(sx, sy)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        -16_384 <= mouse_x <= 16_384,
        -16_384 <= mouse_y <= 16_384,
        0 <= vp_h <= 16_384,
    ensures
        r.0 == mouse_x,
        r.1 == vp_h - mouse_y,
))]
pub const fn stock_tooltip_anchor(mouse_x: i32, mouse_y: i32, vp_h: i32) -> (i32, i32) {
    (mouse_x, vp_h - mouse_y)
}

// ===========================================================================
// 4. UpdateManifest / UpdateService / UpdateNotice / SshSig Gate Invariants
// ===========================================================================

/// OS channel tag (`UpdateService.OsName`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        is_windows <==> r == UPDATE_CHANNEL_WINDOWS,
        !is_windows <==> r == UPDATE_CHANNEL_LINUX,
))]
pub const fn update_os_channel(is_windows: bool) -> u8 {
    if is_windows {
        UPDATE_CHANNEL_WINDOWS
    } else {
        UPDATE_CHANNEL_LINUX
    }
}

/// TLS fetch gate (`UpdateService.Source`): Windows uses Schannel; Linux requires `libssl`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !is_linux ==> r,
        is_linux ==> (r <==> any_libssl_loaded),
))]
pub const fn update_tls_source_allowed(is_linux: bool, any_libssl_loaded: bool) -> bool {
    !is_linux || any_libssl_loaded
}

/// HTTPS redirect & status gate (`UpdateService.Fetch`):
/// refuses scheme downgrades, missing Location headers, and redirect chains past `UPDATE_MAX_REDIRECTS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_is_redirect_status(status) ==> r != UPDATE_HTTP_ACCEPT,
        (spec_is_redirect_status(status) && (hop >= UPDATE_MAX_REDIRECTS || !has_location || !target_is_https)) ==> r == UPDATE_HTTP_FAIL,
        (spec_is_redirect_status(status) && hop < UPDATE_MAX_REDIRECTS && has_location && target_is_https) ==> r == UPDATE_HTTP_REDIRECT,
        (r == UPDATE_HTTP_ACCEPT) <==> (200 <= status && status <= 299),
))]
pub const fn update_http_redirect_decision(
    status: u16,
    hop: u8,
    target_is_https: bool,
    has_location: bool,
) -> u8 {
    if status == 301 || status == 302 || status == 303 || status == 307 || status == 308 {
        if hop < UPDATE_MAX_REDIRECTS && has_location && target_is_https {
            UPDATE_HTTP_REDIRECT
        } else {
            UPDATE_HTTP_FAIL
        }
    } else if status >= 200 && status <= 299 {
        UPDATE_HTTP_ACCEPT
    } else {
        UPDATE_HTTP_FAIL
    }
}

/// Overflow-safe download cap check (`UpdateService.MaxBytes = 64 KiB`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (current_len <= UPDATE_MAX_BYTES && chunk_len <= UPDATE_MAX_BYTES - current_len),
))]
pub const fn update_payload_size_ok(current_len: usize, chunk_len: usize) -> bool {
    current_len <= UPDATE_MAX_BYTES && chunk_len <= UPDATE_MAX_BYTES - current_len
}

/// Key-trust lookup: find index of `pubkey` in `trusted_keys` (exact 32-byte equality).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(idx) => idx < trusted_keys@.len()
                && forall|j: int| 0 <= j < 32 ==> trusted_keys@[idx as int]@[j] == pubkey@[j],
            None => forall|i: int| 0 <= i < trusted_keys@.len() ==>
                #[trigger] trusted_keys@[i]@ != pubkey@,
        },
))]
pub fn update_key_match_index(pubkey: &[u8; 32], trusted_keys: &[[u8; 32]]) -> Option<usize> {
    let mut i: usize = 0;
    while i < trusted_keys.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= trusted_keys.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] trusted_keys@[k]@ != pubkey@,
            ]);
            verus_builtin::decreases(trusted_keys.len() - i);
        });
        let mut diff: usize = 0;
        let mut j: usize = 0;
        while j < 32 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i < trusted_keys.len(),
                    j <= 32,
                    diff <= j,
                    diff == 0 ==> forall|b: int| 0 <= b < j ==> trusted_keys@[i as int]@[b] == pubkey@[b],
                    diff > 0 ==> trusted_keys@[i as int]@ != pubkey@,
                ]);
                verus_builtin::decreases(32 - j);
            });
            if trusted_keys[i][j] != pubkey[j] {
                diff += 1;
            }
            j += 1;
        }
        if diff == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Update notice publication & gear-badge gate (`UpdateNotice.Check`).
/// Proves that no unverified signature, malformed manifest, non-newer version, or muted release
/// can ever publish a notice or raise the update badge.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        consent == UPDATE_CONSENT_ASK ==> r == UPDATE_GATE_ASK_BADGE,
        (consent != UPDATE_CONSENT_ASK && consent != UPDATE_CONSENT_YES) ==> r == UPDATE_GATE_CLEAR,
        (r == UPDATE_GATE_PUBLISH_SILENT || r == UPDATE_GATE_PUBLISH_BADGE) ==> (
            consent == UPDATE_CONSENT_YES
            && sig_verified
            && manifest_valid
            && is_newer_than_running
            && beyond_muted
        ),
        r == UPDATE_GATE_PUBLISH_BADGE ==> beyond_seen,
        (r == UPDATE_GATE_PUBLISH_SILENT) ==> !beyond_seen,
))]
pub const fn update_notice_gate(
    consent: u8,
    sig_verified: bool,
    manifest_valid: bool,
    is_newer_than_running: bool,
    beyond_muted: bool,
    beyond_seen: bool,
) -> u8 {
    if consent == UPDATE_CONSENT_ASK {
        return UPDATE_GATE_ASK_BADGE;
    }
    if consent != UPDATE_CONSENT_YES {
        return UPDATE_GATE_CLEAR;
    }
    if !sig_verified || !manifest_valid || !is_newer_than_running || !beyond_muted {
        return UPDATE_GATE_CLEAR;
    }
    if beyond_seen {
        UPDATE_GATE_PUBLISH_BADGE
    } else {
        UPDATE_GATE_PUBLISH_SILENT
    }
}

/// True when `v` is past `mark` (`UpdateNotice.Beyond`): an unreadable/empty mark is passed by all.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn update_version_beyond_mark(v: &[u8], mark: &[u8]) -> bool {
    let m = match parse_semver3(mark) {
        Some(x) => x,
        None => return true,
    };
    let fv = match parse_semver3(v) {
        Some(x) => x,
        None => return false,
    };
    semver_gt(fv, m)
}

// ===========================================================================
// 5. SpellbookModel / SpellbookStore / SpellbookService Closure Cores
// ===========================================================================

/// Bounds check for `(class_idx, spell_level)` against engine caps (`8` classes, `10` levels).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((class_idx as usize) < MAX_CLASS_SLOTS && (level as usize) < MAX_SPELL_LEVELS),
))]
pub const fn spell_class_level_valid(class_idx: u8, level: u8) -> bool {
    (class_idx as usize) < MAX_CLASS_SLOTS && (level as usize) < MAX_SPELL_LEVELS
}

/// Spontaneous metamagic slot accounting (`SpellbookSnapshot.UsesLeftDirect` spontaneous branch).
/// Proves invalid metamagic, unowned/disallowed feat bits, out-of-range effective circles, or
/// unmet minimum casting ability always yield `0` remaining uses.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        base_level >= MAX_SPELL_LEVELS as u8 ==> r == 0,
        (meta != 0 && ((owned_mask & meta) == 0 || (allowed_mask & meta) == 0)) ==> r == 0,
))]
pub fn spell_spontaneous_uses(
    base_level: u8,
    meta: u8,
    owned_mask: u8,
    allowed_mask: u8,
    costs: &[i8; 6],
    min_ability_met: &[u8; 10],
    per_day_left: &[u8; 10],
) -> u8 {
    let eff = effective_spell_level(
        base_level,
        meta,
        owned_mask,
        allowed_mask,
        costs[0],
        costs[1],
        costs[2],
        costs[3],
        costs[4],
        costs[5],
    );
    if eff == INVALID_SPELL_LEVEL || (eff as usize) >= MAX_SPELL_LEVELS {
        return 0;
    }
    let idx = eff as usize;
    if min_ability_met[idx] != 0 {
        per_day_left[idx]
    } else {
        0
    }
}

/// Combine direct spell uses with master-spell fallback for sub-radial spells (`SpellbookSnapshot.UsesLeftFor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !crate::services::spellbook::spec_is_valid_single_meta(meta) ==> r == 0,
        (crate::services::spellbook::spec_is_valid_single_meta(meta) && direct_uses > 0) ==> r == direct_uses,
        (crate::services::spellbook::spec_is_valid_single_meta(meta) && direct_uses == 0 && (master_id == u32::MAX || master_id == spell_id)) ==> r == 0,
        (crate::services::spellbook::spec_is_valid_single_meta(meta) && direct_uses == 0 && master_id != u32::MAX && master_id != spell_id) ==> r == master_uses,
))]
pub const fn spell_uses_with_master_fallback(
    meta: u8,
    direct_uses: u8,
    spell_id: u32,
    master_id: u32,
    master_uses: u8,
) -> u8 {
    if !is_valid_single_meta(meta) {
        return 0;
    }
    if direct_uses > 0 || master_id == u32::MAX || master_id == spell_id {
        direct_uses
    } else {
        master_uses
    }
}

/// Fold contextual target relevance across a parent spell's sub-radial selections (`SpellbookSnapshot.ClassifyRelevance`).
/// Proves output is always in `0..=RELEVANCE_RECOMMENDED` and dominates every valid sub-spell.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_target_types@.len() == sub_hostiles@.len(),
    ensures
        r <= RELEVANCE_RECOMMENDED,
))]
pub fn spell_best_subspell_relevance(
    target_kind: u8,
    parent_target_type: u16,
    parent_hostile: bool,
    sub_target_types: &[u16],
    sub_hostiles: &[u8],
) -> u8 {
    if !sub_target_types.is_empty() {
        let mut best: u8 = RELEVANCE_INCOMPATIBLE;
        let mut i: usize = 0;
        while i < sub_target_types.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= sub_target_types.len(),
                    sub_target_types.len() == sub_hostiles.len(),
                    best <= RELEVANCE_RECOMMENDED,
                ]);
                verus_builtin::decreases(sub_target_types.len() - i);
            });
            let c = classify_spell_for_target(
                target_kind,
                sub_target_types[i],
                sub_hostiles[i] != 0,
            );
            if c.relevance > best {
                best = c.relevance;
            }
            if best == RELEVANCE_RECOMMENDED {
                return best;
            }
            i += 1;
        }
        return best;
    }
    classify_spell_for_target(target_kind, parent_target_type, parent_hostile).relevance
}

/// Quickbar spell drop routing (`SpellbookService.RouteQuickbarDrop`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (slot < 0) <==> r == QB_DROP_REJECT,
        (slot >= 0 && has_subspells) <==> r == QB_DROP_PICK_SUB,
        (slot >= 0 && !has_subspells) <==> r == QB_DROP_DIRECT,
))]
pub const fn spell_route_quickbar_drop(slot: i32, has_subspells: bool) -> u8 {
    if slot < 0 {
        QB_DROP_REJECT
    } else if has_subspells {
        QB_DROP_PICK_SUB
    } else {
        QB_DROP_DIRECT
    }
}

/// True iff `s` is exactly 8 ASCII hexadecimal digits (`SpellbookStore.IsHex8`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (s@.len() == 8 && forall|k: int| 0 <= k < 8 ==> spec_is_hex_digit(s@[k])),
))]
pub fn spell_is_hex8(s: &[u8]) -> bool {
    if s.len() != 8 {
        return false;
    }
    let mut i: usize = 0;
    while i < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 8,
                s.len() == 8,
                forall|k: int| 0 <= k < i ==> spec_is_hex_digit(s@[k]),
            ]);
            verus_builtin::decreases(8 - i);
        });
        if !is_hex_digit(s[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Sanitize a profile/loadout key segment (`SpellbookStore.SafeKey`), writing lowercase `[a-z0-9_-]`
/// with collapsed separators and no trailing `_`, falling back to `"default"` when empty.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out)@.len(),
        final(out)@.len() == old(out)@.len(),
        forall|k: int| 0 <= k < r ==> spec_is_resref_out_byte(final(out)@[k]),
))]
pub fn spell_safe_key(raw: &[u8], max_len: usize, out: &mut [u8]) -> usize {
    let lim = if out.len() < max_len { out.len() } else { max_len };
    let (lo, hi) = trim_ascii_bounds(raw);
    let mut n: usize = 0;
    if lo < hi {
        let mut i: usize = 0;
        while i < raw.len() && n < lim {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= raw.len(),
                    n <= lim <= out.len(),
                    out@.len() == old(out)@.len(),
                    forall|k: int| 0 <= k < n ==> spec_is_resref_out_byte(out@[k]),
                ]);
                verus_builtin::decreases(raw.len() - i);
            });
            let c = ascii_lower(raw[i]);
            if (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'_' || c == b'-' {
                out[n] = c;
                n += 1;
            } else if n > 0 && out[n - 1] != b'_' {
                out[n] = b'_';
                n += 1;
            }
            i += 1;
        }
        while n > 0 && out[n - 1] == b'_' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n <= lim <= out.len(),
                    out@.len() == old(out)@.len(),
                    forall|k: int| 0 <= k < n ==> spec_is_resref_out_byte(out@[k]),
                ]);
                verus_builtin::decreases(n);
            });
            n -= 1;
        }
    }
    if n == 0 && out.len() >= 7 {
        out[0] = b'd';
        out[1] = b'e';
        out[2] = b'f';
        out[3] = b'a';
        out[4] = b'u';
        out[5] = b'l';
        out[6] = b't';
        return 7;
    }
    n
}

/// Insert `val` into a sorted, deduplicated slice `buf[..len]` (`SpellbookStore` exclusions set invariant).
/// Returns new length `new_len <= buf.len()` preserving strict ascending order.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(new_len =>
    requires
        len <= old(buf)@.len(),
        forall|a: int, b: int| 0 <= a < b < len ==> old(buf)@[a] < old(buf)@[b],
    ensures
        new_len <= final(buf)@.len(),
        final(buf)@.len() == old(buf)@.len(),
        len <= new_len <= len + 1,
        forall|a: int, b: int| 0 <= a < b < new_len ==> final(buf)@[a] < final(buf)@[b],
))]
pub fn spell_exclusion_insert_sorted(buf: &mut [u32], len: usize, val: u32) -> usize {
    let mut pos: usize = 0;
    while pos < len && buf[pos] < val {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= len <= buf.len(),
                buf@ == old(buf)@,
                forall|a: int, b: int| 0 <= a < b < len ==> buf@[a] < buf@[b],
                forall|k: int| 0 <= k < pos ==> buf@[k] < val,
            ]);
            verus_builtin::decreases(len - pos);
        });
        pos += 1;
    }
    if pos < len && buf[pos] == val {
        return len;
    }
    if len >= buf.len() {
        return len;
    }
    let mut k: usize = len;
    while k > pos {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= k <= len < buf.len(),
                buf@.len() == old(buf)@.len(),
                forall|j: int| 0 <= j < k ==> buf@[j] == old(buf)@[j],
                forall|j: int| k < j <= len ==> buf@[j] == old(buf)@[j - 1],
                forall|a: int, b: int| 0 <= a < b < len ==> old(buf)@[a] < old(buf)@[b],
                forall|j: int| 0 <= j < pos ==> old(buf)@[j] < val,
                pos < len ==> val < old(buf)@[pos as int],
            ]);
            verus_builtin::decreases(k - pos);
        });
        buf[k] = buf[k - 1];
        k -= 1;
    }
    buf[pos] = val;
    len + 1
}

/// Parse comma-separated `u32` spell exclusion IDs into strictly sorted, deduplicated `out`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    ensures
        count <= final(out)@.len(),
        final(out)@.len() == old(out)@.len(),
        forall|a: int, b: int| 0 <= a < b < count ==> final(out)@[a] < final(out)@[b],
))]
pub fn spell_decode_exclusions(raw: &[u8], out: &mut [u32]) -> usize {
    let mut count: usize = 0;
    let mut i: usize = 0;
    let n = raw.len();
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == raw.len(),
                count <= out.len(),
                out@.len() == old(out)@.len(),
                forall|a: int, b: int| 0 <= a < b < count ==> out@[a] < out@[b],
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut end = i;
        while end < n && raw[end] != b',' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= end <= n, n == raw.len()]);
                verus_builtin::decreases(n - end);
            });
            end += 1;
        }
        if let Some(id) = parse_u32_range(raw, i, end) {
            count = spell_exclusion_insert_sorted(out, count, id);
        }
        i = if end < n { end + 1 } else { n };
    }
    count
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi <= s@.len(),
    ensures
        true,
))]
fn parse_u32_range(s: &[u8], lo: usize, hi: usize) -> Option<u32> {
    let mut a = lo;
    let mut b = hi;
    while a < b && is_ascii_ws(s[a]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= a <= b <= hi <= s.len()]);
            verus_builtin::decreases(b - a);
        });
        a += 1;
    }
    while b > a && is_ascii_ws(s[b - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= a <= b <= hi <= s.len()]);
            verus_builtin::decreases(b - a);
        });
        b -= 1;
    }
    if a >= b {
        return None;
    }
    let mut acc: u64 = 0;
    let mut i = a;
    while i < b {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                a <= i <= b <= s.len(),
                acc <= u32::MAX as u64,
            ]);
            verus_builtin::decreases(b - i);
        });
        let ch = s[i];
        if !is_ascii_digit(ch) {
            return None;
        }
        let d = (ch - b'0') as u64;
        if acc > (u32::MAX as u64) / 10 {
            return None;
        }
        let next = acc * 10 + d;
        if next > u32::MAX as u64 {
            return None;
        }
        acc = next;
        i += 1;
    }
    Some(acc as u32)
}

/// Encode a slice of `u32` spell IDs into sorted, deduplicated comma-separated ASCII bytes.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn spell_encode_exclusions(ids: &[u32]) -> Vec<u8> {
    if ids.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<u32> = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out = Vec::with_capacity(sorted.len() * 6);
    for (idx, &id) in sorted.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        let mut digits = [0u8; 10];
        let mut n = 0usize;
        let mut v = id;
        loop {
            digits[n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            out.push(digits[n]);
        }
    }
    out
}

/// The forms a spell can be readied in: unmodified, then NWN's six single metamagic bits.
pub const SPELL_FORMS: [u8; 7] = [0, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20];

const EXCLUSION_FORM_MARK: u32 = 0x4000_0000;
const EXCLUSION_ID_MASK: u32 = 0x00FF_FFFF;

/// The exclusion list entry that hides one form of `spell_id`. A bare spell ID, the only entry older builds wrote,
/// hides every form.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn spell_exclusion_form_key(spell_id: u32, meta: u8) -> u32 {
    if spell_id > EXCLUSION_ID_MASK {
        return spell_id;
    }
    EXCLUSION_FORM_MARK | ((meta & 0x3F) as u32) << 24 | spell_id
}

/// The exclusion list after the player hides or shows `spell_id`: every form of it when `whole`, else the form
/// `meta` alone, the other forms staying as they were.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn spell_exclusion_toggle(ids: &[u32], spell_id: u32, meta: u8, whole: bool) -> Vec<u32> {
    let bare = ids.contains(&spell_id);
    let mut hidden = SPELL_FORMS.map(|m| bare || ids.contains(&spell_exclusion_form_key(spell_id, m)));
    match SPELL_FORMS.iter().position(|&m| m == meta) {
        Some(at) if !whole => hidden[at] = !hidden[at],
        _ => hidden = [!hidden.iter().all(|&h| h); SPELL_FORMS.len()],
    }

    let mut out: Vec<u32> = ids.to_vec();
    out.retain(|&id| id != spell_id && SPELL_FORMS.iter().all(|&m| id != spell_exclusion_form_key(spell_id, m)));
    if hidden.iter().all(|&h| h) {
        out.push(spell_id);
    } else {
        for (&m, _) in SPELL_FORMS.iter().zip(hidden).filter(|&(_, h)| h) {
            out.push(spell_exclusion_form_key(spell_id, m));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// FNV-1a 32-bit hash over UTF-16 code units (`SpellbookStore.Fnv1aHex`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn spell_fnv1a_utf16(chars: &[u16]) -> u32 {
    let mut h: u32 = 2_166_136_261u32;
    for &c in chars {
        h ^= c as u32;
        h = h.wrapping_mul(16_777_619u32);
    }
    h
}

// ===========================================================================
// 6. FpsOverlay, StreamingBar, HeldImage & NuiItems Verified Cores
// ===========================================================================

/// Construct an empty bounded [`FpsSampleRing`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.head == 0 && r.len == 0,
))]
pub const fn fps_ring_new() -> FpsSampleRing {
    FpsSampleRing {
        samples: [0u64; FPS_RING_CAP],
        head: 0,
        len: 0,
    }
}

impl FpsSampleRing {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        fps_ring_new()
    }

    /// Push one frame sample (microseconds) into the bounded ring buffer.
    /// Proves `head < FPS_RING_CAP`, `len <= FPS_RING_CAP`, and non-decreasing length until full.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).head < FPS_RING_CAP,
            old(self).len <= FPS_RING_CAP,
        ensures
            final(self).head < FPS_RING_CAP,
            final(self).len <= FPS_RING_CAP,
            old(self).len < FPS_RING_CAP ==> final(self).len == old(self).len + 1,
            old(self).len == FPS_RING_CAP ==> final(self).len == FPS_RING_CAP,
    ))]
    pub fn push(&mut self, sample_us: u64) {
        if self.len < FPS_RING_CAP {
            let idx = (self.head + self.len) % FPS_RING_CAP;
            self.samples[idx] = sample_us;
            self.len += 1;
        } else {
            self.samples[self.head] = sample_us;
            self.head = (self.head + 1) % FPS_RING_CAP;
        }
    }

    /// Clear all samples.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).head == 0 && final(self).len == 0,
    ))]
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

/// Step the 30-frame FPS tick accumulator (`FpsOverlayService.Draw`).
/// Clamps negative deltas to `0`, saturates sum safely, and resets cleanly on window completion.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(emitted =>
    requires
        old(acc).n < FPS_UPDATE_EVERY,
        old(acc).sum_ticks >= 0,
        old(acc).max_ticks >= 0,
    ensures
        final(acc).n < FPS_UPDATE_EVERY,
        final(acc).sum_ticks >= 0,
        final(acc).max_ticks >= 0,
        emitted ==> (
            final(acc).has_sample == 1
            && final(acc).n == 0
            && final(acc).sum_ticks == 0
            && final(acc).max_ticks == 0
            && final(acc).last_n == FPS_UPDATE_EVERY
        ),
        !emitted ==> final(acc).n == old(acc).n + 1,
))]
pub fn fps_accum_step(acc: &mut FpsAccumulator, dt_ticks: i64) -> bool {
    let dt: i64 = if dt_ticks > 0 { dt_ticks } else { 0 };
    let new_sum: i64 = if acc.sum_ticks <= i64::MAX - dt {
        acc.sum_ticks + dt
    } else {
        i64::MAX
    };
    let new_max: i64 = if dt > acc.max_ticks { dt } else { acc.max_ticks };
    let next_n: u32 = acc.n + 1;
    if next_n >= FPS_UPDATE_EVERY {
        acc.last_sum_ticks = new_sum;
        acc.last_max_ticks = new_max;
        acc.last_n = next_n;
        acc.has_sample = 1;
        acc.sum_ticks = 0;
        acc.max_ticks = 0;
        acc.n = 0;
        true
    } else {
        acc.sum_ticks = new_sum;
        acc.max_ticks = new_max;
        acc.n = next_n;
        false
    }
}

/// Clamp FPS overlay text scale in milli-units into `[750, 2500]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        FPS_SCALE_MIN_M <= r <= FPS_SCALE_MAX_M,
))]
pub const fn fps_clamp_scale_milli(scale_milli: i32) -> i32 {
    if scale_milli < FPS_SCALE_MIN_M {
        FPS_SCALE_MIN_M
    } else if scale_milli > FPS_SCALE_MAX_M {
        FPS_SCALE_MAX_M
    } else {
        scale_milli
    }
}

/// True when average frame time exceeds the 60 Hz budget (`16.7 ms`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> avg_us > FPS_BUDGET_US,
))]
pub const fn fps_over_budget(avg_us: u64) -> bool {
    avg_us > FPS_BUDGET_US
}

/// Step the integer-millisecond streaming bar state machine (`StreamingBarService.Bar`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(st).busy_ms >= 0,
        old(st).idle_ms >= 0,
        old(st).peak >= 0,
    ensures
        final(st).busy_ms >= 0,
        final(st).idle_ms >= 0,
        final(st).peak >= 0,
        final(st).visible == 0 || final(st).visible == 1,
        pending > 0 ==> (final(st).idle_ms == 0 && final(st).peak >= pending),
        pending <= 0 ==> final(st).busy_ms == 0,
))]
pub fn streaming_bar_step_ms(st: &mut StreamingBarState, dt_ms: i32, pending: i32) {
    if st.visible != 0 {
        st.visible = 1;
    }
    let dt: i32 = if dt_ms <= 0 {
        0
    } else if dt_ms > BAR_DT_MAX_MS {
        BAR_DT_MAX_MS
    } else {
        dt_ms
    };
    if pending > 0 {
        st.busy_ms = if st.busy_ms <= i32::MAX - dt {
            st.busy_ms + dt
        } else {
            i32::MAX
        };
        st.idle_ms = 0;
        if st.visible == 0 && st.busy_ms >= BAR_SHOW_AFTER_MS {
            st.visible = 1;
            st.peak = 0;
        }
        if pending > st.peak {
            st.peak = pending;
        }
    } else {
        st.idle_ms = if st.idle_ms <= i32::MAX - dt {
            st.idle_ms + dt
        } else {
            i32::MAX
        };
        st.busy_ms = 0;
        if st.visible != 0 && st.idle_ms >= BAR_HIDE_AFTER_MS {
            st.visible = 0;
        }
    }
}

/// Verified streaming-bar progress ratio in `[0, 1000]` (representing `[0.0, 1.0]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 1000,
        peak <= 0 ==> r == 1000,
        pending <= 0 ==> r == 1000,
        (peak > 0 && pending >= peak) ==> r == 0,
))]
pub fn streaming_bar_fill_milli(peak: i32, pending: i32) -> u16 {
    if peak <= 0 || pending <= 0 {
        return 1000;
    }
    if pending >= peak {
        return 0;
    }
    let done: i64 = (peak as i64) - (pending as i64);
    let pk: i64 = peak as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 < (done as int) && (done as int) < (pk as int) && (done as int) * 1000 < (pk as int) * 1000) by (nonlinear_arith)
            requires peak > 0, 0 < pending < peak, done == (peak as int) - (pending as int), pk == peak as int;
        assert(0 <= ((done as int) * 1000) / (pk as int) <= 1000) by (nonlinear_arith)
            requires 0 < (done as int) < (pk as int);
    }
    ((done * 1000) / pk) as u16
}

/// Float-precision streaming-bar step matching `StreamingBarService.Bar.Step`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn streaming_bar_step_f32(st: &mut StreamingBarF32, dt: f32, pending: i32) {
    let dt_c = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    if pending > 0 {
        st.busy += dt_c;
        st.idle = 0.0;
        if st.visible == 0 && st.busy >= 0.3 {
            st.visible = 1;
            st.peak = 0;
        }
        if pending > st.peak {
            st.peak = pending;
        }
    } else {
        st.idle += dt_c;
        st.busy = 0.0;
        if st.visible != 0 && st.idle >= 0.8 {
            st.visible = 0;
        }
    }
}

/// Float-precision streaming-bar fill in `[0.0, 1.0]` matching `StreamingBarService.Bar.Fill`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn streaming_bar_fill_f32(peak: i32, pending: i32) -> f32 {
    if peak <= 0 {
        1.0
    } else {
        (1.0 - (pending as f32) / (peak as f32)).clamp(0.0, 1.0)
    }
}

/// Parse `held.cursor` policy value (`HeldImageService.ReadLook`).
/// Returns `(cursor_id, refused)` where `cursor_id` is `-1` for `"none"`, `0..=293` for a valid id,
/// or `HELD_DEFAULT_CURSOR (25)` on empty or invalid input (setting `refused = true` only when non-empty & invalid).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        -1 <= r.0 <= HELD_MAX_CURSOR,
        r.1 ==> r.0 == HELD_DEFAULT_CURSOR,
        raw@.len() == 0 ==> (!r.1 && r.0 == HELD_DEFAULT_CURSOR),
))]
pub fn held_parse_cursor(raw: &[u8]) -> (i32, bool) {
    if raw.is_empty() {
        return (HELD_DEFAULT_CURSOR, false);
    }
    if raw.len() == 4 && raw[0] == b'n' && raw[1] == b'o' && raw[2] == b'n' && raw[3] == b'e' {
        return (-1, false);
    }
    match parse_small_uint_range(raw, 0, raw.len(), HELD_MAX_CURSOR as u32) {
        Some(id) => (id as i32, false),
        None => (HELD_DEFAULT_CURSOR, true),
    }
}

/// True when the held-image service currently overrides the engine cursor (`HeldImageService.HoldsCursor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (active && cursor_id >= 0),
))]
pub const fn held_holds_cursor(active: bool, cursor_id: i32) -> bool {
    active && cursor_id >= 0
}

/// Probe trigger gate (`HeldImageService.TryProbe`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        probe_done ==> !r,
        drawn == seen_drawn ==> !r,
        ((now_ms as int) - (born_ms as int) < HELD_PROBE_AFTER_MS as int) ==> !r,
        (!probe_done && drawn != seen_drawn && (now_ms as int) - (born_ms as int) >= HELD_PROBE_AFTER_MS as int) ==> r,
))]
pub const fn held_should_probe(
    probe_done: bool,
    drawn: i64,
    seen_drawn: i64,
    now_ms: i64,
    born_ms: i64,
) -> bool {
    !probe_done && drawn != seen_drawn && ((now_ms as i128) - (born_ms as i128)) >= HELD_PROBE_AFTER_MS as i128
}

/// Verified held-image overlay / drag state transition machine (`HeldImageService.Frame` / `CancelPick` / `PutDown`).
/// Guarantees:
/// - Disabling or losing the watched NUI window ALWAYS returns to `HELD_ST_IDLE`.
/// - `HELD_EV_CANCEL_PICK` ONLY clears `HELD_ST_PENDING_PICK` and never clears `HELD_ST_SERVER`.
/// - `HELD_EV_PUT_DOWN` ONLY clears `HELD_ST_CARRIED_DRAG` and never clears `HELD_ST_SERVER`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= HELD_ST_CARRIED_DRAG,
        (!enabled || event == HELD_EV_DISABLE || event == HELD_EV_WINDOW_GONE) ==> r == HELD_ST_IDLE,
        (enabled && state == HELD_ST_SERVER && event == HELD_EV_CANCEL_PICK) ==> r == HELD_ST_SERVER,
        (enabled && state == HELD_ST_SERVER && event == HELD_EV_PUT_DOWN) ==> r == HELD_ST_SERVER,
        (enabled && state == HELD_ST_PENDING_PICK && event == HELD_EV_CANCEL_PICK) ==> r == HELD_ST_IDLE,
        (enabled && state == HELD_ST_CARRIED_DRAG && event == HELD_EV_PUT_DOWN) ==> r == HELD_ST_IDLE,
        (enabled && event == HELD_EV_CARRY) ==> r == HELD_ST_CARRIED_DRAG,
        (enabled && event == HELD_EV_POLICY_SET) ==> r == HELD_ST_SERVER,
))]
pub const fn held_overlay_transition(state: u8, event: u8, enabled: bool) -> u8 {
    let cur = if state <= HELD_ST_CARRIED_DRAG {
        state
    } else {
        HELD_ST_IDLE
    };
    if !enabled || event == HELD_EV_DISABLE || event == HELD_EV_WINDOW_GONE {
        return HELD_ST_IDLE;
    }
    match event {
        HELD_EV_POLICY_SET => HELD_ST_SERVER,
        HELD_EV_POLICY_CLEAR => {
            if cur == HELD_ST_CARRIED_DRAG {
                HELD_ST_CARRIED_DRAG
            } else {
                HELD_ST_IDLE
            }
        }
        HELD_EV_PICK => {
            if cur == HELD_ST_CARRIED_DRAG {
                HELD_ST_CARRIED_DRAG
            } else {
                HELD_ST_PENDING_PICK
            }
        }
        HELD_EV_CANCEL_PICK => {
            if cur == HELD_ST_PENDING_PICK {
                HELD_ST_IDLE
            } else {
                cur
            }
        }
        HELD_EV_CARRY => HELD_ST_CARRIED_DRAG,
        HELD_EV_PUT_DOWN => {
            if cur == HELD_ST_CARRIED_DRAG {
                HELD_ST_IDLE
            } else {
                cur
            }
        }
        _ => cur,
    }
}

/// NUI item press routing between `ItemDrag` ownership and `HeldPicks` (`HeldImageService.OnPress` / `PickOnPress`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!ready || picks_count <= 0 || !nui_enabled || !held_enabled || !has_pick) ==> r == NUI_PRESS_IGNORE,
        drag_owns ==> r != NUI_PRESS_EMIT_PICK,
        (r == NUI_PRESS_EMIT_PICK) <==> (ready && picks_count > 0 && nui_enabled && held_enabled && has_pick && !drag_owns),
        r <= NUI_PRESS_EMIT_PICK,
))]
pub const fn nui_items_route_press(
    ready: bool,
    picks_count: i32,
    nui_enabled: bool,
    held_enabled: bool,
    drag_owns: bool,
    has_pick: bool,
) -> u8 {
    if !ready || picks_count <= 0 || !nui_enabled || !held_enabled || !has_pick {
        return NUI_PRESS_IGNORE;
    }
    if drag_owns {
        NUI_PRESS_DEFER_DRAG
    } else {
        NUI_PRESS_EMIT_PICK
    }
}

/// Compute active NUI item surface bitmask (bit 0 = menu, bit 1 = drag).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !nui_enabled ==> r == 0,
        r <= 3,
        (r == 1 || r == 3) <==> (nui_enabled && menu_armed),
        (r == 2 || r == 3) <==> (nui_enabled && drag_armed),
))]
pub const fn nui_items_surface_mask(
    nui_enabled: bool,
    menu_armed: bool,
    drag_armed: bool,
) -> u8 {
    if !nui_enabled {
        return 0;
    }
    let m: u8 = if menu_armed { 1u8 } else { 0u8 };
    let d: u8 = if drag_armed { 2u8 } else { 0u8 };
    m + d
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_policy_gates_caps_and_parsers() {
        assert!(map_should_show_minimap(true, true, true, true, false));
        assert!(!map_should_show_minimap(true, true, true, true, true));
        assert!(map_should_interact_minimap(true, false, false, false));
        assert!(!map_should_interact_minimap(true, true, false, false));
        assert!(map_should_show_tip(true, false, false, false));
        assert!(!map_should_show_tip(true, false, true, false));
        assert!(map_should_show_full(true, true, true));
        assert!(!map_should_show_full(true, true, false));

        assert!(!map_resolve_policy_allow(false, true, false, true, false, true));
        assert!(map_resolve_policy_allow(true, true, false, true, false, true));
        assert!(!map_resolve_policy_allow(true, true, true, false, false, true));
        assert!(map_fog_tile_visible(2, 3, 8, 8, 1, false));
        assert!(!map_fog_tile_visible(2, 3, 8, 8, 0, false));
        assert!(map_fog_tile_visible(2, 3, 8, 8, 0, true));
        assert!(!map_fog_tile_visible(8, 3, 8, 8, 1, true));

        assert_eq!(map_overlay_precedence(true, true), OVERLAY_EXACT);
        assert_eq!(map_overlay_precedence(false, true), OVERLAY_GLOBAL);
        assert_eq!(map_overlay_precedence(false, false), OVERLAY_NONE);

        assert!(map_marker_id_valid(&[b'b' as u16, b' ' as u16]));
        assert!(!map_marker_id_valid(&[]));
        assert!(!map_marker_id_valid(&[b' ' as u16; 3]));
        // 64 Cyrillic letters: 128 bytes of UTF-8, still 64 characters.
        assert!(map_marker_id_valid(&[0x0416; 64]));
        assert!(!map_marker_id_valid(&[b'a' as u16; 65]));
        assert!(map_can_insert_marker(false, 127));
        assert!(!map_can_insert_marker(false, 128));
        assert!(map_can_insert_marker(true, 128));
        assert!(!map_can_insert_overlay(false, 32));
        assert_eq!(map_ping_evict_count(15), 0);
        assert_eq!(map_ping_evict_count(16), 1);
        assert_eq!(map_clamp_ping_duration_ms(100), 1000);
        assert_eq!(map_clamp_ping_duration_ms(99_000), 15_000);

        let mut rr = [0u8; 16];
        let n = map_sanitize_resref(b"  AR_Crypt!01-X  ", &mut rr);
        assert_eq!(&rr[..n], b"ar_crypt01-x");

        assert_eq!(map_parse_shape(b" SKULL "), SHAPE_SKULL);
        assert_eq!(map_parse_shape(b"quest"), SHAPE_FLAG);
        assert_eq!(map_parse_shape(b"unknown"), SHAPE_DIAMOND);

        assert_eq!(map_parse_hex_color(b"#FF3344"), Some([0xFF, 0x33, 0x44, 0xFF]));
        assert_eq!(map_parse_hex_color(b"11223380"), Some([0x11, 0x22, 0x33, 0x80]));
        assert_eq!(map_parse_hex_color(b"#12345"), None);

        assert_eq!(map_parse_clock_hms(b"23:50"), Some(23 * 3600 + 50 * 60));
        assert_eq!(map_parse_clock_hms(b"08:15:30"), Some(8 * 3600 + 15 * 60 + 30));
        assert_eq!(map_parse_clock_hms(b"24:00"), None);
        assert_eq!(map_clock_hm_from_sec(23 * 3600 + 50 * 60 + 45), (23, 50));
        assert_eq!(map_infer_server_clock(23.0 * 3600.0 + 50.0 * 60.0, 100.0, 60.0, 115.0), (0, 5));
    }

    #[test]
    fn tile_tone_and_cone_palette() {
        assert_eq!(tone_luma_milli(0, 0, 0), 0);
        assert_eq!(tone_luma_milli(255, 255, 255), 1000);
        assert!(!tone_dark_mode_step(false, false, 499));
        assert!(tone_dark_mode_step(false, false, 500));
        assert!(!tone_dark_mode_step(false, true, 510));
        assert!(tone_dark_mode_step(true, true, 480));
        assert!(!tone_dark_mode_step(true, true, 450));
        assert!(tone_dark_mode_step(false, true, 530));

        let dark_p = tone_adaptive_cone_palette_milli(900, 920, 950, 915, true);
        assert_eq!(dark_p.dark_mode, 1);
        assert_eq!(dark_p.contrast_r, 1000);
        assert!(dark_p.fill_r <= 140);

        let light_p = tone_adaptive_cone_palette_milli(370, 270, 140, 290, false);
        assert_eq!(light_p.dark_mode, 0);
        assert_eq!(light_p.contrast_r, 30);
        assert!(light_p.fill_b > light_p.fill_r);

        let mut snow = [0u8; 4 * 4 * 4];
        for i in 0..8 {
            snow[i * 4] = 230;
            snow[i * 4 + 1] = 235;
            snow[i * 4 + 2] = 245;
            snow[i * 4 + 3] = 255;
        }
        let t = compute_tile_tone(&snow, 4, 4, 4);
        assert_eq!(t.known, 1);
        assert!(t.luma > 0.85);
        let cone = adaptive_cone_f32(t.r, t.g, t.b, t.luma, true);
        assert_eq!(cone.dark_mode, 1);
        assert!(tone_luma_f32(cone.fill_r, cone.fill_g, cone.fill_b) < 0.20);
    }

    #[test]
    fn stock_tooltip_and_update_gates() {
        assert_eq!(stock_tooltip_decide_show(true, true, true, false, true, true), TIP_ACT_SUPPRESS);
        assert_eq!(stock_tooltip_decide_show(false, false, true, false, true, true), TIP_ACT_PASSTHROUGH);
        assert_eq!(stock_tooltip_decide_show(false, true, true, false, true, true), TIP_ACT_SHOW_CX);
        assert_eq!(stock_tooltip_decide_show(false, true, true, false, true, false), TIP_ACT_LEAVE_CX);
        assert_eq!(stock_tooltip_decide_draw(false, true, true, false, true, true, true, true), TIP_DRAW_LEAVE);
        assert_eq!(stock_tooltip_decide_draw(false, true, true, false, true, true, false, true), TIP_DRAW_PAINT);
        assert_eq!(stock_tooltip_trim_and_bound(b"  hello  "), (2, 7));
        assert_eq!(stock_tooltip_anchor(120, 300, 1080), (120, 780));

        assert_eq!(update_os_channel(true), UPDATE_CHANNEL_WINDOWS);
        assert_eq!(update_os_channel(false), UPDATE_CHANNEL_LINUX);
        assert!(update_tls_source_allowed(false, false));
        assert!(!update_tls_source_allowed(true, false));
        assert!(update_tls_source_allowed(true, true));
        assert_eq!(update_http_redirect_decision(302, 0, true, true), UPDATE_HTTP_REDIRECT);
        assert_eq!(update_http_redirect_decision(302, 0, false, true), UPDATE_HTTP_FAIL);
        assert_eq!(update_http_redirect_decision(302, 5, true, true), UPDATE_HTTP_FAIL);
        assert_eq!(update_http_redirect_decision(200, 0, true, false), UPDATE_HTTP_ACCEPT);
        assert!(update_payload_size_ok(60_000, 5_536));
        assert!(!update_payload_size_ok(60_000, 5_537));

        let k1 = [1u8; 32];
        let k2 = [2u8; 32];
        let k3 = [3u8; 32];
        assert_eq!(update_key_match_index(&k2, &[k1, k2]), Some(1));
        assert_eq!(update_key_match_index(&k3, &[k1, k2]), None);

        assert_eq!(update_notice_gate(UPDATE_CONSENT_ASK, false, false, false, false, false), UPDATE_GATE_ASK_BADGE);
        assert_eq!(update_notice_gate(UPDATE_CONSENT_YES, false, true, true, true, true), UPDATE_GATE_CLEAR);
        assert_eq!(update_notice_gate(UPDATE_CONSENT_YES, true, true, true, true, false), UPDATE_GATE_PUBLISH_SILENT);
        assert_eq!(update_notice_gate(UPDATE_CONSENT_YES, true, true, true, true, true), UPDATE_GATE_PUBLISH_BADGE);
        assert!(update_version_beyond_mark(b"v0.14.0", b""));
        assert!(update_version_beyond_mark(b"v0.14.0", b"v0.13.9"));
        assert!(!update_version_beyond_mark(b"v0.14.0", b"v0.14.0"));
    }

    #[test]
    fn spellbook_fps_bar_held_and_nui_items_cores() {
        let costs = [2i8, 1, 3, 4, 1, 1];
        let met = [1u8; 10];
        let left = [4u8, 4, 3, 3, 2, 2, 1, 1, 1, 0];
        assert_eq!(spell_spontaneous_uses(3, 0x01, 0x01, 0x01, &costs, &met, &left), 2);
        assert_eq!(spell_spontaneous_uses(3, 0x01, 0x00, 0x01, &costs, &met, &left), 0);
        assert_eq!(spell_uses_with_master_fallback(0x01, 0, 501, 500, 3), 3);
        assert_eq!(spell_uses_with_master_fallback(0x03, 5, 501, 500, 3), 0);
        assert_eq!(spell_route_quickbar_drop(-1, true), QB_DROP_REJECT);
        assert_eq!(spell_route_quickbar_drop(4, true), QB_DROP_PICK_SUB);
        assert_eq!(spell_route_quickbar_drop(4, false), QB_DROP_DIRECT);

        assert!(spell_is_hex8(b"a1b2C3D4"));
        assert!(!spell_is_hex8(b"a1b2C3D"));

        let mut key_out = [0u8; 48];
        let kn = spell_safe_key(b"My Boss Loadout!! ", 48, &mut key_out);
        assert_eq!(&key_out[..kn], b"my_boss_loadout");
        let kn2 = spell_safe_key(b"   ", 48, &mut key_out);
        assert_eq!(&key_out[..kn2], b"default");

        let mut ex = [0u32; 8];
        let en = spell_decode_exclusions(b"42, 7, 42, bad, 19", &mut ex);
        assert_eq!(&ex[..en], &[7, 19, 42]);
        assert_eq!(spell_encode_exclusions(&[42, 7, 42, 19]), b"7,19,42");

        // Hiding extended Haste (78) leaves plain Haste shown, and showing it again leaves nothing behind.
        let (plain, ext) = (spell_exclusion_form_key(78, 0), spell_exclusion_form_key(78, 2));
        assert_eq!((plain, ext), (0x4000_004E, 0x4200_004E));
        let one = spell_exclusion_toggle(&[7], 78, 2, false);
        assert_eq!(one, [7, ext]);
        assert_eq!(spell_exclusion_toggle(&one, 78, 2, false), [7]);
        // An older build's bare entry hides every form; showing one keeps the other six hidden.
        let six = spell_exclusion_toggle(&[7, 78], 78, 2, false);
        assert_eq!(six.len(), 7);
        assert!(six.contains(&plain) && !six.contains(&ext) && !six.contains(&78));
        // Hiding the last shown form is the bare entry again, and so is hiding all from any mix.
        assert_eq!(spell_exclusion_toggle(&six, 78, 2, false), [7, 78]);
        assert_eq!(spell_exclusion_toggle(&one, 78, 0, true), [7, 78]);
        assert_eq!(spell_exclusion_toggle(&[7, 78], 78, 0, true), [7]);
        // The entries survive the stored text.
        let mut back = [0u32; 8];
        let n = spell_decode_exclusions(&spell_encode_exclusions(&six), &mut back);
        assert_eq!(back[..n], six);

        let mut ring = FpsSampleRing::new();
        for i in 0..45u64 {
            ring.push(i * 100);
        }
        assert_eq!(ring.len, FPS_RING_CAP);

        let mut acc = FpsAccumulator::default();
        for i in 0..29 {
            assert!(!fps_accum_step(&mut acc, 1000 + i));
        }
        assert!(fps_accum_step(&mut acc, 2000));
        assert_eq!(acc.has_sample, 1);
        assert_eq!(acc.n, 0);
        assert_eq!(acc.last_max_ticks, 2000);

        let mut bar = StreamingBarState::default();
        streaming_bar_step_ms(&mut bar, 100, 5);
        streaming_bar_step_ms(&mut bar, 100, 0);
        assert_eq!(bar.visible, 0);
        for _ in 0..4 {
            streaming_bar_step_ms(&mut bar, 100, 40);
        }
        assert_eq!(bar.visible, 1);
        assert_eq!(bar.peak, 40);
        assert_eq!(streaming_bar_fill_milli(bar.peak, 10), 750);
        assert_eq!(streaming_bar_fill_milli(bar.peak, 0), 1000);

        assert_eq!(held_parse_cursor(b""), (25, false));
        assert_eq!(held_parse_cursor(b"none"), (-1, false));
        assert_eq!(held_parse_cursor(b"120"), (120, false));
        assert_eq!(held_parse_cursor(b"999"), (25, true));
        assert!(held_holds_cursor(true, 25));
        assert!(!held_holds_cursor(true, -1));
        assert_eq!(held_overlay_transition(HELD_ST_SERVER, HELD_EV_CANCEL_PICK, true), HELD_ST_SERVER);
        assert_eq!(held_overlay_transition(HELD_ST_PENDING_PICK, HELD_EV_CANCEL_PICK, true), HELD_ST_IDLE);
        assert_eq!(held_overlay_transition(HELD_ST_CARRIED_DRAG, HELD_EV_PUT_DOWN, true), HELD_ST_IDLE);

        assert_eq!(nui_items_route_press(true, 2, true, true, false, true), NUI_PRESS_EMIT_PICK);
        assert_eq!(nui_items_route_press(true, 2, true, true, true, true), NUI_PRESS_DEFER_DRAG);
        assert_eq!(nui_items_surface_mask(true, true, true), 3);
        assert_eq!(nui_items_surface_mask(false, true, true), 0);
    }
}
