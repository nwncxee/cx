//! What an object looks at: its head follows a part of another, no further than it can turn.

use super::{Steps, World, ask};
use crate::alloy::db::anim::{lookat_ease, lookat_fade_step, lookat_sanitize_limits, lookat_step_rot};
use crate::alloy::db::posing::dirty;
use crate::alloy::db::transforms::{Quat, V3};
use crate::alloy::sims::{QuatWxyz, QuatXyzw, anim_slerp};
use crate::math::sqrt_f32;

/// [`super::Row::look`].
pub mod looks {
    pub const ACTIVE: u8 = 1;
    /// It is over; the animation takes the head back.
    pub const ENDING: u8 = 1 << 1;
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Look {
    /// At which part of whom, and which part turns, each by its id: a row is handed on when the tree it is in goes. When the other has another
    /// tree, C# is asked for the part of the same name.
    pub target: u32,
    pub at: u32,
    pub head: u32,
    /// How far it turns at most, in degrees, and how far away the other may be, 0 for any distance.
    pub yaw_limit: f32,
    pub pitch_limit: f32,
    pub max_dist: f32,
    /// How the head is turned.
    pub rot: Quat,
    /// How much of that still counts once it is over.
    pub weight: f32,
    /// The next step turns there instead.
    pub aimed: i32,
    pub aim_yaw: f32,
    pub aim_pitch: f32,
}

impl Steps {
    pub fn look_clear(&mut self, i: usize) {
        self.looks[i] = Look::default();
        self.rows[i].look = 0;
    }

    /// Part `head` of object `i` follows part `at` of `target` from now on. It begins as it is turned now, or as it was if a look is still under way.
    /// Nobody else puts on the list who only looks.
    pub fn look_begin(&mut self, w: &World, i: usize, target: u32, head: u32, at: u32, limits: [f32; 3]) {
        let to = lookat_sanitize_limits(limits[0], limits[1], limits[2]);
        let goes_on = self.rows[i].look == looks::ACTIVE;
        let l = &mut self.looks[i];
        (l.target, l.at, l.head) = (target, at, head);
        (l.yaw_limit, l.pitch_limit, l.max_dist) = (to.yaw_limit, to.pitch_limit, to.max_dist);
        if !goes_on {
            l.rot = w.x.part_of_id(head).map_or([0.0, 0.0, 0.0, 1.0], |p| w.p.part_rot(p));
        }
        l.weight = 1.0;
        self.rows[i].look = looks::ACTIVE;
        self.active_add(i);
    }

    pub fn look_end(&mut self, w: &World, i: usize) {
        if self.rows[i].look & looks::ACTIVE != 0 {
            self.rows[i].look |= looks::ENDING;
            self.moved(w, i);
        }
    }

    /// After the animations, for it is the last that turns the head. C# may be asked where to.
    #[inline]
    pub(super) fn look(&mut self, w: &World, i: usize, dt: f32) -> Result<(), i32> {
        if self.rows[i].look == 0 { Ok(()) } else { self.looks_on(w, i, dt) }
    }

    fn looks_on(&mut self, w: &World, i: usize, dt: f32) -> Result<(), i32> {
        let l = &mut self.looks[i];
        let head = w.x.part_of_id(l.head);
        if self.rows[i].look & looks::ENDING != 0 {
            let f = lookat_fade_step(l.weight, dt);
            l.weight = f.weight;
            match head {
                Some(head) if f.finished == 0 => {
                    let of = |[x, y, z, w]: Quat| QuatWxyz { w, x, y, z };
                    let q = anim_slerp(of(w.p.part_rot(head)), of(l.rot), l.weight);
                    w.p.put_rot(head, [q.x, q.y, q.z, q.w]);
                    w.p.mark_part(head, dirty::ANIM);
                }
                _ => self.rows[i].look = 0,
            }
            self.moved(w, i);
            return Ok(());
        }
        let far = |to: V3, from: V3| {
            let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
            sqrt_f32(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
        };
        let gone = !w.x.lives(l.target) || l.max_dist > 0.0 && far(w.x.obj_pos(super::world::index(l.target)), w.x.obj_pos(i)) > l.max_dist;
        let (false, Some(head)) = (gone, head) else {
            self.rows[i].look |= looks::ENDING;
            return Ok(());
        };
        self.head.look_ats += 1;
        if core::mem::take(&mut l.aimed) != 0 {
            let to = (l.aim_yaw, l.aim_pitch);
            self.look_to(w, i, to, dt);
            return Ok(());
        }
        (self.head.ask.id, self.head.ask.which, self.head.ask.clip) = (w.x.objects().id_at(i), w.x.part_of_id(l.at).map_or(-1, |p| p as i32), head as i32);
        Err(ask::AIM)
    }

    /// C# has said where to turn, or that there is no such part any more, which ends it.
    pub(super) fn aimed(&mut self, w: &World, i: usize, dt: f32) {
        let a = self.head.ask;
        if a.yes != 0 {
            self.look_to(w, i, (a.yaw, a.pitch), dt);
        } else if self.rows[i].look == looks::ACTIVE && w.x.part_of_id(self.looks[i].at).is_none() {
            self.rows[i].look |= looks::ENDING;
        }
    }

    /// The head of object `i` turns towards `yaw` and `pitch`.
    fn look_to(&mut self, w: &World, i: usize, (yaw, pitch): (f32, f32), dt: f32) {
        let l = &mut self.looks[i];
        let [x, y, z, r] = l.rot;
        let q = lookat_step_rot(QuatXyzw { x, y, z, w: r }, yaw, pitch, l.yaw_limit, l.pitch_limit, lookat_ease(dt));
        l.rot = [q.x, q.y, q.z, q.w];
        let Some(head) = w.x.part_of_id(l.head) else { return };
        w.p.put_rot(head, l.rot);
        w.p.mark_part(head, dirty::ANIM);
        self.moved(w, i);
    }
}
