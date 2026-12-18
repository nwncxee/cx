//! Verus-verified radial menu pin composition, icon-frame cropping/union math,
//! name-editor key state machine, and parameter validation
//! (`managed/Services/Radial/RadialService.cs`, `RadialPins.cs`, `IconFrames.cs`, `RadialIcons.cs`).

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Slots per radial ring (`CRadialMenu` holds 8 wedges).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_COUNT: usize = 8;

/// Maximum stacked layers on an armour icon (`CArmorIcon`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LAYERS: usize = 6;

/// Widest PLT colour scheme accepted by `CAurTextureBasic::SetScheme`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SCHEME: usize = 15;

/// PLT palette rows per layer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROWS: usize = 10;

/// Fixed NWN resref length in bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESREF_LEN: usize = 16;

/// Texels per inventory cell on a stock icon sheet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_PX: i32 = 32;

/// Alpha/brightness threshold at or under which a texel is considered background.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FAINT_ALPHA: u8 = 8;

/// PLT intensity value representing transparent background.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_CLEAR: u8 = 255;

/// Resource type IDs (`TGA`, `PLT`, `DDS`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TGA_RES_TYPE: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_RES_TYPE: u16 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_RES_TYPE: u16 = 0x7f1;

/// Bit 37 of a cast-leaf param: transient spontaneous-uses-exhausted flag masked during pin validation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRANSIENT_BIT: i64 = 1i64 << 37;

/// Maximum folder name length in the inline name editor.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_MAX: usize = 24;

/// SDL keycodes handled by the inline name editor and radial row hotkeys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_RETURN: u32 = 0x0D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_KP_ENTER: u32 = 0x4000_0058;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_ESCAPE: u32 = 0x1B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_BACKSPACE: u32 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DIGIT_1: u32 = 0x31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DIGIT_9: u32 = 0x39;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_KP_1: u32 = 0x4000_0059;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_KP_9: u32 = 0x4000_0061;

/// SDL modifier masks handled by the inline name editor and radial hotkeys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_SHIFT: i32 = 0x0003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_CTRL: i32 = 0x00c0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_ALT: i32 = 0x0300;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOD_CAPS: i32 = 0x2000;

/// Radial row hotkey modes (`radial.hotkeys`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_HOTKEYS_OFF: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_HOTKEYS_ALL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_HOTKEYS_NUMPAD: u8 = 2;

/// Name-editor key action codes returned by [`name_key_action`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ACT_CANCEL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ACT_COMMIT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ACT_BACKSPACE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_ACT_APPEND: u8 = 4;

/// Margin in pixels left around a radial menu shrunk to fit the viewport.
pub const FIT_MARGIN_PX: f32 = 8.0;

/// Icon sheet crop frame (`IconFrames.Frame`): sheet dimensions `tw x th` and visible top-left
/// extent `cw x ch` in texels. Any non-positive field denotes an unknown frame.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct IconFrame {
    pub tw: i16,
    pub th: i16,
    pub cw: i16,
    pub ch: i16,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExIconFrame(IconFrame);

} // verus!

impl IconFrame {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (self.cw > 0 && self.ch > 0 && self.tw > 0 && self.th > 0),
    ))]
    pub const fn known(&self) -> bool {
        self.cw > 0 && self.ch > 0 && self.tw > 0 && self.th > 0
    }
}

/// True when `v >= CELL_PX` and `v` is a power of two.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (v >= CELL_PX && (v & ((v - 1) as i32)) == 0),
))]
pub const fn is_pow2_cell(v: i32) -> bool {
    v >= CELL_PX && (v & (v - 1)) == 0
}

/// Round a non-negative texel count up to the next multiple of `CELL_PX` (32).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= texels <= 16_384,
    ensures
        r >= texels,
        r % CELL_PX == 0,
        r - texels < CELL_PX,
))]
pub const fn snap_cells(texels: i32) -> i32 {
    ((texels + CELL_PX - 1) / CELL_PX) * CELL_PX
}

