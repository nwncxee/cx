use super::tests::*;
use crate::alloy::db::anim::dangly_lod::lod_choose;

#[test]
fn the_level_of_a_distance() {
    let (near, far, k, h) = (10.0, 20.0, 1.0, 0.1);
    let up = (1.0 + h) * (1.0 + h);
    let choose = |d2: f32, shown: i32, band: f32| lod_choose(d2, near, far, shown, true, k, band, true);
    assert_eq!(choose(150.0, 0, 0.0), 1, "past the near edge (10 units, squared), level 0 rises one step");
    assert_eq!(choose(150.0, 1, 0.0), 1, "...and holds there");
    assert_eq!(choose(500.0, 1, 0.0), 2, "past the far edge, level 1 rises");
    assert_eq!(choose(500.0, 0, 0.0), 1, "...one level at a time, never two");
    assert_eq!(choose(150.0, 2, 0.0), 1, "inside the middle, level 2 falls one step");
    assert_eq!(choose(1.0, 1, 0.0), 0, "inside the near edge, level 1 falls");
    assert_eq!(choose(near * near * 1.02, 0, h), 0, "just past the near edge nothing changes: that is the pop");
    assert_eq!(choose(near * near * up * 1.01, 0, h), 1, "...and past the widened one it does");
    assert_eq!(choose(near * near * 0.98, 1, h), 1, "coming back, level 1 holds inside the band");
    assert_eq!(choose(near * near / up * 0.99, 1, h), 0, "...and drops past it");
    assert_eq!(lod_choose(500.0, near, far, 0, false, k, h, true), 0, "the player's switch leaves the level alone");
    assert_eq!(lod_choose(500.0, near, far, 0, true, k, h, false), 0, "an object with one level has no choice");
    assert_eq!(choose(-1.0, 0, h), 0, "a distance that was never measured");
    assert_eq!(lod_choose(500.0, near, far, 0, true, 0.0, h, true), 0, "a reach of nought");
    assert_eq!((lod_choose(99.0 * 99.0, near, far, 0, true, 10.0, 0.0, true), lod_choose(101.0 * 101.0, near, far, 0, true, 10.0, 0.0, true)), (0, 1), "the reach is multiplied in before it is squared");
}

#[test]
fn levels_are_chosen_for_whoever_has_some_when_the_eye_moves() {
    let mut s = Stage::new(16, 16);
    let of: Vec<u32> = (0..6).map(|k| s.make([0.0, k as f32 * 10.0, 0.0], 1, false)).collect();
    for (k, &id) in of.iter().enumerate() {
        s.x.set_levels(index(id), if k == 3 { 1 } else { 3 });
        (s.x.levels[index(id)].near, s.x.levels[index(id)].far) = (15.0, 35.0);
    }
    s.settle();
    s.taken();
    let choose = |s: &mut Stage, eye: V3| s.x.choose_levels(&s.w.clone(), 1, eye, true, 1.0, 0.0);
    let shown = |s: &Stage| of.iter().map(|&id| s.w.obj_lod_shown(index(id))).collect::<Vec<u8>>();
    choose(&mut s, [0.0; 3]);
    assert_eq!(shown(&s), [0, 0, 1, 0, 1, 1], "one step at most");
    assert_eq!((s.x.head.lod_swaps, s.x.head.lod_gen, s.w.objects().dirty_at(index(of[5]))), (3, 3, TREE));
    choose(&mut s, [0.0; 3]);
    assert_eq!(shown(&s), [0, 0, 1, 0, 2, 2]);
    let held = s.x.head.lod_settled;
    choose(&mut s, [0.0, 0.05, 0.0]);
    assert_eq!(s.x.head.lod_settled, held + 1, "nobody moved, and the eye hardly");
    choose(&mut s, [0.0, 0.2, 0.0]);
    assert_eq!(s.x.head.lod_settled, held + 1);
    // another scene's, and a switch that is off
    s.set(s.w.obj_scene, index(of[5]), 2);
    s.x.choose_levels(&s.w.clone(), 1, [0.0; 3], false, 1.0, 0.0);
    assert_eq!(shown(&s), [0, 0, 0, 0, 0, 2]);
    // whoever goes is off the list, and the last of it is in its place
    s.drop(of[1]);
    s.drop(of[5]);
    s.drop(of[0]);
    let mut left: Vec<i32> = (0..s.x.head.lod_n as usize).map(|k| s.x.lod_list[k]).collect();
    for (k, &i) in left.iter().enumerate() {
        assert_eq!(s.x.levels[i as usize].at, k as i32 + 1);
    }
    left.sort_unstable();
    assert_eq!(left, [index(of[2]) as i32, index(of[4]) as i32]);
}
