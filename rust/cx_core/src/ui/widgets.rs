//! Verus-verified pure-Rust cores for interactive CX UI widgets (`managed/Ui/`):
//! - `TextInput` & `MultilineTextInput` (UTF-16 caret/selection bounds, surrogate-safe char/word motion,
//!   normalization, truncation, key classification, line-break/column mapping, undo bounds)
//! - `SelectableText` (selection range normalization/clamping, row edge hit-test)
//! - `CascadeMenu` & `ContextMenu` (viewport-clamped placement with left/up flip, submenu stack depth,
//!   hover/dwell state machine, row hit-test, drop-target gating, keyboard wrap/route)
//! - `Dropdown` (open/closed state, visible-row window, popup flip/shrink placement, selected/choice
//!   index validity, search filter rules)
//! - `Tooltip` (multi-line box sizing, viewport clamping, hover dwell + fade-in/fade-out monotonicity & alpha bounds)
//! - `ScrollColumn` (max-scroll, proportional thumb size & track bounds, wheel/drag/page clamping, smooth glide,
//!   grip-inset tracks, bottom-anchored offsets, hold-on-no-travel drag, jump-to-pointer)

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ============================================================================
// Shared constants
// ============================================================================

/// SDL keycodes shared by text inputs and menus.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_BACKSPACE: u32 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_RETURN: u32 = 0x0D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_ESCAPE: u32 = 0x1B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DELETE: u32 = 0x7F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_HOME: u32 = 0x4000_004A;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PAGE_UP: u32 = 0x4000_004B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_END: u32 = 0x4000_004D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PAGE_DOWN: u32 = 0x4000_004E;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_RIGHT: u32 = 0x4000_004F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_LEFT: u32 = 0x4000_0050;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DOWN: u32 = 0x4000_0051;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_UP: u32 = 0x4000_0052;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_KP_ENTER: u32 = 0x4000_0058;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_A: u32 = b'a' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_C: u32 = b'c' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_V: u32 = b'v' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_X: u32 = b'x' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_Y: u32 = b'y' as u32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_Z: u32 = b'z' as u32;

/// SDL modifier bitmasks (`SdlKeymod`).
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

/// Text-input key action codes returned by [`text_key_classify`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_SELECT_ALL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_COPY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_CUT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_PASTE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_UNDO: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_REDO: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_NEWLINE: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_BACKSPACE: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_DELETE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_LEFT: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_RIGHT: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_UP: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_DOWN: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_PAGE_UP: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_PAGE_DOWN: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_HOME: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ACT_END: u8 = 17;

/// Cascade menu limits (`CascadeMenu.MaxVisible`, `CascadeMenu.MaxDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_MAX_VISIBLE: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_MAX_DEPTH: usize = 8;

/// Context-menu action kind codes mirroring `CascadeActionKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_ACTIVATE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_REQUEST_CHILDREN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_CONTEXT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_CLOSE_ALL: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CASCADE_KIND_DROP: u8 = 5;

/// Dropdown limits (`Dropdown.MaxVisible`, search filter max length).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DROPDOWN_MAX_VISIBLE: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DROPDOWN_FILTER_MAX: usize = 32;

/// Tooltip permille ceiling (`1000 == 1.0`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TOOLTIP_ALPHA_SCALE: i32 = 1000;

/// Multiline editor undo history ceiling (`MultilineTextInput.UndoCap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTILINE_UNDO_CAP: usize = 64;

/// Maximum coordinate bound for Verus integer layout proofs (`1 << 20` px).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LAYOUT_PX: i32 = 1_048_576;

// ============================================================================
// C-ABI state structs
// ============================================================================

/// Text input caret, selection anchor, and horizontal scroll indices.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextCaretState {
    pub caret: usize,
    pub anchor: usize,
    pub scroll: usize,
}

/// Cascade submenu hover-dwell state machine.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CascadeDwellState {
    pub level: i32,
    pub row: i32,
    pub since_ms: i64,
    pub done: u8,
    pub _pad: [u8; 7],
}

impl Default for CascadeDwellState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Dropdown logical state mirror.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DropdownState {
    pub open: u8,
    pub searching: u8,
    pub _pad: [u8; 2],
    pub selected: i32,
    pub hover: i32,
    pub shown: i32,
    pub total: i32,
}

/// Tooltip fade/dwell timing state mirror (float alpha for runtime FFI).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TooltipState {
    pub since: i64,
    pub left_at: i64,
    pub left_alpha: f32,
    pub hovering: u8,
    pub shown_at_tick: u8,
    pub _pad: [u8; 2],
}

/// ScrollColumn geometry and scroll state mirror.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ScrollColumnState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub content_h: f32,
    pub offset: f32,
    pub residual: f32,
    pub grab_y: f32,
    pub grab_off: f32,
    pub drag: u8,
    pub smooth: u8,
    pub native: u8,
    pub _pad: u8,
}

/// Output rect `(x, y, w, h)` for C ABI placement calls.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct UiRectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// One word-wrapped row in `MultilineTextInput`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WrapRow {
    pub start: i32,
    pub end: i32,
    pub hard_break: u8,
    pub _pad: [u8; 3],
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTextCaretState(TextCaretState);

    #[verifier::external_type_specification]
    pub struct ExCascadeDwellState(CascadeDwellState);

    #[verifier::external_type_specification]
    pub struct ExDropdownState(DropdownState);

    #[verifier::external_type_specification]
    pub struct ExWrapRow(WrapRow);

    pub open spec fn is_high_surrogate_spec(c: u16) -> bool {
        0xD800u16 <= c && c <= 0xDBFFu16
    }

    pub open spec fn is_low_surrogate_spec(c: u16) -> bool {
        0xDC00u16 <= c && c <= 0xDFFFu16
    }

    pub open spec fn is_ws_u16_spec(c: u16) -> bool {
        (0x0009u16 <= c && c <= 0x000Du16)
            || c == 0x0020u16
            || c == 0x0085u16
            || c == 0x00A0u16
            || c == 0x1680u16
            || (0x2000u16 <= c && c <= 0x200Au16)
            || c == 0x2028u16
            || c == 0x2029u16
            || c == 0x202Fu16
            || c == 0x205Fu16
            || c == 0x3000u16
    }

    pub open spec fn caret_state_wf(st: TextCaretState, len: usize) -> bool {
        st.caret <= len && st.anchor <= len && st.scroll <= len
    }

    pub open spec fn scroll_max_spec(content: int, view: int) -> int {
        if content > view { content - view } else { 0 }
    }

    /// A scroll offset read from the other end of the content: `max_scroll - off`. Its own inverse, so an offset
    /// anchored to the content bottom (chat's px up from the newest line) and one from the top convert both ways.
    pub open spec fn scroll_flip_spec(off: int, max_scroll: int) -> int {
        max_scroll - off
    }

    pub open spec fn clamp_axis_spec(pos: int, size: int, viewport: int) -> int {
        let hi = if viewport > size { viewport - size } else { 0 };
        if pos < 0 { 0 } else if pos > hi { hi } else { pos }
    }

    pub open spec fn tooltip_alpha_spec(
        hovering: bool,
        now: int,
        since: int,
        delay: int,
        fade_in: int,
        left_at: int,
        left_alpha_milli: int,
        fade_out: int,
    ) -> int {
        if hovering {
            let t = now - since - delay;
            if t < 0 {
                0
            } else if fade_in <= 0 {
                TOOLTIP_ALPHA_SCALE as int
            } else if t >= fade_in {
                TOOLTIP_ALPHA_SCALE as int
            } else {
                (t * (TOOLTIP_ALPHA_SCALE as int)) / fade_in
            }
        } else if left_alpha_milli <= 0 || fade_out <= 0 {
            0
        } else {
            let dt = now - left_at;
            if dt >= fade_out {
                0
            } else {
                (left_alpha_milli * (fade_out - dt)) / fade_out
            }
        }
    }
}

// ============================================================================
// 1. TextInput / MultilineTextInput / SelectableText (Verus-verified)
// ============================================================================

/// True iff `c` is a UTF-16 high surrogate (`0xD800..=0xDBFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == is_high_surrogate_spec(c),
))]
pub const fn is_high_surrogate_u16(c: u16) -> bool {
    c >= 0xD800 && c <= 0xDBFF
}

/// True iff `c` is a UTF-16 low surrogate (`0xDC00..=0xDFFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == is_low_surrogate_spec(c),
))]
pub const fn is_low_surrogate_u16(c: u16) -> bool {
    c >= 0xDC00 && c <= 0xDFFF
}

/// Exact BMP match for .NET `char.IsWhiteSpace(char)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == is_ws_u16_spec(c),
))]
pub const fn is_ws_u16(c: u16) -> bool {
    (c >= 0x0009 && c <= 0x000D)
        || c == 0x0020
        || c == 0x0085
        || c == 0x00A0
        || c == 0x1680
        || (c >= 0x2000 && c <= 0x200A)
        || c == 0x2028
        || c == 0x2029
        || c == 0x202F
        || c == 0x205F
        || c == 0x3000
}

/// Clamp caret, anchor, and scroll into `0..=len`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        caret_state_wf(r, len),
        r.caret <= len,
        r.anchor <= len,
        r.scroll <= r.caret,
))]
pub const fn clamp_caret_state(caret: usize, anchor: usize, scroll: usize, len: usize) -> TextCaretState {
    let c = if caret > len { len } else { caret };
    let a = if anchor > len { len } else { anchor };
    let s = if scroll > c { c } else { scroll };
    TextCaretState {
        caret: c,
        anchor: a,
        scroll: s,
    }
}

/// Normalized selection bounds `(lo, hi)` clamped into `0..=len`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1,
        r.1 <= len,
        (anchor <= len && caret <= len && anchor == caret) ==> r.0 == r.1,
))]
pub const fn sel_bounds(anchor: usize, caret: usize, len: usize) -> (usize, usize) {
    let a = if anchor > len { len } else { anchor };
    let c = if caret > len { len } else { caret };
    if a <= c { (a, c) } else { (c, a) }
}

/// Delete selection range `[lo, hi)` from a buffer of length `len`; returns `(new_len, new_caret)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi,
        hi <= len,
    ensures
        r.0 == len - (hi - lo),
        r.1 == lo,
        r.1 <= r.0,
))]
pub const fn apply_delete_bounds(len: usize, lo: usize, hi: usize) -> (usize, usize) {
    (len - (hi - lo), lo)
}

/// Insert `ins` UTF-16 code units at `caret` into a buffer of length `len` capped at `max_len`.
/// Returns `(new_len, new_caret)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        caret <= len,
        len <= max_len,
        ins <= max_len - len,
    ensures
        r.0 == len + ins,
        r.0 <= max_len,
        r.1 == caret + ins,
        r.1 <= r.0,
))]
pub const fn apply_insert_bounds(
    len: usize,
    caret: usize,
    ins: usize,
    max_len: usize,
) -> (usize, usize) {
    let _ = max_len;
    (len + ins, caret + ins)
}

/// Step one UTF-16 scalar backward from `i`, skipping a surrogate pair as one unit.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i <= buf@.len(),
    ensures
        r <= i,
        r <= buf@.len(),
        i == 0 ==> r == 0,
        i > 0 ==> r < i,
        i - r <= 2,
        (i >= 2 && is_low_surrogate_spec(buf@[(i - 1) as int]) && is_high_surrogate_spec(buf@[(i - 2) as int])) ==> r == i - 2,
        (i > 0 && !(i >= 2 && is_low_surrogate_spec(buf@[(i - 1) as int]) && is_high_surrogate_spec(buf@[(i - 2) as int]))) ==> r == i - 1,
))]
pub fn prev_char_u16(buf: &[u16], i: usize) -> usize {
    if i == 0 {
        return 0;
    }
    let mut p = i - 1;
    if p > 0 && is_low_surrogate_u16(buf[p]) && is_high_surrogate_u16(buf[p - 1]) {
        p -= 1;
    }
    p
}

/// Step one UTF-16 scalar forward from `i`, skipping a surrogate pair as one unit.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i <= buf@.len(),
    ensures
        i <= r,
        r <= buf@.len(),
        i == buf@.len() ==> r == buf@.len(),
        i < buf@.len() ==> r > i,
        r - i <= 2,
        (i + 1 < buf@.len() && is_high_surrogate_spec(buf@[i as int]) && is_low_surrogate_spec(buf@[(i + 1) as int])) ==> r == i + 2,
        (i < buf@.len() && !(i + 1 < buf@.len() && is_high_surrogate_spec(buf@[i as int]) && is_low_surrogate_spec(buf@[(i + 1) as int]))) ==> r == i + 1,
))]
pub fn next_char_u16(buf: &[u16], i: usize) -> usize {
    let n = buf.len();
    if i >= n {
        return n;
    }
    let mut p = i + 1;
    if p < n && is_high_surrogate_u16(buf[i]) && is_low_surrogate_u16(buf[p]) {
        p += 1;
    }
    p
}

/// Jump left across trailing whitespace then one non-whitespace word.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= buf@.len(),
    ensures
        r <= pos,
        r <= buf@.len(),
))]
pub fn word_left_u16(buf: &[u16], pos: usize) -> usize {
    let mut p = pos;
    while p > 0 && is_ws_u16(buf[p - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([p <= pos, pos <= buf@.len()]);
            verus_builtin::decreases(p);
        });
        p -= 1;
    }
    while p > 0 && !is_ws_u16(buf[p - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([p <= pos, pos <= buf@.len()]);
            verus_builtin::decreases(p);
        });
        p -= 1;
    }
    p
}

