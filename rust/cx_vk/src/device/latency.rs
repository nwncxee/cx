//! Low latency: NVIDIA Reflex through `VK_NV_low_latency2` (ash) and AMD Anti-Lag through
//! `VK_AMD_anti_lag` (no ash wrapper: the structs and the function are written here).

use alloc::string::String;
use ash::vk;
use core::ffi::c_void;
use core::fmt::Write;

use cx_core::graphics::vk::backend::{
    vk_accumulate_nv_timing, vk_latency_after_present, vk_latency_before_present, vk_latency_begin_render_submit,
    vk_latency_nv_mode_applied, vk_latency_sleep_plan, vk_latency_sync_plan, vk_min_interval_us,
    vk_next_submit_present_id, NvTimingAccum, LAT_BEFORE_AMD_PRESENT, LAT_BEFORE_NV_PRESENT_START,
    LAT_SLEEP_AMD_INPUT, LAT_SLEEP_NOP, LAT_SLEEP_NV_SIM_ONLY, LAT_SLEEP_NV_SLEEP_AND_SIM, LAT_SYNC_APPLY_NV_MODE,
    LAT_SYNC_MARK_SWAP_STALE, LAT_SYNC_SEND_AMD_OFF, LOW_LATENCY_AMD, LOW_LATENCY_NV2,
};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};

use crate::backend::{Backend, Shared};
use crate::device::sync::WAIT_TIMEOUT_NS;
use crate::error::{LineBuf, Outcome, TextOut};
use crate::types::LatencyTake;

/// `VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD` (1000476000), from the Vulkan registry.
pub const STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD: vk::StructureType =
    vk::StructureType::from_raw(1_000_476_000);
/// `VK_STRUCTURE_TYPE_ANTI_LAG_DATA_AMD` (1000476001).
pub const STRUCTURE_TYPE_ANTI_LAG_DATA_AMD: vk::StructureType = vk::StructureType::from_raw(1_000_476_001);
/// `VK_STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD` (1000476002).
pub const STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD: vk::StructureType = vk::StructureType::from_raw(1_000_476_002);
/// `VK_AMD_anti_lag`'s extension name.
pub const ANTI_LAG_NAME: &core::ffi::CStr = c"VK_AMD_anti_lag";

/// `VkAntiLagModeAMD`: DRIVER_CONTROL 0, ON 1, OFF 2.
pub type AntiLagMode = i32;
/// `VkAntiLagStageAMD`: INPUT 0, PRESENT 1.
pub type AntiLagStage = i32;

/// `VkPhysicalDeviceAntiLagFeaturesAMD`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PhysicalDeviceAntiLagFeaturesAmd {
    pub s_type: vk::StructureType,
    pub p_next: *mut c_void,
    pub anti_lag: vk::Bool32,
}

impl PhysicalDeviceAntiLagFeaturesAmd {
    /// The struct with its type set, chained to nothing.
    pub const fn new(anti_lag: bool) -> Self {
        Self {
            s_type: STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD,
            p_next: core::ptr::null_mut(),
            anti_lag: if anti_lag { vk::TRUE } else { vk::FALSE },
        }
    }
}

// SAFETY: the registry lists VkPhysicalDeviceAntiLagFeaturesAMD as extending VkPhysicalDeviceFeatures2 and
// VkDeviceCreateInfo, and the struct begins with `sType` and `pNext` as ash's chain walk reads them.
unsafe impl vk::ExtendsPhysicalDeviceFeatures2 for PhysicalDeviceAntiLagFeaturesAmd {}
// SAFETY: as above.
unsafe impl vk::ExtendsDeviceCreateInfo for PhysicalDeviceAntiLagFeaturesAmd {}

/// `VkAntiLagPresentationInfoAMD`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AntiLagPresentationInfoAmd {
    pub s_type: vk::StructureType,
    pub p_next: *mut c_void,
    pub stage: AntiLagStage,
    pub frame_index: u64,
}

/// `VkAntiLagDataAMD`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AntiLagDataAmd {
    pub s_type: vk::StructureType,
    pub p_next: *const c_void,
    pub mode: AntiLagMode,
    pub max_fps: u32,
    pub p_presentation_info: *const AntiLagPresentationInfoAmd,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<PhysicalDeviceAntiLagFeaturesAmd>() == 24);
    assert!(size_of::<AntiLagPresentationInfoAmd>() == 32);
    assert!(size_of::<AntiLagDataAmd>() == 32);
};

/// `PFN_vkAntiLagUpdateAMD`.
pub type AntiLagFn = unsafe extern "system" fn(vk::Device, *const AntiLagDataAmd);

/// `VK_ANTI_LAG_MODE_ON_AMD`.
pub const ANTI_LAG_MODE_ON: AntiLagMode = 1;
/// `VK_ANTI_LAG_MODE_OFF_AMD`.
pub const ANTI_LAG_MODE_OFF: AntiLagMode = 2;
/// `VK_ANTI_LAG_STAGE_INPUT_AMD`.
pub const ANTI_LAG_STAGE_INPUT: AntiLagStage = 0;
/// `VK_ANTI_LAG_STAGE_PRESENT_AMD`.
pub const ANTI_LAG_STAGE_PRESENT: AntiLagStage = 1;

