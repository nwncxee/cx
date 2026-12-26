//! C ABI of a pass's stage (`cx_core::alloy::db::stage`), C# side `managed/Alloy/Scene/AlloyRenderer.StageWalk.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_stage_new`] answered and not given back. The game thread alone makes and frees one; the workers of a pass call
//! [`cxrs_stage_share`] at the same time, as `cx_core::alloy::db::stage` has it.

use alloc::boxed::Box;

use cx_core::alloy::db::seats::SeatView;
use cx_core::alloy::db::stage::{Levels, Params, Pass, Record, Row, Scene, Settled, Shared, Stage, Unseen};
use cx_host::services::alloy::seats::SeatDesk;
use cx_host::services::alloy::stage::live;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `StageTable.Open` measures it.
const LAYOUT: [usize; 105] = layout! {
    Pass { slot cls dissolves verdict drawn_dissolving row left bone lit textures record params sphere entered composed wet bobs authored
        routed slots objects epoch frame texture_serial level_epoch any_wet any_bobs lighting levels }
    Levels { eye scale px1 px2 char_px1 char_px2 bias player on chars player_full }
    Row { slot entry index_count base_vertex vao item tid slots feat blend level range index_count1 index_count2 gain1 gain2 index_at
        index_at1 index_at2 mode gob cls src dst wash lit dissolves no_cull has_gob moved posed dangly decal precomputed base_only
        bakeable joins cuts }
    Settled { part_clock object_clock epoch enroll part composed level_epoch valid cls dissolves ground row }
    Shared { from left settled }
    Unseen { amount on }
    Record { wet }
    Params { wet }
};

/// The stage of the seats at `seats` over the scene database there is, and at `settled` where C# finds what each slot settled with.
/// Null when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_new(seats: *const SeatDesk, settled: *mut *mut Settled, theirs: *const i32, n: i32) -> *mut Stage {
    // SAFETY: `seats` is what `cxrs_seats_new` answered and is not given back before the stage is.
    unsafe { open((*seats).seats.view(), live, settled, theirs, n) }
}

/// # Safety
/// As [`cxrs_stage_new`]; `settled` has room for a pointer and `theirs` has `n` numbers.
unsafe fn open(seats: SeatView, scene: impl FnOnce() -> Scene, settled: *mut *mut Settled, theirs: *const i32, n: i32) -> *mut Stage {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Stage::over(seats, scene()));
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

/// Worker `w`'s share of the ranks of `pass`, cut in `chunks`: see [`Stage::share`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_stage_share(t: *const Stage, pass: *const Pass, w: i32, chunks: i32, did: *mut Shared) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).share(&*pass, w, chunks)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::ptr::null_mut;
    use core::sync::atomic::AtomicUsize;
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::seats::{Seats, Sizes};
    use cx_core::alloy::db::stage::RowCell;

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
        };
        let (slot, cls, no, bone, serial) = ([0, 1, -1], [0u8; 3], [0u8; 3], [-1; 2], [1; 2]);
        let (mut verdict, mut drawn, mut row, mut left) = ([9u8; 3], [9u8; 3], [Row::default(); 3], [-1; 3]);
        let (record, params, sphere, zero) = (
            vec![Record { before: [0.0; 69], wet: 0.0, after: [0.0; 2] }; 2],
            vec![Params { before: [0.0; 17], wet: 0.0, after: [0.0; 4] }; 2],
            [[0f32; 4]; 2],
            [0i32; 3],
        );
        let whole = [const { AtomicUsize::new(0) }; 3];
        let mut settled = null_mut();
        let mut did = Shared::default();
        // SAFETY: every pointer is to a local with room; the stage is freed once, before what it reads.
        unsafe {
            assert!(open(seats.view(), scene, &mut settled, other.as_ptr(), 105).is_null());
            let t = open(seats.view(), scene, &mut settled, ours.as_ptr(), 105);
            let pass = Pass {
                slot: slot.as_ptr(),
                cls: cls.as_ptr(),
                dissolves: no.as_ptr(),
                verdict: verdict.as_mut_ptr(),
                drawn_dissolving: drawn.as_mut_ptr(),
                row: row.as_mut_ptr(),
                left: left.as_mut_ptr(),
                bone: bone.as_ptr(),
                lit: no.as_ptr(),
                textures: serial.as_ptr(),
                record: record.as_ptr(),
                params: params.as_ptr(),
                sphere: sphere.as_ptr(),
                entered: null_mut(),
                composed: zero.as_ptr(),
                wet: zero.as_ptr().cast(),
                bobs: zero.as_ptr().cast(),
                authored: whole.as_ptr(),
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
                row: RowCell(Row { tid: 8, ..Row::default() }),
            });
            cxrs_stage_share(t, &pass, 0, 1, &mut did);
            assert_eq!((did, *pass.left, *pass.left.add(1)), (Shared { from: 0, left: 2, settled: 1 }, 2, 4));
            assert_eq!(((*pass.row).tid, *pass.verdict, *pass.verdict.add(1)), (8, 1, 9));
            for (w, chunks) in [(1, 1), (-1, 2), (0, 0), (i32::MAX, i32::MAX)] {
                cxrs_stage_share(t, &pass, w, chunks, &mut did);
                assert_eq!((did.left, did.settled), (0, 0), "share {w} of {chunks} has none");
            }
            cxrs_stage_free(t);
            cxrs_stage_free(null_mut());
        }
    }
}
