use alloc::boxed::Box;
use cx_core::alloy::db::db_table::{DbTable, INDEX_MASK, MAX_CAPACITY};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_db_table_new(cap: i32) -> *mut DbTable {
    let c = if cap <= 0 {
        1
    } else if (cap as usize) > MAX_CAPACITY {
        MAX_CAPACITY
    } else {
        cap as usize
    };
    Box::into_raw(Box::new(DbTable::new(c)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_free(t: *mut DbTable) {
    if !t.is_null() {
        unsafe {
            drop(Box::from_raw(t));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_cap(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).cap as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_high(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).high as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_live(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).live as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_range_held(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).range_held as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_gen_at(t: *const DbTable, i: i32) -> u32 {
    if t.is_null() || i < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let idx = i as usize;
    if idx >= tbl.cap {
        0
    } else {
        tbl.slot_gen[idx]
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_alloc(t: *mut DbTable, gen_out: *mut u32) -> u32 {
    if t.is_null() {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    let id = tbl.alloc();
    if id != 0 && !gen_out.is_null() {
        let idx = (id & INDEX_MASK) as usize;
        unsafe {
            *gen_out = tbl.slot_gen[idx];
        }
    }
    id
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_free_id(
    t: *mut DbTable,
    id: u32,
    gen_out: *mut u32,
) -> i32 {
    if t.is_null() {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    if !tbl.valid(id) {
        return 0;
    }
    let idx = (id & INDEX_MASK) as usize;
    tbl.free(id);
    if !gen_out.is_null() {
        unsafe {
            *gen_out = tbl.slot_gen[idx];
        }
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_alloc_range(
    t: *mut DbTable,
    count: i32,
    first_out: *mut i32,
    gens_out: *mut u32,
) -> i32 {
    if t.is_null() || count <= 0 {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    let cnt = count as usize;
    match tbl.alloc_range(cnt) {
        Some(first) => {
            if !first_out.is_null() {
                unsafe {
                    *first_out = first as i32;
                }
            }
            if !gens_out.is_null() {
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        tbl.slot_gen.as_ptr().add(first),
                        gens_out,
                        cnt,
                    );
                }
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_free_range(
    t: *mut DbTable,
    first: i32,
    gens_out: *mut u32,
    gens_cap: i32,
) -> i32 {
    if t.is_null() || first <= 0 {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    let f = first as usize;
    if f >= tbl.high || !tbl.range_in_use[f] {
        return 0;
    }
    let chunk_cap = tbl.range_cap[f] as usize;
    tbl.free_range(f);
    if !gens_out.is_null() && gens_cap >= chunk_cap as i32 {
        unsafe {
            core::ptr::copy_nonoverlapping(
                tbl.slot_gen.as_ptr().add(f),
                gens_out,
                chunk_cap,
            );
        }
    }
    chunk_cap as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_trim_ranges(t: *mut DbTable) {
    if !t.is_null() {
        unsafe {
            (*t).trim_ranges();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_mark(t: *mut DbTable, i: i32, d: u32) {
    if t.is_null() || i < 0 {
        return;
    }
    let tbl = unsafe { &mut *t };
    let idx = i as usize;
    if idx >= tbl.cap {
        return;
    }
    if d != 0 {
        tbl.mark(idx, d);
    } else {
        tbl.mark_clock = tbl.mark_clock.wrapping_add(1);
        tbl.mark_at[idx] = tbl.mark_clock;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_mark_clock(t: *const DbTable) -> i64 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).mark_clock }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_mark_at(t: *const DbTable, i: i32) -> i64 {
    if t.is_null() || i < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let idx = i as usize;
    if idx >= tbl.cap { 0 } else { tbl.mark_at[idx] }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_dirty_at(t: *const DbTable, i: i32) -> u32 {
    if t.is_null() || i < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let idx = i as usize;
    if idx >= tbl.cap { 0 } else { tbl.dirty[idx] }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_dirty_count(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).dirty_n as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_dirty_index(t: *const DbTable, k: i32) -> i32 {
    if t.is_null() || k < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let idx = k as usize;
    if idx >= tbl.dirty_n {
        0
    } else {
        tbl.dirty_list[idx] as i32
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_dirty_takes(t: *const DbTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).takes }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_db_table_take_dirty(t: *mut DbTable) {
    if !t.is_null() {
        unsafe {
            (*t).take_dirty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_db_table_lifecycle_and_null_safe() {
        unsafe {
            assert_eq!(cxrs_db_table_cap(core::ptr::null()), 0);
            assert_eq!(cxrs_db_table_alloc(core::ptr::null_mut(), core::ptr::null_mut()), 0);

            let t = cxrs_db_table_new(64);
            let mut g = 0u32;
            let id = cxrs_db_table_alloc(t, &mut g);
            assert_ne!(id, 0);
            assert_eq!(cxrs_db_table_live(t), 1);
            assert_eq!(cxrs_db_table_gen_at(t, (id & INDEX_MASK) as i32), g);

            let mut first = 0i32;
            let mut gens = [0u32; 4];
            assert_eq!(cxrs_db_table_alloc_range(t, 3, &mut first, gens.as_mut_ptr()), 1);
            assert_eq!(first, 2);
            assert_eq!(cxrs_db_table_range_held(t), 4);
            assert_eq!(cxrs_db_table_dirty_count(t), 4);
            cxrs_db_table_take_dirty(t);
            assert_eq!(cxrs_db_table_dirty_count(t), 0);
            assert_eq!(cxrs_db_table_dirty_takes(t), 1);

            let mut free_gens = [0u32; 4];
            assert_eq!(cxrs_db_table_free_range(t, first, free_gens.as_mut_ptr(), 4), 4);
            assert_eq!(cxrs_db_table_range_held(t), 0);
            assert_eq!(cxrs_db_table_free_id(t, id, &mut g), 1);
            assert_eq!(cxrs_db_table_free_id(t, id, &mut g), 0);
            cxrs_db_table_trim_ranges(t);
            cxrs_db_table_free(t);
        }
    }
}
