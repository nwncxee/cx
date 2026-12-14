//! Verus-verified overhead nameplate & chat-bubble styling: server `nameplatestyle`
//! JSON parser, palette/look/knob resolver, `ui.motion` duration scaling, and chrome
//! geometry planners (split borders around speech tails, corner brackets, tail border legs).

extern crate alloc;

use alloc::format;
use alloc::string::String;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::nui::cx_windows::{JsonKind, JsonNode, parse_json};
use crate::services::nameplate::{PAD_PX, PORTRAIT_GAP_PX};
use crate::services::panels::{
    BG_DIR_DIAGONAL, BG_DIR_HORIZONTAL, BG_DIR_VERTICAL, PaintVal, parse_paint,
};
use crate::ui::chrome::{
    ROLE_BORDER, ROLE_COL_BORDER, ROLE_COUNT, ROLE_HEADER_BG, ROLE_PANEL_BG, ROLE_TX,
    rgb_with_alpha, rgba_alpha, rgba_rgb, scale_alpha,
};

// ---------------------------------------------------------------------------
// Constants & enum discriminants
// ---------------------------------------------------------------------------

/// Maximum UTF-8 byte length accepted for a `nameplatestyle` JSON payload.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_NAMEPLATE_STYLE_BYTES: usize = 4096;

/// `nameplate.look` / `nameplatestyle.look` discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_NATIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_FLAT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_MINIMAL: u8 = 3;

/// `nameplate.padding` preset discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAD_COMPACT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAD_NORMAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAD_SPACIOUS: u8 = 2;

/// `ui.motion` tier bytes matching `UiMotion.ModeByte`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOTION_OFF: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOTION_CRISP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOTION_FULL: u8 = 2;

/// Border side bitmask flags (`t`, `r`, `b`, `l`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDES_TOP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDES_RIGHT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDES_BOTTOM: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDES_LEFT: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDES_ALL: u8 = 15; // SIDES_TOP | SIDES_RIGHT | SIDES_BOTTOM | SIDES_LEFT

/// Default geometry and alpha constants (design px).
pub const DEFAULT_BUBBLE_PAD_PX: f32 = 5.0;
pub const DEFAULT_BORDER_W: f32 = 1.0;
pub const DEFAULT_SHADOW_SPREAD: f32 = 4.0;
pub const DEFAULT_CORNER_LEN: f32 = 6.0;
pub const DEFAULT_CORNER_W: f32 = 1.0;
pub const DEFAULT_TAIL_H: f32 = 9.0;
pub const DEFAULT_TAIL_W: f32 = 12.0;
pub const DEFAULT_DIVIDER_THICK: f32 = 1.0;
pub const DEFAULT_OLDER_TEXT_ALPHA: f32 = 0.65;
pub const DEFAULT_DIAG_MIX: f32 = 0.5;
pub const DEFAULT_HEADER_ALPHA_FLAT: u8 = 0x70;
pub const DEFAULT_HEADER_ALPHA_NATIVE: u8 = 0x55;
pub const DEFAULT_DIVIDER_ALPHA_NATIVE: u8 = 0x99;
pub const DEFAULT_PORTRAIT_BORDER_ALPHA_MINIMAL: u8 = 0x99;

// ---------------------------------------------------------------------------
// C ABI structs
// ---------------------------------------------------------------------------

/// Parsed server `nameplatestyle` JSON policy. Zero-initialized means "use theme & knobs".
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NameplateStyleSpec {
    pub look: u8,
    pub has_look: u8,
    pub bg_dir: u8,
    pub has_bg_to: u8,
    pub bubble_bg_dir: u8,
    pub has_bubble_bg: u8,
    pub has_bubble_bg_to: u8,
    pub sides_mask: u8,
    pub has_sides: u8,
    pub has_border_w: u8,
    pub bevel: u8,
    pub has_bevel: u8,
    pub shadow: u8,
    pub has_shadow: u8,
    pub portrait_frame: u8,
    pub has_portrait_frame: u8,
    pub has_pad: u8,
    pub has_bubble_pad: u8,
    pub has_portrait_gap: u8,
    pub has_tail_h: u8,
    pub has_tail_w: u8,
    pub has_divider_thick: u8,
    pub has_older_text_alpha: u8,
    pub _pad0: u8,

    pub bg_from: PaintVal,
    pub bg_to: PaintVal,
    pub bubble_bg_from: PaintVal,
    pub bubble_bg_to: PaintVal,
    pub border: PaintVal,
    pub corners: PaintVal,
    pub portrait_border: PaintVal,
    pub header_bg: PaintVal,
    pub divider: PaintVal,
    pub text: PaintVal,

    pub diag_mix: f32,
    pub border_w: f32,
    pub shadow_spread: f32,
    pub corner_len: f32,
    pub corner_w: f32,
    pub pad: f32,
    pub bubble_pad: f32,
    pub portrait_gap: f32,
    pub tail_h: f32,
    pub tail_w: f32,
    pub divider_thick: f32,
    pub older_text_alpha: f32,
}

