//! Creating the logical device, its queues and VMA, opening and closing the slice's own objects, the LIVE line,
//! and destroying the GPU last.
//!
//! The instance and the physical device come from [`crate::device::probe`]; no layer is enabled (validation is
//! whatever the user's loader injects), and `VK_EXT_debug_utils` is on when the loader offers it. Each device
//! extension is enabled only when offered and wanted ([`OpenParams`]); each extension's function table is loaded
//! through ash's wrapper and is `None` when off. `VK_AMD_anti_lag` has no ash wrapper: its one function is resolved by
//! `vkGetDeviceProcAddr` into [`AntiLagFn`].

use alloc::string::String;
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use ash::vk;
use core::ffi::{c_char, CStr};
use core::fmt::Write;

use cx_core::graphics::vk::backend::{
    vk_compute_heap_limits, vk_d32_copies_blit, vk_has_lazy_memory, vk_host_shares_device, vk_is_unified_memory,
    vk_pick_low_latency, HeapLimitResult,
};
use cx_core::graphics::vk::sync::{pick_async_family, pick_transfer_family};
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, Gpu, Shared};
use crate::convert;
use crate::device::latency::{self, AntiLagFn, LatencyKind, PhysicalDeviceAntiLagFeaturesAmd, ANTI_LAG_NAME};
use crate::device::probe::{self, on, DeviceProps, API_FLOOR, SWAPCHAIN_EXT};
use crate::device::sync::{self, Lane};
use crate::device::{fault, interlude, labels, present, timing};
use crate::error::{LineBuf, Outcome, Refusal};
use crate::toolchain::{vma, Toolchain};
use crate::types::{DeviceCaps, DeviceFeatures, Format, OpenParams};

/// One queue and its family.
#[derive(Clone, Copy, Debug)]
pub struct QueueRef {
    pub queue: vk::Queue,
    pub family: u32,
}

/// The device's queues. Used from the game thread only, but for `graphics` and `present`, which
/// [`crate::backend::Shared::graphics`] guards.
#[derive(Clone, Copy, Debug)]
pub struct Queues {
    /// Graphics, compute and present.
    pub graphics: QueueRef,
    /// A second compute-capable queue for the async lane, or `None` (`one_queue` or not offered).
    pub async_compute: Option<QueueRef>,
    /// A transfer-only queue for background uploads, or `None`.
    pub transfer: Option<QueueRef>,
    /// Where a chain made for frame generation's pairs is presented, or `None` where the family has no queue to spare: a
    /// present waits for the work its queue was given before it, which on the graphics queue is the next frame's.
    pub present: Option<QueueRef>,
}

/// Extension function tables; `None` when the extension is off.
pub struct ExtFns {
    pub surface: Option<ash::khr::surface::Instance>,
    #[cfg(not(windows))]
    pub xlib_surface: Option<ash::khr::xlib_surface::Instance>,
    #[cfg(windows)]
    pub win32_surface: Option<ash::khr::win32_surface::Instance>,
    pub swapchain: Option<ash::khr::swapchain::Device>,
    pub debug_utils_instance: Option<ash::ext::debug_utils::Instance>,
    pub debug_utils: Option<ash::ext::debug_utils::Device>,
    /// The validation messenger (`alloy.gpudebug=1` with debug utils), or null.
    pub messenger: vk::DebugUtilsMessengerEXT,
    pub eds3: Option<ash::ext::extended_dynamic_state3::Device>,
    pub mesh: Option<ash::ext::mesh_shader::Device>,
    pub device_fault: Option<ash::ext::device_fault::Device>,
    /// `Some` only when Reflex was picked and its three required entry points resolved.
    pub low_latency2: Option<ash::nv::low_latency2::Device>,
    /// `vkGetLatencyTimingsNV` resolved too (optional: the timing report needs it, pacing does not).
    pub nv_timings: bool,
    pub anti_lag: Option<AntiLagFn>,
    /// `VK_EXT_graphics_pipeline_library` is enabled (it has no functions of its own).
    pub gpl: bool,
    /// `VK_EXT_full_screen_exclusive` is enabled: every chain asks never to be given the screen to itself
    /// (`alloy.sharescreen`; only the struct is used, none of its functions).
    pub share_screen: bool,
}

// ---- extension names ----

const VIEWPORT_LAYER_EXT: &CStr = c"VK_EXT_shader_viewport_index_layer";
const MEMORY_BUDGET_EXT: &CStr = c"VK_EXT_memory_budget";
const EDS3_EXT: &CStr = c"VK_EXT_extended_dynamic_state3";
const GPL_EXT: &CStr = c"VK_EXT_graphics_pipeline_library";
const PIPELINE_LIBRARY_EXT: &CStr = c"VK_KHR_pipeline_library";
const DEVICE_FAULT_EXT: &CStr = c"VK_EXT_device_fault";
const MESH_EXT: &CStr = c"VK_EXT_mesh_shader";
const PRIORITY_EXT: &CStr = c"VK_EXT_memory_priority";
const PRESENT_ID_EXT: &CStr = c"VK_KHR_present_id";
const NV_LOW_LATENCY2_EXT: &CStr = c"VK_NV_low_latency2";
const FULL_SCREEN_EXT: &CStr = c"VK_EXT_full_screen_exclusive";

/// The entry points `ash::nv::low_latency2::Device` calls that pacing cannot do without.
const NV_REQUIRED: [&CStr; 3] = [c"vkSetLatencySleepModeNV", c"vkLatencySleepNV", c"vkSetLatencyMarkerNV"];

/// The device extensions enabled at most (swapchain, layer, budget, eds3, gpl + pipeline library, fault, mesh,
/// priority, full-screen exclusive, present id + low latency 2).
pub(crate) const MAX_DEVICE_EXTS: usize = 12;

/// The creation line's markers and their lines.
const PRIORITY_ON: &str =
    "VkBackend: [vram] priority high=targets,shadows,arena low=textures -- the driver keeps what draws every frame in VRAM before the textures";
const PRIORITY_ABSENT: &str =
    "VkBackend: [vram] priority absent -- the driver lacks VK_EXT_memory_priority, so it picks what leaves VRAM itself";

