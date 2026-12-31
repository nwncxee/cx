//! Says when the game is left without input after alt-tabbing (a `window:` line in cx.log, Windows only).
//!
//! A player's window went on drawing after an alt-tab and took no input. The log ended on "focus lost", which does not
//! say whether Windows ever put the game back in front, or did and the game was not told. While the game takes itself to
//! be in the background, each frame compares that with what Windows says.

/// How long the two must disagree. The game reads its messages every frame, so a normal return lasts one.
pub const HOLD_MS: u64 = 2000;

/// What Windows says of the game's thread on one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// The window in front is that thread's.
    pub front: bool,
    /// Key presses or clicks for it are still in its queue.
    pub input_waits: bool,
}

/// One spell in the background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusWatchState {
    since: Option<u64>,
    said: bool,
}

impl FocusWatchState {
    pub const fn new() -> Self {
        Self { since: None, said: false }
    }

    /// The game has the focus: the next spell starts afresh.
    pub fn focused(&mut self) {
        *self = Self::new();
    }

    /// One frame in the background at `now` (ms). True once a spell, when Windows has disagreed for [`HOLD_MS`].
    pub fn background(&mut self, now: u64, seen: Seen) -> bool {
        if !(seen.front || seen.input_waits) {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if self.said || now.saturating_sub(since) < HOLD_MS {
            return false;
        }
        self.said = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AWAY: Seen = Seen { front: false, input_waits: false };
    const FRONT: Seen = Seen { front: true, input_waits: false };
    const WAITS: Seen = Seen { front: false, input_waits: true };

    /// The frames, 16 ms apart, on which a line is said over `ms` of `seen`.
    fn said(w: &mut FocusWatchState, from: u64, ms: u64, seen: Seen) -> usize {
        (from..from + ms).step_by(16).filter(|&t| w.background(t, seen)).count()
    }

    #[test]
    fn a_game_left_in_the_background_says_nothing() {
        assert_eq!(said(&mut FocusWatchState::new(), 0, 180_000, AWAY), 0);
    }

    #[test]
    fn a_game_in_front_that_was_not_told_says_so_once() {
        for seen in [FRONT, WAITS] {
            let mut w = FocusWatchState::new();
            assert_eq!(said(&mut w, 0, HOLD_MS, seen), 0, "{seen:?} may still be a normal return");
            assert_eq!(said(&mut w, HOLD_MS, 60_000, seen), 1, "{seen:?}");
        }
    }

    #[test]
    fn the_time_counts_only_without_a_break() {
        let mut w = FocusWatchState::new();
        assert_eq!(said(&mut w, 0, HOLD_MS, WAITS), 0);
        assert!(!w.background(HOLD_MS, AWAY));
        assert_eq!(said(&mut w, HOLD_MS + 16, HOLD_MS, WAITS), 0);
    }

    #[test]
    fn a_return_makes_the_next_spell_speak_again() {
        let mut w = FocusWatchState::new();
        assert_eq!(said(&mut w, 0, 3 * HOLD_MS, FRONT), 1);
        w.focused();
        assert_eq!(said(&mut w, 9 * HOLD_MS, 3 * HOLD_MS, FRONT), 1);
    }
}
