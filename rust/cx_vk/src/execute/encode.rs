//! Encoding the command stream from Rust: the writer half of [`super::stream`], for passes authored in Rust.
//!
//! An [`Encoder`] writes exactly the bytes `CommandList` (`managed/Rhi/CommandList.cs`) writes for the same call:
//! an `i64` opcode word, the op's head record, then each trailing array, every part padded to 8. A Rust pass
//! records into one, then the C# frame copies the bytes into its own `CommandList` at the pass's place in the
//! frame, so they are decoded by the same verified framing (`cx_core::graphics::rhi::decode`) and recorded by the
//! same barrier and alias executor as every C# command: the invariants in this crate's `lib.rs` hold for them
//! without a second path. The encoder never writes `End`, so appended bytes never cut off the list after them.
//!
//! The buffer is reused: [`Encoder::clear`] keeps its capacity, so a pass that records the same shape each
//! frame allocates nothing once it reaches its high water (the first frames grow it, as a `CommandList` grows).
//! A refused call (a count past `i32`, a push-constant range past the block, mismatched multi-draw spans) records
//! nothing and poisons the encoder, as `CommandList.Faulted` does: [`Encoder::bytes`] answers `None` until the
//! next clear, so a half-recorded pass is never executed.

extern crate alloc;

use alloc::vec::Vec;
use core::mem::size_of;

use bytemuck::Pod;
use cx_core::graphics::rhi::cmd::{check_multi_draw, check_push_constants};

use crate::types::{
    Access, BindSetCmd, BlitImageCmd, BufferBinding, BufferId, ClearDepthCmd, ColorAttachment, CopyBufferCmd,
    CopyImageCmd, CopyToBufferCmd, DepthAttachment, DepthBiasCmd, DepthRangeCmd, DepthState, DispatchCmd, DofCmd,
    DrawCmd, DrawIndexedCmd, FrameGenCmd, ImageBinding, ImageId, IndexBufferCmd, IndirectCmd, LabelCmd, MultiDrawCmd, Op,
    PipelineId, PushConstantsCmd, RasterState, ReadImagesCmd, Rect, RenderPassCmd, UpdateBufferCmd, UpscaleCmd,
    VertexBufferCmd, ViewportShiftCmd, ZeroBufferCmd, PUSH_CONSTANT_BYTES,
};

/// The four binding arrays of one `BindSet`, in stream order.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bindings<'a> {
    pub uniforms: &'a [BufferBinding],
    pub storage: &'a [BufferBinding],
    pub sampled: &'a [ImageBinding],
    pub storage_images: &'a [ImageBinding],
}

/// A reusable command-stream writer (see the module docs).
pub struct Encoder {
    /// Whole words, so the base is 8-aligned as [`super::stream::Reader`] requires.
    words: Vec<u64>,
    /// Bytes written; always a multiple of 8.
    len: usize,
    /// A call was refused since the last [`Self::clear`].
    bad: bool,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    /// Empty; allocates on the first command.
    pub const fn new() -> Self {
        Self { words: Vec::new(), len: 0, bad: false }
    }

    /// Forget every command and the poison; the capacity stays.
    pub fn clear(&mut self) {
        self.len = 0;
        self.bad = false;
    }

    /// Bytes written since the last clear (a multiple of 8).
    pub fn len(&self) -> usize {
        self.len
    }

    /// Nothing written since the last clear.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A call was refused since the last clear.
    pub fn is_bad(&self) -> bool {
        self.bad
    }

    /// The recorded commands, or `None` when a call was refused since the last clear.
    pub fn bytes(&self) -> Option<&[u8]> {
        if self.bad {
            return None;
        }
        let all: &[u8] = bytemuck::cast_slice(&self.words);
        all.get(..self.len)
    }

    /// Poison the encoder: what it holds is not executed.
    pub fn refuse(&mut self) {
        self.bad = true;
    }

    /// Append another encoder's commands after this one's; a poisoned `other` poisons this one.
    pub fn append(&mut self, other: &Encoder) {
        match other.bytes() {
            None => self.bad = true,
            Some(b) => self.put_bytes(b),
        }
    }

    /// Room for `bytes` more (padded to 8), zeroed; `None` (poisoned) on an overflow.
    fn reserve(&mut self, bytes: usize) -> Option<&mut [u8]> {
        let padded = bytes.checked_add(7)? & !7;
        let end = self.len.checked_add(padded)?;
        let words = end / 8;
        if words > self.words.len() {
            self.words.resize(words, 0);
        }
        let at = self.len;
        self.len = end;
        let all: &mut [u8] = bytemuck::cast_slice_mut(&mut self.words);
        let part = all.get_mut(at..end)?;
        // the padding is zero, as the C# writer leaves it over a fresh arena
        part.fill(0);
        part.get_mut(..bytes)
    }

