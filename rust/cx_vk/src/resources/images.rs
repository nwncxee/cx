//! Images, image views and the bindless texture array.
//!
//! An image's memory outlives every submit that may reach it: a destroy takes the id out of the table now and
//! retires the image, its views and its allocation behind the graphics stamp of the next submit (and the image's
//! own last use). An image the transfer queue is still filling also waits for that lane: such an image is parked
//! here until the transfer lane passes its batch, then retired on the graphics lane as usual, so it is freed only
//! once both lanes are done with it (#753).
//!
//! Bindless slots record the image and sampler they sample, so a destroyed or moved image's slots are rewritten
//! (to the zero texel, or to the new view) instead of keeping a freed view; a bound slot holds a reference on its
//! sampler, so the sampler outlives the slot.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use ash::vk;
use smallvec::SmallVec;

use cx_core::graphics::vk::backend::{
    fmt_block_bytes, fmt_is_compressed, fmt_texel_bytes, vk_image_is_high_priority, vk_image_overflow_policy,
    vk_image_region_inside, vk_is_no_room_result, IMAGE_KIND_TEX3D, OVERFLOW_SYSTEM_RAM, REGION_BAD_LAYER,
    REGION_BAD_SLICE, REGION_BAD_XY, REGION_OK,
};

use crate::backend::{fx_map, Backend, FxMap, Shared};
use crate::convert;
use crate::device::labels::{self, NAME_CAP};
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome, Refusal, TextOut};
use crate::execute::{barriers, record, update};
use crate::pipeline::layout::{SAMPLED_SLOTS, SET0_BINDINGS};
use crate::pipeline::set_cache;
use crate::resources::memory::{self, Placed, HIGH_PRIORITY, LOW_PRIORITY, NO_ROOM_TAG, SYSTEM_RAM_TAG};
use crate::resources::retire::{self, Dead};
use crate::resources::{alias, copy, residency, transfer};
use crate::toolchain::vma::{AllocInfo, Allocation, MemoryUse};
use crate::types::{
    BindlessHandle, BufferId, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, SamplerId, MAX_COLORS,
};

/// Descriptors the bindless array asks for; fewer when the device's limits allow fewer.
const BINDLESS_WANT: u32 = 65_536;

/// Fewest descriptors the array opens with: slot 0 is the zero texel, so one fewer could hand out nothing.
const BINDLESS_MIN: u32 = 2;

/// Per-stage resources set 0 and the colour attachments take before the bindless array gets any.
const SET0_RESOURCES: u32 = (SET0_BINDINGS + MAX_COLORS) as u32;
const _: () = assert!(SET0_BINDINGS + MAX_COLORS <= u32::MAX as usize);

/// Largest width and height a descriptor may name: the range `cx_core`'s size proofs cover
/// ([`residency::image_bytes`] clamps to the same).
const MAX_EXTENT: i32 = 65_536;

/// Largest depth (a volume's slices) a descriptor may name, as [`MAX_EXTENT`].
const MAX_DEPTH: i32 = 4_096;

/// Most layers a descriptor may name, as [`MAX_EXTENT`].
const MAX_LAYERS: i32 = 16_384;

/// Uses [`needs`] maps to a format feature: each is a way a texel is read or written.
const FEATURE_BOUND: ImageUse = ImageUse::SAMPLED
    .union(ImageUse::GREY)
    .union(ImageUse::COLOR_TARGET)
    .union(ImageUse::DEPTH_TARGET)
    .union(ImageUse::STORAGE)
    .union(ImageUse::COPY_SRC)
    .union(ImageUse::COPY_DST);

/// Uses no format feature stands for: a queue the image is reached from, or where its memory comes from.
const FEATURE_FREE: ImageUse = ImageUse::ASYNC.union(ImageUse::TRANSIENT).union(ImageUse::NO_SPILL);

/// Uses that reach an image outside the pass that renders it.
const OUTSIDE_PASS: ImageUse = ImageUse::SAMPLED
    .union(ImageUse::GREY)
    .union(ImageUse::STORAGE)
    .union(ImageUse::COPY_SRC)
    .union(ImageUse::COPY_DST);

/// Attachment uses.
const TARGET: ImageUse = ImageUse::COLOR_TARGET.union(ImageUse::DEPTH_TARGET);

/// Where an image's memory comes from.
#[derive(Clone, Copy, Debug)]
pub enum Backing {
    /// Its own VMA allocation.
    Own(Allocation),
    /// Member `member` of alias group `group` (memory owned by [`crate::resources::alias::AliasBook`]); an orphan
    /// is `{ group: alias::ORPHAN, member: 0 }`.
    Alias { group: u32, member: u32 },
    /// A swapchain image (memory owned by the swapchain).
    Swapchain,
}

/// A live image.
pub struct VkImg {
    pub(crate) image: vk::Image,
    pub(crate) backing: Backing,
    pub(crate) info: AllocInfo,
    pub(crate) desc: ImageDescFfi,
    /// The whole-image view and, for array/cube images, one 2D view per layer (render targets).
    pub(crate) view: vk::ImageView,
    pub(crate) layer_views: Vec<vk::ImageView>,
    /// The tracked layout of every subresource (one entry when uniform).
    pub(crate) layout: vk::ImageLayout,
    /// Rendered top-down (a GL-convention flip applies when sampled).
    pub(crate) top_down: bool,
    /// Moves between system RAM and device memory.
    pub(crate) moves: i32,
    pub(crate) label: String,
    pub(crate) last_use: u64,
}

/// What one bindless slot samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    /// Handed out and not unbound yet.
    pub(crate) bound: bool,
    /// The image it was written with, kept after an unbind until the slot is handed out again (its descriptor
    /// names the image's view until the retire queue rewrites it); null once that image is destroyed.
    pub(crate) image: ImageId,
    /// The sampler it holds a reference on while bound; null for the nearest sampler.
    pub(crate) sampler: SamplerId,
}

impl Slot {
    /// Never handed out, or given back.
    pub(crate) const EMPTY: Self = Self { bound: false, image: ImageId::NULL, sampler: SamplerId::NULL };
}

/// An image destroyed while the transfer lane still writes it: freed on the graphics lane at `at` once the
/// transfer lane passed `hold`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Parked {
    pub(crate) hold: u64,
    pub(crate) at: u64,
    pub(crate) dead: Dead,
}

/// The bindless array: slots handed out by [`bindless`], freed slots reused after the graphics stamp that
/// last sampled them passed. Also the image slice's parked deaths, which the retire queues cannot hold (one
/// lane each).
pub struct Bindless {
    pub(crate) set: vk::DescriptorSet,
    pub(crate) layout: vk::DescriptorSetLayout,
    pub(crate) pool: vk::DescriptorPool,
    pub(crate) capacity: u32,
    pub(crate) free: Vec<u32>,
    pub(crate) next: u32,
    /// Slot 0's image and its view: what an unfilled or recycled slot samples.
    pub(crate) zero: ImageId,
    pub(crate) zero_view: vk::ImageView,
    /// The sampler of slot 0, recycled slots and slots bound with the null sampler.
    pub(crate) nearest: vk::Sampler,
    /// One record per descriptor (`capacity` of them).
    pub(crate) slots: Vec<Slot>,
    /// The slots whose record names each image (by `ImageId` value).
    pub(crate) by_image: FxMap<u32, SmallVec<[u32; 2]>>,
    /// Deaths waiting for the transfer lane (see [`Parked`]).
    pub(crate) parked: Vec<Parked>,
}

impl Bindless {
    /// Not created.
    pub const fn new() -> Self {
        Self {
            set: vk::DescriptorSet::null(),
            layout: vk::DescriptorSetLayout::null(),
            pool: vk::DescriptorPool::null(),
            capacity: 0,
            free: Vec::new(),
            next: 0,
            zero: ImageId::NULL,
            zero_view: vk::ImageView::null(),
            nearest: vk::Sampler::null(),
            slots: Vec::new(),
            by_image: fx_map(),
            parked: Vec::new(),
        }
    }
}

// ---- create ----

