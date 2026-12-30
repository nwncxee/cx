//! Frame generation: FidelityFX's optical flow and frame interpolation, through the leaf [`crate::execute::upscale`]
//! declares.
//!
//! Two halves, because the inputs exist at different times. [`prepare`] is a command of the frame's own list, right
//! after its post stack: it keeps the frame as it stands before the UI, and hands the leaf that image, the depth and
//! the velocity while they are still whole. [`generate`] is recorded by the present, once the UI is drawn: it makes the
//! frame between the last shown one and this one. The present then shows both, the made one first.
//!
//! The interpolation wants depth and velocity dilated, as FSR does for itself. On a frame FSR drew from the same two it
//! reads FSR's ([`upscale::dilated`]); on any other the leaf dilates them in the prepare.
//!
//! Depth and velocity hold their rows bottom-up and the screen top-down, so the colour images here are bottom-up and
//! every blit between them and a screen flips. They are RGBA8 whatever order the window's format has. The frame with
//! its UI the leaf reads off the screen itself, which it knows to be top-down.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::{c_int, c_void};
use core::fmt::Write;
use core::ptr;

use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_ffx_ready_decision, vk_size_settle_clear, vk_size_settle_step, DilateInputs, SizeSettleState, FFX_READY_KEEP,
    FFX_READY_NEED_REPLACE,
};
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, Shared};
use crate::device::present::{layout_barrier, PresentUndo};
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome, TextOut};
use crate::execute::upscale::{self, api, ffx_device, ffx_image, next_stamp, ring_wait, sweep, FfxImage, FfxRing, Readiness, Retired};
use crate::execute::{barriers, record};
use crate::resources::images;
use crate::types::{Format, FrameGenCmd, ImageDescFfi, ImageId, ImageKind, ImageUse};
use crate::Refusal;

/// What [`ready`] answers for a frame that took a window image before it asked: not this frame, and no refusal (the
/// managed side compares against this exact text).
pub const SCREEN_TAKEN: &str = "the frame already draws into a window image";

/// [`FrameGenCmd::view`]: the made frame between the real ones.
pub const VIEW_NORMAL: u8 = 0;
/// The made frame with AMD's debug overlay.
pub const VIEW_DEBUG: u8 = 1;
/// The made frame in place of the real one too, so whatever is on the screen is a made frame.
pub const VIEW_ONLY: u8 = 2;

/// `cxfg_create`.
pub(crate) type FgCreate = unsafe extern "C" fn(*const upscale::FfxDevice, u32, u32, u32, u32, *mut *mut c_void) -> c_int;

/// A prepare as the leaf takes it (`CxFgPrepare`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FgPrepare {
    cmd: vk::CommandBuffer,
    hudless: FfxImage,
    depth: FfxImage,
    motion: FfxImage,
    mv_scale_x: f32,
    mv_scale_y: f32,
    render_w: u32,
    render_h: u32,
    frame_ms: f32,
    camera_near: f32,
    camera_far: f32,
    fov_y: f32,
    reset: u32,
    /// The FSR context whose dilated depth and motion are this frame's; null: the leaf dilates them itself.
    fsr: *mut c_void,
}

/// A generate as the leaf takes it (`CxFgGenerate`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FgGenerate {
    cmd: vk::CommandBuffer,
    shown: FfxImage,
    hudless: FfxImage,
    previous: FfxImage,
    output: FfxImage,
    render_w: u32,
    render_h: u32,
    frame_ms: f32,
    camera_near: f32,
    camera_far: f32,
    fov_y: f32,
    reset: u32,
    debug_view: u32,
    /// As in its prepare.
    fsr: *mut c_void,
}

/// A frame prepared and not presented yet: what its generate repeats.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Prepared {
    render: [u32; 2],
    frame_ms: f32,
    near: f32,
    far: f32,
    fov_y: f32,
    reset: bool,
    pub(crate) view: u8,
    /// What FSR dilated this frame's depth and motion from; `None`: the leaf dilated them itself.
    fsr: Option<DilateInputs>,
    /// The ring slot whose constants both halves use.
    slot: usize,
    /// The frame's list was timed, so the submit that generates is too.
    pub(crate) timed: bool,
}

/// Whether the frames given to the leaf follow each other. One that was prepared and never generated from, or a present
/// with nothing prepared, breaks the run: the next prepare starts the history over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    /// This present's frame was generated.
    now: bool,
    /// The last present's was.
    before: bool,
    /// Which of [`FrameGen::hudless`] this present's frame goes into. The other keeps the last one generated from.
    turn: usize,
}

