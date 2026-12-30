//! Probing the physical devices and refusing an unfit one.
//!
//! The probe result is process-wide: the shim reads it to name the GPU after a probe, even
//! when the device later failed to open. Every helper that decides (the gate, the feature floor, the rank, the
//! extension match, the caps) is a pure function over Vulkan's own structs, so the tests run them without a driver.

use alloc::string::String;
use alloc::vec::Vec;
use arrayvec::{ArrayString, ArrayVec};
use ash::vk;
use core::ffi::{c_char, CStr};
use core::fmt::{self, Write};
use cx_host::platform::sync::SpinMutex;

use crate::device::fault;
use crate::error::{floor_char_boundary, LineBuf, Outcome, Refusal, TextOut};
use crate::pipeline::layout::STORAGE_SLOTS;
use crate::resources::images::bindless_seats;
use crate::toolchain::{loader, Toolchain};
use crate::types::{DeviceCaps, OpenParams};

/// The Vulkan version the instance asks for and every device must report.
pub const API_FLOOR: u32 = vk::API_VERSION_1_3;

/// The device extension a device must offer to be picked at all.
pub(crate) const SWAPCHAIN_EXT: &CStr = c"VK_KHR_swapchain";
/// The instance extensions a window surface takes.
const SURFACE_EXT: &CStr = c"VK_KHR_surface";
#[cfg(windows)]
const WINDOW_EXT: &CStr = c"VK_KHR_win32_surface";
#[cfg(not(windows))]
const WINDOW_EXT: &CStr = c"VK_KHR_xlib_surface";
/// What `VK_EXT_full_screen_exclusive` needs of the instance.
const SURFACE_CAPS2_EXT: &CStr = c"VK_KHR_get_surface_capabilities2";
/// Pass labels and object names for capture tools: offered by the loader or a capture layer.
const DEBUG_UTILS_EXT: &CStr = c"VK_EXT_debug_utils";

#[cfg(windows)]
const NO_WINDOW_EXT: &str = "the Vulkan loader lacks VK_KHR_surface/VK_KHR_win32_surface";
#[cfg(not(windows))]
const NO_WINDOW_EXT: &str = "the Vulkan loader lacks VK_KHR_surface/VK_KHR_xlib_surface";

/// What the last probe saw of the picked physical device.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub vendor_id: u32,
    pub device_id: u32,
    /// `VkPhysicalDeviceProperties.deviceName`.
    pub name: ArrayString<256>,
    /// "driver name, driver info, version".
    pub driver: ArrayString<256>,
    /// [`rank`] of its type: 3 discrete, 2 integrated, 1 virtual, 0 anything else.
    pub kind: u8,
    /// Its own memory: the device-local heaps together.
    pub local_bytes: u64,
}

/// What the last probe or open chose, for the queries an engine with no device still asks.
struct ProbeState {
    last: Option<Probe>,
}

static PROBE: SpinMutex<ProbeState> = SpinMutex::new(ProbeState { last: None });

/// Records the probe of the device [`pick`] chose (a probe that picked nothing leaves the last record as it
/// was).
pub(crate) fn record(p: Probe) {
    PROBE.lock().last = Some(p);
}

/// The last probe, if any device was picked. Any thread.
pub fn probed() -> Option<Probe> {
    PROBE.lock().last
}

/// The vendor's name for `vendor_id`, or "" for an unknown or absent one.
pub fn vendor_name(vendor_id: u32) -> &'static str {
    match vendor_id {
        0x10DE => "NVIDIA Corporation",
        0x1002 => "AMD",
        0x8086 => "Intel",
        _ => "",
    }
}

/// Writes the vendor of `vendor_id`: the known name, "Vulkan vendor 0x...." (four lowercase hex digits
/// at least) for any other non-zero id, nothing for 0.
pub fn write_vendor(vendor_id: u32, out: &mut dyn Write) {
    let name = vendor_name(vendor_id);
    if !name.is_empty() {
        let _ = out.write_str(name);
    } else if vendor_id != 0 {
        let _ = write!(out, "Vulkan vendor 0x{vendor_id:04x}");
    }
}

/// Properties of the opened device the other slices read: limits, memory, timestamps, extensions, and what
/// `open` decided about it.
pub struct DeviceProps {
    pub(crate) probe: Probe,
    pub(crate) limits: vk::PhysicalDeviceLimits,
    pub(crate) memory: vk::PhysicalDeviceMemoryProperties,
    /// Every extension the physical device offers (for [`offers`]).
    pub(crate) extensions: Vec<vk::ExtensionProperties>,
    /// The graphics+compute (and present) queue family.
    pub(crate) family: u32,
    /// Every queue family, for the async and transfer picks.
    pub(crate) queue_families: Vec<vk::QueueFamilyProperties>,
    /// The device's core features: what is enabled only where offered reads from here.
    pub(crate) has: vk::PhysicalDeviceFeatures,
    /// Vulkan 1.2 `shaderOutputViewportIndex`: makes `VK_EXT_shader_viewport_index_layer` legal to enable.
    pub(crate) viewport_index: bool,
    /// Vulkan 1.2 `scalarBlockLayout`, enabled when offered.
    pub(crate) scalar_block_layout: bool,
    /// Vulkan 1.3 `shaderIntegerDotProduct`, enabled where it is worth using ([`packed_dot`]).
    pub(crate) packed_dot: bool,
    /// The largest growing buffer ([`growing_most`]).
    pub(crate) growing_most: u64,
    /// A memory type is lazily allocated; set by `open`.
    pub(crate) lazy_memory: bool,
    /// Why mesh shaders are off, `None` when on; set by `open`.
    pub(crate) mesh_refusal: Option<&'static str>,
    /// The parameters the device was opened with (the LIVE and active-path lines name what was asked).
    pub(crate) asked: OpenParams,
}

