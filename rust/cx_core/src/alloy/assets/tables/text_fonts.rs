//! Verus-verified pure domain logic for `TextFontBake`, `TextFontLoad`, `TextFonts`,
//! `TextMarkup`, and `TextQuads` (complementing `crate::alloy::db::text_slots`).

use crate::math::{abs_f32, floor_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if b >= b'A' && b <= b'Z' { (b + 32) as u8 } else { b }),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

// ===========================================================================
// 1. TextFontLoad Termination-Verified Pow2 / CropWidth / Atlas Sizing
// ===========================================================================

/// Packed glyph index filling TTF font slot `slot`: slot 0 takes `'|'` (124), else `slot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        slot == 0 ==> r == TEXT_TTF_CARET_SOURCE,
        slot != 0 ==> r == slot,
))]
pub const fn text_ttf_slot_source(slot: i32) -> i32 {
    if slot == 0 { TEXT_TTF_CARET_SOURCE } else { slot }
}

/// First power of two `>= v` in `1..=TEXT_MAX_POW2_I32` (`TextFontLoad.NextPow2`).
/// **Fixes C# `TextFontLoad.cs:78-84` INFINITE LOOP** when `v < 0` or `v > 0x4000_0000`
/// (in C#, `p *= 2` overflowed to `0`, then `(uint)0 < (uint)v` stayed true forever!).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= TEXT_MAX_POW2_I32,
        v < 2 ==> r == 1,
        (2 <= v && v <= TEXT_MAX_POW2_I32) ==> r >= v,
        v > TEXT_MAX_POW2_I32 ==> r == TEXT_MAX_POW2_I32,
))]
pub fn text_next_pow2(v: i32) -> i32 {
    if v < 2 {
        return 1;
    }
    if v >= TEXT_MAX_POW2_I32 {
        return TEXT_MAX_POW2_I32;
    }
    let mut p: i32 = 1;
    let mut step: u32 = 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1i32 << 0u32) == 1i32) by (bit_vector);
    }
    while p < v && step < 30 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= p && p <= TEXT_MAX_POW2_I32,
                step <= 30,
                v < TEXT_MAX_POW2_I32,
                p < TEXT_MAX_POW2_I32 ==> p <= (1i32 << step),
                p == (1i32 << step),
            ]);
            verus_builtin::decreases(30u32 - step);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((1i32 << step) * 2 == (1i32 << (step + 1u32)) && (1i32 << (step + 1u32)) <= 1_073_741_824i32)
                by (bit_vector)
                requires step < 30u32;
        }
        p = p * 2;
        step += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1i32 << 30u32) == 1_073_741_824i32) by (bit_vector);
    }
    p
}

/// Crop packed atlas width while `max_x1 < width >> (s + 1)` (`TextFontLoad.CropWidth`).
/// **Fixes C# `TextFontLoad.cs:89-94` INFINITE LOOP** when `max_x1 < 0` or `s + 1 >= 32`
/// (C# `width >> (s + 1)` masks shift count by `& 31`, wrapping `s + 1 == 32` back to `>> 0`!).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        width <= 0 ==> r == 0,
        width > 0 ==> (1 <= r && r <= width),
))]
pub fn text_crop_width(width: i32, max_x1: i32) -> i32 {
    if width <= 0 {
        return 0;
    }
    let bound = if max_x1 < 0 { 0 } else { max_x1 };
    let mut cur: i32 = width;
    while cur > 1 && bound < (cur / 2) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cur && cur <= width,
                bound >= 0,
            ]);
            verus_builtin::decreases(cur);
        });
        cur = cur / 2;
    }
    cur
}

