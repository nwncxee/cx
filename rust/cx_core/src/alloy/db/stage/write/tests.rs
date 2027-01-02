use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::AtomicUsize;

use super::super::Params;
use super::super::tests::{EVERY, N, World, at};
use super::*;
use crate::alloy::db::arena::layout::Fmt;
use crate::alloy::db::recipe_class::GLASS;
use crate::alloy::renderer_batches::{FEAT_W_SHEET_BIT, FEAT_W_SNOW_STEP, SNOW_LESS_SHIFT};

mod churn;
mod fold;

const LIT: [f32; 3] = [0.5, 0.25, 0.125];

/// A world whose slot 2 (part 3, object 3) is to be staged in full: a crate on a tile's edge, of range 5.
fn world() -> World {
    let mut w = World::new();
    for i in 0..N {
        w.record[i] = Record::default();
        w.params[i] = Params {
            specularity: 0.1,
            roughness: 0.2,
            metallicness: 0.3,
            slot_flags: 1 << 9,
            custom: [1.0, 2.0, 3.0, 4.0],
            ext: [[5.0; 4], [6.0; 4], [7.0, 5.0, 8.0, 9.0]],
            displacement: [0.01, 0.02],
            glass: [[0.9, 0.0, 0.04, 2.0], [0.1, 0.2, 0.3, 1.0]],
            look: [[0.0; 4], [0.0, 0.0, 0.0, 3.0], [0.0; 4], [0.0; 4]],
        };
    }
    recipe(&w, 0, [-1.0, -2.0, -3.0, 1.0, 2.0, 3.0], 5);
    seen(&w, Seen { id: 5, count: [36, 18, 6], first: [12, 100, 200], fmt: Fmt::StaticUv, ..Seen::default() });
    w.full.self_illum[3] = [0.1, 0.2, 0.3];
    (0..N).for_each(|i| gate(&w, i).enroll.store(4, Relaxed));
    w
}

/// Recipe 1, which every slot draws.
fn recipe(w: &World, flags: u16, bounds: [f32; 6], range: i32) {
    let r = w.full.recipes.lent().view();
    // SAFETY: a recipe of the table.
    unsafe {
        (*r.flags.add(1)).store(flags, Relaxed);
        (*r.range.add(1)).store(range, Relaxed);
        for (k, v) in bounds.into_iter().enumerate() {
            (&*r.bounds.add(1))[k].store(v.to_bits(), Relaxed);
        }
        for (k, v) in LIT.into_iter().enumerate() {
            (&*r.ambient.add(1))[k].store(v.to_bits(), Relaxed);
            (&*r.diffuse.add(1))[k].store((2.0 * v).to_bits(), Relaxed);
        }
    }
}

fn seen(w: &World, v: Seen) {
    w.full.arena.row_made(5).write(&v);
}

/// A stage of slots whose records are nobody's yet.
fn stage_of(w: &World) -> Stage {
    let stage = w.stage();
    (0..N).for_each(|i| gate(w, i).rec_gen.store(0, Relaxed));
    stage
}

/// Stages slot 2 in full in frame `frame`, and says what was written. `f` is given what C# would say.
fn go(w: &mut World, stage: &mut Stage, frame: i32, f: impl FnOnce(&mut Todo)) -> Wrote {
    w.rest.frame = frame;
    let mut t = Todo { rank: 2, ..Todo::default() };
    f(&mut t);
    w.full.todo[1] = t;
    let p = w.pass();
    w.lend(stage);
    // SAFETY: a pass of this world.
    unsafe { stage.write(&p, 1, 1) }
}

/// One stage of slot 2 in a world of its own, changed by `f` first.
fn once(f: impl FnOnce(&mut World)) -> (World, Wrote) {
    let mut w = world();
    f(&mut w);
    let mut stage = stage_of(&w);
    let did = go(&mut w, &mut stage, 1, |_| ());
    (w, did)
}

/// Staged in frame 1 and again in 2, as one that stands still is; what `f` changes then comes in frame 3.
fn then(f: impl FnOnce(&mut World)) -> (World, Wrote) {
    let mut w = world();
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |_| ());
    let did = go(&mut w, &mut stage, 2, |_| ());
    assert_eq!((did.stable, did.dirty, did.touched, did.bounds), (1, 0, 0, 0), "who stands still is not sent again");
    f(&mut w);
    let did = go(&mut w, &mut stage, 3, |_| ());
    (w, did)
}

#[test]
fn a_new_part_has_every_word_written() {
    let (w, did) = once(|_| ());
    let want = Record {
        model: at(3.0),
        prev: at(3.0),
        cos: 0.5,
        sin: 0.25,
        dissolve: 0.0,
        alpha: 1.0,
        ambient: [0.5, 0.25, 0.125, 0.01],
        diffuse: [1.0, 0.5, 0.25, 0.02],
        emissive: [0.1, 0.2, 0.3, 0.0],
        pbr: [0.1, 0.2, 0.3],
        slots: (6 | 1 << 9) as f32,
        custom: [1.0, 2.0, 3.0, 4.0],
        feat: [0.0, -1.0, 3.0, 2.0],
        ext: [[5.0, 5.0, 1.0, 5.0], [6.0; 4], [7.0, 5.0, 8.0, 0.0]],
    };
    assert_eq!(w.record[2], want);
    let f = &w.full;
    assert_eq!(f.world_box[2], SceneBox { min_x: 2.0, min_y: -2.0, min_z: -3.0, max_x: 4.0, max_y: 2.0, max_z: 3.0 });
    assert_eq!(f.cull_box[2], [2.0, -2.0, -3.0, 9.0, 4.0, 2.0, 3.0, 1.0], "with the tag of small clutter");
    assert_eq!((w.sphere[2], f.cast_sphere[2], f.cast_slack[2]), ([3.0, 1.0, 0.0, 2.0], [3.0, 0.0, 1.0, 3.0], 0.0));
    assert_eq!((f.cast_model[2], f.cast_moved_at[2], f.moved_at[2]), (at(3.0), 1, 1));
    assert_eq!((f.cast_ok[2], f.cast_faded[2], f.fading[2], f.cast_key[2]), (1, 0, 0, 0));
    let row = Row {
        slot: 2,
        entry: 42,
        index_count: 36,
        base_vertex: 100,
        vao: Fmt::StaticUv as i32,
        item: 3,
        tid: 72,
        slots: 6,
        level: 2,
        range: 5,
        index_at: 24,
        index_at1: 200,
        index_count1: 18,
        index_at2: 400,
        index_count2: 6,
        mode: 4,
        cls: 1,
        src: 4,
        dst: 5,
        lit: 1,
        has_gob: 1,
        moved: 1,
        precomputed: 1,
        kind: 3,
        ..Row::default()
    };
    // the sphere's middle is 3.3 off the eye, 600 pixels wide: the first level
    assert_eq!(w.row[2], Row { level: 0, ..row });
    assert_eq!((w.verdict[2], w.drawn[2]), (STAGED, 0));
    let lists = (&f.dirty[2..4], &f.touched[2..4], &f.bounds[2..4]);
    assert_eq!(lists, (&[2, -1][..], &[2 << touch::SHIFT, 2 << touch::SHIFT | touch::FLIPPED | touch::CASTS][..], &[2, 2][..]));
    let counts = Wrote { dirty: 1, touched: 2, bounds: 2, moved: 1, boxes: 1, casts_on: 1, objects: 1, ..Wrote::default() };
    assert_eq!(did, counts);
    // nobody else's
    assert_eq!((w.record[1], w.verdict[1], f.dirty[0], f.dirty[4]), (Record::default(), 9, -1, -1));
}

