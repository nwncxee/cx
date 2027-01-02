//! How often an object is stepped, by how far it is from the eye and how many creatures are nearer.
//!
//! Beyond the distance of `alloy.animdist` in every second, fourth or eighth walk of the world, with the time between in one piece. Where it stands is
//! composed in every frame all the same.

use super::{Steps, World};
use crate::alloy::db::anim::{
    RATE_ACT_DEFER, RATE_ACT_RUN_CHARGE_OVERDUE, rate_choose_crowd_scale, rate_choose_effective_band, rate_compute_rank_cutoffs, rate_step_time,
};
use crate::alloy::db::transforms::V3;
use crate::math::sqrt_f32;

/// How many creatures are ranked by their distance.
const RANKED: usize = 256;
/// Where the second and the third band begin, as so many times the first.
const FAR: f32 = 2.0;
const VERY_FAR: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Rate {
    /// The world's eye, and what creatures are ranked around: the player, or the eye.
    pub eye: V3,
    pub origin: V3,
    /// Objects are held back in the walk that goes on; it is the world's.
    pub on: u8,
    pub world_active: u8,
    pub pad: [u8; 2],
    /// Walks of the world: that with the eye known, and all.
    pub pass: i32,
    pub world_pass: i32,
    pub overdue_flushes: i32,
    /// The player's object, who is never held back; 0 when it is not known.
    pub player: i32,
    pub last_scene: u32,
    /// The creatures in view that this walk and the last came by.
    pub seen: i32,
    pub last_seen: i32,
    pub ranked: i32,
    pub crowd_scale: f32,
    /// How far, squared, the last creature is that is stepped in every walk, in every second, in every fourth.
    pub rank: [f32; 3],
    /// `alloy.animdist`, as this walk has it.
    pub dist: f32,
    // counted until C# has said them
    pub mid: i32,
    pub far: i32,
    pub very_far: i32,
    pub deferred: i32,
    pub rigid: i32,
    pub walls: i32,
    pub no_camera: i32,
    pub ranks: [f32; RANKED],
}

impl Rate {
    pub(super) const NEW: Self = Self {
        eye: [0.0; 3], origin: [0.0; 3], on: 0, world_active: 0, pad: [0; 2], pass: 0, world_pass: 0, overdue_flushes: 0, player: 0, last_scene: 0, seen: 0, last_seen: 0, ranked: 0,
        crowd_scale: 1.0, rank: [f32::INFINITY; 3], dist: 0.0, mid: 0, far: 0, very_far: 0, deferred: 0, rigid: 0, walls: 0, no_camera: 0, ranks: [0.0; RANKED],
    };
}

#[inline(always)]
fn apart(a: V3, b: V3) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

impl Steps {
    /// Whom the walk over `scene` holds back: nobody unless it is the world and its eye is known.
    pub(super) fn rate_begin(&mut self, w: &World, scene: u32, world: bool, eye: Option<V3>, dist: f32, player: i32) {
        let r = &mut *self.rate;
        (r.on, r.world_active) = (0, 0);
        w.xf().gate.on = 0;
        if !world {
            return;
        }
        if scene != r.last_scene {
            (r.last_scene, r.seen, r.last_seen, r.ranked, r.rank) = (scene, 0, 0, 0, [f32::INFINITY; 3]);
        }
        r.world_active = 1;
        r.world_pass = r.world_pass.wrapping_add(1);
        (r.last_seen, r.seen) = (r.seen, 0);
        r.crowd_scale = rate_choose_crowd_scale(r.last_seen);
        r.player = player;
        r.dist = dist;
        let ranked = core::mem::take(&mut r.ranked);
        r.rank = [f32::INFINITY; 3];
        if !(dist > 0.0) {
            return;
        }
        let Some(eye) = eye else {
            r.no_camera += 1;
            return;
        };
        r.eye = eye;
        r.origin = match usize::try_from(player) {
            Ok(p) if p != 0 => w.place(p),
            _ => eye,
        };
        let n = usize::try_from(ranked).unwrap_or(0).min(RANKED);
        let cut = rate_compute_rank_cutoffs(&mut r.ranks[..n]);
        r.rank = [cut.rank1_max_sq, cut.rank2_max_sq, cut.rank4_max_sq];
        r.pass = r.pass.wrapping_add(1);
        r.overdue_flushes = 0;
        r.on = 1;
    }

