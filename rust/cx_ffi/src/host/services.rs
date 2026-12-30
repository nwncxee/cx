//! C ABI exports for live pure-Rust `RustService` implementations (`DayNight`, `AreaSettings`) and pure step/GFF cores.

use alloc::vec::Vec;

use cx_core::services::area_settings::{GroupDial, HoldPair, expand_holds, read_git_vars};
use cx_core::services::day_night::{
    DayNightMemory, DayNightReading, DayNightStep, LightFrame, LightSet, Vec3, advance, mix,
    phase_from_u8, progress, steady, turn, vanilla,
};
use cx_core::services::hotkey_consent::{
    ConsentLayout, ConsentModalState, ConsentTextWidths, consent_close, consent_focus_lost,
    consent_hit_button, consent_layout, consent_open, consent_step_button, consent_step_key,
    consent_step_motion, consent_text_widths,
};
use cx_core::services::hotkey_store::{
    is_valid_token, parse_arm_set_payload, parse_cfg_text, plan_arm_set,
};
use cx_core::services::update_notice::{is_newer, pack_capability_version, parse_manifest, parse_semver3};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::runtime::log::{LogSink, global_always, global_info};
use cx_host::runtime::service::init_single_service;
use cx_host::services::world::area_settings::{AreaEnterCb, AreaSettingsRustService};
use cx_host::services::world::day_night::DayNightRustService;
use cx_host::services::world::halos::{
    HalosRustService, is_armed as halos_is_armed, is_enabled as halos_is_enabled,
    set_enabled as halos_set_enabled,
};
use cx_host::services::hotkeys::handshake::{
    HotkeyHandshakeRustService, LoginAcceptedCb, set_abuse_contact, set_accepted_callback,
};
use cx_host::services::system::login_identity::{LoginIdentityRustService, vault_file};

use crate::bytes_from_raw;

struct GlobalLogSink;

impl LogSink for GlobalLogSink {
    fn info(&self, msg: &str) {
        global_info(msg);
    }

    fn always(&self, msg: &str) {
        global_always(msg);
    }
}

pub(crate) unsafe fn init_rust_service(
    svc: &mut dyn cx_host::runtime::service::RustService,
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    u8::from(init_single_service(svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &GlobalLogSink).is_ok())
}

pub(crate) unsafe fn with_ffi_host_ctx<T>(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    f: impl FnOnce(&mut cx_host::runtime::service::HostContext<'_>) -> T,
) -> Option<T> {
    if hooks.is_null() || frames.is_null() {
        return None;
    }
    cx_host::runtime::service::with_host_context(
        unsafe { &mut *hooks },
        unsafe { &mut *frames },
        &GlobalLogSink,
        f,
    )
}

#[inline]
pub(crate) unsafe fn slice_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { bytes_from_raw(ptr, len) }
    }
}

#[inline]
unsafe fn copy_out(src: &[u8], dst: *mut u8, cap: usize, out_len: *mut usize) -> usize {
    if !out_len.is_null() {
        unsafe { *out_len = src.len() };
    }
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

fn push_len_bytes(dst: &mut Vec<u8>, bytes: &[u8]) {
    dst.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    dst.extend_from_slice(bytes);
}

fn read_len_bytes<'a>(raw: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    if *pos + 4 > raw.len() {
        return None;
    }
    let len = u32::from_le_bytes([raw[*pos], raw[*pos + 1], raw[*pos + 2], raw[*pos + 3]]) as usize;
    *pos += 4;
    if *pos + len > raw.len() {
        return None;
    }
    let s = &raw[*pos..*pos + len];
    *pos += len;
    Some(s)
}

