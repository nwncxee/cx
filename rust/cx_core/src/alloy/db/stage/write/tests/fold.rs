//! What the fold stages ahead of a pass, held to the full stage of the same part and to what it leaves to that.

use super::super::fold::Seated;
use super::*;

/// Slot 2 as C# names it.
fn seat(w: &World) -> Seated {
    Seated { slot: 2, maps: w.full.slots[2], feat: w.full.feat[2][0] as i32, ..Seated::default() }
}

/// Folds slot 2 in frame `frame`; `f` is given what C# would say.
fn fold(w: &mut World, frame: i32, f: impl FnOnce(&mut Seated)) -> Wrote {
    w.rest.frame = frame;
    let mut one = seat(w);
    f(&mut one);
    let p = w.pass();
    // SAFETY: a pass of this world, whose lists have room for one.
    unsafe { w.over().fold(&p, &one, 1) }
}

/// Folded in frames 1 and 2, as one that stands still is; what `f` changes then comes in frame 3.
fn then(f: impl FnOnce(&mut World)) -> (World, Wrote) {
    let mut w = world();
    let _ = stage_of(&w);
    fold(&mut w, 1, |_| ());
    assert_eq!(fold(&mut w, 2, |_| ()), Wrote::default(), "who stands still is not sent again");
    f(&mut w);
    let did = fold(&mut w, 3, |_| ());
    (w, did)
}

#[test]
fn a_new_seat_is_what_its_first_stage_would_make_it() {
    let (staged, _) = once(|_| ());
    let mut w = world();
    let _ = stage_of(&w);
    w.record[2].dissolve = 1.0;
    let did = fold(&mut w, 1, |_| ());
    assert_eq!(did, Wrote { dirty: 1, touched: 2, bounds: 2, boxes: 1, casts_on: 1, objects: 1, ..Wrote::default() });
    let (f, g) = (&w.full, &staged.full);
    assert_eq!((w.record[2], w.sphere[2]), (staged.record[2], staged.sphere[2]), "and no dissolve of whom it had");
    assert_eq!((f.world_box[2], f.cull_box[2], f.cast_sphere[2]), (g.world_box[2], g.cull_box[2], g.cast_sphere[2]));
    assert_eq!((f.cast_ok[2], f.cast_model[2], f.cast_moved_at[2], f.moved_at[2]), (1, at(3.0), 1, 1));
    assert_eq!((f.dirty[0], &f.touched[..2], &f.bounds[..2]), (2, &g.touched[2..4], &[2, 2][..]));
    let g = gate(&w, 2);
    assert_eq!((g.rec_gen.load(Relaxed), g.rec_enroll.load(Relaxed), g.rec_frame.load(Relaxed)), (11, 4, 1));
    assert_eq!((w.verdict[2], w.row[2], w.record[1]), (9, staged.row[1], Record::default()), "no rank and nobody else is written");
}

/// What moves under a matrix that does not is never culled by its sphere. Its box is that of its rest until a pass has staged it.
#[test]
fn who_is_posed_keeps_its_box_until_it_is_drawn() {
    let mut w = world();
    let mut stage = stage_of(&w);
    w.bone[2] = 0;
    fold(&mut w, 1, |_| ());
    assert_eq!((w.sphere[2], w.full.cull_box[2]), ([0.0, 0.0, 0.0, NEVER_CULL], [2.0, -2.0, -3.0, 9.0, 4.0, 2.0, 3.0, 0.0]));
    gate(&w, 2).rec_gen.store(0, Relaxed);
    go(&mut w, &mut stage, 1, |_| ());
    assert_eq!(w.full.cull_box[2], [1.0, 0.0, 0.0, 9.0, -1.0, 0.0, 0.0, 0.0]);
}

/// The fold writes the word that says so, so that no pass would measure it anew after.
#[test]
fn a_pose_that_begins_out_of_view_is_not_culled_by_its_rest() {
    let mut w = world();
    let mut stage = stage_of(&w);
    fold(&mut w, 1, |_| ());
    for (frame, bone, reach) in [(2, 64, NEVER_CULL), (4, -1, 2.0)] {
        w.bone[2] = bone;
        let did = fold(&mut w, frame, |_| ());
        assert_eq!((w.sphere[2][3], did.bounds > 0), (reach, true));
        go(&mut w, &mut stage, frame + 1, |_| ());
        assert_eq!(w.sphere[2][3], reach);
    }
}