#[test]
fn who_stands_still_settles_and_who_does_not_does_not() {
    let settled = |change: fn(&mut World), f: fn(&mut Todo)| {
        let mut w = world();
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        // SAFETY: a slot of the stage.
        assert_eq!(unsafe { (*stage.settled().add(2)).valid }, 0, "who was written has no row to keep");
        change(&mut w);
        go(&mut w, &mut stage, 2, f);
        // SAFETY: as above.
        let s = unsafe { &*stage.settled().add(2) };
        let same = (s.part_clock, s.object_clock, s.epoch, s.enroll, s.part, s.composed, s.level_epoch, s.cls, s.dissolves);
        (s.valid != 0).then(|| {
            assert_eq!((same, s.row.0), ((50, 60, 11, 4, 3, 6, 4, 1, 0), w.row[2]));
            s.ground
        })
    };
    assert_eq!(settled(|_| (), |_| ()), Some(0));
    assert_eq!(settled(|_| (), |t| t.facts = facts::GROUND), Some(1));
    assert_eq!(settled(|_| (), |t| t.facts = facts::RESTATED), None);
    let out: [fn(&mut World); 10] = [
        |w| w.full.alpha[3] = 0.5,
        |w| w.unseen[3].on = 1,
        |w| (w.unseen[1].on, w.root[3]) = (1, w.root[1]),
        |w| (w.rest.any_bobs, w.bobs[3]) = (1, 1),
        |w| (w.rest.any_bobs, w.bobs[1], w.root[3]) = (1, 1, w.root[1]),
        |w| (w.rest.any_bobs, w.bobs[3], w.root[3]) = (1, 1, w.root[1]),
        |w| w.bone[2] = 0,
        |w| (w.full.dangly_at[2], w.full.dangly_frame) = (2, 2),
        |w| w.textures[2] = 0,
        |w| w.full.world[3] = at(3.5),
    ];
    for (k, f) in out.into_iter().enumerate() {
        assert_eq!(settled(f, |_| ()), None, "case {k}");
    }
    // whoever a rig or the solver moves asks each frame, though nothing of it was written
    for swings in [false, true] {
        let mut w = world();
        let mut stage = stage_of(&w);
        w.bone[2] = if swings { -1 } else { 0 };
        for frame in 1..4 {
            if swings {
                (w.full.dangly_at[2], w.full.dangly_frame) = (frame, frame);
            }
            go(&mut w, &mut stage, frame, |_| ());
        }
        // SAFETY: a slot of the stage.
        let kept = unsafe { (*stage.settled().add(2)).valid };
        assert_eq!((w.row[2].posed, w.row[2].dangly, kept), (u8::from(!swings), swings.into(), 0));
    }
    // the row it keeps is the one its share gives it again
    let mut w = world();
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |_| ());
    go(&mut w, &mut stage, 2, |_| ());
    let row = core::mem::take(&mut w.row[2]);
    w.rest.frame = 3;
    let p = w.pass();
    w.lend(&mut stage);
    // SAFETY: a pass of this world.
    unsafe { stage.share(&p, 0, 1) };
    assert_eq!(w.row[2], row);
}

/// The fold wrote the record first in this frame, over less than a step: the place stays, and the new one is its past. The stage has
/// nothing to write then, and no other frame would, had the part settled so.
#[test]
fn who_has_a_step_to_forget_does_not_settle() {
    let mut w = world();
    let mut stage = stage_of(&w);
    // SAFETY: a slot of the stage.
    let kept = |stage: &Stage| unsafe { (*stage.settled().add(2)).valid };
    go(&mut w, &mut stage, 1, |_| ());
    w.record[2].prev = at(3.00005);
    gate(&w, 2).rec_frame.store(2, Relaxed);
    assert_eq!((go(&mut w, &mut stage, 2, |_| ()).stable, kept(&stage)), (1, 0));
    assert_eq!((go(&mut w, &mut stage, 3, |_| ()).other, kept(&stage)), (1, 0));
    assert_eq!(w.record[2].prev, w.record[2].model);
    assert_eq!((go(&mut w, &mut stage, 4, |_| ()).stable, kept(&stage)), (1, 1));
}