    fn put_bytes(&mut self, src: &[u8]) {
        if src.is_empty() {
            return;
        }
        match self.reserve(src.len()) {
            Some(dst) => dst.copy_from_slice(src),
            None => self.bad = true,
        }
    }

    fn put<T: Pod>(&mut self, v: &T) {
        self.put_bytes(bytemuck::bytes_of(v));
    }

    fn put_all<T: Pod>(&mut self, v: &[T]) {
        self.put_bytes(bytemuck::cast_slice(v));
    }

    fn op(&mut self, op: Op) {
        self.put(&(op as u8 as i64));
    }

    fn head<T: Pod>(&mut self, op: Op, v: &T) {
        self.op(op);
        self.put(v);
    }

    /// `n` as the stream's `i32` count, poisoning past it.
    fn count(&mut self, n: usize) -> i32 {
        match i32::try_from(n) {
            Ok(c) => c,
            Err(_) => {
                self.bad = true;
                0
            }
        }
    }

    pub fn begin_render_pass(&mut self, colors: &[ColorAttachment], depth: Option<DepthAttachment>) {
        let n = self.count(colors.len());
        let pass = RenderPassCmd { colors: n, has_depth: depth.is_some() as u8, _pad: [0; 3], depth: depth.unwrap_or_default() };
        self.head(Op::BeginRenderPass, &pass);
        self.put_all(colors);
    }

    pub fn end_render_pass(&mut self) {
        self.op(Op::EndRenderPass);
    }

    pub fn set_pipeline(&mut self, p: PipelineId) {
        self.head(Op::SetPipeline, &p);
    }

    pub fn set_viewport(&mut self, r: Rect) {
        self.head(Op::SetViewport, &r);
    }

    pub fn set_scissor(&mut self, r: Rect) {
        self.head(Op::SetScissor, &r);
    }

    pub fn set_depth_bias(&mut self, factor: f32, units: f32) {
        self.head(Op::SetDepthBias, &DepthBiasCmd { factor, units });
    }

    pub fn set_depth_range(&mut self, min: f32, max: f32) {
        self.head(Op::SetDepthRange, &DepthRangeCmd { min, max });
    }

    /// Shift the viewport `x`, `y` pixels (right and up, GL's window axes) for the pass's draws after it; every
    /// render pass starts unshifted.
    pub fn set_viewport_shift(&mut self, x: f32, y: f32) {
        self.head(Op::SetViewportShift, &ViewportShiftCmd { x, y });
    }

    pub fn bind_set(&mut self, set: i32, b: &Bindings<'_>) {
        let head = BindSetCmd {
            set,
            uniforms: self.count(b.uniforms.len()),
            storage: self.count(b.storage.len()),
            sampled: self.count(b.sampled.len()),
            storage_images: self.count(b.storage_images.len()),
        };
        self.head(Op::BindSet, &head);
        self.put_all(b.uniforms);
        self.put_all(b.storage);
        self.put_all(b.sampled);
        self.put_all(b.storage_images);
    }

    /// The per-draw constant block, or `offset` bytes into it; refused (poisoning) past
    /// [`PUSH_CONSTANT_BYTES`] or off a word, as `CommandList.PushConstants` refuses.
    pub fn push_constants(&mut self, offset: i32, data: &[u8]) {
        let len = self.count(data.len());
        if !check_push_constants(offset, len, PUSH_CONSTANT_BYTES as i32) {
            self.bad = true;
            return;
        }
        self.head(Op::PushConstants, &PushConstantsCmd { offset, bytes: len });
        self.put_bytes(data);
    }

    pub fn set_depth_state(&mut self, d: DepthState) {
        self.head(Op::SetDepthState, &d);
    }

    pub fn set_raster_state(&mut self, r: RasterState) {
        self.head(Op::SetRasterState, &r);
    }

    pub fn bind_vertex_buffer(&mut self, buffer: BufferId, offset: i64) {
        self.head(Op::BindVertexBuffer, &VertexBufferCmd { buffer, _pad: [0; 4], offset });
    }

    pub fn bind_index_buffer(&mut self, c: IndexBufferCmd) {
        self.head(Op::BindIndexBuffer, &c);
    }

    pub fn draw(&mut self, verts: i32, insts: i32, first_vert: i32, first_inst: i32) {
        self.head(Op::Draw, &DrawCmd { verts, insts, first_vert, first_inst });
    }

