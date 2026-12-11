//! Phase 15 Slice 4 FFI exports: UI Chrome, Theme, Palettes, Color Tokens, and Skin/Nine-Slice geometry.

use core::mem::size_of;

use cx_core::ui_chrome_core::{
    ChromeFillRect, InlineTokenParse, NineSliceBorders, ParsedPaletteLine, ROLE_COUNT,
    ShadowBoundsI32, ShadowStrip, SkinQuad, alpha_to_byte, alpha_visible, apply_palette_slot,
    apply_role_alpha, bevel_plan, build_builtin_palette, build_native_palette,
    builtin_preset_index, clamp_label_len, clamp_nine_slice_borders, close_inset_f32,
    decode_engine_text_needs_change, decode_engine_text_u16, drop_shadow_bounds_i32,
    drop_shadow_plan, flat_button_roles, flat_scrollbar_thumb, flat_tab_roles, format_hex_color,
    format_palette_role_line, is_server_content_kind, is_valid_palette_id, is_valid_resref_len,
    native_bar_width, native_button_part, native_scrollbar_arrow, native_scrollbar_thumb_tint,
    native_thumb_rect, native_white_tint, nine_slice_plan, nui_role_rgba, pack_rgba,
    palette_scan_key, parse_at_role_name, parse_hex_color, parse_inline_token_u16,
    parse_palette_line, parse_role_name, pen_current_rgb, press_offset, raw_inline_token_len_u16,
    rgb_to_floats, rgba_to_floats, same_visual_palettes, scale_alpha, skin_aspect,
    skin_border_scale, skin_crop_in_bounds, skin_cut_uvs, step_pen_stack, strip_palette_prefix,
    unpack_rgba,
};

use crate::bytes_from_raw;

#[inline]
fn ranges_overlap(a_start: usize, a_bytes: usize, b_start: usize, b_bytes: usize) -> bool {
    if a_bytes == 0 || b_bytes == 0 {
        return false;
    }
    let Some(a_end) = a_start.checked_add(a_bytes) else {
        return true;
    };
    let Some(b_end) = b_start.checked_add(b_bytes) else {
        return true;
    };
    a_start < b_end && b_start < a_end
}

