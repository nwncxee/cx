//! C ABI of the list of casters (`cx_core::alloy::db::casters`), C# side `managed/Alloy/Pass/CasterTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_casters_new`] answered and not given back, and `pass` a pass whose columns have a row for each slot and object
//! there can be. The game thread alone makes these calls; the workers of the stage write what the module of the list says they do.

pub mod bakes;

use alloc::boxed::Box;

use cx_core::alloy::db::arena::shared::Head as Meshes;
use cx_core::alloy::db::casters::staging::Staged;
use cx_core::alloy::db::casters::{Admitted, Batch, Caster, Casters, Counts, Did, Head, Over, Pass, Says, Seat, View};
use cx_core::alloy::db::recipes::{Recipes, SharedView};
use cx_core::alloy::db::seats::SeatView;
use cx_core::alloy::db::stage::Scene;
use cx_core::alloy::tails::types::{CasterSrcRecPod, MoverSpherePod};
use cx_core::graphics::tex_slots::shared::Shared;
use cx_host::services::alloy::casters::live;
use cx_host::services::alloy::seats::SeatDesk;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `CasterTable.Open` measures it.
const LAYOUT: [usize; 193] = layout! {
    Pass { columns held bone slots coverage cloth cloth_moved authored env_map traits touched touched_count features frame turn generation
        epoch hold least mask mask_holes mask_graded mask_dither player flags }
    Caster { sphere slot enroll object texture count first base staged seen content format cut cls faded off moves skinned creature noted }
    Seat { row of cast_at moved_at enroll moves }
    Batch { key start len moving vao content stage cut sets }
    Head { count movers moving events ghosts still_events held moving_spheres event_spheres collect generation epoch fresh_at collected_at
        list before staged batches masked creatures staged_rows tombstones tails staged_collect staged_list drawn offs offs_more invalidate
        counts }
    Admitted { count more }
    Counts { listed movers ghosts visited touched collects posed came turned cloths degenerate no_record not_finite masked no_texture
        no_program textures textures_cut audits stale dynamic_only sourced sourced_records over half source_audits source_missed
        source_extra turned_radius turned_most turned_most_slot }
    Did { how came flips movers }
    Staged { changed changed_count count from moving whole more over half audited }
    MoverSpherePod { cx cy cz radius }
    CasterSrcRecPod { index_count first_index base_vertex slot batch out_base set_flag count1 first1 count2 first2 }
    Says { count1 count2 content casts blended skinned }
    View { head rows seats movers moving events ghosts ghost_moved offs admits admitted source moving_source key row_of batches
        moving_spheres event_spheres slots ghosts_most queued_most moving_most }
};

/// The list over the seats at `seats`, the recipes at `recipes` and the ranges at `arena`, the scene database and the textures there are;
/// `view` is where C# reads it for as long as it lives. Null when C# lays one of the structs out in another way: `theirs` are its
/// numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_new(
    seats: *const SeatDesk, recipes: *const Recipes, arena: *const Meshes, view: *mut View, theirs: *const i32, n: i32,
) -> *mut Casters {
    // SAFETY: `seats` is what `cxrs_seats_new` answered, `recipes` what `cxrs_recipes_new` did and `arena` what `cxrs_arena_view` did;
    // none is given back before the list is.
    unsafe { open((*seats).seats.view(), (*recipes).lent().view(), arena, live, view, theirs, n) }
}

/// # Safety
/// As [`cxrs_casters_new`]; `view` has room for one and `theirs` has `n` numbers.
unsafe fn open(
    seats: SeatView, recipes: SharedView, arena: *const Meshes, live: impl FnOnce() -> (Scene, *const Shared, *const [u32; 4]),
    view: *mut View, theirs: *const i32, n: i32,
) -> *mut Casters {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let (scene, textures, part_textures) = live();
        let t = Box::new(Casters::over(Over { seats, scene, recipes, arena, textures, part_textures }));
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_free(t: *mut Casters) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Brings the list up to date with a frame, whose draw order is the `n` slots at `order`: see [`Casters::refresh`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_refresh(t: *mut Casters, pass: *const Pass, order: *const i32, n: i32, did: *mut Did) {
    let n = if order.is_null() { 0 } else { usize::try_from(n).unwrap_or(0) };
    // SAFETY: see the module's; `order` has `n` numbers and `did` has room for one.
    unsafe {
        let order = if n == 0 { &[] } else { core::slice::from_raw_parts(order, n) };
        did.write((*t).refresh(&*pass, order));
    }
}

/// Looks through all of the list at once, for a check: see [`Casters::audit_all`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_audit(t: *mut Casters, pass: *const Pass) {
    // SAFETY: see the module's; the list was brought up to date with `pass`.
    unsafe { (*t).audit_all(&*pass) };
}

/// How many of the `k`th kind the last whole walk found, below 0 past the last, and what that is called: see [`Casters::audited`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_audited(t: *const Casters, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: see the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// Stages the list for the frame's views: see [`Casters::stage`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_stage(t: *mut Casters, pass: *const Pass, did: *mut Staged) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).stage(&*pass)) };
}

