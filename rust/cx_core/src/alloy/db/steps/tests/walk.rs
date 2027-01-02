//! Who is stepped in a frame, in which order, and what C# is asked meanwhile.

use super::*;
use run_flag::{LOOP, NO_FADE_IN};
use crate::alloy::db::poses::{BONES, Palette};

fn events(t: &mut Town) -> Vec<(u32, i32)> {
    t.taken().into_iter().filter_map(|h| if let Heard::Event(id, _, which) = h { Some((id, which)) } else { None }).collect()
}

#[test]
fn whoever_has_nothing_to_do_is_stepped_no_more() {
    let mut t = Town::new(16, 64);
    let id = t.make([1.0, 0.0, 0.0], 2);
    t.frame(FRAME);
    assert!(t.s.active.is_empty() && t.s.rows[index(id)].active_at == 0);
    let a = t.anim(1.0, 0.0, &[]);
    t.play(id, a, LOOP | NO_FADE_IN);
    assert_eq!(t.s.active_at(0), Some(index(id)));
    t.frame(FRAME);
    assert_eq!((t.s.active_at(0), t.s.head.objects, t.s.head.world_steps), (Some(index(id)), 1, 1));
    t.stop(id);
    t.frame(FRAME);
    assert!(t.s.active_at(0).is_none());
    t.check();
}

/// It is composed off the list of marks, which needs no step.
#[test]
fn whoever_only_moves_is_composed_and_not_stepped() {
    let mut t = Town::new(16, 64);
    let id = t.make([1.0, 0.0, 0.0], 2);
    t.frame(FRAME);
    let n = t.s.head.objects;
    t.x.goes(id, [5.0, 0.0, 0.0]);
    t.frame(FRAME);
    assert_eq!((t.s.head.objects, t.x.at(id)), (n, [5.0, 0.0, 0.0]));
}

#[test]
fn everybody_is_stepped_once_a_walk_whoever_goes_or_comes_in_it() {
    let mut t = Town::new(32, 128);
    let a = t.anim(1.0, 0.0, &[0.25]);
    let all: Vec<u32> = (0..6).map(|k| t.make([k as f32, 0.0, 0.0], 2)).collect();
    all.iter().for_each(|&id| assert_eq!(t.play(id, a, LOOP | NO_FADE_IN), 1));
    t.taken();
    t.frame(0.5);
    let who: Vec<u32> = events(&mut t).into_iter().map(|e| e.0).collect();
    assert_eq!(who, all.iter().rev().copied().collect::<Vec<_>>(), "the last who came is the first");

    // the fourth destroys the second, which has not had its turn, and has the first step again, which it does not do twice
    t.frame(0.5);
    t.taken();
    t.acts.push((Heard::Event(all[3], a, EVENT_KEY), Act::Drop(all[1])));
    t.acts.push((Heard::Event(all[3], a, EVENT_KEY), Act::Play(all[4], a, LOOP | run_flag::NO_REUSE | NO_FADE_IN)));
    t.frame(0.5);
    let who: Vec<u32> = events(&mut t).into_iter().filter(|e| e.1 == EVENT_KEY).map(|e| e.0).collect();
    assert_eq!(who, [all[5], all[4], all[3], all[2], all[0]]);
    t.check();
}

#[test]
fn one_that_is_stepped_out_of_its_turn_is_not_stepped_again() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let id = t.make([0.0; 3], 2);
    t.play(id, a, LOOP | NO_FADE_IN);
    let world = index(t.world());
    t.s.begin_pass(Some(world));
    assert_eq!((t.step(id, 0.25), t.step(id, 0.25), t.s.head.skipped), (1, 1, 1));
    assert!((t.time(id, 0) - 0.25).abs() < 1e-3);
    t.frame(0.25);
    assert!((t.time(id, 0) - 0.5).abs() < 1e-3, "the next walk is another");
    assert_eq!(t.calls(|s, w| s.alone::<Std>(w, id, 0.25, 1.0)), 0);
    assert!((t.time(id, 0) - 0.75).abs() < 1e-3, "but whoever is asked for alone is always");
    let gone = t.make([0.0; 3], 2);
    t.drop(gone);
    assert_eq!((t.step(gone, 0.25), t.calls(|s, w| s.alone::<Std>(w, gone, 0.25, 1.0))), (0, 0));
    t.check();
}

