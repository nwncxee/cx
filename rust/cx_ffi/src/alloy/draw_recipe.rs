use alloc::boxed::Box;
use cx_core::alloy::db::draw_recipe::{RecipeSlots, RETIRE_IGNORED, RETIRE_NOT_HELD};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_recipe_slots_new() -> *mut RecipeSlots {
    Box::into_raw(Box::new(RecipeSlots::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_free(s: *mut RecipeSlots) {
    if !s.is_null() {
        unsafe {
            drop(Box::from_raw(s));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_high(s: *const RecipeSlots) -> i32 {
    if s.is_null() {
        return 0;
    }
    unsafe { (*s).high() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_count(s: *const RecipeSlots) -> i32 {
    if s.is_null() {
        return 0;
    }
    unsafe { (*s).count() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_cap(s: *const RecipeSlots) -> i32 {
    if s.is_null() {
        return 0;
    }
    unsafe { (*s).cap() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_set_cap(s: *mut RecipeSlots, cap: i32) {
    if s.is_null() {
        return;
    }
    let c = if cap <= 0 { 0 } else { cap as usize };
    unsafe { (*s).set_cap_override(c) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_is_held(s: *const RecipeSlots, r: i32) -> i32 {
    if s.is_null() || r < 0 {
        return 0;
    }
    if unsafe { (*s).is_held(r as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_is_orphan(s: *const RecipeSlots, r: i32) -> i32 {
    if s.is_null() || r < 0 {
        return 0;
    }
    if unsafe { (*s).is_orphan(r as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_gen(s: *const RecipeSlots, r: i32) -> u32 {
    if s.is_null() || r < 0 {
        return 0;
    }
    unsafe { (*s).gen_of(r as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_users(s: *const RecipeSlots, r: i32) -> i32 {
    if s.is_null() || r < 0 {
        return 0;
    }
    unsafe { (*s).users_of(r as usize) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_spilled(s: *const RecipeSlots) -> i32 {
    if s.is_null() { 0 } else { unsafe { (*s).spilled() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_retired_total(s: *const RecipeSlots) -> i32 {
    if s.is_null() { 0 } else { unsafe { (*s).retired_total() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_retired_in_use(s: *const RecipeSlots) -> i32 {
    if s.is_null() { 0 } else { unsafe { (*s).retired_in_use() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_double_retire(s: *const RecipeSlots) -> i32 {
    if s.is_null() { 0 } else { unsafe { (*s).double_retire() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_reset_counts(s: *mut RecipeSlots) {
    if !s.is_null() {
        unsafe { (*s).reset_session_counts() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_take(s: *mut RecipeSlots) -> i32 {
    if s.is_null() {
        return -1;
    }
    unsafe { (*s).take() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_assign(
    s: *mut RecipeSlots,
    old_r: i32,
    new_r: i32,
) -> i32 {
    if s.is_null() {
        return -1;
    }
    unsafe { (*s).assign_delta(old_r, new_r) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_request_retire(s: *mut RecipeSlots, r: i32) -> u8 {
    if s.is_null() || r < 0 {
        return RETIRE_NOT_HELD;
    }
    unsafe { (*s).request_retire(r as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_retire_dynamic(
    s: *mut RecipeSlots,
    r: i32,
    expected_gen: u32,
) -> u8 {
    if s.is_null() || r < 0 {
        return RETIRE_IGNORED;
    }
    unsafe { (*s).retire_dynamic(r as usize, expected_gen) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_pump_quarantine(s: *mut RecipeSlots) {
    if !s.is_null() {
        unsafe { (*s).pump_quarantine() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_range_wait_len(s: *const RecipeSlots) -> i32 {
    if s.is_null() {
        return 0;
    }
    unsafe { (*s).range_wait_len() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_enqueue_range_wait(
    s: *mut RecipeSlots,
    r: i32,
) -> i32 {
    if s.is_null() || r < 0 {
        return 0;
    }
    if unsafe { (*s).enqueue_range_wait(r as usize) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipe_slots_drain_range_wait(
    s: *mut RecipeSlots,
    out: *mut u32,
    cap: i32,
) -> i32 {
    if s.is_null() {
        return 0;
    }
    let slice = if out.is_null() || cap <= 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(out, cap as usize) }
    };
    unsafe { (*s).drain_range_wait(slice) as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::db::draw_recipe::{RETIRE_NOW, RETIRE_ORPHANED};

    #[test]
    fn ffi_recipe_slots_roundtrip() {
        unsafe {
            let s = cxrs_recipe_slots_new();
            assert!(!s.is_null());
            let r0 = cxrs_recipe_slots_take(s);
            assert_eq!(r0, 0);
            assert_eq!(cxrs_recipe_slots_gen(s, 0), 1);
            assert_eq!(cxrs_recipe_slots_is_held(s, 0), 1);

            assert_eq!(cxrs_recipe_slots_assign(s, -1, 0), -1);
            assert_eq!(cxrs_recipe_slots_request_retire(s, 0), RETIRE_ORPHANED);
            assert_eq!(cxrs_recipe_slots_is_orphan(s, 0), 1);
            assert_eq!(cxrs_recipe_slots_assign(s, 0, -1), 0);
            assert_eq!(cxrs_recipe_slots_is_held(s, 0), 0);

            cxrs_recipe_slots_pump_quarantine(s);
            assert_eq!(cxrs_recipe_slots_take(s), 1);
            cxrs_recipe_slots_pump_quarantine(s);
            assert_eq!(cxrs_recipe_slots_take(s), 0);
            assert_eq!(cxrs_recipe_slots_gen(s, 0), 2);

            assert_eq!(cxrs_recipe_slots_enqueue_range_wait(s, 0), 1);
            let mut buf = [0u32; 4];
            assert_eq!(cxrs_recipe_slots_drain_range_wait(s, buf.as_mut_ptr(), 4), 1);
            assert_eq!(buf[0], 0);
            assert_eq!(cxrs_recipe_slots_retire_dynamic(s, 0, 2), RETIRE_NOW);

            cxrs_recipe_slots_free(s);
        }
    }
}
