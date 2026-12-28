//! The stage of a part the fold changed, ahead of any pass: its record, its bounds and whether it casts, so that who is out of view
//! casts from where it stands now. It is drawn with what the pass finds, so nothing here is of a rank: no row, no dissolve.

use core::sync::atomic::Ordering::Relaxed;

use super::{caster_fades, At, BLENDED, CUTOUT, NO_SHADOW, NO_SHADOW_BIT, Out, SKY, Stage, Todo, Wrote, facts, stamp_caster, touch, write_frame};
use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::stage::{Columns, Pass};
use crate::alloy::renderer_scene::move_levels;

/// A seat to stage, with what only C# knows of it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seated {
    pub slot: i32,
    /// [`facts::EFFECT`], [`facts::BARE`], [`facts::DEFORMS`], [`facts::CASTS`] and [`facts::GONE`].
    pub facts: u32,
    /// The shader feature it draws with, posed or not.
    pub feat: i32,
    /// How far its rig swings from where it rests.
    pub slack: f32,
    /// The mask of the maps that are bound.
    pub maps: i32,
}

impl Stage {
    /// Writes the `n` seats at `seats`, in that order, each with up to two entries on the lists of `p`.
    ///
    /// # Safety
    /// The columns are as [`Stage::write`] wants them and no worker is about; `p`'s lists have room for `2 * n`. Its lists by rank are
    /// not looked at.
    pub unsafe fn fold(&self, p: &Pass, seats: *const Seated, n: usize) -> Wrote {
        let mut out = Out { dirty: p.dirty, touched: p.touched, bounds: p.bounds, did: Wrote::default() };
        for k in 0..n {
            // SAFETY: as said.
            unsafe {
                let one = &*seats.add(k);
                if let Some(at) = self.at_slot(p, 0, one.slot) {
                    self.fold_one(p, &*p.columns, at, one, &mut out);
                }
            }
        }
        out.did
    }

    /// # Safety
    /// As [`Self::fold`].
    unsafe fn fold_one(&self, p: &Pass, c: &Columns, at: At, one: &Seated, out: &mut Out) {
        let todo = Todo { facts: one.facts, feat: one.feat, slack: one.slack, ..Todo::default() };
        // SAFETY: a slot, part, recipe and object of the tables.
        unsafe {
            let i = at.slot;
            let s = &self.scene;
            let gate = &*self.seats.gate.add(i);
            let enroll = gate.enroll.load(Relaxed);
            let enrolled = gate.rec_enroll.load(Relaxed) != enroll;
            let stale = gate.rec_gen.load(Relaxed) != p.epoch || enrolled;
            let r = &mut *p.record.add(i);
            // whether the camera cuts it is the pass's to say: another answer here would be written twice a frame
            let dissolve = if stale { 0.0 } else { r.dissolve };
            let mut f = self.frame(p, c, at, one.feat, dissolve, one.maps);
            let cls = c.cls.add(i).read();
            if at.lit && (cls == BLENDED || cls <= CUTOUT && f.alpha < 1.0) && one.facts & facts::BARE != 0 {
                f.slots = (f.slots as i32 | NO_SHADOW_BIT) as f32;
            }
            let key = self.cast_key(p, at, cls, c.decal.add(i).read() != 0, one.facts & facts::CASTS != 0);
            let casts_anew = stale || c.cast_key.add(i).read() != key;

            let (was_wet, was_hidden) = (r.ext[2][1], r.ext[2][3]);
            if stale {
                self.write_stable(p, c, at, r, one.facts & facts::EFFECT != 0, &mut out.did);
            }
            let hidden = 1.0 - s.part_reveal.add(at.part).read();
            r.ext[2][3] = hidden;
            let mut other = was_hidden != hidden;
            if at.lit {
                let want = self.wetness(p, (*p.params.add(i)).ext[2][1], at.object);
                other |= was_wet != want;
                r.ext[2][1] = want;
            }
            // the pass sees the record where it is put here, so the step of a mover is told here
            let went = move_levels(&r.model, &f.model);
            let (caster_moved, moved) = (went.caster_moved != 0, went.mover_moved != 0);
            // a pose that began or ended out of view: who bends is not culled by where it rests, and who rests is
            let bends_anew = r.feat[1] != f.feat[1];
            // folded twice in a frame, it keeps the past that its pose has; who jumped has none, and no pass could tell it from here
            let roll = gate.rec_frame.load(Relaxed) != p.frame;
            let fades = caster_fades(c.fading.add(i).read() != 0, s.part_fade.add(at.part).read(), r.alpha, f.alpha);
            let written = write_frame(r, &f, roll, stale || went.teleported != 0, moved);
            if stale || written || other {
                out.send(i);
            }
            stamp_caster(p, c, i, &f.model, caster_moved || enrolled || fades, moved);
            if moved {
                c.moved_at.add(i).write(p.frame);
            }
            gate.rec_gen.store(p.epoch, Relaxed);
            gate.rec_enroll.store(enroll, Relaxed);
            gate.rec_frame.store(p.frame, Relaxed);
            if stale || caster_moved || moved || bends_anew {
                self.write_bounds(p, c, at, &todo, &f.model, out);
            }
            if stale || written {
                let still_box = self.write_box(p, c, at, &f.model, out);
                out.touch(i, if still_box { touch::STILL_BOX } else { 0 });
            }
            if casts_anew {
                self.write_cast(p, c, at, enroll, one.facts, out);
                c.cast_key.add(i).write(key);
            }
        }
    }

    /// All that whether the slot casts hangs on, in a word that is never 0.
    ///
    /// # Safety
    /// As [`Self::fold`].
    unsafe fn cast_key(&self, p: &Pass, at: At, cls: u8, decal: bool, content: bool) -> u32 {
        let s = &self.scene;
        // SAFETY: a part and an object of the tables; a scene the table calls valid is a row of it.
        unsafe {
            let (o, part) = (at.object, at.part);
            let scene = s.obj_scene.add(o).read();
            let world = (*s.scenes).valid(scene) && s.scene_is_world.add((scene & INDEX_MASK) as usize).read() != 0;
            let tint = (*s.obj_tint.add(o))[3];
            let alpha = s.part_alpha.add(part).read() * self.object_alpha(p, o, tint, at.lit);
            let seen = if alpha <= 0.0 { 0 } else if alpha < 1.0 { 1 } else { 2 };
            let tree = s.part_lod_tree.add(part).read();
            let level_shown = tree == 0 || i32::from(tree) == i32::from(s.obj_lod_shown.add(o).read()) + 1;
            let bits = [
                (world, 0),
                (s.obj_flags.add(o).read() & (NO_SHADOW | SKY) == 0, 1),
                (s.obj_visible.add(o).read() != 0, 2),
                (s.part_enabled.add(part).read() != 0, 3),
                (s.part_merged.add(part).read() == 0, 4),
                (s.part_fade.add(part).read() < 1.0, 5),
                (tint <= 0.0, 6),
                (level_shown, 9),
                (at.posed, 13),
                (true, 14),
                (cls == BLENDED && at.posed && content, 15),
                (decal, 16),
            ];
            bits.iter().fold(seen << 7 | u32::from(cls & 7) << 10, |key, &(is, bit)| key | u32::from(is) << bit)
        }
    }
}
