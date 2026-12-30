use alloc::boxed::Box;
use cx_core::anim::runs::{InsertOutcome, RemoveOutcome, RunBlockPool};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pool_new(
    max_objects: i32,
    max_blocks: i32,
    max_runs: i32,
) -> *mut RunBlockPool {
    let mo = if max_objects <= 0 { 1 } else { max_objects as usize };
    let mb = if max_blocks <= 0 { 1 } else { max_blocks as usize };
    let mr = if max_runs <= 0 { 1 } else if max_runs > 255 { 255 } else { max_runs as u8 };
    Box::into_raw(Box::new(RunBlockPool::new(mo, mb, mr)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_free(p: *mut RunBlockPool) {
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_block_of(p: *const RunBlockPool, obj: i32) -> i32 {
    if p.is_null() || obj < 0 {
        return -1;
    }
    unsafe { (*p).block_of(obj as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_run_count(p: *const RunBlockPool, obj: i32) -> u8 {
    if p.is_null() || obj < 0 {
        return 0;
    }
    unsafe { (*p).run_count(obj as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_give_block(p: *mut RunBlockPool, obj: i32) -> i32 {
    if p.is_null() || obj < 0 {
        return -1;
    }
    unsafe { (*p).give_block(obj as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_insert(
    p: *mut RunBlockPool,
    obj: i32,
    k: i32,
    out: *mut InsertOutcome,
) -> u8 {
    let res = if p.is_null() || obj < 0 || k < 0 {
        InsertOutcome {
            ok: 0,
            overflowed: 0,
            insert_at: 0,
            old_n: 0,
            new_n: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            block: -1,
        }
    } else {
        unsafe { (*p).insert(obj as usize, k as usize) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pool_remove(
    p: *mut RunBlockPool,
    obj: i32,
    k: i32,
    out: *mut RemoveOutcome,
) -> u8 {
    let res = if p.is_null() || obj < 0 || k < 0 {
        RemoveOutcome {
            ok: 0,
            old_n: 0,
            new_n: 0,
            _pad: 0,
            block: -1,
            freed_block: -1,
        }
    } else {
        unsafe { (*p).remove(obj as usize, k as usize) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miri_anim_pool() {
        unsafe {
            let p = cxrs_anim_pool_new(8, 4, 8);
            let mut ins = InsertOutcome {
                ok: 0, overflowed: 0, insert_at: 0, old_n: 0, new_n: 0,
                _pad0: 0, _pad1: 0, _pad2: 0, block: -1,
            };
            assert_eq!(cxrs_anim_pool_insert(p, 1, 0, &mut ins), 1);
            assert_eq!(ins.block, 0);
            assert_eq!(cxrs_anim_pool_block_of(p, 1), 0);
            assert_eq!(cxrs_anim_pool_run_count(p, 1), 1);

            let mut rem = RemoveOutcome {
                ok: 0, old_n: 0, new_n: 0, _pad: 0, block: -1, freed_block: -1,
            };
            assert_eq!(cxrs_anim_pool_remove(p, 1, 0, &mut rem), 1);
            assert_eq!(rem.freed_block, 0);
            assert_eq!(cxrs_anim_pool_block_of(p, 1), -1);
            cxrs_anim_pool_free(p);
        }
    }
}
