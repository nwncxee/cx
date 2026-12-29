//! Graphics and compute pipelines: their creation, builds and destruction, the dynamic-blend and shader-view
//! switches, and respecialization.
//!
//! A [`PipelineId`] names a [`VkPipe`], which names a shared pipeline object (`library::PipeObj`) by number: ids
//! created from equal descs share one object, and an optimised link or a respecialization swaps the object's
//! handle under every id at once. The object goes when its last id does.
//!
//! Every build reads only a [`BuildInput`] (a snapshot of the stages, the vertex layout, the specialization and
//! the layout), so the worker's builds and the game thread's go through the same code ([`build_graphics`]).

use alloc::string::String;
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use ash::vk;
use core::fmt::{self, Write};
use cx_core::graphics::infra::content_hash;
use cx_core::graphics::vk::barriers::spirv_writable_storage_mask;
use cx_core::graphics::vk::glsl::{GLSL_BINDLESS_CAP_CONST, GLSL_VIZ_ON_CONST};
use cx_host::platform::clock::monotonic_ticks;
use cx_host::runtime::log::global_always;

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::device::{labels, tally};
use crate::error::{LineBuf, Outcome, TextOut};
use crate::pipeline::layout::VertexLayout;
use crate::pipeline::library::{self, PipeKey, PipeObj};
use crate::pipeline::refused::{self, Ask, Noted};
use crate::pipeline::{cache, jobs, layout, parts_ahead, set_cache, shaders};
use crate::resources::retire::{self, Dead};
use crate::resources::tables::Table;
use crate::toolchain::shaderc::STORAGE_BASE;
use crate::types::{
    CompareOp, CullMode, Format, PipelineDescFfi, PipelineId, ShaderId, ShaderKind, Topology, MAX_COLORS,
};
use crate::Refusal;

/// No part of its own: a link of libraries others built.
pub const PART_NONE: u8 = 0;
/// The vertex input interface.
pub const PART_VI: u8 = 1;
/// The pre-rasterization shaders.
pub const PART_PR: u8 = 2;
/// The fragment shader.
pub const PART_FS: u8 = 4;
/// The fragment output interface.
pub const PART_FO: u8 = 8;
/// All four at once: a whole pipeline.
pub const PART_WHOLE: u8 = PART_VI | PART_PR | PART_FS | PART_FO;

/// Dynamic states one build may declare.
pub const MAX_DYNAMIC: usize = 12;

/// A live pipeline id's entry: the shared object it names, and what a bind restates from its desc.
#[derive(Clone, Copy, Debug)]
pub struct VkPipe {
    /// The `library::Libraries::objs` key.
    pub(crate) obj: u64,
    pub(crate) compute: bool,
    /// The desc it was created from (depth, raster and blend are restated per bind).
    pub(crate) desc: PipelineDescFfi,
    /// Blend is dynamic state for this pipeline.
    pub(crate) dyn_blend: bool,
    /// Storage-buffer slots a compute pipeline may write; graphics binds read `Options::gfx_storage_mask`.
    pub(crate) write_mask: u32,
}

/// Switches the shim sets (libraries, dynamic blend, the shader view), and the specialization pipelines are built
/// at now.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The shim's library switch; the device must be able too (`Libraries::capable`). A refused link turns it off.
    pub(crate) libraries_on: bool,
    pub(crate) dynamic_blend_on: bool,
    /// The view the shim asked for; applied at the next pipeline call ([`sync_viz`]).
    pub(crate) shader_viz: bool,
    /// The view every pipeline in the cache carries.
    pub(crate) spec_viz: bool,
    /// Which turn of `spec_viz` the cache was built at.
    pub(crate) spec_gen: u32,
    /// Storage-buffer slots any graphics stage may write.
    pub(crate) gfx_storage_mask: u32,
}

impl Options {
    /// Libraries and dynamic blend on where the device can; shader viz off.
    pub const fn new() -> Self {
        Self {
            libraries_on: true,
            dynamic_blend_on: true,
            shader_viz: false,
            spec_viz: false,
            spec_gen: 0,
            gfx_storage_mask: 0,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new()
    }
}

/// Everything one graphics build reads, copied on the game thread so a worker reads nothing live.
#[derive(Clone, Debug)]
pub struct BuildInput {
    pub(crate) desc: PipelineDescFfi,
    pub(crate) dyn_blend: bool,
    /// The parts this build makes (`PART_*`); with `libs`, `PART_WHOLE` asks for the optimised link.
    pub(crate) parts: u8,
    /// Task, vertex or mesh, geometry, fragment: each live stage's module and stage bit.
    pub(crate) stages: ArrayVec<(vk::ShaderModule, vk::ShaderStageFlags), 4>,
    /// The vertex layout (none for a mesh pipeline or a desc without one).
    pub(crate) vertex: Option<VertexLayout>,
    /// Bindless capacity and the view switch (specialization constants 1000 and 1001).
    pub(crate) spec: [u32; 2],
    pub(crate) layout: vk::PipelineLayout,
    /// Link these four libraries instead of building stages.
    pub(crate) libs: Option<[vk::Pipeline; 4]>,
    pub(crate) cache: vk::PipelineCache,
}

/// `parts` as a list of flag names: "None", "Whole", or the bits joined with ", ".
#[derive(Clone, Copy, Debug)]
pub struct PartsName(pub u8);

impl fmt::Display for PartsName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            PART_NONE => return f.write_str("None"),
            PART_WHOLE => return f.write_str("Whole"),
            _ => {}
        }
        let mut first = true;
        for (bit, name) in [(PART_VI, "VertexInput"), (PART_PR, "PreRaster"), (PART_FS, "Fragment"), (PART_FO, "Output")] {
            if self.0 & bit != 0 {
                if !first {
                    f.write_str(", ")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        Ok(())
    }
}

/// What a refused graphics build names in its text.
#[derive(Clone, Copy, Debug)]
pub struct BuildRefusal {
    pub linked: bool,
    pub parts: u8,
}

impl fmt::Display for BuildRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.linked, self.parts == PART_WHOLE) {
            (false, _) => write!(f, "{}", PartsName(self.parts)),
            (true, true) => f.write_str("the optimised link"),
            (true, false) => f.write_str("the link"),
        }
    }
}

