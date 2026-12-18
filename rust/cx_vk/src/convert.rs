//! RHI-to-Vulkan value mapping: one pure function per enum.
//!
//! Each returns the Vulkan value or, for a value the backend cannot express, the null/undefined value that
//! callers treat as a refusal (`vk::Format::UNDEFINED` for a format).

use crate::types::{
    AttachmentBlend, BlendFactor, BlendOp, ColorMask, CompareOp, CullMode, Filter, Format, ImageKind, IndexType, LoadOp,
    MipMode, ShaderStage, StoreOp, Topology, VertexType, Wrap,
};
use ash::vk;

/// The Vulkan format a texel format is stored as; `UNDEFINED` for `Unknown`.
/// `D24` is `X8_D24_UNORM_PACK32` and `R11G11B10F` is `B10G11R11_UFLOAT_PACK32`.
pub const fn format(f: Format) -> vk::Format {
    match f {
        Format::Unknown => vk::Format::UNDEFINED,
        Format::R8 => vk::Format::R8_UNORM,
        Format::Rg8 => vk::Format::R8G8_UNORM,
        Format::Rgba8 => vk::Format::R8G8B8A8_UNORM,
        Format::Rgba8Srgb => vk::Format::R8G8B8A8_SRGB,
        Format::Bgra8 => vk::Format::B8G8R8A8_UNORM,
        Format::R16F => vk::Format::R16_SFLOAT,
        Format::Rg16F => vk::Format::R16G16_SFLOAT,
        Format::Rgba16F => vk::Format::R16G16B16A16_SFLOAT,
        Format::R32F => vk::Format::R32_SFLOAT,
        Format::Rg32F => vk::Format::R32G32_SFLOAT,
        Format::Rgba32F => vk::Format::R32G32B32A32_SFLOAT,
        Format::R8Ui => vk::Format::R8_UINT,
        Format::R32Ui => vk::Format::R32_UINT,
        Format::Rg32Ui => vk::Format::R32G32_UINT,
        Format::Rgba32Ui => vk::Format::R32G32B32A32_UINT,
        Format::R11G11B10F => vk::Format::B10G11R11_UFLOAT_PACK32,
        Format::D16 => vk::Format::D16_UNORM,
        Format::D24 => vk::Format::X8_D24_UNORM_PACK32,
        Format::D24S8 => vk::Format::D24_UNORM_S8_UINT,
        Format::D32F => vk::Format::D32_SFLOAT,
        Format::D32FS8 => vk::Format::D32_SFLOAT_S8_UINT,
        Format::Bc1 => vk::Format::BC1_RGB_UNORM_BLOCK,
        Format::Bc1A => vk::Format::BC1_RGBA_UNORM_BLOCK,
        Format::Bc2 => vk::Format::BC2_UNORM_BLOCK,
        Format::Bc3 => vk::Format::BC3_UNORM_BLOCK,
        Format::Bc4 => vk::Format::BC4_UNORM_BLOCK,
        Format::Bc4S => vk::Format::BC4_SNORM_BLOCK,
        Format::Bc5 => vk::Format::BC5_UNORM_BLOCK,
        Format::Bc5S => vk::Format::BC5_SNORM_BLOCK,
        Format::Bc6U => vk::Format::BC6H_UFLOAT_BLOCK,
        Format::Bc6S => vk::Format::BC6H_SFLOAT_BLOCK,
        Format::Bc7 => vk::Format::BC7_UNORM_BLOCK,
    }
}

/// The aspect a format's views and barriers name: depth (plus stencil when it has one) or colour.
pub const fn aspect(f: Format) -> vk::ImageAspectFlags {
    if f.has_stencil() {
        vk::ImageAspectFlags::from_raw(vk::ImageAspectFlags::DEPTH.as_raw() | vk::ImageAspectFlags::STENCIL.as_raw())
    } else if f.is_depth() {
        vk::ImageAspectFlags::DEPTH
    } else {
        vk::ImageAspectFlags::COLOR
    }
}

