//! C ABI of a pass's stage (`cx_core::alloy::db::stage`), C# side `managed/Alloy/Scene/StageTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_stage_new`] answered and not given back. The game thread alone makes and frees one; the workers of a pass call
//! [`cxrs_stage_share`] and [`cxrs_stage_write`] at the same time, as `cx_core::alloy::db::stage` has it.

use alloc::boxed::Box;

use cx_core::alloy::db::arena::shared::Head;
use cx_core::alloy::db::poses::Poses;
use cx_core::alloy::db::recipes::{Recipes, SharedView};
use cx_core::alloy::db::seats::SeatView;
use cx_core::alloy::db::stage::write::fold::Seated;
use cx_core::alloy::db::stage::{
    Columns, Glimpse, Levels, Params, Pass, Record, Row, Scene, Settled, Shared, Stage, Todo, Unseen, Wrote,
};
use cx_host::services::alloy::seats::SeatDesk;
use cx_host::services::alloy::stage::live;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `StageTable.Open` measures it.
const LAYOUT: [usize; 222] = layout! {
    Pass { slot cls dissolves verdict drawn_dissolving row word left bone lit textures record params sphere entered composed wet bobs
        bob_up bob_by authored columns todo dirty touched bounds pose_now pose_before part_clock object_clock poses dangly_frame unseen_opacity unseen_glow
        outline_only leaves track routed slots objects epoch frame texture_serial level_epoch any_wet any_bobs lighting levels }
    Levels { eye scale px1 px2 char_px1 char_px2 bias player on chars player_full }
    Row { slot entry index_count base_vertex vao item tid slots feat blend level range index_count1 index_count2 gain1 gain2 index_at
        index_at1 index_at2 mode gob cls src dst wash lit dissolves no_cull has_gob moved posed dangly decal precomputed base_only
        bakeable joins cuts kind }
    Settled { part_clock object_clock epoch enroll part composed level_epoch valid cls dissolves ground word row }
    Shared { from left settled }
    Unseen { amount on }
    Record { model cos sin dissolve alpha ambient diffuse emissive pbr slots custom feat prev ext }
    Params { specularity roughness metallicness slot_flags custom ext displacement glass look }
    Columns { cls src dst wash decal no_cull moves entry feat cos sin tid slots index_at index_count base_vertex centre_x centre_y centre_z
        radius box_x box_y box_z box_radius world_box cull_box cast_sphere cast_slack cast_model cast_moved_at cast_ok cast_faded fading
        cast_key moved_at dangly_at }
    Todo { rank facts feat slack why }
    Glimpse { alpha ambient diffuse emissive slots }
    Wrote { dirty touched bounds stable dissolve moved other boxes casts_on casts_off tiles objects creatures fades misses sample
        sample_why before after }
    Seated { slot facts feat slack maps }
};

/// The stage of the seats at `seats`, of the recipes at `recipes` and of the ranges at `arena` over the scene database there is, and at
/// `settled` where C# finds what each slot settled with.
/// Null when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_new(
    seats: *const SeatDesk, recipes: *const Recipes, arena: *const Head, settled: *mut *mut Settled, theirs: *const i32, n: i32,
) -> *mut Stage {
    // SAFETY: `seats` is what `cxrs_seats_new` answered, `recipes` what `cxrs_recipes_new` did and `arena` what `cxrs_arena_view` did;
    // none is given back before the stage is.
    unsafe { open((*seats).seats.view(), (*recipes).lent().view(), arena, live, settled, theirs, n) }
}

/// # Safety
/// As [`cxrs_stage_new`]; `settled` has room for a pointer and `theirs` has `n` numbers.
unsafe fn open(
    seats: SeatView, recipes: SharedView, arena: *const Head, scene: impl FnOnce() -> Scene, settled: *mut *mut Settled,
    theirs: *const i32, n: i32,
) -> *mut Stage {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Stage::over(seats, scene(), recipes, arena));
        settled.write(t.settled());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_free(t: *mut Stage) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Looks through a 64th of the seats for staged words that speak of somebody else, after the first pass of a frame; the whole walks so
/// far. See [`Stage::audit`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_audit(t: *mut Stage, pass: *const Pass, poses: *const Poses) -> i64 {
    // SAFETY: see the module's; `poses` is what `cxrs_poses_new` answered.
    unsafe { (*t).audit(&*pass, &*poses) }
}

/// What the last whole walk found of the `k`th kind, -1 past the last; `name` gets what it is called and `len` how long that is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_audited(t: *const Stage, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: see the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// Worker `w`'s share of the ranks of `pass`, cut in `chunks`: see [`Stage::share`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_share(t: *const Stage, pass: *const Pass, w: i32, chunks: i32, did: *mut Shared) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).share(&*pass, w, chunks)) };
}