/// Frame reports one `vkGetLatencyTimingsNV` poll reads at most (the driver's ring holds 64).
pub const MAX_TIMING_REPORTS: usize = 64;

/// Which mode is live (same values as the shim's `LowLatencyKind` and `cx_core`'s `LOW_LATENCY_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LatencyKind {
    Off = 0,
    Reflex = 1,
    AntiLag = 2,
}

impl LatencyKind {
    /// The kind `cx_core` `vk_pick_low_latency` answered (`LOW_LATENCY_*`).
    pub const fn from_pick(k: u8) -> Self {
        match k {
            LOW_LATENCY_NV2 => LatencyKind::Reflex,
            LOW_LATENCY_AMD => LatencyKind::AntiLag,
            _ => LatencyKind::Off,
        }
    }
}

/// Low-latency state. The NV frame bracket: SIMULATION_START at the sleep,
/// SIMULATION_END and RENDERSUBMIT_START at the frame's first render submit, RENDERSUBMIT_END after its last,
/// PRESENT_START/END around `vkQueuePresentKHR`, on the pacer's thread for a frame it shows. Game thread.
pub struct Latency {
    pub(crate) kind: LatencyKind,
    /// `alloy.lowlatency` as last seen.
    pub(crate) enabled: bool,
    /// The live swapchain was created with `VkSwapchainLatencyCreateInfoNV`.
    pub(crate) swapchain_armed: bool,
    /// The mode last sent to the driver: -1 none, 0 off, 1 on.
    pub(crate) applied_mode: i32,
    /// The timeline `vkLatencySleepNV` signals (NV only).
    pub(crate) sleep_sem: vk::Semaphore,
    pub(crate) sleep_val: u64,
    /// The present id of the frame being built.
    pub(crate) frame_id: u64,
    pub(crate) last_present_id: u64,
    pub(crate) last_submit_present_id: u64,
    pub(crate) presented_since_sleep: bool,
    pub(crate) amd_input_sent: bool,
    pub(crate) in_simulation: bool,
    pub(crate) in_render_submit: bool,
    /// The one transitional frame after a swapchain was made mid-frame: markers wait for the next full bracket.
    pub(crate) wait_next_frame: bool,
    /// `vkGetLatencyTimingsNV` resolved on this device.
    pub(crate) can_timings: bool,
    /// Reports at or below this present id are ignored (set when the mode toggles).
    pub(crate) timing_min_present_id: u64,
    /// The NV timing sums since the last take; `last_present_id` is the last report folded in.
    pub(crate) acc: NvTimingAccum,
    /// Presents since the last timings poll (polled every 32).
    pub(crate) timing_poll_tick: i32,
    /// Why low latency stood down at runtime; `None` while healthy.
    pub(crate) stood_down_why: Option<String>,
}

impl Latency {
    /// Off, enabled, no swapchain.
    pub fn new() -> Self {
        Self {
            kind: LatencyKind::Off,
            enabled: true,
            swapchain_armed: false,
            applied_mode: -1,
            sleep_sem: vk::Semaphore::null(),
            sleep_val: 0,
            frame_id: 1,
            last_present_id: 0,
            last_submit_present_id: 0,
            presented_since_sleep: false,
            amd_input_sent: false,
            in_simulation: false,
            in_render_submit: false,
            wait_next_frame: false,
            can_timings: false,
            timing_min_present_id: 0,
            acc: NvTimingAccum::default(),
            timing_poll_tick: 0,
            stood_down_why: None,
        }
    }

    /// NV low latency with a live swapchain created armed.
    pub fn nv_swap_armed(&self, chain_live: bool) -> bool {
        self.kind == LatencyKind::Reflex && self.swapchain_armed && chain_live
    }

    /// NV low latency is armed on a live swapchain, the knob is on and the driver has the mode applied.
    pub fn nv_sleep_active(&self, chain_live: bool) -> bool {
        self.nv_swap_armed(chain_live) && self.enabled && self.applied_mode == 1
    }

    /// Whether the sleep timeline semaphore exists: only a Reflex device makes one.
    pub fn has_sleep_sem(&self) -> bool {
        self.sleep_sem != vk::Semaphore::null()
    }

    /// Clears the sums and count; the last folded present id stays.
    pub fn reset_accumulators(&mut self) {
        self.acc.render_us_sum = 0;
        self.acc.queue_us_sum = 0;
        self.acc.sample_count = 0;
    }

    /// Stands the state down, with no driver call; the first reason is kept.
    pub fn stand_down_state(&mut self, why: &str) {
        self.kind = LatencyKind::Off;
        if self.stood_down_why.is_none() {
            self.stood_down_why = Some(String::from(why));
        }
        self.swapchain_armed = false;
        self.can_timings = false;
        self.applied_mode = -1;
        self.amd_input_sent = false;
        self.in_simulation = false;
        self.in_render_submit = false;
        self.presented_since_sleep = false;
        self.reset_accumulators();
    }