impl Default for NameplateStyleSpec {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl NameplateStyleSpec {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            look: LOOK_AUTO,
            has_look: 0,
            bg_dir: BG_DIR_VERTICAL,
            has_bg_to: 0,
            bubble_bg_dir: BG_DIR_VERTICAL,
            has_bubble_bg: 0,
            has_bubble_bg_to: 0,
            sides_mask: SIDES_ALL,
            has_sides: 0,
            has_border_w: 0,
            bevel: 1,
            has_bevel: 0,
            shadow: 1,
            has_shadow: 0,
            portrait_frame: 1,
            has_portrait_frame: 0,
            has_pad: 0,
            has_bubble_pad: 0,
            has_portrait_gap: 0,
            has_tail_h: 0,
            has_tail_w: 0,
            has_divider_thick: 0,
            has_older_text_alpha: 0,
            _pad0: 0,
            bg_from: PaintVal { v: 0, role: 0, _pad: 0 },
            bg_to: PaintVal { v: 0, role: 0, _pad: 0 },
            bubble_bg_from: PaintVal { v: 0, role: 0, _pad: 0 },
            bubble_bg_to: PaintVal { v: 0, role: 0, _pad: 0 },
            border: PaintVal { v: 0, role: 0, _pad: 0 },
            corners: PaintVal { v: 0, role: 0, _pad: 0 },
            portrait_border: PaintVal { v: 0, role: 0, _pad: 0 },
            header_bg: PaintVal { v: 0, role: 0, _pad: 0 },
            divider: PaintVal { v: 0, role: 0, _pad: 0 },
            text: PaintVal { v: 0, role: 0, _pad: 0 },
            diag_mix: DEFAULT_DIAG_MIX,
            border_w: DEFAULT_BORDER_W,
            shadow_spread: DEFAULT_SHADOW_SPREAD,
            corner_len: DEFAULT_CORNER_LEN,
            corner_w: DEFAULT_CORNER_W,
            pad: PAD_PX,
            bubble_pad: DEFAULT_BUBBLE_PAD_PX,
            portrait_gap: PORTRAIT_GAP_PX,
            tail_h: DEFAULT_TAIL_H,
            tail_w: DEFAULT_TAIL_W,
            divider_thick: DEFAULT_DIVIDER_THICK,
            older_text_alpha: DEFAULT_OLDER_TEXT_ALPHA,
        }
    }
}

/// Snapshot of player/server-held `nameplate.*` styling knobs passed into `resolve_nameplate_style`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NameplateKnobStyle {
    pub knob_look: u8,
    pub padding_preset: u8,
    pub shadow: u8,
    pub portrait_frame: u8,
    pub bg_opacity: f32,
}

impl Default for NameplateKnobStyle {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            knob_look: LOOK_AUTO,
            padding_preset: PAD_NORMAL,
            shadow: 1,
            portrait_frame: 1,
            bg_opacity: 0.80,
        }
    }
}

/// Per-frame concrete style resolved against the active theme palette, `ui.look`, knobs, and `nameplatestyle`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ResolvedNameplateStyle {
    pub effective_look: u8,
    pub plate_bg_dir: u8,
    pub plate_bg_grad: u8,
    pub bubble_bg_dir: u8,
    pub bubble_bg_grad: u8,
    pub sides_mask: u8,
    pub bevel: u8,
    pub shadow: u8,
    pub portrait_frame: u8,
    pub _pad0: [u8; 3],

    pub plate_bg_from: u32,
    pub plate_bg_to: u32,
    pub bubble_bg_from: u32,
    pub bubble_bg_to: u32,
    pub border_rgba: u32,
    pub corners_rgba: u32,
    pub portrait_border_rgba: u32,
    pub header_bg_rgba: u32,
    pub divider_rgba: u32,
    pub text_rgb: u32,

    pub diag_mix: f32,
    pub border_w: f32,
    pub shadow_spread: f32,
    pub corner_len: f32,
    pub corner_w: f32,
    pub pad: f32,
    pub bubble_pad: f32,
    pub portrait_gap: f32,
    pub tail_h: f32,
    pub tail_w: f32,
    pub divider_thick: f32,
    pub older_text_alpha: f32,
    pub bg_opacity: f32,
}

// ---------------------------------------------------------------------------
// Verus-verified discrete logic
// ---------------------------------------------------------------------------

/// Resolve the concrete drawing look (`LOOK_NATIVE`, `LOOK_FLAT`, or `LOOK_MINIMAL`).
///
/// Precedence: server `nameplatestyle.look` (if set and not `auto`) ->
/// `nameplate.look` knob (if not `auto`) -> active UI theme (`player_native`).
/// If the requested look is `LOOK_NATIVE` but `skin_armed` is false, falls back to `LOOK_FLAT`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == LOOK_NATIVE || r == LOOK_FLAT || r == LOOK_MINIMAL,
        r == LOOK_NATIVE ==> skin_armed,
        (!skin_armed) ==> (r != LOOK_NATIVE),
        (has_server_look && server_look == LOOK_MINIMAL) ==> r == LOOK_MINIMAL,
        (has_server_look && server_look == LOOK_FLAT) ==> r == LOOK_FLAT,
        (has_server_look && server_look == LOOK_NATIVE && skin_armed) ==> r == LOOK_NATIVE,
        (has_server_look && server_look == LOOK_NATIVE && !skin_armed) ==> r == LOOK_FLAT,
))]
pub const fn resolve_effective_look(
    server_look: u8,
    has_server_look: bool,
    knob_look: u8,
    player_native: bool,
    skin_armed: bool,
) -> u8 {
    let wanted = if has_server_look && server_look != LOOK_AUTO {
        server_look
    } else if knob_look != LOOK_AUTO {
        knob_look
    } else if player_native {
        LOOK_NATIVE
    } else {
        LOOK_FLAT
    };
    if wanted == LOOK_NATIVE {
        if skin_armed { LOOK_NATIVE } else { LOOK_FLAT }
    } else if wanted == LOOK_MINIMAL {
        LOOK_MINIMAL
    } else {
        LOOK_FLAT
    }
}

/// Resolve a `PaintVal` against a 28-slot RGBA palette (`0xRRGGBBAA`).
///
/// Role-backed paints (`role in 1..=ROLE_COUNT`) take the palette role's RGB and multiply its
/// alpha by `paint.v & 0xFF`. Literal paints return `paint.v` unchanged.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (paint.role == 0u16) ==> r == paint.v,
        (paint.role > (ROLE_COUNT as u16)) ==> r == 0u32,
))]
pub const fn resolve_paint_rgba(paint: PaintVal, palette: &[u32; ROLE_COUNT]) -> u32 {
    if paint.role == 0 {
        paint.v
    } else if (paint.role as usize) <= ROLE_COUNT {
        let base = palette[(paint.role as usize) - 1];
        let a = scale_alpha((paint.v & 0xFF) as u8, rgba_alpha(base));
        rgb_with_alpha(rgba_rgb(base), a)
    } else {
        0
    }
}

