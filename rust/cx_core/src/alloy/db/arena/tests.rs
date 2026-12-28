//! The arena on a device made here: a clock moved by hand, and a list of what each submit still on its way draws.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use super::layout::*;
use super::shared::Seen;
use super::*;

/// Best fit over a sorted list of gaps; a handle is one more than the first element.
pub struct Gaps {
    gaps: Vec<(u32, u32)>,
    placed: BTreeMap<u32, u32>,
}

impl Space for Gaps {
    fn make(size: u64) -> Option<Self> {
        Some(Self { gaps: vec![(0, size as u32)], placed: BTreeMap::new() })
    }
    fn place(&mut self, n: u32) -> Option<(u64, u32)> {
        let k = (0..self.gaps.len()).filter(|k| self.gaps[*k].1 >= n).min_by_key(|k| self.gaps[*k].1)?;
        let (at, len) = self.gaps[k];
        self.gaps[k] = (at + n, len - n);
        self.gaps.retain(|g| g.1 > 0);
        self.placed.insert(at, n);
        Some((u64::from(at) + 1, at))
    }
    fn free(&mut self, handle: u64) {
        let at = handle as u32 - 1;
        let n = self.placed.remove(&at).expect("a place given back twice");
        self.gaps.push((at, n));
        self.gaps.sort_unstable();
        let mut joined: Vec<(u32, u32)> = vec![];
        for (at, n) in self.gaps.drain(..) {
            match joined.last_mut() {
                Some(g) if g.0 + g.1 == at => g.1 += n,
                _ => joined.push((at, n)),
            }
        }
        self.gaps = joined;
    }
    fn used(&self) -> u64 {
        self.placed.values().map(|n| u64::from(*n)).sum()
    }
}

/// A mesh made of `seed`, and the key it carries.
struct Made {
    positions: Vec<[f32; 3]>,
    indices: Vec<u32>,
    key: Key,
    refused_at: i32,
}

impl Made {
    fn new(seed: u32, verts: usize, tris: usize) -> Self {
        let positions = (0..verts).map(|i| [seed as f32, i as f32, (i % 3) as f32]).collect();
        let indices = (0..tris * 3).map(|i| (i % verts) as u32).collect();
        Self { positions, indices, key: Key(0), refused_at: 0 }
    }
    fn mesh(&self) -> Mesh<'_> {
        Mesh { positions: &self.positions, indices: &self.indices, ..Mesh::default() }
    }
    fn run(&self) -> Vec<u16> {
        self.indices.iter().map(|i| *i as u16).collect()
    }
}

/// What is drawn: a store, and its first element and their number.
type Span = (usize, usize, usize);

/// The arena and its device.
struct On {
    arena: Arena<Gaps>,
    submits: i64,
    passed: i64,
    asks: Vec<(i64, i32)>,
    drawn: Vec<(i64, Vec<Span>)>,
    /// What the device holds, by buffer.
    memory: BTreeMap<u32, Vec<u8>>,
    device: u32,
    /// The device takes no ask.
    refuses: bool,
    /// The device has growing buffers, and this many bytes for each.
    grows: Option<i64>,
    /// Bytes sent, and the times a want of memory was to be said.
    sent: usize,
    said: i32,
}

/// The bytes the device here gives a growing buffer at once.
const PIECE: u64 = 1 << 10;

