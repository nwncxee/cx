//! Verus-verified Vulkan Synchronization2 image layout scopes, async-queue stage/access
//! sanitization, image barrier coalescing, and buffer epoch hazard machine
//! (`managed/Graphics/Vulkan/VkBackend.Barriers.cs`).

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---- VkImageLayout values (vulkan_core.h) ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_UNDEFINED: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_GENERAL: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYOUT_PRESENT_SRC_KHR: u32 = 1_000_001_002;

// ---- VkPipelineStageFlags2 values (vulkan_core.h) ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_NONE: u64 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_DRAW_INDIRECT: u64 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_VERTEX_SHADER: u64 = 0x0000_0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_GEOMETRY_SHADER: u64 = 0x0000_0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_FRAGMENT_SHADER: u64 = 0x0000_0080;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_EARLY_FRAGMENT_TESTS: u64 = 0x0000_0100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_LATE_FRAGMENT_TESTS: u64 = 0x0000_0200;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_COLOR_ATTACHMENT_OUTPUT: u64 = 0x0000_0400;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_COMPUTE_SHADER: u64 = 0x0000_0800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_ALL_TRANSFER: u64 = 0x0000_1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_HOST: u64 = 0x0000_4000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_ALL_COMMANDS: u64 = 0x0001_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_INDEX_INPUT: u64 = 0x0010_0000_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGE_VERTEX_ATTRIBUTE_INPUT: u64 = 0x0020_0000_0000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_STAGES: u64 =
    STAGE_VERTEX_SHADER | STAGE_GEOMETRY_SHADER | STAGE_FRAGMENT_SHADER | STAGE_COMPUTE_SHADER;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUFFER_STAGES: u64 =
    SHADER_STAGES | STAGE_DRAW_INDIRECT | STAGE_INDEX_INPUT | STAGE_VERTEX_ATTRIBUTE_INPUT | STAGE_ALL_TRANSFER;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ASYNC_STAGES: u64 = STAGE_COMPUTE_SHADER | STAGE_ALL_TRANSFER | STAGE_ALL_COMMANDS;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACQUIRE_STAGES: u64 = STAGE_COLOR_ATTACHMENT_OUTPUT | STAGE_ALL_TRANSFER;

// ---- VkAccessFlags2 values (vulkan_core.h) ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_NONE: u64 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_INDIRECT_COMMAND_READ: u64 = 0x0000_0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_INDEX_READ: u64 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_VERTEX_ATTRIBUTE_READ: u64 = 0x0000_0004;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_UNIFORM_READ: u64 = 0x0000_0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_SHADER_WRITE: u64 = 0x0000_0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_COLOR_ATTACHMENT_READ: u64 = 0x0000_0080;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_COLOR_ATTACHMENT_WRITE: u64 = 0x0000_0100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_DEPTH_STENCIL_ATTACHMENT_READ: u64 = 0x0000_0200;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE: u64 = 0x0000_0400;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_TRANSFER_READ: u64 = 0x0000_0800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_TRANSFER_WRITE: u64 = 0x0000_1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_HOST_READ: u64 = 0x0000_2000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_HOST_WRITE: u64 = 0x0000_4000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_MEMORY_READ: u64 = 0x0000_8000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_MEMORY_WRITE: u64 = 0x0001_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_SHADER_SAMPLED_READ: u64 = 0x0001_0000_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_SHADER_STORAGE_READ: u64 = 0x0002_0000_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACCESS_SHADER_STORAGE_WRITE: u64 = 0x0004_0000_0000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORAGE_ACCESS: u64 = ACCESS_SHADER_STORAGE_READ | ACCESS_SHADER_STORAGE_WRITE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_ACCESS: u64 =
    ACCESS_UNIFORM_READ | ACCESS_SHADER_SAMPLED_READ | ACCESS_SHADER_STORAGE_READ | ACCESS_SHADER_STORAGE_WRITE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRANSFER_ACCESS: u64 = ACCESS_TRANSFER_READ | ACCESS_TRANSFER_WRITE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUFFER_ACCESS: u64 = ACCESS_INDIRECT_COMMAND_READ
    | ACCESS_INDEX_READ
    | ACCESS_VERTEX_ATTRIBUTE_READ
    | ACCESS_UNIFORM_READ
    | ACCESS_SHADER_STORAGE_READ
    | ACCESS_SHADER_STORAGE_WRITE
    | ACCESS_TRANSFER_READ
    | ACCESS_TRANSFER_WRITE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WRITE_ACCESS: u64 = ACCESS_SHADER_WRITE
    | ACCESS_SHADER_STORAGE_WRITE
    | ACCESS_COLOR_ATTACHMENT_WRITE
    | ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE
    | ACCESS_TRANSFER_WRITE
    | ACCESS_HOST_WRITE
    | ACCESS_MEMORY_WRITE;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_FAMILY_IGNORED: u32 = u32::MAX;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REMAINING_MIPS: u32 = u32::MAX;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REMAINING_LAYERS: u32 = u32::MAX;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BATCH_EPOCH: i64 = 1_152_921_504_606_846_976;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BUF_SLOTS: usize = 1_048_576;

/// Bit flags returned by `use_buffer_checked` and `use_buffers`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const USE_FLAG_ORDERED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const USE_FLAG_HAS_PENDING: u8 = 2;

// ---- SPIR-V constants for writable storage-buffer inspection ----
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_MAGIC: u32 = 0x0723_0203;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_HEADER_WORDS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_TYPE_STRUCT: u32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_TYPE_POINTER: u32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_FUNCTION: u32 = 54;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_VARIABLE: u32 = 59;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_DECORATE: u32 = 71;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_MEMBER_DECORATE: u32 = 72;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_GROUP_DECORATE: u32 = 75;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_OP_GROUP_MEMBER_DECORATE: u32 = 76;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_DEC_BUFFER_BLOCK: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_DEC_NON_WRITABLE: u32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_DEC_BINDING: u32 = 33;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_DEC_DESCRIPTOR_SET: u32 = 34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_STORAGE_UNIFORM: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPV_STORAGE_BUFFER: u32 = 12;

#[derive(Clone, Copy, Debug)]
struct SpvKv {
    key: u32,
    val: u32,
}

