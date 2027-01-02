//! C ABI of what an animated object does in a frame (`cx_core::alloy::db::steps`), C# side `managed/Alloy/Db/DbAnim.Steps.cs`.
//!
//! A call that answers another number than 0 asks for something: C# works off what it is told, does it, and calls [`cxrs_steps_answered`], until it is
//! 0. While it does it may make any call of these again.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_steps_new`] answered: it lives as long as the game, and so do the two steps it was given. The game thread alone makes these
//! calls, and nobody writes to what they read of the scene meanwhile but a stage worker to the matrices of its parts.

use alloc::boxed::Box;

use cx_core::alloy::db::cloths::Cloths;
use cx_core::alloy::db::poses::Poses;
use cx_core::alloy::db::skins::Skins;
use cx_core::alloy::db::steps::{Ask, Head, Input, Look, Play, Rate, Row, Run, Steps, Told, View, World};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};
use cx_host::services::alloy::steps::live;

use super::posing::{C, Poser};
use super::transforms::Transforms;
use crate::{laid_out, layout};

/// The step, and the scene it goes over.
pub struct Stepper {
    of: Steps,
    pub(super) world: World,
}

/// Every struct of this ABI, as `DbAnim.OpenSteps` measures it.
const LAYOUT: [usize; 152] = layout! {
    Row { run_n dangly skin light band stitch look behaves active_at block_at anim_at speed speed_to speed_rate vis_to vis_rate due overdue held far queued pad cloak }
    Ask { id clip which dt yes yaw pitch }
    Told { what obj on value was now }
    Head { told runs told_n runs_n out depth frame settling layer curved eased driven cloaks pad ask objects skipped idle runs_done crossfades dropped look_ats queue_full no_block traced
        skin_only world_walks panel_walks world_steps world_held clips_n cloaks_swung }
    Run { clip flags rate prev time blend fade pos_scale done pad }
    Look { target at head yaw_limit pitch_limit max_dist rot weight aimed aim_yaw aim_pitch }
    Rate { eye origin on world_active pad pass world_pass overdue_flushes player last_scene seen last_seen ranked crowd_scale rank dist mid far very_far deferred rigid walls no_camera
        ranks }
    Input { scene dt dist eye eye_known looks_known levels pad player interface level_reach level_band looks lit_n lit_pos lit_reach lit_focus lit_far }
    Play { speed fade flags reuse clip scale }
    View { head rows looks rate passes }
};

/// The step over the scene database there is, with the two steps it has pose and compose; `view` is where C# finds it for as long as it lives. Null
/// when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
///
/// # Safety
/// `xforms`, `poser`, `skins`, `cloths` and `poses` are what those five answered, `view` has room for one, and `theirs` has `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_new(
    xforms: *mut Transforms, poser: *mut Poser, skins: *mut Skins, cloths: *mut Cloths, poses: *mut Poses, view: *mut View, theirs: *const i32, n: i32,
) -> *mut Stepper {
    // SAFETY: the caller's.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) || xforms.is_null() || poser.is_null() || skins.is_null() || cloths.is_null() || poses.is_null() || view.is_null() {
            return core::ptr::null_mut();
        }
        open(live((*xforms).world, (*poser).world, &raw mut (*xforms).of, &raw mut (*poser).of, skins, cloths, poses), view)
    }
}

/// # Safety
/// `view` has room for one, and `world` is one.
unsafe fn open(world: World, view: *mut View) -> *mut Stepper {
    let t = Box::into_raw(Box::new(Stepper { of: Steps::new(world.x.object_count, world.x.scene_count, now_ns), world }));
    // SAFETY: just made, and it stays where it is.
    unsafe { view.write((*t).of.view()) };
    t
}

/// Nanoseconds of a clock that only goes forward.
fn now_ns() -> i64 {
    monotonic_ticks().wrapping_mul(1_000_000_000 / tick_frequency().max(1))
}

impl Stepper {
    /// Row `i` when there is one.
    fn row(&self, i: i32) -> Option<usize> {
        usize::try_from(i).ok().filter(|&i| i < self.world.x.object_count)
    }
}

