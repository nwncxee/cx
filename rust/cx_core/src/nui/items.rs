//! Verus-verified NUI item drag state machine, item-menu validation & colour parsing,
//! and `nui_skin.tml` default font parser
//! (`managed/Services/NuiItems/ItemDragModel.cs`, `ItemDragService.cs`, `ItemMenuModel.cs`,
//! `NuiSkinFont.cs`, `NuiSkinFont.Load.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Default drag slop in unscaled pixels (`ItemDragModel.DefaultSlopPx`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFAULT_SLOP_PX: i32 = 4;

/// Drag outcome tags mirroring `DragOutcomeKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_CLICK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_DROP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUTCOME_CANCEL: u8 = 3;

/// Item menu limits (`ItemMenuModel`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MENU_ROWS: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LABEL_CHARS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ICON_CHARS: usize = 16;

/// Maximum accepted row height / layout unit (`ItemMenuModel.MaxRowHeight`).
pub const MAX_ROW_HEIGHT: f32 = 128.0;

/// Capacity of parsed skin-font resref output buffer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SKIN_RESREF_CAP: usize = 64;

/// Pure drag-gesture state machine (`ItemDragModel` core).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DragStateMachine {
    pub slop_px: i32,
    pub press_x: i32,
    pub press_y: i32,
    pub armed: u8,
    pub dragging: u8,
    pub _pad: [u8; 2],
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExDragStateMachine(DragStateMachine);

} // verus!

impl Default for DragStateMachine {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new(DEFAULT_SLOP_PX)
    }
}

impl DragStateMachine {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new(slop_px: i32) -> Self {
        Self {
            slop_px,
            press_x: 0,
            press_y: 0,
            armed: 0,
            dragging: 0,
            _pad: [0; 2],
        }
    }

    /// Arm a press at `(x, y)` if `has_id` is true.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == has_id,
            final(self).armed == if has_id { 1u8 } else { 0u8 },
            final(self).dragging == 0u8,
            final(self).press_x == x,
            final(self).press_y == y,
            final(self).slop_px == old(self).slop_px,
    ))]
    pub fn press(&mut self, has_id: bool, x: i32, y: i32) -> bool {
        self.armed = if has_id { 1 } else { 0 };
        self.dragging = 0;
        self.press_x = x;
        self.press_y = y;
        has_id
    }

    /// Advance pointer motion; returns `true` on the single transition from armed -> dragging.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            (old(self).armed == 0 || old(self).dragging != 0) ==> (!r && final(self).dragging == old(self).dragging),
            r ==> (old(self).armed != 0 && old(self).dragging == 0 && final(self).dragging == 1),
            final(self).armed == old(self).armed,
            final(self).press_x == old(self).press_x,
            final(self).press_y == old(self).press_y,
            final(self).slop_px == old(self).slop_px,
    ))]
    pub fn motion(&mut self, x: i32, y: i32) -> bool {
        if self.armed == 0 || self.dragging != 0 {
            return false;
        }
        let dx: i64 = (x as i64) - (self.press_x as i64);
        let dy: i64 = (y as i64) - (self.press_y as i64);
        let adx: i64 = if dx < 0 { -dx } else { dx };
        let ady: i64 = if dy < 0 { -dy } else { dy };
        let slop: i64 = self.slop_px as i64;
        if adx < slop && ady < slop {
            return false;
        }
        self.dragging = 1;
        true
    }

    /// Release the gesture over an optional element (`has_over_id`); clears `armed` and `dragging`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).armed == 0,
            final(self).dragging == 0,
            old(self).armed == 0 ==> r == OUTCOME_NONE,
            (old(self).armed != 0 && old(self).dragging == 0) ==> r == OUTCOME_CLICK,
            (old(self).armed != 0 && old(self).dragging != 0 && !has_over_id) ==> r == OUTCOME_CANCEL,
            (old(self).armed != 0 && old(self).dragging != 0 && has_over_id) ==> r == OUTCOME_DROP,
    ))]
    pub fn release(&mut self, has_over_id: bool) -> u8 {
        if self.armed == 0 {
            self.dragging = 0;
            return OUTCOME_NONE;
        }
        let was_drag = self.dragging != 0;
        self.armed = 0;
        self.dragging = 0;
        if !was_drag {
            OUTCOME_CLICK
        } else if !has_over_id {
            OUTCOME_CANCEL
        } else {
            OUTCOME_DROP
        }
    }

    /// Cancel an in-flight gesture; clears `armed` and `dragging`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).armed == 0,
            final(self).dragging == 0,
            old(self).armed == 0 ==> r == OUTCOME_NONE,
            old(self).armed != 0 ==> r == OUTCOME_CANCEL,
    ))]
    pub fn cancel(&mut self) -> u8 {
        if self.armed == 0 {
            self.dragging = 0;
            return OUTCOME_NONE;
        }
        self.armed = 0;
        self.dragging = 0;
        OUTCOME_CANCEL
    }
}