/// Build an [`IconFrame`] for a `w x h` sheet whose visible texels reach column `right` (1-based)
/// and bottom-up row `low` (0-based). Power-of-two axes snap to 32-texel cells; NPOT axes keep full extent.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= w <= 16_384,
        0 <= h <= 16_384,
        0 <= right <= w,
        0 <= low <= h,
    ensures
        (right == 0 || low == h) ==> !(r.cw > 0 && r.ch > 0),
        (right > 0 && low < h && w > 0 && h > 0) ==> (r.cw > 0 && r.ch > 0 && r.tw == w as i16 && r.th == h as i16 && r.cw <= w as i16 && r.ch <= h as i16),
))]
pub const fn from_extent(w: i32, h: i32, right: i32, low: i32) -> IconFrame {
    if right <= 0 || low >= h || w <= 0 || h <= 0 {
        return IconFrame {
            tw: 0,
            th: 0,
            cw: 0,
            ch: 0,
        };
    }
    let cw = if is_pow2_cell(w) {
        let s = snap_cells(right);
        if s < w { s } else { w }
    } else {
        w
    };
    let ch = if is_pow2_cell(h) {
        let s = snap_cells(h - low);
        if s < h { s } else { h }
    } else {
        h
    };
    IconFrame {
        tw: w as i16,
        th: h as i16,
        cw: cw as i16,
        ch: ch as i16,
    }
}

/// Ceiling-scaled proportion `ceil(c * dst / src)` for positive dimensions.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= c <= 16_384,
        0 < src <= 16_384,
        0 < dst <= 16_384,
    ensures
        r >= 0,
        c > 0 ==> r > 0,
        c <= src ==> r <= dst,
))]
pub fn scale_ceil(c: i32, dst: i32, src: i32) -> i32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (c as int) * (dst as int) <= 16_384 * 16_384) by (nonlinear_arith)
            requires 0 <= c <= 16_384, 0 < dst <= 16_384;
    }
    let num: i64 = (c as i64) * (dst as i64) + (src as i64) - 1;
    let q: i64 = num / (src as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= q <= 16_384 * 16_384) by (nonlinear_arith)
            requires 0 <= c <= 16_384, 0 < src <= 16_384, 0 < dst <= 16_384,
                num == (c as int) * (dst as int) + (src as int) - 1, q == (num as int) / (src as int);
        assert(c > 0 ==> q > 0) by (nonlinear_arith)
            requires 0 <= c <= 16_384, 0 < src <= 16_384, 0 < dst <= 16_384,
                num == (c as int) * (dst as int) + (src as int) - 1, q == (num as int) / (src as int);
        assert(c <= src ==> q <= dst) by (nonlinear_arith)
            requires 0 <= c <= 16_384, 0 < src <= 16_384, 0 < dst <= 16_384,
                num == (c as int) * (dst as int) + (src as int) - 1, q == (num as int) / (src as int);
    }
    q as i32
}

/// Union two icon layer frames: unknown frames are ignored; same-aspect layers at different HD/SD
/// scales normalize into the finer sheet; mismatched aspect ratios keep `a`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        a.tw >= 0 && a.th >= 0 && a.cw >= 0 && a.ch >= 0,
        b.tw >= 0 && b.th >= 0 && b.cw >= 0 && b.ch >= 0,
        a.tw <= 16_384 && a.th <= 16_384 && a.cw <= a.tw && a.ch <= a.th,
        b.tw <= 16_384 && b.th <= 16_384 && b.cw <= b.tw && b.ch <= b.th,
    ensures
        !(a.cw > 0 && a.ch > 0) ==> r == b,
        ((a.cw > 0 && a.ch > 0) && !(b.cw > 0 && b.ch > 0)) ==> r == a,
        ((a.cw > 0 && a.ch > 0) && (b.cw > 0 && b.ch > 0)) ==> (r.cw > 0 && r.ch > 0),
        ((a.cw > 0 && a.ch > 0) && (b.cw > 0 && b.ch > 0)) ==> (r.cw <= r.tw && r.ch <= r.th),
))]
pub fn union_frames(a: IconFrame, b: IconFrame) -> IconFrame {
    if !a.known() {
        return b;
    }
    if !b.known() {
        return a;
    }
    if a.tw == b.tw && a.th == b.th {
        let cw = if a.cw >= b.cw { a.cw } else { b.cw };
        let ch = if a.ch >= b.ch { a.ch } else { b.ch };
        return IconFrame {
            tw: a.tw,
            th: a.th,
            cw,
            ch,
        };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (a.tw as int) * (b.th as int) <= 16_384 * 16_384
            && 0 <= (b.tw as int) * (a.th as int) <= 16_384 * 16_384) by (nonlinear_arith)
            requires 0 <= a.tw <= 16_384, 0 <= b.th <= 16_384, 0 <= b.tw <= 16_384, 0 <= a.th <= 16_384;
    }
    let lhs: i64 = (a.tw as i64) * (b.th as i64);
    let rhs: i64 = (b.tw as i64) * (a.th as i64);
    if lhs != rhs {
        return a;
    }
    let tw = if a.tw >= b.tw { a.tw } else { b.tw } as i32;
    let th = if a.tw >= b.tw { a.th } else { b.th } as i32;
    let acw = scale_ceil(a.cw as i32, tw, a.tw as i32);
    let bcw = scale_ceil(b.cw as i32, tw, b.tw as i32);
    let max_cw = if acw >= bcw { acw } else { bcw };
    let cw = if max_cw < tw { max_cw } else { tw };
    let ach = scale_ceil(a.ch as i32, th, a.th as i32);
    let bch = scale_ceil(b.ch as i32, th, b.th as i32);
    let max_ch = if ach >= bch { ach } else { bch };
    let ch = if max_ch < th { max_ch } else { th };
    IconFrame {
        tw: tw as i16,
        th: th as i16,
        cw: cw as i16,
        ch: ch as i16,
    }
}

