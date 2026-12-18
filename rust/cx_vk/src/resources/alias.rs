//! Alias groups: images naming one alias group share one allocation, one owner at a
//! time, over `cx_core`'s verified `AliasGroupState` (invariant 6).
//!
//! A group's allocations, the current one and those members still sit in (`behind`), live in
//! [`AliasGroup::allocs`]; the verified state names them by key (the `VmaAllocation` address) and hands back the
//! keys no member is bound into. Every freed allocation, image and view goes through the retire queues behind the
//! last submit that used any member: a group's memory outlives every member that ever sat in it.
//!
//! What the groups hold to:
//! - An orphaned member's image retires behind its last use, never destroyed at once: a submit can still read
//!   it (#753).
//! - Alias memory and remade members' old images retire behind the members' last use, which the group tracks
//!   ([`AliasGroup::last_use`]).
//! - Closing a group retires every allocation it holds: an attach can install new memory and then drop its fresh
//!   member, and freeing the group's state alone does not free that memory.
//! - The bindless slots sampling a remade or orphaned member are rewritten, never left naming its destroyed
//!   view.
//! - A group that finds no room refuses with the no-room protocol's wanted bytes (see [`crate::resources`]).

use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;
use cx_core::graphics::vk::alias::AliasGroupState;
use cx_core::graphics::vk::backend::{vk_is_no_room_result, OVERFLOW_REFUSE, OVERFLOW_SYSTEM_RAM};

use crate::backend::{Backend, Shared};
use crate::device::labels::{self, NAME_CAP};
use crate::device::sync::{self, Lane};
use crate::error::{LineBuf, Outcome};
use crate::execute::barriers;
use crate::resources::images::{self, Backing, VkImg};
use crate::resources::memory::{self, Placed, HIGH_PRIORITY};
use crate::resources::residency;
use crate::resources::retire::{self, Dead};
use crate::toolchain::vma::{AllocInfo, Allocation, MemoryUse, ALLOC_DEDICATED};
use crate::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse};
use crate::Refusal;

/// The group index an orphaned member's [`Backing::Alias`] names: no group, so every use of it is refused.
pub(crate) const ORPHAN: u32 = u32::MAX;

/// No allocation.
const NO_INFO: AllocInfo =
    AllocInfo { memory_type: 0, memory: vk::DeviceMemory::null(), offset: 0, size: 0, mapped: core::ptr::null_mut() };

/// One group's memory and state.
pub struct AliasGroup {
    pub(crate) name: String,
    /// The allocation members bind into now (`state.alloc`), `None` once the group closed.
    pub(crate) memory: Option<Allocation>,
    /// What VMA placed for [`AliasGroup::memory`] (zero without one).
    pub(crate) info: AllocInfo,
    /// Bytes of [`AliasGroup::memory`].
    pub(crate) bytes: u64,
    pub(crate) state: AliasGroupState,
    /// The graphics stamp after which no submit reads a member that left, was orphaned or was remade: the
    /// group's memory retires behind it and its live members' own `last_use`.
    pub(crate) last_use: u64,
    /// Open; a closed group's slot (and name) is reused by the next group opened.
    pub(crate) live: bool,
    /// Every allocation the group holds, the current one and those behind, with its bytes.
    pub(crate) allocs: Vec<(Allocation, u64)>,
    /// (member id, image) of every member, in attach order.
    pub(crate) members: Vec<(u32, ImageId)>,
    /// Which opening of a group this is, counted over the device's life: names the group to the system RAM
    /// walk, which a reopened slot must not look the same to.
    pub(crate) serial: u64,
}

impl AliasGroup {
    /// A closed group.
    fn closed() -> Self {
        Self {
            name: String::new(),
            memory: None,
            info: NO_INFO,
            bytes: 0,
            state: AliasGroupState::new(),
            last_use: 0,
            live: false,
            allocs: Vec::new(),
            members: Vec::new(),
            serial: 0,
        }
    }
}

/// Every alias group by index.
pub struct AliasBook {
    pub(crate) groups: Vec<AliasGroup>,
    /// A frame ended, so the next graphics list moves the groups that lost a member.
    pub(crate) shrink_due: bool,
    /// Allocation keys the verified state hands back to free; empty between calls.
    pub(crate) drained: Vec<u64>,
    /// Groups opened so far ([`AliasGroup::serial`]).
    pub(crate) opened: u64,
}

