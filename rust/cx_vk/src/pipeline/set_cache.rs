//! Descriptor sets for set 0: reused by binding key over `cx_core`'s verified `SetCache` and `SetPoolBook`, pools
//! recycled behind the graphics stamp that last used them.
//!
//! One pool holds [`SETS_PER_POOL`] sets. When it runs dry, or a screen change marks it stale, the pool
//! retires under the next free stamp and a spare whose stamp the GPU has passed is reset and reused (else a
//! new pool is made). Retiring a pool forgets every set cached from it.
//!
//! A binding key's `desc_type` is the `VkDescriptorType` value; `object` the buffer or image view handle;
//! `sampler` the sampler handle (image keys); `layout` the `VkImageLayout` value (image keys); `offset` and
//! `range` the buffer range (buffer keys).

use arrayvec::ArrayVec;
use ash::vk;
use ash::vk::Handle;
use core::fmt::Write;
use cx_core::graphics::vk::set_cache::{hash_keys, BindingKey, SetPoolBook, SETS_PER_POOL};

use crate::backend::{Backend, Shared};
use crate::device::sync::{free_stamp, Lane};
use crate::error::{LineBuf, Outcome};
use crate::pipeline::layout::{set0_type, SET0_BINDINGS, UNIFORM_SLOTS};
use crate::resources::retire::{self, Dead};
use crate::Refusal;

/// Set-cache state.
pub struct Sets {
    /// The pool book (`None` until open).
    pub(crate) book: Option<SetPoolBook>,
    /// The nearest-filtering, clamping sampler binds use when they name none.
    pub(crate) nearest: vk::Sampler,
    /// Sets written since the last [`take_made`].
    pub(crate) made: u32,
}

impl Sets {
    /// Not created.
    pub const fn new() -> Self {
        Self { book: None, nearest: vk::Sampler::null(), made: 0 }
    }
}

impl Default for Sets {
    fn default() -> Self {
        Self::new()
    }
}

/// The pool sizes for `dyn_ubos` dynamic uniform buffers: every set 0 binding, `SETS_PER_POOL` times.
pub fn pool_sizes(dyn_ubos: u32) -> [vk::DescriptorPoolSize; 5] {
    pool_sizes_for(dyn_ubos, SETS_PER_POOL)
}

/// The same for `n` sets.
pub fn pool_sizes_for(dyn_ubos: u32, n: u32) -> [vk::DescriptorPoolSize; 5] {
    let dyn_ubos = dyn_ubos.min(UNIFORM_SLOTS);
    [
        vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: n * 48 },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: n * (UNIFORM_SLOTS - dyn_ubos).max(1) },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, descriptor_count: n * dyn_ubos.max(1) },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: n * 16 },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_IMAGE, descriptor_count: n * 8 },
    ]
}

/// Why a set's keys were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRefusal {
    TooMany(usize),
    /// A binding set 0 does not declare, or a key whose type is not the binding's.
    Binding { binding: u32, desc_type: u32 },
    Duplicate(u32),
}

/// Checks a set's keys against set 0 (pure), so no binding past set 0 or of the wrong type reaches
/// `vkUpdateDescriptorSets`.
pub fn check_keys(dyn_ubos: u32, keys: &[BindingKey]) -> Result<(), KeyRefusal> {
    if keys.len() > SET0_BINDINGS {
        return Err(KeyRefusal::TooMany(keys.len()));
    }
    let mut seen = [0u64; 2];
    for k in keys {
        let declared = set0_type(dyn_ubos, k.binding).map(|t| t.as_raw() as u32);
        if declared != Some(k.desc_type) {
            return Err(KeyRefusal::Binding { binding: k.binding, desc_type: k.desc_type });
        }
        // every declared binding is below 128
        let (w, bit) = ((k.binding / 64) as usize, k.binding % 64);
        if seen[w] & (1u64 << bit) != 0 {
            return Err(KeyRefusal::Duplicate(k.binding));
        }
        seen[w] |= 1u64 << bit;
    }
    Ok(())
}

fn is_image(t: vk::DescriptorType) -> bool {
    t == vk::DescriptorType::COMBINED_IMAGE_SAMPLER || t == vk::DescriptorType::STORAGE_IMAGE
}

