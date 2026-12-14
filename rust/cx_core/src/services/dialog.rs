//! Verus-verified NPC dialog node classification, escape/key dispatch,
//! stock-panel handover gating, reply selectability, and animation scalars
//! (`managed/Services/Dialog/DialogService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Reply index sent with `isAbort = 1` when Escape leaves a conversation (`DialogService.AbortReply`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ABORT_REPLY: u32 = 0xFFFF_FFFF;

/// SDL keycode for Escape (`DialogService.EscapeKey`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ESCAPE_KEY: u32 = 0x1B;

/// SDL keycode for ASCII `'c'` (Ctrl+C copy).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_C: u32 = 0x63;

/// SDL keycode for ASCII `'0'`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_0: u32 = 0x30;

/// SDL keycodes for ASCII `'1'..='9'`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_1: u32 = 0x31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_9: u32 = 0x39;

/// Minimum/maximum dialog body height clamp (`DialogKnobs.MaxHMin` / `MaxHMax`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_H_MIN: i32 = 120;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_H_MAX: i32 = 1600;

/// What Escape does on the active node (`DialogService.NodeKind`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum NodeKind {
    #[default]
    Replies = 0,
    Continue = 1,
    EndDialog = 2,
}

/// Why CX cannot paint an arriving dialog node (`DialogService.PaintBlocked`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum PaintBlockReason {
    #[default]
    None = 0,
    NoGui = 1,
    NoModule = 2,
    NoAtlas = 3,
}

/// Escape reply payload computed by `escape_action`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EscapeAction {
    pub send: u8,
    pub is_abort: u8,
    pub _pad: [u8; 2],
    pub reply_index: u32,
}

/// Key dispatch decision returned by `classify_key`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum DialogKeyKind {
    #[default]
    PassThrough = 0,
    Escape = 1,
    Copy = 2,
    Swallow = 3,
    SelectReply = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DialogKeyAction {
    pub kind: u8,
    pub _pad: [u8; 3],
    pub reply_display_index: i32,
}

/// Dialog animation state (`DialogService.AdvanceAnim`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DialogAnimState {
    pub anim_clock_ms: i64,
    pub window_alpha: f32,
    pub content_alpha: f32,
    pub body_h: f32,
    pub last_open_gen: i32,
    pub last_content_gen: i32,
    pub anim_primed: u8,
    pub _pad: [u8; 3],
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExNodeKind(NodeKind);

#[verifier::external_type_specification]
pub struct ExPaintBlockReason(PaintBlockReason);

#[verifier::external_type_specification]
pub struct ExEscapeAction(EscapeAction);

#[verifier::external_type_specification]
pub struct ExDialogKeyKind(DialogKeyKind);

#[verifier::external_type_specification]
pub struct ExDialogKeyAction(DialogKeyAction);

} // verus!

impl Default for DialogAnimState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl DialogAnimState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            anim_clock_ms: 0,
            window_alpha: 0.0,
            content_alpha: 1.0,
            body_h: 0.0,
            last_open_gen: 0,
            last_content_gen: 0,
            anim_primed: 0,
            _pad: [0; 3],
        }
    }
}

/// Classify a dialog node from reply count and continue flag (`DialogService.OnShowReplies`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        num_replies <= 0 ==> r == NodeKind::EndDialog,
        (num_replies > 0 && continue_flag == 1) ==> r == NodeKind::Continue,
        (num_replies > 0 && continue_flag != 1) ==> r == NodeKind::Replies,
))]
pub const fn classify_node(num_replies: i32, continue_flag: i32) -> NodeKind {
    if num_replies <= 0 {
        NodeKind::EndDialog
    } else if continue_flag == 1 {
        NodeKind::Continue
    } else {
        NodeKind::Replies
    }
}

/// Number of leading replies that remain selectable (`DialogService.MakeReplies`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fresh =>
    requires
        num_replies >= 0,
    ensures
        0 <= fresh && fresh <= num_replies,
        num_old <= 0 ==> fresh == num_replies,
        num_old >= num_replies ==> fresh == 0,
        (0 < num_old && num_old < num_replies) ==> fresh == num_replies - num_old,
))]
pub const fn selectable_reply_count(num_replies: i32, num_old: i32) -> i32 {
    let old_clamped = if num_old < 0 { 0 } else { num_old };
    if old_clamped >= num_replies {
        0
    } else {
        num_replies - old_clamped
    }
}

