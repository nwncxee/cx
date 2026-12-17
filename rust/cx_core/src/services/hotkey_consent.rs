//! Verus-verified hotkey consent modal state machine and layout geometry
//! (`managed/Services/Hotkeys/HotkeyConsent.cs`).
//!
//! Proves fail-closed modal interaction invariants:
//! - A closed modal never emits `OUTCOME_ALLOW` or `OUTCOME_DENY`.
//! - Only a left mouse press and release on `BTN_YES` produces `OUTCOME_ALLOW`.
//! - Pressing Escape closes the modal and produces `OUTCOME_DENY`; no other key confirms or denies.
//! - Focus loss clears any held button press without closing or confirming.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::scalar::{clamp_f32, max_f32, min_f32, round_ties_even_f32};

/// No button targeted.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BTN_NONE: u8 = 0;
/// Primary confirm button ("Yes").
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BTN_YES: u8 = 1;
/// Deny button ("No").
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BTN_NO: u8 = 2;
/// Header close button ("x", equivalent to deny).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BTN_CLOSE: u8 = 3;

/// Interaction produced no decision yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_NONE: u8 = 0;
/// Player explicitly allowed the proposed hotkeys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_ALLOW: u8 = 1;
/// Player denied or dismissed the prompt.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_DENY: u8 = 2;

/// SDL left mouse button id (`SDL_BUTTON_LEFT`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_BUTTON_LEFT: i32 = 1;
/// SDL Escape keycode (`SDLK_ESCAPE`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDLK_ESCAPE: u32 = 0x1B;

/// Screen-space rectangle (`[x0, x1] x [y0, y1]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConsentRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// Text wrap widths derived from the viewport and font line height before wrapping.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConsentTextWidths {
    pub card_w: f32,
    pub body_w: f32,
    pub key_w: f32,
}

/// Full geometry of the centered hotkey consent modal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConsentLayout {
    pub card: ConsentRect,
    pub header: ConsentRect,
    pub well: ConsentRect,
    pub footer: ConsentRect,
    pub yes_btn: ConsentRect,
    pub no_btn: ConsentRect,
    pub close_btn: ConsentRect,
    pub pad_x: f32,
    pub pad_y: f32,
    pub well_pad_x: f32,
    pub well_pad_y: f32,
    pub intro_y: f32,
    pub intro_step: f32,
    pub key_y: f32,
    pub key_step: f32,
    pub question_y: f32,
    pub visible_key_lines: u32,
}

/// Interactive state of the hotkey consent modal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsentModalState {
    pub open: u8,
    pub hover_btn: u8,
    pub press_btn: u8,
    pub _pad: u8,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExConsentModalState(ConsentModalState);
}

/// Open the modal and reset pointer hover/press tracking.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).open == 1,
        final(state).hover_btn == BTN_NONE,
        final(state).press_btn == BTN_NONE,
))]
pub fn consent_open(state: &mut ConsentModalState) {
    state.open = 1;
    state.hover_btn = BTN_NONE;
    state.press_btn = BTN_NONE;
    state._pad = 0;
}

/// Close the modal and clear all pointer tracking.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).open == 0,
        final(state).hover_btn == BTN_NONE,
        final(state).press_btn == BTN_NONE,
))]
pub fn consent_close(state: &mut ConsentModalState) {
    state.open = 0;
    state.hover_btn = BTN_NONE;
    state.press_btn = BTN_NONE;
    state._pad = 0;
}

/// Window focus loss: cancel any held press without closing or deciding.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).open == old(state).open,
        final(state).press_btn == BTN_NONE,
))]
pub fn consent_focus_lost(state: &mut ConsentModalState) {
    state.press_btn = BTN_NONE;
}

/// Apply pointer motion hit result (`BTN_*`). Returns true when the modal is open and consumes motion.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        old(state).open == 0 ==> (!r && final(state).open == 0),
        old(state).open != 0 ==> (r && final(state).open == old(state).open && final(state).hover_btn == hit_btn),
))]
pub fn consent_step_motion(state: &mut ConsentModalState, hit_btn: u8) -> bool {
    if state.open == 0 {
        return false;
    }
    state.hover_btn = hit_btn;
    true
}

