//! C ABI of `cx_host`'s `load_builds`, C# side `managed/Alloy/Core/LoadProgress.cs`.

use cx_host::services::alloy::load_builds;

/// One draw or pass sits this frame out for a build.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_build_waits() {
    load_builds::waits();
}

/// How many sit this frame out so far.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_builds_so_far() -> i32 {
    load_builds::so_far()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_frame_ends() {
    load_builds::frame_ends();
}

/// How many sat the last frame out.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_builds() -> i32 {
    load_builds::count()
}