/// Jump right across leading whitespace then one non-whitespace word.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= buf@.len(),
    ensures
        pos <= r,
        r <= buf@.len(),
))]
pub fn word_right_u16(buf: &[u16], pos: usize) -> usize {
    let n = buf.len();
    let mut p = pos;
    while p < n && is_ws_u16(buf[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pos <= p, p <= n, n == buf@.len()]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    while p < n && !is_ws_u16(buf[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pos <= p, p <= n, n == buf@.len()]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    p
}

/// Truncate `buf` to at most `room` UTF-16 code units without splitting a trailing high surrogate.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= buf@.len(),
        r <= room,
        (buf@.len() <= room) ==> r == buf@.len(),
        (buf@.len() > room && room > 0 && is_high_surrogate_spec(buf@[(room - 1) as int])) ==> r == room - 1,
        (buf@.len() > room && !(room > 0 && is_high_surrogate_spec(buf@[(room - 1) as int]))) ==> r == room,
))]
pub fn truncate_u16_fit(buf: &[u16], room: usize) -> usize {
    if buf.len() <= room {
        return buf.len();
    }
    let mut n = room;
    if n > 0 && is_high_surrogate_u16(buf[n - 1]) {
        n -= 1;
    }
    n
}

/// Paragraph boundaries `[start, end]` around `idx` delimited by `'\n'` (triple-click select).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        idx <= buf@.len(),
    ensures
        r.0 <= idx,
        idx <= r.1,
        r.1 <= buf@.len(),
        forall|k: int| r.0 <= k < idx ==> buf@[k] != ('\n' as u16),
        forall|k: int| idx <= k < r.1 ==> buf@[k] != ('\n' as u16),
))]
pub fn paragraph_bounds_u16(buf: &[u16], idx: usize) -> (usize, usize) {
    let n = buf.len();
    let nl = '\n' as u16;
    let mut start = idx;
    while start > 0 && buf[start - 1] != nl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= idx,
                idx <= n,
                n == buf@.len(),
                forall|k: int| start <= k < idx ==> buf@[k] != nl,
            ]);
            verus_builtin::decreases(start);
        });
        start -= 1;
    }
    let mut end = idx;
    while end < n && buf[end] != nl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= end,
                end <= n,
                n == buf@.len(),
                forall|k: int| idx <= k < end ==> buf@[k] != nl,
            ]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    (start, end)
}

/// Double-click word/whitespace span `[a, z)` around `idx` without crossing `'\n'`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1,
        r.1 <= buf@.len(),
        buf@.len() == 0 ==> (r.0 == 0 && r.1 == 0),
))]
pub fn select_word_at_u16(buf: &[u16], idx: usize) -> (usize, usize) {
    let n = buf.len();
    if n == 0 {
        return (0, 0);
    }
    let p = if idx >= n { n - 1 } else { idx };
    let ws = is_ws_u16(buf[p]);
    let nl = '\n' as u16;
    let mut a = p;
    while a > 0 && is_ws_u16(buf[a - 1]) == ws && buf[a - 1] != nl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([a <= p, p < n, n == buf@.len()]);
            verus_builtin::decreases(a);
        });
        a -= 1;
    }
    let mut z = p;
    while z < n && is_ws_u16(buf[z]) == ws && buf[z] != nl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([p <= z, z <= n, n == buf@.len()]);
            verus_builtin::decreases(n - z);
        });
        z += 1;
    }
    (a, z)
}

/// Find the wrapped row index containing `caret`, preferring the following soft-wrapped row
/// when `caret` sits at a soft break (`!hard_break && starts[r + 1] == caret`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        starts@.len() > 0,
        starts@.len() == ends@.len(),
        starts@.len() == hard_breaks@.len(),
        starts@.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        (r as usize) < starts@.len(),
))]
pub fn find_caret_row(starts: &[i32], ends: &[i32], hard_breaks: &[u8], caret: i32) -> i32 {
    let n = starts.len();
    let mut r: usize = 0;
    while r < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                r <= n,
                n == starts@.len(),
                n == ends@.len(),
                n == hard_breaks@.len(),
                n > 0,
                n <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - r);
        });
        if caret >= starts[r] && caret <= ends[r] {
            if caret == ends[r]
                && hard_breaks[r] == 0
                && r + 1 < n
                && starts[r + 1] == caret
            {
                r += 1;
                continue;
            }
            return r as i32;
        }
        r += 1;
    }
    (n - 1) as i32
}

/// Find the wrapped row index containing `caret` directly over a slice of [`WrapRow`] structs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rows@.len() > 0,
        rows@.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        (r as usize) < rows@.len(),
))]
pub fn find_caret_row_entries(rows: &[WrapRow], caret: i32) -> i32 {
    let n = rows.len();
    let mut r: usize = 0;
    while r < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                r <= n,
                n == rows@.len(),
                n > 0,
                n <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - r);
        });
        let row = rows[r];
        if caret >= row.start && caret <= row.end {
            if caret == row.end
                && row.hard_break == 0
                && r + 1 < n
                && rows[r + 1].start == caret
            {
                r += 1;
                continue;
            }
            return r as i32;
        }
        r += 1;
    }
    (n - 1) as i32
}

/// Clamp vertical row movement `cur + delta` into `0..row_count`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        row_count > 0,
        0 <= cur < row_count,
        -MAX_LAYOUT_PX <= delta <= MAX_LAYOUT_PX,
        row_count <= MAX_LAYOUT_PX,
    ensures
        0 <= r < row_count,
        (cur + delta < 0) ==> r == 0,
        (cur + delta >= row_count) ==> r == row_count - 1,
        (0 <= cur + delta < row_count) ==> r == cur + delta,
))]
pub const fn clamp_vertical_row(cur: i32, delta: i32, row_count: i32) -> i32 {
    let dst = cur + delta;
    if dst < 0 {
        0
    } else if dst >= row_count {
        row_count - 1
    } else {
        dst
    }
}

/// Clamp caret column offset within a wrapped row `[row_start, row_end]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= row_start,
        row_start <= row_end,
        row_end <= MAX_LAYOUT_PX,
        0 <= caret <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= row_end - row_start,
))]
pub const fn clamp_col_in_row(caret: i32, row_start: i32, row_end: i32) -> i32 {
    let span = row_end - row_start;
    let diff = caret - row_start;
    if diff < 0 {
        0
    } else if diff > span {
        span
    } else {
        diff
    }
}

/// Resulting undo stack depth after pushing one snapshot onto a stack capped at `cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cap > 0,
        count <= cap,
    ensures
        1 <= r <= cap,
        count < cap ==> r == count + 1,
        count == cap ==> r == cap,
))]
pub const fn undo_push_len(count: usize, cap: usize) -> usize {
    if count >= cap { cap } else { count + 1 }
}

/// Classify a text-editing key press for single-line (`multiline == false`) or multiline editors.
/// AltGr (`LCtrl && RAlt`) suppresses both `ctrl` and `alt` so European symbols pass through.
/// In multiline mode, `Ctrl+Enter` returns `TEXT_ACT_NONE` so the owning dialog can submit.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= TEXT_ACT_END,
        (!multiline && (sdl_key == KEY_UP || sdl_key == KEY_DOWN || sdl_key == KEY_PAGE_UP || sdl_key == KEY_PAGE_DOWN || sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER)) ==> r == TEXT_ACT_NONE,
        (multiline && ((sdl_mods & MOD_CTRL) != 0) && !(((sdl_mods & MOD_LCTRL) != 0) && ((sdl_mods & MOD_RALT) != 0)) && ((sdl_mods & MOD_LALT) == 0) && (sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER)) ==> r == TEXT_ACT_NONE,
))]
pub const fn text_key_classify(sdl_key: u32, sdl_mods: i32, multiline: bool) -> u8 {
    let alt_gr = (sdl_mods & MOD_LCTRL) != 0 && (sdl_mods & MOD_RALT) != 0;
    let ctrl = (sdl_mods & MOD_CTRL) != 0 && !alt_gr;
    let shift = (sdl_mods & MOD_SHIFT) != 0;
    let alt = (sdl_mods & MOD_LALT) != 0 && !alt_gr;

    if ctrl && !alt {
        if sdl_key == KEY_A {
            return TEXT_ACT_SELECT_ALL;
        }
        if sdl_key == KEY_C {
            return TEXT_ACT_COPY;
        }
        if sdl_key == KEY_X {
            return TEXT_ACT_CUT;
        }
        if sdl_key == KEY_V {
            return TEXT_ACT_PASTE;
        }
        if multiline {
            if sdl_key == KEY_Z && !shift {
                return TEXT_ACT_UNDO;
            }
            if sdl_key == KEY_Y || (sdl_key == KEY_Z && shift) {
                return TEXT_ACT_REDO;
            }
            if sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER {
                return TEXT_ACT_NONE;
            }
        }
    }

    if multiline && (sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER) {
        return TEXT_ACT_NEWLINE;
    }
    if sdl_key == KEY_BACKSPACE {
        return TEXT_ACT_BACKSPACE;
    }
    if sdl_key == KEY_DELETE {
        return TEXT_ACT_DELETE;
    }
    if sdl_key == KEY_LEFT {
        return TEXT_ACT_LEFT;
    }
    if sdl_key == KEY_RIGHT {
        return TEXT_ACT_RIGHT;
    }
    if multiline && sdl_key == KEY_UP {
        return TEXT_ACT_UP;
    }
    if multiline && sdl_key == KEY_DOWN {
        return TEXT_ACT_DOWN;
    }
    if multiline && sdl_key == KEY_PAGE_UP {
        return TEXT_ACT_PAGE_UP;
    }
    if multiline && sdl_key == KEY_PAGE_DOWN {
        return TEXT_ACT_PAGE_DOWN;
    }
    if sdl_key == KEY_HOME {
        return TEXT_ACT_HOME;
    }
    if sdl_key == KEY_END {
        return TEXT_ACT_END;
    }
    TEXT_ACT_NONE
}

/// Active check for `SelectableText` (`Anchor >= 0 && Cursor >= 0 && Anchor != Cursor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (anchor >= 0 && cursor >= 0 && anchor != cursor),
))]
pub const fn sel_is_active(anchor: i32, cursor: i32) -> bool {
    anchor >= 0 && cursor >= 0 && anchor != cursor
}

/// Normalized, clamped rune range `(active, lo, hi)` for `SelectableText.Range`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rune_count >= 0,
    ensures
        0 <= r.1 <= r.2 <= rune_count,
        r.0 ==> r.1 < r.2,
        !r.0 ==> (r.1 == 0 && r.2 == 0),
))]
pub const fn sel_normalized_range(anchor: i32, cursor: i32, rune_count: i32) -> (bool, i32, i32) {
    if !sel_is_active(anchor, cursor) {
        return (false, 0, 0);
    }
    let raw_lo = if anchor < cursor { anchor } else { cursor };
    let raw_hi = if anchor > cursor { anchor } else { cursor };
    let lo = if raw_lo < 0 {
        0
    } else if raw_lo > rune_count {
        rune_count
    } else {
        raw_lo
    };
    let hi = if raw_hi < 0 {
        0
    } else if raw_hi > rune_count {
        rune_count
    } else {
        raw_hi
    };
    if hi > lo {
        (true, lo, hi)
    } else {
        (false, 0, 0)
    }
}

/// Nearest glyph-gap index within a row of `count` runes against integer-scaled `edges[0..=count]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        count < edges@.len(),
        0 <= start,
        count <= MAX_LAYOUT_PX as usize,
        start <= MAX_LAYOUT_PX,
    ensures
        start <= r,
        r <= start + (count as i32),
))]
pub fn row_hit_index_i32(edges: &[i32], start: i32, count: usize, x: i32) -> i32 {
    let x2: i64 = (x as i64) * 2;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                count < edges@.len(),
                0 <= start <= MAX_LAYOUT_PX,
                count <= MAX_LAYOUT_PX as usize,
            ]);
            verus_builtin::decreases(count - i);
        });
        let mid2: i64 = (edges[i] as i64) + (edges[i + 1] as i64);
        if x2 < mid2 {
            return start + (i as i32);
        }
        i += 1;
    }
    start + (count as i32)
}

// ============================================================================
// 2. CascadeMenu & ContextMenu (Verus-verified)
// ============================================================================

/// Clamp one axis so a `size`-wide panel fits inside `[0, viewport]` (pinned to `0` when `size > viewport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= size <= MAX_LAYOUT_PX,
        0 <= viewport <= MAX_LAYOUT_PX,
    ensures
        r == clamp_axis_spec(pos as int, size as int, viewport as int),
        r >= 0,
        size <= viewport ==> (r + size <= viewport),
        size > viewport ==> r == 0,
))]
pub const fn clamp_axis_i32(pos: i32, size: i32, viewport: i32) -> i32 {
    let hi = if viewport > size { viewport - size } else { 0 };
    if pos < 0 {
        0
    } else if pos > hi {
        hi
    } else {
        pos
    }
}

/// Place a child cascade panel horizontally beside its parent, flipping to the parent's left
/// when the right side would overflow `vp_w`, then clamping inside `[0, vp_w]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= parent_x <= vp_w,
        0 <= parent_w <= vp_w,
        0 <= child_w <= vp_w,
        vp_w <= MAX_LAYOUT_PX,
    ensures
        0 <= r,
        r + child_w <= vp_w,
        (parent_x + parent_w + child_w <= vp_w) ==> r == parent_x + parent_w,
        (parent_x + parent_w + child_w > vp_w && parent_x >= child_w) ==> r == parent_x - child_w,
))]
pub const fn place_child_x_i32(parent_x: i32, parent_w: i32, child_w: i32, vp_w: i32) -> i32 {
    let right_x = parent_x + parent_w;
    let raw_x = if right_x + child_w > vp_w {
        parent_x - child_w
    } else {
        right_x
    };
    clamp_axis_i32(raw_x, child_w, vp_w)
}

