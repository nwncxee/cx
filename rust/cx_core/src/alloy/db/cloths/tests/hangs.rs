//! Cloth that swings by joints, and how it goes over to the engine's way and back.

use super::*;
use crate::alloy::db::cloths::forms::DEFORM;
use crate::alloy::db::poses::Turn;
use crate::alloy::sims::{DANGLY_CLASS_JIGGLE, DANGLY_CLASS_STATIC, DANGLY_CLASS_SWAY};

impl Town {
    /// Where the bone at `at` was lifted to in this frame, and in the last.
    fn lifts(&self, at: i32) -> [V3; 2] {
        // SAFETY: the slot is somebody's, so both halves have it.
        unsafe {
            let v = self.poses.view().read();
            [v.now, v.before].map(|half| {
                let m = half.cast::<Mat>().add(at as usize).read();
                [m[12], m[13], m[14]]
            })
        }
    }

    fn kept(&self) -> (i32, i32, [i32; 7]) {
        let c = &self.air.cloths.work.cells;
        (c.live, c.high, c.spare())
    }
}

/// Who swings by joints and who goes the engine's way is the same whatever else is known of them (docs/spec/dangly-motions.md, 4).
#[test]
fn each_kind_goes_its_way() {
    let of = |class, set: fn(&mut View)| {
        let mut t = Town::new(4, 16);
        let mut n = strip(3);
        n.rig.as_mut().unwrap().class = class;
        let id = t.hang([0.0; 3], vec![n]);
        set(t.view());
        t.sways_on(id, FRAME);
        let (p, v) = (t.x.part(id, 1), t.view());
        let did = [v.swaying, v.jiggling, v.swinging, v.stocked, v.resting];
        assert_eq!((t.cell(p).n != 0, t.air.cloths.part(p).is_some_and(|h| h.stock.is_some())), (did[..3] != [0; 3], did[3] != 0));
        did
    };
    assert_eq!(of(DANGLY_CLASS_SWAY, |_| ()), [1, 0, 0, 0, 0]);
    assert_eq!(of(DANGLY_CLASS_JIGGLE, |_| ()), [0, 1, 0, 0, 0]);
    assert_eq!(of(DANGLY_CLASS_SWING, |_| ()), [0, 0, 1, 0, 0]);
    assert_eq!(of(DANGLY_CLASS_STATIC, |_| ()), [0, 0, 0, 0, 1]);
    if cfg!(miri) {
        return; // (the knobs choose among the same ways)
    }
    assert_eq!(of(DANGLY_CLASS_STATIC, |v| v.auto = 0), [0, 0, 0, 0, 1], "it would come to rest anyway");
    assert_eq!(of(DANGLY_CLASS_SWING, |v| v.auto = 0), [0, 0, 0, 1, 0]);
    assert_eq!(of(DANGLY_CLASS_SWING, |v| v.swing = 0), [0, 0, 0, 1, 0]);
    assert_eq!(of(DANGLY_CLASS_SWING, |v| v.sway = 0), [0, 0, 1, 0, 0]);
    assert_eq!(of(DANGLY_CLASS_JIGGLE, |v| v.skinning = 0), [0, 0, 0, 1, 0]);
    assert_eq!(of(DANGLY_CLASS_SWING, |v| v.enabled = 0), [0; 5]);
}

/// Cells of one size follow each other from the front of a slot, one that is given back is the next one's, and another size has a slot of its own.
#[test]
fn four_of_two_joints_lie_side_by_side() {
    let mut t = Town::new(16, 64);
    let ids: Vec<u32> = (0..4).map(|k| t.hang([k as f32, 0.0, 0.0], vec![strip(2)])).collect();
    ids.iter().for_each(|&id| _ = t.sways_on(id, FRAME));
    let at: Vec<Cell> = ids.iter().map(|&id| t.cell(t.x.part(id, 1))).collect();
    let first = at[0].at;
    assert_eq!((first as usize % BONES, at), (0, [0, 2, 4, 6].map(|k| Cell { at: first + k, n: 2 }).to_vec()));
    assert_eq!(t.kept(), (4, 4, [0, 28, 0, 0, 0, 0, 0]));

    let (p, w) = (t.x.part(ids[1], 1), t.w());
    t.air.cloths.recycled(&w, p);
    assert_eq!((t.cell(p), t.base[p], t.air.cloths.part(p).is_none(), t.kept().0), (Cell::default(), -1, true, 3));
    let next = t.hang([9.0, 0.0, 0.0], vec![strip(2)]);
    t.sways_on(next, FRAME);
    assert_eq!(t.cell(t.x.part(next, 1)), Cell { at: first + 2, n: 2 }, "no fresh one while there is one that was given back");

    let wide = t.hang([0.0; 3], vec![strip(16), mesh_of(1)]);
    t.sways_on(wide, FRAME);
    let Cell { at, n } = t.cell(t.x.part(wide, 1));
    assert_eq!((n, at as usize % BONES), (16, 0));
    assert_ne!(at / BONES as i32, first / BONES as i32);
}

