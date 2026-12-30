//! The list in batches: a record a caster, by the key of its batch, which the GPU culls for every view of the frame.
//!
//! A staging stands as long as the list does. Then the words that move are written again, who came is put behind the others in batches
//! of its own, and who changed its batch leaves a tombstone, a record that draws nothing; and only what changed is sent. When that
//! would make too many batches or tombstones, all of it is made anew.

use alloc::vec::Vec;

use super::bakes::sets;
use super::sort::sort_by_key;
use super::{ARENA_VAO, AUDIT_EVERY, BLENDED, Batch, Casters, Head, MOVES, MOVING, OPAQUE, Pass, TRACKED, cuts, flags, mask, traits};
use crate::alloy::db::arena::layout::Fmt;
use crate::alloy::tails::cull_stage::{
    caster_stage_audit_dyn_src, caster_stage_inc_can_append, caster_stage_inc_can_tombstone, caster_stage_tally_tex_mask,
    caster_stage_use_dyn_src,
};
use crate::alloy::tails::types::CasterSrcRecPod as Source;

/// What a batch is drawn with.
pub mod stages {
    pub const SOLID: u8 = 0;
    /// Its texture cuts it.
    pub const MASK: u8 = 1;
    /// Its content pair draws it.
    pub const CONTENT: u8 = 2;
    pub const CONTENT_BLENDED: u8 = 3;
}

/// Where the fields of a key lie. What is below them all is the content pair.
const STAGE: u32 = 61;
const CUT: u32 = 58;
const VAO: u32 = 42;

/// Which batch a caster belongs into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pub key: i64,
    masked: bool,
}

pub(super) fn pack(stage: u8, cut: u8, vao: i32, content: u16) -> i64 {
    i64::from(stage & 3) << STAGE | i64::from(cut & 7) << CUT | i64::from(vao & 0xffff) << VAO | i64::from(content)
}

pub(super) fn stage_of(key: i64) -> u8 {
    (key >> STAGE & 3) as u8
}

impl Key {
    pub fn stage(self) -> u8 {
        stage_of(self.key)
    }
}

/// An empty batch of `key`, from record `start` on.
fn opened(key: i64, start: usize) -> Batch {
    let stage = stage_of(key);
    Batch {
        key,
        start: start as i32,
        len: 0,
        moving: 0,
        vao: (key >> VAO & 0xffff) as i32,
        content: if stage >= stages::CONTENT { key as u32 as i32 } else { 0 },
        stage,
        cut: if stage == stages::SOLID { cuts::CUTOUT } else { (key >> CUT & 7) as u8 },
        sets: 0,
    }
}

impl Batch {
    /// So many records more, and so many more of them that move. One that went is still among the records.
    #[inline(always)]
    fn takes(&mut self, records: i32, moving: i32) {
        (self.len, self.moving) = (self.len + records, self.moving + moving);
        self.sets = 1 << sets::ALL | u8::from(self.moving < self.len) << sets::STILL | u8::from(self.moving != 0) << sets::MOVING;
    }
}

/// What changed of a staging that stands.
#[derive(Default)]
pub(super) struct Changes {
    /// Records that changed, and that there were more.
    pub records: Vec<i32>,
    pub more: bool,
    /// Rows whose mask changed, and that there were more.
    pub masks: Vec<i32>,
    pub more_masks: bool,
    /// Rows that come behind the others, with their keys.
    row: Vec<i32>,
    key: Vec<i64>,
    /// Rows that change their batch: the row, its record, and the new key when it has one.
    move_to: Vec<(i32, i32, Option<i64>)>,
}

impl Changes {
    pub fn reset(&mut self, head: &mut Head) {
        (head.tails, head.tombstones) = (0, 0);
        self.forget_records();
        self.masks.clear();
        self.more_masks = false;
    }

    fn forget_records(&mut self) {
        self.records.clear();
        self.more = false;
    }