/// The instance [`open_instance`] made, and which of the optional extensions it enabled.
pub(crate) struct Instance {
    pub(crate) entry: ash::Entry,
    pub(crate) instance: ash::Instance,
    pub(crate) debug_utils: bool,
    /// `VK_KHR_get_surface_capabilities2`: only where `share_screen` asked for it.
    pub(crate) surface_caps2: bool,
}

/// Creates the Vulkan 1.3 instance with the window surface extensions and, when offered, debug utils;
/// `share_screen` adds what the device extension it turns on needs.
/// No layer is enabled. On `Err` nothing is left and `why` names the reason.
/// Requires [`Toolchain::init`]. Game thread.
pub(crate) fn open_instance(share_screen: bool, why: &mut LineBuf) -> Outcome<Instance> {
    let tc = match Toolchain::get() {
        Some(tc) if tc.shaderc.is_some() && tc.vma.is_some() => tc,
        _ => return refuse(why, Refusal::Unsupported, "the staged shaderc or VMA library did not load from the install folder"),
    };
    // The toolchain keeps only whether the loader opened, so a loader that is present but would not initialize
    // reads as absent.
    let Some(vulkan) = tc.vulkan.as_ref() else {
        return refuse(why, Refusal::Unsupported, "this machine has no Vulkan loader");
    };
    if loader::instance_version(vulkan) < API_FLOOR {
        return refuse(why, Refusal::Unsupported, "the Vulkan loader is older than 1.3");
    }
    let entry = vulkan.entry.clone();
    // SAFETY: a global command with no precondition, through the live loader's entry.
    let offered = unsafe { entry.enumerate_instance_extension_properties(None) }.unwrap_or_default();
    if !ext_listed(&offered, SURFACE_EXT.to_bytes()) || !ext_listed(&offered, WINDOW_EXT.to_bytes()) {
        return refuse(why, Refusal::Unsupported, NO_WINDOW_EXT);
    }
    let debug_utils = ext_listed(&offered, DEBUG_UTILS_EXT.to_bytes());
    let surface_caps2 = share_screen && ext_listed(&offered, SURFACE_CAPS2_EXT.to_bytes());
    let mut names: ArrayVec<*const c_char, 4> = ArrayVec::new();
    names.push(SURFACE_EXT.as_ptr());
    names.push(WINDOW_EXT.as_ptr());
    if debug_utils {
        names.push(DEBUG_UTILS_EXT.as_ptr());
    }
    if surface_caps2 {
        names.push(SURFACE_CAPS2_EXT.as_ptr());
    }
    let app = vk::ApplicationInfo::default().api_version(API_FLOOR);
    let ci = vk::InstanceCreateInfo::default().application_info(&app).enabled_extension_names(&names);
    // SAFETY: `ci`, `app` and the 'static extension names live across the call; the loader is live.
    match unsafe { entry.create_instance(&ci, None) } {
        Ok(instance) => Ok(Instance { entry, instance, debug_utils, surface_caps2 }),
        Err(_) => refuse(
            why,
            Refusal::Driver,
            "vkCreateInstance refused a Vulkan 1.3 instance with the window surface extensions",
        ),
    }
}

/// Probes without keeping anything: makes the instance, picks the device and records its
/// [`Probe`], then destroys the instance. `Ok` when a device can run the backend; on `Err` `why` names the
/// reason. The caller logs the PASSED/REFUSED line. Game thread.
pub fn probe(why: &mut LineBuf) -> Outcome<()> {
    let inst = open_instance(false, why)?;
    let picked = pick(&inst.instance, why).map(|_| ());
    // SAFETY: the instance was made above and nothing made on it is left (`pick` only queries).
    unsafe { inst.instance.destroy_instance(None) };
    picked
}

/// Writes `text` to `why` and refuses with `kind`.
fn refuse<T>(why: &mut LineBuf, kind: Refusal, text: &str) -> Outcome<T> {
    let _ = why.write_str(text);
    Err(kind)
}

/// Why a device cannot run the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unfit {
    /// Said as is ("is below Vulkan 1.3").
    Plain(&'static str),
    /// A missing feature: said as "lacks {it}".
    Lacks(&'static str),
    /// Too few storage buffers a stage for set 0's [`STORAGE_SLOTS`].
    Storage(u32),
    /// Too few update-after-bind descriptors left past set 0 for the bindless array.
    Bindless(u32),
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unfit::Plain(s) => f.write_str(s),
            Unfit::Lacks(s) => write!(f, "lacks {s}"),
            Unfit::Storage(n) => write!(f, "seats {n} storage buffers a stage, and Alloy's bind set holds {STORAGE_SLOTS}"),
            Unfit::Bindless(n) => write!(f, "leaves {n} update-after-bind descriptors for bindless textures"),
        }
    }
}