/// The library-part bits `parts` names.
pub const fn library_flags(parts: u8) -> vk::GraphicsPipelineLibraryFlagsEXT {
    let mut f = 0;
    if parts & PART_VI != 0 {
        f |= vk::GraphicsPipelineLibraryFlagsEXT::VERTEX_INPUT_INTERFACE.as_raw();
    }
    if parts & PART_PR != 0 {
        f |= vk::GraphicsPipelineLibraryFlagsEXT::PRE_RASTERIZATION_SHADERS.as_raw();
    }
    if parts & PART_FS != 0 {
        f |= vk::GraphicsPipelineLibraryFlagsEXT::FRAGMENT_SHADER.as_raw();
    }
    if parts & PART_FO != 0 {
        f |= vk::GraphicsPipelineLibraryFlagsEXT::FRAGMENT_OUTPUT_INTERFACE.as_raw();
    }
    vk::GraphicsPipelineLibraryFlagsEXT::from_raw(f)
}

/// The states `parts` leaves dynamic, each in the part its state belongs to: viewport, scissor, bias, cull and
/// winding with the vertex stages, depth with the fragment stage, blend with the output when `dyn_blend`. Written
/// into `into`; the count returned.
pub fn dynamic_states_of(parts: u8, dyn_blend: bool, into: &mut [vk::DynamicState; MAX_DYNAMIC]) -> usize {
    let mut n = 0;
    let mut put = |s: vk::DynamicState| {
        into[n] = s;
        n += 1;
    };
    if parts & PART_PR != 0 {
        put(vk::DynamicState::VIEWPORT);
        put(vk::DynamicState::SCISSOR);
        put(vk::DynamicState::DEPTH_BIAS);
        put(vk::DynamicState::CULL_MODE);
        put(vk::DynamicState::FRONT_FACE);
        put(vk::DynamicState::DEPTH_BIAS_ENABLE);
    }
    if parts & PART_FS != 0 {
        put(vk::DynamicState::DEPTH_TEST_ENABLE);
        put(vk::DynamicState::DEPTH_WRITE_ENABLE);
        put(vk::DynamicState::DEPTH_COMPARE_OP);
    }
    if parts & PART_FO != 0 && dyn_blend {
        put(vk::DynamicState::COLOR_BLEND_ENABLE_EXT);
        put(vk::DynamicState::COLOR_BLEND_EQUATION_EXT);
        put(vk::DynamicState::COLOR_WRITE_MASK_EXT);
    }
    n
}

/// The specialization map: bindless capacity at constant 1000, the view switch at 1001.
fn spec_block(spec: [u32; 2]) -> ([vk::SpecializationMapEntry; 2], [u8; 8]) {
    let entries = [
        vk::SpecializationMapEntry { constant_id: GLSL_BINDLESS_CAP_CONST, offset: 0, size: 4 },
        vk::SpecializationMapEntry { constant_id: GLSL_VIZ_ON_CONST, offset: 4, size: 4 },
    ];
    let mut data = [0u8; 8];
    data[..4].copy_from_slice(&spec[0].to_ne_bytes());
    data[4..].copy_from_slice(&spec[1].to_ne_bytes());
    (entries, data)
}

/// Builds one graphics pipeline, library or link from `inp`. Any thread: it reads only `inp` and the device, and
/// writes only `inp.cache` (internally synchronized). Nothing on the heap.
pub(crate) fn build_graphics(device: &ash::Device, inp: &BuildInput) -> Result<vk::Pipeline, vk::Result> {
    let d = &inp.desc;
    let (entries, data) = spec_block(inp.spec);
    let spec = vk::SpecializationInfo::default().map_entries(&entries).data(&data);

    let mut stages: ArrayVec<vk::PipelineShaderStageCreateInfo<'_>, 4> = ArrayVec::new();
    if inp.libs.is_none() {
        for &(module, stage) in &inp.stages {
            let part = if stage == vk::ShaderStageFlags::FRAGMENT { PART_FS } else { PART_PR };
            if inp.parts & part != 0 {
                stages.push(
                    vk::PipelineShaderStageCreateInfo::default()
                        .stage(stage)
                        .module(module)
                        .name(c"main")
                        .specialization_info(&spec),
                );
            }
        }
    }

    let n = d.targets.color_count.clamp(0, MAX_COLORS as i32) as usize;
    let mut fmts = [vk::Format::UNDEFINED; MAX_COLORS];
    let mut blend = [vk::PipelineColorBlendAttachmentState::default(); MAX_COLORS];
    for i in 0..n {
        // Unknown -> UNDEFINED: a slot the pass routes nowhere
        fmts[i] = Format::from_u8(d.targets.colors[i]).map_or(vk::Format::UNDEFINED, convert::format);
        blend[i] = convert::blend_attachment(&d.blend[i]).unwrap_or_default();
    }
    let depth = Format::from_u8(d.targets.depth).unwrap_or(Format::Unknown);
    let depth_format = convert::format(depth);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(&fmts[..n])
        .depth_attachment_format(depth_format)
        .stencil_attachment_format(if depth.has_stencil() { depth_format } else { vk::Format::UNDEFINED });

    // one stream, advanced per vertex: a layout has no per-instance stream
    let (attribs, stride) = match &inp.vertex {
        Some(v) => (&v.attribs[..], v.stride),
        None => (&[] as &[vk::VertexInputAttributeDescription], 0),
    };
    let binding = [vk::VertexInputBindingDescription { binding: 0, stride, input_rate: vk::VertexInputRate::VERTEX }];
    let vin = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&binding[..usize::from(!attribs.is_empty())])
        .vertex_attribute_descriptions(attribs);
    let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(convert::topology(Topology::from_u8(d.topo).unwrap_or(Topology::Triangles)));
    let vp = vk::PipelineViewportStateCreateInfo { viewport_count: 1, scissor_count: 1, ..Default::default() };
    let rs = vk::PipelineRasterizationStateCreateInfo::default()
        .depth_clamp_enable(d.raster.depth_clamp != 0)
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(convert::cull(CullMode::from_u8(d.raster.cull).unwrap_or(CullMode::None)))
        .front_face(convert::winding(d.raster.front_cw != 0))
        .depth_bias_enable(d.raster.depth_bias != 0)
        .line_width(1.0);
    let samples = d.targets.samples.max(1) as u32;
    let ms = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::from_raw(samples))
        .alpha_to_coverage_enable(d.alpha_to_coverage != 0);
    let ds = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(d.depth.test != 0)
        .depth_write_enable(d.depth.write != 0)
        .depth_compare_op(convert::compare(CompareOp::from_u8(d.depth.compare).unwrap_or(CompareOp::LessEqual)));
    let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend[..n]);
    let mut dynamic = [vk::DynamicState::VIEWPORT; MAX_DYNAMIC];
    let nd = if inp.libs.is_none() { dynamic_states_of(inp.parts, inp.dyn_blend && n > 0, &mut dynamic) } else { 0 };
    let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic[..nd]);

    let libs = inp.libs.unwrap_or_default();
    let mut lib_info = vk::GraphicsPipelineLibraryCreateInfoEXT::default().flags(library_flags(inp.parts));
    let mut link = vk::PipelineLibraryCreateInfoKHR::default().libraries(&libs);
    let mut flags = vk::PipelineCreateFlags::empty();
    let mut ci = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vin)
        .input_assembly_state(&ia)
        .viewport_state(&vp)
        .rasterization_state(&rs)
        .multisample_state(&ms)
        .depth_stencil_state(&ds)
        .color_blend_state(&cb)
        .layout(inp.layout)
        .push_next(&mut rendering);
    if nd > 0 {
        ci = ci.dynamic_state(&dy);
    }
    if inp.libs.is_some() {
        ci = ci.push_next(&mut link);
        if inp.parts == PART_WHOLE {
            flags |= vk::PipelineCreateFlags::LINK_TIME_OPTIMIZATION_EXT;
        }
    } else if inp.parts != PART_WHOLE {
        ci = ci.push_next(&mut lib_info);
        flags |= vk::PipelineCreateFlags::LIBRARY_KHR | vk::PipelineCreateFlags::RETAIN_LINK_TIME_OPTIMIZATION_INFO_EXT;
    }
    ci = ci.flags(flags);
    // a library gets only its part's state: NVIDIA bakes a pre-raster library's vertex input, which others share
    let own = if inp.libs.is_some() { PART_NONE } else { inp.parts };
    if own & PART_VI == 0 || !d.ms.is_null() {
        ci.p_vertex_input_state = core::ptr::null();
        ci.p_input_assembly_state = core::ptr::null();
    }
    if own & PART_PR == 0 {
        ci.p_viewport_state = core::ptr::null();
        ci.p_rasterization_state = core::ptr::null();
    }
    if own & PART_FS == 0 {
        ci.p_depth_stencil_state = core::ptr::null();
    }
    if own & (PART_FS | PART_FO) == 0 {
        ci.p_multisample_state = core::ptr::null();
    }
    if own & PART_FO == 0 {
        ci.p_color_blend_state = core::ptr::null();
    }

    let mut out = vk::Pipeline::null();
    // SAFETY: `ci` and everything it points at (stages, states, the pNext chain, the libraries) live on this
    // frame until the call returns; one create info, one output slot; the device is live while its caller's
    // `Shared` is; the cache is internally synchronized (created without EXTERNALLY_SYNCHRONIZED).
    let r = unsafe {
        (device.fp_v1_0().create_graphics_pipelines)(device.handle(), inp.cache, 1, &ci, core::ptr::null(), &mut out)
    };
    if r == vk::Result::SUCCESS && out != vk::Pipeline::null() { Ok(out) } else { Err(r) }
}

