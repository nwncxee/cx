//! The swapchain and the screen image.
//!
//! The frame draws into the screen image [`screen`] answers: this frame's window image when the window's size is
//! the frame's and its images can be copied out of, else the spare screen (a `resources` image at the frame's size, made
//! by [`resize`]), which the present blits onto a window image. A frame frame generation is ready for always draws into
//! the spare, so its present can show the frame made before it first (`execute::frame_gen`): it draws both window images
//! and hands them to the pacer ([`crate::device::pacer`]), whose thread presents them. Every other frame is presented
//! here, on the same queue ([`SwapState::queue`]), and takes its window image once the pacer holds none ([`after_pairs`]).
//! The surface is made from the [`NativeWindow`] the shim names on each present and made again when the window changes;
//! [`release_window`] drops it (the window is going away). A chain that goes out of date is remade at the next acquire or
//! present, never mid-frame.
//!
//! A window that refuses a chain for a reason that may pass (minimised, out of date, a lost surface) is asked
//! again once a frame for up to `SWAP_MAX_WAITS` frames while the window keeps its last frame; one that refuses
//! for good is said once and refused for the session (per window).

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;
use ash::vk;
use core::fmt::Write;
use cx_core::graphics::vk::backend::{
    vk_chain_fits, vk_create_refusal_holds, vk_present_mode_for_interval, vk_present_result_action,
    vk_select_present_mode, vk_surface_extent, vk_surface_format_ok, vk_surface_refusal, vk_swapchain_image_count,
    vk_ticks_to_ms, PRESENT_RESULT_FAULT, PRESENT_RESULT_STALE, SURFACE_NO_COLOR_ATTACHMENT,
    SURFACE_NO_TRANSFER_DST, SWAP_IMAGES_DESIRED, SWAP_MAX_WAITS,
};
use cx_core::graphics::vk::barriers::{layout_scope, mesh_scope, ACCESS_NONE, ACQUIRE_STAGES, WRITE_ACCESS};
use cx_core::graphics::vk::sync::ACQUIRE_RING;
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, GraphicsSubmit, Lane, WAIT_TIMEOUT_NS};
use crate::device::pacer::{self, Pair, Shown};
use crate::device::open::QueueRef;
use crate::device::{interlude, latency, slow, stall, timing};
use crate::error::{LineBuf, Outcome};
use crate::execute::{barriers, frame_gen};
use crate::resources::images::{self, Backing, VkImg};
use crate::toolchain::vma::AllocInfo;
use crate::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse, NativeWindow};
use crate::Refusal;

/// What the window's images are made for: drawn, blitted into, and read back where the surface allows.
const SWAP_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw(),
);

/// The spare screen's uses: drawn, sampled by the passes after it, blitted out of and copied into.
const SPARE_USE: ImageUse = ImageUse::from_bits_truncate(
    ImageUse::COLOR_TARGET.bits() | ImageUse::SAMPLED.bits() | ImageUse::COPY_SRC.bits() | ImageUse::COPY_DST.bits(),
);

/// Presents in a row without a generated frame, once the setting is off, after which the chain goes back to its ordinary
/// number of images.
const PAIRLESS_MAX: u32 = 600;

/// Swapchain and screen state.
pub struct SwapState {
    /// The window the surface is over; both 0 before the first present or headless.
    pub(crate) window: NativeWindow,
    pub(crate) surface: vk::SurfaceKHR,
    pub(crate) swapchain: vk::SwapchainKHR,
    /// The chain's images and, index for index, their ids in the images table.
    pub(crate) images: Vec<vk::Image>,
    pub(crate) ids: Vec<ImageId>,
    /// The acquire ring (`ACQUIRE_RING` semaphores, made at open) and one ready semaphore per chain image,
    /// which the present waits.
    pub(crate) acquire_sems: Vec<vk::Semaphore>,
    pub(crate) present_sems: Vec<vk::Semaphore>,
    pub(crate) format: vk::Format,
    pub(crate) extent: vk::Extent2D,
    /// The mode the chain was asked for; what the surface gave may differ, and only the ask is
    /// compared, so a fallback never remakes the chain each frame.
    pub(crate) present_mode: vk::PresentModeKHR,
    /// What [`screen`] answered this frame: a window image, the spare screen, or null before the first ask.
    pub(crate) screen_now: ImageId,
    /// The format every screen image is in, as answered: Unknown before [`resize`] made the spare screen.
    pub(crate) screen_format: Format,
    /// The window's format as the seam names it: the spare screen is made in it.
    pub(crate) fmt: Format,
    /// The spare screen (null before the present target sized it).
    pub(crate) spare: ImageId,
    /// The window image acquired this frame; -1 when none is.
    pub(crate) index: i32,
    /// This frame draws into the spare screen whatever the window offers: frame generation is ready for it.
    pub(crate) spare_only: bool,
    /// The chain was made with the images pairs need ([`images_wanted`]).
    pub(crate) pairs: bool,
    /// The queue a chain made for pairs is presented on, where the device has one to spare that reaches this window.
    pair_queue: Option<QueueRef>,
    /// Presents since the last generated frame, up to [`PAIRLESS_MAX`]; a chain kept for pairs counts none.
    pub(crate) pairless: u32,
    /// The swap interval the last present asked for, which picks the next acquire's present mode.
    pub(crate) interval: i32,
    pub(crate) presents: u64,
    /// The window went out of date under the chain: the next ask remakes it.
    pub(crate) stale: bool,
    /// The surface dictates the chain's extent, so a frame of another size reaches it scaled.
    pub(crate) dictated: bool,
    pub(crate) said_scaled: bool,
    /// The window refused a chain for good (per window).
    pub(crate) refused: bool,
    /// The game has a window the shim found no handles for (as the last present said): there is nothing to make
    /// a surface over, and unlike having no window that is a refusal.
    pub(crate) unpresentable: bool,
    /// The window refused a chain that shares the screen and took one without the ask (per window).
    pub(crate) share_refused: bool,
    /// The surface's extent is zero (minimised): no chain until it is not.
    pub(crate) empty: bool,
    /// Frames the window has refused a chain for a reason that may pass.
    pub(crate) waits: i32,
    /// The frame a waiting or empty window was last asked on (asked at most once a frame).
    pub(crate) tried_at: i64,
    /// The unread present modes were logged: said once a device, not once a chain.
    pub(crate) modes_unread_said: bool,
}

impl SwapState {
    /// No window yet.
    pub fn new() -> Self {
        Self {
            window: NativeWindow { display: 0, window: 0 },
            surface: vk::SurfaceKHR::null(),
            swapchain: vk::SwapchainKHR::null(),
            images: Vec::new(),
            ids: Vec::new(),
            acquire_sems: Vec::new(),
            present_sems: Vec::new(),
            format: vk::Format::UNDEFINED,
            extent: vk::Extent2D { width: 0, height: 0 },
            present_mode: vk::PresentModeKHR::FIFO,
            screen_now: ImageId::NULL,
            screen_format: Format::Unknown,
            fmt: Format::Bgra8,
            spare: ImageId::NULL,
            index: -1,
            spare_only: false,
            pairs: false,
            pair_queue: None,
            pairless: PAIRLESS_MAX,
            interval: 1,
            presents: 0,
            stale: false,
            dictated: false,
            said_scaled: false,
            refused: false,
            unpresentable: false,
            share_refused: false,
            empty: false,
            waits: 0,
            modes_unread_said: false,
            tried_at: -1,
        }
    }

    /// The queue of every present of the live chain, the game thread's, the pacer's and the interlude's: the one for pairs
    /// when the chain was made for them, else `graphics`. On Windows a chain presented from both was seen to stop giving
    /// images back.
    pub(crate) fn queue(&self, graphics: QueueRef) -> QueueRef {
        self.pair_queue.filter(|_| self.pairs).unwrap_or(graphics)
    }

    /// Does the live chain still answer a frame of `w` x `h` in `mode`?
    pub fn fits(&self, mode: vk::PresentModeKHR, w: i32, h: i32) -> bool {
        vk_chain_fits(
            self.swapchain != vk::SwapchainKHR::null(),
            self.stale,
            self.dictated,
            self.present_mode.as_raw(),
            clamp_i32(self.extent.width),
            clamp_i32(self.extent.height),
            mode.as_raw(),
            w,
            h,
        )
    }

    /// A present that showed nothing is withheld, not refused, while the window may still take a chain; a
    /// headless device has nothing to present to and withholds too. A window with no handles Vulkan can take is
    /// refused.
    pub fn withheld(&self) -> bool {
        if self.unpresentable {
            return false;
        }
        self.window.window == 0 || (!self.refused && (self.empty || self.waits > 0))
    }

    /// The window changed: everything said about the old one goes with it.
    pub fn forget_window(&mut self, window: NativeWindow) {
        self.window = window;
        self.refused = false;
        self.share_refused = false;
        self.empty = false;
        self.waits = 0;
        self.tried_at = -1;
        self.stale = false;
    }
}

impl Default for SwapState {
    fn default() -> Self {
        Self::new()
    }
}

/// A `u32` extent edge as the `i32` the seam sizes in (an edge past `i32::MAX` cannot be a frame's).
fn clamp_i32(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

/// The engine's swap interval as a present mode.
fn mode_for(interval: i32) -> vk::PresentModeKHR {
    vk::PresentModeKHR::from_raw(vk_present_mode_for_interval(interval))
}

/// The images a chain is asked for beside the surface's own least number, `least`. A pair takes two: one more than the
/// window needs keeps two pairs on their way at once, so the game draws ahead while one waits for its moment. A window
/// that waits for the blank gets one fewer, since there every image drawn ahead is a refresh of delay.
const fn images_wanted(least: u32, pairs: bool, blank: bool) -> u32 {
    if !pairs {
        SWAP_IMAGES_DESIRED
    } else if blank {
        least.saturating_add(2)
    } else {
        least.saturating_add(3)
    }
}

/// The seam's name for the window format `f`; BGRA when it is neither 8-bit UNORM order.
pub(crate) fn screen_format_of(f: vk::Format) -> Format {
    if f == vk::Format::R8G8B8A8_UNORM {
        Format::Rgba8
    } else {
        Format::Bgra8
    }
}

/// Why a surface whose images support `usage` cannot take the present; `None` when it can.
pub(crate) fn surface_refusal(usage: vk::ImageUsageFlags) -> Option<&'static str> {
    match vk_surface_refusal(usage.as_raw()) {
        SURFACE_NO_COLOR_ATTACHMENT => Some("the surface's images cannot be drawn into"),
        SURFACE_NO_TRANSFER_DST => Some("the surface's images cannot be blitted into"),
        _ => None,
    }
}

