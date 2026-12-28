//! Residency: where resources land when device memory is full (the overflow
//! policy is `cx_core`'s), the move-back of spilled images, and the no-room protocol's wanted bytes (see
//! [`crate::resources`]).
//!
//! Also the image create description every image path shares: a moved-back
//! image is remade from it, as are alias members.
//!
//! What a move-back holds to:
//! - The bindless slots sampling the image are rewritten to its new view
//!   ([`crate::resources::images::rebind_slots`]); the old view is destroyed.
//! - Only an image with its own allocation moves: remade as an image of its own, an alias member would leave its
//!   group and the window's image its swapchain.
//! - The transfer lane is waited past its last copy into the old image before that image is freed (#753).
//! - A transient attachment keeps its lazily-allocated preference.
//! - The moves sum wraps: it only compares for change.
//! - A refused `vkCreateImageView` keeps the image in place, never with a null view.

use alloc::vec::Vec;
use ash::vk;
use cx_core::graphics::vk::backend::{
    vk_image_bytes, vk_image_is_high_priority, vk_next_move_back_frame, vk_should_try_move_back, OVERFLOW_REFUSE,
};

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::device::labels::{self, NAME_CAP};
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome};
use crate::execute::barriers;
use crate::pipeline::set_cache;
use crate::resources::images::{self, Backing};
use crate::resources::memory::{self, Placed, HIGH_PRIORITY, LOW_PRIORITY};
use crate::resources::retire::Dead;
use crate::resources::{alias, transfer};
use crate::toolchain::vma::MemoryUse;
use crate::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse};
use crate::Refusal;

/// Residency state.
pub struct Residency {
    /// Bytes the last no-room refusal wanted: 0 after a placement succeeds, `EVICT_NOTHING` when no eviction makes room.
    pub(crate) wanted: i64,
    /// Frames ended on this device: the move-back check counts one each, so it is the residency clock.
    pub(crate) move_back_checks: i64,
    pub(crate) move_back_tries: i32,
    /// Bumped whenever any image moves back (`moved_back`'s `seen`).
    pub(crate) moved_epoch: i32,
    /// Images placed in system RAM that have not moved back yet; a stale id is dropped at the next try.
    pub(crate) spilled: Vec<ImageId>,
    /// An alias group's allocation was placed in system RAM and has not moved back yet.
    pub(crate) groups_spilled: bool,
    /// The first frame the next move-back try may run at.
    pub(crate) next_move_back: i64,
}

impl Residency {
    /// Nothing wanted.
    pub const fn new() -> Self {
        Self {
            wanted: 0,
            move_back_checks: 0,
            move_back_tries: 0,
            moved_epoch: 0,
            spilled: Vec::new(),
            groups_spilled: false,
            next_move_back: 0,
        }
    }
}

/// Bytes the last `NoRoom` create wanted (0: none pending, below 0: an eviction makes it no room).
pub(crate) fn evict_wanted(b: &Backend) -> i64 {
    b.res.residency.wanted
}

/// Notes image `id` as placed in system RAM, for the move-back check. The image slice's
/// create calls it when a placement spilled. Cold.
pub(crate) fn note_spilled(b: &mut Backend, id: ImageId) {
    let s = &mut b.res.residency.spilled;
    if !s.contains(&id) {
        s.push(id);
    }
}

