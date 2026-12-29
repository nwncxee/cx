//! Verus-verified RHI command-stream decoder.
//!
//! A `CommandList` (`managed/Rhi/CommandList.cs`) records each command as an `i64` opcode word, the
//! command's fixed record, then its trailing arrays, every piece padded to 8 bytes. The device reads
//! that stream straight out of the arena, so a corrupt or truncated stream must be refused before a
//! byte past its end is read. This module frames one command at a time, and a whole stream:
//! - every read lies inside `bytes`, and a refusal never reads past `len`
//! - each record and each trailing array starts on an 8-byte boundary
//! - an array's byte length is `count * elem`, refused before it can wrap
//! - all 37 opcodes are named, and any other opcode word is refused
//! - enum bytes (load/store ops, index type, filter, compare, cull, access) are range-checked, so the
//!   typed layer above never transmutes a byte no variant has
//!
//! The decoder knows offsets and sizes only; `cx_vk::execute::stream` maps a [`Decoded`] onto its
//! typed records and asserts at compile time that its record sizes equal the [`HEAD_SIZES`] table.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::cmd::{align8, MAX_ARENA_BYTES};

/// Opcodes there are (`VkNative.OpCount` in `managed/Graphics/Vulkan/VkNative.cs` mirrors it).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_COUNT: u8 = 37;

/// The stream's end marker; reading stops at it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_END: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_BEGIN_RENDER_PASS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_BIND_SET: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_BIND_INDEX_BUFFER: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_BLIT_IMAGE: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_UPDATE_BUFFER: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_PUSH_CONSTANTS: u8 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_DRAW_INDEXED_MULTI: u8 = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_SET_DEPTH_STATE: u8 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_SET_RASTER_STATE: u8 = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_READ_IMAGES: u8 = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_BEGIN_LABEL: u8 = 28;

/// Each opcode's fixed record size in bytes, before its padding to 8 (indexed by opcode).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const HEAD_SIZES: [usize; 37] = [
    0,  // End
    28, // BeginRenderPass: RenderPassCmd, then ColorAttachment[colors]
    0,  // EndRenderPass
    4,  // SetPipeline: PipelineId
    16, // SetViewport: Rect
    16, // SetScissor: Rect
    8,  // SetDepthBias: DepthBiasCmd
    20, // BindSet: BindSetCmd, then 4 binding arrays
    16, // BindIndexBuffer: IndexBufferCmd
    16, // Draw: DrawCmd
    20, // DrawIndexed: DrawIndexedCmd
    32, // DrawIndexedIndirect: IndirectCmd
    12, // Dispatch: DispatchCmd
    52, // CopyImage: CopyImageCmd
    44, // BlitImage: BlitImageCmd
    24, // UpdateBuffer: UpdateBufferCmd, then u8[bytes]
    24, // ZeroBuffer: ZeroBufferCmd
    8,  // PushConstants: PushConstantsCmd, then u8[bytes]
    16, // BindVertexBuffer: VertexBufferCmd
    4,  // DrawIndexedMulti: MultiDrawCmd, then 3 x i32[draws]
    3,  // SetDepthState: DepthState
    4,  // SetRasterState: RasterState
    8,  // SetDepthRange: DepthRangeCmd
    8,  // ReadImages: ReadImagesCmd, then ImageId[images]
    32, // DrawIndirect: IndirectCmd
    40, // CopyImageToBuffer: CopyToBufferCmd
    4,  // ClearImage: ImageId
    4,  // GenerateMips: ImageId
    4,  // BeginLabel: LabelCmd, then u8[bytes] ending in NUL
    0,  // EndLabel
    68, // Upscale: UpscaleCmd
    40, // CopyBuffer: CopyBufferCmd
    12, // DrawMeshTasks: DispatchCmd
    48, // DepthOfField: DofCmd
    16, // ClearDepthLayers: ClearDepthCmd
    40, // FrameGenPrepare: FrameGenCmd
    8,  // SetViewportShift: ViewportShiftCmd
];

/// A `ColorAttachment` element of `BeginRenderPass`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLOR_ATTACHMENT_BYTES: usize = 32;
/// A `BufferBinding` element of `BindSet`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUFFER_BINDING_BYTES: usize = 24;
/// An `ImageBinding` element of `BindSet`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_BINDING_BYTES: usize = 16;