/// The seam's use bits for a window image.
fn window_use(readable: bool) -> ImageUse {
    let mut u = ImageUse::COLOR_TARGET | ImageUse::COPY_DST;
    if readable {
        u |= ImageUse::COPY_SRC;
    }
    u
}

/// A single-mip, single-layer 2D image description.
fn desc_2d(fmt: Format, w: i32, h: i32, usage: ImageUse) -> ImageDescFfi {
    ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt: fmt as u8, usage: usage.bits(), w, h, d: 1, mips: 1, layers: 1, samples: 1 }
}

/// The line said when the window refuses Vulkan's present for good.
fn write_refused(out: &mut dyn Write, why: &str, r: vk::Result, waits: i32) {
    let _ = write!(out, "VkBackend: the game window cannot take Vulkan's present -- {why}");
    if r != vk::Result::ERROR_UNKNOWN {
        let _ = write!(out, " ({r:?})");
    }
    if waits > 0 {
        let _ = write!(out, ", after {waits} frame(s) of asking");
    }
}

// ---- the screen ----

/// The present target is sized: [`screen`] has an answer. Asks for no window image.
pub(crate) fn has_screen(b: &Backend) -> bool {
    !b.dev.swap.spare.is_null()
}

/// The spare screen's size, while it lives.
fn spare_size(b: &Backend) -> Option<(i32, i32)> {
    let s = b.dev.swap.spare;
    if s.is_null() {
        return None;
    }
    b.res.images.get(s.0).map(|i| (i.desc.w, i.desc.h))
}

/// The image the frame's last writers draw, top row first in the window's format: this frame's
/// window image, acquired on the first ask (which can wait for one to come free), or the spare screen while there is
/// no window to draw, its size is not the frame's or its images cannot be copied out of. Null before the present
/// target sized it.
pub(crate) fn screen(sh: &Shared, b: &mut Backend) -> Outcome<ImageId> {
    if !b.dev.swap.screen_now.is_null() {
        return Ok(b.dev.swap.screen_now);
    }
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let now = take_screen(sh, b)?;
    b.dev.swap.screen_now = now;
    Ok(now)
}

/// Picks the frame's screen: the next window image when a chain at the frame's size is live and readable,
/// else the spare, as for a frame frame generation is ready for; null before the present target is sized.
fn take_screen(sh: &Shared, b: &mut Backend) -> Outcome<ImageId> {
    let Some((w, h)) = spare_size(b) else { return Ok(ImageId::NULL) };
    let mode = mode_for(b.dev.swap.interval);
    // The spare is read after each step that can make a chain: a chain in another format makes the spare again
    // under a new id.
    if !ensure_swapchain(sh, b, mode, w, h)? {
        return Ok(b.dev.swap.spare);
    }
    let s = &b.dev.swap;
    if s.spare_only || clamp_i32(s.extent.width) != w || clamp_i32(s.extent.height) != h || !window_readable(b) {
        return Ok(b.dev.swap.spare);
    }
    after_pairs(b);
    let Some(idx) = acquire(sh, b)? else { return Ok(b.dev.swap.spare) };
    let Some(&id) = b.dev.swap.ids.get(idx) else { return Ok(b.dev.swap.spare) };
    b.dev.swap.index = idx as i32;
    Ok(id)
}

/// The window's images can be copied out of, as their registered use says (a snapshot reads the screen back).
fn window_readable(b: &Backend) -> bool {
    let Some(first) = b.dev.swap.ids.first() else { return false };
    b.res.images.get(first.0).is_some_and(|i| ImageUse::from_bits_truncate(i.desc.usage).contains(ImageUse::COPY_SRC))
}

/// Waits until every pair is out. A frame shown on its own takes its window image after this, so that nothing is presented
/// between that image's acquire and the submit that waits for it.
fn after_pairs(b: &mut Backend) {
    let since = monotonic_ticks();
    pacer::settle(b);
    slow::note_others(b, since);
}

/// The next window image into the next acquire semaphore, once the submit that last waited that semaphore has
/// finished. `None` (logged) when the window gave none.
fn acquire(sh: &Shared, b: &mut Backend) -> Outcome<Option<usize>> {
    let since = monotonic_ticks();
    interlude::rest(sh, b);
    slow::note_others(b, since);
    // An earlier acquire no submit waited (its wait-out failed, or the window went under it) still owes its
    // semaphore a wait: taking the next ring slot now would forget it and later acquire into a signalled one.
    if sync::acquire_pending(b) {
        match sync::unacquire(sh, b) {
            Ok(()) => {}
            Err(Refusal::DeviceLost) => return Err(Refusal::DeviceLost),
            Err(_) => return Ok(None),
        }
    }
    let slot = match sync::acquire_free(sh, b) {
        Ok(slot) => slot,
        Err(Refusal::DeviceLost) => return Err(Refusal::DeviceLost),
        Err(e) => {
            b.faults.note(Refusal::Driver, format_args!("Present: the acquire semaphore never came free ({e:?})"));
            return Ok(None);
        }
    };
    let Some(&sem) = b.dev.swap.acquire_sems.get(slot) else {
        b.faults.note(Refusal::Driver, format_args!("Present: acquire semaphore {slot} was never made"));
        return Ok(None);
    };
    let t0 = monotonic_ticks();
    let mut r = acquire_next(sh, b, sem);
    if r == Err(vk::Result::ERROR_OUT_OF_DATE_KHR) {
        b.dev.swap.stale = true;
        let (mode, w, h) = {
            let s = &b.dev.swap;
            (s.present_mode, clamp_i32(s.extent.width), clamp_i32(s.extent.height))
        };
        if !ensure_swapchain(sh, b, mode, w, h)? {
            timing::note_acquire_wait(b, vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency()));
            return Ok(None);
        }
        r = acquire_next(sh, b, sem);
    }
    timing::note_acquire_wait(b, vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency()));
    let idx = match r {
        // A suboptimal image still presents; the present's result marks the chain stale.
        Ok((idx, _suboptimal)) => idx as usize,
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            sync::mark_lost(sh, b);
            return Err(Refusal::DeviceLost);
        }
        Err(e) => {
            if e == vk::Result::TIMEOUT {
                stall::say_stall(sh, b, None, 0);
            }
            b.faults.note(Refusal::Driver, format_args!("Present: vkAcquireNextImageKHR returned {e:?}"));
            return Ok(None);
        }
    };
    // The semaphore is signalled from here on, whatever the image turns out to be: a frame that cannot use it
    // waits it out at its present.
    b.dev.sync.timeline.note_acquired(slot);
    let Some(&id) = b.dev.swap.ids.get(idx).filter(|id| !id.is_null()) else {
        b.faults.note(Refusal::Driver, format_args!("Present: vkAcquireNextImageKHR answered image {idx}, which the chain has no id for"));
        return Ok(None);
    };
    // A freshly acquired image's contents are undefined: its first use moves it out of undefined.
    if let Some(img) = b.res.images.get_mut(id.0) {
        img.layout = vk::ImageLayout::UNDEFINED;
    }
    Ok(Some(idx))
}

/// `vkAcquireNextImageKHR` on the live chain into `sem`. While the pacer holds images it may be the only one to give any
/// back, and presenting them takes the lock an acquire holds: the window is then asked without waiting, again and again.
fn acquire_next(sh: &Shared, b: &Backend, sem: vk::Semaphore) -> Result<(u32, bool), vk::Result> {
    let Some(sc) = sh.gpu.ext.swapchain.as_ref() else { return Err(vk::Result::ERROR_EXTENSION_NOT_PRESENT) };
    let chain = b.dev.swap.swapchain;
    if chain == vk::SwapchainKHR::null() {
        return Err(vk::Result::ERROR_OUT_OF_DATE_KHR);
    }
    let t0 = monotonic_ticks();
    loop {
        let paced = pacer::busy(b);
        let r = {
            let _one = sh.graphics.lock();
            // SAFETY: `chain` is the live swapchain and `sem` an unsignalled binary semaphore of the acquire ring
            // (`acquire_free` waited out the submit that last waited it, and a timeout signals nothing); the lock makes
            // this the chain's only caller, and only the game thread uses `sem`.
            unsafe { sc.acquire_next_image(chain, if paced { 0 } else { WAIT_TIMEOUT_NS }, sem, vk::Fence::null()) }
        };
        // asked without waiting, a driver may say either
        if !paced || !matches!(r, Err(vk::Result::NOT_READY | vk::Result::TIMEOUT)) {
            return r;
        }
        if vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency()) * 1e6 > WAIT_TIMEOUT_NS as f64 {
            return Err(vk::Result::TIMEOUT);
        }
        pacer::wait_out(b, 1);
    }
}

/// The present's [`acquire`]. A window whose images all wait for a stalled GPU has none to give in time: the submits are
/// then waited for as any other work is, and the window is asked once more. One that gives none while the GPU has nothing
/// left to do is not waited for again.
fn acquire_to_show(sh: &Shared, b: &mut Backend) -> Outcome<Option<usize>> {
    let got = acquire(sh, b)?;
    if got.is_some() || !sync::graphics_busy(sh, b) {
        return Ok(got);
    }
    let sent = sync::submits(b, Lane::Graphics);
    sync::wait_lane(sh, b, Lane::Graphics, sent)?;
    acquire(sh, b)
}

/// The frame is presented or dropped: the next ask takes a fresh screen.
fn end_screen(b: &mut Backend) {
    b.dev.swap.screen_now = ImageId::NULL;
    b.dev.swap.index = -1;
    b.dev.swap.spare_only = false;
}

// ---- the spare screen ----

/// The frame at `w` x `h`: the spare screen made again at that size in the window's format,
/// display-encoded as the window shows it. The old image dies behind its last use.
pub(crate) fn resize(sh: &Shared, b: &mut Backend, w: i32, h: i32) -> Outcome<()> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    if w <= 0 || h <= 0 {
        return Err(b.faults.note(Refusal::BadArg, format_args!("Present: the frame cannot be {w}x{h}")));
    }
    make_spare(sh, b, w, h)
}

