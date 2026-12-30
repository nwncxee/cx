//! Recording and submitting lists: the submit, every op handler, the copies and readbacks, the depth range, the
//! mip and layer views, the lists held for the present, and the async lane.
//!
//! One submit: take a frame slot on the list's lane, record every command of the list through
//! [`crate::execute::stream::Reader`] into the slot's command buffer with the state cache and the barrier batch
//! (pending uploads first on the graphics lane), end it, and `vkQueueSubmit2` it signalling the lane's timeline.
//! **Any failure after recording began** (a refused command, `vkEndCommandBuffer`, or a failed `vkQueueSubmit2`)
//! undoes every tracked layout change, unwinds the staging ring's unsealed ranges, leaves uploads unsent, and
//! completes the list's WhenDone tokens as never-ran, so a failed submit leaves no layout advanced and no upload
//! marked sent. The whole stream is validated before a slot is taken, so a malformed stream moves no layout.
//!
//! Mip and layer views are cached here, keyed by the image id and its `vk::Image`; a view whose image is gone is
//! retired once the lists that used it have passed.

use alloc::vec::Vec;

use arrayvec::{ArrayString, ArrayVec};
use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_blit_filter_is_linear, vk_clear_depth_layers_valid, vk_copy_buf_range_valid, vk_copy_dst_extent,
    vk_copy_size_mismatch, vk_copy_takes_blit, vk_covers_whole_mip, vk_depth_range_clamp, vk_flip_rows,
    vk_image_region_inside, vk_level_bytes, vk_needs_full_alias_init, ImageRegionCheck, COPY_SIZE_BLOCK_VS_TEXEL,
    COPY_SIZE_DIFF_BLOCKS, COPY_SIZE_OK, REGION_BAD_LAYER, REGION_BAD_MIP, REGION_BAD_SLICE, REGION_OK,
};
use cx_core::graphics::vk::barriers as cb;
use cx_core::graphics::vk::set_cache::BindingKey;
use cx_host::platform::clock::monotonic_ticks;

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::device::sync::{self, GraphicsSubmit, Lane, LANES};
use crate::device::{fault, labels, timing};
use crate::error::Outcome;
use crate::execute::state::{BoundSet, ViewportKey, MAX_DYNAMIC_UBOS};
use crate::execute::stream::{self, Cmd, Reader};
use crate::execute::{barriers, dof, frame_gen, update, upscale};
use crate::pipeline::layout::{IMAGE_FIRST, IMAGE_SLOTS, SAMPLED_SLOTS, STORAGE_FIRST, STORAGE_SLOTS, UNIFORM_FIRST, UNIFORM_SLOTS};
use crate::resources::retire::Dead;
use crate::resources::{images, ResourceState};
use crate::types::{
    AttachmentBlend, BindSetCmd, BlendFactor, BlendOp, BlitImageCmd, BufferBinding, BufferId, BufferUse, ClearDepthCmd,
    ColorAttachment, CompareOp, CopyBufferCmd, CopyImageCmd, CopyToBufferCmd, CullMode, DepthState, DispatchCmd,
    Filter, Format, ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageRegion, ImageUse, IndexType, IndirectCmd,
    LoadOp, MemoryKind, PipelineId, RasterState, Rect, RenderPassCmd, StoreOp, SubmitFlags, SubmitPhaseTicks, MAX_COLORS,
};
use crate::Refusal;

/// The draw stages a graphics bind's buffers are read at (the mesh stages join per device).
const DRAW_STAGES: u64 = cb::STAGE_VERTEX_SHADER | cb::STAGE_GEOMETRY_SHADER | cb::STAGE_FRAGMENT_SHADER;
/// A storage buffer read and written.
const STORAGE_ACCESS: u64 = cb::ACCESS_SHADER_STORAGE_READ | cb::ACCESS_SHADER_STORAGE_WRITE;
/// Bytes between two indexed indirect commands: five words, GL's and Vulkan's layout alike.
const INDEXED_STRIDE: u32 = 20;
/// A `VkDrawIndirectCommand`'s size: four words.
const ARRAYS_STRIDE: u32 = 16;
/// The set the bindless texture array sits at.
const BINDLESS_SET: u32 = crate::toolchain::shaderc::BINDLESS_SET;

/// One frame slot's command recording objects for one lane.
#[derive(Clone, Copy, Debug)]
pub struct SlotCmd {
    pub pool: vk::CommandPool,
    pub cmd: vk::CommandBuffer,
}

/// What a cached view shows: one mip of every layer, or mip 0 of one layer (`index` == layers: all of them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewKind {
    Mip,
    Attach,
}

/// A view made on first ask.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewEntry {
    image: ImageId,
    handle: vk::Image,
    kind: ViewKind,
    index: i32,
    view: vk::ImageView,
    /// The stamp of the last list per lane (graphics, async) that recorded it; 0 none.
    used: [u64; 2],
}

/// Recorder state.
pub struct Recorder {
    /// Per lane, per frame slot.
    pub(crate) slots: [Vec<SlotCmd>; LANES],
    /// A list held for the present's submit: bytes copied into reserved storage.
    pub(crate) held: Vec<u8>,
    pub(crate) held_tokens: Vec<u32>,
    /// The held list was handed over on a timed frame. It is recorded at the present, after the frame's timing
    /// has ended, so the recording reads this and not the latch.
    pub(crate) held_timed: bool,
    /// How many of the held bytes were handed over under the frame's per-command timing; what follows them (the
    /// interface's list) was not.
    held_ops_to: usize,
    /// The list being recorded is timed per command up to this byte.
    ops_to: usize,
    /// A held list was refused, and why. Whatever queued it may have gone on without it (a side submit, a
    /// destroy, a wait), so the present takes this and answers for the frame that was not drawn.
    pub(crate) held_dropped: Option<Refusal>,
    /// Graphics lists recorded a second time after a transient refusal ([`submit`]).
    pub(crate) retried: u32,
    /// The next list's recording is refused with this before its first command, once. Set by the copy device
    /// check alone, which has no other way to make a recording fail and then pass.
    pub(crate) refuse_once: Option<Refusal>,
    pub(crate) recording: bool,
    /// A copy of a stream that did not arrive on a word boundary (capacity kept).
    align: Vec<u64>,
    /// The multi-draw's indirect commands, built before staging (capacity kept, so a draw grows nothing once it
    /// has).
    multi: Vec<u8>,
    /// One bind's descriptor keys (capacity kept).
    keys: Vec<BindingKey>,
    views: Vec<ViewEntry>,
    /// Buffers and images this recording touches (stamped once it reaches the queue).
    touched_bufs: Vec<BufferId>,
    touched_imgs: Vec<ImageId>,
    /// The labels of the images destroyed last, so a refusal can name one a list still holds.
    dead: [DeadName; DEAD_KEPT],
    dead_at: usize,
}

/// Destroyed images whose labels are kept.
const DEAD_KEPT: usize = 32;
/// Bytes of a destroyed image's label that are kept.
const DEAD_LABEL: usize = 64;

/// A destroyed image's id and the start of its label.
#[derive(Clone, Copy, Debug)]
struct DeadName {
    id: u32,
    label: ArrayString<DEAD_LABEL>,
}

impl DeadName {
    const NONE: Self = Self { id: 0, label: ArrayString::new_const() };
}

/// How a refusal names an image id that no longer resolves: the label it was destroyed under while that is
/// still remembered, else the bare id.
#[derive(Clone, Copy)]
struct StaleImage {
    id: u32,
    label: Option<ArrayString<DEAD_LABEL>>,
}

impl core::fmt::Display for StaleImage {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match &self.label {
            Some(l) => write!(f, "{l} (destroyed)"),
            None => write!(f, "{}", self.id),
        }
    }
}

/// The name a refusal gives stale image `id`.
fn stale_image(b: &Backend, id: ImageId) -> StaleImage {
    let label = if id.0 == 0 { None } else { b.exec.record.dead.iter().find(|d| d.id == id.0).map(|d| d.label) };
    StaleImage { id: id.0, label }
}

impl Recorder {
    /// Something is held for the present: commands, or WhenDone work riding an empty list.
    pub(crate) fn holds(&self) -> bool {
        !self.held.is_empty() || !self.held_tokens.is_empty()
    }

    /// Nothing recorded.
    pub const fn new() -> Self {
        Self {
            slots: [Vec::new(), Vec::new(), Vec::new()],
            held: Vec::new(),
            held_tokens: Vec::new(),
            held_timed: false,
            held_ops_to: 0,
            ops_to: usize::MAX,
            held_dropped: None,
            retried: 0,
            refuse_once: None,
            recording: false,
            align: Vec::new(),
            multi: Vec::new(),
            keys: Vec::new(),
            views: Vec::new(),
            touched_bufs: Vec::new(),
            touched_imgs: Vec::new(),
            dead: [DeadName::NONE; DEAD_KEPT],
            dead_at: 0,
        }
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

/// The recording in progress.
#[derive(Clone, Copy)]
struct Ctx {
    cmd: vk::CommandBuffer,
    lane: Lane,
    on_async: bool,
}

/// Refuses the command with a logged reason.
macro_rules! refuse {
    ($b:expr, $($arg:tt)*) => {
        return Err($b.faults.note(Refusal::BadArg, format_args!($($arg)*)))
    };
}

/// The refusal a helper that logged its own reason left (it returned false).
fn logged(b: &Backend) -> Refusal {
    b.faults.last_kind().unwrap_or(Refusal::BadArg)
}

// ---- pure rules (tested below) ----

/// A pass with no attachment, or more colours than a pass holds.
pub(crate) const fn pass_shape_bad(colors: usize, has_depth: bool) -> bool {
    (colors == 0 && !has_depth) || colors > MAX_COLORS
}

/// Array layers an image holds, counting a cube's six faces each.
pub(crate) const fn layers_of(kind: u8, layers: i32) -> i32 {
    if kind == ImageKind::Tex3D as u8 {
        1
    } else if kind == ImageKind::Cube as u8 || kind == ImageKind::CubeArray as u8 {
        layers.saturating_mul(6)
    } else {
        layers
    }
}

/// An attachment layer past the image (-1 is every layer; -2 and below are outside, never an index).
pub(crate) const fn layer_outside(layer: i32, layers: i32) -> bool {
    layer < -1 || layer >= layers
}

/// The viewport a rectangle records as: GL's numbers when the target is not flipped (both put framebuffer row 0
/// at y 0), else mirrored about the flip height so a top-down target reads back the same way up. `shift` moves it by a
/// part of a pixel along GL's axes, so its y is mirrored with the rectangle.
pub(crate) fn viewport_of(v: Rect, shift: (f32, f32), flip: i32, min: f32, max: f32) -> vk::Viewport {
    if flip == 0 {
        vk::Viewport { x: v.x as f32 + shift.0, y: v.y as f32 + shift.1, width: v.w as f32, height: v.h as f32, min_depth: min, max_depth: max }
    } else {
        vk::Viewport {
            x: v.x as f32 + shift.0,
            y: (flip - v.y) as f32 - shift.1,
            width: v.w as f32,
            height: -(v.h as f32),
            min_depth: min,
            max_depth: max,
        }
    }
}

/// The two corners a blit takes a rectangle by: GL's numbers when its image is not flipped, else mirrored about the
/// flip height, so a blit from an image held the other way comes out the same way up.
fn blit_corners(r: Rect, flip: i32) -> [vk::Offset3D; 2] {
    let y = |up: i32| if flip == 0 { up } else { flip - up };
    [vk::Offset3D { x: r.x, y: y(r.y), z: 0 }, vk::Offset3D { x: r.x + r.w, y: y(r.y + r.h), z: 1 }]
}

/// The scissor a rectangle records as under `flip`, its origin clamped onto the target (Vulkan refuses a negative
/// offset).
pub(crate) fn scissor_of(r: Rect, flip: i32) -> vk::Rect2D {
    let (y, h) = if flip != 0 {
        let f = vk_flip_rows(flip, r.y, r.h);
        (f.y, f.h)
    } else {
        (r.y, r.h)
    };
    let (x, w) = (r.x.max(0), (r.w - (0 - r.x).max(0)).max(0));
    let (y, h) = (y.max(0), (h - (0 - y).max(0)).max(0));
    vk::Rect2D { offset: vk::Offset2D { x, y }, extent: vk::Extent2D { width: w as u32, height: h as u32 } }
}

/// The access a draw or dispatch reads or writes a storage buffer at `slot` with: read alone when the bound
/// shaders never write that slot.
pub(crate) const fn storage_access(slot: u32, write_mask: u32) -> u64 {
    if slot < 32 && write_mask & (1u32 << slot) == 0 { cb::ACCESS_SHADER_STORAGE_READ } else { STORAGE_ACCESS }
}

/// What an image lacks to be bound as a storage image or, without `storage`, sampled; a grey image counts as
/// sampled.
pub(crate) const fn usage_missing(usage: ImageUse, storage: bool) -> Option<&'static str> {
    if storage {
        if usage.contains(ImageUse::STORAGE) { None } else { Some("was not created for storage") }
    } else if usage.intersects(ImageUse::SAMPLED.union(ImageUse::GREY)) {
        None
    } else {
        Some("was not created for sampling")
    }
}

/// What an image lacks to be a pass's colour (or `depth`) attachment.
pub(crate) const fn attach_missing(usage: ImageUse, depth: bool) -> Option<&'static str> {
    if depth {
        if usage.contains(ImageUse::DEPTH_TARGET) { None } else { Some("was not created as a depth target") }
    } else if usage.contains(ImageUse::COLOR_TARGET) {
        None
    } else {
        Some("was not created as a colour target")
    }
}

/// Why a buffer may not be a transfer's source: a readback buffer is one whatever it declared.
pub(crate) const fn buffer_copy_missing(usage: BufferUse, memory: u8) -> Option<&'static str> {
    if !usage.contains(BufferUse::COPY_SRC) && memory != MemoryKind::Readback as u8 {
        Some("was not created as a copy source")
    } else {
        None
    }
}

/// Why a texel-for-texel copy between two formats is illegal.
pub(crate) const fn size_mismatch_text(code: u8) -> Option<&'static str> {
    match code {
        COPY_SIZE_OK => None,
        COPY_SIZE_BLOCK_VS_TEXEL => Some("a block is not one texel's size"),
        COPY_SIZE_DIFF_BLOCKS => Some("two block formats whose blocks are different sizes"),
        _ => Some("a copy converts nothing, so the two formats must be one size -- BlitImage converts"),
    }
}

/// Two byte ranges of one buffer overlap (a copy within a buffer must not; Vulkan forbids it).
pub(crate) const fn ranges_overlap(a: i64, b: i64, bytes: i64) -> bool {
    a < b.saturating_add(bytes) && b < a.saturating_add(bytes)
}

/// A colour clear as the four words Vulkan reads for format `f`: unsigned integers for an integer format (the
/// table holds no signed one), else the floats' own bits. A float pattern written to an integer target would
/// clear it to that pattern, not to the value asked for.
pub(crate) fn clear_words(f: Format, clear: [f32; 4]) -> [u32; 4] {
    if f.is_integer() { clear.map(|c| c as u32) } else { clear.map(f32::to_bits) }
}