#[derive(Clone, Copy, Debug)]
struct SpvVar {
    ptr_ty: u32,
    id: u32,
    storage: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageBarrierRec {
    pub image_handle: u64,
    pub src_stage: u64,
    pub src_access: u64,
    pub dst_stage: u64,
    pub dst_access: u64,
    pub old_layout: u32,
    pub new_layout: u32,
    pub src_queue_family: u32,
    pub dst_queue_family: u32,
    pub aspect_mask: u32,
    pub base_mip: u32,
    pub level_count: u32,
    pub base_layer: u32,
    pub layer_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionResult {
    pub queued: u8,
    pub acquired: u8,
    pub new_layout: u32,
    pub new_bar_batch: i64,
    pub new_bar_at: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlushSummary {
    pub has_any: u8,
    pub has_mem: u8,
    pub img_count: u32,
    pub mem_src: u64,
    pub mem_src_access: u64,
    pub mem_dst: u64,
    pub mem_dst_access: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufUseRec {
    pub slot: usize,
    pub stages: u64,
    pub writes: u64,
}

#[derive(Debug)]
pub struct BarrierBatch {
    pub img_bars: Vec<ImageBarrierRec>,
    pub batch: i64,
    pub mem_src: u64,
    pub mem_src_access: u64,
    pub mem_dst: u64,
    pub mem_dst_access: u64,
    pub epoch: i64,
    pub epoch_stages: u64,
    pub epoch_writes: u64,
    pub mesh_stages: u64,
    pub buf_epoch: Vec<i64>,
    pub buf_written: Vec<bool>,
    pub batch_uses: Vec<BufUseRec>,
    pub resync: bool,
    pub resync_async: bool,
    pub barrier_count: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExImageBarrierRec(ImageBarrierRec);

    #[verifier::external_type_specification]
    pub struct ExTransitionResult(TransitionResult);

    #[verifier::external_type_specification]
    pub struct ExFlushSummary(FlushSummary);

    #[verifier::external_type_specification]
    pub struct ExBufUseRec(BufUseRec);

    #[verifier::external_type_specification]
    pub struct ExBarrierBatch(BarrierBatch);

    #[verifier::external_type_specification]
    pub struct ExSpvKv(SpvKv);

    #[verifier::external_type_specification]
    pub struct ExSpvVar(SpvVar);

    pub open spec fn barrier_batch_has_pending(b: &BarrierBatch) -> bool {
        b.img_bars.len() > 0 || b.mem_dst != STAGE_NONE
    }

    proof fn lemma_use_flags(ordered: bool, pending: bool)
        ensures
            ({
                let o: u8 = if ordered { USE_FLAG_ORDERED } else { 0u8 };
                let p: u8 = if pending { USE_FLAG_HAS_PENDING } else { 0u8 };
                let f: u8 = o | p;
                ((f & USE_FLAG_ORDERED) != 0u8 <==> ordered)
                    && ((f & USE_FLAG_HAS_PENDING) != 0u8 <==> pending)
            }),
    {
        let o: u8 = if ordered { USE_FLAG_ORDERED } else { 0u8 };
        let p: u8 = if pending { USE_FLAG_HAS_PENDING } else { 0u8 };
        let f: u8 = o | p;
        assert(
            (o == 0u8 || o == 1u8) && (p == 0u8 || p == 2u8) && f == (o | p)
                ==> (((f & 1u8) != 0u8) == (o == 1u8) && ((f & 2u8) != 0u8) == (p == 2u8))
        ) by (bit_vector);
    }

    /// A `(stages, access)` pair is legal on a compute-only async queue:
    /// - only async stages (`COMPUTE_SHADER | ALL_TRANSFER | ALL_COMMANDS`) may be named
    /// - unless `ALL_COMMANDS` is set, every access bit must correspond to a named stage
    pub open spec fn async_pair_legal(stages: u64, access: u64) -> bool {
        (stages & !ASYNC_STAGES) == 0u64
            && ((stages & STAGE_ALL_COMMANDS) == 0u64 ==> (
                (access & !(SHADER_ACCESS | TRANSFER_ACCESS)) == 0u64
                    && ((stages & STAGE_COMPUTE_SHADER) == 0u64 ==> (access & SHADER_ACCESS) == 0u64)
                    && ((stages & STAGE_ALL_TRANSFER) == 0u64 ==> (access & TRANSFER_ACCESS) == 0u64)
            ))
    }

    pub open spec fn barrier_batch_wf(b: &BarrierBatch) -> bool {
        0 <= b.batch && b.batch <= MAX_BATCH_EPOCH
            && 0 <= b.epoch && b.epoch <= MAX_BATCH_EPOCH
            && b.buf_epoch.len() == b.buf_written.len()
            && b.buf_epoch.len() <= MAX_BUF_SLOTS
            && (b.epoch_writes & !WRITE_ACCESS) == 0u64
            && (forall|i: int| 0 <= i < b.buf_epoch.len() as int ==>
                -1 <= b.buf_epoch[i] && b.buf_epoch[i] <= b.epoch)
            && (forall|i: int| 0 <= i < b.batch_uses.len() as int ==>
                (b.batch_uses[i].slot as int) < b.buf_epoch.len() as int
                    && (b.batch_uses[i].writes & !WRITE_ACCESS) == 0u64)
    }

    proof fn lemma_to_async_bits(stages: u64, access: u64)
        ensures
            ({
                let s = stages & ASYNC_STAGES;
                let a = if (s & STAGE_ALL_COMMANDS) != 0u64 {
                    access
                } else {
                    let keep_c: u64 = if (s & STAGE_COMPUTE_SHADER) != 0u64 { SHADER_ACCESS } else { 0u64 };
                    let keep: u64 = if (s & STAGE_ALL_TRANSFER) != 0u64 { keep_c | TRANSFER_ACCESS } else { keep_c };
                    access & keep
                };
                async_pair_legal(s, a)
            }),
    {
        let s: u64 = stages & ASYNC_STAGES;
        let keep_c: u64 = if (s & STAGE_COMPUTE_SHADER) != 0u64 { SHADER_ACCESS } else { 0u64 };
        let keep: u64 = if (s & STAGE_ALL_TRANSFER) != 0u64 { keep_c | TRANSFER_ACCESS } else { keep_c };
        let a: u64 = access & keep;
        assert(
            s == (stages & ASYNC_STAGES)
                && keep_c == (if (s & STAGE_COMPUTE_SHADER) != 0u64 { SHADER_ACCESS } else { 0u64 })
                && keep == (if (s & STAGE_ALL_TRANSFER) != 0u64 { keep_c | TRANSFER_ACCESS } else { keep_c })
                && a == (access & keep)
                ==> (
                    (s & !ASYNC_STAGES) == 0u64
                        && ((s & STAGE_ALL_COMMANDS) == 0u64 ==> (
                            (a & !(SHADER_ACCESS | TRANSFER_ACCESS)) == 0u64
                                && ((s & STAGE_COMPUTE_SHADER) == 0u64 ==> (a & SHADER_ACCESS) == 0u64)
                                && ((s & STAGE_ALL_TRANSFER) == 0u64 ==> (a & TRANSFER_ACCESS) == 0u64)
                        ))
                )
        ) by (bit_vector);
    }

    proof fn lemma_write_mask_subset(a: u64)
        ensures
            ((a & WRITE_ACCESS) & !WRITE_ACCESS) == 0u64,
    {
        assert(((a & WRITE_ACCESS) & !WRITE_ACCESS) == 0u64) by (bit_vector);
    }

    proof fn lemma_write_or_closed(a: u64, b: u64)
        requires
            (a & !WRITE_ACCESS) == 0u64,
            (b & !WRITE_ACCESS) == 0u64,
        ensures
            ((a | b) & !WRITE_ACCESS) == 0u64,
    {
        assert(
            (a & !WRITE_ACCESS) == 0u64 && (b & !WRITE_ACCESS) == 0u64
                ==> ((a | b) & !WRITE_ACCESS) == 0u64
        ) by (bit_vector);
    }

    proof fn lemma_memory_write_in_write_access()
        ensures
            (ACCESS_MEMORY_WRITE & !WRITE_ACCESS) == 0u64,
    {
        assert((ACCESS_MEMORY_WRITE & !WRITE_ACCESS) == 0u64) by (bit_vector);
    }
}

/// Stages that touch an image in `layout` and the accesses they make there.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (layout == LAYOUT_UNDEFINED || layout == LAYOUT_PRESENT_SRC_KHR) ==> (r.0 == STAGE_NONE && r.1 == ACCESS_NONE),
        layout == LAYOUT_COLOR_ATTACHMENT_OPTIMAL ==> (r.0 == STAGE_COLOR_ATTACHMENT_OUTPUT && r.1 == (ACCESS_COLOR_ATTACHMENT_READ | ACCESS_COLOR_ATTACHMENT_WRITE)),
        layout == LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL ==> (r.0 == (STAGE_EARLY_FRAGMENT_TESTS | STAGE_LATE_FRAGMENT_TESTS) && r.1 == (ACCESS_DEPTH_STENCIL_ATTACHMENT_READ | ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE)),
        layout == LAYOUT_SHADER_READ_ONLY_OPTIMAL ==> (r.0 == SHADER_STAGES && r.1 == ACCESS_SHADER_SAMPLED_READ),
        layout == LAYOUT_GENERAL ==> (r.0 == SHADER_STAGES && r.1 == STORAGE_ACCESS),
        layout == LAYOUT_TRANSFER_SRC_OPTIMAL ==> (r.0 == STAGE_ALL_TRANSFER && r.1 == ACCESS_TRANSFER_READ),
        layout == LAYOUT_TRANSFER_DST_OPTIMAL ==> (r.0 == STAGE_ALL_TRANSFER && r.1 == ACCESS_TRANSFER_WRITE),
))]
pub fn layout_scope(layout: u32) -> (u64, u64) {
    match layout {
        LAYOUT_UNDEFINED | LAYOUT_PRESENT_SRC_KHR => (STAGE_NONE, ACCESS_NONE),
        LAYOUT_COLOR_ATTACHMENT_OPTIMAL => (
            STAGE_COLOR_ATTACHMENT_OUTPUT,
            ACCESS_COLOR_ATTACHMENT_READ | ACCESS_COLOR_ATTACHMENT_WRITE,
        ),
        LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL => (
            STAGE_EARLY_FRAGMENT_TESTS | STAGE_LATE_FRAGMENT_TESTS,
            ACCESS_DEPTH_STENCIL_ATTACHMENT_READ | ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE,
        ),
        LAYOUT_SHADER_READ_ONLY_OPTIMAL => (SHADER_STAGES, ACCESS_SHADER_SAMPLED_READ),
        LAYOUT_GENERAL => (SHADER_STAGES, STORAGE_ACCESS),
        LAYOUT_TRANSFER_SRC_OPTIMAL => (STAGE_ALL_TRANSFER, ACCESS_TRANSFER_READ),
        LAYOUT_TRANSFER_DST_OPTIMAL => (STAGE_ALL_TRANSFER, ACCESS_TRANSFER_WRITE),
        _ => (STAGE_ALL_COMMANDS, ACCESS_MEMORY_READ | ACCESS_MEMORY_WRITE),
    }
}

/// Add task/mesh shader stages wherever a scope names the vertex shader stage.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 == access,
        (stages & STAGE_VERTEX_SHADER) != 0u64 ==> r.0 == (stages | mesh_stages),
        (stages & STAGE_VERTEX_SHADER) == 0u64 ==> r.0 == stages,
))]
pub fn mesh_scope(stages: u64, access: u64, mesh_stages: u64) -> (u64, u64) {
    if (stages & STAGE_VERTEX_SHADER) != 0 {
        (stages | mesh_stages, access)
    } else {
        (stages, access)
    }
}

