//! The per-command-buffer state cache (bound pipeline, viewport, scissor, depth/raster state, sets) and the
//! recording's pass state (pending attachments, flip): a command whose state is already bound records nothing.
//! Reset at every command buffer begin.

use ash::vk;

use crate::pipeline::layout::UNIFORM_SLOTS;
use crate::types::{AttachmentBlend, ColorAttachment, DepthAttachment, DepthState, PipelineId, RasterState, Rect, MAX_COLORS};

/// Dynamic uniform offsets one set binding carries at most: the whole uniform range (the device may allow
/// fewer; `Layouts::dyn_ubos` is the live count).
pub const MAX_DYNAMIC_UBOS: usize = UNIFORM_SLOTS as usize;

/// A descriptor set binding as last recorded: the set, the layout it was bound with, and its dynamic offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundSet {
    pub set: vk::DescriptorSet,
    pub layout: vk::PipelineLayout,
    pub dyn_count: u32,
    pub dyn_offsets: [u32; MAX_DYNAMIC_UBOS],
}

/// The viewport as recorded: the rectangle, its sub-pixel shift, the flip height it was recorded under, and the
/// depth range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportKey {
    pub rect: Rect,
    pub shift: (f32, f32),
    pub flip: i32,
    pub min: f32,
    pub max: f32,
}

/// What the command buffer has bound, and the pass being recorded.
#[derive(Clone, Copy, Debug)]
pub struct StateCache {
    /// The graphics pipeline bound.
    pub(crate) pipeline: PipelineId,
    pub(crate) vk_pipeline: vk::Pipeline,
    /// The layout push constants and set 0 bind against (one layout serves both bind points).
    pub(crate) layout: vk::PipelineLayout,
    /// The compute pipeline bound; separate, since the two bind points are.
    pub(crate) compute: PipelineId,
    pub(crate) vk_compute: vk::Pipeline,
    /// The last pipeline set, whichever bind point: the one `PushConstants` and `BindSet` speak to.
    pub(crate) current: PipelineId,
    pub(crate) current_compute: bool,
    /// Storage slots the bound compute pipeline may write (all until one is bound).
    pub(crate) compute_write_mask: u32,
    pub(crate) viewport: Option<ViewportKey>,
    /// The last viewport rectangle asked for (a depth range change re-issues it).
    pub(crate) last_viewport: Rect,
    /// The viewport's shift in pixels (0, 0 at every pass begin).
    pub(crate) shift: (f32, f32),
    pub(crate) scissor: Option<Rect>,
    /// A scissor was set inside the pass (else the pass begins with a full-area one).
    pub(crate) scissor_set: bool,
    pub(crate) depth: Option<DepthState>,
    /// The raster state asked for, and the front face recorded with it (it depends on the flip as well).
    pub(crate) raster: Option<RasterState>,
    pub(crate) raster_recorded: Option<(RasterState, bool)>,
    pub(crate) depth_bias: Option<(f32, f32)>,
    /// The viewport depth range (0..1 at every pass begin).
    pub(crate) depth_range: (f32, f32),
    pub(crate) index: Option<(vk::Buffer, u64, vk::IndexType)>,
    pub(crate) vertex: Option<(vk::Buffer, u64)>,
    /// The dynamic blend recorded per attachment (`VK_EXT_extended_dynamic_state3`), and how many are valid.
    pub(crate) blend: [AttachmentBlend; MAX_COLORS],
    pub(crate) blend_n: usize,
    pub(crate) blend_valid: bool,
    pub(crate) gfx_set: Option<BoundSet>,
    pub(crate) compute_set: Option<BoundSet>,
    /// A pass began; its rendering begins at the first draw (`Barriers::rendering`).
    pub(crate) in_render_pass: bool,
    /// The pass's attachments, kept until rendering begins.
    pub(crate) colors: [ColorAttachment; MAX_COLORS],
    pub(crate) color_n: usize,
    pub(crate) depth_att: Option<DepthAttachment>,
    /// Rows the pass flips (a top-down target), else 0.
    pub(crate) flip: i32,
    /// Draws and bound sets recorded in this list (the translate tally).
    pub(crate) draws: i32,
    pub(crate) sets: i32,
}