/// See [`Steps::animate`].
///
/// # Safety
/// `by` is one, and its lamps are as many as it says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_animate(t: *mut Stepper, by: *const Input) -> i32 {
    // SAFETY: the caller's.
    unsafe { (*t).of.animate::<C>(&(*t).world, &*by) }
}

/// See [`Steps::answered`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_answered(t: *mut Stepper) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.answered::<C>(&t.world)
}

/// See [`Steps::drop_to`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_drop_to(t: *mut Stepper, depth: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.drop_to(&t.world, depth);
}

/// See [`Steps::step`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_step(t: *mut Stepper, id: u32, dt: f32, depth: i32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.step::<C>(&t.world, id, dt, depth)
}

/// See [`Steps::part`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_part(t: *mut Stepper, id: u32, dt: f32, which: i32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.part::<C>(&t.world, id, dt, which)
}

/// See [`Steps::alone`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_alone(t: *mut Stepper, id: u32, dt: f32, interface: f32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.alone::<C>(&t.world, id, dt, interface)
}

/// See [`Steps::play`].
///
/// # Safety
/// `of` is one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_play(t: *mut Stepper, id: u32, of: *const Play) -> i32 {
    // SAFETY: the caller's.
    unsafe { (*t).of.play::<C>(&(*t).world, id, of.read()) }
}

/// See [`Steps::compose`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_compose(t: *mut Stepper, i: i32, why: u8, way: u8) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.row(i).map_or(0, |i| t.of.compose::<C>(&t.world, i, why, way))
}

/// See [`Steps::pending`]; `then` is nobody when it is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_pending(t: *mut Stepper, interface: f32, then: u32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.pending::<C>(&t.world, interface, (then != 0).then_some(then))
}

/// See [`Steps::settle`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_settle(t: *mut Stepper, interface: f32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.settle::<C>(&t.world, interface)
}

/// States an animation, whose `n` marks are at `times`: see [`Steps::clip`].
///
/// # Safety
/// `times` are as many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_clip(t: *mut Stepper, row: i32, length: f32, trans: f32, times: *const f32, n: i32) -> i32 {
    let n = if times.is_null() { 0 } else { usize::try_from(n).unwrap_or(0) };
    // SAFETY: the caller's.
    unsafe { (*t).of.clip(row, length, trans, if n == 0 { &[] } else { core::slice::from_raw_parts(times, n) }) }
}

/// Nothing runs on object `i` any more: see [`Steps::stop`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_stop(t: *mut Stepper, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.stop(i);
    }
}

/// Run `k` of object `i` plays `clip` instead: see [`Steps::rebind`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_rebind(t: *mut Stepper, i: i32, k: i32, clip: i32, scale: f32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let (Some(i), Ok(k)) = (t.row(i), usize::try_from(k)) {
        t.of.rebind(&t.world, i, k, clip, scale);
    }
}

/// See [`Steps::is_settled`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_is_settled(t: *const Stepper, i: i32) -> u8 {
    // SAFETY: the module's.
    let t = unsafe { &*t };
    t.row(i).map_or(1, |i| u8::from(t.of.is_settled(i)))
}

/// Object `i` moved: see [`Steps::moved`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_moved(t: *mut Stepper, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.moved(&t.world, i);
    }
}

/// Object `i` is stepped from now on, or no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_active(t: *mut Stepper, i: i32, on: u8) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    let Some(i) = t.row(i) else { return };
    if on != 0 { t.of.active_add(i) } else { t.of.active_remove(i) }
}

/// The `k`th of those who are stepped, or -1; for checks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_active_at(t: *const Stepper, k: i32) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &*t };
    usize::try_from(k).ok().and_then(|k| t.of.active_at(k)).map_or(-1, |i| i as i32)
}

/// How many skins are owed; for checks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_skins_owed(t: *const Stepper) -> i32 {
    // SAFETY: the module's.
    unsafe { &*t }.of.skins_owed() as i32
}

