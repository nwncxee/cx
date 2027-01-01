//! What the audit says of a session in which something went wrong.

use super::super::audit::{FRAMES, KINDS, NAMES};
use super::super::look::looks;
use super::*;
use run_flag::{ADD_IN, FADE_OUT, LOOP, NO_REUSE, QUEUED};

/// Three who play, one of them with its eyes on another.
fn three() -> (Town, [u32; 3]) {
    let mut t = Town::new(16, 64);
    let a = t.anim(1.0, 0.0, &[]);
    let all = [t.make([0.0; 3], 2), t.make([1.0, 0.0, 0.0], 2), t.make([2.0, 0.0, 0.0], 2)];
    for id in all {
        t.play(id, a, LOOP);
    }
    let (w, head, at) = (t.w(), t.part_id(all[0], 1), t.part_id(all[1], 0));
    t.s.look_begin(&w, index(all[0]), all[1], head, at, [60.0, 60.0, 0.0]);
    t.check();
    (t, all)
}

const NOTHING: [(usize, i32); 0] = [];

fn found(break_it: impl FnOnce(&mut Town, [usize; 3], [u32; 3])) -> Vec<(usize, i32)> {
    let (mut t, all) = three();
    break_it(&mut t, all.map(index), all);
    let w = t.w();
    t.s.audit_all(&w);
    t.audited()
}

#[test]
fn each_kind_is_found_and_no_other() {
    assert_eq!(found(|_, _, _| ()), NOTHING);
    assert_eq!(found(|t, _, all| t.x.drop(all[2])), [(0, 1)], "gone, and still plays");
    assert_eq!(found(|t, [_, b, _], _| t.s.active_remove(b)), [(1, 1)], "plays, and nobody steps it");
    assert_eq!(found(|t, [a, b, _], _| t.s.rows[a].active_at = t.s.rows[b].active_at), [(2, 1)]);
    assert_eq!(found(|t, [a, _, _], _| t.s.rows[a].active_at = 99), [(2, 1)]);
    assert_eq!(found(|t, [a, b, _], _| t.s.rows[a].block_at = t.s.rows[b].block_at), [(3, 1)]);
    assert_eq!(found(|t, [a, _, _], _| t.s.rows[a].run_n = 2), [(3, 1)]);
    assert_eq!(found(|t, [a, _, _], _| t.s.rows[a].run_n = 200), [(3, 1)]);
    assert_eq!(found(|t, _, _| t.s.clips.hold(0)), [(6, 1)], "a hold that nobody will ever let go");
    assert_eq!(found(|t, _, _| (0..3).for_each(|_| t.s.clips.let_go(0))), [(4, 3), (6, 3)]);
    assert_eq!(found(|t, [a, _, _], _| { let s = t.s.slot(a, 0); t.s.runs[s].clip = 77; }), [(4, 1)]);
    assert_eq!(found(|t, [a, _, _], _| t.s.looks[a].head = t.s.looks[a].at), [(5, 1)]);
    assert_eq!(found(|t, [a, _, _], _| (t.s.rows[a].look, t.s.looks[a].head) = (looks::ACTIVE, 0)), NOTHING, "one whose part is gone ends with the next step");
    assert_eq!(NAMES.len(), KINDS);
}

/// Every row is looked at once in a walk, and what it found is said after it, until the next one is over.
#[test]
fn a_walk_takes_all_rows_in_shares() {
    let (mut t, all) = three();
    for id in all {
        t.s.active_remove(index(id));
    }
    let w = t.w();
    for frame in 1..=2 * FRAMES {
        t.s.audit(&w);
        assert_eq!(t.audited(), if frame < FRAMES { vec![] } else { vec![(1, 3)] }, "frame {frame}");
        if frame == FRAMES + 1 {
            assert!(t.s.audited(KINDS).is_none());
        }
    }
    for id in all {
        t.s.active_add(index(id));
    }
    for _ in 0..FRAMES {
        t.s.audit(&w);
    }
    t.check();
}

/// A camera has a row as well, and nobody says that it is new: it does nothing that the one before it did.
#[test]
fn a_row_is_left_as_it_was_found() {
    let (mut t, all) = three();
    let (w, i) = (t.w(), index(all[2]));
    t.s.scanned(&w, i, true, true, 1);
    let r = &mut t.s.rows[i];
    (r.stitch, r.behaves, r.band, r.speed, r.speed_rate, r.vis_rate, r.held) = (1, 1, 3, 2.0, 1.0, 1.0, 0.5);
    t.drop(all[2]);
    let camera = t.x.make([0.0; 3], 0, false);
    assert_eq!(index(camera), i);
    t.check();
    let w = t.w();
    t.s.moved(&w, i);
    t.frame(FRAME);
    assert!(t.s.is_idle(&w, i) && t.s.rows[i].active_at == 0 && t.s.rows[i].speed == 1.0);
    t.check();
}

