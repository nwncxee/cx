//! Live pure-Rust `RustService` backing `CX.Alloy.CasterPass` (`managed/Alloy/Pass/CasterPass.cs`).
//!
//! Owns `CasterPass`'s armed flag, frame sequence, freshness stamps (`cascade`, `cube`, `cover`),
//! `BakeWhy` telemetry, dynamic cadence/skip counters, dynamic page pool allocation, and
//! combined-mode fallback state inside a single `LazyGlobal<SpinMutex<CasterPassState>>` owner
//! (zero loose top-level mutable statics).

use cx_core::alloy::pass::lighting::{
    CASTER_ALL_FACES, CASTER_MAX_CUBES, CASTER_WHY_LEN, CasterCombinedOut, CasterStagingStamp,
    CasterTelemetrySnapshot, caster_charge_bake_index, caster_combined_mode_transition,
    caster_staging_stamp_matches_prev,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};

/// Lifetime owner for all `CasterPass` host state (single-owner mutex; zero loose statics).
struct CasterPassState {
    armed: bool,
    invalidate: bool,
    frame_seq: i32,
    cascade_stamp: i32,
    cube_stamp: i32,
    cover_stamp: i32,
    dyn_pages_cap: usize,
    bake_why: [i64; CASTER_WHY_LEN],
    cube_dyn_skipped: i64,
    sun_dyn_skipped: i64,
    cube_dyn_baked_faces: i64,
    cube_dyn_baked_pages: i64,
    cube_combined: [bool; CASTER_MAX_CUBES],
    dyn_page_of: [i32; CASTER_MAX_CUBES],
    dyn_page_slot: [i32; CASTER_MAX_CUBES],
    dyn_page_valid: [bool; CASTER_MAX_CUBES],
    dyn_page_mask: [i32; CASTER_MAX_CUBES],
    dyn_held_run: [u8; CASTER_MAX_CUBES],
    vk_flushed_frame: i32,
    prev_sun: CasterStagingStamp,
    prev_cube: CasterStagingStamp,
    last_split: CasterStagingStamp,
    cube_last_bake_frame: [i32; CASTER_MAX_CUBES],
}

impl CasterPassState {
    const fn new() -> Self {
        Self {
            armed: false,
            invalidate: true,
            frame_seq: 0,
            cascade_stamp: -1,
            cube_stamp: -1,
            cover_stamp: -1,
            dyn_pages_cap: 16,
            bake_why: [0; CASTER_WHY_LEN],
            cube_dyn_skipped: 0,
            sun_dyn_skipped: 0,
            cube_dyn_baked_faces: 0,
            cube_dyn_baked_pages: 0,
            cube_combined: [false; CASTER_MAX_CUBES],
            dyn_page_of: [-1; CASTER_MAX_CUBES],
            dyn_page_slot: [-1; CASTER_MAX_CUBES],
            dyn_page_valid: [false; CASTER_MAX_CUBES],
            dyn_page_mask: [0; CASTER_MAX_CUBES],
            dyn_held_run: [0; CASTER_MAX_CUBES],
            vk_flushed_frame: -1,
            prev_sun: CasterStagingStamp {
                frame: 0,
                live_gen: 0,
                epoch: 0,
                collect: 0,
                list_ver: 0,
                draws: 0,
                live: 0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            },
            prev_cube: CasterStagingStamp {
                frame: 0,
                live_gen: 0,
                epoch: 0,
                collect: 0,
                list_ver: 0,
                draws: 0,
                live: 0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            },
            last_split: CasterStagingStamp {
                frame: 0,
                live_gen: 0,
                epoch: 0,
                collect: 0,
                list_ver: 0,
                draws: 0,
                live: 0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            },
            cube_last_bake_frame: [-1; CASTER_MAX_CUBES],
        }
    }

    fn dyn_pages_used(&self) -> i32 {
        let mut used = 0i32;
        let cap = self.dyn_pages_cap.min(CASTER_MAX_CUBES);
        let mut p = 0usize;
        while p < cap {
            if self.dyn_page_slot[p] >= 0 {
                used += 1;
            }
            p += 1;
        }
        used
    }

