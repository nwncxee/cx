//! A slot from its acquire to its retirement, with everything that follows it: what is buried, who is told, what is reset.

use super::sampler::ALL_AXES;
use super::shared::{Cell, count};
use super::*;
use crate::graphics::tex_coverage::COV_UNKNOWN;
use crate::graphics::tex_table::{STATE_IDLE, STATE_LOADING, key_of_utf16};

/// What an acquire answers.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Acquired {
    /// The texture, or 0 for none.
    pub id: u32,
    /// The caller is to offer the slot's load.
    pub offer: u8,
    /// Why there is none: 1 no such name or cell can be, 2 every slot is in use.
    pub refused: u8,
    /// The slot is this name's from now on.
    pub fresh: u8,
}

/// An image as it lands.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Image {
    pub handle: u64,
    pub bytes: i64,
    pub name: u32,
    pub plt_layers: u16,
    pub coverage: u8,
    pub holes: u8,
    pub graded: u8,
    pub bumpy: u8,
    pub env_map: u8,
}

/// What to do with a result that came back.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arrival {
    /// Not wanted any more; what it made is buried.
    Stale,
    File,
    /// File it, and a load that has to wait goes the urgent way again.
    FileUrgent,
}

/// What a reset did to a slot.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reset {
    Untouched,
    Retired,
    /// It loads again under the same id, and waits its turn already.
    Reloads,
    /// As above, and the caller is to queue it.
    Queue,
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    let fold = |c: &u16| if (65..=90).contains(c) { c + 32 } else { *c };
    a.len() == b.len() && a.iter().map(fold).eq(b.iter().map(fold))
}

impl TexSlots {
    /// The slot that holds `(name, cell)`, or the bucket it would go into. The name is compared at the hit too: a hash
    /// is no identity.
    fn find(&self, key: u64, name: &[u16], cell: i32) -> Result<usize, Option<usize>> {
        let (t, home) = (&self.book.table, hash_bucket(key));
        let mut free = None;
        for step in 0..HASH_SIZE {
            let b = (home + step) & HASH_MASK;
            match t.hash[b] {
                0 => return Err(free.or(Some(b))),
                s if s > 0 => {
                    let i = s as usize;
                    if t.key[i] == key && t.cell[i] == cell && t.state[i] != STATE_FREE && same_name(&self.book.names[i], name) {
                        return Ok(i);
                    }
                }
                _ => free = free.or(Some(b)),
            }
        }
        Err(free)
    }

    /// One reference to the texture of that name, loading if it was not here. `cuts` counts only with an offer.
    pub fn acquire(&mut self, name: &[u16], cell: i32, kind: u8, cuts: bool, now_ms: i64) -> Acquired {
        count(&self.lent.head.counts.acquires);
        if name.is_empty() || !(0..MAX_CELLS).contains(&cell) {
            return Acquired { refused: 1, ..Acquired::default() };
        }
        let key = key_of_utf16(name, cell);
        let mut at = self.find(key, name, cell);
        if at.is_err() && self.make_room() {
            at = self.find(key, name, cell);
        }
        let got = match at {
            Ok(i) => self.acquire_held(i, now_ms),
            Err(bucket) => self.acquire_new(key, name, cell, kind, bucket),
        };
        if got.offer != 0 && cuts {
            self.lent.cuts[slot_of(got.id)].set(1);
        }
        self.settle();
        got
    }

    /// Idle textures go, the longest idle first, until a new one has a slot or none is idle. Did any?
    fn make_room(&mut self) -> bool {
        let mut any = false;
        while let Some(gone) = self.book.table.make_room() {
            self.empty(gone, true);
            any = true;
        }
        any
    }

    fn acquire_held(&mut self, i: usize, now_ms: i64) -> Acquired {
        count(&self.lent.head.counts.hits);
        let was_idle = self.book.table.state[i] == STATE_IDLE;
        let o = self.book.table.acquire_hit(i, now_ms);
        let wished = self.lent.wish[i].get() != 0;
        if o.need_remint != 0 && !wished || was_idle && wished {
            self.lent.wish[i].set(1);
            self.book.sampler.push_back(i as i32);
        }
        self.publish(i);
        if o.serial_bumped != 0 {
            self.invalidate();
        }
        Acquired { id: o.tex_id, offer: o.offer, ..Acquired::default() }
    }