/// Parse a `sides` string (`""` or subset of `'t'`, `'r'`, `'b'`, `'l'`) into a 4-bit mask.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (r.unwrap() <= SIDES_ALL),
        sides.len() == 0 ==> r == Some(0u8),
))]
pub fn parse_sides_mask(sides: &[u8]) -> Option<u8> {
    let n = sides.len();
    let mut has_t = false;
    let mut has_r = false;
    let mut has_b = false;
    let mut has_l = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == sides.len(),
                i == 0 ==> (!has_t && !has_r && !has_b && !has_l),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = sides[i];
        if b == b't' {
            has_t = true;
        } else if b == b'r' {
            has_r = true;
        } else if b == b'b' {
            has_b = true;
        } else if b == b'l' {
            has_l = true;
        } else {
            return None;
        }
        i += 1;
    }
    let mask = (if has_t { SIDES_TOP } else { 0 })
        + (if has_r { SIDES_RIGHT } else { 0 })
        + (if has_b { SIDES_BOTTOM } else { 0 })
        + (if has_l { SIDES_LEFT } else { 0 });
    Some(mask)
}

/// Design-px `(plate_pad, bubble_pad)` pair for a `nameplate.padding` preset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        3u8 <= r.0 && r.0 <= 6u8,
        4u8 <= r.1 && r.1 <= 7u8,
        preset == PAD_COMPACT ==> (r.0 == 3u8 && r.1 == 4u8),
        preset == PAD_SPACIOUS ==> (r.0 == 6u8 && r.1 == 7u8),
        (preset != PAD_COMPACT && preset != PAD_SPACIOUS) ==> (r.0 == 4u8 && r.1 == 5u8),
))]
pub const fn padding_preset_values(preset: u8) -> (u8, u8) {
    if preset == PAD_COMPACT {
        (3, 4)
    } else if preset == PAD_SPACIOUS {
        (6, 7)
    } else {
        (4, 5)
    }
}

/// Scale `nameplate.anim` duration (ms) by the active `ui.motion` tier (`0 = Off`, `1 = Crisp`, `2 = Full`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        anim_ms <= 0 ==> r == 0,
        motion_mode == MOTION_OFF ==> r == 0,
        (anim_ms > 0 && motion_mode == MOTION_FULL) ==> r == anim_ms,
        (anim_ms > 0 && motion_mode != MOTION_OFF && motion_mode != MOTION_FULL) ==> r == anim_ms / 2,
        anim_ms >= 0 ==> r <= anim_ms,
))]
pub const fn effective_anim_ms_i32(anim_ms: i32, motion_mode: u8) -> i32 {
    if anim_ms <= 0 || motion_mode == MOTION_OFF {
        0
    } else if motion_mode == MOTION_FULL {
        anim_ms
    } else {
        anim_ms / 2
    }
}

