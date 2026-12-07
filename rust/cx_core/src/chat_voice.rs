//! Pure-Rust voice command menu panel layout, fade, scroll, and pointer interaction
//! (`managed/Services/Chat/Core/VoicePanel.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const PAD: f32 = 6.0;
pub const KEY_GAP: f32 = 8.0;
pub const MIN_W: f32 = 180.0;
pub const EDGE_W: f32 = 6.0;
pub const FADE_IN_MS: f32 = 180.0;
pub const FADE_OUT_MS: f32 = 140.0;
pub const SHARE: f32 = 0.8;
pub const DIM_A: f32 = 0.5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEP_MS: i64 = 250;

/// Clamp fade step duration to `[0, MAX_STEP_MS]`; returns `0` when unprimed (`last < 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dt =>
    ensures
        0 <= dt <= MAX_STEP_MS,
        last < 0 ==> dt == 0,
))]
pub const fn clamp_step_dt(last: i64, now_ms: i64) -> i64 {
    if last < 0 || now_ms <= last {
        return 0;
    }
    let diff = now_ms - last;
    if diff > MAX_STEP_MS {
        MAX_STEP_MS
    } else {
        diff
    }
}

/// Bounds-check a computed row index against `count`, returning `-1` when out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || (0 <= r && (r as usize) < count),
))]
pub const fn row_index_in_bounds(i: i32, count: usize) -> i32 {
    if i >= 0 && (i as usize) < count {
        i
    } else {
        -1
    }
}

/// Snapshot of `VoicePanelCore` layout & interaction state for C# rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VoicePanelSnapshot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub alpha: f32,
    pub line_h: f32,
    pub key_w: f32,
    pub text_w: f32,
    pub scroll: f32,
    pub title_h: f32,
    pub band_top: f32,
    pub rows_top: f32,
    pub rows_left: f32,
    pub chat_x: f32,
    pub chat_y: f32,
    pub chat_w: f32,
    pub chat_h: f32,
    pub hover: i32,
    pub dragging: u8,
    pub resizing: u8,
    pub open: u8,
    pub hidden: u8,
    pub floating: u8,
}

/// Outcome of `VoicePanelCore::press`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VoicePressResult {
    pub handled: u8,
    pub select_row: i32,
}

/// Outcome of `VoicePanelCore::release`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VoiceReleaseResult {
    pub handled: u8,
    pub emit_resized: u8,
    pub emit_placed: u8,
    pub resized_w: f32,
    pub placed_x: f32,
    pub placed_y: f32,
    pub placed_bottom: f32,
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ceil_f32(x: f32) -> f32 {
    if !x.is_finite() || x >= 8_388_608.0 || x <= -8_388_608.0 {
        return x;
    }
    let trunc = (x as i32) as f32;
    if x > trunc { trunc + 1.0 } else { trunc }
}

/// IEEE-754 round-half-to-even matching .NET `MathF.Round(float)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn round_f32(x: f32) -> f32 {
    if !x.is_finite() || x >= 8_388_608.0 || x <= -8_388_608.0 {
        return x;
    }
    let trunc_i = x as i32;
    let trunc = trunc_i as f32;
    let frac = x - trunc;
    if frac > 0.5 {
        (trunc_i + 1) as f32
    } else if frac < -0.5 {
        (trunc_i - 1) as f32
    } else if frac == 0.5 {
        if (trunc_i & 1) != 0 {
            (trunc_i + 1) as f32
        } else {
            trunc
        }
    } else if frac == -0.5 {
        if (trunc_i & 1) != 0 {
            (trunc_i - 1) as f32
        } else {
            trunc
        }
    } else {
        trunc
    }
}

/// Pure-Rust state machine for `VoicePanel`.
#[derive(Clone, Debug)]
pub struct VoicePanelCore {
    pub open: bool,
    pub hidden: bool,
    pub floating: bool,
    pub entry_count: usize,
    pub alpha: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub hover: i32,
    pub dragging: bool,
    pub resizing: bool,
    line_h: f32,
    key_w: f32,
    text_w: f32,
    dx: f32,
    dy: f32,
    vp_w: f32,
    vp_h: f32,
    fit: f32,
    want: f32,
    scroll: f32,
    mx: f32,
    my: f32,
    chat_x: f32,
    chat_y: f32,
    chat_w: f32,
    chat_h: f32,
    last_ms: i64,
}