/// Why a draw or dispatch cannot be recorded with what the command buffer has bound: `pipeline` is whether a
/// pipeline is bound at the call's bind point, `index` whether the call reads an index buffer and one is bound.
pub(crate) const fn unbound(compute: bool, pipeline: bool, index: Option<bool>) -> Option<&'static str> {
    if !pipeline {
        Some(if compute { "no compute pipeline is bound" } else { "no graphics pipeline is bound" })
    } else if matches!(index, Some(false)) {
        Some("no index buffer is bound")
    } else {
        None
    }
}

/// The indexed indirect commands of a multi-draw, five words each, into `out` (cleared first).
pub(crate) fn multi_commands(out: &mut Vec<u8>, counts: &[i32], firsts: &[i32], bases: &[i32]) {
    out.clear();
    for ((c, f), v) in counts.iter().zip(firsts).zip(bases) {
        for w in [*c as u32, 1, *f as u32, *v as u32, 0] {
            out.extend_from_slice(&w.to_ne_bytes());
        }
    }
}

/// The text a failed region check explains itself with.
struct RegionWhy {
    chk: ImageRegionCheck,
    mips: i32,
    r: ImageRegion,
    w: i32,
    h: i32,
    d: i32,
}

impl core::fmt::Display for RegionWhy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (r, c) = (&self.r, &self.chk);
        match c.code {
            REGION_BAD_MIP => write!(f, "on mip {}, past the {}", r.mip, self.mips),
            REGION_BAD_SLICE => write!(f, "slices {}..{} of {}", r.z, r.z + self.d, c.ld),
            REGION_BAD_LAYER => write!(f, "layer {} of {} with depth {}", r.z, c.eff_layers, self.d),
            _ => write!(f, "({}, {}) + {}x{}, outside the mip's {}x{}", r.x, r.y, self.w, self.h, c.lw, c.lh),
        }
    }
}

/// Does the block fit inside the image? `Err` carries the explanation.
fn inside(d: &ImageDescFfi, r: ImageRegion, w: i32, h: i32, dd: i32) -> Result<(), RegionWhy> {
    let chk = vk_image_region_inside(d.kind, d.w, d.h, d.d, d.mips, d.layers, r.mip, r.x, r.y, r.z, w, h, dd);
    if chk.code == REGION_OK { Ok(()) } else { Err(RegionWhy { chk, mips: d.mips, r, w, h, d: dd }) }
}

/// The image's format (Unknown for a value the table does not hold).
fn fmt_of(d: &ImageDescFfi) -> Format {
    Format::from_u8(d.fmt).unwrap_or(Format::Unknown)
}

/// One region's subresource: its mip, and the layer `z` names for an array or a cube (a 3D image spends z on
/// the slice instead).
fn sub(d: &ImageDescFfi, r: &ImageRegion) -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers {
        aspect_mask: convert::aspect(fmt_of(d)),
        mip_level: r.mip as u32,
        base_array_layer: if d.kind == ImageKind::Tex3D as u8 { 0 } else { r.z as u32 },
        layer_count: 1,
    }
}

/// One region's texel origin; a 3D image's z is its slice.
fn at(d: &ImageDescFfi, r: &ImageRegion) -> vk::Offset3D {
    vk::Offset3D { x: r.x, y: r.y, z: if d.kind == ImageKind::Tex3D as u8 { r.z } else { 0 } }
}

/// The label of a live image (empty for a stale id).
fn ilabel(res: &ResourceState, id: ImageId) -> &str {
    res.images.get(id.0).map_or("", |i| i.label.as_str())
}

/// The label of a live buffer.
fn blabel(res: &ResourceState, id: BufferId) -> &str {
    res.buffers.get(id.0).map_or("", |x| x.label.as_str())
}

/// A copy of what a command needs of a live image.
#[derive(Clone, Copy)]
struct Img {
    image: vk::Image,
    view: vk::ImageView,
    desc: ImageDescFfi,
    layout: vk::ImageLayout,
    usage: ImageUse,
}

fn img(b: &Backend, id: ImageId) -> Option<Img> {
    b.res.images.get(id.0).map(|i| Img {
        image: i.image,
        view: i.view,
        desc: i.desc,
        layout: i.layout,
        usage: ImageUse::from_bits_truncate(i.desc.usage),
    })
}

/// A copy of what a command needs of a live buffer: handle, size, usage, memory.
fn buf(b: &Backend, id: BufferId) -> Option<(vk::Buffer, i64, BufferUse, u8)> {
    b.res.buffers.get(id.0).map(|x| (x.buffer, x.desc.bytes, BufferUse::from_bits_truncate(x.desc.usage), x.desc.memory))
}

/// Is `dst` an aliased image whose next transfer write transitions from UNDEFINED, so it must be written whole?
fn needs_full_alias_init(res: &ResourceState, id: ImageId) -> Option<&str> {
    let i = res.images.get(id.0)?;
    let images::Backing::Alias { group, member } = i.backing else {
        return None;
    };
    let g = res.alias.groups.get(group as usize)?;
    vk_needs_full_alias_init(true, g.state.owner, member, i.layout.as_raw() as u32).then_some(g.name.as_str())
}

fn touch_buf(b: &mut Backend, id: BufferId) {
    let t = &mut b.exec.record.touched_bufs;
    if t.last() != Some(&id) {
        t.push(id);
    }
}

fn touch_img(b: &mut Backend, id: ImageId) {
    let t = &mut b.exec.record.touched_imgs;
    if t.last() != Some(&id) {
        t.push(id);
    }
}

/// Moves an image into `layout` (`writes`: the command writes it), noting it touched; [`written`] marks the write
/// once the command is recorded.
pub(crate) fn transition(b: &mut Backend, id: ImageId, layout: vk::ImageLayout, writes: bool) {
    barriers::transition(b, id, layout, writes);
    touch_img(b, id);
}

/// Marks an image written by the command just recorded (the next use of it waits for that write).
pub(crate) fn written(b: &mut Backend, id: ImageId) {
    barriers::mark_written(b, id);
    touch_img(b, id);
}

/// Stamps a buffer use, noting it touched.
fn use_buf(b: &mut Backend, id: BufferId, stages: u64, access: u64) {
    barriers::use_buffer_raw(b, id, stages, access);
    touch_buf(b, id);
}

// ---- views ----

/// Makes one view of `i`: `mip < 0` every mip, `layer < 0` every layer, `array` a 2D array of them. Cached views
/// are storage or attachment views, so their components stay identity: Vulkan forbids a grey image's red-to-all
/// swizzle on them.
fn make_view(sh: &Shared, i: &Img, mip: i32, layer: i32, array: bool) -> vk::ImageView {
    let kind = ImageKind::from_u8(i.desc.kind).unwrap_or(ImageKind::Tex2D);
    let f = fmt_of(&i.desc);
    let aspect = if f.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
    let layer_count = if layer >= 0 { 1 } else { layers_of(i.desc.kind, i.desc.layers).max(1) as u32 };
    let range = vk::ImageSubresourceRange {
        aspect_mask: aspect,
        base_mip_level: mip.max(0) as u32,
        level_count: if mip < 0 { i.desc.mips.max(1) as u32 } else { 1 },
        base_array_layer: layer.max(0) as u32,
        layer_count,
    };
    let ci = vk::ImageViewCreateInfo::default()
        .image(i.image)
        .view_type(convert::view_type(kind, i.desc.layers, layer, array))
        .format(convert::format(f))
        .components(vk::ComponentMapping::default())
        .subresource_range(range);
    // SAFETY: `i.image` is a live image of this device and the range lies inside it (callers checked mip and
    // layer); the create info lives across the call.
    unsafe { sh.gpu.device.create_image_view(&ci, None) }.unwrap_or(vk::ImageView::null())
}

/// The cached view of kind `kind` at `index` (a mip, or an attachment layer with `-1` every layer), made on
/// first ask; null when the image is stale or the driver refused it. Notes the lane's next stamp as its use.
fn cached_view(sh: &Shared, b: &mut Backend, lane: Lane, id: ImageId, kind: ViewKind, index: i32) -> vk::ImageView {
    let Some(i) = img(b, id) else {
        return vk::ImageView::null();
    };
    let li = usize::from(lane == Lane::Async);
    let next = sync::submits(b, lane).saturating_add(1);
    let views = &mut b.exec.record.views;
    if let Some(e) = views.iter_mut().find(|e| e.image == id && e.handle == i.image && e.kind == kind && e.index == index) {
        e.used[li] = next;
        return e.view;
    }
    let view = match kind {
        ViewKind::Mip => make_view(sh, &i, index, -1, false),
        ViewKind::Attach => make_view(sh, &i, 0, index, index < 0),
    };
    if view != vk::ImageView::null() {
        let mut used = [0; 2];
        used[li] = next;
        b.exec.record.views.push(ViewEntry { image: id, handle: i.image, kind, index, view, used });
    }
    view
}

/// The view a bind of `id` reads: the image's own view for every mip, else one mip's. A storage bind of a grey
/// image takes a cached view too, its own carrying the grey swizzle.
fn view_of(sh: &Shared, b: &mut Backend, lane: Lane, id: ImageId, mip: i32, storage: bool) -> vk::ImageView {
    let Some(i) = img(b, id) else {
        return vk::ImageView::null();
    };
    let grey = i.usage.contains(ImageUse::GREY);
    if mip < 0 || (i.desc.mips == 1 && !(storage && grey)) {
        return i.view;
    }
    cached_view(sh, b, lane, id, ViewKind::Mip, mip)
}

/// The view a pass draws `id` through at `layer` (-1 every layer): null when the layer is outside the image.
fn attach_view(sh: &Shared, b: &mut Backend, lane: Lane, id: ImageId, layer: i32) -> vk::ImageView {
    let Some(i) = img(b, id) else {
        return vk::ImageView::null();
    };
    let layers = layers_of(i.desc.kind, i.desc.layers);
    if layer_outside(layer, layers) {
        return vk::ImageView::null();
    }
    if layers == 1 && !i.usage.contains(ImageUse::GREY) {
        return i.view;
    }
    cached_view(sh, b, lane, id, ViewKind::Attach, layer)
}

/// Retires the cached views of images that are gone, once the lists that read them have passed: a view
/// still in use on the async lane waits for that lane; the graphics lane's stamp goes to the retire queue.
fn purge_views(b: &mut Backend) {
    let mut k = 0;
    while k < b.exec.record.views.len() {
        let e = b.exec.record.views[k];
        let live = b.res.images.get(e.image.0).is_some_and(|i| i.image == e.handle);
        if live || (e.used[1] != 0 && !sync::passed(b, Lane::Async, e.used[1])) {
            k += 1;
            continue;
        }
        crate::pipeline::set_cache::invalidate_object(b, vk::Handle::as_raw(e.view));
        b.res.retire.push(Lane::Graphics, e.used[0], Dead::View(e.view));
        b.exec.record.views.swap_remove(k);
    }
}

// ---- passes ----

fn begin_pass(sh: &Shared, b: &mut Backend, cx: Ctx, pass: &RenderPassCmd, colors: &[ColorAttachment]) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "a render pass began inside another");
    }
    if cx.on_async {
        refuse!(b, "a render pass on the async compute queue, which cannot draw");
    }
    if pass_shape_bad(colors.len(), pass.has_depth != 0) {
        refuse!(b, "render pass with {} colour attachments", pass.colors);
    }
    let flip = colors.iter().find(|c| !c.image.is_null()).map_or(0, |c| images::flip_height(b, c.image));
    let s = &mut b.exec.state;
    s.colors[..colors.len()].copy_from_slice(colors);
    s.color_n = colors.len();
    s.depth_att = (pass.has_depth != 0).then_some(pass.depth);
    s.in_render_pass = true;
    s.scissor_set = false;
    s.scissor = None;
    let moved = s.depth_range != (0.0, 1.0) || s.shift != (0.0, 0.0);
    s.depth_range = (0.0, 1.0);
    s.shift = (0.0, 0.0);
    let flipped = s.flip != flip;
    s.flip = flip;
    if (flipped || moved) && s.viewport.is_some() {
        let v = s.last_viewport;
        viewport(sh, b, cx, v);
    }
    if flipped {
        if let Some(r) = b.exec.state.raster {
            raster(sh, b, cx, r);
        }
    }
    Ok(())
}

fn end_pass(sh: &Shared, b: &mut Backend, cx: Ctx) -> Outcome<()> {
    if !b.exec.state.in_render_pass {
        refuse!(b, "a render pass ended that never began");
    }
    ensure_rendering(sh, b, cx)?;
    // SAFETY: `cx.cmd` is inside the dynamic rendering `ensure_rendering` began.
    unsafe { sh.gpu.device.cmd_end_rendering(cx.cmd) };
    b.exec.state.in_render_pass = false;
    b.exec.barriers.rendering = false;
    Ok(())
}

/// The load op an attachment's record names.
const fn load_of(v: u8) -> vk::AttachmentLoadOp {
    match LoadOp::from_u8(v) {
        Some(LoadOp::Load) => vk::AttachmentLoadOp::LOAD,
        Some(LoadOp::Clear) => vk::AttachmentLoadOp::CLEAR,
        _ => vk::AttachmentLoadOp::DONT_CARE,
    }
}

/// The store op an attachment's record names.
const fn store_of(v: u8) -> vk::AttachmentStoreOp {
    match StoreOp::from_u8(v) {
        Some(StoreOp::Store) => vk::AttachmentStoreOp::STORE,
        _ => vk::AttachmentStoreOp::DONT_CARE,
    }
}