/// Each scene has walks of its own: what one stepped the other steps too, and neither steps who is not in it.
#[test]
fn a_panel_steps_its_own() {
    let mut t = Town::new(16, 64);
    let (a, panel) = (t.anim(4.0, 0.0, &[]), t.panel());
    let (out, doll) = (t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    t.x.set(t.x.w.obj_scene, index(doll), panel);
    t.play(out, a, LOOP | NO_FADE_IN);
    t.play(doll, a, LOOP | NO_FADE_IN);
    t.heard.clear();
    let by = Input { scene: panel, dt: 0.25, ..t.input() };
    t.walk_as(by);
    assert_eq!(t.heard.pop(), Some(Heard::Lines(panel)), "what stands in no scene is asked for once the others were stepped");
    assert_eq!(t.x.x.head.interface, 1.0);
    assert!(t.time(out, 0) < 0.0 && t.time(doll, 0) > 0.2);
    assert_eq!((t.s.head.panel_walks, t.s.head.world_walks, t.s.head.world_steps), (1, 0, 0));
    assert_eq!(t.walk_as(Input { scene: 77, ..by }), 0);
    assert_eq!(t.s.head.panel_walks, 1, "no scene, no walk");
    t.check();
}

#[test]
fn a_scene_whose_animations_stand_still_moves_whoever_is_told_to() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let (still, forced, off) = (t.make([0.0; 3], 2), t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    for id in [still, forced, off] {
        t.play(id, a, LOOP | NO_FADE_IN);
    }
    t.scene_on[1] = 0;
    t.row(forced).flags |= 2;
    t.frame(0.25);
    assert!(t.time(still, 0) < 0.0 && t.time(forced, 0) > 0.2);
    t.scene_on[1] = 1;
    t.row(off).flags &= !ANIMATES;
    let was = t.time(off, 0);
    t.frame(0.25);
    assert!(t.time(still, 0) > 0.2 && t.time(off, 0) == was);
}

/// The questions of one step, in their order.
#[test]
fn a_step_asks_in_the_games_order() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let id = t.make([0.0; 3], 3);
    t.creature(id);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.s.head.layer = layer::ASKS;
    let (w, other, p) = (t.w(), t.make([1.0, 0.0, 0.0], 1), t.part_id(id, 1));
    let at = t.part_id(other, 0);
    let r = &mut t.s.rows[index(id)];
    (r.behaves, r.dangly, r.stitch) = (1, 1, 1);
    t.s.look_begin(&w, index(id), other, p, at, [60.0, 60.0, 0.0]);
    t.taken();
    t.step(id, FRAME);
    assert_eq!(t.taken(), [Heard::Behaviour(id, FRAME), Heard::Before(id), Heard::Aim(id), Heard::After(id), Heard::Cloth(id), Heard::Stitch(id)]);
    t.s.head.layer = layer::RESTS;
    (t.s.rows[index(id)].anim_at, t.s.rows[index(id)].stitch) = (0, 1);
    t.step(id, FRAME);
    assert_eq!(t.taken(), [Heard::Behaviour(id, FRAME), Heard::Aim(id), Heard::Cloth(id), Heard::Stitch(id)], "who has nothing to correct is not asked");
    t.check();
}

#[test]
fn a_behaviour_that_ends_its_object_ends_the_step() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let id = t.make([0.0; 3], 2);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.s.rows[index(id)].behaves = 1;
    t.acts.push((Heard::Behaviour(id, FRAME), Act::Drop(id)));
    t.taken();
    assert_eq!((t.step(id, FRAME), t.taken()), (0, vec![Heard::Behaviour(id, FRAME)]));
    t.s.rows[index(id)].behaves = 0;
    t.check();
}

/// A behaviour steps whom it drives, in the middle of a step.
#[test]
fn a_step_within_a_step() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let (id, driven) = (t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(driven, a, LOOP | NO_FADE_IN);
    t.s.rows[index(id)].behaves = 1;
    t.acts.push((Heard::Behaviour(id, 0.25), Act::Step(driven, 0.5)));
    let world = index(t.world());
    t.s.begin_pass(Some(world));
    t.step(id, 0.25);
    assert!((t.time(id, 0) - 0.25).abs() < 1e-3 && (t.time(driven, 0) - 0.5).abs() < 1e-3);
    t.check();
}

