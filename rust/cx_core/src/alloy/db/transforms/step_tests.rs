use super::tests::*;

const WHOLE: u8 = 0;

fn said(all: &[Event], what: i32) -> Vec<i32> {
    all.iter().filter(|e| e.what == what).map(|e| e.obj).collect()
}

#[test]
fn a_row_is_two_lines_of_the_cache() {
    assert_eq!((size_of::<super::Row>(), align_of::<super::Row>()), (128, 64));
    assert_eq!(core::mem::offset_of!(super::Row, parts_at), 64, "all that says whether anything is to be done lies in the first");
}

#[test]
fn what_is_carried_goes_along_and_is_said_to_the_game() {
    let mut s = Stage::new(16, 64);
    let (man, sword, gem) = (s.make([1.0, 2.0, 0.0], 3, true), s.make([9.0; 3], 2, false), s.make([9.0; 3], 1, false));
    s.rides(sword, man, 2, 0);
    s.rides(gem, sword, 1, 3);
    s.settle();
    assert!(near(s.at(sword), [1.0, 2.0, 2.0]) && near(s.at(gem), [1.0, 2.0, 3.0]));
    assert_eq!((s.carries(man), s.carries(sword)), (vec![index(sword)], vec![index(gem)]));
    let (q, g) = (s.w.obj_rot(index(sword)), s.w.obj_rot(index(gem)));
    assert!(abs(q[2]) > 0.7 && g == UNTURNED, "the sword is turned as the hand is, the gem keeps its own turn");

    s.taken();
    s.goes(man, [5.0, 2.0, 0.0]);
    s.pending();
    assert!(near(s.at(gem), [5.0, 2.0, 3.0]));
    let shell = s.w.obj_facade(index(sword)) as *const u8;
    // SAFETY: where the shell of the stage has them.
    let (pos, rot) = unsafe { (shell.add(8).cast::<V3>().read_unaligned(), shell.add(20).cast::<Quat>().read_unaligned()) };
    assert!(near(pos, [5.0, 2.0, 2.0]));
    assert_eq!([rot[1], rot[2], rot[3], rot[0]], q, "w first");
    let r = *s.x.head;
    assert_eq!((r.by_cause[usize::from(cause::CHILD)] > 0, r.placed > 0), (true, true));

    s.leaves(sword);
    s.settle();
    s.goes(man, [0.0; 3]);
    s.settle();
    assert!(near(s.at(gem), [5.0, 2.0, 3.0]), "what lies there lies there");
}

#[test]
fn nothing_is_done_for_what_did_not_move() {
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], 3, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 2, 0);
    s.settle();
    let n = s.x.head.total;
    for _ in 0..3 {
        s.taken();
        s.pending();
        s.settle();
        s.one(man, WHOLE);
        s.one(hat, WHOLE);
        s.one(hat, how::IF_STALE);
    }
    assert_eq!(s.x.head.total, n);
    assert!(s.x.settled(&s.w.clone(), 1.0));
    // a part that is posed without its object being marked is found by its own mark, once
    let p = s.part(man, 1);
    s.set(s.w.part_pos, p, [0.0, 0.0, 4.0]);
    s.w.mark_part(p, ANIM);
    assert!(!s.x.settled(&s.w.clone(), 1.0));
    s.settle();
    assert!(near(s.at(hat), [1.0, 0.0, 5.0]));
    assert_eq!(s.x.head.total, n + 2);
    s.settle();
    assert_eq!(s.x.head.total, n + 2);
}

/// An object that moves twice stands in the list once, behind what was gone through: the frame's end goes over the whole of it.
#[test]
fn what_moves_twice_is_where_it_went_last() {
    let mut s = Stage::new(16, 16);
    let a = s.make([1.0, 0.0, 0.0], 1, false);
    s.pending();
    s.goes(a, [2.0, 0.0, 0.0]);
    s.pending();
    assert!(near(s.at(a), [1.0, 0.0, 0.0]), "behind the end of the list");
    s.settle();
    assert!(near(s.at(a), [2.0, 0.0, 0.0]));
    s.goes(a, [3.0, 0.0, 0.0]);
    let what = s.x.pending(&s.w.clone(), 1.0, Some(a));
    s.heard(what);
    assert!(near(s.at(a), [3.0, 0.0, 0.0]), "who is named is composed in any case");
    assert!(near(s.w.obj_sphere(index(a))[..3].try_into().expect("three"), [3.0, 0.0, 0.0]));
}