impl AliasBook {
    /// None.
    pub const fn new() -> Self {
        Self { groups: Vec::new(), shrink_due: false, drained: Vec::new(), opened: 0 }
    }
}

/// Why a group could not move onto new memory.
enum Fail {
    /// Device memory had no room (the wanted bytes are recorded).
    Room,
    /// VMA or the device refused for another reason.
    Driver(vk::Result),
    /// A wait the move needed was refused (device lost, a stall).
    Refused(Refusal),
}

/// The key the verified state names `a` by.
fn key(a: Allocation) -> u64 {
    a.0.as_ptr() as usize as u64
}

/// Takes the allocation keyed `k` out of `allocs`.
fn take_alloc(allocs: &mut Vec<(Allocation, u64)>, k: u64) -> Option<(Allocation, u64)> {
    let at = allocs.iter().position(|&(a, _)| key(a) == k)?;
    Some(allocs.swap_remove(at))
}

/// The slot a group named `name` takes, from each slot's (live, name): the live one of that name (`Ok`), else a
/// closed slot to reopen, the one of that name first (`Err(Some)`), else none (`Err(None)`: a new slot).
fn pick_slot<'a>(slots: impl Iterator<Item = (bool, &'a str)>, name: &str) -> Result<usize, Option<usize>> {
    let mut closed = None;
    for (i, (live, n)) in slots.enumerate() {
        if live && n == name {
            return Ok(i);
        }
        if !live && (closed.is_none() || n == name) {
            closed = Some(i);
        }
    }
    Err(closed)
}

/// The group named `name`, opened when there is none. Cold: a create.
fn open_group(b: &mut Backend, name: &str) -> Option<usize> {
    let groups = &mut b.res.alias.groups;
    let gi = match pick_slot(groups.iter().map(|g| (g.live, g.name.as_str())), name) {
        Ok(i) => return Some(i),
        Err(Some(i)) => i,
        Err(None) => {
            // a group index must stay below ORPHAN
            if groups.len() >= ORPHAN as usize {
                return None;
            }
            groups.push(AliasGroup::closed());
            groups.len() - 1
        }
    };
    let g = &mut groups[gi];
    if g.name != name {
        g.name.clear();
        g.name.push_str(name);
    }
    g.live = true;
    let book = &mut b.res.alias;
    book.opened = book.opened.wrapping_add(1);
    book.groups[gi].serial = book.opened;
    Some(gi)
}

/// The graphics stamp after which nothing reads group `gi`'s memory: the next submit's, its departed members'
/// last use, and its live members' last use.
fn group_stamp(b: &Backend, gi: usize) -> u64 {
    let mut at = sync::free_stamp(b);
    if let Some(g) = b.res.alias.groups.get(gi) {
        at = at.max(g.last_use);
        for &(_, id) in &g.members {
            if let Some(i) = b.res.images.get(id.0) {
                at = at.max(i.last_use);
            }
        }
    }
    at
}

/// Retires the allocations the verified state drained into `drained` behind the group's stamp.
fn retire_drained(b: &mut Backend, gi: usize) {
    if b.res.alias.drained.is_empty() {
        return;
    }
    let at = group_stamp(b, gi);
    let res = &mut b.res;
    let Some(g) = res.alias.groups.get_mut(gi) else {
        res.alias.drained.clear();
        return;
    };
    for k in res.alias.drained.drain(..) {
        if let Some((a, bytes)) = take_alloc(&mut g.allocs, k) {
            res.memory.gave(bytes);
            res.retire.push(Lane::Graphics, at, Dead::Memory(a));
        }
    }
    if g.state.alloc == 0 {
        g.memory = None;
        g.info = NO_INFO;
        g.bytes = 0;
    }
}

/// Closes group `gi`, which has no member: every allocation it still holds retires behind its stamp, the memory
/// of a group emptied by a failed attach included.
fn close_group(b: &mut Backend, gi: usize) {
    let at = group_stamp(b, gi);
    let res = &mut b.res;
    let Some(g) = res.alias.groups.get_mut(gi) else {
        return;
    };
    for (a, bytes) in g.allocs.drain(..) {
        res.memory.gave(bytes);
        res.retire.push(Lane::Graphics, at, Dead::Memory(a));
    }
    g.state = AliasGroupState::new();
    g.memory = None;
    g.info = NO_INFO;
    g.bytes = 0;
    g.last_use = 0;
    g.live = false;
    g.members.clear();
}

