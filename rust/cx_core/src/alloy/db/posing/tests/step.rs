//! What one pose does to a small scene.

use super::*;

const UP: V3 = [0.0, 0.0, 4.0];

fn rises(kind: i32) -> Said {
    track(kind, 3, &[0.0, 1.0], &[0.0, 0.0, 0.0, 0.0, 0.0, 4.0])
}

/// A body of a hip, a chest and a hand, and an animation that lifts each.
fn body() -> (Stage, u32) {
    let mut s = Stage::new(8, 32);
    let m = s.chain(&[1, 2, 3]);
    s.anims.push(vec![node(1, -1, vec![rises(CTL_POSITION)]), node(2, 0, vec![rises(CTL_POSITION)]), node(3, 1, vec![rises(CTL_POSITION)])]);
    let id = s.make(m);
    s.settle();
    (s, id)
}

#[test]
fn a_model_is_asked_for_once() {
    let (mut s, id) = body();
    assert_eq!(s.pose(id, 0, 0.5, 1.0), [index(id) as i32]);
    assert_eq!(s.asked, [ask::FIT]);
    for k in 0..3 {
        assert_eq!(s.w.part_pos(s.part(id, k)), [0.0, 0.0, 2.0]);
        assert_eq!(s.marks(s.part(id, k)), dirty::ANIM);
    }
    assert_eq!((s.object_marks(id), s.w.flags(index(id))), (dirty::XFORM, flag::MOVED));
    let h = *s.p.head;
    assert_eq!((h.wrote, h.placed, h.posed, h.controllers), (1, 1, 3, 3));
    assert_eq!(s.pose(id, 0, 1.0, 0.5), [index(id) as i32]);
    assert_eq!(s.w.part_pos(s.part(id, 2)), [0.0, 0.0, 3.0], "half of what it was and half of what it is to be");
    let other = s.make(1);
    s.pose(other, 0, 0.5, 1.0);
    assert_eq!(s.asked, [ask::FIT], "another of the same model fits alike");
    s.settle();
    assert!(s.pose(other, 0, 0.5, 1.0).is_empty(), "nothing is another than it was");
    assert_eq!((s.p.head.wrote, s.marks(s.part(other, 0)), s.object_marks(other)), (0, 0, 0));
}

#[test]
fn an_animation_of_somebody_else_moves_nobody() {
    let (mut s, id) = body();
    s.anims.push(vec![node(77, -1, vec![rises(CTL_POSITION)])]);
    assert!(s.pose(id, 1, 0.5, 1.0).is_empty() && s.pose(id, 1, 0.5, 1.0).is_empty());
    assert_eq!((s.p.head.unbound, s.asked.as_slice()), (2, &[ask::FIT][..]));
    let nobody = s.make(1);
    s.set(s.w.obj_model, index(nobody), 0);
    assert!(s.pose(nobody, 0, 0.5, 1.0).is_empty());
    assert_eq!(s.p.head.unbound, 2, "who has no model is not counted");
}

#[test]
fn a_thing_of_the_area_is_not_marked_part_by_part() {
    let (mut s, id) = body();
    s.set(s.w.obj_flags, index(id), STATIC);
    assert_eq!(s.pose(id, 0, 0.5, 1.0), [index(id) as i32]);
    assert_eq!((s.marks(s.part(id, 1)), s.w.part_pos(s.part(id, 1))), (0, [0.0, 0.0, 2.0]));
}

#[test]
fn parts_that_were_drawn_into_others_or_are_of_another_model_stay() {
    let (mut s, id) = body();
    let [a, b, c] = [0, 1, 2].map(|k| s.part(id, k));
    s.set(s.w.part_merged, a, 1);
    s.set(s.w.part_model, b, 9);
    s.set(s.w.part_node, c, 1000);
    assert!(s.pose(id, 0, 0.5, 1.0).is_empty());
    s.set(s.w.part_node, c, -1);
    assert!(s.pose(id, 0, 0.5, 1.0).is_empty());
    assert_eq!([a, b, c].map(|p| s.w.part_pos(p)), [[0.0; 3]; 3]);
}

