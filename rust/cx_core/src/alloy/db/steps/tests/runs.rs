//! What runs on one object, and what the game hears of it.

use super::*;
use run_flag::{ADD_IN, END_ONLY, FADE_NOW, FADE_OUT, INHERIT_TIME, LOOP, NO_FADE_IN, QUEUED};

const START: i32 = EVENT_START;
const AGAIN: i32 = EVENT_LOOP;
const DONE: i32 = EVENT_DONE;
const HIT: i32 = EVENT_KEY;

/// One creature, and an animation of a second with a mark in the middle.
fn one() -> (Town, u32, usize) {
    let mut t = Town::new(16, 64);
    let id = t.make([0.0; 3], 2);
    let a = t.anim(1.0, 0.25, &[0.5]);
    (t, id, a)
}

fn event(id: u32, a: usize, which: i32) -> Heard {
    Heard::Event(id, a, which)
}

#[test]
fn a_row_is_one_line_of_the_cache() {
    assert_eq!((size_of::<Row>(), align_of::<Row>()), (64, 64));
}

#[test]
fn an_animation_goes_round_and_says_so() {
    let (mut t, id, a) = one();
    assert_eq!(t.play(id, a, LOOP | NO_FADE_IN), 1);
    assert_eq!((t.runs(id), t.taken()), (vec![a], vec![event(id, a, START)]));
    t.frame(0.25);
    assert!((t.height(id) - 1.0).abs() < 1e-3 && t.taken().is_empty());
    t.frame(0.5);
    assert_eq!(t.taken(), [event(id, a, HIT)]);
    t.frame(0.5);
    assert_eq!(t.taken(), [event(id, a, AGAIN)]);
    assert!((t.time(id, 0) - 0.25).abs() < 1e-4 && (t.height(id) - 1.0).abs() < 1e-3, "it is as far as what is over the end");
    t.frame(1.5);
    assert_eq!(t.taken(), [event(id, a, AGAIN), event(id, a, HIT)], "a mark that a long frame leaps over is heard of");
    t.check();
}

#[test]
fn one_that_goes_back_says_its_marks_backwards() {
    let (mut t, id, _) = one();
    let a = t.anim(1.0, 0.0, &[0.25, 0.5]);
    t.play_as(id, a, LOOP | NO_FADE_IN, -1.0, 0.0);
    assert!(t.time(id, 0) > 1.0, "it begins at its end");
    t.taken();
    t.frame(0.875);
    assert_eq!(t.taken(), [event(id, a, HIT + 1), event(id, a, HIT)]);
    t.frame(0.5);
    assert_eq!(t.taken(), [event(id, a, AGAIN), event(id, a, HIT + 1)][..1], "it is not back at the marks yet");
}

#[test]
fn one_that_is_played_once_fades_and_is_out_before_the_game_hears() {
    let (mut t, id, a) = one();
    let b = t.anim(2.0, 0.0, &[]);
    t.play(id, a, FADE_OUT | NO_FADE_IN);
    t.run(id, 0).fade = 0.5;
    t.taken();
    t.acts.push((event(id, a, DONE), Act::Play(id, b, LOOP | NO_FADE_IN)));
    t.frame(1.0);
    assert_eq!(t.taken(), [event(id, a, HIT)]);
    for k in 1..15 {
        assert_eq!(t.run(id, 0).done, 0);
        t.frame(FRAME);
        assert_eq!((t.time(id, 0), t.run(id, 0).blend), (1.0, 1.0 - k as f32 / 16.0), "it stands on its last pose, and fades by half of what it is told, for it fades in as well");
    }
    t.frame(FRAME);
    assert_eq!((t.run(id, 0).done, t.taken()), (1, vec![]));
    t.frame(FRAME);
    assert_eq!((t.runs(id), t.taken()), (vec![b], vec![event(id, a, DONE), event(id, b, START)]));
    t.check();
}

