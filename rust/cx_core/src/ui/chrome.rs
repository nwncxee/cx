//! Verus-verified UI Chrome, Theme, Palettes, Color Tokens, and Skin/Nine-Slice geometry cores
//! (`managed/Ui/Theme.cs`, `UiChrome.cs`, `Skin.cs`, `ColorTokens.cs`, `PaletteShare.cs`,
//! `PaletteText.cs`, `NativeChrome.cs`, `PanelChrome.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Number of semantic colour roles in `CX.Ui.Role` (`PanelBg`..`Ok`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_COUNT: usize = 28;

/// Number of built-in flat palettes (`slate`, `ember`, `moss`, `wine`, `ash`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILTIN_PALETTE_COUNT: usize = 5;

/// Maximum inline colour nesting depth (`ColorTokens.MaxDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLOR_TOKEN_MAX_DEPTH: usize = 16;

/// Maximum palette identifier length (`Theme.ValidId`, 1..=10).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PALETTE_ID_MAX_LEN: usize = 10;

/// Maximum palette display label length (`PaletteText`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PALETTE_LABEL_MAX_LEN: usize = 32;

/// Maximum NWN resref length (`Skin.Exists`, 1..=16).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESREF_MAX_LEN: usize = 16;

/// `cxpal_` resref prefix length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PALETTE_PREFIX_LEN: usize = 6;

/// Resource source kinds matching `CX.Alloy.TexLoadRead`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_KIND_ERF: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_KIND_NWSYNC: i32 = 5;

/// Role indices matching `CX.Ui.Role`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_PANEL_BG: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_BORDER: usize = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_HEADER_BG: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_CAT_BG: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_SUB_BG: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_COL_BORDER: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_NAV_ON: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_ACCENT: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_ACCENT2: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_INPUT: usize = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_SELECTED: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_TX: usize = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_TX2: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_TX3: usize = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_GRIP: usize = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_HI: usize = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_TOGGLE_OFF: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_FRAME: usize = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_FRAME2: usize = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_TRACK: usize = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_LIST_BG: usize = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_MASTER_BG: usize = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_STRIP_BG: usize = 22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_STRIP_BORDER: usize = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_WARN: usize = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_OFF: usize = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_BADGE_FRAME: usize = 26;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROLE_OK: usize = 27;

/// Native skin part indices matching `CX.Ui.NativeChrome`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_FRAME: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_HEADER: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_TAB: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_BUTTON: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_BUTTON_HOT: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_BUTTON_ON: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_BUTTON_ON_HOT: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_CLOSE: i32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_EDIT: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_TROUGH: i32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_THUMB: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_UP: i32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_DOWN: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_SLIDER: i32 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NATIVE_PART_COUNT: i32 = 14;

/// Palette text line parse outcome kinds (`PaletteText.TryParse`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_EMPTY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_NAME: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_BASE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_ROLE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_ERR_NO_EQ: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_ERR_BAD_ROLE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAL_LINE_ERR_BAD_HEX: u8 = 6;

/// Float chrome constants matching `UiChrome` / `NativeChrome`.
pub const ALPHA_VISIBLE_EPS: f32 = 0.005;
pub const FRAME_INSET: f32 = 3.0;
pub const NATIVE_BAR_PX: f32 = 18.0;
pub const NATIVE_PAD_X: f32 = 4.0;
pub const NATIVE_PAD_Y: f32 = 2.0;
pub const NATIVE_MIN_THUMB: f32 = 16.0;
pub const FLAT_MIN_THUMB: f32 = 14.0;

/// Built-in Slate 24-bit RGB palette matching `Theme.SlateRgb`.
pub const SLATE_RGB: [u32; ROLE_COUNT] = [
    0x0d0f17, 0x2a3350, 0x1a1f29, 0x0a0c14, 0x0f121c, 0x1f2740, 0x192040, 0x335785, 0x4a78b4,
    0x050508, 0x38669e, 0xd8dee9, 0x8a93a6, 0x5a6274, 0xb8c0cc, 0xeaf0f8, 0x2a2f3d, 0x3a4460,
    0x2f3850, 0x1e2333, 0x05060a, 0x10141f, 0x1a160e, 0x3a3020, 0xd9a35a, 0x6c7385, 0x3a3f4d,
    0x7fb87a,
];

/// Built-in Native 24-bit RGB palette matching `Theme.NativeRgb`.
pub const NATIVE_RGB: [u32; ROLE_COUNT] = [
    0x000000, 0xad8e60, 0x1f4261, 0x000000, 0x0a0a0a, 0x522f13, 0x1a2333, 0xad8e60, 0xffcf64,
    0x000000, 0x1f4261, 0xf8f8f8, 0xc8c8c8, 0x8a8070, 0xb38650, 0xffffff, 0x2e2618, 0xb38650,
    0x815537, 0x000000, 0x000000, 0x0a0806, 0x1a160e, 0x3a3020, 0xd9a35a, 0x7a7060, 0x633e1e,
    0x7fb87a,
];

/// Inline `<cRGB>` / `</c>` parse result over UTF-16 code units (`ColorTokens.At`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct InlineTokenParse {
    pub len: u32,
    pub rgb: u32,
    pub open: u8,
    pub needs_map: u8,
    pub _pad: [u8; 2],
}

/// One parsed line of a `cxpal_<id>.txt` palette file (`PaletteText.TryParse`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedPaletteLine {
    pub kind: u8,
    pub _pad0: [u8; 3],
    pub role_idx: i32,
    pub rgba: u32,
    pub key_start: u32,
    pub key_end: u32,
    pub val_start: u32,
    pub val_end: u32,
}

/// Clamped nine-slice border sizes and resulting non-negative inner rect dimensions.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NineSliceBorders {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
    pub inner_w: i32,
    pub inner_h: i32,
}

/// Clamped exterior drop-shadow bounds in integer pixel coordinates.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ShadowBoundsI32 {
    pub lead: i32,
    pub rx1: i32,
    pub by1: i32,
    pub has_right: u8,
    pub has_bottom: u8,
    pub has_corner: u8,
    pub _pad: u8,
}

/// Textured quad emitted by nine-slice or tiled sub-rect skin plans.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SkinQuad {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

/// Flat bevel/outline rect with RGB + alpha multiplier (`PanelChrome`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ChromeFillRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub rgb: u32,
    pub alpha: f32,
}

/// Exterior drop-shadow gradient strip (`PanelChrome.DropShadowClamped`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ShadowStrip {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub tl_a: f32,
    pub tr_a: f32,
    pub br_a: f32,
    pub bl_a: f32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExInlineTokenParse(InlineTokenParse);

#[verifier::external_type_specification]
pub struct ExParsedPaletteLine(ParsedPaletteLine);

#[verifier::external_type_specification]
pub struct ExNineSliceBorders(NineSliceBorders);

#[verifier::external_type_specification]
pub struct ExShadowBoundsI32(ShadowBoundsI32);

pub open spec fn spec_pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32))
}

pub open spec fn spec_unpack_rgba(c: u32) -> (u8, u8, u8, u8) {
    (
        ((c >> 24u32) & 0xFFu32) as u8,
        ((c >> 16u32) & 0xFFu32) as u8,
        ((c >> 8u32) & 0xFFu32) as u8,
        (c & 0xFFu32) as u8,
    )
}

pub open spec fn spec_pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    (((r as u32) << 16u32) | ((g as u32) << 8u32) | (b as u32))
}

pub open spec fn spec_unpack_rgb(rgb: u32) -> (u8, u8, u8) {
    (
        ((rgb >> 16u32) & 0xFFu32) as u8,
        ((rgb >> 8u32) & 0xFFu32) as u8,
        (rgb & 0xFFu32) as u8,
    )
}

pub open spec fn spec_scale_alpha(a: u8, ra: u8) -> u8 {
    if a == 255u8 {
        ra
    } else if ra == 255u8 {
        a
    } else {
        (((a as int) * (ra as int) + 127) / 255) as u8
    }
}

pub open spec fn spec_hex_nibble(b: u8) -> int {
    if b'0' <= b && b <= b'9' {
        (b - b'0') as int
    } else if b'a' <= b && b <= b'f' {
        (b - b'a' + 10) as int
    } else if b'A' <= b && b <= b'F' {
        (b - b'A' + 10) as int
    } else {
        -1
    }
}

pub open spec fn spec_parse_hex_color(s: Seq<u8>) -> Option<u32> {
    if s.len() == 7 && s[0] == b'#'
        && spec_hex_nibble(s[1]) >= 0 && spec_hex_nibble(s[2]) >= 0
        && spec_hex_nibble(s[3]) >= 0 && spec_hex_nibble(s[4]) >= 0
        && spec_hex_nibble(s[5]) >= 0 && spec_hex_nibble(s[6]) >= 0
    {
        let r = (spec_hex_nibble(s[1]) * 16 + spec_hex_nibble(s[2])) as u8;
        let g = (spec_hex_nibble(s[3]) * 16 + spec_hex_nibble(s[4])) as u8;
        let b = (spec_hex_nibble(s[5]) * 16 + spec_hex_nibble(s[6])) as u8;
        Some(spec_pack_rgba(r, g, b, 255u8))
    } else if s.len() == 9 && s[0] == b'#'
        && spec_hex_nibble(s[1]) >= 0 && spec_hex_nibble(s[2]) >= 0
        && spec_hex_nibble(s[3]) >= 0 && spec_hex_nibble(s[4]) >= 0
        && spec_hex_nibble(s[5]) >= 0 && spec_hex_nibble(s[6]) >= 0
        && spec_hex_nibble(s[7]) >= 0 && spec_hex_nibble(s[8]) >= 0
    {
        let r = (spec_hex_nibble(s[1]) * 16 + spec_hex_nibble(s[2])) as u8;
        let g = (spec_hex_nibble(s[3]) * 16 + spec_hex_nibble(s[4])) as u8;
        let b = (spec_hex_nibble(s[5]) * 16 + spec_hex_nibble(s[6])) as u8;
        let a = (spec_hex_nibble(s[7]) * 16 + spec_hex_nibble(s[8])) as u8;
        Some(spec_pack_rgba(r, g, b, a))
    } else {
        None
    }
}

pub open spec fn spec_is_palette_id_byte(b: u8) -> bool {
    (b'a' <= b && b <= b'z') || (b'0' <= b && b <= b'9') || b == b'_'
}

pub open spec fn spec_ascii_lower(b: u8) -> u8 {
    if b'A' <= b && b <= b'Z' {
        (b + 32) as u8
    } else {
        b
    }
}

/// Packing then unpacking RGBA is the identity on `(r, g, b, a)`.
pub proof fn lemma_pack_unpack_rgba_bijection(r: u8, g: u8, b: u8, a: u8)
    ensures
        spec_unpack_rgba(spec_pack_rgba(r, g, b, a)) == (r, g, b, a),
{
    let c = spec_pack_rgba(r, g, b, a);
    assert(((c >> 24u32) & 0xFFu32) as u8 == r) by (bit_vector)
        requires c == (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32));
    assert(((c >> 16u32) & 0xFFu32) as u8 == g) by (bit_vector)
        requires c == (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32));
    assert(((c >> 8u32) & 0xFFu32) as u8 == b) by (bit_vector)
        requires c == (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32));
    assert((c & 0xFFu32) as u8 == a) by (bit_vector)
        requires c == (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32));
}

