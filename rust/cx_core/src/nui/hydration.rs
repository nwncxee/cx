//! Adaptive NUI window hydration gate and unified loading overlay layout planner.
//!
//! Server-built NUI windows arrive as `NuiCreate` (layout JSON with zero bind values) followed by
//! separate `NuiSetBind` messages throttled behind `CNetLayerWindow`'s 16-frame sliding window.
//! With CX's fast Kiwi layout solver, the window opens immediately on the frame `NuiCreate` lands,
//! before those bind packets arrive.
//!
//! This module implements a two-stage window-level hydration state machine:
//! - Stage 1 (`Holding`): brief non-blocking reveal hold (`<= HOLD_MAX_MS`) while `JsonWindow::Update`
//!   ingests incoming bind packets. Most windows finish within 1-2 RTTs and appear fully populated on
//!   their very first visible frame.
//! - Stage 2 (`Loading`): if binds are still streaming past `HOLD_MAX_MS`, the window opens with its
//!   native frame/title and renders a single consistent loading placeholder over its content region
//!   until binds complete, go quiet for `QUIET_AFTER_BIND_MS`, or reach `HARD_CAP_MS`.
//!
//! Transparent/borderless/no-input HUD overlays (`is_hud = true`) use a shorter Stage 1 hold and
//! never enter Stage 2, so floating HUD widgets never flash a loading box.

use alloc::collections::BTreeSet;

use crate::math::scalar::{clamp_f32, max_f32, min_f32, round_ties_even_f32};

/// Maximum Stage 1 reveal hold for framed windows before switching to the Stage 2 loading overlay.
pub const HOLD_MAX_MS: u64 = 200;
/// Shorter Stage 1 hold for transparent/borderless/no-input HUD overlays (never enter Stage 2).
pub const HUD_HOLD_MAX_MS: u64 = 140;
/// Quiet period after the most recent bind update before declaring a partial-bind burst settled.
pub const QUIET_AFTER_BIND_MS: u64 = 250;
/// Minimum declared content binds needed before showing a Stage 2 loading overlay when 0 binds arrived.
pub const MIN_BINDS_FOR_OVERLAY: usize = 3;
/// Base no-bind cap (ms) for small multi-bind windows before scaling with declared bind count.
pub const NO_BIND_BASE_CAP_MS: u64 = 1000;
/// Additional no-bind wait (ms) granted per declared content bind to cover fragmented `SetBind` reassembly.
pub const NO_BIND_PER_BIND_MS: u64 = 30;
/// Absolute upper bound on holding/loading any window, guaranteeing no window can ever stall.
pub const HARD_CAP_MS: u64 = 10_000;
/// Evict tracked windows that have not ticked `Update` for this long.
pub const STALE_WINDOW_MS: u64 = 20_000;
/// Maximum simultaneously tracked windows.
pub const MAX_TRACKED_WINDOWS: usize = 64;
/// Maximum unique bind hashes tracked per window; beyond this we settle by quiet-window / hard-cap.
pub const MAX_DECLARED_BINDS: usize = 1024;
/// Maximum JSON tree nodes visited when scanning a window for declared binds.
pub const HYDRATION_SCAN_MAX_NODES: i32 = 250_000;
/// Maximum simultaneous Stage 2 loading rectangles exported to the overlay renderer per frame.
pub const MAX_LOADING_RECTS: usize = 16;
/// Maximum flat fill rectangles emitted for one loading window overlay.
pub const MAX_OVERLAY_FILLS: usize = 48;

/// Adaptive no-bind timeout scaled by declared bind count.
///
/// NWN:EE packs all `NuiSetBind` updates from one server tick into a single message fragmented over
/// `CNetLayerWindow`'s 16-frame sliding window. While those UDP fragments are in flight, the client
/// observes `0` binds until the final fragment arrives and delivers all binds in one frame. Small
/// windows fail fast (~1.1s); large windows (hundreds of binds) wait up to [`HARD_CAP_MS`].
#[inline]
pub const fn no_bind_cap_ms(declared_len: usize, declared_overflow: bool) -> u64 {
    if declared_overflow {
        return HARD_CAP_MS;
    }
    let scaled = NO_BIND_BASE_CAP_MS.saturating_add((declared_len as u64).saturating_mul(NO_BIND_PER_BIND_MS));
    if scaled > HARD_CAP_MS { HARD_CAP_MS } else { scaled }
}

