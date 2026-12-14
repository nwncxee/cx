use alloc::boxed::Box;
use cx_core::anim::runs::{
    AttachGuard, DirtyCursor, InsertOutcome, RemoveOutcome, RunBlockPool, ENTER_OOB,
};

// ---- RunBlockPool ----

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
pub unsafe extern "C" fn cxrs_anim_pool_take_block(p: *mut RunBlockPool, obj: i32) -> i32 {
    if p.is_null() || obj < 0 {
        return -1;
    }
    unsafe { (*p).take_block(obj as usize) }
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

// ---- AttachGuard ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_attach_guard_new(max_objects: i32, max_depth: i32) -> *mut AttachGuard {
    let mo = if max_objects <= 0 { 1 } else { max_objects as usize };
    let md = if max_depth <= 0 { 1 } else { max_depth as usize };
    Box::into_raw(Box::new(AttachGuard::new(mo, md)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_attach_guard_free(g: *mut AttachGuard) {
    if !g.is_null() {
        unsafe { drop(Box::from_raw(g)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_attach_guard_enter(g: *mut AttachGuard, obj: i32) -> u8 {
    if g.is_null() || obj < 0 {
        return ENTER_OOB;
    }
    unsafe { (*g).enter(obj as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_attach_guard_leave(g: *mut AttachGuard, obj: i32) {
    if !g.is_null() && obj >= 0 {
        unsafe { (*g).leave(obj as usize); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_attach_guard_in_snap(g: *const AttachGuard, obj: i32) -> u8 {
    if g.is_null() || obj < 0 {
        return 0;
    }
    if unsafe { (*g).is_in_snap(obj as usize) } { 1 } else { 0 }
}

// ---- DirtyCursor ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dirty_cursor_new(max_objects: i32) -> *mut DirtyCursor {
    let mo = if max_objects <= 0 { 1 } else { max_objects as usize };
    Box::into_raw(Box::new(DirtyCursor::new(mo)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_free(c: *mut DirtyCursor) {
    if !c.is_null() {
        unsafe { drop(Box::from_raw(c)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_begin_obj(c: *mut DirtyCursor, takes: i32) -> i32 {
    if c.is_null() { return 0; }
    unsafe { (*c).begin_obj_walk(takes) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_set_obj(c: *mut DirtyCursor, up_to: i32) {
    if !c.is_null() {
        unsafe { (*c).set_obj_up_to(up_to); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_begin_part(c: *mut DirtyCursor, takes: i32) -> i32 {
    if c.is_null() { return 0; }
    unsafe { (*c).begin_part_walk(takes) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_set_part(c: *mut DirtyCursor, up_to: i32) {
    if !c.is_null() {
        unsafe { (*c).set_part_up_to(up_to); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_part_is_newer(
    c: *const DirtyCursor,
    obj: i32,
    mark_at: i64,
) -> u8 {
    if c.is_null() || obj < 0 {
        return 0;
    }
    if unsafe { (*c).part_is_newer(obj as usize, mark_at) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dirty_cursor_set_part_clock(
    c: *mut DirtyCursor,
    obj: i32,
    clock: i64,
) {
    if !c.is_null() && obj >= 0 {
        unsafe { (*c).set_part_clock(obj as usize, clock); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::anim::runs::{ENTER_CYCLE, ENTER_OK};

    #[test]
    fn miri_anim_pool_guard_and_cursor() {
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

            let g = cxrs_attach_guard_new(8, 4);
            assert_eq!(cxrs_attach_guard_enter(g, 2), ENTER_OK);
            assert_eq!(cxrs_attach_guard_in_snap(g, 2), 1);
            assert_eq!(cxrs_attach_guard_enter(g, 2), ENTER_CYCLE);
            cxrs_attach_guard_leave(g, 2);
            assert_eq!(cxrs_attach_guard_in_snap(g, 2), 0);
            cxrs_attach_guard_free(g);

            let c = cxrs_dirty_cursor_new(8);
            assert_eq!(cxrs_dirty_cursor_begin_obj(c, 0), 0);
            cxrs_dirty_cursor_set_obj(c, 5);
            assert_eq!(cxrs_dirty_cursor_begin_obj(c, 0), 5);
            assert_eq!(cxrs_dirty_cursor_begin_obj(c, 1), 0);
            assert_eq!(cxrs_dirty_cursor_part_is_newer(c, 1, 0), 1);
            cxrs_dirty_cursor_set_part_clock(c, 1, 10);
            assert_eq!(cxrs_dirty_cursor_part_is_newer(c, 1, 10), 0);
            cxrs_dirty_cursor_free(c);
        }
    }
}