fn mesh_of(n: usize) -> Node {
    Node { turn: [0.0, 0.0, 0.0, 1.0], places: vec![[0.0; 3]; n], ..Node::default() }
}

/// One with more joints than a palette has matrices is not cut short: it goes the engine's way, and says so.
#[test]
fn too_many_joints_are_refused() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(BONES + 1)]);
    t.sways_on(id, FRAME);
    assert_eq!((t.cell(t.x.part(id, 1)), t.view().no_bone_range, t.view().stocked, t.kept()), (Cell::default(), 1, 1, (0, 0, [0; 7])));
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(BONES)]);
    t.sways_on(id, FRAME);
    assert_eq!((t.cell(t.x.part(id, 1)).n, t.view().no_bone_range), (64, 0));
}

/// Nobody takes a slot while workers may read the pool, and whoever had to wait has one as soon as they do not.
#[test]
fn a_slot_is_taken_only_while_it_is_quiet() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let p = t.x.part(id, 1);
    // SAFETY: nobody else has it.
    unsafe { (*t.skins.view()).quiet = 0 };
    t.sways_on(id, FRAME);
    assert_eq!((t.cell(p).n, t.view().no_bone_range, t.view().stocked), (0, 1, 1));
    // SAFETY: as above.
    unsafe { (*t.skins.view()).quiet = 1 };
    t.sways_on(id, FRAME);
    assert_eq!((t.cell(p).n, t.view().no_bone_range, t.air.cloths.part(p).unwrap().stock.is_none()), (4, 1, true));
}

/// In its first frame a cloth was where it is, then it was where it was a frame ago, and once it hangs still it is where it was.
#[test]
fn what_it_was_a_frame_ago_is_its_own() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let p = t.x.part(id, 1);
    t.sways_on(id, FRAME);
    t.poses.pose(Turn::Still);
    let low = t.cell(p).at + 2;
    let [now, was] = t.lifts(low);
    assert_eq!(now, was, "what somebody else left there does not smear");
    t.view().wind_gain = 1.0;
    let n = t.x.part(id, 1);
    for k in 0..3 {
        let to = t.x.w.part_world(n);
        let mut to = to;
        to[13] += 0.05 * (k + 1) as f32;
        t.x.set(t.x.w.part_world, n, to);
        let before = t.lifts(low)[0];
        t.sways_on(id, FRAME);
        t.poses.pose(Turn::Still);
        let [now, was] = t.lifts(low);
        assert_eq!(was, before);
        assert_ne!(now, was, "it trails behind");
    }
    if cfg!(miri) {
        return; // (to hang still takes it some hundred frames)
    }
    for _ in 0..2000 {
        t.sways_on(id, FRAME);
        t.poses.pose(Turn::Still);
    }
    let [now, was] = t.lifts(low);
    assert_eq!(now, was);
    assert!(t.view().settled > 0, "it came to rest");
}

/// A row of the models that is used again is another model's: C# is asked for that one, and nobody swings as the one before it did.
#[test]
fn a_row_used_again_is_another_model() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let (p, root) = (t.x.part(id, 1), t.x.part(id, 0));
    t.sways_on(id, FRAME);
    assert_eq!(t.cell(p).n, 4);
    let (one, w) = (t.p.w.part_model(p), t.w());
    t.air.cloths.gone(&w, root, 2);
    let next = one + (1 << 24);
    assert_eq!(index(next), index(one));
    let mut of = (*t.air.models[&one]).clone();
    of.nodes[1].rig.as_mut().unwrap().class = DANGLY_CLASS_STATIC;
    t.air.models.insert(next, Rc::new(of));
    for q in [root, p] {
        t.p.set(t.p.w.part_model, q, next);
    }
    t.sways_on(id, FRAME);
    assert_eq!((t.cell(p).n, t.view().resting), (0, 1));
}

/// Its shadow has room for as far as it swings for as long as it swings, and no longer.
#[test]
fn its_shadow_has_room_while_it_swings() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let p = t.x.part(id, 1);
    let reach = |t: &mut Town| t.air.cloths.work.cells.reach[p];
    let ways: [fn(&mut Town, u32, usize); 4] = [
        |t, id, _| {
            let w = t.w();
            _ = t.air.cloths.walk(&w, index(id), 0, Far { rests: true, no_walls: true });
        },
        |t, _, p| {
            let w = t.w();
            t.air.cloths.recycled(&w, p);
        },
        |t, _, p| {
            let w = t.w();
            t.air.cloths.gone(&w, p, 1);
        },
        |t, _, _| {
            let w = t.w();
            t.air.cloths.lose(&w);
        },
    ];
    for (k, goes) in ways.iter().enumerate() {
        t.sways_on(id, FRAME);
        assert!(reach(&mut t) > 0.0, "{k}");
        goes(&mut t, id, p);
        assert_eq!(reach(&mut t), 0.0, "{k}");
    }
}