    pub fn record(&mut self, d: usize) {
        if self.more {
            return;
        }
        if self.records.len() < TRACKED {
            self.records.push(d as i32);
        } else {
            self.more = true;
        }
    }

    /// Row `i` may change its batch; false when there are too many that do.
    pub fn move_mask(&mut self, i: i32) -> bool {
        if !self.more_masks && !self.masks.contains(&i) {
            if self.masks.len() < MOVES {
                self.masks.push(i);
            } else {
                self.more_masks = true;
            }
        }
        !self.more_masks
    }
}

/// What a frame's staging came to, for whoever sends it. The lists are there until the next.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Staged {
    /// Records that changed, when neither `whole` nor `more`.
    pub changed: *const i32,
    pub changed_count: i32,
    pub count: i32,
    /// The first record that was put behind the others, below 0 for none.
    pub from: i32,
    /// The records of the source for the moving ones, 0 when there is none.
    pub moving: i32,
    /// It was made anew.
    pub whole: u8,
    /// More changed than were noted.
    pub more: u8,
    /// The moving ones have no source because they are too many for it, or because they are more than half.
    pub over: u8,
    pub half: u8,
    /// Their source was audited.
    pub audited: u8,
}

impl Casters {
    /// Stages the list for the frame's views.
    ///
    /// # Safety
    /// As [`Casters::refresh`].
    pub unsafe fn stage(&mut self, p: &Pass) -> Staged {
        let mut from = None;
        let stands = self.staging_stands() && self.stage_again(p, &mut from);
        if !stands {
            from = None;
            self.stage_anew(p);
        }
        let mut did = Staged {
            changed: self.changes.records.as_ptr(),
            changed_count: self.changes.records.len() as i32,
            count: self.head.staged,
            from: from.map_or(-1, |d| d as i32),
            moving: 0,
            whole: u8::from(!stands),
            more: self.changes.more.into(),
            over: 0,
            half: 0,
            audited: 0,
        };
        self.stage_moving(p, &mut did);
        self.staged_at = p.frame;
        did
    }

    pub(super) fn staging_stands(&self) -> bool {
        self.head.staged_collect == self.head.collect && self.head.staged_list == self.head.list
    }

    /// The staged words of row `i` may have moved.
    pub(super) fn note(&mut self, i: usize) {
        if self.rows[i].noted == 0 {
            self.rows[i].noted = 1;
            self.noted.push(i as i32);
        }
    }

    /// Writes the words of record `d` that move without its batch: how much it draws, and whether it moves. True when they did.
    fn write_words(&mut self, d: usize, i: usize) -> bool {
        let (r, to) = (&self.rows[i], &mut self.source[d]);
        let count = if r.off != 0 { 0 } else { r.count as u32 };
        let moves = u32::from(r.moves != 0);
        if to.index_count == count && to.set_flag == moves {
            return false;
        }
        if to.set_flag != moves {
            self.batches[to.batch as usize].takes(0, if moves != 0 { 1 } else { -1 });
        }
        (to.index_count, to.set_flag) = (count, moves);
        true
    }

    /// Record `d`, for row `i` in batch `g`.
    fn write(&mut self, p: &Pass, d: usize, i: usize, g: usize) {
        let r = &self.rows[i];
        let [(count1, first1), (count2, first2)] = self.levels(p, r.slot as usize);
        self.source[d] = Source {
            index_count: if r.off != 0 { 0 } else { r.count as u32 },
            first_index: r.first,
            base_vertex: r.base,
            slot: r.slot as u32,
            batch: g as u32,
            out_base: self.batches[g].start as u32,
            set_flag: u32::from(r.moves != 0),
            count1,
            first1,
            count2,
            first2,
        };
    }