/// Creates image `desc` as a member of alias group `group`, opening the group on first use.
/// The image slice's create calls it after validating `desc`. `last_try` as buffers: `NoRoom`
/// (wanted bytes recorded) until the shim retries with it set, when the group may spill to system RAM.
pub(crate) fn create(
    sh: &Shared,
    b: &mut Backend,
    desc: &ImageDescFfi,
    label: &str,
    group: &str,
    last_try: bool,
) -> Outcome<ImageId> {
    if ImageUse::from_bits_truncate(desc.usage).contains(ImageUse::ASYNC) {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!(
                "image {label}: alias group {group} takes no async image -- the queues would order the shared memory apart"
            ),
        ));
    }
    let Some(gi) = open_group(b, group) else {
        return Err(b.faults.note(Refusal::NoRoom, format_args!("image {label}: every alias group index is in use")));
    };
    let r = attach(sh, b, desc, label, gi, last_try);
    if r.is_err() && b.res.alias.groups.get(gi).is_some_and(|g| g.live && g.members.is_empty()) {
        close_group(b, gi);
    }
    r
}

/// A fresh image for `desc` bound into group `gi`'s allocation, which moves onto a larger one when it does not
/// fit.
fn attach(sh: &Shared, b: &mut Backend, desc: &ImageDescFfi, label: &str, gi: usize, last_try: bool) -> Outcome<ImageId> {
    let made = match residency::image_info(desc, true) {
        // SAFETY: `ci` holds no pointers (exclusive sharing, no pNext) and lives across the call; the device is live.
        Some(ci) => unsafe { sh.gpu.device.create_image(&ci, None) }.ok(),
        None => None,
    };
    let Some(image) = made else {
        let (w, h) = (desc.w, desc.h);
        return Err(match (ImageKind::from_u8(desc.kind), Format::from_u8(desc.fmt)) {
            (Some(kind), Some(fmt)) => {
                b.faults.note(Refusal::Driver, format_args!("image {label}: vkCreateImage refused {kind:?} {fmt:?} {w}x{h}"))
            }
            _ => b.faults.note(
                Refusal::Driver,
                format_args!("image {label}: vkCreateImage refused kind {} format {} {w}x{h}", desc.kind, desc.fmt),
            ),
        });
    };
    // SAFETY: `image` is a live image of this device, made above.
    let req = unsafe { sh.gpu.device.get_image_memory_requirements(image) };
    let Backend { res, faults, .. } = b;
    let g = &mut res.alias.groups[gi];
    let chk = g.state.attach_check(req.size, req.alignment, req.memory_type_bits);
    if chk.no_shared_type != 0 {
        // made above, never bound, named or submitted
        retire::free(sh, Dead::Image(image, None));
        let name = g.name.as_str();
        return Err(faults.note(
            Refusal::Unsupported,
            format_args!(
                "image {label} shares no memory type with alias group {name}'s members -- give it a lane of its own, or no alias at all"
            ),
        ));
    }
    if g.state.next_member_id == u32::MAX {
        retire::free(sh, Dead::Image(image, None));
        let name = g.name.as_str();
        return Err(faults.note(Refusal::NoRoom, format_args!("image {label}: alias group {name} has no member id left")));
    }
    let member = g.state.add_member();
    let img = VkImg {
        image,
        backing: Backing::Alias { group: gi as u32, member },
        info: NO_INFO,
        desc: *desc,
        view: vk::ImageView::null(),
        layer_views: Vec::new(),
        layout: vk::ImageLayout::UNDEFINED,
        top_down: false,
        moves: 0,
        label: String::from(label),
        last_use: 0,
    };
    let id = match res.images.try_add(img) {
        Ok(id) => ImageId(id),
        Err(img) => {
            g.state.remove_member(member);
            retire::free(sh, Dead::Image(img.image, None));
            return Err(faults.note(Refusal::NoRoom, format_args!("image {label}: every image id is in use")));
        }
    };
    g.members.push((member, id));
    let bound = if chk.fits != 0 {
        bind_into(sh, b, gi, id).map_err(Fail::Driver)
    } else {
        rehome(sh, b, gi, chk.need_size, chk.bits, member, false, last_try)
    };
    let need = chk.need_size;
    if let Err(f) = bound {
        // the fresh member leaves; nothing submitted names it yet, so it is freed now
        let g = &mut b.res.alias.groups[gi];
        if let Some(p) = g.members.iter().position(|m| m.0 == member) {
            g.members.remove(p);
            g.state.remove_member(member);
        }
        if let Some(img) = b.res.images.remove(id.0) {
            for v in img.layer_views.iter().copied().chain(core::iter::once(img.view)) {
                if v != vk::ImageView::null() {
                    retire::free(sh, Dead::View(v));
                }
            }
            if img.image != vk::Image::null() {
                retire::free(sh, Dead::Image(img.image, None));
            }
        }
        let Backend { res, faults, .. } = b;
        let name = res.alias.groups[gi].name.as_str();
        return Err(match f {
            Fail::Refused(r) => r,
            // not the last try: the shim evicts and asks again, so nothing is logged or counted yet
            Fail::Room if !last_try => Refusal::NoRoom,
            Fail::Room => faults.note(
                Refusal::NoRoom,
                format_args!("image {label}: alias group {name} could not take it at {need} bytes"),
            ),
            Fail::Driver(r) => faults.note(
                Refusal::Driver,
                format_args!("image {label}: alias group {name} could not take it at {need} bytes ({r:?})"),
            ),
        });
    }
    let orphaned = b.res.images.get(id.0).is_none_or(|i| matches!(i.backing, Backing::Alias { group: ORPHAN, .. }));
    if orphaned {
        // `orphan` retired its image and logged why
        let _ = b.res.images.remove(id.0);
        let Backend { res, faults, .. } = b;
        let name = res.alias.groups[gi].name.as_str();
        return Err(faults.note(
            Refusal::Driver,
            format_args!("image {label}: alias group {name} dropped it rebinding its members (logged above)"),
        ));
    }
    labels::name_object(sh, image, label);
    Ok(id)
}

