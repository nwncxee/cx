//! The shading dispatches' C ABI (`cx_alloy::frame::dispatch`), for the shim's `AlloyRenderer.VkDispatch`.
//!
//! **Calls:** one per dispatch, which fills its block, stages it with the pass block and resolves its set 0.
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::plan::{FrameBinds, Own, PlanEntry, SetScratch};
use cx_alloy::deferred::plan::{DispatchFrame, DispatchImages, DispatchPlan};
use cx_alloy::device::PassDevice;
use cx_alloy::fog::FogTerms;
use cx_alloy::frame::dispatch::{DISPATCHES, DispatchTerms, PassIn, SetIn, Staged, TableTerms, Terms};
use cx_alloy::frame::feat::FeatTerms;
use cx_alloy::frame::fill::LitTerms;
use cx_alloy::programs::source::on_game_thread;
use cx_alloy::reflect::{Loose, LooseField, Span};
use cx_vk::Device;
use cx_vk::types::{BufferBinding, ImageBinding};

use super::frame_fill::{EffectCall, with_effect};
use super::pass::{bytes_in, dev_in, out_ok, slice_in};
use super::pass_fog::FogBindSet;
use super::pass_gui::read_in;

/// A block's size that no uniform binding takes.
const BLOCK_MAX: usize = 1 << 20;

/// One stage as the shim loaded it (C# mirror `RustAlloyDispatchNew`): its label, its loose members, its plan, and the
/// names of both in one blob, `entry_names` one for each entry.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct DispatchNew {
    pub label: *const u8,
    pub names: *const u8,
    pub fields: *const LooseField,
    pub plan: *const PlanEntry,
    pub entry_names: *const Span,
    pub label_len: usize,
    pub names_len: usize,
    pub n_fields: usize,
    pub n_plan: usize,
    pub block_len: usize,
}

/// One dispatch (C# mirror `RustAlloyDispatchCall`). A pointer the kind does not read may be null; `block` is the pass
/// block to stage with the stage's own, null for none, and `frame` null leaves the set unresolved.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct DispatchCall {
    pub terms: *const DispatchTerms,
    pub feat: *const FeatTerms,
    pub lit: *const LitTerms,
    pub table: *const TableTerms,
    pub fog: *const FogTerms,
    pub slots: *const f32,
    pub dark: *const i32,
    pub frame: *const DispatchFrame,
    pub named: *const ImageBinding,
    pub block: *const u8,
    pub block_len: usize,
    pub stamp: i64,
    pub n_slots: u32,
    pub n_dark: u32,
    pub n_named: u32,
    pub mips: f32,
    pub since: i32,
    pub images: DispatchImages,
    pub _pad: u32,
}

/// One effect's dispatch (C# mirror `RustAlloyEffectDispatch`): its terms, the frame's resources by kind and the caller's own
/// by slot; `block` is the pass block to stage beside it, null for none, and `binds` null leaves the set unresolved.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct EffectDispatch {
    pub effect: EffectCall,
    pub binds: *const FrameBinds,
    pub sampled: *const ImageBinding,
    pub images: *const ImageBinding,
    pub storage: *const BufferBinding,
    pub uniforms: *const BufferBinding,
    pub block: *const u8,
    pub block_len: usize,
    pub stamp: i64,
    pub n_sampled: u32,
    pub n_images: u32,
    pub n_storage: u32,
    pub n_uniforms: u32,
    pub mips: f32,
    pub since: i32,
}

/// Takes a dispatch stage of `dev` (null for a check's). Its handle, or 0 when refused.
///
/// # Safety
/// `dev` null or alive for the call; `new` null or readable, its pointers null or valid for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dispatch_add(dev: *const Device, new: *const DispatchNew) -> u64 {
    if !on_game_thread() || (!dev.is_null() && unsafe { dev_in(dev) }.is_none()) {
        return 0;
    }
    unsafe { read_in(new).and_then(|n| add(dev as usize, &n)) }.unwrap_or(0)
}

/// # Safety
/// As [`cxrs_alloy_dispatch_add`]'s `new`.
unsafe fn add(key: usize, n: &DispatchNew) -> Option<u64> {
    if n.block_len > BLOCK_MAX {
        return None;
    }
    let label = core::str::from_utf8(unsafe { bytes_in(n.label, n.label_len) }?).ok()?;
    let names = core::str::from_utf8(unsafe { bytes_in(n.names, n.names_len) }?).ok()?;
    let (fields, plan) = unsafe { (slice_in(n.fields, n.n_fields)?, slice_in(n.plan, n.n_plan)?) };
    let spans = unsafe { slice_in(n.entry_names, n.n_plan) }?;
    let name = |i: usize| spans.get(i).and_then(|s| names.get(s.at as usize..(s.at as usize).checked_add(s.len as usize)?));
    let plan = DispatchPlan::of(plan, |i| name(i).unwrap_or(""))?;
    Some(DISPATCHES.lock().add(key, Loose::of_shim(label, names, fields, n.block_len)?, plan))
}

/// The shim let go of stage `h`. 1 when `key`'s device had it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dispatch_remove(key: usize, h: u64) -> u8 {
    u8::from(on_game_thread() && DISPATCHES.lock().remove(key, h))
}

