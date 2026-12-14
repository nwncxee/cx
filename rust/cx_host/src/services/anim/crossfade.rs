//! Procedural crossfade easing (`AnimateHierarchy` chain) and keyframe curve interpolation
//! (`NewController::GetVectorValue` / `GetQuaternionValue` hooks).
//! Mirrors `CrossfadeService.cs` and `KeyCurves.cs`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};

use cx_core::anim::curves::{ROTATION_KEYS, VECTOR_KEYS, crossfade_ease, eval_position, eval_turn};
use cx_core::anim::pose_math::quat_xyzw_to_wxyz;

use crate::engine::abi::{Quat, Vec3};
use crate::engine::builds;
use crate::engine::engine_gen::views::{MdlNode, NewController};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, read_trampoline};

static K_ENABLED: KnobRef = KnobRef::new(b"anim.enabled");
static K_CROSSFADE: KnobRef = KnobRef::new(b"anim.crossfade");
static K_CURVES: KnobRef = KnobRef::new(b"anim.curves");

static NEXT_ANIMATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static INSIDE: AtomicBool = AtomicBool::new(false);

static ORIG_VEC: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ROT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static POS_SCALE_SYM: AtomicIsize = AtomicIsize::new(0);

#[inline]
fn crossfade_on() -> bool {
    K_ENABLED.bool_or(false) && K_CROSSFADE.bool_or(false)
}

#[inline]
fn curves_on() -> bool {
    K_ENABLED.bool_or(false) && K_CURVES.bool_or(false)
}

#[inline]
pub fn weight(w: f32) -> f32 {
    if crossfade_on() {
        crossfade_ease(w)
    } else {
        w
    }
}

unsafe extern "C" fn on_animate_hierarchy(
    part: isize,
    node: isize,
    from: f32,
    to: f32,
    w: f32,
) {
    let Some(next) = (unsafe { read_slot::<fns::AnimateHierarchyFn>(&NEXT_ANIMATE) }) else {
        return;
    };
    if INSIDE.load(Ordering::Relaxed) {
        unsafe { next(part, node, from, to, w) };
        return;
    }
    INSIDE.store(true, Ordering::Relaxed);
    unsafe { next(part, node, from, to, weight(w)) };
    INSIDE.store(false, Ordering::Relaxed);
}

#[inline]
unsafe fn read_track(
    ctrl: isize,
    node: isize,
    width: u8,
) -> Option<(i32, &'static [f32], &'static [f32], usize)> {
    if ctrl == 0 || node == 0 {
        return None;
    }
    let c = NewController::new(ctrl);
    let pool = unsafe { MdlNode::new(node).controller_data() } as *const f32;
    let n = unsafe { c.key_count() } as u16 as usize;
    let fmt = unsafe { c.format() };
    if fmt != width || pool.is_null() {
        return None;
    }
    let time_off = unsafe { c.time_key() } as usize;
    let val_off = unsafe { c.value_key() } as usize;
    let ctrl_id = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(ctrl as usize)) };
    let times = unsafe { core::slice::from_raw_parts(pool.add(time_off), n) };
    let values = unsafe { core::slice::from_raw_parts(pool.add(val_off), (width as usize) * n) };
    Some((ctrl_id, times, values, n))
}

unsafe extern "C" fn on_ctrl_vector(
    ctrl: isize,
    t: f32,
    node: isize,
    out: *mut Vec3,
) -> i32 {
    if curves_on() && !out.is_null() {
        if let Some((ctrl_id, times, values, n)) = unsafe { read_track(ctrl, node, VECTOR_KEYS) } {
            if let Some(mut p) = eval_position(times, values, n, t) {
                if ctrl_id == builds::offset(LayoutId::PartPos) as i32 {
                    let sym = POS_SCALE_SYM.load(Ordering::Acquire);
                    if sym != 0 {
                        let scale = unsafe {
                            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<f32>(sym as usize))
                        };
                        p = [p[0] * scale, p[1] * scale, p[2] * scale];
                    }
                }
                unsafe {
                    *out = Vec3 {
                        x: p[0],
                        y: p[1],
                        z: p[2],
                    };
                }
                return 1;
            }
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::CtrlGetVectorFn>(&ORIG_VEC) } {
        unsafe { orig(ctrl, t, node, out) }
    } else {
        0
    }
}

