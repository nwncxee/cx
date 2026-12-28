//! Who is in the list: the collect, the refresh of a list that stands, and what either says of the frame's movers, events and ghosts.

use core::sync::atomic::Ordering::Relaxed;

use super::{Caster, Casters, Did, Facts, GHOSTS, Lies, Pass, QUEUED, Seat, cuts, flags, how};
use crate::alloy::pass::lighting::caster_pass::caster_admit_classify;
use crate::alloy::pass::lighting::types::{MOVER_REASON_APPEAR, MOVER_REASON_BONE, MOVER_REASON_DANGLY, MOVER_REASON_MATRIX};
use crate::alloy::tails::types::MoverSpherePod as Sphere;

impl Casters {
    /// Brings the list up to date with a frame: whoever may have changed is looked at again while the world of casters is the one the
    /// list was collected from, and it is collected out of `order` when not.
    ///
    /// # Safety
    /// `p`'s columns have a row for each slot and object there can be, its lists as many as it says.
    pub unsafe fn refresh(&mut self, p: &Pass, order: &[i32]) -> Did {
        let did = self.up_to_date(p, order);
        self.audit(p);
        did
    }

    fn up_to_date(&mut self, p: &Pass, order: &[i32]) -> Did {
        let mut did = Did::default();
        self.arrived.sort_unstable();
        let stood = self.head.fresh_at == p.frame.wrapping_sub(1);
        let same = self.head.generation == p.generation;
        let why = if !same {
            how::WORLD
        } else if self.head.epoch != p.epoch {
            how::EPOCH
        } else if !stood {
            how::LATE
        } else if self.stand(p, &mut did) {
            return did;
        } else {
            how::POSED
        };
        if why == how::WORLD && self.head.epoch == p.epoch && stood && self.admit(p, order, &mut did) {
            did.how = how::ADMITTED;
            return did;
        }
        self.collect(p, order, &mut did);
        did.how = why;
        did
    }

    fn collect(&mut self, p: &Pass, order: &[i32], did: &mut Did) {
        self.start();
        let before = usize::try_from(self.head.before).unwrap_or(0).min(self.slots);
        self.before.clear();
        self.before.extend_from_slice(&self.rows[..before]);
        self.head.counts.no_texture = 0;
        let last = self.head.collect;
        self.head.collect += 1;
        let mut n = 0;
        for slot in order {
            let Some(slot) = usize::try_from(*slot).ok().filter(|s| *s < self.slots) else { continue };
            let Some((f, lies)) = self.cast_by(p, slot) else { continue };
            if n == self.slots {
                break;
            }
            // Who was not there in the last frame came back, whatever its record says: a mesh that could not be drawn for longer
            // than the frame its ghost stands for would else come back into views that never bake it again.
            // One whom the seat was given to since is new as well.
            let seat = self.seats[slot];
            let came = self.head.fresh_at != p.frame.wrapping_sub(1)
                || seat.cast_at < self.head.collected_at
                || seat.enroll != self.enroll(slot);
            let mesh = self.mesh[slot];
            self.fill(p, n, slot, &f, lies);
            let row = usize::try_from(seat.row).ok().filter(|i| seat.of == last && *i < before && seat.enroll == self.rows[n].enroll);
            let (mut went, mut other, mut alone) = (false, false, false);
            if let Some((i, was)) = row.map(|i| (i, self.before[i])).filter(|(_, r)| r.off == 0 && r.slot == slot as i32) {
                went = elsewhere(was.sphere, f.sphere);
                other = self.casts_otherwise(p, n, &was, mesh);
                if went || other {
                    alone = self.of_moving(&was, i, last);
                }
                if went {
                    self.leaves(p, slot, &was, alone);
                }
            }
            self.classify(p, n, slot, (came, other, alone && !came), f.turned || went, f.cloth, did);
            n += 1;
        }
        self.head.count = n as i32;
        self.head.counts.visited += n as i64;
        (self.head.offs, self.head.offs_more) = (0, 0);
        self.none_admitted();
        self.head.staged_rows = -1;
        self.changes.reset(&mut self.head);
        self.head.list = self.head.list.wrapping_add(1);
        self.sweep(p, last);
        self.masks_landed(p, false);
        self.head.still_events = self.head.events;
        self.alone_last();
        self.head.counts.ghosts += i64::from(self.head.ghosts);
        self.account(p);
        self.head.before = n as i32;
        (self.head.generation, self.head.epoch) = (p.generation, p.epoch);
        self.head.collected_at = p.frame;
        self.head.counts.collects += 1;
    }