#[test]
fn a_ring_ends_and_is_said() {
    let mut s = Stage::new(16, 64);
    let of: Vec<u32> = (0..3).map(|k| s.make([k as f32, 0.0, 0.0], 2, false)).collect();
    for k in 0..3 {
        s.rides(of[k], of[(k + 1) % 3], 1, 0);
    }
    let all = s.settle();
    assert!(!said(&all, event::RING).is_empty() && said(&all, event::DEEP).is_empty());
    assert_eq!(s.x.head.rings, said(&all, event::RING).len() as i64);
    for &id in &of {
        assert!(s.at(id).iter().all(|c| c.is_finite()));
        assert_eq!(s.row(id).marks & mark::WAITS, 0);
        s.one(id, WHOLE);
    }
    // on itself
    s.rides(of[0], of[0], 1, 0);
    let all = s.one(of[0], WHOLE);
    assert_eq!(said(&all, event::RING), [index(of[0]) as i32]);
    // and out of it again
    s.leaves(of[0]);
    s.goes(of[0], [7.0, 0.0, 0.0]);
    s.settle();
    assert!(near(s.at(of[0]), [7.0, 0.0, 0.0]) && near(s.at(of[2]), [7.0, 0.0, 1.0]) && near(s.at(of[1]), [7.0, 0.0, 2.0]));
}

/// The first of a chain that is longer than one may be asks for all the others.
#[test]
fn a_chain_that_is_too_long_is_said_and_one_that_is_not_is_placed() {
    const N: usize = super::MAX_CHAIN as usize + 8;
    let mut s = Stage::new(N + 2, 2 * N + 2);
    let of: Vec<u32> = (0..N).map(|k| s.make([k as f32, 0.0, 0.0], 2, false)).collect();
    for k in 0..N - 1 {
        s.rides(of[k], of[k + 1], 1, 0);
    }
    let all = s.one(of[0], WHOLE);
    assert_eq!((said(&all, event::DEEP).len(), s.x.head.too_deep), (1, 1));
    let short = super::MAX_CHAIN as usize;
    let all = s.one(of[N - short], WHOLE);
    assert!(said(&all, event::DEEP).is_empty());
    assert!(near(s.at(of[N - short]), [(N - 1) as f32, 0.0, (short - 1) as f32]));
}

/// However many pieces there are in a ring: whoever is in it is found, and who only rides on it is not.
#[test]
fn a_ring_of_any_length_is_gone_round() {
    const N: usize = super::MAX_CHAIN as usize + 8;
    let mut s = Stage::new(N + 8, 2 * N + 16);
    let (man, rider) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false));
    let of: Vec<u32> = (0..N).map(|_| s.make([0.0; 3], 2, false)).collect();
    for n in [1, 2, 3, 7, N] {
        for k in 0..n {
            s.rides(of[k], of[(k + 1) % n], 1, 0);
        }
        s.rides(rider, of[0], 1, 0);
        for &id in &of[..n] {
            assert!(Xforms::hangs_on(&s.w, of[0], index(id), man), "{n}");
        }
        assert!(!Xforms::hangs_on(&s.w, of[0], index(rider), man) && !Xforms::hangs_on(&s.w, rider, index(man), man));
        // and opened
        s.rides(of[n - 1], man, 1, 0);
        assert!(Xforms::hangs_on(&s.w, of[0], index(of[n - 1]), man) && !Xforms::hangs_on(&s.w, of[0], index(rider), man));
    }
}

