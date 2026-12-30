//! FSR 3.1 upscaling through the staged `cxfsr` leaf, and what the FidelityFX depth of field
//! ([`crate::execute::dof`]) and frame generation ([`crate::execute::frame_gen`]) share with it: the leaf's C API, the
//! device and image records it takes, the constant ring every effect's backend keeps, and the contexts retired until no submit can reach them. The leaf
//! is linked statically (`libcxfsr.a` / `cxfsr.lib`, built by `tools/ffx/`), its C API declared in an extern
//! block and gathered into [`FsrApi`].
//!
//! Prewarm: the game thread reserves the warm slot ([`prewarm_begin`]), a shim worker builds the context
//! ([`prewarm_run`], inside `Shared::enter_worker`), and the game thread adopts it at the next [`ready`]. The
//! slot is a `SpinMutex`: the game thread and the worker both touch it.
//!
//! A replaced context is destroyed once the graphics timeline passes the last submit made while it was current:
//! lists are recorded at submit, so no later submit can name it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_int, c_void};
use core::fmt::Write;
use core::ptr;

use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_ffx_ready_decision, vk_ffx_ring_slot, vk_fsr_dilated_serves, vk_fsr_prewarm_allowed, vk_fsr_warm_matches,
    vk_size_settle_clear, vk_size_settle_step, DilateInputs, SizeSettleState, FFX_READY_KEEP, FFX_READY_NEED_REPLACE,
    FFX_READY_REFUSED,
};
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome, TextOut};
use crate::execute::barriers;
use crate::execute::dof::DofDispatch;
use crate::execute::frame_gen::{FgCreate, FgGenerate, FgPrepare};
use crate::execute::record;
use crate::resources::ResourceState;
use crate::types::{Format, ImageId, ImageUse, UpscaleCmd};
use crate::Refusal;

/// What [`ready`] and [`crate::execute::dof::ready`] answer while the size a replacement context is for has not
/// held yet: nothing to draw with this frame, and no refusal (the managed side compares against this exact text).
pub const SETTLING: &str = "the window is changing size";

/// The device as `native/ffx/cxfsr.cpp` takes it (`CxFsrDevice`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FfxDevice {
    pub(crate) instance: vk::Instance,
    pub(crate) gipa: vk::PFN_vkGetInstanceProcAddr,
    pub(crate) physical: vk::PhysicalDevice,
    pub(crate) device: vk::Device,
    pub(crate) gdpa: vk::PFN_vkGetDeviceProcAddr,
    pub(crate) fp16: u32,
    pub(crate) packed_dot: u32,
}

/// One image of a dispatch (`CxFsrImage`): the output (`uav` 1) in GENERAL, every input in
/// SHADER_READ_ONLY. All zero for an absent optional input.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FfxImage {
    pub(crate) image: vk::Image,
    pub(crate) format: vk::Format,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) uav: u32,
}

/// One upscale as the leaf takes it (`CxFsrDispatch`).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FsrDispatch {
    pub(crate) cmd: vk::CommandBuffer,
    pub(crate) color: FfxImage,
    pub(crate) depth: FfxImage,
    pub(crate) motion: FfxImage,
    pub(crate) exposure: FfxImage,
    pub(crate) reactive: FfxImage,
    pub(crate) output: FfxImage,
    pub(crate) jitter_x: f32,
    pub(crate) jitter_y: f32,
    pub(crate) mv_scale_x: f32,
    pub(crate) mv_scale_y: f32,
    pub(crate) render_w: u32,
    pub(crate) render_h: u32,
    pub(crate) frame_ms: f32,
    pub(crate) camera_near: f32,
    pub(crate) camera_far: f32,
    pub(crate) fov_y: f32,
    pub(crate) reset: u32,
}

/// The `cxfsr` leaf's C API, for every effect.
#[derive(Clone, Copy)]
pub struct FsrApi {
    pub phase_count: unsafe extern "C" fn(c_int, c_int) -> c_int,
    pub(crate) ring: unsafe extern "C" fn() -> c_int,
    pub(crate) fsr_create: unsafe extern "C" fn(*const FfxDevice, u32, u32, u32, u32, *mut *mut c_void) -> c_int,
    pub(crate) fsr_dispatch: unsafe extern "C" fn(*mut c_void, *const FsrDispatch) -> c_int,
    pub(crate) fsr_vram: unsafe extern "C" fn(*mut c_void) -> u64,
    pub(crate) fsr_destroy: unsafe extern "C" fn(*mut c_void),
    pub(crate) dof_create: unsafe extern "C" fn(*const FfxDevice, u32, u32, u32, f32, *mut *mut c_void) -> c_int,
    pub(crate) dof_dispatch: unsafe extern "C" fn(*mut c_void, *const DofDispatch) -> c_int,
    pub(crate) dof_destroy: unsafe extern "C" fn(*mut c_void),
    pub(crate) fg_create: FgCreate,
    pub(crate) fg_prepare: unsafe extern "C" fn(*mut c_void, *const FgPrepare) -> c_int,
    pub(crate) fg_generate: unsafe extern "C" fn(*mut c_void, *const FgGenerate) -> c_int,
    pub(crate) fg_vram: unsafe extern "C" fn(*mut c_void) -> u64,
    pub(crate) fg_destroy: unsafe extern "C" fn(*mut c_void),
}

