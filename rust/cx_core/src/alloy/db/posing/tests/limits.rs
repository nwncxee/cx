//! Many at once, in clothes of their own.

use super::*;

const PIECES: usize = if cfg!(miri) { 4 } else { 16 };

/// A body with a place for each piece, and `n` animations that lift the piece of each place, which begins at a node with a name of its own.
fn wardrobe(people: usize, n: usize) -> (Stage, u32) {
    let mut s = Stage::new(people * (PIECES + 1) + 2, 2 * (people + 1) * (3 * PIECES + 1));
    let body = s.chain(&(0..=PIECES as u32).collect::<Vec<_>>());
    for a in 0..n {
        let mut nodes = vec![node(0, -1, vec![])];
        nodes.extend((1..=PIECES).map(|k| node(k as u32, k as i32 - 1, vec![])));
        nodes.extend((1..=PIECES).map(|k| node(100 + k as u32, k as i32, vec![track(CTL_POSITION, 3, &[0.0], &[k as f32, a as f32, 1.0])])));
        s.anims.push(nodes);
    }
    (s, body)
}

/// Somebody in clothes that are models of their own.
fn dressed(s: &mut Stage, body: u32) -> u32 {
    let first = (1..=PIECES).map(|k| s.chain(&[100 + k as u32, 9])).min().expect("a piece");
    let id = s.make(body);
    for k in 0..PIECES {
        let c = s.make(first + k as u32);
        s.wear(id, k + 1, c);
    }
    id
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
    s.w.flag(index(id), flag::POSE_OWED);
    for c in pieces(s, id) {
        s.set(s.w.part_pos, s.part(c, 0), [0.0; 3]);
    }
    s.pose(id, a, 0.0, 1.0);
    for (k, c) in pieces(s, id).into_iter().rev().enumerate() {
        assert_eq!(s.w.part_pos(s.part(c, 0)), [k as f32 + 1.0, a as f32, 1.0], "piece {k} of {id:x} by {a} in pass {pass}");
    }
}

/// How a piece fits is asked once, however many pieces are worn on one body.
#[test]
fn people_in_clothes_of_their_own_are_asked_for_once() {
    let people = if cfg!(miri) { 2 } else { 5 };
    let (mut s, body) = wardrobe(people, 1);
    let all: Vec<u32> = (0..people).map(|_| dressed(&mut s, body)).collect();
    for pass in 1..if cfg!(miri) { 4 } else { 50 } {
        for &id in &all {
            play(&mut s, id, 0, pass);
        }
        assert_eq!((s.asked.len(), s.p.tracks.held().fits as usize), (people * PIECES + 1, people * PIECES + 1), "pass {pass}");
    }
    s.p.tracks.check();
}