/// Makes the spare screen at `w` x `h` in the window's format, top row first, destroying the one before it.
fn make_spare(sh: &Shared, b: &mut Backend, w: i32, h: i32) -> Outcome<()> {
    let old = b.dev.swap.spare;
    if !old.is_null() {
        if b.dev.swap.screen_now == old {
            b.dev.swap.screen_now = ImageId::NULL;
        }
        b.dev.swap.spare = ImageId::NULL;
        b.dev.swap.screen_format = Format::Unknown;
        // A stale id (already gone) is not this frame's concern.
        let _ = images::destroy(sh, b, old);
    }
    let desc = desc_2d(b.dev.swap.fmt, w, h, SPARE_USE);
    let id = images::create(sh, b, &desc, "spare screen", "", false)?;
    if let Some(img) = b.res.images.get_mut(id.0) {
        img.top_down = true;
    }
    b.dev.swap.spare = id;
    b.dev.swap.screen_format = b.dev.swap.fmt;
    Ok(())
}

/// The drawable size: the spare screen's (the frame's), else the chain's extent, else 0 x 0.
pub(crate) fn frame_size(b: &Backend) -> (i32, i32) {
    spare_size(b).unwrap_or((clamp_i32(b.dev.swap.extent.width), clamp_i32(b.dev.swap.extent.height)))
}

// ---- the present ----

/// Presents the frame: `interval` picks the present mode (0 tears, below 0 relaxes, above 0 waits
/// for the blank), `low_latency` is the knob the latency path follows. Waits the frame `FRAMES_IN_FLIGHT` back, shows
/// the screen, queues any held list, waits out an unused acquire and ends the frame. A present withheld while the
/// window may still take a chain is `Ok`; a device loss refuses. `unpresentable`: the game has a window but the
/// shim found no handles for it (and passes a zero `window`), so a frame that drew is refused rather than withheld.
/// `keep_pairs`: frame generation is on, so a chain made for its pairs stays through loads and menus, which show none.
pub(crate) fn present(
    sh: &Shared,
    b: &mut Backend,
    interval: i32,
    low_latency: bool,
    window: &NativeWindow,
    unpresentable: bool,
    keep_pairs: bool,
) -> Outcome<()> {
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let began = slow::begin(b);
    let paced = take_paced(sh, b);
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    note_window(sh, b, *window)?;
    b.dev.swap.unpresentable = unpresentable && window.window == 0;
    b.dev.swap.interval = interval;
    latency::sync(sh, b, low_latency);
    let before = b.dev.swap.presents;
    let ok = match sync::wait_frame(sh, b) {
        Ok(()) => show_screen(sh, b),
        Err(Refusal::DeviceLost) => Err(Refusal::DeviceLost),
        Err(e) => Err(b.faults.note(
            e,
            format_args!(
                "Present: the frame {} back never finished ({e:?})",
                cx_core::graphics::vk::sync::FRAMES_IN_FLIGHT
            ),
        )),
    };
    // What the frame left behind goes whatever the screen did: a held list not shown, the latency bracket, an
    // acquire no submit waited. Each refuses on its own once the device is lost.
    if !sh.is_lost() {
        let _ = submit_held(sh, b);
        latency::end_render_submit(sh, b);
        let _ = sync::unacquire(sh, b);
    }
    let generated = frame_gen::generated(b);
    note_pairless(&mut b.dev.swap, generated, keep_pairs);
    frame_gen::end_present(b);
    end_screen(b);
    let shown = b.dev.swap.presents != before;
    interlude::presented(sh, b, shown);
    sync::end_frame(sh, b);
    slow::end(b, began);
    // A held list refused anywhere since the last present, here or where something queued it early and went on
    // without it, is a frame the caller believes was drawn, with every write it carried. The present is where
    // the caller hears of it.
    let dropped = b.exec.record.held_dropped.take();
    match (ok, dropped) {
        (Ok(()), Some(e)) => Err(b.faults.note(
            e,
            format_args!("Present: the list held for this frame was refused before it reached the queue ({e:?}, logged above) -- the frame was not drawn"),
        )),
        (ok, _) => ok.and(paced),
    }
}

/// What the pacer's presents since the last frame came to: a window out of date is made again, and any other result
/// refuses this frame's present, as the present that got it would have been.
fn take_paced(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let o = pacer::collect(b);
    b.dev.swap.stale |= o.stale;
    match o.fault {
        None => Ok(()),
        Some(vk::Result::ERROR_DEVICE_LOST) => {
            sync::mark_lost(sh, b);
            Err(Refusal::DeviceLost)
        }
        Some(r) => Err(b.faults.note(Refusal::Driver, format_args!("Present: vkQueuePresentKHR returned {r:?}"))),
    }
}

/// Counts the presents since one with a generated frame; a chain made for pairs is made again, smaller, once there have
/// been [`PAIRLESS_MAX`]. Not while it is to be kept (`keep`): a load screen passes that many in a second or two, and
/// making the chain twice for each load idles the device twice.
fn note_pairless(s: &mut SwapState, generated: bool, keep: bool) {
    s.pairless = if generated || (keep && s.pairs) { 0 } else { s.pairless.saturating_add(1).min(PAIRLESS_MAX) };
    s.stale |= s.pairs && s.pairless == PAIRLESS_MAX;
}

/// The shim names the window on each present: a new one drops the chain and surface over the old (after the
/// GPU is idle) and forgets what the old one refused.
fn note_window(sh: &Shared, b: &mut Backend, window: NativeWindow) -> Outcome<()> {
    if b.dev.swap.window == window {
        return Ok(());
    }
    if b.dev.swap.surface != vk::SurfaceKHR::null() {
        idle(sh, b)?;
        drop_swapchain(sh, b);
        cx_host::runtime::log::global_info("VkBackend: the game window changed -- its swapchain and surface are made again over the new one");
    }
    b.dev.swap.forget_window(window);
    Ok(())
}

/// The pacer's images shown and the interlude at rest, then `vkDeviceWaitIdle`, before a chain or surface goes; a device loss marks it lost.
fn idle(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    pacer::drain(b);
    interlude::rest(sh, b);
    // SAFETY: the device is open; the game thread is the only one left to submit, since the pacer has nothing to present and
    // the interlude shows nothing.
    match unsafe { sh.gpu.device.device_wait_idle() } {
        Ok(()) => Ok(()),
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            sync::mark_lost(sh, b);
            Err(Refusal::DeviceLost)
        }
        // Noted, not refused: a chain dropped behind an unfinished wait is the driver's to refuse.
        Err(r) => {
            b.faults.note(Refusal::Driver, format_args!("vkDeviceWaitIdle returned {r:?} before the swapchain went"));
            Ok(())
        }
    }
}

/// The screen onto a window image and queued for present. `Ok` when nothing was drawn or the
/// present was withheld.
fn show_screen(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    if b.dev.swap.screen_now.is_null() {
        return Ok(());
    }
    let idx = if b.dev.swap.index >= 0 {
        b.dev.swap.index as usize
    } else {
        let Some((w, h)) = spare_size(b) else {
            return Err(b.faults.note(Refusal::Stale, format_args!("Present: the spare screen died before its blit")));
        };
        let mode = mode_for(b.dev.swap.interval);
        if !ensure_swapchain(sh, b, mode, w, h)? {
            return withheld(b);
        }
        if b.dev.swap.spare_only {
            // the frame's list prepares its generation as it is recorded, which is when it is queued
            submit_held(sh, b)?;
            if let Some(p) = frame_gen::prepared(b) {
                if pacer::start(sh, b) {
                    return show_pair(sh, b, p.timed);
                }
                let _ = frame_gen::refuse_for_good(b, "the thread that shows its frames did not start".to_string());
            }
        }
        after_pairs(b);
        match acquire_to_show(sh, b)? {
            Some(i) => i,
            None => return withheld(b),
        }
    };
    // The held list is queued first, on its own; the present's work follows it on the same queue.
    submit_held(sh, b)?;
    let sent = submit_present(sh, b, idx, Show::Frame);
    latency::end_render_submit(sh, b);
    sent?;
    let pid = latency::before_present(sh, b, false);
    let r = queue_present(sh, b, idx, pid);
    latency::after_present(sh, b, pid, r, false);
    match vk_present_result_action(r.as_raw()) {
        PRESENT_RESULT_STALE => b.dev.swap.stale = true,
        PRESENT_RESULT_FAULT => {
            if r == vk::Result::ERROR_DEVICE_LOST {
                sync::mark_lost(sh, b);
                return Err(Refusal::DeviceLost);
            }
            return Err(b.faults.note(Refusal::Driver, format_args!("Present: vkQueuePresentKHR returned {r:?}")));
        }
        _ => {}
    }
    b.dev.swap.presents += 1;
    Ok(())
}

/// What a present's own submit puts on its window image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    /// The frame drawn.
    Frame,
    /// The frame generated between the last one and it, generated by the same submit.
    Generated,
    /// The generated frame once more (`frame_gen::VIEW_ONLY`).
    Again,
}

/// The real frame, or the generated one again when only generated frames are asked for.
fn real_or_again(b: &Backend) -> Show {
    match frame_gen::prepared(b) {
        Some(p) if p.view == frame_gen::VIEW_ONLY && frame_gen::generated(b) => Show::Again,
        _ => Show::Frame,
    }
}