#[test]
fn the_engine_is_asked_for_what_it_alone_knows() {
    let mut s = Stage::new(16, 64);
    let (panel, label, other) = (s.make([1.0, 1.0, 0.0], 2, false), s.make([0.0; 3], 1, false), s.make([4.0; 3], 1, false));
    let on = s.part(panel, 1) as i32;
    s.behaviours.extend([(11, (on, [0.5, 0.0, 0.0])), (12, (NO_PART, [0.0; 3])), (14, (9999, [0.0; 3]))]);
    s.behaves(index(label), 11);
    s.behaves(index(other), 13);
    s.settle();
    assert!(near(s.at(label), [1.5, 1.0, 1.0]));
    assert_eq!((s.x.head.by_behaviour, s.x.head.foreign), (1, 1));
    assert_eq!((s.carries(panel), s.row(panel).carried), (vec![index(label)], 1));
    s.goes(panel, [2.0, 1.0, 0.0]);
    s.settle();
    assert!(near(s.at(label), [2.5, 1.0, 1.0]));
    s.behaves(index(other), 14);
    s.one(other, WHOLE);
    s.behaves(index(other), 12);
    s.one(other, WHOLE);
    assert_eq!((s.x.head.no_part, s.at(other)), (1, [4.0; 3]));

    // a behaviour that has run puts it where it is itself, and nobody asks
    s.asked.clear();
    s.behaviours.remove(&12);
    s.behaves(index(other), 0);
    s.x.row(index(label)).expect("a row").marks |= mark::PLACING;
    s.goes(label, [8.0; 3]);
    s.settle();
    assert_eq!((s.at(label), s.asked.contains(&ask::BEHAVIOUR)), ([8.0; 3], false));

    // the interface's scale: everybody on it follows, and whoever asks in between hears it
    s.interface = 2.0;
    s.rides(other, panel, 1, 4);
    s.one(other, WHOLE);
    assert!(near(s.at(other), [1.0, 0.5, 1.0]) && s.asked.contains(&ask::INTERFACE));
    s.settle();
    s.interface = 4.0;
    assert!(!s.x.settled(&s.w.clone(), 4.0));
    s.settle();
    assert!(near(s.at(other), [0.5, 0.25, 1.0]));
}

#[test]
fn a_visual_transform_moves_its_object_and_grows_what_that_carries() {
    let mut s = Stage::new(16, 64);
    let (man, hat, flame) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.rides(flame, hat, 0, 0);
    s.set(s.w.obj_seam_flags, index(hat), PIECE);
    s.settle();
    s.visual.insert(man, ([0.0, 3.0, 0.0], 2.0, true));
    s.x.row(index(man)).expect("a row").marks |= mark::ADJUSTED;
    s.moved(man, XFORM);
    let all = s.settle();
    assert!(near(s.at(man), [1.0, 3.0, 0.0]) && near(s.at(hat), [1.0, 3.0, 2.0]));
    assert_eq!(scale_of(&s.w.obj_world(index(man))), 2.0);
    assert_eq!(scale_of(&s.w.obj_world(index(hat))), 2.0, "a piece of the tree is as large as the part it is on");
    assert_eq!(scale_of(&s.w.obj_world(index(flame))), 2.0, "and everybody else as large as all above it look");
    assert!(s.row(man).marks & mark::TRAVELS != 0 && said(&all, event::ACTIVE).contains(&(index(man) as i32)));
    s.visual.insert(man, ([0.0; 3], 0.0, false));
    s.moved(man, XFORM);
    let all = s.settle();
    assert_eq!((said(&all, event::VANISHED), s.row(man).marks & mark::TRAVELS), (vec![index(hat) as i32], 0));
    // its own scale, which the script says
    s.x.row(index(man)).expect("a row").marks &= !mark::ADJUSTED;
    s.x.row(index(man)).expect("a row").vis_scale = 3.0;
    s.x.head.scales += 1;
    s.moved(man, XFORM);
    s.settle();
    assert_eq!(scale_of(&s.w.obj_world(index(flame))), 3.0);
}