/// The model shown from afar has parts of its own in the same object, posed by the same animation.
#[test]
fn who_is_seen_from_afar_is_posed_there_too() {
    let (mut s, id) = body();
    let far = s.chain(&[2]);
    s.set(s.w.part_model, s.part(id, 2), far);
    s.set(s.w.part_node, s.part(id, 2), 0);
    s.pose_as(0, Request { obj: index(id) as i32, far, t: 0.25, scale: 2.0, w: 1.0, ..Request::default() });
    assert_eq!(s.asked, [ask::FIT, ask::FIT]);
    assert_eq!([0, 1, 2].map(|k| s.w.part_pos(s.part(id, k))[2]), [2.0, 2.0, 2.0]);
}

/// A head takes what the animation has under the neck, by the name of its own root, and one on the root takes all.
#[test]
fn a_piece_takes_what_is_below_its_node() {
    let mut s = Stage::new(8, 32);
    let (man, head, cloak) = (s.chain(&[1, 2, 3]), s.chain(&[4, 5]), s.chain(&[2, 9]));
    let up = |by: f32| vec![track(CTL_POSITION, 3, &[0.0], &[0.0, 0.0, by])];
    // a jaw below the head and one elsewhere, which is not this head's
    s.anims.push(vec![node(1, -1, up(1.0)), node(5, 0, up(9.0)), node(2, 0, up(2.0)), node(4, 2, up(4.0)), node(5, 3, up(5.0))]);
    let (id, h, c, lost) = (s.make(man), s.make(head), s.make(cloak), s.make(head));
    s.wear(id, 1, h);
    s.wear(id, 0, c);
    s.wear(id, 2, lost);
    s.settle();
    let moved = s.pose(id, 0, 0.0, 1.0);
    assert_eq!(moved, [id, c, h].map(|i| index(i) as i32), "the newest piece first, and nothing drives the hand");
    assert_eq!([0, 1].map(|k| s.w.part_pos(s.part(h, k))[2]), [4.0, 5.0]);
    assert_eq!([0, 1].map(|k| s.w.part_pos(s.part(c, k))[2]), [2.0, 0.0]);
    assert_eq!((s.w.part_pos(s.part(lost, 0)), s.p.head.pieces), ([0.0; 3], 2));
    assert_eq!((s.object_marks(h), s.w.flags(index(h))), (dirty::XFORM | dirty::ANIM, flag::MOVED));
    let asked = s.asked.len();
    s.set(s.w.part_pos, s.part(id, 0), [0.0; 3]);
    s.pose(id, 0, 0.0, 1.0);
    assert_eq!(s.asked.len(), asked, "how a piece fits is known by its node");
    // nothing of the wearer is another, so nobody goes to the pieces, except when it still owes them a pose
    s.set(s.w.part_pos, s.part(h, 0), [0.0; 3]);
    assert!(s.pose(id, 0, 0.0, 1.0).is_empty());
    s.w.flag(index(id), flag::POSE_OWED);
    assert_eq!(s.pose(id, 0, 0.0, 1.0), [index(h) as i32]);
    assert_eq!((s.p.head.wrote, s.p.head.placed), (1, 0), "of where the wearer is itself nothing did");
}

#[test]
fn a_mesh_that_changes_its_shape_is_asked_for_by_part() {
    let (mut s, id) = body();
    s.anims[0][1].morphs = true;
    s.anims[0][1].tracks.clear();
    s.morphed = true;
    s.pose(id, 0, 0.0, 1.0);
    assert_eq!(s.asked, [ask::FIT, ask::MORPH]);
    assert_eq!((s.p.head.question.part, s.p.head.question.node, s.p.head.wrote, s.p.head.placed), (s.part(id, 1) as i32, 1, 1, 0));
    s.morphed = false;
    s.pose(id, 0, 0.0, 1.0);
    assert_eq!((s.asked.len(), s.p.head.wrote), (3, 0));
    s.pose(id, 0, 0.5, 0.0);
    assert_eq!((s.asked.len(), s.w.part_pos(s.part(id, 2))), (3, [0.0; 3]), "nothing of it counts");
}