#[test]
fn a_new_one_ends_all_that_are_older_and_the_oldest_last() {
    let (mut t, id, a) = one();
    let (b, c) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
    t.play(id, a, LOOP | INHERIT_TIME);
    t.play(id, b, LOOP | INHERIT_TIME);
    t.taken();
    assert_eq!(t.runs(id), [b, a]);
    t.play(id, c, LOOP);
    assert_eq!((t.runs(id), t.taken()), (vec![c], vec![event(id, b, DONE), event(id, a, DONE), event(id, c, START)]));
    t.check();
}

#[test]
fn what_the_game_plays_while_one_ends_stays() {
    let (mut t, id, a) = one();
    let (b, c) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
    t.play(id, a, LOOP);
    t.taken();
    t.acts.push((event(id, a, DONE), Act::Play(id, c, LOOP)));
    assert_eq!(t.play(id, b, LOOP), 1);
    assert_eq!((t.runs(id), t.taken()), (vec![c], vec![event(id, a, DONE), event(id, b, DONE), event(id, c, START)]), "b is over, so nobody hears that it begins");
    t.check();
}

#[test]
fn an_object_that_goes_while_its_animations_end_is_let_go() {
    let (mut t, id, a) = one();
    let b = t.anim(1.0, 0.0, &[]);
    t.play(id, a, LOOP);
    t.taken();
    t.acts.push((event(id, a, DONE), Act::Drop(id)));
    assert_eq!(t.play(id, b, LOOP), 1);
    assert_eq!(t.taken(), [event(id, a, DONE)]);
    t.frame(FRAME);
    assert!(!t.lives(id) && t.taken().is_empty());
    assert_eq!(t.play(id, b, LOOP), 0, "nobody plays any more");
    t.check();
}

#[test]
fn a_fade_goes_over_into_the_new_one() {
    let (mut t, id, a) = one();
    let b = t.anim(1.0, 0.5, &[]);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(id, b, LOOP | INHERIT_TIME);
    assert_eq!((t.run(id, 0).blend, t.run(id, 0).fade), (0.0, 0.5));
    t.frame(0.125);
    assert_eq!((t.run(id, 0).blend, t.s.head.crossfades, t.runs(id)), (0.25, 1, vec![b, a]));
    assert!(t.s.rows[index(id)].run_n == 2 && !t.s.is_settled(index(id)));
    t.frame(0.5);
    assert_eq!((t.run(id, 0).blend, t.runs(id), t.s.head.dropped), (1.0, vec![b], 1), "the older one goes when it does not count any more");
    assert!(t.s.is_settled(index(id)));
    t.check();
}

#[test]
fn an_overlay_ends_nobody_and_lies_before_the_others() {
    let (mut t, id, a) = one();
    let (over, b) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(id, over, ADD_IN | NO_FADE_IN);
    t.taken();
    t.play(id, b, LOOP);
    assert_eq!((t.runs(id), t.taken()), (vec![over, b], vec![event(id, a, DONE), event(id, b, START)]));
}

#[test]
fn one_that_waits_begins_when_the_one_before_is_over() {
    let (mut t, id, a) = one();
    let b = t.anim(1.0, 0.0, &[0.25]);
    t.play(id, a, FADE_OUT | NO_FADE_IN);
    t.play(id, b, LOOP | QUEUED | NO_FADE_IN);
    assert_eq!((t.runs(id), t.taken()), (vec![b, a], vec![event(id, a, START)]));
    t.frame(0.5);
    assert!(t.time(id, 0) < 0.0, "it does not go on while it waits");
    t.taken();
    t.frame(0.625);
    assert_eq!(t.taken(), [event(id, b, START), event(id, a, HIT), event(id, b, HIT)], "it goes on in the step in which it begins");
    t.frame(FRAME);
    assert_eq!((t.runs(id), t.taken()), (vec![b], vec![event(id, a, DONE)]));
    // the last one of all waits for nobody
    let c = t.make([0.0; 3], 2);
    t.play(c, a, LOOP | QUEUED);
    assert!(t.taken().is_empty() && t.run(c, 0).blend == 0.0 && t.s.is_settled(index(c)), "one that waits does not count");
    t.frame(FRAME);
    assert_eq!(t.taken(), [event(c, a, START)]);
}