fn make_pool(sh: &Shared, dyn_ubos: u32) -> Result<vk::DescriptorPool, vk::Result> {
    let sizes = pool_sizes(dyn_ubos);
    let ci = vk::DescriptorPoolCreateInfo::default().max_sets(SETS_PER_POOL).pool_sizes(&sizes);
    // SAFETY: `ci` points at `sizes`, live for the call; the device is live while `Shared` is.
    unsafe { sh.gpu.device.create_descriptor_pool(&ci, None) }
}

/// Creates the first pool and the nearest sampler. Runs after [`crate::pipeline::layout::open`].
pub(crate) fn open(sh: &Shared, b: &mut Backend, why: &mut LineBuf) -> Outcome<()> {
    let pool = match make_pool(sh, b.pipe.layouts.dyn_ubos) {
        Ok(p) => p,
        Err(e) => {
            let _ = write!(why, "vkCreateDescriptorPool refused set 0's pool ({e:?})");
            return Err(Refusal::Driver);
        }
    };
    let sci = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::NEAREST)
        .min_filter(vk::Filter::NEAREST)
        .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .min_lod(0.0)
        .max_lod(0.0);
    // SAFETY: `sci` is a plain struct live for the call.
    let nearest = match unsafe { sh.gpu.device.create_sampler(&sci, None) } {
        Ok(s) => s,
        Err(e) => {
            retire::free(sh, Dead::Pool(pool));
            let _ = write!(why, "vkCreateSampler refused the nearest sampler ({e:?})");
            return Err(Refusal::Driver);
        }
    };
    labels_for(sh, pool, nearest);
    b.pipe.sets = Sets { book: Some(SetPoolBook::new(pool.as_raw())), nearest, made: 0 };
    Ok(())
}

fn labels_for(sh: &Shared, pool: vk::DescriptorPool, nearest: vk::Sampler) {
    crate::device::labels::name_object(sh, pool, "set 0 pool");
    crate::device::labels::name_object(sh, nearest, "nearest sampler");
}

/// Destroys every pool and the nearest sampler. Precondition: the device is idle. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let s = &mut b.pipe.sets;
    if let Some(book) = s.book.take() {
        retire::free(sh, Dead::Pool(vk::DescriptorPool::from_raw(book.pool)));
        for sp in &book.spare {
            retire::free(sh, Dead::Pool(vk::DescriptorPool::from_raw(sp.pool)));
        }
    }
    if s.nearest != vk::Sampler::null() {
        retire::free(sh, Dead::Sampler(s.nearest));
    }
    *s = Sets::new();
}

/// The nearest sampler (null before open).
pub(crate) fn nearest(b: &Backend) -> vk::Sampler {
    b.pipe.sets.nearest
}

/// Dynamic uniform buffers at the head of set 0's uniform range.
pub(crate) fn dyn_ubos(b: &Backend) -> u32 {
    b.pipe.layouts.dyn_ubos
}

/// Drops cached sets that name buffer or image view `object` (the resource module calls this as it destroys one).
pub(crate) fn invalidate_object(b: &mut Backend, object: u64) {
    if let Some(book) = b.pipe.sets.book.as_mut() {
        book.invalidate_object(object);
    }
}

/// Drops cached sets that name `sampler`.
pub(crate) fn invalidate_sampler(b: &mut Backend, sampler: u64) {
    if let Some(book) = b.pipe.sets.book.as_mut() {
        book.invalidate_sampler(sampler);
    }
}

/// Pools retired and sets written since the last call (for the period line).
pub(crate) fn take_counts(b: &mut Backend) -> (i32, u32) {
    let s = &mut b.pipe.sets;
    let retired = s.book.as_mut().map_or(0, |k| k.take_retired());
    (retired, core::mem::take(&mut s.made))
}

