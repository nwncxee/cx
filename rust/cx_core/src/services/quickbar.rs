//! Verus-verified quickbar layout geometry, stock HUD alignment math,
//! button slot gating, and drop routing
//! (`managed/Services/Quickbar/QuickbarLayout.cs`, `QuickbarService.cs`, `QuickbarNative.cs`, `QuickbarService.Cx.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Buttons per set, total sets (plain, Shift, Ctrl), and total quickbar buttons.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETS: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUTTONS: i32 = 36;

/// Stock quickbar model width and base height in GUI units.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICKBAR_MODEL_W: i32 = 800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICKBAR_BASE_H: i32 = 36;

/// Stock quickbar alignment values (`QbarAlign`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_LEFT: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_CENTER: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_RIGHT: i32 = 2;

/// Cast-spell item property constants (`QuickbarNative`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_PROPERTY: i32 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_SUB_RADIAL: u8 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PROP_CAST_SPELL: u16 = 15;

/// `CGuiQuickButton` type byte for command-line text macros (`OBJECTTYPE_COMMAND_LINE`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_COMMAND_LINE: u8 = 0x12;

/// Design px constants (`QuickbarLayout`).
pub const CELL_PX: f32 = 36.0;
pub const GAP_PX: f32 = 2.0;
pub const STRIP_GAP_PX: f32 = 8.0;
pub const PAD_PX: f32 = 3.0;
pub const GRIP_PX: f32 = 10.0;
pub const BASE_SCALE: f32 = 1.25;

/// C-ABI layout state mirror for `QuickbarLayout`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct QuickbarLayoutState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub s: f32,
    pub grip: f32,
    pub gap_x: f32,
    pub gap_y: f32,
    pub cell_w: f32,
    pub strips: i32,
    pub side_by_side: u8,
    pub vertical: u8,
    pub _pad: [u8; 2],
}

impl Default for QuickbarLayoutState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            s: BASE_SCALE,
            grip: GRIP_PX,
            gap_x: GAP_PX,
            gap_y: GAP_PX,
            cell_w: CELL_PX,
            strips: 1,
            side_by_side: 0,
            vertical: 0,
            _pad: [0; 2],
        }
    }
}

/// Set displayed by strip `k` while modifier set `held` is pressed (`0` = plain, `1` = Shift, `2` = Ctrl).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= strips <= SETS,
        0 <= k < strips,
        0 <= held < SETS,
    ensures
        0 <= r < SETS,
        (strips == 1) ==> r == held,
        (strips == 3 && side_by_side) ==> r == k,
        (strips == 3 && !side_by_side) ==> r == 2 - k,
))]
pub const fn set_of_strip(k: i32, strips: i32, side_by_side: bool, held: i32) -> i32 {
    let set = if side_by_side { k } else { strips - 1 - k };
    if set == 0 && held >= strips { held } else { set }
}

/// Engine button index `set * 12 + col`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= set < SETS,
        0 <= col < SLOTS,
    ensures
        0 <= r < BUTTONS,
        r == set * SLOTS + col,
))]
pub const fn button_index(set: i32, col: i32) -> i32 {
    set * SLOTS + col
}

/// Engine button drawn in linear slot `slot_idx` (`0..strips*12`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= strips <= SETS,
        0 <= slot_idx < strips * SLOTS,
        0 <= held < SETS,
    ensures
        0 <= r < BUTTONS,
))]
pub const fn button_of(slot_idx: i32, strips: i32, side_by_side: bool, held: i32) -> i32 {
    let k = slot_idx / SLOTS;
    let col = slot_idx % SLOTS;
    button_index(set_of_strip(k, strips, side_by_side, held), col)
}

/// Set displayed by loose bar `bar` (`0` = Plain, `1` = Shift, `2` = Ctrl) while `bars` loose bars are visible
/// and modifier set `held` is pressed. Bar 0 takes any held set that has no visible bar of its own.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= bars <= SETS,
        0 <= bar < bars,
        0 <= held < SETS,
    ensures
        0 <= r < SETS,
        (bars == 1) ==> r == held,
        (bars == 3) ==> r == bar,
        (bar > 0) ==> r == bar,
        (bar == 0 && held >= bars) ==> r == held,
        (bar == 0 && held < bars) ==> r == 0,
))]
pub const fn loose_bar_set(bar: i32, bars: i32, held: i32) -> i32 {
    if bar == 0 && held >= bars { held } else { bar }
}

/// Move `target` to the top (last element) of a 3-bar draw/hit order permutation `(a, b, c)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= a < SETS && 0 <= b < SETS && 0 <= c < SETS,
        a != b && a != c && b != c,
        0 <= target < SETS,
    ensures
        r.2 == target,
        0 <= r.0 < SETS && 0 <= r.1 < SETS && 0 <= r.2 < SETS,
        r.0 != r.1 && r.0 != r.2 && r.1 != r.2,
        (target == c) ==> (r.0 == a && r.1 == b && r.2 == c),
        (target == b) ==> (r.0 == a && r.1 == c && r.2 == b),
        (target == a) ==> (r.0 == b && r.1 == c && r.2 == a),
))]
pub const fn loose_order_raise(a: i32, b: i32, c: i32, target: i32) -> (i32, i32, i32) {
    if target == a {
        (b, c, a)
    } else if target == b {
        (a, c, b)
    } else {
        (a, b, c)
    }
}