/// What the list makes of `slot`: see [`Casters::says`]. A check asks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_says(t: *mut Casters, pass: *const Pass, slot: i32, says: *mut Says) {
    // SAFETY: see the module's; `says` has room for one.
    unsafe { says.write((*t).says(&*pass, slot)) };
}

/// A texture arrived: see [`Casters::arrived`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_arrived(t: *mut Casters, id: u32) {
    // SAFETY: see the module's.
    unsafe { (*t).arrived(id) };
}

/// Whether the next refresh looks for the casters of texture `id`, which with `forget` it does no longer. A check asks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_awaits(t: *mut Casters, id: u32, forget: u8) -> u8 {
    // SAFETY: see the module's.
    unsafe { (*t).awaits(id, forget != 0).into() }
}

/// Whether a caster that stands waits for the first image of its texture: see [`Casters::uncut`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_uncut(t: *const Casters) -> u8 {
    // SAFETY: see the module's.
    unsafe { (*t).uncut().into() }
}

/// Nobody is listed any more: see [`Casters::drop_list`], for 1 [`Casters::release`], and for 2, which a check asks, [`Casters::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_casters_drop(t: *mut Casters, how: u8) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    match how {
        0 => t.drop_list(),
        1 => t.release(),
        _ => t.forget(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};
    use core::sync::atomic::Ordering::Relaxed;
    use core::sync::atomic::{AtomicI32, AtomicUsize};
    use cx_core::alloy::db::arena::shared::{Seen, Shared as Arena};
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::seats::{Seats, Sizes};
    use cx_core::alloy::db::stage::Columns;
    use cx_core::graphics::tex_slots::shared::{Cell, Lent};

    /// Two slots, of which the first casts.
    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[60] += 4;
        let (mut objects, mut parts) = (RecordTable::new(3, false, false), RecordTable::new(3, false, false));
        let (object, _) = (objects.alloc(), parts.alloc());
        let seats = Seats::new(Sizes { slots: 2, recipes: 2, parts: 3, objects: 3 });
        seats.name(0, 1, 1);
        let (ids, zero, flags, own) = ([object; 3], [0u32; 3], [0u16; 3], [[0u32; 4]; 3]);
        let (recipes, arena, textures) = (Recipes::new(), Arena::default(), Lent::new());
        arena.row_made(5).write(&Seen { id: 5, count: [30, 0, 0], ..Seen::default() });
        arena.resident[0].store(1, Relaxed);
        // SAFETY: a recipe of the table; and a struct of pointers, of which those that are read are set below.
        let mut columns: Columns = unsafe {
            (*recipes.lent().view().range.add(1)).set(5);
            core::mem::zeroed()
        };
        let (mut sphere, mut casts, mut moved, mut faded) = ([[4.0, 0.0, 0.0, 1.0f32]; 2], [1u8, 0], [-9i32; 2], [0u8; 2]);
        let (cls, feat) = ([0u8; 2], [[0f32; 4]; 2]);
        (columns.cls, columns.feat) = (cls.as_ptr(), feat.as_ptr());
        (columns.cast_sphere, columns.cast_ok) = (sphere.as_mut_ptr(), casts.as_mut_ptr());
        (columns.cast_moved_at, columns.cast_faded) = (moved.as_mut_ptr(), faded.as_mut_ptr());
        // SAFETY: a struct of pointers and numbers; the list reads of the scene what is set here.
        let mut scene: Scene = unsafe { core::mem::zeroed() };
        (scene.parts, scene.objects, scene.part_count, scene.object_count) = (&parts, &objects, 3, 3);
        (scene.part_obj, scene.obj_root, scene.obj_attach) = (ids.as_ptr(), ids.as_ptr(), zero.as_ptr());
        (scene.obj_flags, scene.obj_seam) = (flags.as_ptr(), zero.as_ptr());
        let (held, bone, slots, no, names) = ([1isize; 2], [-1i32; 2], [0i32; 2], [0u8; 2], [const { AtomicUsize::new(0) }; 3]);
        let touched = [AtomicI32::new(0), AtomicI32::new(i32::MIN)];
        // SAFETY: as above.
        let mut pass: Pass = unsafe { core::mem::zeroed() };
        (pass.columns, pass.held, pass.bone, pass.slots) = (&columns, held.as_ptr(), bone.as_ptr(), slots.as_ptr());
        (pass.coverage, pass.cloth, pass.cloth_moved) = (no.as_ptr(), no.as_ptr(), slots.as_ptr());
        (pass.authored, pass.env_map, pass.traits) = (names.as_ptr(), names.as_ptr(), no.as_ptr());
        (pass.touched, pass.features, pass.frame, pass.turn) = (touched.as_ptr(), 2, 1, 1);
        (pass.generation, pass.epoch, pass.flags) = (1, 1, 1 << 3 | 1 << 6);

        let mut view = core::mem::MaybeUninit::<View>::uninit();
        let (mut did, order) = (Did::default(), [0, 1, 7, -1]);
        let mut staged = core::mem::MaybeUninit::<Staged>::uninit();
        // SAFETY: every pointer is to a local with room; the list is freed once, before what it reads.
        unsafe {
            let live = || (scene, &raw const *textures, own.as_ptr());
            let (meshes, n) = (&raw const *arena, LAYOUT.len() as i32);
            let recipes = || recipes.lent().view();
            assert!(open(seats.view(), recipes(), meshes, || unreachable!(), view.as_mut_ptr(), other.as_ptr(), n).is_null());
            let t = open(seats.view(), recipes(), meshes, live, view.as_mut_ptr(), ours.as_ptr(), n);
            let view = view.assume_init();
            cxrs_casters_refresh(t, &pass, order.as_ptr(), 4, &mut did);
            assert_eq!((did.how, did.came, (*view.head).count, (*view.rows).count, (*view.seats).of), (2, 1, 1, 30, 1));
            cxrs_casters_stage(t, &pass, staged.as_mut_ptr());
            let s = staged.assume_init();
            assert_eq!((s.whole, s.count, (*view.source).index_count, (*view.batches).len), (1, 1, 30, 1));

            let (mut called, mut len) = (null(), 0);
            let mut audited = |k| (cxrs_casters_audited(t, k, &mut called, &mut len), len);
            cxrs_casters_audit(t, &pass);
            assert_eq!(((0..8).map(|k| audited(k).0).collect::<Vec<_>>(), audited(0).1), (vec![0; 8], "casters in another's seat".len() as i32));
            assert_eq!((audited(8).0, audited(-1).0), (-1, -1));

            let mut says = [Says::default(); 4];
            for (slot, s) in [0, 1, 2, -1].into_iter().zip(&mut says) {
                cxrs_casters_says(t, &pass, slot, s);
            }
            let casts = Says { casts: 1, ..Says::default() };
            assert_eq!(says, [casts, Says::default(), Says::default(), Says::default()]);

            // it stands, and is turned off; the slot a worker left behind is nobody's
            columns.cast_ok.write(0);
            (pass.frame, pass.turn, pass.touched_count) = (2, 2, 2);
            cxrs_casters_refresh(t, &pass, null(), 9, &mut did);
            assert_eq!((did, (*view.rows).off, (*view.head).ghosts, (*view.ghosts).cx), (Did::default(), 1, 1, 4.0));
            cxrs_casters_stage(t, &pass, staged.as_mut_ptr());
            let s = staged.assume_init();
            assert_eq!((s.whole, s.changed_count, *s.changed, (*view.source).index_count), (0, 1, 0, 0));

            (cxrs_casters_arrived(t, 0), cxrs_casters_arrived(t, 7));
            assert_eq!([(0, 0), (7, 1), (7, 0)].map(|(id, forget)| cxrs_casters_awaits(t, id, forget)), [0, 1, 0]);
            assert_eq!(cxrs_casters_uncut(t), 0);
            cxrs_casters_drop(t, 0);
            assert_eq!(((*view.head).count, (*view.head).generation, (*view.head).before), (0, -1, 1));
            cxrs_casters_drop(t, 1);
            assert_eq!(((*view.head).before, (*view.head).invalidate), (0, 1));
            cxrs_casters_drop(t, 2);
            assert_eq!(((*view.head).collect, (*view.rows).slot, (*view.seats).of, (*view.source).slot), (0, 0, 0, 0));
            cxrs_casters_free(t);
            cxrs_casters_free(null_mut());
        }
    }
}