/// Said on Windows when `alloy.sharescreen` is on and cannot be done.
const SHARE_SCREEN_ABSENT: &str =
    "VkBackend: [present] alloy.sharescreen=1 does nothing here -- the driver lacks VK_EXT_full_screen_exclusive, so it picks how the window is shown";

/// What [`open`] decided to enable beyond the floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Enabled {
    pub(crate) viewport_layer: bool,
    pub(crate) memory_budget: bool,
    pub(crate) dyn_blend: bool,
    pub(crate) libraries: bool,
    pub(crate) device_fault: bool,
    pub(crate) mesh: bool,
    pub(crate) memory_priority: bool,
    pub(crate) share_screen: bool,
    pub(crate) latency: LatencyKind,
}

/// The device extensions `e` enables, in a fixed order.
pub(crate) fn device_extensions(e: &Enabled) -> ArrayVec<&'static CStr, MAX_DEVICE_EXTS> {
    let mut v = ArrayVec::new();
    v.push(SWAPCHAIN_EXT);
    let picks: [(bool, &'static CStr); 6] = [
        (e.viewport_layer, VIEWPORT_LAYER_EXT),
        (e.memory_budget, MEMORY_BUDGET_EXT),
        (e.dyn_blend, EDS3_EXT),
        (e.libraries, GPL_EXT),
        (e.libraries, PIPELINE_LIBRARY_EXT),
        (e.device_fault, DEVICE_FAULT_EXT),
    ];
    v.extend(picks.iter().filter(|(on, _)| *on).map(|(_, n)| *n));
    if e.mesh {
        v.push(MESH_EXT);
    }
    if e.memory_priority {
        v.push(PRIORITY_EXT);
    }
    if e.share_screen {
        v.push(FULL_SCREEN_EXT);
    }
    match e.latency {
        LatencyKind::Reflex => {
            v.push(PRESENT_ID_EXT);
            v.push(NV_LOW_LATENCY2_EXT);
        }
        LatencyKind::AntiLag => v.push(ANTI_LAG_NAME),
        LatencyKind::Off => {}
    }
    v
}

/// The `[queues]` line: which families the async and transfer lanes took (-1: none).
pub(crate) fn write_queues_line(one_queue: bool, family: u32, async_family: i32, transfer_family: i32, out: &mut dyn Write) {
    let _ = if one_queue {
        out.write_str(
            "VkBackend: [queues] alloy.onequeue=1 -- every submit rides the graphics queue, no async or transfer queue",
        )
    } else {
        write!(
            out,
            "VkBackend: [queues] graphics family {family}, async family {async_family}, transfer family {transfer_family} \
             (-1 = none, its work rides the graphics queue)"
        )
    };
}

/// The async and transfer families `cx_core` picks of `families`; -1 for none.
/// Both differ from the graphics family, which has graphics, and from each other.
pub(crate) fn queue_picks(families: &[vk::QueueFamilyProperties]) -> (i32, i32) {
    if families.is_empty() {
        return (-1, -1);
    }
    let flags: Vec<u32> = families.iter().map(|q| q.queue_flags.as_raw()).collect();
    let counts: Vec<u32> = families.iter().map(|q| q.queue_count).collect();
    let gw: Vec<u32> = families.iter().map(|q| q.min_image_transfer_granularity.width).collect();
    let gh: Vec<u32> = families.iter().map(|q| q.min_image_transfer_granularity.height).collect();
    let gd: Vec<u32> = families.iter().map(|q| q.min_image_transfer_granularity.depth).collect();
    (pick_async_family(&flags, &counts), pick_transfer_family(&flags, &counts, &gw, &gh, &gd))
}

/// The family with a queue to spare for [`Queues::present`]: the graphics one, whose window images need no sharing, else the
/// async one.
fn present_family(families: &[vk::QueueFamilyProperties], graphics: u32, async_family: i32) -> Option<u32> {
    let spare = |f: u32| families.get(f as usize).is_some_and(|q| q.queue_count >= 2);
    [Some(graphics), u32::try_from(async_family).ok()].into_iter().flatten().find(|&f| spare(f))
}

/// The `[vram] cap` line for a cap above 0; true when the limits apply.
pub(crate) fn write_cap_line(cap_mib: i64, r: &HeapLimitResult, out: &mut dyn Write) -> bool {
    let card_mib = r.card_bytes >> 20;
    if r.applied == 0 {
        let _ = write!(
            out,
            "VkBackend: [vram] cap none -- alloy.vramcap {cap_mib}MiB is not below the card's {card_mib}MiB device-local, so nothing is capped"
        );
        return false;
    }
    let _ = write!(
        out,
        "VkBackend: [vram] cap {cap_mib}MiB -- alloy.vramcap holds the device-local heaps to {cap_mib}MiB of the card's {card_mib}MiB"
    );
    true
}

/// "on" when `on`, "unavail" when asked for but the device cannot, else "off".
fn path_word(on: bool, asked: bool) -> &'static str {
    if on {
        "on"
    } else if asked {
        "unavail"
    } else {
        "off"
    }
}

/// The active path of `f` opened with `asked`: "dynblend=.., gpl=.., device_fault=.., queues=N, fp16=..".
pub(crate) fn write_active_path_of(f: &DeviceFeatures, asked: &OpenParams, out: &mut dyn Write) {
    let queues = if asked.one_queue != 0 { 1 } else { 1 + u32::from(f.has_async != 0) + u32::from(f.has_transfer != 0) };
    let _ = write!(
        out,
        "dynblend={}, gpl={}, device_fault={}, queues={queues}, fp16={}",
        path_word(f.dynamic_blend_capable != 0, asked.dyn_blend != 0),
        path_word(f.libraries_capable != 0, asked.gpl != 0),
        if f.device_fault != 0 { "on" } else { "off" },
        if f.fp16 != 0 { "on" } else { "off" },
    );
}

/// What the LIVE line says.
pub(crate) struct LiveFacts<'a> {
    pub(crate) caps: DeviceCaps,
    pub(crate) bindless_cap: u32,
    pub(crate) labels: bool,
    pub(crate) async_family: Option<u32>,
    pub(crate) transfer_family: Option<u32>,
    pub(crate) dyn_blend: bool,
    pub(crate) dyn_blend_asked: bool,
    pub(crate) libraries: bool,
    pub(crate) gpl_asked: bool,
    pub(crate) device_fault: bool,
    pub(crate) lazy_memory: bool,
    pub(crate) scalar_blocks: bool,
    /// The low-latency status line.
    pub(crate) latency: &'a str,
}

