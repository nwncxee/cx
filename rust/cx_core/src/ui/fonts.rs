//! Verus-verified UI typography, font registry/catalog selection, glyph atlas
//! packing/metrics/mips/interleaving, text style scaling/halo math, and CPU
//! text layout/shaping/color-token/replay validation cores (`managed/Ui/`).
//!
//! Reuses `crate::ui::atlas_shelf::{ShelfPacker, ShelfPlace}` without modification.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::ui::atlas_shelf::ShelfPacker;
#[cfg(verus_keep_ghost)]
use crate::ui::atlas_shelf::{box_in_bounds, shelf_wf};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Default regular font weight (CSS 400).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGULAR_WEIGHT: i32 = 400;

/// Minimum / maximum CSS font weight ladder values.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_WEIGHT: i32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WEIGHT: i32 = 900;

/// Style row values matching `FontRegistry.Style*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STYLE_AS_UI: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STYLE_NORMAL: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STYLE_ITALIC: i32 = 2;

/// OS/2 normal width class and bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NORMAL_WIDTH: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_WIDTH: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WIDTH: i32 = 9;

/// Font resource source tags matching `FontSource`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_SOURCE_LOOSE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_SOURCE_GAME: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_SOURCE_SERVER: u8 = 2;

/// Precedence tier returned by `resolve_content_precedence`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PREC_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PREC_INSTALLED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PREC_GAME: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PREC_SERVER: u8 = 3;

/// Built-in DejaVu Sans face indices matching `FontRegistry.BuiltIn`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_REGULAR: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_BOLD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_EXTRALIGHT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_OBLIQUE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_BOLD_OBLIQUE: u8 = 4;

/// Face key resolution modes matching `FontRegistry.FaceKey`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACE_KEY_BUILTIN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACE_KEY_PLAIN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACE_KEY_FAMILY_FACE: u8 = 2;

/// Glyph atlas sheet constants matching `AtlasSheet` & `GlyphAtlas`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_MIP_LEVELS: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_PAD: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_SOLID_SIDE: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_MAX_SIDE: i32 = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_SDF_EDGE: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_SDF_PAD: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_MAX_GLYPH_DIM: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATLAS_DENSE_CEIL: usize = 0x0500;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDF_WORK_PER_PX2: i64 = 131_072;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDF_WORK_FLOOR: i64 = 1i64 << 27;

/// TextStyle & TextRig font size / outline / halo / replay constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_FONT_PX: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FONT_PX: i32 = 32;
pub const ATLAS_MAX_PX: f32 = 96.0;
pub const DESIGN_FONT_PX: f32 = 18.0;
pub const MAX_FONT_PX_F32: f32 = 512.0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTLINE_OFF: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTLINE_THIN: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTLINE_THICK: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_HALO_FLOATS: usize = 32;

/// Color token nesting depth & replay constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLOR_MAX_DEPTH: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESREF_MAX_LEN: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERTEX_FLOATS: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROWS: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UI_DRAW_KIND_ICON_PLT: u8 = 4;

/// SFNT `name` record encoding tags returned by `sfnt_find_name_record`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ENC_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ENC_UTF16BE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ENC_LATIN1: u8 = 2;

/// OS/2 `fsSelection` italic & oblique bit masks.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OS2_ITALIC_BIT: u16 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OS2_OBLIQUE_BIT: u16 = 1 << 9;

/// `fvar` weight axis tag `'wght'`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_WGHT: u32 = 0x7767_6874;

// ---------------------------------------------------------------------------
// FFI-safe `#[repr(C)]` structs
// ---------------------------------------------------------------------------

/// Clamped coverage sub-rectangle inside a placed SDF glyph box (`AtlasSheet.RasterizeBoxes`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CoverageSubrect {
    pub ox: i32,
    pub oy: i32,
    pub cw: i32,
    pub ch: i32,
}

/// Result of grow-and-pack over an array of glyph boxes (`AtlasSheet.Pack`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PackPlanResult {
    pub side: i32,
    pub solid_x: i32,
    pub solid_y: i32,
    pub packer_side: i32,
    pub packer_pad: i32,
    pub packer_x: i32,
    pub packer_y: i32,
    pub packer_row_h: i32,
}

/// Decoded OS/2 and `fvar` weight-axis metrics from raw SFNT table slices.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SfntMetrics {
    pub weight: i32,
    pub width: i32,
    pub var_min: i32,
    pub var_max: i32,
    pub italic: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Winning `name` table record span returned by `sfnt_find_name_record`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NameRecordSpan {
    pub off: usize,
    pub len: usize,
    pub encoding: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Result of parsing a single `fc-match` output line `%{file}:%{index}`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FcMatchParsed {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub path_start: usize,
    pub path_end: usize,
    pub index: i32,
}

/// Result of parsing `Family|Weight|i|n` face keys.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FaceKeyParsed {
    pub ok: u8,
    pub italic: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub family_len: usize,
    pub weight: i32,
}

/// Result of testing for an NWN color token `<cRGB>` or `</c>` at a UTF-16 index.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ColorTokenMatch {
    pub len: u8,
    pub open: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub rgb: u32,
}

/// GL bottom-up scissor rectangle converted from y-down UI clip coordinates.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ScissorRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// CPU line-wrap break decision over glyph advances.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WrapBreak {
    pub end: usize,
    pub next: usize,
}

/// Ellipsis truncation decision over glyph advances.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EllipsisPlan {
    pub prefix_len: usize,
    pub truncated: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExCoverageSubrect(CoverageSubrect);

    #[verifier::external_type_specification]
    pub struct ExPackPlanResult(PackPlanResult);

    #[verifier::external_type_specification]
    pub struct ExSfntMetrics(SfntMetrics);

    #[verifier::external_type_specification]
    pub struct ExNameRecordSpan(NameRecordSpan);

    #[verifier::external_type_specification]
    pub struct ExFcMatchParsed(FcMatchParsed);

    #[verifier::external_type_specification]
    pub struct ExFaceKeyParsed(FaceKeyParsed);

    #[verifier::external_type_specification]
    pub struct ExColorTokenMatch(ColorTokenMatch);

    #[verifier::external_type_specification]
    pub struct ExScissorRect(ScissorRect);

    #[verifier::external_type_specification]
    pub struct ExWrapBreak(WrapBreak);

    #[verifier::external_type_specification]
    pub struct ExEllipsisPlan(EllipsisPlan);

    pub open spec fn is_high_surrogate_spec(u: u16) -> bool {
        0xD800u16 <= u && u <= 0xDBFFu16
    }

    pub open spec fn is_low_surrogate_spec(u: u16) -> bool {
        0xDC00u16 <= u && u <= 0xDFFFu16
    }

    pub open spec fn is_surrogate_split_spec(units: Seq<u16>, idx: int) -> bool {
        0 < idx && idx < units.len()
            && is_low_surrogate_spec(units[idx])
            && is_high_surrogate_spec(units[idx - 1])
    }

    pub open spec fn mip_val(src: Seq<u8>, src_side: int, y: int, x: int) -> u8 {
        let s = src_side;
        let i = (2 * y) * s + 2 * x;
        (((src[i] as int + src[i + 1] as int + src[i + s] as int + src[i + s + 1] as int + 2) / 4) as u8)
    }

    pub open spec fn pow2_side_spec(side: int) -> bool {
        side == 1 || side == 2 || side == 4 || side == 8 || side == 16
            || side == 32 || side == 64 || side == 128 || side == 256
            || side == 512 || side == 1024 || side == 2048 || side == 4096
            || side == 8192
    }
}

// ---------------------------------------------------------------------------
// 1. Font Registry, Catalog, Content Precedence & Weight/Style Selection
// ---------------------------------------------------------------------------

/// Clamp a weight or axis value into `[lo, hi]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi,
    ensures
        lo <= r && r <= hi,
        weight < lo ==> r == lo,
        weight > hi ==> r == hi,
        (lo <= weight && weight <= hi) ==> r == weight,
))]
pub const fn clamp_weight(weight: i32, lo: i32, hi: i32) -> i32 {
    if weight < lo {
        lo
    } else if weight > hi {
        hi
    } else {
        weight
    }
}

/// Normalize a raw style integer to `{STYLE_AS_UI, STYLE_NORMAL, STYLE_ITALIC}`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STYLE_AS_UI || r == STYLE_NORMAL || r == STYLE_ITALIC,
        style == STYLE_AS_UI ==> r == STYLE_AS_UI,
        style == STYLE_ITALIC ==> r == STYLE_ITALIC,
        (style != STYLE_AS_UI && style != STYLE_ITALIC) ==> r == STYLE_NORMAL,
))]
pub const fn normalize_style(style: i32) -> i32 {
    if style == STYLE_AS_UI {
        STYLE_AS_UI
    } else if style == STYLE_ITALIC {
        STYLE_ITALIC
    } else {
        STYLE_NORMAL
    }
}

/// Normalize an OS/2 width class: values outside `1..=9` default to `NORMAL_WIDTH` (5).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        MIN_WIDTH <= r && r <= MAX_WIDTH,
        (MIN_WIDTH <= width && width <= MAX_WIDTH) ==> r == width,
        (width < MIN_WIDTH || width > MAX_WIDTH) ==> r == NORMAL_WIDTH,
))]
pub const fn normalize_width_class(width: i32) -> i32 {
    if width < MIN_WIDTH || width > MAX_WIDTH {
        NORMAL_WIDTH
    } else {
        width
    }
}

/// Resolve an element's or run's `(weight, style)` over its parent/UI `(ui_weight, ui_style)`:
/// positive element values override; non-positive values inherit from the parent.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        elem_weight > 0 ==> r.0 == elem_weight,
        elem_weight <= 0 ==> r.0 == ui_weight,
        elem_style > 0 ==> r.1 == elem_style,
        elem_style <= 0 ==> r.1 == ui_style,
))]
pub const fn effective_weight_and_style(
    ui_weight: i32,
    ui_style: i32,
    elem_weight: i32,
    elem_style: i32,
) -> (i32, i32) {
    let w = if elem_weight > 0 { elem_weight } else { ui_weight };
    let s = if elem_style > 0 { elem_style } else { ui_style };
    (w, s)
}

/// Synthetic shear is needed iff the run asks for slant and the chosen face is upright.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (run_slant && !face_is_italic),
))]
pub const fn needs_synthetic_slant(run_slant: bool, face_is_italic: bool) -> bool {
    run_slant && !face_is_italic
}

/// Decide how `FontRegistry.FaceKey` forms a registry key:
/// - `default` with no `font.default=` override uses built-in shipped faces (`FACE_KEY_BUILTIN`);
/// - a `font.default=` override, any declared/cfg entry, or a name absent from the catalog stays plain (`FACE_KEY_PLAIN`);
/// - an unshadowed catalog family resolves to `family|weight|i|n` (`FACE_KEY_FAMILY_FACE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == FACE_KEY_BUILTIN || r == FACE_KEY_PLAIN || r == FACE_KEY_FAMILY_FACE,
        (is_default && builtin_default) ==> r == FACE_KEY_BUILTIN,
        (is_default && !builtin_default) ==> r == FACE_KEY_PLAIN,
        (!is_default && is_declared_or_entry) ==> r == FACE_KEY_PLAIN,
        (!is_default && !is_declared_or_entry && !in_catalog) ==> r == FACE_KEY_PLAIN,
        (!is_default && !is_declared_or_entry && in_catalog) ==> r == FACE_KEY_FAMILY_FACE,
))]
pub const fn classify_face_key(
    is_default: bool,
    builtin_default: bool,
    is_declared_or_entry: bool,
    in_catalog: bool,
) -> u8 {
    if is_default {
        if builtin_default {
            FACE_KEY_BUILTIN
        } else {
            FACE_KEY_PLAIN
        }
    } else if is_declared_or_entry || !in_catalog {
        FACE_KEY_PLAIN
    } else {
        FACE_KEY_FAMILY_FACE
    }
}

/// True when `name` supports weight/style selection (built-in default or unshadowed catalog family).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((is_default && builtin_default) || (!is_default && !is_declared_or_entry && in_catalog)),
))]
pub const fn is_family_selectable(
    is_default: bool,
    builtin_default: bool,
    is_declared_or_entry: bool,
    in_catalog: bool,
) -> bool {
    classify_face_key(is_default, builtin_default, is_declared_or_entry, in_catalog) != FACE_KEY_PLAIN
}

