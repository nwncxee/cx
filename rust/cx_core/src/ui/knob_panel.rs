//! Verus-verified pure-Rust cores for the Settings Panel (`managed/Ui/KnobPanel*.cs` and
//! `managed/Ui/KnobPanelService.cs`):
//!
//! 1. Category / Alloy-tab / submenu routing and index validity
//! 2. Case-insensitive multi-token search and fuzzy subsequence matching with bounded scores
//! 3. `ShowIf`, restart-badge, server-hold, greying, off-default dot reset, and confirm windows
//! 4. Slider normalized-fraction <-> stepped value mapping, RGBA channel packing, and inline edit
//!    caret/selection/key-dispatch invariants
//! 5. `KeyRow` press-to-bind capture state machine (idle / listening / clash-warning, chord
//!    modifier normalization, bare modifier tap release, mouse thumb/chord buttons)
//! 6. Accordion expand/collapse, cubic ease-out / exponential glide animation, row height &
//!    scroll-into-view clamping invariants.

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---------------------------------------------------------------------------
// Constants matching C# enums & SDL key/modifier codes
// ---------------------------------------------------------------------------

// Knob Tier discriminants (`CX.Framework.Tier`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIER_USER: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIER_ADVANCED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIER_CHAT_ONLY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TIER_HIDDEN: u8 = 3;

// Knob Effect discriminants (`CX.Framework.Effect`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EFFECT_LIVE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EFFECT_RESTART: u8 = 1;

// KnobKind discriminants (`CX.Framework.KnobKind`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_TOGGLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_SLIDER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_DROPDOWN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_SWATCH: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_BUTTON: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_TEXT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_LINK: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_LIST: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_KEY: u8 = 8;

// RowKind discriminants (`CX.Ui.KnobPanel.RowKind`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_NOTE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_SECTION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_KNOB: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_STATUS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_STRIP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_ADVANCED: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_ACCORDION: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_CHANNEL: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_ITEM: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_HEADING: u8 = 9;

// AlloyRequirement discriminants (`CX.Framework.AlloyRequirement`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_DEP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_DEP_REQUIRED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_DEP_PARTIAL: u8 = 2;

// AlloyUiState discriminants (`CX.Ui.KnobPanel.AlloyUiState`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_STATE_ACTIVE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_STATE_PENDING_OFF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_STATE_PENDING_ON: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_STATE_OFF: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALLOY_STATE_INCAPABLE: u8 = 4;

// Search scoring constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SEARCH_FIELD_SEP: u8 = 0x1F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SEARCH_NEEDLE: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCORE_SUBSEQ_BASE: i32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCORE_SUBSTR_BASE: i32 = 1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCORE_PREFIX_BONUS: i32 = 500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCORE_EXACT_BONUS: i32 = 500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SEARCH_SCORE: i32 = 2500;

// Inline edit bounds & key-dispatch action codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_MAX_LEN: u32 = 240;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_KEY_WAIT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_FOCUS_SEARCH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_KEY_SEARCH: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_CANCEL_EDIT_OR_DROP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_CLEAR_SEARCH: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_CLOSE_PANEL: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_COMMIT: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_DROP_BACKSPACE: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_SELECT_ALL: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_COPY: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_CUT: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_PASTE: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_BACKSPACE: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_DELETE: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_LEFT: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_RIGHT: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_HOME: u8 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_END: u8 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_ACT_FKEY_INSERT: u8 = 19;

// KeyRow capture phases & outcomes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PHASE_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PHASE_LISTENING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PHASE_WARNING: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_IGNORED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_CANCELLED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_CONFIRM_PENDING: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_UNBIND: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_HOLD_MOD: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_BIND_CHORD: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_OUT_BIND_BARE: u8 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHOOSE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHOOSE_COMMIT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHOOSE_WARN: u8 = 2;

// SDL keycodes & modifier bitmasks matching `CX.Engine.SdlKeymod` and `KnobPanel.Edit.cs`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_SHIFT: i32 = 0x0003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_LCTRL: i32 = 0x0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_CTRL: i32 = 0x00C0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_LALT: i32 = 0x0100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_RALT: i32 = 0x0200;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHORD_MOD_MASK: i32 = MOD_CTRL | MOD_SHIFT | MOD_LALT; // 0x01C3

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIRST_MODIFIER: i32 = 0x4000_00E0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODIFIER_COUNT: i32 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_ESCAPE: u32 = 0x1B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_RETURN: u32 = 0x0D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_KP_ENTER: u32 = 0x4000_0058;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_BACKSPACE: u32 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DELETE: u32 = 0x7F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_RIGHT: u32 = 0x4000_004F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_LEFT: u32 = 0x4000_0050;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_HOME: u32 = 0x4000_004A;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_END: u32 = 0x4000_004D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_F1: u32 = 0x4000_003A;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_F12: u32 = 0x4000_0045;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_A: u32 = b'a' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_C: u32 = b'c' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_F: u32 = b'f' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_V: u32 = b'v' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_X: u32 = b'x' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_SLASH: u32 = b'/' as u32;

// Animation & layout float constants matching `KnobPanel.cs` / `KnobPanel.Anim.cs`.
pub const FACE_PX: f32 = 20.0;
pub const SMALL_PX: f32 = 16.0;
pub const ANIM_MAX_DT: f32 = 0.05;
pub const CONTENT_SLIDE_EM: f32 = 0.25;

// ---------------------------------------------------------------------------
// C-ABI structs shared with `cx_ffi` and `managed/Framework/RustHost.KnobPanel.cs`
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct KeyCaptureState {
    pub phase: u8,
    pub allow_chords: u8,
    pub keys_only: u8,
    pub _pad: u8,
    pub held_mod_mask: i32,
    pub last_held_mod_key: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct KeyCaptureStep {
    pub next: KeyCaptureState,
    pub outcome: u8,
    pub was_warned: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub eff_mods: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditCursorState {
    pub len: u32,
    pub caret: u32,
    pub anchor: u32,
    pub max_len: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditInsertPlan {
    pub next: EditCursorState,
    pub splice_start: u32,
    pub splice_del_len: u32,
    pub insert_len: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AnimStepOut {
    pub dt: f32,
    pub content_alpha: f32,
    pub content_slide_y: f32,
    pub cat_bar_y: f32,
    pub sub_bar_y: f32,
    pub alloy_toggle_t: f32,
    pub content_done: u8,
    pub smooth_active: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WindowMeasureOut {
    pub w: f32,
    pub h: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FacePxOut {
    pub body_px: f32,
    pub small_px: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ClipRectI32 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

// ---------------------------------------------------------------------------
// Verus external type specs & ghost specification functions / lemmas
// ---------------------------------------------------------------------------

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExKeyCaptureState(KeyCaptureState);

#[verifier::external_type_specification]
pub struct ExKeyCaptureStep(KeyCaptureStep);

#[verifier::external_type_specification]
pub struct ExEditCursorState(EditCursorState);

#[verifier::external_type_specification]
pub struct ExEditInsertPlan(EditInsertPlan);

#[verifier::external_type_specification]
pub struct ExClipRectI32(ClipRectI32);

pub open spec fn spec_ascii_lower(b: u8) -> u8 {
    if 65u8 <= b && b <= 90u8 { (b + 32) as u8 } else { b }
}

pub open spec fn spec_is_ascii_ws(b: u8) -> bool {
    b == 0x20u8 || b == 0x09u8 || b == 0x0Au8 || b == 0x0Du8
}

pub open spec fn spec_matches_at(hay: Seq<u8>, needle: Seq<u8>, pos: int) -> bool {
    0 <= pos && pos + needle.len() <= hay.len()
        && forall|j: int| 0 <= j < needle.len() ==>
            spec_ascii_lower(hay[pos + j]) == spec_ascii_lower(needle[j])
}

pub open spec fn spec_contains_icase(hay: Seq<u8>, needle: Seq<u8>) -> bool {
    needle.len() == 0
        || exists|pos: int| 0 <= pos && pos + needle.len() <= hay.len()
            && spec_matches_at(hay, needle, pos)
}

pub open spec fn spec_clamp_byte(v: int) -> u8 {
    if v < 0 { 0u8 } else if v > 255 { 255u8 } else { v as u8 }
}

pub open spec fn spec_edit_wf(s: EditCursorState) -> bool {
    s.max_len <= EDIT_MAX_LEN
        && s.caret <= s.len
        && s.anchor <= s.len
}

pub open spec fn spec_key_capture_wf(st: KeyCaptureState) -> bool {
    st.phase <= KEY_PHASE_WARNING
        && st.allow_chords <= 1u8
        && st.keys_only <= 1u8
        && (st.held_mod_mask & !CHORD_MOD_MASK) == 0i32
        && (st.phase == KEY_PHASE_IDLE ==> (st.held_mod_mask == 0i32 && st.last_held_mod_key == 0i32))
}

pub open spec fn spec_ease_out_cubic_permille(u: int) -> int {
    let inv = 1000 - u;
    1000 - (inv * inv * inv) / 1_000_000
}

pub proof fn lemma_ease_out_cubic_monotone(u1: int, u2: int)
    requires
        0 <= u1 <= u2 <= 1000,
    ensures
        0 <= spec_ease_out_cubic_permille(u1) <= spec_ease_out_cubic_permille(u2) <= 1000,
{
    let inv1 = 1000 - u1;
    let inv2 = 1000 - u2;
    assert(0 <= inv2 <= inv1 <= 1000);
    assert(inv2 * inv2 <= inv1 * inv1) by (nonlinear_arith)
        requires 0 <= inv2 <= inv1 <= 1000;
    assert(0 <= inv2 * inv2 * inv2 <= inv1 * inv1 * inv1 <= 1_000_000_000) by (nonlinear_arith)
        requires 0 <= inv2 <= inv1 <= 1000, inv2 * inv2 <= inv1 * inv1;
    assert((inv2 * inv2 * inv2) / 1_000_000 <= (inv1 * inv1 * inv1) / 1_000_000) by (nonlinear_arith)
        requires 0 <= inv2 * inv2 * inv2 <= inv1 * inv1 * inv1 <= 1_000_000_000;
}

pub proof fn lemma_slider_norm_permille_monotone(v1: int, v2: int, min: int, max: int)
    requires
        min < max,
        max - min <= 1_000_000,
        min <= v1 <= v2 <= max,
    ensures
        ((v1 - min) * 1000) / (max - min) <= ((v2 - min) * 1000) / (max - min),
        0 <= ((v1 - min) * 1000) / (max - min) <= 1000,
        0 <= ((v2 - min) * 1000) / (max - min) <= 1000,
{
    let span = max - min;
    assert(0 <= (v1 - min) * 1000 <= (v2 - min) * 1000 <= span * 1000) by (nonlinear_arith)
        requires min < max, min <= v1 <= v2 <= max, span == max - min;
    assert(((v1 - min) * 1000) / span <= ((v2 - min) * 1000) / span) by (nonlinear_arith)
        requires span > 0, 0 <= (v1 - min) * 1000 <= (v2 - min) * 1000;
    assert(((v2 - min) * 1000) / span <= 1000) by (nonlinear_arith)
        requires span > 0, (v2 - min) * 1000 <= span * 1000;
}

} // verus!

// ---------------------------------------------------------------------------
// Domain 1: Category / Alloy-tab / Submenu routing & index validity
// ---------------------------------------------------------------------------

/// Classify Alloy renderer UI state from live/boot knob values and runtime capability.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= ALLOY_STATE_INCAPABLE,
        rt_incapable ==> r == ALLOY_STATE_INCAPABLE,
        (!rt_incapable && !has_knob) ==> (r == if rt_active { ALLOY_STATE_ACTIVE } else { ALLOY_STATE_OFF }),
        (!rt_incapable && has_knob && live_on && boot_on) ==> r == ALLOY_STATE_ACTIVE,
        (!rt_incapable && has_knob && !live_on && boot_on) ==> r == ALLOY_STATE_PENDING_OFF,
        (!rt_incapable && has_knob && live_on && !boot_on) ==> r == ALLOY_STATE_PENDING_ON,
        (!rt_incapable && has_knob && !live_on && !boot_on) ==> r == ALLOY_STATE_OFF,
))]
pub const fn alloy_ui_state(
    has_knob: bool,
    live_on: bool,
    boot_on: bool,
    rt_active: bool,
    rt_incapable: bool,
) -> u8 {
    if rt_incapable {
        return ALLOY_STATE_INCAPABLE;
    }
    if !has_knob {
        return if rt_active {
            ALLOY_STATE_ACTIVE
        } else {
            ALLOY_STATE_OFF
        };
    }
    if live_on && boot_on {
        ALLOY_STATE_ACTIVE
    } else if !live_on && boot_on {
        ALLOY_STATE_PENDING_OFF
    } else if live_on && !boot_on {
        ALLOY_STATE_PENDING_ON
    } else {
        ALLOY_STATE_OFF
    }
}

/// True when Alloy-required value rows should be greyed and inert.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_knob ==> !r,
        (has_knob && ui_state == ALLOY_STATE_INCAPABLE) ==> r,
        (has_knob && !live_on) ==> r,
        (has_knob && live_on && ui_state != ALLOY_STATE_INCAPABLE) ==> !r,
))]
pub const fn alloy_disabled_for_rows(has_knob: bool, live_on: bool, ui_state: u8) -> bool {
    has_knob && (ui_state == ALLOY_STATE_INCAPABLE || !live_on)
}

