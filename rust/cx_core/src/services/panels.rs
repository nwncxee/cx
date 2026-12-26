//! Verus-verified pure cores for `managed/Services/Panels/`:
//! `PanelModel` limits, `PanelPulse`, `PanelStyle`, `PanelMarkup`, `PanelParser`
//! (bounded-depth RFC 8259 JSON -> `PanelDecl[]`/`PanelStyle` + binary wire encoder),
//! and `PanelLayout` geometry/colour helpers.

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---------------------------------------------------------------------------
// Limits & constants (`PanelLimits`, `FontRegistry`, `TextStyle`)
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_JSON_BYTES: usize = 12_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PANELS: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BLOCKS: usize = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEPTH: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RUNS: usize = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TEXT: usize = 400;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ICONS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_IMAGES: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ICON_NAME: usize = 120;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RESREF: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SIZES: usize = 12;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_STYLE_NORMAL: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_STYLE_ITALIC: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOLD_WEIGHT: i32 = 700;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_WEIGHT: i32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WEIGHT: i32 = 900;

pub const ABS_MIN_WIDTH: f32 = 32.0;
pub const ABS_MAX_WIDTH: f32 = 2000.0;
pub const MIN_ICON_PX: f32 = 4.0;
pub const MAX_ICON_PX: f32 = 256.0;
pub const MAX_IMAGE_PX: f32 = 1024.0;
pub const MAX_LEN: f32 = 256.0;
pub const MIN_SIZE: f32 = 0.25;
pub const MAX_SIZE: f32 = 6.0;

// Enum discriminants matching C# definitions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BG_DIR_VERTICAL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BG_DIR_HORIZONTAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BG_DIR_DIAGONAL: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PULSE_SINE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PULSE_TRIANGLE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PULSE_SQUARE: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_RIGHT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_LEFT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_ABOVE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_BELOW: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_START: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_CENTER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_END: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CARD_LOOK_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CARD_LOOK_NATIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CARD_LOOK_FLAT: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_STATUS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_TEXT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_DIVIDER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_ICONS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_SECTION: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_FOOTER: u8 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP_LEFT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP_RIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM_LEFT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM_RIGHT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_LEFT: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_RIGHT: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_CENTER: u8 = 8;

/// Icon classification tags for `PanelLayout::AddIcon`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ICON_SRC_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ICON_SRC_RESREF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ICON_SRC_ITEM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ICON_SRC_LOOK: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ICON_SRC_MODEL: u8 = 4;

/// Mirror of `CX.Services.Panels.Paint`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PaintVal {
    pub v: u32,
    pub role: u16,
    pub _pad: u16,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPaintVal(PaintVal);
}

impl PaintVal {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn literal(rgba: u32) -> Self {
        Self { v: rgba, role: 0, _pad: 0 }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn of_role(role_idx: u8, alpha: u8) -> Self {
        Self {
            v: alpha as u32,
            role: (role_idx as u16) + 1,
            _pad: 0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (self.role != 0 || self.v != 0),
    ))]
    pub const fn is_set(self) -> bool {
        self.role != 0 || self.v != 0
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.role == self.role,
    ))]
    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self {
            v: (self.v & 0xFFFF_FF00u32) | (alpha as u32),
            role: self.role,
            _pad: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Verus-verified predicates & parsers
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 0 || (0 <= r && r <= 15),
))]
fn hex_digit(b: u8) -> i32 {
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

/// True when `name` is an `@...` image name or fits within `MAX_RESREF` (16) bytes.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((name.len() > 0 && name[0] == b'@') || name.len() <= MAX_RESREF),
))]
pub fn name_ok_bytes(name: &[u8]) -> bool {
    (name.len() > 0 && name[0] == b'@') || name.len() <= MAX_RESREF
}

/// UTF-16 code-unit aware `PanelLimits.NameOk` matching C# `name.StartsWith('@') || name.Length <= MaxResref`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_ok_str(name: &str) -> bool {
    name.starts_with('@') || name.encode_utf16().count() <= MAX_RESREF
}

/// True when `look` wants native GUI art (`CardLook.Native` => true, `Flat` => false, `Auto` => `player_native`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (look == CARD_LOOK_NATIVE) ==> r,
        (look == CARD_LOOK_FLAT) ==> !r,
        (look != CARD_LOOK_NATIVE && look != CARD_LOOK_FLAT) ==> (r == player_native),
))]
pub const fn wants_native(look: u8, player_native: bool) -> bool {
    if look == CARD_LOOK_NATIVE {
        true
    } else if look == CARD_LOOK_FLAT {
        false
    } else {
        player_native
    }
}

/// True when `s` is an ASCII whole number in `100..=900` (`PanelMarkup.IsWeight`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (s.len() >= 3),
))]
pub fn is_weight_bytes(s: &[u8]) -> bool {
    let n = s.len();
    if n == 0 || n > 10 {
        return false;
    }
    let mut val: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == s.len(),
                n <= 10,
                0 <= val <= MAX_WEIGHT,
                i == 0 ==> val == 0,
                i == 1 ==> val <= 9,
                i == 2 ==> val <= 99,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = s[i];
        if c < b'0' || c > b'9' {
            return false;
        }
        let d = (c - b'0') as i32;
        if val > (MAX_WEIGHT - d) / 10 {
            return false;
        }
        val = val * 10 + d;
        i += 1;
    }
    val >= MIN_WEIGHT && val <= MAX_WEIGHT
}

/// Parse an ASCII weight in `100..=900`, returning `Some(w)` or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (MIN_WEIGHT <= r.unwrap() && r.unwrap() <= MAX_WEIGHT),
))]
pub fn parse_weight_bytes(s: &[u8]) -> Option<i32> {
    let n = s.len();
    if n == 0 || n > 10 {
        return None;
    }
    let mut val: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == s.len(),
                n <= 10,
                0 <= val <= MAX_WEIGHT,
                i == 0 ==> val == 0,
                i == 1 ==> val <= 9,
                i == 2 ==> val <= 99,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = s[i];
        if c < b'0' || c > b'9' {
            return None;
        }
        let d = (c - b'0') as i32;
        if val > (MAX_WEIGHT - d) / 10 {
            return None;
        }
        val = val * 10 + d;
        i += 1;
    }
    if val >= MIN_WEIGHT && val <= MAX_WEIGHT {
        Some(val)
    } else {
        None
    }
}

/// True iff every byte in `sides` is one of `t`, `r`, `b`, `l`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (forall|k: int| 0 <= k < sides.len() ==> (sides[k] == b't' || sides[k] == b'r' || sides[k] == b'b' || sides[k] == b'l')),
))]
pub fn sides_valid(sides: &[u8]) -> bool {
    let n = sides.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == sides.len(),
                forall|k: int| 0 <= k < i as int ==> (sides[k] == b't' || sides[k] == b'r' || sides[k] == b'b' || sides[k] == b'l'),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = sides[i];
        if c != b't' && c != b'r' && c != b'b' && c != b'l' {
            return false;
        }
        i += 1;
    }
    true
}

/// Parse `#RRGGBB` (opaque) or `#RRGGBBAA` into `0xRRGGBBAA`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (s.len() == 7 || s.len() == 9),
))]
pub fn parse_hex_rgba(s: &[u8]) -> Option<u32> {
    let n = s.len();
    if (n != 7 && n != 9) || s[0] != b'#' {
        return None;
    }
    let mut val: u32 = 0;
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= i <= n, n == s.len(), n == 7 || n == 9]);
            verus_builtin::decreases(n - i);
        });
        let d = hex_digit(s[i]);
        if d < 0 {
            return None;
        }
        val = (val << 4) | (d as u32);
        i += 1;
    }
    if n == 7 {
        Some((val << 8) | 0xFFu32)
    } else {
        Some(val)
    }
}

/// Match a role identifier (`@accent`, ASCII case-insensitive) to `CX.Ui.Role` index `0..28`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_role_name(s: &[u8]) -> Option<u8> {
    const NAMES: [&[u8]; 28] = [
        b"panelbg", b"border", b"headerbg", b"catbg", b"subbg", b"colborder", b"navon", b"accent",
        b"accent2", b"input", b"selected", b"tx", b"tx2", b"tx3", b"grip", b"hi", b"toggleoff",
        b"frame", b"frame2", b"track", b"listbg", b"masterbg", b"stripbg", b"stripborder",
        b"warn", b"off", b"badgeframe", b"ok",
    ];
    if s.len() < 2 || s[0] != b'@' {
        return None;
    }
    let body = &s[1..];
    for (idx, &name) in NAMES.iter().enumerate() {
        if body.len() == name.len()
            && body
                .iter()
                .zip(name.iter())
                .all(|(&a, &b)| a.to_ascii_lowercase() == b)
        {
            return Some(idx as u8);
        }
    }
    None
}

/// Parse a `Paint` literal (`#RRGGBB`, `#RRGGBBAA`, `@role`, or `@role/AA`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_paint(s: &[u8]) -> Option<PaintVal> {
    if s.is_empty() {
        return None;
    }
    if s[0] != b'@' {
        return parse_hex_rgba(s).map(PaintVal::literal);
    }
    let slash = s.iter().position(|&b| b == b'/');
    let mut alpha: u8 = 0xFF;
    let role_part = if let Some(pos) = slash {
        if s.len() - pos != 3 {
            return None;
        }
        let hi = hex_digit(s[pos + 1]);
        let lo = hex_digit(s[pos + 2]);
        if hi < 0 || lo < 0 {
            return None;
        }
        alpha = ((hi << 4) | lo) as u8;
        &s[..pos]
    } else {
        s
    };
    let role = parse_role_name(role_part)?;
    Some(PaintVal::of_role(role, alpha))
}