const NO_BLEND: AttachmentBlend = AttachmentBlend { enable: 0, src_rgb: 0, dst_rgb: 0, src_a: 0, dst_a: 0, op: 0, masked: 0 };
const NO_COLOR: ColorAttachment =
    ColorAttachment { image: crate::types::ImageId::NULL, mip: 0, layer: 0, load: 0, store: 0, _pad: [0; 2], clear: [0.0; 4] };

impl StateCache {
    /// Nothing bound.
    pub const fn new() -> Self {
        Self {
            pipeline: PipelineId::NULL,
            vk_pipeline: vk::Pipeline::null(),
            layout: vk::PipelineLayout::null(),
            compute: PipelineId::NULL,
            vk_compute: vk::Pipeline::null(),
            current: PipelineId::NULL,
            current_compute: false,
            compute_write_mask: u32::MAX,
            viewport: None,
            last_viewport: Rect { x: 0, y: 0, w: 1, h: 1 },
            shift: (0.0, 0.0),
            scissor: None,
            scissor_set: false,
            depth: None,
            raster: None,
            raster_recorded: None,
            depth_bias: None,
            depth_range: (0.0, 1.0),
            index: None,
            vertex: None,
            blend: [NO_BLEND; MAX_COLORS],
            blend_n: 0,
            blend_valid: false,
            gfx_set: None,
            compute_set: None,
            in_render_pass: false,
            colors: [NO_COLOR; MAX_COLORS],
            color_n: 0,
            depth_att: None,
            flip: 0,
            draws: 0,
            sets: 0,
        }
    }

    /// Forgets everything (a new command buffer).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Forgets the descriptor-set bindings alone.
    pub fn forget_sets(&mut self) {
        self.gfx_set = None;
        self.compute_set = None;
    }

    /// After work recorded outside this cache (the bindless bind, an FFX dispatch) every binding and dynamic
    /// state is re-issued at its next use. The pass state stays.
    pub fn invalidate(&mut self) {
        self.forget_sets();
        self.pipeline = PipelineId::NULL;
        self.vk_pipeline = vk::Pipeline::null();
        self.compute = PipelineId::NULL;
        self.vk_compute = vk::Pipeline::null();
        self.compute_write_mask = u32::MAX;
        self.depth = None;
        self.raster_recorded = None;
        self.blend_valid = false;
        self.viewport = None;
        self.scissor = None;
        self.depth_bias = None;
        self.vertex = None;
        self.index = None;
    }
}

impl Default for StateCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_forgets_everything() {
        let mut s = StateCache::new();
        s.viewport = Some(ViewportKey { rect: Rect { x: 0, y: 0, w: 4, h: 4 }, shift: (0.0, 0.0), flip: 0, min: 0.0, max: 1.0 });
        s.pipeline = PipelineId(7);
        s.gfx_set = Some(BoundSet { set: vk::DescriptorSet::null(), layout: vk::PipelineLayout::null(), dyn_count: 0, dyn_offsets: [0; MAX_DYNAMIC_UBOS] });
        s.reset();
        assert!(s.viewport.is_none());
        assert!(s.pipeline.is_null());
        assert!(s.gfx_set.is_none());
    }

    #[test]
    fn invalidate_keeps_the_pass() {
        let mut s = StateCache::new();
        s.in_render_pass = true;
        s.flip = 64;
        s.pipeline = PipelineId(3);
        s.vertex = Some((vk::Buffer::null(), 16));
        s.invalidate();
        assert!(s.in_render_pass);
        assert_eq!(s.flip, 64);
        assert!(s.pipeline.is_null());
        assert!(s.vertex.is_none());
        assert_eq!(s.compute_write_mask, u32::MAX);
    }

    #[test]
    fn dynamic_offsets_cover_the_uniform_range() {
        assert_eq!(MAX_DYNAMIC_UBOS, UNIFORM_SLOTS as usize);
    }
}