/// What [`suits`] read of a device that can run the backend.
struct Suited {
    family: u32,
    props: vk::PhysicalDeviceProperties,
    driver: ArrayString<256>,
    has: vk::PhysicalDeviceFeatures,
    viewport_index: bool,
    scalar_block_layout: bool,
    packed_dot: bool,
    growing_most: u64,
    extensions: Vec<vk::ExtensionProperties>,
    queue_families: Vec<vk::QueueFamilyProperties>,
}

/// Picks the device the backend runs on: of the devices that pass [`suits`], the first of the
/// best [`rank`] (discrete before integrated before virtual before anything else). Records its [`Probe`]. On
/// refusal `why` names the first unfit device and why, or that the loader lists none. The device line is the shim's
/// to log. Game thread.
pub(crate) fn pick(instance: &ash::Instance, why: &mut LineBuf) -> Outcome<(vk::PhysicalDevice, DeviceProps)> {
    // SAFETY: a query on the live instance.
    let list = unsafe { instance.enumerate_physical_devices() }.unwrap_or_default();
    if list.is_empty() {
        return refuse(why, Refusal::Unsupported, "the Vulkan loader lists no device");
    }
    let mut first_unfit = LineBuf::new();
    let mut best: Option<(i32, vk::PhysicalDevice, Suited)> = None;
    for &phys in &list {
        match suits(instance, phys) {
            Err((props, no)) => {
                if first_unfit.as_str().is_empty() {
                    let _ = write!(first_unfit, "'{}' {no}", fault::c_text(&props.device_name));
                }
            }
            Ok(s) => {
                let r = rank(s.props.device_type);
                if best.as_ref().is_some_and(|(b, _, _)| r <= *b) {
                    continue;
                }
                best = Some((r, phys, s));
            }
        }
    }
    let Some((_, phys, s)) = best else {
        let text = if first_unfit.as_str().is_empty() { "the Vulkan loader lists no usable device" } else { first_unfit.as_str() };
        return refuse(why, Refusal::Unsupported, text);
    };
    // SAFETY: a query on the live instance for a device it enumerated.
    let memory = unsafe { instance.get_physical_device_memory_properties(phys) };
    let probe = Probe {
        vendor_id: s.props.vendor_id,
        device_id: s.props.device_id,
        name: bounded(fault::c_text(&s.props.device_name)),
        driver: s.driver,
        kind: rank(s.props.device_type) as u8,
        local_bytes: local_bytes(&memory),
    };
    record(probe);
    let props = DeviceProps {
        probe,
        limits: s.props.limits,
        memory,
        extensions: s.extensions,
        family: s.family,
        queue_families: s.queue_families,
        has: s.has,
        viewport_index: s.viewport_index,
        scalar_block_layout: s.scalar_block_layout,
        packed_dot: s.packed_dot,
        growing_most: s.growing_most,
        lazy_memory: false,
        mesh_refusal: None,
        asked: OpenParams::default(),
    };
    Ok((phys, props))
}

/// Why `phys` cannot run the backend (with its properties, to name it), or what was read of it. The
/// features are asked once here, `shaderOutputViewportIndex` and `scalarBlockLayout` among them.
fn suits(instance: &ash::Instance, phys: vk::PhysicalDevice) -> Result<Suited, (vk::PhysicalDeviceProperties, Unfit)> {
    let mut drv = vk::PhysicalDeviceDriverProperties::default();
    let mut p12 = vk::PhysicalDeviceVulkan12Properties::default();
    let mut p13 = vk::PhysicalDeviceVulkan13Properties::default();
    let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut drv).push_next(&mut p12).push_next(&mut p13);
    // SAFETY: a query on the live instance; `drv`, `p12` and `p13`, chained into `p2`, live across the call.
    unsafe { instance.get_physical_device_properties2(phys, &mut p2) };
    let props = p2.properties;
    // SAFETY: a query on the live instance.
    let extensions = unsafe { instance.enumerate_device_extension_properties(phys) }.unwrap_or_default();
    if let Some(no) = gate(props.api_version, ext_listed(&extensions, SWAPCHAIN_EXT.to_bytes())) {
        return Err((props, Unfit::Plain(no)));
    }
    let mut f11 = vk::PhysicalDeviceVulkan11Features::default();
    let mut f12 = vk::PhysicalDeviceVulkan12Features::default();
    let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
    let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut f11).push_next(&mut f12).push_next(&mut f13);
    // SAFETY: a query on the live instance; the three chained structs live across the call.
    unsafe { instance.get_physical_device_features2(phys, &mut f2) };
    let has = f2.features;
    // Every compute stage CX compiles states its workgroup through maintenance4's LocalSizeId.
    if !on(f13.dynamic_rendering) || !on(f13.synchronization2) || !on(f13.maintenance4) {
        return Err((props, Unfit::Plain("lacks dynamic rendering, synchronization2 or maintenance4")));
    }
    if let Some(lack) = lacks(&has, &f11, &f12) {
        return Err((props, Unfit::Lacks(lack)));
    }
    if let Some(short) = short_of(&props.limits, &p12) {
        return Err((props, short));
    }
    // SAFETY: a query on the live instance.
    let queue_families = unsafe { instance.get_physical_device_queue_family_properties(phys) };
    let Some(family) = first_graphics_compute(&queue_families) else {
        return Err((props, Unfit::Plain("has no graphics+compute queue")));
    };
    let growing_most = growing_most(&has, queue_families[family as usize].queue_flags, &props.limits, p13.max_buffer_size);
    let mut summary = LineBuf::new();
    fault::driver_summary(&props, &drv, &mut summary);
    Ok(Suited {
        family,
        props,
        driver: bounded(summary.as_str()),
        has,
        viewport_index: on(f12.shader_output_viewport_index),
        scalar_block_layout: on(f12.scalar_block_layout),
        packed_dot: packed_dot(&f13, &p13),
        growing_most,
        extensions,
        queue_families,
    })
}

