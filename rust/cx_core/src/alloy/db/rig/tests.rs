//! A small scene database, and what the rig makes of it.

use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::kept::Kept;
use crate::alloy::db::scene_db::{flicker_phase_from_id, flicker_wave};
use crate::alloy::scene::scene_ghost_scale_k;

const PARTS: usize = 40;
const OBJECTS: usize = 24;
const LIGHTS: usize = 16;
const STATIC: u16 = 1 << 2;
const AT_REST: Rest = Rest { colour: [1.0, 0.5, 0.25], radius: 4.0, multiplier: 2.0, ambient: 0, shadow: 1 };

/// The tables and columns the rig reads, and the facts C# would tell of each light. The tables lie apart, as in the client: the rig keeps
/// pointers to them while the world about them changes.
pub(super) struct World {
    pub parts: Kept<RecordTable>,
    pub objects: Kept<RecordTable>,
    pub lights: Kept<RecordTable>,
    pub tiles: Kept<RecordTable>,
    pub scenes: Kept<RecordTable>,
    pub part_obj: Vec<u32>,
    pub part_world: Vec<[f32; 16]>,
    pub part_lit: Vec<i32>,
    pub part_anim: Vec<u8>,
    pub part_colour: Vec<[f32; 3]>,
    pub part_radius: Vec<f32>,
    pub part_mul: Vec<f32>,
    pub visible: Vec<u8>,
    pub obj_flags: Vec<u16>,
    pub obj_scene: Vec<u32>,
    pub obj_attach: Vec<u32>,
    pub lit_obj: Vec<u32>,
    pub lit_part: Vec<i32>,
    pub lit_tile: Vec<u32>,
    pub lit_pos: Vec<[f32; 3]>,
    pub lit_colour: Vec<[f32; 3]>,
    pub lit_range: Vec<f32>,
    pub lit_mul: Vec<f32>,
    pub lit_shadow: Vec<u8>,
    pub lit_ambient: Vec<u8>,
    pub tile_ids: Vec<u32>,
    pub part_fact: Vec<Fact>,
    pub lit_fact: Vec<Fact>,
}

impl World {
    pub fn new() -> Self {
        Self {
            parts: Kept::new(RecordTable::new(PARTS, true, false)),
            objects: Kept::new(RecordTable::new(OBJECTS, false, true)),
            lights: Kept::new(RecordTable::new(LIGHTS, false, false)),
            tiles: Kept::new(RecordTable::new(4, false, false)),
            scenes: Kept::new(RecordTable::new(4, false, false)),
            part_obj: vec![0; PARTS],
            part_world: vec![[0.0; 16]; PARTS],
            part_lit: vec![-1; PARTS],
            part_anim: vec![0; PARTS],
            part_colour: vec![[0.0; 3]; PARTS],
            part_radius: vec![0.0; PARTS],
            part_mul: vec![0.0; PARTS],
            visible: vec![1; OBJECTS],
            obj_flags: vec![0; OBJECTS],
            obj_scene: vec![0; OBJECTS],
            obj_attach: vec![0; OBJECTS],
            lit_obj: vec![0; LIGHTS],
            lit_part: vec![-1; LIGHTS],
            lit_tile: vec![0; LIGHTS],
            lit_pos: vec![[0.0; 3]; LIGHTS],
            lit_colour: vec![[1.0; 3]; LIGHTS],
            lit_range: vec![5.0; LIGHTS],
            lit_mul: vec![1.0; LIGHTS],
            lit_shadow: vec![0; LIGHTS],
            lit_ambient: vec![0; LIGHTS],
            tile_ids: vec![0; 4 * TILE_LIGHTS],
            part_fact: vec![Fact { flags: facts::KNOWN, ..Fact::default() }; PARTS],
            lit_fact: vec![Fact { flags: facts::KNOWN | facts::STATIC, ..Fact::default() }; LIGHTS],
        }
    }