/// Creates an image, as a member of alias group `alias` when non-empty. `last_try` as buffers: a no-room
/// refusal records the wanted bytes, and only a last try may spill to system RAM.
pub(crate) fn create(
    sh: &Shared,
    b: &mut Backend,
    desc: &ImageDescFfi,
    label: &str,
    alias: &str,
    last_try: bool,
) -> Outcome<ImageId> {
    drain_parked(sh, b);
    let shape = Shape(desc);
    let Some(usage) = ImageUse::from_bits(desc.usage) else {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("image {label} names a use this backend does not know ({:#x})", desc.usage),
        ));
    };
    if let Some(why) = shape_fault(desc, sh.gpu.caps.max_samples) {
        // out of bounds in size, mips, slices or layers, or a cube whose faces are not square
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!(
                "image {label}: {shape} x{} with {} mips, {} layers: {why}",
                desc.samples, desc.mips, desc.layers
            ),
        ));
    }
    let fmt = Format::from_u8(desc.fmt).unwrap_or(Format::Unknown);
    let aliased = !alias.is_empty();
    if let Some(bad) = use_refusal_text(usage, fmt, aliased) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("image {label} {bad} ({usage:?})")));
    }
    // declared before the create info, which may borrow it for concurrent sharing
    let fams = memory::families(sh, false);
    let Some(ci) = residency::image_info(desc, aliased) else {
        // unreachable: `shape_fault` refuses every descriptor `image_info` does
        return Err(b.faults.note(Refusal::BadArg, format_args!("image {label}: {shape} is no image")));
    };
    device_fits(sh, b, &ci, label, desc)?;
    if aliased {
        return alias::create(sh, b, desc, label, alias, last_try);
    }
    // CONCURRENT only over more than one family: Vulkan refuses it when every queue shares one
    let ci = if usage.contains(ImageUse::ASYNC) && fams.len() > 1 {
        ci.sharing_mode(vk::SharingMode::CONCURRENT).queue_family_indices(&fams)
    } else {
        ci
    };
    let priority = if vk_image_is_high_priority(desc.usage) { HIGH_PRIORITY } else { LOW_PRIORITY };
    let mut mem = MemoryUse { priority, ..MemoryUse::default() };
    if usage.contains(ImageUse::TRANSIENT) {
        // a device with no lazily allocated type gives the image ordinary device memory
        mem.preferred = vk::MemoryPropertyFlags::LAZILY_ALLOCATED;
    }
    let policy = vk_image_overflow_policy(desc.usage);
    let bytes = residency::image_bytes(desc);
    let placed = memory::place(sh, b, &mem, bytes, policy, last_try, |m| sh.gpu.vma.create_image(&ci, m));
    let (image, alloc, info, spilled) = match placed {
        Placed::Done { made, alloc, info, spilled } => (made, alloc, info, spilled),
        // not the last try: the shim evicts and asks again, so this is no refusal to log or count;
        // `Device::game` still records it as the last refusal, which is what the
        // shim reads
        Placed::NoRoom(_) if !last_try => return Err(Refusal::NoRoom),
        Placed::NoRoom(r) if policy == OVERFLOW_SYSTEM_RAM => {
            return Err(b.faults.note(
                Refusal::NoRoom,
                format_args!("image {label}: {NO_ROOM_TAG}: VMA refused {shape} ({r:?})"),
            ));
        }
        // counted, no line: the owner names it with its size
        Placed::NoRoom(_) => return Err(b.faults.count_only(Refusal::NoRoom)),
        Placed::Refused(r) if vk_is_no_room_result(r.as_raw()) => {
            return Err(b.faults.note(
                Refusal::NoRoom,
                format_args!("image {label}: {NO_ROOM_TAG}: VMA refused {shape} ({r:?})"),
            ));
        }
        Placed::Refused(r) => {
            return Err(b.faults.note(Refusal::Driver, format_args!("image {label}: VMA refused {shape} ({r:?})")));
        }
    };
    // null for a copy-only image, which no view can serve; a refused view refuses the image
    let view = match residency::make_view(sh, image, desc) {
        Ok(v) => v,
        Err(r) => {
            // made above and never named by a submit or descriptor
            retire::free(sh, Dead::Image(image, Some(alloc)));
            return Err(b.faults.note(
                Refusal::Driver,
                format_args!("image {label}: vkCreateImageView refused {shape} ({r:?})"),
            ));
        }
    };
    labels::name_object(sh, image, label);
    if view != vk::ImageView::null() {
        labels::name_object(sh, view, label);
    }
    let mut name = [0u8; NAME_CAP];
    sh.gpu.vma.set_name(alloc, labels::cstr_in(&mut name, label));
    let img = VkImg {
        image,
        backing: Backing::Own(alloc),
        info,
        desc: *desc,
        view,
        layer_views: Vec::new(),
        layout: vk::ImageLayout::UNDEFINED,
        top_down: false,
        moves: 0,
        label: String::from(label),
        last_use: 0,
    };
    let id = match b.res.images.try_add(img) {
        Ok(id) => ImageId(id),
        Err(img) => {
            // a full table: the new image is freed here, or its memory leaks
            if img.view != vk::ImageView::null() {
                retire::free(sh, Dead::View(img.view));
            }
            retire::free(sh, Dead::Image(img.image, Some(alloc)));
            return Err(b.faults.note(Refusal::NoRoom, format_args!("image {label}: every image id is in use")));
        }
    };
    b.res.memory.took(info.size);
    barriers::settle(b, id, vk::ImageLayout::UNDEFINED);
    if spilled {
        residency::note_spilled(b, id);
        let mut l = LineBuf::new();
        let _ = write!(l, "VkBackend: image {label}: {SYSTEM_RAM_TAG}: {shape} placed in system RAM");
        cx_host::runtime::log::global_always(l.as_str());
    }
    Ok(id)
}

/// Can this device make `ci` at all? Unasked, a size or sample count past the device's own limits for the
/// format fails in the driver. `Unsupported` (noted) when not.
fn device_fits(
    sh: &Shared,
    b: &mut Backend,
    ci: &vk::ImageCreateInfo<'_>,
    label: &str,
    desc: &ImageDescFfi,
) -> Outcome<()> {
    let shape = Shape(desc);
    // SAFETY: a query on the live instance's physical device; every argument is a plain value.
    let props = unsafe {
        sh.gpu.instance.get_physical_device_image_format_properties(
            sh.gpu.phys,
            ci.format,
            ci.image_type,
            ci.tiling,
            ci.usage,
            ci.flags,
        )
    };
    let p = match props {
        Ok(p) => p,
        Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => {
            return Err(b.faults.note(
                Refusal::Unsupported,
                format_args!("image {label}: this device makes no {shape} image used as {:?}", ci.usage),
            ));
        }
        Err(r) => {
            return Err(b.faults.note(
                Refusal::Driver,
                format_args!("image {label}: vkGetPhysicalDeviceImageFormatProperties returned {r:?} for {shape}"),
            ));
        }
    };
    let e = ci.extent;
    let fits = e.width <= p.max_extent.width
        && e.height <= p.max_extent.height
        && e.depth <= p.max_extent.depth
        && ci.mip_levels <= p.max_mip_levels
        && ci.array_layers <= p.max_array_layers
        && p.sample_counts.contains(ci.samples);
    if fits {
        return Ok(());
    }
    let m = p.max_extent;
    Err(b.faults.note(
        Refusal::Unsupported,
        format_args!(
            "image {label}: {shape}x{} with {} mips, {} layers, {:?} is past this device's {}x{}x{} \
             with {} mips, {} layers, {:?}",
            e.depth, ci.mip_levels, ci.array_layers, ci.samples, m.width, m.height, m.depth, p.max_mip_levels,
            p.max_array_layers, p.sample_counts
        ),
    ))
}

/// An image descriptor's kind, format and size, for refusal text (unknown bytes shown as numbers).
struct Shape<'a>(&'a ImageDescFfi);

impl fmt::Display for Shape<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = self.0;
        match ImageKind::from_u8(d.kind) {
            Some(k) => write!(f, "{k:?}")?,
            None => write!(f, "kind {}", d.kind)?,
        }
        match Format::from_u8(d.fmt) {
            Some(x) => write!(f, " {x:?}")?,
            None => write!(f, " format {}", d.fmt)?,
        }
        write!(f, " {}x{}", d.w, d.h)
    }
}

/// Mips a `w` x `h` x `d` image halves into, down to 1x1x1 (Vulkan's bound on `mipLevels`).
const fn max_mips(w: i32, h: i32, d: i32) -> i32 {
    let mut m = if w > h { w } else { h };
    if d > m {
        m = d;
    }
    if m < 1 {
        m = 1;
    }
    (32 - (m as u32).leading_zeros()) as i32
}

/// Why no image can be `d` on a device with `max_samples`, device format support aside, or `None`.
fn shape_fault(d: &ImageDescFfi, max_samples: i32) -> Option<&'static str> {
    let Some(kind) = ImageKind::from_u8(d.kind) else {
        return Some("names no image kind");
    };
    match Format::from_u8(d.fmt) {
        Some(Format::Unknown) | None => return Some("names no format"),
        Some(_) => {}
    }
    if !(1..=MAX_EXTENT).contains(&d.w) || !(1..=MAX_EXTENT).contains(&d.h) {
        return Some("has a width or height outside 1..=65536");
    }
    let vol = kind == ImageKind::Tex3D;
    let depth_ok = if vol { (1..=MAX_DEPTH).contains(&d.d) } else { (0..=MAX_DEPTH).contains(&d.d) };
    if !depth_ok {
        return Some("has a depth outside 1..=4096");
    }
    if matches!(kind, ImageKind::Cube | ImageKind::CubeArray) && d.w != d.h {
        return Some("is a cube whose faces are not square");
    }
    if !(1..=MAX_LAYERS).contains(&d.layers) || convert::vk_layers(kind, d.layers).is_none() {
        return Some("has a layer count outside 1..=16384");
    }
    if d.mips < 1 || d.mips > max_mips(d.w, d.h, if vol { d.d } else { 1 }) {
        return Some("has a mip count outside 1 and what its size halves into");
    }
    if d.samples > 1 {
        if !(d.samples as u32).is_power_of_two() || d.samples > max_samples {
            return Some("asks a sample count this device does not offer");
        }
        let storage = ImageUse::from_bits_truncate(d.usage).contains(ImageUse::STORAGE);
        if kind != ImageKind::Tex2D || d.mips != 1 || d.layers != 1 || storage {
            return Some("is multisampled but not a one-mip, one-layer 2D image without storage");
        }
    }
    None
}