/// Classify a panel icon source string (`PanelLayout.AddIcon`).
/// Returns `(ICON_SRC_*, item_oid)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= ICON_SRC_MODEL,
        r.0 != ICON_SRC_ITEM ==> r.1 == 0,
))]
pub fn classify_icon_src(src: &[u8]) -> (u8, u32) {
    if crate::nui::tails::starts_with_bytes(src, b"@item:") {
        return match crate::nui::tails::try_item_id(src) {
            Some(oid) => (ICON_SRC_ITEM, oid),
            None => (ICON_SRC_SKIP, 0),
        };
    }
    if crate::nui::tails::starts_with_bytes(src, b"@look:") {
        return (ICON_SRC_LOOK, 0);
    }
    if crate::nui::tails::starts_with_bytes(src, b"@model:") {
        return if src.len() > 7 {
            (ICON_SRC_MODEL, 0)
        } else {
            (ICON_SRC_SKIP, 0)
        };
    }
    if src.len() > 0 && src[0] == b'@' {
        return (ICON_SRC_SKIP, 0);
    }
    (ICON_SRC_RESREF, 0)
}

// ---------------------------------------------------------------------------
// `no_std` floating-point helpers (`PanelPulse`, `PanelStyle`, `PanelLayout`)
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sin_rad_f64(mut x: f64) -> f64 {
    const TWO_PI: f64 = core::f64::consts::TAU;
    const PI: f64 = core::f64::consts::PI;
    const HALF_PI: f64 = core::f64::consts::FRAC_PI_2;
    // Reduce to [-pi, pi]
    x -= ((x + PI) / TWO_PI) as i64 as f64 * TWO_PI;
    if x > PI {
        x -= TWO_PI;
    } else if x < -PI {
        x += TWO_PI;
    }
    // Fold into [-pi/2, pi/2]
    if x > HALF_PI {
        x = PI - x;
    } else if x < -HALF_PI {
        x = -PI - x;
    }
    let x2 = x * x;
    // 11th-order Taylor polynomial on [-pi/2, pi/2] (max error < 3e-9)
    x * (1.0
        + x2 * (-1.0 / 6.0
            + x2 * (1.0 / 120.0
                + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0 - x2 / 39_916_800.0)))))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ln_f64(x: f64) -> f64 {
    if x <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let bits = x.to_bits();
    let exp = (((bits >> 52) & 0x7FF) as i32) - 1023;
    let mant = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | (1023u64 << 52));
    // mant in [1, 2); use atanh series y = (m - 1)/(m + 1) in [0, 1/3)
    let y = (mant - 1.0) / (mant + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    for k in 1..=9 {
        term *= y2;
        sum += term / (2 * k + 1) as f64;
    }
    (exp as f64) * core::f64::consts::LN_2 + 2.0 * sum
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_f64(x: f64) -> f64 {
    if x < -700.0 {
        return 0.0;
    }
    if x > 700.0 {
        return f64::INFINITY;
    }
    // Split x = k * ln(2) + r, |r| <= ln(2)/2
    let kf = x / core::f64::consts::LN_2;
    let k = if kf >= 0.0 { (kf + 0.5) as i32 } else { (kf - 0.5) as i32 };
    let r = x - (k as f64) * core::f64::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    for n in 1..=12 {
        term *= r / (n as f64);
        sum += term;
    }
    let pow2 = f64::from_bits(((k + 1023).clamp(1, 2046) as u64) << 52);
    sum * pow2
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn pow_f32(base: f32, exp: f32) -> f32 {
    if exp == 0.0 {
        return 1.0;
    }
    if base <= 0.0 {
        return 0.0;
    }
    if exp == 1.0 {
        return base;
    }
    exp_f64((exp as f64) * ln_f64(base as f64)) as f32
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ceil_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let t = (x as i64) as f32;
    if x > t { t + 1.0 } else { t }
}

/// Round-to-even matching C# `MathF.Round(x)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn round_to_even_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let t = (x as i64) as f32;
    let frac = x - t;
    if frac > 0.5 {
        t + 1.0
    } else if frac < -0.5 {
        t - 1.0
    } else if frac == 0.5 {
        if ((x as i64) & 1) != 0 { t + 1.0 } else { t }
    } else if frac == -0.5 {
        if ((x as i64) & 1) != 0 { t - 1.0 } else { t }
    } else {
        t
    }
}

/// Exact match for `PanelPulse.Alpha(ms, min, periodMs, shape)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pulse_alpha(ms: i64, min: f32, period_ms: f32, shape: u8) -> f32 {
    let period_i = period_ms as i64;
    if period_i == 0 || !period_ms.is_finite() || period_ms == 0.0 {
        return min;
    }
    let phase = (ms % period_i) as f32 / period_ms;
    let wave = match shape {
        PULSE_TRIANGLE => {
            if phase < 0.25 {
                0.5 + 2.0 * phase
            } else if phase < 0.75 {
                1.5 - 2.0 * phase
            } else {
                2.0 * phase - 1.5
            }
        }
        PULSE_SQUARE => {
            if phase < 0.5 { 1.0 } else { 0.0 }
        }
        _ => 0.5 + 0.5 * (sin_rad_f64(core::f64::consts::TAU * (phase as f64)) as f32),
    };
    min + (1.0 - min) * wave
}

/// Nearest step of `sizes` to `v` (`PanelStyle.Snap`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_size(sizes: &[f32], v: f32) -> f32 {
    if sizes.is_empty() {
        return v;
    }
    let mut best = sizes[0];
    let mut best_d = (best - v).abs();
    for &s in &sizes[1..] {
        let d = (s - v).abs();
        if d < best_d {
            best = s;
            best_d = d;
        }
    }
    best
}

/// Channel-wise linear interpolation matching `PanelLayout.Mix(a, b, t)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mix_rgba(a: u32, b: u32, t: f32) -> u32 {
    let ch = |sh: u32| -> u32 {
        let ca = ((a >> sh) & 0xFF) as f32;
        let cb = ((b >> sh) & 0xFF) as f32;
        ((ca * (1.0 - t) + cb * t) as u32) << sh
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// Compute anchored image position `(x, y)` inside `(panel_w, panel_h)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anchor_pos(panel_w: f32, panel_h: f32, img_w: f32, img_h: f32, at: u8) -> (f32, f32) {
    let x = match at {
        ANCHOR_TOP_RIGHT | ANCHOR_BOTTOM_RIGHT | ANCHOR_RIGHT => panel_w - img_w,
        ANCHOR_TOP | ANCHOR_BOTTOM | ANCHOR_CENTER => (panel_w - img_w) * 0.5,
        _ => 0.0,
    };
    let y = match at {
        ANCHOR_BOTTOM_LEFT | ANCHOR_BOTTOM_RIGHT | ANCHOR_BOTTOM => panel_h - img_h,
        ANCHOR_LEFT | ANCHOR_RIGHT | ANCHOR_CENTER => (panel_h - img_h) * 0.5,
        _ => 0.0,
    };
    (x, y)
}

/// Ring count for panel glow (`Math.Max(1, (int)MathF.Ceiling(spread * scale / step))`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glow_steps(spread: f32, scale: f32, step: f32) -> i32 {
    if step <= 0.0 || !step.is_finite() {
        return 1;
    }
    let c = ceil_f32(spread * scale / step) as i32;
    if c < 1 { 1 } else { c }
}

/// Alpha byte for glow ring `n` (1-based) of `steps`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glow_ring_alpha(a0: u32, n: i32, steps: i32, falloff: f32, glow_alpha: f32) -> u32 {
    if steps <= 0 {
        return 0;
    }
    let t = 1.0 - ((n - 1) as f32) / (steps as f32);
    ((a0 as f32) * pow_f32(t, falloff) * glow_alpha) as u32
}

/// Horizontal alignment offset `max(0, shift)` for `align` (0=left, 1=right, 2=center).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn align_shift(align: i32, w: f32, width: f32) -> f32 {
    let shift = match align {
        1 => w - width,
        2 => (w - width) * 0.5,
        _ => 0.0,
    };
    if shift > 0.0 { shift } else { 0.0 }
}

/// Compute up to 4 border edge rects `[x0, y0, x1, y1]` for `PanelLayout.Frame`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn frame_edge_rects(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    scale: f32,
    sides: &[u8],
) -> (usize, [[f32; 4]; 4]) {
    let raw_t = width * scale;
    let t = if raw_t > 1.0 { raw_t } else { 1.0 };
    let top = sides.contains(&b't');
    let bot = sides.contains(&b'b');
    let left = sides.contains(&b'l');
    let right = sides.contains(&b'r');
    let mut rects = [[0.0f32; 4]; 4];
    let mut n = 0usize;
    if top {
        rects[n] = [x0, y0, x1, y0 + t];
        n += 1;
    }
    if bot {
        rects[n] = [x0, y1 - t, x1, y1];
        n += 1;
    }
    let ya = if top { y0 + t } else { y0 };
    let yb = if bot { y1 - t } else { y1 };
    if left {
        rects[n] = [x0, ya, x0 + t, yb];
        n += 1;
    }
    if right {
        rects[n] = [x1 - t, ya, x1, yb];
        n += 1;
    }
    (n, rects)
}

/// Expand `{item.name}` and `{item.stack}` placeholders in panel text.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn expand_subject(text: &str, name: &str, stack: &str) -> String {
    if !text.contains('{') {
        return String::from(text);
    }
    text.replace("{item.name}", name)
        .replace("{item.stack}", stack)
}

