//! Live pure-Rust `RustService` backing `CX.Alloy.SceneInputs` (Phase 18 Slice 3).
//!
//! Owns:
//! - Boot stage/enabled/armed flags and `PrePresent` frame-edge registration.
//! - Shared per-frame shadow-focus selection, source transition counters, and vertical jump tripwire.
//! - Departed-light fadeout ghost table with verified `SCENE_MAX_GHOSTS (16)` area-transition bulk-drop.
//!
//! All mutable state lives inside one lifetime owner (`STATE: LazyGlobal<SpinMutex<SceneInputsState>>`)
//! so `tools/gates/rust-statics.sh` stays at 0.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::alloy::scene::{
    DepartedLightRec, FocusUpdateOut, GhostLightRec, SCENE_FOCUS_NONE, SCENE_MAX_GHOSTS,
    SCENE_STAGE_MAX, Vec3F, Vec4F, scene_clamp_stage, scene_ghost_scale_k,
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
    prev_lights: Vec<DepartedLightRec>,
    ghosts: [GhostLightRec; SCENE_MAX_GHOSTS],
    ghost_n: usize,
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
            prev_lights: Vec::with_capacity(64),
            ghosts: [GhostLightRec::default(); SCENE_MAX_GHOSTS],
            ghost_n: 0,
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

/// World/area edge: drop the previous light snapshot and every fading ghost.
pub fn scene_inputs_revoke() {
    let mut g = state().lock();
    g.prev_lights.clear();
    g.ghost_n = 0;
}

/// Whether `SceneInputs` was initialized and armed.
pub fn scene_inputs_is_armed() -> bool {
    state().lock().armed
}

/// Configured boot `shadow.stage` (`0..=4`).
pub fn scene_inputs_stage() -> i32 {
    state().lock().stage
}

/// Whether at least one departed light is currently fading out.
pub fn scene_inputs_has_fading_lights() -> bool {
    state().lock().ghost_n > 0
}