/// The largest buffer that can be given memory a piece at a time (`resources::growing`): 0 where the device has no
/// sparse residency for buffers, or its graphics queue does not bind it.
fn growing_most(has: &vk::PhysicalDeviceFeatures, graphics: vk::QueueFlags, limits: &vk::PhysicalDeviceLimits, largest: u64) -> u64 {
    if on(has.sparse_binding) && on(has.sparse_residency_buffer) && graphics.contains(vk::QueueFlags::SPARSE_BINDING) {
        limits.sparse_address_space_size.min(largest)
    } else {
        0
    }
}

/// A Vulkan boolean as a Rust one.
pub(crate) fn on(b: vk::Bool32) -> bool {
    b != vk::FALSE
}

/// `s` cut to 256 bytes at a char boundary.
fn bounded(s: &str) -> ArrayString<256> {
    let mut a = ArrayString::new();
    a.push_str(&s[..floor_char_boundary(s, 256)]);
    a
}

/// The size of the device-local heaps together.
fn local_bytes(m: &vk::PhysicalDeviceMemoryProperties) -> u64 {
    let heaps = &m.memory_heaps[..(m.memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS)];
    heaps.iter().filter(|h| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)).map(|h| h.size).sum()
}

/// A device kind's preference: discrete 3, integrated 2, virtual 1, anything else 0.
pub(crate) fn rank(t: vk::PhysicalDeviceType) -> i32 {
    match t {
        vk::PhysicalDeviceType::DISCRETE_GPU => 3,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
        _ => 0,
    }
}

/// Why a device reporting `api` cannot run the backend before its features are asked.
pub(crate) fn gate(api: u32, has_swapchain: bool) -> Option<&'static str> {
    if api < API_FLOOR {
        Some("is below Vulkan 1.3")
    } else if !has_swapchain {
        Some("lacks VK_KHR_swapchain")
    } else {
        None
    }
}

/// The first feature the batch pass needs that the device does not have, in the order the refusal names them: draw
/// parameters, indirect counts, timelines, a vertex stage's `gl_Layer`, descriptor indexing for bindless textures,
/// multi-draw, the caster bake's `firstInstance`, BC textures, cube arrays, independent blend, robust buffer access
/// and `gl_PrimitiveID`.
pub(crate) fn lacks(
    f: &vk::PhysicalDeviceFeatures,
    f11: &vk::PhysicalDeviceVulkan11Features<'_>,
    f12: &vk::PhysicalDeviceVulkan12Features<'_>,
) -> Option<&'static str> {
    if !on(f11.shader_draw_parameters) {
        return Some("shaderDrawParameters");
    }
    if !on(f12.draw_indirect_count) {
        return Some("drawIndirectCount");
    }
    if !on(f12.timeline_semaphore) {
        return Some("timelineSemaphore");
    }
    if !on(f12.shader_output_layer) {
        return Some("shaderOutputLayer (the caster bake's layered pass)");
    }
    if !on(f12.runtime_descriptor_array)
        || !on(f12.descriptor_binding_partially_bound)
        || !on(f12.descriptor_binding_variable_descriptor_count)
        || !on(f12.shader_sampled_image_array_non_uniform_indexing)
        || !on(f12.descriptor_binding_sampled_image_update_after_bind)
    {
        return Some("the descriptor indexing bindless textures need");
    }
    let core: [(vk::Bool32, &'static str); 7] = [
        (f.multi_draw_indirect, "multiDrawIndirect"),
        (f.draw_indirect_first_instance, "drawIndirectFirstInstance (the caster bake's ownership slot)"),
        (f.texture_compression_bc, "BC texture compression"),
        (f.image_cube_array, "cube-array images"),
        (f.independent_blend, "independent blend"),
        (f.robust_buffer_access, "robust buffer access"),
        (f.geometry_shader, "geometryShader (a lit fragment's gl_PrimitiveID)"),
    ];
    core.iter().find(|(b, _)| !on(*b)).map(|(_, s)| *s)
}

/// The first descriptor limit too small for the sets every pipeline is laid out with. Asked in the probe because a
/// refusal after it is too late: the engine's GL is stubbed out by then, and the window would stay blank.
pub(crate) fn short_of(l: &vk::PhysicalDeviceLimits, p12: &vk::PhysicalDeviceVulkan12Properties<'_>) -> Option<Unfit> {
    if l.max_per_stage_descriptor_storage_buffers < STORAGE_SLOTS {
        return Some(Unfit::Storage(l.max_per_stage_descriptor_storage_buffers));
    }
    bindless_seats(p12).err().map(Unfit::Bindless)
}