/// Place a cascade panel vertically with an optional `band_h`-tall Back band above its `panel_h` rows.
/// Returns the row-list top `list_y` such that both the Back band `[list_y - band_h, list_y]` and
/// rows `[list_y, list_y + panel_h]` stay inside `[0, vp_h]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= panel_h <= MAX_LAYOUT_PX,
        0 <= band_h <= MAX_LAYOUT_PX,
        0 <= vp_h <= MAX_LAYOUT_PX,
        panel_h + band_h <= vp_h,
    ensures
        r >= band_h,
        r - band_h >= 0,
        r + panel_h <= vp_h,
))]
pub const fn place_panel_y_i32(y: i32, panel_h: i32, band_h: i32, vp_h: i32) -> i32 {
    clamp_axis_i32(y, panel_h + band_h, vp_h) + band_h
}

/// Maximum visible rows a cascade level can show in `vp_h`, clamped to `1..=CASCADE_MAX_VISIBLE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r <= CASCADE_MAX_VISIBLE,
))]
pub const fn cascade_max_visible(vp_h: i32, item_h: i32, has_back: bool) -> i32 {
    if vp_h <= 0 || item_h <= 0 {
        return CASCADE_MAX_VISIBLE;
    }
    let avail = if has_back { vp_h - item_h } else { vp_h };
    if avail <= 0 {
        return 1;
    }
    let fit = avail / item_h;
    if fit < 1 {
        1
    } else if fit > CASCADE_MAX_VISIBLE {
        CASCADE_MAX_VISIBLE
    } else {
        fit
    }
}

/// Gate `CascadeMenu.OpenChild`: guarantees `level + 2 <= CASCADE_MAX_DEPTH` and valid row index.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (depth > 0 && depth <= CASCADE_MAX_DEPTH && level < depth && level + 1 < CASCADE_MAX_DEPTH && row < level_items_len),
        r ==> (level + 2 <= CASCADE_MAX_DEPTH && row < level_items_len),
))]
pub const fn cascade_can_open_child(
    depth: usize,
    level: usize,
    row: usize,
    level_items_len: usize,
) -> bool {
    depth > 0
        && depth <= CASCADE_MAX_DEPTH
        && level < depth
        && level + 1 < CASCADE_MAX_DEPTH
        && row < level_items_len
}

/// Resulting stack depth after `CloseTo(level)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        depth <= CASCADE_MAX_DEPTH,
    ensures
        r <= depth,
        r <= CASCADE_MAX_DEPTH,
        level < 0 ==> r == 0,
        (level >= 0 && (level as usize) + 1 < depth) ==> r == (level as usize) + 1,
        (level >= 0 && (level as usize) + 1 >= depth) ==> r == depth,
))]
pub const fn cascade_close_to(depth: usize, level: i32) -> usize {
    if level < 0 {
        return 0;
    }
    let keep = (level as usize).saturating_add(1);
    if keep < depth { keep } else { depth }
}

impl CascadeDwellState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            level: -1,
            row: -1,
            since_ms: -1,
            done: 0,
            _pad: [0; 7],
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).level == -1,
            final(self).row == -1,
            final(self).since_ms == -1,
            final(self).done == 0,
    ))]
    pub fn reset(&mut self) {
        self.level = -1;
        self.row = -1;
        self.since_ms = -1;
        self.done = 0;
    }

    /// Track a newly hovered `(level, row)`; only re-arms when the cell changed.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).level == level,
            final(self).row == row,
            (level != old(self).level || row != old(self).row) ==> (final(self).since_ms == -1 && final(self).done == 0),
            (level == old(self).level && row == old(self).row) ==> (final(self).since_ms == old(self).since_ms && final(self).done == old(self).done),
    ))]
    pub fn on_hover(&mut self, level: i32, row: i32) {
        if level != self.level || row != self.row {
            self.level = level;
            self.row = row;
            self.since_ms = -1;
            self.done = 0;
        }
    }

    /// Advance the hover-dwell timer; returns `true` at most once per hover when dwell elapses.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            now_ms >= 0,
            dwell_ms >= 0,
            old(self).since_ms == -1 || (0 <= old(self).since_ms <= now_ms),
        ensures
            (!open || drill || row_drag || old(self).done != 0 || old(self).level < 0 || old(self).row < 0) ==> !r,
            r ==> final(self).done == 1,
            old(self).done != 0 ==> (!r && final(self).done == old(self).done),
            (open && !drill && !row_drag && old(self).done == 0 && old(self).level >= 0 && old(self).row >= 0 && old(self).since_ms == -1 && dwell_ms > 0)
                ==> (!r && final(self).since_ms == now_ms && final(self).done == 0),
            (open && !drill && !row_drag && old(self).done == 0 && old(self).level >= 0 && old(self).row >= 0 && old(self).since_ms >= 0 && now_ms - old(self).since_ms >= dwell_ms)
                ==> (r && final(self).done == 1),
    ))]
    pub fn tick(
        &mut self,
        now_ms: i64,
        dwell_ms: i64,
        open: bool,
        drill: bool,
        row_drag: bool,
    ) -> bool {
        if !open || drill || row_drag || self.done != 0 || self.level < 0 || self.row < 0 {
            return false;
        }
        if self.since_ms < 0 {
            self.since_ms = now_ms;
            if dwell_ms > 0 {
                return false;
            }
        }
        if now_ms - self.since_ms < dwell_ms {
            return false;
        }
        self.done = 1;
        true
    }
}

/// Map a content-space vertical offset `rel_y` into a valid row index `0..item_count`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        item_h > 0,
        item_count >= 0,
    ensures
        r == -1 || (0 <= r < item_count),
        (rel_y < 0 || item_count == 0) ==> r == -1,
))]
pub const fn cascade_hit_row(rel_y: i32, item_h: i32, item_count: i32) -> i32 {
    if rel_y < 0 || item_count <= 0 {
        return -1;
    }
    let idx = rel_y / item_h;
    if idx >= 0 && idx < item_count {
        idx
    } else {
        -1
    }
}

/// Wrap keyboard Up/Down hover navigation within `0..item_count`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        item_count > 0,
        item_count <= MAX_LAYOUT_PX,
        -1 <= cur < item_count,
    ensures
        0 <= r < item_count,
        (down && (cur < 0 || cur + 1 >= item_count)) ==> r == 0,
        (down && cur >= 0 && cur + 1 < item_count) ==> r == cur + 1,
        (!down && cur <= 0) ==> r == item_count - 1,
        (!down && cur > 0) ==> r == cur - 1,
))]
pub const fn cascade_step_hover(cur: i32, item_count: i32, down: bool) -> i32 {
    if down {
        if cur < 0 || cur + 1 >= item_count {
            0
        } else {
            cur + 1
        }
    } else if cur <= 0 {
        item_count - 1
    } else {
        cur - 1
    }
}

/// Determine whether level `at` may receive a row drag started at `press_level`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        at < 0 ==> r == -1,
        r == -1 || r == at,
        (at >= 0 && at == press_level) ==> r == at,
        (at == 0 && !drill) ==> r == 0,
        (at > 0 && is_drop_target) ==> r == at,
))]
pub const fn cascade_drop_target_allowed(
    at: i32,
    press_level: i32,
    drill: bool,
    is_drop_target: bool,
) -> i32 {
    if at < 0 {
        return -1;
    }
    if at == press_level || (at == 0 && !drill) || (at > 0 && is_drop_target) {
        at
    } else {
        -1
    }
}

/// True iff `CascadeMenu` / `ContextMenu` consumes `sdl_key` (Return, KP Enter, Escape).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER || sdl_key == KEY_ESCAPE),
))]
pub const fn cascade_takes_key(sdl_key: u32) -> bool {
    sdl_key == KEY_RETURN || sdl_key == KEY_KP_ENTER || sdl_key == KEY_ESCAPE
}

/// Validate a `ContextMenu` dispatch action against current menu depth and row count.
/// Returns `CASCADE_KIND_CLOSE_ALL`, `CASCADE_KIND_ACTIVATE`, `CASCADE_KIND_REQUEST_CHILDREN`, or `CASCADE_KIND_NONE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == CASCADE_KIND_CLOSE_ALL ==> r == CASCADE_KIND_CLOSE_ALL,
        r == CASCADE_KIND_ACTIVATE ==> (0 <= level < depth && 0 <= row < items_len),
        r == CASCADE_KIND_REQUEST_CHILDREN ==> (0 <= level < depth && 0 <= row < items_len),
))]
pub const fn context_menu_action_route(
    kind: u8,
    level: i32,
    depth: i32,
    row: i32,
    items_len: i32,
) -> u8 {
    if kind == CASCADE_KIND_CLOSE_ALL {
        return CASCADE_KIND_CLOSE_ALL;
    }
    if (kind == CASCADE_KIND_ACTIVATE || kind == CASCADE_KIND_REQUEST_CHILDREN)
        && level >= 0
        && level < depth
        && row >= 0
        && row < items_len
    {
        kind
    } else {
        CASCADE_KIND_NONE
    }
}

// ============================================================================
// 3. Dropdown (Verus-verified)
// ============================================================================

/// Visible rows capped at `max_visible` (`Dropdown.MaxVisible = 8`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        total >= 0,
        max_visible > 0,
    ensures
        0 <= r <= total,
        r <= max_visible,
        total <= max_visible ==> r == total,
        total > max_visible ==> r == max_visible,
))]
pub const fn dropdown_visible_rows(total: i32, max_visible: i32) -> i32 {
    if total < max_visible { total } else { max_visible }
}

/// Integer-verified dropdown vertical popup placement with flip-above and row-shrinking fallback.
/// Returns `(y, list_h, opened_above)` guaranteeing `0 <= y` and `y + list_h + search_h <= clamp_bottom`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < item_h <= 1024,
        1 <= shown <= DROPDOWN_MAX_VISIBLE,
        0 <= search_h <= 1024,
        0 <= anchor_top <= anchor_bottom,
        anchor_bottom <= MAX_LAYOUT_PX,
        clamp_bottom <= MAX_LAYOUT_PX,
        clamp_bottom >= search_h + item_h,
    ensures
        r.0 >= 0,
        r.1 >= item_h,
        r.1 <= shown * item_h,
        r.0 + r.1 + search_h <= clamp_bottom,
        r.2 <==> (r.0 < anchor_top),
))]
pub fn dropdown_place_y_i32(
    anchor_top: i32,
    anchor_bottom: i32,
    item_h: i32,
    shown: i32,
    search_h: i32,
    clamp_bottom: i32,
) -> (i32, i32, bool) {
    let mut h = shown * item_h;
    let mut y = anchor_bottom;
    if y + h + search_h > clamp_bottom && anchor_top >= h + search_h && anchor_top <= clamp_bottom {
        y = anchor_top - h - search_h;
    } else if y + h + search_h > clamp_bottom {
        let avail_below = if clamp_bottom > anchor_bottom {
            clamp_bottom - anchor_bottom
        } else {
            0
        };
        let avail_above = anchor_top;
        let use_below = avail_below >= avail_above;
        let best = if use_below { avail_below } else { avail_above };
        let fit_raw = if best > search_h {
            (best - search_h) / item_h
        } else {
            1
        };
        let fit_rows = if fit_raw < 1 {
            1
        } else if fit_raw > shown {
            shown
        } else {
            fit_raw
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(item_h <= fit_rows * item_h && fit_rows * item_h <= shown * item_h) by (nonlinear_arith)
                requires 1 <= fit_rows <= shown, 0 < item_h <= 1024;
        }
        h = fit_rows * item_h;
        if use_below {
            y = anchor_bottom;
        } else {
            y = if anchor_top >= h + search_h {
                anchor_top - h - search_h
            } else {
                0
            };
        }
        if y + h + search_h > clamp_bottom {
            y = if clamp_bottom >= h + search_h {
                clamp_bottom - h - search_h
            } else {
                0
            };
        }
        // If even after shrinking, `h + search_h > clamp_bottom` (when best > clamp_bottom is impossible,
        // or anchor_top > clamp_bottom), cap rows to fit clamp_bottom directly.
        if h + search_h > clamp_bottom {
            let max_fit = (clamp_bottom - search_h) / item_h;
            let capped = if max_fit < 1 {
                1
            } else if max_fit > shown {
                shown
            } else {
                max_fit
            };
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(item_h <= capped * item_h && capped * item_h <= shown * item_h
                    && capped * item_h + search_h <= clamp_bottom) by (nonlinear_arith)
                    requires 0 < item_h <= 1024, 1 <= shown <= DROPDOWN_MAX_VISIBLE,
                        clamp_bottom >= search_h + item_h,
                        max_fit == ((clamp_bottom as int) - (search_h as int)) / (item_h as int),
                        capped == if max_fit < 1 { 1 } else if max_fit > shown { shown } else { max_fit };
            }
            h = capped * item_h;
            y = clamp_bottom - h - search_h;
        }
    }
    (y, h, y < anchor_top)
}

/// Hit-test a visible dropdown row index `0..shown`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        item_h > 0,
        shown >= 0,
    ensures
        (!open || !in_list || over_bar || rel_y < 0 || shown == 0) ==> r == -1,
        r == -1 || (0 <= r < shown),
))]
pub const fn dropdown_hit_visible_row(
    rel_y: i32,
    item_h: i32,
    shown: i32,
    open: bool,
    in_list: bool,
    over_bar: bool,
) -> i32 {
    if !open || !in_list || over_bar || rel_y < 0 || shown <= 0 {
        return -1;
    }
    let idx = rel_y / item_h;
    if idx >= 0 && idx < shown {
        idx
    } else {
        -1
    }
}

