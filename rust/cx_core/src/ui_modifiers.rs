//! Verus-verified engine modifier latch (`managed/Ui/EngineModifiers.cs`).
//!
//! Keeps the engine's held Shift/Ctrl and stock quickbar row accurate when key events are dropped
//! while text inputs own the keyboard, and falls back to SDL live state after focus loss.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KMOD_SHIFT: i32 = 0x0003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KMOD_CTRL: i32 = 0x00C0;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyModsState {
    pub mods: i32,
    pub bar_stale: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettleResult {
    pub changed: bool,
    pub shift: i32,
    pub ctrl: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExKeyModsState(KeyModsState);

    #[verifier::external_type_specification]
    pub struct ExSettleResult(SettleResult);

    pub open spec fn spec_has_shift(sdl_mods: i32) -> bool {
        (sdl_mods & KMOD_SHIFT) != 0
    }

    pub open spec fn spec_has_ctrl(sdl_mods: i32) -> bool {
        (sdl_mods & KMOD_CTRL) != 0
    }

    pub open spec fn spec_current_mods(last_key_mods: i32, sdl_mods_now: i32) -> i32 {
        if last_key_mods >= 0 { last_key_mods } else { sdl_mods_now }
    }
}

/// Normalize Shift/Ctrl slots to `{0, 1}` against `sdl_mods`; returns `changed == true` iff either changed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.shift == if spec_has_shift(sdl_mods) { 1i32 } else { 0i32 },
        r.ctrl == if spec_has_ctrl(sdl_mods) { 1i32 } else { 0i32 },
        r.changed == (shift != r.shift || ctrl != r.ctrl),
))]
pub fn settle(shift: i32, ctrl: i32, sdl_mods: i32) -> SettleResult {
    let s = if (sdl_mods & KMOD_SHIFT) != 0 { 1 } else { 0 };
    let c = if (sdl_mods & KMOD_CTRL) != 0 { 1 } else { 0 };
    let changed = shift != s || ctrl != c;
    SettleResult {
        changed,
        shift: s,
        ctrl: c,
    }
}

/// Choose the last key event's modifiers when valid (`>= 0`), or live SDL state before the first key / after blur.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_current_mods(last_key_mods, sdl_mods_now),
))]
pub const fn current_mods(last_key_mods: i32, sdl_mods_now: i32) -> i32 {
    if last_key_mods >= 0 { last_key_mods } else { sdl_mods_now }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.mods == -1i32,
        !r.bar_stale,
))]
pub const fn key_mods_new() -> KeyModsState {
    KeyModsState {
        mods: -1,
        bar_stale: false,
    }
}

impl Default for KeyModsState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        key_mods_new()
    }
}

