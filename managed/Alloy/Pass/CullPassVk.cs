using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// <see cref="CullPass"/> on Vulkan: the same compute stages over the same source records and spheres, in GL's order --
/// the prepass set against last frame's pyramid (marking what it rejected), the pyramid rebuilt from the prepass
/// depth, the marked draws retested against it, then the colour set against it.
/// </summary>
internal static class CullPassVk
{
    /// <summary>Everything on one device, replaced whole when the device is (context loss drops it), plus the
    /// inputs the cull site staged for this frame's recording.</summary>
    private sealed class CullVkState
    {
        public VkBackend? Dev;
        public CommandList? Cmds;
        public PipelineId Prog, ProgSort, ProgHiZFirst, ProgHiZ;
        /// <summary>The pipelines did not build or the on-device check disagreed: Alloy has already failed, loudly.</summary>
        public bool Failed, Live;
        /// <summary>This frame's lists were recorded: the passes draw from them rather than from the staged order.</summary>
        public bool Ran;
        public BufferId Ubo, Src, Key, Rej;
        public long SrcCap, KeyCap, RejCap;
        /// <summary>The bounds table as a two-generation ring: a build publishes into <see cref="SphAt"/> and the
        /// shadow bake, recorded ahead of the next build, reads the slot as it stands then -- the generation the
        /// previous build published, which is the bound the GL bake reads too. <see cref="SphSlots"/> is each slot's
        /// published slot count, 0 for a slot nothing has published.</summary>
        public readonly BufferId[] Sph = new BufferId[2];
        public readonly long[] SphCap = new long[2];
        public readonly int[] SphSlots = new int[2];
        public readonly BufferId[] Box = new BufferId[2];
        public readonly long[] BoxCap = new long[2];
        public readonly int[] BoxSlots = new int[2];
        /// <summary>Per-ring-slot CPU mirrors of <see cref="Sph"/> and <see cref="Box"/> so dirty-list overflows
        /// still delta-upload only changed slot runs instead of re-sending the whole tables.</summary>
        public readonly Sphere[][] MirrorSph = [Array.Empty<Sphere>(), Array.Empty<Sphere>()];
        public readonly CullBox[][] MirrorBox = [Array.Empty<CullBox>(), Array.Empty<CullBox>()];
        public readonly bool[] SphMirrorValid = new bool[2];
        public readonly bool[] BoxMirrorValid = new bool[2];
        public int SphAt;
        /// <summary>The bounds buffers a growth replaced: the bake this frame recorded ahead of the build named them,
        /// so their ids must resolve until that recording has run. Destroyed at the next publish.</summary>
        public BufferId SphRetired, BoxRetired;
        /// <summary>Indexed by <see cref="Prepass"/>, <see cref="Colour"/>, <see cref="Retest"/> and
        /// <see cref="Mirror"/>, whose set is allocated only once <see cref="MirrorAsked"/>.</summary>
        public readonly BufferId[] Cmd = new BufferId[Phases], Slot = new BufferId[Phases], Cnt = new BufferId[Phases];
        /// <summary>Each set buffer's own bytes: a set born after the others is sized and grown on its own.</summary>
        public readonly long[] CmdCap = new long[Phases], SlotCap = new long[Phases], CntCap = new long[Phases];
        /// <summary>A mirror phase has asked to be recorded: a session with no planar reflection never buys its
        /// output set, and the first mirror frame falls back to the staged list.</summary>
        public bool MirrorAsked;
        /// <summary>A 1x1 stand-in on the pyramid's slot while no pyramid is built: the cull stage names the sampler
        /// whether or not it tests occlusion, and Vulkan wants every descriptor a pipeline uses written.</summary>
        public ImageId Stand;
        /// <summary>The max-depth pyramid (R32F, half the depth's size, down to 1x1), the view-projection its depth
        /// was drawn under, and whether it is this frame's (<see cref="Fresh"/>) or a prior frame's (<see cref="Stale"/>).</summary>
        public ImageId Pyr;
        /// <summary>The pyramid a resize replaced: this frame's prepass cull bound it before the rebuild, so its id
        /// must resolve until this frame's list has run. Destroyed at the next build.</summary>
        public ImageId Retired;
        public int PyrW, PyrH, PyrLevels;
        public float PyrSrcHalfW, PyrSrcHalfH;
        public Matrix4x4 PyrVp;
        public bool Stale, Fresh, RetestPending;
        /// <summary>The pyramid's move-backs as last seen.</summary>
        public int PyrMoves;
        /// <summary>This frame's list, staged at the cull site; <see cref="Groups"/> 0 means nothing to cut.</summary>
        public CullSrcRec[]? Records;
        public Sphere[]? Spheres;
        public CullBox[]? Boxes;
        /// <summary>Last source-record upload version and draw count on <see cref="Src"/>, for skipping/tail-uploading unchanged ranges.</summary>
        public int LastSrcVer = -1, LastSrcN;
        /// <summary>The staged bounds are this pass's to publish: a world pass's are, a capture pass's are not.</summary>
        public bool Publish;
        public int Groups, DrawN, SphereSlots, RunGroups;
        public CullBlock Block;
        public readonly int[] DirtyScratch = new int[8192];
    }

    /// <summary>Max unchanged slots bridged between dirty sphere/box runs (256 B / 512 B) and delta-run cap before tail upload.</summary>
    private const int MaxBoundsGap = 16, MaxBoundsDeltaRuns = 48;

    private static CullVkState _s = new();

    /// <summary>This port's output sets: the prepass's (which writes the hi-Z verdicts), the colour pass's, the
    /// retest's (the prepass's stale rejections the fresh pyramid clears), and the planar mirror's own.</summary>
    private const int Prepass = CullPass.PhasePrepass, Colour = CullPass.PhaseColour, Retest = CullPass.PhaseRetest,
                      Mirror = CullPass.PhaseMirror, Phases = CullPass.PhaseCount;

    /// <summary>The sets a pass draws.</summary>
    internal const int PhasePrepass = Prepass, PhaseColour = Colour, PhaseRetest = Retest, PhaseMirror = Mirror;

    /// <summary>The prepass cull marked draws the stale pyramid rejected: the frame retests them once it is rebuilt.</summary>
    internal static bool RetestPending => _s.RetestPending;

    /// <summary>The cull recorded this frame's sets; read by the passes after it, false when it staged nothing.</summary>
    internal static bool Ran => _s.Ran;

    /// <summary>Phase <paramref name="p"/>'s five-word draw commands, one per staged draw.</summary>
    internal static BufferId Commands(int p) => _s.Cmd[p];

    /// <summary>Phase <paramref name="p"/>'s survivor count per batch, the count an indirect-count draw reads.</summary>
    internal static BufferId Counts(int p) => _s.Cnt[p];

    /// <summary>Phase <paramref name="p"/>'s compacted draw-to-record order, on the draw-index point.</summary>
    internal static BufferId Slots(int p) => _s.Slot[p];

    /// <summary>The first blended batch: batches below this are opaque/cutout; only batches satisfying
    /// <see cref="IsSortedBatch(int)"/> defer to <c>cx_cullsort_c.glsl</c> (dense, zero-instance tail padding).</summary>
    internal static int CompactBelow => _s.Block.CompactBelow;

    /// <summary>True when batch <paramref name="g"/> runs <c>cx_cullsort_c.glsl</c> (dense back-to-front commands);
    /// false when <c>cx_cull_c.glsl</c> compacts it directly into <see cref="Counts"/> (opaque, cutout, OIT-eligible
    /// blended, water, and additive).</summary>
    internal static bool IsSortedBatch(in CullBlock b, int g)
        => g >= b.CompactBelow && g < b.SortEnd && !(g >= b.NoSortFrom && g < b.NoSortTo);

    /// <inheritdoc cref="IsSortedBatch(in CullBlock, int)"/>
    internal static bool IsSortedBatch(int g) => IsSortedBatch(in _s.Block, g);

    /// <summary>Resolve the draw run <c>cx_cull_c.glsl</c> selected for staged draw <paramref name="src"/> against
    /// <paramref name="sph"/> under <paramref name="b"/>, so direct passes depth-testing against the culled scene
    /// depth (highlight mask, glow occluder, mover velocity) draw the same LOD run as the prepass and colour pass.</summary>
    internal static void ResolveDrawLod(in CullBlock b, in CullSrcRec src, in Sphere sph, bool ran,
                                        out int count, out int firstIndex, out int baseVertex)
    {
        uint cnt = src.IndexCount, first = src.FirstIndex;
        if (ran && !IsSortedBatch(in b, (int)src.Batch)
            && b.LodPx1 > 0f && b.LodScale > 0f && sph.Radius < 1e29f
            && (src.IndexCount1 != 0u || src.IndexCount2 != 0u))
        {
            float dx = sph.Center.X - b.Eye.X, dy = sph.Center.Y - b.Eye.Y, dz = sph.Center.Z - b.Eye.Z;
            float dist = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
            if (dist > 0f)
            {
                float px = 2f * sph.Radius * b.LodScale / dist;
                if (px < b.LodPx2 && src.IndexCount2 != 0u) { cnt = src.IndexCount2; first = src.FirstIndex2; }
                else if (px < b.LodPx1 && src.IndexCount1 != 0u) { cnt = src.IndexCount1; first = src.FirstIndex1; }
            }
        }
        count = (int)cnt;
        firstIndex = (int)first;
        baseVertex = (int)src.BaseVertex;
    }

