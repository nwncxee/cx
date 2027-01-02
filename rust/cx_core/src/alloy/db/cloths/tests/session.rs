//! Long sessions, in which cloth comes and goes in every way there is.

use alloc::collections::BTreeSet;

use super::*;
use crate::alloy::db::skins::placed;

const FRAMES: usize = if cfg!(miri) { 40 } else { 4000 };
const MOST: usize = 24;

/// Somebody with cloth on, and how it was made: by joints that many long, or without any.
struct One {
    id: u32,
    joints: Option<usize>,
}

struct Session {
    t: Town,
    seed: u32,
    all: Vec<One>,
}

impl Session {
    fn roll(&mut self, n: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as usize % n
    }

    /// Of a model by whose number of parts it is known.
    fn comes(&mut self) {
        let k = self.roll(4);
        let at = [self.roll(20) as f32, self.roll(20) as f32, 0.0];
        let (mut first, joints) = (strip([2, 3, 9, 3][k]), [Some(2), Some(3), Some(9), None][k]);
        if joints.is_none() {
            first.rig = None;
        }
        let nodes = core::iter::once(first).chain((0..k).map(|_| Node { turn: [0.0, 0.0, 0.0, 1.0], ..Node::default() })).collect();
        let id = self.t.hang(at, nodes);
        self.all.push(One { id, joints });
    }

    /// As when it is destroyed: C# says so first, while it has its parts.
    fn goes_away(&mut self, k: usize) {
        let One { id, .. } = self.all.swap_remove(k);
        let (w, i) = (self.t.w(), index(id));
        self.t.air.cloths.gone(&w, self.t.x.part(id, 0), w.x.obj_part_count(i) as usize);
        self.t.air.hears();
        self.t.drop(id);
    }

    /// Each has what it should, lies where nobody else does, and is where its cloth may hang.
    fn check(&mut self, hangs: bool) {
        let (mut bones, mut forms) = (BTreeSet::new(), 0);
        for One { id, joints } in &self.all {
            let p = self.t.x.part(*id, 1);
            let Some(h) = self.t.air.cloths.part(p) else { continue };
            assert!(h.cell.n == 0 || h.form.is_none(), "it swings one way at a time");
            assert!(h.cell.n == 0 || joints.is_some());
            forms += usize::from(h.form.is_some());
            let rest = strip(joints.unwrap_or(3)).places;
            if let Some(f) = &h.form {
                assert_eq!((f.now.len(), f.waits), (rest.len(), false));
                assert_eq!(self.t.air.ranges.get(&f.got.range).copied().unwrap_or((p as i32, f.n)), (p as i32, f.n));
                for (v, at) in super::facts::places(&f.now).iter().enumerate() {
                    assert!((0..3).all(|k| (at[k] - rest[v][k]).abs() < 1.0), "vertex {v} is at {at:?}");
                }
            }
            let cell = h.cell;
            for k in cell.at..cell.at + cell.n {
                assert!(bones.insert(k), "matrix {k} is two people's");
            }
            if hangs && cell.n != 0 {
                let all = self.t.bones(p);
                for (v, at) in rest.iter().enumerate() {
                    let to = placed(*at, &all[v / 2]);
                    assert!((0..3).all(|k| (to[k] - at[k]).abs() < 4.0), "vertex {v} of {joints:?} is at {to:?} and not near {at:?}");
                }
            }
        }
        let c = &self.t.air.cloths.work;
        assert_eq!((c.cells.live as usize, c.forms.len()), (self.all.iter().filter(|o| self.t.cell(self.t.x.part(o.id, 1)).n != 0).count(), forms));
        assert_eq!(c.cells.live as usize + forms, (0..c.rows.len()).filter(|&p| c.rows[p] != 0).count() - self.bare(), "nothing of anybody else is kept");
        let w = self.t.w();
        self.t.s.audit_all(&w);
        assert_eq!(self.t.audited(), []);
    }

    /// Those who have neither matrices nor a form, but something else that is not yet forgotten.
    fn bare(&self) -> usize {
        self.all.iter().filter(|o| self.t.air.cloths.part(self.t.x.part(o.id, 1)).is_some_and(|h| h.cell.n == 0 && h.form.is_none())).count()
    }
}

