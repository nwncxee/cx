//! C ABI of the transform step (`cx_core::alloy::db::transforms`), C# side `managed/Alloy/Db/DbXform.Native.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_xforms_new`] answered and not given back. The game thread alone makes these calls, and nobody writes to what they read of the
//! scene meanwhile but a stage worker to the matrices of its parts.

use alloc::boxed::Box;

use cx_core::alloy::db::transforms::{Ask, Event, Gate, Head, Level, Looks, Row, Shell, View, World, Xforms, ask};
use cx_core::alloy::tails::types::CullPlanePod;
use cx_host::services::alloy::transforms::live;

use crate::{laid_out, layout};

/// The step, and the scene it goes over.
pub struct Transforms {
    pub(super) of: Xforms,
    pub(super) world: World,
}

/// The lamps a view may be lit by: `n` places and reaches, how far from `focus` one may be.
#[repr(C)]
pub struct Lit {
    pub pos: *const [f32; 3],
    pub reach: *const f32,
    pub n: i32,
    pub far: f32,
    pub focus: [f32; 3],
}

/// Every struct of this ABI, as `DbAnim.OpenXforms` measures it.
const LAYOUT: [usize; 116] = layout! {
    Row { flags composed_at from_pos from_rot from_scale from_attach vis_scale kid_head kid_next kid_of marks snap_mode carried model parts_at snap_part snap_gen snap_scales snap_to
        tree_gen bound told_pos told_rot pad }
    Head { events events_n pose_gen total snaps too_deep no_part rings by_behaviour foreign beside placed deep_kids unchanged on_piece by_mode by_cause composed parts lod_gen lod_n
        lod_swaps lod_held lod_settled scales objects_to parts_to unsettled interface lod_eye lod_mark ask }
    Ask { word obj id part travels pos rot scale }
    Event { what obj told value }
    Level { near far levels at }
    Gate { planes sun longest on lamps_n lamps }
    CullPlanePod { nx ny nz offset }
    Looks { pos fwd fovy aspect near far sun longest }
    Lit { pos reach n far focus }
    Shell { behaviour pos rot piece }
    View { head rows counts levels lod_list gate }
};

/// The step over the scene database there is, whose objects have shells as `shell` says; `view` is where C# finds it for as long as it lives. Null
/// when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_new(shell: *const Shell, view: *mut View, theirs: *const i32, n: i32) -> *mut Transforms {
    // SAFETY: `shell` and `view` are one each, and `theirs` has `n` numbers.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) || shell.is_null() || view.is_null() {
            return core::ptr::null_mut();
        }
        open(live(shell.read()), view)
    }
}

/// # Safety
/// `view` has room for one, and `world` is one.
unsafe fn open(world: World, view: *mut View) -> *mut Transforms {
    let t = Box::into_raw(Box::new(Transforms { of: Xforms::new(world.object_count, world.part_count), world }));
    // SAFETY: just made, and it stays where it is.
    unsafe { view.write((*t).of.view()) };
    t
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_free(t: *mut Transforms) {
    if !t.is_null() {
        // SAFETY: the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Row `i` when there is one.
fn row(t: &Transforms, i: i32) -> Option<usize> {
    usize::try_from(i).ok().filter(|&i| i < t.world.object_count)
}

/// Composes object `i`: see [`Xforms::one`]. What C# is asked, or 0 when it is done.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_one(t: *mut Transforms, i: i32, why: u8, way: u8) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    row(t, i).map_or(ask::NOTHING, |i| t.of.one(&t.world, i, why, way))
}

/// Whether [`cxrs_xforms_one`] would find nothing to do for object `i`: see [`Xforms::rests`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_rests(t: *mut Transforms, i: i32) -> u8 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    row(t, i).map_or(0, |i| u8::from(t.of.rests(&t.world, i)))
}

/// Composes what was marked, then the object `then` unless that is 0: see [`Xforms::pending`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_pending(t: *mut Transforms, interface: f32, then: u32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.pending(&t.world, interface, (then != 0).then_some(then))
}

/// See [`Xforms::settle`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_settle(t: *mut Transforms, interface: f32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.settle(&t.world, interface)
}