/// Refusal reasons.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_TRUNCATED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_BAD_OP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_BAD_COUNT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_BAD_ENUM: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_BAD_LABEL: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHY_MISALIGNED: u8 = 6;

/// `op` when the opcode word itself was unreadable or unknown.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OP_UNKNOWN: u8 = 255;

/// One trailing array: `count` elements of `elem` bytes starting at byte `at` of the stream.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ArraySpan {
    pub at: usize,
    pub count: usize,
    pub elem: usize,
}

/// One framed command. `head` is its fixed record's offset (`head_len` bytes), `a0`..`a3` its
/// trailing arrays in stream order (`arrays` of them used), `next` the next command's offset.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Decoded {
    pub op: u8,
    pub at: usize,
    pub head: usize,
    pub head_len: usize,
    pub arrays: usize,
    pub a0: ArraySpan,
    pub a1: ArraySpan,
    pub a2: ArraySpan,
    pub a3: ArraySpan,
    pub next: usize,
}

/// Why and where a stream was refused; `op` is [`OP_UNKNOWN`] when the opcode word was bad.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Refused {
    pub at: usize,
    pub op: u8,
    pub why: u8,
}

/// A whole stream's framing: `commands` commands tile `[0, end)` exactly.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Walk {
    pub commands: usize,
    pub end: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExArraySpan(ArraySpan);

    #[verifier::external_type_specification]
    pub struct ExDecoded(Decoded);

    #[verifier::external_type_specification]
    pub struct ExRefused(Refused);

    #[verifier::external_type_specification]
    pub struct ExWalk(Walk);

    /// An array lies on an 8-byte boundary inside `[lo, hi)`.
    pub open spec fn span_ok(s: ArraySpan, lo: int, hi: int) -> bool {
        lo <= s.at as int
            && s.at % 8 == 0
            && (s.at as int) + (s.count as int) * (s.elem as int) <= hi
    }

    /// A framed command read only `[at, next)` of a `len`-byte stream.
    pub open spec fn decoded_wf(d: Decoded, at: usize, len: usize) -> bool {
        d.op < OP_COUNT
            && d.at == at
            && at <= d.next && d.next <= len
            && d.next % 8 == 0
            && d.arrays <= 4
            && (at < len ==> (d.head == at + 8 && d.head + d.head_len <= d.next && d.next > at))
            && (at == len ==> (d.op == OP_END && d.next == at))
            && span_ok(d.a0, d.head + d.head_len, d.next as int)
            && span_ok(d.a1, d.head + d.head_len, d.next as int)
            && span_ok(d.a2, d.head + d.head_len, d.next as int)
            && span_ok(d.a3, d.head + d.head_len, d.next as int)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.at == at && r.count == 0 && r.elem == 1,
))]
const fn empty_span(at: usize) -> ArraySpan {
    ArraySpan { at, count: 0, elem: 1 }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.at == at && r.op == op && r.why == why,
))]
const fn refused(at: usize, op: u8, why: u8) -> Refused {
    Refused { at, op, why }
}

/// Advance `at` past `bytes` padded to 8, or `None` if that runs past `total`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            (at as int) + (bytes as int) <= r.unwrap() as int
                && r.unwrap() <= total
                && (at % 8 == 0 ==> r.unwrap() % 8 == 0)
        ),
))]
fn step(at: usize, bytes: usize, total: usize) -> Option<usize> {
    if at > total || bytes > total - at {
        return None;
    }
    let padded = match align8(bytes) {
        Some(v) => v,
        None => return None,
    };
    if padded > total - at {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(at % 8 == 0 ==> (at + padded) % 8 == 0) by (nonlinear_arith)
            requires padded % 8 == 0;
    }
    Some(at + padded)
}

/// The little-endian `i32` at byte `o`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        (o as int) + 4 <= bytes.len() as int,
))]
fn rd_i32(bytes: &[u8], o: usize) -> i32 {
    let v: u32 = (bytes[o] as u32)
        | ((bytes[o + 1] as u32) << 8)
        | ((bytes[o + 2] as u32) << 16)
        | ((bytes[o + 3] as u32) << 24);
    v as i32
}

