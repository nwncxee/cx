use crate::graphics::tex_motion::{Held, Ripple, RippleWords, Sheet, Texels, Trig};
use crate::math::scalar::{cos_f32, sin_f32};
use super::*;
use crate::graphics::tex_coverage::{COV_BLENDED, COV_CUTOUT};
use crate::graphics::tex_table::{LAST_GEN, PEND_NONE, PEND_WAITING, STATE_IDLE, STATE_LOADING, make_tex_id};
use alloc::string::String;

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn take(t: &mut TexSlots, name: &str) -> u32 {
    t.acquire(&wide(name), 0, 0, false, 0).id
}

fn image(name: u32) -> Image {
    Image { name, handle: u64::from(name) + 1000, bytes: 64, coverage: 1, ..Image::default() }
}

fn list(t: &TexSlots, which: usize) -> Vec<u64> {
    let mut all = Vec::new();
    t.listed(which, |v| all.push(v));
    all
}

fn nobody(_: u32) -> bool {
    false
}

#[test]
fn a_name_is_one_slot_and_a_cell_another() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "Floor01");
    assert_eq!(take(&mut t, "fLOOR01"), a);
    assert_eq!(t.lent().refs[1].get(), 2);
    let cell = t.acquire(&wide("floor01"), 1, 0, true, 0);
    assert_eq!((cell.id, cell.offer, t.lent().cuts[2].get()), (2, 1, 1));
    assert_eq!(String::from_utf16_lossy(t.name_of(1)), "Floor01", "kept as it was asked for");
    for (name, cell) in [("", 0), ("x", -1), ("x", MAX_CELLS)] {
        assert_eq!(t.acquire(&wide(name), cell, 0, false, 0), Acquired { refused: 1, ..Acquired::default() });
    }
    assert_eq!((t.lent().head.counts.acquires.get(), t.lent().head.counts.hits.get()), (6, 1));
}

#[test]
fn a_part_is_told_when_its_texture_comes_and_not_when_the_slot_goes() {
    let mut t = TexSlots::new();
    let (a, b) = (take(&mut t, "a"), take(&mut t, "b"));
    for (k, (id, part)) in [(a, 5), (a, 6), (a, 5), (b, 7)].into_iter().enumerate() {
        t.lent().inbox[2 * k].set(id);
        t.lent().inbox[2 * k + 1].set(part);
    }
    t.lent().head.inbox.set(4);
    t.take_inbox();
    assert_eq!((t.waits_for(1).collect::<Vec<_>>(), t.lent().head.inbox.get()), (alloc::vec![6, 5], 0));
    let mut told = Vec::new();
    t.land(a, &image(10), &mut |p| {
        told.push(p);
        p == 5
    });
    t.retire(2);
    assert_eq!((told, t.lent().head.counts.marks.get()), (alloc::vec![6, 5], 1));
    assert_eq!((t.waits_for(1).count(), t.waits_for(2).count()), (0, 0));
}

#[test]
fn what_a_slot_lets_go_of_is_buried_once() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    t.land_preview(a, &image(10), &mut nobody);
    assert_eq!((t.lent().state[1].get(), t.lent().preview[1].get()), (STATE_LOADING, 1));
    t.land(a, &image(11), &mut nobody);
    t.land(a, &image(12), &mut nobody);
    assert_eq!((list(&t, 0), list(&t, 1)), (alloc::vec![10, 12], alloc::vec![1010, 1012]));
    t.release(a);
    assert_eq!((t.lent().state[1].get(), t.lent().name[1].get(), t.lent().handle[1].get()), (STATE_IDLE, 11, 0));
    assert_eq!(t.trim(0), 64);
    let mut gone = [0; 8];
    assert_eq!((t.take_dying(&mut gone), &gone[..3]), (3, &[1010, 1012, 1011][..]));
    assert_eq!(core::iter::from_fn(|| t.next_grave()).collect::<Vec<_>>(), [10, 12, 11]);
    assert!(!t.valid(a) && t.agrees(1));
}

#[test]
fn a_slot_that_is_gone_is_not_retired_again() {
    let mut t = TexSlots::new();
    let (a, _b) = (take(&mut t, "a"), take(&mut t, "b"));
    t.retire(slot_of(a));
    let left = (t.lent().head.live.get(), t.lent().slot_gen[slot_of(a)].get());
    t.retire(slot_of(a));
    assert_eq!((t.lent().head.live.get(), t.lent().slot_gen[slot_of(a)].get()), left);
    assert_eq!(left.0, 1);
}

#[test]
fn a_reset_fences_off_what_was_read_before_it() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    t.land(a, &image(10), &mut nobody);
    assert_eq!(t.reset(1, &mut nobody), Reset::Queue);
    assert_eq!(t.reset(1, &mut nobody), Reset::Reloads);
    assert_eq!((t.lent().pend[1].get(), t.lent().revision[1].get()), (PEND_WAITING, 2));
    assert_eq!(t.arrive(a, 0, 20, 1020, false, false), Arrival::Stale);
    assert_eq!(t.arrive(a, 2, 21, 1021, false, false), Arrival::File);
    assert_eq!((list(&t, 0), t.lent().pend[1].get()), (alloc::vec![10, 20], PEND_NONE));
    t.release(a);
    assert_eq!(t.reset(1, &mut nobody), Reset::Retired);
    assert_eq!(t.reset(1, &mut nobody), Reset::Untouched);
}