impl Run {
    /// Does a prepare start over?
    const fn broken(self) -> bool {
        !self.before
    }

    /// The present ended.
    fn end(&mut self) {
        self.turn ^= usize::from(self.now);
        self.before = core::mem::replace(&mut self.now, false);
    }
}

/// The context, its images and the frame between a prepare and its present; a refusal holds for the device's life.
pub struct FrameGen {
    context: *mut c_void,
    /// (max render w, h, display w, h) the context and the images were made for.
    made_for: [i32; 4],
    refused: Option<String>,
    settle: SizeSettleState,
    ring: FfxRing,
    retired: Vec<Retired>,
    /// The frame before its UI, two in turn, and the frame made between two of them.
    hudless: [ImageId; 2],
    output: ImageId,
    prepared: Option<Prepared>,
    run: Run,
    /// Frames made and queued for the window.
    pub(crate) shown: u64,
    /// Frames made from the depth and motion FSR dilated.
    pub(crate) shared: u64,
}

// SAFETY: the context pointers are opaque handles of the leaf, used only by whoever holds the backend.
unsafe impl Send for FrameGen {}

impl FrameGen {
    /// No context.
    pub const fn new() -> Self {
        Self {
            context: ptr::null_mut(),
            made_for: [0; 4],
            refused: None,
            settle: SizeSettleState { want_a: 0, want_b: 0, want_c: 0, want_d: 0, held: 0, _pad: 0 },
            ring: FfxRing::new(),
            retired: Vec::new(),
            hudless: [ImageId::NULL; 2],
            output: ImageId::NULL,
            prepared: None,
            run: Run { now: false, before: false, turn: 0 },
            shown: 0,
            shared: 0,
        }
    }
}

impl Default for FrameGen {
    fn default() -> Self {
        Self::new()
    }
}

/// Why this device cannot run the two effects: the flow is written to images of two-byte texels, and its search asks
/// the subgroup's lanes to sum, count and swap.
pub(crate) fn refusal_text(extended_storage: bool, ops: vk::SubgroupFeatureFlags, stages: vk::ShaderStageFlags) -> Option<&'static str> {
    let need = vk::SubgroupFeatureFlags::BASIC
        | vk::SubgroupFeatureFlags::ARITHMETIC
        | vk::SubgroupFeatureFlags::BALLOT
        | vk::SubgroupFeatureFlags::QUAD
        | vk::SubgroupFeatureFlags::SHUFFLE;
    if !extended_storage {
        Some("this device cannot write the image formats optical flow keeps its vectors in")
    } else if !ops.contains(need) || !stages.contains(vk::ShaderStageFlags::COMPUTE) {
        Some("this device lacks subgroup operations optical flow searches with")
    } else {
        None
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
    let extended = g.props.has.shader_storage_image_extended_formats == vk::TRUE;
    refusal_text(extended, p11.subgroup_supported_operations, p11.subgroup_supported_stages)
}

/// Refuses frame generation for the device's life, logging why.
pub(crate) fn refuse_for_good(b: &mut Backend, why: String) -> Readiness {
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: frame generation refused: {why}");
    global_always(line.as_str());
    b.exec.frame_gen.refused = Some(why);
    Readiness::Refused
}

/// Drops the three images; the frames in flight that name them keep them alive until they pass.
fn drop_images(sh: &Shared, b: &mut Backend) {
    let g = &mut b.exec.frame_gen;
    let [a, c] = core::mem::replace(&mut g.hudless, [ImageId::NULL; 2]);
    let out = core::mem::replace(&mut g.output, ImageId::NULL);
    for id in [a, c, out] {
        let _ = images::destroy(sh, b, id);
    }
}

/// Makes the three images at `w` x `h`.
fn make_images(sh: &Shared, b: &mut Backend, w: i32, h: i32) -> Outcome<()> {
    let desc = |usage: ImageUse| ImageDescFfi {
        kind: ImageKind::Tex2D as u8,
        fmt: Format::Rgba8 as u8,
        usage: usage.bits(),
        w,
        h,
        d: 1,
        mips: 1,
        layers: 1,
        samples: 1,
    };
    let copied = desc(ImageUse::SAMPLED | ImageUse::COPY_DST);
    b.exec.frame_gen.hudless[0] = images::create(sh, b, &copied, "frame gen without ui 0", "", false)?;
    b.exec.frame_gen.hudless[1] = images::create(sh, b, &copied, "frame gen without ui 1", "", false)?;
    let made = desc(ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COPY_SRC);
    b.exec.frame_gen.output = images::create(sh, b, &made, "frame gen made", "", false)?;
    Ok(())
}