/// The move-back check every frame's end runs once: an image in system RAM goes back to
/// device memory once the device-local blocks VMA holds fall under 80% of those heaps' size, at most one try a
/// period. A spilled alias group is marked to move at its next shrink. With nothing in system RAM it only
/// counts.
pub(crate) fn move_back_check(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let r = &mut b.res.residency;
    r.move_back_checks = r.move_back_checks.saturating_add(1);
    let frame = r.move_back_checks;
    let has_spilled = !r.spilled.is_empty() || r.groups_spilled;
    if !has_spilled || frame < r.next_move_back {
        return Ok(());
    }
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let size = memory::device_local(sh, b).size;
    if !vk_should_try_move_back(has_spilled, frame, b.res.residency.next_move_back, memory::device_blocks(sh), size) {
        return Ok(());
    }
    let r = &mut b.res.residency;
    r.next_move_back = vk_next_move_back_frame(frame);
    r.move_back_tries = r.move_back_tries.saturating_add(1);
    let mut out = Ok(());
    let mut i = b.res.residency.spilled.len();
    while i > 0 {
        i -= 1;
        let id = b.res.residency.spilled[i];
        let done = if b.res.images.get(id.0).is_none() {
            true
        } else {
            match move_back(sh, b, id) {
                Ok(moved) => moved,
                Err(e) => {
                    out = Err(e);
                    break;
                }
            }
        };
        if done {
            b.res.residency.spilled.remove(i);
        }
    }
    let res = &mut b.res;
    res.residency.groups_spilled = false;
    for g in &mut res.alias.groups {
        let Some(a) = g.memory else {
            continue;
        };
        if !g.live || !memory::off_device(sh, a) {
            continue;
        }
        g.state.move_back = true;
        res.residency.groups_spilled = true;
        res.alias.shrink_due = true;
    }
    out
}

/// Remakes image `id` in device memory under the same id, its old image retired behind its last use.
/// `Ok(false)` (the old image kept, drawing) when device memory still has no room, the device
/// refused, or the image does not own its allocation (an alias member moves with its group; the window's image
/// never moves). Its contents start over: the owner sees `moves` change.
fn move_back(sh: &Shared, b: &mut Backend, id: ImageId) -> Outcome<bool> {
    let Some(img) = b.res.images.get(id.0) else {
        return Ok(false);
    };
    let Backing::Own(old_alloc) = img.backing else {
        return Ok(false);
    };
    let desc = img.desc;
    if sh.is_lost() {
        return Err(Refusal::DeviceLost);
    }
    let Some(ci) = image_info(&desc, false) else {
        return Ok(false);
    };
    // a transfer-queue copy into the old image must land before it is freed (#753)
    quiet_transfer(sh, b, id)?;
    let usage = ImageUse::from_bits_truncate(desc.usage);
    let fams = memory::families(sh, false);
    let ci = if usage.contains(ImageUse::ASYNC) && fams.len() > 1 {
        ci.sharing_mode(vk::SharingMode::CONCURRENT).queue_family_indices(&fams)
    } else {
        ci
    };
    let mem = MemoryUse {
        priority: if vk_image_is_high_priority(desc.usage) { HIGH_PRIORITY } else { LOW_PRIORITY },
        preferred: if usage.contains(ImageUse::TRANSIENT) {
            vk::MemoryPropertyFlags::LAZILY_ALLOCATED
        } else {
            vk::MemoryPropertyFlags::empty()
        },
        ..MemoryUse::default()
    };
    // a move is no create: what the no-room protocol wants stays as it was
    let wanted = b.res.residency.wanted;
    let placed = memory::place(sh, b, &mem, image_bytes(&desc), OVERFLOW_REFUSE, false, |m| sh.gpu.vma.create_image(&ci, m));
    b.res.residency.wanted = wanted;
    let Placed::Done { made: image, alloc, info, .. } = placed else {
        return Ok(false);
    };
    let view = match make_view(sh, image, &desc) {
        Ok(v) => v,
        Err(r) => {
            // made above and never named by a submit or descriptor
            crate::resources::retire::free(sh, Dead::Image(image, Some(alloc)));
            let mut l = LineBuf::new();
            let label = b.res.images.get(id.0).map_or("", |i| i.label.as_str());
            let _ = core::fmt::Write::write_fmt(
                &mut l,
                format_args!("VkBackend: image {label}: vkCreateImageView refused its move back ({r:?}); it stays in system RAM"),
            );
            cx_host::runtime::log::global_always(l.as_str());
            return Ok(false);
        }
    };
    let free_at = sync::free_stamp(b);
    let at = free_at.max(b.res.images.get(id.0).map_or(0, |i| i.last_use));
    retire_views(b, id, at);
    let res = &mut b.res;
    let Some(img) = res.images.get_mut(id.0) else {
        // unreachable: the id was live above and nothing between removes it
        crate::resources::retire::free(sh, Dead::View(view));
        crate::resources::retire::free(sh, Dead::Image(image, Some(alloc)));
        return Ok(false);
    };
    labels::name_object(sh, image, &img.label);
    let mut name = [0u8; NAME_CAP];
    sh.gpu.vma.set_name(alloc, labels::cstr_in(&mut name, &img.label));
    let old_image = core::mem::replace(&mut img.image, image);
    img.view = view;
    img.backing = Backing::Own(alloc);
    let old_size = core::mem::replace(&mut img.info, info).size;
    img.moves = img.moves.wrapping_add(1);
    res.memory.took(info.size);
    res.memory.gave(old_size);
    res.retire.push(Lane::Graphics, at, Dead::Image(old_image, Some(old_alloc)));
    res.residency.moved_epoch = res.residency.moved_epoch.wrapping_add(1);
    // what the transfer queue released was the old image: the new one has nothing to acquire
    transfer::forget_handover(b, id);
    barriers::settle(b, id, vk::ImageLayout::UNDEFINED);
    images::rebind_slots(sh, b, id);
    Ok(true)
}

