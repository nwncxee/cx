//! What becomes of whoever is posed when there is more than the store holds.

use super::*;

const PIECES: usize = if cfg!(miri) { 4 } else { 16 };

/// A body with a place for each piece, and `n` animations that lift the piece of each place, which begins at a node with a name of its own.
fn wardrobe(limits: Limits, people: usize, n: usize) -> (Stage, u32) {
    let mut s = Stage::within(limits, people * (PIECES + 1) + 2, 2 * (people + 1) * (3 * PIECES + 1));
    let body = s.chain(&(0..=PIECES as u32).collect::<Vec<_>>());
    for a in 0..n {
        let mut nodes = vec![node(0, -1, vec![])];
        nodes.extend((1..=PIECES).map(|k| node(k as u32, k as i32 - 1, vec![])));
        nodes.extend((1..=PIECES).map(|k| node(100 + k as u32, k as i32, vec![track(CTL_POSITION, 3, &[0.0], &[k as f32, a as f32, 1.0])])));
        s.anims.push(nodes);
    }
    (s, body)
}

/// Somebody in clothes that are models of their own, or in those of `like`.
fn dressed(s: &mut Stage, body: u32, like: Option<u32>) -> (u32, u32) {
    let first = like.unwrap_or_else(|| (1..=PIECES).map(|k| s.chain(&[100 + k as u32, 9])).min().expect("a piece"));
    let id = s.make(body);
    for k in 0..PIECES {
        let c = s.make(first + k as u32);
        s.wear(id, k + 1, c);
    }
    (id, first)
}

fn pieces(s: &Stage, id: u32) -> Vec<u32> {
    let (mut all, mut c) = (vec![], s.w.piece_head(index(id)));
    while c != 0 {
        all.push(c);
        c = s.w.piece_next(index(c));
    }
    all
}

/// Poses `id` by animation `a` in pass `pass`, and looks whether each piece is where it belongs.
fn play(s: &mut Stage, id: u32, a: usize, pass: u32) {
    s.pass = pass;
    s.w.flag(index(id), flag::POSE_OWED);
    for c in pieces(s, id) {
        s.set(s.w.part_pos, s.part(c, 0), [0.0; 3]);
    }
    s.pose(id, a, 0.0, 1.0);
    for (k, c) in pieces(s, id).into_iter().rev().enumerate() {
        assert_eq!(s.w.part_pos(s.part(c, 0)), [k as f32 + 1.0, a as f32, 1.0], "piece {k} of {id:x} by {a} in pass {pass}");
    }
}

fn leave(s: &mut Stage, id: u32) {
    for c in pieces(s, id) {
        s.drop(c);
    }
    s.drop(id);
}

const ROOMY: Limits = Limits { kept: 1 << 24, kept_rows: 1 << 10, most: 1 << 26, most_rows: 1 << 12, in_use: 4, pass_rows: 8, pass_bytes: 1 << 14 };

/// How a piece fits is asked once, however many pieces are worn on one body.
#[test]
fn people_in_clothes_of_their_own_are_asked_for_once() {
    let people = if cfg!(miri) { 2 } else { 40 };
    let (mut s, body) = wardrobe(ROOMY, people, 1);
    let all: Vec<u32> = (0..people).map(|_| dressed(&mut s, body, None).0).collect();
    for pass in 1..if cfg!(miri) { 4 } else { 50 } {
        for &id in &all {
            play(&mut s, id, 0, pass);
        }
        assert_eq!((s.asked.len(), s.p.tracks.held().fits as usize), (people * PIECES + 1, people * PIECES + 1), "pass {pass}");
    }
    s.p.tracks.check();
}

/// Sixty people in twelve outfits for more than a minute, as the game has it; then the area is empty, and somebody new comes.
#[test]
fn a_crowd_that_stays_for_long_goes_on_moving() {
    let (people, looks, passes) = if cfg!(miri) { (2, 2, 3) } else { (60, 12, 4200) };
    let (mut s, body) = wardrobe(LIMITS, people, 2);
    let mut clothes = vec![];
    let all: Vec<u32> = (0..people)
        .map(|k| {
            let (id, first) = dressed(&mut s, body, clothes.get(k % looks).copied().filter(|_| k >= looks));
            clothes.push(first);
            id
        })
        .collect();
    for pass in 1..=passes {
        if pass == 1 || pass == passes {
            all.iter().for_each(|&id| play(&mut s, id, 0, pass));
            continue;
        }
        s.pass = pass;
        for &id in &all {
            s.w.flag(index(id), flag::POSE_OWED);
            s.pose(id, 0, 0.0, 1.0);
        }
    }
    assert_eq!((s.asked.len(), s.p.tracks.held().fits as usize), (looks * PIECES + 1, looks * PIECES + 1));
    all.into_iter().for_each(|id| leave(&mut s, id));
    let (late, _) = dressed(&mut s, body, None);
    play(&mut s, late, 1, passes + 1);
    play(&mut s, late, 0, passes + 2);
    assert_eq!(s.p.head.crammed, 0);
}