/// Format read order for plain icons given the engine's texture-race winner (`0` = unknown).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        winner == TGA_RES_TYPE ==> (r[0] == TGA_RES_TYPE && r[1] == DDS_RES_TYPE),
        winner != TGA_RES_TYPE ==> (r[0] == DDS_RES_TYPE && r[1] == TGA_RES_TYPE),
))]
pub const fn read_order(winner: u16) -> [u16; 2] {
    if winner == TGA_RES_TYPE {
        [TGA_RES_TYPE, DDS_RES_TYPE]
    } else {
        [DDS_RES_TYPE, TGA_RES_TYPE]
    }
}

/// True only when an armour icon has zero found layers and none still loading.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (found_layers == 0 && !any_loading),
))]
pub const fn armor_should_fallback(found_layers: i32, any_loading: bool) -> bool {
    found_layers == 0 && !any_loading
}

/// Exact packed-parameter comparison masking out `TRANSIENT_BIT` on both sides.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((pin_param & !TRANSIENT_BIT) == (slot_param & !TRANSIENT_BIT)),
))]
pub const fn params_match(pin_param: i64, slot_param: i64) -> bool {
    (pin_param & !TRANSIENT_BIT) == (slot_param & !TRANSIENT_BIT)
}

/// Structural invariant for a parsed radial pin row (`RadialPins.Parse`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (path_len == 0 && !has_folder) ==> !r,
        (hidden && has_fn) ==> !r,
        (has_folder && (path_len > 0 || has_fn || hidden)) ==> !r,
        (has_in && (hidden || has_folder)) ==> !r,
        (has_fn && !is_self && path_len < 2) ==> !r,
        (has_in && !has_fn && path_len > 1) ==> !r,
))]
pub const fn pin_row_valid(
    has_folder: bool,
    has_in: bool,
    has_fn: bool,
    is_self: bool,
    hidden: bool,
    path_len: usize,
) -> bool {
    if path_len == 0 && !has_folder {
        return false;
    }
    if has_fn && !is_self && path_len < 2 {
        return false;
    }
    if hidden && has_fn {
        return false;
    }
    if has_folder && (path_len > 0 || has_fn || hidden) {
        return false;
    }
    if has_in && (hidden || has_folder || (!has_fn && path_len > 1)) {
        return false;
    }
    true
}

/// Shift an existing row's `at` index when a new row is inserted at `insert_at`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cur_at < i32::MAX,
    ensures
        cur_at >= insert_at ==> r == cur_at + 1,
        cur_at < insert_at ==> r == cur_at,
))]
pub const fn shift_at_after_add(cur_at: i32, insert_at: i32) -> i32 {
    if cur_at >= insert_at {
        cur_at + 1
    } else {
        cur_at
    }
}

/// Shift an existing row's `at` index when a row at `removed_at` is removed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cur_at > i32::MIN,
    ensures
        cur_at > removed_at ==> r == cur_at - 1,
        cur_at <= removed_at ==> r == cur_at,
))]
pub const fn shift_at_after_remove(cur_at: i32, removed_at: i32) -> i32 {
    if cur_at > removed_at {
        cur_at - 1
    } else {
        cur_at
    }
}