/// Cut one side of a barrier to stages and accesses legal on a compute-only async queue.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        async_pair_legal(r.0, r.1),
        r.0 == (stages & ASYNC_STAGES),
        (r.0 & STAGE_ALL_COMMANDS) != 0u64 ==> r.1 == access,
))]
pub fn to_async(stages: u64, access: u64) -> (u64, u64) {
    let s = stages & ASYNC_STAGES;
    if (s & STAGE_ALL_COMMANDS) != 0 {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_to_async_bits(stages, access);
        }
        return (s, access);
    }
    let keep_c: u64 = if (s & STAGE_COMPUTE_SHADER) != 0 {
        SHADER_ACCESS
    } else {
        ACCESS_NONE
    };
    let keep: u64 = if (s & STAGE_ALL_TRANSFER) != 0 {
        keep_c | TRANSFER_ACCESS
    } else {
        keep_c
    };
    let a = access & keep;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_to_async_bits(stages, access);
    }
    (s, a)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        barrier_batch_wf(&r),
        r.img_bars.len() == 0,
        r.batch == 0,
        r.epoch == 0,
        r.mesh_stages == mesh_stages,
))]
pub fn new_barrier_batch(mesh_stages: u64) -> BarrierBatch {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((ACCESS_NONE & !WRITE_ACCESS) == 0u64) by (bit_vector);
    }
    BarrierBatch {
        img_bars: Vec::new(),
        batch: 0,
        mem_src: STAGE_NONE,
        mem_src_access: ACCESS_NONE,
        mem_dst: STAGE_NONE,
        mem_dst_access: ACCESS_NONE,
        epoch: 0,
        epoch_stages: STAGE_NONE,
        epoch_writes: ACCESS_NONE,
        mesh_stages,
        buf_epoch: Vec::new(),
        buf_written: Vec::new(),
        batch_uses: Vec::new(),
        resync: false,
        resync_async: false,
        barrier_count: 0,
    }
}

