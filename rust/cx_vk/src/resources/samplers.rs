//! Samplers: a desc becomes one `VkSampler`; an identical desc shares it, counted by
//! reference.

use alloc::vec::Vec;
use ash::vk;

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::device::sync::{free_stamp, Lane};
use crate::error::Outcome;
use crate::resources::retire::Dead;
use crate::types::{CompareOp, Filter, MipMode, SamplerDescFfi, SamplerId, Wrap, SAMPLER_UNSET};
use crate::Refusal;

/// One sampler.
pub struct VkSampler {
    pub(crate) sampler: vk::Sampler,
    pub(crate) desc: SamplerDescFfi,
    /// Ids handed out for this desc and not destroyed yet.
    pub(crate) refs: u32,
}

/// The same sampler: every field equal, the floats by bit pattern.
fn same(a: &SamplerDescFfi, b: &SamplerDescFfi) -> bool {
    a.min == b.min
        && a.mag == b.mag
        && a.mip == b.mip
        && a.wrap == b.wrap
        && a.compare == b.compare
        && a.wrap_t == b.wrap_t
        && a.aniso.to_bits() == b.aniso.to_bits()
        && a.lod_bias.to_bits() == b.lod_bias.to_bits()
}

/// The create info for `d` on a device whose anisotropy tops out at `max_aniso`: V and W wrap
/// as `wrap_t` when set; anisotropy only when asked above 1 and the device has it, clamped to its limit;
/// compare only for a shadow sampler; no mips sampled past level 0 when the mip mode is None.
pub(crate) fn sampler_info(d: &SamplerDescFfi, max_aniso: f32) -> vk::SamplerCreateInfo<'static> {
    let filter = |v: u8| convert::filter(Filter::from_u8(v).unwrap_or(Filter::Nearest));
    let wrap = |v: u8| convert::wrap(Wrap::from_u8(v).unwrap_or(Wrap::Repeat));
    let mip = MipMode::from_u8(d.mip).unwrap_or(MipMode::None);
    let u = wrap(d.wrap);
    let vw = if d.wrap_t == SAMPLER_UNSET { u } else { wrap(d.wrap_t) };
    let aniso = d.aniso > 1.0 && max_aniso > 1.0;
    let compare = d.compare != SAMPLER_UNSET;
    vk::SamplerCreateInfo::default()
        .mag_filter(filter(d.mag))
        .min_filter(filter(d.min))
        .mipmap_mode(if mip == MipMode::Linear { vk::SamplerMipmapMode::LINEAR } else { vk::SamplerMipmapMode::NEAREST })
        .address_mode_u(u)
        .address_mode_v(vw)
        .address_mode_w(vw)
        .mip_lod_bias(if d.lod_bias.is_finite() { d.lod_bias } else { 0.0 })
        .anisotropy_enable(aniso)
        .max_anisotropy(if aniso { d.aniso.clamp(1.0, max_aniso.max(1.0)) } else { 1.0 })
        .compare_enable(compare)
        .compare_op(if compare {
            convert::compare(CompareOp::from_u8(d.compare).unwrap_or(CompareOp::LessEqual))
        } else {
            vk::CompareOp::NEVER
        })
        .min_lod(0.0)
        .max_lod(if mip == MipMode::None { 0.25 } else { 1000.0 })
}

/// Makes (or shares) the sampler for `desc`.
pub(crate) fn create(sh: &Shared, b: &mut Backend, desc: &SamplerDescFfi) -> Outcome<SamplerId> {
    let mut found = None;
    b.res.samplers.for_each(|id, s| {
        if found.is_none() && same(&s.desc, desc) && s.refs < u32::MAX {
            found = Some(id);
        }
    });
    if let Some(id) = found {
        if let Some(s) = b.res.samplers.get_mut(id) {
            s.refs += 1;
            return Ok(SamplerId(id));
        }
    }
    let ci = sampler_info(desc, sh.gpu.caps.max_aniso);
    // SAFETY: `ci` is a complete create info with no extension chain; the device is open.
    let sampler = match unsafe { sh.gpu.device.create_sampler(&ci, None) } {
        Ok(s) => s,
        Err(r) => return Err(b.faults.note(Refusal::Driver, format_args!("vkCreateSampler returned {r:?}"))),
    };
    match b.res.samplers.try_add(VkSampler { sampler, desc: *desc, refs: 1 }) {
        Ok(id) => Ok(SamplerId(id)),
        Err(s) => {
            // SAFETY: made above; no descriptor or submit names it yet.
            unsafe { sh.gpu.device.destroy_sampler(s.sampler, None) };
            Err(b.faults.note(Refusal::NoRoom, format_args!("the samplers table is full")))
        }
    }
}