/// Builds one compute pipeline. Any thread, nothing on the heap.
pub(crate) fn build_compute(
    device: &ash::Device,
    module: vk::ShaderModule,
    spec: [u32; 2],
    layout: vk::PipelineLayout,
    cache: vk::PipelineCache,
) -> Result<vk::Pipeline, vk::Result> {
    let (entries, data) = spec_block(spec);
    let si = vk::SpecializationInfo::default().map_entries(&entries).data(&data);
    let stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::COMPUTE)
        .module(module)
        .name(c"main")
        .specialization_info(&si);
    let ci = vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout);
    let mut out = vk::Pipeline::null();
    // SAFETY: `ci` and the stage and specialization it points at live on this frame for the call; one info,
    // one output slot; the device is live while its caller's `Shared` is.
    let r = unsafe {
        (device.fp_v1_0().create_compute_pipelines)(device.handle(), cache, 1, &ci, core::ptr::null(), &mut out)
    };
    if r == vk::Result::SUCCESS && out != vk::Pipeline::null() { Ok(out) } else { Err(r) }
}

/// Does `d` use dynamic blend state? Only where the device can, and only when every used attachment blends alike:
/// multi-target passes with differing blends bake them, so drivers with per-attachment dynamic-blend quirks never
/// mis-apply attachment 1.
pub fn use_dynamic_blend(device_dynamic_blend: bool, d: &PipelineDescFfi) -> bool {
    if !device_dynamic_blend {
        return false;
    }
    let n = d.targets.color_count.clamp(0, MAX_COLORS as i32) as usize;
    n <= 1 || d.blend[1..n].iter().all(|b| *b == d.blend[0])
}

/// Which field of `d` no build could read, or `None` when every byte names a value the builders know. An
/// out-of-range count would overrun the builders' stack arrays.
pub fn malformed(d: &PipelineDescFfi) -> Option<&'static str> {
    let n = d.targets.color_count;
    if !(0..=MAX_COLORS as i32).contains(&n) {
        return Some("colour target count");
    }
    let s = d.targets.samples.max(1);
    if s > 64 || s & (s - 1) != 0 {
        return Some("sample count");
    }
    if Topology::from_u8(d.topo).is_none() {
        return Some("topology");
    }
    if CullMode::from_u8(d.raster.cull).is_none() {
        return Some("cull mode");
    }
    if CompareOp::from_u8(d.depth.compare).is_none() {
        return Some("depth compare");
    }
    for i in 0..n as usize {
        match Format::from_u8(d.targets.colors[i]) {
            Some(f) if !f.is_depth() && !f.is_compressed() => {}
            _ => return Some("colour format"),
        }
        if convert::blend_attachment(&d.blend[i]).is_none() {
            return Some("blend state");
        }
    }
    match Format::from_u8(d.targets.depth) {
        Some(f) if f == Format::Unknown || f.is_depth() => {}
        _ => return Some("depth format"),
    }
    if !d.ts.is_null() && d.ms.is_null() {
        return Some("a task stage without a mesh stage");
    }
    if !d.gs.is_null() && !d.ms.is_null() {
        return Some("a geometry stage in a mesh pipeline");
    }
    None
}

