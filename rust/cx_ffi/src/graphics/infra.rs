//! Phase 16 Slice 1 (`graphics_infra_p16`) C ABI exports and Miri alignment-guard tests:
//! - `FramePumpRustService` (`cxrs_p16_fp_*`)
//! - `CacheFile` wire framing, content hash, scratch sizing, and damage throttle (`cxrs_p16_cf_*`)
//! - `ShaderCache` stale-age and superseded pipeline policy (`cxrs_p16_sc_*`)
//! - `SdlWindow` native window tracker and WM handle extraction (`cxrs_p16_sdl_*`)

use core::mem::size_of;

use cx_core::graphics::infra::{
    CACHE_HEADER_BYTES, SDL_WM_ERR_REFUSED, SdlWmResult, check_file, check_header, content_hash,
    encode_header, is_ours, is_stale_age, is_superseded_pipeline, scratch_capacity, sdl_wm_extract,
    should_report_damage, verdict_to_u8,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::graphics::frame_pump::{
    DeferredWorkCb, FramePumpRustService, available, debug, on_frame, presents, run_deferred,
    sdl_window, set_available, set_debug, set_deferred_cb, set_work_ran_for_selfcheck, work_due,
};

use crate::bytes_from_raw;
use crate::host::services::init_rust_service;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ===========================================================================
// 1. FramePump (`cxrs_p16_fp_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_fp_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    deferred_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_deferred_cb(unsafe { opt_fn::<DeferredWorkCb>(deferred_cb) });
    let mut svc = FramePumpRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_available() -> u8 {
    u8::from(available())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_set_available(v: u8) {
    set_available(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_presents() -> i32 {
    presents()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_work_due() -> u8 {
    u8::from(work_due())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_on_frame() {
    on_frame();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_run_deferred() -> u8 {
    u8::from(run_deferred())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_fp_set_deferred_cb(cb: usize) {
    set_deferred_cb(unsafe { opt_fn::<DeferredWorkCb>(cb) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_set_work_ran(ran: u8) {
    set_work_ran_for_selfcheck(ran != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_set_debug(v: u8) {
    set_debug(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_fp_debug() -> u8 {
    u8::from(debug())
}

// ===========================================================================
// 2. CacheFile (`cxrs_p16_cf_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_cf_content_hash(ptr: *const u8, len: usize) -> u64 {
    content_hash(unsafe { bytes_from_raw(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_cf_is_ours(ptr: *const u8, len: usize) -> u8 {
    u8::from(is_ours(unsafe { bytes_from_raw(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_cf_check_header(
    head_ptr: *const u8,
    head_len: usize,
    file_len: u64,
) -> u8 {
    verdict_to_u8(check_header(unsafe { bytes_from_raw(head_ptr, head_len) }, file_len))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_cf_check_file(ptr: *const u8, len: usize) -> u8 {
    verdict_to_u8(check_file(unsafe { bytes_from_raw(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_cf_encode_header(
    payload_len: u64,
    hash: u64,
    out_head: *mut u8,
    out_cap: usize,
) -> u8 {
    if out_head.is_null() || out_cap < CACHE_HEADER_BYTES {
        return 0;
    }
    let hdr = encode_header(payload_len, hash);
    unsafe { core::ptr::copy_nonoverlapping(hdr.as_ptr(), out_head, CACHE_HEADER_BYTES) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_cf_scratch_cap(need: usize) -> usize {
    scratch_capacity(need)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_cf_should_report_damage(
    damaged_count: usize,
    now_ticks: i64,
    last_damage_ticks: i64,
    quiet_ticks: i64,
) -> u8 {
    u8::from(should_report_damage(
        damaged_count,
        now_ticks,
        last_damage_ticks,
        quiet_ticks,
    ))
}

// ===========================================================================
// 3. ShaderCache (`cxrs_p16_sc_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_sc_is_superseded(
    leaf_ptr: *const u8,
    leaf_len: usize,
    mine_ptr: *const u8,
    mine_len: usize,
    age_secs: i64,
) -> u8 {
    u8::from(is_superseded_pipeline(
        unsafe { bytes_from_raw(leaf_ptr, leaf_len) },
        unsafe { bytes_from_raw(mine_ptr, mine_len) },
        age_secs,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_sc_is_stale_age(age_secs: i64, limit_secs: i64) -> u8 {
    u8::from(is_stale_age(age_secs, limit_secs))
}

// ===========================================================================
// 4. SdlWindow (`cxrs_p16_sdl_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_sdl_note_window(window: usize) {
    sdl_window::note_window(window);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_sdl_native_handles(out: *mut SdlWmResult) -> u8 {
    if !mut_ptr_ok(out) {
        return SDL_WM_ERR_REFUSED;
    }
    let res = sdl_window::native_handles();
    unsafe { *out = res };
    res.err
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_sdl_extract_wm(
    is_windows: u8,
    subsystem: i32,
    h0: usize,
    h1: usize,
    out: *mut SdlWmResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return SDL_WM_ERR_REFUSED;
    }
    let res = sdl_wm_extract(is_windows != 0, subsystem, h0, h1);
    unsafe { *out = res };
    res.err
}

// ===========================================================================
// Unit & Miri Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;
    use core::sync::atomic::{AtomicI32, Ordering};

    use cx_core::graphics::infra::{
        CacheVerdict, SDL_SYSWM_WINDOWS, SDL_SYSWM_X11, SDL_WM_ERR_NO_WINDOW,
        SDL_WM_ERR_NULL_HANDLE, SDL_WM_ERR_WRONG_SUBSYSTEM, SDL_WM_OK, SHADER_STALE_SECS,
    };

    use crate::test_util::MisalignedBuf;

    static CB_HITS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn test_cb() {
        CB_HITS.fetch_add(1, Ordering::AcqRel);
    }

    #[test]
    fn ffi_graphics_infra_end_to_end_and_null_safe() {
        unsafe {
            // FramePump init null guard + state machine round-trip.
            assert_eq!(cxrs_p16_fp_init(ptr::null_mut(), ptr::null_mut(), 0), 0);
            CB_HITS.store(0, Ordering::Release);
            cxrs_p16_fp_set_debug(1);
            assert_eq!(cxrs_p16_fp_debug(), 1);
            cxrs_p16_fp_set_debug(0);
            assert_eq!(cxrs_p16_fp_debug(), 0);

            cxrs_p16_fp_set_deferred_cb(0);
            cxrs_p16_fp_set_work_ran(0);
            assert_eq!(cxrs_p16_fp_work_due(), 1);
            assert_eq!(cxrs_p16_fp_run_deferred(), 0);
            assert_eq!(cxrs_p16_fp_work_due(), 1);

            cxrs_p16_fp_set_deferred_cb(test_cb as *const () as usize);
            assert_eq!(cxrs_p16_fp_run_deferred(), 1);
            assert_eq!(CB_HITS.load(Ordering::Acquire), 1);
            assert_eq!(cxrs_p16_fp_work_due(), 0);

            let prev_presents = cxrs_p16_fp_presents();
            cxrs_p16_fp_on_frame();
            assert_eq!(cxrs_p16_fp_available(), 1);
            assert_eq!(cxrs_p16_fp_presents(), prev_presents + 1);
            assert_eq!(CB_HITS.load(Ordering::Acquire), 1);
            assert_eq!(cxrs_p16_fp_work_due(), 1);

            cxrs_p16_fp_on_frame();
            assert_eq!(cxrs_p16_fp_presents(), prev_presents + 2);
            assert_eq!(CB_HITS.load(Ordering::Acquire), 2);
            assert_eq!(cxrs_p16_fp_work_due(), 1);

            cxrs_p16_fp_set_available(0);
            assert_eq!(cxrs_p16_fp_available(), 0);
            cxrs_p16_fp_set_deferred_cb(0);

            // CacheFile wire format + null safety.
            let payload = b"alloy-cache-test-payload";
            let hash = cxrs_p16_cf_content_hash(payload.as_ptr(), payload.len());
            assert_eq!(cxrs_p16_cf_content_hash(ptr::null(), 0), content_hash(&[]));
            assert_eq!(cxrs_p16_cf_encode_header(payload.len() as u64, hash, ptr::null_mut(), 24), 0);

            let mut hdr = [0u8; CACHE_HEADER_BYTES];
            assert_eq!(cxrs_p16_cf_encode_header(payload.len() as u64, hash, hdr.as_mut_ptr(), 16), 0);
            assert_eq!(
                cxrs_p16_cf_encode_header(payload.len() as u64, hash, hdr.as_mut_ptr(), hdr.len()),
                1
            );
            assert_eq!(cxrs_p16_cf_is_ours(hdr.as_ptr(), hdr.len()), 1);
            assert_eq!(cxrs_p16_cf_is_ours(ptr::null(), 0), 0);

            let mut file = [0u8; CACHE_HEADER_BYTES + 24];
            file[..CACHE_HEADER_BYTES].copy_from_slice(&hdr);
            file[CACHE_HEADER_BYTES..].copy_from_slice(payload);
            assert_eq!(
                cxrs_p16_cf_check_header(hdr.as_ptr(), hdr.len(), file.len() as u64),
                CacheVerdict::Whole as u8
            );
            assert_eq!(
                cxrs_p16_cf_check_file(file.as_ptr(), file.len()),
                CacheVerdict::Whole as u8
            );
            file[CACHE_HEADER_BYTES] ^= 0x5A;
            assert_eq!(
                cxrs_p16_cf_check_file(file.as_ptr(), file.len()),
                CacheVerdict::Damaged as u8
            );
            assert_eq!(cxrs_p16_cf_check_file(ptr::null(), 0), CacheVerdict::Damaged as u8);
            assert_eq!(cxrs_p16_cf_scratch_cap(65_536), 65_536 + 8192);
            assert_eq!(cxrs_p16_cf_should_report_damage(2, 500, 100, 200), 1);
            assert_eq!(cxrs_p16_cf_should_report_damage(0, 500, 100, 200), 0);

            // ShaderCache policy.
            let mine = b"vk-pipelines-10de-2488-AAAA.bin";
            let old = b"vk-pipelines-10de-2488-BBBB.bin";
            assert_eq!(
                cxrs_p16_sc_is_superseded(old.as_ptr(), old.len(), mine.as_ptr(), mine.len(), 20 * 86_400),
                1
            );
            assert_eq!(
                cxrs_p16_sc_is_superseded(mine.as_ptr(), mine.len(), mine.as_ptr(), mine.len(), 400 * 86_400),
                0
            );
            assert_eq!(cxrs_p16_sc_is_superseded(ptr::null(), 0, ptr::null(), 0, 400 * 86_400), 0);
            assert_eq!(cxrs_p16_sc_is_stale_age(SHADER_STALE_SECS, SHADER_STALE_SECS), 0);
            assert_eq!(cxrs_p16_sc_is_stale_age(SHADER_STALE_SECS + 1, SHADER_STALE_SECS), 1);

            // SdlWindow null & extraction paths (stays Miri-clean without dlsym when no window noted).
            let mut wm = SdlWmResult::default();
            assert_eq!(cxrs_p16_sdl_native_handles(&mut wm), SDL_WM_ERR_NO_WINDOW);
            assert_eq!(cxrs_p16_sdl_native_handles(ptr::null_mut()), SDL_WM_ERR_REFUSED);
            assert_eq!(cxrs_p16_sdl_extract_wm(0, SDL_SYSWM_X11, 0x10, 0x20, &mut wm), SDL_WM_OK);
            assert_eq!((wm.display, wm.window), (0x10, 0x20));
            assert_eq!(cxrs_p16_sdl_extract_wm(1, SDL_SYSWM_WINDOWS, 0x30, 0x40, &mut wm), SDL_WM_OK);
            assert_eq!((wm.display, wm.window), (0, 0x30));
            assert_eq!(
                cxrs_p16_sdl_extract_wm(1, SDL_SYSWM_X11, 0x30, 0x40, &mut wm),
                SDL_WM_ERR_WRONG_SUBSYSTEM
            );
            assert_eq!(
                cxrs_p16_sdl_extract_wm(0, SDL_SYSWM_X11, 0x10, 0, &mut wm),
                SDL_WM_ERR_NULL_HANDLE
            );
            assert_eq!(
                cxrs_p16_sdl_extract_wm(0, SDL_SYSWM_X11, 0x10, 0x20, ptr::null_mut()),
                SDL_WM_ERR_REFUSED
            );
        }
    }

    #[test]
    fn ffi_alignment_guards_reject_misaligned_pointers_under_miri() {
        let mut buf_a = MisalignedBuf::<512>::zeroed();
        let mut buf_b = MisalignedBuf::<512>::zeroed();
        unsafe {
            assert_eq!(
                cxrs_p16_fp_init(buf_a.mut_ptr::<HookManager>(), buf_b.mut_ptr::<FrameHost>(), 0),
                0
            );
            assert_eq!(
                cxrs_p16_sdl_native_handles(buf_a.mut_ptr::<SdlWmResult>()),
                SDL_WM_ERR_REFUSED
            );
            assert_eq!(
                cxrs_p16_sdl_extract_wm(0, SDL_SYSWM_X11, 0x10, 0x20, buf_a.mut_ptr::<SdlWmResult>()),
                SDL_WM_ERR_REFUSED
            );
        }
    }
}