/// Fills stage `h`'s block, stages it and resolves its set 0 (`DispatchState::stage`): 1 with the offsets in `*staged`
/// and the set in `*set`'s arrays, whose counts say their room on the way in and what is filled on the way out. 0 when
/// the dispatch must sit out. `dev` null for a check's.
///
/// # Safety
/// `dev` null or alive for the call. `call` null or readable, its pointers null or valid for their counts; `staged` null
/// or writable; `set` null or writable, its arrays for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dispatch_stage(
    dev: *const Device,
    h: u64,
    call: *const DispatchCall,
    set: *mut FogBindSet,
    staged: *mut Staged,
) -> u8 {
    if !on_game_thread() || !out_ok(staged) {
        return 0;
    }
    let now = if dev.is_null() { 0 } else { unsafe { dev_in(dev) }.map_or(0, |d| PassDevice::frame(d)) };
    u8::from(unsafe { read_in(call).and_then(|c| stage(dev as usize, now, h, &c, set, staged)) }.is_some())
}

/// # Safety
/// As [`cxrs_alloy_dispatch_stage`], `staged` checked.
unsafe fn stage(key: usize, now: i64, h: u64, c: &DispatchCall, set: *mut FogBindSet, staged: *mut Staged) -> Option<()> {
    let of = unsafe { read_in(c.terms) }?;
    let (feat, lit, table, fog) = unsafe { (read_in(c.feat), read_in(c.lit), read_in(c.table), read_in(c.fog)) };
    let (slots, dark) = unsafe { (slice_in(c.slots, c.n_slots as usize)?, slice_in(c.dark, c.n_dark as usize)?) };
    let t = Terms { of: &of, feat: feat.as_ref(), lit: lit.as_ref(), table: table.as_ref(), fog: fog.as_ref(), slots, dark };
    let block = unsafe { bytes_in(c.block, c.block_len) }?;
    let pass = (!block.is_empty()).then_some(PassIn { block, stamp: c.stamp, mips: c.mips, since: c.since });
    if c.frame.is_null() {
        let at = DISPATCHES.lock().stage(key, h, &t, pass.as_ref(), None)?;
        unsafe { staged.write(at) };
        return Some(());
    }
    let (frame, named) = unsafe { (slice_in(c.frame, 1)?.first()?, slice_in(c.named, c.n_named as usize)?) };
    let mut scratch = SetScratch::default();
    let s = SetIn { frame, images: &c.images, named, now };
    let at = DISPATCHES.lock().stage(key, h, &t, pass.as_ref(), Some((&s, &mut scratch)))?;
    unsafe { answer(&scratch, at, set, staged) }
}

/// Fills an effect's stage `h`, stages it and resolves its set 0 (`DispatchState::effect`), as [`cxrs_alloy_dispatch_stage`]
/// does a shading one's. `key` is the device's, 0 for a check's.
///
/// # Safety
/// As [`cxrs_alloy_dispatch_stage`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dispatch_effect(
    key: usize,
    h: u64,
    call: *const EffectDispatch,
    set: *mut FogBindSet,
    staged: *mut Staged,
) -> u8 {
    if !on_game_thread() || !out_ok(staged) {
        return 0;
    }
    u8::from(unsafe { read_in(call).and_then(|c| effect(key, h, &c, set, staged)) }.is_some())
}

/// # Safety
/// As [`cxrs_alloy_dispatch_effect`], `staged` checked.
unsafe fn effect(key: usize, h: u64, c: &EffectDispatch, set: *mut FogBindSet, staged: *mut Staged) -> Option<()> {
    let own = unsafe {
        Own {
            sampled: slice_in(c.sampled, c.n_sampled as usize)?,
            images: slice_in(c.images, c.n_images as usize)?,
            storage: slice_in(c.storage, c.n_storage as usize)?,
            uniforms: slice_in(c.uniforms, c.n_uniforms as usize)?,
            names: None,
        }
    };
    let block = unsafe { bytes_in(c.block, c.block_len) }?;
    let pass = (!block.is_empty()).then_some(PassIn { block, stamp: c.stamp, mips: c.mips, since: c.since });
    if c.binds.is_null() {
        let at = unsafe { with_effect(&c.effect, |e| DISPATCHES.lock().effect(key, h, e, pass.as_ref(), None)) }??;
        unsafe { staged.write(at) };
        return Some(());
    }
    let binds = unsafe { slice_in(c.binds, 1) }?.first()?;
    let mut scratch = SetScratch::default();
    let at = unsafe {
        with_effect(&c.effect, |e| DISPATCHES.lock().effect(key, h, e, pass.as_ref(), Some((binds, &own, &mut scratch))))
    }??;
    unsafe { answer(&scratch, at, set, staged) }
}

/// The resolved set into `*set`'s arrays and the offsets into `*staged`. `None` when the arrays have no room.
///
/// # Safety
/// As [`put_set`]; `staged` writable.
unsafe fn answer(scratch: &SetScratch, at: Staged, set: *mut FogBindSet, staged: *mut Staged) -> Option<()> {
    unsafe {
        put_set(scratch, set)?;
        staged.write(at);
    }
    Some(())
}