/// Determine what `SendEscape` transmits on the current node (`DialogService.SendEscape`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        (node == NodeKind::Continue && has_first_reply) ==> (act.send == 1 && act.is_abort == 0 && act.reply_index == first_reply_index),
        (node == NodeKind::Continue && !has_first_reply) ==> act.send == 0,
        node == NodeKind::Replies ==> (act.send == 1 && act.is_abort == 1 && act.reply_index == ABORT_REPLY),
        node == NodeKind::EndDialog ==> act.send == 0,
))]
pub const fn escape_action(
    node: NodeKind,
    has_first_reply: bool,
    first_reply_index: u32,
) -> EscapeAction {
    match node {
        NodeKind::Continue => {
            if has_first_reply {
                EscapeAction {
                    send: 1,
                    is_abort: 0,
                    _pad: [0; 2],
                    reply_index: first_reply_index,
                }
            } else {
                EscapeAction {
                    send: 0,
                    is_abort: 0,
                    _pad: [0; 2],
                    reply_index: 0,
                }
            }
        }
        NodeKind::Replies => EscapeAction {
            send: 1,
            is_abort: 1,
            _pad: [0; 2],
            reply_index: ABORT_REPLY,
        },
        NodeKind::EndDialog => EscapeAction {
            send: 0,
            is_abort: 0,
            _pad: [0; 2],
            reply_index: 0,
        },
    }
}

/// Evaluate the stock-panel handover gate in priority order (`DialogService.PaintBlocked`).
/// `CGuiInGame::ToggleOff` (HUD hidden via H or cutscene mode) does not block CX's dialog.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        gui_null ==> r == PaintBlockReason::NoGui,
        (!gui_null && chat_window_null) ==> r == PaintBlockReason::NoModule,
        (!gui_null && !chat_window_null && !has_atlas) ==> r == PaintBlockReason::NoAtlas,
        (!gui_null && !chat_window_null && has_atlas) ==> r == PaintBlockReason::None,
))]
pub const fn paint_block_reason(
    gui_null: bool,
    chat_window_null: bool,
    has_atlas: bool,
) -> PaintBlockReason {
    if gui_null {
        PaintBlockReason::NoGui
    } else if chat_window_null {
        PaintBlockReason::NoModule
    } else if !has_atlas {
        PaintBlockReason::NoAtlas
    } else {
        PaintBlockReason::None
    }
}

/// Classify a key press while a dialog is up (`DialogService.HandleKey`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        !visible ==> act.kind == (DialogKeyKind::PassThrough as u8),
        (visible && sdl_key == ESCAPE_KEY) ==> act.kind == (DialogKeyKind::Escape as u8),
        (visible && sdl_key != ESCAPE_KEY && ctrl_held && sdl_key == KEY_C) ==> act.kind == (DialogKeyKind::Copy as u8),
        (visible && sdl_key != ESCAPE_KEY && !(ctrl_held && sdl_key == KEY_C) && !open) ==> act.kind == (DialogKeyKind::Swallow as u8),
        (visible && open && sdl_key == KEY_0 && !(ctrl_held && sdl_key == KEY_C)) ==> (
            act.kind == (DialogKeyKind::SelectReply as u8) && act.reply_display_index == 9
        ),
        (visible && open && sdl_key >= KEY_1 && sdl_key <= KEY_9) ==> (
            act.kind == (DialogKeyKind::SelectReply as u8)
            && act.reply_display_index == ((sdl_key - KEY_1) as i32)
            && 0 <= act.reply_display_index && act.reply_display_index <= 8
        ),
))]
pub const fn classify_key(visible: bool, open: bool, sdl_key: u32, ctrl_held: bool) -> DialogKeyAction {
    if !visible {
        return DialogKeyAction {
            kind: DialogKeyKind::PassThrough as u8,
            _pad: [0; 3],
            reply_display_index: -1,
        };
    }
    if sdl_key == ESCAPE_KEY {
        return DialogKeyAction {
            kind: DialogKeyKind::Escape as u8,
            _pad: [0; 3],
            reply_display_index: -1,
        };
    }
    if ctrl_held && sdl_key == KEY_C {
        return DialogKeyAction {
            kind: DialogKeyKind::Copy as u8,
            _pad: [0; 3],
            reply_display_index: -1,
        };
    }
    if !open {
        return DialogKeyAction {
            kind: DialogKeyKind::Swallow as u8,
            _pad: [0; 3],
            reply_display_index: -1,
        };
    }
    if sdl_key == KEY_0 {
        return DialogKeyAction {
            kind: DialogKeyKind::SelectReply as u8,
            _pad: [0; 3],
            reply_display_index: 9,
        };
    }
    if sdl_key >= KEY_1 && sdl_key <= KEY_9 {
        return DialogKeyAction {
            kind: DialogKeyKind::SelectReply as u8,
            _pad: [0; 3],
            reply_display_index: (sdl_key - KEY_1) as i32,
        };
    }
    DialogKeyAction {
        kind: DialogKeyKind::PassThrough as u8,
        _pad: [0; 3],
        reply_display_index: -1,
    }
}