/// The LIVE line.
pub(crate) fn write_live(f: &LiveFacts<'_>, out: &mut dyn Write) {
    let _ = out.write_str("VkBackend: LIVE -- ");
    probe::write_caps(&f.caps, out);
    let _ = write!(out, ", {} bindless textures, debug labels {}, async compute ", f.bindless_cap, if f.labels { "on" } else { "off" });
    let _ = match f.async_family {
        Some(n) => write!(out, "on queue family {n}"),
        None => out.write_str("on the graphics queue (no compute-only family)"),
    };
    let _ = out.write_str(", first fills ");
    let _ = match f.transfer_family {
        Some(n) => write!(out, "on transfer queue family {n}"),
        None => out.write_str("on the graphics queue (no copy-only family)"),
    };
    let _ = write!(
        out,
        ", {}{}; {}{}; device-fault {}{}; the engine block in {} layout; low-latency {}; Vulkan presents the frame itself",
        if f.dyn_blend { "blend is dynamic state, one pipeline for every blend mode" } else { "blend is baked into each pipeline" },
        if f.dyn_blend_asked { "" } else { " (alloy.dynblend=0)" },
        if f.libraries { "first-use pipelines are linked from libraries" } else { "pipelines are built whole" },
        if f.gpl_asked { "" } else { " (alloy.gpl=0)" },
        if f.device_fault { "on" } else { "off" },
        if f.lazy_memory {
            "; transient targets take lazily allocated memory"
        } else {
            "; no lazily allocated memory type, so a transient target takes ordinary device memory"
        },
        if f.scalar_blocks { "scalar" } else { "std140" },
        f.latency,
    );
}

/// Logs the LIVE line. Runs once every slice is open (the bindless seat count is `pipeline`'s). Game thread, cold.
pub(crate) fn say_live(sh: &Shared, b: &Backend) {
    let gpu = &sh.gpu;
    let mut lat = LineBuf::new();
    b.dev.latency.write_status(&mut lat);
    let bindless_cap = sh.jobs.lock().bindless_cap;
    let facts = LiveFacts {
        caps: gpu.caps,
        bindless_cap,
        labels: gpu.features.debug_utils != 0,
        async_family: gpu.queues.async_compute.map(|q| q.family),
        transfer_family: gpu.queues.transfer.map(|q| q.family),
        dyn_blend: gpu.features.dynamic_blend_capable != 0,
        dyn_blend_asked: gpu.props.asked.dyn_blend != 0,
        libraries: gpu.features.libraries_capable != 0,
        gpl_asked: gpu.props.asked.gpl != 0,
        device_fault: gpu.features.device_fault != 0,
        lazy_memory: gpu.props.lazy_memory,
        scalar_blocks: gpu.features.scalar_blocks != 0,
        latency: lat.as_str(),
    };
    let mut line = String::new();
    write_live(&facts, &mut line);
    global_always(&line);
}

/// A Rust bool as a Vulkan one.
const fn b32(b: bool) -> vk::Bool32 {
    if b { vk::TRUE } else { vk::FALSE }
}

/// `alloy.sharescreen` counts: only Windows drivers can give a window the screen to itself.
const fn wants_share(params: &OpenParams) -> bool {
    cfg!(windows) && params.share_screen != 0
}

/// Opens the GPU: the instance ([`probe::open_instance`]), the physical device ([`probe::pick`]), the device with
/// its queues and extension tables, and the VMA allocator with the VRAM cap's per-heap limits (`cx_core`
/// `vk_compute_heap_limits`). Logs the `[queues]` and `[vram]` lines. Requires [`Toolchain::init`] with a loader,
/// shaderc and VMA. On `Err`, everything it created is destroyed and `why` names the reason (the caller logs it).
/// Game thread.
pub(crate) fn open(params: &OpenParams, why: &mut LineBuf) -> Outcome<Gpu> {
    let inst = probe::open_instance(wants_share(params), why)?;
    let built = match Toolchain::get().and_then(|t| t.vma.as_ref()) {
        // `open_instance` refused already without VMA; this arm only keeps the borrow honest.
        None => {
            let _ = why.write_str("the staged shaderc or VMA library did not load from the install folder");
            Err(Refusal::Unsupported)
        }
        Some(fns) => match probe::pick(&inst.instance, why) {
            Ok((phys, mut props)) => {
                props.asked = params.without_folder();
                build(&inst, phys, props, params, fns, why).map(|b| (phys, b))
            }
            Err(e) => Err(e),
        },
    };
    match built {
        Ok((phys, b)) => Ok(Gpu {
            entry: inst.entry,
            instance: inst.instance,
            phys,
            device: b.device,
            queues: b.queues,
            ext: b.ext,
            vma: b.vma,
            props: b.props,
            caps: b.caps,
            features: b.features,
            mesh_stages: b.mesh_stages,
            d32_copies_blit: b.d32_copies_blit,
        }),
        Err(e) => {
            // SAFETY: nothing made on the instance is left (`build` destroys its device on every refusal).
            unsafe { inst.instance.destroy_instance(None) };
            Err(e)
        }
    }
}

/// What [`build`] made on the instance.
struct Built {
    device: ash::Device,
    queues: Queues,
    ext: ExtFns,
    vma: vma::Allocator,
    props: DeviceProps,
    caps: DeviceCaps,
    features: DeviceFeatures,
    mesh_stages: u64,
    d32_copies_blit: bool,
}

/// Does this device take its D32F copies as blits (`cx_core` `vk_d32_copies_blit`)?
fn d32_copies_blit(instance: &ash::Instance, phys: vk::PhysicalDevice, vendor_id: u32) -> bool {
    let both = vk::FormatFeatureFlags::BLIT_SRC | vk::FormatFeatureFlags::BLIT_DST;
    // SAFETY: a query on the live instance's physical device; every argument is a plain value.
    let p = unsafe { instance.get_physical_device_format_properties(phys, convert::format(Format::D32F)) };
    vk_d32_copies_blit(vendor_id, p.optimal_tiling_features.contains(both))
}