    /// The coarser runs of the mesh `slot` draws, each with no indices for none: its model ships levels of its own, it is a character
    /// held at its whole mesh, or nobody made any. One that draws a share of its cards is none: its shadow would be thinner.
    pub(super) fn levels(&self, p: &Pass, slot: usize) -> [(u32, u32); 2] {
        let none = [(0, 0); 2];
        let Some(part) = self.part(slot) else { return none };
        let s = &self.of.scene;
        // SAFETY: a part there is; an id the table calls valid names a row.
        unsafe {
            let id = s.part_obj.add(part).read();
            let o = (id & super::INDEX_MASK) as usize;
            if (*s.objects).valid(id) && (*p.authored.add(o)).load(super::Relaxed) != 0 {
                return none;
            }
            if s.character(part, p.player).is_some_and(|own| !p.has(flags::CHARACTERS) || p.has(flags::PLAYER_WHOLE) && own) {
                return none;
            }
        }
        let range = self.range(self.recipe(slot));
        let Ok(at) = usize::try_from(range) else { return none };
        let Some(runs) = self.arena().row(at).draw(range as u32) else { return none };
        [1, 2].map(|k| if runs.gain[k - 1] == 0 { (runs.count[k] as u32, runs.first[k] as u32) } else { (0, 0) })
    }

    /// The batch row `i` belongs into, `None` when it casts nothing. With `tally` it is counted for the period line.
    pub(super) fn key_of(&mut self, p: &Pass, i: usize, tally: bool) -> Option<Key> {
        let r = self.rows[i];
        if self.arena().resident[r.format as usize & (Fmt::ALL.len() - 1)].load(super::Relaxed) == 0 {
            return None;
        }
        let vao = ARENA_VAO + i32::from(r.format);
        let (blended, faded) = (r.cls == BLENDED, r.faded != 0);
        if r.content != 0 {
            let own = p.traits_of(i32::from(r.content)) & (traits::CUTS | traits::ALPHA) != 0;
            let masked = blended || faded || r.cls != OPAQUE || own;
            if p.mask < 0 && masked || p.mask == 0 && blended {
                return None;
            }
            if p.mask != 0 || !masked {
                let cut = content_cut(r.cls == OPAQUE, faded, blended, r.cut, own);
                let stage = if blended { stages::CONTENT_BLENDED } else { stages::CONTENT };
                return Some(Key {
                    key: pack(stage, cut, vao, r.content),
                    masked: blended || cut != cuts::WHOLE,
                });
            }
        }
        let cover = r.cut == cuts::COVERAGE;
        let any = blended || faded || cover;
        let slot = r.slot as usize;
        let mask = if r.texture == 0 {
            None
        } else if let Some(part) = self.part(slot) {
            let unseen = self.unseen(p, slot, part, r.cls);
            let mask = self.mask(p, slot, part, any || unseen);
            if unseen {
                return None;
            }
            if let Some(m) = mask.filter(|_| tally) {
                self.tally(&m);
            }
            mask
        } else {
            // Nobody sits there any more: it draws nothing, in the batch of a texture nobody knows.
            let glass = p.mask_dither > 0 && (blended || faded);
            if !blended && r.cut != cuts::ENV_ALPHA || p.has(flags::MASKS) && p.mask != 0 && !cover && !glass {
                self.tally_left(r.texture);
            }
            Some(mask::Mask { name: r.texture as u32, holes: 1.0, graded: 0.0 })
        };
        let can = p.has(flags::MASKS);
        let weighs = |m: &mask::Mask| blended || r.cut != cuts::ENV_ALPHA && m.graded >= p.mask_graded;
        let by = mask.filter(|_| can && p.mask != 0).filter(|m| {
            let glass = p.mask_dither > 0 && (faded || weighs(m));
            let whole = cover || glass;
            (whole || m.holes > 0.0) && (whole || p.mask != 2 || m.holes >= p.mask_holes)
        });
        if by.is_none() && r.texture != 0 && !can && tally {
            self.head.counts.no_program += 1;
        }
        // Neither does a blended one cast that the mask cannot take.
        if by.is_some() && p.mask < 0 || by.is_none() && blended {
            return None;
        }
        let (stage, cut) = by.map_or((stages::SOLID, r.cut), |m| (stages::MASK, mask_cut(r.cut, weighs(&m))));
        Some(Key { key: pack(stage, cut, vao, 0), masked: by.is_some() })
    }