    fn acquire_new(&mut self, key: u64, name: &[u16], cell: i32, kind: u8, bucket: Option<usize>) -> Acquired {
        let Some(o) = bucket.map(|b| self.book.table.acquire_new(key, cell, b)).filter(|o| o.ok != 0) else {
            count(&self.lent.head.counts.full);
            return Acquired { refused: 2, ..Acquired::default() };
        };
        let (i, s) = (o.slot as usize, &*self.lent);
        s.asked[i].set(kind);
        s.name[i].set(0);
        s.handle[i].set(0);
        s.cuts[i].set(0);
        s.overrides[i].set(0);
        self.book.names[i].clear();
        self.book.names[i].extend_from_slice(name);
        self.fresh_image(i);
        self.publish(i);
        Acquired { id: o.tex_id, offer: 1, fresh: 1, refused: 0 }
    }

    /// Every column that describes the image and not the request, back to what a new slot has.
    fn fresh_image(&mut self, i: usize) {
        self.end_busy(i);
        let s = &*self.lent;
        s.urgent[i].set(0);
        s.kind[i].set(s.asked[i].get());
        s.mean_ok[i].set(0);
        s.plt_layers[i].set(0);
        s.wish[i].set(0);
        self.forget_content(i);
        self.txi_words(i, ALL_AXES, Sampler(4));
    }

    /// What the pixels and the `.txi` said.
    fn forget_content(&mut self, i: usize) {
        let s = &*self.lent;
        for c in [&s.coverage, &s.holes, &s.graded, &s.bumpy, &s.env_map, &s.txi_blend, &s.txi_decal] {
            c[i].set(0);
        }
        self.end_motion(i);
        self.book.sources[i] = None;
    }

    /// The table let go of slot `i`: so does everything else. With `bury` its image and handle go to the device's
    /// queues; without, the device is gone too.
    fn empty(&mut self, i: usize, bury: bool) {
        self.mask_settled(i);
        self.lent.stream_watch[i].set(0);
        self.lent.reset_source[i].set(0);
        self.book.refused.forget(i);
        if bury {
            if self.lent.bytes[i].get() != 0 {
                self.refused_anew();
            }
            self.bury(i);
        }
        self.lent.handle[i].set(0);
        self.lent.name[i].set(0);
        self.lent.urgent[i].set(0);
        self.end_busy(i);
        self.take_inbox();
        self.book.deps.take(i, |_| {});
        self.book.names[i].clear();
        self.forget_content(i);
        self.publish(i);
        self.note_coverage(i);
        self.invalidate();
        count(&self.lent.head.counts.retired);
        if self.book.table.worn(i) {
            count(&self.lent.head.counts.worn);
        }
    }

    /// Slot `i` leaves the table: its generation moves on, so every id of it is dead. One that holds no texture is left as
    /// it is, not counted out twice.
    pub fn retire(&mut self, i: usize) {
        if self.book.table.state[i] == STATE_FREE {
            return;
        }
        self.book.table.retire(i);
        self.empty(i, true);
        self.settle();
    }

    /// Lets go of an unreferenced texture so the next acquire reads its file again.
    pub fn forget(&mut self, name: &[u16], cell: i32) -> bool {
        if name.is_empty() || !(0..MAX_CELLS).contains(&cell) {
            return false;
        }
        match self.find(key_of_utf16(name, cell), name, cell) {
            Ok(i) if self.book.table.refs[i] <= 0 => {
                self.retire(i);
                true
            }
            _ => false,
        }
    }

    /// Drops one reference. The last leaves the slot idle: image and bytes kept, handle let go.
    pub fn release(&mut self, id: u32) {
        let o = self.book.table.release(id);
        if o.valid == 0 {
            return;
        }
        let i = o.slot as usize;
        if o.retired != 0 {
            self.empty(i, true);
        } else {
            if o.became_idle != 0 {
                self.drop_value(self.lent.handle[i].get());
                self.lent.handle[i].set(0);
            }
            self.publish(i);
        }
        self.settle();
    }