/// True for quickbar slot types that `QuickbarNative::Swap` can re-set safely through engine setters.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (slot_type == 0 || slot_type == 1 || slot_type == 2 || slot_type == 3 || slot_type == 4
            || slot_type == 6 || slot_type == 7 || slot_type == 8 || slot_type == 0x0a
            || slot_type == TYPE_COMMAND_LINE
            || (0x25 <= slot_type && slot_type <= 0x2c)) <==> r,
))]
pub const fn movable_slot_type(slot_type: u8) -> bool {
    matches!(
        slot_type,
        0 | 1 | 2 | 3 | 4 | 6 | 7 | 8 | 0x0a | TYPE_COMMAND_LINE | 0x25..=0x2c
    )
}

/// True for fixed-layout quickbar slot types that fit in `QbSlotEntry` snapshots (all movable types except
/// string-backed command-line macros).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (slot_type == 0 || slot_type == 1 || slot_type == 2 || slot_type == 3 || slot_type == 4
            || slot_type == 6 || slot_type == 7 || slot_type == 8 || slot_type == 0x0a
            || (0x25 <= slot_type && slot_type <= 0x2c)) <==> r,
))]
pub const fn snapshot_slot_type(slot_type: u8) -> bool {
    matches!(
        slot_type,
        0 | 1 | 2 | 3 | 4 | 6 | 7 | 8 | 0x0a | 0x25..=0x2c
    )
}

/// FNV-1a 64-bit signature hash over a command-line button's raw label and command bytes for tooltip cache invalidation.
/// Mixes both slice lengths so `(label, command)` boundaries cannot collide, and never returns `0` (reserved for non-command slots).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r != 0u64,
))]
pub fn command_sig_hash(label: &[u8], command: &[u8]) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let ln = label.len();
    let mut h = (FNV_OFFSET ^ (ln as u64)).wrapping_mul(FNV_PRIME);
    let mut i: usize = 0;
    while i < ln {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ln == label@.len(), 0 <= i <= ln]);
            verus_builtin::decreases(ln - i);
        });
        h = (h ^ (label[i] as u64)).wrapping_mul(FNV_PRIME);
        i += 1;
    }
    let cn = command.len();
    h = (h ^ (cn as u64)).wrapping_mul(FNV_PRIME);
    let mut j: usize = 0;
    while j < cn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([cn == command@.len(), 0 <= j <= cn]);
            verus_builtin::decreases(cn - j);
        });
        h = (h ^ (command[j] as u64)).wrapping_mul(FNV_PRIME);
        j += 1;
    }
    if h == 0 { 1 } else { h }
}

/// Base item types for which vanilla `SetButtonItem` suppresses the spell background icon (including spell scrolls at 75).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (base_item == 49 || base_item == 54 || base_item == 75 || base_item == 104),
))]
pub const fn suppresses_spell_background(base_item: i32) -> bool {
    base_item == 49 || base_item == 54 || base_item == 75 || base_item == 104
}

/// Pure gate for pressing a quickbar button matching `CClientExoAppInternal::HandleInputEvent`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (has_button && !options_open && (!has_creature || ai_active)),
))]
pub const fn can_press(
    has_button: bool,
    options_open: bool,
    has_creature: bool,
    ai_active: bool,
) -> bool {
    has_button && !options_open && (!has_creature || ai_active)
}

/// Pure occlusion & routing decision for dropping onto the CX or native quickbar.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (modal_up || other_cx_over) ==> r == -1,
        (!modal_up && !other_cx_over && cx_showing) ==> r == cx_slot,
        (!modal_up && !other_cx_over && !cx_showing && nui_covers) ==> r == -1,
        (!modal_up && !other_cx_over && !cx_showing && !nui_covers) ==> r == native_slot,
))]
pub const fn resolve_drop_slot(
    modal_up: bool,
    other_cx_over: bool,
    cx_showing: bool,
    cx_slot: i32,
    nui_covers: bool,
    native_slot: i32,
) -> i32 {
    if modal_up || other_cx_over {
        return -1;
    }
    if cx_showing {
        cx_slot
    } else if nui_covers {
        -1
    } else {
        native_slot
    }
}

/// Convert a byte offset `button - (panel + buttons_off)` into a quickbar button index `0..36`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (stride <= 0 || diff < 0) ==> r == -1,
        r >= 0 ==> (r < BUTTONS && stride > 0 && diff == (r as i64) * (stride as i64)),
))]
pub fn button_index_from_offset(diff: i64, stride: i32) -> i32 {
    if stride <= 0 || diff < 0 {
        return -1;
    }
    let d = diff as u64;
    let s = stride as u64;
    if d % s != 0 {
        return -1;
    }
    let idx = d / s;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((idx as int) * (s as int) == (d as int)) by (nonlinear_arith)
            requires s > 0, (d as int) % (s as int) == 0, idx == d / s;
    }
    if idx >= BUTTONS as u64 {
        -1
    } else {
        idx as i32
    }
}

