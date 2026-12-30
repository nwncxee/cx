//! The Rust side of the C ABI: one function per `cxrs_vk_*` export (`cx_ffi::graphics::vk_device`), named
//! after it without the `cxrs_vk_` prefix. Each takes the thread guard its export's contract names and
//! forwards to the slice that owns the work; none holds logic of its own.
//!
//! Guards:
//! - **game**: [`Device::game`] (owner thread, not re-entered, not closed); a refusal is recorded as the
//!   device's last refusal.
//! - **game, closed ok**: [`Device::game_closed`] (also after close: drains, fault queries).
//! - **any**: reads [`Shared`] only (immutable after open, or behind its own lock).
//! - **worker**: any thread, inside [`Shared::enter_worker`]; refuses [`Refusal::Closing`] once close began.
//! - **static**: no device.
//!
//! WhenDone tokens (`exec_submit`, `exec_hold_for_present`, `exec_hold_or_append`, `exec_when_passed`):
//! these return `(outcome, taken)`. `taken` true means Rust owns every token and will hand each back exactly
//! once through `exec_when_done_drain` (ran or never-ran), whatever the outcome, device loss and close
//! included. `taken` false (only an off-thread or re-entered call) means none was taken: the shim completes
//! them itself as never-ran.

use alloc::boxed::Box;
use core::sync::atomic::Ordering;

use crate::backend::{Device, Shared};
use crate::device::{fault, interlude, latency, open, pacer, present, probe, sync, tally, timing};
use crate::error::{LineBuf, Outcome, Refusal, TextOut};
use crate::execute::{dof, frame_gen, record, upscale};
use crate::pipeline::{cache, compute_ahead, jobs, layout, library, pipeline, shaders};
use crate::resources::{alias, buffers, copy, growing, images, memory, readback, residency, samplers, transfer};
use crate::toolchain::shaderc::{self, CompileResult};
use crate::toolchain::vma::{VirtualAlloc, VirtualBlock};
use crate::toolchain::Toolchain;
use crate::types::{
    BindlessHandle, BufferDescFfi, BufferId, DeviceCaps, DeviceFeatures, DeviceLocalFfi, Format, ImageDescFfi,
    ImageId, ImageUse, LargestHeapFfi, LatencyTake, NamedEntry, NativeWindow, OpCostFfi, OpenParams,
    PipelineDescFfi, PipelineId, SamplerDescFfi, SamplerId, ShaderId, ShaderKind, SubmitFlags, SubmitPhaseTicks,
    TranslateMs, UploadTotals, VertexAttribFfi, VertexLayoutId, WaitMs, WhenDoneDone,
};

/// Runs a worker call: refuses once close began.
fn worker<R>(dev: &Device, f: impl FnOnce(&Shared) -> Outcome<R>) -> Outcome<R> {
    let sh = dev.shared();
    let _guard = sh.enter_worker().ok_or(Refusal::Closing)?;
    f(sh)
}

// ---- toolchain (static / any thread) ----

/// Loads the toolchain from the install folder; true when the Vulkan loader, shaderc and VMA all loaded.
/// Game thread, once, before `dev_create`.
pub fn tc_init(folder: &str) -> bool {
    let tc = Toolchain::init(folder);
    tc.vulkan.is_some() && tc.shaderc.is_some() && tc.vma.is_some()
}

/// Is the Vulkan loader loaded? Any thread; false before `tc_init`.
pub fn tc_has_loader() -> bool {
    Toolchain::get().is_some_and(|t| t.vulkan.is_some())
}

/// Why a toolchain library was refused (empty when none was, or before `tc_init`). Any thread.
pub fn tc_refusal(out: &mut TextOut<'_>) {
    if let Some(t) = Toolchain::get() {
        t.refusal(out);
    }
}

/// Compiles one stage (any thread); the result is the caller's until `tc_result_free`. `notify` true: a stage
/// no cache holds comes back with `notice_owed` set and uncompiled, so the shim can put its notice up and call
/// again with `notify` false.
pub fn tc_compile(source: &str, name: &str, kind: ShaderKind, notify: bool) -> Box<CompileResult> {
    Box::new(if notify { shaderc::compile_noticed(source, name, kind) } else { shaderc::compile(source, name, kind, false) })
}

/// The cached module without compiling, or `None` on a miss (any thread).
pub fn tc_try_cached(source: &str, kind: ShaderKind) -> Option<Box<CompileResult>> {
    shaderc::try_cached(source, kind).map(|spirv| Box::new(CompileResult::ok(spirv)))
}

/// Which stages of a batch `tc_precompile` would compile (`missed`, one flag per stage), making disk hits
/// resident; returns how many (any thread).
pub fn tc_precompile_misses(stages: &[(&str, &str, ShaderKind)], missed: &mut [bool]) -> u32 {
    shaderc::precompile_misses(stages, missed)
}

/// Precompiles a batch into the resident cache (any thread). Returns how many
/// were compiled fresh.
pub fn tc_precompile(stages: &[(&str, &str, ShaderKind)]) -> u32 {
    shaderc::precompile(stages)
}

/// Names the SPIR-V cache folder, sweeping it of stale modules once when it changes.
/// False before `tc_init`. Any thread; the shim calls it right after `tc_init`, before the first compile.
pub fn tc_set_cache_dir(dir: &str) -> bool {
    shaderc::set_cache_dir(dir)
}

/// Moves the damaged-cache-file names not yet reported into `out`, one per line; the bytes written, 0 when
/// none is left. Any thread.
pub fn tc_take_cache_damage(out: &mut [u8]) -> usize {
    shaderc::take_damage(out)
}

/// Owes the shim's notice for compiles about to run on a thread that cannot put it up. Any thread.
pub fn tc_owe_notice() {
    shaderc::owe_notice();
}

/// Notices owed by compiles that ran shaderc without asking first, cleared by the read. Any thread.
pub fn tc_take_notices() -> u32 {
    shaderc::take_notices()
}

/// The on-disk path of this stage's cached module (nothing when no folder is set). Any thread.
pub fn tc_cache_path(source: &str, kind: ShaderKind, out: &mut TextOut<'_>) {
    shaderc::cache_path(source, kind, out);
}

/// Stages shaderc compiled fresh since start (any thread).
pub fn tc_fresh_compiles() -> u32 {
    Toolchain::get().map_or(0, |t| t.fresh.load(Ordering::Relaxed))
}

/// A VMA virtual block over `size` units (any thread; the block is then used by one thread at a time). Needs
/// only `tc_init` (VMA's virtual-block functions take no device), so it works before any device exists.
pub fn tc_vblock_create(size: u64) -> Option<Box<VirtualBlock>> {
    VirtualBlock::create(size).map(Box::new)
}