/// Whatever C# throws out of leaves nothing half done that the next frame would stumble over.
#[test]
fn a_call_that_is_given_up_leaves_nothing_behind() {
    let mut t = Town::new(16, 64);
    let a = t.anim(1.0, 0.0, &[0.25, 0.5]);
    let all: Vec<u32> = (0..3).map(|_| t.make([0.0; 3], 2)).collect();
    all.iter().for_each(|&id| _ = t.play(id, a, LOOP | NO_FADE_IN));
    t.acts.push((Heard::Event(all[1], a, EVENT_KEY), Act::Throws));
    let by = Input { dt: 0.75, ..t.input() };
    t.walk_as(by);
    t.check();
    assert_eq!((t.s.rate.on, t.x.x.gate.on), (0, 0));
    // and one within another gives up both, as an exception goes through both
    t.s.rows[index(all[0])].behaves = 1;
    t.acts.push((Heard::Behaviour(all[0], 0.75), Act::Step(all[2], 0.75)));
    t.acts.push((Heard::Event(all[2], a, EVENT_KEY), Act::Throws));
    t.frame(0.75);
    t.check();
    t.s.rows[index(all[0])].behaves = 0;
    t.taken();
    t.frame(0.5);
    let n = events(&mut t).len();
    assert!(n >= 3, "all play on: {n}");
    t.check();
}

/// The same where C# throws as it is asked what a model says of its bones, which is in the middle of a skin.
#[test]
fn a_skin_that_is_given_up_is_not_gone_on_with() {
    let mut t = Town::new(8, 32);
    let (man, hat) = (t.make([0.0; 3], 2), t.make([0.0; 3], 3));
    t.wear(hat, man, 1);
    for of in [man, hat] {
        t.skinned(man, of == man);
        t.skinned(hat, of == hat);
        for id in [man, hat] {
            t.x.moved(id, 1);
        }
        let (w, by) = (t.w(), t.input());
        // SAFETY: it has no lamps.
        let mut what = unsafe { t.s.animate::<Std>(&w, &by) };
        while what != ask::BONES {
            assert!(what != ask::NOTHING, "a skin is laid");
            what = t.s.answered::<Std>(&w);
        }
        t.s.drop_to(&w, 0);
        assert!(w.skin().ask(&w, t.x.part(of, 0), &mut Palette([0; BONES * 16])).is_err(), "what was asked for then is asked for again");
        t.check();
    }
    t.frame(FRAME);
    t.check();
}

/// What the wind and the mist hear of: from where to where, once, and nothing of one that is new.
#[test]
fn who_moves_is_told_of_to_wind_and_mist() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let id = t.make([1.0, 0.0, 0.0], 2);
    t.creature(id);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.frame(FRAME);
    t.x.set(t.x.w.obj_seam_flags, index(id), WIND);
    t.x.set(t.x.w.obj_seam_prev.cast_mut(), index(id), [-1e7, 0.0, 0.0]);
    t.frame(FRAME);
    let gusts = |t: &mut Town| {
        t.heard.clear();
        core::mem::take(&mut t.air.wind.gusts_n)
    };
    assert_eq!(gusts(&mut t), 0, "who is new came from nowhere");
    t.x.goes(id, [3.0, 0.0, 0.0]);
    t.frame(FRAME);
    assert_eq!(gusts(&mut t), 0, "it is stepped before it is composed");
    t.frame(FRAME);
    // (2 metres in one frame, as strong as it says)
    let g = t.air.wind.gusts[0];
    assert_eq!((gusts(&mut t), [g.pos.x, g.pos.y, g.pos.z], g.radius, g.life, g.strength), (1, [3.0, 0.0, 0.0], 1.0, 2.0, 0.5));
    t.x.goes(id, [4.0, 0.0, 0.0]);
    t.frame(FRAME);
    t.frame(FRAME);
    assert_eq!(t.told(told::MIST), [index(id)]);
    t.frame(FRAME);
    assert!(t.told(told::MIST).is_empty());
}

