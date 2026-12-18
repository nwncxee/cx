//! Vertex layouts and the pipeline layouts every pipeline shares.
//!
//! Set 0 is the per-bind set [`crate::pipeline::set_cache`] fills: combined image samplers at
//! `toolchain::shaderc::SAMPLED_BASE` (48 of them), dynamic uniform buffers then plain ones from
//! `UNIFORM_BASE` (12 together), storage buffers from `STORAGE_BASE` (16) and storage images from
//! `IMAGE_BASE` (8). Set 1 is the resource module's bindless set. One push-constant range covers every stage.

use arrayvec::ArrayVec;
use ash::vk;

use crate::backend::{Backend, Shared};
use crate::convert;
use crate::error::{LineBuf, Outcome};
use crate::resources::retire::{self, Dead};
use crate::types::{VertexAttribFfi, VertexLayoutId, VertexType, PUSH_CONSTANT_BYTES};
use crate::Refusal;
use core::fmt::Write;

/// Attributes a layout may hold.
pub const MAX_ATTRIBS: usize = 16;

/// Combined image samplers in set 0 (bindings `0..48`).
pub const SAMPLED_SLOTS: u32 = 48;
/// First uniform-buffer binding of set 0.
pub const UNIFORM_FIRST: u32 = 48;
/// Uniform buffers in set 0, dynamic and plain together (bindings `48..60`).
pub const UNIFORM_SLOTS: u32 = 12;
/// First storage-buffer binding of set 0.
pub const STORAGE_FIRST: u32 = 64;
/// Storage buffers in set 0 (bindings `64..80`).
pub const STORAGE_SLOTS: u32 = 16;
/// First storage-image binding of set 0.
pub const IMAGE_FIRST: u32 = 80;
/// Storage images in set 0 (bindings `80..88`).
pub const IMAGE_SLOTS: u32 = 8;
/// Bindings set 0 declares.
pub const SET0_BINDINGS: usize = (SAMPLED_SLOTS + UNIFORM_SLOTS + STORAGE_SLOTS + IMAGE_SLOTS) as usize;

/// A vertex layout: one interleaved stream, advanced per vertex (there is no per-instance stream: no Alloy draw
/// instances by vertex attribute).
#[derive(Clone, Debug)]
pub struct VertexLayout {
    pub(crate) stride: u32,
    pub(crate) attribs: ArrayVec<vk::VertexInputAttributeDescription, MAX_ATTRIBS>,
}

/// The pipeline layouts every pipeline shares: set 0 (the per-bind set) and set 1 (bindless), plus the
/// push-constant range; and what a vertex layout is checked against, read once at open.
pub struct Layouts {
    pub(crate) set0: vk::DescriptorSetLayout,
    pub(crate) graphics: vk::PipelineLayout,
    /// The same handle as `graphics` (one layout serves both bind points); destroyed once.
    pub(crate) compute: vk::PipelineLayout,
    /// Dynamic uniform buffers at the head of the uniform range: `min(12, maxDescriptorSetUniformBuffersDynamic)`.
    pub(crate) dyn_ubos: u32,
    /// Vertex formats the device reads from a vertex buffer (queried at open: `create_vertex_layout` has no
    /// device to ask).
    pub(crate) vertex_ok: ArrayVec<vk::Format, 16>,
    pub(crate) max_stride: u32,
    pub(crate) max_offset: u32,
    pub(crate) max_locations: u32,
}

impl Layouts {
    /// Not created.
    pub const fn new() -> Self {
        Self {
            set0: vk::DescriptorSetLayout::null(),
            graphics: vk::PipelineLayout::null(),
            compute: vk::PipelineLayout::null(),
            dyn_ubos: 0,
            vertex_ok: ArrayVec::new_const(),
            max_stride: 0,
            max_offset: 0,
            max_locations: 0,
        }
    }
}

impl Default for Layouts {
    fn default() -> Self {
        Self::new()
    }
}