/// Shift a sibling row's `at` index when another row in the same list moves from `from` to `to`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cur_at > i32::MIN && cur_at < i32::MAX,
    ensures
        (from < to && cur_at > from && cur_at <= to) ==> r == cur_at - 1,
        (to < from && cur_at >= to && cur_at < from) ==> r == cur_at + 1,
        !((from < to && cur_at > from && cur_at <= to) || (to < from && cur_at >= to && cur_at < from)) ==> r == cur_at,
))]
pub const fn shift_at_after_move(cur_at: i32, from: i32, to: i32) -> i32 {
    if from < to && cur_at > from && cur_at <= to {
        cur_at - 1
    } else if to < from && cur_at >= to && cur_at < from {
        cur_at + 1
    } else {
        cur_at
    }
}

/// Claim the nearest free slot in `taken` starting at `target` (forward first, then backward).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    requires
        old(taken)@.len() > 0,
        target < old(taken)@.len(),
        exists|j: int| 0 <= j < old(taken)@.len() && !old(taken)@[j],
    ensures
        k < final(taken)@.len(),
        final(taken)@.len() == old(taken)@.len(),
        !old(taken)@[k as int],
        final(taken)@[k as int],
        forall|j: int| 0 <= j < final(taken)@.len() && j != k ==> final(taken)@[j] == old(taken)@[j],
))]
pub fn claim_slot(taken: &mut [bool], target: usize) -> usize {
    let n = taken.len();
    let mut k = target;
    while k < n && taken[k] {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == taken@.len(),
                target <= k <= n,
                forall|j: int| target <= j < k ==> taken@[j],
                exists|j: int| 0 <= j < n && !taken@[j],
            ]);
            verus_builtin::decreases(n - k);
        });
        k += 1;
    }
    if k >= n {
        k = target;
        while taken[k] {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n == taken@.len(),
                    0 <= k <= target < n,
                    forall|j: int| k < j < n ==> taken@[j],
                    exists|j: int| 0 <= j <= k && !taken@[j],
                ]);
                verus_builtin::decreases(k);
            });
            k -= 1;
        }
    }
    taken[k] = true;
    k
}

/// Decode one SDL key press for the inline folder-name editor.
/// Returns `(action, ascii_char)` where `action` is one of `NAME_ACT_*`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        key == KEY_ESCAPE ==> r.0 == NAME_ACT_CANCEL,
        (key == KEY_RETURN || key == KEY_KP_ENTER) ==> r.0 == NAME_ACT_COMMIT,
        (key == KEY_BACKSPACE && cur_len > 0) ==> r.0 == NAME_ACT_BACKSPACE,
        (key == KEY_BACKSPACE && cur_len == 0) ==> r.0 == NAME_ACT_NONE,
        r.0 == NAME_ACT_APPEND ==> (cur_len < NAME_MAX && 0x20 <= r.1 <= 0x7E),
))]
pub const fn name_key_action(key: u32, mods: i32, cur_len: usize) -> (u8, u8) {
    if key == KEY_ESCAPE {
        return (NAME_ACT_CANCEL, 0);
    }
    if key == KEY_RETURN || key == KEY_KP_ENTER {
        return (NAME_ACT_COMMIT, 0);
    }
    if key == KEY_BACKSPACE {
        return if cur_len > 0 {
            (NAME_ACT_BACKSPACE, 0)
        } else {
            (NAME_ACT_NONE, 0)
        };
    }
    if key < 0x20 || key > 0x7E || cur_len >= NAME_MAX {
        return (NAME_ACT_NONE, 0);
    }
    let mut ch = key as u8;
    let shift = (mods & MOD_SHIFT) != 0;
    let caps = (mods & MOD_CAPS) != 0;
    if ch >= b'a' && ch <= b'z' && (shift != caps) {
        ch -= 32;
    }
    (NAME_ACT_APPEND, ch)
}

/// Round `v` up to the next power of two (minimum 1), mirroring `BitOperations.RoundUpToPowerOf2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn round_up_pow2(v: u32) -> u32 {
    if v <= 1 {
        1
    } else if v > (1u32 << 31) {
        0
    } else {
        v.next_power_of_two()
    }
}