/// [`ready`] without the text.
fn readiness(sh: &Shared, b: &mut Backend, s: [i32; 4]) -> Readiness {
    if b.exec.frame_gen.refused.is_some() {
        return Readiness::Refused;
    }
    // a minimized window: nothing to draw, and no refusal
    if s.iter().any(|&v| v <= 0) {
        return Readiness::Settling;
    }
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.frame_gen.retired);
    sweep(b, &mut retired, a.fg_destroy, false);
    b.exec.frame_gen.retired = retired;

    let g = &mut b.exec.frame_gen;
    let m = g.made_for;
    let dec = vk_ffx_ready_decision(false, !g.context.is_null(), m[0], m[1], m[2], m[3], s[0], s[1], s[2], s[3]);
    if dec == FFX_READY_KEEP {
        vk_size_settle_clear(&mut g.settle);
        return Readiness::Ready;
    }
    if dec == FFX_READY_NEED_REPLACE {
        if !vk_size_settle_step(&mut g.settle, s[0], s[1], s[2], s[3]) {
            return Readiness::Settling;
        }
        let old = core::mem::replace(&mut g.context, ptr::null_mut());
        let stamp = sync::submits(b, Lane::Graphics);
        b.exec.frame_gen.retired.push(Retired { ctx: old, stamp });
        drop_images(sh, b);
    } else if let Some(why) = device_refusal(sh) {
        return refuse_for_good(b, why.to_string());
    }
    if let Err(e) = make_images(sh, b, s[2], s[3]) {
        drop_images(sh, b);
        return refuse_for_good(b, format!("its {}x{} images were refused ({e:?})", s[2], s[3]));
    }
    let dev = ffx_device(sh);
    let mut ctx: *mut c_void = ptr::null_mut();
    let [mw, mh, dw, dh] = s.map(|v| v as u32);
    // SAFETY: `dev` names the open device and lives across the call; `ctx` is a valid out pointer.
    let e = unsafe { (a.fg_create)(&dev, mw, mh, dw, dh, &mut ctx) };
    if e != 0 || ctx.is_null() {
        drop_images(sh, b);
        return refuse_for_good(b, format!("creating its context returned FfxErrorCode {e}"));
    }
    let g = &mut b.exec.frame_gen;
    g.context = ctx;
    g.made_for = s;
    g.run = Run::default();
    // SAFETY: a constant of the leaf.
    g.ring.reset(unsafe { (a.ring)() });
    // SAFETY: `ctx` is a live context of this leaf.
    let vram = unsafe { (a.fg_vram)(ctx) };
    let packed = if sh.gpu.props.packed_dot { " (packed dot products)" } else { "" };
    let mut line = LineBuf::new();
    let _ = write!(
        line,
        "VkBackend: frame generation ready{packed}, up to {mw}x{mh} at {dw}x{dh}, {:.0} MiB of its own",
        vram as f64 / (1024.0 * 1024.0)
    );
    global_always(line.as_str());
    Readiness::Ready
}

/// Is frame generation ready for these sizes (max render w, h, display w, h)? Writes why not ("" when ready). A frame
/// it is ready for draws into the spare screen, so ask before the frame takes its screen; one that already took a window
/// image answers no.
pub(crate) fn ready(sh: &Shared, b: &mut Backend, sizes: [i32; 4], out: &mut TextOut<'_>) -> bool {
    let r = readiness(sh, b, sizes);
    let ok = upscale::say(r, b.exec.frame_gen.refused.as_deref(), out);
    if ok && b.dev.swap.index >= 0 {
        let _ = out.write_str(SCREEN_TAKEN);
        return false;
    }
    b.dev.swap.spare_only = ok;
    ok
}

/// Refuses the command with a logged reason.
macro_rules! refuse {
    ($b:expr, $($arg:tt)*) => {
        return Err($b.faults.note(Refusal::BadArg, format_args!($($arg)*)))
    };
}

