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

/// One creature that walks under `n` others, the newest first.
fn under(n: usize) -> (Town, u32, usize, Vec<usize>) {
    let (mut t, id, _) = one();
    let walk = t.anim(1.0, 0.0, &[]);
    t.play(id, walk, LOOP | NO_FADE_IN);
    let mut over: Vec<usize> = (0..n).map(|_| t.anim(1.0, 0.0, &[])).collect();
    over.iter().for_each(|&o| assert_eq!(t.play(id, o, ADD_IN | LOOP), 1));
    over.reverse();
    t.taken();
    (t, id, walk, over)
}

/// From the ninth on they have more room, and nobody else has any of it.
#[test]
fn a_ninth_has_room_as_well() {
    let (mut t, id, walk, over) = under(BLOCK - 1);
    let neighbour = t.make([0.0; 3], 2);
    t.play(neighbour, walk, LOOP | NO_FADE_IN);
    t.frame(0.25);
    let (i, short, was) = (index(id), t.s.rows[index(id)].block_at, *t.run(id, 7));
    let more = t.anim(1.0, 0.0, &[]);
    assert_eq!(t.play(id, more, ADD_IN), 1);
    assert_eq!((t.runs(id), t.s.head.queue_full), ([vec![more], over, vec![walk]].concat(), 0));
    assert_eq!((t.run(id, 8).time, t.run(id, 8).rate, t.run(neighbour, 0).time), (was.time, was.rate, was.time));
    let long = t.s.rows[i].block_at;
    assert_ne!(long, short);
    assert!(t.s.runs[(short as usize - 1) * BLOCK..][..BLOCK].iter().all(|r| r.clip == -1), "nothing is left of it where it was");
    t.check();
    // the next one has the short block
    let next = t.make([0.0; 3], 2);
    t.play(next, walk, LOOP);
    assert_eq!(t.s.rows[index(next)].block_at, short);
    t.frame(0.25);
    let far = t.time(id, 8);
    assert!((far - 0.5).abs() < 1e-4 && t.time(neighbour, 0) == far);
    // it has the long one until nothing runs on it, and whoever needs one then has the same
    t.play(neighbour, more, END_ONLY);
    while t.runs(id).len() > 1 {
        let a = t.runs(id)[0];
        t.play(id, a, END_ONLY);
    }
    assert_eq!((t.s.rows[i].block_at, t.time(id, 0)), (long, far));
    t.check();
    t.stop(id);
    t.play(id, walk, LOOP);
    assert!(t.s.rows[i].block_at != long && t.s.rows[i].block_at != 0);
    (0..BLOCK).for_each(|_| _ = t.play(next, more, ADD_IN | run_flag::NO_REUSE));
    assert_eq!((t.s.rows[index(next)].block_at, t.runs(next).len()), (long, 9));
    t.check();
}

/// What a new one ends goes first: nothing that lies over it is lost, however full it is.
#[test]
fn a_run_takes_the_place_of_a_walk_under_as_many_as_there_is_room_for() {
    for n in [BLOCK, MAX_RUNS] {
        let (mut t, id, walk, over) = under(n - 1);
        let run = t.anim(1.0, 0.0, &[]);
        assert_eq!(t.play(id, run, LOOP), 1);
        assert_eq!((t.runs(id), t.s.head.queue_full), ([&over[..], &[run]].concat(), 0), "of {n}");
        assert_eq!(t.taken(), [event(id, walk, DONE), event(id, run, START)]);
        t.check();
    }
}

/// Of several that a new one ends each says so, in the order it would have where there is room.
#[test]
fn a_new_one_ends_all_that_are_older_where_there_is_no_room() {
    let (mut t, id, a) = one();
    let all: Vec<usize> = (0..MAX_RUNS).map(|_| t.anim(1.0, 0.0, &[])).collect();
    all.iter().for_each(|&b| assert_eq!(t.play(id, b, LOOP | INHERIT_TIME), 1));
    t.taken();
    t.play(id, a, LOOP);
    let heard: Vec<Heard> = all.iter().rev().map(|&b| event(id, b, DONE)).chain([event(id, a, START)]).collect();
    assert_eq!((t.runs(id), t.s.head.queue_full, t.taken()), (vec![a], 0, heard));
    t.check();
}

/// One that waits for one that makes room begins, as if that had ended; and where there is room it has its turn.
#[test]
fn nobody_waits_for_one_that_is_gone() {
    for n in [BLOCK, MAX_RUNS] {
        let (mut t, id, _) = one();
        let all: Vec<usize> = (0..=n).map(|_| t.anim(0.5, 0.0, &[])).collect();
        let (walk, fades, waits) = (all[0], all[1], all[2]);
        t.play(id, walk, LOOP | NO_FADE_IN);
        t.play(id, fades, ADD_IN | FADE_OUT | NO_FADE_IN);
        t.play(id, waits, ADD_IN | QUEUED | LOOP);
        all[3..n].iter().for_each(|&a| _ = t.play(id, a, ADD_IN | LOOP));
        t.taken();
        assert_eq!((t.runs(id).len(), t.play(id, all[n], ADD_IN | LOOP)), (n, 1));
        let newest: Vec<usize> = all.iter().rev().copied().collect();
        if n == BLOCK {
            assert_eq!((t.runs(id), t.s.head.queue_full, t.taken()), (newest, 0, vec![]));
            t.frame(0.625);
            assert!(t.taken().contains(&event(id, waits, START)));
        } else {
            assert_eq!((t.runs(id), t.s.head.queue_full), ([&newest[..n - 1], &[walk]].concat(), 1));
            assert_eq!(t.taken(), [event(id, waits, START), event(id, fades, DONE)]);
        }
        let k = t.runs(id).iter().position(|&a| a == waits).expect("it runs");
        let was = t.time(id, k);
        t.frame(FRAME);
        assert!(t.time(id, k) > was, "it goes on");
        t.check();
    }
}

