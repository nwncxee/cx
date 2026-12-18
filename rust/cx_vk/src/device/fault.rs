//! Device-loss diagnosis: a GPU breadcrumb written by command buffers into
//! host-visible memory, the `VK_EXT_device_fault` report taken when the device is lost, and the
//! `VkDebugUtilsMessengerEXT` routed into `cx.log` under `alloy.gpudebug=1`.
//!
//! The crumb is a 4-byte host-visible buffer the GPU fills with a pass id at the head of each graphics command
//! list (and, under `alloy.gpudebug=1`, at every label outside a render pass). The id-to-name table lives in
//! [`Crumb`] on [`Shared`] so the crash path can name the last crumb from any thread.

use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;
use core::ffi::{c_void, CStr};
use core::fmt::Write;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

use cx_core::graphics::vk::backend::vk_fnv1a_64_trim_nul;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;

use crate::backend::{fx_map, Backend, FxMap, Shared};
use crate::error::{LineBuf, TextOut};
use crate::toolchain::vma::{Allocation, MemoryUse, ALLOC_HOST_RANDOM, ALLOC_MAPPED};

/// Crumb ids per device; 0 is "none", so 255 names fit.
pub const CRUMB_CAP: u32 = 256;
/// Validation messages logged before the rest are muted.
pub const MAX_VALIDATION_LOGS: u32 = 200;
/// Fault addresses and vendor records asked of `vkGetDeviceFaultInfoEXT`.
const FAULT_ADDRESSES: usize = 16;
const FAULT_VENDORS: usize = 8;

/// The crumb's id-to-name table: ids are handed out in order from 1, one per distinct name hash.
struct CrumbNames {
    ids: FxMap<u64, u32>,
    /// `names[id - 1]` is id's name.
    names: Vec<String>,
}

/// The breadcrumb: a host-visible `u32` the GPU writes with `vkCmdFillBuffer` before each labelled pass.
/// Readable from any thread (the crash path reads it off the game thread).
pub struct Crumb {
    /// The mapped word (null before open or when the buffer was refused). Set once at open, cleared at close.
    pub(crate) ptr: AtomicPtr<u32>,
    /// 1 while a crumb buffer exists, 0 otherwise.
    pub(crate) buffer: AtomicU32,
    names: SpinMutex<CrumbNames>,
}

impl Crumb {
    /// No crumb yet.
    pub const fn new() -> Self {
        Self {
            ptr: AtomicPtr::new(core::ptr::null_mut()),
            buffer: AtomicU32::new(0),
            names: SpinMutex::new(CrumbNames { ids: fx_map(), names: Vec::new() }),
        }
    }

    /// The last crumb the GPU wrote, or 0. Game thread, or another thread inside
    /// [`Shared::enter_worker`]: close unmaps the word once those have left.
    pub(crate) fn last(&self) -> u32 {
        let p = self.ptr.load(Ordering::Acquire);
        if p.is_null() {
            return 0;
        }
        // SAFETY: `p` points into a persistently mapped allocation that lives until close frees it. Every caller
        // is the game thread (which is the one that closes) or holds a worker guard, which close waits out before
        // the slices go; a volatile read of a GPU-written word is the intended access.
        unsafe { core::ptr::read_volatile(p) }
    }

    /// The id for `name` (NULs trimmed), handing out the next while fewer than [`CRUMB_CAP`] exist; 0 when
    /// the name is empty or the table is full. Allocates only the first time a name is seen.
    fn id_of(&self, name: &[u8]) -> u32 {
        let r = vk_fnv1a_64_trim_nul(name);
        let len = r.trimmed_len as usize;
        if len == 0 {
            return 0;
        }
        let mut t = self.names.lock();
        if let Some(&id) = t.ids.get(&r.hash) {
            return id;
        }
        let next = t.names.len() as u32 + 1;
        if next >= CRUMB_CAP {
            return 0;
        }
        let text = String::from_utf8_lossy(&name[..len.min(name.len())]).into_owned();
        t.names.push(text);
        t.ids.insert(r.hash, next);
        next
    }

    /// Writes id's name, or "(none)" for 0 or an id never handed out.
    fn write_name(&self, id: u32, out: &mut dyn Write) {
        let t = self.names.lock();
        let name = if id == 0 { None } else { t.names.get(id as usize - 1) };
        let _ = out.write_str(name.map_or("(none)", String::as_str));
    }
}