#[test]
fn a_mover_keeps_where_it_was() {
    let (mut w, did) = then(|w| w.full.world[3] = at(3.005));
    assert_eq!((w.record[2].model, w.record[2].prev), (at(3.005), at(3.0)));
    assert_eq!((did.moved, did.other, w.full.moved_at[2]), (1, 0, 3));
    assert_eq!((w.full.cast_model[2], w.full.cast_moved_at[2]), (at(3.0), 1), "less than its shadow is baked again for");
    // again in the same frame: the last place stays the last frame's. It has crept a step by then
    let mut stage = w.stage();
    w.full.world[3] = at(3.012);
    go(&mut w, &mut stage, 3, |_| ());
    assert_eq!((w.record[2].model, w.record[2].prev), (at(3.012), at(3.0)));
    assert_eq!((w.full.cast_model[2], w.full.cast_moved_at[2]), (at(3.012), 3));
    // and in the next frame, where the last left it
    w.full.world[3] = at(3.024);
    go(&mut w, &mut stage, 4, |_| ());
    assert_eq!((w.record[2].model, w.record[2].prev), (at(3.024), at(3.012)));
    w.full.world[3] = at(3.012);
    go(&mut w, &mut stage, 5, |_| ());
    // it stops: sent once more, with no step in it
    let did = go(&mut w, &mut stage, 6, |_| ());
    assert_eq!((w.record[2].prev, did.other, did.moved), (at(3.012), 1, 0));
    assert_eq!(go(&mut w, &mut stage, 7, |_| ()).stable, 1);
    // a hair is no move, and a jump has no past
    w.full.world[3] = at(3.01205);
    assert_eq!(go(&mut w, &mut stage, 8, |_| ()).stable, 1);
    w.full.world[3] = at(60.0);
    go(&mut w, &mut stage, 9, |_| ());
    assert_eq!((w.record[2].model, w.record[2].prev), (at(60.0), at(60.0)));
    // a matrix that is no numbers is written as it is, and leaves the box where it was
    let held = w.full.world_box[2];
    w.full.world[3][12] = f32::NAN;
    go(&mut w, &mut stage, 10, |_| ());
    assert!(w.record[2].model[12].is_nan() && w.sphere[2][0].is_nan());
    assert_eq!((w.full.world_box[2], w.full.cull_box[2][0], w.full.cull_box[2][4]), (held, held.min_x, held.max_x));
}

#[test]
fn every_word_a_frame_changes_is_written_and_told() {
    type Case = (&'static str, u32, fn(&mut World));
    let cases: [Case; 13] = [
        ("moved", why::MODEL, |w| w.full.world[3] = at(4.0)),
        ("dissolves", why::DISSOLVE, |w| w.dissolves[2] = 1),
        ("its own alpha", why::ALPHA, |w| w.full.alpha[3] = 0.5),
        ("the tile's fade", why::ALPHA | why::DISSOLVE, |w| w.full.fade[3] = 0.5),
        ("the object's", why::ALPHA, |w| w.full.tint[3][3] = 0.5),
        ("a tint", why::AMBIENT | why::DIFFUSE, |w| w.full.tint[3][1] = 0.5),
        ("glows", why::EMISSIVE, |w| w.full.self_illum[3][2] = 0.9),
        ("lit up", why::EMISSIVE, |w| w.full.emissive[3][0] = 0.9),
        ("another map", why::SLOTS, |w| w.full.slots[2] = 4),
        ("posed", why::FEAT, |w| w.bone[2] = 64),
        ("record of another epoch", why::STALE, |w| w.rest.epoch = 12),
        ("explored", why::REVEAL, |w| w.full.reveal[3] = 0.25),
        ("wet", why::WET, |w| (w.rest.any_wet, w.wet[3]) = (1, 64)),
    ];
    for (what, bit, change) in cases.into_iter().step_by(EVERY) {
        for track in [0, 1] {
            let (w, did) = then(|w| {
                w.full.track = track;
                change(w);
            });
            assert_eq!((did.dirty, did.stable), (1, 0), "{what}");
            assert_eq!(w.full.todo[1].why, if track == 1 { bit } else { 0 }, "{what}");
            let shown = track == 1 && bit & (why::MODEL | why::STALE) == 0;
            assert_eq!((did.sample, did.sample_why), if shown { (3, bit) } else { (0, 0) }, "{what}");
            assert_eq!(did.moved, i32::from(bit == why::MODEL), "{what}");
        }
    }
    // a slot that was handed on has nothing of whom it had
    let (w, did) = then(|w| {
        gate(w, 2).enroll.store(5, Relaxed);
        w.params[2].roughness = 0.75;
    });
    assert_eq!((did.dirty, did.other, w.record[2].pbr[1]), (1, 1, 0.75));
    assert_eq!((gate(&w, 2).rec_enroll.load(Relaxed), w.full.cast_moved_at[2]), (5, 3));
    let (w, did) = then(|w| (w.full.track, w.full.alpha[3], w.full.tint[3][0]) = (1, 0.5, 0.5));
    let was = Glimpse { alpha: 1.0, ambient: LIT, diffuse: 1.0, emissive: 0.1, slots: 518.0 };
    let now = Glimpse { alpha: 0.5, ambient: [0.25, 0.25, 0.125], diffuse: 0.5, ..was };
    assert_eq!((did.before, did.after, w.record[2].alpha), (was, now, 0.5));
    let (w, _) = then(|w| (w.full.reveal[3], w.rest.any_wet, w.wet[3]) = (0.25, 1, 64));
    assert_eq!(w.record[2].ext[2], [7.0, 69.0, 8.0, 0.75], "the material's low bits stay under the water");
    // an unlit part has no colours, no slots and no water
    let (w, _) = once(|w| (w.lit[2], w.rest.any_wet, w.wet[3]) = (0, 1, 64));
    let r = w.record[2];
    assert_eq!((r.ambient, r.emissive, r.slots, r.pbr, r.ext[2]), ([0.0; 4], [0.0; 4], 0.0, [0.0; 3], [0.0; 4]));
    // but whether it reflects, with the map it does, and none of its other bits; a content pair takes the mask its own way
    let reflects = |feat: f32, slots: i32| once(|w| (w.lit[2], w.full.slots[2], w.full.feat[2][0]) = (0, slots, feat)).0.record[2].slots;
    assert_eq!([reflects(0.0, 64 | 32 | 6), reflects(0.0, 64 | 6), reflects(0.0, 32 | 6)], [96.0, 64.0, 0.0]);
    let (w, did) = then(|w| (w.lit[2], w.full.track, w.full.slots[2]) = (0, 1, 64));
    assert_eq!((w.record[2].slots, did.dirty, w.full.todo[1].why), (64.0, 1, why::SLOTS), "and is told when that moves");
    // a settled part's audit tells of itself whether anybody asked or not
    let mut w = world();
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |_| ());
    assert_eq!(go(&mut w, &mut stage, 2, |t| t.facts = facts::SETTLED).misses, 0);
    assert_eq!(w.full.todo[1].why, 0);
    w.full.alpha[3] = 0.5;
    assert_eq!(go(&mut w, &mut stage, 3, |t| t.facts = facts::SETTLED).misses, 1);
    assert_eq!(w.full.todo[1].why, why::ALPHA | MISS);
    // and of its textures, which C# asked
    for told in [facts::RENAMED, facts::RESTATED] {
        let did = go(&mut w, &mut stage, 4, |t| t.facts = facts::SETTLED | told);
        assert_eq!((did.misses, w.full.todo[1].why & (why::NAMES | MISS)), (1, why::NAMES | MISS));
        assert_eq!(go(&mut w, &mut stage, 5, |t| t.facts = told).misses, 0, "one that is not at rest may change");
    }
}

