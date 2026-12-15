//! Thin C-ABI exports for `cx_host::runtime::tracy` (nwmain's embedded Tracy 0.10 C API).

use cx_host::runtime::tracy;

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tracy_connected() -> u8 {
    u8::from(tracy::is_connected())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tracy_plot(name_z: *const u8, value: f64) {
    // SAFETY: Caller passes a persistent NUL-terminated plot series name.
    unsafe { tracy::plot(name_z, value) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tracy_zone_begin(name: *const u8, len: usize) -> u64 {
    if name.is_null() || len == 0 {
        return 0;
    }
    // SAFETY: Caller passes a valid slice `(name, len)`.
    let slice = unsafe { core::slice::from_raw_parts(name, len) };
    tracy::zone_begin(slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tracy_zone_end(ctx: u64) {
    tracy::zone_end(ctx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tracy_gpu_new_context(
    ctx_id: u8,
    gpu_time: i64,
    period_ns: f32,
    name: *const u8,
    len: usize,
) {
    let slice = if name.is_null() || len == 0 {
        &[][..]
    } else {
        // SAFETY: Caller passes a valid slice `(name, len)`.
        unsafe { core::slice::from_raw_parts(name, len) }
    };
    tracy::gpu_new_context(ctx_id, gpu_time, period_ns, slice);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tracy_gpu_zone_begin(
    ctx_id: u8,
    query_id: u16,
    name: *const u8,
    len: usize,
) {
    if name.is_null() || len == 0 {
        return;
    }
    // SAFETY: Caller passes a valid slice `(name, len)`.
    let slice = unsafe { core::slice::from_raw_parts(name, len) };
    tracy::gpu_zone_begin(ctx_id, query_id, slice);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tracy_gpu_zone_end(ctx_id: u8, query_id: u16) {
    tracy::gpu_zone_end(ctx_id, query_id);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tracy_gpu_time(ctx_id: u8, query_id: u16, gpu_time: i64) {
    tracy::gpu_time(ctx_id, query_id, gpu_time);
}