impl BarrierBatch {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(mesh_stages: u64) -> Self {
        new_barrier_batch(mesh_stages)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            slot < MAX_BUF_SLOTS,
        ensures
            barrier_batch_wf(final(self)),
            slot < final(self).buf_epoch.len(),
            old(self).buf_epoch.len() <= final(self).buf_epoch.len(),
            final(self).epoch == old(self).epoch,
            final(self).batch == old(self).batch,
            final(self).epoch_stages == old(self).epoch_stages,
            final(self).epoch_writes == old(self).epoch_writes,
            final(self).mem_src == old(self).mem_src,
            final(self).mem_src_access == old(self).mem_src_access,
            final(self).mem_dst == old(self).mem_dst,
            final(self).mem_dst_access == old(self).mem_dst_access,
            final(self).mesh_stages == old(self).mesh_stages,
            final(self).img_bars@ == old(self).img_bars@,
            final(self).batch_uses@ == old(self).batch_uses@,
            forall|i: int| 0 <= i < old(self).buf_epoch.len() as int ==>
                final(self).buf_epoch[i] == old(self).buf_epoch[i]
                    && final(self).buf_written[i] == old(self).buf_written[i],
    ))]
    fn ensure_buf_slot(&mut self, slot: usize) {
        while self.buf_epoch.len() <= slot {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    barrier_batch_wf(self),
                    slot < MAX_BUF_SLOTS,
                    self.epoch == old(self).epoch,
                    self.batch == old(self).batch,
                    self.epoch_stages == old(self).epoch_stages,
                    self.epoch_writes == old(self).epoch_writes,
                    self.mem_src == old(self).mem_src,
                    self.mem_src_access == old(self).mem_src_access,
                    self.mem_dst == old(self).mem_dst,
                    self.mem_dst_access == old(self).mem_dst_access,
                    self.mesh_stages == old(self).mesh_stages,
                    self.img_bars@ == old(self).img_bars@,
                    self.batch_uses@ == old(self).batch_uses@,
                    old(self).buf_epoch.len() <= self.buf_epoch.len(),
                    forall|i: int| 0 <= i < old(self).buf_epoch.len() as int ==>
                        self.buf_epoch[i] == old(self).buf_epoch[i]
                            && self.buf_written[i] == old(self).buf_written[i],
                ]);
                verus_builtin::decreases((slot + 1) - self.buf_epoch.len());
            });
            self.buf_epoch.push(-1);
            self.buf_written.push(false);
        }
    }

    /// Initialize or reset a buffer slot's epoch to `-1` (never used yet, eligible for transfer-queue first fill).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            slot < MAX_BUF_SLOTS,
        ensures
            barrier_batch_wf(final(self)),
            slot < final(self).buf_epoch.len(),
            final(self).buf_epoch[slot as int] == -1,
            !final(self).buf_written[slot as int],
    ))]
    pub fn reset_buf(&mut self, slot: usize) {
        self.ensure_buf_slot(slot);
        self.buf_epoch[slot] = -1;
        self.buf_written[slot] = false;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(self),
        ensures
            slot < self.buf_epoch.len() ==> r == self.buf_epoch[slot as int],
            slot >= self.buf_epoch.len() ==> r == -1,
    ))]
    pub fn buf_epoch_of(&self, slot: usize) -> i64 {
        if slot < self.buf_epoch.len() {
            self.buf_epoch[slot]
        } else {
            -1
        }
    }

    /// Append a pre-built image barrier (used for queue-family acquire handovers and mip settlement).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(old(self)),
            old(self).img_bars.len() < i32::MAX as usize,
        ensures
            barrier_batch_wf(final(self)),
            r == old(self).img_bars.len(),
            final(self).img_bars.len() == old(self).img_bars.len() + 1,
            final(self).img_bars[r as int] == rec,
    ))]
    pub fn queue_raw(&mut self, rec: ImageBarrierRec) -> usize {
        let at = self.img_bars.len();
        self.img_bars.push(rec);
        at
    }

    /// Queue or coalesce a whole-image layout transition barrier.
    /// `old_layout` and `written` are the image's state *after* alias `Claim` has run.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(old(self)),
            old(self).img_bars.len() < i32::MAX as usize,
        ensures
            barrier_batch_wf(final(self)),
            (old_layout == to_layout && !written) ==> (
                r.queued == 0
                    && r.acquired == 0
                    && r.new_layout == old_layout
                    && r.new_bar_batch == bar_batch
                    && r.new_bar_at == bar_at
                    && final(self).img_bars@ == old(self).img_bars@
            ),
            !(old_layout == to_layout && !written) ==> (
                r.queued == 1
                    && r.acquired == (if window && old_layout == LAYOUT_UNDEFINED { 1u8 } else { 0u8 })
                    && r.new_layout == to_layout
                    && r.new_bar_batch == final(self).batch
                    && 0 <= r.new_bar_at
                    && (r.new_bar_at as usize) < final(self).img_bars.len()
                    && final(self).img_bars[r.new_bar_at as int].new_layout == to_layout
                    && (claimed ==> final(self).img_bars[r.new_bar_at as int].old_layout == LAYOUT_UNDEFINED)
                    && (!(bar_batch == old(self).batch && 0 <= bar_at && (bar_at as usize) < old(self).img_bars.len()) ==> (
                        (final(self).img_bars[r.new_bar_at as int].src_access & !WRITE_ACCESS) == 0u64
                            && (!claimed ==> final(self).img_bars[r.new_bar_at as int].old_layout == old_layout)
                    ))
            ),
    ))]
    pub fn transition_image(
        &mut self,
        image_handle: u64,
        aspect_mask: u32,
        old_layout: u32,
        to_layout: u32,
        written: bool,
        window: bool,
        claimed: bool,
        bar_batch: i64,
        bar_at: i32,
    ) -> TransitionResult {
        if old_layout == to_layout && !written {
            return TransitionResult {
                queued: 0,
                acquired: 0,
                new_layout: old_layout,
                new_bar_batch: bar_batch,
                new_bar_at: bar_at,
            };
        }
        let acquired = window && old_layout == LAYOUT_UNDEFINED;
        let (ds_raw, da_raw) = layout_scope(to_layout);
        let (ds, da) = mesh_scope(ds_raw, da_raw, self.mesh_stages);

        if bar_batch == self.batch && bar_at >= 0 && (bar_at as usize) < self.img_bars.len() {
            let idx = bar_at as usize;
            let mut q = self.img_bars[idx];
            q.new_layout = to_layout;
            q.dst_stage = ds;
            q.dst_access = da;
            if claimed {
                q.old_layout = LAYOUT_UNDEFINED;
                q.src_stage |= STAGE_ALL_COMMANDS;
                q.src_access |= ACCESS_MEMORY_WRITE;
            }
            self.img_bars[idx] = q;
            return TransitionResult {
                queued: 1,
                acquired: if acquired { 1 } else { 0 },
                new_layout: to_layout,
                new_bar_batch: self.batch,
                new_bar_at: bar_at,
            };
        }

        let (ss, sa) = if claimed {
            (STAGE_ALL_COMMANDS, ACCESS_MEMORY_WRITE)
        } else if acquired {
            (ACQUIRE_STAGES, ACCESS_NONE)
        } else {
            let (ss_raw, sa_raw) = layout_scope(old_layout);
            mesh_scope(ss_raw, sa_raw, self.mesh_stages)
        };
        let src_access = sa & WRITE_ACCESS;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_write_mask_subset(sa);
        }
        let rec = ImageBarrierRec {
            image_handle,
            src_stage: ss,
            src_access,
            dst_stage: ds,
            dst_access: da,
            old_layout: if claimed { LAYOUT_UNDEFINED } else { old_layout },
            new_layout: to_layout,
            src_queue_family: QUEUE_FAMILY_IGNORED,
            dst_queue_family: QUEUE_FAMILY_IGNORED,
            aspect_mask,
            base_mip: 0,
            level_count: REMAINING_MIPS,
            base_layer: 0,
            layer_count: REMAINING_LAYERS,
        };
        let idx = self.img_bars.len();
        self.img_bars.push(rec);
        TransitionResult {
            queued: 1,
            acquired: if acquired { 1 } else { 0 },
            new_layout: to_layout,
            new_bar_batch: self.batch,
            new_bar_at: idx as i32,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            slot < MAX_BUF_SLOTS,
            (writes & !WRITE_ACCESS) == 0u64,
        ensures
            barrier_batch_wf(final(self)),
            slot < final(self).buf_epoch.len(),
            old(self).buf_epoch.len() <= final(self).buf_epoch.len(),
            final(self).epoch == old(self).epoch,
            final(self).batch == old(self).batch,
            final(self).mem_src == old(self).mem_src,
            final(self).mem_src_access == old(self).mem_src_access,
            final(self).mem_dst == old(self).mem_dst,
            final(self).mem_dst_access == old(self).mem_dst_access,
            final(self).mesh_stages == old(self).mesh_stages,
            final(self).img_bars@ == old(self).img_bars@,
            final(self).batch_uses@ == old(self).batch_uses@,
            final(self).buf_epoch[slot as int] == final(self).epoch,
            writes != 0u64 ==> final(self).buf_written[slot as int],
            final(self).epoch_stages == (old(self).epoch_stages | stages),
            final(self).epoch_writes == (old(self).epoch_writes | writes),
    ))]
    fn stamp_buf(&mut self, slot: usize, stages: u64, writes: u64) {
        self.ensure_buf_slot(slot);
        if self.buf_epoch[slot] != self.epoch {
            self.buf_epoch[slot] = self.epoch;
            self.buf_written[slot] = false;
        }
        if writes != 0 {
            self.buf_written[slot] = true;
        }
        self.epoch_stages |= stages;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_write_or_closed(self.epoch_writes, writes);
        }
        self.epoch_writes |= writes;
    }

    /// Order every buffer access of the current epoch before every one after it,
    /// opening the next epoch and re-stamping pending `batch_uses` into it.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            old(self).epoch < MAX_BATCH_EPOCH,
        ensures
            barrier_batch_wf(final(self)),
            old(self).buf_epoch.len() <= final(self).buf_epoch.len(),
            old(self).epoch_stages == STAGE_NONE ==> (
                final(self).epoch == old(self).epoch
                    && final(self).mem_dst == old(self).mem_dst
            ),
            old(self).epoch_stages != STAGE_NONE ==> (
                final(self).epoch == old(self).epoch + 1
                    && final(self).mem_src == (old(self).mem_src | old(self).epoch_stages)
                    && final(self).mem_src_access == (old(self).mem_src_access | old(self).epoch_writes)
                    && final(self).mem_dst == (old(self).mem_dst | (BUFFER_STAGES | old(self).mesh_stages))
                    && final(self).mem_dst_access == (old(self).mem_dst_access | BUFFER_ACCESS)
            ),
    ))]
    pub fn order(&mut self) {
        if self.epoch_stages == STAGE_NONE {
            return;
        }
        self.mem_src |= self.epoch_stages;
        self.mem_src_access |= self.epoch_writes;
        self.mem_dst |= BUFFER_STAGES | self.mesh_stages;
        self.mem_dst_access |= BUFFER_ACCESS;
        self.epoch += 1;
        self.epoch_stages = STAGE_NONE;
        self.epoch_writes = ACCESS_NONE;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((ACCESS_NONE & !WRITE_ACCESS) == 0u64) by (bit_vector);
        }
        let n = self.batch_uses.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    barrier_batch_wf(self),
                    old(self).buf_epoch.len() <= self.buf_epoch.len(),
                    n == self.batch_uses.len(),
                    i <= n,
                    self.epoch == old(self).epoch + 1,
                    self.mem_src == (old(self).mem_src | old(self).epoch_stages),
                    self.mem_src_access == (old(self).mem_src_access | old(self).epoch_writes),
                    self.mem_dst == (old(self).mem_dst | (BUFFER_STAGES | old(self).mesh_stages)),
                    self.mem_dst_access == (old(self).mem_dst_access | BUFFER_ACCESS),
                ]);
                verus_builtin::decreases(n - i);
            });
            let u = self.batch_uses[i];
            self.stamp_buf(u.slot, u.stages, u.writes);
            i += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == barrier_batch_has_pending(self),
    ))]
    pub fn has_pending(&self) -> bool {
        !self.img_bars.is_empty() || self.mem_dst != STAGE_NONE
    }

    /// Note a buffer used by `stages` with `access`; outside a render pass, a hazard on a
    /// buffer already touched in this epoch triggers `order()` before stamping.
    /// Returns bitmask `USE_FLAG_ORDERED | USE_FLAG_HAS_PENDING`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(old(self)),
            slot < MAX_BUF_SLOTS,
            old(self).epoch < MAX_BATCH_EPOCH,
        ensures
            barrier_batch_wf(final(self)),
            slot < final(self).buf_epoch.len(),
            old(self).buf_epoch.len() <= final(self).buf_epoch.len(),
            final(self).buf_epoch[slot as int] == final(self).epoch,
            (access & WRITE_ACCESS) != 0u64 ==> final(self).buf_written[slot as int],
            final(self).epoch == old(self).epoch || final(self).epoch == old(self).epoch + 1,
            (r & USE_FLAG_ORDERED) != 0u8 <==> final(self).epoch == old(self).epoch + 1,
            (r & USE_FLAG_HAS_PENDING) != 0u8 <==> barrier_batch_has_pending(final(self)),
            (!rendering
                && slot < old(self).buf_epoch.len()
                && old(self).buf_epoch[slot as int] == old(self).epoch
                && ((access & WRITE_ACCESS) != 0u64 || old(self).buf_written[slot as int])
                && old(self).epoch_stages != STAGE_NONE) ==> final(self).epoch == old(self).epoch + 1,
    ))]
    pub fn use_buffer_checked(&mut self, slot: usize, stages: u64, access: u64, rendering: bool) -> u8 {
        let writes = access & WRITE_ACCESS;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_write_mask_subset(access);
        }
        if rendering {
            self.stamp_buf(slot, stages, writes);
            let pending = self.has_pending();
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_use_flags(false, pending);
            }
            let f_ord: u8 = 0u8;
            let f_pend: u8 = if pending { USE_FLAG_HAS_PENDING } else { 0u8 };
            return f_ord | f_pend;
        }
        let ep_before = self.epoch;
        if slot < self.buf_epoch.len()
            && self.buf_epoch[slot] == self.epoch
            && (writes != 0 || self.buf_written[slot])
        {
            self.order();
        }
        let ordered = self.epoch != ep_before;
        self.stamp_buf(slot, stages, writes);
        self.batch_uses.push(BufUseRec {
            slot,
            stages,
            writes,
        });
        let pending = self.has_pending();
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_use_flags(ordered, pending);
        }
        let f_ord = if ordered { USE_FLAG_ORDERED } else { 0u8 };
        let f_pend = if pending { USE_FLAG_HAS_PENDING } else { 0u8 };
        f_ord | f_pend
    }

    /// Note a buffer used by `stages` with `access`; outside a render pass, a hazard on a
    /// buffer already touched in this epoch triggers `order()` before stamping.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            slot < MAX_BUF_SLOTS,
            old(self).epoch < MAX_BATCH_EPOCH,
        ensures
            barrier_batch_wf(final(self)),
            slot < final(self).buf_epoch.len(),
            final(self).buf_epoch[slot as int] == final(self).epoch,
            (access & WRITE_ACCESS) != 0u64 ==> final(self).buf_written[slot as int],
            (!rendering
                && slot < old(self).buf_epoch.len()
                && old(self).buf_epoch[slot as int] == old(self).epoch
                && ((access & WRITE_ACCESS) != 0u64 || old(self).buf_written[slot as int])
                && old(self).epoch_stages != STAGE_NONE) ==> final(self).epoch == old(self).epoch + 1,
    ))]
    pub fn use_buffer(&mut self, slot: usize, stages: u64, access: u64, rendering: bool) {
        let _ = self.use_buffer_checked(slot, stages, access, rendering);
    }

    /// Batched version of `use_buffer_checked` over parallel slices `slots`, `stages`, and `accesses`.
    /// Returns `USE_FLAG_ORDERED` if any element advanced `epoch`, ORed with `USE_FLAG_HAS_PENDING`
    /// if any image or memory barrier is pending after the batch.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(old(self)),
            slots.len() == stages.len(),
            slots.len() == accesses.len(),
            old(self).epoch + (slots.len() as int) <= MAX_BATCH_EPOCH,
            forall|i: int| 0 <= i < slots.len() as int ==> (slots[i] as usize) < MAX_BUF_SLOTS,
        ensures
            barrier_batch_wf(final(self)),
            old(self).epoch <= final(self).epoch,
            final(self).epoch <= old(self).epoch + (slots.len() as int),
            (r & USE_FLAG_ORDERED) != 0u8 <==> final(self).epoch > old(self).epoch,
            (r & USE_FLAG_HAS_PENDING) != 0u8 <==> barrier_batch_has_pending(final(self)),
            forall|i: int| 0 <= i < slots.len() as int ==> (slots[i] as usize) < final(self).buf_epoch.len(),
    ))]
    pub fn use_buffers(
        &mut self,
        slots: &[u32],
        stages: &[u64],
        accesses: &[u64],
        rendering: bool,
    ) -> u8 {
        let n = slots.len();
        let mut any_ordered = false;
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    barrier_batch_wf(self),
                    n == slots.len(),
                    n == stages.len(),
                    n == accesses.len(),
                    i <= n,
                    old(self).epoch <= self.epoch,
                    self.epoch <= old(self).epoch + (i as int),
                    old(self).epoch + (n as int) <= MAX_BATCH_EPOCH,
                    any_ordered <==> self.epoch > old(self).epoch,
                    forall|k: int| 0 <= k < n as int ==> (slots[k] as usize) < MAX_BUF_SLOTS,
                    forall|k: int| 0 <= k < i as int ==> (slots[k] as usize) < self.buf_epoch.len(),
                ]);
                verus_builtin::decreases(n - i);
            });
            let f = self.use_buffer_checked(slots[i] as usize, stages[i], accesses[i], rendering);
            if (f & USE_FLAG_ORDERED) != 0 {
                any_ordered = true;
            }
            i += 1;
        }
        let pending = self.has_pending();
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_use_flags(any_ordered, pending);
        }
        let f_ord = if any_ordered { USE_FLAG_ORDERED } else { 0u8 };
        let f_pend = if pending { USE_FLAG_HAS_PENDING } else { 0u8 };
        f_ord | f_pend
    }

    /// Queue host visibility of prior transfer writes.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
        ensures
            barrier_batch_wf(final(self)),
            final(self).mem_src == (old(self).mem_src | STAGE_ALL_TRANSFER),
            final(self).mem_src_access == (old(self).mem_src_access | ACCESS_TRANSFER_WRITE),
            final(self).mem_dst == (old(self).mem_dst | STAGE_HOST),
            final(self).mem_dst_access == (old(self).mem_dst_access | ACCESS_HOST_READ),
    ))]
    pub fn host_read(&mut self) {
        self.mem_src |= STAGE_ALL_TRANSFER;
        self.mem_src_access |= ACCESS_TRANSFER_WRITE;
        self.mem_dst |= STAGE_HOST;
        self.mem_dst_access |= ACCESS_HOST_READ;
    }

    /// Prepare queued barriers for a single `vkCmdPipelineBarrier2` call.
    /// When `on_async` is true, every emitted stage/access pair is sanitized to be async-legal.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            barrier_batch_wf(old(self)),
            old(self).img_bars.len() <= u32::MAX as usize,
        ensures
            barrier_batch_wf(final(self)),
            final(self).img_bars.len() == old(self).img_bars.len(),
            r.img_count as usize == final(self).img_bars.len(),
            (old(self).img_bars.len() == 0 && old(self).mem_dst == STAGE_NONE) ==> r.has_any == 0,
            (r.has_any != 0 && on_async) ==> (
                (r.has_mem != 0 ==> (async_pair_legal(r.mem_src, r.mem_src_access) && async_pair_legal(r.mem_dst, r.mem_dst_access)))
                    && (forall|i: int| 0 <= i < final(self).img_bars.len() as int ==> (
                        async_pair_legal(final(self).img_bars[i].src_stage, final(self).img_bars[i].src_access)
                            && async_pair_legal(final(self).img_bars[i].dst_stage, final(self).img_bars[i].dst_access)
                    ))
            ),
    ))]
    pub fn prepare_flush(&mut self, on_async: bool) -> FlushSummary {
        if self.img_bars.is_empty() && self.mem_dst == STAGE_NONE {
            return FlushSummary {
                has_any: 0,
                has_mem: 0,
                img_count: 0,
                mem_src: STAGE_NONE,
                mem_src_access: ACCESS_NONE,
                mem_dst: STAGE_NONE,
                mem_dst_access: ACCESS_NONE,
            };
        }
        let mut ms = self.mem_src;
        let mut msa = self.mem_src_access;
        let mut md = self.mem_dst;
        let mut mda = self.mem_dst_access;
        let mut mem = md != STAGE_NONE;
        if on_async {
            let (s0, sa0) = to_async(ms, msa);
            let (d0, da0) = to_async(md, mda);
            ms = s0;
            msa = sa0;
            md = d0;
            mda = da0;
            let n = self.img_bars.len();
            let mut i: usize = 0;
            while i < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        barrier_batch_wf(self),
                        n == self.img_bars.len(),
                        i <= n,
                        async_pair_legal(ms, msa),
                        async_pair_legal(md, mda),
                        forall|k: int| 0 <= k < i as int ==> (
                            async_pair_legal(self.img_bars[k].src_stage, self.img_bars[k].src_access)
                                && async_pair_legal(self.img_bars[k].dst_stage, self.img_bars[k].dst_access)
                        ),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                let mut b = self.img_bars[i];
                let (bs, bsa) = to_async(b.src_stage, b.src_access);
                let (bd, bda) = to_async(b.dst_stage, b.dst_access);
                b.src_stage = bs;
                b.src_access = bsa;
                b.dst_stage = bd;
                b.dst_access = bda;
                self.img_bars[i] = b;
                i += 1;
            }
            mem = md != STAGE_NONE;
        }
        FlushSummary {
            has_any: 1,
            has_mem: if mem { 1 } else { 0 },
            img_count: self.img_bars.len() as u32,
            mem_src: ms,
            mem_src_access: msa,
            mem_dst: md,
            mem_dst_access: mda,
        }
    }

    /// Clear queued barriers and advance `batch`, invalidating all previous `bar_at` indices.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            barrier_batch_wf(old(self)),
            old(self).batch < MAX_BATCH_EPOCH,
        ensures
            barrier_batch_wf(final(self)),
            final(self).img_bars.len() == 0,
            final(self).batch_uses.len() == 0,
            final(self).batch == old(self).batch + 1,
            final(self).mem_src == STAGE_NONE,
            final(self).mem_src_access == ACCESS_NONE,
            final(self).mem_dst == STAGE_NONE,
            final(self).mem_dst_access == ACCESS_NONE,
    ))]
    pub fn drop_batch(&mut self) {
        self.img_bars.clear();
        self.batch += 1;
        self.batch_uses.clear();
        self.mem_src = STAGE_NONE;
        self.mem_src_access = ACCESS_NONE;
        self.mem_dst = STAGE_NONE;
        self.mem_dst_access = ACCESS_NONE;
    }
}