/// Binds image `id` at the start of group `gi`'s allocation and makes its view; its contents start
/// undefined.
fn bind_into(sh: &Shared, b: &mut Backend, gi: usize, id: ImageId) -> Result<(), vk::Result> {
    let res = &mut b.res;
    let g = res.alias.groups.get_mut(gi).ok_or(vk::Result::ERROR_UNKNOWN)?;
    let mem = g.memory.ok_or(vk::Result::ERROR_UNKNOWN)?;
    let img = res.images.get_mut(id.0).ok_or(vk::Result::ERROR_UNKNOWN)?;
    let Backing::Alias { member, .. } = img.backing else {
        return Err(vk::Result::ERROR_UNKNOWN);
    };
    let r = sh.gpu.vma.bind_image(mem, img.image);
    if r != vk::Result::SUCCESS {
        return Err(r);
    }
    img.view = residency::make_view(sh, img.image, &img.desc)?;
    img.info = g.info;
    g.state.bind_member(member);
    barriers::settle(b, id, vk::ImageLayout::UNDEFINED);
    Ok(())
}

/// Moves group `gi` onto a new allocation of `size` bytes for memory types `bits`, remaking and rebinding its
/// members; `fresh` is the member being attached (0: none), whose image is new and unbound.
/// Device memory first; with `device_only` unset and `last_try` set a no-room result places it in system RAM.
/// The old allocation retires once no member sits in it.
#[allow(clippy::too_many_arguments)]
fn rehome(
    sh: &Shared,
    b: &mut Backend,
    gi: usize,
    size: u64,
    bits: u32,
    fresh: u32,
    device_only: bool,
    last_try: bool,
) -> Result<(), Fail> {
    // a remade member must have no transfer-queue copy left in flight (#753)
    let n = b.res.alias.groups[gi].members.len();
    for k in 0..n {
        let (member, id) = b.res.alias.groups[gi].members[k];
        if member != fresh {
            residency::quiet_transfer(sh, b, id).map_err(Fail::Refused)?;
        }
    }
    let mut align = 1u64;
    {
        let res = &b.res;
        for &(_, id) in &res.alias.groups[gi].members {
            let Some(img) = res.images.get(id.0) else {
                continue;
            };
            if img.image != vk::Image::null() {
                // SAFETY: `img.image` is a live image of this device (a member's image is replaced, never left
                // destroyed).
                let mr = unsafe { sh.gpu.device.get_image_memory_requirements(img.image) };
                align = align.max(mr.alignment);
            }
        }
    }
    let req = vk::MemoryRequirements { size, alignment: align, memory_type_bits: bits };
    let mem = MemoryUse { flags: ALLOC_DEDICATED, priority: HIGH_PRIORITY, ..MemoryUse::default() };
    let policy = if device_only { OVERFLOW_REFUSE } else { OVERFLOW_SYSTEM_RAM };
    let bytes = i64::try_from(size).unwrap_or(i64::MAX);
    let placed = memory::place(sh, b, &mem, bytes, policy, last_try, |m| {
        sh.gpu.vma.allocate(&req, m).map(|(a, info)| ((), a, info))
    });
    let (alloc, info, spilled) = match placed {
        Placed::Done { alloc, info, spilled, .. } => (alloc, info, spilled),
        Placed::NoRoom(_) => return Err(Fail::Room),
        Placed::Refused(r) if vk_is_no_room_result(r.as_raw()) => return Err(Fail::Room),
        Placed::Refused(r) => return Err(Fail::Driver(r)),
    };
    if spilled {
        b.res.residency.groups_spilled = true;
    }
    b.res.memory.took(info.size);
    let g = &mut b.res.alias.groups[gi];
    let mut l = LineBuf::new();
    let _ = core::fmt::Write::write_fmt(&mut l, format_args!("alias {}", g.name));
    let mut name = [0u8; NAME_CAP];
    sh.gpu.vma.set_name(alloc, labels::cstr_in(&mut name, l.as_str()));
    g.state.rehome_install(key(alloc), size, align, bits);
    g.allocs.push((alloc, info.size));
    g.memory = Some(alloc);
    g.info = info;
    g.bytes = info.size;
    let mut k = g.members.len();
    while k > 0 {
        k -= 1;
        let g = &b.res.alias.groups[gi];
        let Some(&(member, id)) = g.members.get(k) else {
            continue;
        };
        if g.state.rehome_should_skip(member, fresh) {
            continue;
        }
        if member != fresh && remake(sh, b, gi, id).is_err() {
            orphan(sh, b, gi, k, "could not be remade");
            continue;
        }
        if bind_into(sh, b, gi, id).is_err() {
            orphan(sh, b, gi, k, "could not be bound");
            continue;
        }
        if member != fresh {
            images::rebind_slots(sh, b, id);
        }
    }
    let res = &mut b.res;
    res.alias.groups[gi].state.rehome_finish(&mut res.alias.drained);
    retire_drained(b, gi);
    Ok(())
}