/// The next walk goes through all that is marked; for checks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_look_again(t: *mut Stepper) {
    // SAFETY: the module's.
    unsafe { &mut *t }.of.look_again();
}

/// Row `i` is a new object's: see [`Steps::seat`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_seat(t: *mut Stepper, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.seat(i);
    }
}

/// Object `i` has another tree: see [`Steps::scanned`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_scanned(t: *mut Stepper, i: i32, dangly: u8, skin: u8, light: u8) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.scanned(&t.world, i, dangly != 0, skin != 0, light);
    }
}

/// The walk over scene `i` that begins now, when there is one, or over none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_pass(t: *mut Stepper, scene: i32) {
    // SAFETY: the module's.
    unsafe { &mut *t }.of.begin_pass(usize::try_from(scene).ok());
}

/// What object `id` wears is sewn together anew: see [`Steps::sew_due`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_sew_due(t: *mut Stepper, id: u32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.sew_due(&t.world, id);
}

/// Nobody is looked at by object `i` any more, at once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_look_clear(t: *mut Stepper, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.look_clear(i);
    }
}

/// Looks at every object at once, for a check: see [`Steps::audit_all`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_audit(t: *mut Stepper) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.audit_all(&t.world);
}

/// How many of the `k`th kind the last whole walk found, below 0 past the last, and what that is called: see [`Steps::audited`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_audited(t: *const Stepper, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).of.audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// See [`Steps::look_begin`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_look_begin(t: *mut Stepper, i: i32, target: u32, head: u32, at: u32, yaw: f32, pitch: f32, dist: f32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.look_begin(&t.world, i, target, head, at, [yaw, pitch, dist]);
    }
}