/// Begins the pass's dynamic rendering at its first draw: every attachment checked and moved into its layout
/// first, since no barrier may run inside.
fn ensure_rendering(sh: &Shared, b: &mut Backend, cx: Ctx) -> Outcome<()> {
    if b.exec.barriers.rendering {
        return Ok(());
    }
    if !b.exec.state.in_render_pass {
        refuse!(b, "a draw outside a render pass");
    }
    let (colors, n, depth_att) = (b.exec.state.colors, b.exec.state.color_n, b.exec.state.depth_att);
    let mut atts: ArrayVec<vk::RenderingAttachmentInfo<'static>, MAX_COLORS> = ArrayVec::new();
    let (mut w, mut h, mut layers) = (0i32, 0i32, 1i32);
    for (k, c) in colors[..n].iter().enumerate() {
        if c.image.is_null() {
            atts.push(vk::RenderingAttachmentInfo::default().image_layout(vk::ImageLayout::UNDEFINED));
            continue;
        }
        let Some(i) = img(b, c.image) else {
            refuse!(b, "render pass colour {k}: stale image {}", stale_image(b, c.image));
        };
        let label = ilabel(&b.res, c.image);
        if let Some(why) = attach_missing(i.usage, false) {
            refuse!(b, "render pass colour {k}: {label} {why}");
        }
        if c.mip != 0 {
            refuse!(b, "render pass colour {k}: mip {} -- only mip 0 on the Vulkan backend yet", c.mip);
        }
        let total = layers_of(i.desc.kind, i.desc.layers);
        if layer_outside(c.layer, total) {
            refuse!(b, "render pass colour {k}: layer {} is past {label}", c.layer);
        }
        if c.layer < 0 {
            layers = layers.max(total);
        }
        let view = attach_view(sh, b, cx.lane, c.image, c.layer);
        if view == vk::ImageView::null() {
            let label = ilabel(&b.res, c.image);
            refuse!(b, "render pass colour {k}: {label} has no view -- its alias group dropped it (logged above)");
        }
        transition(b, c.image, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, true);
        written(b, c.image);
        atts.push(
            vk::RenderingAttachmentInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(load_of(c.load))
                .store_op(store_of(c.store))
                .clear_value(vk::ClearValue { color: vk::ClearColorValue { uint32: clear_words(fmt_of(&i.desc), c.clear) } }),
        );
        if w == 0 {
            (w, h) = (i.desc.w, i.desc.h);
        }
    }
    let mut depth: Option<(vk::RenderingAttachmentInfo<'static>, bool)> = None;
    if let Some(d) = depth_att {
        let Some(i) = img(b, d.image) else {
            refuse!(b, "render pass depth: stale image {}", stale_image(b, d.image));
        };
        let label = ilabel(&b.res, d.image);
        let f = fmt_of(&i.desc);
        if let Some(why) = attach_missing(i.usage, true) {
            refuse!(b, "render pass depth: {label} {why}");
        }
        if d.mip != 0 {
            refuse!(b, "render pass depth: mip {} -- only mip 0 on the Vulkan backend yet", d.mip);
        }
        if !f.is_depth() {
            refuse!(b, "render pass depth: {label} is {f:?}, not a depth format");
        }
        let total = layers_of(i.desc.kind, i.desc.layers);
        if layer_outside(d.layer, total) {
            refuse!(b, "render pass depth: layer {} is past {label}", d.layer);
        }
        if d.layer < 0 {
            layers = layers.max(total);
        }
        let view = attach_view(sh, b, cx.lane, d.image, d.layer);
        if view == vk::ImageView::null() {
            let label = ilabel(&b.res, d.image);
            refuse!(b, "render pass depth: {label} has no view -- its alias group dropped it (logged above)");
        }
        transition(b, d.image, vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL, true);
        written(b, d.image);
        let info = vk::RenderingAttachmentInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
            .load_op(load_of(d.load))
            .store_op(store_of(d.store))
            .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: d.depth, stencil: 0 } });
        depth = Some((info, f.has_stencil()));
        if w == 0 {
            (w, h) = (i.desc.w, i.desc.h);
        }
    }
    let area = vk::Rect2D {
        offset: vk::Offset2D { x: 0, y: 0 },
        extent: vk::Extent2D { width: w.max(0) as u32, height: h.max(0) as u32 },
    };
    barriers::order(b);
    barriers::flush(sh, b, cx.cmd);
    let mut ri = vk::RenderingInfo::default().render_area(area).layer_count(layers.max(1) as u32).color_attachments(&atts);
    if let Some((d, _)) = depth.as_ref() {
        ri = ri.depth_attachment(d);
    }
    if let Some((d, true)) = depth.as_ref() {
        ri = ri.stencil_attachment(d);
    }
    let dev = &sh.gpu.device;
    // SAFETY: `cx.cmd` is recording outside any rendering on the graphics queue; every view is live and in
    // the layout named (the barriers above were flushed); `ri` and the attachments live across the call.
    unsafe { dev.cmd_begin_rendering(cx.cmd, &ri) };
    b.exec.barriers.rendering = true;
    if !b.exec.state.scissor_set {
        // SAFETY: `cx.cmd` is recording; the scissor is dynamic state of every graphics pipeline here.
        unsafe { dev.cmd_set_scissor(cx.cmd, 0, &[area]) };
        b.exec.state.scissor = None;
    }
    Ok(())
}

// ---- state ----

fn set_pipeline(sh: &Shared, b: &mut Backend, cx: Ctx, id: PipelineId) -> Outcome<()> {
    let Some(p) = b.pipe.pipelines.get(id.0) else {
        refuse!(b, "SetPipeline: stale pipeline");
    };
    let (compute, desc, dyn_blend) = (p.compute, p.desc, p.dyn_blend);
    let Some(handle) = crate::pipeline::pipeline::handle(b, id) else {
        refuse!(b, "SetPipeline: stale pipeline");
    };
    if !compute && cx.on_async {
        refuse!(b, "a graphics pipeline on the async compute queue, which cannot draw");
    }
    let s = &b.exec.state;
    if !compute && s.in_render_pass && desc.targets.color_count > 0 && s.color_n > 0 && !s.colors[0].image.is_null() {
        let c0 = s.colors[0].image;
        if let Some(i) = img(b, c0) {
            if i.desc.fmt != desc.targets.colors[0] {
                let made = Format::from_u8(desc.targets.colors[0]).unwrap_or(Format::Unknown);
                let label = ilabel(&b.res, c0);
                refuse!(b, "SetPipeline: a pipeline made for {made:?} in a pass drawing {label}, which is {:?}", fmt_of(&i.desc));
            }
        }
    }
    let mask = crate::pipeline::pipeline::write_mask(b, id);
    let dev = &sh.gpu.device;
    let s = &mut b.exec.state;
    s.current = id;
    s.current_compute = compute;
    if compute {
        s.compute_write_mask = mask;
        if s.vk_compute != handle {
            // SAFETY: `cx.cmd` is recording and `handle` is a live compute pipeline of this device.
            unsafe { dev.cmd_bind_pipeline(cx.cmd, vk::PipelineBindPoint::COMPUTE, handle) };
            s.vk_compute = handle;
        }
        s.compute = id;
        return Ok(());
    }
    if s.vk_pipeline != handle {
        // SAFETY: `cx.cmd` is recording on the graphics queue and `handle` is a live graphics pipeline.
        unsafe { dev.cmd_bind_pipeline(cx.cmd, vk::PipelineBindPoint::GRAPHICS, handle) };
        s.vk_pipeline = handle;
    }
    s.pipeline = id;
    depth_state(sh, b, cx, desc.depth);
    raster(sh, b, cx, desc.raster);
    let n = desc.targets.color_count.clamp(0, MAX_COLORS as i32) as usize;
    if dyn_blend {
        restate_blend(sh, b, cx, &desc.blend[..n]);
    } else if n > 0 {
        b.exec.state.blend_valid = false;
    }
    Ok(())
}

/// One attachment's blend equation as recorded.
fn equation(a: &AttachmentBlend) -> vk::ColorBlendEquationEXT {
    let f = |v: u8| convert::blend_factor(BlendFactor::from_u8(v).unwrap_or(BlendFactor::One));
    let op = convert::blend_op(BlendOp::from_u8(a.op).unwrap_or(BlendOp::Add));
    vk::ColorBlendEquationEXT::default()
        .src_color_blend_factor(f(a.src_rgb))
        .dst_color_blend_factor(f(a.dst_rgb))
        .color_blend_op(op)
        .src_alpha_blend_factor(f(a.src_a))
        .dst_alpha_blend_factor(f(a.dst_a))
        .alpha_blend_op(op)
}

/// Re-records the parts of the dynamic blend that differ from what is recorded.
fn restate_blend(sh: &Shared, b: &mut Backend, cx: Ctx, want: &[AttachmentBlend]) {
    let n = want.len();
    let Some(e3) = sh.gpu.ext.eds3.as_ref() else {
        return;
    };
    if n == 0 {
        return;
    }
    let s = &mut b.exec.state;
    let valid = s.blend_valid && s.blend_n >= n;
    let have = &s.blend[..n];
    let differs = |f: fn(&AttachmentBlend) -> [u8; 5]| !valid || have.iter().zip(want).any(|(h, w)| f(h) != f(w));
    let enable = differs(|a| [a.enable, 0, 0, 0, 0]);
    let eq = differs(|a| [a.src_rgb, a.dst_rgb, a.src_a, a.dst_a, a.op]);
    let mask = differs(|a| [a.masked, 0, 0, 0, 0]);
    if enable {
        let v: ArrayVec<vk::Bool32, MAX_COLORS> = want.iter().map(|a| if a.enable != 0 { vk::TRUE } else { vk::FALSE }).collect();
        // SAFETY: `cx.cmd` is recording; the bound pipeline takes blend enable as dynamic state; `v` lives across.
        unsafe { e3.cmd_set_color_blend_enable(cx.cmd, 0, &v) };
    }
    if eq {
        let v: ArrayVec<vk::ColorBlendEquationEXT, MAX_COLORS> = want.iter().map(equation).collect();
        // SAFETY: as above, for the blend equation.
        unsafe { e3.cmd_set_color_blend_equation(cx.cmd, 0, &v) };
    }
    if mask {
        let v: ArrayVec<vk::ColorComponentFlags, MAX_COLORS> = want.iter().map(|a| convert::write_mask(a.masked)).collect();
        // SAFETY: as above, for the write mask.
        unsafe { e3.cmd_set_color_write_mask(cx.cmd, 0, &v) };
    }
    s.blend[..n].copy_from_slice(want);
    s.blend_n = n;
    s.blend_valid = true;
}

fn depth_state(sh: &Shared, b: &mut Backend, cx: Ctx, d: DepthState) {
    let dev = &sh.gpu.device;
    let s = &mut b.exec.state;
    let old = s.depth;
    if old.is_none_or(|o| o.test != d.test) {
        // SAFETY: `cx.cmd` is recording; depth test, write and compare are dynamic state here.
        unsafe { dev.cmd_set_depth_test_enable(cx.cmd, d.test != 0) };
    }
    if old.is_none_or(|o| o.write != d.write) {
        // SAFETY: as above, for depth write enable.
        unsafe { dev.cmd_set_depth_write_enable(cx.cmd, d.write != 0) };
    }
    if old.is_none_or(|o| o.compare != d.compare) {
        let c = convert::compare(CompareOp::from_u8(d.compare).unwrap_or(CompareOp::LessEqual));
        // SAFETY: as above, for the depth compare op.
        unsafe { dev.cmd_set_depth_compare_op(cx.cmd, c) };
    }
    s.depth = Some(d);
}

/// Records the raster state; the front face flips with the target (a flipped viewport mirrors the winding).
fn raster(sh: &Shared, b: &mut Backend, cx: Ctx, r: RasterState) {
    let dev = &sh.gpu.device;
    let s = &mut b.exec.state;
    s.raster = Some(r);
    let front_cw = (r.front_cw != 0) ^ (s.flip != 0);
    let old = s.raster_recorded;
    if old.is_none_or(|(o, _)| o.cull != r.cull) {
        let c = convert::cull(CullMode::from_u8(r.cull).unwrap_or(CullMode::None));
        // SAFETY: `cx.cmd` is recording; cull mode, front face and depth-bias enable are dynamic state.
        unsafe { dev.cmd_set_cull_mode(cx.cmd, c) };
    }
    if old.is_none_or(|(_, f)| f != front_cw) {
        // SAFETY: as above, for the front face.
        unsafe { dev.cmd_set_front_face(cx.cmd, convert::winding(front_cw)) };
    }
    if old.is_none_or(|(o, _)| o.depth_bias != r.depth_bias) {
        // SAFETY: as above, for depth-bias enable.
        unsafe { dev.cmd_set_depth_bias_enable(cx.cmd, r.depth_bias != 0) };
    }
    s.raster_recorded = Some((r, front_cw));
}

fn viewport(sh: &Shared, b: &mut Backend, cx: Ctx, v: Rect) {
    let s = &mut b.exec.state;
    s.last_viewport = v;
    let key = ViewportKey { rect: v, shift: s.shift, flip: s.flip, min: s.depth_range.0, max: s.depth_range.1 };
    if s.viewport == Some(key) {
        return;
    }
    let vp = viewport_of(v, s.shift, s.flip, key.min, key.max);
    // SAFETY: `cx.cmd` is recording; the viewport is dynamic state of every graphics pipeline here.
    unsafe { sh.gpu.device.cmd_set_viewport(cx.cmd, 0, &[vp]) };
    s.viewport = Some(key);
}

fn scissor(sh: &Shared, b: &mut Backend, cx: Ctx, r: Rect) {
    let s = &mut b.exec.state;
    s.scissor_set = true;
    if s.scissor == Some(r) {
        return;
    }
    let rr = scissor_of(r, s.flip);
    // SAFETY: `cx.cmd` is recording; the scissor is dynamic state; the offset is not negative.
    unsafe { sh.gpu.device.cmd_set_scissor(cx.cmd, 0, &[rr]) };
    s.scissor = Some(r);
}

fn depth_bias(sh: &Shared, b: &mut Backend, cx: Ctx, factor: f32, units: f32) {
    let s = &mut b.exec.state;
    if s.depth_bias == Some((factor, units)) {
        return;
    }
    // SAFETY: `cx.cmd` is recording; depth bias is dynamic state; GL's units are Vulkan's constant factor.
    unsafe { sh.gpu.device.cmd_set_depth_bias(cx.cmd, units, 0.0, factor) };
    s.depth_bias = Some((factor, units));
}

fn depth_range(sh: &Shared, b: &mut Backend, cx: Ctx, min: f32, max: f32) {
    let c = vk_depth_range_clamp(min, max);
    b.exec.state.depth_range = (c.min, c.max);
    let v = b.exec.state.last_viewport;
    viewport(sh, b, cx, v);
}

fn viewport_shift(sh: &Shared, b: &mut Backend, cx: Ctx, x: f32, y: f32) {
    let s = &mut b.exec.state;
    // a viewport must be finite: a shift that is not is dropped
    s.shift = if x.is_finite() && y.is_finite() { (x, y) } else { (0.0, 0.0) };
    let v = s.last_viewport;
    viewport(sh, b, cx, v);
}

fn push(sh: &Shared, b: &mut Backend, cx: Ctx, offset: i32, bytes: &[u8]) -> Outcome<()> {
    let max = sh.gpu.props.limits.max_push_constants_size as i64;
    let (off, n) = (offset as i64, bytes.len() as i64);
    if n == 0 || off < 0 || off % 4 != 0 || n % 4 != 0 || off + n > max {
        refuse!(b, "PushConstants: {n} bytes at {off}, outside the device's {max} or not in whole words");
    }
    let layout = b.pipe.layouts.graphics;
    // SAFETY: `cx.cmd` is recording; the range is in whole words inside the device's push-constant limit, which
    // the shared layout declares for every stage; `bytes` is read during the call.
    unsafe { sh.gpu.device.cmd_push_constants(cx.cmd, layout, vk::ShaderStageFlags::ALL, offset as u32, bytes) };
    Ok(())
}

fn index_buffer(sh: &Shared, b: &mut Backend, cx: Ctx, c: &crate::types::IndexBufferCmd) -> Outcome<()> {
    let Some((vb, size, ..)) = buf(b, c.buffer) else {
        refuse!(b, "BindIndexBuffer: stale buffer");
    };
    if c.offset < 0 || c.offset > size {
        refuse!(b, "BindIndexBuffer: offset {} is outside {}'s {size}", c.offset, blabel(&b.res, c.buffer));
    }
    use_buf(b, c.buffer, cb::STAGE_INDEX_INPUT, cb::ACCESS_INDEX_READ);
    let it = convert::index_type(IndexType::from_u8(c.index_type).unwrap_or(IndexType::U16));
    let key = (vb, c.offset as u64, it);
    if b.exec.state.index != Some(key) {
        // SAFETY: `cx.cmd` is recording; `vb` is a live index buffer and the offset lies inside it.
        unsafe { sh.gpu.device.cmd_bind_index_buffer(cx.cmd, vb, key.1, it) };
        b.exec.state.index = Some(key);
    }
    Ok(())
}