#[test]
fn a_busy_store_is_tried_five_times_a_little_later_each_time() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    let mut now = 0;
    for attempt in 1..=5 {
        assert!(t.wait_busy(a, 0, false, now) && t.wait_busy(a, 0, attempt == 2, now));
        assert!(!t.promote(a, now) || attempt == 0, "it goes when its wait is over");
        assert!(t.next_busy(&mut t.busy_waiting(), now + 100 * attempt - 1).is_none());
        now += 100 * attempt;
        let due = t.next_busy(&mut t.busy_waiting(), now).unwrap();
        assert_eq!((due.id, due.urgent, t.busy_waiting()), (a, 1, 0));
    }
    assert!(!t.wait_busy(a, 0, false, now));
}

#[test]
fn a_wait_that_ends_late_leaves_the_next_tenants_alone() {
    let mut t = TexSlots::new();
    let gone = take(&mut t, "a");
    assert!(t.wait_busy(gone, 0, false, 0));
    t.release(gone);
    t.forget(&wide("a"), 0);
    let heir = take(&mut t, "b");
    assert!(slot_of(gone) == slot_of(heir) && t.wait_busy(heir, 0, true, 50));
    assert!(t.next_busy(&mut t.busy_waiting(), 100).is_none());
    assert_eq!((t.busy_waiting(), t.lent().busy[1].get(), t.lent().busy_urgent[1].get(), t.lent().attempts[1].get()), (1, 1, 1, 1));
    let due = t.next_busy(&mut t.busy_waiting(), 150).unwrap();
    assert_eq!((due.id, due.urgent), (heir, 1));
}

#[test]
fn a_workers_txi_names_the_slot_it_changed() {
    let mut t = TexSlots::new();
    take(&mut t, "a");
    let mut out = [0; 4];
    t.take_coverage(&mut out);
    let serial = t.lent().head.coverage_serial.get();
    let txi = WorkerTxi { which: 1, sampler: Sampler(1), blend: 1, decal: false };
    assert_eq!(t.worker_txi(1, 0, txi, None), Some(Sampler(1 | 4)), "a word the file does not say stays");
    assert_eq!((t.take_coverage(&mut out), out[0], t.lent().head.coverage_serial.get()), (1, 1, serial + 1));
    assert_eq!(t.worker_txi(1, 0, txi, None), Some(Sampler(1 | 4)));
    assert_eq!((t.take_coverage(&mut out), t.lent().head.coverage_serial.get()), (0, serial + 1), "the same words change nothing");
}

/// The worker read for an image a reset has since replaced, for a tenant that left, and for one already here.
#[test]
fn a_workers_txi_for_an_image_nobody_wants_changes_nothing() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    let txi = WorkerTxi { which: 7, sampler: Sampler(3), blend: 2, decal: true };
    let file = Place { kind: 1, res_type: 3, table: 9, offset: 0, stored: 1, plain: 1, path: &[], stamp: 0 };
    t.land(a, &image(10), &mut nobody);
    assert!(!t.wants(a, 0) && t.worker_txi(a, 0, txi, Some(file)).is_none());
    t.reset(1, &mut nobody);
    assert!(t.wants(a, 1) && !t.wants(a, 0) && t.worker_txi(a, 0, txi, Some(file)).is_none());
    t.release(a);
    t.forget(&wide("a"), 0);
    assert!(t.worker_txi(a, 1, txi, Some(file)).is_none());
    let b = take(&mut t, "b");
    assert!(slot_of(a) == slot_of(b) && t.worker_txi(a, 0, txi, Some(file)).is_none());
    assert_eq!((t.sampler_of(1), t.lent().txi_blend[1].get(), t.source_at(1)), (Sampler(4), 0, None));
    assert_eq!((t.worker_txi(b, 0, txi, Some(file)), t.source_at(1), t.source_raw(1)), (Some(Sampler(3)), Some(file), Some(true)));
}