/// Why a desc's stages or layout cannot be built from now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gone {
    MeshOff,
    NoStages,
    Task,
    Geometry,
    Layout,
    Clamp,
}

/// A desc's live stages and vertex layout, read on the game thread.
pub(crate) struct Resolved {
    pub(crate) stages: ArrayVec<(vk::ShaderModule, vk::ShaderStageFlags), 4>,
    pub(crate) vertex: Option<VertexLayout>,
}

/// `d`'s stages and layout, each live and of its kind.
pub(crate) fn resolve(sh: &Shared, b: &Backend, d: &PipelineDescFfi) -> Result<Resolved, Gone> {
    let mesh = !d.ms.is_null();
    if mesh && sh.gpu.features.mesh_shaders == 0 {
        return Err(Gone::MeshOff);
    }
    let main = if mesh { shaders::live(b, d.ms, ShaderKind::Mesh) } else { shaders::live(b, d.vs, ShaderKind::Vertex) };
    let (Some(main), Some(frag)) = (main, shaders::live(b, d.fs, ShaderKind::Fragment)) else {
        return Err(Gone::NoStages);
    };
    let task = if d.ts.is_null() { None } else { Some(shaders::live(b, d.ts, ShaderKind::Task).ok_or(Gone::Task)?) };
    let geom =
        if d.gs.is_null() { None } else { Some(shaders::live(b, d.gs, ShaderKind::Geometry).ok_or(Gone::Geometry)?) };
    let vertex = if d.layout.is_null() {
        None
    } else {
        Some(b.pipe.vertex_layouts.get(d.layout.0).ok_or(Gone::Layout)?)
    };
    if d.raster.depth_clamp != 0 && sh.gpu.features.depth_clamp == 0 {
        return Err(Gone::Clamp);
    }
    let mut stages = ArrayVec::new();
    if let Some(t) = task {
        stages.push((t, vk::ShaderStageFlags::TASK_EXT));
    }
    stages.push((main, if mesh { vk::ShaderStageFlags::MESH_EXT } else { vk::ShaderStageFlags::VERTEX }));
    if let Some(g) = geom {
        stages.push((g, vk::ShaderStageFlags::GEOMETRY));
    }
    stages.push((frag, vk::ShaderStageFlags::FRAGMENT));
    Ok(Resolved { stages, vertex: if mesh { None } else { vertex.cloned() } })
}

/// Logs `g` and returns the refusal.
pub(crate) fn gone_note(sh: &Shared, b: &mut Backend, g: Gone, what: &str) -> Refusal {
    match g {
        Gone::MeshOff => b.faults.note(
            Refusal::Unsupported,
            format_args!(
                "{what}: a mesh pipeline on a device without mesh shaders ({})",
                sh.gpu.props.mesh_refusal.unwrap_or("")
            ),
        ),
        Gone::NoStages => b.faults.note(
            Refusal::Stale,
            format_args!("{what}: a graphics pipeline needs a live vertex or mesh stage and a fragment stage"),
        ),
        Gone::Task => b.faults.note(Refusal::Stale, format_args!("{what}: stale task stage")),
        Gone::Geometry => b.faults.note(Refusal::Stale, format_args!("{what}: stale geometry stage")),
        Gone::Layout => b.faults.note(Refusal::Stale, format_args!("{what}: stale vertex layout")),
        Gone::Clamp => b.faults.note(Refusal::Unsupported, format_args!("{what}: this device has no depth clamp")),
    }
}

/// Is the dynamic-blend path on (device can and the switch is on)?
pub(crate) fn dynamic_blend(sh: &Shared, b: &Backend) -> bool {
    sh.gpu.features.dynamic_blend_capable != 0 && b.pipe.options.dynamic_blend_on
}

/// Are first-use pipelines linked from libraries?
pub(crate) fn libraries_on(b: &Backend) -> bool {
    b.pipe.library.capable && b.pipe.options.libraries_on
}

/// The specialization pipelines are built at now.
pub(crate) fn spec(b: &Backend) -> [u32; 2] {
    [b.res.bindless.capacity, u32::from(b.pipe.options.spec_viz)]
}

/// The cache a game-thread build writes: none while a save merges into the main one and reads it.
pub(crate) fn main_cache(sh: &Shared, b: &Backend) -> vk::PipelineCache {
    if jobs::save_in_flight(sh) { vk::PipelineCache::null() } else { b.pipe.cache.cache }
}

/// The warm-compute key of `spirv` at `spec`: its content hash mixed with the bindless capacity and the view.
pub(crate) fn warm_key(spirv: &[u8], spec: [u32; 2]) -> u64 {
    content_hash(spirv) ^ (u64::from(spec[0]) << 32) ^ u64::from(spec[1])
}

/// The pipeline `id` binds now (the optimised link once swapped in), or `None` for a stale id.
pub(crate) fn handle(b: &Backend, id: PipelineId) -> Option<vk::Pipeline> {
    let p = b.pipe.pipelines.get(id.0)?;
    b.pipe.library.objs.get(&p.obj).map(|o| o.handle).filter(|h| *h != vk::Pipeline::null())
}

/// Storage-buffer slots a bind of `id` may write: a compute pipeline's own, or every graphics stage's.
pub(crate) fn write_mask(b: &Backend, id: PipelineId) -> u32 {
    match b.pipe.pipelines.get(id.0) {
        Some(p) if p.compute => p.write_mask,
        Some(_) => b.pipe.options.gfx_storage_mask,
        None => 0,
    }
}

/// Applies the view the shim asked for, if it changed: every shared pipeline is rebuilt at the new
/// specialization.
pub(crate) fn sync_viz(sh: &Shared, b: &mut Backend) {
    let want = b.pipe.options.shader_viz;
    if want == b.pipe.options.spec_viz {
        return;
    }
    let o = &mut b.pipe.options;
    o.spec_viz = want;
    o.spec_gen = o.spec_gen.wrapping_add(1);
    respecialize(sh, b, want);
}

/// Sets the view switch and applies it now (an immediate form of the field api.rs sets).
pub(crate) fn set_shader_viz(sh: &Shared, b: &mut Backend, on: bool) {
    b.pipe.options.shader_viz = on;
    sync_viz(sh, b);
}