/// Apply a mouse press/release over `hit_btn` (`BTN_*`). Returns `OUTCOME_NONE`, `OUTCOME_ALLOW`, or `OUTCOME_DENY`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        old(state).open == 0 ==> (r == OUTCOME_NONE && final(state).open == 0),
        r == OUTCOME_ALLOW ==> (
            old(state).open != 0
            && !down
            && button == SDL_BUTTON_LEFT
            && old(state).press_btn == BTN_YES
            && hit_btn == BTN_YES
            && final(state).open == 0
        ),
        r == OUTCOME_DENY ==> (
            old(state).open != 0
            && !down
            && button == SDL_BUTTON_LEFT
            && ((old(state).press_btn == BTN_NO && hit_btn == BTN_NO)
                || (old(state).press_btn == BTN_CLOSE && hit_btn == BTN_CLOSE))
            && final(state).open == 0
        ),
        (old(state).open != 0 && down) ==> (r == OUTCOME_NONE && final(state).open == old(state).open),
))]
pub fn consent_step_button(
    state: &mut ConsentModalState,
    down: bool,
    button: i32,
    hit_btn: u8,
) -> u8 {
    if state.open == 0 {
        return OUTCOME_NONE;
    }
    state.hover_btn = hit_btn;
    if button != SDL_BUTTON_LEFT {
        return OUTCOME_NONE;
    }
    if down {
        state.press_btn = hit_btn;
        return OUTCOME_NONE;
    }
    let pressed = state.press_btn;
    state.press_btn = BTN_NONE;
    if pressed == BTN_YES && hit_btn == BTN_YES {
        consent_close(state);
        OUTCOME_ALLOW
    } else if (pressed == BTN_NO && hit_btn == BTN_NO)
        || (pressed == BTN_CLOSE && hit_btn == BTN_CLOSE)
    {
        consent_close(state);
        OUTCOME_DENY
    } else {
        OUTCOME_NONE
    }
}

/// Apply a key press while the modal is open. Only `SDLK_ESCAPE` denies and closes; no key ever confirms.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r != OUTCOME_ALLOW,
        old(state).open == 0 ==> (r == OUTCOME_NONE && final(state).open == 0),
        (old(state).open != 0 && sdl_key == SDLK_ESCAPE) ==> (r == OUTCOME_DENY && final(state).open == 0),
        (old(state).open != 0 && sdl_key != SDLK_ESCAPE) ==> (r == OUTCOME_NONE && final(state).open == old(state).open),
))]
pub fn consent_step_key(state: &mut ConsentModalState, sdl_key: u32) -> u8 {
    if state.open == 0 {
        return OUTCOME_NONE;
    }
    if sdl_key == SDLK_ESCAPE {
        consent_close(state);
        return OUTCOME_DENY;
    }
    OUTCOME_NONE
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn rect_contains(r: ConsentRect, px: f32, py: f32) -> bool {
    px >= r.x0 && px <= r.x1 && py >= r.y0 && py <= r.y1
}

/// Hit-test a pointer position against the modal's interactive buttons.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn consent_hit_button(layout: &ConsentLayout, px: f32, py: f32) -> u8 {
    if rect_contains(layout.yes_btn, px, py) {
        BTN_YES
    } else if rect_contains(layout.no_btn, px, py) {
        BTN_NO
    } else if rect_contains(layout.close_btn, px, py) {
        BTN_CLOSE
    } else {
        BTN_NONE
    }
}

/// Compute card and text wrap widths from viewport size, scale, and body line height.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn consent_text_widths(vp_w: f32, scale: f32, line_h: f32) -> ConsentTextWidths {
    let vw = max_f32(vp_w, 280.0);
    let sc = max_f32(scale, 1.0);
    let em = if line_h > 0.0 { line_h } else { 18.0 * sc };
    let margin = round_ties_even_f32(24.0 * sc);
    let avail_w = max_f32(240.0, vw - 2.0 * margin);
    let min_w = min_f32(340.0 * sc, avail_w);
    let card_w = round_ties_even_f32(clamp_f32(460.0 * sc, min_w, avail_w));
    let pad_x = round_ties_even_f32(1.0 * em);
    let well_pad_x = round_ties_even_f32(0.65 * em);
    let body_w = max_f32(120.0, card_w - 2.0 * pad_x);
    let key_w = max_f32(96.0, body_w - 2.0 * well_pad_x);
    ConsentTextWidths {
        card_w,
        body_w,
        key_w,
    }
}