/// Fold power-of-two atlas dimensions into multiple rows when `width > max_width` (`TextFontLoad.FitAtlasSize`).
/// **Fixes C# `TextFontLoad.cs:58-74` non-finite/negative `pixel_size` or `glyphs <= 0` -> infinite loop!**
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_fit_atlas_size(pixel_size: f32, glyphs: i32, max_width: i32) -> AtlasSizeResult {
    if !pixel_size.is_finite()
        || pixel_size <= 0.0
        || pixel_size > 4096.0
        || glyphs <= 0
        || glyphs > 65_536
        || max_width <= 0
    {
        return AtlasSizeResult {
            width: 0,
            height: 0,
            ok: 0,
            _pad: [0; 3],
        };
    }
    let h_in = (pixel_size as i64).saturating_add(6).clamp(1, TEXT_MAX_POW2_I32 as i64) as i32;
    let w_in = ((glyphs as i64) * 3 + 3 + ((glyphs as f32) * pixel_size) as i64)
        .clamp(1, TEXT_MAX_POW2_I32 as i64) as i32;
    let mut w = text_next_pow2(w_in);
    let mut h = text_next_pow2(h_in);
    let cap = if max_width > TEXT_MAX_POW2_I32 {
        TEXT_MAX_POW2_I32
    } else {
        max_width
    };
    while w > cap && h < cap && w > 1 && h <= TEXT_MAX_POW2_I32 / 2 {
        w >>= 1;
        h <<= 1;
    }
    AtlasSizeResult {
        width: w,
        height: h,
        ok: 1,
        _pad: [0; 3],
    }
}

/// Parse a font name (`"ttf <resref<=31> <pointSize>"` vs bitmap font name, `TextFontLoad.ParseName`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.is_ttf == 0 || out.is_ttf == 1,
        out.resref_start <= name.len(),
        out.resref_len <= name.len() - out.resref_start,
        out.is_ttf == 1 ==> out.resref_len <= TEXT_FONT_RESREF_MAX,
))]
pub fn text_parse_font_name(name: &[u8]) -> FontNameParse {
    let bitmap = FontNameParse {
        resref_start: 0,
        resref_len: name.len(),
        point_size: 0,
        is_ttf: 0,
        _pad: [0; 3],
    };
    let n = name.len();
    // Token 0: must be exact "ttf".
    let mut p: usize = 0;
    while p < n && name[p] == b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= n && n == name.len(),
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    let t0s = p;
    while p < n && name[p] != b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t0s <= p && p <= n && n == name.len(),
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    if p - t0s != 3 || name[t0s] != b't' || name[t0s + 1] != b't' || name[t0s + 2] != b'f' {
        return bitmap;
    }
    // Token 1: resref.
    while p < n && name[p] == b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= n && n == name.len(),
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    let t1s = p;
    while p < n && name[p] != b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t1s <= p && p <= n && n == name.len(),
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    let t1_len = p - t1s;
    if t1_len == 0 {
        return bitmap;
    }
    // Token 2: signed integer point size.
    while p < n && name[p] == b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= n && n == name.len(),
                t1s + t1_len <= n,
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    let t2s = p;
    while p < n && name[p] != b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t2s <= p && p <= n && n == name.len(),
                t1s + t1_len <= n,
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
            ]);
            verus_builtin::decreases(n - p);
        });
        p += 1;
    }
    let t2e = p;
    if t2s == t2e {
        return bitmap;
    }
    let mut k = t2s;
    let mut neg = false;
    if name[k] == b'-' {
        neg = true;
        k += 1;
    } else if name[k] == b'+' {
        k += 1;
    }
    if k == t2e {
        return bitmap;
    }
    let mut acc: i64 = 0;
    while k < t2e {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t2s <= k && k <= t2e && t2e <= n && n == name.len(),
                t1s + t1_len <= n,
                bitmap.is_ttf == 0 && bitmap.resref_start == 0 && bitmap.resref_len == n,
                0 <= acc && acc <= 2_147_483_648i64,
                !neg ==> acc <= 2_147_483_647i64,
            ]);
            verus_builtin::decreases(t2e - k);
        });
        let b = name[k];
        if b < b'0' || b > b'9' {
            return bitmap;
        }
        let d = (b - b'0') as i64;
        if acc > 214_748_364i64 {
            return bitmap;
        }
        acc = acc * 10 + d;
        if neg {
            if acc > 2_147_483_648i64 {
                return bitmap;
            }
        } else if acc > 2_147_483_647i64 {
            return bitmap;
        }
        k += 1;
    }
    let pt = if neg { (-acc) as i32 } else { acc as i32 };
    let resref_len = if t1_len > TEXT_FONT_RESREF_MAX {
        TEXT_FONT_RESREF_MAX
    } else {
        t1_len
    };
    FontNameParse {
        resref_start: t1s,
        resref_len,
        point_size: pt,
        is_ttf: 1,
        _pad: [0; 3],
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (buf.len() == lit.len()),
))]
fn eq_icase_full(buf: &[u8], lit: &[u8]) -> bool {
    if buf.len() != lit.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < lit.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([k <= lit.len(), buf.len() == lit.len()]);
            verus_builtin::decreases(lit.len() - k);
        });
        if ascii_lower(buf[k]) != lit[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// `CTlkTable::RemapFontName` (`TextFonts.Remap`, `TextFonts.cs:68-76`):
/// case-SENSITIVE `"ttf"` prefix -> keep; case-insensitive legacy remaps -> galahad/default/dialog_large.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= FONT_REMAP_DIALOG_LARGE,
        (name.len() >= 3 && name[0] == b't' && name[1] == b't' && name[2] == b'f') ==> r == FONT_REMAP_KEEP_TTF,
))]
pub fn text_remap_font_name(name: &[u8], large_dialog: bool) -> u8 {
    if name.len() >= 3 && name[0] == b't' && name[1] == b't' && name[2] == b'f' {
        return FONT_REMAP_KEEP_TTF;
    }
    if eq_icase_full(name, b"fnt_galahad14") {
        return FONT_REMAP_GALAHAD;
    }
    if eq_icase_full(name, b"fnt_console") {
        return FONT_REMAP_DEFAULT;
    }
    if eq_icase_full(name, b"fnt_floaty_smal") {
        return if large_dialog {
            FONT_REMAP_DIALOG_LARGE
        } else {
            FONT_REMAP_DEFAULT
        };
    }
    FONT_REMAP_DEFAULT
}