/// Why `usage` cannot be one image's, `aliased` when it joins an alias group, or `None`.
fn use_refusal_text(usage: ImageUse, fmt: Format, aliased: bool) -> Option<&'static str> {
    if residency::usage_of(usage, fmt).is_empty() {
        return Some("names no use at all");
    }
    if usage.contains(ImageUse::GREY.union(ImageUse::STORAGE)) {
        // the whole-image view swizzles a grey image, and a storage descriptor must name an identity view
        return Some("is grey and storage, but a storage view reads its texels unswizzled");
    }
    if !usage.contains(ImageUse::TRANSIENT) {
        return None;
    }
    if usage.intersects(OUTSIDE_PASS) {
        return Some("is transient and also reached outside its pass");
    }
    if !usage.intersects(TARGET) {
        return Some("is transient and no attachment");
    }
    if aliased {
        return Some("is transient and in an alias lane, whose memory outlives a pass");
    }
    None
}

/// The format features `usage` asks of `fmt`: a sampled image is filtered, a colour target is
/// blended into, and one copy flag stands for both a copy and a blit. A depth format is not asked for colour
/// attachment, since it attaches at the depth point (`residency::usage_of`), nor an integer format for linear
/// filtering, which no device offers.
fn needs(usage: ImageUse, fmt: Format) -> vk::FormatFeatureFlags {
    let mut n = vk::FormatFeatureFlags::empty();
    if usage.intersects(ImageUse::SAMPLED.union(ImageUse::GREY)) {
        n |= vk::FormatFeatureFlags::SAMPLED_IMAGE;
        if !fmt.is_integer() {
            n |= vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
        }
    }
    if usage.contains(ImageUse::COLOR_TARGET) {
        n |= if fmt.is_depth() {
            vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT
        } else {
            vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
        };
    }
    if usage.contains(ImageUse::DEPTH_TARGET) {
        n |= vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT;
    }
    if usage.contains(ImageUse::STORAGE) {
        n |= vk::FormatFeatureFlags::STORAGE_IMAGE;
    }
    if usage.contains(ImageUse::COPY_SRC) {
        n |= vk::FormatFeatureFlags::BLIT_SRC | vk::FormatFeatureFlags::TRANSFER_SRC;
    }
    if usage.contains(ImageUse::COPY_DST) {
        n |= vk::FormatFeatureFlags::BLIT_DST | vk::FormatFeatureFlags::TRANSFER_DST;
    }
    n
}

/// The optimally tiled features this device offers `fmt` with.
fn features_of(sh: &Shared, fmt: Format) -> vk::FormatFeatureFlags {
    // SAFETY: a query on the live instance's physical device; every argument is a plain value.
    let p = unsafe { sh.gpu.instance.get_physical_device_format_properties(sh.gpu.phys, convert::format(fmt)) };
    p.optimal_tiling_features
}

/// Why `fmt` cannot serve `usage` on this device, written to `out`; false when it can.
/// `unneeded` is what the caller's own image asks of no format though its use stands for it (a target nothing
/// filters or blends into). A use no feature stands for is itself the answer, so one added later falls back
/// rather than passing as offered.
pub(crate) fn format_missing(
    sh: &Shared,
    fmt: Format,
    usage: ImageUse,
    unneeded: vk::FormatFeatureFlags,
    out: &mut TextOut<'_>,
) -> bool {
    let loose = usage.difference(FEATURE_BOUND.union(FEATURE_FREE));
    if !loose.is_empty() {
        let _ = write!(
            out,
            "{loose:?} is reached in a way no format feature here stands for, so {fmt:?} is not settled for it"
        );
        return true;
    }
    let have = features_of(sh, fmt);
    let missing = needs(usage, fmt) & !unneeded & !have;
    if missing.is_empty() {
        return false;
    }
    let _ = write!(out, "this device offers {fmt:?} as {have:?}, which lacks {missing:?}");
    true
}

/// Why this descriptor's usage is invalid in itself, device aside, written to `out`;
/// false when it is fine. An alias group is not part of the descriptor, so its own refusal waits for [`create`].
pub fn use_refusal(desc: &ImageDescFfi, out: &mut TextOut<'_>) -> bool {
    let Some(usage) = ImageUse::from_bits(desc.usage) else {
        let _ = out.write_str("names a use this backend does not know");
        return true;
    };
    let fmt = Format::from_u8(desc.fmt).unwrap_or(Format::Unknown);
    match use_refusal_text(usage, fmt, false) {
        Some(why) => {
            let _ = out.write_str(why);
            true
        }
        None => false,
    }
}

// ---- destroy ----

/// The graphics stamp an object freed now retires behind: the next submit (the list being recorded, or the one
/// held for the present, which goes first), or the one after it when a list is being recorded and another is
/// held behind it (both may reach the object), and never before `last_use`.
fn retire_stamp(b: &Backend, last_use: u64) -> u64 {
    let mut at = sync::free_stamp(b);
    if b.exec.record.recording && b.exec.record.holds() {
        at = at.saturating_add(1);
    }
    at.max(last_use)
}

/// Retires `dead` behind graphics stamp `at`, parked first while the transfer lane has not passed `hold`
/// (0: no transfer batch writes it).
fn bury(b: &mut Backend, hold: u64, at: u64, dead: Dead) {
    if hold != 0 && !sync::passed(b, Lane::Transfer, hold) {
        b.res.bindless.parked.push(Parked { hold, at, dead });
    } else {
        b.res.retire.push(Lane::Graphics, at, dead);
    }
}

/// Moves the parked deaths the transfer lane has passed onto the graphics retire queue. Every image entry point
/// runs it, and the frame's end may too; does nothing (no Vulkan call) with nothing parked. Allocates nothing.
pub(crate) fn drain_parked(sh: &Shared, b: &mut Backend) {
    if b.res.bindless.parked.is_empty() {
        return;
    }
    let done = sync::refresh_lane(sh, b, Lane::Transfer);
    let res = &mut b.res;
    let mut i = 0;
    while i < res.bindless.parked.len() {
        let p = res.bindless.parked[i];
        if p.hold <= done {
            res.retire.push(Lane::Graphics, p.at, p.dead);
            res.bindless.parked.swap_remove(i);
        } else {
            i += 1;
        }
    }
}

/// Destroys an image: the id goes stale now; the image, its views and its memory retire behind the next submit
/// and its own last use, and behind the transfer lane's last batch that writes it. A list held for the present
/// is queued first: it is recorded only when it is queued, and would be refused whole for naming an id gone
/// stale since it was handed over. Its bindless slots are pointed at the zero texel. `Stale` (unlogged) for an
/// unknown id; the null id does nothing.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend, id: ImageId) -> Outcome<()> {
    if id.is_null() {
        return Ok(());
    }
    drain_parked(sh, b);
    let Some(img) = b.res.images.get(id.0) else {
        return Err(Refusal::Stale);
    };
    if matches!(img.backing, Backing::Swapchain) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Destroy: {} is a window image, which the swapchain owns", img.label),
        ));
    }
    if id == b.res.bindless.zero {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Destroy: {} is the bindless zero texel, which the array owns", img.label),
        ));
    }
    if b.exec.record.holds() {
        // a refused list logged why and settled its tokens; the destroy goes on either way
        let _ = record::submit_held(sh, b, None);
    }
    let Some(img) = b.res.images.get(id.0) else {
        return Err(Refusal::Stale);
    };
    let (aliased, last_use) = (matches!(img.backing, Backing::Alias { .. }), img.last_use);
    transfer::cancel_image(b, id);
    let mut hold = transfer::held_until(b, id);
    if hold != 0 && sync::passed(b, Lane::Transfer, hold) {
        hold = 0;
    }
    if hold != 0 && aliased {
        // an alias group's memory retires behind graphics stamps alone (`alias::leave`): the lane is waited out
        sync::wait_lane(sh, b, Lane::Transfer, hold)?;
        hold = 0;
    }
    let at = retire_stamp(b, last_use);
    residency::retire_views(b, id, at);
    record::forget_image(b, id, at);
    let Some(img) = b.res.images.remove(id.0) else {
        return Err(Refusal::Stale);
    };
    slots_gone(sh, b, id, false, at);
    match img.backing {
        Backing::Own(a) => {
            b.res.memory.gave(img.info.size);
            bury(b, hold, at, Dead::Image(img.image, Some(a)));
        }
        Backing::Alias { group, member } => {
            if img.image != vk::Image::null() {
                bury(b, hold, at, Dead::Image(img.image, None));
            }
            alias::leave(b, group, member, at);
        }
        Backing::Swapchain => {}
    }
    Ok(())
}

