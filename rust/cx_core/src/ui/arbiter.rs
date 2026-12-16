//! Verus-verified UI layer arbiter, ADR-0064 band ordering, input precedence, and chord gate logic
//! (`managed/Ui/UiHost.cs`, `Window.cs`, `UiInputService.cs`, `EscNui.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYER_UNDER_GUI: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYER_BELOW_NUI: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYER_ABOVE_NUI: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYER_POPUP: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYER_BIAS: i32 = 268_435_456; // 1 << 28

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INPUT_FOCUSED_CONTENT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INPUT_CHORD_CONSUMER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INPUT_GAMEPLAY_KEYBIND: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const POINTER_TAKEN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const POINTER_ENGINE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const POINTER_UNCLAIMED: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UI_CURSOR_ID: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_CURSOR: i32 = -1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_WIN_CLOSABLE: u32 = 0x8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_WIN_HIDDEN: u32 = 0x4000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_WIN_CLOSED: u32 = 0x8000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_WIN_MINIMIZED: u32 = 0x10000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_KEYS_DOWN: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JSON_PREFIX_LEN: usize = 12;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WIN_HIDDEN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WIN_MINIMIZED: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WIN_FOCUS_GAINED: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WIN_FOCUS_LOST: u8 = 13;

/// Focus transition caused by an `SDL_WINDOWEVENT` subtype: `-1` on focus loss / hide / minimize,
/// `+1` on focus gain, `0` for unrelated window events.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (kind == SDL_WIN_HIDDEN || kind == SDL_WIN_MINIMIZED || kind == SDL_WIN_FOCUS_LOST) ==> r == -1,
        kind == SDL_WIN_FOCUS_GAINED ==> r == 1,
        (kind != SDL_WIN_HIDDEN && kind != SDL_WIN_MINIMIZED && kind != SDL_WIN_FOCUS_LOST && kind != SDL_WIN_FOCUS_GAINED) ==> r == 0,
))]
pub const fn window_focus_transition(kind: u8) -> i8 {
    if kind == SDL_WIN_HIDDEN || kind == SDL_WIN_MINIMIZED || kind == SDL_WIN_FOCUS_LOST {
        -1
    } else if kind == SDL_WIN_FOCUS_GAINED {
        1
    } else {
        0
    }
}

/// Effective application keyboard focus combining event-tracked focus with live `SDL_GetKeyboardFocus`
/// once SDL has reported a focused window at least once (so headless Xvfb without a WM stays usable).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (tracked && (!seen_sdl_kb_focus || sdl_kb_focused)),
))]
pub const fn effective_app_focused(
    tracked: bool,
    seen_sdl_kb_focus: bool,
    sdl_kb_focused: bool,
) -> bool {
    tracked && (!seen_sdl_kb_focus || sdl_kb_focused)
}

#[derive(Clone, Debug)]
pub struct KeysDownSet {
    pub keys: [u32; MAX_KEYS_DOWN],
    pub len: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExKeysDownSet(KeysDownSet);

    pub open spec fn spec_band_order(band: u8, z: i32) -> int {
        (z as int) + ((band as int) - 1) * (LAYER_BIAS as int)
    }

    pub open spec fn spec_has_json_prefix(name: Seq<u8>) -> bool {
        name.len() >= 12
            && name[0] == b'J'
            && name[1] == b's'
            && name[2] == b'o'
            && name[3] == b'n'
            && name[4] == b'W'
            && name[5] == b'i'
            && name[6] == b'n'
            && name[7] == b'd'
            && name[8] == b'o'
            && name[9] == b'w'
            && name[10] == b':'
            && name[11] == b':'
    }

    pub open spec fn spec_key_slot(keys: Seq<u32>, i: int) -> u32 {
        keys[i]
    }

    pub open spec fn keys_down_wf(s: &KeysDownSet) -> bool {
        s.len <= MAX_KEYS_DOWN
            && forall|i: int, j: int|
                0 <= i < j < (s.len as int) ==>
                    #[trigger] spec_key_slot(s.keys@, i) != #[trigger] spec_key_slot(s.keys@, j)
    }