/// Compute per-glyph UV + bearing coordinates (`TextFontLoad.GlyphCoords`, `TextFontLoad.cs:105-116`).
/// **Fixes C# div-by-zero** when `width <= 0 || height <= 0`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_glyph_coords(
    x0: u16,
    y0: u16,
    x1: u16,
    y1: u16,
    xoff: f32,
    yoff: f32,
    xadvance: f32,
    yoff2: f32,
    width: i32,
    height: i32,
    baseline: i32,
    pixel_size: f32,
) -> GlyphCoordsResult {
    if width <= 0
        || height <= 0
        || !xoff.is_finite()
        || !yoff.is_finite()
        || !xadvance.is_finite()
        || !yoff2.is_finite()
        || !pixel_size.is_finite()
    {
        return GlyphCoordsResult::default();
    }
    let w = width as f32;
    let h = height as f32;
    let b = baseline as f32;
    GlyphCoordsResult {
        ul_u: ((x0 as f32) - 0.5) / w,
        ul_v: ((y0 as f32) - (yoff + b - 0.5)) / h,
        ul_z: (xoff - 0.5) / w,
        lr_u: ((x1 as f32) + 1.5) / w,
        lr_v: (pixel_size - b - yoff2 + 0.5 + (y1 as f32)) / h,
        lr_z: xadvance / w,
        ok: 1,
        _pad: [0; 3],
    }
}

/// Top/bottom halo trim texels (`TextFontLoad.GlyphTrim`, `TextFontLoad.cs:122-129`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_glyph_trim(y0: u16, y1: u16, height: i32, ul_v: f32, lr_v: f32) -> GlyphTrimResult {
    if height <= 0 || !ul_v.is_finite() || !lr_v.is_finite() {
        return GlyphTrimResult::default();
    }
    const HALO: f32 = 1.0;
    let pad = (TEXT_ATLAS_PADDING as f32) - HALO;
    let top = ul_v * (height as f32);
    let bottom = lr_v * (height as f32);
    let t = (y0 as f32) - pad - top;
    let b = bottom - ((y1 as f32) + pad);
    GlyphTrimResult {
        top_texels: if t > 0.0 && t.is_finite() { t } else { 0.0 },
        bot_texels: if b > 0.0 && b.is_finite() { b } else { 0.0 },
    }
}