/// Alias group of an image that belongs to none.
pub const NO_ALIAS_GROUP: i32 = -1;

/// An image's layout before the recording first moved it, and its alias group (or
/// [`NO_ALIAS_GROUP`]) to hand the claim back to.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct UndoEntry {
    pub image: u32,
    pub layout: u32,
    pub group: i32,
}

/// The layouts one recording moved, kept so a refused recording or a failed end/submit can
/// put every tracked image back (invariant 5). A recording logs an image on its first transition
/// only (`first_touch` against the image's stamp); replay pops newest first, so even a duplicate
/// entry leaves the image in the layout logged first, the one it had before the recording.
#[derive(Clone, Debug)]
pub struct LayoutUndo {
    pub entries: Vec<UndoEntry>,
    /// The current recording's stamp; never 0 once a recording began, so a never-stamped image
    /// (stamp 0) always counts as a first touch.
    pub recording: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExUndoEntry(UndoEntry);

    #[verifier::external_type_specification]
    pub struct ExLayoutUndo(LayoutUndo);
}

impl Default for LayoutUndo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        new_layout_undo()
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.entries@.len() == 0,
        r.recording == 0,
))]
pub fn new_layout_undo() -> LayoutUndo {
    LayoutUndo { entries: Vec::new(), recording: 0 }
}

