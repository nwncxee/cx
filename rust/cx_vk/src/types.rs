//! `#[repr(C)]` mirrors of every C# Rhi descriptor and command record the C ABI carries, with their exact field
//! order, size and padding asserted at compile time.
//!
//! Command records are read straight out of the C# `CommandList` arena. Its `Put<T>` writes
//! `Unsafe.SizeOf<T>()` bytes of the sequential managed layout (`bool` is one byte, `Vector4` aligns to 4) and
//! pads every put to 8 bytes, so each record below has the same offsets and size, with C#'s implicit padding
//! spelled out as `_pad` fields (all records are `bytemuck::Pod`, so any byte pattern is a valid value and a
//! record is read with `bytemuck::pod_read_unaligned`). Enum-typed fields stay raw `u8` here; the decoder
//! checks them with each enum's `from_u8`.
//!
//! Descriptors (`*Ffi`) are this crate's design, not a C# layout: C#'s descriptors hold strings, so the shim
//! builds these blittable structs and passes each label as a separate `(ptr, len)` UTF-8 pair.

use bytemuck::{Pod, Zeroable};
use core::mem::{offset_of, size_of};

macro_rules! u8_enum {
    ($(#[$m:meta])* pub enum $name:ident { $($(#[$vm:meta])* $var:ident = $val:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        #[repr(u8)]
        pub enum $name { $($(#[$vm])* $var = $val),+ }

        impl $name {
            /// The variant `v` names, or `None` for a byte no variant has (a corrupt record).
            #[inline]
            pub const fn from_u8(v: u8) -> Option<Self> {
                match v {
                    $($val => Some(Self::$var),)+
                    _ => None,
                }
            }
        }
    };
}

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Pod, Zeroable)]
        #[repr(transparent)]
        pub struct $name(pub u32);

        impl $name {
            /// The null id (value 0), which no live object has.
            pub const NULL: Self = Self(0);

            /// Is this the null id?
            #[inline]
            pub const fn is_null(self) -> bool {
                self.0 == 0
            }
        }
    };
}

id_type!(/// A buffer: a `HandleTable` id (20-bit slot, 12-bit generation), the same value C# `BufferId` holds.
    BufferId);
id_type!(/// An image (texture or target).
    ImageId);
id_type!(/// A sampler.
    SamplerId);
id_type!(/// One shader stage's module.
    ShaderId);
id_type!(/// A graphics, compute or mesh pipeline.
    PipelineId);
id_type!(/// A vertex input layout; the null id is attribute-less.
    VertexLayoutId);

/// A bindless texture reference: the descriptor index zero-extended, as C# `BindlessHandle` holds it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Pod, Zeroable)]
#[repr(transparent)]
pub struct BindlessHandle(pub u64);

/// Colour attachments a pass may have (the shim's `RenderPassDesc.MaxColors`).
pub const MAX_COLORS: usize = 8;
// The managed mirrors (`Bytes8`, `AttachmentBlendFfi8`) and the recorded render-pass command are laid out for
// exactly eight: a change here is a change on both sides.
const _: () = assert!(MAX_COLORS == 8);
/// Bytes a pass may push (the shim's `PushConstants.Bytes`).
pub const PUSH_CONSTANT_BYTES: usize = 128;
/// Opcodes there are (the shim's `VkBackend.OpCount`).
pub const OP_COUNT: usize = 37;

u8_enum! {
    /// A recorded command's opcode (the shim's `Op`). The stream holds it as an `i64` word.
    pub enum Op {
        End = 0, BeginRenderPass = 1, EndRenderPass = 2, SetPipeline = 3, SetViewport = 4, SetScissor = 5,
        SetDepthBias = 6, BindSet = 7, BindIndexBuffer = 8, Draw = 9, DrawIndexed = 10, DrawIndexedIndirect = 11,
        Dispatch = 12, CopyImage = 13, BlitImage = 14, UpdateBuffer = 15, ZeroBuffer = 16, PushConstants = 17,
        BindVertexBuffer = 18, DrawIndexedMulti = 19, SetDepthState = 20, SetRasterState = 21, SetDepthRange = 22,
        ReadImages = 23, DrawIndirect = 24, CopyImageToBuffer = 25, ClearImage = 26, GenerateMips = 27,
        BeginLabel = 28, EndLabel = 29, Upscale = 30, CopyBuffer = 31, DrawMeshTasks = 32, DepthOfField = 33,
        ClearDepthLayers = 34, FrameGenPrepare = 35, SetViewportShift = 36,
    }
}

impl Op {
    /// The opcode an `i64` stream word names: C# writes `(long)op`, so only 0..=36 are valid.
    #[inline]
    pub const fn from_word(w: i64) -> Option<Self> {
        if w < 0 || w > 255 {
            return None;
        }
        Self::from_u8(w as u8)
    }
}

const _: () = assert!(Op::SetViewportShift as usize + 1 == OP_COUNT);