// ---------------------------------------------------------------------------
// JSON parser for `nameplatestyle`
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_num(node: &JsonNode, src: &str, name: &str) -> Result<Option<f32>, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(None);
    };
    if !matches!(v.kind, JsonKind::Num) {
        return Err(format!("{name} is a number"));
    }
    let f = v
        .raw(src)
        .parse::<f64>()
        .map_err(|_| format!("{name} is a number"))? as f32;
    if !f.is_finite() {
        return Err(format!("{name} is a number"));
    }
    Ok(Some(f))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_bool(node: &JsonNode, name: &str) -> Result<Option<bool>, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(None);
    };
    match v.kind {
        JsonKind::Bool(b) => Ok(Some(b)),
        _ => Err(format!("{name} is true or false")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn j_str<'a>(node: &'a JsonNode, name: &str) -> Result<Option<&'a str>, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(None);
    };
    match &v.kind {
        JsonKind::Str(s) => Ok(Some(s.as_str())),
        _ => Err(format!("{name} is a string")),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_paint_node(v: &JsonNode, name: &str) -> Result<PaintVal, String> {
    if let JsonKind::Str(s) = &v.kind
        && let Some(p) = parse_paint(s.as_bytes())
    {
        return Ok(p);
    }
    Err(format!(
        "{name} is a colour like #RRGGBB, #RRGGBBAA or @role"
    ))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_bg_node(
    v: &JsonNode,
    name: &str,
    from: &mut PaintVal,
    to: &mut PaintVal,
    has_to: &mut u8,
    dir: &mut u8,
) -> Result<(), String> {
    match &v.kind {
        JsonKind::Str(_) => {
            *from = parse_paint_node(v, name)?;
            *to = PaintVal::default();
            *has_to = 0;
            *dir = BG_DIR_VERTICAL;
            Ok(())
        }
        JsonKind::Obj(_) => {
            let Some(fnode) = v.get_prop("from") else {
                return Err(format!("{name}.from is required for a gradient object"));
            };
            *from = parse_paint_node(fnode, "from")?;
            if let Some(tnode) = v.get_prop("to") {
                *to = parse_paint_node(tnode, "to")?;
                *has_to = 1;
            } else {
                *to = PaintVal::default();
                *has_to = 0;
            }
            *dir = match j_str(v, "dir")? {
                None | Some("v") => BG_DIR_VERTICAL,
                Some("h") => BG_DIR_HORIZONTAL,
                Some("d") => BG_DIR_DIAGONAL,
                Some(x) => return Err(format!("dir '{x}' is v, h or d")),
            };
            Ok(())
        }
        _ => Err(format!("{name} is a colour or {{from, to, dir}}")),
    }
}

/// Parse a server `nameplatestyle` JSON object into a `NameplateStyleSpec`.
/// Unknown keys are silently ignored; invalid types, unknown `@role` tokens, or malformed JSON fail with a reason.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_nameplate_style_json(src: &str) -> Result<NameplateStyleSpec, String> {
    if src.len() > MAX_NAMEPLATE_STYLE_BYTES {
        return Err(format!("over {MAX_NAMEPLATE_STYLE_BYTES} bytes"));
    }
    let root = parse_json(src).map_err(|()| String::from("not valid JSON"))?;
    if !matches!(root.kind, JsonKind::Obj(_)) {
        return Err(String::from("nameplatestyle is a JSON object"));
    }

    let mut spec = NameplateStyleSpec::new();

    if let Some(look) = j_str(&root, "look")? {
        spec.look = match look {
            "auto" => LOOK_AUTO,
            "native" => LOOK_NATIVE,
            "flat" => LOOK_FLAT,
            "minimal" => LOOK_MINIMAL,
            x => return Err(format!("look '{x}' is auto, native, flat or minimal")),
        };
        spec.has_look = 1;
    }

    if let Some(bg) = root.get_prop("bg") {
        parse_bg_node(
            bg,
            "bg",
            &mut spec.bg_from,
            &mut spec.bg_to,
            &mut spec.has_bg_to,
            &mut spec.bg_dir,
        )?;
    }

    if let Some(bbg) = root.get_prop("bubblebg") {
        parse_bg_node(
            bbg,
            "bubblebg",
            &mut spec.bubble_bg_from,
            &mut spec.bubble_bg_to,
            &mut spec.has_bubble_bg_to,
            &mut spec.bubble_bg_dir,
        )?;
        spec.has_bubble_bg = 1;
    }

    if let Some(dm) = j_num(&root, src, "diagmix")? {
        spec.diag_mix = dm.clamp(0.0, 1.0);
    }

    if let Some(v) = root.get_prop("border") {
        spec.border = parse_paint_node(v, "border")?;
    }
    if let Some(bw) = j_num(&root, src, "borderw")? {
        spec.border_w = bw.clamp(0.0, 8.0);
        spec.has_border_w = 1;
    }
    if let Some(sides) = j_str(&root, "sides")? {
        let Some(mask) = parse_sides_mask(sides.as_bytes()) else {
            return Err(String::from("sides uses only t, r, b and l"));
        };
        spec.sides_mask = mask;
        spec.has_sides = 1;
    }

    if let Some(b) = j_bool(&root, "bevel")? {
        spec.bevel = u8::from(b);
        spec.has_bevel = 1;
    }
    if let Some(b) = j_bool(&root, "shadow")? {
        spec.shadow = u8::from(b);
        spec.has_shadow = 1;
    }
    if let Some(ss) = j_num(&root, src, "shadowspread")? {
        spec.shadow_spread = ss.clamp(0.0, 16.0);
    }

    if let Some(v) = root.get_prop("corners") {
        spec.corners = parse_paint_node(v, "corners")?;
    }
    if let Some(cl) = j_num(&root, src, "cornerlen")? {
        spec.corner_len = cl.clamp(0.0, 24.0);
    }
    if let Some(cw) = j_num(&root, src, "cornerw")? {
        spec.corner_w = cw.clamp(0.0, 4.0);
    }

    if let Some(p) = j_num(&root, src, "pad")? {
        spec.pad = p.clamp(0.0, 24.0);
        spec.has_pad = 1;
    }
    if let Some(bp) = j_num(&root, src, "bubblepad")? {
        spec.bubble_pad = bp.clamp(0.0, 24.0);
        spec.has_bubble_pad = 1;
    }
    if let Some(pg) = j_num(&root, src, "portraitgap")? {
        spec.portrait_gap = pg.clamp(0.0, 24.0);
        spec.has_portrait_gap = 1;
    }
    if let Some(th) = j_num(&root, src, "tailh")? {
        spec.tail_h = th.clamp(0.0, 20.0);
        spec.has_tail_h = 1;
    }
    if let Some(tw) = j_num(&root, src, "tailw")? {
        spec.tail_w = tw.clamp(0.0, 32.0);
        spec.has_tail_w = 1;
    }

    if let Some(pf) = j_bool(&root, "portraitframe")? {
        spec.portrait_frame = u8::from(pf);
        spec.has_portrait_frame = 1;
    }
    if let Some(v) = root.get_prop("portraitborder") {
        spec.portrait_border = parse_paint_node(v, "portraitborder")?;
    }

    if let Some(v) = root.get_prop("headerbg") {
        spec.header_bg = parse_paint_node(v, "headerbg")?;
    }
    if let Some(v) = root.get_prop("divider") {
        spec.divider = parse_paint_node(v, "divider")?;
    }
    if let Some(dt) = j_num(&root, src, "dividerthick")? {
        spec.divider_thick = dt.clamp(0.0, 4.0);
        spec.has_divider_thick = 1;
    }

    if let Some(v) = root.get_prop("text") {
        spec.text = parse_paint_node(v, "text")?;
    }
    if let Some(oa) = j_num(&root, src, "oldertextalpha")? {
        spec.older_text_alpha = oa.clamp(0.1, 1.0);
        spec.has_older_text_alpha = 1;
    }

    Ok(spec)
}

// ---------------------------------------------------------------------------
// Per-frame style resolution
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn opacity_u8(bg_opacity: f32) -> u8 {
    let clamped = if bg_opacity.is_finite() {
        bg_opacity.clamp(0.0, 1.0)
    } else {
        0.80
    };
    ((clamped * 255.0) + 0.5) as u8
}

/// Resolve `spec` + player/server `knobs` + live `palette` into concrete draw values (zero allocations).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn resolve_nameplate_style(
    spec: &NameplateStyleSpec,
    knobs: &NameplateKnobStyle,
    palette: &[u32; ROLE_COUNT],
    player_native: bool,
    skin_armed: bool,
) -> ResolvedNameplateStyle {
    let effective_look = resolve_effective_look(
        spec.look,
        spec.has_look != 0,
        knobs.knob_look,
        player_native,
        skin_armed,
    );
    let bg_opacity = if knobs.bg_opacity.is_finite() {
        knobs.bg_opacity.clamp(0.0, 1.0)
    } else {
        0.80
    };
    let op_a = opacity_u8(bg_opacity);

    let panel_bg = palette[ROLE_PANEL_BG];
    let default_fill = rgb_with_alpha(
        rgba_rgb(panel_bg),
        scale_alpha(rgba_alpha(panel_bg), op_a),
    );

    let (plate_bg_from, plate_bg_to, plate_bg_dir, plate_bg_grad) = if spec.bg_from.is_set() {
        let from = resolve_paint_rgba(spec.bg_from, palette);
        if spec.has_bg_to != 0 && spec.bg_to.is_set() {
            (from, resolve_paint_rgba(spec.bg_to, palette), spec.bg_dir, 1)
        } else {
            (from, from, BG_DIR_VERTICAL, 0)
        }
    } else {
        (default_fill, default_fill, BG_DIR_VERTICAL, 0)
    };

    let (bubble_bg_from, bubble_bg_to, bubble_bg_dir, bubble_bg_grad) = if spec.has_bubble_bg != 0
        && spec.bubble_bg_from.is_set()
    {
        let from = resolve_paint_rgba(spec.bubble_bg_from, palette);
        if spec.has_bubble_bg_to != 0 && spec.bubble_bg_to.is_set() {
            (
                from,
                resolve_paint_rgba(spec.bubble_bg_to, palette),
                spec.bubble_bg_dir,
                1,
            )
        } else {
            (from, from, BG_DIR_VERTICAL, 0)
        }
    } else {
        (plate_bg_from, plate_bg_to, plate_bg_dir, plate_bg_grad)
    };

    let border_explicit = spec.border.is_set();
    let border_rgba = if border_explicit {
        resolve_paint_rgba(spec.border, palette)
    } else if effective_look == LOOK_MINIMAL {
        0
    } else {
        palette[ROLE_BORDER]
    };

    let border_w = if spec.has_border_w != 0 {
        spec.border_w
    } else if effective_look == LOOK_MINIMAL && !border_explicit {
        0.0
    } else {
        DEFAULT_BORDER_W
    };

    let sides_mask = if spec.has_sides != 0 {
        spec.sides_mask
    } else if effective_look == LOOK_MINIMAL && !border_explicit {
        0
    } else {
        SIDES_ALL
    };

    let bevel = if spec.has_bevel != 0 {
        spec.bevel
    } else if effective_look == LOOK_FLAT {
        1
    } else {
        0
    };

    let shadow = if spec.has_shadow != 0 {
        spec.shadow
    } else if effective_look == LOOK_MINIMAL {
        0
    } else {
        u8::from(knobs.shadow != 0)
    };

    let corners_rgba = if spec.corners.is_set() {
        resolve_paint_rgba(spec.corners, palette)
    } else {
        0
    };

    let (preset_pad, preset_bubble_pad) = padding_preset_values(knobs.padding_preset);
    let pad = if spec.has_pad != 0 {
        spec.pad
    } else {
        preset_pad as f32
    };
    let bubble_pad = if spec.has_bubble_pad != 0 {
        spec.bubble_pad
    } else {
        preset_bubble_pad as f32
    };
    let portrait_gap = if spec.has_portrait_gap != 0 {
        spec.portrait_gap
    } else {
        PORTRAIT_GAP_PX
    };
    let tail_h = if spec.has_tail_h != 0 {
        spec.tail_h
    } else {
        DEFAULT_TAIL_H
    };
    let tail_w = if spec.has_tail_w != 0 {
        spec.tail_w
    } else {
        DEFAULT_TAIL_W
    };

    let portrait_frame = if spec.has_portrait_frame != 0 {
        spec.portrait_frame
    } else {
        u8::from(knobs.portrait_frame != 0)
    };
    let portrait_border_rgba = if spec.portrait_border.is_set() {
        resolve_paint_rgba(spec.portrait_border, palette)
    } else if border_explicit {
        border_rgba
    } else if effective_look == LOOK_MINIMAL {
        let base = palette[ROLE_BORDER];
        rgb_with_alpha(
            rgba_rgb(base),
            scale_alpha(DEFAULT_PORTRAIT_BORDER_ALPHA_MINIMAL, rgba_alpha(base)),
        )
    } else {
        palette[ROLE_BORDER]
    };

    let header_bg_rgba = if spec.header_bg.is_set() {
        resolve_paint_rgba(spec.header_bg, palette)
    } else if effective_look == LOOK_MINIMAL {
        0
    } else {
        let base = palette[ROLE_HEADER_BG];
        let tint_a = if effective_look == LOOK_NATIVE {
            DEFAULT_HEADER_ALPHA_NATIVE
        } else {
            DEFAULT_HEADER_ALPHA_FLAT
        };
        rgb_with_alpha(rgba_rgb(base), scale_alpha(tint_a, rgba_alpha(base)))
    };

    let divider_explicit = spec.divider.is_set();
    let divider_rgba = if divider_explicit {
        resolve_paint_rgba(spec.divider, palette)
    } else if effective_look == LOOK_NATIVE {
        let base = palette[ROLE_BORDER];
        rgb_with_alpha(
            rgba_rgb(base),
            scale_alpha(DEFAULT_DIVIDER_ALPHA_NATIVE, rgba_alpha(base)),
        )
    } else {
        palette[ROLE_COL_BORDER]
    };
    let divider_thick = if spec.has_divider_thick != 0 {
        spec.divider_thick
    } else if effective_look == LOOK_MINIMAL && !divider_explicit {
        0.0
    } else {
        DEFAULT_DIVIDER_THICK
    };

    let text_rgb = if spec.text.is_set() {
        rgba_rgb(resolve_paint_rgba(spec.text, palette))
    } else {
        rgba_rgb(palette[ROLE_TX])
    };

    let older_text_alpha = if spec.has_older_text_alpha != 0 {
        spec.older_text_alpha
    } else {
        DEFAULT_OLDER_TEXT_ALPHA
    };

    ResolvedNameplateStyle {
        effective_look,
        plate_bg_dir,
        plate_bg_grad,
        bubble_bg_dir,
        bubble_bg_grad,
        sides_mask,
        bevel,
        shadow,
        portrait_frame,
        _pad0: [0; 3],
        plate_bg_from,
        plate_bg_to,
        bubble_bg_from,
        bubble_bg_to,
        border_rgba,
        corners_rgba,
        portrait_border_rgba,
        header_bg_rgba,
        divider_rgba,
        text_rgb,
        diag_mix: spec.diag_mix,
        border_w,
        shadow_spread: spec.shadow_spread,
        corner_len: spec.corner_len,
        corner_w: spec.corner_w,
        pad,
        bubble_pad,
        portrait_gap,
        tail_h,
        tail_w,
        divider_thick,
        older_text_alpha,
        bg_opacity,
    }
}