/// Retires member `id`'s image and views behind their last use and gives it a new, unbound image of the same
/// description. On `Err` the member has no image.
fn remake(sh: &Shared, b: &mut Backend, gi: usize, id: ImageId) -> Result<(), vk::Result> {
    retire_image(b, gi, id);
    let desc = b.res.images.get(id.0).ok_or(vk::Result::ERROR_UNKNOWN)?.desc;
    let ci = residency::image_info(&desc, true).ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
    // SAFETY: `ci` holds no pointers (exclusive sharing, no pNext) and lives across the call; the device is live.
    let image = unsafe { sh.gpu.device.create_image(&ci, None) }?;
    match b.res.images.get_mut(id.0) {
        Some(img) => img.image = image,
        // unreachable: the id was live above; the image was never bound or submitted
        None => retire::free(sh, Dead::Image(image, None)),
    }
    Ok(())
}

/// Takes member `id`'s image and views out and retires them behind its last use, which the group's memory now
/// outlives too (the member's uses of it are over).
fn retire_image(b: &mut Backend, gi: usize, id: ImageId) {
    let free_at = sync::free_stamp(b);
    let last = b.res.images.get(id.0).map_or(0, |i| i.last_use);
    let at = free_at.max(last);
    if let Some(g) = b.res.alias.groups.get_mut(gi) {
        g.last_use = g.last_use.max(last);
    }
    residency::retire_views(b, id, at);
    let res = &mut b.res;
    let Some(img) = res.images.get_mut(id.0) else {
        return;
    };
    let old = core::mem::replace(&mut img.image, vk::Image::null());
    img.info = NO_INFO;
    if old != vk::Image::null() {
        res.retire.push(Lane::Graphics, at, Dead::Image(old, None));
    }
}

