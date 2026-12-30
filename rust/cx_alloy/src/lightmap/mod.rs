//! The lightmap bake's GPU half on Vulkan (C# `LightmapBake.Vk.cs`, `AlloyRenderer.VkLightmap.cs`): the page arrays
//! the lit and deferred stages read, the scratch a page bakes into, and everything recorded against them -- a page's
//! coverage and light steps drawn into the scratch, the encoder's dispatch that packs a band into BC6H/BC7 blocks
//! and plane C, the landed cells copied from the blocks into the pages, a grown pool's layers carried over, plane C
//! cleared, and a page region copied out for the disk cache.
//!
//! The CPU half stays the shim's: the cache, the pack, the page and light order, the records and their upload, the
//! readback's copy-out and the uploads of cache hits run on the ids this pass publishes ([`LightmapView`], written
//! back on every call, so a read costs no call). The bake's colour program (its text rewrites, its geometry stage)
//! is built by the shim and registered with [`crate::colour`]; its pass block is filled there too (`AlloyLights.FillDraw`), and
//! both programs' loose blocks are staged ahead ([`crate::frame::effect`]). The encoder is this pass's own program ([`SLOT_ENCODER`]).
//!
//! The integer decisions are `cx_core::alloy::pass::lightmap_gpu` (Verus) and the readback size
//! `lm_validate_readback_bytes`.

use alloc::vec::Vec;
use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::lighting::lightmap_bake::{lm_validate_area_union, lm_validate_readback_bytes};
use cx_core::alloy::pass::lightmap_gpu::{BLOCK, PAGE, cell_in_band, enc_groups, read_bytes, scratch_cols_ok};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Access, AttachmentBlend, AttachmentFormats, BlendFactor, BufferBinding, BufferDescFfi, BufferId, BufferUse,
    ColorAttachment, CompareOp, CopyImageCmd, CopyToBufferCmd, CullMode, DepthAttachment, DepthState, DrawIndexedCmd,
    Filter, Format, ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageRegion, ImageUse, IndexBufferCmd, IndexType,
    LoadOp, MAX_COLORS, MemoryKind, MipMode, PipelineId, RasterState, Rect, SAMPLER_UNSET, SamplerDescFfi, SamplerId,
    StoreOp, Topology, VertexLayoutId, Wrap,
};

use crate::colour::{Ahead, Arena, ColourState, Draw, FrameBinds, Names, Own, PipeState, ProgHandle, Recorder, SetScratch, plan};
use crate::device::{PassDevice, Program, ProgramKind};
use crate::{encoded, status};

#[cfg(test)]
mod tests;

/// The encoder's program slot (`cx_bakeenc_c` with `CX_BAKEENC_LAYER`).
pub const SLOT_ENCODER: u8 = 0;

/// Plane C's side: half a page (C# `LightmapBake.PageCSize`).
const PAGE_C: i32 = PAGE / 2;

/// The mesh arena's vertex formats (C# `MeshArena.Formats`); format 0 is `Static`.
pub const FORMATS: usize = 4;

/// A bake pipeline's label tail per format (C# `MeshArena.Fmt`), coverage then light: a table, so a bake frame
/// that makes its pipelines formats no label.
const LABELS: [[&str; 2]; FORMATS] = [
    ["Static coverage", "Static light"],
    ["Skinned coverage", "Skinned light"],
    ["StaticUv coverage", "StaticUv light"],
    ["SkinnedUv coverage", "SkinnedUv light"],
];

/// Superseded page arrays held until the next frame: the frame's list still copies out of them.
const PRIOR: usize = 4;

/// The scratch's images, in [`LightmapView::scratch`] order.
const SCR_A: usize = 0;
const SCR_B: usize = 1;
const SCR_C: usize = 2;
const SCR_Z: usize = 3;
const BLK_A: usize = 4;
const BLK_B: usize = 5;
const SCRATCH: usize = 6;

/// What the shim reads of the pass, written back on every call (C# mirror `RustAlloyLightmapView`, 64 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapView {
    /// The readback buffer's size; 0 for none.
    pub read_bytes: i64,
    /// The page arrays: irradiance (BC6H), direction (BC7) and the mover shares (RGBA8, half size).
    pub pages: [ImageId; 3],
    pub layers: i32,
    /// The scratch: planes A, B and C, the depth, and blocks A and B; all null while freed.
    pub scratch: [ImageId; SCRATCH],
    /// The scratch's columns; 0 while freed.
    pub cols: i32,
    /// The sampler the lit stages read the pages through.
    pub clamp: SamplerId,
    /// The record buffer.
    pub chart: BufferId,
    pub read: BufferId,
}