/// Takes image `id`'s views out and retires them behind graphics stamp `at`, every descriptor set cached on
/// them dropped; the image itself stays. The recorder's own cached views of the image retire once it sees the
/// image's handle change (`purge_views`).
pub(crate) fn retire_views(b: &mut Backend, id: ImageId, at: u64) {
    let Some(img) = b.res.images.get_mut(id.0) else {
        return;
    };
    let view = core::mem::replace(&mut img.view, vk::ImageView::null());
    let mut layers = core::mem::take(&mut img.layer_views);
    for &v in layers.iter().chain(core::iter::once(&view)) {
        if v == vk::ImageView::null() {
            continue;
        }
        set_cache::invalidate_object(b, vk::Handle::as_raw(v));
        b.res.retire.push(Lane::Graphics, at, Dead::View(v));
    }
    // the emptied list goes back, keeping its capacity
    layers.clear();
    if let Some(img) = b.res.images.get_mut(id.0) {
        img.layer_views = layers;
    }
}

/// Drops the unsubmitted transfer-queue uploads to `id` and waits until the transfer lane has passed the last
/// submitted one that writes it: what precedes freeing or remaking an image now (#753).
pub(crate) fn quiet_transfer(sh: &Shared, b: &mut Backend, id: ImageId) -> Outcome<()> {
    transfer::cancel_image(b, id);
    let held = transfer::held_until(b, id);
    if held != 0 && !sync::passed(b, Lane::Transfer, held) {
        sync::wait_lane(sh, b, Lane::Transfer, held)?;
    }
    Ok(())
}

/// Has any of `ids` moved since `seen` (updated)?. A null or stale id counts no moves.
pub(crate) fn moved_back(b: &Backend, seen: &mut i32, ids: &[ImageId]) -> bool {
    let sum = moves_sum(ids.iter().map(|&id| moves(b, id)));
    if sum == *seen {
        return false;
    }
    *seen = sum;
    true
}

/// The moves summed, wrapping: the sum is only compared for change.
fn moves_sum(moves: impl Iterator<Item = i32>) -> i32 {
    moves.fold(0, i32::wrapping_add)
}

/// Image moves; 0 for a stale id.
pub(crate) fn moves(b: &Backend, id: ImageId) -> i32 {
    b.res.images.get(id.0).map_or(0, |i| i.moves)
}