/// As many fits as there may be are too few for a crowd: all are posed all the same, and whoever comes when they have left.
#[test]
fn a_full_table_leaves_nobody_unposed() {
    let (people, looks) = if cfg!(miri) { (3, 3) } else { (60, 12) };
    let limits = Limits { kept_rows: 8, most_rows: if cfg!(miri) { 10 } else { 100 }, ..ROOMY };
    let (mut s, body) = wardrobe(limits, people, 2);
    let mut clothes = vec![];
    let all: Vec<u32> = (0..people)
        .map(|k| {
            let (id, first) = dressed(&mut s, body, clothes.get(k % looks).copied().filter(|_| k >= looks));
            clothes.push(first);
            id
        })
        .collect();
    let passes = if cfg!(miri) { 3 } else { 80 };
    for pass in 1..=passes {
        s.asked.clear();
        for &id in &all {
            play(&mut s, id, 0, pass);
        }
        s.p.tracks.check();
    }
    assert!(s.p.head.crammed > 0, "it was too small");
    all.into_iter().for_each(|id| leave(&mut s, id));
    let (late, _) = dressed(&mut s, body, None);
    play(&mut s, late, 1, passes + 1);
    // what nobody uses goes, a little in each pass
    let mut was = s.p.tracks.held().fits as usize;
    for pass in passes + 2..passes + 40 {
        play(&mut s, late, 1, pass);
        let now = s.p.tracks.held().fits as usize;
        assert!(was - now <= limits.pass_rows, "{was} then {now}");
        was = now;
    }
    s.p.tracks.check();
    assert!(was <= limits.kept_rows.max(PIECES + 1), "{was} are left");
}

/// An animation of its own for everybody, of some [`LARGE`] bytes.
fn choir(limits: Limits, people: usize) -> (Stage, Vec<u32>) {
    let mut s = Stage::within(limits, people + 1, people + 1);
    let m = s.chain(&[1]);
    let times: Vec<f32> = (0..LARGE / 64).map(|k| k as f32).collect();
    for a in 0..people {
        s.anims.push(vec![node(1, -1, vec![track(CTL_POSITION, 3, &times, &[a as f32 + 1.0, 0.0, 1.0].repeat(times.len()))])]);
    }
    let all = (0..people).map(|_| s.make(m)).collect();
    (s, all)
}
const LARGE: usize = 1 << 12;

fn sing(s: &mut Stage, all: &[u32], pass: u32) -> i64 {
    let had = s.p.tracks.held().stated;
    s.pass = pass;
    for (a, &id) in all.iter().enumerate() {
        s.pose(id, a, 0.0, 1.0);
        assert_eq!(s.w.part_pos(s.part(id, 0)), [a as f32 + 1.0, 0.0, 1.0]);
    }
    s.p.tracks.check();
    s.p.tracks.held().stated - had
}

/// What is played now is stated once although it is more than is kept; and goes when nobody plays it, no more of it in a pass than may.
#[test]
fn what_is_played_stays_and_goes_bit_by_bit_after() {
    let people = if cfg!(miri) { 6 } else { 60 };
    let (mut s, all) = choir(Limits { kept: 3 * LARGE, most: 1 << 24, pass_rows: 4, pass_bytes: 2 * LARGE, ..ROOMY }, people);
    assert_eq!((1..12).map(|pass| sing(&mut s, &all, pass)).collect::<Vec<_>>()[..3], [people as i64, 0, 0]);
    assert_eq!((s.p.tracks.held().anims, s.p.head.crammed), (people as i32, 0));
    let mut was = s.p.tracks.held().anims;
    for pass in 12..12 + people as u32 {
        assert_eq!(sing(&mut s, &all[..1], pass), 0, "who sings on is held");
        let now = s.p.tracks.held().anims;
        assert!((0..=2).contains(&(was - now)), "{was} then {now}");
        was = now;
    }
    assert!((s.p.tracks.held().bytes as usize) < 3 * LARGE);
}