/// Precedence hierarchy across font sources: Server (hak/module/NWSync) > Game (stock BIF) > Installed (OS).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= PREC_SERVER,
        has_server ==> r == PREC_SERVER,
        (!has_server && has_game) ==> r == PREC_GAME,
        (!has_server && !has_game && has_installed) ==> r == PREC_INSTALLED,
        (!has_server && !has_game && !has_installed) ==> r == PREC_NONE,
))]
pub const fn resolve_content_precedence(
    has_server: bool,
    has_game: bool,
    has_installed: bool,
) -> u8 {
    if has_server {
        PREC_SERVER
    } else if has_game {
        PREC_GAME
    } else if has_installed {
        PREC_INSTALLED
    } else {
        PREC_NONE
    }
}

/// Whether a `FontSource` enters `FontCatalog.FromContent` (Game and Server yes; Loose override excluded).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (source == FONT_SOURCE_GAME || source == FONT_SOURCE_SERVER),
))]
pub const fn source_accepted_in_content(source: u8) -> bool {
    source == FONT_SOURCE_GAME || source == FONT_SOURCE_SERVER
}

/// CSS Fonts Level 4 nearest-weight selection matching `FontCatalog.Nearest`:
/// - Exact match wins immediately.
/// - For `400 <= want <= 500`: smallest `h` in `(want, 500]`, then largest `h < want`, then smallest `h > 500`.
/// - For `want < 400`: largest `h < want`, then smallest `h > want`.
/// - For `want > 500`: smallest `h > want`, then largest `h < want`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        have@.len() == 0 ==> r == want,
        have@.len() > 0 ==> exists|i: int| 0 <= i < have@.len() && have@[i] == r,
        (exists|i: int| 0 <= i < have@.len() && have@[i] == want) ==> r == want,
        (have@.len() > 0 && want < 400 && exists|i: int| 0 <= i < have@.len() && have@[i] < want) ==> (
            (exists|i: int| 0 <= i < have@.len() && have@[i] == want)
            || (r < want && forall|j: int| 0 <= j < have@.len() && have@[j] < want ==> have@[j] <= r)
        ),
        (have@.len() > 0 && want < 400 && !(exists|i: int| 0 <= i < have@.len() && have@[i] <= want)) ==> (
            r > want && forall|j: int| 0 <= j < have@.len() && have@[j] > want ==> r <= have@[j]
        ),
        (have@.len() > 0 && want > 500 && exists|i: int| 0 <= i < have@.len() && have@[i] > want) ==> (
            (exists|i: int| 0 <= i < have@.len() && have@[i] == want)
            || (r > want && forall|j: int| 0 <= j < have@.len() && have@[j] > want ==> r <= have@[j])
        ),
        (have@.len() > 0 && want > 500 && !(exists|i: int| 0 <= i < have@.len() && have@[i] >= want)) ==> (
            r < want && forall|j: int| 0 <= j < have@.len() && have@[j] < want ==> have@[j] <= r
        ),
        (have@.len() > 0 && 400 <= want && want <= 500 && exists|i: int| 0 <= i < have@.len() && want < have@[i] && have@[i] <= 500) ==> (
            (exists|i: int| 0 <= i < have@.len() && have@[i] == want)
            || (want < r && r <= 500 && forall|j: int| 0 <= j < have@.len() && want < have@[j] && have@[j] <= 500 ==> r <= have@[j])
        ),
        (have@.len() > 0 && 400 <= want && want <= 500
            && !(exists|i: int| 0 <= i < have@.len() && want <= have@[i] && have@[i] <= 500)
            && exists|i: int| 0 <= i < have@.len() && have@[i] < want) ==> (
            r < want && forall|j: int| 0 <= j < have@.len() && have@[j] < want ==> have@[j] <= r
        ),
))]
pub fn nearest_weight(have: &[i32], want: i32) -> i32 {
    let n = have.len();
    if n == 0 {
        return want;
    }
    let mut has_exact = false;
    let mut has_band = false;
    let mut best_band: i32 = 0;
    let mut has_lighter = false;
    let mut best_lighter: i32 = 0;
    let mut has_heavier = false;
    let mut best_heavier: i32 = 0;

    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == have@.len(),
                0 <= i <= n,
                has_exact <==> exists|j: int| 0 <= j < i && have@[j] == want,
                has_band <==> exists|j: int| 0 <= j < i && want < have@[j] && have@[j] <= 500,
                has_band ==> (
                    exists|j: int| 0 <= j < i && have@[j] == best_band
                    && want < best_band && best_band <= 500
                    && forall|k: int| 0 <= k < i && want < have@[k] && have@[k] <= 500 ==> best_band <= have@[k]
                ),
                has_lighter <==> exists|j: int| 0 <= j < i && have@[j] < want,
                has_lighter ==> (
                    exists|j: int| 0 <= j < i && have@[j] == best_lighter
                    && best_lighter < want
                    && forall|k: int| 0 <= k < i && have@[k] < want ==> have@[k] <= best_lighter
                ),
                has_heavier <==> exists|j: int| 0 <= j < i && have@[j] > want,
                has_heavier ==> (
                    exists|j: int| 0 <= j < i && have@[j] == best_heavier
                    && best_heavier > want
                    && forall|k: int| 0 <= k < i && have@[k] > want ==> best_heavier <= have@[k]
                ),
                i > 0 ==> (has_exact || has_lighter || has_heavier),
            ]);
            verus_builtin::decreases(n - i);
        });
        let h = have[i];
        if h == want {
            has_exact = true;
        } else if h < want {
            if !has_lighter || h > best_lighter {
                has_lighter = true;
                best_lighter = h;
            }
        } else {
            if !has_heavier || h < best_heavier {
                has_heavier = true;
                best_heavier = h;
            }
            if h <= 500 && (!has_band || h < best_band) {
                has_band = true;
                best_band = h;
            }
        }
        i += 1;
    }

    if has_exact {
        want
    } else if want >= 400 && want <= 500 {
        if has_band {
            best_band
        } else if has_lighter {
            best_lighter
        } else {
            best_heavier
        }
    } else if want < 400 {
        if has_lighter {
            best_lighter
        } else {
            best_heavier
        }
    } else if has_heavier {
        best_heavier
    } else {
        best_lighter
    }
}

/// Select the built-in DejaVu Sans face index for `(weight, italic)`:
/// upright weights `{200, 400, 700}`, italic weights `{400, 700}`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        italic ==> (r == BUILTIN_OBLIQUE || r == BUILTIN_BOLD_OBLIQUE),
        !italic ==> (r == BUILTIN_REGULAR || r == BUILTIN_BOLD || r == BUILTIN_EXTRALIGHT),
        (!italic && weight == 400) ==> r == BUILTIN_REGULAR,
        (!italic && weight == 700) ==> r == BUILTIN_BOLD,
        (!italic && weight < 400) ==> r == BUILTIN_EXTRALIGHT,
        (italic && weight <= 500) ==> r == BUILTIN_OBLIQUE,
        (italic && weight > 500) ==> r == BUILTIN_BOLD_OBLIQUE,
))]
pub fn pick_builtin_face(weight: i32, italic: bool) -> u8 {
    if italic {
        let have = [400i32, 700i32];
        let at = nearest_weight(&have, weight);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(have@.len() == 2 && have@[0] == 400 && have@[1] == 700);
            if weight <= 500 {
                assert(have@[0] == 400);
            }
            if weight > 500 {
                assert(have@[1] == 700);
            }
        }
        if at == 700 {
            BUILTIN_BOLD_OBLIQUE
        } else {
            BUILTIN_OBLIQUE
        }
    } else {
        let have = [400i32, 700i32, 200i32];
        let at = nearest_weight(&have, weight);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(have@.len() == 3 && have@[0] == 400 && have@[1] == 700 && have@[2] == 200);
            if weight < 400 {
                assert(have@[2] == 200);
            }
        }
        if at == 400 {
            BUILTIN_REGULAR
        } else if at == 700 {
            BUILTIN_BOLD
        } else {
            BUILTIN_EXTRALIGHT
        }
    }
}

/// Pick the winning face index and resolved weight from a catalog family's parallel arrays,
/// matching `FontCatalog.Pick`. Returns `(-1, want_weight)` if the family is empty.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        weights@.len() == italics@.len(),
        weights@.len() == var_mins@.len(),
        weights@.len() == var_maxs@.len(),
        weights@.len() <= i32::MAX as usize,
    ensures
        weights@.len() == 0 ==> r.0 == -1,
        weights@.len() > 0 ==> (0 <= r.0 && (r.0 as int) < weights@.len()),
        (weights@.len() > 0 && exists|i: int| 0 <= i < weights@.len() && ((italics@[i] != 0) == want_italic)) ==> (
            (italics@[r.0 as int] != 0) == want_italic
        ),
        (weights@.len() > 0 && var_maxs@[r.0 as int] > var_mins@[r.0 as int]) ==> (
            var_mins@[r.0 as int] <= r.1 && r.1 <= var_maxs@[r.0 as int]
        ),
        (weights@.len() > 0 && !(var_maxs@[r.0 as int] > var_mins@[r.0 as int])) ==> (
            r.1 == weights@[r.0 as int]
        ),
))]
pub fn pick_catalog_face(
    weights: &[i32],
    italics: &[u8],
    var_mins: &[i32],
    var_maxs: &[i32],
    want_weight: i32,
    want_italic: bool,
) -> (i32, i32) {
    let n = weights.len();
    if n == 0 {
        return (-1, want_weight);
    }

    // Check whether any face matches the requested italic flag.
    let mut has_styled = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == weights@.len(),
                n == italics@.len(),
                0 <= i <= n,
                has_styled <==> exists|j: int| 0 <= j < i && ((italics@[j] != 0) == want_italic),
            ]);
            verus_builtin::decreases(n - i);
        });
        if (italics[i] != 0) == want_italic {
            has_styled = true;
        }
        i += 1;
    }

    // First variable face in the active candidate pool wins with clamped weight.
    let mut j: usize = 0;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == weights@.len(),
                n == italics@.len(),
                n == var_mins@.len(),
                n == var_maxs@.len(),
                n <= i32::MAX as usize,
                0 <= j <= n,
                has_styled <==> exists|k: int| 0 <= k < n && ((italics@[k] != 0) == want_italic),
                forall|m: int| 0 <= m < j && (!has_styled || ((italics@[m] != 0) == want_italic)) ==> !(#[trigger] var_maxs@[m] > var_mins@[m]),
            ]);
            verus_builtin::decreases(n - j);
        });
        let eligible = !has_styled || ((italics[j] != 0) == want_italic);
        if eligible && var_maxs[j] > var_mins[j] {
            let clamped = clamp_weight(want_weight, var_mins[j], var_maxs[j]);
            return (j as i32, clamped);
        }
        j += 1;
    }

    // Static faces: run CSS nearest-weight selection across the active candidate pool.
    let mut has_exact = false;
    let mut exact_idx: usize = 0;
    let mut has_band = false;
    let mut band_idx: usize = 0;
    let mut band_w: i32 = 0;
    let mut has_lighter = false;
    let mut lighter_idx: usize = 0;
    let mut lighter_w: i32 = 0;
    let mut has_heavier = false;
    let mut heavier_idx: usize = 0;
    let mut heavier_w: i32 = 0;

    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == weights@.len(),
                n == italics@.len(),
                n == var_mins@.len(),
                n == var_maxs@.len(),
                0 < n <= i32::MAX as usize,
                0 <= k <= n,
                has_styled <==> exists|m: int| 0 <= m < n && ((italics@[m] != 0) == want_italic),
                forall|m: int| 0 <= m < n && (!has_styled || ((italics@[m] != 0) == want_italic)) ==> !(#[trigger] var_maxs@[m] > var_mins@[m]),
                has_exact ==> (exact_idx < k && (!has_styled || ((italics@[exact_idx as int] != 0) == want_italic)) && weights@[exact_idx as int] == want_weight),
                has_band ==> (band_idx < k && (!has_styled || ((italics@[band_idx as int] != 0) == want_italic)) && weights@[band_idx as int] == band_w && want_weight < band_w && band_w <= 500),
                has_lighter ==> (lighter_idx < k && (!has_styled || ((italics@[lighter_idx as int] != 0) == want_italic)) && weights@[lighter_idx as int] == lighter_w && lighter_w < want_weight),
                has_heavier ==> (heavier_idx < k && (!has_styled || ((italics@[heavier_idx as int] != 0) == want_italic)) && weights@[heavier_idx as int] == heavier_w && heavier_w > want_weight),
                forall|m: int| 0 <= m < k && (!has_styled || ((#[trigger] italics@[m] != 0) == want_italic)) ==> (has_exact || has_lighter || has_heavier),
            ]);
            verus_builtin::decreases(n - k);
        });
        let eligible = !has_styled || ((italics[k] != 0) == want_italic);
        if eligible {
            let w = weights[k];
            if w == want_weight {
                if !has_exact {
                    has_exact = true;
                    exact_idx = k;
                }
            } else if w < want_weight {
                if !has_lighter || w > lighter_w {
                    has_lighter = true;
                    lighter_idx = k;
                    lighter_w = w;
                }
            } else {
                if !has_heavier || w < heavier_w {
                    has_heavier = true;
                    heavier_idx = k;
                    heavier_w = w;
                }
                if w <= 500 && (!has_band || w < band_w) {
                    has_band = true;
                    band_idx = k;
                    band_w = w;
                }
            }
        }
        k += 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        if !has_styled {
            let _ = italics@[0];
        } else {
            let m = choose|m: int| 0 <= m < n && ((italics@[m] != 0) == want_italic);
            let _ = italics@[m];
        }
        assert(has_exact || has_lighter || has_heavier);
    }
    let picked = if has_exact {
        exact_idx
    } else if want_weight >= 400 && want_weight <= 500 {
        if has_band {
            band_idx
        } else if has_lighter {
            lighter_idx
        } else {
            heavier_idx
        }
    } else if want_weight < 400 {
        if has_lighter {
            lighter_idx
        } else {
            heavier_idx
        }
    } else if has_heavier {
        heavier_idx
    } else {
        lighter_idx
    };
    (picked as i32, weights[picked])
}