/// True when the Alloy status strip at the top of a submenu can be clicked to enable Alloy.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (ui_state == ALLOY_STATE_PENDING_OFF || ui_state == ALLOY_STATE_OFF),
))]
pub const fn alloy_banner_clickable(ui_state: u8) -> bool {
    ui_state == ALLOY_STATE_PENDING_OFF || ui_state == ALLOY_STATE_OFF
}

/// Badge drawn beside a knob label for cross-cutting Alloy dependencies.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= ALLOY_DEP_PARTIAL,
        alloy_dep == ALLOY_DEP_PARTIAL ==> r == ALLOY_DEP_PARTIAL,
        (alloy_dep == ALLOY_DEP_REQUIRED && !in_alloy_cat) ==> r == ALLOY_DEP_REQUIRED,
        (alloy_dep == ALLOY_DEP_REQUIRED && in_alloy_cat) ==> r == ALLOY_DEP_NONE,
        alloy_dep == ALLOY_DEP_NONE ==> r == ALLOY_DEP_NONE,
))]
pub const fn alloy_row_badge(alloy_dep: u8, in_alloy_cat: bool) -> u8 {
    if alloy_dep == ALLOY_DEP_PARTIAL {
        ALLOY_DEP_PARTIAL
    } else if alloy_dep == ALLOY_DEP_REQUIRED && !in_alloy_cat {
        ALLOY_DEP_REQUIRED
    } else {
        ALLOY_DEP_NONE
    }
}

/// True when the category sidebar draws the `ALLOY ONLY` separator above Graphics.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!has_source && alloy_cat_idx > 0),
))]
pub const fn has_alloy_divider(has_source: bool, alloy_cat_idx: i32) -> bool {
    !has_source && alloy_cat_idx > 0
}

/// Clamp a submenu index into valid range (`-1` when `sub_len == 0`, else `0..sub_len`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_len <= i32::MAX as usize,
    ensures
        sub_len == 0 ==> r == -1,
        sub_len > 0 ==> (0 <= r && (r as usize) < sub_len),
        (sub_len > 0 && 0 <= sub && (sub as usize) < sub_len) ==> r == sub,
))]
pub const fn clamp_sub_index(sub: i32, sub_len: usize) -> i32 {
    if sub_len == 0 {
        -1
    } else {
        let max_idx = (sub_len - 1) as i32;
        if sub >= (sub_len as i32) {
            max_idx
        } else if sub < 0 {
            0
        } else {
            sub
        }
    }
}

/// Resolve the submenu index for `KnobPanel.Show(KnobGroup)`: prefers owning-chrome slice match,
/// then group membership fallback, else `0` (or `-1` if `sub_len == 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_len <= i32::MAX as usize,
    ensures
        sub_len == 0 ==> r == -1,
        sub_len > 0 ==> (0 <= r && (r as usize) < sub_len),
        (sub_len > 0 && 0 <= primary_idx && (primary_idx as usize) < sub_len) ==> r == primary_idx,
))]
pub const fn resolve_show_sub(primary_idx: i32, fallback_idx: i32, sub_len: usize) -> i32 {
    if sub_len == 0 {
        return -1;
    }
    let lim = sub_len as i32;
    if primary_idx >= 0 && primary_idx < lim {
        primary_idx
    } else if fallback_idx >= 0 && fallback_idx < lim {
        fallback_idx
    } else {
        0
    }
}

/// Route a category click: returns `-1` when out of bounds or redundant (same category without
/// consumer callback), else the valid target category index in `0..cat_len`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cat_len <= i32::MAX as usize,
    ensures
        r == -1 || (0 <= r && (r as usize) < cat_len),
        (clicked < 0 || (clicked as usize) >= cat_len) ==> r == -1,
        (!has_callback && clicked == current) ==> r == -1,
))]
pub const fn route_category_click(
    clicked: i32,
    current: i32,
    cat_len: usize,
    has_callback: bool,
) -> i32 {
    if clicked < 0 || (clicked as usize) >= cat_len {
        return -1;
    }
    if !has_callback && clicked == current {
        return -1;
    }
    clicked
}

/// Verified integer-scaled category hit-test skipping the Alloy divider gap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cat_len <= 1024,
        0 <= pad_top <= 100_000,
        0 < nav_h <= 100_000,
        0 <= divider_h <= 100_000,
    ensures
        r == -1 || (0 <= r && (r as usize) < cat_len),
))]
pub fn cat_hit_index_scaled(
    cy: i32,
    pad_top: i32,
    nav_h: i32,
    cat_len: usize,
    has_divider: bool,
    alloy_idx: i32,
    divider_h: i32,
) -> i32 {
    let mut i: usize = 0;
    while i < cat_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= cat_len,
                cat_len <= 1024,
                0 <= pad_top <= 100_000,
                0 < nav_h <= 100_000,
                0 <= divider_h <= 100_000,
            ]);
            verus_builtin::decreases(cat_len - i);
        });
        let idx = i as i32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (idx as int) * (nav_h as int) <= 1024 * 100_000) by (nonlinear_arith)
                requires 0 <= idx < 1024, 0 < nav_h <= 100_000;
        }
        let extra = if has_divider && idx >= alloy_idx { divider_h } else { 0 };
        let top = pad_top + idx * nav_h + extra;
        if cy >= top && cy < top + nav_h {
            return idx;
        }
        i += 1;
    }
    -1
}

/// Verified integer-scaled uniform nav column hit-test.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        count <= i32::MAX as usize,
        0 <= pad_top <= 100_000,
        0 < nav_h <= 100_000,
    ensures
        r == -1 || (0 <= r && (r as usize) < count),
        cy < pad_top ==> r == -1,
))]
pub const fn nav_hit_index_scaled(cy: i32, pad_top: i32, nav_h: i32, count: usize) -> i32 {
    if cy < pad_top || count == 0 {
        return -1;
    }
    let idx = (cy - pad_top) / nav_h;
    if idx >= 0 && (idx as usize) < count {
        idx
    } else {
        -1
    }
}

// ---------------------------------------------------------------------------
// Domain 2: Case-insensitive multi-token search & fuzzy subsequence scoring
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_ascii_ws(b),
))]
pub const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
}

/// True when `needle` matches `haystack[start..start + needle.len()]` ASCII case-insensitively.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= haystack@.len(),
        needle@.len() <= haystack@.len() - start,
    ensures
        r == spec_matches_at(haystack@, needle@, start as int),
))]
pub fn ascii_matches_at(haystack: &[u8], needle: &[u8], start: usize) -> bool {
    let mut j: usize = 0;
    while j < needle.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= haystack.len(),
                needle.len() <= haystack.len() - start,
                j <= needle.len(),
                forall|k: int| 0 <= k < j ==>
                    spec_ascii_lower(haystack@[start as int + k]) == spec_ascii_lower(needle@[k]),
            ]);
            verus_builtin::decreases(needle.len() - j);
        });
        if ascii_lower(haystack[start + j]) != ascii_lower(needle[j]) {
            return false;
        }
        j += 1;
    }
    true
}

/// Case-insensitive ASCII substring search with complete Verus correctness proof.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_contains_icase(haystack@, needle@),
))]
pub fn ascii_contains_icase(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let max_start = haystack.len() - needle.len();
    let mut start: usize = 0;
    while start <= max_start {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                needle@.len() > 0,
                needle@.len() <= haystack@.len(),
                max_start == haystack@.len() - needle@.len(),
                start <= max_start,
                forall|p: int| 0 <= p < start ==> !spec_matches_at(haystack@, needle@, p),
            ]);
            verus_builtin::decreases(max_start - start);
        });
        if ascii_matches_at(haystack, needle, start) {
            return true;
        }
        if start == max_start {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(forall|p: int| 0 <= p <= max_start ==> !spec_matches_at(haystack@, needle@, p));
            }
            return false;
        }
        start += 1;
    }
    false
}

/// Bounded case-insensitive fuzzy & substring match score (`0..=MAX_SEARCH_SCORE`):
/// - `0` when `needle` is empty or does not match as a subsequence of `haystack`
/// - `SCORE_SUBSEQ_BASE..SCORE_SUBSTR_BASE` for non-contiguous subsequence match
/// - `SCORE_SUBSTR_BASE..=MAX_SEARCH_SCORE` for contiguous substring match (strictly higher
///   than any non-contiguous match, with prefix and exact-match bonuses).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        needle@.len() <= MAX_SEARCH_NEEDLE,
    ensures
        0 <= r <= MAX_SEARCH_SCORE,
        needle@.len() == 0 ==> r == 0,
        needle@.len() > haystack@.len() ==> r == 0,
        (needle@.len() > 0 && spec_contains_icase(haystack@, needle@)) ==>
            SCORE_SUBSTR_BASE <= r <= MAX_SEARCH_SCORE,
        (needle@.len() > 0 && !spec_contains_icase(haystack@, needle@)) ==>
            (r == 0 || (SCORE_SUBSEQ_BASE <= r < SCORE_SUBSTR_BASE)),
))]
pub fn fuzzy_match_score(needle: &[u8], haystack: &[u8]) -> i32 {
    if needle.is_empty() || needle.len() > haystack.len() {
        return 0;
    }
    if ascii_contains_icase(haystack, needle) {
        let mut prefix = true;
        let mut i: usize = 0;
        while i < needle.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= needle@.len(),
                    needle@.len() <= haystack@.len(),
                ]);
                verus_builtin::decreases(needle@.len() - i);
            });
            if ascii_lower(haystack[i]) != ascii_lower(needle[i]) {
                prefix = false;
                break;
            }
            i += 1;
        }
        let mut score = SCORE_SUBSTR_BASE;
        if prefix {
            score += SCORE_PREFIX_BONUS;
            if haystack.len() == needle.len() {
                score += SCORE_EXACT_BONUS;
            }
        }
        let bonus = if needle.len() <= 250 { (needle.len() as i32) * 2 } else { 500 };
        return score + bonus;
    }

    // Subsequence scan: count matched chars and consecutive runs.
    let mut ni: usize = 0;
    let mut hi: usize = 0;
    let mut consecutive: i32 = 0;
    let mut prev_hi: usize = 0;
    let mut has_prev = false;
    while hi < haystack.len() && ni < needle.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ni <= needle@.len(),
                hi <= haystack@.len(),
                needle@.len() <= MAX_SEARCH_NEEDLE,
                0 <= consecutive <= ni as i32,
                has_prev ==> prev_hi < hi,
            ]);
            verus_builtin::decreases(haystack@.len() - hi);
        });
        if ascii_lower(haystack[hi]) == ascii_lower(needle[ni]) {
            if has_prev && hi == prev_hi + 1 {
                consecutive += 1;
            }
            prev_hi = hi;
            has_prev = true;
            ni += 1;
        }
        hi += 1;
    }
    if ni == needle.len() {
        let bonus = if consecutive <= 399 { consecutive * 2 } else { 798 };
        SCORE_SUBSEQ_BASE + bonus
    } else {
        0
    }
}

/// True when `token` matches at least one `SEARCH_FIELD_SEP`-delimited field in `fields_blob`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        token@.len() == 0 ==> r,
        (token@.len() > 0 && fields_blob@.len() == 0) ==> !r,
))]
pub fn token_matches_fields_blob(token: &[u8], fields_blob: &[u8]) -> bool {
    if token.is_empty() {
        return true;
    }
    if fields_blob.is_empty() {
        return false;
    }
    let mut start: usize = 0;
    let mut i: usize = 0;
    while i <= fields_blob.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i,
                i <= fields_blob@.len(),
            ]);
            verus_builtin::decreases(fields_blob@.len() + 1 - i);
        });
        let at_end = i == fields_blob.len();
        if at_end || fields_blob[i] == SEARCH_FIELD_SEP {
            if i > start {
                let field = &fields_blob[start..i];
                if ascii_contains_icase(field, token) {
                    return true;
                }
            }
            if at_end {
                break;
            }
            start = i + 1;
        }
        i += 1;
    }
    false
}

/// True when every ASCII-whitespace-separated non-empty token in `query` matches at least one
/// `SEARCH_FIELD_SEP`-delimited field in `fields_blob` (matching `KnobPanel.MatchesKnob`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        query@.len() == 0 ==> r,
))]
pub fn query_matches_fields_blob(query: &[u8], fields_blob: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < query.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= query@.len(),
            ]);
            verus_builtin::decreases(query@.len() - i);
        });
        let loop_start = i;
        let _ = loop_start;
        while i < query.len() && is_ascii_ws(query[i]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    loop_start <= i,
                    i <= query@.len(),
                ]);
                verus_builtin::decreases(query@.len() - i);
            });
            i += 1;
        }
        if i >= query.len() {
            break;
        }
        let tok_start = i;
        // Consume the non-whitespace token (at least one byte since !is_ascii_ws(query[i])).
        i += 1;
        while i < query.len() && !is_ascii_ws(query[i]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    loop_start <= tok_start,
                    tok_start < i,
                    i <= query@.len(),
                ]);
                verus_builtin::decreases(query@.len() - i);
            });
            i += 1;
        }
        let tok = &query[tok_start..i];
        if !token_matches_fields_blob(tok, fields_blob) {
            return false;
        }
    }
    true
}