    fn snapshot(&self) -> CasterTelemetrySnapshot {
        CasterTelemetrySnapshot {
            armed: u8::from(self.armed),
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            frame_seq: self.frame_seq,
            cascade_stamp: self.cascade_stamp,
            cube_stamp: self.cube_stamp,
            cover_stamp: self.cover_stamp,
            dyn_pages_used: self.dyn_pages_used(),
            bake_why: self.bake_why,
            cube_dyn_skipped: self.cube_dyn_skipped,
            sun_dyn_skipped: self.sun_dyn_skipped,
            cube_dyn_baked_faces: self.cube_dyn_baked_faces,
            cube_dyn_baked_pages: self.cube_dyn_baked_pages,
        }
    }

    fn reset_area(&mut self) {
        self.invalidate = true;
        self.cascade_stamp = -1;
        self.cube_stamp = -1;
        self.cover_stamp = -1;
        self.cube_combined = [false; CASTER_MAX_CUBES];
        self.dyn_page_of = [-1; CASTER_MAX_CUBES];
        self.dyn_page_slot = [-1; CASTER_MAX_CUBES];
        self.dyn_page_valid = [false; CASTER_MAX_CUBES];
        self.dyn_page_mask = [0; CASTER_MAX_CUBES];
        self.dyn_held_run = [0; CASTER_MAX_CUBES];
        self.vk_flushed_frame = -1;
        self.prev_sun = CasterStagingStamp::default();
        self.prev_cube = CasterStagingStamp::default();
        self.last_split = CasterStagingStamp::default();
        self.cube_last_bake_frame = [-1; CASTER_MAX_CUBES];
    }

    fn reset_period_counters(&mut self) {
        self.bake_why = [0; CASTER_WHY_LEN];
        self.cube_dyn_skipped = 0;
        self.sun_dyn_skipped = 0;
        self.cube_dyn_baked_faces = 0;
        self.cube_dyn_baked_pages = 0;
    }
}

static STATE: LazyGlobal<SpinMutex<CasterPassState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<CasterPassState> {
    STATE.get_or_init(|| SpinMutex::new(CasterPassState::new()))
}

/// Pure-Rust `RustService` backing `CX.Alloy.CasterPass`.
pub struct CasterPassRustService;

impl RustService for CasterPassRustService {
    fn name(&self) -> &'static str {
        "CasterPass"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        {
            let mut st = state_lock().lock();
            st.armed = true;
            st.invalidate = true;
        }
        ctx.log
            .info("CasterPass: Rust cadence, freshness, and telemetry service armed");
        Ok(())
    }
}

/// Whether `CasterPassRustService` has been armed.
#[inline]
pub fn caster_pass_is_armed() -> bool {
    state_lock().lock().armed
}

/// Configure dynamic cube pool page capacity (clamped to `0..=CASTER_MAX_CUBES`) and reset pool slots.
#[inline]
pub fn caster_pass_configure_pool(dyn_pages_cap: i32) {
    let mut st = state_lock().lock();
    st.dyn_pages_cap = if dyn_pages_cap <= 0 {
        0
    } else if dyn_pages_cap as usize > CASTER_MAX_CUBES {
        CASTER_MAX_CUBES
    } else {
        dyn_pages_cap as usize
    };
    st.dyn_page_of = [-1; CASTER_MAX_CUBES];
    st.dyn_page_slot = [-1; CASTER_MAX_CUBES];
    st.dyn_page_valid = [false; CASTER_MAX_CUBES];
    st.dyn_page_mask = [0; CASTER_MAX_CUBES];
    st.dyn_held_run = [0; CASTER_MAX_CUBES];
    st.cube_combined = [false; CASTER_MAX_CUBES];
}

/// Advance the frame sequence clock by 1 (wrapping safely away from negative overflow) and return it.
#[inline]
pub fn caster_pass_tick_frame() -> i32 {
    let mut st = state_lock().lock();
    st.frame_seq = if st.frame_seq == i32::MAX {
        1
    } else {
        st.frame_seq + 1
    };
    st.frame_seq
}

