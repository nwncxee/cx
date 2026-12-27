extern crate std;

mod meshes;

use super::super::flags::*;
use super::super::tests::*;
use super::super::*;
use super::answers::{KEPT, PREPARED};
use super::{Charted, DISSOLVED_RING, route::flags as ask};
use crate::alloy::db::arena::shared::Seen;
use crate::alloy::db::order::tests::N;
use crate::alloy::db::record_table::STATIC_RING;
use crate::alloy::db::stage::Unseen;

impl Show {
    fn gate(&self, i: usize) -> &crate::alloy::db::seats::Gate {
        self.b.gate(i).expect("a slot")
    }
}

/// What stands still is kept, and only the rest is routed.
fn stands_still(area: u32) {
    let mut s = peopled();
    s.flags = area;
    let first = s.frame();
    assert_eq!((first.answer, first.built.moved), (keep::answers::NO, 0));
    let kept = s.settle();
    assert_eq!((kept.built.kept, kept.built.taken), (1, 0));
    assert!(kept.did.count < first.did.count, "{} of {}", kept.did.count, first.did.count);
    let again = s.frame();
    assert_eq!((again.answer, again.built.moved, again.built.kept), (KEPT, -1, 1), "every draw stands");
    // one that moves is drawn anew, and those that stand still are not
    let mover = s.seat(4);
    s.rows[mover].base_vertex = 99;
    let moved = s.frame();
    let at = moved.source.iter().position(|d| d.slot == mover as u32).unwrap();
    assert_eq!((moved.answer, moved.built.moved as usize), (KEPT, at));
    // and one more, so that the end is another
    s.sit(20, 0, 9.0);
    if area == AREA {
        assert_eq!(s.frame().answer, KEPT, "a mover is nobody's who stands");
    }
}

#[test]
fn what_stands_still_is_kept_for_the_area() {
    stands_still(AREA);
}

#[test]
fn what_stands_still_is_kept_for_a_view() {
    stands_still(0);
}

#[test]
fn a_pass_that_keeps_nothing_leaves_what_is_kept() {
    let mut s = peopled();
    s.settle();
    s.flags |= BARE;
    let bare = s.pass(false);
    assert_eq!((bare.answer, bare.built.kept, bare.built.moved), (0, 0, 0));
    s.flags &= !BARE;
    s.was = bare.source;
    let d = s.frame();
    assert_eq!((d.answer, d.built.moved), (KEPT, 0), "laid down anew, for another pass was drawn in between");
}

/// Everything that a pass is made of and no part says.
#[test]
#[cfg_attr(miri, ignore = "compares numbers in safe code, with a scene for each")]
fn every_key_by_itself_takes_down_anew() {
    type Turn = fn(&mut Show);
    let both: [(&str, Turn); 18] = [
        ("handles", |s| s.keys.handles += 1),
        ("world textures", |s| s.keys.world_textures += 1),
        ("scene", |s| s.keys.scene += 1),
        ("switches", |s| s.keys.switches ^= 4),
        ("epoch", |s| s.keys.epoch += 1),
        ("still", |s| s.keys.still += 1),
        ("falls", |s| s.keys.falls += 1),
        ("fluid", |s| s.keys.fluid += 1),
        ("order", |s| s.keys.order += 1),
        ("textures", |s| s.keys.textures += 1),
        ("charts", |s| s.keys.charts += 1),
        ("levels", |s| s.keys.levels += 1),
        ("ghost", |s| s.keys.ghost += 0.5),
        ("mirror", |s| s.keys.mirror += 0.5),
        ("the other kind", |s| s.flags ^= AREA),
        ("unsettled", |s| s.flags ^= UNSETTLED),
        ("charting", |s| s.flags ^= CHARTING),
        ("hung", |s| s.flags ^= HUNG),
    ];
    let area: [(&str, Turn); 2] = [("seats", |s| s.keys.area.seats += 1), ("order", |s| s.keys.area.order += 1)];
    let view: [(&str, Turn); 14] = [
        ("seats", |s| s.keys.view.seats += 1),
        ("tenancy", |s| s.keys.view.tenancy += 1),
        ("player", |s| s.keys.view.player += 1),
        ("scale", |s| s.keys.view.scale += 1.0),
        ("px1", |s| s.keys.view.px1 += 1.0),
        ("px2", |s| s.keys.view.px2 += 1.0),
        ("bias", |s| s.keys.view.bias += 1.0),
        ("char px1", |s| s.keys.view.char_px1 += 1.0),
        ("char px2", |s| s.keys.view.char_px2 += 1.0),
        ("switches", |s| s.keys.view.switches ^= 1),
        ("eye", |s| s.w.x += 0.001),
        ("planes", |s| s.w.x += 1.0),
        ("planes alone", |s| s.turned = 0.1),
        ("no number", |s| s.w.x = f32::NAN),
    ];
    let try_all = |kind: u32, turns: &[(&str, Turn)], stands: bool| {
        for (name, turn) in turns {
            let mut s = Show::new();
            for p in 1..8 {
                s.sit(p, (p % 3) as u8, 5.0 + p as f32);
            }
            s.flags = kind;
            s.settle();
            turn(&mut s);
            assert_eq!(s.pass(false).answer == KEPT, stands, "{name} of {kind}");
        }
    };
    try_all(AREA, &both, false);
    try_all(0, &both, false);
    try_all(AREA, &[("stale", |s| s.flags |= STALE)], false);
    try_all(AREA, &area, false);
    try_all(0, &area, true);
    try_all(0, &view, false);
    try_all(AREA, &view, true);
}

