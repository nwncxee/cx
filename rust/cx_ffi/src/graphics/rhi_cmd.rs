use alloc::boxed::Box;
use cx_core::graphics::rhi::cmd::{
    check_multi_draw, check_push_constants, reader_step, CommandArena, PendingSpan, ReservePlan,
};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cmd_arena_new(initial_bytes: usize) -> *mut CommandArena {
    Box::into_raw(Box::new(CommandArena::new(initial_bytes)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_free(a: *mut CommandArena) {
    if !a.is_null() {
        unsafe {
            drop(Box::from_raw(a));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_reserve(
    a: *mut CommandArena,
    bytes: usize,
    out_plan: *mut ReservePlan,
) -> u8 {
    let fail = ReservePlan {
        ok: 0,
        grew: 0,
        _pad0: 0,
        _pad1: 0,
        write_off: 0,
        new_cap: 0,
        new_len: 0,
    };
    if a.is_null() {
        if !out_plan.is_null() {
            unsafe { *out_plan = fail; }
        }
        return 0;
    }
    let plan = unsafe { (*a).reserve(bytes) };
    if !out_plan.is_null() {
        unsafe { *out_plan = plan; }
    }
    plan.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_take_pending(
    a: *mut CommandArena,
    out_span: *mut PendingSpan,
) {
    let span = if a.is_null() {
        PendingSpan { start: 0, len: 0 }
    } else {
        unsafe { (*a).take_pending() }
    };
    if !out_span.is_null() {
        unsafe { *out_span = span; }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_reset(a: *mut CommandArena) {
    if !a.is_null() {
        unsafe { (*a).reset(); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_set_faulted(a: *mut CommandArena, v: u8) {
    if !a.is_null() {
        unsafe { (*a).set_faulted(v != 0); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_len(a: *const CommandArena) -> i32 {
    if a.is_null() { 0 } else { unsafe { (*a).len as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_cap(a: *const CommandArena) -> i32 {
    if a.is_null() { 0 } else { unsafe { (*a).cap as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_growths(a: *const CommandArena) -> i32 {
    if a.is_null() { 0 } else { unsafe { (*a).growths as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_arena_faulted(a: *const CommandArena) -> u8 {
    if a.is_null() { 0 } else { u8::from(unsafe { (*a).faulted }) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cmd_check_push_constants(offset: i32, len: i32, max_bytes: i32) -> u8 {
    u8::from(check_push_constants(offset, len, max_bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cmd_check_multi_draw(n0: i32, n1: i32, n2: i32) -> u8 {
    u8::from(check_multi_draw(n0, n1, n2))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cmd_reader_step(at: usize, bytes: usize, total: usize) -> i64 {
    match reader_step(at, bytes, total) {
        Some(next) => next as i64,
        None => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_cmd_arena_roundtrip_and_null_guards() {
        unsafe {
            assert_eq!(cxrs_cmd_arena_reserve(core::ptr::null_mut(), 8, core::ptr::null_mut()), 0);
            let a = cxrs_cmd_arena_new(64);
            assert_eq!(cxrs_cmd_arena_cap(a), 64);
            let mut plan = ReservePlan { ok: 0, grew: 0, _pad0: 0, _pad1: 0, write_off: 0, new_cap: 0, new_len: 0 };
            assert_eq!(cxrs_cmd_arena_reserve(a, 12, &mut plan), 1);
            assert_eq!(plan.write_off, 0);
            assert_eq!(plan.new_len, 16);
            assert_eq!(plan.grew, 0);
            let mut span = PendingSpan { start: -1, len: -1 };
            cxrs_cmd_arena_take_pending(a, &mut span);
            assert_eq!(span.start, 0);
            assert_eq!(span.len, 16);
            cxrs_cmd_arena_reset(a);
            assert_eq!(cxrs_cmd_arena_len(a), 0);
            cxrs_cmd_arena_free(a);
            assert_eq!(cxrs_cmd_check_push_constants(0, 128, 128), 1);
            assert_eq!(cxrs_cmd_check_multi_draw(2, 2, 2), 1);
            assert_eq!(cxrs_cmd_reader_step(0, 4, 8), 8);
        }
    }
}