// The leaf's exports (native/ffx/cxfsr.cpp), linked statically under the `ffx` feature: the build puts
// `libcxfsr.a` (`cxfsr.lib` on Windows) on the link line of every shipped artifact that holds this crate.
#[cfg(feature = "ffx")]
unsafe extern "C" {
    fn cxfsr_phase_count(render_w: c_int, display_w: c_int) -> c_int;
    fn cxffx_ring() -> c_int;
    fn cxfsr_create(dev: *const FfxDevice, mw: u32, mh: u32, dw: u32, dh: u32, out: *mut *mut c_void) -> c_int;
    fn cxfsr_dispatch(ctx: *mut c_void, d: *const FsrDispatch) -> c_int;
    fn cxfsr_vram(ctx: *mut c_void) -> u64;
    fn cxfsr_destroy(ctx: *mut c_void);
    fn cxdof_create(dev: *const FfxDevice, w: u32, h: u32, rings: u32, coc_limit: f32, out: *mut *mut c_void) -> c_int;
    fn cxdof_dispatch(ctx: *mut c_void, d: *const DofDispatch) -> c_int;
    fn cxdof_destroy(ctx: *mut c_void);
    fn cxfg_create(dev: *const FfxDevice, mw: u32, mh: u32, dw: u32, dh: u32, out: *mut *mut c_void) -> c_int;
    fn cxfg_prepare(ctx: *mut c_void, d: *const FgPrepare) -> c_int;
    fn cxfg_generate(ctx: *mut c_void, d: *const FgGenerate) -> c_int;
    fn cxfg_vram(ctx: *mut c_void) -> u64;
    fn cxfg_destroy(ctx: *mut c_void);
}

/// The leaf as a build without the `ffx` feature sees it (`cargo test`, Miri): every create and dispatch
/// answers [`FFX_NOT_LINKED`], so every effect refuses as it does on a device the SDK rejects, and nothing
/// else is ever reached because no context exists.
#[cfg(not(feature = "ffx"))]
mod unlinked {
    use super::{DofDispatch, FfxDevice, FgGenerate, FgPrepare, FsrDispatch};
    use core::ffi::{c_int, c_void};

    /// What an unlinked leaf answers where the SDK would answer an `FfxErrorCode`.
    pub(super) const FFX_NOT_LINKED: c_int = -1;

    pub(super) unsafe extern "C" fn cxfsr_phase_count(_render_w: c_int, _display_w: c_int) -> c_int {
        0
    }
    pub(super) unsafe extern "C" fn cxffx_ring() -> c_int {
        0
    }
    pub(super) unsafe extern "C" fn cxfsr_create(
        _dev: *const FfxDevice,
        _mw: u32,
        _mh: u32,
        _dw: u32,
        _dh: u32,
        _out: *mut *mut c_void,
    ) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxfsr_dispatch(_ctx: *mut c_void, _d: *const FsrDispatch) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxfsr_vram(_ctx: *mut c_void) -> u64 {
        0
    }
    pub(super) unsafe extern "C" fn cxfsr_destroy(_ctx: *mut c_void) {}
    pub(super) unsafe extern "C" fn cxdof_create(
        _dev: *const FfxDevice,
        _w: u32,
        _h: u32,
        _rings: u32,
        _coc_limit: f32,
        _out: *mut *mut c_void,
    ) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxdof_dispatch(_ctx: *mut c_void, _d: *const DofDispatch) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxdof_destroy(_ctx: *mut c_void) {}
    pub(super) unsafe extern "C" fn cxfg_create(
        _dev: *const FfxDevice,
        _mw: u32,
        _mh: u32,
        _dw: u32,
        _dh: u32,
        _out: *mut *mut c_void,
    ) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxfg_prepare(_ctx: *mut c_void, _d: *const FgPrepare) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxfg_generate(_ctx: *mut c_void, _d: *const FgGenerate) -> c_int {
        FFX_NOT_LINKED
    }
    pub(super) unsafe extern "C" fn cxfg_vram(_ctx: *mut c_void) -> u64 {
        0
    }
    pub(super) unsafe extern "C" fn cxfg_destroy(_ctx: *mut c_void) {}
}
#[cfg(not(feature = "ffx"))]
use unlinked::*;