    pub fn scene(&self) -> Scene {
        Scene {
            parts: self.parts.lent(),
            objects: self.objects.lent(),
            lights: self.lights.lent(),
            tiles: self.tiles.lent(),
            scenes: self.scenes.lent(),
            part_count: PARTS,
            object_count: OBJECTS,
            light_count: LIGHTS,
            part_obj: self.part_obj.as_ptr(),
            part_world: self.part_world.as_ptr(),
            part_lit: self.part_lit.as_ptr(),
            part_lit_anim: self.part_anim.as_ptr(),
            part_lit_colour: self.part_colour.as_ptr(),
            part_lit_radius: self.part_radius.as_ptr(),
            part_lit_mul: self.part_mul.as_ptr(),
            obj_visible: self.visible.as_ptr(),
            obj_flags: self.obj_flags.as_ptr(),
            obj_scene: self.obj_scene.as_ptr(),
            obj_attach_to: self.obj_attach.as_ptr(),
            lit_obj: self.lit_obj.as_ptr(),
            lit_part: self.lit_part.as_ptr(),
            lit_tile: self.lit_tile.as_ptr(),
            lit_pos: self.lit_pos.as_ptr(),
            lit_colour: self.lit_colour.as_ptr(),
            lit_range: self.lit_range.as_ptr(),
            lit_multiplier: self.lit_mul.as_ptr(),
            lit_shadow: self.lit_shadow.as_ptr(),
            lit_ambient_only: self.lit_ambient.as_ptr(),
            tile_light_ids: self.tile_ids.as_ptr(),
        }
    }

    /// An object of scene 7.
    pub fn object(&mut self, flags: u16) -> u32 {
        let id = self.objects.alloc();
        let o = index(id);
        (self.obj_flags[o], self.obj_scene[o], self.obj_attach[o], self.visible[o]) = (flags, 7, 0, 1);
        id
    }

    /// A part of `obj` that is a light, at `x`.
    pub fn lamp(&mut self, rig: &mut Rig, obj: u32, x: f32) -> usize {
        let p = index(self.parts.alloc());
        (self.part_obj[p], self.part_lit[p], self.part_anim[p]) = (obj, -1, 0);
        self.part_world[p][12] = x;
        rig.file(p as i32, AT_REST);
        p
    }

    /// A row of the light table, of `obj` and without a part.
    pub fn row(&mut self, obj: u32, x: f32) -> usize {
        let l = index(self.lights.alloc());
        (self.lit_obj[l], self.lit_part[l], self.lit_pos[l]) = (obj, -1, [x, 0.0, 0.0]);
        l
    }

    /// Writes the facts C# would, of `refs` lights or of all.
    pub fn tell(&self, v: &View, all: bool) {
        // SAFETY: the view of a rig that lives, whose rows are in reach.
        unsafe {
            if all {
                let high = self.lights.head.high as usize;
                for (l, fact) in self.lit_fact.iter().enumerate().take(high) {
                    v.facts.add(l).write(*fact);
                }
                for k in 0..(*v.head).filed as usize {
                    v.facts.add(high + k).write(self.part_fact[*v.part.add(k) as usize]);
                }
            } else {
                for k in 0..(*v.head).refs as usize {
                    let r = *v.looked_at.add(k);
                    let fact = if r.tile != 0 { self.lit_fact[r.index as usize] } else { self.part_fact[*v.part.add(r.index as usize) as usize] };
                    v.facts.add(k).write(fact);
                }
            }
        }
    }

    /// The marks of parts and objects are taken before the lights are walked, those of the light table never.
    pub fn folded(&mut self) {
        [&mut self.parts, &mut self.objects].into_iter().for_each(|t| t.take_dirty());
    }

    /// A frame as C# makes it, none of whose lights the bake takes.
    pub fn frame(&self, rig: &mut Rig, p: &Pass) -> Did {
        let v = rig.view();
        self.tell(&v, false);
        // SAFETY: the columns live and have a row for all there is.
        unsafe {
            let did = rig.walk(p);
            if did.how != how::ASKS {
                return did;
            }
            self.tell(&v, true);
            rig.walk(&Pass { flags: p.flags | flags::WHOLE, ..*p })
        }
    }
}

pub(super) fn index(id: u32) -> usize {
    (id & 0xf_ffff) as usize
}

pub(super) fn pass() -> Pass {
    Pass { radius_mult: 1.0, flicker: 1.0, directional: 1000.0, scene: 7, ..Pass::default() }
}

/// The rows by id, and how far each reaches.
fn rows(rig: &Rig) -> Vec<(i64, f32)> {
    (0..rig.head.count as usize).map(|k| (rig.rows.id[k], rig.rows.pos_range[k][3])).collect()
}

fn ids(rig: &Rig) -> Vec<i64> {
    rows(rig).into_iter().map(|r| r.0).collect()
}

fn lit_id(l: usize) -> i64 {
    (PARTS + 1 + l) as i64
}