const FADE_IN_MS: f32 = 100.0;
const SHIMMER_PERIOD_MS: u64 = 1100;
const BASE_BAR_ALPHA: f32 = 0.13;
const HEADER_BAR_ALPHA: f32 = 0.18;
const SHIMMER_ADD_ALPHA: f32 = 0.14;
const DOT_BASE_ALPHA: f32 = 0.22;
const DOT_PULSE_ADD_ALPHA: f32 = 0.28;

/// FNV-1a 64-bit hash for allocation-free bind name matching on hot `Update()` ticks.
#[inline]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Lifecycle phase of a newly opened `JsonWindow`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HydrationPhase {
    /// Stage 1: hidden while initial bind burst arrives (`Update` + `OnOpened` still run).
    Holding = 0,
    /// Stage 2: native window frame shown with a unified loading overlay over its content region.
    Loading = 1,
    /// Fully revealed; engine renders the real layout normally.
    Ready = 2,
}

/// Why a tracked window transitioned to [`HydrationPhase::Ready`].
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SettleReason {
    None = 0,
    Static = 1,
    AllBinds = 2,
    QuietAfterBind = 3,
    SmallNoBind = 4,
    NoBindCap = 5,
    HardCap = 6,
    HudCap = 7,
    Disabled = 8,
}

impl SettleReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Static => "static",
            Self::AllBinds => "all_binds",
            Self::QuietAfterBind => "quiet",
            Self::SmallNoBind => "small_no_bind",
            Self::NoBindCap => "no_bind_cap",
            Self::HardCap => "hard_cap",
            Self::HudCap => "hud_cap",
            Self::Disabled => "disabled",
        }
    }
}

/// Per-window hydration tracker.
#[derive(Clone, Debug)]
pub struct HydrationSlot {
    pub phase: HydrationPhase,
    pub settle_reason: SettleReason,
    pub is_hud: bool,
    pub declared_overflow: bool,
    pub declared: BTreeSet<u64>,
    pub received_declared: BTreeSet<u64>,
    pub received_any: u32,
    pub overlay_frames: u32,
    pub started: bool,
    pub opened_ms: u64,
    pub loading_started_ms: u64,
    pub last_bind_ms: u64,
    pub last_seen_ms: u64,
    /// Whether CX currently holds `m_closed = 1` for Stage 1 and must clear it on exit.
    pub holding_closed: bool,
}

impl HydrationSlot {
    /// Create a new tracker from the content bind hashes declared in `window_json`.
    pub fn new(declared: BTreeSet<u64>, declared_overflow: bool, is_hud: bool, now_ms: u64) -> Self {
        let is_static = declared.is_empty() && !declared_overflow;
        Self {
            phase: if is_static { HydrationPhase::Ready } else { HydrationPhase::Holding },
            settle_reason: if is_static { SettleReason::Static } else { SettleReason::None },
            is_hud,
            declared_overflow,
            declared,
            received_declared: BTreeSet::new(),
            received_any: 0,
            overlay_frames: 0,
            started: false,
            opened_ms: now_ms,
            loading_started_ms: 0,
            last_bind_ms: 0,
            last_seen_ms: now_ms,
            holding_closed: false,
        }
    }

    /// Record a `BindUpdate` seen in `m_bindupdate_ingest` before `JsonWindow::Update` drains it.
    pub fn record_bind(&mut self, name_hash: u64, now_ms: u64) {
        self.received_any = self.received_any.saturating_add(1);
        self.last_bind_ms = now_ms;
        if self.declared.contains(&name_hash) {
            self.received_declared.insert(name_hash);
        }
    }

