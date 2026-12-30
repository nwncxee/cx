//! What is said, marked and counted along the way, and the shortcuts that must not be taken.

use super::tests::*;

const WHOLE: u8 = 0;
const WIND: u32 = 1 << 2;

fn worn(parts: usize) -> (Stage, u32, u32) {
    let mut s = Stage::new(16, 64);
    let (man, hat) = (s.make([1.0, 0.0, 0.0], parts, false), s.make([0.0; 3], 1, false));
    s.rides(hat, man, 1, 0);
    s.settle();
    s.taken();
    (s, man, hat)
}

#[test]
fn whoever_is_asked_for_brings_its_carrier_and_nobody_twice() {
    let (mut s, man, hat) = worn(2);
    assert_eq!((s.row(man).carried, s.row(hat).carried), (1, 0));
    let (n, gen_) = (s.x.head.total, s.row(hat).tree_gen);
    s.goes(man, [2.0, 0.0, 0.0]);
    let all = s.one(hat, WHOLE);
    let said: Vec<(i32, i32)> = all.iter().map(|e| (e.what, e.obj)).collect();
    let i = index(hat) as i32;
    assert!(said.contains(&(event::MOVED, i)) && said.contains(&(event::SKIN, i)));
    assert_eq!((s.x.head.total, s.row(hat).tree_gen), (n + 2, gen_ + 1));
    // once where it stands, the next look finds the part as it was
    let still = s.x.head.unchanged;
    s.moved(man, XFORM);
    s.settle();
    assert_eq!((s.x.head.unchanged > still, s.x.head.total), (true, n + 3));
}

#[test]
fn what_a_tree_is_made_of_counts_for_its_root() {
    let (mut s, man, hat) = worn(2);
    let (a, b) = (s.row(man).tree_gen, s.row(hat).tree_gen);
    s.set(s.w.obj_run_root, index(hat), man);
    s.goes(man, [2.0, 0.0, 0.0]);
    s.settle();
    assert_eq!((s.row(man).tree_gen, s.row(hat).tree_gen), (a + 2, b));
}

#[test]
fn from_one_hand_to_the_other() {
    let (mut s, man, hat) = worn(3);
    // both parts are as they were, and nothing but the row says that it is another
    s.set(s.w.obj_attach_part, index(hat), s.part(man, 2) as i32);
    s.moved(man, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 0.0, 2.0]));
    s.set(s.w.obj_attach_mode, index(hat), 1);
    s.set(s.w.text_offset, index(hat), [0.0, 4.0, 0.0]);
    s.moved(man, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 4.0, 2.0]));
    s.set(s.w.text_offset, index(hat), [0.0, 5.0, 0.0]);
    s.moved(man, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 5.0, 2.0]), "the offset is another, which nothing else says");
    // that manner of attachment alone has it
    s.set(s.w.obj_attach_mode, index(hat), 0);
    s.moved(man, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 0.0, 2.0]));
    // or the behaviour it was said for
    s.set(s.w.text_behaviour, index(hat), 9);
    s.behaves(index(hat), 9);
    s.moved(man, XFORM);
    s.settle();
    assert!(near(s.at(hat), [1.0, 5.0, 2.0]));
}

#[test]
fn everything_again() {
    let (mut s, man, hat) = worn(2);
    s.x.head.pose_gen += 1;
    s.one(man, WHOLE);
    let now = s.x.head.pose_gen;
    assert_eq!((s.row(man).composed_at, s.row(hat).composed_at), (now, now));
    // a size nobody made a mark for is seen by whoever looks
    s.set(s.w.obj_scale, index(man), 3.0);
    s.one(man, WHOLE);
    assert!(near(s.at(hat), [1.0, 0.0, 3.0]));
    // what is owed is owed once
    s.goes(man, [2.0, 0.0, 0.0]);
    s.one(man, how::ALONE);
    s.one(man, WHOLE);
    assert_eq!(s.row(man).flags & flag::CHILDREN_DUE, 0);
}

/// The carrier has a behaviour, and where that puts it is seen only by asking.
#[test]
fn a_carrier_that_is_put_somewhere_is_asked_about() {
    let mut s = Stage::new(16, 64);
    let (panel, label, gem) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false));
    s.behaviours.insert(7, (s.part(panel, 1) as i32, [0.0; 3]));
    s.behaves(index(label), 7);
    s.rides(gem, label, 1, 0);
    s.settle();
    assert_eq!(s.row(panel).carried, 1);
    s.goes(panel, [3.0, 0.0, 0.0]);
    s.one(gem, WHOLE);
    assert!(near(s.at(gem), [3.0, 0.0, 2.0]));
}