u8_enum! {
    /// How a pass touches a resource (the shim's `Access`).
    pub enum Access {
        SampledRead = 0, ColorWrite = 1, DepthRead = 2, DepthWrite = 3, StorageRead = 4, StorageWrite = 5,
        IndirectRead = 6, VertexRead = 7, IndexRead = 8, UniformRead = 9, CopySrc = 10, CopyDst = 11, HostRead = 12,
    }
}

u8_enum! {
    /// A texel format (the shim's `Format`); values equal `cx_core`'s `FMT_*`.
    pub enum Format {
        Unknown = 0, R8 = 1, Rg8 = 2, Rgba8 = 3, Rgba8Srgb = 4, R16F = 5, Rg16F = 6, Rgba16F = 7, R32F = 8,
        Rg32F = 9, Rgba32F = 10, R32Ui = 11, Rg32Ui = 12, Rgba32Ui = 13, R11G11B10F = 14, R8Ui = 15, Bgra8 = 16,
        D16 = 17, D24 = 18, D24S8 = 19, D32F = 20, D32FS8 = 21, Bc1 = 22, Bc1A = 23, Bc2 = 24, Bc3 = 25, Bc4 = 26,
        Bc4S = 27, Bc5 = 28, Bc5S = 29, Bc6U = 30, Bc6S = 31, Bc7 = 32,
    }
}

const _: () = {
    use cx_core::graphics::vk::backend as core_types;
    assert!(Format::Unknown as u8 == core_types::FMT_UNKNOWN);
    assert!(Format::Bgra8 as u8 == core_types::FMT_BGRA8);
    assert!(Format::D16 as u8 == core_types::FMT_D16);
    assert!(Format::D32FS8 as u8 == core_types::FMT_D32FS8);
    assert!(Format::Bc1 as u8 == core_types::FMT_BC1);
    assert!(Format::Bc7 as u8 == core_types::FMT_BC7);
};

impl Format {
    /// A depth (or depth-stencil) format.
    pub const fn is_depth(self) -> bool {
        matches!(self, Self::D16 | Self::D24 | Self::D24S8 | Self::D32F | Self::D32FS8)
    }

    /// Carries stencil too.
    pub const fn has_stencil(self) -> bool {
        matches!(self, Self::D24S8 | Self::D32FS8)
    }

    /// Holds unnormalised integers.
    pub const fn is_integer(self) -> bool {
        matches!(self, Self::R8Ui | Self::R32Ui | Self::Rg32Ui | Self::Rgba32Ui)
    }

    /// Stored in 4x4 blocks.
    pub const fn is_compressed(self) -> bool {
        self as u8 >= Self::Bc1 as u8
    }
}

u8_enum! {
    /// An image's dimensionality (the shim's `ImageKind`).
    pub enum ImageKind { Tex2D = 0, Tex2DArray = 1, Cube = 2, CubeArray = 3, Tex3D = 4 }
}
u8_enum! {
    /// Where a buffer lives (the shim's `MemoryKind`).
    pub enum MemoryKind { Device = 0, Upload = 1, Readback = 2 }
}
u8_enum! {
    /// A texel filter (the shim's `Filter`).
    pub enum Filter { Nearest = 0, Linear = 1 }
}
u8_enum! {
    /// Mip selection (the shim's `MipMode`).
    pub enum MipMode { None = 0, Nearest = 1, Linear = 2 }
}
u8_enum! {
    /// Addressing past the edge (the shim's `Wrap`).
    pub enum Wrap { Repeat = 0, Clamp = 1 }
}
u8_enum! {
    /// A depth or shadow comparison (the shim's `CompareOp`).
    pub enum CompareOp { LessEqual = 0, Equal = 1, Greater = 2, GreaterEqual = 3, Always = 4 }
}
u8_enum! {
    /// A programmable stage (the shim's `ShaderStage`).
    pub enum ShaderStage { Vertex = 0, Geometry = 1, Fragment = 2, Compute = 3, Task = 4, Mesh = 5 }
}
u8_enum! {
    /// A vertex attribute's component type (the shim's `VertexType`).
    pub enum VertexType { Float = 0, U8 = 1, U8Norm = 2, Packed1010102Norm = 3 }
}
u8_enum! {
    /// Primitive assembly (the shim's `Topology`).
    pub enum Topology { Triangles = 0, TriangleStrip = 1 }
}
u8_enum! {
    /// Which faces are culled (the shim's `CullMode`).
    pub enum CullMode { None = 0, Back = 1, Front = 2 }
}
u8_enum! {
    /// A blend factor (the shim's `BlendFactor`).
    pub enum BlendFactor {
        Zero = 0, One = 1, SrcAlpha = 2, OneMinusSrcAlpha = 3, SrcColor = 4, OneMinusSrcColor = 5, DstColor = 6,
        OneMinusDstAlpha = 7,
    }
}
u8_enum! {
    /// A blend equation (the shim's `BlendOp`).
    pub enum BlendOp { Add = 0, Min = 1 }
}
u8_enum! {
    /// An attachment's start-of-pass action (the shim's `LoadOp`).
    pub enum LoadOp { Load = 0, Clear = 1, DontCare = 2 }
}
u8_enum! {
    /// An attachment's end-of-pass action (the shim's `StoreOp`).
    pub enum StoreOp { Store = 0, DontCare = 1 }
}
u8_enum! {
    /// An index element's width (the shim's `IndexType`).
    pub enum IndexType { U16 = 0, U32 = 1 }
}
u8_enum! {
    /// The shaderc source kind a compile asks for; one per stage.
    pub enum ShaderKind { Vertex = 0, Geometry = 1, Fragment = 2, Compute = 3, Task = 4, Mesh = 5 }
}