/// Skins of a body and of what it wears are laid anew once a frame when either moved, and of nobody else.
#[test]
fn skins_go_with_the_body_that_wears_them() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let (body, cloak, other) = (t.make([0.0; 3], 3), t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    t.wear(cloak, body, 1);
    let w = t.w();
    for id in [cloak, other] {
        t.s.scanned(&w, index(id), false, true, 0);
    }
    t.frame(FRAME);
    t.frame(FRAME);
    t.heard.clear();
    t.frame(FRAME);
    assert!(t.told(LAID).is_empty());
    t.play(body, a, LOOP | NO_FADE_IN);
    t.frame(FRAME);
    assert_eq!(t.told(LAID), [index(cloak)]);
    t.stop(body);
    t.frame(FRAME);
    t.heard.clear();
    t.x.goes(other, [1.0; 3]);
    let w = t.w();
    t.s.moved(&w, index(other));
    t.frame(FRAME);
    assert_eq!(t.told(LAID), [index(other)]);
    assert_eq!(t.s.skins_owed(), 0);
    t.check();
}

/// Speed and size go to where they were told in the time they were given.
#[test]
fn ramps_come_to_their_end() {
    let mut t = Town::new(16, 64);
    let id = t.make([0.0; 3], 2);
    let r = &mut t.s.rows[index(id)];
    (r.speed_to, r.speed_rate, r.vis_to, r.vis_rate) = (2.0, 2.0, 3.0, 4.0);
    t.s.active_add(index(id));
    t.frame(0.25);
    assert_eq!((t.s.rows[index(id)].speed, t.row(id).vis_scale), (1.5, 2.0));
    t.frame(0.25);
    t.frame(0.25);
    let r = t.s.rows[index(id)];
    assert_eq!((r.speed, r.speed_rate, r.vis_rate, t.row(id).vis_scale), (2.0, 0.0, 0.0, 3.0));
    t.frame(FRAME);
    assert_eq!(t.s.rows[index(id)].active_at, 0);
    // who hangs on another may take its speed from there
    let (a, hand) = (t.anim(8.0, 0.0, &[]), t.make([0.0; 3], 1));
    t.x.rides(hand, id, 1, 0);
    t.row(hand).flags |= 1 << 3;
    t.play(hand, a, LOOP | NO_FADE_IN);
    t.frame(0.25);
    assert!((t.time(hand, 0) - 0.5).abs() < 1e-3);
}

/// A box that has no size any more is said to be another before whoever carries it is composed again.
#[test]
fn a_box_beyond_measure_is_heard_of_at_once() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let (man, sword) = (t.make([0.0; 3], 3), t.make([0.0; 3], 1));
    t.x.rides(sword, man, 2, 0);
    t.x.set(t.x.w.hit_radius, index(sword), 1.0);
    t.play(man, a, LOOP | NO_FADE_IN);
    t.frame(FRAME);
    t.heard.clear();
    let stops = |t: &mut Town| {
        let (by, w) = (t.input(), t.w());
        // SAFETY: it has no lamps.
        let mut what = unsafe { t.s.animate::<Std>(&w, &by) };
        let mut n = 0;
        while what != ask::NOTHING {
            n += i32::from(what == ask::TOLD);
            let w = t.w();
            what = t.s.answered::<Std>(&w);
        }
        n
    };
    assert_eq!(stops(&mut t), 0);
    t.x.taken();
    t.x.set(t.x.w.obj_scale, index(man), f32::MAX);
    t.x.goes(man, [f32::MAX; 3]);
    assert!(stops(&mut t) > 0);
    // nor when it was not stepped, but only moved
    t.x.taken();
    t.stop(man);
    t.x.set(t.x.w.obj_scale, index(man), 1.0);
    t.x.goes(man, [0.0; 3]);
    t.frame(FRAME);
    t.x.set(t.x.w.obj_scale, index(man), f32::MAX);
    t.x.goes(man, [f32::MAX; 3]);
    t.s.active.clear();
    t.s.rows[index(man)].active_at = 0;
    assert!(stops(&mut t) > 0);
}