/// The leaf's API: the linked archive's, or the refusing stand-in.
static FSR: FsrApi = FsrApi {
    phase_count: cxfsr_phase_count,
    ring: cxffx_ring,
    fsr_create: cxfsr_create,
    fsr_dispatch: cxfsr_dispatch,
    fsr_vram: cxfsr_vram,
    fsr_destroy: cxfsr_destroy,
    dof_create: cxdof_create,
    dof_dispatch: cxdof_dispatch,
    dof_destroy: cxdof_destroy,
    fg_create: cxfg_create,
    fg_prepare: cxfg_prepare,
    fg_generate: cxfg_generate,
    fg_vram: cxfg_vram,
    fg_destroy: cxfg_destroy,
};

/// The leaf's API. Any thread.
pub(crate) fn api() -> &'static FsrApi {
    &FSR
}

/// The device as the leaf takes it, for either effect.
pub(crate) fn ffx_device(sh: &Shared) -> FfxDevice {
    let g = &sh.gpu;
    FfxDevice {
        instance: g.instance.handle(),
        gipa: g.entry.static_fn().get_instance_proc_addr,
        physical: g.phys,
        device: g.device.handle(),
        gdpa: g.instance.fp_v1_0().get_device_proc_addr,
        fp16: u32::from(g.features.fp16 != 0),
        packed_dot: u32::from(g.props.packed_dot),
    }
}

/// A live image as a dispatch takes it, or `None` for a stale id or one with no device image.
pub(crate) fn ffx_image(b: &Backend, id: ImageId, uav: bool) -> Option<FfxImage> {
    if id.is_null() {
        return None;
    }
    let i = b.res.images.get(id.0)?;
    if i.image == vk::Image::null() {
        return None;
    }
    let f = Format::from_u8(i.desc.fmt).unwrap_or(Format::Unknown);
    Some(FfxImage {
        image: i.image,
        format: convert::format(f),
        width: i.desc.w.max(0) as u32,
        height: i.desc.h.max(0) as u32,
        uav: u32::from(uav),
    })
}

/// Can a live image be written as a storage image?
pub(crate) fn is_storage(b: &Backend, id: ImageId) -> bool {
    b.res.images.get(id.0).is_some_and(|i| ImageUse::from_bits_truncate(i.desc.usage).contains(ImageUse::STORAGE))
}

/// A live image's label (empty for a stale id). Takes the resources alone, so a refusal can still note it.
pub(crate) fn label_of(res: &ResourceState, id: ImageId) -> &str {
    res.images.get(id.0).map_or("", |i| i.label.as_str())
}

/// The graphics timeline value each of the last ring's worth of an effect's dispatches finishes at, by dispatch
/// number: AMD's backend rings its constants and descriptor sets, so a dispatch rewrites what the one a ring back
/// used.
pub(crate) struct FfxRing {
    stamps: Vec<u64>,
    dispatches: i64,
}

impl FfxRing {
    /// No context yet: no slots.
    pub(crate) const fn new() -> Self {
        Self { stamps: Vec::new(), dispatches: 0 }
    }

    /// Fresh for a new context of `len` slots (at least one): a new context's backend starts its own ring at slot
    /// 0.
    pub(crate) fn reset(&mut self, len: c_int) {
        self.stamps.clear();
        self.stamps.resize(len.max(1) as usize, 0);
        self.dispatches = 0;
    }

    /// The slot the next dispatch rewrites.
    pub(crate) fn slot(&self) -> usize {
        if self.stamps.is_empty() {
            return 0;
        }
        vk_ffx_ring_slot(self.dispatches, self.stamps.len().min(i32::MAX as usize) as i32).max(0) as usize
    }

    /// The timeline value the dispatch that last used `slot` finishes at (0: none did).
    pub(crate) fn stamp(&self, slot: usize) -> u64 {
        self.stamps.get(slot).copied().unwrap_or(0)
    }

    /// The dispatch into `slot` was recorded into the list that signals `next`.
    pub(crate) fn note(&mut self, slot: usize, next: u64) {
        if let Some(s) = self.stamps.get_mut(slot) {
            *s = next;
        }
        self.dispatches = self.dispatches.wrapping_add(1).max(0);
    }

    /// A later part of the dispatch in `slot` was recorded into the list that signals `next`.
    pub(crate) fn restamp(&mut self, slot: usize, next: u64) {
        if let Some(s) = self.stamps.get_mut(slot) {
            *s = (*s).max(next);
        }
    }
}

/// Did the dispatch a ring back go into the very list being recorded (it cannot finish before this list is
/// submitted, so waiting for it would stall until the timeout)?
pub(crate) const fn reused_in_this_list(stamp: u64, next: u64) -> bool {
    stamp >= next
}