/// A scene of still parts that is kept; the pass after `turn` is answered, and who is out of what is kept then.
fn after(turn: impl FnOnce(&mut Show)) -> (Show, i32, Vec<usize>) {
    let mut s = Show::new();
    for p in 1..8 {
        s.sit(p, (p % 3) as u8, 5.0 + p as f32);
    }
    s.settle();
    turn(&mut s);
    let answer = s.frame().answer;
    let out = (1..8).filter(|&p| p % 4 != 0 && s.b.kept[0].mask[0] >> s.seat(p) & 1 == 0).collect();
    (s, answer, out)
}

#[test]
fn who_is_marked_is_kept_out_for_a_while_and_then_for_good() {
    let (mut s, answer, out) = after(|s| {
        let i = s.seat(3);
        s.rows[i].base_vertex = 77;
        s.mark(3);
    });
    assert_eq!((answer, out), (0, std::vec![3]), "the others are taken down anew without it");
    let i = s.seat(3);
    assert_eq!(s.settle().answer, KEPT);
    assert_eq!((s.gate(i).cooling().strikes, s.gate(i).cooling().until > s.w.frame && s.gate(i).cooling().until < i32::MAX), (1, true));
    s.w.frame = s.gate(i).cooling().until;
    s.keys.epoch += 1;
    s.settle();
    assert_eq!(s.b.kept[0].mask[0] >> i & 1, 1, "it stood still in the meantime");
    s.mark(3);
    assert_eq!(s.frame().answer, 0);
    assert_eq!((s.gate(i).cooling().strikes, s.gate(i).cooling().until), (2, i32::MAX));
    // the area is left, and nobody is kept out of the next
    s.area += 1;
    s.keys.epoch += 1;
    s.settle();
    assert_eq!((s.gate(i).cooling().until, s.b.kept[0].mask[0] >> i & 1), (0, 1));
}