/// The first family whose flags hold both graphics and compute.
pub(crate) fn first_graphics_compute(families: &[vk::QueueFamilyProperties]) -> Option<u32> {
    let want = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;
    families.iter().position(|q| q.queue_flags.contains(want)).map(|k| k as u32)
}

/// Is `name` (trailing NULs ignored) exactly one of `list`'s extension names?
pub(crate) fn ext_listed(list: &[vk::ExtensionProperties], name: &[u8]) -> bool {
    let mut n = name.len();
    while n > 0 && name[n - 1] == 0 {
        n -= 1;
    }
    let name = &name[..n];
    list.iter().any(|e| fault::c_text(&e.extension_name).as_bytes() == name)
}

/// Does the physical device offer extension `name` (a trailing NUL is ignored)? Any thread.
pub fn offers(props: &DeviceProps, name: &[u8]) -> bool {
    ext_listed(&props.extensions, name)
}

/// A device limit as an `i32`: `UINT32_MAX`, which some drivers report for "unbounded", reads as
/// `i32::MAX`.
pub(crate) fn limit(v: u64) -> i32 {
    v.min(i32::MAX as u64) as i32
}

/// The largest sample count in `counts`, at most 8; 1 when none is set.
pub(crate) fn max_count(counts: vk::SampleCountFlags) -> i32 {
    let c = counts.as_raw() & 15;
    if c == 0 { 1 } else { 1 << (31 - c.leading_zeros()) }
}

/// The limits a pass plans against; `aniso` is whether `samplerAnisotropy` is enabled.
pub(crate) fn caps_of(l: &vk::PhysicalDeviceLimits, aniso: bool) -> DeviceCaps {
    DeviceCaps {
        max_texture_size: limit(l.max_image_dimension2_d.into()),
        max_array_layers: limit(l.max_image_array_layers.into()),
        max_color_attachments: limit(l.max_color_attachments.into()),
        max_samples: max_count(l.framebuffer_color_sample_counts & l.framebuffer_depth_sample_counts),
        max_fragment_texture_units: limit(l.max_per_stage_descriptor_sampled_images.into()),
        max_combined_texture_units: limit(l.max_descriptor_set_sampled_images.into()),
        max_storage_bindings: limit(l.max_per_stage_descriptor_storage_buffers.into()),
        max_vertex_storage_blocks: limit(l.max_per_stage_descriptor_storage_buffers.into()),
        max_compute_invocations: limit(l.max_compute_work_group_invocations.into()),
        uniform_align: limit(l.min_uniform_buffer_offset_alignment),
        storage_align: limit(l.min_storage_buffer_offset_alignment),
        max_aniso: if aniso { l.max_sampler_anisotropy } else { 1.0 },
        sub_pixel_bits: limit(l.sub_pixel_precision_bits.min(l.viewport_sub_pixel_bits).into()),
    }
}

/// Writes `caps` in the record form the LIVE line carries (`DeviceCaps { Name = value, ... }`).
pub(crate) fn write_caps(c: &DeviceCaps, out: &mut dyn Write) {
    let _ = write!(
        out,
        "DeviceCaps {{ MaxTextureSize = {}, MaxArrayLayers = {}, MaxColorAttachments = {}, MaxSamples = {}, \
         MaxFragmentTextureUnits = {}, MaxCombinedTextureUnits = {}, MaxStorageBindings = {}, \
         MaxVertexStorageBlocks = {}, MaxComputeInvocations = {}, UniformAlign = {}, StorageAlign = {}, MaxAniso = {}, \
         SubPixelBits = {} }}",
        c.max_texture_size,
        c.max_array_layers,
        c.max_color_attachments,
        c.max_samples,
        c.max_fragment_texture_units,
        c.max_combined_texture_units,
        c.max_storage_bindings,
        c.max_vertex_storage_blocks,
        c.max_compute_invocations,
        c.uniform_align,
        c.storage_align,
        c.max_aniso,
        c.sub_pixel_bits
    );
}

/// Does the motion search take the dot product of four unsigned bytes packed in a word? Where that is one instruction, not a
/// loop of the driver's; and where a wave can have fewer than 32 lanes, as AMD's own search joins a group's waves only when
/// they have 32 or 64 and finds nothing but chance otherwise.
pub(crate) fn packed_dot(f13: &vk::PhysicalDeviceVulkan13Features<'_>, p13: &vk::PhysicalDeviceVulkan13Properties<'_>) -> bool {
    on(f13.shader_integer_dot_product)
        && (on(p13.integer_dot_product4x8_bit_packed_unsigned_accelerated) || p13.min_subgroup_size < 32)
}

/// Subgroup ballot and arithmetic in compute.
pub(crate) fn wave_ops(ops: vk::SubgroupFeatureFlags, stages: vk::ShaderStageFlags) -> bool {
    ops.contains(vk::SubgroupFeatureFlags::BALLOT | vk::SubgroupFeatureFlags::ARITHMETIC)
        && stages.contains(vk::ShaderStageFlags::COMPUTE)
}