impl On {
    fn new(caps: Caps) -> Self {
        let mut arena = Arena { caps, ..Arena::default() };
        arena.reset().unwrap();
        Self { arena, submits: 0, passed: 0, asks: vec![], drawn: vec![], memory: BTreeMap::new(), device: 1, refuses: false, grows: None, sent: 0, said: 0 }
    }
    fn load(&mut self, m: &mut Made, later: bool) -> Filed {
        if let Some(r) = self.arena.again(&mut m.key, false) {
            return Ok(r);
        }
        self.arena.check(m.positions.len(), m.indices.len(), m.refused_at)?;
        let (content, run) = (content_key(&m.mesh()), m.run());
        let mut key = m.key;
        let r = self.arena.file(&m.mesh(), content, [RunIn { indices: &run, gain: 0 }, RunIn::default(), RunIn::default()], later, &mut key);
        m.key = key;
        match r {
            Ok(r) => self.not_drawn(r),
            Err(_) => m.refused_at = self.arena.reclaim_epoch(),
        }
        r
    }
    fn spans(&self, r: i32) -> Vec<Span> {
        let w = self.arena.words(r).unwrap();
        let mut s = vec![(w.fmt as usize, w.base as usize, w.verts as usize)];
        s.extend((0..3).filter(|k| w.count[*k] > 0).map(|k| (INDICES, w.first[k] as usize, w.count[k] as usize)));
        s
    }
    /// No list on its way reads what `r` was just given.
    fn not_drawn(&self, r: i32) {
        for (store, at, n) in self.spans(r) {
            for (stamp, drawn) in &self.drawn {
                let hit = drawn.iter().any(|d| d.0 == store && d.1 < at + n && at < d.1 + d.2);
                assert!(!hit || self.held_before(r, *stamp), "range {r} was given what submit {stamp} draws");
            }
        }
    }
    /// The range was drawn by that submit itself: it was shared, not placed.
    fn held_before(&self, r: i32, stamp: i64) -> bool {
        let s = self.spans(r);
        self.drawn.iter().any(|d| d.0 == stamp && d.1.contains(&s[0]))
    }
    /// As the device's thread does it: a drain only where the head says that one has work.
    fn drain(&mut self) {
        while self.arena.shared().pending.load(Relaxed) != 0 {
            let Some(ask) = self.arena.drain(self.stamp()) else { return };
            if self.refuses {
                self.arena.passed(ask, false);
                continue;
            }
            self.asks.push((self.submits + 1, ask));
        }
    }
    fn stamp(&self) -> i64 {
        if self.arena.shared().device.load(Relaxed) == self.device { self.submits + 1 } else { -1 }
    }
    fn pump(&mut self) {
        self.drain();
        let (d, frame) = (self.device, self.submits);
        let work = self.arena.pump(d);
        for n in 0..=INDICES {
            let bytes = if work >> n & 1 != 0 { self.arena.grow(n, d, frame) } else { 0 };
            if bytes > 0 && let Some(room) = self.grows {
                let mut id = self.arena.growing(n);
                if id == 0 {
                    assert!(self.arena.reserve(n) >= self.arena.reach(n));
                    id = 1 + self.memory.keys().max().copied().unwrap_or(0);
                    self.memory.insert(id, vec![]);
                }
                // as the backend does it: whole pieces from the front, and only ever more
                let have = self.memory[&id].len() as i64;
                let backed = (self.arena.reach(n) as u64).next_multiple_of(PIECE) as i64;
                let backed = backed.min(room).max(have);
                self.memory.get_mut(&id).unwrap().resize(backed as usize, 0);
                self.said += i32::from(self.arena.backed(n, d, id, backed, frame + 2));
            } else if bytes > 0 {
                let id = 1 + self.memory.keys().max().copied().unwrap_or(0);
                self.memory.insert(id, vec![0; bytes as usize]);
                self.arena.grew(n, d, id, bytes, 0);
            }
            let m = &mut self.memory;
            let sent = &mut self.sent;
            self.arena.send(n, d, &mut |id, at, bytes| {
                *sent += bytes.len();
                m.get_mut(&id).unwrap()[at as usize..][..bytes.len()].copy_from_slice(bytes);
                true
            });
        }
        if work != 0 {
            self.arena.settle();
        }
    }
    fn submit(&mut self, ranges: &[i32]) {
        self.submits += 1;
        self.drawn.push((self.submits, ranges.iter().flat_map(|r| self.spans(*r)).collect()));
    }
    fn pass(&mut self, stamp: i64) {
        self.passed = self.passed.max(stamp.min(self.submits));
        self.drawn.retain(|d| d.0 > self.passed);
        for (_, ask) in self.asks.extract_if(.., |a| a.0 <= self.passed).collect::<Vec<_>>() {
            self.arena.passed(ask, true);
        }
    }
    /// Where the device has the vertices of `r`.
    fn on_device(&self, r: i32) -> Vec<[f32; 3]> {
        let (w, stride) = (self.arena.words(r).unwrap(), Fmt::Static.stride());
        let memory = &self.memory[&self.arena.shared().buffers[w.fmt as usize].load(Relaxed)];
        let float = |i: usize| f32::from_le_bytes(memory[i * 4..][..4].try_into().unwrap());
        (0..w.verts as usize).map(|v| core::array::from_fn(|k| float((w.base as usize + v) * stride + k))).collect()
    }
    fn row(&self, r: i32) -> Seen {
        self.arena.shared().row(seat_of(r)).read().unwrap()
    }
}

fn seat_of(r: i32) -> usize {
    (r & SEAT_MASK) as usize
}

