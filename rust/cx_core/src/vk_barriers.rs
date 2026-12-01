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
        let writes = access & WRITE_ACCESS;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_write_mask_subset(access);
        }
        if rendering {
            self.stamp_buf(slot, stages, writes);
            return;
        }
        if slot < self.buf_epoch.len()
            && self.buf_epoch[slot] == self.epoch
            && (writes != 0 || self.buf_written[slot])
        {
            self.order();
        }
        self.stamp_buf(slot, stages, writes);
        self.batch_uses.push(BufUseRec {
            slot,
            stages,
            writes,
        });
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
