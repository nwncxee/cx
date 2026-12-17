//! Pure-Rust adaptive NUI window hydration gate and Stage 2 loading overlay capture.
//!
//! Hooks into `cx_windows`'s `NuiJsonWindowCtor` / `NuiJsonWindowUpdate` and `hit_test`'s
//! `NuiJsonWindowRender` so no duplicate funchook trampolines are installed.
//!
//! Lifecycle:
//! - `on_ctor`: scans the window's JSON (`root` and `title`) for unique `{"bind": "..."}` names
//!   and detects transparent/borderless/no-input HUD overlays. Static windows (zero content binds)
//!   and headless CX policy windows (`pending_open == 0`) are ignored with zero overhead.
//! - `on_update_before` / `on_update_after`: hashes each incoming `BindUpdate::name` from
//!   `m_bindupdate_ingest` before `JsonWindow::Update` drains it, advances [`HydrationSlot`], and
//!   holds `m_closed = 1` during Stage 1 (`Holding`) while `JsonWindow::Update` and `OnOpened`
//!   still run normally. On transition to Stage 2 (`Loading`) or `Ready`, `m_closed` is restored
//!   to `0` once (never reopening a window closed by the user).
//! - `on_render`: during Stage 2 (`Loading`), records the active `nk_panel`'s inner clip rect for
//!   the current `nk_context.seq` and suppresses `JsonWindow::Render` so half-loaded widgets
//!   neither render nor accept stray clicks.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;

use cx_core::nui::hydration::{
    HydrationPhase, HydrationSlot, LoadingRect, MAX_LOADING_RECTS, MAX_TRACKED_WINDOWS,
    STALE_WINDOW_MS, fnv1a64, valid_loading_rect,
};

use crate::engine::builds;
use crate::engine::engine_gen::LayoutId;
use crate::engine::engine_gen::views::{NkContext, NkPanel, NkWindow, Nui__JSON__JsonWindow};
use crate::platform::clock;
use crate::platform::sdl;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;

use super::cx_windows::{native_abi, scan_window_hydration, std_string_slice, walk_bind_queue};

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_LOADER: KnobRef = KnobRef::new(b"nui.loader");

/// Action `on_update_after` must apply to `Nui::Window::m_closed` once `JsonWindow::Update` returns.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    None,
    HoldClosed,
    ReleaseOpen,
}

struct TrackedWindow {
    slot: HydrationSlot,
    label: String,
    groups: u32,
}

struct HydrationState {
    windows: BTreeMap<isize, TrackedWindow>,
    sweep_at_ms: u64,
    frame_seq: u32,
    loading_rects: [LoadingRect; MAX_LOADING_RECTS],
    loading_count: usize,
    held_total: u64,
    overlay_total: u64,
}

