//! Verified cursor-key press/lift/toggle state machine (`managed/Services/Camera/CursorKey.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_KEY_DOWN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_KEY_UP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_MOUSE_DOWN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_MOUSE_UP: u8 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorKeyMachine {
    pub down_a: i32,
    pub down_b: i32,
    pub free: u8,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExCursorKeyMachine(CursorKeyMachine);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.down_a == 0 && r.down_b == 0 && r.free == 0,
))]
pub fn cursor_key_new() -> CursorKeyMachine {
    CursorKeyMachine {
        down_a: 0,
        down_b: 0,
        free: 0,
    }
}

/// ASCII whitespace helper compatible with Verus (`' '`, `'\t'`, `'\n'`, `'\r'`, `0x0b`, `0x0c`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == 0x0b || b == 0x0c
}

/// ASCII trim + case-insensitive `"alt"` match (`"Alt".Equals(name.Trim(), OrdinalIgnoreCase)`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes@.len() < 3 ==> !r,
))]
pub fn is_alt_name(bytes: &[u8]) -> bool {
    let mut lo: usize = 0;
    let mut hi: usize = bytes.len();
    while lo < hi && is_ascii_ws(bytes[lo]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= bytes@.len()]);
            verus_builtin::decreases(hi - lo);
        });
        lo += 1;
    }
    while hi > lo && is_ascii_ws(bytes[hi - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= bytes@.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    if hi - lo != 3 {
        return false;
    }
    let a = bytes[lo];
    let l = bytes[lo + 1];
    let t = bytes[lo + 2];
    (a == b'a' || a == b'A') && (l == b'l' || l == b'L') && (t == b't' || t == b'T')
}

impl CursorKeyMachine {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            down_a: 0,
            down_b: 0,
            free: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).down_a == 0 && final(self).down_b == 0 && final(self).free == 0,
    ))]
    pub fn reset(&mut self) {
        self.down_a = 0;
        self.down_b = 0;
        self.free = 0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (code != 0 && (self.down_a == code || self.down_b == code)),
    ))]
    pub const fn is_down(&self, code: i32) -> bool {
        code != 0 && (self.down_a == code || self.down_b == code)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            (!gate_open || code == 0 || !mode_valid || (bound_a != code && bound_b != code)) ==> (!r && *final(self) == *old(self)),
            (gate_open && code != 0 && mode_valid && (bound_a == code || bound_b == code)) ==> (
                r == !is_modifier
                && (final(self).down_a == code || final(self).down_b == code)
                && final(self).free == if alt_toggle { if old(self).free == 0 { 1u8 } else { 0u8 } } else { old(self).free }
            ),
    ))]
    pub fn press(
        &mut self,
        code: i32,
        gate_open: bool,
        mode_valid: bool,
        bound_a: i32,
        bound_b: i32,
        alt_toggle: bool,
        is_modifier: bool,
    ) -> bool {
        if !gate_open || code == 0 || !mode_valid || (bound_a != code && bound_b != code) {
            return false;
        }
        if !self.is_down(code) {
            if self.down_a == 0 {
                self.down_a = code;
            } else {
                self.down_b = code;
            }
        }
        if alt_toggle {
            self.free = if self.free == 0 { 1 } else { 0 };
        }
        !is_modifier
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            !(code != 0 && (old(self).down_a == code || old(self).down_b == code)) ==> (!r && *final(self) == *old(self)),
            (code != 0 && (old(self).down_a == code || old(self).down_b == code)) ==> (
                r == !is_modifier
                && final(self).down_a == (if old(self).down_a == code { 0 } else { old(self).down_a })
                && final(self).down_b == (if old(self).down_b == code { 0 } else { old(self).down_b })
                && final(self).free == old(self).free
            ),
    ))]
    pub fn lift(&mut self, code: i32, is_modifier: bool) -> bool {
        if !self.is_down(code) {
            return false;
        }
        if self.down_a == code {
            self.down_a = 0;
        }
        if self.down_b == code {
            self.down_b = 0;
        }
        !is_modifier
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            is_modifier ==> !r,
    ))]
    pub fn feed(
        &mut self,
        ev_kind: u8,
        code: i32,
        repeat: u8,
        gate_open: bool,
        mode_valid: bool,
        bound_a: i32,
        bound_b: i32,
        alt_toggle: bool,
        is_modifier: bool,
    ) -> bool {
        match ev_kind {
            EV_KEY_DOWN => {
                if repeat == 0 {
                    self.press(code, gate_open, mode_valid, bound_a, bound_b, alt_toggle, is_modifier)
                } else {
                    self.is_down(code) && !is_modifier
                }
            }
            EV_KEY_UP => self.lift(code, is_modifier),
            EV_MOUSE_DOWN => {
                self.press(code, gate_open, mode_valid, bound_a, bound_b, alt_toggle, is_modifier)
            }
            EV_MOUSE_UP => self.lift(code, is_modifier),
            _ => false,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            (mode_valid && alt_toggle) ==> (r <==> self.free != 0),
            !(mode_valid && alt_toggle) ==> (r <==> (self.down_a != 0 || self.down_b != 0)),
    ))]
    pub const fn freed(&self, mode_valid: bool, alt_toggle: bool) -> bool {
        if mode_valid && alt_toggle {
            self.free != 0
        } else {
            self.down_a != 0 || self.down_b != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_key_machine_matches_examples_and_edges() {
        const LALT: i32 = 0x4000_00E2u32 as i32;
        const RALT: i32 = 0x4000_00E6u32 as i32;
        const SPACE: i32 = b' ' as i32;

        assert!(is_alt_name(b"Alt"));
        assert!(is_alt_name(b" alt \t"));
        assert!(!is_alt_name(b"Space"));

        // Hold Space: down + repeat swallow, lift frees back to hidden.
        let mut k = cursor_key_new();
        assert!(k.feed(EV_KEY_DOWN, SPACE, 0, true, true, SPACE, 0, false, false));
        assert!(k.freed(true, false));
        assert!(k.feed(EV_KEY_DOWN, SPACE, 1, true, true, SPACE, 0, false, false));
        assert!(k.feed(EV_KEY_UP, SPACE, 0, true, true, SPACE, 0, false, false));
        assert!(!k.freed(true, false));

        // Both Alts held: modifiers pass through (not swallowed); releasing left Alt keeps cursor free until right Alt lifts.
        assert!(!k.feed(EV_KEY_DOWN, LALT, 0, true, true, LALT, RALT, false, true));
        assert!(!k.feed(EV_KEY_DOWN, RALT, 0, true, true, LALT, RALT, false, true));
        assert!(!k.feed(EV_KEY_UP, LALT, 0, true, true, LALT, RALT, false, true));
        assert!(k.freed(true, false));
        assert!(!k.feed(EV_KEY_UP, RALT, 0, true, true, LALT, RALT, false, true));
        assert!(!k.freed(true, false));

        // Toggle mode: tap frees until next tap, key repeat does not flip latch.
        k.reset();
        assert!(k.feed(EV_KEY_DOWN, SPACE, 0, true, true, SPACE, 0, true, false));
        assert!(k.feed(EV_KEY_DOWN, SPACE, 1, true, true, SPACE, 0, true, false));
        assert!(k.freed(true, true));
        assert!(k.feed(EV_KEY_UP, SPACE, 0, true, true, SPACE, 0, true, false));
        assert!(k.freed(true, true));
        assert!(k.feed(EV_KEY_DOWN, SPACE, 0, true, true, SPACE, 0, true, false));
        assert!(!k.freed(true, true));

        // Lift ignores closed gate; thumb button -4 works.
        k.reset();
        assert!(k.feed(EV_MOUSE_DOWN, -4, 0, true, true, -4, 0, false, false));
        assert!(k.freed(true, false));
        assert!(k.feed(EV_MOUSE_UP, -4, 0, false, true, -4, 0, false, false));
        assert!(!k.freed(true, false));
    }
}