/// Destroys an image and frees bindless slot `h` once every submit has landed, waiting if needed
/// (eviction's room is for the allocation asking for it). While a list is being recorded (it may
/// sample the image) it is an ordinary [`destroy`] and [`unbind`] instead. `h` 0 frees no slot; a slot not
/// handed out is `BadArg`, checked before anything is freed. Slots retiring behind earlier submits still
/// name the view freed here, so they are rewritten first.
pub(crate) fn destroy_now(sh: &Shared, b: &mut Backend, id: ImageId, h: BindlessHandle) -> Outcome<()> {
    if id.is_null() {
        return Ok(());
    }
    drain_parked(sh, b);
    let Some(img) = b.res.images.get(id.0) else {
        return Err(Refusal::Stale);
    };
    if matches!(img.backing, Backing::Swapchain) || id == b.res.bindless.zero {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("DestroyNow: {} is owned by the swapchain or the bindless array", img.label),
        ));
    }
    let bl = &b.res.bindless;
    if h.0 != 0 && !(h.0 < u64::from(bl.capacity) && bl.slots.get(h.0 as usize).is_some_and(|s| s.bound)) {
        let cap = bl.capacity;
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("DestroyNow: handle {} is not one of the table's {cap} descriptors handed out", h.0),
        ));
    }
    if b.exec.record.recording {
        destroy(sh, b, id)?;
        return unbind(sh, b, h);
    }
    sync::wait_submitted(sh, b)?;
    residency::quiet_transfer(sh, b, id)?;
    let now = sync::submits(b, Lane::Graphics);
    record::forget_image(b, id, now);
    let Some(img) = b.res.images.remove(id.0) else {
        return Err(Refusal::Stale);
    };
    slots_gone(sh, b, id, true, now);
    let backing = img.backing;
    // every submit has landed and the transfer lane is quiet: nothing reaches the image
    free_now(sh, b, img);
    if let Backing::Alias { group, member } = backing {
        alias::leave(b, group, member, now);
    }
    if h.0 != 0 {
        let slot = h.0 as u32;
        let (image, sampler) = match b.res.bindless.slots.get_mut(slot as usize) {
            Some(s) => {
                let was = *s;
                *s = Slot::EMPTY;
                (was.image, was.sampler)
            }
            None => (ImageId::NULL, SamplerId::NULL),
        };
        unlist(&mut b.res.bindless.by_image, image, slot);
        release_sampler(b, sampler, now);
        let bl = &b.res.bindless;
        write_slot(sh, bl.set, slot, bl.zero_view, bl.nearest);
        b.res.bindless.free.push(slot);
    }
    // what retired behind the landed submits (the recorder's views, a group's memory) goes now
    sync::refresh_lane(sh, b, Lane::Graphics);
    Ok(())
}

/// Frees a table-removed image's views and image now (its own memory too), dropping every descriptor set cached
/// on them. Precondition: nothing pending or recorded reaches them. A swapchain image's memory is the chain's.
fn free_now(sh: &Shared, b: &mut Backend, img: VkImg) {
    for &v in img.layer_views.iter().chain(core::iter::once(&img.view)) {
        if v != vk::ImageView::null() {
            set_cache::invalidate_object(b, vk::Handle::as_raw(v));
            retire::free(sh, Dead::View(v));
        }
    }
    match img.backing {
        Backing::Own(a) => {
            b.res.memory.gave(img.info.size);
            retire::free(sh, Dead::Image(img.image, Some(a)));
        }
        Backing::Alias { .. } => {
            if img.image != vk::Image::null() {
                retire::free(sh, Dead::Image(img.image, None));
            }
        }
        Backing::Swapchain => {}
    }
}

/// The image slice's part of the resource slice's close: frees every image but the window images (the device
/// slice's present drops those) with its views, the parked deaths, and the bindless array. Alias groups' memory
/// stays for `alias::close`. Precondition: the GPU is idle and the retire queues are drained. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let mut ids = Vec::new();
    b.res.images.ids_into(&mut ids);
    for id in ids {
        if matches!(b.res.images.get(id).map(|i| i.backing), Some(Backing::Swapchain)) {
            continue;
        }
        if let Some(img) = b.res.images.remove(id) {
            free_now(sh, b, img);
        }
    }
    drop_bindless(sh, b);
}

// ---- contents ----

/// Refuses filling image `id` through `what` (noted): stale, in an alias group, not a copy destination, or
/// holding stencil (one copy region may not name depth and stencil together).
fn fill_refusal(b: &mut Backend, id: ImageId, what: &str) -> Outcome<()> {
    let Some(img) = b.res.images.get(id.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("{what}: stale image")));
    };
    let label = img.label.as_str();
    if matches!(img.backing, Backing::Alias { .. }) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("{what} into {label}: an alias group's image keeps no contents past another member's use"),
        ));
    }
    if let Some(why) = update::image_copy_missing(ImageUse::from_bits_truncate(img.desc.usage), false) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("{what} into {label}: it {why}")));
    }
    if Format::from_u8(img.desc.fmt).is_some_and(Format::has_stencil) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("{what} into {label}: it holds depth and stencil, which one copy cannot fill together"),
        ));
    }
    Ok(())
}

/// Uploads one whole mip of one layer at the head of the next graphics submit. A layer
/// past the image's is refused.
pub(crate) fn upload(sh: &Shared, b: &mut Backend, id: ImageId, mip: i32, layer: i32, bytes: &[u8]) -> Outcome<()> {
    drain_parked(sh, b);
    fill_refusal(b, id, "Upload")?;
    let Some(img) = b.res.images.get(id.0) else {
        return Err(Refusal::Stale);
    };
    let label = img.label.as_str();
    match transfer::check_level(&img.desc, mip, layer, bytes.len()) {
        Ok(()) => {}
        Err(transfer::LevelFault::Mip { holds }) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("Upload into {label}: {} bytes for mip {mip}, which holds {holds}", bytes.len()),
            ));
        }
        Err(transfer::LevelFault::Layer { layers }) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("Upload into {label}: layer {layer} is not one of its {layers}"),
            ));
        }
        Err(transfer::LevelFault::Size) => {
            return Err(b.faults.note(
                Refusal::BadArg,
                format_args!("Upload into {label}: its size is past what a level is uploaded for"),
            ));
        }
    }
    let s = copy::stage(sh, b, bytes)?;
    update::queue_copy(
        b,
        update::PendingCopy {
            image: id,
            buffer: BufferId::NULL,
            mip,
            layer,
            dst_offset: 0,
            src: s.buffer,
            src_offset: s.offset,
            bytes: bytes.len() as u64,
            mips: false,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            row_texels: 0,
        },
    );
    Ok(())
}

/// Uploads rectangle `rect` (`[x, y, w, h]`) of mip 0 of `layer`, its rows `row_texels` apart in `bytes` (0:
/// tight), at the head of the next graphics submit. Only the bytes the region reads are
/// staged. The region, the row length, a block-compressed grid, the copy-destination use and the byte count
/// are checked first, so a short buffer is never read past its end.
pub(crate) fn upload_region(
    sh: &Shared,
    b: &mut Backend,
    id: ImageId,
    layer: i32,
    rect: [i32; 4],
    row_texels: i32,
    bytes: &[u8],
) -> Outcome<()> {
    drain_parked(sh, b);
    fill_refusal(b, id, "UploadRegion")?;
    let Some(img) = b.res.images.get(id.0) else {
        return Err(Refusal::Stale);
    };
    let label = img.label.as_str();
    let [x, y, w, h] = rect;
    if let Err(why) = region_fault(&img.desc, layer, x, y, w, h, row_texels) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!(
                "UploadRegion into {label}: {w}x{h} at ({x}, {y}) of layer {layer}, rows {row_texels} apart: {why}"
            ),
        ));
    }
    let need = region_bytes(img.desc.fmt, w, h, row_texels);
    let Some(need) = need.filter(|&n| n <= bytes.len() as u64) else {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!(
                "UploadRegion into {label}: {} bytes for {w}x{h} with rows {row_texels} apart, which reads {need:?}",
                bytes.len()
            ),
        ));
    };
    // `need <= bytes.len()`, so the cut fits
    let s = copy::stage(sh, b, &bytes[..need as usize])?;
    update::queue_copy(
        b,
        update::PendingCopy {
            image: id,
            buffer: BufferId::NULL,
            mip: 0,
            layer,
            dst_offset: 0,
            src: s.buffer,
            src_offset: s.offset,
            bytes: need,
            mips: false,
            x,
            y,
            w,
            h,
            row_texels,
        },
    );
    Ok(())
}