/// Align an HD-scaled sheet's frame to its scaled cell grid when its art extends past the 1x cell footprint.
/// Returns `(snapped_frame, scale)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_to_cells(f: IconFrame, cells_w: i32, cells_h: i32) -> (IconFrame, i32) {
    if !f.known() || cells_w <= 0 || cells_h <= 0 {
        return (f, 1);
    }
    let base_w = round_up_pow2((cells_w as u32).saturating_mul(CELL_PX as u32)) as i32;
    let base_h = round_up_pow2((cells_h as u32).saturating_mul(CELL_PX as u32)) as i32;
    let tw = f.tw as i32;
    let th = f.th as i32;
    let cw = f.cw as i32;
    let ch = f.ch as i32;
    if base_w <= 0 || base_h <= 0 || tw <= base_w || th <= base_h || tw % base_w != 0 || th % base_h != 0 {
        return (f, 1);
    }
    let sx = tw / base_w;
    let sy = th / base_h;
    if sx != sy || (cw <= cells_w * CELL_PX && ch <= cells_h * CELL_PX) {
        return (f, 1);
    }
    let step = CELL_PX * sx;
    let ncw = (((cw + step - 1) / step) * step).min(tw);
    let nch = (((ch + step - 1) / step) * step).min(th);
    (
        IconFrame {
            tw: f.tw,
            th: f.th,
            cw: ncw as i16,
            ch: nch as i16,
        },
        sx,
    )
}

/// Scan bottom-up RGB (`bpp == 3`) or RGBA (`bpp == 4`) texels and return their snapped [`IconFrame`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scan_raster(px: &[u8], w: i32, h: i32, bpp: i32) -> IconFrame {
    if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 || (bpp != 3 && bpp != 4) {
        return IconFrame::default();
    }
    let wu = w as usize;
    let hu = h as usize;
    let bppu = bpp as usize;
    let Some(need) = wu.checked_mul(hu).and_then(|n| n.checked_mul(bppu)) else {
        return IconFrame::default();
    };
    if px.len() < need {
        return IconFrame::default();
    }
    let mut right: i32 = 0;
    let mut low: i32 = h;
    for row in 0..hu {
        for x in 0..wu {
            let off = (row * wu + x) * bppu;
            let seen = if bppu == 4 {
                px[off + 3] > FAINT_ALPHA
            } else {
                px[off].max(px[off + 1]).max(px[off + 2]) > FAINT_ALPHA
            };
            if !seen {
                continue;
            }
            let r = (x as i32) + 1;
            if r > right {
                right = r;
            }
            let row_i = row as i32;
            if row_i < low {
                low = row_i;
            }
        }
    }
    from_extent(w, h, right, low)
}

/// Scan bottom-up PLT `(intensity, layer)` byte pairs; `PLT_CLEAR` (255) is background.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scan_plt(pairs: &[u8], w: i32, h: i32) -> IconFrame {
    if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 {
        return IconFrame::default();
    }
    let wu = w as usize;
    let hu = h as usize;
    let Some(need) = wu.checked_mul(hu).and_then(|n| n.checked_mul(2)) else {
        return IconFrame::default();
    };
    if pairs.len() < need {
        return IconFrame::default();
    }
    let mut right: i32 = 0;
    let mut low: i32 = h;
    for row in 0..hu {
        for x in 0..wu {
            let off = (row * wu + x) * 2;
            if pairs[off] == PLT_CLEAR {
                continue;
            }
            let r = (x as i32) + 1;
            if r > right {
                right = r;
            }
            let row_i = row as i32;
            if row_i < low {
                low = row_i;
            }
        }
    }
    from_extent(w, h, right, low)
}

/// Fit an [`IconFrame`] centered inside `(x, y, w, h)` preserving aspect ratio, returning
/// `(nx, ny, nw, nh, u1, v0)`. Unknown frames leave the box untouched with `(u1 = 1, v0 = 0)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fit_frame(
    f: IconFrame,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rotate: bool,
) -> (f32, f32, f32, f32, f32, f32) {
    if !f.known() || w <= 0.0 || h <= 0.0 {
        return (x, y, w, h, 1.0, 0.0);
    }
    let aw = if rotate { f.ch as f32 } else { f.cw as f32 };
    let ah = if rotate { f.cw as f32 } else { f.ch as f32 };
    let scale = (w / aw).min(h / ah);
    let fw = aw * scale;
    let fh = ah * scale;
    let nx = x + (w - fw) / 2.0;
    let ny = y + (h - fh) / 2.0;
    let u1 = (f.cw as f32) / (f.tw as f32);
    let v0 = 1.0 - (f.ch as f32) / (f.th as f32);
    (nx, ny, fw, fh, u1, v0)
}

