//! C ABI of the pose step (`cx_core::alloy::db::posing`), C# side `managed/Alloy/Db/DbAnim.Posing.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_posing_new`] answered and not given back. The game thread alone makes these calls.

use alloc::boxed::Box;

use cx_core::alloy::db::emitters::{Block, Emitters};
use cx_core::alloy::db::posing::{Head, Held, Maths, NodeIn, Posing, Question, Request, Rest, TrackIn, World, ask};
use cx_core::alloy::db::transforms::Row;
use cx_host::services::alloy::posing::live;

use crate::{laid_out, layout};

/// What C# took its sine and its kin from.
struct C;

#[cfg(not(miri))]
impl Maths for C {
    fn sin(x: f32) -> f32 {
        sinf(x)
    }
    fn cos(x: f32) -> f32 {
        cosf(x)
    }
    fn acos(x: f32) -> f32 {
        acosf(x)
    }
    fn atan2(y: f32, x: f32) -> f32 {
        atan2f(y, x)
    }
}

#[cfg(not(miri))]
unsafe extern "C" {
    safe fn sinf(x: f32) -> f32;
    safe fn cosf(x: f32) -> f32;
    safe fn acosf(x: f32) -> f32;
    safe fn atan2f(y: f32, x: f32) -> f32;
}

/// Miri has no C library.
#[cfg(miri)]
impl Maths for C {
    fn sin(x: f32) -> f32 {
        x.sin()
    }
    fn cos(x: f32) -> f32 {
        x.cos()
    }
    fn acos(x: f32) -> f32 {
        x.acos()
    }
    fn atan2(y: f32, x: f32) -> f32 {
        y.atan2(x)
    }
}

/// The step, and the scene it goes over.
pub struct Poser {
    of: Posing,
    world: World,
}

/// Every struct of this ABI, as `DbAnim.OpenPosing` measures it.
const LAYOUT: [usize; 63] = layout! {
    Request { anim obj far t scale w pass curved driven pad }
    Question { fit obj part node far model pad }
    Head { request question moved moved_n wrote placed posed controllers pieces unbound beziers untaken lit unlit crammed }
    TrackIn { times values times_n values_n kind columns bezier varies pad }
    NodeIn { tracks morphs }
    Rest { node burst colour radius mul pad block }
    Held { anims fits bytes stated gone }
    Block { }
};

/// The step over the scene database there is; `head` is where C# finds what it says and hears. Null when C# lays one of the structs out in
/// another way: `theirs` are its numbers for [`LAYOUT`].
///
/// # Safety
/// `emitters` and `rows` are the tables C# has, which are never given back, `head` has room for one, and `theirs` has `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_new(emitters: *mut Emitters, rows: *mut Row, head: *mut *mut Head, theirs: *const i32, n: i32) -> *mut Poser {
    // SAFETY: the caller's.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) || emitters.is_null() || rows.is_null() || head.is_null() {
            return core::ptr::null_mut();
        }
        open(live(emitters, rows), head)
    }
}

/// # Safety
/// `head` has room for one, and `world` is one.
unsafe fn open(world: World, head: *mut *mut Head) -> *mut Poser {
    let t = Box::new(Poser { of: Posing::new(), world });
    // SAFETY: the caller's; the head stays where it is.
    unsafe { head.write(t.of.head()) };
    Box::into_raw(t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_free(t: *mut Poser) {
    if !t.is_null() {
        // SAFETY: the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// `n` of `at`, none when there is no such number.
unsafe fn many<'a, T>(at: *const T, n: i32) -> &'a [T] {
    let n = if at.is_null() { 0 } else { usize::try_from(n).unwrap_or(0) };
    // SAFETY: the caller's.
    if n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(at, n) } }
}

/// States an animation: see [`cx_core::alloy::db::posing::Tracks::state`]. Its id.
///
/// # Safety
/// `nodes` and `tracks` are as many as is said, and so are the times and values of each track.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_state(t: *mut Poser, nodes: *const NodeIn, nodes_n: i32, tracks: *const TrackIn, tracks_n: i32) -> u64 {
    // SAFETY: the caller's.
    unsafe { (*t).of.tracks.state(many(nodes, nodes_n), many(tracks, tracks_n)) }
}

/// Whether animation `id` is still what was stated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_knows(t: *mut Poser, id: u64) -> u8 {
    // SAFETY: the module's.
    u8::from(unsafe { &mut *t }.of.tracks.anim(id).is_some())
}