#[test]
fn a_rig_stands_until_a_light_says_otherwise() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (torch, wall) = (w.object(0), w.object(STATIC));
    let (a, l) = (w.lamp(&mut rig, torch, 3.0), w.row(wall, 9.0));
    let p = pass();
    assert_eq!(w.frame(&mut rig, &p).how, how::WHOLE);
    assert_eq!(rows(&rig), [(lit_id(l), 5.0), (a as i64 + 1, 8.0)]);
    assert_eq!((rig.head.casters, rig.casters.pos[0], rig.head.refs), (1, [3.0, 0.0, 0.0], 1));
    assert_eq!((w.frame(&mut rig, &p).how, rig.head.reused), (how::KEPT, 1));

    // the torch moves: the wall's light is taken as it was, and comes first
    w.part_world[a][12] = 4.0;
    let did = w.frame(&mut rig, &p);
    assert_eq!((did.how, did.still, did.count, did.plain, rig.rows.pos_range[1][0]), (how::PARTIAL, 1, 1, 1, 4.0));
    // the bake has it: its row stays
    w.part_world[a][12] = 5.0;
    let did = w.frame(&mut rig, &Pass { flags: flags::SYNCED, ..p });
    assert_eq!((did.how, did.count, did.flags & did::FADE_LATER, ids(&rig).len(), rig.head.counts.walked), (how::REPLAYED, 0, 0, 2, 2));

    // the wall's object is touched, so its light is looked at from now on
    w.objects.mark(index(wall), 1, |_| true);
    assert_eq!((w.frame(&mut rig, &p).how, rig.head.refs), (how::WHOLE, 2));
    w.lit_pos[l][0] = 11.0;
    assert_eq!((w.frame(&mut rig, &p).how, rig.rows.pos_range[0][0]), (how::PARTIAL, 11.0));

    // who comes from another scene, and who is filed or dropped, is heard of
    w.obj_scene[index(torch)] = 8;
    assert_eq!((w.frame(&mut rig, &p).how, ids(&rig)), (how::PARTIAL, vec![lit_id(l)]));
    let b = w.lamp(&mut rig, wall, 1.0);
    assert_eq!((w.frame(&mut rig, &p).how, ids(&rig)), (how::WHOLE, vec![lit_id(l), b as i64 + 1]));
    w.obj_scene[index(torch)] = 7;
    assert_eq!((w.frame(&mut rig, &p).how, ids(&rig).len()), (how::WHOLE, 3));
    rig.drop_part(a as i32);
    assert_eq!((w.frame(&mut rig, &p).how, ids(&rig)), (how::WHOLE, vec![lit_id(l), b as i64 + 1]));
    assert_eq!((rig.head.filed, rig.part[0], rig.index_of[b], rig.index_of[a]), (1, b as i32, 1, 0));
}

#[test]
fn what_changes_for_all_is_walked_for_all() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    w.lamp(&mut rig, o, 0.0);
    let p = pass();
    w.frame(&mut rig, &p);
    let area = Pass { flags: flags::HAVE_AREA, ..p };
    let sun = Pass { flags: flags::SUN_AMBIENT | flags::SUN_DIFFUSE, ..p };
    // one thing at a time
    for (was, changed) in [
        (p, Pass { radius_mult: 2.0, ..p }),
        (p, Pass { flicker: 0.5, ..p }),
        (p, Pass { overbright: 0.5, ..p }),
        (p, Pass { blind: 99, ..p }),
        // the first colour a script sets may be black
        (p, Pass { flags: flags::SUN_AMBIENT, ..p }),
        (sun, Pass { sun_ambient: [0.1; 3], ..sun }),
        (p, Pass { flags: flags::SUN_DIFFUSE, ..p }),
        (sun, Pass { sun_diffuse: [0.1; 3], ..sun }),
        (p, Pass { flags: flags::WANTS, ..p }),
        (p, Pass { flags: flags::BAKE_MOVED, ..p }),
        (p, area),
        (area, Pass { flags: flags::HAVE_AREA | flags::NIGHT, ..p }),
        (area, Pass { diffuse: [1.0; 3], ..area }),
        (area, Pass { ambient: [1.0; 3], ..area }),
    ] {
        w.frame(&mut rig, &was);
        assert_eq!(w.frame(&mut rig, &was).how, how::KEPT);
        assert_eq!(w.frame(&mut rig, &changed).how, how::WHOLE);
        assert_eq!(w.frame(&mut rig, &changed).how, if changed.flags & (flags::WANTS | flags::BAKE_MOVED) != 0 { how::WHOLE } else { how::KEPT });
    }
    // an area that is not there has no colours to change
    w.frame(&mut rig, &p);
    assert_eq!(w.frame(&mut rig, &Pass { diffuse: [1.0; 3], ..p }).how, how::KEPT);
    assert_eq!(w.frame(&mut rig, &Pass { radius_mult: f32::NAN, ..p }).how, how::WHOLE);
    assert_eq!(w.frame(&mut rig, &Pass { radius_mult: f32::NAN, ..p }).how, how::WHOLE);
    w.frame(&mut rig, &p);
    let steps = (0..RESYNC).map(|_| w.frame(&mut rig, &p).how).collect::<Vec<_>>();
    assert_eq!((steps.iter().filter(|h| **h == how::KEPT).count() as i32, steps[RESYNC as usize - 1]), (RESYNC - 1, how::WHOLE));
}