    pub open spec fn spec_keys_contains(s: &KeysDownSet, k: u32) -> bool {
        exists|i: int| 0 <= i < (s.len as int) && #[trigger] spec_key_slot(s.keys@, i) == k
    }

    /// Higher ADR-0064 bands strictly outrank lower bands whenever z stays within `[-LAYER_BIAS/4, LAYER_BIAS/4]`.
    pub proof fn lemma_band_dominates_z(b1: u8, b2: u8, z1: i32, z2: i32)
        requires
            b1 < b2,
            b2 <= LAYER_POPUP,
            -(LAYER_BIAS / 4) <= z1 <= (LAYER_BIAS / 4),
            -(LAYER_BIAS / 4) <= z2 <= (LAYER_BIAS / 4),
        ensures
            spec_band_order(b1, z1) < spec_band_order(b2, z2),
    {
    }
}

/// Effective whole-screen order matching `Window.Order` (`Z + ((int)Band - 1) * LayerBias`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        band <= LAYER_POPUP,
        -(LAYER_BIAS as i32) <= z && z <= (LAYER_BIAS as i32),
    ensures
        r as int == spec_band_order(band, z),
))]
pub const fn band_order(band: u8, z: i32) -> i64 {
    let zi = z as i64;
    let bias = LAYER_BIAS as i64;
    match band {
        0 => zi - bias,
        1 => zi,
        2 => zi + bias,
        _ => zi + bias + bias,
    }
}

/// Whether a window in `band` is covered when a NUI window covers the pointer.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (nui_covers && band < LAYER_ABOVE_NUI),
))]
pub const fn covered_by_nui(band: u8, nui_covers: bool) -> bool {
    nui_covers && band < LAYER_ABOVE_NUI
}

/// Whether a window drawn at `(layer, captures_pointer)` is over the engine's GUI panels (`UiHost.OverGuiAt`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (layer != LAYER_UNDER_GUI && captures_pointer),
))]
pub const fn over_gui_window(layer: u8, captures_pointer: bool) -> bool {
    layer != LAYER_UNDER_GUI && captures_pointer
}

/// Whether a CX window is asked ahead of the NUI/engine-GUI yield (the capture walk of `crate::ui::registry`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((captures_pointer && suppress_chords) || (band >= LAYER_ABOVE_NUI && hit)),
))]
pub const fn takes_before_nui(captures_pointer: bool, suppress_chords: bool, band: u8, hit: bool) -> bool {
    (captures_pointer && suppress_chords) || (band >= LAYER_ABOVE_NUI && hit)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        hi >= 0,
    ensures
        0 <= r <= hi,
))]
const fn clamp_i64_to_i32(v: i64, hi: i32) -> i32 {
    if v <= 0 {
        0
    } else if v >= hi as i64 {
        hi
    } else {
        v as i32
    }
}

/// Map SDL top-down window pixels into `CGuiMan` bottom-up pixels clamped to `[0, vp - 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        vp_w > 0,
        vp_h > 0,
    ensures
        0 <= r.0 && r.0 < vp_w,
        0 <= r.1 && r.1 < vp_h,
))]
pub const fn gui_pointer(mx: i32, my: i32, vp_w: i32, vp_h: i32) -> (i32, i32) {
    let gx = clamp_i64_to_i32(mx as i64, vp_w - 1);
    let gy = clamp_i64_to_i32((vp_h as i64) - (my as i64), vp_h - 1);
    (gx, gy)
}

/// Cursor id fold matching `UiInputService.CursorFor`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (held != NO_CURSOR) ==> r == held,
        (held == NO_CURSOR && over_ui && !target_mode) ==> r == UI_CURSOR_ID,
        (held == NO_CURSOR && (!over_ui || target_mode)) ==> r == id,
))]
pub const fn cursor_for(id: i32, over_ui: bool, target_mode: bool, held: i32) -> i32 {
    if held != NO_CURSOR {
        held
    } else if over_ui && !target_mode {
        UI_CURSOR_ID
    } else {
        id
    }
}