/// Places `size` units at `align`: `(allocation handle, offset)`, the handle non-zero.
pub fn tc_vblock_alloc(block: &mut VirtualBlock, size: u64, align: u64, min_memory: bool) -> Option<(u64, u64)> {
    block.allocate(size, align, min_memory).map(|(a, off)| (a.0.as_ptr() as u64, off))
}

/// Gives a placement back; `handle` 0 is ignored. Precondition: it came from this block, freed once.
pub fn tc_vblock_free(block: &mut VirtualBlock, handle: u64) {
    if let Some(p) = core::ptr::NonNull::new(handle as usize as *mut core::ffi::c_void) {
        block.free(VirtualAlloc(p));
    }
}

/// Units the block's live placements occupy.
pub fn tc_vblock_used(block: &VirtualBlock) -> u64 {
    block.used()
}

/// Destroys the block.
pub fn tc_vblock_destroy(block: Box<VirtualBlock>) {
    (*block).destroy();
}

// ---- device (static probe, create/close/destroy, queries) ----

/// Opens the device (game thread; that thread becomes the device's game thread). `why` gets the refusal.
/// Precondition: `params.pipeline_dir` is null or valid for its length for the call ([`OpenParams::pipeline_dir`]).
pub fn dev_create(params: &OpenParams, why: &mut LineBuf) -> Outcome<Box<Device>> {
    Device::create(params, why)
}

/// Stops the device (game thread; idempotent). See [`Device::close`].
pub fn dev_close(dev: &Device) -> Outcome<()> {
    dev.close()
}

/// Frees the device (game thread). See [`Device::destroy`].
pub fn dev_destroy(dev: Box<Device>) -> Result<u32, (Box<Device>, Refusal)> {
    Device::destroy(dev)
}

/// Probes for a usable GPU without opening a device; `why` names the refusal. Static;
/// game thread before `dev_create` (it runs a throwaway instance).
pub fn dev_probe(why: &mut LineBuf) -> Outcome<()> {
    probe::probe(why)
}

/// The probed vendor's name, or "Vulkan vendor 0x...." for an id with no name ("" before any probe). Static.
pub fn dev_probed_vendor(out: &mut TextOut<'_>) {
    if let Some(p) = probe::probed() {
        probe::write_vendor(p.vendor_id, out);
    }
}

/// The opened device's active path ("dynblend=.., gpl=.., device_fault=.., queues=N, fp16=.."), with `dynblend` and
/// `gpl` as the knobs stand now rather than as they stood at open (game).
pub fn dev_active_path(dev: &Device, out: &mut TextOut<'_>) -> Outcome<()> {
    dev.game("active_path", |sh, b| {
        // a knob turned off reads "off" even on a device that could; one turned on where the device cannot
        // reads "unavail"
        let (dyn_blend, gpl) = (b.pipe.options.dynamic_blend_on, b.pipe.options.libraries_on);
        let mut asked = sh.gpu.props.asked;
        asked.dyn_blend = u8::from(dyn_blend);
        asked.gpl = u8::from(gpl);
        let mut f = sh.gpu.features;
        f.dynamic_blend_capable &= u8::from(dyn_blend);
        f.libraries_capable &= u8::from(gpl);
        open::write_active_path_of(&f, &asked, out);
        Ok(())
    })
}

/// The probed device's name. Static.
pub fn dev_probed_device(out: &mut TextOut<'_>) {
    use core::fmt::Write;
    if let Some(p) = probe::probed() {
        let _ = out.write_str(p.name.as_str());
    }
}

/// The probed driver summary. Static.
pub fn dev_probed_driver(out: &mut TextOut<'_>) {
    use core::fmt::Write;
    if let Some(p) = probe::probed() {
        let _ = out.write_str(p.driver.as_str());
    }
}

/// The probed device's kind (3 discrete, 2 integrated, 1 virtual, 0 anything else) and its own memory in bytes, or
/// `None` before any probe. Static.
pub fn dev_probed_class() -> Option<(u8, u64)> {
    probe::probed().map(|p| (p.kind, p.local_bytes))
}

/// The limits (any).
pub fn dev_caps(dev: &Device) -> DeviceCaps {
    dev.shared().gpu.caps
}

/// The features (any).
pub fn dev_features(dev: &Device) -> DeviceFeatures {
    dev.shared().gpu.features
}

/// The bindless texture array's seat count, set once at open (any). The shim's shader front end guards a
/// texture index with it.
pub fn dev_bindless_cap(dev: &Device) -> u32 {
    dev.shared().jobs.lock().bindless_cap
}

/// Does the physical device offer extension `name` (any)?
pub fn dev_offers(dev: &Device, name: &[u8]) -> bool {
    probe::offers(&dev.shared().gpu.props, name)
}

/// Why mesh shaders are off (game).
pub fn dev_mesh_refusal(dev: &Device, out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("mesh_refusal", |_, b| Ok(probe::mesh_refusal(&b.dev.probe, out)))
}

/// Refusals so far (game, closed ok).
pub fn dev_faults(dev: &Device) -> Outcome<u64> {
    dev.game_closed("faults", |_, b| Ok(b.faults.count()))
}

/// The last logged refusal's text (game, closed ok).
pub fn dev_last_fault(dev: &Device, out: &mut TextOut<'_>) -> Outcome<()> {
    use core::fmt::Write;
    dev.game_closed("last_fault", |_, b| {
        let _ = out.write_str(b.faults.last_text());
        Ok(())
    })
}

/// Was the last refusal for want of memory (game, closed ok)?
pub fn dev_last_refusal_was_room(dev: &Device) -> Outcome<bool> {
    dev.game_closed("last_refusal_was_room", |_, b| Ok(b.faults.last_was_room()))
}

/// The last GPU breadcrumb's name (worker: close unmaps the crumb only after every such call has left; once
/// close began there is no crumb to read and the name is the empty one).
pub fn dev_last_gpu_crumb(dev: &Device, out: &mut TextOut<'_>) {
    let sh = dev.shared();
    let id = sh.enter_worker().map_or(0, |_inside| sh.crumb.last());
    fault::crumb_name(sh, id, out);
}

/// The feature line (game).
pub fn dev_feature_line(dev: &Device, out: &mut TextOut<'_>) -> Outcome<()> {
    dev.game("feature_line", |sh, b| {
        tally::feature_line(sh, b, out);
        Ok(())
    })
}

/// Is the loading-screen hold on (game)?
pub fn dev_under_hold(dev: &Device) -> Outcome<bool> {
    dev.game("under_hold", |_, b| Ok(sync::under_hold(b)))
}

/// Sets the loading-screen hold (game, every frame).
pub fn dev_set_under_hold(dev: &Device, on: bool) -> Outcome<()> {
    dev.game("set_under_hold", |_, b| {
        tally::set_under_hold(b, on);
        Ok(())
    })
}

/// The pipeline period line (game).
pub fn dev_pipeline_period(dev: &Device, out: &mut TextOut<'_>) -> Outcome<()> {
    dev.game("pipeline_period", |sh, b| {
        jobs::period_line(sh, b, out);
        Ok(())
    })
}