/// Why mesh shaders are off: not asked for, not offered, or offered without both stages; `None`
/// when on.
pub(crate) fn mesh_why(asked: bool, offered: bool, on: bool) -> Option<&'static str> {
    if !asked {
        Some("opened without VK_EXT_mesh_shader")
    } else if !offered {
        Some("the device lacks VK_EXT_mesh_shader")
    } else if on {
        None
    } else {
        Some("VK_EXT_mesh_shader offers no task and mesh stages")
    }
}

/// Why mesh shaders are off on this device; empty when they are on.
pub struct ProbeNotes {
    pub(crate) mesh_refusal: String,
}

impl ProbeNotes {
    /// No notes.
    pub const fn new() -> Self {
        Self { mesh_refusal: String::new() }
    }
}

impl Default for ProbeNotes {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes why mesh shaders are off; returns false, writing nothing, when they are on.
pub(crate) fn mesh_refusal(notes: &ProbeNotes, out: &mut TextOut<'_>) -> bool {
    if notes.mesh_refusal.is_empty() {
        return false;
    }
    let _ = out.write_str(&notes.mesh_refusal);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_grows_only_where_the_graphics_queue_binds_sparse_memory() {
        let yes = vk::PhysicalDeviceFeatures { sparse_binding: vk::TRUE, sparse_residency_buffer: vk::TRUE, ..Default::default() };
        let aliased_only = vk::PhysicalDeviceFeatures { sparse_residency_buffer: vk::FALSE, ..yes };
        let limits = vk::PhysicalDeviceLimits { sparse_address_space_size: 1 << 40, ..Default::default() };
        let (all, plain) = (vk::QueueFlags::GRAPHICS | vk::QueueFlags::SPARSE_BINDING, vk::QueueFlags::GRAPHICS);
        assert_eq!(growing_most(&yes, all, &limits, 1 << 32), 1 << 32);
        assert_eq!(growing_most(&yes, all, &limits, u64::MAX), 1 << 40);
        assert_eq!(growing_most(&yes, plain, &limits, 1 << 32), 0);
        assert_eq!(growing_most(&aliased_only, all, &limits, 1 << 32), 0);
    }
    use alloc::string::ToString;

    fn ext(name: &str) -> vk::ExtensionProperties {
        let mut e = vk::ExtensionProperties::default();
        for (d, s) in e.extension_name.iter_mut().zip(name.bytes()) {
            *d = s as c_char;
        }
        e
    }

    fn full_core() -> vk::PhysicalDeviceFeatures {
        vk::PhysicalDeviceFeatures {
            multi_draw_indirect: vk::TRUE,
            draw_indirect_first_instance: vk::TRUE,
            texture_compression_bc: vk::TRUE,
            image_cube_array: vk::TRUE,
            independent_blend: vk::TRUE,
            robust_buffer_access: vk::TRUE,
            geometry_shader: vk::TRUE,
            ..Default::default()
        }
    }

    fn full_12() -> vk::PhysicalDeviceVulkan12Features<'static> {
        vk::PhysicalDeviceVulkan12Features {
            draw_indirect_count: vk::TRUE,
            timeline_semaphore: vk::TRUE,
            shader_output_layer: vk::TRUE,
            runtime_descriptor_array: vk::TRUE,
            descriptor_binding_partially_bound: vk::TRUE,
            descriptor_binding_variable_descriptor_count: vk::TRUE,
            shader_sampled_image_array_non_uniform_indexing: vk::TRUE,
            descriptor_binding_sampled_image_update_after_bind: vk::TRUE,
            ..Default::default()
        }
    }

    #[test]
    fn vendors_name_as_csharp_did() {
        assert_eq!(vendor_name(0x10DE), "NVIDIA Corporation");
        assert_eq!(vendor_name(0x1002), "AMD");
        assert_eq!(vendor_name(0x8086), "Intel");
        assert_eq!(vendor_name(0x5143), "");
        let mut s = String::new();
        write_vendor(0x5143, &mut s);
        assert_eq!(s, "Vulkan vendor 0x5143");
        s.clear();
        write_vendor(0x13b5, &mut s);
        assert_eq!(s, "Vulkan vendor 0x13b5");
        s.clear();
        write_vendor(0, &mut s);
        assert_eq!(s, "");
        write_vendor(0x1002, &mut s);
        assert_eq!(s, "AMD");
    }

    #[test]
    fn discrete_outranks_integrated_outranks_virtual_outranks_the_rest() {
        let order = [
            vk::PhysicalDeviceType::DISCRETE_GPU,
            vk::PhysicalDeviceType::INTEGRATED_GPU,
            vk::PhysicalDeviceType::VIRTUAL_GPU,
            vk::PhysicalDeviceType::CPU,
        ];
        let ranks: Vec<i32> = order.iter().map(|&t| rank(t)).collect();
        assert_eq!(ranks, [3, 2, 1, 0]);
        assert_eq!(rank(vk::PhysicalDeviceType::OTHER), 0);
    }

