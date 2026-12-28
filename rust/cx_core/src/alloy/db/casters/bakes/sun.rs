//! The sun's cascades: a map each round where the shadows are wanted, each twice as wide as the one within it.

use super::super::Casters;
use super::{Ask, CASCADES, Fit, View, asks, far2, maps, sets};
use crate::alloy::pass::lighting::caster_pass::{
    caster_charge_bake_index, caster_degrade_counts, caster_reuse_sun_tail, caster_sun_dyn_cadence_holds, caster_sun_motion_continuous,
    caster_view_stale, caster_within_sun_texel,
};
use crate::alloy::pass::lighting::types::CASTER_WHY_SUN;
use crate::alloy::tails::core_math::{shadow_cascade_radius, shadow_directional_vp, shadow_latch_up_x};
use crate::alloy::tails::cull_stage::caster_stage_moving_event_in_fit;

/// How far the focus may leave the centre of a cascade before it is fitted anew, as a share of its radius.
const SLACK: f32 = 0.05;
/// Frames the bakes of a cascade are counted over.
const WINDOW: i32 = 120;

/// What the sun's pass came to, for who draws grass into the maps and counts.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunDid {
    /// Cascades that were fitted anew, and baked.
    pub fitted: i32,
    pub baked: i32,
    /// A bit for each cascade grass is drawn into, and into whose map of what moves.
    pub grass: u32,
    pub grass_moving: u32,
}

impl Casters {
    /// The cascades, the innermost first: one that cannot be baked costs those further out.
    pub fn bake_sun(&mut self, a: &Ask) -> SunDid {
        let mut did = SunDid::default();
        self.bakes.refused = false;
        let steady = self.steady(a) && self.unchanged() && self.follows(|b| &b.sun, a.frame);
        let split = a.has(asks::SPLIT) && a.has(asks::SUN_SPLIT);
        let cascades = usize::try_from(a.cascades).unwrap_or(0).min(CASCADES);
        let s = &mut *self.bakes.shown;
        (s.focus, s.sun_ran, s.sun_whole) = (a.focus, 1, 1);
        if split {
            s.window += 1;
            if s.window >= WINDOW {
                s.window = 0;
                for c in &mut self.bakes.cascade[..cascades] {
                    c.combined = u8::from(c.often >= if c.combined != 0 { WINDOW / 2 } else { WINDOW * 9 / 10 });
                }
                for c in &mut *self.bakes.cascade {
                    c.often = 0;
                }
            }
        }
        let s = &mut *self.bakes.shown;
        s.up_x = shadow_latch_up_x(s.up_x != 0, a.sun).into();
        let mut done = 0;
        for i in 0..cascades {
            match self.bake_cascade(a, i, split, steady, &mut did) {
                true => done += 1,
                false => {
                    self.bakes.shown.sun_whole = 0;
                    // Neither its map of what moves nor those further out heard of this frame.
                    let said = self.head.events | self.head.ghosts | self.head.movers != 0;
                    for c in &mut self.bakes.cascade[i..cascades] {
                        (c.event, c.moving_baked) = (c.event | u8::from(said), 0);
                    }
                    break;
                }
            }
        }
        let s = &mut *self.bakes.shown;
        s.cascades = done;
        if done > 0 {
            s.cascades_at = a.frame;
        }
        did
    }