#[test]
fn a_piece_of_a_piece_and_one_that_is_only_referred_to() {
    let mut s = Stage::new(16, 64);
    let (man, head, face, ring) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 2, false), s.make([5.0; 3], 1, false));
    s.rides(head, man, 1, 0);
    s.rides(face, head, 1, 0);
    s.set(s.w.obj_attach_to, index(ring), man);
    s.set(s.w.obj_attach_part, index(ring), s.part(face, 1) as i32);
    let lost = |s: &mut Stage| {
        s.moved(ring, XFORM);
        let all = s.settle();
        all.iter().any(|e| (e.what, e.obj) == (event::LOST, index(ring) as i32))
    };
    assert!(lost(&mut s), "they are worn, and no pieces of the man");
    s.set(s.w.obj_seam_flags, index(face), PIECE);
    assert!(lost(&mut s));
    s.set(s.w.obj_seam_flags, index(head), PIECE);
    assert!(!lost(&mut s) && near(s.at(ring), [1.0, 0.0, 3.0]));

    // a piece a part of the man refers to is as large as all above it look
    s.x.row(index(man)).expect("a row").vis_scale = 2.0;
    s.x.head.scales += 1;
    s.moved(head, XFORM);
    s.settle();
    assert_eq!(scale_of(&s.w.obj_world(index(head))), 1.0);
    s.set(s.w.part_ref_obj, s.part(man, 1), head);
    s.moved(head, XFORM);
    s.settle();
    assert_eq!(scale_of(&s.w.obj_world(index(head))), 2.0);
}

/// More wait and more are carried in one call than one chain may be long.
#[test]
fn many_short_chains_are_no_long_one() {
    const N: usize = super::MAX_CHAIN as usize + 6;
    let mut s = Stage::new(2 * N + 2, 2 * N + 2);
    for k in 0..N {
        // the rider first: it has its carrier composed
        let (hat, man) = (s.make([0.0; 3], 0, false), s.make([k as f32, 0.0, 0.0], 2, false));
        s.rides(hat, man, 1, 0);
    }
    let all = s.settle();
    assert_eq!((all.iter().filter(|e| e.what == event::DEEP).count(), s.x.head.deep_kids), (0, 0));
    s.x.head.pose_gen += 1;
    (s.x.head.objects_to, s.x.head.unsettled) = (0, 1);
    s.settle();
    assert_eq!((s.x.head.too_deep, s.x.head.deep_kids), (0, 0));
}

#[test]
fn a_chain_may_be_as_long_as_it_may_be() {
    const MOST: usize = super::MAX_CHAIN as usize + 1;
    for (n, fits) in [(MOST, true), (MOST + 1, false)] {
        let mut s = Stage::new(n + 2, 2 * n + 2);
        let of: Vec<u32> = (0..n).map(|k| s.make([k as f32, 0.0, 0.0], 2, false)).collect();
        for k in 0..n - 1 {
            s.rides(of[k], of[k + 1], 1, 0);
        }
        s.one(of[0], WHOLE);
        assert_eq!(s.x.head.too_deep == 0, fits, "{n} up");
        s.settle();
        s.x.head.deep_kids = 0;
        s.goes(of[n - 1], [0.0; 3]);
        s.one(of[n - 1], WHOLE);
        assert_eq!(s.x.head.deep_kids == 0, fits, "{n} down");
    }
}

#[test]
fn whoever_stirs_the_air_is_said_to() {
    let mut s = Stage::new(16, 16);
    let (cart, man, tail) = (s.make([1.0, 0.0, 0.0], 1, false), s.make([0.0; 3], 1, false), s.make([2.0, 0.0, 0.0], 1, false));
    s.set(s.w.obj_seam_flags, index(man), WIND);
    s.rides(man, cart, 0, 0);
    let stirs = |s: &mut Stage, x: f32, id: u32| {
        s.goes(cart, [x, 0.0, 0.0]);
        s.one(id, WHOLE).iter().filter(|e| e.obj == index(id) as i32).fold((None, false), |(m, a), e| match e.what {
            event::MOVED => (Some(e.value != 0.0), a),
            event::ACTIVE => (m, true),
            _ => (m, a),
        })
    };
    assert_eq!(stirs(&mut s, 2.0, man), (Some(false), true), "where it is drawn is where the air last heard of it");
    assert_eq!(stirs(&mut s, 3.0, man), (Some(true), true));
    s.set(s.w.obj_seam_prev, index(man), s.at(man));
    assert_eq!(stirs(&mut s, 4.0, man), (Some(false), true));
    s.set(s.w.obj_seam_flags, index(man), 0);
    assert_eq!(stirs(&mut s, 5.0, man), (Some(false), false));
    // a creature that nobody carries and that is no part of another's tree, for the mist
    s.settle();
    s.set(s.w.obj_flags, index(tail), CREATURE);
    let walks = |s: &mut Stage| {
        s.moved(tail, XFORM);
        s.settle().iter().any(|e| (e.what, e.obj) == (event::ACTIVE, index(tail) as i32))
    };
    assert!(walks(&mut s));
    s.set(s.w.kid_parent, index(tail), man);
    assert!(!walks(&mut s));
}