    #[test]
    fn the_gate_wants_1_3_then_swapchain() {
        assert_eq!(gate(vk::API_VERSION_1_2, true), Some("is below Vulkan 1.3"));
        assert_eq!(gate(vk::API_VERSION_1_2, false), Some("is below Vulkan 1.3"));
        assert_eq!(gate(vk::API_VERSION_1_3, false), Some("lacks VK_KHR_swapchain"));
        assert_eq!(gate(vk::make_api_version(0, 1, 3, 280), true), None);
        assert_eq!(gate(vk::make_api_version(0, 1, 4, 0), true), None);
    }

    #[test]
    fn lacks_names_the_first_missing_feature_in_csharp_order() {
        let f11 = vk::PhysicalDeviceVulkan11Features { shader_draw_parameters: vk::TRUE, ..Default::default() };
        let (core, f12) = (full_core(), full_12());
        assert_eq!(lacks(&core, &f11, &f12), None);
        assert_eq!(lacks(&core, &vk::PhysicalDeviceVulkan11Features::default(), &f12), Some("shaderDrawParameters"));
        let mut g = f12;
        g.timeline_semaphore = vk::FALSE;
        g.draw_indirect_count = vk::FALSE;
        assert_eq!(lacks(&core, &f11, &g), Some("drawIndirectCount"));
        g.draw_indirect_count = vk::TRUE;
        assert_eq!(lacks(&core, &f11, &g), Some("timelineSemaphore"));
        let mut g = f12;
        g.descriptor_binding_sampled_image_update_after_bind = vk::FALSE;
        assert_eq!(lacks(&core, &f11, &g), Some("the descriptor indexing bindless textures need"));
        let mut c = core;
        c.robust_buffer_access = vk::FALSE;
        c.geometry_shader = vk::FALSE;
        assert_eq!(lacks(&c, &f11, &f12), Some("robust buffer access"));
        c.robust_buffer_access = vk::TRUE;
        assert_eq!(lacks(&c, &f11, &f12), Some("geometryShader (a lit fragment's gl_PrimitiveID)"));
        assert_eq!(Unfit::Lacks("cube-array images").to_string(), "lacks cube-array images");
        assert_eq!(Unfit::Plain("is below Vulkan 1.3").to_string(), "is below Vulkan 1.3");
    }

    #[test]
    fn a_device_short_of_descriptors_is_refused_by_the_probe() {
        let l = vk::PhysicalDeviceLimits { max_per_stage_descriptor_storage_buffers: 16, ..Default::default() };
        let roomy = vk::PhysicalDeviceVulkan12Properties {
            max_descriptor_set_update_after_bind_sampled_images: 500_000,
            max_descriptor_set_update_after_bind_samplers: 500_000,
            max_per_stage_descriptor_update_after_bind_sampled_images: 500_000,
            max_per_stage_descriptor_update_after_bind_samplers: 500_000,
            max_per_stage_update_after_bind_resources: 500_000,
            ..Default::default()
        };
        assert_eq!(short_of(&l, &roomy), None, "exactly the set's sixteen is enough");
        // 4 is what Vulkan itself guarantees
        let four = vk::PhysicalDeviceLimits { max_per_stage_descriptor_storage_buffers: 4, ..l };
        assert_eq!(short_of(&four, &roomy), Some(Unfit::Storage(4)));
        assert_eq!(Unfit::Storage(4).to_string(), "seats 4 storage buffers a stage, and Alloy's bind set holds 16");
        // set 0's 48 sampled slots leave one, below the two the array needs
        let mut tight = roomy;
        tight.max_per_stage_descriptor_update_after_bind_samplers = 49;
        assert_eq!(short_of(&l, &tight), Some(Unfit::Bindless(1)));
        tight.max_per_stage_descriptor_update_after_bind_samplers = 50;
        assert_eq!(short_of(&l, &tight), None);
        assert_eq!(Unfit::Bindless(1).to_string(), "leaves 1 update-after-bind descriptors for bindless textures");
    }

    #[test]
    fn the_queue_family_must_hold_graphics_and_compute() {
        let q = |f: vk::QueueFlags| vk::QueueFamilyProperties { queue_flags: f, queue_count: 1, ..Default::default() };
        let fams = [
            q(vk::QueueFlags::GRAPHICS),
            q(vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER),
            q(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER),
        ];
        assert_eq!(first_graphics_compute(&fams), Some(2));
        assert_eq!(first_graphics_compute(&fams[..2]), None);
    }

    #[test]
    fn an_extension_matches_only_its_whole_name() {
        let list = [ext("VK_KHR_swapchain"), ext("VK_EXT_memory_budget")];
        assert!(ext_listed(&list, b"VK_KHR_swapchain"));
        assert!(ext_listed(&list, b"VK_KHR_swapchain\0"));
        assert!(ext_listed(&list, b"VK_EXT_memory_budget\0\0"));
        assert!(!ext_listed(&list, b"VK_KHR_swap"));
        assert!(!ext_listed(&list, b"VK_KHR_swapchain_mutable_format"));
        assert!(!ext_listed(&list, b""));
        assert!(!ext_listed(&[], b"VK_KHR_swapchain"));
        assert!(ext_listed(&list, SWAPCHAIN_EXT.to_bytes()));
    }