#[test]
fn whatever_happens_to_a_part_or_its_object_is_seen() {
    type Turn = fn(&mut Show);
    let turns: [(&str, Turn); 9] = [
        ("marked object", |s| s.mark_object(3)),
        ("a mark long ago", |s| {
            s.mark(3);
            for _ in 0..=STATIC_RING {
                s.mark(21);
            }
        }),
        ("a mark of an object long ago", |s| {
            s.mark_object(3);
            for _ in 0..=STATIC_RING {
                s.mark_object(21);
            }
        }),
        ("shown", |s| {
            (s.w.shown[3], s.w.level[3]) = (1, 0);
            s.clocks.shown += 1;
        }),
        ("wet", |s| {
            s.w.wet[3] = 16;
            s.asks |= ask::ANY_WET;
            s.clocks.wet += 1;
        }),
        ("bobs", |s| {
            s.w.bobs[3] = 1;
            s.asks |= ask::ANY_BOBS;
            s.clocks.bobs += 1;
        }),
        ("unseen", |s| {
            s.w.unseen[3] = Unseen { amount: 0.5, on: 0 };
            s.flags |= UNSEEN;
        }),
        ("dissolves", |s| {
            s.w.dissolve[3] = 0.5;
            s.clocks.dissolve += 1;
            s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = 3;
        }),
        ("dissolves, long ago", |s| {
            s.w.dissolve[3] = 0.5;
            s.clocks.dissolve += DISSOLVED_RING as i32 + 1;
        }),
    ];
    for (name, turn) in each(&turns, 1) {
        let (s, answer, out) = after(turn);
        assert_eq!((answer, out), (0, std::vec![3]), "{name}");
        let good = name.starts_with("dissolves");
        assert_eq!(s.gate(s.seat(3)).cooling().until == i32::MAX, good, "{name}");
    }
    let stand: [(&str, Turn); 5] = [
        ("nothing", |_| {}),
        ("a mover", |s| s.mark(4)),
        ("a mover's object", |s| s.mark_object(4)),
        ("clocks alone", |s| {
            s.clocks.shown += 1;
            s.clocks.wet += 1;
            s.clocks.bobs += 1;
            s.asks |= ask::ANY_WET | ask::ANY_BOBS;
        }),
        ("a ring of nobody", |s| {
            s.clocks.dissolve += 3;
            for (k, part) in [(1, 31), (2, i32::MAX), (3, i32::MIN)] {
                s.ring[k] = part;
            }
        }),
    ];
    for (name, turn) in each(&stand, 4) {
        let (_, answer, out) = after(turn);
        assert_eq!((answer, out), (KEPT, std::vec![]), "{name}");
    }
}

#[test]
fn many_objects_marked_at_once_are_all_kept_out() {
    let (_, answer, out) = after(|s| {
        for o in [3, 21, 5, 4] {
            s.mark_object(o);
        }
    });
    assert_eq!((answer, out), (0, std::vec![3, 5]));
}

#[test]
fn who_is_kept_out_is_marked_for_nothing() {
    let (mut s, ..) = after(|s| s.mark(3));
    s.settle();
    s.mark(3);
    s.mark_object(3);
    assert_eq!(s.frame().answer, KEPT, "nothing that is kept is of it");
}

#[test]
fn only_a_part_that_begins_to_dissolve_or_ceases_to_is_drawn_otherwise() {
    let cross = |s: &mut Show, part: usize, to: f32| {
        s.w.dissolve[part] = to;
        s.clocks.dissolve += 1;
        s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = part as i32;
        s.frame().answer
    };
    let mut s = Show::new();
    for p in 1..8 {
        s.sit(p, 0, 5.0 + p as f32);
    }
    // in an area one that dissolves is not kept
    s.flags = 0;
    let i = s.seat(6);
    s.w.seated.at.feat[i][0] = 3.0;
    s.w.dissolve[3] = 0.5;
    s.settle();
    assert_eq!(cross(&mut s, 3, 0.25), KEPT, "it dissolves still");
    assert_eq!(cross(&mut s, 6, 0.25), KEPT, "a pair that is not cut");
    assert_ne!(cross(&mut s, 3, 1.0), KEPT);
    // all is taken down once more, and what dissolved then is not what does now
    s.b.forget();
    s.was.clear();
    s.settle();
    assert_ne!(cross(&mut s, 3, 0.5), KEPT);
}

#[test]
fn a_part_that_is_no_still_one_is_found_as_it_is_drawn() {
    let turns: [fn(&mut Row); 3] = [|r| r.moved = 1, |r| r.posed = 1, |r| r.dangly = 1];
    for turn in each(&turns, 0) {
        let mut s = peopled();
        let i = s.seat(1);
        turn(&mut s.rows[i]);
        s.frame();
        assert_eq!((s.b.kept[0].valid, s.gate(i).cooling().strikes), (false, 1));
        assert_eq!(s.settle().answer, KEPT);
    }
    let mut s = peopled();
    s.w.gate(s.seat(1)).tex_stale.store(1, Relaxed);
    s.frame();
    assert!(!s.b.kept[0].valid, "a texture of it retired");
}

#[test]
fn a_pass_with_a_texture_that_retired_is_not_kept() {
    let mut s = peopled();
    s.flags |= STALE;
    s.frame();
    assert!(!s.b.kept[0].valid, "one of somebody's did");
}