impl KeyModsState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        key_mods_new()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).mods == -1i32,
            final(self).bar_stale == old(self).bar_stale,
    ))]
    pub fn focus_lost(&mut self) {
        self.mods = -1;
    }

    /// Track whether a quickbar row redraw is owed, emitting `true` once keyboard mode drops.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).mods == old(self).mods,
            (keyboard_mode || !(old(self).bar_stale || changed)) ==> {
                &&& !r
                &&& final(self).bar_stale == (old(self).bar_stale || changed)
            },
            (!keyboard_mode && (old(self).bar_stale || changed)) ==> {
                &&& r
                &&& !final(self).bar_stale
            },
    ))]
    pub fn owe(&mut self, changed: bool, keyboard_mode: bool) -> bool {
        self.bar_stale = self.bar_stale || changed;
        if keyboard_mode || !self.bar_stale {
            return false;
        }
        self.bar_stale = false;
        true
    }

    /// Process a key event: notes `mods`, settles Shift/Ctrl only when `dropped`, returns `(redraw_bar, shift, ctrl)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).mods == mods,
            dropped ==> {
                &&& r.shift == if spec_has_shift(mods) { 1i32 } else { 0i32 }
                &&& r.ctrl == if spec_has_ctrl(mods) { 1i32 } else { 0i32 }
                &&& !r.changed
            },
            !dropped ==> {
                &&& r.shift == shift
                &&& r.ctrl == ctrl
                &&& r.changed == old(self).bar_stale
                &&& !final(self).bar_stale
            },
    ))]
    pub fn on_key(&mut self, shift: i32, ctrl: i32, mods: i32, dropped: bool) -> SettleResult {
        self.mods = mods;
        let mut out_shift = shift;
        let mut out_ctrl = ctrl;
        let mut settled_changed = false;
        if dropped {
            let s = settle(shift, ctrl, mods);
            out_shift = s.shift;
            out_ctrl = s.ctrl;
            settled_changed = s.changed;
        }
        let redraw = self.owe(settled_changed, dropped);
        SettleResult {
            changed: redraw,
            shift: out_shift,
            ctrl: out_ctrl,
        }
    }

    /// Process a mouse button event using `current_mods(self.mods, sdl_mods_now)`, returns `(redraw_bar, shift, ctrl)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).mods == old(self).mods,
            r.shift == if spec_has_shift(spec_current_mods(old(self).mods, sdl_mods_now)) { 1i32 } else { 0i32 },
            r.ctrl == if spec_has_ctrl(spec_current_mods(old(self).mods, sdl_mods_now)) { 1i32 } else { 0i32 },
            keyboard_mode ==> !r.changed,
            r.changed ==> !final(self).bar_stale,
    ))]
    pub fn on_button(
        &mut self,
        shift: i32,
        ctrl: i32,
        sdl_mods_now: i32,
        keyboard_mode: bool,
    ) -> SettleResult {
        let mods = current_mods(self.mods, sdl_mods_now);
        let s = settle(shift, ctrl, mods);
        let redraw = self.owe(s.changed, keyboard_mode);
        SettleResult {
            changed: redraw,
            shift: s.shift,
            ctrl: s.ctrl,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_modifiers_selfcheck_oracle_scenarios() {
        // 1 & 2: Shift/Ctrl released in chat -> cleared
        let r1 = settle(1, 0, 0x0000);
        assert!(r1.changed && r1.shift == 0 && r1.ctrl == 0);
        let r2 = settle(0, 1, 0x0000);
        assert!(r2.changed && r2.shift == 0 && r2.ctrl == 0);

        // 3: Right Shift (0x0002) -> shift=1, ctrl=0
        let r3 = settle(0, 0, 0x0002);
        assert!(r3.changed && r3.shift == 1 && r3.ctrl == 0);

        // 4: Right Ctrl + Left Shift (0x0081) already held -> unchanged
        let r4 = settle(1, 1, 0x0081);
        assert!(!r4.changed && r4.shift == 1 && r4.ctrl == 1);

        // 5: Alt alone (0x0100) -> clears Shift and Ctrl
        let r5 = settle(1, 1, 0x0100);
        assert!(r5.changed && r5.shift == 0 && r5.ctrl == 0);

        // 6 & 7: current_mods fallback before key event vs latched key mods
        assert_eq!(current_mods(-1, 0x0001), 0x0001);
        assert_eq!(current_mods(0x0000, 0x0001), 0x0000);

        // 8: Shift let go in chat, chat closes, quickbar key runs -> redraws bar once
        let mut s1 = key_mods_new();
        let k8a = s1.on_key(1, 0, 0x0000, true);
        assert!(!k8a.changed && k8a.shift == 0 && s1.bar_stale);
        let k8b = s1.on_key(k8a.shift, k8a.ctrl, 0x0000, false);
        assert!(k8b.changed && !s1.bar_stale);

        // 9: Capital letter typed in chat -> holds shift, bar remains owed
        let mut s2 = key_mods_new();
        let k9 = s2.on_key(0, 0, 0x0001, true);
        assert!(!k9.changed && k9.shift == 1 && s2.bar_stale);

        // 10: Shift press outside chat -> not settled ahead of engine
        let mut s3 = key_mods_new();
        let k10 = s3.on_key(0, 0, 0x0001, false);
        assert!(!k10.changed && k10.shift == 0 && s3.mods == 0x0001);

        // 11: Shift released in chat, click after chat despite queued Shift press in live SDL -> clears Shift & redraws
        let mut s4 = key_mods_new();
        let _ = s4.on_key(1, 0, 0x0000, true);
        let b11 = s4.on_button(1, 0, 0x0001, false);
        assert!(b11.changed && b11.shift == 0 && !s4.bar_stale);

        // 12: Click in chat -> settles Shift to 0, defers redraw
        let mut s5 = KeyModsState { mods: 0x0000, bar_stale: false };
        let b12 = s5.on_button(1, 0, 0x0000, true);
        assert!(!b12.changed && b12.shift == 0 && s5.bar_stale);

        // 13: Focus lost resets latched mods -> button falls back to SDL live state
        let mut s6 = key_mods_new();
        let _ = s6.on_key(1, 0, 0x0001, false);
        s6.focus_lost();
        let b13 = s6.on_button(1, 0, 0x0000, false);
        assert!(b13.changed && b13.shift == 0 && b13.ctrl == 0);
    }
}
