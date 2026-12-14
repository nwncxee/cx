use alloc::boxed::Box;
use cx_core::alloy::db::mesh_arena::{ArenaBook, ParkOutcome, ParkedPlacement, RELEASE_NOT_LIVE};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_arena_book_new() -> *mut ArenaBook {
    Box::into_raw(Box::new(ArenaBook::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_free(b: *mut ArenaBook) {
    if !b.is_null() {
        unsafe {
            drop(Box::from_raw(b));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_reset(b: *mut ArenaBook) {
    if !b.is_null() {
        unsafe { (*b).reset() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_high(b: *const ArenaBook) -> i32 {
    if b.is_null() { 1 } else { unsafe { (*b).high() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_live_count(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).live_count() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_holders(b: *const ArenaBook) -> i64 {
    if b.is_null() { 0 } else { unsafe { (*b).total_refs() as i64 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_over_released(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).over_released() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_collisions(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).collisions() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_dyn_overflow(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).dyn_overflow() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_reset_dyn_overflow(b: *mut ArenaBook) {
    if !b.is_null() {
        unsafe { (*b).reset_dyn_overflow() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_is_live(b: *const ArenaBook, id: i32) -> i32 {
    if b.is_null() || id <= 0 {
        return 0;
    }
    if unsafe { (*b).is_live(id as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_refs(b: *const ArenaBook, id: i32) -> i32 {
    if b.is_null() || id <= 0 {
        return 0;
    }
    unsafe { (*b).refs_of(id as usize) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_gen(b: *const ArenaBook, id: i32) -> u32 {
    if b.is_null() || id < 0 {
        return 0;
    }
    unsafe { (*b).gen_of(id as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_content(b: *const ArenaBook, id: i32) -> u64 {
    if b.is_null() || id < 0 {
        return 0;
    }
    unsafe { (*b).content_of(id as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_lookup_content(
    b: *mut ArenaBook,
    c1: u64,
    c2: u64,
    n_verts: i32,
    n_indices: i32,
) -> i32 {
    if b.is_null() || n_verts < 0 || n_indices < 0 {
        return 0;
    }
    unsafe { (*b).lookup_content(c1, c2, n_verts as u32, n_indices as u32) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_lookup_key(b: *const ArenaBook, c1: u64) -> i32 {
    if b.is_null() {
        return 0;
    }
    unsafe { (*b).lookup_key(c1) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_add_ref(b: *mut ArenaBook, id: i32) -> i32 {
    if b.is_null() || id <= 0 {
        return 0;
    }
    if unsafe { (*b).add_ref(id as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_alloc_slot(b: *mut ArenaBook, gen_out: *mut u32) -> i32 {
    if b.is_null() {
        return 0;
    }
    let book = unsafe { &mut *b };
    let id = book.alloc_slot();
    if id != 0 && !gen_out.is_null() {
        unsafe { *gen_out = book.gen_of(id as usize) };
    }
    id as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_abort_slot(b: *mut ArenaBook, id: i32) {
    if b.is_null() || id <= 0 {
        return;
    }
    let book = unsafe { &mut *b };
    let idx = id as usize;
    if idx < book.high() && book.is_live(idx) && book.refs_of(idx) == 1 && !book.in_content[idx] && !book.in_dyn_dirty[idx] {
        book.abort_slot(idx);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_commit_content(
    b: *mut ArenaBook,
    id: i32,
    c1: u64,
    c2: u64,
    n_verts: i32,
    n_indices: i32,
) {
    if b.is_null() || id <= 0 || n_verts < 0 || n_indices < 0 {
        return;
    }
    let book = unsafe { &mut *b };
    let idx = id as usize;
    if idx < book.high() && book.is_live(idx) && !book.in_content[idx] {
        book.commit_content(idx, c1, c2, n_verts as u32, n_indices as u32);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_release(b: *mut ArenaBook, id: i32) -> u8 {
    if b.is_null() || id <= 0 {
        return RELEASE_NOT_LIVE;
    }
    unsafe { (*b).release(id as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_pending_free_len(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).pending_free_len() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_drain_frees(
    b: *mut ArenaBook,
    out: *mut u32,
    cap: i32,
) -> i32 {
    if b.is_null() || out.is_null() || cap <= 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    unsafe { (*b).drain_frees(slice) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_enqueue_dyn_dirty(b: *mut ArenaBook, id: i32) -> i32 {
    if b.is_null() || id <= 0 {
        return 0;
    }
    if unsafe { (*b).enqueue_dyn_dirty(id as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_dyn_dirty_len(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).dyn_dirty_len() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_drain_dyn_dirty(
    b: *mut ArenaBook,
    out: *mut u32,
    cap: i32,
) -> i32 {
    if b.is_null() {
        return 0;
    }
    let slice = if out.is_null() || cap <= 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(out, cap as usize) }
    };
    unsafe { (*b).drain_dyn_dirty(slice) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_parked_len(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else { unsafe { (*b).flight.parked_len() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_by_hand(b: *const ArenaBook) -> i32 {
    if b.is_null() { 0 } else if unsafe { (*b).flight.by_hand() } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_now(b: *const ArenaBook) -> i64 {
    if b.is_null() { 0 } else { unsafe { (*b).flight.now_stamp() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_set_hand(b: *mut ArenaBook, now: i64, done: i64) {
    if !b.is_null() {
        unsafe { (*b).flight.set_by_hand(now, done) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_clear_asks(b: *mut ArenaBook) {
    if !b.is_null() {
        unsafe { (*b).flight.clear_asks() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_park(
    b: *mut ArenaBook,
    stamp: i64,
    fmt: u8,
    va: u64,
    ia0: u64,
    ia1: u64,
    ia2: u64,
    out: *mut ParkOutcome,
) {
    if b.is_null() || out.is_null() {
        return;
    }
    let res = unsafe { (*b).flight.park(stamp, fmt, va, ia0, ia1, ia2) };
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_resolve_ask(
    b: *mut ArenaBook,
    ask_gen: i32,
    ran: i32,
    stamp_out: *mut i64,
) -> i32 {
    if b.is_null() {
        return 0;
    }
    let mut stamp: i64 = -1;
    let matched = unsafe { (*b).flight.resolve_ask(ask_gen, ran != 0, &mut stamp) };
    if !stamp_out.is_null() {
        unsafe { *stamp_out = stamp };
    }
    if matched { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_book_flight_reclaim(
    b: *mut ArenaBook,
    done: i64,
    out: *mut ParkedPlacement,
    cap: i32,
) -> i32 {
    if b.is_null() || out.is_null() || cap <= 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    unsafe { (*b).flight.reclaim_up_to(done, slice) as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::db::mesh_arena::RELEASE_ZERO;

    #[test]
    fn ffi_arena_book_roundtrip() {
        unsafe {
            let b = cxrs_arena_book_new();
            assert!(!b.is_null());
            let mut g: u32 = 99;
            let id = cxrs_arena_book_alloc_slot(b, &mut g);
            assert_eq!(id, 1);
            assert_eq!(g, 0);
            cxrs_arena_book_commit_content(b, id, 0x1234, 0x5678, 10, 30);
            assert_eq!(cxrs_arena_book_lookup_content(b, 0x1234, 0x5678, 10, 30), 1);
            assert_eq!(cxrs_arena_book_enqueue_dyn_dirty(b, id), 1);
            assert_eq!(cxrs_arena_book_dyn_dirty_len(b), 1);

            assert_eq!(cxrs_arena_book_release(b, id), RELEASE_ZERO);
            let mut freed = [0u32; 4];
            assert_eq!(cxrs_arena_book_drain_frees(b, freed.as_mut_ptr(), 4), 1);
            assert_eq!(freed[0], 1);
            assert_eq!(cxrs_arena_book_dyn_dirty_len(b), 0);

            cxrs_arena_book_flight_set_hand(b, 5, 4);
            let mut po = ParkOutcome { immediate: 0, need_ask: 0, _pad: [0; 2], ask_gen: 0 };
            cxrs_arena_book_flight_park(b, 5, 0, 111, 222, 0, 0, &mut po);
            assert_eq!(po.immediate, 0);
            let mut reclaimed = [ParkedPlacement {
                stamp: 0, va: 0, ia0: 0, ia1: 0, ia2: 0, fmt: 0, _pad: [0; 7],
            }; 4];
            assert_eq!(cxrs_arena_book_flight_reclaim(b, 4, reclaimed.as_mut_ptr(), 4), 0);
            assert_eq!(cxrs_arena_book_flight_reclaim(b, 5, reclaimed.as_mut_ptr(), 4), 1);
            assert_eq!(reclaimed[0].va, 111);

            cxrs_arena_book_free(b);
        }
    }
}