#[test]
fn a_slot_knows_its_file_again_until_it_loads_afresh() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    let (one, other) = (wide("one.hak"), wide("other.hak"));
    let hak = Place { kind: 2, res_type: 3, table: 9, offset: 40, stored: 50, plain: 60, path: &one, stamp: 1 };
    assert!(t.source_raw(1).is_none() && !t.same_source(1, &hak));
    t.set_source(1, hak, false);
    assert_eq!(t.source_raw(1), Some(false));
    assert!(t.same_source(1, &hak) && t.same_source(1, &Place { stamp: 2, ..hak }), "only a loose file's stamp counts");
    for moved in [
        Place { kind: 1, ..hak },
        Place { res_type: 6, ..hak },
        Place { table: 8, ..hak },
        Place { offset: 41, ..hak },
        Place { stored: 51, ..hak },
        Place { plain: 61, ..hak },
        Place { path: &other, ..hak },
        Place { path: &one[..6], ..hak },
    ] {
        assert!(!t.same_source(1, &moved), "{moved:?}");
    }
    let loose = Place { kind: 3, ..hak };
    t.set_source(1, loose, true);
    assert!(t.same_source(1, &loose) && !t.same_source(1, &Place { stamp: 2, ..loose }));
    t.release(a);
    assert!(t.same_source(1, &loose), "an idle slot is asked too");
    take(&mut t, "a");
    t.reset(1, &mut nobody);
    assert!(t.source_at(1).is_none(), "a reset forgets it");
    t.set_source(1, loose, true);
    t.retire(1);
    assert!(t.source_at(1).is_none());
}

#[test]
fn a_wish_waits_for_a_referenced_image() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    assert!(t.request_sampler(a, 1, Sampler(1)) && !t.request_sampler(a, 1, Sampler(1)));
    assert!(t.next_wish(&mut 9).is_none(), "nothing to copy yet");
    t.land(a, &image(10), &mut nobody);
    assert!(t.request_sampler(a, 2, Sampler(2)));
    let w = t.next_wish(&mut 1).unwrap();
    assert_eq!((w.slot, w.name, w.sampler), (1, 10, 1 | 2 | 4));
    assert!(t.take_copy(1, 10, 11, 1011, 0) && !t.take_copy(1, 10, 12, 1012, 0));
    assert_eq!((list(&t, 0), list(&t, 1)), (alloc::vec![10, 12], alloc::vec![1010, 1012]));
    t.txi_words(1, 7, Sampler(0));
    assert_eq!(t.sampler_of(1), Sampler(1 | 2), "what was asked for outlives the file's own words");
}

#[test]
fn a_flipbook_runs_while_its_slot_is_held() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    t.land(a, &image(10), &mut nobody);
    let grid = FlipbookGrid { num_x: 2, num_y: 2, fps: 10.0 };
    let of = Texels { px: &[7; 16], w: 2, h: 2, channels: 1 };
    let sheet = || Held::new(Sheet::new(of, 4, 2, false).unwrap()).unwrap();
    assert!(!t.file_flipbook(a, 1, grid, sheet()) && t.file_flipbook(a, 0, grid, sheet()) && t.file_flipbook(a, 0, grid, sheet()));
    let s = t.next_flipbook(&mut 1, 0.2).unwrap();
    // SAFETY: the slot holds it, and nothing else runs.
    assert_eq!(unsafe { (*s.sheet).cell(s.frame) }, [7; 4]);
    assert_eq!((s.slot, s.name, s.frame, t.flipbooks_running()), (1, 10, 1, 1));
    t.release(a);
    assert!(t.next_flipbook(&mut 1, 0.2).is_none());
    assert_eq!((t.flipbook_at(1), t.lent().head.cycling.get()), (Some((1, 0.0)), 1));
    t.retire(1);
    assert!(t.next_flipbook(&mut 1, 0.2).is_none());
    assert_eq!(t.lent().head.cycling.get(), 0);
}

#[test]
fn a_ripple_runs_while_its_slot_is_held() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    t.land(a, &image(10), &mut nobody);
    let words = RippleWords { grid_w: 2, grid_h: 2, angle: 1, amplitude: 5.0, speed: 20.0 };
    let of = Texels { px: &[7; 16], w: 4, h: 4, channels: 1 };
    // Slot 1 starts at sub-step 1: the first tick owes a warp and the second a wave.
    let ripple = || Held::new(Ripple::new(of, &words, 1, false, Trig { sin: sin_f32, cos: cos_f32 }).unwrap().unwrap()).unwrap();
    assert!(!t.file_ripple(a, 1, ripple()) && t.file_ripple(a, 0, ripple()) && t.file_ripple(a, 0, ripple()));
    assert_eq!((t.lent().head.rippling.get(), t.ripples_running(), t.lent().ripple[1].get()), (1, 1, 1));
    let due = |t: &mut TexSlots| t.next_ripple(&mut 1, 0.05).map(|d| (d.slot, d.name, d.wave, d.warp));
    assert_eq!((due(&mut t), due(&mut t), due(&mut t)), (Some((1, 10, 0, 1)), Some((1, 10, 1, 0)), None));
    t.release(a);
    assert_eq!((due(&mut t), due(&mut t), t.ripples_running()), (None, None, 0));
    assert_eq!(take(&mut t, "a"), a);
    assert_eq!(due(&mut t), Some((1, 10, 0, 1)), "it went on where it stood");
    t.retire(1);
    assert!(t.ripple_at(1).is_null() && t.lent().ripple[1].get() == 0);
    assert_eq!((due(&mut t), t.lent().head.rippling.get()), (None, 0));
}