#[test]
fn a_view_stands_only_with_the_visible_set_it_was_taken_from() {
    let mut s = peopled();
    s.flags = 0;
    s.settle();
    assert_eq!(s.frame().answer, KEPT);
    s.w.route.forget();
    assert_eq!(s.frame().answer, PREPARED);
}

/// Two passes of a frame that are both kept take turns in the same lists.
#[test]
fn two_kept_passes_take_turns() {
    let mut s = peopled();
    s.settle();
    s.kept = 1;
    // the other draws less of it
    let i = s.seat(1);
    s.refused.push(i);
    s.settle();
    s.refused.clear();
    for k in [0, 1, 1, 0, 0] {
        s.kept = k;
        let d = s.pass(false);
        assert_eq!(d.answer, KEPT);
        s.sound(&d);
    }
}

#[test]
fn what_is_kept_moves_with_the_movers_before_it() {
    let mut s = Show::new();
    for (p, cls) in [(1, 0), (4, 0), (8, 0), (5, 1), (6, 1)] {
        s.sit(p, cls, 5.0 + p as f32);
        let i = s.seat(p);
        // a batch of its own
        s.rows[i].vao = p as i32;
    }
    assert_eq!(s.settle().slots().len(), 5);
    let mover = s.seat(8);
    for gone in [true, false, true, false] {
        s.refused.clear();
        if gone {
            s.refused.push(mover);
        }
        let d = s.frame();
        assert_eq!((d.answer, d.built.draws, d.built.batches), (KEPT, 5 - i32::from(gone), 5 - i32::from(gone)));
        assert!(d.built.moved >= 0);
    }
}

/// A draw behind the last pass's end is new, though it lies there from before.
#[test]
fn a_mover_that_comes_back_is_another_draw() {
    let mut s = peopled();
    s.settle();
    let last = s.frame().source.last().unwrap().slot as usize;
    s.refused.push(last);
    s.frame();
    s.refused.clear();
    let d = s.frame();
    assert!(d.answer == KEPT && d.built.moved >= 0 && d.built.moved < d.built.draws);
}

#[test]
fn a_part_without_bounds_says_nothing_of_how_far_apart_the_others_are() {
    let mut s = Show::new();
    for p in [1, 2, 3] {
        let i = s.sit(p, 0, p as f32);
        s.w.coverage[i] = 1;
    }
    let i = s.seat(3);
    s.w.sphere[i] = [900.0, 0.0, 0.0, NEVER_CULL];
    let d = s.pass(true);
    assert_eq!((d.built.spreads, d.built.spread, d.batch[0].coverage), (1, [1.0, 0.0, 0.0, 1.0], 0));
    s.settle();
}

#[test]
fn a_part_that_fades_is_counted_whether_it_is_kept_or_not() {
    let mut s = peopled();
    s.w.through[1] = 0.5;
    s.w.through[16] = 0.5;
    let d = s.settle();
    assert_eq!((d.built.fading, d.did.fading), (1, 1));
}

#[test]
fn a_part_that_goes_is_in_no_batch() {
    let mut s = peopled();
    s.settle();
    let i = s.seat(3);
    s.w.seated.go(3);
    s.mark(3);
    s.keys.area.seats += 1;
    // its slot is the next one's
    assert_eq!(s.sit(21, 0, 6.0), i);
    let d = s.frame();
    assert_eq!((d.answer, d.source.iter().find(|d| d.slot == i as u32).map(|d| d.base_vertex)), (0, Some(21)));
}

#[test]
fn who_has_no_textures_yet_is_kept_out_until_they_are_there() {
    let mut s = peopled();
    let i = s.seat(1);
    s.textures[i] = 0;
    let first = s.frame();
    assert_eq!((first.answer, first.built.taken, s.b.kept[0].valid), (0, 0, false));
    assert_eq!(s.settle().built.kept, 1);
    assert_eq!((s.b.kept[0].mask[0] >> i & 1, s.gate(i).cooling().strikes), (0, 0));
    s.textures[i] = 1;
    s.w.frame = s.gate(i).cooling().until;
    s.keys.textures += 1;
    s.settle();
    assert_eq!(s.b.kept[0].mask[0] >> i & 1, 1);
}