/// The opcode the `i64` word at `at` names, or `None` for a word outside `0..OP_COUNT`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        (at as int) + 8 <= bytes.len() as int,
    ensures
        r.is_some() ==> r.unwrap() < OP_COUNT,
))]
fn op_word(bytes: &[u8], at: usize) -> Option<u8> {
    let lo = bytes[at];
    if lo >= OP_COUNT {
        return None;
    }
    if bytes[at + 1] != 0
        || bytes[at + 2] != 0
        || bytes[at + 3] != 0
        || bytes[at + 4] != 0
        || bytes[at + 5] != 0
        || bytes[at + 6] != 0
        || bytes[at + 7] != 0
    {
        return None;
    }
    Some(lo)
}

/// Frame the fixed record of `op` at `head` (`size` bytes), with no arrays yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at % 8 == 0,
        (at as int) + 8 == head as int,
        head <= bytes.len(),
        op < OP_COUNT,
    ensures
        r.is_ok() ==> (
            decoded_wf(r.unwrap(), at, bytes.len())
                && r.unwrap().op == op
                && r.unwrap().head == head
                && r.unwrap().head_len == size
                && r.unwrap().arrays == 0
        ),
))]
fn fixed(bytes: &[u8], at: usize, head: usize, op: u8, size: usize) -> Result<Decoded, Refused> {
    let next = match step(head, size, bytes.len()) {
        Some(v) => v,
        None => return Err(refused(at, op, WHY_TRUNCATED)),
    };
    Ok(Decoded {
        op,
        at,
        head,
        head_len: size,
        arrays: 0,
        a0: empty_span(next),
        a1: empty_span(next),
        a2: empty_span(next),
        a3: empty_span(next),
        next,
    })
}

/// Check the enum byte at `off` inside `d`'s record is below `limit`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        decoded_wf(d, d.at, bytes.len()),
        d.at < bytes.len(),
        off < d.head_len,
    ensures
        r.is_ok() ==> r.unwrap() == d,
))]
fn enum_byte(bytes: &[u8], d: Decoded, off: usize, limit: u8) -> Result<Decoded, Refused> {
    if bytes[d.head + off] >= limit {
        return Err(refused(d.at, d.op, WHY_BAD_ENUM));
    }
    Ok(d)
}

/// Append the trailing array whose `i32` count sits at `count_off` in `d`'s record.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        decoded_wf(d, d.at, bytes.len()),
        d.at < bytes.len(),
        d.arrays < 4,
        count_off + 4 <= d.head_len,
        0 < elem && elem <= 64,
    ensures
        r.is_ok() ==> (
            decoded_wf(r.unwrap(), d.at, bytes.len())
                && r.unwrap().op == d.op
                && r.unwrap().head == d.head
                && r.unwrap().head_len == d.head_len
                && r.unwrap().arrays == d.arrays + 1
                && d.next <= r.unwrap().next
                && (d.arrays == 0 ==> r.unwrap().a0.elem == elem)
        ),
))]
fn with_array(bytes: &[u8], d: Decoded, count_off: usize, elem: usize) -> Result<Decoded, Refused> {
    let raw = rd_i32(bytes, d.head + count_off);
    if raw < 0 {
        return Err(refused(d.at, d.op, WHY_BAD_COUNT));
    }
    let count = raw as usize;
    if count > MAX_ARENA_BYTES / elem {
        return Err(refused(d.at, d.op, WHY_BAD_COUNT));
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((count as int) * (elem as int) <= MAX_ARENA_BYTES as int) by (nonlinear_arith)
            requires count <= MAX_ARENA_BYTES / elem, elem > 0;
    }
    let total = count * elem;
    let next = match step(d.next, total, bytes.len()) {
        Some(v) => v,
        None => return Err(refused(d.at, d.op, WHY_TRUNCATED)),
    };
    let span = ArraySpan { at: d.next, count, elem };
    let mut out = d;
    out.next = next;
    if d.arrays == 0 {
        out.a0 = span;
    } else if d.arrays == 1 {
        out.a1 = span;
    } else if d.arrays == 2 {
        out.a2 = span;
    } else {
        out.a3 = span;
    }
    out.arrays = d.arrays + 1;
    Ok(out)
}