/// Unpacking then repacking RGBA is the identity on any `u32`.
pub proof fn lemma_unpack_pack_rgba_bijection(c: u32)
    ensures
        ({
            let (r, g, b, a) = spec_unpack_rgba(c);
            spec_pack_rgba(r, g, b, a) == c
        }),
{
    let r = ((c >> 24u32) & 0xFFu32) as u8;
    let g = ((c >> 16u32) & 0xFFu32) as u8;
    let b = ((c >> 8u32) & 0xFFu32) as u8;
    let a = (c & 0xFFu32) as u8;
    assert((((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | (a as u32)) == c) by (bit_vector)
        requires
            r == ((c >> 24u32) & 0xFFu32) as u8,
            g == ((c >> 16u32) & 0xFFu32) as u8,
            b == ((c >> 8u32) & 0xFFu32) as u8,
            a == (c & 0xFFu32) as u8;
}

/// Packing then unpacking 24-bit RGB is a bijection on `[0, 0xFF_FFFF]`.
pub proof fn lemma_pack_unpack_rgb_bijection(r: u8, g: u8, b: u8, rgb: u32)
    requires
        rgb <= 0xFF_FFFFu32,
    ensures
        spec_pack_rgb(r, g, b) <= 0xFF_FFFFu32,
        spec_unpack_rgb(spec_pack_rgb(r, g, b)) == (r, g, b),
        ({
            let (ur, ug, ub) = spec_unpack_rgb(rgb);
            spec_pack_rgb(ur, ug, ub) == rgb
        }),
{
    let p = spec_pack_rgb(r, g, b);
    assert(p <= 0xFF_FFFFu32
        && ((p >> 16u32) & 0xFFu32) as u8 == r
        && ((p >> 8u32) & 0xFFu32) as u8 == g
        && (p & 0xFFu32) as u8 == b) by (bit_vector)
        requires p == (((r as u32) << 16u32) | ((g as u32) << 8u32) | (b as u32));
    let ur = ((rgb >> 16u32) & 0xFFu32) as u8;
    let ug = ((rgb >> 8u32) & 0xFFu32) as u8;
    let ub = (rgb & 0xFFu32) as u8;
    assert((((ur as u32) << 16u32) | ((ug as u32) << 8u32) | (ub as u32)) == rgb) by (bit_vector)
        requires
            rgb <= 0xFF_FFFFu32,
            ur == ((rgb >> 16u32) & 0xFFu32) as u8,
            ug == ((rgb >> 8u32) & 0xFFu32) as u8,
            ub == (rgb & 0xFFu32) as u8;
}

/// Alpha scaling is commutative and never exceeds either operand.
pub proof fn lemma_scale_alpha_properties(a: u8, ra: u8)
    ensures
        spec_scale_alpha(a, ra) == spec_scale_alpha(ra, a),
        spec_scale_alpha(a, ra) <= a,
        spec_scale_alpha(a, ra) <= ra,
        (a == 0u8 || ra == 0u8) ==> spec_scale_alpha(a, ra) == 0u8,
{
    if a != 255u8 && ra != 255u8 {
        assert((a as int) * (ra as int) == (ra as int) * (a as int)) by (nonlinear_arith);
        assert(((a as int) * (ra as int) + 127) / 255 <= a as int) by (nonlinear_arith)
            requires 0 <= a < 255, 0 <= ra < 255;
        assert(((a as int) * (ra as int) + 127) / 255 <= ra as int) by (nonlinear_arith)
            requires 0 <= a < 255, 0 <= ra < 255;
        assert((a == 0u8 || ra == 0u8) ==> ((a as int) * (ra as int) + 127) / 255 == 0) by (nonlinear_arith)
            requires 0 <= a < 255, 0 <= ra < 255;
    }
}

} // verus!

// ---------------------------------------------------------------------------
// 1. Color channel packing/unpacking, alpha scaling, and hex encoding/decoding
// ---------------------------------------------------------------------------

/// Pack `(r, g, b, a)` channels into `0xRRGGBBAA`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_pack_rgba(r, g, b, a),
        spec_unpack_rgba(res) == (r, g, b, a),
))]
pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_unpack_rgba_bijection(r, g, b, a);
    }
    ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32)
}

/// Unpack `0xRRGGBBAA` into `(r, g, b, a)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_unpack_rgba(c),
        spec_pack_rgba(res.0, res.1, res.2, res.3) == c,
))]
pub const fn unpack_rgba(c: u32) -> (u8, u8, u8, u8) {
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_unpack_pack_rgba_bijection(c);
    }
    (
        ((c >> 24) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    )
}

/// Pack `(r, g, b)` channels into 24-bit `0xRRGGBB`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_pack_rgb(r, g, b),
        res <= 0xFF_FFFFu32,
        spec_unpack_rgb(res) == (r, g, b),
))]
pub const fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_unpack_rgb_bijection(r, g, b, 0u32);
    }
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Unpack 24-bit `0xRRGGBB` into `(r, g, b)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_unpack_rgb(rgb),
        rgb <= 0xFF_FFFFu32 ==> spec_pack_rgb(res.0, res.1, res.2) == rgb,
))]
pub const fn unpack_rgb(rgb: u32) -> (u8, u8, u8) {
    #[cfg(verus_keep_ghost)]
    proof! {
        if rgb <= 0xFF_FFFFu32 {
            lemma_pack_unpack_rgb_bijection(0u8, 0u8, 0u8, rgb);
        }
    }
    (
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

/// Extract 24-bit `0xRRGGBB` from `0xRRGGBBAA`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == (rgba >> 8u32),
        res <= 0xFF_FFFFu32,
))]
pub const fn rgba_rgb(rgba: u32) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((rgba >> 8u32) <= 0xFF_FFFFu32) by (bit_vector);
    }
    rgba >> 8
}

/// Extract alpha byte `0..=255` from `0xRRGGBBAA`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == (rgba & 0xFFu32) as u8,
))]
pub const fn rgba_alpha(rgba: u32) -> u8 {
    (rgba & 0xFF) as u8
}

/// Combine 24-bit `0xRRGGBB` with alpha byte `a` into `0xRRGGBBAA`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (res & 0xFFu32) == (a as u32),
        (res & 0xFFu32) as u8 == a,
        rgb <= 0xFF_FFFFu32 ==> (res >> 8u32) == rgb,
))]
pub const fn rgb_with_alpha(rgb: u32, a: u8) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        let out = ((rgb & 0xFF_FFFFu32) << 8u32) | (a as u32);
        assert((out & 0xFFu32) == (a as u32)) by (bit_vector)
            requires out == (((rgb & 0xFF_FFFFu32) << 8u32) | (a as u32));
        assert((out & 0xFFu32) as u8 == a) by (bit_vector)
            requires out == (((rgb & 0xFF_FFFFu32) << 8u32) | (a as u32));
        assert(rgb <= 0xFF_FFFFu32 ==> (out >> 8u32) == rgb) by (bit_vector)
            requires out == (((rgb & 0xFF_FFFFu32) << 8u32) | (a as u32));
    }
    ((rgb & 0xFF_FFFF) << 8) | (a as u32)
}

/// Make a 24-bit `0xRRGGBB` colour opaque (`0xRRGGBBFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (res & 0xFFu32) == 0xFFu32,
        rgb <= 0xFF_FFFFu32 ==> (res >> 8u32) == rgb,
))]
pub const fn rgb_opaque(rgb: u32) -> u32 {
    rgb_with_alpha(rgb, 0xFF)
}

/// Scale caller alpha `a` by palette role alpha `ra` (exact when either is `0xFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_scale_alpha(a, ra),
        a == 255u8 ==> res == ra,
        ra == 255u8 ==> res == a,
        (a == 0u8 || ra == 0u8) ==> res == 0u8,
        res <= a && res <= ra,
))]
pub const fn scale_alpha(a: u8, ra: u8) -> u8 {
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_scale_alpha_properties(a, ra);
    }
    if a == 0xFF {
        ra
    } else if ra == 0xFF {
        a
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (a as int) * (ra as int) + 127 <= 254 * 254 + 127) by (nonlinear_arith)
                requires 0 <= a < 255, 0 <= ra < 255;
            assert(((a as int) * (ra as int) + 127) / 255 <= 254) by (nonlinear_arith)
                requires 0 <= a < 255, 0 <= ra < 255;
        }
        (((a as u32) * (ra as u32) + 127) / 255) as u8
    }
}

/// Apply caller alpha `a` to a packed palette colour `role_rgba` (`Theme.Rgba`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (res >> 8u32) == (role_rgba >> 8u32),
        (res & 0xFFu32) as u8 == spec_scale_alpha(a, (role_rgba & 0xFFu32) as u8),
))]
pub const fn apply_role_alpha(role_rgba: u32, a: u8) -> u32 {
    let ra = (role_rgba & 0xFF) as u8;
    let eff = scale_alpha(a, ra);
    #[cfg(verus_keep_ghost)]
    proof! {
        let out = (role_rgba & !0xFFu32) | (eff as u32);
        assert((out >> 8u32) == (role_rgba >> 8u32)) by (bit_vector)
            requires out == ((role_rgba & !0xFFu32) | (eff as u32));
        assert((out & 0xFFu32) as u8 == eff) by (bit_vector)
            requires out == ((role_rgba & !0xFFu32) | (eff as u32));
    }
    (role_rgba & !0xFFu32) | (eff as u32)
}

/// Clamp any signed integer alpha value into `[0, 255]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        v <= 0 ==> res == 0u8,
        v >= 255 ==> res == 255u8,
        (0 <= v && v <= 255) ==> res == v as u8,
))]
pub const fn clamp_alpha_i32(v: i32) -> u8 {
    if v <= 0 {
        0
    } else if v >= 255 {
        255
    } else {
        v as u8
    }
}

/// Decode one ASCII hex digit into `0..=15`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res as int == spec_hex_nibble(b),
        res == -1 || (0 <= res && res <= 15),
))]
pub const fn hex_nibble(b: u8) -> i32 {
    if b >= b'0' && b <= b'9' {
        (b - b'0') as i32
    } else if b >= b'a' && b <= b'f' {
        (b - b'a' + 10) as i32
    } else if b >= b'A' && b <= b'F' {
        (b - b'A' + 10) as i32
    } else {
        -1
    }
}

/// Encode a nibble `0..=15` into lowercase ASCII hex (`'0'..'9'`, `'a'..'f'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        n < 16u8,
    ensures
        spec_hex_nibble(res) == n as int,
        (b'0' <= res && res <= b'9') || (b'a' <= res && res <= b'f'),
))]
pub const fn nibble_to_lower_hex(n: u8) -> u8 {
    if n < 10 {
        b'0' + n
    } else {
        b'a' + (n - 10)
    }
}

/// Parse `#RRGGBB` (opaque, alpha `0xFF`) or `#RRGGBBAA` into packed `0xRRGGBBAA`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_parse_hex_color(s@),
        (s@.len() != 7 && s@.len() != 9) ==> res.is_none(),
        (s@.len() > 0 && s@[0] != b'#') ==> res.is_none(),
        (s@.len() == 7 && res.is_some()) ==> ((res.unwrap() & 0xFFu32) == 0xFFu32),
))]
pub fn parse_hex_color(s: &[u8]) -> Option<u32> {
    let n = s.len();
    if (n != 7 && n != 9) || s[0] != b'#' {
        return None;
    }
    let d1 = hex_nibble(s[1]);
    let d2 = hex_nibble(s[2]);
    let d3 = hex_nibble(s[3]);
    let d4 = hex_nibble(s[4]);
    let d5 = hex_nibble(s[5]);
    let d6 = hex_nibble(s[6]);
    if d1 < 0 || d2 < 0 || d3 < 0 || d4 < 0 || d5 < 0 || d6 < 0 {
        return None;
    }
    let r = (d1 * 16 + d2) as u8;
    let g = (d3 * 16 + d4) as u8;
    let b = (d5 * 16 + d6) as u8;
    if n == 7 {
        let c = pack_rgba(r, g, b, 0xFF);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((c & 0xFFu32) == 0xFFu32) by (bit_vector)
                requires c == (((r as u32) << 24u32) | ((g as u32) << 16u32) | ((b as u32) << 8u32) | 0xFFu32);
        }
        Some(c)
    } else {
        let d7 = hex_nibble(s[7]);
        let d8 = hex_nibble(s[8]);
        if d7 < 0 || d8 < 0 {
            return None;
        }
        let a = (d7 * 16 + d8) as u8;
        Some(pack_rgba(r, g, b, a))
    }
}