/// Unpack `(prop_index, sub_radial)` from an item quickbutton's `param`.
/// Returns `(-1, NO_SUB_RADIAL)` when no property is assigned (`(param as u32 % 256) == 255`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((param as u32) % 256) == (NO_PROPERTY as u32) ==> (r.0 == -1 && r.1 == NO_SUB_RADIAL),
        ((param as u32) % 256) != (NO_PROPERTY as u32) ==> (0 <= r.0 < NO_PROPERTY),
))]
pub const fn unpack_cast_spell_param(param: i32) -> (i32, u8) {
    let raw = param as u32;
    let prop_index = (raw % 256) as i32;
    if prop_index == NO_PROPERTY {
        (-1, NO_SUB_RADIAL)
    } else {
        let sub_radial = ((raw / 65_536) % 256) as u8;
        (prop_index, sub_radial)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

/// IEEE 754 round-half-to-even (`MathF.Round` default) in `no_std`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn round_to_even_i32(x: f32) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let neg = x < 0.0;
    let ax = if neg { -x } else { x };
    let base = ax as i64;
    let frac = ax - (base as f32);
    let rounded = if frac > 0.5 {
        base + 1
    } else if frac < 0.5 {
        base
    } else if (base & 1) != 0 {
        base + 1
    } else {
        base
    };
    let signed = if neg { -rounded } else { rounded };
    signed as i32
}

/// Effective GUI scale matching `QuickbarService.EffectiveScale`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn effective_scale(gui_scale: f32) -> f32 {
    if abs_f32(gui_scale - 1.0) < 0.09 || gui_scale <= 0.0 {
        1.0
    } else {
        gui_scale
    }
}

/// Stock quickbar GUI-space X position matching `QuickbarService.AlignedGuiX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn aligned_gui_x(vp_w: i32, gui_scale: f32, enabled: bool, align: i32) -> i32 {
    if !enabled || align == ALIGN_CENTER {
        return (vp_w - QUICKBAR_MODEL_W) / 2;
    }
    let s = effective_scale(gui_scale);
    let off = (vp_w as f32) * (1.0 - 1.0 / s) * 0.5;
    if align == ALIGN_LEFT {
        round_to_even_i32(off)
    } else {
        round_to_even_i32((vp_w as f32) - off - (QUICKBAR_MODEL_W as f32))
    }
}

/// Stock quickbar screen rect `(x, y, w, h)` matching `QuickbarService.ScreenRect`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn screen_rect(vp_w: i32, vp_h: i32, gui_scale: f32, enabled: bool, align: i32) -> (f32, f32, f32, f32) {
    let s = effective_scale(gui_scale);
    let off = (vp_w as f32) * (1.0 - 1.0 / s) * 0.5;
    let gx = aligned_gui_x(vp_w, gui_scale, enabled, align);
    let sw = (QUICKBAR_MODEL_W as f32) * s;
    let sh = (QUICKBAR_BASE_H as f32) * s;
    (((gx as f32) - off) * s, (vp_h as f32) - sh, sw, sh)
}

/// Vertical draw bands for paired quickbar item slots (`QuickbarService.DualSlotBands`).
///
/// Vanilla quickbar buttons are 2:1 wide (`0.67 x 0.33`) and always draw the offhand centered on top
/// of the mainhand, so an unrotated offhand (shields, daggers) spans 25–50% of the button width while
/// a rotated mainhand weapon protrudes on both sides. Capping an unrotated offhand (`!rot2`) to a
/// centered band of height `min(h, bw * 0.5)` preserves vanilla's 2:1 proportions at any slot aspect
/// ratio (shrinking to 50% height in 1:1 square slots and using full height in 2:1 vanilla-wide slots).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dual_slot_bands(y0: f32, y1: f32, bw: f32, rot1: bool, rot2: bool) -> (f32, f32, f32, f32) {
    let h = y1 - y0;
    if rot1 && rot2 {
        (y0, y0 + h * 0.65, y0 + h * 0.35, y1)
    } else if !rot2 {
        let band_h = h.min(bw * 0.5).max(0.0);
        let pad = (h - band_h) * 0.5;
        (y0, y1, y0 + pad, y1 - pad)
    } else {
        (y0, y1, y0, y1)
    }
}

