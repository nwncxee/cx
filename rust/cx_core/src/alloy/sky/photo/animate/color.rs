//! The timeline's color grading track: whole looks (`crate::alloy::pass::grade`) in time. The Color tab's look lives with
//! its files in `cx_host::services::alloy::color_look`; what the player changes there comes in here
//! ([`Photo::look_edit`]) and what it should show goes back ([`Photo::look_due`]). With keys on the track a change is
//! stored in the key under the playhead, else in a new one there, as the sky's and the picture's are; the player's own
//! look from before the first key is kept, and comes back when the keys go.

use super::film::at_head;
use super::*;
use crate::alloy::pass::grade::Start;
use crate::alloy::pass::grade::mix::look_at;

/// The Color tab's side of the timeline.
#[derive(Default)]
pub(super) struct Grading {
    /// The look with no keys, and whether the player made it (else it is the LUT the game draws).
    pub(super) own: Look,
    pub(super) made: bool,
    /// The look under the playhead.
    now: Look,
    /// What the Color tab should show may have changed.
    pub(super) stale: bool,
    /// The keys have the Color tab.
    held: bool,
    /// The last look given was one of a moving picture's.
    moving: bool,
}

/// What the Color tab is to show.
pub struct LookDue<'a> {
    pub look: &'a Look,
    /// It is the player's: shown in place of the LUT the game draws.
    pub made: bool,
    /// The keys have the tab.
    pub keyed: bool,
    /// Another follows next frame.
    pub moving: bool,
}

impl Photo {
    /// The color track's keys have the look.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn look_keyed(&self) -> bool {
        self.anim_on() && !self.anim.line.look.keys().is_empty()
    }

    /// The player changed the look to `look` (`made`), or it follows another LUT of the game's (not `made`). `gesture`: as
    /// long as it is the same number, one change to undo.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn look_edit(&mut self, look: &Look, made: bool, gesture: u32) {
        let keyed = self.look_keyed();
        if !made {
            if !keyed {
                (self.anim.grading.own, self.anim.grading.made) = (look.clone(), false);
            }
            return;
        }
        let was = self.open_step(COLOR_STEP | gesture);
        self.anim.grading.stale = true;
        let stored = if keyed {
            self.hold_still();
            self.look_store(look.clone())
        } else {
            (self.anim.grading.own, self.anim.grading.made) = (look.clone(), true);
            true
        };
        if !stored {
            self.error = String::from(FULL);
        }
        self.close_step(COLOR_STEP | gesture, was, stored);
    }

    /// `look` into the selected color key, else the one at the playhead, else a new one there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn look_store(&mut self, look: Look) -> bool {
        let head = self.anim.head;
        let at = self.anim.picked(LANE_LOOK).or_else(|| at_head(self.anim.line.look.keys(), head));
        let key = match at.and_then(|i| self.anim.line.look.get_mut(i)) {
            Some(k) => {
                k.state = look;
                Some((k.id, k.time))
            }
            None => self.anim.line.look.insert(head, Ease::Smooth, look).map(|id| (id, head)),
        };
        self.stand_on(LANE_LOOK, key)
    }

    /// The look now, for a key of it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn look_shown(&self) -> Look {
        let mut now = Look::default();
        if !self.look_keyed() || !self.look_read(&mut now) {
            now.copy(&self.anim.grading.own);
        }
        now
    }

    /// The keys' look at the playhead into `out`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn look_read(&self, out: &mut Look) -> bool {
        let a = &self.anim;
        match a.picked(LANE_LOOK) {
            Some(i) => {
                out.copy(&a.line.look.keys()[i].state);
                true
            }
            None => look_at(&a.line.look, a.head, None, out),
        }
    }

    /// What the Color tab is to show, when that may be another look than it was given last. Allocates nothing while the
    /// timeline plays.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn look_due(&mut self) -> Option<LookDue<'_>> {
        let keyed = self.look_keyed();
        let moving = keyed && self.anim.state == PLAYING;
        let g = &self.anim.grading;
        if !(moving || g.stale || g.moving || keyed != g.held) {
            return None;
        }
        let mut now = core::mem::take(&mut self.anim.grading.now);
        if keyed {
            self.look_read(&mut now);
        }
        let g = &mut self.anim.grading;
        (g.now, g.stale, g.held, g.moving) = (now, false, keyed, moving);
        let look = if keyed { &g.now } else { &g.own };
        Some(LookDue { look, made: keyed || g.made, keyed, moving })
    }

    /// The starting LUTs that a loaded file's looks name and that nothing has given yet, each once.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn looks_wanted(&self) -> Vec<Start> {
        let mut out: Vec<Start> = Vec::new();
        let looks = self.anim.line.look.keys().iter().map(|k| &k.state);
        for s in looks.chain(core::iter::once(&self.anim.grading.own)).flat_map(Look::wanting) {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
        out
    }

    /// The cube of the starting LUT `start`, for every look that waits for it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn looks_give(&mut self, start: &Start, cube: &Arc<BaseCube>) {
        for i in 0..self.anim.line.look.keys().len() {
            if let Some(k) = self.anim.line.look.get_mut(i) {
                k.state.give(start, cube);
            }
        }
        self.anim.grading.own.give(start, cube);
        self.anim.grading.stale = true;
    }
}