/// Format packed `0xRRGGBBAA` as `#rrggbb` when opaque (`alpha == 0xFF`), or `#rrggbbaa` otherwise.
/// Returns written byte count (`7` or `9`) and proves exact parse roundtrip.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    ensures
        (rgba & 0xFFu32) == 0xFFu32 ==> len == 7usize,
        (rgba & 0xFFu32) != 0xFFu32 ==> len == 9usize,
        len == 7usize || len == 9usize,
        final(out)@[0] == b'#',
        spec_parse_hex_color(final(out)@.subrange(0, len as int)) == Some(rgba),
))]
pub fn format_hex_color(rgba: u32, out: &mut [u8; 9]) -> usize {
    let (r, g, b, a) = unpack_rgba(rgba);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r >> 4u8) < 16u8 && (r & 0x0Fu8) < 16u8
            && (g >> 4u8) < 16u8 && (g & 0x0Fu8) < 16u8
            && (b >> 4u8) < 16u8 && (b & 0x0Fu8) < 16u8
            && (a >> 4u8) < 16u8 && (a & 0x0Fu8) < 16u8) by (bit_vector);
        assert(((rgba & 0xFFu32) == 0xFFu32) <==> (a == 0xFFu8)) by (bit_vector)
            requires a == (rgba & 0xFFu32) as u8;
    }
    out[0] = b'#';
    out[1] = nibble_to_lower_hex(r >> 4);
    out[2] = nibble_to_lower_hex(r & 0x0F);
    out[3] = nibble_to_lower_hex(g >> 4);
    out[4] = nibble_to_lower_hex(g & 0x0F);
    out[5] = nibble_to_lower_hex(b >> 4);
    out[6] = nibble_to_lower_hex(b & 0x0F);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((r >> 4u8) as int) * 16 + ((r & 0x0Fu8) as int) == r as int) by (bit_vector);
        assert(((g >> 4u8) as int) * 16 + ((g & 0x0Fu8) as int) == g as int) by (bit_vector);
        assert(((b >> 4u8) as int) * 16 + ((b & 0x0Fu8) as int) == b as int) by (bit_vector);
    }
    if a == 0xFF {
        7
    } else {
        out[7] = nibble_to_lower_hex(a >> 4);
        out[8] = nibble_to_lower_hex(a & 0x0F);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(((a >> 4u8) as int) * 16 + ((a & 0x0Fu8) as int) == a as int) by (bit_vector);
        }
        9
    }
}

// ---------------------------------------------------------------------------
// 2. Inline ColorTokens parsing & engine-text decoding (UTF-16)
// ---------------------------------------------------------------------------

/// Length of a raw-byte inline colour token at UTF-16 index `i` (`0`, `4` for `</c>`, or `6` for `<cRGB>`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        i <= s@.len(),
    ensures
        res == 0usize || res == 4usize || res == 6usize,
        i + res <= s@.len(),
        res == 4usize ==> (s@[i as int] == b'<' as u16 && s@[i as int + 1] == b'/' as u16
            && s@[i as int + 2] == b'c' as u16 && s@[i as int + 3] == b'>' as u16),
        res == 6usize ==> (s@[i as int] == b'<' as u16 && s@[i as int + 1] == b'c' as u16
            && s@[i as int + 5] == b'>' as u16
            && s@[i as int + 2] <= 0xFFu16 && s@[i as int + 3] <= 0xFFu16 && s@[i as int + 4] <= 0xFFu16),
))]
pub fn raw_inline_token_len_u16(s: &[u16], i: usize) -> usize {
    let rem = s.len() - i;
    if rem < 4 || s[i] != b'<' as u16 {
        return 0;
    }
    if s[i + 1] == b'/' as u16 && s[i + 2] == b'c' as u16 && s[i + 3] == b'>' as u16 {
        return 4;
    }
    if rem >= 6
        && s[i + 1] == b'c' as u16
        && s[i + 5] == b'>' as u16
        && s[i + 2] <= 0xFF
        && s[i + 3] <= 0xFF
        && s[i + 4] <= 0xFF
    {
        return 6;
    }
    0
}

/// Map a UTF-16 colour char to its NWN codepage byte (`0..=255`), `-1` if unmapped, or `-2` if `cp_table` is needed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        ch <= 0xFFu16 ==> res == ch as i32,
        (ch > 0xFFu16 && !has_cp) ==> res == -2i32,
        res == -2i32 || res == -1i32 || (0 <= res && res < 256),
))]
pub fn codepage_byte_of_u16(ch: u16, has_cp: bool, cp_table: &[i32; 128]) -> i32 {
    if ch <= 0xFF {
        return ch as i32;
    }
    if !has_cp {
        return -2;
    }
    let target = ch as i32;
    let mut k: usize = 0;
    while k < 128 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= k <= 128,
                ch > 0xFFu16,
                has_cp,
            ]);
            verus_builtin::decreases(128 - k);
        });
        if cp_table[k] == target {
            return (k + 0x80) as i32;
        }
        k += 1;
    }
    -1
}

/// Parse an inline NWN colour token at UTF-16 index `i` (`ColorTokens.At`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        i <= s@.len(),
    ensures
        res.len == 0u32 || res.len == 4u32 || res.len == 6u32,
        i + (res.len as usize) <= s@.len(),
        res.open != 0u8 ==> (res.len == 6u32 && res.rgb <= 0xFF_FFFFu32 && res.needs_map == 0u8),
        res.needs_map != 0u8 ==> (res.len == 0u32 && res.open == 0u8),
))]
pub fn parse_inline_token_u16(
    s: &[u16],
    i: usize,
    has_cp: bool,
    cp_table: &[i32; 128],
) -> InlineTokenParse {
    let rem = s.len() - i;
    if rem < 4 || s[i] != b'<' as u16 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    if s[i + 1] == b'/' as u16 && s[i + 2] == b'c' as u16 && s[i + 3] == b'>' as u16 {
        return InlineTokenParse {
            len: 4,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    if rem < 6 || s[i + 1] != b'c' as u16 || s[i + 5] != b'>' as u16 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    let r = codepage_byte_of_u16(s[i + 2], has_cp, cp_table);
    if r == -2 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 1,
            _pad: [0; 2],
        };
    }
    if r < 0 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    let g = codepage_byte_of_u16(s[i + 3], has_cp, cp_table);
    if g == -2 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 1,
            _pad: [0; 2],
        };
    }
    if g < 0 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    let b = codepage_byte_of_u16(s[i + 4], has_cp, cp_table);
    if b == -2 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 1,
            _pad: [0; 2],
        };
    }
    if b < 0 {
        return InlineTokenParse {
            len: 0,
            rgb: 0,
            open: 0,
            needs_map: 0,
            _pad: [0; 2],
        };
    }
    InlineTokenParse {
        len: 6,
        rgb: pack_rgb(r as u8, g as u8, b as u8),
        open: 1,
        needs_map: 0,
        _pad: [0; 2],
    }
}

/// Apply one inline colour open/close transition to a bounded pen stack (`ColorTokens.Pen.Step`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        *old(depth) <= old(stack)@.len(),
    ensures
        *final(depth) <= final(stack)@.len(),
        final(stack)@.len() == old(stack)@.len(),
        !open ==> (*final(depth) == if *old(depth) > 0 { *old(depth) - 1 } else { 0 }),
        (open && *old(depth) < old(stack)@.len()) ==> (*final(depth) == *old(depth) + 1 && final(stack)@[*old(depth) as int] == rgb),
        (open && *old(depth) == old(stack)@.len()) ==> (*final(depth) == *old(depth)),
))]
pub fn step_pen_stack(stack: &mut [u32], depth: &mut usize, open: bool, rgb: u32) {
    if !open {
        if *depth > 0 {
            *depth -= 1;
        }
    } else if *depth < stack.len() {
        stack[*depth] = rgb;
        *depth += 1;
    }
}

/// Active RGB colour for `ColorTokens.Pen.Rgb`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        depth <= stack@.len(),
    ensures
        depth == 0 ==> res == base_rgb,
        depth > 0 ==> res == stack@[(depth - 1) as int],
))]
pub fn pen_current_rgb(stack: &[u32], depth: usize, base_rgb: u32) -> u32 {
    if depth > 0 {
        stack[depth - 1]
    } else {
        base_rgb
    }
}

/// True when `decode_engine_text_u16` would modify at least one non-token code unit in `0x80..=0xFF`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
    ensures
        raw@.len() == 0 ==> !changed,
))]
pub fn decode_engine_text_needs_change(raw: &[u16], cp_map: &[u16; 128]) -> bool {
    let n = raw.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([n == raw@.len(), 0 <= i <= n]);
            verus_builtin::decreases(n - i);
        });
        let tok = raw_inline_token_len_u16(raw, i);
        if tok > 0 {
            i += tok;
            continue;
        }
        let c = raw[i];
        if c >= 0x80 && c <= 0xFF {
            let mapped = cp_map[(c - 0x80) as usize];
            if mapped != c {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Decode Latin-1 engine text into `out` while preserving `<cRGB>` and `</c>` tokens verbatim.
/// Returns `true` if any code unit changed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
    requires
        old(out)@.len() == raw@.len(),
    ensures
        final(out)@.len() == raw@.len(),
        raw@.len() == 0 ==> !changed,
))]
pub fn decode_engine_text_u16(raw: &[u16], cp_map: &[u16; 128], out: &mut [u16]) -> bool {
    let n = raw.len();
    let mut i: usize = 0;
    let mut changed = false;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == raw@.len(),
                out@.len() == n,
                0 <= i <= n,
                n == 0 ==> !changed,
            ]);
            verus_builtin::decreases(n - i);
        });
        let tok = raw_inline_token_len_u16(raw, i);
        if tok > 0 {
            let mut k: usize = 0;
            while k < tok {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        n == raw@.len(),
                        out@.len() == n,
                        i + tok <= n,
                        0 <= k <= tok,
                    ]);
                    verus_builtin::decreases(tok - k);
                });
                out[i + k] = raw[i + k];
                k += 1;
            }
            i += tok;
            continue;
        }
        let c = raw[i];
        if c >= 0x80 && c <= 0xFF {
            let mapped = cp_map[(c - 0x80) as usize];
            out[i] = mapped;
            if mapped != c {
                changed = true;
            }
        } else {
            out[i] = c;
        }
        i += 1;
    }
    changed
}

// ---------------------------------------------------------------------------
// 3. Palette IDs, Role names, PaletteText parsing & roundtrip formatting
// ---------------------------------------------------------------------------

/// True if `b` is allowed in a palette identifier (`a-z`, `0-9`, `_`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> spec_is_palette_id_byte(b),
))]
pub const fn is_palette_id_byte(b: u8) -> bool {
    (b >= b'a' && b <= b'z') || (b >= b'0' && b <= b'9') || b == b'_'
}