/// Human-readable description of a non-zero `PaintBlockReason` matching `DialogService.PaintBlocked`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn paint_block_message(reason: PaintBlockReason) -> Option<&'static str> {
    match reason {
        PaintBlockReason::None => None,
        PaintBlockReason::NoGui => Some("no in-game GUI"),
        PaintBlockReason::NoModule => Some("no module loaded"),
        PaintBlockReason::NoAtlas => Some("no glyph sheet baked"),
    }
}

/// Advance the three dialog animation scalars (`DialogService.AdvanceAnim`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn advance_anim(
    state: &mut DialogAnimState,
    now_ms: i64,
    body_target: f32,
    open_gen: i32,
    content_gen: i32,
    win_target: f32,
    content_target: f32,
    anim_enabled: bool,
    fade_in_ms: f32,
    fade_out_ms: f32,
) {
    if open_gen != state.last_open_gen {
        state.last_open_gen = open_gen;
        state.window_alpha = 0.0;
        state.body_h = 0.0;
        state.anim_primed = 0;
    }
    if content_gen != state.last_content_gen {
        state.last_content_gen = content_gen;
        state.content_alpha = 0.0;
    }
    if !anim_enabled {
        state.window_alpha = win_target;
        state.content_alpha = content_target;
        state.body_h = body_target;
        state.anim_primed = 0;
        return;
    }
    if state.anim_primed == 0 {
        state.anim_primed = 1;
        state.anim_clock_ms = now_ms;
        return;
    }

    let dt_ms = now_ms - state.anim_clock_ms;
    state.anim_clock_ms = now_ms;
    if dt_ms > 0 {
        let s_in = if fade_in_ms > 1.0 {
            (dt_ms as f32) / fade_in_ms
        } else {
            1.0
        };
        let s_out = if fade_out_ms > 1.0 {
            (dt_ms as f32) / fade_out_ms
        } else {
            1.0
        };
        state.window_alpha = crate::services::nameplate::move_toward(
            state.window_alpha,
            win_target,
            if win_target >= state.window_alpha {
                s_in
            } else {
                s_out
            },
        );
        state.content_alpha = crate::services::nameplate::move_toward(
            state.content_alpha,
            content_target,
            if content_target >= state.content_alpha {
                s_in
            } else {
                s_out
            },
        );
        let tau = {
            let scaled = fade_in_ms * 0.4;
            if scaled > 20.0 { scaled } else { 20.0 }
        };
        let k = (1.0 - crate::services::sound::exp_f64(-(dt_ms as f64) / (tau as f64))) as f32;
        state.body_h += (body_target - state.body_h) * k;
        if (body_target - state.body_h).abs() < 0.5 {
            state.body_h = body_target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_classification_and_escape_rules() {
        assert_eq!(classify_node(0, 0), NodeKind::EndDialog);
        assert_eq!(classify_node(1, 1), NodeKind::Continue);
        assert_eq!(classify_node(2, 0), NodeKind::Replies);

        assert_eq!(selectable_reply_count(3, 1), 2);
        assert_eq!(selectable_reply_count(2, 2), 0);
        assert_eq!(selectable_reply_count(2, -5), 2);

        let e_cont = escape_action(NodeKind::Continue, true, 42);
        assert_eq!((e_cont.send, e_cont.is_abort, e_cont.reply_index), (1, 0, 42));
        let e_rep = escape_action(NodeKind::Replies, true, 42);
        assert_eq!(
            (e_rep.send, e_rep.is_abort, e_rep.reply_index),
            (1, 1, ABORT_REPLY)
        );
        let e_end = escape_action(NodeKind::EndDialog, true, 42);
        assert_eq!(e_end.send, 0);
    }

    #[test]
    fn paint_block_priority_and_keys() {
        assert_eq!(
            paint_block_reason(true, true, false),
            PaintBlockReason::NoGui
        );
        assert_eq!(
            paint_block_reason(false, true, false),
            PaintBlockReason::NoModule
        );
        assert_eq!(
            paint_block_reason(false, false, false),
            PaintBlockReason::NoAtlas
        );
        assert_eq!(
            paint_block_reason(false, false, true),
            PaintBlockReason::None
        );

        assert_eq!(
            classify_key(false, true, ESCAPE_KEY, false).kind,
            DialogKeyKind::PassThrough as u8
        );
        assert_eq!(
            classify_key(true, true, ESCAPE_KEY, false).kind,
            DialogKeyKind::Escape as u8
        );
        assert_eq!(
            classify_key(true, true, KEY_C, true).kind,
            DialogKeyKind::Copy as u8
        );
        assert_eq!(
            classify_key(true, false, KEY_1, false).kind,
            DialogKeyKind::Swallow as u8
        );
        let d0 = classify_key(true, true, KEY_0, false);
        assert_eq!(d0.kind, DialogKeyKind::SelectReply as u8);
        assert_eq!(d0.reply_display_index, 9);
        let d3 = classify_key(true, true, KEY_1 + 2, false);
        assert_eq!(d3.kind, DialogKeyKind::SelectReply as u8);
        assert_eq!(d3.reply_display_index, 2);
    }

    #[test]
    fn anim_lifecycle_matches_selfcheck() {
        let mut s = DialogAnimState {
            anim_clock_ms: 0,
            window_alpha: 1.0,
            content_alpha: 1.0,
            body_h: 999.0,
            last_open_gen: 0,
            last_content_gen: 0,
            anim_primed: 0,
            _pad: [0; 3],
        };
        advance_anim(&mut s, 1000, 300.0, 1, 1, 1.0, 1.0, true, 100.0, 100.0);
        assert_eq!((s.window_alpha, s.body_h, s.content_alpha), (0.0, 0.0, 0.0));
        advance_anim(&mut s, 1050, 300.0, 1, 1, 1.0, 1.0, true, 100.0, 100.0);
        assert!(s.window_alpha > 0.4 && s.window_alpha < 0.6);
        assert!(s.body_h > 50.0 && s.body_h < 300.0);
        advance_anim(&mut s, 1400, 300.0, 1, 1, 1.0, 1.0, true, 100.0, 100.0);
        assert_eq!((s.window_alpha, s.content_alpha), (1.0, 1.0));
        // Mid-conversation reply pick: content fades out, window stays at 1.
        advance_anim(&mut s, 1450, 120.0, 1, 1, 1.0, 0.0, true, 100.0, 100.0);
        assert!(s.content_alpha > 0.0 && s.content_alpha < 1.0);
        assert_eq!(s.window_alpha, 1.0);
        // New node while open: content restarts, window stays.
        s.body_h = 300.0;
        advance_anim(&mut s, 1500, 120.0, 1, 2, 1.0, 1.0, true, 100.0, 100.0);
        assert!(s.content_alpha < 1.0);
        assert_eq!(s.window_alpha, 1.0);
        assert!(s.body_h < 300.0 && s.body_h > 120.0);
        // Disabled -> snaps immediately.
        advance_anim(&mut s, 2000, 250.0, 1, 2, 1.0, 1.0, false, 100.0, 100.0);
        assert_eq!((s.window_alpha, s.body_h, s.content_alpha), (1.0, 250.0, 1.0));
    }
}