fn vertex_buffer(sh: &Shared, b: &mut Backend, cx: Ctx, c: &crate::types::VertexBufferCmd) -> Outcome<()> {
    let Some((vb, size, ..)) = buf(b, c.buffer) else {
        refuse!(b, "BindVertexBuffer: stale buffer");
    };
    if c.offset < 0 || c.offset > size {
        refuse!(b, "BindVertexBuffer: offset {} is outside {}'s {size}", c.offset, blabel(&b.res, c.buffer));
    }
    use_buf(b, c.buffer, cb::STAGE_VERTEX_ATTRIBUTE_INPUT, cb::ACCESS_VERTEX_ATTRIBUTE_READ);
    let key = (vb, c.offset as u64);
    if b.exec.state.vertex != Some(key) {
        // SAFETY: `cx.cmd` is recording; `vb` is a live vertex buffer and the offset lies inside it.
        unsafe { sh.gpu.device.cmd_bind_vertex_buffers(cx.cmd, 0, &[vb], &[key.1]) };
        b.exec.state.vertex = Some(key);
    }
    Ok(())
}

// ---- draws ----

/// Refuses draw `op` unless a graphics pipeline is bound, and an index buffer when it is `indexed`: the driver
/// is not asked to draw with nothing bound.
fn check_bound(b: &mut Backend, op: &str, indexed: bool) -> Outcome<()> {
    let s = &b.exec.state;
    let index = if indexed { Some(s.index.is_some()) } else { None };
    if let Some(why) = unbound(false, s.vk_pipeline != vk::Pipeline::null(), index) {
        refuse!(b, "{op}: {why}");
    }
    Ok(())
}

fn draw(sh: &Shared, b: &mut Backend, cx: Ctx, c: &crate::types::DrawCmd) -> Outcome<()> {
    if c.verts < 0 || c.insts < 0 || c.first_vert < 0 || c.first_inst < 0 {
        refuse!(b, "Draw: a negative count");
    }
    check_bound(b, "Draw", false)?;
    ensure_rendering(sh, b, cx)?;
    // SAFETY: `cx.cmd` is inside dynamic rendering with a graphics pipeline bound (checked above); the counts
    // are not negative.
    unsafe { sh.gpu.device.cmd_draw(cx.cmd, c.verts as u32, c.insts as u32, c.first_vert as u32, c.first_inst as u32) };
    b.exec.state.draws += 1;
    Ok(())
}

fn draw_indexed(sh: &Shared, b: &mut Backend, cx: Ctx, c: &crate::types::DrawIndexedCmd) -> Outcome<()> {
    if c.indices < 0 || c.insts < 0 || c.first_index < 0 || c.first_inst < 0 {
        refuse!(b, "DrawIndexed: a negative count");
    }
    check_bound(b, "DrawIndexed", true)?;
    ensure_rendering(sh, b, cx)?;
    // SAFETY: `cx.cmd` is inside dynamic rendering with a graphics pipeline and an index buffer bound (both
    // checked above); the counts are not negative.
    unsafe {
        sh.gpu.device.cmd_draw_indexed(
            cx.cmd,
            c.indices as u32,
            c.insts as u32,
            c.first_index as u32,
            c.base_vertex,
            c.first_inst as u32,
        )
    };
    b.exec.state.draws += 1;
    Ok(())
}

fn draw_mesh(sh: &Shared, b: &mut Backend, cx: Ctx, c: &DispatchCmd) -> Outcome<()> {
    let Some(mesh) = sh.gpu.ext.mesh.as_ref().filter(|_| sh.gpu.features.mesh_shaders != 0) else {
        refuse!(b, "a mesh draw on a device without mesh shaders");
    };
    if c.x < 0 || c.y < 0 || c.z < 0 {
        refuse!(b, "DrawMeshTasks: a negative count");
    }
    check_bound(b, "DrawMeshTasks", false)?;
    let meshed = b.pipe.pipelines.get(b.exec.state.pipeline.0).is_some_and(|p| !p.desc.ms.is_null());
    if !meshed {
        refuse!(b, "DrawMeshTasks: the bound pipeline has no mesh stage");
    }
    ensure_rendering(sh, b, cx)?;
    // SAFETY: `cx.cmd` is inside dynamic rendering with a graphics pipeline that has a mesh stage bound (checked
    // above); the device has mesh shaders; the counts are not negative.
    unsafe { mesh.cmd_draw_mesh_tasks(cx.cmd, c.x as u32, c.y as u32, c.z as u32) };
    b.exec.state.draws += 1;
    Ok(())
}

/// One indexed draw per entry, as an indirect draw of staged commands. The commands are built in a buffer the
/// recorder keeps, so the hot path grows nothing per draw; an empty multi-draw draws nothing (staging refuses
/// zero bytes).
fn draw_multi(sh: &Shared, b: &mut Backend, cx: Ctx, counts: &[i32], firsts: &[i32], bases: &[i32]) -> Outcome<()> {
    check_bound(b, "DrawIndexedMulti", true)?;
    ensure_rendering(sh, b, cx)?;
    let n = counts.len().min(firsts.len()).min(bases.len());
    if n == 0 {
        return Ok(());
    }
    let max = sh.gpu.props.limits.max_draw_indirect_count;
    if n as u64 > u64::from(max) {
        refuse!(b, "a multi-draw of {n}, past the device's {max}");
    }
    let mut m = core::mem::take(&mut b.exec.record.multi);
    multi_commands(&mut m, &counts[..n], &firsts[..n], &bases[..n]);
    let staged = crate::resources::copy::stage(sh, b, &m);
    b.exec.record.multi = m;
    let s = staged?;
    // SAFETY: `cx.cmd` is inside dynamic rendering with a graphics pipeline and an index buffer bound (checked
    // above); the staging slice holds `n` commands of INDEXED_STRIDE bytes, written before the submit (host
    // writes before a submit are visible to it); `n` is within the device limit.
    unsafe { sh.gpu.device.cmd_draw_indexed_indirect(cx.cmd, s.buffer, s.offset, n as u32, INDEXED_STRIDE) };
    b.exec.state.draws += n as i32;
    Ok(())
}

/// An indirect draw, with an optional GPU count. A draw of no commands draws nothing and is not counted.
fn indirect(sh: &Shared, b: &mut Backend, cx: Ctx, c: &IndirectCmd, indexed: bool) -> Outcome<()> {
    let (op, stride) = if indexed { ("DrawIndexedIndirect", INDEXED_STRIDE) } else { ("DrawIndirect", ARRAYS_STRIDE) };
    let Some((cmds, size, ..)) = buf(b, c.commands) else {
        refuse!(b, "{op}: stale command buffer");
    };
    if c.max_draws > 0 && !update::in_words(c.offset, i64::from(c.max_draws) * i64::from(stride), size) {
        let label = blabel(&b.res, c.commands);
        refuse!(b, "{op}: {} commands at byte {} are outside {label}'s {size}, or not on a word", c.max_draws, c.offset);
    }
    let count = if c.count.is_null() {
        None
    } else {
        let Some((kb, ksize, ..)) = buf(b, c.count) else {
            refuse!(b, "{op}: stale count buffer");
        };
        if !update::in_words(c.count_offset, 4, ksize) {
            let label = blabel(&b.res, c.count);
            refuse!(b, "{op}: a count at byte {} is outside {label}'s {ksize}, or not on a word", c.count_offset);
        }
        Some(kb)
    };
    if c.max_draws > 0 {
        use_buf(b, c.commands, cb::STAGE_DRAW_INDIRECT, cb::ACCESS_INDIRECT_COMMAND_READ);
        if count.is_some() {
            use_buf(b, c.count, cb::STAGE_DRAW_INDIRECT, cb::ACCESS_INDIRECT_COMMAND_READ);
        }
    }
    check_bound(b, op, indexed)?;
    ensure_rendering(sh, b, cx)?;
    if c.max_draws <= 0 {
        return Ok(());
    }
    let dev = &sh.gpu.device;
    let (off, max) = (c.offset as u64, c.max_draws as u32);
    // SAFETY: `cx.cmd` is inside dynamic rendering with a graphics pipeline bound, and an index buffer for the
    // indexed forms (checked above); both buffers are live and the ranges were checked in whole words;
    // draw-indirect-count and multi-draw-indirect are features the device was opened with.
    unsafe {
        match (count, indexed) {
            (None, true) => dev.cmd_draw_indexed_indirect(cx.cmd, cmds, off, max, stride),
            (None, false) => dev.cmd_draw_indirect(cx.cmd, cmds, off, max, stride),
            (Some(kb), true) => dev.cmd_draw_indexed_indirect_count(cx.cmd, cmds, off, kb, c.count_offset as u64, max, stride),
            (Some(kb), false) => dev.cmd_draw_indirect_count(cx.cmd, cmds, off, kb, c.count_offset as u64, max, stride),
        }
    }
    b.exec.state.draws += 1;
    Ok(())
}

/// A compute dispatch: the bound storage images move to GENERAL and the bound buffers are stamped at the compute
/// stage, then the barriers flush, whichever is pending: a dispatch whose images alone moved must not run before
/// their transition.
fn dispatch(sh: &Shared, b: &mut Backend, cx: Ctx, c: &DispatchCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "a dispatch inside a render pass");
    }
    if c.x < 0 || c.y < 0 || c.z < 0 {
        refuse!(b, "Dispatch: a negative count");
    }
    if let Some(why) = unbound(true, b.exec.state.vk_compute != vk::Pipeline::null(), None) {
        refuse!(b, "Dispatch: {why}");
    }
    let images = b.exec.barriers.compute_images.clone();
    for &id in &images {
        transition(b, id, vk::ImageLayout::GENERAL, true);
    }
    let mask = b.exec.state.compute_write_mask;
    let bufs = b.exec.barriers.compute_bufs.clone();
    for x in &bufs {
        let access = if x.storage { storage_access(x.binding, mask) } else { cb::ACCESS_UNIFORM_READ };
        use_buf(b, x.buffer, cb::STAGE_COMPUTE_SHADER, access);
    }
    barriers::flush(sh, b, cx.cmd);
    // SAFETY: `cx.cmd` is recording outside any rendering with a compute pipeline bound (checked above); the
    // counts are not negative.
    unsafe { sh.gpu.device.cmd_dispatch(cx.cmd, c.x as u32, c.y as u32, c.z as u32) };
    for &id in &images {
        written(b, id);
    }
    Ok(())
}

// ---- sets ----

/// The keys of one buffer binding list into `keys`, its uses stamped (or kept for the next dispatch).
#[allow(clippy::too_many_arguments)]
fn buffer_keys(
    b: &mut Backend,
    list: &[BufferBinding],
    storage: bool,
    set_draws: bool,
    dyn_ubos: u32,
    keys: &mut Vec<BindingKey>,
    dyn_offsets: &mut [u32; MAX_DYNAMIC_UBOS],
) -> Outcome<()> {
    let (first, slots) = if storage { (STORAGE_FIRST, STORAGE_SLOTS) } else { (UNIFORM_FIRST, UNIFORM_SLOTS) };
    let gfx_mask = b.pipe.options.gfx_storage_mask;
    for x in list {
        let Some((vb, size, ..)) = buf(b, x.buffer) else {
            refuse!(b, "bind set: stale buffer {} on slot {}", x.buffer.0, x.slot);
        };
        if x.slot >= slots {
            refuse!(b, "bind set: slot {} is past the set's {slots}", x.slot);
        }
        let in_range = if x.bytes == 0 { x.offset >= 0 && x.offset < size } else { update::inside(x.offset, x.bytes, size) };
        if !in_range {
            let label = blabel(&b.res, x.buffer);
            refuse!(b, "bind set: slot {}'s {} bytes at {} are outside {label}'s {size}", x.slot, x.bytes, x.offset);
        }
        if set_draws {
            let access = if storage { storage_access(x.slot, gfx_mask) } else { cb::ACCESS_UNIFORM_READ };
            use_buf(b, x.buffer, DRAW_STAGES, access);
        } else {
            let _ = b.exec.barriers.compute_bufs.try_push(barriers::ComputeBuf { buffer: x.buffer, binding: x.slot, storage });
        }
        let range = if x.bytes == 0 { vk::WHOLE_SIZE } else { x.bytes as u64 };
        let mut offset = x.offset as u64;
        let dynamic = !storage && x.slot < dyn_ubos;
        if dynamic && x.bytes != 0 {
            let Ok(o) = u32::try_from(offset) else {
                refuse!(b, "bind set: uniform slot {}'s offset {offset} is past a dynamic offset's 32 bits", x.slot);
            };
            dyn_offsets[x.slot as usize] = o;
            offset = 0;
        }
        let ty = if storage {
            vk::DescriptorType::STORAGE_BUFFER
        } else if dynamic {
            vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC
        } else {
            vk::DescriptorType::UNIFORM_BUFFER
        };
        push_key(keys, BindingKey {
            binding: first + x.slot,
            desc_type: ty.as_raw() as u32,
            layout: 0,
            _pad: 0,
            object: vk::Handle::as_raw(vb),
            sampler: 0,
            offset,
            range,
        });
    }
    Ok(())
}

/// Adds `key` unless the list already holds the same key. A stage's reflection can name one binding twice (the
/// lightmap encoder's page image), to the same end. Two different keys on one binding are left for
/// `set_cache::check_keys` to refuse.
fn push_key(keys: &mut Vec<BindingKey>, key: BindingKey) {
    if !keys.iter().any(|k| *k == key) {
        keys.push(key);
    }
}

/// The keys of one image binding list into `keys` (sampled, or storage images), each moved into its layout.
fn image_keys(sh: &Shared, b: &mut Backend, cx: Ctx, list: &[ImageBinding], storage: bool, set_draws: bool, keys: &mut Vec<BindingKey>) -> Outcome<()> {
    let (first, slots) = if storage { (IMAGE_FIRST, IMAGE_SLOTS) } else { (0, SAMPLED_SLOTS) };
    for x in list {
        let Some(i) = img(b, x.image) else {
            refuse!(b, "bind set: stale image {} on slot {}", stale_image(b, x.image), x.slot);
        };
        if x.slot >= slots {
            refuse!(b, "bind set: slot {} is past the set's {slots}", x.slot);
        }
        let label = ilabel(&b.res, x.image);
        if let Some(why) = usage_missing(i.usage, storage) {
            refuse!(b, "bind set: slot {}'s image {label} {why}", x.slot);
        }
        let mip = if storage { x.mip.max(0) } else { -1 };
        if mip >= i.desc.mips {
            refuse!(b, "bind set: slot {}'s image {label} has no mip {mip}", x.slot);
        }
        let want = if storage { vk::ImageLayout::GENERAL } else { vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL };
        if !b.exec.barriers.rendering {
            transition(b, x.image, want, storage);
        } else if i.layout != want {
            refuse!(b, "bind set: slot {}'s image {label} needs a barrier inside a begun render pass -- bind before the first draw", x.slot);
        }
        if storage {
            if set_draws {
                written(b, x.image);
            } else if !b.exec.barriers.compute_images.contains(&x.image) {
                let _ = b.exec.barriers.compute_images.try_push(x.image);
            }
        }
        let sampler = if storage {
            vk::Sampler::null()
        } else if x.sampler.is_null() {
            crate::pipeline::set_cache::nearest(b)
        } else {
            match b.res.samplers.get(x.sampler.0) {
                Some(s) => s.sampler,
                None => refuse!(b, "bind set: stale sampler on slot {}", x.slot),
            }
        };
        let view = view_of(sh, b, cx.lane, x.image, mip, storage);
        if view == vk::ImageView::null() {
            let label = ilabel(&b.res, x.image);
            refuse!(b, "bind set: slot {}'s image {label} has no view -- its alias group dropped it (logged above)", x.slot);
        }
        let ty = if storage { vk::DescriptorType::STORAGE_IMAGE } else { vk::DescriptorType::COMBINED_IMAGE_SAMPLER };
        push_key(keys, BindingKey {
            binding: first + x.slot,
            desc_type: ty.as_raw() as u32,
            layout: want.as_raw() as u32,
            _pad: 0,
            object: vk::Handle::as_raw(view),
            sampler: vk::Handle::as_raw(sampler),
            offset: 0,
            range: 0,
        });
    }
    Ok(())
}

