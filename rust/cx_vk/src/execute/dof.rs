//! FidelityFX depth of field through the `cxfsr` leaf. The leaf's API, the device and image records, the constant
//! ring and the retired contexts are shared with FSR in [`crate::execute::upscale`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::fmt::Write;
use core::ptr;

use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_dof_refusal, vk_dof_subgroup_caps_ok, vk_ffx_ready_decision, vk_size_settle_clear, vk_size_settle_step,
    SizeSettleState, DOF_NO_LINEAR_DEPTH, DOF_NO_SUBGROUP_OPS, FFX_READY_KEEP, FFX_READY_NEED_REPLACE, FFX_READY_REFUSED,
};
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome, TextOut};
use crate::execute::record;
use crate::execute::upscale::{
    api, ffx_device, ffx_image, is_storage, label_of, next_stamp, ring_wait, say, sweep, FfxImage, FfxRing, Readiness,
    Retired,
};
use crate::types::DofCmd;
use crate::Refusal;

/// The kernel's rings; past them the blur reads a coarser mip. About 130 samples at each half-size pixel it
/// touches.
pub const DOF_RINGS: u32 = 6;

/// The stock shader's `fDOFWidth` at its 1080 lines, and how far out its hexagon's outer taps sit in that width.
const STOCK_WIDTH: f32 = 5.0;
const STOCK_LINES: f32 = 1080.0;
const STOCK_OUTER_TAP: f32 = 0.866;
/// The blur's radius at the stock shader's confusion of 1, in half-size pixels per pixel of frame height.
const BLUR_FRACTION: f32 = 0.5 * STOCK_OUTER_TAP * STOCK_WIDTH / STOCK_LINES;
/// The blur's limit as a fraction of the frame's height, which AMD halves for its half-size pixels.
pub const COC_LIMIT_FACTOR: f32 = 2.0 * BLUR_FRACTION;

/// One dispatch as the leaf takes it (`CxDofDispatch`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct DofDispatch {
    pub(crate) cmd: vk::CommandBuffer,
    pub(crate) color: FfxImage,
    pub(crate) depth: FfxImage,
    pub(crate) output: FfxImage,
    pub(crate) coc_scale: f32,
    pub(crate) focus_near: f32,
    pub(crate) focus_far: f32,
    pub(crate) depth_a: f32,
    pub(crate) depth_b: f32,
    pub(crate) depth_min: f32,
    pub(crate) depth_max: f32,
    pub(crate) jitter_uv_x: f32,
    pub(crate) jitter_uv_y: f32,
}

/// The DoF context and the size it was made for; a refusal holds for the device's life.
pub struct Dof {
    pub(crate) context: *mut c_void,
    pub(crate) size: (i32, i32),
    pub(crate) refused: Option<String>,
    /// Contexts made ready this device's life, counted beside the ready line (the resize self-checks' oracle;
    /// the line goes to the Rust log, which a managed tap never sees).
    pub(crate) made: u32,
    settle: SizeSettleState,
    ring: FfxRing,
    retired: Vec<Retired>,
}

// SAFETY: the context pointers are opaque handles of the leaf, used only by whoever holds the backend.
unsafe impl Send for Dof {}

impl Dof {
    /// No context.
    pub const fn new() -> Self {
        Self {
            context: ptr::null_mut(),
            size: (0, 0),
            refused: None,
            made: 0,
            settle: SizeSettleState { want_a: 0, want_b: 0, want_c: 0, want_d: 0, held: 0, _pad: 0 },
            ring: FfxRing::new(),
            retired: Vec::new(),
        }
    }
}

impl Default for Dof {
    fn default() -> Self {
        Self::new()
    }
}

/// The text of [`refusal_of`], or `None` when the device can run the effect.
pub(crate) const fn refusal_text(waves: bool, linear_depth: bool) -> Option<&'static str> {
    match vk_dof_refusal(waves, linear_depth) {
        DOF_NO_SUBGROUP_OPS => Some("this device has no subgroup vote and arithmetic operations in compute"),
        DOF_NO_LINEAR_DEPTH => Some("this device cannot filter its depth format"),
        _ => None,
    }
}

/// Why DoF cannot run given device wave ops and depth linearity: AMD's blur asks the subgroup's lanes to vote and
/// to agree on a maximum, and its depth is read through a filtering sampler. Writes the reason and answers true
/// when it cannot; false (nothing written) when it can.
pub fn refusal_of(waves: bool, linear_depth: bool, out: &mut TextOut<'_>) -> bool {
    match refusal_text(waves, linear_depth) {
        Some(t) => {
            let _ = out.write_str(t);
            true
        }
        None => false,
    }
}