// ---------------------------------------------------------------------------
// 1. Color packing, alpha scaling, and hex encoding/decoding
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    pack_rgba(r, g, b, a)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_unpack_rgba(
    c: u32,
    out_r: *mut u8,
    out_g: *mut u8,
    out_b: *mut u8,
    out_a: *mut u8,
) {
    let (r, g, b, a) = unpack_rgba(c);
    if !out_r.is_null() {
        unsafe { *out_r = r };
    }
    if !out_g.is_null() {
        unsafe { *out_g = g };
    }
    if !out_b.is_null() {
        unsafe { *out_b = b };
    }
    if !out_a.is_null() {
        unsafe { *out_a = a };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_scale_alpha(a: u8, ra: u8) -> u8 {
    scale_alpha(a, ra)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_apply_role_alpha(role_rgba: u32, a: u8) -> u32 {
    apply_role_alpha(role_rgba, a)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_alpha_to_byte(alpha: f32) -> u8 {
    alpha_to_byte(alpha)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_alpha_visible(alpha: f32) -> u8 {
    u8::from(alpha_visible(alpha))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_rgba_to_floats(rgba: u32, out_rgba: *mut f32) -> u8 {
    if out_rgba.is_null() || !out_rgba.is_aligned() {
        return 0;
    }
    let (r, g, b, a) = rgba_to_floats(rgba);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_rgba, 4) };
    dst[0] = r;
    dst[1] = g;
    dst[2] = b;
    dst[3] = a;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_rgb_to_floats(rgb: u32, out_rgb: *mut f32) -> u8 {
    if out_rgb.is_null() || !out_rgb.is_aligned() {
        return 0;
    }
    let (r, g, b) = rgb_to_floats(rgb);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_rgb, 3) };
    dst[0] = r;
    dst[1] = g;
    dst[2] = b;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_parse_hex(
    ptr: *const u8,
    len: i32,
    out_rgba: *mut u32,
) -> u8 {
    if !out_rgba.is_null() && !out_rgba.is_aligned() {
        return 0;
    }
    if len <= 0 || ptr.is_null() {
        if !out_rgba.is_null() {
            unsafe { *out_rgba = 0 };
        }
        return 0;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    match parse_hex_color(s) {
        Some(c) => {
            if !out_rgba.is_null() {
                unsafe { *out_rgba = c };
            }
            1
        }
        None => {
            if !out_rgba.is_null() {
                unsafe { *out_rgba = 0 };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_format_hex(rgba: u32, out_buf: *mut u8, cap: i32) -> i32 {
    if out_buf.is_null() || cap < 9 {
        return 0;
    }
    let mut tmp = [0u8; 9];
    let n = format_hex_color(rgba, &mut tmp);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_buf, n) };
    dst.copy_from_slice(&tmp[..n]);
    n as i32
}

// ---------------------------------------------------------------------------
// 2. ColorTokens (UTF-16)
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_raw_inline_token_len(
    ptr: *const u16,
    len: i32,
    idx: i32,
) -> i32 {
    if len <= 0 || idx < 0 || idx >= len || ptr.is_null() || !ptr.is_aligned() {
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(ptr, n) };
    raw_inline_token_len_u16(s, idx as usize) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_parse_inline_token(
    ptr: *const u16,
    len: i32,
    idx: i32,
    has_cp: u8,
    cp_table: *const i32,
    out: *mut InlineTokenParse,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if len <= 0 || idx < 0 || idx >= len || ptr.is_null() || !ptr.is_aligned() {
        unsafe { *out = InlineTokenParse::default() };
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        unsafe { *out = InlineTokenParse::default() };
        return 0;
    }
    let zero_cp = [0i32; 128];
    let (use_cp, cp_ref): (bool, &[i32; 128]) = if has_cp != 0 {
        if cp_table.is_null() || !cp_table.is_aligned() {
            unsafe { *out = InlineTokenParse::default() };
            return 0;
        }
        let cp_slice = unsafe { core::slice::from_raw_parts(cp_table, 128) };
        let cp_arr: &[i32; 128] = cp_slice.try_into().unwrap();
        (true, cp_arr)
    } else {
        (false, &zero_cp)
    };
    let s = unsafe { core::slice::from_raw_parts(ptr, n) };
    let res = parse_inline_token_u16(s, idx as usize, use_cp, cp_ref);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_step_pen_stack(
    stack: *mut u32,
    cap: i32,
    depth_io: *mut i32,
    open: u8,
    rgb: u32,
) -> u8 {
    if cap < 0 || depth_io.is_null() || !depth_io.is_aligned() {
        return 0;
    }
    let c = cap as usize;
    if c > 0 {
        if stack.is_null() || !stack.is_aligned() || c > (isize::MAX as usize) / size_of::<u32>() {
            return 0;
        }
        if ranges_overlap(
            stack.addr(),
            c * size_of::<u32>(),
            depth_io.addr(),
            size_of::<i32>(),
        ) {
            return 0;
        }
    }
    let cur_depth = unsafe { *depth_io };
    if cur_depth < 0 || (cur_depth as usize) > c {
        return 0;
    }
    let mut d = cur_depth as usize;
    let slice = if c == 0 {
        &mut [][..]
    } else {
        unsafe { core::slice::from_raw_parts_mut(stack, c) }
    };
    step_pen_stack(slice, &mut d, open != 0, rgb);
    unsafe { *depth_io = d as i32 };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_pen_current_rgb(
    stack: *const u32,
    cap: i32,
    depth: i32,
    base_rgb: u32,
) -> u32 {
    if cap <= 0 || depth <= 0 || depth > cap || stack.is_null() || !stack.is_aligned() {
        return base_rgb;
    }
    let c = cap as usize;
    if c > (isize::MAX as usize) / size_of::<u32>() {
        return base_rgb;
    }
    let slice = unsafe { core::slice::from_raw_parts(stack, c) };
    pen_current_rgb(slice, depth as usize, base_rgb)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_decode_engine_text_needs(
    raw: *const u16,
    len: i32,
    cp_map: *const u16,
) -> u8 {
    if len <= 0
        || raw.is_null()
        || !raw.is_aligned()
        || cp_map.is_null()
        || !cp_map.is_aligned()
    {
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(raw, n) };
    let map_slice = unsafe { core::slice::from_raw_parts(cp_map, 128) };
    let map_arr: &[u16; 128] = map_slice.try_into().unwrap();
    u8::from(decode_engine_text_needs_change(s, map_arr))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_decode_engine_text(
    raw: *const u16,
    len: i32,
    cp_map: *const u16,
    out: *mut u16,
) -> u8 {
    if len <= 0
        || raw.is_null()
        || !raw.is_aligned()
        || cp_map.is_null()
        || !cp_map.is_aligned()
        || out.is_null()
        || !out.is_aligned()
    {
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        return 0;
    }
    let bytes = n * size_of::<u16>();
    let map_bytes = 128 * size_of::<u16>();
    if ranges_overlap(raw.addr(), bytes, out.addr(), bytes)
        || ranges_overlap(cp_map.addr(), map_bytes, out.addr(), bytes)
    {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(raw, n) };
    let map_slice = unsafe { core::slice::from_raw_parts(cp_map, 128) };
    let map_arr: &[u16; 128] = map_slice.try_into().unwrap();
    let dst = unsafe { core::slice::from_raw_parts_mut(out, n) };
    u8::from(decode_engine_text_u16(s, map_arr, dst))
}

// ---------------------------------------------------------------------------
// 3. Palette, PaletteText, PaletteShare, Theme
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_valid_palette_id(ptr: *const u8, len: i32) -> u8 {
    if len <= 0 || ptr.is_null() {
        return 0;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    u8::from(is_valid_palette_id(s))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_valid_resref_len(len: i32) -> u8 {
    if len <= 0 {
        return 0;
    }
    u8::from(is_valid_resref_len(len as usize))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_strip_palette_prefix(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return -1;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    strip_palette_prefix(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_palette_scan_key(content_edge: i64, in_module: u8) -> i64 {
    if !(-4_000_000_000_000_000_000i64..=4_000_000_000_000_000_000i64).contains(&content_edge) {
        return content_edge.wrapping_mul(2).wrapping_add(i64::from(in_module != 0));
    }
    palette_scan_key(content_edge, in_module != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_is_server_content_kind(kind: i32) -> u8 {
    u8::from(is_server_content_kind(kind))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_parse_role_name(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return -1;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    parse_role_name(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_parse_at_role_name(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return -1;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    parse_at_role_name(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_parse_palette_line(
    ptr: *const u8,
    len: i32,
    out: *mut ParsedPaletteLine,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if len < 0 || (len > 0 && ptr.is_null()) {
        unsafe { *out = ParsedPaletteLine::default() };
        return 0;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    unsafe { *out = parse_palette_line(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_format_palette_role_line(
    role_idx: i32,
    rgba: u32,
    out_buf: *mut u8,
    cap: i32,
) -> i32 {
    if role_idx < 0 || (role_idx as usize) >= ROLE_COUNT || out_buf.is_null() || cap < 32 {
        return 0;
    }
    let dst = unsafe { core::slice::from_raw_parts_mut(out_buf, cap as usize) };
    format_palette_role_line(role_idx as usize, rgba, dst) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_clamp_label_len(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    clamp_label_len(len as usize) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_apply_palette_slot(
    palette: *mut u32,
    len: i32,
    role_idx: i32,
    rgba: u32,
) -> u8 {
    if palette.is_null()
        || !palette.is_aligned()
        || len != ROLE_COUNT as i32
        || role_idx < 0
    {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(palette, ROLE_COUNT) };
    let arr: &mut [u32; ROLE_COUNT] = slice.try_into().unwrap();
    u8::from(apply_palette_slot(arr, role_idx as usize, rgba))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_builtin_preset_index(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return -1;
    }
    let s = unsafe { bytes_from_raw(ptr, len as usize) };
    builtin_preset_index(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_build_builtin_palette(
    preset_idx: i32,
    out_rgba: *mut u32,
    len: i32,
) -> u8 {
    if preset_idx < 0 || out_rgba.is_null() || !out_rgba.is_aligned() || len != ROLE_COUNT as i32 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_rgba, ROLE_COUNT) };
    let arr: &mut [u32; ROLE_COUNT] = slice.try_into().unwrap();
    u8::from(build_builtin_palette(preset_idx as usize, arr))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_build_native_palette(out_rgba: *mut u32, len: i32) -> u8 {
    if out_rgba.is_null() || !out_rgba.is_aligned() || len != ROLE_COUNT as i32 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_rgba, ROLE_COUNT) };
    let arr: &mut [u32; ROLE_COUNT] = slice.try_into().unwrap();
    build_native_palette(arr);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_nui_role_rgba(role_idx: i32, a: u8) -> u32 {
    if role_idx < 0 {
        return a as u32;
    }
    nui_role_rgba(role_idx as usize, a)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_same_visual_palettes(
    native_a: u8,
    a: *const u32,
    len_a: i32,
    native_b: u8,
    b: *const u32,
    len_b: i32,
) -> u8 {
    if len_a < 0 || len_b < 0 || len_a != len_b {
        return 0;
    }
    let n = len_a as usize;
    if n == 0 {
        return u8::from(native_a == native_b);
    }
    if a.is_null()
        || b.is_null()
        || !a.is_aligned()
        || !b.is_aligned()
        || n > (isize::MAX as usize) / size_of::<u32>()
    {
        return 0;
    }
    let sa = unsafe { core::slice::from_raw_parts(a, n) };
    let sb = unsafe { core::slice::from_raw_parts(b, n) };
    u8::from(same_visual_palettes(native_a != 0, sa, native_b != 0, sb))
}

// ---------------------------------------------------------------------------
// 4. Skin / Nine-Slice / NativeChrome / PanelChrome / UiChrome
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_clamp_nine_slice(
    rect_w: i32,
    rect_h: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    out: *mut NineSliceBorders,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let rw = rect_w.clamp(0, 65_536);
    let rh = rect_h.clamp(0, 65_536);
    let cl = l.min(65_536);
    let ct = t.min(65_536);
    let cr = r.min(65_536);
    let cb = b.min(65_536);
    unsafe { *out = clamp_nine_slice_borders(rw, rh, cl, ct, cr, cb) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_skin_crop_in_bounds(
    tex_w: i32,
    tex_h: i32,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
) -> u8 {
    u8::from(skin_crop_in_bounds(tex_w, tex_h, src_x, src_y, src_w, src_h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_skin_border_scale(border_scale: f32, game_ui_scale: f32) -> f32 {
    skin_border_scale(border_scale, game_ui_scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_skin_aspect(
    tex_w: i32,
    tex_h: i32,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
) -> f32 {
    skin_aspect(tex_w, tex_h, src_x, src_y, src_w, src_h)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_uichrome_nine_slice_plan(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    tw: i32,
    th: i32,
    l: i32,
    t: i32,
    r: i32,
    bt: i32,
    scale: f32,
    out_quads: *mut SkinQuad,
    cap: i32,
) -> i32 {
    if out_quads.is_null() || !out_quads.is_aligned() || cap < 9 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_quads, 9) };
    let arr: &mut [SkinQuad; 9] = slice.try_into().unwrap();
    nine_slice_plan(x0, y0, x1, y1, tw, th, l, t, r, bt, scale, arr) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_skin_cut_uvs(
    tex_w: f32,
    tex_h: f32,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
    out_uvs: *mut f32,
) -> u8 {
    if out_uvs.is_null() || !out_uvs.is_aligned() {
        return 0;
    }
    let (u0, u1, v_top, v_span) = skin_cut_uvs(tex_w, tex_h, src_x, src_y, src_w, src_h);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_uvs, 4) };
    dst[0] = u0;
    dst[1] = u1;
    dst[2] = v_top;
    dst[3] = v_span;
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_native_bar_width(scale: f32) -> f32 {
    native_bar_width(scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_native_white_tint(alpha: f32) -> u32 {
    native_white_tint(alpha)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_native_scrollbar_thumb_tint(hot: u8, alpha: f32) -> u32 {
    native_scrollbar_thumb_tint(hot != 0, alpha)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_uichrome_native_thumb_rect(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    top: f32,
    view: f32,
    total: f32,
    out_rect: *mut f32,
) -> u8 {
    if out_rect.is_null() || !out_rect.is_aligned() {
        return 0;
    }
    let (ok, tx0, ty0, tx1, ty1) = native_thumb_rect(x0, y0, x1, y1, top, view, total);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_rect, 4) };
    dst[0] = tx0;
    dst[1] = ty0;
    dst[2] = tx1;
    dst[3] = ty1;
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_native_scrollbar_arrow(y0: f32, y1: f32, w: f32, py: f32) -> i32 {
    native_scrollbar_arrow(y0, y1, w, py)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_press_offset(pressed: u8, scale: f32) -> f32 {
    press_offset(pressed != 0, scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_close_inset(x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    close_inset_f32(x0, y0, x1, y1)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uichrome_native_button_part(active: u8, hot: u8, pressed: u8) -> i32 {
    native_button_part(active != 0, hot != 0, pressed != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_flat_button_roles(
    active: u8,
    hot: u8,
    danger: u8,
    pressed: u8,
    out_bg: *mut u8,
    out_bd: *mut u8,
) {
    let (bg, bd) = flat_button_roles(active != 0, hot != 0, danger != 0, pressed != 0);
    if !out_bg.is_null() {
        unsafe { *out_bg = bg };
    }
    if !out_bd.is_null() {
        unsafe { *out_bd = bd };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_flat_tab_roles(
    active: u8,
    hot: u8,
    pressed: u8,
    out_bg: *mut u8,
    out_bd: *mut u8,
) {
    let (bg, bd) = flat_tab_roles(active != 0, hot != 0, pressed != 0);
    if !out_bg.is_null() {
        unsafe { *out_bg = bg };
    }
    if !out_bd.is_null() {
        unsafe { *out_bd = bd };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_flat_scrollbar_thumb(
    y0: f32,
    y1: f32,
    top: f32,
    view: f32,
    total: f32,
    out_ty0: *mut f32,
    out_ty1: *mut f32,
) -> u8 {
    if (!out_ty0.is_null() && !out_ty0.is_aligned()) || (!out_ty1.is_null() && !out_ty1.is_aligned())
    {
        return 0;
    }
    let (ok, ty0, ty1) = flat_scrollbar_thumb(y0, y1, top, view, total);
    if !out_ty0.is_null() {
        unsafe { *out_ty0 = ty0 };
    }
    if !out_ty1.is_null() {
        unsafe { *out_ty1 = ty1 };
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uichrome_bevel_plan(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    raised: u8,
    alpha: f32,
    out_rects: *mut ChromeFillRect,
    cap: i32,
) -> i32 {
    if out_rects.is_null() || !out_rects.is_aligned() || cap < 4 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_rects, 4) };
    let arr: &mut [ChromeFillRect; 4] = slice.try_into().unwrap();
    bevel_plan(x0, y0, x1, y1, raised != 0, alpha, arr) as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_uichrome_drop_shadow_plan(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    clamp_right: f32,
    clamp_bottom: f32,
    alpha: f32,
    spread: f32,
    metrics_scale: f32,
    out_strips: *mut ShadowStrip,
    cap: i32,
) -> i32 {
    if out_strips.is_null() || !out_strips.is_aligned() || cap < 3 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_strips, 3) };
    let arr: &mut [ShadowStrip; 3] = slice.try_into().unwrap();
    drop_shadow_plan(
        x0,
        y0,
        x1,
        y1,
        clamp_right,
        clamp_bottom,
        alpha,
        spread,
        metrics_scale,
        arr,
    ) as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_uichrome_drop_shadow_bounds_i32(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    spread: i32,
    clamp_r: i32,
    clamp_b: i32,
    out: *mut ShadowBoundsI32,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let cx0 = x0.clamp(-1_000_000, 1_000_000);
    let cy0 = y0.clamp(-1_000_000, 1_000_000);
    let cx1 = x1.clamp(cx0, 1_000_000);
    let cy1 = y1.clamp(cy0, 1_000_000);
    let cs = spread.clamp(0, 10_000);
    let cr = clamp_r.clamp(cx1, 2_000_000);
    let cb = clamp_b.clamp(cy1, 2_000_000);
    unsafe { *out = drop_shadow_bounds_i32(cx0, cy0, cx1, cy1, cs, cr, cb) };
    1
}

// ---------------------------------------------------------------------------
// Miri-clean unit tests (ABI layout, null/overlap/alignment guards, roundtrips)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::mem::offset_of;
    use core::ptr;
    use cx_core::ui_chrome_core::{PAL_LINE_ROLE, ROLE_ACCENT, ROLE_WARN};

    #[test]
    fn ui_chrome_p15_abi_layouts_match_csharp() {
        assert_eq!(size_of::<InlineTokenParse>(), 12);
        assert_eq!(offset_of!(InlineTokenParse, len), 0);
        assert_eq!(offset_of!(InlineTokenParse, rgb), 4);
        assert_eq!(offset_of!(InlineTokenParse, open), 8);
        assert_eq!(offset_of!(InlineTokenParse, needs_map), 9);

        assert_eq!(size_of::<ParsedPaletteLine>(), 28);
        assert_eq!(offset_of!(ParsedPaletteLine, kind), 0);
        assert_eq!(offset_of!(ParsedPaletteLine, role_idx), 4);
        assert_eq!(offset_of!(ParsedPaletteLine, rgba), 8);
        assert_eq!(offset_of!(ParsedPaletteLine, key_start), 12);
        assert_eq!(offset_of!(ParsedPaletteLine, key_end), 16);
        assert_eq!(offset_of!(ParsedPaletteLine, val_start), 20);
        assert_eq!(offset_of!(ParsedPaletteLine, val_end), 24);

        assert_eq!(size_of::<NineSliceBorders>(), 24);
        assert_eq!(offset_of!(NineSliceBorders, l), 0);
        assert_eq!(offset_of!(NineSliceBorders, inner_w), 16);
        assert_eq!(offset_of!(NineSliceBorders, inner_h), 20);

        assert_eq!(size_of::<ShadowBoundsI32>(), 16);
        assert_eq!(offset_of!(ShadowBoundsI32, lead), 0);
        assert_eq!(offset_of!(ShadowBoundsI32, has_right), 12);
        assert_eq!(offset_of!(ShadowBoundsI32, has_bottom), 13);
        assert_eq!(offset_of!(ShadowBoundsI32, has_corner), 14);

        assert_eq!(size_of::<SkinQuad>(), 32);
        assert_eq!(offset_of!(SkinQuad, u0), 16);
        assert_eq!(offset_of!(SkinQuad, v1), 28);

        assert_eq!(size_of::<ChromeFillRect>(), 24);
        assert_eq!(offset_of!(ChromeFillRect, rgb), 16);
        assert_eq!(offset_of!(ChromeFillRect, alpha), 20);

        assert_eq!(size_of::<ShadowStrip>(), 32);
        assert_eq!(offset_of!(ShadowStrip, tl_a), 16);
        assert_eq!(offset_of!(ShadowStrip, bl_a), 28);
    }

    #[test]
    fn ui_chrome_p15_ffi_roundtrips_and_null_safety() {
        unsafe {
            assert_eq!(cxrs_uichrome_pack_rgba(0x11, 0x22, 0x33, 0x44), 0x1122_3344);
            let (mut r, mut g, mut b, mut a) = (0u8, 0u8, 0u8, 0u8);
            cxrs_uichrome_unpack_rgba(0x1122_3344, &mut r, &mut g, &mut b, &mut a);
            assert_eq!((r, g, b, a), (0x11, 0x22, 0x33, 0x44));
            cxrs_uichrome_unpack_rgba(0x1122_3344, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut());

            let mut hex_out = [0u8; 9];
            let hlen = cxrs_uichrome_format_hex(0x1122_33FF, hex_out.as_mut_ptr(), 9);
            assert_eq!(hlen, 7);
            assert_eq!(&hex_out[..7], b"#112233");
            let mut parsed_rgba = 0u32;
            assert_eq!(cxrs_uichrome_parse_hex(hex_out.as_ptr(), hlen, &mut parsed_rgba), 1);
            assert_eq!(parsed_rgba, 0x1122_33FF);
            assert_eq!(cxrs_uichrome_parse_hex(ptr::null(), 0, &mut parsed_rgba), 0);
            assert_eq!(cxrs_uichrome_format_hex(0x1122_33FF, ptr::null_mut(), 9), 0);

            // Inline color token parse + pen stack
            let tok: alloc::vec::Vec<u16> = "<c\u{00ff}B|>Hi</c>".encode_utf16().collect();
            let mut tp = InlineTokenParse::default();
            assert_eq!(cxrs_uichrome_parse_inline_token(tok.as_ptr(), tok.len() as i32, 0, 0, ptr::null(), &mut tp), 1);
            assert_eq!((tp.len, tp.open, tp.rgb), (6, 1, 0xFF427C));
            assert_eq!(cxrs_uichrome_raw_inline_token_len(tok.as_ptr(), tok.len() as i32, 8), 4);
            assert_eq!(cxrs_uichrome_raw_inline_token_len(ptr::null(), 0, 0), 0);

            let mut stack = [0u32; 4];
            let mut depth = 0i32;
            assert_eq!(cxrs_uichrome_step_pen_stack(stack.as_mut_ptr(), 4, &mut depth, 1, 0xABCDEF), 1);
            assert_eq!(depth, 1);
            assert_eq!(cxrs_uichrome_pen_current_rgb(stack.as_ptr(), 4, depth, 0x111111), 0xABCDEF);
            assert_eq!(cxrs_uichrome_step_pen_stack(stack.as_mut_ptr(), 4, &mut depth, 0, 0), 1);
            assert_eq!(cxrs_uichrome_pen_current_rgb(stack.as_ptr(), 4, depth, 0x111111), 0x111111);

            // Built-in palette + PaletteText line format/parse roundtrip
            let mut pal = [0u32; ROLE_COUNT];
            assert_eq!(cxrs_uichrome_build_builtin_palette(0, pal.as_mut_ptr(), ROLE_COUNT as i32), 1);
            assert_eq!(pal[ROLE_ACCENT], 0x3357_85FF);
            assert_eq!(cxrs_uichrome_apply_palette_slot(pal.as_mut_ptr(), ROLE_COUNT as i32, ROLE_WARN as i32, 0x1234_5680), 1);
            let mut line_buf = [0u8; 32];
            let ln = cxrs_uichrome_format_palette_role_line(ROLE_WARN as i32, 0x1234_5680, line_buf.as_mut_ptr(), 32);
            assert!(ln > 0);
            let mut pl = ParsedPaletteLine::default();
            assert_eq!(cxrs_uichrome_parse_palette_line(line_buf.as_ptr(), ln, &mut pl), 1);
            assert_eq!((pl.kind, pl.role_idx, pl.rgba), (PAL_LINE_ROLE, ROLE_WARN as i32, 0x1234_5680));

            // Nine-slice, bevel, shadow, scrollbar
            let mut quads = [SkinQuad::default(); 9];
            assert_eq!(cxrs_uichrome_nine_slice_plan(0.0, 0.0, 100.0, 50.0, 64, 32, 4, 4, 4, 4, 2.0, quads.as_mut_ptr(), 9), 9);
            let mut bevels = [ChromeFillRect::default(); 4];
            assert_eq!(cxrs_uichrome_bevel_plan(0.0, 0.0, 50.0, 50.0, 1, 1.0, bevels.as_mut_ptr(), 4), 4);
            let mut strips = [ShadowStrip::default(); 3];
            assert_eq!(cxrs_uichrome_drop_shadow_plan(0.0, 0.0, 50.0, 50.0, 200.0, 200.0, 1.0, 0.0, 1.0, strips.as_mut_ptr(), 3), 3);
            let mut rect = [0.0f32; 4];
            assert_eq!(cxrs_uichrome_native_thumb_rect(0.0, 0.0, 18.0, 236.0, 0.0, 100.0, 200.0, rect.as_mut_ptr()), 1);
            assert_eq!(rect, [4.0, 20.0, 14.0, 116.0]);
        }
    }

    #[test]
    fn ui_chrome_p15_ffi_alignment_and_overlap_guards() {
        unsafe {
            let mut mis = MisalignedBuf::<512>::zeroed();
            let mis_const = MisalignedBuf::<512>::zeroed();

            // Float & u32 scalar/array alignment guards
            assert_eq!(cxrs_uichrome_rgba_to_floats(0x1122_3344, mis.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_uichrome_rgb_to_floats(0x112233, mis.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_uichrome_parse_hex(b"#112233".as_ptr(), 7, mis.mut_ptr::<u32>()), 0);

            // UTF-16 & cp_table alignment guards
            let valid_u16 = [b'<' as u16, b'/' as u16, b'c' as u16, b'>' as u16];
            let valid_cp_map = [0u16; 128];
            let mut valid_out_u16 = [0u16; 4];
            let mut tp = InlineTokenParse::default();
            assert_eq!(cxrs_uichrome_raw_inline_token_len(mis_const.ptr::<u16>(), 4, 0), 0);
            assert_eq!(cxrs_uichrome_parse_inline_token(mis_const.ptr::<u16>(), 4, 0, 0, ptr::null(), &mut tp), 0);
            assert_eq!(cxrs_uichrome_parse_inline_token(valid_u16.as_ptr(), 4, 0, 1, mis_const.ptr::<i32>(), &mut tp), 0);
            assert_eq!(cxrs_uichrome_parse_inline_token(valid_u16.as_ptr(), 4, 0, 0, ptr::null(), mis.mut_ptr::<InlineTokenParse>()), 0);
            assert_eq!(cxrs_uichrome_decode_engine_text_needs(mis_const.ptr::<u16>(), 4, valid_cp_map.as_ptr()), 0);
            assert_eq!(cxrs_uichrome_decode_engine_text_needs(valid_u16.as_ptr(), 4, mis_const.ptr::<u16>()), 0);
            assert_eq!(cxrs_uichrome_decode_engine_text(mis_const.ptr::<u16>(), 4, valid_cp_map.as_ptr(), valid_out_u16.as_mut_ptr()), 0);
            assert_eq!(cxrs_uichrome_decode_engine_text(valid_u16.as_ptr(), 4, mis_const.ptr::<u16>(), valid_out_u16.as_mut_ptr()), 0);
            assert_eq!(cxrs_uichrome_decode_engine_text(valid_u16.as_ptr(), 4, valid_cp_map.as_ptr(), mis.mut_ptr::<u16>()), 0);

            // Overlap guard on decode_engine_text (raw aliasing out)
            let mut aliased = [0x0080u16, 0x0081, 0x0082, 0x0083];
            assert_eq!(cxrs_uichrome_decode_engine_text(aliased.as_ptr(), 4, valid_cp_map.as_ptr(), aliased.as_mut_ptr()), 0);

            // Pen stack alignment + overlap guards
            let mut stack = [0u32; 4];
            let mut depth = 0i32;
            assert_eq!(cxrs_uichrome_step_pen_stack(mis.mut_ptr::<u32>(), 4, &mut depth, 1, 0xFF), 0);
            assert_eq!(cxrs_uichrome_step_pen_stack(stack.as_mut_ptr(), 4, mis.mut_ptr::<i32>(), 1, 0xFF), 0);
            assert_eq!(cxrs_uichrome_step_pen_stack(stack.as_mut_ptr(), 4, stack.as_mut_ptr().cast::<i32>(), 1, 0xFF), 0);
            assert_eq!(cxrs_uichrome_pen_current_rgb(mis_const.ptr::<u32>(), 4, 1, 0x123456), 0x123456);

            // Palette & Theme struct/array alignment guards
            let valid_pal = [0u32; ROLE_COUNT];
            assert_eq!(cxrs_uichrome_parse_palette_line(b"tx=#ffffff".as_ptr(), 10, mis.mut_ptr::<ParsedPaletteLine>()), 0);
            assert_eq!(cxrs_uichrome_apply_palette_slot(mis.mut_ptr::<u32>(), ROLE_COUNT as i32, 0, 0), 0);
            assert_eq!(cxrs_uichrome_build_builtin_palette(0, mis.mut_ptr::<u32>(), ROLE_COUNT as i32), 0);
            assert_eq!(cxrs_uichrome_build_native_palette(mis.mut_ptr::<u32>(), ROLE_COUNT as i32), 0);
            assert_eq!(cxrs_uichrome_same_visual_palettes(0, mis_const.ptr::<u32>(), ROLE_COUNT as i32, 0, valid_pal.as_ptr(), ROLE_COUNT as i32), 0);
            assert_eq!(cxrs_uichrome_same_visual_palettes(0, valid_pal.as_ptr(), ROLE_COUNT as i32, 0, mis_const.ptr::<u32>(), ROLE_COUNT as i32), 0);

            // Skin / Nine-Slice / Chrome struct alignment guards
            assert_eq!(cxrs_uichrome_clamp_nine_slice(10, 10, 4, 4, 4, 4, mis.mut_ptr::<NineSliceBorders>()), 0);
            assert_eq!(cxrs_uichrome_nine_slice_plan(0.0, 0.0, 100.0, 50.0, 64, 32, 4, 4, 4, 4, 1.0, mis.mut_ptr::<SkinQuad>(), 9), 0);
            assert_eq!(cxrs_uichrome_skin_cut_uvs(16.0, 16.0, 0, 0, 8, 8, mis.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_uichrome_native_thumb_rect(0.0, 0.0, 18.0, 236.0, 0.0, 100.0, 200.0, mis.mut_ptr::<f32>()), 0);
            let mut f0 = 0.0f32;
            assert_eq!(cxrs_uichrome_flat_scrollbar_thumb(0.0, 100.0, 0.0, 50.0, 100.0, mis.mut_ptr::<f32>(), &mut f0), 0);
            assert_eq!(cxrs_uichrome_flat_scrollbar_thumb(0.0, 100.0, 0.0, 50.0, 100.0, &mut f0, mis.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_uichrome_bevel_plan(0.0, 0.0, 50.0, 50.0, 1, 1.0, mis.mut_ptr::<ChromeFillRect>(), 4), 0);
            assert_eq!(cxrs_uichrome_drop_shadow_plan(0.0, 0.0, 50.0, 50.0, 200.0, 200.0, 1.0, 0.0, 1.0, mis.mut_ptr::<ShadowStrip>(), 3), 0);
            assert_eq!(cxrs_uichrome_drop_shadow_bounds_i32(0, 0, 50, 50, 6, 200, 200, mis.mut_ptr::<ShadowBoundsI32>()), 0);
        }
    }
}