/// Map a visible row index through the filtered `vis` table back to a choice index `0..total_choices`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        total_choices >= 0,
        shown <= vis@.len(),
        forall|k: int| 0 <= k < shown ==> (0 <= #[trigger] vis@[k] < total_choices),
    ensures
        r == -1 || (0 <= r < total_choices),
        (row < 0 || (row as usize) >= shown) ==> r == -1,
))]
pub fn dropdown_pick_choice(vis: &[i32], shown: usize, row: i32, total_choices: i32) -> i32 {
    if row < 0 || (row as usize) >= shown {
        return -1;
    }
    let _ = total_choices;
    vis[row as usize]
}

/// Resolve `Dropdown.Accept`: single remaining match wins, otherwise an exact case-folded match.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        total_choices >= 0,
        first_vis == -1 || (0 <= first_vis < total_choices),
        exact_match == -1 || (0 <= exact_match < total_choices),
    ensures
        r == -1 || (0 <= r < total_choices),
        (!open || !searching) ==> r == -1,
        (open && searching && shown == 1) ==> r == first_vis,
        (open && searching && shown != 1) ==> r == exact_match,
))]
pub const fn dropdown_accept_index(
    open: bool,
    searching: bool,
    shown: i32,
    first_vis: i32,
    exact_match: i32,
    total_choices: i32,
) -> i32 {
    let _ = total_choices;
    if !open || !searching {
        return -1;
    }
    if shown == 1 { first_vis } else { exact_match }
}

/// True iff `ch` may be appended to the dropdown search filter (`len < 32`, printable, not CR/LF).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (cur_len < DROPDOWN_FILTER_MAX && ch >= 0x20u16 && ch != 0x0Au16 && ch != 0x0Du16),
))]
pub const fn dropdown_filter_char_allowed(cur_len: usize, ch: u16) -> bool {
    cur_len < DROPDOWN_FILTER_MAX && ch >= 0x20 && ch != 0x0A && ch != 0x0D
}

/// True iff `selected` is a valid index into `0..total`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (total > 0 && 0 <= selected < total),
))]
pub const fn dropdown_selected_valid(selected: i32, total: i32) -> bool {
    total > 0 && selected >= 0 && selected < total
}

// ============================================================================
// 4. Tooltip (Verus-verified)
// ============================================================================

/// True once dwell has elapsed on a hovered tooltip.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        since >= 0,
        now >= since,
        delay >= 0,
    ensures
        r <==> (hovering && now - since >= delay),
))]
pub const fn tooltip_visible(hovering: bool, now: i64, since: i64, delay: i64) -> bool {
    hovering && (now - since) >= delay
}

/// One-shot dwell-elapsed notification (`Tooltip.Tick`): returns `true` at most once while visible.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!*old(shown_at_tick) && visible),
        r ==> *final(shown_at_tick) == true,
        *old(shown_at_tick) ==> (!r && *final(shown_at_tick) == true),
        !visible ==> (!r && *final(shown_at_tick) == *old(shown_at_tick)),
))]
pub fn tooltip_tick(shown_at_tick: &mut bool, visible: bool) -> bool {
    if *shown_at_tick || !visible {
        return false;
    }
    *shown_at_tick = true;
    true
}

/// Verified tooltip opacity in permille (`0..=1000`):
/// - Hovering: `0` during dwell, linearly rising over `fade_in` to `1000`.
/// - Left: linearly decaying from `left_alpha_milli` over `fade_out` to `0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= left_alpha_milli <= TOOLTIP_ALPHA_SCALE,
        0 <= delay <= 1_000_000_000_000i64,
        0 <= fade_in <= 1_000_000_000_000i64,
        0 <= fade_out <= 1_000_000_000_000i64,
        0 <= since <= now,
        0 <= left_at <= now,
        now - since <= 1_000_000_000_000i64,
        now - left_at <= 1_000_000_000_000i64,
    ensures
        0 <= r <= TOOLTIP_ALPHA_SCALE,
        r as int == tooltip_alpha_spec(hovering, now as int, since as int, delay as int, fade_in as int, left_at as int, left_alpha_milli as int, fade_out as int),
        (hovering && now - since < delay) ==> r == 0,
        (hovering && now - since >= delay + fade_in) ==> r == TOOLTIP_ALPHA_SCALE,
        (!hovering && (left_alpha_milli == 0 || fade_out == 0 || now - left_at >= fade_out)) ==> r == 0,
))]
pub fn tooltip_alpha_milli(
    hovering: bool,
    now: i64,
    since: i64,
    delay: i64,
    fade_in: i64,
    left_at: i64,
    left_alpha_milli: i32,
    fade_out: i64,
) -> i32 {
    if hovering {
        let elapsed = now - since;
        if elapsed < delay {
            return 0;
        }
        let t = elapsed - delay;
        if fade_in <= 0 || t >= fade_in {
            return TOOLTIP_ALPHA_SCALE;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= t * (TOOLTIP_ALPHA_SCALE as int) <= 1_000_000_000_000i64 * 1000) by (nonlinear_arith)
                requires 0 <= t < fade_in, fade_in <= 1_000_000_000_000i64;
            assert(0 <= (t * (TOOLTIP_ALPHA_SCALE as int)) / (fade_in as int) <= TOOLTIP_ALPHA_SCALE as int) by (nonlinear_arith)
                requires 0 <= t < fade_in, fade_in > 0;
        }
        ((t * (TOOLTIP_ALPHA_SCALE as i64)) / fade_in) as i32
    } else {
        if left_alpha_milli <= 0 || fade_out <= 0 {
            return 0;
        }
        let dt = now - left_at;
        if dt >= fade_out {
            return 0;
        }
        let rem = fade_out - dt;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (left_alpha_milli as int) * (rem as int) <= 1000 * 1_000_000_000_000i64) by (nonlinear_arith)
                requires 0 <= left_alpha_milli <= 1000, 0 < rem <= fade_out, fade_out <= 1_000_000_000_000i64;
            assert(0 <= ((left_alpha_milli as int) * (rem as int)) / (fade_out as int) <= left_alpha_milli as int) by (nonlinear_arith)
                requires 0 <= left_alpha_milli <= 1000, 0 < rem <= fade_out;
        }
        (((left_alpha_milli as i64) * rem) / fade_out) as i32
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Deductive proof: while hovering, tooltip alpha is monotonically non-decreasing in time.
    pub proof fn lemma_tooltip_fade_in_monotonic(
        now1: int,
        now2: int,
        since: int,
        delay: int,
        fade_in: int,
    )
        requires
            0 <= delay,
            0 <= fade_in,
            since <= now1 <= now2,
        ensures
            tooltip_alpha_spec(true, now1, since, delay, fade_in, 0, 0, 0)
                <= tooltip_alpha_spec(true, now2, since, delay, fade_in, 0, 0, 0),
    {
        let t1 = now1 - since - delay;
        let t2 = now2 - since - delay;
        if t1 >= 0 && t2 < fade_in && fade_in > 0 {
            assert((t1 * (TOOLTIP_ALPHA_SCALE as int)) / fade_in <= (t2 * (TOOLTIP_ALPHA_SCALE as int)) / fade_in)
                by (nonlinear_arith)
                requires 0 <= t1 <= t2, fade_in > 0;
        } else if t1 >= 0 && t1 < fade_in && t2 >= fade_in && fade_in > 0 {
            assert((t1 * (TOOLTIP_ALPHA_SCALE as int)) / fade_in <= TOOLTIP_ALPHA_SCALE as int)
                by (nonlinear_arith)
                requires 0 <= t1 < fade_in, fade_in > 0;
        }
    }

    /// Deductive proof: after leaving, tooltip alpha is monotonically non-increasing in time.
    pub proof fn lemma_tooltip_fade_out_monotonic(
        now1: int,
        now2: int,
        left_at: int,
        left_alpha_milli: int,
        fade_out: int,
    )
        requires
            0 <= left_alpha_milli <= TOOLTIP_ALPHA_SCALE as int,
            0 <= fade_out,
            left_at <= now1 <= now2,
        ensures
            tooltip_alpha_spec(false, now1, 0, 0, 0, left_at, left_alpha_milli, fade_out)
                >= tooltip_alpha_spec(false, now2, 0, 0, 0, left_at, left_alpha_milli, fade_out),
    {
        let dt1 = now1 - left_at;
        let dt2 = now2 - left_at;
        if left_alpha_milli > 0 && fade_out > 0 && dt1 < fade_out && dt2 < fade_out {
            let r1 = fade_out - dt1;
            let r2 = fade_out - dt2;
            assert((left_alpha_milli * r1) / fade_out >= (left_alpha_milli * r2) / fade_out)
                by (nonlinear_arith)
                requires 0 < left_alpha_milli, 0 < r2 <= r1 <= fade_out;
        }
    }
}

/// Multi-line tooltip box dimensions `(w, h)` from line count, widest line, line height, and padding.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= lines <= 1024,
        0 <= widest <= MAX_LAYOUT_PX,
        0 < line_h <= 1024,
        0 <= pad <= 1024,
    ensures
        r.0 == widest + 2 * pad,
        r.1 == lines * line_h + 2 * pad,
        r.0 >= 0,
        r.1 >= 0,
        lines > 0 ==> r.1 >= line_h + 2 * pad,
))]
pub fn tooltip_box_size_i32(lines: i32, widest: i32, line_h: i32, pad: i32) -> (i32, i32) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (lines as int) * (line_h as int) <= 1024 * 1024) by (nonlinear_arith)
            requires 0 <= lines <= 1024, 0 < line_h <= 1024;
        assert(lines > 0 ==> (lines as int) * (line_h as int) >= line_h as int) by (nonlinear_arith)
            requires 0 <= lines <= 1024, 0 < line_h <= 1024;
    }
    (widest + 2 * pad, lines * line_h + 2 * pad)
}

/// Effective tooltip wrap width clamped against viewport right edge and padding.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < limit <= MAX_LAYOUT_PX,
        0 <= clamp_r <= MAX_LAYOUT_PX,
        0 <= pad <= 1024,
    ensures
        r > 0,
        r <= limit,
))]
pub const fn tooltip_wrap_width_i32(limit: i32, clamp_r: i32, has_clamp: bool, pad: i32) -> i32 {
    if !has_clamp {
        return limit;
    }
    let inner = clamp_r - 2 * pad;
    let floored = if inner > 40 { inner } else { 40 };
    if floored < limit { floored } else { limit }
}

/// Viewport-clamped tooltip box origin `(x0, y0)` (under anchor, flipping above if past `clamp_b`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= w <= clamp_r,
        0 <= h <= clamp_b,
        clamp_r <= MAX_LAYOUT_PX,
        clamp_b <= MAX_LAYOUT_PX,
        0 <= atop <= abottom,
        abottom <= MAX_LAYOUT_PX,
        -MAX_LAYOUT_PX <= ax <= MAX_LAYOUT_PX,
    ensures
        0 <= r.0,
        r.0 + w <= clamp_r,
        0 <= r.1,
        r.1 + h <= clamp_b,
))]
pub const fn tooltip_clamp_pos_i32(
    ax: i32,
    atop: i32,
    abottom: i32,
    w: i32,
    h: i32,
    clamp_r: i32,
    clamp_b: i32,
) -> (i32, i32) {
    let mut y0 = abottom + 2;
    if y0 + h > clamp_b && atop >= h + 2 {
        y0 = atop - 2 - h;
    }
    if y0 + h > clamp_b {
        y0 = clamp_b - h;
    }
    if y0 < 0 {
        y0 = 0;
    }
    let mut x0 = ax;
    if x0 + w > clamp_r {
        x0 = clamp_r - w;
    }
    if x0 < 0 {
        x0 = 0;
    }
    (x0, y0)
}

// ============================================================================
// 5. ScrollColumn (Verus-verified)
// ============================================================================

/// Exact integer max-scroll: `max(0, content - view)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= content <= MAX_LAYOUT_PX,
        0 <= view <= MAX_LAYOUT_PX,
    ensures
        r == scroll_max_spec(content as int, view as int),
        r >= 0,
        content <= view ==> r == 0,
        content > view ==> r == content - view,
))]
pub const fn scroll_max_i32(content: i32, view: i32) -> i32 {
    if content > view { content - view } else { 0 }
}

/// Clamp scroll offset into `0..=max(0, content - view)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= content <= MAX_LAYOUT_PX,
        0 <= view <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= scroll_max_spec(content as int, view as int),
        offset < 0 ==> r == 0,
        offset > scroll_max_spec(content as int, view as int) ==> r == scroll_max_spec(content as int, view as int),
))]
pub const fn scroll_clamp_i32(offset: i32, content: i32, view: i32) -> i32 {
    let max = scroll_max_i32(content, view);
    if offset < 0 {
        0
    } else if offset > max {
        max
    } else {
        offset
    }
}