    /// A swapchain was torn down or replaced. Present ids keep rising across swapchains: the NV driver
    /// keys its frame reports by present id on the device, not on the swapchain, so an id used again on the
    /// next swapchain is reported with the old swapchain's simulation start and reads as minutes of latency.
    /// Every id issued so far becomes the floor below which reports are ignored.
    pub fn reset_swapchain(&mut self) {
        self.swapchain_armed = false;
        let issued = self.frame_id.max(self.last_present_id).max(self.last_submit_present_id);
        self.frame_id = issued.saturating_add(1);
        self.amd_input_sent = false;
        self.in_simulation = false;
        self.in_render_submit = false;
        self.presented_since_sleep = false;
        self.wait_next_frame = true;
        self.timing_min_present_id = issued;
        self.timing_poll_tick = 0;
        self.reset_accumulators();
        if self.kind == LatencyKind::Reflex {
            self.applied_mode = -1;
        }
    }

    /// The present id a frame graphics submit carries, or 0.
    pub fn next_submit_present_id(&mut self, chain_live: bool) -> u64 {
        if !self.nv_swap_armed(chain_live) || self.wait_next_frame {
            return 0;
        }
        let pid = vk_next_submit_present_id(self.frame_id, self.last_submit_present_id);
        self.last_submit_present_id = pid;
        pid
    }

    /// Folds one NV frame report into the sums (written back only when taken).
    pub fn fold_report(&mut self, pid: u64, sim_start: u64, submit_end: u64, gpu_start: u64, gpu_end: u64) {
        let mut acc = self.acc;
        if vk_accumulate_nv_timing(pid, sim_start, submit_end, gpu_start, gpu_end, self.timing_min_present_id, &mut acc) {
            self.acc = acc;
        }
    }

    /// The mean NV render latency and queue wait since the last take, and the count; resets the sums.
    pub fn take_sums(&mut self) -> LatencyTake {
        let count = self.acc.sample_count;
        if count <= 0 {
            return LatencyTake::default();
        }
        let denom = f64::from(count) * 1000.0;
        let t = LatencyTake {
            count,
            _pad: [0; 4],
            render_ms: self.acc.render_us_sum as f64 / denom,
            queue_ms: self.acc.queue_us_sum as f64 / denom,
        };
        self.reset_accumulators();
        t
    }

    /// Writes the one-line status.
    pub fn write_status(&self, out: &mut dyn Write) {
        let _ = match self.kind {
            LatencyKind::Reflex => out.write_str(if self.enabled { "VK_NV_low_latency2 (on)" } else { "VK_NV_low_latency2 (off)" }),
            LatencyKind::AntiLag => out.write_str(if self.enabled { "VK_AMD_anti_lag (on)" } else { "VK_AMD_anti_lag (off)" }),
            LatencyKind::Off => match &self.stood_down_why {
                Some(why) => write!(out, "stood down ({why})"),
                None => out.write_str("unavailable"),
            },
        };
    }
}

impl Default for Latency {
    fn default() -> Self {
        Self::new()
    }
}

/// The live swapchain, or null.
fn chain(b: &Backend) -> vk::SwapchainKHR {
    b.dev.swap.swapchain
}

/// [`Latency::nv_swap_armed`] against the backend's chain.
pub(crate) fn nv_swap_armed(b: &Backend) -> bool {
    b.dev.latency.nv_swap_armed(chain(b) != vk::SwapchainKHR::null())
}

/// Brings latency up after the device opened: `kind` is what `vk_pick_low_latency` chose,
/// `enabled` is `alloy.lowlatency`. A driver that advertised the extension without its entry points, or a
/// refused sleep timeline, stands down; rendering is untouched either way.
pub(crate) fn init(sh: &Shared, b: &mut Backend, kind: LatencyKind, enabled: bool) {
    b.dev.latency.enabled = enabled;
    match kind {
        LatencyKind::Off => {}
        LatencyKind::Reflex => {
            // `ExtFns::low_latency2` is only `Some` when its three required entry points resolved.
            if sh.gpu.ext.low_latency2.is_none() {
                stand_down(b, format_args!("driver advertised VK_NV_low_latency2 without its device entry points"));
                return;
            }
            let mut ty =
                vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE).initial_value(0);
            let info = vk::SemaphoreCreateInfo::default().push_next(&mut ty);
            // SAFETY: a plain timeline-semaphore create on the live device; `ty`, chained into `info`, lives
            // across the call.
            match unsafe { sh.gpu.device.create_semaphore(&info, None) } {
                Ok(sem) => {
                    let l = &mut b.dev.latency;
                    l.sleep_sem = sem;
                    l.can_timings = sh.gpu.ext.nv_timings;
                    l.kind = LatencyKind::Reflex;
                    crate::device::labels::name_object(sh, sem, "latency sleep timeline");
                }
                Err(r) => stand_down(b, format_args!("latency sleep timeline semaphore refused ({r:?})")),
            }
        }
        LatencyKind::AntiLag => {
            if sh.gpu.ext.anti_lag.is_none() {
                stand_down(b, format_args!("driver advertised VK_AMD_anti_lag without vkAntiLagUpdateAMD"));
                return;
            }
            b.dev.latency.kind = LatencyKind::AntiLag;
        }
    }
}