/// Smallest index in `counts` with `counts[i] > 0`, or `-1` if none match.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        counts@.len() <= i32::MAX as usize,
    ensures
        r == -1 ==> forall|j: int| 0 <= j < counts@.len() ==> counts@[j] <= 0,
        r >= 0 ==> (
            (r as usize) < counts@.len()
            && counts@[r as int] > 0
            && forall|j: int| 0 <= j < r ==> counts@[j] <= 0
        ),
))]
pub fn first_matching_index(counts: &[i32]) -> i32 {
    let mut i: usize = 0;
    while i < counts.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= counts@.len(),
                counts@.len() <= i32::MAX as usize,
                forall|j: int| 0 <= j < i ==> counts@[j] <= 0,
            ]);
            verus_builtin::decreases(counts@.len() - i);
        });
        if counts[i] > 0 {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// Whether clearing search restores the previously saved category/submenu.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cat_len <= i32::MAX as usize,
    ensures
        r <==> ((!interacted || match_count == 0) && saved_cat >= 0 && (saved_cat as usize) < cat_len),
))]
pub const fn search_clear_should_restore(
    interacted: bool,
    match_count: i32,
    saved_cat: i32,
    cat_len: usize,
) -> bool {
    (!interacted || match_count == 0) && saved_cat >= 0 && (saved_cat as usize) < cat_len
}

// ---------------------------------------------------------------------------
// Domain 3: ShowIf / restart-badge / server-hold / greying / reset eligibility
// ---------------------------------------------------------------------------

/// True when a knob's `ShowIf` gate allows it to be laid out in the panel.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_show_if ==> r,
        has_show_if ==> (r == pred_ok),
))]
pub const fn show_if_allows(has_show_if: bool, pred_ok: bool) -> bool {
    !has_show_if || pred_ok
}

/// True when a knob is eligible to appear in the settings panel.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((tier == TIER_USER || tier == TIER_ADVANCED) && (!has_show_if || pred_ok)),
))]
pub const fn knob_shown_in_panel(tier: u8, has_show_if: bool, pred_ok: bool) -> bool {
    (tier == TIER_USER || tier == TIER_ADVANCED) && show_if_allows(has_show_if, pred_ok)
}

/// True when a group earns a place in the settings panel (`KnobPanel.Shown`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        own_surface ==> !r,
        !own_surface ==> (r <==> (has_status || has_user_or_adv)),
))]
pub const fn group_shown_in_panel(
    own_surface: bool,
    has_status: bool,
    has_user_or_adv: bool,
) -> bool {
    !own_surface && (has_status || has_user_or_adv)
}

/// True when a knob row displays the `↻ restart` badge.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (effect == EFFECT_RESTART && kind != KIND_BUTTON && kind != KIND_LINK),
))]
pub const fn row_has_restart_badge(effect: u8, kind: u8) -> bool {
    effect == EFFECT_RESTART && kind != KIND_BUTTON && kind != KIND_LINK
}

/// True when a knob counts toward the footer's restart-pending summary.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (effect == EFFECT_RESTART && boot_moved && (tier == TIER_USER || tier == TIER_ADVANCED)),
))]
pub const fn knob_needs_restart(effect: u8, boot_moved: bool, tier: u8) -> bool {
    effect == EFFECT_RESTART && boot_moved && (tier == TIER_USER || tier == TIER_ADVANCED)
}

/// True when a knob participates in section Reset (`KnobPanel.LayoutRows`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (kind != KIND_BUTTON && kind != KIND_LINK),
))]
pub const fn knob_is_resettable(kind: u8) -> bool {
    kind != KIND_BUTTON && kind != KIND_LINK
}

/// Complete greying / inertness predicate (`KnobPanel.Greyed`).
///
/// Key proved invariants:
/// - Alloy-required knobs are always greyed when Alloy is disabled/unavailable.
/// - Server-enforced knob rows are always greyed (even masters!).
/// - Non-enforced master rows (when not Alloy-disabled) are never greyed by `disabled` or `slot_off`.
/// - Link rows (when not Alloy-disabled, disabled, or enforced) are never greyed by `slot_off`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (has_knob && alloy_dep == ALLOY_DEP_REQUIRED && alloy_disabled) ==> r,
        (row_kind == ROW_KNOB && has_knob && enforced) ==> r,
        (row_kind == ROW_KNOB && has_knob && is_master && !enforced && !(alloy_dep == ALLOY_DEP_REQUIRED && alloy_disabled)) ==> !r,
        (row_kind == ROW_KNOB && has_knob && kind == KIND_LINK && !is_master && !disabled && !enforced && !(alloy_dep == ALLOY_DEP_REQUIRED && alloy_disabled)) ==> !r,
        (row_kind == ROW_KNOB && has_knob && kind == KIND_BUTTON && !is_master && !disabled && !enforced && !(alloy_dep == ALLOY_DEP_REQUIRED && alloy_disabled)) ==> (r == !button_enabled),
))]
pub const fn row_is_greyed(
    kind: u8,
    row_kind: u8,
    has_knob: bool,
    is_master: bool,
    disabled: bool,
    enforced: bool,
    alloy_dep: u8,
    alloy_disabled: bool,
    button_enabled: bool,
    slot_off: bool,
) -> bool {
    if has_knob && alloy_dep == ALLOY_DEP_REQUIRED && alloy_disabled {
        return true;
    }
    if row_kind == ROW_CHANNEL {
        return slot_off;
    }
    if row_kind == ROW_ITEM {
        return (has_knob && (disabled || enforced)) || slot_off;
    }
    if row_kind != ROW_KNOB || !has_knob {
        return false;
    }
    if is_master || disabled || enforced {
        return !is_master || enforced;
    }
    if kind == KIND_BUTTON {
        return !button_enabled;
    }
    if kind == KIND_LINK {
        return false;
    }
    slot_off
}

/// Eligibility of a row's off-default reset dot (`KnobPanel.CanResetDot`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        greyed ==> !r,
        is_default ==> !r,
        r <==> (row_kind == ROW_KNOB && has_knob && !is_default && !greyed),
))]
pub const fn can_reset_dot(row_kind: u8, has_knob: bool, is_default: bool, greyed: bool) -> bool {
    row_kind == ROW_KNOB && has_knob && !is_default && !greyed
}

/// Overflow-safe timed window active check (button confirm, footer reset confirm, link copied flash).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !armed ==> !r,
        window_ticks <= 0 ==> !r,
        (armed && window_ticks > 0 && now_ticks >= armed_at_ticks) ==>
            (r <==> ((now_ticks as int) - (armed_at_ticks as int) < (window_ticks as int))),
))]
pub const fn is_window_active(
    armed: bool,
    now_ticks: i64,
    armed_at_ticks: i64,
    window_ticks: i64,
) -> bool {
    if !armed || window_ticks <= 0 {
        return false;
    }
    let delta = now_ticks.wrapping_sub(armed_at_ticks);
    delta >= 0 && delta < window_ticks
}

/// Encode one conditional knob's `ShowIf` visibility byte (`0` = no ShowIf, `b'1'` = shown, `b'0'` = hidden).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_show_if ==> r == 0u8,
        (has_show_if && pred_ok) ==> r == b'1',
        (has_show_if && !pred_ok) ==> r == b'0',
))]
pub const fn show_sig_byte(has_show_if: bool, pred_ok: bool) -> u8 {
    if !has_show_if {
        0
    } else if pred_ok {
        b'1'
    } else {
        b'0'
    }
}

/// Pack a group's `ShowIf` visibility signature (`flags[i]`: `0` = no ShowIf, `1` = hidden, `2` = shown).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= old(out)@.len(),
        r <= flags@.len(),
))]
pub fn build_show_sig(flags: &[u8], out: &mut [u8]) -> usize {
    let mut n: usize = 0;
    let mut i: usize = 0;
    while i < flags.len() && n < out.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= flags@.len(),
                n <= i,
                n <= out@.len(),
                out@.len() == old(out)@.len(),
            ]);
            verus_builtin::decreases(flags@.len() - i);
        });
        let f = flags[i];
        if f == 1 {
            out[n] = b'0';
            n += 1;
        } else if f == 2 {
            out[n] = b'1';
            n += 1;
        }
        i += 1;
    }
    n
}

/// True when any gate tracked for a strip flipped since layout (`live_on[i] == was_off[i]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> exists|i: int| 0 <= i < live_flags@.len() && i < was_off_flags@.len()
            && ((live_flags@[i] != 0u8) == (was_off_flags@[i] != 0u8)),
))]
pub fn strips_stale(live_flags: &[u8], was_off_flags: &[u8]) -> bool {
    let n = if live_flags.len() < was_off_flags.len() {
        live_flags.len()
    } else {
        was_off_flags.len()
    };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= live_flags@.len(),
                n <= was_off_flags@.len(),
                n == if live_flags@.len() < was_off_flags@.len() { live_flags@.len() } else { was_off_flags@.len() },
                forall|j: int| 0 <= j < i ==>
                    ((live_flags@[j] != 0u8) != (was_off_flags@[j] != 0u8)),
            ]);
            verus_builtin::decreases(n - i);
        });
        if (live_flags[i] != 0) == (was_off_flags[i] != 0) {
            return true;
        }
        i += 1;
    }
    false
}

// ---------------------------------------------------------------------------
// Domain 4: Slider stepping, RGBA channel packing & inline edit cursor/keys
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_clamp_byte(v as int),
))]
pub const fn clamp_byte(v: i32) -> u8 {
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

/// Extract one RGBA channel byte (`0=R, 1=G, 2=B, 3=A`, `0` if out of range).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (channel < 0 || channel > 3) ==> r == 0u8,
        channel == 0 ==> r == ((rgba >> 24u32) & 0xFFu32) as u8,
        channel == 1 ==> r == ((rgba >> 16u32) & 0xFFu32) as u8,
        channel == 2 ==> r == ((rgba >> 8u32) & 0xFFu32) as u8,
        channel == 3 ==> r == (rgba & 0xFFu32) as u8,
))]
pub fn unpack_rgba_channel(rgba: u32, channel: i32) -> u8 {
    if channel < 0 || channel > 3 {
        return 0;
    }
    let shift: u32 = (8 * (3 - channel)) as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(channel == 0 ==> ((rgba >> 24u32) as u8) == ((rgba >> 24u32) & 0xFFu32) as u8) by (bit_vector);
        assert(channel == 1 ==> ((rgba >> 16u32) as u8) == ((rgba >> 16u32) & 0xFFu32) as u8) by (bit_vector);
        assert(channel == 2 ==> ((rgba >> 8u32) as u8) == ((rgba >> 8u32) & 0xFFu32) as u8) by (bit_vector);
        assert(channel == 3 ==> ((rgba >> 0u32) as u8) == (rgba & 0xFFu32) as u8) by (bit_vector);
    }
    (rgba >> shift) as u8
}

/// Replace one RGBA channel byte (`0=R, 1=G, 2=B, 3=A`), clamping `value` to `0..=255`.
/// Proves exact channel round-trip and preservation of all other channels.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (channel < 0 || channel > 3) ==> r == rgba,
        channel == 0 ==> (
            ((r >> 24u32) & 0xFFu32) == (spec_clamp_byte(value as int) as u32)
            && (r & 0x00FF_FFFFu32) == (rgba & 0x00FF_FFFFu32)
        ),
        channel == 1 ==> (
            ((r >> 16u32) & 0xFFu32) == (spec_clamp_byte(value as int) as u32)
            && (r & 0xFF00_FFFFu32) == (rgba & 0xFF00_FFFFu32)
        ),
        channel == 2 ==> (
            ((r >> 8u32) & 0xFFu32) == (spec_clamp_byte(value as int) as u32)
            && (r & 0xFFFF_00FFu32) == (rgba & 0xFFFF_00FFu32)
        ),
        channel == 3 ==> (
            (r & 0xFFu32) == (spec_clamp_byte(value as int) as u32)
            && (r & 0xFFFF_FF00u32) == (rgba & 0xFFFF_FF00u32)
        ),
))]
pub fn pack_rgba_channel(rgba: u32, channel: i32, value: i32) -> u32 {
    if channel < 0 || channel > 3 {
        return rgba;
    }
    let b: u32 = clamp_byte(value) as u32;
    let shift: u32 = (8 * (3 - channel)) as u32;
    let res = (rgba & !(0xFFu32 << shift)) | (b << shift);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(b <= 0xFFu32);
        assert(
            (channel == 0 && shift == 24u32 && b <= 0xFFu32 && res == ((rgba & !(0xFFu32 << 24u32)) | (b << 24u32)))
                ==> (((res >> 24u32) & 0xFFu32) == b && (res & 0x00FF_FFFFu32) == (rgba & 0x00FF_FFFFu32))
        ) by (bit_vector);
        assert(
            (channel == 1 && shift == 16u32 && b <= 0xFFu32 && res == ((rgba & !(0xFFu32 << 16u32)) | (b << 16u32)))
                ==> (((res >> 16u32) & 0xFFu32) == b && (res & 0xFF00_FFFFu32) == (rgba & 0xFF00_FFFFu32))
        ) by (bit_vector);
        assert(
            (channel == 2 && shift == 8u32 && b <= 0xFFu32 && res == ((rgba & !(0xFFu32 << 8u32)) | (b << 8u32)))
                ==> (((res >> 8u32) & 0xFFu32) == b && (res & 0xFFFF_00FFu32) == (rgba & 0xFFFF_00FFu32))
        ) by (bit_vector);
        assert(
            (channel == 3 && shift == 0u32 && b <= 0xFFu32 && res == ((rgba & !(0xFFu32 << 0u32)) | (b << 0u32)))
                ==> ((res & 0xFFu32) == b && (res & 0xFFFF_FF00u32) == (rgba & 0xFFFF_FF00u32))
        ) by (bit_vector);
    }
    res
}