/// Ends the alias frame (game).
pub fn dev_end_alias_frame(dev: &Device) -> Outcome<()> {
    dev.game("end_alias_frame", |sh, b| {
        alias::end_frame(sh, b);
        Ok(())
    })
}

// ---- buffers (game) ----

/// Creates a buffer; `NoRoom` follows the no-room protocol (`crate::resources`).
pub fn buf_create(dev: &Device, desc: &BufferDescFfi, label: &str, last_try: bool) -> Outcome<BufferId> {
    dev.game("buf_create", |sh, b| buffers::create(sh, b, desc, label, last_try))
}

/// A readback buffer of `want` bytes or the largest half of it, down to `least`, that has room, with its size.
pub fn buf_create_readback(dev: &Device, want: i64, least: i64, label: &str) -> Outcome<(BufferId, i64)> {
    dev.game("buf_create_readback", |sh, b| buffers::create_readback(sh, b, want, least, label))
}

/// A buffer that may grow to `desc.bytes` and has no memory yet; `Unsupported` where the device has no such buffers.
pub fn buf_reserve(dev: &Device, desc: &BufferDescFfi, label: &str) -> Outcome<BufferId> {
    dev.game("buf_reserve", |sh, b| growing::reserve(sh, b, desc, label))
}

/// Memory for the first `bytes` of a growing buffer: the bytes backed now. `NoRoom` as buffers, what was found kept.
pub fn buf_back(dev: &Device, id: BufferId, bytes: i64, last_try: bool) -> Outcome<i64> {
    dev.game("buf_back", |sh, b| growing::back(sh, b, id, bytes, last_try))
}

/// The bytes a buffer has memory for; 0 for a stale id.
pub fn buf_backed(dev: &Device, id: BufferId) -> Outcome<i64> {
    dev.game("buf_backed", |_, b| Ok(growing::backed(b, id)))
}

/// Destroys a buffer.
pub fn buf_destroy(dev: &Device, id: BufferId) -> Outcome<()> {
    dev.game("buf_destroy", |sh, b| buffers::destroy(sh, b, id))
}

/// The live buffer's `VkBuffer` handle as a key for [`buf_alive`]; 0 for a stale id (game; self-checks only).
pub fn buf_key(dev: &Device, id: BufferId) -> Outcome<u64> {
    dev.game("buf_key", |_, b| Ok(b.res.buffers.get(id.0).map_or(0, |v| ash::vk::Handle::as_raw(v.buffer))))
}

/// Does the `VkBuffer` behind `key` (from [`buf_key`]) still exist, live or destroyed and waiting for the GPU to
/// pass it? Retires what has completed first, so a buffer whose last use finished reads false (game; the frame
/// hold self-check's oracle). A key is only good until the driver hands the
/// same handle value to a new buffer, so the check asks right after the waits it is about.
pub fn buf_alive(dev: &Device, key: u64) -> Outcome<bool> {
    use crate::resources::retire::Dead;
    dev.game("buf_alive", |sh, b| {
        if key == 0 {
            return Ok(false);
        }
        sync::refresh(sh, b);
        let h = <ash::vk::Buffer as ash::vk::Handle>::from_raw(key);
        let live = b.res.buffers.slots.iter().flatten().any(|v| v.buffer == h);
        let dying = b.res.retire.lanes.iter().flatten().any(|(_, d)| matches!(d, Dead::Buffer(x, _) if *x == h));
        Ok(live || dying)
    })
}

/// Uploads into a buffer at `offset`.
pub fn buf_upload(dev: &Device, id: BufferId, offset: i64, bytes: &[u8]) -> Outcome<()> {
    dev.game("buf_upload", |sh, b| buffers::upload(sh, b, id, offset, bytes))
}

/// Reads a host-visible buffer.
pub fn buf_read_mapped(dev: &Device, id: BufferId, offset: i64, dst: &mut [u8]) -> Outcome<()> {
    dev.game("buf_read_mapped", |sh, b| readback::read_mapped(sh, b, id, offset, dst))
}

/// Is the buffer in system RAM?
pub fn buf_in_system_ram(dev: &Device, id: BufferId) -> Outcome<bool> {
    dev.game("buf_in_system_ram", |sh, b| Ok(residency::buffer_in_system_ram(sh, b, id)))
}

// ---- images (game unless noted) ----

/// Creates an image (in alias group `alias` when non-empty); `NoRoom` as buffers.
pub fn img_create(dev: &Device, desc: &ImageDescFfi, label: &str, alias: &str, last_try: bool) -> Outcome<ImageId> {
    dev.game("img_create", |sh, b| images::create(sh, b, desc, label, alias, last_try))
}

/// Destroys an image.
pub fn img_destroy(dev: &Device, id: ImageId) -> Outcome<()> {
    dev.game("img_destroy", |sh, b| images::destroy(sh, b, id))
}

/// Destroys an image now (eviction).
pub fn img_destroy_now(dev: &Device, id: ImageId, h: BindlessHandle) -> Outcome<()> {
    dev.game("img_destroy_now", |sh, b| images::destroy_now(sh, b, id, h))
}

/// The image's descriptor, with its label written to `label` and its alias group's name to `alias` (nothing for
/// an image with its own memory); the flag is true for an alias-group member. The shim's `DescOf` reads the label and
/// alias back from here rather than keeping a second table of what it created.
pub fn img_desc(dev: &Device, id: ImageId, label: &mut TextOut<'_>, alias: &mut TextOut<'_>) -> Outcome<(ImageDescFfi, bool)> {
    use core::fmt::Write;
    dev.game("img_desc", |_, b| {
        let desc = images::desc(b, id)?;
        let Some(img) = b.res.images.get(id.0) else { return Err(Refusal::Stale) };
        let _ = label.write_str(&img.label);
        let aliased = match img.backing {
            images::Backing::Alias { group, .. } => {
                if let Some(g) = b.res.alias.groups.get(group as usize) {
                    let _ = alias.write_str(&g.name);
                }
                true
            }
            images::Backing::Own(_) | images::Backing::Swapchain => false,
        };
        Ok((desc, aliased))
    })
}

/// Uploads one mip of one layer.
pub fn img_upload(dev: &Device, id: ImageId, mip: i32, layer: i32, bytes: &[u8]) -> Outcome<()> {
    dev.game("img_upload", |sh, b| images::upload(sh, b, id, mip, layer, bytes))
}

/// Uploads a rectangle of mip 0.
pub fn img_upload_region(
    dev: &Device,
    id: ImageId,
    layer: i32,
    rect: [i32; 4],
    row_texels: i32,
    bytes: &[u8],
) -> Outcome<()> {
    dev.game("img_upload_region", |sh, b| images::upload_region(sh, b, id, layer, rect, row_texels, bytes))
}