/// See [`Steps::look_end`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_steps_look_end(t: *mut Stepper, i: i32) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    if let Some(i) = t.row(i) {
        t.of.look_end(&t.world, i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::alloc::{Layout, alloc_zeroed, dealloc};
    use alloc::vec::Vec;
    use core::ptr::{null, null_mut};
    use crate::alloy::cloths::{
        cxrs_cloths_forget, cxrs_cloths_form, cxrs_cloths_gone, cxrs_cloths_heard, cxrs_cloths_lose, cxrs_cloths_note_moved, cxrs_cloths_note_was, cxrs_cloths_ranged, cxrs_cloths_recycled,
        cxrs_cloths_seen, cxrs_cloths_state, cxrs_cloths_store, cxrs_cloths_walk,
    };
    use cx_core::alloy::db::cloths::{self, HangIn, Place, Seen, Store, said};
    use cx_core::alloy::db::emitters::Emitters;
    use cx_core::alloy::db::piece_links::PieceCounts;
    use cx_core::alloy::db::posing::{self, Posing, ask as pose_ask};
    use cx_core::alloy::db::record_table::RecordTable;
    use crate::alloy::skins::{cxrs_skins_ask, cxrs_skins_bare, cxrs_skins_bone_at, cxrs_skins_forget, cxrs_skins_heard, cxrs_skins_state, cxrs_skins_tree, cxrs_skins_unsew};
    use cx_core::alloy::db::skins::{Found, Many, Mesh, Name, Need, NodeIn, SkinIn, Stated};
    use cx_core::alloy::db::steps::{EVENT_KEY, EVENT_START, ask, part, run_flag};
    use cx_core::alloy::db::transforms::{self, Looks, Shell, Xforms};

    const OBJECTS: usize = 4;
    const PARTS: usize = 8;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let mut tables = [RecordTable::new(OBJECTS, false, true), RecordTable::new(PARTS, true, false), RecordTable::new(2, false, false)];
        let (mut emitters, mut counts) = (Emitters::new(PARTS), PieceCounts::default());
        let mut mem = Vec::new();
        let mut col = |bytes: usize| {
            let l = Layout::from_size_align(bytes, 64).unwrap();
            // SAFETY: it has a size.
            mem.push((unsafe { alloc_zeroed(l) }, l));
            mem[mem.len() - 1].0
        };
        let (man, scene) = (tables[0].alloc(), tables[2].alloc());
        let first = tables[1].alloc_run(2).unwrap();
        let (m, t) = ((man & 0xF_FFFF) as usize, tables.as_mut_ptr());
        // SAFETY: a table each.
        let (objects, parts, scenes) = unsafe { (t, t.add(1), t.add(2)) };
        let mut o = |size: usize| col(OBJECTS * size);
        let mut x = transforms::World {
            objects, parts, scenes, object_count: OBJECTS, part_count: PARTS, scene_count: 2, shell: Shell { behaviour: 0, pos: 8, rot: 20, piece: 1 },
            obj_pos: o(12).cast(), obj_rot: o(16).cast(), obj_scale: o(4).cast(), obj_world: o(64).cast(), obj_sphere: o(16).cast(), obj_attach_to: o(4).cast(), obj_attach_part: o(4).cast(),
            obj_attach_mode: o(1), obj_part_first: o(4).cast(), obj_part_count: o(4).cast(), obj_flags: o(2).cast(), obj_seam_flags: o(4).cast(), obj_run_root: o(4).cast(), obj_scene: o(4).cast(),
            obj_kind: o(1), obj_facade: o(8).cast(), obj_lod_shown: o(1), obj_seam_prev: o(12).cast(), obj_mist_prev: o(12).cast(), kid_parent: o(4).cast(), text_offset: o(12).cast(),
            text_behaviour: o(8).cast(), hit_class: o(1), hit_radius: o(4).cast(), part_obj: null(), part_parent: null(), part_ref_obj: null(), part_pos: null(), part_rot: null(), part_scale: null(),
            part_world: null_mut(), scene_is_world: null(),
        };
        let (model, head, next, shells): (*mut u32, *mut u32, *mut u32, *mut [u64; 6]) = (o(4).cast(), o(4).cast(), o(4).cast(), o(48).cast());
        let mut p = |size: usize| col(PARTS * size);
        (x.part_obj, x.part_parent, x.part_ref_obj) = (p(4).cast(), p(4).cast(), p(4).cast());
        (x.part_pos, x.part_rot, x.part_scale, x.part_world) = (p(12).cast(), p(16).cast(), p(4).cast(), p(64).cast());
        x.scene_is_world = p(1);
        let (of, alpha, node, kind) = (p(4).cast::<u32>(), p(4).cast::<f32>(), p(4).cast::<i32>(), p(1));
        let (glow, tint, radius, times) = (p(12), p(12), p(4), p(4));
        let (merged, lit, scene_on, enabled, base) = (p(1), p(1), p(1), p(1), p(4).cast::<i32>());
        let mut xforms = Transforms { of: Xforms::new(OBJECTS, PARTS), world: x };
        let rows = xforms.of.view().rows;
        let pose = posing::World {
            objects, parts, emitters: &raw mut emitters, object_count: OBJECTS, part_count: PARTS, rows, obj_model: model, obj_part_first: x.obj_part_first, obj_part_count: x.obj_part_count,
            obj_attach_part: x.obj_attach_part, obj_flags: x.obj_flags, piece_head: head, piece_next: next, piece_counts: &raw mut counts, part_obj: x.part_obj, part_model: of, part_node: node,
            part_merged: merged, part_kind: kind, part_pos: x.part_pos.cast_mut(), part_rot: x.part_rot.cast_mut(), part_scale: x.part_scale.cast_mut(), part_alpha: alpha,
            part_self_illum: glow.cast(), part_lit_colour: tint.cast(), part_lit_radius: radius.cast(), part_lit_mul: times.cast(), part_lit_anim: lit,
        };
        let mut poser = Poser { of: Posing::default(), world: pose };
        let (mut skins, mut poses) = (Skins::new(OBJECTS, PARTS), Poses::default());
        let (slots, shapes) = (p(4).cast::<i32>(), p(8).cast());
        let hangs = Place {
            obj_visible: null(), obj_gust: null(), obj_class: null(), part_mesh: p(4).cast(), part_recipe: p(4).cast(), part_slot: slots, part_lo: p(12).cast(), part_hi: p(12).cast(), part_shape: shapes,
            grid: null(), wind: null_mut(), impulses: null_mut(), skinned: |_| false, write: |_, _, _| true, ticks: monotonic_ticks, tick_rate: tick_frequency(),
        };
        let mut cloths = Cloths::new(PARTS, hangs);
        let (xf, ps, sk, cl, po) = (&raw mut xforms, &raw mut poser, &raw mut skins, &raw mut cloths, &raw mut poses);
        // SAFETY: every row written is one of the columns above, every pointer handed over is to a local with room, and the step is freed once.
        unsafe {
            base.write_bytes(0xFF, PARTS);
            x.obj_rot.add(m).write([0.0, 0.0, 0.0, 1.0]);
            x.obj_scale.cast_mut().add(m).write(1.0);
            x.obj_attach_part.cast_mut().add(m).write(-1);
            x.obj_scene.cast_mut().add(m).write(scene);
            x.obj_facade.cast_mut().add(m).write(shells.add(m) as usize);
            x.obj_part_first.cast_mut().add(m).write(first as i32);
            x.obj_part_count.cast_mut().add(m).write(2);
            model.add(m).write(7);
            for k in 0..2 {
                x.part_obj.cast_mut().add(first + k).write(man);
                x.part_parent.cast_mut().add(first + k).write(k as i32 - 1 + (first * k) as i32);
                x.part_rot.cast_mut().add(first + k).write([0.0, 0.0, 0.0, 1.0]);
                x.part_scale.cast_mut().add(first + k).write(1.0);
                of.add(first + k).write(7);
                node.add(first + k).write(k as i32);
                enabled.add(first + k).write(1);
            }
            x.scene_is_world.cast_mut().add(1).write(1);
            scene_on.write_bytes(1, 2);
            (*rows.add(m)).flags = 1;

            let (ours, n) = (LAYOUT.map(|n| n as i32), LAYOUT.len() as i32);
            let mut other = ours;
            other[7] += 4;
            let mut view = core::mem::MaybeUninit::<View>::uninit();
            assert!(cxrs_steps_new(xf, ps, sk, cl, po, view.as_mut_ptr(), other.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(null_mut(), ps, sk, cl, po, view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(xf, null_mut(), sk, cl, po, view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(xf, ps, null_mut(), cl, po, view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(xf, ps, sk, null_mut(), po, view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(xf, ps, sk, cl, null_mut(), view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            assert!(cxrs_steps_new(xf, ps, sk, cl, po, null_mut(), ours.as_ptr(), n).is_null());
            let world = World { x, p: pose, scene_anim_on: scene_on, seam_prev: x.obj_seam_prev.cast_mut(), mist_prev: x.obj_mist_prev.cast_mut(), xforms: &raw mut (*xf).of, posing: &raw mut (*ps).of, part_enabled: enabled, part_bone_base: base, skins: sk, cloths: cl, poses: po };
            let t = open(world, view.as_mut_ptr());
            let view = view.assume_init();
            // no such rows, and nobody of such a name
            let play = Play { speed: 1.0, fade: 0.0, flags: run_flag::LOOP | run_flag::NO_FADE_IN, reuse: -1, clip: 0, scale: 1.0 };
            for i in [-1, OBJECTS as i32, i32::MIN, i32::MAX] {
                cxrs_steps_seat(t, i);
                cxrs_steps_stop(t, i);
                cxrs_steps_scanned(t, i, 1, 1, 1);
                cxrs_steps_moved(t, i);
                cxrs_steps_active(t, i, 1);
                cxrs_steps_active(t, i, 0);
                cxrs_steps_rebind(t, i, i, i, 1.0);
                cxrs_steps_look_begin(t, i, man, i as u32, i as u32, 1.0, 1.0, 0.0);
                cxrs_steps_look_end(t, i);
                cxrs_steps_look_clear(t, i);
                cxrs_steps_pass(t, i);
                assert_eq!((cxrs_steps_compose(t, i, 0, 0), cxrs_steps_is_settled(t, i), cxrs_steps_active_at(t, i)), (ask::NOTHING, 1, -1));
                assert_eq!((cxrs_steps_play(t, i as u32, &play), cxrs_steps_step(t, i as u32, 1.0, i), cxrs_steps_part(t, i as u32, 1.0, part::MARKS)), (0, 0, 0));
                assert_eq!(((*view.head).out, (*view.head).depth, cxrs_steps_alone(t, i as u32, 1.0, 1.0)), (0, 0, 0));
                cxrs_steps_drop_to(t, i);
            }
            let me = m as i32;
            cxrs_steps_seat(t, me);
            cxrs_steps_moved(t, me);
            assert_eq!(cxrs_steps_pending(t, 1.0, man) + cxrs_steps_settle(t, 1.0), 0);

            // an animation of a second with a mark in its middle, whose tracks the pose step asks for
            assert_eq!(cxrs_steps_clip(t, -1, 1.0, 0.0, null(), 3), 0);
            assert_eq!(cxrs_steps_clip(t, 0, 1.0, 0.0, [0.5].as_ptr(), 1), 0, "it is stated in the row it has");
            assert_eq!(cxrs_steps_play(t, man, &play), ask::EVENT);
            let h = view.head;
            assert_eq!(((*h).ask.id, (*h).ask.clip, (*h).ask.which, (*h).out, (*h).depth), (man, 0, EVENT_START, 0, 2));
            assert_eq!((cxrs_steps_answered(t), (*h).out, (*h).depth, cxrs_steps_active_at(t, 0)), (ask::NOTHING, 1, 0, me));
            assert_eq!((cxrs_steps_answered(t), (*(*h).runs).clip), (ask::NOTHING, 0), "an answer to nothing");

            let by = Input {
                scene, dt: 0.75, dist: 0.0, eye: [0.0; 3], eye_known: 0, looks_known: 0, levels: 0, pad: 0, player: 0, interface: 1.0, level_reach: 0.0, level_band: 0.0, looks: Looks::default(),
                lit_n: 9, lit_pos: null(), lit_reach: null(), lit_focus: [0.0; 3], lit_far: 0.0,
            };
            (*view.rows.add(m)).skin = 1;
            assert_eq!(cxrs_steps_animate(t, &by), ask::POSE + pose_ask::FIT);
            assert_eq!((*h).ask.clip, 0);
            assert_eq!(cxrs_steps_answered(t), ask::EVENT);
            assert_eq!((*h).ask.which, EVENT_KEY);
            // the game plays it again from within, and is asked within
            cxrs_steps_stop(t, me);
            assert_eq!((cxrs_steps_play(t, man, &play), (*h).depth), (ask::EVENT, 6));
            cxrs_steps_drop_to(t, 4);
            assert_eq!(((*h).depth, (*view.rows.add(m)).run_n), (4, 1));
            assert_eq!((cxrs_steps_answered(t), (*h).ask.id, (*h).ask.clip, (*h).told_n), (ask::BONES, 7, first as i32, 0));
            // the second part's vertices hang on the first, half a metre from it
            let nodes = [-1, 0].map(|parent| NodeIn { parent, name: Name::default(), scale: 1.0, turn: [0.0, 0.0, 0.0, 1.0], place: [0.0; 3] });
            let hangs = [SkinIn {
                node: 1, by_node: 0, nodes: Many::of(&[0]), names: Many::NONE, turns: Many::of(&[[0.0, 0.0, 0.0, 1.0]]), places: Many::of(&[[0.5, 0.0, 0.0]]), binds: Many::<Stated>::NONE, drawn: 0,
                mesh: Mesh { places: Many::NONE, normals: Many::NONE, tangents: Many::NONE, weights: Many::NONE, bones: Many::NONE },
            }];
            cxrs_skins_state(sk, 7, Many::of(&nodes), Many::<Found>::NONE, Many::of(&hangs));
            assert_eq!((cxrs_steps_answered(t), (*h).told_n, (*h).depth, cxrs_steps_skins_owed(t)), (ask::NOTHING, 0, 0, 0));
            let skinned = first as i32 + 1;
            assert_eq!((base.add(first).read(), base.add(first + 1).read(), (*(*sk).view()).palettes), (-1, 0, 1), "it has the first slot");
            let (mut palette, mut need, mut bind) = ([0u32; 1024], Need { model: 0, part: 0, obj: 0 }, [0.0f32; 16]);
            assert_eq!((cxrs_skins_ask(t, skinned, &mut palette, &mut need), f32::from_bits(palette[12])), (1, 0.5));
            assert_eq!((cxrs_skins_bone_at(sk, skinned, 0, &mut bind), bind[12], cxrs_skins_bone_at(sk, skinned, 1, &mut bind)), (first as i32, 0.5, -2));
            for p in [-1, PARTS as i32, i32::MIN, i32::MAX] {
                assert_eq!((cxrs_skins_ask(t, p, &mut palette, &mut need), cxrs_skins_bone_at(sk, p, 0, &mut bind), cxrs_skins_unsew(sk, p)), (0, -2, 0));
                assert_eq!(cxrs_skins_bone_at(sk, skinned, p.min(-1), &mut bind), -2);
                cxrs_skins_bare(t, p);
                cxrs_skins_tree(sk, p);
            }
            cxrs_skins_forget(sk, 8);
            cxrs_skins_forget(sk, 7);
            assert_eq!((cxrs_skins_ask(t, skinned, &mut palette, &mut need), need.model, need.part), (-1, 7, skinned));
            assert_eq!(cxrs_skins_ask(t, skinned, &mut palette, &mut need), 0, "what is not stated then is none");
            cxrs_skins_state(sk, 7, Many::of(&nodes), Many::<Found>::NONE, Many::of(&hangs));
            cxrs_skins_state(sk, 0, Many::NONE, Many::NONE, Many::NONE);
            cxrs_skins_bare(t, skinned);
            cxrs_skins_heard(sk);
            assert_eq!((base.add(first + 1).read(), (*po).owner_of(0), (*(*sk).view()).said_n), (-1, -1, 0));
            cxrs_steps_sew_due(t, man);
            assert_eq!((*view.rows.add(m)).stitch, 1);
            (*view.rows.add(m)).stitch = 0;
            cxrs_steps_look_again(t);
            cxrs_steps_scanned(t, me, 1, 0, 0);
            assert_eq!(cxrs_steps_step(t, man, 0.0, 0), ask::NOTHING, "it had its step in this walk");
            cxrs_steps_pass(t, 1);
            assert_eq!(cxrs_steps_step(t, man, 0.0, 0), ask::POSE + pose_ask::FIT);
            // three points of a banner, the first of which is held
            let air = (*cl).view();
            ((*air).dt, (*air).enabled, (*air).auto) = (1.0 / 30.0, 1, 1);
            let (rest, holds) = ([[0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, -2.0]], [255.0, 127.0, 0.0]);
            let sews = |swings: u8, places| cloths::NodeIn { turn: [0.0, 0.0, 0.0, 1.0], place: [0.0; 3], swings, drawn: 1, pad: [0; 2], places, uv: Many::NONE };
            let sewn = [sews(0, Many::NONE), sews(1, Many::of(&rest))];
            let hung = [HangIn { node: 1, displacement: 1.0, tightness: 1.0, period: 1.0, constraints: Many::of(&holds), rigged: 0, rig: core::mem::zeroed() }];
            assert_eq!((cxrs_steps_answered(t), (*h).ask.id, (*h).ask.clip), (ask::BONES, 7, first as i32), "what its cloth is was not said yet");
            cxrs_cloths_state(cl, 7, Many::of(&sewn), Many::of(&hung));
            assert_eq!((cxrs_steps_answered(t), (*h).out, (*air).stocked, (*air).said_n), (ask::NOTHING, 1, 1, 1));
            let told = (*air).said.read();
            assert_eq!((told.what, told.part), (said::TAKE, skinned));
            cxrs_cloths_heard(cl);
            for p in [-1, PARTS as i32, i32::MIN, i32::MAX, first as i32] {
                assert_eq!((cxrs_cloths_ranged(cl, p, told.form, 5, 6, 7), cxrs_cloths_form(cl, p, &mut null()), cxrs_cloths_note_moved(t, p, 1.0)), (0, 0, 0));
                cxrs_cloths_note_was(t, p, Many::of(&rest));
                cxrs_cloths_recycled(t, p);
                assert_eq!(if p == first as i32 { 0 } else { cxrs_cloths_walk(t, p, 1, &mut need) }, 0);
                cxrs_cloths_gone(t, p, if p == first as i32 { 0 } else { p });
            }
            assert_eq!((cxrs_cloths_ranged(cl, skinned, told.form, 5, 6, 7), cxrs_cloths_ranged(cl, skinned, told.form, 5, 6, 7)), (1, 0), "it is heard of once");
            let (mut at, mut seen, mut store) = (null(), core::mem::MaybeUninit::<Seen>::uninit(), core::mem::MaybeUninit::<Store>::uninit());
            assert_eq!((cxrs_cloths_form(cl, skinned, &mut at), at.read()), (3, rest[0]));
            cxrs_cloths_seen(cl, skinned, seen.as_mut_ptr());
            cxrs_cloths_store(cl, store.as_mut_ptr());
            let (seen, store) = (seen.assume_init(), store.assume_init());
            assert_eq!((seen.stock_now.all().len(), seen.stock_seeded, seen.got.range, seen.joints, store.forms.all()), (3, 1, 5, 0, &[skinned as u32][..]));
            cxrs_cloths_lose(t);
            cxrs_cloths_forget(cl, 7);
            assert_eq!((cxrs_cloths_walk(t, me, 1, &mut need), need.model, need.part, cxrs_cloths_walk(t, me, 1, &mut need)), (-1, 7, first as i32, 0), "it is asked for once");
            cxrs_cloths_state(cl, 7, Many::of(&sewn), Many::of(&hung));
            assert_eq!((cxrs_cloths_walk(t, me, 1, &mut need), (*air).stocked), (0, 2));
            cxrs_cloths_gone(t, first as i32, 2);
            let told = (*air).said.read();
            assert_eq!(((*air).said_n, told.what, told.got.range, told.lives, (*air).forms), (1, said::DROP, 5, 0, 0));
            cxrs_cloths_heard(cl);
            assert_eq!(cxrs_steps_alone(t, man, 0.0, 1.0), ask::POSE + pose_ask::FIT);
            cxrs_steps_drop_to(t, 0);
            cxrs_steps_rebind(t, me, 0, -1, 1.0);
            assert_eq!(((*view.rows.add(m)).run_n, cxrs_steps_is_settled(t, me)), (0, 1));

            let of = |k: usize| (*parts).id_at(first + k);
            cxrs_steps_look_begin(t, me, man, of(0), of(1), 30.0, 30.0, 0.0);
            assert_eq!(cxrs_steps_part(t, man, 0.1, part::LOOK), ask::AIM);
            ((*h).ask.yes, (*h).ask.yaw) = (1, 20.0);
            assert_eq!((cxrs_steps_answered(t), (*h).out), (ask::NOTHING, 1));
            assert!((*x.part_rot.add(first))[2] != 0.0, "the head turned");
            let (mut called, mut len) = (null(), 0);
            cxrs_steps_audit(t);
            assert_eq!((-1..=12).map(|k| cxrs_steps_audited(t, k, &mut called, &mut len)).collect::<Vec<_>>(), [-1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1]);
            cxrs_steps_look_end(t, me);
            assert_eq!((*view.rows.add(m)).look, 3);
            cxrs_steps_look_clear(t, me);
            assert_eq!(cxrs_steps_compose(t, me, 0, 0), ask::NOTHING);
            cxrs_steps_active(t, me, 0);
            assert_eq!(cxrs_steps_active_at(t, 0), -1);
            drop(Box::from_raw(t));
            for (at, l) in mem {
                dealloc(at, l);
            }
        }
    }
}