/// Each of these alone is reason enough to be stepped, and for as long as it lasts.
#[test]
fn whoever_has_anything_to_do_is_stepped() {
    let reasons: [fn(&mut Row); 7] =
        [|r| r.dangly = 1, |r| r.stitch = 1, |r| r.behaves = 1, |r| r.look = 1, |r| r.skin = 1, |r| (r.speed_to, r.speed_rate) = (9.0, 1.0), |r| (r.vis_to, r.vis_rate) = (9.0, 1.0)];
    for (k, reason) in reasons.into_iter().enumerate() {
        let mut t = Town::new(8, 32);
        let id = t.make([0.0; 3], 2);
        t.frame(FRAME);
        t.x.goes(id, [2.0, 0.0, 0.0]);
        t.frame(FRAME);
        // it is marked in a frame of its own, in which fewer are than in the one before
        reason(&mut t.s.rows[index(id)]);
        t.x.goes(id, [1.0, 0.0, 0.0]);
        let was = t.s.head.objects;
        t.frame(FRAME);
        assert_eq!(t.s.head.objects, was + 1, "reason {k}");
    }
}

/// One that went and that nobody took out of the list.
#[test]
fn the_dead_are_not_stepped() {
    let mut t = Town::new(8, 32);
    let a = t.anim(1.0, 0.0, &[0.25]);
    let (id, other) = (t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(other, a, LOOP | NO_FADE_IN);
    t.s.stop(index(id));
    t.x.drop(id);
    t.taken();
    t.frame(0.5);
    assert_eq!(events(&mut t), [(other, EVENT_KEY)]);
    assert_eq!((t.s.active.len(), t.s.rows[index(id)].active_at), (1, 0));
}

#[test]
fn whoever_is_stepped_alone_leaves_the_walk_as_it_was() {
    let mut t = Town::new(8, 32);
    let a = t.anim(1.0, 0.0, &[]);
    let id = t.make([0.0; 3], 2);
    t.play(id, a, LOOP | NO_FADE_IN);
    (t.s.rate.on, t.s.rate.world_active, t.x.x.gate.on) = (1, 1, 1);
    t.calls(|s, w| s.alone::<Std>(w, id, FRAME, 1.0));
    assert_eq!((t.s.rate.on, t.s.rate.world_active, t.x.x.gate.on), (1, 1, 1));
    t.s.rows[index(id)].behaves = 1;
    t.acts.push((Heard::Behaviour(id, FRAME), Act::Throws));
    t.calls(|s, w| s.alone::<Std>(w, id, FRAME, 1.0));
    assert_eq!((t.s.rate.on, t.s.rate.world_active, t.x.x.gate.on), (1, 1, 1));
}

/// The parts that are corrected are composed anew, and what hangs on them goes along in the same step.
#[test]
fn corrections_are_composed_with_all_that_is_carried() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let (id, sword) = (t.make([0.0; 3], 3), t.make([0.0; 3], 1));
    t.creature(id);
    t.x.rides(sword, id, 1, 0);
    t.s.head.layer = layer::ASKS;
    t.frame(FRAME);
    let step = |t: &mut Town, corrects: (bool, bool)| {
        t.corrects = corrects;
        t.s.rows[index(id)].anim_at = 0;
        t.s.rows[index(id)].behaves = 1;
        let was = t.composed(id);
        t.step(id, 0.25);
        t.composed(id) - was
    };
    assert_eq!(step(&mut t, (false, false)), 0);
    assert_eq!(step(&mut t, (true, false)), 1, "taken back");
    assert_eq!(step(&mut t, (false, true)), 1, "made");
    assert_eq!(step(&mut t, (true, true)), 2, "the layer reads matrices of its own step");
    t.play(id, a, LOOP | NO_FADE_IN);
    let was = t.x.at(sword)[2];
    step(&mut t, (false, false));
    assert!((t.x.at(sword)[2] - was - 1.0).abs() < 1e-3, "the hand went up, and the sword with it: {was} {:?}", t.x.at(sword));
}