/// Retires the current pool behind the next free stamp and installs a passed spare (reset) or a new pool.
pub(crate) fn retire_sets(sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let completed = i64::try_from(b.dev.sync.completed[Lane::Graphics.index()]).unwrap_or(i64::MAX);
    let at = i64::try_from(free_stamp(b)).unwrap_or(i64::MAX);
    let dyn_ubos = b.pipe.layouts.dyn_ubos;
    let Some(book) = b.pipe.sets.book.as_mut() else {
        return Err(b.faults.note(Refusal::Closing, format_args!("descriptor sets: set 0's pool is not open")));
    };
    let fresh = match book.take_spare_if_passed(completed) {
        Some(raw) => {
            let p = vk::DescriptorPool::from_raw(raw);
            // SAFETY: the pool's last use is a submit the GPU completed (its stamp <= completed); no set from it
            // is bound by any pending command buffer.
            match unsafe { sh.gpu.device.reset_descriptor_pool(p, vk::DescriptorPoolResetFlags::empty()) } {
                Ok(()) => p,
                Err(_) => {
                    retire::free(sh, Dead::Pool(p));
                    match make_pool(sh, dyn_ubos) {
                        Ok(p) => p,
                        Err(_) => return Err(b.faults.note(Refusal::Driver, format_args!("a new descriptor pool was refused"))),
                    }
                }
            }
        }
        None => match make_pool(sh, dyn_ubos) {
            Ok(p) => p,
            Err(_) => return Err(b.faults.note(Refusal::Driver, format_args!("a new descriptor pool was refused"))),
        },
    };
    book.install_fresh_pool(fresh.as_raw(), at);
    Ok(())
}

/// The set 0 for these keys: cached, or allocated from the pool and written now. The caller builds the keys
/// from its bind record.
pub(crate) fn set_for(sh: &Shared, b: &mut Backend, keys: &[BindingKey]) -> Outcome<vk::DescriptorSet> {
    let dyn_ubos = b.pipe.layouts.dyn_ubos;
    if let Err(r) = check_keys(dyn_ubos, keys) {
        return Err(match r {
            KeyRefusal::TooMany(n) => {
                b.faults.note(Refusal::BadArg, format_args!("descriptor set: {n} bindings, more than set 0's {SET0_BINDINGS}"))
            }
            KeyRefusal::Binding { binding, desc_type } => b.faults.note(
                Refusal::BadArg,
                format_args!("descriptor set: binding {binding} is not declared as descriptor type {desc_type} in set 0"),
            ),
            KeyRefusal::Duplicate(binding) => {
                b.faults.note(Refusal::BadArg, format_args!("descriptor set: binding {binding} is given twice"))
            }
        });
    }
    let hash = hash_keys(keys);
    let needs_pool = match b.pipe.sets.book.as_ref() {
        None => return Err(b.faults.note(Refusal::Closing, format_args!("descriptor sets: set 0's pool is not open"))),
        Some(book) => {
            if let Some(set) = book.cache.try_get_hashed(keys, hash) {
                return Ok(vk::DescriptorSet::from_raw(set));
            }
            book.stale || book.left == 0
        }
    };
    if needs_pool {
        retire_sets(sh, b)?;
    }
    let set = match allocate(sh, b) {
        Ok(s) => s,
        Err(left) => {
            // a pool can run out of one descriptor type before its set count: retire it and try a fresh one once
            retire_sets(sh, b)?;
            match allocate(sh, b) {
                Ok(s) => s,
                Err(_) => {
                    return Err(b.faults.note(
                        Refusal::NoRoom,
                        format_args!("the descriptor pool refused a set with {left} of {SETS_PER_POOL} left"),
                    ));
                }
            }
        }
    };
    write_set(sh, set, keys);
    let s = &mut b.pipe.sets;
    s.made = s.made.saturating_add(1);
    if let Some(book) = s.book.as_mut() {
        // a full cache only means this set is written again next time
        let _ = book.cache.add_hashed(keys, hash, set.as_raw());
    }
    Ok(set)
}

/// One set from the current pool; `Err(left)` when the pool refused.
fn allocate(sh: &Shared, b: &mut Backend) -> Result<vk::DescriptorSet, u32> {
    let set0 = b.pipe.layouts.set0;
    let Some(book) = b.pipe.sets.book.as_mut() else {
        return Err(0);
    };
    if book.left == 0 {
        return Err(0);
    }
    let layouts = [set0];
    let ai = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(vk::DescriptorPool::from_raw(book.pool))
        .set_layouts(&layouts);
    let mut out = [vk::DescriptorSet::null()];
    // SAFETY: `ai` points at `layouts`, live for the call; `out` has room for the one set asked for. The raw
    // call is used so the hot path allocates no `Vec`.
    let r = unsafe { (sh.gpu.device.fp_v1_0().allocate_descriptor_sets)(sh.gpu.device.handle(), &ai, out.as_mut_ptr()) };
    if r != vk::Result::SUCCESS {
        return Err(book.left);
    }
    book.consume_set();
    Ok(out[0])
}

