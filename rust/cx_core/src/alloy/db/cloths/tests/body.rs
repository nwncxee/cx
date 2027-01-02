//! The limbs that a worn strand keeps out of.

use super::*;
use crate::alloy::db::cloths::facts::places;
use crate::alloy::sims::DANGLY_MAX_CAPSULES;

const MESH: u8 = 1;

/// Somebody of four parts at the origin who wears a braid of `joints` joints, and a shape that says a limb is drawn.
struct Worn {
    t: Town,
    who: u32,
    braid: u32,
    p: usize,
    shape: Box<Shape>,
}

impl Worn {
    fn new() -> Self {
        let mut t = Town::new(16, 128);
        let who = t.make([0.0; 3], 4);
        t.creature(who);
        let mut n = strip(5);
        let rig = n.rig.as_mut().unwrap();
        rig.strand = true;
        let braid = t.hang([0.0, 0.0, 2.0], vec![n]);
        t.wear(braid, who, 0);
        t.frame(FRAME);
        let p = t.x.part(braid, 1);
        let shape = Box::new(Shape { faces: many(&[]), places: many(&[]), lo: [0.0; 3], hi: [0.0; 3], drawn: 1, stamp: 0 });
        Self { t, who, braid, p, shape }
    }

    /// Part `k` of `of` is a limb in the box `lo` to `hi` around its own place.
    fn limb(&mut self, of: u32, k: usize, lo: V3, hi: V3) -> usize {
        let p = self.t.x.part(of, k);
        self.t.p.set(self.t.p.w.part_kind, p, MESH);
        (self.t.air.shape[p], self.t.air.lo[p], self.t.air.hi[p]) = (&raw const *self.shape, lo, hi);
        p
    }

    /// He takes a step, so that all he wears has its place and what was kept of him is old.
    fn walks(&mut self) {
        self.t.frame(FRAME);
        let at = self.t.x.w.part_pos(self.t.x.part(self.who, 0));
        self.t.goes(self.who, [at[0] + 0.01, at[1], at[2]]);
        self.t.frame(FRAME);
    }

    /// It swings for a frame; how many limbs it kept out of, and whether they were those of the last frame.
    fn swings(&mut self) -> (usize, bool) {
        let kept = self.t.view().bodies_kept;
        self.t.sways_on(self.braid, FRAME);
        let n = self.t.air.cloths.part(self.p).unwrap().body.as_ref().map_or(usize::MAX, |b| b.n);
        (n, self.t.view().bodies_kept != kept)
    }
}

const THIN: [V3; 2] = [[-0.1, -0.1, 0.0], [0.1, 0.1, 1.0]];

/// A box of 20 by 20 cm and a metre high is a capsule up its middle; one that is a centimetre thick is a buckle.
#[test]
fn a_limb_is_a_capsule() {
    let mut w = Worn::new();
    w.limb(w.who, 1, THIN[0], THIN[1]);
    w.limb(w.who, 2, [-0.005, -0.1, 0.0], [0.005, 0.1, 0.3]);
    assert_eq!(w.swings(), (1, false));
    let at = w.t.x.w.part_world(w.t.x.part(w.who, 1));
    let b = w.t.air.cloths.part(w.p).unwrap().body.as_deref().unwrap();
    let (a, e) = (places(&b.a)[0], places(&b.b)[0]);
    for (got, z) in [(a, 0.1), (e, 0.9)] {
        assert!((0..3).all(|k| (got[k] - at[12 + k] - if k == 2 { z } else { 0.0 }).abs() < 1e-5), "{got:?}");
    }
    assert!((b.r[0] - 0.1).abs() < 1e-6);
}

/// What they are made of stays, so they do. They are made anew when a limb is hidden or comes, when he was composed since, and when something is
/// grafted onto him.
#[test]
fn they_are_made_anew_when_he_is_another() {
    let mut w = Worn::new();
    let p = w.limb(w.who, 1, THIN[0], THIN[1]);
    w.limb(w.who, 2, THIN[0], THIN[1]);
    assert_eq!((w.swings(), w.swings()), ((2, false), (2, true)));
    w.t.seen[p] = 0;
    assert_eq!((w.swings(), w.swings()), ((1, false), (1, true)));
    w.t.seen[p] = 1;
    assert_eq!(w.swings(), (2, false));
    w.t.air.shape[p] = core::ptr::null();
    assert_eq!(w.swings(), (1, false), "it is not drawn without a mesh");
    w.t.goes(w.who, [1.0, 0.0, 0.0]);
    w.t.frame(FRAME);
    assert_eq!(w.swings().0, 1);
    w.t.air.visible[index(w.who)] = 0;
    assert_eq!(w.swings(), (0, false));
}

/// The braid's own limbs do not hold it; those of what he wears on what he wears do, three deep.
#[test]
fn what_he_wears_has_limbs_as_well() {
    let mut w = Worn::new();
    w.limb(w.braid, 0, THIN[0], THIN[1]);
    assert_eq!(w.swings().0, 0);
    let mut on = w.who;
    for deep in 1..=5 {
        let piece = w.t.make([0.0; 3], 2);
        w.t.wear(piece, on, 0);
        w.limb(piece, 1, THIN[0], THIN[1]);
        w.walks();
        assert_eq!(w.swings().0, deep.min(3), "{deep} deep");
        on = piece;
    }
}

#[test]
fn of_too_many_limbs_the_rest_are_counted() {
    let mut w = Worn::new();
    for _ in 0..3 {
        let piece = w.t.make([0.0; 3], 16);
        w.t.wear(piece, w.who, 0);
        (0..16).for_each(|k| _ = w.limb(piece, k, THIN[0], THIN[1]));
    }
    w.t.view().capsules_dropped = 0;
    w.walks();
    assert_eq!(w.swings().0, DANGLY_MAX_CAPSULES);
    assert_eq!(w.t.view().capsules_dropped, 48 - DANGLY_MAX_CAPSULES as i32);
}

/// Jerked away from a limb that hangs beside it, the braid is thrown against it and not through it.
#[test]
fn a_braid_swings_against_a_limb() {
    let nearest = |with: bool| {
        let mut w = Worn::new();
        w.t.view().strand = 1.0;
        if with {
            w.limb(w.who, 1, [0.15, -0.1, -1.2], [0.35, 0.1, 0.3]);
        }
        let mut near = f32::MAX;
        for f in 0..if cfg!(miri) { 20 } else { 150 } {
            w.t.goes(w.who, [-0.05 * f.min(30) as f32, 0.0, 0.0]);
            w.t.frame(1.0 / 60.0);
            let (limb, j) = (w.t.x.w.part_world(w.t.x.part(w.who, 1)), &w.t.air.cloths.part(w.p).unwrap().joints);
            for x in &j.as_ref().unwrap().x[1..] {
                // (the limb stands upright, 25 cm beside him)
                let (dx, dy) = (x.x - limb[12] - 0.25, x.y - limb[13]);
                near = near.min((dx * dx + dy * dy).sqrt());
            }
        }
        near
    };
    let (with, without) = (nearest(true), nearest(false));
    // (its links keep their length after it was pushed, so it gives by a finger or two)
    assert!(with > 0.08, "{with} m from the axis of a limb that is 10 cm thick, which 3 cm are kept from");
    assert!(cfg!(miri) || without < 0.01, "nothing would hold it: {without}");
}