    /// <inheritdoc cref="ResolveDrawLod(in CullBlock, in CullSrcRec, in Sphere, bool, out int, out int, out int)"/>
    internal static void ResolveDrawLod(in CullSrcRec src, in Sphere sph,
                                        out int count, out int firstIndex, out int baseVertex)
        => ResolveDrawLod(in _s.Block, in src, in sph, _s.Ran, out count, out firstIndex, out baseVertex);

    private static bool HasSortedBatches(in CullBlock b, int groups)
    {
        int from = Math.Max(b.CompactBelow, 0);
        int to = Math.Min(b.SortEnd, groups);
        return from < to && !(b.NoSortFrom <= from && b.NoSortTo >= to);
    }

    /// <summary>The bounds generation most recently published. The shadow bracket records ahead of this frame's
    /// build, so this is the PREVIOUS frame's bounds there -- which is what the bake culls against by design. Null
    /// until a build has published one.</summary>
    internal static BufferId PublishedSpheres => _s.Sph[_s.SphAt];

    /// <summary>...and how many slots that generation holds: a bake naming a higher slot has no bound for it.</summary>
    internal static int PublishedSphereSlots => _s.SphSlots[_s.SphAt];

    /// <summary>Publish <paramref name="sph"/> (and optional tight AABB <paramref name="boxes"/>) as this build's
    /// bounds generation: the ring advances and the slot it moves to takes the bytes, so the slot it left is still
    /// the one a bake recorded before this build reads. False when the device refused a buffer (it logged).</summary>
    internal static bool PublishSpheres(VkBackend vk, CommandList cl, ReadOnlySpan<Sphere> sph,
                                        ReadOnlySpan<CullBox> boxes = default)
    {
        if (_s.Dev != vk) _s = new CullVkState { Dev = vk };
        var s = _s;
        vk.Destroy(s.SphRetired);
        vk.Destroy(s.BoxRetired);
        s.SphRetired = default;
        s.BoxRetired = default;
        int at = s.SphAt ^ 1;
        ReadOnlySpan<byte> bytes = MemoryMarshal.AsBytes(sph);
        long boxBytes = Math.Max((long)sph.Length * Unsafe.SizeOf<CullBox>(), Unsafe.SizeOf<CullBox>());
        if (s.Sph[at].IsNull || bytes.Length > s.SphCap[at])
        {
            // retired, not destroyed: this frame's bake recorded the slot it is replacing and runs in the same submit
            s.SphRetired = s.Sph[at];
            s.SphCap[at] = Math.Max(bytes.Length, 4);
            s.Sph[at] = vk.CreateBuffer(new BufferDesc(s.SphCap[at], BufferUse.Storage, MemoryKind.Upload, "cull bounds"));
            if (s.Sph[at].IsNull) s.SphCap[at] = 0;
        }
        if (s.Box[at].IsNull || boxBytes > s.BoxCap[at])
        {
            s.BoxRetired = s.Box[at];
            s.BoxCap[at] = boxBytes;
            s.Box[at] = vk.CreateBuffer(new BufferDesc(s.BoxCap[at], BufferUse.Storage, MemoryKind.Upload, "cull boxes"));
            if (s.Box[at].IsNull) s.BoxCap[at] = 0;
        }
        s.SphSlots[at] = 0;
        s.BoxSlots[at] = 0;
        s.SphMirrorValid[at] = false;
        s.BoxMirrorValid[at] = false;
        if (s.Sph[at].IsNull || s.Box[at].IsNull) return false;
        cl.UpdateBuffer(s.Sph[at], 0, bytes);
        UploadBoxesFull(cl, s.Box[at], sph.Length, boxes);
        s.SphSlots[at] = sph.Length;
        s.BoxSlots[at] = sph.Length;
        s.SphAt = at;
        return true;
    }

    private static void UploadBoxesFull(CommandList cl, BufferId dst, int slots, ReadOnlySpan<CullBox> boxes)
    {
        int stride = Unsafe.SizeOf<CullBox>();
        if (boxes.IsEmpty)
        {
            cl.ZeroBuffer(dst, 0, Math.Max((long)slots * stride, stride));
            return;
        }
        int copyN = Math.Min(slots, boxes.Length);
        if (copyN > 0) cl.UpdateBuffer(dst, 0, MemoryMarshal.AsBytes(boxes.Slice(0, copyN)));
        if (copyN < slots) cl.ZeroBuffer(dst, (long)copyN * stride, (long)(slots - copyN) * stride);
    }

    /// <summary>Delta overload of <see cref="PublishSpheres(VkBackend, CommandList, ReadOnlySpan{Sphere}, ReadOnlySpan{CullBox})"/>
    /// without caller boxes (zeros the box buffer so the cull falls back to spheres).</summary>
    internal static bool PublishSpheres(VkBackend vk, CommandList cl, ReadOnlySpan<Sphere> sph,
                                        ReadOnlySpan<int> dirtyPrev, ReadOnlySpan<int> dirtyCurr, bool full)
        => PublishSpheres(vk, cl, sph, default, dirtyPrev, dirtyCurr, full);