/// Why rectangle `(x, y, w, h)` of mip 0 of `layer`, rows `row` texels apart (0: tight), cannot be copied into an
/// image made as `d`, or `Ok`. A volume takes a region of its first slice (layer 0); a block-compressed image
/// whole 4x4 blocks, a short block only at the image's edge.
fn region_fault(d: &ImageDescFfi, layer: i32, x: i32, y: i32, w: i32, h: i32, row: i32) -> Result<(), &'static str> {
    if w < 1 || h < 1 {
        return Err("the region is empty");
    }
    if row != 0 && row < w {
        return Err("its rows are shorter than the region");
    }
    // the range `vk_image_region_inside`'s proof covers (as `transfer::check_level`)
    if !(0..=MAX_EXTENT).contains(&d.w)
        || !(0..=MAX_EXTENT).contains(&d.h)
        || !(0..=MAX_DEPTH).contains(&d.d)
        || !(0..=i32::MAX / 6).contains(&d.layers)
    {
        return Err("the image's size is past what a region is uploaded for");
    }
    let vol = d.kind == IMAGE_KIND_TEX3D;
    if vol && layer != 0 {
        return Err("a volume takes regions of its first slice, layer 0");
    }
    let z = if vol { 0 } else { layer };
    let r = vk_image_region_inside(d.kind, d.w, d.h, d.d, d.mips, d.layers, 0, x, y, z, w, h, 1);
    match r.code {
        REGION_OK => {}
        REGION_BAD_LAYER | REGION_BAD_SLICE => return Err("no such layer"),
        REGION_BAD_XY => return Err("the region leaves the image"),
        _ => return Err("the image has no mip 0"),
    }
    if fmt_is_compressed(d.fmt) {
        if x % 4 != 0 || y % 4 != 0 || row % 4 != 0 {
            return Err("a compressed image is written in whole 4x4 blocks, and the corner or row is off the grid");
        }
        // inside the image (checked above), so `x + w` and `y + h` cannot overflow
        if (w % 4 != 0 && x + w != r.lw) || (h % 4 != 0 && y + h != r.lh) {
            return Err("the region ends inside a block short of the image's edge");
        }
    }
    Ok(())
}

/// Bytes a `w` x `h` region with rows `row` texels apart (0: tight) reads from its source in format `fmt`:
/// every row but the last at full length, the last only its `w` texels (block rows for a compressed format).
/// `None` for an empty region, a row shorter than it, or a count past `u64`.
fn region_bytes(fmt: u8, w: i32, h: i32, row: i32) -> Option<u64> {
    let row = if row == 0 { w } else { row };
    if w < 1 || h < 1 || row < w {
        return None;
    }
    let (w, h, row) = (w as u64, h as u64, row as u64);
    if fmt_is_compressed(fmt) {
        let units = (h.div_ceil(4) - 1).checked_mul(row.div_ceil(4))?.checked_add(w.div_ceil(4))?;
        units.checked_mul(fmt_block_bytes(fmt) as u64)
    } else {
        let units = (h - 1).checked_mul(row)?.checked_add(w)?;
        units.checked_mul(fmt_texel_bytes(fmt) as u64)
    }
}

/// Fills mips 1.. from mip 0 by blits ahead of the next submit; one mip does nothing.
/// A format the device cannot blit with a linear filter (compressed, depth, integer, or missing the features)
/// is refused.
pub(crate) fn generate_mips(sh: &Shared, b: &mut Backend, id: ImageId) -> Outcome<()> {
    drain_parked(sh, b);
    let Some(img) = b.res.images.get(id.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("GenerateMips: stale image")));
    };
    if img.desc.mips <= 1 {
        return Ok(());
    }
    let label = img.label.as_str();
    if let Some(why) = update::mips_missing(ImageUse::from_bits_truncate(img.desc.usage)) {
        return Err(b.faults.note(Refusal::BadArg, format_args!("GenerateMips: {label} {why}")));
    }
    let fmt = Format::from_u8(img.desc.fmt).unwrap_or(Format::Unknown);
    if fmt == Format::Unknown || fmt.is_compressed() || fmt.is_depth() || fmt.is_integer() {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("GenerateMips: {label} is {fmt:?}, which a linear blit cannot halve"),
        ));
    }
    let want = vk::FormatFeatureFlags::BLIT_SRC
        | vk::FormatFeatureFlags::BLIT_DST
        | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
    let have = features_of(sh, fmt);
    if !have.contains(want) {
        return Err(b.faults.note(
            Refusal::Unsupported,
            format_args!(
                "GenerateMips: {label}: this device offers {fmt:?} as {have:?}, which lacks {:?}",
                want & !have
            ),
        ));
    }
    update::queue_mips(b, id);
    Ok(())
}

/// The image's descriptor; `Stale` (unlogged) for an unknown id.
pub(crate) fn desc(b: &Backend, id: ImageId) -> Outcome<ImageDescFfi> {
    b.res.images.get(id.0).map(|i| i.desc).ok_or(Refusal::Stale)
}

/// The rows to flip when sampling a top-down image, else 0; 0 for an unknown id.
pub(crate) fn flip_height(b: &Backend, id: ImageId) -> i32 {
    b.res.images.get(id.0).map_or(0, |i| if i.top_down { i.desc.h } else { 0 })
}

// ---- bindless ----

/// The Vulkan 1.2 descriptor limits the bindless array's size answers to.
#[derive(Clone, Copy, Debug)]
struct BindlessLimits {
    set_sampled: u32,
    set_samplers: u32,
    stage_sampled: u32,
    stage_samplers: u32,
    stage_resources: u32,
}

/// Descriptors the bindless array holds: `want`, cut to what every update-after-bind limit leaves once set 0's
/// sampled slots (and, per stage, every set-0 binding and colour attachment) are counted, since those limits
/// count every set of the layout.
fn bindless_cap(want: u32, l: BindlessLimits) -> u32 {
    want.min(l.set_sampled.saturating_sub(SAMPLED_SLOTS))
        .min(l.set_samplers.saturating_sub(SAMPLED_SLOTS))
        .min(l.stage_sampled.saturating_sub(SAMPLED_SLOTS))
        .min(l.stage_samplers.saturating_sub(SAMPLED_SLOTS))
        .min(l.stage_resources.saturating_sub(SET0_RESOURCES))
}

/// Descriptors the bindless array would hold on a device reporting `p12`, or `Err` with the count when they are too
/// few to run on. The probe asks it before the engine's GL is taken away, the open again as it makes the array.
pub(crate) fn bindless_seats(p12: &vk::PhysicalDeviceVulkan12Properties<'_>) -> Result<u32, u32> {
    let cap = bindless_cap(
        BINDLESS_WANT,
        BindlessLimits {
            set_sampled: p12.max_descriptor_set_update_after_bind_sampled_images,
            set_samplers: p12.max_descriptor_set_update_after_bind_samplers,
            stage_sampled: p12.max_per_stage_descriptor_update_after_bind_sampled_images,
            stage_samplers: p12.max_per_stage_descriptor_update_after_bind_samplers,
            stage_resources: p12.max_per_stage_update_after_bind_resources,
        },
    );
    if cap < BINDLESS_MIN { Err(cap) } else { Ok(cap) }
}

/// Creates the bindless array: set 1's layout, its pool and set, the
/// nearest sampler, and slot 0's zero texel (`(0, 0, 0, 1)`, what an unfilled slot reads, as OpenGL's unbound
/// texture). Runs in the resource slice's open after staging opens and before the pipeline layout is made. On
/// `Err` it has released what it made and written why to `why`.
pub(crate) fn open_bindless(sh: &Shared, b: &mut Backend, why: &mut LineBuf) -> Outcome<()> {
    if b.res.bindless.set != vk::DescriptorSet::null() {
        return Ok(());
    }
    let mut p12 = vk::PhysicalDeviceVulkan12Properties::default();
    {
        let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut p12);
        // SAFETY: a query on the live instance's physical device; the chained struct lives across the call.
        unsafe { sh.gpu.instance.get_physical_device_properties2(sh.gpu.phys, &mut p2) };
    }
    let cap = match bindless_seats(&p12) {
        Ok(cap) => cap,
        Err(cap) => {
            let _ = write!(why, "bindless: the device's update-after-bind limits leave {cap} descriptors past set 0");
            return Err(Refusal::Unsupported);
        }
    };
    let made = make_bindless(sh, b, cap, why);
    if made.is_err() {
        drop_bindless(sh, b);
    }
    made
}