/// Current number of active fading ghosts (`0..=SCENE_MAX_GHOSTS`).
pub fn scene_inputs_ghost_count() -> usize {
    state().lock().ghost_n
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

#[inline]
fn id_present_in_lights(id: u64, cur: &[DepartedLightRec], hint: &mut usize) -> bool {
    let n = cur.len();
    if *hint < n && cur[*hint].id == id {
        *hint += 1;
        return true;
    }
    if *hint + 1 < n && cur[*hint + 1].id == id {
        *hint += 2;
        return true;
    }
    for (k, item) in cur.iter().enumerate() {
        if item.id == id {
            *hint = k + 1;
            return true;
        }
    }
    false
}

/// Age fading ghosts, admit newly departed lights (bulk-dropping all ghosts when `> SCENE_MAX_GHOSTS`
/// would be fading simultaneously, e.g. on an area transition), snapshot `cur_lights` for the next
/// frame, and write scaled ghost records into `out_ghosts`.
///
/// Returns the number of active ghosts written into `out_ghosts` (`<= SCENE_MAX_GHOSTS`).
pub fn scene_inputs_fade_departed_lights(
    cur_lights: &[DepartedLightRec],
    fade_frames: i32,
    out_ghosts: &mut [GhostLightRec],
) -> usize {
    let mut g = state().lock();

    // Fast path: no active ghosts and identical light ID list in identical order.
    if g.ghost_n == 0 && g.prev_lights.len() == cur_lights.len() {
        let mut same = true;
        for (a, b) in g.prev_lights.iter().zip(cur_lights.iter()) {
            if a.id != b.id {
                same = false;
                break;
            }
        }
        if same {
            g.prev_lights.copy_from_slice(cur_lights);
            return 0;
        }
    }

    if fade_frames <= 0 {
        // Bug fix (SceneInputs.cs:325): disabling fadeout mid-fade pops immediately instead of amplifying.
        g.ghost_n = 0;
        g.prev_lights.clear();
        g.prev_lights.extend_from_slice(cur_lights);
        return 0;
    }

    // 1. Age existing ghosts, dropping expired ones and lights that returned in `cur_lights`.
    let mut kept = 0usize;
    let old_gn = g.ghost_n;
    for i in 0..old_gn {
        let mut gh = g.ghosts[i];
        let mut j0 = 0usize;
        let still_lit = id_present_in_lights(gh.id, cur_lights, &mut j0);
        gh.left -= 1;
        if gh.left > 0 && !still_lit {
            if gh.left > fade_frames {
                gh.left = fade_frames;
            }
            g.ghosts[kept] = gh;
            kept += 1;
        }
    }

    // 2. Admit newly departed lights; bulk-drop on area transition (> SCENE_MAX_GHOSTS).
    let mut j = 0usize;
    for prev_idx in 0..g.prev_lights.len() {
        let prev = g.prev_lights[prev_idx];
        if id_present_in_lights(prev.id, cur_lights, &mut j) {
            continue;
        }
        if kept >= SCENE_MAX_GHOSTS {
            kept = 0;
            break;
        }
        g.ghosts[kept] = GhostLightRec {
            id: prev.id,
            pos_range: prev.pos_range,
            color: prev.color,
            left: fade_frames,
            ambient: prev.ambient,
            _pad: [0; 3],
            _pad_end: 0,
        };
        kept += 1;
    }
    g.ghost_n = kept;

    // 3. Snapshot current frame's admitted lights for next frame's comparison.
    g.prev_lights.clear();
    g.prev_lights.extend_from_slice(cur_lights);

    // 4. Emit scaled ghost records into `out_ghosts`.
    let emit_n = kept.min(out_ghosts.len());
    for i in 0..emit_n {
        let gh = g.ghosts[i];
        let k = scene_ghost_scale_k(gh.left, fade_frames);
        out_ghosts[i] = GhostLightRec {
            id: gh.id,
            pos_range: Vec4F {
                x: gh.pos_range.x,
                y: gh.pos_range.y,
                z: gh.pos_range.z,
                w: gh.pos_range.w * k,
            },
            color: Vec3F {
                x: gh.color.x * k,
                y: gh.color.y * k,
                z: gh.color.z * k,
            },
            left: gh.left,
            ambient: gh.ambient,
            _pad: [0; 3],
            _pad_end: 0,
        };
    }
    emit_n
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

    fn light(id: u64) -> DepartedLightRec {
        DepartedLightRec {
            id,
            pos_range: Vec4F {
                x: id as f32,
                y: 0.0,
                z: 0.0,
                w: 10.0,
            },
            color: Vec3F { x: 1.0, y: 1.0, z: 1.0 },
            ambient: 0,
            _pad: [0; 3],
        }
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

    #[test]
    fn departed_light_fadeout_and_area_transition_bulk_drop() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let mut out = [GhostLightRec::default(); SCENE_MAX_GHOSTS];

        // Two lights lit -> 0 ghosts.
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1), light(2)], 3, &mut out), 0);
        assert!(!scene_inputs_has_fading_lights());

        // Light 2 departs -> 1 ghost at shrunken radius (0 < w < 10).
        let n = scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out);
        assert_eq!(n, 1);
        assert!(scene_inputs_has_fading_lights());
        assert_eq!(out[0].id, 2);
        assert!(out[0].pos_range.w > 0.0 && out[0].pos_range.w < 10.0);

        // Retires after 3 frames.
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out), 1);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out), 1);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out), 0);
        assert!(!scene_inputs_has_fading_lights());

        // Returning light drops ghost immediately.
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1), light(2)], 3, &mut out), 0);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out), 1);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1), light(2)], 3, &mut out), 0);

        // Lights 1 and 2 depart as `many` enters -> 2 ghosts; then all 20 of `many` vanish
        // in one frame (> SCENE_MAX_GHOSTS) -> bulk drop clears ALL ghosts (including 1 & 2).
        let many: Vec<DepartedLightRec> = (100u64..(100 + (SCENE_MAX_GHOSTS as u64) + 4))
            .map(light)
            .collect();
        assert_eq!(scene_inputs_fade_departed_lights(&many, 3, &mut out), 2);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 3, &mut out), 0);
        assert_eq!(scene_inputs_ghost_count(), 0);

        // Fadeout = 0 pops immediately even when ghosts are active.
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1), light(2)], 5, &mut out), 0);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 5, &mut out), 1);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 0, &mut out), 0);
        assert_eq!(scene_inputs_ghost_count(), 0);

        // Revoke clears everything.
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1), light(2)], 5, &mut out), 0);
        assert_eq!(scene_inputs_fade_departed_lights(&[light(1)], 5, &mut out), 1);
        scene_inputs_revoke();
        assert_eq!(scene_inputs_ghost_count(), 0);
        reset_for_test();
    }
}