/// A skin is laid before the next one's marks are heard, and sewing alone is reason for it.
#[test]
fn skins_are_laid_in_their_turn() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[0.125]);
    let all = [t.make([0.0; 3], 2), t.make([0.0; 3], 2)];
    for id in all {
        t.s.rows[index(id)].skin = 1;
        t.play(id, a, LOOP | NO_FADE_IN);
    }
    t.taken();
    t.frame(0.25);
    let heard: Vec<Heard> = t.heard.iter().filter(|h| matches!(h, Heard::Event(..) | Heard::Told(LAID, _))).copied().collect();
    let of = |id: u32| [Heard::Event(id, a, EVENT_KEY), Heard::Told(LAID, index(id))];
    assert_eq!(heard, [of(all[1]), of(all[0])].concat());
    assert!(!t.heard.iter().any(|h| matches!(h, Heard::Lines(_))), "that is for panels");
    let was = t.stops;
    t.frame(FRAME);
    assert_eq!(t.stops, was, "and nobody is asked for it");
    assert_eq!(t.x.w.objects().dirty_at(index(all[0])), 0, "the frame took what was marked");
    t.step(all[0], 0.25);
    t.stop(all[0]);
    t.frame(FRAME);
    for sews in [false, true] {
        t.s.rows[index(all[0])].stitch = u8::from(sews);
        t.s.rows[index(all[0])].anim_at = 0;
        t.heard.clear();
        t.step(all[0], FRAME);
        assert_eq!(t.told(LAID).len(), usize::from(sews));
    }
}

/// Of pieces that hang on pieces four are skinned with the body, one below the other, and what hangs on the fourth waits for its own step.
#[test]
fn skins_of_pieces_on_pieces() {
    let mut t = Town::new(16, 64);
    let body = t.make([0.0; 3], 2);
    let mut all = vec![body];
    for k in 0..5 {
        let piece = t.make([0.0; 3], 2);
        t.wear(piece, all[k], 1);
        all.push(piece);
    }
    let beside = t.make([0.0; 3], 2);
    t.wear(beside, all[1], 0);
    let w = t.w();
    for id in all.iter().copied().chain([beside]) {
        t.s.scanned(&w, index(id), false, true, 0);
    }
    (0..3).for_each(|_| t.frame(FRAME));
    t.heard.clear();
    t.x.goes(body, [1.0, 0.0, 0.0]);
    let w = t.w();
    t.s.moved(&w, index(body));
    t.frame(FRAME);
    assert_eq!(t.told(LAID), [body, all[1], beside, all[2], all[3], all[4]].map(index));
    t.check();
}

/// Whoever is composed outside its step is skinned at the walk's end, each once, and the body whose piece it was.
#[test]
fn skins_that_are_owed_are_laid_at_the_end() {
    let mut t = Town::new(16, 64);
    let all: Vec<u32> = (0..4).map(|_| t.make([0.0; 3], 2)).collect();
    let (body, cloak) = (all[0], all[3]);
    t.wear(cloak, body, 0);
    for &id in &all {
        t.s.rows[index(id)].skin = 1;
    }
    t.frame(FRAME);
    t.frame(FRAME);
    for _ in 0..2 {
        t.heard.clear();
        for &id in &all[1..] {
            for _ in 0..3 {
                let w = t.w();
                w.p.flag(index(id), flag::MOVED);
                t.calls(|s, w| s.compose::<Std>(w, index(id), 0, 0));
            }
            // it is in the hands of the walk alone
            t.s.active_remove(index(id));
        }
        t.s.active_remove(index(body));
        assert_eq!(t.s.skins_owed(), 4);
        t.calls(|s, w| s.settle::<Std>(w, 1.0));
        let mut laid = t.told(LAID);
        laid.dedup();
        laid.sort_unstable();
        laid.dedup();
        assert_eq!(laid, all.iter().map(|&id| index(id)).collect::<Vec<_>>());
        assert_eq!(t.s.skins_owed(), 0);
        for &id in &all {
            assert_eq!(t.row(id).flags & flag::SKIN_DUE, 0);
        }
        t.x.taken();
    }
}

