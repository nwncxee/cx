//! What rides a part: on which one, where that puts it, and who carries whom.

use super::math::{Quat, V3, add, apart, dot4, place_of, rotate, turn_of};
use super::world::{World, index};
use super::{FOREIGN, Halt, Xforms, ask, event, flag, mark};
use crate::alloy::db::scene_db::xform::xform_snap_pose_changed;

/// `SceneDb.AttachTranslate`, `AttachNoOrientation` and `AttachGuiScale`.
const BESIDE: u8 = 1;
const UNTURNED: u8 = 3;
pub(super) const INTERFACE: u8 = 4;
/// `ObjKind.Text`.
const TEXT: u8 = 2;

/// How far up a chain the scale of the carriers counts.
pub(super) const MAX_SCALED: usize = 8;

/// What is put where it already was did not move: this near, and turned this little, the same turn said otherwise included.
const SAME_POS_SQ: f32 = 1e-10;
const SAME_ROT: f32 = 0.999_999_5;
/// How far something carried may go, squared, and turn (some 15 degrees), before the balls it is culled by are made anew.
const TOLD_POS_SQ: f32 = 0.2 * 0.2;
const TOLD_ROT: f32 = 0.991_444_9;

/// Where an object is attached.
pub(super) enum Seat {
    Nowhere,
    On { part: usize, beside: V3 },
}

impl Xforms {
    // ---- who carries whom ----

    /// `child` rides `parent`, or nobody.
    pub(super) fn link(&mut self, w: &World, child: usize, parent: u32) {
        let p = if w.lives(parent) { index(parent) } else { 0 };
        if self.rows[child].kid_of as usize == p {
            return;
        }
        self.unlink(child);
        if p == 0 || p == child {
            return;
        }
        let first = core::mem::replace(&mut self.rows[p].kid_head, child as i32);
        let c = &mut self.rows[child];
        c.kid_next = first;
        c.kid_of = p as i32;
    }

    pub(super) fn unlink(&mut self, child: usize) {
        let c = &mut self.rows[child];
        let p = core::mem::take(&mut c.kid_of) as usize;
        let next = core::mem::take(&mut c.kid_next);
        if p == 0 {
            return;
        }
        if self.rows[p].kid_head as usize == child {
            self.rows[p].kid_head = next;
            return;
        }
        let mut at = self.rows[p].kid_head as usize;
        while at != 0 {
            let k = &mut self.rows[at];
            if k.kid_next as usize == child {
                k.kid_next = next;
                return;
            }
            at = k.kid_next as usize;
        }
    }

    /// Somebody is attached to `parent`: when it goes, it has to be looked who goes with it.
    pub(super) fn note_carrier(&mut self, w: &World, parent: u32) {
        if w.lives(parent) {
            self.rows[index(parent)].carried = 1;
        }
    }

    // ---- on what ----

    /// The part object `i` is attached to, or its game's behaviour puts it on.
    pub(super) fn seat_of(&mut self, w: &World, i: usize) -> Result<Seat, Halt> {
        let up = w.obj_attach_to(i);
        if !w.lives(up) {
            return self.seat_by_behaviour(w, i);
        }
        let mut part = self.part_in_tree(w, i, up, w.obj_attach_part(i));
        // A label whose part was not found rides the root: what the game says of its place is in pixels and no place in the panel's world.
        if part.is_none() && w.obj_kind(i) == TEXT {
            part = w.parts_of(index(up)).next().filter(|&p| w.parts().live_at(p));
            self.say(event::ROOTED, i, up, 0.0);
        }
        let Some(part) = part else {
            self.head.no_part += 1;
            self.say(event::LOST, i, up, 0.0);
            return Ok(Seat::Nowhere);
        };
        // under whoever owns the part, so that a head that turns takes the helmet along at once
        let owner = w.part_obj(part);
        self.link(w, i, if w.lives(owner) { owner } else { up });
        Ok(Seat::On { part, beside: [0.0; 3] })
    }

