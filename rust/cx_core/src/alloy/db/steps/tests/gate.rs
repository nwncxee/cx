//! Who is held back, by distance and out of view.

use super::*;
use crate::alloy::db::cloths::tests::strip;
use run_flag::{LOOP, NO_FADE_IN};

/// The world with its eye at the middle, and creatures that far off along x.
fn at(far: &[f32]) -> (Town, Vec<u32>, Input) {
    let n = far.len();
    let mut t = Town::new(n + 4, 4 * n + 8);
    let a = t.anim(64.0, 0.0, &[1.0]);
    let all: Vec<u32> = far.iter().map(|&x| t.make([x, 0.0, 0.0], 2)).collect();
    for &id in &all {
        t.creature(id);
        t.play(id, a, LOOP | NO_FADE_IN);
    }
    t.frame(0.0);
    t.taken();
    let by = Input { dist: 10.0, eye_known: 1, dt: 1.0 / 128.0, ..t.input() };
    (t, all, by)
}

/// How often each was stepped in 16 walks, once all of them have found their turn, and that it is as far as if it had been in each.
fn stepped(t: &mut Town, all: &[u32], by: Input) -> Vec<usize> {
    for _ in 0..8 {
        t.walk_as(by);
        t.x.taken();
    }
    let mut n = vec![0; all.len()];
    let from: Vec<f32> = all.iter().map(|&id| t.time(id, 0) + t.s.rows[index(id)].held).collect();
    for _ in 0..16 {
        let was: Vec<f32> = all.iter().map(|&id| t.time(id, 0)).collect();
        t.walk_as(by);
        t.x.taken();
        for (k, &id) in all.iter().enumerate() {
            n[k] += usize::from(t.time(id, 0) != was[k]);
        }
    }
    for (k, &id) in all.iter().enumerate() {
        let (is, held) = (t.time(id, 0), t.s.rows[index(id)].held);
        assert!((is + held - from[k] - 16.0 * by.dt).abs() < 1e-3, "{k} is at {is} and owes {held}");
    }
    n
}

#[test]
fn the_farther_the_rarer_and_nobody_loses_time() {
    let (mut t, all, by) = at(&[1.0, 15.0, 25.0, 45.0]);
    assert_eq!(stepped(&mut t, &all, by), [16, 8, 4, 2]);
    assert_eq!(t.s.rows[index(all[3])].band, 3);
    assert!(t.s.rate.deferred > 0 && t.s.rate.mid > 0 && t.s.rate.far > 0 && t.s.rate.very_far > 0);
    // nobody is, with the setting off, with no eye, or in a panel
    for by in [Input { dist: 0.0, ..by }, Input { eye_known: 0, ..by }] {
        assert_eq!(stepped(&mut t, &all, by), [16; 4]);
    }
    t.check();
}

#[test]
fn who_is_held_back_hears_its_marks_once_and_soon() {
    let (mut t, all, by) = at(&[45.0]);
    t.run(all[0], 0).time = 0.875;
    let mut heard = vec![];
    for k in 0..32 {
        t.walk_as(by);
        t.x.taken();
        heard.extend(t.taken().into_iter().map(|h| (k, h)));
    }
    assert!(matches!(heard[..], [(k, Heard::Event(_, 0, EVENT_KEY))] if (15..=24).contains(&k)), "{heard:?}");
}

#[test]
fn the_player_and_whoever_a_behaviour_carries_is_never_held_back() {
    let (mut t, all, by) = at(&[45.0, 45.0, 45.0]);
    t.s.rows[index(all[1])].behaves = 1;
    let n = stepped(&mut t, &all, Input { player: index(all[0]) as i32, ..by });
    assert_eq!((n[0], n[1]), (16, 16));
}

/// What hangs on somebody is stepped in the walk in which that is.
#[test]
fn a_weapon_keeps_time_with_its_hand() {
    let (mut t, all, by) = at(&[25.0, 25.0]);
    let (man, sword) = (all[0], all[1]);
    t.x.rides(sword, man, 1, 0);
    t.x.set(t.x.w.obj_run_root, index(sword), man);
    t.frame(0.0);
    for _ in 0..16 {
        let was = (t.time(man, 0), t.time(sword, 0));
        t.walk_as(by);
        t.x.taken();
        assert_eq!(t.time(man, 0) != was.0, t.time(sword, 0) != was.1);
    }
}

/// The last share of a long wait is not lost when an object comes near.
#[test]
fn whoever_comes_near_goes_on_at_once() {
    let (mut t, all, by) = at(&[45.0]);
    for _ in 0..3 {
        t.walk_as(by);
        t.x.taken();
    }
    let (is, held) = (t.time(all[0], 0), t.s.rows[index(all[0])].held);
    assert!(held > 0.0);
    t.s.rows[index(all[0])].behaves = 1;
    t.walk_as(by);
    assert!((t.time(all[0], 0) - is - held - by.dt).abs() < 1e-3);
}