#[test]
fn the_same_again_is_taken_up_where_it_is() {
    let (mut t, id, a) = one();
    t.play(id, a, LOOP | NO_FADE_IN);
    t.frame(0.375);
    let far = t.time(id, 0);
    t.play_as(id, a, LOOP, 2.0, 0.0);
    assert_eq!((t.runs(id), t.time(id, 0), t.run(id, 0).rate, t.run(id, 0).blend), (vec![a], far, 2.0, 1.0));
    t.play(id, a, LOOP | run_flag::NO_REUSE);
    assert!(t.runs(id) == [a] && t.time(id, 0) < 0.0 && t.run(id, 0).blend == 0.0);
    t.play(id, a, FADE_NOW);
    assert_eq!(t.run(id, 0).flags & (FADE_NOW | FADE_OUT), FADE_NOW | FADE_OUT);
    t.taken();
    assert_eq!((t.play(id, a, END_ONLY), t.runs(id), t.taken()), (1, vec![], vec![event(id, a, DONE)]));
    assert_eq!((t.play(id, a, END_ONLY), t.taken()), (0, vec![]));
    t.check();
}

#[test]
fn a_run_whose_animation_is_not_there_any_more_is_played_again_all_the_same() {
    let (mut t, id, a) = one();
    t.play(id, a, LOOP);
    let again = Play { speed: 0.5, fade: 0.0, flags: LOOP, reuse: 0, clip: -1, scale: 3.0 };
    assert_eq!(t.calls(|s, w| s.play::<Std>(w, id, again)), 1);
    assert_eq!((t.runs(id), t.run(id, 0).pos_scale, t.run(id, 0).rate), (vec![a], 3.0, 0.5));
    assert_eq!(t.calls(|s, w| s.play::<Std>(w, id, Play { reuse: -1, ..again })), 0);
    assert_eq!(t.calls(|s, w| s.play::<Std>(w, id, Play { reuse: 7, clip: 1 << 20, ..again })), 0, "what no one ever stated");
    t.check();
}

#[test]
fn a_run_that_the_game_moves_while_it_goes_round_keeps_what_it_was_given() {
    let (mut t, id, a) = one();
    t.play(id, a, LOOP | NO_FADE_IN);
    t.frame(0.875);
    t.acts.push((event(id, a, AGAIN), Act::Winds(id, 1.75)));
    t.taken();
    t.frame(0.25);
    assert_eq!((t.time(id, 0), t.taken()), (0.75, vec![event(id, a, AGAIN), event(id, a, HIT)]), "that is taken for what it was before it went round");
    // and one that is stopped is not looked for
    t.frame(0.125);
    t.acts.push((event(id, a, AGAIN), Act::Stop(id)));
    t.taken();
    t.frame(0.25);
    assert_eq!((t.runs(id), t.taken()), (vec![], vec![event(id, a, AGAIN)]));
    t.check();
}

#[test]
fn whoever_is_destroyed_by_its_own_mark_hears_no_more() {
    let (mut t, id, _) = one();
    let a = t.anim(1.0, 0.0, &[0.25, 0.375, 0.5]);
    let other = t.make([1.0; 3], 2);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(other, a, LOOP | NO_FADE_IN);
    t.taken();
    t.acts.push((event(id, a, HIT + 1), Act::Drop(id)));
    t.frame(0.75);
    let all = t.taken();
    assert_eq!(all.iter().filter(|h| matches!(h, Heard::Event(o, ..) if *o == id)).count(), 2);
    assert_eq!(all.iter().filter(|h| matches!(h, Heard::Event(o, ..) if *o == other)).count(), 3);
    // whoever has its row now is another
    let next = t.make([0.0; 3], 2);
    assert!(index(next) == index(id) && t.runs(next).is_empty());
    t.frame(0.75);
    t.check();
}