/// Read current frame sequence number.
#[inline]
pub fn caster_pass_frame_seq() -> i32 {
    state_lock().lock().frame_seq
}

/// Set frame sequence explicitly (for headless self-checks and C# sync).
#[inline]
pub fn caster_pass_set_frame_seq(seq: i32) {
    state_lock().lock().frame_seq = seq;
}

/// Stamp sun cascades as freshly published on the current frame.
#[inline]
pub fn caster_pass_mark_cascade_fresh() {
    let mut st = state_lock().lock();
    st.cascade_stamp = st.frame_seq;
}

/// Stamp local light cubes as freshly published on the current frame.
#[inline]
pub fn caster_pass_mark_cube_fresh() {
    let mut st = state_lock().lock();
    st.cube_stamp = st.frame_seq;
}

/// Stamp rain cover as freshly published on the current frame.
#[inline]
pub fn caster_pass_mark_cover_fresh() {
    let mut st = state_lock().lock();
    st.cover_stamp = st.frame_seq;
}

/// Whether sun cascades were baked on the current frame tick.
#[inline]
pub fn caster_pass_cascades_fresh() -> bool {
    let st = state_lock().lock();
    st.cascade_stamp == st.frame_seq && st.frame_seq > 0
}

/// Whether local light cubes were baked on the current frame tick.
#[inline]
pub fn caster_pass_cubes_fresh() -> bool {
    let st = state_lock().lock();
    st.cube_stamp == st.frame_seq && st.frame_seq > 0
}

/// Charge one view bake to the first `ViewStale` reason that fired (`CasterPass.ChargeBake`).
#[inline]
pub fn caster_pass_charge_bake(family: i32, invalidate: bool, key_changed: bool) -> usize {
    let idx = caster_charge_bake_index(family, invalidate, key_changed);
    let mut st = state_lock().lock();
    st.bake_why[idx] = st.bake_why[idx].saturating_add(1);
    idx
}

/// Accumulate per-frame dynamic cadence/bake telemetry counters.
#[inline]
pub fn caster_pass_add_dyn_telemetry(
    cube_skipped: i64,
    sun_skipped: i64,
    dyn_faces: i64,
    dyn_pages: i64,
) {
    let mut st = state_lock().lock();
    st.cube_dyn_skipped = st.cube_dyn_skipped.saturating_add(cube_skipped);
    st.sun_dyn_skipped = st.sun_dyn_skipped.saturating_add(sun_skipped);
    st.cube_dyn_baked_faces = st.cube_dyn_baked_faces.saturating_add(dyn_faces);
    st.cube_dyn_baked_pages = st.cube_dyn_baked_pages.saturating_add(dyn_pages);
}

/// Read current telemetry snapshot without resetting period counters.
#[inline]
pub fn caster_pass_snapshot() -> CasterTelemetrySnapshot {
    state_lock().lock().snapshot()
}

/// Read current telemetry snapshot and zero period counters (period log boundary).
#[inline]
pub fn caster_pass_take_period_telemetry() -> CasterTelemetrySnapshot {
    let mut st = state_lock().lock();
    let snap = st.snapshot();
    st.reset_period_counters();
    snap
}