/// [`open_bindless`]'s objects, each stored as made so [`drop_bindless`] frees what a failure leaves.
fn make_bindless(sh: &Shared, b: &mut Backend, cap: u32, why: &mut LineBuf) -> Outcome<()> {
    let dev = &sh.gpu.device;
    let flags = [vk::DescriptorBindingFlags::PARTIALLY_BOUND
        | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND
        | vk::DescriptorBindingFlags::VARIABLE_DESCRIPTOR_COUNT];
    let binding = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .descriptor_count(cap)
        .stage_flags(vk::ShaderStageFlags::ALL)];
    let mut bf = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&flags);
    let lci = vk::DescriptorSetLayoutCreateInfo::default()
        .flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
        .bindings(&binding)
        .push_next(&mut bf);
    // SAFETY: `lci`, its binding and its chained flags (one per binding) live across the call; the device is open.
    match unsafe { dev.create_descriptor_set_layout(&lci, None) } {
        Ok(l) => b.res.bindless.layout = l,
        Err(r) => {
            let _ = write!(why, "vkCreateDescriptorSetLayout (bindless) returned {r:?}");
            return Err(Refusal::Driver);
        }
    }
    let size = [vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: cap }];
    let pci = vk::DescriptorPoolCreateInfo::default()
        .flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND)
        .max_sets(1)
        .pool_sizes(&size);
    // SAFETY: `pci` and its pool size live across the call; the device is open.
    match unsafe { dev.create_descriptor_pool(&pci, None) } {
        Ok(p) => b.res.bindless.pool = p,
        Err(r) => {
            let _ = write!(why, "vkCreateDescriptorPool (bindless) returned {r:?}");
            return Err(Refusal::Driver);
        }
    }
    let counts = [cap];
    let layouts = [b.res.bindless.layout];
    let mut vc = vk::DescriptorSetVariableDescriptorCountAllocateInfo::default().descriptor_counts(&counts);
    let ai = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(b.res.bindless.pool)
        .set_layouts(&layouts)
        .push_next(&mut vc);
    // SAFETY: `ai` names the live pool and layout made above, with one variable count per set; everything it
    // points at lives across the call.
    match unsafe { dev.allocate_descriptor_sets(&ai) } {
        Ok(sets) if !sets.is_empty() => b.res.bindless.set = sets[0],
        Ok(_) => {
            let _ = write!(why, "vkAllocateDescriptorSets (bindless) returned no set");
            return Err(Refusal::Driver);
        }
        Err(r) => {
            let _ = write!(why, "vkAllocateDescriptorSets (bindless) returned {r:?}");
            return Err(Refusal::Driver);
        }
    }
    let sci = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::NEAREST)
        .min_filter(vk::Filter::NEAREST)
        .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .min_lod(0.0)
        .max_lod(0.0);
    // SAFETY: `sci` is a complete create info with no extension chain; the device is open.
    match unsafe { dev.create_sampler(&sci, None) } {
        Ok(s) => b.res.bindless.nearest = s,
        Err(r) => {
            let _ = write!(why, "vkCreateSampler (bindless nearest) returned {r:?}");
            return Err(Refusal::Driver);
        }
    }
    labels::name_object(sh, b.res.bindless.layout, "bindless");
    labels::name_object(sh, b.res.bindless.pool, "bindless");
    labels::name_object(sh, b.res.bindless.set, "bindless");
    labels::name_object(sh, b.res.bindless.nearest, "bindless nearest");
    let bl = &mut b.res.bindless;
    bl.capacity = cap;
    bl.slots.clear();
    bl.slots.resize(cap as usize, Slot::EMPTY);
    bl.free.clear();
    bl.by_image.clear();
    // slot 0 is the zero texel's: handed out from 1
    bl.next = 1;
    let zero_desc = ImageDescFfi {
        kind: ImageKind::Tex2D as u8,
        fmt: Format::Rgba8 as u8,
        usage: ImageUse::SAMPLED.union(ImageUse::COPY_DST).bits(),
        w: 1,
        h: 1,
        d: 1,
        mips: 1,
        layers: 1,
        samples: 1,
    };
    let zero = match create(sh, b, &zero_desc, "bindless zero", "", true) {
        Ok(z) => z,
        Err(e) => {
            let _ = write!(why, "bindless: the zero texel was refused ({e:?}): {}", b.faults.last_text());
            return Err(e);
        }
    };
    b.res.bindless.zero = zero;
    if let Err(e) = upload(sh, b, zero, 0, 0, &[0, 0, 0, 255]) {
        let _ = write!(why, "bindless: the zero texel's upload was refused ({e:?}): {}", b.faults.last_text());
        return Err(e);
    }
    let view = b.res.images.get(zero.0).map_or(vk::ImageView::null(), |i| i.view);
    let bl = &mut b.res.bindless;
    bl.zero_view = view;
    bl.slots[0] = Slot { bound: true, image: zero, sampler: SamplerId::NULL };
    write_slot(sh, bl.set, 0, view, bl.nearest);
    Ok(())
}

/// Frees the bindless array, its zero texel and the parked deaths now, and resets it to not created.
/// Precondition: nothing pending or recorded reaches them.
fn drop_bindless(sh: &Shared, b: &mut Backend) {
    let zero = b.res.bindless.zero;
    if !zero.is_null() {
        if let Some(img) = b.res.images.remove(zero.0) {
            free_now(sh, b, img);
        }
    }
    let bl = core::mem::replace(&mut b.res.bindless, Bindless::new());
    for p in &bl.parked {
        retire::free(sh, p.dead);
    }
    if bl.nearest != vk::Sampler::null() {
        retire::free(sh, Dead::Sampler(bl.nearest));
    }
    // the pool frees its set with it
    if bl.pool != vk::DescriptorPool::null() {
        retire::free(sh, Dead::Pool(bl.pool));
    }
    if bl.layout != vk::DescriptorSetLayout::null() {
        retire::free(sh, Dead::SetLayout(bl.layout));
    }
}

/// Points slot `slot` of `set` at `view` sampled through `sampler`, in the layout a sampled image is read
/// in. No call for a set not created or a null view.
fn write_slot(sh: &Shared, set: vk::DescriptorSet, slot: u32, view: vk::ImageView, sampler: vk::Sampler) {
    if set == vk::DescriptorSet::null() || view == vk::ImageView::null() {
        return;
    }
    let info = [vk::DescriptorImageInfo {
        sampler,
        image_view: view,
        image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    }];
    let w = [vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(0)
        .dst_array_element(slot)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .image_info(&info)];
    // SAFETY: `set` is the live bindless set and every caller's `slot` is below its capacity (a slot record
    // exists for it); `view` and `sampler` are live; `info` outlives the call. The binding is update-after-bind,
    // so a set bound by recorded work may be written.
    unsafe { sh.gpu.device.update_descriptor_sets(&w, &[]) };
}

/// The Vulkan sampler a slot record's sampler id names: nearest for the null id (or one gone).
fn sampler_of(b: &Backend, id: SamplerId) -> vk::Sampler {
    if id.is_null() {
        return b.res.bindless.nearest;
    }
    b.res.samplers.get(id.0).map_or(b.res.bindless.nearest, |s| s.sampler)
}

/// Drops a slot's reference on sampler `id` (null: none); the last one frees it behind graphics stamp `at`.
fn release_sampler(b: &mut Backend, id: SamplerId, at: u64) {
    if id.is_null() {
        return;
    }
    let Some(s) = b.res.samplers.get_mut(id.0) else {
        return;
    };
    s.refs = s.refs.saturating_sub(1);
    if s.refs > 0 {
        return;
    }
    if let Some(s) = b.res.samplers.remove(id.0) {
        set_cache::invalidate_sampler(b, vk::Handle::as_raw(s.sampler));
        b.res.retire.push(Lane::Graphics, at, Dead::Sampler(s.sampler));
    }
}

/// Takes `slot` off `image`'s list.
fn unlist(by_image: &mut FxMap<u32, SmallVec<[u32; 2]>>, image: ImageId, slot: u32) {
    if image.is_null() {
        return;
    }
    if let Some(v) = by_image.get_mut(&image.0) {
        if let Some(p) = v.iter().position(|&s| s == slot) {
            v.swap_remove(p);
        }
        if v.is_empty() {
            by_image.remove(&image.0);
        }
    }
}

/// Image `id` is gone: every slot record naming it forgets it. A bound slot gives back its sampler reference
/// (behind `at`) and reads the zero texel from here on; a slot retiring behind earlier submits still names the
/// view until the retire queue rewrites it, so it is rewritten now only when `idle` (its view is freed now).
fn slots_gone(sh: &Shared, b: &mut Backend, id: ImageId, idle: bool, at: u64) {
    let Some(list) = b.res.bindless.by_image.remove(&id.0) else {
        return;
    };
    let (set, zero, nearest) = (b.res.bindless.set, b.res.bindless.zero_view, b.res.bindless.nearest);
    for &slot in &list {
        let (bound, sampler) = {
            let Some(s) = b.res.bindless.slots.get_mut(slot as usize) else {
                continue;
            };
            if s.image != id {
                continue;
            }
            s.image = ImageId::NULL;
            (s.bound, core::mem::replace(&mut s.sampler, SamplerId::NULL))
        };
        release_sampler(b, sampler, at);
        if bound || idle {
            write_slot(sh, set, slot, zero, nearest);
        }
    }
}