/// Verified integer permille (`0..=1000`) normalized slider fraction with clamping.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        min >= -1_000_000,
        max <= 1_000_000,
    ensures
        0 <= r <= 1000,
        max <= min ==> r == 0,
        (max > min && val <= min) ==> r == 0,
        (max > min && val >= max) ==> r == 1000,
))]
pub fn slider_norm_permille(val: i32, min: i32, max: i32) -> i32 {
    if max <= min || val <= min {
        return 0;
    }
    if val >= max {
        return 1000;
    }
    let span: i64 = (max as i64) - (min as i64);
    let num: i64 = ((val as i64) - (min as i64)) * 1000;
    let q: i64 = num / span;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= q <= 1000) by (nonlinear_arith)
            requires span > 0, 0 <= num <= span * 1000, q == num / span;
    }
    q as i32
}

/// Verified integer slider stepping & clamping (`min <= r <= max` whenever `min <= max`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        min <= max,
        min >= -1_000_000,
        max <= 1_000_000,
        0 <= step <= 1_000_000,
    ensures
        min <= r <= max,
))]
pub fn slider_step_i32(val: i32, min: i32, max: i32, step: i32) -> i32 {
    let clamped = if val < min {
        min
    } else if val > max {
        max
    } else {
        val
    };
    if step <= 1 {
        return clamped;
    }
    let rel: i64 = (clamped as i64) - (min as i64);
    let s: i64 = step as i64;
    let q: i64 = (rel + s / 2) / s;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= q <= 2_000_000 && 0 <= (q as int) * (s as int) <= 4_000_000_000_000) by (nonlinear_arith)
            requires 0 <= rel <= 2_000_000, 1 < s <= 1_000_000, (q as int) == ((rel as int) + (s as int) / 2) / (s as int);
    }
    let snapped: i64 = (min as i64) + q * s;
    let res = if snapped < (min as i64) {
        min
    } else if snapped > (max as i64) {
        max
    } else {
        snapped as i32
    };
    res
}

/// Verified permille (`0..=1000`) -> stepped integer slider value, clamped to `[min, max]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        min <= max,
        min >= -1_000_000,
        max <= 1_000_000,
        0 <= step <= 1_000_000,
    ensures
        min <= r <= max,
))]
pub fn slider_from_permille(permille: i32, min: i32, max: i32, step: i32) -> i32 {
    let p: i64 = if permille < 0 {
        0
    } else if permille > 1000 {
        1000
    } else {
        permille as i64
    };
    let span: i64 = (max as i64) - (min as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= p * span <= 2_000_000_000) by (nonlinear_arith)
            requires 0 <= p <= 1000, 0 <= span <= 2_000_000;
    }
    let raw: i64 = (min as i64) + (p * span + 500) / 1000;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((min as int) <= raw <= (max as int)) by (nonlinear_arith)
            requires 0 <= p <= 1000, 0 <= span <= 2_000_000,
                span == (max as int) - (min as int),
                raw == (min as int) + (p * span + 500) / 1000;
    }
    slider_step_i32(raw as i32, min, max, step)
}

// Inline Edit Cursor State Machine (Verus-verified bounds).

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_edit_wf(r),
        r.len == seed_len,
        r.caret == r.len,
        r.anchor == r.len,
))]
pub const fn edit_begin(seed_len: u32, max_len: u32) -> EditCursorState {
    let cap = if max_len > EDIT_MAX_LEN { EDIT_MAX_LEN } else { max_len };
    EditCursorState {
        len: seed_len,
        caret: seed_len,
        anchor: seed_len,
        max_len: cap,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_edit_wf(r),
        r.len == 0 && r.caret == 0 && r.anchor == 0,
))]
pub const fn edit_clear() -> EditCursorState {
    EditCursorState {
        len: 0,
        caret: 0,
        anchor: 0,
        max_len: EDIT_MAX_LEN,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        r.0 <= r.1 <= s.len,
        (r.0 == r.1) <==> (s.caret == s.anchor),
))]
pub const fn edit_selection_range(s: EditCursorState) -> (u32, u32) {
    if s.anchor <= s.caret {
        (s.anchor, s.caret)
    } else {
        (s.caret, s.anchor)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r.0),
        r.1 <==> (s.anchor != s.caret),
        r.0.caret == r.0.anchor,
        !r.1 ==> r.0 == s,
        r.1 ==> r.0.len < s.len,
))]
pub const fn edit_delete_selection(s: EditCursorState) -> (EditCursorState, bool) {
    if s.anchor == s.caret {
        return (s, false);
    }
    let (a, z) = edit_selection_range(s);
    let del = z - a;
    (
        EditCursorState {
            len: s.len - del,
            caret: a,
            anchor: a,
            max_len: s.max_len,
        },
        true,
    )
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r),
        r.anchor == 0 && r.caret == s.len && r.len == s.len,
))]
pub const fn edit_select_all(s: EditCursorState) -> EditCursorState {
    EditCursorState {
        len: s.len,
        caret: s.len,
        anchor: 0,
        max_len: s.max_len,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r),
        r.caret == 0,
        !shift ==> r.anchor == 0,
        shift ==> r.anchor == s.anchor,
))]
pub const fn edit_move_home(s: EditCursorState, shift: bool) -> EditCursorState {
    EditCursorState {
        len: s.len,
        caret: 0,
        anchor: if shift { s.anchor } else { 0 },
        max_len: s.max_len,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r),
        r.caret == s.len,
        !shift ==> r.anchor == s.len,
        shift ==> r.anchor == s.anchor,
))]
pub const fn edit_move_end(s: EditCursorState, shift: bool) -> EditCursorState {
    EditCursorState {
        len: s.len,
        caret: s.len,
        anchor: if shift { s.anchor } else { s.len },
        max_len: s.max_len,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r),
        (!shift && s.anchor != s.caret) ==> (r.caret == r.anchor && r.caret == if s.anchor < s.caret { s.anchor } else { s.caret }),
))]
pub const fn edit_move_left(s: EditCursorState, shift: bool, target: u32) -> EditCursorState {
    if !shift && s.anchor != s.caret {
        let a = if s.anchor < s.caret { s.anchor } else { s.caret };
        EditCursorState {
            len: s.len,
            caret: a,
            anchor: a,
            max_len: s.max_len,
        }
    } else {
        let c = if target > s.len { s.len } else { target };
        EditCursorState {
            len: s.len,
            caret: c,
            anchor: if shift { s.anchor } else { c },
            max_len: s.max_len,
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r),
        (!shift && s.anchor != s.caret) ==> (r.caret == r.anchor && r.caret == if s.anchor > s.caret { s.anchor } else { s.caret }),
))]
pub const fn edit_move_right(s: EditCursorState, shift: bool, target: u32) -> EditCursorState {
    if !shift && s.anchor != s.caret {
        let z = if s.anchor > s.caret { s.anchor } else { s.caret };
        EditCursorState {
            len: s.len,
            caret: z,
            anchor: z,
            max_len: s.max_len,
        }
    } else {
        let c = if target > s.len { s.len } else { target };
        EditCursorState {
            len: s.len,
            caret: c,
            anchor: if shift { s.anchor } else { c },
            max_len: s.max_len,
        }
    }
}

/// Plan an insertion of `clean_len` sanitized chars into the active edit buffer, replacing any
/// active selection. `s.max_len` bounds what may be typed, never the text already there: a longer value (a
/// consumer's label, a hand-edited config) keeps all its characters and only refuses more.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_edit_wf(s),
    ensures
        spec_edit_wf(r.next),
        r.splice_start <= s.len,
        r.splice_del_len <= s.len - r.splice_start,
        r.insert_len <= clean_len,
        r.next.len == s.len - r.splice_del_len + r.insert_len,
        r.next.caret == r.splice_start + r.insert_len,
        r.next.anchor == r.next.caret,
        r.insert_len > 0 ==> r.next.len <= s.max_len,
))]
pub const fn edit_insert_plan(s: EditCursorState, clean_len: u32) -> EditInsertPlan {
    let (a, z) = edit_selection_range(s);
    let del = z - a;
    let after_del = s.len - del;
    let room = if after_del < s.max_len { s.max_len - after_del } else { 0 };
    let ins = if clean_len > room { room } else { clean_len };
    let new_len = after_del + ins;
    let new_caret = a + ins;
    EditInsertPlan {
        next: EditCursorState {
            len: new_len,
            caret: new_caret,
            anchor: new_caret,
            max_len: s.max_len,
        },
        splice_start: a,
        splice_del_len: del,
        insert_len: ins,
    }
}

