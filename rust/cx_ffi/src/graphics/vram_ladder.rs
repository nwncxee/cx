use alloc::boxed::Box;
use cx_core::graphics::vram_ladder::{AreaOutcome, PeriodOutcome, ResetOutcome, VramLadderState};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vram_ladder_new(cube_size: i32, dyn_size: i32) -> *mut VramLadderState {
    Box::into_raw(Box::new(VramLadderState::new(cube_size, dyn_size)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_free(s: *mut VramLadderState) {
    if !s.is_null() {
        unsafe { drop(Box::from_raw(s)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_reset(
    s: *mut VramLadderState,
    cube_size: i32,
    dyn_size: i32,
    out: *mut ResetOutcome,
) {
    let res = if s.is_null() {
        ResetOutcome::default()
    } else {
        unsafe { (*s).reset(cube_size, dyn_size) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_period(
    s: *mut VramLadderState,
    use_mib: i64,
    budget_mib: i64,
    out: *mut PeriodOutcome,
) -> u8 {
    let res = if s.is_null() {
        PeriodOutcome::default()
    } else {
        unsafe { (*s).period(use_mib, budget_mib) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.rung
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_area_changed(
    s: *mut VramLadderState,
    use_mib: i64,
    budget_mib: i64,
    pool_mib: i64,
    out: *mut AreaOutcome,
) {
    let res = if s.is_null() {
        AreaOutcome::default()
    } else {
        unsafe { (*s).area_changed(use_mib, budget_mib, pool_mib) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_get(
    s: *const VramLadderState,
    given: *mut u8,
    lowered: *mut u8,
    half: *mut u8,
    pages: *mut i32,
    eased: *mut i32,
    cube_size: *mut i32,
    dyn_size: *mut i32,
) {
    if s.is_null() {
        return;
    }
    let st = unsafe { &*s };
    if !given.is_null() { unsafe { *given = st.given; } }
    if !lowered.is_null() { unsafe { *lowered = u8::from(st.lowered); } }
    if !half.is_null() { unsafe { *half = u8::from(st.half); } }
    if !pages.is_null() { unsafe { *pages = st.pages; } }
    if !eased.is_null() { unsafe { *eased = st.eased; } }
    if !cube_size.is_null() { unsafe { *cube_size = st.cube_size; } }
    if !dyn_size.is_null() { unsafe { *dyn_size = st.dyn_size; } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_draws(s: *const VramLadderState, named: i32) -> i32 {
    if s.is_null() { named } else { unsafe { (*s).draws(named) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vram_ladder_cap_pages(s: *const VramLadderState, full_pages: i32) -> i32 {
    if s.is_null() { full_pages } else { unsafe { (*s).cap_pool_pages(full_pages) } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_vram_ladder_roundtrip() {
        unsafe {
            let s = cxrs_vram_ladder_new(1024, 512);
            let mut po = PeriodOutcome::default();
            assert_eq!(cxrs_vram_ladder_period(s, 7360, 8000, &mut po), 1);
            assert_eq!(po.evict_idle, 1);
            assert_eq!(cxrs_vram_ladder_draws(s, 1024), 1024);
            cxrs_vram_ladder_free(s);
        }
    }
}