bitflags::bitflags! {
    /// What a buffer is bound as (the shim's `BufferUse`).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
    pub struct BufferUse: u8 {
        const VERTEX = 1;
        const INDEX = 2;
        const STORAGE = 4;
        const UNIFORM = 8;
        const INDIRECT = 16;
        const COPY_SRC = 32;
        const COPY_DST = 64;
    }
}

bitflags::bitflags! {
    /// What an image is used as (the shim's `ImageUse`).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
    pub struct ImageUse: u16 {
        const SAMPLED = 1;
        const COLOR_TARGET = 2;
        const DEPTH_TARGET = 4;
        const STORAGE = 8;
        const COPY_SRC = 16;
        const COPY_DST = 32;
        const GREY = 64;
        const ASYNC = 128;
        const NO_SPILL = 256;
        const TRANSIENT = 512;
    }
}

bitflags::bitflags! {
    /// A set of colour channels (the shim's `ColorMask`).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
    pub struct ColorMask: u8 {
        const R = 1;
        const G = 2;
        const B = 4;
        const A = 8;
    }
}

bitflags::bitflags! {
    /// How a list is submitted: [`crate::api::exec_submit`]'s `flags`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
    pub struct SubmitFlags: u32 {
        /// Recorded for the async compute queue (the shim's `CommandList.Async`).
        const ASYNC = 1;
        /// Runs beside the frame on the async lane when it has one (the shim's `SubmitAlongside`).
        const BESIDE = 2;
        /// Held for the present: recorded onto the held slot and submitted by the next present
        /// (the shim's `HoldOrAppendForPresent`).
        const HOLD_FOR_PRESENT = 4;
    }
}

// ---- Command records (`managed/Rhi/CommandList.cs`), in stream order. ----

/// A pixel rectangle (the shim's `Rect`); also `SetViewport`/`SetScissor`'s record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// One texel origin in one mip (the shim's `ImageRegion`); `z` is the layer, or a 3D image's slice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ImageRegion {
    pub mip: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// The depth attachment (the shim's `DepthAttachment`); `layer` -1 is every layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DepthAttachment {
    pub image: ImageId,
    pub mip: i32,
    pub layer: i32,
    /// [`LoadOp`]
    pub load: u8,
    /// [`StoreOp`]
    pub store: u8,
    pub _pad: [u8; 2],
    pub depth: f32,
}

/// A colour attachment (the shim's `ColorAttachment`); follows [`RenderPassCmd`] `colors` times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ColorAttachment {
    pub image: ImageId,
    pub mip: i32,
    pub layer: i32,
    /// [`LoadOp`]
    pub load: u8,
    /// [`StoreOp`]
    pub store: u8,
    pub _pad: [u8; 2],
    pub clear: [f32; 4],
}

/// `BeginRenderPass`'s header (the shim's `RenderPassCmd`); `colors` [`ColorAttachment`]s follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct RenderPassCmd {
    pub colors: i32,
    pub has_depth: u8,
    pub _pad: [u8; 3],
    pub depth: DepthAttachment,
}

/// `SetDepthBias`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DepthBiasCmd {
    pub factor: f32,
    pub units: f32,
}

/// `SetDepthRange` (the shim's `DepthRangeCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DepthRangeCmd {
    pub min: f32,
    pub max: f32,
}

/// `SetViewportShift` (the shim's `ViewportShiftCmd`): pixels right and up, GL's window axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ViewportShiftCmd {
    pub x: f32,
    pub y: f32,
}

/// `BindSet`'s header (the shim's `BindSetCmd`); then `uniforms` + `storage` [`BufferBinding`]s and `sampled` +
/// `storage_images` [`ImageBinding`]s, each array 8-padded on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BindSetCmd {
    pub set: i32,
    pub uniforms: i32,
    pub storage: i32,
    pub sampled: i32,
    pub storage_images: i32,
}

