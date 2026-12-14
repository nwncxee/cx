//! Phase 15 Slice 6 (`service_closure_p15`) C ABI exports and Miri alignment-guard tests:
//! - `StockTooltipRustService` (`CGuiMan::ShowTooltipText` / `HideTooltipText` chains + decision core)
//! - `MapPolicy`, `MapTileTone`, `MapModel`, `MapService` visibility/fog/cap/parsing/tone/disabled-tracker closures
//! - `UpdateRustService`, `UpdateManifest`, `UpdateNotice`, `SshSig` verification & gating closures
//! - `SpellbookModel`, `SpellbookStore`, `SpellbookService` spontaneous/sub-spell/key/exclusion closures
//! - `FpsOverlay`, `StreamingBar`, `HeldImage`, and `NuiItemsRustService` host runtimes & cores

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::{ManuallyDrop, size_of};

use cx_core::framework::service_closure::{
    AdaptiveConeF32, FpsAccumulator, StreamingBarF32, StreamingBarState, TileToneF32,
    adaptive_cone_f32, compute_tile_tone, fps_accum_step, fps_clamp_scale_milli, held_holds_cursor,
    held_overlay_transition, held_parse_cursor, held_should_probe, map_can_insert_marker,
    map_can_insert_overlay, map_clamp_ping_duration_ms, map_fog_tile_visible,
    map_infer_server_clock, map_is_unavailable, map_marker_id_valid, map_parse_clock_hms,
    map_parse_hex_color, map_parse_shape, map_ping_evict_count, map_resolve_policy_allow,
    map_sanitize_resref, map_should_interact_minimap, map_should_show_full,
    map_should_show_minimap, map_should_show_tip, nui_items_route_press,
    spell_best_subspell_relevance, spell_decode_exclusions, spell_encode_exclusions,
    spell_fnv1a_utf16, spell_is_hex8, spell_route_quickbar_drop, spell_safe_key,
    spell_spontaneous_uses, spell_uses_with_master_fallback, stock_tooltip_decide_draw,
    stock_tooltip_decide_show, stock_tooltip_trim_and_bound, streaming_bar_fill_f32,
    streaming_bar_fill_milli, streaming_bar_step_f32, streaming_bar_step_ms, tone_dark_mode_step,
    tone_luma_f32, update_http_redirect_decision, update_key_match_index, update_notice_gate,
    update_os_channel, update_payload_size_ok, update_tls_source_allowed,
    update_version_beyond_mark,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::system::service_closure::{
    MapDisabledTracker, NuiItemsRustService, fps_reset, fps_tick, nui_items_active_mask,
};
use cx_host::services::ui::stock_tooltip::{
    StockTooltipCallbacks, StockTooltipRustService, is_armed as stock_tooltip_is_armed,
    set_callbacks as stock_tooltip_set_callbacks,
};
use cx_host::services::system::update::{
    Ed25519CheckFn, Sha512Fn, TrustedReleaseKey, UpdateRustService, parse_allowed_signers,
    verify_sshsig,
};

use crate::host::services::init_rust_service;
use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Owned Rust byte buffer returned across FFI; must be freed via `cxrs_sc_buf_free`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct P15ByteBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Default for P15ByteBuf {
    fn default() -> Self {
        Self {
            ptr: core::ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

fn vec_to_buf(v: Vec<u8>) -> P15ByteBuf {
    if v.capacity() == 0 {
        return P15ByteBuf::default();
    }
    let mut md = ManuallyDrop::new(v);
    P15ByteBuf {
        ptr: md.as_mut_ptr(),
        len: md.len(),
        cap: md.capacity(),
    }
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

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_buf_free(ptr: *mut u8, len: usize, cap: usize) {
    if !ptr.is_null() && cap > 0 && len <= cap {
        unsafe { drop(Vec::from_raw_parts(ptr, len, cap)) };
    }
}

// ===========================================================================
// 1. StockTooltip
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_stock_tooltip_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: StockTooltipCallbacks,
) -> u8 {
    stock_tooltip_set_callbacks(cbs);
    let mut svc = StockTooltipRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_stock_tooltip_armed() -> u8 {
    u8::from(stock_tooltip_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_stock_tooltip_decide_show(
    card_suppresses: u8,
    stocktips_on: u8,
    in_game: u8,
    load_panel_up: u8,
    has_atlas: u8,
    has_non_ws_text: u8,
) -> u8 {
    stock_tooltip_decide_show(
        card_suppresses != 0,
        stocktips_on != 0,
        in_game != 0,
        load_panel_up != 0,
        has_atlas != 0,
        has_non_ws_text != 0,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_sc_stock_tooltip_decide_draw(
    card_suppresses: u8,
    stocktips_on: u8,
    in_game: u8,
    load_panel_up: u8,
    has_atlas: u8,
    hovering: u8,
    ui_or_nui_covered: u8,
    alpha_positive: u8,
) -> u8 {
    stock_tooltip_decide_draw(
        card_suppresses != 0,
        stocktips_on != 0,
        in_game != 0,
        load_panel_up != 0,
        has_atlas != 0,
        hovering != 0,
        ui_or_nui_covered != 0,
        alpha_positive != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_stock_tooltip_trim_bound(
    ptr: *const u8,
    len: usize,
    out_lo: *mut usize,
    out_hi: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_lo) || !mut_ptr_ok(out_hi) {
        return 0;
    }
    let (lo, hi) = stock_tooltip_trim_and_bound(unsafe { bytes_from_raw(ptr, len) });
    unsafe {
        *out_lo = lo;
        *out_hi = hi;
    }
    u8::from(lo < hi)
}

// ===========================================================================
// 2. MapPolicy, MapTileTone, MapModel & MapService
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_should_show_minimap(
    ready: u8,
    enabled: u8,
    minimap_on: u8,
    in_game: u8,
    hud_toggled_off: u8,
) -> u8 {
    u8::from(map_should_show_minimap(
        ready != 0,
        enabled != 0,
        minimap_on != 0,
        in_game != 0,
        hud_toggled_off != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_should_interact_minimap(
    show: u8,
    modal_up: u8,
    editor_open: u8,
    ctx_open: u8,
) -> u8 {
    u8::from(map_should_interact_minimap(
        show != 0,
        modal_up != 0,
        editor_open != 0,
        ctx_open != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_should_show_tip(
    surface_visible: u8,
    modal_up: u8,
    editor_open: u8,
    ctx_open: u8,
) -> u8 {
    u8::from(map_should_show_tip(
        surface_visible != 0,
        modal_up != 0,
        editor_open != 0,
        ctx_open != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_should_show_full(open: u8, enabled: u8, in_game: u8) -> u8 {
    u8::from(map_should_show_full(open != 0, enabled != 0, in_game != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_is_unavailable(
    snap_valid: u8,
    has_tile_data: u8,
    global_disabled: u8,
    area_disabled: u8,
) -> u8 {
    u8::from(map_is_unavailable(
        snap_valid != 0,
        has_tile_data != 0,
        global_disabled != 0,
        area_disabled != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_resolve_policy_allow(
    is_full_map: u8,
    user_enabled: u8,
    server_knob_disabled: u8,
    global_disabled: u8,
    area_disabled: u8,
    opened_by_popup: u8,
) -> u8 {
    u8::from(map_resolve_policy_allow(
        is_full_map != 0,
        user_enabled != 0,
        server_knob_disabled != 0,
        global_disabled != 0,
        area_disabled != 0,
        opened_by_popup != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_fog_tile_visible(
    tx: i32,
    ty: i32,
    tile_w: i32,
    tile_h: i32,
    explored_bit: u8,
    overlay_ignores_fog: u8,
) -> u8 {
    u8::from(map_fog_tile_visible(
        tx,
        ty,
        tile_w,
        tile_h,
        explored_bit,
        overlay_ignores_fog != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_marker_id_valid(ptr: *const u8, len: usize) -> u8 {
    u8::from(map_marker_id_valid(unsafe { bytes_from_raw(ptr, len) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_can_insert_marker(existing: u8, count: usize) -> u8 {
    u8::from(map_can_insert_marker(existing != 0, count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_can_insert_overlay(existing: u8, count: usize) -> u8 {
    u8::from(map_can_insert_overlay(existing != 0, count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_ping_evict_count(count: usize) -> usize {
    map_ping_evict_count(count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_clamp_ping_ms(ms: i32) -> i32 {
    map_clamp_ping_duration_ms(ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_sanitize_resref(
    ptr: *const u8,
    len: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let dst = unsafe { bytes_from_raw_mut(out, out_cap) };
    map_sanitize_resref(unsafe { bytes_from_raw(ptr, len) }, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_parse_shape(ptr: *const u8, len: usize) -> u8 {
    map_parse_shape(unsafe { bytes_from_raw(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_parse_hex_color(
    ptr: *const u8,
    len: usize,
    out_rgba: *mut u8,
) -> u8 {
    if out_rgba.is_null() {
        return 0;
    }
    match map_parse_hex_color(unsafe { bytes_from_raw(ptr, len) }) {
        Some(rgba) => {
            unsafe { core::ptr::copy_nonoverlapping(rgba.as_ptr(), out_rgba, 4) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_parse_clock_hms(
    ptr: *const u8,
    len: usize,
    out_sec: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_sec) {
        return 0;
    }
    match map_parse_clock_hms(unsafe { bytes_from_raw(ptr, len) }) {
        Some(sec) => {
            unsafe { *out_sec = sec };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_infer_server_clock(
    base_sec: f64,
    anchor_mono: f64,
    timescale: f64,
    now_mono: f64,
    out_hour: *mut i32,
    out_minute: *mut i32,
) -> u8 {
    if !mut_ptr_ok(out_hour) || !mut_ptr_ok(out_minute) {
        return 0;
    }
    let (h, m) = map_infer_server_clock(base_sec, anchor_mono, timescale, now_mono);
    unsafe {
        *out_hour = h as i32;
        *out_minute = m as i32;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_map_disabled_new() -> *mut MapDisabledTracker {
    Box::into_raw(Box::new(MapDisabledTracker::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_disabled_free(ptr: *mut MapDisabledTracker) {
    if mut_ptr_ok(ptr) {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_disabled_clear(ptr: *mut MapDisabledTracker) {
    if mut_ptr_ok(ptr) {
        unsafe { (*ptr).clear() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_disabled_sync_gui(
    ptr: *mut MapDisabledTracker,
    gui_ptr: isize,
) {
    if mut_ptr_ok(ptr) {
        unsafe { (*ptr).sync_gui(gui_ptr) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_disabled_set(
    ptr: *mut MapDisabledTracker,
    gui_ptr: isize,
    target: u32,
    disabled: u8,
) {
    if mut_ptr_ok(ptr) {
        unsafe { (*ptr).set_disabled(gui_ptr, target, disabled != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_map_disabled_is(
    ptr: *const MapDisabledTracker,
    area_id: u32,
) -> u8 {
    if !ptr_ok(ptr) {
        return 0;
    }
    u8::from(unsafe { (*ptr).is_disabled(area_id) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_tone_compute(
    px: *const u8,
    px_len: usize,
    w: i32,
    h: i32,
    bpp: i32,
    out: *mut TileToneF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = compute_tile_tone(unsafe { bytes_from_raw(px, px_len) }, w, h, bpp);
    unsafe { *out = res };
    res.known
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_tone_adaptive_cone(
    r: f32,
    g: f32,
    b: f32,
    luma: f32,
    dark_mode: u8,
    out: *mut AdaptiveConeF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = adaptive_cone_f32(r, g, b, luma, dark_mode != 0);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_tone_luma(r: f32, g: f32, b: f32) -> f32 {
    tone_luma_f32(r, g, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_tone_dark_mode_step(
    prev_dark: u8,
    initialized: u8,
    luma_milli: u16,
) -> u8 {
    u8::from(tone_dark_mode_step(
        prev_dark != 0,
        initialized != 0,
        luma_milli,
    ))
}

// ===========================================================================
// 3. UpdateService, UpdateManifest, UpdateNotice & SshSig
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_update_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    is_windows: u8,
) -> u8 {
    let mut svc = UpdateRustService {
        is_windows: is_windows != 0,
    };
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_update_os_channel(is_windows: u8) -> u8 {
    update_os_channel(is_windows != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_update_tls_allowed(is_linux: u8, any_libssl: u8) -> u8 {
    u8::from(update_tls_source_allowed(is_linux != 0, any_libssl != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_update_http_redirect(
    status: u16,
    hop: u8,
    target_is_https: u8,
    has_location: u8,
) -> u8 {
    update_http_redirect_decision(status, hop, target_is_https != 0, has_location != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_update_payload_size_ok(current_len: usize, chunk_len: usize) -> u8 {
    u8::from(update_payload_size_ok(current_len, chunk_len))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_update_notice_gate(
    consent: u8,
    sig_verified: u8,
    manifest_valid: u8,
    is_newer_than_running: u8,
    beyond_muted: u8,
    beyond_seen: u8,
) -> u8 {
    update_notice_gate(
        consent,
        sig_verified != 0,
        manifest_valid != 0,
        is_newer_than_running != 0,
        beyond_muted != 0,
        beyond_seen != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_update_beyond_mark(
    ver_ptr: *const u8,
    ver_len: usize,
    mark_ptr: *const u8,
    mark_len: usize,
) -> u8 {
    u8::from(update_version_beyond_mark(
        unsafe { bytes_from_raw(ver_ptr, ver_len) },
        unsafe { bytes_from_raw(mark_ptr, mark_len) },
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_update_key_match(
    pk32: *const u8,
    keys_flat: *const u8,
    key_count: usize,
) -> i32 {
    if pk32.is_null() || key_count == 0 || keys_flat.is_null() {
        return -1;
    }
    let Some(total_bytes) = key_count.checked_mul(32) else {
        return -1;
    };
    if total_bytes > isize::MAX as usize {
        return -1;
    }
    let mut pk = [0u8; 32];
    unsafe { core::ptr::copy_nonoverlapping(pk32, pk.as_mut_ptr(), 32) };
    let flat = unsafe { core::slice::from_raw_parts(keys_flat, total_bytes) };
    let mut keys = Vec::with_capacity(key_count);
    for chunk in flat.chunks_exact(32) {
        let mut arr = [0u8; 32];
        arr.copy_from_slice(chunk);
        keys.push(arr);
    }
    match update_key_match_index(&pk, &keys) {
        Some(idx) if idx <= i32::MAX as usize => idx as i32,
        _ => -1,
    }
}

/// Parse `allowed_signers` text into packed `[count:u32, (name_len:u32, name, pk32, blob_len:u32, blob)*]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_update_parse_signers(
    text_ptr: *const u8,
    text_len: usize,
    out_buf: *mut P15ByteBuf,
) -> usize {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let keys = parse_allowed_signers(unsafe { bytes_from_raw(text_ptr, text_len) });
    let mut packed = Vec::new();
    packed.extend_from_slice(&(keys.len() as u32).to_le_bytes());
    for k in &keys {
        packed.extend_from_slice(&(k.name.len() as u32).to_le_bytes());
        packed.extend_from_slice(&k.name);
        packed.extend_from_slice(&k.pubkey);
        packed.extend_from_slice(&(k.blob.len() as u32).to_le_bytes());
        packed.extend_from_slice(&k.blob);
    }
    let count = keys.len();
    unsafe { *out_buf = vec_to_buf(packed) };
    count
}

/// Unpack `[count:u32, (name_len:u32, name, pk32)*]` and verify an armored SSHSIG via `cx_host::services::update`.
/// Returns `0` on success (populating `out_signer`), or `err_code` (`1..=10`, populating optional `out_diag`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_sc_update_verify_sig(
    msg_ptr: *const u8,
    msg_len: usize,
    arm_ptr: *const u8,
    arm_len: usize,
    ns_ptr: *const u8,
    ns_len: usize,
    keys_packed_ptr: *const u8,
    keys_packed_len: usize,
    sha512_fn: usize,
    ed25519_fn: usize,
    out_signer: *mut P15ByteBuf,
    out_diag: *mut P15ByteBuf,
) -> u8 {
    if !mut_ptr_ok(out_signer) || !mut_ptr_ok(out_diag) {
        return 6;
    }
    unsafe {
        *out_signer = P15ByteBuf::default();
        *out_diag = P15ByteBuf::default();
    }
    let (Some(sha512), Some(ed_check)) = (
        unsafe { opt_fn::<Sha512Fn>(sha512_fn) },
        unsafe { opt_fn::<Ed25519CheckFn>(ed25519_fn) },
    ) else {
        return 6;
    };

    let packed = unsafe { bytes_from_raw(keys_packed_ptr, keys_packed_len) };
    let mut keys = Vec::new();
    if packed.len() >= 4 {
        let count = u32::from_le_bytes([packed[0], packed[1], packed[2], packed[3]]) as usize;
        let mut pos = 4usize;
        for _ in 0..count {
            if pos + 4 > packed.len() {
                break;
            }
            let nlen = u32::from_le_bytes([
                packed[pos],
                packed[pos + 1],
                packed[pos + 2],
                packed[pos + 3],
            ]) as usize;
            pos += 4;
            if pos.checked_add(nlen).and_then(|p| p.checked_add(32)).is_none_or(|e| e > packed.len()) {
                break;
            }
            let name = packed[pos..pos + nlen].to_vec();
            pos += nlen;
            let mut pubkey = [0u8; 32];
            pubkey.copy_from_slice(&packed[pos..pos + 32]);
            pos += 32;
            keys.push(TrustedReleaseKey {
                name,
                pubkey,
                blob: Vec::new(),
            });
        }
    }

    match verify_sshsig(
        unsafe { bytes_from_raw(msg_ptr, msg_len) },
        unsafe { bytes_from_raw(arm_ptr, arm_len) },
        unsafe { bytes_from_raw(ns_ptr, ns_len) },
        &keys,
        sha512,
        ed_check,
    ) {
        Ok(signer) => {
            unsafe { *out_signer = vec_to_buf(signer) };
            0
        }
        Err((err, diag)) => {
            unsafe { *out_diag = vec_to_buf(diag) };
            err
        }
    }
}

// ===========================================================================
// 4. SpellbookModel, SpellbookStore & SpellbookService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_spontaneous_uses(
    base_level: u8,
    meta: u8,
    owned_mask: u8,
    allowed_mask: u8,
    costs6: *const i8,
    min_ability10: *const u8,
    per_day10: *const u8,
) -> u8 {
    if costs6.is_null() || min_ability10.is_null() || per_day10.is_null() {
        return 0;
    }
    let mut costs = [0i8; 6];
    let mut met = [0u8; 10];
    let mut left = [0u8; 10];
    unsafe {
        core::ptr::copy_nonoverlapping(costs6, costs.as_mut_ptr(), 6);
        core::ptr::copy_nonoverlapping(min_ability10, met.as_mut_ptr(), 10);
        core::ptr::copy_nonoverlapping(per_day10, left.as_mut_ptr(), 10);
    }
    spell_spontaneous_uses(
        base_level,
        meta,
        owned_mask,
        allowed_mask,
        &costs,
        &met,
        &left,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_spell_uses_fallback(
    meta: u8,
    direct_uses: u8,
    spell_id: u32,
    master_id: u32,
    master_uses: u8,
) -> u8 {
    spell_uses_with_master_fallback(meta, direct_uses, spell_id, master_id, master_uses)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_best_subspell_relevance(
    target_kind: u8,
    parent_target_type: u16,
    parent_hostile: u8,
    sub_target_types: *const u16,
    sub_hostiles: *const u8,
    sub_len: usize,
) -> u8 {
    let (tt, ho) = if sub_len == 0 {
        (&[][..], &[][..])
    } else {
        let Some(t_slice) = (unsafe { slice_from_raw(sub_target_types, sub_len) }) else {
            return 0;
        };
        let Some(h_slice) = (unsafe { slice_from_raw(sub_hostiles, sub_len) }) else {
            return 0;
        };
        (t_slice, h_slice)
    };
    spell_best_subspell_relevance(target_kind, parent_target_type, parent_hostile != 0, tt, ho)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_spell_route_qb_drop(slot: i32, has_subspells: u8) -> u8 {
    spell_route_quickbar_drop(slot, has_subspells != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_safe_key(
    raw: *const u8,
    len: usize,
    max_len: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let dst = unsafe { bytes_from_raw_mut(out, out_cap) };
    spell_safe_key(unsafe { bytes_from_raw(raw, len) }, max_len, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_is_hex8(raw: *const u8, len: usize) -> u8 {
    u8::from(spell_is_hex8(unsafe { bytes_from_raw(raw, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_fnv1a_utf16(chars: *const u16, len: usize) -> u32 {
    let Some(slice) = (unsafe { slice_from_raw(chars, len) }) else {
        return 0;
    };
    spell_fnv1a_utf16(slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_decode_exclusions(
    raw: *const u8,
    len: usize,
    out: *mut u32,
    out_cap: usize,
) -> usize {
    let Some(dst) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    spell_decode_exclusions(unsafe { bytes_from_raw(raw, len) }, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_spell_encode_exclusions(
    ids: *const u32,
    len: usize,
    out_buf: *mut P15ByteBuf,
) -> usize {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(slice) = (unsafe { slice_from_raw(ids, len) }) else {
        unsafe { *out_buf = P15ByteBuf::default() };
        return 0;
    };
    let encoded = spell_encode_exclusions(slice);
    let n = encoded.len();
    unsafe { *out_buf = vec_to_buf(encoded) };
    n
}

// ===========================================================================
// 5. FpsOverlay, StreamingBar, HeldImage & NuiItems
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_fps_reset() {
    fps_reset();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_fps_tick(
    now_ticks: i64,
    freq: i64,
    out_fps: *mut f32,
    out_avg_ms: *mut f32,
    out_max_ms: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_fps) || !mut_ptr_ok(out_avg_ms) || !mut_ptr_ok(out_max_ms) {
        return 0;
    }
    match fps_tick(now_ticks, freq) {
        Some((fps, avg_ms, max_ms)) => {
            unsafe {
                *out_fps = fps;
                *out_avg_ms = avg_ms;
                *out_max_ms = max_ms;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_fps_accum_step(
    acc: *mut FpsAccumulator,
    dt_ticks: i64,
) -> u8 {
    if !mut_ptr_ok(acc) {
        return 0;
    }
    let st = unsafe { &mut *acc };
    if st.n >= cx_core::framework::service_closure::FPS_UPDATE_EVERY {
        st.n = 0;
    }
    if st.sum_ticks < 0 {
        st.sum_ticks = 0;
    }
    if st.max_ticks < 0 {
        st.max_ticks = 0;
    }
    u8::from(fps_accum_step(st, dt_ticks))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_fps_clamp_scale_milli(milli: i32) -> i32 {
    fps_clamp_scale_milli(milli)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_bar_step_f32(
    st: *mut StreamingBarF32,
    dt: f32,
    pending: i32,
) -> f32 {
    if !mut_ptr_ok(st) {
        return 1.0;
    }
    let bar = unsafe { &mut *st };
    streaming_bar_step_f32(bar, dt, pending);
    streaming_bar_fill_f32(bar.peak, pending)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_bar_fill_f32(peak: i32, pending: i32) -> f32 {
    streaming_bar_fill_f32(peak, pending)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_bar_step_ms(
    st: *mut StreamingBarState,
    dt_ms: i32,
    pending: i32,
) -> u16 {
    if !mut_ptr_ok(st) {
        return 1000;
    }
    let bar = unsafe { &mut *st };
    if bar.busy_ms < 0 {
        bar.busy_ms = 0;
    }
    if bar.idle_ms < 0 {
        bar.idle_ms = 0;
    }
    if bar.peak < 0 {
        bar.peak = 0;
    }
    streaming_bar_step_ms(bar, dt_ms, pending);
    streaming_bar_fill_milli(bar.peak, pending)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_held_parse_cursor(
    raw: *const u8,
    len: usize,
    out_refused: *mut u8,
) -> i32 {
    let (id, refused) = held_parse_cursor(unsafe { bytes_from_raw(raw, len) });
    if !out_refused.is_null() {
        unsafe { *out_refused = u8::from(refused) };
    }
    id
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_held_holds_cursor(active: u8, cursor_id: i32) -> u8 {
    u8::from(held_holds_cursor(active != 0, cursor_id))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_held_should_probe(
    probe_done: u8,
    drawn: i64,
    seen_drawn: i64,
    now_ms: i64,
    born_ms: i64,
) -> u8 {
    u8::from(held_should_probe(
        probe_done != 0,
        drawn,
        seen_drawn,
        now_ms,
        born_ms,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_held_transition(state: u8, event: u8, enabled: u8) -> u8 {
    held_overlay_transition(state, event, enabled != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sc_nui_items_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    menu_armed: u8,
    drag_armed: u8,
) -> u8 {
    let mut svc = NuiItemsRustService {
        menu_armed: menu_armed != 0,
        drag_armed: drag_armed != 0,
    };
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_nui_items_route_press(
    ready: u8,
    picks_count: i32,
    nui_enabled: u8,
    held_enabled: u8,
    drag_owns: u8,
    has_pick: u8,
) -> u8 {
    nui_items_route_press(
        ready != 0,
        picks_count,
        nui_enabled != 0,
        held_enabled != 0,
        drag_owns != 0,
        has_pick != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sc_nui_items_surface_mask(nui_enabled: u8) -> u8 {
    nui_items_active_mask(nui_enabled != 0)
}

// ===========================================================================
// Unit & Miri Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;
    use cx_core::framework::service_closure::{
        HELD_EV_CANCEL_PICK, HELD_EV_POLICY_SET, HELD_ST_SERVER, MAP_OBJECT_INVALID,
        NUI_PRESS_EMIT_PICK, SHAPE_SKULL, TIP_ACT_SUPPRESS, UPDATE_CONSENT_YES,
        UPDATE_GATE_PUBLISH_BADGE,
    };

    #[test]
    fn ffi_service_closure_end_to_end_and_null_safe() {
        unsafe {
            assert_eq!(
                cxrs_sc_stock_tooltip_init(ptr::null_mut(), ptr::null_mut(), StockTooltipCallbacks::default()),
                0
            );
            assert_eq!(cxrs_sc_update_init(ptr::null_mut(), ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_sc_nui_items_init(ptr::null_mut(), ptr::null_mut(), 1, 1), 0);
            assert_eq!(cxrs_sc_stock_tooltip_decide_show(1, 1, 1, 0, 1, 1), TIP_ACT_SUPPRESS);

            let mut lo = 0usize;
            let mut hi = 0usize;
            assert_eq!(cxrs_sc_stock_tooltip_trim_bound(b" hi ".as_ptr(), 4, &mut lo, &mut hi), 1);
            assert_eq!((lo, hi), (1, 3));

            let mut rr = [0u8; 16];
            let rlen = cxrs_sc_map_sanitize_resref(b" Ar_Crypt! ".as_ptr(), 11, rr.as_mut_ptr(), 16);
            assert_eq!(&rr[..rlen], b"ar_crypt");
            assert_eq!(cxrs_sc_map_parse_shape(b"skull".as_ptr(), 5), SHAPE_SKULL);

            let mut rgba = [0u8; 4];
            assert_eq!(cxrs_sc_map_parse_hex_color(b"#112233".as_ptr(), 7, rgba.as_mut_ptr()), 1);
            assert_eq!(rgba, [0x11, 0x22, 0x33, 0xFF]);

            let mut sec = 0u32;
            assert_eq!(cxrs_sc_map_parse_clock_hms(b"23:50".as_ptr(), 5, &mut sec), 1);
            assert_eq!(sec, 23 * 3600 + 50 * 60);

            let mut hh = 0i32;
            let mut mm = 0i32;
            assert_eq!(
                cxrs_sc_map_infer_server_clock(sec as f64, 100.0, 60.0, 115.0, &mut hh, &mut mm),
                1
            );
            assert_eq!((hh, mm), (0, 5));

            let tr = cxrs_sc_map_disabled_new();
            assert!(!tr.is_null());
            cxrs_sc_map_disabled_set(tr, 0x1000, 55, 1);
            assert_eq!(cxrs_sc_map_disabled_is(tr, 55), 1);
            assert_eq!(cxrs_sc_map_disabled_is(tr, 56), 0);
            cxrs_sc_map_disabled_set(tr, 0x1000, MAP_OBJECT_INVALID, 1);
            assert_eq!(cxrs_sc_map_disabled_is(tr, 56), 1);
            cxrs_sc_map_disabled_sync_gui(tr, 0x2000);
            assert_eq!(cxrs_sc_map_disabled_is(tr, 55), 0);
            cxrs_sc_map_disabled_free(tr);

            let px = [200u8, 210, 220, 255];
            let mut tone = TileToneF32::default();
            assert_eq!(cxrs_sc_tone_compute(px.as_ptr(), 4, 1, 1, 4, &mut tone), 1);
            assert!(tone.luma > 0.7);
            let mut cone = AdaptiveConeF32::default();
            assert_eq!(cxrs_sc_tone_adaptive_cone(tone.r, tone.g, tone.b, tone.luma, 1, &mut cone), 1);
            assert_eq!(cone.dark_mode, 1);

            assert_eq!(cxrs_sc_update_notice_gate(UPDATE_CONSENT_YES, 1, 1, 1, 1, 1), UPDATE_GATE_PUBLISH_BADGE);
            assert_eq!(cxrs_sc_update_beyond_mark(b"v0.14.0".as_ptr(), 7, b"".as_ptr(), 0), 1);

            let mut ex = [0u32; 8];
            let en = cxrs_sc_spell_decode_exclusions(b"9,2,9,5".as_ptr(), 7, ex.as_mut_ptr(), 8);
            assert_eq!(&ex[..en], &[2, 5, 9]);
            let mut enc = P15ByteBuf::default();
            let enc_len = cxrs_sc_spell_encode_exclusions(ex.as_ptr(), en, &mut enc);
            assert_eq!(enc_len, 5);
            assert_eq!(core::slice::from_raw_parts(enc.ptr, enc.len), b"2,5,9");
            cxrs_sc_buf_free(enc.ptr, enc.len, enc.cap);

            let mut bar = StreamingBarF32::default();
            for _ in 0..4 {
                let _ = cxrs_sc_bar_step_f32(&mut bar, 0.1, 40);
            }
            let fill = cxrs_sc_bar_step_f32(&mut bar, 0.1, 10);
            assert!((fill - 0.75).abs() < 1e-4);

            let mut refused = 0u8;
            assert_eq!(cxrs_sc_held_parse_cursor(b"none".as_ptr(), 4, &mut refused), -1);
            assert_eq!(refused, 0);
            assert_eq!(cxrs_sc_held_parse_cursor(b"999".as_ptr(), 3, &mut refused), 25);
            assert_eq!(refused, 1);
            assert_eq!(cxrs_sc_held_transition(HELD_ST_SERVER, HELD_EV_CANCEL_PICK, 1), HELD_ST_SERVER);
            assert_eq!(cxrs_sc_held_transition(0, HELD_EV_POLICY_SET, 1), HELD_ST_SERVER);
            assert_eq!(cxrs_sc_nui_items_route_press(1, 3, 1, 1, 0, 1), NUI_PRESS_EMIT_PICK);
        }
    }

    #[test]
    fn ffi_alignment_guards_reject_misaligned_pointers_under_miri() {
        let mut buf_a = MisalignedBuf::<128>::zeroed();
        let mut buf_b = MisalignedBuf::<128>::zeroed();
        let mut buf_c = MisalignedBuf::<128>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_sc_stock_tooltip_trim_bound(
                    b"abc".as_ptr(),
                    3,
                    buf_a.mut_ptr::<usize>(),
                    buf_b.mut_ptr::<usize>(),
                ),
                0
            );
            assert_eq!(
                cxrs_sc_map_parse_clock_hms(b"12:34".as_ptr(), 5, buf_a.mut_ptr::<u32>()),
                0
            );
            assert_eq!(
                cxrs_sc_map_infer_server_clock(
                    0.0,
                    0.0,
                    1.0,
                    10.0,
                    buf_a.mut_ptr::<i32>(),
                    buf_b.mut_ptr::<i32>(),
                ),
                0
            );
            assert_eq!(
                cxrs_sc_map_disabled_is(buf_a.ptr::<MapDisabledTracker>(), 1),
                0
            );
            cxrs_sc_map_disabled_clear(buf_a.mut_ptr::<MapDisabledTracker>());
            cxrs_sc_map_disabled_sync_gui(buf_a.mut_ptr::<MapDisabledTracker>(), 0x100);
            cxrs_sc_map_disabled_set(buf_a.mut_ptr::<MapDisabledTracker>(), 0x100, 1, 1);

            assert_eq!(
                cxrs_sc_tone_compute(b"1234".as_ptr(), 4, 1, 1, 4, buf_a.mut_ptr::<TileToneF32>()),
                0
            );
            assert_eq!(
                cxrs_sc_tone_adaptive_cone(0.5, 0.5, 0.5, 0.5, 0, buf_a.mut_ptr::<AdaptiveConeF32>()),
                0
            );
            assert_eq!(
                cxrs_sc_update_parse_signers(b"".as_ptr(), 0, buf_a.mut_ptr::<P15ByteBuf>()),
                0
            );
            assert_eq!(
                cxrs_sc_update_verify_sig(
                    b"".as_ptr(), 0, b"".as_ptr(), 0, b"".as_ptr(), 0, b"".as_ptr(), 0,
                    0, 0, buf_a.mut_ptr::<P15ByteBuf>(), buf_b.mut_ptr::<P15ByteBuf>(),
                ),
                6
            );
            assert_eq!(
                cxrs_sc_spell_best_subspell_relevance(
                    4, 2, 1, buf_a.ptr::<u16>(), b"\x01".as_ptr(), 1,
                ),
                0
            );
            assert_eq!(cxrs_sc_spell_fnv1a_utf16(buf_a.ptr::<u16>(), 4), 0);
            assert_eq!(
                cxrs_sc_spell_decode_exclusions(b"1,2".as_ptr(), 3, buf_a.mut_ptr::<u32>(), 4),
                0
            );
            assert_eq!(
                cxrs_sc_spell_encode_exclusions(buf_a.ptr::<u32>(), 2, buf_b.mut_ptr::<P15ByteBuf>()),
                0
            );
            assert_eq!(
                cxrs_sc_fps_tick(
                    100,
                    1000,
                    buf_a.mut_ptr::<f32>(),
                    buf_b.mut_ptr::<f32>(),
                    buf_c.mut_ptr::<f32>(),
                ),
                0
            );
            assert_eq!(cxrs_sc_fps_accum_step(buf_a.mut_ptr::<FpsAccumulator>(), 100), 0);
            assert_eq!(cxrs_sc_bar_step_f32(buf_a.mut_ptr::<StreamingBarF32>(), 0.1, 10), 1.0);
            assert_eq!(cxrs_sc_bar_step_ms(buf_a.mut_ptr::<StreamingBarState>(), 100, 10), 1000);
        }
    }
}
