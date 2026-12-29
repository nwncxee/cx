//! Decoding the shim's command stream (`CommandList` in `managed/Rhi/CommandList.cs` writes it; invariant 1).
//!
//! The stream is a sequence of records, each an `i64` opcode word then the op's payload; every payload part (a
//! record, then each trailing array) is padded to 8 bytes (`cx_core::graphics::rhi::cmd::align8`). The framing is
//! `cx_core::graphics::rhi::decode` (Verus-specified: every span it hands out lies inside the stream, no length
//! overflows, a negative count, a bad enum byte or a label without its NUL is refused); [`Reader`] is the typed
//! layer over it: one [`Cmd`] per record, heads read with `bytemuck::pod_read_unaligned` and trailing arrays cast
//! in place with `bytemuck::try_cast_slice`. It never reads past the end, and stops at `End` or the first
//! malformed record ([`crate::Refusal::BadArg`]). The base pointer must be 8-aligned or the whole list is
//! refused.

use core::mem::size_of;

use bytemuck::{AnyBitPattern, Pod};
use cx_core::graphics::rhi::decode::{self, ArraySpan, Decoded, HEAD_SIZES};

use crate::error::Outcome;
use crate::types::{
    BindSetCmd, BlitImageCmd, BufferBinding, ClearDepthCmd, ColorAttachment, CopyBufferCmd, CopyImageCmd,
    CopyToBufferCmd, DepthBiasCmd, DepthRangeCmd, DepthState, DispatchCmd, DofCmd, DrawCmd, DrawIndexedCmd, FrameGenCmd,
    ImageBinding, ImageId, IndexBufferCmd, MultiDrawCmd, IndirectCmd, PipelineId, PushConstantsCmd, RasterState, ReadImagesCmd,
    Rect, RenderPassCmd, UpdateBufferCmd, UpscaleCmd, VertexBufferCmd, ViewportShiftCmd,
    ZeroBufferCmd,
};

// Each head type is exactly the record the decoder frames for its opcode (a drift here would read the wrong
// bytes; the decoder's table matches the shim's writer, `CommandList`).
const _: () = {
    assert!(size_of::<RenderPassCmd>() == HEAD_SIZES[1]);
    assert!(size_of::<PipelineId>() == HEAD_SIZES[3]);
    assert!(size_of::<Rect>() == HEAD_SIZES[4]);
    assert!(size_of::<Rect>() == HEAD_SIZES[5]);
    assert!(size_of::<DepthBiasCmd>() == HEAD_SIZES[6]);
    assert!(size_of::<BindSetCmd>() == HEAD_SIZES[7]);
    assert!(size_of::<IndexBufferCmd>() == HEAD_SIZES[8]);
    assert!(size_of::<DrawCmd>() == HEAD_SIZES[9]);
    assert!(size_of::<DrawIndexedCmd>() == HEAD_SIZES[10]);
    assert!(size_of::<IndirectCmd>() == HEAD_SIZES[11]);
    assert!(size_of::<DispatchCmd>() == HEAD_SIZES[12]);
    assert!(size_of::<CopyImageCmd>() == HEAD_SIZES[13]);
    assert!(size_of::<BlitImageCmd>() == HEAD_SIZES[14]);
    assert!(size_of::<UpdateBufferCmd>() == HEAD_SIZES[15]);
    assert!(size_of::<ZeroBufferCmd>() == HEAD_SIZES[16]);
    assert!(size_of::<PushConstantsCmd>() == HEAD_SIZES[17]);
    assert!(size_of::<VertexBufferCmd>() == HEAD_SIZES[18]);
    assert!(size_of::<MultiDrawCmd>() == HEAD_SIZES[19]);
    assert!(size_of::<DepthState>() == HEAD_SIZES[20]);
    assert!(size_of::<RasterState>() == HEAD_SIZES[21]);
    assert!(size_of::<DepthRangeCmd>() == HEAD_SIZES[22]);
    assert!(size_of::<ReadImagesCmd>() == HEAD_SIZES[23]);
    assert!(size_of::<IndirectCmd>() == HEAD_SIZES[24]);
    assert!(size_of::<CopyToBufferCmd>() == HEAD_SIZES[25]);
    assert!(size_of::<ImageId>() == HEAD_SIZES[26]);
    assert!(size_of::<ImageId>() == HEAD_SIZES[27]);
    assert!(size_of::<UpscaleCmd>() == HEAD_SIZES[30]);
    assert!(size_of::<CopyBufferCmd>() == HEAD_SIZES[31]);
    assert!(size_of::<DispatchCmd>() == HEAD_SIZES[32]);
    assert!(size_of::<DofCmd>() == HEAD_SIZES[33]);
    assert!(size_of::<ClearDepthCmd>() == HEAD_SIZES[34]);
    assert!(size_of::<FrameGenCmd>() == HEAD_SIZES[35]);
    assert!(size_of::<ViewportShiftCmd>() == HEAD_SIZES[36]);
    assert!(size_of::<ColorAttachment>() == decode::COLOR_ATTACHMENT_BYTES);
    assert!(size_of::<BufferBinding>() == decode::BUFFER_BINDING_BYTES);
    assert!(size_of::<ImageBinding>() == decode::IMAGE_BINDING_BYTES);
};

