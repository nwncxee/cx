//! Live host state & runtime closures for Phase 15 Slice 6 (`service_closure_p15`):
//! - `FpsOverlayHost`: rolling frame-time accumulator + ring buffer (`FpsOverlayService.cs`)
//! - `StreamingBarHost`: backlog hysteresis & fill tracker (`StreamingBarService.cs`)
//! - `HeldImageHost`: overlay/drag transition & probe runtime (`HeldImageService.cs`)
//! - `NuiItemsRustService`: live `RustService` tracking item menu / item drag surface readiness
//!   and press routing (`NuiItemsService.cs`)
//! - `MapClosureHost`: per-`CGuiInGame` disabled-panel target set and server clock anchor
//!   (`MapModel.cs`, `MapPolicy.cs`)
//! - `SpellbookClosureHost`: per-character sorted exclusion set store (`SpellbookStore.cs`)

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use cx_core::framework::service_closure::{
    FpsAccumulator, FpsSampleRing, HELD_ST_IDLE, MAP_OBJECT_INVALID, StreamingBarF32,
    fps_accum_step, held_overlay_transition, map_infer_server_clock, nui_items_route_press,
    nui_items_surface_mask, spell_decode_exclusions, spell_encode_exclusions,
    streaming_bar_fill_f32, streaming_bar_step_f32,
};

use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ---------------------------------------------------------------------------
// 1. FpsOverlay host runtime
// ---------------------------------------------------------------------------

struct FpsHostState {
    acc: FpsAccumulator,
    ring: FpsSampleRing,
    last_ts: i64,
}

impl FpsHostState {
    const fn new() -> Self {
        Self {
            acc: FpsAccumulator {
                sum_ticks: 0,
                max_ticks: 0,
                last_sum_ticks: 0,
                last_max_ticks: 0,
                n: 0,
                last_n: 0,
                has_sample: 0,
                _pad: [0; 7],
            },
            ring: FpsSampleRing {
                samples: [0u64; cx_core::framework::service_closure::FPS_RING_CAP],
                head: 0,
                len: 0,
            },
            last_ts: 0,
        }
    }
}

static FPS_HOST: LazyGlobal<SpinMutex<FpsHostState>> = LazyGlobal::new();

#[inline]
fn fps_host() -> &'static SpinMutex<FpsHostState> {
    FPS_HOST.get_or_init(|| SpinMutex::new(FpsHostState::new()))
}

/// Reset the live FPS overlay accumulators (called on visibility change or hide).
pub fn fps_reset() {
    let mut g = fps_host().lock();
    *g = FpsHostState::new();
}

/// Record a monotonic timestamp tick and return `Some((fps, avg_ms, max_ms))` every 30 frames.
pub fn fps_tick(now_ticks: i64, freq: i64) -> Option<(f32, f32, f32)> {
    let mut g = fps_host().lock();
    let prev = g.last_ts;
    g.last_ts = now_ticks;
    if prev == 0 || freq <= 0 {
        return None;
    }
    let dt = (now_ticks - prev).max(0);
    let dt_us = ((dt as i128 * 1_000_000) / (freq as i128)).clamp(0, u64::MAX as i128) as u64;
    g.ring.push(dt_us);
    if fps_accum_step(&mut g.acc, dt) {
        let inv_freq_ms = 1000.0 / (freq as f64);
        let avg_ms = ((g.acc.last_sum_ticks as f64) * inv_freq_ms / (g.acc.last_n as f64)) as f32;
        let fps = if avg_ms > 0.0001 { 1000.0 / avg_ms } else { 0.0 };
        let max_ms = ((g.acc.last_max_ticks as f64) * inv_freq_ms) as f32;
        Some((fps, avg_ms, max_ms))
    } else {
        None
    }
}

/// Return current rolling sample count in the FPS ring.
pub fn fps_ring_len() -> usize {
    fps_host().lock().ring.len
}

// ---------------------------------------------------------------------------
// 2. StreamingBar host runtime
// ---------------------------------------------------------------------------

static STREAMING_BAR: LazyGlobal<SpinMutex<StreamingBarF32>> = LazyGlobal::new();

#[inline]
fn streaming_bar() -> &'static SpinMutex<StreamingBarF32> {
    STREAMING_BAR.get_or_init(|| SpinMutex::new(StreamingBarF32::default()))
}

pub fn streaming_bar_reset() {
    *streaming_bar().lock() = StreamingBarF32::default();
}

/// Advance the live streaming bar state and return `(visible, peak, fill)`.
pub fn streaming_bar_advance(dt: f32, pending: i32) -> (bool, i32, f32) {
    let mut g = streaming_bar().lock();
    streaming_bar_step_f32(&mut g, dt, pending);
    let fill = streaming_bar_fill_f32(g.peak, pending);
    (g.visible != 0, g.peak, fill)
}

// ---------------------------------------------------------------------------
// 3. HeldImage & NuiItems host runtime
// ---------------------------------------------------------------------------