fn plays(seed: u32) {
    let mut s = Session { t: Town::new(64, 512), seed, all: vec![] };
    s.t.view().breeze = 1.0;
    for frame in 0..FRAMES {
        let dt = [0.0, 0.001, 1.0 / 144.0, 1.0 / 30.0, 0.25, 30.0][s.roll(6)];
        for _ in 0..s.roll(3) {
            let some = if s.all.is_empty() { None } else { Some(s.roll(s.all.len())) };
            match (s.roll(12), some) {
                (0..=2, _) if s.all.len() < MOST => s.comes(),
                (3, Some(k)) => s.goes_away(k),
                (4..=5, Some(k)) => {
                    let to = [s.roll(200) as f32, s.roll(200) as f32, 0.0];
                    s.t.goes(s.all[k].id, to);
                }
                (6, Some(k)) => {
                    let p = s.t.x.part(s.all[k].id, 1);
                    s.t.seen[p] ^= 1;
                }
                (7, _) => s.t.view().auto ^= 1,
                (8, _) => s.t.view().skinning ^= 1,
                (9, _) => s.t.air.full = !s.t.air.full,
                (10, _) if s.roll(8) == 0 => {
                    let w = s.t.w();
                    s.t.air.cloths.lose(&w);
                    s.t.air.hears();
                }
                (11, Some(k)) => {
                    let (p, lift) = (s.t.x.part(s.all[k].id, 1), s.roll(2) as f32 * 0.5);
                    s.t.x.set(s.t.x.w.part_pos, p, [0.0, 0.0, lift]);
                    let (w, i) = (s.t.w(), index(s.all[k].id));
                    s.t.s.moved(&w, i);
                }
                _ => {}
            }
        }
        s.t.view().dt = dt;
        s.t.frame(dt);
        s.check(frame % 8 == 0);
    }
    while !s.all.is_empty() {
        s.goes_away(0);
    }
    s.check(true);
    let c = &s.t.air.cloths.work;
    assert_eq!((c.cells.live, c.forms.len(), s.t.air.ranges.len()), (0, 0, 0));
    assert_eq!((c.hung.iter().flatten().count(), (0..c.rows.len()).filter(|&p| c.rows[p] != 0).count()), (0, 0));
    assert!(c.hung.len() <= MOST + 1 && c.spare.len() <= SPARE && c.cells.pages.len() <= 64, "what is kept for the next does not grow: {} {} {}", c.hung.len(), c.spare.len(), c.cells.pages.len());
    let w = s.t.w();
    s.t.air.cloths.lose(&w);
    assert!((0..4096).all(|slot| !s.t.poses.holds(slot)), "every slot goes back");
}

#[test]
fn cloth_comes_and_goes() {
    for seed in 1..=if cfg!(miri) { 1 } else { 6 } {
        plays(seed);
    }
}

/// For hours on end, in wind that turns: it is where it may be, and where it hung an hour before when the wind dies down.
#[test]
fn it_hangs_for_hours() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(4)]);
    let p = t.x.part(id, 1);
    let settled = |t: &mut Town| {
        t.air.wind.base = [0.0; 3];
        t.view().breeze = 0.0;
        for _ in 0..1000 {
            t.sways_on(id, FRAME);
        }
        t.bones(p)
    };
    let first = if cfg!(miri) { vec![] } else { settled(&mut t) };
    for frame in 0..if cfg!(miri) { 100 } else { 400_000 } {
        let turn = frame as f32 * 0.01;
        t.air.wind.base = [crate::math::sin_f32(turn) * 2.0, crate::math::cos_f32(turn) * 2.0, 0.0];
        t.view().breeze = 0.5;
        t.sways_on(id, 1.0 / 60.0);
        if frame % 1000 == 0 {
            for m in t.bones(p) {
                assert!(m[12..15].iter().all(|v| v.abs() < 3.0), "after {frame} frames it is at {m:?}");
            }
        }
    }
    if !cfg!(miri) {
        let last = settled(&mut t);
        for (a, b) in first.iter().zip(&last) {
            assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02), "{a:?} became {b:?}");
        }
    }
}

/// Carried off at a run and put down, it swings as far at 30 frames a second as at 144, and as often.
#[test]
fn it_swings_as_fast_at_any_rate() {
    let swings = |rate: usize| {
        let mut t = Town::new(4, 16);
        let id = t.hang([0.0; 3], vec![strip(4)]);
        let (p, dt, low) = (t.x.part(id, 1), 1.0 / rate as f32, strip(4).places[7]);
        t.view().breeze = 0.0;
        t.sways_on(id, dt);
        let from = t.x.w.part_world(p);
        let (mut lo, mut hi, mut turns, mut last) = (0.0f32, 0.0f32, 0, 0.0f32);
        for frame in 0..if cfg!(miri) { rate / 5 } else { 4 * rate } {
            let mut to = from;
            to[13] += (frame as f32 * dt).min(0.5) * 3.0;
            t.x.set(t.x.w.part_world, p, to);
            t.sways_on(id, dt);
            let y = placed(low, &t.bones(p)[3])[1];
            (lo, hi) = (lo.min(y), hi.max(y));
            if y * last < 0.0 {
                turns += 1;
            }
            last = y;
        }
        (lo, hi, turns)
    };
    let (slow, fast) = (swings(30), swings(144));
    if !cfg!(miri) {
        assert!((slow.0 - fast.0).abs() < 0.1 && (slow.1 - fast.1).abs() < 0.1 && (slow.2 - fast.2 as i32).abs() <= 1, "{slow:?} at 30 and {fast:?} at 144");
        assert!(fast.1 - fast.0 > 0.2, "it hardly swings: {fast:?}");
    }
}