/// Is the image in system RAM (on a heap that is not device-local)? An alias member answers for the allocation
/// it is bound into; false for a stale id or the window's image.
pub(crate) fn image_in_system_ram(sh: &Shared, b: &Backend, id: ImageId) -> bool {
    let Some(img) = b.res.images.get(id.0) else {
        return false;
    };
    match img.backing {
        Backing::Own(a) => memory::off_device(sh, a),
        Backing::Alias { group, member } => alias::member_home(b, group, member).is_some_and(|a| memory::off_device(sh, a)),
        Backing::Swapchain => false,
    }
}

/// As [`image_in_system_ram`] for a buffer.
pub(crate) fn buffer_in_system_ram(sh: &Shared, b: &Backend, id: crate::types::BufferId) -> bool {
    b.res.buffers.get(id.0).is_some_and(|x| !memory::type_on_device(sh, x.info.memory_type))
}

/// Self-check hook: moves `id` back now, as a move-back period does a spilled image;
/// false for a stale id, an image that does not own its memory, or no room.
pub(crate) fn move_back_for_check(sh: &Shared, b: &mut Backend, id: ImageId) -> Outcome<bool> {
    if b.res.images.get(id.0).is_none() {
        return Ok(false);
    }
    move_back(sh, b, id)
}

/// Self-check hook: the tracked layout (`VkImageLayout` raw), UNDEFINED for a stale id.
pub(crate) fn layout_for_check(b: &Backend, id: ImageId) -> i32 {
    b.res.images.get(id.0).map_or(vk::ImageLayout::UNDEFINED.as_raw(), |i| i.layout.as_raw())
}

/// Forgets the spilled images and the move-back clock's schedule (the counters stay for the stats). Part of the
/// slice's close; idempotent.
pub(crate) fn close(b: &mut Backend) {
    let r = &mut b.res.residency;
    r.spilled.clear();
    r.groups_spilled = false;
    r.next_move_back = 0;
    r.wanted = 0;
}

// ---- the image description every image path creates from ----

/// `desc` as Vulkan creates it, optimally tiled and exclusive: a cube's layers are its faces,
/// six per cube; a 3D image has one layer and at least one slice. `alias` adds `VK_IMAGE_CREATE_ALIAS_BIT`, so
/// drivers (notably RADV GFX11 DCC) turn off compression and fast-clear metadata the group's differently
/// formatted members could not share. `None` for a descriptor no image can have (an unknown kind or format,
/// a size, mip or layer count below 1, a cube count that overflows).
pub(crate) fn image_info<'a>(desc: &ImageDescFfi, alias: bool) -> Option<vk::ImageCreateInfo<'a>> {
    let kind = ImageKind::from_u8(desc.kind)?;
    let fmt = Format::from_u8(desc.fmt)?;
    if desc.w < 1 || desc.h < 1 || desc.mips < 1 || fmt == Format::Unknown {
        return None;
    }
    let layers = convert::vk_layers(kind, desc.layers)?;
    let mut flags = if matches!(kind, ImageKind::Cube | ImageKind::CubeArray) {
        vk::ImageCreateFlags::CUBE_COMPATIBLE
    } else {
        vk::ImageCreateFlags::empty()
    };
    if alias {
        flags |= vk::ImageCreateFlags::ALIAS;
    }
    let depth = if matches!(kind, ImageKind::Tex3D) { desc.d.max(1) as u32 } else { 1 };
    Some(
        vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(convert::image_type(kind))
            .format(convert::format(fmt))
            .extent(vk::Extent3D { width: desc.w as u32, height: desc.h as u32, depth })
            .mip_levels(desc.mips as u32)
            .array_layers(layers)
            .samples(vk::SampleCountFlags::from_raw(desc.samples.max(1) as u32))
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage_of(ImageUse::from_bits_truncate(desc.usage), fmt))
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED),
    )
}