static HELD_OVERLAY_STATE: AtomicU8 = AtomicU8::new(HELD_ST_IDLE);
static NUI_ITEMS_MENU_ARMED: AtomicBool = AtomicBool::new(false);
static NUI_ITEMS_DRAG_ARMED: AtomicBool = AtomicBool::new(false);

/// Advance the host held-image overlay state machine.
pub fn held_host_transition(event: u8, enabled: bool) -> u8 {
    let cur = HELD_OVERLAY_STATE.load(Ordering::Acquire);
    let next = held_overlay_transition(cur, event, enabled);
    HELD_OVERLAY_STATE.store(next, Ordering::Release);
    next
}

/// Current host held-image overlay state (`HELD_ST_*`).
#[inline]
pub fn held_host_state() -> u8 {
    HELD_OVERLAY_STATE.load(Ordering::Acquire)
}

/// Reset host held-image overlay state to `HELD_ST_IDLE`.
#[inline]
pub fn held_host_reset() {
    HELD_OVERLAY_STATE.store(HELD_ST_IDLE, Ordering::Release);
}

/// Live `RustService` for `managed/Services/NuiItems/NuiItemsService.cs`.
pub struct NuiItemsRustService {
    pub menu_armed: bool,
    pub drag_armed: bool,
}

impl Default for NuiItemsRustService {
    fn default() -> Self {
        Self {
            menu_armed: true,
            drag_armed: true,
        }
    }
}

impl RustService for NuiItemsRustService {
    fn name(&self) -> &'static str {
        "NuiItemsService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        NUI_ITEMS_MENU_ARMED.store(self.menu_armed, Ordering::Release);
        NUI_ITEMS_DRAG_ARMED.store(self.drag_armed, Ordering::Release);
        ctx.log.info("NuiItemsService: Rust host runtime armed");
        Ok(())
    }
}

/// Query active NUI items surface bitmask (bit 0 = menu, bit 1 = drag).
#[inline]
pub fn nui_items_active_mask(nui_enabled: bool) -> u8 {
    nui_items_surface_mask(
        nui_enabled,
        NUI_ITEMS_MENU_ARMED.load(Ordering::Acquire),
        NUI_ITEMS_DRAG_ARMED.load(Ordering::Acquire),
    )
}

/// Route a NUI left press through the Verus-verified press gate.
#[inline]
pub fn nui_items_route_host_press(
    ready: bool,
    picks_count: i32,
    nui_enabled: bool,
    held_enabled: bool,
    drag_owns: bool,
    has_pick: bool,
) -> u8 {
    nui_items_route_press(ready, picks_count, nui_enabled, held_enabled, drag_owns, has_pick)
}

// ---------------------------------------------------------------------------
// 4. Map host closure (disabled-panel tracker + server clock sync)
// ---------------------------------------------------------------------------

/// Owned per-`MapModel` disabled-panel tracker (`DisableGuiPanel(2, target)`).
pub struct MapDisabledTracker {
    gui_ptr: isize,
    global_disabled: bool,
    areas: Vec<u32>,
}

impl MapDisabledTracker {
    pub fn new() -> Self {
        Self {
            gui_ptr: 0,
            global_disabled: false,
            areas: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.gui_ptr = 0;
        self.global_disabled = false;
        self.areas.clear();
    }

    pub fn sync_gui(&mut self, gui_ptr: isize) {
        if gui_ptr != 0 && self.gui_ptr != 0 && gui_ptr != self.gui_ptr {
            self.gui_ptr = gui_ptr;
            self.global_disabled = false;
            self.areas.clear();
        }
    }

    pub fn set_disabled(&mut self, gui_ptr: isize, target: u32, disabled: bool) {
        if gui_ptr != 0 && gui_ptr != self.gui_ptr {
            self.gui_ptr = gui_ptr;
            self.global_disabled = false;
            self.areas.clear();
        }
        if target == MAP_OBJECT_INVALID {
            self.global_disabled = disabled;
            return;
        }
        if disabled {
            if !self.areas.contains(&target) {
                self.areas.push(target);
            }
        } else {
            self.areas.retain(|&id| id != target);
        }
    }

    pub fn is_disabled(&self, area_id: u32) -> bool {
        self.global_disabled || (area_id != 0 && self.areas.contains(&area_id))
    }
}

impl Default for MapDisabledTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Host server clock sync anchor (`map.time`).
struct MapClockAnchor {
    has_time: bool,
    base_sec: f64,
    anchor_mono: f64,
    timescale: f64,
}

impl MapClockAnchor {
    const fn empty() -> Self {
        Self {
            has_time: false,
            base_sec: 0.0,
            anchor_mono: 0.0,
            timescale: 1.0,
        }
    }
}

static MAP_CLOCK: LazyGlobal<SpinMutex<MapClockAnchor>> = LazyGlobal::new();

#[inline]
fn map_clock() -> &'static SpinMutex<MapClockAnchor> {
    MAP_CLOCK.get_or_init(|| SpinMutex::new(MapClockAnchor::empty()))
}