    /// A frame's movers, events and ghosts start from none.
    fn start(&mut self) {
        let h = &mut *self.head;
        (h.movers, h.moving, h.events, h.ghosts, h.held) = (0, 0, 0, 0, 0);
        self.alone.clear();
        self.trail.clear();
        self.stirred = false;
    }

    /// The facts of a slot that may cast, and where its mesh lies.
    fn cast_by(&mut self, p: &Pass, slot: usize) -> Option<(Facts, Lies)> {
        // SAFETY: a slot there is; `refresh`'s caller vouches for the columns.
        let (held, cls) = unsafe { (p.held.add(slot).read(), (*p.columns).cls.add(slot).read()) };
        if held == 0 || cls > super::BLENDED {
            return None;
        }
        if !Self::casts(p, slot) {
            self.head.counts.no_record += 1;
            return None;
        }
        let f = self.facts(p, slot)?;
        let lies = self.lies(f.recipe)?;
        Some((f, lies))
    }

    /// May its texture cut it? One that is posed is cut only where the stage can pose it.
    fn maskable(p: &Pass, slot: usize, f: &Facts) -> bool {
        !f.skinned || f.coverage || f.faded || f.content != 0 || Self::cloth(p, slot)
    }

    fn cut_of(f: &Facts) -> u8 {
        if f.coverage {
            cuts::COVERAGE
        } else if f.env {
            cuts::ENV_ALPHA
        } else {
            cuts::CUTOUT
        }
    }

    /// What `slot` casts, as row `i`.
    fn fill(&mut self, p: &Pass, i: usize, slot: usize, f: &Facts, lies: Lies) {
        let (object, creature) = self.owner(f.part);
        let maskable = Self::maskable(p, slot, f);
        let texture = if maskable { self.diffuse(f.part, f.recipe) } else { 0 };
        if texture == 0 && f.cls == super::BLENDED && maskable {
            self.head.counts.no_texture += 1;
        }
        let noted = self.rows[i].noted;
        let staged = self.rows[i].staged;
        let seen = self.rows[i].seen;
        self.rows[i] = Caster {
            sphere: f.sphere,
            slot: slot as i32,
            enroll: self.enroll(slot),
            object,
            texture: texture as i32,
            count: lies.count,
            first: lies.first,
            base: lies.base,
            staged,
            seen,
            content: f.content,
            format: lies.format,
            cut: Self::cut_of(f),
            cls: f.cls,
            faded: f.faded.into(),
            off: 0,
            moves: self.rows[i].moves,
            skinned: f.skinned.into(),
            creature: (f.skinned || creature).into(),
            noted,
        };
        (self.seats[slot].row, self.seats[slot].of) = (i as i32, self.head.collect);
        self.mesh[slot] = lies.mesh;
    }