#[test]
fn what_is_kept_marks_its_meshes_and_draws_its_copies() {
    let mut s = Show::new();
    meshed(&mut s, 5, [60, 30, 12], [0, 0]);
    meshed(&mut s, 8, [63, 33, 15], [0, 0]);
    let i = s.sit(1, 0, 4.0);
    s.rows[i] = Row { range: 5, bakeable: 1, index_count: 60, index_at: 1000, mode: TRIANGLES, ..Row::default() };
    s.flags |= CHARTS | LEVELS;
    for b in [&mut s.b, &mut s.plain] {
        b.chart[5] = Chart { sig: 5, range: 8, known: 1 };
    }
    MARKED.with(|m| m.borrow_mut().clear());
    s.frame();
    assert_eq!(MARKED.with(|m| m.borrow().clone()), [5, 8]);
    let d = s.settle();
    assert_eq!((d.tasks, d.built.charted), (std::vec![Task { what: tasks::AGAIN, slot: 0, range: 0 }], 21));
    assert_eq!(s.b.charted(0, 0), [Charted { slot: i as i32, range: 5, count: 63 }]);
    assert!(s.b.charted(0, 9).is_empty() && s.b.charted(7, 0).is_empty());
}

#[test]
fn a_pass_that_asked_for_copies_is_let_go() {
    let mut s = peopled();
    s.settle();
    let was = s.b.desk.since;
    s.mark(1);
    s.frame();
    assert!(s.b.kept[0].valid);
    let builds = s.b.desk.builds;
    let since = s.b.desk.since;
    s.b.let_go();
    s.b.let_go();
    assert!(s.b.desk.since == was && since != was);
    assert_eq!((s.b.kept[0].valid, s.b.desk.builds), (false, builds - 1), "once");
    s.settle();
    s.b.forget();
    s.was.clear();
    assert_eq!(s.frame().answer, 0);
}

/// A slot that there is not ends nothing, and is no other's.
#[test]
fn nobody_is_kept_out_past_the_last_seat() {
    let mut s = peopled();
    s.settle();
    let slots = s.b.slots;
    assert!(s.b.gate(slots - 1).is_some() && s.b.gate(slots).is_none() && s.b.gate(usize::MAX).is_none());
    s.b.demote(slots, 7);
    s.b.demote_for_good(usize::MAX);
    s.b.desk.seats = slots + 3;
    s.b.let_in();
    assert!((0..slots).all(|i| s.gate(i).cooling().until == 0));
}

#[test]
fn everybody_is_let_in_again_to_the_last_seat() {
    let mut s = peopled();
    // the last seat of a still one that is kept
    let last = 17;
    let i = s.seat(last);
    assert!(i > N / 2);
    for change in [|s: &mut Show| s.area += 1, |s: &mut Show| s.b.forget()] {
        s.settle();
        s.mark(last);
        s.frame();
        assert!(s.gate(i).cooling().until > s.w.frame, "it is kept out");
        change(&mut s);
        s.keys.epoch += 1;
        s.frame();
        assert!((0..N).all(|i| s.gate(i).cooling().until == 0));
    }
}

#[test]
fn a_worker_that_hung_writes_what_it_will() {
    for &wild in each(&[i32::MIN, -1, N as i32, i32::MAX], 2) {
        for kept in [false, true] {
            let mut s = peopled();
            if kept {
                s.settle();
                s.keys.epoch += 1;
            }
            s.flags |= CHARTS | OFFERS | LEVELS;
            s.leaves = true;
            let d = s.pass_with(false, |s| {
                for k in 0..N {
                    s.verdict[k] ^= 1;
                    s.word[k] = u64::from(wild as u32) << 9;
                    s.row[k] = Row { slot: wild, range: wild, level: wild, index_count: wild, index_count1: wild, index_at: wild as isize, gain1: 200, bakeable: 1, lit: 1, base_only: k as u8 & 1, cls: k as u8, ..Row::default() };
                }
            });
            assert_eq!(d.built.draws, d.did.count);
            assert!(d.source.iter().all(|s| (s.slot as usize) < N && (s.batch as usize) < d.batch.len()));
        }
    }
}

