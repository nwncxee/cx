//! C ABI of the shadow maps' bakes (`cx_core::alloy::db::casters::bakes`), C# side `managed/Alloy/Pass/CasterBakes.cs`.
//!
//! # Safety, for every call here
//! As the module of the list says. The lights of an [`Ask`] are as many as it says, and its two calls return to where they were called from.

use cx_core::alloy::db::casters::Casters;
use cx_core::alloy::db::casters::bakes::cubes::CubesDid;
use cx_core::alloy::db::casters::bakes::sun::SunDid;
use cx_core::alloy::db::casters::bakes::{Ask, BakesView, Cascade, Cover, Cube, Page, Seen, Shown, Tally, Target};

use crate::{laid_out, layout};

/// Every struct of this ABI, as `CasterBakes.Open` measures it.
const LAYOUT: [usize; 180] = layout! {
    Ask { clear reserve light_at light_reach light_id light_carried lights flags frame sun_size cube_size moving_size cascades cubes pages focus sun
        sun_reach fits sun_full grass cube_reach near fade fade_cubes ranks full most_cubes hold px1 px2 bias eye look_at fovy aspect
        eye_near eye_far }
    Seen { vp focus reach dir along receiver point set layer lod1 lod2 spare }
    Target { size layer map set }
    Cascade { key moving_key centre dir radius size at often up_x baked event fitted key_combined combined moving_baked }
    Cube { id at far was_at moved_at moved_before fade baked_at page baked event held roams combined }
    Page { cube faces near held baked }
    Cover { vp key centre at baked_at baked fitted up_x came }
    Tally { why baked stood unseen held roamed turnovers pages faces pages_held lights sun_baked sun_stood sun_moving sun_moving_held
        sun_hits sun_tails cube_tails by_cascade covers covers_held hot_cubes hot_balls hot_within hot_roams }
    Shown { queued views cascades cubes cascades_at cubes_at balls window focus near up_x full sun_ran sun_whole cubes_ran cubes_whole
        tally }
    SunDid { fitted baked grass grass_moving }
    CubesDid { baked held moving }
    BakesView { shown cascade_vp cascade_texel cascade_range cascade_fit cascade_moving cube_lit cube_id cube_page cube_near cube_fade balls
        cascade cube page cover seen target cascades_most cubes_most balls_most views_most }
};

/// Where C# reads what the maps hold, for as long as the list lives. 0 when it lays one of the structs out in another way: `theirs`
/// are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_open(t: *const Casters, view: *mut BakesView, theirs: *const i32, n: i32) -> u8 {
    // SAFETY: see the module's; `view` has room for one and `theirs` has `n` numbers.
    unsafe {
        let same = laid_out(theirs, n, &LAYOUT);
        if same {
            view.write((*t).bakes());
        }
        same.into()
    }
}

/// The sun's cascades: see [`Casters::bake_sun`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_sun(t: *mut Casters, ask: *const Ask, did: *mut SunDid) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).bake_sun(&*ask)) };
}

/// The cubes of the lights nearby: see [`Casters::bake_cubes`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_cubes(t: *mut Casters, ask: *const Ask, did: *mut CubesDid) {
    // SAFETY: as above.
    unsafe { did.write((*t).bake_cubes(&*ask)) };
}

/// The view the rain falls by, the way of `dir`: see [`Casters::bake_cover`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_cover(t: *mut Casters, ask: *const Ask, dir: *const [f32; 3], reach: f32) -> u8 {
    // SAFETY: see the module's; `dir` are three numbers.
    unsafe { (*t).bake_cover(&*ask, *dir, reach) }
}

/// The sky from above, under the matrix `vp`: see [`Casters::bake_sky`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_sky(
    t: *mut Casters, ask: *const Ask, vp: *const [f32; 16], centre: *const [f32; 3], reach: f32, size: i32,
) -> u8 {
    // SAFETY: see the module's; `vp` are sixteen numbers and `centre` three.
    unsafe { (*t).bake_sky(&*ask, &*vp, *centre, reach, size).into() }
}