/// Claim or release a dynamic cube pool page for `slot` (`CasterPass.Cube.cs:530-545`),
/// returning the claimed page index or `-1` if released / pool exhausted.
#[inline]
pub fn caster_pass_claim_or_release_dyn_page(
    slot: i32,
    split: bool,
    has_dyn: bool,
    off: bool,
) -> i32 {
    if slot < 0 || (slot as usize) >= CASTER_MAX_CUBES {
        return -1;
    }
    let s = slot as usize;
    let mut st = state_lock().lock();
    let mut page = st.dyn_page_of[s];
    if off && page >= 0 {
        let p = page as usize;
        if p < CASTER_MAX_CUBES {
            st.dyn_page_slot[p] = -1;
            st.dyn_held_run[p] = 0;
        }
        st.dyn_page_of[s] = -1;
        page = -1;
    } else if split && has_dyn && page < 0 {
        let cap = st.dyn_pages_cap.min(CASTER_MAX_CUBES);
        let mut p = 0usize;
        while p < cap {
            if st.dyn_page_slot[p] < 0 {
                st.dyn_page_slot[p] = slot;
                st.dyn_page_of[s] = p as i32;
                st.dyn_page_mask[p] = CASTER_ALL_FACES;
                st.dyn_page_valid[p] = false;
                st.dyn_held_run[p] = 0;
                page = p as i32;
                break;
            }
            p += 1;
        }
    } else if page >= 0 && (!split || !has_dyn) {
        let p = page as usize;
        if p < CASTER_MAX_CUBES {
            st.dyn_page_slot[p] = -1;
            st.dyn_held_run[p] = 0;
        }
        st.dyn_page_of[s] = -1;
        page = -1;
    }
    page
}

/// Apply combined-mode transition for `slot`, updating stored mode when visible (`!off`) and
/// reporting whether a static slot re-key is required.
#[inline]
pub fn caster_pass_combined_transition(
    slot: i32,
    split: bool,
    has_dyn: bool,
    page: i32,
    off: bool,
) -> CasterCombinedOut {
    if slot < 0 || (slot as usize) >= CASTER_MAX_CUBES {
        return caster_combined_mode_transition(split, has_dyn, page, off, false);
    }
    let s = slot as usize;
    let mut st = state_lock().lock();
    let out = caster_combined_mode_transition(split, has_dyn, page, off, st.cube_combined[s]);
    if !off {
        st.cube_combined[s] = out.combined != 0;
    }
    out
}

/// Free a cube slot's dynamic page and combined-mode flag (`CasterPass.FreeCubeSlot`).
#[inline]
pub fn caster_pass_free_cube_slot(slot: i32) {
    if slot < 0 || (slot as usize) >= CASTER_MAX_CUBES {
        return;
    }
    let s = slot as usize;
    let mut st = state_lock().lock();
    st.cube_combined[s] = false;
    let p = st.dyn_page_of[s];
    if p >= 0 && (p as usize) < CASTER_MAX_CUBES {
        let pu = p as usize;
        st.dyn_page_slot[pu] = -1;
        st.dyn_held_run[pu] = 0;
        st.dyn_page_valid[pu] = false;
    }
    st.dyn_page_of[s] = -1;
    st.cube_last_bake_frame[s] = -1;
}

/// Stamp that Vulkan's `VkFlush` actually recorded this frame's queued shadow views.
#[inline]
pub fn caster_pass_mark_vk_flushed(frame_seq: i32) {
    state_lock().lock().vk_flushed_frame = frame_seq;
}

/// Clear trailing-frame reuse stamps when `VkFlush` fails or stands down.
#[inline]
pub fn caster_pass_mark_vk_flush_failed() {
    let mut st = state_lock().lock();
    st.vk_flushed_frame = -1;
    st.prev_sun = CasterStagingStamp::default();
    st.prev_cube = CasterStagingStamp::default();
    st.last_split = CasterStagingStamp::default();
}

/// Stamp that cube `slot` completed a full static bake on `frame_seq`.
#[inline]
pub fn caster_pass_mark_cube_static_baked(slot: i32, frame_seq: i32) {
    if slot < 0 || (slot as usize) >= CASTER_MAX_CUBES {
        return;
    }
    state_lock().lock().cube_last_bake_frame[slot as usize] = frame_seq;
}

/// Clear all per-slot static cube bake frames (when `_cubeBaked` is cleared).
#[inline]
pub fn caster_pass_clear_cube_baked() {
    state_lock().lock().cube_last_bake_frame = [-1; CASTER_MAX_CUBES];
}