#[test]
fn glass_has_words_of_its_own() {
    // where the others have their metal, coat and sheen, and it keeps the rest
    assert_eq!(then(|_| ()).0.record[2].ext, [[5.0, 5.0, 1.0, 5.0], [6.0; 4], [7.0, 5.0, 8.0, 0.0]]);
    assert_eq!(then(|_| ()).0.record[2].custom, [1.0, 2.0, 3.0, 4.0]);
    let (w, _) = once(|w| w.full.cls[2] = GLASS);
    assert_eq!(w.record[2].ext, [[0.9, 5.0, 1.5, 0.04], [0.1, 0.2, 0.3, 2.0], [7.0, 5.0, 8.0, 0.0]]);
    // and it can turn its mesh's own light down or up, which no other material's strength does, but not the glow of its object
    let emitted = |of: fn(&mut World)| {
        let (dark, lit) = (once(|w| (w.params[2].ext[2][0], w.full.cls[2]) = (0.0, w.full.cls[2])).0, once(of).0);
        (dark.record[2].emissive[0], lit.record[2].emissive[0], lit.full.emissive[3][0])
    };
    let (plain, off, glow) = emitted(|w| (w.params[2].ext[2][0], w.full.cls[2]) = (0.0, GLASS));
    assert!(plain > off && off == glow, "{plain} {off} {glow}");
    let (_, unsaid, _) = emitted(|w| (w.params[2].ext[2][0], w.full.cls[2]) = (-1.0, GLASS));
    assert_eq!(unsaid, plain);
    // and its look where they have a specular colour
    assert_eq!((w.record[2].custom, w.record[2].custom[3]), (glass::look(&w.params[2].look), 300.0));
    // a solid body has its mesh's box in place of its thickness and of the room, unless it is posed
    let solid = |w: &mut World| (w.full.cls[2], w.params[2].look[3]) = (GLASS, [2.0, 0.5, 0.0, 0.0]);
    let (w, _) = once(solid);
    let body = glass::body(&w.params[2].look, &[-1.0, -2.0, -3.0, 1.0, 2.0, 3.0]).unwrap();
    assert_eq!((w.record[2].custom, w.record[2].ext[0]), ([0.0, body[0], body[1], body[3]], [0.9, 5.0, 1.5, body[2]]));
    let (w, _) = once(|w| {
        solid(w);
        recipe(w, SKINNED, [-1.0, -2.0, -3.0, 1.0, 2.0, 3.0], 5);
    });
    assert_eq!((w.record[2].custom[3], w.record[2].ext[0][3]), (300.0, 0.04));
    // a mask on any other material is the coat's
    let (w, _) = once(|w| (w.params[2].ext[0][2], w.params[2].look[0]) = (1.0, [1.0, 0.0, 1.0, 0.0]));
    assert_eq!(w.record[2].ext[0], [5.0, 5.0, glass::coat(1.0, &w.params[2].look), 5.0]);
}

#[test]
fn what_csharp_says_of_a_part() {
    let mut w = world();
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |_| ());
    let did = go(&mut w, &mut stage, 2, |t| t.facts = facts::RENAMED);
    assert_eq!((did.dirty, did.stable, w.full.dirty[2]), (1, 1, 2), "a texture's name moved and nothing else");
    let did = go(&mut w, &mut stage, 3, |t| t.facts = facts::RENAMED | facts::RESTATED);
    assert_eq!((did.dirty, did.stable), (2, 0));
    w.verdict[2] = 9;
    let did = go(&mut w, &mut stage, 4, |t| t.facts = facts::RENAMED | facts::NOT_DRAWN);
    assert_eq!((did, w.verdict[2]), (Wrote { dirty: 1, ..Wrote::default() }, 9));
    // a class past the blended has its own word for the dissolve
    w.cls[2] = 4;
    assert_eq!(go(&mut w, &mut stage, 5, |t| t.facts = facts::DISSOLVES).dissolve, 1);
    assert_eq!((w.record[2].dissolve, w.drawn[2], w.row[2].dissolves), (1.0, 1, 1));
    w.cls[2] = 1;
    assert_eq!(go(&mut w, &mut stage, 6, |t| t.facts = facts::DISSOLVES).dissolve, 0);
    // and up to the blended it is the route's
    (w.cls[2], w.dissolves[2]) = (2, 1);
    assert_eq!(go(&mut w, &mut stage, 6, |_| ()).dissolve, 1);
    w.dissolves[2] = 0;
    assert_eq!(go(&mut w, &mut stage, 6, |t| t.facts = facts::DISSOLVES).dissolve, 0);
    // a blended part without a texture shades nothing
    for (cls, bits, bare) in [(2, facts::BARE, true), (1, facts::BARE, false), (2, 0, false)] {
        w.cls[2] = cls;
        go(&mut w, &mut stage, 7, |t| t.facts = bits);
        assert_eq!(w.record[2].slots as i32 & NO_SHADOW_BIT != 0, bare);
    }
}

