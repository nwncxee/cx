//! Verus-verified quickbar layout geometry, stock HUD alignment math, key-chord table,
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
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUTTONS_USIZE: usize = 36;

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

/// Key-chord modifier bits (`QuickbarKeys`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_CTRL: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_SHIFT: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_ALT: i32 = 4;

/// Cast-spell item property constants (`QuickbarNative`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_PROPERTY: i32 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_SUB_RADIAL: u8 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PROP_CAST_SPELL: u16 = 15;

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
    pub strips: i32,
    pub side_by_side: u8,
    pub _pad: [u8; 3],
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
            strips: 1,
            side_by_side: 0,
            _pad: [0; 3],
        }
    }
}

/// Fixed 36-button key-chord binding table (`QuickbarKeys` core).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct QuickbarKeyTable {
    pub keys: [i32; BUTTONS_USIZE],
    pub mods: [i32; BUTTONS_USIZE],
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExQuickbarKeyTable(QuickbarKeyTable);

} // verus!

impl QuickbarKeyTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            keys: [0; BUTTONS_USIZE],
            mods: [0; BUTTONS_USIZE],
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            slot < BUTTONS_USIZE,
        ensures
            final(self).keys[slot as int] == 0,
            final(self).mods[slot as int] == 0,
            forall|k: int| 0 <= k < BUTTONS_USIZE && k != slot ==>
                (final(self).keys[k] == old(self).keys[k] && final(self).mods[k] == old(self).mods[k]),
    ))]
    pub fn clear(&mut self, slot: usize) {
        self.keys[slot] = 0;
        self.mods[slot] = 0;
    }

    /// Return the first button bound to `(key, mods)` when `key != 0`, or `-1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            key == 0 ==> r == -1,
            r >= 0 ==> (r < BUTTONS && self.keys[r as int] == key && self.mods[r as int] == mods && key != 0),
            r == -1 ==> (key == 0 || forall|k: int| 0 <= k < BUTTONS_USIZE ==> !(self.keys[k] == key && self.mods[k] == mods)),
    ))]
    pub fn match_chord(&self, key: i32, mods: i32) -> i32 {
        if key == 0 {
            return -1;
        }
        let mut i: usize = 0;
        while i < BUTTONS_USIZE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    0 <= i <= BUTTONS_USIZE,
                    key != 0,
                    forall|k: int| 0 <= k < i ==> !(self.keys@[k] == key && self.mods@[k] == mods),
                ]);
                verus_builtin::decreases(BUTTONS_USIZE - i);
            });
            if self.keys[i] == key && self.mods[i] == mods {
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    /// True when `key != 0` is bound on any button regardless of modifiers.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            key == 0 ==> !r,
            r <==> (key != 0 && exists|k: int| 0 <= k < BUTTONS_USIZE && self.keys[k] == key),
    ))]
    pub fn wants(&self, key: i32) -> bool {
        if key == 0 {
            return false;
        }
        let mut i: usize = 0;
        while i < BUTTONS_USIZE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    0 <= i <= BUTTONS_USIZE,
                    key != 0,
                    forall|k: int| 0 <= k < i ==> self.keys@[k] != key,
                ]);
                verus_builtin::decreases(BUTTONS_USIZE - i);
            });
            if self.keys[i] == key {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Bind `slot` to `(key, mods)`, clearing any other slot that previously held the exact same chord.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            slot < BUTTONS_USIZE,
        ensures
            final(self).keys[slot as int] == key,
            final(self).mods[slot as int] == mods,
            key != 0 ==> forall|k: int| 0 <= k < BUTTONS_USIZE && k != slot ==>
                !(final(self).keys[k] == key && final(self).mods[k] == mods),
    ))]
    pub fn bind(&mut self, slot: usize, key: i32, mods: i32) {
        if key != 0 {
            let mut i: usize = 0;
            while i < BUTTONS_USIZE {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        0 <= i <= BUTTONS_USIZE,
                        key != 0,
                        forall|k: int| 0 <= k < i ==> !(self.keys@[k] == key && self.mods@[k] == mods),
                    ]);
                    verus_builtin::decreases(BUTTONS_USIZE - i);
                });
                if self.keys[i] == key && self.mods[i] == mods {
                    self.keys[i] = 0;
                    self.mods[i] = 0;
                }
                i += 1;
            }
        }
        self.keys[slot] = key;
        self.mods[slot] = mods;
    }
}

impl Default for QuickbarKeyTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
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