/// Something went wrong in C# between a question and its answer.
#[test]
fn a_call_that_is_given_up_leaves_nothing_behind() {
    let mut s = Stage::new(16, 64);
    let (panel, label, on) = (s.make([1.0, 1.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.behaviours.insert(11, (s.part(panel, 1) as i32, [0.0; 3]));
    s.rides(on, label, 1, 0);
    s.behaves(index(label), 11);
    assert_eq!(s.x.one(&s.w.clone(), index(on), cause::OTHER, WHOLE), ask::BEHAVIOUR);
    assert!(s.row(on).marks & mark::WAITS != 0);
    s.one(on, WHOLE);
    assert!(near(s.at(on), [1.0, 1.0, 2.0]) && s.x.head.rings == 0 && s.row(on).marks & mark::WAITS == 0);
    // an answer nobody asked for
    assert_eq!(s.x.answered(&s.w.clone()), ask::NOTHING);
}

#[test]
fn what_is_owed_to_the_carried_is_paid_once() {
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.settle();
    s.goes(man, [2.0, 0.0, 0.0]);
    s.one(man, how::ALONE);
    assert!(near(s.at(man), [2.0, 0.0, 0.0]) && near(s.at(hat), [1.0, 0.0, 1.0]));
    assert!(s.row(man).flags & flag::CHILDREN_DUE != 0);
    s.one(man, how::CARRIED);
    assert!(near(s.at(hat), [2.0, 0.0, 1.0]) && s.row(man).flags & flag::CHILDREN_DUE == 0);
    // or by whoever composes it next
    s.goes(man, [3.0, 0.0, 0.0]);
    s.one(man, how::ALONE);
    s.one(man, WHOLE);
    assert!(near(s.at(hat), [3.0, 0.0, 1.0]));
}

/// Of a thing of the area only the parts that moved are drawn anew, and one that is carried is told of only when it went some way.
#[test]
fn what_is_marked_is_what_moved_far_enough() {
    let mut s = Stage::new(16, 64);
    let (cart, crate_, stone) = (s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false));
    s.set(s.w.obj_flags, index(stone), STATIC);
    s.rides(crate_, cart, 1, 0);
    s.rides(stone, cart, 1, 0);
    s.settle();
    s.taken();
    let slides = |s: &mut Stage, x: f32| {
        s.taken();
        s.goes(cart, [x, 0.0, 0.0]);
        s.settle();
        (s.w.objects().dirty_at(index(crate_)) != 0, s.w.objects().dirty_at(index(stone)) != 0, s.w.parts().dirty_at(s.part(stone, 0)) != 0)
    };
    assert_eq!(slides(&mut s, 0.1), (false, true, true));
    assert_eq!(slides(&mut s, 0.19), (false, true, true));
    assert_eq!(slides(&mut s, 0.203), (true, true, true), "counted from where it was last told of");
    assert_eq!(slides(&mut s, 0.3), (false, true, true));
    assert_eq!(slides(&mut s, 0.3), (false, false, false));
    s.taken();
    let turn = |half: f32| [0.0, 0.0, half.sin(), half.cos()];
    s.set(s.w.obj_rot, index(cart), turn(0.12));
    s.w.mark_object(index(cart), XFORM);
    s.settle();
    assert_eq!(s.w.objects().dirty_at(index(crate_)), 0, "some fourteen degrees");
    s.set(s.w.obj_rot, index(cart), turn(0.14));
    s.w.mark_object(index(cart), XFORM);
    s.settle();
    assert!(s.w.objects().dirty_at(index(crate_)) != 0, "sixteen");
}

#[test]
fn a_row_that_is_handed_on_knows_nothing_of_who_had_it() {
    let mut s = Stage::new(16, 64);
    let (man, hat, gem) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.rides(gem, hat, 1, 0);
    s.x.set_levels(index(hat), 3);
    s.settle();
    let was = index(hat);
    s.drop(hat);
    assert_eq!((s.carries(man), s.row(gem).kid_of, s.x.head.lod_n), (vec![], 0, 0));
    let new = s.make([6.0, 6.0, 6.0], 2, false);
    // SAFETY: only that the row was handed on, or the test says nothing.
    let mut spins = 0;
    let mut last = new;
    while index(last) != was && spins < 8 {
        last = s.make([6.0, 6.0, 6.0], 0, false);
        spins += 1;
    }
    s.goes(man, [3.0, 0.0, 0.0]);
    s.settle();
    assert_eq!((s.at(last), s.carries(last)), ([6.0; 3], vec![]));
    assert!(near(s.at(gem), [1.0, 0.0, 2.0]), "what it carried stays where it was");
    // the part the gem was on may be somebody else's now
    assert_eq!(s.row(gem).kid_of, 0);
}

/// The part is another's, whose row the game took while the rider still named it.
#[test]
fn a_part_of_another_tree_places_nobody_and_is_said() {
    let mut s = Stage::new(16, 64);
    let (man, ogre, hat, label) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([9.0, 0.0, 0.0], 2, false), s.make([5.0; 3], 1, false), s.make([5.0; 3], 0, false));
    s.set(s.w.obj_kind, index(label), 2);
    for id in [hat, label] {
        s.set(s.w.obj_attach_to, index(id), man);
        s.set(s.w.obj_attach_part, index(id), s.part(ogre, 1) as i32);
    }
    let all = s.settle();
    assert_eq!((said(&all, event::LOST), said(&all, event::ROOTED)), (vec![index(hat) as i32], vec![index(label) as i32]));
    assert_eq!(s.at(hat), [5.0; 3]);
    assert!(near(s.at(label), [1.0, 0.0, 0.0]), "a label rides the root instead");
    // unless the ogre is a piece of the man
    s.rides(ogre, man, 1, 0);
    s.set(s.w.obj_seam_flags, index(ogre), PIECE);
    s.moved(hat, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 0.0, 2.0]) && s.carries(ogre).contains(&index(hat)));
}

