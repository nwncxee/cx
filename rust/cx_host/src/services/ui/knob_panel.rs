//! Host-side live service state for the Settings Panel (`KnobPanelService`), wiring
//! `cx_core::knob_panel_core` directly to Phase 12's lock-free `crate::knobs` scalar store.

use cx_core::ui::knob_panel::{
    ALLOY_STATE_ACTIVE, ALLOY_STATE_OFF, alloy_disabled_for_rows, alloy_ui_state,
    service_left_surface, service_visible as core_service_visible,
};

use crate::engine::engine_gen::fns;
use crate::runtime::knobs::{KnobRef, get_boot_bits, get_live_bits, read_bool, read_bool_boot};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Lock-free cached references into `crate::knobs` for the knobs read directly by the settings panel.
static ALLOY_ENABLED: KnobRef = KnobRef::new(b"alloy.enabled");
static SETTINGS_SCALE: KnobRef = KnobRef::new(b"ui.settingsscale");
static SETTINGS_OPACITY: KnobRef = KnobRef::new(b"ui.settingsopacity");

#[derive(Clone, Copy, Debug)]
struct KnobPanelHostState {
    was_in_module: bool,
    was_at_menu: bool,
    face_px: f32,
    small_px: f32,
    atlas_epoch: i32,
}

impl Default for KnobPanelHostState {
    fn default() -> Self {
        Self {
            was_in_module: false,
            was_at_menu: false,
            face_px: 0.0,
            small_px: 0.0,
            atlas_epoch: -1,
        }
    }
}

static HOST_STATE: LazyGlobal<SpinMutex<KnobPanelHostState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<KnobPanelHostState> {
    HOST_STATE.get_or_init(|| SpinMutex::new(KnobPanelHostState::default()))
}

// ---------------------------------------------------------------------------
// Direct `crate::knobs` integration
// ---------------------------------------------------------------------------

/// Read live and boot values of `alloy.enabled` directly from `crate::knobs`, or `None` if unbound.
#[inline]
pub fn alloy_enabled_live_boot() -> Option<(bool, bool)> {
    let slot = ALLOY_ENABLED.slot()?;
    let live = read_bool(slot)?;
    let boot = read_bool_boot(slot)?;
    Some((live, boot))
}

/// Evaluate `AlloyUiState` directly from `crate::knobs` (`alloy.enabled`) plus runtime capability.
#[inline]
pub fn alloy_ui_state_from_store(has_rt: bool, rt_active: bool, rt_incapable: bool) -> u8 {
    match alloy_enabled_live_boot() {
        Some((live, boot)) => {
            let eff_active = if has_rt { rt_active } else { boot };
            alloy_ui_state(true, live, boot, eff_active, has_rt && rt_incapable)
        }
        None => {
            if has_rt {
                alloy_ui_state(false, false, false, rt_active, rt_incapable)
            } else {
                ALLOY_STATE_ACTIVE
            }
        }
    }
}

/// Evaluate whether Alloy-required rows should be greyed directly from `crate::knobs`.
#[inline]
pub fn alloy_disabled_from_store(has_rt: bool, rt_active: bool, rt_incapable: bool) -> bool {
    match alloy_enabled_live_boot() {
        Some((live, boot)) => {
            let eff_active = if has_rt { rt_active } else { boot };
            let st = alloy_ui_state(true, live, boot, eff_active, has_rt && rt_incapable);
            alloy_disabled_for_rows(true, live, st)
        }
        None => false,
    }
}

/// Read `ui.settingsscale` directly from `crate::knobs` (falling back to `fallback` when unbound).
#[inline]
pub fn settings_scale_live(fallback: f32) -> f32 {
    SETTINGS_SCALE.f32_or(fallback)
}

/// Read `ui.settingsopacity` directly from `crate::knobs` (falling back to `fallback` when unbound).
#[inline]
pub fn settings_opacity_live(fallback: f32) -> f32 {
    SETTINGS_OPACITY.f32_or(fallback)
}

/// True when a bound scalar knob slot's live bits differ from its boot bits.
#[inline]
pub fn slot_boot_moved(slot: u16) -> bool {
    match (get_live_bits(slot), get_boot_bits(slot)) {
        (Some(live), Some(boot)) => live != boot,
        _ => false,
    }
}

/// True when any bound boolean gate slot in `slots` is currently false (`KnobPanel.SlotOff`).
#[inline]
pub fn any_slot_off(slots: &[u16]) -> bool {
    for &slot in slots {
        if read_bool(slot) == Some(false) {
            return true;
        }
    }
    false
}