// ---------------------------------------------------------------------------
// Chrome geometry planners
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sqrt_f32(x: f32) -> f32 {
    if !(x > 0.0) || !x.is_finite() {
        return 0.0;
    }
    let xd = x as f64;
    let bits = xd.to_bits();
    let mut y = f64::from_bits(((bits >> 1) + (1023u64 << 51)) & 0x7FFF_FFFF_FFFF_FFFF);
    for _ in 0..5 {
        y = 0.5 * (y + xd / y);
    }
    y as f32
}

/// Emit up to 5 border edge rectangles `[x0, y0, x1, y1]` for a box `(x0, y0, x1, y1)`.
///
/// When `has_tail` is true and `SIDES_BOTTOM` is enabled, the bottom edge splits into up to two
/// segments `[x0..base_l]` and `[base_r..x1]` so the speech tail throat stays seamlessly open.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn border_rects_with_tail(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    border_w: f32,
    scale: f32,
    sides_mask: u8,
    has_tail: bool,
    base_l: f32,
    base_r: f32,
    out: &mut [[f32; 4]; 5],
) -> usize {
    if border_w <= 0.0 || sides_mask == 0 || x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let mut t = border_w * scale;
    if t < 1.0 {
        t = 1.0;
    }
    let max_t = 0.5 * (x1 - x0).min(y1 - y0);
    if t > max_t {
        t = max_t;
    }
    if t <= 0.0 {
        return 0;
    }

    let mut n = 0usize;
    if (sides_mask & SIDES_TOP) != 0 {
        out[n] = [x0, y0, x1, y0 + t];
        n += 1;
    }
    if (sides_mask & SIDES_BOTTOM) != 0 {
        let by0 = y1 - t;
        if has_tail && base_r > base_l {
            let gl = base_l.clamp(x0, x1);
            let gr = base_r.clamp(x0, x1);
            if gl > x0 {
                out[n] = [x0, by0, gl, y1];
                n += 1;
            }
            if gr < x1 {
                out[n] = [gr, by0, x1, y1];
                n += 1;
            }
        } else {
            out[n] = [x0, by0, x1, y1];
            n += 1;
        }
    }
    let top_inset = if (sides_mask & SIDES_TOP) != 0 { t } else { 0.0 };
    let bot_inset = if (sides_mask & SIDES_BOTTOM) != 0 { t } else { 0.0 };
    let vy0 = y0 + top_inset;
    let vy1 = y1 - bot_inset;
    if vy1 > vy0 {
        if (sides_mask & SIDES_LEFT) != 0 {
            out[n] = [x0, vy0, x0 + t, vy1];
            n += 1;
        }
        if (sides_mask & SIDES_RIGHT) != 0 {
            out[n] = [x1 - t, vy0, x1, vy1];
            n += 1;
        }
    }
    n
}