/// Validate a palette id (`Theme.ValidId`: 1..=10 bytes of `a-z`, `0-9`, `_`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (1 <= s@.len() && s@.len() <= PALETTE_ID_MAX_LEN
            && forall|k: int| 0 <= k < s@.len() ==> spec_is_palette_id_byte(s@[k])),
))]
pub fn is_valid_palette_id(s: &[u8]) -> bool {
    let n = s.len();
    if n == 0 || n > PALETTE_ID_MAX_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == s@.len(),
                1 <= n <= PALETTE_ID_MAX_LEN,
                0 <= i <= n,
                forall|k: int| 0 <= k < i ==> spec_is_palette_id_byte(s@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        if !is_palette_id_byte(s[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Validate a skin texture resref length (`1..=16`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (1 <= len && len <= RESREF_MAX_LEN),
))]
pub const fn is_valid_resref_len(len: usize) -> bool {
    len >= 1 && len <= RESREF_MAX_LEN
}

/// Strip `cxpal_` prefix from a resref and validate the trailing palette ID.
/// Returns `PALETTE_PREFIX_LEN` (6) when valid, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == -1i32 || res == PALETTE_PREFIX_LEN as i32,
        res == PALETTE_PREFIX_LEN as i32 ==> (7 <= resref@.len() && resref@.len() <= RESREF_MAX_LEN),
))]
pub fn strip_palette_prefix(resref: &[u8]) -> i32 {
    let n = resref.len();
    if n <= PALETTE_PREFIX_LEN || n > RESREF_MAX_LEN {
        return -1;
    }
    if resref[0] != b'c'
        || resref[1] != b'x'
        || resref[2] != b'p'
        || resref[3] != b'a'
        || resref[4] != b'l'
        || resref[5] != b'_'
    {
        return -1;
    }
    let mut i: usize = PALETTE_PREFIX_LEN;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == resref@.len(),
                PALETTE_PREFIX_LEN < n <= RESREF_MAX_LEN,
                PALETTE_PREFIX_LEN <= i <= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        if !is_palette_id_byte(resref[i]) {
            return -1;
        }
        i += 1;
    }
    PALETTE_PREFIX_LEN as i32
}

/// Combine content edge counter and in-module flag into a monotonic scan key (`PaletteShare.Tick`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        -4_000_000_000_000_000_000i64 <= content_edge <= 4_000_000_000_000_000_000i64,
    ensures
        in_module ==> res == content_edge * 2 + 1,
        !in_module ==> res == content_edge * 2,
))]
pub const fn palette_scan_key(content_edge: i64, in_module: bool) -> i64 {
    content_edge * 2 + if in_module { 1 } else { 0 }
}

/// True when a winning resource location comes from server content (ERF/hak/module or NWSync).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (kind == RES_KIND_ERF || kind == RES_KIND_NWSYNC),
))]
pub const fn is_server_content_kind(kind: i32) -> bool {
    kind == RES_KIND_ERF || kind == RES_KIND_NWSYNC
}

/// Lowercase one ASCII byte (idempotent).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == spec_ascii_lower(b),
        spec_ascii_lower(res) == res,
))]
pub const fn ascii_to_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Case-insensitive ASCII byte-slice comparison against a lowercase literal `lower`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (a@.len() == lower@.len()
            && forall|k: int| 0 <= k < a@.len() ==> spec_ascii_lower(a@[k]) == lower@[k]),
))]
pub fn eq_ascii_lower(a: &[u8], lower: &[u8]) -> bool {
    let n = a.len();
    if n != lower.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == a@.len(),
                n == lower@.len(),
                0 <= i <= n,
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(a@[k]) == lower@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if ascii_to_lower(a[i]) != lower[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Resolve a case-insensitive role name (without leading `@`) to `0..ROLE_COUNT`, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == -1i32 || (0 <= res && (res as usize) < ROLE_COUNT),
))]
pub fn parse_role_name(s: &[u8]) -> i32 {
    if eq_ascii_lower(s, b"panelbg") {
        ROLE_PANEL_BG as i32
    } else if eq_ascii_lower(s, b"border") {
        ROLE_BORDER as i32
    } else if eq_ascii_lower(s, b"headerbg") {
        ROLE_HEADER_BG as i32
    } else if eq_ascii_lower(s, b"catbg") {
        ROLE_CAT_BG as i32
    } else if eq_ascii_lower(s, b"subbg") {
        ROLE_SUB_BG as i32
    } else if eq_ascii_lower(s, b"colborder") {
        ROLE_COL_BORDER as i32
    } else if eq_ascii_lower(s, b"navon") {
        ROLE_NAV_ON as i32
    } else if eq_ascii_lower(s, b"accent") {
        ROLE_ACCENT as i32
    } else if eq_ascii_lower(s, b"accent2") {
        ROLE_ACCENT2 as i32
    } else if eq_ascii_lower(s, b"input") {
        ROLE_INPUT as i32
    } else if eq_ascii_lower(s, b"selected") {
        ROLE_SELECTED as i32
    } else if eq_ascii_lower(s, b"tx") {
        ROLE_TX as i32
    } else if eq_ascii_lower(s, b"tx2") {
        ROLE_TX2 as i32
    } else if eq_ascii_lower(s, b"tx3") {
        ROLE_TX3 as i32
    } else if eq_ascii_lower(s, b"grip") {
        ROLE_GRIP as i32
    } else if eq_ascii_lower(s, b"hi") {
        ROLE_HI as i32
    } else if eq_ascii_lower(s, b"toggleoff") {
        ROLE_TOGGLE_OFF as i32
    } else if eq_ascii_lower(s, b"frame") {
        ROLE_FRAME as i32
    } else if eq_ascii_lower(s, b"frame2") {
        ROLE_FRAME2 as i32
    } else if eq_ascii_lower(s, b"track") {
        ROLE_TRACK as i32
    } else if eq_ascii_lower(s, b"listbg") {
        ROLE_LIST_BG as i32
    } else if eq_ascii_lower(s, b"masterbg") {
        ROLE_MASTER_BG as i32
    } else if eq_ascii_lower(s, b"stripbg") {
        ROLE_STRIP_BG as i32
    } else if eq_ascii_lower(s, b"stripborder") {
        ROLE_STRIP_BORDER as i32
    } else if eq_ascii_lower(s, b"warn") {
        ROLE_WARN as i32
    } else if eq_ascii_lower(s, b"off") {
        ROLE_OFF as i32
    } else if eq_ascii_lower(s, b"badgeframe") {
        ROLE_BADGE_FRAME as i32
    } else if eq_ascii_lower(s, b"ok") {
        ROLE_OK as i32
    } else {
        -1
    }
}

/// Resolve an `@<role>` identifier (`Theme.TryRoleName`), returning `0..ROLE_COUNT` or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == -1i32 || (0 <= res && (res as usize) < ROLE_COUNT),
        (s@.len() < 2 || s@[0] != b'@') ==> res == -1i32,
))]
pub fn parse_at_role_name(s: &[u8]) -> i32 {
    if s.len() < 2 || s[0] != b'@' {
        return -1;
    }
    let c1 = s[1];
    if !((c1 >= b'a' && c1 <= b'z') || (c1 >= b'A' && c1 <= b'Z')) {
        return -1;
    }
    parse_role_name(&s[1..])
}

/// Canonical lowercase ASCII name for a role index `0..ROLE_COUNT`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(name =>
    requires
        role < ROLE_COUNT,
    ensures
        2 <= name@.len() <= 11,
))]
pub const fn role_name_bytes(role: usize) -> &'static [u8] {
    match role {
        ROLE_PANEL_BG => b"panelbg",
        ROLE_BORDER => b"border",
        ROLE_HEADER_BG => b"headerbg",
        ROLE_CAT_BG => b"catbg",
        ROLE_SUB_BG => b"subbg",
        ROLE_COL_BORDER => b"colborder",
        ROLE_NAV_ON => b"navon",
        ROLE_ACCENT => b"accent",
        ROLE_ACCENT2 => b"accent2",
        ROLE_INPUT => b"input",
        ROLE_SELECTED => b"selected",
        ROLE_TX => b"tx",
        ROLE_TX2 => b"tx2",
        ROLE_TX3 => b"tx3",
        ROLE_GRIP => b"grip",
        ROLE_HI => b"hi",
        ROLE_TOGGLE_OFF => b"toggleoff",
        ROLE_FRAME => b"frame",
        ROLE_FRAME2 => b"frame2",
        ROLE_TRACK => b"track",
        ROLE_LIST_BG => b"listbg",
        ROLE_MASTER_BG => b"masterbg",
        ROLE_STRIP_BG => b"stripbg",
        ROLE_STRIP_BORDER => b"stripborder",
        ROLE_WARN => b"warn",
        ROLE_OFF => b"off",
        ROLE_BADGE_FRAME => b"badgeframe",
        _ => b"ok",
    }
}

/// Trim ASCII whitespace on both ends of `s[lo..hi]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        lo <= hi && hi <= s@.len(),
    ensures
        lo <= res.0 && res.0 <= res.1 && res.1 <= hi,
))]
pub fn trim_ascii_span(s: &[u8], lo: usize, hi: usize) -> (usize, usize) {
    let mut a = lo;
    let mut b = hi;
    while a < b && (s[a] == b' ' || s[a] == b'\t' || s[a] == b'\r' || s[a] == b'\n' || s[a] == 0x0B || s[a] == 0x0C) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= a <= b <= hi <= s@.len()]);
            verus_builtin::decreases(b - a);
        });
        a += 1;
    }
    while b > a
        && (s[b - 1] == b' '
            || s[b - 1] == b'\t'
            || s[b - 1] == b'\r'
            || s[b - 1] == b'\n'
            || s[b - 1] == 0x0B
            || s[b - 1] == 0x0C)
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= a <= b <= hi <= s@.len()]);
            verus_builtin::decreases(b - a);
        });
        b -= 1;
    }
    (a, b)
}

/// Trim ASCII whitespace and strip leading UTF-8 BOM (`0xEF 0xBB 0xBF`), matching `raw.Trim().TrimStart('\uFEFF')`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 <= res.1 && res.1 <= line@.len(),
))]
pub fn trim_palette_line(line: &[u8]) -> (usize, usize) {
    let (mut a, b) = trim_ascii_span(line, 0, line.len());
    while b - a >= 3 && line[a] == 0xEF && line[a + 1] == 0xBB && line[a + 2] == 0xBF {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([a <= b <= line@.len()]);
            verus_builtin::decreases(b - a);
        });
        a += 3;
    }
    trim_ascii_span(line, a, b)
}

/// Clamp a palette label length to `PALETTE_LABEL_MAX_LEN` (`32`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= len && res <= PALETTE_LABEL_MAX_LEN,
))]
pub const fn clamp_label_len(len: usize) -> usize {
    if len > PALETTE_LABEL_MAX_LEN {
        PALETTE_LABEL_MAX_LEN
    } else {
        len
    }
}