#[test]
fn one_mesh_in_two_models_is_one_range_and_goes_with_its_last_holder() {
    let mut on = On::new(Caps::default());
    let (mut a, mut twin) = (Made::new(1, 4, 2), Made::new(1, 4, 2));
    let r = on.load(&mut a, false).unwrap();
    assert_eq!((on.load(&mut a, false), on.load(&mut twin, false)), (Ok(r), Ok(r)));
    assert_eq!(on.arena.words(r).map(|w| (w.refs, w.keys)), Some((3, 2)));
    assert_eq!(on.row(r).count, [6, 0, 0]);
    for _ in 0..3 {
        assert!(on.arena.release(r));
    }
    assert!(!on.arena.release(r), "once more than it was taken");
    on.drain();
    assert_eq!((on.arena.words(r), on.row(r)), (None, Seen::default()));
    let s = on.arena.sums();
    assert_eq!((s.meshes, s.holders, s.placed, s.counts.unshared, on.arena.shortcuts.len()), (0, 0, 0, 0, 0));
    assert_eq!(on.arena.live(), Live::default());
}

#[test]
fn a_mesh_forgotten_while_it_draws_is_counted_unless_a_twin_leads_there() {
    let mut on = On::new(Caps::default());
    let (mut a, mut twin) = (Made::new(1, 4, 2), Made::new(1, 4, 2));
    on.load(&mut a, false).unwrap();
    on.load(&mut twin, false).unwrap();
    assert_eq!(on.arena.forget(a.key), None);
    assert_eq!(on.arena.forget(twin.key), Some(2));
    assert_eq!(on.arena.forget(twin.key), None);
    assert_eq!(on.arena.sums().counts.held_past_eviction, 1);
}

#[test]
fn a_refused_mesh_is_looked_at_again_once_room_came() {
    let mut on = On::new(Caps { verts: Some(100), ..Caps::default() });
    let (mut a, mut b) = (Made::new(1, 60, 1), Made::new(2, 60, 1));
    let r = on.load(&mut a, false).unwrap();
    on.pump();
    on.submit(&[r]);
    assert_eq!((on.load(&mut b, false), on.load(&mut b, false)), (Err(Refusal::Section), Err(Refusal::Again)));
    on.arena.release(r);
    on.drain();
    assert_eq!(on.load(&mut b, false), Err(Refusal::Again), "its place waits for submit 2");
    on.pass(1);
    assert_eq!((on.load(&mut b, false), on.arena.parked()), (Err(Refusal::Again), 1));
    on.submit(&[]);
    on.pass(2);
    on.load(&mut b, false).unwrap();
}

/// Each clears what a mesh without room took, in the order it was taken.
#[test]
fn a_refusal_leaves_nothing_taken() {
    let mut on = On::new(Caps { indices: Some(6), ranges: Some(1), ..Caps::default() });
    assert_eq!(on.load(&mut Made::new(1, 4, 3), false), Err(Refusal::Elements));
    assert_eq!((on.arena.sums().placed, on.arena.sums().meshes), (0, 0));
    on.load(&mut Made::new(2, 4, 1), false).unwrap();
    let placed = on.arena.sums().placed;
    assert_eq!(on.load(&mut Made::new(3, 4, 1), false), Err(Refusal::Table));
    assert_eq!(on.arena.sums().placed, placed);
}

#[test]
fn a_span_the_device_refuses_is_sent_again_and_the_others_not() {
    let mut on = On::new(Caps::default());
    let ids: Vec<i32> = (0..3).map(|k| on.load(&mut Made::new(k, 10, 1), false).unwrap()).collect();
    on.pump();
    on.arena.all_sent();
    for (k, r) in ids.iter().enumerate().filter(|(k, _)| *k != 1) {
        assert!(on.arena.write_moving(*r, &vec![[k as f32; 3]; 10], None));
        let at = on.arena.words(*r).unwrap().base as usize;
        on.arena.verts[0].touch(at, 10);
    }
    let mut went = vec![];
    let mut calls = 0;
    on.arena.send(0, 1, &mut |_, at, b| {
        calls += 1;
        went.push((at, b.len()));
        calls != 1
    });
    assert_eq!(went, [(0, 480), (960, 480)]);
    assert_eq!(on.arena.unsent(0), (1, 0, 480));
}