#[test]
fn a_label_is_beside_its_part_for_as_long_as_that_is_said() {
    let mut s = Stage::new(16, 64);
    let (panel, label) = (s.make([1.0, 0.0, 0.0], 2, true), s.make([0.0; 3], 0, false));
    s.set(s.w.text_offset, index(label), [2.0, 0.0, 0.0]);
    s.rides(label, panel, 1, 1);
    s.settle();
    assert!(near(s.at(label), [1.0, 2.0, 1.0]), "turned as the part is");
    // in any other manner of attachment as long as the behaviour is there that it was said for
    s.rides(label, panel, 1, 0);
    s.set(s.w.text_behaviour, index(label), 77);
    s.behaves(index(label), 77);
    s.goes(panel, [2.0, 0.0, 0.0]);
    s.settle();
    assert!(near(s.at(label), [2.0, 2.0, 1.0]));
    s.behaves(index(label), 78);
    s.goes(panel, [3.0, 0.0, 0.0]);
    s.settle();
    assert!(near(s.at(label), [3.0, 0.0, 1.0]) && s.w.text_behaviour(index(label)) == 0, "that behaviour is not there any more");
}

/// None of it is a place, and none of it may stop the frame or go on for ever.
#[test]
fn numbers_that_are_none_stop_nothing() {
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], 3, true), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 2, 0);
    // nor is it what the audit looks for
    let sound = |s: &mut Stage, x: f32| {
        s.x.audit_all(&s.w.clone());
        for k in 0.. {
            let Some((what, n)) = s.x.audited(k) else { break };
            assert_eq!(n, 0, "{what} with {x}");
        }
    };
    for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 0.0, -1.0] {
        s.goes(man, [x, 0.0, 0.0]);
        s.settle();
        sound(&mut s, x);
        s.set(s.w.obj_scale, index(man), x);
        s.goes(man, [1.0, 0.0, 0.0]);
        s.settle();
        s.settle();
        sound(&mut s, x);
        s.set(s.w.obj_rot, index(man), [x, x, 0.0, 1.0]);
        s.w.mark_object(index(man), XFORM);
        s.x.rows[index(man)].vis_scale = x;
        s.x.head.scales += 1;
        s.settle();
        sound(&mut s, x);
        s.x.rows[index(man)].vis_scale = 1.0;
        s.x.head.scales += 1;
        s.set(s.w.obj_scale, index(man), 1.0);
        s.set(s.w.obj_rot, index(man), UNTURNED);
    }
    s.goes(man, [1.0, 0.0, 0.0]);
    s.goes(hat, [0.0; 3]);
    s.settle();
    assert!(near(s.at(hat), [1.0, 0.0, 2.0]));
    // rows that nobody has, and no object at all
    assert!(s.one(0, WHOLE).is_empty() && s.x.one(&s.w.clone(), usize::MAX, 0, WHOLE) == ask::NOTHING);
    s.set(s.w.obj_attach_part, index(hat), i32::MAX);
    s.set(s.w.obj_part_first, index(man), -7);
    s.set(s.w.obj_part_count, index(man), i32::MAX);
    s.moved(man, XFORM);
    s.moved(hat, XFORM);
    s.settle();
    s.set(s.w.obj_part_count, index(man), 0);
}

#[test]
fn a_tree_that_is_another_places_its_riders_again() {
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], 3, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 2, 0);
    s.settle();
    let r = s.w.parts_of(index(man));
    s.x.new_tree(index(man), r.clone());
    s.set(s.w.part_pos, r.start + 1, [0.0, 5.0, 0.0]);
    s.moved(man, XFORM | TREE);
    s.settle();
    assert!(near(s.at(hat), [1.0, 5.0, 1.0]));
    s.x.new_tree(index(man), 60..usize::MAX);
    s.x.new_tree(index(man), 5..2);
}