/// Content-scan edge key (`FontContent.Tick`): pairs `(content_edge, in_module)` injectively.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i64::MIN / 2 <= content_edge && content_edge <= i64::MAX / 2 - 1,
    ensures
        in_module ==> r == content_edge * 2 + 1,
        !in_module ==> r == content_edge * 2,
))]
pub const fn content_edge_key(content_edge: i64, in_module: bool) -> i64 {
    content_edge * 2 + if in_module { 1 } else { 0 }
}

/// Parse big-endian `u16` at `off` in `b`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b@.len(),
))]
fn be_u16(b: &[u8], off: usize) -> u16 {
    ((b[off] as u16) << 8) | (b[off + 1] as u16)
}

/// Parse big-endian `u32` at `off` in `b`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b@.len(),
))]
fn be_u32(b: &[u8], off: usize) -> u32 {
    ((b[off] as u32) << 24)
        | ((b[off + 1] as u32) << 16)
        | ((b[off + 2] as u32) << 8)
        | (b[off + 3] as u32)
}

/// Parse OS/2 weight/width/italic and `fvar` weight axis range from raw table slices without panicking.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.italic <= 1,
        os2@.len() < 64 ==> (r.weight == REGULAR_WEIGHT && r.width == NORMAL_WIDTH && r.italic == 0),
        fvar@.len() < 12 ==> (r.var_min == 0 && r.var_max == 0),
))]
pub fn sfnt_parse_os2_fvar(os2: &[u8], fvar: &[u8]) -> SfntMetrics {
    let mut weight = REGULAR_WEIGHT;
    let mut width = NORMAL_WIDTH;
    let mut italic: u8 = 0;

    if os2.len() >= 64 {
        weight = be_u16(os2, 4) as i32;
        width = be_u16(os2, 6) as i32;
        let sel = be_u16(os2, 62);
        if (sel & (OS2_ITALIC_BIT | OS2_OBLIQUE_BIT)) != 0 {
            italic = 1;
        }
    }

    let mut var_min: i32 = 0;
    let mut var_max: i32 = 0;
    if fvar.len() >= 12 {
        let axes_off = be_u16(fvar, 4) as usize;
        let count = be_u16(fvar, 8) as usize;
        let size = be_u16(fvar, 10) as usize;
        if size >= 16 {
            let mut a: usize = 0;
            while a < count {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        0 <= a <= count,
                        size >= 16,
                    ]);
                    verus_builtin::decreases(count - a);
                });
                let prod = a.checked_mul(size);
                let rec_opt = match prod {
                    Some(p) => axes_off.checked_add(p),
                    None => None,
                };
                match rec_opt {
                    Some(rec) if rec <= fvar.len() && fvar.len() - rec >= 16 => {
                        let tag = be_u32(fvar, rec);
                        if tag == TAG_WGHT {
                            var_min = (be_u32(fvar, rec + 4) as i32) >> 16;
                            var_max = (be_u32(fvar, rec + 12) as i32) >> 16;
                        }
                    }
                    _ => break,
                }
                a += 1;
            }
        }
    }

    SfntMetrics {
        weight,
        width,
        var_min,
        var_max,
        italic,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Locate the winning SFNT `name` record for `name_id` (Windows US English `0x409` > Windows > Unicode > Mac Roman),
/// proving the returned byte span lies strictly within `name_table`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.encoding == NAME_ENC_NONE || r.encoding == NAME_ENC_UTF16BE || r.encoding == NAME_ENC_LATIN1,
        r.encoding == NAME_ENC_NONE ==> (r.off == 0 && r.len == 0),
        r.encoding != NAME_ENC_NONE ==> (r.len > 0 && r.off <= name_table@.len() && r.len <= name_table@.len() - r.off),
))]
pub fn sfnt_find_name_record(name_table: &[u8], name_id: u16) -> NameRecordSpan {
    if name_table.len() < 6 {
        return NameRecordSpan {
            off: 0,
            len: 0,
            encoding: NAME_ENC_NONE,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let count = be_u16(name_table, 2) as usize;
    let str_off = be_u16(name_table, 4) as usize;

    let mut has_win = false;
    let mut win_off: usize = 0;
    let mut win_len: usize = 0;
    let mut has_uni = false;
    let mut uni_off: usize = 0;
    let mut uni_len: usize = 0;
    let mut has_mac = false;
    let mut mac_off: usize = 0;
    let mut mac_len: usize = 0;

    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= count,
                has_win ==> (win_len > 0 && win_off <= name_table@.len() && win_len <= name_table@.len() - win_off),
                has_uni ==> (uni_len > 0 && uni_off <= name_table@.len() && uni_len <= name_table@.len() - uni_off),
                has_mac ==> (mac_len > 0 && mac_off <= name_table@.len() && mac_len <= name_table@.len() - mac_off),
            ]);
            verus_builtin::decreases(count - i);
        });
        let r = match i.checked_mul(12).and_then(|x| 6usize.checked_add(x)) {
            Some(v) => v,
            None => break,
        };
        if r > name_table.len() || name_table.len() - r < 12 {
            break;
        }
        let plat = be_u16(name_table, r);
        let enc = be_u16(name_table, r + 2);
        let lang = be_u16(name_table, r + 4);
        let rid = be_u16(name_table, r + 6);
        let len = be_u16(name_table, r + 8) as usize;
        let off = be_u16(name_table, r + 10) as usize;
        if rid == name_id && len > 0 {
            if let Some(s) = str_off.checked_add(off) {
                if s <= name_table.len() && len <= name_table.len() - s {
                    if plat == 3 && (enc == 1 || enc == 0) && (!has_win || lang == 0x0409) {
                        has_win = true;
                        win_off = s;
                        win_len = len;
                        if lang == 0x0409 {
                            break;
                        }
                    } else if plat == 0 && !has_uni {
                        has_uni = true;
                        uni_off = s;
                        uni_len = len;
                    } else if plat == 1 && enc == 0 && !has_mac {
                        has_mac = true;
                        mac_off = s;
                        mac_len = len;
                    }
                }
            }
        }
        i += 1;
    }

    if has_win {
        NameRecordSpan {
            off: win_off,
            len: win_len,
            encoding: NAME_ENC_UTF16BE,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else if has_uni {
        NameRecordSpan {
            off: uni_off,
            len: uni_len,
            encoding: NAME_ENC_UTF16BE,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else if has_mac {
        NameRecordSpan {
            off: mac_off,
            len: mac_len,
            encoding: NAME_ENC_LATIN1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        NameRecordSpan {
            off: 0,
            len: 0,
            encoding: NAME_ENC_NONE,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// ASCII whitespace predicate used by `parse_fc_match_bytes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

/// Parse `fc-match` output `<path>:<index>` (ASCII-trimmed), proving valid slice bounds and non-negative index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok <= 1,
        r.ok == 1 ==> (
            r.path_start < r.path_end
            && r.path_end <= s@.len()
            && r.index >= 0
        ),
))]
pub fn parse_fc_match_bytes(s: &[u8]) -> FcMatchParsed {
    let mut start: usize = 0;
    let mut end: usize = s.len();
    while start < end && is_ascii_ws(s[start]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= start <= end <= s@.len()]);
            verus_builtin::decreases(end - start);
        });
        start += 1;
    }
    while end > start && is_ascii_ws(s[end - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= start <= end <= s@.len()]);
            verus_builtin::decreases(end - start);
        });
        end -= 1;
    }
    if end <= start {
        return FcMatchParsed {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            path_start: 0,
            path_end: 0,
            index: 0,
        };
    }

    // Find last ':' in `[start, end)`.
    let mut pos: usize = end;
    let mut found_colon = false;
    let mut colon: usize = 0;
    while pos > start {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= pos <= end <= s@.len(),
                found_colon ==> (start <= colon && colon < end),
            ]);
            verus_builtin::decreases(pos - start);
        });
        pos -= 1;
        if s[pos] == b':' {
            found_colon = true;
            colon = pos;
            break;
        }
    }
    if !found_colon || colon <= start || colon + 1 >= end {
        return FcMatchParsed {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            path_start: 0,
            path_end: 0,
            index: 0,
        };
    }

    let mut idx: i32 = 0;
    let mut p = colon + 1;
    while p < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                colon + 1 <= p <= end <= s@.len(),
                idx >= 0,
            ]);
            verus_builtin::decreases(end - p);
        });
        let c = s[p];
        if c < b'0' || c > b'9' {
            return FcMatchParsed {
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                path_start: 0,
                path_end: 0,
                index: 0,
            };
        }
        let d = (c - b'0') as i32;
        if idx > (i32::MAX - d) / 10 {
            return FcMatchParsed {
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                path_start: 0,
                path_end: 0,
                index: 0,
            };
        }
        idx = idx * 10 + d;
        p += 1;
    }

    FcMatchParsed {
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        path_start: start,
        path_end: colon,
        index: idx,
    }
}

/// Parse a `Family|Weight|Style` registry face key, proving `family_len < s.len()` on match.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok <= 1,
        r.italic <= 1,
        r.ok == 1 ==> (r.family_len < s@.len() && r.weight >= 0),
))]
pub fn parse_face_key_parts(s: &[u8]) -> FaceKeyParsed {
    let n = s.len();
    let mut sep1: usize = 0;
    let mut sep2: usize = 0;
    let mut sep_count: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == s@.len(),
                sep_count >= 1 ==> sep1 < i,
                sep_count >= 2 ==> (sep1 < sep2 && sep2 < i),
            ]);
            verus_builtin::decreases(n - i);
        });
        if s[i] == b'|' {
            if sep_count == 0 {
                sep1 = i;
            } else if sep_count == 1 {
                sep2 = i;
            }
            if sep_count < 3 {
                sep_count += 1;
            }
        }
        i += 1;
    }
    if sep_count != 2 || sep2 <= sep1 + 1 {
        return FaceKeyParsed {
            ok: 0,
            italic: 0,
            _pad0: 0,
            _pad1: 0,
            family_len: 0,
            weight: 0,
        };
    }

    let mut weight: i32 = 0;
    let mut p = sep1 + 1;
    while p < sep2 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                sep1 + 1 <= p <= sep2,
                sep2 < n,
                n == s@.len(),
                weight >= 0,
            ]);
            verus_builtin::decreases(sep2 - p);
        });
        let c = s[p];
        if c < b'0' || c > b'9' {
            return FaceKeyParsed {
                ok: 0,
                italic: 0,
                _pad0: 0,
                _pad1: 0,
                family_len: 0,
                weight: 0,
            };
        }
        let d = (c - b'0') as i32;
        if weight > (i32::MAX - d) / 10 {
            return FaceKeyParsed {
                ok: 0,
                italic: 0,
                _pad0: 0,
                _pad1: 0,
                family_len: 0,
                weight: 0,
            };
        }
        weight = weight * 10 + d;
        p += 1;
    }

    let italic: u8 = if n - sep2 == 2 && s[sep2 + 1] == b'i' { 1 } else { 0 };
    FaceKeyParsed {
        ok: 1,
        italic,
        _pad0: 0,
        _pad1: 0,
        family_len: sep1,
        weight,
    }
}