/// When there is no room for all that is played, what does not fit is stated again and again, and nothing else.
#[test]
fn only_what_does_not_fit_is_stated_again() {
    let (people, room) = if cfg!(miri) { (6, 4) } else { (40, 30) };
    let (mut s, all) = choir(Limits { kept: LARGE, most: room * 5 * LARGE / 4, ..ROOMY }, people);
    let fit = {
        sing(&mut s, &all, 1);
        s.p.tracks.held().anims as i64
    };
    assert!(fit > 1 && fit < people as i64, "{fit} fit");
    let again: Vec<i64> = (2..12).map(|pass| sing(&mut s, &all, pass)).collect();
    assert!(again.iter().sum::<i64>() <= (people as i64 - fit + 1) * 11 && s.p.head.crammed > 0, "{again:?} of {people}, of which {fit} fit");
}

/// An animation that is only sampled is in use too, and one that is played with a fit that is there.
#[test]
fn whatever_is_looked_at_is_in_use() {
    let (mut s, all) = choir(Limits { kept: 2 * LARGE, most: 1 << 24, ..ROOMY }, 5);
    let sampled = s.state(0);
    let played = s.state(1);
    for pass in 1..40 {
        s.pass = pass;
        let (mut pos, mut rot, mut scale) = ([0.0; 3], [0.0; 4], 0.0);
        s.pose(all[1], 1, 0.0, 1.0);
        assert_eq!(s.p.sample::<Std>(sampled, 0, 0.0, 1.0, false, (&mut pos, &mut rot, &mut scale)), 1, "pass {pass}");
        // somebody else plays something else all the time
        let other = 2 + pass as usize % 3;
        s.pose(all[other], other, 0.0, 1.0);
        if pass % 5 == 0 {
            s.p.tracks.forget(s.stated[&other]);
        }
    }
    assert_eq!((s.stated[&0], s.stated[&1]), (sampled, played));
}

/// That an animation has nothing for a hat is asked once as well.
#[test]
fn a_piece_without_a_node_is_asked_for_once() {
    let (mut s, body) = wardrobe(ROOMY, 1, 1);
    let hat = s.chain(&[500, 9]);
    let (id, c) = (s.make(body), s.make(hat));
    s.wear(id, 1, c);
    for pass in 1..4 {
        s.pass = pass;
        s.w.flag(index(id), flag::POSE_OWED);
        s.pose(id, 0, 0.0, 1.0);
        assert_eq!((s.asked.len(), s.p.tracks.held().fits), (2, 2), "pass {pass}");
    }
}

/// Where every pass plays more that is new than a pass lets go at least, as much goes as comes.
#[test]
fn what_comes_and_goes_in_every_pass_does_not_pile_up() {
    let (mut s, all) = choir(Limits { kept: 3 * LARGE, most: 1 << 24, pass_rows: 1, pass_bytes: 1, ..ROOMY }, 60);
    for pass in 0..60 {
        s.pass = pass + 1;
        for k in 0..6 {
            let a = (pass as usize * 6 + k) % all.len();
            s.pose(all[a], a, 0.0, 1.0);
        }
        let held = s.p.tracks.held().anims;
        assert!(held <= 6 * (ROOMY.in_use as i32 + 1), "{held} in pass {pass}");
    }
    assert_eq!(s.p.head.crammed, 0);
}

/// Two play the same in one pass, and the second one's clothes are more than there is room for: what goes is what somebody else played before, and
/// not what the second is in the middle of, though the first had used it by then.
#[test]
fn what_the_second_one_plays_stays_for_all_of_their_pose() {
    let (mut s, body) = wardrobe(ROOMY, 3, 2);
    let (other, _) = dressed(&mut s, body, None);
    let (first, second) = (s.make(body), dressed(&mut s, body, None).0);
    play(&mut s, other, 1, 1);
    play(&mut s, first, 0, 1);
    let shared = s.stated[&0];
    s.p.tracks.limits.most = s.p.tracks.held().bytes as usize;
    play(&mut s, second, 0, 1);
    assert_eq!((s.stated[&0], s.p.tracks.anim(shared).is_some(), s.p.head.crammed > 0), (shared, true, true));
    assert_eq!(s.p.tracks.held().anims, 1, "the other's went");
    s.p.tracks.check();
}

/// In use is who was used in this pass or in one of the three before it, when that is four passes: in the fourth after it they go.
#[test]
fn what_is_kept_for_so_many_passes_goes_in_the_next() {
    let (mut s, all) = choir(Limits { kept: LARGE, most: 1 << 24, ..ROOMY }, 2);
    s.pass = 1;
    s.pose(all[0], 0, 0.0, 1.0);
    let held: Vec<i32> = (1..=ROOMY.in_use + 2)
        .map(|pass| {
            s.pass = pass;
            s.pose(all[1], 1, 0.0, 1.0);
            s.p.tracks.held().anims
        })
        .collect();
    assert_eq!(held, [2, 2, 2, 2, 1, 1]);
}