/// Says how animation `anim` fits a model: see [`cx_core::alloy::db::posing::Tracks::fit`]. Its id.
///
/// # Safety
/// `drives` and `rests` are as many as is said.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_fit(
    t: *mut Poser, model: u32, anim: u64, under: i32, drives: *const i32, drives_n: i32, bound: i32, nodes: i32, rests: *const Rest, rests_n: i32,
) -> u64 {
    // SAFETY: the caller's.
    unsafe { (*t).of.tracks.fit(model, anim, under, many(drives, drives_n), bound, usize::try_from(nodes).unwrap_or(0), many(rests, rests_n)) }
}

/// Animation `id` is another than what was stated; for 0 all are.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_forget(t: *mut Poser, id: u64) {
    // SAFETY: the module's.
    let tracks = unsafe { &mut (*t).of.tracks };
    if id == 0 { tracks.forget_all() } else { tracks.forget(id) }
}

/// Poses by the request in the head: see [`Posing::pose`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_pose(t: *mut Poser) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.pose::<C>(&t.world)
}

/// Goes on with the answer C# wrote where the question was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_answered(t: *mut Poser) -> i32 {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.of.answered::<C>(&t.world)
}

/// Place, turn and size that a node of an animation has at a time.
#[repr(C)]
pub struct Local {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: f32,
}

/// Puts what node `node` of animation `anim` has at `at` into `to`, where it drives it: see [`Posing::sample`].
///
/// # Safety
/// `to` is one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_sample(t: *mut Poser, anim: u64, node: i32, at: f32, scale: f32, curved: u8, to: *mut Local) -> i32 {
    // SAFETY: the caller's.
    let (t, to) = unsafe { (&mut *t, &mut *to) };
    t.of.sample::<C>(anim, node, at, scale, curved != 0, (&mut to.pos, &mut to.rot, &mut to.scale))
}

/// What is held: see [`Held`].
///
/// # Safety
/// `to` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_posing_held(t: *const Poser, to: *mut Held) {
    // SAFETY: the caller's.
    unsafe { to.write((*t).of.tracks.held()) };
}