    /// Another module resolves every name its own way: the idle go, and a held one leaves the index and goes at its
    /// last release. How many of each.
    pub fn module_edge(&mut self) -> (i32, i32) {
        let (mut retired, mut detached) = (0, 0);
        while let Ok(i) = usize::try_from(self.book.table.idle.head) {
            self.retire(i);
            retired += 1;
        }
        for i in 1..self.book.table.high {
            if self.book.table.state[i] != STATE_FREE && !self.book.table.detached[i] {
                self.detach(i);
                detached += 1;
            }
        }
        (retired, detached)
    }

    pub fn detach(&mut self, i: usize) {
        self.book.table.detach(i);
        self.publish(i);
    }

    /// The file under slot `i`'s name changed. A held slot keeps its id and loads again under a new revision.
    pub fn reset(&mut self, i: usize, mark: MarkPart<'_>) -> Reset {
        if self.book.table.state[i] == STATE_FREE || self.book.table.detached[i] {
            return Reset::Untouched;
        }
        let o = self.book.table.reset_slot(i);
        if o.retired != 0 {
            self.empty(i, true);
            self.settle();
            return Reset::Retired;
        }
        self.bury(i);
        self.book.refused.forget(i);
        self.lent.stream_watch[i].set(0);
        self.fresh_image(i);
        self.publish(i);
        self.note_coverage(i);
        self.invalidate();
        self.tell(i, mark);
        self.lent.mask_watch[i].set(1);
        self.lent.reset_source[i].set(1);
        self.settle();
        if o.enqueue_waiting != 0 { Reset::Queue } else { Reset::Reloads }
    }

    // ---- the load ----

    /// The resource tables resolved slot `i`'s name to `kind`; with `flight` its job is on the way.
    pub fn located(&mut self, i: usize, kind: u8, flight: bool) {
        self.lent.kind[i].set(kind);
        self.book.table.bump_serial();
        if flight {
            self.book.table.pend[i] = PEND_FLIGHT;
        }
        self.publish(i);
        self.settle();
    }

    pub fn set_pend(&mut self, i: usize, pend: u8) {
        self.book.table.pend[i] = pend;
        self.publish(i);
    }

    /// The material words of slot `i`'s `.txi`, read by the game thread.
    pub fn txi_material(&mut self, i: usize, blend: u8, decal: bool) {
        if !self.write_material(i, blend, decal) {
            return;
        }
        self.note_coverage(i);
        self.book.table.bump_serial();
        if matches!(self.book.table.state[i], STATE_RESIDENT | STATE_FAILED) {
            self.invalidate();
        }
        self.settle();
    }

    pub(super) fn write_material(&self, i: usize, blend: u8, decal: bool) -> bool {
        let (b, d) = (&self.lent.txi_blend[i], &self.lent.txi_decal[i]);
        let moved = (b.get(), d.get()) != (blend, u8::from(decal));
        b.set(blend);
        d.set(u8::from(decal));
        moved
    }

    pub fn set_mean(&self, id: u32, revision: u32, mean: Option<[f32; 3]>) {
        if self.current(id, revision) {
            self.write_mean(slot_of(id), mean);
        }
    }

    pub(super) fn write_mean(&self, i: usize, mean: Option<[f32; 3]>) {
        let (s, m) = (&*self.lent, mean.unwrap_or_default());
        for (c, v) in [&s.mean_r, &s.mean_g, &s.mean_b].into_iter().zip(m) {
            c[i].set(v.to_bits());
        }
        s.mean_ok[i].set(u8::from(mean.is_some()));
    }

    /// A visible panel wants this one first. True when the caller is to offer it the urgent way; a load that waits for
    /// a busy store goes that way when its wait is over.
    pub fn promote(&mut self, id: u32, now_ms: i64) -> bool {
        let i = slot_of(id);
        if !self.valid(id) || self.landed(i) {
            return false;
        }
        if self.lent.urgent[i].get() != 0 || self.book.table.state[i] != STATE_LOADING && !self.retry_failed(id, now_ms) {
            return false;
        }
        if self.lent.busy[i].get() != 0 {
            self.lent.busy_urgent[i].set(1);
            return false;
        }
        self.lent.urgent[i].set(1);
        true
    }

    /// The urgent job [`promote`](Self::promote) announced is not coming.
    pub fn urgent_done(&self, i: usize) {
        self.lent.urgent[i].set(0);
    }

    // ---- the result ----

