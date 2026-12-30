//! When CX keeps the game's loading picture for its own cover (C# `GuiPassVk.LoadPicture`).
//!
//! The game takes its loading screen away on its own time: as soon as the player is in the area it stops waiting, tells the
//! server so and fades the screen out. Nothing here touches that. A cover that stays longer shows the picture as it was
//! before the fade, so each frame the picture is whole on is kept in place of the one before, until no cover is left.

/// [`LoadPicture::frame`]: what is kept, if anything is, stays.
pub const NOTHING: u8 = 0;
/// The picture is whole on this frame: keep it.
pub const KEEP: u8 = 1;
/// There is no cover left to show it on.
pub const DROP: u8 = 2;

/// The kept picture between frames (C# mirror `RustLoadPicture`, 16 bytes). Zero is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct LoadPicture {
    /// The game's loading screen as of the last frame; 0 for none.
    pub panel: u64,
    /// That screen has waited for the player to be in the area: once it stops, it fades out.
    pub waited: u8,
    pub kept: u8,
    pub _pad: [u8; 6],
}

impl LoadPicture {
    /// One frame. `panel` is the game's loading screen and `waiting` that it waits for the player; `can_follow` is whether a
    /// cover of CX's may come after it, `covered` whether one is up or still to be decided on.
    pub fn frame(&mut self, panel: u64, waiting: bool, can_follow: bool, covered: bool) -> u8 {
        if panel != self.panel {
            self.panel = panel;
            self.waited = 0;
        }
        if panel != 0 && waiting {
            self.waited = 1;
        }
        let whole = panel != 0 && (waiting || self.waited == 0);
        if whole && can_follow {
            self.kept = 1;
            return KEEP;
        }
        if self.kept != 0 && !covered && (panel == 0 || !can_follow) {
            self.kept = 0;
            return DROP;
        }
        NOTHING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_kept_until_the_game_fades_it_and_goes_with_the_cover() {
        let mut p = LoadPicture::default();
        // the area loads, the screen waits for the player, the player is there and it fades, and it is gone
        assert_eq!(p.frame(7, false, true, false), KEEP);
        assert_eq!(p.frame(7, true, true, true), KEEP);
        assert_eq!(p.frame(7, false, true, true), NOTHING, "a fading picture is not the one to keep");
        assert_eq!(p.frame(0, false, true, true), NOTHING, "the cover still shows it");
        assert_eq!(p.frame(0, false, true, false), DROP);
        assert_eq!((p, p.frame(0, false, true, false)), (LoadPicture::default(), NOTHING));
    }

    #[test]
    fn a_load_no_cover_follows_keeps_nothing_past_its_own_screen() {
        let mut p = LoadPicture::default();
        assert_eq!(p.frame(7, true, true, true), KEEP);
        assert_eq!(p.frame(7, false, true, false), NOTHING, "the game's screen is still there");
        assert_eq!(p.frame(0, false, true, false), DROP);
        // with the covers turned off nothing is kept at all, and what was goes
        assert_eq!(p.frame(8, true, false, false), NOTHING);
        assert_eq!(p.frame(8, true, true, false), KEEP);
        assert_eq!(p.frame(8, true, false, false), DROP);
    }

    #[test]
    fn the_next_load_shows_its_own_picture() {
        let mut p = LoadPicture::default();
        assert_eq!(p.frame(7, true, true, true), KEEP);
        assert_eq!(p.frame(0, false, true, true), NOTHING);
        // the next loading screen, at the address of the one before, comes up under the cover of that one
        assert_eq!(p.frame(7, false, true, true), KEEP);
        // and one that follows another without a frame between them
        assert_eq!(p.frame(7, true, true, true), KEEP);
        assert_eq!(p.frame(7, false, true, true), NOTHING);
        assert_eq!(p.frame(9, false, true, true), KEEP);
    }
}