/// Count how many bound Restart-tier scalar knob slots in `slots` have moved away from their boot bits.
#[inline]
pub fn count_restart_pending_slots(slots: &[u16]) -> usize {
    let mut count = 0usize;
    for &slot in slots {
        if slot_boot_moved(slot) {
            count += 1;
        }
    }
    count
}

/// True when any bound boolean strip-gate slot flipped since layout (`live == was_off`).
#[inline]
pub fn strips_stale_slots(slots: &[u16], was_off: &[u8]) -> bool {
    let n = slots.len().min(was_off.len());
    for i in 0..n {
        if let Some(live) = read_bool(slots[i]) {
            if live == (was_off[i] != 0) {
                return true;
            }
        }
    }
    false
}

/// Clear cached `KnobRef` slots (for deterministic tests).
#[inline]
pub fn clear_knob_ref_caches() {
    ALLOY_ENABLED.clear_cache();
    SETTINGS_SCALE.clear_cache();
    SETTINGS_OPACITY.clear_cache();
}

// ---------------------------------------------------------------------------
// `KnobPanelService` lifecycle / surface / face-refit state
// ---------------------------------------------------------------------------

/// Whether the settings panel is allowed to draw and accept input on the current game surface.
#[inline]
pub const fn service_visible(in_game: bool, at_main_menu: bool, options_open: bool) -> bool {
    core_service_visible(in_game, at_main_menu, options_open)
}

/// Advance surface edge tracking for `KnobPanelService.Draw`; returns `true` iff the game left a
/// module or left the main menu since the prior frame.
pub fn service_step_surface(in_module: bool, at_main_menu: bool) -> bool {
    let mut st = state_lock().lock();
    let left = service_left_surface(st.was_in_module, in_module, st.was_at_menu, at_main_menu);
    st.was_in_module = in_module;
    st.was_at_menu = at_main_menu;
    left
}

/// Reset surface edge tracking (used by tests or service teardown).
pub fn service_reset_surface() {
    let mut st = state_lock().lock();
    st.was_in_module = false;
    st.was_at_menu = false;
}

/// Record baked face sizes and atlas epoch after `RequestFaces` or an epoch refresh.
pub fn service_record_faces(body_px: f32, small_px: f32, atlas_epoch: i32) {
    let mut st = state_lock().lock();
    st.face_px = body_px;
    st.small_px = small_px;
    st.atlas_epoch = atlas_epoch;
}

/// Query whether the recorded face sizes or viewport changed enough to trigger `Refit`.
/// Returns `(face_changed, vp_changed)`.
pub fn service_needs_refit(
    vp_w: i32,
    vp_h: i32,
    panel_vp_w: f32,
    panel_vp_h: f32,
    want_body: f32,
    want_small: f32,
) -> (bool, bool) {
    let st = state_lock().lock();
    let face = want_body != st.face_px || want_small != st.small_px;
    let vp = vp_w > 0 && (vp_w != (panel_vp_w as i32) || vp_h != (panel_vp_h as i32));
    (face, vp)
}

/// True when `atlas_epoch` differs from the last recorded epoch.
pub fn service_epoch_stale(atlas_epoch: i32) -> bool {
    let st = state_lock().lock();
    st.atlas_epoch != atlas_epoch
}

/// Update only the recorded atlas epoch.
pub fn service_set_epoch(atlas_epoch: i32) {
    let mut st = state_lock().lock();
    st.atlas_epoch = atlas_epoch;
}

/// Whether SDL key code `sdl_key` is held down right now, read from SDL's live keyboard state: the settings panel's
/// hold-to-peek polls this once a frame to find the release. False when the game window is not focused, when the key
/// is unbound, or when SDL cannot be read, so a peek always ends: a release lost to Alt-Tab or to another window
/// holding the keyboard still reads as up (SDL clears its key state when focus leaves).
pub fn peek_key_down(sdl_key: i32) -> bool {
    if sdl_key <= 0 || !crate::services::ui::ui_input::app_focused() {
        return false;
    }
    let (Some(to_scancode), Some(keyboard_state)) = (fns::sdl_get_scancode_from_key(), fns::sdl_get_keyboard_state()) else {
        return false;
    };
    let scancode = unsafe { to_scancode(sdl_key) };
    let mut len = 0i32;
    let state = unsafe { keyboard_state(&mut len) };
    !state.is_null() && scancode > 0 && scancode < len && unsafe { *state.add(scancode as usize) != 0 }
}