/// Escape precedence: engine keeps Esc when a stock modal, cutscene, or (with no CX keyboard owner)
/// engine-owned keyboard mode or active targeting cursor is up.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (stock_modal || cutscene || (!any_keyboard_owner && (engine_keyboard || targeting))),
))]
pub const fn stock_first(
    stock_modal: bool,
    cutscene: bool,
    any_keyboard_owner: bool,
    engine_keyboard: bool,
    targeting: bool,
) -> bool {
    stock_modal || cutscene || (!any_keyboard_owner && (engine_keyboard || targeting))
}

/// Whether a window in `band` sits on the CX-above-NUI side of the ADR-0064 Escape stack
/// (`AboveNui` and `Popup` answer Escape before server NUI windows).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (band >= LAYER_ABOVE_NUI),
))]
pub const fn esc_band_above_nui(band: u8) -> bool {
    band >= LAYER_ABOVE_NUI
}

/// Full environmental chord gate (`UiInputService.ChordGateClear`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (focused && !any_owner && !any_suppress && !nui_edit && !kb_mode && !native_dlg),
))]
pub const fn chord_gate_clear(
    focused: bool,
    any_owner: bool,
    any_suppress: bool,
    nui_edit: bool,
    kb_mode: bool,
    native_dlg: bool,
) -> bool {
    focused && !any_owner && !any_suppress && !nui_edit && !kb_mode && !native_dlg
}

/// Fixed three-tier input precedence (`UiHost.ResolveKey`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        any_owner ==> r == INPUT_FOCUSED_CONTENT,
        (!any_owner && has_chord) ==> r == INPUT_CHORD_CONSUMER,
        (!any_owner && !has_chord) ==> r == INPUT_GAMEPLAY_KEYBIND,
))]
pub const fn resolve_key_layer(any_owner: bool, has_chord: bool) -> u8 {
    if any_owner {
        INPUT_FOCUSED_CONTENT
    } else if has_chord {
        INPUT_CHORD_CONSUMER
    } else {
        INPUT_GAMEPLAY_KEYBIND
    }
}

/// True iff `TurnOffKeyboardModal` must run for a keyboard gate write (`off -> on` edge only).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (turning_on && !was_held),
))]
pub const fn should_turn_off_modal(was_held: bool, turning_on: bool) -> bool {
    turning_on && !was_held
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((flags & (NK_WIN_HIDDEN | NK_WIN_CLOSED | NK_WIN_MINIMIZED)) == 0),
))]
pub const fn nuklear_win_visible(flags: u32) -> bool {
    (flags & (NK_WIN_HIDDEN | NK_WIN_CLOSED | NK_WIN_MINIMIZED)) == 0
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_has_json_prefix(name@),
))]
pub fn has_json_window_prefix(name: &[u8]) -> bool {
    name.len() >= 12
        && name[0] == b'J'
        && name[1] == b's'
        && name[2] == b'o'
        && name[3] == b'n'
        && name[4] == b'W'
        && name[5] == b'i'
        && name[6] == b'n'
        && name[7] == b'd'
        && name[8] == b'o'
        && name[9] == b'w'
        && name[10] == b':'
        && name[11] == b':'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (
            ((flags & (NK_WIN_HIDDEN | NK_WIN_CLOSED | NK_WIN_MINIMIZED)) == 0)
                && ((flags & NK_WIN_CLOSABLE) != 0)
                && spec_has_json_prefix(name@)
        ),
))]
pub fn nuklear_win_closable(flags: u32, name: &[u8]) -> bool {
    nuklear_win_visible(flags) && (flags & NK_WIN_CLOSABLE) != 0 && has_json_window_prefix(name)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn point_in_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn rects_overlap(ax: f32, ay: f32, aw: f32, ah: f32, bx: f32, by: f32, bw: f32, bh: f32) -> bool {
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        keys_down_wf(&r),
        r.len == 0,
))]
pub const fn keys_down_new() -> KeysDownSet {
    KeysDownSet {
        keys: [0u32; MAX_KEYS_DOWN],
        len: 0,
    }
}