/// Stands low latency down for good on this device; logs Always.
pub(crate) fn stand_down(b: &mut Backend, why: core::fmt::Arguments<'_>) {
    let mut text = LineBuf::new();
    let _ = text.write_fmt(why);
    b.dev.latency.stand_down_state(text.as_str());
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: low-latency stood down -- {}; rendering continues normally", text.as_str());
    cx_host::runtime::log::global_always(line.as_str());
}

/// Destroys the sleep timeline and turns AMD anti-lag off when it was on. Close, after
/// the device is idle; idempotent.
pub(crate) fn dispose(sh: &Shared, b: &mut Backend) {
    if b.dev.latency.kind == LatencyKind::AntiLag && b.dev.latency.applied_mode == 1 {
        send_amd_off(sh, b);
    }
    let sem = core::mem::replace(&mut b.dev.latency.sleep_sem, vk::Semaphore::null());
    if sem != vk::Semaphore::null() {
        // SAFETY: the device is idle at close; nothing signals or waits `sem` any more.
        unsafe { sh.gpu.device.destroy_semaphore(sem, None) };
    }
}

/// Takes the knob's value and brings the driver in line with it.
pub(crate) fn sync(sh: &Shared, b: &mut Backend, enabled: bool) {
    b.dev.latency.enabled = enabled;
    let l = &b.dev.latency;
    let plan = vk_latency_sync_plan(
        l.kind as u8,
        enabled,
        chain(b) != vk::SwapchainKHR::null(),
        l.swapchain_armed,
        l.applied_mode,
    );
    match plan {
        LAT_SYNC_MARK_SWAP_STALE => b.dev.swap.stale = true,
        LAT_SYNC_APPLY_NV_MODE => apply_nv_mode(sh, b, enabled),
        LAT_SYNC_SEND_AMD_OFF => send_amd_off(sh, b),
        _ => {}
    }
}

/// Sets the NV sleep mode on the live swapchain and records what was applied; a refusal stands latency down.
fn apply_nv_mode(sh: &Shared, b: &mut Backend, enabled: bool) {
    let Some(nv) = sh.gpu.ext.low_latency2.as_ref() else { return };
    let mode = vk::LatencySleepModeInfoNV::default()
        .low_latency_mode(enabled)
        .low_latency_boost(false)
        .minimum_interval_us(vk_min_interval_us(0));
    let set = {
        let _one = sh.graphics.lock();
        // SAFETY: `chain(b)` is the live swapchain (the sync plan asks for this only with one); `mode` lives
        // across the call; the entry point resolved at open (`ExtFns::low_latency2`).
        unsafe { nv.set_latency_sleep_mode(chain(b), Some(&mode)) }
    };
    if let Err(r) = set {
        stand_down(b, format_args!("vkSetLatencySleepModeNV returned {r:?}"));
        return;
    }
    let l = &mut b.dev.latency;
    let applied = vk_latency_nv_mode_applied(l.applied_mode, enabled, l.frame_id);
    if applied.reset_timings != 0 {
        l.timing_min_present_id = applied.new_min_present_id;
        l.reset_accumulators();
    }
    l.applied_mode = applied.new_applied_mode;
}

/// A new swapchain should carry `VkSwapchainLatencyCreateInfoNV`: NV low latency is live and the knob is on.
pub(crate) fn wants_swapchain_mode(b: &Backend) -> bool {
    let l = &b.dev.latency;
    l.kind == LatencyKind::Reflex && l.enabled
}

/// A swapchain made with `VkSwapchainLatencyCreateInfoNV` is live: arms it and applies the sleep mode the knob
/// asks for.
pub(crate) fn arm_swapchain(sh: &Shared, b: &mut Backend) {
    b.dev.latency.swapchain_armed = true;
    let enabled = b.dev.latency.enabled;
    apply_nv_mode(sh, b, enabled);
}

/// Calls `vkAntiLagUpdateAMD` with `mode` and, for ON, the stage and frame index.
fn anti_lag(sh: &Shared, mode: AntiLagMode, stage: Option<(AntiLagStage, u64)>) {
    let Some(f) = sh.gpu.ext.anti_lag else { return };
    let info = stage.map(|(stage, frame_index)| AntiLagPresentationInfoAmd {
        s_type: STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD,
        p_next: core::ptr::null_mut(),
        stage,
        frame_index,
    });
    let data = AntiLagDataAmd {
        s_type: STRUCTURE_TYPE_ANTI_LAG_DATA_AMD,
        p_next: core::ptr::null(),
        mode,
        max_fps: 0,
        p_presentation_info: info.as_ref().map_or(core::ptr::null(), |i| i as *const _),
    };
    // SAFETY: `f` is the device's `vkAntiLagUpdateAMD`, resolved at open; `data` and `info` live on this
    // frame across the call and match the registry layouts (asserted above).
    unsafe { f(sh.gpu.device.handle(), &data) };
}

/// Turns AMD anti-lag off and forgets the applied mode and the input marker.
fn send_amd_off(sh: &Shared, b: &mut Backend) {
    anti_lag(sh, ANTI_LAG_MODE_OFF, None);
    b.dev.latency.applied_mode = 0;
    b.dev.latency.amd_input_sent = false;
}