#[test]
fn an_id_that_outlived_its_range_reaches_nobody_and_a_worn_seat_is_given_up() {
    let mut on = On::new(Caps::default());
    on.arena.book.last_gen = 3;
    let mut old = vec![];
    for k in 0..6 {
        let r = on.load(&mut Made::new(k, 6, 2), false).unwrap();
        for o in &old {
            assert!(on.arena.release(*o));
            on.arena.add_ref(*o);
            on.arena.mark_offered(*o);
            assert!(!on.arena.write_moving(*o, &[[1.0; 3]; 6], None));
        }
        let w = on.arena.words(r).unwrap();
        assert_eq!((w.refs, w.offered, w.bound.min[0]), (1, 0, k as f32));
        on.arena.release(r);
        on.drain();
        old.push(r);
    }
    assert_eq!(old.iter().map(|r| (seat_of(*r), r >> SEAT_BITS)).collect::<Vec<_>>(), [(1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (2, 1)]);
    let s = on.arena.sums();
    assert_eq!((s.retired, s.counts.stale, s.high), (1, 4 * 15, 3));
}

#[test]
fn levels_for_a_range_that_went_are_dropped() {
    let mut on = On::new(Caps::default());
    let (mut a, mut b) = (Made::new(1, 6, 4), Made::new(2, 6, 4));
    let (ra, rb) = (on.load(&mut a, true).unwrap(), on.load(&mut b, true).unwrap());
    let rc = on.load(&mut Made::new(4, 6, 4), true).unwrap();
    let cut = |j: Option<LodJob>| {
        let mut j = j.unwrap();
        (j.levels[0], j.gains) = (vec![0, 1, 2], [7, 0]);
        j
    };
    let (ja, jb) = (cut(on.arena.next_job(0)), cut(on.arena.next_job(0)));
    assert!(jb.uv.is_empty() && jb.positions == b.positions && jb.indices == b.run());
    on.arena.cut_done(ja);
    on.arena.cut_done(jb);
    on.arena.mark_static(rb);
    on.arena.release(ra);
    on.arena.release(rc);
    on.drain();
    let late = on.arena.next_job(0).unwrap();
    assert!(!on.arena.wants(&late), "nobody need cut it");
    let new = on.load(&mut Made::new(3, 6, 4), false).unwrap();
    assert!([ra, rc].iter().any(|r| seat_of(*r) == seat_of(new) && *r != new), "the seat went on");
    on.pump();
    assert_eq!((on.row(new).count, on.row(rb).count, on.row(rb).gain), ([12, 0, 0], [12, 3, 0], [7, 0]));
    assert_eq!(on.arena.shared().static_lod_epoch.load(Relaxed), 2, "one for the reset");
}

#[test]
fn a_level_without_room_comes_once_there_is_some() {
    let mut on = On::new(Caps { indices: Some(100), ..Caps::default() });
    let mut m = [Made::new(1, 6, 10), Made::new(2, 6, 20)];
    let a = on.load(&mut m[0], true).unwrap();
    let b = on.load(&mut m[1], false).unwrap();
    let mut job = on.arena.next_job(0).unwrap();
    job.levels = [vec![0; 15], vec![0; 9]];
    on.arena.cut_done(job);
    on.pump();
    assert_eq!(on.row(a).count, [30, 0, 9], "the nearer one waits, the coarser fits");
    let epoch = on.arena.shared().lod_epoch.load(Relaxed);
    on.pump();
    assert_eq!(on.arena.shared().lod_epoch.load(Relaxed), epoch, "nothing came free");
    on.arena.release(b);
    on.pump();
    on.submit(&[a]);
    on.pass(1);
    on.pump();
    assert_eq!((on.row(a).count, on.arena.live().indices), ([30, 15, 9], 54));
    // and meshes that go take their own along, more of them than are tried at once
    let gone: Vec<i32> = (0..12).map(|k| on.load(&mut Made::new(3 + k, 6, 1), true).unwrap()).collect();
    while let Some(mut job) = on.arena.next_job(0) {
        job.levels[0] = vec![0; 40];
        on.arena.cut_done(job);
    }
    on.pump();
    assert_eq!(on.arena.levels.refused(), 12);
    gone.iter().for_each(|r| assert!(on.arena.release(*r)));
    on.pump();
    on.submit(&[a]);
    on.pass(2);
    on.pump();
    assert_eq!((on.arena.sums().live_indices, on.arena.levels.refused()), (54, 0));
    on.arena.release(a);
    on.pump();
    on.arena.lost();
    on.arena.reset().unwrap();
}

/// 4,000 indices: one mesh of 3,300, a hundred of 3 and what is left, 400. A hundred levels of 33 want 3,300, find 12 places
/// there, and the rest find theirs once the big mesh has left.
#[test]
#[cfg_attr(miri, ignore = "a hundred meshes in safe code, whose every step a shorter test takes too")]
fn every_level_without_room_is_tried_once_a_big_mesh_has_left() {
    let mut on = On::new(Caps { indices: Some(4000), ..Caps::default() });
    let big = on.load(&mut Made::new(1000, 6, 1100), false).unwrap();
    let ids: Vec<i32> = (0..100).map(|k| on.load(&mut Made::new(k, 6, 1), true).unwrap()).collect();
    while let Some(mut job) = on.arena.next_job(0) {
        job.levels[0] = vec![0; 33];
        on.arena.cut_done(job);
    }
    on.pump();
    assert_eq!(on.arena.levels.refused(), 88);
    on.arena.release(big);
    on.pump();
    on.submit(&ids);
    on.pass(1);
    // no more than eight a pump: a full arena may hold thousands of them
    let left: Vec<usize> = (0..12).map(|_| { on.pump(); on.arena.levels.refused() }).collect();
    assert_eq!(left, [80, 72, 64, 56, 48, 40, 32, 24, 16, 8, 0, 0]);
    assert!(ids.iter().all(|r| on.row(*r).count == [3, 33, 0]));
}

#[test]
fn a_move_the_device_refuses_is_sent_again() {
    let mut on = On::new(Caps::default());
    let mut m = Made::new(1, 3, 1);
    let r = on.arena.moving(&Mesh { positions: &m.positions, indices: &m.indices, ..Mesh::default() }, 77, &mut m.key).unwrap();
    on.pump();
    m.positions = vec![[5.0; 3]; 3];
    assert!(on.arena.write_moving(r, &m.positions, None));
    on.arena.send_moved(1, &mut |_, _, _| false);
    assert_ne!(on.on_device(r), m.positions);
    on.pump();
    assert_eq!(on.on_device(r), m.positions);
}

#[test]
fn a_moved_range_says_the_box_it_moved_to() {
    let mut on = On::new(Caps::default());
    let mut m = Made::new(1, 3, 1);
    let r = on.arena.moving(&Mesh { positions: &m.positions, indices: &m.indices, ..Mesh::default() }, 77, &mut m.key).unwrap();
    let epoch = on.arena.shared().epoch.load(Relaxed);
    assert!(on.arena.write_moving(r, &[[5.0, 6.0, 7.0], [9.0, 6.0, 7.0], [5.0, 10.0, 7.0]], None));
    let seen = on.row(r).bound;
    assert_eq!((seen.min, seen.max, seen.center), ([5.0, 6.0, 7.0], [9.0, 10.0, 7.0], [7.0, 8.0, 7.0]));
    assert_eq!((seen, epoch), (on.arena.words(r).unwrap().bound, on.arena.shared().epoch.load(Relaxed)));
}

#[test]
fn an_edge_in_the_middle_of_a_list_keeps_what_the_list_may_draw() {
    let mut on = On::new(Caps { verts: Some(30), ..Caps::default() });
    let [a, b, c] = [1, 2, 3].map(|k| on.load(&mut Made::new(k, 10, 1), false).unwrap());
    on.pump();
    on.submit(&[a, b, c]);
    on.arena.release(a);
    on.drain();
    on.submit(&[b, c]);
    on.arena.release(b);
    on.drain();
    assert_eq!(on.arena.edge(None), None, "the device is to be waited for");
    on.pass(2);
    // submit 3 is being recorded, and names b
    on.drawn.push((3, vec![(0, 10, 10)]));
    assert!(on.arena.edge(Some(2)).is_some());
    assert_eq!(on.arena.parked(), 1);
    let d = on.load(&mut Made::new(4, 10, 1), false).unwrap();
    assert_eq!(on.arena.words(d).unwrap().base, 0);
    assert_eq!(on.load(&mut Made::new(5, 10, 1), false), Err(Refusal::Section));
    on.submits = 3;
    on.pass(3);
    assert_eq!(on.arena.parked(), 0, "the ask from before the edge still stands");
    on.arena.release(d);
    on.drain();
    assert!(on.arena.edge(Some(i64::MAX)).is_some());
    assert_eq!(on.arena.parked(), 0);
}

#[test]
fn an_ask_the_device_refused_gives_nothing_back_and_is_made_again() {
    let mut on = On::new(Caps { verts: Some(20), ..Caps::default() });
    let (a, b) = (on.load(&mut Made::new(1, 10, 1), false).unwrap(), on.load(&mut Made::new(2, 10, 1), false).unwrap());
    on.pump();
    on.submit(&[a, b]);
    on.refuses = true;
    on.arena.release(a);
    on.pump();
    on.pump();
    assert_eq!((on.arena.parked(), on.asks.len()), (1, 0));
    assert_eq!(on.load(&mut Made::new(3, 10, 1), false), Err(Refusal::Section), "submit 1 still draws it");
    on.refuses = false;
    on.pump();
    assert_eq!(on.asks.len(), 1, "with no other range let go");
    on.submit(&[b]);
    on.pass(2);
    assert_eq!(on.arena.parked(), 0);
    on.load(&mut Made::new(3, 10, 1), false).unwrap();
    on.pump();
    assert_eq!(on.asks.len(), 0, "nothing waits");
}

/// One holder of a mesh that stays lets go between the refusal and the next frame.
#[test]
fn a_refused_ask_is_made_again_though_a_holder_let_go_meanwhile() {
    let mut on = On::new(Caps::default());
    let (mut a, mut b) = (Made::new(1, 10, 1), Made::new(2, 10, 1));
    let (ra, rb) = (on.load(&mut a, false).unwrap(), on.load(&mut b, false).unwrap());
    on.load(&mut b, false).unwrap();
    on.pump();
    on.submit(&[ra, rb]);
    on.refuses = true;
    on.arena.release(ra);
    on.pump();
    on.refuses = false;
    assert!(on.arena.release(rb));
    on.pump();
    assert_eq!((on.asks.len(), on.arena.parked()), (1, 1));
    on.submit(&[rb]);
    on.pass(2);
    assert_eq!((on.arena.parked(), on.arena.words(rb).unwrap().refs), (0, 1));
}

#[test]
fn a_lost_device_gives_back_what_waited_and_sends_all_again() {
    let mut on = On::new(Caps::default());
    let (a, b) = (on.load(&mut Made::new(1, 10, 1), false).unwrap(), on.load(&mut Made::new(2, 10, 1), false).unwrap());
    on.pump();
    on.submit(&[a, b]);
    on.arena.release(a);
    on.drain();
    assert_eq!(on.arena.parked(), 1);
    on.arena.lost();
    let head = on.arena.shared();
    assert_eq!((on.arena.parked(), head.resident[0].load(Relaxed), head.buffers[0].load(Relaxed)), (0, 0, 0));
    let late = on.asks[0].1;
    on.arena.passed(late, true);
    on.device = 2;
    on.drawn.clear();
    on.pump();
    let w = on.arena.words(b).unwrap();
    let id = on.arena.shared().buffers[0].load(Relaxed);
    assert_eq!(on.memory[&id][w.base as usize * 48..][..4], 2f32.to_le_bytes());
    assert_eq!(on.arena.shared().resident[0].load(Relaxed), 1);
    assert_eq!(on.arena.grew(0, 1, 77, 480, 0), Grown { gone: 77, say: 0 }, "a buffer of the device before is not taken");
}

#[test]
fn a_growing_buffer_keeps_what_it_was_sent() {
    let mut on = On::new(Caps::default());
    on.grows = Some(i64::MAX);
    let a = on.load(&mut Made::new(1, 10, 1), false).unwrap();
    on.pump();
    let id = on.arena.shared().buffers[0].load(Relaxed);
    assert_eq!((on.sent, on.memory[&id].len()), (10 * 48 + 3 * 2, 1024));
    // 40 more vertices go past the first piece: the buffer stays, and only they are sent
    let b = on.load(&mut Made::new(2, 40, 1), false).unwrap();
    on.pump();
    assert_eq!((on.sent, on.memory[&id].len()), (50 * 48 + 6 * 2, 3072));
    assert_eq!(on.arena.shared().buffers[0].load(Relaxed), id);
    assert_eq!((on.on_device(a)[9], on.on_device(b)[39]), ([1.0, 9.0, 0.0], [2.0, 39.0, 0.0]));
    assert_eq!(on.said, 0);
}

#[test]
fn a_growing_buffer_short_of_memory_takes_the_rest_when_it_comes() {
    let mut on = On::new(Caps::default());
    on.grows = Some(0);
    let a = on.load(&mut Made::new(1, 10, 1), false).unwrap();
    on.pump();
    assert_eq!((on.arena.shared().buffers[0].load(Relaxed), on.sent, on.said), (0, 0, 1), "nothing to draw from");
    // room for 21 vertices of 50
    on.grows = Some(1024);
    let b = on.load(&mut Made::new(2, 40, 1), false).unwrap();
    on.pump();
    let id = on.arena.shared().buffers[0].load(Relaxed);
    assert_eq!((on.on_device(a)[9], on.memory[&id].len()), ([1.0, 9.0, 0.0], 1024));
    // room comes, and is asked for once the wait is over
    on.grows = Some(i64::MAX);
    on.pump();
    assert_eq!(on.memory[&id].len(), 1024, "asked again too soon");
    on.submit(&[a]);
    on.submit(&[a]);
    on.pump();
    let all: Vec<[f32; 3]> = (0..40).map(|i| [2.0, i as f32, (i % 3) as f32]).collect();
    assert_eq!((on.on_device(b), on.said), (all, 1));
}

/// Thousands of loads, frees, frames and losses against a list of who should be there. Nothing stays behind.
#[test]
fn a_long_session_leaves_nothing_behind() {
    long_session(None);
}

#[test]
fn nor_does_one_on_growing_buffers() {
    long_session(Some(i64::MAX));
}

fn long_session(grows: Option<i64>) {
    // full sooner under Miri, which gets through a few steps only
    let room = if cfg!(miri) { 100 } else { 400 };
    let mut on = On::new(Caps { verts: Some(room), indices: Some(2000), ..Caps::default() });
    on.grows = grows;
    let mut meshes: Vec<Made> = (0..40).map(|k| Made::new(k, 5 + k as usize % 23, 1 + k as usize % 7)).collect();
    // by mesh: its range and the holders this side has
    let mut held: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    // ids whose range has gone, and how often they were tried
    let (mut gone, mut ending, mut tried): (Vec<i32>, Vec<i32>, i32) = (vec![], vec![], 0);
    on.arena.book.last_gen = 6;
    let (mut seed, mut refused, mut compared) = (7u32, 0, 0);
    let mut rand = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % n
    };
    for step in 0..if cfg!(miri) { 60 } else { 40_000 } {
        if on.arena.shared().pending.load(Relaxed) == 0 {
            gone.append(&mut ending);
        }
        if let Some(&old) = gone.get(rand(gone.len().max(1) as u32) as usize) {
            on.arena.add_ref(old);
            assert!(on.arena.release(old) && !on.arena.write_moving(old, &[[9.0; 3]], None));
            on.arena.mark_static(old);
            on.arena.want_bake(old);
            assert!(on.arena.words(old).is_none());
            tried += 5;
        }
        match rand(10) {
            0..=3 => {
                let k = rand(40) as usize;
                match on.load(&mut meshes[k], rand(2) == 0) {
                    Ok(r) => {
                        // let go and not collected yet, a range is taken up again
                        ending.retain(|e| *e != r);
                        let h = held.entry(k).or_insert((r, 0));
                        assert_eq!(h.0, r);
                        h.1 += 1;
                    }
                    Err(_) => refused += 1,
                }
            }
            4..=7 => {
                let Some((&k, _)) = held.iter().nth(rand(held.len().max(1) as u32) as usize) else { continue };
                let h = held.get_mut(&k).unwrap();
                on.arena.release(h.0);
                h.1 -= 1;
                if h.1 == 0 {
                    ending.push(h.0);
                    held.remove(&k);
                    if rand(4) == 0 {
                        on.arena.forget(meshes[k].key);
                    }
                }
            }
            8 => {
                on.pump();
                let r: Vec<i32> = held.values().map(|h| h.0).collect();
                on.submit(&r);
                if let Some(mut job) = on.arena.next_job(0) {
                    job.levels[0] = job.indices[..3].to_vec();
                    on.arena.cut_done(job);
                }
            }
            _ if rand(200) == 0 => {
                // a device goes, said so or found out at the next pump
                if rand(2) == 0 {
                    on.arena.lost();
                }
                (on.device, on.submits, on.passed) = (on.device + 1, 0, 0);
                (on.drawn, on.asks) = (vec![], vec![]);
                on.memory.clear();
                on.pump();
                assert_eq!(on.arena.parked(), 0, "places wait for a clock that is gone");
            }
            _ if rand(20) == 0 => {
                // an area's edge, as often without word from the device: then nothing that waits comes back
                let (waited, told) = (on.arena.parked(), rand(2) == 0);
                assert!(on.arena.edge(told.then_some(on.passed)).is_some() == (told || waited == 0));
                assert!(told || on.arena.parked() == waited);
            }
            _ => {
                on.refuses = rand(8) == 0;
                on.pass(on.submits - i64::from(rand(3)));
            }
        }
        if step % 16 == 0 {
            for (k, (r, refs)) in &held {
                let w = on.arena.words(*r).unwrap();
                assert_eq!((w.refs, w.verts as usize), (*refs, meshes[*k].positions.len()));
                let (mut v, mut i) = (vec![0.0; w.verts as usize * 3], vec![0; w.count[0] as usize]);
                on.arena.read(*r, false, true, &mut v, &mut i).unwrap();
                assert_eq!((v.as_flattened_of(), i), (meshes[*k].positions.clone(), meshes[*k].run()));
                let s = on.row(*r);
                assert_eq!((s.id, s.base, s.count, s.sig), (*r as u32, w.base, w.count, w.sig));
                if on.arena.unsent(0).0 == 0 && on.stamp() >= 0 {
                    assert_eq!(on.on_device(*r), meshes[*k].positions);
                    compared += 1;
                }
            }
            assert_eq!(on.arena.sums().holders, held.values().map(|h| i64::from(h.1)).sum::<i64>());
        }
    }
    assert!(refused > 0, "the arena was never full");
    assert!(cfg!(miri) || compared > 1000, "{compared} meshes looked at on the device");
    let s = on.arena.sums();
    assert_eq!(s.counts.stale, tried);
    assert!(cfg!(miri) || s.retired > 100, "{} seats given up", s.retired);
    for (r, refs) in held.into_values() {
        (0..refs).for_each(|_| assert!(on.arena.release(r)));
    }
    on.refuses = false;
    on.pump();
    on.pump();
    on.submit(&[]);
    on.pass(on.submits);
    let s = on.arena.sums();
    assert_eq!((s.meshes, s.holders, s.placed, s.parked, s.over_released), (0, 0, 0, 0, 0));
    assert_eq!((s.counts.unshared, on.arena.live(), on.arena.shortcuts.len()), (0, Live::default(), 0));
    on.arena.reset().unwrap();
}