    /// Advance the state machine for the current `Update()` tick at `now_ms`.
    pub fn step(&mut self, now_ms: u64, enabled: bool) -> HydrationPhase {
        self.last_seen_ms = now_ms;
        if !enabled {
            self.phase = HydrationPhase::Ready;
            self.settle_reason = SettleReason::Disabled;
            return self.phase;
        }
        if self.phase == HydrationPhase::Ready {
            return HydrationPhase::Ready;
        }
        if !self.started {
            self.started = true;
            self.opened_ms = now_ms;
        }

        // Purely static windows (no declared content binds) reveal immediately.
        if self.declared.is_empty() && !self.declared_overflow && self.received_any == 0 {
            self.phase = HydrationPhase::Ready;
            self.settle_reason = SettleReason::Static;
            return HydrationPhase::Ready;
        }

        // Fast path: every declared content bind has arrived.
        if !self.declared_overflow
            && !self.declared.is_empty()
            && self.received_declared.len() >= self.declared.len()
        {
            self.phase = HydrationPhase::Ready;
            self.settle_reason = SettleReason::AllBinds;
            return HydrationPhase::Ready;
        }

        let elapsed = now_ms.saturating_sub(self.opened_ms);
        if elapsed >= HARD_CAP_MS {
            self.phase = HydrationPhase::Ready;
            self.settle_reason = SettleReason::HardCap;
            return HydrationPhase::Ready;
        }

        if self.received_any > 0 {
            if now_ms.saturating_sub(self.last_bind_ms) >= QUIET_AFTER_BIND_MS {
                self.phase = HydrationPhase::Ready;
                self.settle_reason = SettleReason::QuietAfterBind;
                return HydrationPhase::Ready;
            }
        } else if self.is_hud {
            if elapsed >= HUD_HOLD_MAX_MS {
                self.phase = HydrationPhase::Ready;
                self.settle_reason = SettleReason::HudCap;
                return HydrationPhase::Ready;
            }
        } else if !self.declared_overflow && self.declared.len() < MIN_BINDS_FOR_OVERLAY {
            if elapsed >= HOLD_MAX_MS {
                self.phase = HydrationPhase::Ready;
                self.settle_reason = SettleReason::SmallNoBind;
                return HydrationPhase::Ready;
            }
        } else if elapsed >= no_bind_cap_ms(self.declared.len(), self.declared_overflow) {
            self.phase = HydrationPhase::Ready;
            self.settle_reason = SettleReason::NoBindCap;
            return HydrationPhase::Ready;
        }

        if self.is_hud {
            if elapsed >= HUD_HOLD_MAX_MS {
                self.phase = HydrationPhase::Ready;
                self.settle_reason = SettleReason::HudCap;
            } else {
                self.phase = HydrationPhase::Holding;
            }
            return self.phase;
        }

        if elapsed < HOLD_MAX_MS {
            self.phase = HydrationPhase::Holding;
        } else {
            if self.phase != HydrationPhase::Loading {
                self.loading_started_ms = now_ms;
            }
            self.phase = HydrationPhase::Loading;
        }
        self.phase
    }

    /// Milliseconds spent in Stage 2 `Loading` (0 if not loading).
    #[inline]
    pub fn loading_elapsed_ms(&self, now_ms: u64) -> u32 {
        if self.phase != HydrationPhase::Loading {
            return 0;
        }
        now_ms.saturating_sub(self.loading_started_ms).min(u32::MAX as u64) as u32
    }
}

/// Content region of one Stage 2 loading window, exported across FFI for overlay rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LoadingRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub elapsed_ms: u32,
}

/// One flat translucent rectangle in the unified loading placeholder plan.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OverlayFill {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub alpha: f32,
}

/// Validate that a captured content rectangle is finite and large enough to paint.
#[inline]
pub fn valid_loading_rect(x: f32, y: f32, w: f32, h: f32) -> bool {
    x.is_finite()
        && y.is_finite()
        && w.is_finite()
        && h.is_finite()
        && w >= 24.0
        && h >= 20.0
        && w <= 16384.0
        && h <= 16384.0
}