/// Rewrites every bound slot sampling image `id` to its current view (the zero texel's while it has none), with
/// its own sampler: after a move or a rebind remade the image's view. No call for an image no slot samples.
pub(crate) fn rebind_slots(sh: &Shared, b: &Backend, id: ImageId) {
    let bl = &b.res.bindless;
    let Some(list) = bl.by_image.get(&id.0) else {
        return;
    };
    let view = b.res.images.get(id.0).map_or(vk::ImageView::null(), |i| i.view);
    let view = if view == vk::ImageView::null() { bl.zero_view } else { view };
    for &slot in list {
        let Some(s) = bl.slots.get(slot as usize) else {
            continue;
        };
        if s.bound && s.image == id {
            write_slot(sh, bl.set, slot, view, sampler_of(b, s.sampler));
        }
    }
}

/// A bindless slot sampling `image` with `sampler` (null: nearest), the descriptor index in the
/// handle's low word; `NoRoom` when the array is full. The slot holds a reference on the sampler until it is
/// unbound or the image destroyed, so a sampler destroyed while a slot still samples through it is not freed
/// under it.
pub(crate) fn bindless(sh: &Shared, b: &mut Backend, image: ImageId, sampler: SamplerId) -> Outcome<BindlessHandle> {
    drain_parked(sh, b);
    if b.res.bindless.set == vk::DescriptorSet::null() {
        return Err(b.faults.note(Refusal::Unsupported, format_args!("Bindless: the bindless array is not open")));
    }
    let Some(img) = b.res.images.get(image.0) else {
        return Err(b.faults.note(Refusal::Stale, format_args!("Bindless: stale image")));
    };
    if matches!(img.backing, Backing::Alias { .. }) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Bindless: {} is in an alias group, whose images a rebind remakes", img.label),
        ));
    }
    let usage = ImageUse::from_bits_truncate(img.desc.usage);
    if !usage.intersects(ImageUse::SAMPLED.union(ImageUse::GREY)) || img.view == vk::ImageView::null() {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Bindless: {} is not made to be sampled ({usage:?})", img.label),
        ));
    }
    let view = img.view;
    let vk_sampler = if sampler.is_null() {
        b.res.bindless.nearest
    } else {
        match b.res.samplers.get(sampler.0) {
            Some(s) if s.refs < u32::MAX => s.sampler,
            Some(_) => {
                return Err(b.faults.note(
                    Refusal::NoRoom,
                    format_args!("Bindless: the sampler's reference count is full"),
                ));
            }
            None => return Err(b.faults.note(Refusal::Stale, format_args!("Bindless: stale sampler"))),
        }
    };
    let bl = &mut b.res.bindless;
    let slot = match bl.free.pop() {
        Some(s) => s,
        None if bl.next < bl.capacity => {
            bl.next += 1;
            bl.next - 1
        }
        None => {
            let cap = bl.capacity;
            return Err(b.faults.note(Refusal::NoRoom, format_args!("Bindless: all {cap} descriptors are in use")));
        }
    };
    let Some(rec) = bl.slots.get_mut(slot as usize) else {
        // unreachable: `slots` holds one record per descriptor and every slot handed out is below the capacity
        bl.free.push(slot);
        return Err(b.faults.note(Refusal::NoRoom, format_args!("Bindless: slot {slot} has no record")));
    };
    let old = core::mem::replace(rec, Slot { bound: true, image, sampler }).image;
    unlist(&mut bl.by_image, old, slot);
    bl.by_image.entry(image.0).or_default().push(slot);
    let set = bl.set;
    if !sampler.is_null() {
        if let Some(s) = b.res.samplers.get_mut(sampler.0) {
            s.refs += 1;
        }
    }
    write_slot(sh, set, slot, view, vk_sampler);
    Ok(BindlessHandle(u64::from(slot)))
}