/// Frame the command at byte `at`: its record and arrays, or a refusal. At `at == len` it yields
/// an `End` that does not advance.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= bytes.len(),
    ensures
        r.is_ok() ==> at % 8 == 0 && decoded_wf(r.unwrap(), at, bytes.len()),
))]
pub fn decode_at(bytes: &[u8], at: usize) -> Result<Decoded, Refused> {
    if at % 8 != 0 {
        return Err(refused(at, OP_UNKNOWN, WHY_MISALIGNED));
    }
    let len = bytes.len();
    if at == len {
        return Ok(Decoded {
            op: OP_END,
            at,
            head: at,
            head_len: 0,
            arrays: 0,
            a0: empty_span(at),
            a1: empty_span(at),
            a2: empty_span(at),
            a3: empty_span(at),
            next: at,
        });
    }
    if len - at < 8 {
        return Err(refused(at, OP_UNKNOWN, WHY_TRUNCATED));
    }
    let head = at + 8;
    let op = match op_word(bytes, at) {
        Some(v) => v,
        None => return Err(refused(at, OP_UNKNOWN, WHY_BAD_OP)),
    };
    let size = head_size(op);
    let d = match fixed(bytes, at, head, op, size) {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    if op == OP_BEGIN_RENDER_PASS {
        return render_pass(bytes, d);
    }
    if op == OP_BIND_SET {
        let d = match with_array(bytes, d, 4, BUFFER_BINDING_BYTES) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let d = match with_array(bytes, d, 8, BUFFER_BINDING_BYTES) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let d = match with_array(bytes, d, 12, IMAGE_BINDING_BYTES) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        return with_array(bytes, d, 16, IMAGE_BINDING_BYTES);
    }
    if op == OP_BIND_INDEX_BUFFER {
        return enum_byte(bytes, d, 4, 2);
    }
    if op == OP_BLIT_IMAGE {
        return enum_byte(bytes, d, 40, 2);
    }
    if op == OP_UPDATE_BUFFER {
        return with_array(bytes, d, 16, 1);
    }
    if op == OP_PUSH_CONSTANTS {
        return with_array(bytes, d, 4, 1);
    }
    if op == OP_DRAW_INDEXED_MULTI {
        let d = match with_array(bytes, d, 0, 4) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let d = match with_array(bytes, d, 0, 4) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        return with_array(bytes, d, 0, 4);
    }
    if op == OP_SET_DEPTH_STATE {
        return enum_byte(bytes, d, 2, 5);
    }
    if op == OP_SET_RASTER_STATE {
        return enum_byte(bytes, d, 0, 3);
    }
    if op == OP_READ_IMAGES {
        let d = match enum_byte(bytes, d, 4, 13) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        return with_array(bytes, d, 0, 4);
    }
    if op == OP_BEGIN_LABEL {
        return label(bytes, d);
    }
    Ok(d)
}

/// [`HEAD_SIZES`] for a valid opcode, bounded so callers can prove offsets into the record.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        op < OP_COUNT,
    ensures
        r <= 68,
        op == OP_BEGIN_RENDER_PASS ==> r == 28,
        op == OP_BIND_SET ==> r == 20,
        op == OP_BIND_INDEX_BUFFER ==> r == 16,
        op == OP_BLIT_IMAGE ==> r == 44,
        op == OP_UPDATE_BUFFER ==> r == 24,
        op == OP_PUSH_CONSTANTS ==> r == 8,
        op == OP_DRAW_INDEXED_MULTI ==> r == 4,
        op == OP_SET_DEPTH_STATE ==> r == 3,
        op == OP_SET_RASTER_STATE ==> r == 4,
        op == OP_READ_IMAGES ==> r == 8,
        op == OP_BEGIN_LABEL ==> r == 4,
))]
fn head_size(op: u8) -> usize {
    match op {
        0 => 0,
        1 => 28,
        2 => 0,
        3 => 4,
        4 => 16,
        5 => 16,
        6 => 8,
        7 => 20,
        8 => 16,
        9 => 16,
        10 => 20,
        11 => 32,
        12 => 12,
        13 => 52,
        14 => 44,
        15 => 24,
        16 => 24,
        17 => 8,
        18 => 16,
        19 => 4,
        20 => 3,
        21 => 4,
        22 => 8,
        23 => 8,
        24 => 32,
        25 => 40,
        26 => 4,
        27 => 4,
        28 => 4,
        29 => 0,
        30 => 68,
        31 => 40,
        32 => 12,
        33 => 48,
        34 => 16,
        35 => 40,
        _ => 8,
    }
}