/// Parse one UTF-8 line from a `cxpal_<id>.txt` file (`PaletteText.TryParse`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        line@.len() <= i32::MAX as usize,
    ensures
        res.key_start <= res.key_end && (res.key_end as usize) <= line@.len(),
        res.val_start <= res.val_end && (res.val_end as usize) <= line@.len(),
        res.kind == PAL_LINE_ROLE ==> (0 <= res.role_idx && (res.role_idx as usize) < ROLE_COUNT),
        res.kind <= PAL_LINE_ERR_BAD_HEX,
))]
pub fn parse_palette_line(line: &[u8]) -> ParsedPaletteLine {
    let (a, b) = trim_palette_line(line);
    if a == b || line[a] == b'#' {
        return ParsedPaletteLine {
            kind: PAL_LINE_EMPTY,
            _pad0: [0; 3],
            role_idx: -1,
            rgba: 0,
            key_start: a as u32,
            key_end: a as u32,
            val_start: a as u32,
            val_end: a as u32,
        };
    }
    let mut eq: usize = b;
    let mut i: usize = a;
    while i < b {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                a <= i <= b <= line@.len(),
                eq == b || (a <= eq && eq < b),
            ]);
            verus_builtin::decreases(b - i);
        });
        if line[i] == b'=' {
            eq = i;
            break;
        }
        i += 1;
    }
    if eq == b || eq == a {
        return ParsedPaletteLine {
            kind: PAL_LINE_ERR_NO_EQ,
            _pad0: [0; 3],
            role_idx: -1,
            rgba: 0,
            key_start: a as u32,
            key_end: b as u32,
            val_start: b as u32,
            val_end: b as u32,
        };
    }
    let (ks, ke) = trim_ascii_span(line, a, eq);
    let (vs, ve) = trim_ascii_span(line, eq + 1, b);
    let key = &line[ks..ke];
    let val = &line[vs..ve];
    if eq_ascii_lower(key, b"name") {
        return ParsedPaletteLine {
            kind: PAL_LINE_NAME,
            _pad0: [0; 3],
            role_idx: -1,
            rgba: 0,
            key_start: ks as u32,
            key_end: ke as u32,
            val_start: vs as u32,
            val_end: ve as u32,
        };
    }
    if eq_ascii_lower(key, b"base") {
        return ParsedPaletteLine {
            kind: PAL_LINE_BASE,
            _pad0: [0; 3],
            role_idx: -1,
            rgba: 0,
            key_start: ks as u32,
            key_end: ke as u32,
            val_start: vs as u32,
            val_end: ve as u32,
        };
    }
    let role_idx = parse_role_name(key);
    if role_idx < 0 {
        return ParsedPaletteLine {
            kind: PAL_LINE_ERR_BAD_ROLE,
            _pad0: [0; 3],
            role_idx: -1,
            rgba: 0,
            key_start: ks as u32,
            key_end: ke as u32,
            val_start: vs as u32,
            val_end: ve as u32,
        };
    }
    match parse_hex_color(val) {
        Some(rgba) => ParsedPaletteLine {
            kind: PAL_LINE_ROLE,
            _pad0: [0; 3],
            role_idx,
            rgba,
            key_start: ks as u32,
            key_end: ke as u32,
            val_start: vs as u32,
            val_end: ve as u32,
        },
        None => ParsedPaletteLine {
            kind: PAL_LINE_ERR_BAD_HEX,
            _pad0: [0; 3],
            role_idx,
            rgba: 0,
            key_start: ks as u32,
            key_end: ke as u32,
            val_start: vs as u32,
            val_end: ve as u32,
        },
    }
}

/// Safely write a colour into a palette role slot, guarding bounds `role_idx < ROLE_COUNT`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (role_idx < ROLE_COUNT),
        role_idx < ROLE_COUNT ==> (final(palette)@[role_idx as int] == rgba
            && forall|j: int| 0 <= j < ROLE_COUNT && j != role_idx as int ==> final(palette)@[j] == old(palette)@[j]),
        role_idx >= ROLE_COUNT ==> final(palette)@ == old(palette)@,
))]
pub fn apply_palette_slot(palette: &mut [u32; ROLE_COUNT], role_idx: usize, rgba: u32) -> bool {
    if role_idx >= ROLE_COUNT {
        return false;
    }
    palette[role_idx] = rgba;
    true
}

/// Format `<role>=#<rrggbb[aa]>\n` into `out` and return written byte count (`<= 22`).
/// Proves exact hex suffix roundtrip via `spec_parse_hex_color`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    requires
        role_idx < ROLE_COUNT,
        old(out)@.len() >= 32,
    ensures
        written <= final(out)@.len(),
        final(out)@.len() == old(out)@.len(),
        written >= 11 && written <= 22,
        final(out)@[(written - 1) as int] == b'\n',
))]
pub fn format_palette_role_line(role_idx: usize, rgba: u32, out: &mut [u8]) -> usize {
    let name = role_name_bytes(role_idx);
    let nlen = name.len();
    let mut i: usize = 0;
    while i < nlen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nlen == name@.len(),
                2 <= nlen <= 11,
                out@.len() == old(out)@.len(),
                out@.len() >= 32,
                0 <= i <= nlen,
            ]);
            verus_builtin::decreases(nlen - i);
        });
        out[i] = name[i];
        i += 1;
    }
    out[nlen] = b'=';
    let mut hex = [0u8; 9];
    let hlen = format_hex_color(rgba, &mut hex);
    let mut j: usize = 0;
    while j < hlen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                2 <= nlen <= 11,
                hlen == 7 || hlen == 9,
                out@.len() == old(out)@.len(),
                out@.len() >= 32,
                0 <= j <= hlen,
            ]);
            verus_builtin::decreases(hlen - j);
        });
        out[nlen + 1 + j] = hex[j];
        j += 1;
    }
    out[nlen + 1 + hlen] = b'\n';
    nlen + 1 + hlen + 1
}

// ---------------------------------------------------------------------------
// 4. Theme presets, nine-slice border clamping, shadow/frame inset bounds
// ---------------------------------------------------------------------------

/// Resolve a built-in flat palette preset id (`slate`, `ember`, `moss`, `wine`, `ash`) to `0..5`, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == -1i32 || (0 <= res && (res as usize) < BUILTIN_PALETTE_COUNT),
))]
pub fn builtin_preset_index(id: &[u8]) -> i32 {
    if eq_ascii_lower(id, b"slate") {
        0
    } else if eq_ascii_lower(id, b"ember") {
        1
    } else if eq_ascii_lower(id, b"moss") {
        2
    } else if eq_ascii_lower(id, b"wine") {
        3
    } else if eq_ascii_lower(id, b"ash") {
        4
    } else {
        -1
    }
}

/// True for semantic status/strip roles preserved verbatim when hue-shifting Slate into other built-in palettes.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (role_idx == ROLE_WARN || role_idx == ROLE_OK
            || role_idx == ROLE_STRIP_BG || role_idx == ROLE_STRIP_BORDER),
))]
pub const fn is_hue_locked_role(role_idx: usize) -> bool {
    role_idx == ROLE_WARN
        || role_idx == ROLE_OK
        || role_idx == ROLE_STRIP_BG
        || role_idx == ROLE_STRIP_BORDER
}

/// Resolve a role colour from a validated palette array with alpha scaling.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        role_idx < ROLE_COUNT,
    ensures
        (res >> 8u32) == (palette@[role_idx as int] >> 8u32),
        (res & 0xFFu32) as u8 == spec_scale_alpha(caller_alpha, (palette@[role_idx as int] & 0xFFu32) as u8),
))]
pub fn resolve_role_rgba(palette: &[u32; ROLE_COUNT], role_idx: usize, caller_alpha: u8) -> u32 {
    apply_role_alpha(palette[role_idx], caller_alpha)
}

/// Visual equality test for two theme states (`Theme.SameVisual`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (native_a == native_b && a@ == b@),
))]
pub fn same_visual_palettes(native_a: bool, a: &[u32], native_b: bool, b: &[u32]) -> bool {
    if native_a != native_b || a.len() != b.len() {
        return false;
    }
    let n = a.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                native_a == native_b,
                n == a@.len(),
                n == b@.len(),
                0 <= i <= n,
                forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(a@ =~= b@);
    }
    true
}

/// Clamp a symmetric corner border so it is non-negative and never exceeds half of `span`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        span >= 0,
    ensures
        0 <= res,
        2 * (res as int) <= span as int,
        border >= 0 ==> res <= border,
        (border >= 0 && 2 * (border as int) <= span as int) ==> res == border,
))]
pub const fn clamp_symmetric_corner(border: i32, span: i32) -> i32 {
    if border <= 0 {
        return 0;
    }
    let half = span / 2;
    if border <= half {
        border
    } else {
        half
    }
}

/// Clamp one nine-slice axis `(b0, b1)` into `span`: proportional shrink when `b0 + b1 > span`,
/// guaranteeing non-negative borders, non-negative inner span, exact partition `c0 + c1 + inner == span`,
/// and symmetric corners never exceeding half-span.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        0 <= span <= 65_536,
        b0 <= 65_536,
        b1 <= 65_536,
    ensures
        res.0 >= 0 && res.1 >= 0 && res.2 >= 0,
        res.0 + res.1 + res.2 == span,
        res.0 + res.1 <= span,
        b0 >= 0 ==> res.0 <= b0,
        b1 >= 0 ==> res.1 <= b1,
        (b0 >= 0 && b1 >= 0 && b0 == b1) ==> (2 * (res.0 as int) <= span as int && 2 * (res.1 as int) <= span as int),
))]
pub fn clamp_nine_slice_axis(b0: i32, b1: i32, span: i32) -> (i32, i32, i32) {
    let a = if b0 > 0 { b0 } else { 0 };
    let b = if b1 > 0 { b1 } else { 0 };
    let sum: i64 = (a as i64) + (b as i64);
    let sp: i64 = span as i64;
    if sum <= sp {
        let inner = (sp - sum) as i32;
        return (a, b, inner);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (a as int) * (sp as int) <= 65_536 * 65_536) by (nonlinear_arith)
            requires 0 <= a <= 65_536, 0 <= sp <= 65_536;
        assert(0 <= (b as int) * (sp as int) <= 65_536 * 65_536) by (nonlinear_arith)
            requires 0 <= b <= 65_536, 0 <= sp <= 65_536;
    }
    let c0_i64: i64 = ((a as i64) * sp) / sum;
    let c1_i64: i64 = ((b as i64) * sp) / sum;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= c0_i64 <= a as int && 0 <= c1_i64 <= b as int) by (nonlinear_arith)
            requires 0 <= a <= 65_536, 0 <= b <= 65_536, 0 <= sp <= 65_536,
                sum == (a as int) + (b as int), sum > sp,
                c0_i64 == ((a as int) * (sp as int)) / (sum as int),
                c1_i64 == ((b as int) * (sp as int)) / (sum as int);
        assert(c0_i64 + c1_i64 <= sp as int) by (nonlinear_arith)
            requires 0 <= a <= 65_536, 0 <= b <= 65_536, 0 <= sp <= 65_536,
                sum == (a as int) + (b as int), sum > sp,
                c0_i64 == ((a as int) * (sp as int)) / (sum as int),
                c1_i64 == ((b as int) * (sp as int)) / (sum as int);
        assert((a == b) ==> (2 * c0_i64 <= sp as int && 2 * c1_i64 <= sp as int)) by (nonlinear_arith)
            requires 0 <= a <= 65_536, 0 <= b <= 65_536, 0 <= sp <= 65_536,
                sum == (a as int) + (b as int), sum > sp,
                c0_i64 == ((a as int) * (sp as int)) / (sum as int),
                c1_i64 == ((b as int) * (sp as int)) / (sum as int);
    }
    let c0 = c0_i64 as i32;
    let c1 = c1_i64 as i32;
    let inner = span - c0 - c1;
    (c0, c1, inner)
}

/// Clamp all four nine-slice borders against `rect_w x rect_h`, proving non-negative inner dimensions
/// and half-span corner invariants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        0 <= rect_w <= 65_536,
        0 <= rect_h <= 65_536,
        l <= 65_536,
        t <= 65_536,
        r <= 65_536,
        b <= 65_536,
    ensures
        res.l >= 0 && res.r >= 0 && res.t >= 0 && res.b >= 0,
        res.inner_w >= 0 && res.inner_h >= 0,
        res.l + res.r + res.inner_w == rect_w,
        res.t + res.b + res.inner_h == rect_h,
        (l >= 0 && r >= 0 && l == r) ==> (2 * (res.l as int) <= rect_w as int && 2 * (res.r as int) <= rect_w as int),
        (t >= 0 && b >= 0 && t == b) ==> (2 * (res.t as int) <= rect_h as int && 2 * (res.b as int) <= rect_h as int),
))]
pub fn clamp_nine_slice_borders(
    rect_w: i32,
    rect_h: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
) -> NineSliceBorders {
    let (cl, cr, inner_w) = clamp_nine_slice_axis(l, r, rect_w);
    let (ct, cb, inner_h) = clamp_nine_slice_axis(t, b, rect_h);
    NineSliceBorders {
        l: cl,
        t: ct,
        r: cr,
        b: cb,
        inner_w,
        inner_h,
    }
}