// ---------------------------------------------------------------------------
// 2. Glyph Atlas Sheet Sizing, Packing, Bounds, Mips, Interleaving & Epochs
// ---------------------------------------------------------------------------

/// Total RG8 byte count across all `ATLAS_MIP_LEVELS` (3) levels for a `side x side` sheet.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= side && side <= ATLAS_MAX_SIDE,
    ensures
        r >= 0,
        side == 0 ==> r == 0,
))]
pub fn atlas_total_bytes(side: i32) -> i32 {
    if side == 0 {
        return 0;
    }
    let s0 = side;
    let s1 = side >> 1;
    let s2 = side >> 2;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= s0 <= 8192);
        assert(0 <= s1 <= 4096) by (bit_vector) requires 0 <= side <= 8192, s1 == (side >> 1);
        assert(0 <= s2 <= 2048) by (bit_vector) requires 0 <= side <= 8192, s2 == (side >> 2);
        assert(0 <= 2 * (s0 as int) * (s0 as int) <= 2 * 8192 * 8192) by (nonlinear_arith) requires 0 <= s0 <= 8192;
        assert(0 <= 2 * (s1 as int) * (s1 as int) <= 2 * 4096 * 4096) by (nonlinear_arith) requires 0 <= s1 <= 4096;
        assert(0 <= 2 * (s2 as int) * (s2 as int) <= 2 * 2048 * 2048) by (nonlinear_arith) requires 0 <= s2 <= 2048;
    }
    2 * s0 * s0 + 2 * s1 * s1 + 2 * s2 * s2
}

/// True iff glyph box `(x, y, w, h)` lies completely inside `[0, side) x [0, side)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= side && side <= ATLAS_MAX_SIDE,
    ensures
        r <==> box_in_bounds(x as int, y as int, w as int, h as int, side as int),
))]
pub const fn glyph_rect_in_sheet(x: i32, y: i32, w: i32, h: i32, side: i32) -> bool {
    x >= 0 && y >= 0 && w >= 0 && h >= 0 && w <= side - x && h <= side - y
}

/// Clamp coverage bitmap sub-rect inside a placed SDF box `(bw, bh)` so `StbttMakeCodepointBitmap`
/// can never spill outside the glyph's placed atlas box.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= bw && bw <= ATLAS_MAX_GLYPH_DIM,
        0 <= bh && bh <= ATLAS_MAX_GLYPH_DIM,
        -32_768 <= bx0 && bx0 <= 32_768,
        -32_768 <= by0 && by0 <= 32_768,
        -32_768 <= cx0 && cx0 <= 32_768,
        -32_768 <= cy0 && cy0 <= 32_768,
        -32_768 <= cx1 && cx1 <= 32_768,
        -32_768 <= cy1 && cy1 <= 32_768,
    ensures
        r.ox >= 0 && r.oy >= 0,
        (r.cw > 0 && r.ch > 0) ==> (r.ox + r.cw <= bw && r.oy + r.ch <= bh),
))]
pub const fn clamp_coverage_subrect(
    bx0: i32,
    by0: i32,
    bw: i32,
    bh: i32,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) -> CoverageSubrect {
    let dx = cx0 - bx0;
    let dy = cy0 - by0;
    let ox = if dx > 0 { dx } else { 0 };
    let oy = if dy > 0 { dy } else { 0 };
    let rem_w = bw - ox;
    let rem_h = bh - oy;
    let raw_w = cx1 - cx0;
    let raw_h = cy1 - cy0;
    let cw = if raw_w < rem_w { raw_w } else { rem_w };
    let ch = if raw_h < rem_h { raw_h } else { rem_h };
    CoverageSubrect { ox, oy, cw, ch }
}

/// Grow-and-pack glyph boxes `(ws, hs)` into a square sheet starting at `start_side` up to `ATLAS_MAX_SIDE`,
/// placing the `4x4` solid white block first (`AtlasSheet.Pack`).
/// Proves that when `side > 0`, the solid block and every placed glyph box lie strictly inside `[0, side) x [0, side)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        ws@.len() == hs@.len(),
        ws@.len() == out_xs@.len(),
        ws@.len() == out_ys@.len(),
        1 <= start_side && start_side <= ATLAS_MAX_SIDE,
        forall|i: int| 0 <= i < ws@.len() ==> (0 <= #[trigger] ws@[i] && ws@[i] <= ATLAS_MAX_SIDE + 1),
        forall|i: int| 0 <= i < hs@.len() ==> (0 <= #[trigger] hs@[i] && hs@[i] <= ATLAS_MAX_SIDE + 1),
    ensures
        final(out_xs)@.len() == ws@.len(),
        final(out_ys)@.len() == hs@.len(),
        r.side == 0 || (start_side <= r.side && r.side <= ATLAS_MAX_SIDE),
        r.side > 0 ==> (
            box_in_bounds(r.solid_x as int, r.solid_y as int, ATLAS_SOLID_SIDE as int, ATLAS_SOLID_SIDE as int, r.side as int)
            && forall|i: int| 0 <= i < ws@.len() ==>
                box_in_bounds(final(out_xs)@[i] as int, final(out_ys)@[i] as int, ws@[i] as int, hs@[i] as int, r.side as int)
        ),
))]
pub fn pack_boxes_grow(
    ws: &[i32],
    hs: &[i32],
    start_side: i32,
    out_xs: &mut [i32],
    out_ys: &mut [i32],
) -> PackPlanResult {
    let n = ws.len();
    let mut side = start_side;
    while side <= ATLAS_MAX_SIDE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == ws@.len(),
                n == hs@.len(),
                n == out_xs@.len(),
                n == out_ys@.len(),
                start_side <= side,
                1 <= side,
                forall|j: int| 0 <= j < ws@.len() ==> (0 <= #[trigger] ws@[j] && ws@[j] <= ATLAS_MAX_SIDE + 1),
                forall|j: int| 0 <= j < hs@.len() ==> (0 <= #[trigger] hs@[j] && hs@[j] <= ATLAS_MAX_SIDE + 1),
            ]);
            verus_builtin::decreases(ATLAS_MAX_SIDE + 1 - side);
        });
        let mut shelf = ShelfPacker {
            side,
            pad: ATLAS_PAD,
            x: 0,
            y: 0,
            row_h: 0,
        };
        let solid = shelf.try_place(ATLAS_SOLID_SIDE, ATLAS_SOLID_SIDE);
        if solid.ok == 1 {
            let mut ok = true;
            let mut i: usize = 0;
            while i < n && ok {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        n == ws@.len(),
                        n == hs@.len(),
                        n == out_xs@.len(),
                        n == out_ys@.len(),
                        0 <= i <= n,
                        1 <= side <= ATLAS_MAX_SIDE,
                        shelf_wf(&shelf),
                        shelf.side == side,
                        shelf.pad == ATLAS_PAD,
                        forall|j: int| 0 <= j < ws@.len() ==> (0 <= #[trigger] ws@[j] && ws@[j] <= ATLAS_MAX_SIDE + 1),
                        forall|j: int| 0 <= j < hs@.len() ==> (0 <= #[trigger] hs@[j] && hs@[j] <= ATLAS_MAX_SIDE + 1),
                        box_in_bounds(solid.x as int, solid.y as int, ATLAS_SOLID_SIDE as int, ATLAS_SOLID_SIDE as int, side as int),
                        ok ==> forall|j: int| 0 <= j < i ==>
                            box_in_bounds(out_xs@[j] as int, out_ys@[j] as int, ws@[j] as int, hs@[j] as int, side as int),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                let p = shelf.try_place(ws[i], hs[i]);
                if p.ok == 1 {
                    out_xs[i] = p.x;
                    out_ys[i] = p.y;
                } else {
                    ok = false;
                }
                i += 1;
            }
            if ok {
                return PackPlanResult {
                    side,
                    solid_x: solid.x,
                    solid_y: solid.y,
                    packer_side: shelf.side,
                    packer_pad: shelf.pad,
                    packer_x: shelf.x,
                    packer_y: shelf.y,
                    packer_row_h: shelf.row_h,
                };
            }
        }
        if side > ATLAS_MAX_SIDE / 2 {
            break;
        }
        side = side * 2;
    }

    PackPlanResult {
        side: 0,
        solid_x: 0,
        solid_y: 0,
        packer_side: 0,
        packer_pad: 0,
        packer_x: 0,
        packer_y: 0,
        packer_row_h: 0,
    }
}

/// Union a dirty row range `[add_y0, add_y1)` into an accumulated band `[cur_y0, cur_y1)` clamped to `[0, side]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= side && side <= ATLAS_MAX_SIDE,
    ensures
        (side <= 0 || add_y0 >= add_y1 || add_y1 <= 0 || add_y0 >= side) ==> (r.0 == cur_y0 && r.1 == cur_y1),
        (side > 0 && add_y0 < add_y1 && add_y1 > 0 && add_y0 < side && cur_y0 >= cur_y1) ==> (0 <= r.0 && r.0 < r.1 && r.1 <= side),
        (side > 0 && add_y0 < add_y1 && add_y1 > 0 && add_y0 < side && cur_y0 < cur_y1 && 0 <= cur_y0 && cur_y1 <= side) ==> (
            0 <= r.0 && r.0 <= cur_y0 && cur_y1 <= r.1 && r.1 <= side
        ),
))]
pub const fn atlas_dirty_band_union(
    cur_y0: i32,
    cur_y1: i32,
    add_y0: i32,
    add_y1: i32,
    side: i32,
) -> (i32, i32) {
    if side <= 0 || add_y0 >= add_y1 || add_y1 <= 0 || add_y0 >= side {
        return (cur_y0, cur_y1);
    }
    let y0 = if add_y0 < 0 { 0 } else { add_y0 };
    let y1 = if add_y1 > side { side } else { add_y1 };
    if cur_y0 >= cur_y1 {
        (y0, y1)
    } else {
        let ny0 = if y0 < cur_y0 { y0 } else { cur_y0 };
        let ny1 = if y1 > cur_y1 { y1 } else { cur_y1 };
        (ny0, ny1)
    }
}

/// Monotonic atlas epoch bump (`TextRig._atlasEpoch` / `AtlasSheet._patchSeq`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        epoch >= 0 && epoch < i32::MAX,
    ensures
        r == epoch + 1,
        r > epoch,
))]
pub const fn advance_atlas_epoch(epoch: i32) -> i32 {
    epoch + 1
}

/// Accumulate one glyph's SDF pixel-point work and check against `budget` (`AtlasSheet.SdfWork`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= cur_work && cur_work <= budget,
        0 <= budget && budget <= i64::MAX / 2,
    ensures
        r.0 >= cur_work,
        r.1 <==> (r.0 <= budget),
))]
pub fn sdf_budget_step(
    cur_work: i64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    glyph_points: u32,
    budget: i64,
) -> (i64, bool) {
    let pad2: i64 = 2 * (ATLAS_SDF_PAD as i64);
    let w: i64 = (x1 as i64) - (x0 as i64) + pad2;
    let h: i64 = (y1 as i64) - (y0 as i64) + pad2;
    if w <= pad2 || h <= pad2 || w > (ATLAS_MAX_GLYPH_DIM as i64) || h > (ATLAS_MAX_GLYPH_DIM as i64) {
        return (cur_work, true);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= w * h <= 1024 * 1024) by (nonlinear_arith)
            requires 0 <= w <= 1024, 0 <= h <= 1024;
        assert(0 <= (w * h) * (glyph_points as int) <= 1024 * 1024 * (u32::MAX as int)) by (nonlinear_arith)
            requires 0 <= w * h <= 1024 * 1024, 0 <= glyph_points <= u32::MAX;
    }
    let work: i64 = (w * h) * (glyph_points as i64);
    let total = match cur_work.checked_add(work) {
        Some(v) => v,
        None => i64::MAX,
    };
    (total, total <= budget)
}