#[test]
fn a_lamp_begins_at_what_its_model_says() {
    let mut s = Stage::new(4, 16);
    let rest = Rest { colour: [1.0, 0.5, 0.0], radius: 10.0, mul: 2.0, ..NO_REST };
    let m = s.model(vec![(node(1, -1, vec![]), PART_KIND_LIGHT, rest)]);
    let fades = track(CTL_LIGHT_RADIUS, 1, &[0.0, 1.0], &[0.0, 20.0]);
    s.anims.push(vec![node(1, -1, vec![track(CTL_LIGHT_COLOR, 3, &[0.0], &[0.0, 0.5, 1.0]), fades, track(CTL_LIGHT_MUL, 1, &[0.0], &[2.0]), track(CTL_SELF_ILLUM, 1, &[0.0], &[7.0])])]);
    let id = s.make(m);
    let p = s.part(id, 0);
    s.pose(id, 0, 0.0, 0.5);
    assert_eq!((s.w.part_lit_colour(p), s.w.part_lit_radius(p), s.w.part_lit_mul(p)), ([0.5; 3], 5.0, 2.0));
    assert_eq!((s.w.part_lit_anim(p), s.marks(p), s.p.head.placed), (lit::COLOUR | lit::RADIUS | lit::MUL | lit::KEYED, dirty::MATERIAL, 0));
    assert_eq!(s.p.head.unlit, 1, "how far it stands off is nobody's");
    s.pose(id, 0, 1.0, 0.5);
    assert_eq!((s.w.part_lit_colour(p), s.w.part_lit_radius(p)), ([0.25, 0.5, 0.75], 12.5), "and goes on from what it had");
    (s.p.head.lit, s.p.head.wrote) = (0, 0);
    s.settle();
    s.pose(id, 0, 1.0, 0.0);
    assert_eq!((s.marks(p), s.p.head.lit, s.p.head.wrote), (0, 0, 0));
}

#[test]
fn smoke_begins_at_what_its_model_says() {
    const RATE: i32 = CTL_LIGHT_RADIUS;
    let mut s = Stage::new(4, 16);
    let m = s.model(vec![(node(1, -1, vec![]), 99, Rest { block: [[8.0, 0.0, 0.0, 0.0]; CHANNELS], ..NO_REST })]);
    s.anims.push(vec![node(1, -1, vec![track(RATE, 1, &[0.0], &[4.0]), track(RATE, 2, &[0.0], &[4.0, 4.0])])]);
    let id = s.make(m);
    s.pose_as(0, Request { obj: index(id) as i32, w: 0.5, ..Request::default() });
    assert_eq!((s.p.head.untaken, s.marks(s.part(id, 0))), (2, 0), "nobody is there to be driven");
    s.pose(id, 0, 0.0, 0.5);
    // SAFETY: nobody else has the table.
    let block = unsafe { *(*s.w.emitters).block_of(s.part(id, 0)).expect("a block") };
    assert!(block.iter().any(|c| c[0] == 6.0) && block.iter().any(|c| c[0] == 8.0), "{block:?}");
    assert_eq!((s.marks(s.part(id, 0)), s.p.head.wrote), (dirty::MATERIAL, 0));
}

#[test]
fn a_mesh_fades_and_glows() {
    let mut s = Stage::new(4, 16);
    let m = s.chain(&[1]);
    s.anims.push(vec![node(1, -1, vec![track(CTL_ALPHA, 1, &[0.0], &[0.0]), track(CTL_SELF_ILLUM, 3, &[0.0], &UP), track(CTL_SCALE, 1, &[0.0], &[3.0])])]);
    let id = s.make(m);
    let p = s.part(id, 0);
    assert_eq!(s.pose(id, 0, 0.0, 0.5), [index(id) as i32]);
    assert_eq!((s.w.part_alpha(p), s.w.part_self_illum(p), s.w.part_scale(p)), (0.5, [0.0, 0.0, 2.0], 2.0));
    assert_eq!(s.marks(p), dirty::MATERIAL | dirty::ANIM);
}