/// The build input of `d` with resolved stages `r`, as a whole pipeline into the main cache.
pub(crate) fn base_input(sh: &Shared, b: &Backend, d: &PipelineDescFfi, dyn_blend: bool, r: Resolved) -> BuildInput {
    BuildInput {
        desc: *d,
        dyn_blend,
        parts: PART_WHOLE,
        stages: r.stages,
        vertex: r.vertex,
        spec: spec(b),
        layout: b.pipe.layouts.graphics,
        libs: None,
        cache: main_cache(sh, b),
    }
}

/// A whole pipeline built on the game thread.
fn build_whole(sh: &Shared, b: &Backend, base: &BuildInput) -> Result<vk::Pipeline, vk::Result> {
    let mut inp = base.clone();
    inp.parts = PART_WHOLE;
    inp.libs = None;
    inp.cache = main_cache(sh, b);
    build_graphics(&sh.gpu.device, &inp)
}

/// Files the refused build of `key`, whose text is `why`: [`Refusal::Later`] when a worker tries it again
/// ([`refused`]), else what stands. Its first refusal and the one that makes it stand are logged, the ones between
/// only counted.
pub(crate) fn refuse(b: &mut Backend, key: PipeKey, kind: Refusal, why: fmt::Arguments<'_>) -> Refusal {
    let noted = b.pipe.refused.refuse(key, kind, b.dev.sync.timeline.frames);
    say_refused(b, noted, kind, why);
    if noted.waits { Refusal::Later } else { kind }
}

/// Logs what a refused build came to, or only counts it, as [`refuse`] says.
pub(crate) fn say_refused(b: &mut Backend, noted: Noted, kind: Refusal, why: fmt::Arguments<'_>) {
    match (noted.waits, noted.tries) {
        (true, 1) => b.faults.note(kind, format_args!("{why} -- tried again later")),
        (true, _) => b.faults.count_only(kind),
        (false, n) => b.faults.note(kind, format_args!("{why} -- refused {n} time(s), left out until the shaders reload")),
    };
}

/// Logs that the last of `n` refused pipelines that waited is made.
pub(crate) fn say_made(n: u32) {
    let mut line = LineBuf::new();
    let _ = write!(line, "VkBackend: {n} pipeline(s) refused earlier are made -- none waits any more");
    global_always(line.as_str());
}

/// [`refuse`] of a whole build on the game thread.
fn refuse_whole(b: &mut Backend, key: PipeKey, r: vk::Result, what: &str) -> Refusal {
    let parts = BuildRefusal { linked: false, parts: PART_WHOLE };
    refuse(b, key, refused::kind_of(r), format_args!("{what}: vkCreateGraphicsPipelines refused ({parts}): {r:?}"))
}

/// A new id for shared object `oid`. On a full table an object nothing else holds goes with the refusal. `own` is
/// the desc this id was asked with: the object is shared by every desc equal up to the state restated per bind
/// (depth, raster, and blend where that is dynamic), so each id keeps its own to restate, not the first asker's.
fn hand_out(sh: &Shared, b: &mut Backend, oid: u64, what: &str, own: Option<&PipelineDescFfi>) -> Outcome<PipelineId> {
    let Some(o) = b.pipe.library.objs.get(&oid) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("{what}: the pipeline went while it was handed out")));
    };
    let desc = own.copied().unwrap_or(o.desc);
    let key = o.key;
    let pipe = VkPipe { obj: oid, compute: o.compute, desc, dyn_blend: o.dyn_blend, write_mask: o.write_mask };
    match b.pipe.pipelines.try_add(pipe) {
        Ok(id) => {
            if let Some(o) = b.pipe.library.objs.get_mut(&oid) {
                o.refs = o.refs.saturating_add(1);
            }
            if let Some(n) = key.and_then(|k| b.pipe.refused.made(&k)) {
                say_made(n);
            }
            Ok(PipelineId(id))
        }
        Err(_) => {
            library::reap(sh, b, oid);
            let why = format_args!("{what}: the pipeline table is full");
            Err(match key {
                Some(key) => refuse(b, key, Refusal::NoRoom, why),
                None => b.faults.note(Refusal::NoRoom, why),
            })
        }
    }
}

/// The label a pipeline is created and logged under.
pub(crate) fn what_of(label: &str) -> &str {
    if label.is_empty() { "pipeline" } else { label }
}

/// Creates a graphics pipeline now: an equal desc's shared object when there is one, else linked from libraries
/// when on (its optimised link queued for a worker), else built whole. One that was refused is not built here
/// again: a worker tries it, and this answers as [`create_async`] does.
pub(crate) fn create(sh: &Shared, b: &mut Backend, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
    let what = what_of(label);
    if !desc.cs.is_null() {
        return create_compute(sh, b, desc.cs, what);
    }
    sync_viz(sh, b);
    if let Some(which) = malformed(desc) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("{what}: a malformed pipeline desc ({which})")));
    }
    let r = resolve(sh, b, desc).map_err(|g| gone_note(sh, b, g, what))?;
    let dyn_blend = use_dynamic_blend(dynamic_blend(sh, b), desc);
    let key = library::pipe_key(desc, dyn_blend);
    if b.pipe.refused.holds(&key) {
        return ahead(sh, b, desc, dyn_blend, key, r, what);
    }
    if let Some(&oid) = b.pipe.library.shared.get(&key) {
        match b.pipe.library.objs.get(&oid).map(|o| (o.dead, o.handle)) {
            Some((false, h)) => {
                if h == vk::Pipeline::null() {
                    // its whole build is still on a worker: build it here, and the worker's result is dropped
                    let since = monotonic_ticks();
                    let base = base_input(sh, b, desc, dyn_blend, r);
                    let p = build_whole(sh, b, &base).map_err(|r| refuse_whole(b, key, r, what))?;
                    tally::tallied(b, since, desc.prewarmed != 0, what);
                    labels::name_object(sh, p, what);
                    b.pipe.cache.dirty = true;
                    if let Some(o) = b.pipe.library.objs.get_mut(&oid) {
                        o.handle = p;
                        o.optimised = true;
                    }
                }
                return hand_out(sh, b, oid, what, Some(desc));
            }
            Some((true, _)) => library::forget(sh, b, oid),
            None => {
                b.pipe.library.shared.remove(&key);
            }
        }
    }
    let since = monotonic_ticks();
    let base = base_input(sh, b, desc, dyn_blend, r);
    let linked = if can_link(b, desc) { link_now(sh, b, &base, what) } else { None };
    let handle = match linked {
        Some(p) => p,
        None => build_whole(sh, b, &base).map_err(|r| refuse_whole(b, key, r, what))?,
    };
    file_new(sh, b, key, &base, &Fresh { handle, linked: linked.is_some(), since, what })
}