/// 2x2 rounded box filter downsampling `src` (`src_side x src_side`) into `dst` (`(src_side/2)^2`).
/// Proves zero OOB indexing and exact `((a + b + c + d + 2) / 4)` per texel.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        src_side >= 2 && src_side <= (ATLAS_MAX_SIDE as usize),
        src_side % 2 == 0,
        src@.len() >= src_side * src_side,
        dst@.len() >= (src_side / 2) * (src_side / 2),
    ensures
        r == (src_side / 2) * (src_side / 2),
        final(dst)@.len() == old(dst)@.len(),
        forall|y: int, x: int| 0 <= y < (src_side / 2) && 0 <= x < (src_side / 2) ==>
            final(dst)@[y * ((src_side / 2) as int) + x] == #[trigger] mip_val(src@, src_side as int, y, x),
))]
pub fn build_mip_level(src: &[u8], src_side: usize, dst: &mut [u8]) -> usize {
    let d = src_side / 2;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(d * d <= 4096 * 4096) by (nonlinear_arith) requires 1 <= d <= 4096;
        assert(src_side * src_side <= 8192 * 8192) by (nonlinear_arith) requires 2 <= src_side <= 8192;
    }
    let mut y: usize = 0;
    while y < d {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d == src_side / 2,
                src_side == 2 * d,
                1 <= d <= 4096,
                0 <= y <= d,
                src@.len() >= src_side * src_side,
                dst@.len() >= d * d,
                dst@.len() == old(dst)@.len(),
                forall|py: int, px: int| 0 <= py < y && 0 <= px < d ==>
                    dst@[py * (d as int) + px] == #[trigger] mip_val(src@, src_side as int, py, px),
            ]);
            verus_builtin::decreases(d - y);
        });
        let mut x: usize = 0;
        while x < d {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    d == src_side / 2,
                    src_side == 2 * d,
                    1 <= d <= 4096,
                    0 <= y < d,
                    0 <= x <= d,
                    src@.len() >= src_side * src_side,
                    dst@.len() >= d * d,
                    dst@.len() == old(dst)@.len(),
                    forall|py: int, px: int| 0 <= py < y && 0 <= px < d ==>
                        dst@[py * (d as int) + px] == #[trigger] mip_val(src@, src_side as int, py, px),
                    forall|px: int| 0 <= px < x ==>
                        dst@[(y as int) * (d as int) + px] == #[trigger] mip_val(src@, src_side as int, y as int, px),
                ]);
                verus_builtin::decreases(d - x);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(0 <= (2 * (y as int)) * (src_side as int)
                    && (2 * (y as int)) * (src_side as int) + 2 * (x as int) < (src_side as int) * (src_side as int)
                    && (2 * (y as int) + 1) * (src_side as int) + 2 * (x as int) + 1 < (src_side as int) * (src_side as int)
                    && (src_side as int) * (src_side as int) <= 8192 * 8192) by (nonlinear_arith)
                    requires 0 <= y < d, 0 <= x < d, src_side == 2 * d, 1 <= d <= 4096;
                assert(0 <= (y as int) * (d as int) + (x as int) && (y as int) * (d as int) + (x as int) < (d as int) * (d as int) && (d as int) * (d as int) <= 4096 * 4096) by (nonlinear_arith)
                    requires 0 <= y < d, 0 <= x < d, 1 <= d <= 4096;
            }
            let i = (2 * y) * src_side + 2 * x;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((i as int) + (src_side as int) + 1 == (2 * (y as int) + 1) * (src_side as int) + 2 * (x as int) + 1) by (nonlinear_arith)
                    requires i == (2 * (y as int)) * (src_side as int) + 2 * (x as int);
            }
            let sum: u16 = (src[i] as u16)
                + (src[i + 1] as u16)
                + (src[i + src_side] as u16)
                + (src[i + src_side + 1] as u16)
                + 2u16;
            dst[y * d + x] = (sum / 4u16) as u8;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|py: int, px: int| 0 <= py < y && 0 <= px < d implies dst@[py * (d as int) + px] == #[trigger] mip_val(src@, src_side as int, py, px) by {
                    assert(py * (d as int) + px < (y as int) * (d as int)) by (nonlinear_arith)
                        requires 0 <= py < y, 0 <= px < d, d >= 1;
                };
                assert forall|px: int| 0 <= px < x implies dst@[(y as int) * (d as int) + px] == #[trigger] mip_val(src@, src_side as int, y as int, px) by {
                    assert((y as int) * (d as int) + px != (y as int) * (d as int) + (x as int));
                };
            }
            x += 1;
        }
        y += 1;
    }
    d * d
}

/// Interleave coverage `pixels` and distance-field `field` rows `[y0, y1)` into RG8 bytes `rg8`.
/// Proves exact `rg8[2*idx] == pixels[idx]` and `rg8[2*idx + 1] == field[idx]` for all copied texels.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        side <= (ATLAS_MAX_SIDE as usize),
        pixels@.len() >= side * side,
        field@.len() >= side * side,
        rg8@.len() >= side * side * 2,
    ensures
        final(rg8)@.len() == old(rg8)@.len(),
        (y0 < y1 && y0 < side) ==> {
            let cy1 = if y1 <= side { y1 } else { side };
            let start = y0 * side;
            let end = cy1 * side;
            r == (end - start) * 2
            && forall|idx: int| start <= idx < end ==> (
                final(rg8)@[idx * 2] == pixels@[idx]
                && final(rg8)@[idx * 2 + 1] == field@[idx]
            )
        },
))]
pub fn interleave_rg8_rows(
    pixels: &[u8],
    field: &[u8],
    rg8: &mut [u8],
    side: usize,
    y0: usize,
    y1: usize,
) -> usize {
    if side == 0 || y0 >= y1 || y0 >= side {
        return 0;
    }
    let cy1 = if y1 <= side { y1 } else { side };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(side * side <= 8192 * 8192) by (nonlinear_arith) requires side <= 8192;
        assert(y0 * side <= cy1 * side && cy1 * side <= side * side) by (nonlinear_arith)
            requires y0 < cy1, cy1 <= side, side <= 8192;
    }
    let start = y0 * side;
    let end = cy1 * side;
    let mut s = start;
    while s < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= s <= end,
                end <= side * side,
                end <= 8192 * 8192,
                side <= ATLAS_MAX_SIDE as usize,
                pixels@.len() >= side * side,
                field@.len() >= side * side,
                rg8@.len() >= side * side * 2,
                rg8@.len() == old(rg8)@.len(),
                forall|idx: int| start <= idx < s ==> (
                    rg8@[idx * 2] == pixels@[idx]
                    && rg8@[idx * 2 + 1] == field@[idx]
                ),
            ]);
            verus_builtin::decreases(end - s);
        });
        let d = s * 2;
        rg8[d] = pixels[s];
        rg8[d + 1] = field[s];
        s += 1;
    }
    (end - start) * 2
}

/// Map a codepoint to its dense `GlyphAtlas` table slot, or `-1` when sparse.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (0 <= cp && cp < ATLAS_DENSE_CEIL as i32) ==> r == cp,
        (cp < 0 || cp >= ATLAS_DENSE_CEIL as i32) ==> r == -1,
        r >= 0 ==> (0 <= r && r < ATLAS_DENSE_CEIL as i32),
))]
pub const fn glyph_dense_slot(cp: i32) -> i32 {
    if cp >= 0 && cp < (ATLAS_DENSE_CEIL as i32) {
        cp
    } else {
        -1
    }
}

/// Binary-search a sorted sparse codepoint table for `cp`, returning its index or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cps@.len() <= i32::MAX as usize,
    ensures
        r == -1 || (0 <= r && (r as int) < cps@.len() && cps@[r as int] == cp),
))]
pub fn glyph_sparse_lookup(cps: &[i32], cp: i32) -> i32 {
    let mut lo: usize = 0;
    let mut hi: usize = cps.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= lo <= hi <= cps@.len(),
                cps@.len() <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let v = cps[mid];
        if v == cp {
            return mid as i32;
        } else if v < cp {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    -1
}

/// Baseline/coordinate integer snapping in 16.16 fixed-point (round-half-to-even).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        -1_000_000_000 <= v_q16 && v_q16 <= 1_000_000_000,
    ensures
        r % 65_536 == 0,
))]
pub const fn snap_baseline_q16(v_q16: i32) -> i32 {
    let q = v_q16 / 65_536;
    let rem = v_q16 % 65_536;
    if rem > 32_768 {
        (q + 1) * 65_536
    } else if rem < -32_768 {
        (q - 1) * 65_536
    } else if rem == 32_768 {
        if q % 2 != 0 { (q + 1) * 65_536 } else { q * 65_536 }
    } else if rem == -32_768 {
        if q % 2 != 0 { (q - 1) * 65_536 } else { q * 65_536 }
    } else {
        q * 65_536
    }
}

// ---------------------------------------------------------------------------
// 3. TextStyle Scaling, Outline/Halo Clamping & Style-Key Rules
// ---------------------------------------------------------------------------

/// Clamp a requested UI font ladder size into `[MIN_FONT_PX, MAX_FONT_PX]`, falling back to `ui_font` when `<= 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        MIN_FONT_PX <= r && r <= MAX_FONT_PX,
))]
pub const fn clamp_font_ladder_px(size: i32, ui_font: i32) -> i32 {
    let raw = if size > 0 { size } else { ui_font };
    if raw < MIN_FONT_PX {
        MIN_FONT_PX
    } else if raw > MAX_FONT_PX {
        MAX_FONT_PX
    } else {
        raw
    }
}

/// True iff an element's `TextStyle` follows the global UI text settings (`TextStyle.FollowsUi`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (size <= 0 && is_default_typeface && weight == 0 && style == STYLE_AS_UI),
))]
pub const fn style_follows_ui(
    size: i32,
    is_default_typeface: bool,
    weight: i32,
    style: i32,
) -> bool {
    size <= 0 && is_default_typeface && weight == 0 && style == STYLE_AS_UI
}

/// Clamp outline level into `[OUTLINE_OFF, OUTLINE_THICK]` (`0..=2`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        OUTLINE_OFF <= r && r <= OUTLINE_THICK,
        level <= 0 ==> r == OUTLINE_OFF,
        level >= 2 ==> r == OUTLINE_THICK,
))]
pub const fn clamp_outline_level(level: i32) -> i32 {
    if level <= OUTLINE_OFF {
        OUTLINE_OFF
    } else if level >= OUTLINE_THICK {
        OUTLINE_THICK
    } else {
        level
    }
}

/// Number of halo offset floats emitted for a radius expressed in half-pixels `radius_x2`:
/// 0 when non-positive, 16 (one ring of 8) when `0 < px <= 1.5`, 32 (two rings) when `px > 1.5`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 || r == 16 || r == MAX_HALO_FLOATS,
        radius_x2 <= 0 ==> r == 0,
        (0 < radius_x2 && radius_x2 <= 3) ==> r == 16,
        radius_x2 > 3 ==> r == MAX_HALO_FLOATS,
))]
pub const fn halo_float_count(radius_x2: i32) -> usize {
    if radius_x2 <= 0 {
        0
    } else if radius_x2 <= 3 {
        16
    } else {
        MAX_HALO_FLOATS
    }
}

// ---------------------------------------------------------------------------
// 4. UiText, Color Tokens, Surrogate Boundaries, Portrait Resref & Replay Safety
// ---------------------------------------------------------------------------

