//! Live pure-Rust `RustService` implementation for Phase 18 Slice 1 (`alloy_db_scene`):
//! - `HitTestRustService` (`managed/Alloy/Db/HitTestService.cs`), owning the period counter,
//!   armed flag, and hit-test runtime configuration under a single `HitTestState` owner.

use cx_core::alloy::db::scene_db::{
    HIT_DEFAULT_MIN_DOOR_ALPHA, HIT_LOG_EVERY, hit_period_tick,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};

struct HitTestState {
    armed: bool,
    frames: i32,
    log_every: i32,
    periods_fired: u64,
    min_door_alpha: f32,
    walk_mesh_default: bool,
}

impl HitTestState {
    const fn initial() -> Self {
        Self {
            armed: false,
            frames: 0,
            log_every: HIT_LOG_EVERY,
            periods_fired: 0,
            min_door_alpha: HIT_DEFAULT_MIN_DOOR_ALPHA,
            walk_mesh_default: true,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<HitTestState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<HitTestState> {
    STATE.get_or_init(|| SpinMutex::new(HitTestState::initial()))
}

/// Live `RustService` backing `CX.Alloy.Db.HitTestService`.
pub struct HitTestRustService;

impl RustService for HitTestRustService {
    fn name(&self) -> &'static str {
        "HitTest"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        {
            let mut st = state_lock().lock();
            st.armed = true;
            st.frames = 0;
        }
        ctx.log.info("HitTest: Rust hit-test service armed");
        Ok(())
    }
}

/// Whether `HitTestRustService` has been initialized.
#[inline]
pub fn hit_test_is_armed() -> bool {
    state_lock().lock().armed
}

/// Advance `HitTestService`'s period counter by one frame; returns `true` when the period rolls over.
#[inline]
pub fn hit_test_period_tick() -> bool {
    let mut st = state_lock().lock();
    let every = st.log_every;
    let fired = hit_period_tick(&mut st.frames, every);
    if fired {
        st.periods_fired = st.periods_fired.saturating_add(1);
    }
    fired
}

/// Current frame count within the active `[0, log_every)` period.
#[inline]
pub fn hit_test_frames() -> i32 {
    state_lock().lock().frames
}

/// Total period rollovers fired since boot or last reset.
#[inline]
pub fn hit_test_periods_fired() -> u64 {
    state_lock().lock().periods_fired
}

/// Reset the period counter to `0` without disarming the service.
#[inline]
pub fn hit_test_reset_period() {
    state_lock().lock().frames = 0;
}

/// Configure the period length in frames (clamped to `>= 1`).
#[inline]
pub fn hit_test_set_log_every(every: i32) {
    let mut st = state_lock().lock();
    st.log_every = if every < 1 { 1 } else { every };
    if st.frames >= st.log_every {
        st.frames = 0;
    }
}

/// Record the client's resolved `mindooralpha` threshold (ignoring NaN/Inf).
#[inline]
pub fn hit_test_set_min_door_alpha(v: f32) {
    if v.is_finite() {
        state_lock().lock().min_door_alpha = v;
    }
}

/// Read the cached `mindooralpha` threshold.
#[inline]
pub fn hit_test_min_door_alpha() -> f32 {
    state_lock().lock().min_door_alpha
}

/// Record the client's resolved `hitcheck_static_bsp_parts` default.
#[inline]
pub fn hit_test_set_walk_mesh_default(v: bool) {
    state_lock().lock().walk_mesh_default = v;
}

/// Read the cached `hitcheck_static_bsp_parts` default.
#[inline]
pub fn hit_test_walk_mesh_default() -> bool {
    state_lock().lock().walk_mesh_default
}

/// Reset all `HitTestRustService` state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = HitTestState::initial();
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn hit_test_service_init_period_rollover_and_reset() {
        reset_for_test();
        assert!(!hit_test_is_armed());

        let mut rt = test_runtime();
        let mut svc = HitTestRustService;
        let mut svcs: [&mut dyn RustService; 1] = [&mut svc];
        assert_eq!(rt.init_services(&mut svcs, &NullLogSink), 1);
        assert!(hit_test_is_armed());
        assert_eq!(hit_test_frames(), 0);
        assert_eq!(hit_test_periods_fired(), 0);

        // 899 ticks do not fire; 900th fires and resets frames to 0.
        for i in 1..HIT_LOG_EVERY {
            assert!(!hit_test_period_tick());
            assert_eq!(hit_test_frames(), i);
        }
        assert!(hit_test_period_tick());
        assert_eq!(hit_test_frames(), 0);
        assert_eq!(hit_test_periods_fired(), 1);

        // Reset mid-period clears frames cleanly without disarming.
        assert!(!hit_test_period_tick());
        assert_eq!(hit_test_frames(), 1);
        hit_test_reset_period();
        assert_eq!(hit_test_frames(), 0);
        assert!(hit_test_is_armed());

        // Min door alpha rejects NaN/Inf.
        hit_test_set_min_door_alpha(0.35);
        assert!((hit_test_min_door_alpha() - 0.35).abs() < 1e-6);
        hit_test_set_min_door_alpha(f32::NAN);
        assert!((hit_test_min_door_alpha() - 0.35).abs() < 1e-6);

        hit_test_set_walk_mesh_default(false);
        assert!(!hit_test_walk_mesh_default());

        reset_for_test();
        assert!(!hit_test_is_armed());
        assert_eq!(hit_test_frames(), 0);
        assert_eq!(hit_test_periods_fired(), 0);
    }
}