/// The view type a shader sees an image as: a layer view (`layer >= 0`) is 2D, an
/// explicit array view is a 2D array, else by kind (a one-layer cube is a cube, more a cube array; a one-layer
/// 2D is 2D, more a 2D array).
pub const fn view_type(kind: ImageKind, layers: i32, layer: i32, array: bool) -> vk::ImageViewType {
    if layer >= 0 {
        return vk::ImageViewType::TYPE_2D;
    }
    if array {
        return vk::ImageViewType::TYPE_2D_ARRAY;
    }
    match kind {
        ImageKind::Tex3D => vk::ImageViewType::TYPE_3D,
        ImageKind::Cube if layers == 1 => vk::ImageViewType::CUBE,
        ImageKind::Cube | ImageKind::CubeArray => vk::ImageViewType::CUBE_ARRAY,
        ImageKind::Tex2D if layers == 1 => vk::ImageViewType::TYPE_2D,
        _ => vk::ImageViewType::TYPE_2D_ARRAY,
    }
}

/// The image type an image is created as.
pub const fn image_type(kind: ImageKind) -> vk::ImageType {
    match kind {
        ImageKind::Tex3D => vk::ImageType::TYPE_3D,
        _ => vk::ImageType::TYPE_2D,
    }
}

/// Array layers Vulkan allocates: a cube's `layers` count cubes, six faces each (checked: `None` on overflow).
pub const fn vk_layers(kind: ImageKind, layers: i32) -> Option<u32> {
    if layers < 1 {
        return None;
    }
    match kind {
        ImageKind::Cube | ImageKind::CubeArray => (layers as u32).checked_mul(6),
        ImageKind::Tex3D => Some(1),
        _ => Some(layers as u32),
    }
}

/// A depth or sampler comparison.
pub const fn compare(c: CompareOp) -> vk::CompareOp {
    match c {
        CompareOp::LessEqual => vk::CompareOp::LESS_OR_EQUAL,
        CompareOp::Equal => vk::CompareOp::EQUAL,
        CompareOp::Greater => vk::CompareOp::GREATER,
        CompareOp::GreaterEqual => vk::CompareOp::GREATER_OR_EQUAL,
        CompareOp::Always => vk::CompareOp::ALWAYS,
    }
}

/// A texel filter.
pub const fn filter(f: Filter) -> vk::Filter {
    match f {
        Filter::Nearest => vk::Filter::NEAREST,
        Filter::Linear => vk::Filter::LINEAR,
    }
}

/// Mip selection: `None` samples as `Nearest` with the LOD clamped to 0 by the sampler's `max_lod`.
pub const fn mip_mode(m: MipMode) -> vk::SamplerMipmapMode {
    match m {
        MipMode::Linear => vk::SamplerMipmapMode::LINEAR,
        _ => vk::SamplerMipmapMode::NEAREST,
    }
}

/// Addressing past the edge.
pub const fn wrap(w: Wrap) -> vk::SamplerAddressMode {
    match w {
        Wrap::Repeat => vk::SamplerAddressMode::REPEAT,
        Wrap::Clamp => vk::SamplerAddressMode::CLAMP_TO_EDGE,
    }
}

/// Which faces are culled.
pub const fn cull(c: CullMode) -> vk::CullModeFlags {
    match c {
        CullMode::None => vk::CullModeFlags::NONE,
        CullMode::Back => vk::CullModeFlags::BACK,
        CullMode::Front => vk::CullModeFlags::FRONT,
    }
}

/// Front-face winding from the GL-convention flag: the backend's viewport flips Y, so GL's
/// clockwise front is Vulkan's counter-clockwise.
pub const fn winding(gl_cw: bool) -> vk::FrontFace {
    if gl_cw { vk::FrontFace::COUNTER_CLOCKWISE } else { vk::FrontFace::CLOCKWISE }
}