    /// Looks again at whoever may have changed in a list that stands. False when a caster got or lost its skeleton, or more were
    /// turned off than were noted: then it has to be collected.
    fn stand(&mut self, p: &Pass, did: &mut Did) -> bool {
        self.visits.clear();
        if p.has(flags::REFRESH_ALL | flags::TOUCHED_MORE) {
            for i in 0..self.count() {
                if !self.visit(p, i as i32) {
                    return false;
                }
            }
        } else if !self.visit_touched(p) || !self.visit_moved(p) {
            return false;
        }
        if self.head.offs_more != 0 || !self.visit_offs(p) {
            return false;
        }
        self.start();
        self.head.counts.visited += self.visits.len() as i64;
        self.head.counts.touched += i64::from(p.touched_count);
        let mut restage = false;
        for k in 0..self.visits.len() {
            let i = self.visits[k] as usize;
            let slot = self.rows[i].slot as usize;
            if self.rows[i].off != 0 {
                restage |= self.look_again(p, i, did);
                continue;
            }
            self.note(i);
            if !self.may_cast(p, i, slot) {
                self.turn_off(i);
                continue;
            }
            let sphere = self.sphere(p, slot);
            let went = self.steps(p, i, sphere);
            self.rows[i].sphere = sphere;
            let (turned, sways) = (self.turned(p, slot), Self::sways(p, slot));
            self.classify(p, i, slot, (false, false, false), turned || went, sways, did);
        }
        restage |= self.settle_events(p, self.head.events as usize);
        if restage {
            self.restage();
        }
        self.account(p);
        true
    }

    fn may_cast(&self, p: &Pass, i: usize, slot: usize) -> bool {
        Self::casts(p, slot) && self.rows[i].enroll == self.enroll(slot)
    }

    fn restage(&mut self) {
        self.head.list = self.head.list.wrapping_add(1);
        self.head.staged_rows = -1;
    }

    /// Takes who was admitted since into a list that otherwise stands, and what changed of the others. False when it cannot be done
    /// without a collect.
    fn admit(&mut self, p: &Pass, order: &[i32], did: &mut Did) -> bool {
        if p.has(flags::FLIPS_COLLECT | flags::REFRESH_ALL | flags::TOUCHED_MORE)
            || self.head.count <= 0
            || self.head.collect <= 0
            || self.head.offs_more != 0
            || self.admitted.more.load(Relaxed) != 0
            || order.is_empty()
        {
            return false;
        }
        let admitted = usize::try_from(self.admitted.count.load(Relaxed)).unwrap_or(0).min(QUEUED);
        let was = self.count();
        if was + admitted > self.slots {
            return false;
        }
        self.visits.clear();
        if !self.visit_touched(p) || !self.visit_moved(p) || !self.visit_offs(p) {
            return false;
        }
        if admitted == 0 && self.visits.is_empty() && self.arrived.is_empty() {
            return false;
        }
        self.start();
        self.head.counts.visited += self.visits.len() as i64;
        self.head.counts.touched += i64::from(p.touched_count);
        let mut restage = false;
        for k in 0..self.visits.len() {
            let i = self.visits[k] as usize;
            restage |= self.look_again(p, i, did);
        }
        let first = self.head.events as usize;
        let mut n = was;
        for q in 0..admitted {
            let slot = self.admits[q].load(Relaxed);
            let Some(slot) = usize::try_from(slot).ok().filter(|s| *s < self.slots) else { continue };
            if self.listed(slot) {
                continue;
            }
            let Some((f, lies)) = self.cast_by(p, slot) else { continue };
            self.fill(p, n, slot, &f, lies);
            (self.rows[n].staged, self.rows[n].noted, self.rows[n].seen) = (-1, 0, p.frame);
            self.classify(p, n, slot, (true, false, false), f.turned, f.cloth, did);
            n += 1;
            // Now, for one that was turned on twice is in the queue twice, and is listed by the time it comes up again.
            self.head.count = n as i32;
        }
        self.head.before = n as i32;
        self.head.counts.visited += (n - was) as i64;
        self.none_admitted();
        restage |= self.settle_events(p, first);
        if restage {
            self.restage();
        } else if self.head.staged_rows < 0 {
            self.head.staged_rows = was as i32;
        }
        self.account(p);
        self.head.generation = p.generation;
        true
    }

