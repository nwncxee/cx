using System;
using System.Runtime.InteropServices;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>P/Invoke bindings for the Verus-verified Vulkan sync, barrier, descriptor-pool, and alias state machines.</summary>
internal sealed unsafe partial class VkBackend
{
    private const byte SlotReuse = 0, SlotAlloc = 1, SlotWait = 2;
    private const byte ClaimFaultNone = 0, ClaimFaultReadAfterLost = 1, ClaimFaultDiscardUnread = 2;
    private const byte UseFlagOrdered = 1, UseFlagHasPending = 2;

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeGraphicsSubmitPlan
    {
        public long SignalValue, JoinAsync, JoinTransfer;
        public byte Beside;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeAsyncSubmitPlan
    {
        public long WaitGraphics, SignalAsync;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeSlotPick
    {
        public byte Kind;
        public uint Idx;
        public long WaitValue;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeImageBarrierRec
    {
        public ulong ImageHandle, SrcStage, SrcAccess, DstStage, DstAccess;
        public uint OldLayout, NewLayout, SrcQueueFamily, DstQueueFamily;
        public uint AspectMask, BaseMip, LevelCount, BaseLayer, LayerCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeTransitionResult
    {
        public byte Queued, Acquired;
        public uint NewLayout;
        public long NewBarBatch;
        public int NewBarAt;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeFlushSummary
    {
        public byte HasAny, HasMem;
        public uint ImgCount;
        public ulong MemSrc, MemSrcAccess, MemDst, MemDstAccess;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeAttachCheck
    {
        public byte NoSharedType, Fits;
        public uint Bits;
        public ulong NeedSize;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeClaimResult
    {
        public byte Claimed, Fault;
        public uint PrevOwner;
    }

    /// <summary>What one descriptor of a bind set was written with, matching <c>cx_core::vk_set_cache::BindingKey</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly struct BindingKey
    {
        public readonly uint Binding;
        public readonly VkDescriptorType Type;
        public readonly VkImageLayout Layout;
        private readonly uint _pad;
        public readonly ulong Object, Sampler, Offset, Range;

        public BindingKey(uint binding, VkDescriptorType type, VkImageLayout layout, ulong obj, ulong sampler, ulong offset, ulong range)
        {
            Binding = binding; Type = type; Layout = layout; _pad = 0;
            Object = obj; Sampler = sampler; Offset = offset; Range = range;
        }
    }

    // ---- vk_sync ----
    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_timeline_new();
    [DllImport("cxrs")] private static extern void cxrs_vk_timeline_free(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_submits(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_completed(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_frames(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_frame_end(IntPtr t, uint idx);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_unjoined(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_beside(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_on_async(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_beside_now(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_async_submits(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_async_completed(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_async_waits(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_transfer_submits(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_transfer_completed(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_shipped_join(IntPtr t);
    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_frame_hold_new();
    [DllImport("cxrs")] private static extern void cxrs_vk_frame_hold_free(IntPtr h);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_frame_hold_open(IntPtr h, long submits);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_frame_hold_close(IntPtr h, long end);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_frame_hold_is_open(IntPtr h);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_frame_hold_visible(IntPtr h, long completed);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_next_stamp(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_passed(IntPtr t, long value);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_note_completed(IntPtr t, long value);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_note_async_completed(IntPtr t, long value);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_note_transfer_completed(IntPtr t, long value);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_begin_recording(IntPtr t, byte onAsync, byte besideAsked);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_end_recording_flags(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_plan_graphics(IntPtr t, byte hasCb, byte counted, byte besideAsked, NativeGraphicsSubmitPlan* outPlan);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_commit_graphics(IntPtr t, NativeGraphicsSubmitPlan* plan);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_plan_async(IntPtr t, NativeAsyncSubmitPlan* outPlan);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_commit_async(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_plan_transfer(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_commit_transfer(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_commit_async_transfer(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_request_transfer_join(IntPtr t, long value);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_wait_frame_value(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_end_frame(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_timeline_acquire_slot(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_acquire_touched(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_set_acquire_touched(IntPtr t, byte v);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_timeline_acquire_waited_by(IntPtr t, uint slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_timeline_next_acquire_slot(IntPtr t, long* outWaitedBy);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_clear_acquire_waited(IntPtr t, uint slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_note_acquired(IntPtr t, uint slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_timeline_note_acquire_waited(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_timeline_begin_unacquire(IntPtr t);

    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_slot_lane_new();
    [DllImport("cxrs")] private static extern void cxrs_vk_slot_lane_free(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_slot_lane_pick(IntPtr s, long completed, NativeSlotPick* outPick);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_vk_slot_lane_push(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_slot_lane_mark_done(IntPtr s, uint idx, long value);

    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_vk_pick_async_family(uint* flags, uint* counts, nuint len);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_vk_pick_transfer_family(uint* flags, uint* counts, uint* gw, uint* gh, uint* gd, nuint len);

    // ---- vk_barriers ----
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_layout_scope(uint layout, ulong* outStages, ulong* outAccess);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_mesh_scope(ulong stages, ulong access, ulong meshStages, ulong* outStages, ulong* outAccess);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_to_async(ulong stages, ulong access, ulong* outStages, ulong* outAccess);
    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_barriers_new(ulong meshStages);
    [DllImport("cxrs")] private static extern void cxrs_vk_barriers_free(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_reset_buf(IntPtr b, uint slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_barriers_buf_epoch(IntPtr b, uint slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_vk_barriers_epoch(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_vk_barriers_queue_raw(IntPtr b, NativeImageBarrierRec* rec);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_transition_image(IntPtr b, ulong imageHandle, uint aspectMask, uint oldLayout, uint toLayout, byte written, byte window, byte claimed, long barBatch, int barAt, NativeTransitionResult* outRes);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_use_buffer(IntPtr b, uint slot, ulong stages, ulong access, byte rendering);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_barriers_use_buffer_checked(IntPtr b, uint slot, ulong stages, ulong access, byte rendering);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_barriers_use_buffers(IntPtr b, uint* slots, ulong* stages, ulong* accesses, nuint len, byte rendering);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_order(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_host_read(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_prepare_flush(IntPtr b, byte onAsync, NativeFlushSummary* outSummary);
    [DllImport("cxrs"), SuppressGCTransition] private static extern nuint cxrs_vk_barriers_copy_imgs(IntPtr b, NativeImageBarrierRec* dst, nuint cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_barriers_drop(IntPtr b);

    // ---- vk_set_cache ----
    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_set_cache_new();
    [DllImport("cxrs")] private static extern void cxrs_vk_set_cache_free(IntPtr c);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_cache_try_get(IntPtr c, BindingKey* keys, nuint len, ulong* outSet);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_cache_try_get_hashed(IntPtr c, BindingKey* keys, nuint len, uint hash, ulong* outSet);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_cache_add(IntPtr c, BindingKey* keys, nuint len, ulong set);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_cache_add_hashed(IntPtr c, BindingKey* keys, nuint len, uint hash, ulong set);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_cache_clear(IntPtr c);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_cache_invalidate_object(IntPtr c, ulong obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_cache_invalidate_sampler(IntPtr c, ulong sampler);

    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_set_pool_new(ulong initialPool);
    [DllImport("cxrs")] private static extern void cxrs_vk_set_pool_free(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern ulong cxrs_vk_set_pool_current(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_set_pool_left(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_pool_stale(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_pool_mark_stale(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_pool_consume(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_vk_set_pool_take_retired(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_pool_take_spare(IntPtr p, long completed, ulong* outPool);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_pool_install_fresh(IntPtr p, ulong freshPool, long retireAt);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_pool_pop_spare(IntPtr p, ulong* outPool);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_pool_cache_try_get(IntPtr p, BindingKey* keys, nuint len, ulong* outSet);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_set_pool_cache_add(IntPtr p, BindingKey* keys, nuint len, ulong set);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_pool_invalidate_object(IntPtr p, ulong obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_set_pool_invalidate_sampler(IntPtr p, ulong sampler);

    // ---- vk_alias ----
    [DllImport("cxrs")] private static extern IntPtr cxrs_vk_alias_new();
    [DllImport("cxrs")] private static extern void cxrs_vk_alias_free(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern ulong cxrs_vk_alias_alloc(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern ulong cxrs_vk_alias_size(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_alias_type_bits(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_alias_owner(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_alias_behind_count(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_alias_shrink(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_clear_shrink(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_alias_move_back(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_set_move_back(IntPtr g, byte v);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_attach_check(IntPtr g, ulong reqSize, ulong reqAlign, uint reqTypeBits, NativeAttachCheck* outCheck);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_vk_alias_add_member(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_bind_member(IntPtr g, uint memberId);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_rehome_install(IntPtr g, ulong newAlloc, ulong newSize, ulong newAlign, uint newTypeBits);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_alias_rehome_should_skip(IntPtr g, uint memberId, uint freshId);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_rehome_finish(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_remove_member(IntPtr g, uint memberId);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_alias_leave_member(IntPtr g, uint memberId);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_vk_alias_pop_freed(IntPtr g, ulong* outAlloc);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_claim(IntPtr g, uint memberId, uint toLayout, byte writes, NativeClaimResult* outRes);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_end_frame(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_vk_alias_on_undo(IntPtr g, uint memberId);
}