    /// Counts a texture the first time it is met.
    fn tally(&mut self, m: &mask::Mask) {
        if caster_stage_tally_tex_mask(&mut self.counted, m.name as i32) {
            self.head.counts.textures += 1;
            self.head.counts.textures_cut += i64::from(m.holes > 0.0);
        }
    }

    /// ...and one that only a row of a slot that was left still names, which nobody looked at and which is taken to be cut.
    fn tally_left(&mut self, texture: i32) {
        if caster_stage_tally_tex_mask(&mut self.counted_left, texture) {
            self.head.counts.textures += 1;
            self.head.counts.textures_cut += 1;
        }
    }

    /// Goes on with the staging there is. False when it has to be made anew.
    fn stage_again(&mut self, p: &Pass, from: &mut Option<usize>) -> bool {
        self.changes.forget_records();
        for q in 0..self.noted.len() {
            let i = self.noted[q] as usize;
            self.rows[i].noted = 0;
            if let Ok(d) = usize::try_from(self.rows[i].staged)
                && self.write_words(d, i)
            {
                self.changes.record(d);
            }
        }
        self.noted.clear();
        if p.has(flags::REFRESH_ALL) || p.frame & (AUDIT_EVERY - 1) == 0 {
            // A word that was missed has a caster drawn as it was in another frame, or among the wrong ones.
            self.head.counts.audits += 1;
            for d in 0..self.head.staged as usize {
                let Ok(i) = usize::try_from(self.row_of[d]) else { continue };
                if self.write_words(d, i) {
                    self.head.counts.stale += 1;
                    self.changes.record(d);
                }
            }
        }
        if self.changes.more_masks || !self.changes.masks.is_empty() && !self.move_masks(p, from) {
            return false;
        }
        let (was, now) = (self.head.staged_rows, self.head.count);
        was < 0 || now <= was || self.append_rows(p, was as usize, now as usize, from)
    }

    /// Puts the rows from `was` to `now` behind the others.
    fn append_rows(&mut self, p: &Pass, was: usize, now: usize, from: &mut Option<usize>) -> bool {
        if self.head.staged <= 0 || self.head.batches <= 0 || now > self.slots {
            return false;
        }
        self.changes.row.clear();
        self.changes.key.clear();
        for i in was..now {
            match self.key_of(p, i, true) {
                None => (self.rows[i].staged, self.rows[i].noted) = (-1, 0),
                Some(k) => {
                    self.changes.row.push(i as i32);
                    self.changes.key.push(k.key);
                }
            }
        }
        if !self.append(p, from) {
            return false;
        }
        self.head.staged_rows = now as i32;
        true
    }

    /// How many batches those to come open when they are put behind the last, whose keys are sorted.
    fn opens(&self) -> i32 {
        let mut last = self.head.batches.checked_sub(1).and_then(|g| self.batches.get(g as usize)).map(|b| b.key);
        let mut n = 0;
        for k in &self.changes.key {
            n += i32::from(last != Some(*k));
            last = Some(*k);
        }
        n
    }

    fn room_for(&self, batches: i32) -> bool {
        let h = &*self.head;
        caster_stage_inc_can_append(h.staged, self.changes.row.len() as i32, h.batches, batches, h.tails, self.slots as i32)
    }