/// The member at `k` leaves group `gi` with no image and no view, loudly: its image id stays live,
/// naming no group, and every use of it is refused.
fn orphan(sh: &Shared, b: &mut Backend, gi: usize, k: usize, why: &str) {
    let Some(g) = b.res.alias.groups.get_mut(gi) else {
        return;
    };
    if k >= g.members.len() {
        return;
    }
    let (member, id) = g.members.remove(k);
    g.state.remove_member(member);
    retire_image(b, gi, id);
    if let Some(img) = b.res.images.get_mut(id.0) {
        img.backing = Backing::Alias { group: ORPHAN, member: 0 };
        img.layout = vk::ImageLayout::UNDEFINED;
    }
    images::rebind_slots(sh, b, id);
    let Backend { res, faults, .. } = b;
    let name = res.alias.groups[gi].name.as_str();
    let label = res.images.get(id.0).map_or("", |i| i.label.as_str());
    let _ = faults.note(
        Refusal::Driver,
        format_args!("alias group {name}: {label} {why} -- it is out of the group, and every use of it is refused"),
    );
}

/// A member left its group: the image slice's destroy calls it after it took image `member` out of the table and
/// retired its image (`Dead::Image(image, None)`) and views behind `last_use`, the image's own. The group's memory
/// goes with its last member, behind that use. A member of no group (orphaned) does nothing.
pub(crate) fn leave(b: &mut Backend, group: u32, member: u32, last_use: u64) {
    if member == 0 || group == ORPHAN {
        return;
    }
    let gi = group as usize;
    let res = &mut b.res;
    let Some(g) = res.alias.groups.get_mut(gi) else {
        return;
    };
    if !g.live {
        return;
    }
    g.last_use = g.last_use.max(last_use);
    if let Some(p) = g.members.iter().position(|m| m.0 == member) {
        g.members.remove(p);
    }
    let empty = g.state.leave_member(member, &mut res.alias.drained);
    retire_drained(b, gi);
    if empty {
        close_group(b, gi);
    }
}

/// Ends the alias frame: every group forgets this frame's claims and the next graphics list moves the groups
/// that lost a member; the staging blocks the finished frames used go back too
/// ([`crate::resources::copy::settle`]). Allocates nothing.
pub(crate) fn end_frame(sh: &Shared, b: &mut Backend) {
    let a = &mut b.res.alias;
    a.shrink_due = true;
    for g in &mut a.groups {
        if g.live {
            g.state.end_frame();
        }
    }
    crate::resources::copy::settle(sh, b);
}

/// Groups that lost a member, left members behind, or were marked to move back from system RAM move onto an
/// allocation the rest need. The recorder calls it once a frame has ended, as it begins a
/// graphics list, before anything is recorded. A move back that finds no room waits for the next mark,
/// unlogged. Allocates nothing unless a group moves.
pub(crate) fn shrink_groups(sh: &Shared, b: &mut Backend) {
    if !b.res.alias.shrink_due {
        return;
    }
    b.res.alias.shrink_due = false;
    // a shrink is no create: what the no-room protocol wants stays as it was
    let wanted = b.res.residency.wanted;
    for gi in 0..b.res.alias.groups.len() {
        let res = &mut b.res;
        let g = &mut res.alias.groups[gi];
        if !g.live {
            continue;
        }
        let back = g.state.move_back;
        g.state.move_back = false;
        if !g.state.shrink && g.state.behind.is_empty() && !back {
            continue;
        }
        g.state.shrink = false;
        let mut need = 0u64;
        for &(_, id) in &g.members {
            let Some(img) = res.images.get(id.0) else {
                continue;
            };
            if img.image != vk::Image::null() {
                // SAFETY: `img.image` is a live image of this device.
                need = need.max(unsafe { sh.gpu.device.get_image_memory_requirements(img.image) }.size);
            }
        }
        let (size, bits, behind) = (g.state.size, g.state.type_bits, !g.state.behind.is_empty());
        if need == 0 || !(need < size || behind || back) {
            continue;
        }
        if rehome(sh, b, gi, need, bits, 0, back, true).is_err() && !back {
            let Backend { res, faults, .. } = b;
            let name = res.alias.groups[gi].name.as_str();
            let _ = faults.note(Refusal::Driver, format_args!("alias group {name}: moving onto {need} bytes was refused"));
        }
    }
    b.res.residency.wanted = wanted;
}