/// Helper returning `ALLOY_STATE_OFF` / `ALLOY_STATE_ACTIVE` for callers without runtime hook.
#[inline]
pub const fn alloy_fallback_state(active: bool) -> u8 {
    if active {
        ALLOY_STATE_ACTIVE
    } else {
        ALLOY_STATE_OFF
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::knobs::{bind_bool, bind_f32, set_live};
    use cx_core::ui::knob_panel::{
        ALLOY_STATE_ACTIVE, ALLOY_STATE_INCAPABLE, ALLOY_STATE_OFF, ALLOY_STATE_PENDING_OFF,
        ALLOY_STATE_PENDING_ON,
    };
    use cx_core::framework::knob_store::encode_bool;

    #[test]
    fn host_knob_store_integration() {
        clear_knob_ref_caches();

        // Bind alloy.enabled, ui.settingsscale, ui.settingsopacity into the live knob store.
        let s_alloy = bind_bool(b"alloy.enabled", true, true).unwrap();
        let _s_scale = bind_f32(b"ui.settingsscale", 1.25, 1.0).unwrap();
        let _s_alpha = bind_f32(b"ui.settingsopacity", 0.85, 0.97).unwrap();

        assert_eq!(alloy_enabled_live_boot(), Some((true, true)));
        assert_eq!(alloy_ui_state_from_store(true, true, false), ALLOY_STATE_ACTIVE);
        assert!(!alloy_disabled_from_store(true, true, false));
        assert!((settings_scale_live(1.0) - 1.25).abs() < 1e-6);
        assert!((settings_opacity_live(1.0) - 0.85).abs() < 1e-6);

        // Toggle alloy.enabled off live -> PendingOff & disabled for rows.
        assert!(set_live(s_alloy, encode_bool(false)));
        assert_eq!(alloy_ui_state_from_store(true, true, false), ALLOY_STATE_PENDING_OFF);
        assert!(alloy_disabled_from_store(true, true, false));
        assert!(slot_boot_moved(s_alloy));

        // Incapable overrides even if live is turned back on.
        assert!(set_live(s_alloy, encode_bool(true)));
        assert_eq!(alloy_ui_state_from_store(true, false, true), ALLOY_STATE_INCAPABLE);
        assert!(alloy_disabled_from_store(true, false, true));

        // Rebind boot=false, live=true -> PendingOn (not disabled for rows).
        let _ = bind_bool(b"alloy.enabled", true, false).unwrap();
        assert_eq!(alloy_ui_state_from_store(false, false, false), ALLOY_STATE_PENDING_ON);
        assert!(!alloy_disabled_from_store(false, false, false));

        // Rebind boot=false, live=false -> Off.
        let _ = bind_bool(b"alloy.enabled", false, false).unwrap();
        assert_eq!(alloy_ui_state_from_store(false, false, false), ALLOY_STATE_OFF);
        assert!(alloy_disabled_from_store(false, false, false));

        // Gate and restart-pending slot helpers backed by crate::knobs.
        let g1 = bind_bool(b"kp_test.gate1", true, true).unwrap();
        let g2 = bind_bool(b"kp_test.gate2", false, true).unwrap();
        assert!(any_slot_off(&[g1, g2]));
        assert_eq!(count_restart_pending_slots(&[g1, g2]), 1);
        assert!(!strips_stale_slots(&[g1, g2], &[0, 1]));
        assert!(strips_stale_slots(&[g1, g2], &[1, 1]));
    }

    #[test]
    fn host_service_surface_and_refit_state() {
        assert!(service_visible(true, false, false));
        assert!(service_visible(false, true, false));
        assert!(service_visible(false, false, true));
        assert!(!service_visible(false, false, false));

        service_reset_surface();
        assert!(!service_step_surface(true, false));
        assert!(!service_step_surface(true, false));
        // Leaving module triggers edge.
        assert!(service_step_surface(false, false));
        assert!(!service_step_surface(false, true));
        // Leaving main menu triggers edge.
        assert!(service_step_surface(false, false));

        service_record_faces(20.0, 16.0, 3);
        assert!(!service_epoch_stale(3));
        assert!(service_epoch_stale(4));
        assert_eq!(service_needs_refit(1280, 720, 1280.0, 720.0, 20.0, 16.0), (false, false));
        assert_eq!(service_needs_refit(1920, 1080, 1280.0, 720.0, 20.0, 16.0), (false, true));
        assert_eq!(service_needs_refit(1280, 720, 1280.0, 720.0, 24.0, 19.0), (true, false));
    }
}