/// In the world a fade goes in and out softly; in a panel it goes as it is told.
#[test]
fn fades_are_eased_in_the_world_alone() {
    let mut t = Town::new(16, 64);
    let (a, panel) = (t.anim(4.0, 1.0, &[]), t.panel());
    t.s.head.eased = 1;
    let (out, doll) = (t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    t.x.set(t.x.w.obj_scene, index(doll), panel);
    for id in [out, doll] {
        t.play(id, a, LOOP);
        t.x.taken();
        t.step(id, 0.25);
        assert!(t.x.w.objects().dirty_at(index(id)) & crate::alloy::db::posing::dirty::ANIM != 0, "it is marked as posed");
    }
    let (eased, plain) = (t.height(out), t.height(doll));
    assert!((plain - 0.25).abs() < 1e-3 && eased > 0.0 && (eased - plain).abs() > 0.02, "{eased} {plain}");
    let was = t.x.x.head.scales;
    t.s.rows[index(out)].vis_to = 2.0;
    t.s.rows[index(out)].vis_rate = 4.0;
    t.frame(0.25);
    assert_eq!((t.x.x.head.scales, t.row(out).vis_scale), (was + 1, 2.0), "whoever goes by it hears that it is another");
}

/// C# answers what the pose step asks, and makes a call that is given up, before the answer is taken.
#[test]
fn an_answer_goes_to_who_asked() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[0.125]);
    let (id, other) = (t.make([0.0; 3], 2), t.make([0.0; 3], 3));
    t.play(id, a, LOOP | NO_FADE_IN);
    t.taken();
    let (by, w) = (Input { dt: 0.25, ..t.input() }, t.w());
    // SAFETY: it has no lamps.
    let what = unsafe { t.s.animate::<Std>(&w, &by) };
    assert!(what >= ask::POSE && what < ask::XFORM);
    let depth = t.s.head.depth;
    let clip = t.clip(a);
    let w = t.w();
    assert_eq!(t.s.play::<Std>(&w, other, Play { speed: 1.0, fade: 0.0, flags: LOOP, reuse: -1, clip, scale: 1.0 }), ask::EVENT);
    t.s.drop_to(&w, depth);
    t.p.answer(a, what - ask::POSE);
    let w = t.w();
    assert_eq!(t.s.answered::<Std>(&w), ask::EVENT);
    assert!((t.height(id) - 1.0).abs() < 1e-3);
    t.s.drop_to(&w, 0);
    t.check();
}

/// Whoever is shown from afar is posed as the model that is shown.
#[test]
fn who_is_seen_from_afar_moves_there_too() {
    let mut t = Town::new(16, 64);
    let a = t.anim(4.0, 0.0, &[]);
    let id = t.make([0.0; 3], 3);
    let (far, p) = (t.p.chain(&[1]), t.x.part(id, 2));
    t.p.set(t.p.w.part_model, p, far);
    t.p.set(t.p.w.part_node, p, 0);
    t.s.rows[index(id)].far = [far, 0];
    t.play(id, a, LOOP | NO_FADE_IN);
    t.step(id, 0.25);
    let was = t.p.w.part_pos(p);
    t.x.set(t.x.w.obj_lod_shown.cast_const(), index(id), 1);
    t.s.rows[index(id)].anim_at = 0;
    t.step(id, 0.25);
    assert!((t.p.w.part_pos(p)[2] - 2.0).abs() < 1e-3 && was[2] == 0.0 || was[2] == 1.0, "{was:?} {:?}", t.p.w.part_pos(p));
    assert!((t.p.w.part_pos(p)[2] - 2.0).abs() < 1e-3);
}

/// Who has nothing to correct changes nothing of what is drawn, and costs no second look at the matrices unless there is cloth to read them.
#[test]
fn a_layer_that_rests_is_as_one_that_says_no() {
    const FRAMES: usize = if cfg!(miri) { 5 } else { 24 };
    let play = |rests: bool, cloth: u8| {
        let mut t = Town::new(16, 64);
        let (a, b) = (t.anim(4.0, 0.0, &[]), t.anim(1.5, 0.25, &[]));
        let (id, sword) = (t.make([0.0; 3], 3), t.make([0.0; 3], 1));
        t.creature(id);
        t.x.rides(sword, id, 1, 0);
        t.s.rows[index(id)].dangly = cloth;
        t.s.head.layer = if rests { layer::RESTS } else { layer::ASKS };
        t.play(id, a, LOOP | NO_FADE_IN);
        let mut seen = vec![];
        // how often it was composed by the end of each frame, as when the cloth was hung on it
        let mut by_the_end = vec![];
        for frame in 0..FRAMES {
            if frame == FRAMES / 3 {
                t.play(id, b, LOOP);
            }
            t.frame(FRAME * (1 + frame % 3) as f32);
            by_the_end.push((index(id), t.composed(id)));
            seen.push([t.x.at(id), t.x.at(sword)].map(|at| at.map(f32::to_bits)));
        }
        t.check();
        assert_eq!(core::mem::take(&mut t.hung), if cloth == 0 { vec![] } else { by_the_end }, "cloth hangs on matrices of its own step");
        (seen, t.composed(id))
    };
    for cloth in [0, 1] {
        let (asked, rests) = (play(false, cloth), play(true, cloth));
        assert_eq!(asked, rests);
        assert!(asked.0.windows(2).any(|w| w[0] != w[1]), "something moved");
    }
}