/// Last frame on which cube `slot` completed a clean static bake (`-1` if none).
#[inline]
pub fn caster_pass_cube_last_bake_frame(slot: i32) -> i32 {
    if slot < 0 || (slot as usize) >= CASTER_MAX_CUBES {
        return -1;
    }
    state_lock().lock().cube_last_bake_frame[slot as usize]
}

/// Record end-of-bracket candidate staging stamps for trailing-frame reuse.
/// Actual reuse next frame also requires `vk_flushed_frame == frame_seq - 1` (set inside `VkFlush`).
#[inline]
pub fn caster_pass_commit_frame_stamps(
    flushed: bool,
    refreshed: bool,
    sun_ok: bool,
    cube_ok: bool,
    has_static_events: bool,
    stable_source: bool,
    cur: CasterStagingStamp,
) {
    let mut st = state_lock().lock();
    let base = flushed && refreshed && stable_source && cur.valid != 0;
    st.last_split = if base && sun_ok {
        cur
    } else {
        CasterStagingStamp::default()
    };
    st.prev_sun = if base && sun_ok && has_static_events {
        cur
    } else {
        CasterStagingStamp::default()
    };
    st.prev_cube = if base && cube_ok && has_static_events {
        cur
    } else {
        CasterStagingStamp::default()
    };
}

/// True iff the previous frame's sun static refresh matches `cur` and actually executed `VkFlush`.
#[inline]
pub fn caster_pass_prev_sun_matches(cur: &CasterStagingStamp) -> bool {
    let st = state_lock().lock();
    caster_staging_stamp_matches_prev(&st.prev_sun, cur, st.vk_flushed_frame)
}

/// True iff the previous frame's cube static refresh matches `cur` and actually executed `VkFlush`.
#[inline]
pub fn caster_pass_prev_cube_matches(cur: &CasterStagingStamp) -> bool {
    let st = state_lock().lock();
    caster_staging_stamp_matches_prev(&st.prev_cube, cur, st.vk_flushed_frame)
}

/// True iff the previous frame's split sun staging matches `cur` and actually executed `VkFlush`.
#[inline]
pub fn caster_pass_last_split_matches(cur: &CasterStagingStamp) -> bool {
    let st = state_lock().lock();
    caster_staging_stamp_matches_prev(&st.last_split, cur, st.vk_flushed_frame)
}

/// Reset freshness stamps, dynamic pool pages, and combined-mode flags on area transition / release.
/// Prevents stale `CasterPass` stamps from leaking across area transitions.
#[inline]
pub fn caster_pass_reset_area() {
    state_lock().lock().reset_area();
}