/// Proportional thumb `(thumb_y, thumb_h)` within a track of height `track_h`.
/// Guarantees `0 <= thumb_h <= track_h`, `0 <= thumb_y`, and `thumb_y + thumb_h <= track_h`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < view <= MAX_LAYOUT_PX,
        view < content <= MAX_LAYOUT_PX,
        0 <= offset <= content - view,
        0 < track_h <= MAX_LAYOUT_PX,
        0 <= min_thumb <= MAX_LAYOUT_PX,
    ensures
        0 <= r.1 <= track_h,
        0 <= r.0,
        r.0 + r.1 <= track_h,
        offset == 0 ==> r.0 == 0,
        offset == content - view ==> r.0 + r.1 == track_h,
))]
pub fn scroll_thumb_i32(
    view: i32,
    content: i32,
    offset: i32,
    min_thumb: i32,
    track_h: i32,
) -> (i32, i32) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (view as int) * (track_h as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int)) by (nonlinear_arith)
            requires 0 < view <= MAX_LAYOUT_PX, 0 < track_h <= MAX_LAYOUT_PX;
        assert(0 <= ((view as int) * (track_h as int)) / (content as int) <= track_h as int) by (nonlinear_arith)
            requires 0 < view < content, 0 < track_h;
    }
    let prop = (((view as i64) * (track_h as i64)) / (content as i64)) as i32;
    let mut th = if prop < min_thumb { min_thumb } else { prop };
    if th > track_h {
        th = track_h;
    }
    let travel = track_h - th;
    let max_scroll = content - view;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (offset as int) * (travel as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int)) by (nonlinear_arith)
            requires 0 <= offset <= max_scroll, 0 <= travel <= MAX_LAYOUT_PX, 0 < max_scroll <= MAX_LAYOUT_PX;
        assert(0 <= ((offset as int) * (travel as int)) / (max_scroll as int) <= travel as int) by (nonlinear_arith)
            requires 0 <= offset <= max_scroll, 0 <= travel, 0 < max_scroll;
        assert(offset == max_scroll ==> ((offset as int) * (travel as int)) / (max_scroll as int) == travel as int) by (nonlinear_arith)
            requires 0 <= travel, 0 < max_scroll;
    }
    let ty = (((offset as i64) * (travel as i64)) / (max_scroll as i64)) as i32;
    (ty, th)
}

/// Apply one SDL wheel step (`dy > 0` scrolls toward top / smaller offset), clamped into `0..=max_scroll`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= offset <= max_scroll,
        -1024 <= dy <= 1024,
        0 <= step <= 4096,
    ensures
        0 <= r <= max_scroll,
        (dy > 0 && step > 0) ==> r <= offset,
        (dy < 0 && step > 0) ==> r >= offset,
))]
pub fn scroll_wheel_step_i32(offset: i32, dy: i32, step: i32, max_scroll: i32) -> i32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(-1024 * 4096 <= (dy as int) * (step as int) <= 1024 * 4096) by (nonlinear_arith)
            requires -1024 <= dy <= 1024, 0 <= step <= 4096;
        assert((dy > 0 && step > 0) ==> (dy as int) * (step as int) > 0) by (nonlinear_arith)
            requires -1024 <= dy <= 1024, 0 <= step <= 4096;
        assert((dy < 0 && step > 0) ==> (dy as int) * (step as int) < 0) by (nonlinear_arith)
            requires -1024 <= dy <= 1024, 0 <= step <= 4096;
    }
    let delta: i64 = (dy as i64) * (step as i64);
    let next: i64 = (offset as i64) - delta;
    if next < 0 {
        0
    } else if next > max_scroll as i64 {
        max_scroll
    } else {
        next as i32
    }
}

/// Map thumb drag delta `delta_y` from `grab_off` over `travel` into a clamped scroll offset `0..=max_scroll`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= grab_off <= max_scroll,
        -MAX_LAYOUT_PX <= delta_y <= MAX_LAYOUT_PX,
        0 <= travel <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= max_scroll,
        travel == 0 ==> r == 0,
))]
pub fn scroll_drag_offset_i32(grab_off: i32, delta_y: i32, max_scroll: i32, travel: i32) -> i32 {
    if travel <= 0 {
        return 0;
    }
    let neg = delta_y < 0;
    let abs_dy: i64 = if neg { -(delta_y as i64) } else { delta_y as i64 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (abs_dy as int) * (max_scroll as int)
            && (abs_dy as int) * (max_scroll as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int)) by (nonlinear_arith)
            requires 0 <= abs_dy <= MAX_LAYOUT_PX, 0 <= max_scroll <= MAX_LAYOUT_PX;
    }
    let num: i64 = abs_dy * (max_scroll as i64);
    let mag: i64 = num / (travel as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (mag as int) && (mag as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int)) by (nonlinear_arith)
            requires 0 <= num as int && (num as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int),
                travel > 0,
                (mag as int) == (num as int) / (travel as int);
    }
    let next: i64 = if neg {
        (grab_off as i64) - mag
    } else {
        (grab_off as i64) + mag
    };
    if next < 0 {
        0
    } else if next > max_scroll as i64 {
        max_scroll
    } else {
        next as i32
    }
}

/// Track page-jump delta when clicking above or below the thumb.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= view <= MAX_LAYOUT_PX,
    ensures
        my < thumb_top ==> r == -view,
        my >= thumb_top ==> r == view,
))]
pub const fn scroll_page_delta_i32(my: i32, thumb_top: i32, view: i32) -> i32 {
    if my < thumb_top { -view } else { view }
}

/// Scrollbar track height for a viewport `view` tall whose bottom `end_inset` px stay clear of the bar (the resize
/// grip under chat's and the conversation window's bars): `max(0, view - end_inset)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= view <= MAX_LAYOUT_PX,
        0 <= end_inset <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= view,
        end_inset == 0 ==> r == view,
        end_inset >= view ==> r == 0,
        end_inset < view ==> r == view - end_inset,
))]
pub const fn scroll_track_h_i32(view: i32, end_inset: i32) -> i32 {
    if end_inset < view { view - end_inset } else { 0 }
}

/// An offset anchored to one end of the content, read from the other: `max_scroll - off`. Converts a
/// bottom-anchored offset (chat's px up from the newest line) to the top-anchored one the thumb math takes, and back.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= off <= max_scroll,
    ensures
        r == scroll_flip_spec(off as int, max_scroll as int),
        0 <= r <= max_scroll,
        off == 0 ==> r == max_scroll,
        off == max_scroll ==> r == 0,
))]
pub const fn scroll_flip_anchor_i32(off: i32, max_scroll: i32) -> i32 {
    max_scroll - off
}

/// Thumb `(thumb_y, thumb_h)` of a bottom-anchored column, `sp` px up from the content bottom, in a `track_h` track:
/// the top-anchored thumb of the flipped offset, so it rests on the track bottom while the view follows the newest line.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < view <= MAX_LAYOUT_PX,
        view < content <= MAX_LAYOUT_PX,
        0 <= sp <= content - view,
        0 < track_h <= MAX_LAYOUT_PX,
        0 <= min_thumb <= MAX_LAYOUT_PX,
    ensures
        0 <= r.1 <= track_h,
        0 <= r.0,
        r.0 + r.1 <= track_h,
        sp == 0 ==> r.0 + r.1 == track_h,
        sp == content - view ==> r.0 == 0,
))]
pub fn scroll_thumb_bottom_i32(
    view: i32,
    content: i32,
    sp: i32,
    min_thumb: i32,
    track_h: i32,
) -> (i32, i32) {
    let top = scroll_flip_anchor_i32(sp, content - view);
    scroll_thumb_i32(view, content, top, min_thumb, track_h)
}

/// One SDL wheel step on a bottom-anchored column: `dy > 0` (away from the player) reads further back, growing
/// `sp`. The top-anchored step of the flipped offset, flipped back, so both anchorings move the content alike.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= sp <= max_scroll,
        -1024 <= dy <= 1024,
        0 <= step <= 4096,
    ensures
        0 <= r <= max_scroll,
        (dy > 0 && step > 0) ==> r >= sp,
        (dy < 0 && step > 0) ==> r <= sp,
))]
pub fn scroll_wheel_bottom_i32(sp: i32, dy: i32, step: i32, max_scroll: i32) -> i32 {
    let top = scroll_wheel_step_i32(scroll_flip_anchor_i32(sp, max_scroll), dy, step, max_scroll);
    scroll_flip_anchor_i32(top, max_scroll)
}

/// Thumb drag that leaves the view at `current` when the thumb has no travel (it fills the track), where
/// `scroll_drag_offset_i32` snaps to the top. Chat's and the conversation window's bars hold.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= current <= max_scroll,
        0 <= grab_off <= max_scroll,
        -MAX_LAYOUT_PX <= delta_y <= MAX_LAYOUT_PX,
        0 <= travel <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= max_scroll,
        travel == 0 ==> r == current,
))]
pub fn scroll_drag_hold_i32(
    current: i32,
    grab_off: i32,
    delta_y: i32,
    max_scroll: i32,
    travel: i32,
) -> i32 {
    if travel <= 0 {
        return current;
    }
    scroll_drag_offset_i32(grab_off, delta_y, max_scroll, travel)
}

/// Bottom-anchored thumb drag: the top-anchored drag of the flipped grab offset, flipped back, so pulling the thumb
/// down (`delta_y > 0`) brings the view toward the newest line. Holds at `current_sp` with no travel.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= max_scroll <= MAX_LAYOUT_PX,
        0 <= current_sp <= max_scroll,
        0 <= grab_sp <= max_scroll,
        -MAX_LAYOUT_PX <= delta_y <= MAX_LAYOUT_PX,
        0 <= travel <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= max_scroll,
        travel == 0 ==> r == current_sp,
))]
pub fn scroll_drag_bottom_i32(
    current_sp: i32,
    grab_sp: i32,
    delta_y: i32,
    max_scroll: i32,
    travel: i32,
) -> i32 {
    if travel <= 0 {
        return current_sp;
    }
    let grab_top = scroll_flip_anchor_i32(grab_sp, max_scroll);
    let top = scroll_drag_offset_i32(grab_top, delta_y, max_scroll, travel);
    scroll_flip_anchor_i32(top, max_scroll)
}

/// Jump-to-pointer scroll (the inventory's bar): the offset whose thumb centres on a pointer `rel_y` px down a
/// `track_h` track over `content` of which `view` shows, clamped into `0..=max(0, content - view)`. A pointer
/// above the track reads as its top and one below as its bottom.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < track_h <= MAX_LAYOUT_PX,
        -MAX_LAYOUT_PX <= rel_y <= MAX_LAYOUT_PX,
        0 <= view <= MAX_LAYOUT_PX,
        0 <= content <= MAX_LAYOUT_PX,
    ensures
        0 <= r <= scroll_max_spec(content as int, view as int),
        rel_y <= 0 ==> r == 0,
        rel_y >= track_h ==> r == scroll_max_spec(content as int, view as int),
))]
pub fn scroll_centre_i32(rel_y: i32, track_h: i32, content: i32, view: i32) -> i32 {
    let ry: i64 = if rel_y < 0 {
        0
    } else if rel_y > track_h {
        track_h as i64
    } else {
        rel_y as i64
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (ry as int) * (content as int) <= (MAX_LAYOUT_PX as int) * (MAX_LAYOUT_PX as int)) by (nonlinear_arith)
            requires 0 <= (ry as int) <= (MAX_LAYOUT_PX as int), 0 <= (content as int) <= (MAX_LAYOUT_PX as int);
        assert(0 <= ((ry as int) * (content as int)) / (track_h as int) <= content as int) by (nonlinear_arith)
            requires 0 <= (ry as int) <= (track_h as int), 0 < (track_h as int), 0 <= (content as int);
        assert((ry as int) == (track_h as int) ==> ((ry as int) * (content as int)) / (track_h as int) == content as int) by (nonlinear_arith)
            requires 0 < (track_h as int), 0 <= (content as int);
        assert((ry as int) == 0 ==> ((ry as int) * (content as int)) / (track_h as int) == 0) by (nonlinear_arith)
            requires 0 < (track_h as int), 0 <= (content as int);
        assert(0 <= (view as int) / 2 <= view as int) by (nonlinear_arith)
            requires 0 <= (view as int);
    }
    let q: i64 = (ry * (content as i64)) / (track_h as i64);
    let half: i64 = (view as i64) / 2;
    let at: i64 = q - half;
    let max = scroll_max_i32(content, view);
    if at < 0 {
        0
    } else if at > max as i64 {
        max
    } else {
        at as i32
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Deductive proof: flipping the anchor twice is the identity, so a bottom-anchored offset round-trips through the
    /// top-anchored thumb and drag math unchanged, and the flip stays inside the scroll range.
    pub proof fn lemma_scroll_flip_round_trip(off: int, max_scroll: int)
        requires
            0 <= off <= max_scroll,
        ensures
            scroll_flip_spec(scroll_flip_spec(off, max_scroll), max_scroll) == off,
            0 <= scroll_flip_spec(off, max_scroll) <= max_scroll,
    {
    }

    /// Deductive proof: the flip reverses order, so reading further back from the bottom always shows content further
    /// up (the bottom-anchored thumb moves up monotonically as `sp` grows).
    pub proof fn lemma_scroll_flip_antitone(a: int, b: int, max_scroll: int)
        requires
            0 <= a <= b <= max_scroll,
        ensures
            scroll_flip_spec(b, max_scroll) <= scroll_flip_spec(a, max_scroll),
    {
    }

    /// Deductive proof: a grip inset only shortens the track, never lengthens it, and shortens it monotonically.
    pub proof fn lemma_scroll_track_inset_monotonic(view: int, inset1: int, inset2: int)
        requires
            0 <= view,
            0 <= inset1 <= inset2,
        ensures
            (if inset2 < view { view - inset2 } else { 0 }) <= (if inset1 < view { view - inset1 } else { 0 }),
            (if inset1 < view { view - inset1 } else { 0 }) <= view,
    {
    }
}

// ============================================================================
// Float & UTF-16 runtime helpers (exact parity with C# widgets, no_std)
// ============================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn floor_f32(x: f32) -> f32 {
    if !x.is_finite() || abs_f32(x) >= 8_388_608.0 {
        return x;
    }
    let i = x as i32;
    let f = i as f32;
    if x < f { f - 1.0 } else { f }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn round_to_even_f32(x: f32) -> f32 {
    if !x.is_finite() || abs_f32(x) >= 8_388_608.0 {
        return x;
    }
    let neg = x < 0.0;
    let ax = if neg { -x } else { x };
    let base = ax as i64;
    let frac = ax - (base as f32);
    let rounded = if frac > 0.5 {
        base + 1
    } else if frac < 0.5 {
        base
    } else if (base & 1) != 0 {
        base + 1
    } else {
        base
    };
    let signed = if neg { -rounded } else { rounded };
    signed as f32
}