/// Sends an NV latency marker; only on an armed NV swapchain.
fn mark_nv(sh: &Shared, b: &Backend, marker: vk::LatencyMarkerNV, present_id: u64) {
    if !nv_swap_armed(b) {
        return;
    }
    let Some(nv) = sh.gpu.ext.low_latency2.as_ref() else { return };
    let info = vk::SetLatencyMarkerInfoNV::default().present_id(present_id).marker(marker);
    // the pacer presents on the chain: no two threads name it at once
    let _one = sh.graphics.lock();
    // SAFETY: the live armed swapchain; `info` lives across the call; the entry point resolved at open.
    unsafe { nv.set_latency_marker(chain(b), &info) };
}

/// Folds the driver's completed frame reports into the sums. Reads into a fixed
/// stack array, so it allocates nothing. Not while frame generation shows pairs: with two presents a frame the driver puts
/// a later frame's GPU times under an id, and reads tens of milliseconds too long.
fn poll_timings(sh: &Shared, b: &mut Backend) {
    if !nv_swap_armed(b) || !b.dev.latency.can_timings || b.dev.swap.pairs {
        return;
    }
    let Some(nv) = sh.gpu.ext.low_latency2.as_ref() else { return };
    let sc = chain(b);
    let mut q = vk::GetLatencyMarkerInfoNV::default();
    let one = sh.graphics.lock();
    // SAFETY: a count query (null `p_timings`) on the live armed swapchain; `nv_timings` said the entry point
    // resolved (`can_timings` is set from it).
    unsafe { nv.get_latency_timings(sc, &mut q) };
    let count = (q.timing_count as usize).min(MAX_TIMING_REPORTS);
    if count == 0 {
        return;
    }
    let mut buf = [vk::LatencyTimingsFrameReportNV::default(); MAX_TIMING_REPORTS];
    q.timing_count = count as u32;
    q.p_timings = buf.as_mut_ptr();
    // SAFETY: `p_timings` points at `count` (<= 64) reports with their `s_type` set, living across the call.
    unsafe { nv.get_latency_timings(sc, &mut q) };
    drop(one);
    let got = (q.timing_count as usize).min(count);
    let l = &mut b.dev.latency;
    for r in &buf[..got] {
        l.fold_report(r.present_id, r.sim_start_time_us, r.render_submit_end_time_us, r.gpu_render_start_time_us, r.gpu_render_end_time_us);
    }
}

/// The present id the frame's graphics submit carries in `VkLatencySubmissionPresentIdNV`, or 0.
/// Called by [`crate::device::sync::submit_graphics`].
pub(crate) fn submit_present_id(b: &mut Backend) -> u64 {
    let live = chain(b) != vk::SwapchainKHR::null();
    b.dev.latency.next_submit_present_id(live)
}

/// Closes the simulation bracket and opens the render-submit one.
pub(crate) fn begin_render_submit_with(sh: &Shared, b: &mut Backend, low_latency: bool) {
    b.dev.latency.wait_next_frame = false;
    sync(sh, b, low_latency);
    let armed = nv_swap_armed(b);
    let l = &b.dev.latency;
    let plan = vk_latency_begin_render_submit(armed, l.in_simulation, l.in_render_submit, l.frame_id, l.last_present_id);
    if plan.emit_sim_end != 0 {
        mark_nv(sh, b, vk::LatencyMarkerNV::SIMULATION_END, plan.sim_end_id);
    }
    b.dev.latency.frame_id = plan.new_frame_id;
    b.dev.latency.in_simulation = plan.new_in_sim != 0;
    if plan.emit_render_start != 0 {
        mark_nv(sh, b, vk::LatencyMarkerNV::RENDERSUBMIT_START, b.dev.latency.frame_id);
    }
    b.dev.latency.in_render_submit = plan.new_in_render != 0;
}

/// Ends the render-submit bracket, after the frame's last graphics submit.
pub(crate) fn end_render_submit(sh: &Shared, b: &mut Backend) {
    if !nv_swap_armed(b) || !b.dev.latency.in_render_submit {
        return;
    }
    mark_nv(sh, b, vk::LatencyMarkerNV::RENDERSUBMIT_END, b.dev.latency.frame_id);
    b.dev.latency.in_render_submit = false;
}

/// The pre-present markers; returns the `VkPresentIdKHR` value (0 for none). `paced`: the pacer presents it, and puts the
/// NV markers around that present itself. AMD's stage is sent here either way, since it only has to come before the
/// frame's present.
pub(crate) fn before_present(sh: &Shared, b: &mut Backend, paced: bool) -> u64 {
    if b.dev.latency.wait_next_frame {
        return 0;
    }
    let armed = nv_swap_armed(b);
    let l = &b.dev.latency;
    let plan = vk_latency_before_present(l.kind as u8, l.enabled, l.amd_input_sent, armed, l.frame_id, l.last_present_id);
    b.dev.latency.frame_id = plan.new_frame_id;
    b.dev.latency.amd_input_sent = plan.new_amd_input_sent != 0;
    match plan.action {
        LAT_BEFORE_AMD_PRESENT => {
            anti_lag(sh, ANTI_LAG_MODE_ON, Some((ANTI_LAG_STAGE_PRESENT, b.dev.latency.frame_id)));
            0
        }
        LAT_BEFORE_NV_PRESENT_START => {
            if !paced {
                mark_nv(sh, b, vk::LatencyMarkerNV::PRESENT_START, plan.present_id);
            }
            plan.present_id
        }
        _ => 0,
    }
}