/// The usage mask `usage` declares and no more: a flag the device cannot rule out can cost a target
/// its framebuffer compression. A depth format attaches at the depth point whatever it names.
pub(crate) fn usage_of(usage: ImageUse, fmt: Format) -> vk::ImageUsageFlags {
    let mut u = vk::ImageUsageFlags::empty();
    if usage.intersects(ImageUse::SAMPLED | ImageUse::GREY) {
        u |= vk::ImageUsageFlags::SAMPLED;
    }
    if usage.contains(ImageUse::COPY_SRC) {
        u |= vk::ImageUsageFlags::TRANSFER_SRC;
    }
    if usage.contains(ImageUse::COPY_DST) {
        u |= vk::ImageUsageFlags::TRANSFER_DST;
    }
    if usage.contains(ImageUse::COLOR_TARGET) && !fmt.is_depth() {
        u |= vk::ImageUsageFlags::COLOR_ATTACHMENT;
    }
    if usage.contains(ImageUse::DEPTH_TARGET) || fmt.is_depth() {
        u |= vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT;
    }
    if usage.contains(ImageUse::STORAGE) {
        u |= vk::ImageUsageFlags::STORAGE;
    }
    if usage.contains(ImageUse::TRANSIENT) {
        u |= vk::ImageUsageFlags::TRANSIENT_ATTACHMENT;
    }
    u
}

/// The whole-image view of `image` as a shader declares `desc`'s kind: every mip and
/// layer; a grey image reads red into all three colours and alpha as 1. A depth-stencil format's sampled view
/// names the depth aspect alone (a view may not sample both). `None` for a descriptor [`image_info`] refuses.
pub(crate) fn view_info<'a>(image: vk::Image, desc: &ImageDescFfi) -> Option<vk::ImageViewCreateInfo<'a>> {
    let kind = ImageKind::from_u8(desc.kind)?;
    let fmt = Format::from_u8(desc.fmt)?;
    if desc.mips < 1 {
        return None;
    }
    let layer_count = convert::vk_layers(kind, desc.layers)?;
    let components = if ImageUse::from_bits_truncate(desc.usage).contains(ImageUse::GREY) {
        vk::ComponentMapping {
            r: vk::ComponentSwizzle::R,
            g: vk::ComponentSwizzle::R,
            b: vk::ComponentSwizzle::R,
            a: vk::ComponentSwizzle::ONE,
        }
    } else {
        vk::ComponentMapping::default()
    };
    let aspect_mask = if fmt.is_depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR };
    Some(
        vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(convert::view_type(kind, desc.layers, -1, false))
            .format(convert::format(fmt))
            .components(components)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask,
                base_mip_level: 0,
                level_count: desc.mips as u32,
                base_array_layer: 0,
                layer_count,
            }),
    )
}

/// Does an image made for `usage` take a view (Vulkan refuses a view of an image only copies reach)?
pub(crate) fn view_capable(usage: ImageUse, fmt: Format) -> bool {
    usage_of(usage, fmt).intersects(
        vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::STORAGE
            | vk::ImageUsageFlags::COLOR_ATTACHMENT
            | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
            | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT,
    )
}

/// Makes the whole-image view [`view_info`] describes; the null view, and no call, for an image no view can
/// serve ([`view_capable`]). Every path that makes an image's view goes through here (create, a move back, an
/// alias member's bind), so a copy-only image is treated the same on each.
pub(crate) fn make_view(sh: &Shared, image: vk::Image, desc: &ImageDescFfi) -> Result<vk::ImageView, vk::Result> {
    let fmt = Format::from_u8(desc.fmt).ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
    if !view_capable(ImageUse::from_bits_truncate(desc.usage), fmt) {
        return Ok(vk::ImageView::null());
    }
    let ci = view_info(image, desc).ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
    // SAFETY: `ci` holds no pointers (no pNext) and lives across the call; `image` is a live image of this device
    // made from `desc`, so the range lies inside it.
    unsafe { sh.gpu.device.create_image_view(&ci, None) }
}