/// A buffer range on a slot (the shim's `BufferBinding`); `bytes` 0 is the whole buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BufferBinding {
    pub slot: u32,
    pub buffer: BufferId,
    pub offset: i64,
    pub bytes: i64,
}

/// An image on a slot (the shim's `ImageBinding`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ImageBinding {
    pub slot: u32,
    pub image: ImageId,
    pub sampler: SamplerId,
    pub mip: i32,
}

/// `BindIndexBuffer` (the shim's `IndexBufferCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct IndexBufferCmd {
    pub buffer: BufferId,
    /// [`IndexType`]
    pub index_type: u8,
    pub _pad: [u8; 3],
    pub offset: i64,
}

/// `Draw` (the shim's `DrawCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DrawCmd {
    pub verts: i32,
    pub insts: i32,
    pub first_vert: i32,
    pub first_inst: i32,
}

/// `DrawIndexed` (the shim's `DrawIndexedCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DrawIndexedCmd {
    pub indices: i32,
    pub insts: i32,
    pub first_index: i32,
    pub base_vertex: i32,
    pub first_inst: i32,
}

/// `DrawIndexedIndirect`/`DrawIndirect` (the shim's `IndirectCmd`); a null `count` draws `max_draws`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct IndirectCmd {
    pub commands: BufferId,
    pub _pad: [u8; 4],
    pub offset: i64,
    pub max_draws: i32,
    pub count: BufferId,
    pub count_offset: i64,
}

/// `DrawIndexedMulti`'s header (the shim's `MultiDrawCmd`); three `i32` arrays of `draws` follow (index counts,
/// first indices, base vertices), each 8-padded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MultiDrawCmd {
    pub draws: i32,
}

/// `PushConstants`' header (the shim's `PushConstantsCmd`); `bytes` bytes follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct PushConstantsCmd {
    pub offset: i32,
    pub bytes: i32,
}

/// `BindVertexBuffer` (the shim's `VertexBufferCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct VertexBufferCmd {
    pub buffer: BufferId,
    pub _pad: [u8; 4],
    pub offset: i64,
}

/// `Dispatch`'s group counts (the shim's `DispatchCmd`); `DrawMeshTasks` writes `(x, 1, 1)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DispatchCmd {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// `CopyImage` (the shim's `CopyImageCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CopyImageCmd {
    pub src: ImageId,
    pub from: ImageRegion,
    pub dst: ImageId,
    pub to: ImageRegion,
    pub w: i32,
    pub h: i32,
    pub d: i32,
}

/// `BlitImage` (the shim's `BlitImageCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BlitImageCmd {
    pub src: ImageId,
    pub from: Rect,
    pub dst: ImageId,
    pub to: Rect,
    /// [`Filter`]
    pub filter: u8,
    pub _pad: [u8; 3],
}

/// `ClearDepthLayers` (the shim's `ClearDepthCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ClearDepthCmd {
    pub image: ImageId,
    pub first: i32,
    pub layers: i32,
    pub depth: f32,
}

/// `UpdateBuffer`'s header (the shim's `UpdateBufferCmd`); `bytes` bytes follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UpdateBufferCmd {
    pub buffer: BufferId,
    pub _pad: [u8; 4],
    pub offset: i64,
    pub bytes: i32,
    pub _pad1: [u8; 4],
}

/// `ZeroBuffer` (the shim's `ZeroBufferCmd`); `bytes` 0 is to the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ZeroBufferCmd {
    pub buffer: BufferId,
    pub _pad: [u8; 4],
    pub offset: i64,
    pub bytes: i64,
}

/// `CopyImageToBuffer` (the shim's `CopyToBufferCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CopyToBufferCmd {
    pub src: ImageId,
    pub from: ImageRegion,
    pub w: i32,
    pub h: i32,
    pub dst: BufferId,
    pub offset: i64,
}

/// `CopyBuffer` (the shim's `CopyBufferCmd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CopyBufferCmd {
    pub src: BufferId,
    pub _pad: [u8; 4],
    pub src_offset: i64,
    pub dst: BufferId,
    pub _pad1: [u8; 4],
    pub dst_offset: i64,
    pub bytes: i64,
}

/// `BeginLabel`'s header (the shim's `LabelCmd`); `bytes` bytes of UTF-8 follow, the last a NUL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LabelCmd {
    pub bytes: i32,
}

/// `ReadImages`' header (the shim's `ReadImagesCmd`); `images` [`ImageId`]s follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ReadImagesCmd {
    pub images: i32,
    /// [`Access`]
    pub access: u8,
    pub _pad: [u8; 3],
}

/// `Upscale` (the shim's `UpscaleCmd`): one FSR 3.1 dispatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UpscaleCmd {
    pub color: ImageId,
    pub depth: ImageId,
    pub motion: ImageId,
    pub exposure: ImageId,
    pub reactive: ImageId,
    pub output: ImageId,
    pub jitter_x: f32,
    pub jitter_y: f32,
    pub mv_scale_x: f32,
    pub mv_scale_y: f32,
    pub render_w: i32,
    pub render_h: i32,
    pub frame_ms: f32,
    pub near: f32,
    pub far: f32,
    pub fov_y: f32,
    pub reset: u8,
    pub _pad: [u8; 3],
}