/// Binds set 0 from one `BindSet`: a set from the cache, bound at the pass's or the current pipeline's point,
/// skipped when the same set with the same dynamic offsets is bound there already.
#[allow(clippy::too_many_arguments)]
fn bind_set(
    sh: &Shared,
    b: &mut Backend,
    cx: Ctx,
    head: &BindSetCmd,
    ubo: &[BufferBinding],
    ssbo: &[BufferBinding],
    tex: &[ImageBinding],
    imgs: &[ImageBinding],
) -> Outcome<()> {
    if head.set != 0 {
        refuse!(b, "bind set {}: only set 0 is bound from a list (set {BINDLESS_SET} is the bindless array)", head.set);
    }
    if ubo.len() > UNIFORM_SLOTS as usize || ssbo.len() > STORAGE_SLOTS as usize || tex.len() > SAMPLED_SLOTS as usize || imgs.len() > IMAGE_SLOTS as usize {
        refuse!(b, "bind set {}: more bindings than the set has slots", head.set);
    }
    let compute_point = !b.exec.state.in_render_pass && b.exec.state.current_compute;
    let set_draws = !compute_point;
    if !set_draws {
        b.exec.barriers.compute_bufs.clear();
        b.exec.barriers.compute_images.clear();
    }
    let dyn_ubos = crate::pipeline::set_cache::dyn_ubos(b).min(MAX_DYNAMIC_UBOS as u32);
    let mut dyn_offsets = [0u32; MAX_DYNAMIC_UBOS];
    let mut keys = core::mem::take(&mut b.exec.record.keys);
    keys.clear();
    let filled = buffer_keys(b, ubo, false, set_draws, dyn_ubos, &mut keys, &mut dyn_offsets)
        .and_then(|()| buffer_keys(b, ssbo, true, set_draws, dyn_ubos, &mut keys, &mut dyn_offsets))
        .and_then(|()| image_keys(sh, b, cx, tex, false, set_draws, &mut keys))
        .and_then(|()| image_keys(sh, b, cx, imgs, true, set_draws, &mut keys));
    let set = filled.and_then(|()| crate::pipeline::set_cache::set_for(sh, b, &keys));
    b.exec.record.keys = keys;
    let set = set?;
    let (point, layout) = if compute_point {
        (vk::PipelineBindPoint::COMPUTE, b.pipe.layouts.compute)
    } else {
        (vk::PipelineBindPoint::GRAPHICS, b.pipe.layouts.graphics)
    };
    let bound = BoundSet { set, layout, dyn_count: dyn_ubos, dyn_offsets };
    let s = &mut b.exec.state;
    let slot = if compute_point { &mut s.compute_set } else { &mut s.gfx_set };
    if *slot == Some(bound) {
        return Ok(());
    }
    // SAFETY: `cx.cmd` is recording; `set` is a live set of `layout`'s set 0 whose dynamic uniform buffers number
    // `dyn_ubos`, one offset each.
    unsafe { sh.gpu.device.cmd_bind_descriptor_sets(cx.cmd, point, layout, 0, &[set], &dyn_offsets[..dyn_ubos as usize]) };
    *slot = Some(bound);
    s.sets += 1;
    Ok(())
}

/// Hands images to the shaders that read them next.
fn read_images(b: &mut Backend, access: u8, images: &[ImageId]) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "ReadImages inside a render pass -- the hand-over is a barrier, which a pass forbids");
    }
    let access = crate::types::Access::from_u8(access).unwrap_or(crate::types::Access::SampledRead);
    let storage = matches!(access, crate::types::Access::StorageRead | crate::types::Access::StorageWrite);
    let to = if storage { vk::ImageLayout::GENERAL } else { vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL };
    for &id in images {
        let Some(i) = (!id.is_null()).then(|| img(b, id)).flatten() else {
            continue;
        };
        if let Some(why) = usage_missing(i.usage, storage) {
            let label = ilabel(&b.res, id);
            refuse!(b, "ReadImages: {label} {why}");
        }
        transition(b, id, to, access != crate::types::Access::StorageRead);
    }
    Ok(())
}

// ---- transfers ----

fn copy_image(sh: &Shared, b: &mut Backend, cx: Ctx, c: &CopyImageCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "CopyImage inside a render pass -- a copy is not a draw, and its barriers cannot run there");
    }
    let Some(s) = img(b, c.src) else {
        refuse!(b, "CopyImage: stale source image");
    };
    let Some(t) = img(b, c.dst) else {
        refuse!(b, "CopyImage: stale destination image");
    };
    let (sl, dl) = (ilabel(&b.res, c.src), ilabel(&b.res, c.dst));
    if c.w <= 0 || c.h <= 0 || c.d <= 0 {
        refuse!(b, "CopyImage {sl} to {dl}: a {}x{}x{} block", c.w, c.h, c.d);
    }
    if c.src == c.dst {
        refuse!(b, "CopyImage {sl} to itself: one image cannot be a transfer's source and destination at once");
    }
    if let Some(why) = update::image_copy_missing(s.usage, true) {
        refuse!(b, "CopyImage: {sl} {why}");
    }
    if let Some(why) = update::image_copy_missing(t.usage, false) {
        refuse!(b, "CopyImage: {dl} {why}");
    }
    let (sf, df) = (fmt_of(&s.desc), fmt_of(&t.desc));
    if convert::aspect(sf) != convert::aspect(df) {
        refuse!(b, "CopyImage {sl} ({sf:?}) to {dl} ({df:?}): different aspects");
    }
    if let Some(why) = size_mismatch_text(vk_copy_size_mismatch(s.desc.fmt, t.desc.fmt)) {
        refuse!(b, "CopyImage {sl} ({sf:?}) to {dl} ({df:?}): {why}");
    }
    let ext = vk_copy_dst_extent(s.desc.fmt, t.desc.fmt, c.w, c.h);
    if let Err(why) = inside(&s.desc, c.from, c.w, c.h, c.d) {
        refuse!(b, "CopyImage: the source block is {why} of {sl}");
    }
    if let Err(why) = inside(&t.desc, c.to, ext.w, ext.h, c.d) {
        refuse!(b, "CopyImage: the destination block is {why} of {dl}");
    }
    if let Some(g) = needs_full_alias_init(&b.res, c.dst) {
        let d = &t.desc;
        if !vk_covers_whole_mip(d.kind, d.w, d.h, d.d, c.to.mip, c.to.x, c.to.y, c.to.z, ext.w, ext.h, c.d) {
            refuse!(
                b,
                "CopyImage into aliased {dl} ({g}): partial region ({}, {}) {}x{} leaves uninitialized aliased memory/metadata after UNDEFINED transition",
                c.to.x,
                c.to.y,
                ext.w,
                ext.h
            );
        }
    }
    transition(b, c.src, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false);
    transition(b, c.dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cx.cmd);
    let (sd, td) = (&s.desc, &t.desc);
    if vk_copy_takes_blit(sh.gpu.d32_copies_blit, cx.on_async, sd.fmt, td.fmt, sd.samples, td.samples, c.d) {
        let corners = |o: vk::Offset3D| [o, vk::Offset3D { x: o.x + c.w, y: o.y + c.h, z: o.z + 1 }];
        let region = vk::ImageBlit {
            src_subresource: sub(sd, &c.from),
            src_offsets: corners(at(sd, &c.from)),
            dst_subresource: sub(td, &c.to),
            dst_offsets: corners(at(td, &c.to)),
        };
        // SAFETY: as the copy below, on the graphics queue; both images are single-sampled D32F, which the device
        // offers as a blit source and destination.
        unsafe {
            sh.gpu.device.cmd_blit_image(
                cx.cmd,
                s.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                t.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[region],
                vk::Filter::NEAREST,
            )
        };
        written(b, c.dst);
        return Ok(());
    }
    let region = vk::ImageCopy {
        src_subresource: sub(&s.desc, &c.from),
        src_offset: at(&s.desc, &c.from),
        dst_subresource: sub(&t.desc, &c.to),
        dst_offset: at(&t.desc, &c.to),
        extent: vk::Extent3D { width: c.w as u32, height: c.h as u32, depth: c.d as u32 },
    };
    // SAFETY: `cx.cmd` is recording outside rendering; both images are live, distinct, in the transfer layouts
    // just flushed, and both regions were checked inside their images.
    unsafe {
        sh.gpu.device.cmd_copy_image(
            cx.cmd,
            s.image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            t.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        )
    };
    written(b, c.dst);
    Ok(())
}

fn blit_image(sh: &Shared, b: &mut Backend, cx: Ctx, c: &BlitImageCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "BlitImage inside a render pass -- a blit is not a draw, and its barriers cannot run there");
    }
    if cx.on_async {
        refuse!(b, "BlitImage on the async compute queue, which cannot blit");
    }
    let Some(s) = img(b, c.src) else {
        refuse!(b, "BlitImage: stale source image");
    };
    let Some(t) = img(b, c.dst) else {
        refuse!(b, "BlitImage: stale destination image");
    };
    let (sl, dl) = (ilabel(&b.res, c.src), ilabel(&b.res, c.dst));
    let (f, to) = (c.from, c.to);
    if f.w <= 0 || f.h <= 0 || to.w <= 0 || to.h <= 0 {
        refuse!(b, "BlitImage {sl} to {dl}: {}x{} to {}x{}", f.w, f.h, to.w, to.h);
    }
    if s.desc.samples > 1 {
        refuse!(b, "BlitImage: {sl} is multisampled, and a resolve takes vkCmdResolveImage, which is not on this backend");
    }
    if c.src == c.dst {
        refuse!(b, "BlitImage {sl} to itself: one image cannot be a transfer's source and destination at once");
    }
    if let Some(why) = update::image_copy_missing(s.usage, true) {
        refuse!(b, "BlitImage: {sl} {why}");
    }
    if let Some(why) = update::image_copy_missing(t.usage, false) {
        refuse!(b, "BlitImage: {dl} {why}");
    }
    let (sf, df) = (fmt_of(&s.desc), fmt_of(&t.desc));
    if convert::aspect(sf) != convert::aspect(df) {
        refuse!(b, "BlitImage {sl} ({sf:?}) to {dl} ({df:?}): different aspects");
    }
    if let Err(why) = inside(&s.desc, ImageRegion { mip: 0, x: f.x, y: f.y, z: 0 }, f.w, f.h, 1) {
        refuse!(b, "BlitImage: the source rectangle is {why} of {sl}");
    }
    if let Err(why) = inside(&t.desc, ImageRegion { mip: 0, x: to.x, y: to.y, z: 0 }, to.w, to.h, 1) {
        refuse!(b, "BlitImage: the destination rectangle is {why} of {dl}");
    }
    if let Some(g) = needs_full_alias_init(&b.res, c.dst) {
        let d = &t.desc;
        if !vk_covers_whole_mip(d.kind, d.w, d.h, d.d, 0, to.x, to.y, 0, to.w, to.h, 1) {
            refuse!(
                b,
                "BlitImage into aliased {dl} ({g}): partial region ({}, {}) {}x{} leaves uninitialized aliased memory/metadata after UNDEFINED transition",
                to.x,
                to.y,
                to.w,
                to.h
            );
        }
    }
    transition(b, c.src, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false);
    transition(b, c.dst, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cx.cmd);
    let layers = |d: &ImageDescFfi| vk::ImageSubresourceLayers {
        aspect_mask: convert::aspect(fmt_of(d)),
        mip_level: 0,
        base_array_layer: 0,
        layer_count: 1,
    };
    let region = vk::ImageBlit {
        src_subresource: layers(&s.desc),
        src_offsets: blit_corners(f, images::flip_height(b, c.src)),
        dst_subresource: layers(&t.desc),
        dst_offsets: blit_corners(to, images::flip_height(b, c.dst)),
    };
    let filter = if vk_blit_filter_is_linear(c.filter == Filter::Linear as u8, s.desc.fmt) { vk::Filter::LINEAR } else { vk::Filter::NEAREST };
    // SAFETY: `cx.cmd` is recording outside rendering on the graphics queue; both images are live, distinct, in
    // the transfer layouts just flushed, single-sampled at the source, and both rectangles lie inside mip 0.
    unsafe {
        sh.gpu.device.cmd_blit_image(
            cx.cmd,
            s.image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            t.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
            filter,
        )
    };
    written(b, c.dst);
    Ok(())
}

fn clear_image(sh: &Shared, b: &mut Backend, cx: Ctx, id: ImageId) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "ClearImage inside a render pass");
    }
    let Some(i) = img(b, id) else {
        refuse!(b, "ClearImage: stale image");
    };
    let label = ilabel(&b.res, id);
    let f = fmt_of(&i.desc);
    if f.is_depth() {
        refuse!(b, "ClearImage: {label} is not a colour image");
    }
    if f.is_compressed() {
        refuse!(b, "ClearImage: {label} is {f:?}, a block format, which vkCmdClearColorImage cannot write");
    }
    if let Some(why) = update::image_copy_missing(i.usage, false) {
        refuse!(b, "ClearImage: {label} {why} -- a clear outside a pass is a transfer");
    }
    transition(b, id, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cx.cmd);
    let range = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: vk::REMAINING_MIP_LEVELS,
        base_array_layer: 0,
        layer_count: vk::REMAINING_ARRAY_LAYERS,
    };
    // SAFETY: `cx.cmd` is recording outside rendering; the image is live, colour, uncompressed, made for
    // transfer writes, and in TRANSFER_DST_OPTIMAL after the flush.
    unsafe {
        sh.gpu.device.cmd_clear_color_image(
            cx.cmd,
            i.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &vk::ClearColorValue { float32: [0.0; 4] },
            &[range],
        )
    };
    written(b, id);
    Ok(())
}

fn clear_depth_layers(sh: &Shared, b: &mut Backend, cx: Ctx, c: &ClearDepthCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "ClearDepthLayers inside a render pass");
    }
    let Some(i) = img(b, c.image) else {
        refuse!(b, "ClearDepthLayers: stale image");
    };
    let label = ilabel(&b.res, c.image);
    let f = fmt_of(&i.desc);
    if !f.is_depth() {
        refuse!(b, "ClearDepthLayers: {label} is not a depth image");
    }
    if let Some(why) = update::image_copy_missing(i.usage, false) {
        refuse!(b, "ClearDepthLayers: {label} {why} -- a clear outside a pass is a transfer");
    }
    let total = layers_of(i.desc.kind, i.desc.layers);
    if !vk_clear_depth_layers_valid(c.first, c.layers, total) {
        refuse!(b, "ClearDepthLayers: layers {}..{} of {label}, which has {total}", c.first, c.first.saturating_add(c.layers) - 1);
    }
    transition(b, c.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, true);
    barriers::flush(sh, b, cx.cmd);
    let range = vk::ImageSubresourceRange {
        aspect_mask: convert::aspect(f),
        base_mip_level: 0,
        level_count: vk::REMAINING_MIP_LEVELS,
        base_array_layer: c.first as u32,
        layer_count: c.layers as u32,
    };
    let depth = if c.depth.is_finite() { c.depth.clamp(0.0, 1.0) } else { 1.0 };
    // SAFETY: `cx.cmd` is recording outside rendering; the image is a live depth image in TRANSFER_DST_OPTIMAL
    // after the flush, and the layer range was checked inside it; the depth value lies in 0..=1.
    unsafe {
        sh.gpu.device.cmd_clear_depth_stencil_image(
            cx.cmd,
            i.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &vk::ClearDepthStencilValue { depth, stencil: 0 },
            &[range],
        )
    };
    written(b, c.image);
    Ok(())
}