pub fn map_clock_set(base_sec: f64, anchor_mono: f64, timescale: f64) {
    let mut g = map_clock().lock();
    g.has_time = true;
    g.base_sec = base_sec;
    g.anchor_mono = anchor_mono;
    g.timescale = timescale;
}

pub fn map_clock_clear() {
    *map_clock().lock() = MapClockAnchor::empty();
}

pub fn map_clock_query(now_mono: f64) -> Option<(u8, u8)> {
    let g = map_clock().lock();
    if !g.has_time {
        return None;
    }
    Some(map_infer_server_clock(
        g.base_sec,
        g.anchor_mono,
        g.timescale,
        now_mono,
    ))
}

// ---------------------------------------------------------------------------
// 5. Spellbook host closure (per-character exclusion list codec/cache)
// ---------------------------------------------------------------------------

struct SpellExclusionHost {
    ids: Vec<u32>,
}

static SPELL_EXCLUSIONS: LazyGlobal<SpinMutex<SpellExclusionHost>> = LazyGlobal::new();

#[inline]
fn spell_exclusions() -> &'static SpinMutex<SpellExclusionHost> {
    SPELL_EXCLUSIONS.get_or_init(|| SpinMutex::new(SpellExclusionHost { ids: Vec::new() }))
}

/// Parse CSV exclusions into host sorted cache and return count.
pub fn spell_exclusions_load_csv(csv: &[u8]) -> usize {
    let mut buf = [0u32; 512];
    let n = spell_decode_exclusions(csv, &mut buf);
    let mut g = spell_exclusions().lock();
    g.ids.clear();
    g.ids.extend_from_slice(&buf[..n]);
    n
}

/// Format host sorted exclusions as CSV.
pub fn spell_exclusions_save_csv() -> Vec<u8> {
    let g = spell_exclusions().lock();
    spell_encode_exclusions(&g.ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;
    use cx_core::framework::service_closure::{
        HELD_EV_CANCEL_PICK, HELD_EV_CARRY, HELD_EV_POLICY_SET, HELD_EV_PUT_DOWN,
        HELD_ST_CARRIED_DRAG, HELD_ST_SERVER, NUI_PRESS_EMIT_PICK,
    };

    #[test]
    fn host_closures_work_end_to_end() {
        fps_reset();
        let freq = 1_000_000i64;
        let mut t = 1_000_000i64;
        assert!(fps_tick(t, freq).is_none());
        let mut got = None;
        for _ in 0..30 {
            t += 16_000;
            got = fps_tick(t, freq);
        }
        let (fps, avg_ms, max_ms) = got.expect("30 frames emit sample");
        assert!((avg_ms - 16.0).abs() < 0.05);
        assert!((fps - 62.5).abs() < 0.5);
        assert!((max_ms - 16.0).abs() < 0.05);
        assert_eq!(fps_ring_len(), 30);

        streaming_bar_reset();
        for _ in 0..4 {
            let _ = streaming_bar_advance(0.1, 40);
        }
        let (vis, pk, fill) = streaming_bar_advance(0.1, 10);
        assert!(vis && pk == 40 && (fill - 0.75).abs() < 1e-4);

        held_host_reset();
        assert_eq!(held_host_transition(HELD_EV_POLICY_SET, true), HELD_ST_SERVER);
        assert_eq!(held_host_transition(HELD_EV_CANCEL_PICK, true), HELD_ST_SERVER);
        assert_eq!(held_host_transition(HELD_EV_CARRY, true), HELD_ST_CARRIED_DRAG);
        assert_eq!(held_host_transition(HELD_EV_PUT_DOWN, true), HELD_ST_IDLE);
        assert_eq!(held_host_state(), HELD_ST_IDLE);

        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut svc = NuiItemsRustService::default();
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert_eq!(nui_items_active_mask(true), 3);
        assert_eq!(nui_items_route_host_press(true, 1, true, true, false, true), NUI_PRESS_EMIT_PICK);

        let mut tracker = MapDisabledTracker::new();
        tracker.set_disabled(0x1000, 101, true);
        assert!(tracker.is_disabled(101) && !tracker.is_disabled(102));
        tracker.set_disabled(0x1000, MAP_OBJECT_INVALID, true);
        assert!(tracker.is_disabled(102));
        tracker.set_disabled(0x1000, MAP_OBJECT_INVALID, false);
        assert!(!tracker.is_disabled(102) && tracker.is_disabled(101));
        tracker.sync_gui(0x2000);
        assert!(!tracker.is_disabled(101));

        map_clock_set(23.0 * 3600.0 + 50.0 * 60.0, 100.0, 60.0);
        assert_eq!(map_clock_query(115.0), Some((0, 5)));
        map_clock_clear();
        assert_eq!(map_clock_query(115.0), None);

        assert_eq!(spell_exclusions_load_csv(b"90, 12, 90, 4"), 3);
        assert_eq!(spell_exclusions_save_csv(), b"4,12,90");
    }
}