/// `DepthOfField` (the shim's `DofCmd`): one FidelityFX DoF dispatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DofCmd {
    pub color: ImageId,
    pub depth: ImageId,
    pub output: ImageId,
    pub coc_scale: f32,
    pub focus_near: f32,
    pub focus_far: f32,
    pub depth_a: f32,
    pub depth_b: f32,
    pub depth_min: f32,
    pub depth_max: f32,
    pub jitter_uv_x: f32,
    pub jitter_uv_y: f32,
}

/// `FrameGenPrepare`: the frame's half of frame generation, recorded once the screen holds everything but the UI. Only
/// Rust records it, so the shim has no mirror.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FrameGenCmd {
    pub screen: ImageId,
    pub depth: ImageId,
    pub motion: ImageId,
    pub render_w: i32,
    pub render_h: i32,
    pub frame_ms: f32,
    pub near: f32,
    pub far: f32,
    pub fov_y: f32,
    pub reset: u8,
    /// `crate::execute::frame_gen::VIEW_*`
    pub view: u8,
    pub _pad: [u8; 2],
}

/// Depth test and write (the shim's `DepthState`); `SetDepthState`'s record and part of [`PipelineDescFfi`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct DepthState {
    pub test: u8,
    pub write: u8,
    /// [`CompareOp`]
    pub compare: u8,
}

/// Rasterizer state (the shim's `RasterState`); `SetRasterState`'s record and part of [`PipelineDescFfi`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct RasterState {
    /// [`CullMode`]
    pub cull: u8,
    pub front_cw: u8,
    pub depth_bias: u8,
    pub depth_clamp: u8,
}

// ---- Pipeline descriptor (`managed/Rhi/Pipeline.cs`) ----

/// One colour attachment's blend (the shim's `AttachmentBlend`); `masked` names the channels NOT written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct AttachmentBlend {
    pub enable: u8,
    /// [`BlendFactor`]
    pub src_rgb: u8,
    pub dst_rgb: u8,
    pub src_a: u8,
    pub dst_a: u8,
    /// [`BlendOp`]
    pub op: u8,
    /// [`ColorMask`] bits not written.
    pub masked: u8,
}

/// The target shape a pipeline draws into (the shim's `AttachmentFormats`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct AttachmentFormats {
    /// [`Format`] bytes; the first `color_count` are used.
    pub colors: [u8; MAX_COLORS],
    pub color_count: i32,
    /// [`Format`]
    pub depth: u8,
    pub _pad: [u8; 3],
    pub samples: i32,
}

/// A pipeline to create: C# `PipelineDesc` without its `Label`, field for field in C#'s sequential order (the
/// shim's mirror struct drops only the string), so the shim can copy it as bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct PipelineDescFfi {
    pub vs: ShaderId,
    pub gs: ShaderId,
    pub fs: ShaderId,
    pub cs: ShaderId,
    pub ts: ShaderId,
    pub ms: ShaderId,
    pub layout: VertexLayoutId,
    /// [`Topology`]
    pub topo: u8,
    pub raster: RasterState,
    pub depth: DepthState,
    pub blend: [AttachmentBlend; MAX_COLORS],
    pub targets: AttachmentFormats,
    pub alpha_to_coverage: u8,
    pub prewarmed: u8,
    pub _pad: [u8; 2],
}

// ---- Resource descriptors (this crate's layout; labels travel separately) ----

/// A buffer to create (the shim's `BufferDesc` less its label).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BufferDescFfi {
    pub bytes: i64,
    /// [`BufferUse`] bits
    pub usage: u8,
    /// [`MemoryKind`]
    pub memory: u8,
    pub _pad: [u8; 6],
}

/// An image to create (the shim's `ImageDesc` less its label and alias name).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ImageDescFfi {
    /// [`ImageKind`]
    pub kind: u8,
    /// [`Format`]
    pub fmt: u8,
    /// [`ImageUse`] bits
    pub usage: u16,
    pub w: i32,
    pub h: i32,
    pub d: i32,
    pub mips: i32,
    pub layers: i32,
    pub samples: i32,
}

/// Byte that means "not set" in [`SamplerDescFfi`]'s optional fields (C#'s null `Compare`/`WrapT`).
pub const SAMPLER_UNSET: u8 = 0xFF;