/// The descriptor type set 0 declares at `binding` with `dyn_ubos` dynamic uniform buffers, or `None` for a
/// binding set 0 does not declare.
pub const fn set0_type(dyn_ubos: u32, binding: u32) -> Option<vk::DescriptorType> {
    if binding < SAMPLED_SLOTS {
        Some(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
    } else if binding >= UNIFORM_FIRST && binding < UNIFORM_FIRST + UNIFORM_SLOTS {
        if binding - UNIFORM_FIRST < dyn_ubos {
            Some(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
        } else {
            Some(vk::DescriptorType::UNIFORM_BUFFER)
        }
    } else if binding >= STORAGE_FIRST && binding < STORAGE_FIRST + STORAGE_SLOTS {
        Some(vk::DescriptorType::STORAGE_BUFFER)
    } else if binding >= IMAGE_FIRST && binding < IMAGE_FIRST + IMAGE_SLOTS {
        Some(vk::DescriptorType::STORAGE_IMAGE)
    } else {
        None
    }
}

/// Set 0's bindings, every one visible to every stage.
pub fn set0_bindings(dyn_ubos: u32) -> ArrayVec<vk::DescriptorSetLayoutBinding<'static>, SET0_BINDINGS> {
    let mut out = ArrayVec::new();
    let ranges = [
        (0, SAMPLED_SLOTS),
        (UNIFORM_FIRST, UNIFORM_SLOTS),
        (STORAGE_FIRST, STORAGE_SLOTS),
        (IMAGE_FIRST, IMAGE_SLOTS),
    ];
    for (first, count) in ranges {
        for binding in first..first + count {
            if let Some(t) = set0_type(dyn_ubos, binding) {
                out.push(
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(binding)
                        .descriptor_type(t)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::ALL),
                );
            }
        }
    }
    out
}

/// What a vertex layout is checked against.
#[derive(Clone, Copy, Debug)]
pub struct VertexLimits<'a> {
    pub supported: &'a [vk::Format],
    pub max_stride: u32,
    pub max_offset: u32,
    pub max_locations: u32,
}

/// Why a vertex layout was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexRefusal {
    TooMany(usize),
    Stride(i32),
    Offset { location: u32, offset: i32 },
    Location(u32),
    Duplicate(u32),
    /// The attribute's type byte names no `VertexType`.
    Type { location: u32, vtype: u8 },
    /// A known type and count the device cannot read.
    Format { location: u32, components: i32, vtype: VertexType },
}

/// Checks and converts a vertex layout (pure). Beyond the attribute format it refuses a negative stride or offset,
/// one past the device's limits, a location past `maxVertexInputAttributes` and two attributes at one location, so
/// none reaches the driver.
pub fn vertex_layout_of(
    stride: i32,
    attribs: &[VertexAttribFfi],
    lim: &VertexLimits<'_>,
) -> Result<VertexLayout, VertexRefusal> {
    if attribs.len() > MAX_ATTRIBS {
        return Err(VertexRefusal::TooMany(attribs.len()));
    }
    let stride_ok = u32::try_from(stride).ok().filter(|&s| s <= lim.max_stride);
    let Some(stride_u) = stride_ok else {
        return Err(VertexRefusal::Stride(stride));
    };
    let mut out = ArrayVec::new();
    let mut seen: u64 = 0;
    for a in attribs {
        if a.location >= lim.max_locations || a.location >= 64 {
            return Err(VertexRefusal::Location(a.location));
        }
        if seen & (1u64 << a.location) != 0 {
            return Err(VertexRefusal::Duplicate(a.location));
        }
        seen |= 1u64 << a.location;
        let off = u32::try_from(a.offset).ok().filter(|&o| o <= lim.max_offset);
        let Some(offset) = off else {
            return Err(VertexRefusal::Offset { location: a.location, offset: a.offset });
        };
        let Some(vtype) = VertexType::from_u8(a.vtype) else {
            return Err(VertexRefusal::Type { location: a.location, vtype: a.vtype });
        };
        let format = convert::attrib_format(vtype, a.components);
        if format == vk::Format::UNDEFINED || !lim.supported.contains(&format) {
            return Err(VertexRefusal::Format { location: a.location, components: a.components, vtype });
        }
        out.push(
            vk::VertexInputAttributeDescription::default()
                .location(a.location)
                .binding(0)
                .format(format)
                .offset(offset),
        );
    }
    Ok(VertexLayout { stride: stride_u, attribs: out })
}