// ---------------------------------------------------------------------------
// Data models (`PanelStyle`, `Run`, `Block`, `PanelImage`, `PanelDecl`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct PanelStyleData {
    pub width: f32,
    pub min_width: f32,
    pub max_width: f32,
    pub sizes: Vec<f32>,
    pub pad: f32,
    pub gap: f32,
    pub text_gap: f32,
    pub status_gap: f32,
    pub icon_gap: f32,
    pub frame_inset: f32,
    pub divider_margin: f32,
    pub divider_thick: f32,
    pub section_pad: f32,
    pub footer_pad: f32,
    pub footer_split: f32,
    pub status_px: f32,
    pub icons_px: f32,
    pub image_size: f32,
    pub leading: f32,
    pub slant: f32,
    pub tab_x: f32,
    pub tab_pad: f32,
    pub tab_extra: f32,
    pub tab_drop: f32,
    pub text: PaintVal,
    pub bg_from: PaintVal,
    pub border: PaintVal,
    pub frame_line: PaintVal,
    pub tab_bg: PaintVal,
    pub divider: PaintVal,
    pub footer_band: PaintVal,
    pub frame_fill: PaintVal,
    pub tab_text: PaintVal,
    pub shadow: PaintVal,
    pub border2: PaintVal,
    pub glow: PaintVal,
    pub corners: PaintVal,
    pub bg_to: Option<PaintVal>,
    pub dim_color: PaintVal,
    pub dim_alpha: u8,
    pub dir: u8,
    pub look: u8,
    pub border_w: f32,
    pub frame_w: f32,
    pub border2_w: f32,
    pub border2_inset: f32,
    pub shadow_dx: f32,
    pub shadow_dy: f32,
    pub glow_spread: f32,
    pub glow_alpha: f32,
    pub corner_len: f32,
    pub corner_w: f32,
    pub sides: String,
    pub pulse_min: f32,
    pub pulse_period_ms: f32,
    pub pulse_wave: u8,
    pub glow_falloff: f32,
    pub glow_step: f32,
    pub diag_mix: f32,
    pub side: u8,
    pub align: u8,
    pub flip: bool,
    pub offset: f32,
    pub card_gap: f32,
    pub dx: f32,
    pub dy: f32,
    pub delay: f32,
    pub fade_in: f32,
    pub fade_out: f32,
}