/// True when the drag capability can be advertised (`ItemDragService.Live`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (hit_armed && nui_enabled && drag_enabled),
))]
pub const fn drag_live(hit_armed: bool, nui_enabled: bool, drag_enabled: bool) -> bool {
    hit_armed && nui_enabled && drag_enabled
}

/// Convert one ASCII hex digit to `0..=15`, or `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || (0 <= r <= 15),
        (b'0' <= b <= b'9') ==> r == (b - b'0') as i32,
        (b'a' <= b <= b'f') ==> r == (b - b'a' + 10) as i32,
        (b'A' <= b <= b'F') ==> r == (b - b'A' + 10) as i32,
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

/// Parse `#RRGGBB` (opaque, alpha `0xFF`) or `#RRGGBBAA` into packed `0xRRGGBBAA` (`ItemMenuModel.TryColour`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (s@.len() != 7 && s@.len() != 9) ==> r.is_none(),
        (s@.len() > 0 && s@[0] != b'#') ==> r.is_none(),
        (s@.len() == 7 && r.is_some()) ==> ((r.unwrap() % 256) == 255),
))]
pub fn try_parse_colour(s: &[u8]) -> Option<u32> {
    let n = s.len();
    if (n != 7 && n != 9) || s[0] != b'#' {
        return None;
    }
    let mut val: u64 = 0;
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == s@.len(),
                n == 7 || n == 9,
                1 <= i <= n,
                (i == 1) ==> (val == 0),
                (i == 2) ==> (val <= 0xFu64),
                (i == 3) ==> (val <= 0xFFu64),
                (i == 4) ==> (val <= 0xFFFu64),
                (i == 5) ==> (val <= 0xFFFFu64),
                (i == 6) ==> (val <= 0xF_FFFFu64),
                (i == 7) ==> (val <= 0xFF_FFFFu64),
                (i == 8) ==> (val <= 0xFFF_FFFFu64),
                (i == 9) ==> (val <= 0xFFFF_FFFFu64),
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = hex_nibble(s[i]);
        if d < 0 {
            return None;
        }
        val = val * 16 + (d as u64);
        i += 1;
    }
    if n == 7 {
        Some((val * 256 + 255) as u32)
    } else {
        Some(val as u32)
    }
}

/// Resolve the open pixel for an item menu (`ItemMenuModel.At`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        at_pointer ==> (r.0 == ptr_x && r.1 == ptr_y),
        !at_pointer ==> (r.0 == x && r.1 == y),
))]
pub const fn open_point(at_pointer: bool, x: i32, y: i32, ptr_x: i32, ptr_y: i32) -> (i32, i32) {
    if at_pointer { (ptr_x, ptr_y) } else { (x, y) }
}

/// True when inserting or replacing a row stays within `MAX_MENU_ROWS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (current_count < MAX_MENU_ROWS || already_exists),
))]
pub const fn row_limit_ok(current_count: i32, already_exists: bool) -> bool {
    current_count < MAX_MENU_ROWS || already_exists
}

/// True when `h` is a valid positive row height (`0 < h <= MAX_ROW_HEIGHT`, not NaN).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn row_height_valid(h: f32) -> bool {
    h > 0.0 && h <= MAX_ROW_HEIGHT
}

/// True when `u` is a valid non-negative layout unit (`0 <= u <= MAX_ROW_HEIGHT`, not NaN).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn layout_unit_valid(u: f32) -> bool {
    u >= 0.0 && u <= MAX_ROW_HEIGHT
}

/// Parsed first `[[fonts]]` entry of `nui_skin.tml`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SkinFontInfo {
    pub font_size: f32,
    pub spacing_h: f32,
    pub resref_len: u32,
    pub font_ok: u8,
    pub has_any: u8,
    pub pixel_snap: u8,
    pub _pad: u8,
    pub resref: [u8; SKIN_RESREF_CAP],
}