/// The whole of a `w` x `h` image onto the whole of another, rows turned over.
fn flipped(sw: i32, sh: i32, dw: i32, dh: i32) -> vk::ImageBlit {
    let color = vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 };
    vk::ImageBlit {
        src_subresource: color,
        src_offsets: [vk::Offset3D { x: 0, y: sh, z: 0 }, vk::Offset3D { x: sw, y: 0, z: 1 }],
        dst_subresource: color,
        dst_offsets: [vk::Offset3D { x: 0, y: 0, z: 0 }, vk::Offset3D { x: dw, y: dh, z: 1 }],
    }
}

/// The frame's half of frame generation, recorded into its list: the screen as it stands kept as the image without UI,
/// then the leaf's optical flow, and its dilated depth and motion where FSR's do not serve. The caller forgets the
/// bound state afterwards. A screen that is not the spare one is left alone: the present could not hold it back behind
/// a made frame.
pub(crate) fn prepare(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, on_async: bool, c: &FrameGenCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "FrameGenPrepare inside a render pass");
    }
    if on_async {
        refuse!(b, "FrameGenPrepare on the async compute queue");
    }
    let g = &b.exec.frame_gen;
    let (ctx, m, hud) = (g.context, g.made_for, g.hudless[g.run.turn]);
    if ctx.is_null() {
        refuse!(b, "FrameGenPrepare with no context -- FrameGenReady was not asked, or refused");
    }
    if c.screen != b.dev.swap.spare {
        return Ok(());
    }
    let (Some(screen), Some(hudless), Some(depth), Some(motion)) =
        (ffx_image(b, c.screen, false), ffx_image(b, hud, false), ffx_image(b, c.depth, false), ffx_image(b, c.motion, false))
    else {
        refuse!(b, "FrameGenPrepare: a stale image");
    };
    if c.render_w <= 0 || c.render_h <= 0 || c.render_w > m[0] || c.render_h > m[1] || (screen.width as i32, screen.height as i32) != (m[2], m[3]) {
        refuse!(
            b,
            "FrameGenPrepare: {}x{} at {}x{} is not what its {}x{} at {}x{} context was made for",
            c.render_w,
            c.render_h,
            screen.width,
            screen.height,
            m[0],
            m[1],
            m[2],
            m[3]
        );
    }
    record::transition(b, c.screen, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false);
    record::transition(b, hud, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cmd);
    let region = [flipped(m[2], m[3], m[2], m[3])];
    // SAFETY: `cmd` is recording outside rendering on the graphics queue; both images are live, of one size, and in the
    // transfer layouts just flushed.
    unsafe {
        sh.gpu.device.cmd_blit_image(
            cmd,
            screen.image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            hudless.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
            vk::Filter::NEAREST,
        );
    }
    record::written(b, hud);
    let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    record::transition(b, hud, read, false);
    // the velocity target holds render pixels, previous minus current, as the leaf reads them
    let mv_scale = [1.0, 1.0];
    let own = upscale::dilate_inputs(b, c.depth, c.motion, [c.render_w, c.render_h], mv_scale);
    let fsr = upscale::dilated(b, own);
    if fsr.is_none() {
        record::transition(b, c.depth, read, false);
        record::transition(b, c.motion, read, false);
    }
    let next = next_stamp(b);
    let slot = b.exec.frame_gen.ring.slot();
    let stamp = b.exec.frame_gen.ring.stamp(slot);
    if !ring_wait(sh, b, cmd, stamp, next) {
        refuse!(b, "FrameGenPrepare: the frame whose constants this one reuses never finished");
    }
    let reset = c.reset != 0 || b.exec.frame_gen.run.broken();
    let p = FgPrepare {
        cmd,
        hudless,
        depth,
        motion,
        mv_scale_x: mv_scale[0],
        mv_scale_y: mv_scale[1],
        render_w: c.render_w as u32,
        render_h: c.render_h as u32,
        frame_ms: c.frame_ms,
        camera_near: c.near,
        camera_far: c.far,
        fov_y: c.fov_y,
        reset: u32::from(reset),
        fsr: fsr.unwrap_or(ptr::null_mut()),
    };
    // SAFETY: `ctx` is the live context; `p` lives across the call, names live images in the layouts the barriers just
    // flushed into `cmd`, which is recording on the graphics queue outside any rendering, and FSR's current context or
    // none.
    let e = unsafe { (api().fg_prepare)(ctx, &p) };
    let timed = b.dev.timing.timing;
    let g = &mut b.exec.frame_gen;
    g.ring.note(slot, next);
    if e != 0 {
        refuse!(b, "FrameGenPrepare: AMD's dispatch returned FfxErrorCode {e}");
    }
    g.prepared = Some(Prepared {
        render: [p.render_w, p.render_h],
        frame_ms: c.frame_ms,
        near: c.near,
        far: c.far,
        fov_y: c.fov_y,
        reset,
        view: c.view,
        fsr: fsr.is_some().then_some(own),
        slot,
        timed,
    });
    Ok(())
}