fn generate_mips(sh: &Shared, b: &mut Backend, cx: Ctx, id: ImageId) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "GenerateMips inside a render pass");
    }
    if cx.on_async {
        refuse!(b, "GenerateMips on the async compute queue, which cannot blit");
    }
    let Some(i) = img(b, id) else {
        refuse!(b, "GenerateMips: stale image");
    };
    if i.desc.mips <= 1 {
        return Ok(());
    }
    if !update::blit_mips(sh, b, cx.cmd, id) {
        return Err(logged(b));
    }
    written(b, id);
    Ok(())
}

fn copy_to_buffer(sh: &Shared, b: &mut Backend, cx: Ctx, c: &CopyToBufferCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "CopyImageToBuffer inside a render pass");
    }
    let Some(s) = img(b, c.src) else {
        refuse!(b, "CopyImageToBuffer: stale image");
    };
    let Some((db, size, ..)) = buf(b, c.dst) else {
        refuse!(b, "CopyImageToBuffer: stale buffer");
    };
    let (sl, dl) = (ilabel(&b.res, c.src), blabel(&b.res, c.dst));
    if c.w <= 0 || c.h <= 0 {
        refuse!(b, "CopyImageToBuffer {sl}: a {}x{} block", c.w, c.h);
    }
    if let Err(why) = inside(&s.desc, c.from, c.w, c.h, 1) {
        refuse!(b, "CopyImageToBuffer: the block is {why} of {sl}");
    }
    if let Some(why) = update::image_copy_missing(s.usage, true) {
        refuse!(b, "CopyImageToBuffer: {sl} {why}");
    }
    let bytes = vk_level_bytes(s.desc.kind, s.desc.fmt, c.w, c.h, 1, 0);
    if !update::image_block_fits(c.offset, bytes, size) {
        refuse!(b, "CopyImageToBuffer: {bytes} bytes at {} are outside {dl}'s {size}, or start off a word", c.offset);
    }
    transition(b, c.src, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, false);
    barriers::use_buffer(b, c.dst, crate::types::Access::CopyDst);
    touch_buf(b, c.dst);
    barriers::flush(sh, b, cx.cmd);
    let f = fmt_of(&s.desc);
    // a buffer copy names one aspect: a depth-stencil image's depth (Vulkan refuses both at once)
    let mut sub_ = sub(&s.desc, &c.from);
    sub_.aspect_mask = if f.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
    let region = vk::BufferImageCopy {
        buffer_offset: c.offset as u64,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_subresource: sub_,
        image_offset: at(&s.desc, &c.from),
        image_extent: vk::Extent3D { width: c.w as u32, height: c.h as u32, depth: 1 },
    };
    // SAFETY: `cx.cmd` is recording outside rendering; the image is live in TRANSFER_SRC_OPTIMAL after the flush,
    // the block lies inside it, and the packed bytes lie inside the live buffer from a word.
    unsafe { sh.gpu.device.cmd_copy_image_to_buffer(cx.cmd, s.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, db, &[region]) };
    barriers::use_buffer(b, c.dst, crate::types::Access::HostRead);
    Ok(())
}

fn copy_buffer(sh: &Shared, b: &mut Backend, cx: Ctx, c: &CopyBufferCmd) -> Outcome<()> {
    if b.exec.state.in_render_pass {
        refuse!(b, "CopyBuffer inside a render pass");
    }
    let Some((sb, ssize, susage, smem)) = buf(b, c.src) else {
        refuse!(b, "CopyBuffer: stale source buffer");
    };
    let Some((db, dsize, ..)) = buf(b, c.dst) else {
        refuse!(b, "CopyBuffer: stale destination buffer");
    };
    let (sl, dl) = (blabel(&b.res, c.src), blabel(&b.res, c.dst));
    if let Some(why) = buffer_copy_missing(susage, smem) {
        refuse!(b, "CopyBuffer: {sl} {why}");
    }
    if !vk_copy_buf_range_valid(c.src_offset, c.dst_offset, c.bytes, ssize, dsize) {
        refuse!(b, "CopyBuffer: {} bytes from {sl} at {} to {dl} at {}, in whole words", c.bytes, c.src_offset, c.dst_offset);
    }
    if c.src == c.dst && ranges_overlap(c.src_offset, c.dst_offset, c.bytes) {
        refuse!(b, "CopyBuffer: {} bytes from {sl} at {} to itself at {} overlap", c.bytes, c.src_offset, c.dst_offset);
    }
    barriers::use_buffer(b, c.src, crate::types::Access::CopySrc);
    touch_buf(b, c.src);
    barriers::use_buffer(b, c.dst, crate::types::Access::CopyDst);
    touch_buf(b, c.dst);
    barriers::flush(sh, b, cx.cmd);
    let region = vk::BufferCopy { src_offset: c.src_offset as u64, dst_offset: c.dst_offset as u64, size: c.bytes as u64 };
    // SAFETY: `cx.cmd` is recording outside rendering; both buffers are live and both ranges lie inside them in
    // whole words, apart when the two are one buffer.
    unsafe { sh.gpu.device.cmd_copy_buffer(cx.cmd, sb, db, &[region]) };
    barriers::use_buffer(b, c.dst, crate::types::Access::HostRead);
    Ok(())
}

// ---- labels ----

fn begin_label(sh: &Shared, b: &mut Backend, cx: Ctx, name: &str) {
    labels::begin(sh, &mut b.dev.labels, cx.cmd, name);
    let can_fill = !b.exec.barriers.rendering && !cx.on_async;
    fault::record_crumb(sh, b, cx.cmd, name.as_bytes(), false, can_fill);
    if !cx.on_async {
        timing::pass_begin(sh, b, cx.cmd, name.as_bytes());
    }
}

/// Closes a label the list opened; the list's own (depth 1) stays open until its end.
fn end_label(sh: &Shared, b: &mut Backend, cx: Ctx) {
    if b.dev.labels.depth > 1 {
        labels::end(sh, &mut b.dev.labels, cx.cmd);
    }
    if !cx.on_async {
        timing::pass_end(sh, b, cx.cmd);
    }
}

// ---- one list ----

/// A command's op number (the wire's), for the per-op timing.
const fn op_index(c: &Cmd<'_>) -> usize {
    match c {
        Cmd::End => 0,
        Cmd::BeginRenderPass { .. } => 1,
        Cmd::EndRenderPass => 2,
        Cmd::SetPipeline(_) => 3,
        Cmd::SetViewport(_) => 4,
        Cmd::SetScissor(_) => 5,
        Cmd::SetDepthBias(_) => 6,
        Cmd::BindSet { .. } => 7,
        Cmd::BindIndexBuffer(_) => 8,
        Cmd::Draw(_) => 9,
        Cmd::DrawIndexed(_) => 10,
        Cmd::DrawIndexedIndirect(_) => 11,
        Cmd::Dispatch(_) => 12,
        Cmd::CopyImage(_) => 13,
        Cmd::BlitImage(_) => 14,
        Cmd::UpdateBuffer { .. } => 15,
        Cmd::ZeroBuffer(_) => 16,
        Cmd::PushConstants { .. } => 17,
        Cmd::BindVertexBuffer(_) => 18,
        Cmd::DrawIndexedMulti { .. } => 19,
        Cmd::SetDepthState(_) => 20,
        Cmd::SetRasterState(_) => 21,
        Cmd::SetDepthRange(_) => 22,
        Cmd::ReadImages { .. } => 23,
        Cmd::DrawIndirect(_) => 24,
        Cmd::CopyImageToBuffer(_) => 25,
        Cmd::ClearImage(_) => 26,
        Cmd::GenerateMips(_) => 27,
        Cmd::BeginLabel(_) => 28,
        Cmd::EndLabel => 29,
        Cmd::Upscale(_) => 30,
        Cmd::CopyBuffer(_) => 31,
        Cmd::DrawMeshTasks(_) => 32,
        Cmd::DepthOfField(_) => 33,
        Cmd::ClearDepthLayers(_) => 34,
        Cmd::FrameGenPrepare(_) => 35,
        Cmd::SetViewportShift(_) => 36,
    }
}

/// Records one command.
fn record_one(sh: &Shared, b: &mut Backend, cx: Ctx, c: Cmd<'_>) -> Outcome<()> {
    match c {
        Cmd::End => Ok(()),
        Cmd::BeginRenderPass { pass, colors } => begin_pass(sh, b, cx, &pass, colors),
        Cmd::EndRenderPass => end_pass(sh, b, cx),
        Cmd::SetPipeline(id) => set_pipeline(sh, b, cx, id),
        Cmd::SetViewport(r) => {
            viewport(sh, b, cx, r);
            Ok(())
        }
        Cmd::SetScissor(r) => {
            scissor(sh, b, cx, r);
            Ok(())
        }
        Cmd::SetDepthBias(d) => {
            depth_bias(sh, b, cx, d.factor, d.units);
            Ok(())
        }
        Cmd::BindSet { head, uniforms, storage, sampled, storage_images } => {
            bind_set(sh, b, cx, &head, uniforms, storage, sampled, storage_images)
        }
        Cmd::BindIndexBuffer(x) => index_buffer(sh, b, cx, &x),
        Cmd::Draw(d) => draw(sh, b, cx, &d),
        Cmd::DrawIndexed(d) => draw_indexed(sh, b, cx, &d),
        Cmd::DrawIndexedIndirect(d) => indirect(sh, b, cx, &d, true),
        Cmd::Dispatch(d) => dispatch(sh, b, cx, &d),
        Cmd::CopyImage(x) => copy_image(sh, b, cx, &x),
        Cmd::BlitImage(x) => blit_image(sh, b, cx, &x),
        Cmd::UpdateBuffer { head, bytes } => {
            let in_pass = b.exec.barriers.rendering;
            if !update::update_buffer(sh, b, cx.cmd, in_pass, &head, bytes) {
                return Err(logged(b));
            }
            touch_buf(b, head.buffer);
            Ok(())
        }
        Cmd::ZeroBuffer(z) => {
            let in_pass = b.exec.barriers.rendering;
            if !update::zero_buffer(sh, b, cx.cmd, in_pass, &z) {
                return Err(logged(b));
            }
            touch_buf(b, z.buffer);
            Ok(())
        }
        Cmd::PushConstants { head, bytes } => push(sh, b, cx, head.offset, bytes),
        Cmd::BindVertexBuffer(x) => vertex_buffer(sh, b, cx, &x),
        Cmd::DrawIndexedMulti { head: _, counts, first_indices, base_vertices } => {
            draw_multi(sh, b, cx, counts, first_indices, base_vertices)
        }
        Cmd::SetDepthState(d) => {
            depth_state(sh, b, cx, d);
            Ok(())
        }
        Cmd::SetRasterState(r) => {
            raster(sh, b, cx, r);
            Ok(())
        }
        Cmd::SetDepthRange(r) => {
            depth_range(sh, b, cx, r.min, r.max);
            Ok(())
        }
        Cmd::SetViewportShift(s) => {
            viewport_shift(sh, b, cx, s.x, s.y);
            Ok(())
        }
        Cmd::ReadImages { head, images } => read_images(b, head.access, images),
        Cmd::DrawIndirect(d) => indirect(sh, b, cx, &d, false),
        Cmd::CopyImageToBuffer(x) => copy_to_buffer(sh, b, cx, &x),
        Cmd::ClearImage(id) => clear_image(sh, b, cx, id),
        Cmd::GenerateMips(id) => generate_mips(sh, b, cx, id),
        Cmd::BeginLabel(name) => {
            begin_label(sh, b, cx, name);
            Ok(())
        }
        Cmd::EndLabel => {
            end_label(sh, b, cx);
            Ok(())
        }
        Cmd::Upscale(u) => {
            let r = upscale::run(sh, b, cx.cmd, cx.on_async, &u);
            after_ffx(sh, b, cx);
            r
        }
        Cmd::CopyBuffer(x) => copy_buffer(sh, b, cx, &x),
        Cmd::DrawMeshTasks(d) => draw_mesh(sh, b, cx, &d),
        Cmd::DepthOfField(d) => {
            let r = dof::run(sh, b, cx.cmd, cx.on_async, &d);
            after_ffx(sh, b, cx);
            r
        }
        Cmd::ClearDepthLayers(x) => clear_depth_layers(sh, b, cx, &x),
        Cmd::FrameGenPrepare(f) => {
            let r = frame_gen::prepare(sh, b, cx.cmd, cx.on_async, &f);
            after_ffx(sh, b, cx);
            r
        }
    }
}

/// After an FFX effect's command: the effect bound its own pipelines, sets and dynamic state on the compute
/// point, so the state cache forgets what it bound and the bindless set goes back at its slot there. Harmless
/// when the command was refused before dispatching.
fn after_ffx(sh: &Shared, b: &mut Backend, cx: Ctx) {
    b.exec.state.invalidate();
    let set = b.res.bindless.set;
    if set == vk::DescriptorSet::null() {
        return;
    }
    let layout = b.pipe.layouts.graphics;
    // SAFETY: `cx.cmd` is recording; the bindless set is live and laid out as set BINDLESS_SET of the shared layout.
    unsafe {
        sh.gpu.device.cmd_bind_descriptor_sets(cx.cmd, vk::PipelineBindPoint::COMPUTE, layout, BINDLESS_SET, &[set], &[])
    };
}

/// The clock readings a recording leaves for its submit's phase split.
#[derive(Clone, Copy, Default)]
struct BodyMarks {
    /// Ticks the pending uploads took to record (graphics lane; 0 on the async lane).
    flush: i64,
    /// When the list's own commands began.
    body_at: i64,
}