/// Overflow-safe skin sub-rect containment check (`Skin.Draw` / `Skin.Aspect`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (src_x >= 0 && src_y >= 0 && src_w > 0 && src_h > 0 && tex_w > 0 && tex_h > 0
            && (src_x as int) + (src_w as int) <= (tex_w as int)
            && (src_y as int) + (src_h as int) <= (tex_h as int)),
))]
pub const fn skin_crop_in_bounds(
    tex_w: i32,
    tex_h: i32,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
) -> bool {
    if src_x < 0 || src_y < 0 || src_w <= 0 || src_h <= 0 || tex_w <= 0 || tex_h <= 0 {
        return false;
    }
    (src_x as i64) + (src_w as i64) <= (tex_w as i64)
        && (src_y as i64) + (src_h as i64) <= (tex_h as i64)
}

/// Inset a rectangle `(x0, y0, x1, y1)` by `(inset_x, inset_y)`, clamping so it never inverts or leaves the outer rect.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        -1_000_000 <= x0 <= x1 <= 1_000_000,
        -1_000_000 <= y0 <= y1 <= 1_000_000,
        0 <= inset_x <= 1_000_000,
        0 <= inset_y <= 1_000_000,
    ensures
        x0 <= res.0 && res.0 <= res.2 && res.2 <= x1,
        y0 <= res.1 && res.1 <= res.3 && res.3 <= y1,
        res.4 <==> (res.0 < res.2 && res.1 < res.3),
))]
pub const fn inset_rect_i32(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    inset_x: i32,
    inset_y: i32,
) -> (i32, i32, i32, i32, bool) {
    let w = x1 - x0;
    let h = y1 - y0;
    let ix = clamp_symmetric_corner(inset_x, w);
    let iy = clamp_symmetric_corner(inset_y, h);
    let nx0 = x0 + ix;
    let ny0 = y0 + iy;
    let nx1 = x1 - ix;
    let ny1 = y1 - iy;
    (nx0, ny0, nx1, ny1, nx0 < nx1 && ny0 < ny1)
}

/// Compute close-button icon inset (`min(max_inset, min(w, h) / 5)`), guaranteed non-negative and `<= min(w, h) / 2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        w >= 0 && h >= 0 && max_inset >= 0,
    ensures
        0 <= res <= max_inset,
        2 * (res as int) <= w as int,
        2 * (res as int) <= h as int,
))]
pub const fn close_inset_i32(w: i32, h: i32, max_inset: i32) -> i32 {
    let m = if w < h { w } else { h };
    let fifth = m / 5;
    if max_inset < fifth {
        max_inset
    } else {
        fifth
    }
}

/// True when a control rect is large enough for a 1px border + 1px bevel on all sides (`PanelChrome.Bevel`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (w >= 5 && h >= 5),
))]
pub const fn bevel_eligible_i32(w: i32, h: i32) -> bool {
    w >= 5 && h >= 5
}

/// Exterior-only clamped drop-shadow bounds (`PanelChrome.DropShadowClamped` integer model).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        -1_000_000 <= x0 <= x1 <= 1_000_000,
        -1_000_000 <= y0 <= y1 <= 1_000_000,
        0 <= spread <= 10_000,
        x1 <= clamp_r <= 2_000_000,
        y1 <= clamp_b <= 2_000_000,
    ensures
        0 <= res.lead,
        2 * (res.lead as int) <= spread as int,
        4 * (res.lead as int) <= (x1 - x0) as int,
        4 * (res.lead as int) <= (y1 - y0) as int,
        x1 <= res.rx1 && res.rx1 <= clamp_r,
        y1 <= res.by1 && res.by1 <= clamp_b,
        res.has_right != 0u8 ==> (res.rx1 > x1 && y1 > y0 + res.lead),
        res.has_bottom != 0u8 ==> (res.by1 > y1 && x1 > x0 + res.lead),
        res.has_corner != 0u8 ==> (res.rx1 > x1 && res.by1 > y1),
))]
pub const fn drop_shadow_bounds_i32(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    spread: i32,
    clamp_r: i32,
    clamp_b: i32,
) -> ShadowBoundsI32 {
    let w = x1 - x0;
    let h = y1 - y0;
    let min_dim = if w < h { w } else { h };
    let half_s = spread / 2;
    let qtr_d = min_dim / 4;
    let lead = if half_s < qtr_d { half_s } else { qtr_d };
    let rx_raw = x1 + spread;
    let by_raw = y1 + spread;
    let rx1 = if rx_raw < clamp_r { rx_raw } else { clamp_r };
    let by1 = if by_raw < clamp_b { by_raw } else { clamp_b };
    let has_right = if rx1 > x1 && y1 > y0 + lead { 1 } else { 0 };
    let has_bottom = if by1 > y1 && x1 > x0 + lead { 1 } else { 0 };
    let has_corner = if rx1 > x1 && by1 > y1 { 1 } else { 0 };
    ShadowBoundsI32 {
        lead,
        rx1,
        by1,
        has_right,
        has_bottom,
        has_corner,
        _pad: 0,
    }
}

/// Native skin button/tab part selection (`UiChrome.Button` & `UiChrome.Tab`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        NATIVE_PART_BUTTON <= res && res <= NATIVE_PART_BUTTON_ON_HOT,
        pressed ==> res == NATIVE_PART_BUTTON_ON,
        (!pressed && active && hot) ==> res == NATIVE_PART_BUTTON_ON_HOT,
        (!pressed && active && !hot) ==> res == NATIVE_PART_BUTTON_ON,
        (!pressed && !active && hot) ==> res == NATIVE_PART_BUTTON_HOT,
        (!pressed && !active && !hot) ==> res == NATIVE_PART_BUTTON,
))]
pub const fn native_button_part(active: bool, hot: bool, pressed: bool) -> i32 {
    if pressed {
        NATIVE_PART_BUTTON_ON
    } else if active {
        if hot {
            NATIVE_PART_BUTTON_ON_HOT
        } else {
            NATIVE_PART_BUTTON_ON
        }
    } else if hot {
        NATIVE_PART_BUTTON_HOT
    } else {
        NATIVE_PART_BUTTON
    }
}

/// Flat button `(background_role, border_role)` selection (`UiChrome.Button`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (res.0 as usize) < ROLE_COUNT,
        (res.1 as usize) < ROLE_COUNT,
))]
pub const fn flat_button_roles(active: bool, hot: bool, danger: bool, pressed: bool) -> (u8, u8) {
    let bg = if danger {
        if pressed || hot {
            ROLE_WARN
        } else {
            ROLE_SUB_BG
        }
    } else if pressed {
        ROLE_INPUT
    } else if active {
        if hot {
            ROLE_ACCENT2
        } else {
            ROLE_NAV_ON
        }
    } else if hot {
        ROLE_SELECTED
    } else {
        ROLE_CAT_BG
    };
    let bd = if danger {
        if hot || pressed {
            ROLE_HI
        } else {
            ROLE_WARN
        }
    } else if pressed {
        ROLE_ACCENT2
    } else if active {
        ROLE_ACCENT
    } else if hot {
        ROLE_ACCENT2
    } else {
        ROLE_FRAME
    };
    (bg as u8, bd as u8)
}

/// Flat tab `(background_role, border_role)` selection (`UiChrome.Tab`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (res.0 as usize) < ROLE_COUNT,
        (res.1 as usize) < ROLE_COUNT,
))]
pub const fn flat_tab_roles(active: bool, hot: bool, pressed: bool) -> (u8, u8) {
    let bg = if pressed {
        ROLE_INPUT
    } else if active {
        ROLE_SELECTED
    } else if hot {
        ROLE_HEADER_BG
    } else {
        ROLE_CAT_BG
    };
    let bd = if pressed {
        ROLE_ACCENT2
    } else if active {
        ROLE_ACCENT
    } else if hot {
        ROLE_ACCENT2
    } else {
        ROLE_BORDER
    };
    (bg as u8, bd as u8)
}

/// Scrollbar arrow zone hit test (`-1` up, `0` track, `1` down).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        -1_000_000 <= y0 <= y1 <= 1_000_000,
        0 <= w <= 65_536,
    ensures
        res == -1i32 || res == 0i32 || res == 1i32,
        py < y0 + w ==> res == -1i32,
        (py >= y0 + w && py >= y1 - w) ==> res == 1i32,
        (py >= y0 + w && py < y1 - w) ==> res == 0i32,
))]
pub const fn scrollbar_arrow_hit(y0: i32, y1: i32, w: i32, py: i32) -> i32 {
    if py < y0 + w {
        -1
    } else if py >= y1 - w {
        1
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 5. External float geometry, HSL palette generation, and rendering plans
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

/// Exact IEEE-754 round-half-to-even matching C# `MathF.Round(float)` in `#![no_std]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn round_ties_even_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let ax = abs_f32(x);
    if ax >= 8_388_608.0 {
        return x;
    }
    let xd = x as f64;
    let trunc = xd as i64;
    let base = trunc as f64;
    let frac = if xd >= base { xd - base } else { base - xd };
    let rounded = if frac < 0.5 {
        trunc
    } else if frac > 0.5 {
        if x >= 0.0 { trunc + 1 } else { trunc - 1 }
    } else if trunc % 2 == 0 {
        trunc
    } else if x >= 0.0 {
        trunc + 1
    } else {
        trunc - 1
    };
    if rounded == 0 && x.is_sign_negative() {
        -0.0
    } else {
        rounded as f32
    }
}

/// Keep lightness, set hue to `hue` degrees, scale saturation (`Theme.Rehue`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rehue_rgb(rgb: u32, hue: f32, sat_mul: f32) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let l = (max + min) * 0.5;
    let d = max - min;
    let mut s = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - abs_f32(2.0 * l - 1.0))
    };
    s = (s * sat_mul).min(1.0);
    let c = (1.0 - abs_f32(2.0 * l - 1.0)) * s;
    let h = hue / 60.0;
    let x = c * (1.0 - abs_f32((h % 2.0) - 1.0));
    let m = l - c * 0.5;
    let (tr, tg, tb) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_byte = |v: f32| -> u8 { round_ties_even_f32(v * 255.0).clamp(0.0, 255.0) as u8 };
    pack_rgb(to_byte(tr + m), to_byte(tg + m), to_byte(tb + m))
}

/// Build one of the 5 built-in flat palettes (`0=slate, 1=ember, 2=moss, 3=wine, 4=ash`), opaque `0xRRGGBBFF`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn build_builtin_palette(preset_idx: usize, out: &mut [u32; ROLE_COUNT]) -> bool {
    if preset_idx >= BUILTIN_PALETTE_COUNT {
        return false;
    }
    let (shift, hue, sat_mul) = match preset_idx {
        0 => (false, 0.0f32, 1.0f32),
        1 => (true, 30.0f32, 1.0f32),
        2 => (true, 120.0f32, 0.75f32),
        3 => (true, 340.0f32, 1.0f32),
        _ => (true, 0.0f32, 0.0f32),
    };
    for i in 0..ROLE_COUNT {
        let base = SLATE_RGB[i];
        let rgb = if !shift || is_hue_locked_role(i) {
            base
        } else {
            rehue_rgb(base, hue, sat_mul)
        };
        out[i] = rgb_opaque(rgb);
    }
    true
}