#[test]
fn a_lost_device_reloads_what_is_held() {
    let mut t = TexSlots::new();
    let (a, b) = (take(&mut t, "a"), take(&mut t, "b"));
    t.land(a, &image(10), &mut nobody);
    t.land(b, &image(11), &mut nobody);
    t.release(b);
    let mut again = Vec::new();
    t.context_lost(|i| again.push(i));
    assert_eq!((again, list(&t, 0).len() + list(&t, 1).len()), (alloc::vec![1], 0));
    assert_eq!((t.valid(a), t.valid(b), t.lent().coverage[1].get(), t.lent().name[1].get()), (true, false, 1, 0));
}

#[test]
#[cfg_attr(miri, ignore = "more tenants than the small table there has")]
fn a_change_list_that_is_full_says_all_of_them() {
    let mut t = TexSlots::new();
    for k in 0..300 {
        take(&mut t, &alloc::format!("t{k}"));
    }
    let mut out = [0; 256];
    for _ in 0..2 {
        t.txi_material(3, 1, false);
        t.txi_material(3, 2, false);
        assert_eq!((t.take_coverage(&mut out), out[0], t.take_coverage(&mut out)), (1, 3, 0));
        (1..=257).for_each(|i| t.txi_material(i, 2 - (i as u8 & 1), true));
        assert_eq!((t.take_coverage(&mut out), t.take_coverage(&mut out)), (-1, 0));
        (1..=257).for_each(|i| t.txi_material(i, 0, false));
        t.take_coverage(&mut out);
    }
}

#[test]
fn what_is_set_aside_comes_back_and_the_serial_runs_on() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    t.land(a, &image(10), &mut nobody);
    let serial = t.lent().head.table_serial.get();
    let had = t.set_aside();
    assert!(!t.valid(a) && t.lent().name[1].get() == 0);
    let other = take(&mut t, "other");
    t.retire(slot_of(other));
    t.put_back(had);
    assert!(t.valid(a) && t.agrees(1) && t.lent().name[1].get() == 10 && list(&t, 0).is_empty());
    assert!(t.lent().head.table_serial.get() > serial);
    assert_eq!(t.lent().head.counts.acquires.get(), 1);
}

/// The most buckets any search has to look at: the longest run without an empty one.
fn longest_search(t: &TexSlots) -> usize {
    let hash = &t.book.table.hash;
    let end = hash.iter().position(|&b| b == 0).expect("no bucket is empty, so a miss walks them all");
    let (mut run, mut longest) = (0, 0);
    for k in 1..=HASH_SIZE {
        run = if hash[(end + k) & HASH_MASK] == 0 { 0 } else { run + 1 };
        longest = longest.max(run);
    }
    longest + 1
}

/// Over eight million textures the longest search moved between 75 and 123 buckets, and at most 17,341 were in use,
/// neither of them growing. Without the reclaim 59,704 are in use after the first 131,072 textures.
#[test]
#[cfg_attr(miri, ignore = "minutes, and no unsafe code of its own")]
fn a_miss_stays_short_after_a_million_textures() {
    const HELD: usize = 8000;
    let mut t = TexSlots::new();
    let rounds = 1_000_000;
    let mut ids = alloc::collections::VecDeque::new();
    for k in 0..rounds {
        ids.push_back((k, take(&mut t, &alloc::format!("t{k}"))));
        if ids.len() > HELD {
            let (was, id) = ids.pop_front().unwrap();
            t.release(id);
            assert!(t.forget(&wide(&alloc::format!("t{was}")), 0));
        }
        if k % 4096 == 0 {
            let steps = longest_search(&t);
            let used = t.book.table.hash.iter().filter(|&&b| b != 0).count();
            assert!(steps < 256 && used < HASH_SIZE / 2, "a miss looks at {steps} buckets, {used} in use, after {k} textures");
        }
    }
    for (k, id) in ids {
        assert_eq!(take(&mut t, &alloc::format!("t{k}")), id, "still found past what went");
    }
}

/// Every slot but the null one is held, and slot 1 is on its last generation.
fn full_table() -> TexSlots {
    let mut t = TexSlots::new();
    for k in 1..MAX_SLOTS {
        assert_ne!(take(&mut t, &alloc::format!("t{k}")), 0);
    }
    t.book.table.slot_gen[1] = LAST_GEN;
    t.lent().slot_gen[1].set(LAST_GEN);
    t
}

#[test]
#[cfg_attr(miri, ignore = "four thousand tenants")]
fn a_slot_out_of_generations_is_not_given_out_again() {
    let mut t = TexSlots::new();
    take(&mut t, "t");
    t.retire(1);
    let early = take(&mut t, "t");
    let mut last = early;
    for _ in 1..LAST_GEN {
        t.retire(1);
        last = take(&mut t, "t");
        assert!(t.valid(last) && !t.valid(early), "{last:x}");
    }
    assert_eq!((early, last), (make_tex_id(1, 1), make_tex_id(1, LAST_GEN)));
    t.retire(1);
    let next = take(&mut t, "t");
    assert_eq!((next, t.valid(early), t.valid(last)), (make_tex_id(2, 0), false, false));
    assert_eq!((t.lent().head.counts.worn.get(), t.lent().head.live.get()), (1, 1));
}