    /// A result came back for `(id, revision)`. A preview leaves the slot's urgent job queued.
    pub fn arrive(&mut self, id: u32, revision: u32, name: u32, handle: u64, failed: bool, preview: bool) -> Arrival {
        let i = slot_of(id);
        let current = self.book.table.check_arrival(id, revision);
        if current {
            self.publish(i);
        }
        if !current || self.landed(i) || failed && self.settled(i) {
            self.discard(name, handle);
            self.settle();
            return Arrival::Stale;
        }
        let urgent = self.lent.urgent[i].get() != 0;
        if !preview {
            self.lent.urgent[i].set(0);
        }
        if urgent { Arrival::FileUrgent } else { Arrival::File }
    }

    /// Slot `i` failed and nobody asked for it since: another load of the same time that fails says nothing new.
    fn settled(&self, i: usize) -> bool {
        self.book.table.state[i] == STATE_FAILED && !self.book.refused.is_asked(i)
    }

    /// The game thread uploaded this one itself, with `sampler`. False, and the upload buried, when the slot wants it
    /// no more.
    pub fn arrive_now(&mut self, id: u32, revision: u32, name: u32, handle: u64, sampler: Sampler) -> bool {
        let i = slot_of(id);
        if !self.current(id, revision) || self.landed(i) {
            self.drop_value(handle);
            self.book.graves.push_back(name);
            self.settle();
            return false;
        }
        if self.sampler_of(i) == sampler {
            self.lent.wish[i].set(0);
        }
        self.book.table.check_arrival(id, revision);
        self.publish(i);
        self.lent.urgent[i].set(0);
        self.end_busy(i);
        true
    }

    /// The whole image is here, in the place of a preview if there was one. A second one for a slot is buried.
    pub fn land(&mut self, id: u32, image: &Image, mark: MarkPart<'_>) {
        let gave_up = self.valid(id) && self.book.table.state[slot_of(id)] == STATE_FAILED;
        let o = self.book.table.land(id, image.bytes, image.handle != 0);
        if o.reject_dup != 0 {
            self.book.graves.push_back(image.name);
            self.drop_value(image.handle);
        }
        if o.accepted == 0 {
            self.settle();
            return;
        }
        let i = o.slot as usize;
        if o.replaced_preview != 0 {
            self.bury(i);
        }
        self.book.refused.forget(i);
        if gave_up {
            self.book.refused.came_back();
        }
        self.mask_settled(i);
        self.stream_landed(i, id, o.replaced_preview != 0, image.coverage, image.env_map != 0);
        let s = &*self.lent;
        let moved = (s.coverage[i].get(), s.bumpy[i].get(), s.env_map[i].get(), s.plt_layers[i].get())
            != (image.coverage, image.bumpy, image.env_map, image.plt_layers);
        s.holes[i].set(image.holes);
        s.graded[i].set(image.graded);
        s.coverage[i].set(image.coverage);
        s.plt_layers[i].set(image.plt_layers);
        s.bumpy[i].set(image.bumpy);
        s.env_map[i].set(image.env_map);
        s.name[i].set(image.name);
        s.urgent[i].set(0);
        let c = &s.head.counts;
        for (seen, of) in [
            (image.bumpy != 0, &c.bumpy_seen),
            (image.env_map != 0, &c.env_seen),
            (image.coverage == COV_UNKNOWN, &c.cov_unknown),
            (o.became_resident != 0 && image.handle != 0, &c.mints),
            (true, &c.uploads),
        ] {
            if seen {
                count(of);
            }
        }
        if o.became_resident != 0 {
            s.handle[i].set(image.handle);
        } else {
            s.handle[i].set(0);
            self.drop_value(image.handle);
        }
        if moved {
            self.note_coverage(i);
        }
        self.publish(i);
        self.tell(i, mark);
        self.settle();
    }