/// Emit 8 corner-bracket rectangles `[x0, y0, x1, y1]` (two arms per corner) for `(x0, y0, x1, y1)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn corner_rects(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    len: f32,
    thick: f32,
    scale: f32,
    out: &mut [[f32; 4]; 8],
) -> usize {
    if len <= 0.0 || thick <= 0.0 || x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let mut t = thick * scale;
    if t < 1.0 {
        t = 1.0;
    }
    let w = x1 - x0;
    let h = y1 - y0;
    let arm_x = (len * scale).min(w * 0.5);
    let arm_y = (len * scale).min(h * 0.5);
    if arm_x <= 0.0 || arm_y <= 0.0 {
        return 0;
    }
    let tx = t.min(arm_x);
    let ty = t.min(arm_y);

    // Top-left
    out[0] = [x0, y0, x0 + arm_x, y0 + ty];
    out[1] = [x0, y0 + ty, x0 + tx, y0 + arm_y];
    // Top-right
    out[2] = [x1 - arm_x, y0, x1, y0 + ty];
    out[3] = [x1 - tx, y0 + ty, x1, y0 + arm_y];
    // Bottom-left
    out[4] = [x0, y1 - ty, x0 + arm_x, y1];
    out[5] = [x0, y1 - arm_y, x0 + tx, y1 - ty];
    // Bottom-right
    out[6] = [x1 - arm_x, y1 - ty, x1, y1];
    out[7] = [x1 - tx, y1 - arm_y, x1, y1 - ty];
    8
}