/// For checks: whether [`cxrs_xforms_settle`] would do nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_settled(t: *const Transforms, interface: f32) -> u8 {
    // SAFETY: the module's.
    let t = unsafe { &*t };
    u8::from(t.of.settled(&t.world, interface))
}

/// Goes on with the answer C# wrote where the question was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_answered(t: *mut Transforms) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.answered(&t.world)
}

/// Row `i` is a new object's: see [`Xforms::seat`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_seat(t: *mut Transforms, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = row(t, i) {
        t.of.seat(&t.world, i);
    }
}

/// See [`Xforms::let_go`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_let_go(t: *mut Transforms, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = row(t, i) {
        t.of.let_go(&t.world, i);
    }
}

/// Object `i` has another tree than the `n` parts from `first` on: see [`Xforms::new_tree`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_new_tree(t: *mut Transforms, i: i32, first: i32, n: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = row(t, i) {
        let first = usize::try_from(first).unwrap_or(usize::MAX);
        t.of.new_tree(i, first..first.saturating_add(usize::try_from(n).unwrap_or(0)));
    }
}

/// See [`Xforms::set_levels`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_set_levels(t: *mut Transforms, i: i32, levels: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = row(t, i) {
        t.of.set_levels(i, levels);
    }
}

/// See [`Xforms::choose_levels`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_choose_levels(t: *mut Transforms, scene: i32, x: f32, y: f32, z: f32, enabled: u8, reach: f32, band: f32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Ok(scene) = usize::try_from(scene) {
        t.of.choose_levels(&t.world, scene, [x, y, z], enabled != 0, reach, band);
    }
}

/// Holds objects against what `looks` sees from now on, and takes the lamps of `lit` that shade it; either may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_look(t: *mut Transforms, looks: *const Looks, lit: *const Lit) {
    // SAFETY: the module's; each is one or null, and the lamps are as many as they say.
    unsafe {
        let gate = &mut (*t).of.gate;
        if let Some(looks) = looks.as_ref() {
            gate.look(looks);
        }
        if let Some(l) = lit.as_ref() {
            let n = if l.pos.is_null() || l.reach.is_null() { 0 } else { usize::try_from(l.n).unwrap_or(0) };
            gate.light(l.focus, l.far, (0..n).map(|k| (l.pos.add(k).read(), l.reach.add(k).read())));
        }
    }
}

/// Whether object `i` sits a step out: see [`Xforms::out_of_view`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_out_of_view(t: *const Transforms, i: i32) -> u8 {
    // SAFETY: the module's.
    let t = unsafe { &*t };
    row(t, i).map_or(0, |i| u8::from(t.of.out_of_view(&t.world, i)))
}

/// Looks at every object at once, for a check: see [`Xforms::audit_all`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_audit(t: *mut Transforms) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.audit_all(&t.world);
}