impl Default for VoicePanelCore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl VoicePanelCore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            open: false,
            hidden: false,
            floating: false,
            entry_count: 0,
            alpha: 0.0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            hover: -1,
            dragging: false,
            resizing: false,
            line_h: 20.0,
            key_w: 0.0,
            text_w: 0.0,
            dx: 0.0,
            dy: 0.0,
            vp_w: 0.0,
            vp_h: 0.0,
            fit: 0.0,
            want: 0.0,
            scroll: 0.0,
            mx: 0.0,
            my: 0.0,
            chat_x: 0.0,
            chat_y: 0.0,
            chat_w: 0.0,
            chat_h: 0.0,
            last_ms: -1,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn show(&mut self, entry_count: usize) {
        self.entry_count = entry_count;
        self.hover = -1;
        self.scroll = 0.0;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cancel_grab(&mut self) {
        self.dragging = false;
        self.resizing = false;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn title_h(&self) -> f32 {
        if self.floating {
            self.line_h + 2.0 * PAD
        } else {
            0.0
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn rows_h(&self) -> f32 {
        (self.entry_count as f32) * self.line_h
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn band_top(&self) -> f32 {
        self.y + self.title_h() + PAD
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn rows_top(&self) -> f32 {
        let rh = self.rows_h();
        if self.floating || rh > self.h - 2.0 * PAD {
            self.band_top() - self.scroll
        } else {
            self.y + round_f32((self.h - rh) / 2.0)
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn rows_left(&self) -> f32 {
        if self.floating {
            self.x + PAD
        } else {
            self.x + PAD.max(round_f32((self.w - self.key_w - KEY_GAP - self.text_w) / 2.0))
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn step(&mut self, now_ms: i64) {
        let dt = clamp_step_dt(self.last_ms, now_ms);
        self.last_ms = now_ms;
        if !self.open || self.hidden {
            self.cancel_grab();
        }
        if self.hidden {
            self.alpha = 0.0;
            return;
        }
        let goal = if self.open { 1.0f32 } else { 0.0f32 };
        if goal > self.alpha {
            self.alpha = goal.min(self.alpha + (dt as f32) / FADE_IN_MS);
        } else {
            self.alpha = goal.max(self.alpha - (dt as f32) / FADE_OUT_MS);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn layout(
        &mut self,
        line_h: f32,
        key_w: f32,
        text_w: f32,
        title_w: f32,
        chat_x: f32,
        chat_y: f32,
        chat_w: f32,
        chat_h: f32,
        has_spot: bool,
        spot_x: f32,
        spot_y: f32,
        spot_bottom: f32,
        user_w: f32,
        grow_up: bool,
        vp_w: f32,
        vp_h: f32,
    ) {
        self.line_h = line_h;
        self.key_w = key_w;
        self.text_w = text_w;
        self.vp_w = vp_w;
        self.vp_h = vp_h;
        self.chat_x = chat_x;
        self.chat_y = chat_y;
        self.chat_w = chat_w;
        self.chat_h = chat_h;

        let need = self.title_h() + 2.0 * PAD + self.rows_h();
        let tw = if self.floating { title_w } else { 0.0 };
        self.fit = MIN_W.max(ceil_f32(2.0 * PAD + self.key_w + KEY_GAP + self.text_w.max(tw)));

        if !self.floating {
            self.w = self.fit.max(round_f32(chat_w * SHARE));
            self.h = self.fit_height(need.max(round_f32(chat_h * SHARE)));
            self.x = round_f32(chat_x + (chat_w - self.w) / 2.0);
            self.y = round_f32(chat_y + (chat_h - self.h) / 2.0);
            self.clamp();
            return;
        }

        self.h = self.fit_height(need);
        self.w = self.fit.max(if self.resizing { self.want } else { user_w });
        if self.dragging || self.resizing {
            self.clamp();
            return;
        }
        if has_spot {
            self.x = spot_x;
            self.y = if grow_up { spot_bottom - self.h } else { spot_y };
        } else {
            self.x = round_f32((vp_w - self.w) / 2.0);
            self.y = round_f32((vp_h - self.h) / 2.0);
        }
        self.clamp();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn fit_height(&mut self, mut h: f32) -> f32 {
        if self.vp_h > 0.0 {
            h = h.min(self.vp_h);
        }
        let max_scroll = (self.rows_h() - (h - self.title_h() - 2.0 * PAD)).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        h
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn clamp(&mut self) {
        if self.vp_w <= 0.0 || self.vp_h <= 0.0 {
            return;
        }
        self.x = self.x.clamp(0.0, (self.vp_w - self.w).max(0.0));
        self.y = self.y.clamp(0.0, (self.vp_h - self.h).max(0.0));
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn hit(&self, x: f32, y: f32) -> bool {
        self.open
            && self.alpha > 0.0
            && x >= self.x
            && x < self.x + self.w
            && y >= self.y
            && y < self.y + self.h
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn row_at(&self, y: f32) -> i32 {
        let top = self.rows_top();
        if y < top || y < self.band_top() || y >= self.y + self.h - PAD || self.line_h <= 0.0 {
            return -1;
        }
        let i = ((y - top) / self.line_h) as i32;
        row_index_in_bounds(i, self.entry_count)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn press(&mut self, x: f32, y: f32) -> VoicePressResult {
        if !self.hit(x, y) {
            return VoicePressResult {
                handled: 0,
                select_row: -1,
            };
        }
        if self.floating && y < self.y + self.title_h() {
            self.dragging = true;
            self.dx = x - self.x;
            self.dy = y - self.y;
            return VoicePressResult {
                handled: 1,
                select_row: -1,
            };
        }
        if self.floating && x >= self.x + self.w - EDGE_W {
            self.resizing = true;
            self.dx = x - (self.x + self.w);
            self.want = self.w;
            return VoicePressResult {
                handled: 1,
                select_row: -1,
            };
        }
        let row = self.row_at(y);
        VoicePressResult {
            handled: 1,
            select_row: row,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        self.mx = x;
        self.my = y;
        if self.dragging {
            self.x = x - self.dx;
            self.y = y - self.dy;
            self.clamp();
            return true;
        }
        if self.resizing {
            let max_w = self.fit.max(self.vp_w - self.x);
            self.want = (x - self.dx - self.x).clamp(self.fit, max_w);
            self.w = self.want;
            return true;
        }
        let h = self.hit(x, y);
        self.hover = if h { self.row_at(y) } else { -1 };
        h
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn wheel(&mut self, dy: i32) -> bool {
        if !self.hit(self.mx, self.my) {
            return false;
        }
        let max_scroll = (self.rows_h() - (self.h - self.title_h() - 2.0 * PAD)).max(0.0);
        self.scroll = (self.scroll - (dy as f32) * self.line_h).clamp(0.0, max_scroll);
        self.hover = self.row_at(self.my);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn release(&mut self, x: f32, y: f32) -> VoiceReleaseResult {
        if self.resizing {
            self.resizing = false;
            return VoiceReleaseResult {
                handled: 1,
                emit_resized: 1,
                emit_placed: 1,
                resized_w: self.want,
                placed_x: self.x,
                placed_y: self.y,
                placed_bottom: self.y + self.h,
            };
        }
        if !self.dragging {
            return VoiceReleaseResult {
                handled: u8::from(self.hit(x, y)),
                ..VoiceReleaseResult::default()
            };
        }
        self.dragging = false;
        VoiceReleaseResult {
            handled: 1,
            emit_resized: 0,
            emit_placed: 1,
            resized_w: 0.0,
            placed_x: self.x,
            placed_y: self.y,
            placed_bottom: self.y + self.h,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn snapshot(&self) -> VoicePanelSnapshot {
        VoicePanelSnapshot {
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
            alpha: self.alpha,
            line_h: self.line_h,
            key_w: self.key_w,
            text_w: self.text_w,
            scroll: self.scroll,
            title_h: self.title_h(),
            band_top: self.band_top(),
            rows_top: self.rows_top(),
            rows_left: self.rows_left(),
            chat_x: self.chat_x,
            chat_y: self.chat_y,
            chat_w: self.chat_w,
            chat_h: self.chat_h,
            hover: self.hover,
            dragging: u8::from(self.dragging),
            resizing: u8::from(self.resizing),
            open: u8::from(self.open),
            hidden: u8::from(self.hidden),
            floating: u8::from(self.floating),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_and_clamping() {
        let mut p = VoicePanelCore::new();
        p.open = true;
        p.step(1000);
        assert_eq!(p.alpha, 0.0);
        p.step(1090);
        assert!((p.alpha - 0.5).abs() < 1e-4);
        p.step(1180);
        assert_eq!(p.alpha, 1.0);
        p.hidden = true;
        p.step(1200);
        assert_eq!(p.alpha, 0.0);
        p.hidden = false;
        p.open = false;
        p.step(1300);
        assert_eq!(p.alpha, 0.0);
    }

    #[test]
    fn overlay_and_floating_layout_and_pointer() {
        let mut p = VoicePanelCore::new();
        p.open = true;
        p.show(3);
        p.step(0);
        p.step(200);
        p.layout(
            20.0, 16.0, 120.0, 100.0, 50.0, 60.0, 500.0, 300.0, false, 0.0, 0.0, 0.0, 0.0, false,
            1280.0, 720.0,
        );
        assert_eq!(p.w, 400.0);
        assert_eq!(p.h, 240.0);
        assert!(p.hit(p.x + 10.0, p.y + 10.0));

        p.floating = true;
        p.layout(
            20.0, 16.0, 120.0, 100.0, 50.0, 60.0, 500.0, 300.0, true, 100.0, 200.0, 300.0, 220.0,
            true, 1280.0, 720.0,
        );
        assert_eq!(p.x, 100.0);
        assert_eq!(p.y + p.h, 300.0);

        let press = p.press(p.x + 10.0, p.y + 5.0);
        assert_eq!(press.handled, 1);
        assert!(p.dragging);
        assert!(p.motion(p.x + 30.0, p.y + 25.0));
        let rel = p.release(p.x + 30.0, p.y + 25.0);
        assert_eq!(rel.emit_placed, 1);
        assert!(!p.dragging);
    }
}