/// The device on `phys`, up to the allocator. On `Err` the device, if made, is destroyed again;
/// the instance is the caller's.
fn build(
    inst: &probe::Instance,
    phys: vk::PhysicalDevice,
    mut props: DeviceProps,
    params: &OpenParams,
    vma_fns: &'static vma::VmaFns,
    why: &mut LineBuf,
) -> Outcome<Built> {
    let instance = &inst.instance;
    let family = props.family;
    let one_queue = params.one_queue != 0;
    let (async_family, transfer_family) = if one_queue { (-1, -1) } else { queue_picks(&props.queue_families) };
    let mut line = LineBuf::new();
    write_queues_line(one_queue, family, async_family, transfer_family, &mut line);
    global_always(line.as_str());

    // What the device offers of what is wanted.
    let has = |n: &CStr| probe::ext_listed(&props.extensions, n.to_bytes());
    let layer_ext = props.viewport_index && has(VIEWPORT_LAYER_EXT);
    let memory_budget = has(MEMORY_BUDGET_EXT);
    let eds3_ext = params.dyn_blend != 0 && has(EDS3_EXT);
    let gpl_ext = params.gpl != 0 && has(GPL_EXT) && has(PIPELINE_LIBRARY_EXT);
    let fault_ext = has(DEVICE_FAULT_EXT);
    let mesh_asked = params.mesh_shaders != 0;
    let mesh_ext = mesh_asked && has(MESH_EXT);
    let prio_ext = has(PRIORITY_EXT);
    let nv_ext = has(NV_LOW_LATENCY2_EXT);
    let present_id_ext = has(PRESENT_ID_EXT);
    let amd_ext = has(ANTI_LAG_NAME);
    let share_screen = inst.surface_caps2 && has(FULL_SCREEN_EXT);
    if wants_share(params) && !share_screen {
        global_always(SHARE_SCREEN_ABSENT);
    }

    // Ask the device's features of every offered extension at once; an extension struct joins the chain only
    // when its extension is offered.
    let mut ask11 = vk::PhysicalDeviceVulkan11Features::default();
    let mut ask12 = vk::PhysicalDeviceVulkan12Features::default();
    let mut mesh_ask = vk::PhysicalDeviceMeshShaderFeaturesEXT::default();
    let mut eds3_ask = vk::PhysicalDeviceExtendedDynamicState3FeaturesEXT::default();
    let mut gpl_ask = vk::PhysicalDeviceGraphicsPipelineLibraryFeaturesEXT::default();
    let mut fault_ask = vk::PhysicalDeviceFaultFeaturesEXT::default();
    let mut prio_ask = vk::PhysicalDeviceMemoryPriorityFeaturesEXT::default();
    let mut present_id_ask = vk::PhysicalDevicePresentIdFeaturesKHR::default();
    let mut anti_lag_ask = PhysicalDeviceAntiLagFeaturesAmd::new(false);
    let int16 = {
        let mut asked = vk::PhysicalDeviceFeatures2::default().push_next(&mut ask11).push_next(&mut ask12);
        if mesh_ext {
            asked = asked.push_next(&mut mesh_ask);
        }
        if eds3_ext {
            asked = asked.push_next(&mut eds3_ask);
        }
        if gpl_ext {
            asked = asked.push_next(&mut gpl_ask);
        }
        if fault_ext {
            asked = asked.push_next(&mut fault_ask);
        }
        if prio_ext {
            asked = asked.push_next(&mut prio_ask);
        }
        if nv_ext && present_id_ext {
            asked = asked.push_next(&mut present_id_ask);
        }
        if amd_ext {
            asked = asked.push_next(&mut anti_lag_ask);
        }
        // SAFETY: a query on the live instance; every struct chained into `asked` lives across the call and
        // its extension is offered by this device.
        unsafe { instance.get_physical_device_features2(phys, &mut asked) };
        on(asked.features.shader_int16)
    };
    // AMD FFX FP16 shaders declare Float16 and Int16 and 16-bit storage (Vulkan 1.1/1.2 core).
    let fp16 = int16
        && on(ask12.shader_float16)
        && on(ask11.storage_buffer16_bit_access)
        && on(ask11.uniform_and_storage_buffer16_bit_access);

    let mut p11 = vk::PhysicalDeviceVulkan11Properties::default();
    let mut gpl_props = vk::PhysicalDeviceGraphicsPipelineLibraryPropertiesEXT::default();
    {
        let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut p11);
        if gpl_ext {
            p2 = p2.push_next(&mut gpl_props);
        }
        // SAFETY: a query on the live instance; the chained structs live across the call.
        unsafe { instance.get_physical_device_properties2(phys, &mut p2) };
    }
    let wave_ops = probe::wave_ops(p11.subgroup_supported_operations, p11.subgroup_supported_stages);
    let lat_pick = vk_pick_low_latency(
        props.probe.vendor_id,
        nv_ext,
        present_id_ext,
        nv_ext && present_id_ext && on(present_id_ask.present_id),
        amd_ext,
        amd_ext && on(anti_lag_ask.anti_lag),
    );
    let latency = LatencyKind::from_pick(lat_pick);
    let can_dyn_blend = eds3_ext
        && on(eds3_ask.extended_dynamic_state3_color_blend_enable)
        && on(eds3_ask.extended_dynamic_state3_color_blend_equation)
        && on(eds3_ask.extended_dynamic_state3_color_write_mask);
    let can_libraries =
        gpl_ext && on(gpl_ask.graphics_pipeline_library) && on(gpl_props.graphics_pipeline_library_fast_linking);
    let has_fault = fault_ext && on(fault_ask.device_fault);
    let mem_priority = prio_ext && on(prio_ask.memory_priority);
    let mesh = mesh_ext && on(mesh_ask.task_shader) && on(mesh_ask.mesh_shader);
    let enabled = Enabled {
        viewport_layer: layer_ext,
        memory_budget,
        dyn_blend: can_dyn_blend,
        libraries: can_libraries,
        device_fault: has_fault,
        mesh,
        memory_priority: mem_priority,
        share_screen,
        latency,
    };

    // What is enabled: the floor, what the device has of the optional core features, and the extensions' own.
    let hasf = props.has;
    let core = vk::PhysicalDeviceFeatures {
        depth_clamp: hasf.depth_clamp,
        sampler_anisotropy: hasf.sampler_anisotropy,
        multi_draw_indirect: vk::TRUE,
        // the caster bake's commands carry the ownership slot as firstInstance, which the depth stages read as
        // gl_BaseInstance: an indirect draw may only name a non-zero one with this feature
        draw_indirect_first_instance: vk::TRUE,
        texture_compression_bc: vk::TRUE,
        image_cube_array: vk::TRUE,
        independent_blend: vk::TRUE,
        robust_buffer_access: vk::TRUE,
        sparse_binding: b32(props.growing_most > 0),
        sparse_residency_buffer: b32(props.growing_most > 0),
        fragment_stores_and_atomics: hasf.fragment_stores_and_atomics,
        geometry_shader: vk::TRUE,
        shader_int16: b32(fp16),
        // optical flow (`execute::frame_gen`) stores its vectors in R16G16 and its scene-change answer in R8
        shader_storage_image_extended_formats: hasf.shader_storage_image_extended_formats,
        ..Default::default()
    };
    let mut feats2 = vk::PhysicalDeviceFeatures2::default().features(core);
    let mut on11 = vk::PhysicalDeviceVulkan11Features {
        shader_draw_parameters: vk::TRUE,
        storage_buffer16_bit_access: b32(fp16),
        uniform_and_storage_buffer16_bit_access: b32(fp16),
        ..Default::default()
    };
    let mut on12 = vk::PhysicalDeviceVulkan12Features {
        draw_indirect_count: vk::TRUE,
        runtime_descriptor_array: vk::TRUE,
        descriptor_binding_partially_bound: vk::TRUE,
        descriptor_binding_variable_descriptor_count: vk::TRUE,
        shader_sampled_image_array_non_uniform_indexing: vk::TRUE,
        descriptor_binding_sampled_image_update_after_bind: vk::TRUE,
        timeline_semaphore: vk::TRUE,
        // the caster bake's vertex stages write gl_Layer, which glslang may spell as 1.2's ShaderLayer or as the
        // EXT capability; the viewport-index feature makes enabling the EXT legal where the device has it
        shader_output_layer: vk::TRUE,
        shader_output_viewport_index: b32(props.viewport_index),
        // the engine block's layout wherever it is on; `DeviceFeatures::scalar_blocks` says so to whoever writes or reads it
        scalar_block_layout: b32(props.scalar_block_layout),
        shader_float16: b32(fp16),
        ..Default::default()
    };
    let mut on13 = vk::PhysicalDeviceVulkan13Features {
        dynamic_rendering: vk::TRUE,
        synchronization2: vk::TRUE,
        maintenance4: vk::TRUE,
        // the motion search of frame generation (`execute::frame_gen`)
        shader_integer_dot_product: b32(props.packed_dot),
        ..Default::default()
    };
    let mut eds3_on = vk::PhysicalDeviceExtendedDynamicState3FeaturesEXT {
        extended_dynamic_state3_color_blend_enable: vk::TRUE,
        extended_dynamic_state3_color_blend_equation: vk::TRUE,
        extended_dynamic_state3_color_write_mask: vk::TRUE,
        ..Default::default()
    };
    let mut gpl_on =
        vk::PhysicalDeviceGraphicsPipelineLibraryFeaturesEXT { graphics_pipeline_library: vk::TRUE, ..Default::default() };
    let mut fault_on = vk::PhysicalDeviceFaultFeaturesEXT { device_fault: vk::TRUE, ..Default::default() };
    let mut prio_on = vk::PhysicalDeviceMemoryPriorityFeaturesEXT { memory_priority: vk::TRUE, ..Default::default() };
    let mut mesh_on =
        vk::PhysicalDeviceMeshShaderFeaturesEXT { task_shader: vk::TRUE, mesh_shader: vk::TRUE, ..Default::default() };
    let mut present_id_on = vk::PhysicalDevicePresentIdFeaturesKHR { present_id: vk::TRUE, ..Default::default() };
    let mut anti_lag_on = PhysicalDeviceAntiLagFeaturesAmd::new(true);

    let present_family = if one_queue { None } else { present_family(&props.queue_families, family, async_family) };
    let prio = [1.0f32; 2];
    let prio_of = |f: u32| if present_family == Some(f) { &prio[..] } else { &prio[..1] };
    let mut qci: ArrayVec<vk::DeviceQueueCreateInfo<'_>, 3> = ArrayVec::new();
    qci.push(vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(prio_of(family)));
    for f in [async_family, transfer_family] {
        if f >= 0 {
            qci.push(vk::DeviceQueueCreateInfo::default().queue_family_index(f as u32).queue_priorities(prio_of(f as u32)));
        }
    }
    let exts = device_extensions(&enabled);
    let names: ArrayVec<*const c_char, MAX_DEVICE_EXTS> = exts.iter().map(|n| n.as_ptr()).collect();
    let made = {
        let mut dci = vk::DeviceCreateInfo::default()
            .queue_create_infos(&qci)
            .enabled_extension_names(&names)
            .push_next(&mut feats2)
            .push_next(&mut on11)
            .push_next(&mut on12)
            .push_next(&mut on13);
        if can_dyn_blend {
            dci = dci.push_next(&mut eds3_on);
        }
        if can_libraries {
            dci = dci.push_next(&mut gpl_on);
        }
        if has_fault {
            dci = dci.push_next(&mut fault_on);
        }
        if mem_priority {
            dci = dci.push_next(&mut prio_on);
        }
        if mesh {
            dci = dci.push_next(&mut mesh_on);
        }
        match latency {
            LatencyKind::Reflex => dci = dci.push_next(&mut present_id_on),
            LatencyKind::AntiLag => dci = dci.push_next(&mut anti_lag_on),
            LatencyKind::Off => {}
        }
        // SAFETY: `dci`, its queue infos, priorities, 'static extension names and every chained feature struct
        // live across the call; each feature struct's extension is in the enabled list or core 1.3.
        unsafe { instance.create_device(phys, &dci, None) }
    };
    let device = match made {
        Ok(d) => d,
        Err(r) => {
            let _ = write!(why, "vkCreateDevice returned {r:?}");
            return Err(Refusal::Driver);
        }
    };

    // SAFETY: each family was asked for one queue at create, so queue 0 of it exists.
    let queue = |f: u32| QueueRef { queue: unsafe { device.get_device_queue(f, 0) }, family: f };
    // SAFETY: `present_family` answers a family created with two queues.
    let present = present_family.map(|f| QueueRef { queue: unsafe { device.get_device_queue(f, 1) }, family: f });
    let queues = Queues {
        graphics: queue(family),
        async_compute: (async_family >= 0).then(|| queue(async_family as u32)),
        transfer: (transfer_family >= 0).then(|| queue(transfer_family as u32)),
        present,
    };

    // SAFETY: `device` was made on `instance` and the name is a NUL-terminated 'static string.
    let resolve = |n: &CStr| unsafe { instance.get_device_proc_addr(device.handle(), n.as_ptr()) };
    let reflex = latency == LatencyKind::Reflex;
    let low_latency2 = (reflex && NV_REQUIRED.iter().all(|n| resolve(n).is_some()))
        .then(|| ash::nv::low_latency2::Device::new(instance, &device));
    // the presents of a chain with pairs are not Reflex's to count: it times the game by the graphics queue alone
    if let (Some(nv), Some(q)) = (&low_latency2, present.filter(|_| resolve(c"vkQueueNotifyOutOfBandNV").is_some())) {
        let info = vk::OutOfBandQueueTypeInfoNV::default().queue_type(vk::OutOfBandQueueTypeNV::PRESENT);
        // SAFETY: a live queue of this device nothing uses yet; `info` lives across the call, which the driver resolved.
        unsafe { nv.queue_notify_out_of_band(q.queue, &info) };
    }
    let nv_timings = reflex && resolve(c"vkGetLatencyTimingsNV").is_some();
    let anti_lag = if latency == LatencyKind::AntiLag {
        // SAFETY: the driver resolved `vkAntiLagUpdateAMD`, whose C prototype is
        // `void (VkDevice, const VkAntiLagDataAMD*)`, system ABI: exactly `AntiLagFn`.
        resolve(ANTI_LAG_UPDATE).map(|f| unsafe { core::mem::transmute::<unsafe extern "system" fn(), AntiLagFn>(f) })
    } else {
        None
    };
    let mut ext = ExtFns {
        surface: Some(ash::khr::surface::Instance::new(&inst.entry, instance)),
        #[cfg(not(windows))]
        xlib_surface: Some(ash::khr::xlib_surface::Instance::new(&inst.entry, instance)),
        #[cfg(windows)]
        win32_surface: Some(ash::khr::win32_surface::Instance::new(&inst.entry, instance)),
        swapchain: Some(ash::khr::swapchain::Device::new(instance, &device)),
        debug_utils_instance: inst.debug_utils.then(|| ash::ext::debug_utils::Instance::new(&inst.entry, instance)),
        debug_utils: inst.debug_utils.then(|| ash::ext::debug_utils::Device::new(instance, &device)),
        messenger: vk::DebugUtilsMessengerEXT::null(),
        eds3: can_dyn_blend.then(|| ash::ext::extended_dynamic_state3::Device::new(instance, &device)),
        mesh: mesh.then(|| ash::ext::mesh_shader::Device::new(instance, &device)),
        device_fault: has_fault.then(|| ash::ext::device_fault::Device::new(instance, &device)),
        low_latency2,
        nv_timings,
        anti_lag,
        gpl: can_libraries,
        share_screen,
    };

    // The allocator, with the VRAM cap's per-heap limits.
    let memory = props.memory;
    let heaps = (memory.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS);
    let mut sizes = [0u64; vk::MAX_MEMORY_HEAPS];
    let mut heap_flags = [0u32; vk::MAX_MEMORY_HEAPS];
    for (i, h) in memory.memory_heaps[..heaps].iter().enumerate() {
        sizes[i] = h.size;
        heap_flags[i] = h.flags.as_raw();
    }
    let mut limits = [vk::WHOLE_SIZE; vk::MAX_MEMORY_HEAPS];
    let mut capped = false;
    if params.cap_mib > 0 {
        let r = vk_compute_heap_limits(params.cap_mib, &sizes[..heaps], &heap_flags[..heaps], &mut limits);
        line = LineBuf::new();
        capped = write_cap_line(params.cap_mib, &r, &mut line);
        global_always(line.as_str());
    }
    let desc = vma::AllocatorDesc {
        instance,
        phys,
        device: &device,
        api_version: API_FLOOR,
        heap_limits: if capped { &limits[..heaps] } else { &[] },
        memory_budget,
        memory_priority: mem_priority,
    };
    let vma = match vma::Allocator::create(vma_fns, &desc) {
        Ok(a) => a,
        Err(r) => {
            let _ = write!(why, "vmaCreateAllocator returned {r:?}");
            // SAFETY: nothing was made on the device yet.
            unsafe { device.destroy_device(None) };
            return Err(Refusal::Driver);
        }
    };
    global_always(if mem_priority { PRIORITY_ON } else { PRIORITY_ABSENT });

    if inst.debug_utils && params.gpu_debug != 0 {
        if let Some(du) = ext.debug_utils_instance.as_ref() {
            let info = fault::messenger_info();
            // SAFETY: `info` lives across the call and its callback is a 'static fn; the instance is live. A refused
            // messenger only leaves validation unlogged.
            if let Ok(m) = unsafe { du.create_debug_utils_messenger(&info, None) } {
                ext.messenger = m;
                global_always(fault::MESSENGER_ARMED);
            }
        }
    }

    let types = (memory.memory_type_count as usize).min(vk::MAX_MEMORY_TYPES);
    let mut type_flags = [0u32; vk::MAX_MEMORY_TYPES];
    let mut type_heaps = [(0u32, 0u32); vk::MAX_MEMORY_TYPES];
    for (i, t) in memory.memory_types[..types].iter().enumerate() {
        type_flags[i] = t.property_flags.as_raw();
        type_heaps[i] = (t.property_flags.as_raw(), t.heap_index);
    }
    props.lazy_memory = vk_has_lazy_memory(&type_flags[..types]);
    props.mesh_refusal = probe::mesh_why(mesh_asked, mesh_ext, mesh);
    let caps = probe::caps_of(&props.limits, on(hasf.sampler_anisotropy));
    let features = DeviceFeatures {
        depth_clamp: u8::from(on(hasf.depth_clamp)),
        wave_ops: u8::from(wave_ops),
        fp16: u8::from(fp16),
        memory_budget: u8::from(memory_budget),
        memory_priority: u8::from(mem_priority),
        mesh_shaders: u8::from(mesh),
        has_async: u8::from(queues.async_compute.is_some()),
        has_transfer: u8::from(queues.transfer.is_some()),
        unified_memory: u8::from(vk_is_unified_memory(&type_flags[..types])),
        libraries_capable: u8::from(can_libraries),
        dynamic_blend_capable: u8::from(can_dyn_blend),
        low_latency: lat_pick,
        device_fault: u8::from(has_fault),
        debug_utils: u8::from(inst.debug_utils),
        scalar_blocks: u8::from(on(on12.scalar_block_layout)),
        host_shares_device: u8::from(params.host_apart == 0 && vk_host_shares_device(&type_heaps[..types], &heap_flags[..heaps])),
    };
    let mesh_stages =
        if mesh { (vk::PipelineStageFlags2::TASK_SHADER_EXT | vk::PipelineStageFlags2::MESH_SHADER_EXT).as_raw() } else { 0 };
    let d32_copies_blit = d32_copies_blit(instance, phys, props.probe.vendor_id);
    Ok(Built { device, queues, ext, vma, props, caps, features, mesh_stages, d32_copies_blit })
}