/// True for quickbar slot types that `QuickbarNative::Swap` can re-set safely through engine setters.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (slot_type == 0 || slot_type == 1 || slot_type == 2 || slot_type == 3 || slot_type == 4
            || slot_type == 6 || slot_type == 7 || slot_type == 8 || slot_type == 0x0a
            || (0x25 <= slot_type && slot_type <= 0x2c)) <==> r,
))]
pub const fn movable_slot_type(slot_type: u8) -> bool {
    matches!(
        slot_type,
        0 | 1 | 2 | 3 | 4 | 6 | 7 | 8 | 0x0a | 0x25..=0x2c
    )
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
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dual_slot_bands(y0: f32, y1: f32, rot1: bool, rot2: bool) -> (f32, f32, f32, f32) {
    if rot1 && rot2 {
        let h = y1 - y0;
        (y0, y0 + h * 0.65, y0 + h * 0.35, y1)
    } else {
        (y0, y1, y0, y1)
    }
}

impl QuickbarLayoutState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn step_x(&self) -> f32 {
        CELL_PX + self.gap_x
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn step_y(&self) -> f32 {
        CELL_PX + self.gap_y
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn strip_w(&self) -> f32 {
        (SLOTS as f32) * CELL_PX + ((SLOTS - 1) as f32) * self.gap_x
    }

    /// Recompute `w`, `h`, `s`, `grip`, `gap_x`, `gap_y`, `strips`, `side_by_side` preserving `(x, y)`.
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
        max_w: f32,
        max_h: f32,
    ) {
        self.gap_x = gap_x.max(0.0);
        self.gap_y = gap_y.max(0.0);
        self.grip = if grip { GRIP_PX } else { 0.0 };
        self.strips = strips.clamp(1, SETS);
        self.side_by_side = u8::from(side_by_side);
        let across = if side_by_side { self.strips } else { 1 };
        let down = if side_by_side { 1 } else { self.strips };
        let dw = PAD_PX * 2.0
            + self.grip
            + (across as f32) * self.strip_w()
            + ((across - 1) as f32) * STRIP_GAP_PX;
        let dh = PAD_PX * 2.0 + (down as f32) * CELL_PX + ((down - 1) as f32) * self.gap_y;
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

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn grip_at(&self, px: f32, py: f32) -> bool {
        self.grip > 0.0 && self.contains(px, py) && px < self.x + (PAD_PX + self.grip) * self.s
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn slot_rect(&self, i: i32) -> (f32, f32, f32, f32) {
        let k = i / SLOTS;
        let col = i % SLOTS;
        let sbs = self.side_by_side != 0;
        let lx = PAD_PX
            + self.grip
            + (col as f32) * self.step_x()
            + if sbs {
                (k as f32) * (self.strip_w() + STRIP_GAP_PX)
            } else {
                0.0
            };
        let ly = PAD_PX + if sbs { 0.0 } else { (k as f32) * self.step_y() };
        let cell = CELL_PX * self.s;
        let x0 = self.x + lx * self.s;
        let y0 = self.y + ly * self.s;
        (x0, y0, x0 + cell, y0 + cell)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn slot_at(&self, px: f32, py: f32, held: i32) -> i32 {
        if !self.contains(px, py) || self.s <= 0.0 {
            return -1;
        }
        let sbs = self.side_by_side != 0;
        let mut lx = (px - self.x) / self.s - PAD_PX - self.grip;
        let ly = (py - self.y) / self.s - PAD_PX;
        let strips = self.strips.clamp(1, SETS);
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
        let h = held.clamp(0, SETS - 1);
        button_index(set_of_strip(k, strips, sbs, h), col)
    }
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
        st.layout(1.0, 2, false, true, GAP_PX, GAP_PX, 0.0, 0.0);
        st.x = 100.0;
        st.y = 200.0;
        assert_eq!(st.strips, 2);
        assert_eq!(set_of_strip(0, 2, false, 0), 1);
        assert_eq!(set_of_strip(1, 2, false, 0), 0);
        assert_eq!(set_of_strip(1, 2, false, 2), 2);
        assert!(st.grip_at(105.0, 210.0));
        assert!(!st.grip_at(140.0, 210.0));
        let (x0, y0, x1, y1) = st.slot_rect(0);
        assert_eq!(st.slot_at((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0), 12);
        assert_eq!(dual_slot_bands(10.0, 110.0, true, true), (10.0, 75.0, 45.0, 110.0));
        assert_eq!(dual_slot_bands(10.0, 110.0, true, false), (10.0, 110.0, 10.0, 110.0));
    }

    #[test]
    fn key_table_gating_and_slot_helpers() {
        let mut kt = QuickbarKeyTable::new();
        kt.bind(0, 100, MOD_SHIFT);
        assert_eq!(kt.match_chord(100, MOD_SHIFT), 0);
        assert!(kt.wants(100));
        assert!(!kt.wants(0));
        kt.bind(5, 100, MOD_SHIFT);
        assert_eq!(kt.keys[0], 0);
        assert_eq!(kt.match_chord(100, MOD_SHIFT), 5);
        kt.clear(5);
        assert_eq!(kt.match_chord(100, MOD_SHIFT), -1);

        assert!(movable_slot_type(0));
        assert!(movable_slot_type(0x2c));
        assert!(!movable_slot_type(5));
        assert!(!movable_slot_type(9));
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
}