    /// Puts the rows of [`Changes::row`] behind the others by their keys. False when there is no room for them, or for their batches.
    pub(super) fn append(&mut self, p: &Pass, from: &mut Option<usize>) -> bool {
        let n = self.changes.row.len();
        if n == 0 {
            return true;
        }
        if !self.room_for(0) {
            return false;
        }
        sort_by_key(&mut self.changes.key, &mut self.changes.row);
        if !self.room_for(self.opens()) {
            return false;
        }
        from.get_or_insert(self.head.staged as usize);
        for q in 0..n {
            let (i, key) = (self.changes.row[q] as usize, self.changes.key[q]);
            let d = self.head.staged as usize;
            self.head.staged += 1;
            if self.head.batches == 0 || self.batches[self.head.batches as usize - 1].key != key {
                self.batches[self.head.batches as usize] = opened(key, d);
                self.head.batches += 1;
                self.head.tails += 1;
            }
            self.rows[i].noted = 0;
            self.head.masked += i32::from(stage_of(key) != stages::SOLID);
            self.put(p, d, i, key);
        }
        true
    }

    /// Row `i` is record `d`, the next of the last batch.
    fn put(&mut self, p: &Pass, d: usize, i: usize, key: i64) {
        let g = self.head.batches as usize - 1;
        let r = &mut self.rows[i];
        r.staged = d as i32;
        self.batches[g].takes(1, i32::from(r.moves != 0));
        self.head.creatures += i32::from(r.skinned != 0);
        (self.key[d], self.row_of[d]) = (key, i as i32);
        self.write(p, d, i, g);
    }

    /// Those whose mask changed leave a tombstone where they were, and go behind the others by their new key.
    fn move_masks(&mut self, p: &Pass, from: &mut Option<usize>) -> bool {
        if self.head.staged <= 0 || self.head.batches <= 0 {
            return false;
        }
        let rows = if self.head.staged_rows >= 0 { self.head.staged_rows.min(self.head.count) } else { self.head.count };
        self.changes.move_to.clear();
        self.changes.row.clear();
        self.changes.key.clear();
        for m in 0..self.changes.masks.len() {
            let i = self.changes.masks[m];
            if !(0..rows).contains(&i) {
                continue;
            }
            let now = self.key_of(p, i as usize, true).map(|k| k.key);
            let d = self.rows[i as usize].staged;
            if now == usize::try_from(d).ok().map(|d| self.key[d]) {
                continue;
            }
            self.changes.move_to.push((i, d, now));
            if let Some(key) = now {
                self.changes.row.push(i);
                self.changes.key.push(key);
            }
        }
        if self.changes.move_to.is_empty() {
            self.changes.masks.clear();
            return true;
        }
        let (h, coming) = (&*self.head, self.changes.row.len() as i32);
        let tombs = self.changes.move_to.iter().filter(|m| m.1 >= 0).count() as i32;
        if !caster_stage_inc_can_tombstone(h.tombstones, tombs, h.staged, coming, self.slots as i32) {
            return false;
        }
        // Whether there is room is asked before anybody leaves its place, of the keys in the order they are put down in.
        sort_by_key(&mut self.changes.key, &mut self.changes.row);
        if !self.room_for(self.opens()) {
            return false;
        }
        for m in 0..self.changes.move_to.len() {
            let (i, d, _) = self.changes.move_to[m];
            if let Ok(d) = usize::try_from(d) {
                self.bury(d, i as usize);
            }
        }
        if !self.append(p, from) {
            return false;
        }
        self.changes.masks.clear();
        true
    }

    /// Record `d`, which was row `i`'s, draws nothing from here on.
    pub(super) fn bury(&mut self, d: usize, i: usize) {
        let to = &mut self.source[d];
        if to.set_flag != 0 {
            self.batches[to.batch as usize].takes(0, -1);
        }
        (to.index_count, to.set_flag) = (0, 0);
        self.head.masked -= i32::from(stage_of(self.key[d]) != stages::SOLID);
        self.head.creatures -= i32::from(self.rows[i].skinned != 0);
        self.row_of[d] = -1;
        self.rows[i].staged = -1;
        self.head.tombstones += 1;
        self.changes.record(d);
    }