/// `VK_AMD_anti_lag`'s one function.
const ANTI_LAG_UPDATE: &CStr = c"vkAntiLagUpdateAMD";

/// The lane's word in a timeline's name and refusal.
const fn lane_word(lane: Lane) -> &'static str {
    match lane {
        Lane::Graphics => "graphics",
        Lane::Async => "async",
        Lane::Transfer => "transfer",
    }
}

/// Opens the slice's own objects once the [`Gpu`] and [`Shared`] exist: the
/// mesh refusal note, one timeline per lane that has a queue, the WhenDone room, latency, the acquire ring,
/// GPU timing and the fault crumb (and its messenger-side counter). On `Err` everything made is released again
/// ([`close_state`]) and `why` names the reason. Game thread.
pub(crate) fn open_state(sh: &Shared, b: &mut Backend, params: &OpenParams, why: &mut LineBuf) -> Outcome<()> {
    b.dev.probe.mesh_refusal.clear();
    if let Some(r) = sh.gpu.props.mesh_refusal {
        b.dev.probe.mesh_refusal.push_str(r);
    }
    for lane in Lane::ALL {
        if sync::queue_of(sh, lane).is_none() {
            continue;
        }
        match sync::make_timeline(sh) {
            Ok(sem) => {
                b.dev.sync.sems[lane.index()] = sem;
                let mut name = LineBuf::new();
                let _ = write!(name, "{} timeline", lane_word(lane));
                labels::name_object(sh, sem, name.as_str());
            }
            Err(e) => {
                let _ = write!(why, "vkCreateSemaphore refused the {} timeline", lane_word(lane));
                close_state(sh, b);
                return Err(e);
            }
        }
    }
    b.dev.sync.ledger.reserve(sync::WHEN_DONE_RESERVE);
    latency::init(sh, b, LatencyKind::from_pick(sh.gpu.features.low_latency), params.low_latency != 0);
    if let Err(e) = present::open_swap(sh, b, why) {
        close_state(sh, b);
        return Err(e);
    }
    timing::open_timing(sh, b);
    fault::open_fault(sh, b, params.gpu_debug != 0);
    Ok(())
}

