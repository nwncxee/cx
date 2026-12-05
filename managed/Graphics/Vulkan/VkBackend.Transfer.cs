using System;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// The transfer queue: a first fill goes out on a copy-only family ahead of the graphics submit, which waits on it.
/// Exclusive images are released here and acquired there; device buffers are shared by every family.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Null on a device with no copy-only family: every upload then rides the graphics submit's head.</summary>
    private readonly QueueLane? _transfer;
    private long _shipped;

    /// <summary>The first copy-only family of <paramref name="families"/> with 1x1x1 transfer granularity; or -1.</summary>
    internal static int TransferFamily(ReadOnlySpan<VkQueueFamilyProperties> families)
    {
        int n = families.Length;
        if (n == 0) return -1;
        uint* flags = stackalloc uint[n];
        uint* counts = stackalloc uint[n];
        uint* gw = stackalloc uint[n];
        uint* gh = stackalloc uint[n];
        uint* gd = stackalloc uint[n];
        for (int k = 0; k < n; k++)
        {
            flags[k] = (uint)families[k].queueFlags;
            counts[k] = families[k].queueCount;
            VkExtent3D g = families[k].minImageTransferGranularity;
            gw[k] = g.width; gh[k] = g.height; gd[k] = g.depth;
        }
        return cxrs_vk_pick_transfer_family(flags, counts, gw, gh, gd, (nuint)n);
    }

    /// <summary>The device has a transfer queue the first fills go out on.</summary>
    internal bool HasTransfer => _transfer != null;

    /// <summary>Copies sent on the transfer queue so far.</summary>
    internal long Shipped => _shipped;

    /// <summary>Send the pending first fills on the transfer queue ahead of the graphics submit being recorded.</summary>
    private void Ship()
    {
        UploadState u = _upload;
        if (_transfer is not QueueLane t || !u.Pending) return;
        u.Sent.Clear(); u.Left.Clear(); u.Mipped.Clear(); u.Seen.Clear(); u.Released.Clear();
        foreach (PendingCopy p in u.Copies)
            if (p.Mips) u.Mipped.Add(p.Image.Value);
        foreach (PendingCopy p in u.Copies)
        {
            if (!FirstFill(p, u.Mipped, out VkImg? img)) { u.Left.Add(p); continue; }
            u.Sent.Add(p);
            if (img != null && u.Seen.Add(p.Image.Value)) u.Released.Add((p.Image, img));
        }
        if (u.Sent.Count == 0 && u.Zero.Count == 0) return;
        if (TakeSlot(TimelineLane.Transfer, t.Slots, t.SlotLane, t.Pool, t.Timeline) is not Slot s) return;
        VkCommandBuffer cb = s.Cmd;
        _vkd.vkResetCommandBuffer(cb, 0);
        var bi = new VkCommandBufferBeginInfo { flags = VkCommandBufferUsageFlags.OneTimeSubmit };
        _vkd.vkBeginCommandBuffer(cb, &bi);
        CopyOrder(cb);
        foreach (BufferId z in u.Zero) if (_buffers.TryGet(z.Value, out VkBuf? b)) _vkd.vkCmdFillBuffer(cb, b.Buffer, 0, WholeSize, 0);
        if (u.Zero.Count > 0) CopyOrder(cb);
        Barriers(cb, release: false);
        u.Seen.Clear();
        foreach (PendingCopy p in u.Sent)
        {
            if (!p.Buffer.IsNull)
            {
                if (!_buffers.TryGet(p.Buffer.Value, out VkBuf? b)) continue;
                if (!u.Seen.Add(p.Buffer.Value)) { CopyOrder(cb); u.Seen.Clear(); u.Seen.Add(p.Buffer.Value); }
                var region = new VkBufferCopy { srcOffset = p.SrcOffset, dstOffset = (ulong)p.DstOffset, size = p.Bytes };
                _vkd.vkCmdCopyBuffer(cb, p.Src, b.Buffer, 1, &region);
                continue;
            }
            if (!_images.TryGet(p.Image.Value, out VkImg img)) continue;
            VkBufferImageCopy r = Region(p, img);
            _vkd.vkCmdCopyBufferToImage(cb, p.Src, img.Image, VkImageLayout.TransferDstOptimal, 1, &r);
        }
        Barriers(cb, release: true);
        _vkd.vkEndCommandBuffer(cb);

        VkResult sent = TransferSubmit(t, cb, out long signalled);
        if (sent != VkResult.Success) { Fault($"the transfer queue refused its fills ({sent}): the graphics queue makes them"); return; }
        cxrs_vk_slot_lane_mark_done(t.SlotLane, (uint)s.Index, signalled);
        _shipped += u.Sent.Count;
        foreach ((ImageId id, VkImg img) in u.Released)
        {
            img.Layout = VkImageLayout.TransferDstOptimal;
            img.Written = false;
            u.Acquire.Add(id);
        }
        u.Copies.Clear();
        u.Copies.AddRange(u.Left);
        u.Zero.Clear();
    }

    /// <summary>Is <paramref name="p"/> a first fill the transfer queue may make?</summary>
    private bool FirstFill(in PendingCopy p, HashSet<uint> mipped, out VkImg? img)
    {
        img = null;
        if (p.Mips) { mipped.Add(p.Image.Value); return false; }
        if (!p.Buffer.IsNull)
            return _buffers.TryGet(p.Buffer.Value, out VkBuf? b)
                && cxrs_vk_barriers_buf_epoch(_barriers, b.Slot) < 0
                && b.Desc.Memory != MemoryKind.Readback;
        if (mipped.Contains(p.Image.Value) || !_images.TryGet(p.Image.Value, out VkImg i) || i.Layout != VkImageLayout.Undefined
            || (i.Desc.Use & ImageUse.Async) != 0 || i.Desc.Fmt.IsDepth())
            return false;
        img = i;
        return true;
    }

    /// <summary>Every transfer write before it ordered before every transfer access after it, on <paramref name="cb"/>.</summary>
    private void CopyOrder(VkCommandBuffer cb)
    {
        var mb = new VkMemoryBarrier2
        {
            srcStageMask = VkPipelineStageFlags2.AllTransfer, srcAccessMask = VkAccessFlags2.TransferWrite,
            dstStageMask = VkPipelineStageFlags2.AllTransfer, dstAccessMask = VkAccessFlags2.TransferRead | VkAccessFlags2.TransferWrite,
        };
        var di = new VkDependencyInfo { memoryBarrierCount = 1, pMemoryBarriers = &mb };
        _vkd.vkCmdPipelineBarrier2(cb, &di);
        _barrierN++;
    }

    /// <summary>Every released image on <paramref name="cb"/>, as one call.</summary>
    private void Barriers(VkCommandBuffer cb, bool release)
    {
        UploadState u = _upload;
        if (u.Released.Count == 0) return;
        if (u.Bars.Length < u.Released.Count) u.Bars = new VkImageMemoryBarrier2[u.Released.Count * 2];
        for (int i = 0; i < u.Released.Count; i++)
        {
            VkImg img = u.Released[i].Img;
            if (release) { u.Bars[i] = Handover(img, acquire: false); continue; }
            u.Bars[i] = Whole(img);
            u.Bars[i].dstStageMask = VkPipelineStageFlags2.AllTransfer;
            u.Bars[i].dstAccessMask = VkAccessFlags2.TransferWrite;
            u.Bars[i].oldLayout = VkImageLayout.Undefined;
            u.Bars[i].newLayout = VkImageLayout.TransferDstOptimal;
        }
        fixed (VkImageMemoryBarrier2* ib = u.Bars)
        {
            var di = new VkDependencyInfo { imageMemoryBarrierCount = (uint)u.Released.Count, pImageMemoryBarriers = ib };
            _vkd.vkCmdPipelineBarrier2(cb, &di);
        }
        _barrierN++;
    }

    /// <summary>The whole of <paramref name="img"/> handed from the transfer family to the graphics one.</summary>
    private VkImageMemoryBarrier2 Handover(VkImg img, bool acquire)
    {
        VkImageMemoryBarrier2 b = Whole(img);
        b.oldLayout = VkImageLayout.TransferDstOptimal;
        b.newLayout = Settled(img.Desc.Use);
        b.srcQueueFamilyIndex = _transfer!.Family;
        b.dstQueueFamilyIndex = _family;
        if (!acquire) { b.srcStageMask = VkPipelineStageFlags2.AllTransfer; b.srcAccessMask = VkAccessFlags2.TransferWrite; }
        else if (b.newLayout == VkImageLayout.ShaderReadOnlyOptimal) { b.dstStageMask = ShaderStages | _meshStages; b.dstAccessMask = VkAccessFlags2.ShaderSampledRead; }
        else { b.dstStageMask = VkPipelineStageFlags2.AllTransfer; b.dstAccessMask = VkAccessFlags2.TransferWrite; }
        return b;
    }
}