    /// False when its map could not be baked: what is further out is not looked at.
    fn bake_cascade(&mut self, a: &Ask, i: usize, split: bool, steady: bool, did: &mut SunDid) -> bool {
        let invalidate = a.has(asks::INVALIDATE);
        let up_x = self.bakes.shown.up_x != 0;
        let grass = a.grass >> i & 1 != 0;
        let radius = shadow_cascade_radius(i as i32, a.cascades, a.sun_reach);
        // Whoever stands up the light casts into every cascade, however small.
        let margin = a.sun_reach;
        self.bakes.lit.cascade_moving[i] = 0.0;
        self.bakes.lit.cascade_fit[i] = radius;
        let was = self.bakes.cascade[i];
        // Behind the outermost there is no shadow at all, so it follows closer, and never waits.
        let outermost = i as i32 == a.cascades - 1;
        let slack = radius * if outermost { SLACK * 0.25 } else { SLACK };
        let mut centre = was.centre;
        if was.fitted == 0 {
            centre = a.focus;
        } else if far2(a.focus, centre) > slack * slack && (a.fits == 0 || did.fitted < a.fits || outermost) {
            centre = a.focus;
            did.fitted += 1;
        }
        let shifted = was.fitted != 0 && centre != was.centre;
        let goes_on = caster_sun_motion_continuous(
            invalidate, was.baked != 0, was.fitted != 0, shifted, was.at, a.frame, was.size, a.sun_size, was.up_x != 0, up_x,
            was.radius == radius,
        );
        let ([px, py, pz], [x, y, z]) = (was.dir, a.sun);
        let turned_little = || a.sun != was.dir && caster_within_sun_texel(px, py, pz, x, y, z, radius, margin, a.sun_size);
        let dir = if goes_on && turned_little() { was.dir } else { a.sun };
        let vp = if goes_on && dir == was.dir {
            was.key
        } else {
            shadow_directional_vp(dir, centre, radius, 0.0, a.sun_size, up_x.into())
        };
        let combined = !split || was.combined != 0;
        let rekeyed = was.baked == 0 || (was.key_combined != 0) != combined || vp != was.key;

        let fit = Fit { centre, dir, radius, margin };
        let ghosts = self.within(self.head.ghosts).min(super::super::GHOSTS);
        // Only the map of what moves has to know of one that was in no other.
        let (mut ghost, mut left) = (combined && self.stirred, self.stirred);
        for ((g, moved), slight) in self.ghosts[..ghosts].iter().zip(&self.ghost_moved[..ghosts]).zip(&self.ghost_slight[..ghosts]) {
            if (combined || *slight == 0) && fit.holds(g.cx, g.cy, g.cz, g.radius) {
                let alone = !combined && *moved != 0;
                (ghost, left) = (ghost || !alone, left || alone);
                if ghost {
                    break;
                }
            }
        }
        let events = self.within(self.head.events);
        let still = if combined { events } else { self.still_events(a).min(events) };
        let event = ghost || self.any_in(&self.events[..still], &fit);
        let mover = if combined { ghost || self.any_in(&self.movers[..self.within(self.head.movers)], &fit) } else { event };
        let tail = caster_reuse_sun_tail(steady, combined, rekeyed, was.event != 0, mover);
        let stale = caster_view_stale(invalidate, rekeyed, was.event != 0 && !tail, mover);
        self.bakes.shown.tally.sun_tails += i64::from(tail);
        self.bakes.cascade[i].event = mover.into();
        if !stale {
            let hit = still < events && self.any_in(&self.events[still..events], &fit);
            let t = &mut self.bakes.shown.tally;
            t.sun_stood += 1;
            t.sun_hits += i64::from(hit);
        } else {
            did.baked += 1;
            let t = &mut self.bakes.shown.tally;
            t.sun_baked += 1;
            t.why[caster_charge_bake_index(CASTER_WHY_SUN, invalidate, rekeyed)] += 1;
            if split {
                t.by_cascade[i] += 1;
                self.bakes.cascade[i].often += i32::from(caster_degrade_counts(invalidate, rekeyed, event));
            }
            let set = if combined { sets::ALL } else { sets::STILL };
            let view = View {
                map: maps::SUN, size: a.sun_size, layer: i as i32, vp: &vp, dir, focus: centre, reach: radius, margin,
                point: false, set, receiver: false, detail: true,
            };
            let whole = self.bakes.bake(a, view);
            let c = &mut self.bakes.cascade[i];
            c.baked = whole.into();
            if !whole {
                return false;
            }
            (c.key_combined, c.key, c.centre, c.fitted) = (combined.into(), vp, centre, 1);
            let lit = &mut *self.bakes.lit;
            (lit.cascade_vp[i], lit.cascade_texel[i], lit.cascade_range[i]) = (vp, 2.0 * radius / a.sun_size as f32, 2.0 * radius);
            did.grass |= u32::from(combined && grass) << i;
        }
        if combined {
            // It hears of nothing while it is not read.
            self.bakes.cascade[i].moving_baked = 0;
        } else {
            self.bake_moving(a, i, &vp, &fit, grass, event || left, did);
        }
        let c = &mut self.bakes.cascade[i];
        (c.dir, c.up_x, c.radius, c.size, c.at) = (dir, up_x.into(), radius, a.sun_size, a.frame);
        true
    }

    /// The map of what moves in cascade `i`, under the matrix its other has.
    #[allow(clippy::too_many_arguments)]
    fn bake_moving(&mut self, a: &Ask, i: usize, vp: &[f32; 16], fit: &Fit, grass: bool, event: bool, did: &mut SunDid) {
        let Fit { centre, dir, radius, margin } = *fit;
        let some = grass || self.any_in(&self.moving[..self.within(self.head.moving)], fit);
        let c = &self.bakes.cascade[i];
        let same = !a.has(asks::INVALIDATE) && !a.has(asks::SEEN_ANEW) && c.moving_baked != 0 && c.moving_key == *vp;
        if !some || c.baked == 0 {
            self.bakes.cascade[i].moving_baked = 0;
            return;
        }
        let spheres = &self.clusters.events[..self.within(self.head.event_spheres)];
        let quiet = same
            && a.has(asks::EVENTS)
            && !event
            && !caster_stage_moving_event_in_fit(centre, dir, radius, margin, spheres)
            && !caster_stage_moving_event_in_fit(centre, dir, radius, margin, &self.trail);
        // Grass sways, but only it: a frame in four is enough.
        let stands = quiet && (!grass || a.frame & 3 != 0);
        if stands || caster_sun_dyn_cadence_holds(i as i32, a.sun_full, a.frame, same, grass, quiet) {
            self.bakes.lit.cascade_moving[i] = 1.0;
            self.bakes.shown.tally.sun_moving_held += i64::from(!stands || grass);
            // What happened in a frame that is left out is for the next.
            self.bakes.cascade[i].moving_baked = quiet.into();
            return;
        }
        let view = View {
            map: maps::SUN_MOVING, size: a.sun_size, layer: i as i32, vp, dir, focus: centre, reach: radius, margin,
            point: false, set: sets::MOVING, receiver: true, detail: true,
        };
        let whole = self.bakes.bake(a, view);
        let c = &mut self.bakes.cascade[i];
        c.moving_baked = whole.into();
        if whole {
            c.moving_key = *vp;
            self.bakes.lit.cascade_moving[i] = 1.0;
            self.bakes.shown.tally.sun_moving += 1;
            did.grass_moving |= u32::from(grass) << i;
        }
    }
}