    fn seat_by_behaviour(&mut self, w: &World, i: usize) -> Result<Seat, Halt> {
        let word = w.behaviour(i);
        if word == 0 {
            return Ok(Seat::Nowhere);
        }
        let Some(a) = self.work.answer(ask::BEHAVIOUR, i as u32) else {
            self.head.ask.word = word;
            return Err(self.question(ask::BEHAVIOUR, i, i as u32));
        };
        if a.part == FOREIGN {
            self.head.foreign += 1;
            return Ok(Seat::Nowhere);
        }
        if a.part == super::NO_PART {
            return Ok(Seat::Nowhere);
        }
        let Some(part) = w.live_part(a.part) else {
            self.head.no_part += 1;
            return Ok(Seat::Nowhere);
        };
        self.note_carrier(w, w.part_obj(part));
        self.link(w, i, w.part_obj(part));
        self.head.by_behaviour += 1;
        Ok(Seat::On { part, beside: a.pos })
    }

    /// Part `part`, for object `i`, when it is of `up`'s tree: the pieces of other models in that included, but for `i` itself and what hangs on it.
    fn part_in_tree(&mut self, w: &World, i: usize, up: u32, part: i32) -> Option<usize> {
        let part = w.live_part(part)?;
        let mut owner = w.part_obj(part);
        if owner == up {
            return Some(part);
        }
        for _ in 0..super::MAX_CHAIN {
            if !w.lives(owner) || w.obj_seam_flags(index(owner)) & w.shell.piece == 0 {
                break;
            }
            owner = w.obj_attach_to(index(owner));
            if owner == up {
                if Self::hangs_on(w, w.part_obj(part), i, up) {
                    return None;
                }
                self.head.on_piece += 1;
                return Some(part);
            }
        }
        None
    }

    /// Whether `piece` of `up`'s tree is object `i`, or is put on a part of that, by however many others. Nobody is put on a part that goes wherever he
    /// goes: he would be further off each time, and never done. Who only rides on a ring of others is met nowhere in it, and has his place.
    ///
    /// The walk has no bound that a long ring could run out of: each step has one way on, so it meets `i`, comes to an end, or comes back to `seen`, which
    /// is put where the walk is after one step more, then two, four and so on, and lies in the ring with room for all of it at some time.
    pub fn hangs_on(w: &World, mut piece: u32, i: usize, up: u32) -> bool {
        let (mut seen, mut left, mut stride) = (piece, 1u32, 1u32);
        loop {
            if piece == up || !w.lives(piece) {
                return false;
            }
            if index(piece) == i {
                return true;
            }
            piece = match w.live_part(w.obj_attach_part(index(piece))) {
                Some(part) => w.part_obj(part),
                None => return false,
            };
            if piece == seen {
                return false;
            }
            left -= 1;
            if left == 0 {
                stride = stride.saturating_mul(2);
                (seen, left) = (piece, stride);
            }
        }
    }

    // ---- where that is ----

    /// Where object `i` is on `part`.
    pub(super) fn pose_on(&mut self, w: &World, i: usize, part: usize, beside: V3) -> Result<(V3, Quat), Halt> {
        let mode = w.obj_attach_mode(i);
        let interface = if mode == INTERFACE { self.interface(i)? } else { 0.0 };
        let m = w.part_world(part);
        let mut p = add(place_of(&m), beside);
        let q = if mode == UNTURNED { w.obj_rot(i) } else { turn_of(&m) };
        if interface > 0.0 {
            p = [p[0] / interface, p[1] / interface, p[2]];
        }
        self.head.snaps += 1;
        self.head.by_mode[usize::from(mode & 7)] += 1;
        Ok((add(p, self.text_beside(w, i, mode, q)), q))
    }

    /// How far a label is beside its part, turned as that is: as long as the behaviour it was said for is there, or the manner of attachment.
    fn text_beside(&mut self, w: &World, i: usize, mode: u8, q: Quat) -> V3 {
        let word = w.text_behaviour(i);
        let by = w.text_offset(i);
        if word == 0 {
            if mode != BESIDE || by == [0.0; 3] {
                return [0.0; 3];
            }
        } else if w.behaviour(i) != word {
            w.put_text_behaviour(i, 0);
            return [0.0; 3];
        }
        self.head.beside += 1;
        rotate(by, q)
    }

    pub(super) fn same_pose(w: &World, i: usize, p: V3, q: Quat) -> bool {
        !xform_snap_pose_changed(w.obj_pos(i), w.obj_rot(i), p, q, SAME_POS_SQ, SAME_ROT)
    }