#[test]
fn who_is_afloat_rocks_with_whom_it_rides() {
    let of = |f: fn(&mut World)| {
        let (w, _) = once(|w| {
            w.rest.any_bobs = 1;
            f(w);
        });
        (w.record[2].model, w.full.world_box[2].min_x)
    };
    assert_eq!(of(|w| (w.bobs[2], w.full.bob_up[3]) = (1, 0.5)), (at(3.0), 2.0), "somebody else is");
    let mut up = at(3.0);
    up[14] = 0.5;
    assert_eq!(of(|w| (w.bobs[3], w.full.bob_up[3]) = (1, 0.5)), (up, 2.0));
    let rides = |w: &mut World| (w.root[3], w.bobs[3], w.full.bob_up[3]) = (w.root[1], 1, 0.5);
    assert_eq!(of(rides), (up, 2.0), "raised itself, and whom it rides is not");
    up[14] = 0.75;
    let both = |w: &mut World| (w.root[3], w.bobs[3], w.full.bob_up[3], w.bobs[1], w.full.bob_up[1]) = (w.root[1], 1, 0.5, 1, 0.25);
    assert_eq!(of(both), (up, 2.0));
    // a quarter turn about the third axis, then two along the second: from its place on, as a row of the matrix goes
    let turned = |w: &mut World| {
        let mut m = at(0.0);
        (m[0], m[1], m[4], m[5], m[13]) = (0.0, 1.0, -1.0, 0.0, 2.0);
        (w.bobs[1], w.full.bob_by[1], w.root[3]) = (2, m, w.root[1]);
    };
    let (m, _) = of(turned);
    assert_eq!((&m[..4], &m[4..8], &m[12..]), (&[0.0, 1.0, 0.0, 0.0][..], &[-1.0, 0.0, 0.0, 0.0][..], &[0.0, 5.0, 0.0, 1.0][..]));
}

#[test]
fn who_receives_snow_and_shadows() {
    let of = |f: fn(&mut World), bits: u32| {
        let mut w = world();
        f(&mut w);
        let mut stage = stage_of(&w);
        let did = go(&mut w, &mut stage, 1, |t| t.facts = bits);
        (w.record[2].emissive[3], did.tiles, did.objects, did.creatures)
    };
    assert_eq!(of(|_| (), 0), (0.0, 0, 1, 0));
    assert_eq!(of(|w| w.flags[3] = TILE, facts::EFFECT), (1.0, 1, 0, 0));
    assert_eq!(of(|_| (), facts::EFFECT), (-1.0, 0, 0, 1));
    assert_eq!(of(|w| (w.attach[3], w.flags[1]) = (w.root[1], FLAG_CREATURE), 0), (-1.0, 0, 0, 1));
}

#[test]
fn a_record_says_how_much_snow_its_part_holds() {
    let as_said = |tile: bool, flags: u16, slot_flags: i32, facts: u32| {
        let mut w = world();
        recipe(&w, flags, [0.0; 6], 5);
        w.flags[3] = if tile { TILE } else { 0 };
        w.params[2].slot_flags = slot_flags;
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |t| t.facts = facts);
        w.record[2].feat[3] as i32
    };
    let of = |tile, flags, slot_flags| as_said(tile, flags, slot_flags, 0);
    let bare = of(true, 0, 0);
    assert_eq!(of(true, 0, 3 << SNOW_LESS_SHIFT), bare + 3 * FEAT_W_SNOW_STEP, "a material's own share");
    assert_eq!(of(true, GROUND_SHEET, 0), bare + FEAT_W_SHEET_BIT, "a road over its tile's ground");
    assert_eq!(of(true, GROUND_SHEET, 7 << SNOW_LESS_SHIFT), bare + FEAT_W_SHEET_BIT + 7 * FEAT_W_SNOW_STEP);
    assert_eq!(of(false, GROUND_SHEET, 0), bare, "a rug is no road");
    assert_eq!(of(true, GROUND_SHEET | FADES, 0), bare, "nor is a roof");
    assert_eq!(of(true, GROUND_SHEET & !recipe_class::HINT_BLENDED, 0), bare);
    assert_eq!(as_said(true, 0, 3 << SNOW_LESS_SHIFT, facts::PLANT), bare + 7 * FEAT_W_SNOW_STEP, "a flower, whatever its material says");
}

#[test]
fn the_look_of_a_highlight_and_of_who_is_unseen() {
    let outlined = |seam: u32, only: u8| {
        let (w, _) = once(|w| {
            (w.seam[3], w.full.outline_only) = (seam, only);
            (w.full.tint[3], w.full.emissive[3]) = ([0.5, 0.5, 0.5, 0.75], [1.0; 3]);
        });
        (w.record[2].ambient[0], w.record[2].alpha, w.record[2].emissive[0])
    };
    let plain = (0.25, 0.75, 1.1);
    assert_eq!((outlined(3 << 18, 0), outlined(0, 1)), (plain, plain));
    assert_eq!(outlined(1 << 18, 1), (0.5, 0.75, 1.1), "the tint is the highlight's, the alpha is not");
    assert_eq!(outlined(1 << 19, 1), (0.25, 0.75, 0.1));
    // by whom it rides; solid at the game's half
    let (w, _) = once(|w| {
        w.root[3] = w.root[1];
        w.unseen[1].amount = 1.0;
        w.full.tint[3][3] = 0.5;
        w.full.unseen = (0.8, 0);
    });
    assert_eq!((w.record[2].alpha, w.record[2].slots as i32 >> 13), (0.8, 255));
}