/// `CAuroraTTFTexture::EnhanceCharacter` (`TextFontLoad.Enhance`, `TextFontLoad.cs:135-165`).
/// **Fixes C# OOB and byte-cast wraparound** on invalid `index`/`width` or out-of-range/NaN parameters.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_enhance_pixel(
    src: &[u8],
    width: usize,
    index: usize,
    contrast: f32,
    outline_brightness: f32,
    outline_opacity: f32,
) -> EnhancePixelResult {
    let n = src.len();
    if width == 0 || index >= n {
        return EnhancePixelResult::default();
    }
    const DIAG: f32 = 0.707_106_77;
    let c = src[index] as f32;
    let mut s = c;
    if let Some(w1) = width.checked_add(1) {
        if w1 <= index {
            s += (src[index - width - 1] as f32) * DIAG;
        }
    }
    if width <= index {
        s += src[index - width] as f32;
    }
    if width - 1 <= index {
        s += (src[index - (width - 1)] as f32) * DIAG;
    }
    if index != 0 {
        s += src[index - 1] as f32;
    }
    if let Some(i1) = index.checked_add(1) {
        if i1 < n {
            s += src[i1] as f32;
        }
    }
    if let Some(d) = index.checked_add(width) {
        if d > 0 && d - 1 < n {
            s += (src[d - 1] as f32) * DIAG;
        }
        if d < n {
            s += src[d] as f32;
        }
        if let Some(d1) = d.checked_add(1) {
            if d1 < n {
                s += (src[d1] as f32) * DIAG;
            }
        }
    }
    let con = if contrast.is_finite() && contrast >= 0.0 {
        contrast
    } else {
        0.0
    };
    let ob = if outline_brightness.is_finite() && outline_brightness >= 0.0 {
        outline_brightness
    } else {
        0.0
    };
    let oo = if outline_opacity.is_finite() && outline_opacity >= 0.0 {
        outline_opacity
    } else {
        0.0
    };
    let mut blur = s * con / 255.0;
    let mut core = con * c / 255.0;
    if blur > 1.0 {
        blur = 1.0;
    }
    let inv = if core <= 1.0 {
        1.0 - core
    } else {
        core = 1.0;
        0.0
    };
    let outline = blur * oo * inv;
    let a = core + outline;
    let l = if a <= 0.0 { 0.0 } else { core / a };
    let o = if outline <= 0.0 || a <= 0.0 {
        0.0
    } else {
        outline * ob / a
    };
    let lum_f = (l + o) * 255.0 + 0.49;
    let alpha_f = a * 255.0 + 0.49;
    let lum = if !lum_f.is_finite() || lum_f <= 0.0 {
        0
    } else if lum_f >= 255.0 {
        255
    } else {
        lum_f as u8
    };
    let alpha = if !alpha_f.is_finite() || alpha_f <= 0.0 {
        0
    } else if alpha_f >= 255.0 {
        255
    } else {
        alpha_f as u8
    };
    EnhancePixelResult {
        lum,
        alpha,
        ok: 1,
        _pad: 0,
    }
}

// ===========================================================================
// 2. TextMarkup 16-Entry Colour Ring & Token Parser
// ===========================================================================