/// A view along y, in which nobody of those that stand behind it is.
fn looking(by: Input) -> Input {
    let looks = crate::alloy::db::transforms::Looks { pos: [0.0; 3], fwd: [0.0, 1.0, 0.0], fovy: 60.0, aspect: 1.0, near: 0.1, far: 100.0, sun: [0.0; 3], longest: 0.0 };
    Input { looks_known: 1, looks, ..by }
}

#[test]
fn out_of_view_the_clock_stands_and_no_mark_is_heard() {
    let (mut t, all, by) = at(&[0.0]);
    let id = all[0];
    t.x.goes(id, [0.0, -20.0, 0.0]);
    t.frame(FRAME);
    t.s.rows[index(id)].held = 0.125;
    let (was, by) = (t.time(id, 0), looking(Input { dt: 1.0, dist: 100.0, ..by }));
    for _ in 0..3 {
        t.walk_as(by);
        t.x.taken();
    }
    assert_eq!((t.time(id, 0), t.taken().len(), t.s.head.world_held), (was, 0, 3), "it is where it was");
    assert_eq!(t.s.rows[index(id)].held, 0.0, "and what it was owed before is not made up for");
    t.x.goes(id, [0.0, 20.0, 0.0]);
    t.walk_as(by);
    t.x.taken();
    t.walk_as(by);
    assert!((t.time(id, 0) - was - 1.0).abs() < 1e-3, "it goes on from there: {}", t.time(id, 0));
    assert_eq!(t.taken(), [Heard::Event(id, 0, EVENT_KEY)]);
    // a lamp near it throws its shadow into the view
    t.x.goes(id, [0.0, -3.0, 0.0]);
    t.walk_as(by);
    t.x.taken();
    let (was, lamp, reach) = (t.time(id, 0), [[0.0, -6.0, 1.0]], [40.0]);
    let lit = Input { lit_n: 1, lit_pos: lamp.as_ptr(), lit_reach: reach.as_ptr(), ..by };
    t.walk_as(lit);
    assert!(t.time(id, 0) > was);
}

/// Lamps that are being lit for good have to be as they end up, in view or not.
#[test]
fn a_lamp_that_changes_goes_on_out_of_view() {
    let (mut t, all, by) = at(&[0.0]);
    let id = all[0];
    t.x.goes(id, [0.0, -20.0, 0.0]);
    t.frame(FRAME);
    let by = looking(Input { dt: 0.25, dist: 100.0, ..by });
    t.s.rows[index(id)].light = light::HAS | light::MOVES;
    let was = t.time(id, 0);
    t.walk_as(by);
    t.x.taken();
    assert!(t.time(id, 0) > was);
    t.s.rows[index(id)].light = light::HAS;
    let was = t.time(id, 0);
    t.walk_as(by);
    t.x.taken();
    assert_eq!(t.time(id, 0), was);
    (t.s.head.settling, t.run(id, 0).blend) = (1, 0.5);
    t.walk_as(by);
    assert!(t.time(id, 0) > was);
}

#[test]
fn cloth_of_who_is_held_back_swings_in_every_second_walk() {
    let (mut t, all, by) = at(&[15.0]);
    t.s.rows[index(all[0])].dangly = 1;
    t.taken();
    for _ in 0..8 {
        t.walk_as(by);
        t.x.taken();
    }
    assert_eq!(t.taken(), [Heard::Cloth(all[0]); 8]);
}

/// It swings in the two nearest bands, and hangs still beyond them for as long as the setting is on.
#[test]
fn cloth_far_off_hangs_still() {
    let mut t = Town::new(8, 16);
    let a = t.anim(64.0, 0.0, &[1.0]);
    let all = [1.0, 15.0, 25.0, 45.0].map(|x| t.hang([x, 0.0, 0.0], vec![strip(2)]));
    for id in all {
        t.creature(id);
        t.play(id, a, LOOP | NO_FADE_IN);
    }
    let by = Input { dist: 10.0, eye_known: 1, dt: 1.0 / 128.0, ..t.input() };
    for (by, swings) in [(by, [true, true, false, false]), (Input { dist: 0.0, ..by }, [true; 4]), (by, [true, true, false, false])] {
        for _ in 0..8 {
            t.walk_as(by);
            t.x.taken();
        }
        assert_eq!(all.map(|id| t.cell(t.x.part(id, 1)).n != 0), swings);
    }
}

/// A crowd of more than are counted, at places that are no numbers too.
#[test]
fn a_crowd_beyond_all_counting() {
    let n = if cfg!(miri) { 12 } else { 400 };
    let far: Vec<f32> = (0..n).map(|k| if k % 7 == 3 { f32::NAN } else { k as f32 * 0.25 }).collect();
    let (mut t, all, by) = at(&far);
    for _ in 0..4 {
        t.walk_as(by);
        t.x.taken();
    }
    assert!(t.s.rate.last_seen + t.s.rate.seen >= n as i32 - n as i32 / 7 - 1, "{} of them", t.s.rate.last_seen);
    assert!(t.s.rate.ranked as usize <= t.s.rate.ranks.len());
    assert!(all.iter().filter(|&&id| !f32::is_nan(t.x.at(id)[0])).count() > 0);
}