    pub(super) fn tell_pose(&mut self, i: usize, p: V3, q: Quat) {
        let r = &mut self.rows[i];
        (r.told_pos, r.told_rot) = (p, q);
        r.marks |= mark::TOLD;
    }

    /// Whether object `i` at `p`, turned by `q`, is no more where it was said to be.
    pub(super) fn drifted(&self, i: usize, p: V3, q: Quat) -> bool {
        let r = &self.rows[i];
        r.marks & mark::TOLD == 0 || apart(p, r.told_pos) > TOLD_POS_SQ || super::math::abs(dot4(q, r.told_rot)) < TOLD_ROT
    }

    // ---- when it need not be asked ----

    /// Object `i` was put on `part` as that is now.
    pub(super) fn put_on(&mut self, w: &World, i: usize, part: usize) {
        let up = w.obj_attach_to(i);
        if !w.lives(up) {
            return;
        }
        let (snap_gen, scales) = (self.part_gen[part], self.head.scales);
        let r = &mut self.rows[i];
        (r.snap_part, r.snap_gen, r.snap_scales, r.snap_to, r.snap_mode) = (part as i32, snap_gen, scales, up, w.obj_attach_mode(i));
    }

    /// Whether object `i` was composed on the very matrix its part has now, under the same scales, and nothing of it was written since. `carrier` is
    /// who asks, that was composed just now; without one the part's owner has to be composed already.
    pub(super) fn sits_still(&mut self, w: &World, i: usize, carrier: Option<usize>) -> bool {
        let r = &self.rows[i];
        if r.marks & (mark::PLACING | mark::ADJUSTED) != 0 || r.flags & (flag::MOVED | flag::CHILDREN_DUE) != 0 || r.composed_at != self.head.pose_gen {
            return false;
        }
        let up = w.obj_attach_to(i);
        let (part, mode) = (w.obj_attach_part(i), w.obj_attach_mode(i));
        if r.snap_to != up || r.snap_part != part || r.snap_mode != mode || mode == INTERFACE || mode == BESIDE || !w.lives(up) || w.text_behaviour(i) != 0 {
            return false;
        }
        let Some(part) = w.live_part(part) else { return false };
        let owner = w.part_obj(part);
        if !w.lives(owner) {
            return false;
        }
        let owner = index(owner);
        match carrier {
            Some(c) if c != owner => return false,
            None if !self.stands(w, owner) => return false,
            _ => {}
        }
        let r = &self.rows[i];
        if r.snap_gen != self.part_gen[part] {
            return false;
        }
        if !w.is_piece(i) {
            if r.snap_scales != self.head.scales {
                return false;
            }
            let (mut above, mut grown) = (owner, 1.0);
            for _ in 0..MAX_SCALED {
                if self.rows[above].marks & mark::ADJUSTED != 0 {
                    return false;
                }
                grown *= self.rows[above].vis_scale;
                let next = w.obj_attach_to(above);
                if !w.lives(next) {
                    break;
                }
                above = index(next);
            }
            // one of them may hang elsewhere than it did
            if grown != self.rows[i].from_attach {
                return false;
            }
        }
        let r = &self.rows[i];
        w.obj_pos(i) == r.from_pos && w.obj_rot(i) == r.from_rot && w.obj_scale(i) == r.from_scale
    }

    /// Whether there is nothing to do for object `i`, nor for what it carries: most of what is marked or asked about was composed when it moved.
    /// (Whether that is so of a piece of a creature takes a look at what hangs on it, which is left to the composing.)
    #[inline]
    pub fn rests(&mut self, w: &World, i: usize) -> bool {
        if i >= self.rows.n || w.obj_seam_flags(i) & w.shell.piece != 0 {
            return false;
        }
        if w.obj_attach_to(i) == 0 {
            return self.stands(w, i);
        }
        let still = self.sits_still(w, i, None);
        self.head.unchanged += i64::from(still);
        still
    }

    /// Whether nobody carries object `i` and it is composed as it is now.
    pub(super) fn stands(&mut self, w: &World, i: usize) -> bool {
        let r = &self.rows[i];
        r.composed_at == self.head.pose_gen && r.flags & flag::CHILDREN_DUE == 0 && w.obj_attach_to(i) == 0 && w.behaviour(i) == 0 && self.stale(w, i) == Ok(false)
    }
}