/// What is being told of is held by the telling as well, and that is no fault.
#[test]
fn a_walk_that_ends_in_the_middle_of_a_call() {
    let (mut t, all) = three();
    let b = t.anim(0.5, 0.0, &[0.25]);
    t.play(all[1], b, LOOP);
    t.game = Some(|t, h| {
        if let Heard::Event(..) = h {
            let w = t.w();
            t.s.audit_all(&w);
            assert_eq!(t.audited(), NOTHING);
            t.who.push(1);
        }
    });
    (0..40).for_each(|_| t.frame(FRAME));
    assert!(core::mem::take(&mut t.who).len() >= 2, "it passed its mark and began again");
    t.check();
}

/// A number below `n` of the session's own.
fn next(t: &mut Town, n: usize) -> usize {
    t.seed ^= t.seed << 13;
    t.seed ^= t.seed >> 17;
    t.seed ^= t.seed << 5;
    (t.seed >> 3) as usize % n
}

/// Somebody comes, goes, plays, looks at another, hurries, grows or is dressed in cloth; or a camera takes a row or leaves it.
fn anything(t: &mut Town) {
    let (n, what) = (t.who.len(), next(t, 16));
    if n < 4 || n < 10 && what == 0 {
        let camera = next(t, 4) == 0;
        let id = if camera { t.x.make([0.0; 3], 0, false) } else { t.make([n as f32, 0.0, 0.0], 2) };
        t.who.push(id);
        return;
    }
    let (k, b, a, flags) = (next(t, n), next(t, n), next(t, t.said.len()), [LOOP, 0, ADD_IN, ADD_IN | LOOP, QUEUED, FADE_OUT][next(t, 6)]);
    let (id, other, w) = (t.who[k], t.who[b], t.w());
    let i = index(id);
    let camera = w.x.obj_part_count(i) == 0;
    match what {
        1 => {
            t.who.swap_remove(k);
            if camera { t.x.drop(id) } else { t.drop(id) }
        }
        _ if camera => t.s.moved(&w, i),
        2 | 3 if w.x.obj_part_count(index(other)) != 0 => {
            let (head, at, far) = (t.part_id(id, 1), t.part_id(other, 0), next(t, 2) as f32 * 3.0);
            t.s.look_begin(&w, i, other, head, at, [60.0, 60.0, far]);
        }
        4 => t.s.look_end(&w, i),
        5 => {
            let to = next(t, 3) as f32;
            let r = &mut t.s.rows[i];
            (r.speed_to, r.speed_rate, r.vis_to, r.vis_rate) = (to, 1.0, to, 2.0);
            t.s.active_add(i);
        }
        6 => t.s.scanned(&w, i, a % 2 == 0, a % 3 == 0, 0),
        7 => t.stop(id),
        8 => t.acts(Act::Step(id, FRAME)),
        9 => t.x.goes(id, [k as f32, b as f32, 0.0]),
        10 if a == 0 => {
            for _ in 0..4 + next(t, MAX_RUNS) {
                t.play(id, b % t.said.len(), flags | NO_REUSE | [ADD_IN, QUEUED][b % 2]);
            }
        }
        _ => _ = t.play(id, a, flags),
    }
}

/// Of a sound session it says nothing, whatever happens in it and in the middle of what.
#[test]
fn a_sound_session_has_nothing_wrong_with_it() {
    let (seeds, frames) = if cfg!(miri) { (2, 12) } else { (200, 120) };
    let (mut full, mut long) = (0, 0);
    for seed in 1..=seeds {
        let mut t = Town::new(16, 64);
        t.seed = 0x9E37_79B9u32.wrapping_mul(seed);
        for k in 0..6 {
            t.anim(0.25 + k as f32 * 0.25, 0.125 * (k % 3) as f32, &[0.125]);
        }
        t.aim = Some((30.0, 10.0));
        t.game = Some(|t, h| {
            if matches!(h, Heard::Event(..) | Heard::Aim(_)) && t.deep < 2 && next(t, 4) == 0 {
                t.deep += 1;
                anything(t);
                t.deep -= 1;
            }
        });
        for _ in 0..frames {
            for _ in 0..next(&mut t, 4) {
                anything(&mut t);
            }
            let dt = [FRAME, 0.25, 0.0][next(&mut t, 3)];
            t.frame(dt);
            t.check();
        }
        (full, long) = (full + t.s.head.queue_full, long.max(t.s.runs.long.block_high));
    }
    assert!(cfg!(miri) || full > 100 && long > 2, "{full} made room, and {long} had more than eight");
}
