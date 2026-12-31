//! When the action camera lets the pointer go by itself: a window is open, a target is being picked, or the game is
//! paused. A latch over those reasons and the mouse buttons that are down.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A window the player works in is open.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FREE_WINDOW: u8 = 1;
/// The game waits for a target to be picked.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FREE_TARGET: u8 = 2;
/// The game is paused.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FREE_PAUSE: u8 = 4;

/// The pointer is free while any reason holds, and after the last one ends until every mouse button is up: the click
/// that closes a window or picks a target must be released where it was pressed, not at the middle of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoFree {
    pub reasons: u8,
    pub buttons: u8,
    pub free: bool,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExAutoFree(AutoFree);

} // verus!

impl AutoFree {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { reasons: 0, buttons: 0, free: false }
    }

    /// The reasons that hold now, read once a frame.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).reasons == reasons,
            final(self).buttons == old(self).buttons,
            reasons != 0 ==> final(self).free,
            reasons == 0 && old(self).buttons == 0 ==> !final(self).free,
            reasons == 0 && old(self).buttons != 0 ==> final(self).free == old(self).free,
    ))]
    pub fn hold(&mut self, reasons: u8) {
        self.reasons = reasons;
        if reasons != 0 {
            self.free = true;
        } else if self.buttons == 0 {
            self.free = false;
        }
    }

    /// The mouse buttons that are down now, one bit each.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).reasons == old(self).reasons,
            final(self).buttons == buttons,
            old(self).reasons == 0 && buttons == 0 ==> !final(self).free,
            old(self).reasons != 0 || buttons != 0 ==> final(self).free == old(self).free,
    ))]
    pub fn press(&mut self, buttons: u8) {
        self.buttons = buttons;
        if self.reasons == 0 && buttons == 0 {
            self.free = false;
        }
    }
}

/// The bit SDL mouse button `button` has in [`AutoFree::buttons`]; 0 for one past the eight kept.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn button_bit(button: u8) -> u8 {
    if button >= 1 && button <= 8 { 1 << (button - 1) } else { 0 }
}

/// The pause bits of the client's pause state: the player's or the server's (1) and a DM's (2).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn is_paused(pause_state: u8) -> bool {
    pause_state & 3 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_while_a_reason_holds_and_no_longer() {
        let mut a = AutoFree::new();
        a.hold(0);
        assert!(!a.free);
        a.hold(FREE_WINDOW);
        assert!(a.free);
        a.hold(FREE_PAUSE);
        assert!(a.free);
        a.hold(0);
        assert!(!a.free);
    }

    #[test]
    fn the_click_that_ends_the_reason_is_released_with_the_pointer_still_free() {
        let left = button_bit(1);
        let mut a = AutoFree::new();
        a.hold(FREE_TARGET);
        a.press(left);
        a.hold(0);
        assert!(a.free, "the button is still down");
        a.press(0);
        assert!(!a.free);
    }

    #[test]
    fn a_button_alone_never_frees_the_pointer() {
        let mut a = AutoFree::new();
        a.press(button_bit(3));
        a.hold(0);
        assert!(!a.free);
    }

    #[test]
    fn a_button_released_under_an_open_window_changes_nothing() {
        let mut a = AutoFree::new();
        a.hold(FREE_WINDOW);
        a.press(button_bit(1));
        a.press(0);
        assert!(a.free);
    }

    #[test]
    fn button_bits_are_distinct_and_bounded() {
        assert_eq!([button_bit(0), button_bit(1), button_bit(3), button_bit(8), button_bit(9)], [0, 1, 4, 128, 0]);
    }

    #[test]
    fn only_the_two_pause_bits_pause() {
        assert_eq!([0u8, 1, 2, 3, 4].map(is_paused), [false, true, true, true, false]);
    }
}
