//! The view the rain falls by: what is under a roof stays dry. It has the layer behind the sun's cascades, of the same size.

use super::super::Casters;
use super::{Ask, CASCADES, Fit, View, asks, far2, maps, sets};
use crate::alloy::tails::core_math::{shadow_directional_vp, shadow_latch_up_x};

/// How far the focus may leave the centre before the view is fitted anew, as a share of its range.
const SLACK: f32 = 0.25;
/// Frames between two bakes for no more than somebody who came: the ground of an area comes over many.
const WAIT: i32 = 30;

/// What came of it.
pub mod fell {
    /// Nothing, and there is nothing to be read.
    pub const NOTHING: u8 = 0;
    pub const HELD: u8 = 1;
    pub const BAKED: u8 = 2;
}

impl Casters {
    /// It rains the way of `dir`, and is looked at `reach` metres round the focus. [`Ask::cascades`] says which layer it has.
    pub fn bake_cover(&mut self, a: &Ask, dir: [f32; 3], reach: f32) -> u8 {
        self.bakes.refused = false;
        let was = *self.bakes.cover;
        let slack = reach * SLACK;
        let centre = if was.fitted == 0 || far2(a.focus, was.centre) > slack * slack { a.focus } else { was.centre };
        let up_x = shadow_latch_up_x(was.up_x != 0, dir);
        let vp = shadow_directional_vp(dir, centre, reach, reach, a.sun_size, up_x.into());
        let fit = Fit { centre, dir, radius: reach, margin: reach };
        let came = was.came != 0 || self.any_in(&self.events[..self.within(self.head.events)], &fit);
        let layer = a.cascades.clamp(0, CASCADES as i32);
        let c = &mut *self.bakes.cover;
        (c.up_x, c.came) = (up_x.into(), came.into());
        let held = !a.has(asks::INVALIDATE) && c.baked != 0 && vp == c.key && !(came && a.frame.wrapping_sub(c.baked_at) >= WAIT);
        if held {
            (c.vp, c.at) = (vp, a.frame);
            self.bakes.shown.tally.covers_held += 1;
            return fell::HELD;
        }
        // In every detail: it is read for where a roof ends, and not as a shadow.
        let view = View {
            map: maps::SUN, size: a.sun_size, layer, vp: &vp, dir, focus: centre, reach, margin: reach,
            point: false, set: sets::STILL, receiver: false, detail: false,
        };
        let whole = self.bakes.bake(a, view);
        let c = &mut *self.bakes.cover;
        if !whole {
            (c.vp, c.baked) = ([0.0; 16], 0);
            return fell::NOTHING;
        }
        (c.came, c.baked, c.fitted, c.key, c.vp, c.centre) = (0, 1, 1, vp, vp, centre);
        (c.at, c.baked_at) = (a.frame, a.frame);
        self.bakes.shown.tally.covers += 1;
        fell::BAKED
    }
}