/// A cube of the lightmap's: see [`Casters::bake_lightmap`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_lightmap(
    t: *mut Casters, ask: *const Ask, at: *const [f32; 3], near: f32, far: f32, size: i32, slot: i32,
) -> u8 {
    // SAFETY: see the module's; `at` are three numbers.
    unsafe { (*t).bake_lightmap(&*ask, *at, near, far, size, slot).into() }
}

/// Something happened to all of the maps at once: see [`Casters::edge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_edge(t: *mut Casters, what: u8) {
    // SAFETY: see the module's.
    unsafe { (*t).edge(what) };
}

/// The views of `frame` were recorded, below 0 for not: see [`Casters::recorded`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_recorded(t: *mut Casters, frame: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).recorded(frame) };
}

/// The passes of the frame are done: see [`Casters::passed`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bakes_passed(t: *mut Casters, ask: *const Ask, sound: u8) {
    // SAFETY: see the module's.
    unsafe { (*t).passed(&*ask, sound != 0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::casters::{cxrs_casters_free, open as list};
    use core::cell::Cell;
    use core::mem::{MaybeUninit, zeroed};
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::arena::shared::Shared as Arena;
    use cx_core::alloy::db::casters::View;
    use cx_core::alloy::db::casters::bakes::{asks, edges};
    use cx_core::alloy::db::recipes::Recipes;
    use cx_core::alloy::db::seats::{Seats, Sizes};

    thread_local! {
        /// What the device is asked while a pass runs: the layers cleared and the cubes made room for; and what it answers.
        static ASKED: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
        static ANSWER: Cell<i32> = const { Cell::new(1) };
        /// Where C#'s own half writes when it makes room: the maps' numbers, through the pointer it was lent.
        static CUBES: Cell<*mut Cube> = const { Cell::new(null_mut()) };
    }

    extern "C" fn clear(_: i32, _: i32) -> i32 {
        ASKED.set((ASKED.get().0 + 1, ASKED.get().1));
        ANSWER.get()
    }

    extern "C" fn reserve(cubes: i32) -> i32 {
        ASKED.set((ASKED.get().0, cubes));
        // SAFETY: the pass that calls this lent the row, and holds no reference to it across the call.
        unsafe { (*CUBES.get()).baked = 0 };
        ANSWER.get()
    }

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[90] += 8;
        let seats = Seats::new(Sizes { slots: 2, recipes: 2, parts: 3, objects: 3 });
        let (recipes, arena) = (Recipes::new(), Arena::default());
        let theirs = crate::alloy::casters::LAYOUT.map(|n| n as i32);
        let (at, reach, id, carried) = ([[0.0, 0.0, 2.0f32], [9.0, 0.0, 2.0]], [5.0f32; 2], [7isize, 8], [0u8, 1]);
        // SAFETY: a struct of numbers and pointers; the calls that may not be null are set before it is read.
        let mut ask = unsafe {
            let mut a = MaybeUninit::<Ask>::zeroed();
            (&raw mut (*a.as_mut_ptr()).clear).write(clear);
            (&raw mut (*a.as_mut_ptr()).reserve).write(reserve);
            a.assume_init()
        };
        (ask.light_at, ask.light_reach, ask.light_id, ask.lights) = (at.as_ptr(), reach.as_ptr(), id.as_ptr(), 2);
        ask.light_carried = carried.as_ptr();
        (ask.flags, ask.frame) = (asks::STAGED | asks::ARMED | asks::EVENTS, 1);
        (ask.sun_size, ask.cube_size, ask.moving_size) = (1024, 512, 256);
        (ask.cascades, ask.cubes, ask.pages, ask.ranks, ask.full, ask.hold) = (2, 4, 2, 64, 64, 2);
        (ask.sun, ask.sun_reach, ask.near, ask.fade) = ([0.0, 0.0, -1.0], 80.0, 0.3, 2);
        let (mut sun, mut cubes) = (SunDid::default(), CubesDid::default());
        // SAFETY: every pointer is to a local with room; nobody is asked for the scene; the list is freed once, before what it reads.
        unsafe {
            let mut seen = MaybeUninit::<View>::uninit();
            let live = || (zeroed(), null(), null());
            let t = list(seats.view(), recipes.lent().view(), &raw const *arena, live, seen.as_mut_ptr(), theirs.as_ptr(), theirs.len() as i32);
            let mut view = MaybeUninit::<BakesView>::uninit();
            assert_eq!(cxrs_bakes_open(t, view.as_mut_ptr(), other.as_ptr(), other.len() as i32), 0);
            assert_eq!(cxrs_bakes_open(t, view.as_mut_ptr(), ours.as_ptr(), 3), 0);
            assert_eq!(cxrs_bakes_open(t, view.as_mut_ptr(), ours.as_ptr(), ours.len() as i32), 1);
            let v = view.assume_init();
            CUBES.set(v.cube);

            // Nothing selects who casts, so each cascade is cleared; the cubes have a queue.
            cxrs_bakes_sun(t, &ask, &mut sun);
            assert_eq!((ASKED.get().0, (*v.shown).cascades, (*v.shown).queued), (2, 2, 0));
            ask.flags |= asks::SELECTS;
            cxrs_bakes_cubes(t, &ask, &mut cubes);
            assert_eq!((ASKED.get().1 > 0, (*v.shown).cubes_ran, *v.cube_id), (true, 1, 7));
            let queued = (*v.shown).queued;
            assert!((0..=v.views_most).contains(&queued));
            assert_eq!(cxrs_bakes_cover(t, &ask, &ask.sun, 40.0), 2);
            assert_eq!((*v.shown).queued, queued + 1);
            assert_eq!(cxrs_bakes_sky(t, &ask, &[0.0; 16], &[0.0; 3], 40.0, 256), 1);
            assert_eq!(cxrs_bakes_lightmap(t, &ask, &at[0], 0.3, 5.0, 128, 0), 1);
            assert_eq!((*v.shown).queued, queued + 8);
            // The queue takes no more than it has room for, and says so.
            (*v.shown).queued = v.views_most;
            assert_eq!(cxrs_bakes_lightmap(t, &ask, &at[0], 0.3, 5.0, 128, 0), 0);
            assert_eq!(((*v.shown).queued, (*v.shown).full), (v.views_most, 1));

            (cxrs_bakes_recorded(t, 1), cxrs_bakes_passed(t, &ask, 1));
            // A device that refuses, a light that is no number, and numbers no frame has.
            ANSWER.set(-1);
            let nan = [[f32::NAN; 3]; 2];
            (ask.light_at, ask.frame, ask.flags) = (nan.as_ptr(), 2, ask.flags | asks::INVALIDATE);
            (*v.shown).queued = 0;
            (cxrs_bakes_sun(t, &ask, &mut sun), cxrs_bakes_cubes(t, &ask, &mut cubes));
            assert_eq!(cubes, CubesDid::default());
            (ask.cascades, ask.cubes, ask.pages, ask.lights) = (i32::MAX, -1, i32::MIN, -5);
            (cxrs_bakes_sun(t, &ask, &mut sun), cxrs_bakes_cubes(t, &ask, &mut cubes));
            for what in [edges::RELEASE, edges::WORLD, edges::LOST, edges::SPENT, edges::UNSEEN, edges::RESIZED, edges::FORGET, 200] {
                cxrs_bakes_edge(t, what);
            }
            assert_eq!(((*v.shown).cascades, (*v.shown).cubes, (*v.shown).queued), (0, 0, 0));
            cxrs_casters_free(t);
        }
    }
}