    /// Takes over what changed of a row, for a list that admits and for one that comes back: while it was off nobody told it that its
    /// mesh was moved or its texture arrived. True when it belongs into another batch, or its mesh lies elsewhere.
    fn look_again(&mut self, p: &Pass, i: usize, did: &mut Did) -> bool {
        let slot = self.rows[i].slot as usize;
        self.note(i);
        let now = if self.may_cast(p, i, slot) { self.facts(p, slot) } else { None };
        let Some((f, lies)) = now.and_then(|f| self.lies(f.recipe).map(|l| (f, l))) else {
            self.turn_off(i);
            return false;
        };
        let back = self.rows[i].off != 0;
        let went = !back && self.steps(p, i, f.sphere);
        self.rows[i].off = 0;
        self.rows[i].sphere = f.sphere;
        let texture = if Self::maskable(p, slot, &f) { self.diffuse(f.part, f.recipe) as i32 } else { 0 };
        let was = self.rows[i];
        let r = &was;
        let moved = lies.first != r.first || lies.base != r.base || lies.format != r.format;
        let other = texture != r.texture
            || Self::cut_of(&f) != r.cut
            || f.cls != r.cls
            || u8::from(f.faded) != r.faded
            || f.content != r.content;
        let mesh = core::mem::replace(&mut self.mesh[slot], lies.mesh);
        let mut restage = false;
        if moved || other || lies.count != r.count {
            let (object, creature) = self.owner(f.part);
            let r = &mut self.rows[i];
            (r.count, r.first, r.base, r.format) = (lies.count, lies.first, lies.base, lies.format);
            (r.texture, r.cut, r.cls, r.faded, r.content) = (texture, Self::cut_of(&f), f.cls, f.faded.into(), f.content);
            (r.object, r.skinned, r.creature) = (object, f.skinned.into(), (f.skinned || creature).into());
            restage = moved || other && self.key_of(p, i, false).map(|k| k.key) != self.drawn_by(&was);
        }
        if back && !restage && (self.head.staged_rows < 0 || (i as i32) < self.head.staged_rows) {
            let staged = usize::try_from(self.rows[i].staged).ok().map(|d| self.key[d]);
            if self.key_of(p, i, false).map(|k| k.key) != staged {
                restage = !self.staging_stands() || !self.changes.move_mask(i as i32);
            }
        }
        let otherwise = !back && self.casts_otherwise(p, i, &was, mesh);
        let alone = otherwise && self.of_moving(&was, i, self.head.collect);
        self.classify(p, i, slot, (back, otherwise, alone), f.turned || went, f.cloth, did);
        restage
    }

    /// Is the shadow of row `i` another than that of `was`, which it was, when its slot drew `mesh`? A mesh that only lies elsewhere
    /// casts as before, and so does another picture that cuts nothing. Not told of here: a fade, which moves (`Stage::write`), and a
    /// picture that arrived in this frame, whose casters `masks_landed` names.
    fn casts_otherwise(&mut self, p: &Pass, i: usize, was: &Caster, mesh: i32) -> bool {
        let r = self.rows[i];
        if self.mesh[r.slot as usize] != mesh || r.count != was.count {
            return true;
        }
        if (r.texture, r.cut, r.cls, r.content) == (was.texture, was.cut, was.cls, was.content)
            || self.arrived.binary_search(&(r.texture as u32)).is_ok()
        {
            return false;
        }
        let now = self.key_of(p, i, false);
        now.map(|k| k.key) != self.drawn_by(was) || r.texture != was.texture && now.is_some_and(|k| k.stage() != super::staging::stages::SOLID)
    }

    /// The batch the views drew `r` in, a row as it was before the frame. Only the staging knows: a texture is looked up by its slot, which
    /// may name another by now.
    fn drawn_by(&self, r: &Caster) -> Option<i64> {
        usize::try_from(r.staged).ok().map(|d| self.key[d])
    }