/// Generates mips from mip 0.
pub fn img_generate_mips(dev: &Device, id: ImageId) -> Outcome<()> {
    dev.game("img_generate_mips", |sh, b| images::generate_mips(sh, b, id))
}

/// Why this format cannot serve this use on the device (any); false when it can. `unneeded` is the Vulkan format
/// features the caller's image asks of no format though its use stands for them (a target
/// nothing filters or blends into).
pub fn img_format_missing(dev: &Device, fmt: Format, usage: ImageUse, unneeded: u32, out: &mut TextOut<'_>) -> bool {
    images::format_missing(dev.shared(), fmt, usage, ash::vk::FormatFeatureFlags::from_raw(unneeded), out)
}

/// Is the image in system RAM?
pub fn img_in_system_ram(dev: &Device, id: ImageId) -> Outcome<bool> {
    dev.game("img_in_system_ram", |sh, b| Ok(residency::image_in_system_ram(sh, b, id)))
}

/// How often the image moved.
pub fn img_moves(dev: &Device, id: ImageId) -> Outcome<i32> {
    dev.game("img_moves", |_, b| Ok(residency::moves(b, id)))
}

/// The height to flip at (0: no flip).
pub fn img_flip_height(dev: &Device, id: ImageId) -> Outcome<i32> {
    dev.game("img_flip_height", |_, b| Ok(images::flip_height(b, id)))
}

/// A bindless slot for image + sampler.
pub fn img_bindless(dev: &Device, image: ImageId, sampler: SamplerId) -> Outcome<BindlessHandle> {
    dev.game("img_bindless", |sh, b| images::bindless(sh, b, image, sampler))
}

/// Frees a bindless slot behind its last use.
pub fn img_unbind(dev: &Device, h: BindlessHandle) -> Outcome<()> {
    dev.game("img_unbind", |sh, b| images::unbind(sh, b, h))
}

// ---- samplers (game) ----

/// Creates a sampler.
pub fn smp_create(dev: &Device, desc: &SamplerDescFfi) -> Outcome<SamplerId> {
    dev.game("smp_create", |sh, b| samplers::create(sh, b, desc))
}

/// Destroys a sampler.
pub fn smp_destroy(dev: &Device, id: SamplerId) -> Outcome<()> {
    dev.game("smp_destroy", |sh, b| samplers::destroy(sh, b, id))
}

// ---- shaders and vertex layouts (game) ----

/// Creates a shader from SPIR-V.
pub fn shd_create_spirv(dev: &Device, spirv: &[u8], kind: ShaderKind, label: &str) -> Outcome<ShaderId> {
    dev.game("shd_create_spirv", |sh, b| shaders::create_spirv(sh, b, spirv, kind, label))
}

/// Destroys a shader.
pub fn shd_destroy(dev: &Device, id: ShaderId) -> Outcome<()> {
    dev.game("shd_destroy", |sh, b| shaders::destroy(sh, b, id))
}

/// Shaders alive.
pub fn shd_live(dev: &Device) -> Outcome<usize> {
    dev.game("shd_live", |_, b| Ok(b.pipe.shaders.len()))
}

/// Creates a vertex layout: one stream of `stride` bytes per vertex.
pub fn vtx_create(dev: &Device, stride: i32, attribs: &[VertexAttribFfi]) -> Outcome<VertexLayoutId> {
    dev.game("vtx_create", |_, b| layout::create_vertex_layout(b, stride, attribs))
}

// ---- pipelines ----

/// Creates a graphics pipeline (game).
pub fn pipe_create(dev: &Device, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
    dev.game("pipe_create", |sh, b| pipeline::create(sh, b, desc, label))
}

/// Creates a pipeline or queues its link (`NotYet`), or says that one refused is tried again (`Later`) (game).
pub fn pipe_create_async(dev: &Device, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
    dev.game("pipe_create_async", |sh, b| pipeline::create_async(sh, b, desc, label))
}

/// Destroys a pipeline (game).
pub fn pipe_destroy(dev: &Device, id: PipelineId) -> Outcome<()> {
    dev.game("pipe_destroy", |sh, b| pipeline::destroy(sh, b, id))
}

/// Creates a compute pipeline from SPIR-V (game).
pub fn pipe_create_compute_spirv(dev: &Device, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
    dev.game("pipe_create_compute_spirv", |sh, b| pipeline::create_compute_spirv(sh, b, spirv, label))
}

/// Creates a compute pipeline from SPIR-V once a worker has built it, or answers as [`pipe_create_async`] does (game). A
/// refusal that stands is told once: the same code asked for again is built again.
pub fn pipe_create_compute_ahead(dev: &Device, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
    dev.game("pipe_create_compute_ahead", |sh, b| compute_ahead::create(sh, b, spirv, label))
}

/// Is the pipeline an optimised link (game)?
pub fn pipe_optimised(dev: &Device, id: PipelineId) -> Outcome<bool> {
    dev.game("pipe_optimised", |_, b| Ok(library::optimised(b, id)))
}

/// Library parts the pipeline holds (game).
pub fn pipe_libraries_held_by(dev: &Device, id: PipelineId) -> Outcome<i32> {
    dev.game("pipe_libraries_held_by", |_, b| Ok(library::held_by(b, id)))
}

/// Library parts alive (game).
pub fn pipe_libraries_alive(dev: &Device) -> Outcome<i32> {
    dev.game("pipe_libraries_alive", |_, b| Ok(library::alive(b)))
}

/// Switches pipeline libraries for pipelines made from now (game).
pub fn pipe_set_libraries(dev: &Device, on: bool) -> Outcome<()> {
    dev.game("pipe_set_libraries", |_, b| {
        b.pipe.options.libraries_on = on;
        Ok(())
    })
}

/// Are libraries on and usable (game)?
pub fn pipe_libraries(dev: &Device) -> Outcome<bool> {
    dev.game("pipe_libraries", |_, b| Ok(b.pipe.options.libraries_on && b.pipe.library.capable))
}

/// Swaps finished optimised links in (game); returns how many.
pub fn pipe_swap_optimised(dev: &Device) -> Outcome<u32> {
    dev.game("pipe_swap_optimised", |sh, b| library::swap_optimised(sh, b))
}

/// Switches dynamic blend (game).
pub fn pipe_set_dynamic_blend(dev: &Device, on: bool) -> Outcome<()> {
    dev.game("pipe_set_dynamic_blend", |_, b| {
        b.pipe.options.dynamic_blend_on = on;
        Ok(())
    })
}

/// Is dynamic blend on and usable (game)?
pub fn pipe_dynamic_blend(dev: &Device) -> Outcome<bool> {
    dev.game("pipe_dynamic_blend", |sh, b| Ok(pipeline::dynamic_blend(sh, b)))
}