/// Build the opaque Native palette (`Theme.NativeRgba`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn build_native_palette(out: &mut [u32; ROLE_COUNT]) {
    for i in 0..ROLE_COUNT {
        out[i] = rgb_opaque(NATIVE_RGB[i]);
    }
}

/// Stock NUI skin colour for role `role_idx` with caller alpha `a` (`Theme.NuiRgba`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn nui_role_rgba(role_idx: usize, a: u8) -> u32 {
    if role_idx >= ROLE_COUNT {
        return a as u32;
    }
    rgb_with_alpha(NATIVE_RGB[role_idx], a)
}

/// True when `alpha` is above the chrome visibility cutoff (`0.005f`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn alpha_visible(alpha: f32) -> bool {
    alpha > ALPHA_VISIBLE_EPS
}

/// Convert a float alpha `0..1` to a clamped byte `0..=255` matching `(byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn alpha_to_byte(alpha: f32) -> u8 {
    if !alpha.is_finite() || alpha <= 0.0 {
        return 0;
    }
    if alpha >= 1.0 {
        return 255;
    }
    clamp_alpha_i32((alpha * 255.0 + 0.5) as i32)
}

/// Unpack `0xRRGGBBAA` into normalized `0..1` floats `(r, g, b, a)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rgba_to_floats(rgba: u32) -> (f32, f32, f32, f32) {
    let (r, g, b, a) = unpack_rgba(rgba);
    (
        (r as f32) / 255.0,
        (g as f32) / 255.0,
        (b as f32) / 255.0,
        (a as f32) / 255.0,
    )
}

/// Unpack 24-bit `0xRRGGBB` into normalized `0..1` floats `(r, g, b)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rgb_to_floats(rgb: u32) -> (f32, f32, f32) {
    let (r, g, b) = unpack_rgb(rgb);
    ((r as f32) / 255.0, (g as f32) / 255.0, (b as f32) / 255.0)
}

/// Nine-slice border scale multiplier (`MathF.Max(1f, MathF.Round(borderScale > 0 ? borderScale : gameUiScale))`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_border_scale(border_scale: f32, game_ui_scale: f32) -> f32 {
    let raw = if border_scale > 0.0 {
        border_scale
    } else {
        game_ui_scale
    };
    round_ties_even_f32(raw).max(1.0)
}

/// Visible width/height aspect ratio of a skin part (`Skin.Aspect`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_aspect(tex_w: i32, tex_h: i32, src_x: i32, src_y: i32, src_w: i32, src_h: i32) -> f32 {
    if tex_h <= 0 || tex_w <= 0 {
        return 0.0;
    }
    if skin_crop_in_bounds(tex_w, tex_h, src_x, src_y, src_w, src_h) {
        (src_w as f32) / (src_h as f32)
    } else {
        (tex_w as f32) / (tex_h as f32)
    }
}

/// Plan up to 9 textured quads for a nine-slice draw, matching `VertexBatch.NineSlice` exact UVs and proportional shrink.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn nine_slice_plan(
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
    out: &mut [SkinQuad; 9],
) -> usize {
    if tw <= 0 || th <= 0 || x1 <= x0 || y1 <= y0 || !scale.is_finite() || scale <= 0.0 {
        return 0;
    }
    let l0 = l.max(0);
    let r0 = r.max(0);
    let t0 = t.max(0);
    let b0 = bt.max(0);
    let mut sl = (l0 as f32) * scale;
    let mut sr = (r0 as f32) * scale;
    let mut st = (t0 as f32) * scale;
    let mut sb = (b0 as f32) * scale;
    let w = x1 - x0;
    let h = y1 - y0;
    let kx = if sl + sr > w && sl + sr > 0.0 {
        w / (sl + sr)
    } else {
        1.0
    };
    let ky = if st + sb > h && st + sb > 0.0 {
        h / (st + sb)
    } else {
        1.0
    };
    sl *= kx;
    sr *= kx;
    st *= ky;
    sb *= ky;
    let xa = x0 + sl;
    let xb = x1 - sr;
    let ya = y0 + st;
    let yb = y1 - sb;
    let ua = (l0 as f32) / (tw as f32);
    let ub = 1.0 - (r0 as f32) / (tw as f32);
    let v_top = 1.0f32;
    let va = 1.0 - (t0 as f32) / (th as f32);
    let vb = (b0 as f32) / (th as f32);
    let v_bot = 0.0f32;
    let xs = [x0, xa, xb, x1];
    let us = [0.0, ua, ub, 1.0];
    let ys = [y0, ya, yb, y1];
    let vs = [v_top, va, vb, v_bot];
    let mut n: usize = 0;
    for j in 0..3 {
        for i in 0..3 {
            if xs[i + 1] > xs[i] && ys[j + 1] > ys[j] {
                out[n] = SkinQuad {
                    x0: xs[i],
                    y0: ys[j],
                    x1: xs[i + 1],
                    y1: ys[j + 1],
                    u0: us[i],
                    v0: vs[j],
                    u1: us[i + 1],
                    v1: vs[j + 1],
                };
                n += 1;
            }
        }
    }
    n
}

/// Compute sub-rect UV parameters `(u0, u1, v_top, v_span)` for `Skin.Cut`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_cut_uvs(
    tex_w: f32,
    tex_h: f32,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
) -> (f32, f32, f32, f32) {
    if tex_w <= 0.0 || tex_h <= 0.0 {
        return (0.0, 1.0, 1.0, 1.0);
    }
    let u0 = (src_x as f32) / tex_w;
    let u1 = ((src_x + src_w) as f32) / tex_w;
    let v_top = 1.0 - (src_y as f32) / tex_h;
    let v_span = (src_h as f32) / tex_h;
    (u0, u1, v_top, v_span)
}

/// Native scrollbar bar width (`NativeChrome.BarWidth`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn native_bar_width(scale: f32) -> f32 {
    round_ties_even_f32(NATIVE_BAR_PX * scale)
}

/// Native untinted white RGBA tint (`NativeChrome.White`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn native_white_tint(alpha: f32) -> u32 {
    rgb_with_alpha(0xFF_FFFF, alpha_to_byte(alpha))
}

/// Native scrollbar thumb tint (`hot ? white : 0xC8C8C8`, modulated by `alpha`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn native_scrollbar_thumb_tint(hot: bool, alpha: f32) -> u32 {
    let rgb = if hot { 0xFF_FFFF } else { 0xC8_C8C8 };
    rgb_with_alpha(rgb, alpha_to_byte(alpha))
}

/// Native vertical scrollbar thumb rectangle (`NativeChrome.ThumbRect`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn native_thumb_rect(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    top: f32,
    view: f32,
    total: f32,
) -> (bool, f32, f32, f32, f32) {
    let w = x1 - x0;
    let t0 = y0 + w;
    let th = y1 - y0 - 2.0 * w;
    let tx0 = x0 + NATIVE_PAD_X;
    let tx1 = x1 - NATIVE_PAD_X;
    if total <= view || view <= 0.0 || th <= 0.0 {
        return (false, tx0, t0, tx1, t0);
    }
    let h = (th * view / total - 2.0 * NATIVE_PAD_Y).max(NATIVE_MIN_THUMB);
    let travel = (th - 2.0 * NATIVE_PAD_Y - h).max(0.0);
    let max = total - view;
    let ty0 = t0 + NATIVE_PAD_Y + travel * (top / max).clamp(0.0, 1.0);
    let ty1 = ty0 + h;
    (true, tx0, ty0, tx1, ty1)
}

/// Native vertical scrollbar arrow hit test (`NativeChrome.Arrow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn native_scrollbar_arrow(y0: f32, y1: f32, w: f32, py: f32) -> i32 {
    if py < y0 + w {
        -1
    } else if py >= y1 - w {
        1
    } else {
        0
    }
}

/// Flat vertical scrollbar thumb vertical span `(ty0, ty1)` (`UiChrome.Scrollbar`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn flat_scrollbar_thumb(y0: f32, y1: f32, top: f32, view: f32, total: f32) -> (bool, f32, f32) {
    if total <= view || view <= 0.0 || y1 <= y0 {
        return (false, y0, y0);
    }
    let h = y1 - y0;
    let th = (h * (view / total)).max(FLAT_MIN_THUMB);
    let max_scroll = (total - view).max(1.0);
    let ty0 = y0 + (h - th) * (top / max_scroll).clamp(0.0, 1.0);
    (true, ty0, ty0 + th)
}

/// Tactile press pixel shift (`UiChrome.PressOffset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn press_offset(pressed: bool, scale: f32) -> f32 {
    if pressed {
        round_ties_even_f32(scale * 0.75).max(1.0)
    } else {
        0.0
    }
}

/// Close-button icon inset (`UiChrome.Close`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn close_inset_f32(x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let min_dim = (x1 - x0).min(y1 - y0);
    FRAME_INSET.min(min_dim * 0.2)
}

/// Plan 0 or 4 bevel edge fill rects (`PanelChrome.Bevel`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bevel_plan(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    raised: bool,
    alpha: f32,
    out: &mut [ChromeFillRect; 4],
) -> usize {
    if !alpha_visible(alpha) || x1 - x0 < 5.0 || y1 - y0 < 5.0 {
        return 0;
    }
    let ix0 = x0 + 1.0;
    let iy0 = y0 + 1.0;
    let ix1 = x1 - 1.0;
    let iy1 = y1 - 1.0;
    if raised {
        out[0] = ChromeFillRect { x0: ix0, y0: iy0, x1: ix1, y1: iy0 + 1.0, rgb: 0xFF_FFFF, alpha: 0.11 * alpha };
        out[1] = ChromeFillRect { x0: ix0, y0: iy0 + 1.0, x1: ix0 + 1.0, y1: iy1 - 1.0, rgb: 0xFF_FFFF, alpha: 0.08 * alpha };
        out[2] = ChromeFillRect { x0: ix0, y0: iy1 - 1.0, x1: ix1, y1: iy1, rgb: 0x00_0000, alpha: 0.34 * alpha };
        out[3] = ChromeFillRect { x0: ix1 - 1.0, y0: iy0 + 1.0, x1: ix1, y1: iy1 - 1.0, rgb: 0x00_0000, alpha: 0.28 * alpha };
    } else {
        out[0] = ChromeFillRect { x0: ix0, y0: iy0, x1: ix1, y1: iy0 + 1.0, rgb: 0x00_0000, alpha: 0.42 * alpha };
        out[1] = ChromeFillRect { x0: ix0, y0: iy0 + 1.0, x1: ix0 + 1.0, y1: iy1 - 1.0, rgb: 0x00_0000, alpha: 0.32 * alpha };
        out[2] = ChromeFillRect { x0: ix0, y0: iy1 - 1.0, x1: ix1, y1: iy1, rgb: 0xFF_FFFF, alpha: 0.08 * alpha };
        out[3] = ChromeFillRect { x0: ix1 - 1.0, y0: iy0 + 1.0, x1: ix1, y1: iy1 - 1.0, rgb: 0xFF_FFFF, alpha: 0.06 * alpha };
    }
    4
}