/// The frame made between the last one shown and the prepared one, and the prepared one after it, each drawn onto a window
/// image and handed to the pacer. Waits first until the pair before the last is out, which keeps the game no more than a
/// frame ahead of the window.
fn show_pair(sh: &Shared, b: &mut Backend, timed: bool) -> Outcome<()> {
    if !b.dev.swap.pairs {
        // the chain is made again with the images two pairs need; this frame's own images come from the new one
        b.dev.swap.pairless = 0;
        b.dev.swap.stale = true;
        let Some((w, h)) = spare_size(b) else { return withheld(b) };
        let mode = mode_for(b.dev.swap.interval);
        if !ensure_swapchain(sh, b, mode, w, h)? {
            return withheld(b);
        }
    }
    let t0 = monotonic_ticks();
    pacer::wait_room(b);
    timing::note_acquire_wait(b, vk_ticks_to_ms(monotonic_ticks() - t0, tick_frequency()));
    let made = draw_generated(sh, b, timed)?;
    let chain = b.dev.swap.swapchain;
    let got = acquire_to_show(sh, b)?;
    // a window that went out of date meanwhile took the made frame's image with its chain
    let made = made.filter(|_| b.dev.swap.swapchain == chain);
    let chain = b.dev.swap.swapchain;
    b.exec.frame_gen.shown += u64::from(made.is_some());
    let queue = b.dev.swap.queue(sh.gpu.queues.graphics).queue;
    let hand = |b: &Backend, real: Option<(Shown, u64)>| {
        if let Some((_, stamp)) = made.or(real) {
            pacer::hand(b, Pair { chain, queue, made: made.map(|m| m.0), real: real.map(|r| r.0), stamp });
        }
    };
    let Some(idx) = got else {
        hand(b, None);
        return withheld(b);
    };
    let what = real_or_again(b);
    let sent = submit_present(sh, b, idx, what);
    latency::end_render_submit(sh, b);
    let stamp = match sent {
        Ok(stamp) => stamp,
        Err(e) => {
            hand(b, None);
            // the image was acquired and never presented: only a new chain gives it back
            b.dev.swap.stale = true;
            return Err(e);
        }
    };
    let present_id = latency::before_present(sh, b, true);
    let ready = b.dev.swap.present_sems.get(idx).copied().unwrap_or(vk::Semaphore::null());
    hand(b, Some((Shown { image: idx as u32, ready, present_id }, stamp)));
    latency::after_present(sh, b, present_id, vk::Result::SUCCESS, true);
    b.dev.swap.presents += 1;
    Ok(())
}

/// Generates the frame between the last one shown and the prepared one onto a window image, and answers it with the stamp
/// its submit signals. Only a lost device is an error: a window that gave no image, or a submit refused (logged where it
/// was), shows the real frame alone. `timed`: its GPU time counts into the frame's, as the frame's own list did.
fn draw_generated(sh: &Shared, b: &mut Backend, timed: bool) -> Outcome<Option<(Shown, u64)>> {
    let Some(idx) = acquire_to_show(sh, b)? else { return Ok(None) };
    let latch = timing::time_frame(b);
    timing::set_time_frame(b, timed);
    let sent = submit_present(sh, b, idx, Show::Generated);
    timing::set_time_frame(b, latch);
    match sent {
        Ok(stamp) => {
            let ready = b.dev.swap.present_sems.get(idx).copied().unwrap_or(vk::Semaphore::null());
            Ok(Some((Shown { image: idx as u32, ready, present_id: 0 }, stamp)))
        }
        Err(e) => {
            // the image was acquired and never presented: only a new chain gives it back
            b.dev.swap.stale = true;
            if e == Refusal::DeviceLost { Err(e) } else { Ok(None) }
        }
    }
}

/// A present that showed nothing: withheld while the window may still take a chain, refused once it never will.
fn withheld(b: &mut Backend) -> Outcome<()> {
    if b.dev.swap.withheld() {
        Ok(())
    } else {
        // Said once when the window refused; each frame after only counts.
        Err(b.faults.count_only(Refusal::Unsupported))
    }
}

/// Queues the list held for the present, if one is, through `execute`'s submit,
/// then closes the frame hold that rides it. Its storage goes back to the recorder with its capacity, so a
/// frame allocates nothing.
fn submit_held(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    // one path for the held list wherever it is queued from: the recorder's, which carries the frame's timing
    crate::execute::record::submit_held(sh, b, None)
}

/// Records and queues the present's own work for window image `idx`, showing `what`, and signals the image's ready
/// semaphore. Answers as [`submit_own`] does.
fn submit_present(sh: &Shared, b: &mut Backend, idx: usize, what: Show) -> Outcome<u64> {
    let Some(&ready) = b.dev.swap.present_sems.get(idx) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Present: window image {idx} has no ready semaphore")));
    };
    submit_own(sh, b, ready, |sh, b, cmd| record_present(sh, b, cmd, idx, what))
}

/// The frame a present would generate from the prepared one, with no window image to go on: for a self-check, whose device
/// has no window. The frame's list is queued first, and the present after this one ends the frame.
pub(crate) fn generate_unseen(sh: &Shared, b: &mut Backend) -> Outcome<ImageId> {
    submit_held(sh, b)?;
    submit_own(sh, b, vk::Semaphore::null(), |sh, b, cmd| {
        let mut undo = PresentUndo::default();
        if frame_gen::generate(sh, b, cmd, &mut undo) {
            return Ok(undo);
        }
        undo.restore(b);
        Err(b.faults.note(Refusal::BadArg, format_args!("no frame was generated: none was prepared, or it was refused above")))
    })?;
    Ok(frame_gen::made(b))
}

/// Records and queues work of the present's own: waits the pending acquire, signals `ready` (null: nothing). Answers the
/// graphics value the submit signals. A failed recording or submit puts every layout it moved back.
fn submit_own(
    sh: &Shared,
    b: &mut Backend,
    ready: vk::Semaphore,
    record: impl FnOnce(&Shared, &mut Backend, vk::CommandBuffer) -> Outcome<PresentUndo>,
) -> Outcome<u64> {
    let (slot, sc) = sync::take_slot(sh, b, Lane::Graphics)?;
    let dev = &sh.gpu.device;
    // SAFETY: `take_slot` answers a slot whose last submit has finished, so its pool's command buffer is idle.
    if let Err(r) = unsafe { dev.reset_command_pool(sc.pool, vk::CommandPoolResetFlags::empty()) } {
        return Err(b.faults.note(Refusal::Driver, format_args!("Present: vkResetCommandPool returned {r:?}")));
    }
    let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the buffer was just reset with its pool; the game thread is the only recorder.
    if let Err(r) = unsafe { dev.begin_command_buffer(sc.cmd, &begin) } {
        return Err(b.faults.note(Refusal::Driver, format_args!("Present: vkBeginCommandBuffer returned {r:?}")));
    }
    // The present never goes beside async work: its answer (whether it joined) is not needed.
    let _ = sync::begin_recording(b, Lane::Graphics, false);
    timing::time_begin(sh, b, slot, sc.cmd);
    let recorded = record(sh, b, sc.cmd);
    timing::time_end(sh, b, slot, sc.cmd, recorded.is_ok());
    // SAFETY: `sc.cmd` is recording; nothing records into it after this.
    let ended = unsafe { dev.end_command_buffer(sc.cmd) };
    let undo = match (recorded, ended) {
        (Ok(undo), Ok(())) => undo,
        (Ok(undo), Err(r)) => {
            undo.restore(b);
            sync::end_recording(b);
            timing::submit_failed(b, slot);
            return Err(b.faults.note(Refusal::Driver, format_args!("Present: vkEndCommandBuffer returned {r:?}")));
        }
        (Err(e), _) => {
            sync::end_recording(b);
            timing::submit_failed(b, slot);
            return Err(e);
        }
    };
    let wait = sync::acquire_wait(b);
    let s = GraphicsSubmit {
        wait,
        waits_acquire: wait != vk::Semaphore::null(),
        signal: ready,
        ..GraphicsSubmit::plain(sc.cmd, Some(slot), "vulkan present")
    };
    let submitted = sync::submit_graphics(sh, b, &s);
    sync::end_recording(b);
    match submitted {
        Ok(stamp) => {
            undo.stamp(b, stamp);
            Ok(stamp)
        }
        Err(e) => {
            undo.restore(b);
            Err(e)
        }
    }
}

/// The layouts a present recording moved, to put back when its submit never reached the queue.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PresentUndo {
    moved: [(u32, i32); 8],
    n: usize,
}

impl PresentUndo {
    pub(crate) fn note(&mut self, id: ImageId, old: vk::ImageLayout) {
        if self.n < self.moved.len() {
            self.moved[self.n] = (id.0, old.as_raw());
            self.n += 1;
        }
    }

    /// Every moved image back in the layout it entered with, newest first.
    pub(crate) fn restore(&self, b: &mut Backend) {
        for &(id, old) in self.moved[..self.n].iter().rev() {
            if let Some(img) = b.res.images.get_mut(id) {
                img.layout = vk::ImageLayout::from_raw(old);
            }
        }
    }

    /// The submit reached the queue at graphics `stamp`: the images it touched live at least until it passes.
    pub(crate) fn stamp(&self, b: &mut Backend, stamp: u64) {
        for &(id, _) in &self.moved[..self.n] {
            if let Some(img) = b.res.images.get_mut(id) {
                img.last_use = img.last_use.max(stamp);
            }
        }
    }
}

/// One whole-colour-image layout move. `acquired`: the image is a window image fresh from its acquire, so the move
/// waits the acquire semaphore's stages rather than earlier work.
pub(crate) fn layout_barrier(
    mesh_stages: u64,
    image: vk::Image,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    acquired: bool,
) -> vk::ImageMemoryBarrier2<'static> {
    let (ss, sa) = if acquired {
        (ACQUIRE_STAGES, ACCESS_NONE)
    } else {
        let (s, a) = layout_scope(old.as_raw() as u32);
        mesh_scope(s, a & WRITE_ACCESS, mesh_stages)
    };
    let (ds, da) = {
        let (s, a) = layout_scope(new.as_raw() as u32);
        mesh_scope(s, a, mesh_stages)
    };
    vk::ImageMemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::from_raw(ss))
        .src_access_mask(vk::AccessFlags2::from_raw(sa))
        .dst_stage_mask(vk::PipelineStageFlags2::from_raw(ds))
        .dst_access_mask(vk::AccessFlags2::from_raw(da))
        .old_layout(old)
        .new_layout(new)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })
}

