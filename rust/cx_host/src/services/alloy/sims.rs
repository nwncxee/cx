//! Live pure-Rust `RustService` implementations for Phase 17 Slice 3 (`alloy_sims`):
//! - `BehaviorRustService` (`managed/Alloy/Behavior/BehaviorService.cs`)
//! - `AirAreaRustService` (`managed/Alloy/Air/AirArea.cs`, `managed/Alloy/Air/AirPlaces.cs`)

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::alloy::sims::{
    AIR_PLACE_COUNT, AIR_TOKEN_UNKNOWN, AIR_TOKEN_WINTER, AirAreaEpochState, AirLookResult,
    AirTileSummary, QuatWxyz, Vec2F, Vec3F, air_default_tileset_token, air_epoch_enter,
    air_epoch_reset, air_epoch_state_new, air_is_crypt_tileset, air_parse_place_token,
    air_resolve_look, anim_key_sample, anim_morph_frames, anim_slerp, behavior_clamp,
    behavior_gui_scaled, behavior_lag, behavior_nav_basis, behavior_quat_forward,
    behavior_quat_pitch, behavior_quat_roll, behavior_quat_yaw, behavior_round, behavior_step,
    behavior_viewport_span, behavior_yaw_pitch_roll, behavior_zoom,
};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::AreaLoadAreaFn;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Priority on `AreaLoadArea` chain: outside `TexStream`'s window so tile lookups pass straight through.
pub const AIR_AREA_CHAIN_PRIORITY: i32 = 60;

/// Managed callback invoked after an area load succeeds (`ok != 0 && area_ptr != 0`).
pub type AirAreaEnterCb = unsafe extern "C" fn(area_ptr: isize);

// ===========================================================================
// 1. BehaviorRustService
// ===========================================================================

static BEHAVIOR_INITIALIZED: AtomicBool = AtomicBool::new(false);
static BEHAVIOR_SELFCHECK_OK: AtomicBool = AtomicBool::new(false);

/// Run pure-Rust verification of `BehaviorMath`, `BehaviorSolvers`, `AnimKeys`, and `AnimHierarchy`.
pub fn behavior_run_selfcheck() -> bool {
    let near = |a: f32, b: f32, eps: f32| {
        let d = a - b;
        (if d < 0.0 { -d } else { d }) < eps
    };

    let q = behavior_yaw_pitch_roll(37.0, 21.0, 24.0);
    if !near(behavior_quat_yaw(q), 37.0, 2e-4)
        || !near(behavior_quat_pitch(q), 21.0, 2e-4)
        || !near(behavior_quat_roll(q), 24.0, 2e-4)
    {
        return false;
    }

    let fwd_south = behavior_quat_forward(behavior_yaw_pitch_roll(0.0, 90.0, 0.0));
    if !near(fwd_south.x, 0.0, 2e-4)
        || !near(fwd_south.y, -1.0, 2e-4)
        || !near(fwd_south.z, 0.0, 2e-4)
    {
        return false;
    }

    if behavior_clamp(5.0, 10.0, 0.0) != 10.0
        || behavior_round(0.5) != 1
        || behavior_round(-0.5) != 0
        || behavior_round(-1.5) != -1
    {
        return false;
    }

    if !near(behavior_zoom(8.0, 2.0, 1.0), 4.0, 2e-4)
        || !near(behavior_lag(1.0, 2.0), 0.75, 2e-4)
        || behavior_step(1.1) != 0.1
        || behavior_step(-0.5) != 0.0
        || behavior_viewport_span(0.0, 6.4) != 640
        || behavior_viewport_span(5.0, 1.0) != 1
    {
        return false;
    }

    let gui = behavior_gui_scaled(Vec3F { x: 100.0, y: 50.0, z: 7.0 }, 2.0);
    if !near(gui.x, 50.0, 1e-5) || !near(gui.y, 25.0, 1e-5) || !near(gui.z, 7.0, 1e-5) {
        return false;
    }

    let nav = behavior_nav_basis(90.0);
    if !near(nav.forward.x, -1.0, 2e-4)
        || !near(nav.forward.y, 0.0, 2e-4)
        || !near(nav.right.x, 0.0, 2e-4)
        || !near(nav.right.y, 1.0, 2e-4)
    {
        return false;
    }

    let times = [0.0f32, 0.5, 1.5];
    let k = anim_key_sample(&times, 1.0);
    if k.idx != 2 || !near(k.alpha, 0.5, 1e-6) {
        return false;
    }

    let id = QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
    let sl = anim_slerp(id, id, 0.5);
    if !near(sl.w, 1.0, 1e-5) {
        return false;
    }

    let mf = anim_morph_frames(12, 4, 16);
    if mf.pos_frame != 3 || mf.lerp_pos != 0 || mf.uv_frame != 3 || mf.lerp_uv != 1 {
        return false;
    }

    true
}