/// Share of a power-of-two padded icon sheet filled by `cells` inventory cells.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn content_frac(cells: i32) -> f32 {
    let px = (cells.max(1) as u32).saturating_mul(CELL_PX as u32);
    let pow2 = round_up_pow2(px);
    if pow2 == 0 {
        1.0
    } else {
        (px as f32) / (pow2 as f32)
    }
}

/// Compose fixed pin row indices against `flow_count` flowing rows: sorts fixed rows by
/// `(at, original_index)`, clamps each requested `at` into `0..n`, claims nearest free slot via
/// [`claim_slot`], and writes each fixed row's assigned index into `out_at[orig_idx]`.
/// Returns total slot count `n = flow_count + fixed_at.len()`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn compose_positions(flow_count: usize, fixed_at: &[i32], out_at: &mut [i32]) -> usize {
    let m = fixed_at.len().min(out_at.len());
    let Some(n) = flow_count.checked_add(m) else {
        return 0;
    };
    if n > i32::MAX as usize {
        return 0;
    }
    if n == 0 || m == 0 {
        return n;
    }
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| fixed_at[a].cmp(&fixed_at[b]).then_with(|| a.cmp(&b)));
    let mut taken = vec![false; n];
    for i in order {
        let clamped = fixed_at[i].clamp(0, (n - 1) as i32) as usize;
        let k = claim_slot(&mut taken, clamped);
        out_at[i] = k as i32;
    }
    n
}

/// Largest radial menu scale at which a full level fits inside `vp_w x vp_h` with `FIT_MARGIN_PX`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fit_size(line_h: f32, vp_w: i32, vp_h: i32, metrics_scale: f32, max_visible: i32) -> f32 {
    let row_h = line_h + 2.0 * 4.0 * metrics_scale;
    let wide_w = 360.0 * metrics_scale;
    let by_h = ((vp_h as f32) - FIT_MARGIN_PX) / ((max_visible as f32) * row_h);
    let by_w = ((vp_w as f32) - FIT_MARGIN_PX) / wide_w;
    by_h.min(by_w)
}

/// Map an SDL keycode + modifier mask to a 1-based radial menu row hotkey (`1..=9`), or `0`
/// when the key should pass through to the game (letters like W/I, arrows, Ctrl/Alt chords,
/// or when `mode` is off / numpad-only for top-row digits).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        0 <= d <= 9,
        mode == RADIAL_HOTKEYS_OFF ==> d == 0,
        (mods & (MOD_CTRL | MOD_ALT)) != 0 ==> d == 0,
        (sdl_key == 0x77u32 || sdl_key == 0x69u32 || sdl_key == 0x4000_0051u32) ==> d == 0,
        (mode == RADIAL_HOTKEYS_NUMPAD && KEY_DIGIT_1 <= sdl_key <= KEY_DIGIT_9) ==> d == 0,
))]
pub const fn radial_hotkey_digit(sdl_key: u32, mods: i32, mode: u8) -> i32 {
    if mode == RADIAL_HOTKEYS_OFF || (mods & (MOD_CTRL | MOD_ALT)) != 0 {
        return 0;
    }
    if sdl_key >= KEY_KP_1 && sdl_key <= KEY_KP_9 {
        if mode == RADIAL_HOTKEYS_ALL || mode == RADIAL_HOTKEYS_NUMPAD {
            return (sdl_key - KEY_KP_1) as i32 + 1;
        }
        return 0;
    }
    if mode == RADIAL_HOTKEYS_ALL && sdl_key >= KEY_DIGIT_1 && sdl_key <= KEY_DIGIT_9 {
        return (sdl_key - KEY_DIGIT_1) as i32 + 1;
    }
    0
}

/// Map a 1-based radial hotkey digit (`1..=9`) to its row index after `lead` non-actionable
/// leading rows (e.g. an item menu header), or `-1` when out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || (lead <= r && r < items_len && r - lead == digit - 1),
        (digit < 1 || digit > 9 || lead < 0 || items_len <= lead) ==> r == -1,
))]
pub const fn radial_hotkey_row(digit: i32, lead: i32, items_len: i32) -> i32 {
    if digit < 1 || digit > 9 || lead < 0 || items_len <= lead {
        return -1;
    }
    let idx: i64 = (lead as i64) + (digit as i64) - 1;
    if idx >= items_len as i64 {
        -1
    } else {
        idx as i32
    }
}