/// Switches the shader-viz specialization (game): pipelines made from now take it, and those already made are
/// re-specialized with it now (`pipeline::set_shader_viz`).
pub fn pipe_set_shader_viz(dev: &Device, on: bool) -> Outcome<()> {
    dev.game("pipe_set_shader_viz", |sh, b| {
        pipeline::set_shader_viz(sh, b, on);
        Ok(())
    })
}

/// The pipeline path line (static).
pub fn pipe_path_line(libraries: bool, out: &mut TextOut<'_>) {
    pipeline::path_line(libraries, out)
}

/// Was the pipeline cache seeded from disk (game)?
pub fn pipe_cache_seeded(dev: &Device) -> Outcome<bool> {
    dev.game("pipe_cache_seeded", |_, b| Ok(b.pipe.cache.seeded))
}

/// Snapshots the pipeline cache for a save (game); false when unchanged.
pub fn pipe_cache_save_begin(dev: &Device) -> Outcome<bool> {
    dev.game("pipe_cache_save_begin", |sh, b| cache::save_begin(sh, b))
}

/// Merges the workers' caches into the snapshot and writes it (worker).
pub fn pipe_cache_save_run(dev: &Device) -> Outcome<bool> {
    worker(dev, cache::save_run)
}

/// Runs one queued job, or the worker cache's fill before the first; false when none was queued. Any number of workers may
/// call it at once.
pub fn pipe_job_run(dev: &Device) -> Outcome<bool> {
    worker(dev, jobs::run_one)
}

/// Jobs queued or running for those workers (any).
pub fn pipe_jobs_pending(dev: &Device) -> u32 {
    jobs::pending(dev.shared())
}

/// Starts a warm-compute batch. Game thread only (refused `OffThread` elsewhere).
/// `NotYet` while an earlier batch is unmerged.
pub fn pipe_warm_compute_begin(dev: &Device, spirvs: &[&[u8]]) -> Outcome<()> {
    dev.game("pipe_warm_compute_begin", |sh, b| jobs::warm_compute_begin(sh, b, spirvs))
}

/// Builds one pipeline of the warm-compute batch; false when none is left to take (or none was begun). Any
/// number of workers may call it at once, each taking the next blob under the jobs lock, so a worker loops on it
/// until false.
pub fn pipe_warm_compute_run(dev: &Device) -> Outcome<bool> {
    worker(dev, jobs::warm_compute_run)
}

/// Files a finished warm-compute batch's pipelines and leaves its cache for the next save to merge (game).
pub fn pipe_warm_compute_merge(dev: &Device) -> Outcome<bool> {
    dev.game("pipe_warm_compute_merge", |sh, b| jobs::warm_compute_merge(sh, b))
}

// ---- execution and sync (game; the token calls run on a closed device too, to complete their tokens) ----

/// Records and submits one list; see the module docs for `taken`. `bytes` `None` (unreadable) and unknown
/// `flags` bits refuse with `BadArg` after taking the tokens.
pub fn exec_submit(dev: &Device, bytes: Option<&[u8]>, name: &str, tokens: &[u32], flags: u32) -> (Outcome<u64>, bool) {
    let mut taken = false;
    let r = dev.game_closed("exec_submit", |sh, b| {
        taken = true;
        let Some(flags) = SubmitFlags::from_bits(flags) else {
            b.dev.sync.ledger.refuse(tokens);
            return Err(Refusal::BadArg);
        };
        let Some(bytes) = bytes else {
            b.dev.sync.ledger.refuse(tokens);
            return Err(Refusal::BadArg);
        };
        if b.closed || sh.is_lost() {
            b.dev.sync.ledger.refuse(tokens);
            return Err(if b.closed { Refusal::Closing } else { Refusal::DeviceLost });
        }
        record::submit(sh, b, bytes, name, tokens, flags)
    });
    (r, taken)
}

/// Holds a list for the present; `taken` as [`exec_submit`].
pub fn exec_hold_for_present(dev: &Device, bytes: Option<&[u8]>, tokens: &[u32]) -> (Outcome<bool>, bool) {
    let mut taken = false;
    let r = dev.game_closed("exec_hold_for_present", |sh, b| {
        taken = true;
        match bytes {
            Some(bytes) if !b.closed && !sh.is_lost() => record::hold_for_present(sh, b, bytes, tokens),
            _ => {
                b.dev.sync.ledger.refuse(tokens);
                Err(closed_or(b.closed, sh, Refusal::BadArg))
            }
        }
    });
    (r, taken)
}

/// Appends to the held list or submits; `taken` as [`exec_submit`].
pub fn exec_hold_or_append(dev: &Device, bytes: Option<&[u8]>, tokens: &[u32]) -> (Outcome<()>, bool) {
    let mut taken = false;
    let r = dev.game_closed("exec_hold_or_append", |sh, b| {
        taken = true;
        match bytes {
            Some(bytes) if !b.closed && !sh.is_lost() => record::hold_or_append(sh, b, bytes, tokens),
            _ => {
                b.dev.sync.ledger.refuse(tokens);
                Err(closed_or(b.closed, sh, Refusal::BadArg))
            }
        }
    });
    (r, taken)
}

/// The refusal for a token call that cannot run: closed, else lost, else `otherwise`.
fn closed_or(closed: bool, sh: &Shared, otherwise: Refusal) -> Refusal {
    if closed {
        Refusal::Closing
    } else if sh.is_lost() {
        Refusal::DeviceLost
    } else {
        otherwise
    }
}

/// Completes `token` once the graphics timeline passes `stamp`; `taken` as
/// [`exec_submit`]. A stamp already passed completes at the next drain.
pub fn exec_when_passed(dev: &Device, stamp: u64, token: u32) -> (Outcome<()>, bool) {
    let mut taken = false;
    let r = dev.game_closed("exec_when_passed", |sh, b| {
        taken = true;
        if b.closed || sh.is_lost() {
            b.dev.sync.ledger.refuse(&[token]);
            return Err(closed_or(b.closed, sh, Refusal::BadArg));
        }
        b.dev.sync.ledger.at_stamp(sync::Lane::Graphics, stamp, token);
        Ok(())
    });
    (r, taken)
}

/// Moves completed WhenDone tokens into `out` (refreshing the timelines first while open); returns how many.
/// Tokens left over stay for the next drain (game, closed ok).
pub fn exec_when_done_drain(dev: &Device, out: &mut [WhenDoneDone]) -> Outcome<usize> {
    dev.game_closed("exec_when_done_drain", |sh, b| {
        if !b.closed {
            sync::refresh(sh, b);
        }
        Ok(b.dev.sync.ledger.drain(out))
    })
}

/// Reads a buffer back after the GPU wrote it (waits that write).
pub fn exec_read_back(dev: &Device, id: BufferId, dst: &mut [u8]) -> Outcome<()> {
    dev.game("exec_read_back", |sh, b| readback::read_back(sh, b, id, dst))
}

/// Waits for everything submitted.
pub fn exec_wait_submitted(dev: &Device) -> Outcome<()> {
    dev.game("exec_wait_submitted", |sh, b| sync::wait_submitted(sh, b))
}