/// [`refusal_text`] as this device answers it.
fn device_refusal(sh: &Shared) -> Option<&'static str> {
    let g = &sh.gpu;
    let mut p11 = vk::PhysicalDeviceVulkan11Properties::default();
    {
        let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut p11);
        // SAFETY: `p2` and its chained `p11` live across the call; the physical device belongs to the instance.
        unsafe { g.instance.get_physical_device_properties2(g.phys, &mut p2) };
    }
    let waves = vk_dof_subgroup_caps_ok(p11.subgroup_supported_operations.as_raw(), p11.subgroup_supported_stages.as_raw());
    // SAFETY: a query of the instance's physical device.
    let f = unsafe { g.instance.get_physical_device_format_properties(g.phys, vk::Format::D32_SFLOAT) };
    let linear = f.optimal_tiling_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR);
    refusal_text(waves, linear)
}

/// Refuses DoF for the device's life, logging why.
fn refuse_for_good(b: &mut Backend, why: String) -> Readiness {
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: depth of field refused: {why}");
    global_always(line.as_str());
    b.exec.dof.refused = Some(why);
    Readiness::Refused
}

/// [`ready`] without the text.
fn readiness(sh: &Shared, b: &mut Backend, w: i32, h: i32) -> Readiness {
    if b.exec.dof.refused.is_some() {
        return Readiness::Refused;
    }
    // a minimized window: nothing to draw, and no refusal
    if w <= 0 || h <= 0 {
        return Readiness::Settling;
    }
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.dof.retired);
    sweep(b, &mut retired, a.dof_destroy, false);
    b.exec.dof.retired = retired;

    let d = &mut b.exec.dof;
    let (cw, ch) = d.size;
    let dec = vk_ffx_ready_decision(d.refused.is_some(), !d.context.is_null(), cw, ch, 0, 0, w, h, 0, 0);
    if dec == FFX_READY_REFUSED {
        return Readiness::Refused;
    }
    if dec == FFX_READY_KEEP {
        vk_size_settle_clear(&mut d.settle);
        return Readiness::Ready;
    }
    if dec == FFX_READY_NEED_REPLACE {
        if !vk_size_settle_step(&mut d.settle, w, h, 0, 0) {
            return Readiness::Settling;
        }
        let old = core::mem::replace(&mut d.context, ptr::null_mut());
        let stamp = sync::submits(b, Lane::Graphics);
        b.exec.dof.retired.push(Retired { ctx: old, stamp });
    } else if let Some(no) = device_refusal(sh) {
        return refuse_for_good(b, String::from(no));
    }
    let dev = ffx_device(sh);
    let mut ctx: *mut c_void = ptr::null_mut();
    // SAFETY: `dev` names the open device and lives across the call; `ctx` is a valid out pointer.
    let e = unsafe { (a.dof_create)(&dev, w as u32, h as u32, DOF_RINGS, COC_LIMIT_FACTOR, &mut ctx) };
    if e != 0 || ctx.is_null() {
        return refuse_for_good(b, format!("creating its context returned FfxErrorCode {e}"));
    }
    let d = &mut b.exec.dof;
    d.context = ctx;
    d.size = (w, h);
    d.made = d.made.wrapping_add(1);
    // SAFETY: a constant of the leaf.
    d.ring.reset(unsafe { (a.ring)() });
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: depth of field ready at {w}x{h}");
    global_always(line.as_str());
    Readiness::Ready
}

/// Is DoF ready at this size? Writes why not. A new size replaces the context once it has held, the old one freed
/// once no submit can reach it.
pub(crate) fn ready(sh: &Shared, b: &mut Backend, w: i32, h: i32, out: &mut TextOut<'_>) -> bool {
    let r = readiness(sh, b, w, h);
    say(r, b.exec.dof.refused.as_deref(), out)
}

/// Is a `w` x `h` image larger than the `cw` x `ch` frame a context was made for?
const fn past_context(w: i64, h: i64, cw: i32, ch: i32) -> bool {
    w > cw as i64 || h > ch as i64
}

/// Refuses the command with a logged reason.
macro_rules! refuse {
    ($b:expr, $($arg:tt)*) => {
        return Err($b.faults.note(Refusal::BadArg, format_args!($($arg)*)))
    };
}

