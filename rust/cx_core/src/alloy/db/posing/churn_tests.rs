//! Long sessions of anybody posed by anything, against a model that works each pose out from the names, and a store that is so small that
//! what is played goes and comes back all the time.

use alloc::vec;
use alloc::vec::Vec;

use super::tests::{Named, ROOM, SMALL, Said, Stage, node, track};
use super::world::index;
use super::{CTL_POSITION, V3, flag};

struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n
    }
}

/// A place between its keys, on the straight line.
fn at(t: &Said, time: f32) -> V3 {
    let key = |k: usize| -> V3 { [t.values[3 * k], t.values[3 * k + 1], t.values[3 * k + 2]] };
    let Some(k) = t.times.iter().position(|&k| k >= time) else { return key(t.times.len() - 1) };
    if k == 0 {
        return key(0);
    }
    let a = (time - t.times[k - 1]) / (t.times[k] - t.times[k - 1]);
    core::array::from_fn(|c| key(k - 1)[c] * (1.0 - a) + key(k)[c] * a)
}

/// What the parts of `id` are to be after animation `a`, whose nodes from `root` on count.
fn expected(s: &Stage, id: u32, a: usize, root: usize, t: f32, weight: f32) -> Vec<V3> {
    let model = s.w.obj_model(index(id));
    let binds = s.binds(a, root, model);
    (0..s.models[model as usize - 1].len())
        .map(|n| {
            let was = s.w.part_pos(s.part(id, n));
            let Some(by) = binds.iter().position(|&m| m == n as i32) else { return was };
            s.anims[a][by].tracks.iter().fold(was, |was, k| {
                let to = at(k, t);
                if weight >= 1.0 { to } else { core::array::from_fn(|c| to[c] * weight + was[c] * (1.0 - weight)) }
            })
        })
        .collect()
}

fn animation(d: &mut Dice, long: usize) -> Vec<Named> {
    (0..2 + d.roll(5))
        .map(|k| {
            let n = 1 + d.roll(long);
            let times: Vec<f32> = (0..n).map(|k| k as f32 * 0.25).collect();
            let values: Vec<f32> = (0..3 * n).map(|_| d.roll(100) as f32 / 10.0).collect();
            let tracks = if d.roll(5) == 0 { vec![] } else { vec![track(CTL_POSITION, 3, &times, &values)] };
            node(d.roll(8) as u32, if k == 0 { -1 } else { d.roll(k) as i32 }, tracks)
        })
        .collect()
}