/// Fault state.
pub struct FaultState {
    /// The device-loss report was taken.
    pub(crate) captured: bool,
    /// The crumb buffer behind [`Crumb`].
    pub(crate) crumb_buffer: vk::Buffer,
    crumb_alloc: Option<Allocation>,
    /// `VK_EXT_device_fault` is enabled.
    has_device_fault: bool,
    /// `alloy.gpudebug=1`: every label outside a render pass leaves a crumb, not only each list's head.
    pub(crate) every_label: bool,
    /// The last crumb id recorded on the CPU side.
    last_cpu_pass: u32,
}

impl FaultState {
    /// Nothing captured.
    pub const fn new() -> Self {
        Self {
            captured: false,
            crumb_buffer: vk::Buffer::null(),
            crumb_alloc: None,
            has_device_fault: false,
            every_label: false,
            last_cpu_pass: 0,
        }
    }
}

/// Makes the crumb buffer; a device without host-visible mapped memory for it runs without
/// one. `every_label` is `alloy.gpudebug`.
pub(crate) fn open_fault(sh: &Shared, b: &mut Backend, every_label: bool) {
    let f = &mut b.dev.fault;
    f.has_device_fault = sh.gpu.ext.device_fault.is_some();
    f.every_label = every_label;
    let info = vk::BufferCreateInfo::default()
        .size(4)
        .usage(vk::BufferUsageFlags::TRANSFER_DST)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let mem = MemoryUse { flags: ALLOC_HOST_RANDOM | ALLOC_MAPPED, ..MemoryUse::default() };
    let Ok((buf, alloc, ai)) = sh.gpu.vma.create_buffer(&info, &mem) else {
        return;
    };
    if ai.mapped.is_null() {
        sh.gpu.vma.destroy_buffer(buf, alloc);
        return;
    }
    let p = ai.mapped.cast::<u32>();
    // SAFETY: VMA mapped at least the 4 bytes asked for, at an offset aligned for the buffer (`u32` alignment
    // at least); nothing reads it before this store.
    unsafe { core::ptr::write_volatile(p, 0) };
    f.crumb_buffer = buf;
    f.crumb_alloc = Some(alloc);
    sh.crumb.ptr.store(p, Ordering::Release);
    sh.crumb.buffer.store(1, Ordering::Release);
    crate::device::labels::name_object(sh, buf, "cx-pass-crumb");
}

/// Frees the crumb buffer. Called after the device is idle; clears the shared pointer
/// before the memory goes.
pub(crate) fn close_fault(sh: &Shared, b: &mut Backend) {
    sh.crumb.ptr.store(core::ptr::null_mut(), Ordering::Release);
    sh.crumb.buffer.store(0, Ordering::Release);
    let f = &mut b.dev.fault;
    if let Some(a) = f.crumb_alloc.take() {
        sh.gpu.vma.destroy_buffer(f.crumb_buffer, a);
    }
    f.crumb_buffer = vk::Buffer::null();
}

/// Records a breadcrumb for `name` into `cmd`: a list's own name (`list_head`)
/// always, a label only under `alloy.gpudebug=1`. `can_fill` is false inside a render pass or dynamic
/// rendering and on the async queue, where only the CPU-side id is kept. The fill sits behind a transfer
/// barrier that orders it after the crumb before it; the barrier is counted in the translate tally.
pub(crate) fn record_crumb(
    sh: &Shared,
    b: &mut Backend,
    cmd: vk::CommandBuffer,
    name: &[u8],
    list_head: bool,
    can_fill: bool,
) {
    let id = sh.crumb.id_of(name);
    if id == 0 {
        return;
    }
    let f = &mut b.dev.fault;
    f.last_cpu_pass = id;
    if !(list_head || f.every_label) || !can_fill || f.crumb_buffer == vk::Buffer::null() || cmd == vk::CommandBuffer::null()
    {
        return;
    }
    let mb = [vk::MemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];
    let di = vk::DependencyInfo::default().memory_barriers(&mb);
    let buf = f.crumb_buffer;
    // SAFETY: `cmd` is recording outside a render pass on the graphics queue (`can_fill`); `buf` lives until
    // close, which waits for the device first; 4 bytes at offset 0 is the whole buffer, a multiple of 4.
    unsafe {
        sh.gpu.device.cmd_pipeline_barrier2(cmd, &di);
        sh.gpu.device.cmd_fill_buffer(cmd, buf, 0, 4, id);
    }
    crate::device::timing::note_barrier(b);
}