/// A tree that changed is asked for the node a piece hung on, and the piece itself may be the only one left that has one of that name.
#[test]
fn a_piece_on_its_own_part_stays_where_it_is() {
    let mut t = Town::new(8, 32);
    let (man, hat) = (t.make([1.0, 0.0, 0.0], 2), t.make([0.0; 3], 2));
    t.wear(hat, man, 1);
    t.skinned(man, true);
    t.skinned(hat, true);
    t.frame(FRAME);
    let (at, own) = (t.x.at(hat), t.x.part(hat, 1));
    t.x.set(t.x.w.obj_attach_part, index(hat), own as i32);
    // larger than the piece is, so that it would be of another size whenever it was put there
    t.x.set(t.x.w.part_scale, own, 2.0);
    t.x.goes(man, [5.0, 0.0, 0.0]);
    t.x.moved(hat, 1);
    for _ in 0..3 {
        t.frame(FRAME);
    }
    assert_eq!((t.x.at(hat), t.s.skins_owed()), (at, 0));
    assert!(t.x.x.head.no_part > 0 && t.x.x.head.rings == 0);
}

/// The same by way of another piece.
#[test]
fn pieces_that_hang_on_each_other_stay_where_they_are() {
    let mut t = Town::new(8, 32);
    let (man, a, b) = (t.make([1.0, 0.0, 0.0], 2), t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    for id in [a, b] {
        t.wear(id, man, 1);
        t.skinned(id, true);
        t.x.set(t.x.w.part_scale, t.x.part(id, 1), 2.0);
    }
    t.skinned(man, true);
    t.frame(FRAME);
    let at = [t.x.at(a), t.x.at(b)];
    for (id, on) in [(a, b), (b, a)] {
        t.x.set(t.x.w.obj_attach_part, index(id), t.x.part(on, 1) as i32);
        t.x.moved(id, 1);
    }
    t.frame(FRAME);
    assert_eq!([t.x.at(a), t.x.at(b)], at);
}

/// Who rides one of those has nothing to do with that: he is on his part, wherever it stays.
#[test]
fn who_rides_a_piece_in_a_ring_has_his_place() {
    let mut t = Town::new(8, 32);
    let (man, a, b) = (t.make([1.0, 0.0, 0.0], 2), t.make([0.0; 3], 2), t.make([0.0; 3], 2));
    let c = t.make([0.0; 3], 2);
    t.wear(a, man, 1);
    t.wear(b, man, 1);
    t.frame(FRAME);
    for (id, on) in [(a, b), (b, a)] {
        t.x.set(t.x.w.obj_attach_part, index(id), t.x.part(on, 1) as i32);
        t.x.moved(id, 1);
    }
    t.wear(c, man, 1);
    t.x.set(t.x.w.obj_attach_part, index(c), t.x.part(a, 1) as i32);
    t.frame(FRAME);
    let on = crate::alloy::db::transforms::math::place_of(&t.x.w.part_world(t.x.part(a, 1)));
    assert!(on != [0.0; 3] && t.x.at(c) == on, "{:?} on {on:?}", t.x.at(c));
}

/// A piece that is put on what it wears itself is of another size, and elsewhere, whenever it was composed: it is left for the next frame at some time.
#[test]
fn a_ring_of_wearers_ends_the_frame() {
    let mut t = Town::new(8, 32);
    let of = [0.0, 1.0, 2.0].map(|x| t.make([x, 0.0, 0.0], 2));
    for id in of {
        t.skinned(id, true);
        t.x.set(t.x.w.part_scale, t.x.part(id, 1), 1.1);
    }
    t.wear(of[1], of[0], 1);
    t.wear(of[2], of[1], 1);
    t.frame(FRAME);
    t.x.rides(of[1], of[2], 1, 0);
    t.x.moved(of[1], 1);
    t.frame(FRAME);
    assert!(t.x.x.head.rings > 0 && t.s.skins_owed() > 0);
    // and out of it again
    t.x.rides(of[1], of[0], 1, 0);
    t.frame(FRAME);
    assert_eq!(t.s.skins_owed(), 0);
}
