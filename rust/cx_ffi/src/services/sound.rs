//! Phase 13 Slice 1 FFI exports: Sound vertical (`SoundService`, `SoundStreams`, `SoundExit`,
//! `SoundScene`, `SoundCore` helpers) and `CrashReport`.

use core::ffi::c_void;

use cx_core::services::sound::{area_material, reverb_mode, scale_ui_gain, should_mute_background};
use cx_host::engine::engine_gen::views::CNWCArea;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::system::crash_report;
use cx_host::services::world::sound::{self, SoundHostCallbacks};

use crate::host::services::{slice_or_empty, with_ffi_host_ctx};

const SHIMMED_NAMES: [&str; 10] = [
    "alBufferData",
    "alDeleteBuffers",
    "alSourcef",
    "alSourcePlay",
    "alSourceStop",
    "alSourcePause",
    "alDeleteSources",
    "alListenerfv",
    "alcCreateContext",
    "alcMakeContextCurrent",
];

// ---- Sound ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_boot_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const SoundHostCallbacks,
) -> u8 {
    if cbs.is_null() {
        return 0;
    }
    let cbs_val = unsafe { *cbs };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| sound::boot_init(ctx, cbs_val)) }
        .map(u8::from)
        .unwrap_or(0)
}

/// Resolves the mixer's Steam Audio and OpenAL entry points from the two loaded libraries (OS loader handles).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_bind(phonon: *mut c_void, openal: *mut c_void) -> u8 {
    u8::from(unsafe { sound::bind(phonon, openal) })
}

/// The area's static geometry for the acoustic scene, copied by the mixer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_scene(
    verts: *const f32,
    nv: i32,
    tris: *const i32,
    nt: i32,
    bake: u8,
    material: i32,
) -> u8 {
    u8::from(unsafe { sound::send_scene(verts, nv, tris, nt, bake != 0, material) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_arm(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    al_targets: *const usize,
    al_count: usize,
    resampler_ptr: *const u8,
    resampler_len: usize,
) -> u8 {
    if al_targets.is_null() || al_count != SHIMMED_NAMES.len() {
        return 0;
    }
    let targets = unsafe { core::slice::from_raw_parts(al_targets, al_count) };
    let resampler = unsafe { slice_or_empty(resampler_ptr, resampler_len) };
    let armed = unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            sound::arm(ctx, targets, &SHIMMED_NAMES, resampler)
        })
    }
    .unwrap_or(false);
    u8::from(armed && sound::start_workers())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_fail(why_ptr: *const u8, why_len: usize) {
    let why = core::str::from_utf8(unsafe { slice_or_empty(why_ptr, why_len) }).unwrap_or("unknown");
    sound::record_failure(why);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_push() {
    sound::push();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_push_device() {
    sound::push_device();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_push_ui() {
    sound::push_ui_volume();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_scale_ui_gain(raw_gain: f32, enabled: u8, ui_volume: f32) -> f32 {
    scale_ui_gain(raw_gain, enabled != 0, ui_volume)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_set_resampler(ptr: *const u8, len: usize) {
    sound::set_resampler(unsafe { slice_or_empty(ptr, len) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_master() {
    sound::master();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_test_tone() -> u8 {
    u8::from(sound::test_tone())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sound_play_ui(resref_ptr: *const u8, resref_len: usize) {
    let bytes = unsafe { slice_or_empty(resref_ptr, resref_len) };
    sound::play_ui_sound(bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_reverb_mode(knob: i32, env_row: i32) -> i32 {
    reverb_mode(knob, env_row)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_should_mute_background(mode: i32, focused: u8, minimized: u8) -> u8 {
    u8::from(should_mute_background(mode, focused != 0, minimized != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_area_material(area_ptr: isize) -> i32 {
    if area_ptr == 0 {
        return area_material(0, true);
    }
    let area = CNWCArea::new(area_ptr);
    area_material(unsafe { area.flags() }, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sound_area_material_flags(flags: u32) -> i32 {
    area_material(flags, false)
}

// ---- CrashReport ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_crash_report_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    report_thunk: isize,
) -> isize {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| crash_report::init(ctx, report_thunk)) }
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_crash_report_expose(
    ver_ptr: *const u8,
    ver_len: usize,
    issues_ptr: *const u8,
    issues_len: usize,
) {
    let ver = unsafe { slice_or_empty(ver_ptr, ver_len) };
    let issues = unsafe { slice_or_empty(issues_ptr, issues_len) };
    crash_report::expose(ver, issues);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_and_crash_report_ffi_null_safe_under_miri() {
        sound::reset_for_test();
        crash_report::reset_for_test();
        unsafe {
            assert_eq!(
                cxrs_sound_boot_init(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null(),
                ),
                0
            );
            assert_eq!(cxrs_sound_scene(core::ptr::null(), 0, core::ptr::null(), 0, 1, 0), 0);
            assert_eq!(
                cxrs_sound_arm(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                ),
                0
            );
            cxrs_sound_fail(b"test why".as_ptr(), 8);
            cxrs_sound_push();
            cxrs_sound_push_device();
            cxrs_sound_push_ui();
            assert!((cxrs_sound_scale_ui_gain(0.8, 1, 0.5) - 0.4).abs() < 1e-6);
            assert_eq!(cxrs_sound_scale_ui_gain(0.8, 1, 0.0), 0.0);
            assert!((cxrs_sound_scale_ui_gain(0.8, 0, 0.0) - 0.8).abs() < 1e-6);
            cxrs_sound_set_resampler(core::ptr::null(), 0);
            cxrs_sound_master();
            assert_eq!(cxrs_sound_test_tone(), 0);
            cxrs_sound_play_ui(core::ptr::null(), 0);
            cxrs_sound_play_ui(b"gui_open".as_ptr(), 8);
            cxrs_sound_play_ui(b"gui_button".as_ptr(), 10);
            assert_eq!(cxrs_sound_reverb_mode(1, 11), 3);
            assert_eq!(cxrs_sound_reverb_mode(2, 0), 2);
            assert_eq!(cxrs_sound_should_mute_background(0, 0, 1), 0);
            assert_eq!(cxrs_sound_should_mute_background(1, 0, 0), 1);
            assert_eq!(cxrs_sound_should_mute_background(1, 1, 0), 0);
            assert_eq!(cxrs_sound_should_mute_background(2, 0, 0), 0);
            assert_eq!(cxrs_sound_should_mute_background(2, 0, 1), 1);
            assert_eq!(cxrs_sound_area_material(0), 0);
            assert_eq!(cxrs_sound_area_material_flags(0), 0);
            assert_eq!(cxrs_sound_area_material_flags(2), 1);
            assert_eq!(cxrs_sound_area_material_flags(5), 2);

            assert_eq!(
                cxrs_crash_report_init(core::ptr::null_mut(), core::ptr::null_mut(), 0),
                0
            );
            cxrs_crash_report_expose(b"0.1.0".as_ptr(), 5, b"https://x".as_ptr(), 9);
            cxrs_crash_report_expose(core::ptr::null(), 0, core::ptr::null(), 0);
        }
        sound::reset_for_test();
        crash_report::reset_for_test();
    }
}