/// The pass name a crumb value stands for: "(none)" for 0 or unknown. Any thread.
pub fn crumb_name(sh: &Shared, crumb: u32, out: &mut TextOut<'_>) {
    sh.crumb.write_name(crumb, out);
}

/// Logs the crumbs and, when the device was lost and `VK_EXT_device_fault` is on, the driver's fault record.
/// A device loss is reported once; a stall report (`device_lost` false) logs the crumb
/// line only, every time.
pub(crate) fn capture(sh: &Shared, b: &mut Backend, device_lost: bool) {
    let f = &mut b.dev.fault;
    if device_lost {
        if f.captured {
            return;
        }
        f.captured = true;
    }
    let gpu_id = sh.crumb.last();
    let cpu_id = f.last_cpu_pass;
    let mut l = LineBuf::new();
    let _ = l.write_str("VkBackend: [fault] last GPU pass breadcrumb='");
    sh.crumb.write_name(gpu_id, &mut l);
    let _ = write!(l, "' (id={gpu_id}), last CPU-recorded pass='");
    sh.crumb.write_name(cpu_id, &mut l);
    let _ = write!(
        l,
        "' (id={cpu_id}), {}; {}",
        if f.every_label {
            "one per label outside a render pass"
        } else {
            "one per command list (alloy.gpudebug=1 leaves one per label)"
        },
        sh.gpu.props.probe.driver.as_str()
    );
    global_always(l.as_str());
    if !device_lost || !f.has_device_fault {
        return;
    }
    let Some(df) = sh.gpu.ext.device_fault.as_ref() else {
        return;
    };
    let mut counts = vk::DeviceFaultCountsEXT::default();
    // SAFETY: the counts query takes a null info pointer; `counts` is a live local the driver fills.
    let r1 = unsafe { (df.fp().get_device_fault_info_ext)(df.device(), &mut counts, core::ptr::null_mut()) };
    if r1 != vk::Result::SUCCESS && r1 != vk::Result::INCOMPLETE {
        let mut l = LineBuf::new();
        let _ = write!(l, "VkBackend: [fault] vkGetDeviceFaultInfoEXT(counts) returned {r1:?}");
        global_always(l.as_str());
        return;
    }
    let mut addrs = [vk::DeviceFaultAddressInfoEXT::default(); FAULT_ADDRESSES];
    let mut vends = [vk::DeviceFaultVendorInfoEXT::default(); FAULT_VENDORS];
    let addr_cap = counts.address_info_count.min(FAULT_ADDRESSES as u32);
    let vend_cap = counts.vendor_info_count.min(FAULT_VENDORS as u32);
    counts.address_info_count = addr_cap;
    counts.vendor_info_count = vend_cap;
    counts.vendor_binary_size = 0;
    let mut info = vk::DeviceFaultInfoEXT::default();
    if addr_cap > 0 {
        info.p_address_infos = addrs.as_mut_ptr();
    }
    if vend_cap > 0 {
        info.p_vendor_infos = vends.as_mut_ptr();
    }
    // SAFETY: `info` points at local arrays of at least the counts it passes in; no vendor binary is asked for
    // (size 0, null pointer). The driver writes no more than those counts.
    let r2 = unsafe { (df.fp().get_device_fault_info_ext)(df.device(), &mut counts, &mut info) };
    if r2 != vk::Result::SUCCESS && r2 != vk::Result::INCOMPLETE {
        let mut l = LineBuf::new();
        let _ = write!(l, "VkBackend: [fault] vkGetDeviceFaultInfoEXT(info) returned {r2:?}");
        global_always(l.as_str());
        return;
    }
    // The driver reports how many it wrote; never read past what was handed in: a count
    // above the array's size is clamped.
    let n_addr = counts.address_info_count.min(addr_cap) as usize;
    let n_vend = counts.vendor_info_count.min(vend_cap) as usize;
    let desc = c_text(&info.description);
    let mut l = LineBuf::new();
    let _ = write!(l, "VkBackend: [fault] VK_EXT_device_fault: '{desc}' (addresses={n_addr})");
    global_always(l.as_str());
    for (i, a) in addrs[..n_addr].iter().enumerate() {
        let mut l = LineBuf::new();
        let _ = write!(
            l,
            "VkBackend: [fault]   addr[{i}]: {:?} @ 0x{:016x} (precision=0x{:x})",
            a.address_type, a.reported_address, a.address_precision
        );
        global_always(l.as_str());
    }
    for (i, v) in vends[..n_vend].iter().enumerate() {
        let what = c_text(&v.description);
        let mut l = LineBuf::new();
        let _ = write!(
            l,
            "VkBackend: [fault]   vendor[{i}]: '{what}' code=0x{:x} data=0x{:x}",
            v.vendor_fault_code, v.vendor_fault_data
        );
        global_always(l.as_str());
    }
}