const _: () = assert!(ask::NOTHING == 0 && size_of::<Local>() == 32);

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::alloc::{Layout, alloc_zeroed, dealloc};
    use alloc::vec::Vec;
    use core::mem::zeroed;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::anim::{CTL_LIGHT_RADIUS, CTL_ORIENTATION, CTL_POSITION, PART_KIND_LIGHT, PART_KIND_MESH};
    use cx_core::alloy::db::piece_links::PieceCounts;
    use cx_core::alloy::db::record_table::RecordTable;

    const OBJECTS: usize = 6;
    const PARTS: usize = 12;

    fn track(kind: i32, columns: i32, times: &[f32], values: &[f32]) -> TrackIn {
        TrackIn {
            times: times.as_ptr(), values: values.as_ptr(), times_n: times.len() as i32, values_n: values.len() as i32, kind, columns, bezier: 0, varies: 1, pad: [0; 6],
        }
    }

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let mut tables = [RecordTable::new(OBJECTS, false, true), RecordTable::new(PARTS, true, false)];
        let (mut emitters, mut counts) = (Emitters::new(PARTS), PieceCounts::default());
        let man = tables[0].alloc();
        let first = tables[1].alloc_run(2).unwrap();
        let m = (man & 0xF_FFFF) as usize;
        let mut mem = Vec::new();
        let mut col = |bytes: usize| {
            let l = Layout::from_size_align(bytes, 64).unwrap();
            // SAFETY: it has a size.
            mem.push((unsafe { alloc_zeroed(l) }, l));
            mem[mem.len() - 1].0
        };
        let mut o = |size: usize| col(OBJECTS * size);
        let t = tables.as_mut_ptr();
        let mut world = World {
            // SAFETY: a table each.
            objects: t, parts: unsafe { t.add(1) }, emitters: &raw mut emitters, object_count: OBJECTS, part_count: PARTS, rows: o(size_of::<Row>()).cast(), obj_model: o(4).cast(),
            obj_part_first: o(4).cast(), obj_part_count: o(4).cast(), obj_attach_part: o(4).cast(), obj_flags: o(2).cast(), piece_head: o(4).cast(), piece_next: o(4).cast(),
            piece_counts: &raw mut counts, part_obj: null(), part_model: null(), part_node: null(), part_merged: null(), part_kind: null(), part_pos: null_mut(), part_rot: null_mut(),
            part_scale: null_mut(), part_alpha: null_mut(), part_self_illum: null_mut(), part_lit_colour: null_mut(), part_lit_radius: null_mut(), part_lit_mul: null_mut(), part_lit_anim: null_mut(),
        };
        let mut p = |size: usize| col(PARTS * size);
        (world.part_obj, world.part_model, world.part_node, world.part_merged, world.part_kind) = (p(4).cast(), p(4).cast(), p(4).cast(), p(1), p(1));
        (world.part_pos, world.part_rot, world.part_scale, world.part_alpha, world.part_self_illum) = (p(12).cast(), p(16).cast(), p(4).cast(), p(4).cast(), p(12).cast());
        (world.part_lit_colour, world.part_lit_radius, world.part_lit_mul, world.part_lit_anim) = (p(12).cast(), p(4).cast(), p(4).cast(), p(1));
        // SAFETY: every row written is one of the columns above, every pointer handed over is to a local with room, and the step is freed once.
        unsafe {
            world.obj_model.cast_mut().add(m).write(7);
            world.obj_part_first.cast_mut().add(m).write(first as i32);
            world.obj_part_count.cast_mut().add(m).write(2);
            for k in 0..2 {
                world.part_obj.cast_mut().add(first + k).write(man);
                world.part_model.cast_mut().add(first + k).write(7);
                world.part_node.cast_mut().add(first + k).write(k as i32);
                world.part_kind.cast_mut().add(first + k).write([PART_KIND_MESH, PART_KIND_LIGHT][k]);
                world.part_rot.add(first + k).write([0.0, 0.0, 0.0, 1.0]);
            }
            let (ours, n) = (LAYOUT.map(|n| n as i32), LAYOUT.len() as i32);
            let mut other = ours;
            other[7] += 4;
            let (mut head, mut rows) = (null_mut(), Row::default());
            assert!(cxrs_posing_new(&raw mut emitters, &raw mut rows, &raw mut head, other.as_ptr(), n).is_null());
            assert!(cxrs_posing_new(null_mut(), &raw mut rows, &raw mut head, ours.as_ptr(), n).is_null());
            assert!(cxrs_posing_new(&raw mut emitters, null_mut(), &raw mut head, ours.as_ptr(), n).is_null());
            assert!(cxrs_posing_new(&raw mut emitters, &raw mut rows, null_mut(), ours.as_ptr(), n).is_null());
            let t = open(world, &raw mut head);

            // the second node turns, on a curve, and is a lamp
            let (times, half) = ([0.0, 1.0, 2.0], core::f32::consts::FRAC_1_SQRT_2);
            let turns = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, half, half, 0.0, 0.0, 1.0, 0.0];
            let tracks = [
                track(CTL_POSITION, 3, &times, &[0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 2.0, 4.0, 6.0]), track(CTL_ORIENTATION, 4, &times, &turns), track(CTL_LIGHT_RADIUS, 1, &times[..1], &[8.0]),
            ];
            let nodes = [NodeIn { tracks: 1, morphs: 0 }, NodeIn { tracks: 2, morphs: 0 }];
            assert_eq!((cxrs_posing_state(t, null(), 2, tracks.as_ptr(), 3), cxrs_posing_state(t, nodes.as_ptr(), 2, tracks.as_ptr(), -3)), (0, 0));

            let request = Request { obj: m as i32, t: 0.5, scale: 1.0, w: 1.0, curved: 1, driven: 1, ..Request::default() };
            (*head).request = request;
            assert_eq!(cxrs_posing_pose(t), ask::FIT);
            assert_eq!(((*head).question.obj, (*head).question.model), (m as i32, 7));
            let anim = cxrs_posing_state(t, nodes.as_ptr(), 2, tracks.as_ptr(), 3);
            assert_eq!((cxrs_posing_knows(t, anim), cxrs_posing_knows(t, 0), cxrs_posing_knows(t, anim + 1)), (1, 0, 0));
            let mut rest: Rest = zeroed();
            (rest.node, rest.radius) = (1, 4.0);
            let drives = [0, 1];
            assert_eq!(cxrs_posing_fit(t, 7, anim, -1, null(), 2, 2, 2, null(), 0), 0);
            (*head).question.fit = cxrs_posing_fit(t, 7, anim, -1, drives.as_ptr(), 2, 2, 2, &rest, 1);
            assert_eq!(cxrs_posing_answered(t), ask::NOTHING);
            assert_eq!((*world.part_pos.add(first), *world.part_lit_radius.add(first + 1)), ([0.5, 1.0, 1.5], 8.0));
            let turn = *world.part_rot.add(first + 1);
            assert!((turn[2] - 0.382_683_43).abs() < 1e-3 && (turn[3] - 0.923_879_5).abs() < 1e-3, "an eighth: {turn:?}");
            assert_eq!(((*head).moved_n, *(*head).moved, (*head).wrote, (*head).placed), (1, m as i32, 1, 1));
            (*head).request = Request { anim, w: 0.5, ..request };
            (*world.part_lit_radius.add(first + 1), (*head).lit) = (4.0, 0);
            assert_eq!((cxrs_posing_pose(t), *world.part_lit_radius.add(first + 1), (*head).lit), (ask::NOTHING, 6.0, 1));

            let mut at = Local { pos: [9.0; 3], rot: [9.0; 4], scale: 9.0 };
            assert_eq!((cxrs_posing_sample(t, anim, 0, 2.0, 0.5, 1, &raw mut at), at.pos, at.scale), (1, [1.0, 2.0, 3.0], 9.0));
            assert_eq!((cxrs_posing_sample(t, anim, 1, 0.0, 0.5, 1, &raw mut at), at.rot), (2, [0.0, 0.0, 0.0, 1.0]));
            assert_eq!(cxrs_posing_sample(t, anim, 2, 0.0, 0.5, 1, &raw mut at) + cxrs_posing_sample(t, 0, 0, 0.0, 0.5, 1, &raw mut at), 0);
            for obj in [-1, OBJECTS as i32, i32::MIN, i32::MAX, 0] {
                (*head).request.obj = obj;
                assert_eq!((cxrs_posing_pose(t), cxrs_posing_answered(t), (*head).moved_n), (ask::NOTHING, ask::NOTHING, 0));
            }

            let mut held = Held::default();
            cxrs_posing_held(t, &raw mut held);
            assert_eq!((held.anims, held.fits, held.stated, held.gone), (1, 1, 1, 0));
            cxrs_posing_forget(t, anim);
            assert_eq!(cxrs_posing_knows(t, anim), 0);
            cxrs_posing_state(t, nodes.as_ptr(), 2, tracks.as_ptr(), 3);
            cxrs_posing_forget(t, 0);
            cxrs_posing_held(t, &raw mut held);
            assert_eq!(held, Held { anims: 0, fits: 0, bytes: 0, stated: 2, gone: 2 });
            cxrs_posing_free(t);
            cxrs_posing_free(null_mut());
            for (at, l) in mem {
                dealloc(at, l);
            }
        }
    }
}