/// After the present: `r` is what `vkQueuePresentKHR` returned; for a `paced` one, which is still to be made, SUCCESS.
pub(crate) fn after_present(sh: &Shared, b: &mut Backend, present_id: u64, r: vk::Result, paced: bool) {
    if b.dev.latency.wait_next_frame {
        if r == vk::Result::SUCCESS || r == vk::Result::SUBOPTIMAL_KHR {
            b.dev.latency.wait_next_frame = false;
            b.dev.latency.presented_since_sleep = true;
        }
        return;
    }
    let armed = nv_swap_armed(b);
    let l = &b.dev.latency;
    let plan = vk_latency_after_present(armed, l.can_timings, present_id, r.as_raw(), l.last_present_id, l.timing_poll_tick);
    b.dev.latency.last_present_id = plan.new_last_present_id;
    b.dev.latency.timing_poll_tick = plan.new_poll_tick;
    if plan.emit_present_end != 0 && !paced {
        mark_nv(sh, b, vk::LatencyMarkerNV::PRESENT_END, present_id);
    }
    if plan.presented != 0 {
        b.dev.latency.presented_since_sleep = true;
        if plan.poll_timings != 0 {
            poll_timings(sh, b);
        }
    }
}

/// A swapchain was torn down or replaced.
pub(crate) fn reset_swapchain(b: &mut Backend) {
    b.dev.latency.reset_swapchain();
}

/// Milliseconds between two `monotonic_ticks` readings.
fn ticks_ms(t0: i64, t1: i64) -> f64 {
    let f = tick_frequency();
    if f <= 0 {
        return 0.0;
    }
    (t1 - t0).max(0) as f64 * 1000.0 / f as f64
}

/// `vkLatencySleepNV` then a bounded wait on its timeline. Returns the result and the
/// ms it blocked.
fn sleep_nv(sh: &Shared, b: &mut Backend, value: u64) -> (vk::Result, f64) {
    let Some(nv) = sh.gpu.ext.low_latency2.as_ref() else { return (vk::Result::ERROR_EXTENSION_NOT_PRESENT, 0.0) };
    let sem = b.dev.latency.sleep_sem;
    let info = vk::LatencySleepInfoNV::default().signal_semaphore(sem).value(value);
    let t0 = monotonic_ticks();
    // The call only asks for the signal; the wait below holds no lock.
    let asked = {
        let _one = sh.graphics.lock();
        // SAFETY: the live armed swapchain and the device's own sleep timeline; `info` lives across the call.
        unsafe { nv.latency_sleep(chain(b), &info) }
    };
    if let Err(r) = asked {
        return (r, 0.0);
    }
    b.dev.latency.sleep_val = value;
    let sems = [sem];
    let values = [value];
    let wi = vk::SemaphoreWaitInfo::default().semaphores(&sems).values(&values);
    // SAFETY: `wi` points at one live timeline semaphore and its value, both on this frame across the call.
    let r = match unsafe { sh.gpu.device.wait_semaphores(&wi, WAIT_TIMEOUT_NS) } {
        Ok(()) => vk::Result::SUCCESS,
        Err(e) => e,
    };
    (r, ticks_ms(t0, monotonic_ticks()))
}