/// The barriers out, and the dispatch that last used `stamp`'s ring slot finished. False when it never did, or
/// when it is in this same list.
pub(crate) fn ring_wait(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, stamp: u64, next: u64) -> bool {
    barriers::flush(sh, b, cmd);
    if reused_in_this_list(stamp, next) {
        return false;
    }
    sync::wait_for(sh, b, stamp).is_ok()
}

/// The graphics timeline value the list being recorded signals.
pub(crate) fn next_stamp(b: &Backend) -> u64 {
    sync::submits(b, Lane::Graphics).saturating_add(1)
}

/// A context replaced while submits made before may still run it.
#[derive(Clone, Copy)]
pub(crate) struct Retired {
    pub(crate) ctx: *mut c_void,
    /// The graphics submit that last could have used it.
    pub(crate) stamp: u64,
}

/// Destroys every retired context whose last submit has passed (`all`: every one; the GPU is idle).
pub(crate) fn sweep(b: &Backend, list: &mut Vec<Retired>, destroy: unsafe extern "C" fn(*mut c_void), all: bool) {
    list.retain(|r| {
        if all || sync::passed(b, Lane::Graphics, r.stamp) {
            // SAFETY: the context came from this leaf's create, is no longer current, and no submit that named it
            // can still run; it is destroyed once (removed from the list here).
            unsafe { destroy(r.ctx) };
            false
        } else {
            true
        }
    });
}

/// What a ready question answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Readiness {
    Ready,
    /// [`SETTLING`]: not this frame, no refusal.
    Settling,
    /// The stored refusal holds.
    Refused,
}

/// The FSR context the backend draws with, and the sizes it was made for; a refusal holds for the device's life.
pub struct Upscale {
    pub(crate) context: *mut c_void,
    /// (max w, max h, display w, display h) the context was made for.
    pub(crate) made_for: [i32; 4],
    pub(crate) refused: Option<String>,
    /// Contexts made ready this device's life, counted beside the ready line (the resize self-checks' oracle;
    /// the line goes to the Rust log, which a managed tap never sees).
    pub(crate) made: u32,
    settle: SizeSettleState,
    ring: FfxRing,
    retired: Vec<Retired>,
    /// What the context last dilated a frame's depth and motion from; `None` before its first dispatch, or after a
    /// refused one.
    dilated: Option<DilateInputs>,
}

// SAFETY: the context pointers are opaque handles of the leaf, used only by whoever holds the backend.
unsafe impl Send for Upscale {}

impl Upscale {
    /// No context.
    pub const fn new() -> Self {
        Self {
            context: ptr::null_mut(),
            made_for: [0; 4],
            refused: None,
            made: 0,
            settle: SizeSettleState { want_a: 0, want_b: 0, want_c: 0, want_d: 0, held: 0, _pad: 0 },
            ring: FfxRing::new(),
            retired: Vec::new(),
            dilated: None,
        }
    }
}

impl Default for Upscale {
    fn default() -> Self {
        Self::new()
    }
}

/// A context being built off-thread.
pub struct WarmSlot {
    /// The sizes requested, until [`ready`] takes the result; `None` when nothing is requested.
    pub(crate) wanted: Option<[i32; 4]>,
    /// The built context, waiting for adoption (null: none).
    pub(crate) built: *mut c_void,
    pub(crate) building: bool,
    pub(crate) failed: bool,
    /// The FfxErrorCode a failed build returned.
    pub(crate) err: i32,
}

// SAFETY: the context pointer is an opaque handle owned by whoever holds the slot's lock.
unsafe impl Send for WarmSlot {}

/// What [`ready`] found in the warm slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WarmTake {
    /// Nothing was requested.
    None,
    /// A worker is still building it.
    Building,
    /// It was requested and is now taken: the built context (null when the build failed or never ran), the
    /// sizes it is for, and the FfxErrorCode a failed build returned (0 otherwise).
    Taken(*mut c_void, [i32; 4], i32),
}

impl WarmSlot {
    /// Empty.
    pub const fn new() -> Self {
        Self { wanted: None, built: ptr::null_mut(), building: false, failed: false, err: 0 }
    }

    /// Is a request pending, building or built?
    pub(crate) const fn busy(&self) -> bool {
        self.wanted.is_some() || self.building || !self.built.is_null()
    }

    /// A worker claims the request: its sizes, or `None` when none waits (none asked, or another worker took it).
    pub(crate) fn claim(&mut self) -> Option<[i32; 4]> {
        match self.wanted {
            Some(s) if !self.building && self.built.is_null() && !self.failed => {
                self.building = true;
                Some(s)
            }
            _ => None,
        }
    }