#[test]
fn a_flame_is_steady_in_reach_and_flickers_in_colour() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let a = w.lamp(&mut rig, o, 0.0);
    w.part_fact[a] = Fact { flags: facts::KNOWN, reach_low: 3.0, reach_high: 4.0, ..Fact::default() };
    (w.part_anim[a], w.part_radius[a]) = (2, 3.5);
    let at = |time| Pass { time, ..pass() };
    w.frame(&mut rig, &at(0.0));
    let first = rig.rows.colour[0];
    assert_eq!((rows(&rig)[0].1, rig.flames.len(), rig.flames[0].keep), (8.0, 1, 0.75));
    assert!(first[0] >= 0.75 && first[0] <= 1.0);
    // another value of the same pulse is no change, and the flame flickers on in place
    w.part_radius[a] = 3.1;
    assert_eq!(w.frame(&mut rig, &at(0.4)).how, how::KEPT);
    assert_ne!(rig.rows.colour[0], first);
    assert_eq!((rows(&rig)[0].1, rig.casters.colour[0]), (8.0, rig.rows.colour[0]));
    // one beside its pulse is not steadied
    w.part_radius[a] = 1.0;
    assert_eq!((w.frame(&mut rig, &at(0.5)).how, rows(&rig)[0].1, rig.flames.len()), (how::PARTIAL, 2.0, 0));
}

#[test]
fn the_areas_own_light_is_no_row() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let (sun, sky) = (w.row(o, 0.0), w.row(o, 0.0));
    (w.lit_pos[sun], w.lit_range[sun], w.lit_colour[sun]) = ([3.0, 0.0, 4.0], 5000.0, [-1.0, 0.5, f32::MAX]);
    (w.lit_range[sky], w.lit_ambient[sky], w.lit_colour[sky]) = (1000.0, 1, [0.1, 0.2, 0.3]);
    let p = pass();
    let did = w.frame(&mut rig, &p);
    assert_eq!((rig.head.count, did.flags), (0, did::AMBIENT | did::DIFFUSE | did::SUN));
    assert_eq!((did.ambient, did.diffuse), ([0.1, 0.2, 0.3], [0.0, 0.5, f32::MAX]));
    assert_eq!((did.to_light, did.travel), ([3.0 / sqrt(25.0), 0.0, 0.8], [-0.6, -0.0, -0.8]));
    // the area's colours come before the light's, unless they are black, and a script's before the area's
    let area = Pass { flags: flags::HAVE_AREA, diffuse: [0.7; 3], ..p };
    let did = w.frame(&mut rig, &area);
    assert_eq!((did.ambient, did.diffuse), ([0.1, 0.2, 0.3], [0.7; 3]));
    let did = w.frame(&mut rig, &Pass { flags: flags::HAVE_AREA | flags::SUN_AMBIENT, sun_ambient: [0.9; 3], ..area });
    assert_eq!((did.ambient, did.diffuse), ([0.9; 3], [0.7; 3]));
    // a light that reaches as far as the area's own and no further is no sun, nor is one from below
    w.lit_range[sun] = 1000.0;
    assert_eq!(w.frame(&mut rig, &p).flags & did::SUN, 0);
    (w.lit_range[sun], w.lit_pos[sun]) = (5000.0, [3.0, 0.0, -4.0]);
    assert_eq!(w.frame(&mut rig, &p).flags, did::AMBIENT | did::DIFFUSE);
    // and one at the origin comes from nowhere
    w.lit_pos[sun] = [0.0; 3];
    assert_eq!(w.frame(&mut rig, &p).flags, did::AMBIENT);
    // under one object's lights the area's go out
    assert_eq!(w.frame(&mut rig, &Pass { blind: 99, ..p }).flags, 0);
}