#[test]
fn whoever_walks_or_stirs_the_air_is_stepped_when_it_moves() {
    let mut s = Stage::new(16, 16);
    let (man, crate_) = (s.make([1.0, 0.0, 0.0], 1, false), s.make([2.0, 0.0, 0.0], 1, false));
    s.set(s.w.obj_flags, index(man), CREATURE);
    let all = s.settle();
    assert_eq!(said(&all, event::ACTIVE), [index(man) as i32]);
    assert_eq!(said(&all, event::SKIN), [index(man) as i32, index(crate_) as i32], "whoever moved owes its skin");
    s.set(s.w.hit_radius, index(crate_), 1.0);
    s.rides(crate_, man, 0, 0);
    s.settle();
    s.taken();
    s.goes(man, [1.05, 0.0, 0.0]);
    let all = s.settle();
    assert_eq!(said(&all, event::CARRIED), [index(crate_) as i32], "carried along, and in no list that says so");
}

/// A piece has the scale of the part it is on, and who rides on it that of everybody above: the one may change and the other not.
#[test]
fn what_a_piece_carries_grows_with_whoever_carries_the_piece() {
    let mut s = Stage::new(16, 64);
    let (man, head, helmet) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.rides(head, man, 1, 0);
    s.set(s.w.obj_seam_flags, index(head), PIECE);
    s.rides(helmet, head, 1, 0);
    s.settle();
    s.taken();
    let large = |s: &mut Stage, by: f32| {
        s.x.row(index(man)).expect("a row").vis_scale = by;
        s.x.head.scales += 1;
        s.moved(man, XFORM);
        s.settle();
        (scale_of(&s.w.obj_world(index(head))), scale_of(&s.w.obj_world(index(helmet))))
    };
    assert_eq!(large(&mut s, 2.0), (1.0, 2.0));
    assert_eq!(large(&mut s, 0.5), (1.0, 0.5));
    // and the man, thus scaled, puts it off again
    s.leaves(head);
    s.set(s.w.obj_seam_flags, index(head), 0);
    s.moved(head, XFORM);
    s.settle();
    assert_eq!(scale_of(&s.w.obj_world(index(helmet))), 1.0);
}

/// A piece whose carrier is gone still names the row of a part, that may be another's by then.
#[test]
fn a_piece_that_is_left_is_not_of_the_size_of_a_stranger() {
    let mut s = Stage::new(8, 16);
    let (man, head) = (s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.set(s.w.obj_seam_flags, index(head), PIECE);
    s.rides(head, man, 1, 0);
    s.settle();
    s.taken();
    s.drop(man);
    let ogre = s.make([5.0, 0.0, 0.0], 2, false);
    let part = s.part(ogre, 1);
    assert_eq!(s.w.obj_attach_part(index(head)), part as i32, "the row is the ogre's");
    s.set(s.w.part_scale, part, 3.0);
    s.settle();
    s.goes(head, [1.0, 0.0, 0.0]);
    s.settle();
    assert_eq!((scale_of(&s.w.obj_world(index(head))), s.at(head)), (1.0, [1.0, 0.0, 0.0]));
}

#[test]
fn what_the_audit_counts() {
    let mut s = Stage::new(16, 64);
    let (man, hat, gem) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 1, false), s.make([5.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.x.set_levels(index(man), 3);
    s.settle();
    let (w, p) = (s.w, s.part(gem, 0));
    let count = |s: &mut Stage| {
        s.x.audit_all(&w);
        (0..).map_while(|k| s.x.audited(k)).map(|a| a.1).collect::<Vec<i32>>()
    };
    assert_eq!(count(&mut s), [0; 8]);
    let (was, levels) = (s.row(hat), s.x.levels[index(man)]);
    let r = s.x.row(index(hat)).expect("a row");
    r.marks |= mark::WAITS;
    r.flags |= flag::CHILDREN_DUE;
    r.from_attach = 3.0;
    s.set(w.obj_pos, index(gem), [6.0; 3]);
    s.set(w.part_pos, p, [0.0, 0.0, 7.0]);
    s.x.levels[index(man)].at = 0;
    assert_eq!(count(&mut s), [0, 0, 1, 1, 1, 1, 1, 1]);
    *s.x.row(index(hat)).expect("a row") = super::Row { kid_of: index(gem) as i32, ..was };
    s.x.levels[index(man)] = levels;
    s.moved(gem, XFORM);
    s.settle();
    assert_eq!(count(&mut s), [0, 1, 0, 0, 0, 0, 0, 0]);
    *s.x.row(index(hat)).expect("a row") = was;
    // the man goes and nobody says so
    // SAFETY: nobody else has the tables.
    unsafe { (*w.objects).free(man, |_| false) };
    assert_eq!(count(&mut s)[..2], [1, 0]);

    // a share a frame, and what was found is said when all were gone through
    let mut frames = 0;
    s.x.audit_all(&w);
    s.x.audit.last = [0; 8];
    let walk = s.x.audit.walk;
    while s.x.audit.last[0] == 0 {
        s.settle();
        frames += 1;
    }
    assert_eq!((frames, s.x.audit.walk), (super::audit::FRAMES, walk + 1));

    // another part each walk; a size nobody said; one that stands among the levels of another
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], 3, false), s.make([0.0; 3], 1, false));
    s.x.set_levels(index(man), 3);
    s.x.set_levels(index(hat), 2);
    s.settle();
    s.x.audit.walk = 0;
    s.set(s.w.part_pos, s.part(man, 2), [0.0, 0.0, 7.0]);
    let w = s.w;
    assert_eq!([0; 4].map(|_| { s.x.audit_all(&w); s.x.audited(5).map(|a| a.1) }), [Some(0), Some(0), Some(1), Some(0)]);
    s.set(w.obj_scale, index(hat), 2.0);
    (s.x.lod_list[0], s.x.lod_list[1]) = (s.x.lod_list[1], s.x.lod_list[0]);
    s.x.audit_all(&w);
    assert_eq!([4, 7].map(|k| s.x.audited(k).map(|a| a.1)), [Some(1), Some(2)]);
}