/// Stores in pages of four records, so that a trim has something to let go of.
fn small_pages() -> On {
    let mut on = On::new(Caps::default());
    let grow = Growth { first: 32, step: 32 };
    on.arena.verts[0] = Store::new(Fmt::Static.stride(), 2, 32, grow);
    on.arena.indices = Store::new(1, 2, 32, grow);
    on
}

/// The mesh is at indices 0..3 and its level at 15..18, past one that goes: pages 0 to 4 are in use.
#[test]
fn an_edge_keeps_the_pages_of_a_level_that_lies_far_from_its_mesh() {
    let mut on = small_pages();
    let a = on.load(&mut Made::new(1, 3, 1), true).unwrap();
    let b = on.load(&mut Made::new(2, 3, 4), false).unwrap();
    let mut job = on.arena.next_job(0).unwrap();
    job.levels[0] = vec![2, 1, 0];
    on.arena.cut_done(job);
    on.pump();
    assert_eq!(on.row(a).first, [0, 15, 0]);
    on.arena.release(b);
    on.drain();
    assert_eq!(on.arena.edge(Some(i64::MAX)), Some(0));
    let (mut v, mut i) = ([0.0; 9], [9; 3]);
    on.arena.read(a, true, true, &mut v, &mut i).unwrap();
    assert_eq!(i, [2, 1, 0]);
}