/// The same of one that only comes: it would wait for the one that makes room for it, so it begins. Where that one waited itself, it waits for
/// the one below.
#[test]
fn one_that_comes_does_not_wait_for_the_one_that_makes_room_for_it() {
    for (n, waits) in [(BLOCK, 0), (MAX_RUNS, 0), (MAX_RUNS, QUEUED)] {
        let (mut t, id, _) = one();
        let all: Vec<usize> = (0..=n).map(|_| t.anim(1.0, 0.0, &[])).collect();
        let (over, comes) = (all[n - 1], all[n]);
        t.play(id, all[0], LOOP | NO_FADE_IN);
        all[1..n - 1].iter().for_each(|&a| _ = t.play(id, a, QUEUED | LOOP));
        t.play(id, over, ADD_IN | LOOP | waits);
        t.frame(FRAME);
        t.taken();
        assert_eq!((t.runs(id).len(), t.play(id, comes, ADD_IN | QUEUED | LOOP)), (n, 1));
        let begins = n == MAX_RUNS && waits == 0;
        assert_eq!((t.runs(id)[0], t.runs(id).len(), t.run(id, 0).flags & QUEUED == 0), (comes, MAX_RUNS.min(n + 1), begins));
        let ended = event(id, over, DONE);
        assert_eq!(t.taken(), if begins { vec![event(id, comes, START), ended] } else if n == MAX_RUNS { vec![ended] } else { vec![] });
        let was = t.time(id, 0);
        t.frame(FRAME);
        assert_eq!(t.time(id, 0) > was, begins);
        t.check();
    }
}

/// Where each stands for itself the oldest makes room, and the game hears of its end.
#[test]
fn the_one_that_plays_does_not_go_in_silence() {
    for n in [BLOCK, MAX_RUNS] {
        let (mut t, id, _) = one();
        let all: Vec<usize> = (0..=n).map(|_| t.anim(1.0, 0.0, &[])).collect();
        t.play(id, all[0], LOOP | NO_FADE_IN);
        all[1..n].iter().for_each(|&a| _ = t.play(id, a, QUEUED | LOOP));
        t.frame(0.25);
        t.taken();
        assert_eq!(t.play(id, all[n], QUEUED | LOOP), 1);
        let goes = usize::from(n == MAX_RUNS);
        assert_eq!((t.runs(id), t.s.head.queue_full), (all[goes..].iter().rev().copied().collect(), goes as i32));
        assert_eq!(t.taken(), if goes == 0 { vec![] } else { vec![event(id, all[1], START), event(id, all[0], DONE)] });
        t.check();
    }
}

/// One that waits itself makes room: whoever waits behind it waits for the one below.
#[test]
fn whoever_waits_behind_one_that_waits_goes_on_waiting() {
    let (mut t, id, walk, _) = under(0);
    let (first, second, over) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
    t.play(id, first, QUEUED | ADD_IN);
    t.play(id, second, QUEUED | ADD_IN);
    (3..MAX_RUNS).for_each(|_| _ = t.play(id, over, ADD_IN | LOOP | run_flag::NO_REUSE));
    t.taken();
    t.play(id, over, ADD_IN | LOOP | run_flag::NO_REUSE);
    assert_eq!((t.runs(id)[MAX_RUNS - 2..].to_vec(), t.taken()), (vec![second, walk], vec![event(id, first, DONE)]));
    assert_ne!(t.run(id, MAX_RUNS - 2).flags & QUEUED, 0);
    t.check();
}

/// One that takes over the time of the one below has it, though that one makes room for it.
#[test]
fn the_time_of_one_that_makes_room_is_taken_over() {
    let (mut t, id, walk, _) = under(0);
    let (waits, a) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
    (1..MAX_RUNS).for_each(|_| _ = t.play(id, waits, QUEUED | LOOP | run_flag::NO_REUSE));
    t.frame(0.25);
    t.taken();
    let far = t.time(id, MAX_RUNS - 1);
    t.play(id, a, LOOP | INHERIT_TIME);
    assert_eq!((t.runs(id).len(), t.runs(id)[MAX_RUNS - 1], t.time(id, MAX_RUNS - 1)), (MAX_RUNS, a, far));
    assert_eq!(t.taken(), [event(id, waits, START), event(id, walk, DONE)]);
    t.check();
}

/// The game does what it likes while it hears of one that makes room.
#[test]
fn whoever_goes_as_room_is_made_is_let_go() {
    for (k, act) in [Act::Drop as fn(u32) -> Act, Act::Stop].into_iter().enumerate() {
        for which in [START, DONE] {
            let (mut t, id, walk, _) = under(0);
            let (waits, a) = (t.anim(1.0, 0.0, &[]), t.anim(1.0, 0.0, &[]));
            (1..MAX_RUNS).for_each(|_| _ = t.play(id, waits, QUEUED | LOOP | run_flag::NO_REUSE));
            t.taken();
            t.acts.push((event(id, if which == START { waits } else { walk }, which), act(id)));
            assert_eq!(t.play(id, a, QUEUED | LOOP), 1);
            let heard = [event(id, waits, START), event(id, walk, DONE)];
            assert_eq!(t.taken(), heard[..if k == 0 && which == START { 1 } else { 2 }]);
            assert!(!t.lives(id) || t.runs(id).is_empty());
            t.check();
        }
    }
}

#[test]
fn more_objects_than_there_was_room_for_play() {
    let n = if cfg!(miri) { 10 } else { 700 };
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

/// Sixteen frames of a sixteenth each are the whole to the last bit. The engine keeps the older one then, unseen; here it goes.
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
