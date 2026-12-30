//! Phase 14 Track 5 FFI exports:
//! - NUI tail hooks & pure cores (`KiwiOptimizeHook`, `NuiItemIcons`, `NuiModelVfx`, `HeldImageModel`, `HeldPicks`)
//! - Spellbook hooks (`SpellbookNative`)
//! - Workshop tileset guard hooks & formatter (`TilesetGuardService`)
//! - Panels pure cores (`PanelPulse`, `PanelStyle`, `PanelModel`, `PanelMarkup`, `PanelParser`, `PanelLayout`)

use alloc::vec::Vec;
use core::mem::{ManuallyDrop, size_of};

use cx_core::nui::card_fetch::{covers, next_timer};
use cx_core::nui::tails::{
    HeldModelState, ITEM_REF_LEN, LookData, VFX_MAX_ROWS, VfxRow, blend_over, decode_plt_layer,
    emit_tga_cropped, fnv1a_32, format_winning_source, is_vfx_all, model_ref_hash_u16, parse_look,
    parse_stand_in, parse_vfx_list, part_of_node, plan_vfx, plt_texel, vfx_problem, why_other,
};
use cx_core::services::panels::{
    PanelStyleData, align_shift, anchor_pos, cards_fetch, classify_icon_src, decode_style, encode_cards,
    encode_runs, encode_style, expand_subject, frame_edge_rects, glow_ring_alpha, glow_steps,
    is_weight_bytes, mix_rgba, name_ok_str, parse_cards_json, parse_markup, parse_style_json,
    pulse_alpha, snap_size, wants_native,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::nui::tails as nui_tails;
use cx_host::services::nui::tails::{ItemIconPrepareCb, ModelLoadedCb};
use cx_host::services::hud::spellbook_hooks::{self, VoidCb};
use cx_host::services::workshop::tileset_guard::{self, PresentMismatchCb};
use cx_host::services::world::class_feats;

use crate::host::services::with_ffi_host_ctx;
use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Owned Rust byte buffer returned across FFI; must be freed via `cxrs_p14_buf_free`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct P14ByteBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Default for P14ByteBuf {
    fn default() -> Self {
        Self {
            ptr: core::ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

fn vec_to_buf(v: Vec<u8>) -> P14ByteBuf {
    if v.capacity() == 0 {
        return P14ByteBuf::default();
    }
    let mut md = ManuallyDrop::new(v);
    P14ByteBuf {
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
unsafe fn utf8_or_empty<'a>(ptr: *const u8, len: usize) -> &'a str {
    core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }).unwrap_or("")
}

/// Checked immutable slice construction for FFI pointers: verifies non-null, alignment,
/// and `len * size_of::<T>() <= isize::MAX` before calling `from_raw_parts`.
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

/// Checked mutable slice construction for FFI pointers: verifies non-null, alignment,
/// and `len * size_of::<T>() <= isize::MAX` before calling `from_raw_parts_mut`.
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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p14_buf_free(ptr: *mut u8, len: usize, cap: usize) {
    if !ptr.is_null() && cap > 0 && len <= cap {
        unsafe { drop(Vec::from_raw_parts(ptr, len, cap)) };
    }
}

// ---------------------------------------------------------------------------
// 1. KiwiOptimizeHook
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_kiwi_optimize_add(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    thunk: isize,
) -> isize {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_tails::kiwi_optimize_add(ctx, thunk)) }
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 2. NuiItemIcons
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    prepare_cb: usize,
    model_loaded_cb: usize,
) -> u8 {
    let prep = unsafe { opt_fn::<ItemIconPrepareCb>(prepare_cb) };
    let loaded = unsafe { opt_fn::<ModelLoadedCb>(model_loaded_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_tails::item_icons_init(ctx, prep, loaded)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_set_pending(
    ref_ptr: *const u8,
    ref_len: usize,
    b64_ptr: *const u8,
    b64_len: usize,
) {
    let rr = unsafe { bytes_from_raw(ref_ptr, ref_len) };
    let b64 = unsafe { bytes_from_raw(b64_ptr, b64_len) };
    nui_tails::item_icons_set_pending(rr, b64);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_parse_look(
    ptr: *const u8,
    len: usize,
    out: *mut LookData,
) -> u8 {
    if out.is_null() {
        return 0;
    }
    let bytes = unsafe { bytes_from_raw(ptr, len) };
    let mut look = LookData::default();
    if parse_look(bytes, &mut look) {
        unsafe { *out = look };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_stand_in(
    ptr: *const u8,
    len: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap < ITEM_REF_LEN {
        return 0;
    }
    let cell = unsafe { bytes_from_raw(ptr, len) };
    let dst = unsafe { bytes_from_raw_mut(out, out_cap) };
    parse_stand_in(cell, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_blend(
    src: *const u32,
    dst: *mut u32,
    n: usize,
) {
    if n == 0 || src.is_null() || dst.is_null() || src == dst.cast_const() {
        return;
    }
    let Some(byte_len) = n.checked_mul(size_of::<u32>()) else {
        return;
    };
    if byte_len > isize::MAX as usize {
        return;
    }
    let s_addr = src as usize;
    let d_addr = dst as usize;
    let (Some(s_end), Some(d_end)) = (s_addr.checked_add(byte_len), d_addr.checked_add(byte_len)) else {
        return;
    };
    if s_addr < d_end && d_addr < s_end {
        return;
    }
    let (Some(s), Some(d)) = (
        unsafe { slice_from_raw(src, n) },
        unsafe { slice_from_raw_mut(dst, n) },
    ) else {
        return;
    };
    blend_over(s, d, n);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_emit_tga(
    canvas: *const u32,
    canvas_len: usize,
    w: usize,
    h: usize,
    cw: usize,
    ch: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if canvas.is_null() || out.is_null() || canvas_len == 0 || out_cap == 0 {
        return 0;
    }
    let (Some(c), Some(o)) = (
        unsafe { slice_from_raw(canvas, canvas_len) },
        unsafe { slice_from_raw_mut(out, out_cap) },
    ) else {
        return 0;
    };
    emit_tga_cropped(c, w, h, cw, ch, o)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_fnv1a(ptr: *const u8, len: usize) -> u32 {
    fnv1a_32(unsafe { bytes_from_raw(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_model_ref_hash(
    tga_hash: u32,
    key_u16: *const u16,
    key_len: usize,
) -> u32 {
    let slice = if key_len == 0 || key_u16.is_null() {
        &[]
    } else {
        let Some(s) = (unsafe { slice_from_raw(key_u16, key_len) }) else {
            return tga_hash;
        };
        s
    };
    model_ref_hash_u16(tga_hash, slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_item_icons_plt_texel(
    pal: *const u32,
    rows: usize,
    scheme: *const u16,
    first: usize,
    count: usize,
    index: u8,
    layer: u8,
) -> u32 {
    if pal.is_null() || scheme.is_null() || rows == 0 || count == 0 {
        return 0;
    }
    let Some(pal_len) = rows.checked_mul(256) else {
        return 0;
    };
    let Some(scheme_len) = first.checked_add(count) else {
        return 0;
    };
    let (Some(p_slice), Some(s_slice)) = (
        unsafe { slice_from_raw(pal, pal_len) },
        unsafe { slice_from_raw(scheme, scheme_len) },
    ) else {
        return 0;
    };
    plt_texel(p_slice, rows, s_slice, first, count, index, layer)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nui_item_icons_decode_plt_layer(
    pal: *const u32,
    rows: usize,
    scheme: *const u16,
    first: usize,
    count: usize,
    px: *const u8,
    dst: *mut u32,
    n: usize,
) {
    if n == 0 || dst.is_null() {
        return;
    }
    let Some(dst_slice) = (unsafe { slice_from_raw_mut(dst, n) }) else {
        return;
    };
    let Some(px_bytes) = n.checked_mul(2) else {
        dst_slice.fill(0);
        return;
    };
    let Some(px_slice) = (unsafe { slice_from_raw(px, px_bytes) }) else {
        dst_slice.fill(0);
        return;
    };
    let p_slice = if pal.is_null() || rows == 0 {
        &[]
    } else {
        match rows
            .checked_mul(256)
            .and_then(|len| unsafe { slice_from_raw(pal, len) })
        {
            Some(s) => s,
            None => &[],
        }
    };
    let s_slice = if scheme.is_null() || count == 0 {
        &[]
    } else {
        match first
            .checked_add(count)
            .and_then(|len| unsafe { slice_from_raw(scheme, len) })
        {
            Some(s) => s,
            None => &[],
        }
    };
    decode_plt_layer(p_slice, rows, s_slice, first, count, px_slice, dst_slice, n);
}

// ---------------------------------------------------------------------------
// 3. NuiModelVfx
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_sound_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_tails::vfx_sound_init(ctx)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_vfx_set_mute(mute: u8) {
    nui_tails::vfx_set_mute(mute != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_is_all(ptr: *const u8, len: usize) -> u8 {
    u8::from(is_vfx_all(unsafe { bytes_from_raw(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_part_of_node(ptr: *const u8, len: usize) -> u8 {
    part_of_node(unsafe { bytes_from_raw(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_plan(
    worn: *const VfxRow,
    worn_count: usize,
    seen: *const VfxRow,
    seen_count: usize,
) -> u8 {
    let w = if worn_count == 0 || worn.is_null() {
        &[]
    } else {
        let Some(slice) = (unsafe { slice_from_raw(worn, worn_count) }) else {
            return 0;
        };
        slice
    };
    let s = if seen_count == 0 || seen.is_null() {
        &[]
    } else {
        let Some(slice) = (unsafe { slice_from_raw(seen, seen_count) }) else {
            return 0;
        };
        slice
    };
    plan_vfx(w, w.len(), s, s.len())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_parse(
    ptr: *const u8,
    len: usize,
    out: *mut VfxRow,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap < VFX_MAX_ROWS {
        return 0;
    }
    let val = unsafe { bytes_from_raw(ptr, len) };
    let Some(dst) = (unsafe { slice_from_raw_mut(out, out_cap) }) else {
        return 0;
    };
    parse_vfx_list(val, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_vfx_problem(
    ptr: *const u8,
    len: usize,
    table_rows: i32,
    out_part: *mut P14ByteBuf,
    out_why: *mut P14ByteBuf,
) -> u8 {
    let val = unsafe { utf8_or_empty(ptr, len) };
    match vfx_problem(val, table_rows) {
        Some((part, why)) => {
            if !out_part.is_null() {
                unsafe { *out_part = vec_to_buf(part.into_bytes()) };
            }
            if !out_why.is_null() {
                unsafe { *out_why = vec_to_buf(why.into_bytes()) };
            }
            1
        }
        None => {
            if !out_part.is_null() {
                unsafe { *out_part = P14ByteBuf::default() };
            }
            if !out_why.is_null() {
                unsafe { *out_why = P14ByteBuf::default() };
            }
            0
        }
    }
}

// ---------------------------------------------------------------------------
// 4. HeldImageModel + HeldPicks
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_model_init(st: *mut HeldModelState) {
    if !st.is_null() {
        unsafe { *st = HeldModelState::new() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_model_stale(
    st: *const HeldModelState,
    epoch: i32,
    enabled: u8,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    u8::from(unsafe { (*st).stale(epoch, enabled != 0) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_model_why_other(
    ptr: *const u8,
    len: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let msg = why_other(unsafe { bytes_from_raw(ptr, len) }).as_bytes();
    if !out.is_null() && out_cap > 0 {
        let n = msg.len().min(out_cap);
        unsafe { core::ptr::copy_nonoverlapping(msg.as_ptr(), out, n) };
    }
    msg.len()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_held_model_update(
    st: *mut HeldModelState,
    epoch: i32,
    enabled: u8,
    has_value: u8,
    cur_ptr: *const u8,
    cur_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    drawn: i64,
    counting: u8,
    now_ms: i64,
    stamp: i32,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    let cur = unsafe { bytes_from_raw(cur_ptr, cur_len) };
    let val = unsafe { bytes_from_raw(val_ptr, val_len) };
    let changed = unsafe {
        (*st).update(
            epoch,
            enabled != 0,
            has_value != 0,
            cur,
            val,
            drawn,
            counting != 0,
            now_ms,
            stamp,
        )
    };
    u8::from(changed)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_held_model_pick(
    st: *mut HeldModelState,
    cur_ptr: *const u8,
    cur_len: usize,
    img_ptr: *const u8,
    img_len: usize,
    now_ms: i64,
    confirm_ms: i32,
    stamp: i32,
    drawn: i64,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    let cur = unsafe { bytes_from_raw(cur_ptr, cur_len) };
    let img = unsafe { bytes_from_raw(img_ptr, img_len) };
    u8::from(unsafe { (*st).pick(cur, img, now_ms, confirm_ms, stamp, drawn) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_model_carry(
    st: *mut HeldModelState,
    cur_ptr: *const u8,
    cur_len: usize,
    img_ptr: *const u8,
    img_len: usize,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    let cur = unsafe { bytes_from_raw(cur_ptr, cur_len) };
    let img = unsafe { bytes_from_raw(img_ptr, img_len) };
    u8::from(unsafe { (*st).carry(cur, img) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_model_release(st: *mut HeldModelState) -> u8 {
    if st.is_null() {
        return 0;
    }
    u8::from(unsafe { (*st).release() })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_held_picks_count() -> i32 {
    nui_tails::held_picks_count() as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_picks_set(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> u8 {
    let key = unsafe { utf8_or_empty(key_ptr, key_len) };
    let val = unsafe { utf8_or_empty(val_ptr, val_len) };
    nui_tails::held_picks_set(key, val)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_picks_release(
    fam_ptr: *const u8,
    fam_len: usize,
    pfx_ptr: *const u8,
    pfx_len: usize,
) {
    let fam = unsafe { utf8_or_empty(fam_ptr, fam_len) };
    let pfx = unsafe { utf8_or_empty(pfx_ptr, pfx_len) };
    nui_tails::held_picks_release(fam, pfx);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_held_picks_find(
    win_ptr: *const u8,
    win_len: usize,
    id_ptr: *const u8,
    id_len: usize,
    out_ptr: *mut u8,
    out_cap: usize,
) -> i32 {
    let id = unsafe { utf8_or_empty(id_ptr, id_len) };
    let out = unsafe { bytes_from_raw_mut(out_ptr, out_cap) };
    let window = unsafe { utf8_or_empty(win_ptr, win_len) };
    nui_tails::held_picks_find(window, id, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_held_picks_reset() {
    nui_tails::held_picks_reset();
}

// Fetched cards: which elements were asked for, and the pool slot of each card that answered.

#[inline]
fn slot_or_none(slot: Option<usize>) -> i32 {
    slot.map_or(-1, |s| s as i32)
}

/// `1` the first time the element is asked for, `0` from then on until it is forgotten.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_ask(
    win_ptr: *const u8,
    win_len: usize,
    id_ptr: *const u8,
    id_len: usize,
    row: i32,
    img_ptr: *const u8,
    img_len: usize,
) -> u8 {
    let window = unsafe { bytes_from_raw(win_ptr, win_len) };
    let id = unsafe { bytes_from_raw(id_ptr, id_len) };
    let image = unsafe { bytes_from_raw(img_ptr, img_len) };
    u8::from(nui_tails::card_fetch().lock().ask(window, id, row, image))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_answers(key_ptr: *const u8, key_len: usize) -> u8 {
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    u8::from(nui_tails::card_fetch().lock().answers(key))
}

/// `1` when the stand-in `stand` stands in for the card of `key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_covers(
    stand_ptr: *const u8,
    stand_len: usize,
    key_ptr: *const u8,
    key_len: usize,
) -> u8 {
    let stand = unsafe { bytes_from_raw(stand_ptr, stand_len) };
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    u8::from(covers(stand, key))
}

/// The slot to file the card of `key` under, whoever held it before, or `-1` when there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_put(key_ptr: *const u8, key_len: usize) -> i32 {
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    slot_or_none(nui_tails::card_fetch().lock().put(key))
}

/// The slot of the card held under `key`, or `-1`. Counts as a use of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_find(key_ptr: *const u8, key_len: usize) -> i32 {
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    slot_or_none(nui_tails::card_fetch().lock().find(key))
}

/// Drops the card unused the longest other than `keep`'s: its slot, or `-1` when there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_evict(keep_ptr: *const u8, keep_len: usize) -> i32 {
    let keep = unsafe { bytes_from_raw(keep_ptr, keep_len) };
    slot_or_none(nui_tails::card_fetch().lock().evict(keep))
}

/// Drops the card of `key` alone, its element still counted as asked: its slot, or `-1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_drop(key_ptr: *const u8, key_len: usize) -> i32 {
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    slot_or_none(nui_tails::card_fetch().lock().drop_key(key))
}

/// The first `{timer.<id>}` in `text` at or after byte `from`: writes the byte range of its id. `0` when there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_next_timer(
    text_ptr: *const u8,
    text_len: usize,
    from: usize,
    start: *mut u32,
    end: *mut u32,
) -> u8 {
    let Ok(text) = core::str::from_utf8(unsafe { bytes_from_raw(text_ptr, text_len) }) else {
        return 0;
    };
    match next_timer(text, from) {
        Some((s, e)) if !start.is_null() && !end.is_null() => {
            unsafe {
                *start = s as u32;
                *end = e as u32;
            }
            1
        }
        _ => 0,
    }
}

/// The server released a key, or with a `family` every key of it under a prefix. Clears `held[slot]` of each card that
/// goes with it and returns how many went; `held` has a byte for each of the pool's slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_card_fetch_release(
    fam_ptr: *const u8,
    fam_len: usize,
    key_ptr: *const u8,
    key_len: usize,
    held_ptr: *mut u8,
    held_len: usize,
) -> i32 {
    let family = unsafe { bytes_from_raw(fam_ptr, fam_len) };
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    let held = unsafe { bytes_from_raw_mut(held_ptr, held_len) };
    let mut gone = 0;
    let freed = |slot: usize| {
        gone += 1;
        if let Some(h) = held.get_mut(slot) {
            *h = 0;
        }
    };
    let mut pool = nui_tails::card_fetch().lock();
    if family.is_empty() {
        pool.release_key(key, freed);
    } else {
        pool.release_prefix(family, key, freed);
    }
    gone
}

/// `FETCH_NO`, `FETCH_YES` or `FETCH_BAD` for one card line.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cards_fetch(json_ptr: *const u8, json_len: usize) -> u8 {
    cards_fetch(unsafe { utf8_or_empty(json_ptr, json_len) })
}

// ---------------------------------------------------------------------------
// 5. Spellbook hooks
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spellbook_hooks_attach(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    on_toggle: usize,
    on_close_modals: usize,
    on_area_transition: usize,
) -> u8 {
    let cb_toggle = unsafe { opt_fn::<VoidCb>(on_toggle) };
    let cb_close = unsafe { opt_fn::<VoidCb>(on_close_modals) };
    let cb_area = unsafe { opt_fn::<VoidCb>(on_area_transition) };
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            spellbook_hooks::attach(ctx, cb_toggle, cb_close, cb_area)
        })
    }
    .map(u8::from)
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spellbook_call_orig_toggle(gui: isize) {
    spellbook_hooks::call_orig_toggle(gui);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_class_feats_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, class_feats::init) }
        .map(u8::from)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 6. TilesetGuard hooks & formatter
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tileset_guard_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    present_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<PresentMismatchCb>(present_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| tileset_guard::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tileset_guard_format_source(
    raw_ptr: *const u8,
    raw_len: usize,
    tsv_ptr: *const u8,
    tsv_len: usize,
    ts_ptr: *const u8,
    ts_len: usize,
    out: *mut P14ByteBuf,
) {
    if out.is_null() {
        return;
    }
    let raw = unsafe { utf8_or_empty(raw_ptr, raw_len) };
    let tsv = unsafe { utf8_or_empty(tsv_ptr, tsv_len) };
    let ts = unsafe { utf8_or_empty(ts_ptr, ts_len) };
    let s = format_winning_source(raw, tsv, ts);
    unsafe { *out = vec_to_buf(s.into_bytes()) };
}

// ---------------------------------------------------------------------------
// 7. Panels pure cores
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_pulse_alpha(ms: i64, min: f32, period_ms: f32, shape: u8) -> f32 {
    pulse_alpha(ms, min, period_ms, shape)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_style_wants_native(look: u8, player_native: u8) -> u8 {
    u8::from(wants_native(look, player_native != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_style_snap(sizes: *const f32, len: usize, v: f32) -> f32 {
    if sizes.is_null() || len == 0 {
        return v;
    }
    let Some(s) = (unsafe { slice_from_raw(sizes, len) }) else {
        return v;
    };
    snap_size(s, v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_limits_name_ok(ptr: *const u8, len: usize) -> u8 {
    u8::from(name_ok_str(unsafe { utf8_or_empty(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_markup_is_weight(ptr: *const u8, len: usize) -> u8 {
    u8::from(is_weight_bytes(unsafe { bytes_from_raw(ptr, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_markup_parse(
    text_ptr: *const u8,
    text_len: usize,
    sizes: *const f32,
    sizes_len: usize,
    out: *mut P14ByteBuf,
) -> u8 {
    if out.is_null() {
        return 0;
    }
    let text = unsafe { utf8_or_empty(text_ptr, text_len) };
    let default_sizes = [0.7f32, 0.85, 1.0, 1.15, 1.3, 1.6, 2.0];
    let sz_slice = if sizes.is_null() || sizes_len == 0 {
        &default_sizes[..]
    } else {
        let Some(s) = (unsafe { slice_from_raw(sizes, sizes_len) }) else {
            unsafe { *out = P14ByteBuf::default() };
            return 0;
        };
        s
    };
    match parse_markup(text, sz_slice) {
        Ok(runs) => {
            let mut wire = Vec::new();
            encode_runs(&runs, &mut wire);
            unsafe { *out = vec_to_buf(wire) };
            1
        }
        Err(err) => {
            unsafe { *out = vec_to_buf(err.into_bytes()) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_parse_style(
    json_ptr: *const u8,
    json_len: usize,
    out: *mut P14ByteBuf,
) -> u8 {
    if out.is_null() {
        return 0;
    }
    let json = unsafe { utf8_or_empty(json_ptr, json_len) };
    match parse_style_json(json) {
        Ok(st) => {
            let mut wire = Vec::new();
            encode_style(&st, &mut wire);
            unsafe { *out = vec_to_buf(wire) };
            1
        }
        Err(err) => {
            unsafe { *out = vec_to_buf(err.into_bytes()) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_parse_cards(
    json_ptr: *const u8,
    json_len: usize,
    style_wire_ptr: *const u8,
    style_wire_len: usize,
    out: *mut P14ByteBuf,
) -> u8 {
    if out.is_null() {
        return 0;
    }
    let json = unsafe { utf8_or_empty(json_ptr, json_len) };
    let base = if style_wire_ptr.is_null() || style_wire_len == 0 {
        PanelStyleData::default()
    } else {
        let sw = unsafe { bytes_from_raw(style_wire_ptr, style_wire_len) };
        decode_style(sw).unwrap_or_default()
    };
    match parse_cards_json(json, &base) {
        Ok(cards) => {
            let mut wire = Vec::new();
            encode_cards(&cards, &mut wire);
            unsafe { *out = vec_to_buf(wire) };
            1
        }
        Err(err) => {
            unsafe { *out = vec_to_buf(err.into_bytes()) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_layout_mix(a: u32, b: u32, t: f32) -> u32 {
    mix_rgba(a, b, t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_layout_anchor_pos(
    pw: f32,
    ph: f32,
    iw: f32,
    ih: f32,
    at: u8,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = anchor_pos(pw, ph, iw, ih, at);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_layout_glow_steps(spread: f32, scale: f32, step: f32) -> i32 {
    glow_steps(spread, scale, step)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_layout_glow_alpha(
    a0: u32,
    n: i32,
    steps: i32,
    falloff: f32,
    glow_alpha: f32,
) -> u32 {
    glow_ring_alpha(a0, n, steps, falloff, glow_alpha)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panel_layout_align_shift(align: i32, w: f32, width: f32) -> f32 {
    align_shift(align, w, width)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_panel_layout_frame_rects(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    scale: f32,
    sides_ptr: *const u8,
    sides_len: usize,
    out_rects: *mut f32,
    out_cap: usize,
) -> i32 {
    if out_rects.is_null() || out_cap < 16 || !out_rects.is_aligned() {
        return 0;
    }
    let Some(dst) = (unsafe { slice_from_raw_mut(out_rects, out_cap) }) else {
        return 0;
    };
    let sides = unsafe { bytes_from_raw(sides_ptr, sides_len) };
    let (n, rects) = frame_edge_rects(x0, y0, x1, y1, width, scale, sides);
    for (i, r) in rects.iter().take(n).enumerate() {
        for (j, &val) in r.iter().enumerate() {
            dst[i * 4 + j] = val;
        }
    }
    n as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_layout_classify_icon(
    src_ptr: *const u8,
    src_len: usize,
    out_oid: *mut u32,
) -> u8 {
    let (kind, oid) = classify_icon_src(unsafe { bytes_from_raw(src_ptr, src_len) });
    if !out_oid.is_null() {
        unsafe { *out_oid = oid };
    }
    kind
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panel_layout_expand(
    text_ptr: *const u8,
    text_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    stack_ptr: *const u8,
    stack_len: usize,
    out: *mut P14ByteBuf,
) {
    if out.is_null() {
        return;
    }
    let text = unsafe { utf8_or_empty(text_ptr, text_len) };
    let name = unsafe { utf8_or_empty(name_ptr, name_len) };
    let stack = unsafe { utf8_or_empty(stack_ptr, stack_len) };
    let expanded = expand_subject(text, name, stack);
    unsafe { *out = vec_to_buf(expanded.into_bytes()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn abi_layouts_match_csharp() {
        assert_eq!(size_of::<HeldModelState>(), 56);
        assert_eq!(offset_of!(HeldModelState, grace_ms), 0);
        assert_eq!(offset_of!(HeldModelState, kind), 4);
        assert_eq!(offset_of!(HeldModelState, pending), 5);
        assert_eq!(offset_of!(HeldModelState, carried), 6);
        assert_eq!(offset_of!(HeldModelState, enabled), 7);
        assert_eq!(offset_of!(HeldModelState, oid), 8);
        assert_eq!(offset_of!(HeldModelState, epoch), 12);
        assert_eq!(offset_of!(HeldModelState, pick_stamp), 16);
        assert_eq!(offset_of!(HeldModelState, drawn), 24);
        assert_eq!(offset_of!(HeldModelState, drawn_at), 32);
        assert_eq!(offset_of!(HeldModelState, pick_at), 40);
        assert_eq!(offset_of!(HeldModelState, confirm_ms), 48);

        assert_eq!(size_of::<VfxRow>(), 16);
        assert_eq!(offset_of!(VfxRow, transform), 0);
        assert_eq!(offset_of!(VfxRow, row), 8);
        assert_eq!(offset_of!(VfxRow, part), 10);

        assert_eq!(size_of::<LookData>(), 164);
        assert_eq!(offset_of!(LookData, base_item), 0);
        assert_eq!(offset_of!(LookData, gender), 4);
        assert_eq!(offset_of!(LookData, visual_effect), 5);
        assert_eq!(offset_of!(LookData, models), 6);
        assert_eq!(offset_of!(LookData, colors), 44);
        assert_eq!(offset_of!(LookData, part_colors), 50);
    }

    #[test]
    fn ffi_null_safety_and_roundtrips() {
        unsafe {
            assert_eq!(cxrs_nui_kiwi_optimize_add(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_nui_item_icons_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);
            assert_eq!(cxrs_nui_vfx_sound_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_spellbook_hooks_attach(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0), 0);
            assert_eq!(cxrs_tileset_guard_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_class_feats_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_nui_item_icons_parse_look(core::ptr::null(), 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_held_model_stale(core::ptr::null(), 0, 1), 0);
            assert_eq!(cxrs_held_model_release(core::ptr::null_mut()), 0);

            // HeldModelState FFI roundtrip
            let mut st = HeldModelState::new();
            cxrs_held_model_init(&mut st);
            assert_eq!(cxrs_held_model_stale(&st, 0, 1), 1);
            let val = b"iit_belt";
            assert_eq!(
                cxrs_held_model_update(&mut st, 1, 1, 1, core::ptr::null(), 0, val.as_ptr(), val.len(), 10, 1, 1000, 0),
                1
            );
            assert_eq!(st.kind, 1);
            assert_eq!(cxrs_held_model_release(&mut st), 1);
            assert_eq!(st.kind, 0);

            // Panel parser FFI roundtrip + buffer free
            let json = br#"{"width":320,"blocks":[{"type":"text","text":"<b>Hi</b>"}]}"#;
            let mut buf = P14ByteBuf::default();
            assert_eq!(
                cxrs_panel_parse_cards(json.as_ptr(), json.len(), core::ptr::null(), 0, &mut buf),
                1
            );
            assert!(!buf.ptr.is_null() && buf.len > 0);
            cxrs_p14_buf_free(buf.ptr, buf.len, buf.cap);

            // Tileset source formatting FFI roundtrip + buffer free
            let raw = b"OVERRIDE:";
            let ts = b"tno01";
            let mut fmt_buf = P14ByteBuf::default();
            cxrs_tileset_guard_format_source(
                raw.as_ptr(),
                raw.len(),
                core::ptr::null(),
                0,
                ts.as_ptr(),
                ts.len(),
                &mut fmt_buf,
            );
            let got = core::str::from_utf8(core::slice::from_raw_parts(fmt_buf.ptr, fmt_buf.len)).unwrap();
            assert_eq!(got, "Local override/ (tno01.set)");
            cxrs_p14_buf_free(fmt_buf.ptr, fmt_buf.len, fmt_buf.cap);

            // Blend aliasing guard + PLT bulk decode + frame_rects out_cap guard
            let mut overlap = [0xff0000ffu32, 0x8000ff00, 0x80123456];
            let base = overlap.as_mut_ptr();
            cxrs_nui_item_icons_blend(base.cast_const(), base, 3);
            cxrs_nui_item_icons_blend(base.cast_const(), base.add(1), 2);
            assert_eq!(overlap, [0xff0000ffu32, 0x8000ff00, 0x80123456]);

            let mut pal = alloc::vec![0u32; 2 * 256];
            pal[256 + 5] = 0xff112233;
            let scheme = [0u16, 1];
            let px = [5u8, 1, 5, 9];
            let mut decoded = [0xDEAD_BEEFu32; 2];
            cxrs_nui_item_icons_decode_plt_layer(
                pal.as_ptr(),
                2,
                scheme.as_ptr(),
                0,
                2,
                px.as_ptr(),
                decoded.as_mut_ptr(),
                2,
            );
            assert_eq!(decoded, [0xff112233, 0]);

            let mut rects = [0.0f32; 16];
            let sides = b"trbl";
            assert_eq!(
                cxrs_panel_layout_frame_rects(0.0, 0.0, 100.0, 50.0, 2.0, 1.0, sides.as_ptr(), sides.len(), rects.as_mut_ptr(), 15),
                0
            );
            assert_eq!(
                cxrs_panel_layout_frame_rects(0.0, 0.0, 100.0, 50.0, 2.0, 1.0, sides.as_ptr(), sides.len(), rects.as_mut_ptr(), 16),
                4
            );
        }
    }
}