#[test]
fn who_is_gone_fades() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let lamps: Vec<usize> = (0..20).map(|k| w.lamp(&mut rig, o, k as f32)).collect();
    let p = Pass { fade: 3, ..pass() };
    w.frame(&mut rig, &p);
    rig.drop_part(lamps[4] as i32);
    let mut reach = Vec::new();
    for _ in 0..4 {
        w.frame(&mut rig, &p);
        assert_eq!(rig.head.live, 19);
        reach.push((rig.head.ghosts, rows(&rig).get(19).map(|r| (r.0, r.1))));
    }
    let id = lamps[4] as i64 + 1;
    assert_eq!(reach, [(1, Some((id, 6.0))), (1, Some((id, 4.0))), (1, Some((id, 2.0))), (0, None)]);
    // one that comes back is lit at once
    rig.drop_part(lamps[5] as i32);
    w.frame(&mut rig, &p);
    rig.file(lamps[5] as i32, AT_REST);
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count), (0, 19));
    // more than a few at once are an area that went
    lamps[..2].iter().for_each(|l| rig.drop_part(*l as i32));
    w.frame(&mut rig, &p);
    assert_eq!(rig.head.ghosts, 2);
    rig.drop_all();
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count, rig.head.filed), (0, 0, 0));
    // no time to fade in, a light that goes in the frame the last one fades, and another world
    rig.file(lamps[0] as i32, AT_REST);
    w.frame(&mut rig, &p);
    rig.drop_all();
    w.frame(&mut rig, &Pass { fade: 0, ..p });
    assert_eq!(rig.head.ghosts, 0);
    rig.file(lamps[0] as i32, AT_REST);
    w.frame(&mut rig, &p);
    rig.revoke();
    rig.drop_all();
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count), (0, 0));
}

#[test]
fn the_bake_hears_of_who_holds_still() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (wall, crate_) = (w.object(STATIC), w.object(0));
    let (l, a) = (w.row(wall, 1.0), w.lamp(&mut rig, crate_, 2.0));
    w.part_fact[a].flags |= facts::STATIC;
    let dark = w.row(wall, 3.0);
    w.lit_colour[dark] = [-1.0; 3];
    let p = Pass { fade: 3, ..pass() };
    let heard = |did: &Did| {
        // SAFETY: the rig has not been called since.
        let c = unsafe { core::slice::from_raw_parts(did.candidates, did.count as usize) };
        c.iter().map(|c| (c.id, c.row)).collect::<Vec<_>>()
    };
    let did = w.frame(&mut rig, &p);
    assert_eq!((heard(&did), did.plain), (vec![(lit_id(l), 0), (a as i64 + 1, 2)], 0));
    // under one object's lights the bake hears of the others too, which have no row
    let did = w.frame(&mut rig, &Pass { blind: crate_, ..p });
    assert_eq!((heard(&did), rig.head.live), (vec![(lit_id(l), -1), (a as i64 + 1, 0)], 1));
    // the crate's lamp moves while the bake has all that stand: whether it is one of the bake's is C#'s to find out before anybody fades
    w.frame(&mut rig, &p);
    w.part_world[a][12] = 2.5;
    w.frame(&mut rig, &p);
    w.part_world[a][12] = 2.6;
    let synced = Pass { flags: flags::SYNCED, ..p };
    let did = w.frame(&mut rig, &synced);
    assert_eq!((did.how, did.flags, heard(&did), did.still), (how::REPLAYED, did::FADE_LATER, vec![(a as i64 + 1, 2)], 0));
    rig.fade(3);
    assert_eq!(w.frame(&mut rig, &synced).how, how::KEPT);
    // it is: all are walked, and what this frame lost is still known
    w.part_world[a][12] = 2.7;
    w.frame(&mut rig, &synced);
    let v = rig.view();
    w.tell(&v, true);
    // SAFETY: as in `World::frame`.
    let did = unsafe { rig.walk(&Pass { flags: flags::SYNCED | flags::WHOLE, ..p }) };
    assert_eq!((did.how, rig.head.count, rig.head.ghosts), (how::WHOLE, 3, 0));
    assert_eq!(w.frame(&mut rig, &p).how, how::KEPT);
}