fn session(seed: u32, steps: usize) {
    let mut d = Dice(seed);
    let mut s = Stage::new(40, 256);
    for _ in 0..8 {
        let names: Vec<u32> = (0..1 + d.roll(5)).map(|_| d.roll(8) as u32).collect();
        s.chain(&names);
    }
    let long = if cfg!(miri) { 12 } else { 40 };
    for _ in 0..if cfg!(miri) { 12 } else { 60 } {
        let a = animation(&mut d, long);
        s.anims.push(a);
    }
    // who there is, and what each wears, the last put on first
    let mut of: Vec<(u32, Vec<u32>)> = vec![];
    let mut went = 0;
    for step in 0..steps {
        if of.len() < 3 || of.len() < 8 && d.roll(6) == 0 {
            let id = s.make(1 + d.roll(8) as u32);
            let mut wears = vec![];
            for _ in 0..d.roll(3) {
                let c = s.make(1 + d.roll(8) as u32);
                let k = d.roll(s.w.parts_of(index(id)).len());
                s.wear(id, k, c);
                wears.insert(0, c);
            }
            of.push((id, wears));
        } else if d.roll(12) == 0 {
            let (id, wears) = of.swap_remove(d.roll(of.len()));
            wears.into_iter().for_each(|c| s.drop(c));
            s.drop(id);
        }
        if d.roll(40) == 0 {
            // a model file was changed: its animation is another, and says so
            let a = d.roll(s.anims.len());
            if let Some(&id) = s.stated.get(&a) {
                s.p.tracks.forget(id);
            }
            s.anims[a] = animation(&mut d, long);
        }
        let (id, wears) = of[d.roll(of.len())].clone();
        let (a, t, weight) = (d.roll(s.anims.len()), d.roll(80) as f32 * 0.03, [1.0, 1.0, 0.5, 0.25][d.roll(4)]);
        s.w.flag(index(id), flag::POSE_OWED);
        let model = s.w.obj_model(index(id));
        let binds = s.binds(a, 0, model);
        let mut parts: Vec<(u32, Vec<V3>)> = vec![(id, expected(&s, id, a, 0, t, weight))];
        for c in wears {
            let on = s.w.part_node(s.w.obj_attach_part(index(c)) as usize);
            let root = if on == 0 { Some(0) } else { binds.iter().position(|&m| m == on).and_then(|under| s.child(a, under as i32, s.w.obj_model(index(c)))) };
            let to = match root {
                // somebody of whom it drives nothing has no pieces that it drives
                Some(root) if binds.iter().any(|&m| m >= 0) => expected(&s, c, a, root, t, weight),
                _ => (0..s.w.parts_of(index(c)).len()).map(|k| s.w.part_pos(s.part(c, k))).collect(),
            };
            parts.push((c, to));
        }
        let before = parts.clone().into_iter().map(|(o, _)| (o, (0..s.w.parts_of(index(o)).len()).map(|k| s.w.part_pos(s.part(o, k))).collect::<Vec<_>>()));
        let changed: Vec<i32> = before.zip(&parts).filter(|(was, to)| was.1 != to.1).map(|(was, _)| index(was.0) as i32).collect();
        let gone = s.p.tracks.held().gone;
        s.asked.clear();
        let moved = s.pose(id, a, t, weight);
        went += usize::from(s.p.tracks.held().gone != gone);
        for (o, to) in &parts {
            for (k, to) in to.iter().enumerate() {
                let is = s.w.part_pos(s.part(*o, k));
                assert!((0..3).all(|c| (is[c] - to[c]).abs() < 1e-4), "part {k} of {o:x} at step {step}: {is:?} for {to:?}");
            }
        }
        assert_eq!(moved, changed, "who moved at step {step}");
        s.p.tracks.check();
        assert!((s.p.tracks.held().bytes as usize) < 2 * ROOM, "the store has a bound");
        assert_eq!(s.p.head.crammed, 0, "and room for whoever plays");
    }
    assert!(went > if cfg!(miri) { 0 } else { 3 }, "what is played goes and comes back: {went}");
    s.p.tracks.forget_all();
    let h = s.p.tracks.held();
    assert_eq!((h.anims, h.fits, h.bytes, h.stated - h.gone), (0, 0, 0, 0));
}

#[test]
fn a_long_session_poses_everybody_as_the_model_says() {
    if cfg!(miri) {
        return session(3, 24);
    }
    for seed in 1..40 {
        session(seed * 7919, 1500);
    }
}

/// An id is never that of another animation, however often its row was given out.
#[test]
fn an_id_of_one_that_went_is_nobodys() {
    let mut s = Stage::new(2, 4);
    s.chain(&[1]);
    s.anims.push(vec![node(1, -1, vec![])]);
    let first = s.state(0);
    let mut last = first;
    for _ in 0..if cfg!(miri) { 20 } else { 5000 } {
        s.p.tracks.forget(last);
        assert!(s.p.tracks.anim(last).is_none());
        last = s.state(0);
        assert_ne!(last, first);
    }
    assert!(s.p.tracks.anim(first).is_none() && s.p.tracks.anim(0).is_none());
    assert_eq!(s.p.tracks.held().anims, 1);
}

/// Models that are read anew all session long each fit the same few animations.
#[test]
fn the_fits_of_models_that_went_do_not_pile_up() {
    let mut s = Stage::new(4, 8);
    s.anims.push(vec![node(1, -1, vec![track(CTL_POSITION, 3, &[0.0], &[1.0; 3])])]);
    let mut most = 0;
    for k in 0..if cfg!(miri) { 40 } else { 3000 } {
        let model = s.chain(&[1]);
        let id = s.make(model);
        assert_eq!(s.pose(id, 0, 0.0, 1.0).len(), 1, "model {k}");
        s.drop(id);
        s.p.tracks.check();
        most = most.max(s.p.tracks.held().bytes as usize);
        assert_eq!(s.p.tracks.held().anims, 1, "what plays stays");
    }
    assert!(most <= ROOM + 4096 && s.p.tracks.held().fits as usize <= SMALL.kept_rows, "{most} bytes");
}
