//! C ABI of the light rig (`cx_core::alloy::db::rig`), C# side `managed/Alloy/Db/LightRig.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_rig_new`] answered and not given back. The game thread alone makes these calls, while nobody writes to the scene
//! database.

use alloc::boxed::Box;

use cx_core::alloy::db::rig::{Candidate, Counts, Did, Fact, Head, Pass, Ref, Rest, Rig, Scene, View};
use cx_host::services::alloy::rig::live;
use cx_host::services::alloy::scene_inputs::scene_inputs_end;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `LightRig.Open` measures it.
const LAYOUT: [usize; 93] = layout! {
    Pass { ambient diffuse sun_ambient sun_diffuse radius_mult flicker time overbright directional scene blind fade flags }
    Fact { flags reach_low reach_high strength_low strength_high }
    Ref { index tile }
    Rest { colour radius multiplier ambient shadow }
    Candidate { id pos reach colour row }
    Did { candidates count still plain how flags ambient diffuse to_light travel }
    Counts { walked tile deduped admitted fixed skipped off no_reach no_strength black posed ambient diffuse }
    Head { reused count live casters scene ghosts filed rev spilled refs in_place counts }
    View { head pos_range colour id slot set_index ambient fixed caster_id caster_pos caster_reach caster_colour caster_carried part index_of
        facts looked_at rows parts }
};

/// The rig over the scene database there is; `view` is where C# reads it for as long as it lives. Null when C# lays one of the structs
/// out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_new(view: *mut View, theirs: *const i32, n: i32) -> *mut Rig {
    // SAFETY: as below.
    unsafe { open(live, view, theirs, n) }
}

/// # Safety
/// As [`cxrs_rig_new`]; `view` has room for one and `theirs` has `n` numbers.
unsafe fn open(live: impl FnOnce() -> Scene, view: *mut View, theirs: *const i32, n: i32) -> *mut Rig {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Rig::over(live()));
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_free(t: *mut Rig) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// The rows for a frame: see [`Rig::walk`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_walk(t: *mut Rig, pass: *const Pass, did: *mut Did) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).walk(&*pass)) };
}

/// Fades out who is gone, when the walk left it for later: see [`Rig::fade`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_fade(t: *mut Rig, frames: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).fade(frames) };
}

/// The rows have their cubes, `n` at `cubes`, with which the shadow slot of the frame is done; how many have one: see [`Rig::bind`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_bind(t: *mut Rig, cubes: *const i64, n: i32) -> i32 {
    // SAFETY: see the module's; `cubes` has `n` ids, which nobody writes during the call.
    let bound = unsafe {
        (*t).bind(match usize::try_from(n) {
            Ok(n) if n != 0 => core::slice::from_raw_parts(cubes, n),
            _ => &[],
        })
    };
    scene_inputs_end();
    bound
}

/// Part `part` is a light, and has `rest` while no animation drives it: see [`Rig::file`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_file(t: *mut Rig, part: i32, rest: *const Rest) {
    // SAFETY: see the module's.
    unsafe { (*t).file(part, *rest) };
}

/// Part `part` is none any more: see [`Rig::drop_part`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_drop(t: *mut Rig, part: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).drop_part(part) };
}

/// Looks through all lights at once, for a check: see [`Rig::audit_all`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_audit(t: *mut Rig) {
    // SAFETY: see the module's.
    unsafe { (*t).audit_all() };
}