/// `BeginRenderPass`: the depth attachment's load/store bytes, then each colour attachment's.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        decoded_wf(d, d.at, bytes.len()),
        d.at < bytes.len(),
        d.arrays == 0,
        d.head_len == 28,
    ensures
        r.is_ok() ==> decoded_wf(r.unwrap(), d.at, bytes.len()),
))]
fn render_pass(bytes: &[u8], d: Decoded) -> Result<Decoded, Refused> {
    // DepthAttachment sits at record byte 8; its load and store bytes at 8+12 and 8+13.
    let d = match enum_byte(bytes, d, 20, 3) {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    let d = match enum_byte(bytes, d, 21, 2) {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    let d = match with_array(bytes, d, 0, COLOR_ATTACHMENT_BYTES) {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    let s = d.a0;
    let mut i: usize = 0;
    let mut p: usize = s.at;
    while i < s.count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                decoded_wf(d, d.at, bytes.len()),
                s == d.a0,
                s.elem == COLOR_ATTACHMENT_BYTES,
                i <= s.count,
                (p as int) == (s.at as int) + 32 * (i as int),
                (s.at as int) + 32 * (s.count as int) <= bytes.len() as int,
            ]);
            verus_builtin::decreases(s.count - i);
        });
        // ColorAttachment: load at byte 12, store at byte 13.
        if bytes[p + 12] >= 3 || bytes[p + 13] >= 2 {
            return Err(refused(d.at, d.op, WHY_BAD_ENUM));
        }
        i += 1;
        p += COLOR_ATTACHMENT_BYTES;
    }
    Ok(d)
}