#[test]
#[cfg_attr(miri, ignore = "fills the table")]
fn a_full_table_takes_textures_again_when_a_slot_comes_free() {
    let mut t = full_table();
    assert_eq!((take(&mut t, "late"), t.lent().head.counts.full.get()), (0, 1));
    t.retire(1);
    assert_eq!((take(&mut t, "late"), t.lent().head.counts.full.get()), (0, 2), "a worn slot is none");
    t.retire(2);
    let id = take(&mut t, "late");
    assert_eq!((id, t.lent().head.counts.worn.get()), (make_tex_id(2, 1), 1));
}

#[test]
#[cfg_attr(miri, ignore = "fills the table")]
fn a_full_table_lets_a_second_idle_texture_go_when_the_first_was_worn() {
    let mut t = full_table();
    for slot in [1, 2, 3] {
        t.release(make_tex_id(slot, t.lent().slot_gen[slot].get()));
    }
    assert_eq!(take(&mut t, "late"), make_tex_id(2, 1));
    assert_eq!((t.lent().state[1].get(), t.lent().state[3].get()), (STATE_FREE, STATE_IDLE));
}

#[test]
fn only_what_ends_a_list_takes_the_parts_left_for_it() {
    let mut t = TexSlots::new();
    let (a, b) = (take(&mut t, "a"), take(&mut t, "b"));
    let leave = |t: &TexSlots, id: u32, part: u32| {
        t.lent().inbox[0].set(id);
        t.lent().inbox[1].set(part);
        t.lent().head.inbox.set(1);
    };
    let left = |t: &TexSlots| t.lent().head.inbox.get();
    leave(&t, a, 5);
    // The short calls, the two of a decode worker's among them, which may not read the inbox.
    let (i, plain, mut at) = (slot_of(a), Sampler(0), 1);
    t.located(i, 0, false);
    t.set_pend(i, PEND_NONE);
    t.txi_words(i, 7, plain);
    t.txi_material(i, 0, false);
    t.wants(a, 0);
    t.worker_txi(a, 0, WorkerTxi { which: 0, sampler: plain, blend: 0, decal: false }, None);
    t.set_mean(a, 0, None);
    t.retry_failed(a, 0);
    t.promote(a, 0);
    t.urgent_done(i);
    t.wait_busy(a, 0, false, 0);
    t.busy_waiting();
    t.next_busy(&mut at, 0);
    t.end_busy(i);
    t.request_sampler(a, 1, plain);
    t.wish_again(i, 0);
    t.take_copy(i, 1, 2, 3, 4);
    t.arrive(b, 0, 10, 11, false, false);
    t.arrive_now(b, 0, 10, 11, plain);
    t.drop_handle(slot_of(b));
    t.detach(slot_of(b));
    t.take_coverage(&mut [0; 4]);
    t.take_stream(&mut [0; 4]);
    t.take_dying(&mut [0; 4]);
    t.next_grave();
    assert_eq!(left(&t), 1, "a short call took the inbox");

    let mut told = Vec::new();
    t.land(a, &image(10), &mut |p| {
        told.push(p);
        true
    });
    assert_eq!((told, left(&t)), (alloc::vec![5], 0));
    let c = take(&mut t, "c");
    leave(&t, c, 6);
    t.retire(slot_of(c));
    assert_eq!(left(&t), 0);
    let d = take(&mut t, "d");
    assert_eq!((slot_of(d), t.waits_for(slot_of(d)).count()), (slot_of(c), 0), "the next tenant has the last one's parts");
}

#[test]
fn a_casters_mask_is_told_of_each_time_it_changes() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    let mut out = [0; 4];
    for round in 0..3 {
        let name = 10 + 10 * round;
        t.lent().stream_watch[1].set(1);
        t.land_preview(a, &Image { coverage: COV_CUTOUT, ..image(name) }, &mut nobody);
        t.land(a, &Image { coverage: COV_CUTOUT, ..image(name + 1) }, &mut nobody);
        assert_eq!((t.take_stream(&mut out), out[0]), (1, a), "round {round}: once for the preview and the image together");
        assert_eq!(t.take_stream(&mut out), 0);
        t.reset(1, &mut nobody);
    }
}

