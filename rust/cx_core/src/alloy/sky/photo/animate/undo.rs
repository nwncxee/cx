//! Undo and redo for everything photo mode's toolset makes: the sky's fields and scene, every key of every track, the
//! timeline's settings and the color look. A step is all of it as it stood before a change; a drag is one step.

use super::*;

/// The most steps kept.
const STEPS_MAX: usize = 50;

/// [`Photo::open_step`]'s steps that a drag repeats: the kind, or'd with what it moves. 0 is a step of its own.
pub const FIELD_STEP: u32 = 1 << 28;
pub const SCENE_STEP: u32 = 2 << 28;
pub const COMMAND_STEP: u32 = 3 << 28;
pub(super) const CURVE_STEP: u32 = 4 << 28;
/// The Color tab counts its own drags, so these outlive [`Photo::settle`]: a drag's last move arrives a frame later.
pub(super) const COLOR_STEP: u32 = 8 << 28;

/// Everything made so far, and where on the timeline the player stood.
pub struct Moment {
    own: Aside,
    kept: Kept,
    lane: u32,
    head: f64,
    sel: Option<f64>,
}

#[derive(Default)]
pub(in crate::alloy::sky::photo) struct History {
    past: Vec<Moment>,
    next: Vec<Moment>,
    /// The step the last change was part of.
    step: u32,
}

impl Photo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn moment(&self) -> Moment {
        let a = &self.anim;
        let sel = a.picked(a.lane).map(|i| on_lane!(a.line, a.lane, t => t.keys()[i].time));
        Moment { own: self.own(), kept: self.kept(), lane: a.lane, head: a.head, sel }
    }

    /// Before a change: what [`Self::close_step`] keeps to undo it, `None` when the change goes on with the last one.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn open_step(&self, step: u32) -> Option<Moment> {
        (step == 0 || step != self.history.step).then(|| self.moment())
    }

    /// After it: a change that was refused leaves nothing to undo.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn close_step(&mut self, step: u32, was: Option<Moment>, changed: bool) {
        if !changed {
            return;
        }
        let h = &mut self.history;
        h.step = step;
        if let Some(m) = was {
            h.next.clear();
            if h.past.len() == STEPS_MAX {
                h.past.remove(0);
            }
            h.past.push(m);
        }
    }

    /// Runs `f`, which says whether it changed anything, as one step to undo.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn step(&mut self, step: u32, f: impl FnOnce(&mut Self) -> bool) -> bool {
        let was = self.open_step(step);
        let changed = f(self);
        self.close_step(step, was, changed);
        changed
    }

    /// The mouse button went up: the next change is a step of its own.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn settle(&mut self) {
        if self.history.step & COLOR_STEP == 0 {
            self.history.step = 0;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn put_moment(&mut self, m: Moment) {
        self.put_back(m.own, m.kept);
        let a = &mut self.anim;
        (a.lane, a.head) = (m.lane, m.head.min(a.line.length));
        a.sel = m.sel.and_then(|at| on_lane!(a.line, m.lane, t => t.keys().iter().find(|k| k.time == at).map(|k| k.id)));
        self.history.step = 0;
    }

    /// Back before the last change (`back`), or forward over one taken back; false when there is none.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn undo(&mut self, back: bool) -> bool {
        let h = &mut self.history;
        let Some(to) = (if back { &mut h.past } else { &mut h.next }).pop() else { return false };
        let now = self.moment();
        let h = &mut self.history;
        (if back { &mut h.next } else { &mut h.past }).push(now);
        self.put_moment(to);
        true
    }

    /// How many changes can be taken back, and brought back.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn undos(&self) -> (usize, usize) {
        (self.history.past.len(), self.history.next.len())
    }
}