/// A box for the pointer is made anew for what is carried along, unless the marks or its own kind see to it.
#[test]
fn whose_box_is_another() {
    let (mut s, man, hat) = worn(2);
    let boxes = |s: &mut Stage, x: f32| {
        s.goes(man, [x, 0.0, 0.0]);
        s.settle().iter().filter(|e| e.what == event::CARRIED).count()
    };
    assert_eq!(boxes(&mut s, 1.1), 0, "it cannot be pointed at");
    s.set(s.w.hit_radius, index(hat), 1.0);
    assert_eq!(boxes(&mut s, 1.12), 1);
    s.set(s.w.hit_class, index(hat), 1);
    assert_eq!(boxes(&mut s, 1.13), 0, "an effect");
    s.set(s.w.hit_class, index(hat), 0);
    s.w.mark_object(index(hat), TREE);
    assert_eq!(boxes(&mut s, 1.14), 0, "marked");
    s.taken();
    let n = s.x.head.total;
    s.moved(man, XFORM);
    assert_eq!((s.settle().iter().filter(|e| e.what == event::CARRIED).count(), s.x.head.total), (0, n + 1), "it did not move");
}

/// What lies there for the area and has two parts, of which one is turned.
#[test]
fn only_the_part_that_moved_is_drawn_anew() {
    let mut s = Stage::new(16, 64);
    let door = s.make([1.0, 0.0, 0.0], 2, false);
    s.set(s.w.obj_flags, index(door), STATIC);
    s.settle();
    s.taken();
    let p = s.part(door, 1);
    s.set(s.w.part_pos, p, [0.0, 0.0, 2.0]);
    s.moved(door, XFORM);
    s.settle();
    assert_eq!((s.w.parts().dirty_at(p - 1), s.w.parts().dirty_at(p) != 0), (0, true));
}

/// As long a list as the last one, and none of it seen yet.
#[test]
fn a_list_that_was_taken_begins_anew() {
    let mut s = Stage::new(16, 64);
    let of = [s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false)];
    s.settle();
    for id in of {
        s.taken();
        s.goes(id, [4.0, 0.0, 0.0]);
        s.pending();
        assert_eq!(s.at(id), [4.0, 0.0, 0.0]);
    }
    for id in of {
        s.taken();
        let p = s.part(id, 0);
        s.set(s.w.part_pos, p, [0.0, 0.0, 9.0]);
        s.w.mark_part(p, ANIM);
        s.pending();
        assert_eq!(place_of(&s.w.part_world(p)), [4.0, 0.0, 9.0]);
    }
}

/// Parts marked twice stand in the list once: the frame's end looks at all of it.
#[test]
fn a_part_that_is_posed_twice_is_where_it_was_posed_last() {
    let mut s = Stage::new(16, 64);
    let id = s.make([0.0; 3], 2, false);
    s.settle();
    s.taken();
    let (a, b) = (s.part(id, 0), s.part(id, 1));
    for z in [2.0, 3.0, 4.0] {
        s.set(s.w.part_pos, a, [0.0, 0.0, z]);
        s.w.mark_part(a, ANIM);
        s.pending();
        s.w.mark_part(b, ANIM);
        s.pending();
    }
    s.settle();
    assert_eq!(place_of(&s.w.part_world(a)), [0.0, 0.0, 4.0]);
}

#[test]
fn the_interfaces_scale_is_heard_once() {
    // whichever of them has the first row there is
    for icon_first in [false, true] {
        let mut s = Stage::new(16, 64);
        let first = s.make([4.0, 4.0, 0.0], 2, false);
        let second = s.make([4.0, 4.0, 0.0], 2, false);
        let (panel, icon) = if icon_first { (second, first) } else { (first, second) };
        assert_eq!(index(first), 1);
        s.rides(icon, panel, 1, 4);
        s.settle();
        s.taken();
        s.interface = 2.0;
        let all = s.settle();
        assert!(near(s.at(icon), [2.0, 2.0, 1.0]) && s.w.objects().dirty_at(index(icon)) != 0);
        assert!(all.iter().any(|e| (e.what, e.obj) == (event::MOVED, index(icon) as i32)));
        assert!(s.x.settled(&s.w.clone(), 2.0));
    }
}