#[test]
fn a_preview_says_what_a_texture_covers_only_while_nothing_else_does() {
    let mut t = TexSlots::new();
    let a = take(&mut t, "a");
    let said = |t: &TexSlots| (t.lent().coverage[1].get(), t.lent().holes[1].get(), t.lent().graded[1].get());
    t.land_preview(a, &Image { coverage: COV_CUTOUT, holes: 90, graded: 3, ..image(10) }, &mut nobody);
    assert_eq!(said(&t), (COV_CUTOUT, 90, 3));
    t.land(a, &Image { coverage: COV_BLENDED, holes: 10, graded: 200, ..image(11) }, &mut nobody);
    // the device is lost, and what the whole image said stays while a preview of the same file stands in
    t.context_lost(|_| {});
    t.land_preview(a, &Image { coverage: COV_CUTOUT, holes: 90, graded: 3, ..image(20) }, &mut nobody);
    assert_eq!((said(&t), t.lent().name[1].get()), ((COV_BLENDED, 10, 200), 20));
}

/// Refuses slot 1 whenever it may be asked again, and says after how many seconds each time.
fn waits(t: &mut TexSlots, id: u32, now: &mut i64, n: usize) -> Vec<i64> {
    let mut all = Vec::new();
    while all.len() < n {
        t.fail(1, Failure::NoRoom, *now, &mut nobody);
        let from = *now;
        while !t.retry_failed(id, *now) {
            assert!(!t.retry_failed(id, *now + 499), "asked again between two half seconds");
            *now += 500;
            assert!(*now - from <= 100_000, "never asked again");
        }
        all.push(*now - from);
    }
    all
}

#[test]
fn a_refused_texture_waits_twice_as_long_each_time_up_to_a_minute() {
    let mut t = TexSlots::new();
    let (id, mut now) = (take(&mut t, "a"), 5);
    assert_eq!(waits(&mut t, id, &mut now, 9), [1000, 2000, 4000, 8000, 16_000, 32_000, 60_000, 60_000, 60_000]);
    for _ in 0..300 {
        t.fail(1, Failure::NoRoom, now, &mut nobody);
        assert!(!t.retry_failed(id, now + 59_999) && t.retry_failed(id, now + 60_000));
    }
}

#[test]
fn a_refused_texture_starts_anew_where_the_next_try_has_a_better_chance() {
    let mut t = TexSlots::new();
    let (id, mut now) = (take(&mut t, "a"), 5);
    let start: [(&str, fn(&mut TexSlots, u32)); 7] = [
        ("the caller says there may be room", |t, _| t.refused_anew()),
        ("another texture went", |t, _| {
            let other = take(t, "room");
            t.land(other, &image(30), &mut nobody);
            t.release(other);
            t.trim(0);
        }),
        ("the file changed", |t, _| assert_eq!(t.reset(1, &mut nobody), Reset::Queue)),
        ("it loaded, and its file changed", |t, id| {
            t.land(id, &image(31), &mut nobody);
            t.reset(1, &mut nobody);
        }),
        ("the device was lost", |t, _| t.context_lost(|_| {})),
        ("its file was broken, and is another one now", |t, _| {
            t.fail(1, Failure::ForGood, 0, &mut nobody);
            t.reset(1, &mut nobody);
        }),
        ("nothing", |_, _| {}),
    ];
    for (why, how) in start {
        waits(&mut t, id, &mut now, 3);
        how(&mut t, id);
        let first = if why == "nothing" { 8000 } else { 1000 };
        assert_eq!(waits(&mut t, id, &mut now, 1), [first], "{why}");
        t.refused_anew();
        assert_eq!(t.refused_now(), 0);
    }
}

#[test]
fn a_texture_that_loaded_waits_a_second_at_its_next_refusal() {
    let mut t = TexSlots::new();
    let (id, mut now) = (take(&mut t, "a"), 5);
    waits(&mut t, id, &mut now, 3);
    t.land(id, &image(30), &mut nobody);
    assert_eq!(t.refused_now(), 0);
}

#[test]
fn room_ends_a_long_wait_but_none_shorter_than_a_second() {
    let mut t = TexSlots::new();
    let (id, mut now) = (take(&mut t, "a"), 5);
    waits(&mut t, id, &mut now, 6);
    t.fail(1, Failure::NoRoom, now, &mut nobody);
    for _ in 0..3 {
        t.refused_anew();
        assert!(!t.retry_failed(id, now + 999), "tried again within a second");
    }
    assert!(t.retry_failed(id, now + 1000));
}

#[test]
fn a_slots_next_tenant_has_not_been_refused() {
    let mut t = TexSlots::new();
    let (id, mut now) = (take(&mut t, "a"), 5);
    waits(&mut t, id, &mut now, 3);
    t.release(id);
    t.retire(1);
    let next = take(&mut t, "b");
    assert_eq!((slot_of(next), t.refused_now()), (1, 0));
    assert_eq!(waits(&mut t, next, &mut now, 1), [1000]);
}

// ---- textures that come back by themselves ----

/// The ids one frame is to load again, one that takes at most `N`.
fn again<const N: usize>(t: &mut TexSlots, now: i64) -> Vec<u32> {
    let mut out = [0; N];
    let n = t.next_again(now, &mut out);
    out[..n].to_vec()
}

