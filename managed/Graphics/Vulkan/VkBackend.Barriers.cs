using System;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// Barriers on Vulkan, backed by the Verus-verified Rust core (<c>cxrs</c>): layout scopes, async stage/access
/// sanitization, per-batch image barrier coalescing, and the buffer epoch hazard machine.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Every shader stage a pipeline here runs.</summary>
    private const VkPipelineStageFlags2 ShaderStages = VkPipelineStageFlags2.VertexShader | VkPipelineStageFlags2.GeometryShader
                                                     | VkPipelineStageFlags2.FragmentShader | VkPipelineStageFlags2.ComputeShader;
    /// <summary>The shader stages a draw runs.</summary>
    private const VkPipelineStageFlags2 DrawStages = VkPipelineStageFlags2.VertexShader | VkPipelineStageFlags2.GeometryShader
                                                   | VkPipelineStageFlags2.FragmentShader;
    /// <summary>A storage buffer's access: read and, for all the backend knows, written.</summary>
    private const VkAccessFlags2 StorageAccess = VkAccessFlags2.ShaderStorageRead | VkAccessFlags2.ShaderStorageWrite;
    /// <summary>The accesses that write: the only ones a barrier's source side has to make available.</summary>
    private const VkAccessFlags2 WriteAccess = VkAccessFlags2.ShaderWrite | VkAccessFlags2.ShaderStorageWrite | VkAccessFlags2.ColorAttachmentWrite
                                             | VkAccessFlags2.DepthStencilAttachmentWrite | VkAccessFlags2.TransferWrite
                                             | VkAccessFlags2.HostWrite | VkAccessFlags2.MemoryWrite;

    private readonly IntPtr _barriers;
    private NativeImageBarrierRec[] _barScratch = new NativeImageBarrierRec[32];
    private VkImageMemoryBarrier2[] _imgBars = new VkImageMemoryBarrier2[32];
    /// <summary>A refused recording queued barriers that never ran: the next one opens with a full barrier.</summary>
    private bool _resync;
    /// <summary><c>vkCmdPipelineBarrier2</c> calls in the submits' recordings since the last take.</summary>
    private int _barrierN;

    /// <summary>The compute bind set's buffers (with their binding slot and storage kind) and storage images, applied at each dispatch.</summary>
    private readonly VkBuf[] _cBufs = new VkBuf[UniformSlots + StorageSlots];
    private readonly uint[] _cBindSlot = new uint[UniformSlots + StorageSlots];
    private readonly bool[] _cIsStorage = new bool[UniformSlots + StorageSlots];
    private readonly VkImg[] _cImgs = new VkImg[ImageSlots];
    private int _cBufN, _cImgN;

    /// <summary>The stages that touch an image in <paramref name="l"/> and the accesses they make there.</summary>
    private static (VkPipelineStageFlags2 Stages, VkAccessFlags2 Access) Scope(VkImageLayout l)
    {
        ulong s, a;
        cxrs_vk_layout_scope((uint)l, &s, &a);
        return ((VkPipelineStageFlags2)s, (VkAccessFlags2)a);
    }

    /// <summary>Move <paramref name="img"/> into <paramref name="to"/>, or order it against a write made in that layout.</summary>
    private void Transition(VkImg img, VkImageLayout to, bool writes = true)
    {
        if (img.Group == null && img.UndoAt == _recording && !_onAsync && img.Layout == to && !img.Written)
            return;
        Remember(img);
        if (_onAsync) img.AsyncRec = _recording;
        bool claimed = Claim(img, to, writes);
        if (!claimed && img.Layout == to && !img.Written)
            return;
        NativeTransitionResult res;
        cxrs_vk_barriers_transition_image(_barriers, img.Image.Handle, (uint)Aspect(img.Desc.Fmt), (uint)img.Layout, (uint)to,
                                          (byte)(img.Written ? 1 : 0), (byte)(img.Window ? 1 : 0), (byte)(claimed ? 1 : 0),
                                          img.BarBatch, img.BarAt, &res);
        if (res.Queued == 0) return;
        if (res.Acquired != 0) cxrs_vk_timeline_set_acquire_touched(_tl, 1);
        if (_besideNow && img.AsyncRec == _asyncRec)
            _crossed ??= $"moved {img.Desc.Label}, which the async submit it runs beside reached -- hand it over ahead of both";
        img.BarBatch = res.NewBarBatch;
        img.BarAt = res.NewBarAt;
        img.Layout = (VkImageLayout)res.NewLayout;
        img.Written = false;
    }

    /// <summary>A barrier over every mip and layer of <paramref name="img"/>, no stage, access, layout or ownership named.</summary>
    private static VkImageMemoryBarrier2 Whole(VkImg img) => new()
    {
        srcQueueFamilyIndex = QueueFamilyIgnored, dstQueueFamilyIndex = QueueFamilyIgnored, image = img.Image,
        subresourceRange = new VkImageSubresourceRange
        {
            aspectMask = Aspect(img.Desc.Fmt), levelCount = Vortice.Vulkan.Vulkan.VK_REMAINING_MIP_LEVELS,
            layerCount = Vortice.Vulkan.Vulkan.VK_REMAINING_ARRAY_LAYERS,
        },
    };

    private int Queue(in VkImageMemoryBarrier2 b)
    {
        var rec = new NativeImageBarrierRec
        {
            ImageHandle = b.image.Handle,
            SrcStage = (ulong)b.srcStageMask, SrcAccess = (ulong)b.srcAccessMask,
            DstStage = (ulong)b.dstStageMask, DstAccess = (ulong)b.dstAccessMask,
            OldLayout = (uint)b.oldLayout, NewLayout = (uint)b.newLayout,
            SrcQueueFamily = b.srcQueueFamilyIndex, DstQueueFamily = b.dstQueueFamilyIndex,
            AspectMask = (uint)b.subresourceRange.aspectMask,
            BaseMip = b.subresourceRange.baseMipLevel, LevelCount = b.subresourceRange.levelCount,
            BaseLayer = b.subresourceRange.baseArrayLayer, LayerCount = b.subresourceRange.layerCount,
        };
        return cxrs_vk_barriers_queue_raw(_barriers, &rec);
    }

    /// <summary>Note <paramref name="b"/> used by <paramref name="stages"/> with <paramref name="access"/> by the next command.</summary>
    private void Use(VkBuf b, VkPipelineStageFlags2 stages, VkAccessFlags2 access)
        => cxrs_vk_barriers_use_buffer(_barriers, b.Slot, (ulong)stages, (ulong)access, (byte)(_rendering ? 1 : 0));

    /// <summary>Note <paramref name="b"/> used and return <see cref="UseFlagOrdered"/> | <see cref="UseFlagHasPending"/>.</summary>
    private byte UseChecked(VkBuf b, VkPipelineStageFlags2 stages, VkAccessFlags2 access)
        => cxrs_vk_barriers_use_buffer_checked(_barriers, b.Slot, (ulong)stages, (ulong)access, (byte)(_rendering ? 1 : 0));

    /// <summary>Note a batch of buffer uses in one FFI call and return <see cref="UseFlagOrdered"/> | <see cref="UseFlagHasPending"/>.</summary>
    private byte UseBuffers(ReadOnlySpan<uint> slots, ReadOnlySpan<ulong> stages, ReadOnlySpan<ulong> accesses)
    {
        fixed (uint* sp = slots)
        fixed (ulong* stp = stages)
        fixed (ulong* acp = accesses)
            return cxrs_vk_barriers_use_buffers(_barriers, sp, stp, acp, (nuint)slots.Length, (byte)(_rendering ? 1 : 0));
    }

    /// <summary>Order every buffer access of the epoch before every one after it, and open the next epoch.</summary>
    private void Order() => cxrs_vk_barriers_order(_barriers);

    /// <summary>Queue the host's read of what the transfers before it wrote.</summary>
    private void HostRead() => cxrs_vk_barriers_host_read(_barriers);

    /// <summary>Record the queued barriers as one call; nothing when none are queued.</summary>
    private void Flush()
    {
        NativeFlushSummary sum;
        cxrs_vk_barriers_prepare_flush(_barriers, (byte)(_onAsync ? 1 : 0), &sum);
        if (sum.HasAny == 0) return;
        int imgN = (int)sum.ImgCount;
        if (imgN > _barScratch.Length)
        {
            int cap = Math.Max(imgN, _barScratch.Length * 2);
            _barScratch = new NativeImageBarrierRec[cap];
            _imgBars = new VkImageMemoryBarrier2[cap];
        }
        if (imgN > 0)
        {
            fixed (NativeImageBarrierRec* dst = _barScratch) cxrs_vk_barriers_copy_imgs(_barriers, dst, (nuint)imgN);
            for (int i = 0; i < imgN; i++)
            {
                ref readonly NativeImageBarrierRec r = ref _barScratch[i];
                _imgBars[i] = new VkImageMemoryBarrier2
                {
                    srcStageMask = (VkPipelineStageFlags2)r.SrcStage, srcAccessMask = (VkAccessFlags2)r.SrcAccess,
                    dstStageMask = (VkPipelineStageFlags2)r.DstStage, dstAccessMask = (VkAccessFlags2)r.DstAccess,
                    oldLayout = (VkImageLayout)r.OldLayout, newLayout = (VkImageLayout)r.NewLayout,
                    srcQueueFamilyIndex = r.SrcQueueFamily, dstQueueFamilyIndex = r.DstQueueFamily,
                    image = new VkImage(r.ImageHandle),
                    subresourceRange = new VkImageSubresourceRange
                    {
                        aspectMask = (VkImageAspectFlags)r.AspectMask,
                        baseMipLevel = r.BaseMip, levelCount = r.LevelCount,
                        baseArrayLayer = r.BaseLayer, layerCount = r.LayerCount,
                    },
                };
            }
        }
        var mb = new VkMemoryBarrier2
        {
            srcStageMask = (VkPipelineStageFlags2)sum.MemSrc, srcAccessMask = (VkAccessFlags2)sum.MemSrcAccess,
            dstStageMask = (VkPipelineStageFlags2)sum.MemDst, dstAccessMask = (VkAccessFlags2)sum.MemDstAccess,
        };
        fixed (VkImageMemoryBarrier2* ib = _imgBars)
        {
            var di = new VkDependencyInfo
            {
                memoryBarrierCount = sum.HasMem != 0 ? 1u : 0u, pMemoryBarriers = &mb,
                imageMemoryBarrierCount = (uint)imgN, pImageMemoryBarriers = ib,
            };
            _vkd.vkCmdPipelineBarrier2(_cmd, &di);
        }
        _barrierN++;
        Drop();
    }

    /// <summary>One side of a barrier cut to what the async queue's family runs: each access only beside a stage that makes it.</summary>
    private static void ToAsync(ref VkPipelineStageFlags2 stages, ref VkAccessFlags2 access)
    {
        ulong s, a;
        cxrs_vk_to_async((ulong)stages, (ulong)access, &s, &a);
        stages = (VkPipelineStageFlags2)s;
        access = (VkAccessFlags2)a;
    }

    /// <summary>Forget the queued barriers: recorded, or dropped with a refused recording.</summary>
    private void Drop() => cxrs_vk_barriers_drop(_barriers);

    /// <summary>Every write before it visible to every access after it, after a refused recording.</summary>
    private void FullBarrier()
    {
        var mb = new VkMemoryBarrier2
        {
            srcStageMask = VkPipelineStageFlags2.AllCommands, srcAccessMask = VkAccessFlags2.MemoryWrite,
            dstStageMask = VkPipelineStageFlags2.AllCommands, dstAccessMask = VkAccessFlags2.MemoryRead | VkAccessFlags2.MemoryWrite,
        };
        var di = new VkDependencyInfo { memoryBarrierCount = 1, pMemoryBarriers = &mb };
        _vkd.vkCmdPipelineBarrier2(_cmd, &di);
        _barrierN++;
    }

    /// <summary>Note <paramref name="img"/>'s layout as this recording found it, once per recording.</summary>
    private void Remember(VkImg img)
    {
        if (img.UndoAt == _recording) return;
        img.UndoAt = _recording;
        if (_onAsync && (img.Desc.Use & ImageUse.Async) == 0) _crossed ??= $"reached {img.Desc.Label} on the async queue, which was not made ImageUse.Async";
        _undo.Add((img, img.Layout));
    }

    /// <summary>The current recording's count, and each image it changed with the layout it found.</summary>
    private long _recording;
    private readonly List<(VkImg Img, VkImageLayout Layout)> _undo = new();
}