/// Plan subtle, uniform placeholder bars (or centered dots for tiny windows) inside `rect`.
///
/// Writes up to `out.len().min(MAX_OVERLAY_FILLS)` rectangles and returns the count written.
/// Every rectangle is clamped strictly inside `rect`.
pub fn plan_loading_overlay(
    rect: &LoadingRect,
    scale: f32,
    animate: bool,
    out: &mut [OverlayFill],
) -> usize {
    if out.is_empty() || !valid_loading_rect(rect.x, rect.y, rect.w, rect.h) {
        return 0;
    }
    let sc = clamp_f32(if scale.is_finite() { scale } else { 1.0 }, 0.75, 3.0);
    let fade = if animate {
        clamp_f32(rect.elapsed_ms as f32 / FADE_IN_MS, 0.0, 1.0)
    } else {
        1.0
    };
    if fade <= 0.005 {
        return 0;
    }

    let pad_x = min_f32(round_ties_even_f32(16.0 * sc), rect.w * 0.18);
    let pad_y = min_f32(round_ties_even_f32(14.0 * sc), rect.h * 0.18);
    let ix0 = round_ties_even_f32(rect.x + pad_x);
    let iy0 = round_ties_even_f32(rect.y + pad_y);
    let ix1 = round_ties_even_f32(rect.x + rect.w - pad_x);
    let iy1 = round_ties_even_f32(rect.y + rect.h - pad_y);
    let iw = ix1 - ix0;
    let ih = iy1 - iy0;
    if iw < 12.0 || ih < 8.0 {
        return 0;
    }

    let cap = out.len().min(MAX_OVERLAY_FILLS);
    let mut n = 0usize;
    let phase = (rect.elapsed_ms as u64 % SHIMMER_PERIOD_MS) as f32 / SHIMMER_PERIOD_MS as f32;

    // Compact windows get three centered indicator dots instead of stacked rows.
    if iw < 84.0 * sc || ih < 52.0 * sc {
        let dot = clamp_f32(round_ties_even_f32(5.0 * sc), 3.0, min_f32(iw * 0.16, ih * 0.45));
        let gap = round_ties_even_f32(dot * 1.3);
        let total_w = dot * 3.0 + gap * 2.0;
        let sx = round_ties_even_f32(ix0 + (iw - total_w) * 0.5);
        let sy = round_ties_even_f32(iy0 + (ih - dot) * 0.5);
        for i in 0..3 {
            if n >= cap {
                break;
            }
            let pulse = if animate {
                let mut d = (phase * 3.0) - i as f32;
                if d < 0.0 {
                    d += 3.0;
                }
                let dist = min_f32(d, 3.0 - d);
                max_f32(0.0, 1.0 - dist * 1.2)
            } else {
                0.35
            };
            let x0 = sx + i as f32 * (dot + gap);
            out[n] = OverlayFill {
                x0,
                y0: sy,
                x1: x0 + dot,
                y1: sy + dot,
                alpha: (DOT_BASE_ALPHA + DOT_PULSE_ADD_ALPHA * pulse) * fade,
            };
            n += 1;
        }
        return n;
    }

    // Normal framed windows: a header bar followed by evenly spaced placeholder rows filling the
    // available content area, with subtle section breaks every 4 content rows and a gentle diagonal
    // shimmer sweep across rows.
    const ROW_WIDTH_FRACS: [f32; 8] = [0.88, 0.72, 0.94, 0.62, 0.84, 0.56, 0.90, 0.68];
    const MAX_ROWS: usize = 20;
    let header_h = round_ties_even_f32(15.0 * sc);
    let row_h = round_ties_even_f32(12.0 * sc);
    let header_gap = round_ties_even_f32(16.0 * sc);
    let row_gap = round_ties_even_f32(12.0 * sc);
    let section_gap = round_ties_even_f32(14.0 * sc);

    let band_w = max_f32(48.0 * sc, iw * 0.28);
    let mut y = iy0;
    for idx in 0..MAX_ROWS {
        let is_header = idx == 0;
        let h = if is_header { header_h } else { row_h };
        // Leave room for both the base bar and optional shimmer highlight when possible.
        if y + h > iy1 || n >= cap {
            break;
        }
        let frac = if is_header {
            0.38
        } else {
            ROW_WIDTH_FRACS[(idx - 1) % ROW_WIDTH_FRACS.len()]
        };
        let bar_w = max_f32(24.0 * sc, round_ties_even_f32(iw * frac));
        let bx0 = ix0;
        let bx1 = min_f32(ix1, ix0 + bar_w);
        let base_a = if is_header { HEADER_BAR_ALPHA } else { BASE_BAR_ALPHA };

        out[n] = OverlayFill {
            x0: bx0,
            y0: y,
            x1: bx1,
            y1: y + h,
            alpha: base_a * fade,
        };
        n += 1;

        if animate && n < cap {
            // Slight per-row phase lag gives a cohesive diagonal wave down tall windows.
            let mut row_phase = phase - (idx as f32) * 0.03;
            if row_phase < 0.0 {
                row_phase += 1.0;
            }
            let band_x0 = ix0 - band_w + row_phase * (iw + band_w * 2.0);
            let band_x1 = band_x0 + band_w;
            let sx0 = max_f32(bx0, band_x0);
            let sx1 = min_f32(bx1, band_x1);
            if sx1 - sx0 >= 2.0 {
                out[n] = OverlayFill {
                    x0: round_ties_even_f32(sx0),
                    y0: y,
                    x1: round_ties_even_f32(sx1),
                    y1: y + h,
                    alpha: SHIMMER_ADD_ALPHA * fade,
                };
                n += 1;
            }
        }

        let extra_section = if !is_header && (idx % 4 == 0) { section_gap } else { 0.0 };
        y += h + if is_header { header_gap } else { row_gap + extra_section };
    }

    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binds(names: &[&str]) -> BTreeSet<u64> {
        names.iter().map(|s| fnv1a64(s.as_bytes())).collect()
    }

    #[test]
    fn static_window_reveals_immediately() {
        let mut s = HydrationSlot::new(BTreeSet::new(), false, false, 100);
        assert_eq!(s.phase, HydrationPhase::Ready);
        assert_eq!(s.step(100, true), HydrationPhase::Ready);
    }

    #[test]
    fn all_binds_received_reveals_within_stage_one() {
        let mut s = HydrationSlot::new(binds(&["a", "b", "c"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"a"), 1040);
        s.record_bind(fnv1a64(b"b"), 1040);
        assert_eq!(s.step(1040, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"c"), 1080);
        assert_eq!(s.step(1080, true), HydrationPhase::Ready);
    }

    #[test]
    fn partial_binds_settle_after_quiet_period() {
        let mut s = HydrationSlot::new(binds(&["title", "body", "err"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"title"), 1020);
        s.record_bind(fnv1a64(b"body"), 1020);
        // Still waiting before quiet period finishes.
        assert_eq!(s.step(1180, true), HydrationPhase::Holding);
        // Past HOLD_MAX_MS -> Loading briefly, then settles at 1020 + QUIET_AFTER_BIND_MS.
        assert_eq!(s.step(1210, true), HydrationPhase::Loading);
        assert_eq!(s.step(1020 + QUIET_AFTER_BIND_MS, true), HydrationPhase::Ready);
        assert_eq!(s.settle_reason, SettleReason::QuietAfterBind);
    }

    #[test]
    fn streaming_burst_enters_stage_two_then_settles() {
        let mut s = HydrationSlot::new(binds(&["a", "b", "c", "d", "err"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"a"), 1080);
        assert_eq!(s.step(1080, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"b"), 1180);
        assert_eq!(s.step(1180, true), HydrationPhase::Holding);
        // Past HOLD_MAX_MS (1200) while still receiving -> Stage 2 Loading.
        assert_eq!(s.step(1210, true), HydrationPhase::Loading);
        assert_eq!(s.loading_elapsed_ms(1260), 50);
        s.record_bind(fnv1a64(b"c"), 1290);
        assert_eq!(s.step(1290, true), HydrationPhase::Loading);
        // Quiet for QUIET_AFTER_BIND_MS -> Ready.
        assert_eq!(s.step(1290 + QUIET_AFTER_BIND_MS, true), HydrationPhase::Ready);
    }

    #[test]
    fn tiny_form_with_zero_binds_skips_stage_two_overlay() {
        let mut s = HydrationSlot::new(binds(&["search_text"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        assert_eq!(s.step(1199, true), HydrationPhase::Holding);
        assert_eq!(s.step(1200, true), HydrationPhase::Ready);
    }

    #[test]
    fn large_window_with_slow_first_bind_shows_overlay_and_scales_no_bind_cap() {
        // 4-bind window gets NO_BIND_BASE_CAP_MS + 4 * NO_BIND_PER_BIND_MS = 1120 ms.
        let mut small_multi = HydrationSlot::new(binds(&["a", "b", "c", "d"]), false, false, 1000);
        let cap4 = no_bind_cap_ms(4, false);
        assert_eq!(cap4, 1120);
        assert_eq!(small_multi.step(1000, true), HydrationPhase::Holding);
        assert_eq!(small_multi.step(1200, true), HydrationPhase::Loading);
        assert_eq!(small_multi.step(1000 + cap4 - 1, true), HydrationPhase::Loading);
        assert_eq!(small_multi.step(1000 + cap4, true), HydrationPhase::Ready);
        assert_eq!(small_multi.settle_reason, SettleReason::NoBindCap);

        // 375-bind window (fragmented single SetBind packet taking ~5s) stays in Stage 2 until
        // binds arrive, rather than timing out at 1.5s.
        let mut huge_binds = BTreeSet::new();
        for i in 0..375u64 {
            huge_binds.insert(i + 1);
        }
        let mut huge = HydrationSlot::new(huge_binds, false, false, 1000);
        assert_eq!(no_bind_cap_ms(375, false), HARD_CAP_MS);
        assert_eq!(huge.step(1000, true), HydrationPhase::Holding);
        assert_eq!(huge.step(6000, true), HydrationPhase::Loading);
        // Once all 375 arrive in one reassembled packet at 6.1s, it reveals immediately.
        for i in 0..375u64 {
            huge.record_bind(i + 1, 6100);
        }
        assert_eq!(huge.step(6100, true), HydrationPhase::Ready);
        assert_eq!(huge.settle_reason, SettleReason::AllBinds);
    }

    #[test]
    fn hud_window_uses_short_hold_and_never_enters_loading_overlay() {
        let mut s = HydrationSlot::new(binds(&["hp", "mp", "xp", "buff"]), false, true, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        s.record_bind(fnv1a64(b"hp"), 1090);
        assert_eq!(s.step(1139, true), HydrationPhase::Holding);
        assert_eq!(s.step(1140, true), HydrationPhase::Ready);
    }

    #[test]
    fn continuous_stream_hits_hard_cap() {
        let mut s = HydrationSlot::new(binds(&["a", "b", "c", "d"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        let mut t = 1100;
        while t < 1000 + HARD_CAP_MS {
            s.record_bind(fnv1a64(b"a"), t);
            let p = s.step(t, true);
            assert_ne!(p, HydrationPhase::Ready);
            t += 100;
        }
        assert_eq!(s.step(1000 + HARD_CAP_MS, true), HydrationPhase::Ready);
    }

    #[test]
    fn disabled_knob_releases_immediately() {
        let mut s = HydrationSlot::new(binds(&["a", "b", "c"]), false, false, 1000);
        assert_eq!(s.step(1000, true), HydrationPhase::Holding);
        assert_eq!(s.step(1010, false), HydrationPhase::Ready);
    }

    #[test]
    fn overlay_plan_stays_inside_rect_for_normal_and_compact_windows() {
        let mut buf = [OverlayFill::default(); MAX_OVERLAY_FILLS];

        let big = LoadingRect { x: 100.0, y: 80.0, w: 500.0, h: 720.0, elapsed_ms: 350 };
        let n_big = plan_loading_overlay(&big, 1.0, true, &mut buf);
        assert!(n_big >= 15);
        for f in &buf[..n_big] {
            assert!(f.x0 >= big.x && f.x1 <= big.x + big.w && f.x1 > f.x0);
            assert!(f.y0 >= big.y && f.y1 <= big.y + big.h && f.y1 > f.y0);
            assert!(f.alpha > 0.0 && f.alpha <= 1.0);
        }

        let small = LoadingRect { x: 20.0, y: 20.0, w: 70.0, h: 40.0, elapsed_ms: 250 };
        let n_small = plan_loading_overlay(&small, 1.0, false, &mut buf);
        assert_eq!(n_small, 3);
        for f in &buf[..n_small] {
            assert!(f.x0 >= small.x && f.x1 <= small.x + small.w);
            assert!(f.y0 >= small.y && f.y1 <= small.y + small.h);
        }

        let n_small_anim = plan_loading_overlay(&small, 1.0, true, &mut buf);
        assert_eq!(n_small_anim, 3);
        for f in &buf[..n_small_anim] {
            assert!(f.alpha > 0.0 && f.alpha <= 1.0);
        }
    }
}