#[test]
fn a_held_refused_texture_is_loaded_again_and_its_records_look_again() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "a");
    let serial = |t: &TexSlots| t.lent().head.invalidate_serial.get();
    t.fail(1, Failure::NoRoom, 0, &mut nobody);
    let settled = serial(&t);
    assert!(again::<8>(&mut t, 999).is_empty());
    assert_eq!(again::<8>(&mut t, 1000), [id]);
    t.set_pend(1, PEND_FLIGHT);
    assert!(again::<8>(&mut t, 5000).is_empty(), "loaded twice at once");
    assert_eq!((t.lent().state[1].get(), t.comes_back(id), serial(&t)), (STATE_FAILED, true, settled), "nobody sees the try");
    // refused once more: twice the wait
    assert_eq!(t.arrive(id, 0, 0, 0, true, false), Arrival::File);
    t.fail(1, Failure::NoRoom, 5000, &mut nobody);
    assert!(again::<8>(&mut t, 6999).is_empty());
    assert_eq!(again::<8>(&mut t, 7000), [id]);
    assert_eq!(t.arrive(id, 0, 30, 1030, false, false), Arrival::File);
    t.land(id, &image(30), &mut nobody);
    assert!(again::<8>(&mut t, 7016).is_empty() && serial(&t) != settled, "the records that drew the stand-in keep it");
    assert!(again::<8>(&mut t, 1_000_000).is_empty() && !t.comes_back(id));
}

/// Each word has every settled record look its textures up again, so many that come back one after another share a few.
#[test]
fn textures_that_come_back_together_are_told_of_together() {
    let mut t = TexSlots::new();
    let ids: Vec<u32> = (0..60).map(|k| take(&mut t, &alloc::format!("t{k}"))).collect();
    for k in 1..=60 {
        t.fail(k, Failure::NoRoom, 0, &mut nobody);
    }
    let (first, mut last, mut told) = (t.lent().head.invalidate_serial.get(), 0, 0);
    let mut seen = first;
    for frame in 0..60 {
        let now = 1000 + frame * 16;
        for id in again::<1>(&mut t, now) {
            assert_eq!(t.arrive(id, 0, 30, 1030, false, false), Arrival::File);
            t.land(id, &image(30), &mut nobody);
        }
        let serial = t.lent().head.invalidate_serial.get();
        if serial != seen {
            assert!(told == 0 || now - last >= 250, "told again after {} ms", now - last);
            (seen, last, told) = (serial, now, told + 1);
        }
    }
    again::<1>(&mut t, 3000);
    assert!(ids.iter().all(|&id| !t.comes_back(id)) && (3..=4).contains(&told), "told {told} times");
    assert_ne!(t.lent().head.invalidate_serial.get(), seen, "the last ones are told of too");
}

#[test]
fn a_texture_that_failed_for_good_is_never_loaded_again() {
    let mut t = TexSlots::new();
    let (bad, was_refused) = (take(&mut t, "bad"), take(&mut t, "gone"));
    t.fail(1, Failure::ForGood, 0, &mut nobody);
    t.fail(2, Failure::NoRoom, 0, &mut nobody);
    assert_eq!(again::<8>(&mut t, 1000), [was_refused]);
    // The file went while it waited: the answer to the second load is the last word.
    assert_eq!(t.arrive(was_refused, 0, 0, 0, true, false), Arrival::File);
    t.fail(2, Failure::ForGood, 0, &mut nobody);
    for now in 0..200 {
        assert!(again::<8>(&mut t, 2000 + now * 1000).is_empty());
    }
    assert!(!t.comes_back(bad) && !t.comes_back(was_refused) && !t.promote(bad, 1 << 40) && !t.promote(was_refused, 1 << 40));
}

#[test]
fn a_late_failure_of_a_load_nobody_waits_for_lengthens_no_wait() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "a");
    t.fail(1, Failure::NoRoom, 0, &mut nobody);
    assert_eq!(t.arrive(id, 0, 0, 0, true, false), Arrival::Stale);
    t.fail(1, Failure::NoRoom, 900, &mut nobody);
    assert_eq!(again::<8>(&mut t, 1000), [id]);
}

#[test]
#[cfg_attr(miri, ignore = "more tenants than the small table there has")]
fn many_refused_at_once_are_loaded_again_a_few_a_frame_and_none_is_passed_over() {
    let mut t = TexSlots::new();
    let ids: Vec<u32> = (0..100).map(|k| take(&mut t, &alloc::format!("t{k}"))).collect();
    for k in 1..=100 {
        t.fail(k, Failure::NoRoom, 0, &mut nobody);
    }
    let mut asked = alloc::vec![0; 101];
    for frame in 0..200 {
        // each is refused again at once, so the first are due again before the last had their turn
        let now = 1000 + frame * 200;
        let ids = again::<4>(&mut t, now);
        assert!(ids.len() <= 4);
        for id in ids {
            asked[slot_of(id)] += 1;
            t.fail(slot_of(id), Failure::NoRoom, now, &mut nobody);
            t.refused_anew();
        }
    }
    let (least, most) = (asked[1..].iter().min().unwrap(), asked[1..].iter().max().unwrap());
    assert!(ids.len() == 100 && *least >= 7 && most - least <= 1, "between {least} and {most} times");
}