/// Primitive assembly.
pub const fn topology(t: Topology) -> vk::PrimitiveTopology {
    match t {
        Topology::Triangles => vk::PrimitiveTopology::TRIANGLE_LIST,
        Topology::TriangleStrip => vk::PrimitiveTopology::TRIANGLE_STRIP,
    }
}

/// A blend factor.
pub const fn blend_factor(f: BlendFactor) -> vk::BlendFactor {
    match f {
        BlendFactor::Zero => vk::BlendFactor::ZERO,
        BlendFactor::One => vk::BlendFactor::ONE,
        BlendFactor::SrcAlpha => vk::BlendFactor::SRC_ALPHA,
        BlendFactor::OneMinusSrcAlpha => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        BlendFactor::SrcColor => vk::BlendFactor::SRC_COLOR,
        BlendFactor::OneMinusSrcColor => vk::BlendFactor::ONE_MINUS_SRC_COLOR,
        BlendFactor::DstColor => vk::BlendFactor::DST_COLOR,
        BlendFactor::OneMinusDstAlpha => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
    }
}

/// A blend equation.
pub const fn blend_op(o: BlendOp) -> vk::BlendOp {
    match o {
        BlendOp::Add => vk::BlendOp::ADD,
        BlendOp::Min => vk::BlendOp::MIN,
    }
}

/// The channels written, from [`AttachmentBlend::masked`] (the channels NOT written).
pub const fn write_mask(masked: u8) -> vk::ColorComponentFlags {
    vk::ColorComponentFlags::from_raw((!masked & ColorMask::all().bits()) as u32)
}

/// One attachment's blend state, or `None` when a byte names no enum value (a corrupt descriptor).
pub fn blend_attachment(b: &AttachmentBlend) -> Option<vk::PipelineColorBlendAttachmentState> {
    Some(vk::PipelineColorBlendAttachmentState {
        blend_enable: (b.enable != 0) as vk::Bool32,
        src_color_blend_factor: blend_factor(BlendFactor::from_u8(b.src_rgb)?),
        dst_color_blend_factor: blend_factor(BlendFactor::from_u8(b.dst_rgb)?),
        color_blend_op: blend_op(BlendOp::from_u8(b.op)?),
        src_alpha_blend_factor: blend_factor(BlendFactor::from_u8(b.src_a)?),
        dst_alpha_blend_factor: blend_factor(BlendFactor::from_u8(b.dst_a)?),
        alpha_blend_op: blend_op(BlendOp::from_u8(b.op)?),
        color_write_mask: write_mask(b.masked),
    })
}

/// An attachment's load action.
pub const fn load_op(l: LoadOp) -> vk::AttachmentLoadOp {
    match l {
        LoadOp::Load => vk::AttachmentLoadOp::LOAD,
        LoadOp::Clear => vk::AttachmentLoadOp::CLEAR,
        LoadOp::DontCare => vk::AttachmentLoadOp::DONT_CARE,
    }
}

/// An attachment's store action.
pub const fn store_op(s: StoreOp) -> vk::AttachmentStoreOp {
    match s {
        StoreOp::Store => vk::AttachmentStoreOp::STORE,
        StoreOp::DontCare => vk::AttachmentStoreOp::DONT_CARE,
    }
}

/// An index element width.
pub const fn index_type(t: IndexType) -> vk::IndexType {
    match t {
        IndexType::U16 => vk::IndexType::UINT16,
        IndexType::U32 => vk::IndexType::UINT32,
    }
}

/// Bytes per index.
pub const fn index_bytes(t: IndexType) -> u64 {
    match t {
        IndexType::U16 => 2,
        IndexType::U32 => 4,
    }
}