/// Who stands as it was composed is not gone through again, and whatever is another wakes it.
#[test]
fn what_rests_and_what_does_not() {
    let mut s = Stage::new(16, 64);
    let (man, hat, head) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false));
    s.set(s.w.obj_seam_flags, index(head), PIECE);
    s.rides(hat, man, 1, 0);
    s.rides(head, man, 1, 0);
    assert!(!s.asked_about(man) && !s.x.rests(&s.w.clone(), usize::MAX));
    s.settle();
    s.taken();
    assert_eq!([man, hat, head].map(|id| s.asked_about(id)), [true, true, false], "of a piece it is not said");
    let (still, n) = (s.x.head.unchanged, s.x.head.total);
    s.w.mark_object(index(man), XFORM);
    s.w.mark_object(index(hat), XFORM);
    s.settle();
    assert_eq!((s.x.head.unchanged - still, s.x.head.total), (1, n), "the hat is counted, and nobody composed");

    s.set(s.w.obj_pos, index(man), [2.0, 0.0, 0.0]);
    assert_eq!([hat, man].map(|id| s.asked_about(id)), [false, true], "whoever asks for the hat has the man composed first");
    s.behaves(index(man), 7);
    assert!(!s.asked_about(man), "the game may place it");
    s.behaves(index(man), 0);
    assert!(s.asked_about(man));
    s.x.head.pose_gen += 1;
    assert!(!s.asked_about(hat) && !s.asked_about(head));
}

/// Whoever was composed alone is as it was composed, and still does not rest: whom it carries is owed a place.
#[test]
fn nobody_rests_whose_riders_are_owed_a_place() {
    let mut s = Stage::new(16, 64);
    let (man, hat, gem) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.rides(gem, hat, 1, 0);
    s.settle();
    assert_eq!([man, hat].map(|id| s.asked_about(id)), [true; 2]);
    s.goes(man, [5.0, 0.0, 0.0]);
    s.one(man, how::ALONE);
    assert!(near(s.at(man), [5.0, 0.0, 0.0]) && near(s.at(hat), [1.0, 0.0, 1.0]));
    assert!(!s.asked_about(man));
    assert!(near(s.at(hat), [5.0, 0.0, 1.0]) && near(s.at(gem), [5.0, 0.0, 2.0]));
    s.moved(hat, XFORM);
    s.set(s.w.part_pos, s.part(hat, 1), [0.0, 0.0, 3.0]);
    s.one(hat, how::ALONE);
    assert!(near(s.at(gem), [5.0, 0.0, 2.0]) && !s.asked_about(hat));
    assert!(near(s.at(gem), [5.0, 0.0, 4.0]));
}