/// How many of the `k`th kind the last whole walk found, below 0 past the last, and what that is called: see [`Rig::audited`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_audited(t: *const Rig, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: see the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// For 0 [`Rig::changed`], for 1 [`Rig::drop_all`], for 2 [`Rig::revoke`], and for 3 and 4, which checks ask, [`Rig::forget`], for 4 all.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_rig_tell(t: *mut Rig, what: u8) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    match what {
        0 => t.changed(),
        1 => t.drop_all(),
        2 => t.revoke(),
        _ => t.forget(what != 3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::rig::{flags, how};

    /// One object with a lamp and a row of the light table.
    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[30] += 4;
        let table = || RecordTable::new(3, false, false);
        let (mut parts, mut objects, mut lights, tiles) = (table(), table(), table(), table());
        let (part, object, lit) = (parts.alloc() as usize & 0xf_ffff, objects.alloc(), lights.alloc() as usize & 0xf_ffff);
        let (ids, scenes, zero, yes) = ([object; 3], [7u32; 3], [0u32; 3], [1u8; 3]);
        let (none, no, flag) = ([-1i32; 3], [0u8; 3], [0u16; 3]);
        let (mut world, one, three) = ([[0f32; 16]; 3], [2f32; 3], [[1f32; 3]; 3]);
        let live = || Scene {
            parts: &parts,
            objects: &objects,
            lights: &lights,
            tiles: &tiles,
            scenes: &tiles,
            part_count: 3,
            object_count: 3,
            light_count: 3,
            part_obj: ids.as_ptr(),
            part_world: world.as_mut_ptr(),
            part_lit: none.as_ptr(),
            part_lit_anim: no.as_ptr(),
            part_lit_colour: three.as_ptr(),
            part_lit_radius: one.as_ptr(),
            part_lit_mul: one.as_ptr(),
            obj_visible: yes.as_ptr(),
            obj_flags: flag.as_ptr(),
            obj_scene: scenes.as_ptr(),
            obj_attach_to: zero.as_ptr(),
            lit_obj: ids.as_ptr(),
            lit_part: none.as_ptr(),
            lit_tile: zero.as_ptr(),
            lit_pos: three.as_ptr(),
            lit_colour: three.as_ptr(),
            lit_range: one.as_ptr(),
            lit_multiplier: one.as_ptr(),
            lit_shadow: yes.as_ptr(),
            lit_ambient_only: no.as_ptr(),
            tile_light_ids: zero.as_ptr(),
        };
        let mut view = core::mem::MaybeUninit::<View>::uninit();
        let mut did = core::mem::MaybeUninit::<Did>::uninit();
        let mut pass = Pass { radius_mult: 1.0, directional: 1000.0, scene: 7, fade: 2, ..Pass::default() };
        // SAFETY: every pointer is to a local with room; the rig is freed once, before what it reads.
        unsafe {
            assert!(open(|| unreachable!(), view.as_mut_ptr(), other.as_ptr(), LAYOUT.len() as i32).is_null());
            let t = open(live, view.as_mut_ptr(), ours.as_ptr(), LAYOUT.len() as i32);
            let view = view.assume_init();
            let rest = Rest { colour: [0.5; 3], radius: 3.0, multiplier: 1.0, ambient: 0, shadow: 1 };
            (cxrs_rig_file(t, part as i32, &rest), cxrs_rig_file(t, 99, &rest));
            assert_eq!(((*view.head).filed, *view.part, *view.index_of.add(part)), (1, part as i32, 1));
            let mut walk = |pass: &Pass| {
                cxrs_rig_walk(t, pass, did.as_mut_ptr());
                did.assume_init()
            };
            assert_eq!(walk(&pass).how, how::ASKS);
            let known = Fact { flags: 3, ..Fact::default() };
            (view.facts.add(lit).write(known), view.facts.add(lights.head.high as usize).write(known));
            pass.flags = flags::WHOLE;
            let d = walk(&pass);
            assert_eq!((d.how, d.count, d.still, (*d.candidates.add(1)).id), (how::WHOLE, 2, 0, part as i64 + 1));
            assert_eq!(((*view.head).count, *view.id, *(*view.pos_range.add(1)).as_ptr().add(3), *view.caster_reach), (2, 4 + lit as i64, 3.0, 4.0));

            (*view.facts, *view.facts.add(1), pass.flags) = (known, known, 0);
            assert_eq!(((*view.looked_at).tile, (*view.looked_at.add(1)).tile, walk(&pass).how), (1, 0, how::KEPT));
            let cubes = [0, part as i64 + 1, 4 + lit as i64];
            assert_eq!((cxrs_rig_bind(t, cubes.as_ptr(), 3), *view.slot, *view.slot.add(1)), (2, 2, 1));
            assert_eq!((cxrs_rig_bind(t, null(), 0), *view.slot), (0, -1));
            cxrs_rig_drop(t, part as i32);
            pass.flags = flags::WHOLE;
            assert_eq!((walk(&pass).how, (*view.head).live, (*view.head).ghosts), (how::WHOLE, 1, 1));
            cxrs_rig_fade(t, 0);
            assert_eq!((*view.head).ghosts, 0);
            let rev = (*view.head).rev;
            (0..5).for_each(|what| cxrs_rig_tell(t, what));
            assert_eq!(((*view.head).rev, (*view.head).filed), (rev + 2, 0));
            cxrs_rig_audit(t);
            let (mut called, mut len) = (null(), 0);
            let mut audited = |k| (cxrs_rig_audited(t, k, &mut called, &mut len), len);
            assert_eq!([-1, 0, 3, 4].map(&mut audited), [(-1, 0), (0, 25), (0, 25), (-1, 25)]);
            cxrs_rig_free(t);
            cxrs_rig_free(null_mut());
        }
    }
}