#[test]
fn a_change_is_sent_with_what_hangs_on_it() {
    type Case = (&'static str, [i32; 3], fn(&mut World));
    // of the records, of the casters and of the bounds: how many entries
    let cases: [Case; 12] = [
        ("goes a step", [1, 1, 2], |w| w.full.world[3] = at(4.0)),
        ("goes less than its shadow is baked for", [1, 1, 2], |w| w.full.world[3] = at(3.005)),
        ("goes a hair", [0, 0, 0], |w| w.full.world[3] = at(3.00005)),
        ("fades and still casts", [1, 1, 0], |w| w.full.alpha[3] = 0.5),
        ("its tile fades and it still casts", [1, 1, 0], |w| w.full.fade[3] = 0.5),
        ("casts no more", [1, 2, 0], |w| w.full.alpha[3] = 0.0),
        ("glows", [1, 1, 0], |w| w.full.self_illum[3][2] = 0.9),
        ("another map", [1, 1, 0], |w| w.full.slots[2] = 4),
        ("explored", [1, 0, 0], |w| w.full.reveal[3] = 0.25),
        ("wet", [1, 0, 0], |w| (w.rest.any_wet, w.wet[3]) = (1, 64)),
        ("switched off", [0, 1, 0], |w| w.full.enabled[3] = 0),
        ("record of another epoch", [1, 1, 1], |w| w.rest.epoch = 12),
    ];
    for (what, lists, change) in cases.into_iter().step_by(EVERY) {
        let (_, did) = then(change);
        assert_eq!([did.dirty, did.touched, did.bounds], lists, "{what}");
    }
    let (w, _) = then(|w| (w.full.reveal[3], w.rest.any_wet, w.wet[3]) = (0.25, 1, 64));
    assert_eq!(w.record[2].ext[2], [7.0, 69.0, 8.0, 0.75]);
    // the box of what stands still is told apart, for whoever keeps such boxes
    let went = |flags: u16, x: f32| {
        let (w, _) = then(|w| (w.flags[3], w.full.world[3]) = (flags, at(x)));
        w.full.touched[0]
    };
    let slot = 2 << touch::SHIFT;
    assert_eq!([went(STATIC, 4.0), went(TILE, 4.0), went(0, 4.0), went(STATIC, 3.005)], [slot | touch::STILL_BOX, slot | touch::STILL_BOX, slot, slot]);
    // the pass says who dissolves, not the fold
    let (w, did) = then(|w| w.record[2].dissolve = 1.0);
    assert_eq!((w.record[2].dissolve, did.dirty), (1.0, 0));
}

#[test]
fn a_mover_folded_and_staged_in_one_frame_keeps_one_past() {
    let mut w = world();
    let mut stage = stage_of(&w);
    fold(&mut w, 1, |_| ());
    w.full.world[3] = at(3.005);
    fold(&mut w, 2, |_| ());
    let f = &w.full;
    assert_eq!((w.record[2].model, w.record[2].prev), (at(3.005), at(3.0)));
    assert_eq!((f.moved_at[2], f.cast_moved_at[2], f.cast_model[2]), (2, 1, at(3.0)));
    w.full.world[3] = at(3.012);
    fold(&mut w, 2, |_| ());
    assert_eq!((w.record[2].prev, w.full.cast_model[2], w.full.cast_moved_at[2]), (at(3.0), at(3.012), 2), "it crept a step");
    go(&mut w, &mut stage, 2, |_| ());
    assert_eq!((w.record[2].model, w.record[2].prev, w.row[2].moved), (at(3.012), at(3.0), 1));
    // handed on where it stood, it has no past, and its shadow is baked anew
    w.full.world[3] = at(3.016);
    gate(&w, 2).enroll.store(5, Relaxed);
    let did = fold(&mut w, 3, |_| ());
    assert_eq!((w.record[2].prev, w.full.cast_model[2], w.full.cast_moved_at[2]), (at(3.016), at(3.016), 3));
    assert_eq!((did.objects, gate(&w, 2).rec_enroll.load(Relaxed)), (1, 5));
}

/// Fifty units in a frame is a jump, not a step. The pass after the fold sees the record where it is by then, and cannot tell.
#[test]
fn who_is_sent_far_has_no_past_whoever_stages_it_first() {
    for (far, past) in [(49.0, 3.0), (51.0, 54.0), (300.0, 303.0)] {
        let mut w = world();
        let mut stage = stage_of(&w);
        fold(&mut w, 1, |_| ());
        go(&mut w, &mut stage, 1, |_| ());
        w.full.world[3] = at(3.0 + far);
        fold(&mut w, 2, |_| ());
        go(&mut w, &mut stage, 2, |_| ());
        assert_eq!((w.record[2].model, w.record[2].prev), (at(3.0 + far), at(past)), "{far} in one frame");
        // it moved, whatever is said of its past: its shadow goes with it
        assert_eq!((w.full.moved_at[2], w.full.cast_moved_at[2], w.full.cast_model[2]), (2, 2, at(3.0 + far)));
        // a step more in the same frame is told from where it came down, and one of the next from where it stood last
        w.full.world[3] = at(4.0 + far);
        fold(&mut w, 2, |_| ());
        assert_eq!(w.record[2].prev, at(past), "{far} and a step in one frame");
        w.full.world[3] = at(5.0 + far);
        fold(&mut w, 3, |_| ());
        go(&mut w, &mut stage, 3, |_| ());
        assert_eq!(w.record[2].prev, at(4.0 + far));
    }
}

/// A mill's wheel turns by 0.003 a frame: each turn is under the step, the fourth 0.012 off what was baked.
#[test]
fn a_slow_turn_is_baked_again_once_it_adds_up() {
    let mut w = world();
    let _ = stage_of(&w);
    let turned = |by: f32| {
        let mut m = at(3.0);
        // the sine and the cosine of so small a turn
        (m[0], m[1], m[4], m[5]) = (1.0 - by * by / 2.0, by, -by, 1.0 - by * by / 2.0);
        m
    };
    fold(&mut w, 1, |_| ());
    let mut baked = vec![];
    for n in 1..=5 {
        w.full.world[3] = turned(0.003 * n as f32);
        fold(&mut w, 1 + n, |_| ());
        baked.push(w.full.cast_moved_at[2]);
    }
    assert_eq!(baked, [1, 1, 1, 5, 5]);
}

/// Its shadow is as thick as its alpha, and is baked for each step of a fade; but not for one that was not there, which cast nothing, nor
/// while its tile fades before the camera, which leaves the shadow as it is.
#[test]
fn who_fades_is_baked_as_one_that_moves() {
    let steps = |by: fn(&mut World, f32), to: [f32; 5]| {
        let mut w = world();
        let mut stage = stage_of(&w);
        fold(&mut w, 1, |_| ());
        go(&mut w, &mut stage, 1, |_| ());
        // in every other frame by the fold, and in the others by the stage alone
        let mut at = vec![];
        for (n, to) in (2..).zip(to) {
            by(&mut w, to);
            if n % 2 == 0 {
                fold(&mut w, n, |_| ());
            }
            go(&mut w, &mut stage, n, |_| ());
            at.push(w.full.cast_moved_at[2] == n);
        }
        at
    };
    let alpha = |w: &mut World, to: f32| w.full.alpha[3] = to;
    assert_eq!(steps(alpha, [0.9, 0.8, 0.8, 0.9, 1.0]), [true, true, false, true, true]);
    assert_eq!(steps(alpha, [0.0, 0.5, 0.6, 0.0, 1.0]), [true, false, true, true, false]);
    assert_eq!(steps(|w, to| w.full.fade[3] = to, [0.9, 0.8, 0.9, 1.0, 1.0]), [false; 5]);
}

/// The mast of a harbour's ship, whose box lies off its node, one and a half times as large and turned about two axes. By hand: the
/// box's diagonal is sqrt(1 + 0.64 + 82.81) = 9.1897, so half of it is 6.892 at that size, and the 12.21 about the node are 18.315.
#[test]
fn a_caster_reaches_as_far_as_its_box_and_its_rig() {
    let (lo, hi) = ([-0.5, -2.5, 3.2], [0.5, -1.7, 12.3]);
    // cosine and sine of 0.6435 and of 0.9273
    let (c, s, d, e) = (0.8, 0.6, 0.6, 0.8);
    let turn = [[c, s, 0.0], [-s * d, c * d, e], [s * e, -c * e, d]].map(|r: [f32; 3]| r.map(|v| v * 1.5));
    let [x, y, z] = turn;
    let model = [x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, 40.0, 7.0, -3.0, 1.0];
    let reach = |flags: u16, bone: i32, half: f32| {
        let mut w = world();
        let _ = stage_of(&w);
        recipe(&w, flags, [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]], 5);
        let f = &mut w.full;
        (f.middle[0][2], f.middle[1][2], f.middle[2][2], f.box_radius[2]) = (0.0, -2.1, 7.75, half);
        (f.centre[0][2], f.centre[1][2], f.centre[2][2], f.radius[2]) = (0.0, 0.0, 0.0, 12.21);
        (f.world[3], w.bone[2]) = (model, bone);
        fold(&mut w, 1, |t| t.slack = 4.0);
        (w.full.cast_sphere[2], w.full.cast_slack[2], w.sphere[2][3])
    };
    let is = |a: f32, b: f32| assert!((a - b).abs() < 1e-2, "{a}, not {b}");
    let ([x, y, z, r], slack, own) = reach(0, -1, 9.1897 / 2.0);
    is(r, 6.892);
    is(own, 18.315);
    assert_eq!(slack, 0.0);
    for k in 0..8 {
        let p: [f32; 3] = core::array::from_fn(|a| if k >> a & 1 != 0 { hi[a] } else { lo[a] });
        let q = [0, 1, 2].map(|a| p[0] * model[a] + p[1] * model[4 + a] + p[2] * model[8 + a] + model[12 + a]);
        let far = sqrt((q[0] - x) * (q[0] - x) + (q[1] - y) * (q[1] - y) + (q[2] - z) * (q[2] - z));
        assert!(far <= r * 1.0001, "corner {k} is {far} off, and it reaches {r}");
    }
    // a skin's limbs reach 2 past its box, a rigged cloth as far as its cage lets it, at its size; it is framed without either
    let (s, slack, own) = reach(SKINNED, 0, 9.1897 / 2.0);
    is(s[3], 8.892);
    is(s[3] - slack, 6.892);
    assert_eq!(own, NEVER_CULL);
    let (s, slack, _) = reach(SKINNED | DANGLY, 0, 9.1897 / 2.0);
    is(s[3], 12.892);
    is(slack, 6.0);
    // no box at all: as far as a tile is wide
    assert_eq!(reach(0, -1, 0.0).0[3], 7.1);
}