#[test]
fn a_node_is_sampled_by_itself() {
    let (mut s, _) = body();
    let anim = s.state(0);
    let (mut pos, mut rot, mut scale) = ([9.0; 3], [9.0; 4], 9.0);
    let has = s.p.sample::<Std>(anim, 1, 0.5, 2.0, false, (&mut pos, &mut rot, &mut scale));
    assert_eq!((has, pos, rot, scale), (1, UP, [9.0; 4], 9.0));
    for (anim, node) in [(anim, -1), (anim, 3), (anim, i32::MAX), (0, 0), (anim + (1 << 20), 0), (u64::MAX, 0)] {
        assert_eq!(s.p.sample::<Std>(anim, node, 0.5, 2.0, false, (&mut pos, &mut rot, &mut scale)), 0);
    }
}

/// A worker that was left behind may have written anything into what is read here, and so may a mod into C#'s.
#[test]
fn rows_that_say_nonsense_are_read_as_nothing() {
    let (mut s, id) = body();
    let (i, head) = (index(id), s.chain(&[3]));
    let h = s.make(head);
    s.wear(id, 1, h);
    s.pose(id, 0, 0.5, 1.0);
    let odd = [-1, i32::MIN, i32::MAX, 31, 32, 33];
    for obj in odd {
        s.pose_as(0, Request { obj, t: 0.5, w: 1.0, ..Request::default() });
    }
    for x in odd {
        for y in odd {
            s.set(s.w.obj_part_first, i, x);
            s.set(s.w.obj_part_count, i, y);
            s.pose(id, 0, 0.5, 1.0);
        }
        s.set(s.w.obj_part_first, i, 0);
        s.set(s.w.obj_part_count, i, 3);
        s.set(s.w.obj_attach_part, index(h), x);
        s.set(s.w.piece_next, index(h), x as u32);
        s.set(s.w.part_node, s.part(id, 1), x);
        s.w.flag(i, flag::POSE_OWED);
        s.pose(id, 0, 0.25, 1.0);
        s.set(s.w.piece_head, i, x as u32);
        s.pose(id, 0, 0.25, 1.0);
        s.set(s.w.piece_head, i, h);
    }
    // an answer that is no fit, and one nobody asked for
    let w = s.w;
    assert_eq!(s.p.answered::<Std>(&w), ask::NOTHING);
    s.p.tracks.forget_all();
    s.p.head.request = Request { obj: i as i32, w: 1.0, ..Request::default() };
    assert_eq!(s.p.pose::<Std>(&w), ask::FIT);
    s.p.head.question.fit = u64::MAX;
    assert_eq!((s.p.answered::<Std>(&w), s.p.head.wrote), (ask::NOTHING, 0));
}