/// Normalize single-line UTF-16 input: strips control chars `< ' '` (including `\r`, `\n`).
/// Returns the number of written `u16` code units.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn normalize_singleline_u16(src: &[u16], dst: &mut [u16]) -> usize {
    let mut n = 0usize;
    let cap = dst.len();
    for &c in src {
        if c >= 0x20 && c != 0x0A && c != 0x0D {
            if n < cap {
                dst[n] = c;
            }
            n += 1;
        }
    }
    n
}

/// Normalize multiline UTF-16 input: `\r\n` and `\r` -> `\n`, `\t` -> `' '`, strips other controls `< ' '`.
/// Returns the number of written `u16` code units.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn normalize_multiline_u16(src: &[u16], dst: &mut [u16]) -> usize {
    let mut n = 0usize;
    let cap = dst.len();
    let len = src.len();
    let mut i = 0usize;
    while i < len {
        let c = src[i];
        if c == 0x0D {
            if i + 1 < len && src[i + 1] == 0x0A {
                i += 1;
            }
            if n < cap {
                dst[n] = 0x0A;
            }
            n += 1;
        } else if c == 0x0A || c == 0x09 || c >= 0x20 {
            if n < cap {
                dst[n] = if c == 0x09 { 0x20 } else { c };
            }
            n += 1;
        }
        i += 1;
    }
    n
}

/// Float midpoint hit-test for `SelectableText.RowHitIndex`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn row_hit_index_f32(edges: &[f32], start: i32, count: usize, x: f32) -> i32 {
    if count == 0 || edges.len() <= count {
        return start;
    }
    for i in 0..count {
        if x < (edges[i] + edges[i + 1]) * 0.5 {
            return start + (i as i32);
        }
    }
    start + (count as i32)
}

/// Compute vertical scroll offset that keeps row `caret_row` visible inside `view_h`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn multiline_ensure_caret_visible(
    caret_row: i32,
    line_h: f32,
    pad: f32,
    view_h: f32,
    cur_offset: f32,
    content_h: f32,
) -> f32 {
    if caret_row < 0 {
        return scroll_clamp_f32(cur_offset, content_h, view_h);
    }
    let top = pad + (caret_row as f32) * line_h;
    let bot = top + line_h;
    let next = if top < cur_offset {
        (top - pad).max(0.0)
    } else if bot > cur_offset + view_h {
        bot - view_h + pad
    } else {
        cur_offset
    };
    scroll_clamp_f32(next, content_h, view_h)
}

/// Float axis clamp matching `Window.ClampAxis`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clamp_axis_f32(pos: f32, size: f32, viewport: f32) -> f32 {
    let hi = (viewport - size).max(0.0);
    pos.clamp(0.0, hi)
}

/// Float `CascadeMenu.MaxVisibleFor`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_max_visible_f32(vp_h: f32, item_h: f32, has_back: bool) -> i32 {
    if vp_h <= 0.0 || item_h <= 0.0 {
        return CASCADE_MAX_VISIBLE;
    }
    let avail = vp_h - if has_back { item_h } else { 0.0 };
    (floor_f32(avail / item_h) as i32).clamp(1, CASCADE_MAX_VISIBLE)
}

/// Float `CascadeMenu.Place` level rect `(x, y, w, h)` where `y` is the row-list top (below optional Back band).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_place_level_f32(
    x: f32,
    y: f32,
    w: f32,
    item_count: i32,
    item_h: f32,
    vp_w: f32,
    vp_h: f32,
    has_back: bool,
) -> UiRectF {
    let n = item_count.max(0);
    let max_vis = cascade_max_visible_f32(vp_h, item_h, has_back);
    let h = (n.min(max_vis) as f32) * item_h;
    let band = if has_back { item_h } else { 0.0 };
    UiRectF {
        x: clamp_axis_f32(x, w, vp_w),
        y: clamp_axis_f32(y, h + band, vp_h) + band,
        w,
        h,
    }
}

/// Float child X placement matching `CascadeMenu.OpenChild` (flip to parent's left past `vp_w`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_place_child_x_f32(parent_x: f32, parent_w: f32, child_w: f32, vp_w: f32) -> f32 {
    let mut x = parent_x + parent_w;
    if x + child_w > vp_w {
        x = parent_x - child_w;
    }
    x
}

/// Float open-animation easing for a cascade level: returns `(alpha, ox, oy)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_anim_f32(
    now_ms: i64,
    opened_ms: i64,
    anim_ms: i32,
    motion_enabled: bool,
    is_root: bool,
    drill: bool,
    slide_px: f32,
    base_alpha: f32,
) -> (f32, f32, f32) {
    let dur = if motion_enabled { anim_ms } else { 0 };
    let e = if dur <= 0 {
        1.0
    } else {
        let u = ((now_ms - opened_ms) as f32) / (dur as f32);
        if u >= 1.0 {
            1.0
        } else if u <= 0.0 {
            0.0
        } else {
            1.0 - (1.0 - u) * (1.0 - u)
        }
    };
    let alpha = base_alpha * e;
    let ox = if is_root {
        0.0
    } else {
        (if drill { 1.0 } else { -1.0 }) * (1.0 - e) * slide_px
    };
    let oy = if is_root { -(1.0 - e) * slide_px } else { 0.0 };
    (alpha, ox, oy)
}

/// Float row hit-test for `CascadeMenu.ItemAt` and `Dropdown.ItemAt`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn list_item_at_f32(content_y: f32, item_h: f32, item_count: i32) -> i32 {
    if item_h <= 0.0 || item_count <= 0 || content_y < 0.0 {
        return -1;
    }
    let idx = (content_y / item_h) as i32;
    if idx >= 0 && idx < item_count {
        idx
    } else {
        -1
    }
}

/// Float drop-gap index `0..=item_count` for `CascadeMenu` row drag.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_drop_gap_f32(content_y: f32, item_h: f32, item_count: i32) -> i32 {
    if item_h <= 0.0 || item_count <= 0 {
        return 0;
    }
    let gap = round_to_even_f32(content_y / item_h) as i32;
    gap.clamp(0, item_count)
}

/// Float scroll offset adjustment keeping hovered row `hover` inside `[0, list_h]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cascade_scroll_hover_f32(
    hover: i32,
    item_h: f32,
    cur_offset: f32,
    list_h: f32,
    content_h: f32,
) -> f32 {
    let top = (hover as f32) * item_h;
    let next = if top < cur_offset {
        top
    } else if top + item_h > cur_offset + list_h {
        top + item_h - list_h
    } else {
        cur_offset
    };
    scroll_clamp_f32(next, content_h, list_h)
}

/// Float dropdown vertical placement matching `Dropdown.OpenAt`.
/// Returns `(y, list_h, opened_above)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dropdown_place_f32(
    n: i32,
    item_h: f32,
    anchor_top: f32,
    anchor_bottom: f32,
    clamp_bottom: f32,
    search: bool,
) -> (f32, f32, bool) {
    let shown = dropdown_visible_rows(n.max(0), DROPDOWN_MAX_VISIBLE);
    let sh = if search { item_h } else { 0.0 };
    let mut h = (shown as f32) * item_h;
    let mut y = anchor_bottom;
    if y + h + sh > clamp_bottom && anchor_top - h - sh >= 0.0 {
        y = anchor_top - h - sh;
    } else if clamp_bottom < f32::MAX && y + h + sh > clamp_bottom {
        let avail_below = clamp_bottom - anchor_bottom;
        let avail_above = anchor_top;
        let use_below = avail_below >= avail_above;
        let best = if use_below { avail_below } else { avail_above };
        let fit_rows = if item_h > 0.0 && shown > 0 {
            (floor_f32((best - sh) / item_h) as i32).clamp(1, shown)
        } else {
            0
        };
        h = (fit_rows as f32) * item_h;
        y = if use_below {
            anchor_bottom
        } else {
            (anchor_top - h - sh).max(0.0)
        };
        if y + h + sh > clamp_bottom {
            y = (clamp_bottom - h - sh).max(0.0);
        }
    }
    (y, h, y < anchor_top)
}

/// Float initial scroll offset centering `selected` in a dropdown list.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dropdown_initial_scroll_f32(selected: i32, n: i32, item_h: f32, list_h: f32) -> f32 {
    if selected < 0 || selected >= n {
        return 0.0;
    }
    let target = (selected as f32) * item_h - list_h * 0.5 + item_h * 0.5;
    scroll_clamp_f32(target, (n as f32) * item_h, list_h)
}

/// Float open-animation for `Dropdown.Draw`: returns `(slide_y, anim_a)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dropdown_anim_f32(
    elapsed_ticks: i64,
    freq: i64,
    anim_sec: f32,
    opened_above: bool,
    item_h: f32,
) -> (f32, f32) {
    if anim_sec <= 0.0 || freq <= 0 {
        return (0.0, 1.0);
    }
    let anim_t = if elapsed_ticks > 0 {
        let u = ((elapsed_ticks as f32) / (anim_sec * (freq as f32))).clamp(0.0, 1.0);
        1.0 - (1.0 - u) * (1.0 - u) * (1.0 - u)
    } else {
        1.0
    };
    let slide_y = (if opened_above { 1.0 } else { -1.0 }) * (1.0 - anim_t) * (item_h * 0.2);
    let anim_a = 0.35 + 0.65 * anim_t;
    (slide_y, anim_a)
}

/// Float tooltip opacity matching `Tooltip.Alpha`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tooltip_alpha_f32(
    st: TooltipState,
    now: i64,
    delay_ticks: i64,
    fade_in_ticks: i64,
    fade_out_ticks: i64,
) -> f32 {
    if st.hovering == 0 {
        if st.left_alpha <= 0.0 || fade_out_ticks <= 0 {
            return 0.0;
        }
        let frac = 1.0 - ((now - st.left_at) as f32) / (fade_out_ticks as f32);
        (st.left_alpha * frac).max(0.0)
    } else {
        let t = now - st.since - delay_ticks;
        if t < 0 {
            0.0
        } else if fade_in_ticks <= 0 {
            1.0
        } else {
            ((t as f32) / (fade_in_ticks as f32)).min(1.0)
        }
    }
}

/// Compute `since` timestamp when hovering a new key while another tooltip is already showing.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tooltip_hover_since(
    now: i64,
    shown_alpha: f32,
    delay_ticks: i64,
    fade_in_ticks: i64,
) -> i64 {
    if shown_alpha > 0.0 {
        now - (delay_ticks + ((shown_alpha * (fade_in_ticks as f32)) as i64))
    } else {
        now
    }
}

/// Float tooltip wrap width matching `Tooltip.Draw`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tooltip_wrap_width_f32(limit: f32, clamp_right: f32, pad: f32) -> f32 {
    if clamp_right < f32::MAX {
        limit.min((clamp_right - 2.0 * pad).max(40.0))
    } else {
        limit
    }
}

/// Float tooltip box placement matching `Tooltip.Draw`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tooltip_place_box_f32(
    ax: f32,
    atop: f32,
    abottom: f32,
    widest: f32,
    lines: i32,
    lh: f32,
    pad: f32,
    clamp_r: f32,
    clamp_b: f32,
) -> UiRectF {
    let w = widest + 2.0 * pad;
    let h = (lines as f32) * lh + 2.0 * pad;
    let mut x0 = ax;
    let mut y0 = abottom + 2.0;
    if y0 + h > clamp_b && atop - 2.0 - h >= 0.0 {
        y0 = atop - 2.0 - h;
    }
    if clamp_b < f32::MAX && y0 + h > clamp_b {
        y0 = (clamp_b - h).max(0.0);
    }
    if x0 + w > clamp_r {
        x0 = clamp_r - w;
    }
    if x0 < 0.0 {
        x0 = 0.0;
    }
    UiRectF { x: x0, y: y0, w, h }
}

/// Float max-offset for `ScrollColumn`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_max_offset_f32(content_h: f32, h: f32) -> f32 {
    if content_h > h { content_h - h } else { 0.0 }
}

/// Float clamp for `ScrollColumn`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_clamp_f32(offset: f32, content_h: f32, h: f32) -> f32 {
    let max = scroll_max_offset_f32(content_h, h);
    if offset < 0.0 {
        0.0
    } else if offset > max {
        max
    } else {
        offset
    }
}

/// Float smooth-scroll decay matching `ScrollColumn.TickSmooth` (`crate::services::chat::exp_f64`), the residual
/// resting below `snap` in the column's own offset units (half a px for a pixel column; the inventory glides in
/// rows and rests within 0.005 of one).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_tick_smooth_snap_f32(residual: f32, dt: f32, rate: f32, snap: f32) -> f32 {
    if residual == 0.0 || dt <= 0.0 {
        return residual;
    }
    if rate <= 0.0 {
        return 0.0;
    }
    let decayed = residual * (crate::services::chat::exp_f64((-rate * dt) as f64) as f32);
    if abs_f32(decayed) < snap { 0.0 } else { decayed }
}