#[test]
fn a_light_of_both_lists_is_one() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let (a, l) = (w.lamp(&mut rig, o, 2.0), w.row(o, 1.0));
    (w.part_lit[a], w.lit_part[l]) = (l as i32, a as i32);
    rig.changed();
    let p = pass();
    w.frame(&mut rig, &p);
    assert_eq!((ids(&rig), rig.head.counts.deduped), (vec![lit_id(l)], 1));
    // an animation on the part drives it
    (w.part_anim[a], w.part_radius[a], w.part_mul[a], w.part_colour[a]) = (7, 6.0, 2.0, [0.25; 3]);
    assert_eq!((w.frame(&mut rig, &p).how, rows(&rig)[0].1, rig.rows.colour[0]), (how::PARTIAL, 12.0, [0.25; 3]));
    // the row is somebody else's now
    w.lit_obj[l] = 0;
    rig.changed();
    w.frame(&mut rig, &p);
    assert_eq!(ids(&rig), [a as i64 + 1]);
}

#[test]
fn what_makes_no_sense_changes_nothing() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let a = w.lamp(&mut rig, o, 2.0);
    let rev = rig.head.rev;
    for part in [-1, PARTS as i32, i32::MAX, i32::MIN] {
        rig.file(part, AT_REST);
        rig.drop_part(part);
    }
    rig.file(a as i32, Rest::default());
    rig.drop_part(a as i32 + 1);
    assert_eq!((rig.head.filed, rig.head.rev, rig.rest[0]), (1, rev, AT_REST));
    // a part that is none, one whose object is none, and rows full of what no light has
    let (b, c) = (w.lamp(&mut rig, 0xffff_ffff, 1.0), w.lamp(&mut rig, o, 1.0));
    w.part_fact[c] = Fact::default();
    w.part_lit[a] = i32::MIN;
    for (k, v) in [f32::NAN, f32::INFINITY, -1.0, 0.0].into_iter().enumerate() {
        let l = w.row(o, v);
        w.lit_part[l] = [i32::MAX, i32::MIN, PARTS as i32, -2][k];
        match k {
            1 => w.lit_mul[l] = v,
            2 => w.lit_colour[l] = [v, f32::NAN, 0.0],
            _ => w.lit_range[l] = v,
        }
    }
    w.frame(&mut rig, &pass());
    assert_eq!((ids(&rig), rig.head.counts.skipped, rig.part[1]), (vec![a as i64 + 1], 5, b as i32));
    // a full rig says so
    for part in 0..ROWS.min(PARTS) as i32 {
        rig.file(part, AT_REST);
    }
    assert_eq!(rig.head.filed, PARTS as i32);
    rig.drop_all();
    assert!(rig.index_of.iter().all(|i| *i == 0));
}

/// What the rows, the casters and the flames hang on is what a frame may be kept for: a pulse that starts at the very reach the lamp has
/// at rest, and a lamp that somebody takes into his hand.
#[test]
fn a_kept_rig_hears_of_a_flame_and_of_a_holder() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let torch = w.object(0);
    let a = w.lamp(&mut rig, torch, 3.0);
    let mut p = Pass { time: 1.0, ..pass() };
    w.frame(&mut rig, &p);
    assert_eq!((w.frame(&mut rig, &p).how, rig.flames.len()), (how::KEPT, 0));

    (w.part_anim[a], w.part_radius[a]) = (crate::alloy::db::scene_db::LIT_ANIM_RADIUS, AT_REST.radius);
    (w.part_fact[a].reach_low, w.part_fact[a].reach_high) = (1.0, AT_REST.radius);
    assert_ne!(w.frame(&mut rig, &p).how, how::KEPT);
    let first = rig.rows.colour[0];
    p.time = 1.3;
    assert_eq!((w.frame(&mut rig, &p).how, rig.flames.len()), (how::KEPT, 1));
    assert_ne!(rig.rows.colour[0], first, "it flickers");

    w.part_fact[a].flags |= facts::CARRIED;
    assert_ne!(w.frame(&mut rig, &p).how, how::KEPT);
    assert_eq!(rig.casters.carried[0], 1);
}