/// What a call answers (C# mirror `RustAlloyLightmapOut`, 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// A create was refused for room (on the last try, under [`status::FAILED`]).
    pub room: u8,
    /// Plane C's layers were cleared by the recorded bytes.
    pub cleared: u8,
    pub _pad: u8,
    /// The bytes recorded for the shim to splice; 0 for none.
    pub bytes: i32,
    /// [`LightmapState::grow`]: the layers carried into the grown arrays. A draw: the draws drawn.
    pub kept: i32,
    /// A draw: the draws that sat out (no vertices, no pipeline). [`LightmapState::cells`]: the cells not inside
    /// the band.
    pub skipped: i32,
}

/// One rect's draw into the scratch (C# mirror `AlloyRenderer.VkLmDraw`, 48 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapDraw {
    /// The rect's draw slot (its record), and its texels on the page.
    pub slot: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The rect's scale, and the world size of a texel of it.
    pub s: f32,
    pub soft_world: f32,
    /// The mover channel a light step writes plane C's share into.
    pub chan: i32,
    /// The vertex format, and the draw in the arena's buffers.
    pub fmt: i32,
    pub base_vertex: i32,
    pub first_index: i32,
    pub count: i32,
}

/// One bake call's inputs (C# mirror `RustAlloyLightmapBakeFrame`, 56 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapBakeFrame {
    /// The bake program ([`crate::colour::ColourState::add_with`]).
    pub prog: ProgHandle,
    /// The mesh arena's vertex layout and vertex buffer per format; null for a format not on Vulkan.
    pub layouts: [VertexLayoutId; FORMATS],
    pub vertices: [BufferId; FORMATS],
    /// The mesh arena's 16-bit index buffer.
    pub index: BufferId,
    /// 0: the coverage step (the scratch cleared, nothing tested); past 0, the light step's number.
    pub step: i32,
    /// The page column the scratch's column 0 holds.
    pub band_x: i32,
    pub _pad: i32,
}

/// The bake's lists, borrowed for one call.
pub struct LightmapBakeInputs<'a> {
    pub draws: &'a [LightmapDraw],
    /// The program's loose block in the arena; `None` for one with no members.
    pub loose: Option<BufferBinding>,
    /// The program's own sampled bindings (a light step's cube); empty at coverage.
    pub own: &'a [ImageBinding],
    pub binds: &'a FrameBinds,
}

/// One encode band (C# mirror `RustAlloyLightmapEncodeFrame`, 52 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapEncodeFrame {
    /// The page layer plane C's share lands in.
    pub layer: i32,
    /// The band's first block in the scratch's columns, and its blocks.
    pub bx: i32,
    pub by: i32,
    pub bw: i32,
    pub bh: i32,
    pub band_x: i32,
    /// The encoder's set 0, as its reflection declares it: a bit per binding of a uniform block, a sampled image
    /// and a storage image. Bindings 0 and 1 are planes or blocks A and B; past them, C.
    pub ubo_mask: u32,
    pub tex_mask: u32,
    pub img_mask: u32,
    /// The uniform binding the loose block is (C# `UboSlots.Loose`); every other one reads the zero buffer.
    pub loose_slot: u32,
    pub zero_ubo: BufferId,
    /// Its loose block in the arena: offset and length.
    pub loose_at: i32,
    pub loose_len: i32,
}

/// One landed cell to copy from the block images into the pages (C# mirror `RustAlloyLightmapCell`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LightmapCell {
    pub page: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// `VkBatchPush`, as the bake stages read it: the rect's slot and texel origin, its scale and soft size, the
/// channel, and the step (0 at coverage).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct BatchPush {
    draw_base: i32,
    alpha_cut: f32,
    ssao_on: i32,
    ao_direct: f32,
    decal: i32,
    solid: i32,
    oit_gob: i32,
    pull: f32,
}

/// The lifetime owner of the bake's device objects (see the module docs).
pub struct LightmapState {
    key: usize,
    enc: Program,
    pages: [ImageId; 3],
    layers: i32,
    prior: [[ImageId; 3]; PRIOR],
    priors: usize,
    scratch: [ImageId; SCRATCH],
    cols: i32,
    clamp: SamplerId,
    chart: BufferId,
    read: BufferId,
    read_bytes: i64,
}