impl Default for SkinFontInfo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            font_size: 0.0,
            spacing_h: 0.0,
            resref_len: 0,
            font_ok: 0,
            has_any: 0,
            pixel_snap: 0,
            _pad: 0,
            resref: [0; SKIN_RESREF_CAP],
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some(&first) = s.first() {
        if first.is_ascii_whitespace() {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = s.last() {
        if last.is_ascii_whitespace() {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_f32_ascii(b: &[u8]) -> Option<f32> {
    core::str::from_utf8(b)
        .ok()?
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Parse the first `[[fonts]]` section of `nui_skin.tml`, extracting lowercase `resref`,
/// `font_size`, `spacing_h`, and `pixel_snap` (`NuiSkinFont.Parse` + `NuiSkinFont.Text`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_skin_font(skin: &[u8]) -> SkinFontInfo {
    let mut info = SkinFontInfo::default();
    let mut in_first = false;
    let mut sized_ok = true;

    for raw in skin.split(|&b| b == b'\n') {
        let line = trim_ascii(raw);
        if line.starts_with(b"[") {
            if in_first {
                break;
            }
            in_first = line == b"[[fonts]]";
            continue;
        }
        if !in_first {
            continue;
        }
        let Some(eq) = line.iter().position(|&b| b == b'=') else {
            continue;
        };
        let key = trim_ascii(&line[..eq]);
        let val = trim_ascii(&line[eq + 1..]);
        info.has_any = 1;
        if key == b"resref" {
            let mut v = val;
            while v.first() == Some(&b'"') {
                v = &v[1..];
            }
            while v.last() == Some(&b'"') {
                v = &v[..v.len() - 1];
            }
            let n = v.len().min(SKIN_RESREF_CAP);
            for (dst, &src) in info.resref[..n].iter_mut().zip(&v[..n]) {
                *dst = src.to_ascii_lowercase();
            }
            info.resref_len = n as u32;
        } else if key == b"font_size" {
            match parse_f32_ascii(val) {
                Some(px) => {
                    info.font_size = px;
                    sized_ok = true;
                }
                None => {
                    info.font_size = 0.0;
                    sized_ok = false;
                }
            }
        } else if key == b"spacing_h" {
            info.spacing_h = parse_f32_ascii(val).unwrap_or(0.0);
        } else if key == b"pixel_snap" {
            info.pixel_snap = u8::from(val == b"true");
        }
    }

    if sized_ok && info.resref_len > 0 && info.font_size > 0.0 {
        info.font_ok = 1;
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_state_machine_transitions() {
        let mut sm = DragStateMachine::default();
        assert!(!sm.press(false, 10, 20));
        assert_eq!(sm.release(true), OUTCOME_NONE);
        assert_eq!(sm.cancel(), OUTCOME_NONE);

        assert!(sm.press(true, 10, 20));
        assert!(!sm.motion(13, 23));
        assert_eq!(sm.release(true), OUTCOME_CLICK);
        assert_eq!(sm.armed, 0);

        assert!(sm.press(true, 10, 20));
        assert!(sm.motion(14, 20));
        assert!(!sm.motion(30, 30));
        assert_eq!(sm.release(true), OUTCOME_DROP);

        assert!(sm.press(true, 10, 20));
        assert!(sm.motion(10, 24));
        assert_eq!(sm.release(false), OUTCOME_CANCEL);

        assert!(sm.press(true, 10, 20));
        assert_eq!(sm.cancel(), OUTCOME_CANCEL);
        assert_eq!(sm.release(true), OUTCOME_NONE);

        assert!(drag_live(true, true, true));
        assert!(!drag_live(false, true, true));
    }

    #[test]
    fn menu_colours_limits_and_skin_font_parser() {
        assert_eq!(try_parse_colour(b"#112233"), Some(0x1122_33FF));
        assert_eq!(try_parse_colour(b"#11223344"), Some(0x1122_3344));
        assert_eq!(try_parse_colour(b"#abcdef"), Some(0xABCD_EFFF));
        assert_eq!(try_parse_colour(b"112233"), None);
        assert_eq!(try_parse_colour(b"#12345"), None);
        assert_eq!(try_parse_colour(b"#12345g"), None);

        assert_eq!(open_point(true, 1, 2, 30, 40), (30, 40));
        assert_eq!(open_point(false, 1, 2, 30, 40), (1, 2));
        assert!(row_limit_ok(63, false));
        assert!(!row_limit_ok(64, false));
        assert!(row_limit_ok(64, true));
        assert!(row_height_valid(24.0));
        assert!(!row_height_valid(0.0));
        assert!(!row_height_valid(129.0));
        assert!(layout_unit_valid(0.0));
        assert!(!layout_unit_valid(-1.0));

        let skin = b"[other]\nresref = \"wrong\"\n[[fonts]]\nresref = \"MyFont\"\nfont_size = 15.5\nspacing_h = -1.25\npixel_snap = true\n[[fonts]]\nresref = \"second\"\nfont_size = 99\n";
        let info = parse_skin_font(skin);
        assert_eq!(info.font_ok, 1);
        assert_eq!(info.has_any, 1);
        assert_eq!(info.pixel_snap, 1);
        assert_eq!(&info.resref[..info.resref_len as usize], b"myfont");
        assert!((info.font_size - 15.5).abs() < 1e-6);
        assert!((info.spacing_h - (-1.25)).abs() < 1e-6);

        let bad = b"[[fonts]]\nresref = \"f\"\nfont_size = nope\n";
        let binfo = parse_skin_font(bad);
        assert_eq!(binfo.font_ok, 0);
        assert_eq!(binfo.has_any, 1);

        let nonfinite = b"[[fonts]]\nresref = \"f\"\nfont_size = inf\nspacing_h = 2.5\nspacing_h = NaN\n";
        let nfinfo = parse_skin_font(nonfinite);
        assert_eq!(nfinfo.font_ok, 0);
        assert_eq!(nfinfo.font_size, 0.0);
        assert_eq!(nfinfo.spacing_h, 0.0);
    }
}