    /// Puts row `i` on the frame's list of whom to look at, once, whoever names it. False when it got or lost its skeleton.
    fn visit(&mut self, p: &Pass, i: i32) -> bool {
        let Some(at) = usize::try_from(i).ok().filter(|i| *i < self.slots) else { return true };
        if self.rows[at].seen == p.frame {
            return true;
        }
        self.rows[at].seen = p.frame;
        let slot = self.rows[at].slot as usize;
        if self.may_cast(p, at, slot) && Self::skinned(p, slot) != (self.rows[at].skinned != 0) {
            return false;
        }
        self.visits.push(i);
        true
    }

    fn visit_touched(&mut self, p: &Pass) -> bool {
        for k in 0..usize::try_from(p.touched_count).unwrap_or(0).min(self.slots) {
            // SAFETY: `refresh`'s caller vouches for so many.
            let slot = unsafe { (*p.touched.add(k)).load(Relaxed) };
            let Some(slot) = usize::try_from(slot).ok().filter(|s| *s < self.slots) else { continue };
            let Seat { row, of, .. } = self.seats[slot];
            if of == self.head.collect && !self.visit(p, row) {
                return false;
            }
        }
        true
    }

    /// Whoever was of the moving ones in the last frame: nothing else says that one stopped.
    fn visit_moved(&mut self, p: &Pass) -> bool {
        (0..self.moved_before.len()).all(|q| self.visit(p, self.moved_before[q]))
    }

    fn visit_offs(&mut self, p: &Pass) -> bool {
        let n = usize::try_from(self.head.offs).unwrap_or(0).min(QUEUED);
        if !(0..n).all(|q| self.visit(p, self.offs[q])) {
            return false;
        }
        self.head.offs = 0;
        true
    }

    /// Row `i` casts no more.
    fn turn_off(&mut self, i: usize) {
        if self.rows[i].off != 0 {
            return;
        }
        self.rows[i].off = 1;
        let of_moving = self.of_moving(&self.rows[i], i, self.head.collect);
        let (sphere, slot) = (self.rows[i].sphere, self.rows[i].slot as usize);
        // A collect it comes back in takes it for new: the maps are without it from here on.
        self.seats[slot].cast_at = i32::MIN;
        self.ghost(sphere, of_moving, false);
    }

    /// Did only the moving ones' views draw `r`, row `i` of collect `of`, in the last frame? The row itself knows when that frame was
    /// staged, and else the staging of its list.
    #[inline(always)]
    fn of_moving(&self, r: &Caster, i: usize, of: i32) -> bool {
        r.moves != 0
            && (self.staged_at == self.head.fresh_at
                || self.head.staged_collect == of
                    && usize::try_from(r.staged).is_ok_and(|d| {
                        (d as i64) < i64::from(self.head.staged)
                            && self.row_of[d] == i as i32
                            && self.source[d].set_flag != 0
                            && self.source[d].index_count != 0
                    }))
    }

    /// Row `i` is at `to` now, which the views that see it there hear of. True when it was elsewhere: those that saw it there hear too.
    #[inline(always)]
    fn steps(&mut self, p: &Pass, i: usize, to: [f32; 4]) -> bool {
        let went = elsewhere(self.rows[i].sphere, to);
        if went {
            let was = self.rows[i];
            self.leaves(p, was.slot as usize, &was, self.of_moving(&was, i, self.head.collect));
        }
        went
    }

    /// `slot` stood where `was` did and does no more. One that stood was in the maps of those that do, and leaves them however short its
    /// step is. One that is `alone` was in none of them; and if it moved in the last frame too, whoever saw it then bakes once more
    /// anyway, but for the sun's maps of what moves, which ask the trail. What is slight has none of those baked by moving.
    #[inline(always)]
    fn leaves(&mut self, p: &Pass, slot: usize, was: &Caster, alone: bool) {
        let slight = alone && was.creature == 0 && was.sphere[3] < p.least;
        if !alone || self.seats[slot].moved_at != p.frame.wrapping_sub(1) {
            self.ghost(was.sphere, alone, slight);
        } else if !slight {
            let [cx, cy, cz, radius] = was.sphere;
            self.trail.push(Sphere { cx, cy, cz, radius });
        }
    }