impl LayoutUndo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_layout_undo()
    }

    /// Open a recording: forget the last one's log and move to a fresh, non-zero stamp.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).entries@.len() == 0,
            final(self).recording >= 1,
            old(self).recording < u64::MAX ==> final(self).recording == old(self).recording + 1,
    ))]
    pub fn begin(&mut self) {
        self.entries.clear();
        if self.recording < u64::MAX {
            self.recording = self.recording + 1;
        }
    }

    /// Whether an image stamped `stamp` has not been moved yet in this recording.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == (stamp != self.recording),
    ))]
    pub fn first_touch(&self, stamp: u64) -> bool {
        stamp != self.recording
    }

    /// Log an image's pre-recording layout.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).entries@ == old(self).entries@.push(e),
            final(self).recording == old(self).recording,
    ))]
    pub fn note(&mut self, e: UndoEntry) {
        self.entries.push(e);
    }

    /// The newest entry not yet replayed, or `None` once the log is empty.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            old(self).entries@.len() == 0 ==> (r.is_none() && final(self).entries@ == old(self).entries@),
            old(self).entries@.len() > 0 ==> (
                r == Some(old(self).entries@.last())
                    && final(self).entries@ == old(self).entries@.drop_last()
            ),
            final(self).recording == old(self).recording,
    ))]
    pub fn pop(&mut self) -> Option<UndoEntry> {
        self.entries.pop()
    }

    /// Keep the recording's layouts: it was submitted, so nothing will be replayed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).entries@.len() == 0,
            final(self).recording == old(self).recording,
    ))]
    pub fn commit(&mut self) {
        self.entries.clear();
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn spv_find_kv(list: &Vec<SpvKv>, key: u32) -> Option<u32> {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i].key == key {
            return Some(list[i].val);
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn spv_has_u32(list: &Vec<u32>, target: u32) -> bool {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i] == target {
            return true;
        }
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn spv_has_pair(list: &Vec<SpvKv>, key: u32, val: u32) -> bool {
    let mut i = list.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= list.len()]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if list[i].key == key && list[i].val == val {
            return true;
        }
    }
    false
}

