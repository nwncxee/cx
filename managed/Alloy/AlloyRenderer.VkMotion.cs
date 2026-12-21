using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The mover sweep on Vulkan: every record whose model or pose moved this frame drawn again into the velocity target after the
/// camera field, against the frame's depth (an opaque one nearer-or-equal, a cutout EQUAL so its holes keep the
/// camera field), with its current and previous clip positions -- a posed skin
/// through both frames' palettes, a dangly part through its pre-solve positions -- as GL's sweep draws them.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Depth compare buckets for mover velocity MDI batching: opaque (<see cref="WorldDepth.NearerOrEqual"/>)
    /// and coverage-matched (<see cref="CompareOp.Equal"/>).</summary>
    internal const int MoverDepthKinds = 2;
    /// <summary>Total <c>(arenaFormat, depthCompare)</c> MDI buckets for non-dangly movers.</summary>
    internal const int MoverBucketCount = MeshArena.Formats * MoverDepthKinds;
    /// <summary>Per-call indirect draw count ceiling safely below every Vulkan device's <c>maxDrawIndirectCount</c>.</summary>
    private const int MaxMoverIndirectChunk = 65535;

    /// <summary>The sweep's program, snapshot/indirect buffers, and reused CPU staging arrays on one device.</summary>
    private sealed class VkMvState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public bool Tried, Live;
        public BufferId Dangly, Slots, Cmds;
        public long DanglyCap, SlotCap, CmdCap;
        public CommandList? Side;
        public int PrevVp = -1, Jitter = -1, Size = -1, DanglyLoc = -1;
        public int[] StageSlot = [], StageDangly = [], OrderSlots = [];
        public byte[] StageBucket = [];
        public MoverDrawCommand[] StageCmd = [], OrderCmds = [];
    }

    private static VkMvState _vkMv = new();

    /// <summary>One indexed indirect draw as the device reads it from the mover command buffer: Vulkan's
    /// <c>VkDrawIndexedIndirectCommand</c>, five words with the vertex offset signed.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct MoverDrawCommand
    {
        public uint IndexCount;
        public uint InstanceCount;
        public uint FirstIndex;
        public int VertexOffset;
        public uint FirstInstance;
    }

    /// <summary>Bucket index for arena format <paramref name="fmt"/> and depth compare <paramref name="test"/>.</summary>
    internal static int MoverBucket(int fmt, CompareOp test)
        => (fmt << 1) | (test == CompareOp.Equal ? 1 : 0);

    /// <summary>Depth compare for depth bucket index <paramref name="depthKind"/> (0 = nearer-or-equal, 1 = equal).</summary>
    internal static CompareOp MoverDepthFromBucket(int depthKind)
        => depthKind == 1 ? CompareOp.Equal : WorldDepth.NearerOrEqual;

    /// <summary>Build one <see cref="MoverDrawCommand"/> for a mover draw.</summary>
    internal static MoverDrawCommand MoverIndirectCommand(int count, int firstIndex, int baseVertex)
        => new()
        {
            IndexCount = (uint)count,
            InstanceCount = 1u,
            FirstIndex = (uint)firstIndex,
            VertexOffset = baseVertex,
            FirstInstance = 0u,
        };

    /// <summary>Stable counting-scatter of <paramref name="count"/> staged non-dangly movers into contiguous
    /// <c>(format, depthTest)</c> bucket runs, writing per-bucket starts into <paramref name="bucketStart"/> and
    /// returning the total scattered count.</summary>
    internal static int ScatterMoverBuckets(int count, ReadOnlySpan<int> srcSlots, ReadOnlySpan<byte> srcBuckets,
                                            ReadOnlySpan<MoverDrawCommand> srcCmds,
                                            ReadOnlySpan<int> bucketCount, Span<int> bucketStart,
                                            Span<int> dstSlots, Span<MoverDrawCommand> dstCmds)
    {
        Span<int> cursor = stackalloc int[MoverBucketCount];
        int total = 0;
        for (int b = 0; b < MoverBucketCount; b++)
        {
            bucketStart[b] = cursor[b] = total;
            total += bucketCount[b];
        }
        for (int m = 0; m < count; m++)
        {
            int dst = cursor[srcBuckets[m]]++;
            dstSlots[dst] = srcSlots[m];
            dstCmds[dst] = srcCmds[m];
        }
        return total;
    }

    /// <summary>Drop the compiled mover velocity program on <paramref name="vk"/> while preserving snapshot buffers.</summary>
    private static void VkMvDropPrograms(VkBackend vk)
    {
        VkMvState s = _vkMv;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
    }

    /// <summary>The movers into <paramref name="vel"/>, after the camera field painted it. Non-dangly movers batch
    /// into one <c>DrawIndexedIndirect</c> per <c>(format, depthTest)</c> bucket; dangly movers draw individually at
    /// the tail with their per-part snapshot offsets.</summary>
    internal static void VkMoverMotion(VkBackend vk, CommandList cl, ImageId vel, int w, int h, Matrix4x4* vp,
                                       in Matrix4x4 prevVp, ExtenderLog log)
    {
        VkMvState s = VkMvOwner(vk);
        int n = _mvN;
        if (n == 0 || _capturing || !VkMvEnsure(vk, s, log)) return;
        VkColourState c = _vkc;
        VkProg p = s.Prog!;
        VkMvEnsureStageCap(s, n);

        Span<PipelineId> pipes = stackalloc PipelineId[MeshArena.Formats];
        Span<bool> pipeTried = stackalloc bool[MeshArena.Formats];
        Span<int> bucketCount = stackalloc int[MoverBucketCount];
        bool cullRan = CullPassVk.Ran;
        bool frustumCull = _passFrustumOk;
        bool anyDangly = _mvDangly;
        int batchedN = 0, danglyN = 0;

        for (int k = 0; k < n; k++)
        {
            int d = _mvDraw[k].Draw, i = _dSlot[d];
            if (!DbSlot(i)) continue;
            if (frustumCull && !SphereInPass(i)) continue;
            int f = DbVaoKey(i);
            if ((uint)f >= MeshArena.Formats) continue;
            if (!pipeTried[f])
            {
                pipeTried[f] = true;
                pipes[f] = !MeshArena.VkVbo((MeshArena.Fmt)f).IsNull ? VkPipeline(p, f, VkTargets.Velocity, 0) : default;
            }
            if (pipes[f].IsNull) continue;
            if (anyDangly && DanglyPrevNow(i))
            {
                if (danglyN >= s.StageDangly.Length) VkMvEnsureDanglyCap(s, danglyN + 1);
                s.StageDangly[danglyN++] = k;
                continue;
            }
            int count, first, baseVtx;
            if (cullRan)
                CullPassVk.ResolveDrawLod(in _dSrc[d], in _dSph[i], in _dBox[i], out count, out first, out baseVtx);
            else
            {
                count = _dCount[d];
                first = (int)(_dOff[d] / sizeof(ushort));
                baseVtx = _dBase[d];
            }
            if (count <= 0) continue;
            int bucket = MoverBucket(f, _mvDraw[k].Test);
            s.StageSlot[batchedN] = i;
            s.StageBucket[batchedN] = (byte)bucket;
            s.StageCmd[batchedN] = MoverIndirectCommand(count, first, baseVtx);
            bucketCount[bucket]++;
            batchedN++;
        }
        if (batchedN == 0 && danglyN == 0) return;

        if (!HeldBuffer.Doubled(vk, ref s.Dangly, ref s.DanglyCap, Math.Max((long)_dpUsed * sizeof(float), 64),
                                BufferUse.Storage, MemoryKind.Upload, "vk dangly prev"))
            return;
        if (danglyN > 0 && _dpUsed > 0)
            cl.UpdateBuffer(s.Dangly, 0, MemoryMarshal.AsBytes(_dpStage.Span[.._dpUsed]));

        Span<int> bucketStart = stackalloc int[MoverBucketCount];
        if (batchedN > 0)
        {
            ScatterMoverBuckets(batchedN, s.StageSlot, s.StageBucket, s.StageCmd, bucketCount, bucketStart,
                                s.OrderSlots, s.OrderCmds);
            long slotBytes = Math.Max((long)batchedN * sizeof(int), 1024);
            if (!HeldBuffer.Doubled(vk, ref s.Slots, ref s.SlotCap, slotBytes,
                                    BufferUse.Storage, MemoryKind.Upload, "vk mover slots"))
                return;
            long cmdBytes = Math.Max((long)batchedN * sizeof(MoverDrawCommand), 4096);
            if (!HeldBuffer.Doubled(vk, ref s.Cmds, ref s.CmdCap, cmdBytes,
                                    BufferUse.Indirect, MemoryKind.Upload, "vk mover indirect"))
                return;
            cl.UpdateBuffer(s.Slots, 0, MemoryMarshal.AsBytes(s.OrderSlots.AsSpan(0, batchedN)));
            cl.UpdateBuffer(s.Cmds, 0, MemoryMarshal.AsBytes(s.OrderCmds.AsSpan(0, batchedN)));
        }

        ReadOnlySpan<BufferBinding> own = [new(BindBonesPrev, VkPrevBones), new(BindDanglyPrev, s.Dangly)];
        CommandList side = s.Side!;
        side.Reset();
        int arena0 = c.ArenaUsed;
        VkPassStart(side, w, h);
        var push = new VkBatchPush { AlphaCut = -1f };
        int boundFmt = -1, drawn = 0, mdiCalls = 0;
        CompareOp? boundTest = null;

        if (batchedN > 0)
        {
            int loose = VkMvStageLoose(p, s, vp, in prevVp, w, h, 0, 0);
            if (loose < 0) return;
            VkBindSet(side, p, c, loose, -1, s.Slots, 0, default, own);
            for (int f = 0; f < MeshArena.Formats; f++)
            {
                int bNear = MoverBucket(f, WorldDepth.NearerOrEqual);
                int bEq = MoverBucket(f, CompareOp.Equal);
                if (bucketCount[bNear] == 0 && bucketCount[bEq] == 0) continue;
                side.SetPipeline(pipes[f]);
                side.SetRasterState(new RasterState(CullMode.None));
                side.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)f));
                boundFmt = f;
                boundTest = null;
                for (int di = 0; di < MoverDepthKinds; di++)
                {
                    CompareOp test = MoverDepthFromBucket(di);
                    int b = MoverBucket(f, test);
                    int len = bucketCount[b];
                    if (len == 0) continue;
                    side.SetDepthState(new DepthState(true, false, test));
                    boundTest = test;
                    int start = bucketStart[b];
                    for (int off = 0; off < len; off += MaxMoverIndirectChunk)
                    {
                        int take = Math.Min(len - off, MaxMoverIndirectChunk);
                        int at = start + off;
                        push.DrawBase = at;
                        side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
                        side.DrawIndexedIndirect(s.Cmds, (long)at * sizeof(MoverDrawCommand), take);
                        mdiCalls++;
                    }
                    drawn += len;
                }
            }
        }

        int boundDangly = -1;
        for (int dk = 0; dk < danglyN; dk++)
        {
            int k = s.StageDangly[dk];
            int d = _mvDraw[k].Draw, i = _dSlot[d];
            int count, first, baseVtx;
            if (cullRan)
                CullPassVk.ResolveDrawLod(in _dSrc[d], in _dSph[i], in _dBox[i], out count, out first, out baseVtx);
            else
            {
                count = _dCount[d];
                first = (int)(_dOff[d] / sizeof(ushort));
                baseVtx = _dBase[d];
            }
            if (count <= 0) continue;
            int f = DbVaoKey(i);
            if (f != boundFmt)
            {
                boundFmt = f;
                side.SetPipeline(pipes[f]);
                side.SetRasterState(new RasterState(CullMode.None));
                side.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)f));
                boundTest = null;
            }
            CompareOp test = _mvDraw[k].Test;
            if (test != boundTest)
            {
                boundTest = test;
                side.SetDepthState(new DepthState(true, false, test));
            }
            if (i != boundDangly)
            {
                boundDangly = i;
                int loose = VkMvStageLoose(p, s, vp, in prevVp, w, h, _oDpBase[i], _oDpN[i]);
                if (loose < 0) return;
                VkBindSet(side, p, c, loose, -1, c.Slots, 0, default, own);
            }
            push.DrawBase = d;
            side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
            side.DrawIndexed(count, 1, first, baseVtx);
            drawn++;
        }

        if (drawn == 0) return;
        ReadOnlySpan<ColorAttachment> colors = [new(vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
        _mvDrawn += drawn;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan mover velocities are LIVE -- {drawn} moving record(s) over the camera field ({mdiCalls} indirect, {danglyN} dangly)");
        }
    }

    private static int VkMvStageLoose(VkProg p, VkMvState s, Matrix4x4* vp, in Matrix4x4 prevVp,
                                      int w, int h, int danglyBase, int danglyCount)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        LooseBlock.Set(p.Vp, *vp);
        LooseBlock.Set(s.PrevVp, prevVp);
        LooseBlock.Set(s.Jitter, PostChain.JitterX, PostChain.JitterY);
        LooseBlock.Set(s.Size, (float)w, (float)h);
        LooseBlock.Set(s.DanglyLoc, danglyBase, danglyCount);
        LooseBlock.EndCapture();
        return VkArena(p.Block);
    }

    private static void VkMvEnsureStageCap(VkMvState s, int need)
    {
        if (s.StageSlot.Length >= need) return;
        int cap = Math.Max(256, Math.Max(need, s.StageSlot.Length * 2));
        s.StageSlot = new int[cap];
        s.StageBucket = new byte[cap];
        s.StageCmd = new MoverDrawCommand[cap];
        s.OrderSlots = new int[cap];
        s.OrderCmds = new MoverDrawCommand[cap];
    }

    private static void VkMvEnsureDanglyCap(VkMvState s, int need)
    {
        if (s.StageDangly.Length >= need) return;
        int cap = Math.Max(64, Math.Max(need, s.StageDangly.Length * 2));
        Array.Resize(ref s.StageDangly, cap);
    }

    /// <summary>The sweep's state on <paramref name="vk"/>, replaced whole when the device is another.</summary>
    private static VkMvState VkMvOwner(VkBackend vk)
    {
        VkMvState s = _vkMv;
        if (s.Dev != vk) _vkMv = s = new VkMvState { Dev = vk };
        return s;
    }

    /// <summary>The sweep's program, made once per device; a refusal leaves movers on camera-only vectors, said once.</summary>
    private static bool VkMvEnsure(VkBackend vk, VkMvState s, ExtenderLog log)
    {
        if (s.Tried) return s.Prog != null;
        s.Tried = true;
        s.Side ??= new CommandList("vulkan mover motion", 1 << 16, log);
        s.Prog = VkBuild(vk, VkPrograms.Id.Motion, log);
        if (s.Prog != null)
            LooseBlock.Resolve(s.Prog.Names, () =>
            {
                s.PrevVp = LooseBlock.Loc("uPrevVP"); s.Jitter = LooseBlock.Loc("uJitter");
                s.Size = LooseBlock.Loc("uSize"); s.DanglyLoc = LooseBlock.Loc("uDangly");
            });
        else log.Always("AlloyRenderer: the Vulkan mover velocity program was REFUSED (logged above) -- movers keep camera-only vectors");
        return s.Prog != null;
    }
}