/// Creates a vertex layout. The C ABI passes no label, so the refusal names the layout `vertex layout`.
pub(crate) fn create_vertex_layout(
    b: &mut Backend,
    stride: i32,
    attribs: &[VertexAttribFfi],
) -> Outcome<VertexLayoutId> {
    let l = &b.pipe.layouts;
    let max_stride = l.max_stride;
    let lim = VertexLimits {
        supported: &l.vertex_ok,
        max_stride: l.max_stride,
        max_offset: l.max_offset,
        max_locations: l.max_locations,
    };
    let layout = match vertex_layout_of(stride, attribs, &lim) {
        Ok(v) => v,
        Err(r) => {
            let kind = Refusal::BadArg;
            return Err(match r {
                VertexRefusal::Format { location, components, vtype } => b.faults.note(
                    kind,
                    format_args!(
                        "vertex layout: location {location} as {components} x {vtype:?} cannot be a vertex attribute on this device"
                    ),
                ),
                VertexRefusal::TooMany(n) => {
                    b.faults.note(kind, format_args!("vertex layout: {n} attributes, more than {MAX_ATTRIBS}"))
                }
                VertexRefusal::Stride(s) => b.faults.note(
                    kind,
                    format_args!("vertex layout: stride {s} is outside 0..={max_stride} on this device"),
                ),
                VertexRefusal::Offset { location, offset } => b.faults.note(
                    kind,
                    format_args!("vertex layout: location {location} at offset {offset} is outside this device's limit"),
                ),
                VertexRefusal::Location(loc) => {
                    b.faults.note(kind, format_args!("vertex layout: location {loc} is past this device's attributes"))
                }
                VertexRefusal::Duplicate(loc) => {
                    b.faults.note(kind, format_args!("vertex layout: location {loc} is given twice"))
                }
                VertexRefusal::Type { location, vtype } => {
                    b.faults.note(kind, format_args!("vertex layout: location {location} has unknown type {vtype}"))
                }
            });
        }
    };
    match b.pipe.vertex_layouts.try_add(layout) {
        Ok(id) => Ok(VertexLayoutId(id)),
        Err(_) => Err(b.faults.note(Refusal::NoRoom, format_args!("vertex layout: the vertex layout table is full"))),
    }
}

/// Creates set 0's layout and the shared pipeline layout, and reads the vertex limits. On `Err` nothing it made is
/// left and `why` names the reason.
pub(crate) fn open(sh: &Shared, b: &mut Backend, why: &mut LineBuf) -> Outcome<()> {
    let bindless = b.res.bindless.layout;
    if bindless == vk::DescriptorSetLayout::null() {
        let _ = write!(why, "the bindless set layout is not made (the resource slice opens first)");
        return Err(Refusal::Unsupported);
    }
    let limits = &sh.gpu.props.limits;
    let dyn_ubos = UNIFORM_SLOTS.min(limits.max_descriptor_set_uniform_buffers_dynamic);
    let bindings = set0_bindings(dyn_ubos);
    let ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    // SAFETY: `ci` points at `bindings`, live for the call; the device is live while `Shared` is.
    let set0 = match unsafe { sh.gpu.device.create_descriptor_set_layout(&ci, None) } {
        Ok(l) => l,
        Err(e) => {
            let _ = write!(why, "vkCreateDescriptorSetLayout refused set 0 ({e:?})");
            return Err(Refusal::Driver);
        }
    };
    let sets = [set0, bindless];
    let push = [vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::ALL)
        .offset(0)
        .size(PUSH_CONSTANT_BYTES as u32)];
    let pci = vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push);
    // SAFETY: `pci` points at `sets` and `push`, live for the call; both set layouts are live.
    let layout = match unsafe { sh.gpu.device.create_pipeline_layout(&pci, None) } {
        Ok(l) => l,
        Err(e) => {
            retire::free(sh, Dead::SetLayout(set0));
            let _ = write!(why, "vkCreatePipelineLayout refused ({e:?})");
            return Err(Refusal::Driver);
        }
    };
    let mut ok = ArrayVec::new();
    for t in [VertexType::Float, VertexType::U8, VertexType::U8Norm, VertexType::Packed1010102Norm] {
        for n in 1..=4 {
            let f = convert::attrib_format(t, n);
            if f == vk::Format::UNDEFINED || ok.contains(&f) || ok.is_full() {
                continue;
            }
            // SAFETY: `phys` is the instance's physical device; a pure query.
            let p = unsafe { sh.gpu.instance.get_physical_device_format_properties(sh.gpu.phys, f) };
            if p.buffer_features.contains(vk::FormatFeatureFlags::VERTEX_BUFFER) {
                ok.push(f);
            }
        }
    }
    let l = &mut b.pipe.layouts;
    l.set0 = set0;
    l.graphics = layout;
    l.compute = layout;
    l.dyn_ubos = dyn_ubos;
    l.vertex_ok = ok;
    l.max_stride = limits.max_vertex_input_binding_stride;
    l.max_offset = limits.max_vertex_input_attribute_offset;
    l.max_locations = limits.max_vertex_input_attributes;
    Ok(())
}