/// Write `src` into `dst` as a NUL-terminated NWN resref (max 16 ASCII bytes + NUL).
/// Proves `1 <= r <= 17`, `dst[r - 1] == 0`, and exact prefix copy.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        dst@.len() >= RESREF_MAX_LEN + 1,
    ensures
        1 <= r && r <= RESREF_MAX_LEN + 1,
        final(dst)@.len() == old(dst)@.len(),
        final(dst)@[r - 1] == 0u8,
        r - 1 == (if src@.len() < RESREF_MAX_LEN { src@.len() } else { RESREF_MAX_LEN as nat }),
        forall|i: int| 0 <= i < r - 1 ==> final(dst)@[i] == src@[i],
))]
pub fn fill_c_resref(src: &[u8], dst: &mut [u8]) -> usize {
    let limit = if src.len() < RESREF_MAX_LEN {
        src.len()
    } else {
        RESREF_MAX_LEN
    };
    let mut i: usize = 0;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= src@.len(),
                dst@.len() == old(dst)@.len(),
                dst@.len() >= RESREF_MAX_LEN + 1,
                forall|j: int| 0 <= j < i ==> dst@[j] == src@[j],
            ]);
            verus_builtin::decreases(limit - i);
        });
        dst[i] = src[i];
        i += 1;
    }
    dst[limit] = 0u8;
    limit + 1
}

/// If a NUL-terminated resref of `len` bytes ends in `'t'|'T'|'s'|'S'` (with at least 1 base byte),
/// rewrite the size suffix to `'m'` in place and return its index; otherwise return `-1` leaving `name` untouched.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        len <= name@.len(),
        len <= i32::MAX as usize,
    ensures
        final(name)@.len() == old(name)@.len(),
        r < 0 ==> (r == -1 && final(name)@ == old(name)@),
        r >= 0 ==> (
            len >= 3
            && r == (len - 2) as int
            && final(name)@[r as int] == b'm'
            && forall|j: int| 0 <= j < final(name)@.len() && j != r ==> final(name)@[j] == old(name)@[j]
        ),
))]
pub fn prefer_medium_portrait(name: &mut [u8], len: usize) -> i32 {
    if len < 3 {
        return -1;
    }
    let last = len - 2;
    let c = name[last];
    if c != b't' && c != b'T' && c != b's' && c != b'S' {
        return -1;
    }
    name[last] = b'm';
    last as i32
}

/// Reverse-lookup a UTF-16 code unit in the client's 0x80..=0xFF codepage table (`ColorTokens.ByteOf`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        u <= 0xFFu16 ==> (r.0 && r.1 == u as u8),
))]
fn color_byte_of_utf16(u: u16, cp_table: &[u16; 128]) -> (bool, u8) {
    if u <= 0xFFu16 {
        return (true, u as u8);
    }
    let mut x: usize = 0;
    while x < 128 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= x <= 128, u > 0xFFu16]);
            verus_builtin::decreases(128 - x);
        });
        if cp_table[x] == u {
            return (true, (0x80 + x) as u8);
        }
        x += 1;
    }
    (false, 0)
}

/// Match an NWN inline colour token (`<cRGB>` len 6 or `</c>` len 4) at UTF-16 index `i`.
/// Proves token length is in `{0, 4, 6}`, never exceeds `units.len()`, and open tokens always have length 6.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.len == 0 || r.len == 4 || r.len == 6,
        r.open <= 1,
        r.len > 0 ==> (i <= units@.len() && (r.len as int) <= units@.len() - (i as int)),
        r.open == 1 ==> r.len == 6,
        r.len == 4 ==> r.open == 0,
))]
pub fn color_token_at_utf16(units: &[u16], i: usize, cp_table: &[u16; 128]) -> ColorTokenMatch {
    let n = units.len();
    if i >= n || n - i < 4 || units[i] != (b'<' as u16) {
        return ColorTokenMatch {
            len: 0,
            open: 0,
            _pad0: 0,
            _pad1: 0,
            rgb: 0,
        };
    }
    if units[i + 1] == (b'/' as u16) && units[i + 2] == (b'c' as u16) && units[i + 3] == (b'>' as u16) {
        return ColorTokenMatch {
            len: 4,
            open: 0,
            _pad0: 0,
            _pad1: 0,
            rgb: 0,
        };
    }
    if n - i < 6 || units[i + 1] != (b'c' as u16) || units[i + 5] != (b'>' as u16) {
        return ColorTokenMatch {
            len: 0,
            open: 0,
            _pad0: 0,
            _pad1: 0,
            rgb: 0,
        };
    }
    let (ok_r, r_b) = color_byte_of_utf16(units[i + 2], cp_table);
    let (ok_g, g_b) = color_byte_of_utf16(units[i + 3], cp_table);
    let (ok_b, b_b) = color_byte_of_utf16(units[i + 4], cp_table);
    if !ok_r || !ok_g || !ok_b {
        return ColorTokenMatch {
            len: 0,
            open: 0,
            _pad0: 0,
            _pad1: 0,
            rgb: 0,
        };
    }
    let rgb = ((r_b as u32) << 16) | ((g_b as u32) << 8) | (b_b as u32);
    ColorTokenMatch {
        len: 6,
        open: 1,
        _pad0: 0,
        _pad1: 0,
        rgb,
    }
}

/// Apply one colour token to a bounded pen stack (`ColorTokens.Pen`), returning the active RGB.
/// Proves stack depth never exceeds `stack.len()` and returned RGB always matches top-of-stack or `base_rgb`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        *old(depth) <= old(stack)@.len(),
    ensures
        final(stack)@.len() == old(stack)@.len(),
        *final(depth) <= final(stack)@.len(),
        *final(depth) == 0 ==> r == base_rgb,
        *final(depth) > 0 ==> r == final(stack)@[*final(depth) as int - 1],
))]
pub fn color_pen_apply(
    stack: &mut [u32],
    depth: &mut usize,
    base_rgb: u32,
    tok_len: u8,
    tok_open: bool,
    tok_rgb: u32,
) -> u32 {
    if tok_len > 0 {
        if !tok_open {
            if *depth > 0 {
                *depth = *depth - 1;
            }
        } else if *depth < stack.len() {
            stack[*depth] = tok_rgb;
            *depth = *depth + 1;
        }
    }
    if *depth > 0 {
        stack[*depth - 1]
    } else {
        base_rgb
    }
}

/// True when `u` is a UTF-16 high surrogate (`0xD800..=0xDBFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> is_high_surrogate_spec(u),
))]
pub const fn is_high_surrogate(u: u16) -> bool {
    u >= 0xD800 && u <= 0xDBFF
}

/// True when `u` is a UTF-16 low surrogate (`0xDC00..=0xDFFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> is_low_surrogate_spec(u),
))]
pub const fn is_low_surrogate(u: u16) -> bool {
    u >= 0xDC00 && u <= 0xDFFF
}

/// Step backward by one UTF-16 scalar boundary without splitting a surrogate pair (`UiText.TailFrom` / `ScrollToCaret`).
/// Proves strict progress (`i > 0 ==> r < i`) and that `r` never lands inside a surrogate pair.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i <= units@.len(),
    ensures
        r <= i,
        i > 0 ==> r < i,
        !is_surrogate_split_spec(units@, r as int),
))]
pub fn utf16_prev_boundary(units: &[u16], i: usize) -> usize {
    if i == 0 {
        return 0;
    }
    let j = i - 1;
    if j > 0 && is_low_surrogate(units[j]) && is_high_surrogate(units[j - 1]) {
        j - 1
    } else {
        j
    }
}

/// Clamp `idx` into `[0, units.len()]` and snap backward by 1 if it splits a UTF-16 surrogate pair.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= units@.len(),
        !is_surrogate_split_spec(units@, r as int),
))]
pub fn utf16_snap_boundary(units: &[u16], idx: usize) -> usize {
    let clamped = if idx > units.len() { units.len() } else { idx };
    if clamped > 0
        && clamped < units.len()
        && is_low_surrogate(units[clamped])
        && is_high_surrogate(units[clamped - 1])
    {
        clamped - 1
    } else {
        clamped
    }
}

/// UTF-16 code-unit length (1 or 2) of the scalar starting at `i`, or `0` at end of slice.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i <= units@.len(),
    ensures
        i == units@.len() ==> r == 0,
        i < units@.len() ==> (1 <= r && r <= 2 && i + r <= units@.len()),
))]
pub fn utf16_next_rune_len(units: &[u16], i: usize) -> usize {
    if i >= units.len() {
        return 0;
    }
    if i + 1 < units.len() && is_high_surrogate(units[i]) && is_low_surrogate(units[i + 1]) {
        2
    } else {
        1
    }
}

/// Validate a `UiDrawList` command's vertex & PLT-row buffer indices before GPU replay (`TextRig.Replay`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (
            kind <= UI_DRAW_KIND_ICON_PLT
            && 0 <= first
            && 0 <= count
            && ((first as int) + (count as int)) * (VERTEX_FLOATS as int) <= (vert_floats as int)
            && (kind == UI_DRAW_KIND_ICON_PLT ==> (0 <= rows_at && (rows_at as int) + (PLT_ROWS as int) <= (row_count as int)))
        ),
))]
pub fn replay_cmd_valid(
    first: i32,
    count: i32,
    vert_floats: i32,
    kind: u8,
    rows_at: i32,
    row_count: i32,
) -> bool {
    if kind > UI_DRAW_KIND_ICON_PLT || first < 0 || count < 0 || vert_floats < 0 {
        return false;
    }
    let end_verts = (first as i64) + (count as i64);
    let end_floats = end_verts * (VERTEX_FLOATS as i64);
    if end_floats > (vert_floats as i64) {
        return false;
    }
    if kind == UI_DRAW_KIND_ICON_PLT {
        if rows_at < 0 || row_count < 0 || (rows_at as i64) + (PLT_ROWS as i64) > (row_count as i64) {
            return false;
        }
    }
    true
}

/// Convert a y-down clip rect `(cx, cy, cw, ch)` to a GL bottom-up scissor rect with non-negative size.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.w >= 0 && r.h >= 0,
        r.x == cx,
))]
pub const fn replay_scissor_rect(cx: i32, cy: i32, cw: i32, ch: i32, view_h: i32) -> ScissorRect {
    let w = if cw < 0 { 0 } else { cw };
    let h = if ch < 0 { 0 } else { ch };
    let y64: i64 = (view_h as i64) - ((cy as i64) + (ch as i64));
    let y = if y64 < (i32::MIN as i64) {
        i32::MIN
    } else if y64 > (i32::MAX as i64) {
        i32::MAX
    } else {
        y64 as i32
    };
    ScissorRect { x: cx, y, w, h }
}

/// CPU line-wrapping break planner over non-negative integer glyph advances (in sub-pixel units) and space flags.
/// Proves termination and strict forward progress (`start < n ==> start < r.end <= r.next <= n`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        advances@.len() == is_space@.len(),
        start <= advances@.len(),
    ensures
        start == advances@.len() ==> (r.end == start && r.next == start),
        start < advances@.len() ==> (start < r.end && r.end <= r.next && r.next <= advances@.len()),
))]
pub fn next_wrap_break(advances: &[u32], is_space: &[u8], start: usize, max_w: u32) -> WrapBreak {
    let n = advances.len();
    if start >= n {
        return WrapBreak { end: start, next: start };
    }
    let mut acc: u64 = 0;
    let mut i: usize = start;
    let mut has_space = false;
    let mut last_space: usize = start;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == advances@.len(),
                n == is_space@.len(),
                start <= i <= n,
                has_space ==> (start <= last_space && last_space < i),
            ]);
            verus_builtin::decreases(n - i);
        });
        let a = advances[i] as u64;
        let next_acc = match acc.checked_add(a) {
            Some(v) => v,
            None => u64::MAX,
        };
        if i > start && next_acc > (max_w as u64) {
            if has_space && last_space > start {
                return WrapBreak {
                    end: last_space,
                    next: last_space + 1,
                };
            }
            return WrapBreak { end: i, next: i };
        }
        acc = next_acc;
        if is_space[i] != 0 {
            has_space = true;
            last_space = i;
        }
        i += 1;
    }
    WrapBreak { end: n, next: n }
}