/// Drops one reference; the last frees the sampler once no submit made so far can still sample with it.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend, id: SamplerId) -> Outcome<()> {
    let _ = sh;
    let Some(s) = b.res.samplers.get_mut(id.0) else {
        return Err(Refusal::Stale);
    };
    s.refs = s.refs.saturating_sub(1);
    if s.refs > 0 {
        return Ok(());
    }
    if let Some(s) = b.res.samplers.remove(id.0) {
        // a cached set naming it would outlive it, and match a later sampler the driver gives the same handle
        crate::pipeline::set_cache::invalidate_sampler(b, vk::Handle::as_raw(s.sampler));
        let at = free_stamp(b);
        b.res.retire.push(Lane::Graphics, at, Dead::Sampler(s.sampler));
    }
    Ok(())
}

/// Destroys every sampler still in the table, whatever its reference count (close). Precondition: the GPU is
/// idle or lost, and the bindless array and every cached descriptor set that named one are gone. The ones
/// already on the retire queue left the table when they were queued, so none is freed twice.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let mut ids = Vec::new();
    b.res.samplers.ids_into(&mut ids);
    for id in ids {
        if let Some(s) = b.res.samplers.remove(id) {
            crate::resources::retire::free(sh, Dead::Sampler(s.sampler));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc() -> SamplerDescFfi {
        SamplerDescFfi {
            min: Filter::Linear as u8,
            mag: Filter::Linear as u8,
            mip: MipMode::None as u8,
            wrap: Wrap::Clamp as u8,
            compare: SAMPLER_UNSET,
            wrap_t: SAMPLER_UNSET,
            _pad: [0; 2],
            aniso: 16.0,
            lod_bias: 0.0,
        }
    }

    #[test]
    fn mipless_sampler_stays_on_level_zero() {
        let ci = sampler_info(&desc(), 8.0);
        assert_eq!(ci.max_lod, 0.25);
        assert_eq!(ci.address_mode_v, vk::SamplerAddressMode::CLAMP_TO_EDGE);
        assert_eq!(ci.max_anisotropy, 8.0, "clamped to the device's limit");
        assert_eq!(ci.compare_enable, vk::FALSE);
    }

    #[test]
    fn no_anisotropy_without_device_support() {
        let ci = sampler_info(&desc(), 1.0);
        assert_eq!(ci.anisotropy_enable, vk::FALSE);
        assert_eq!(ci.max_anisotropy, 1.0);
    }

    #[test]
    fn wrap_t_overrides_v_and_w_and_compare_turns_on() {
        let mut d = desc();
        d.wrap_t = Wrap::Repeat as u8;
        d.compare = CompareOp::LessEqual as u8;
        d.mip = MipMode::Linear as u8;
        let ci = sampler_info(&d, 1.0);
        assert_eq!(ci.address_mode_u, vk::SamplerAddressMode::CLAMP_TO_EDGE);
        assert_eq!(ci.address_mode_w, vk::SamplerAddressMode::REPEAT);
        assert_eq!(ci.compare_enable, vk::TRUE);
        assert_eq!(ci.mipmap_mode, vk::SamplerMipmapMode::LINEAR);
        assert_eq!(ci.max_lod, 1000.0);
    }

    #[test]
    fn equal_descs_share() {
        let a = desc();
        let mut b = desc();
        assert!(same(&a, &b));
        b.lod_bias = -0.0;
        assert!(!same(&a, &b), "a different bit pattern is a different sampler");
    }
}