    fn stage_anew(&mut self, p: &Pass) {
        (self.head.staged_collect, self.head.staged_list) = (self.head.collect, self.head.list);
        self.changes.reset(&mut self.head);
        for i in self.noted.drain(..) {
            self.rows[i as usize].noted = 0;
        }
        let rows = self.count();
        (self.head.staged, self.head.batches, self.head.masked, self.head.creatures) = (0, 0, 0, 0);
        self.head.staged_rows = rows as i32;
        let mut n = 0;
        for i in 0..rows {
            self.rows[i].staged = -1;
            let Some(k) = self.key_of(p, i, true) else { continue };
            self.head.masked += i32::from(k.masked);
            (self.key[n], self.row_of[n]) = (k.key, i as i32);
            n += 1;
        }
        sort_by_key(&mut self.key[..n], &mut self.row_of[..n]);
        for d in 0..n {
            let key = self.key[d];
            if d == 0 || key != self.key[d - 1] {
                self.batches[self.head.batches as usize] = opened(key, d);
                self.head.batches += 1;
            }
            self.put(p, d, self.row_of[d] as usize, key);
        }
        self.head.staged = n as i32;
    }

    /// The records of who moves once more, one behind the other: a view of the moving ones walks these alone. Not when they are more
    /// than half of all, for then nothing is saved.
    fn stage_moving(&mut self, p: &Pass, did: &mut Staged) {
        if !p.has(flags::MOVING_SOURCE) || self.head.staged <= 0 || self.head.moving <= 0 {
            return;
        }
        let Some(n) = self.copy_moving() else {
            did.over = 1;
            return;
        };
        if !caster_stage_use_dyn_src(n as i32, self.head.staged, MOVING as i32) {
            did.half = u8::from(n > 0);
            return;
        }
        if p.frame & (AUDIT_EVERY - 1) == 0 {
            self.audit_moving(n);
            did.audited = 1;
        }
        did.moving = n as i32;
    }

    /// `None` when there are more than there is room for.
    pub(super) fn copy_moving(&mut self) -> Option<usize> {
        let mut n = 0;
        for i in &self.moving[..self.head.moving as usize] {
            let d = self.rows[*i as usize].staged;
            if (0..self.head.staged).contains(&d) {
                *self.moving_source.get_mut(n)? = self.source[d as usize];
                n += 1;
            }
        }
        Some(n)
    }

    /// The copy has to be those staged records that a view of the moving ones would draw, no less and no more.
    pub(super) fn audit_moving(&mut self, n: usize) {
        let is = caster_stage_audit_dyn_src(&self.source, self.head.staged as usize, &self.moving_source, n);
        let c = &mut self.head.counts;
        c.source_audits += 1;
        c.source_missed += i64::from(is.want != is.dyn_count) + i64::from(is.extra > 0);
        c.source_extra += i64::from(is.extra);
    }
}

/// The cut of one that its texture cuts: one that is cut out by an alpha that `weighs` is graded, every other stands.
pub(super) fn mask_cut(cut: u8, weighs: bool) -> u8 {
    if cut == cuts::CUTOUT && weighs { cuts::GRADED } else { cut }
}

/// The cut of one that its content pair draws. A pair that makes its own alpha means coverage by it, whatever the material reflects; it
/// weighs where the pair blends by it or its object fades.
pub(super) fn content_cut(opaque: bool, faded: bool, blended: bool, cut: u8, own: bool) -> u8 {
    match cut {
        _ if opaque && faded => cuts::FADED,
        _ if opaque => cuts::WHOLE,
        cuts::COVERAGE => cuts::COVERAGE,
        cuts::ENV_ALPHA if !own => cuts::ENV_ALPHA,
        _ => mask_cut(cuts::CUTOUT, blended || faded),
    }
}