/// Float thumb rect `(visible, top, height)` in a `track_h` track from `y` over a view `view_h` of `content_h`
/// (both in the column's offset units), at `display_off` from the content top, or from its bottom when `bottom`.
/// Native: NUI's geometry (`chrome::native_thumb_rect`), arrows square at both ends. Flat: the track's share of the
/// view, floored at `min_flat_thumb` and capped at the track.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scroll_thumb_track_f32(
    y: f32,
    track_h: f32,
    view_h: f32,
    content_h: f32,
    display_off: f32,
    native: bool,
    bar_w: f32,
    pad_y: f32,
    min_native_thumb: f32,
    min_flat_thumb: f32,
    bottom: bool,
) -> (bool, f32, f32) {
    if view_h <= 0.0 || content_h <= view_h || track_h <= 0.0 {
        return (false, 0.0, 0.0);
    }
    let max = content_h - view_h;
    if native {
        let t0 = y + bar_w;
        let th = track_h - 2.0 * bar_w;
        if th <= 0.0 {
            return (false, 0.0, 0.0);
        }
        let thumb_h = min_native_thumb.max(th * view_h / content_h - 2.0 * pad_y);
        let travel = (th - 2.0 * pad_y - thumb_h).max(0.0);
        let top_off = if bottom { max - display_off } else { display_off };
        let frac = if max > 0.0 {
            (top_off / max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let top = t0 + pad_y + travel * frac;
        (true, top, thumb_h)
    } else {
        let mut height = track_h * view_h / content_h;
        if height < min_flat_thumb {
            height = min_flat_thumb;
        }
        if height > track_h {
            height = track_h;
        }
        let frac = if max > 0.0 {
            if bottom { 1.0 - display_off / max } else { display_off / max }
        } else {
            0.0
        };
        let top = y + frac * (track_h - height);
        (true, top, height)
    }
}

/// Float track height: the viewport `h` less the `end_inset` kept clear below the bar, never negative.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_track_h_f32(h: f32, end_inset: f32) -> f32 {
    let t = h - end_inset;
    if t > 0.0 { t } else { 0.0 }
}

/// Float offset from the content top for `display_off`, which is from the content bottom when `bottom`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_top_offset_f32(display_off: f32, content_h: f32, h: f32, bottom: bool) -> f32 {
    if bottom {
        scroll_max_offset_f32(content_h, h) - display_off
    } else {
        display_off
    }
}

/// Float thumb travel matching `ScrollColumn.Travel`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_travel_f32(h: f32, thumb_h: f32, native: bool, bar_w: f32, pad_y: f32) -> f32 {
    let t = if native {
        h - 2.0 * bar_w - 2.0 * pad_y - thumb_h
    } else {
        h - thumb_h
    };
    if t > 0.0 { t } else { 0.0 }
}

/// Float scroll by `delta` (positive = toward the offset's far end), clamped; with `smooth`, the visible position
/// stays put and the residual (capped at `cap` either way) glides it there. Returns `(moved, new_offset,
/// new_residual)`. A negative or NaN `cap` reads as 0.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scroll_step_f32(
    offset: f32,
    residual: f32,
    content_h: f32,
    h: f32,
    delta: f32,
    smooth: bool,
    cap: f32,
) -> (bool, f32, f32) {
    let next = scroll_clamp_f32(offset + delta, content_h, h);
    if next == offset {
        return (false, offset, residual);
    }
    let next_res = if smooth {
        let moved = next - offset;
        let cap = if cap >= 0.0 { cap } else { 0.0 };
        (residual - moved).clamp(-cap, cap)
    } else {
        residual
    };
    (true, next, next_res)
}

/// Float mouse-wheel step with optional smooth residual accumulation, for an offset from the content bottom when
/// `bottom` (`dy > 0` then grows it), with the smooth residual capped at `cap_steps` wheel steps (infinite for
/// none). Returns `(moved, new_offset, new_residual)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scroll_mouse_wheel_anchored_f32(
    offset: f32,
    residual: f32,
    content_h: f32,
    h: f32,
    dy: i32,
    step: f32,
    smooth: bool,
    bottom: bool,
    cap_steps: f32,
) -> (bool, f32, f32) {
    let delta = if bottom { (dy as f32) * step } else { -(dy as f32) * step };
    scroll_step_f32(offset, residual, content_h, h, delta, smooth, step * cap_steps)
}

/// Float drag offset calculation matching `ScrollColumn.MouseMove`, for an offset from the content bottom when
/// `bottom` (pulling the thumb down shrinks it), and, when `hold`, leaving `current` as it is while the thumb
/// has no travel rather than going to 0.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scroll_drag_move_ex_f32(
    current: f32,
    grab_off: f32,
    grab_y: f32,
    my: f32,
    content_h: f32,
    h: f32,
    travel: f32,
    bottom: bool,
    hold: bool,
) -> f32 {
    let max = scroll_max_offset_f32(content_h, h);
    let raw = if travel > 0.0 {
        let d = (my - grab_y) * max / travel;
        if bottom { grab_off - d } else { grab_off + d }
    } else if hold {
        return current;
    } else {
        0.0
    };
    scroll_clamp_f32(raw, content_h, h)
}

/// Float jump-to-pointer offset (the inventory's `ScrollAt`): the thumb centred on the pointer at `py`. Native, over
/// the thumb's own travel between the arrows (read back from the thumb at both ends); flat, over the whole `track_h`
/// from `y`, the pointer's share of the content less half a view. Clamped into `0..=max(0, content_h - view_h)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scroll_centre_f32(
    py: f32,
    y: f32,
    track_h: f32,
    view_h: f32,
    content_h: f32,
    native: bool,
    bar_w: f32,
    pad_y: f32,
    min_native_thumb: f32,
) -> f32 {
    let max = scroll_max_offset_f32(content_h, view_h);
    let at = if native {
        let (_, t0, h0) = scroll_thumb_track_f32(
            y, track_h, view_h, content_h, 0.0, true, bar_w, pad_y, min_native_thumb, 0.0, false,
        );
        let (_, t_end, _) = scroll_thumb_track_f32(
            y, track_h, view_h, content_h, max, true, bar_w, pad_y, min_native_thumb, 0.0, false,
        );
        let travel = t_end - t0;
        if travel <= 0.0 {
            return 0.0;
        }
        let t1 = t0 + h0;
        (py - (t1 - t0) / 2.0 - t0) / travel * max
    } else {
        let span = if track_h > 1.0 { track_h } else { 1.0 };
        (py - y) / span * content_h - view_h / 2.0
    };
    if at < 0.0 {
        0.0
    } else if at > max {
        max
    } else {
        at
    }
}