/// Verified key-event router for `KnobPanel.Key(sdlKey, sdlMods)`.
///
/// Proved priority invariants:
/// - A waiting KeyRow always intercepts keys first (`EDIT_ACT_KEY_WAIT`).
/// - Escape never closes the panel while editing, while a dropdown is open, or while search is active.
/// - AltGr (`LCtrl && RAlt`) suppresses Ctrl shortcuts so European layouts never trigger Ctrl+A/C/X/V/F.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= EDIT_ACT_FKEY_INSERT,
        !panel_open ==> r == EDIT_ACT_NONE,
        (panel_open && has_key_wait) ==> r == EDIT_ACT_KEY_WAIT,
        (panel_open && !has_key_wait && !search_focused && sdl_key == KEY_ESCAPE && (has_edit_row || drop_open))
            ==> r == EDIT_ACT_CANCEL_EDIT_OR_DROP,
        (panel_open && !has_key_wait && !search_focused && sdl_key == KEY_ESCAPE && !has_edit_row && !drop_open && search_active)
            ==> r == EDIT_ACT_CLEAR_SEARCH,
        (panel_open && !has_key_wait && !search_focused && sdl_key == KEY_ESCAPE && !has_edit_row && !drop_open && !search_active)
            ==> r == EDIT_ACT_CLOSE_PANEL,
))]
pub const fn edit_key_dispatch(
    panel_open: bool,
    has_key_wait: bool,
    has_search_box: bool,
    search_focused: bool,
    has_edit_row: bool,
    drop_open: bool,
    drop_searching: bool,
    search_active: bool,
    is_key_bind_row: bool,
    sdl_key: u32,
    sdl_mods: i32,
) -> u8 {
    if !panel_open {
        return EDIT_ACT_NONE;
    }
    if has_key_wait {
        return EDIT_ACT_KEY_WAIT;
    }
    let alt_gr = (sdl_mods & MOD_LCTRL) != 0 && (sdl_mods & MOD_RALT) != 0;
    let ctrl = (sdl_mods & MOD_CTRL) != 0 && !alt_gr;
    let shift = (sdl_mods & MOD_SHIFT) != 0;
    let alt = (sdl_mods & MOD_LALT) != 0 && !alt_gr;

    if has_search_box
        && ((ctrl && !alt && sdl_key == KEY_F)
            || (!ctrl
                && !alt
                && !shift
                && sdl_key == KEY_SLASH
                && !has_edit_row
                && !drop_searching
                && !search_focused))
    {
        return EDIT_ACT_FOCUS_SEARCH;
    }
    if search_focused {
        return EDIT_ACT_KEY_SEARCH;
    }
    if sdl_key == KEY_ESCAPE {
        if has_edit_row || drop_open {
            return EDIT_ACT_CANCEL_EDIT_OR_DROP;
        }
        if search_active {
            return EDIT_ACT_CLEAR_SEARCH;
        }
        return EDIT_ACT_CLOSE_PANEL;
    }
    if sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER {
        return EDIT_ACT_COMMIT;
    }
    if drop_searching {
        return if sdl_key == KEY_BACKSPACE {
            EDIT_ACT_DROP_BACKSPACE
        } else {
            EDIT_ACT_NONE
        };
    }
    if !has_edit_row {
        return EDIT_ACT_NONE;
    }
    if ctrl && !alt {
        match sdl_key {
            KEY_A => return EDIT_ACT_SELECT_ALL,
            KEY_C => return EDIT_ACT_COPY,
            KEY_X => return EDIT_ACT_CUT,
            KEY_V => return EDIT_ACT_PASTE,
            _ => {}
        }
    }
    match sdl_key {
        KEY_BACKSPACE => EDIT_ACT_BACKSPACE,
        KEY_DELETE => EDIT_ACT_DELETE,
        KEY_LEFT => EDIT_ACT_LEFT,
        KEY_RIGHT => EDIT_ACT_RIGHT,
        KEY_HOME => EDIT_ACT_HOME,
        KEY_END => EDIT_ACT_END,
        _ => {
            if is_key_bind_row && sdl_key >= KEY_F1 && sdl_key <= KEY_F12 {
                EDIT_ACT_FKEY_INSERT
            } else {
                EDIT_ACT_NONE
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Domain 5: KeyRow capture state machine
// ---------------------------------------------------------------------------

/// True when `code` is one of the eight SDL modifier keys (`Left/Right Ctrl/Shift/Alt/GUI`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (FIRST_MODIFIER <= code && code < FIRST_MODIFIER + MODIFIER_COUNT),
))]
pub const fn is_modifier_key(code: i32) -> bool {
    code >= FIRST_MODIFIER && code < FIRST_MODIFIER + MODIFIER_COUNT
}

/// Map an SDL modifier keycode to its `SdlKeymod` chord bit (`Ctrl`, `Shift`, `LAlt`), or `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r & !CHORD_MOD_MASK) == 0i32,
))]
pub fn mod_bit_of(sdl_key: i32) -> i32 {
    let bit = if sdl_key == FIRST_MODIFIER || sdl_key == FIRST_MODIFIER + 4 {
        MOD_CTRL
    } else if sdl_key == FIRST_MODIFIER + 1 || sdl_key == FIRST_MODIFIER + 5 {
        MOD_SHIFT
    } else if sdl_key == FIRST_MODIFIER + 2 {
        MOD_LALT
    } else {
        0
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((MOD_CTRL & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        assert((MOD_SHIFT & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        assert((MOD_LALT & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    bit
}

/// Begin listening on a key row.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_key_capture_wf(r),
        r.phase == KEY_PHASE_LISTENING,
        r.held_mod_mask == 0 && r.last_held_mod_key == 0,
))]
pub fn key_capture_begin(allow_chords: bool, keys_only: bool) -> KeyCaptureState {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    KeyCaptureState {
        phase: KEY_PHASE_LISTENING,
        allow_chords: if allow_chords { 1 } else { 0 },
        keys_only: if keys_only { 1 } else { 0 },
        _pad: 0,
        held_mod_mask: 0,
        last_held_mod_key: 0,
    }
}

/// End listening/warning and return to `IDLE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.next),
        r.next.phase == KEY_PHASE_IDLE,
        r.outcome == KEY_OUT_CANCELLED,
        r.eff_mods == 0i32,
        (r.was_warned != 0u8) <==> (st.phase == KEY_PHASE_WARNING),
))]
pub fn key_capture_stop(st: KeyCaptureState) -> KeyCaptureStep {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    KeyCaptureStep {
        next: KeyCaptureState {
            phase: KEY_PHASE_IDLE,
            allow_chords: 0,
            keys_only: 0,
            _pad: 0,
            held_mod_mask: 0,
            last_held_mod_key: 0,
        },
        outcome: KEY_OUT_CANCELLED,
        was_warned: if st.phase == KEY_PHASE_WARNING { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        eff_mods: 0,
    }
}

/// Handle a key press while a KeyRow may be waiting (`KnobPanel.WaitingKey`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.next),
        r.outcome <= KEY_OUT_BIND_BARE,
        (r.eff_mods & !CHORD_MOD_MASK) == 0i32,
        st.phase == KEY_PHASE_IDLE ==> (r.outcome == KEY_OUT_IGNORED && r.next == st),
        (st.phase != KEY_PHASE_IDLE && sdl_key == KEY_ESCAPE) ==> (r.outcome == KEY_OUT_CANCELLED && r.next.phase == KEY_PHASE_IDLE),
        (st.phase == KEY_PHASE_WARNING && (sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER))
            ==> r.outcome == KEY_OUT_CONFIRM_PENDING,
        (st.phase != KEY_PHASE_IDLE && sdl_key == KEY_BACKSPACE)
            ==> r.outcome == KEY_OUT_UNBIND,
))]
pub fn key_capture_on_key(st: KeyCaptureState, sdl_key: u32, sdl_mods: i32) -> KeyCaptureStep {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    if st.phase == KEY_PHASE_IDLE {
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_IGNORED,
            was_warned: 0,
            _pad0: 0,
            _pad1: 0,
            eff_mods: 0,
        };
    }
    if sdl_key == KEY_ESCAPE {
        return key_capture_stop(st);
    }
    if st.phase == KEY_PHASE_WARNING && (sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER) {
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_CONFIRM_PENDING,
            was_warned: 1,
            _pad0: 0,
            _pad1: 0,
            eff_mods: 0,
        };
    }
    if sdl_key == KEY_BACKSPACE {
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_UNBIND,
            was_warned: if st.phase == KEY_PHASE_WARNING { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            eff_mods: 0,
        };
    }
    if st.allow_chords != 0 {
        let old_mask = st.held_mod_mask;
        let mb = mod_bit_of(sdl_key as i32);
        if mb != 0 {
            let new_mask = old_mask | mb;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(((old_mask & !CHORD_MOD_MASK) == 0i32 && (mb & !CHORD_MOD_MASK) == 0i32)
                    ==> (((old_mask | mb) & !CHORD_MOD_MASK) == 0i32)) by (bit_vector);
            }
            let next = KeyCaptureState {
                phase: st.phase,
                allow_chords: st.allow_chords,
                keys_only: st.keys_only,
                _pad: 0,
                held_mod_mask: new_mask,
                last_held_mod_key: sdl_key as i32,
            };
            return KeyCaptureStep {
                next,
                outcome: KEY_OUT_HOLD_MOD,
                was_warned: 0,
                _pad0: 0,
                _pad1: 0,
                eff_mods: new_mask,
            };
        }
        let eff = (sdl_mods | old_mask) & CHORD_MOD_MASK;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((((sdl_mods | old_mask) & CHORD_MOD_MASK) & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        }
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_BIND_CHORD,
            was_warned: 0,
            _pad0: 0,
            _pad1: 0,
            eff_mods: eff,
        };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    KeyCaptureStep {
        next: st,
        outcome: KEY_OUT_BIND_BARE,
        was_warned: 0,
        _pad0: 0,
        _pad1: 0,
        eff_mods: 0,
    }
}

/// Handle a mouse button press while a KeyRow may be waiting (`KnobPanel.KeyButton`).
///
/// Proved invariants matching `KeyRowApprovedExamples` & `KeyRowUnasked`:
/// - Idle or `keys_only` always ignores mouse buttons.
/// - Bare left/middle/right clicks (`-1/-2/-3` without chord modifiers) are always ignored.
/// - Thumb buttons (`-4/-5`) are accepted when listening and `!keys_only`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.next),
        (r.eff_mods & !CHORD_MOD_MASK) == 0i32,
        (st.phase == KEY_PHASE_IDLE || st.keys_only != 0u8) ==> r.outcome == KEY_OUT_IGNORED,
        (st.phase != KEY_PHASE_IDLE && st.keys_only == 0u8 && (code == -4 || code == -5))
            ==> (r.outcome == KEY_OUT_BIND_CHORD || r.outcome == KEY_OUT_BIND_BARE),
        (st.allow_chords == 0u8 && code != -4 && code != -5) ==> r.outcome == KEY_OUT_IGNORED,
        ((sdl_mods & CHORD_MOD_MASK) == 0i32 && st.held_mod_mask == 0i32 && (code == -1 || code == -2 || code == -3))
            ==> r.outcome == KEY_OUT_IGNORED,
))]
pub fn key_capture_on_mouse_button(
    st: KeyCaptureState,
    code: i32,
    sdl_mods: i32,
) -> KeyCaptureStep {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
    }
    if st.phase == KEY_PHASE_IDLE || st.keys_only != 0 {
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_IGNORED,
            was_warned: 0,
            _pad0: 0,
            _pad1: 0,
            eff_mods: 0,
        };
    }
    if st.allow_chords != 0 {
        let old_mask = st.held_mod_mask;
        let eff = (sdl_mods | old_mask) & CHORD_MOD_MASK;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((((sdl_mods | old_mask) & CHORD_MOD_MASK) & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
            assert((((sdl_mods & CHORD_MOD_MASK) == 0i32) && old_mask == 0i32)
                ==> (((sdl_mods | old_mask) & CHORD_MOD_MASK) == 0i32)) by (bit_vector);
        }
        let allowed = (code == -4 || code == -5)
            || (eff != 0 && (code == -1 || code == -2 || code == -3));
        if !allowed {
            return KeyCaptureStep {
                next: st,
                outcome: KEY_OUT_IGNORED,
                was_warned: 0,
                _pad0: 0,
                _pad1: 0,
                eff_mods: 0,
            };
        }
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_BIND_CHORD,
            was_warned: 0,
            _pad0: 0,
            _pad1: 0,
            eff_mods: eff,
        };
    }
    if code != -4 && code != -5 {
        return KeyCaptureStep {
            next: st,
            outcome: KEY_OUT_IGNORED,
            was_warned: 0,
            _pad0: 0,
            _pad1: 0,
            eff_mods: 0,
        };
    }
    KeyCaptureStep {
        next: st,
        outcome: KEY_OUT_BIND_BARE,
        was_warned: 0,
        _pad0: 0,
        _pad1: 0,
        eff_mods: 0,
    }
}

/// Poll live modifier state each frame; if a held bare modifier was released without another key,
/// returns its keycode so the caller binds the bare modifier (`KnobPanel.PollHeldModifier`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.0),
        st.phase != KEY_PHASE_LISTENING ==> (r.1 == 0 && r.0 == st),
        r.1 != 0 ==> (r.0.held_mod_mask == 0 && r.0.last_held_mod_key == 0),
))]
pub fn key_capture_poll_held_modifier(
    st: KeyCaptureState,
    live_sdl_mods: i32,
) -> (KeyCaptureState, i32) {
    if st.phase != KEY_PHASE_LISTENING || st.held_mod_mask == 0 {
        return (st, 0);
    }
    if (live_sdl_mods & st.held_mod_mask) == 0 && st.last_held_mod_key != 0 {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        }
        let bare = st.last_held_mod_key;
        let next = KeyCaptureState {
            phase: st.phase,
            allow_chords: st.allow_chords,
            keys_only: st.keys_only,
            _pad: 0,
            held_mod_mask: 0,
            last_held_mod_key: 0,
        };
        (next, bare)
    } else {
        (st, 0)
    }
}

/// Transition after `Choose(name)` checks for clashes.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.0),
        st.phase == KEY_PHASE_IDLE ==> (r.1 == CHOOSE_NONE && r.0 == st),
        (st.phase != KEY_PHASE_IDLE && !has_clash) ==> (r.1 == CHOOSE_COMMIT && r.0.phase == KEY_PHASE_IDLE),
        (st.phase != KEY_PHASE_IDLE && has_clash) ==> (r.1 == CHOOSE_WARN && r.0.phase == KEY_PHASE_WARNING && r.0.held_mod_mask == 0 && r.0.last_held_mod_key == 0),
))]
pub fn key_capture_on_choose(st: KeyCaptureState, has_clash: bool) -> (KeyCaptureState, u8) {
    if st.phase == KEY_PHASE_IDLE {
        return (st, CHOOSE_NONE);
    }
    if !has_clash {
        (key_capture_stop(st).next, CHOOSE_COMMIT)
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((0i32 & !CHORD_MOD_MASK) == 0i32) by (bit_vector);
        }
        let next = KeyCaptureState {
            phase: KEY_PHASE_WARNING,
            allow_chords: st.allow_chords,
            keys_only: st.keys_only,
            _pad: 0,
            held_mod_mask: 0,
            last_held_mod_key: 0,
        };
        (next, CHOOSE_WARN)
    }
}

/// Confirm a pending clash warning (`KnobPanel.ConfirmKey`): binds only if a warning was active.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.0),
        r.0.phase == KEY_PHASE_IDLE,
        r.1 <==> (st.phase == KEY_PHASE_WARNING),
))]
pub fn key_capture_confirm(st: KeyCaptureState) -> (KeyCaptureState, bool) {
    let should_commit = st.phase == KEY_PHASE_WARNING;
    (key_capture_stop(st).next, should_commit)
}

/// Any mouse click while waiting stops the wait; returns `true` iff it dismissed a warning (so the
/// click must go no further — `KnobPanel.KeyDismissed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_key_capture_wf(st),
    ensures
        spec_key_capture_wf(r.0),
        r.0.phase == KEY_PHASE_IDLE,
        r.1 <==> (st.phase == KEY_PHASE_WARNING),
))]
pub fn key_capture_dismiss_click(st: KeyCaptureState) -> (KeyCaptureState, bool) {
    let warned = st.phase == KEY_PHASE_WARNING;
    (key_capture_stop(st).next, warned)
}

// ---------------------------------------------------------------------------
// Domain 6: Accordion, cubic ease-out animation, row height & scroll bounds
// ---------------------------------------------------------------------------

/// Verified cubic ease-out `1 - (1 - u)^3` in permille (`0..=1000`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= u_permille <= 1000,
    ensures
        r == spec_ease_out_cubic_permille(u_permille as int),
        0 <= r <= 1000,
        u_permille == 0 ==> r == 0,
        u_permille == 1000 ==> r == 1000,
))]
pub fn ease_out_cubic_permille(u_permille: i32) -> i32 {
    let inv: i64 = (1000 - u_permille) as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= inv <= 1000);
        assert(0 <= inv * inv <= 1_000_000) by (nonlinear_arith)
            requires 0 <= inv <= 1000;
        assert(0 <= inv * inv * inv <= 1_000_000_000) by (nonlinear_arith)
            requires 0 <= inv <= 1000, 0 <= inv * inv <= 1_000_000;
    }
    let sq: i64 = inv * inv;
    let cube: i64 = sq * inv;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= cube / 1_000_000 <= 1000) by (nonlinear_arith)
            requires 0 <= cube <= 1_000_000_000;
        assert(u_permille == 0 ==> cube == 1_000_000_000) by (nonlinear_arith)
            requires inv == 1000 - u_permille, sq == inv * inv, cube == sq * inv;
        assert(u_permille == 1000 ==> cube == 0) by (nonlinear_arith)
            requires inv == 1000 - u_permille, sq == inv * inv, cube == sq * inv;
    }
    (1000 - cube / 1_000_000) as i32
}

