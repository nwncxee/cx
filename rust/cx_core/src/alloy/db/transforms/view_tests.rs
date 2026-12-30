use super::tests::*;

fn ahead() -> Looks {
    Looks { pos: [0.0; 3], fwd: [0.0, 1.0, 0.0], fovy: 45.0, aspect: 1.8, near: 0.1, far: 200.0, sun: [0.0; 3], longest: 0.0 }
}

#[test]
fn who_is_out_of_view_sits_the_step_out() {
    let mut s = Stage::new(16, 16);
    let (front, back) = (s.make([0.0, 20.0, 0.0], 1, false), s.make([0.0, -20.0, 0.0], 1, false));
    s.settle();
    let out = |s: &Stage, id: u32| s.x.out_of_view(&s.w, index(id));
    assert!(!out(&s, back), "nobody looks");
    s.x.gate.look(&ahead());
    assert_eq!((out(&s, front), out(&s, back)), (false, true));
    s.set(s.w.obj_run_root, index(back), front);
    assert!(!out(&s, back), "a weapon asks its body");
    s.set(s.w.obj_run_root, index(back), 0);
    s.x.rows[index(back)].flags |= flag::POSE_OWED;
    assert!(!out(&s, back), "nobody stays in the pose it was born in");
    s.x.rows[index(back)].flags = 0;
    s.x.rows[index(back)].model = model::EFFECT;
    assert!(!out(&s, back), "an effect plays on");
    s.x.rows[index(back)].model = model::SOME;
    s.set(s.w.scene_is_world, 1, 0);
    assert!(!out(&s, back), "a panel's is always stepped");
    s.set(s.w.scene_is_world, 1, 1);
    s.set(s.w.obj_sphere, index(back), [0.0, -20.0, 0.0, 0.0]);
    assert!(!out(&s, back), "nor is one of which it is not known how large it is");
}

#[test]
fn a_shadow_that_lands_in_view_counts() {
    let mut s = Stage::new(4, 4);
    let g = &mut s.x.gate;
    // 45 to the side at 50 ahead: some 8 out of a view that is 37 wide there
    let at = [45.0, 50.0, 0.0];
    g.look(&ahead());
    assert!(!g.reached(at, 1.5));
    g.look(&Looks { sun: [-0.96, 0.0, -0.29], longest: 60.0, ..ahead() });
    assert!(g.reached(at, 1.5));
    g.look(&Looks { sun: [-0.96, 0.0, 0.29], longest: 60.0, ..ahead() });
    assert!(!g.reached(at, 1.5) && g.longest == 0.0, "a sun below the ground");
    g.look(&ahead());
    let lamps = [([47.0, 50.0, 0.0], 15.0), ([120.0, 50.0, 0.0], 5.0)];
    g.light([0.0; 3], 0.0, lamps.into_iter());
    assert_eq!(g.lamps_n, 1, "only a lamp whose light reaches the view");
    assert!(g.reached(at, 1.5) && !g.reached([300.0, 50.0, 0.0], 1.5));
    // the ball's own size counts for whether the lamp's light reaches it
    assert!(!g.reached([62.5, 50.0, 0.0], 0.1) && g.reached([62.5, 50.0, 0.0], 9.0));
    g.light([0.0; 3], 30.0, lamps.into_iter());
    assert_eq!(g.lamps_n, 0, "too far from the focus");
    g.light([0.0; 3], 0.0, (0..200).map(|k| ([0.0, 10.0 + k as f32 * 0.1, 0.0], 5.0)));
    assert_eq!(g.lamps_n as usize, g.lamps.len(), "and no more than there is room for");
    g.look(&ahead());
    assert_eq!(g.lamps_n, 0);
}