unsafe extern "C" fn on_ctrl_rotation(
    ctrl: isize,
    t: f32,
    node: isize,
    out: *mut Quat,
) -> i32 {
    if curves_on() && !out.is_null() {
        if let Some((_, times, values, n)) = unsafe { read_track(ctrl, node, ROTATION_KEYS) } {
            if let Some(q) = eval_turn(times, values, n, t) {
                let wxyz = quat_xyzw_to_wxyz(q);
                unsafe {
                    *out = Quat {
                        w: wxyz[0],
                        x: wxyz[1],
                        y: wxyz[2],
                        z: wxyz[3],
                    };
                }
                return 1;
            }
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::CtrlGetQuaternionFn>(&ORIG_ROT) } {
        unsafe { orig(ctrl, t, node, out) }
    } else {
        0
    }
}

pub fn init_crossfade(ctx: &mut HostContext<'_>) -> bool {
    if !crate::services::require_syms(ctx, &[SymId::AnimateHierarchy], "Crossfade") {
        return false;
    }
    let next = unsafe { ctx.hooks.chain_animate_hierarchy(on_animate_hierarchy, 50) };
    NEXT_ANIMATE.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log.info("Crossfade: AnimateHierarchy chain refused -- crossfades stay linear");
        false
    } else {
        let state = if K_CROSSFADE.bool_or(false) && K_ENABLED.bool_or(false) {
            "on"
        } else {
            "off"
        };
        ctx.log.info(&alloc::format!(
            "Crossfade: chained AnimateHierarchy (crossfade {state})"
        ));
        true
    }
}

pub fn init_key_curves(ctx: &mut HostContext<'_>) -> bool {
    if !ctx.builds.require_classes(&["NewController", "MdlNode"]) {
        return false;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::CtrlGetVector,
            SymId::CtrlGetQuaternion,
            SymId::PositionScaleFactor,
        ],
        "KeyCurves",
    ) {
        return false;
    }
    let scale_sym = ctx.symbols.resolve(ctx.builds, SymId::PositionScaleFactor);
    if scale_sym <= 0 {
        ctx.log
            .info("KeyCurves: standing down (position_scale_factor unresolved)");
        return false;
    }
    POS_SCALE_SYM.store(scale_sym, Ordering::Release);
    let orig_v = unsafe { ctx.hooks.install_ctrl_get_vector(on_ctrl_vector) };
    let orig_r = unsafe { ctx.hooks.install_ctrl_get_quaternion(on_ctrl_rotation) };
    if let Some(f) = orig_v {
        ORIG_VEC.store(f as *mut c_void, Ordering::Release);
    }
    if let Some(f) = orig_r {
        ORIG_ROT.store(f as *mut c_void, Ordering::Release);
    }
    if orig_v.is_some() && orig_r.is_some() {
        let state = if curves_on() { "on" } else { "off" };
        ctx.log.info(&alloc::format!(
            "KeyCurves: hooked the vector and rotation key getters (curves {state})"
        ));
        true
    } else {
        ctx.log
            .info("KeyCurves: a key getter did not hook -- animations keep the engine's straight segments");
        false
    }
}

pub struct CrossfadeRustService;
impl RustService for CrossfadeRustService {
    fn name(&self) -> &'static str {
        "CrossfadeService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = init_crossfade(ctx);
        Ok(())
    }
}

pub struct KeyCurveRustService;
impl RustService for KeyCurveRustService {
    fn name(&self) -> &'static str {
        "KeyCurveService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = init_key_curves(ctx);
        Ok(())
    }
}