impl Default for PanelStyleData {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            width: 300.0,
            min_width: 160.0,
            max_width: 480.0,
            sizes: vec![0.7, 0.85, 1.0, 1.15, 1.3, 1.6, 2.0],
            pad: 10.0,
            gap: 4.0,
            text_gap: 2.0,
            status_gap: 6.0,
            icon_gap: 4.0,
            frame_inset: 2.0,
            divider_margin: 3.0,
            divider_thick: 1.0,
            section_pad: 6.0,
            footer_pad: 5.0,
            footer_split: 0.62,
            status_px: 22.0,
            icons_px: 28.0,
            image_size: 64.0,
            leading: 1.0,
            slant: 0.2,
            tab_x: 8.0,
            tab_pad: 6.0,
            tab_extra: 4.0,
            tab_drop: 2.0,
            // Role::Tx = 11, Role::PanelBg = 0, Role::Border = 1, Role::Grip = 14, Role::MasterBg = 21
            text: PaintVal::of_role(11, 0xFF),
            bg_from: PaintVal::of_role(0, 0xF2),
            border: PaintVal::of_role(1, 0xFF),
            frame_line: PaintVal::of_role(14, 0xC0),
            tab_bg: PaintVal::of_role(21, 0xB0),
            divider: PaintVal::literal(0xFFFF_FF30),
            footer_band: PaintVal::literal(0x0000_0066),
            frame_fill: PaintVal::literal(0x0000_0066),
            tab_text: PaintVal::default(),
            shadow: PaintVal::default(),
            border2: PaintVal::default(),
            glow: PaintVal::default(),
            corners: PaintVal::default(),
            bg_to: None,
            dim_color: PaintVal::literal(0xFFFF_FFFF),
            dim_alpha: 0x99,
            dir: BG_DIR_VERTICAL,
            look: CARD_LOOK_AUTO,
            border_w: 1.0,
            frame_w: 1.0,
            border2_w: 1.0,
            border2_inset: 3.0,
            shadow_dx: 1.0,
            shadow_dy: 1.0,
            glow_spread: 8.0,
            glow_alpha: 0.5,
            corner_len: 12.0,
            corner_w: 2.0,
            sides: String::from("trbl"),
            pulse_min: 0.35,
            pulse_period_ms: 1200.0,
            pulse_wave: PULSE_SINE,
            glow_falloff: 1.0,
            glow_step: 1.0,
            diag_mix: 0.5,
            side: SIDE_RIGHT,
            align: ALIGN_START,
            flip: true,
            offset: 8.0,
            card_gap: 8.0,
            dx: 0.0,
            dy: 0.0,
            delay: -1.0,
            fade_in: -1.0,
            fade_out: -1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunData {
    pub text: String,
    pub icon: String,
    pub rgba: PaintVal,
    pub size: f32,
    pub italic: bool,
    pub brk: bool,
    pub weight: i32,
    pub style: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockData {
    pub kind: u8,
    pub runs: Vec<RunData>,
    pub right: Vec<RunData>,
    pub icon: String,
    pub frame: bool,
    pub pulse: bool,
    pub color: PaintVal,
    pub tint: PaintVal,
    pub frame_fill: PaintVal,
    pub frame_line: PaintVal,
    pub size: f32,
    pub align: i32,
    pub after: Option<f32>,
    pub pad: Option<f32>,
    pub margin: Option<f32>,
    pub thick: Option<f32>,
    pub spacing: Option<f32>,
    pub inset: Option<f32>,
    pub icons: Vec<String>,
    pub icon_px: f32,
    pub kids: Vec<BlockData>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelImageData {
    pub src: String,
    pub w: f32,
    pub h: f32,
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
    pub at: u8,
    pub crop: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelDeclData {
    pub st: PanelStyleData,
    pub tab: String,
    pub item: String,
    pub blocks: Vec<BlockData>,
    pub images: Vec<PanelImageData>,
}

// ---------------------------------------------------------------------------
// `PanelMarkup.TryParse`
// ---------------------------------------------------------------------------

/// `w` snapped to the nearest hundred in `100..=900`: each distinct weight a card names becomes a face to bake (and a
/// variable-font instance to cut), so a server gets at most nine, not eight hundred.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_weight(w: i32) -> i32 {
    (w.saturating_add(50) / 100 * 100).clamp(MIN_WEIGHT, MAX_WEIGHT)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_tag<'a>(body: &'a str) -> Option<(&'a str, &'a str, f32)> {
    let (name, arg, has_eq) = match body.find('=') {
        Some(eq) => (&body[..eq], &body[eq + 1..], true),
        None => (body, "", false),
    };
    match name {
        "/c" | "/s" | "i" | "/i" | "br" | "b" | "/b" | "/w" | "n" | "/n" => {
            if !has_eq { Some((name, arg, 0.0)) } else { None }
        }
        "w" => {
            if has_eq && is_weight_bytes(arg.as_bytes()) {
                Some((name, arg, 0.0))
            } else {
                None
            }
        }
        "c" => {
            if has_eq && parse_paint(arg.as_bytes()).is_some() {
                Some((name, arg, 0.0))
            } else {
                None
            }
        }
        "s" => {
            if !has_eq {
                return None;
            }
            let sz = arg.trim().parse::<f32>().ok()?;
            if sz.is_finite() { Some((name, arg, sz)) } else { None }
        }
        "icon" => {
            if !has_eq {
                return None;
            }
            let len = arg.encode_utf16().count();
            if len > 0 && len <= MAX_ICON_NAME {
                Some((name, arg, 0.0))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Exact Rust port of `PanelMarkup.TryParse`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_markup(s: &str, sizes: &[f32]) -> Result<Vec<RunData>, String> {
    if s.encode_utf16().count() > MAX_TEXT {
        return Err(format!("text over {MAX_TEXT} characters"));
    }
    let mut list: Vec<RunData> = Vec::new();
    let mut colors: Vec<PaintVal> = Vec::new();
    let mut size_stack: Vec<f32> = Vec::new();
    let mut italic: i32 = 0;
    let mut weights: Vec<i32> = Vec::new();
    let mut upright: i32 = 0;
    let mut buf = String::new();

    let flush = |buf: &mut String,
                 list: &mut Vec<RunData>,
                 colors: &[PaintVal],
                 size_stack: &[f32],
                 italic: i32,
                 weights: &[i32],
                 upright: i32| {
        if buf.is_empty() {
            return;
        }
        list.push(RunData {
            text: core::mem::take(buf),
            icon: String::new(),
            rgba: colors.last().copied().unwrap_or_default(),
            size: size_stack.last().copied().unwrap_or(0.0),
            italic: italic > 0,
            brk: false,
            weight: weights.last().copied().unwrap_or(0),
            style: if upright > 0 { FONT_STYLE_NORMAL } else { 0 },
        });
    };

    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        if ch == '\n' {
            flush(&mut buf, &mut list, &colors, &size_stack, italic, &weights, upright);
            list.push(RunData {
                text: String::new(),
                icon: String::new(),
                rgba: PaintVal::default(),
                size: 0.0,
                italic: false,
                brk: true,
                weight: 0,
                style: 0,
            });
            i += ch_len;
            continue;
        }
        if ch != '<' {
            buf.push(ch);
            i += ch_len;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
            buf.push('<');
            i += 2;
            continue;
        }
        let end = s[i + 1..].find('>').map(|rel| i + 1 + rel);
        let parsed = end.and_then(|e| parse_tag(&s[i + 1..e]).map(|t| (e, t)));
        let Some((end_idx, (name, arg, sz))) = parsed else {
            buf.push('<');
            i += 1;
            continue;
        };
        flush(&mut buf, &mut list, &colors, &size_stack, italic, &weights, upright);
        match name {
            "c" => colors.push(parse_paint(arg.as_bytes()).unwrap_or_default()),
            "/c" => {
                colors.pop();
            }
            "s" => size_stack.push(snap_size(sizes, sz)),
            "/s" => {
                size_stack.pop();
            }
            "i" => italic += 1,
            "/i" => {
                if italic > 0 {
                    italic -= 1;
                }
            }
            "b" => weights.push(BOLD_WEIGHT),
            "w" => {
                if let Some(w) = parse_weight_bytes(arg.as_bytes()) {
                    weights.push(snap_weight(w));
                }
            }
            "n" => upright += 1,
            "/n" => {
                if upright > 0 {
                    upright -= 1;
                }
            }
            "/b" | "/w" => {
                weights.pop();
            }
            "br" => list.push(RunData {
                text: String::new(),
                icon: String::new(),
                rgba: PaintVal::default(),
                size: 0.0,
                italic: false,
                brk: true,
                weight: 0,
                style: 0,
            }),
            "icon" => {
                if !name_ok_str(arg) {
                    return Err(format!(
                        "icon '{arg}' is over {MAX_RESREF} characters, the longest resref"
                    ));
                }
                list.push(RunData {
                    text: String::new(),
                    icon: String::from(arg),
                    rgba: colors.last().copied().unwrap_or_default(),
                    size: size_stack.last().copied().unwrap_or(0.0),
                    italic: false,
                    brk: false,
                    weight: 0,
                    style: 0,
                });
            }
            _ => {}
        }
        i = end_idx + 1;
    }
    flush(&mut buf, &mut list, &colors, &size_stack, italic, &weights, upright);
    if list.len() > MAX_RUNS {
        return Err(format!("more than {MAX_RUNS} runs in one text"));
    }
    Ok(list)
}

// ---------------------------------------------------------------------------
// Bounded-depth RFC 8259 JSON parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn get_prop(&self, key: &str) -> Option<&JsonVal> {
        let JsonVal::Obj(entries) = self else {
            return None;
        };
        // Last-wins lookup matching System.Text.Json TryGetProperty.
        for (k, v) in entries.iter().rev() {
            if k == key {
                return Some(v);
            }
        }
        None
    }
}

struct JsonParser<'a> {
    src: &'a str,
    s: &'a [u8],
    p: usize,
    max_depth: usize,
}

impl<'a> JsonParser<'a> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn skip_ws(&mut self) {
        while self.p < self.s.len() {
            match self.s[self.p] {
                b' ' | b'\t' | b'\r' | b'\n' => self.p += 1,
                _ => break,
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_root(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.p != self.s.len() {
            return Err(String::from("not JSON: unexpected trailing characters"));
        }
        Ok(val)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.skip_ws();
        if self.p >= self.s.len() {
            return Err(String::from("not JSON: unexpected end of input"));
        }
        match self.s[self.p] {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => {
                if self.s[self.p..].starts_with(b"true") {
                    self.p += 4;
                    Ok(JsonVal::Bool(true))
                } else {
                    Err(String::from("not JSON: invalid literal"))
                }
            }
            b'f' => {
                if self.s[self.p..].starts_with(b"false") {
                    self.p += 5;
                    Ok(JsonVal::Bool(false))
                } else {
                    Err(String::from("not JSON: invalid literal"))
                }
            }
            b'n' => {
                if self.s[self.p..].starts_with(b"null") {
                    self.p += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err(String::from("not JSON: invalid literal"))
                }
            }
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(String::from("not JSON: unexpected character")),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_object(&mut self, next_depth: usize) -> Result<JsonVal, String> {
        if next_depth > self.max_depth {
            return Err(String::from("not JSON: maximum depth exceeded"));
        }
        self.p += 1; // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        if self.p < self.s.len() && self.s[self.p] == b'}' {
            self.p += 1;
            return Ok(JsonVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            if self.p >= self.s.len() || self.s[self.p] != b'"' {
                return Err(String::from("not JSON: expected property name"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.p >= self.s.len() || self.s[self.p] != b':' {
                return Err(String::from("not JSON: expected ':'"));
            }
            self.p += 1;
            let val = self.parse_value(next_depth)?;
            entries.push((key, val));
            self.skip_ws();
            if self.p >= self.s.len() {
                return Err(String::from("not JSON: unterminated object"));
            }
            match self.s[self.p] {
                b',' => self.p += 1,
                b'}' => {
                    self.p += 1;
                    return Ok(JsonVal::Obj(entries));
                }
                _ => return Err(String::from("not JSON: expected ',' or '}'")),
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_array(&mut self, next_depth: usize) -> Result<JsonVal, String> {
        if next_depth > self.max_depth {
            return Err(String::from("not JSON: maximum depth exceeded"));
        }
        self.p += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.p < self.s.len() && self.s[self.p] == b']' {
            self.p += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            let val = self.parse_value(next_depth)?;
            items.push(val);
            self.skip_ws();
            if self.p >= self.s.len() {
                return Err(String::from("not JSON: unterminated array"));
            }
            match self.s[self.p] {
                b',' => self.p += 1,
                b']' => {
                    self.p += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(String::from("not JSON: expected ',' or ']'")),
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.p + 4 > self.s.len() {
            return Err(String::from("not JSON: truncated \\u escape"));
        }
        let mut v: u16 = 0;
        for _ in 0..4 {
            let d = hex_digit(self.s[self.p]);
            if d < 0 {
                return Err(String::from("not JSON: invalid \\u hex digit"));
            }
            v = (v << 4) | (d as u16);
            self.p += 1;
        }
        Ok(v)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_string(&mut self) -> Result<String, String> {
        self.p += 1; // '"'
        let mut out = String::new();
        while self.p < self.s.len() {
            let b = self.s[self.p];
            if b == b'"' {
                self.p += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(String::from("not JSON: unescaped control character"));
            }
            if b == b'\\' {
                self.p += 1;
                if self.p >= self.s.len() {
                    return Err(String::from("not JSON: truncated escape"));
                }
                let esc = self.s[self.p];
                self.p += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            if self.p + 2 > self.s.len()
                                || self.s[self.p] != b'\\'
                                || self.s[self.p + 1] != b'u'
                            {
                                return Err(String::from("not JSON: unpaired high surrogate"));
                            }
                            self.p += 2;
                            let u2 = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&u2) {
                                return Err(String::from("not JSON: invalid low surrogate"));
                            }
                            let cp = 0x10000
                                + (((u1 as u32) - 0xD800) << 10)
                                + ((u2 as u32) - 0xDC00);
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| String::from("not JSON: invalid unicode scalar"))?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&u1) {
                            return Err(String::from("not JSON: unpaired low surrogate"));
                        } else {
                            let ch = char::from_u32(u1 as u32)
                                .ok_or_else(|| String::from("not JSON: invalid unicode scalar"))?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(String::from("not JSON: invalid escape")),
                }
            } else {
                let chunk_start = self.p;
                while self.p < self.s.len() {
                    let c = self.s[self.p];
                    if c == b'"' || c == b'\\' || c < 0x20 {
                        break;
                    }
                    self.p += 1;
                }
                out.push_str(&self.src[chunk_start..self.p]);
            }
        }
        Err(String::from("not JSON: unterminated string"))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.p;
        if self.s[self.p] == b'-' {
            self.p += 1;
        }
        if self.p >= self.s.len() {
            return Err(String::from("not JSON: invalid number"));
        }
        if self.s[self.p] == b'0' {
            self.p += 1;
        } else if self.s[self.p].is_ascii_digit() {
            while self.p < self.s.len() && self.s[self.p].is_ascii_digit() {
                self.p += 1;
            }
        } else {
            return Err(String::from("not JSON: invalid number"));
        }
        if self.p < self.s.len() && self.s[self.p] == b'.' {
            self.p += 1;
            if self.p >= self.s.len() || !self.s[self.p].is_ascii_digit() {
                return Err(String::from("not JSON: invalid fraction"));
            }
            while self.p < self.s.len() && self.s[self.p].is_ascii_digit() {
                self.p += 1;
            }
        }
        if self.p < self.s.len() && (self.s[self.p] == b'e' || self.s[self.p] == b'E') {
            self.p += 1;
            if self.p < self.s.len() && (self.s[self.p] == b'+' || self.s[self.p] == b'-') {
                self.p += 1;
            }
            if self.p >= self.s.len() || !self.s[self.p].is_ascii_digit() {
                return Err(String::from("not JSON: invalid exponent"));
            }
            while self.p < self.s.len() && self.s[self.p].is_ascii_digit() {
                self.p += 1;
            }
        }
        let text = core::str::from_utf8(&self.s[start..self.p])
            .map_err(|_| String::from("not JSON: invalid number"))?;
        let val = text
            .parse::<f64>()
            .map_err(|_| String::from("not JSON: invalid number"))?;
        Ok(JsonVal::Num(val))
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_json(json: &str, max_depth: usize) -> Result<JsonVal, String> {
    if json.len() > MAX_JSON_BYTES {
        return Err(format!("over {MAX_JSON_BYTES} bytes"));
    }
    let mut parser = JsonParser {
        src: json,
        s: json.as_bytes(),
        p: 0,
        max_depth,
    };
    parser.parse_root()
}

// ---------------------------------------------------------------------------
// `PanelParser`: style & cards parsing
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_str<'a>(e: &'a JsonVal, name: &str, def: &'a str) -> Result<&'a str, String> {
    let Some(v) = e.get_prop(name) else {
        return Ok(def);
    };
    match v {
        JsonVal::Str(s) => Ok(s.as_str()),
        _ => Err(format!("{name} is a string")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_num(e: &JsonVal, name: &str, def: f32) -> Result<f32, String> {
    let Some(v) = e.get_prop(name) else {
        return Ok(def);
    };
    match v {
        JsonVal::Num(n) => {
            let f = *n as f32;
            if f.is_finite() {
                Ok(f)
            } else {
                Err(format!("{name} is a number"))
            }
        }
        _ => Err(format!("{name} is a number")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_clamped(e: &JsonVal, name: &str, def: f32, lo: f32, hi: f32) -> Result<f32, String> {
    Ok(j_num(e, name, def)?.clamp(lo, hi))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_len(e: &JsonVal, name: &str, field: &mut f32, lo: f32, hi: f32) -> Result<(), String> {
    *field = j_clamped(e, name, *field, lo, hi)?;
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_bool(e: &JsonVal, name: &str, def: bool) -> Result<bool, String> {
    let Some(v) = e.get_prop(name) else {
        return Ok(def);
    };
    match v {
        JsonVal::Bool(b) => Ok(*b),
        _ => Err(format!("{name} is true or false")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn color_of(v: &JsonVal, name: &str) -> Result<PaintVal, String> {
    if let JsonVal::Str(s) = v
        && let Some(p) = parse_paint(s.as_bytes())
    {
        return Ok(p);
    }
    Err(format!("{name} is a colour like #RRGGBB, #RRGGBBAA or @role"))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_col(e: &JsonVal, name: &str, def: PaintVal) -> Result<PaintVal, String> {
    match e.get_prop(name) {
        Some(v) => color_of(v, name),
        None => Ok(def),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_rgba(e: &JsonVal, name: &str, field: &mut PaintVal) -> Result<(), String> {
    if let Some(v) = e.get_prop(name) {
        *field = color_of(v, name)?;
    }
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn read_style_obj(e: &JsonVal, st: &mut PanelStyleData) -> Result<(), String> {
    if let Some(sz) = e.get_prop("sizes") {
        let JsonVal::Arr(arr) = sz else {
            return Err(format!("sizes is an array of 1-{MAX_SIZES} numbers"));
        };
        if arr.is_empty() || arr.len() > MAX_SIZES {
            return Err(format!("sizes is an array of 1-{MAX_SIZES} numbers"));
        }
        let mut l = Vec::with_capacity(arr.len());
        for item in arr {
            let JsonVal::Num(n) = item else {
                return Err(String::from("sizes is an array of numbers"));
            };
            let f = *n as f32;
            if !f.is_finite() {
                return Err(String::from("sizes is an array of numbers"));
            }
            l.push(f.clamp(MIN_SIZE, MAX_SIZE));
        }
        l.sort_by(|a, b| a.total_cmp(b));
        st.sizes = l;
    }
    j_len(e, "minwidth", &mut st.min_width, ABS_MIN_WIDTH, ABS_MAX_WIDTH)?;
    j_len(e, "maxwidth", &mut st.max_width, ABS_MIN_WIDTH, ABS_MAX_WIDTH)?;
    if st.max_width < st.min_width {
        st.max_width = st.min_width;
    }
    st.width = j_num(e, "width", st.width)?.clamp(st.min_width, st.max_width);
    j_len(e, "pad", &mut st.pad, 0.0, MAX_LEN)?;
    j_len(e, "gap", &mut st.gap, 0.0, MAX_LEN)?;
    j_len(e, "textgap", &mut st.text_gap, 0.0, MAX_LEN)?;
    j_len(e, "statusgap", &mut st.status_gap, 0.0, MAX_LEN)?;
    j_len(e, "icongap", &mut st.icon_gap, 0.0, MAX_LEN)?;
    j_len(e, "frameinset", &mut st.frame_inset, 0.0, MAX_LEN)?;
    j_len(e, "dividermargin", &mut st.divider_margin, 0.0, MAX_LEN)?;
    j_len(e, "dividerthick", &mut st.divider_thick, 0.0, MAX_LEN)?;
    j_len(e, "sectionpad", &mut st.section_pad, 0.0, MAX_LEN)?;
    j_len(e, "footerpad", &mut st.footer_pad, 0.0, MAX_LEN)?;
    j_len(e, "footersplit", &mut st.footer_split, 0.05, 0.95)?;
    j_len(e, "statuspx", &mut st.status_px, MIN_ICON_PX, MAX_ICON_PX)?;
    j_len(e, "iconspx", &mut st.icons_px, MIN_ICON_PX, MAX_ICON_PX)?;
    j_len(e, "imagesize", &mut st.image_size, 1.0, MAX_IMAGE_PX)?;
    j_len(e, "leading", &mut st.leading, 0.5, 4.0)?;
    j_len(e, "slant", &mut st.slant, -1.0, 1.0)?;
    j_len(e, "tabx", &mut st.tab_x, 0.0, MAX_LEN)?;
    j_len(e, "tabpad", &mut st.tab_pad, 0.0, MAX_LEN)?;
    j_len(e, "tabextra", &mut st.tab_extra, 0.0, MAX_LEN)?;
    j_len(e, "tabdrop", &mut st.tab_drop, 0.0, MAX_LEN)?;

    j_rgba(e, "color", &mut st.text)?;
    j_rgba(e, "border", &mut st.border)?;
    j_rgba(e, "divider", &mut st.divider)?;
    j_rgba(e, "footerband", &mut st.footer_band)?;
    j_rgba(e, "framefill", &mut st.frame_fill)?;
    j_rgba(e, "frameline", &mut st.frame_line)?;
    j_rgba(e, "tabcolor", &mut st.tab_bg)?;
    j_rgba(e, "tabtext", &mut st.tab_text)?;
    j_rgba(e, "dimcolor", &mut st.dim_color)?;
    j_rgba(e, "shadow", &mut st.shadow)?;
    j_rgba(e, "border2", &mut st.border2)?;
    j_rgba(e, "glow", &mut st.glow)?;
    j_rgba(e, "corners", &mut st.corners)?;

    let da_f = j_clamped(e, "dimalpha", (st.dim_alpha as f32) / 255.0, 0.0, 1.0)?;
    st.dim_alpha = round_to_even_f32(da_f * 255.0) as u8;

    j_len(e, "borderw", &mut st.border_w, 0.0, MAX_LEN)?;
    j_len(e, "framew", &mut st.frame_w, 0.0, MAX_LEN)?;
    j_len(e, "border2w", &mut st.border2_w, 0.0, MAX_LEN)?;
    j_len(e, "border2inset", &mut st.border2_inset, 0.0, MAX_LEN)?;
    j_len(e, "shadowdx", &mut st.shadow_dx, -16.0, 16.0)?;
    j_len(e, "shadowdy", &mut st.shadow_dy, -16.0, 16.0)?;
    j_len(e, "glowspread", &mut st.glow_spread, 0.0, 64.0)?;
    j_len(e, "glowalpha", &mut st.glow_alpha, 0.0, 1.0)?;
    j_len(e, "cornerlen", &mut st.corner_len, 0.0, MAX_LEN)?;
    j_len(e, "cornerw", &mut st.corner_w, 0.0, MAX_LEN)?;
    j_len(e, "pulsemin", &mut st.pulse_min, 0.0, 1.0)?;
    j_len(e, "pulseperiod", &mut st.pulse_period_ms, 100.0, 60_000.0)?;
    j_len(e, "glowfalloff", &mut st.glow_falloff, 0.1, 8.0)?;
    j_len(e, "glowstep", &mut st.glow_step, 1.0, 16.0)?;
    j_len(e, "diagmix", &mut st.diag_mix, 0.0, 1.0)?;

    st.pulse_wave = match j_str(e, "pulseshape", "")? {
        "" => st.pulse_wave,
        "sine" => PULSE_SINE,
        "triangle" => PULSE_TRIANGLE,
        "square" => PULSE_SQUARE,
        x => return Err(format!("pulseshape '{x}' is sine, triangle or square")),
    };
    let sides = j_str(e, "sides", st.sides.as_str())?;
    if !sides_valid(sides.as_bytes()) {
        return Err(String::from("sides uses only t, r, b and l"));
    }
    st.sides = String::from(sides);
    st.side = match j_str(e, "side", "")? {
        "" => st.side,
        "right" => SIDE_RIGHT,
        "left" => SIDE_LEFT,
        "above" => SIDE_ABOVE,
        "below" => SIDE_BELOW,
        x => return Err(format!("side '{x}' is right, left, above or below")),
    };
    st.align = match j_str(e, "align", "")? {
        "" => st.align,
        "start" => ALIGN_START,
        "center" => ALIGN_CENTER,
        "end" => ALIGN_END,
        x => return Err(format!("align '{x}' is start, center or end")),
    };
    st.look = match j_str(e, "look", "")? {
        "" => st.look,
        "auto" => CARD_LOOK_AUTO,
        "native" => CARD_LOOK_NATIVE,
        "flat" => CARD_LOOK_FLAT,
        x => return Err(format!("look '{x}' is auto, native or flat")),
    };
    st.flip = j_bool(e, "flip", st.flip)?;
    j_len(e, "offset", &mut st.offset, -MAX_LEN, MAX_LEN)?;
    j_len(e, "cardgap", &mut st.card_gap, -MAX_LEN, MAX_LEN)?;
    j_len(e, "dx", &mut st.dx, -1000.0, 1000.0)?;
    j_len(e, "dy", &mut st.dy, -1000.0, 1000.0)?;
    j_len(e, "delay", &mut st.delay, -1.0, 30.0)?;
    j_len(e, "fadein", &mut st.fade_in, -1.0, 10.0)?;
    j_len(e, "fadeout", &mut st.fade_out, -1.0, 10.0)?;

    if let Some(bg) = e.get_prop("bg") {
        match bg {
            JsonVal::Str(_) => {
                st.bg_from = color_of(bg, "bg")?;
                st.bg_to = None;
            }
            JsonVal::Obj(_) => {
                st.bg_from = j_col(bg, "from", st.bg_from)?;
                st.bg_to = match bg.get_prop("to") {
                    Some(to) => Some(color_of(to, "to")?),
                    None => None,
                };
                st.dir = match j_str(bg, "dir", "v")? {
                    "h" => BG_DIR_HORIZONTAL,
                    "d" => BG_DIR_DIAGONAL,
                    _ => BG_DIR_VERTICAL,
                };
            }
            _ => return Err(String::from("bg is a colour or {from, to, dir}")),
        }
    }
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_crop(image: &JsonVal, src: &str) -> Result<[f32; 4], String> {
    let Some(c) = image.get_prop("crop") else {
        return Ok([0.0; 4]);
    };
    if src.starts_with('@') {
        return Err(format!(
            "image '{src}' is not a texture, and only a texture takes a crop"
        ));
    }
    let JsonVal::Arr(arr) = c else {
        return Err(String::from(
            "an image's crop is four numbers: left, top, width, height",
        ));
    };
    if arr.len() != 4 {
        return Err(String::from(
            "an image's crop is four numbers: left, top, width, height",
        ));
    }
    let mut f = [0.0f32; 4];
    for n in 0..4 {
        let JsonVal::Num(v) = arr[n] else {
            return Err(String::from(
                "an image's crop is four numbers: left, top, width, height",
            ));
        };
        let fv = v as f32;
        if !fv.is_finite() {
            return Err(String::from(
                "an image's crop is four numbers: left, top, width, height",
            ));
        }
        f[n] = fv;
    }
    if f[0] < 0.0
        || f[1] < 0.0
        || f[2] <= 0.0
        || f[3] <= 0.0
        || f[0] + f[2] > 1.0
        || f[1] + f[3] > 1.0
    {
        return Err(String::from(
            "an image's crop lies inside its texture: fractions from 0 to 1, with a width and a height above 0",
        ));
    }
    Ok(f)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_opt(e: &JsonVal, name: &str, lo: f32) -> Result<Option<f32>, String> {
    if e.get_prop(name).is_some() {
        Ok(Some(j_clamped(e, name, 0.0, lo, MAX_LEN)?))
    } else {
        Ok(None)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_runs(
    e: &JsonVal,
    name: &str,
    italic: bool,
    st: &PanelStyleData,
    weight: i32,
    style: i32,
) -> Result<Vec<RunData>, String> {
    let s = j_str(e, name, "")?;
    let mut runs = parse_markup(s, &st.sizes).map_err(|why| format!("{name}: {why}"))?;
    for r in &mut runs {
        if italic || (weight > 0 && r.weight == 0) || (style > 0 && r.style == 0) {
            r.italic = italic || r.italic;
            if r.weight == 0 {
                r.weight = weight;
            }
            if r.style == 0 {
                r.style = style;
            }
        }
    }
    Ok(runs)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_block_style(e: &JsonVal) -> Result<i32, String> {
    match j_str(e, "style", "")? {
        "" => Ok(0),
        "normal" => Ok(FONT_STYLE_NORMAL),
        "italic" => Ok(FONT_STYLE_ITALIC),
        x => Err(format!("style '{x}' is normal or italic")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_block_weight(e: &JsonVal) -> Result<i32, String> {
    let w = j_num(e, "weight", 0.0)?;
    if w == 0.0 {
        return Ok(0);
    }
    let wi = w as i32;
    if wi >= MIN_WEIGHT && wi <= MAX_WEIGHT && (wi as f32) == w {
        Ok(snap_weight(wi))
    } else {
        Err(String::from("weight is a whole number from 100 to 900"))
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_block(
    e: &JsonVal,
    depth: usize,
    count: &mut usize,
    st: &PanelStyleData,
) -> Result<BlockData, String> {
    let JsonVal::Obj(_) = e else {
        return Err(String::from("a block is a JSON object"));
    };
    let ty = j_str(e, "type", "text")?;
    let kind = match ty {
        "status" => BLOCK_STATUS,
        "divider" => BLOCK_DIVIDER,
        "icons" => BLOCK_ICONS,
        "section" => BLOCK_SECTION,
        "footer" => BLOCK_FOOTER,
        _ => BLOCK_TEXT,
    };
    let size = snap_size(&st.sizes, j_num(e, "size", 1.0)?);
    let mut color = j_col(e, "color", PaintVal::default())?;
    if j_bool(e, "dim", false)? {
        let base = if color.is_set() { color } else { st.dim_color };
        color = base.with_alpha(st.dim_alpha);
    }
    let block_italic = j_bool(e, "italic", false)?;
    let block_weight = parse_block_weight(e)?;
    let block_style = parse_block_style(e)?;
    let mut runs = parse_runs(e, "text", block_italic, st, block_weight, block_style)?;
    let icon = String::from(j_str(e, "icon", "")?);
    if icon.encode_utf16().count() > MAX_ICON_NAME {
        return Err(String::from("an icon name is too long"));
    }
    if !name_ok_str(&icon) {
        return Err(format!(
            "icon '{icon}' is over {MAX_RESREF} characters, the longest resref"
        ));
    }
    let frame = j_bool(e, "frame", false)?;
    let pulse = j_bool(e, "pulse", ty == "loading")?;
    let tint = j_col(e, "tint", PaintVal::default())?;
    let frame_fill = j_col(e, "framefill", PaintVal::default())?;
    let frame_line = j_col(e, "frameline", PaintVal::default())?;
    let align = match j_str(e, "align", "left")? {
        "left" => 0,
        "right" => 1,
        "center" => 2,
        a => return Err(format!("align '{a}' is left, center or right")),
    };
    let after = j_opt(e, "after", -MAX_LEN)?;
    let pad = j_opt(e, "pad", 0.0)?;
    let margin = j_opt(e, "margin", 0.0)?;
    let thick = j_opt(e, "thick", 0.0)?;
    let spacing = j_opt(e, "spacing", 0.0)?;
    let inset = j_opt(e, "inset", 0.0)?;

    let mut right = Vec::new();
    let mut icons = Vec::new();
    let mut icon_px = 0.0f32;
    let mut kids = Vec::new();

    match kind {
        BLOCK_ICONS => {
            let Some(JsonVal::Arr(ics)) = e.get_prop("icons") else {
                return Err(format!("icons is an array of at most {MAX_ICONS} names"));
            };
            if ics.len() > MAX_ICONS {
                return Err(format!("icons is an array of at most {MAX_ICONS} names"));
            }
            for item in ics {
                let JsonVal::Str(s) = item else {
                    return Err(String::from("an icon name is a string"));
                };
                if s.encode_utf16().count() > MAX_ICON_NAME {
                    return Err(String::from("an icon name is too long"));
                }
                if !name_ok_str(s) {
                    return Err(format!(
                        "icon '{s}' is over {MAX_RESREF} characters, the longest resref"
                    ));
                }
                icons.push(s.clone());
            }
            icon_px = j_clamped(e, "px", st.icons_px, MIN_ICON_PX, MAX_ICON_PX)?;
        }
        BLOCK_SECTION => {
            if depth >= MAX_DEPTH {
                return Err(format!("sections nest at most {MAX_DEPTH} deep"));
            }
            kids = parse_blocks(e, "blocks", depth + 1, count, st)?;
        }
        BLOCK_FOOTER => {
            right = parse_runs(e, "right", false, st, 0, 0)?;
            runs = parse_runs(e, "left", false, st, 0, 0)?;
        }
        BLOCK_STATUS => {
            icon_px = j_clamped(e, "px", st.status_px, MIN_ICON_PX, MAX_ICON_PX)?;
        }
        _ => {}
    }

    Ok(BlockData {
        kind,
        runs,
        right,
        icon,
        frame,
        pulse,
        color,
        tint,
        frame_fill,
        frame_line,
        size,
        align,
        after,
        pad,
        margin,
        thick,
        spacing,
        inset,
        icons,
        icon_px,
        kids,
    })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_blocks(
    parent: &JsonVal,
    name: &str,
    depth: usize,
    count: &mut usize,
    st: &PanelStyleData,
) -> Result<Vec<BlockData>, String> {
    let Some(arr_v) = parent.get_prop(name) else {
        return Ok(Vec::new());
    };
    let JsonVal::Arr(arr) = arr_v else {
        return Err(format!("{name} is an array"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        *count += 1;
        if *count > MAX_BLOCKS {
            return Err(format!("more than {MAX_BLOCKS} blocks"));
        }
        out.push(parse_block(item, depth, count, st)?);
    }
    Ok(out)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_panel(e: &JsonVal, global: &PanelStyleData) -> Result<PanelDeclData, String> {
    let JsonVal::Obj(_) = e else {
        return Err(String::from("a card is a JSON object"));
    };
    let mut st = global.clone();
    read_style_obj(e, &mut st)?;
    let tab = String::from(j_str(e, "tab", "")?);
    let item = String::from(j_str(e, "item", "")?);
    let mut count = 0usize;
    let blocks = parse_blocks(e, "blocks", 0, &mut count, &st)?;
    let mut images = Vec::new();
    if let Some(imgs_v) = e.get_prop("images") {
        let JsonVal::Arr(arr) = imgs_v else {
            return Err(format!("images is an array of at most {MAX_IMAGES}"));
        };
        if arr.len() > MAX_IMAGES {
            return Err(format!("images is an array of at most {MAX_IMAGES}"));
        }
        for i in arr {
            let JsonVal::Obj(_) = i else {
                return Err(String::from("an image is a JSON object"));
            };
            let src = j_str(i, "src", "")?;
            let src_len = src.encode_utf16().count();
            if src_len == 0 || src_len > MAX_ICON_NAME {
                return Err(String::from("an image needs a src"));
            }
            if !name_ok_str(src) {
                return Err(format!(
                    "image '{src}' is over {MAX_RESREF} characters, the longest resref"
                ));
            }
            let at = match j_str(i, "at", "tr")? {
                "tl" => ANCHOR_TOP_LEFT,
                "bl" => ANCHOR_BOTTOM_LEFT,
                "br" => ANCHOR_BOTTOM_RIGHT,
                "tr" => ANCHOR_TOP_RIGHT,
                "t" => ANCHOR_TOP,
                "b" => ANCHOR_BOTTOM,
                "l" => ANCHOR_LEFT,
                "r" => ANCHOR_RIGHT,
                "c" => ANCHOR_CENTER,
                a => {
                    return Err(format!(
                        "image anchor '{a}' is tl, tr, bl, br, t, b, l, r or c"
                    ));
                }
            };
            images.push(PanelImageData {
                src: String::from(src),
                w: j_clamped(i, "w", st.image_size, 1.0, MAX_IMAGE_PX)?,
                h: j_clamped(i, "h", st.image_size, 1.0, MAX_IMAGE_PX)?,
                dx: j_clamped(i, "dx", 0.0, -MAX_IMAGE_PX, MAX_IMAGE_PX)?,
                dy: j_clamped(i, "dy", 0.0, -MAX_IMAGE_PX, MAX_IMAGE_PX)?,
                alpha: j_clamped(i, "alpha", 1.0, 0.0, 1.0)?,
                at,
                crop: parse_crop(i, src)?,
            });
        }
    }
    Ok(PanelDeclData {
        st,
        tab,
        item,
        blocks,
        images,
    })
}

/// Exact Rust port of `PanelParser.TryParseStyle`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_style_json(json: &str) -> Result<PanelStyleData, String> {
    let root = parse_json(json, 8)?;
    let JsonVal::Obj(_) = root else {
        return Err(String::from("the style is a JSON object"));
    };
    let mut st = PanelStyleData::default();
    read_style_obj(&root, &mut st)?;
    Ok(st)
}

/// Exact Rust port of `PanelParser.TryParse`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_cards_json(json: &str, base: &PanelStyleData) -> Result<Vec<PanelDeclData>, String> {
    let root = parse_json(json, 24)?;
    let mut list = Vec::new();
    let is_arr = matches!(root, JsonVal::Arr(_));
    match root {
        JsonVal::Arr(arr) => {
            for e in arr {
                list.push(parse_panel(&e, base)?);
            }
        }
        other => {
            list.push(parse_panel(&other, base)?);
        }
    }
    if list.len() > MAX_PANELS || (list.is_empty() && !is_arr) {
        return Err(format!("{} cards (1-{MAX_PANELS} allowed)", list.len()));
    }
    Ok(list)
}

/// `cards_fetch`: an ordinary card line.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FETCH_NO: u8 = 0;
/// `cards_fetch`: one card that stands in until the server is asked for the element's own.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FETCH_YES: u8 = 1;
/// `cards_fetch`: a `fetch` that is not 0 or 1, or one inside an array of cards.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FETCH_BAD: u8 = 2;

/// Does this card line declare a stand-in to fetch for (`{"fetch":1, ...}`, a single card object)?
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cards_fetch(json: &str) -> u8 {
    if !json.contains("\"fetch\"") {
        return FETCH_NO;
    }
    let Ok(root) = parse_json(json, 24) else {
        return FETCH_NO;
    };
    if let JsonVal::Arr(cards) = &root {
        let any = cards.iter().any(|c| c.get_prop("fetch").is_some());
        return if any { FETCH_BAD } else { FETCH_NO };
    }
    match root.get_prop("fetch") {
        None => FETCH_NO,
        Some(JsonVal::Bool(b)) => u8::from(*b),
        Some(JsonVal::Num(n)) if *n == 0.0 => FETCH_NO,
        Some(JsonVal::Num(n)) if *n == 1.0 => FETCH_YES,
        Some(_) => FETCH_BAD,
    }
}

// ---------------------------------------------------------------------------
// Little-endian binary wire encoders/decoders for FFI bridge
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_bits().to_le_bytes());
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_paint(out: &mut Vec<u8>, p: PaintVal) {
    put_u32(out, p.v);
    put_u16(out, p.role);
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn encode_runs(runs: &[RunData], out: &mut Vec<u8>) {
    put_u32(out, runs.len() as u32);
    for r in runs {
        put_str(out, &r.text);
        put_str(out, &r.icon);
        put_paint(out, r.rgba);
        put_f32(out, r.size);
        let flags = u8::from(r.italic) | (u8::from(r.brk) << 1);
        put_u8(out, flags);
        put_i32(out, r.weight);
        put_i32(out, r.style);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn encode_style(st: &PanelStyleData, out: &mut Vec<u8>) {
    put_u32(out, st.sizes.len() as u32);
    for &s in &st.sizes {
        put_f32(out, s);
    }
    let floats: [f32; 40] = [
        st.width, st.min_width, st.max_width, st.pad, st.gap, st.text_gap, st.status_gap,
        st.icon_gap, st.frame_inset, st.divider_margin, st.divider_thick, st.section_pad,
        st.footer_pad, st.footer_split, st.status_px, st.icons_px, st.image_size, st.leading,
        st.slant, st.tab_x, st.tab_pad, st.tab_extra, st.tab_drop, st.border_w, st.frame_w,
        st.border2_w, st.border2_inset, st.shadow_dx, st.shadow_dy, st.glow_spread, st.glow_alpha,
        st.corner_len, st.corner_w, st.pulse_min, st.pulse_period_ms, st.glow_falloff,
        st.glow_step, st.diag_mix, st.offset, st.card_gap,
    ];
    for f in floats {
        put_f32(out, f);
    }
    put_f32(out, st.dx);
    put_f32(out, st.dy);
    put_f32(out, st.delay);
    put_f32(out, st.fade_in);
    put_f32(out, st.fade_out);

    let paints: [PaintVal; 14] = [
        st.text, st.bg_from, st.border, st.frame_line, st.tab_bg, st.divider, st.footer_band,
        st.frame_fill, st.tab_text, st.shadow, st.border2, st.glow, st.corners, st.dim_color,
    ];
    for p in paints {
        put_paint(out, p);
    }
    match st.bg_to {
        Some(p) => {
            put_u8(out, 1);
            put_paint(out, p);
        }
        None => put_u8(out, 0),
    }
    put_u8(out, st.dim_alpha);
    put_u8(out, st.dir);
    put_u8(out, st.look);
    put_u8(out, st.pulse_wave);
    put_u8(out, st.side);
    put_u8(out, st.align);
    put_u8(out, u8::from(st.flip));
    put_str(out, &st.sides);
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn decode_style(buf: &[u8]) -> Option<PanelStyleData> {
    let mut p = 0usize;
    let take = |p: &mut usize, n: usize| -> Option<&[u8]> {
        if *p + n > buf.len() {
            return None;
        }
        let s = &buf[*p..*p + n];
        *p += n;
        Some(s)
    };
    let get_u8 = |p: &mut usize| -> Option<u8> { take(p, 1).map(|b| b[0]) };
    let get_u16 = |p: &mut usize| -> Option<u16> {
        take(p, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let get_u32 = |p: &mut usize| -> Option<u32> {
        take(p, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let get_f32 = |p: &mut usize| -> Option<f32> { get_u32(p).map(f32::from_bits) };
    let get_paint = |p: &mut usize| -> Option<PaintVal> {
        let v = get_u32(p)?;
        let role = get_u16(p)?;
        Some(PaintVal { v, role, _pad: 0 })
    };

    let n_sizes = get_u32(&mut p)? as usize;
    if n_sizes == 0 || n_sizes > MAX_SIZES {
        return None;
    }
    let mut sizes = Vec::with_capacity(n_sizes);
    for _ in 0..n_sizes {
        sizes.push(get_f32(&mut p)?);
    }
    let mut fl = [0.0f32; 40];
    for f in &mut fl {
        *f = get_f32(&mut p)?;
    }
    let dx = get_f32(&mut p)?;
    let dy = get_f32(&mut p)?;
    let delay = get_f32(&mut p)?;
    let fade_in = get_f32(&mut p)?;
    let fade_out = get_f32(&mut p)?;
    let mut pa = [PaintVal::default(); 14];
    for x in &mut pa {
        *x = get_paint(&mut p)?;
    }
    let bg_to = if get_u8(&mut p)? != 0 {
        Some(get_paint(&mut p)?)
    } else {
        None
    };
    let dim_alpha = get_u8(&mut p)?;
    let dir = get_u8(&mut p)?;
    let look = get_u8(&mut p)?;
    let pulse_wave = get_u8(&mut p)?;
    let side = get_u8(&mut p)?;
    let align = get_u8(&mut p)?;
    let flip = get_u8(&mut p)? != 0;
    let sides_len = get_u32(&mut p)? as usize;
    let sides_bytes = take(&mut p, sides_len)?;
    let sides = String::from(core::str::from_utf8(sides_bytes).ok()?);

    Some(PanelStyleData {
        width: fl[0],
        min_width: fl[1],
        max_width: fl[2],
        sizes,
        pad: fl[3],
        gap: fl[4],
        text_gap: fl[5],
        status_gap: fl[6],
        icon_gap: fl[7],
        frame_inset: fl[8],
        divider_margin: fl[9],
        divider_thick: fl[10],
        section_pad: fl[11],
        footer_pad: fl[12],
        footer_split: fl[13],
        status_px: fl[14],
        icons_px: fl[15],
        image_size: fl[16],
        leading: fl[17],
        slant: fl[18],
        tab_x: fl[19],
        tab_pad: fl[20],
        tab_extra: fl[21],
        tab_drop: fl[22],
        border_w: fl[23],
        frame_w: fl[24],
        border2_w: fl[25],
        border2_inset: fl[26],
        shadow_dx: fl[27],
        shadow_dy: fl[28],
        glow_spread: fl[29],
        glow_alpha: fl[30],
        corner_len: fl[31],
        corner_w: fl[32],
        pulse_min: fl[33],
        pulse_period_ms: fl[34],
        glow_falloff: fl[35],
        glow_step: fl[36],
        diag_mix: fl[37],
        offset: fl[38],
        card_gap: fl[39],
        dx,
        dy,
        delay,
        fade_in,
        fade_out,
        text: pa[0],
        bg_from: pa[1],
        border: pa[2],
        frame_line: pa[3],
        tab_bg: pa[4],
        divider: pa[5],
        footer_band: pa[6],
        frame_fill: pa[7],
        tab_text: pa[8],
        shadow: pa[9],
        border2: pa[10],
        glow: pa[11],
        corners: pa[12],
        dim_color: pa[13],
        bg_to,
        dim_alpha,
        dir,
        look,
        pulse_wave,
        side,
        align,
        flip,
        sides,
    })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn encode_blocks(blocks: &[BlockData], out: &mut Vec<u8>) {
    put_u32(out, blocks.len() as u32);
    for b in blocks {
        put_u8(out, b.kind);
        encode_runs(&b.runs, out);
        encode_runs(&b.right, out);
        put_str(out, &b.icon);
        put_u8(out, u8::from(b.frame) | (u8::from(b.pulse) << 1));
        put_paint(out, b.color);
        put_paint(out, b.tint);
        put_paint(out, b.frame_fill);
        put_paint(out, b.frame_line);
        put_f32(out, b.size);
        put_i32(out, b.align);
        let opts = [b.after, b.pad, b.margin, b.thick, b.spacing, b.inset];
        let mut mask = 0u8;
        for (i, o) in opts.iter().enumerate() {
            if o.is_some() {
                mask |= 1u8 << i;
            }
        }
        put_u8(out, mask);
        for o in opts.into_iter().flatten() {
            put_f32(out, o);
        }
        put_u32(out, b.icons.len() as u32);
        for ic in &b.icons {
            put_str(out, ic);
        }
        put_f32(out, b.icon_px);
        encode_blocks(&b.kids, out);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn encode_cards(cards: &[PanelDeclData], out: &mut Vec<u8>) {
    put_u32(out, cards.len() as u32);
    for c in cards {
        encode_style(&c.st, out);
        put_str(out, &c.tab);
        put_str(out, &c.item);
        encode_blocks(&c.blocks, out);
        put_u32(out, c.images.len() as u32);
        for img in &c.images {
            put_str(out, &img.src);
            put_f32(out, img.w);
            put_f32(out, img.h);
            put_f32(out, img.dx);
            put_f32(out, img.dy);
            put_f32(out, img.alpha);
            put_u8(out, img.at);
            for f in img.crop {
                put_f32(out, f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_style_and_layout_math() {
        let a_sin0 = pulse_alpha(0, 0.35, 1200.0, PULSE_SINE);
        assert!((a_sin0 - 0.675).abs() < 1e-4);
        let a_sin_peak = pulse_alpha(300, 0.35, 1200.0, PULSE_SINE);
        assert!((a_sin_peak - 1.0).abs() < 1e-4);
        let a_tri = pulse_alpha(300, 0.2, 1000.0, PULSE_TRIANGLE);
        assert!((a_tri - (0.2 + 0.8 * 0.9)).abs() < 1e-4);
        assert_eq!(pulse_alpha(100, 0.2, 1000.0, PULSE_SQUARE), 1.0);
        assert_eq!(pulse_alpha(600, 0.2, 1000.0, PULSE_SQUARE), 0.2);

        assert!(wants_native(CARD_LOOK_NATIVE, false));
        assert!(!wants_native(CARD_LOOK_FLAT, true));
        assert!(wants_native(CARD_LOOK_AUTO, true));
        assert!(!wants_native(CARD_LOOK_AUTO, false));

        assert_eq!(snap_size(&[0.7, 1.0, 1.3], 1.1), 1.0);
        assert_eq!(snap_size(&[0.7, 1.0, 1.3], 1.2), 1.3);

        assert_eq!(mix_rgba(0x0000_0000, 0xFFFF_FFFF, 0.5), 0x7F7F_7F7F);
        assert_eq!(anchor_pos(300.0, 100.0, 40.0, 20.0, ANCHOR_TOP_RIGHT), (260.0, 0.0));
        assert_eq!(anchor_pos(300.0, 100.0, 40.0, 20.0, ANCHOR_CENTER), (130.0, 40.0));
        assert_eq!(glow_steps(8.0, 1.0, 1.0), 8);
        assert_eq!(glow_ring_alpha(255, 1, 8, 1.0, 0.5), 127);
        let (rn, rects) = frame_edge_rects(0.0, 0.0, 100.0, 50.0, 2.0, 1.0, b"trbl");
        assert_eq!(rn, 4);
        assert_eq!(rects[0], [0.0, 0.0, 100.0, 2.0]);
        assert_eq!(rects[2], [0.0, 2.0, 2.0, 48.0]);
        assert_eq!(expand_subject("Got {item.name} x{item.stack}", "Sword", "3"), "Got Sword x3");
    }

    #[test]
    fn fetch_marks_a_single_card_object() {
        assert_eq!(cards_fetch(r#"{"fetch":1,"blocks":[{"text":"..."}]}"#), FETCH_YES);
        assert_eq!(cards_fetch(r#"{"fetch":true}"#), FETCH_YES);
        assert_eq!(cards_fetch(r#"{"fetch":0}"#), FETCH_NO);
        assert_eq!(cards_fetch(r#"{"blocks":[{"text":"\"fetch\""}]}"#), FETCH_NO);
        assert_eq!(cards_fetch(r#"[{"fetch":1}]"#), FETCH_BAD);
        assert_eq!(cards_fetch(r#"{"fetch":"yes"}"#), FETCH_BAD);
        assert_eq!(cards_fetch(r#"{"fetch":2}"#), FETCH_BAD);
    }

    #[test]
    fn markup_tags_escapes_and_limits() {
        let def = PanelStyleData::default();
        let runs = parse_markup("Hi <c=#112233><b ><c=@accent/80><b>bold</b><n>up</n></c><<br><br>x<icon=iit_belt>", &def.sizes).unwrap();
        assert!(runs.iter().any(|r| r.text == "bold" && r.weight == 700 && r.rgba == PaintVal::of_role(7, 0x80)));
        assert!(runs.iter().any(|r| r.text == "up" && r.style == FONT_STYLE_NORMAL));
        assert!(runs.iter().any(|r| r.brk));
        assert!(runs.iter().any(|r| r.icon == "iit_belt"));
        assert!(runs.iter().any(|r| r.text.contains("<b >")));

        // Too long text
        let long_s = "a".repeat(MAX_TEXT + 1);
        assert_eq!(parse_markup(&long_s, &def.sizes).unwrap_err(), "text over 400 characters");
        // Overlong resref icon
        assert!(parse_markup("<icon=this_resref_is_way_too_long>", &def.sizes).is_err());
        // @item: icon allowed past 16 chars
        assert!(parse_markup("<icon=@item:00000001?extra_suffix>", &def.sizes).is_ok());
    }

    #[test]
    fn markup_weights_snap_to_hundreds() {
        let def = PanelStyleData::default();
        let runs = parse_markup("<w=351>a</w><w=349>b</w><w=900>c</w><w=100>d</w><w=150>e</w><w=850>f", &def.sizes).unwrap();
        let w = |t: &str| runs.iter().find(|r| r.text == t).unwrap().weight;
        assert_eq!((w("a"), w("b"), w("c"), w("d"), w("e"), w("f")), (400, 300, 900, 100, 200, 900));
        let distinct: std::collections::BTreeSet<i32> = (100..=900).map(snap_weight).collect();
        assert_eq!(distinct.len(), 9);
        assert_eq!(snap_weight(i32::MAX), MAX_WEIGHT);
        assert_eq!(snap_weight(i32::MIN), MIN_WEIGHT);
    }

    #[test]
    fn parser_style_cards_and_wire_roundtrip() {
        let st = parse_style_json(r##"{"width":320,"look":"native","bg":{"from":"#112233","to":"@accent/80","dir":"d"},"sizes":[2,1,0.5],"dimalpha":0.5}"##).unwrap();
        assert_eq!(st.width, 320.0);
        assert_eq!(st.look, CARD_LOOK_NATIVE);
        assert_eq!(st.dir, BG_DIR_DIAGONAL);
        assert_eq!(st.sizes, vec![0.5, 1.0, 2.0]);
        assert_eq!(st.bg_from, PaintVal::literal(0x1122_33FF));
        assert_eq!(st.bg_to, Some(PaintVal::of_role(7, 0x80)));
        assert_eq!(st.dim_alpha, 128);

        let mut wire = Vec::new();
        encode_style(&st, &mut wire);
        let decoded = decode_style(&wire).unwrap();
        assert_eq!(decoded, st);

        // Empty array = valid (no card)
        let empty = parse_cards_json("[]", &st).unwrap();
        assert!(empty.is_empty());

        // Single card with blocks and cropped image
        let card_json = r##"{
            "tab": "Sword",
            "blocks": [
                {"type": "status", "icon": "iit_swd", "text": "<b>+1</b>", "frame": true},
                {"type": "footer", "left": "Left", "right": "Right"},
                {"type": "section", "blocks": [{"type": "text", "dim": true, "text": "Dim"}]}
            ],
            "images": [{"src": "gui_crest", "at": "br", "crop": [0.1, 0.2, 0.5, 0.5]}]
        }"##;
        let cards = parse_cards_json(card_json, &st).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].tab, "Sword");
        assert_eq!(cards[0].blocks.len(), 3);
        assert_eq!(cards[0].blocks[0].kind, BLOCK_STATUS);
        assert_eq!(cards[0].blocks[1].kind, BLOCK_FOOTER);
        assert_eq!(cards[0].blocks[2].kids[0].color, st.dim_color.with_alpha(st.dim_alpha));
        assert_eq!(cards[0].images[0].at, ANCHOR_BOTTOM_RIGHT);
        assert_eq!(cards[0].images[0].crop, [0.1, 0.2, 0.5, 0.5]);

        // Bad crop on @item: refused
        assert!(parse_cards_json(r#"{"images":[{"src":"@item:1","crop":[0,0,1,1]}]}"#, &st).is_err());
        // Over-nested sections refused
        assert!(parse_cards_json(r#"{"blocks":[{"type":"section","blocks":[{"type":"section","blocks":[{"type":"section","blocks":[]}]}]}]}"#, &st).is_err());
    }
}