/// The frame prepared for this present, if one was.
pub(crate) fn prepared(b: &Backend) -> Option<Prepared> {
    b.exec.frame_gen.prepared
}

/// Was this present's frame made?
pub(crate) fn generated(b: &Backend) -> bool {
    b.exec.frame_gen.run.now
}

/// The made frame, to show in place of the spare screen; null while none was made.
pub(crate) fn made(b: &Backend) -> ImageId {
    b.exec.frame_gen.output
}

/// Moves image `id` to `to` with a barrier of its own, noted in `undo`.
fn moved(b: &mut Backend, undo: &mut PresentUndo, ms: u64, id: ImageId, to: vk::ImageLayout) -> Option<vk::ImageMemoryBarrier2<'static>> {
    let i = b.res.images.get(id.0)?;
    let (image, old) = (i.image, i.layout);
    undo.note(id, old);
    barriers::settle(b, id, to);
    Some(layout_barrier(ms, image, old, to, false))
}

/// The present's half, recorded into the made frame's own submit: the frame between the last shown one and the finished
/// one on the spare screen, written to [`made`]'s image, left in GENERAL. False (logged) when it could not be, and the
/// submit then shows the real frame early instead.
pub(crate) fn generate(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, undo: &mut PresentUndo) -> bool {
    let Some(p) = b.exec.frame_gen.prepared else { return false };
    let g = &b.exec.frame_gen;
    let (ctx, m, hud, out) = (g.context, g.made_for, g.hudless[g.run.turn], g.output);
    // a history that starts over has no last frame, and its image may never have been drawn into
    let last = if p.reset { hud } else { g.hudless[g.run.turn ^ 1] };
    let spare = b.dev.swap.spare;
    let (Some(shown), Some(hudless), Some(previous), Some(output)) =
        (ffx_image(b, spare, false), ffx_image(b, hud, false), ffx_image(b, last, false), ffx_image(b, out, true))
    else {
        b.faults.note(Refusal::Stale, format_args!("frame generation: an image died before the present"));
        return false;
    };
    if ctx.is_null() || (shown.width as i32, shown.height as i32) != (m[2], m[3]) {
        return false;
    }
    let fsr = match p.fsr.map(|own| upscale::dilated(b, own)) {
        None => ptr::null_mut(),
        Some(Some(fsr)) => fsr,
        Some(None) => {
            b.faults.note(Refusal::Stale, format_args!("frame generation: FSR ran again before the present"));
            return false;
        }
    };
    let ms = sh.gpu.mesh_stages;
    let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    let ready = [
        moved(b, undo, ms, spare, read),
        moved(b, undo, ms, hud, read),
        if p.reset { None } else { moved(b, undo, ms, last, read) },
        moved(b, undo, ms, out, vk::ImageLayout::GENERAL),
    ];
    pipeline_barriers(sh, cmd, &ready);
    let d = FgGenerate {
        cmd,
        shown,
        hudless,
        previous,
        output,
        render_w: p.render[0],
        render_h: p.render[1],
        frame_ms: p.frame_ms,
        camera_near: p.near,
        camera_far: p.far,
        fov_y: p.fov_y,
        reset: u32::from(p.reset),
        debug_view: u32::from(p.view == VIEW_DEBUG),
        fsr,
    };
    let next = next_stamp(b);
    // SAFETY: `ctx` is the live context the prepare used, and `d.fsr` FSR's, not dispatched since; `d` lives across the
    // call and names live images in the layouts the barriers above put them in; `cmd` is recording on the graphics queue
    // outside any rendering.
    let e = unsafe { (api().fg_generate)(ctx, &d) };
    let g = &mut b.exec.frame_gen;
    g.ring.restamp(p.slot, next);
    if e != 0 {
        b.faults.note(Refusal::Driver, format_args!("frame generation: AMD's dispatch returned FfxErrorCode {e}"));
        return false;
    }
    g.run.now = true;
    g.shared += u64::from(!fsr.is_null());
    true
}