/// A mesh that came and went before it was sent, past one that stays: 3 vertices and 3 indices, then 12 of each.
#[test]
fn an_edge_with_bytes_still_to_be_sent_keeps_their_pages() {
    let mut on = small_pages();
    let mut stays = Made::new(1, 3, 1);
    let a = on.load(&mut stays, false).unwrap();
    let b = on.load(&mut Made::new(2, 12, 4), false).unwrap();
    on.pump();
    on.arena.release(b);
    on.drain();
    assert_eq!(on.arena.edge(None), None);
    on.submit(&[a]);
    on.pass(1);
    let c = on.load(&mut Made::new(3, 12, 4), false).unwrap();
    on.arena.release(c);
    on.drain();
    assert_eq!(on.arena.edge(Some(i64::MAX)), Some(0), "3..15 of both is still to be sent");
    on.pump();
    // 16 of each are backed, 4 in use and 4 kept: 8 vertices of 48 bytes, 8 indices of 2
    assert_eq!(on.arena.edge(Some(i64::MAX)), Some(8 * 48 + 8 * 2));
    on.pump();
    assert_eq!(on.on_device(a), stays.positions);
}

trait Threes {
    fn as_flattened_of(&self) -> Vec<[f32; 3]>;
}
impl Threes for Vec<f32> {
    fn as_flattened_of(&self) -> Vec<[f32; 3]> {
        self.as_chunks::<3>().0.to_vec()
    }
}