/// Is a pipeline of `d` linked from libraries? A mesh one is not.
fn can_link(b: &Backend, d: &PipelineDescFfi) -> bool {
    libraries_on(b) && d.ms.is_null()
}

/// `base`'s pipeline linked from its parts, a missing one built first. `None` when the driver refuses: every pipeline is
/// built whole from there on, as on a device without libraries.
fn link_now(sh: &Shared, b: &mut Backend, base: &BuildInput, what: &str) -> Option<vk::Pipeline> {
    let linked = library::linked(sh, b, base, what).ok();
    if linked.is_none() {
        b.pipe.options.libraries_on = false;
        let mut line = LineBuf::new();
        let _ = write!(
            line,
            "VkBackend: REFUSED the pipeline library path at {what} (logged above) -- every pipeline is built whole from here on, as on a device without libraries"
        );
        global_always(line.as_str());
    }
    linked
}

/// What the game thread has just made: `handle`, begun at tick `since` and named `what`. One that was `linked` is to be
/// followed by its optimised link.
struct Fresh<'a> {
    handle: vk::Pipeline,
    linked: bool,
    since: i64,
    what: &'a str,
}

/// An id for the pipeline just made of `base`, filed under its key.
fn file_new(sh: &Shared, b: &mut Backend, key: PipeKey, base: &BuildInput, made: &Fresh<'_>) -> Outcome<PipelineId> {
    b.pipe.cache.dirty = true;
    tally::tallied(b, made.since, base.desc.prewarmed != 0, made.what);
    labels::name_object(sh, made.handle, made.what);
    let oid = library::add_obj(
        b,
        PipeObj {
            handle: made.handle,
            key: Some(key),
            refs: 0,
            optimised: !made.linked,
            dead: false,
            desc: base.desc,
            dyn_blend: base.dyn_blend,
            what: String::from(made.what),
            compute: false,
            write_mask: 0,
        },
    );
    b.pipe.library.shared.insert(key, oid);
    if made.linked {
        library::queue_optimised(sh, b, oid, base, made.what);
    }
    hand_out(sh, b, oid, made.what, Some(&base.desc))
}

/// Creates a pipeline once a worker has built what takes the driver long (the id), else queues that and refuses with
/// `NotYet`: its library parts, from which it is linked here, or the whole of it where nothing is linked. While a
/// refusal that may pass waits to be tried again ([`refused`]) the answer is `Later`. Any
/// other refusal stands until the shaders go. A compute desc is built now: ahead of its use a compute pipeline is asked
/// for by its code (`compute_ahead`).
pub(crate) fn create_async(sh: &Shared, b: &mut Backend, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
    library::swap_optimised(sh, b)?;
    if !desc.cs.is_null() {
        return create(sh, b, desc, label);
    }
    let what = what_of(label);
    if let Some(which) = malformed(desc) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("{what}: a malformed pipeline desc ({which})")));
    }
    let r = resolve(sh, b, desc).map_err(|g| gone_note(sh, b, g, what))?;
    let dyn_blend = use_dynamic_blend(dynamic_blend(sh, b), desc);
    let key = library::pipe_key(desc, dyn_blend);
    ahead(sh, b, desc, dyn_blend, key, r, what)
}

/// [`create_async`] of a desc whose stages `r` are live, under its key.
fn ahead(
    sh: &Shared,
    b: &mut Backend,
    desc: &PipelineDescFfi,
    dyn_blend: bool,
    key: PipeKey,
    r: Resolved,
    what: &str,
) -> Outcome<PipelineId> {
    if let Some(&oid) = b.pipe.library.shared.get(&key) {
        match b.pipe.library.objs.get(&oid).map(|o| (o.dead, o.handle)) {
            Some((true, _)) => library::forget(sh, b, oid),
            Some((false, h)) if h != vk::Pipeline::null() => return hand_out(sh, b, oid, what, Some(desc)),
            Some(_) => return Err(Refusal::NotYet),
            None => {
                b.pipe.library.shared.remove(&key);
            }
        }
    }
    match b.pipe.refused.ask(&key, b.dev.sync.timeline.frames) {
        Ask::Build => {}
        Ask::Wait => return Err(Refusal::Later),
        Ask::Stands(kind) => return Err(b.faults.count_only(kind)),
    }
    let since = monotonic_ticks();
    let base = base_input(sh, b, desc, dyn_blend, r);
    if can_link(b, desc) && parts_ahead::ready(sh, b, &base, &key, what)? {
        if let Some(handle) = link_now(sh, b, &base, what) {
            return file_new(sh, b, key, &base, &Fresh { handle, linked: true, since, what });
        }
    }
    // no id holds the new object yet: it starts unreferenced, so it goes with its last id
    let oid = library::add_obj(
        b,
        PipeObj {
            handle: vk::Pipeline::null(),
            key: Some(key),
            refs: 0,
            optimised: false,
            dead: false,
            desc: *desc,
            dyn_blend,
            what: String::from(what),
            compute: false,
            write_mask: 0,
        },
    );
    b.pipe.library.shared.insert(key, oid);
    library::queue_whole(sh, b, oid, base, what);
    Err(Refusal::NotYet)
}

/// Destroys a pipeline id; a stale id is ignored. The shared object goes with its last id, behind the GPU's last
/// use, and its libraries' holds with it.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend, id: PipelineId) -> Outcome<()> {
    let Some(p) = b.pipe.pipelines.remove(id.0) else {
        return Ok(());
    };
    library::release_obj(sh, b, p.obj);
    Ok(())
}

/// A compute pipeline from the live compute shader `cs`.
fn create_compute(sh: &Shared, b: &mut Backend, cs: ShaderId, what: &str) -> Outcome<PipelineId> {
    sync_viz(sh, b);
    let Some(module) = shaders::live(b, cs, ShaderKind::Compute) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("{what}: stale compute stage")));
    };
    let mask = b.pipe.shaders.get(cs.0).map_or(0, |s| s.write_mask);
    b.pipe.cache.dirty = true;
    let since = monotonic_ticks();
    let p = build_compute(&sh.gpu.device, module, spec(b), b.pipe.layouts.compute, main_cache(sh, b))
        .map_err(|_| b.faults.note(Refusal::Driver, format_args!("{what}: vkCreateComputePipelines refused")))?;
    tally::tallied(b, since, false, what);
    labels::name_object(sh, p, what);
    let oid = library::add_obj(b, compute_obj(p, mask, what));
    hand_out(sh, b, oid, what, None)
}