/// Compute the longest prefix of `advances` that fits inside `max_w`, reserving `ellipsis_w` when truncation is needed.
/// Proves `r.prefix_len <= advances.len()` and `r.truncated == 1 ==> r.prefix_len < advances.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.truncated <= 1,
        r.prefix_len <= advances@.len(),
        r.truncated == 0 ==> r.prefix_len == advances@.len(),
        r.truncated == 1 ==> r.prefix_len < advances@.len(),
))]
pub fn ellipsis_prefix_len(advances: &[u32], max_w: u32, ellipsis_w: u32) -> EllipsisPlan {
    let n = advances.len();
    if n == 0 {
        return EllipsisPlan {
            prefix_len: 0,
            truncated: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let mut total: u64 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= i <= n, n == advances@.len()]);
            verus_builtin::decreases(n - i);
        });
        total = match total.checked_add(advances[i] as u64) {
            Some(v) => v,
            None => u64::MAX,
        };
        i += 1;
    }
    if total <= (max_w as u64) {
        return EllipsisPlan {
            prefix_len: n,
            truncated: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let budget: u64 = if max_w >= ellipsis_w {
        (max_w - ellipsis_w) as u64
    } else {
        0
    };
    let mut acc: u64 = 0;
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= k <= n, n == advances@.len()]);
            verus_builtin::decreases(n - k);
        });
        let next_acc = match acc.checked_add(advances[k] as u64) {
            Some(v) => v,
            None => u64::MAX,
        };
        if next_acc > budget {
            return EllipsisPlan {
                prefix_len: k,
                truncated: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        acc = next_acc;
        k += 1;
    }
    // `total > max_w >= budget`, so loop above always returns early when `n > 0`;
    // if `n == 0`, `total == 0 <= max_w` already returned above.
    EllipsisPlan {
        prefix_len: 0,
        truncated: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ---------------------------------------------------------------------------
// 5. Floating-Point Helpers (external to Verus integer proof mode)
// ---------------------------------------------------------------------------

/// Compute a face's scaled pixel height clamped into `[MIN_FONT_PX, ATLAS_MAX_PX]` (`TextRig.FacePx`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn face_px_scaled(font_px: i32, ui_font_px: i32, gui_scale: f32) -> f32 {
    let base = if font_px > 0 { font_px } else { ui_font_px };
    let px = (base as f32) * gui_scale;
    let min_px = MIN_FONT_PX as f32;
    if px < min_px {
        min_px
    } else if px > ATLAS_MAX_PX {
        ATLAS_MAX_PX
    } else {
        px
    }
}

/// Clamp `px` for `TextRig.SetFont` and determine whether `|clamped - baked_px| >= 0.5`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn set_font_clamp_and_check(px: f32, baked_px: f32) -> (f32, bool) {
    let min_px = MIN_FONT_PX as f32;
    let clamped = if px < min_px {
        min_px
    } else if px > ATLAS_MAX_PX {
        ATLAS_MAX_PX
    } else {
        px
    };
    let diff = clamped - baked_px;
    let abs_diff = if diff < 0.0 { -diff } else { diff };
    (clamped, abs_diff >= 0.5)
}

/// Halo radius in px for outline `level` at `face_px` (`TextStyle.HaloOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn halo_radius_px(level: i32, face_px: f32) -> f32 {
    if level <= 0 {
        return 0.0;
    }
    let ratio = face_px / DESIGN_FONT_PX;
    let unit = if ratio > 1.0 { ratio } else { 1.0 };
    (level as f32) * unit
}

/// Fill halo `(dx, dy)` offset pairs into `out` (returns floats written: 0, 16, or 32) (`TextStyle.HaloOffsets`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fill_halo_offsets(px: f32, out: &mut [f32]) -> usize {
    const DIRS: [f32; 16] = [
        -1.0, -1.0, 0.0, -1.0, 1.0, -1.0, -1.0, 0.0,
        1.0, 0.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0,
    ];
    if px <= 0.0 || out.len() < 16 {
        return 0;
    }
    let mut n = 0usize;
    let mut o = 0usize;
    while o < 16 {
        out[n] = DIRS[o] * px;
        out[n + 1] = DIRS[o + 1] * px;
        n += 2;
        o += 2;
    }
    if px > 1.5 && out.len() >= MAX_HALO_FLOATS {
        let half = px * 0.5;
        let mut o2 = 0usize;
        while o2 < 16 {
            out[n] = DIRS[o2] * half;
            out[n + 1] = DIRS[o2 + 1] * half;
            n += 2;
            o2 += 2;
        }
    }
    n
}

/// Compute normalized glyph UVs `(u0, v0, u1, v1)` for box `(x, y, w, h)` on a `side x side` sheet.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glyph_uv_rect(x: i32, y: i32, w: i32, h: i32, side: i32) -> (f32, f32, f32, f32) {
    if side <= 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let inv = side as f32;
    (
        (x as f32) / inv,
        (y as f32) / inv,
        ((x + w) as f32) / inv,
        ((y + h) as f32) / inv,
    )
}

/// Compute centre UV `(su, sv)` of the solid-white chrome block at `(sx, sy)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn solid_block_uv(sx: i32, sy: i32, side: i32) -> (f32, f32) {
    if side <= 0 {
        return (0.0, 0.0);
    }
    let inv = side as f32;
    let half = (ATLAS_SOLID_SIDE as f32) * 0.5;
    (((sx as f32) + half) / inv, ((sy as f32) + half) / inv)
}

/// Round-half-to-even coordinate snapping matching C# `MathF.Round` (`no_std`-safe).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_coord_f32(v: f32, snap: bool) -> f32 {
    if !snap || !v.is_finite() {
        return v;
    }
    let abs = if v < 0.0 { -v } else { v };
    if abs >= 8_388_608.0 {
        return v;
    }
    let trunc = v as i32;
    let frac = v - (trunc as f32);
    if frac > 0.5 {
        (trunc + 1) as f32
    } else if frac < -0.5 {
        (trunc - 1) as f32
    } else if frac == 0.5 {
        if (trunc & 1) != 0 { (trunc + 1) as f32 } else { trunc as f32 }
    } else if frac == -0.5 {
        if (trunc & 1) != 0 { (trunc - 1) as f32 } else { trunc as f32 }
    } else if trunc == 0 && v.is_sign_negative() {
        -0.0
    } else {
        trunc as f32
    }
}

/// Decode one UTF-16 scalar starting at `i` (returns `(codepoint, units_consumed)` matching `Rune.DecodeFromUtf16`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn decode_utf16_at(units: &[u16], i: usize) -> (i32, usize) {
    let u0 = units[i];
    if is_high_surrogate(u0) && i + 1 < units.len() && is_low_surrogate(units[i + 1]) {
        let hi = (u0 as u32) - 0xD800;
        let lo = (units[i + 1] as u32) - 0xDC00;
        ((0x10000 + (hi << 10) + lo) as i32, 2)
    } else if is_high_surrogate(u0) || is_low_surrogate(u0) {
        (0xFFFD, 1)
    } else {
        (u0 as i32, 1)
    }
}

/// Lookup glyph advance from a `GlyphAtlas`'s dense + sorted-sparse tables, falling back to `space_adv`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookup_glyph_advance(
    cp: i32,
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> f32 {
    if cp >= 0 && (cp as usize) < dense_adv.len() && (cp as usize) < dense_ok.len() {
        let idx = cp as usize;
        if dense_ok[idx] != 0 {
            return dense_adv[idx];
        }
        return space_adv;
    }
    if sparse_cp.len() == sparse_adv.len() {
        let idx = glyph_sparse_lookup(sparse_cp, cp);
        if idx >= 0 {
            return sparse_adv[idx as usize];
        }
    }
    space_adv
}

/// Measure UTF-16 text stripping NWN color tokens (`UiText.Measure`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn measure_colored_utf16(
    units: &[u16],
    spacing: f32,
    cp_table: &[u16; 128],
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> f32 {
    let mut w = 0.0f32;
    let mut i = 0usize;
    while i < units.len() {
        let tok = color_token_at_utf16(units, i, cp_table);
        if tok.len > 0 {
            i += tok.len as usize;
            continue;
        }
        let (cp, used) = decode_utf16_at(units, i);
        i += used;
        w += lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv) + spacing;
    }
    w
}

/// Measure raw UTF-16 typed text without stripping color tokens (`UiText.MeasureTyped`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn measure_typed_utf16(
    units: &[u16],
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> f32 {
    let mut w = 0.0f32;
    let mut i = 0usize;
    while i < units.len() {
        let (cp, used) = decode_utf16_at(units, i);
        i += used;
        w += lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv);
    }
    w
}