/// A sampler to create (the shim's `SamplerDesc`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SamplerDescFfi {
    /// [`Filter`]
    pub min: u8,
    /// [`Filter`]
    pub mag: u8,
    /// [`MipMode`]
    pub mip: u8,
    /// [`Wrap`]
    pub wrap: u8,
    /// [`CompareOp`], or [`SAMPLER_UNSET`] for a non-shadow sampler.
    pub compare: u8,
    /// [`Wrap`] for T and R, or [`SAMPLER_UNSET`] to wrap them as `wrap`.
    pub wrap_t: u8,
    pub _pad: [u8; 2],
    pub aniso: f32,
    pub lod_bias: f32,
}

/// One vertex attribute (the shim's `VertexAttrib`; same sequential layout, so the shim passes the array as is).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct VertexAttribFfi {
    pub location: u32,
    pub components: i32,
    /// [`VertexType`]
    pub vtype: u8,
    pub _pad: [u8; 3],
    pub offset: i32,
}

/// The limits a pass plans against (the shim's `DeviceCaps`; same field order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeviceCaps {
    pub max_texture_size: i32,
    pub max_array_layers: i32,
    pub max_color_attachments: i32,
    pub max_samples: i32,
    pub max_fragment_texture_units: i32,
    pub max_combined_texture_units: i32,
    pub max_storage_bindings: i32,
    pub max_vertex_storage_blocks: i32,
    pub max_compute_invocations: i32,
    pub uniform_align: i32,
    pub storage_align: i32,
    pub max_aniso: f32,
    /// Sub-pixel bits both the rasteriser and a viewport's origin keep.
    pub sub_pixel_bits: i32,
}

/// What the opened device offers, read once at open (the shim's `HasDepthClamp`, `WaveOps`, `Fp16`, ...). Each
/// field is 0 or 1 except `low_latency` (`cx_core` `LOW_LATENCY_*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeviceFeatures {
    pub depth_clamp: u8,
    pub wave_ops: u8,
    pub fp16: u8,
    pub memory_budget: u8,
    pub memory_priority: u8,
    pub mesh_shaders: u8,
    pub has_async: u8,
    pub has_transfer: u8,
    pub unified_memory: u8,
    pub libraries_capable: u8,
    pub dynamic_blend_capable: u8,
    pub low_latency: u8,
    pub device_fault: u8,
    pub debug_utils: u8,
    /// `scalarBlockLayout` is enabled, so the engine block is laid out `scalar` (the shim's `VulkanToolchain.ScalarBlocks`).
    pub scalar_blocks: u8,
    /// All memory the CPU can see is on the device-local heaps (`cx_core` `vk_host_shares_device`).
    pub host_shares_device: u8,
}

/// Device open parameters (the arguments of the shim's `VkBackend.TryCreate`). Not `Pod`: it carries the pipeline-cache
/// folder as a UTF-8 `(ptr, len)` pair, live only for the `cxrs_vk_dev_create` call.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct OpenParams {
    /// Device-local heap cap in MiB (`alloy.vramcap`); 0 is none.
    pub cap_mib: i64,
    pub mesh_shaders: u8,
    pub one_queue: u8,
    pub low_latency: u8,
    pub dyn_blend: u8,
    pub gpl: u8,
    pub gpu_debug: u8,
    /// Take the CPU's memory for a heap of its own whatever the device reports: a self-check's stand-in for a card with
    /// system RAM beside it.
    pub host_apart: u8,
    /// Ask the driver never to give the window the screen to itself (`alloy.sharescreen`). Windows only.
    pub share_screen: u8,
    /// The folder the pipeline cache file lives in (the shim's `ShaderCache.Dir`), UTF-8; null with length 0 for none,
    /// and then the cache is never seeded or saved. Read only during `cxrs_vk_dev_create`; the copy the device
    /// keeps (`DeviceProps::asked`) has it null.
    pub pipeline_dir: *const u8,
    pub pipeline_dir_len: usize,
}

impl Default for OpenParams {
    fn default() -> Self {
        Self {
            cap_mib: 0,
            mesh_shaders: 0,
            one_queue: 0,
            low_latency: 0,
            dyn_blend: 0,
            gpl: 0,
            gpu_debug: 0,
            host_apart: 0,
            share_screen: 0,
            pipeline_dir: core::ptr::null(),
            pipeline_dir_len: 0,
        }
    }
}

impl OpenParams {
    /// These parameters without the folder pointer, the copy that may outlive the open call.
    pub fn without_folder(&self) -> Self {
        Self { pipeline_dir: core::ptr::null(), pipeline_dir_len: 0, ..*self }
    }

    /// The pipeline-cache folder; "" when none was given or it is not UTF-8.
    ///
    /// # Safety
    /// `pipeline_dir` is null, or valid for reads of `pipeline_dir_len` bytes for the returned borrow
    /// (`cxrs_vk_dev_create` checks this before the device opens).
    pub unsafe fn pipeline_dir(&self) -> &str {
        if self.pipeline_dir.is_null() || self.pipeline_dir_len == 0 {
            return "";
        }
        // SAFETY: the caller's contract above.
        let bytes = unsafe { core::slice::from_raw_parts(self.pipeline_dir, self.pipeline_dir_len) };
        core::str::from_utf8(bytes).unwrap_or("")
    }
}