/// Emit two 4-vertex quads `[x0, y0, x1, y1, x2, y2, x3, y3]` outlining the left and right angled
/// edges of a speech tail triangle `(base_l, bottom) -> (tip_x, bottom + tail_h) -> (base_r, bottom)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tail_border_quads(
    base_l: f32,
    base_r: f32,
    bottom: f32,
    tip_x: f32,
    tail_h: f32,
    thick: f32,
    out_quads: &mut [[f32; 8]; 2],
) -> usize {
    if !(base_r > base_l) || !(tail_h > 0.0) || !(thick > 0.0) {
        return 0;
    }
    let tip_y = bottom + tail_h;
    let mut n = 0usize;

    // Left leg: (base_l, bottom) -> (tip_x, tip_y), outward normal points left/down (-dy, +dx)
    let ldx = tip_x - base_l;
    let ldy = tail_h;
    let llen = sqrt_f32(ldx * ldx + ldy * ldy);
    if llen > 1e-4 {
        let nx = (-ldy / llen) * thick;
        let ny = (ldx / llen) * thick;
        out_quads[n] = [
            base_l,
            bottom,
            tip_x,
            tip_y,
            tip_x + nx,
            tip_y + ny,
            base_l + nx,
            bottom + ny,
        ];
        n += 1;
    }

    // Right leg: (base_r, bottom) -> (tip_x, tip_y), outward normal points right/down (+dy, -dx)
    let rdx = tip_x - base_r;
    let rdy = tail_h;
    let rlen = sqrt_f32(rdx * rdx + rdy * rdy);
    if rlen > 1e-4 {
        let nx = (rdy / rlen) * thick;
        let ny = (-rdx / rlen) * thick;
        out_quads[n] = [
            base_r,
            bottom,
            base_r + nx,
            bottom + ny,
            tip_x + nx,
            tip_y + ny,
            tip_x,
            tip_y,
        ];
        n += 1;
    }

    n
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::chrome::{NATIVE_RGB, ROLE_ACCENT, ROLE_HI, SLATE_RGB, rgb_opaque};

    fn test_palette(rgb: &[u32; ROLE_COUNT], panel_alpha: u8) -> [u32; ROLE_COUNT] {
        let mut p = [0u32; ROLE_COUNT];
        for i in 0..ROLE_COUNT {
            p[i] = if i == ROLE_PANEL_BG {
                rgb_with_alpha(rgb[i], panel_alpha)
            } else {
                rgb_opaque(rgb[i])
            };
        }
        p
    }

    #[test]
    fn effective_look_precedence_and_skin_fallback() {
        // Auto follows player theme, falling back from Native to Flat when skin is unarmed.
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_AUTO, true, true), LOOK_NATIVE);
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_AUTO, true, false), LOOK_FLAT);
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_AUTO, false, true), LOOK_FLAT);

        // Knob overrides player theme.
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_MINIMAL, true, true), LOOK_MINIMAL);
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_FLAT, true, true), LOOK_FLAT);
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_NATIVE, false, true), LOOK_NATIVE);
        assert_eq!(resolve_effective_look(LOOK_AUTO, false, LOOK_NATIVE, false, false), LOOK_FLAT);

        // Server non-auto overrides knob and player theme.
        assert_eq!(resolve_effective_look(LOOK_FLAT, true, LOOK_NATIVE, true, true), LOOK_FLAT);
        assert_eq!(resolve_effective_look(LOOK_MINIMAL, true, LOOK_FLAT, false, true), LOOK_MINIMAL);
        assert_eq!(resolve_effective_look(LOOK_NATIVE, true, LOOK_MINIMAL, false, true), LOOK_NATIVE);
        assert_eq!(resolve_effective_look(LOOK_NATIVE, true, LOOK_MINIMAL, false, false), LOOK_FLAT);

        // Server explicit "auto" defers to knob/theme.
        assert_eq!(resolve_effective_look(LOOK_AUTO, true, LOOK_MINIMAL, false, true), LOOK_MINIMAL);
    }

    #[test]
    fn parse_sides_mask_valid_and_invalid() {
        assert_eq!(parse_sides_mask(b""), Some(0));
        assert_eq!(parse_sides_mask(b"trbl"), Some(SIDES_ALL));
        assert_eq!(parse_sides_mask(b"tb"), Some(SIDES_TOP | SIDES_BOTTOM));
        assert_eq!(parse_sides_mask(b"ll"), Some(SIDES_LEFT));
        assert_eq!(parse_sides_mask(b"tx"), None);
    }

    #[test]
    fn motion_scaling() {
        assert_eq!(effective_anim_ms_i32(180, MOTION_FULL), 180);
        assert_eq!(effective_anim_ms_i32(180, MOTION_CRISP), 90);
        assert_eq!(effective_anim_ms_i32(180, MOTION_OFF), 0);
        assert_eq!(effective_anim_ms_i32(0, MOTION_FULL), 0);
        assert_eq!(effective_anim_ms_i32(-50, MOTION_FULL), 0);
    }

    #[test]
    fn padding_presets() {
        assert_eq!(padding_preset_values(PAD_COMPACT), (3, 4));
        assert_eq!(padding_preset_values(PAD_NORMAL), (4, 5));
        assert_eq!(padding_preset_values(PAD_SPACIOUS), (6, 7));
    }

    #[test]
    fn parse_full_style_and_resolve_with_roles() {
        let json = r##"{
            "look": "flat",
            "bg": {"from": "@panelbg/e0", "to": "@headerbg/c0", "dir": "d"},
            "bubblebg": "#112233cc",
            "diagmix": 0.75,
            "border": "@accent",
            "borderw": 2,
            "sides": "tbl",
            "bevel": false,
            "shadow": true,
            "shadowspread": 6,
            "corners": "@hi/aa",
            "cornerlen": 8,
            "cornerw": 2,
            "pad": 6,
            "bubblepad": 8,
            "portraitgap": 10,
            "tailh": 11,
            "tailw": 14,
            "portraitframe": false,
            "portraitborder": "#ff00ff",
            "headerbg": "@headerbg/80",
            "divider": "@accent/60",
            "dividerthick": 2,
            "text": "@hi",
            "oldertextalpha": 0.5,
            "unknown_future_key": [1, 2, 3]
        }"##;
        let spec = parse_nameplate_style_json(json).expect("valid style");
        assert_eq!(spec.look, LOOK_FLAT);
        assert_eq!(spec.has_look, 1);
        assert_eq!(spec.bg_dir, BG_DIR_DIAGONAL);
        assert_eq!(spec.has_bg_to, 1);
        assert_eq!(spec.has_bubble_bg, 1);
        assert_eq!(spec.sides_mask, SIDES_TOP | SIDES_BOTTOM | SIDES_LEFT);
        assert_eq!(spec.bevel, 0);
        assert_eq!(spec.portrait_frame, 0);

        let pal = test_palette(&SLATE_RGB, 0xEB);
        let knobs = NameplateKnobStyle::default();
        let res = resolve_nameplate_style(&spec, &knobs, &pal, true, true);
        assert_eq!(res.effective_look, LOOK_FLAT);
        assert_eq!(res.plate_bg_grad, 1);
        assert_eq!(res.plate_bg_dir, BG_DIR_DIAGONAL);
        assert_eq!(rgba_rgb(res.plate_bg_from), SLATE_RGB[ROLE_PANEL_BG]);
        assert_eq!(res.bubble_bg_from, 0x1122_33CC);
        assert_eq!(res.bubble_bg_grad, 0);
        assert_eq!(res.border_rgba, rgb_opaque(SLATE_RGB[ROLE_ACCENT]));
        assert_eq!(res.border_w, 2.0);
        assert_eq!(res.bevel, 0);
        assert_eq!(res.shadow, 1);
        assert_eq!(res.shadow_spread, 6.0);
        assert_eq!(rgba_rgb(res.corners_rgba), SLATE_RGB[ROLE_HI]);
        assert_eq!(rgba_alpha(res.corners_rgba), 0xAA);
        assert_eq!(res.pad, 6.0);
        assert_eq!(res.bubble_pad, 8.0);
        assert_eq!(res.portrait_gap, 10.0);
        assert_eq!(res.tail_h, 11.0);
        assert_eq!(res.tail_w, 14.0);
        assert_eq!(res.portrait_frame, 0);
        assert_eq!(res.portrait_border_rgba, 0xFF00_FFFF);
        assert_eq!(res.text_rgb, SLATE_RGB[ROLE_HI]);
        assert_eq!(res.older_text_alpha, 0.5);

        // Switching palette immediately re-resolves @role tokens.
        let native_pal = test_palette(&NATIVE_RGB, 0xFF);
        let res2 = resolve_nameplate_style(&spec, &knobs, &native_pal, true, true);
        assert_eq!(res2.border_rgba, rgb_opaque(NATIVE_RGB[ROLE_ACCENT]));
        assert_eq!(res2.text_rgb, NATIVE_RGB[ROLE_HI]);
    }

    #[test]
    fn parse_rejects_bad_inputs_and_clamps_ranges() {
        assert!(parse_nameplate_style_json("not json").is_err());
        assert!(parse_nameplate_style_json("[]").is_err());
        assert!(parse_nameplate_style_json(r#"{"look":"glass"}"#).is_err());
        assert!(parse_nameplate_style_json(r#"{"bg":"notacolour"}"#).is_err());
        assert!(parse_nameplate_style_json(r##"{"bg":{"to":"#ffffff"}}"##).is_err());
        assert!(parse_nameplate_style_json(r#"{"sides":"top"}"#).is_err());
        assert!(parse_nameplate_style_json(r#"{"bevel":"yes"}"#).is_err());
        assert!(parse_nameplate_style_json(r#"{"pad":"big"}"#).is_err());
        assert!(parse_nameplate_style_json(r#"{"border":"@notarole"}"#).is_err());

        let big = format!("{{\"pad\":{}}}", "1".repeat(MAX_NAMEPLATE_STYLE_BYTES + 10));
        assert!(parse_nameplate_style_json(&big).is_err());

        let clamped = parse_nameplate_style_json(
            r#"{"borderw":99,"shadowspread":-5,"pad":100,"tailh":-2,"oldertextalpha":0.01}"#,
        )
        .expect("clamps numbers");
        assert_eq!(clamped.border_w, 8.0);
        assert_eq!(clamped.shadow_spread, 0.0);
        assert_eq!(clamped.pad, 24.0);
        assert_eq!(clamped.tail_h, 0.0);
        assert_eq!(clamped.older_text_alpha, 0.1);
    }

    #[test]
    fn minimal_look_defaults_strip_border_bevel_shadow() {
        let spec = NameplateStyleSpec::new();
        let knobs = NameplateKnobStyle {
            knob_look: LOOK_MINIMAL,
            ..Default::default()
        };
        let pal = test_palette(&SLATE_RGB, 0xEB);
        let res = resolve_nameplate_style(&spec, &knobs, &pal, false, true);
        assert_eq!(res.effective_look, LOOK_MINIMAL);
        assert_eq!(res.border_rgba, 0);
        assert_eq!(res.border_w, 0.0);
        assert_eq!(res.sides_mask, 0);
        assert_eq!(res.bevel, 0);
        assert_eq!(res.shadow, 0);
        assert_eq!(res.header_bg_rgba, 0);
        assert_eq!(res.divider_thick, 0.0);
        assert_eq!(res.text_rgb, SLATE_RGB[ROLE_TX]);
    }

    #[test]
    fn border_rects_split_bottom_for_tail() {
        let mut out = [[0.0f32; 4]; 5];
        let n_plain = border_rects_with_tail(
            10.0, 20.0, 110.0, 60.0, 1.0, 1.0, SIDES_ALL, false, 0.0, 0.0, &mut out,
        );
        assert_eq!(n_plain, 4);

        let n_tail = border_rects_with_tail(
            10.0, 20.0, 110.0, 60.0, 1.0, 1.0, SIDES_ALL, true, 54.0, 66.0, &mut out,
        );
        assert_eq!(n_tail, 5);
        // Bottom segments leave [54..66] open.
        assert_eq!(out[1], [10.0, 59.0, 54.0, 60.0]);
        assert_eq!(out[2], [66.0, 59.0, 110.0, 60.0]);
    }

    #[test]
    fn corner_and_tail_border_geometry() {
        let mut corners = [[0.0f32; 4]; 8];
        assert_eq!(corner_rects(0.0, 0.0, 100.0, 40.0, 6.0, 1.0, 1.0, &mut corners), 8);
        assert_eq!(corners[0], [0.0, 0.0, 6.0, 1.0]);
        assert_eq!(corners[1], [0.0, 1.0, 1.0, 6.0]);

        let mut quads = [[0.0f32; 8]; 2];
        assert_eq!(tail_border_quads(50.0, 62.0, 40.0, 56.0, 9.0, 1.0, &mut quads), 2);
        // Left leg starts at (50, 40) and goes to (56, 49) with outward normal x < 0.
        assert_eq!(quads[0][0], 50.0);
        assert_eq!(quads[0][1], 40.0);
        assert!(quads[0][6] < 50.0);
        // Right leg starts at (62, 40) with outward normal x > 62.
        assert_eq!(quads[1][0], 62.0);
        assert!(quads[1][2] > 62.0);
    }
}