/// Verus-verified token length classifier for `TextMarkup.Process` (`TextMarkup.cs:33-52`).
/// **Fixes C# `TextMarkup.cs:35-46` bugs**:
/// - Requires `at < s.len() && s[at] == b'<'` (prevents matching `"/c"` or `"cRGB>"` at `at = -1` or non-`'<'`!)
/// - Guarantees `consumed == 0 || consumed == 4 || consumed == 6`
/// - Guarantees `consumed == 6 ==> at + 6 <= s.len()` and `consumed == 4 ==> at + 3 <= s.len()` (matching
///   vanilla `</c` with optional `>`, clamped safely when callers inspect remaining bytes).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(consumed =>
    ensures
        consumed == 0 || consumed == 4 || consumed == 6,
        at >= s.len() ==> consumed == 0,
        consumed == 6 ==> (at + 6 <= s.len() && s[at as int] == b'<' && s[(at + 1) as int] == b'c' && s[(at + 5) as int] == b'>'),
        consumed == 4 ==> (at + 3 <= s.len() && s[at as int] == b'<' && s[(at + 1) as int] == b'/' && s[(at + 2) as int] == b'c'),
))]
pub fn text_markup_classify_token(s: &[u8], at: usize) -> u32 {
    if at >= s.len() || s[at] != b'<' {
        return 0;
    }
    let rem = s.len() - at;
    if rem >= 3 && s[at + 1] == b'/' && s[at + 2] == b'c' {
        return 4;
    }
    if rem >= 6
        && s[at + 1] == b'c'
        && s[at + 2] != 0
        && s[at + 3] != 0
        && s[at + 4] != 0
        && s[at + 5] == b'>'
    {
        return 6;
    }
    0
}

/// Step the 16-entry global markup ring (`TextMarkup.Process`), preserving exact vanilla ring semantics
/// while enforcing `at < s.len() && s[at] == b'<'` and ring index `< 16`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_markup_step(
    ring: &mut TextMarkupRing,
    s: &[u8],
    at: usize,
    rgba: [f32; 4],
) -> MarkupStepResult {
    let tok = text_markup_classify_token(s, at);
    if tok == 4 {
        let idx = (ring.index % TEXT_MARKUP_DEPTH + TEXT_MARKUP_DEPTH - 1) % TEXT_MARKUP_DEPTH;
        ring.index = idx;
        let c = ring.stack[idx];
        return MarkupStepResult {
            r: c[0],
            g: c[1],
            b: c[2],
            a: c[3],
            consumed: 4,
        };
    }
    if tok == 6 {
        let idx = ring.index % TEXT_MARKUP_DEPTH;
        ring.stack[idx] = rgba;
        ring.index = (idx + 1) % TEXT_MARKUP_DEPTH;
        return MarkupStepResult {
            r: (s[at + 2] as f32) / 255.0,
            g: (s[at + 3] as f32) / 255.0,
            b: (s[at + 4] as f32) / 255.0,
            a: 1.0,
            consumed: 6,
        };
    }
    MarkupStepResult {
        r: rgba[0],
        g: rgba[1],
        b: rgba[2],
        a: rgba[3],
        consumed: 0,
    }
}

// ===========================================================================
// 3. TextQuads Overflow-Free Buffer Planning & SnapOrtho
// ===========================================================================

/// Overflow-free allocation plan for `TextQuads.Build` (`TextQuads.cs:66-68`).
/// **Fixes C# `TextQuads.cs:66` signed 32-bit overflow** in `glyphBudget * 30`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok == 0 || out.ok == 1,
        (glyph_budget < 0 || glyph_budget > TEXT_QUADS_MAX_BUDGET) ==> out.ok == 0,
        (0 <= glyph_budget && glyph_budget <= TEXT_QUADS_MAX_BUDGET) ==> (
            out.ok == 1
            && (out.quad_floats as int) == (
                if (glyph_budget as int) * (TEXT_FLOATS_PER_GLYPH as int) < 1024 {
                    1024int
                } else {
                    (glyph_budget as int) * (TEXT_FLOATS_PER_GLYPH as int)
                }
            )
            && out.run_cap == (glyph_budget as usize) + 8
        ),
        out.ok == 1 ==> (
            out.quad_floats >= 1024
            && out.quad_floats >= (glyph_budget as usize) * TEXT_FLOATS_PER_GLYPH
            && out.run_cap == (glyph_budget as usize) + 8
        ),
))]
pub const fn text_quads_alloc_plan(glyph_budget: i32) -> TextQuadAllocPlan {
    if glyph_budget < 0 || glyph_budget > TEXT_QUADS_MAX_BUDGET {
        return TextQuadAllocPlan {
            quad_floats: 0,
            run_cap: 0,
            ok: 0,
            _pad: [0; 7],
        };
    }
    let g = glyph_budget as usize;
    let need = g * TEXT_FLOATS_PER_GLYPH;
    let quad_floats = if need < 1024 { 1024 } else { need };
    TextQuadAllocPlan {
        quad_floats,
        run_cap: g + 8,
        ok: 1,
        _pad: [0; 7],
    }
}