fn compute_obj(handle: vk::Pipeline, write_mask: u32, what: &str) -> PipeObj {
    PipeObj {
        handle,
        key: None,
        refs: 0,
        optimised: true,
        dead: false,
        desc: PipelineDescFfi::default(),
        dyn_blend: false,
        what: String::from(what),
        compute: true,
        write_mask,
    }
}

/// Creates a compute pipeline from SPIR-V: a warm-compute build of the same code at the same specialization when
/// one waits, else built now from a module made for it.
pub(crate) fn create_compute_spirv(sh: &Shared, b: &mut Backend, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
    let what = what_of(label);
    sync_viz(sh, b);
    let key = warm_key(spirv, spec(b));
    if let Some(p) = b.pipe.library.warm_compute.remove(&key) {
        let mask = shaders::words_of(spirv).map_or(0, |w| spirv_writable_storage_mask(&w, STORAGE_BASE));
        labels::name_object(sh, p, what);
        let oid = library::add_obj(b, compute_obj(p, mask, what));
        return hand_out(sh, b, oid, what, None);
    }
    // one a worker is still building is not waited for: that one is dropped when it comes
    b.pipe.ahead.unask(key);
    let cs = shaders::create_spirv(sh, b, spirv, ShaderKind::Compute, what)?;
    let r = create_compute(sh, b, cs, what);
    let _ = shaders::destroy(sh, b, cs);
    r
}

/// Every shared graphics pipeline built again at the specialization now set, its handle swapped under the ids
/// that name it. The libraries go with them: a library carries the specialization of the build that made it. A
/// pipeline whose stages are gone keeps the handle it has, and says so.
fn respecialize(sh: &Shared, b: &mut Backend, viz: bool) {
    library::orphan_all(sh, b);
    b.pipe.refused.clear();
    b.pipe.ahead.clear();
    b.pipe.parts_ahead.clear();
    // cold (one chat command): the ids are copied so each rebuild may change the books
    let ids: Vec<u64> = b.pipe.library.shared.values().copied().collect();
    let (mut made, mut kept) = (0u32, 0u32);
    for oid in ids {
        let Some(o) = b.pipe.library.objs.get(&oid) else { continue };
        if o.dead || o.handle == vk::Pipeline::null() {
            continue;
        }
        let (desc, dyn_blend, what, old) = (o.desc, o.dyn_blend, o.what.clone(), o.handle);
        let Ok(r) = resolve(sh, b, &desc) else {
            kept += 1;
            let mut line = LineBuf::new();
            let _ = write!(
                line,
                "VkBackend: {what} keeps the view ladder it was built with -- the stages it was built from are gone"
            );
            global_always(line.as_str());
            continue;
        };
        let base = base_input(sh, b, &desc, dyn_blend, r);
        let linked = libraries_on(b) && desc.ms.is_null();
        let fresh = if linked {
            library::linked(sh, b, &base, &what)
        } else {
            build_whole(sh, b, &base).map_err(|r| {
                b.faults.note(refused::kind_of(r), format_args!("{what}: vkCreateGraphicsPipelines refused (Whole): {r:?}"))
            })
        };
        let Ok(fresh) = fresh else {
            kept += 1;
            continue;
        };
        if let Some(o) = b.pipe.library.objs.get_mut(&oid) {
            o.handle = fresh;
            // a whole rebuild is the optimised pipeline: marked unoptimised, a stale async result could replace
            // it
            o.optimised = !linked;
        }
        b.pipe.cache.dirty = true;
        labels::name_object(sh, fresh, &what);
        library::retire_pipeline(sh, b, old);
        made += 1;
        if linked {
            library::queue_optimised(sh, b, oid, &base, &what);
        }
    }
    let mut line = LineBuf::new();
    let _ = write!(
        line,
        "VkBackend: a diagnostic view is {} -- {made} pipeline(s) rebuilt with the view ladder {}",
        if viz { "ON" } else { "off" },
        if viz { "live" } else { "folded out" }
    );
    if kept > 0 {
        let _ = write!(line, "; {kept} could not be rebuilt (each said so above)");
    }
    global_always(line.as_str());
}

/// The pipeline path line.
pub fn path_line(libraries: bool, out: &mut TextOut<'_>) {
    let _ = out.write_str(path_words(libraries));
}

/// The open line's words for the pipeline path.
pub const fn path_words(libraries: bool) -> &'static str {
    if libraries { "first-use pipelines are linked from libraries" } else { "pipelines are built whole" }
}

/// Opens the module (`pipeline/mod.rs`'s `open_slice` calls this): the shared layouts, the set pools, the
/// pipeline cache seeded from the file in `cache_dir` (the shim's shader cache folder, empty for none; the cache
/// also retires that folder's stale and damaged files). On `Err` what was made is released and `why` says why.
pub(crate) fn open(sh: &Shared, b: &mut Backend, cache_dir: &str, why: &mut LineBuf) -> Outcome<()> {
    layout::open(sh, b, why)?;
    if let Err(e) = set_cache::open(sh, b, why) {
        layout::close(sh, b);
        return Err(e);
    }
    cache::open(sh, b, cache_dir);
    b.pipe.library.capable = sh.gpu.features.libraries_capable != 0;
    // the LIVE line reads the seat count from the job book (device/open.rs `say_live`)
    sh.jobs.lock().bindless_cap = b.res.bindless.capacity;
    Ok(())
}