/// One decoded command; slices borrow the stream.
#[derive(Clone, Copy, Debug)]
pub enum Cmd<'a> {
    End,
    BeginRenderPass { pass: RenderPassCmd, colors: &'a [ColorAttachment] },
    EndRenderPass,
    SetPipeline(PipelineId),
    SetViewport(Rect),
    SetScissor(Rect),
    SetDepthBias(DepthBiasCmd),
    BindSet {
        head: BindSetCmd,
        uniforms: &'a [BufferBinding],
        storage: &'a [BufferBinding],
        sampled: &'a [ImageBinding],
        storage_images: &'a [ImageBinding],
    },
    BindIndexBuffer(IndexBufferCmd),
    Draw(DrawCmd),
    DrawIndexed(DrawIndexedCmd),
    DrawIndexedIndirect(IndirectCmd),
    Dispatch(DispatchCmd),
    CopyImage(CopyImageCmd),
    BlitImage(BlitImageCmd),
    UpdateBuffer { head: UpdateBufferCmd, bytes: &'a [u8] },
    ZeroBuffer(ZeroBufferCmd),
    PushConstants { head: PushConstantsCmd, bytes: &'a [u8] },
    BindVertexBuffer(VertexBufferCmd),
    DrawIndexedMulti { head: MultiDrawCmd, counts: &'a [i32], first_indices: &'a [i32], base_vertices: &'a [i32] },
    SetDepthState(DepthState),
    SetRasterState(RasterState),
    SetDepthRange(DepthRangeCmd),
    ReadImages { head: ReadImagesCmd, images: &'a [ImageId] },
    DrawIndirect(IndirectCmd),
    CopyImageToBuffer(CopyToBufferCmd),
    ClearImage(ImageId),
    GenerateMips(ImageId),
    /// The label without its trailing NUL; empty when it was not UTF-8.
    BeginLabel(&'a str),
    EndLabel,
    Upscale(UpscaleCmd),
    CopyBuffer(CopyBufferCmd),
    DrawMeshTasks(DispatchCmd),
    DepthOfField(DofCmd),
    ClearDepthLayers(ClearDepthCmd),
    FrameGenPrepare(FrameGenCmd),
    SetViewportShift(ViewportShiftCmd),
}

/// A cursor over one list's bytes.
pub struct Reader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) at: usize,
}

/// Is `bytes` a stream the reader accepts: an 8-aligned base and a length in whole words.
pub(crate) fn framed(bytes: &[u8]) -> bool {
    (bytes.as_ptr() as usize) % 8 == 0 && bytes.len() % 8 == 0
}

/// The head of `d` as a `T`; the decoder proved `head + head_len <= len` and the const block above ties
/// `head_len` to `size_of::<T>()`, so the slice is in range; `get` keeps it checked anyway.
fn head<T: AnyBitPattern>(bytes: &[u8], d: &Decoded) -> Outcome<T> {
    let end = d.head.checked_add(size_of::<T>()).ok_or(crate::Refusal::BadArg)?;
    let raw = bytes.get(d.head..end).ok_or(crate::Refusal::BadArg)?;
    Ok(bytemuck::pod_read_unaligned(raw))
}

/// A trailing array as a typed slice in place; `BadArg` when it is out of range, its element is not `T`'s
/// size, or it is not aligned for `T` (the base is 8-aligned and every part padded to 8, so it is).
fn array<'a, T: Pod>(bytes: &'a [u8], s: &ArraySpan) -> Outcome<&'a [T]> {
    if s.count == 0 {
        return Ok(&[]);
    }
    if s.elem != size_of::<T>() {
        return Err(crate::Refusal::BadArg);
    }
    let len = s.count.checked_mul(s.elem).ok_or(crate::Refusal::BadArg)?;
    let end = s.at.checked_add(len).ok_or(crate::Refusal::BadArg)?;
    let raw = bytes.get(s.at..end).ok_or(crate::Refusal::BadArg)?;
    bytemuck::try_cast_slice(raw).map_err(|_| crate::Refusal::BadArg)
}

/// A label array as text: its bytes up to (not including) the NUL the decoder checked, "" when not UTF-8.
fn label<'a>(bytes: &'a [u8], s: &ArraySpan) -> Outcome<&'a str> {
    let raw: &[u8] = array(bytes, s)?;
    let text = match raw.split_last() {
        Some((0, rest)) => rest,
        _ => raw,
    };
    Ok(core::str::from_utf8(text).unwrap_or(""))
}