#[inline]
pub fn behavior_initialized() -> bool {
    BEHAVIOR_INITIALIZED.load(Ordering::Acquire)
}

#[inline]
pub fn behavior_selfcheck_ok() -> bool {
    BEHAVIOR_SELFCHECK_OK.load(Ordering::Acquire)
}

/// Live `RustService` backing `CX.Alloy.BehaviorService`.
pub struct BehaviorRustService;

impl RustService for BehaviorRustService {
    fn name(&self) -> &'static str {
        "BehaviorService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok = behavior_run_selfcheck();
        BEHAVIOR_SELFCHECK_OK.store(ok, Ordering::Release);
        BEHAVIOR_INITIALIZED.store(true, Ordering::Release);
        if ok {
            ctx.log.info("BehaviorService (Rust): math & solver self-check passed");
            Ok(())
        } else {
            ctx.log.always("BehaviorService (Rust): math & solver self-check FAILED");
            Err("BehaviorService: self-check failed")
        }
    }
}

// ===========================================================================
// 2. AirAreaRustService & AirPlace Table State
// ===========================================================================

struct AirAreaLiveState {
    epoch: AirAreaEpochState,
    tileset: Vec<u8>,
    summary: AirTileSummary,
    trunks: Vec<Vec2F>,
    overrides: Vec<(Vec<u8>, u8)>,
}

impl AirAreaLiveState {
    fn new() -> Self {
        Self {
            epoch: air_epoch_state_new(),
            tileset: Vec::new(),
            summary: AirTileSummary::default(),
            trunks: Vec::new(),
            overrides: Vec::new(),
        }
    }
}

static AIR_SLOT_LOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AIR_ENTER_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AIR_STATE: LazyGlobal<SpinMutex<AirAreaLiveState>> = LazyGlobal::new();

#[inline]
fn air_state() -> &'static SpinMutex<AirAreaLiveState> {
    AIR_STATE.get_or_init(|| SpinMutex::new(AirAreaLiveState::new()))
}

#[inline]
fn ascii_eq_ci(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i].to_ascii_lowercase() != b[i].to_ascii_lowercase() {
            return false;
        }
        i += 1;
    }
    true
}

/// Register or clear the managed callback invoked on `AreaLoadArea` success.
#[inline]
pub fn set_air_enter_callback(cb: Option<AirAreaEnterCb>) {
    store_opt_fn(&AIR_ENTER_CB, cb);
}

unsafe extern "C" fn on_air_load_area(area_ptr: isize, camera: isize, loadscreen: isize) -> i32 {
    let ok = match unsafe { read_slot::<AreaLoadAreaFn>(&AIR_SLOT_LOAD) } {
        Some(orig) => unsafe { orig(area_ptr, camera, loadscreen) },
        None => 0,
    };
    if ok != 0 && area_ptr != 0 {
        if let Some(cb) = unsafe { crate::services::read_trampoline::<AirAreaEnterCb>(&AIR_ENTER_CB) } {
            unsafe { cb(area_ptr) };
        }
    }
    ok
}

/// Live `RustService` backing `CX.Alloy.AirArea`.
pub struct AirAreaRustService;