/// The answer of a create: made, or refused (for room or not).
fn made<T>(r: Result<T, Refusal>, last_try: bool, out: &mut LightmapOut) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            let room = e == Refusal::NoRoom;
            out.room = u8::from(room);
            out.status = if room && !last_try { status::NEED_ROOM } else { status::FAILED };
            None
        }
    }
}

const fn image(kind: ImageKind, fmt: Format, w: i32, h: i32, layers: i32, usage: ImageUse) -> ImageDescFfi {
    ImageDescFfi { kind: kind as u8, fmt: fmt as u8, usage: usage.bits(), w, h, d: 1, mips: 1, layers, samples: 1 }
}

impl LightmapState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            enc: Program::Wanted,
            pages: [ImageId(0); 3],
            layers: 0,
            prior: [[ImageId(0); 3]; PRIOR],
            priors: 0,
            scratch: [ImageId(0); SCRATCH],
            cols: 0,
            clamp: SamplerId(0),
            chart: BufferId(0),
            read: BufferId(0),
            read_bytes: 0,
        }
    }

    /// A different device: the ids held belong to the old one, so start over without destroying them.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    pub fn view(&self) -> LightmapView {
        LightmapView {
            read_bytes: self.read_bytes,
            pages: self.pages,
            layers: self.layers,
            scratch: self.scratch,
            cols: self.cols,
            clamp: self.clamp,
            chart: self.chart,
            read: self.read,
        }
    }

    /// Loads the encoder from the shim's SPIR-V. A refusal on the last try stands the bake down (the shim says so).
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_ENCODER {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.enc, ProgramKind::Compute, a, b, "lightmap encoder");
        if code != 0 && !last {
            self.enc = Program::Wanted;
        }
        code
    }

    /// A shader reload drops the encoder; the pages, the scratch, the sampler and the records stay.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.enc.drop_on(dev);
        self.enc = Program::Wanted;
    }

    /// The encoder loaded (and not refused).
    pub fn encoder_ready(&self) -> bool {
        self.enc.id().is_some()
    }

    /// A new frame: the page arrays a grow or a free superseded last frame go, their copies submitted.
    pub fn frame(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.drop_prior(dev);
    }

    fn drop_prior(&mut self, dev: &impl PassDevice) {
        for p in &mut self.prior[..self.priors] {
            for i in p.iter_mut() {
                dev.drop_image(*i);
                *i = ImageId::NULL;
            }
        }
        self.priors = 0;
    }

    /// Holds `p` until the next frame; dropped now when no room is left to hold it (never in practice: a frame
    /// supersedes at most a grow's and a free's).
    fn retire(&mut self, dev: &impl PassDevice, p: [ImageId; 3]) {
        if self.priors < PRIOR {
            self.prior[self.priors] = p;
            self.priors += 1;
        } else {
            for i in p {
                dev.drop_image(i);
            }
        }
    }

    /// The pages' sampler and a record buffer of `chart_bytes`, made once per device.
    pub fn ensure(&mut self, dev: &impl PassDevice, chart_bytes: i64, last_try: bool, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if self.clamp.is_null() {
            let d = SamplerDescFfi {
                min: Filter::Linear as u8,
                mag: Filter::Linear as u8,
                mip: MipMode::Nearest as u8,
                wrap: Wrap::Clamp as u8,
                compare: SAMPLER_UNSET,
                wrap_t: SAMPLER_UNSET,
                aniso: 1.0,
                ..SamplerDescFfi::default()
            };
            let Some(s) = made(dev.sampler(&d), true, out) else { return };
            self.clamp = s;
        }
        if self.chart.is_null() {
            if chart_bytes <= 0 {
                out.status = status::FAILED;
                return;
            }
            let d = BufferDescFfi {
                bytes: chart_bytes,
                usage: BufferUse::STORAGE.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            let Some(b) = made(dev.buffer(&d, "vk lightmap records", last_try), last_try, out) else { return };
            self.chart = b;
        }
        out.status = status::READY;
    }

    /// The scratch at `cols` columns: kept when it is that size, else (re)made. A refusal makes none of it.
    pub fn scratch(&mut self, dev: &impl PassDevice, cols: i32, last_try: bool, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if !scratch_cols_ok(cols) {
            out.status = status::FAILED;
            return;
        }
        if self.cols == cols {
            out.status = status::READY;
            return;
        }
        self.free_scratch(dev);
        let plane = ImageUse::COLOR_TARGET.union(ImageUse::SAMPLED).union(ImageUse::NO_SPILL);
        let blocks = ImageUse::STORAGE.union(ImageUse::COPY_SRC).union(ImageUse::NO_SPILL);
        let depth = ImageUse::DEPTH_TARGET.union(ImageUse::NO_SPILL);
        let descs: [(ImageDescFfi, &str); SCRATCH] = [
            (image(ImageKind::Tex2D, Format::Rgba16F, cols, PAGE, 1, plane), "vk lightmap scratch A"),
            (image(ImageKind::Tex2D, Format::Rgba16F, cols, PAGE, 1, plane), "vk lightmap scratch B"),
            (image(ImageKind::Tex2D, Format::Rgba16F, cols, PAGE, 1, plane), "vk lightmap scratch C"),
            (image(ImageKind::Tex2D, Format::D16, cols, PAGE, 1, depth), "vk lightmap scratch depth"),
            (image(ImageKind::Tex2D, Format::Rgba32Ui, cols / BLOCK, PAGE / BLOCK, 1, blocks), "vk lightmap blocks A"),
            (image(ImageKind::Tex2D, Format::Rgba32Ui, cols / BLOCK, PAGE / BLOCK, 1, blocks), "vk lightmap blocks B"),
        ];
        let mut ids = [ImageId::NULL; SCRATCH];
        for (i, (d, label)) in descs.iter().enumerate() {
            match made(dev.image(d, label, "", last_try), last_try, out) {
                Some(id) => ids[i] = id,
                None => {
                    // past the first refusal nothing more is asked for, and nothing half-made is kept
                    for id in &ids[..i] {
                        dev.drop_image(*id);
                    }
                    return;
                }
            }
        }
        (self.scratch, self.cols) = (ids, cols);
        out.status = status::READY;
    }

    /// The scratch and the readback buffer go (the shim knows no page is open and no readback is in flight).
    pub fn free_scratch(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for i in &mut self.scratch {
            dev.drop_image(*i);
            *i = ImageId::NULL;
        }
        self.cols = 0;
        self.free_read(dev);
    }

    fn free_read(&mut self, dev: &impl PassDevice) {
        dev.drop_buffer(self.read);
        (self.read, self.read_bytes) = (BufferId::NULL, 0);
    }

    /// The page arrays grown to `target` layers. With `record` (a frame's list takes the bytes): unless
    /// `clear_due` (the pages were re-packed from zero) the old layers are copied over and the old arrays held to the
    /// next frame, and plane C's new layers (all of them when `clear_due`) are cleared. Without, the old arrays go
    /// and nothing is cleared: the shim marks the clear due.
    pub fn grow(&mut self, dev: &impl PassDevice, target: i32, record: bool, clear_due: bool, last_try: bool, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if target <= self.layers {
            out.status = status::READY;
            out.kept = self.layers;
            return;
        }
        if target > cx_core::alloy::pass::lighting::types::LM_MAX_PAGES {
            out.status = status::FAILED;
            return;
        }
        let copy = ImageUse::COPY_DST.union(ImageUse::COPY_SRC);
        let descs: [(ImageDescFfi, &str); 3] = [
            (image(ImageKind::Tex2DArray, Format::Bc6U, PAGE, PAGE, target, ImageUse::SAMPLED.union(copy)), "vk lightmap irradiance"),
            (image(ImageKind::Tex2DArray, Format::Bc7, PAGE, PAGE, target, ImageUse::SAMPLED.union(copy)), "vk lightmap direction"),
            (
                image(
                    ImageKind::Tex2DArray,
                    Format::Rgba8,
                    PAGE_C,
                    PAGE_C,
                    target,
                    ImageUse::SAMPLED.union(ImageUse::STORAGE).union(ImageUse::COLOR_TARGET).union(copy).union(ImageUse::NO_SPILL),
                ),
                "vk lightmap mover shares",
            ),
        ];
        let mut next = [ImageId::NULL; 3];
        for (i, (d, label)) in descs.iter().enumerate() {
            match made(dev.image(d, label, "", last_try), last_try, out) {
                Some(id) => next[i] = id,
                None => {
                    for id in &next[..i] {
                        dev.drop_image(*id);
                    }
                    return;
                }
            }
        }
        let (old, held) = (self.pages, self.layers);
        let keep = record && !clear_due && held > 0;
        let clear_from = if clear_due || !keep { 0 } else { held };
        let mut bytes = None;
        if record {
            bytes = encoded::record(|e| {
                if keep {
                    for l in 0..held {
                        let at = ImageRegion { mip: 0, x: 0, y: 0, z: l };
                        for (i, side) in [PAGE, PAGE, PAGE_C].into_iter().enumerate() {
                            e.copy_image(CopyImageCmd { src: old[i], from: at, dst: next[i], to: at, w: side, h: side, d: 1 });
                        }
                    }
                }
                clear_layers(e, next[2], clear_from, target);
            });
            if bytes.is_none() {
                global_always("LightmapBake: the Vulkan page pool's carry-over was refused (logged above) -- its pages reland");
            }
        }
        let recorded = bytes.is_some_and(|n| n > 0);
        if held > 0 {
            // a list that copies out of the old arrays, or recorded anything before this call, still reads them
            if record {
                self.retire(dev, old);
            } else {
                for i in old {
                    dev.drop_image(i);
                }
            }
        }
        (self.pages, self.layers) = (next, target);
        out.kept = if keep && recorded { held } else { 0 };
        out.cleared = u8::from(recorded && clear_from < target);
        out.bytes = bytes.unwrap_or(0) as i32;
        out.status = if out.bytes > 0 { status::RECORDED } else { status::READY };
    }

    /// Plane C's every layer cleared (the pages were re-packed from zero).
    pub fn clear(&mut self, dev: &impl PassDevice, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if self.layers <= 0 {
            out.status = status::IDLE;
            return;
        }
        let (c, n) = (self.pages[2], self.layers);
        finish(encoded::record(|e| clear_layers(e, c, 0, n)), out);
        out.cleared = u8::from(out.status == status::RECORDED);
    }

    /// The page arrays go: held to the next frame when `defer` (this frame's list may read them), else now with
    /// any held ones.
    pub fn free_pages(&mut self, dev: &impl PassDevice, defer: bool) {
        if self.key != dev.key() {
            return;
        }
        if self.layers > 0 {
            if defer {
                self.retire(dev, self.pages);
            } else {
                for i in self.pages {
                    dev.drop_image(i);
                }
            }
        }
        if !defer {
            self.drop_prior(dev);
        }
        (self.pages, self.layers) = ([ImageId::NULL; 3], 0);
    }

    /// Landed cells from the block images (whose column 0 is page column `band_x`) into pages A and B, a block of
    /// the image for a texel block of the page. A cell not wholly inside the band is not copied (counted).
    pub fn cells(&mut self, dev: &impl PassDevice, cells: &[LightmapCell], band_x: i32, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if self.cols == 0 || self.layers <= 0 {
            out.status = status::IDLE;
            out.skipped = cells.len() as i32;
            return;
        }
        let (cols, layers, pages, s) = (self.cols, self.layers, self.pages, self.scratch);
        let mut skipped = 0i32;
        let r = encoded::record(|e| {
            for c in cells {
                if !cell_in_band(c.x, c.y, c.w, c.h, band_x, cols) || c.page < 0 || c.page >= layers {
                    skipped += 1;
                    continue;
                }
                let from = ImageRegion { mip: 0, x: (c.x - band_x) / BLOCK, y: c.y / BLOCK, z: 0 };
                let to = ImageRegion { mip: 0, x: c.x, y: c.y, z: c.page };
                let (w, h) = (c.w / BLOCK, c.h / BLOCK);
                e.copy_image(CopyImageCmd { src: s[BLK_A], from, dst: pages[0], to, w, h, d: 1 });
                e.copy_image(CopyImageCmd { src: s[BLK_B], from, dst: pages[1], to, w, h, d: 1 });
            }
        });
        finish(r, out);
        out.skipped = skipped;
    }

    /// A page region's three planes copied into the readback buffer (made or grown first): A and B as raw blocks,
    /// C at half resolution after them -- the blob layout the cache files.
    pub fn readback(&mut self, dev: &impl PassDevice, region: &LightmapCell, last_try: bool, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        let c = *region;
        let bytes = lm_validate_readback_bytes(c.w, c.h);
        if bytes == 0 || !lm_validate_area_union(c.page, self.layers, c.x, c.y, c.w, c.h) {
            out.status = status::FAILED;
            return;
        }
        let want = read_bytes(bytes, self.read_bytes);
        if self.read.is_null() || want != self.read_bytes {
            self.free_read(dev);
            let d = BufferDescFfi {
                bytes: want,
                usage: BufferUse::COPY_DST.bits(),
                memory: MemoryKind::Readback as u8,
                ..BufferDescFfi::default()
            };
            let Some(b) = made(dev.buffer(&d, "vk lightmap readback", last_try), last_try, out) else { return };
            (self.read, self.read_bytes) = (b, want);
        }
        let plane = i64::from(c.w) * i64::from(c.h);
        let (p, read) = (self.pages, self.read);
        let r = encoded::record(|e| {
            let at = ImageRegion { mip: 0, x: c.x, y: c.y, z: c.page };
            e.copy_image_to_buffer(CopyToBufferCmd { src: p[0], from: at, w: c.w, h: c.h, dst: read, offset: 0 });
            e.copy_image_to_buffer(CopyToBufferCmd { src: p[1], from: at, w: c.w, h: c.h, dst: read, offset: plane });
            let half = ImageRegion { mip: 0, x: c.x >> 1, y: c.y >> 1, z: c.page };
            e.copy_image_to_buffer(CopyToBufferCmd { src: p[2], from: half, w: c.w >> 1, h: c.h >> 1, dst: read, offset: 2 * plane });
        });
        finish(r, out);
    }

    /// The bake program's pipelines for the `Static` format made ahead of a page: a program the device refuses
    /// stands the bake down before it opens one, one being built or tried again holds its steps ([`Self::bake`]).
    /// [`status::READY`] or [`status::FAILED`].
    pub fn ready(&mut self, colours: &mut ColourState, dev: &impl PassDevice, prog: ProgHandle, layout: VertexLayoutId, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        let ok = !layout.is_null()
            && [false, true]
                .into_iter()
                .all(|light| colours.prewarm(dev, prog, &pipe_state(layout, light), what(0, light)) != Ahead::Refused);
        out.status = if ok { status::READY } else { status::FAILED };
    }

    /// One step of a page into the scratch: coverage (`step` 0: the planes and depth cleared, every rect drawn
    /// unshadowed) or a light (loaded, depth tested, the cube read). One render pass, the whole page's viewport
    /// shifted left by the band so the stages keep their page-space positions, each rect scissored to its texels.
    /// [`status::IDLE`], and nothing recorded, while a pipeline of it is being built or tried again: a page baked without
    /// that format's rects would be kept.
    pub fn bake(
        &mut self,
        colours: &mut ColourState,
        dev: &impl PassDevice,
        f: &LightmapBakeFrame,
        input: &LightmapBakeInputs<'_>,
        arena: &mut Arena<'_>,
        out: &mut LightmapOut,
    ) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        if self.cols == 0 || f.index.is_null() {
            out.status = status::FAILED;
            return;
        }
        let light = f.step != 0;
        let mut pipes = [PipelineId::NULL; FORMATS];
        for d in input.draws {
            let Ok(i) = usize::try_from(d.fmt) else { continue };
            if i >= FORMATS || !pipes[i].is_null() || f.vertices[i].is_null() || f.layouts[i].is_null() {
                continue;
            }
            pipes[i] = match colours.try_pipeline(dev, f.prog, &pipe_state(f.layouts[i], light), what(i, light)) {
                Err(a) if a.ask_again() => {
                    out.status = status::IDLE;
                    return;
                }
                got => got.unwrap_or(PipelineId::NULL),
            };
        }
        let first = if f.layouts[0].is_null() {
            Err(Ahead::Refused)
        } else {
            colours.try_pipeline(dev, f.prog, &pipe_state(f.layouts[0], light), what(0, light))
        };
        let first = match first {
            Ok(p) => p,
            Err(a) => {
                out.status = if a.ask_again() { status::IDLE } else { status::FAILED };
                return;
            }
        };
        let Some(p) = colours.prog(dev, f.prog) else {
            out.status = status::FAILED;
            return;
        };
        let mut set = SetScratch::default();
        let own = Own { sampled: input.own, names: Some(Names { units: &[], frame: dev.frame() }), ..Own::default() };
        if plan::resolve(p.plan(), input.binds, input.loose, &own, &mut set).is_err() {
            out.status = status::FAILED;
            return;
        }
        let s = self.scratch;
        let load = if light { LoadOp::Load } else { LoadOp::Clear } as u8;
        let colors = [s[SCR_A], s[SCR_B], s[SCR_C]].map(|image| ColorAttachment {
            image,
            load,
            store: StoreOp::Store as u8,
            ..ColorAttachment::default()
        });
        let depth = DepthAttachment { image: s[SCR_Z], load, store: StoreOp::Store as u8, depth: 0.0, ..DepthAttachment::default() };
        let (mut drawn, mut sat) = (0i32, 0i32);
        let r = encoded::record(|e| {
            arena.upload(e);
            let viewport = Rect { x: -f.band_x, y: 0, w: PAGE, h: PAGE };
            let mut r = Recorder::open(e, &colors, Some(depth), viewport, (0.0, 1.0));
            r.index_buffer(IndexBufferCmd { buffer: f.index, index_type: IndexType::U16 as u8, ..IndexBufferCmd::default() });
            r.pipeline(first);
            r.bind(&set);
            let mut push = BatchPush { ssao_on: f.step, ..BatchPush::default() };
            let mut fmt = usize::MAX;
            for d in input.draws {
                let Some(&pipe) = usize::try_from(d.fmt).ok().and_then(|i| pipes.get(i)) else {
                    sat += 1;
                    continue;
                };
                if pipe.is_null() {
                    sat += 1;
                    continue;
                }
                // draws arrive grouped by format: the pipeline and vertex buffer change only where it does
                let i = d.fmt as usize;
                if i != fmt {
                    fmt = i;
                    r.pipeline(pipe);
                    r.vertex_buffer(f.vertices[i], 0);
                }
                // the rect's own texels only: a pushed or mitred edge in the gutter is read by the finish's
                // dilation of the neighbouring cell
                r.scissor(Rect { x: d.x - f.band_x, y: d.y, w: d.w, h: d.h });
                push.draw_base = d.slot;
                push.decal = d.x;
                push.solid = d.y;
                push.alpha_cut = d.s;
                push.ao_direct = d.soft_world;
                push.oit_gob = d.chan;
                r.push(0, bytemuck::bytes_of(&push));
                r.draw(Draw::Indexed(DrawIndexedCmd {
                    indices: d.count,
                    insts: 1,
                    first_index: d.first_index,
                    base_vertex: d.base_vertex,
                    first_inst: 0,
                }));
                drawn += 1;
            }
            r.close();
        });
        finish(r, out);
        (out.kept, out.skipped) = (drawn, sat);
    }

    /// One band of the finish: the encoder reads the scratch's three planes and writes the BC6H/BC7 blocks and plane
    /// C's layer (C# `VkLmEncode`); `loose` is its block in the arena.
    pub fn encode(&mut self, dev: &impl PassDevice, f: &LightmapEncodeFrame, loose: Option<BufferBinding>, arena: &mut Arena<'_>, out: &mut LightmapOut) {
        *out = LightmapOut::default();
        self.adopt(dev.key());
        let pipe = match self.enc {
            Program::Ready(p) => p,
            Program::Wanted => {
                out.status = status::NEED_PROGRAMS;
                return;
            }
            Program::Refused => {
                out.status = status::FAILED;
                return;
            }
        };
        if self.cols == 0 || self.layers <= 0 || f.bw <= 0 || f.bh <= 0 {
            out.status = status::FAILED;
            return;
        }
        let s = self.scratch;
        let page_c = self.pages[2];
        let mut ubo = [BufferBinding::default(); 4];
        let mut tex = [ImageBinding::default(); 4];
        let mut img = [ImageBinding::default(); 4];
        let (mut nu, mut nt, mut ni) = (0usize, 0usize, 0usize);
        for b in 0..32u32 {
            let bit = 1u32 << b;
            if f.ubo_mask & bit != 0 && nu < ubo.len() {
                ubo[nu] = match loose {
                    Some(l) if b == f.loose_slot => BufferBinding { slot: b, ..l },
                    _ => BufferBinding { slot: b, buffer: f.zero_ubo, offset: 0, bytes: 0 },
                };
                nu += 1;
            }
            if f.tex_mask & bit != 0 && nt < tex.len() {
                let image = match b {
                    0 => s[SCR_A],
                    1 => s[SCR_B],
                    _ => s[SCR_C],
                };
                tex[nt] = ImageBinding { slot: b, image, ..ImageBinding::default() };
                nt += 1;
            }
            if f.img_mask & bit != 0 && ni < img.len() {
                let image = match b {
                    0 => s[BLK_A],
                    1 => s[BLK_B],
                    _ => page_c,
                };
                img[ni] = ImageBinding { slot: b, image, ..ImageBinding::default() };
                ni += 1;
            }
        }
        let r = encoded::record(|e| {
            arena.upload(e);
            e.read_images(&[s[SCR_A], s[SCR_B], s[SCR_C]], Access::SampledRead);
            e.set_pipeline(pipe);
            e.bind_set(0, &Bindings { uniforms: &ubo[..nu], storage: &[], sampled: &tex[..nt], storage_images: &img[..ni] });
            e.dispatch(enc_groups(f.bw), enc_groups(f.bh), 1);
        });
        finish(r, out);
    }
}

