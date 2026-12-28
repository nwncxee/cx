//! Live pure-Rust `RustService` backing `CX.Alloy.SceneInputs` (Phase 18 Slice 3).
//!
//! Owns:
//! - Boot stage/enabled/armed flags and `PrePresent` frame-edge registration.
//! - Shared per-frame shadow-focus selection, source transition counters, and vertical jump tripwire.
//!
//! All mutable state lives inside one lifetime owner (`STATE: LazyGlobal<SpinMutex<SceneInputsState>>`)
//! so `tools/gates/rust-statics.sh` stays at 0.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::alloy::scene::{
    FocusUpdateOut, SCENE_FOCUS_NONE, SCENE_STAGE_MAX, Vec3F, scene_clamp_stage,
    scene_select_focus_source, scene_step_focus_meta,
};
use cx_core::math::abs_f32;

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};

/// Managed callback invoked from the `PrePresent` frame edge (e.g. one-shot local-light log).
pub type SceneInputsFrameEdgeCb = unsafe extern "C" fn();

/// `FramePhase.PrePresent` index in `FrameHost`.
const FRAME_PHASE_PRE_PRESENT: usize = 1;

struct SceneInputsState {
    initialized: bool,
    enabled: bool,
    armed: bool,
    stage: i32,
    pass_done_this_frame: bool,
    have_focus: bool,
    focus: Vec3F,
    focus_source: i32,
    focus_frames: u32,
    last_focus_z: f32,
}

impl SceneInputsState {
    fn new() -> Self {
        Self {
            initialized: false,
            enabled: false,
            armed: false,
            stage: SCENE_STAGE_MAX,
            pass_done_this_frame: false,
            have_focus: false,
            focus: Vec3F::default(),
            focus_source: SCENE_FOCUS_NONE,
            focus_frames: 0,
            last_focus_z: 0.0,
        }
    }
}

static FRAME_EDGE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STATE: LazyGlobal<SpinMutex<SceneInputsState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<SceneInputsState> {
    STATE.get_or_init(|| SpinMutex::new(SceneInputsState::new()))
}

#[inline]
fn v3_finite(v: Vec3F) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Register or clear the managed callback invoked on the `PrePresent` frame edge.
#[inline]
pub fn set_frame_edge_callback(cb: Option<SceneInputsFrameEdgeCb>) {
    store_opt_fn(&FRAME_EDGE_CB, cb);
}

unsafe extern "C" fn on_pre_present(_ctx: usize) {
    scene_inputs_on_frame_edge();
    if let Some(cb) = unsafe { read_trampoline::<SceneInputsFrameEdgeCb>(&FRAME_EDGE_CB) } {
        unsafe { cb() };
    }
}

/// Live `RustService` backing `CX.Alloy.SceneInputs`.
pub struct SceneInputsRustService {
    pub enabled: bool,
    pub stage: i32,
}

impl SceneInputsRustService {
    pub const fn new(enabled: bool, stage: i32) -> Self {
        Self { enabled, stage }
    }
}

impl Default for SceneInputsRustService {
    fn default() -> Self {
        Self::new(true, SCENE_STAGE_MAX)
    }
}

impl RustService for SceneInputsRustService {
    fn name(&self) -> &'static str {
        "SceneInputs"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let clamped_stage = scene_clamp_stage(self.stage);
        {
            let mut g = state().lock();
            g.initialized = true;
            g.enabled = self.enabled;
            g.stage = clamped_stage;
            g.armed = self.enabled;
            g.pass_done_this_frame = false;
            g.have_focus = false;
        }
        if !self.enabled {
            return Ok(());
        }
        if !ctx.frames.register_native(
            FRAME_PHASE_PRE_PRESENT,
            0,
            on_pre_present,
            0,
            "SceneInputs.frameEdge",
        ) {
            let mut g = state().lock();
            g.armed = false;
            ctx.log
                .always("SceneInputs (Rust): failed to register PrePresent frame edge");
            return Err("SceneInputs: PrePresent registration failed");
        }
        ctx.log
            .info("SceneInputs (Rust): shadow focus armed, feeding CasterPass (shadow.enabled=0 disables)");
        Ok(())
    }
}

/// Reset per-frame latches at the `PrePresent` edge.
pub fn scene_inputs_on_frame_edge() {
    let mut g = state().lock();
    g.have_focus = false;
    g.pass_done_this_frame = false;
}

/// Whether `SceneInputs` was initialized and armed.
pub fn scene_inputs_is_armed() -> bool {
    state().lock().armed
}

/// Configured boot `shadow.stage` (`0..=4`).
pub fn scene_inputs_stage() -> i32 {
    state().lock().stage
}