/// A driver-filled `char[N]` as text: up to its first NUL (all of it when none), invalid UTF-8 cut.
pub(crate) fn c_text(raw: &[core::ffi::c_char]) -> &str {
    // SAFETY: `c_char` and `u8` have the same size and alignment; the slice is borrowed for the result's life.
    let bytes = unsafe { core::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), raw.len()) };
    let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
    match core::str::from_utf8(&bytes[..end]) {
        Ok(s) => s,
        // Cut at the first invalid byte: the valid prefix.
        Err(e) => core::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
    }
}

// ---- validation messenger ----

/// The validation messenger's book: the layer calls the
/// callback from any thread with no backend to reach, so the count is process-wide.
struct ValidationState {
    /// Messages the messenger has seen; reset when a messenger is made.
    logged: AtomicU32,
}

static VALIDATION: ValidationState = ValidationState { logged: AtomicU32::new(0) };

/// The messenger `open` creates when debug utils are on and `alloy.gpudebug=1`:
/// errors and warnings of the validation, general and performance kinds, into [`debug_messenger_callback`].
pub(crate) fn messenger_info() -> vk::DebugUtilsMessengerCreateInfoEXT<'static> {
    VALIDATION.logged.store(0, Ordering::Relaxed);
    vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING)
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(debug_messenger_callback))
}

/// The line logged once the messenger exists.
pub(crate) const MESSENGER_ARMED: &str =
    "VkBackend: VkDebugUtilsMessengerEXT armed (alloy.gpudebug=1) -- validation warnings/errors log to cx.log";

/// Takes the next message number, or `None` past [`MAX_VALIDATION_LOGS`] (the counter stops there, so it
/// never wraps back into logging).
fn next_validation() -> Option<u32> {
    VALIDATION.logged
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < MAX_VALIDATION_LOGS).then_some(n + 1))
        .ok()
        .map(|n| n + 1)
}

/// Logs a validation message as `VkValidation [ERR|WARN]: ...`, the 200th with a mute note, none after.
/// Any thread (the driver calls it from wherever the offending call was made).
unsafe extern "system" fn debug_messenger_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut c_void,
) -> vk::Bool32 {
    if data.is_null() {
        return vk::FALSE;
    }
    // SAFETY: the loader passes a callback-data struct valid for the call.
    let msg = unsafe { (*data).p_message };
    if msg.is_null() {
        return vk::FALSE;
    }
    let Some(n) = next_validation() else {
        return vk::FALSE;
    };
    // SAFETY: `p_message` is a NUL-terminated string valid for the call.
    let text = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    let sev = if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) { "ERR" } else { "WARN" };
    let mut line = String::with_capacity(text.len() + 64);
    let _ = write!(line, "VkValidation [{sev}]: {text}");
    if n == MAX_VALIDATION_LOGS {
        line.push_str(" (limit reached; further messages muted)");
    }
    global_always(&line);
    vk::FALSE
}