/// Stages in full the `n` parts at `todo[from..]` of `pass`: see [`Stage::write`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_write(t: *const Stage, pass: *const Pass, from: i32, n: i32, did: *mut Wrote) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).write(&*pass, from, n)) };
}

/// Stages the `n` seats at `seats` ahead of any pass: see [`Stage::fold`]. No worker is at a pass meanwhile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_fold(t: *const Stage, pass: *const Pass, seats: *const Seated, n: i32, did: *mut Wrote) {
    // SAFETY: see the module's; `seats` has `n` rows and each list of the pass twice as many, and `did` has room for one.
    unsafe { did.write((*t).fold(&*pass, seats, usize::try_from(n).unwrap_or(0))) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use cx_core::alloy::db::stage::write::facts;
    use core::ptr::null_mut;
    use core::sync::atomic::AtomicUsize;
    use cx_core::alloy::db::arena::shared::Shared as Arena;
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::seats::{Seats, Sizes};
    use cx_core::alloy::db::stage::{Pose, RowCell};

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[60] += 4;
        let mut objects = RecordTable::new(3, false, false);
        let mut parts = RecordTable::new(3, false, false);
        let (object, _) = (objects.alloc(), parts.alloc());
        let seats = Seats::new(Sizes { slots: 2, recipes: 1, parts: 3, objects: 3 });
        seats.name(0, 1, 0);
        let (part_obj, unseen, attach, flags, seam) = ([object; 3], [Unseen::default(); 3], [0u32; 3], [0u16; 3], [0u32; 3]);
        // what the full stage alone reads: zeros, with room for the widest row of each table
        let nothing = [[0u64; 8]; 3];
        let nothing: *const u8 = nothing.as_ptr().cast();
        let (scenes, recipes, arena) = (RecordTable::new(3, false, false), Recipes::new(), Arena::default());
        let mut room = vec![[0u64; 16]; size_of::<Columns>() / size_of::<*mut u8>()];
        let rooms = room.as_mut_ptr();
        let rooms: [*mut u8; size_of::<Columns>() / size_of::<*mut u8>()] = core::array::from_fn(|k| rooms.wrapping_add(k).cast());
        // SAFETY: a struct of pointers, and as many of them.
        let columns: Columns = unsafe { core::mem::transmute(rooms) };
        let poses: [Pose; 1] = [[0; 1024]];
        let (mut todo, mut lists) = ([Todo { rank: 9, ..Todo::default() }; 3], [[-1; 6]; 3]);
        let scene = || Scene {
            parts: &parts,
            objects: &objects,
            part_count: 3,
            object_count: 3,
            part_obj: part_obj.as_ptr(),
            obj_unseen: unseen.as_ptr(),
            obj_root: part_obj.as_ptr(),
            obj_attach: attach.as_ptr(),
            obj_flags: flags.as_ptr(),
            obj_seam: seam.as_ptr(),
            obj_tint: nothing.cast(),
            obj_emissive: nothing.cast(),
            obj_scene: nothing.cast(),
            obj_visible: nothing,
            obj_sphere: nothing.cast(),
            obj_lod_shown: nothing,
            part_world: nothing.cast(),
            part_alpha: nothing.cast(),
            part_fade: nothing.cast(),
            part_self_illum: nothing.cast(),
            part_reveal: nothing.cast(),
            part_enabled: nothing,
            part_merged: nothing,
            part_lod_tree: nothing,
            scenes: &scenes,
            scene_is_world: nothing,
        };
        let (slot, cls, no, bone, serial) = ([0, 1, -1], [0u8; 3], [0u8; 3], [-1; 2], [1; 2]);
        let (mut verdict, mut drawn, mut row, mut left) = ([9u8; 3], [9u8; 3], [Row::default(); 3], [-1; 3]);
        let (mut record, params, mut sphere, zero) = ([Record::default(); 2], [Params::default(); 2], [[0f32; 4]; 2], [0i32; 3]);
        let whole = [const { AtomicUsize::new(0) }; 3];
        let mut word = [0u64; 3];
        let mut settled = null_mut();
        let mut did = Shared::default();
        // SAFETY: every pointer is to a local with room; the stage is freed once, before what it reads.
        unsafe {
            let (recipes, arena) = (|| recipes.lent().view(), &raw const *arena);
            assert!(open(seats.view(), recipes(), arena, scene, &mut settled, other.as_ptr(), LAYOUT.len() as i32).is_null());
            let t = open(seats.view(), recipes(), arena, scene, &mut settled, ours.as_ptr(), LAYOUT.len() as i32);
            let pass = Pass {
                slot: slot.as_ptr(),
                cls: cls.as_ptr(),
                dissolves: no.as_ptr(),
                verdict: verdict.as_mut_ptr(),
                drawn_dissolving: drawn.as_mut_ptr(),
                row: row.as_mut_ptr(),
                word: word.as_mut_ptr(),
                left: left.as_mut_ptr(),
                bone: bone.as_ptr(),
                lit: no.as_ptr(),
                textures: serial.as_ptr(),
                record: record.as_mut_ptr(),
                params: params.as_ptr(),
                sphere: sphere.as_mut_ptr(),
                entered: null_mut(),
                composed: zero.as_ptr(),
                wet: zero.as_ptr().cast(),
                bobs: zero.as_ptr().cast(),
                bob_up: nothing.cast(),
                bob_by: nothing.cast(),
                authored: whole.as_ptr(),
                columns: &columns,
                todo: todo.as_mut_ptr(),
                dirty: lists[0].as_mut_ptr(),
                touched: lists[1].as_mut_ptr(),
                bounds: lists[2].as_mut_ptr(),
                pose_now: poses.as_ptr(),
                pose_before: poses.as_ptr(),
                part_clock: 0,
                object_clock: 0,
                poses: 1,
                dangly_frame: 0,
                unseen_opacity: 1.0,
                unseen_glow: 0,
                outline_only: 0,
                leaves: 0,
                track: 0,
                routed: 3,
                slots: 2,
                objects: 3,
                epoch: 0,
                frame: 1,
                texture_serial: 1,
                level_epoch: 0,
                any_wet: 0,
                any_bobs: 0,
                lighting: 0,
                levels: Levels::default(),
            };
            cxrs_stage_share(t, &pass, 0, 1, &mut did);
            assert_eq!(did, Shared { from: 0, left: 3, settled: 0 });
            let clocks = (parts.head().mark, objects.head().mark);
            settled.write(Settled {
                part_clock: clocks.0,
                object_clock: clocks.1,
                epoch: 0,
                enroll: 0,
                part: 1,
                composed: 0,
                level_epoch: 0,
                valid: 1,
                cls: 0,
                dissolves: 0,
                ground: 0,
                word: 7,
                row: RowCell(Row { tid: 8, ..Row::default() }),
            });
            cxrs_stage_share(t, &pass, 0, 1, &mut did);
            assert_eq!((did, *pass.left, *pass.left.add(1)), (Shared { from: 0, left: 2, settled: 1 }, 2, 4));
            assert_eq!(((*pass.row).tid, *pass.verdict, *pass.verdict.add(1)), (8, 1, 9));
            for (w, chunks) in [(1, 1), (-1, 2), (0, 0), (i32::MAX, i32::MAX)] {
                cxrs_stage_share(t, &pass, w, chunks, &mut did);
                assert_eq!((did.left, did.settled), (0, 0), "share {w} of {chunks} has none");
            }
            let mut wrote = Wrote { dirty: 5, ..Wrote::default() };
            cxrs_stage_write(t, &pass, 0, 3, &mut wrote);
            assert_eq!(wrote, Wrote::default(), "no rank 9");
            pass.todo.add(1).write(Todo { rank: 0, facts: facts::RENAMED, ..Todo::default() });
            cxrs_stage_write(t, &pass, 1, 1, &mut wrote);
            assert_eq!((wrote.dirty, wrote.other, *pass.dirty.add(2), *pass.dirty), (2, 1, 0, -1), "its name moved, and it is hidden");
            // a record of another epoch is written whole, and a seat there is not is nobody's
            let named = [Seated { slot: 7, ..Seated::default() }, Seated { slot: 0, facts: facts::GONE, ..Seated::default() }];
            cxrs_stage_fold(t, &Pass { epoch: 1, ..pass }, named.as_ptr(), 2, &mut wrote);
            assert_eq!((wrote.dirty, wrote.casts_on, *pass.dirty), (1, 0, 0));
            cxrs_stage_fold(t, &pass, named.as_ptr(), -1, &mut wrote);
            assert_eq!(wrote, Wrote::default());
            // a walk of the seats is a share a frame, and the first of them is over in this one
            let poses = Poses::default();
            assert_eq!((cxrs_stage_audit(t, &pass, &poses), cxrs_stage_audit(t, &pass, &poses)), (0, 0));
            let walks = (2..66).map(|frame| cxrs_stage_audit(t, &Pass { frame, ..pass }, &poses)).last();
            assert_eq!(walks, Some(1));
            let (mut called, mut len) = (core::ptr::null(), 0);
            let mut audited = |k| (cxrs_stage_audited(t, k, &mut called, &mut len), len);
            assert_eq!([0, 1, 3, 4].map(|k| audited(k).0), [0; 4]);
            assert_eq!((audited(4).1, audited(7).0, audited(-1).0), ("empty seats that are posed".len() as i32, -1, -1));

            cxrs_stage_free(t);
            cxrs_stage_free(null_mut());
        }
    }
}