impl RustService for AirAreaRustService {
    fn name(&self) -> &'static str {
        "AirArea"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if ctx.symbols.resolve(ctx.builds, SymId::AreaLoadArea) <= 0 {
            ctx.log.always(
                "AirArea: AreaLoadArea symbol unresolved -- every area's air reads as an outdoor meadow with no tileset",
            );
            return Err("AirArea: AreaLoadArea symbol unresolved");
        }
        let slot = unsafe { ctx.hooks.chain_area_load_area(on_air_load_area, AIR_AREA_CHAIN_PRIORITY) };
        if slot.is_null() {
            ctx.log.always(
                "AirArea: the area load did not chain -- every area's air reads as an outdoor meadow with no tileset",
            );
            return Err("AirArea: LoadArea chain refused");
        }
        AIR_SLOT_LOAD.store(slot.cast::<c_void>(), Ordering::Release);
        Ok(())
    }
}

/// Snapshot current `AirAreaEpochState`.
pub fn air_area_epoch_state() -> AirAreaEpochState {
    air_state().lock().epoch
}

/// Mark whether 2DA table symbols/layouts are ready on the managed side.
pub fn air_area_set_table_ready(ready: bool) {
    air_state().lock().epoch.table_ready = u8::from(ready);
}

/// Record a newly entered area's tileset, flags, terrain summary, and trunk coordinates, advancing the area epoch.
pub fn air_area_commit_enter(
    tileset: &[u8],
    flags: u32,
    summary: AirTileSummary,
    trunks: &[Vec2F],
) -> u64 {
    let mut g = air_state().lock();
    g.tileset.clear();
    g.tileset.extend_from_slice(tileset);
    g.summary = summary;
    g.trunks.clear();
    g.trunks.extend_from_slice(trunks);
    if g.epoch.epoch == u64::MAX {
        g.epoch.epoch = 1;
    }
    let trunk_cnt = if trunks.len() > u32::MAX as usize {
        u32::MAX
    } else {
        trunks.len() as u32
    };
    air_epoch_enter(&mut g.epoch, flags, summary.tile_count, trunk_cnt)
}

/// Reset per-area state on area edge/leave, advancing the epoch.
pub fn air_area_reset() -> u64 {
    let mut g = air_state().lock();
    g.tileset.clear();
    g.summary = AirTileSummary::default();
    g.trunks.clear();
    if g.epoch.epoch == u64::MAX {
        g.epoch.epoch = 1;
    }
    air_epoch_reset(&mut g.epoch)
}

/// Clear all custom `cx_airplace.2da` overrides, restoring stock defaults only.
pub fn air_places_clear_overrides() {
    air_state().lock().overrides.clear();
}

/// Merge one `cx_airplace.2da` row `(tileset, place)` over stock defaults.
/// Returns `true` if `place` named a valid concrete place or `"winter"`, `false` if dropped.
pub fn air_places_put_override(tileset: &[u8], place: &[u8]) -> bool {
    let tok = air_parse_place_token(place);
    if tok >= AIR_PLACE_COUNT && tok != AIR_TOKEN_WINTER {
        return false;
    }
    let mut g = air_state().lock();
    for entry in &mut g.overrides {
        if ascii_eq_ci(&entry.0, tileset) {
            entry.1 = tok;
            return true;
        }
    }
    g.overrides.push((tileset.to_vec(), tok));
    true
}

/// Look up `tileset` in the merged overrides + stock defaults table.
pub fn air_places_lookup_table(tileset: &[u8]) -> u8 {
    let g = air_state().lock();
    for (set, tok) in &g.overrides {
        if ascii_eq_ci(set, tileset) {
            return *tok;
        }
    }
    air_default_tileset_token(tileset)
}

/// Resolve an area's `AirLookResult` against the live merged table.
pub fn air_places_resolve(
    tileset: &[u8],
    flags: u32,
    held_enforced: bool,
    held_name: &[u8],
    summary: &AirTileSummary,
) -> AirLookResult {
    let table_tok = air_places_lookup_table(tileset);
    let held_tok = if held_enforced {
        air_parse_place_token(held_name)
    } else {
        AIR_TOKEN_UNKNOWN
    };
    let is_crypt = air_is_crypt_tileset(tileset);
    air_resolve_look(flags, is_crypt, held_enforced, held_tok, table_tok, summary)
}