/// Paces the next frame's start right before the engine polls input (NV
/// `vkLatencySleepNV` and its wait; AMD `vkAntiLagUpdateAMD` at the input stage). Returns the ms slept, also
/// banked in the frame's wait times. A failed sleep stands low latency down and still answers `Ok`: the
/// frame goes on unpaced. A lost device answers `DeviceLost`.
pub(crate) fn sleep_with(sh: &Shared, b: &mut Backend, low_latency: bool) -> Outcome<f64> {
    sync(sh, b, low_latency);
    let s = &b.dev.swap;
    let live = s.swapchain != vk::SwapchainKHR::null();
    let swap_ready = live && !s.empty && !s.stale;
    let l = &b.dev.latency;
    let plan = vk_latency_sleep_plan(
        l.kind as u8,
        low_latency,
        swap_ready,
        l.swapchain_armed,
        l.nv_sleep_active(live),
        l.presented_since_sleep,
        l.frame_id,
        l.last_present_id,
        l.sleep_val,
    );
    if plan.action == LAT_SLEEP_NOP {
        return Ok(0.0);
    }
    b.dev.latency.frame_id = plan.new_frame_id;
    b.dev.latency.presented_since_sleep = false;
    let mut slept = 0.0;
    match plan.action {
        LAT_SLEEP_NV_SLEEP_AND_SIM => {
            let (r, ms) = sleep_nv(sh, b, plan.next_sleep_val);
            slept = ms;
            crate::device::timing::note_sleep(b, ms);
            if r != vk::Result::SUCCESS {
                if r != vk::Result::ERROR_DEVICE_LOST && chain(b) != vk::SwapchainKHR::null() {
                    if let Some(nv) = sh.gpu.ext.low_latency2.as_ref() {
                        let off = vk::LatencySleepModeInfoNV::default()
                            .low_latency_mode(false)
                            .low_latency_boost(false)
                            .minimum_interval_us(0);
                        let _one = sh.graphics.lock();
                        // SAFETY: the live swapchain; `off` lives across the call. Its result is moot: latency
                        // stands down next whatever it answers.
                        let _ = unsafe { nv.set_latency_sleep_mode(chain(b), Some(&off)) };
                    }
                }
                stand_down(b, format_args!("vkLatencySleepNV returned {r:?}"));
                if r == vk::Result::ERROR_DEVICE_LOST {
                    // Marking the loss here, not at the next submit, completes the
                    // waiting tokens as never-ran a call sooner.
                    crate::device::sync::mark_lost(sh, b);
                    return Err(crate::Refusal::DeviceLost);
                }
                return Ok(slept);
            }
            mark_nv(sh, b, vk::LatencyMarkerNV::SIMULATION_START, b.dev.latency.frame_id);
            b.dev.latency.in_simulation = true;
        }
        LAT_SLEEP_NV_SIM_ONLY => {
            mark_nv(sh, b, vk::LatencyMarkerNV::SIMULATION_START, b.dev.latency.frame_id);
            b.dev.latency.in_simulation = true;
        }
        LAT_SLEEP_AMD_INPUT => {
            let t0 = monotonic_ticks();
            anti_lag(sh, ANTI_LAG_MODE_ON, Some((ANTI_LAG_STAGE_INPUT, b.dev.latency.frame_id)));
            slept = ticks_ms(t0, monotonic_ticks());
            crate::device::timing::note_sleep(b, slept);
            b.dev.latency.applied_mode = 1;
            b.dev.latency.amd_input_sent = true;
        }
        _ => {}
    }
    Ok(slept)
}

/// The driver's latency timings since the last take: polls first, then the means
/// and the count, and resets the sums. All zero when no report completed.
pub(crate) fn take(sh: &Shared, b: &mut Backend) -> LatencyTake {
    poll_timings(sh, b);
    b.dev.latency.take_sums()
}

/// The live mode.
pub(crate) fn kind(b: &Backend) -> LatencyKind {
    b.dev.latency.kind
}