/// Whoever rode somebody larger is of his own size once that one is gone, and not when something moves him next.
#[test]
fn nobody_has_the_size_of_one_that_is_gone() {
    let mut s = Stage::new(16, 64);
    let (ogre, label, small) = (s.make([4.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false));
    s.x.rows[index(ogre)].vis_scale = 3.0;
    s.rides(label, ogre, 1, 0);
    s.rides(small, label, 0, 0);
    s.settle();
    s.taken();
    let size = |s: &Stage, id| scale_of(&s.w.obj_world(index(id)));
    let at = s.at(label);
    assert_eq!([label, small].map(|id| size(&s, id)), [3.0; 2]);
    s.drop(ogre);
    s.settle();
    assert_eq!([label, small].map(|id| size(&s, id)), [1.0; 2]);
    assert_eq!(s.at(label), at, "it stays where it was");
    s.x.audit_all(&s.w.clone());
    assert_eq!((0..).map_while(|k| s.x.audited(k)).map(|a| a.1).sum::<i32>(), 0);
    // who was of his own size all along is not looked at again
    s.taken();
    s.drop(label);
    assert_eq!(s.w.objects().dirty_at(index(small)), 0);
}

/// Every row there is, had by one that was all that a row can be, and handed on.
#[test]
fn a_new_object_is_nothing_that_the_last_of_its_row_was() {
    let mut s = Stage::new(6, 24);
    for _ in 0..2 {
        let (man, hat, gem, last) = (s.make([1.0, 0.0, 0.0], 2, false), s.make([0.0; 3], 2, false), s.make([0.0; 3], 1, false), s.make([0.0; 3], 1, false));
        s.settle();
        for id in [man, hat, gem, last] {
            let i = index(id);
            let r = s.row(id);
            assert_eq!((r.marks, r.carried, r.vis_scale, r.snap_to, r.kid_head, r.kid_next, r.kid_of), (0, 0, 1.0, 0, 0, 0, 0));
            assert_eq!((s.w.obj_lod_shown(i), s.x.levels[i].levels, scale_of(&s.w.obj_world(i))), (0, 0, 1.0));
        }
        s.rides(hat, man, 1, 0);
        s.rides(gem, hat, 1, 0);
        s.rides(last, man, 1, 0);
        s.visual.insert(hat, ([0.0; 3], 2.0, true));
        for id in [man, hat, gem] {
            let r = s.x.row(index(id)).expect("a row");
            r.vis_scale = 3.0;
            s.x.set_levels(index(id), 3);
            s.set(s.w.obj_lod_shown, index(id), 2);
        }
        s.x.row(index(hat)).expect("a row").marks |= mark::ADJUSTED;
        s.settle();
        s.goes(man, [2.0, 0.0, 0.0]);
        s.settle();
        for id in [man, hat, gem, last] {
            s.set(s.w.obj_attach_to, index(id), 0);
            s.drop(id);
        }
        s.taken();
    }
    assert_eq!(s.x.head.lod_n, 0);
}

/// The same rows of parts are another tree's: the rider is put on again, though every number of the part is as it was.
#[test]
fn a_tree_that_is_built_anew_in_the_same_rows() {
    let (mut s, man, hat) = worn(2);
    let r = s.w.parts_of(index(man));
    s.x.new_tree(index(man), r.clone());
    let still = s.x.head.unchanged;
    s.moved(man, XFORM);
    s.settle();
    assert_eq!(s.x.head.unchanged, still);
    s.x.new_tree(index(hat), 0..0);
    s.moved(man, XFORM);
    s.settle();
    assert_eq!(s.x.head.unchanged, still);
}

/// A turn and the same said with every sign the other way is no turn at all.
#[test]
fn the_same_turn_said_the_other_way() {
    let mut s = Stage::new(16, 16);
    let (cart, crate_) = (s.make([1.0, 0.0, 0.0], 1, false), s.make([0.0; 3], 1, false));
    s.rides(crate_, cart, 0, 0);
    s.settle();
    s.taken();
    let i = index(crate_);
    assert!(!s.x.drifted(i, s.w.obj_pos(i), s.w.obj_rot(i).map(|c| -c)));
    assert!(s.x.drifted(i, s.w.obj_pos(i), QUARTER));
}