// SAFETY: the folder pointer is read only inside `cxrs_vk_dev_create`, on the calling thread, while the caller
// keeps it alive; every copy kept past that call (`DeviceProps::asked`) is made with `without_folder`, so no
// other thread ever reads through it.
unsafe impl Send for OpenParams {}
// SAFETY: as `Send`; the struct has no interior mutability.
unsafe impl Sync for OpenParams {}

/// One list to submit: the bytes C# `CommandList.TakePending` handed out, the list's UTF-8 name, and the
/// WhenDone tokens [`crate::api::exec_submit`] takes ownership of.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SubmitList {
    pub bytes: *const u8,
    pub len: usize,
    pub name: *const u8,
    pub name_len: usize,
    pub tokens: *const u32,
    pub tokens_len: usize,
    /// [`SubmitFlags`] bits
    pub flags: u32,
    pub _pad: [u8; 4],
}

/// One WhenDone completion, drained by `cxrs_vk_exec_when_done_drain`: the shim's token and whether the GPU
/// ran the submit that carried it (0: refused, lost, or torn down first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct WhenDoneDone {
    pub token: u32,
    pub ran: u8,
    pub _pad: [u8; 3],
}

/// One stage to precompile (`VulkanToolchain.PrecompileBatch`): UTF-8 source and name, and its [`ShaderKind`].
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct StageSource {
    pub source: *const u8,
    pub source_len: usize,
    pub name: *const u8,
    pub name_len: usize,
    pub kind: u8,
    pub _pad: [u8; 7],
}

/// GPU, acquire and sleep wait in ms since the last take (the shim's `TakeWaitMs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct WaitMs {
    pub gpu: f64,
    pub acquire: f64,
    pub sleep: f64,
}

/// CPU translate time and its counts since the last take (the shim's `TakeTranslateMs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct TranslateMs {
    pub ms: f64,
    pub sets: i32,
    pub made: i32,
    pub retired: i32,
    pub draws: i32,
    pub lists: i32,
    pub barriers: i32,
}

/// CPU phase ticks of the last graphics submit (the shim's `SubmitPhaseTicks`, same order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SubmitPhaseTicks {
    pub submit_held: i64,
    pub slot: i64,
    pub swap_opt: i64,
    pub flush: i64,
    pub begin_other: i64,
    pub body: i64,
    pub trim: i64,
    pub finish: i64,
}

/// One named entry of a list taken out (pass timings, upload tops, largest allocations): the name is
/// `names[name_off..name_off + name_len]` of the names buffer handed in beside the entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct NamedEntry {
    pub name_off: u32,
    pub name_len: u32,
    /// Milliseconds (pass timings) or bytes (uploads, allocations), as the export says.
    pub value: f64,
    /// Calls (uploads); 0 elsewhere.
    pub count: i64,
}

/// Upload totals since the last take (the out values of the shim's `TakeUploads`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UploadTotals {
    pub inlined: i64,
    pub staged: i64,
    pub peak: i64,
}

/// One opcode's CPU cost (the shim's `OpCost`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct OpCostFfi {
    /// [`Op`]
    pub op: u8,
    pub _pad: [u8; 3],
    pub n: i32,
    pub ms: f64,
}

/// Hardware latency timings since the last take (the shim's `TakeLatencyTimingsMs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LatencyTake {
    pub count: i32,
    pub _pad: [u8; 4],
    pub render_ms: f64,
    pub queue_ms: f64,
}

/// Device-local memory (the shim's `DeviceLocalBytes`): VMA usage and budget, heap size, and bytes VMA holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeviceLocalFfi {
    pub usage: i64,
    pub budget: i64,
    pub size: i64,
    pub held: i64,
}

/// The window a swapchain presents to (the surface arguments of the shim's `VkBackend.Present`). Linux: `display` is
/// the Xlib `Display*` and `window` the X11 `Window` (XID). Windows: `display` is the `HINSTANCE` (the shim passes
/// `GetModuleHandleW(NULL)`) and `window` the `HWND`. Both 0 means no window (headless).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct NativeWindow {
    pub display: u64,
    pub window: u64,
}

/// The largest device-local heap (the shim's `LargestHeap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LargestHeapFfi {
    pub size: i64,
    pub blocks: i64,
    pub held: i64,
}

// ---- Layout asserts: sizes before the stream's 8-byte padding, and every offset C# puts a field at. ----

macro_rules! assert_layout {
    ($t:ty, $size:expr $(, $field:ident @ $off:expr)*) => {
        const _: () = assert!(size_of::<$t>() == $size);
        $(const _: () = assert!(offset_of!($t, $field) == $off);)*
    };
}