#[test]
fn bare_glass_takes_no_shadow() {
    let bit = |cls: u8, alpha: f32, tint: f32, lit: u8, bare: bool| {
        let mut w = world();
        let _ = stage_of(&w);
        (w.full.cls[2], w.full.alpha[3], w.full.tint[3][3], w.lit[2]) = (cls, alpha, tint, lit);
        fold(&mut w, 1, |t| t.facts = if bare { facts::BARE } else { 0 });
        w.record[2].slots as i32 & NO_SHADOW_BIT != 0
    };
    assert!(bit(BLENDED, 1.0, 1.0, 1, true));
    // what fades is drawn as glass, whoever fades it
    assert!(bit(OPAQUE, 0.5, 1.0, 1, true) && bit(CUTOUT, 1.0, 0.5, 1, true));
    assert!(!bit(OPAQUE, 1.0, 1.0, 1, true) && !bit(CUTOUT, 1.0, 1.0, 1, true) && !bit(BLENDED, 1.0, 1.0, 1, false));
    assert!(!bit(BLENDED, 1.0, 1.0, 0, true) && !bit(3, 0.5, 1.0, 1, true));
}

/// Whoever is out of view is asked whether it casts when something that decides it changes, and only then.
#[test]
fn whether_it_casts_is_asked_when_its_key_changes() {
    const ALWAYS: u32 = 1 << 14 | 0b1_1111 | 1 << 9 | 1 << 10 | 2 << 7;
    let (w, _) = then(|_| ());
    assert_eq!((w.full.cast_key[2], w.full.cast_ok[2]), (ALWAYS, 1));
    // no key of its own: nobody asks
    let (w, did) = then(|w| w.full.cast_ok[2] = 0);
    assert_eq!((w.full.cast_ok[2], did.touched), (0, 0));
    // but of whoever is new in the seat, though all that decides it is as it was
    let (w, did) = then(|w| {
        w.full.cast_ok[2] = 0;
        gate(w, 2).enroll.store(5, Relaxed);
    });
    assert_eq!((w.full.cast_key[2], w.full.cast_ok[2], did.casts_on), (ALWAYS, 1, 1));
    type Case = (&'static str, u32, bool, fn(&mut World));
    let cases: [Case; 16] = [
        ("of a panel", ALWAYS ^ 1, false, |w| w.full.is_world.fill(0)),
        ("opted out", ALWAYS ^ 1 << 1, false, |w| w.flags[3] |= NO_SHADOW),
        ("of the sky", ALWAYS ^ 1 << 1, false, |w| w.flags[3] |= SKY),
        ("hidden", ALWAYS ^ 1 << 2, false, |w| w.full.visible[3] = 0),
        ("switched off", ALWAYS ^ 1 << 3, false, |w| w.full.enabled[3] = 0),
        ("merged", ALWAYS ^ 1 << 4, false, |w| w.full.merged[3] = 1),
        ("of a tile that fades in", ALWAYS ^ 1 << 5, true, |w| w.full.fade[3] = 0.5),
        ("of nobody seen", ALWAYS ^ 1 << 6 ^ 2 << 7, false, |w| w.full.tint[3][3] = 0.0),
        ("not to be seen", ALWAYS ^ 2 << 7, false, |w| w.full.alpha[3] = 0.0),
        ("half seen", ALWAYS ^ 3 << 7, true, |w| w.full.alpha[3] = 0.5),
        ("another level's", ALWAYS ^ 1 << 9, false, |w| (w.full.lod_tree[3], w.full.lod_shown[3]) = (2, 0)),
        ("the level's that is shown", ALWAYS, true, |w| (w.full.lod_tree[3], w.full.lod_shown[3]) = (2, 1)),
        ("glass", ALWAYS ^ 3 << 10, true, |w| w.full.cls[2] = BLENDED),
        ("posed", ALWAYS ^ 1 << 13, true, |w| w.bone[2] = 64),
        ("posed glass", ALWAYS ^ 1 << 13 ^ 3 << 10, false, |w| (w.bone[2], w.full.cls[2]) = (64, BLENDED)),
        ("on the ground", ALWAYS ^ 1 << 16, false, |w| w.full.decal[2] = 1),
    ];
    for (what, key, casts, change) in cases.into_iter().step_by(EVERY) {
        let (w, _) = then(change);
        assert_eq!((w.full.cast_key[2], w.full.cast_ok[2] != 0), (key, casts), "{what}");
    }
    // a posed glass whose content pair casts for it does
    let mut w = world();
    let _ = stage_of(&w);
    (w.bone[2], w.full.cls[2]) = (64, BLENDED);
    fold(&mut w, 1, |t| t.facts = facts::CASTS);
    assert_eq!((w.full.cast_key[2], w.full.cast_ok[2]), (ALWAYS ^ 1 << 13 ^ 3 << 10 | 1 << 15, 1));
    // who is gone, and has only its seat still, casts nothing
    w.full.cast_key[2] = 0;
    let did = fold(&mut w, 2, |t| t.facts = facts::CASTS | facts::GONE);
    assert_eq!((w.full.cast_ok[2], did.casts_off, w.full.touched[did.touched as usize - 1]), (0, 1, 2 << touch::SHIFT | touch::FLIPPED));
}

#[test]
fn a_run_is_done_in_order_and_seats_there_are_not_are_left_out() {
    let mut w = world();
    let _ = stage_of(&w);
    w.rest.frame = 1;
    let of = |slot: i32| Seated { slot, ..Seated::default() };
    let all = [of(3), of(-1), of(N as i32), of(i32::MAX), of(0), of(2), of(0)];
    let p = w.pass();
    // SAFETY: a pass of this world; three of them are written, and the last has nothing to say.
    let did = unsafe { w.over().fold(&p, all.as_ptr(), all.len()) };
    assert_eq!((did.dirty, &w.full.dirty[..4]), (3, &[3, 0, 2, -1][..]));
    // SAFETY: as above, and nothing is read.
    let did = unsafe { w.over().fold(&p, core::ptr::null(), 0) };
    assert_eq!(did, Wrote::default());
}