/// A lamp stands on a cart, and a man takes the cart; another cart has a lamp that nobody takes.
#[test]
fn who_holds_the_holder_holds_the_lamp() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let [lamp, cart, man, other] = [STATIC, STATIC, 0, STATIC].map(|f| w.object(f));
    (w.obj_attach[index(lamp)], w.obj_attach[index(other)]) = (cart, 0);
    let (l, beside) = (w.row(lamp, 1.0), w.row(other, 5.0));
    (w.lit_shadow[l], w.lit_shadow[beside]) = (1, 1);
    let p = pass();
    w.frame(&mut rig, &p);
    assert_eq!((w.frame(&mut rig, &p).how, rig.still.len()), (how::KEPT, 2));
    for (by, carried) in [(man, facts::CARRIED), (0, facts::STATIC)] {
        w.obj_attach[index(cart)] = by;
        w.objects.mark(index(cart), 1, |_| true);
        w.lit_fact[l].flags = facts::KNOWN | carried;
        w.frame(&mut rig, &p);
        let k = (0..2).find(|k| rig.casters.id[*k] == lit_id(l)).expect("it casts");
        assert_eq!((rig.casters.carried[k] != 0, rig.still.len()), (carried == facts::CARRIED, 1));
    }
}

/// Nobody takes the marks of the light table, and a row is marked from the day it is made.
#[test]
fn a_lamp_that_stands_is_heard_each_time_it_changes() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let wall = w.object(STATIC);
    let l = w.row(wall, 1.0);
    let p = pass();
    w.frame(&mut rig, &p);
    assert_eq!(rig.still.len(), 1);
    for red in [0.5, 0.25, 1.0] {
        w.lit_colour[l][0] = red;
        w.lights.mark(l, 1, |_| false);
        assert_eq!((w.frame(&mut rig, &p).how, rig.rows.colour[0][0], rig.still.len()), (how::WHOLE, red, 1));
        assert_eq!(w.frame(&mut rig, &p).how, how::KEPT);
    }
    // its row is another's in the same frame
    let id = l as u32 | (w.lights.gen_word(l) & 0xfff) << 20;
    assert!(w.lights.free(id, |_| false));
    assert_eq!(w.row(wall, 7.0), l);
    assert_eq!((w.frame(&mut rig, &p).how, rig.rows.pos_range[0][0]), (how::WHOLE, 7.0));
}

/// The least colour there is goes to nothing in the lower half of its wave, and comes back.
#[test]
fn a_flame_that_goes_dark_burns_again() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let a = w.lamp(&mut rig, o, 0.0);
    w.part_fact[a] = Fact { flags: facts::KNOWN, strength_low: 0.001, strength_high: 2.0, ..Fact::default() };
    (w.part_anim[a], w.part_colour[a], w.part_mul[a]) = (5, [f32::from_bits(1), 0.0, 0.0], 2.0);
    let (mut dark, mut kept) = (0, 0);
    for k in 0..80 {
        let time = k as f32 * 0.07;
        let how = w.frame(&mut rig, &Pass { time, ..pass() }).how;
        let lit = flicker_wave(time, flicker_phase_from_id(a as i64 + 1), 1.0 - 0.001 / 2.0) > 0.5;
        assert_eq!(rig.head.live, i32::from(lit), "at {time}");
        dark += usize::from(!lit);
        kept += usize::from(how == how::KEPT);
    }
    assert!(dark > 10 && kept > 10, "{dark} dark, {kept} kept");
}

/// All that a light has stays, and it is somebody else's: who sees by their own lights alone sees another one.
#[test]
fn a_light_that_changes_hands_is_looked_at_again() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (one, other) = (w.object(0), w.object(0));
    let l = w.row(one, 1.0);
    w.lit_fact[l].flags = facts::KNOWN;
    let p = Pass { blind: other, ..pass() };
    w.frame(&mut rig, &p);
    assert_eq!((w.frame(&mut rig, &p).how, rig.head.live), (how::KEPT, 0));
    w.lit_obj[l] = other;
    assert_eq!((w.frame(&mut rig, &p).how, rig.head.live), (how::PARTIAL, 1));
}

/// The cubes are bound behind the walk, and not at all while the shadows are off.
#[test]
fn a_walk_leaves_no_row_a_cube() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (torch, wall) = (w.object(0), w.object(STATIC));
    let a = w.lamp(&mut rig, torch, 3.0);
    w.row(wall, 9.0);
    let p = Pass { flags: flags::SYNCED, ..pass() };
    w.frame(&mut rig, &p);
    w.part_world[a][12] = 4.0;
    for did in [how::PARTIAL, how::REPLAYED] {
        rig.rows.slot[..2].fill(5);
        w.part_world[a][12] += 1.0;
        assert_eq!((w.frame(&mut rig, &p).how, &rig.rows.slot[..2]), (did, &[-1, -1][..]));
    }
}

