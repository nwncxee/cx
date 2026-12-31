//! What the audit says of a session in which something went wrong.

use super::super::audit::{FRAMES, KINDS, NAMES};
use super::super::look::looks;
use super::*;
use run_flag::LOOP;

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

/// Who does nothing else turns the head only once something moves them. A look that ends is no such one: it has to come to its end.
#[test]
fn a_look_that_has_only_begun_waits() {
    let (mut t, _) = three();
    let (id, other) = (t.make([3.0, 0.0, 0.0], 2), t.make([4.0, 0.0, 0.0], 2));
    let (w, i) = (t.w(), index(id));
    t.s.active_remove(i);
    t.s.look_begin(&w, i, other, t.part_id(id, 1), t.part_id(other, 0), [60.0, 60.0, 0.0]);
    t.s.audit_all(&w);
    assert_eq!(t.audited(), NOTHING);
    t.s.rows[i].look |= looks::ENDING;
    t.s.audit_all(&w);
    assert_eq!(t.audited(), [(1, 1)]);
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