/// Reset all `CasterPassRustService` state for isolated unit tests.
#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = CasterPassState::new();
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::pass::lighting::{
        CASTER_WHY_CUBE, CASTER_WHY_SUN, caster_dyn_cadence_holds,
    };

    use crate::platform::image::ImageIdentity;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::runtime::service::{HostRuntime, RustService};

    fn test_runtime() -> HostRuntime {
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
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    #[test]
    fn caster_pass_service_lifecycle_cadence_combined_and_area_reset() {
        reset_for_test();
        let mut rt = test_runtime();
        let mut svc = CasterPassRustService;
        let mut svcs: [&mut dyn RustService; 1] = [&mut svc];
        assert_eq!(rt.init_services(&mut svcs, &NullLogSink), 1);
        assert!(caster_pass_is_armed());

        // Freshness stamps track current frame_seq and go stale on next tick.
        let f1 = caster_pass_tick_frame();
        assert_eq!(f1, 1);
        assert!(!caster_pass_cascades_fresh());
        assert!(!caster_pass_cubes_fresh());
        caster_pass_mark_cascade_fresh();
        caster_pass_mark_cube_fresh();
        assert!(caster_pass_cascades_fresh());
        assert!(caster_pass_cubes_fresh());

        let f2 = caster_pass_tick_frame();
        assert_eq!(f2, 2);
        assert!(!caster_pass_cascades_fresh());
        assert!(!caster_pass_cubes_fresh());

        // Cadence staggering across adjacent slots on half-rate tier.
        assert_ne!(
            caster_dyn_cadence_holds(12, 12, f2, 0),
            caster_dyn_cadence_holds(12, 12, f2, 1)
        );

        // Dynamic pool exhaustion forces combined fallback + re-key.
        caster_pass_configure_pool(1);
        let p0 = caster_pass_claim_or_release_dyn_page(0, true, true, false);
        assert_eq!(p0, 0);
        let p1 = caster_pass_claim_or_release_dyn_page(1, true, true, false);
        assert_eq!(p1, -1); // pool exhausted
        let c1 = caster_pass_combined_transition(1, true, true, p1, false);
        assert_eq!((c1.combined, c1.force_rekey), (1, 1));
        // Freeing slot 0 allows slot 1 to reclaim a page and exit combined mode with a re-key.
        caster_pass_free_cube_slot(0);
        let p1_ok = caster_pass_claim_or_release_dyn_page(1, true, true, false);
        assert_eq!(p1_ok, 0);
        let c1_back = caster_pass_combined_transition(1, true, true, p1_ok, false);
        assert_eq!((c1_back.combined, c1_back.force_rekey), (0, 1));

        // BakeWhy telemetry & period reset.
        caster_pass_charge_bake(CASTER_WHY_SUN, true, false);
        caster_pass_charge_bake(CASTER_WHY_CUBE, false, true);
        caster_pass_add_dyn_telemetry(3, 1, 12, 2);
        let snap = caster_pass_take_period_telemetry();
        assert_eq!(snap.bake_why[0], 1);
        assert_eq!(snap.bake_why[4], 1);
        assert_eq!(snap.cube_dyn_skipped, 3);
        assert_eq!(snap.sun_dyn_skipped, 1);
        assert_eq!(snap.cube_dyn_baked_faces, 12);
        assert_eq!(snap.cube_dyn_baked_pages, 2);
        let snap2 = caster_pass_snapshot();
        assert_eq!(snap2.bake_why, [0; CASTER_WHY_LEN]);
        assert_eq!(snap2.cube_dyn_skipped, 0);

        // Area reset clears freshness stamps, dynamic pool occupancy, and combined state.
        caster_pass_mark_cascade_fresh();
        caster_pass_mark_cube_fresh();
        caster_pass_reset_area();
        assert!(!caster_pass_cascades_fresh());
        assert!(!caster_pass_cubes_fresh());
        assert_eq!(caster_pass_snapshot().dyn_pages_used, 0);

        // Trailing-frame reuse requires BOTH commit_frame_stamps AND actual VkFlush execution,
        // and per-slot cube reuse requires that specific slot to have baked on frame_seq - 1.
        let s10 = CasterStagingStamp {
            frame: 10,
            live_gen: 7,
            epoch: 2,
            collect: 3,
            list_ver: 4,
            draws: 50,
            live: 40,
            valid: 1,
            ..Default::default()
        };
        let s11 = CasterStagingStamp { frame: 11, ..s10 };
        caster_pass_commit_frame_stamps(true, true, true, true, true, true, s10);
        // Without VkFlush stamping frame 10, trailing-frame reuse MUST refuse!
        assert!(!caster_pass_prev_sun_matches(&s11));
        assert!(!caster_pass_prev_cube_matches(&s11));
        assert!(!caster_pass_last_split_matches(&s11));
        caster_pass_mark_vk_flushed(10);
        assert!(caster_pass_prev_sun_matches(&s11));
        assert!(caster_pass_prev_cube_matches(&s11));
        assert!(caster_pass_last_split_matches(&s11));
        caster_pass_mark_cube_static_baked(3, 10);
        assert_eq!(caster_pass_cube_last_bake_frame(3), 10);
        assert_eq!(caster_pass_cube_last_bake_frame(4), -1);
        caster_pass_free_cube_slot(3);
        assert_eq!(caster_pass_cube_last_bake_frame(3), -1);
        caster_pass_mark_vk_flush_failed();
        assert!(!caster_pass_prev_sun_matches(&s11));

        reset_for_test();
    }
}