/// A mesh close to another has its room with it when its levels are cut, by the arena and by the charter.
#[test]
fn the_room_of_a_mesh_goes_where_its_levels_are_cut() {
    let mut on = On::new(Caps::default());
    let (m, room) = (Made::new(1, 6, 4), [0.001, 0.002, 0.003, 0.004, 0.005, 0.006]);
    let mut file = |room: &[f32], skin: Option<Skin<'_>>| {
        let mesh = Mesh { room, skin, ..m.mesh() };
        let run = RunIn { indices: &m.run(), gain: 0 };
        on.arena.file(&mesh, content_key(&mesh), [run, RunIn::default(), RunIn::default()], true, &mut Key(0)).unwrap()
    };
    let (near, alone, short) = (file(&room, None), file(&[], None), file(&room[..5], None));
    assert!(near != alone && short == alone);
    assert_eq!([0; 2].map(|n| on.arena.next_job(n).unwrap().room), [room.to_vec(), vec![]]);
    let read = |range: i32, len: usize| {
        let (mut p, mut n, mut u, mut w, mut c, mut i, mut r) = ([[0.0; 3]; 6], [[0.0; 3]; 6], [[0.0; 2]; 6], [0; 6], [0; 6], [0; 12], [0.0; 6]);
        let to = Parts {
            positions: &mut p, normals: &mut n, uv: &mut u, tangents: &mut w, paint: &mut c, sets: &mut [], room: &mut r[..len], indices: &mut i,
        };
        on.arena.take_apart(range, to).then_some(r)
    };
    assert_eq!((read(near, 6), read(alone, 6), read(near, 5)), (Some(room), Some([f32::INFINITY; 6]), None));
}