/// Waits for the frames in flight.
pub fn exec_finish_in_flight(dev: &Device) -> Outcome<()> {
    dev.game("exec_finish_in_flight", |sh, b| sync::finish_in_flight(sh, b))
}

/// Waits until the graphics timeline reaches `value`, queueing the held list first when `value` is past what was
/// submitted.
pub fn exec_wait_for(dev: &Device, value: u64) -> Outcome<()> {
    dev.game("exec_wait_for", |sh, b| sync::wait_for(sh, b, value))
}

/// Graphics submits so far: the timeline value the last one signals.
pub fn exec_submits(dev: &Device) -> Outcome<u64> {
    dev.game("exec_submits", |_, b| Ok(sync::submits(b, sync::Lane::Graphics)))
}

/// The graphics timeline value a resource freed now can be reused after: wait for (or poll past) it before
/// reusing what was freed.
pub fn exec_free_stamp(dev: &Device) -> Outcome<u64> {
    dev.game("exec_free_stamp", |_, b| Ok(sync::free_stamp(b)))
}

/// Begins a frame.
pub fn exec_frame_begin(dev: &Device) -> Outcome<()> {
    dev.game("exec_frame_begin", |sh, b| sync::frame_begin(sh, b))
}

/// Ends a frame.
pub fn exec_frame_end(dev: &Device, submitted: bool) -> Outcome<()> {
    dev.game("exec_frame_end", |sh, b| sync::frame_end(sh, b, submitted))
}

// ---- swapchain (game) ----

/// Presents. `unpresentable`: the game has a window the shim found no handles for (it passes a zero `window`),
/// which refuses a frame that drew where having no window at all withholds it. `keep_pairs`: frame generation is on, so
/// the window keeps the images its pairs need.
/// True when a refused pipeline was queued to be built again since the last one: the shim wakes its worker, as what
/// asked for the pipeline may not.
pub fn swap_present(
    dev: &Device,
    interval: i32,
    low_latency: bool,
    window: &NativeWindow,
    unpresentable: bool,
    keep_pairs: bool,
) -> Outcome<bool> {
    dev.game("swap_present", |sh, b| {
        present::present(sh, b, interval, low_latency, window, unpresentable, keep_pairs)?;
        Ok(b.pipe.refused.take_queued())
    })
}

/// Why a surface whose images support `usage` (`VkImageUsageFlags` bits) cannot take the present; false when it
/// can (static).
pub fn swap_surface_refusal(usage: u32, out: &mut TextOut<'_>) -> bool {
    use core::fmt::Write;
    match present::surface_refusal(ash::vk::ImageUsageFlags::from_raw(usage)) {
        Some(why) => {
            let _ = out.write_str(why);
            true
        }
        None => false,
    }
}

/// The thread that goes on with a waiting picture runs, started and given what it needs on the first ask (game).
pub fn swap_interlude_ready(dev: &Device) -> Outcome<bool> {
    dev.game("swap_interlude_ready", |sh, b| Ok(interlude::ready(sh, b)))
}

/// The frame being drawn shows `look` on the whole screen: once it is presented the thread goes on with it whenever the
/// next frame is long in coming (game).
pub fn swap_interlude_show(dev: &Device, look: &interlude::Look<'_>) -> Outcome<()> {
    dev.game("swap_interlude_show", |_, b| {
        interlude::show(b, look);
        Ok(())
    })
}

/// Marks the swapchain for a new size.
pub fn swap_resize(dev: &Device, w: i32, h: i32) -> Outcome<()> {
    dev.game("swap_resize", |sh, b| present::resize(sh, b, w, h))
}

/// Releases the window.
pub fn swap_release_window(dev: &Device) -> Outcome<()> {
    dev.game("swap_release_window", |sh, b| present::release_window(sh, b))
}

/// Presents so far.
pub fn swap_presents(dev: &Device) -> Outcome<u64> {
    dev.game("swap_presents", |_, b| Ok(b.dev.swap.presents))
}

/// The screen image for this frame.
pub fn swap_screen(dev: &Device) -> Outcome<ImageId> {
    dev.game("swap_screen", |sh, b| present::screen(sh, b))
}

/// The screen image already acquired (null when none).
pub fn swap_screen_now(dev: &Device) -> Outcome<ImageId> {
    dev.game("swap_screen_now", |_, b| Ok(b.dev.swap.screen_now))
}

/// The screen format.
pub fn swap_screen_format(dev: &Device) -> Outcome<Format> {
    dev.game("swap_screen_format", |_, b| Ok(b.dev.swap.screen_format))
}

/// The drawable size.
pub fn swap_frame_size(dev: &Device) -> Outcome<(i32, i32)> {
    dev.game("swap_frame_size", |_, b| Ok(present::frame_size(b)))
}

/// Is there a screen?
pub fn swap_has_screen(dev: &Device) -> Outcome<bool> {
    dev.game("swap_has_screen", |_, b| Ok(present::has_screen(b)))
}

// ---- latency (game) ----

/// Marks the render submit start; `low_latency` is the knob as it stands this frame (off: no marker).
pub fn lat_begin_render_submit(dev: &Device, low_latency: bool) -> Outcome<()> {
    dev.game("lat_begin_render_submit", |sh, b| {
        latency::begin_render_submit_with(sh, b, low_latency);
        Ok(())
    })
}

/// The latency sleep; returns ms slept. `low_latency` as [`lat_begin_render_submit`] (off: no sleep).
pub fn lat_sleep(dev: &Device, low_latency: bool) -> Outcome<f64> {
    dev.game("lat_sleep", |sh, b| latency::sleep_with(sh, b, low_latency))
}

/// Latency timings since the last take.
pub fn lat_take(dev: &Device) -> Outcome<LatencyTake> {
    dev.game("lat_take", |sh, b| Ok(latency::take(sh, b)))
}

/// The latency mechanism in use.
pub fn lat_kind(dev: &Device) -> Outcome<latency::LatencyKind> {
    dev.game("lat_kind", |_, b| Ok(latency::kind(b)))
}

/// Whether the latency sleep timeline semaphore exists. A self-check oracle.
pub fn lat_has_sleep_sem(dev: &Device) -> Outcome<bool> {
    dev.game("lat_has_sleep_sem", |_, b| Ok(b.dev.latency.has_sleep_sem()))
}

/// The latency status line.
pub fn lat_status(dev: &Device, out: &mut TextOut<'_>) -> Outcome<()> {
    dev.game("lat_status", |_, b| {
        latency::status(b, out);
        Ok(())
    })
}

// ---- timing (game) ----

/// Wait times since the last take.
pub fn time_take_wait(dev: &Device) -> Outcome<WaitMs> {
    dev.game("time_take_wait", |_, b| Ok(timing::take_wait(b)))
}