    /// The worker's build ended: `ctx` (null on failure) and the error code.
    pub(crate) fn finish(&mut self, ctx: *mut c_void, err: i32) {
        self.building = false;
        if err == 0 && !ctx.is_null() {
            self.built = ctx;
        } else {
            self.failed = true;
            self.err = err;
        }
    }

    /// The game thread takes what was built and empties the slot (unless a worker still builds).
    pub(crate) fn take(&mut self) -> WarmTake {
        if self.building {
            return WarmTake::Building;
        }
        let Some(s) = self.wanted.take() else {
            return WarmTake::None;
        };
        let ctx = core::mem::replace(&mut self.built, ptr::null_mut());
        let err = core::mem::replace(&mut self.err, 0);
        self.failed = false;
        WarmTake::Taken(ctx, s, err)
    }
}

impl Default for WarmSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// FSR's jitter phase count for this ratio. Any thread.
pub fn phase_count(render_w: i32, display_w: i32) -> i32 {
    // SAFETY: a pure function of its two integers in the leaf; it touches no device.
    unsafe { (api().phase_count)(render_w, display_w) }
}

/// Requests a context for these sizes, built by a worker: nothing when FSR has a context, is refused, or already
/// has one requested.
pub(crate) fn prewarm_begin(sh: &Shared, b: &mut Backend, sizes: [i32; 4]) -> Outcome<()> {
    let u = &b.exec.upscale;
    let mut w = sh.warm.lock();
    let [mw, mh, dw, dh] = sizes;
    if vk_fsr_prewarm_allowed(mw, mh, dw, dh, !u.context.is_null(), u.refused.is_some(), w.busy()) {
        w.wanted = Some(sizes);
    }
    Ok(())
}

/// Builds the requested context (worker; false when nothing was requested). The build runs outside the lock.
pub(crate) fn prewarm_run(sh: &Shared) -> Outcome<bool> {
    let Some(sizes) = sh.warm.lock().claim() else {
        return Ok(false);
    };
    let mut ctx: *mut c_void = ptr::null_mut();
    let dev = ffx_device(sh);
    let [mw, mh, dw, dh] = sizes.map(|v| v.max(0) as u32);
    // SAFETY: `dev` names the open device and lives across the call; `ctx` is a valid out pointer. The leaf
    // creates its own objects and records nothing.
    let err = unsafe { (api().fsr_create)(&dev, mw, mh, dw, dh, &mut ctx) };
    sh.warm.lock().finish(ctx, err);
    Ok(true)
}

/// Logs a context made ready.
fn say_ready(sh: &Shared, a: &FsrApi, ctx: *mut c_void, s: [i32; 4]) {
    // SAFETY: `ctx` is a live context of this leaf.
    let vram = unsafe { (a.fsr_vram)(ctx) };
    let fp16 = if sh.gpu.features.fp16 != 0 { " (FP16)" } else { "" };
    let mut line = LineBuf::new();
    let _ = write!(
        line,
        "VkBackend: FSR 3.1 ready{fp16}, up to {}x{} into {}x{}, {:.0} MiB of its own",
        s[0],
        s[1],
        s[2],
        s[3],
        vram as f64 / (1024.0 * 1024.0)
    );
    global_always(line.as_str());
}

/// Makes `ctx` the context for `s`.
fn adopt(sh: &Shared, b: &mut Backend, a: &FsrApi, ctx: *mut c_void, s: [i32; 4]) {
    let u = &mut b.exec.upscale;
    u.context = ctx;
    u.made_for = s;
    u.made = u.made.wrapping_add(1);
    // SAFETY: a constant of the leaf.
    u.ring.reset(unsafe { (a.ring)() });
    say_ready(sh, a, ctx, s);
}

/// Refuses FSR for the device's life, logging why.
fn refuse_for_good(b: &mut Backend, why: String) -> Readiness {
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: {why}");
    global_always(line.as_str());
    b.exec.upscale.refused = Some(why);
    Readiness::Refused
}