/// The allocation member `member` of group `group` is bound into; `None` for an orphan, a closed
/// group, or a member not bound yet.
pub(crate) fn member_home(b: &Backend, group: u32, member: u32) -> Option<Allocation> {
    let g = b.res.alias.groups.get(group as usize).filter(|g| g.live)?;
    let home = g.state.members.iter().find(|m| m.id == member)?.home_alloc;
    if home == 0 {
        return None;
    }
    g.allocs.iter().find(|&&(a, _)| key(a) == home).map(|&(a, _)| a)
}

/// Frees every group's memory now and forgets the groups. Part of the slice's close, after every image is
/// destroyed; precondition: the GPU is idle. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let res = &mut b.res;
    for g in &mut res.alias.groups {
        for (a, bytes) in g.allocs.drain(..) {
            res.memory.gave(bytes);
            // the GPU is idle (precondition), so nothing reads the memory
            retire::free(sh, Dead::Memory(a));
        }
    }
    res.alias.groups.clear();
    res.alias.drained.clear();
    res.alias.shrink_due = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::NonNull;

    fn fake(addr: usize) -> Allocation {
        // never dereferenced: only its address is compared
        Allocation(NonNull::new(core::ptr::without_provenance_mut(addr)).unwrap())
    }

    #[test]
    fn take_alloc_finds_by_key() {
        let mut v = alloc::vec![(fake(0x1000), 10), (fake(0x2000), 20), (fake(0x3000), 30)];
        assert_eq!(take_alloc(&mut v, 0x2000).map(|x| x.1), Some(20));
        assert_eq!(v.len(), 2);
        assert!(take_alloc(&mut v, 0x2000).is_none());
        assert_eq!(take_alloc(&mut v, key(fake(0x3000))).map(|x| x.1), Some(30));
        assert_eq!(take_alloc(&mut v, 0x1000).map(|x| x.1), Some(10));
        assert!(v.is_empty());
    }

    #[test]
    fn pick_slot_prefers_live_then_same_name_then_any_closed() {
        let slots = [(false, "shadow"), (true, "post"), (false, "post")];
        assert_eq!(pick_slot(slots.iter().copied(), "post"), Ok(1));
        assert_eq!(pick_slot(slots.iter().copied(), "shadow"), Err(Some(0)));
        assert_eq!(pick_slot(slots.iter().copied(), "bloom"), Err(Some(0)));
        let open = [(true, "a"), (true, "b")];
        assert_eq!(pick_slot(open.iter().copied(), "c"), Err(None));
        let reopen = [(false, "x"), (false, "y")];
        assert_eq!(pick_slot(reopen.iter().copied(), "y"), Err(Some(1)));
    }

    #[test]
    fn drained_keys_map_back_to_their_allocations() {
        // the verified state names allocations by key; every key it drains is one the group holds
        let (a, b) = (fake(0x10), fake(0x20));
        let mut s = AliasGroupState::new();
        let m = s.add_member();
        s.rehome_install(key(a), 64, 1, 1);
        s.bind_member(m);
        s.rehome_install(key(b), 32, 1, 1);
        let mut drained = Vec::new();
        s.release_behind(&mut drained);
        // the member still sits in `a`
        assert!(drained.is_empty());
        s.bind_member(m);
        s.rehome_finish(&mut drained);
        assert_eq!(drained, [key(a)]);
        let mut allocs = alloc::vec![(a, 64), (b, 32)];
        assert_eq!(take_alloc(&mut allocs, drained[0]).map(|x| x.1), Some(64));
        drained.clear();
        assert!(s.leave_member(m, &mut drained));
        assert_eq!(drained, [key(b)]);
    }
}