/// Eight run at most, and for a ninth the oldest that only adds to the others makes room: nobody slides because of what lies over their walk.
#[test]
fn there_is_no_ninth() {
    let (mut t, id, a) = one();
    let neighbour = t.make([0.0; 3], 2);
    let over: Vec<usize> = (0..10).map(|_| t.anim(1.0, 0.0, &[])).collect();
    let newest = |from: usize, to: usize| over[from..to].iter().rev().copied().collect::<Vec<_>>();
    t.play(neighbour, a, LOOP | NO_FADE_IN);
    over[..9].iter().for_each(|&o| assert_eq!(t.play(id, o, ADD_IN), 1));
    assert_eq!((t.runs(id), t.s.head.queue_full), (newest(1, 9), 1));
    t.taken();
    let was = *t.run(neighbour, 0);
    // told to walk, they walk
    assert_eq!(t.play(id, a, LOOP | NO_FADE_IN), 1);
    assert_eq!((t.runs(id), t.s.head.queue_full, t.taken()), ([newest(2, 9), vec![a]].concat(), 2, vec![event(id, a, START)]));
    // and go on walking under one more
    assert_eq!(t.play(id, over[9], ADD_IN), 1);
    assert_eq!((t.runs(id), t.s.head.queue_full), ([newest(3, 10), vec![a]].concat(), 3));
    // what takes the place of the walk ends it as ever
    let b = t.anim(1.0, 0.0, &[]);
    assert_eq!(t.play(id, b, LOOP), 1);
    assert_eq!((t.runs(id), t.taken()), ([newest(4, 10), vec![b]].concat(), vec![event(id, a, DONE), event(id, b, START)]));
    assert_eq!((t.runs(neighbour), t.run(neighbour, 0).time), (vec![a], was.time), "it is written into nobody else's");
    t.check();
    t.frame(0.25);
    t.check();
}

/// Where each stands for itself, the oldest goes.
#[test]
fn a_ninth_of_those_that_wait() {
    let (mut t, id, _) = one();
    let all: Vec<usize> = (0..9).map(|_| t.anim(1.0, 0.0, &[])).collect();
    all[..8].iter().for_each(|&a| assert_eq!(t.play(id, a, QUEUED), 1));
    let had = t.runs(id);
    assert_eq!(t.play(id, all[8], LOOP | INHERIT_TIME), 1);
    assert_eq!((t.runs(id), t.s.head.queue_full), ([&had[..7], &all[8..]].concat(), 1));
    t.check();
}

#[test]
fn more_objects_than_there_was_room_for_play() {
    let n = if cfg!(miri) { 6 } else { 700 };
    let mut t = Town::new(n + 2, 2 * n + 4);
    let a = t.anim(1.0, 0.0, &[]);
    let all: Vec<u32> = (0..n).map(|_| t.make([0.0; 3], 1)).collect();
    let first = t.s.head.runs;
    all.iter().for_each(|&id| assert_eq!(t.play(id, a, LOOP | NO_FADE_IN), 1));
    assert!(t.s.head.runs != first && t.s.head.runs_n as usize == t.s.runs.len());
    t.frame(0.25);
    assert!(all.iter().all(|&id| (t.height(id) - 1.0).abs() < 1e-3));
    t.check();
    // what was lent before lies there still
    // SAFETY: it does.
    assert_eq!(unsafe { first.read() }.flags, LOOP | NO_FADE_IN);
}

#[test]
fn a_run_goes_over_to_the_animation_of_another_model() {
    let (mut t, id, a) = one();
    let short = t.anim(0.5, 0.0, &[]);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.frame(0.75);
    let (to, w) = (t.clip(short), t.w());
    t.s.rebind(&w, index(id), 0, to, 2.0);
    assert_eq!((t.runs(id), t.run(id, 0).pos_scale), (vec![short], 2.0));
    assert!(t.time(id, 0) <= 0.5 && t.row(id).flags & flag::POSE_OWED != 0);
    t.s.rebind(&w, index(id), 3, to, 2.0);
    t.s.rebind(&w, index(id), 0, -1, 2.0);
    assert!(t.runs(id).is_empty());
    t.check();
}