    /// A caster that went is a mover at the last sphere it had, which names the views it stood in. For more than there is room for,
    /// or one with no place, every view is baked again, or each of what moves when it was in no other.
    pub(super) fn ghost(&mut self, [cx, cy, cz, radius]: [f32; 4], of_moving: bool, slight: bool) {
        let n = usize::try_from(self.head.ghosts).unwrap_or(GHOSTS);
        if n >= GHOSTS || !(radius > 0.0) {
            if of_moving && radius > 0.0 {
                self.stirred = true;
            } else {
                self.head.invalidate = 1;
            }
            return;
        }
        self.ghosts[n] = Sphere { cx, cy, cz, radius };
        (self.ghost_moved[n], self.ghost_slight[n]) = (of_moving.into(), slight.into());
        self.head.ghosts += 1;
    }

    /// Whoever cast in the last frame, by collect `last`, and does not in this one is a ghost where the views have it: its slot may speak
    /// of another by now. One that was turned off was a ghost then.
    fn sweep(&mut self, p: &Pass, last: i32) {
        for q in 0..self.before.len() {
            let was = self.before[q];
            let seat = &self.seats[was.slot as usize];
            if was.off != 0 || seat.cast_at == p.frame && seat.enroll == was.enroll {
                continue;
            }
            let alone = self.of_moving(&was, q, last);
            self.ghost(was.sphere, alone, false);
        }
    }

    /// The events only the moving ones' views have to know of go behind the others.
    fn alone_last(&mut self) {
        for q in 0..self.alone.len() {
            if let Some(to) = self.events.get_mut(self.head.events as usize) {
                *to = self.alone[q];
                self.head.events += 1;
                self.head.counts.dynamic_only += 1;
            }
        }
    }

    /// Says of a caster, for a collect and a refresh alike, whether it moves and which views have to know. One that stands still
    /// casts as well; it only has nothing baked again. One that casts otherwise than in the last frame is as one that `came`, and when it
    /// was `alone` in the moving ones' views and still is, no other has to know.
    #[allow(clippy::too_many_arguments, reason = "they are the question")]
    fn classify(
        &mut self, p: &Pass, i: usize, slot: usize, (came, other, alone): (bool, bool, bool), turned: bool, sways: bool, did: &mut Did,
    ) {
        let came = came || other;
        let (skinned, creature, radius) = (self.rows[i].skinned != 0, self.rows[i].creature != 0, self.rows[i].sphere[3]);
        let seat = &mut self.seats[slot];
        let is = caster_admit_classify(
            Self::cloth(p, slot),
            skinned,
            came,
            turned,
            sways,
            creature,
            p.frame,
            p.hold,
            seat.moved_at,
            seat.moves,
        );
        (seat.moved_at, seat.moves, seat.cast_at) = (is.new_dyn_stamp, is.new_move_hits, p.frame);
        seat.enroll = self.rows[i].enroll;
        let h = &mut *self.head;
        match is.mover_reason {
            MOVER_REASON_BONE => h.counts.posed += 1,
            MOVER_REASON_APPEAR => {
                h.counts.came += 1;
                did.came += 1;
            }
            MOVER_REASON_MATRIX => {
                h.counts.turned += 1;
                h.counts.turned_radius += radius;
                if radius > h.counts.turned_most {
                    (h.counts.turned_most, h.counts.turned_most_slot) = (radius, slot as i32);
                }
            }
            MOVER_REASON_DANGLY => h.counts.cloths += 1,
            _ => {}
        }
        if is.mover != 0 {
            self.movers[h.movers as usize] = i as i32;
            h.movers += 1;
            did.movers += 1;
        }
        self.rows[i].moves = is.dyn_now;
        if is.dyn_now != 0 {
            self.moving[h.moving as usize] = i as i32;
            h.moving += 1;
        }
        h.held += i32::from(is.held_still != 0);
        if is.static_event != 0 && alone && is.dyn_now != 0 {
            self.alone.push(i as i32);
        } else if is.static_event != 0 {
            self.events[h.events as usize] = i as i32;
            h.events += 1;
            did.flips += i32::from(!came);
        }
    }