/// Clears plane C's layers `from..to`: an empty render pass each.
fn clear_layers(e: &mut Encoder, c: ImageId, from: i32, to: i32) {
    for l in from..to {
        let a = [ColorAttachment { image: c, layer: l, load: LoadOp::Clear as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() }];
        e.begin_render_pass(&a, None);
        e.end_render_pass();
    }
}

/// A recording's answer: refused (said), nothing, or the bytes.
fn finish(r: Option<usize>, out: &mut LightmapOut) {
    match r {
        None => {
            global_always("LightmapBake: a Vulkan bake recording was refused (logged above) -- the page reopens");
            out.status = status::FAILED;
        }
        Some(0) => out.status = status::IDLE,
        Some(n) => {
            out.status = status::RECORDED;
            out.bytes = n as i32;
        }
    }
}

/// A bake pipeline's label tail: `{format} light|coverage` (`vk lightmap bake Static light`).
fn what(fmt: usize, light: bool) -> &'static str {
    LABELS[fmt.min(FORMATS - 1)][usize::from(light)]
}

/// A bake step's pipeline: three RGBA16F planes summed (one/one) over a D16 depth, no culling (a chart's faces
/// face anywhere); a light step keeps the nearest-to-the-light texel (greater, the bake's depth is reversed), the
/// coverage step tests nothing.
pub fn pipe_state(layout: VertexLayoutId, light: bool) -> PipeState {
    let add = AttachmentBlend {
        enable: 1,
        src_rgb: BlendFactor::One as u8,
        dst_rgb: BlendFactor::One as u8,
        src_a: BlendFactor::One as u8,
        dst_a: BlendFactor::One as u8,
        ..AttachmentBlend::default()
    };
    let mut blend = [AttachmentBlend::default(); MAX_COLORS];
    blend[..3].fill(add);
    let mut targets = AttachmentFormats { color_count: 3, depth: Format::D16 as u8, samples: 1, ..AttachmentFormats::default() };
    targets.colors[..3].fill(Format::Rgba16F as u8);
    PipeState {
        layout,
        topo: Topology::Triangles as u8,
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth: if light {
            DepthState { test: 1, write: 1, compare: CompareOp::Greater as u8 }
        } else {
            DepthState { test: 0, write: 0, compare: CompareOp::Always as u8 }
        },
        blend,
        targets,
        alpha_to_coverage: 0,
        prewarmed: 0,
    }
}

