//! Thin C-ABI exports for `cx_host::runtime::tracy` (nwmain's embedded Tracy 0.10 C API).

use cx_host::runtime::tracy;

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