/// The one-line GPU and driver fingerprint, into `out`.
pub(crate) fn driver_summary(
    props: &vk::PhysicalDeviceProperties,
    drv: &vk::PhysicalDeviceDriverProperties<'_>,
    out: &mut dyn Write,
) {
    let dev_name = c_text(&props.device_name);
    let drv_name = c_text(&drv.driver_name);
    let drv_info = c_text(&drv.driver_info);
    let _ = write!(
        out,
        "{dev_name} ({}, 0x{:04x}:0x{:04x}) \u{b7} ",
        device_type_name(props.device_type),
        props.vendor_id,
        props.device_id
    );
    if drv_name.is_empty() {
        let _ = write!(out, "driver 0x{:x}", props.driver_version);
    } else if drv_info.is_empty() {
        let _ = out.write_str(drv_name);
    } else {
        let _ = write!(out, "{drv_name} ({drv_info})");
    }
    let api = props.api_version;
    let _ = write!(
        out,
        " [raw 0x{:x}], Vulkan {}.{}.{}",
        props.driver_version,
        vk::api_version_major(api),
        vk::api_version_minor(api),
        vk::api_version_patch(api)
    );
    let cv = drv.conformance_version;
    if cv.major != 0 {
        let _ = write!(out, ", CTS {}.{}.{}.{}", cv.major, cv.minor, cv.subminor, cv.patch);
    }
}

/// The name a device type is logged under (spelling kept stable for log greps).
fn device_type_name(t: vk::PhysicalDeviceType) -> &'static str {
    match t {
        vk::PhysicalDeviceType::INTEGRATED_GPU => "IntegratedGpu",
        vk::PhysicalDeviceType::DISCRETE_GPU => "DiscreteGpu",
        vk::PhysicalDeviceType::VIRTUAL_GPU => "VirtualGpu",
        vk::PhysicalDeviceType::CPU => "Cpu",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crumb_ids_are_stable_and_capped() {
        let c = Crumb::new();
        assert_eq!(c.id_of(b""), 0);
        assert_eq!(c.id_of(b"\0\0"), 0);
        let a = c.id_of(b"shadows\0");
        assert_eq!(a, 1);
        assert_eq!(c.id_of(b"shadows"), 1);
        assert_eq!(c.id_of(b"gbuffer"), 2);
        let mut buf = [0u8; 32];
        let mut out = TextOut::new(&mut buf);
        c.write_name(1, &mut out);
        let n = out.total();
        assert_eq!(&buf[..n], b"shadows");
        for i in 0..400u32 {
            let mut name = LineBuf::new();
            let _ = write!(name, "pass {i}");
            c.id_of(name.as_str().as_bytes());
        }
        assert_eq!(c.names.lock().names.len() as u32, CRUMB_CAP - 1);
        assert_eq!(c.id_of(b"one too many"), 0);
    }

    #[test]
    fn unknown_crumb_reads_none() {
        let c = Crumb::new();
        let mut buf = [0u8; 16];
        let mut out = TextOut::new(&mut buf);
        c.write_name(7, &mut out);
        let n = out.total();
        assert_eq!(&buf[..n], b"(none)");
        assert_eq!(c.last(), 0);
    }

    #[test]
    fn c_text_stops_at_nul() {
        let raw: [core::ffi::c_char; 6] = [b'a' as _, b'b' as _, 0, b'c' as _, 0, 0];
        assert_eq!(c_text(&raw), "ab");
        let full: [core::ffi::c_char; 2] = [b'x' as _, b'y' as _];
        assert_eq!(c_text(&full), "xy");
    }

    #[test]
    fn driver_summary_matches_the_csharp_shape() {
        let mut props = vk::PhysicalDeviceProperties::default();
        props.vendor_id = 0x10de;
        props.device_id = 0x2684;
        props.driver_version = 0x1234;
        props.api_version = vk::make_api_version(0, 1, 3, 280);
        props.device_type = vk::PhysicalDeviceType::DISCRETE_GPU;
        for (d, s) in props.device_name.iter_mut().zip(b"GPU X\0") {
            *d = *s as core::ffi::c_char;
        }
        let mut drv = vk::PhysicalDeviceDriverProperties::default();
        for (d, s) in drv.driver_name.iter_mut().zip(b"NV\0") {
            *d = *s as core::ffi::c_char;
        }
        drv.conformance_version = vk::ConformanceVersion { major: 1, minor: 3, subminor: 8, patch: 2 };
        let mut l = LineBuf::new();
        driver_summary(&props, &drv, &mut l);
        assert_eq!(
            l.as_str(),
            "GPU X (DiscreteGpu, 0x10de:0x2684) \u{b7} NV [raw 0x1234], Vulkan 1.3.280, CTS 1.3.8.2"
        );
    }
}