#[test]
fn who_casts() {
    type Case = (&'static str, bool, fn(&mut World));
    let cases: [Case; 19] = [
        ("solid", true, |_| ()),
        ("blended", true, |w| w.full.cls[2] = 2),
        ("blended and posed", false, |w| (w.full.cls[2], w.bone[2]) = (2, 0)),
        ("solid and posed", true, |w| w.bone[2] = 0),
        ("water", false, |w| w.full.cls[2] = 3),
        ("no tenant", false, |w| gate(w, 2).enroll.store(0, Relaxed)),
        ("an object that is gone", false, |w| w.part_obj[3] ^= 1 << 31),
        ("no scene", false, |w| w.full.scene[3] = 0),
        ("a scene of a panel", false, |w| w.full.is_world[1] = 0),
        ("told not to", false, |w| w.flags[3] = NO_SHADOW),
        ("the sky", false, |w| w.flags[3] = SKY),
        ("hidden", false, |w| w.full.visible[3] = 0),
        ("switched off", false, |w| w.full.enabled[3] = 0),
        ("merged", false, |w| w.full.merged[3] = 1),
        ("its tile fades", true, |w| w.full.fade[3] = 0.5),
        ("faded out", false, |w| w.full.tint[3][3] = 0.0),
        ("no alpha of its own", false, |w| w.full.alpha[3] = 0.0),
        ("another level's", false, |w| (w.full.lod_tree[3], w.full.lod_shown[3]) = (1, 1)),
        ("a decal", false, |w| w.full.decal[2] = 1),
    ];
    for (what, casts, change) in cases {
        let (w, did) = once(change);
        assert_eq!((w.full.cast_ok[2] != 0, did.casts_on), (casts, i32::from(casts)), "{what}");
        let faded = ["faded out", "no alpha of its own"].contains(&what);
        assert_eq!((w.full.fading[2] != 0, w.full.cast_faded[2] != 0), (what == "its tile fades", faded), "{what}");
    }
    let (w, _) = once(|w| (w.full.lod_tree[3], w.full.lod_shown[3]) = (2, 1));
    assert_eq!(w.full.cast_ok[2], 1, "the level shown");
    // faded, it casts a faded shadow, and the fold is to ask again
    let (w, did) = then(|w| (w.full.alpha[3], w.full.cast_key[2]) = (0.5, 99));
    assert_eq!((w.full.cast_ok[2], w.full.cast_faded[2], did.fades, w.full.cast_key[2]), (1, 1, 1, 0));
    let (w, did) = then(|w| w.full.visible[3] = 0);
    assert_eq!((w.full.cast_ok[2], did.casts_off, w.full.touched[2]), (0, 1, 2 << touch::SHIFT | touch::FLIPPED));
    let (w, did) = then(|w| w.full.cast_key[2] = 99);
    assert_eq!((w.full.cast_key[2], did.fades, did.touched), (99, 0, 0), "who casts as before is left alone");
    // a content pair that casts for a blended posed part
    let mut w = world();
    (w.full.cls[2], w.bone[2]) = (2, 0);
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |t| t.facts = facts::CASTS);
    assert_eq!(w.full.cast_ok[2], 1);
}

/// A crown that fades out before the camera and in again is drawn ever thinner and is cut by the keyhole or not; its shadow stays as it
/// was, and is not baked again.
#[test]
fn what_fades_before_the_camera_keeps_its_shadow() {
    for own in [1.0, 0.5] {
        let mut w = world();
        w.full.alpha[3] = own;
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        let baked = w.full.cast_moved_at[2];
        for (n, (fade, cut)) in (2..).zip([(0.75, 0), (0.25, 1), (0.0, 1), (0.0, 0), (0.5, 0), (1.0, 0), (1.0, 1)]) {
            (w.full.fade[3], w.dissolves[2]) = (fade, cut);
            let did = go(&mut w, &mut stage, n, |_| ());
            let r = &w.record[2];
            assert_eq!((r.alpha, cast_alpha(r.dissolve, r.alpha)), (own * fade, own), "at {fade}, cut {cut}");
            assert_eq!((w.full.cast_ok[2], did.casts_off, did.fades, w.full.cast_moved_at[2]), (1, 0, 0, baked), "at {fade}, cut {cut}");
            // the shaders that ask for the keyhole alone: `CxKeyhole` takes nothing up to 0, `keyholeCanDissolve` is the integer
            assert_eq!((r.dissolve > 0.0, r.dissolve as i32), (cut != 0, i32::from(cut)), "at {fade}, cut {cut}");
        }
    }
}

/// A model's own alpha and an object's are whatever they were given, and none of them turns the keyhole on or off.
#[test]
fn no_alpha_reads_as_the_keyhole() {
    for own in [-3.0, -1.0, 0.0, 0.5, 1.0, 1.5, 2.0, 4.0, 1.0e9] {
        for cut in [false, true] {
            let word = dissolve_word(cut, 0.5, own);
            assert_eq!((word > 0.0, word as i32), (cut, i32::from(cut)), "own alpha {own}, cut {cut}");
        }
    }
}

fn gate(w: &World, i: usize) -> &crate::alloy::db::seats::Gate {
    // SAFETY: a slot of the seats.
    unsafe { &*w.seats.view().gate.add(i) }
}