/// Translate times since the last take.
pub fn time_take_translate(dev: &Device) -> Outcome<TranslateMs> {
    dev.game("time_take_translate", |_, b| Ok(timing::take_translate(b)))
}

/// Turns frame timing and per-op timing on or off (game, every frame).
pub fn time_set(dev: &Device, frame: bool, ops: bool) -> Outcome<()> {
    dev.game("time_set", |_, b| {
        timing::set_time_frame(b, frame);
        timing::set_time_ops(b, ops);
        Ok(())
    })
}

/// Requests GPU timestamps for the next frame.
pub fn time_frame_timed(dev: &Device) -> Outcome<()> {
    dev.game("time_frame_timed", |sh, b| timing::frame_timed(sh, b))
}

/// GPU ms and frames since the last take.
pub fn time_take_gpu(dev: &Device) -> Outcome<(f64, i32)> {
    dev.game("time_take_gpu", |sh, b| Ok(timing::take_gpu(sh, b)))
}

/// The last submit's CPU ticks.
pub fn time_last_submit_ticks(dev: &Device) -> Outcome<i64> {
    dev.game("time_last_submit_ticks", |_, b| Ok(b.dev.timing.last_submit_ticks))
}

/// The last graphics submit's phase ticks.
pub fn time_phases(dev: &Device) -> Outcome<SubmitPhaseTicks> {
    dev.game("time_phases", |_, b| Ok(b.dev.timing.phases))
}

/// Pass timings since the last take.
pub fn time_take_passes(dev: &Device, out: &mut [NamedEntry], names: &mut [u8]) -> Outcome<usize> {
    dev.game("time_take_passes", |_, b| Ok(timing::take_passes(b, out, names)))
}

/// Upload tops and totals since the last take.
pub fn time_take_uploads(
    dev: &Device,
    out: &mut [NamedEntry],
    names: &mut [u8],
    totals: &mut UploadTotals,
) -> Outcome<usize> {
    dev.game("time_take_uploads", |_, b| Ok(timing::take_uploads(b, out, names, totals)))
}

/// Opcode costs since the last take: `(entries, frames, peak ms)`.
pub fn time_take_ops(dev: &Device, out: &mut [OpCostFfi]) -> Outcome<(usize, i32, f64)> {
    dev.game("time_take_ops", |_, b| Ok(timing::take_ops(b, out)))
}

// ---- memory (game unless noted) ----

/// Live allocations: `(count, bytes)`.
pub fn mem_allocations(dev: &Device) -> Outcome<(i64, i64)> {
    dev.game("mem_allocations", |_, b| Ok(memory::allocations(b)))
}

/// Device-local usage, budget, size and held bytes.
pub fn mem_device_local(dev: &Device) -> Outcome<DeviceLocalFfi> {
    dev.game("mem_device_local", |sh, b| Ok(memory::device_local(sh, b)))
}

/// Device-local `(usage, budget, size)` bytes (asked every frame by the residency
/// pressure check). Already cheap: `memory::device_local` reads VMA's budgets and the heap sizes and walks no
/// allocation, so this is [`mem_device_local`] without the held bytes the frame never reads.
pub fn mem_device_local_budget(dev: &Device) -> Outcome<(i64, i64, i64)> {
    dev.game("mem_device_local_budget", |sh, b| {
        let d = memory::device_local(sh, b);
        Ok((d.usage, d.budget, d.size))
    })
}

/// Device-local heap sizes (any).
pub fn mem_heap_sizes(dev: &Device, out: &mut [i64]) -> usize {
    memory::heap_sizes(dev.shared(), out)
}

/// The largest device-local heap.
pub fn mem_largest_heap(dev: &Device) -> Outcome<LargestHeapFfi> {
    dev.game("mem_largest_heap", |sh, b| Ok(memory::largest_heap(sh, b)))
}

/// Host-visible bytes VMA holds (any).
pub fn mem_host_held(dev: &Device) -> i64 {
    memory::host_held(dev.shared())
}

/// Device-local block bytes (any).
pub fn mem_device_blocks(dev: &Device) -> i64 {
    memory::device_blocks(dev.shared())
}

/// The top `n` owners line.
pub fn mem_owners(dev: &Device, n: i32, out: &mut TextOut<'_>) -> Outcome<()> {
    dev.game("mem_owners", |_, b| {
        memory::owners(b, n, out);
        Ok(())
    })
}

/// The largest allocations.
pub fn mem_largest(dev: &Device, out: &mut [NamedEntry], names: &mut [u8]) -> Outcome<usize> {
    dev.game("mem_largest", |_, b| Ok(memory::largest(b, out, names)))
}

/// Bytes moved to system RAM.
pub fn mem_system_ram_bytes(dev: &Device) -> Outcome<i64> {
    dev.game("mem_system_ram_bytes", |sh, b| Ok(memory::system_ram_bytes(sh, b)))
}

/// Staging: `(blocks, capacity, in flight)`, the blocks and bytes of the graphics and transfer staging rings
/// together.
pub fn mem_staging(dev: &Device) -> Outcome<(i32, i64, i64)> {
    dev.game("mem_staging", |_, b| {
        let blocks = b.res.staging.blocks.len().saturating_add(b.res.transfer.ring.blocks.len());
        let (held, flying) = memory::staging(b);
        Ok((i32::try_from(blocks).unwrap_or(i32::MAX), held, flying))
    })
}

// ---- residency (game) ----

/// Tries to move system-RAM images back.
pub fn res_move_back_check(dev: &Device) -> Outcome<()> {
    dev.game("res_move_back_check", |sh, b| residency::move_back_check(sh, b))
}

/// Did any of `ids` move back since `seen` (updated)?
pub fn res_moved_back(dev: &Device, seen: &mut i32, ids: &[ImageId]) -> Outcome<bool> {
    dev.game("res_moved_back", |_, b| Ok(residency::moved_back(b, seen, ids)))
}

/// Move-back checks so far.
pub fn res_move_back_checks(dev: &Device) -> Outcome<i64> {
    dev.game("res_move_back_checks", |_, b| Ok(b.res.residency.move_back_checks))
}

/// Move-back tries so far.
pub fn res_move_back_tries(dev: &Device) -> Outcome<i32> {
    dev.game("res_move_back_tries", |_, b| Ok(b.res.residency.move_back_tries))
}

/// Bytes the last `NoRoom` refusal wanted.
pub fn res_evict_wanted(dev: &Device) -> Outcome<i64> {
    dev.game("res_evict_wanted", |_, b| Ok(residency::evict_wanted(b)))
}

// ---- async transfer (game unless noted) ----

/// Is there staging room for `bytes`?
pub fn xfer_has_room(dev: &Device, bytes: i64) -> Outcome<bool> {
    dev.game("xfer_has_room", |_, b| Ok(transfer::has_room(b, bytes)))
}