/// Compute the centered hotkey consent modal layout, clamping to viewport margins.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn consent_layout(
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    line_h: f32,
    intro_lines: u32,
    key_lines: u32,
    yes_text_w: f32,
    no_text_w: f32,
) -> ConsentLayout {
    let vw = max_f32(vp_w, 280.0);
    let vh = max_f32(vp_h, 220.0);
    let sc = max_f32(scale, 1.0);
    let em = if line_h > 0.0 { line_h } else { 18.0 * sc };
    let margin = round_ties_even_f32(24.0 * sc);
    let widths = consent_text_widths(vw, sc, em);
    let card_w = widths.card_w;
    let pad_x = round_ties_even_f32(1.0 * em);
    let pad_y = round_ties_even_f32(0.85 * em);
    let well_pad_x = round_ties_even_f32(0.65 * em);
    let well_pad_y = round_ties_even_f32(0.50 * em);
    let gap = round_ties_even_f32(0.65 * em);

    let header_h = round_ties_even_f32(1.85 * em);
    let btn_h = round_ties_even_f32(1.80 * em);
    let footer_h = round_ties_even_f32(btn_h + 0.90 * em);
    let intro_step = round_ties_even_f32(em * 1.25);
    let key_step = round_ties_even_f32(em * 1.30);

    let intro_count = if intro_lines == 0 { 1 } else { intro_lines };
    let raw_key_count = if key_lines == 0 { 1 } else { key_lines };
    let intro_h = (intro_count as f32) * intro_step;
    let question_h = round_ties_even_f32(em * 1.15);

    let max_card_h = max_f32(header_h + footer_h + 90.0, vh - 2.0 * margin);
    let fixed_h = header_h + pad_y + intro_h + gap + 2.0 * well_pad_y + gap + question_h + pad_y + footer_h;
    let max_well_inner = max_f32(key_step, max_card_h - fixed_h);
    let max_key_lines = max_f32(1.0, (max_well_inner / key_step) as u32 as f32) as u32;
    let visible_key_lines = if raw_key_count <= max_key_lines {
        raw_key_count
    } else {
        max_key_lines
    };
    let well_h = (visible_key_lines as f32) * key_step + 2.0 * well_pad_y;

    let card_h = round_ties_even_f32(min_f32(
        max_card_h,
        header_h + pad_y + intro_h + gap + well_h + gap + question_h + pad_y + footer_h,
    ));

    let x0 = round_ties_even_f32((vw - card_w) * 0.5);
    let y0 = round_ties_even_f32((vh - card_h) * 0.5);
    let x1 = x0 + card_w;
    let y1 = y0 + card_h;

    let close_pad = round_ties_even_f32(4.0 * sc);
    let close_size = max_f32(16.0, round_ties_even_f32(header_h - 2.0 * close_pad));
    let close_x1 = x1 - round_ties_even_f32(6.0 * sc);
    let close_x0 = close_x1 - close_size;
    let close_y0 = y0 + round_ties_even_f32((header_h - close_size) * 0.5);
    let close_y1 = close_y0 + close_size;

    let intro_y = y0 + header_h + pad_y;
    let well_y0 = intro_y + intro_h + gap;
    let well_y1 = well_y0 + well_h;
    let key_y = well_y0 + well_pad_y;
    let question_y = well_y1 + gap;

    let footer_y0 = y1 - footer_h;
    let btn_pad_x = round_ties_even_f32(1.10 * em);
    let btn_gap = round_ties_even_f32(0.85 * em);
    let min_btn_w = round_ties_even_f32(96.0 * sc);
    let max_each_btn_w = max_f32(64.0, (card_w - 2.0 * pad_x - btn_gap) * 0.5);
    let want_w = max_f32(
        min_btn_w,
        max_f32(yes_text_w, no_text_w) + 2.0 * btn_pad_x,
    );
    let btn_w = round_ties_even_f32(min_f32(want_w, max_each_btn_w));
    let pair_w = 2.0 * btn_w + btn_gap;
    let yes_x0 = round_ties_even_f32(x0 + (card_w - pair_w) * 0.5);
    let yes_x1 = yes_x0 + btn_w;
    let no_x0 = yes_x1 + btn_gap;
    let no_x1 = no_x0 + btn_w;
    let btn_y0 = round_ties_even_f32(footer_y0 + (footer_h - btn_h) * 0.5);
    let btn_y1 = btn_y0 + btn_h;

    ConsentLayout {
        card: ConsentRect { x0, y0, x1, y1 },
        header: ConsentRect {
            x0,
            y0,
            x1,
            y1: y0 + header_h,
        },
        well: ConsentRect {
            x0: x0 + pad_x,
            y0: well_y0,
            x1: x1 - pad_x,
            y1: well_y1,
        },
        footer: ConsentRect {
            x0,
            y0: footer_y0,
            x1,
            y1,
        },
        yes_btn: ConsentRect {
            x0: yes_x0,
            y0: btn_y0,
            x1: yes_x1,
            y1: btn_y1,
        },
        no_btn: ConsentRect {
            x0: no_x0,
            y0: btn_y0,
            x1: no_x1,
            y1: btn_y1,
        },
        close_btn: ConsentRect {
            x0: close_x0,
            y0: close_y0,
            x1: close_x1,
            y1: close_y1,
        },
        pad_x,
        pad_y,
        well_pad_x,
        well_pad_y,
        intro_y,
        intro_step,
        key_y,
        key_step,
        question_y,
        visible_key_lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_modal_never_decides() {
        let mut s = ConsentModalState::default();
        assert!(!consent_step_motion(&mut s, BTN_YES));
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(consent_step_key(&mut s, SDLK_ESCAPE), OUTCOME_NONE);
        assert_eq!(s.open, 0);
    }

    #[test]
    fn yes_requires_left_press_and_release_inside_yes() {
        let mut s = ConsentModalState::default();
        consent_open(&mut s);

        // Right-click on Yes does nothing.
        assert_eq!(consent_step_button(&mut s, true, 3, BTN_YES), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, 3, BTN_YES), OUTCOME_NONE);
        assert_eq!(s.open, 1);

        // Press Yes, drag off to backdrop, release -> cancels without allowing.
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_NONE), OUTCOME_NONE);
        assert_eq!(s.open, 1);

        // Press backdrop, release on Yes -> does not allow.
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_NONE), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(s.open, 1);

        // Press Yes, lose focus, release on Yes -> does not allow.
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        consent_focus_lost(&mut s);
        assert_eq!(s.open, 1);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(s.open, 1);

        // Clean press + release on Yes -> allows and closes.
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_YES), OUTCOME_ALLOW);
        assert_eq!(s.open, 0);
    }

    #[test]
    fn no_close_and_escape_deny_while_enter_and_space_do_not_confirm() {
        let mut s = ConsentModalState::default();
        consent_open(&mut s);

        // Enter (0x0D) and Space (0x20) never confirm or dismiss.
        assert_eq!(consent_step_key(&mut s, 0x0D), OUTCOME_NONE);
        assert_eq!(consent_step_key(&mut s, 0x20), OUTCOME_NONE);
        assert_eq!(s.open, 1);

        // Escape denies and closes.
        assert_eq!(consent_step_key(&mut s, SDLK_ESCAPE), OUTCOME_DENY);
        assert_eq!(s.open, 0);

        // No button denies.
        consent_open(&mut s);
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_NO), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_NO), OUTCOME_DENY);
        assert_eq!(s.open, 0);

        // Header close button denies.
        consent_open(&mut s);
        assert_eq!(consent_step_button(&mut s, true, SDL_BUTTON_LEFT, BTN_CLOSE), OUTCOME_NONE);
        assert_eq!(consent_step_button(&mut s, false, SDL_BUTTON_LEFT, BTN_CLOSE), OUTCOME_DENY);
        assert_eq!(s.open, 0);
    }

    #[test]
    fn layout_centers_and_keeps_buttons_inside_footer_and_disjoint() {
        for &(vw, vh, sc) in &[(1280.0, 720.0, 1.0), (1920.0, 1080.0, 1.5), (640.0, 480.0, 1.0), (800.0, 600.0, 2.0)] {
            let l = consent_layout(vw, vh, sc, 18.0 * sc, 2, 3, 40.0 * sc, 36.0 * sc);
            assert!(l.card.x0 >= 0.0 && l.card.y0 >= 0.0);
            assert!(l.card.x1 <= vw && l.card.y1 <= vh);
            assert!(l.yes_btn.x0 >= l.card.x0 && l.yes_btn.x1 < l.no_btn.x0);
            assert!(l.no_btn.x1 <= l.card.x1);
            assert!(l.yes_btn.y0 >= l.footer.y0 && l.yes_btn.y1 <= l.footer.y1);
            assert!(l.no_btn.y0 >= l.footer.y0 && l.no_btn.y1 <= l.footer.y1);
            assert_eq!(
                consent_hit_button(&l, (l.yes_btn.x0 + l.yes_btn.x1) * 0.5, (l.yes_btn.y0 + l.yes_btn.y1) * 0.5),
                BTN_YES
            );
            assert_eq!(
                consent_hit_button(&l, (l.no_btn.x0 + l.no_btn.x1) * 0.5, (l.no_btn.y0 + l.no_btn.y1) * 0.5),
                BTN_NO
            );
            assert_eq!(
                consent_hit_button(&l, (l.close_btn.x0 + l.close_btn.x1) * 0.5, (l.close_btn.y0 + l.close_btn.y1) * 0.5),
                BTN_CLOSE
            );
            assert_eq!(consent_hit_button(&l, 4.0, 4.0), BTN_NONE);
        }
    }

    #[test]
    fn layout_caps_huge_key_list_to_viewport() {
        let l = consent_layout(1024.0, 600.0, 1.0, 18.0, 2, 200, 40.0, 36.0);
        assert!(l.card.y0 >= 0.0 && l.card.y1 <= 600.0);
        assert!(l.visible_key_lines >= 1 && l.visible_key_lines < 200);
    }
}