/// Frees a bindless slot after the submits that may sample it: rewritten to the zero texel, then handed out
/// again, and its sampler reference given back behind the same submits. The null handle (the zero texel's) does
/// nothing; one past the table or not handed out is `BadArg` (one unbound twice would be handed out twice).
pub(crate) fn unbind(sh: &Shared, b: &mut Backend, h: BindlessHandle) -> Outcome<()> {
    if h.0 == 0 {
        return Ok(());
    }
    drain_parked(sh, b);
    let cap = b.res.bindless.capacity;
    if h.0 >= u64::from(cap) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("Unbind: handle {} is past the table's {cap} descriptors", h.0),
        ));
    }
    let slot = h.0 as u32;
    let at = retire_stamp(b, 0);
    let sampler = match b.res.bindless.slots.get_mut(slot as usize) {
        Some(s) if s.bound => {
            s.bound = false;
            core::mem::replace(&mut s.sampler, SamplerId::NULL)
        }
        _ => {
            return Err(b.faults.note(Refusal::BadArg, format_args!("Unbind: handle {} is not handed out", h.0)));
        }
    };
    // the slot first: the queue rewrites it before the sampler it names is freed at the same stamp
    b.res.retire.push(Lane::Graphics, at, Dead::BindlessSlot(slot));
    release_sampler(b, sampler, at);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-sample descriptor; `size` is `[w, h, d, mips, layers]`.
    fn d(kind: ImageKind, fmt: Format, usage: ImageUse, size: [i32; 5]) -> ImageDescFfi {
        let [w, h, depth, mips, layers] = size;
        ImageDescFfi { kind: kind as u8, fmt: fmt as u8, usage: usage.bits(), w, h, d: depth, mips, layers, samples: 1 }
    }

    fn tex(fmt: Format, w: i32, h: i32) -> ImageDescFfi {
        d(ImageKind::Tex2D, fmt, ImageUse::SAMPLED | ImageUse::COPY_DST, [w, h, 1, 1, 1])
    }

    #[test]
    fn every_use_is_bound_to_a_feature_or_free_of_one() {
        assert_eq!(FEATURE_BOUND.union(FEATURE_FREE), ImageUse::all());
        assert!(FEATURE_BOUND.intersection(FEATURE_FREE).is_empty());
    }

    #[test]
    fn needs_asks_what_each_use_reaches() {
        type F = vk::FormatFeatureFlags;
        assert_eq!(needs(ImageUse::SAMPLED, Format::Rgba8), F::SAMPLED_IMAGE | F::SAMPLED_IMAGE_FILTER_LINEAR);
        assert_eq!(needs(ImageUse::GREY, Format::R8), F::SAMPLED_IMAGE | F::SAMPLED_IMAGE_FILTER_LINEAR);
        // nothing filters an integer texel
        assert_eq!(needs(ImageUse::SAMPLED, Format::R32Ui), F::SAMPLED_IMAGE);
        assert_eq!(needs(ImageUse::COLOR_TARGET, Format::Rgba16F), F::COLOR_ATTACHMENT | F::COLOR_ATTACHMENT_BLEND);
        // a depth format attaches at the depth point whatever it names
        assert_eq!(needs(ImageUse::COLOR_TARGET, Format::D32F), F::DEPTH_STENCIL_ATTACHMENT);
        assert_eq!(needs(ImageUse::DEPTH_TARGET, Format::D24S8), F::DEPTH_STENCIL_ATTACHMENT);
        assert_eq!(needs(ImageUse::STORAGE, Format::Rgba8), F::STORAGE_IMAGE);
        assert_eq!(needs(ImageUse::COPY_SRC, Format::Rgba8), F::BLIT_SRC | F::TRANSFER_SRC);
        assert_eq!(needs(ImageUse::COPY_DST, Format::Rgba8), F::BLIT_DST | F::TRANSFER_DST);
        assert_eq!(needs(ImageUse::ASYNC | ImageUse::NO_SPILL | ImageUse::TRANSIENT, Format::Rgba8), F::empty());
    }

    #[test]
    fn use_refusal_names_each_bad_combination() {
        let r = |u: ImageUse, a: bool| use_refusal_text(u, Format::Rgba8, a);
        assert_eq!(r(ImageUse::empty(), false), Some("names no use at all"));
        assert_eq!(r(ImageUse::ASYNC, false), Some("names no use at all"));
        // a depth format always attaches, so it names a use
        assert_eq!(use_refusal_text(ImageUse::empty(), Format::D32F, false), None);
        assert!(r(ImageUse::GREY | ImageUse::STORAGE, false).is_some());
        assert_eq!(
            r(ImageUse::TRANSIENT | ImageUse::COLOR_TARGET | ImageUse::SAMPLED, false),
            Some("is transient and also reached outside its pass")
        );
        assert_eq!(
            use_refusal_text(ImageUse::TRANSIENT, Format::Rgba8, false),
            Some("is transient and no attachment")
        );
        assert_eq!(
            r(ImageUse::TRANSIENT | ImageUse::COLOR_TARGET, true),
            Some("is transient and in an alias lane, whose memory outlives a pass")
        );
        assert_eq!(r(ImageUse::TRANSIENT | ImageUse::COLOR_TARGET, false), None);
        assert_eq!(r(ImageUse::SAMPLED | ImageUse::COPY_DST, true), None);
    }

    #[test]
    fn use_refusal_refuses_unknown_bits() {
        let mut buf = [0u8; 128];
        let mut out = TextOut::new(&mut buf);
        let mut bad = tex(Format::Rgba8, 4, 4);
        bad.usage = 0x8000;
        assert!(use_refusal(&bad, &mut out));
        let mut buf = [0u8; 128];
        let mut out = TextOut::new(&mut buf);
        assert!(!use_refusal(&tex(Format::Rgba8, 4, 4), &mut out));
        assert_eq!(out.total(), 0);
    }

    #[test]
    fn max_mips_counts_halvings_to_one() {
        assert_eq!(max_mips(1, 1, 1), 1);
        assert_eq!(max_mips(2, 1, 1), 2);
        assert_eq!(max_mips(256, 256, 1), 9);
        assert_eq!(max_mips(255, 3, 1), 8);
        assert_eq!(max_mips(4, 4, 64), 7);
        assert_eq!(max_mips(65_536, 1, 1), 17);
        assert_eq!(max_mips(0, 0, 0), 1);
    }

    #[test]
    fn shape_fault_bounds_every_dimension() {
        assert_eq!(shape_fault(&tex(Format::Rgba8, 1, 1), 8), None);
        assert!(shape_fault(&tex(Format::Unknown, 1, 1), 8).is_some());
        assert!(shape_fault(&tex(Format::Rgba8, 0, 1), 8).is_some());
        assert!(shape_fault(&tex(Format::Rgba8, 65_537, 1), 8).is_some());
        let mut x = tex(Format::Rgba8, 4, 4);
        x.kind = 9;
        assert!(shape_fault(&x, 8).is_some());
        let mut x = tex(Format::Rgba8, 4, 4);
        x.mips = 4;
        assert!(shape_fault(&x, 8).is_some());
        x.mips = 3;
        assert_eq!(shape_fault(&x, 8), None);
        let cube = d(ImageKind::Cube, Format::Rgba8, ImageUse::SAMPLED, [8, 4, 1, 1, 1]);
        assert!(shape_fault(&cube, 8).is_some());
        let vol = d(ImageKind::Tex3D, Format::Rgba8, ImageUse::SAMPLED, [4, 4, 0, 1, 1]);
        assert!(shape_fault(&vol, 8).is_some());
        let vol = d(ImageKind::Tex3D, Format::Rgba8, ImageUse::SAMPLED, [4, 4, 64, 7, 1]);
        assert_eq!(shape_fault(&vol, 8), None);
        let arr = d(ImageKind::Tex2DArray, Format::Rgba8, ImageUse::SAMPLED, [4, 4, 1, 1, 16_385]);
        assert!(shape_fault(&arr, 8).is_some());
    }

    #[test]
    fn shape_fault_keeps_multisampling_to_single_2d_targets() {
        let mut ms = d(ImageKind::Tex2D, Format::Rgba8, ImageUse::COLOR_TARGET, [64, 64, 1, 1, 1]);
        ms.samples = 4;
        assert_eq!(shape_fault(&ms, 8), None);
        assert!(shape_fault(&ms, 2).is_some());
        ms.samples = 3;
        assert!(shape_fault(&ms, 8).is_some());
        ms.samples = 4;
        ms.mips = 2;
        assert!(shape_fault(&ms, 8).is_some());
        ms.mips = 1;
        ms.usage |= ImageUse::STORAGE.bits();
        assert!(shape_fault(&ms, 8).is_some());
    }

    #[test]
    fn bindless_cap_counts_set_zero_against_every_limit() {
        let roomy = BindlessLimits {
            set_sampled: 1 << 20,
            set_samplers: 1 << 20,
            stage_sampled: 1 << 20,
            stage_samplers: 1 << 20,
            stage_resources: 1 << 20,
        };
        assert_eq!(bindless_cap(BINDLESS_WANT, roomy), BINDLESS_WANT);
        assert_eq!(bindless_cap(BINDLESS_WANT, BindlessLimits { stage_samplers: 1000, ..roomy }), 1000 - SAMPLED_SLOTS);
        assert_eq!(bindless_cap(BINDLESS_WANT, BindlessLimits { set_sampled: 500, ..roomy }), 500 - SAMPLED_SLOTS);
        assert_eq!(bindless_cap(BINDLESS_WANT, BindlessLimits { stage_resources: 200, ..roomy }), 200 - SET0_RESOURCES);
        // a limit below set 0's share leaves nothing, not a wrapped count
        assert_eq!(bindless_cap(BINDLESS_WANT, BindlessLimits { set_samplers: 16, ..roomy }), 0);
    }

    #[test]
    fn region_bytes_reads_full_rows_but_the_last() {
        let rgba = Format::Rgba8 as u8;
        assert_eq!(region_bytes(rgba, 4, 4, 0), Some(64));
        assert_eq!(region_bytes(rgba, 4, 4, 10), Some((3 * 10 + 4) * 4));
        assert_eq!(region_bytes(rgba, 4, 1, 100), Some(16));
        assert_eq!(region_bytes(rgba, 4, 4, 3), None);
        assert_eq!(region_bytes(rgba, 0, 4, 0), None);
        assert_eq!(region_bytes(rgba, 4, -1, 0), None);
        let bc1 = Format::Bc1 as u8;
        let bc3 = Format::Bc3 as u8;
        assert_eq!(region_bytes(bc1, 8, 8, 0), Some(4 * 8));
        assert_eq!(region_bytes(bc3, 8, 8, 16), Some((4 + 2) * 16));
        assert_eq!(region_bytes(bc3, 6, 6, 0), Some(4 * 16));
        // the largest region still counts in u64: (M - 1) * M + M texels of 4 bytes, M = i32::MAX
        let m = i32::MAX as u64;
        assert_eq!(region_bytes(rgba, i32::MAX, i32::MAX, 0), Some(((m - 1) * m + m) * 4));
    }

    #[test]
    fn region_fault_keeps_regions_inside_and_on_the_block_grid() {
        let img = tex(Format::Rgba8, 16, 8);
        assert_eq!(region_fault(&img, 0, 0, 0, 16, 8, 0), Ok(()));
        assert_eq!(region_fault(&img, 0, 4, 2, 4, 4, 16), Ok(()));
        assert!(region_fault(&img, 0, 0, 0, 0, 8, 0).is_err());
        assert!(region_fault(&img, 0, 0, 0, 16, 8, 8).is_err());
        assert!(region_fault(&img, 0, 12, 0, 8, 8, 0).is_err());
        assert!(region_fault(&img, 0, -1, 0, 4, 4, 0).is_err());
        assert!(region_fault(&img, 1, 0, 0, 4, 4, 0).is_err());
        let arr = d(ImageKind::Tex2DArray, Format::Rgba8, ImageUse::COPY_DST, [8, 8, 1, 1, 3]);
        assert_eq!(region_fault(&arr, 2, 0, 0, 8, 8, 0), Ok(()));
        assert!(region_fault(&arr, 3, 0, 0, 8, 8, 0).is_err());
        let vol = d(ImageKind::Tex3D, Format::Rgba8, ImageUse::COPY_DST, [8, 8, 4, 1, 1]);
        assert_eq!(region_fault(&vol, 0, 0, 0, 8, 8, 0), Ok(()));
        assert!(region_fault(&vol, 1, 0, 0, 8, 8, 0).is_err());
        let bc = tex(Format::Bc1, 10, 10);
        assert_eq!(region_fault(&bc, 0, 0, 0, 8, 8, 0), Ok(()));
        assert_eq!(region_fault(&bc, 0, 8, 8, 2, 2, 0), Ok(()));
        assert!(region_fault(&bc, 0, 2, 0, 4, 4, 0).is_err());
        assert!(region_fault(&bc, 0, 0, 0, 6, 4, 0).is_err());
        assert!(region_fault(&bc, 0, 0, 0, 4, 4, 6).is_err());
    }

    #[test]
    fn unlist_drops_a_slot_and_an_emptied_list() {
        let mut m: FxMap<u32, SmallVec<[u32; 2]>> = fx_map();
        m.entry(7).or_default().push(3);
        m.entry(7).or_default().push(5);
        unlist(&mut m, ImageId(7), 3);
        assert_eq!(m.get(&7).map(|v| v.as_slice()), Some(&[5][..]));
        unlist(&mut m, ImageId(7), 9);
        unlist(&mut m, ImageId(7), 5);
        assert!(m.get(&7).is_none());
        unlist(&mut m, ImageId::NULL, 1);
    }
}
