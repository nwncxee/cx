using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// <see cref="CasterGather"/> on Vulkan: the same two compute stages over the same staged records and the same
/// bounds, recorded into the shadow bracket's command list. Both dispatches read the <c>CxGather</c> block
/// <see cref="GatherBlock"/> stages. The geometric caster bounds are this port's own; the colour-cull bounds are
/// the generation the previous build published, the bracket running ahead of this build's.
/// </summary>
internal static unsafe partial class CasterGatherVk
{
    /// <summary>Everything on one device, replaced whole when the device is, plus the frame's staged sizes.</summary>
    private sealed class GatherVkState
    {
        public VkBackend? Dev;
        /// <summary>The on-device check's own list; the frame's is the shadow bracket's.</summary>
        public CommandList? Cmds;
        public PipelineId Prog, LayerProg;
        /// <summary>The pipelines did not build or the on-device check disagreed: the bake stands down, loudly.</summary>
        public bool Failed;
        public BufferId Ubo, Src, DynSrc, ViewTbl, Cast;
        public long SrcCap, DynSrcCap, ViewCap, CastCap;
        /// <summary>Bakes that sat out for want of any published bounds generation, and the count the last
        /// line said.</summary>
        public long NoBounds, NoBoundsSaid;
        /// <summary>Command/count pairs rotated per view, <see cref="CasterGather.Rotation"/>'s argument.</summary>
        public readonly BufferId[] Cmd = new BufferId[Rotation], Cnt = new BufferId[Rotation],
                                   LyCmd = new BufferId[Rotation], LyCnt = new BufferId[Rotation];
        /// <summary>Each command/count buffer's own bytes: one remade alone is sized and grown on its own.</summary>
        public readonly long[] CmdCap = new long[Rotation], CntCap = new long[Rotation],
                               LyCmdCap = new long[Rotation], LyCntCap = new long[Rotation];
        public int At, LyAt;
        public int DrawN, Groups, DynDrawN, SrcCount;
        /// <summary>A caller reported changed source bytes that have not reached the buffer yet.</summary>
        public bool SrcDirty = true;
        public GatherBlock Block;
        public int CastSlots;
        public readonly int[] DirtyScratch = new int[512];
    }

    private static GatherVkState _s = new();

    private const int Rotation = CasterGather.Rotation, GroupSize = 64;

    /// <summary>Room for the fixture's uploads and dispatches; the frame's own list is the bracket's.</summary>
    private const int ArenaBytes = 8192;

    /// <summary>The staged source is non-empty and the dispatches are armed.</summary>
    internal static bool Active => !_s.Prog.IsNull && _s.DrawN > 0;

    /// <summary>The dynamic source is standing for this frame.</summary>
    internal static bool DynamicReady => _s.DynDrawN > 0 && !_s.DynSrc.IsNull;

    /// <summary>Forget the frame's staging: a frame that stages nothing
    /// bakes empty views rather than the previous frame's world.</summary>
    internal static void Stand() { _s.DrawN = 0; _s.DynDrawN = 0; }

    internal static void StandDynamic() => _s.DynDrawN = 0;

    /// <summary>The per-view set's five-word commands and per-batch counts, the pair the last
    /// <see cref="Dispatch"/> wrote.</summary>
    internal static BufferId Commands => _s.Cmd[_s.At];
    internal static BufferId Counts => _s.Cnt[_s.At];

    /// <summary>...and the layered set's, the pair the last <see cref="DispatchLayer"/> wrote.</summary>
    internal static BufferId LayerCommands => _s.LyCmd[_s.LyAt];
    internal static BufferId LayerCounts => _s.LyCnt[_s.LyAt];

    /// <summary>The view table the layered depth stages read their fit matrix and layer out of.</summary>
    internal static BufferId Views => _s.ViewTbl;

    /// <summary>The caster cull's own fixture on a device with no game behind it, for the goldens: the same build and
    /// the same <see cref="DeviceCheck"/> a session runs at its first bake, on <paramref name="vk"/>.</summary>
    internal static void GoldenCheck(VkBackend vk, Checker check, ExtenderLog log)
        => check.Expect(Ensure(vk, log), "the caster cull builds on this device and its fixture agrees with the reference list");