/// Longest tail UTF-16 start index fitting inside `width` (`UiText.TailFrom`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tail_from_utf16(
    units: &[u16],
    width: f32,
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> usize {
    let mut w = 0.0f32;
    let mut i = units.len();
    while i > 0 {
        let j = utf16_prev_boundary(units, i);
        let u0 = units[j];
        let a = if is_high_surrogate(u0) {
            if j + 1 < units.len() && is_low_surrogate(units[j + 1]) {
                let (cp, _) = decode_utf16_at(units, j);
                lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
            } else {
                0.0
            }
        } else if is_low_surrogate(u0) {
            0.0
        } else {
            lookup_glyph_advance(u0 as i32, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
        };
        if w + a > width {
            break;
        }
        w += a;
        i = j;
    }
    i
}

/// Adjust horizontal scroll offset so `caret` stays inside a `width` px view (`UiText.ScrollToCaret`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scroll_to_caret_utf16(
    units: &[u16],
    caret: i32,
    scroll: i32,
    width: f32,
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> usize {
    let n = units.len();
    let caret_u = if caret < 0 {
        0
    } else if (caret as usize) > n {
        n
    } else {
        caret as usize
    };
    let mut scroll_u = if scroll < 0 {
        0
    } else if (scroll as usize) > caret_u {
        caret_u
    } else {
        scroll as usize
    };
    scroll_u = utf16_snap_boundary(units, scroll_u);
    let visible = measure_typed_utf16(
        &units[scroll_u..caret_u],
        dense_adv,
        dense_ok,
        sparse_cp,
        sparse_adv,
        space_adv,
    );
    if visible > width {
        let mut w = 0.0f32;
        let mut i = caret_u;
        while i > 0 {
            let j = utf16_prev_boundary(units, i);
            let u0 = units[j];
            let a = if is_high_surrogate(u0) {
                if j + 1 < units.len() && is_low_surrogate(units[j + 1]) {
                    let (cp, _) = decode_utf16_at(units, j);
                    lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
                } else {
                    0.0
                }
            } else if is_low_surrogate(u0) {
                0.0
            } else {
                lookup_glyph_advance(u0 as i32, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
            };
            if w + a > width {
                break;
            }
            w += a;
            i = j;
        }
        scroll_u = i;
    } else if scroll_u > 0 {
        let mut tail_w = measure_typed_utf16(
            &units[scroll_u..],
            dense_adv,
            dense_ok,
            sparse_cp,
            sparse_adv,
            space_adv,
        );
        while scroll_u > 0 {
            let j = utf16_prev_boundary(units, scroll_u);
            let u0 = units[j];
            let a = if is_high_surrogate(u0) {
                if j + 1 < units.len() && is_low_surrogate(units[j + 1]) {
                    let (cp, _) = decode_utf16_at(units, j);
                    lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
                } else {
                    0.0
                }
            } else if is_low_surrogate(u0) {
                0.0
            } else {
                lookup_glyph_advance(u0 as i32, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv)
            };
            if tail_w + a > width {
                break;
            }
            tail_w += a;
            scroll_u = j;
        }
    }
    scroll_u
}

/// Closest UTF-16 caret index to `offset_x` from `from` (`UiText.IndexAt`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn index_at_utf16(
    units: &[u16],
    from: i32,
    offset_x: f32,
    dense_adv: &[f32],
    dense_ok: &[u8],
    sparse_cp: &[i32],
    sparse_adv: &[f32],
    space_adv: f32,
) -> usize {
    let n = units.len();
    let from_u = if from < 0 {
        0
    } else if (from as usize) > n {
        n
    } else {
        from as usize
    };
    if offset_x <= 0.0 {
        return from_u;
    }
    let mut pen = 0.0f32;
    let mut i = from_u;
    while i < n {
        let (cp, used) = decode_utf16_at(units, i);
        let a = lookup_glyph_advance(cp, dense_adv, dense_ok, sparse_cp, sparse_adv, space_adv);
        if offset_x < pen + a * 0.5 {
            return i;
        }
        pen += a;
        i += used;
    }
    n
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn font_weight_style_precedence_and_catalog_pick() {
        assert_eq!(clamp_weight(50, 100, 900), 100);
        assert_eq!(clamp_weight(950, 100, 900), 900);
        assert_eq!(clamp_weight(500, 100, 900), 500);
        assert_eq!(normalize_style(STYLE_AS_UI), STYLE_AS_UI);
        assert_eq!(normalize_style(STYLE_ITALIC), STYLE_ITALIC);
        assert_eq!(normalize_style(99), STYLE_NORMAL);
        assert_eq!(normalize_width_class(0), NORMAL_WIDTH);
        assert_eq!(normalize_width_class(3), 3);
        assert_eq!(effective_weight_and_style(400, 1, 0, 2), (400, 2));
        assert!(needs_synthetic_slant(true, false));
        assert!(!needs_synthetic_slant(true, true));

        assert_eq!(classify_face_key(true, true, false, false), FACE_KEY_BUILTIN);
        assert_eq!(classify_face_key(true, false, false, false), FACE_KEY_PLAIN);
        assert_eq!(classify_face_key(false, true, true, true), FACE_KEY_PLAIN);
        assert_eq!(classify_face_key(false, true, false, true), FACE_KEY_FAMILY_FACE);
        assert!(is_family_selectable(true, true, false, false));
        assert!(!is_family_selectable(false, true, true, true));

        assert_eq!(resolve_content_precedence(true, true, true), PREC_SERVER);
        assert_eq!(resolve_content_precedence(false, true, true), PREC_GAME);
        assert_eq!(resolve_content_precedence(false, false, true), PREC_INSTALLED);
        assert_eq!(resolve_content_precedence(false, false, false), PREC_NONE);
        assert!(!source_accepted_in_content(FONT_SOURCE_LOOSE));
        assert!(source_accepted_in_content(FONT_SOURCE_GAME));
        assert!(source_accepted_in_content(FONT_SOURCE_SERVER));

        // CSS nearest weight rules (E10 / E47 / E48).
        assert_eq!(nearest_weight(&[200, 400, 700], 450), 400);
        assert_eq!(nearest_weight(&[200, 400, 500, 700], 450), 500);
        assert_eq!(nearest_weight(&[200, 400, 700], 300), 200);
        assert_eq!(nearest_weight(&[200, 400, 700], 600), 700);
        assert_eq!(nearest_weight(&[200, 400, 700], 100), 200);
        assert_eq!(nearest_weight(&[200, 400, 700], 900), 700);
        assert_eq!(nearest_weight(&[], 400), 400);

        assert_eq!(pick_builtin_face(300, false), BUILTIN_EXTRALIGHT);
        assert_eq!(pick_builtin_face(400, false), BUILTIN_REGULAR);
        assert_eq!(pick_builtin_face(700, false), BUILTIN_BOLD);
        assert_eq!(pick_builtin_face(200, true), BUILTIN_OBLIQUE);
        assert_eq!(pick_builtin_face(700, true), BUILTIN_BOLD_OBLIQUE);

        // Catalog pick with variable font clamping and italic fallback.
        assert_eq!(
            pick_catalog_face(&[400, 400], &[0, 1], &[100, 0], &[900, 0], 650, false),
            (0, 650)
        );
        assert_eq!(
            pick_catalog_face(&[400, 700], &[0, 0], &[0, 0], &[0, 0], 600, true),
            (1, 700)
        );
        assert_eq!(pick_catalog_face(&[], &[], &[], &[], 400, false), (-1, 400));
    }

    #[test]
    fn fc_match_face_key_and_sfnt_parsers() {
        let m = parse_fc_match_bytes(b"  /usr/share/fonts/DejaVuSans.ttf:0 \n");
        assert_eq!(m.ok, 1);
        assert_eq!(&b"  /usr/share/fonts/DejaVuSans.ttf:0 \n"[m.path_start..m.path_end], b"/usr/share/fonts/DejaVuSans.ttf");
        assert_eq!(m.index, 0);
        assert_eq!(parse_fc_match_bytes(b":0").ok, 0);
        assert_eq!(parse_fc_match_bytes(b"foo:bar").ok, 0);

        let fk = parse_face_key_parts(b"DejaVu Sans|700|i");
        assert_eq!((fk.ok, fk.family_len, fk.weight, fk.italic), (1, 11, 700, 1));
        assert_eq!(parse_face_key_parts(b"default").ok, 0);
        assert_eq!(parse_face_key_parts(b"a|b|c").ok, 0);

        // Minimal OS/2 (64 bytes) with weight=700, width=3, italic bit=1.
        let mut os2 = [0u8; 64];
        os2[4..6].copy_from_slice(&700u16.to_be_bytes());
        os2[6..8].copy_from_slice(&3u16.to_be_bytes());
        os2[62..64].copy_from_slice(&1u16.to_be_bytes());
        // Minimal fvar with 1 axis ('wght', min=100, def=400, max=900).
        let mut fvar = [0u8; 32];
        fvar[4..6].copy_from_slice(&16u16.to_be_bytes());
        fvar[8..10].copy_from_slice(&1u16.to_be_bytes());
        fvar[10..12].copy_from_slice(&16u16.to_be_bytes());
        fvar[16..20].copy_from_slice(b"wght");
        fvar[20..24].copy_from_slice(&(100i32 << 16).to_be_bytes());
        fvar[28..32].copy_from_slice(&(900i32 << 16).to_be_bytes());
        let sm = sfnt_parse_os2_fvar(&os2, &fvar);
        assert_eq!((sm.weight, sm.width, sm.italic, sm.var_min, sm.var_max), (700, 3, 1, 100, 900));

        // Minimal name table with Mac Roman + Windows US English for id 4.
        let mut nt = vec![0u8; 6 + 24 + 8];
        nt[2..4].copy_from_slice(&2u16.to_be_bytes());
        nt[4..6].copy_from_slice(&30u16.to_be_bytes());
        // Record 0: Mac Roman id 4, len 2, off 0
        nt[6..8].copy_from_slice(&1u16.to_be_bytes());
        nt[12..14].copy_from_slice(&4u16.to_be_bytes());
        nt[14..16].copy_from_slice(&2u16.to_be_bytes());
        // Record 1: Win US English id 4, len 4, off 2
        nt[18..20].copy_from_slice(&3u16.to_be_bytes());
        nt[20..22].copy_from_slice(&1u16.to_be_bytes());
        nt[22..24].copy_from_slice(&0x0409u16.to_be_bytes());
        nt[24..26].copy_from_slice(&4u16.to_be_bytes());
        nt[26..28].copy_from_slice(&4u16.to_be_bytes());
        nt[28..30].copy_from_slice(&2u16.to_be_bytes());
        let nr = sfnt_find_name_record(&nt, 4);
        assert_eq!((nr.encoding, nr.off, nr.len), (NAME_ENC_UTF16BE, 32, 4));
    }

    #[test]
    fn atlas_pack_mips_interleave_and_bounds() {
        let ws = [10i32; 100];
        let hs = [10i32; 100];
        let mut xs = [0i32; 100];
        let mut ys = [0i32; 100];
        let plan = pack_boxes_grow(&ws, &hs, 64, &mut xs, &mut ys);
        assert_eq!(plan.side, 256);
        assert_eq!((plan.solid_x, plan.solid_y), (0, 0));
        assert_eq!((xs[0], ys[0]), (ATLAS_SOLID_SIDE + ATLAS_PAD, 0));
        for i in 0..100 {
            assert!(glyph_rect_in_sheet(xs[i], ys[i], ws[i], hs[i], plan.side));
        }
        assert_eq!(atlas_total_bytes(64), 2 * (64 * 64 + 32 * 32 + 16 * 16));

        let sub = clamp_coverage_subrect(-2, -2, 10, 10, 0, 0, 12, 12);
        assert_eq!((sub.ox, sub.oy, sub.cw, sub.ch), (2, 2, 8, 8));

        let mut lv0 = vec![0u8; 64];
        for y in 0..4 {
            for x in 0..4 {
                lv0[y * 8 + x] = 255;
            }
        }
        let mut lv1 = vec![0u8; 16];
        assert_eq!(build_mip_level(&lv0, 8, &mut lv1), 16);
        assert_eq!((lv1[0], lv1[1], lv1[2], lv1[4], lv1[5]), (255, 255, 0, 255, 255));
        lv0[1] = 0;
        lv0[8] = 0;
        lv0[9] = 0;
        build_mip_level(&lv0, 8, &mut lv1);
        assert_eq!(lv1[0], 64);

        let px = [1u8, 2, 3, 4];
        let fd = [10u8, 20, 30, 40];
        let mut rg8 = [0u8; 8];
        assert_eq!(interleave_rg8_rows(&px, &fd, &mut rg8, 2, 0, 2), 8);
        assert_eq!(rg8, [1, 10, 2, 20, 3, 30, 4, 40]);

        assert_eq!(advance_atlas_epoch(5), 6);
        assert_eq!(atlas_dirty_band_union(10, 20, 5, 25, 32), (5, 25));
        assert_eq!(snap_baseline_q16(32_768), 0); // 0.5 ties to even 0
        assert_eq!(snap_baseline_q16(65_536 + 32_768), 131_072); // 1.5 ties to even 2
    }

    #[test]
    fn text_style_uitext_tokens_resref_and_wrap() {
        assert_eq!(face_px_scaled(0, 18, 2.0), 36.0);
        assert_eq!(face_px_scaled(10, 18, 0.2), 6.0);
        assert_eq!(halo_radius_px(0, 18.0), 0.0);
        assert_eq!(halo_radius_px(1, 36.0), 2.0);
        let mut buf = [0.0f32; MAX_HALO_FLOATS];
        assert_eq!(fill_halo_offsets(0.0, &mut buf), 0);
        assert_eq!(fill_halo_offsets(1.0, &mut buf), 16);
        assert_eq!(fill_halo_offsets(4.0, &mut buf), 32);
        assert_eq!((buf[0], buf[16]), (-4.0, -2.0));

        let mut cname = [0u8; 17];
        let len = fill_c_resref(b"po_hu_m_99_t", &mut cname);
        assert_eq!(len, 13);
        assert_eq!(prefer_medium_portrait(&mut cname, len), 11);
        assert_eq!(cname[11], b'm');
        assert_eq!(cname[12], 0);

        let cp = [0u16; 128];
        let units: alloc::vec::Vec<u16> = "A<c\u{00ff}\u{0080}\u{0001}>B</c>A".encode_utf16().collect();
        let t0 = color_token_at_utf16(&units, 1, &cp);
        assert_eq!((t0.len, t0.open, t0.rgb), (6, 1, 0xFF8001));
        let t1 = color_token_at_utf16(&units, 8, &cp);
        assert_eq!((t1.len, t1.open), (4, 0));

        let mut stack = [0u32; COLOR_MAX_DEPTH];
        let mut depth = 0usize;
        assert_eq!(color_pen_apply(&mut stack, &mut depth, 0x336699, t0.len, t0.open != 0, t0.rgb), 0xFF8001);
        assert_eq!(color_pen_apply(&mut stack, &mut depth, 0x336699, t1.len, t1.open != 0, t1.rgb), 0x336699);

        let mut dense_adv = [0.0f32; 128];
        let mut dense_ok = [0u8; 128];
        for ch in [b'A', b'B', b'<', b'>', b'/', b'c'] {
            dense_adv[ch as usize] = 10.0;
            dense_ok[ch as usize] = 1;
        }
        assert_eq!(
            measure_colored_utf16(&units, 0.0, &cp, &dense_adv, &dense_ok, &[], &[], 10.0),
            30.0
        );
        assert_eq!(
            measure_typed_utf16(&units, &dense_adv, &dense_ok, &[], &[], 10.0),
            130.0
        );

        assert!(replay_cmd_valid(0, 12, 96, 0, 0, 0));
        assert!(!replay_cmd_valid(0, 13, 96, 0, 0, 0));
        assert!(replay_cmd_valid(0, 6, 48, UI_DRAW_KIND_ICON_PLT, 0, 10));
        assert!(!replay_cmd_valid(0, 6, 48, UI_DRAW_KIND_ICON_PLT, 2, 10));
        let sc = replay_scissor_rect(10, 20, -5, 30, 600);
        assert_eq!((sc.x, sc.y, sc.w, sc.h), (10, 550, 0, 30));

        let wb = next_wrap_break(&[10, 10, 5, 10, 10], &[0, 0, 1, 0, 0], 0, 30);
        assert_eq!((wb.end, wb.next), (2, 3));
        let el = ellipsis_prefix_len(&[10, 10, 10, 10], 25, 10);
        assert_eq!((el.prefix_len, el.truncated), (1, 1));
    }
}