/// Too far off it hangs as it was made, and nothing of it is kept; near again it begins anew.
#[test]
fn far_off_it_lets_go_of_all() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let p = t.x.part(id, 1);
    t.sways_on(id, FRAME);
    let w = t.w();
    let did = t.air.cloths.walk(&w, index(id), 0, Far { rests: true, no_walls: true }).unwrap_or_default();
    assert_eq!((did, t.air.cloths.part(p).is_none(), t.base[p], t.kept().0), (Walked { rigid: 1, walls: 0 }, true, -1, 0));
    t.sways_on(id, FRAME);
    assert_eq!(t.cell(p).n, 4);
}

/// An animation that lifts the part off its rest has it: the shape its joints drew is where the engine's way begins, and it goes back once it has hung at rest
/// for half a second.
#[test]
fn an_animation_takes_it_over_and_gives_it_back() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let p = t.x.part(id, 1);
    for _ in 0..4 {
        t.sways_on(id, FRAME);
    }
    let bones = t.bones(p);
    let was = t.x.w.part_pos(p);
    t.x.set(t.x.w.part_pos, p, [0.0, 0.0, was[2] + 0.5]);
    t.x.set(t.x.w.part_parent, p, t.x.part(id, 0) as i32);
    t.sways_on(id, FRAME);
    let h = t.air.cloths.part(p).unwrap();
    assert!(h.held && h.joints.is_none() && h.cell.n == 0);
    let (now, rest) = (super::facts::places(&h.form.as_ref().unwrap().now), strip(3).places);
    for (v, at) in now.iter().enumerate() {
        let drew = crate::alloy::db::skins::placed(rest[v], &bones[v / 2]);
        assert!((0..3).all(|k| (at[k] - drew[k]).abs() < 0.1), "vertex {v} jumped from {drew:?} to {at:?}");
    }
    t.x.set(t.x.w.part_pos, p, was);
    let mut frames = 0;
    while t.air.cloths.part(p).unwrap().held {
        t.sways_on(id, FRAME);
        frames += 1;
        assert!(frames < 200, "it never goes back");
    }
    assert!(frames >= 16, "after {frames} frames it did not hang still yet");
    assert!(t.cell(p).n == 4 && t.air.cloths.part(p).unwrap().form.is_none());
}

/// A part that an animation held as its object's tree changed hangs by joints from the first frame, and begins in its own shape where it goes the engine's
/// way. (One that is made anew never went on as the one before it: [`Cloths::recycled`].)
#[test]
fn a_tree_that_changed_begins_anew() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let (p, root) = (t.x.part(id, 1), t.x.part(id, 0));
    let was = t.x.w.part_pos(p);
    t.x.set(t.x.w.part_parent, p, root as i32);
    for auto in [1, 0] {
        t.view().auto = 1;
        for _ in 0..4 {
            t.sways_on(id, FRAME);
        }
        t.x.set(t.x.w.part_pos, p, [0.0, 0.0, was[2] + 0.5]);
        t.sways_on(id, FRAME);
        let h = t.air.cloths.part(p).unwrap();
        assert!(h.held && h.fade.as_ref().is_some_and(|f| f.left > 0.0));
        let w = t.w();
        t.air.cloths.gone(&w, root, 2);
        t.air.hears();
        assert!(t.air.cloths.part(p).is_none());

        t.x.set(t.x.w.part_pos, p, was);
        t.view().auto = auto;
        t.sways_on(id, FRAME);
        let h = t.air.cloths.part(p).unwrap();
        assert!(!h.held && h.fade.is_none() && (h.cell.n != 0) == (auto != 0));
        t.air.hears();
    }
}

/// Whatever is no number, or too long, or too far: it is a number again as soon as what it was given is.
#[test]
fn nothing_of_it_stays_no_number() {
    for bad in [f32::NAN, f32::INFINITY, 1.0e38] {
        let mut t = Town::new(4, 16);
        let id = t.hang([0.0; 3], vec![strip(3)]);
        let p = t.x.part(id, 1);
        t.sways_on(id, FRAME);
        let was = t.x.w.part_world(p);
        let mut to = was;
        to[12] = bad;
        t.x.set(t.x.w.part_world, p, to);
        t.sways_on(id, FRAME);
        t.sways_on(id, bad);
        t.x.set(t.x.w.part_world, p, was);
        for _ in 0..8 {
            t.sways_on(id, FRAME);
        }
        for m in t.bones(p) {
            assert!(m.iter().all(|v| v.is_finite() && v.abs() < 10.0), "after {bad}: {m:?}");
        }
    }
}