#[test]
fn what_the_stage_left_out_is_not_drawn_and_not_kept() {
    let mut s = peopled();
    let i = s.seat(1);
    s.refused.push(i);
    let d = s.frame();
    assert!(!d.slots().contains(&(i as i32)));
    assert!(s.b.kept[0].valid && !s.b.kept[0].named, "it waits, and nobody has its name");
    s.refused.clear();
    let d = s.frame();
    assert!(d.answer == KEPT && d.slots().contains(&(i as i32)), "it is found by its place");
}

#[test]
fn a_table_that_is_full_is_drawn_whole() {
    let mut s = Show::new();
    for p in 1..N {
        s.sit(p, (p % 5) as u8, 5.0 + p as f32);
        let i = s.seat(p);
        // each a batch of its own
        s.rows[i].vao = p as i32;
    }
    let first = s.frame();
    assert_eq!((first.built.draws as usize, first.built.batches as usize), (N - 1, N - 1));
    let d = s.settle();
    assert_eq!((d.built.draws as usize, d.built.batches as usize), (N - 1, N - 1));
}

/// Parts come, go, move, fade and wait for textures, cameras turn, areas change; every frame is held against a pass that keeps nothing.
#[test]
fn a_long_session_draws_what_is_there() {
    let steps = if cfg!(miri) { 9 } else { 6000 };
    let mut s = peopled();
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut any = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    let (mut kept, mut stood) = (0, 0);
    for step in 0..steps {
        let p = 1 + any(N - 1);
        let here = s.w.seated.db.seat[p] >= 0;
        match any(24) {
            0 if here => {
                s.w.seated.go(p);
                s.mark(p);
                s.keys.area.seats += 1;
                s.keys.view.seats += 1;
            }
            0 | 1 if !here => {
                (s.w.fade[p], s.w.dissolve[p]) = (1.0, 1.0);
                let i = s.sit(p, any(5) as u8, 5.0 + any(40) as f32);
                (s.w.seated.at.two_sided[i], s.w.decal[i], s.textures[i]) = (0, 0, 1);
                s.w.seated.told();
                s.w.seated.still_moved();
                s.mark(p);
                s.keys.area.seats += 1;
                s.keys.view.seats += 1;
            }
            2 if here => {
                let i = s.seat(p);
                s.rows[i].base_vertex += 1;
                s.mark(p);
            }
            // one that stands still takes another seat for it
            3 if here && p % 4 == 0 => {
                s.w.stand(p, 5.0 + any(60) as f32);
                s.mark(p);
            }
            4 if here => {
                s.w.fade[p] = [1.0, 0.5, 0.0][any(3)];
                s.mark(p);
            }
            5 if here => {
                let i = s.seat(p);
                s.w.seated.at.two_sided[i] ^= 1;
                s.w.seated.told();
                s.w.seated.still_moved();
                s.mark(p);
            }
            6 => {
                s.w.dissolve[p] = if s.w.dissolve[p] < 1.0 { 1.0 } else { 0.25 };
                s.clocks.dissolve += 1;
                s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = p as i32;
            }
            7 if here => {
                let i = s.seat(p);
                s.textures[i] ^= 1;
                s.keys.textures += 1;
            }
            8 => s.w.x = any(3) as f32,
            9 => s.flags ^= AREA,
            10 if any(8) == 0 => s.area += 1,
            13 => s.kept ^= 1,
            11 if any(4) == 0 => s.b.let_go(),
            12 if here => {
                let i = s.seat(p);
                // only a mover's row is another without a mark
                if p % 4 == 0 {
                    s.rows[i].index_count += 3;
                }
            }
            _ => {}
        }
        let d = s.frame();
        kept += usize::from(d.answer == KEPT);
        stood += usize::from(d.built.moved < 0);
        assert!(d.built.draws as usize <= N, "step {step}");
    }
    assert!(cfg!(miri) || kept > steps / 8 && stood > 0, "{kept} kept and {stood} stood of {steps}");
    // everybody goes, and nobody is left behind
    for p in 1..N {
        if s.w.seated.db.seat[p] >= 0 {
            s.w.seated.go(p);
        }
    }
    s.keys.area.seats += 1;
    s.keys.view.seats += 1;
    for k in [0, 1] {
        s.kept = k;
        let d = s.frame();
        assert_eq!((d.built.draws, d.built.batches), (0, 0));
    }
    assert!(s.b.kept.iter().all(|k| !k.valid || k.watch.is_empty() && k.owner.is_empty() && k.mask[0] == 0));
}