/// Plan 0..=3 exterior drop-shadow gradient strips (`PanelChrome.DropShadowClamped`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn drop_shadow_plan(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    clamp_right: f32,
    clamp_bottom: f32,
    alpha: f32,
    spread: f32,
    metrics_scale: f32,
    out: &mut [ShadowStrip; 3],
) -> usize {
    if !alpha_visible(alpha) || x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let s = if spread > 0.0 {
        spread
    } else {
        round_ties_even_f32(6.0 * metrics_scale).max(4.0)
    };
    let lead = (s * 0.5).min((x1 - x0).min(y1 - y0) * 0.25);
    let rx1 = (x1 + s).min(clamp_right);
    let by1 = (y1 + s).min(clamp_bottom);
    let sa = 0.44 * alpha;
    let mut n: usize = 0;
    if rx1 > x1 && y1 > y0 + lead {
        out[n] = ShadowStrip { x0: x1, y0: y0 + lead, x1: rx1, y1, tl_a: sa, tr_a: 0.0, br_a: 0.0, bl_a: sa };
        n += 1;
    }
    if by1 > y1 && x1 > x0 + lead {
        out[n] = ShadowStrip { x0: x0 + lead, y0: y1, x1, y1: by1, tl_a: sa, tr_a: sa, br_a: 0.0, bl_a: 0.0 };
        n += 1;
    }
    if rx1 > x1 && by1 > y1 {
        out[n] = ShadowStrip { x0: x1, y0: y1, x1: rx1, y1: by1, tl_a: sa, tr_a: 0.0, br_a: 0.0, bl_a: 0.0 };
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_packing_alpha_scaling_and_hex_roundtrip() {
        for &(r, g, b, a) in &[
            (0u8, 0u8, 0u8, 0u8),
            (0x11, 0x22, 0x33, 0x80),
            (0xFF, 0x00, 0xAB, 0xFF),
            (0xD9, 0xA3, 0x5A, 0xFF),
        ] {
            let c = pack_rgba(r, g, b, a);
            assert_eq!(unpack_rgba(c), (r, g, b, a));
            assert_eq!(rgba_rgb(c), pack_rgb(r, g, b));
            assert_eq!(rgba_alpha(c), a);
            assert_eq!(rgb_with_alpha(pack_rgb(r, g, b), a), c);

            let mut buf = [0u8; 9];
            let len = format_hex_color(c, &mut buf);
            assert_eq!(len, if a == 0xFF { 7 } else { 9 });
            assert_eq!(parse_hex_color(&buf[..len]), Some(c));
        }

        assert_eq!(scale_alpha(0xFF, 0x80), 0x80);
        assert_eq!(scale_alpha(0x80, 0xFF), 0x80);
        assert_eq!(scale_alpha(0x80, 0x80), 0x40);
        assert_eq!(scale_alpha(0x00, 0xBD), 0x00);
        assert_eq!(apply_role_alpha(0x1122_3380, 0x80), 0x1122_3340);
        assert_eq!(apply_role_alpha(0x1122_3300, 0xBD), 0x1122_3300);

        assert_eq!(parse_hex_color(b"#112233"), Some(0x1122_33FF));
        assert_eq!(parse_hex_color(b"#aBcDeF44"), Some(0xABCD_EF44));
        assert_eq!(parse_hex_color(b"#fff"), None);
        assert_eq!(parse_hex_color(b"112233"), None);
        assert_eq!(parse_hex_color(b"#GGGGGG"), None);
    }

    #[test]
    fn inline_color_tokens_and_engine_text_decode() {
        let cp_latin1 = [0i32; 128];
        let s: alloc::vec::Vec<u16> = "<c\u{00ff}B|>Sabel</c>".encode_utf16().collect();
        let p = parse_inline_token_u16(&s, 0, true, &cp_latin1);
        assert_eq!((p.len, p.open, p.rgb, p.needs_map), (6, 1, 0xFF427C, 0));
        let close = parse_inline_token_u16(&s, 11, true, &cp_latin1);
        assert_eq!((close.len, close.open), (4, 0));

        // High codepoint > 0xFF requests map when has_cp == false, then resolves when mapped.
        let mut cp_1252 = [0i32; 128];
        cp_1252[0] = 0x20AC; // 0x80 -> Euro sign
        let s_hi: alloc::vec::Vec<u16> = "<c\u{20AC}\u{0010}\u{0020}>".encode_utf16().collect();
        let need = parse_inline_token_u16(&s_hi, 0, false, &cp_1252);
        assert_eq!((need.len, need.needs_map), (0, 1));
        let got = parse_inline_token_u16(&s_hi, 0, true, &cp_1252);
        assert_eq!((got.len, got.open, got.rgb), (6, 1, 0x801020));

        // Engine text decode leaves <cRGB> high bytes untouched while mapping outside text.
        let mut cp_map = [0u16; 128];
        for i in 0..128 {
            cp_map[i] = (0x80 + i) as u16;
        }
        cp_map[0] = 0x20AC; // 0x80
        cp_map[0x13] = 0x201C; // 0x93
        cp_map[0x01] = 0xFFFD; // 0x81
        cp_map[0x10] = 0xFFFD; // 0x90
        cp_map[0x1D] = 0xFFFD; // 0x9D

        let raw_only_tok: alloc::vec::Vec<u16> = "<c\u{0081}\u{0090}\u{009d}>Hello</c>".encode_utf16().collect();
        assert!(!decode_engine_text_needs_change(&raw_only_tok, &cp_map));

        let mixed: alloc::vec::Vec<u16> = "<c\u{0081}\u{0090}\u{009d}>\u{0080}\u{0093}</c>\u{009d}".encode_utf16().collect();
        let want: alloc::vec::Vec<u16> = "<c\u{0081}\u{0090}\u{009d}>\u{20AC}\u{201C}</c>\u{FFFD}".encode_utf16().collect();
        let mut out = alloc::vec![0u16; mixed.len()];
        assert!(decode_engine_text_u16(&mixed, &cp_map, &mut out));
        assert_eq!(out, want);

        // Pen stack bounded push/pop
        let mut stack = [0u32; 2];
        let mut depth = 0usize;
        step_pen_stack(&mut stack, &mut depth, true, 0x102030);
        step_pen_stack(&mut stack, &mut depth, true, 0x405060);
        step_pen_stack(&mut stack, &mut depth, true, 0x708090); // dropped at cap
        assert_eq!(depth, 2);
        assert_eq!(pen_current_rgb(&stack, depth, 0x123456), 0x405060);
        step_pen_stack(&mut stack, &mut depth, false, 0);
        assert_eq!(pen_current_rgb(&stack, depth, 0x123456), 0x102030);
        step_pen_stack(&mut stack, &mut depth, false, 0);
        assert_eq!(pen_current_rgb(&stack, depth, 0x123456), 0x123456);
    }

    #[test]
    fn palette_ids_roles_line_parse_and_full_roundtrip() {
        assert!(is_valid_palette_id(b"my_pal2"));
        assert!(!is_valid_palette_id(b""));
        assert!(!is_valid_palette_id(b"Caps"));
        assert!(!is_valid_palette_id(b"elevenchars"));
        assert!(!is_valid_palette_id(b"a-b"));
        assert_eq!(strip_palette_prefix(b"cxpal_dusk_1"), 6);
        assert_eq!(strip_palette_prefix(b"cxpal_"), -1);
        assert_eq!(strip_palette_prefix(b"other_dusk"), -1);
        assert!(is_server_content_kind(RES_KIND_ERF));
        assert!(is_server_content_kind(RES_KIND_NWSYNC));
        assert!(!is_server_content_kind(3));

        assert_eq!(parse_at_role_name(b"@ACCENT"), ROLE_ACCENT as i32);
        assert_eq!(parse_at_role_name(b"@tx2"), ROLE_TX2 as i32);
        assert_eq!(parse_at_role_name(b"@nope"), -1);
        assert_eq!(parse_at_role_name(b"accent"), -1);
        assert_eq!(parse_at_role_name(b"@7"), -1);

        // Every role name roundtrips through format_palette_role_line -> parse_palette_line.
        let mut line = [0u8; 32];
        for role in 0..ROLE_COUNT {
            let rgba = pack_rgba((role * 7) as u8, (role * 5) as u8, (role * 3) as u8, if role % 2 == 0 { 0xFF } else { 0x80 });
            let n = format_palette_role_line(role, rgba, &mut line);
            let parsed = parse_palette_line(&line[..n]);
            assert_eq!(parsed.kind, PAL_LINE_ROLE);
            assert_eq!(parsed.role_idx, role as i32);
            assert_eq!(parsed.rgba, rgba);
        }

        // BOM + comment + error handling
        let bom_line = b"\xEF\xBB\xBF  # comment\r";
        assert_eq!(parse_palette_line(bom_line).kind, PAL_LINE_EMPTY);
        assert_eq!(parse_palette_line(b"accent").kind, PAL_LINE_ERR_NO_EQ);
        assert_eq!(parse_palette_line(b"sparkle=#ffffff").kind, PAL_LINE_ERR_BAD_ROLE);
        assert_eq!(parse_palette_line(b"accent=#fff").kind, PAL_LINE_ERR_BAD_HEX);
    }

    #[test]
    fn theme_presets_nineslice_and_chrome_geometry() {
        let mut slate = [0u32; ROLE_COUNT];
        let mut ember = [0u32; ROLE_COUNT];
        let mut ash = [0u32; ROLE_COUNT];
        assert!(build_builtin_palette(0, &mut slate));
        assert!(build_builtin_palette(1, &mut ember));
        assert!(build_builtin_palette(4, &mut ash));
        assert_eq!(slate[ROLE_ACCENT], 0x3357_85FF);
        assert_eq!(slate[ROLE_TX], 0xD8DE_E9FF);
        assert_eq!(ember[ROLE_WARN], 0xD9A3_5AFF);
        assert_eq!(ash[ROLE_WARN], 0xD9A3_5AFF);
        let (er, _, eb) = unpack_rgb(rgba_rgb(ember[ROLE_ACCENT]));
        assert!(er > eb);
        let (ar, ag, ab) = unpack_rgb(rgba_rgb(ash[ROLE_ACCENT]));
        assert_eq!(ar, ag);
        assert_eq!(ag, ab);

        let b = clamp_nine_slice_borders(10, 10, 8, 8, 8, 8);
        assert_eq!((b.l, b.r, b.inner_w, b.t, b.b, b.inner_h), (5, 5, 0, 5, 5, 0));

        let mut quads = [SkinQuad::default(); 9];
        assert_eq!(nine_slice_plan(0.0, 0.0, 100.0, 50.0, 64, 32, 4, 4, 4, 4, 2.0, &mut quads), 9);
        assert_eq!(nine_slice_plan(0.0, 0.0, 10.0, 10.0, 64, 64, 8, 8, 8, 8, 1.0, &mut quads), 4);
        assert_eq!(nine_slice_plan(0.0, 0.0, 0.0, 10.0, 64, 64, 8, 8, 8, 8, 1.0, &mut quads), 0);

        assert_eq!(native_bar_width(1.0), 18.0);
        assert_eq!(native_bar_width(1.5), 27.0);
        let (ok, tx0, ty0, tx1, ty1) = native_thumb_rect(0.0, 0.0, 18.0, 236.0, 0.0, 100.0, 200.0);
        assert!(ok && tx0 == 4.0 && tx1 == 14.0 && ty0 == 20.0 && ty1 == 116.0);
        assert_eq!(native_scrollbar_arrow(0.0, 236.0, 18.0, 17.0), -1);
        assert_eq!(native_scrollbar_arrow(0.0, 236.0, 18.0, 18.0), 0);
        assert_eq!(native_scrollbar_arrow(0.0, 236.0, 18.0, 218.0), 1);

        let sb = drop_shadow_bounds_i32(10, 20, 110, 120, 6, 200, 200);
        assert_eq!((sb.lead, sb.rx1, sb.by1, sb.has_right, sb.has_bottom, sb.has_corner), (3, 116, 126, 1, 1, 1));
    }
}