/// `BeginLabel`: at least the NUL, and the name ends in it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        decoded_wf(d, d.at, bytes.len()),
        d.at < bytes.len(),
        d.arrays == 0,
        d.head_len == 4,
    ensures
        r.is_ok() ==> (decoded_wf(r.unwrap(), d.at, bytes.len()) && r.unwrap().a0.count >= 1),
))]
fn label(bytes: &[u8], d: Decoded) -> Result<Decoded, Refused> {
    let d = match with_array(bytes, d, 0, 1) {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    let s = d.a0;
    if s.count == 0 {
        return Err(refused(d.at, d.op, WHY_BAD_LABEL));
    }
    if bytes[s.at + s.count - 1] != 0 {
        return Err(refused(d.at, d.op, WHY_BAD_LABEL));
    }
    Ok(d)
}

/// Frame a whole stream: the commands before its `End` word (or its end) tile `[0, end)` with no
/// gap, or the first malformed one is refused.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_ok() ==> (r.unwrap().end <= bytes.len() && r.unwrap().end % 8 == 0),
))]
pub fn validate(bytes: &[u8]) -> Result<Walk, Refused> {
    let mut at: usize = 0;
    let mut commands: usize = 0;
    loop {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= bytes.len(),
                at % 8 == 0,
                commands <= at,
            ]);
            verus_builtin::decreases(bytes.len() - at);
        });
        let d = match decode_at(bytes, at) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        if d.op == OP_END {
            return Ok(Walk { commands, end: d.next });
        }
        commands += 1;
        at = d.next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// An 8-aligned builder mirroring `CommandList.Put`: each piece padded to 8.
    struct Stream {
        bytes: Vec<u8>,
    }

    impl Stream {
        fn new() -> Self {
            Self { bytes: Vec::new() }
        }

        fn put(&mut self, piece: &[u8]) -> &mut Self {
            self.bytes.extend_from_slice(piece);
            while self.bytes.len() % 8 != 0 {
                self.bytes.push(0);
            }
            self
        }

        fn op(&mut self, op: u8) -> &mut Self {
            self.put(&(op as i64).to_le_bytes())
        }

        fn rec(&mut self, size: usize, fill: &[(usize, &[u8])]) -> &mut Self {
            let mut r = alloc::vec![0u8; size];
            for (at, v) in fill {
                r[*at..*at + v.len()].copy_from_slice(v);
            }
            self.put(&r)
        }
    }

    fn i32b(v: i32) -> [u8; 4] {
        v.to_le_bytes()
    }

    #[test]
    fn every_opcode_frames_with_empty_arrays() {
        for op in 1..OP_COUNT {
            let mut s = Stream::new();
            s.op(op);
            let size = HEAD_SIZES[op as usize];
            s.rec(size, &[]);
            if op == OP_BEGIN_LABEL {
                // the NUL every label carries
                s.bytes.truncate(8);
                s.rec(4, &[(0, &i32b(1))]).put(&[0]);
            }
            let d = decode_at(&s.bytes, 0).unwrap();
            assert_eq!(d.op, op);
            assert_eq!(d.head, 8);
            assert_eq!(d.head_len, size);
            assert_eq!(d.next, s.bytes.len(), "op {op}");
            let w = validate(&s.bytes).unwrap();
            assert_eq!(w.commands, 1);
            assert_eq!(w.end, s.bytes.len());
        }
    }

    #[test]
    fn head_sizes_table_matches_function() {
        for op in 0..OP_COUNT {
            assert_eq!(HEAD_SIZES[op as usize], head_size(op));
        }
    }

    #[test]
    fn end_word_and_end_of_bytes_stop() {
        let mut s = Stream::new();
        s.op(9).rec(16, &[]).op(OP_END).op(9).rec(16, &[]);
        let w = validate(&s.bytes).unwrap();
        assert_eq!(w.commands, 1);
        assert_eq!(w.end, 32);
        let empty: [u8; 0] = [];
        assert_eq!(validate(&empty).unwrap(), Walk { commands: 0, end: 0 });
    }

    #[test]
    fn bind_set_arrays_are_padded_separately() {
        let mut s = Stream::new();
        s.op(OP_BIND_SET)
            .rec(20, &[(4, &i32b(1)), (8, &i32b(2)), (12, &i32b(1)), (16, &i32b(0))])
            .put(&[1u8; 24])
            .put(&[2u8; 48])
            .put(&[3u8; 16]);
        let d = decode_at(&s.bytes, 0).unwrap();
        assert_eq!(d.arrays, 4);
        assert_eq!((d.a0.at, d.a0.count, d.a0.elem), (32, 1, 24));
        assert_eq!((d.a1.at, d.a1.count, d.a1.elem), (56, 2, 24));
        assert_eq!((d.a2.at, d.a2.count, d.a2.elem), (104, 1, 16));
        assert_eq!(d.a3.count, 0);
        assert_eq!(d.next, s.bytes.len());
    }

    #[test]
    fn multi_draw_reads_three_spans() {
        let mut s = Stream::new();
        s.op(OP_DRAW_INDEXED_MULTI)
            .rec(4, &[(0, &i32b(3))])
            .put(&[0u8; 12])
            .put(&[0u8; 12])
            .put(&[0u8; 12]);
        let d = decode_at(&s.bytes, 0).unwrap();
        assert_eq!(d.arrays, 3);
        assert_eq!((d.a0.at, d.a1.at, d.a2.at), (16, 32, 48));
        assert_eq!(d.next, 64);
    }

    #[test]
    fn label_needs_its_nul() {
        let mut s = Stream::new();
        s.op(OP_BEGIN_LABEL).rec(4, &[(0, &i32b(4))]).put(b"abc\0");
        assert!(decode_at(&s.bytes, 0).is_ok());
        let mut s = Stream::new();
        s.op(OP_BEGIN_LABEL).rec(4, &[(0, &i32b(3))]).put(b"abc");
        assert_eq!(decode_at(&s.bytes, 0).unwrap_err().why, WHY_BAD_LABEL);
        let mut s = Stream::new();
        s.op(OP_BEGIN_LABEL).rec(4, &[(0, &i32b(0))]);
        assert_eq!(decode_at(&s.bytes, 0).unwrap_err().why, WHY_BAD_LABEL);
    }

    #[test]
    fn truncated_records_are_refused() {
        let mut s = Stream::new();
        s.op(13).rec(52, &[]);
        for cut in 1..s.bytes.len() {
            let r = decode_at(&s.bytes[..cut], 0);
            assert_eq!(r.unwrap_err().why, WHY_TRUNCATED, "cut {cut}");
        }
    }

    #[test]
    fn misaligned_offsets_are_refused() {
        let mut s = Stream::new();
        s.op(9).rec(16, &[]);
        for at in 1..8 {
            assert_eq!(decode_at(&s.bytes, at).unwrap_err().why, WHY_MISALIGNED);
        }
    }

    #[test]
    fn bad_opcodes_are_refused() {
        for word in [i64::from(OP_COUNT), 255, 256, -1, i64::MIN, i64::MAX, 1 << 32] {
            let mut s = Stream::new();
            s.put(&word.to_le_bytes()).put(&[0u8; 64]);
            let e = decode_at(&s.bytes, 0).unwrap_err();
            assert_eq!(e.why, WHY_BAD_OP, "word {word}");
            assert_eq!(e.op, OP_UNKNOWN);
        }
    }

    #[test]
    fn negative_and_overflowing_counts_are_refused() {
        for count in [-1, i32::MIN, i32::MAX] {
            let mut s = Stream::new();
            s.op(OP_READ_IMAGES).rec(8, &[(0, &i32b(count))]);
            let e = decode_at(&s.bytes, 0).unwrap_err();
            assert!(e.why == WHY_BAD_COUNT || e.why == WHY_TRUNCATED, "count {count}");
        }
        let mut s = Stream::new();
        s.op(OP_BEGIN_RENDER_PASS).rec(28, &[(0, &i32b(i32::MAX))]);
        assert_eq!(decode_at(&s.bytes, 0).unwrap_err().why, WHY_BAD_COUNT);
    }

    #[test]
    fn enum_bytes_are_range_checked() {
        let cases: [(u8, usize, usize, u8); 7] = [
            (OP_BIND_INDEX_BUFFER, 16, 4, 2),
            (OP_BLIT_IMAGE, 44, 40, 2),
            (OP_SET_DEPTH_STATE, 3, 2, 5),
            (OP_SET_RASTER_STATE, 4, 0, 3),
            (OP_READ_IMAGES, 8, 4, 13),
            (OP_BEGIN_RENDER_PASS, 28, 20, 3),
            (OP_BEGIN_RENDER_PASS, 28, 21, 2),
        ];
        for (op, size, off, limit) in cases {
            let mut s = Stream::new();
            s.op(op).rec(size, &[(off, &[limit - 1])]);
            assert!(decode_at(&s.bytes, 0).is_ok(), "op {op} ok");
            let mut s = Stream::new();
            s.op(op).rec(size, &[(off, &[limit])]);
            assert_eq!(decode_at(&s.bytes, 0).unwrap_err().why, WHY_BAD_ENUM, "op {op}");
        }
        let mut s = Stream::new();
        s.op(OP_BEGIN_RENDER_PASS).rec(28, &[(0, &i32b(2))]).rec(32, &[]).rec(32, &[(13, &[2])]);
        assert_eq!(decode_at(&s.bytes, 0).unwrap_err().why, WHY_BAD_ENUM);
    }

    /// Fuzz-style table: every prefix and every single-byte corruption of a mixed stream either
    /// frames inside the slice or is refused, and never panics.
    #[test]
    fn corrupted_streams_never_read_past_len() {
        let mut s = Stream::new();
        s.op(OP_BEGIN_RENDER_PASS).rec(28, &[(0, &i32b(1)), (4, &[1])]).rec(32, &[]);
        s.op(OP_BIND_SET).rec(20, &[(4, &i32b(1)), (12, &i32b(1))]).put(&[0u8; 24]).put(&[0u8; 16]);
        s.op(10).rec(20, &[]);
        s.op(OP_PUSH_CONSTANTS).rec(8, &[(4, &i32b(12))]).put(&[7u8; 12]);
        s.op(OP_BEGIN_LABEL).rec(4, &[(0, &i32b(3))]).put(b"hi\0");
        s.op(29).op(2).op(OP_END);
        let base = s.bytes.clone();
        assert_eq!(validate(&base).unwrap().commands, 7);
        let mut seed: u32 = 0x9E37_79B9;
        for cut in 0..=base.len() {
            let _ = validate(&base[..cut]);
        }
        for i in 0..base.len() {
            for _ in 0..8 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let mut b = base.clone();
                b[i] = seed as u8;
                match validate(&b) {
                    Ok(w) => assert!(w.end <= b.len() && w.end % 8 == 0),
                    Err(e) => assert!(e.at <= b.len()),
                }
                let mut at = 0;
                while let Ok(d) = decode_at(&b, at) {
                    assert!(d.next <= b.len());
                    for sp in [d.a0, d.a1, d.a2, d.a3] {
                        assert!(sp.count == 0 || sp.at + sp.count * sp.elem <= d.next);
                    }
                    if d.op == OP_END {
                        break;
                    }
                    at = d.next;
                }
            }
        }
    }
}