#[test]
fn a_load_that_is_lost_is_made_again() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "a");
    t.fail(1, Failure::NoRoom, 0, &mut nobody);
    assert_eq!(again::<8>(&mut t, 1000), [id]);
    assert!(again::<8>(&mut t, 1999).is_empty());
    assert_eq!(again::<8>(&mut t, 2000), [id], "the caller could not take it");
}

#[test]
fn a_panel_hurries_a_texture_that_is_loaded_again_but_ends_no_wait() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "a");
    t.fail(1, Failure::NoRoom, 0, &mut nobody);
    assert!(!t.promote(id, 999));
    assert_eq!(again::<8>(&mut t, 1000), [id]);
    t.set_pend(1, PEND_FLIGHT);
    assert!(t.promote(id, 1001) && !t.promote(id, 1002), "hurried, once");
    assert!(again::<8>(&mut t, 9000).is_empty());
    assert_eq!(t.lent().state[1].get(), STATE_FAILED);
}

#[test]
fn a_caster_hears_of_a_failure_once_and_of_the_image_that_comes_after_all() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "leaf");
    let landed = |t: &TexSlots| {
        let was = t.lent().head.mask_landed.get();
        t.lent().head.mask_landed.set(0);
        was
    };
    t.lent().mask_watch[1].set(1);
    t.lent().stream_watch[1].set(1);
    t.fail(1, Failure::NoRoom, 0, &mut nobody);
    assert_eq!(landed(&t), 1);
    assert_eq!(again::<8>(&mut t, 1000), [id]);
    t.fail(1, Failure::NoRoom, 1000, &mut nobody);
    assert_eq!(landed(&t), 0, "each try has every shadow drawn anew");
    t.land(id, &Image { coverage: COV_CUTOUT, ..image(30) }, &mut nobody);
    let mut out = [0; 4];
    assert_eq!((landed(&t), t.take_stream(&mut out), out[0]), (1, 1, id));
}

/// One that cast nothing for as long as its texture loaded (watch 2) is drawn without it from now on, and casts; one that cast
/// solid (watch 1) goes on so.
#[test]
fn a_failure_is_told_of_to_who_waited_for_anything() {
    let mut t = TexSlots::new();
    let ids = ["card", "wall"].map(|n| take(&mut t, n));
    for (id, watch) in ids.into_iter().zip([2, 1]) {
        t.lent().stream_watch[slot_of(id)].set(watch);
        t.fail(slot_of(id), Failure::ForGood, 0, &mut nobody);
    }
    let mut out = [0; 4];
    assert_eq!((t.take_stream(&mut out), out[0]), (1, ids[0]));
}

#[test]
fn a_table_of_waiting_textures_costs_a_frame_nothing_until_one_is_due() {
    let mut t = TexSlots::new();
    for k in 0..40 {
        take(&mut t, &alloc::format!("t{k}"));
        t.fail(k + 1, Failure::NoRoom, 0, &mut nobody);
    }
    let at = t.book.refused.at;
    for now in 0..1000 {
        assert!(again::<8>(&mut t, now).is_empty());
    }
    assert_eq!(t.book.refused.at, at, "a frame with nothing due walks the list");
}

#[test]
fn a_locked_store_waits_a_second_however_often_and_lengthens_no_wait_for_room() {
    let mut t = TexSlots::new();
    let id = take(&mut t, "a");
    let mut now = 0;
    let mut wait = |t: &mut TexSlots, why| {
        t.fail(1, why, now, &mut nobody);
        let from = now;
        while again::<1>(t, now) != [id] {
            now += 100;
            assert!(now - from <= 100_000, "never loaded again");
        }
        now - from
    };
    use Failure::{NoRoom, Unread};
    let waits = [NoRoom, NoRoom, NoRoom, Unread, Unread, Unread, Unread, NoRoom, NoRoom, Unread].map(|why| wait(&mut t, why));
    assert_eq!(waits, [1000, 2000, 4000, 1000, 1000, 1000, 1000, 1000, 2000, 1000]);
    // room that opens shortens no wait that is short already
    t.fail(1, NoRoom, now, &mut nobody);
    assert_eq!(again::<1>(&mut t, now + 1000), [id]);
    t.fail(1, Unread, now + 1000, &mut nobody);
    t.refused_anew();
    assert!(again::<1>(&mut t, now + 1999).is_empty());
    assert_eq!(again::<1>(&mut t, now + 2000), [id]);
}

#[test]
fn a_failure_of_no_known_kind_is_for_good() {
    assert_eq!([0, 1, 2, 3, 255].map(Failure::of), [Failure::ForGood, Failure::NoRoom, Failure::Unread, Failure::ForGood, Failure::ForGood]);
    for f in [Failure::ForGood, Failure::NoRoom, Failure::Unread] {
        assert_eq!(Failure::of(f as u8), f);
    }
}