    pub(super) fn rate_end(&mut self, w: &World) {
        (self.rate.on, self.rate.world_active) = (0, 0);
        w.xf().gate.on = 0;
    }

    /// Creature `i` is in view: it counts for the crowd, and for who is ranked in the next walk.
    pub(super) fn rate_seen(&mut self, w: &World, i: usize) {
        let r = &mut *self.rate;
        r.seen += 1;
        let n = usize::try_from(r.ranked).unwrap_or(RANKED);
        if r.on == 0 || i as i32 == r.player || n >= RANKED {
            return;
        }
        let d = apart(w.place(i), r.origin);
        if d.is_finite() && d >= 0.0 {
            r.ranks[n] = d;
            r.ranked += 1;
        }
    }

    /// By how much object `i` is stepped, with what it was held back by, or less than nothing when it is held back in this walk. One that a behaviour puts
    /// where its carrier is would stutter at any distance, so it never is.
    pub(super) fn rate_step(&mut self, w: &World, i: usize, dt: f32) -> f32 {
        let root = w.x.obj_run_root(i);
        let root = if w.x.lives(root) { super::world::index(root) } else { i };
        let r = &mut *self.rate;
        if r.on == 0 || self.rows[i].behaves != 0 || r.player != 0 && root as i32 == r.player {
            let row = &mut self.rows[i];
            row.band = 0;
            return dt + core::mem::take(&mut row.held);
        }
        let near = r.dist * r.crowd_scale;
        let creature = w.x.obj_flags(root) & super::world::CREATURE != 0;
        let rank = if creature { apart(w.place(root), r.origin) } else { 0.0 };
        let far = self.distance(w, root);
        let r = &mut *self.rate;
        let row = self.rows[i];
        let band = rate_choose_effective_band(far, near, near * FAR, near * VERY_FAR, rank, r.rank[0], r.rank[1], r.rank[2], creature, false, i32::from(row.band));
        match band {
            1 => r.mid += 1,
            2 => r.far += 1,
            3.. => r.very_far += 1,
            _ => {}
        }
        let to = rate_step_time(dt, row.held, band, row.due, r.pass, root as i32, self.rows[root].overdue == r.pass, r.overdue_flushes);
        if to.action == RATE_ACT_RUN_CHARGE_OVERDUE {
            self.rows[root].overdue = r.pass;
            r.overdue_flushes += 1;
        }
        let row = &mut self.rows[i];
        row.band = band as u8;
        if to.action == RATE_ACT_DEFER {
            row.held = to.next_held;
            r.deferred += 1;
            return -1.0;
        }
        row.held = 0.0;
        row.due = r.pass.wrapping_add(1);
        to.step_dt
    }

    /// Whether object `i` is the player's, or not further from the eye than `reach`.
    pub(super) fn is_near(&self, w: &World, i: usize, reach: f32) -> bool {
        let root = w.x.obj_run_root(i);
        let root = if w.x.lives(root) { super::world::index(root) } else { i };
        let r = &*self.rate;
        r.player != 0 && root as i32 == r.player || self.distance(w, root) <= reach
    }

    /// How far object `i` is from the eye; one that was not composed yet is near.
    fn distance(&self, w: &World, i: usize) -> f32 {
        let [x, y, z, reach] = w.x.obj_sphere(i);
        if reach > 0.0 { sqrt_f32(apart([x, y, z], self.rate.eye)) - reach } else { 0.0 }
    }

    /// Object `i` is stepped in the next walk, and held back by nothing.
    pub fn rate_forget(&mut self, i: usize) {
        let r = &mut self.rows[i];
        (r.band, r.due, r.overdue, r.held) = (0, 0, 0, 0.0);
    }
}