/// Records the body of one list into `cx.cmd`: its label and breadcrumb, the bindless set, the pending uploads
/// (graphics), then every command. Ends any rendering still open.
fn record_body(sh: &Shared, b: &mut Backend, cx: Ctx, bytes: &[u8], name: &str, marks: &mut BodyMarks) -> Outcome<()> {
    let s = &mut b.exec.state;
    s.reset();
    s.layout = b.pipe.layouts.graphics;
    labels::begin(sh, &mut b.dev.labels, cx.cmd, name);
    fault::record_crumb(sh, b, cx.cmd, name.as_bytes(), true, !cx.on_async);
    let dev = &sh.gpu.device;
    let set = b.res.bindless.set;
    if set != vk::DescriptorSet::null() {
        let layout = b.pipe.layouts.graphics;
        if !cx.on_async {
            // SAFETY: `cx.cmd` is recording on the graphics queue; the bindless set is live and laid out as set
            // BINDLESS_SET of the shared layout.
            unsafe { dev.cmd_bind_descriptor_sets(cx.cmd, vk::PipelineBindPoint::GRAPHICS, layout, BINDLESS_SET, &[set], &[]) };
        }
        // SAFETY: as above, at the compute bind point (both queues run compute).
        unsafe { dev.cmd_bind_descriptor_sets(cx.cmd, vk::PipelineBindPoint::COMPUTE, layout, BINDLESS_SET, &[set], &[]) };
    }
    b.exec.state.invalidate();
    if cx.on_async {
        marks.body_at = monotonic_ticks();
    } else {
        let t = monotonic_ticks();
        update::flush(sh, b, cx.cmd);
        marks.body_at = monotonic_ticks();
        marks.flush = marks.body_at.saturating_sub(t);
    }
    if let Some(kind) = b.exec.record.refuse_once.take() {
        return Err(b.faults.count_only(kind));
    }
    let mut r = Reader::new(bytes)?;
    let (ops_timed, ops_to) = (timing::ops_timed(b), b.exec.record.ops_to);
    let mut out = Ok(());
    loop {
        let at = r.offset();
        let c = match r.next() {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(_) => {
                out = Err(b.faults.note(Refusal::BadArg, format_args!("list {name}: malformed command at byte {at}")));
                break;
            }
        };
        if !matches!(c, Cmd::UpdateBuffer { .. } | Cmd::ZeroBuffer(_)) {
            update::end_run(b);
        }
        let op = op_index(&c);
        let timed = ops_timed && at < ops_to;
        let t0 = if timed { monotonic_ticks() } else { 0 };
        let done = record_one(sh, b, cx, c);
        if timed {
            timing::note_op(b, op, monotonic_ticks().saturating_sub(t0));
        }
        if done.is_err() {
            out = done;
            break;
        }
    }
    update::end_run(b);
    if out.is_ok() && b.exec.barriers.has_crossed {
        out = Err(b.faults.note(Refusal::BadArg, format_args!("list {name}: {}", b.exec.barriers.crossed.as_str())));
    }
    if b.exec.barriers.rendering {
        // SAFETY: `cx.cmd` is inside the dynamic rendering a pass began and never ended.
        unsafe { dev.cmd_end_rendering(cx.cmd) };
    }
    b.exec.state.in_render_pass = false;
    b.exec.barriers.rendering = false;
    out
}

/// Ends the recording of a list and queues it: flushed barriers, the pass timer closed, every label it left open
/// ended. Returns the stamp it signals, or why it did not reach the queue.
fn finish(sh: &Shared, b: &mut Backend, cx: Ctx, slot: usize, recorded: Outcome<()>, name: &str, beside: bool) -> Outcome<u64> {
    let ok = recorded.is_ok();
    if ok {
        barriers::flush(sh, b, cx.cmd);
    }
    if !cx.on_async {
        timing::pass_close_pending(sh, b, cx.cmd);
        timing::time_end(sh, b, slot, cx.cmd, ok);
    }
    let open = labels::end_all(sh, &mut b.dev.labels, cx.cmd);
    labels::note_leak(&mut b.dev.labels, name, open);
    // SAFETY: `cx.cmd` is recording, outside any rendering (ended above).
    let ended = unsafe { sh.gpu.device.end_command_buffer(cx.cmd) };
    recorded?;
    if let Err(r) = ended {
        return Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkEndCommandBuffer returned {r:?}")));
    }
    if cx.on_async {
        return sync::submit_async(sh, b, cx.cmd, Some(slot), name);
    }
    let wait = if b.dev.sync.timeline.acquire_touched { sync::acquire_wait(b) } else { vk::Semaphore::null() };
    let s = GraphicsSubmit {
        wait,
        waits_acquire: wait != vk::Semaphore::null(),
        beside_asked: beside,
        ..GraphicsSubmit::plain(cx.cmd, Some(slot), name)
    };
    sync::submit_graphics(sh, b, &s)
}

/// Records and submits one list; the WhenDone `tokens` ride on it (always completed exactly once, see the
/// module docs). Returns the stamp the list signals on its lane. `flags`: ASYNC puts it on the async
/// compute lane (falls back to graphics without one), BESIDE submits beside a held frame, HOLD_FOR_PRESENT
/// holds it for the present (then the stamp is the graphics submit it will ride, one past the current).
pub(crate) fn submit(
    sh: &Shared,
    b: &mut Backend,
    bytes: &[u8],
    name: &str,
    tokens: &[u32],
    flags: SubmitFlags,
) -> Outcome<u64> {
    if b.exec.record.recording {
        b.dev.sync.ledger.refuse(tokens);
        return Err(b.faults.note(
            Refusal::Reentered,
            format_args!("list {name}: submitted while another list is being recorded"),
        ));
    }
    if flags.contains(SubmitFlags::HOLD_FOR_PRESENT) {
        hold_or_append(sh, b, bytes, tokens)?;
        return Ok(sync::submits(b, Lane::Graphics).saturating_add(1));
    }
    let on_async = flags.contains(SubmitFlags::ASYNC) && sh.gpu.queues.async_compute.is_some();
    let lane = if on_async { Lane::Async } else { Lane::Graphics };
    let t0 = monotonic_ticks();
    // a held list that was refused logged why and settled its own tokens; this list still runs
    let _ = submit_held(sh, b, None);
    let mut phases = SubmitPhaseTicks { submit_held: monotonic_ticks().saturating_sub(t0), ..SubmitPhaseTicks::default() };
    if on_async && (b.exec.update.pending() || b.dev.sync.timeline.shipped_join != 0) {
        // the uploads (and the transfer join) ride the graphics timeline, which the async submit waits
        if let Err(e) = crate::resources::copy::one_shot(sh, b, "vulkan uploads", |_, _, _| true) {
            b.dev.sync.ledger.refuse(tokens);
            return Err(e);
        }
    }
    let n = match stream::body_len(bytes) {
        Ok(n) => n,
        Err(e) => {
            b.dev.sync.ledger.refuse(tokens);
            if !on_async {
                timing::note_submit(b, phases, monotonic_ticks().saturating_sub(t0));
            }
            return Err(b.faults.note(Refusal::BadArg, format_args!("list {name}: malformed command at byte {}", e.at)));
        }
    };
    let body = &bytes[..n];
    // A stream not on an 8-byte base is copied into the recorder's word buffer (kept between lists).
    let mut align = core::mem::take(&mut b.exec.record.align);
    let framed = stream::framed(body);
    if !framed {
        align.clear();
        align.resize(n.div_ceil(8), 0);
        bytemuck::cast_slice_mut::<u64, u8>(&mut align)[..n].copy_from_slice(body);
    }
    let framed_body = if framed { body } else { &bytemuck::cast_slice::<u64, u8>(&align)[..n] };
    let mut again = false;
    let mut r = submit_framed(sh, b, framed_body, name, tokens, lane, flags, &mut phases, Some(&mut again));
    if let (true, Err(first)) = (again, r) {
        // The list is whole and nothing it names has gone, so it is recorded once more with the queue idle and
        // its staging back. Its tokens were left open for this: they settle with the second try, or here.
        r = match make_room(sh, b) {
            Ok(()) => submit_framed(sh, b, framed_body, name, tokens, lane, flags, &mut phases, None),
            Err(e) => {
                b.dev.sync.ledger.refuse(tokens);
                Err(e)
            }
        };
        note_retry(b, name, first, r.is_ok());
    }
    b.exec.record.align = align;
    if !on_async {
        // the phases of the last graphics submit, for the slow-frame line
        timing::note_submit(b, phases, monotonic_ticks().saturating_sub(t0));
    }
    r
}

/// Between two tries at one list: what the refused try staged goes out in a submit of its own with the uploads
/// still queued, that submit is waited out, and the staging it read comes back. Every earlier graphics submit has
/// finished by then, so what they held is free too.
fn make_room(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let stamp = crate::resources::copy::one_shot(sh, b, "room for a retry", |_, _, _| true)?;
    sync::wait_lane(sh, b, Lane::Graphics, stamp)?;
    // the wait was on the semaphore itself: inside a frame the lane's reading is held at the frame's start, and a
    // block released against that reading would not come back
    b.res.staging.release(stamp);
    crate::resources::copy::settle(sh, b);
    Ok(())
}

/// Counts a list recorded twice and says so at the first, second, fourth, eighth... so a refusal that comes
/// back every frame cannot fill the log.
fn note_retry(b: &mut Backend, name: &str, first: Refusal, landed: bool) {
    let rec = &mut b.exec.record;
    rec.retried = rec.retried.saturating_add(1);
    let n = rec.retried;
    if !n.is_power_of_two() {
        return;
    }
    let mut l = crate::error::LineBuf::new();
    let _ = core::fmt::Write::write_fmt(
        &mut l,
        format_args!(
            "VkBackend: list {name} was refused ({first:?}, logged above) and recorded again once the queue was idle -- {} ({n} list(s) retried so far; said at 1, 2, 4, 8...)",
            if landed { "it reached the queue, nothing it carried was lost" } else { "it was refused again and is dropped" },
        ),
    );
    cx_host::runtime::log::global_always(l.as_str());
}

/// [`submit`] of a validated, framed body on `lane`. With `retry`, a graphics list refused for a
/// [`Refusal::transient`] reason leaves its tokens open and sets the flag: the caller records it again or settles
/// them. `phases` takes the ticks each step took: the slot, the
/// optimised-pipeline swap, the upload flush, the list's own commands, the staging trim, the finish (end, queue
/// submit and commit, the trim included), and under `begin_other` whatever else ran before the commands.
#[allow(clippy::too_many_arguments)]
fn submit_framed(
    sh: &Shared,
    b: &mut Backend,
    body: &[u8],
    name: &str,
    tokens: &[u32],
    lane: Lane,
    flags: SubmitFlags,
    phases: &mut SubmitPhaseTicks,
    retry: Option<&mut bool>,
) -> Outcome<u64> {
    let on_async = lane == Lane::Async;
    let t_begin = monotonic_ticks();
    if !on_async {
        // a group the frame's end found oversized or spilled moves before the list that would read it records
        crate::resources::alias::shrink_groups(sh, b);
    }
    let t_slot = monotonic_ticks();
    let taken = sync::take_slot(sh, b, lane);
    phases.slot = monotonic_ticks().saturating_sub(t_slot);
    let (slot, sc) = match taken {
        Ok(s) => s,
        Err(e) => {
            b.dev.sync.ledger.refuse(tokens);
            return Err(e);
        }
    };
    let dev = &sh.gpu.device;
    // SAFETY: take_slot hands out a slot whose last submit has finished, so nothing in its pool is pending.
    if let Err(r) = unsafe { dev.reset_command_pool(sc.pool, vk::CommandPoolResetFlags::empty()) } {
        b.dev.sync.ledger.refuse(tokens);
        return Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkResetCommandPool returned {r:?}")));
    }
    let bi = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the buffer was just reset with its pool; `bi` lives across the call.
    if let Err(r) = unsafe { dev.begin_command_buffer(sc.cmd, &bi) } {
        b.dev.sync.ledger.refuse(tokens);
        return Err(b.faults.note(Refusal::Driver, format_args!("{name}: vkBeginCommandBuffer returned {r:?}")));
    }
    purge_views(b);
    let beside_asked = flags.contains(SubmitFlags::BESIDE);
    let beside = sync::begin_recording(b, lane, beside_asked);
    b.exec.record.recording = true;
    b.exec.record.touched_bufs.clear();
    b.exec.record.touched_imgs.clear();
    barriers::begin(sh, b, on_async, beside);
    barriers::resync(sh, b, sc.cmd);
    let cx = Ctx { cmd: sc.cmd, lane, on_async };
    if !on_async {
        timing::time_begin(sh, b, slot, sc.cmd);
        let t = monotonic_ticks();
        let _ = crate::pipeline::library::swap_optimised(sh, b);
        phases.swap_opt = monotonic_ticks().saturating_sub(t);
        crate::device::slow::note_swap(b, phases.swap_opt);
    }
    let mut marks = BodyMarks::default();
    let recorded = record_body(sh, b, cx, body, name, &mut marks);
    let t_finish = monotonic_ticks();
    // the list's own commands: the uploads flushed at its head are counted apart
    let ticks = t_finish.saturating_sub(marks.body_at);
    phases.flush = marks.flush;
    phases.body = ticks;
    phases.begin_other =
        marks.body_at.saturating_sub(t_begin).saturating_sub(phases.slot).saturating_sub(phases.swap_opt).saturating_sub(phases.flush).max(0);
    let sent = finish(sh, b, cx, slot, recorded, name, beside_asked);
    match sent {
        Ok(stamp) => {
            barriers::commit(b);
            if !on_async {
                update::commit(b);
                let t = monotonic_ticks();
                crate::resources::copy::sealed(sh, b, stamp);
                phases.trim = monotonic_ticks().saturating_sub(t);
                // a list meant for the async lane is beside the frame, wherever it ran
                if !flags.contains(SubmitFlags::ASYNC) {
                    sync::note_mid_frame_submit(b, name);
                }
            }
            stamp_uses(b, lane, stamp);
        }
        Err(_) => {
            if !on_async {
                timing::submit_failed(b, slot);
                b.dev.sync.timeline.acquire_touched = false;
            }
            barriers::undo(b);
            update::unwind(b);
            b.res.staging.unwind();
        }
    }
    match (sent, retry) {
        (Err(e), Some(again)) if !on_async && e.transient() => *again = true,
        _ => sync::settle_tokens(b, lane, sent, tokens),
    }
    sync::end_recording(b);
    b.exec.record.recording = false;
    b.exec.record.touched_bufs.clear();
    b.exec.record.touched_imgs.clear();
    let (retired, made) = crate::pipeline::set_cache::take_counts(b);
    timing::note_sets_retired(b, u32::try_from(retired).unwrap_or(0));
    let (sets, draws) = (b.exec.state.sets, b.exec.state.draws);
    timing::note_translate(b, ticks, sets, i32::try_from(made).unwrap_or(i32::MAX), draws);
    phases.finish = monotonic_ticks().saturating_sub(t_finish);
    sent
}

/// A submitted list's buffers and images are in use until `stamp` passes on `lane` (their `last_use`, on the
/// graphics timeline).
fn stamp_uses(b: &mut Backend, lane: Lane, stamp: u64) {
    // the async lane's stamps are on its own timeline: hold its resources to the next graphics submit, which
    // joins it
    let at = if lane == Lane::Graphics { stamp } else { sync::submits(b, Lane::Graphics).saturating_add(1) };
    let rec = &mut b.exec.record;
    for &id in &rec.touched_bufs {
        if let Some(x) = b.res.buffers.get_mut(id.0) {
            x.last_use = x.last_use.max(at);
        }
    }
    for &id in &rec.touched_imgs {
        if let Some(i) = b.res.images.get_mut(id.0) {
            i.last_use = i.last_use.max(at);
        }
    }
}

