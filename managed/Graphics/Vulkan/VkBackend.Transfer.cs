using System;
using System.Collections.Generic;
using CX.Framework;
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
    private long _asyncBatches;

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

    private sealed class AsyncBatch
    {
        public long TransferAt;
        public ulong BlockBytes;
        public readonly List<UploadBlock> Blocks = new();
        public readonly List<ImageId> Images = new();
        public readonly List<uint> Tags = new();
    }

    private sealed class AsyncUploadState
    {
        public readonly List<UploadBlock> Blocks = new();
        public readonly List<UploadBlock> Spare = new();
        public readonly List<PendingCopy> Copies = new();
        public readonly HashSet<uint> Seen = new();
        public readonly List<(ImageId Id, VkImg Img)> Images = new();
        public readonly List<uint> Tags = new();
        public readonly List<AsyncBatch> InFlight = new();
        public readonly Stack<AsyncBatch> BatchPool = new();
        public VkImageMemoryBarrier2[] Bars = new VkImageMemoryBarrier2[16];
        public ulong OpenBytes;
        public ulong InFlightBytes;
    }

    private readonly AsyncUploadState _asyncUpload = new();

    /// <summary>Copies sent on the transfer queue so far.</summary>
    internal long Shipped => _shipped;

    /// <summary>Async streaming transfer batches submitted so far.</summary>
    internal long AsyncTransferBatches => _asyncBatches;

    /// <summary>True when the async transfer staging lane can accept <paramref name="bytes"/> without blocking.</summary>
    internal bool HasAsyncStagingRoom(long bytes)
    {
        AsyncUploadState a = _asyncUpload;
        return RustHost.P16VkHasAsyncStagingRoom(_transfer != null, a.InFlight.Count, a.Blocks.Count, a.InFlightBytes, a.OpenBytes, bytes);
    }

    /// <summary>Stage one mip level into the asynchronous transfer lane without blocking the graphics queue or
    /// waiting on staging. Returns false cleanly when staging room is currently full so the caller may defer.</summary>
    internal bool UploadAsync(ImageId i, int mip, int layer, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("UploadAsync") || _transfer == null) return false;
        if (!_images.TryGet(i.Value, out VkImg img)) return Fault("UploadAsync: stale image");
        if (!RustHost.P16VkAsyncUploadImageEligible(img.Group != null, (ushort)img.Desc.Use, (byte)img.Desc.Fmt, (uint)img.Layout))
            return false;
        if (CopyMissing(img.Desc.Use, false) is { } why) return Fault($"UploadAsync into {img.Desc.Label}: it {why}");
        if (mip < 0 || mip >= img.Desc.Mips || bytes.Length != LevelBytes(img.Desc, mip))
            return Fault($"UploadAsync into {img.Desc.Label}: {bytes.Length} bytes for mip {mip}, which holds {LevelBytes(img.Desc, Math.Clamp(mip, 0, img.Desc.Mips - 1))}");
        if (!StageAsync(bytes, out VkBuffer src, out ulong at)) return false;
        _asyncUpload.Copies.Add(new PendingCopy(i, default, mip, layer, 0, src, at, (ulong)bytes.Length, false));
        if (_asyncUpload.Seen.Add(i.Value)) _asyncUpload.Images.Add((i, img));
        return true;
    }

    /// <summary>Record caller tag <paramref name="tag"/> for the image whose levels were just staged into the
    /// current async batch; returned by <see cref="PollAsyncTransfers"/> once the transfer timeline completes.</summary>
    internal void TagAsyncUpload(uint tag)
    {
        if (!OnThread("TagAsyncUpload")) return;
        _asyncUpload.Tags.Add(tag);
    }

    /// <summary>Drop any uncommitted async copies for <paramref name="i"/> when a multi-mip upload aborted mid-chain.</summary>
    internal void CancelAsyncImage(ImageId i)
    {
        if (!OnThread("CancelAsyncImage")) return;
        AsyncUploadState a = _asyncUpload;
        if (!a.Seen.Remove(i.Value)) return;
        for (int k = a.Copies.Count - 1; k >= 0; k--)
            if (a.Copies[k].Image.Value == i.Value) a.Copies.RemoveAt(k);
        for (int k = a.Images.Count - 1; k >= 0; k--)
            if (a.Images[k].Id.Value == i.Value) a.Images.RemoveAt(k);
    }

    private bool StageAsync(ReadOnlySpan<byte> bytes, out VkBuffer src, out ulong at)
    {
        src = default; at = 0;
        ulong len = (ulong)bytes.Length;
        AsyncUploadState a = _asyncUpload;
        UploadBlock? b = a.Blocks.Count > 0 ? a.Blocks[^1] : null;
        if (b == null || !Bounds.Inside(b.Used, len, b.Size))
        {
            b = OpenAsync(len);
            if (b == null) return false;
            b.Used = 0;
            a.Blocks.Add(b);
            a.OpenBytes += b.Size;
        }
        src = b.Buffer; at = b.Used;
        if (!CopyIntoUploadBlock(b, at, bytes)) return false;
        b.Used = RustHost.P16VkAlignUploadCursor(at, len);
        return true;
    }

    /// <summary>Non-blocking staging block acquisition for the async transfer lane: checks already-completed async
    /// spares, then passed sync spares, then a fresh block within <see cref="StagingBudget"/>; never calls
    /// <see cref="WaitFor"/>.</summary>
    private UploadBlock? OpenAsync(ulong len)
    {
        AsyncUploadState a = _asyncUpload;
        for (int k = a.Spare.Count - 1; k >= 0; k--)
        {
            if (a.Spare[k].Size < len) continue;
            UploadBlock got = a.Spare[k];
            a.Spare.RemoveAt(k);
            return got;
        }
        UploadBlock? syncSpare = Reuse(len, wait: false);
        if (syncSpare != null) return syncSpare;
        UploadBlock? fresh = Make(len);
        if (fresh != null) return fresh;
        // Try giving up idle spares (async first, then passed sync) without blocking.
        while (GiveUpAsync() || GiveUp())
        {
            fresh = Make(len);
            if (fresh != null) return fresh;
        }
        return null;
    }

    private bool GiveUpAsync()
    {
        List<UploadBlock> spare = _asyncUpload.Spare;
        if (spare.Count == 0) return false;
        UploadBlock oldest = spare[0];
        spare.RemoveAt(0);
        Vma.vmaDestroyBuffer(_vma, oldest.Buffer, oldest.Alloc);
        return true;
    }

    private void TrimAsyncStaging(int limit = MaxTrimBlocksPerSubmit)
    {
        List<UploadBlock> spare = _asyncUpload.Spare;
        int freed = 0;
        for (int k = spare.Count - 1; k >= 0 && freed < limit; k--)
        {
            if (!RustHost.P16VkStagingSpareIdle(_submits, spare[k].At)) continue;
            Vma.vmaDestroyBuffer(_vma, spare[k].Buffer, spare[k].Alloc);
            spare.RemoveAt(k);
            freed++;
        }
    }

    private void AddAsyncOwnStaging(ref int blocks, ref ulong bytes)
    {
        AsyncUploadState a = _asyncUpload;
        foreach (UploadBlock b in a.Blocks) if (b.Own) { blocks++; bytes += b.Size; }
        foreach (UploadBlock b in a.Spare) if (b.Own) { blocks++; bytes += b.Size; }
        foreach (AsyncBatch batch in a.InFlight)
            foreach (UploadBlock b in batch.Blocks) if (b.Own) { blocks++; bytes += b.Size; }
    }

    private void DisposeAsyncUploads()
    {
        AsyncUploadState a = _asyncUpload;
        foreach (UploadBlock b in a.Blocks) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
        foreach (UploadBlock b in a.Spare) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
        foreach (AsyncBatch batch in a.InFlight)
        {
            foreach (UploadBlock b in batch.Blocks) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
            batch.Blocks.Clear();
            batch.Images.Clear();
            batch.Tags.Clear();
        }
        a.Blocks.Clear();
        a.Spare.Clear();
        a.InFlight.Clear();
        a.Copies.Clear();
        a.Seen.Clear();
        a.Images.Clear();
        a.Tags.Clear();
        a.OpenBytes = 0;
        a.InFlightBytes = 0;
    }

    /// <summary>Submit every async texture copy staged this frame on the dedicated transfer queue without stalling
    /// the current graphics frame. If submission fails, any staged tags are appended to <paramref name="failedTags"/>.</summary>
    internal bool SubmitAsyncTransfers(List<uint>? failedTags = null)
    {
        if (!OnThread("SubmitAsyncTransfers")) return false;
        AsyncUploadState a = _asyncUpload;
        if (_transfer is not QueueLane t || a.Copies.Count == 0)
        {
            if (a.Blocks.Count > 0)
            {
                foreach (UploadBlock b in a.Blocks) { b.At = _submits; a.Spare.Add(b); }
                a.Blocks.Clear();
                a.OpenBytes = 0;
            }
            a.Images.Clear();
            a.Seen.Clear();
            a.Tags.Clear();
            return false;
        }
        if (TakeSlot(TimelineLane.Transfer, t.Slots, t.SlotLane, t.Pool, t.Timeline) is not Slot s)
        {
            AbortPendingAsyncBatch(a, failedTags);
            return false;
        }
        VkCommandBuffer cb = s.Cmd;
        _vkd.vkResetCommandBuffer(cb, 0);
        var bi = new VkCommandBufferBeginInfo { flags = VkCommandBufferUsageFlags.OneTimeSubmit };
        _vkd.vkBeginCommandBuffer(cb, &bi);
        AsyncBarriers(cb, release: false);
        foreach (PendingCopy p in a.Copies)
        {
            if (!_images.TryGet(p.Image.Value, out VkImg img)) continue;
            VkBufferImageCopy r = Region(p, img);
            _vkd.vkCmdCopyBufferToImage(cb, p.Src, img.Image, VkImageLayout.TransferDstOptimal, 1, &r);
        }
        AsyncBarriers(cb, release: true);
        _vkd.vkEndCommandBuffer(cb);

        VkResult sent = AsyncTransferSubmit(t, cb, out long signalled);
        if (sent != VkResult.Success)
        {
            Fault($"the transfer queue refused an async texture batch ({sent})");
            AbortPendingAsyncBatch(a, failedTags);
            return false;
        }
        cxrs_vk_slot_lane_mark_done(t.SlotLane, (uint)s.Index, signalled);
        _shipped += a.Copies.Count;
        _asyncBatches++;

        AsyncBatch batch = a.BatchPool.Count > 0 ? a.BatchPool.Pop() : new AsyncBatch();
        batch.TransferAt = signalled;
        batch.BlockBytes = a.OpenBytes;
        batch.Blocks.AddRange(a.Blocks);
        foreach ((ImageId id, VkImg img) in a.Images)
        {
            img.Layout = VkImageLayout.TransferDstOptimal;
            img.Written = false;
            img.TransferAt = signalled;
            batch.Images.Add(id);
        }
        batch.Tags.AddRange(a.Tags);
        a.InFlight.Add(batch);
        a.InFlightBytes += a.OpenBytes;

        a.Blocks.Clear();
        a.Copies.Clear();
        a.Seen.Clear();
        a.Images.Clear();
        a.Tags.Clear();
        a.OpenBytes = 0;
        return true;
    }

    private void AbortPendingAsyncBatch(AsyncUploadState a, List<uint>? failedTags)
    {
        if (failedTags != null) failedTags.AddRange(a.Tags);
        foreach (UploadBlock b in a.Blocks) { b.At = _submits; a.Spare.Add(b); }
        a.Blocks.Clear();
        a.Copies.Clear();
        a.Seen.Clear();
        a.Images.Clear();
        a.Tags.Clear();
        a.OpenBytes = 0;
    }

    /// <summary>Non-blocking poll of completed async transfer batches: recycles their staging blocks, queues
    /// queue-family acquire barriers + zero-wait transfer join on the next graphics submit, and appends completed
    /// tags to <paramref name="completedTags"/>.</summary>
    internal int PollAsyncTransfers(List<uint> completedTags)
    {
        if (!OnThread("PollAsyncTransfers")) return 0;
        AsyncUploadState a = _asyncUpload;
        if (_transfer is not QueueLane t) return 0;
        int added = 0;
        if (a.InFlight.Count > 0)
        {
            long done = RefreshLane(TimelineLane.Transfer, t.Timeline);
            int finished = 0;
            while (finished < a.InFlight.Count && a.InFlight[finished].TransferAt <= done)
            {
                AsyncBatch batch = a.InFlight[finished++];
                foreach (UploadBlock b in batch.Blocks) { b.At = _submits; a.Spare.Add(b); }
                a.InFlightBytes = RustHost.P16VkAsyncInflightBytesSub(a.InFlightBytes, batch.BlockBytes);
                bool anyLive = false;
                foreach (ImageId id in batch.Images)
                {
                    if (!_images.TryGet(id.Value, out _)) continue;
                    _upload.Acquire.Add(id);
                    anyLive = true;
                }
                if (anyLive) cxrs_vk_timeline_request_transfer_join(_tl, batch.TransferAt);
                foreach (uint tag in batch.Tags) { completedTags.Add(tag); added++; }
                batch.Blocks.Clear();
                batch.Images.Clear();
                batch.Tags.Clear();
                batch.BlockBytes = 0;
                batch.TransferAt = 0;
                a.BatchPool.Push(batch);
            }
            if (finished > 0) a.InFlight.RemoveRange(0, finished);
        }
        TrimAsyncStaging();
        return added;
    }

    private void AsyncBarriers(VkCommandBuffer cb, bool release)
    {
        AsyncUploadState a = _asyncUpload;
        if (a.Images.Count == 0) return;
        if (a.Bars.Length < a.Images.Count) a.Bars = new VkImageMemoryBarrier2[a.Images.Count * 2];
        int n = 0;
        for (int i = 0; i < a.Images.Count; i++)
        {
            if (!_images.TryGet(a.Images[i].Id.Value, out VkImg img)) continue;
            if (release) { a.Bars[n++] = Handover(img, acquire: false); continue; }
            VkImageMemoryBarrier2 bar = Whole(img);
            bar.dstStageMask = VkPipelineStageFlags2.AllTransfer;
            bar.dstAccessMask = VkAccessFlags2.TransferWrite;
            bar.oldLayout = VkImageLayout.Undefined;
            bar.newLayout = VkImageLayout.TransferDstOptimal;
            a.Bars[n++] = bar;
        }
        if (n == 0) return;
        fixed (VkImageMemoryBarrier2* ib = a.Bars)
        {
            var di = new VkDependencyInfo { imageMemoryBarrierCount = (uint)n, pImageMemoryBarriers = ib };
            _vkd.vkCmdPipelineBarrier2(cb, &di);
        }
        _barrierN++;
    }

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
        {
            bool bufFound = _buffers.TryGet(p.Buffer.Value, out VkBuf? b);
            long epoch = bufFound ? cxrs_vk_barriers_buf_epoch(_barriers, b!.Slot) : 0;
            byte mem = bufFound ? (byte)b!.Desc.Memory : (byte)0;
            return RustHost.P16VkFirstFillEligible(false, true, bufFound, epoch, mem, false, false, 0, 0, 0);
        }
        bool imgMipped = mipped.Contains(p.Image.Value);
        VkImg? i = null;
        bool imgFound = !imgMipped && _images.TryGet(p.Image.Value, out i);
        uint layout = imgFound ? (uint)i!.Layout : 0;
        ushort use = imgFound ? (ushort)i!.Desc.Use : (ushort)0;
        byte fmt = imgFound ? (byte)i!.Desc.Fmt : (byte)0;
        if (!RustHost.P16VkFirstFillEligible(false, false, false, 0, 0, imgMipped, imgFound, layout, use, fmt))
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
        RustP16VkHandoverScope scope = RustHost.P16VkHandoverBarrierScope(acquire, (uint)b.newLayout, (ulong)ShaderStages, (ulong)_meshStages);
        b.srcStageMask = (VkPipelineStageFlags2)scope.SrcStage;
        b.srcAccessMask = (VkAccessFlags2)scope.SrcAccess;
        b.dstStageMask = (VkPipelineStageFlags2)scope.DstStage;
        b.dstAccessMask = (VkAccessFlags2)scope.DstAccess;
        return b;
    }
}