/// The typed command `d` frames.
fn typed<'a>(bytes: &'a [u8], d: &Decoded) -> Outcome<Cmd<'a>> {
    Ok(match d.op {
        0 => Cmd::End,
        1 => Cmd::BeginRenderPass { pass: head(bytes, d)?, colors: array(bytes, &d.a0)? },
        2 => Cmd::EndRenderPass,
        3 => Cmd::SetPipeline(head(bytes, d)?),
        4 => Cmd::SetViewport(head(bytes, d)?),
        5 => Cmd::SetScissor(head(bytes, d)?),
        6 => Cmd::SetDepthBias(head(bytes, d)?),
        7 => Cmd::BindSet {
            head: head(bytes, d)?,
            uniforms: array(bytes, &d.a0)?,
            storage: array(bytes, &d.a1)?,
            sampled: array(bytes, &d.a2)?,
            storage_images: array(bytes, &d.a3)?,
        },
        8 => Cmd::BindIndexBuffer(head(bytes, d)?),
        9 => Cmd::Draw(head(bytes, d)?),
        10 => Cmd::DrawIndexed(head(bytes, d)?),
        11 => Cmd::DrawIndexedIndirect(head(bytes, d)?),
        12 => Cmd::Dispatch(head(bytes, d)?),
        13 => Cmd::CopyImage(head(bytes, d)?),
        14 => Cmd::BlitImage(head(bytes, d)?),
        15 => Cmd::UpdateBuffer { head: head(bytes, d)?, bytes: array(bytes, &d.a0)? },
        16 => Cmd::ZeroBuffer(head(bytes, d)?),
        17 => Cmd::PushConstants { head: head(bytes, d)?, bytes: array(bytes, &d.a0)? },
        18 => Cmd::BindVertexBuffer(head(bytes, d)?),
        19 => Cmd::DrawIndexedMulti {
            head: head(bytes, d)?,
            counts: array(bytes, &d.a0)?,
            first_indices: array(bytes, &d.a1)?,
            base_vertices: array(bytes, &d.a2)?,
        },
        20 => Cmd::SetDepthState(head(bytes, d)?),
        21 => Cmd::SetRasterState(head(bytes, d)?),
        22 => Cmd::SetDepthRange(head(bytes, d)?),
        23 => Cmd::ReadImages { head: head(bytes, d)?, images: array(bytes, &d.a0)? },
        24 => Cmd::DrawIndirect(head(bytes, d)?),
        25 => Cmd::CopyImageToBuffer(head(bytes, d)?),
        26 => Cmd::ClearImage(head(bytes, d)?),
        27 => Cmd::GenerateMips(head(bytes, d)?),
        28 => Cmd::BeginLabel(label(bytes, &d.a0)?),
        29 => Cmd::EndLabel,
        30 => Cmd::Upscale(head(bytes, d)?),
        31 => Cmd::CopyBuffer(head(bytes, d)?),
        32 => Cmd::DrawMeshTasks(head(bytes, d)?),
        33 => Cmd::DepthOfField(head(bytes, d)?),
        34 => Cmd::ClearDepthLayers(head(bytes, d)?),
        35 => Cmd::FrameGenPrepare(head(bytes, d)?),
        36 => Cmd::SetViewportShift(head(bytes, d)?),
        _ => return Err(crate::Refusal::BadArg),
    })
}

/// The length of `bytes`' commands before their `End` record (all of them when there is none), every
/// record checked on the way: `Err` names the first malformed one. A held list appends this much, so the
/// lists after it are not cut off by its end marker.
pub(crate) fn body_len(bytes: &[u8]) -> Result<usize, decode::Refused> {
    let mut at = 0;
    while at < bytes.len() {
        let d = decode::decode_at(bytes, at)?;
        if d.op == decode::OP_END {
            return Ok(at);
        }
        at = d.next;
    }
    Ok(at)
}

impl<'a> Reader<'a> {
    /// A reader over `bytes`; `BadArg` when the base is not 8-aligned or the length not a multiple of 8.
    pub fn new(bytes: &'a [u8]) -> Outcome<Self> {
        if !framed(bytes) {
            return Err(crate::Refusal::BadArg);
        }
        Ok(Self { bytes, at: 0 })
    }