/// Inspect a SPIR-V module word stream and return a 32-bit mask of set-0 storage buffer
/// slots (`binding - storage_base`, for slots `0..32`) that the shader may write to.
///
/// A slot is marked read-only (bit 0) only when every storage-buffer variable bound to it
/// is proven `NonWritable` (either via `OpDecorate %var NonWritable` or `OpMemberDecorate`
/// `NonWritable` on every member of a non-empty `OpTypeStruct`). Any malformed stream,
/// unsupported decoration group, missing binding, or non-struct storage pointer fails safe
/// by returning `u32::MAX` (all slots writable).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (words.len() < SPV_HEADER_WORDS || words[0] != SPV_MAGIC) ==> r == u32::MAX,
))]
pub fn spirv_writable_storage_mask(words: &[u32], storage_base: u32) -> u32 {
    let len = words.len();
    if len < SPV_HEADER_WORDS || words[0] != SPV_MAGIC {
        return u32::MAX;
    }

    let mut bindings: Vec<SpvKv> = Vec::new();
    let mut sets: Vec<SpvKv> = Vec::new();
    let mut var_non_writable: Vec<u32> = Vec::new();
    let mut buffer_blocks: Vec<u32> = Vec::new();
    let mut member_non_writable: Vec<SpvKv> = Vec::new();
    let mut structs: Vec<SpvKv> = Vec::new();
    let mut pointers: Vec<SpvKv> = Vec::new();
    let mut vars: Vec<SpvVar> = Vec::new();

    let mut i: usize = SPV_HEADER_WORDS;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len == words.len(),
                SPV_HEADER_WORDS <= i,
                i <= len,
            ]);
            verus_builtin::decreases(len - i);
        });
        let head = words[i];
        let wc = (head >> 16) as usize;
        let op = head & 0xFFFF;
        if wc == 0 || wc > len - i {
            return u32::MAX;
        }
        if op == SPV_OP_FUNCTION {
            break;
        }
        if op == SPV_OP_GROUP_DECORATE || op == SPV_OP_GROUP_MEMBER_DECORATE {
            return u32::MAX;
        }
        if op == SPV_OP_DECORATE {
            if wc >= 3 {
                let target = words[i + 1];
                let dec = words[i + 2];
                if dec == SPV_DEC_NON_WRITABLE {
                    var_non_writable.push(target);
                } else if dec == SPV_DEC_BUFFER_BLOCK {
                    buffer_blocks.push(target);
                } else if dec == SPV_DEC_BINDING && wc >= 4 {
                    bindings.push(SpvKv { key: target, val: words[i + 3] });
                } else if dec == SPV_DEC_DESCRIPTOR_SET && wc >= 4 {
                    sets.push(SpvKv { key: target, val: words[i + 3] });
                }
            }
        } else if op == SPV_OP_MEMBER_DECORATE {
            if wc >= 4 && words[i + 3] == SPV_DEC_NON_WRITABLE {
                member_non_writable.push(SpvKv {
                    key: words[i + 1],
                    val: words[i + 2],
                });
            }
        } else if op == SPV_OP_TYPE_STRUCT {
            if wc >= 2 {
                let mc = (wc - 2) as u32;
                structs.push(SpvKv {
                    key: words[i + 1],
                    val: mc,
                });
            }
        } else if op == SPV_OP_TYPE_POINTER {
            if wc >= 4 {
                pointers.push(SpvKv {
                    key: words[i + 1],
                    val: words[i + 3],
                });
            }
        } else if op == SPV_OP_VARIABLE {
            if wc >= 4 {
                vars.push(SpvVar {
                    ptr_ty: words[i + 1],
                    id: words[i + 2],
                    storage: words[i + 3],
                });
            }
        }
        i += wc;
    }

    let mut mask: u32 = 0;
    let vn = vars.len();
    let mut v: usize = 0;
    while v < vn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                vn == vars.len(),
                v <= vn,
            ]);
            verus_builtin::decreases(vn - v);
        });
        let vr = vars[v];
        let mut is_ssbo = vr.storage == SPV_STORAGE_BUFFER;
        if !is_ssbo && vr.storage == SPV_STORAGE_UNIFORM {
            if let Some(pointee) = spv_find_kv(&pointers, vr.ptr_ty) {
                if spv_has_u32(&buffer_blocks, pointee) {
                    is_ssbo = true;
                }
            }
        }
        if is_ssbo {
            let set = match spv_find_kv(&sets, vr.id) {
                Some(s) => s,
                None => 0u32,
            };
            if set == 0 {
                let binding = match spv_find_kv(&bindings, vr.id) {
                    Some(b) => b,
                    None => return u32::MAX,
                };
                if binding >= storage_base {
                    let slot = binding - storage_base;
                    if slot < 32 {
                        let mut readonly = spv_has_u32(&var_non_writable, vr.id);
                        if !readonly {
                            if let Some(pointee) = spv_find_kv(&pointers, vr.ptr_ty) {
                                if let Some(mc) = spv_find_kv(&structs, pointee) {
                                    if mc > 0 {
                                        let mut all_nw = true;
                                        let mut m: u32 = 0;
                                        while m < mc {
                                            #[cfg(verus_keep_ghost)]
                                            verus_builtin_macros::verus_proof_expr!({
                                                verus_builtin::invariant([m <= mc]);
                                                verus_builtin::decreases(mc - m);
                                            });
                                            if !spv_has_pair(&member_non_writable, pointee, m) {
                                                all_nw = false;
                                                break;
                                            }
                                            m += 1;
                                        }
                                        readonly = all_nw;
                                    }
                                }
                            }
                        }
                        if !readonly {
                            mask |= 1u32 << slot;
                        }
                    }
                }
            }
        }
        v += 1;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays a log onto a small layout table the way `cx_vk` does: newest first.
    fn replay(undo: &mut LayoutUndo, layouts: &mut [u32]) {
        while let Some(e) = undo.pop() {
            layouts[e.image as usize] = e.layout;
        }
    }

    #[test]
    fn layout_undo_restores_the_pre_recording_layout() {
        let mut undo = LayoutUndo::new();
        let mut layouts = [LAYOUT_UNDEFINED; 4];
        let mut stamps = [0u64; 4];
        undo.begin();
        assert_eq!(undo.recording, 1);
        // image 1: UNDEFINED -> COLOR -> SHADER_READ; logged once.
        for to in [LAYOUT_COLOR_ATTACHMENT_OPTIMAL, LAYOUT_SHADER_READ_ONLY_OPTIMAL] {
            if undo.first_touch(stamps[1]) {
                undo.note(UndoEntry { image: 1, layout: layouts[1], group: NO_ALIAS_GROUP });
                stamps[1] = undo.recording;
            }
            layouts[1] = to;
        }
        assert_eq!(undo.entries.len(), 1);
        layouts[2] = LAYOUT_GENERAL;
        undo.commit();
        assert!(undo.entries.is_empty());

        undo.begin();
        assert!(undo.first_touch(stamps[1]), "a new recording logs again");
        undo.note(UndoEntry { image: 2, layout: LAYOUT_GENERAL, group: 3 });
        layouts[2] = LAYOUT_TRANSFER_DST_OPTIMAL;
        // a duplicate entry (caller skipped the stamp) still restores the first-logged layout
        undo.note(UndoEntry { image: 2, layout: LAYOUT_TRANSFER_DST_OPTIMAL, group: 3 });
        layouts[2] = LAYOUT_TRANSFER_SRC_OPTIMAL;
        replay(&mut undo, &mut layouts);
        assert_eq!(layouts[2], LAYOUT_GENERAL);
        assert_eq!(layouts[1], LAYOUT_SHADER_READ_ONLY_OPTIMAL, "a committed recording stays");
        assert_eq!(undo.pop(), None);
    }

    #[test]
    fn layout_undo_stamp_saturates() {
        let mut undo = LayoutUndo::new();
        undo.recording = u64::MAX;
        undo.begin();
        assert_eq!(undo.recording, u64::MAX);
        assert!(!undo.first_touch(u64::MAX));
    }

    #[test]
    fn scope_and_to_async_match_vulkan_spec() {
        assert_eq!(layout_scope(LAYOUT_COLOR_ATTACHMENT_OPTIMAL), (0x400, 0x180));
        assert_eq!(layout_scope(LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL), (0x300, 0x600));
        assert_eq!(layout_scope(LAYOUT_SHADER_READ_ONLY_OPTIMAL), (0x8C8, 0x1_0000_0000));
        assert_eq!(layout_scope(LAYOUT_GENERAL), (0x8C8, 0x6_0000_0000));
        assert_eq!(layout_scope(LAYOUT_TRANSFER_SRC_OPTIMAL), (0x1000, 0x800));
        assert_eq!(layout_scope(LAYOUT_TRANSFER_DST_OPTIMAL), (0x1000, 0x1000));
        assert_eq!(layout_scope(LAYOUT_UNDEFINED), (0, 0));

        assert_eq!(to_async(0x888, 0x1_0000_0004), (0x800, 0x1_0000_0000));
        assert_eq!(to_async(0x1080, 0x4_0000_1000), (0x1000, 0x1000));
        assert_eq!(to_async(0x400, 0x100), (0, 0));
        assert_eq!(to_async(0x10000, 0x18000), (0x10000, 0x18000));
    }

    #[test]
    fn barrier_coalescing_and_buffer_epoch_ordering() {
        let mut b = BarrierBatch::new(0);
        // First transition: UNDEFINED -> COLOR_ATTACHMENT
        let r1 = b.transition_image(100, 1, LAYOUT_UNDEFINED, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, false, false, false, -1, 0);
        assert_eq!(r1.queued, 1);
        assert_eq!(b.img_bars.len(), 1);
        // Second transition in same batch coalesces in-place, preserving old_layout = UNDEFINED
        let r2 = b.transition_image(100, 1, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, LAYOUT_SHADER_READ_ONLY_OPTIMAL, true, false, false, r1.new_bar_batch, r1.new_bar_at);
        assert_eq!(r2.queued, 1);
        assert_eq!(b.img_bars.len(), 1);
        assert_eq!(b.img_bars[0].old_layout, LAYOUT_UNDEFINED);
        assert_eq!(b.img_bars[0].new_layout, LAYOUT_SHADER_READ_ONLY_OPTIMAL);

        // Buffer epoch hazard: write then read on same buffer opens a new epoch & queues memory barrier
        b.reset_buf(7);
        assert_eq!(b.buf_epoch_of(7), -1);
        b.use_buffer(7, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_WRITE, false);
        assert_eq!(b.epoch, 0);
        assert_eq!(b.mem_dst, STAGE_NONE);
        b.use_buffer(7, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, false);
        assert_eq!(b.epoch, 1);
        assert_ne!(b.mem_dst, STAGE_NONE);
        assert_eq!(b.buf_epoch_of(7), 1);

        // Flush on async strips graphics stages & non-async accesses
        let s = b.prepare_flush(true);
        assert_eq!(s.has_any, 1);
        assert_eq!(s.mem_dst & !ASYNC_STAGES, 0);
        assert_eq!(b.img_bars[0].dst_stage, STAGE_COMPUTE_SHADER);
        assert_eq!(b.img_bars[0].dst_access, ACCESS_SHADER_SAMPLED_READ);

        b.drop_batch();
        assert_eq!(b.img_bars.len(), 0);
        assert_eq!(b.batch, 1);
    }

    #[test]
    fn readonly_ssbo_skips_rar_barriers_while_writable_orders() {
        let mut b = BarrierBatch::new(0);
        b.reset_buf(1);
        b.reset_buf(2);

        // Read-after-read on read-only SSBO must NOT trigger order() or pending barriers.
        let f0 = b.use_buffer_checked(1, STAGE_VERTEX_SHADER | STAGE_FRAGMENT_SHADER, ACCESS_SHADER_STORAGE_READ, false);
        assert_eq!(f0, 0);
        assert_eq!(b.epoch, 0);
        assert_eq!(b.mem_dst, STAGE_NONE);

        let f1 = b.use_buffer_checked(1, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_READ, false);
        assert_eq!(f1, 0);
        assert_eq!(b.epoch, 0);
        assert_eq!(b.mem_dst, STAGE_NONE);

        // Write-after-read on slot 1 MUST trigger order() and set both flags.
        let f2 = b.use_buffer_checked(1, STAGE_COMPUTE_SHADER, STORAGE_ACCESS, false);
        assert_eq!(f2, USE_FLAG_ORDERED | USE_FLAG_HAS_PENDING);
        assert_eq!(b.epoch, 1);
        assert_ne!(b.mem_dst, STAGE_NONE);

        b.drop_batch();

        // Read-after-write on slot 1 MUST trigger order() and emit a barrier.
        let f3 = b.use_buffer_checked(1, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, false);
        assert_eq!(f3, USE_FLAG_ORDERED | USE_FLAG_HAS_PENDING);
        assert_eq!(b.epoch, 2);
        b.drop_batch();

        // Subsequent read-after-read in the new epoch must NOT order again.
        let f4 = b.use_buffer_checked(1, STAGE_FRAGMENT_SHADER, ACCESS_SHADER_STORAGE_READ, false);
        assert_eq!(f4, 0);
        assert_eq!(b.epoch, 2);
    }

    #[test]
    fn use_buffers_matches_sequential_use_buffer() {
        let slots = [4u32, 5, 6, 4, 7];
        let stages = [
            STAGE_VERTEX_SHADER,
            STAGE_FRAGMENT_SHADER,
            STAGE_COMPUTE_SHADER,
            STAGE_COMPUTE_SHADER,
            STAGE_ALL_TRANSFER,
        ];
        let accesses = [
            ACCESS_SHADER_STORAGE_READ,
            ACCESS_UNIFORM_READ,
            STORAGE_ACCESS,
            ACCESS_SHADER_STORAGE_READ,
            ACCESS_TRANSFER_WRITE,
        ];

        let mut seq = BarrierBatch::new(0);
        let mut bat = BarrierBatch::new(0);
        for &s in &slots {
            seq.reset_buf(s as usize);
            bat.reset_buf(s as usize);
        }
        for i in 0..slots.len() {
            seq.use_buffer(slots[i] as usize, stages[i], accesses[i], false);
        }
        let flags = bat.use_buffers(&slots, &stages, &accesses, false);
        // No write-read hazard on slot 4 (both reads), slot 6 written once, slot 7 written once -> no order!
        assert_eq!(flags, 0);
        assert_eq!(bat.epoch, seq.epoch);
        assert_eq!(bat.mem_src, seq.mem_src);
        assert_eq!(bat.mem_dst, seq.mem_dst);
        assert_eq!(bat.buf_epoch, seq.buf_epoch);
        assert_eq!(bat.buf_written, seq.buf_written);

        // Now batch a read of slot 6 (written above!) alongside a read of slot 4 -> triggers order!
        let slots2 = [4u32, 6u32];
        let stages2 = [STAGE_VERTEX_SHADER, STAGE_VERTEX_SHADER];
        let accesses2 = [ACCESS_SHADER_STORAGE_READ, ACCESS_SHADER_STORAGE_READ];
        for i in 0..slots2.len() {
            seq.use_buffer(slots2[i] as usize, stages2[i], accesses2[i], false);
        }
        let flags2 = bat.use_buffers(&slots2, &stages2, &accesses2, false);
        assert_eq!(flags2, USE_FLAG_ORDERED | USE_FLAG_HAS_PENDING);
        assert_eq!(bat.epoch, seq.epoch);
        assert_eq!(bat.mem_src, seq.mem_src);
        assert_eq!(bat.mem_src_access, seq.mem_src_access);
        assert_eq!(bat.mem_dst, seq.mem_dst);
        assert_eq!(bat.mem_dst_access, seq.mem_dst_access);
        assert_eq!(bat.buf_epoch, seq.buf_epoch);
        assert_eq!(bat.buf_written, seq.buf_written);
    }

    #[test]
    fn spirv_writable_storage_mask_detects_readonly_and_writable() {
        fn inst(op: u32, args: &[u32]) -> Vec<u32> {
            let mut v = Vec::with_capacity(1 + args.len());
            v.push((((1 + args.len()) as u32) << 16) | op);
            v.extend_from_slice(args);
            v
        }

        // Malformed / short stream fails safe to u32::MAX.
        assert_eq!(spirv_writable_storage_mask(&[], 64), u32::MAX);
        assert_eq!(spirv_writable_storage_mask(&[0, 0, 0, 0, 0], 64), u32::MAX);

        // Build a synthetic SPIR-V module with:
        // - slot 0 (binding 64): readonly 2-member struct (OpMemberDecorate NonWritable on 0 and 1)
        // - slot 1 (binding 65): writable 1-member struct (no NonWritable)
        // - slot 2 (binding 66): partial NonWritable (member 0 NonWritable, member 1 missing) -> writable!
        // - slot 3 (binding 67): OpDecorate NonWritable directly on var -> readonly!
        // - binding 48: UBO (StorageClass Uniform, no BufferBlock) -> ignored!
        // - set 1 binding 68: non-zero descriptor set -> ignored!
        let mut w = vec![SPV_MAGIC, 0x0001_0600, 0, 100, 0];
        // Decorations
        w.extend(inst(SPV_OP_MEMBER_DECORATE, &[10, 0, SPV_DEC_NON_WRITABLE]));
        w.extend(inst(SPV_OP_MEMBER_DECORATE, &[10, 1, SPV_DEC_NON_WRITABLE]));
        w.extend(inst(SPV_OP_DECORATE, &[12, SPV_DEC_DESCRIPTOR_SET, 0]));
        w.extend(inst(SPV_OP_DECORATE, &[12, SPV_DEC_BINDING, 64]));

        w.extend(inst(SPV_OP_DECORATE, &[22, SPV_DEC_DESCRIPTOR_SET, 0]));
        w.extend(inst(SPV_OP_DECORATE, &[22, SPV_DEC_BINDING, 65]));

        w.extend(inst(SPV_OP_MEMBER_DECORATE, &[30, 0, SPV_DEC_NON_WRITABLE]));
        w.extend(inst(SPV_OP_DECORATE, &[32, SPV_DEC_BINDING, 66]));

        w.extend(inst(SPV_OP_DECORATE, &[42, SPV_DEC_NON_WRITABLE]));
        w.extend(inst(SPV_OP_DECORATE, &[42, SPV_DEC_BINDING, 67]));

        w.extend(inst(SPV_OP_DECORATE, &[52, SPV_DEC_BINDING, 48]));

        w.extend(inst(SPV_OP_DECORATE, &[62, SPV_DEC_DESCRIPTOR_SET, 1]));
        w.extend(inst(SPV_OP_DECORATE, &[62, SPV_DEC_BINDING, 68]));

        // Types & vars
        w.extend(inst(SPV_OP_TYPE_STRUCT, &[10, 1, 2]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[11, SPV_STORAGE_BUFFER, 10]));
        w.extend(inst(SPV_OP_VARIABLE, &[11, 12, SPV_STORAGE_BUFFER]));

        w.extend(inst(SPV_OP_TYPE_STRUCT, &[20, 1]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[21, SPV_STORAGE_BUFFER, 20]));
        w.extend(inst(SPV_OP_VARIABLE, &[21, 22, SPV_STORAGE_BUFFER]));

        w.extend(inst(SPV_OP_TYPE_STRUCT, &[30, 1, 2]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[31, SPV_STORAGE_BUFFER, 30]));
        w.extend(inst(SPV_OP_VARIABLE, &[31, 32, SPV_STORAGE_BUFFER]));

        w.extend(inst(SPV_OP_TYPE_STRUCT, &[40, 1]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[41, SPV_STORAGE_BUFFER, 40]));
        w.extend(inst(SPV_OP_VARIABLE, &[41, 42, SPV_STORAGE_BUFFER]));

        w.extend(inst(SPV_OP_TYPE_STRUCT, &[50, 1]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[51, SPV_STORAGE_UNIFORM, 50]));
        w.extend(inst(SPV_OP_VARIABLE, &[51, 52, SPV_STORAGE_UNIFORM]));

        w.extend(inst(SPV_OP_TYPE_STRUCT, &[60, 1]));
        w.extend(inst(SPV_OP_TYPE_POINTER, &[61, SPV_STORAGE_BUFFER, 60]));
        w.extend(inst(SPV_OP_VARIABLE, &[61, 62, SPV_STORAGE_BUFFER]));

        w.extend(inst(SPV_OP_FUNCTION, &[1, 90, 0, 2]));

        // Expect bits 1 and 2 set (0b0110 = 6); slots 0 and 3 readonly, UBO and set-1 ignored.
        assert_eq!(spirv_writable_storage_mask(&w, 64), (1u32 << 1) | (1u32 << 2));
    }
}