/// A one-line status.
pub(crate) fn status(b: &Backend, out: &mut TextOut<'_>) {
    b.dev.latency.write_status(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String as S;

    #[test]
    fn a_new_state_is_off_enabled_and_unapplied() {
        let l = Latency::new();
        assert_eq!(l.kind, LatencyKind::Off);
        assert!(l.enabled);
        assert_eq!(l.applied_mode, -1);
        assert_eq!(l.frame_id, 1);
        assert!(!l.nv_swap_armed(true));
    }

    #[test]
    fn the_anti_lag_structure_types_are_the_registry_numbers() {
        // vulkan_core.h: the features struct is the extension's first enum value, then the data, then the
        // presentation info. A driver skips a struct whose type it does not know, so a wrong number reads as
        // "no Anti-Lag" rather than as an error.
        assert_eq!(STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD.as_raw(), 1_000_476_000);
        assert_eq!(STRUCTURE_TYPE_ANTI_LAG_DATA_AMD.as_raw(), 1_000_476_001);
        assert_eq!(STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD.as_raw(), 1_000_476_002);
        assert_eq!(PhysicalDeviceAntiLagFeaturesAmd::new(true).s_type.as_raw(), 1_000_476_000);
        assert_eq!((ANTI_LAG_MODE_ON, ANTI_LAG_MODE_OFF), (1, 2));
        assert_eq!((ANTI_LAG_STAGE_INPUT, ANTI_LAG_STAGE_PRESENT), (0, 1));
    }

    #[test]
    fn the_pick_maps_onto_the_kinds() {
        assert_eq!(LatencyKind::from_pick(LOW_LATENCY_NV2), LatencyKind::Reflex);
        assert_eq!(LatencyKind::from_pick(LOW_LATENCY_AMD), LatencyKind::AntiLag);
        assert_eq!(LatencyKind::from_pick(0), LatencyKind::Off);
        assert_eq!(LatencyKind::from_pick(9), LatencyKind::Off);
    }

    #[test]
    fn nv_is_armed_only_with_an_armed_live_swapchain() {
        let mut l = Latency::new();
        l.kind = LatencyKind::Reflex;
        assert!(!l.nv_swap_armed(true));
        l.swapchain_armed = true;
        assert!(!l.nv_swap_armed(false));
        assert!(l.nv_swap_armed(true));
        assert!(!l.nv_sleep_active(true));
        l.applied_mode = 1;
        assert!(l.nv_sleep_active(true));
        l.enabled = false;
        assert!(!l.nv_sleep_active(true));
    }

    #[test]
    fn standing_down_keeps_the_first_reason_and_clears_the_bracket() {
        let mut l = Latency::new();
        l.kind = LatencyKind::Reflex;
        l.swapchain_armed = true;
        l.can_timings = true;
        l.applied_mode = 1;
        l.in_simulation = true;
        l.acc.sample_count = 3;
        l.stand_down_state("first");
        l.stand_down_state("second");
        assert_eq!(l.kind, LatencyKind::Off);
        assert_eq!(l.stood_down_why.as_deref(), Some("first"));
        assert!(!l.swapchain_armed && !l.can_timings && !l.in_simulation);
        assert_eq!(l.applied_mode, -1);
        assert_eq!(l.acc.sample_count, 0);
    }

    #[test]
    fn a_swapchain_reset_waits_a_frame_and_drops_nv_mode_only() {
        let mut l = Latency::new();
        l.kind = LatencyKind::AntiLag;
        l.applied_mode = 1;
        l.frame_id = 40;
        l.last_present_id = 39;
        l.acc.last_present_id = 30;
        l.reset_swapchain();
        assert!(l.wait_next_frame);
        assert_eq!((l.frame_id, l.last_present_id, l.acc.last_present_id), (41, 39, 30));
        assert_eq!(l.timing_min_present_id, 40);
        assert_eq!(l.applied_mode, 1, "AMD keeps its applied mode");
        l.kind = LatencyKind::Reflex;
        l.reset_swapchain();
        assert_eq!(l.applied_mode, -1);
    }

    #[test]
    fn a_new_swapchain_never_reuses_a_present_id_and_ignores_the_old_ones_reports() {
        let mut l = Latency::new();
        l.kind = LatencyKind::Reflex;
        l.swapchain_armed = true;
        l.frame_id = 500;
        l.last_present_id = 499;
        l.last_submit_present_id = 500;
        l.reset_swapchain();
        l.swapchain_armed = true;
        l.wait_next_frame = false;
        assert!(l.next_submit_present_id(true) > 500, "the new swapchain's ids start past every id issued");
        // The driver still holds the old swapchain's frames: an id from it, whose simulation began minutes
        // before the GPU work the report pairs it with, is not folded.
        l.fold_report(43, 1_000, 206_000_000, 206_010_000, 206_020_000);
        l.fold_report(500, 1_000, 206_000_000, 206_010_000, 206_020_000);
        assert_eq!(l.acc.sample_count, 0);
        l.fold_report(501, 206_000_000, 206_004_000, 206_005_000, 206_009_000);
        assert_eq!(l.acc.sample_count, 1);
        assert_eq!(l.acc.render_us_sum, 9_000);
    }

    #[test]
    fn submit_present_ids_rise_and_stay_zero_while_waiting() {
        let mut l = Latency::new();
        l.kind = LatencyKind::Reflex;
        l.swapchain_armed = true;
        l.wait_next_frame = true;
        assert_eq!(l.next_submit_present_id(true), 0);
        l.wait_next_frame = false;
        assert_eq!(l.next_submit_present_id(false), 0);
        let a = l.next_submit_present_id(true);
        let c = l.next_submit_present_id(true);
        assert!(a > 0 && c >= a);
        assert_eq!(l.last_submit_present_id, c);
    }

    #[test]
    fn a_take_averages_in_ms_and_resets() {
        let mut l = Latency::new();
        assert_eq!(l.take_sums(), LatencyTake::default());
        l.acc.render_us_sum = 4000;
        l.acc.queue_us_sum = 1000;
        l.acc.sample_count = 2;
        l.acc.last_present_id = 7;
        let t = l.take_sums();
        assert_eq!(t.count, 2);
        assert!((t.render_ms - 2.0).abs() < 1e-9);
        assert!((t.queue_ms - 0.5).abs() < 1e-9);
        assert_eq!(l.acc.sample_count, 0);
        assert_eq!(l.acc.last_present_id, 7, "the last folded id survives a take");
    }

    #[test]
    fn a_report_below_the_floor_is_not_folded() {
        let mut l = Latency::new();
        l.timing_min_present_id = 10;
        l.fold_report(5, 100, 200, 300, 400);
        assert_eq!(l.acc.sample_count, 0);
        l.fold_report(11, 100, 200, 300, 400);
        assert_eq!(l.acc.sample_count, 1);
        assert_eq!(l.acc.last_present_id, 11);
    }

    #[test]
    fn the_status_reads_as_csharp_did() {
        let mut l = Latency::new();
        let mut s = S::new();
        l.write_status(&mut s);
        assert_eq!(s, "unavailable");
        l.kind = LatencyKind::Reflex;
        s.clear();
        l.write_status(&mut s);
        assert_eq!(s, "VK_NV_low_latency2 (on)");
        l.kind = LatencyKind::AntiLag;
        l.enabled = false;
        s.clear();
        l.write_status(&mut s);
        assert_eq!(s, "VK_AMD_anti_lag (off)");
        l.stand_down_state("no entry points");
        s.clear();
        l.write_status(&mut s);
        assert_eq!(s, "stood down (no entry points)");
    }

    #[test]
    fn ticks_convert_to_ms() {
        let f = tick_frequency();
        assert!((ticks_ms(0, f) - 1000.0).abs() < 1e-6);
        assert_eq!(ticks_ms(5, 1), 0.0);
    }
}