/// Records an async upload.
pub fn xfer_upload(dev: &Device, id: ImageId, mip: i32, layer: i32, bytes: &[u8]) -> Outcome<()> {
    dev.game("xfer_upload", |sh, b| transfer::upload(sh, b, id, mip, layer, bytes))
}

/// Tags the uploads recorded since the last tag.
pub fn xfer_tag(dev: &Device, tag: u32) -> Outcome<()> {
    dev.game("xfer_tag", |_, b| {
        transfer::tag(b, tag);
        Ok(())
    })
}

/// Cancels an image's pending uploads.
pub fn xfer_cancel_image(dev: &Device, id: ImageId) -> Outcome<()> {
    dev.game("xfer_cancel_image", |_, b| {
        transfer::cancel_image(b, id);
        Ok(())
    })
}

/// Submits recorded uploads; refused tags go to `failed`. Returns how many failed.
pub fn xfer_submit(dev: &Device, failed: &mut [u32]) -> Outcome<usize> {
    dev.game("xfer_submit", |sh, b| transfer::submit(sh, b, failed))
}

/// Tags whose uploads completed.
pub fn xfer_poll(dev: &Device, done: &mut [u32]) -> Outcome<usize> {
    dev.game("xfer_poll", |sh, b| Ok(transfer::poll(sh, b, done)))
}

/// Bytes shipped.
pub fn xfer_shipped(dev: &Device) -> Outcome<i64> {
    dev.game("xfer_shipped", |_, b| Ok(b.res.transfer.shipped))
}

/// Batches submitted.
pub fn xfer_batches(dev: &Device) -> Outcome<i64> {
    dev.game("xfer_batches", |_, b| Ok(b.res.transfer.batches))
}

// ---- FidelityFX ----

/// FSR's jitter phase count (static).
pub fn fx_fsr_phase_count(render_w: i32, display_w: i32) -> i32 {
    upscale::phase_count(render_w, display_w)
}

/// Requests an FSR context (game).
pub fn fx_fsr_prewarm_begin(dev: &Device, sizes: [i32; 4]) -> Outcome<()> {
    dev.game("fx_fsr_prewarm_begin", |sh, b| upscale::prewarm_begin(sh, b, sizes))
}

/// Builds the requested FSR context (worker).
pub fn fx_fsr_prewarm_run(dev: &Device) -> Outcome<bool> {
    worker(dev, upscale::prewarm_run)
}

/// Is FSR ready for these sizes (game)?
pub fn fx_fsr_ready(dev: &Device, sizes: [i32; 4], out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("fx_fsr_ready", |sh, b| Ok(upscale::ready(sh, b, sizes, out)))
}

/// Is DoF ready at this size (game)?
pub fn fx_dof_ready(dev: &Device, w: i32, h: i32, out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("fx_dof_ready", |sh, b| Ok(dof::ready(sh, b, w, h, out)))
}

/// Is frame generation ready for these sizes (game)? Asked before the frame takes its screen.
pub fn fx_frame_gen_ready(dev: &Device, sizes: [i32; 4], out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("fx_frame_gen_ready", |sh, b| Ok(frame_gen::ready(sh, b, sizes, out)))
}

/// Generated frames queued for the window so far (game).
pub fn fx_frame_gen_shown(dev: &Device) -> Outcome<u64> {
    dev.game("fx_frame_gen_shown", |_, b| Ok(b.exec.frame_gen.shown))
}

/// Frames generated so far from the depth and motion FSR dilated (game).
pub fn fx_frame_gen_shared(dev: &Device) -> Outcome<u64> {
    dev.game("fx_frame_gen_shared", |_, b| Ok(b.exec.frame_gen.shared))
}

/// What a DoF (`which` false) or FSR (`which` true) context stands at (game; the resize self-checks' oracle):
/// contexts made ready this device's life, whether one is current, whether a refusal holds, and the size it was
/// made for (DoF: `[w, h, 0, 0]`; FSR: `[max w, max h, display w, display h]`).
pub fn fx_state(dev: &Device, fsr: bool) -> Outcome<(u32, bool, bool, [i32; 4])> {
    dev.game("fx_state", |_, b| {
        Ok(if fsr {
            let u = &b.exec.upscale;
            (u.made, !u.context.is_null(), u.refused.is_some(), u.made_for)
        } else {
            let d = &b.exec.dof;
            (d.made, !d.context.is_null(), d.refused.is_some(), [d.size.0, d.size.1, 0, 0])
        })
    })
}

/// Drops the DoF, FSR and frame-generation contexts after `vkDeviceWaitIdle`, as on a fresh device, keeping the made counts and any
/// refusal (game; the resize self-checks' `ForgetUpscalers`, so the goldens after them ask for sizes of their
/// own).
pub fn fx_forget(dev: &Device) -> Outcome<()> {
    dev.game("fx_forget", |sh, b| {
        if sh.is_lost() {
            return Err(Refusal::DeviceLost);
        }
        pacer::drain(b);
        interlude::rest(sh, b);
        // SAFETY: the device is open and this is the game thread, the only one that submits; the pacer has nothing left, and
        // the interlude shows nothing.
        match unsafe { sh.gpu.device.device_wait_idle() } {
            Ok(()) => {}
            Err(ash::vk::Result::ERROR_DEVICE_LOST) => {
                sync::mark_lost(sh, b);
                return Err(Refusal::DeviceLost);
            }
            Err(r) => return Err(b.faults.note(Refusal::Driver, format_args!("ForgetUpscalers: vkDeviceWaitIdle returned {r:?}"))),
        }
        sync::refresh(sh, b);
        dof::forget(sh, b);
        upscale::forget(sh, b);
        frame_gen::forget(sh, b);
        Ok(())
    })
}

/// Why DoF cannot run (static).
pub fn fx_dof_refusal_of(waves: bool, linear_depth: bool, out: &mut TextOut<'_>) -> bool {
    dof::refusal_of(waves, linear_depth, out)
}

// ---- self-checks (game) ----

/// The copy check.
pub fn chk_copy_device(dev: &Device, out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("chk_copy_device", |sh, b| copy::device_check(sh, b, out))
}

/// The tally check.
pub fn chk_tally_device(dev: &Device, out: &mut TextOut<'_>) -> Outcome<bool> {
    dev.game("chk_tally_device", |sh, b| tally::check(sh, b, out))
}

/// Moves one image back for the residency check.
pub fn chk_move_back(dev: &Device, id: ImageId) -> Outcome<bool> {
    dev.game("chk_move_back", |sh, b| residency::move_back_for_check(sh, b, id))
}

/// The tracked layout of an image for the residency check.
pub fn chk_layout(dev: &Device, id: ImageId) -> Outcome<i32> {
    dev.game("chk_layout", |_, b| Ok(residency::layout_for_check(b, id)))
}

/// The frame a present would generate, with no window to show it, for the frame generation check.
pub fn chk_generate(dev: &Device) -> Outcome<ImageId> {
    dev.game("chk_generate", present::generate_unseen)
}
