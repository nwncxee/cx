use alloc::boxed::Box;
use cx_core::content_pool::{CONTENT_LANES, ContentPool, MAX_ROWS, span_of};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_content_span_of(lanes: i32) -> i32 {
    if lanes <= 0 {
        return 0;
    }
    let clamped = (lanes as u32).min(CONTENT_LANES);
    span_of(clamped) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_content_pool_new() -> *mut ContentPool {
    Box::into_raw(Box::new(ContentPool::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_free(pool: *mut ContentPool) {
    if !pool.is_null() {
        unsafe {
            drop(Box::from_raw(pool));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_take_span(
    pool: *mut ContentPool,
    row: i32,
    len: i32,
    at_out: *mut u32,
) -> i32 {
    if pool.is_null() || row < 0 || (row as usize) >= MAX_ROWS || len < 0 || len > 1032 {
        return 0;
    }
    let p = unsafe { &mut *pool };
    match p.take_span(row as usize, len as u32) {
        Some(at) => {
            if !at_out.is_null() {
                unsafe {
                    *at_out = at;
                }
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_release_span(pool: *mut ContentPool, row: i32) {
    if pool.is_null() || row < 0 || (row as usize) >= MAX_ROWS {
        return;
    }
    let p = unsafe { &mut *pool };
    p.release_span(row as usize);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_top(pool: *const ContentPool) -> i32 {
    if pool.is_null() {
        return 0;
    }
    unsafe { (*pool).pool_top() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_free_count(pool: *const ContentPool) -> i32 {
    if pool.is_null() {
        return 0;
    }
    unsafe { (*pool).free_count() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_row_len(pool: *const ContentPool, row: i32) -> i32 {
    if pool.is_null() || row < 0 || (row as usize) >= MAX_ROWS {
        return 0;
    }
    unsafe { (*pool).row_len(row as usize) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_pool_freeze_limit(pool: *mut ContentPool) {
    if !pool.is_null() {
        unsafe {
            (*pool).freeze_limit_at_top();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_content_pool_lifecycle_and_null_safe() {
        assert_eq!(cxrs_content_span_of(0), 0);
        assert_eq!(cxrs_content_span_of(129), 131);
        assert_eq!(cxrs_content_span_of(1024), 1032);
        unsafe {
            cxrs_content_pool_free(core::ptr::null_mut());
            assert_eq!(cxrs_content_pool_top(core::ptr::null()), 0);
            let p = cxrs_content_pool_new();
            assert!(!p.is_null());
            let mut at: u32 = 99;
            assert_eq!(cxrs_content_pool_take_span(p, 0, 82, &mut at), 1);
            assert_eq!(at, 0);
            assert_eq!(cxrs_content_pool_top(p), 82);
            assert_eq!(cxrs_content_pool_row_len(p, 0), 82);
            assert_eq!(cxrs_content_pool_take_span(p, (MAX_ROWS - 1) as i32, 16, &mut at), 1);
            assert_eq!(at, 82);
            assert_eq!(cxrs_content_pool_take_span(p, MAX_ROWS as i32, 16, &mut at), 0);
            cxrs_content_pool_release_span(p, (MAX_ROWS - 1) as i32);
            cxrs_content_pool_freeze_limit(p);
            assert_eq!(cxrs_content_pool_take_span(p, 1, 4, &mut at), 0);
            cxrs_content_pool_release_span(p, 0);
            assert_eq!(cxrs_content_pool_top(p), 0);
            assert_eq!(cxrs_content_pool_free_count(p), 0);
            cxrs_content_pool_free(p);
        }
    }
}