    pub fn draw_indexed(&mut self, c: DrawIndexedCmd) {
        self.head(Op::DrawIndexed, &c);
    }

    pub fn draw_indexed_indirect(&mut self, c: IndirectCmd) {
        self.head(Op::DrawIndexedIndirect, &c);
    }

    pub fn draw_indirect(&mut self, commands: BufferId, offset: i64, max_draws: i32) {
        let c = IndirectCmd { commands, offset, max_draws, ..IndirectCmd::default() };
        self.head(Op::DrawIndirect, &c);
    }

    /// One draw per element of the three parallel spans; mismatched lengths are refused (poisoning) and an empty
    /// set records nothing, as `CommandList.DrawIndexedMulti` does.
    pub fn draw_indexed_multi(&mut self, counts: &[i32], first_indices: &[i32], base_vertices: &[i32]) {
        let (a, b, c) = (self.count(counts.len()), self.count(first_indices.len()), self.count(base_vertices.len()));
        if !check_multi_draw(a, b, c) {
            self.bad = true;
            return;
        }
        if a == 0 {
            return;
        }
        self.head(Op::DrawIndexedMulti, &MultiDrawCmd { draws: a });
        self.put_all(counts);
        self.put_all(first_indices);
        self.put_all(base_vertices);
    }

    pub fn draw_mesh_tasks(&mut self, x: i32) {
        self.head(Op::DrawMeshTasks, &DispatchCmd { x, y: 1, z: 1 });
    }

    pub fn dispatch(&mut self, x: i32, y: i32, z: i32) {
        self.head(Op::Dispatch, &DispatchCmd { x, y, z });
    }

    pub fn copy_image(&mut self, c: CopyImageCmd) {
        self.head(Op::CopyImage, &c);
    }

    pub fn blit_image(&mut self, c: BlitImageCmd) {
        self.head(Op::BlitImage, &c);
    }

    pub fn copy_image_to_buffer(&mut self, c: CopyToBufferCmd) {
        self.head(Op::CopyImageToBuffer, &c);
    }

    pub fn copy_buffer(&mut self, c: CopyBufferCmd) {
        self.head(Op::CopyBuffer, &c);
    }

    /// Write `src` into `buffer` at `offset`; the bytes are copied now.
    pub fn update_buffer(&mut self, buffer: BufferId, offset: i64, src: &[u8]) {
        let bytes = self.count(src.len());
        self.head(Op::UpdateBuffer, &UpdateBufferCmd { buffer, _pad: [0; 4], offset, bytes, _pad1: [0; 4] });
        self.put_bytes(src);
    }

    /// Zero `bytes` of `buffer` from `offset`; 0 bytes zeroes to the end.
    pub fn zero_buffer(&mut self, buffer: BufferId, offset: i64, bytes: i64) {
        self.head(Op::ZeroBuffer, &ZeroBufferCmd { buffer, _pad: [0; 4], offset, bytes });
    }

    /// Hand `images` over for `access` reads; an empty set records nothing, as in `CommandList.ReadImages`.
    pub fn read_images(&mut self, images: &[ImageId], access: Access) {
        if images.is_empty() {
            return;
        }
        let n = self.count(images.len());
        self.head(Op::ReadImages, &ReadImagesCmd { images: n, access: access as u8, _pad: [0; 3] });
        self.put_all(images);
    }

    pub fn clear_image(&mut self, image: ImageId) {
        self.head(Op::ClearImage, &image);
    }

    pub fn generate_mips(&mut self, image: ImageId) {
        self.head(Op::GenerateMips, &image);
    }

    pub fn clear_depth_layers(&mut self, c: ClearDepthCmd) {
        self.head(Op::ClearDepthLayers, &c);
    }

    pub fn upscale(&mut self, c: UpscaleCmd) {
        self.head(Op::Upscale, &c);
    }

    pub fn depth_of_field(&mut self, c: DofCmd) {
        self.head(Op::DepthOfField, &c);
    }

    pub fn frame_gen_prepare(&mut self, c: FrameGenCmd) {
        self.head(Op::FrameGenPrepare, &c);
    }

    /// Open a capture-tool label; the text is written with its NUL, as `CommandList.BeginLabel` writes it.
    pub fn begin_label(&mut self, text: &str) {
        let Some(with_nul) = text.len().checked_add(1) else {
            self.bad = true;
            return;
        };
        let n = self.count(with_nul);
        self.head(Op::BeginLabel, &LabelCmd { bytes: n });
        match self.reserve(with_nul) {
            Some(dst) => {
                if let Some((nul, body)) = dst.split_last_mut() {
                    body.copy_from_slice(text.as_bytes());
                    *nul = 0;
                }
            }
            None => self.bad = true,
        }
    }