/// Records the present's work for window image `idx` into `cmd`: the window image the frame
/// drew moves to present; otherwise the spare screen, or the generated frame (whose rows run the other way), is blitted
/// onto it (nearest at the same size, linear when scaled) and it moves to present. A frame that cannot be generated shows
/// the spare screen. Updates the tracked layouts and returns what to put back. Precondition: no
/// barrier is pending for either image (a caller recording other work flushed its batch first).
fn record_present(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, idx: usize, what: Show) -> Outcome<PresentUndo> {
    let dev = &sh.gpu.device;
    let ms = sh.gpu.mesh_stages;
    let mut undo = PresentUndo::default();
    let Some(&dst_id) = b.dev.swap.ids.get(idx) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Present: the window image died before its present")));
    };
    let Some(dst) = b.res.images.get(dst_id.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Present: the window image died before its present")));
    };
    let (dst_image, dst_old) = (dst.image, dst.layout);
    let (sw, shh) = (clamp_i32(b.dev.swap.extent.width), clamp_i32(b.dev.swap.extent.height));
    if idx as i32 == b.dev.swap.index {
        let bar = [layout_barrier(ms, dst_image, dst_old, vk::ImageLayout::PRESENT_SRC_KHR, dst_old == vk::ImageLayout::UNDEFINED)];
        // SAFETY: `cmd` is recording; `bar` lives across the call and names a live window image.
        unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&bar)) };
        undo.note(dst_id, dst_old);
        set_layout(b, dst_id, vk::ImageLayout::PRESENT_SRC_KHR);
        return Ok(undo);
    }
    let made = match what {
        Show::Frame => false,
        Show::Again => true,
        Show::Generated => {
            timing::pass_begin(sh, b, cmd, b"frame gen interpolate");
            let ok = frame_gen::generate(sh, b, cmd, &mut undo);
            timing::pass_end(sh, b, cmd);
            ok
        }
    };
    let from = if made { frame_gen::made(b) } else { b.dev.swap.spare };
    let Some(src) = b.res.images.get(from.0).filter(|_| !from.is_null()) else {
        undo.restore(b);
        return Err(b.faults.note(Refusal::Stale, format_args!("Present: the spare screen died before its blit")));
    };
    let (src_image, src_old, src_w, src_h) = (src.image, src.layout, src.desc.w, src.desc.h);
    let into = [
        layout_barrier(ms, src_image, src_old, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false),
        layout_barrier(ms, dst_image, dst_old, vk::ImageLayout::TRANSFER_DST_OPTIMAL, dst_old == vk::ImageLayout::UNDEFINED),
    ];
    let color = vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 };
    let blit = vk::ImageBlit {
        src_subresource: color,
        src_offsets: [
            vk::Offset3D { x: 0, y: if made { src_h } else { 0 }, z: 0 },
            vk::Offset3D { x: src_w, y: if made { 0 } else { src_h }, z: 1 },
        ],
        dst_subresource: color,
        dst_offsets: [vk::Offset3D { x: 0, y: 0, z: 0 }, vk::Offset3D { x: sw, y: shh, z: 1 }],
    };
    let filter = if src_w == sw && src_h == shh { vk::Filter::NEAREST } else { vk::Filter::LINEAR };
    let out = [layout_barrier(ms, dst_image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR, false)];
    // SAFETY: `cmd` is recording; both images are live (the source is `resources`'s, the window image the chain's) and
    // in the layouts the barriers before the blit name; every array passed lives across its call.
    unsafe {
        dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&into));
        dev.cmd_blit_image(
            cmd,
            src_image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            dst_image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            core::slice::from_ref(&blit),
            filter,
        );
        dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&out));
    }
    undo.note(from, src_old);
    undo.note(dst_id, dst_old);
    barriers::settle(b, from, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
    set_layout(b, dst_id, vk::ImageLayout::PRESENT_SRC_KHR);
    Ok(undo)
}

fn set_layout(b: &mut Backend, id: ImageId, layout: vk::ImageLayout) {
    if let Some(img) = b.res.images.get_mut(id.0) {
        img.layout = layout;
    }
}

/// Window image `idx` to the window once its ready semaphore signals, with the latency present
/// id chained when non-zero. Suboptimal comes back as `SUBOPTIMAL_KHR`.
fn queue_present(sh: &Shared, b: &mut Backend, idx: usize, present_id: u64) -> vk::Result {
    let Some(sc) = sh.gpu.ext.swapchain.as_ref() else { return vk::Result::ERROR_EXTENSION_NOT_PRESENT };
    let s = &b.dev.swap;
    let Some(&ready) = s.present_sems.get(idx) else { return vk::Result::ERROR_OUT_OF_DATE_KHR };
    let queue = s.queue(sh.gpu.queues.graphics).queue;
    let asked = monotonic_ticks();
    let _one = sh.graphics.lock();
    let since = monotonic_ticks();
    // SAFETY: the chain and its ready semaphore are live, and the lock makes this the queue's and the chain's only caller.
    let r = unsafe { queue_image(sc, queue, s.swapchain, &Shown { image: idx as u32, ready, present_id }) };
    slow::note_show(b, asked, since);
    r
}

/// `vkQueuePresentKHR` of one image, for [`queue_present`] and the pacer.
///
/// # Safety
/// `queue` and `chain` are live and in no other thread's use, `s` is an image acquired from `chain`, and a submit
/// signals its `ready`.
pub(crate) unsafe fn queue_image(sc: &ash::khr::swapchain::Device, queue: vk::Queue, chain: vk::SwapchainKHR, s: &Shown) -> vk::Result {
    let waits = [s.ready];
    let chains = [chain];
    let indices = [s.image];
    let ids = [s.present_id];
    let mut pid = vk::PresentIdKHR::default().present_ids(&ids);
    let mut info = vk::PresentInfoKHR::default().wait_semaphores(&waits).swapchains(&chains).image_indices(&indices);
    if s.present_id != 0 {
        info = info.push_next(&mut pid);
    }
    // SAFETY: every array `info` points at (and the chained present id) lives across the call; the rest is the caller's
    // contract.
    match unsafe { sc.queue_present(queue, &info) } {
        Ok(false) => vk::Result::SUCCESS,
        Ok(true) => vk::Result::SUBOPTIMAL_KHR,
        Err(r) => r,
    }
}

// ---- the chain ----

/// Why a chain or surface was not made.
enum Fail {
    /// The device was lost (already marked).
    Lost,
    /// Refused with this result (`ERROR_UNKNOWN` when no Vulkan call refused it); the reason is in the caller's line.
    Refused(vk::Result),
}

/// The surface on first ask, and a chain for `mode` at the frame's size, made again when the window went stale or
/// the mode or size changed. A refusal that holds is said once and holds for the window; one
/// that may pass is said once and asked again every frame until the window takes a chain.
fn ensure_swapchain(sh: &Shared, b: &mut Backend, mode: vk::PresentModeKHR, w: i32, h: i32) -> Outcome<bool> {
    let s = &mut b.dev.swap;
    if s.refused || s.window.window == 0 {
        return Ok(false);
    }
    if s.fits(mode, w, h) {
        if (clamp_i32(s.extent.width), clamp_i32(s.extent.height)) != (w, h) {
            say_scaled(s, w, h);
        }
        return Ok(true);
    }
    let frames = b.dev.sync.timeline.frames;
    let s = &mut b.dev.swap;
    if (s.empty || s.waits > 0) && s.tried_at == frames {
        return Ok(false);
    }
    s.tried_at = frames;
    let mut why = LineBuf::new();
    let made = if s.surface == vk::SurfaceKHR::null() { make_surface(sh, b, &mut why) } else { Ok(()) };
    let made = made.and_then(|()| make_swapchain(sh, b, mode, w, h, &mut why));
    let s = &mut b.dev.swap;
    let r = match made {
        Ok(()) => {
            if s.waits > 0 && !s.empty {
                let mut l = LineBuf::new();
                let _ = write!(l, "VkBackend: the window took a swapchain again after {} frame(s) -- Vulkan presents the frame", s.waits);
                cx_host::runtime::log::global_always(l.as_str());
            }
            if !s.empty {
                s.waits = 0;
            }
            return Ok(!s.empty);
        }
        Err(Fail::Lost) => return Err(Refusal::DeviceLost),
        Err(Fail::Refused(r)) => r,
    };
    if !vk_create_refusal_holds(r.as_raw(), s.waits) {
        if r == vk::Result::ERROR_SURFACE_LOST_KHR {
            idle(sh, b)?;
            drop_swapchain(sh, b);
        }
        let s = &mut b.dev.swap;
        if s.waits == 0 {
            let mut l = LineBuf::new();
            let _ = write!(
                l,
                "VkBackend: the window refused a swapchain for now -- {} ({r:?}); each frame asks again for up to {SWAP_MAX_WAITS}, and the window keeps its last frame until one is made",
                why.as_str()
            );
            cx_host::runtime::log::global_always(l.as_str());
        }
        s.waits = s.waits.saturating_add(1);
        return Ok(false);
    }
    s.refused = true;
    let mut l = LineBuf::new();
    write_refused(&mut l, why.as_str(), r, s.waits);
    cx_host::runtime::log::global_always(l.as_str());
    Ok(false)
}

/// Said once per chain: the window holds a size the frame is not, so the frame reaches it through the spare
/// screen's scaled blit.
fn say_scaled(s: &mut SwapState, w: i32, h: i32) {
    if s.said_scaled {
        return;
    }
    s.said_scaled = true;
    let mut l = LineBuf::new();
    let _ = write!(
        l,
        "VkBackend: the window holds {}x{} and the frame is {w}x{h} -- the surface dictates its extent, so the chain stays and the frame reaches the window scaled",
        s.extent.width, s.extent.height
    );
    cx_host::runtime::log::global_always(l.as_str());
}

/// The surface over the game's window; the graphics family must be able to present to it.
fn make_surface(sh: &Shared, b: &mut Backend, why: &mut LineBuf) -> Result<(), Fail> {
    let win = b.dev.swap.window;
    let Some(surf) = sh.gpu.ext.surface.as_ref() else {
        let _ = why.write_str("VK_KHR_surface is not enabled");
        return Err(Fail::Refused(vk::Result::ERROR_UNKNOWN));
    };
    let Some(surface) = create_os_surface(sh, win, why)? else {
        return Err(Fail::Refused(vk::Result::ERROR_UNKNOWN));
    };
    let family = sh.gpu.queues.graphics.family;
    // SAFETY: `surface` was just made over a live window; `phys` and `family` are the device's.
    let can = unsafe { surf.get_physical_device_surface_support(sh.gpu.phys, family, surface) };
    match can {
        Ok(true) => {
            let spare = sh.gpu.queues.present;
            // SAFETY: as above, and `present` is a queue of this device's.
            let fits = |q: &QueueRef| unsafe { surf.get_physical_device_surface_support(sh.gpu.phys, q.family, surface) } == Ok(true);
            b.dev.swap.pair_queue = spare.filter(|q| q.family == family || fits(q));
            b.dev.swap.surface = surface;
            Ok(())
        }
        Ok(false) | Err(_) => {
            // SAFETY: nothing else holds the surface made above.
            unsafe { surf.destroy_surface(surface, None) };
            if can == Err(vk::Result::ERROR_DEVICE_LOST) {
                sync::mark_lost(sh, b);
                return Err(Fail::Lost);
            }
            let _ = write!(why, "queue family {family} cannot present to the window");
            Err(Fail::Refused(vk::Result::ERROR_UNKNOWN))
        }
    }
}