assert_layout!(Rect, 16, x @ 0, h @ 12);
assert_layout!(ImageRegion, 16, mip @ 0, z @ 12);
assert_layout!(DepthAttachment, 20, image @ 0, mip @ 4, layer @ 8, load @ 12, store @ 13, depth @ 16);
assert_layout!(ColorAttachment, 32, layer @ 8, load @ 12, store @ 13, clear @ 16);
assert_layout!(RenderPassCmd, 28, colors @ 0, has_depth @ 4, depth @ 8);
assert_layout!(DepthBiasCmd, 8);
assert_layout!(DepthRangeCmd, 8);
assert_layout!(ViewportShiftCmd, 8);
assert_layout!(BindSetCmd, 20, storage_images @ 16);
assert_layout!(BufferBinding, 24, slot @ 0, buffer @ 4, offset @ 8, bytes @ 16);
assert_layout!(ImageBinding, 16, sampler @ 8, mip @ 12);
assert_layout!(IndexBufferCmd, 16, index_type @ 4, offset @ 8);
assert_layout!(DrawCmd, 16);
assert_layout!(DrawIndexedCmd, 20, first_inst @ 16);
assert_layout!(IndirectCmd, 32, offset @ 8, max_draws @ 16, count @ 20, count_offset @ 24);
assert_layout!(MultiDrawCmd, 4);
assert_layout!(PushConstantsCmd, 8);
assert_layout!(VertexBufferCmd, 16, offset @ 8);
assert_layout!(DispatchCmd, 12);
assert_layout!(CopyImageCmd, 52, from @ 4, dst @ 20, to @ 24, w @ 40, h @ 44, d @ 48);
assert_layout!(BlitImageCmd, 44, from @ 4, dst @ 20, to @ 24, filter @ 40);
assert_layout!(ClearDepthCmd, 16, depth @ 12);
assert_layout!(UpdateBufferCmd, 24, offset @ 8, bytes @ 16);
assert_layout!(ZeroBufferCmd, 24, offset @ 8, bytes @ 16);
assert_layout!(CopyToBufferCmd, 40, from @ 4, w @ 20, h @ 24, dst @ 28, offset @ 32);
assert_layout!(CopyBufferCmd, 40, src_offset @ 8, dst @ 16, dst_offset @ 24, bytes @ 32);
assert_layout!(LabelCmd, 4);
assert_layout!(ReadImagesCmd, 8, access @ 4);
assert_layout!(UpscaleCmd, 68, jitter_x @ 24, render_w @ 40, frame_ms @ 48, fov_y @ 60, reset @ 64);
assert_layout!(DofCmd, 48, coc_scale @ 12, jitter_uv_y @ 44);
assert_layout!(FrameGenCmd, 40, render_w @ 12, frame_ms @ 20, reset @ 36, view @ 37);
assert_layout!(DepthState, 3);
assert_layout!(RasterState, 4);
assert_layout!(AttachmentBlend, 7);
assert_layout!(AttachmentFormats, 20, color_count @ 8, depth @ 12, samples @ 16);
assert_layout!(PipelineDescFfi, 116, layout @ 24, topo @ 28, raster @ 29, depth @ 33, blend @ 36, targets @ 92,
    alpha_to_coverage @ 112, prewarmed @ 113);
assert_layout!(BufferDescFfi, 16, usage @ 8, memory @ 9);
assert_layout!(ImageDescFfi, 28, usage @ 2, w @ 4, samples @ 24);
assert_layout!(SamplerDescFfi, 16, compare @ 4, wrap_t @ 5, aniso @ 8, lod_bias @ 12);
assert_layout!(VertexAttribFfi, 16, vtype @ 8, offset @ 12);
assert_layout!(DeviceCaps, 52, uniform_align @ 36, max_aniso @ 44, sub_pixel_bits @ 48);
assert_layout!(DeviceFeatures, 16);
assert_layout!(OpenParams, 32, mesh_shaders @ 8, pipeline_dir @ 16, pipeline_dir_len @ 24);
assert_layout!(WhenDoneDone, 8, ran @ 4);
assert_layout!(WaitMs, 24);
assert_layout!(TranslateMs, 32, sets @ 8, barriers @ 28);
assert_layout!(SubmitPhaseTicks, 64);
assert_layout!(NamedEntry, 24, value @ 8, count @ 16);
assert_layout!(UploadTotals, 24);
assert_layout!(OpCostFfi, 16, n @ 4, ms @ 8);
assert_layout!(LatencyTake, 24, render_ms @ 8);
assert_layout!(DeviceLocalFfi, 32);
assert_layout!(LargestHeapFfi, 24);
assert_layout!(NativeWindow, 16, window @ 8);

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<SubmitList>() == 56);
    assert!(offset_of!(SubmitList, flags) == 48);
    assert!(size_of::<StageSource>() == 40);
    assert!(offset_of!(StageSource, kind) == 32);
};