/// A programmable stage's flag.
pub const fn stage(s: ShaderStage) -> vk::ShaderStageFlags {
    match s {
        ShaderStage::Vertex => vk::ShaderStageFlags::VERTEX,
        ShaderStage::Geometry => vk::ShaderStageFlags::GEOMETRY,
        ShaderStage::Fragment => vk::ShaderStageFlags::FRAGMENT,
        ShaderStage::Compute => vk::ShaderStageFlags::COMPUTE,
        ShaderStage::Task => vk::ShaderStageFlags::TASK_EXT,
        ShaderStage::Mesh => vk::ShaderStageFlags::MESH_EXT,
    }
}

/// A vertex attribute's format; `UNDEFINED` for a pairing the backend has no format for.
pub const fn attrib_format(t: VertexType, components: i32) -> vk::Format {
    match (t, components) {
        (VertexType::Float, 1) => vk::Format::R32_SFLOAT,
        (VertexType::Float, 2) => vk::Format::R32G32_SFLOAT,
        (VertexType::Float, 3) => vk::Format::R32G32B32_SFLOAT,
        (VertexType::Float, 4) => vk::Format::R32G32B32A32_SFLOAT,
        (VertexType::U8, 4) => vk::Format::R8G8B8A8_USCALED,
        (VertexType::U8Norm, 4) => vk::Format::R8G8B8A8_UNORM,
        (VertexType::Packed1010102Norm, 4) => vk::Format::A2B10G10R10_SNORM_PACK32,
        _ => vk::Format::UNDEFINED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_but_unknown_maps() {
        for v in 1..=Format::Bc7 as u8 {
            let f = Format::from_u8(v).unwrap();
            assert_ne!(format(f), vk::Format::UNDEFINED, "{f:?}");
        }
        assert_eq!(Format::from_u8(Format::Bc7 as u8 + 1), None);
    }

    #[test]
    fn formats_are_the_vulkan_core_numbers() {
        // Literals from vulkan_core.h, so two arms traded for one another fail here.
        let want = [
            (Format::R8, 9),
            (Format::Rg16F, 83),
            (Format::R32F, 100),
            (Format::Rgba8, 37),
            (Format::Rgba8Srgb, 43),
            (Format::Bgra8, 44),
            (Format::Rgba16F, 97),
            (Format::D32F, 126),
            (Format::Bc1, 131),
            (Format::Bc1A, 133),
            (Format::Bc3, 137),
            (Format::Bc5, 141),
            (Format::Bc7, 145),
        ];
        for (f, raw) in want {
            assert_eq!(format(f).as_raw(), raw, "{f:?}");
        }
    }

    #[test]
    fn winding_flips_with_the_viewport() {
        // VK_FRONT_FACE_COUNTER_CLOCKWISE is 0, VK_FRONT_FACE_CLOCKWISE 1.
        assert_eq!(winding(false).as_raw(), 1);
        assert_eq!(winding(true).as_raw(), 0);
    }

    #[test]
    fn attribute_formats_are_the_vulkan_core_numbers() {
        assert_eq!(attrib_format(VertexType::Packed1010102Norm, 4).as_raw(), 65);
        assert_eq!(attrib_format(VertexType::U8, 4).as_raw(), 39);
        assert_eq!(attrib_format(VertexType::U8Norm, 4).as_raw(), 37);
        assert_eq!(attrib_format(VertexType::Float, 3).as_raw(), 106);
        assert_eq!(attrib_format(VertexType::U8, 3), vk::Format::UNDEFINED);
    }

    #[test]
    fn masked_channels_are_not_written() {
        assert_eq!(write_mask(0), vk::ColorComponentFlags::from_raw(0b1111));
        assert_eq!(write_mask(ColorMask::A.bits()), vk::ColorComponentFlags::from_raw(0b0111));
    }

    #[test]
    fn cube_layers_are_faces_and_overflow_refuses() {
        assert_eq!(vk_layers(ImageKind::Cube, 2), Some(12));
        assert_eq!(vk_layers(ImageKind::Cube, i32::MAX), None);
        assert_eq!(vk_layers(ImageKind::Tex2D, 0), None);
    }
}