#[test]
fn a_cube_is_bound_to_its_light() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (torch, wall) = (w.object(0), w.object(STATIC));
    let (a, l) = (w.lamp(&mut rig, torch, 3.0), w.row(wall, 9.0));
    let b = w.lamp(&mut rig, torch, 4.0);
    let (a_id, b_id) = (a as i64 + 1, b as i64 + 1);
    let p = pass();
    let slots = |rig: &Rig| rig.rows.id[..rig.head.count as usize].iter().copied().zip(rig.rows.slot.iter().copied()).collect::<Vec<_>>();
    w.frame(&mut rig, &p);
    // the first of two that say the same has it, and a cube of nobody is nobody's
    assert_eq!(rig.bind(&[0, b_id, 77, lit_id(l), b_id]), 2);
    assert_eq!(slots(&rig), [(lit_id(l), 3), (a_id, -1), (b_id, 1)]);
    rig.rows.slot[1] = 9;
    assert_eq!((w.frame(&mut rig, &p).how, rig.bind(&[0, b_id, 77, lit_id(l), b_id])), (how::KEPT, 2));
    assert_eq!(slots(&rig)[1], (a_id, 9), "nothing is written while the rows and the cubes stand");
    rig.head.scene = 0;
    assert_eq!((rig.bind(&[0, b_id, 77, lit_id(l), b_id]), slots(&rig)[1]), (2, (a_id, -1)));
    rig.head.scene = p.scene;
    assert_eq!((rig.bind(&[a_id]), slots(&rig)), (1, vec![(lit_id(l), -1), (a_id, 0), (b_id, -1)]));
    // as many as before, and others: the rows are those of the last frame
    assert_eq!((w.frame(&mut rig, &p).how, rig.bind(&[b_id]), slots(&rig)), (how::KEPT, 1, vec![(lit_id(l), -1), (a_id, -1), (b_id, 0)]));
    assert_eq!((rig.bind(&[a_id]), slots(&rig)[1]), (1, (a_id, 0)));
    // the rows are others: a light went, and one is fading
    rig.drop_part(a as i32);
    w.frame(&mut rig, &Pass { fade: 3, ..p });
    assert_eq!((rig.bind(&[a_id]), slots(&rig)), (1, vec![(lit_id(l), -1), (b_id, -1), (a_id, 0)]));
    assert_eq!((rig.bind(&[]), slots(&rig)[2]), (0, (a_id, -1)));
    // many of one cell, and more than there may be
    let many = (1..200).map(|k| k * 256).chain([b_id]).collect::<Vec<_>>();
    assert_eq!((rig.bind(&many), slots(&rig)[1]), (0, (b_id, -1)));
    assert_eq!((rig.bind(&many[100..]), slots(&rig)[1]), (1, (b_id, 99)));
}

/// Who fades when the world ends is out, though nothing else changes, and who goes after that fades again.
#[test]
fn a_world_that_ends_leaves_none_fading() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let lamps: Vec<usize> = (0..3).map(|k| w.lamp(&mut rig, o, k as f32)).collect();
    let p = Pass { fade: 4, ..pass() };
    w.frame(&mut rig, &p);
    rig.drop_part(lamps[0] as i32);
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count), (1, 3));
    rig.revoke();
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count, ids(&rig).len()), (0, 2, 2));
    w.frame(&mut rig, &p);
    rig.drop_part(lamps[1] as i32);
    w.frame(&mut rig, &p);
    assert_eq!((rig.head.ghosts, rig.head.count), (1, 2));
}

/// A flame fades from what it was in the last frame, not from what it was when the lights were last walked.
#[test]
fn a_flame_fades_from_what_it_was() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let o = w.object(0);
    let a = w.lamp(&mut rig, o, 0.0);
    w.part_fact[a] = Fact { flags: facts::KNOWN, strength_low: 1.0, strength_high: 2.0, ..Fact::default() };
    (w.part_anim[a], w.part_mul[a]) = (4, 2.0);
    let at = |time| Pass { time, fade: 2, overbright: 1.0, ..pass() };
    w.frame(&mut rig, &at(0.0));
    let first = rig.rows.colour[0];
    assert_eq!(w.frame(&mut rig, &at(0.7)).how, how::KEPT);
    let (colour, reach) = (rig.rows.colour[0], rig.rows.pos_range[0][3]);
    assert_ne!(colour, first);
    rig.drop_part(a as i32);
    w.frame(&mut rig, &at(0.8));
    let left = scene_ghost_scale_k(2, 2);
    assert_eq!((rig.head.ghosts, rig.rows.colour[0], rig.rows.pos_range[0][3]), (1, colour.map(|c| c * left), reach * left));
}