/// Quarter-pixel ortho snap (`TextQuads.SnapOrtho`, `TextQuads.cs:266-281`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn text_quads_snap_ortho(mvp: &[f32; 16], view_w: i32, view_h: i32) -> SnapOrthoResult {
    let pass = SnapOrthoResult {
        m41: mvp[12],
        m42: mvp[13],
        snapped: 0,
        _pad: [0; 3],
    };
    if view_w <= 0 || view_h <= 0 {
        return pass;
    }
    // Row-major System.Numerics.Matrix4x4: M11=0, M12=1, M14=3, M21=4, M22=5, M24=7, M31=8, M32=9, M34=11, M41=12, M42=13, M44=15.
    if mvp[0] == 0.0
        || mvp[5] == 0.0
        || mvp[1] != 0.0
        || mvp[4] != 0.0
        || mvp[8] != 0.0
        || mvp[9] != 0.0
        || mvp[3] != 0.0
        || mvp[7] != 0.0
        || mvp[11] != 0.0
        || abs_f32(mvp[15] - 1.0) >= 1e-5
    {
        return pass;
    }
    let vw = view_w as f32;
    let vh = view_h as f32;
    let x_px = (mvp[12] * 0.5 + 0.5) * vw;
    let y_px = (mvp[13] * 0.5 + 0.5) * vh;
    if !x_px.is_finite() || !y_px.is_finite() {
        return pass;
    }
    let x_snap = floor_f32(x_px + 0.5) + if mvp[0] >= 0.0 { -0.25 } else { 0.25 };
    let y_snap = floor_f32(y_px + 0.5) + if mvp[5] >= 0.0 { 0.25 } else { -0.25 };
    let m41 = x_snap * (2.0 / vw) - 1.0;
    let m42 = y_snap * (2.0 / vh) - 1.0;
    if !m41.is_finite() || !m42.is_finite() {
        return pass;
    }
    SnapOrthoResult {
        m41,
        m42,
        snapped: 1,
        _pad: [0; 3],
    }
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof verifying termination & bounds for `text_next_pow2`, `text_crop_width`,
    /// `text_markup_classify_token`, and `text_quads_alloc_plan`.
    pub fn prove_text_fonts_invariants() {
        let t0 = text_ttf_slot_source(0);
        let t65 = text_ttf_slot_source(65);
        assert(t0 == TEXT_TTF_CARET_SOURCE && t65 == 65);

        let p_neg = text_next_pow2(-1);
        assert(p_neg == 1);
        let p_max = text_next_pow2(i32::MAX);
        assert(p_max == TEXT_MAX_POW2_I32);
        let p_100 = text_next_pow2(100);
        assert(p_100 >= 100 && p_100 <= TEXT_MAX_POW2_I32);

        let cw_neg = text_crop_width(256, -5);
        assert(1 <= cw_neg && cw_neg <= 256);
        let cw_zero = text_crop_width(0, 10);
        assert(cw_zero == 0);

        let qa_ok = text_quads_alloc_plan(100);
        assert(qa_ok.ok == 1 && qa_ok.quad_floats == 3000 && qa_ok.run_cap == 108);
        let qa_bad = text_quads_alloc_plan(-1);
        assert(qa_bad.ok == 0);
        let qa_big = text_quads_alloc_plan(TEXT_QUADS_MAX_BUDGET + 1);
        assert(qa_big.ok == 0);
    }
}