    /// <summary>The device's pipelines and constant resources, then the on-device check, once per device. False
    /// (logged) when the device refused one: the caller stands the whole bake down.</summary>
    internal static bool Ensure(VkBackend vk, ExtenderLog log)
    {
        if (_s.Dev != vk) _s = new GatherVkState { Dev = vk };
        var s = _s;
        if (s.Failed) return false;
        if (!s.Prog.IsNull) return true;
        s.Cmds = new CommandList("vulkan caster gather check", ArenaBytes, log);
        s.Prog = vk.CreateCompute(CasterGather.GatherCs, "CasterGatherVk caster cull");
        s.LayerProg = vk.CreateCompute(CasterGather.LayerCs, "CasterGatherVk layered caster cull");
        s.Ubo = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<GatherBlock>(), BufferUse.Uniform, MemoryKind.Upload, "gather block"));
        if (s.Prog.IsNull || s.LayerProg.IsNull || s.Ubo.IsNull)
        {
            s.Failed = true;
            log.Always("CasterGatherVk: the device REFUSED the caster cull's pipelines or constants (logged above)");
            return false;
        }
        if ((SelfCheckGuard.Enabled || Renderer.GpuDebug.Boot) && !DeviceCheck(vk, log))
        {
            s.Failed = true;
            log.Always("CasterGatherVk: the device's caster cull DISAGREES with the reference list (DeviceCheck above)");
            return false;
        }
        return true;
    }

    /// <summary>The frame's geometric caster bounds into this port's own buffer: they stand in wherever the colour
    /// cull exempted a bound. The colour cull's own spheres are NOT copied here -- the bake binds
    /// <see cref="CullPassVk.PublishedSpheres"/>, the generation the previous colour build published, which is the
    /// frame-behind bound the GL bake reads too.</summary>
    internal static void RecordSpheres(VkBackend vk, CommandList cl, Sphere* cast, int slots)
    {
        if (slots <= 0) return;
        var s = _s;
        long bytes = (long)slots * sizeof(Sphere);
        HeldBuffer.Grow(vk, ref s.Cast, ref s.CastCap, bytes, BufferUse.Storage, MemoryKind.Upload, "gather caster bounds");
        if (s.Cast.IsNull) { s.CastSlots = 0; return; }
        cl.UpdateBuffer(s.Cast, 0, Native.Records(cast, slots));
        s.CastSlots = slots;
    }

    /// <summary>Delta-upload changed geometric caster bounds into the persistent <c>s.Cast</c> buffer, sorting,
    /// deduplicating and coalescing contiguous dirty slot spans unless <paramref name="full"/> or growth requires a
    /// full upload.</summary>
    internal static void RecordSpheres(VkBackend vk, CommandList cl, Sphere* cast, int slots,
                                       ReadOnlySpan<int> dirty, bool full)
    {
        if (slots <= 0) return;
        if (_s.Dev != vk) _s = new GatherVkState { Dev = vk };
        var s = _s;
        long bytes = (long)slots * sizeof(Sphere);
        bool grow = HeldBuffer.Grow(vk, ref s.Cast, ref s.CastCap, bytes, BufferUse.Storage, MemoryKind.Upload, "gather caster bounds");
        if (s.Cast.IsNull) { s.CastSlots = 0; return; }
        ReadOnlySpan<byte> castBytes = Native.Records(cast, slots);
        if (grow || full || s.CastSlots == 0)
        {
            cl.UpdateBuffer(s.Cast, 0, castBytes);
            s.CastSlots = slots;
            return;
        }
        int hadSlots = s.CastSlots;
        if (dirty.Length > 0)
        {
            if (dirty.Length > s.DirtyScratch.Length)
            {
                cl.UpdateBuffer(s.Cast, 0, castBytes);
                s.CastSlots = Math.Max(hadSlots, slots);
                return;
            }
            Span<int> idx = s.DirtyScratch.AsSpan(0, dirty.Length);
            dirty.CopyTo(idx);
            idx.Sort();
            const int MaxGap = 8; // <= 128 B gap coalescing
            int limit = Math.Min(hadSlots, slots);
            int k = 0;
            while (k < idx.Length)
            {
                int start = idx[k];
                if ((uint)start >= (uint)limit) { k++; continue; }
                int end = start + 1;
                k++;
                while (k < idx.Length)
                {
                    int next = idx[k];
                    if (next < end) { k++; continue; }
                    if (next < limit && next - end <= MaxGap) { end = next + 1; k++; continue; }
                    break;
                }
                cl.UpdateBuffer(s.Cast, start * sizeof(Sphere), castBytes.Slice(start * sizeof(Sphere), (end - start) * sizeof(Sphere)));
            }
        }
        if (slots > hadSlots)
        {
            cl.UpdateBuffer(s.Cast, hadSlots * sizeof(Sphere), castBytes.Slice(hadSlots * sizeof(Sphere), (slots - hadSlots) * sizeof(Sphere)));
            s.CastSlots = slots;
        }
    }

    /// <summary>There is a published colour-cull generation to bind. A generation SHORTER than this frame's
    /// slot count still stands: the dispatches take its length and leave a slot above it exempt from the cull,
    /// so a frame whose ownership table grew bakes rather than sitting out.</summary>
    internal static bool BoundsStanding => !CullPassVk.PublishedSpheres.IsNull;

    /// <summary>Count a bake that sat out for want of any published bounds generation, and say so at the first
    /// one and then once per <see cref="NoBoundsEvery"/>: the n-th, so a run of them cannot read as one.
    /// 0 = say nothing this frame.</summary>
    internal static long NoteNoBounds()
    {
        long n = ++_s.NoBounds;
        if (n != 1 && n - _s.NoBoundsSaid < NoBoundsEvery) return 0;
        _s.NoBoundsSaid = n;
        return n;
    }

    /// <summary>Frames between two lines about the want of bounds -- ten seconds of a 60 Hz session.</summary>
    private const int NoBoundsEvery = 600;

    /// <summary>Publish one frame's staging into <paramref name="cl"/>:
    /// the source buffer is persistent and a frame whose caller reports no changed bytes sends nothing.</summary>
    internal static bool Begin(VkBackend vk, CommandList cl, int drawN, int groups, CasterSrcRec* src, bool changed)
        => Begin(vk, cl, drawN, groups, src, full: changed, ReadOnlySpan<int>.Empty, appendFrom: -1);

    /// <summary>Publish one frame's staging into <paramref name="cl"/>, delta-uploading only coalesced
    /// <paramref name="dirtyRecs"/> and any appended tail starting at <paramref name="appendFrom"/> when the
    /// persistent source buffer did not grow and <paramref name="full"/> is false.</summary>
    internal static bool Begin(VkBackend vk, CommandList cl, int drawN, int groups, CasterSrcRec* src,
                               bool full, ReadOnlySpan<int> dirtyRecs, int appendFrom)
    {
        var s = _s;
        s.DrawN = 0;
        bool hasTail = appendFrom >= 0 && appendFrom < drawN;
        bool anyChange = full || dirtyRecs.Length > 0 || hasTail;
        if (drawN <= 0 || groups <= 0 || !BoundsStanding || s.Cast.IsNull)
        {
            if (anyChange) s.SrcDirty = true;
            return false;
        }
        long bytes = (long)drawN * sizeof(CasterSrcRec);
        bool grow = HeldBuffer.Grow(vk, ref s.Src, ref s.SrcCap, bytes, BufferUse.Storage, MemoryKind.Upload, "gather source");
        if (s.Src.IsNull)
        {
            if (anyChange) s.SrcDirty = true;
            s.SrcCount = 0;
            return false;
        }
        bool needFull = grow || full || s.SrcDirty || s.SrcCount == 0
                        || (appendFrom < 0 && s.SrcCount != drawN)
                        || (appendFrom >= 0 && (s.SrcCount < appendFrom || appendFrom > drawN))
                        || dirtyRecs.Length > s.DirtyScratch.Length;
        if (needFull)
        {
            cl.UpdateBuffer(s.Src, 0, Native.Records(src, drawN));
            s.SrcDirty = false;
            s.SrcCount = drawN;
            CasterGather.Uploads++;
        }
        else if (!anyChange && s.SrcCount == drawN)
        {
            CasterGather.UploadsSkipped++;
        }
        else
        {
            ReadOnlySpan<byte> srcBytes = Native.Records(src, drawN);
            int recBytes = sizeof(CasterSrcRec);
            int limit = appendFrom >= 0 ? Math.Min(appendFrom, s.SrcCount) : s.SrcCount;
            if (dirtyRecs.Length > 0)
            {
                Span<int> idx = s.DirtyScratch.AsSpan(0, dirtyRecs.Length);
                dirtyRecs.CopyTo(idx);
                idx.Sort();
                const int MaxGap = 4;   // <= 176 B gap coalescing
                int k = 0;
                while (k < idx.Length)
                {
                    int start = idx[k];
                    if ((uint)start >= (uint)limit) { k++; continue; }
                    int end = start + 1;
                    k++;
                    while (k < idx.Length)
                    {
                        int next = idx[k];
                        if (next < end) { k++; continue; }
                        if (next < limit && next - end <= MaxGap) { end = next + 1; k++; continue; }
                        break;
                    }
                    cl.UpdateBuffer(s.Src, (long)start * recBytes, srcBytes.Slice(start * recBytes, (end - start) * recBytes));
                }
            }
            if (hasTail)
                cl.UpdateBuffer(s.Src, (long)appendFrom * recBytes, srcBytes.Slice(appendFrom * recBytes, (drawN - appendFrom) * recBytes));
            s.SrcDirty = false;
            s.SrcCount = drawN;
            CasterGather.Uploads++;
        }
        const BufferUse Out = BufferUse.Storage | BufferUse.Indirect | BufferUse.CopySrc;
        for (int i = 0; i < Rotation; i++)
        {
            HeldBuffer.Zeroed(vk, cl, ref s.Cmd[i], ref s.CmdCap[i], (long)drawN * CasterGather.CmdBytes, Out, "gather commands");
            HeldBuffer.Zeroed(vk, cl, ref s.Cnt[i], ref s.CntCap[i], CountBytes(groups), Out, "gather counts");
            if (s.Cmd[i].IsNull || s.Cnt[i].IsNull) return false;
        }
        s.DrawN = drawN; s.Groups = groups;
        return true;
    }

    /// <summary>This frame's dynamic source, uploaded whole: a few hundred records whose membership moves every
    /// frame by construction. False = there is none, and a dynamic view falls back to the full source.</summary>
    internal static bool DynamicSource(VkBackend vk, CommandList cl, int drawN, CasterSrcRec* src)
    {
        var s = _s;
        s.DynDrawN = 0;
        if (s.Prog.IsNull || drawN <= 0) return false;
        long bytes = (long)drawN * sizeof(CasterSrcRec);
        HeldBuffer.Grow(vk, ref s.DynSrc, ref s.DynSrcCap, bytes, BufferUse.Storage, MemoryKind.Upload, "gather dynamic source");
        if (s.DynSrc.IsNull) return false;
        cl.UpdateBuffer(s.DynSrc, 0, Native.Records(src, drawN));
        s.DynDrawN = drawN;
        return true;
    }

    /// <summary>Count-buffer bytes for <paramref name="groups"/> batches: the per-batch counts, the receiver tally
    /// and the per-detail-level triangle tallies.</summary>
    private static long CountBytes(int groups) => (long)(groups + CasterGather.CountExtra) * sizeof(uint);

    /// <summary>Select one view's casters into <paramref name="cl"/>.</summary>
    internal static void Dispatch(CommandList cl, Vector3 focus, Vector3 dir, float reach, float along, bool point,
                                 float lodR1, float lodR2, int set, bool receiver, bool dynSrc)
    {
        var s = _s;
        s.At = (s.At + 1) % Rotation;
        bool dyn = dynSrc && DynamicReady;
        int drawN = dyn ? s.DynDrawN : s.DrawN;
        if (dyn) CasterGather.DynDispatches++;
        CasterGather.View(ref s.Block, drawN, s.Groups, CullPassVk.PublishedSphereSlots, focus, dir, reach, along,
                          point, lodR1, lodR2, set, receiver, CasterGather.Mode != 0 ? 1 : 0);
        cl.ZeroBuffer(s.Cnt[s.At], 0, CountBytes(s.Groups));
        Block(cl);
        cl.SetPipeline(s.Prog);
        Bind(cl, dyn ? s.DynSrc : s.Src, s.Cmd[s.At], s.Cnt[s.At], default);
        cl.Dispatch((drawN + GroupSize - 1) / GroupSize);
        CasterGather.Views++;
    }

    /// <summary>Select every queued view's casters in ONE dispatch into <paramref name="cl"/>, as
    /// does: the chunk's view table goes up, the command buffer is sized
    /// draws x views, and a survivor's <c>baseInstance</c> packs its view index above the ownership slot.</summary>
    internal static bool DispatchLayer(VkBackend vk, CommandList cl, CasterViewRec* views, int viewN, bool dynSrc,
                                      int maxViews = 0, int cull = -1)
    {
        var s = _s;
        if (s.LayerProg.IsNull || s.DrawN <= 0 || viewN <= 0 || !BoundsStanding || s.Cast.IsNull) return false;
        bool dyn = dynSrc && DynamicReady;
        int srcN = dyn ? s.DynDrawN : s.DrawN;
        if (dyn) CasterGather.DynDispatches++;
        // the table and the output pair are sized for the FRAME's widest chunk, not this one: remaking a buffer
        // a chunk already dispatched against would leave that dispatch naming a dead id in the same recording
        int wide = Math.Max(maxViews, viewN);
        long viewBytes = (long)viewN * sizeof(CasterViewRec);
        HeldBuffer.Grow(vk, ref s.ViewTbl, ref s.ViewCap, (long)wide * sizeof(CasterViewRec), BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Upload, "gather view table");
        if (s.ViewTbl.IsNull) return false;
        cl.UpdateBuffer(s.ViewTbl, 0, Native.Records(views, viewN));

        s.LyAt = (s.LyAt + 1) % Rotation;
        long cmds = (long)s.DrawN * wide;
        for (int i = 0; i < Rotation; i++)
        {
            HeldBuffer.Zeroed(vk, cl, ref s.LyCmd[i], ref s.LyCmdCap[i], cmds * CasterGather.CmdBytes,
                 BufferUse.Storage | BufferUse.Indirect | BufferUse.CopySrc, "gather layered commands");
            HeldBuffer.Zeroed(vk, cl, ref s.LyCnt[i], ref s.LyCntCap[i], CountBytes(s.Groups),
                 BufferUse.Storage | BufferUse.Indirect | BufferUse.CopySrc, "gather layered counts");
            if (s.LyCmd[i].IsNull || s.LyCnt[i].IsNull) return false;
        }
        CasterGather.Layer(ref s.Block, srcN, viewN, s.Groups, CullPassVk.PublishedSphereSlots,
                           cull >= 0 ? cull : CasterGather.Mode != 0 ? 1 : 0);
        cl.ZeroBuffer(s.LyCnt[s.LyAt], 0, CountBytes(s.Groups));
        Block(cl);
        cl.SetPipeline(s.LayerProg);
        Bind(cl, dyn ? s.DynSrc : s.Src, s.LyCmd[s.LyAt], s.LyCnt[s.LyAt], s.ViewTbl);
        cl.Dispatch((srcN + GroupSize - 1) / GroupSize, viewN);
        CasterGather.LayerDispatches++; CasterGather.LayerViews += viewN;
        return true;
    }

    /// <summary>The staged block into the device's copy.</summary>
    private static void Block(CommandList cl)
    {
        Span<byte> blk = stackalloc byte[Std140.BlockBytes<GatherBlock>()];
        blk.Clear();
        MemoryMarshal.Write(blk, in _s.Block);
        cl.UpdateBuffer(_s.Ubo, 0, blk);
    }

    /// <summary>One dispatch's set: the block, the source, the shared bounds and the output pair, plus the view
    /// table for the layered stage (a null id leaves the point on the layered dispatch's own table).</summary>
    private static void Bind(CommandList cl, BufferId src, BufferId cmd, BufferId cnt, BufferId views)
    {
        var s = _s;
        ReadOnlySpan<BufferBinding> ubo = [new(UboSlots.Gather, s.Ubo)];
        if (views.IsNull)
        {
            ReadOnlySpan<BufferBinding> plain =
            [
                new(CasterGather.BindSrc, src), new(CullPass.BindSphere, CullPassVk.PublishedSpheres),
                new(CasterGather.BindCast, s.Cast), new(CasterGather.BindCmd, cmd), new(CasterGather.BindCount, cnt),
            ];
            VkBindTally.Count(VkBindBy.Casters);
            cl.BindSet(0, new BindSet(ubo, plain, default, default));
            return;
        }
        ReadOnlySpan<BufferBinding> layered =
        [
            new(CasterGather.BindSrc, src), new(CullPass.BindSphere, CullPassVk.PublishedSpheres),
            new(CasterGather.BindCast, s.Cast), new(CasterGather.BindCmd, cmd), new(CasterGather.BindCount, cnt),
            new(CasterGather.BindView, views),
        ];
        VkBindTally.Count(VkBindBy.Casters);
        cl.BindSet(0, new BindSet(ubo, layered, default, default));
    }
}