/// Releases what [`open_state`] made: the swapchain and acquire ring, latency, the timelines and recording slots,
/// timing and the fault crumb. Precondition: the device is idle or lost. Idempotent.
pub(crate) fn close_state(sh: &Shared, b: &mut Backend) {
    interlude::destroy(sh);
    present::close_swap(sh, b);
    latency::dispose(sh, b);
    sync::destroy(sh, b);
    timing::close_timing(sh, b);
    fault::close_fault(sh, b);
}

/// Destroys the allocator, the device, the messenger and the instance, in that order. Precondition: every
/// slice closed (no Vulkan object of the device is left). Game thread, once.
pub(crate) fn destroy_gpu(gpu: &Gpu) {
    gpu.vma.destroy();
    // SAFETY: every object on the device is gone (precondition) and the allocator was destroyed above.
    unsafe { gpu.device.destroy_device(None) };
    if gpu.ext.messenger != vk::DebugUtilsMessengerEXT::null() {
        if let Some(du) = gpu.ext.debug_utils_instance.as_ref() {
            // SAFETY: the messenger was made on this instance and nothing else holds it.
            unsafe { du.destroy_debug_utils_messenger(gpu.ext.messenger, None) };
        }
    }
    // SAFETY: the device and the messenger, the instance's only children, are gone.
    unsafe { gpu.instance.destroy_instance(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::vk::backend::{LOW_LATENCY_AMD, LOW_LATENCY_NV2};

    fn none() -> Enabled {
        Enabled {
            viewport_layer: false,
            memory_budget: false,
            dyn_blend: false,
            libraries: false,
            device_fault: false,
            mesh: false,
            memory_priority: false,
            share_screen: false,
            latency: LatencyKind::Off,
        }
    }

    fn names(e: &Enabled) -> Vec<&'static str> {
        device_extensions(e).iter().map(|n| n.to_str().unwrap_or("")).collect()
    }

    #[test]
    fn the_floor_enables_only_the_swapchain() {
        assert_eq!(names(&none()), ["VK_KHR_swapchain"]);
    }

    #[test]
    fn every_extension_comes_in_csharp_order_and_fits() {
        let all = Enabled {
            viewport_layer: true,
            memory_budget: true,
            dyn_blend: true,
            libraries: true,
            device_fault: true,
            mesh: true,
            memory_priority: true,
            share_screen: true,
            latency: LatencyKind::Reflex,
        };
        assert_eq!(
            names(&all),
            [
                "VK_KHR_swapchain",
                "VK_EXT_shader_viewport_index_layer",
                "VK_EXT_memory_budget",
                "VK_EXT_extended_dynamic_state3",
                "VK_EXT_graphics_pipeline_library",
                "VK_KHR_pipeline_library",
                "VK_EXT_device_fault",
                "VK_EXT_mesh_shader",
                "VK_EXT_memory_priority",
                "VK_EXT_full_screen_exclusive",
                "VK_KHR_present_id",
                "VK_NV_low_latency2",
            ]
        );
        let amd = Enabled { latency: LatencyKind::AntiLag, memory_budget: true, ..none() };
        assert_eq!(names(&amd), ["VK_KHR_swapchain", "VK_EXT_memory_budget", "VK_AMD_anti_lag"]);
    }

    #[test]
    fn the_latency_pick_maps_onto_the_kind() {
        assert_eq!(LatencyKind::from_pick(LOW_LATENCY_NV2), LatencyKind::Reflex);
        assert_eq!(LatencyKind::from_pick(LOW_LATENCY_AMD), LatencyKind::AntiLag);
        assert_eq!(LatencyKind::from_pick(0), LatencyKind::Off);
    }

    #[test]
    fn pairs_go_out_on_the_graphics_family_if_it_has_a_queue_to_spare_else_on_the_async_one() {
        let of = |counts: &[u32]| -> Vec<vk::QueueFamilyProperties> {
            counts.iter().map(|&queue_count| vk::QueueFamilyProperties { queue_count, ..Default::default() }).collect()
        };
        assert_eq!(present_family(&of(&[16, 2, 8]), 0, 2), Some(0));
        assert_eq!(present_family(&of(&[1, 4]), 0, 1), Some(1));
        assert_eq!(present_family(&of(&[1, 1]), 0, 1), None);
        assert_eq!(present_family(&of(&[1]), 0, -1), None);
    }

    #[test]
    fn the_queues_line_says_the_families_or_one_queue() {
        let mut s = String::new();
        write_queues_line(true, 0, -1, -1, &mut s);
        assert_eq!(s, "VkBackend: [queues] alloy.onequeue=1 -- every submit rides the graphics queue, no async or transfer queue");
        s.clear();
        write_queues_line(false, 0, 2, -1, &mut s);
        assert_eq!(
            s,
            "VkBackend: [queues] graphics family 0, async family 2, transfer family -1 (-1 = none, its work rides the graphics queue)"
        );
    }

    #[test]
    fn async_and_transfer_take_dedicated_families() {
        let q = |f: vk::QueueFlags, g: u32| vk::QueueFamilyProperties {
            queue_flags: f,
            queue_count: 1,
            min_image_transfer_granularity: vk::Extent3D { width: g, height: g, depth: g },
            ..Default::default()
        };
        let fams = [
            q(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER, 1),
            q(vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER, 1),
            q(vk::QueueFlags::TRANSFER, 1),
        ];
        assert_eq!(queue_picks(&fams), (1, 2));
        assert_eq!(queue_picks(&fams[..1]), (-1, -1));
        assert_eq!(queue_picks(&[]), (-1, -1));
    }

    #[test]
    fn the_cap_line_says_whether_it_applies() {
        let mut s = String::new();
        let not = HeapLimitResult { card_bytes: 8 << 30, applied: 0, _pad: [0; 7] };
        assert!(!write_cap_line(16384, &not, &mut s));
        assert_eq!(
            s,
            "VkBackend: [vram] cap none -- alloy.vramcap 16384MiB is not below the card's 8192MiB device-local, so nothing is capped"
        );
        s.clear();
        let yes = HeapLimitResult { card_bytes: 8 << 30, applied: 1, _pad: [0; 7] };
        assert!(write_cap_line(2048, &yes, &mut s));
        assert_eq!(
            s,
            "VkBackend: [vram] cap 2048MiB -- alloy.vramcap holds the device-local heaps to 2048MiB of the card's 8192MiB"
        );
    }

    #[test]
    fn the_active_path_tells_unavailable_from_off() {
        let f = DeviceFeatures { has_async: 1, fp16: 1, device_fault: 1, dynamic_blend_capable: 1, ..Default::default() };
        let asked = OpenParams { dyn_blend: 1, gpl: 1, ..Default::default() };
        let mut s = String::new();
        write_active_path_of(&f, &asked, &mut s);
        assert_eq!(s, "dynblend=on, gpl=unavail, device_fault=on, queues=2, fp16=on");
        s.clear();
        let one = OpenParams { one_queue: 1, ..Default::default() };
        write_active_path_of(&f, &one, &mut s);
        assert_eq!(s, "dynblend=on, gpl=off, device_fault=on, queues=1, fp16=on");
    }

    #[test]
    fn the_live_line_reads_as_csharp_wrote_it() {
        let caps = DeviceCaps { max_aniso: 1.0, ..Default::default() };
        let f = LiveFacts {
            caps,
            bindless_cap: 4096,
            labels: false,
            async_family: None,
            transfer_family: Some(2),
            dyn_blend: false,
            dyn_blend_asked: false,
            libraries: true,
            gpl_asked: true,
            device_fault: false,
            lazy_memory: false,
            scalar_blocks: true,
            latency: "unavailable",
        };
        let mut s = String::new();
        write_live(&f, &mut s);
        let mut want = String::from("VkBackend: LIVE -- ");
        probe::write_caps(&caps, &mut want);
        want.push_str(
            ", 4096 bindless textures, debug labels off, async compute on the graphics queue (no compute-only family), \
             first fills on transfer queue family 2, blend is baked into each pipeline (alloy.dynblend=0); \
             first-use pipelines are linked from libraries; device-fault off; no lazily allocated memory type, so a \
             transient target takes ordinary device memory; the engine block in scalar layout; low-latency unavailable; \
             Vulkan presents the frame itself",
        );
        assert_eq!(s, want);
    }

    #[test]
    fn b32_maps_both_ways() {
        assert_eq!((b32(true), b32(false)), (vk::TRUE, vk::FALSE));
    }
}