/// Who has a cell after somebody else finds nothing of theirs: a bone that no joint moves rests, and he was where he is.
#[test]
fn a_cell_has_nothing_of_who_had_it() {
    let mut t = Town::new(8, 16);
    let one = t.hang([0.0, 0.0, 9.0], vec![strip(3)]);
    let p = t.x.part(one, 1);
    t.sways_on(one, FRAME);
    t.poses.pose(Turn::Still);
    let (w, had) = (t.w(), t.cell(p));
    cells::matrices(&w, had.at, had.n).fill([7.0; 16]);
    t.poses.pose(Turn::Still);
    t.air.cloths.recycled(&w, p);

    let mut n = strip(3);
    n.rig.as_mut().unwrap().bone_joint[0] = -1;
    // (of another model than the first)
    let next = t.hang([0.0; 3], vec![n, mesh_of(1)]);
    let q = t.x.part(next, 1);
    t.p.settle();
    t.sways_on(next, FRAME);
    assert_eq!(t.cell(q), had);
    assert_ne!(t.p.marks(q) & DEFORM, 0, "its shadow is another");
    let one = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    assert_eq!(t.bones(q)[0], one);
    t.poses.pose(Turn::Still);
    let [now, was] = t.lifts(had.at + 2);
    assert_eq!(now, was);
}

/// Whoever is moved as a whole is not held by an animation; and one that only crosses its rest has it as long as before.
#[test]
fn it_is_held_until_it_has_rested_long_enough() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    let (p, root) = (t.x.part(id, 1), t.x.part(id, 0));
    t.x.set(t.x.w.part_parent, p, root as i32);
    t.x.set(t.x.w.part_pos, root, [3.0, 0.0, 1.0]);
    t.sways_on(id, FRAME);
    assert!(!t.air.cloths.part(p).unwrap().held);
    let was = t.x.w.part_pos(p);
    for _ in 0..3 {
        t.x.set(t.x.w.part_pos, p, [0.0, 0.0, was[2] + 0.5]);
        t.sways_on(id, FRAME);
        t.x.set(t.x.w.part_pos, p, was);
        for _ in 0..12 {
            t.sways_on(id, FRAME);
            assert!(t.air.cloths.part(p).unwrap().held, "three eighths of a second are not enough");
        }
    }
}

/// A shape that the joints drew further out than the engine's way goes is handed over as it is, and what is too much of it fades.
#[test]
fn what_is_too_much_of_a_shape_fades() {
    let mut t = Town::new(4, 16);
    let mut n = strip(3);
    n.hang.as_mut().unwrap().0 = 0.02;
    let id = t.hang([0.0; 3], vec![n]);
    let p = t.x.part(id, 1);
    t.x.set(t.x.w.part_parent, p, t.x.part(id, 0) as i32);
    t.air.wind.base = [0.0, 2.0, 0.0];
    for _ in 0..40 {
        t.sways_on(id, FRAME);
    }
    let (bones, rest, was) = (t.bones(p), strip(3).places, t.x.w.part_pos(p));
    let drew: Vec<V3> = rest.iter().enumerate().map(|(v, at)| crate::alloy::db::skins::placed(*at, &bones[v / 2])).collect();
    assert!(drew[5][1] - rest[5][1] > 0.1, "it blows out: {:?}", drew[5]);
    t.air.wind.base = [0.0; 3];
    t.x.set(t.x.w.part_pos, p, [0.0, 0.0, was[2] + 0.5]);
    t.sways_on(id, 0.001);
    let h = t.air.cloths.part(p).unwrap();
    let (s, fade) = (h.stock.as_ref().unwrap(), h.fade.as_ref().unwrap());
    for v in 0..rest.len() {
        let (now, past) = (super::facts::places(&s.now)[v], super::facts::places(&fade.past)[v]);
        assert!((0..3).all(|k| (now[k] - rest[v][k]).abs() <= 0.02 + 1e-6), "vertex {v} is at {now:?}");
        assert!((0..3).all(|k| (now[k] + past[k] - drew[v][k]).abs() < 0.005), "vertex {v} jumps");
    }
}

/// The engine's way sends nothing that did not move.
#[test]
fn what_hangs_still_is_not_sent() {
    let mut t = Town::new(4, 16);
    let id = t.hang([0.0; 3], vec![strip(3)]);
    (t.view().auto, t.view().breeze) = (0, 0.0);
    t.sways_on(id, FRAME);
    t.air.hears();
    for _ in 0..if cfg!(miri) { 60 } else { 600 } {
        t.sways_on(id, FRAME);
    }
    let did = t.view().produced;
    t.sways_on(id, FRAME);
    assert_eq!(t.view().produced, did);
}