/// Verified content fade alpha (`350..=1000` permille) for section transition animation.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= u_permille <= 1000,
    ensures
        350 <= r <= 1000,
        u_permille == 0 ==> r == 350,
        u_permille == 1000 ==> r == 1000,
))]
pub fn content_alpha_permille(u_permille: i32) -> i32 {
    let e = ease_out_cubic_permille(u_permille);
    let alpha = 350 + (650 * e) / 1000;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (650 * (e as int)) / 1000 <= 650) by (nonlinear_arith)
            requires 0 <= e <= 1000;
    }
    alpha
}

/// Toggle an accordion open/closed state.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == !was_open,
))]
pub const fn accordion_toggle(was_open: bool) -> bool {
    !was_open
}

/// Number of emitted rows for an accordion (header alone when collapsed, header + children when open).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        child_count < usize::MAX,
    ensures
        !open ==> r == 1,
        open ==> r == 1 + child_count,
))]
pub const fn accordion_visible_rows(open: bool, child_count: usize) -> usize {
    if open { 1 + child_count } else { 1 }
}

/// Verified integer-unit control row height model (`KnobPanel.RowH` + master margins).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        label_lines <= 64,
        help_lines <= 64,
        0 <= row_pad_y <= 10_000,
        0 <= body_lh <= 10_000,
        0 <= small_lh <= 10_000,
        0 <= help_gap <= 10_000,
        0 <= min_plain <= 100_000,
        min_plain <= min_helped <= 100_000,
        0 <= master_extra <= 10_000,
    ensures
        r >= min_plain,
        (!adv && help_lines > 0) ==> r >= min_helped,
        master ==> r >= min_plain + master_extra,
        r >= 2 * row_pad_y
            + (if label_lines > 0 { label_lines as i32 } else { 1 }) * body_lh
            + (if help_lines > 0 { help_gap + (help_lines as i32) * small_lh } else { 0 })
            + (if master { master_extra } else { 0 }),
))]
pub fn row_height_units(
    label_lines: usize,
    help_lines: usize,
    adv: bool,
    master: bool,
    row_pad_y: i32,
    body_lh: i32,
    small_lh: i32,
    help_gap: i32,
    min_plain: i32,
    min_helped: i32,
    master_extra: i32,
) -> i32 {
    let ll = if label_lines > 0 { label_lines as i32 } else { 1 };
    let hl = help_lines as i32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (ll as int) * (body_lh as int) <= 640_000) by (nonlinear_arith)
            requires 1 <= ll <= 64, 0 <= body_lh <= 10_000;
        assert(0 <= (hl as int) * (small_lh as int) <= 640_000) by (nonlinear_arith)
            requires 0 <= hl <= 64, 0 <= small_lh <= 10_000;
    }
    let help_part = if help_lines > 0 {
        help_gap + hl * small_lh
    } else {
        0
    };
    let h = 2 * row_pad_y + ll * body_lh + help_part;
    let min_h = if adv || help_lines == 0 {
        min_plain
    } else {
        min_helped
    };
    let base = if h < min_h { min_h } else { h };
    if master { base + master_extra } else { base }
}

/// Verified scroll-offset clamp (`0 <= r <= max(0, content_h - view_h)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= content_h,
        0 <= view_h,
    ensures
        content_h <= view_h ==> r == 0,
        content_h > view_h ==> (0 <= r <= content_h - view_h),
))]
pub const fn clamp_scroll_units(offset: i32, content_h: i32, view_h: i32) -> i32 {
    if content_h <= view_h {
        return 0;
    }
    let max_off = content_h - view_h;
    if offset < 0 {
        0
    } else if offset > max_off {
        max_off
    } else {
        offset
    }
}

/// Verified scroll-into-view offset for `KnobPanel.KeepAdding`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= row_top <= 100_000_000,
        0 <= row_h <= 100_000_000,
        0 <= view_h <= 100_000_000,
        0 <= content_h <= 100_000_000,
        0 <= cur_offset <= 100_000_000,
    ensures
        content_h <= view_h ==> r == 0,
        content_h > view_h ==> (0 <= r <= content_h - view_h),
))]
pub const fn keep_adding_scroll_units(
    row_top: i32,
    row_h: i32,
    cur_offset: i32,
    view_h: i32,
    content_h: i32,
) -> i32 {
    let bottom = row_top + row_h;
    let desired = if bottom > cur_offset + view_h {
        bottom - view_h
    } else {
        cur_offset
    };
    clamp_scroll_units(desired, content_h, view_h)
}

/// Verified row hit-test over laid-out row top/height arrays.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tops@.len() == heights@.len(),
        tops@.len() <= i32::MAX as usize,
        forall|i: int| 0 <= i < tops@.len() ==>
            -100_000_000 <= (#[trigger] tops@[i]) <= 100_000_000 && 0 <= heights@[i] <= 100_000_000,
    ensures
        r == -1 || (
            0 <= r && (r as usize) < tops@.len()
            && tops@[r as int] <= cy && cy < tops@[r as int] + heights@[r as int]
        ),
))]
pub fn row_hit_index(tops: &[i32], heights: &[i32], cy: i32) -> i32 {
    let mut i: usize = 0;
    while i < tops.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= tops@.len(),
                tops@.len() == heights@.len(),
                tops@.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < tops@.len() ==>
                    -100_000_000 <= (#[trigger] tops@[k]) <= 100_000_000 && 0 <= heights@[k] <= 100_000_000,
            ]);
            verus_builtin::decreases(tops@.len() - i);
        });
        let top = tops[i];
        let h = heights[i];
        if cy >= top && cy < top + h {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// Panel visibility gate (`KnobPanelService.Visible`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (in_game || at_main_menu || options_open),
))]
pub const fn service_visible(in_game: bool, at_main_menu: bool, options_open: bool) -> bool {
    in_game || at_main_menu || options_open
}

/// Surface-departure edge detector (`KnobPanelService.Draw`): true when the game left a module
/// or left the main menu since the prior frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((was_in_module && !in_module) || (was_at_menu && !at_menu)),
))]
pub const fn service_left_surface(
    was_in_module: bool,
    in_module: bool,
    was_at_menu: bool,
    at_menu: bool,
) -> bool {
    (was_in_module && !in_module) || (was_at_menu && !at_menu)
}