/// The resolved set into `*set`'s arrays, whose counts say their room on the way in and what is filled on the way out.
/// `None` when it does not fit.
///
/// # Safety
/// `set` null or writable, its arrays for their counts.
pub(super) unsafe fn put_set(scratch: &SetScratch, set: *mut FogBindSet) -> Option<()> {
    let mut room = unsafe { read_in(set) }?;
    let b = scratch.bindings();
    unsafe {
        put(b.uniforms, room.uniforms.cast_mut(), &mut room.nu)?;
        put(b.storage, room.storage.cast_mut(), &mut room.ns)?;
        put(b.sampled, room.sampled.cast_mut(), &mut room.nt)?;
        put(b.storage_images, room.storage_images.cast_mut(), &mut room.ni)?;
        set.write(room);
    }
    Some(())
}

/// `from` to `to`, which has room for `*n`; their count into `*n`. `None` when they do not fit.
///
/// # Safety
/// `to` null or writable for `*n` items.
unsafe fn put<T: Copy>(from: &[T], to: *mut T, n: &mut u32) -> Option<()> {
    if from.len() > *n as usize || (!from.is_empty() && !out_ok(to)) {
        return None;
    }
    if !from.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(from.as_ptr(), to, from.len()) };
    }
    *n = from.len() as u32;
    Some(())
}

/// What stage `h`'s entries are to a dispatch (`cx_alloy::deferred::plan::kind`), a byte each in the plan's order, for a
/// self-check. How many there are; nothing is written past `cap`.
///
/// # Safety
/// `out` null or writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dispatch_kinds(key: usize, h: u64, out: *mut u8, cap: usize) -> usize {
    if !on_game_thread() {
        return 0;
    }
    let mut d = DISPATCHES.lock();
    let Some(p) = d.plan(key, h) else { return 0 };
    let n = p.kinds().len();
    if n <= cap && !out.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(p.kinds().as_ptr(), out, n) };
    }
    n
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `DispatchTerms`, 1 `TableTerms`, 2 `DispatchFrame`,
/// 3 `DispatchImages`, 4 `DispatchCall`, 5 `DispatchNew`, 6 `Staged`, 7 `EffectDispatch`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dispatch_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<DispatchTerms>(),
        1 => size_of::<TableTerms>(),
        2 => size_of::<DispatchFrame>(),
        3 => size_of::<DispatchImages>(),
        4 => size_of::<DispatchCall>(),
        5 => size_of::<DispatchNew>(),
        6 => size_of::<Staged>(),
        7 => size_of::<EffectDispatch>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use core::ptr::null;

    use super::*;

    #[test]
    fn bad_pointers_and_unknown_stages_are_refused() {
        let mut new = DispatchNew {
            label: null(),
            names: null(),
            fields: null(),
            plan: null(),
            entry_names: null(),
            label_len: 0,
            names_len: 0,
            n_fields: 0,
            n_plan: 1,
            block_len: 16,
        };
        assert_eq!(unsafe { cxrs_alloy_dispatch_add(null(), null()) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dispatch_add(1 as *const Device, &new) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dispatch_add(null(), &new) }, 0, "an entry and no plan");
        (new.n_plan, new.block_len) = (0, BLOCK_MAX + 1);
        assert_eq!(unsafe { cxrs_alloy_dispatch_add(null(), &new) }, 0);
        let mut at = Staged { loose: 7, pass: 7 };
        assert_eq!(unsafe { cxrs_alloy_dispatch_stage(null(), 1, null(), core::ptr::null_mut(), &mut at) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dispatch_stage(null(), 1, null(), core::ptr::null_mut(), core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dispatch_effect(0, 1, null(), core::ptr::null_mut(), &mut at) }, 0);
        assert_eq!(at, Staged { loose: 7, pass: 7 }, "a refusal writes nothing");
        assert_eq!(cxrs_alloy_dispatch_remove(0, u64::MAX), 0);
        assert_eq!(unsafe { cxrs_alloy_dispatch_kinds(0, u64::MAX, core::ptr::null_mut(), 0) }, 0);
    }

    #[test]
    fn a_set_past_its_room_is_refused() {
        let from = [BufferLike(1), BufferLike(2)];
        let mut to = [BufferLike(0); 2];
        let mut n = 1;
        assert_eq!(unsafe { put(&from, to.as_mut_ptr(), &mut n) }, None);
        n = 2;
        assert_eq!(unsafe { put(&from, core::ptr::null_mut(), &mut n) }, None);
        assert_eq!((unsafe { put(&from, to.as_mut_ptr(), &mut n) }, n, to == from), (Some(()), 2, true));
        assert_eq!((unsafe { put::<BufferLike>(&[], core::ptr::null_mut(), &mut n) }, n), (Some(()), 0));
    }

    #[derive(Clone, Copy, PartialEq)]
    struct BufferLike(u32);

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8].map(|k| cxrs_alloy_dispatch_abi_size(k)), [312, 156, 1224, 40, 160, 80, 8, 120, 0]);
    }
}