/// Queues the list held for the present, if one is, ahead of a list that must follow it. The held storage goes
/// back to the recorder with its capacity. The present's own work is a second submit after this one, so
/// `_swap` (the window image a present names) is not read here.
pub(crate) fn submit_held(sh: &Shared, b: &mut Backend, _swap: Option<u32>) -> Outcome<()> {
    if !b.exec.record.holds() || b.exec.record.recording {
        return Ok(());
    }
    let mut bytes = core::mem::take(&mut b.exec.record.held);
    let mut tokens = core::mem::take(&mut b.exec.record.held_tokens);
    // the frame that handed the list over was timed or not; the frame is over by now and its latch is down
    let latch = timing::time_frame(b);
    let ops_latch = timing::time_ops(b);
    if core::mem::take(&mut b.exec.record.held_timed) {
        timing::set_time_frame(b, true);
    }
    // its commands were asked to be timed one by one or not, as far as the lists handed over under that ask reach
    b.exec.record.ops_to = core::mem::take(&mut b.exec.record.held_ops_to);
    timing::set_time_ops(b, b.exec.record.ops_to != 0);
    let r = submit(sh, b, &bytes, "held for present", &tokens, SubmitFlags::empty());
    timing::set_time_frame(b, latch);
    timing::set_time_ops(b, ops_latch);
    b.exec.record.ops_to = usize::MAX;
    if b.exec.record.held.is_empty() && b.exec.record.held_tokens.is_empty() {
        bytes.clear();
        tokens.clear();
        b.exec.record.held = bytes;
        b.exec.record.held_tokens = tokens;
    }
    sync::held_submitted(b, r.is_ok());
    if let Err(e) = r {
        // the first refusal is the cause; a later one is downstream of it
        if b.exec.record.held_dropped.is_none() {
            b.exec.record.held_dropped = Some(e);
            note_dropped(b, e);
        }
    }
    r.map(|_| ())
}

/// Says why the frame's list was refused when the fault log no longer does: a refusal that will not pass ends the
/// renderer, and its reason must not be one of those only counted. A lost device says so itself.
fn note_dropped(b: &Backend, why: Refusal) {
    if why.transient() || why == Refusal::DeviceLost {
        return;
    }
    let Some(reason) = b.faults.last_unlogged() else {
        return;
    };
    let mut l = crate::error::LineBuf::new();
    let _ = core::fmt::Write::write_fmt(
        &mut l,
        format_args!("VkBackend: REFUSED {reason} -- it ended the list held for present ({why:?}, refusal {} since launch)", b.faults.count()),
    );
    cx_host::runtime::log::global_always(l.as_str());
}

/// Holds a list to run in the present's submit. A list already held is queued first, so the two reach the queue
/// in the order they were handed over; false (the tokens completed never-ran) only when that one could not go
/// because a list is being recorded. The stream is validated now, so a malformed list never waits for the
/// present.
pub(crate) fn hold_for_present(sh: &Shared, b: &mut Backend, bytes: &[u8], tokens: &[u32]) -> Outcome<bool> {
    // a refused earlier list logged why and settled its tokens; this one is still held
    let _ = submit_held(sh, b, None);
    if b.exec.record.holds() {
        b.dev.sync.ledger.refuse(tokens);
        return Ok(false);
    }
    append_held(b, bytes, tokens)?;
    Ok(true)
}

/// Appends to the held list, or holds this one when none is.
pub(crate) fn hold_or_append(sh: &Shared, b: &mut Backend, bytes: &[u8], tokens: &[u32]) -> Outcome<()> {
    if !b.exec.record.holds() {
        return hold_for_present(sh, b, bytes, tokens).map(|_| ());
    }
    append_held(b, bytes, tokens)
}

/// Validates `bytes` and appends its body (without its End) and tokens to the held list. Every body is whole
/// 8-byte records, so the held bytes stay a valid stream. Refused while a list is being recorded: the held
/// storage is out with that recording, and a list held now would be queued out of order.
fn append_held(b: &mut Backend, bytes: &[u8], tokens: &[u32]) -> Outcome<()> {
    if b.exec.record.recording {
        b.dev.sync.ledger.refuse(tokens);
        return Err(b.faults.note(Refusal::Reentered, format_args!("list held: another list is being recorded")));
    }
    let n = match stream::body_len(bytes) {
        Ok(n) => n,
        Err(e) => {
            b.dev.sync.ledger.refuse(tokens);
            return Err(b.faults.note(Refusal::BadArg, format_args!("list held: malformed command at byte {}", e.at)));
        }
    };
    let rec = &mut b.exec.record;
    rec.held.extend_from_slice(&bytes[..n]);
    rec.held_tokens.extend_from_slice(tokens);
    rec.held_timed |= b.dev.timing.time_frame;
    if b.dev.timing.time_frame && b.dev.timing.time_ops {
        rec.held_ops_to = rec.held.len();
    }
    Ok(())
}

/// Drops the cached views of image `id` (its image is being destroyed): each goes to the retire queue
/// behind `stamp`, the image's own retire stamp. Called by the image module's destroy.
pub(crate) fn forget_image(b: &mut Backend, id: ImageId, stamp: u64) {
    if let Some(i) = b.res.images.get(id.0) {
        let l = i.label.as_str();
        let mut label = ArrayString::new();
        let _ = label.try_push_str(&l[..crate::error::floor_char_boundary(l, DEAD_LABEL)]);
        let rec = &mut b.exec.record;
        rec.dead[rec.dead_at % DEAD_KEPT] = DeadName { id: id.0, label };
        rec.dead_at = (rec.dead_at + 1) % DEAD_KEPT;
    }
    let mut k = 0;
    while k < b.exec.record.views.len() {
        let e = b.exec.record.views[k];
        if e.image != id {
            k += 1;
            continue;
        }
        // a cached set naming the view must not be handed to a later bind of a new view with its handle
        crate::pipeline::set_cache::invalidate_object(b, vk::Handle::as_raw(e.view));
        b.res.retire.push(Lane::Graphics, stamp.max(e.used[0]), Dead::View(e.view));
        b.exec.record.views.swap_remove(k);
    }
}

/// Destroys every cached view and clears the recorder's lists. Precondition: the GPU is idle. The slots'
/// command pools belong to `execute::close_slice`.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    // A list still held never reaches a submit: its tokens complete as never-ran, they are not dropped. (The
    // ledger takes them closed or open; `sync::wait_idle_for_close` refuses them first when it runs.)
    let tokens = core::mem::take(&mut b.exec.record.held_tokens);
    b.dev.sync.ledger.refuse(&tokens);
    let rec = &mut b.exec.record;
    for e in rec.views.drain(..) {
        // SAFETY: the GPU is idle (precondition), so no submitted list reads the view.
        unsafe { sh.gpu.device.destroy_image_view(e.view, None) };
    }
    rec.held.clear();
    rec.held_timed = false;
    rec.held_ops_to = 0;
    rec.held_dropped = None;
    rec.touched_bufs.clear();
    rec.touched_imgs.clear();
    rec.recording = false;
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_shape_needs_an_attachment_and_fits_the_colours() {
        assert!(pass_shape_bad(0, false));
        assert!(!pass_shape_bad(0, true));
        assert!(!pass_shape_bad(1, false));
        assert!(!pass_shape_bad(MAX_COLORS, true));
        assert!(pass_shape_bad(MAX_COLORS + 1, false));
    }

    #[test]
    fn layers_count_cube_faces_and_a_volume_as_one() {
        assert_eq!(layers_of(ImageKind::Tex2D as u8, 1), 1);
        assert_eq!(layers_of(ImageKind::Tex2DArray as u8, 4), 4);
        assert_eq!(layers_of(ImageKind::Cube as u8, 1), 6);
        assert_eq!(layers_of(ImageKind::CubeArray as u8, 2), 12);
        assert_eq!(layers_of(ImageKind::Tex3D as u8, 9), 1);
        assert_eq!(layers_of(ImageKind::Cube as u8, i32::MAX), i32::MAX);
    }

    #[test]
    fn layer_outside_lets_only_every_layer_and_real_ones_through() {
        assert!(!layer_outside(-1, 1));
        assert!(!layer_outside(0, 1));
        assert!(layer_outside(1, 1));
        assert!(layer_outside(-2, 4));
    }

    #[test]
    fn viewport_mirrors_about_the_flip_height() {
        let r = Rect { x: 5, y: 10, w: 30, h: 20 };
        let v = viewport_of(r, (0.0, 0.0), 0, 0.0, 1.0);
        assert_eq!((v.x, v.y, v.width, v.height), (5.0, 10.0, 30.0, 20.0));
        let f = viewport_of(r, (0.0, 0.0), 100, 0.25, 0.75);
        assert_eq!((f.x, f.y, f.width, f.height), (5.0, 90.0, 30.0, -20.0));
        assert_eq!((f.min_depth, f.max_depth), (0.25, 0.75));
    }

    #[test]
    fn a_viewport_shift_goes_right_and_up_whichever_way_the_target_is_held() {
        let r = Rect { x: 5, y: 10, w: 30, h: 20 };
        let v = viewport_of(r, (0.25, 0.5), 0, 0.0, 1.0);
        assert_eq!((v.x, v.y, v.width, v.height), (5.25, 10.5, 30.0, 20.0));
        let f = viewport_of(r, (0.25, 0.5), 100, 0.0, 1.0);
        assert_eq!((f.x, f.y, f.width, f.height), (5.25, 89.5, 30.0, -20.0));
    }

    #[test]
    fn a_blit_reads_an_image_held_the_other_way_from_its_far_row() {
        let r = Rect { x: 5, y: 10, w: 30, h: 20 };
        let at = |c: [vk::Offset3D; 2]| ((c[0].x, c[0].y, c[0].z), (c[1].x, c[1].y, c[1].z));
        assert_eq!(at(blit_corners(r, 0)), ((5, 10, 0), (35, 30, 1)));
        assert_eq!(at(blit_corners(r, 100)), ((5, 90, 0), (35, 70, 1)));
        let whole = Rect { x: 0, y: 0, w: 8, h: 6 };
        assert_eq!(at(blit_corners(whole, 6)), ((0, 6, 0), (8, 0, 1)));
    }

    #[test]
    fn scissor_flips_like_the_viewport_and_clamps_a_negative_origin() {
        let s = scissor_of(Rect { x: 5, y: 10, w: 30, h: 20 }, 100);
        assert_eq!((s.offset.x, s.offset.y, s.extent.width, s.extent.height), (5, 70, 30, 20));
        let n = scissor_of(Rect { x: -4, y: -6, w: 10, h: 10 }, 0);
        assert_eq!((n.offset.x, n.offset.y, n.extent.width, n.extent.height), (0, 0, 6, 4));
        let gone = scissor_of(Rect { x: -20, y: 0, w: 10, h: 10 }, 0);
        assert_eq!(gone.extent.width, 0);
    }

    #[test]
    fn storage_access_reads_only_slots_never_written() {
        assert_eq!(storage_access(0, 0), cb::ACCESS_SHADER_STORAGE_READ);
        assert_eq!(storage_access(3, 1 << 3), STORAGE_ACCESS);
        assert_eq!(storage_access(40, 0), STORAGE_ACCESS);
    }

    #[test]
    fn usage_rules_name_what_is_missing() {
        assert_eq!(usage_missing(ImageUse::SAMPLED, false), None);
        assert_eq!(usage_missing(ImageUse::GREY, false), None);
        assert_eq!(usage_missing(ImageUse::STORAGE, false), Some("was not created for sampling"));
        assert_eq!(usage_missing(ImageUse::SAMPLED, true), Some("was not created for storage"));
        assert_eq!(attach_missing(ImageUse::COLOR_TARGET, false), None);
        assert_eq!(attach_missing(ImageUse::COLOR_TARGET, true), Some("was not created as a depth target"));
        assert_eq!(attach_missing(ImageUse::DEPTH_TARGET, false), Some("was not created as a colour target"));
        assert_eq!(buffer_copy_missing(BufferUse::COPY_SRC, MemoryKind::Device as u8), None);
        assert_eq!(buffer_copy_missing(BufferUse::empty(), MemoryKind::Readback as u8), None);
        assert_eq!(buffer_copy_missing(BufferUse::VERTEX, MemoryKind::Device as u8), Some("was not created as a copy source"));
    }

    #[test]
    fn size_mismatch_texts() {
        assert_eq!(size_mismatch_text(COPY_SIZE_OK), None);
        assert!(size_mismatch_text(COPY_SIZE_BLOCK_VS_TEXEL).is_some());
        assert!(size_mismatch_text(COPY_SIZE_DIFF_BLOCKS).is_some());
        assert!(size_mismatch_text(0xFF).is_some_and(|t| t.contains("BlitImage")));
    }

    #[test]
    fn ranges_overlap_only_when_they_share_a_byte() {
        assert!(ranges_overlap(0, 0, 4));
        assert!(ranges_overlap(0, 3, 4));
        assert!(!ranges_overlap(0, 4, 4));
        assert!(!ranges_overlap(8, 0, 8));
        assert!(!ranges_overlap(0, 0, 0));
        assert!(!ranges_overlap(i64::MAX - 1, 0, 2));
    }

    #[test]
    fn a_colour_clear_is_written_in_the_target_formats_class() {
        let c = [1.0, 0.5, 7.9, -3.0];
        assert_eq!(clear_words(Format::Rgba16F, c), c.map(f32::to_bits));
        assert_eq!(clear_words(Format::Rgba8, c), c.map(f32::to_bits));
        // an integer target takes the value, not the float's bit pattern; below zero and NaN clear to 0
        assert_eq!(clear_words(Format::R32Ui, c), [1, 0, 7, 0]);
        assert_eq!(clear_words(Format::R8Ui, [f32::NAN, 255.0, 0.0, 0.0]), [0, 255, 0, 0]);
        assert_eq!(clear_words(Format::Rgba32Ui, [0.0; 4]), [0; 4]);
    }

    #[test]
    fn a_draw_or_dispatch_needs_its_pipeline_and_index_buffer() {
        assert_eq!(unbound(false, true, None), None);
        assert_eq!(unbound(false, true, Some(true)), None);
        assert_eq!(unbound(false, false, None), Some("no graphics pipeline is bound"));
        assert_eq!(unbound(false, false, Some(true)), Some("no graphics pipeline is bound"));
        assert_eq!(unbound(false, true, Some(false)), Some("no index buffer is bound"));
        assert_eq!(unbound(true, false, None), Some("no compute pipeline is bound"));
        assert_eq!(unbound(true, true, None), None);
    }

    #[test]
    fn multi_commands_are_five_words_each_and_reuse_the_buffer() {
        let mut out = Vec::new();
        multi_commands(&mut out, &[3, 6], &[0, 9], &[-1, 4]);
        assert_eq!(out.len(), 2 * INDEXED_STRIDE as usize);
        let w: Vec<u32> = out.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert_eq!(w, [3, 1, 0, u32::MAX, 0, 6, 1, 9, 4, 0]);
        multi_commands(&mut out, &[], &[], &[]);
        assert!(out.is_empty());
    }

    #[test]
    fn region_texts_explain_the_failed_check() {
        let chk = |code| ImageRegionCheck { lw: 16, lh: 8, ld: 2, eff_layers: 6, code, _pad: [0; 3] };
        let r = ImageRegion { mip: 3, x: 1, y: 2, z: 4 };
        let t = |code| alloc::format!("{}", RegionWhy { chk: chk(code), mips: 2, r, w: 20, h: 9, d: 1 });
        assert_eq!(t(REGION_BAD_MIP), "on mip 3, past the 2");
        assert_eq!(t(REGION_BAD_SLICE), "slices 4..5 of 2");
        assert_eq!(t(REGION_BAD_LAYER), "layer 4 of 6 with depth 1");
        assert_eq!(t(0xFF), "(1, 2) + 20x9, outside the mip's 16x8");
    }

    #[test]
    fn op_numbers_follow_the_wire() {
        assert_eq!(op_index(&Cmd::End), 0);
        assert_eq!(op_index(&Cmd::EndRenderPass), 2);
        assert_eq!(op_index(&Cmd::EndLabel), 29);
        assert_eq!(op_index(&Cmd::BeginLabel("x")), 28);
        assert_eq!(op_index(&Cmd::ClearImage(ImageId::default())), 26);
    }
}
