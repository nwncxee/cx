using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>Two timestamps per recording slot around its command buffer, read once the slot's submit has finished,
    /// so the read never waits; null when the queue cannot time. Nanoseconds a tick.</summary>
    private VkQueryPool _timePool, _passPool;
    private double _tickNs;
    private double _gpuMsSum;
    private bool _timing, _passTiming;

    /// <summary>Maximum top-level pass timestamp pairs recorded per graphics submit slot.</summary>
    private const int MaxPassPairs = 64, PassQueriesPerSlot = MaxPassPairs * 2;
    private const byte TracyGpuCtxGraphics = 1;
    private int _passSlot, _passLabelDepth;
    private bool _passLabelActive, _tracyWasConn;
    private uint _tracyConnGen;
    private readonly PassSlot[] _passSlots = MakePassSlots();
    private readonly Dictionary<ulong, PassLabelNode> _passLabelsByHash = [];
    private readonly Dictionary<string, double> _passMsByLabel = [];
    private readonly List<PassCost> _passTop = [];

    /// <summary>Time every graphics submit while set: the frame's own, so a copy or a check submitted outside it is never
    /// banked. Async submits are not timed; what they hide behind the graphics queue is off the frame's GPU time.</summary>
    internal bool TimeFrame;
    /// <summary>Read a CPU timestamp per recorded command while <see cref="TimeFrame"/> is set (gated off by default).</summary>
    internal bool TimeOps;
    /// <summary>Timed frames since the last take, which the banked submit times are averaged over.</summary>
    private int _gpuFrames, _opFrames;
    /// <summary>At least one timed recording read per-op timestamps in the current frame.</summary>
    private bool _opsTimed;
    /// <summary>Stopwatch ticks the CPU spent blocked on the timeline, on the swapchain acquire, and in low-latency sleep since the last take.</summary>
    private long _waitTicks, _acquireTicks, _sleepTicks;

    /// <summary>Stopwatch ticks spent walking a recorded list into <c>vkCmd*</c> calls, and what those calls were, since
    /// the last take: the CPU half of a Vulkan frame that is neither a wait nor Alloy's own recording.</summary>
    private long _translateTicks;
    private int _setN, _setMadeN, _drawN, _translateN;
    /// <summary>Translation ticks and commands per <see cref="Op"/> since the last take, over the timed recordings only
    /// -- a list submitted outside a timed frame is in the translation total and not here. Each op's time includes the
    /// clock read that ends it, ~20 ns, so a timed recording's total carries one per command.</summary>
    private readonly long[] _opTicks = new long[OpCount];
    private readonly int[] _opN = new int[OpCount];
    /// <summary>Buffer-update bytes since the last take, inline and staged, and the worst frame's bytes and translation
    /// ticks, with the running marks each frame's share is measured from.</summary>
    private long _inlineBytes, _stagedBytes, _peakBytes, _peakTicks, _frameBytesMark, _frameTicksMark;
    /// <summary>Every buffer an update wrote since the last take, once each.</summary>
    private readonly List<VkBuf> _upTouched = [];
    private readonly Dictionary<string, UploadTop> _upByLabel = [];
    private readonly List<UploadTop> _upTop = [];

    private void OpenTiming(in VkPhysicalDeviceProperties props)
    {
        if (props.limits.timestampComputeAndGraphics == false || props.limits.timestampPeriod <= 0f) return;
        var ci = new VkQueryPoolCreateInfo { queryType = VkQueryType.Timestamp, queryCount = MaxSlots * 2 };
        VkQueryPool pool;
        if (_vkd.vkCreateQueryPool(&ci, null, &pool) != VkResult.Success) return;
        _timePool = pool;
        _tickNs = props.limits.timestampPeriod;
        var pci = new VkQueryPoolCreateInfo { queryType = VkQueryType.Timestamp, queryCount = MaxSlots * PassQueriesPerSlot };
        VkQueryPool passPool;
        if (_vkd.vkCreateQueryPool(&pci, null, &passPool) == VkResult.Success) _passPool = passPool;
    }

    /// <summary>Destroy timestamp query pools when tearing down the device.</summary>
    internal void DisposeTiming()
    {
        if (_timePool.IsNotNull) { _vkd.vkDestroyQueryPool(_timePool); _timePool = default; }
        if (_passPool.IsNotNull) { _vkd.vkDestroyQueryPool(_passPool); _passPool = default; }
    }

    /// <summary>At slot <paramref name="s"/>'s begin, its last submit finished: bank the pair it wrote, then open a new one.</summary>
    private void TimeBegin(Slot s)
    {
        // the latch says "this recording is timed", which the per-op table reads; a device that cannot write
        // timestamps still times the CPU side, so it is set before the pool is consulted
        _timing = TimeFrame;
        _passTiming = false;
        PassSlot ps = _passSlots[s.Index];
        if (_timePool.IsNull) { ps.Count = 0; return; }
        uint slot = (uint)s.Index;
        if (s.Timed)
        {
            bool tracy = RustHost.TracyConnected();
            if (!tracy) _tracyWasConn = false;
            ulong* t = stackalloc ulong[2];
            if (_vkd.vkGetQueryPoolResults(_timePool, slot * 2, 2, 16, t, 8, VkQueryResultFlags.Bit64) == VkResult.Success)
            {
                double gpuMs = RustHost.P16VkTimestampDeltaMs(t[0], t[1], _tickNs);
                _gpuMsSum += gpuMs;
                if (tracy)
                {
                    if (!_tracyWasConn)
                    {
                        _tracyConnGen++;
                        RustHost.TracyGpuNewContext(TracyGpuCtxGraphics, (long)t[0], (float)_tickNs, "Alloy Graphics"u8);
                        _tracyWasConn = true;
                    }
                    RustHost.TracyPlot("Alloy GPU ms\0"u8, gpuMs);
                }
            }
            int pairs = ps.Count;
            if (pairs > 0 && !_passPool.IsNull)
            {
                PassTimestampPair* pt = stackalloc PassTimestampPair[pairs];
                if (_vkd.vkGetQueryPoolResults(_passPool, (uint)(s.Index * PassQueriesPerSlot), (uint)(pairs * 2),
                                               (nuint)(pairs * sizeof(PassTimestampPair)), pt, 8, VkQueryResultFlags.Bit64) == VkResult.Success)
                {
                    bool sendTracy = tracy && _tracyWasConn && ps.TracyGen == _tracyConnGen && ps.TracyPairs > 0;
                    int tracyN = sendTracy ? Math.Min(pairs, ps.TracyPairs) : 0;
                    uint slotBase = (uint)(s.Index * PassQueriesPerSlot);
                    for (int i = 0; i < pairs; i++)
                    {
                        if (pt[i].End < pt[i].Begin) continue;
                        string label = ps.Names[i];
                        _passMsByLabel.TryGetValue(label, out double cur);
                        _passMsByLabel[label] = cur + RustHost.P16VkTimestampDeltaMs(pt[i].Begin, pt[i].End, _tickNs);
                        if (i < tracyN)
                        {
                            ushort q0 = (ushort)(slotBase + (uint)(i * 2));
                            RustHost.TracyGpuTime(TracyGpuCtxGraphics, q0, (long)pt[i].Begin);
                            RustHost.TracyGpuTime(TracyGpuCtxGraphics, (ushort)(q0 + 1), (long)pt[i].End);
                        }
                    }
                }
            }
            s.Timed = false;
        }
        ps.Count = 0;
        ps.TracyPairs = 0;
        ps.TracyGen = 0;
        if (!_timing) return;
        _vkd.vkCmdResetQueryPool(_cmd, _timePool, slot * 2, 2);
        _vkd.vkCmdWriteTimestamp(_cmd, VkPipelineStageFlags.TopOfPipe, _timePool, slot * 2);
        if (!_passPool.IsNull)
        {
            _vkd.vkCmdResetQueryPool(_cmd, _passPool, (uint)(s.Index * PassQueriesPerSlot), PassQueriesPerSlot);
            _passSlot = s.Index;
            _passTiming = true;
        }
    }

    private void TimeEnd(Slot s, bool ok)
    {
        if (!ok) _passSlots[s.Index].Count = 0;
        _passTiming = false;
        if (_timePool.IsNull || !_timing) return;
        _vkd.vkCmdWriteTimestamp(_cmd, VkPipelineStageFlags.BottomOfPipe, _timePool, (uint)s.Index * 2 + 1);
        s.Timed = ok;
    }

    private void BeginPassTimestamp(ReadOnlySpan<byte> nameZ)
    {
        PassSlot ps = _passSlots[_passSlot];
        var st = new RustP16VkPassTsState { PairCount = ps.Count, Depth = _passLabelDepth, Active = _passLabelActive ? (byte)1 : (byte)0 };
        RustP16VkPassTsAction act = RustHost.P16VkPassTsBegin(_passSlot, _passTiming, ref st);
        if (act.Emit != 0)
        {
            _vkd.vkCmdWriteTimestamp(_cmd, VkPipelineStageFlags.TopOfPipe, _passPool, act.QueryIndex);
            ps.Names[ps.Count] = InternPassLabel(nameZ);
            if (_tracyWasConn)
            {
                if (ps.Count == 0) { ps.TracyGen = _tracyConnGen; ps.TracyPairs = 0; }
                if (ps.TracyGen == _tracyConnGen)
                    RustHost.TracyGpuZoneBegin(TracyGpuCtxGraphics, (ushort)act.QueryIndex, nameZ);
            }
        }
        _passLabelDepth = st.Depth;
        _passLabelActive = st.Active != 0;
    }

    private void EndPassTimestamp()
    {
        PassSlot ps = _passSlots[_passSlot];
        var st = new RustP16VkPassTsState { PairCount = ps.Count, Depth = _passLabelDepth, Active = _passLabelActive ? (byte)1 : (byte)0 };
        RustP16VkPassTsAction act = RustHost.P16VkPassTsEnd(_passSlot, ref st);
        if (act.Emit != 0)
        {
            _vkd.vkCmdWriteTimestamp(_cmd, VkPipelineStageFlags.BottomOfPipe, _passPool, act.QueryIndex);
            if (_tracyWasConn && ps.TracyGen == _tracyConnGen)
            {
                RustHost.TracyGpuZoneEnd(TracyGpuCtxGraphics, (ushort)act.QueryIndex);
                ps.TracyPairs++;
            }
        }
        ps.Count = st.PairCount;
        _passLabelDepth = st.Depth;
        _passLabelActive = st.Active != 0;
    }

    private void ClosePendingPassTimestamps()
    {
        PassSlot ps = _passSlots[_passSlot];
        var st = new RustP16VkPassTsState { PairCount = ps.Count, Depth = _passLabelDepth, Active = _passLabelActive ? (byte)1 : (byte)0 };
        RustP16VkPassTsAction act = RustHost.P16VkPassTsClosePending(_passSlot, ref st);
        if (act.Emit != 0)
        {
            _vkd.vkCmdWriteTimestamp(_cmd, VkPipelineStageFlags.BottomOfPipe, _passPool, act.QueryIndex);
            if (_tracyWasConn && ps.TracyGen == _tracyConnGen)
            {
                RustHost.TracyGpuZoneEnd(TracyGpuCtxGraphics, (ushort)act.QueryIndex);
                ps.TracyPairs++;
            }
        }
        ps.Count = st.PairCount;
        _passLabelDepth = st.Depth;
        _passLabelActive = st.Active != 0;
    }

    private static PassSlot[] MakePassSlots()
    {
        var arr = new PassSlot[MaxSlots];
        for (int i = 0; i < arr.Length; i++) arr[i] = new PassSlot();
        return arr;
    }

    private string InternPassLabel(ReadOnlySpan<byte> nameZ)
    {
        RustP16VkFnv64TrimResult r = RustHost.P16VkFnv1a64TrimNul(nameZ);
        if (r.TrimmedLen == 0) return "unnamed";
        nameZ = nameZ[..(int)r.TrimmedLen];
        ulong h = r.Hash;
        _passLabelsByHash.TryGetValue(h, out PassLabelNode? head);
        for (PassLabelNode? n = head; n != null; n = n.Next)
        {
            if (nameZ.SequenceEqual(n.Utf8)) return n.Text;
        }
        byte[] copy = nameZ.ToArray();
        string text = Encoding.UTF8.GetString(copy);
        _passLabelsByHash[h] = new PassLabelNode(copy, text, head);
        return text;
    }

    /// <summary>Milliseconds blocked on the timeline, on the swapchain acquire, and in low-latency sleep since the last take.</summary>
    internal void TakeWaitMs(out double gpu, out double acquire, out double sleep)
    {
        long freq = System.Diagnostics.Stopwatch.Frequency;
        gpu = RustHost.P16VkTicksToMs(_waitTicks, freq);
        acquire = RustHost.P16VkTicksToMs(_acquireTicks, freq);
        sleep = RustHost.P16VkTicksToMs(_sleepTicks, freq);
        _waitTicks = _acquireTicks = _sleepTicks = 0;
    }

    /// <summary>Milliseconds blocked on the timeline and on the swapchain acquire since the last take.</summary>
    internal void TakeWaitMs(out double gpu, out double acquire) => TakeWaitMs(out gpu, out acquire, out _);

    /// <summary>Milliseconds spent translating recorded lists into <c>vkCmd*</c> calls since the last take, with the bind
    /// sets (how many were newly written, and the pools retired), recorded draws and barrier calls they carried and how many lists
    /// they came from. An indirect draw counts once, whatever the GPU reads out of it.</summary>
    internal double TakeTranslateMs(out int sets, out int made, out int retired, out int draws, out int lists, out int barriers)
    {
        sets = _setN; made = _setMadeN; retired = cxrs_vk_set_pool_take_retired(_setsPool); draws = _drawN; lists = _translateN; barriers = _barrierN;
        double ms = RustHost.P16VkTicksToMs(_translateTicks, System.Diagnostics.Stopwatch.Frequency);
        _translateTicks = _frameTicksMark = 0; _setN = _setMadeN = _drawN = _translateN = _barrierN = 0;
        return ms;
    }

    /// <summary>The frame's submits are all made: count it, bank it against the period's worst, and time nothing after it.</summary>
    internal void FrameTimed()
    {
        _gpuFrames++;
        if (_opsTimed) { _opFrames++; _opsTimed = false; }
        TimeFrame = false;
        var pk = new RustP16VkFramePeakState
        {
            FrameBytesMark = _frameBytesMark,
            FrameTicksMark = _frameTicksMark,
            PeakBytes = _peakBytes,
            PeakTicks = _peakTicks,
        };
        RustHost.P16VkUpdateFramePeaks(_inlineBytes, _stagedBytes, _translateTicks, ref pk);
        _frameBytesMark = pk.FrameBytesMark;
        _frameTicksMark = pk.FrameTicksMark;
        _peakBytes = pk.PeakBytes;
        _peakTicks = pk.PeakTicks;
    }

    /// <summary>The GPU time banked since the last take per timed frame, and how many frames; 0 when none were.</summary>
    internal double TakeGpuMs(out int n)
    {
        n = _gpuFrames;
        double avg = n == 0 ? 0 : _gpuMsSum / n;
        _gpuMsSum = 0; _gpuFrames = 0;
        return avg;
    }

    /// <summary>One pass label's accumulated GPU milliseconds since the last take.</summary>
    internal readonly record struct PassCost(string Label, double Ms);

    /// <summary>Zero-alloc CPU phase ticks of the last graphics <see cref="HoldForPresent"/> / <see cref="Submit"/>
    /// call, read by <c>VulkanFrame</c> only when a frame exceeds its slow-frame threshold.</summary>
    internal struct SubmitPhaseTicks
    {
        public long SubmitHeld, Slot, SwapOpt, Flush, BeginOther, Body, Trim, Finish;
    }

    private SubmitPhaseTicks _lastHold;

    /// <summary>Sub-phase ticks of the last graphics <see cref="HoldForPresent"/> or <see cref="Submit"/>.</summary>
    internal SubmitPhaseTicks LastSubmitTicks => _lastHold;

    private sealed class PassSlot
    {
        public readonly string[] Names = new string[MaxPassPairs];
        public int Count;
        public uint TracyGen;
        public int TracyPairs;
    }

    private sealed class PassLabelNode(byte[] utf8, string text, PassLabelNode? next)
    {
        public readonly byte[] Utf8 = utf8;
        public readonly string Text = text;
        public readonly PassLabelNode? Next = next;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PassTimestampPair
    {
        public ulong Begin;
        public ulong End;
    }

    /// <summary>Per-label GPU milliseconds banked since the last take, costliest first (reused by the next take).</summary>
    internal List<PassCost> TakePassMs()
    {
        _passTop.Clear();
        foreach (KeyValuePair<string, double> kv in _passMsByLabel)
            _passTop.Add(new PassCost(kv.Key, kv.Value));
        _passMsByLabel.Clear();
        _passTop.Sort(static (x, y) => y.Ms.CompareTo(x.Ms));
        return _passTop;
    }

    /// <summary>One buffer label's <see cref="Op.UpdateBuffer"/> traffic since the last take.</summary>
    internal readonly record struct UploadTop(string Label, long Bytes, int Calls);

    /// <summary>One op's translation since the last take: its milliseconds and its commands.</summary>
    internal readonly record struct OpCost(Op Op, double Ms, int N);

    /// <summary>Bytes written through <c>vkCmdUpdateBuffer</c> and through this submit's staging since the last take, the
    /// most any one timed frame wrote, and every label the updates wrote, the most bytes first (reused by the next take).</summary>
    internal List<UploadTop> TakeUploads(out long inlined, out long staged, out long peak)
    {
        inlined = _inlineBytes; staged = _stagedBytes; peak = _peakBytes;
        _inlineBytes = _stagedBytes = _peakBytes = _frameBytesMark = 0;
        _upByLabel.Clear();
        foreach (VkBuf b in _upTouched)
        {
            _upByLabel.TryGetValue(b.Desc.Label, out UploadTop t);
            _upByLabel[b.Desc.Label] = new UploadTop(b.Desc.Label, t.Bytes + b.UpBytes, t.Calls + b.UpCalls);
            b.UpBytes = 0; b.UpCalls = 0;
        }
        _upTouched.Clear();
        _upTop.Clear();
        _upTop.AddRange(_upByLabel.Values);
        _upTop.Sort(static (x, y) => y.Bytes.CompareTo(x.Bytes));
        return _upTop;
    }

    /// <summary>Each op's translation since the last take into <paramref name="into"/>, indexed by the op, and the
    /// most any one timed frame spent translating.</summary>
    internal void TakeOps(Span<OpCost> into, out double peakMs) => TakeOps(into, out _, out peakMs);

    /// <summary>Each op's translation since the last take into <paramref name="into"/>, the count of sampled frames whose
    /// per-op clocks were read, and the most any one timed frame spent translating.</summary>
    internal void TakeOps(Span<OpCost> into, out int frames, out double peakMs)
    {
        long freq = System.Diagnostics.Stopwatch.Frequency;
        for (int i = 0; i < OpCount; i++) into[i] = new OpCost((Op)i, RustHost.P16VkTicksToMs(_opTicks[i], freq), _opN[i]);
        frames = _opFrames;
        peakMs = RustHost.P16VkTicksToMs(_peakTicks, freq);
        Array.Clear(_opTicks);
        Array.Clear(_opN);
        _opFrames = 0;
        _peakTicks = 0;
    }

    /// <summary>Bytes the upload check writes: inline updates into two small buffers that share a label, and one
    /// inline and one staged update into the big one, past <see cref="MaxInlineUpdate"/>.</summary>
    private const int TallySmall = 256, TallyInline = 4096, TallyStaged = 98304;

    /// <summary>The translation counters against hand-made lists, once per device, two frames and a take apart. Oracle:
    /// the byte counts and labels the lists are built from, as literals -- frame one 4,608 inline over two labels and
    /// 98,304 staged (the worst, 102,912), frame two 256 more; after the take one 256-byte frame alone, then the same
    /// list with the frame untimed, which the totals hold and the per-op table does not.</summary>
    internal void TallyDeviceCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkBackend.TallyDeviceCheck");
        check.Expect(OpCount == Enum.GetValues<Op>().Length, $"one counter per op: {OpCount} for the enum's {Enum.GetValues<Op>().Length}");
        bool hadTimeOps = TimeOps;
        TimeOps = true;
        try
        {
            Span<OpCost> ops = stackalloc OpCost[OpCount];
            TakeUploads(out _, out _, out _);
            TakeOps(ops, out _);
            TakeTranslateMs(out _, out _, out _, out _, out _, out _);
            var small = new BufferDesc(TallySmall, BufferUse.Storage, MemoryKind.Device, "tally check small");
            BufferId s1 = CreateBuffer(small), s2 = CreateBuffer(small);
            BufferId big = CreateBuffer(new BufferDesc(TallyInline + TallyStaged, BufferUse.Storage, MemoryKind.Device, "tally check big"));
            bool made = !s1.IsNull && !s2.IsNull && !big.IsNull;
            check.Expect(made, "the check's three buffers exist");
            if (made)
            {
                var cl = new CommandList("vk tally check", 2 * (TallySmall * 2 + TallyInline + TallyStaged), log);
                cl.UpdateBuffer(s1, 0, new byte[TallySmall]);
                cl.UpdateBuffer(s2, 0, new byte[TallySmall]);
                cl.UpdateBuffer(big, 0, new byte[TallyInline]);
                cl.UpdateBuffer(big, TallyInline, new byte[TallyStaged]);
                TimeFrame = true;
                check.Expect(Submit(cl), "the first frame's list submits");
                FrameTimed();
                cl.Reset();
                cl.UpdateBuffer(s1, 0, new byte[TallySmall]);
                TimeFrame = true;
                check.Expect(Submit(cl), "the second frame's list submits");
                FrameTimed();
                List<UploadTop> top = TakeUploads(out long inl, out long st, out long peak);
                TakeOps(ops, out double peakMs);
                double whole = TakeTranslateMs(out _, out _, out _, out _, out _, out _), parts = 0;
                foreach (OpCost o in ops) parts += o.Ms;
                OpCost up = ops[(int)Op.UpdateBuffer];
                check.Expect(inl == 4864 && st == 98304 && peak == 102912,
                    $"256 + 256 + 4,096 + 256 bytes go inline and 98,304 through staging, the first frame's 102,912 the worst (got {inl}, {st}, {peak})");
                check.Expect(top.Count == 2 && top[0] == new UploadTop("tally check big", 102400, 2) && top[1] == new UploadTop("tally check small", 768, 3),
                    $"the big buffer leads with 102,400 bytes over two updates, then the two small ones under one label with 768 over three (got {string.Join(", ", top)})");
                check.Expect(up.N == 5 && up.Ms > 0 && ops[(int)Op.Draw].N == 0,
                    $"the five updates are the UpdateBuffer op's and took time; no draw is counted (got {up.N} in {up.Ms:F4} ms, {ops[(int)Op.Draw].N} draws)");
                check.Expect(parts <= whole + 1e-9 && peakMs > 0 && peakMs < whole,
                    $"the ops' times are parts of the translation's, and one frame's is some of it, not all ({parts:F4} and {peakMs:F4} of {whole:F4} ms)");
                cl.Reset();
                cl.UpdateBuffer(s1, 0, new byte[TallySmall]);
                TimeFrame = true;
                check.Expect(Submit(cl), "the list after the take submits");
                FrameTimed();
                top = TakeUploads(out inl, out st, out peak);
                TakeOps(ops, out peakMs);
                TakeTranslateMs(out _, out _, out _, out _, out _, out _);
                check.Expect(inl == 256 && st == 0 && peak == 256 && peakMs > 0 && top.Count == 1 && top[0] == new UploadTop("tally check small", 256, 1)
                          && ops[(int)Op.UpdateBuffer].N == 1,
                    $"a take starts the next period from zero: one 256-byte update is all it holds, its frame the worst (got {inl}, {st}, {peak}, {peakMs:F4} ms, {string.Join(", ", top)}, {ops[(int)Op.UpdateBuffer].N} ops)");
                cl.Reset();
                cl.UpdateBuffer(s1, 0, new byte[TallySmall]);
                check.Expect(Submit(cl), "the untimed list submits");
                FrameTimed();
                top = TakeUploads(out inl, out _, out _);
                TakeOps(ops, out _);
                whole = TakeTranslateMs(out _, out _, out _, out _, out int lists, out _);
                check.Expect(ops[(int)Op.UpdateBuffer].N == 0 && whole > 0 && lists == 1 && inl == 256
                          && top.Count == 1 && top[0] == new UploadTop("tally check small", 256, 1),
                    $"a list outside a timed frame is counted and timed whole, with no per-op clock read: no ops, one list "
                  + $"of 256 bytes in {whole:F4} ms (got {ops[(int)Op.UpdateBuffer].N} ops, {lists} list(s), {inl} bytes, {string.Join(", ", top)})");
                TakeGpuMs(out _);
                TakePassMs();
            }
            Destroy(s1); Destroy(s2); Destroy(big);
        }
        finally
        {
            TimeOps = hadTimeOps;
        }
        log.Info(check.Ok ? "VkBackend.TallyDeviceCheck: passed" : "VkBackend.TallyDeviceCheck: FAILED -- see above");
    }

    /// <summary>One counter per <see cref="Op"/>: the enum is contiguous from 0, and the check pins this to its length.</summary>
    internal const int OpCount = (int)Op.ClearDepthLayers + 1;
}