    #[test]
    fn limits_clamp_and_sample_counts_take_the_highest_up_to_8() {
        assert_eq!(limit(u64::from(u32::MAX)), i32::MAX);
        assert_eq!(limit(256), 256);
        assert_eq!(max_count(vk::SampleCountFlags::empty()), 1);
        assert_eq!(max_count(vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4), 4);
        assert_eq!(max_count(vk::SampleCountFlags::from_raw(0x7F)), 8);
        assert_eq!(max_count(vk::SampleCountFlags::TYPE_16), 1);
    }

    #[test]
    fn caps_read_the_limits_in_csharp_order_and_format_as_its_record() {
        let l = vk::PhysicalDeviceLimits {
            max_image_dimension2_d: 32768,
            max_image_array_layers: 2048,
            max_color_attachments: 8,
            framebuffer_color_sample_counts: vk::SampleCountFlags::from_raw(0xF),
            framebuffer_depth_sample_counts: vk::SampleCountFlags::from_raw(0x7),
            max_per_stage_descriptor_sampled_images: u32::MAX,
            max_descriptor_set_sampled_images: 1_048_576,
            max_per_stage_descriptor_storage_buffers: 4096,
            max_compute_work_group_invocations: 1024,
            min_uniform_buffer_offset_alignment: 64,
            min_storage_buffer_offset_alignment: 16,
            max_sampler_anisotropy: 16.0,
            sub_pixel_precision_bits: 8,
            viewport_sub_pixel_bits: 4,
            ..Default::default()
        };
        let c = caps_of(&l, true);
        assert_eq!((c.max_samples, c.max_fragment_texture_units, c.max_vertex_storage_blocks), (4, i32::MAX, 4096));
        assert_eq!(caps_of(&l, false).max_aniso, 1.0);
        let mut s = String::new();
        write_caps(&c, &mut s);
        assert_eq!(
            s,
            "DeviceCaps { MaxTextureSize = 32768, MaxArrayLayers = 2048, MaxColorAttachments = 8, MaxSamples = 4, \
             MaxFragmentTextureUnits = 2147483647, MaxCombinedTextureUnits = 1048576, MaxStorageBindings = 4096, \
             MaxVertexStorageBlocks = 4096, MaxComputeInvocations = 1024, UniformAlign = 64, StorageAlign = 16, \
             MaxAniso = 16, SubPixelBits = 4 }"
        );
    }

    #[test]
    fn wave_ops_need_ballot_and_arithmetic_in_compute() {
        let both = vk::SubgroupFeatureFlags::BALLOT | vk::SubgroupFeatureFlags::ARITHMETIC | vk::SubgroupFeatureFlags::BASIC;
        assert!(wave_ops(both, vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::FRAGMENT));
        assert!(!wave_ops(vk::SubgroupFeatureFlags::BALLOT, vk::ShaderStageFlags::COMPUTE));
        assert!(!wave_ops(both, vk::ShaderStageFlags::FRAGMENT));
    }

    #[test]
    fn a_packed_dot_product_counts_where_it_is_fast_or_waves_are_small() {
        let has = vk::PhysicalDeviceVulkan13Features { shader_integer_dot_product: vk::TRUE, ..Default::default() };
        let fast = vk::PhysicalDeviceVulkan13Properties {
            integer_dot_product4x8_bit_packed_unsigned_accelerated: vk::TRUE,
            min_subgroup_size: 32,
            ..Default::default()
        };
        // fast at another kind of dot product, which the shaders do not ask for
        let other = vk::PhysicalDeviceVulkan13Properties {
            integer_dot_product4x8_bit_packed_signed_accelerated: vk::TRUE,
            integer_dot_product8_bit_unsigned_accelerated: vk::TRUE,
            min_subgroup_size: 32,
            ..Default::default()
        };
        let small = vk::PhysicalDeviceVulkan13Properties { min_subgroup_size: 16, ..other };
        assert!(packed_dot(&has, &fast));
        assert!(!packed_dot(&has, &other));
        assert!(packed_dot(&has, &small));
        assert!(!packed_dot(&vk::PhysicalDeviceVulkan13Features::default(), &fast));
    }

    #[test]
    fn the_mesh_refusal_says_the_first_reason() {
        assert_eq!(mesh_why(false, true, true), Some("opened without VK_EXT_mesh_shader"));
        assert_eq!(mesh_why(true, false, false), Some("the device lacks VK_EXT_mesh_shader"));
        assert_eq!(mesh_why(true, true, false), Some("VK_EXT_mesh_shader offers no task and mesh stages"));
        assert_eq!(mesh_why(true, true, true), None);
        let mut notes = ProbeNotes::new();
        let mut buf = [0u8; 64];
        assert!(!mesh_refusal(&notes, &mut TextOut::new(&mut buf)));
        notes.mesh_refusal.push_str("the device lacks VK_EXT_mesh_shader");
        let mut out = TextOut::new(&mut buf);
        assert!(mesh_refusal(&notes, &mut out));
        assert_eq!(out.total(), "the device lacks VK_EXT_mesh_shader".len());
    }

    #[test]
    fn bounded_cuts_at_a_char_boundary() {
        let long: String = core::iter::repeat('\u{e9}').take(200).collect();
        let b = bounded(&long);
        assert!(b.len() <= 256 && b.len() % 2 == 0);
        assert_eq!(bounded("RTX").as_str(), "RTX");
    }
}