/// Destroys the shared layouts, set 0's included. Precondition: the device is idle. Idempotent.
pub(crate) fn close(sh: &Shared, b: &mut Backend) {
    let l = &mut b.pipe.layouts;
    if l.graphics != vk::PipelineLayout::null() {
        retire::free(sh, Dead::Layout(l.graphics));
    }
    if l.set0 != vk::DescriptorSetLayout::null() {
        retire::free(sh, Dead::SetLayout(l.set0));
    }
    *l = Layouts::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrib(location: u32, components: i32, vtype: VertexType, offset: i32) -> VertexAttribFfi {
        VertexAttribFfi { location, components, vtype: vtype as u8, _pad: [0; 3], offset }
    }

    fn limits(ok: &[vk::Format]) -> VertexLimits<'_> {
        VertexLimits { supported: ok, max_stride: 2048, max_offset: 2047, max_locations: 16 }
    }

    #[test]
    fn set0_has_every_binding_once_with_its_type() {
        let b = set0_bindings(8);
        assert_eq!(b.len(), SET0_BINDINGS);
        assert_eq!(set0_type(8, 0), Some(vk::DescriptorType::COMBINED_IMAGE_SAMPLER));
        assert_eq!(set0_type(8, 55), Some(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC));
        assert_eq!(set0_type(8, 56), Some(vk::DescriptorType::UNIFORM_BUFFER));
        assert_eq!(set0_type(8, 60), None);
        assert_eq!(set0_type(8, 79), Some(vk::DescriptorType::STORAGE_BUFFER));
        assert_eq!(set0_type(8, 87), Some(vk::DescriptorType::STORAGE_IMAGE));
        assert_eq!(set0_type(8, 88), None);
        assert_eq!(set0_type(0, 48), Some(vk::DescriptorType::UNIFORM_BUFFER));
    }

    #[test]
    fn a_layout_is_checked_before_the_driver_sees_it() {
        let f = convert::attrib_format(VertexType::Float, 3);
        let ok = [f];
        let lim = limits(&ok);
        let v = vertex_layout_of(12, &[attrib(0, 3, VertexType::Float, 0)], &lim);
        assert!(matches!(v, Ok(ref l) if l.stride == 12 && l.attribs.len() == 1));
        assert_eq!(vertex_layout_of(-4, &[], &lim).err(), Some(VertexRefusal::Stride(-4)));
        let neg = vertex_layout_of(12, &[attrib(0, 3, VertexType::Float, -1)], &lim);
        assert_eq!(neg.err(), Some(VertexRefusal::Offset { location: 0, offset: -1 }));
        let twice = vertex_layout_of(12, &[attrib(1, 3, VertexType::Float, 0), attrib(1, 3, VertexType::Float, 0)], &lim);
        assert_eq!(twice.err(), Some(VertexRefusal::Duplicate(1)));
        let far = vertex_layout_of(12, &[attrib(16, 3, VertexType::Float, 0)], &lim);
        assert_eq!(far.err(), Some(VertexRefusal::Location(16)));
        let unsupported = vertex_layout_of(4, &[attrib(0, 4, VertexType::U8, 0)], &lim);
        assert!(matches!(unsupported, Err(VertexRefusal::Format { location: 0, .. })));
        let bad_type = VertexAttribFfi { location: 0, components: 3, vtype: 200, _pad: [0; 3], offset: 0 };
        assert_eq!(vertex_layout_of(12, &[bad_type], &lim).err(), Some(VertexRefusal::Type { location: 0, vtype: 200 }));
    }
}