/// Bytes every mip and layer of `desc` holds tightly packed: what placing it asks of a heap.
/// The dimensions are clamped into the range `cx_core`'s proof covers first, so a hostile descriptor sizes as
/// the largest one it allows instead of overflowing.
pub(crate) fn image_bytes(desc: &ImageDescFfi) -> i64 {
    vk_image_bytes(
        desc.kind,
        desc.fmt,
        desc.w.clamp(0, 65_536),
        desc.h.clamp(0, 65_536),
        desc.d.clamp(0, 4_096),
        desc.mips.clamp(0, 32),
        desc.layers.clamp(0, 16_384),
        desc.samples.clamp(0, 64),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(kind: ImageKind, fmt: Format, usage: ImageUse) -> ImageDescFfi {
        ImageDescFfi {
            kind: kind as u8,
            fmt: fmt as u8,
            usage: usage.bits(),
            w: 64,
            h: 32,
            d: 0,
            mips: 3,
            layers: 2,
            samples: 0,
        }
    }

    #[test]
    fn moves_sum_wraps_instead_of_overflowing() {
        assert_eq!(moves_sum([1, 2, 3].into_iter()), 6);
        assert_eq!(moves_sum([i32::MAX, 1].into_iter()), i32::MIN);
        assert_eq!(moves_sum(core::iter::empty()), 0);
    }

    #[test]
    fn usage_maps_like_the_csharp() {
        let u = usage_of(ImageUse::GREY | ImageUse::COPY_DST, Format::R8);
        assert_eq!(u, vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST);
        // a depth format attaches at the depth point, never as colour
        let u = usage_of(ImageUse::COLOR_TARGET, Format::D32F);
        assert_eq!(u, vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT);
        let u = usage_of(ImageUse::COLOR_TARGET | ImageUse::TRANSIENT, Format::Rgba8);
        assert_eq!(u, vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT);
        assert_eq!(usage_of(ImageUse::empty(), Format::Rgba8), vk::ImageUsageFlags::empty());
    }

    /// Oracle: vulkan_core.h's usage bits by hand -- TRANSFER_SRC 1, TRANSFER_DST 2, SAMPLED 4, STORAGE 8,
    /// COLOR_ATTACHMENT 0x10, DEPTH_STENCIL_ATTACHMENT 0x20, TRANSIENT_ATTACHMENT 0x40.
    #[test]
    fn each_declared_use_asks_for_its_own_usage_bits() {
        let u = |usage: ImageUse, fmt: Format| usage_of(usage, fmt).as_raw();
        assert_eq!(u(ImageUse::SAMPLED | ImageUse::COLOR_TARGET, Format::Rgba8), 0x14);
        assert_eq!(u(ImageUse::GREY, Format::Rgba8), 0x4);
        assert_eq!(u(ImageUse::STORAGE | ImageUse::COPY_SRC | ImageUse::COPY_DST, Format::Rgba8), 0xB);
        assert_eq!(u(ImageUse::STORAGE, Format::Rgba8), 0x8);
        assert_eq!(u(ImageUse::COPY_SRC, Format::Rgba8), 0x1);
        assert_eq!(u(ImageUse::COLOR_TARGET, Format::Rgba8), 0x10);
        assert_eq!(u(ImageUse::DEPTH_TARGET, Format::D32F), 0x20);
        assert_eq!(u(ImageUse::COLOR_TARGET, Format::D32F), 0x20);
        assert_eq!(u(ImageUse::ASYNC, Format::Rgba8), 0);
        assert_eq!(u(ImageUse::DEPTH_TARGET | ImageUse::TRANSIENT, Format::D32F), 0x60);
    }

    #[test]
    fn copy_only_images_take_no_view() {
        assert!(!view_capable(ImageUse::COPY_SRC | ImageUse::COPY_DST, Format::Rgba8));
        assert!(view_capable(ImageUse::SAMPLED, Format::Rgba8));
        assert!(view_capable(ImageUse::STORAGE, Format::Rgba8));
        assert!(view_capable(ImageUse::COLOR_TARGET, Format::Rgba8));
        // a depth format attaches whatever it names
        assert!(view_capable(ImageUse::COPY_SRC, Format::D16));
    }

    #[test]
    fn image_info_counts_cube_faces_and_3d_slices() {
        let ci = image_info(&desc(ImageKind::Cube, Format::Rgba8, ImageUse::SAMPLED), false).unwrap();
        assert_eq!(ci.array_layers, 12);
        assert!(ci.flags.contains(vk::ImageCreateFlags::CUBE_COMPATIBLE));
        assert!(!ci.flags.contains(vk::ImageCreateFlags::ALIAS));
        assert_eq!(ci.samples, vk::SampleCountFlags::TYPE_1);
        let ci = image_info(&desc(ImageKind::Tex3D, Format::Rgba8, ImageUse::SAMPLED), true).unwrap();
        assert_eq!((ci.array_layers, ci.extent.depth), (1, 1));
        assert_eq!(ci.image_type, vk::ImageType::TYPE_3D);
        assert!(ci.flags.contains(vk::ImageCreateFlags::ALIAS));
        let ci = image_info(&desc(ImageKind::Tex2DArray, Format::Rgba16F, ImageUse::COLOR_TARGET), false).unwrap();
        assert_eq!((ci.array_layers, ci.mip_levels, ci.extent.width), (2, 3, 64));
        assert_eq!(ci.sharing_mode, vk::SharingMode::EXCLUSIVE);
    }

    #[test]
    fn image_info_refuses_what_no_image_can_be() {
        let mut d = desc(ImageKind::Tex2D, Format::Rgba8, ImageUse::SAMPLED);
        d.w = 0;
        assert!(image_info(&d, false).is_none());
        let mut d = desc(ImageKind::Tex2D, Format::Unknown, ImageUse::SAMPLED);
        assert!(image_info(&d, false).is_none());
        d.fmt = 200;
        assert!(image_info(&d, false).is_none());
        let mut d = desc(ImageKind::Cube, Format::Rgba8, ImageUse::SAMPLED);
        d.layers = i32::MAX;
        assert!(image_info(&d, false).is_none());
    }

    #[test]
    fn view_names_depth_alone_and_swizzles_grey() {
        let v = view_info(vk::Image::null(), &desc(ImageKind::Tex2D, Format::D24S8, ImageUse::SAMPLED)).unwrap();
        assert_eq!(v.subresource_range.aspect_mask, vk::ImageAspectFlags::DEPTH);
        assert_eq!(v.subresource_range.level_count, 3);
        assert_eq!(v.view_type, vk::ImageViewType::TYPE_2D_ARRAY);
        let v = view_info(vk::Image::null(), &desc(ImageKind::Cube, Format::R8, ImageUse::GREY)).unwrap();
        assert_eq!(v.subresource_range.layer_count, 12);
        assert_eq!(v.view_type, vk::ImageViewType::CUBE_ARRAY);
        assert_eq!(v.components.g, vk::ComponentSwizzle::R);
        assert_eq!(v.components.a, vk::ComponentSwizzle::ONE);
    }

    #[test]
    fn image_bytes_clamps_a_hostile_descriptor() {
        let mut d = desc(ImageKind::Tex2D, Format::Rgba8, ImageUse::SAMPLED);
        d.mips = 1;
        d.layers = 1;
        assert_eq!(image_bytes(&d), 64 * 32 * 4);
        d.w = i32::MAX;
        d.h = -5;
        d.mips = 1000;
        assert!(image_bytes(&d) >= 0);
    }
}