impl HydrationState {
    const fn new() -> Self {
        Self {
            windows: BTreeMap::new(),
            sweep_at_ms: 0,
            frame_seq: 0,
            loading_rects: [LoadingRect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                elapsed_ms: 0,
            }; MAX_LOADING_RECTS],
            loading_count: 0,
            held_total: 0,
            overlay_total: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<HydrationState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<HydrationState> {
    STATE.get_or_init(|| SpinMutex::new(HydrationState::new()))
}

#[inline]
fn is_enabled() -> bool {
    K_ENABLED.bool_or(true) && K_LOADER.bool_or(true)
}

fn sweep_stale(st: &mut HydrationState, now_ms: u64, force: bool) {
    if !force && now_ms < st.sweep_at_ms {
        return;
    }
    st.sweep_at_ms = now_ms.saturating_add(1000);
    st.windows
        .retain(|_, tw| now_ms.saturating_sub(tw.slot.last_seen_ms) <= STALE_WINDOW_MS);
}

fn read_window_label(win: Nui__JSON__JsonWindow, abi: cx_core::nui::cx_windows::StdAbiLayout) -> String {
    let name_ptr = win.window_name_ptr() as isize;
    let Some(bytes) = (unsafe { std_string_slice(name_ptr, abi) }) else {
        return String::from("<unnamed>");
    };
    let take = bytes.len().min(48);
    let mut s = String::with_capacity(take);
    for &b in &bytes[..take] {
        if (0x20..=0x7e).contains(&b) {
            s.push(b as char);
        }
    }
    if s.is_empty() {
        String::from("<unnamed>")
    } else {
        s
    }
}

/// Called from `cx_windows::on_ctor` right after `JsonWindow::JsonWindow` and `cx_windows::open_window`.
///
/// # Safety
/// `self_ptr` must point to a freshly constructed `Nui::JSON::JsonWindow`.
pub unsafe fn on_ctor(self_ptr: isize) {
    if self_ptr == 0 || !is_enabled() {
        return;
    }
    if !builds::require_classes(&["Nui::JSON::JsonWindow", "Nui::JSON::BindUpdate"]) {
        return;
    }
    let win = Nui__JSON__JsonWindow::new(self_ptr);
    // Headless CX policy windows clear pending_open and set closed=1 in open_window; never track them.
    if unsafe { win.pending_open() } == 0 {
        return;
    }
    let json_ptr = win.window_json_ptr() as isize;
    let abi = native_abi();
    let label = read_window_label(win, abi);
    let scan = unsafe { scan_window_hydration(json_ptr, abi) };
    if scan.declared.is_empty() && !scan.declared_overflow {
        crate::runtime::log::global_info(&format!(
            "NuiHydration: win=\"{}\" skipped (declared=0, groups={}, hud={})",
            label, scan.groups, scan.is_hud
        ));
        return;
    }

    let now = clock::monotonic_ms();
    let mut st = state_lock().lock();
    sweep_stale(&mut st, now, true);
    st.windows.remove(&self_ptr);
    if st.windows.len() >= MAX_TRACKED_WINDOWS {
        return;
    }
    st.windows.insert(
        self_ptr,
        TrackedWindow {
            slot: HydrationSlot::new(scan.declared, scan.declared_overflow, scan.is_hud, now),
            label,
            groups: scan.groups,
        },
    );
}

/// Called from `cx_windows::on_update` immediately before the original `JsonWindow::Update` drains
/// `m_bindupdate_ingest`.
///
/// # Safety
/// `self_ptr` must point to a live `Nui::JSON::JsonWindow`.
pub unsafe fn on_update_before(self_ptr: isize) -> UpdateAction {
    if self_ptr == 0 {
        return UpdateAction::None;
    }
    let enabled = is_enabled();
    let now = clock::monotonic_ms();

    let mut settle_log: Option<String> = None;
    let action = {
        let mut st = state_lock().lock();
        if st.windows.is_empty() {
            return UpdateAction::None;
        }
        sweep_stale(&mut st, now, false);
        let Some(tw) = st.windows.get_mut(&self_ptr) else {
            return UpdateAction::None;
        };

        let win = Nui__JSON__JsonWindow::new(self_ptr);
        let closed_now = unsafe { win.closed() } != 0;

        // If the user closed the window while we were in Stage 2 (Loading), drop tracking immediately.
        if tw.slot.started && !tw.slot.holding_closed && closed_now {
            if let Some(done) = st.windows.remove(&self_ptr) {
                let total_ms = now.saturating_sub(done.slot.opened_ms);
                settle_log = Some(format!(
                    "NuiHydration: win=\"{}\" -> user_closed in {}ms (declared={}, overflow={}, groups={}, hud={}, binds={}, matched={}/{}, overlay_frames={})",
                    done.label,
                    total_ms,
                    done.slot.declared.len(),
                    done.slot.declared_overflow,
                    done.groups,
                    done.slot.is_hud,
                    done.slot.received_any,
                    done.slot.received_declared.len(),
                    done.slot.declared.len(),
                    done.slot.overlay_frames,
                ));
            }
            UpdateAction::None
        } else if !tw.slot.started && closed_now {
            // Never touch a headless or already-closed window on its first Update tick.
            st.windows.remove(&self_ptr);
            UpdateAction::None
        } else {
            let q = win.bind_ingest_ptr() as isize;
            let stride = builds::offset(LayoutId::NuiBindUpdateStride);
            let name_off = builds::offset(LayoutId::NuiBindUpdateName);
            let json_off = builds::offset(LayoutId::NuiBindUpdateJson);
            let abi = native_abi();
            unsafe {
                walk_bind_queue(
                    q,
                    stride,
                    name_off,
                    json_off,
                    cfg!(target_os = "windows"),
                    |name_ptr, _json_ptr| {
                        if let Some(bytes) = std_string_slice(name_ptr, abi) {
                            tw.slot.record_bind(fnv1a64(bytes), now);
                        }
                    },
                );
            }

            let prev_phase = tw.slot.phase;
            let was_holding_closed = tw.slot.holding_closed;
            let first_tick = !tw.slot.started;
            let phase = tw.slot.step(now, enabled);

            match phase {
                HydrationPhase::Holding => {
                    tw.slot.holding_closed = true;
                    if first_tick {
                        st.held_total = st.held_total.saturating_add(1);
                    }
                    UpdateAction::HoldClosed
                }
                HydrationPhase::Loading => {
                    tw.slot.holding_closed = false;
                    if prev_phase != HydrationPhase::Loading {
                        st.overlay_total = st.overlay_total.saturating_add(1);
                    }
                    if was_holding_closed {
                        UpdateAction::ReleaseOpen
                    } else {
                        UpdateAction::None
                    }
                }
                HydrationPhase::Ready => {
                    if let Some(done) = st.windows.remove(&self_ptr) {
                        let total_ms = now.saturating_sub(done.slot.opened_ms);
                        let stage2_ms = if done.slot.loading_started_ms > 0 {
                            now.saturating_sub(done.slot.loading_started_ms)
                        } else {
                            0
                        };
                        settle_log = Some(format!(
                            "NuiHydration: win=\"{}\" -> {} in {}ms (stage2={}ms, declared={}, overflow={}, groups={}, hud={}, binds={}, matched={}/{}, overlay_frames={})",
                            done.label,
                            done.slot.settle_reason.as_str(),
                            total_ms,
                            stage2_ms,
                            done.slot.declared.len(),
                            done.slot.declared_overflow,
                            done.groups,
                            done.slot.is_hud,
                            done.slot.received_any,
                            done.slot.received_declared.len(),
                            done.slot.declared.len(),
                            done.slot.overlay_frames,
                        ));
                    }
                    if was_holding_closed {
                        UpdateAction::ReleaseOpen
                    } else {
                        UpdateAction::None
                    }
                }
            }
        }
    };
    if let Some(msg) = settle_log {
        crate::runtime::log::global_info(&msg);
    }
    action
}

/// Apply the Stage 1 `m_closed` transition after `JsonWindow::Update` finishes ingesting binds.
///
/// # Safety
/// `self_ptr` must point to the same live `Nui::JSON::JsonWindow` passed to [`on_update_before`].
pub unsafe fn on_update_after(self_ptr: isize, action: UpdateAction) {
    if self_ptr == 0 {
        return;
    }
    let win = Nui__JSON__JsonWindow::new(self_ptr);
    match action {
        UpdateAction::None => {}
        UpdateAction::HoldClosed => unsafe { win.set_closed(1) },
        UpdateAction::ReleaseOpen => unsafe { win.set_closed(0) },
    }
}

/// Called from `hit_test::on_window_render`. Returns `true` when `self_ptr` is in Stage 2
/// (`Loading`) and the caller should skip `JsonWindow::Render` while the unified loading overlay
/// covers its content region.
///
/// # Safety
/// Must be called inside `Nui::JSON::JsonWindow::Render` between `nk_begin_titled` and `nk_end`.
pub unsafe fn on_render(self_ptr: isize) -> bool {
    if self_ptr == 0 || !is_enabled() {
        return false;
    }
    let now = clock::monotonic_ms();
    let mut st = state_lock().lock();
    let Some(tw) = st.windows.get_mut(&self_ptr) else {
        return false;
    };
    if tw.slot.phase != HydrationPhase::Loading {
        return false;
    }
    let elapsed_ms = tw.slot.loading_elapsed_ms(now);
    tw.slot.overlay_frames = tw.slot.overlay_frames.saturating_add(1);

    if builds::require_classes(&["NkContext", "NkWindow", "NkPanel"]) {
        let ctx = sdl::nuklear_ctx();
        if ctx != 0 {
            let c = NkContext::new(ctx);
            let seq = unsafe { c.seq() };
            if st.frame_seq != seq {
                st.frame_seq = seq;
                st.loading_count = 0;
            }
            let nk_win = unsafe { c.current() };
            if nk_win != 0 && st.loading_count < MAX_LOADING_RECTS {
                let panel = unsafe { NkWindow::new(nk_win).layout() };
                if panel != 0 {
                    let p = NkPanel::new(panel);
                    let clip = p.clip_ptr();
                    let (mut x, mut y, mut w, mut h) = unsafe {
                        (*clip, *clip.add(1), *clip.add(2), *clip.add(3))
                    };
                    if !valid_loading_rect(x, y, w, h) {
                        let b = p.bounds_ptr();
                        unsafe {
                            x = *b;
                            y = *b.add(1);
                            w = *b.add(2);
                            h = *b.add(3);
                        }
                    }
                    if valid_loading_rect(x, y, w, h) {
                        let idx = st.loading_count;
                        st.loading_rects[idx] = LoadingRect {
                            x,
                            y,
                            w,
                            h,
                            elapsed_ms,
                        };
                        st.loading_count = idx + 1;
                    }
                }
            }
        }
    }

    true
}

/// Copy the current frame's Stage 2 loading content rectangles into `out`; returns count written.
///
/// Returns `0` immediately if `nk_context.seq` has moved past the last captured frame (preventing
/// any stale 1-frame ghost overlay when a window finishes loading or closes).
///
/// # Safety
/// `out` must be valid for `cap` writes.
pub unsafe fn loading_rects(out: *mut LoadingRect, cap: usize) -> usize {
    if out.is_null() || cap == 0 || !is_enabled() {
        return 0;
    }
    if !builds::require_classes(&["NkContext"]) {
        return 0;
    }
    let ctx = sdl::nuklear_ctx();
    if ctx == 0 {
        return 0;
    }
    let seq = unsafe { NkContext::new(ctx).seq() };
    let st = state_lock().lock();
    if st.frame_seq != seq || st.loading_count == 0 {
        return 0;
    }
    let n = st.loading_count.min(cap);
    unsafe {
        core::ptr::copy_nonoverlapping(st.loading_rects.as_ptr(), out, n);
    }
    n
}

/// Diagnostic counters `(active_windows, held_total, overlay_total)` for `/nui`.
pub fn status() -> (usize, u64, u64) {
    let st = state_lock().lock();
    (st.windows.len(), st.held_total, st.overlay_total)
}