    pub fn end_label(&mut self) {
        self.op(Op::EndLabel);
    }
}

// The head records are whole words or padded to them by `reserve`; nothing here depends on that beyond the pad.
const _: () = assert!(size_of::<u64>() == 8);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execute::stream::{Cmd, Reader};
    use crate::types::{ImageRegion, LoadOp, SamplerId, StoreOp};

    fn read(e: &Encoder) -> Vec<Cmd<'_>> {
        let mut r = Reader::new(e.bytes().expect("not poisoned")).expect("framed");
        let mut out = Vec::new();
        while let Some(c) = r.next().expect("decodes") {
            out.push(c);
        }
        out
    }

    #[test]
    fn every_op_round_trips_through_the_reader() {
        let mut e = Encoder::new();
        let col = ColorAttachment { image: ImageId(4), load: LoadOp::DontCare as u8, store: StoreOp::Store as u8, ..Default::default() };
        let depth = DepthAttachment { image: ImageId(9), depth: 1.0, ..Default::default() };
        let ubo = [BufferBinding { slot: 3, buffer: BufferId(2), offset: 0, bytes: 0 }];
        let smp = [ImageBinding { slot: 0, image: ImageId(5), sampler: SamplerId(1), mip: 0 }, ImageBinding { slot: 1, image: ImageId(6), ..Default::default() }];
        e.begin_render_pass(&[col], Some(depth));
        e.set_pipeline(PipelineId(7));
        e.set_viewport(Rect { x: 0, y: 0, w: 64, h: 32 });
        e.set_scissor(Rect { x: 1, y: 2, w: 3, h: 4 });
        e.set_depth_bias(1.5, 2.0);
        e.bind_set(0, &Bindings { uniforms: &ubo, sampled: &smp, ..Default::default() });
        e.bind_index_buffer(IndexBufferCmd { buffer: BufferId(3), ..Default::default() });
        e.draw(3, 1, 0, 0);
        e.draw_indexed(DrawIndexedCmd { indices: 6, insts: 1, ..Default::default() });
        e.draw_indexed_indirect(IndirectCmd { commands: BufferId(8), max_draws: 4, ..Default::default() });
        e.end_render_pass();
        e.dispatch(2, 3, 1);
        e.copy_image(CopyImageCmd { src: ImageId(1), dst: ImageId(2), from: ImageRegion::default(), to: ImageRegion::default(), w: 1, h: 1, d: 1 });
        e.blit_image(BlitImageCmd { src: ImageId(1), dst: ImageId(2), ..Default::default() });
        e.update_buffer(BufferId(2), 16, &[1, 2, 3, 4, 5]);
        e.zero_buffer(BufferId(2), 0, 0);
        e.push_constants(4, &[9; 8]);
        e.bind_vertex_buffer(BufferId(11), 64);
        e.draw_indexed_multi(&[3, 6], &[0, 3], &[0, 0]);
        e.set_depth_state(DepthState { test: 1, write: 0, compare: 0 });
        e.set_raster_state(RasterState::default());
        e.set_depth_range(1.0, 1.0);
        e.read_images(&[ImageId(5), ImageId(6), ImageId(7)], Access::StorageRead);
        e.draw_indirect(BufferId(8), 32, 2);
        e.copy_image_to_buffer(CopyToBufferCmd { src: ImageId(1), dst: BufferId(2), w: 4, h: 4, ..Default::default() });
        e.clear_image(ImageId(12));
        e.generate_mips(ImageId(13));
        e.begin_label("AO");
        e.end_label();
        e.upscale(UpscaleCmd { render_w: 10, ..Default::default() });
        e.copy_buffer(CopyBufferCmd { src: BufferId(1), dst: BufferId(2), bytes: 8, ..Default::default() });
        e.draw_mesh_tasks(5);
        e.depth_of_field(DofCmd { coc_scale: 2.0, ..Default::default() });
        e.clear_depth_layers(ClearDepthCmd { image: ImageId(3), first: 0, layers: 2, depth: 1.0 });
        e.frame_gen_prepare(FrameGenCmd { screen: ImageId(4), render_w: 9, ..Default::default() });
        e.set_viewport_shift(0.25, -0.5);
        let got = read(&e);
        assert_eq!(got.len(), 36, "every op but End");
        match got[0] {
            Cmd::BeginRenderPass { pass, colors } => {
                assert_eq!(pass.has_depth, 1);
                assert_eq!(pass.depth.image, ImageId(9));
                assert_eq!(colors, &[col]);
            }
            ref c => panic!("{c:?}"),
        }
        match got[5] {
            Cmd::BindSet { head, uniforms, storage, sampled, storage_images } => {
                assert_eq!((head.set, head.uniforms, head.sampled), (0, 1, 2));
                assert_eq!(uniforms, &ubo);
                assert!(storage.is_empty() && storage_images.is_empty());
                assert_eq!(sampled, &smp);
            }
            ref c => panic!("{c:?}"),
        }
        match got[14] {
            Cmd::UpdateBuffer { head, bytes } => {
                assert_eq!((head.buffer, head.offset, head.bytes), (BufferId(2), 16, 5));
                assert_eq!(bytes, &[1, 2, 3, 4, 5]);
            }
            ref c => panic!("{c:?}"),
        }
        match got[18] {
            Cmd::DrawIndexedMulti { counts, first_indices, base_vertices, .. } => {
                assert_eq!((counts, first_indices, base_vertices), (&[3, 6][..], &[0, 3][..], &[0, 0][..]));
            }
            ref c => panic!("{c:?}"),
        }
        match got[22] {
            Cmd::ReadImages { head, images } => {
                assert_eq!(head.access, Access::StorageRead as u8);
                assert_eq!(images, &[ImageId(5), ImageId(6), ImageId(7)]);
            }
            ref c => panic!("{c:?}"),
        }
        assert!(matches!(got[27], Cmd::BeginLabel("AO")));
        assert!(matches!(got[28], Cmd::EndLabel));
        assert!(matches!(got[31], Cmd::DrawMeshTasks(DispatchCmd { x: 5, y: 1, z: 1 })));
        assert!(matches!(got[33], Cmd::ClearDepthLayers(ClearDepthCmd { layers: 2, .. })));
        assert!(matches!(got[34], Cmd::FrameGenPrepare(FrameGenCmd { screen: ImageId(4), render_w: 9, .. })));
        assert!(matches!(got[35], Cmd::SetViewportShift(ViewportShiftCmd { x: 0.25, y: -0.5 })));
    }

    #[test]
    fn writes_the_shims_bytes_for_a_draw() {
        let mut e = Encoder::new();
        e.draw(3, 1, 0, 0);
        let mut want = alloc::vec![9u8, 0, 0, 0, 0, 0, 0, 0];
        want.extend_from_slice(bytemuck::bytes_of(&DrawCmd { verts: 3, insts: 1, first_vert: 0, first_inst: 0 }));
        assert_eq!(e.bytes().unwrap(), &want[..]);
    }

    #[test]
    fn empty_sets_record_nothing() {
        let mut e = Encoder::new();
        e.read_images(&[], Access::SampledRead);
        e.draw_indexed_multi(&[], &[], &[]);
        assert!(e.is_empty());
        assert!(!e.is_bad());
    }

    #[test]
    fn append_follows_and_a_poisoned_source_poisons() {
        let (mut a, mut b) = (Encoder::new(), Encoder::new());
        a.draw(3, 1, 0, 0);
        b.draw(6, 2, 0, 0);
        a.append(&b);
        let got: Vec<Cmd<'_>> = read(&a);
        assert_eq!(got.len(), 2);
        assert_eq!(a.len(), 2 * b.len());
        b.push_constants(2, &[0; 4]);
        a.append(&b);
        assert!(a.is_bad());
    }

    #[test]
    fn a_refused_call_poisons_until_clear() {
        let mut e = Encoder::new();
        e.draw(3, 1, 0, 0);
        e.push_constants(2, &[0; 4]);
        assert!(e.bytes().is_none());
        e.clear();
        e.draw_indexed_multi(&[1], &[0, 0], &[0]);
        assert!(e.is_bad());
        e.clear();
        e.push_constants(0, &[0; PUSH_CONSTANT_BYTES + 4]);
        assert!(e.is_bad());
        e.clear();
        assert_eq!(e.bytes(), Some(&[][..]));
    }

    #[test]
    fn clear_keeps_the_capacity_and_rewrites_padding() {
        let mut e = Encoder::new();
        e.update_buffer(BufferId(1), 0, &[0xFF; 13]);
        let cap = e.words.capacity();
        e.clear();
        e.begin_label("x");
        assert_eq!(e.words.capacity(), cap);
        let b = e.bytes().unwrap();
        // "x\0" then zero padding, not the 0xFF left from before
        assert_eq!(&b[16..24], &[b'x', 0, 0, 0, 0, 0, 0, 0]);
    }
}