/// The OS surface over `win` (Win32: `display` is the `HINSTANCE`, `window` the `HWND`). `Ok(None)` with `why`
/// written when the extension is off; `Err` when the driver refused it.
#[cfg(windows)]
fn create_os_surface(sh: &Shared, win: NativeWindow, why: &mut LineBuf) -> Result<Option<vk::SurfaceKHR>, Fail> {
    let Some(w32) = sh.gpu.ext.win32_surface.as_ref() else {
        let _ = why.write_str("VK_KHR_win32_surface is not enabled");
        return Ok(None);
    };
    let ci = vk::Win32SurfaceCreateInfoKHR::default().hinstance(win.display as vk::HINSTANCE).hwnd(win.window as vk::HWND);
    // SAFETY: the shim names a live window and the module that owns it; `ci` lives across the call.
    match unsafe { w32.create_win32_surface(&ci, None) } {
        Ok(s) => Ok(Some(s)),
        Err(r) => {
            let _ = why.write_str("the window surface was refused");
            Err(Fail::Refused(r))
        }
    }
}

/// The OS surface over `win` (Xlib: `display` is the `Display*`, `window` the XID). `Ok(None)` with `why` written when
/// the extension is off; `Err` when the driver refused it.
#[cfg(not(windows))]
fn create_os_surface(sh: &Shared, win: NativeWindow, why: &mut LineBuf) -> Result<Option<vk::SurfaceKHR>, Fail> {
    let Some(xlib) = sh.gpu.ext.xlib_surface.as_ref() else {
        let _ = why.write_str("VK_KHR_xlib_surface is not enabled");
        return Ok(None);
    };
    let ci = vk::XlibSurfaceCreateInfoKHR::default()
        .dpy(win.display as usize as *mut vk::Display)
        .window(win.window as vk::Window);
    // SAFETY: the shim names a live X display and window; `ci` lives across the call.
    match unsafe { xlib.create_xlib_surface(&ci, None) } {
        Ok(s) => Ok(Some(s)),
        Err(r) => {
            let _ = why.write_str("the window surface was refused");
            Err(Fail::Refused(r))
        }
    }
}

/// The surface's 8-bit UNORM format, BGRA or RGBA, in the sRGB-nonlinear space the frame is already encoded for;
/// an sRGB format would encode it twice. `None` when it offers neither.
fn pick_format(formats: &[vk::SurfaceFormatKHR]) -> Option<vk::SurfaceFormatKHR> {
    formats.iter().copied().find(|f| vk_surface_format_ok(f.format.as_raw(), f.color_space.as_raw()))
}

/// A surface query failed with `r`: a lost device is marked; anything else refuses the chain with the query's own
/// result, so a surface that was only lost is asked again rather than refused for the session.
fn query_failed(sh: &Shared, b: &mut Backend, r: vk::Result, what: &str, why: &mut LineBuf) -> Fail {
    if r == vk::Result::ERROR_DEVICE_LOST {
        sync::mark_lost(sh, b);
        return Fail::Lost;
    }
    let _ = why.write_str(what);
    Fail::Refused(r)
}

/// Whether a failed present-modes query ends the chain's making: the device or the surface is gone. Any other
/// failure leaves a surface that still presents FIFO.
fn modes_error_ends(r: vk::Result) -> bool {
    r == vk::Result::ERROR_DEVICE_LOST || r == vk::Result::ERROR_SURFACE_LOST_KHR
}

/// A chain for `want` at the surface's size (the frame's, where the surface leaves it open), replacing the old one.
/// `Ok` also when the surface is empty (minimised): no chain then, and the window is stale.
/// Cold: a resize, a mode change, or once a frame while the window is minimised or waiting.
fn make_swapchain(
    sh: &Shared,
    b: &mut Backend,
    want: vk::PresentModeKHR,
    w: i32,
    h: i32,
    why: &mut LineBuf,
) -> Result<(), Fail> {
    let (Some(surf), Some(sc)) = (sh.gpu.ext.surface.as_ref(), sh.gpu.ext.swapchain.as_ref()) else {
        let _ = why.write_str("VK_KHR_swapchain is not enabled");
        return Err(Fail::Refused(vk::Result::ERROR_UNKNOWN));
    };
    idle(sh, b).map_err(|_| Fail::Lost)?;
    let surface = b.dev.swap.surface;
    let phys = sh.gpu.phys;
    // SAFETY: `surface` is live and was made over this instance; `phys` is the device's.
    let caps = match unsafe { surf.get_physical_device_surface_capabilities(phys, surface) } {
        Ok(c) => c,
        Err(r) => return Err(query_failed(sh, b, r, "the surface's capabilities did not read", why)),
    };
    if let Some(no) = surface_refusal(caps.supported_usage_flags) {
        let _ = why.write_str(no);
        return Err(Fail::Refused(vk::Result::ERROR_UNKNOWN));
    }
    // SAFETY: as above.
    let formats = match unsafe { surf.get_physical_device_surface_formats(phys, surface) } {
        Ok(f) => f,
        Err(r) => return Err(query_failed(sh, b, r, "the surface's formats did not read", why)),
    };
    let Some(fmt) = pick_format(&formats) else {
        let _ = why.write_str("the surface offers no 8-bit UNORM format");
        return Err(Fail::Refused(vk::Result::ERROR_UNKNOWN));
    };
    // SAFETY: as above.
    let modes = match unsafe { surf.get_physical_device_surface_present_modes(phys, surface) } {
        Ok(m) => m,
        Err(r) if modes_error_ends(r) => {
            return Err(query_failed(sh, b, r, "the surface's present modes did not read", why));
        }
        // FIFO is the one mode every surface has, so a driver that cannot list its modes still presents: an empty
        // list picks it below.
        Err(r) => {
            if !b.dev.swap.modes_unread_said {
                b.dev.swap.modes_unread_said = true;
                let mut l = LineBuf::new();
                let _ = write!(l, "VkBackend: the surface's present modes did not read ({r:?}) -- presenting FIFO (vsync), the mode every surface has");
                cx_host::runtime::log::global_always(l.as_str());
            }
            Vec::new()
        }
    };
    let has_want = modes.contains(&want);
    let has_mailbox = !has_want && want == vk::PresentModeKHR::IMMEDIATE && modes.contains(&vk::PresentModeKHR::MAILBOX);
    let mode = vk::PresentModeKHR::from_raw(vk_select_present_mode(want.as_raw(), has_want, has_mailbox));
    let ext = vk_surface_extent(
        caps.current_extent.width,
        caps.current_extent.height,
        caps.min_image_extent.width,
        caps.min_image_extent.height,
        caps.max_image_extent.width,
        caps.max_image_extent.height,
        w,
        h,
    );
    let s = &mut b.dev.swap;
    s.empty = ext.empty != 0;
    if s.empty {
        s.stale = true;
        return Ok(());
    }
    s.dictated = ext.dictated != 0;
    s.said_scaled = false;
    s.pairs = s.pairless < PAIRLESS_MAX;
    let wanted = images_wanted(caps.min_image_count, s.pairs, mode != vk::PresentModeKHR::IMMEDIATE);
    let count = vk_swapchain_image_count(caps.min_image_count, caps.max_image_count, wanted);
    let old = s.swapchain;
    let mut share = sh.gpu.ext.share_screen && !s.share_refused;
    let graphics = sh.gpu.queues.graphics;
    let shown_by = s.queue(graphics).family;
    let shared = (shown_by != graphics.family).then_some([graphics.family, shown_by]);
    let mut want_lat = latency::wants_swapchain_mode(b);
    let mut lat = vk::SwapchainLatencyCreateInfoNV::default().latency_mode_enable(true);
    let mut never_alone =
        vk::SurfaceFullScreenExclusiveInfoEXT::default().full_screen_exclusive(vk::FullScreenExclusiveEXT::DISALLOWED);
    let composite = if caps.supported_composite_alpha.contains(vk::CompositeAlphaFlagsKHR::OPAQUE) {
        vk::CompositeAlphaFlagsKHR::OPAQUE
    } else {
        vk::CompositeAlphaFlagsKHR::INHERIT
    };
    let extent = vk::Extent2D { width: ext.width, height: ext.height };
    let base = vk::SwapchainCreateInfoKHR::default()
        .surface(surface)
        .min_image_count(count)
        .image_format(fmt.format)
        .image_color_space(fmt.color_space)
        .image_extent(extent)
        .image_array_layers(1)
        .image_usage(SWAP_USAGE & caps.supported_usage_flags)
        .image_sharing_mode(if shared.is_some() { vk::SharingMode::CONCURRENT } else { vk::SharingMode::EXCLUSIVE })
        .queue_family_indices(shared.as_ref().map_or(&[], |f| &f[..]))
        .pre_transform(caps.current_transform)
        .composite_alpha(composite)
        .present_mode(mode)
        .clipped(true);
    let first = {
        let mut ci = base.old_swapchain(old);
        if want_lat {
            ci = ci.push_next(&mut lat);
        }
        if share {
            ci = ci.push_next(&mut never_alone);
        }
        // SAFETY: `ci` and the chained infos live across the call, each with its extension enabled; `surface` and
        // `old` (or null) are live and the device is idle.
        unsafe { sc.create_swapchain(&ci, None) }
    };
    // The create retires `old` whether or not it succeeded (VUID-VkSwapchainCreateInfoKHR-oldSwapchain-01933), so
    // the old chain goes now either way; a retry passes no old chain.
    drop_chain(sh, b);
    let first = match first {
        Err(e) if share && e != vk::Result::ERROR_DEVICE_LOST && vk_create_refusal_holds(e.as_raw(), b.dev.swap.waits) => {
            // A window is worth more than sharing the screen: ask once more without it.
            let mut ci = base;
            if want_lat {
                ci = ci.push_next(&mut lat);
            }
            share = false;
            // SAFETY: as the first create, naming no old chain.
            let again = unsafe { sc.create_swapchain(&ci, None) };
            if again.is_ok() {
                b.dev.swap.share_refused = true;
                let mut l = LineBuf::new();
                let _ = write!(l, "VkBackend: [present] the window refused alloy.sharescreen ({e:?}) and took a swapchain without it");
                cx_host::runtime::log::global_always(l.as_str());
            }
            again
        }
        r => r,
    };
    let made = match first {
        Ok(chain) => Ok(chain),
        Err(first_err) if want_lat && vk_create_refusal_holds(first_err.as_raw(), b.dev.swap.waits) => {
            // Some WSI surfaces (hybrid, unusual) refuse VkSwapchainLatencyCreateInfoNV: ask once more without it.
            // SAFETY: `base` chains nothing and names no old chain; the surface is live, the device idle.
            match unsafe { sc.create_swapchain(&base, None) } {
                Ok(chain) => {
                    want_lat = false;
                    latency::stand_down(
                        b,
                        format_args!("vkCreateSwapchainKHR refused VkSwapchainLatencyCreateInfoNV ({first_err:?}), succeeded without it"),
                    );
                    Ok(chain)
                }
                Err(_) => Err(first_err),
            }
        }
        Err(r) => Err(r),
    };
    let chain = match made {
        Ok(c) => c,
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            sync::mark_lost(sh, b);
            return Err(Fail::Lost);
        }
        Err(r) => {
            let _ = why.write_str("vkCreateSwapchainKHR refused it");
            return Err(Fail::Refused(r));
        }
    };
    // SAFETY: `chain` was just made by this device.
    let images = match unsafe { sc.get_swapchain_images(chain) } {
        Ok(i) => i,
        Err(r) => {
            // SAFETY: nothing uses the chain yet.
            unsafe { sc.destroy_swapchain(chain, None) };
            let _ = why.write_str("the swapchain's images did not read");
            return Err(Fail::Refused(r));
        }
    };
    let mut ready = Vec::with_capacity(images.len());
    for _ in 0..images.len() {
        match sync::make_binary(sh) {
            Ok(sem) => ready.push(sem),
            Err(_) => {
                for sem in ready {
                    // SAFETY: made above; nothing waits or signals it.
                    unsafe { sh.gpu.device.destroy_semaphore(sem, None) };
                }
                // SAFETY: nothing uses the chain yet.
                unsafe { sc.destroy_swapchain(chain, None) };
                let _ = why.write_str("the swapchain's semaphores were refused");
                return Err(Fail::Refused(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY));
            }
        }
    }
    for (i, sem) in ready.iter().enumerate() {
        crate::device::labels::name_object(sh, *sem, &format!("window image {i} ready"));
    }
    {
        let s = &mut b.dev.swap;
        s.swapchain = chain;
        s.present_sems = ready;
        s.format = fmt.format;
        s.present_mode = want;
        s.extent = extent;
        s.stale = false;
    }
    if want_lat {
        latency::arm_swapchain(sh, b);
    }
    let sf = screen_format_of(fmt.format);
    let readable = caps.supported_usage_flags.contains(vk::ImageUsageFlags::TRANSFER_SRC);
    if let Err(r) = register_window_images(sh, b, &images, fmt.format, sf, readable) {
        // A chain with an image no pass can target would hand that image out at an acquire with nothing to draw
        // it with: the whole chain goes instead. Nothing was submitted since the idle wait above.
        drop_chain(sh, b);
        let _ = why.write_str("a window image could not be registered");
        return Err(Fail::Refused(r));
    }
    b.dev.swap.images = images;
    if sf != b.dev.swap.fmt {
        b.dev.swap.fmt = sf;
        if let Some((sw, shh)) = spare_size(b) {
            // A spare the new format refuses leaves the present target unsized; the next resize asks again.
            let _ = make_spare(sh, b, sw, shh);
        }
    }
    let mut l = LineBuf::new();
    let s = &b.dev.swap;
    let _ = write!(
        l,
        "VkBackend: swapchain {}x{} {:?}, {} images, {mode:?} (asked {want:?}) -- Vulkan presents the frame{}",
        s.extent.width,
        s.extent.height,
        fmt.format,
        s.images.len(),
        if share { ", never with the screen to itself (alloy.sharescreen)" } else { "" }
    );
    cx_host::runtime::log::global_info(l.as_str());
    Ok(())
}