// ============================================================================
// Unit tests (run under both `cargo test` and Miri)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_caret_word_surrogate_and_keys() {
        // Surrogate pair: U+1F600 = [0xD83D, 0xDE00]
        let buf: [u16; 6] = [b'a' as u16, b' ' as u16, 0xD83D, 0xDE00, b'b' as u16, b'\n' as u16];
        assert_eq!(next_char_u16(&buf, 2), 4);
        assert_eq!(prev_char_u16(&buf, 4), 2);
        assert_eq!(truncate_u16_fit(&buf, 3), 2); // never splits high surrogate
        assert_eq!(truncate_u16_fit(&buf, 4), 4);
        assert_eq!(truncate_u16_fit(&buf, 10), 6);

        let text: [u16; 11] = [
            b'h' as u16, b'i' as u16, b' ' as u16, b' ' as u16,
            b't' as u16, b'h' as u16, b'e' as u16, b'r' as u16, b'e' as u16,
            b'\n' as u16, b'x' as u16,
        ];
        assert_eq!(word_left_u16(&text, 9), 4);
        assert_eq!(word_left_u16(&text, 4), 0);
        assert_eq!(word_right_u16(&text, 0), 2);
        assert_eq!(word_right_u16(&text, 2), 9);
        assert_eq!(paragraph_bounds_u16(&text, 5), (0, 9));
        assert_eq!(paragraph_bounds_u16(&text, 10), (10, 11));
        assert_eq!(select_word_at_u16(&text, 5), (4, 9));
        assert_eq!(select_word_at_u16(&[], 0), (0, 0));

        assert_eq!(sel_bounds(8, 3, 5), (3, 5));
        assert_eq!(apply_delete_bounds(10, 2, 6), (6, 2));
        assert_eq!(apply_insert_bounds(6, 2, 3, 10), (9, 5));
        assert_eq!(clamp_caret_state(99, 50, 70, 5), TextCaretState { caret: 5, anchor: 5, scroll: 5 });

        // Find caret row prefers soft-wrapped next row at boundary, not hard-broken row.
        let starts = [0, 5, 11];
        let ends = [5, 10, 15];
        let hard = [0, 1, 0];
        assert_eq!(find_caret_row(&starts, &ends, &hard, 5), 1);
        assert_eq!(find_caret_row(&starts, &ends, &hard, 10), 1);
        assert_eq!(clamp_vertical_row(1, -5, 3), 0);
        assert_eq!(clamp_vertical_row(1, 5, 3), 2);
        assert_eq!(clamp_col_in_row(12, 5, 10), 5);
        assert_eq!(undo_push_len(64, MULTILINE_UNDO_CAP), 64);

        // Key classification: AltGr suppresses Ctrl; Ctrl+Enter yields NONE in multiline.
        assert_eq!(text_key_classify(KEY_A, MOD_LCTRL, false), TEXT_ACT_SELECT_ALL);
        assert_eq!(text_key_classify(KEY_A, MOD_LCTRL | MOD_RALT, false), TEXT_ACT_NONE);
        assert_eq!(text_key_classify(KEY_RETURN, 0, true), TEXT_ACT_NEWLINE);
        assert_eq!(text_key_classify(KEY_RETURN, MOD_LCTRL, true), TEXT_ACT_NONE);
        assert_eq!(text_key_classify(KEY_RETURN, 0, false), TEXT_ACT_NONE);
        assert_eq!(text_key_classify(KEY_Z, MOD_LCTRL | MOD_SHIFT, true), TEXT_ACT_REDO);

        // Normalization
        let src = [b'A' as u16, b'\r' as u16, b'\n' as u16, b'\t' as u16, 1u16, b'B' as u16];
        let mut out_ml = [0u16; 8];
        let n_ml = normalize_multiline_u16(&src, &mut out_ml);
        assert_eq!(&out_ml[..n_ml], &[b'A' as u16, b'\n' as u16, b' ' as u16, b'B' as u16]);
        let mut out_sl = [0u16; 8];
        let n_sl = normalize_singleline_u16(&src, &mut out_sl);
        assert_eq!(&out_sl[..n_sl], &[b'A' as u16, b'B' as u16]);
    }

    #[test]
    fn selectable_text_range_and_edges() {
        assert!(!sel_is_active(-1, 3));
        assert!(!sel_is_active(2, 2));
        assert!(sel_is_active(5, 1));
        assert_eq!(sel_normalized_range(5, 1, 8), (true, 1, 5));
        assert_eq!(sel_normalized_range(5, 999, 8), (true, 5, 8));
        assert_eq!(sel_normalized_range(4, 4, 8), (false, 0, 0));

        let edges_i = [0, 6, 12, 16];
        assert_eq!(row_hit_index_i32(&edges_i, 10, 3, 2), 10);
        assert_eq!(row_hit_index_i32(&edges_i, 10, 3, 7), 11);
        assert_eq!(row_hit_index_i32(&edges_i, 10, 3, 100), 13);

        let edges_f = [0.0f32, 6.0, 12.0, 16.0];
        assert_eq!(row_hit_index_f32(&edges_f, 0, 3, 2.0), 0);
        assert_eq!(row_hit_index_f32(&edges_f, 0, 3, 7.0), 1);
        assert_eq!(row_hit_index_f32(&edges_f, 0, 3, 100.0), 3);
    }

    #[test]
    fn cascade_placement_stack_dwell_and_routing() {
        assert_eq!(place_child_x_i32(100, 120, 100, 1920), 220);
        assert_eq!(place_child_x_i32(1800, 120, 100, 1920), 1700);
        assert_eq!(place_panel_y_i32(1000, 200, 28, 1080), 880);
        assert!(cascade_can_open_child(1, 0, 2, 8));
        assert!(!cascade_can_open_child(8, 7, 0, 4));
        assert_eq!(cascade_close_to(4, 1), 2);
        assert_eq!(cascade_close_to(4, -1), 0);

        let mut d = CascadeDwellState::new();
        d.on_hover(0, 2);
        assert!(!d.tick(1000, 250, true, false, false));
        assert!(!d.tick(1249, 250, true, false, false));
        assert!(d.tick(1250, 250, true, false, false));
        assert!(!d.tick(2000, 250, true, false, false)); // fires once

        assert_eq!(cascade_step_hover(-1, 5, true), 0);
        assert_eq!(cascade_step_hover(4, 5, true), 0);
        assert_eq!(cascade_step_hover(0, 5, false), 4);
        assert_eq!(cascade_hit_row(50, 24, 5), 2);
        assert_eq!(cascade_hit_row(200, 24, 5), -1);
        assert_eq!(cascade_drop_target_allowed(1, 0, false, true), 1);
        assert_eq!(cascade_drop_target_allowed(1, 0, false, false), -1);
        assert!(cascade_takes_key(KEY_RETURN));
        assert!(!cascade_takes_key(KEY_DOWN));
        assert_eq!(context_menu_action_route(CASCADE_KIND_ACTIVATE, 0, 1, 2, 4), CASCADE_KIND_ACTIVATE);
        assert_eq!(context_menu_action_route(CASCADE_KIND_ACTIVATE, 1, 1, 0, 4), CASCADE_KIND_NONE);
    }

    #[test]
    fn dropdown_placement_filter_and_pick() {
        assert_eq!(dropdown_visible_rows(27, DROPDOWN_MAX_VISIBLE), 8);
        assert_eq!(dropdown_visible_rows(3, DROPDOWN_MAX_VISIBLE), 3);

        let (y, h, above) = dropdown_place_y_i32(200, 220, 24, 8, 0, 1000);
        assert_eq!((y, h, above), (220, 192, false));

        let (y2, h2, above2) = dropdown_place_y_i32(200, 220, 24, 8, 0, 300);
        assert_eq!((y2, h2, above2), (8, 192, true));

        let (y3, h3, _) = dropdown_place_y_i32(350, 410, 60, 8, 0, 720);
        assert!(y3 >= 0 && y3 + h3 <= 720 && h3 >= 60);

        let vis = [6, 14, 26];
        assert_eq!(dropdown_pick_choice(&vis, 3, 1, 27), 14);
        assert_eq!(dropdown_pick_choice(&vis, 3, 5, 27), -1);
        assert!(dropdown_filter_char_allowed(0, b'a' as u16));
        assert!(!dropdown_filter_char_allowed(32, b'a' as u16));
        assert!(!dropdown_filter_char_allowed(0, b'\n' as u16));
        assert!(dropdown_selected_valid(0, 3));
        assert!(!dropdown_selected_valid(3, 3));
    }

    #[test]
    fn tooltip_timing_and_clamping() {
        assert_eq!(tooltip_alpha_milli(true, 499, 0, 500, 200, 0, 0, 400), 0);
        assert_eq!(tooltip_alpha_milli(true, 600, 0, 500, 200, 0, 0, 400), 500);
        assert_eq!(tooltip_alpha_milli(true, 700, 0, 500, 200, 0, 0, 400), 1000);
        assert_eq!(tooltip_alpha_milli(false, 200, 0, 500, 200, 0, 1000, 400), 500);
        assert_eq!(tooltip_alpha_milli(false, 400, 0, 500, 200, 0, 1000, 400), 0);

        let mut shown = false;
        assert!(tooltip_tick(&mut shown, true));
        assert!(!tooltip_tick(&mut shown, true));

        assert_eq!(tooltip_box_size_i32(3, 100, 20, 6), (112, 72));
        let (x, y) = tooltip_clamp_pos_i32(1990, 980, 1000, 50, 40, 2000, 1000);
        assert_eq!((x, y), (1950, 938));
    }

    #[test]
    fn scroll_column_bounds_thumb_and_glide() {
        assert_eq!(scroll_max_i32(100, 240), 0);
        assert_eq!(scroll_max_i32(1440, 240), 1200);
        assert_eq!(scroll_clamp_i32(-5, 1440, 240), 0);
        assert_eq!(scroll_clamp_i32(9999, 1440, 240), 1200);

        let (ty0, th0) = scroll_thumb_i32(240, 1440, 0, 24, 240);
        assert_eq!((ty0, th0), (0, 40));
        let (ty1, th1) = scroll_thumb_i32(240, 1440, 1200, 24, 240);
        assert_eq!(ty1 + th1, 240);

        assert_eq!(scroll_wheel_step_i32(0, -1, 24, 1200), 24);
        assert_eq!(scroll_wheel_step_i32(0, 1, 24, 1200), 0);
        assert_eq!(scroll_drag_offset_i32(0, 100, 1200, 200), 600);
        assert_eq!(scroll_page_delta_i32(10, 50, 240), -240);
        assert_eq!(scroll_page_delta_i32(60, 50, 240), 240);

        // Native geometry parity from ScrollColumn.NativeGeometry
        let (vis, top, h) =
            scroll_thumb_track_f32(50.0, 240.0, 240.0, 1440.0, 0.0, true, 18.0, 2.0, 16.0, 24.0, false);
        assert!(vis && (top - 70.0).abs() < 1e-4 && (h - 30.0).abs() < 1e-4);
        let decayed = scroll_tick_smooth_snap_f32(10.0, 0.05, 18.0, 0.5);
        assert!(decayed > 0.0 && decayed < 10.0);
    }

    #[test]
    fn scroll_column_track_inset_anchoring_and_centre_models() {
        assert_eq!(scroll_track_h_i32(240, 0), 240);
        assert_eq!(scroll_track_h_i32(240, 14), 226);
        assert_eq!(scroll_track_h_i32(10, 14), 0);

        // Bottom anchoring: the flip round-trips; the thumb rests on the track bottom at sp 0, the top at sp max.
        assert_eq!(scroll_flip_anchor_i32(scroll_flip_anchor_i32(300, 1200), 1200), 300);
        assert_eq!(scroll_thumb_bottom_i32(240, 1440, 0, 24, 226), (189, 37));
        assert_eq!(scroll_thumb_bottom_i32(240, 1440, 1200, 24, 226), (0, 37));
        assert_eq!(scroll_wheel_bottom_i32(0, 1, 54, 1200), 54);
        assert_eq!(scroll_wheel_bottom_i32(0, -1, 54, 1200), 0);
        assert_eq!(scroll_wheel_bottom_i32(1180, 1, 54, 1200), 1200);

        // Drag: a thumb with no travel holds the view; a bottom-anchored pull down reaches the newest line.
        assert_eq!(scroll_drag_hold_i32(500, 0, 100, 1200, 0), 500);
        assert_eq!(scroll_drag_hold_i32(500, 0, 100, 1200, 200), 600);
        assert_eq!(scroll_drag_bottom_i32(500, 600, 100, 1200, 200), 0);
        assert_eq!(scroll_drag_bottom_i32(500, 600, -100, 1200, 200), 1200);
        assert_eq!(scroll_drag_bottom_i32(500, 600, 100, 1200, 0), 500);

        // Jump-to-pointer in inventory rows: a 198 px track over 36 rows, 6 in view.
        assert_eq!(scroll_centre_i32(99, 198, 36, 6), 15);
        assert_eq!(scroll_centre_i32(-5, 198, 36, 6), 0);
        assert_eq!(scroll_centre_i32(0, 198, 36, 6), 0);
        assert_eq!(scroll_centre_i32(198, 198, 36, 6), 30);
        assert_eq!(scroll_centre_i32(400, 198, 36, 6), 30);
    }

    /// Oracle: each window's own scrollbar arithmetic, transcribed expression for expression from the C# it would
    /// replace (`ChatWindow`, `DialogService`, `InventoryWindow`), against the shared `ScrollColumn` math.
    #[test]
    fn scroll_column_reproduces_each_window_bar() {
        use crate::ui::chrome::native_thumb_rect;
        // (y, track_h, view_h, content_h, off, native, bar_w, bottom) with pad 2, native floor 16, flat floor 24.
        let thumb = |y: f32, tr: f32, v: f32, c: f32, off: f32, native: bool, bw: f32, bottom: bool| {
            scroll_thumb_track_f32(y, tr, v, c, off, native, bw, 2.0, 16.0, 24.0, bottom)
        };

        // The shared column's own contract: a 240 px box over 1440 px, flat thumb floored at 24.
        assert_eq!(thumb(50.0, 240.0, 240.0, 1440.0, 0.0, false, 8.0, false), (true, 50.0, 40.0));
        assert_eq!(thumb(50.0, 240.0, 240.0, 1440.0, 1200.0, false, 8.0, false), (true, 250.0, 40.0));
        assert_eq!(scroll_track_h_f32(240.0, 0.0), 240.0);
        assert_eq!(scroll_top_offset_f32(300.0, 1440.0, 240.0, false), 300.0);
        assert_eq!(scroll_top_offset_f32(300.0, 1440.0, 240.0, true), 900.0);

        // Chat: bottom-anchored ScrollPx, a 14 px grip under a 200 px body, 1000 px of history.
        let (view, content, sp) = (200.0f32, 1000.0f32, 200.0f32);
        let track = scroll_track_h_f32(view, 14.0);
        assert_eq!(track, 186.0);
        let max_scroll = content - view;
        let mut chat_h = track * view / content;
        if chat_h < 24.0 {
            chat_h = 24.0;
        }
        let chat_top = 50.0 + (1.0 - sp / max_scroll) * (track - chat_h);
        let (vis, top, h) = thumb(50.0, track, view, content, sp, false, 8.0, true);
        assert!(vis);
        assert_eq!((top.to_bits(), h.to_bits()), (chat_top.to_bits(), chat_h.to_bits()));
        let (nvis, _, ny0, _, ny1) =
            native_thumb_rect(282.0, 50.0, 300.0, 50.0 + track, max_scroll - sp, view, content);
        let (vis, top, h) = thumb(50.0, track, view, content, sp, true, 18.0, true);
        assert!(vis && nvis);
        assert_eq!(top.to_bits(), ny0.to_bits());
        assert!((h - (ny1 - ny0)).abs() < 1e-3);
        let travel = track - chat_h;
        let chat_drag = (300.0f32 - (130.0f32 - 100.0) * max_scroll / travel).clamp(0.0, max_scroll);
        let drag = scroll_drag_move_ex_f32(300.0, 300.0, 100.0, 130.0, content, view, travel, true, true);
        assert_eq!(drag.to_bits(), chat_drag.to_bits());
        let held = scroll_drag_move_ex_f32(123.0, 300.0, 100.0, 130.0, content, view, 0.0, true, true);
        assert_eq!(held, 123.0);
        let up = scroll_mouse_wheel_anchored_f32(0.0, 0.0, content, view, 1, 3.0 * 18.0, false, true, 4.0);
        assert_eq!(up, (true, 54.0, 0.0));
        let down = scroll_mouse_wheel_anchored_f32(0.0, 0.0, content, view, -1, 3.0 * 18.0, false, true, 4.0);
        assert_eq!(down, (false, 0.0, 0.0));

        // Conversation window: top-anchored, a 16 px grip under a 300 px body, 900 px of replies.
        let (body, content, scroll) = (300.0f32, 900.0f32, 150.0f32);
        let track = scroll_track_h_f32(body, 16.0);
        assert_eq!(track, 284.0);
        let max_scroll = content - body;
        let dlg_h = track.min(24.0f32.max(track * body / content));
        let dlg_top = 80.0 + (scroll / max_scroll) * (track - dlg_h);
        let (vis, top, h) = thumb(80.0, track, body, content, scroll, false, 9.0, false);
        assert!(vis);
        assert_eq!((top.to_bits(), h.to_bits()), (dlg_top.to_bits(), dlg_h.to_bits()));
        let (nvis, _, ny0, _, ny1) = native_thumb_rect(482.0, 80.0, 500.0, 80.0 + track, scroll, body, content);
        let (vis, top, h) = thumb(80.0, track, body, content, scroll, true, 18.0, false);
        assert!(vis && nvis);
        assert_eq!(top.to_bits(), ny0.to_bits());
        assert!((h - (ny1 - ny0)).abs() < 1e-3);
        let dlg_travel = track - 2.0 * 18.0 - 2.0 * 2.0 - h;
        assert_eq!(scroll_travel_f32(track, h, true, 18.0, 2.0).to_bits(), dlg_travel.to_bits());
        let dlg_drag = (150.0f32 + (90.0f32 - 60.0) * max_scroll / dlg_travel).clamp(0.0, max_scroll);
        let drag = scroll_drag_move_ex_f32(150.0, 150.0, 60.0, 90.0, content, body, dlg_travel, false, true);
        assert_eq!(drag.to_bits(), dlg_drag.to_bits());
        let wheel = scroll_mouse_wheel_anchored_f32(scroll, 0.0, content, body, -1, 54.0, false, false, 4.0);
        assert_eq!(wheel, (true, 204.0, 0.0));

        // Inventory: rows, not px -- a 198 px track (6 rows of 33) over 36 rows, 6 in view, no flat thumb floor.
        let (y0, y1, view, total) = (100.0f32, 298.0f32, 6.0f32, 36.0f32);
        let max_rows = total - view;
        let centre = |py: f32, native: bool| scroll_centre_f32(py, y0, y1 - y0, view, total, native, 18.0, 2.0, 16.0);
        let inv_flat = ((150.5f32 - y0) / (y1 - y0).max(1.0) * total - view / 2.0).clamp(0.0, max_rows);
        assert_eq!(centre(150.5, false).to_bits(), inv_flat.to_bits());
        let (_, _, t0, _, t1) = native_thumb_rect(0.0, y0, 18.0, y1, 0.0, view, total);
        let (_, _, t_end, _, _) = native_thumb_rect(0.0, y0, 18.0, y1, max_rows, view, total);
        let inv_native = ((200.0f32 - (t1 - t0) / 2.0 - t0) / (t_end - t0) * max_rows).clamp(0.0, max_rows);
        assert_eq!(centre(200.0, true).to_bits(), inv_native.to_bits());
        assert_eq!(centre(90.0, true), 0.0);
        assert_eq!(centre(400.0, false), max_rows);
        let (vis, top, h) = scroll_thumb_track_f32(y0, y1 - y0, view, total, 12.0, false, 18.0, 2.0, 16.0, 0.0, false);
        let inv_ty0 = y0 + (y1 - y0) * 12.0 / total;
        let inv_ty1 = y0 + (y1 - y0) * ((12.0 + view) / total).min(1.0);
        assert!(vis && (top - inv_ty0).abs() < 1e-3 && (top + h - inv_ty1).abs() < 1e-3);
        // An arrow press glides one row with no residual cap; the glide rests within 0.005 of a row.
        assert_eq!(scroll_step_f32(0.0, 0.0, total, view, 1.0, true, f32::INFINITY), (true, 1.0, -1.0));
        assert_eq!(scroll_tick_smooth_snap_f32(0.004, 0.016, 18.0, 0.005), 0.0);
        assert!(scroll_tick_smooth_snap_f32(1.0, 0.016, 18.0, 0.005) > 0.005);
        assert_eq!(scroll_tick_smooth_snap_f32(0.4, 0.016, 18.0, 0.5), 0.0);

        // A negative step no longer panics on an inverted residual clamp.
        let (moved, off, _) =
            scroll_mouse_wheel_anchored_f32(0.0, 0.0, 1440.0, 240.0, 1, -24.0, true, false, 4.0);
        assert!(moved && off == 24.0);
    }
}