impl Default for KeysDownSet {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        keys_down_new()
    }
}

impl KeysDownSet {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        keys_down_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            keys_down_wf(self),
        ensures
            match r {
                Some(idx) => (idx as usize) < self.len && self.keys@[idx as int] == key,
                None => !spec_keys_contains(self, key),
            }
    ))]
    pub fn find_index(&self, key: u32) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.len,
                    keys_down_wf(self),
                    forall|k: int| 0 <= k < (i as int) ==> #[trigger] spec_key_slot(self.keys@, k) != key,
                ]);
                verus_builtin::decreases(self.len - i);
            });
            if self.keys[i] == key {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            keys_down_wf(self),
        ensures
            r == spec_keys_contains(self, key),
    ))]
    pub fn contains(&self, key: u32) -> bool {
        if let Some(_idx) = self.find_index(key) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(spec_key_slot(self.keys@, _idx as int) == key);
            }
            true
        } else {
            false
        }
    }

    /// Record a key press; returns `true` iff `key` was newly pressed (auto-repeat gate).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            keys_down_wf(old(self)),
        ensures
            keys_down_wf(final(self)),
            spec_keys_contains(old(self), key) ==> (!r && final(self).len == old(self).len && final(self).keys@ == old(self).keys@),
            (!spec_keys_contains(old(self), key) && old(self).len < MAX_KEYS_DOWN) ==> {
                &&& r
                &&& final(self).len == old(self).len + 1
                &&& spec_keys_contains(final(self), key)
            },
            (!spec_keys_contains(old(self), key) && old(self).len == MAX_KEYS_DOWN) ==> !r,
    ))]
    pub fn press(&mut self, key: u32) -> bool {
        if self.contains(key) || self.len >= MAX_KEYS_DOWN {
            return false;
        }
        let idx = self.len;
        self.keys[idx] = key;
        self.len = idx + 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_key_slot(self.keys@, idx as int) == key);
            assert forall|i: int, j: int| 0 <= i < j < (self.len as int)
                implies spec_key_slot(self.keys@, i) != spec_key_slot(self.keys@, j) by {
                if j == (idx as int) {
                    assert(spec_key_slot(old(self).keys@, i) != key);
                } else {
                    assert(spec_key_slot(self.keys@, i) == spec_key_slot(old(self).keys@, i));
                    assert(spec_key_slot(self.keys@, j) == spec_key_slot(old(self).keys@, j));
                }
            };
        }
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            keys_down_wf(old(self)),
        ensures
            keys_down_wf(final(self)),
            !spec_keys_contains(final(self), key),
    ))]
    pub fn release(&mut self, key: u32) {
        if let Some(idx) = self.find_index(key) {
            let last = self.len - 1;
            let last_key = self.keys[last];
            if idx != last {
                self.keys[idx] = last_key;
            }
            self.len = last;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|i: int, j: int| 0 <= i < j < (self.len as int)
                    implies spec_key_slot(self.keys@, i) != spec_key_slot(self.keys@, j) by {
                    if i == (idx as int) {
                        assert(spec_key_slot(self.keys@, i) == spec_key_slot(old(self).keys@, last as int));
                        assert(spec_key_slot(self.keys@, j) == spec_key_slot(old(self).keys@, j));
                    } else if j == (idx as int) {
                        assert(spec_key_slot(self.keys@, i) == spec_key_slot(old(self).keys@, i));
                        assert(spec_key_slot(self.keys@, j) == spec_key_slot(old(self).keys@, last as int));
                    } else {
                        assert(spec_key_slot(self.keys@, i) == spec_key_slot(old(self).keys@, i));
                        assert(spec_key_slot(self.keys@, j) == spec_key_slot(old(self).keys@, j));
                    }
                };
                assert(!spec_keys_contains(self, key)) by {
                    if spec_keys_contains(self, key) {
                        let k = choose|k: int| 0 <= k < (self.len as int) && spec_key_slot(self.keys@, k) == key;
                        if k == (idx as int) {
                            assert(spec_key_slot(old(self).keys@, last as int) == spec_key_slot(old(self).keys@, idx as int));
                        } else {
                            assert(spec_key_slot(old(self).keys@, k) == spec_key_slot(old(self).keys@, idx as int));
                        }
                    }
                };
            }
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            keys_down_wf(old(self)),
        ensures
            keys_down_wf(final(self)),
            final(self).len == 0,
    ))]
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_order_and_predicates() {
        assert!(band_order(LAYER_BELOW_NUI, 1000) < band_order(LAYER_ABOVE_NUI, -1000));
        assert!(band_order(LAYER_ABOVE_NUI, 100) < band_order(LAYER_POPUP, 0));
        assert!(covered_by_nui(LAYER_BELOW_NUI, true));
        assert!(!covered_by_nui(LAYER_ABOVE_NUI, true));
        assert!(over_gui_window(LAYER_BELOW_NUI, true));
        assert!(!over_gui_window(LAYER_UNDER_GUI, true));
        assert!(takes_before_nui(true, true, LAYER_BELOW_NUI, false));
        assert!(takes_before_nui(false, false, LAYER_ABOVE_NUI, true));
        assert!(!takes_before_nui(false, false, LAYER_ABOVE_NUI, false));

        assert_eq!(gui_pointer(-5, 999, 800, 600), (0, 0));
        assert_eq!(gui_pointer(900, -10, 800, 600), (799, 599));
        assert_eq!(gui_pointer(100, 150, 800, 600), (100, 450));

        assert_eq!(cursor_for(7, true, false, NO_CURSOR), UI_CURSOR_ID);
        assert_eq!(cursor_for(7, true, true, NO_CURSOR), 7);
        assert_eq!(cursor_for(7, true, false, 42), 42);

        assert!(stock_first(true, false, false, false, false));
        assert!(stock_first(false, true, false, false, false));
        assert!(stock_first(false, false, false, true, false));
        assert!(stock_first(false, false, false, false, true));
        assert!(!stock_first(false, false, true, true, true));
        assert!(!stock_first(false, false, false, false, false));
        assert!(!esc_band_above_nui(LAYER_UNDER_GUI));
        assert!(!esc_band_above_nui(LAYER_BELOW_NUI));
        assert!(esc_band_above_nui(LAYER_ABOVE_NUI));
        assert!(esc_band_above_nui(LAYER_POPUP));
    }

    #[test]
    fn nuklear_and_keys_down_set() {
        assert!(nuklear_win_visible(0));
        assert!(!nuklear_win_visible(NK_WIN_HIDDEN));
        assert!(nuklear_win_closable(NK_WIN_CLOSABLE, b"JsonWindow::quest"));
        assert!(!nuklear_win_closable(NK_WIN_CLOSABLE | NK_WIN_CLOSED, b"JsonWindow::quest"));
        assert!(!nuklear_win_closable(NK_WIN_CLOSABLE, b"panel0"));

        let mut kd = keys_down_new();
        assert!(kd.press(0x1B));
        assert!(!kd.press(0x1B));
        assert!(kd.contains(0x1B));
        assert!(kd.press(0x31));
        kd.release(0x1B);
        assert!(!kd.contains(0x1B));
        assert!(kd.contains(0x31));
        assert!(kd.press(0x1B));
        kd.clear();
        assert!(!kd.contains(0x31));
    }

    #[test]
    fn window_focus_transitions_and_effective_focus() {
        assert_eq!(window_focus_transition(SDL_WIN_HIDDEN), -1);
        assert_eq!(window_focus_transition(SDL_WIN_MINIMIZED), -1);
        assert_eq!(window_focus_transition(SDL_WIN_FOCUS_LOST), -1);
        assert_eq!(window_focus_transition(SDL_WIN_FOCUS_GAINED), 1);
        assert_eq!(window_focus_transition(3), 0); // EXPOSED

        assert!(effective_app_focused(true, false, false));
        assert!(effective_app_focused(true, true, true));
        assert!(!effective_app_focused(true, true, false));
        assert!(!effective_app_focused(false, false, true));
        assert!(!effective_app_focused(false, true, true));
    }
}