/// Gate `DbShadowSlot`: returns configured `stage` if enabled and not yet run this frame,
/// or `-1` if disabled / already executed this frame.
pub fn scene_inputs_try_begin_pass() -> i32 {
    let mut g = state().lock();
    if !g.enabled || g.pass_done_this_frame {
        return -1;
    }
    if g.stage < 2 {
        g.pass_done_this_frame = true;
    }
    g.stage
}

/// Mark `DbShadowSlot` completed for the current frame.
pub fn scene_inputs_mark_pass_done() {
    state().lock().pass_done_this_frame = true;
}

/// Compute or return the cached per-frame shadow focus, tracking source transitions and vertical jumps.
pub fn scene_inputs_update_focus(
    has_db_follow: bool,
    follow_pos: Vec3F,
    ground_pos: Vec3F,
) -> FocusUpdateOut {
    let mut g = state().lock();
    if g.have_focus {
        return FocusUpdateOut {
            focus: g.focus,
            source: g.focus_source,
            prev_source: g.focus_source,
            prev_frames: g.focus_frames,
            cur_frames: g.focus_frames,
            prev_z: g.last_focus_z,
            transitioned: 0,
            jumped: 0,
            _pad: [0; 2],
        };
    }

    let next_src = scene_select_focus_source(has_db_follow);
    let raw_pos = if has_db_follow { follow_pos } else { ground_pos };
    let focus = if v3_finite(raw_pos) {
        raw_pos
    } else {
        Vec3F::default()
    };

    let meta = scene_step_focus_meta(g.focus_source, g.focus_frames, next_src);
    let prev_z = g.last_focus_z;
    let jumped = abs_f32(focus.z - prev_z) > 1.0;
    if jumped {
        g.last_focus_z = focus.z;
    }
    g.focus = focus;
    g.focus_source = meta.source;
    g.focus_frames = meta.cur_frames;
    g.have_focus = true;

    FocusUpdateOut {
        focus,
        source: meta.source,
        prev_source: meta.prev_source,
        prev_frames: meta.prev_frames,
        cur_frames: meta.cur_frames,
        prev_z,
        transitioned: meta.transitioned,
        jumped: u8::from(jumped),
        _pad: [0; 2],
    }
}

/// Reset global `SceneInputsRustService` state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    set_frame_edge_callback(None);
    *state().lock() = SceneInputsState::new();
}

// ===========================================================================
// Unit Tests (synchronized via TEST_LOCK per tools/gates/rust-test-locks.sh)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use cx_core::alloy::scene::{SCENE_FOCUS_GROUND, SCENE_FOCUS_TARGET};

    use crate::platform::image::ImageIdentity;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::runtime::service::HostRuntime;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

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

    #[test]
    fn service_init_registers_pre_present_and_tracks_focus_transitions() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let mut rt = test_runtime();
        let mut svc = SceneInputsRustService::new(true, 4);
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert!(scene_inputs_is_armed());
        assert_eq!(scene_inputs_stage(), 4);
        assert_eq!(rt.frames.ordered_names(FRAME_PHASE_PRE_PRESENT), ["SceneInputs.frameEdge"]);

        // Frame 1: target focus.
        assert_eq!(scene_inputs_try_begin_pass(), 4);
        let f1 = scene_inputs_update_focus(
            true,
            Vec3F { x: 1.0, y: 2.0, z: 3.0 },
            Vec3F { x: 9.0, y: 9.0, z: 0.0 },
        );
        assert_eq!(f1.source, SCENE_FOCUS_TARGET);
        assert_eq!(f1.transitioned, 1);
        assert_eq!(f1.jumped, 1); // 0 -> 3 > 1
        assert_eq!(f1.cur_frames, 1);

        // Cached within the same frame.
        let f1b = scene_inputs_update_focus(false, Vec3F::default(), Vec3F { x: 50.0, y: 50.0, z: 50.0 });
        assert_eq!(f1b.focus, f1.focus);
        assert_eq!(f1b.transitioned, 0);

        scene_inputs_mark_pass_done();
        assert_eq!(scene_inputs_try_begin_pass(), -1);

        // PrePresent edge re-arms pass & focus; switch to ground source.
        rt.seal_frames();
        rt.frames.run_phase(FRAME_PHASE_PRE_PRESENT, None);
        assert_eq!(scene_inputs_try_begin_pass(), 4);
        let f2 = scene_inputs_update_focus(
            false,
            Vec3F::default(),
            Vec3F { x: 5.0, y: 6.0, z: 3.2 },
        );
        assert_eq!(f2.source, SCENE_FOCUS_GROUND);
        assert_eq!(f2.prev_source, SCENE_FOCUS_TARGET);
        assert_eq!(f2.prev_frames, 1);
        assert_eq!(f2.transitioned, 1);
        assert_eq!(f2.jumped, 0);
        reset_for_test();
    }
}