/// One DoF dispatch, recorded straight into the list's command buffer: the inputs to SHADER_READ_ONLY and the
/// output to GENERAL first, which is where AMD's backend leaves them again. The caller forgets the bound state
/// and rebinds the bindless set afterwards.
pub(crate) fn run(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, on_async: bool, c: &DofCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "DepthOfField inside a render pass");
    }
    if on_async {
        refuse!(b, "DepthOfField on the async compute queue");
    }
    let ctx = b.exec.dof.context;
    if ctx.is_null() {
        refuse!(b, "DepthOfField with no context -- DofReady was not asked, or refused");
    }
    let a = api();
    let (Some(color), Some(depth), Some(output)) =
        (ffx_image(b, c.color, false), ffx_image(b, c.depth, false), ffx_image(b, c.output, true))
    else {
        refuse!(b, "DepthOfField: a stale image");
    };
    if !is_storage(b, c.output) {
        let label = label_of(&b.res, c.output);
        refuse!(b, "DepthOfField into {label}, which is not a storage image");
    }
    // AMD's backend sized its own resources for the context's frame: an input or output larger than that is
    // read and written past them
    let (cw, ch) = b.exec.dof.size;
    for (what, i) in [("colour", &color), ("depth", &depth), ("output", &output)] {
        if past_context(i64::from(i.width), i64::from(i.height), cw, ch) {
            refuse!(b, "DepthOfField: its {what} is {}x{}, past the {cw}x{ch} its context was made for", i.width, i.height);
        }
    }
    let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    record::transition(b, c.color, read, false);
    record::transition(b, c.depth, read, false);
    record::transition(b, c.output, vk::ImageLayout::GENERAL, true);
    let next = next_stamp(b);
    let slot = b.exec.dof.ring.slot();
    let stamp = b.exec.dof.ring.stamp(slot);
    if !ring_wait(sh, b, cmd, stamp, next) {
        refuse!(b, "DepthOfField: the dispatch whose constants this one reuses never finished");
    }
    let d = DofDispatch {
        cmd,
        color,
        depth,
        output,
        coc_scale: c.coc_scale,
        focus_near: c.focus_near,
        focus_far: c.focus_far,
        depth_a: c.depth_a,
        depth_b: c.depth_b,
        depth_min: c.depth_min,
        depth_max: c.depth_max,
        jitter_uv_x: c.jitter_uv_x,
        jitter_uv_y: c.jitter_uv_y,
    };
    // SAFETY: `ctx` is the live context; `d` lives across the call and names live images in the layouts the
    // barriers just flushed into `cmd`, which is recording on the graphics queue outside any rendering.
    let e = unsafe { (a.dof_dispatch)(ctx, &d) };
    b.exec.dof.ring.note(slot, next);
    record::written(b, c.output);
    if e != 0 {
        refuse!(b, "DepthOfField: AMD's dispatch returned FfxErrorCode {e}");
    }
    Ok(())
}

/// Destroys the DoF contexts, retired and current. Precondition: the GPU is idle. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let _ = sh;
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.dof.retired);
    sweep(b, &mut retired, a.dof_destroy, true);
    let ctx = core::mem::replace(&mut b.exec.dof.context, ptr::null_mut());
    if !ctx.is_null() {
        // SAFETY: the current context; the GPU is idle, so nothing runs it.
        unsafe { (a.dof_destroy)(ctx) };
    }
    b.exec.dof = Dof::new();
}

/// Drops the DoF contexts so the next ready question makes one afresh, keeping the made count and lifting no
/// refusal (the resize self-checks' `ForgetUpscalers`). Precondition: the GPU is idle.
pub(crate) fn forget(sh: &Shared, b: &mut Backend) {
    let made = b.exec.dof.made;
    let refused = b.exec.dof.refused.take();
    close(sh, b);
    b.exec.dof.made = made;
    b.exec.dof.refused = refused;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn the_dispatch_matches_the_leafs_layout() {
        assert_eq!(offset_of!(DofDispatch, color), 8);
        assert_eq!(offset_of!(DofDispatch, output), 56);
        assert_eq!(offset_of!(DofDispatch, coc_scale), 80);
        assert_eq!(offset_of!(DofDispatch, jitter_uv_y), 112);
        assert_eq!(size_of::<DofDispatch>(), 120);
    }

    #[test]
    fn refusals_name_what_the_device_lacks() {
        let mut buf = [0u8; 96];
        let mut t = TextOut::new(&mut buf);
        assert!(!refusal_of(true, true, &mut t));
        assert_eq!(t.total(), 0);
        let mut t = TextOut::new(&mut buf);
        assert!(refusal_of(false, true, &mut t));
        let n = t.total();
        assert_eq!(&buf[..n], b"this device has no subgroup vote and arithmetic operations in compute");
        // no waves is asked first, so it wins over no filtering
        assert_eq!(refusal_text(false, false), refusal_text(false, true));
        assert_eq!(refusal_text(true, false), Some("this device cannot filter its depth format"));
    }

    #[test]
    fn an_image_past_the_contexts_frame_is_refused() {
        assert!(!past_context(1280, 720, 1280, 720));
        assert!(!past_context(640, 360, 1280, 720));
        assert!(past_context(1281, 720, 1280, 720));
        assert!(past_context(1280, 721, 1280, 720));
    }

    #[test]
    fn the_blur_limit_is_the_stock_shaders() {
        let want = 0.866f32 * 5.0 / 1080.0;
        assert!((COC_LIMIT_FACTOR - want).abs() < 1e-7);
        assert_eq!(DOF_RINGS, 6);
    }
}