impl QuickbarLayoutState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn effective_cell_w(&self) -> f32 {
        if self.cell_w > 0.0 { self.cell_w } else { CELL_PX }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn step_x(&self) -> f32 {
        self.effective_cell_w() + self.gap_x
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn step_y(&self) -> f32 {
        CELL_PX + self.gap_y
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn strip_w(&self) -> f32 {
        (SLOTS as f32) * self.effective_cell_w() + ((SLOTS - 1) as f32) * self.gap_x
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn strip_h(&self) -> f32 {
        (SLOTS as f32) * CELL_PX + ((SLOTS - 1) as f32) * self.gap_y
    }

    /// Recompute `w`, `h`, `s`, `grip`, `gap_x`, `gap_y`, `cell_w`, `strips`, `side_by_side`, `vertical` preserving `(x, y)`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    #[allow(clippy::too_many_arguments)]
    pub fn layout_oriented(
        &mut self,
        s: f32,
        strips: i32,
        side_by_side: bool,
        vertical: bool,
        grip: bool,
        gap_x: f32,
        gap_y: f32,
        cell_width: f32,
        max_w: f32,
        max_h: f32,
    ) {
        self.gap_x = gap_x.max(0.0);
        self.gap_y = gap_y.max(0.0);
        let mult = if cell_width.is_finite() { cell_width.clamp(1.0, 2.0) } else { 1.0 };
        self.cell_w = CELL_PX * mult;
        self.grip = if grip { GRIP_PX } else { 0.0 };
        self.vertical = u8::from(vertical);
        self.strips = strips.clamp(1, SETS);
        self.side_by_side = u8::from(side_by_side);
        let (dw, dh) = if vertical {
            let across = if side_by_side { 1 } else { self.strips };
            let down = if side_by_side { self.strips } else { 1 };
            (
                PAD_PX * 2.0
                    + (across as f32) * self.effective_cell_w()
                    + ((across - 1) as f32) * self.gap_x,
                PAD_PX * 2.0
                    + self.grip
                    + (down as f32) * self.strip_h()
                    + ((down - 1) as f32) * STRIP_GAP_PX,
            )
        } else {
            let across = if side_by_side { self.strips } else { 1 };
            let down = if side_by_side { 1 } else { self.strips };
            (
                PAD_PX * 2.0
                    + self.grip
                    + (across as f32) * self.strip_w()
                    + ((across - 1) as f32) * STRIP_GAP_PX,
                PAD_PX * 2.0 + (down as f32) * CELL_PX + ((down - 1) as f32) * self.gap_y,
            )
        };
        let mut raw_s = s * BASE_SCALE;
        if max_w > 0.0 && dw > 0.0 {
            raw_s = raw_s.min(max_w / dw);
        }
        if max_h > 0.0 && dh > 0.0 {
            raw_s = raw_s.min(max_h / dh);
        }
        self.s = raw_s.max(0.25);
        self.w = dw * self.s;
        self.h = dh * self.s;
    }

    /// Recompute horizontal layout state preserving `(x, y)`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    #[allow(clippy::too_many_arguments)]
    pub fn layout(
        &mut self,
        s: f32,
        strips: i32,
        side_by_side: bool,
        grip: bool,
        gap_x: f32,
        gap_y: f32,
        cell_width: f32,
        max_w: f32,
        max_h: f32,
    ) {
        self.layout_oriented(s, strips, side_by_side, false, grip, gap_x, gap_y, cell_width, max_w, max_h);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn grip_at(&self, px: f32, py: f32) -> bool {
        if self.grip <= 0.0 || !self.contains(px, py) {
            return false;
        }
        if self.vertical != 0 {
            py < self.y + (PAD_PX + self.grip) * self.s
        } else {
            px < self.x + (PAD_PX + self.grip) * self.s
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn slot_rect(&self, i: i32) -> (f32, f32, f32, f32) {
        let k = i / SLOTS;
        let col = i % SLOTS;
        let sbs = self.side_by_side != 0;
        let cw = self.effective_cell_w() * self.s;
        let ch = CELL_PX * self.s;
        if self.vertical != 0 {
            let lx = PAD_PX + if sbs { 0.0 } else { (k as f32) * self.step_x() };
            let ly = PAD_PX
                + self.grip
                + (col as f32) * self.step_y()
                + if sbs {
                    (k as f32) * (self.strip_h() + STRIP_GAP_PX)
                } else {
                    0.0
                };
            let x0 = self.x + lx * self.s;
            let y0 = self.y + ly * self.s;
            return (x0, y0, x0 + cw, y0 + ch);
        }
        let lx = PAD_PX
            + self.grip
            + (col as f32) * self.step_x()
            + if sbs {
                (k as f32) * (self.strip_w() + STRIP_GAP_PX)
            } else {
                0.0
            };
        let ly = PAD_PX + if sbs { 0.0 } else { (k as f32) * self.step_y() };
        let x0 = self.x + lx * self.s;
        let y0 = self.y + ly * self.s;
        (x0, y0, x0 + cw, y0 + ch)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn slot_at(&self, px: f32, py: f32, held: i32) -> i32 {
        if !self.contains(px, py) || self.s <= 0.0 {
            return -1;
        }
        let h = held.clamp(0, SETS - 1);
        let sbs = self.side_by_side != 0;
        let strips = self.strips.clamp(1, SETS);
        if self.vertical != 0 {
            let lx = (px - self.x) / self.s - PAD_PX;
            let mut ly = (py - self.y) / self.s - PAD_PX - self.grip;
            let k = if sbs {
                (((ly + STRIP_GAP_PX / 2.0) / (self.strip_h() + STRIP_GAP_PX)) as i32)
                    .clamp(0, strips - 1)
            } else {
                (((lx + self.gap_x / 2.0) / self.step_x()) as i32).clamp(0, strips - 1)
            };
            if sbs {
                ly -= (k as f32) * (self.strip_h() + STRIP_GAP_PX);
            }
            let col = (((ly + self.gap_y / 2.0) / self.step_y()) as i32).clamp(0, SLOTS - 1);
            return button_index(set_of_strip(k, strips, sbs, h), col);
        }
        let mut lx = (px - self.x) / self.s - PAD_PX - self.grip;
        let ly = (py - self.y) / self.s - PAD_PX;
        let k = if sbs {
            (((lx + STRIP_GAP_PX / 2.0) / (self.strip_w() + STRIP_GAP_PX)) as i32)
                .clamp(0, strips - 1)
        } else {
            (((ly + self.gap_y / 2.0) / self.step_y()) as i32).clamp(0, strips - 1)
        };
        if sbs {
            lx -= (k as f32) * (self.strip_w() + STRIP_GAP_PX);
        }
        let col = (((lx + self.gap_x / 2.0) / self.step_x()) as i32).clamp(0, SLOTS - 1);
        button_index(set_of_strip(k, strips, sbs, h), col)
    }
}

/// Default screen position `(x, y)` for unplaced loose bar `bar`: horizontal bars stack upward from
/// bottom-center (`0` = Plain at bottom, `1` = Shift, `2` = Ctrl); vertical bars stack right-to-left along
/// the right edge, vertically centred.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn loose_default_pos(
    bar: i32,
    vertical: bool,
    vw: f32,
    vh: f32,
    bar_w: f32,
    bar_h: f32,
    gap: f32,
    s: f32,
) -> (f32, f32) {
    let idx = bar.clamp(0, SETS - 1) as f32;
    if vertical {
        let step = bar_w + gap.max(0.0) * s;
        (vw - bar_w - idx * step, (vh - bar_h) * 0.5)
    } else {
        let step = bar_h + gap.max(0.0) * s;
        ((vw - bar_w) * 0.5, vh - bar_h - idx * step)
    }
}

/// Top-left `(x, y)` for the hover-bind help banner anchored to `(ax, ay, aw, ah)`: centred horizontally
/// within `[0, max(0, vw - bw)]`, placed above the anchor when room allows, else below (clamped on screen).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn bind_banner_pos(
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    bw: f32,
    bh: f32,
    gap: f32,
    vw: f32,
    vh: f32,
) -> (f32, f32) {
    let max_x = (vw - bw).max(0.0);
    let x0 = (ax + (aw - bw) * 0.5).clamp(0.0, max_x);
    let above = ay - bh - gap;
    let below = ay + ah + gap;
    let y0 = if above >= 0.0 {
        above
    } else if vh <= 0.0 || below + bh <= vh {
        below
    } else {
        below.clamp(0.0, (vh - bh).max(0.0))
    };
    (x0, y0)
}

/// Index (`0..count`) of the topmost visible loose bar containing `(px, py)` in `order` (back to front), or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn loose_hit_bar(
    bars: &[QuickbarLayoutState; 3],
    order: &[i32; 3],
    count: i32,
    px: f32,
    py: f32,
) -> i32 {
    let n = count.clamp(1, SETS);
    let mut i = 2isize;
    while i >= 0 {
        let k = order[i as usize];
        if k >= 0 && k < n && bars[k as usize].contains(px, py) {
            return k;
        }
        i -= 1;
    }
    -1
}

/// Engine button index (`0..35`) under `(px, py)` on the topmost visible loose bar, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn loose_slot_at(
    bars: &[QuickbarLayoutState; 3],
    order: &[i32; 3],
    count: i32,
    px: f32,
    py: f32,
    held: i32,
) -> i32 {
    let k = loose_hit_bar(bars, order, count, px, py);
    if k < 0 {
        return -1;
    }
    let set = loose_bar_set(k, count.clamp(1, SETS), held.clamp(0, SETS - 1));
    bars[k as usize].slot_at(px, py, set)
}

/// True when axis-aligned rect `(rx0, ry0)-(rx1, ry1)` touches or overlaps any visible loose bar.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn loose_overlaps_rect(
    bars: &[QuickbarLayoutState; 3],
    count: i32,
    rx0: f32,
    ry0: f32,
    rx1: f32,
    ry1: f32,
) -> bool {
    let n = count.clamp(1, SETS) as usize;
    for b in &bars[..n] {
        if rx1 >= b.x && rx0 <= b.x + b.w && ry1 >= b.y && ry0 <= b.y + b.h {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_alignment_and_screen_rect_match_csharp_selfcheck() {
        assert_eq!(effective_scale(1.05), 1.0);
        assert_eq!(screen_rect(1920, 1080, 1.05, true, ALIGN_CENTER), (560.0, 1044.0, 800.0, 36.0));
        assert_eq!(aligned_gui_x(1920, 1.0, true, ALIGN_LEFT), 0);
        assert_eq!(aligned_gui_x(1920, 1.0, true, ALIGN_RIGHT), 1120);
        assert_eq!(aligned_gui_x(1920, 2.0, true, ALIGN_LEFT), 480);
        assert_eq!(screen_rect(1920, 1080, 2.0, true, ALIGN_LEFT), (0.0, 1008.0, 1600.0, 72.0));
        assert_eq!(aligned_gui_x(1920, 2.0, true, ALIGN_RIGHT), 640);
        assert_eq!(screen_rect(1920, 1080, 2.0, true, ALIGN_RIGHT), (320.0, 1008.0, 1600.0, 72.0));
        assert_eq!(aligned_gui_x(1920, 2.0, true, ALIGN_CENTER), 560);
        assert_eq!(screen_rect(1920, 1080, 2.0, true, ALIGN_CENTER), (160.0, 1008.0, 1600.0, 72.0));
    }

    #[test]
    fn layout_geometry_hit_test_and_dual_bands() {
        let mut st = QuickbarLayoutState::default();
        st.layout(1.0, 2, false, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        st.x = 100.0;
        st.y = 200.0;
        assert_eq!(st.strips, 2);
        assert_eq!(set_of_strip(0, 2, false, 0), 1);
        assert_eq!(set_of_strip(1, 2, false, 0), 0);
        assert_eq!(set_of_strip(1, 2, false, 2), 2);
        assert!(st.grip_at(105.0, 210.0));
        assert!(!st.grip_at(140.0, 210.0));
        let (x0, y0, x1, y1) = st.slot_rect(0);
        assert_eq!(x1 - x0, 45.0);
        assert_eq!(y1 - y0, 45.0);
        assert_eq!(st.slot_at((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0), 12);

        st.layout(1.0, 1, false, true, GAP_PX, GAP_PX, 2.0, 0.0, 0.0);
        st.x = 100.0;
        st.y = 200.0;
        let (wx0, wy0, wx1, wy1) = st.slot_rect(0);
        assert_eq!(wx1 - wx0, 90.0);
        assert_eq!(wy1 - wy0, 45.0);
        assert_eq!(st.slot_at(wx1 - 2.0, (wy0 + wy1) * 0.5, 0), 0);
        assert_eq!(st.slot_at(wx1 + 10.0, (wy0 + wy1) * 0.5, 0), 1);

        assert_eq!(dual_slot_bands(10.0, 110.0, 100.0, true, true), (10.0, 75.0, 45.0, 110.0));
        assert_eq!(dual_slot_bands(10.0, 110.0, 100.0, true, false), (10.0, 110.0, 35.0, 85.0));
        assert_eq!(dual_slot_bands(10.0, 110.0, 100.0, false, false), (10.0, 110.0, 35.0, 85.0));
        assert_eq!(dual_slot_bands(10.0, 110.0, 100.0, false, true), (10.0, 110.0, 10.0, 110.0));
        assert_eq!(dual_slot_bands(10.0, 110.0, 150.0, true, false), (10.0, 110.0, 22.5, 97.5));
        assert_eq!(dual_slot_bands(10.0, 110.0, 200.0, true, false), (10.0, 110.0, 10.0, 110.0));
    }

    #[test]
    fn gating_and_slot_helpers() {
        assert!(movable_slot_type(0));
        assert!(movable_slot_type(TYPE_COMMAND_LINE));
        assert!(movable_slot_type(0x2c));
        assert!(!movable_slot_type(5));
        assert!(!movable_slot_type(9));
        assert!(!movable_slot_type(0x0b));
        assert!(!movable_slot_type(0x13));
        assert!(snapshot_slot_type(0));
        assert!(snapshot_slot_type(0x2c));
        assert!(!snapshot_slot_type(TYPE_COMMAND_LINE));
        assert!(!snapshot_slot_type(0x13));
        assert_ne!(command_sig_hash(b"Sit", b"/e sits"), command_sig_hash(b"Sit", b"/e waves"));
        assert_ne!(command_sig_hash(b"Sit", b"/e sits"), command_sig_hash(b"Wave", b"/e sits"));
        assert_ne!(command_sig_hash(b"ab", b"c"), command_sig_hash(b"a", b"bc"));
        assert_eq!(command_sig_hash(b"Sit", b"/e sits"), command_sig_hash(b"Sit", b"/e sits"));
        assert!(suppresses_spell_background(75));
        assert!(!suppresses_spell_background(74));
        assert!(can_press(true, false, false, false));
        assert!(!can_press(true, false, true, false));
        assert!(can_press(true, false, true, true));
        assert_eq!(resolve_drop_slot(false, false, true, 7, true, 3), 7);
        assert_eq!(resolve_drop_slot(false, false, false, 7, true, 3), -1);
        assert_eq!(resolve_drop_slot(false, false, false, 7, false, 3), 3);
        assert_eq!(button_index_from_offset(120, 40), 3);
        assert_eq!(button_index_from_offset(121, 40), -1);
        assert_eq!(button_index_from_offset(36 * 40, 40), -1);
        assert_eq!(unpack_cast_spell_param(0x0002_0003), (3, 2));
        assert_eq!(unpack_cast_spell_param(0x0002_00FF), (-1, NO_SUB_RADIAL));
    }

    #[test]
    fn loose_bar_sets_order_and_hit_testing() {
        for bars in 1..=SETS {
            for held in 0..SETS {
                let mut seen = [false; SETS as usize];
                for bar in 0..bars {
                    let s = loose_bar_set(bar, bars, held);
                    assert!((0..SETS).contains(&s));
                    assert!(!seen[s as usize], "duplicate set for bars={bars} held={held}");
                    seen[s as usize] = true;
                    if bars == 1 {
                        assert_eq!(s, held);
                    } else if bar > 0 || held < bars {
                        assert_eq!(s, bar);
                    } else {
                        assert_eq!(s, held);
                    }
                }
            }
        }

        assert_eq!(loose_order_raise(0, 1, 2, 0), (1, 2, 0));
        assert_eq!(loose_order_raise(0, 1, 2, 1), (0, 2, 1));
        assert_eq!(loose_order_raise(0, 1, 2, 2), (0, 1, 2));
        assert_eq!(loose_order_raise(2, 0, 1, 2), (0, 1, 2));

        assert_eq!(loose_default_pos(0, false, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25), (666.25, 1027.5));
        assert_eq!(loose_default_pos(1, false, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25), (666.25, 972.5));
        assert_eq!(loose_default_pos(2, false, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25), (666.25, 917.5));
        assert_eq!(loose_default_pos(1, false, 1920.0, 1080.0, 500.0, 50.0, 0.0, 1.0), (710.0, 980.0));
        assert_eq!(loose_default_pos(0, true, 1920.0, 1080.0, 52.5, 587.5, 2.0, 1.25), (1867.5, 246.25));
        assert_eq!(loose_default_pos(1, true, 1920.0, 1080.0, 52.5, 587.5, 2.0, 1.25), (1812.5, 246.25));
        assert_eq!(loose_default_pos(2, true, 1920.0, 1080.0, 52.5, 587.5, 2.0, 1.25), (1757.5, 246.25));

        // Vertical layout geometry, grip, slot rects, hit-testing, and max_h cap.
        let mut vb = QuickbarLayoutState::default();
        vb.layout_oriented(1.0, 1, false, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        vb.x = 100.0;
        vb.y = 200.0;
        assert_eq!((vb.w, vb.h, vb.vertical, vb.strips, vb.side_by_side), (52.5, 587.5, 1, 1, 0));
        assert!(vb.grip_at(120.0, 205.0));
        assert!(!vb.grip_at(120.0, 220.0));
        assert_eq!(vb.slot_rect(0), (103.75, 216.25, 148.75, 261.25));
        assert_eq!(vb.slot_rect(11), (103.75, 738.75, 148.75, 783.75));
        assert_eq!(vb.slot_at(120.0, 205.0, 0), 0); // top grip -> slot 0
        assert_eq!(vb.slot_at(120.0, 230.0, 0), 0);
        assert_eq!(vb.slot_at(120.0, 750.0, 1), 23); // Shift set, bottom slot
        assert_eq!(vb.slot_at(120.0, 262.0, 0), 0); // gap midpoint splits cleanly
        assert_eq!(vb.slot_at(120.0, 263.0, 0), 1);

        let mut vlocked = QuickbarLayoutState::default();
        vlocked.layout_oriented(1.0, 1, false, true, false, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        assert_eq!((vlocked.w, vlocked.h, vlocked.grip), (52.5, 575.0, 0.0));
        assert!(!vlocked.grip_at(10.0, 5.0));

        let mut vwide = QuickbarLayoutState::default();
        vwide.layout_oriented(1.0, 1, false, true, true, GAP_PX, GAP_PX, 2.0, 0.0, 0.0);
        assert_eq!((vwide.w, vwide.h), (97.5, 587.5));

        let mut vcap = QuickbarLayoutState::default();
        vcap.layout_oriented(3.0, 1, false, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 1072.0);
        assert!(vcap.h <= 1072.01);

        // Multi-strip vertical stacked (columns left-to-right: Ctrl, Shift, Plain; full-width top grip).
        let mut vs2 = QuickbarLayoutState::default();
        vs2.layout_oriented(1.0, 2, false, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        vs2.x = 100.0;
        vs2.y = 200.0;
        assert_eq!((vs2.w, vs2.h, vs2.strips, vs2.side_by_side, vs2.vertical), (100.0, 587.5, 2, 0, 1));
        assert_eq!(vs2.slot_at(120.0, 230.0, 2), 12); // left stays Shift
        assert_eq!(vs2.slot_at(170.0, 230.0, 2), 24); // right (Plain) takes unshown Ctrl

        let mut vs2w = QuickbarLayoutState::default();
        vs2w.layout_oriented(1.0, 2, false, true, true, GAP_PX, GAP_PX, 2.0, 0.0, 0.0);
        assert_eq!((vs2w.w, vs2w.h), (190.0, 587.5));

        let mut vs3 = QuickbarLayoutState::default();
        vs3.layout_oriented(1.0, 3, false, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        vs3.x = 100.0;
        vs3.y = 200.0;
        assert_eq!((vs3.w, vs3.h, vs3.strips, vs3.side_by_side, vs3.vertical), (147.5, 587.5, 3, 0, 1));
        assert_eq!(vs3.slot_rect(0), (103.75, 216.25, 148.75, 261.25));
        assert_eq!(vs3.slot_rect(12), (151.25, 216.25, 196.25, 261.25));
        assert_eq!(vs3.slot_rect(35), (198.75, 738.75, 243.75, 783.75));
        assert!(vs3.grip_at(170.0, 205.0) && vs3.grip_at(240.0, 205.0));
        assert_eq!(vs3.slot_at(170.0, 205.0, 0), 12); // top grip over middle col
        assert_eq!(vs3.slot_at(120.0, 230.0, 0), 24); // left = Ctrl
        assert_eq!(vs3.slot_at(170.0, 230.0, 0), 12); // mid = Shift
        assert_eq!(vs3.slot_at(220.0, 230.0, 0), 0); // right = Plain
        assert_eq!(vs3.slot_at(149.5, 230.0, 0), 24); // column gap midpoint splits left/mid
        assert_eq!(vs3.slot_at(150.5, 230.0, 0), 12);

        let mut vs3l = QuickbarLayoutState::default();
        vs3l.layout_oriented(1.0, 3, false, true, false, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        assert_eq!((vs3l.w, vs3l.h), (147.5, 575.0));

        // Multi-strip vertical side-by-side (strips end-to-end top-to-bottom: Plain, Shift, Ctrl).
        let mut ve3 = QuickbarLayoutState::default();
        ve3.layout_oriented(1.0, 3, true, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        ve3.x = 100.0;
        ve3.y = 200.0;
        assert_eq!((ve3.w, ve3.h, ve3.strips, ve3.side_by_side, ve3.vertical), (52.5, 1742.5, 3, 1, 1));
        assert_eq!(ve3.slot_rect(12), (103.75, 793.75, 148.75, 838.75));
        assert_eq!(ve3.slot_at(120.0, 788.0, 0), 11); // upper half of strip gap -> plain's last
        assert_eq!(ve3.slot_at(120.0, 800.0, 0), 12); // lower strip -> Shift's first

        let mut ve3cap = QuickbarLayoutState::default();
        ve3cap.layout_oriented(3.0, 3, true, true, true, GAP_PX, GAP_PX, 2.0, 1912.0, 1072.0);
        assert!(ve3cap.w <= 1912.01 && ve3cap.h <= 1072.01);

        // Mixed horizontal bar 0 + vertical bar 1 in loose hit/slot/overlap helpers.
        let mut h0 = QuickbarLayoutState::default();
        h0.layout_oriented(1.0, 1, false, false, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        h0.x = 100.0;
        h0.y = 800.0;
        let mut v1 = QuickbarLayoutState::default();
        v1.layout_oriented(1.0, 1, false, true, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        v1.x = 1000.0;
        v1.y = 100.0;
        let mixed = [h0, v1, h0];
        let mord = [0, 1, 2];
        assert_eq!(loose_hit_bar(&mixed, &mord, 2, 120.0, 820.0), 0);
        assert_eq!(loose_hit_bar(&mixed, &mord, 2, 1020.0, 120.0), 1);
        assert_eq!(loose_slot_at(&mixed, &mord, 2, 120.0, 820.0, 0), 0);
        assert_eq!(loose_slot_at(&mixed, &mord, 2, 1020.0, 120.0, 0), 12);
        assert_eq!(loose_slot_at(&mixed, &mord, 2, 1020.0, 650.0, 0), 23);
        assert!(loose_overlaps_rect(&mixed, 2, 995.0, 640.0, 1010.0, 660.0));
        assert!(!loose_overlaps_rect(&mixed, 2, 500.0, 500.0, 520.0, 520.0));

        let mut b0 = QuickbarLayoutState::default();
        b0.layout(1.0, 1, false, true, GAP_PX, GAP_PX, 1.0, 0.0, 0.0);
        let mut b1 = b0;
        let mut b2 = b0;
        b0.x = 100.0;
        b0.y = 300.0;
        b1.x = 100.0;
        b1.y = 200.0;
        b2.x = 100.0;
        b2.y = 100.0;
        let bars = [b0, b1, b2];
        let order = [0, 1, 2];
        assert_eq!(loose_hit_bar(&bars, &order, 3, 120.0, 320.0), 0);
        assert_eq!(loose_hit_bar(&bars, &order, 3, 120.0, 220.0), 1);
        assert_eq!(loose_hit_bar(&bars, &order, 3, 120.0, 120.0), 2);
        assert_eq!(loose_hit_bar(&bars, &order, 2, 120.0, 120.0), -1); // bar 2 hidden
        assert_eq!(loose_slot_at(&bars, &order, 3, 120.0, 320.0, 0), 0);
        assert_eq!(loose_slot_at(&bars, &order, 3, 120.0, 220.0, 0), 12);
        assert_eq!(loose_slot_at(&bars, &order, 3, 120.0, 120.0, 0), 24);
        assert_eq!(loose_slot_at(&bars, &order, 2, 120.0, 320.0, 2), 24); // bar 0 takes Ctrl
        assert_eq!(loose_slot_at(&bars, &order, 2, 120.0, 220.0, 2), 12); // bar 1 stays Shift

        // Overlapping bars obey z-order.
        let mut ov = bars;
        ov[1].x = 100.0;
        ov[1].y = 300.0;
        assert_eq!(loose_hit_bar(&ov, &[0, 1, 2], 3, 120.0, 320.0), 1);
        assert_eq!(loose_slot_at(&ov, &[0, 1, 2], 3, 120.0, 320.0, 0), 12);
        assert_eq!(loose_hit_bar(&ov, &[1, 2, 0], 3, 120.0, 320.0), 0);
        assert_eq!(loose_slot_at(&ov, &[1, 2, 0], 3, 120.0, 320.0, 0), 0);

        assert!(loose_overlaps_rect(&bars, 2, 90.0, 190.0, 110.0, 210.0));
        assert!(!loose_overlaps_rect(&bars, 2, 90.0, 90.0, 110.0, 110.0)); // bar 2 excluded
        assert!(loose_overlaps_rect(&bars, 3, 90.0, 90.0, 110.0, 110.0));
        assert!(!loose_overlaps_rect(&bars, 3, 0.0, 0.0, 50.0, 50.0));

        assert_eq!(bind_banner_pos(500.0, 400.0, 200.0, 50.0, 300.0, 30.0, 4.0, 1280.0, 720.0), (450.0, 366.0));
        assert_eq!(bind_banner_pos(500.0, 10.0, 200.0, 50.0, 300.0, 30.0, 4.0, 1280.0, 720.0), (450.0, 64.0));
        assert_eq!(bind_banner_pos(0.0, 0.0, 100.0, 720.0, 300.0, 30.0, 4.0, 1280.0, 720.0), (0.0, 690.0));
    }
}