/// The window's images as ids the passes target, top row first; replaces any from the
/// last chain. `Err` with the result when an image's view or its place in the images table was refused (said as a
/// fault); the ids registered before it stay in the swap state for the caller's [`drop_chain`].
fn register_window_images(
    sh: &Shared,
    b: &mut Backend,
    images: &[vk::Image],
    vk_fmt: vk::Format,
    f: Format,
    readable: bool,
) -> Result<(), vk::Result> {
    drop_window_images(sh, b);
    let (w, h) = (clamp_i32(b.dev.swap.extent.width), clamp_i32(b.dev.swap.extent.height));
    let desc = desc_2d(f, w, h, window_use(readable));
    let mut ids = Vec::with_capacity(images.len());
    for (i, &image) in images.iter().enumerate() {
        let ci = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(vk_fmt)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        // SAFETY: `image` is one of the live chain's images; `ci` lives across the call.
        let view = match unsafe { sh.gpu.device.create_image_view(&ci, None) } {
            Ok(v) => v,
            Err(r) => {
                b.faults.note(Refusal::Driver, format_args!("Present: window image {i}'s view was refused ({r:?})"));
                b.dev.swap.ids = ids;
                return Err(r);
            }
        };
        let img = VkImg {
            image,
            backing: Backing::Swapchain,
            info: AllocInfo {
                memory_type: 0,
                memory: vk::DeviceMemory::null(),
                offset: 0,
                size: 0,
                mapped: core::ptr::null_mut(),
            },
            desc,
            view,
            layer_views: Vec::new(),
            layout: vk::ImageLayout::UNDEFINED,
            top_down: true,
            moves: 0,
            label: format!("window image {i}"),
            last_use: 0,
        };
        match b.res.images.try_add(img) {
            Ok(id) => ids.push(ImageId(id)),
            Err(img) => {
                // SAFETY: the view was made above and nothing refers to it.
                unsafe { sh.gpu.device.destroy_image_view(img.view, None) };
                b.faults.note(Refusal::NoRoom, format_args!("Present: the images table has no room for window image {i}"));
                b.dev.swap.ids = ids;
                return Err(vk::Result::ERROR_TOO_MANY_OBJECTS);
            }
        }
    }
    b.dev.swap.ids = ids;
    Ok(())
}

/// The window images' ids and views. The caller has waited the device idle. They carry no
/// sampled or storage use, so no descriptor set holds their views.
fn drop_window_images(sh: &Shared, b: &mut Backend) {
    let ids = core::mem::take(&mut b.dev.swap.ids);
    for id in &ids {
        if id.is_null() {
            continue;
        }
        if let Some(img) = b.res.images.remove(id.0) {
            // SAFETY: the device is idle and the id is gone, so nothing records with the view again.
            unsafe { sh.gpu.device.destroy_image_view(img.view, None) };
        }
    }
    if b.dev.swap.index >= 0 {
        end_screen(b);
    } else if ids.contains(&b.dev.swap.screen_now) {
        b.dev.swap.screen_now = ImageId::NULL;
    }
}

/// The chain, its window images and its ready semaphores. The caller has waited the device idle.
fn drop_chain(sh: &Shared, b: &mut Backend) {
    latency::reset_swapchain(b);
    drop_window_images(sh, b);
    for sem in core::mem::take(&mut b.dev.swap.present_sems) {
        // SAFETY: the device is idle; the chain these signalled for goes below.
        unsafe { sh.gpu.device.destroy_semaphore(sem, None) };
    }
    let chain = core::mem::replace(&mut b.dev.swap.swapchain, vk::SwapchainKHR::null());
    if chain != vk::SwapchainKHR::null() {
        if let Some(sc) = sh.gpu.ext.swapchain.as_ref() {
            // SAFETY: the device is idle and no image of the chain is held by a recording.
            unsafe { sc.destroy_swapchain(chain, None) };
        }
    }
    b.dev.swap.images.clear();
}

/// The chain and the surface. The caller has waited the device idle.
fn drop_swapchain(sh: &Shared, b: &mut Backend) {
    drop_chain(sh, b);
    let surface = core::mem::replace(&mut b.dev.swap.surface, vk::SurfaceKHR::null());
    if surface != vk::SurfaceKHR::null() {
        if let Some(surf) = sh.gpu.ext.surface.as_ref() {
            // SAFETY: the chain over it is gone; nothing else holds the surface.
            unsafe { surf.destroy_surface(surface, None) };
        }
    }
}

/// The window is being destroyed: the chain and the surface over it go now, while its display
/// is still open, rather than in the driver's exit handler after the window system closed it. A later present
/// makes them again.
pub(crate) fn release_window(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    if b.dev.swap.surface == vk::SurfaceKHR::null() {
        return Ok(());
    }
    let idled = if sh.is_lost() { Ok(()) } else { idle(sh, b) };
    drop_swapchain(sh, b);
    let mut l = LineBuf::new();
    let _ = write!(
        l,
        "VkBackend: the window is going -- its swapchain and surface released after {} present(s)",
        b.dev.swap.presents
    );
    cx_host::runtime::log::global_always(l.as_str());
    idled
}

// ---- open and close ----