#[test]
fn how_far_it_reaches() {
    let of = |flags: u16, f: fn(&mut World), t: fn(&mut Todo)| {
        let mut w = world();
        recipe(&w, flags, [-1.0, -2.0, -3.0, 1.0, 2.0, 3.0], 5);
        w.full.world[3][0] = 2.0;
        f(&mut w);
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, t);
        (w.sphere[2][3], w.full.cull_box[2][7], w.full.cast_sphere[2][3], w.full.cast_slack[2])
    };
    // twice as wide along one axis: twice the radius, and too large for clutter
    assert_eq!(of(0, |_| (), |_| ()), (4.0, 0.0, 6.0, 0.0));
    let out = |r: f32, slack: f32| (NEVER_CULL, 0.0, r, slack);
    assert_eq!(of(0, |w| w.bone[2] = 0, |_| ()), out(6.0, 0.0));
    assert_eq!(of(0, |w| w.full.radius[2] = 0.0, |_| ()), out(6.0, 0.0));
    assert_eq!(of(0, |_| (), |t| t.facts = facts::DEFORMS), out(6.0, 0.0));
    assert_eq!(of(DANGLY, |_| (), |t| t.slack = 0.5), out(6.0, 0.0));
    assert_eq!(of(DANGLY | SKINNED, |w| w.bone[2] = 0, |t| t.slack = 0.5), out(7.0, 1.0));
    assert_eq!(of(SKINNED, |w| w.bone[2] = 0, |_| ()), out(8.0, 2.0));
    assert_eq!(of(SKINNED, |w| (w.bone[2], w.full.box_radius[2]) = (0, 0.25), |_| ()), out(3.0, 2.5));
    assert_eq!(of(0, |w| w.full.box_radius[2] = 0.0, |_| ()), (4.0, 0.0, NO_BOUNDS_RADIUS, 0.0));
    let tag = |f: fn(&mut World)| once(f).0.full.cull_box[2][7];
    assert_eq!(tag(|_| ()), 1.0);
    let whole: [fn(&mut World); 5] = [
        |w| w.full.radius[2] = 2.6,
        |w| w.flags[3] = TILE,
        |w| w.flags[3] = SKY,
        |w| w.full.reach[3][3] = 2.6,
        |w| (w.root[3], w.full.reach[1][3]) = (w.root[1], 2.6),
    ];
    for (k, f) in whole.into_iter().enumerate() {
        assert_eq!(tag(f), 0.0, "case {k}");
    }
    assert_eq!(tag(|w| w.flags[3] = FLAG_CREATURE), 2.0);
    assert_eq!(tag(|w| (w.attach[3], w.flags[1]) = (w.root[1], FLAG_CREATURE)), 2.0, "what a creature holds is no clutter");
    assert_eq!(tag(|w| (w.flags[3], w.rest.levels.player) = (FLAG_CREATURE, 3)), 6.0);
    // a side that is no number makes the reach none, whichever it is
    for k in [0, 4, 8] {
        let mut w = world();
        w.full.world[3][k] = f32::NAN;
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        assert!(w.sphere[2][3].is_nan(), "side {k}");
    }
    // who has no box yet is given its own when the sphere comes, and one without any stays hidden from the cull
    let (w, _) = once(|w| recipe(w, 0, [0.0; 6], 5));
    assert_eq!(w.full.cull_box[2], [3.0, 0.0, 0.0, 9.0, 3.0, 0.0, 0.0, 1.0]);
    let (w, _) = once(|w| recipe(w, 0, [f32::NAN; 6], 5));
    assert_eq!(w.full.cull_box[2], [1.0, 0.0, 0.0, 9.0, -1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn the_box_of_still_scenery() {
    let of = |f: fn(&mut World), x: f32| {
        let (w, did) = then(|w| {
            f(w);
            w.full.world[3] = at(x);
        });
        (w.full.touched[2] & touch::STILL_BOX != 0, did.boxes, did.bounds)
    };
    assert_eq!(of(|w| w.flags[3] = STATIC, 3.5), (true, 1, 2));
    assert_eq!(of(|w| w.flags[3] = TILE, 3.5), (true, 1, 2));
    assert_eq!(of(|w| w.flags[3] = STATIC, 3.005), (false, 1, 2));
    assert_eq!(of(|_| (), 3.5), (false, 1, 2));
    assert_eq!(of(|w| (w.flags[3], w.rest.any_bobs, w.bobs[3]) = (STATIC, 1, 1), 3.5), (false, 1, 2));
    assert_eq!(of(|w| (w.flags[3], w.rest.any_bobs, w.bobs[2]) = (STATIC, 1, 1), 3.5), (true, 1, 2), "somebody else is afloat");
}

#[test]
fn what_the_cut_is_told() {
    let of = |f: fn(&mut World), t: fn(&mut Todo)| {
        let mut w = world();
        seen(&w, Seen { id: 5, count: [36, 18, 6], first: [12, 100, 200], gain: [0, 3], ..Seen::default() });
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        f(&mut w);
        go(&mut w, &mut stage, 2, t);
        w.row[2]
    };
    let row = of(|_| (), |_| ());
    assert_eq!((row.index_count1, row.gain1, row.index_at2, row.index_count2, row.gain2), (18, 0, 0, 0, 0));
    assert_eq!((row.blend, row.moved, row.vao, row.bakeable), (0, 0, 0, 0));
    let row = of(|w| (w.cls[2], w.full.leaves, w.full.wash[2], w.full.decal[2]) = (2, 1, 3, 1), |_| ());
    assert_eq!((row.index_count2, row.gain2, row.blend, row.wash, row.decal, row.bakeable), (6, 3, 3 << 16 | 4 << 8 | 5, 3, 1, 0));
    for leafless in [|w: &mut World| w.lit[2] = 0, |w: &mut World| w.full.feat[2][0] = 2.0, |w: &mut World| w.full.leaves = 0] {
        let mut w = world();
        seen(&w, Seen { id: 5, count: [36, 18, 6], first: [12, 100, 200], gain: [0, 3], ..Seen::default() });
        (w.cls[2], w.full.leaves) = (2, 1);
        leafless(&mut w);
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        assert_eq!((w.row[2].index_count1, w.row[2].index_count2), (18, 0));
    }
    for ground in [false, true] {
        let mut w = world();
        w.rest.levels.eye = [100.0, 0.0, 0.0];
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |_| ());
        assert_eq!((w.row[2].level, w.row[2].index_count1), (2, 18));
        w.authored[3] = AtomicUsize::new(usize::from(!ground));
        go(&mut w, &mut stage, 2, |t| t.facts = if ground { facts::GROUND } else { 0 });
        assert_eq!((w.row[2].level, w.row[2].index_count1, w.row[2].base_only), (0, 0, 1));
    }
    // a range that is another's, or none
    let row = of(|w| seen(w, Seen { id: 9, count: [36, 18, 6], fmt: Fmt::Skinned, ..Seen::default() }), |_| ());
    assert_eq!((row.vao, row.index_count1, row.range), (0, 0, 5));
    let row = of(|w| recipe(w, 0, [0.0; 6], -1), |_| ());
    assert_eq!((row.vao, row.index_count1, row.range), (0, 0, -1));
    // whose light is baked
    let baked = |flags: u16, of: u16, f: fn(&mut World), bits: u32| {
        let mut w = world();
        recipe(&w, flags, [0.0; 6], 5);
        w.flags[3] = of;
        f(&mut w);
        let mut stage = stage_of(&w);
        go(&mut w, &mut stage, 1, |t| t.facts = bits);
        w.row[2].bakeable
    };
    assert_eq!((baked(1, STATIC, |_| (), 0), baked(1, STATIC | TILE, |_| (), 0)), (1, 1));
    for (flags, of) in [(DANGLY, STATIC), (SKINNED, STATIC), (MORPHS, STATIC), (1, 0), (1, TILE), (1, STATIC | SKY)].into_iter().step_by(EVERY) {
        assert_eq!(baked(flags, of, |_| (), 0), 0, "{flags} of {of}");
    }
    assert_eq!((baked(1, STATIC, |w| w.lit[2] = 0, 0), baked(1, STATIC, |_| (), facts::PROXY)), (0, 0));
    // what its material marks it as; glass has other numbers there, and an unlit part no light for it
    let kind = |f: fn(&mut World)| of(f, |_| ()).kind;
    assert_eq!([kind(|_| ()), kind(|w| w.params[2].ext[1][3] = 2.5), kind(|w| w.params[2].ext[1][3] = 1.0)], [3, 2, 0]);
    assert_eq!([kind(|w| w.full.cls[2] = GLASS), kind(|w| w.lit[2] = 0)], [0, 0]);
    // who moves
    let joins = |t: &mut Todo| t.facts = facts::JOINS | facts::CUTS;
    let told = |r: Row| (r.moved, r.posed, r.dangly, r.joins, r.cuts);
    assert_eq!(told(of(|_| (), joins)), (0, 0, 0, 0, 0));
    assert_eq!(told(of(|w| w.full.world[3] = at(4.0), joins)), (1, 0, 0, 1, 1));
    assert_eq!(told(of(|w| w.full.world[3] = at(4.0), |t| t.facts = facts::CUTS)), (1, 0, 0, 0, 0));
    assert_eq!(told(of(|w| (w.full.world[3], w.full.moves[2]) = (at(4.0), 0), joins)), (0, 0, 0, 0, 0));
    assert_eq!(told(of(|w| (w.full.dangly_at[2], w.full.dangly_frame) = (2, 2), |_| ())), (1, 0, 1, 0, 0));
    assert_eq!(told(of(|w| (w.full.dangly_at[2], w.full.dangly_frame) = (1, 2), |_| ())), (0, 0, 0, 0, 0));
    assert_eq!(told(of(|w| (w.full.dangly_at[2], w.full.dangly_frame) = (2, 1), |_| ())), (0, 0, 0, 0, 0));
    assert_eq!(told(of(|w| w.bone[2] = 64, |_| ())), (0, 1, 0, 0, 0));
    assert_eq!(told(of(|w| (w.bone[2], w.full.poses[0][1][1023]) = (64, 1), |_| ())), (1, 1, 0, 0, 0));
    assert_eq!(told(of(|w| (w.bone[2], w.full.poses[0][1][1023]) = (128, 1), |_| ())), (0, 1, 0, 0, 0), "a palette there is not");
    // the feature C# says is the record's, the slot's own is the row's
    let mut w = world();
    (w.bone[2], w.full.feat[2][0]) = (64, 7.0);
    let mut stage = stage_of(&w);
    go(&mut w, &mut stage, 1, |t| t.feat = 1);
    assert_eq!((w.record[2].feat, w.row[2].feat), ([1.0, 64.0, 3.0, 2.0], 7));
    recipe(&w, DANGLY, [0.0; 6], 5);
    w.rest.epoch = 12;
    go(&mut w, &mut stage, 2, |_| ());
    assert_eq!(w.record[2].feat[3], -3.0);
}

#[test]
fn what_is_not_in_a_table_is_not_touched() {
    type Case = fn(&mut World);
    let cases: [Case; 7] = [
        |w| w.slot[2] = N as i32,
        |w| w.slot[2] = -1,
        |w| w.seats.name(2, 8, 1),
        |w| w.seats.name(2, -1, 1),
        |w| w.seats.name(2, 3, 2),
        |w| w.seats.name(2, 3, -1),
        |w| w.part_obj[3] = 8,
    ];
    for (k, f) in cases.into_iter().enumerate() {
        let (w, did) = once(f);
        assert_eq!((did, w.verdict[2], w.record[2]), (Wrote::default(), 9, Record::default()), "case {k}");
    }
    let mut w = world();
    let mut stage = stage_of(&w);
    w.full.todo[1].rank = 2;
    let p = Pass { slots: 2, ..w.pass() };
    w.lend(&mut stage);
    // SAFETY: a pass of this world, that has fewer slots than the stage.
    let did = unsafe { stage.write(&p, 1, 1) };
    assert_eq!((did, w.verdict[2]), (Wrote::default(), 9));
    for rank in [-1, N as i32, i32::MAX] {
        assert_eq!(go(&mut w, &mut stage, 1, |t| t.rank = rank), Wrote::default());
    }
    w.full.todo = (0..N as i32).map(|rank| Todo { rank, ..Todo::default() }).collect();
    let p = w.pass();
    w.lend(&mut stage);
    for (from, n) in [(-1, 1), (0, -1), (3, 2), (0, 5), (i32::MAX, i32::MAX)] {
        // SAFETY: a pass of this world.
        assert_eq!(unsafe { stage.write(&p, from, n) }, Wrote::default(), "{n} from {from}");
    }
    // SAFETY: as above.
    let did = unsafe { (stage.write(&p, 0, 0), stage.write(&p, 0, 4).moved) };
    assert_eq!(did, (Wrote::default(), 4));
    assert_eq!(w.verdict, vec![STAGED; N]);
}

/// The shares of a pass on a thread each write what one share does, but for how the lists are cut.
#[test]
fn shares_on_threads() {
    extern crate std;
    struct Lent(Pass);
    // SAFETY: the shares of a pass write ranks and slots of their own.
    unsafe impl Sync for Lent {}
    let run = |shares: i32| {
        let mut w = world();
        w.full.todo = (0..N as i32).map(|rank| Todo { rank, facts: facts::RENAMED, ..Todo::default() }).collect();
        let p = &Lent(w.pass());
        let stage = stage_of(&w);
        let each = N as i32 / shares;
        let did: Vec<Wrote> = std::thread::scope(|s| {
            let on: Vec<_> = (0..shares)
                .map(|k| {
                    let stage = &stage;
                    s.spawn(move || {
                        let p: &Lent = p;
                        // SAFETY: a share each.
                        unsafe { stage.write(&p.0, k * each, each) }
                    })
                })
                .collect();
            on.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let list = |of: &[i32], n: fn(&Wrote) -> i32| {
            did.iter().enumerate().flat_map(|(k, d)| of[k * 2 * each as usize..][..n(d) as usize].to_vec()).collect::<Vec<_>>()
        };
        let f = &w.full;
        let lists = [list(&f.dirty, |d| d.dirty), list(&f.touched, |d| d.touched), list(&f.bounds, |d| d.bounds)];
        (w.record, w.row, lists, f.cull_box.clone(), did.iter().map(|d| d.moved).sum::<i32>())
    };
    let one = run(1);
    assert_eq!(one.2[0], [0, 0, 1, 1, 2, 2, 3, 3]);
    assert_eq!(run(2), one);
    assert_eq!(run(4), one);
}

#[test]
fn blood_on_a_weapon_goes_before_the_water_on_whom_it_rides() {
    use crate::alloy::sims::spill::blades::BLOOD;
    let (w, _) = once(|w| (w.rest.any_wet, w.root[3], w.wet[1], w.wet[3]) = (1, w.root[1], 64, BLOOD | 0x120));
    assert_eq!(w.record[2].ext[2][1], -(0x125 as f32));
}