// ---- DayNight ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let mut svc = DayNightRustService;
    let log = GlobalLogSink;
    u8::from(init_single_service(&mut svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &log).is_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_steady(
    live: *const LightSet,
    is_night: u8,
    opacity: u8,
    out: *mut LightFrame,
) {
    if live.is_null() || out.is_null() {
        return;
    }
    let res = steady(unsafe { *live }, is_night != 0, opacity);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_mix(
    from: *const LightFrame,
    to: *const LightFrame,
    t: f32,
    out: *mut LightFrame,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = mix(unsafe { *from }, unsafe { *to }, t);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_vanilla(
    from: *const LightSet,
    to: *const LightSet,
    t: f32,
    phase: u8,
    opacity: u8,
    out: *mut LightFrame,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = vanilla(unsafe { *from }, unsafe { *to }, t, phase_from_u8(phase), opacity);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_turn(
    from: *const Vec3,
    to: *const Vec3,
    t: f32,
    out: *mut Vec3,
) {
    if from.is_null() || to.is_null() || out.is_null() {
        return;
    }
    let res = turn(unsafe { *from }, unsafe { *to }, t);
    unsafe { core::ptr::write_unaligned(out, res) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_daynight_progress(t: f32, t0: f32) -> f32 {
    progress(t, t0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_daynight_advance(
    reading: *const DayNightReading,
    mem: *mut DayNightMemory,
    dt: f32,
    out_step: *mut DayNightStep,
) {
    if reading.is_null() || mem.is_null() || out_step.is_null() {
        return;
    }
    let mut m = unsafe { core::ptr::read_unaligned(mem) };
    let r = unsafe { core::ptr::read_unaligned(reading) };
    let step = advance(&r, &mut m, dt);
    unsafe {
        core::ptr::write_unaligned(mem, m);
        core::ptr::write_unaligned(out_step, step);
    }
}

// ---- AreaSettings ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    enter_cb: usize,
) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let cb = if enter_cb == 0 {
        None
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(enter_cb);
        Some(unsafe { core::mem::transmute::<*const (), AreaEnterCb>(fp) })
    };
    cx_host::services::world::area_settings::set_enter_callback(cb);
    let mut svc = AreaSettingsRustService;
    let log = GlobalLogSink;
    u8::from(init_single_service(&mut svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &log).is_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_read_git(
    raw_ptr: *const u8,
    raw_len: usize,
    out_packed: *mut u8,
    cap: usize,
    out_err: *mut u8,
    err_cap: usize,
    out_err_len: *mut usize,
) -> isize {
    let raw = unsafe { slice_or_empty(raw_ptr, raw_len) };
    match read_git_vars(raw) {
        Ok(pairs) => {
            let mut packed = Vec::new();
            for p in pairs {
                push_len_bytes(&mut packed, &p.key);
                push_len_bytes(&mut packed, &p.value);
            }
            unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) as isize }
        }
        Err(why) => {
            unsafe { copy_out(why.as_bytes(), out_err, err_cap, out_err_len) };
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_expand_holds(
    named_packed_ptr: *const u8,
    named_packed_len: usize,
    dials_packed_ptr: *const u8,
    dials_packed_len: usize,
    out_packed: *mut u8,
    cap: usize,
) -> usize {
    let named_raw = unsafe { slice_or_empty(named_packed_ptr, named_packed_len) };
    let dials_raw = unsafe { slice_or_empty(dials_packed_ptr, dials_packed_len) };
    let mut named = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(named_raw, &mut pos) {
        let Some(v) = read_len_bytes(named_raw, &mut pos) else { break };
        named.push(HoldPair { key: k.to_vec(), value: v.to_vec() });
    }
    let mut dials = Vec::new();
    let mut dp = 0usize;
    while let Some(k) = read_len_bytes(dials_raw, &mut dp) {
        let Some(def) = read_len_bytes(dials_raw, &mut dp) else { break };
        if dp + 3 > dials_raw.len() {
            break;
        }
        let persisted = dials_raw[dp] != 0;
        let on_ladder = dials_raw[dp + 1] != 0;
        let is_master = dials_raw[dp + 2] != 0;
        dp += 3;
        dials.push(GroupDial {
            key: k.to_vec(),
            default_value: def.to_vec(),
            persisted,
            on_ladder,
            is_master,
        });
    }
    let out = expand_holds(&named, &dials);
    let mut packed = Vec::new();
    for p in out {
        push_len_bytes(&mut packed, &p.key);
        push_len_bytes(&mut packed, &p.value);
    }
    unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_replace_held(
    new_keys_ptr: *const u8,
    new_keys_len: usize,
    out_stale_ptr: *mut u8,
    cap: usize,
) -> usize {
    let raw = unsafe { slice_or_empty(new_keys_ptr, new_keys_len) };
    let mut keys = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(raw, &mut pos) {
        keys.push(k.to_vec());
    }
    let stale = cx_host::services::world::area_settings::diff_held_keys(&keys);
    let mut packed = Vec::new();
    for s in stale {
        push_len_bytes(&mut packed, &s);
    }
    unsafe { copy_out(&packed, out_stale_ptr, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_areasettings_record_held(
    held_keys_ptr: *const u8,
    held_keys_len: usize,
) {
    let raw = unsafe { slice_or_empty(held_keys_ptr, held_keys_len) };
    let mut keys = Vec::new();
    let mut pos = 0usize;
    while let Some(k) = read_len_bytes(raw, &mut pos) {
        keys.push(k.to_vec());
    }
    cx_host::services::world::area_settings::record_actually_held(keys);
}

// ---- Hotkeys ----

#[inline]
unsafe fn i32_slice_or_empty<'a>(ptr: *const i32, len: usize) -> &'a [i32] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}

#[inline]
unsafe fn copy_i32_out(src: &[i32], dst: *mut i32, cap: usize) -> usize {
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_handshake_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    accepted_cb: usize,
    contact_ptr: *const u8,
    contact_len: usize,
) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let cb = if accepted_cb == 0 {
        None
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(accepted_cb);
        Some(unsafe { core::mem::transmute::<*const (), LoginAcceptedCb>(fp) })
    };
    set_accepted_callback(cb);
    set_abuse_contact(unsafe { slice_or_empty(contact_ptr, contact_len) });
    let mut svc = HotkeyHandshakeRustService;
    let log = GlobalLogSink;
    u8::from(init_single_service(&mut svc, unsafe { &mut *hooks }, unsafe { &mut *frames }, &log).is_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_login_identity_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { init_rust_service(&mut LoginIdentityRustService, hooks, frames) }
}

/// Copies the vault file of the character playing on `server` to `out` and returns its length, at most 16.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_login_vault_file(
    server: *const u8,
    server_len: usize,
    out: *mut u8,
    cap: usize,
) -> usize {
    let mut file = [0; cx_core::services::login_identity::MAX_FILE];
    let n = vault_file(unsafe { slice_or_empty(server, server_len) }, &mut file);
    unsafe { copy_out(&file[..n], out, cap, core::ptr::null_mut()) }.min(cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_is_token(ptr: *const u8, len: usize) -> u8 {
    u8::from(is_valid_token(unsafe { slice_or_empty(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_parse_cfg(
    ptr: *const u8,
    len: usize,
    out_packed: *mut u8,
    cap: usize,
    out_legacy: *mut usize,
    out_malformed: *mut usize,
) -> usize {
    let parsed = parse_cfg_text(unsafe { slice_or_empty(ptr, len) });
    if !out_legacy.is_null() {
        unsafe { *out_legacy = parsed.legacy_count };
    }
    if !out_malformed.is_null() {
        unsafe { *out_malformed = parsed.malformed_count };
    }
    let mut packed = Vec::new();
    for sec in parsed.sections {
        push_len_bytes(&mut packed, &sec.token);
        packed.extend_from_slice(&(sec.keys.len() as u32).to_le_bytes());
        for k in sec.keys {
            packed.extend_from_slice(&k.to_le_bytes());
        }
    }
    unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_load_cfg(
    ptr: *const u8,
    len: usize,
    out_sections: *mut usize,
    out_legacy: *mut usize,
    out_malformed: *mut usize,
) {
    let (sec, leg, mal) = cx_host::runtime::hotkey_store::load_cfg_text(unsafe { slice_or_empty(ptr, len) });
    if !out_sections.is_null() {
        unsafe { *out_sections = sec };
    }
    if !out_legacy.is_null() {
        unsafe { *out_legacy = leg };
    }
    if !out_malformed.is_null() {
        unsafe { *out_malformed = mal };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_begin_session() {
    cx_host::runtime::hotkey_store::begin_session();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_activate(ptr: *const u8, len: usize) -> u8 {
    cx_host::runtime::hotkey_store::activate(unsafe { slice_or_empty(ptr, len) }) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_capture(keys_ptr: *const i32, keys_len: usize) {
    cx_host::runtime::hotkey_store::capture(unsafe { i32_slice_or_empty(keys_ptr, keys_len) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_grant(
    keys_ptr: *const i32,
    keys_len: usize,
    minted_ptr: *const u8,
    minted_len: usize,
    out_tok: *mut u8,
    out_cap: usize,
) -> usize {
    let keys = unsafe { i32_slice_or_empty(keys_ptr, keys_len) };
    let minted = unsafe { slice_or_empty(minted_ptr, minted_len) };
    match cx_host::runtime::hotkey_store::grant(keys, minted) {
        Some(tok) => unsafe { copy_out(&tok, out_tok, out_cap, core::ptr::null_mut()) },
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_set_active(keys_ptr: *const i32, keys_len: usize) {
    cx_host::runtime::hotkey_store::set_active(unsafe { i32_slice_or_empty(keys_ptr, keys_len) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_forget_all() {
    cx_host::runtime::hotkey_store::forget_all();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hotkey_has_active_token() -> u8 {
    u8::from(cx_host::runtime::hotkey_store::has_active_token())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consented(out_keys: *mut i32, cap: usize) -> usize {
    let keys = cx_host::runtime::hotkey_store::consented_snapshot();
    unsafe { copy_i32_out(&keys, out_keys, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_armed(out_keys: *mut i32, cap: usize) -> usize {
    let keys = cx_host::runtime::hotkey_store::armed_snapshot();
    unsafe { copy_i32_out(&keys, out_keys, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_format_cfg(out_buf: *mut u8, cap: usize) -> usize {
    let text = cx_host::runtime::hotkey_store::format_cfg_text();
    unsafe { copy_out(&text, out_buf, cap, core::ptr::null_mut()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_parse_arm_set(
    ptr: *const u8,
    len: usize,
    out_keys: *mut i32,
    cap: usize,
) -> usize {
    let keys = parse_arm_set_payload(unsafe { slice_or_empty(ptr, len) });
    unsafe { copy_i32_out(&keys, out_keys, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_plan_arm_set(
    cons_ptr: *const i32,
    cons_len: usize,
    prop_ptr: *const i32,
    prop_len: usize,
    cap_max: usize,
    out_capture: *mut i32,
    cap_cap: usize,
    out_capture_len: *mut usize,
    out_add: *mut i32,
    add_cap: usize,
    out_add_len: *mut usize,
) -> u8 {
    let cons = unsafe { i32_slice_or_empty(cons_ptr, cons_len) };
    let prop = unsafe { i32_slice_or_empty(prop_ptr, prop_len) };
    let plan = plan_arm_set(cons, prop, cap_max);
    let clen = unsafe { copy_i32_out(&plan.capture, out_capture, cap_cap) };
    let alen = unsafe { copy_i32_out(&plan.additions, out_add, add_cap) };
    if !out_capture_len.is_null() {
        unsafe { *out_capture_len = clen };
    }
    if !out_add_len.is_null() {
        unsafe { *out_add_len = alen };
    }
    u8::from(plan.rejected)
}

// ---- HotkeyConsent modal ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_open(state: *mut ConsentModalState) {
    if !state.is_null() {
        consent_open(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_close(state: *mut ConsentModalState) {
    if !state.is_null() {
        consent_close(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_focus_lost(state: *mut ConsentModalState) {
    if !state.is_null() {
        consent_focus_lost(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_text_widths(
    vp_w: f32,
    scale: f32,
    line_h: f32,
    out: *mut ConsentTextWidths,
) {
    if !out.is_null() {
        unsafe { *out = consent_text_widths(vp_w, scale, line_h) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_layout(
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    line_h: f32,
    intro_lines: u32,
    key_lines: u32,
    yes_text_w: f32,
    no_text_w: f32,
    out: *mut ConsentLayout,
) {
    if !out.is_null() {
        unsafe {
            *out = consent_layout(
                vp_w,
                vp_h,
                scale,
                line_h,
                intro_lines,
                key_lines,
                yes_text_w,
                no_text_w,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_hit_button(
    layout: *const ConsentLayout,
    px: f32,
    py: f32,
) -> u8 {
    if layout.is_null() {
        return 0;
    }
    consent_hit_button(unsafe { &*layout }, px, py)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_step_motion(
    state: *mut ConsentModalState,
    hit_btn: u8,
) -> u8 {
    if state.is_null() {
        return 0;
    }
    u8::from(consent_step_motion(unsafe { &mut *state }, hit_btn))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_step_button(
    state: *mut ConsentModalState,
    down: u8,
    button: i32,
    hit_btn: u8,
) -> u8 {
    if state.is_null() {
        return 0;
    }
    consent_step_button(unsafe { &mut *state }, down != 0, button, hit_btn)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_consent_step_key(
    state: *mut ConsentModalState,
    sdl_key: u32,
) -> u8 {
    if state.is_null() {
        return 0;
    }
    consent_step_key(unsafe { &mut *state }, sdl_key)
}

// ---- UpdateNotice & Capabilities ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_update_parse3(
    ptr: *const u8,
    len: usize,
    out_a: *mut i32,
    out_b: *mut i32,
    out_c: *mut i32,
) -> u8 {
    match parse_semver3(unsafe { slice_or_empty(ptr, len) }) {
        Some(v) => {
            if !out_a.is_null() { unsafe { *out_a = v.major }; }
            if !out_b.is_null() { unsafe { *out_b = v.minor }; }
            if !out_c.is_null() { unsafe { *out_c = v.patch }; }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_update_newer(
    found_ptr: *const u8,
    found_len: usize,
    run_ptr: *const u8,
    run_len: usize,
) -> u8 {
    u8::from(is_newer(
        unsafe { slice_or_empty(found_ptr, found_len) },
        unsafe { slice_or_empty(run_ptr, run_len) },
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_update_pack_cap_version(ptr: *const u8, len: usize) -> i32 {
    pack_capability_version(unsafe { slice_or_empty(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_update_parse_manifest(
    ptr: *const u8,
    len: usize,
    out_packed: *mut u8,
    cap: usize,
) -> isize {
    let Some(m) = parse_manifest(unsafe { slice_or_empty(ptr, len) }) else {
        return -1;
    };
    let mut packed = Vec::new();
    push_len_bytes(&mut packed, &m.version);
    packed.extend_from_slice(&(m.changes.len() as u32).to_le_bytes());
    for c in &m.changes {
        push_len_bytes(&mut packed, c);
    }
    packed.extend_from_slice(&(m.sums.len() as u32).to_le_bytes());
    for (zip, sum) in &m.sums {
        push_len_bytes(&mut packed, zip);
        push_len_bytes(&mut packed, sum);
    }
    unsafe { copy_out(&packed, out_packed, cap, core::ptr::null_mut()) as isize }
}

// ---- Light Halos ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_halos_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    let mut svc = HalosRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_halos_set_enabled(enabled: u8) {
    halos_set_enabled(enabled != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_halos_is_enabled() -> u8 {
    u8::from(halos_is_enabled())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_halos_is_armed() -> u8 {
    u8::from(halos_is_armed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_ffi_daynight_and_areasettings_are_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_daynight_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_areasettings_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);

            let ls = LightSet {
                ambient: Vec3 { x: 0.5, y: 0.6, z: 0.7 },
                diffuse: Vec3 { x: 0.8, y: 0.9, z: 1.0 },
                fog: Vec3 { x: 0.1, y: 0.2, z: 0.3 },
                fog_amount: 60.0,
            };
            let mut lf = LightFrame::default();
            cxrs_daynight_steady(&ls, 0, 80, &mut lf);
            assert!((lf.shadow_alpha - 0.8).abs() < 1e-6);
            assert!((lf.projection_alpha - 0.05).abs() < 1e-6);

            let v1 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
            let v2 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
            let mut vo = Vec3::default();
            cxrs_daynight_turn(&v1, &v2, 0.5, &mut vo);
            assert!((vo.x - 0.70710678).abs() < 1e-5);

            let mut ebuf = [0u8; 64];
            let mut elen = 0usize;
            assert_eq!(cxrs_areasettings_read_git(b"bad".as_ptr(), 3, core::ptr::null_mut(), 0, ebuf.as_mut_ptr(), 64, &mut elen), -1);
            assert!(elen > 0);

            let mut k1 = Vec::new();
            push_len_bytes(&mut k1, b"vfog.haze");
            push_len_bytes(&mut k1, b"vfog.top");
            cxrs_areasettings_record_held(k1.as_ptr(), k1.len());

            let mut k2 = Vec::new();
            push_len_bytes(&mut k2, b"vfog.haze");
            let mut stale = [0u8; 64];
            let stale_len = cxrs_areasettings_replace_held(k2.as_ptr(), k2.len(), stale.as_mut_ptr(), stale.len());
            let mut spos = 0usize;
            assert_eq!(read_len_bytes(&stale[..stale_len], &mut spos), Some(b"vfog.top".as_slice()));
            assert_eq!(read_len_bytes(&stale[..stale_len], &mut spos), None);

            // Re-calling replace_held (buffer resize retry) sees the same diff.
            let stale_len_2 = cxrs_areasettings_replace_held(k2.as_ptr(), k2.len(), core::ptr::null_mut(), 0);
            assert_eq!(stale_len_2, stale_len);

            let mut named_p = Vec::new();
            push_len_bytes(&mut named_p, b"vfog.haze");
            push_len_bytes(&mut named_p, b"0.25");
            let mut dials_p = Vec::new();
            push_len_bytes(&mut dials_p, b"vfog.haze");
            push_len_bytes(&mut dials_p, b"0.1");
            dials_p.extend_from_slice(&[1, 0, 0]);
            push_len_bytes(&mut dials_p, b"vfog.enabled");
            push_len_bytes(&mut dials_p, b"0");
            dials_p.extend_from_slice(&[1, 0, 1]);
            push_len_bytes(&mut dials_p, b"vfog.quality");
            push_len_bytes(&mut dials_p, b"medium");
            dials_p.extend_from_slice(&[1, 1, 0]);
            let mut exp_buf = [0u8; 256];
            let exp_len = cxrs_areasettings_expand_holds(
                named_p.as_ptr(),
                named_p.len(),
                dials_p.as_ptr(),
                dials_p.len(),
                exp_buf.as_mut_ptr(),
                exp_buf.len(),
            );
            let mut epos = 0usize;
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"vfog.haze".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"0.25".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"vfog.enabled".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), Some(b"1".as_slice()));
            assert_eq!(read_len_bytes(&exp_buf[..exp_len], &mut epos), None);
        }
    }

    #[test]
    fn services_ffi_hotkeys_are_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(
                cxrs_hotkey_handshake_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, core::ptr::null(), 0),
                0
            );
            let good_tok = b"0123456789abcdef0123456789abcdef";
            let bad_tok = b"0123456789ABCDEF0123456789ABCDEF";
            assert_eq!(cxrs_hotkey_is_token(good_tok.as_ptr(), good_tok.len()), 1);
            assert_eq!(cxrs_hotkey_is_token(bad_tok.as_ptr(), bad_tok.len()), 0);
            assert_eq!(cxrs_hotkey_is_token(core::ptr::null(), 0), 0);

            let cfg = b"99\n[token=x]\n102\n[token=0123456789abcdef0123456789abcdef]\n1073741882\n";
            let mut sec_cnt = 0usize;
            let mut leg = 0usize;
            let mut mal = 0usize;
            cxrs_hotkey_load_cfg(cfg.as_ptr(), cfg.len(), &mut sec_cnt, &mut leg, &mut mal);
            assert_eq!((sec_cnt, leg, mal), (1, 1, 1));
            assert_eq!(cxrs_hotkey_has_active_token(), 0);
            assert_eq!(cxrs_hotkey_activate(bad_tok.as_ptr(), bad_tok.len()), 0);
            assert_eq!(cxrs_hotkey_has_active_token(), 1);

            let mut arm = [0i32; 8];
            let arm_n = cxrs_hotkey_armed(arm.as_mut_ptr(), arm.len());
            assert_eq!(&arm[..arm_n], &[1073741882]);

            let minted = b"fedcba9876543210fedcba9876543210";
            cxrs_hotkey_begin_session();
            let mut tok_out = [0u8; 64];
            let add = [102i32, 103i32];
            let tn = cxrs_hotkey_grant(add.as_ptr(), add.len(), minted.as_ptr(), minted.len(), tok_out.as_mut_ptr(), tok_out.len());
            assert_eq!(&tok_out[..tn], minted);

            let mut fmt = [0u8; 512];
            let fl = cxrs_hotkey_format_cfg(fmt.as_mut_ptr(), fmt.len());
            assert!(core::str::from_utf8(&fmt[..fl]).unwrap().contains("[token=fedcba9876543210fedcba9876543210]"));

            let prop_bytes = b"102, 103; 104\n";
            let mut parsed_keys = [0i32; 8];
            let pn = cxrs_hotkey_parse_arm_set(prop_bytes.as_ptr(), prop_bytes.len(), parsed_keys.as_mut_ptr(), parsed_keys.len());
            assert_eq!(&parsed_keys[..pn], &[102, 103, 104]);

            let mut out_cap = [0i32; 8];
            let mut out_add = [0i32; 8];
            let mut cl = 0usize;
            let mut al = 0usize;
            let rej = cxrs_hotkey_plan_arm_set(
                add.as_ptr(), add.len(),
                parsed_keys.as_ptr(), pn, 256,
                out_cap.as_mut_ptr(), out_cap.len(), &mut cl,
                out_add.as_mut_ptr(), out_add.len(), &mut al,
            );
            assert_eq!(rej, 0);
            assert_eq!(&out_cap[..cl], &[102, 103]);
            assert_eq!(&out_add[..al], &[104]);

            cxrs_hotkey_forget_all();
        }
    }

    #[test]
    fn services_ffi_update_notice_and_cap_version_are_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_update_pack_cap_version(core::ptr::null(), 0), 0);
            let pv = b"v0.7.0-12-gabc1234";
            assert_eq!(cxrs_update_pack_cap_version(pv.as_ptr(), pv.len()), 7000);
            let f = b"v0.14.0";
            let r = b"v0.13.11-3-g27e6276a";
            assert_eq!(cxrs_update_newer(f.as_ptr(), f.len(), r.as_ptr(), r.len()), 1);
            assert_eq!(cxrs_update_newer(r.as_ptr(), r.len(), f.as_ptr(), f.len()), 0);
            assert_eq!(cxrs_update_newer(core::ptr::null(), 0, r.as_ptr(), r.len()), 0);

            let mut a = 0;
            let mut b = 0;
            let mut c = 0;
            assert_eq!(cxrs_update_parse3(f.as_ptr(), f.len(), &mut a, &mut b, &mut c), 1);
            assert_eq!((a, b, c), (0, 14, 0));

            let man = b"cx-update 1\nversion v0.14.0\nchange fix\nsha256 caf90169eefa5f807d577486b9f795ab86ae2983c5c20806cff959117e90af18 cx.zip\n";
            let mut pbuf = [0u8; 512];
            let need = cxrs_update_parse_manifest(man.as_ptr(), man.len(), pbuf.as_mut_ptr(), pbuf.len());
            assert!(need > 0);
            assert_eq!(cxrs_update_parse_manifest(b"bad".as_ptr(), 3, core::ptr::null_mut(), 0), -1);
        }
    }

    #[test]
    fn services_ffi_halos_is_null_safe_and_miri_clean() {
        let prev = cxrs_halos_is_enabled();
        unsafe {
            assert_eq!(cxrs_halos_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
        }
        cxrs_halos_set_enabled(0);
        assert_eq!(cxrs_halos_is_enabled(), 0);
        cxrs_halos_set_enabled(1);
        assert_eq!(cxrs_halos_is_enabled(), 1);
        let _ = cxrs_halos_is_armed();
        cxrs_halos_set_enabled(prev);
    }
}