/// Closes the module (`close_slice` calls this; workers have stopped and the device is idle): the job book
/// drained, the warm and worker caches merged into the main one, then every pipeline, library, module and layout
/// destroyed, the cache saved when changed and destroyed. The save follows the merges, so it holds what the
/// workers built. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let (links, done, warm) = {
        let mut book = sh.jobs.lock();
        book.running = 0;
        (core::mem::take(&mut book.link), core::mem::take(&mut book.done), book.warm.take())
    };
    // queued jobs hold pins only; the parts go with the library books below
    drop(links);
    cache::reclaim(sh, b);
    for d in done {
        if d.result != vk::Pipeline::null() {
            retire::free(sh, Dead::Pipeline(d.result));
        }
    }
    if let Some(w) = warm {
        let main = b.pipe.cache.cache;
        if w.cache != vk::PipelineCache::null() {
            if main != vk::PipelineCache::null() {
                // SAFETY: both caches are live; no worker runs (close waited for them), so nothing else uses them.
                if unsafe { sh.gpu.device.merge_pipeline_caches(main, &[w.cache]) }.is_ok() {
                    b.pipe.cache.dirty = true;
                }
            }
            // SAFETY: the batch's cache is ours alone and no worker runs.
            unsafe { sh.gpu.device.destroy_pipeline_cache(w.cache, None) };
        }
        for (_, p) in w.results {
            retire::free(sh, Dead::Pipeline(p));
        }
    }
    library::close(sh, b);
    b.pipe.refused.clear();
    b.pipe.ahead.clear();
    b.pipe.parts_ahead.clear();
    b.pipe.pipelines = Table::new();
    let mut ids = Vec::new();
    b.pipe.shaders.ids_into(&mut ids);
    for id in ids {
        if let Some(s) = b.pipe.shaders.remove(id) {
            retire::free(sh, Dead::Module(s.module));
        }
    }
    b.pipe.vertex_layouts = Table::new();
    b.pipe.options.gfx_storage_mask = 0;
    cache::close(sh, b);
    set_cache::close(sh, b);
    layout::close(sh, b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{AttachmentBlend, VertexLayoutId};

    fn desc() -> PipelineDescFfi {
        let mut d = PipelineDescFfi::default();
        d.vs = ShaderId(1);
        d.fs = ShaderId(2);
        d.layout = VertexLayoutId(3);
        d.targets.color_count = 2;
        d.targets.colors[0] = Format::Rgba8 as u8;
        d.targets.colors[1] = Format::Rgba16F as u8;
        d.targets.depth = Format::D32F as u8;
        d.targets.samples = 1;
        d
    }

    #[test]
    fn dynamic_blend_needs_the_device_and_matching_attachments() {
        let mut d = desc();
        assert!(!use_dynamic_blend(false, &d));
        assert!(use_dynamic_blend(true, &d));
        d.blend[1] = AttachmentBlend { enable: 1, src_rgb: 1, ..Default::default() };
        assert!(!use_dynamic_blend(true, &d));
        d.targets.color_count = 1;
        assert!(use_dynamic_blend(true, &d));
        // a corrupt count is clamped, never read past the array
        d.targets.color_count = 99;
        let _ = use_dynamic_blend(true, &d);
    }

    #[test]
    fn malformed_names_the_bad_field() {
        assert_eq!(malformed(&desc()), None);
        let mut d = desc();
        d.targets.color_count = 9;
        assert_eq!(malformed(&d), Some("colour target count"));
        let mut d = desc();
        d.targets.samples = 3;
        assert_eq!(malformed(&d), Some("sample count"));
        let mut d = desc();
        d.topo = 7;
        assert_eq!(malformed(&d), Some("topology"));
        let mut d = desc();
        d.targets.colors[1] = Format::D24S8 as u8;
        assert_eq!(malformed(&d), Some("colour format"));
        let mut d = desc();
        d.targets.colors[1] = Format::Unknown as u8;
        assert_eq!(malformed(&d), None);
        let mut d = desc();
        d.targets.depth = Format::Rgba8 as u8;
        assert_eq!(malformed(&d), Some("depth format"));
        let mut d = desc();
        d.blend[0].op = 9;
        assert_eq!(malformed(&d), Some("blend state"));
        let mut d = desc();
        d.ts = ShaderId(4);
        assert_eq!(malformed(&d), Some("a task stage without a mesh stage"));
        let mut d = desc();
        d.ms = ShaderId(5);
        d.gs = ShaderId(6);
        assert_eq!(malformed(&d), Some("a geometry stage in a mesh pipeline"));
    }

    #[test]
    fn a_whole_dynamic_build_fills_every_dynamic_slot() {
        let mut into = [vk::DynamicState::VIEWPORT; MAX_DYNAMIC];
        assert_eq!(dynamic_states_of(PART_WHOLE, true, &mut into), MAX_DYNAMIC);
        assert_eq!(into[MAX_DYNAMIC - 1], vk::DynamicState::COLOR_WRITE_MASK_EXT);
        assert_eq!(dynamic_states_of(PART_WHOLE, false, &mut into), 9);
        assert_eq!(dynamic_states_of(PART_VI, true, &mut into), 0);
        assert_eq!(dynamic_states_of(PART_FS, true, &mut into), 3);
        assert_eq!(into[0], vk::DynamicState::DEPTH_TEST_ENABLE);
    }

    #[test]
    fn parts_print_as_the_csharp_flags() {
        let mut s = String::new();
        let _ = write!(s, "{}", PartsName(PART_WHOLE));
        assert_eq!(s, "Whole");
        s.clear();
        let _ = write!(s, "{}", PartsName(PART_VI | PART_FS));
        assert_eq!(s, "VertexInput, Fragment");
        s.clear();
        let _ = write!(s, "{}", BuildRefusal { linked: true, parts: PART_WHOLE });
        assert_eq!(s, "the optimised link");
        s.clear();
        let _ = write!(s, "{}", BuildRefusal { linked: true, parts: PART_NONE });
        assert_eq!(s, "the link");
        assert_eq!(
            library_flags(PART_PR | PART_FO),
            vk::GraphicsPipelineLibraryFlagsEXT::PRE_RASTERIZATION_SHADERS
                | vk::GraphicsPipelineLibraryFlagsEXT::FRAGMENT_OUTPUT_INTERFACE
        );
    }

    #[test]
    fn the_path_line_keeps_the_csharp_words() {
        assert_eq!(path_words(true), "first-use pipelines are linked from libraries");
        assert_eq!(path_words(false), "pipelines are built whole");
        let mut buf = [0u8; 64];
        let mut out = TextOut::new(&mut buf);
        path_line(false, &mut out);
        assert_eq!(out.total(), "pipelines are built whole".len());
    }

    #[test]
    fn the_warm_key_folds_in_the_specialization() {
        let code = [3u8, 2, 35, 7, 0, 0, 1, 0];
        assert_ne!(warm_key(&code, [16, 0]), warm_key(&code, [16, 1]));
        assert_ne!(warm_key(&code, [16, 0]), warm_key(&code, [32, 0]));
        assert_eq!(warm_key(&code, [16, 1]), warm_key(&code, [16, 1]));
    }
}
