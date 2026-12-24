using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>What the device reports about itself: memory, timing, residency and the async transfer lane's counters,
/// each read from Rust. The takes reuse their lists, so a periodic line allocates only the labels it names.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Entries one named take reads; labels past it are dropped from that take.</summary>
    private const int TakeCap = 256;
    /// <summary>Bytes of label text one named take reads.</summary>
    private const int TakeNamesCap = 16 << 10;

    // ---- memory -----------------------------------------------------------------------------------------------

    /// <summary>The words every VRAM cap line starts with.</summary>
    internal const string CapPrefix = "[vram] cap ";
    internal static string CapTag(int mib) => $"{CapPrefix}{mib}MiB";
    internal const string NoCapTag = CapPrefix + "none";
    internal const string PriorityOnTag = "[vram] priority high=targets,shadows,arena low=textures";
    internal const string PriorityAbsentTag = "[vram] priority absent";
    internal const string NoRoomTag = "[vram] no heap room";
    internal const string SystemRamTag = "[vram] in system RAM";

    /// <summary>One block of the staging pool, which every upload that fits one is copied into.</summary>
    internal const ulong UploadBlockBytes = 8ul << 20;

    /// <summary>What the device-local heaps use, their budget and their size, bytes: the budget alone, without the
    /// walk over Alloy's allocations <see cref="DeviceLocalBytes"/> makes for its held figure.</summary>
    internal void DeviceLocalBudget(out long usage, out long budget, out long size)
    {
        long u = 0, b = 0, s = 0;
        if (!Ok(cxrs_vk_mem_device_local_budget(_dev, &u, &b, &s))) (u, b, s) = (0, 0, 0);
        (usage, budget, size) = (u, b, s);
    }

    /// <summary>What the device-local heaps hold, their budget, their size and what Alloy's own allocations in them
    /// take, bytes, as the allocator sees them, so under <c>alloy.vramcap</c> the size and budget are the cap's.</summary>
    internal void DeviceLocalBytes(out long usage, out long budget, out long size, out long held)
    {
        DeviceLocalFfi d = default;
        cxrs_vk_mem_device_local(_dev, &d);
        (usage, budget, size, held) = (d.Usage, d.Budget, d.Size, d.Held);
    }

    /// <summary>Bytes of device-local blocks VMA keeps from the driver, used or not.</summary>
    internal long DeviceBlockBytes() => cxrs_vk_mem_device_blocks(_dev);

    /// <summary>Bytes VMA holds on heaps that are not device-local: system RAM no VRAM figure counts.</summary>
    internal long HostHeldBytes() => cxrs_vk_mem_host_held(_dev);

    /// <summary>The largest device-local heap: its size, the blocks VMA took from it and the bytes allocated in them.</summary>
    internal void LargestHeap(out long size, out long blocks, out long held)
    {
        LargestHeapFfi h = default;
        cxrs_vk_mem_largest_heap(_dev, &h);
        (size, blocks, held) = (h.Size, h.Blocks, h.Held);
    }

    /// <summary>The size of each device-local heap in bytes, in heap order (each heap's share of a cap). Cold.</summary>
    internal long[] DeviceLocalHeapSizes()
    {
        const int maxHeaps = 16;   // VK_MAX_MEMORY_HEAPS
        var sizes = new long[maxHeaps];
        int n;
        fixed (long* p = sizes) n = (int)Math.Min(cxrs_vk_mem_heap_sizes(_dev, p, maxHeaps), maxHeaps);
        return sizes[..n];
    }

    /// <summary>The allocations VMA holds on every heap and their bytes, counted now. Cold.</summary>
    internal (long Count, long Bytes) Allocations
    {
        get
        {
            long count = 0, bytes = 0;
            return Ok(cxrs_vk_mem_allocations(_dev, &count, &bytes)) ? (count, bytes) : (0, 0);
        }
    }

    /// <summary>Every live allocation summed by its label, largest first, past <paramref name="n"/> folded into one
    /// row. Cold.</summary>
    internal string Owners(int n)
    {
        byte* first = stackalloc byte[4096];
        nuint len = cxrs_vk_mem_owners(_dev, n, first, 4096);
        if (len <= 4096) return Utf8(first, len);
        var more = new byte[(int)len];
        fixed (byte* p = more) len = cxrs_vk_mem_owners(_dev, n, p, (nuint)more.Length);
        fixed (byte* p = more) return Utf8(p, Math.Min(len, (nuint)more.Length));
    }

    /// <summary>The <paramref name="n"/> largest allocations by their bytes, each named by its label (an alias group by
    /// its group), largest first. Empty for <paramref name="n"/> of 0 or less. Cold.</summary>
    internal (string Name, long Bytes)[] Largest(int n)
    {
        if (n <= 0) return [];
        n = Math.Min(n, TakeCap);
        NamedEntryFfi* e = stackalloc NamedEntryFfi[n];
        byte* names = stackalloc byte[TakeNamesCap];
        int got = (int)Math.Min(cxrs_vk_mem_largest(_dev, e, (nuint)n, names, TakeNamesCap), (nuint)n);
        var top = new (string Name, long Bytes)[got];
        // Rust writes an allocation's bytes as the entry's value; its count is unused here
        for (int i = 0; i < got; i++) top[i] = (NameOf(e[i], names), (long)e[i].Value);
        return top;
    }

    /// <summary>Bytes of this device's allocations in system RAM, upload and readback buffers left out. Rust warns
    /// once, to the extender log, about each one that was not there at the last call. Cold.</summary>
    internal long SystemRamBytes() => cxrs_vk_mem_system_ram_bytes(_dev);

    /// <summary>The image's memory sits on a heap that is not device-local. False for a stale id or a window image.</summary>
    internal bool InSystemRam(ImageId i) => !i.IsNull && cxrs_vk_img_in_system_ram(_dev, i.Value) != 0;

    /// <summary>The buffer's memory sits on a heap that is not device-local. False for a stale id.</summary>
    internal bool InSystemRam(BufferId b) => !b.IsNull && cxrs_vk_buf_in_system_ram(_dev, b.Value) != 0;

    /// <summary>The staging blocks held, both rings, and their bytes, in use and spare: the budget is measured
    /// against this. Rust counts the blocks themselves (an upload too large for one block holds a block of its own).</summary>
    internal (int Blocks, ulong Bytes) Staging
    {
        get
        {
            int blocks = 0;
            long held = 0, inFlight = 0;
            if (!Ok(cxrs_vk_mem_staging(_dev, &blocks, &held, &inFlight)) || held <= 0) return (0, 0);
            return (blocks, (ulong)held);
        }
    }

    /// <summary>Times image <paramref name="i"/> moved back to device memory: an owner that sees it change remakes the
    /// contents the move started over. Zero for a stale id.</summary>
    internal int MovesOf(ImageId i) => i.IsNull ? 0 : cxrs_vk_img_moves(_dev, i.Value);

    private static string NameOf(in NamedEntryFfi e, byte* names)
        => e.NameOff + (ulong)e.NameLen > TakeNamesCap ? "" : Utf8(names + e.NameOff, e.NameLen);

    // ---- residency --------------------------------------------------------------------------------------------

    /// <summary>Frames between move-back tries.</summary>
    internal const int MoveBackPeriod = 300;

    /// <summary>The move-back check every frame runs once, then the residents' frame end.</summary>
    internal void MoveBackCheck()
    {
        if (!OnThread("MoveBackCheck")) return;
        cxrs_vk_res_move_back_check(_dev);
        Residents?.FrameEnd();
    }

    /// <summary>One of these images moved back to device memory since <paramref name="seen"/> was latched, which it now
    /// is: their owner remakes what they held. A null id counts no moves.</summary>
    internal bool MovedBack(ref int seen, ImageId a, ImageId b = default, ImageId c = default, ImageId d = default)
    {
        uint* ids = stackalloc uint[4] { a.Value, b.Value, c.Value, d.Value };
        int s = seen;
        bool moved = cxrs_vk_res_moved_back(_dev, &s, ids, 4) != 0;
        seen = s;
        return moved;
    }

    /// <summary>Image <paramref name="i"/> remade in device memory now, as a move-back period remakes a spilled one;
    /// false for a stale id or no room.</summary>
    internal bool MoveBackForCheck(ImageId i)
    {
        byte moved = 0;
        return Ok(cxrs_vk_chk_move_back(_dev, i.Value, &moved)) && moved != 0;
    }

    /// <summary>The layout (a <c>VkImageLayout</c> value) the backend tracks image <paramref name="i"/> in; undefined
    /// (0) for a stale id.</summary>
    internal int LayoutForCheck(ImageId i)
    {
        int layout = 0;
        return Ok(cxrs_vk_chk_layout(_dev, i.Value, &layout)) ? layout : 0;
    }

    /// <summary>Move-back checks run on this device.</summary>
    internal long MoveBackChecks => cxrs_vk_res_move_back_checks(_dev);

    /// <summary>Frames ended on this device: the move-back check counts one each, so it is the residency clock.</summary>
    internal long Frame => Fake?.Heap?.Frame ?? MoveBackChecks;

    /// <summary>Move-back tries this device has made.</summary>
    internal int MoveBackTries => cxrs_vk_res_move_back_tries(_dev);

    // ---- timing -----------------------------------------------------------------------------------------------

    private bool _timeFrame, _timeOps;

    /// <summary>Time every graphics submit while set: the frame's own, so a copy or a check submitted outside it is
    /// never banked.</summary>
    internal bool TimeFrame
    {
        get => _timeFrame;
        set { _timeFrame = value; cxrs_vk_time_set(_dev, B(_timeFrame), B(_timeOps)); }
    }

    /// <summary>Read a CPU timestamp per recorded command while <see cref="TimeFrame"/> is set.</summary>
    internal bool TimeOps
    {
        get => _timeOps;
        set { _timeOps = value; cxrs_vk_time_set(_dev, B(_timeFrame), B(_timeOps)); }
    }

    /// <summary>The period's pipeline line; starts the next period.</summary>
    internal string PipelinePeriod() => Text(_dev, &cxrs_vk_dev_pipeline_period);

    /// <summary>Milliseconds blocked on the timeline, on the swapchain acquire, and in low-latency sleep since the
    /// last take.</summary>
    internal void TakeWaitMs(out double gpu, out double acquire, out double sleep)
    {
        WaitMsFfi w = default;
        cxrs_vk_time_take_wait(_dev, &w);
        (gpu, acquire, sleep) = (w.Gpu, w.Acquire, w.Sleep);
    }

    /// <summary>Milliseconds blocked on the timeline and on the swapchain acquire since the last take.</summary>
    internal void TakeWaitMs(out double gpu, out double acquire) => TakeWaitMs(out gpu, out acquire, out _);

    /// <summary>Milliseconds spent translating recorded lists since the last take, with the bind sets (newly written,
    /// pools retired), draws, lists and barrier calls they carried.</summary>
    internal double TakeTranslateMs(out int sets, out int made, out int retired, out int draws, out int lists, out int barriers)
    {
        TranslateMsFfi t = default;
        cxrs_vk_time_take_translate(_dev, &t);
        (sets, made, retired, draws, lists, barriers) = (t.Sets, t.Made, t.Retired, t.Draws, t.Lists, t.Barriers);
        return t.Ms;
    }

    /// <summary>The frame's submits are all made: count it, bank it, and time nothing after it.</summary>
    internal void FrameTimed() => cxrs_vk_time_frame_timed(_dev);

    /// <summary>The GPU time banked since the last take per timed frame, and how many frames; 0 when none were.</summary>
    internal double TakeGpuMs(out int n)
    {
        double ms = 0;
        int frames = 0;
        cxrs_vk_time_take_gpu(_dev, &ms, &frames);
        n = frames;
        return ms;
    }

    /// <summary>Sub-phase ticks of one graphics submit.</summary>
    internal struct SubmitPhaseTicks
    {
        public long SubmitHeld, Slot, SwapOpt, Flush, BeginOther, Body, Trim, Finish;
    }

    /// <summary>Sub-phase ticks of the last graphics <see cref="HoldForPresent"/> or <see cref="Submit(CommandList)"/>.</summary>
    internal SubmitPhaseTicks LastSubmitTicks
    {
        get
        {
            SubmitPhaseTicksFfi p = default;
            cxrs_vk_time_phases(_dev, &p);
            return new SubmitPhaseTicks
            {
                SubmitHeld = p.SubmitHeld, Slot = p.Slot, SwapOpt = p.SwapOpt, Flush = p.Flush,
                BeginOther = p.BeginOther, Body = p.Body, Trim = p.Trim, Finish = p.Finish,
            };
        }
    }

    /// <summary>One pass label's accumulated GPU milliseconds since the last take.</summary>
    internal readonly record struct PassCost(string Label, double Ms);

    /// <summary>One op's translation since the last take: its milliseconds and its commands.</summary>
    internal readonly record struct OpCost(Op Op, double Ms, int N);

    /// <summary>One buffer label's <see cref="Op.UpdateBuffer"/> traffic since the last take.</summary>
    internal readonly record struct UploadTop(string Label, long Bytes, int Calls);

    /// <summary>Ops a recorded list carries, the length <see cref="TakeOps(Span{OpCost}, out double)"/> fills.</summary>
    internal const int OpCount = VkNative.OpCount;

    private readonly List<PassCost> _passTop = new(32);
    private readonly List<UploadTop> _upTop = new(32);

    /// <summary>Per-label GPU milliseconds banked since the last take, costliest first (reused by the next take).</summary>
    internal List<PassCost> TakePassMs()
    {
        _passTop.Clear();
        NamedEntryFfi* e = stackalloc NamedEntryFfi[TakeCap];
        byte* names = stackalloc byte[TakeNamesCap];
        int n = (int)Math.Min(cxrs_vk_time_take_passes(_dev, e, TakeCap, names, TakeNamesCap), TakeCap);
        for (int i = 0; i < n; i++) _passTop.Add(new PassCost(NameOf(e[i], names), e[i].Value));
        _passTop.Sort(static (x, y) => y.Ms.CompareTo(x.Ms));
        return _passTop;
    }

    /// <summary>Bytes written inline and through staging since the last take, the most any one timed frame wrote, and
    /// every label the updates wrote, the most bytes first (reused by the next take).</summary>
    internal List<UploadTop> TakeUploads(out long inlined, out long staged, out long peak)
    {
        _upTop.Clear();
        NamedEntryFfi* e = stackalloc NamedEntryFfi[TakeCap];
        byte* names = stackalloc byte[TakeNamesCap];
        UploadTotalsFfi t = default;
        int n = (int)Math.Min(cxrs_vk_time_take_uploads(_dev, e, TakeCap, names, TakeNamesCap, &t), TakeCap);
        for (int i = 0; i < n; i++) _upTop.Add(new UploadTop(NameOf(e[i], names), (long)e[i].Value, (int)e[i].Count));
        _upTop.Sort(static (x, y) => y.Bytes.CompareTo(x.Bytes));
        (inlined, staged, peak) = (t.Inlined, t.Staged, t.Peak);
        return _upTop;
    }

    /// <summary>Each op's translation since the last take into <paramref name="into"/>, indexed by the op, and the
    /// most any one timed frame spent translating.</summary>
    internal void TakeOps(Span<OpCost> into, out double peakMs) => TakeOps(into, out _, out peakMs);

    /// <summary>Each op's translation since the last take into <paramref name="into"/> (at least <see cref="OpCount"/>
    /// long), the sampled frames, and the most any one timed frame spent translating.</summary>
    internal void TakeOps(Span<OpCost> into, out int frames, out double peakMs)
    {
        OpCostFfi* ops = stackalloc OpCostFfi[OpCount];
        int f = 0;
        double peak = 0;
        int n = (int)Math.Min(cxrs_vk_time_take_ops(_dev, ops, OpCount, &f, &peak), (nuint)OpCount);
        into[..Math.Min(into.Length, OpCount)].Clear();
        for (int i = 0; i < n; i++)
            if (ops[i].Op < into.Length) into[ops[i].Op] = new OpCost((Op)ops[i].Op, ops[i].Ms, ops[i].N);
        frames = f;
        peakMs = peak;
    }

    // ---- async transfer lane ----------------------------------------------------------------------------------

    /// <summary>Async streaming transfer batches submitted so far.</summary>
    internal long AsyncTransferBatches => cxrs_vk_xfer_batches(_dev);

    /// <summary>Copies sent on the transfer queue so far.</summary>
    internal long Shipped => cxrs_vk_xfer_shipped(_dev);

    /// <summary>True when the async transfer staging lane can accept <paramref name="bytes"/> without blocking.</summary>
    internal bool HasAsyncStagingRoom(long bytes) => Fake?.Heap is { } h ? h.HasStaging(bytes) : cxrs_vk_xfer_has_room(_dev, bytes) != 0;

    /// <summary>Stage one mip level into the asynchronous transfer lane without blocking. False when staging is full
    /// (the caller defers) or the call was refused.</summary>
    internal bool UploadAsync(ImageId i, int mip, int layer, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("UploadAsync")) return false;
        if (Fake?.Heap is { } heap) return heap.Stage(i.Value, mip, bytes);
        fixed (byte* p = bytes) return cxrs_vk_xfer_upload(_dev, i.Value, mip, layer, p, (nuint)bytes.Length) == (byte)VkStatus.Ok;
    }

    /// <summary>Record <paramref name="tag"/> for the image whose levels were just staged into the current batch;
    /// <see cref="PollAsyncTransfers"/> returns it once the transfer completes.</summary>
    internal void TagAsyncUpload(uint tag)
    {
        if (Fake?.Heap is { } heap) heap.Tag(tag);
        else if (OnThread("TagAsyncUpload")) cxrs_vk_xfer_tag(_dev, tag);
    }

    /// <summary>Drop any uncommitted async copies for <paramref name="i"/> when a multi-mip upload aborted mid-chain.</summary>
    internal void CancelAsyncImage(ImageId i)
    {
        if (Fake?.Heap is { } heap) heap.Cancel(i.Value);
        else if (OnThread("CancelAsyncImage")) cxrs_vk_xfer_cancel_image(_dev, i.Value);
    }

    /// <summary>Tags one transfer submit or poll reads back.</summary>
    private readonly uint[] _xferTags = new uint[1024];

    /// <summary>Submit every async texture copy staged this frame on the transfer queue. When it fails, the staged tags
    /// Rust hands back are appended to <paramref name="failedTags"/>, so their owners upload them again.</summary>
    internal bool SubmitAsyncTransfers(List<uint>? failedTags = null)
    {
        if (!OnThread("SubmitAsyncTransfers")) return false;
        if (Fake?.Heap is { } heap) return heap.Send(failedTags);
        nuint failed = 0;
        byte s;
        fixed (uint* t = _xferTags) s = cxrs_vk_xfer_submit(_dev, t, (nuint)_xferTags.Length, &failed);
        failed = Math.Min(failed, (nuint)_xferTags.Length);
        for (nuint i = 0; i < failed && failedTags != null; i++) failedTags.Add(_xferTags[i]);
        return s == (byte)VkStatus.Ok && failed == 0;
    }

    /// <summary>Non-blocking poll of completed async transfer batches: their tags appended to
    /// <paramref name="completedTags"/>; returns how many.</summary>
    internal int PollAsyncTransfers(List<uint> completedTags)
    {
        if (!OnThread("PollAsyncTransfers")) return 0;
        if (Fake?.Heap is { } heap) return heap.Poll(completedTags);
        int added = 0;
        nuint n;
        do
        {
            fixed (uint* t = _xferTags) n = cxrs_vk_xfer_poll(_dev, t, (nuint)_xferTags.Length);
            n = Math.Min(n, (nuint)_xferTags.Length);
            for (nuint i = 0; i < n; i++) completedTags.Add(_xferTags[i]);
            added += (int)n;
        } while (n == (nuint)_xferTags.Length);
        return added;
    }

    // ---- device checks ----------------------------------------------------------------------------------------

    /// <summary>Both copies on this device, against Rust's hand-made fixture; logged.</summary>
    internal void CopyDeviceCheck(ExtenderLog log) => DeviceCheck(log, "copy", &cxrs_vk_chk_copy_device);

    /// <summary>The translation counters against Rust's hand-made lists; logged.</summary>
    internal void TallyDeviceCheck(ExtenderLog log) => DeviceCheck(log, "tally", &cxrs_vk_chk_tally_device);

    private void DeviceCheck(ExtenderLog log, string what, delegate*<IntPtr, byte*, nuint, nuint*, byte*, byte> check)
    {
        if (!OnThread(what + " check")) return;
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        byte passed = 0;
        byte s = check(_dev, why, WhyCap, &len, &passed);
        string text = Utf8(why, Math.Min(len, (nuint)WhyCap));
        if (s == (byte)VkStatus.Ok && passed != 0) log.Info($"VkBackend: {what} check PASSED {text}");
        // "SelfCheck" is the word tools/selfcheck/verdict.sh fails a run on: without it a failed device check passed the suite
        else log.Always($"VkBackend.DeviceCheck.SelfCheck FAILED: {what} check ({(VkStatus)s}) {text}");
    }
}