    /// A small stand-in of the image is here: the slot draws it and goes on loading.
    pub fn land_preview(&mut self, id: u32, image: &Image, mark: MarkPart<'_>) {
        let o = self.book.table.land_preview(id, image.handle != 0);
        if o.drop_new_name != 0 {
            self.book.graves.push_back(image.name);
        }
        if o.drop_new_handle != 0 {
            self.drop_value(image.handle);
        }
        if o.accepted == 0 {
            self.settle();
            return;
        }
        let i = o.slot as usize;
        self.lent.name[i].set(image.name);
        self.lent.handle[i].set(if o.kept_handle != 0 { image.handle } else { 0 });
        // The watch stays for the whole image, so both change what a caster masks with.
        if self.lent.mask_watch[i].get() != 0 {
            self.lent.head.mask_landed.set(1);
        }
        self.stream_preview(i, id, image.coverage);
        if self.lent.coverage[i].get() == COV_UNKNOWN && image.coverage != COV_UNKNOWN {
            self.lent.holes[i].set(image.holes);
            self.lent.graded[i].set(image.graded);
            self.lent.coverage[i].set(image.coverage);
            self.note_coverage(i);
        }
        if o.kept_handle != 0 {
            count(&self.lent.head.counts.mints);
        }
        count(&self.lent.head.counts.previews);
        self.publish(i);
        self.tell(i, mark);
        self.settle();
    }

    /// The load failed. `refused_ms` is when, for one that failed for want of room and not for its file: it is asked for
    /// again after a wait, which grows with each such failure in a row. A slot nobody references goes.
    pub fn fail(&mut self, i: usize, refused_ms: Option<i64>, mark: MarkPart<'_>) {
        if self.settled(i) {
            return;
        }
        let (had_preview, again) = (self.book.table.preview[i], self.book.refused.take_asked(i));
        self.lent.urgent[i].set(0);
        self.end_busy(i);
        count(&self.lent.head.counts.failed);
        // Who masks with it does without for now. It hears that once, and again when the image is here after all.
        let watched = (self.lent.mask_watch[i].get(), self.lent.stream_watch[i].get());
        if !again {
            self.mask_settled(i);
            self.stream_failed(i, had_preview);
        }
        if refused_ms.is_some() {
            self.lent.mask_watch[i].set(watched.0);
            self.lent.stream_watch[i].set(watched.1);
        }
        self.tell(i, mark);
        let retry_at = refused_ms.map_or(0, |now| self.book.refused.wait(i, now));
        if refused_ms.is_none() {
            self.book.refused.forget(i);
        }
        if self.book.table.fail(i, retry_at).retired != 0 {
            self.empty(i, true);
        } else {
            self.publish(i);
        }
        self.settle();
    }

    /// Slot `i`'s handle goes; its records hear of it.
    pub fn drop_handle(&mut self, i: usize) {
        let had = self.lent.handle[i].get();
        if self.book.table.drop_handle(i) || had != 0 {
            self.drop_value(had);
            self.lent.handle[i].set(0);
            self.invalidate();
        }
        self.settle();
    }

    // ---- room ----

    /// Retires idle textures, the longest idle first, until what is held fits `bytes` or none is left. What went.
    pub fn trim(&mut self, bytes: i64) -> i64 {
        let held = |t: &TexTable| t.resident_bytes + t.idle_bytes;
        let before = held(&self.book.table);
        while held(&self.book.table) > bytes
            && let Ok(i) = usize::try_from(self.book.table.idle.head)
        {
            self.retire(i);
        }
        before - held(&self.book.table)
    }

    /// Retires every idle texture: the bytes that freed.
    pub fn trim_idle(&mut self) -> i64 {
        let before = self.book.table.idle_bytes;
        while let Ok(i) = usize::try_from(self.book.table.idle.head) {
            self.retire(i);
        }
        before - self.book.table.idle_bytes
    }

    /// The device is gone with every image and handle: they are forgotten, not buried, so no name of it meets one the
    /// next device makes. An unreferenced slot goes; every other loads again and `reload` is told each, so nothing that was
    /// queued for them is still needed.
    pub fn context_lost(&mut self, mut reload: impl FnMut(i32)) {
        self.book.graves.clear();
        self.book.dying.clear();
        self.book.busy.clear();
        for i in 1..self.book.table.high {
            let o = self.book.table.context_lost_slot(i);
            if o.touched == 0 {
                continue;
            }
            if o.retired != 0 {
                self.empty(i, false);
                continue;
            }
            // What the pixels said stays: the reload says the same, and without it every draw would blend meanwhile.
            self.lent.handle[i].set(0);
            self.lent.name[i].set(0);
            self.lent.urgent[i].set(0);
            self.end_busy(i);
            self.book.refused.forget(i);
            self.publish(i);
            self.invalidate();
            if o.reloaded != 0 {
                reload(i as i32);
                count(&self.lent.head.counts.reloads);
            }
        }
        self.settle();
    }
}