    /// What arrived for the masks is among the events; of them those from `first` on that only the moving ones' views have to know of
    /// go behind the others. True when the staging has to be made anew.
    fn settle_events(&mut self, p: &Pass, first: usize) -> bool {
        let restage = self.masks_landed(p, true);
        let n = self.head.events as usize;
        let rows = &self.rows;
        let still = first + still_first(&mut self.events[first..n], |i| rows[i as usize].moves != 0);
        self.head.still_events = still as i32;
        self.head.counts.dynamic_only += (n - still) as i64;
        self.alone_last();
        restage
    }

    /// The textures that arrived may cut their casters otherwise, which is an event for each. In a list that stands one that belongs
    /// into another batch now is moved there; true when that is too much for the staging as it is.
    fn masks_landed(&mut self, p: &Pass, stands: bool) -> bool {
        if self.arrived.is_empty() {
            return false;
        }
        let mut restage = false;
        for i in 0..self.count() {
            let r = self.rows[i];
            if r.off != 0 {
                continue;
            }
            let Some(part) = self.part(r.slot as usize) else { continue };
            let texture = self.diffuse(part, self.recipe(r.slot as usize));
            if texture == 0 || self.arrived.binary_search(&texture).is_err() {
                continue;
            }
            if stands {
                let now = self.key_of(p, i, false);
                let was = usize::try_from(r.staged).ok().map(|d| self.key[d]);
                if now.map(|k| k.key) == was {
                    // The batch stays, and the holes may be finer than the preview's.
                    if now.is_some_and(|k| k.stage() != super::staging::stages::SOLID) {
                        self.event(i);
                    }
                    continue;
                }
                if self.head.staged_rows < 0 || (i as i32) < self.head.staged_rows {
                    restage |= !self.staging_stands() || !self.changes.move_mask(i as i32);
                }
            }
            self.event(i);
        }
        self.arrived.clear();
        restage
    }

    /// Row `i` changed what the still ones' views show.
    fn event(&mut self, i: usize) {
        let h = &mut *self.head;
        if let Some(to) = self.events.get_mut(h.events as usize) {
            *to = i as i32;
            h.events += 1;
        }
        if let Some(to) = self.movers.get_mut(h.movers as usize) {
            *to = i as i32;
            h.movers += 1;
        }
    }

    /// The period's sums, and what the next frame looks at again.
    fn account(&mut self, p: &Pass) {
        let h = &mut *self.head;
        h.counts.listed += i64::from(h.count);
        h.counts.movers += i64::from(h.movers);
        h.fresh_at = p.frame;
        self.moved_before.clear();
        self.moved_before.extend_from_slice(&self.moving[..h.moving as usize]);
        self.gather_spheres(p.least);
    }
}

/// What a caster may creep and still be where it was, as the stage has it when it says who moved.
const CREEP: f32 = 1e-2;

/// Is the ball `to` another than `was`?
#[inline(always)]
fn elsewhere(was: [f32; 4], to: [f32; 4]) -> bool {
    (0..4).any(|k| (to[k] - was[k]).abs() > CREEP)
}

/// Puts those of `events` that are `moving` behind the others, and says how many others there are. Their order is not kept.
pub(super) fn still_first(events: &mut [i32], moving: impl Fn(i32) -> bool) -> usize {
    let (mut q, mut end) = (0, events.len());
    while q < end {
        if moving(events[q]) {
            end -= 1;
            events.swap(q, end);
        } else {
            q += 1;
        }
    }
    end
}