/// How many of the `k`th kind the last whole walk found, below 0 past the last, and what that is called: see [`Xforms::audited`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_xforms_audited(t: *const Transforms, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).of.audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::alloc::{Layout, alloc_zeroed, dealloc};
    use alloc::vec::Vec;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::record_table::RecordTable;

    const OBJECTS: usize = 6;
    const PARTS: usize = 12;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let mut tables = [RecordTable::new(OBJECTS, false, true), RecordTable::new(PARTS, true, false), RecordTable::new(4, false, false)];
        let mut mem = Vec::new();
        let mut col = |bytes: usize| {
            let l = Layout::from_size_align(bytes, 16).unwrap();
            // SAFETY: it has a size.
            mem.push((unsafe { alloc_zeroed(l) }, l));
            mem[mem.len() - 1].0
        };
        let mut o = |size: usize| col(OBJECTS * size);
        let (man, hat) = (tables[0].alloc(), tables[0].alloc());
        let first = tables[1].alloc_run(2).unwrap();
        let (scene, t) = (tables[2].alloc(), tables.as_mut_ptr());
        // SAFETY: a table each.
        let (objects, parts, scenes) = unsafe { (t, t.add(1), t.add(2)) };
        let shell = Shell { behaviour: 0, pos: 8, rot: 20, piece: 1 };
        let mut world = World {
            objects, parts, scenes, object_count: OBJECTS, part_count: PARTS, scene_count: 4, shell,
            obj_pos: o(12).cast(), obj_rot: o(16).cast(), obj_scale: o(4).cast(), obj_world: o(64).cast(), obj_sphere: o(16).cast(), obj_attach_to: o(4).cast(), obj_attach_part: o(4).cast(),
            obj_attach_mode: o(1), obj_part_first: o(4).cast(), obj_part_count: o(4).cast(), obj_flags: o(2).cast(), obj_seam_flags: o(4).cast(), obj_run_root: o(4).cast(), obj_scene: o(4).cast(),
            obj_kind: o(1), obj_facade: o(8).cast(), obj_lod_shown: o(1), obj_seam_prev: o(12).cast(), obj_mist_prev: o(12).cast(), kid_parent: o(4).cast(), text_offset: o(12).cast(),
            text_behaviour: o(8).cast(), hit_class: o(1), hit_radius: o(4).cast(), part_obj: null(), part_parent: null(), part_ref_obj: null(), part_pos: null(), part_rot: null(), part_scale: null(),
            part_world: null_mut(), scene_is_world: null(),
        };
        let mut shells = [[0_u64; 6]; OBJECTS];
        let shells: *mut [u64; 6] = shells.as_mut_ptr();
        (world.part_obj, world.part_parent, world.part_ref_obj) = (col(PARTS * 4).cast(), col(PARTS * 4).cast(), col(PARTS * 4).cast());
        (world.part_pos, world.part_rot, world.part_scale, world.part_world) = (col(PARTS * 12).cast(), col(PARTS * 16).cast(), col(PARTS * 4).cast(), col(PARTS * 64).cast());
        world.scene_is_world = col(4);
        let (m, h) = ((man & 0xF_FFFF) as usize, (hat & 0xF_FFFF) as usize);
        // SAFETY: every row written is one of the columns above, every pointer handed over is to a local with room, and the step is freed once.
        unsafe {
            for i in [m, h] {
                world.obj_pos.add(i).write([i as f32, 0.0, 0.0]);
                world.obj_rot.add(i).write([0.0, 0.0, 0.0, 1.0]);
                world.obj_scale.cast_mut().add(i).write(1.0);
                world.obj_attach_part.cast_mut().add(i).write(-1);
                world.obj_scene.cast_mut().add(i).write(scene);
                world.obj_facade.cast_mut().add(i).write(shells.add(i) as usize);
            }
            world.obj_part_first.cast_mut().add(m).write(first as i32);
            world.obj_part_count.cast_mut().add(m).write(2);
            for p in first..first + 2 {
                world.part_obj.cast_mut().add(p).write(man);
                world.part_parent.cast_mut().add(p).write(if p == first { -1 } else { first as i32 });
                world.part_pos.cast_mut().add(p).write([0.0, 0.0, 1.0]);
                world.part_rot.cast_mut().add(p).write([0.0, 0.0, 0.0, 1.0]);
                world.part_scale.cast_mut().add(p).write(1.0);
            }
            world.scene_is_world.cast_mut().add(1).write(1);

            let (ours, n) = (LAYOUT.map(|n| n as i32), LAYOUT.len() as i32);
            let mut other = ours;
            other[7] += 4;
            let mut view = core::mem::MaybeUninit::<View>::uninit();
            assert!(cxrs_xforms_new(&shell, view.as_mut_ptr(), other.as_ptr(), n).is_null());
            assert!(cxrs_xforms_new(null(), view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_xforms_new(&shell, null_mut(), ours.as_ptr(), n).is_null());
            let t = open(world, view.as_mut_ptr());
            let view = view.assume_init();
            // no such rows
            for i in [-1, OBJECTS as i32, i32::MIN, i32::MAX] {
                assert_eq!((cxrs_xforms_one(t, i, 0, 0), cxrs_xforms_rests(t, i)), (ask::NOTHING, 0));
                cxrs_xforms_seat(t, i);
                cxrs_xforms_let_go(t, i);
                cxrs_xforms_new_tree(t, i, i, i);
                cxrs_xforms_set_levels(t, i, 3);
                assert_eq!(cxrs_xforms_out_of_view(t, i), 0);
            }
            for i in [m, h] {
                cxrs_xforms_seat(t, i as i32);
                (*view.rows.add(i)).bound = 1.0;
                (*view.rows.add(i)).model = 1;
                (*world.objects).mark(i, 1, |_| false);
            }
            world.obj_attach_to.cast_mut().add(h).write(man);
            world.obj_attach_part.cast_mut().add(h).write(first as i32 + 1);
            assert_eq!((cxrs_xforms_settled(t, 1.0), cxrs_xforms_settle(t, 1.0), cxrs_xforms_settled(t, 1.0)), (0, ask::NOTHING, 1));
            assert_eq!((*world.obj_pos.add(h), *world.obj_sphere.add(h)), ([m as f32, 0.0, 2.0], [m as f32, 0.0, 2.0, 1.0]));
            assert_eq!((cxrs_xforms_rests(t, m as i32), cxrs_xforms_rests(t, h as i32)), (1, 1));
            let head = &raw const *view.head;
            assert!((*head).events_n > 0 && !(*head).events.is_null() && *view.counts.add(h) > 0);

            // a question, its answer, and an answer to none
            shells.add(h).cast::<u64>().write(77);
            world.obj_attach_to.cast_mut().add(h).write(0);
            assert_eq!(cxrs_xforms_pending(t, 1.0, hat), ask::BEHAVIOUR);
            assert_eq!(((*head).ask.obj, (*head).ask.word), (h as i32, 77));
            (*view.head).ask.part = i32::MAX;
            assert_eq!((cxrs_xforms_answered(t), (*head).no_part, cxrs_xforms_answered(t)), (ask::NOTHING, 1, ask::NOTHING));
            assert_eq!(cxrs_xforms_pending(t, 1.0, u32::MAX), ask::NOTHING);
            cxrs_xforms_new_tree(t, m as i32, first as i32, i32::MAX);

            cxrs_xforms_set_levels(t, m as i32, 3);
            ((*view.levels.add(m)).near, (*view.levels.add(m)).far) = (5.0, 9.0);
            for (scene, y) in [(-1, 0.0), (99, 50.0), (1, -100.0)] {
                cxrs_xforms_choose_levels(t, scene, 0.0, y, 0.0, 1, 1.0, 0.0);
            }
            assert_eq!((*world.obj_lod_shown.add(m), (*head).lod_n, *view.lod_list), (1, 1, m as i32));

            let looks = Looks { pos: [0.0; 3], fwd: [0.0, -1.0, 0.0], fovy: 45.0, aspect: 1.0, near: 0.1, far: 50.0, sun: [0.0; 3], longest: 0.0 };
            let (at, reach) = ([[0.0, -9.0, 0.0]], [2.0]);
            cxrs_xforms_look(t, null(), null());
            cxrs_xforms_look(t, &looks, &Lit { pos: null(), reach: null(), n: 9, far: 0.0, focus: [0.0; 3] });
            assert_eq!((*view.gate).lamps_n, 0);
            cxrs_xforms_look(t, &looks, &Lit { pos: at.as_ptr(), reach: reach.as_ptr(), n: 1, far: 0.0, focus: [0.0; 3] });
            assert_eq!(((*view.gate).lamps_n, cxrs_xforms_out_of_view(t, m as i32)), (1, 0));
            world.obj_sphere.add(m).write([0.0, 90.0, 0.0, 1.0]);
            assert_eq!(cxrs_xforms_out_of_view(t, m as i32), 1);
            let (mut called, mut len) = (null(), 0);
            cxrs_xforms_audit(t);
            assert_eq!((-1..=8).map(|k| cxrs_xforms_audited(t, k, &mut called, &mut len)).collect::<Vec<_>>(), [-1, 0, 0, 0, 0, 0, 0, 0, 0, -1]);
            assert!(len > 0 && !called.is_null());
            cxrs_xforms_let_go(t, m as i32);
            assert_eq!((*head).lod_n, 0);
            cxrs_xforms_free(t);
            cxrs_xforms_free(null_mut());
            for (at, l) in mem {
                dealloc(at, l);
            }
        }
    }
}