/// [`ready`] without the text.
fn readiness(sh: &Shared, b: &mut Backend, s: [i32; 4]) -> Readiness {
    if b.exec.upscale.refused.is_some() {
        return Readiness::Refused;
    }
    // a minimized window asks for nothing to draw: no context can be made for it, and it is no refusal
    if s.iter().any(|&v| v <= 0) {
        return Readiness::Settling;
    }
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.upscale.retired);
    sweep(b, &mut retired, a.fsr_destroy, false);
    b.exec.upscale.retired = retired;

    let u = &mut b.exec.upscale;
    let has_ctx = !u.context.is_null();
    let m = u.made_for;
    let dec = vk_ffx_ready_decision(u.refused.is_some(), has_ctx, m[0], m[1], m[2], m[3], s[0], s[1], s[2], s[3]);
    if dec == FFX_READY_REFUSED {
        return Readiness::Refused;
    }
    if dec == FFX_READY_KEEP {
        vk_size_settle_clear(&mut u.settle);
        return Readiness::Ready;
    }
    // the managed side joins its worker before asking; a build still running is never waited for on this thread
    let taken = sh.warm.lock().take();
    match taken {
        WarmTake::Building => return Readiness::Settling,
        WarmTake::Taken(warm, w, _) if !warm.is_null() => {
            if vk_fsr_warm_matches(has_ctx, w[0], w[1], w[2], w[3], s[0], s[1], s[2], s[3]) {
                adopt(sh, b, a, warm, s);
                return Readiness::Ready;
            }
            // SAFETY: built by this leaf and never current.
            unsafe { (a.fsr_destroy)(warm) };
        }
        WarmTake::Taken(_, w, e) if e != 0 => {
            let mut line = LineBuf::new();
            let _ = write!(
                line,
                "VkBackend: FSR 3.1's prewarm for {}x{} into {}x{} returned FfxErrorCode {e}; making it here",
                w[0], w[1], w[2], w[3]
            );
            global_always(line.as_str());
        }
        _ => {}
    }
    let u = &mut b.exec.upscale;
    if dec == FFX_READY_NEED_REPLACE {
        if !vk_size_settle_step(&mut u.settle, s[0], s[1], s[2], s[3]) {
            return Readiness::Settling;
        }
        let old = core::mem::replace(&mut u.context, ptr::null_mut());
        u.dilated = None;
        let stamp = sync::submits(b, Lane::Graphics);
        b.exec.upscale.retired.push(Retired { ctx: old, stamp });
    }
    let dev = ffx_device(sh);
    let mut ctx: *mut c_void = ptr::null_mut();
    let [mw, mh, dw, dh] = s.map(|v| v as u32);
    // SAFETY: `dev` names the open device and lives across the call; `ctx` is a valid out pointer.
    let e = unsafe { (a.fsr_create)(&dev, mw, mh, dw, dh, &mut ctx) };
    if e != 0 || ctx.is_null() {
        return refuse_for_good(b, format!("FSR 3.1 refused this device: creating its context returned FfxErrorCode {e}"));
    }
    adopt(sh, b, a, ctx, s);
    Readiness::Ready
}

/// Writes what a not-ready answer says.
pub(crate) fn say(r: Readiness, refused: Option<&str>, out: &mut TextOut<'_>) -> bool {
    match r {
        Readiness::Ready => true,
        Readiness::Settling => {
            let _ = out.write_str(SETTLING);
            false
        }
        Readiness::Refused => {
            let _ = out.write_str(refused.unwrap_or(""));
            false
        }
    }
}

/// Is FSR ready for these sizes (max render w, h, display w, h)? Writes why not ("" when ready). A new size
/// replaces the context once it has held, the old one freed once no submit can reach it.
pub(crate) fn ready(sh: &Shared, b: &mut Backend, sizes: [i32; 4], out: &mut TextOut<'_>) -> bool {
    let r = readiness(sh, b, sizes);
    say(r, b.exec.upscale.refused.as_deref(), out)
}

/// Refuses the command with a logged reason.
macro_rules! refuse {
    ($b:expr, $($arg:tt)*) => {
        return Err($b.faults.note(Refusal::BadArg, format_args!($($arg)*)))
    };
}

/// What a pass recorded here would read of `depth` and `motion` to dilate them at `render`, the motion times
/// `mv_scale`.
pub(crate) fn dilate_inputs(b: &mut Backend, depth: ImageId, motion: ImageId, render: [i32; 2], mv_scale: [f32; 2]) -> DilateInputs {
    DilateInputs {
        recording: b.exec.barriers.undo.recording,
        render_w: render[0],
        render_h: render[1],
        mv_scale_x: mv_scale[0].to_bits(),
        mv_scale_y: mv_scale[1].to_bits(),
        depth: depth.0,
        depth_writes: barriers::writes_of(b, depth),
        motion: motion.0,
        motion_writes: barriers::writes_of(b, motion),
    }
}

/// The FSR context that holds the depth and motion dilated from `own`, for frame generation to read in place of its own;
/// `None` when FSR has not dilated them, or something else since.
pub(crate) fn dilated(b: &Backend, own: DilateInputs) -> Option<*mut c_void> {
    let u = &b.exec.upscale;
    vk_fsr_dilated_serves(u.dilated, own).then_some(u.context)
}