/// The bake's state per open device: the game's, and any the self-checks open beside it (a capped device for the
/// VRAM examples). A live device's state is never given to another device, since only its own device can destroy
/// its objects; a slot is freed by [`LightmapDevices::forget`] when its device is destroyed, and a later device
/// takes a freed slot before the list grows (it grows only when a device is first seen, never per frame).
pub struct LightmapDevices {
    slots: Vec<LightmapState>,
}

impl LightmapDevices {
    pub const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    /// The state for the device `key`: its own slot, else a freed one, else a new one.
    pub fn on(&mut self, key: usize) -> &mut LightmapState {
        let i = match self.slots.iter().position(|s| s.key == key) {
            Some(i) => i,
            None => match self.slots.iter().position(|s| s.key == 0) {
                Some(i) => i,
                None => {
                    self.slots.push(LightmapState::fresh(key));
                    self.slots.len() - 1
                }
            },
        };
        let s = &mut self.slots[i];
        s.adopt(key);
        s
    }

    /// [`LightmapState::load_program`] on `dev`'s state.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.on(dev.key()).load_program(dev, slot, a, b, last)
    }

    /// [`LightmapState::drop_programs`] on `dev`'s state.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        self.on(dev.key()).drop_programs(dev);
    }

    /// [`LightmapState::forget`] on every slot.
    pub fn forget(&mut self, key: usize) {
        for s in &mut self.slots {
            s.forget(key);
        }
    }
}

impl Default for LightmapDevices {
    fn default() -> Self {
        Self::new()
    }
}

/// The lifetime owner. Lock order: [`crate::colour::COLOUR`], this, then [`crate::encoded`].
pub static LIGHTMAP: SpinMutex<LightmapDevices> = SpinMutex::new(LightmapDevices::new());
