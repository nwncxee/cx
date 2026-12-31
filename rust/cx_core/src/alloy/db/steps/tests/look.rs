//! Heads that turn.

use super::super::look::looks;
use super::*;

/// One who looks at another, with the head on its second part.
fn two() -> (Town, u32, u32) {
    let mut t = Town::new(16, 64);
    let (id, other) = (t.make([0.0; 3], 2), t.make([0.0, 5.0, 0.0], 1));
    looks_at(&mut t, id, other, 0.0);
    t.aim = Some((30.0, 0.0));
    (t, id, other)
}

fn looks_at(t: &mut Town, id: u32, other: u32, far: f32) {
    let (head, at, w) = (t.part_id(id, 1), t.part_id(other, 0), t.w());
    t.s.look_begin(&w, index(id), other, head, at, [60.0, 40.0, far]);
}

fn turned(t: &Town, id: u32) -> f32 {
    t.p.w.part_rot(t.x.part(id, 1))[2].abs()
}

#[test]
fn a_head_turns_and_turns_back() {
    let (mut t, id, _) = two();
    let mut last = 0.0;
    for _ in 0..4 {
        t.frame(FRAME);
        let now = turned(&t, id);
        assert!(now > last, "{now} after {last}");
        last = now;
    }
    for _ in 0..if cfg!(miri) { 8 } else { 200 } {
        t.frame(FRAME);
    }
    assert!(cfg!(miri) || (turned(&t, id) - 15.0f32.to_radians().sin()).abs() < 1e-2, "{}", turned(&t, id));
    // begun again it goes on from where it is
    let (was, at) = (turned(&t, id), t.make([5.0, 0.0, 0.0], 1));
    t.p.set(t.p.w.part_rot, t.x.part(id, 1), [0.0, 0.0, 0.0, 1.0]);
    looks_at(&mut t, id, at, 0.0);
    t.frame(FRAME);
    assert!((turned(&t, id) - was).abs() < 0.05, "{was} {}", turned(&t, id));
    let w = t.w();
    t.s.look_end(&w, index(id));
    t.taken();
    for _ in 0..64 {
        t.frame(FRAME);
    }
    assert!(t.taken().is_empty(), "nobody asks where to any more");
    assert_eq!((t.s.rows[index(id)].look, t.s.rows[index(id)].active_at), (0, 0), "it is over, and it is stepped no more");
}

/// Nothing moves them, and nothing else is done by them.
#[test]
fn who_plays_nothing_turns_too() {
    let (mut t, id, other) = two();
    t.s.look_clear(index(id));
    (0..3).for_each(|_| t.frame(FRAME));
    assert_eq!(t.s.rows[index(id)].active_at, 0);
    looks_at(&mut t, id, other, 0.0);
    t.check();
    t.frame(FRAME);
    assert!(turned(&t, id) > 0.0);
    t.drop(other);
    for _ in 0..64 {
        t.frame(FRAME);
        t.check();
    }
    assert_eq!((t.s.rows[index(id)].look, t.s.rows[index(id)].active_at), (0, 0));
}

#[test]
fn it_is_over_when_the_other_is_gone_or_too_far() {
    let (mut t, id, other) = two();
    t.frame(FRAME);
    t.drop(other);
    // its part is somebody else's now
    let next = t.make([0.0; 3], 1);
    assert_eq!((t.x.part(next, 0), t.part_id(next, 0) == t.s.looks[index(id)].at), (index(t.s.looks[index(id)].at), false));
    t.taken();
    t.frame(FRAME);
    assert!(t.taken().is_empty() && t.s.rows[index(id)].look & looks::ENDING != 0);

    let (mut t, id, other) = two();
    looks_at(&mut t, id, other, 6.0);
    t.frame(FRAME);
    assert_eq!(t.s.rows[index(id)].look, looks::ACTIVE);
    t.x.goes(other, [0.0, 7.0, 0.0]);
    t.frame(FRAME);
    assert!(t.s.rows[index(id)].look & looks::ENDING != 0);
}

/// Whom it looks at has other clothes on, and the part it looked at is a stranger's: it asks for the part by its name, and is over when there is none.
#[test]
fn it_does_not_follow_a_stranger_who_has_the_part_now() {
    let (mut t, id, other) = two();
    t.frame(FRAME);
    let at = index(t.s.looks[index(id)].at);
    t.dresses(other);
    t.taken();
    let next = t.make([9.0, 0.0, 0.0], 1);
    assert_eq!((t.x.part(next, 0), t.lives(other)), (at, true));
    for heard in [vec![Heard::Finds(id)], vec![Heard::Aim(id)]] {
        t.frame(FRAME);
        assert_eq!((t.taken(), t.s.rows[index(id)].look, t.s.looks[index(id)].at), (heard, looks::ACTIVE, t.part_id(other, 0)));
    }
    t.dresses(other);
    t.aim = None;
    let was = turned(&t, id);
    t.frame(FRAME);
    assert_eq!((t.taken(), turned(&t, id)), (vec![Heard::Finds(id)], was));
    assert!(t.s.rows[index(id)].look & looks::ENDING != 0);
    t.frame(FRAME);
    assert!(t.taken().is_empty());
    t.check();
}

/// Where to turn may be said beforehand, for one step.
#[test]
fn a_head_that_was_told_where_is_not_asked_for() {
    let (mut t, id, _) = two();
    let l = &mut t.s.looks[index(id)];
    (l.aimed, l.aim_yaw) = (1, 45.0);
    t.taken();
    t.frame(FRAME);
    assert!(t.taken().is_empty() && turned(&t, id) > 0.0);
    t.frame(FRAME);
    assert_eq!(t.taken(), [Heard::Aim(id)]);
}

/// The game ends the look while it is asked where to: nothing turns.
#[test]
fn a_look_that_ends_while_it_is_asked_for() {
    let (mut t, id, _) = two();
    t.acts.push((Heard::Aim(id), Act::Look(id)));
    t.frame(FRAME);
    assert_eq!((t.s.rows[index(id)].look, t.s.looks[index(id)].target), (0, 0));
    t.frame(FRAME);
    t.check();
}