/// Writes `keys` into `set` (no allocation: fixed arrays on the stack).
fn write_set(sh: &Shared, set: vk::DescriptorSet, keys: &[BindingKey]) {
    let mut images: ArrayVec<vk::DescriptorImageInfo, SET0_BINDINGS> = ArrayVec::new();
    let mut buffers: ArrayVec<vk::DescriptorBufferInfo, SET0_BINDINGS> = ArrayVec::new();
    // first pass: every info, so the writes below can borrow them
    for k in keys.iter().take(SET0_BINDINGS) {
        let t = vk::DescriptorType::from_raw(k.desc_type as i32);
        if is_image(t) {
            images.push(
                vk::DescriptorImageInfo::default()
                    .sampler(vk::Sampler::from_raw(k.sampler))
                    .image_view(vk::ImageView::from_raw(k.object))
                    .image_layout(vk::ImageLayout::from_raw(k.layout as i32)),
            );
        } else {
            buffers.push(
                vk::DescriptorBufferInfo::default()
                    .buffer(vk::Buffer::from_raw(k.object))
                    .offset(k.offset)
                    .range(if k.range == 0 { vk::WHOLE_SIZE } else { k.range }),
            );
        }
    }
    let mut writes: ArrayVec<vk::WriteDescriptorSet<'_>, SET0_BINDINGS> = ArrayVec::new();
    let (mut ii, mut bi) = (0usize, 0usize);
    for k in keys.iter().take(SET0_BINDINGS) {
        let t = vk::DescriptorType::from_raw(k.desc_type as i32);
        let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(k.binding).descriptor_type(t);
        if is_image(t) {
            writes.push(w.image_info(core::slice::from_ref(&images[ii])));
            ii += 1;
        } else {
            writes.push(w.buffer_info(core::slice::from_ref(&buffers[bi])));
            bi += 1;
        }
    }
    // SAFETY: `writes` borrow `images` and `buffers`, live for the call; `set` was just allocated and no
    // command buffer has bound it; every key was checked against set 0's layout.
    unsafe { sh.gpu.device.update_descriptor_sets(&writes, &[]) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(binding: u32, t: vk::DescriptorType) -> BindingKey {
        BindingKey { binding, desc_type: t.as_raw() as u32, layout: 0, _pad: 0, object: 1, sampler: 0, offset: 0, range: 64 }
    }

    #[test]
    fn keys_must_match_set0() {
        assert_eq!(check_keys(4, &[key(0, vk::DescriptorType::COMBINED_IMAGE_SAMPLER)]), Ok(()));
        assert_eq!(check_keys(4, &[key(48, vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)]), Ok(()));
        assert!(matches!(check_keys(4, &[key(52, vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)]), Err(KeyRefusal::Binding { binding: 52, .. })));
        assert!(matches!(check_keys(4, &[key(200, vk::DescriptorType::STORAGE_BUFFER)]), Err(KeyRefusal::Binding { .. })));
        let twice = [key(64, vk::DescriptorType::STORAGE_BUFFER), key(64, vk::DescriptorType::STORAGE_BUFFER)];
        assert_eq!(check_keys(4, &twice), Err(KeyRefusal::Duplicate(64)));
    }

    #[test]
    fn pool_sizes_cover_both_uniform_kinds() {
        let s = pool_sizes(12);
        assert_eq!(s[1].descriptor_count, SETS_PER_POOL);
        assert_eq!(s[2].descriptor_count, SETS_PER_POOL * 12);
        let s = pool_sizes(0);
        assert_eq!(s[1].descriptor_count, SETS_PER_POOL * 12);
        assert_eq!(s[2].descriptor_count, SETS_PER_POOL);
    }
}