// ---------------------------------------------------------------------------
// Floating-point geometry / slider / animation helpers (exact C# parity)
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn round_f32_ties_to_even(v: f32) -> f32 {
    // Matches C# `MathF.Round(v)` (IEEE 754 round-to-nearest-even).
    #[cfg(not(verus_keep_ghost))]
    {
        if !v.is_finite() {
            return v;
        }
        let trunc = (v as i64) as f32;
        let diff = v - trunc;
        let abs_diff = if diff < 0.0 { -diff } else { diff };
        if abs_diff < 0.5 {
            trunc
        } else if abs_diff > 0.5 {
            if v >= 0.0 { trunc + 1.0 } else { trunc - 1.0 }
        } else {
            // Exact .5 tie: round to even integer.
            let t = v as i64;
            if t % 2 == 0 {
                trunc
            } else if v >= 0.0 {
                trunc + 1.0
            } else {
                trunc - 1.0
            }
        }
    }
    #[cfg(verus_keep_ghost)]
    {
        v
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_neg_f32(x: f32) -> f32 {
    // Fast, no_std accurate approximation of exp(-x) for x >= 0 (used in exponential UI glides).
    // Uses range reduction exp(-x) = 2^(-k) * exp(-r) with degree-6 minimax/Taylor polynomial on [0, ln2].
    if x <= 0.0 {
        return 1.0;
    }
    if x >= 88.0 {
        return 0.0;
    }
    const LN2: f32 = 0.693_147_2;
    const INV_LN2: f32 = 1.442_695;
    let k_f = (x * INV_LN2) as i32;
    let r = x - (k_f as f32) * LN2;
    // exp(-r) on [0, ln2] via degree-6 Taylor series: error < 1e-6.
    let r2 = r * r;
    let r3 = r2 * r;
    let r4 = r2 * r2;
    let r5 = r4 * r;
    let r6 = r3 * r3;
    let poly = 1.0 - r + r2 * 0.5 - r3 * (1.0 / 6.0) + r4 * (1.0 / 24.0) - r5 * (1.0 / 120.0)
        + r6 * (1.0 / 720.0);
    // Multiply by 2^(-k_f) via IEEE 754 exponent adjustment.
    if k_f >= 126 {
        return 0.0;
    }
    let scale_bits: u32 = ((127 - k_f) as u32) << 23;
    poly * f32::from_bits(scale_bits)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rect_contains_f32(mx: f32, my: f32, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    mx >= x0 && mx < x1 && my >= y0 && my < y1
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn panel_shown_h(collapsed: bool, header_h: f32, full_h: f32) -> f32 {
    if collapsed { header_h } else { full_h }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn panel_contains_f32(
    open: bool,
    mx: f32,
    my: f32,
    x: f32,
    y: f32,
    w: f32,
    shown_h: f32,
    drop_contains: bool,
) -> bool {
    open && ((mx >= x && mx < x + w && my >= y && my < y + shown_h) || drop_contains)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cat_content_y_f32(
    i: i32,
    em: f32,
    nav_h: f32,
    has_divider: bool,
    alloy_idx: i32,
    divider_h: f32,
) -> f32 {
    0.4 * em + (i as f32) * nav_h + if has_divider && i >= alloy_idx { divider_h } else { 0.0 }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cat_hit_f32(
    cy: f32,
    em: f32,
    nav_h: f32,
    cat_len: i32,
    has_divider: bool,
    alloy_idx: i32,
    divider_h: f32,
) -> i32 {
    if cat_len <= 0 || nav_h <= 0.0 {
        return -1;
    }
    for i in 0..cat_len {
        let top = cat_content_y_f32(i, em, nav_h, has_divider, alloy_idx, divider_h);
        if cy >= top && cy < top + nav_h {
            return i;
        }
    }
    -1
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn nav_hit_f32(cy: f32, em: f32, nav_h: f32, count: i32) -> i32 {
    if count <= 0 || nav_h <= 0.0 {
        return -1;
    }
    let rel = cy - 0.4 * em;
    if rel < 0.0 {
        return -1;
    }
    let idx = (rel / nav_h) as i32;
    if idx >= 0 && idx < count { idx } else { -1 }
}

/// Where on its track (`0..=1`) a slider's grip sits for `val`. A `tapered` slider's value grows with the square of
/// the grip's position, which spreads the low end of the range over more of the track.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slider_norm_f32(val: f32, min: f32, max: f32, tapered: bool) -> f32 {
    let share = if max > min { (val - min) / (max - min) } else { 0.0 };
    if tapered { crate::math::sqrt_f32(share) } else { share }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slider_norm_i32_f32(val: i32, min: i32, max: i32) -> f32 {
    if max > min {
        (val - min) as f32 / (max - min) as f32
    } else {
        0.0
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slider_x_to_norm_f32(mx: f32, x0: f32, x1: f32) -> f32 {
    let norm = if x1 > x0 { (mx - x0) / (x1 - x0) } else { 0.0 };
    if norm < 0.0 {
        0.0
    } else if norm > 1.0 {
        1.0
    } else {
        norm
    }
}

/// The value under a grip at `norm`, snapped to `step`: the inverse of [`slider_norm_f32`].
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slider_snap_f32(norm: f32, min: f32, max: f32, step: f32, tapered: bool) -> f32 {
    let share = if tapered { norm * norm } else { norm };
    let v = min + share * (max - min);
    if step <= 0.0 {
        return v;
    }
    let steps = round_f32_ties_to_even((v - min) / step);
    // A step that is one n-th (0.001) divides by n: 0.001 has no exact f32, and its multiples would print as 0.056000002.
    let n = round_f32_ties_to_even(1.0 / step);
    if n >= 1.0 && crate::math::abs_f32(n * step - 1.0) < 1e-5 {
        min + steps / n
    } else {
        min + steps * step
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slider_snap_i32(norm: f32, min: i32, max: i32, step: i32) -> i32 {
    let mut v = min + round_f32_ties_to_even(norm * (max - min) as f32) as i32;
    if step > 1 {
        v = min + round_f32_ties_to_even((v - min) as f32 / step as f32) as i32 * step;
    }
    v
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn row_height_f32(
    label_lines: i32,
    help_lines: i32,
    adv: bool,
    master: bool,
    em: f32,
    body_lh: f32,
    small_lh: f32,
) -> f32 {
    let ll = if label_lines > 0 { label_lines } else { 1 };
    let row_pad_y = 0.4 * em;
    let h = 2.0 * row_pad_y
        + (ll as f32) * body_lh
        + if help_lines > 0 {
            0.1 * em + (help_lines as f32) * small_lh
        } else {
            0.0
        };
    let min_h = if adv || help_lines <= 0 {
        2.4 * em
    } else {
        3.3 * em
    };
    let base = if h < min_h { min_h } else { h };
    if master { base + 0.9 * em } else { base }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn label_width_f32(
    list_inner_w: f32,
    ctl_kind: u8,
    ctl_w: f32,
    control_col_w: f32,
    gap: f32,
    extra_w: f32,
    master: bool,
    in_accordion: bool,
    em: f32,
) -> f32 {
    let ctl = if ctl_kind == KIND_LIST || ctl_kind == KIND_LINK {
        ctl_w
    } else if control_col_w > ctl_w {
        control_col_w
    } else {
        ctl_w
    };
    let w = list_inner_w
        - ctl
        - gap
        - extra_w
        - if master { 1.8 * em } else { 0.0 }
        - if in_accordion { 0.7 * em } else { 0.0 };
    let floor = 4.0 * em;
    if w < floor { floor } else { w }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn window_fit_face_px(
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    w_frac: f32,
    h_frac: f32,
    cat_frac: f32,
    sub_frac: f32,
    min_px: f32,
    max_px: f32,
) -> FacePxOut {
    let s = if scale < 1.0 { 1.0 } else { scale };
    let max_w = if vp_w > 0.0 {
        round_f32_ties_to_even(vp_w * if w_frac > 0.92 { w_frac } else { 0.92 })
    } else {
        f32::MAX
    };
    let max_h = if vp_h > 0.0 {
        round_f32_ties_to_even(vp_h * if h_frac > 0.90 { h_frac } else { 0.90 })
    } else {
        f32::MAX
    };
    let lf = 1.0 - cat_frac - sub_frac;
    let list_frac = if lf < 0.2 { 0.2 } else { lf };
    let min_list_em = if sub_frac > 0.0 { 26.0 } else { 23.0 };
    let mut max_em = max_w * list_frac / min_list_em;
    if cat_frac > 0.0 {
        let c = max_w * cat_frac / 8.0;
        if c < max_em {
            max_em = c;
        }
    }
    if sub_frac > 0.0 {
        let sb = max_w * sub_frac / 9.0;
        if sb < max_em {
            max_em = sb;
        }
    }
    let h_lim = max_h / 18.0;
    if h_lim < max_em {
        max_em = h_lim;
    }
    let want_body = FACE_PX * s;
    let raw_body = if want_body < max_em { want_body } else { max_em };
    let clamped_body = if raw_body < min_px {
        min_px
    } else if raw_body > max_px {
        max_px
    } else {
        raw_body
    };
    let body_px = round_f32_ties_to_even(clamped_body);
    let raw_small = body_px * (SMALL_PX / FACE_PX);
    let clamped_small = if raw_small < min_px {
        min_px
    } else if raw_small > max_px {
        max_px
    } else {
        raw_small
    };
    let small_px = round_f32_ties_to_even(clamped_small);
    FacePxOut { body_px, small_px }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn window_measure(
    vp_w: f32,
    vp_h: f32,
    em: f32,
    w_frac: f32,
    h_frac: f32,
    cat_frac: f32,
    sub_frac: f32,
) -> WindowMeasureOut {
    let max_w_em = if sub_frac > 0.0 { 68.0 } else { 50.0 };
    let vw_cap = vp_w * w_frac;
    let em_cap = em * max_w_em;
    let base_w = round_f32_ties_to_even(if vw_cap < em_cap { vw_cap } else { em_cap });
    let base_h = round_f32_ties_to_even(vp_h * h_frac);
    let lf = 1.0 - cat_frac - sub_frac;
    let list_frac = if lf < 0.2 { 0.2 } else { lf };
    let min_list_em = if sub_frac > 0.0 { 26.0 } else { 23.0 };
    let l_need = min_list_em / list_frac;
    let c_need = if cat_frac > 0.0 { 8.0 / cat_frac } else { 0.0 };
    let mut need_w = em * if l_need > c_need { l_need } else { c_need };
    if sub_frac > 0.0 {
        let s_need = em * (9.0 / sub_frac);
        if s_need > need_w {
            need_w = s_need;
        }
    }
    let need_h = em * 18.0;
    let max_w = round_f32_ties_to_even(vp_w * if w_frac > 0.92 { w_frac } else { 0.92 });
    let max_h = round_f32_ties_to_even(vp_h * if h_frac > 0.90 { h_frac } else { 0.90 });
    let w_pre = if base_w > need_w { base_w } else { need_w };
    let w_clamped = if w_pre < base_w {
        base_w
    } else if w_pre > max_w {
        max_w
    } else {
        w_pre
    };
    let h_pre = if base_h > need_h { base_h } else { need_h };
    let h_clamped = if h_pre < base_h {
        base_h
    } else if h_pre > max_h {
        max_h
    } else {
        h_pre
    };
    WindowMeasureOut {
        w: round_f32_ties_to_even(w_clamped),
        h: round_f32_ties_to_even(h_clamped),
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_toggle_step(seeded: bool, current: f32, on: bool, dt: f32, rate: f32) -> f32 {
    let target = if on { 1.0 } else { 0.0 };
    if !seeded || dt <= 0.0 || rate <= 0.0 {
        return target;
    }
    let mut next = current + (target - current) * (1.0 - exp_neg_f32(rate * dt));
    let diff = target - next;
    if (if diff < 0.0 { -diff } else { diff }) < 0.01 {
        next = target;
    }
    next
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_step(
    now_ticks: i64,
    last_tick: i64,
    freq: i64,
    smooth_scroll_enabled: bool,
    content_start: i64,
    fade_sec: f32,
    em: f32,
    nav_rate: f32,
    has_cat: bool,
    target_cat: f32,
    cur_cat_y: f32,
    has_sub: bool,
    target_sub: f32,
    cur_sub_y: f32,
    has_alloy_dock: bool,
    alloy_on: bool,
    cur_alloy_t: f32,
    toggle_rate: f32,
) -> AnimStepOut {
    let dt = if last_tick == 0 || now_ticks <= last_tick || freq <= 0 {
        0.0
    } else {
        let raw = (now_ticks - last_tick) as f32 / freq as f32;
        if raw < 0.0 {
            0.0
        } else if raw > ANIM_MAX_DT {
            ANIM_MAX_DT
        } else {
            raw
        }
    };
    let smooth_active = u8::from(dt > 0.0 && smooth_scroll_enabled);

    let (content_alpha, content_slide_y, content_done) =
        if content_start != 0 && now_ticks > content_start && fade_sec > 0.0 && freq > 0 {
            let raw_u = (now_ticks - content_start) as f32 / (fade_sec * freq as f32);
            let u = if raw_u < 0.0 {
                0.0
            } else if raw_u > 1.0 {
                1.0
            } else {
                raw_u
            };
            let inv = 1.0 - u;
            let ease = 1.0 - inv * inv * inv;
            if u >= 1.0 {
                (1.0, 0.0, 1u8)
            } else {
                (0.35 + 0.65 * ease, (1.0 - ease) * CONTENT_SLIDE_EM * em, 0u8)
            }
        } else {
            (1.0, 0.0, 1u8)
        };

    let nav_k = if dt > 0.0 && nav_rate > 0.0 {
        1.0 - exp_neg_f32(nav_rate * dt)
    } else {
        1.0
    };
    let cat_bar_y = if has_cat {
        let diff = target_cat - cur_cat_y;
        let abs_diff = if diff < 0.0 { -diff } else { diff };
        if cur_cat_y.is_nan() || dt <= 0.0 || nav_rate <= 0.0 || abs_diff < 0.5 {
            target_cat
        } else {
            cur_cat_y + diff * nav_k
        }
    } else {
        cur_cat_y
    };

    let sub_bar_y = if has_sub {
        let diff = target_sub - cur_sub_y;
        let abs_diff = if diff < 0.0 { -diff } else { diff };
        if cur_sub_y.is_nan() || dt <= 0.0 || nav_rate <= 0.0 || abs_diff < 0.5 {
            target_sub
        } else {
            cur_sub_y + diff * nav_k
        }
    } else {
        f32::NAN
    };

    let alloy_toggle_t = if has_alloy_dock {
        anim_toggle_step(cur_alloy_t >= 0.0, cur_alloy_t, alloy_on, dt, toggle_rate)
    } else {
        cur_alloy_t
    };

    AnimStepOut {
        dt,
        content_alpha,
        content_slide_y,
        cat_bar_y,
        sub_bar_y,
        alloy_toggle_t,
        content_done,
        smooth_active,
        _pad0: 0,
        _pad1: 0,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn native_column_scale(em: f32) -> f32 {
    if em > 0.0 { em / FACE_PX } else { 0.0 }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn row_art_clip_rect(x: f32, y: f32, w: f32, h: f32) -> ClipRectI32 {
    let cw = if w.is_finite() {
        let t = w as i32;
        if (t as f32) < w { t + 1 } else { t }
    } else {
        0
    };
    let ch = if h.is_finite() {
        let t = h as i32;
        if (t as f32) < h { t + 1 } else { t }
    } else {
        0
    };
    ClipRectI32 {
        x: x as i32,
        y: y as i32,
        w: cw,
        h: ch,
    }
}

/// Whether a key press over the settings panel starts a hold-to-peek. The panel must be open, shown and unfolded,
/// nothing may be taking typed keys (a field edit, the search box, a dropdown search or a key row waiting for its
/// key), and the press must be the bound peek key (`bound_key` > 0) with exactly its modifiers. A repeat of the
/// key while a peek already holds is the peek's own, so it starts nothing new.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn peek_starts(
    open: bool,
    shown: bool,
    collapsed: bool,
    typing: bool,
    peeking: bool,
    bound_key: i32,
    sdl_key: u32,
    mods_match: bool,
) -> bool {
    open && shown && !collapsed && !typing && !peeking && bound_key > 0 && sdl_key == bound_key as u32 && mods_match
}

/// Whether a running hold-to-peek still holds this frame: the key is still down (as the live keyboard state reads it,
/// which reads up once the window loses focus), and the panel is still open, shown and unfolded. Anything else
/// ends the peek, so it can never outlive the key.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn peek_holds(peeking: bool, open: bool, shown: bool, collapsed: bool, key_down: bool) -> bool {
    peeking && open && shown && !collapsed && key_down
}

/// Whether a key press is eaten by a running hold-to-peek: while the panel is open and peeking, the bound key's own
/// repeats belong to the peek and never reach the game (held Space would otherwise toggle pause on every repeat).
/// Every other key passes, so the game plays while you look.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn peek_eats(peeking: bool, open: bool, bound_key: i32, sdl_key: u32) -> bool {
    peeking && open && bound_key > 0 && sdl_key == bound_key as u32
}

/// The see-through amount after one frame: it moves linearly toward 1 while a slider is held (`on`) and back to 0
/// after, over `sec` seconds (already scaled by `ui.motion`). With `sec` <= 0 (motion off) it snaps. Clamped to
/// `[0, 1]`; a non-finite input settles at the target.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn see_through_step(current: f32, on: bool, dt: f32, sec: f32) -> f32 {
    let target = if on { 1.0 } else { 0.0 };
    if !current.is_finite() || !dt.is_finite() || !sec.is_finite() || sec <= 0.0 {
        return target;
    }
    let step = if dt > 0.0 { dt / sec } else { 0.0 };
    let next = if on { current + step } else { current - step };
    if next <= 0.0 {
        0.0
    } else if next >= 1.0 {
        1.0
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloy_routing_and_badges() {
        assert_eq!(alloy_ui_state(true, true, true, true, false), ALLOY_STATE_ACTIVE);
        assert_eq!(alloy_ui_state(true, false, true, true, false), ALLOY_STATE_PENDING_OFF);
        assert_eq!(alloy_ui_state(true, true, false, false, false), ALLOY_STATE_PENDING_ON);
        assert_eq!(alloy_ui_state(true, false, false, false, false), ALLOY_STATE_OFF);
        assert_eq!(alloy_ui_state(true, true, true, false, true), ALLOY_STATE_INCAPABLE);
        assert_eq!(alloy_ui_state(false, false, false, true, false), ALLOY_STATE_ACTIVE);
        assert!(alloy_disabled_for_rows(true, false, ALLOY_STATE_PENDING_OFF));
        assert!(alloy_disabled_for_rows(true, true, ALLOY_STATE_INCAPABLE));
        assert!(!alloy_disabled_for_rows(true, true, ALLOY_STATE_PENDING_ON));
        assert!(!alloy_disabled_for_rows(false, false, ALLOY_STATE_OFF));
        assert!(alloy_banner_clickable(ALLOY_STATE_PENDING_OFF));
        assert!(alloy_banner_clickable(ALLOY_STATE_OFF));
        assert!(!alloy_banner_clickable(ALLOY_STATE_PENDING_ON));
        assert!(!alloy_banner_clickable(ALLOY_STATE_INCAPABLE));
        assert_eq!(alloy_row_badge(ALLOY_DEP_REQUIRED, false), ALLOY_DEP_REQUIRED);
        assert_eq!(alloy_row_badge(ALLOY_DEP_REQUIRED, true), ALLOY_DEP_NONE);
        assert_eq!(alloy_row_badge(ALLOY_DEP_PARTIAL, true), ALLOY_DEP_PARTIAL);
        assert_eq!(clamp_sub_index(5, 3), 2);
        assert_eq!(clamp_sub_index(-1, 3), 0);
        assert_eq!(clamp_sub_index(0, 0), -1);
        assert_eq!(resolve_show_sub(2, 1, 4), 2);
        assert_eq!(resolve_show_sub(-1, 1, 4), 1);
        assert_eq!(resolve_show_sub(-1, -1, 4), 0);
        assert_eq!(resolve_show_sub(0, 0, 0), -1);
        assert_eq!(cat_hit_index_scaled(170, 8, 30, 6, true, 5, 25), -1); // in divider gap [158, 183)
        assert_eq!(cat_hit_index_scaled(185, 8, 30, 6, true, 5, 25), 5);
    }

    #[test]
    fn search_fuzzy_and_tokens() {
        assert!(ascii_contains_icase(b"Shadow Cascades", b"casc"));
        assert!(!ascii_contains_icase(b"Shadow", b"shadows"));
        let exact = fuzzy_match_score(b"bloom", b"bloom");
        let prefix = fuzzy_match_score(b"bloom", b"bloom glow");
        let substr = fuzzy_match_score(b"glow", b"bloom glow");
        let subseq = fuzzy_match_score(b"bgw", b"bloom glow");
        let miss = fuzzy_match_score(b"xyz", b"bloom glow");
        assert!(exact > prefix && prefix > substr && substr > subseq && subseq > 0 && miss == 0);
        assert!(exact <= MAX_SEARCH_SCORE);

        let blob = b"Bloom glow\x1falloy.bloom\x1fGraphics\x1fPost-processing";
        assert!(query_matches_fields_blob(b"bloom post", blob));
        assert!(query_matches_fields_blob(b"  ALLOY  GLOW  ", blob));
        assert!(!query_matches_fields_blob(b"bloom audio", blob));
        assert_eq!(first_matching_index(&[0, 0, 3, 1]), 2);
        assert_eq!(first_matching_index(&[0, 0, 0]), -1);
    }

    #[test]
    fn greying_showif_and_reset_dot() {
        // Enforced master is greyed; non-enforced master is not.
        assert!(row_is_greyed(KIND_TOGGLE, ROW_KNOB, true, true, false, true, ALLOY_DEP_NONE, false, true, true));
        assert!(!row_is_greyed(KIND_TOGGLE, ROW_KNOB, true, true, true, false, ALLOY_DEP_NONE, false, true, true));
        // Link stays live when slot is off, but greys when Alloy-required and Alloy disabled.
        assert!(!row_is_greyed(KIND_LINK, ROW_KNOB, true, false, false, false, ALLOY_DEP_NONE, false, true, true));
        assert!(row_is_greyed(KIND_LINK, ROW_KNOB, true, false, false, false, ALLOY_DEP_REQUIRED, true, true, false));
        // Off-default dot cannot reset when greyed or at default.
        assert!(can_reset_dot(ROW_KNOB, true, false, false));
        assert!(!can_reset_dot(ROW_KNOB, true, true, false));
        assert!(!can_reset_dot(ROW_KNOB, true, false, true));
        assert!(is_window_active(true, 150, 100, 100));
        assert!(!is_window_active(true, 200, 100, 100));
        let mut out = [0u8; 4];
        assert_eq!(build_show_sig(&[0, 1, 2, 0], &mut out), 2);
        assert_eq!(&out[..2], b"01");
        assert!(strips_stale(&[1, 0], &[0, 0]));
        assert!(!strips_stale(&[1, 0], &[0, 1]));
    }

    #[test]
    fn tapered_slider_spreads_the_low_end() {
        // the square by hand over 0..0.9: a tenth of the track is 0.009, half is 0.225, and both ends stay put
        for (norm, want) in [(0.0, 0.0), (0.1, 0.009), (0.5, 0.225), (1.0, 0.9)] {
            let v = slider_snap_f32(norm, 0.0, 0.9, 0.001, true);
            assert_eq!(v, want);
            assert!((slider_norm_f32(v, 0.0, 0.9, true) - norm).abs() < 1e-3);
        }
        // the grip rests where the value was picked, for every step of the range
        for k in 0..=900 {
            let v = k as f32 / 1000.0;
            assert_eq!(slider_snap_f32(slider_norm_f32(v, 0.0, 0.9, true), 0.0, 0.9, 0.001, true), v);
        }
        assert_eq!(slider_norm_f32(0.225, 0.0, 0.9, false), 0.25);
        assert_eq!(slider_norm_f32(5.0, 1.0, 1.0, true), 0.0);
    }

    #[test]
    fn slider_steps_are_the_nearest_float_to_their_decimal() {
        for k in 0..=1000 {
            assert_eq!(slider_snap_f32(k as f32 / 1000.0, 0.0, 1.0, 0.001, false), k as f32 / 1000.0);
        }
        // a step that is no whole fraction, and one above 1, keep the plain multiple
        assert_eq!(slider_snap_f32(0.5, 0.0, 3.0, 0.75, false), 1.5);
        assert_eq!(slider_snap_f32(0.5, 0.0, 400.0, 10.0, false), 200.0);
        assert_eq!(slider_snap_f32(0.3, 0.0, 1.0, 0.0, false), 0.3);
    }

    #[test]
    fn slider_rgba_and_edit_cursor() {
        let rgba = 0x1122_3344u32;
        assert_eq!(unpack_rgba_channel(rgba, 0), 0x11);
        assert_eq!(unpack_rgba_channel(rgba, 3), 0x44);
        let packed = pack_rgba_channel(rgba, 1, 0xAA);
        assert_eq!(packed, 0x11AA_3344);
        assert_eq!(pack_rgba_channel(rgba, 2, 999), 0x1122_FF44);
        assert_eq!(pack_rgba_channel(rgba, 2, -5), 0x1122_0044);

        assert_eq!(slider_norm_permille(50, 0, 100), 500);
        assert_eq!(slider_from_permille(500, 0, 400, 10), 200);
        assert_eq!(slider_step_i32(17, 0, 100, 10), 20);

        let st = edit_begin(5, EDIT_MAX_LEN);
        let st = edit_select_all(st);
        let plan = edit_insert_plan(st, 3);
        assert_eq!(plan.splice_start, 0);
        assert_eq!(plan.splice_del_len, 5);
        assert_eq!(plan.insert_len, 3);
        assert_eq!(plan.next.len, 3);
        assert_eq!(plan.next.caret, 3);

        // A value already longer than the limit keeps its whole length: the caret reaches its end, select-all takes
        // all of it, and only typing more is refused until it is short enough again.
        let long = edit_begin(EDIT_MAX_LEN + 60, EDIT_MAX_LEN);
        assert_eq!((long.len, long.caret), (EDIT_MAX_LEN + 60, EDIT_MAX_LEN + 60));
        assert_eq!(edit_insert_plan(long, 5).insert_len, 0);
        assert_eq!(edit_insert_plan(long, 5).next.len, EDIT_MAX_LEN + 60);
        let all = edit_select_all(long);
        assert_eq!(edit_selection_range(all), (0, EDIT_MAX_LEN + 60));
        assert_eq!(edit_insert_plan(all, 5).next.len, 5);

        // Escape priority: edit -> cancel, search -> clear, idle -> close.
        assert_eq!(
            edit_key_dispatch(true, false, true, false, true, false, false, false, false, KEY_ESCAPE, 0),
            EDIT_ACT_CANCEL_EDIT_OR_DROP
        );
        assert_eq!(
            edit_key_dispatch(true, false, true, false, false, false, false, true, false, KEY_ESCAPE, 0),
            EDIT_ACT_CLEAR_SEARCH
        );
        assert_eq!(
            edit_key_dispatch(true, false, true, false, false, false, false, false, false, KEY_ESCAPE, 0),
            EDIT_ACT_CLOSE_PANEL
        );
    }

    #[test]
    fn key_capture_state_machine() {
        let idle = KeyCaptureState::default();
        // Idle ignores mouse thumb buttons.
        assert_eq!(key_capture_on_mouse_button(idle, -4, 0).outcome, KEY_OUT_IGNORED);
        // Listening without chords: thumb button accepted, right click ignored.
        let st = key_capture_begin(false, false);
        assert_eq!(key_capture_on_mouse_button(st, -4, 0).outcome, KEY_OUT_BIND_BARE);
        assert_eq!(key_capture_on_mouse_button(st, -3, 0).outcome, KEY_OUT_IGNORED);
        // Confirm with no warning does nothing.
        let (_, committed) = key_capture_confirm(st);
        assert!(!committed);
        // Clash warning -> Enter confirms pending -> confirm commits.
        let (warned, act) = key_capture_on_choose(st, true);
        assert_eq!(act, CHOOSE_WARN);
        assert_eq!(warned.phase, KEY_PHASE_WARNING);
        assert_eq!(key_capture_on_key(warned, KEY_RETURN, 0).outcome, KEY_OUT_CONFIRM_PENDING);
        let (done, committed2) = key_capture_confirm(warned);
        assert!(committed2 && done.phase == KEY_PHASE_IDLE);
        // Chord mode: hold Shift, then poll with mods released -> commits bare Left Shift.
        let ch = key_capture_begin(true, false);
        let hold = key_capture_on_key(ch, (FIRST_MODIFIER + 1) as u32, MOD_SHIFT);
        assert_eq!(hold.outcome, KEY_OUT_HOLD_MOD);
        assert_eq!(hold.next.held_mod_mask, MOD_SHIFT);
        let (after_poll, bare) = key_capture_poll_held_modifier(hold.next, 0);
        assert_eq!(bare, FIRST_MODIFIER + 1);
        assert_eq!(after_poll.held_mod_mask, 0);
    }

    #[test]
    fn anim_accordion_and_scroll() {
        assert_eq!(ease_out_cubic_permille(0), 0);
        assert_eq!(ease_out_cubic_permille(1000), 1000);
        assert!(ease_out_cubic_permille(500) > 500);
        assert_eq!(content_alpha_permille(0), 350);
        assert_eq!(content_alpha_permille(1000), 1000);
        assert_eq!(accordion_visible_rows(false, 5), 1);
        assert_eq!(accordion_visible_rows(true, 5), 6);
        assert_eq!(clamp_scroll_units(500, 300, 400), 0);
        assert_eq!(clamp_scroll_units(500, 800, 400), 400);
        assert_eq!(row_hit_index(&[10, 40, 80], &[30, 40, 20], 55), 1);
        assert_eq!(row_hit_index(&[10, 40, 80], &[30, 40, 20], 5), -1);
    }

    #[test]
    fn peek_starts_only_on_the_bound_key_with_nothing_typing() {
        let space = 0x20;
        assert!(peek_starts(true, true, false, false, false, 0x20, space, true));
        assert!(!peek_starts(true, true, false, true, false, 0x20, space, true), "a field edit types the key");
        assert!(!peek_starts(true, true, true, false, false, 0x20, space, true), "a folded panel takes no keys");
        assert!(!peek_starts(true, false, false, false, false, 0x20, space, true), "a hidden panel takes no keys");
        assert!(!peek_starts(false, true, false, false, false, 0x20, space, true));
        assert!(!peek_starts(true, true, false, false, true, 0x20, space, true), "a repeat starts nothing new");
        assert!(!peek_starts(true, true, false, false, false, 0, space, true), "unbound never peeks");
        assert!(!peek_starts(true, true, false, false, false, 0x20, 0x61, true));
        assert!(!peek_starts(true, true, false, false, false, 0x20, space, false), "wrong modifiers");
    }

    #[test]
    fn peek_eats_only_its_own_key_while_it_holds() {
        let space = 0x20_u32;
        assert!(peek_eats(true, true, 0x20, space), "a repeat of the held key stays with the peek");
        assert!(!peek_eats(true, true, 0x20, 0x77), "any other key reaches the game");
        assert!(!peek_eats(false, true, 0x20, space), "no peek, nothing eaten");
        assert!(!peek_eats(true, false, 0x20, space), "a closed panel eats nothing");
        assert!(!peek_eats(true, true, 0, 0), "unbound eats nothing");
    }

    #[test]
    fn peek_holds_only_while_the_key_is_down() {
        assert!(peek_holds(true, true, true, false, true));
        assert!(!peek_holds(true, true, true, false, false), "release ends it");
        assert!(!peek_holds(true, false, true, false, true), "close ends it");
        assert!(!peek_holds(true, true, false, false, true), "leaving the surface ends it");
        assert!(!peek_holds(true, true, true, true, true), "folding ends it");
        assert!(!peek_holds(false, true, true, false, true), "no peek, nothing to hold");
    }

    #[test]
    fn see_through_ramps_and_snaps() {
        assert_eq!(see_through_step(0.0, true, 0.0625, 0.125), 0.5);
        assert_eq!(see_through_step(0.5, true, 0.0625, 0.125), 1.0);
        assert_eq!(see_through_step(1.0, true, 0.0625, 0.125), 1.0);
        assert_eq!(see_through_step(1.0, false, 0.03125, 0.125), 0.75);
        assert_eq!(see_through_step(0.25, false, 0.0625, 0.125), 0.0);
        assert_eq!(see_through_step(0.0, true, 0.016, 0.0), 1.0, "motion off snaps in");
        assert_eq!(see_through_step(1.0, false, 0.016, 0.0), 0.0, "motion off snaps out");
        assert_eq!(see_through_step(f32::NAN, true, 0.016, 0.12), 1.0);
        assert_eq!(see_through_step(0.4, true, 0.0, 0.12), 0.4, "no time, no change");
    }
}