/// Makes the acquire ring's semaphores (`ACQUIRE_RING`: one more than the frames in flight can hold, so an early acquire
/// never reuses the one the oldest frame's submit may still wait on). On `Err` `why` names it; [`close_swap`]
/// releases what was made.
pub(crate) fn open_swap(sh: &Shared, b: &mut Backend, why: &mut LineBuf) -> Outcome<()> {
    b.dev.swap.acquire_sems.reserve_exact(ACQUIRE_RING);
    for i in 0..ACQUIRE_RING {
        match sync::make_binary(sh) {
            Ok(sem) => {
                crate::device::labels::name_object(sh, sem, &format!("acquire {i}"));
                b.dev.swap.acquire_sems.push(sem);
            }
            Err(e) => {
                let _ = write!(why, "the acquire semaphores were refused");
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Drops the chain, the surface and the acquire ring (close; the device is idle or lost). The spare screen is a
/// `resources` image and goes with its tables. Idempotent.
pub(crate) fn close_swap(sh: &Shared, b: &mut Backend) {
    drop_swapchain(sh, b);
    for sem in core::mem::take(&mut b.dev.swap.acquire_sems) {
        // SAFETY: the device is idle; no acquire or submit uses the ring any more.
        unsafe { sh.gpu.device.destroy_semaphore(sem, None) };
    }
    b.dev.swap.spare = ImageId::NULL;
    b.dev.swap.screen_format = Format::Unknown;
    end_screen(b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    #[test]
    fn a_new_state_has_no_window_and_no_screen() {
        let s = SwapState::new();
        assert!(s.screen_now.is_null() && s.spare.is_null());
        assert_eq!(s.screen_format, Format::Unknown);
        assert_eq!(s.fmt, Format::Bgra8);
        assert_eq!((s.index, s.interval, s.tried_at), (-1, 1, -1));
        assert!(!s.fits(vk::PresentModeKHR::FIFO, 0, 0), "no chain fits nothing");
        assert!(s.withheld(), "headless withholds");
    }

    #[test]
    fn a_live_chain_fits_its_mode_and_size_unless_stale() {
        let mut s = SwapState::new();
        s.swapchain = <vk::SwapchainKHR as vk::Handle>::from_raw(1);
        s.present_mode = vk::PresentModeKHR::FIFO;
        s.extent = vk::Extent2D { width: 640, height: 480 };
        assert!(s.fits(vk::PresentModeKHR::FIFO, 640, 480));
        assert!(!s.fits(vk::PresentModeKHR::IMMEDIATE, 640, 480));
        assert!(!s.fits(vk::PresentModeKHR::FIFO, 800, 600));
        assert!(!s.fits(vk::PresentModeKHR::FIFO, 480, 640), "width and height are not interchangeable");
        s.dictated = true;
        assert!(s.fits(vk::PresentModeKHR::FIFO, 800, 600), "a dictated extent takes any frame size");
        s.stale = true;
        assert!(!s.fits(vk::PresentModeKHR::FIFO, 640, 480));
    }

    #[test]
    fn a_window_withholds_while_waiting_and_refuses_for_good() {
        let mut s = SwapState::new();
        s.window = NativeWindow { display: 1, window: 2 };
        assert!(!s.withheld());
        s.waits = 3;
        assert!(s.withheld());
        s.waits = 0;
        s.empty = true;
        assert!(s.withheld());
        s.refused = true;
        assert!(!s.withheld());
        s.forget_window(NativeWindow { display: 1, window: 3 });
        assert!(!s.refused && !s.empty && s.waits == 0 && s.tried_at == -1);
    }

    #[test]
    fn a_window_without_handles_is_refused_where_no_window_is_withheld() {
        let mut s = SwapState::new();
        assert!(s.withheld(), "no window: headless");
        s.unpresentable = true;
        assert!(!s.withheld(), "a window Vulkan cannot reach is a refusal");
        s.waits = 3;
        s.empty = true;
        assert!(!s.withheld());
        s.unpresentable = false;
        assert!(s.withheld());
    }

    #[test]
    fn interval_maps_to_modes() {
        assert_eq!(mode_for(0), vk::PresentModeKHR::IMMEDIATE);
        assert_eq!(mode_for(1), vk::PresentModeKHR::FIFO);
        assert_eq!(mode_for(-1), vk::PresentModeKHR::FIFO_RELAXED);
    }

    #[test]
    fn window_formats_name_rgba_or_bgra() {
        assert_eq!(screen_format_of(vk::Format::R8G8B8A8_UNORM), Format::Rgba8);
        assert_eq!(screen_format_of(vk::Format::B8G8R8A8_UNORM), Format::Bgra8);
        assert_eq!(screen_format_of(vk::Format::UNDEFINED), Format::Bgra8);
    }

    #[test]
    fn the_surface_must_take_draws_and_blits() {
        let all = SWAP_USAGE;
        assert_eq!(surface_refusal(all), None);
        assert_eq!(surface_refusal(vk::ImageUsageFlags::TRANSFER_DST), Some("the surface's images cannot be drawn into"));
        assert_eq!(surface_refusal(vk::ImageUsageFlags::COLOR_ATTACHMENT), Some("the surface's images cannot be blitted into"));
    }

    #[test]
    fn the_format_pick_takes_the_first_unorm_in_srgb_nonlinear() {
        let f = |format, color_space| vk::SurfaceFormatKHR { format, color_space };
        let srgb = vk::ColorSpaceKHR::SRGB_NONLINEAR;
        let list = [f(vk::Format::B8G8R8A8_SRGB, srgb), f(vk::Format::R8G8B8A8_UNORM, srgb), f(vk::Format::B8G8R8A8_UNORM, srgb)];
        assert_eq!(pick_format(&list).map(|f| f.format), Some(vk::Format::R8G8B8A8_UNORM));
        assert!(pick_format(&list[..1]).is_none());
    }

    #[test]
    fn a_chain_for_pairs_holds_two_of_them_and_goes_back_once_none_are_made() {
        assert_eq!(images_wanted(2, false, false), SWAP_IMAGES_DESIRED);
        assert_eq!((images_wanted(2, true, false), images_wanted(2, true, true), images_wanted(3, true, true)), (5, 4, 5));
        let mut s = SwapState::new();
        for keep in [false, true] {
            note_pairless(&mut s, false, keep);
            assert!(!s.stale && s.pairless == PAIRLESS_MAX, "an ordinary chain stays one");
        }
        s.pairs = true;
        note_pairless(&mut s, true, true);
        for _ in 0..2 * PAIRLESS_MAX {
            note_pairless(&mut s, false, true);
        }
        assert!(!s.stale, "a load shows no pair and keeps the chain");
        for _ in 1..PAIRLESS_MAX {
            note_pairless(&mut s, false, false);
        }
        assert!(!s.stale);
        note_pairless(&mut s, false, false);
        assert!(s.stale, "the setting is off");
    }

    #[test]
    fn a_chain_for_pairs_is_presented_on_their_queue_and_any_other_on_the_graphics_one() {
        let q = |raw, family| QueueRef { queue: <vk::Queue as vk::Handle>::from_raw(raw), family };
        let (graphics, spare) = (q(1, 0), q(2, 2));
        let mut s = SwapState::new();
        s.pair_queue = Some(spare);
        assert_eq!(s.queue(graphics).queue, graphics.queue, "not made for pairs");
        s.pairs = true;
        assert_eq!((s.queue(graphics).queue, s.queue(graphics).family), (spare.queue, spare.family));
        s.pair_queue = None;
        assert_eq!(s.queue(graphics).queue, graphics.queue, "no queue to spare");
    }

    #[test]
    fn window_images_are_readable_only_where_the_surface_allows() {
        assert!(window_use(true).contains(ImageUse::COPY_SRC));
        assert!(!window_use(false).contains(ImageUse::COPY_SRC));
        assert!(window_use(false).contains(ImageUse::COLOR_TARGET | ImageUse::COPY_DST));
        assert!(!window_use(true).intersects(ImageUse::SAMPLED | ImageUse::STORAGE), "no set may hold a window view");
        let d = desc_2d(Format::Bgra8, 4, 3, SPARE_USE);
        assert_eq!((d.w, d.h, d.d, d.mips, d.layers, d.samples), (4, 3, 1, 1, 1, 1));
    }

    #[test]
    fn the_refusal_line_reads_as_csharp_did() {
        let mut l = String::new();
        write_refused(&mut l, "the window surface was refused", vk::Result::ERROR_UNKNOWN, 0);
        assert_eq!(l, "VkBackend: the game window cannot take Vulkan's present -- the window surface was refused");
        l.clear();
        write_refused(&mut l, "vkCreateSwapchainKHR refused it", vk::Result::ERROR_INITIALIZATION_FAILED, 4);
        assert_eq!(
            l,
            "VkBackend: the game window cannot take Vulkan's present -- vkCreateSwapchainKHR refused it (ERROR_INITIALIZATION_FAILED), after 4 frame(s) of asking"
        );
    }

    #[test]
    fn the_undo_puts_layouts_back_newest_first() {
        let mut u = PresentUndo::default();
        u.note(ImageId(5), vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        u.note(ImageId(5), vk::ImageLayout::UNDEFINED);
        assert_eq!(u.n, 2);
        // newest first: the image ends in the layout it entered the recording with
        let order: Vec<i32> = u.moved[..u.n].iter().rev().map(|m| m.1).collect();
        assert_eq!(*order.last().unwrap_or(&0), vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL.as_raw());
    }

    #[test]
    fn a_fresh_window_image_waits_the_acquire_stages() {
        let bar = layout_barrier(0, vk::Image::null(), vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
        assert_eq!(bar.src_stage_mask.as_raw(), ACQUIRE_STAGES);
        assert_eq!(bar.src_access_mask.as_raw(), ACCESS_NONE);
        let out = layout_barrier(0, vk::Image::null(), vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR, false);
        assert_eq!(out.dst_access_mask.as_raw(), ACCESS_NONE, "the present reads through the semaphore");
        assert_ne!(out.src_access_mask.as_raw() & vk::AccessFlags2::TRANSFER_WRITE.as_raw(), 0);
    }

    #[test]
    fn an_edge_past_i32_clamps() {
        assert_eq!(clamp_i32(u32::MAX), i32::MAX);
        assert_eq!(clamp_i32(7), 7);
    }

    #[test]
    fn unread_present_modes_fall_back_to_fifo_unless_the_surface_or_device_is_gone() {
        assert!(modes_error_ends(vk::Result::ERROR_DEVICE_LOST));
        assert!(modes_error_ends(vk::Result::ERROR_SURFACE_LOST_KHR));
        assert!(!modes_error_ends(vk::Result::ERROR_OUT_OF_HOST_MEMORY));
        assert!(!modes_error_ends(vk::Result::ERROR_UNKNOWN));
        // the list an unread query leaves is empty, and an empty list picks FIFO whatever was wanted
        let none: Vec<vk::PresentModeKHR> = Vec::new();
        for want in [vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::FIFO_RELAXED] {
            let has_want = none.contains(&want);
            let has_mailbox = none.contains(&vk::PresentModeKHR::MAILBOX);
            assert_eq!(vk_select_present_mode(want.as_raw(), has_want, has_mailbox), vk::PresentModeKHR::FIFO.as_raw());
        }
    }
}