/// Resolve the last committed area's `AirLookResult`.
pub fn air_places_resolve_current(held_enforced: bool, held_name: &[u8]) -> AirLookResult {
    let (tileset, flags, summary) = {
        let g = air_state().lock();
        (g.tileset.clone(), g.epoch.flags, g.summary)
    };
    air_places_resolve(&tileset, flags, held_enforced, held_name, &summary)
}

/// Copy stored trunk positions into `out`, returning total trunk count.
pub fn air_area_trunks_copy(out: &mut [Vec2F]) -> usize {
    let g = air_state().lock();
    let n = g.trunks.len().min(out.len());
    out[..n].copy_from_slice(&g.trunks[..n]);
    g.trunks.len()
}

/// Reset global `BehaviorRustService` and `AirAreaRustService` state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    BEHAVIOR_INITIALIZED.store(false, Ordering::Release);
    BEHAVIOR_SELFCHECK_OK.store(false, Ordering::Release);
    AIR_SLOT_LOAD.store(core::ptr::null_mut(), Ordering::Release);
    set_air_enter_callback(None);
    *air_state().lock() = AirAreaLiveState::new();
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use cx_core::alloy::sims::{
        AIR_PLACE_CITY, AIR_PLACE_DESERT, AIR_PLACE_FOREST, AIR_PLACE_SWAMP,
    };

    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn behavior_rust_service_initializes_and_passes_selfcheck() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let mut rt = test_runtime();
        let mut svc = BehaviorRustService;
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert!(behavior_initialized());
        assert!(behavior_selfcheck_ok());
        reset_for_test();
    }

    #[test]
    fn air_area_service_epochs_and_table_override_precedence() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let st0 = air_area_epoch_state();
        assert_eq!(st0.epoch, 1);
        assert_eq!(st0.has_loaded, 0);

        // Default tileset lookup before any 2DA override.
        assert_eq!(air_places_lookup_table(b"TCN01"), AIR_PLACE_CITY);
        assert_eq!(air_places_lookup_table(b"trs02"), AIR_TOKEN_WINTER);

        // Custom override replaces stock default; invalid place is ignored.
        assert!(!air_places_put_override(b"tcn01", b"auto"));
        assert!(!air_places_put_override(b"tcn01", b"invalid_biome"));
        assert!(air_places_put_override(b"tcn01", b"SWAMP"));
        assert_eq!(air_places_lookup_table(b"TCN01"), AIR_PLACE_SWAMP);

        // Commit area enter and verify epoch advances + trunks copied.
        let sum = AirTileSummary {
            tile_count: 4,
            tree_tiles: 3,
            desert_tiles: 0,
            swamp_tiles: 0,
            has_lava: 0,
            has_water_corner: 0,
            has_water_edge: 1,
            has_snow: 0,
        };
        let trunks = [Vec2F { x: 2.5, y: 2.5 }, Vec2F { x: 7.5, y: 2.5 }];
        let ep = air_area_commit_enter(b"tcn01", 0, sum, &trunks);
        assert_eq!(ep, 2);
        let st1 = air_area_epoch_state();
        assert_eq!(st1.has_loaded, 1);
        assert_eq!(st1.trunk_count, 2);

        let mut copied = [Vec2F::default(); 4];
        assert_eq!(air_area_trunks_copy(&mut copied), 2);
        assert_eq!(copied[0], trunks[0]);

        // Held override takes priority over 2DA override.
        let look_table = air_places_resolve_current(false, b"auto");
        assert_eq!(look_table.place, AIR_PLACE_SWAMP);
        assert_eq!(look_table.water, 1);
        let look_held = air_places_resolve_current(true, b"desert");
        assert_eq!(look_held.place, AIR_PLACE_DESERT);

        // Clear overrides restores stock default.
        air_places_clear_overrides();
        assert_eq!(air_places_lookup_table(b"tcn01"), AIR_PLACE_CITY);

        // Reset clears per-area fields and advances epoch.
        let ep2 = air_area_reset();
        assert_eq!(ep2, 3);
        assert_eq!(air_area_epoch_state().has_loaded, 0);
        assert_eq!(air_places_resolve(b"custom", 0, false, b"auto", &sum).place, AIR_PLACE_FOREST);

        reset_for_test();
    }
}