/// Whatever the numbers are, nothing is lost and nothing is out of bounds.
#[test]
fn numbers_that_are_none_end_nowhere() {
    let odd = &[f32::NAN, f32::INFINITY, -1.0, 0.0, f32::NEG_INFINITY, f32::MAX][..if cfg!(miri) { 3 } else { 6 }];
    let (mut t, id, _) = one();
    for (k, &x) in odd.iter().enumerate() {
        for (j, &y) in odd.iter().enumerate() {
            let a = t.anim(x, y, &[0.0, x, y]);
            t.play_as(id, a, [LOOP, FADE_OUT, QUEUED | LOOP, ADD_IN][(k + j) % 4], y, x);
            t.frame(x);
            t.frame(FRAME);
            t.run(id, 0);
        }
        t.stop(id);
        t.check();
    }
    let good = t.anim(1.0, 0.0, &[]);
    t.play(id, good, LOOP | NO_FADE_IN);
    t.frame(0.25);
    assert!((t.height(id) - 1.0).abs() < 1e-3);
}

#[test]
fn clips_nobody_plays_make_room_and_the_others_stay() {
    let (mut t, id, a) = one();
    t.play(id, a, LOOP | NO_FADE_IN);
    let row = t.run(id, 0).clip;
    let posed = t.make([0.0; 3], 2);
    let first = t.said.len();
    let n = super::super::clips::KEPT + if cfg!(miri) { 4 } else { 300 };
    for k in 0..n {
        let b = t.anim_by(k as f32, 1.0 + k as f32, 0.0, &[0.5]);
        assert_ne!(t.clip(b), row);
        assert_eq!(b, first + k);
        if k == 1 {
            // the pose step has seen it
            t.play(posed, b, LOOP | NO_FADE_IN);
            t.frame(0.25);
            t.stop(posed);
        }
    }
    assert!(t.s.clips.len() <= super::super::clips::KEPT + 1, "{}", t.s.clips.len());
    assert_eq!((t.runs(id), t.s.clips.get(row).map(|c| c.length)), (vec![a], Some(1.0)));
    let last = t.said.len() - 1;
    // the last of them all are as good as the first, and the ones that were let go last are there still
    let row = t.row_of[&(first + 1)];
    assert_ne!(t.clip_at[&row], first + 1, "the row of the one that was posed has another");
    for b in [last, last - 1, last - 2, t.clip_at[&row]] {
        assert!(t.row_of[&b] >= 0 && t.clip_at[&t.row_of[&b]] == b);
        t.play(id, b, LOOP | NO_FADE_IN | run_flag::NO_REUSE);
        t.taken();
        t.frame(0.75);
        assert_eq!(t.taken(), [event(id, b, HIT)]);
        let by = (b - 1) as f32;
        assert!((t.height(id) - 0.75 * by).abs() < 1e-2 * by, "it is posed by its own: {} for {by}", t.height(id));
    }
    t.check();
}

#[test]
fn a_run_goes_by_the_speed_of_its_object() {
    let (mut t, id, a) = one();
    t.s.rows[index(id)].speed = 2.0;
    t.play_as(id, a, LOOP | NO_FADE_IN, 0.5, 0.0);
    assert_eq!(t.run(id, 0).rate, 1.0);
    t.s.rows[index(id)].speed_to = 3.0;
    let i = index(id);
    t.s.seat(i);
    let r = t.s.rows[i];
    assert_eq!((r.run_n, r.speed, r.speed_to), (0, 1.0, 1.0), "a new one has nothing of who was there");
    let w = t.w();
    t.row(id).flags &= !flag::POSE_OWED;
    t.s.scanned(&w, i, false, false, 0);
    assert!(t.row(id).flags & flag::POSE_OWED != 0);
}

/// Sixteen frames of a sixteenth each are the whole to the last bit, and there is no seventeenth in which the older one could still go.
#[test]
fn a_crossfade_that_ends_exactly_ends_the_older_one() {
    let (mut t, id, a) = one();
    let b = t.anim(2.0, 16.0 * FRAME, &[]);
    t.play(id, a, LOOP | NO_FADE_IN);
    t.play(id, b, LOOP | INHERIT_TIME);
    t.taken();
    for _ in 1..16 {
        t.frame(FRAME);
        assert_eq!(t.runs(id), [b, a]);
    }
    t.taken();
    t.frame(FRAME);
    assert_eq!((t.run(id, 0).blend, t.runs(id), t.taken()), (1.0, vec![b], vec![]));
    t.frame(3.0);
    assert!(t.taken().iter().all(|e| *e != event(id, a, HIT)), "it has no steps to be heard any more");
    t.check();
}