/// One FSR dispatch, recorded straight into the list's command buffer: the inputs to SHADER_READ_ONLY and the
/// output to GENERAL first, which is where FSR leaves them again. The caller forgets the bound state and rebinds
/// the bindless set afterwards (FSR binds its own on the compute point).
pub(crate) fn run(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, on_async: bool, c: &UpscaleCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "Upscale inside a render pass");
    }
    if on_async {
        refuse!(b, "Upscale on the async compute queue");
    }
    let ctx = b.exec.upscale.context;
    if ctx.is_null() {
        refuse!(b, "Upscale with no FSR context -- FsrReady was not asked, or refused");
    }
    let a = api();
    let (Some(color), Some(depth), Some(motion), Some(output)) = (
        ffx_image(b, c.color, false),
        ffx_image(b, c.depth, false),
        ffx_image(b, c.motion, false),
        ffx_image(b, c.output, true),
    ) else {
        refuse!(b, "Upscale: a stale image");
    };
    let exposure = if c.exposure.is_null() {
        FfxImage::default()
    } else {
        match ffx_image(b, c.exposure, false) {
            Some(i) => i,
            None => refuse!(b, "Upscale: a stale exposure image"),
        }
    };
    let reactive = if c.reactive.is_null() {
        FfxImage::default()
    } else {
        match ffx_image(b, c.reactive, false) {
            Some(i) => i,
            None => refuse!(b, "Upscale: a stale reactive image"),
        }
    };
    if !is_storage(b, c.output) {
        let label = label_of(&b.res, c.output);
        refuse!(b, "Upscale into {label}, which is not a storage image");
    }
    // past the sizes the context was made for, AMD's dispatch reads and writes outside its own resources
    let m = b.exec.upscale.made_for;
    if c.render_w <= 0
        || c.render_h <= 0
        || c.render_w > m[0]
        || c.render_h > m[1]
        || i64::from(output.width) > i64::from(m[2])
        || i64::from(output.height) > i64::from(m[3])
    {
        refuse!(
            b,
            "Upscale: {}x{} into {}x{} is past the {}x{} into {}x{} its FSR context was made for",
            c.render_w,
            c.render_h,
            output.width,
            output.height,
            m[0],
            m[1],
            m[2],
            m[3]
        );
    }
    let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    record::transition(b, c.color, read, false);
    record::transition(b, c.depth, read, false);
    record::transition(b, c.motion, read, false);
    if !c.exposure.is_null() {
        record::transition(b, c.exposure, read, false);
    }
    if !c.reactive.is_null() {
        record::transition(b, c.reactive, read, false);
    }
    record::transition(b, c.output, vk::ImageLayout::GENERAL, true);
    let next = next_stamp(b);
    let slot = b.exec.upscale.ring.slot();
    let stamp = b.exec.upscale.ring.stamp(slot);
    if !ring_wait(sh, b, cmd, stamp, next) {
        refuse!(b, "Upscale: the dispatch whose FSR constants this one reuses never finished");
    }
    let d = FsrDispatch {
        cmd,
        color,
        depth,
        motion,
        exposure,
        reactive,
        output,
        jitter_x: c.jitter_x,
        jitter_y: c.jitter_y,
        mv_scale_x: c.mv_scale_x,
        mv_scale_y: c.mv_scale_y,
        render_w: c.render_w as u32,
        render_h: c.render_h as u32,
        frame_ms: c.frame_ms,
        camera_near: c.near,
        camera_far: c.far,
        fov_y: c.fov_y,
        reset: u32::from(c.reset != 0),
    };
    let read = dilate_inputs(b, c.depth, c.motion, [c.render_w, c.render_h], [c.mv_scale_x, c.mv_scale_y]);
    // SAFETY: `ctx` is the live context; `d` lives across the call and names live images in the layouts the
    // barriers just flushed into `cmd`, which is recording on the graphics queue outside any rendering.
    let e = unsafe { (a.fsr_dispatch)(ctx, &d) };
    b.exec.upscale.dilated = (e == 0).then_some(read);
    b.exec.upscale.ring.note(slot, next);
    record::written(b, c.output);
    if e != 0 {
        refuse!(b, "Upscale: FSR's dispatch returned FfxErrorCode {e}");
    }
    Ok(())
}

/// Destroys the FSR contexts, retired, current and prewarmed. Precondition: the GPU is idle. A build a worker
/// still runs is left to it (the shim joins its workers before close). Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let a = api();
    let mut retired = core::mem::take(&mut b.exec.upscale.retired);
    sweep(b, &mut retired, a.fsr_destroy, true);
    let ctx = core::mem::replace(&mut b.exec.upscale.context, ptr::null_mut());
    if !ctx.is_null() {
        // SAFETY: the current context; the GPU is idle, so nothing runs it.
        unsafe { (a.fsr_destroy)(ctx) };
    }
    let warm = {
        let mut w = sh.warm.lock();
        if w.building {
            ptr::null_mut()
        } else {
            let built = core::mem::replace(&mut w.built, ptr::null_mut());
            *w = WarmSlot::new();
            built
        }
    };
    if !warm.is_null() {
        // SAFETY: built by this leaf, never adopted, now out of the slot.
        unsafe { (a.fsr_destroy)(warm) };
    }
    b.exec.upscale = Upscale::new();
}