/// Records the barriers that were made.
fn pipeline_barriers(sh: &Shared, cmd: vk::CommandBuffer, bars: &[Option<vk::ImageMemoryBarrier2<'static>>]) {
    let bars: arrayvec::ArrayVec<vk::ImageMemoryBarrier2<'static>, 4> = bars.iter().flatten().copied().collect();
    // SAFETY: `cmd` is recording outside rendering; `bars` lives across the call and names live images.
    unsafe { sh.gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&bars)) };
}

/// The present ended: a frame prepared for it is spent, made into one or not.
pub(crate) fn end_present(b: &mut Backend) {
    let g = &mut b.exec.frame_gen;
    g.prepared = None;
    g.run.end();
}

/// Drops the context and its images so the next ready question makes them afresh, keeping the counts and lifting no
/// refusal. Precondition: the GPU is idle.
pub(crate) fn forget(sh: &Shared, b: &mut Backend) {
    drop_images(sh, b);
    let (shown, shared) = (b.exec.frame_gen.shown, b.exec.frame_gen.shared);
    let refused = b.exec.frame_gen.refused.take();
    close(sh, b);
    b.exec.frame_gen.shown = shown;
    b.exec.frame_gen.shared = shared;
    b.exec.frame_gen.refused = refused;
}

/// Destroys the contexts, retired and current. Precondition: the GPU is idle. The images go with the image table.
/// Idempotent.
pub(crate) fn close(_sh: &Shared, b: &mut Backend) {
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.frame_gen.retired);
    sweep(b, &mut retired, a.fg_destroy, true);
    let ctx = core::mem::replace(&mut b.exec.frame_gen.context, ptr::null_mut());
    if !ctx.is_null() {
        // SAFETY: the current context; the GPU is idle, so nothing runs it.
        unsafe { (a.fg_destroy)(ctx) };
    }
    b.exec.frame_gen = FrameGen::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn records_match_the_leafs_layout() {
        assert_eq!(offset_of!(FgPrepare, hudless), 8);
        assert_eq!(offset_of!(FgPrepare, mv_scale_x), 80);
        assert_eq!(offset_of!(FgPrepare, reset), 112);
        assert_eq!(offset_of!(FgPrepare, fsr), 120);
        assert_eq!(size_of::<FgPrepare>(), 128);
        assert_eq!(offset_of!(FgGenerate, output), 80);
        assert_eq!(offset_of!(FgGenerate, render_w), 104);
        assert_eq!(offset_of!(FgGenerate, debug_view), 132);
        assert_eq!(offset_of!(FgGenerate, fsr), 136);
        assert_eq!(size_of::<FgGenerate>(), 144);
    }

    #[test]
    fn a_run_breaks_on_a_present_that_made_nothing() {
        let mut r = Run::default();
        assert!(r.broken(), "nothing before the first");
        r.now = true;
        r.end();
        assert!(!r.broken());
        r.end();
        assert!(r.broken(), "a present with nothing made");
    }

    #[test]
    fn the_last_frame_generated_from_is_not_drawn_over() {
        let mut r = Run::default();
        let first = r.turn;
        r.end();
        assert_eq!(r.turn, first, "nothing was generated from it, so nothing reads it");
        r.now = true;
        r.end();
        assert_ne!(r.turn, first, "the next frame's generate reads it");
        r.now = true;
        r.end();
        assert_eq!(r.turn, first, "that one has, and the frame after may have its place");
    }

    #[test]
    fn the_device_needs_the_formats_and_the_searchs_operations() {
        let all = vk::SubgroupFeatureFlags::BASIC
            | vk::SubgroupFeatureFlags::ARITHMETIC
            | vk::SubgroupFeatureFlags::BALLOT
            | vk::SubgroupFeatureFlags::QUAD
            | vk::SubgroupFeatureFlags::SHUFFLE;
        let cs = vk::ShaderStageFlags::COMPUTE;
        assert_eq!(refusal_text(true, all, cs), None);
        assert!(refusal_text(false, all, cs).is_some());
        assert!(refusal_text(true, all & !vk::SubgroupFeatureFlags::QUAD, cs).is_some());
        assert!(refusal_text(true, all, vk::ShaderStageFlags::FRAGMENT).is_some());
    }

    #[test]
    fn a_flip_reads_the_last_row_first() {
        let f = flipped(8, 6, 8, 6);
        assert_eq!((f.src_offsets[0].y, f.src_offsets[1].y), (6, 0));
        assert_eq!((f.dst_offsets[0].y, f.dst_offsets[1].y), (0, 6));
    }
}