#[test]
fn an_animation_that_does_not_add_up_is_refused() {
    let (mut s, _) = body();
    let t = [stated(&s.anims[0][0].tracks[0])];
    let node = |tracks| NodeIn { tracks, ..NodeIn::default() };
    // SAFETY: what is said is there.
    unsafe {
        for nodes in [vec![], vec![node(0)], vec![node(2)], vec![node(i32::MAX), node(i32::MAX), node(3)], vec![node(-1)]] {
            assert_eq!(s.p.tracks.state(&nodes, &t, &[]), 0);
        }
        assert_ne!(s.p.tracks.state(&[node(-5), node(1)], &t, &[]), 0);
        // shapes that are fewer than it says, or more
        let shape = ShapeIn { at: core::ptr::null(), n: 9, pad: 0 };
        let shaped = NodeIn { tracks: 1, morphs: 1, places: 1, uv: 1, period: 1.0 };
        assert_eq!(s.p.tracks.state(&[shaped], &t, &[shape]), 0);
        assert_eq!(s.p.tracks.state(&[node(1)], &t, &[shape]), 0);
        assert_eq!(s.p.tracks.state(&[NodeIn { places: i32::MAX, ..shaped }], &t, &[shape; 2]), 0);
        assert_ne!(s.p.tracks.state(&[shaped], &t, &[shape; 2]), 0);
    }
    let anim = s.state(0);
    assert_eq!(s.p.tracks.fit(1, anim, -1, &[0, 1], 2, 3, &[]), 0, "of another animation");
    assert_eq!(s.p.tracks.fit(1, anim ^ 1 << 21, -1, &[0, 1, 2], 2, 3, &[]), 0, "of one that is gone");
}

/// A light whose keys are all the same shines as it did before anybody keyed it, whatever the time; one that turns into one that changes is
/// looked at again although it shines the same just then.
#[test]
fn a_lamp_that_does_not_change_is_not_keyed() {
    let mut s = Stage::new(4, 16);
    let m = s.model(vec![(node(1, -1, vec![]), PART_KIND_LIGHT, Rest { colour: UP, radius: 0.1, ..NO_REST })]);
    let (times, same) = ([0.0, 0.3, 0.9], [0.1, 0.1, 0.1]);
    let tracks = |radii: &[f32]| vec![node(1, -1, vec![track(CTL_LIGHT_COLOR, 3, &times, &UP.repeat(3)), track(CTL_LIGHT_RADIUS, 1, &times, radii)])];
    s.anims.extend([tracks(&same), tracks(&[0.1, 0.1, 5.0])]);
    let id = s.make(m);
    let p = s.part(id, 0);
    s.pose_as(0, Request { obj: index(id) as i32, t: 0.7, w: 1.0, curved: 1, ..Request::default() });
    assert_eq!((s.w.part_lit_anim(p), s.w.part_lit_colour(p), s.w.part_lit_radius(p)), (lit::COLOUR | lit::RADIUS, UP, 0.1));
    assert_eq!((s.marks(p), s.p.head.lit, s.p.head.wrote), (0, 0, 1), "it shines as it did");
    s.pose(id, 1, 0.0, 1.0);
    assert_eq!((s.w.part_lit_anim(p) & lit::KEYED, s.marks(p), s.p.head.lit), (lit::KEYED, dirty::MATERIAL, 1));
}

#[test]
fn a_mesh_that_only_fades_is_drawn_anew() {
    let mut s = Stage::new(4, 16);
    let m = s.chain(&[1]);
    s.anims.push(vec![node(1, -1, vec![track(CTL_ALPHA, 1, &[0.0], &[0.5])])]);
    let id = s.make(m);
    assert!(s.pose(id, 0, 0.0, 1.0).is_empty());
    assert_eq!((s.marks(s.part(id, 0)), s.p.head.wrote, s.p.head.placed), (dirty::MATERIAL, 1, 0));
}

/// What is played now stays, though it alone is more than the store is to have.
#[test]
fn an_animation_larger_than_the_store_plays() {
    let mut s = Stage::new(4, 16);
    let m = s.chain(&[1]);
    let n = ROOM / 8;
    let times: Vec<f32> = (0..n).map(|k| k as f32).collect();
    let values: Vec<f32> = times.iter().flat_map(|&t| [t, 0.0, 1.0]).collect();
    s.anims.push(vec![node(1, -1, vec![track(CTL_POSITION, 3, &times, &values)])]);
    let id = s.make(m);
    for t in [1.0, 2.0, 3.0] {
        s.pose(id, 0, t, 1.0);
        assert_eq!(s.w.part_pos(s.part(id, 0)), [t, 0.0, 1.0]);
    }
    assert_eq!(s.asked, [ask::FIT], "and is stated once");
}