    /// <summary>Delta overload of <see cref="PublishSpheres(VkBackend, CommandList, ReadOnlySpan{Sphere}, ReadOnlySpan{CullBox})"/>:
    /// uploads coalesced changed sphere and box runs into the rotating ring slot from <paramref name="dirtyPrev"/> /
    /// <paramref name="dirtyCurr"/>, falling back to a per-slot mirror diff on dirty-list overflow and a full upload
    /// only on buffer creation, growth, or an unseeded mirror.</summary>
    internal static bool PublishSpheres(VkBackend vk, CommandList cl, ReadOnlySpan<Sphere> sph, ReadOnlySpan<CullBox> boxes,
                                        ReadOnlySpan<int> dirtyPrev, ReadOnlySpan<int> dirtyCurr, bool full)
    {
        if (_s.Dev != vk) _s = new CullVkState { Dev = vk };
        var s = _s;
        vk.Destroy(s.SphRetired);
        vk.Destroy(s.BoxRetired);
        s.SphRetired = default;
        s.BoxRetired = default;
        int at = s.SphAt ^ 1;
        ReadOnlySpan<byte> bytes = MemoryMarshal.AsBytes(sph);
        int boxStride = Unsafe.SizeOf<CullBox>();
        long boxBytes = Math.Max((long)sph.Length * boxStride, boxStride);
        bool hasFullBoxes = !boxes.IsEmpty && boxes.Length >= sph.Length;
        bool needFullSph = s.Sph[at].IsNull || bytes.Length > s.SphCap[at] || s.SphSlots[at] < sph.Length
                        || !s.SphMirrorValid[at] || s.MirrorSph[at].Length < sph.Length;
        bool needFullBox = !hasFullBoxes || s.Box[at].IsNull || boxBytes > s.BoxCap[at] || s.BoxSlots[at] < sph.Length
                        || !s.BoxMirrorValid[at] || s.MirrorBox[at].Length < sph.Length;
        if (s.Sph[at].IsNull || bytes.Length > s.SphCap[at])
        {
            s.SphRetired = s.Sph[at];
            s.SphCap[at] = Math.Max(bytes.Length, 4);
            s.Sph[at] = vk.CreateBuffer(new BufferDesc(s.SphCap[at], BufferUse.Storage, MemoryKind.Upload, "cull bounds"));
            if (s.Sph[at].IsNull) s.SphCap[at] = 0;
        }
        if (s.Box[at].IsNull || boxBytes > s.BoxCap[at])
        {
            s.BoxRetired = s.Box[at];
            s.BoxCap[at] = boxBytes;
            s.Box[at] = vk.CreateBuffer(new BufferDesc(s.BoxCap[at], BufferUse.Storage, MemoryKind.Upload, "cull boxes"));
            if (s.Box[at].IsNull) s.BoxCap[at] = 0;
        }
        if (s.Sph[at].IsNull || s.Box[at].IsNull)
        {
            s.SphSlots[at] = 0; s.BoxSlots[at] = 0;
            s.SphMirrorValid[at] = false; s.BoxMirrorValid[at] = false;
            return false;
        }
        if (needFullSph)
        {
            cl.UpdateBuffer(s.Sph[at], 0, bytes);
            if (s.MirrorSph[at].Length < sph.Length)
                s.MirrorSph[at] = new Sphere[Math.Max(sph.Length, Math.Max(256, s.MirrorSph[at].Length * 2))];
            sph.CopyTo(s.MirrorSph[at]);
            s.SphMirrorValid[at] = true;
        }
        if (needFullBox)
        {
            UploadBoxesFull(cl, s.Box[at], sph.Length, boxes);
            if (hasFullBoxes)
            {
                if (s.MirrorBox[at].Length < sph.Length)
                    s.MirrorBox[at] = new CullBox[Math.Max(sph.Length, Math.Max(256, s.MirrorBox[at].Length * 2))];
                boxes.Slice(0, sph.Length).CopyTo(s.MirrorBox[at]);
                s.BoxMirrorValid[at] = true;
            }
            else
            {
                s.BoxMirrorValid[at] = false;
            }
        }
        if (!needFullSph || !needFullBox)
        {
            int total = dirtyPrev.Length + dirtyCurr.Length;
            if (!full && total <= s.DirtyScratch.Length)
            {
                if (total > 0)
                {
                    Span<int> idx = s.DirtyScratch.AsSpan(0, total);
                    dirtyPrev.CopyTo(idx);
                    dirtyCurr.CopyTo(idx.Slice(dirtyPrev.Length));
                    idx.Sort();
                    if (!needFullSph) UploadDirtySpheres(cl, s.Sph[at], sph, s.MirrorSph[at], idx);
                    if (!needFullBox) UploadDirtyBoxes(cl, s.Box[at], boxes.Slice(0, sph.Length), s.MirrorBox[at], idx);
                }
            }
            else
            {
                if (!needFullSph) DiffUploadSpheres(cl, s.Sph[at], sph, s.MirrorSph[at]);
                if (!needFullBox) DiffUploadBoxes(cl, s.Box[at], boxes.Slice(0, sph.Length), s.MirrorBox[at]);
            }
        }
        s.SphSlots[at] = sph.Length;
        s.BoxSlots[at] = sph.Length;
        s.SphAt = at;
        return true;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool SphereChanged(in Sphere a, in Sphere b)
        => a.Center != b.Center || a.Radius != b.Radius;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool BoxChanged(in CullBox a, in CullBox b)
        => a.Min != b.Min || a.Max != b.Max;

    /// <summary>Upload coalesced changed sphere runs from <paramref name="sortedIdx"/> and sync <paramref name="mirror"/>.</summary>
    private static void UploadDirtySpheres(CommandList cl, BufferId dst, ReadOnlySpan<Sphere> src, Sphere[] mirror, ReadOnlySpan<int> sortedIdx)
    {
        int n = src.Length;
        int stride = Unsafe.SizeOf<Sphere>();
        Span<Sphere> mir = mirror.AsSpan(0, n);
        int runStart = -1, lastDiff = -1, prev = -1, runs = 0, sentSlots = 0;
        for (int k = 0; k < sortedIdx.Length; k++)
        {
            int slot = sortedIdx[k];
            if ((uint)slot >= (uint)n || slot == prev) continue;
            prev = slot;
            if (!SphereChanged(in src[slot], in mir[slot])) continue;
            if (runStart < 0) { runStart = lastDiff = slot; }
            else if (slot <= lastDiff + 1 + MaxBoundsGap) { lastDiff = slot; }
            else
            {
                int len = lastDiff - runStart + 1;
                if (runs >= MaxBoundsDeltaRuns || (sentSlots + len) * 2 > n)
                {
                    src.Slice(runStart).CopyTo(mir.Slice(runStart));
                    cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart)));
                    return;
                }
                src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
                cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
                sentSlots += len;
                runs++;
                runStart = lastDiff = slot;
            }
        }
        if (runStart >= 0)
        {
            int len = lastDiff - runStart + 1;
            src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
            cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
        }
    }

    /// <summary>Upload coalesced changed box runs from <paramref name="sortedIdx"/> and sync <paramref name="mirror"/>.</summary>
    private static void UploadDirtyBoxes(CommandList cl, BufferId dst, ReadOnlySpan<CullBox> src, CullBox[] mirror, ReadOnlySpan<int> sortedIdx)
    {
        int n = src.Length;
        int stride = Unsafe.SizeOf<CullBox>();
        Span<CullBox> mir = mirror.AsSpan(0, n);
        int runStart = -1, lastDiff = -1, prev = -1, runs = 0, sentSlots = 0;
        for (int k = 0; k < sortedIdx.Length; k++)
        {
            int slot = sortedIdx[k];
            if ((uint)slot >= (uint)n || slot == prev) continue;
            prev = slot;
            if (!BoxChanged(in src[slot], in mir[slot])) continue;
            if (runStart < 0) { runStart = lastDiff = slot; }
            else if (slot <= lastDiff + 1 + MaxBoundsGap) { lastDiff = slot; }
            else
            {
                int len = lastDiff - runStart + 1;
                if (runs >= MaxBoundsDeltaRuns || (sentSlots + len) * 2 > n)
                {
                    src.Slice(runStart).CopyTo(mir.Slice(runStart));
                    cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart)));
                    return;
                }
                src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
                cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
                sentSlots += len;
                runs++;
                runStart = lastDiff = slot;
            }
        }
        if (runStart >= 0)
        {
            int len = lastDiff - runStart + 1;
            src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
            cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
        }
    }

    /// <summary>Linear-diff <paramref name="src"/> against <paramref name="mirror"/> and upload only coalesced changed sphere runs.</summary>
    private static void DiffUploadSpheres(CommandList cl, BufferId dst, ReadOnlySpan<Sphere> src, Sphere[] mirror)
    {
        int n = src.Length;
        int stride = Unsafe.SizeOf<Sphere>();
        Span<Sphere> mir = mirror.AsSpan(0, n);
        int runStart = -1, lastDiff = -1, runs = 0, sentSlots = 0;
        for (int i = 0; i < n; i++)
        {
            if (!SphereChanged(in src[i], in mir[i])) continue;
            if (runStart < 0) { runStart = lastDiff = i; }
            else if (i <= lastDiff + 1 + MaxBoundsGap) { lastDiff = i; }
            else
            {
                int len = lastDiff - runStart + 1;
                if (runs >= MaxBoundsDeltaRuns || (sentSlots + len) * 2 > n)
                {
                    src.Slice(runStart).CopyTo(mir.Slice(runStart));
                    cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart)));
                    return;
                }
                src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
                cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
                sentSlots += len;
                runs++;
                runStart = lastDiff = i;
            }
        }
        if (runStart >= 0)
        {
            int len = lastDiff - runStart + 1;
            src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
            cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
        }
    }

    /// <summary>Linear-diff <paramref name="src"/> against <paramref name="mirror"/> and upload only coalesced changed box runs.</summary>
    private static void DiffUploadBoxes(CommandList cl, BufferId dst, ReadOnlySpan<CullBox> src, CullBox[] mirror)
    {
        int n = src.Length;
        int stride = Unsafe.SizeOf<CullBox>();
        Span<CullBox> mir = mirror.AsSpan(0, n);
        int runStart = -1, lastDiff = -1, runs = 0, sentSlots = 0;
        for (int i = 0; i < n; i++)
        {
            if (!BoxChanged(in src[i], in mir[i])) continue;
            if (runStart < 0) { runStart = lastDiff = i; }
            else if (i <= lastDiff + 1 + MaxBoundsGap) { lastDiff = i; }
            else
            {
                int len = lastDiff - runStart + 1;
                if (runs >= MaxBoundsDeltaRuns || (sentSlots + len) * 2 > n)
                {
                    src.Slice(runStart).CopyTo(mir.Slice(runStart));
                    cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart)));
                    return;
                }
                src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
                cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
                sentSlots += len;
                runs++;
                runStart = lastDiff = i;
            }
        }
        if (runStart >= 0)
        {
            int len = lastDiff - runStart + 1;
            src.Slice(runStart, len).CopyTo(mir.Slice(runStart, len));
            cl.UpdateBuffer(dst, (long)runStart * stride, MemoryMarshal.AsBytes(src.Slice(runStart, len)));
        }
    }
    /// <summary>Room for the fixture's uploads, blocks and binds; the frame's own list is <see cref="VulkanFrame"/>'s.</summary>
    private const int ArenaBytes = 4096;
    /// <summary>The mirror-plane height that clips nothing: only the planar reflection's dispatch sets one.</summary>
    private const float NoClipPlane = -1e30f;

    /// <summary>Stage this frame's draw list for <see cref="Record"/>. Zero groups (a probe capture, or
    /// <c>/alloy cull 0</c>) stages no list, so none from an older pass stays armed -- but a world pass still
    /// publishes its bounds, which the shadow bake reads whether or not this pass cuts anything with them.</summary>
    internal static unsafe void Stage(int groups, int drawN, CullSrcRec[] src, Sphere[] sph, int sphereSlots,
                                      float lodScale, int compactBelow, Vector3 eye, Matrix4x4* vp,
                                      CullBox[]? boxes = null, int noSortFrom = 0, int noSortTo = 0, int sortEnd = -1)
    {
        var s = _s;
        s.Spheres = sph; s.Boxes = boxes; s.SphereSlots = sphereSlots;
        s.Publish = groups > 0 && drawN > 0;
        s.Groups = CullPass.Mode > CullPass.ModeOff && drawN > 0 ? groups : 0;
        if (s.Groups <= 0) return;
        s.Records = src; s.DrawN = drawN;
        int cb = Math.Clamp(compactBelow, 0, groups);
        int se = sortEnd < 0 ? groups : Math.Clamp(sortEnd, cb, groups);
        int nsf = Math.Clamp(noSortFrom, 0, groups);
        int nst = Math.Clamp(noSortTo, nsf, groups);
        float lodBias = MathF.Max(Lod.Bias.V, 0.01f);
        float lodPx1 = MeshLod.On ? Lod.Px1.V / lodBias : 0f;
        float lodPx2 = MeshLod.On ? MathF.Min(Lod.Px2.V, Lod.Px1.V) / lodBias : 0f;
        float hlodDist = Lod.Hlod.V ? MathF.Max(Lod.HlodDist.V, 0f) : 0f;
        float smallPx = MathF.Max(Lod.SmallPx.V, 0f);
        s.Block = new CullBlock
        {
            DrawN = drawN, Vp = *vp, PyrVp = *vp, LodPx = MathF.Max(CullPass.LodPx, 0f), LodScale = lodScale,
            ClipZ = NoClipPlane, CompactBelow = cb, NoSortFrom = nsf, NoSortTo = nst, SortEnd = se,
            LodPx1 = lodPx1, LodPx2 = lodPx2, HlodDist = hlodDist, SmallPx = smallPx,
            Eye = new Vector4(eye, 0f),
        };
        CullPass.Planes(in *vp, s.Block.Planes, eye);
        float opaque = CullPass.FogCull ? SceneFog.OpaqueDistance() : float.PositiveInfinity;
        s.Block.FogCull = float.IsInfinity(opaque) ? 0f : opaque;
        Vector3 origin = SceneFog.Origin(out bool radial);
        s.Block.FogOrigin = new Vector4(origin, radial ? 1f : 0f);
    }

    /// <summary>Record the staged list's upload and the prepass set into <paramref name="cl"/>, ahead of anything
    /// that reads them; the colour set waits for <see cref="RecordColour"/>. False (logged) when the device refused
    /// the pass: the frame has no other visibility test, so the caller fails Alloy.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, ExtenderLog log, int srcVer = -1, int dirtyFrom = 0)
    {
        if (!Ensure(vk, log)) return false;
        var s = _s;
        int groups = s.Groups;
        bool publish = s.Publish;
        s.Groups = 0;
        s.Publish = false;
        s.Ran = s.Fresh = s.RetestPending = false;
        Follow(vk, s);
        if (publish && s.Spheres != null)
        {
            AlloyRenderer.TakeCullSphereDirty(out ReadOnlySpan<int> dirtyPrev, out ReadOnlySpan<int> dirtyCurr, out bool full);
            ReadOnlySpan<CullBox> boxSpan = s.Boxes != null ? s.Boxes.AsSpan(0, Math.Min(s.SphereSlots, s.Boxes.Length)) : default;
            if (!PublishSpheres(vk, cl, s.Spheres.AsSpan(0, s.SphereSlots), boxSpan, dirtyPrev, dirtyCurr, full))
            {
                log.Always("CullPassVk: the device REFUSED the cull bounds buffer -- no visibility test and no shadow bounds");
                return false;
            }
        }
        if (groups <= 0 || s.Records == null) return true;
        if (!Upload(vk, cl, groups, s.DrawN, s.Records, srcVer, dirtyFrom)) return false;
        s.RunGroups = groups;
        Phase(cl, Prepass, groups, ref s.Block, Occludes && CullPass.Retest);
        s.Ran = true;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"CullPassVk: LIVE -- {s.DrawN} draws in {groups} batches culled on Vulkan (frustum, LOD, fog, "
                     + (CullPass.Mode >= CullPass.ModeHiZ ? "hi-Z off the Vulkan prepass depth with the retest)" : "hi-Z off by alloy.cull)"));
        }
        return true;
    }

    /// <summary>The retest set into <paramref name="cl"/>: what the stale pyramid rejected, against the one
    /// <see cref="BuildHiZ"/> just made. Only when <see cref="RetestPending"/>.</summary>
    internal static void RecordRetest(CommandList cl)
    {
        var s = _s;
        if (s.Ran && s.RetestPending) Phase(cl, Retest, s.RunGroups, ref s.Block, Occludes);
    }

    /// <summary>The colour set into <paramref name="cl"/>, against this frame's pyramid when one was built.</summary>
    internal static void RecordColour(CommandList cl)
    {
        var s = _s;
        if (s.Ran) Phase(cl, Colour, s.RunGroups, ref s.Block, Occludes);
    }

    /// <summary>The planar mirror's own set into <paramref name="cl"/>: this frame's list against the mirrored
    /// view-projection, from <paramref name="eye"/>, with everything wholly below <paramref name="clipZ"/> dropped and
    /// the sub-pixel test at the mirror target's <paramref name="lodScale"/>. False = draw the staged list, which is
    /// also the first mirror frame of a session: that one asks for the set the next upload allocates.</summary>
    internal static bool RecordMirror(CommandList cl, in Matrix4x4 vp, Vector3 eye, float clipZ, float lodScale)
    {
        var s = _s;
        if (!s.Ran) return false;
        // the ask is what buys the set, so the first mirror frame of a session draws the staged list
        s.MirrorAsked = true;
        if (s.Cmd[Mirror].IsNull) return false;
        // a copy: the colour set the frame already drew from keeps its own block and its own verdicts
        CullBlock b = s.Block;
        b.Vp = b.PyrVp = vp;
        b.Eye = new Vector4(eye, 0f);
        b.ClipZ = clipZ;
        b.LodScale = MathF.Max(lodScale, 0f);
        // the fog's horizon is the real camera's; the mirrored eye would measure it from the wrong side
        b.FogCull = 0f;
        CullPass.Planes(in vp, b.Planes, eye);
        Phase(cl, Mirror, s.RunGroups, ref b, false);
        return true;
    }

    /// <summary>The cull's own fixture on a device with no game behind it, for the goldens: the same build and the
    /// same <see cref="DeviceCheck"/> a session runs at its first frame, on <paramref name="vk"/>.</summary>
    internal static void GoldenCheck(VkBackend vk, Checker check, ExtenderLog log)
        => check.Expect(Ensure(vk, log), "the cull builds on this device and its fixture agrees with the reference list");

    /// <summary>The device's pipelines and constant resources, then the on-device check, once per device.</summary>
    private static bool Ensure(VkBackend vk, ExtenderLog log)
    {
        if (_s.Dev != vk) _s = new CullVkState { Dev = vk };
        var s = _s;
        if (s.Failed) return false;
        if (!s.Prog.IsNull) return true;
        s.Cmds = new CommandList("vulkan cull check", ArenaBytes, log);
        s.Prog = vk.CreateCompute(CullPass.CullCs, "CullPassVk frustum cull");
        s.ProgSort = vk.CreateCompute(CullPass.SortCs, "CullPassVk back-to-front rank sort");
        s.Ubo = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<CullBlock>(), BufferUse.Uniform, MemoryKind.Upload, "cull block"));
        s.ProgHiZFirst = vk.CreateCompute(HiZCs.Replace(VersionLine, VersionLine + "#define CX_HIZ_FIRST\n"), "CullPassVk hi-Z first level");
        s.ProgHiZ = vk.CreateCompute(HiZCs, "CullPassVk hi-Z level");
        s.Stand = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, "cull pyramid stand-in"));
        if (s.Prog.IsNull || s.ProgSort.IsNull || s.ProgHiZFirst.IsNull || s.ProgHiZ.IsNull || s.Ubo.IsNull || s.Stand.IsNull)
        {
            s.Failed = true;
            log.Always("CullPassVk: the device REFUSED the cull's pipelines or constants (logged above)");
            return false;
        }
        if ((SelfCheckGuard.Enabled || Renderer.GpuDebug.Boot) && !DeviceCheck(vk, log))
        {
            s.Failed = true;
            log.Always("CullPassVk: the device's cull DISAGREES with the reference draw list (DeviceCheck above)");
            return false;
        }
        return true;
    }

    private static string HiZCs => ShaderSource.Get("cx_hiz_c.glsl");

    /// <summary>The first line of every embedded stage; a variant's define goes right after it.</summary>
    private const string VersionLine = VkGlsl.Version;

    /// <summary>The pyramid's local size, as <c>cx_hiz_c.glsl</c> declares it.</summary>
    private const int HiZGroup = 8;

    /// <summary>Upload the draw list into <paramref name="cl"/>, every phase's sets sized for it; the bounds are
    /// <see cref="PublishSpheres"/>'s. Skips <c>cull source</c> upload when <paramref name="srcVer"/> &gt;= 0 matches
    /// the last upload on an ungrown buffer, and uploads only <paramref name="dirtyFrom"/>.. when only the tail moved.
    /// False when the device refused a buffer (logged).</summary>
    private static bool Upload(VkBackend vk, CommandList cl, int groups, int drawN, CullSrcRec[] src, int srcVer = -1, int dirtyFrom = 0)
    {
        var s = _s;
        ReadOnlySpan<byte> srcBytes = MemoryMarshal.AsBytes(src.AsSpan(0, drawN));
        BufferId prevSrc = s.Src;
        HeldBuffer.Grow(vk, ref s.Src, ref s.SrcCap, srcBytes.Length, BufferUse.Storage, MemoryKind.Upload, "cull source");
        const BufferUse Out = BufferUse.Storage | BufferUse.Indirect | BufferUse.CopySrc;
        int phases = s.MirrorAsked ? Phases : Mirror;
        for (int p = 0; p < phases; p++)
        {
            HeldBuffer.Zeroed(vk, cl, ref s.Cmd[p], ref s.CmdCap[p], (long)drawN * CullPass.CmdUints * sizeof(uint), Out, "cull commands");
            HeldBuffer.Zeroed(vk, cl, ref s.Slot[p], ref s.SlotCap[p], (long)drawN * sizeof(uint), Out, "cull slots");
            HeldBuffer.Zeroed(vk, cl, ref s.Cnt[p], ref s.CntCap[p], (long)groups * sizeof(uint), Out, "cull counts");
        }
        HeldBuffer.Zeroed(vk, cl, ref s.Key, ref s.KeyCap, (long)drawN * sizeof(float), BufferUse.Storage, "cull sort keys");
        HeldBuffer.Zeroed(vk, cl, ref s.Rej, ref s.RejCap, (long)drawN * sizeof(uint), BufferUse.Storage, "cull hi-Z verdicts");
        if (s.Src.IsNull || s.Key.IsNull || s.Rej.IsNull) { s.LastSrcVer = -1; s.LastSrcN = 0; return false; }
        for (int p = 0; p < phases; p++) if (s.Cmd[p].IsNull || s.Slot[p].IsNull || s.Cnt[p].IsNull) { s.LastSrcVer = -1; s.LastSrcN = 0; return false; }
        bool grow = s.Src != prevSrc;
        if (srcVer >= 0 && !grow)
        {
            if (srcVer == s.LastSrcVer && s.LastSrcN == drawN) return true;
            if (dirtyFrom > 0 && dirtyFrom <= drawN && s.LastSrcVer >= 0 && srcVer == s.LastSrcVer + 1 && s.LastSrcN >= dirtyFrom)
            {
                if (dirtyFrom < drawN)
                {
                    int stride = Unsafe.SizeOf<CullSrcRec>();
                    cl.UpdateBuffer(s.Src, (long)dirtyFrom * stride, srcBytes.Slice(dirtyFrom * stride));
                }
                s.LastSrcVer = srcVer;
                s.LastSrcN = drawN;
                return true;
            }
        }
        cl.UpdateBuffer(s.Src, 0, srcBytes);
        s.LastSrcVer = srcVer;
        s.LastSrcN = drawN;
        return true;
    }

    /// <summary><c>alloy.cull</c> asks for the occlusion test.</summary>
    private static bool Occludes => CullPass.Mode >= CullPass.ModeHiZ;

    /// <summary>One phase's dispatches into <paramref name="cl"/>: the
    /// prepass tests the prior pyramid in its own clip space and marks its rejects, the retest reads those marks,
    /// and the retest and colour sets test this frame's pyramid when there is one and <paramref name="occlude"/>.</summary>
    private static void Phase(CommandList cl, int p, int groups, ref CullBlock b, bool occlude)
    {
        var s = _s;
        bool hiZ = occlude && !s.Pyr.IsNull && (p == Prepass ? s.Stale : s.Fresh);
        if (p == Prepass) s.RetestPending = hiZ;
        b.Rej = p == Prepass ? CullPass.RejWrite : p == Retest ? CullPass.RejRead : CullPass.RejOff;
        b.HiZ = hiZ ? 1 : 0;
        Matrix4x4 vp = b.Vp;
        b.PyrVp = hiZ && p == Prepass ? s.PyrVp : vp;
        b.PyrSize = new Vector2(s.PyrSrcHalfW > 0f ? s.PyrSrcHalfW : s.PyrW, s.PyrSrcHalfH > 0f ? s.PyrSrcHalfH : s.PyrH);
        b.MaxLod = Math.Max(s.PyrLevels - 1, 0);
        int groups1D = (b.DrawN + CullPass.GroupSize - 1) / CullPass.GroupSize;
        Span<byte> blk = stackalloc byte[Std140.BlockBytes<CullBlock>()];
        blk.Clear();
        MemoryMarshal.Write(blk, in b);
        ReadOnlySpan<BufferBinding> ubo = [new(UboSlots.Cull, s.Ubo)];
        ReadOnlySpan<ImageBinding> pyr = [new(CullPass.PyramidUnit, hiZ ? s.Pyr : s.Stand)];
        cl.ZeroBuffer(s.Cnt[p], 0, (long)groups * sizeof(uint));
        cl.UpdateBuffer(s.Ubo, 0, blk);
        ReadOnlySpan<BufferBinding> storage =
        [
            new(CullPass.BindSrc, s.Src), new(CullPass.BindSphere, s.Sph[s.SphAt]), new(CullPass.BindCmd, s.Cmd[p]),
            new(CullPass.BindOutSlot, s.Slot[p]), new(CullPass.BindCount, s.Cnt[p]), new(CullPass.BindKey, s.Key),
            new(CullPass.BindRej, s.Rej), new(CullPass.BindBox, s.Box[s.SphAt]),
        ];
        cl.SetPipeline(s.Prog);
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(ubo, storage, pyr, default));
        cl.Dispatch(groups1D);
        // the rank reads keys every invocation of the cull wrote: the backend's barrier after a dispatch orders it.
        // Skip the O(N^2) sort dispatch completely whenever no batch requires back-to-front ordering (or on retest).
        if (p == Retest || !HasSortedBatches(in b, groups)) return;
        ReadOnlySpan<BufferBinding> sortStorage =
        [
            new(CullPass.BindSrc, s.Src), new(CullPass.BindCmd, s.Cmd[p]), new(CullPass.BindOutSlot, s.Slot[p]),
            new(CullPass.BindKey, s.Key),
        ];
        cl.SetPipeline(s.ProgSort);
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(ubo, sortStorage, default, default));
        cl.Dispatch(groups1D);
    }

    /// <summary>The max-depth pyramid from <paramref name="depth"/> (<paramref name="w"/> x <paramref name="h"/>, drawn
    /// under the staged view-projection) into <paramref name="cl"/>: half
    /// size, each texel the max of the 3x3 under it. It is this frame's for the retest and colour sets and next frame's
    /// stale one for its prepass. Nothing when the cull did not run or hi-Z is off.</summary>
    internal static void BuildHiZ(VkBackend vk, CommandList cl, ImageId depth, int w, int h)
    {
        var s = _s;
        vk.Destroy(s.Retired);
        s.Retired = default;
        if (!s.Ran || !Occludes || !EnsurePyramid(vk, w / 2, h / 2)) return;
        s.PyrSrcHalfW = w * 0.5f;
        s.PyrSrcHalfH = h * 0.5f;
        Reduce(cl, depth);
        s.Fresh = true;
        s.Stale = true;
        s.PyrVp = s.Block.Vp;
    }

    /// <summary>Every level of the pyramid from <paramref name="src"/>: level 0 off its sampled view, each next level
    /// off the one above through their storage views.</summary>
    private static void Reduce(CommandList cl, ImageId src)
    {
        var s = _s;
        for (int i = 0; i < s.PyrLevels; i++)
        {
            int lw = Math.Max(s.PyrW >> i, 1), lh = Math.Max(s.PyrH >> i, 1);
            ReadOnlySpan<ImageBinding> sampled = i == 0 ? [new(0, src)] : default;
            ReadOnlySpan<ImageBinding> images = i == 0 ? [new(0, s.Pyr, default, 0)] : [new(0, s.Pyr, default, i), new(1, s.Pyr, default, i - 1)];
            cl.SetPipeline(i == 0 ? s.ProgHiZFirst : s.ProgHiZ);
            VkBindTally.Count(VkBindBy.Compute);
            cl.BindSet(0, new BindSet(default, default, sampled, images));
            cl.Dispatch((lw + HiZGroup - 1) / HiZGroup, (lh + HiZGroup - 1) / HiZGroup);
        }
    }

    /// <summary>The pyramid moved back to device memory and holds nothing: the prepass tests no occlusion until it is reduced again.</summary>
    private static void Follow(VkBackend vk, CullVkState s)
    {
        if (vk.MovedBack(ref s.PyrMoves, s.Pyr)) s.Stale = false;
    }

    /// <summary>A prior frame's pyramid in <paramref name="pyr"/> is no longer tested against once <paramref name="moved"/>
    /// has run between two frames' follows.</summary>
    internal static bool DropsForCheck(VkBackend vk, ImageId pyr, Action moved)
    {
        var s = new CullVkState { Dev = vk, Pyr = pyr };
        Follow(vk, s);
        s.Stale = true;
        moved();
        Follow(vk, s);
        return !s.Stale;
    }

    /// <summary>The pyramid at <paramref name="w"/> x <paramref name="h"/>, remade (and no longer stale) on a resize.</summary>
    private static bool EnsurePyramid(VkBackend vk, int w, int h)
    {
        var s = _s;
        w = Math.Max(w, 1); h = Math.Max(h, 1);
        if (!s.Pyr.IsNull && w == s.PyrW && h == s.PyrH) return true;
        s.Retired = s.Pyr;
        s.Stale = false;
        s.PyrSrcHalfW = 0f; s.PyrSrcHalfH = 0f;
        int levels = 1;
        while ((w >> levels) > 0 || (h >> levels) > 0) levels++;
        s.Pyr = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, w, h, 1, levels, 1, 1,
                                             ImageUse.Sampled | ImageUse.Storage, "cull hi-Z pyramid"));
        s.PyrW = s.Pyr.IsNull ? 0 : w; s.PyrH = s.Pyr.IsNull ? 0 : h; s.PyrLevels = s.Pyr.IsNull ? 0 : levels;
        return !s.Pyr.IsNull;
    }

    /// <summary>The cull on this device over a fixed ten-draw list, read back and held against <see cref="CullPass"/>'s
    /// parity fixture. Oracle: the hand-counted survivors, slots and order that fixture asserts, written out again here.</summary>
    private static bool DeviceCheck(VkBackend vk, ExtenderLog log)
    {
        var check = new Checker(log, "CullPassVk.DeviceCheck");
        const int drawN = 10, groups = 3;
        ReadOnlySpan<int> start = [0, 0, 0, 3, 3, 3, 6, 6, 6, 6];
        var src = new CullSrcRec[drawN];
        var sph = new Sphere[drawN];
        for (int n = 0; n < drawN; n++)
        {
            CullPass.Pack(ref src[n], 30 + n, 2 * n, n, n, Math.Min(n / 3, groups - 1), start[n]);
            sph[n] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
        }
        sph[1].Center.X = 500f;
        sph[4].Radius = AlloyRenderer.NeverCull;
        sph[5].Radius = 0.001f;
        sph[7].Center.Z = -30f;
        sph[8].Center.Z = -30f;
        sph[9].Center.X = 500f;
        Matrix4x4 vp = Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0, 0, -10), Vector3.UnitY)
                     * Matrix4x4.CreatePerspectiveFieldOfView(1.0f, 1.0f, 1f, 100f);
        var b = new CullBlock { DrawN = drawN, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 2, SortEnd = groups };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[groups];
        var slot = new int[drawN];
        var cmd = new DrawCmdRec[drawN];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;

        check.Expect(_s.Cmd[Mirror].IsNull && !_s.Cmd[Colour].IsNull,
            "no mirror has asked yet, so the frame's phases hold their sets and the mirror's is not allocated");
        check.Expect(cnt[0] == 2 && cnt[1] == 3 && cnt[2] == 3,
            $"survivors per batch are 2, 3, 3 (got {cnt[0]}, {cnt[1]}, {cnt[2]}): the off-frustum draws 1 and 9 are dropped, nothing else");
        check.Expect((slot[0], slot[1]) is (0, 2) or (2, 0), "batch 0 compacts draws 0 and 2, in either order");
        check.Expect(Same(slot.AsSpan(3, 3), [3, 4, 5]), "batch 1 keeps draws 3, 4 and 5, in any order");
        check.Expect(slot[6] == 7 && slot[7] == 8 && slot[8] == 6 && slot[9] == 9,
            $"the sorted batch is 7, 8, 6 farthest first with the tie on the lower index, and 9 pads it (got {slot[6]}, {slot[7]}, {slot[8]}, {slot[9]})");
        check.Expect(cmd[9].InstanceCount == 0u && cmd[6].InstanceCount == 1u && cmd[7].InstanceCount == 1u && cmd[8].InstanceCount == 1u,
            "the dropped sorted draw is a zero-instance command behind three single-instance survivors");
        bool ranges = true;
        foreach (int o in (ReadOnlySpan<int>)[0, 1, 3, 4, 5, 6, 7, 8, 9])
        {
            int d = slot[o];
            ranges &= d >= 0 && d < drawN && cmd[o].Count == (uint)(30 + d) && cmd[o].FirstIndex == (uint)d
                   && cmd[o].BaseVertex == (uint)d && cmd[o].BaseInstance == 0u;
        }
        check.Expect(ranges, "every command is its own draw's count 30+n, first index n, base vertex n");

        // LOD: 540 px per unit at unit depth (1080 rows, 90 degrees), 1 px threshold -- the speck goes, NeverCull stays
        b.LodPx = 1f; b.LodScale = 540f;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(cnt[1] == 2 && Same(slot.AsSpan(3, 2), [3, 4]), $"a sub-pixel draw is LOD-culled and 3, 4 survive (got {cnt[1]})");
        check.Expect(cnt[2] == 3, "...and nothing in the sorted batch, which runs no LOD test");
        b.LodPx = 0f; b.LodScale = 0f;
        if (!MirrorPhase(vk, check, src, sph, ref b)) return false;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(_s.Cmd[Mirror].IsNull,
            "an upload after the mirror fixture buys no mirror set: the ask is a session's own, so one that never "
            + "reflects holds no output set and its first mirror frame is the frame that asks");
        if (!Occlusion(vk, check, src, sph, ref b)) return false;
        if (!TightBoxOcclusionCheck(vk, check, vp)) return false;
        if (!LodDeviceCheck(vk, check, vp)) return false;
        if (!OitNoSortDeviceCheck(vk, check, vp)) return false;
        if (!HlodAndSmallPropDeviceCheck(vk, check, vp)) return false;
        log.Info(check.Ok ? "CullPassVk.DeviceCheck: passed" : "CullPassVk.DeviceCheck: FAILED -- see above");
        return check.Ok;
    }

    /// <summary>One fixture submit, then the colour set read back into the three arrays.</summary>
    private static bool Run(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b,
                            uint[] cnt, int[] slot, DrawCmdRec[] cmd, CullBox[]? boxes = null)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        bool ran = PublishSpheres(vk, cl, sph, boxes != null ? boxes.AsSpan() : default) && Upload(vk, cl, cnt.Length, src.Length, src);
        if (ran) { Phase(cl, Prepass, cnt.Length, ref b, false); Phase(cl, Colour, cnt.Length, ref b, false); }
        ran = ran && vk.Submit(cl);
        check.Expect(ran, "the fixture's submit runs");
        bool read = ran
            && vk.ReadBack(_s.Cnt[Colour], MemoryMarshal.AsBytes(cnt.AsSpan()))
            && vk.ReadBack(_s.Slot[Colour], MemoryMarshal.AsBytes(slot.AsSpan()))
            && vk.ReadBack(_s.Cmd[Colour], MemoryMarshal.AsBytes(cmd.AsSpan()));
        check.Expect(!ran || read, "the colour set reads back");
        return read;
    }

    /// <summary>The fixture's mirror plane: above the near spheres, below the two at 30 units, so those two are
    /// wholly past it.</summary>
    private const float MirrorClipZ = -10.5f;
    /// <summary>The fixture's mirror target divisor, the sub-pixel radius it culls at that scale and the full-size
    /// scale it survives at.</summary>
    private const int MirrorRes = 8;
    private const float MirrorLodRadius = 0.05f, MirrorLodScale = 540f;

    /// <summary>The mirror phase on this device. Oracle: hand-worked -- the clip drops the two draws whose spheres lie
    /// wholly past the plane, a mirrored view facing the other way keeps only the never-culled one, the colour set is
    /// untouched either way, and the mirror's own LOD scale drops a draw the full-size view keeps.</summary>
    private static bool MirrorPhase(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        bool asked = _s.MirrorAsked;
        try { return MirrorBornSmall(vk, check, src, sph, ref b) && MirrorRuns(vk, check, src, sph, ref b); }
        finally
        {
            // The live state is the session's: a fixture that left the ask latched would buy every session a
            // mirror set, and one sized for the fixture's ten draws, which the frame's own list overruns.
            _s.MirrorAsked = asked;
            vk.Destroy(_s.Cmd[Mirror]); vk.Destroy(_s.Slot[Mirror]); vk.Destroy(_s.Cnt[Mirror]);
            _s.Cmd[Mirror] = default; _s.Slot[Mirror] = default; _s.Cnt[Mirror] = default;
        }
    }

    /// <summary>The fixture's short list: its first four draws, in two batches.</summary>
    private const int ShortDraws = 4, ShortGroups = 2;

    /// <summary>A mirror first asked on a frame with fewer draws and batches than an earlier frame had, then a frame
    /// back at the full list. Oracle: hand-worked -- the mirror set holds all ten commands and three counts, and with no
    /// clip plane and the frame's own view it keeps what the colour set keeps, 2, 3, 3.</summary>
    private static bool MirrorBornSmall(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        _s.MirrorAsked = true;
        bool born = Upload(vk, cl, ShortGroups, ShortDraws, src) && vk.Submit(cl);
        check.Expect(born && !_s.Cmd[Mirror].IsNull, "a mirror that asks on a shorter list has its set from that upload on");
        if (!born) return false;
        const int Groups = 3;
        var col = new uint[Groups];
        var mir = new uint[Groups];
        CullBlock m = b;
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(mir[0] == 2 && mir[1] == 3 && mir[2] == 3,
            $"back on the full list the mirror set counts all three batches: 2, 3, 3 (got {mir[0]}, {mir[1]}, {mir[2]})");
        var cmd = new DrawCmdRec[src.Length];
        bool whole = vk.ReadBack(_s.Cmd[Mirror], MemoryMarshal.AsBytes(cmd.AsSpan()));
        check.Expect(whole, $"the mirror set holds a command for each of the {src.Length} draws an indirect draw reads");
        var slot = new uint[src.Length];
        bool slots = vk.ReadBack(_s.Slot[Mirror], MemoryMarshal.AsBytes(slot.AsSpan()));
        check.Expect(slots, $"the mirror set holds a slot for each of the {src.Length} draws a mirror draw reads");
        return whole && slots;
    }

    /// <inheritdoc cref="MirrorPhase"/>
    private static bool MirrorRuns(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        const int Groups = 3;
        var col = new uint[Groups];
        var mir = new uint[Groups];
        CullBlock m = b;
        m.ClipZ = MirrorClipZ;
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(!_s.Cmd[Mirror].IsNull, "a mirror that asked has its own set from the next upload on");
        check.Expect(mir[0] == 2 && mir[1] == 3 && mir[2] == 1,
            $"the mirror drops the two draws wholly past its plane: 2, 3, 1 survive (got {mir[0]}, {mir[1]}, {mir[2]})");
        check.Expect(col[0] == 2 && col[1] == 3 && col[2] == 3,
            $"...and the colour set the frame draws from is untouched: 2, 3, 3 (got {col[0]}, {col[1]}, {col[2]})");

        m = b;
        // the mirrored camera turned to face the other way: every sphere but the never-culled one is behind it
        m.Vp = Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0, 0, 10), Vector3.UnitY)
             * Matrix4x4.CreatePerspectiveFieldOfView(1.0f, 1.0f, 1f, 100f);
        CullPass.Planes(in m.Vp, m.Planes, Vector3.Zero);
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(mir[0] == 0 && mir[1] == 1 && mir[2] == 0,
            $"behind the mirrored camera only the never-culled draw survives (got {mir[0]}, {mir[1]}, {mir[2]})");
        check.Expect(col[0] == 2 && col[1] == 3 && col[2] == 3,
            $"...while the same spheres stay in the colour set: 2, 3, 3 (got {col[0]}, {col[1]}, {col[2]})");

        float keep = sph[0].Radius;
        sph[0].Radius = MirrorLodRadius;
        CullBlock full = b;
        full.LodPx = 1f;
        full.LodScale = MirrorLodScale;
        m = full;
        m.LodScale = MirrorLodScale / MirrorRes;
        bool ok = MirrorRun(vk, check, src, sph, ref full, ref m, col, mir);
        sph[0].Radius = keep;
        if (!ok) return false;
        check.Expect(col[0] == 2 && mir[0] == 1,
            $"a draw too small to see in a 1/{MirrorRes} mirror is culled there and kept full size (got {col[0]}, {mir[0]})");
        return true;
    }

    /// <summary>One fixture submit of the prepass and colour sets under <paramref name="b"/> and the mirror set under
    /// <paramref name="mirror"/>, in that order, then both counts read back -- the frame's own order, so a mirror phase
    /// that trod on the colour set's buffers shows up here.</summary>
    private static bool MirrorRun(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b,
                                  ref CullBlock mirror, uint[] col, uint[] mir)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        _s.MirrorAsked = true;
        bool ran = PublishSpheres(vk, cl, sph) && Upload(vk, cl, col.Length, src.Length, src);
        if (ran)
        {
            Phase(cl, Prepass, col.Length, ref b, false);
            Phase(cl, Colour, col.Length, ref b, false);
            Phase(cl, Mirror, col.Length, ref mirror, false);
        }
        ran = ran && vk.Submit(cl);
        check.Expect(ran, "the mirror fixture's submit runs");
        bool read = ran
            && vk.ReadBack(_s.Cnt[Colour], MemoryMarshal.AsBytes(col.AsSpan()))
            && vk.ReadBack(_s.Cnt[Mirror], MemoryMarshal.AsBytes(mir.AsSpan()));
        check.Expect(!ran || read, "the colour and mirror sets both read back");
        return read;
    }

    /// <summary>The fixture's source depth: 64x64, reduced to a 32x32 pyramid.</summary>
    private const int FixtureDepth = 64;

    /// <summary>The pyramid and the retest on this device. Oracle: hand-worked verdicts for the fixture's spheres
    /// (every one at least 9 units out, so its nearest depth is past 0.5) against a reversed depth of all 1 (a wall at
    /// the near plane hides all but the never-culled draw), and all 0 save one 1 texel (nothing hides).</summary>
    private static bool Occlusion(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        var s = _s;
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, FixtureDepth, FixtureDepth, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "cull hi-Z fixture depth"));
        check.Expect(!depth.IsNull && EnsurePyramid(vk, FixtureDepth / 2, FixtureDepth / 2), "the fixture's depth and pyramid exist");
        if (!check.Ok) { vk.Destroy(depth); return false; }
        var wall = new float[FixtureDepth * FixtureDepth];
        var open = new float[wall.Length];
        Array.Fill(wall, 1f);
        open[FixtureDepth * FixtureDepth / 2 + FixtureDepth / 2] = 1f;
        int groups = 3;
        var cnt = new uint[groups];
        var slot = new int[src.Length];
        bool ok = true;

        ok &= Fixture(vk, check, depth, wall, src, sph, ref b, Colour, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1 && slot[3] == 4 && cnt[2] == 0,
            $"behind a wall at the near plane only the never-culled draw 4 survives (got {cnt[0]}, {cnt[1]}, {cnt[2]})");
        ok &= Fixture(vk, check, depth, open, src, sph, ref b, Colour, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 3 && cnt[2] == 3,
            $"with one near texel in an open depth the max hides nothing: 2, 3, 3 survive (got {cnt[0]}, {cnt[1]}, {cnt[2]})");

        ok &= Fixture(vk, check, depth, wall, src, sph, ref b, Prepass, true, cnt, slot);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1 && cnt[2] == 3 && s.RetestPending,
            $"against a stale wall the prepass keeps draw 4 and the untested sorted batch, and asks for a retest (got {cnt[0]}, {cnt[1]}, {cnt[2]})");
        ok &= Fixture(vk, check, depth, open, src, sph, ref b, Retest, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 2 && cnt[2] == 0 && Same(slot.AsSpan(0, 2), [0, 2]) && Same(slot.AsSpan(3, 2), [3, 5]),
            $"the retest against the open pyramid draws exactly the stale rejects 0, 2, 3, 5 (got {cnt[0]}, {cnt[1]}, {cnt[2]})");

        s.Fresh = s.Stale = s.RetestPending = false;
        vk.Destroy(depth);
        return ok;
    }

    /// <summary>One occlusion fixture submit: <paramref name="texels"/> into the depth, reduced into the pyramid (as the
    /// prior frame's when <paramref name="stale"/>), phase <paramref name="p"/> run, its set read back.</summary>
    private static bool Fixture(VkBackend vk, Checker check, ImageId depth, float[] texels, CullSrcRec[] src, Sphere[] sph,
                                ref CullBlock b, int p, bool stale, uint[] cnt, int[] slot, CullBox[]? boxes = null)
    {
        var s = _s;
        CommandList cl = _s.Cmds!;
        cl.Reset();
        bool ran = vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(texels.AsSpan()))
                && PublishSpheres(vk, cl, sph, boxes != null ? boxes.AsSpan() : default)
                && Upload(vk, cl, cnt.Length, src.Length, src);
        if (ran)
        {
            Reduce(cl, depth);
            s.Fresh = !stale; s.Stale = stale; s.PyrVp = b.Vp;
            Phase(cl, p, cnt.Length, ref b, true);
        }
        ran = ran && vk.Submit(cl);
        check.Expect(ran, $"the occlusion fixture's phase {p} submit runs");
        bool read = ran && vk.ReadBack(s.Cnt[p], MemoryMarshal.AsBytes(cnt.AsSpan())) && vk.ReadBack(s.Slot[p], MemoryMarshal.AsBytes(slot.AsSpan()));
        check.Expect(!ran || read, $"phase {p}'s set reads back");
        return read;
    }

    /// <summary>Tight world-AABB + exact 2x2 Hi-Z + elongated horizon multi-tap on device: a wide flat ground tile
    /// tucked below a near horizon wall (with open sky 0.0 reversed-Z above row 32) is occluded by its tight AABB,
    /// whereas the identical draw using sphere fallback (2r cube) leaks into sky and survives.</summary>
    private static bool TightBoxOcclusionCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        var s = _s;
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, FixtureDepth, FixtureDepth, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "cull tight-box depth"));
        check.Expect(!depth.IsNull && EnsurePyramid(vk, FixtureDepth / 2, FixtureDepth / 2), "tight-box depth and pyramid exist");
        if (!check.Ok) { vk.Destroy(depth); return false; }
        // Bottom half (rows 0..31) = near wall at reversed-Z 0.95 (GL depth 0.05); top half (rows 32..63) = open sky 0.0 (GL depth 1.0).
        var horizon = new float[FixtureDepth * FixtureDepth];
        horizon.AsSpan(0, FixtureDepth * (FixtureDepth / 2)).Fill(0.95f);
        var src = new CullSrcRec[2];
        CullPass.Pack(ref src[0], 30, 0, 0, 0, 0, 0);
        CullPass.Pack(ref src[1], 30, 0, 0, 1, 1, 1);
        var sph = new Sphere[2];
        sph[0] = new Sphere { Center = new Vector3(0f, -2f, -10f), Radius = 4.13f };
        sph[1] = sph[0];
        var boxes = new CullBox[2];
        // Draw 0: tight wide flat ground tile strictly below the horizon wall (width 8m, height 0.4m).
        boxes[0] = new CullBox { Min = new Vector4(-4f, -2.2f, -11f, 0f), Max = new Vector4(4f, -1.8f, -9f, 0f) };
        // Draw 1: zero box -> falls back to sphere cube [-4.13..+4.13], whose top reaches y=+2.13 (open sky).
        boxes[1] = default;
        var b = new CullBlock { DrawN = 2, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 2, SortEnd = 2 };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[2];
        var slot = new int[2];
        bool ok = Fixture(vk, check, depth, horizon, src, sph, ref b, Colour, false, cnt, slot, boxes);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1,
            $"tight flat AABB below horizon wall is occluded while sphere-cube fallback leaks into sky (got tight={cnt[0]}, sphere={cnt[1]})");
        s.Fresh = s.Stale = s.RetestPending = false;
        vk.Destroy(depth);
        return ok;
    }

    /// <summary>GPU mesh LOD command substitution: near keeps LOD0, mid switches to LOD1, far switches to LOD2, and
    /// an absent LOD2 falls back cleanly to LOD1.</summary>
    private static bool LodDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        const int n = 4;
        var src = new CullSrcRec[n];
        var sph = new Sphere[n];
        CullPass.Pack(ref src[0], 100, 20, 0, 0, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[1], 100, 20, 1, 1, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[2], 100, 20, 2, 2, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[3], 100, 20, 3, 3, 0, 0, 50, 400, 0, 0);
        sph[0] = new Sphere { Center = new Vector3(0f, 0f, -5f), Radius = 1f };   // px = 216 -> LOD0
        sph[1] = new Sphere { Center = new Vector3(0f, 0f, -15f), Radius = 1f };  // px = 72  -> LOD1
        sph[2] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // px = 27  -> LOD2
        sph[3] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // px = 27, no LOD2 -> LOD1
        var b = new CullBlock
        {
            DrawN = n, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1,
            LodScale = 540f, LodPx1 = 100f, LodPx2 = 40f,
        };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[1];
        var slot = new int[n];
        var cmd = new DrawCmdRec[n];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        bool ok = cnt[0] == n;
        for (int o = 0; o < n && ok; o++)
        {
            int d = slot[o];
            (uint wantCnt, uint wantFirst) = d switch
            {
                0 => (100u, 10u),
                1 => (50u, 200u),
                2 => (20u, 300u),
                3 => (50u, 200u),
                _ => (0u, 0u),
            };
            ResolveDrawLod(in b, in src[d], in sph[d], ran: true, out int rCnt, out int rFirst, out int rBase);
            ok &= cmd[o].Count == wantCnt && cmd[o].FirstIndex == wantFirst && cmd[o].InstanceCount == 1u
               && rCnt == (int)cmd[o].Count && rFirst == (int)cmd[o].FirstIndex && rBase == (int)cmd[o].BaseVertex;
        }
        check.Expect(ok, "GPU mesh LOD selects LOD0 near, LOD1 mid, LOD2 far, falls back to LOD1 when LOD2 is absent, and matches ResolveDrawLod");
        return ok;
    }

    /// <summary>Order-independent batches ([NoSortFrom, NoSortTo) OIT and >= SortEnd water/additive) compact directly
    /// without running cx_cullsort_c.glsl, while decals and OIT sit-outs outside that span still rank-sort.</summary>
    private static bool OitNoSortDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        // Pure order-independent case: 3 batches (0=opaque, 1=OIT, 2=additive), HasSortedBatches == false.
        const int drawN = 6, groups = 3;
        var src = new CullSrcRec[drawN];
        var sph = new Sphere[drawN];
        for (int g = 0; g < groups; g++)
        {
            int d0 = g * 2, d1 = d0 + 1;
            CullPass.Pack(ref src[d0], 30 + d0, 0, d0, d0, g, d0);
            CullPass.Pack(ref src[d1], 30 + d1, 0, d1, d1, g, d0);
            sph[d0] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
            sph[d1] = new Sphere { Center = new Vector3(500f, 0f, -10f), Radius = 1f }; // off-frustum
        }
        var b = new CullBlock
        {
            DrawN = drawN, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane,
            CompactBelow = 1, NoSortFrom = 1, NoSortTo = 2, SortEnd = 2,
        };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        check.Expect(!HasSortedBatches(in b, groups) && !IsSortedBatch(in b, 1) && !IsSortedBatch(in b, 2),
            "order-independent OIT and additive batches report HasSortedBatches == false");
        var cnt = new uint[groups];
        var slot = new int[drawN];
        var cmd = new DrawCmdRec[drawN];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(cnt[0] == 1 && cnt[1] == 1 && cnt[2] == 1
                  && slot[0] == 0 && slot[2] == 2 && slot[4] == 4
                  && cmd[2].Count == 32u && cmd[2].InstanceCount == 1u
                  && cmd[4].Count == 34u && cmd[4].InstanceCount == 1u,
            $"OIT and additive batches compact directly when rank sort is skipped (got cnt={cnt[0]},{cnt[1]},{cnt[2]})");
        return check.Ok;
    }

    /// <summary>HLOD member (mode 1) vs proxy (mode 2) clean handoff at uHlodDist with zero overlap/gap, plus
    /// small-prop clutter screen-size culling (uSmallPx).</summary>
    private static bool HlodAndSmallPropDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        const int n = 4;
        var src = new CullSrcRec[n];
        var sph = new Sphere[n];
        var boxes = new CullBox[n];
        for (int k = 0; k < n; k++)
        {
            CullPass.Pack(ref src[k], 30 + k, 0, k, k, 0, 0);
            sph[k] = new Sphere { Center = new Vector3(0f, 0f, -20f), Radius = 1f };
        }
        // Chunk (0,0) centre=(20,20) cd=28.3m < 60m -> member 0 kept, proxy 1 culled.
        // Chunk (2,0) centre=(100,20) cd=102m >= 60m -> member 2 culled, proxy 3 kept.
        boxes[0].Min.W = CullPass.EncodeHlod(0, 0, CullPass.HlodMember);
        boxes[1].Min.W = CullPass.EncodeHlod(0, 0, CullPass.HlodProxy);
        boxes[2].Min.W = CullPass.EncodeHlod(2, 0, CullPass.HlodMember);
        boxes[3].Min.W = CullPass.EncodeHlod(2, 0, CullPass.HlodProxy);
        var b = new CullBlock { DrawN = n, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1, HlodDist = 60f };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[1];
        var slot = new int[n];
        var cmd = new DrawCmdRec[n];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd, boxes)) return false;
        check.Expect(cnt[0] == 2 && Same(slot.AsSpan(0, 2), [0, 3]),
            $"HLOD at uHlodDist=60m keeps near member 0 and far proxy 3 with zero overlap/gap (got cnt={cnt[0]})");

        b.HlodDist = 0f;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd, boxes)) return false;
        check.Expect(cnt[0] == 2 && Same(slot.AsSpan(0, 2), [0, 2]),
            $"HLOD off (uHlodDist=0) keeps both members 0, 2 and hides both proxies (got cnt={cnt[0]})");

        // Small-prop clutter culling: r=0.2 at z=-50, LodScale=540 -> screen radius = 2.16 px.
        // With LodPx=0.5, SmallPx=3.5: draw 0 (clutter Max.W=1) is culled; draw 1 (non-clutter Max.W=0) survives.
        var spSrc = new CullSrcRec[2];
        var spSph = new Sphere[2];
        var spBox = new CullBox[2];
        for (int k = 0; k < 2; k++)
        {
            CullPass.Pack(ref spSrc[k], 30, 0, k, k, 0, 0);
            spSph[k] = new Sphere { Center = new Vector3(0f, 0f, -50f), Radius = 0.2f };
        }
        spBox[0].Max.W = 1f;
        spBox[1].Max.W = 0f;
        var sb = new CullBlock
        {
            DrawN = 2, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1,
            LodPx = 0.5f, LodScale = 540f, SmallPx = 3.5f,
        };
        CullPass.Planes(in vp, sb.Planes, Vector3.Zero);
        var spCnt = new uint[1];
        var spSlot = new int[2];
        var spCmd = new DrawCmdRec[2];
        if (!Run(vk, check, spSrc, spSph, ref sb, spCnt, spSlot, spCmd, spBox)) return false;
        check.Expect(spCnt[0] == 1 && spSlot[0] == 1,
            $"small-prop clutter under uSmallPx is culled while equal-radius non-clutter survives (got cnt={spCnt[0]}, slot={spSlot[0]})");
        return check.Ok;
    }

    /// <summary>The same values in any order: a compacting batch's survivors land in atomic order.</summary>
    private static bool Same(Span<int> got, ReadOnlySpan<int> want)
    {
        Span<int> g = stackalloc int[got.Length];
        got.CopyTo(g);
        g.Sort();
        return g.SequenceEqual(want);
    }
}