/// Return the 1-based hotkey badge digit (`1..=9`) for visible `row` after `lead` header rows,
/// or `0` when the row is a header or past hotkey `9`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        0 <= d <= 9,
        row < lead ==> d == 0,
        d > 0 ==> (row - lead + 1 == d),
))]
pub const fn radial_row_hotkey_digit(row: i32, lead: i32) -> i32 {
    if lead < 0 || row < lead {
        return 0;
    }
    let off: i64 = (row as i64) - (lead as i64);
    if off >= 9 {
        0
    } else {
        (off as i32) + 1
    }
}

/// Menu text px at `size`, clamped into `[min_px, max_px]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn menu_px(base_px: f32, size: f32, min_px: f32, max_px: f32) -> f32 {
    (base_px * size).clamp(min_px, max_px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_frames_scan_union_snap_and_fit() {
        // 64x128 shield with art down to bottom-up row 41, col 57 -> 64x96.
        let mut rgba = vec![0u8; 64 * 128 * 4];
        rgba[(41 * 64 + 57) * 4 + 3] = 255;
        rgba[(114 * 64 + 6) * 4 + 3] = 200;
        rgba[(0 * 64 + 63) * 4 + 3] = 5;
        let shield = scan_raster(&rgba, 64, 128, 4);
        assert_eq!(shield, IconFrame { tw: 64, th: 128, cw: 64, ch: 96 });
        assert!(shield.known());

        let empty = scan_raster(&vec![0u8; 32 * 32 * 4], 32, 32, 4);
        assert!(!empty.known());
        assert!(!scan_raster(&[], 16_385, 1, 4).known());
        assert!(!scan_plt(&[], 1, 16_385).known());

        let mut pairs = vec![PLT_CLEAR; 64 * 64 * 2];
        pairs[(40 * 64 + 20) * 2] = 100;
        pairs[(10 * 64 + 60) * 2 + 1] = 3;
        let helm = scan_plt(&pairs, 64, 64);
        assert_eq!(helm, IconFrame { tw: 64, th: 64, cw: 32, ch: 32 });

        let u = union_frames(
            IconFrame { tw: 64, th: 128, cw: 64, ch: 64 },
            IconFrame { tw: 64, th: 128, cw: 32, ch: 96 },
        );
        assert_eq!(u, IconFrame { tw: 64, th: 128, cw: 64, ch: 96 });

        let mix = union_frames(
            IconFrame { tw: 64, th: 128, cw: 64, ch: 128 },
            IconFrame { tw: 256, th: 512, cw: 160, ch: 320 },
        );
        assert_eq!(mix, IconFrame { tw: 256, th: 512, cw: 256, ch: 512 });

        let (snapped, scale) = snap_to_cells(IconFrame { tw: 256, th: 1024, cw: 192, ch: 576 }, 2, 5);
        assert_eq!((snapped.cw, snapped.ch, scale), (256, 640, 4));

        let (nx, ny, nw, nh, u1, v0) = fit_frame(shield, 10.0, 20.0, 64.0, 64.0, false);
        assert!((nx - 20.6667).abs() < 0.001);
        assert!((ny - 20.0).abs() < 0.001);
        assert!((nw - 42.6667).abs() < 0.001);
        assert!((nh - 64.0).abs() < 0.001);
        assert!((u1 - 1.0).abs() < 0.001);
        assert!((v0 - 0.25).abs() < 0.001);

        assert_eq!(read_order(TGA_RES_TYPE), [TGA_RES_TYPE, DDS_RES_TYPE]);
        assert_eq!(read_order(0), [DDS_RES_TYPE, TGA_RES_TYPE]);
        assert!(armor_should_fallback(0, false));
        assert!(!armor_should_fallback(0, true));
        assert!(!armor_should_fallback(1, false));
        assert!((content_frac(3) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn pins_compose_validate_shifts_and_name_editor() {
        assert!(params_match(0x1234 | TRANSIENT_BIT, 0x1234));
        assert!(!params_match(0x1234, 0x1235));

        assert!(pin_row_valid(false, false, true, false, false, 2));
        assert!(!pin_row_valid(false, false, true, false, false, 1));
        assert!(pin_row_valid(false, false, true, true, false, 1));
        assert!(pin_row_valid(true, false, false, false, false, 0));
        assert!(!pin_row_valid(true, false, false, false, false, 1));
        assert!(!pin_row_valid(false, true, false, false, false, 2));

        assert_eq!(shift_at_after_add(2, 2), 3);
        assert_eq!(shift_at_after_add(1, 2), 1);
        assert_eq!(shift_at_after_remove(3, 2), 2);
        assert_eq!(shift_at_after_remove(2, 2), 2);
        assert_eq!(shift_at_after_move(2, 1, 3), 1);
        assert_eq!(shift_at_after_move(2, 3, 1), 3);

        // Two fixed rows both requesting index 3 in a 4-item list: first takes 3, second scans back to 2.
        let fixed = [3, 3];
        let mut out = [0; 2];
        let total = compose_positions(2, &fixed, &mut out);
        assert_eq!(total, 4);
        assert_eq!(out, [3, 2]);
        assert_eq!(compose_positions(usize::MAX, &fixed, &mut out), 0);
        assert_eq!(compose_positions(i32::MAX as usize, &fixed, &mut out), 0);

        assert_eq!(name_key_action(KEY_ESCAPE, 0, 0), (NAME_ACT_CANCEL, 0));
        assert_eq!(name_key_action(KEY_RETURN, 0, 0), (NAME_ACT_COMMIT, 0));
        assert_eq!(name_key_action(KEY_BACKSPACE, 0, 0), (NAME_ACT_NONE, 0));
        assert_eq!(name_key_action(KEY_BACKSPACE, 0, 2), (NAME_ACT_BACKSPACE, 0));
        assert_eq!(name_key_action(b'b' as u32, MOD_SHIFT, 0), (NAME_ACT_APPEND, b'B'));
        assert_eq!(name_key_action(b'b' as u32, MOD_SHIFT | MOD_CAPS, 0), (NAME_ACT_APPEND, b'b'));
        assert_eq!(name_key_action(b'a' as u32, 0, NAME_MAX), (NAME_ACT_NONE, 0));

        // Radial row hotkeys (1-9 & Numpad 1-9); never swallow W/I/Down or Ctrl/Alt chords.
        assert_eq!(radial_hotkey_digit(KEY_DIGIT_1, 0, RADIAL_HOTKEYS_ALL), 1);
        assert_eq!(radial_hotkey_digit(KEY_DIGIT_9, 0, RADIAL_HOTKEYS_ALL), 9);
        assert_eq!(radial_hotkey_digit(KEY_KP_1, 0, RADIAL_HOTKEYS_ALL), 1);
        assert_eq!(radial_hotkey_digit(KEY_KP_9, 0, RADIAL_HOTKEYS_NUMPAD), 9);
        assert_eq!(radial_hotkey_digit(KEY_DIGIT_1, 0, RADIAL_HOTKEYS_NUMPAD), 0);
        assert_eq!(radial_hotkey_digit(KEY_KP_1, 0, RADIAL_HOTKEYS_OFF), 0);
        assert_eq!(radial_hotkey_digit(KEY_DIGIT_1, MOD_CTRL, RADIAL_HOTKEYS_ALL), 0);
        assert_eq!(radial_hotkey_digit(KEY_DIGIT_1, MOD_ALT, RADIAL_HOTKEYS_ALL), 0);
        assert_eq!(radial_hotkey_digit(b'w' as u32, 0, RADIAL_HOTKEYS_ALL), 0);
        assert_eq!(radial_hotkey_digit(b'i' as u32, 0, RADIAL_HOTKEYS_ALL), 0);
        assert_eq!(radial_hotkey_digit(0x4000_0051, 0, RADIAL_HOTKEYS_ALL), 0);
        assert_eq!(radial_hotkey_row(1, 0, 3), 0);
        assert_eq!(radial_hotkey_row(1, 1, 3), 1);
        assert_eq!(radial_hotkey_row(3, 1, 3), -1);
        assert_eq!(radial_row_hotkey_digit(0, 1), 0);
        assert_eq!(radial_row_hotkey_digit(1, 1), 1);
        assert_eq!(radial_row_hotkey_digit(9, 1), 9);
        assert_eq!(radial_row_hotkey_digit(10, 1), 0);
    }
}