    /// The next command, `Ok(None)` at the end of the bytes or after `End`, `Err(BadArg)` on a malformed
    /// record (the reader then stays at that record).
    pub fn next(&mut self) -> Outcome<Option<Cmd<'a>>> {
        if self.at >= self.bytes.len() {
            return Ok(None);
        }
        let d = decode::decode_at(self.bytes, self.at).map_err(|_| crate::Refusal::BadArg)?;
        let cmd = typed(self.bytes, &d)?;
        if matches!(cmd, Cmd::End) {
            // stays at the end marker: every later call answers None too
            self.at = self.bytes.len();
            return Ok(None);
        }
        self.at = d.next;
        Ok(Some(cmd))
    }

    /// The byte offset of the next record (for refusal messages).
    pub fn offset(&self) -> usize {
        self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A word buffer (8-aligned) holding `parts`, each padded to 8.
    fn stream(parts: &[&[u8]]) -> Vec<u64> {
        let mut bytes = Vec::new();
        for p in parts {
            bytes.extend_from_slice(p);
            while bytes.len() % 8 != 0 {
                bytes.push(0);
            }
        }
        let mut words = alloc::vec![0u64; bytes.len() / 8];
        bytemuck::cast_slice_mut::<u64, u8>(&mut words).copy_from_slice(&bytes);
        words
    }

    fn op(o: i64) -> [u8; 8] {
        o.to_le_bytes()
    }

    #[test]
    fn reads_draw_then_end() {
        let draw = DrawCmd { verts: 3, insts: 1, first_vert: 0, first_inst: 0 };
        let w = stream(&[&op(9), bytemuck::bytes_of(&draw), &op(0), &op(9), bytemuck::bytes_of(&draw)]);
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        match r.next().unwrap() {
            Some(Cmd::Draw(d)) => assert_eq!(d.verts, 3),
            other => panic!("{other:?}"),
        }
        assert!(r.next().unwrap().is_none());
        assert!(r.next().unwrap().is_none());
    }

    #[test]
    fn reads_a_label_without_its_nul() {
        let text = b"shadow\0";
        let w = stream(&[&op(28), &(text.len() as i32).to_le_bytes(), text]);
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        match r.next().unwrap() {
            Some(Cmd::BeginLabel(s)) => assert_eq!(s, "shadow"),
            other => panic!("{other:?}"),
        }
        assert!(r.next().unwrap().is_none());
    }

    #[test]
    fn refuses_a_truncated_record_and_stays() {
        let w = stream(&[&op(9)]);
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        assert_eq!(r.next().unwrap_err(), crate::Refusal::BadArg);
        assert_eq!(r.offset(), 0);
    }

    #[test]
    fn refuses_an_unknown_opcode() {
        let w = stream(&[&op(99)]);
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        assert!(r.next().is_err());
    }

    #[test]
    fn refuses_a_misaligned_or_ragged_base() {
        let w = stream(&[&op(2), &op(0)]);
        let bytes: &[u8] = bytemuck::cast_slice(&w);
        assert!(Reader::new(&bytes[1..9]).is_err());
        assert!(Reader::new(&bytes[..12]).is_err());
        assert!(Reader::new(&bytes[..0]).is_ok());
    }

    #[test]
    fn body_len_stops_before_end() {
        let w = stream(&[&op(2), &op(0), &op(2)]);
        assert_eq!(body_len(bytemuck::cast_slice(&w)).unwrap(), 8);
        let w = stream(&[&op(2), &op(29)]);
        assert_eq!(body_len(bytemuck::cast_slice(&w)).unwrap(), 16);
    }

    #[test]
    fn body_len_names_the_first_malformed_record() {
        let w = stream(&[&op(2), &op(99)]);
        assert_eq!(body_len(bytemuck::cast_slice(&w)).unwrap_err().at, 8);
        // nothing past the end marker is read
        let w = stream(&[&op(2), &op(0), &op(99)]);
        assert_eq!(body_len(bytemuck::cast_slice(&w)).unwrap(), 8);
    }

    #[test]
    fn reads_multi_draw_arrays() {
        let n = 2i32;
        let w = stream(&[
            &op(19),
            &n.to_le_bytes(),
            bytemuck::cast_slice(&[3i32, 6]),
            bytemuck::cast_slice(&[0i32, 3]),
            bytemuck::cast_slice(&[0i32, 0]),
        ]);
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        match r.next().unwrap() {
            Some(Cmd::DrawIndexedMulti { counts, first_indices, .. }) => {
                assert_eq!(counts, &[3, 6]);
                assert_eq!(first_indices, &[0, 3]);
            }
            other => panic!("{other:?}"),
        }
    }
}