/// Drops the FSR contexts so the next ready question makes one afresh, keeping the made count and lifting no
/// refusal (the resize self-checks' `ForgetUpscalers`). Precondition: the GPU is idle.
pub(crate) fn forget(sh: &Shared, b: &mut Backend) {
    let made = b.exec.upscale.made;
    let refused = b.exec.upscale.refused.take();
    close(sh, b);
    b.exec.upscale.made = made;
    b.exec.upscale.refused = refused;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};
    use core::ptr::NonNull;

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn records_match_the_leafs_layout() {
        assert_eq!(size_of::<FfxDevice>(), 48);
        assert_eq!(offset_of!(FfxDevice, fp16), 40);
        assert_eq!(offset_of!(FfxDevice, packed_dot), 44);
        assert_eq!(size_of::<FfxImage>(), 24);
        assert_eq!(offset_of!(FfxImage, uav), 20);
        assert_eq!(offset_of!(FsrDispatch, color), 8);
        assert_eq!(offset_of!(FsrDispatch, output), 128);
        assert_eq!(offset_of!(FsrDispatch, jitter_x), 152);
        assert_eq!(offset_of!(FsrDispatch, render_w), 168);
        assert_eq!(offset_of!(FsrDispatch, frame_ms), 176);
        assert_eq!(offset_of!(FsrDispatch, reset), 192);
        assert_eq!(size_of::<FsrDispatch>(), 200);
    }

    #[test]
    fn the_ring_cycles_and_restarts_per_context() {
        let mut r = FfxRing::new();
        assert_eq!(r.slot(), 0);
        assert_eq!(r.stamp(0), 0);
        r.reset(3);
        for (k, next) in [10u64, 11, 12].into_iter().enumerate() {
            assert_eq!(r.slot(), k);
            r.note(k, next);
        }
        assert_eq!(r.slot(), 0);
        assert_eq!(r.stamp(0), 10);
        r.restamp(0, 14);
        assert_eq!((r.slot(), r.stamp(0)), (0, 14), "the same dispatch, finishing later");
        r.reset(0);
        assert_eq!(r.stamps.len(), 1);
        assert_eq!((r.slot(), r.stamp(0)), (0, 0));
    }

    #[test]
    fn a_slot_reused_in_this_list_is_not_waited_for() {
        assert!(reused_in_this_list(7, 7));
        assert!(!reused_in_this_list(6, 7));
        assert!(!reused_in_this_list(0, 1));
    }

    #[test]
    fn the_warm_slot_hands_a_build_over_once() {
        let mut w = WarmSlot::new();
        assert!(!w.busy());
        assert_eq!(w.claim(), None);
        assert_eq!(w.take(), WarmTake::None);
        w.wanted = Some([1280, 720, 1920, 1080]);
        assert!(w.busy());
        assert_eq!(w.claim(), Some([1280, 720, 1920, 1080]));
        assert_eq!(w.claim(), None);
        assert_eq!(w.take(), WarmTake::Building);
        let ctx = NonNull::<c_void>::dangling().as_ptr();
        w.finish(ctx, 0);
        assert_eq!(w.claim(), None);
        assert_eq!(w.take(), WarmTake::Taken(ctx, [1280, 720, 1920, 1080], 0));
        assert!(!w.busy());
        assert!(w.built.is_null());
    }

    #[test]
    fn a_failed_build_is_taken_as_nothing_built() {
        let mut w = WarmSlot::new();
        w.wanted = Some([4, 4, 8, 8]);
        assert!(w.claim().is_some());
        w.finish(ptr::null_mut(), -5);
        assert!(w.failed);
        assert_eq!(w.err, -5);
        assert_eq!(w.claim(), None);
        assert_eq!(w.take(), WarmTake::Taken(ptr::null_mut(), [4, 4, 8, 8], -5));
        assert!(!w.failed);
        assert_eq!(w.err, 0);
    }

    #[test]
    fn not_ready_answers_say_why() {
        let mut buf = [0u8; 64];
        let mut t = TextOut::new(&mut buf);
        assert!(say(Readiness::Ready, None, &mut t));
        assert_eq!(t.total(), 0);
        let mut t = TextOut::new(&mut buf);
        assert!(!say(Readiness::Settling, None, &mut t));
        assert_eq!(t.total(), SETTLING.len());
        assert_eq!(&buf[..SETTLING.len()], SETTLING.as_bytes());
        let mut t = TextOut::new(&mut buf);
        assert!(!say(Readiness::Refused, Some("no"), &mut t));
        assert_eq!(&buf[..2], b"no");
    }

}
