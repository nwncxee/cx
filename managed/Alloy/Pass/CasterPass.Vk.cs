using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The caster bake on Vulkan: the four depth arrays as images the lit stage samples, the layered depth stages, and
/// one layered pass per target recorded into the shadow bracket's command list -- which the Vulkan colour frame
/// appends ahead of its own, so the maps are written and sampled inside one submit. The view selection, the bake
/// cadence and the queue above it are the pass's own and shared with GL.
/// </summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Which depth array a queued view bakes into. The queue keys on a GL name, which Vulkan has none of;
    /// this is the key both flushes read, resolved from that name at the one place a view is queued.</summary>
    internal enum CasterMap : byte { SunStatic, SunDyn, Cubes, CubeDyn, Sky, Bake }

    // The main arrays can be static or combined. Their labels must not imply a static-only bake.
    private static ReadOnlySpan<byte> ShadowTargetLabel(CasterMap map) => map switch
    {
        CasterMap.SunStatic => "shadow sun main"u8,
        CasterMap.SunDyn => "shadow sun dynamic"u8,
        CasterMap.Cubes => "shadow cubes main"u8,
        CasterMap.CubeDyn => "shadow cubes dynamic"u8,
        CasterMap.Sky => "shadow sky"u8,
        CasterMap.Bake => "shadow lightmap"u8,
        _ => "shadow unknown"u8
    };

    /// <summary>One translated depth program: its modules, its handle in Rust (which makes its pipelines; handed over
    /// at the first flush or prewarm on the device), and the offsets of the three loose members a masked stage reads
    /// out of its own block.</summary>
    internal sealed class VkCastProg
    {
        /// <summary>The program in Rust's table of them, which holds the modules.</summary>
        public ulong Handle;
        public ShaderId Vs, Fs;
        public string Label = "";
        /// <summary>The loose block's size, and the byte offset of each member in it; -1 for one it does not declare.</summary>
        public int Bytes;
        public int AtDither = -1, AtEnv = -1;
        public ulong Rust;
        public nint RustDev;
    }

    private sealed class ContentPipeSet
    {
        public int Epoch;
        public readonly Dictionary<int, PipelineId> Pipes = new();
    }

    private readonly record struct CasterLink(int Epoch, ShaderId Vs, ShaderId Fs, string Label);
    /// <summary>A content twin staged for this flush; <c>Bind</c> is its bind in the flush's list, -1 when Rust holds no
    /// program for it (its batches take the solid stage).</summary>
    private readonly record struct PreparedContent(ShaderId Vs, ShaderId Fs, int Epoch, string Label, int LooseAt, int EngAt, int Bind);

    /// <summary>Maximum concurrent asynchronous custom content caster pipeline links tracked at once.</summary>
    private const int MaxPendingCasterLinks = 32;
    /// <summary>Where the clamped pipelines' bits of <see cref="CasterVkState.DepthWaits"/> begin.</summary>
    private const int ClampedWaits = 2 * MeshArena.Formats;

    /// <summary>Everything the Vulkan device owns for the bake, replaced whole when the device is.</summary>
    private sealed class CasterVkState
    {
        public VkBackend? Dev;
        /// <summary>A program or target was refused: the bake stands down for the session, loudly.</summary>
        public bool Failed, Live, OverflowSaid;
        /// <summary>The bracket's uploads, appended by the colour frame ahead of its own passes.</summary>
        public CommandList? Cmds;
        /// <summary>Views the bracket queued for the colour frame to flush; 0 = nothing to bake.</summary>
        public int Queued;
        public ImageId Cascades, SunDyn, Cubes, CubeDyn, Sky, Bake;
        /// <summary>A resize source remains addressable while the bracket still names it.</summary>
        public ImageId PriorCubes, PriorCubeDyn;
        /// <summary>True between recording cube-resize copies into <see cref="Cmds"/> and <see cref="VkFlush"/> consuming the bracket.</summary>
        public bool CubeCopyPending;
        public bool NewWorld;
        /// <summary>Consecutive frames with no active sun dynamic cascade; past <see cref="SunDynIdleFrames"/> releases <see cref="SunDyn"/>.</summary>
        public int SunDynIdle;
        /// <summary>The CPU's copies of the cover layer: the one footfalls read and the one a copy lands in; the
        /// map's side and the kept square's; the view each holds; and the generation an area edge moves on so a copy in flight never takes over.</summary>
        public BufferId CoverHeld, CoverNext;
        public int CoverReadSize, CoverReadWindow, CoverReadGen;
        public Matrix4x4 CoverReadVp, CoverPendingVp;
        public bool CoverWriting;
        /// <summary>The cover layer was freshly baked this frame and awaits its static water roof stamp.</summary>
        public bool CoverWaterPending;
        /// <summary>The lightmap bake's scratch cubes: the count and face size it last asked for, and what the array was made at.</summary>
        public int BakeWant, BakeSizeWant, BakeSize, BakeCubes;
        /// <summary>The size and layer count each array was made at: a knob change remakes it.</summary>
        public int SunSize, SunLayers, DynSize, DynLayers, CubeSize, CubePages, CubeDynSize, CubeDynPages, SkySize, SkyLayers;
        public VkCastProg? Plain, Mask;
        public readonly Dictionary<int, ContentPipeSet> ContentPipes = new();
        public readonly Dictionary<(int Feat, int Dither), PreparedContent> PreparedContent = new();
        public readonly Dictionary<(int Feat, int Fmt, bool Clamp), CasterLink> Links = new();
        public readonly HashSet<int> PendingContent = new();
        /// <summary>Depth pipelines batches sat out for that are to be asked for again: <c>RustAlloyCasterOut.Waits</c>, the
        /// clamped ones <see cref="ClampedWaits"/> bits up.</summary>
        public int DepthWaits;
        /// <summary>The cut kinds' loose blocks, one after another at the device's alignment.</summary>
        public BufferId Cuts;
        public long CutCap;
        public int CutStride;
        public readonly VertexLayoutId[] Layouts = new VertexLayoutId[MeshArena.Formats];
        /// <summary>Views this frame's flush rendered, and chunks it took.</summary>
        public int Baked, Chunks;
        /// <summary>What one flush hands the Rust loop (<c>cx_alloy::caster</c>): the frame's resources, the content
        /// twins' binds and their own images, and one chunk's batches -- grown past their high water only.</summary>
        public RustAlloyFrameBinds FrameBinds;
        public RustAlloyCasterBatch[] Batches = new RustAlloyCasterBatch[64];
        public RustAlloyCasterBind[] Binds = new RustAlloyCasterBind[8];
        public ImageBinding[] Sampled = new ImageBinding[16], Images = new ImageBinding[8];
        public int NBinds, NSampled, NImages;
        /// <summary>A bit per <see cref="CasterMap"/> already announced: each target says its first flush once.</summary>
        public int Said;
        /// <summary>A bit per sun cascade this frame re-baked that takes the grass as a caster: the combined static
        /// layer, and the moving-caster mirror where the split keeps one.</summary>
        public int GrassStatic, GrassDyn;
        /// <summary>No heap took an array: the frame from which it is asked for again (0 while nothing waits), and
        /// whether that stand-down has been said.</summary>
        public long DownUntil;
        public bool DownSaid;
        /// <summary>The arrays' move-back count the last bake saw: a move starts their contents over, so it rebakes.</summary>
        public int Moves;
    }

    private static CasterVkState _vk = new();

    /// <summary>Cut kinds a masked stage may be bound at, as <see cref="CasterCut"/> counts them.</summary>
    private const int CutKinds = 4;
    /// <summary>Inactive frames before <c>vk sun movers</c> (64 MiB) is released until sun cascades bake again.</summary>
    private const int SunDynIdleFrames = 600;
    /// <summary>Tier step for lazy <c>vk mover cubes</c> growth (8 pages = 12 MiB at 256px).</summary>
    private const int CubeDynTier = 8;

    /// <summary>Is the Vulkan bake armed? Nothing stands it down but a refusal, so the layered path is the only one; one
    /// for want of heap room ends at the next move back.</summary>
    private static bool VkArmed => !_vk.Failed && _vk.Plain != null && (_vk.DownUntil == 0 || _vk.Dev!.Frame >= _vk.DownUntil);

    /// <summary>The bracket's uploads for the colour frame to append, or null when it recorded none.</summary>
    internal static CommandList? VkBracket => _vk.Cmds is { Length: > 0 } c ? c : null;

    /// <summary>The queued views into <paramref name="cl"/>, called by the colour frame once its uploads are
    /// recorded: the bake binds the record, bone and handle buffers that <c>VkUploads</c> just published, and a
    /// buffer it grew would leave a bind recorded in the bracket naming a dead id. False (the device refused,
    /// logged) stands the published maps down -- the frame's own publish is already out, so the blanket re-bakes.</summary>
    internal static bool VkFlush(CommandList cl, bool trace)
    {
        int n = _vk.Queued;
        _vk.Queued = 0;
        _vk.CubeCopyPending = false;
        if (_vk.Plain == null && !_vk.Failed && _vk.Dev is VkBackend cVk && _log is ExtenderLog cLog)
        {
            if (!VkMakePrograms(cVk, cLog))
            {
                VkCastFree(cVk, ref _vk.Plain);
                VkCastFree(cVk, ref _vk.Mask);
                _vk.Failed = true;
            }
        }
        if (!VkArmed)
        {
            _vk.GrassStatic = _vk.GrassDyn = 0;
            VkHandOver(cl);
            CasterBakes.Recorded(-1);
            if (n > 0)
            {
                MapsLost(); SkyRelease();
            }
            return true;
        }
        // the hand-over runs whatever the queue held: a frame that only CLEARED a layer (the static faces of a
        // roaming light) still left that array in its write layout
        bool ok = n == 0 || VkFlushLayered(cl, n, trace);
        // the grass and water roofs into the layers the flush just re-baked, while they are still depth targets
        if (ok && _vk.Dev is VkBackend vk)
        {
            int builds = LoadProgress.BuildsSoFar;
            AlloyRenderer.VkGrassShadows(vk, cl, _vk.Cascades, _vk.GrassStatic, _vk.SunDyn, _vk.GrassDyn, _mapSize);
            if (_vk.CoverWaterPending)
            {
                _vk.CoverWaterPending = false;
                if (Weather.WaterRoof.V && CoverVp.M44 != 0f)
                    AlloyRenderer.VkWaterCover(vk, cl, _vk.Cascades, CoverLayer, _mapSize, CoverVp);
            }
            if (LoadProgress.BuildsSoFar != builds) _invalidate = true;   // a layer kept without its stamp bakes anew
            if (_coverNew) CoverReadQueue(vk, cl);
        }
        _vk.GrassStatic = _vk.GrassDyn = 0;
        VkHandOver(cl);
        if (ok)
        {
            CasterBakes.Recorded(_frameSeq);
            return true;
        }
        CasterBakes.Recorded(-1);
        _layerFlushFails++;
        MapsLost(); SkyRelease();
        return false;
    }

    /// <summary>The sun cascade array the lit stage samples: cascades plus the cover layer, hardware-PCF filtered.
    /// Null until the first bake makes it. The deferred passes bind this where GL binds <c>CascadeTex</c>.</summary>
    internal static ImageId VkCascadeMap => _vk.Cascades;

    /// <summary>A golden's ask for the sun array on its own device <paramref name="vk"/>, through the bake's own
    /// remake; a new device starts the bake's state over.</summary>
    internal static ImageId VkSunArrayForCheck(VkBackend vk, int size, int layers)
    {
        if (_vk.Dev != vk) { _vk = new CasterVkState { Dev = vk }; CoverForgotten(); }
        CasterVkState s = _vk;
        return VkArray(ref s.Cascades, ref s.SunSize, ref s.SunLayers, ImageKind.Tex2DArray, size, layers, "vk sun cascades", copySrc: true);
    }

    /// <summary>The marker of the line that says the bake stood down for now and is tried again at the next move back.</summary>
    internal const string StandDownNowTag = "[vram] caster stand-down retry";

    /// <summary>The marker of the line that says the bake stood down for the session.</summary>
    internal const string StandDownSessionTag = "[vram] caster stand-down session";

    /// <summary>The bake stood down over a refused program or target.</summary>
    internal static bool BakeStoodDown => _vk.Failed || _vk.DownUntil != 0;

    /// <summary>A golden is done with its device: the bake's arrays go back to it and the bake holds nothing of it.</summary>
    internal static void VkResetForCheck()
    {
        if (_vk.Dev is VkBackend vk)
        {
            VkFreeContentPipes(vk, _vk);
            foreach (ImageId i in (ReadOnlySpan<ImageId>)[_vk.Cascades, _vk.SunDyn, _vk.Cubes, _vk.PriorCubes, _vk.CubeDyn, _vk.PriorCubeDyn, _vk.Sky, _vk.Bake]) vk.Destroy(i);
        }
        _vk = new CasterVkState();
        CoverForgotten();
    }

    /// <summary>Times the bake's arrays moved back to device memory, summed.</summary>
    private static int VkMoves(VkBackend vk, CasterVkState s)
        => vk.MovesOf(s.Cascades) + vk.MovesOf(s.SunDyn) + vk.MovesOf(s.Cubes) + vk.MovesOf(s.CubeDyn) + vk.MovesOf(s.Sky);

    /// <summary>Point the bake's log at <paramref name="log"/> for a golden; the log it had.</summary>
    internal static ExtenderLog? VkLogForCheck(ExtenderLog? log)
    {
        ExtenderLog? was = _log;
        _log = log;
        return was;
    }

    /// <summary>The sun's moving-caster mirror, where <c>/shadow split</c> keeps one.</summary>
    internal static ImageId VkSunDynMap => _vk.SunDyn;

    /// <summary>The point lights' static shadow cubes, a cube array covering every published slot.</summary>
    internal static ImageId VkCubeMap => _vk.Cubes;

    /// <summary>...and the moving-caster cube pool, where one is configured.</summary>
    internal static ImageId VkCubeDynMap => _vk.CubeDyn;

    /// <summary>A destroyed world cannot fade any of its lights into the next one.
    /// Leave resource retirement to the next recording, after the last bracket is consumed.</summary>
    internal static void ForgetLocalShadows() => _vk.NewWorld = true;

    /// <summary>The frame's bake: open the bracket's recording. Called at the head of the shadow bracket, so a frame
    /// that bakes nothing appends nothing. False (logged) when the device refused the bake.</summary>
    private static bool VkBegin(ExtenderLog log)
    {
        if (AlloyDevice.Vulkan(log) is not VkBackend vk) return false;
        if (_vk.Dev != vk) { _vk = new CasterVkState { Dev = vk }; CoverForgotten(); }
        var s = _vk;
        if (s.Failed) return false;
        if (s.Plain == null && !VkMakePrograms(vk, log)) { s.Failed = true; return false; }
        s.Cmds ??= new CommandList("vulkan caster bake", 1 << 20, log);
        s.Cmds.Reset();
        if (s.CubeCopyPending)
        {
            // Previous resize bracket was never consumed by the colour pass; re-bake static cube slots.
            s.CubeCopyPending = false;
            for (int j = 0; j < MaxCubes; j++) CasterBakes.CubeOf[j].Baked = false;
            _invalidate = true;
        }
        if (!s.PriorCubes.IsNull)
        {
            // The previous bracket has been consumed. The backend retires its image after flight.
            vk.Destroy(s.PriorCubes);
            s.PriorCubes = default;
        }
        if (!s.PriorCubeDyn.IsNull)
        {
            vk.Destroy(s.PriorCubeDyn);
            s.PriorCubeDyn = default;
        }
        if (s.NewWorld)
        {
            s.NewWorld = false;
            CasterBakes.Happened(CasterBakes.Edge.World);
            _invalidate = true;
            if (!s.SunDyn.IsNull)
            {
                vk.Destroy(s.SunDyn);
                s.SunDyn = default;
                s.DynSize = s.DynLayers = 0;
                s.SunDynIdle = 0;
                SunMoversGone();
            }
            if (!s.CubeDyn.IsNull)
            {
                vk.Destroy(s.CubeDyn);
                s.CubeDyn = default;
                s.CubeDynSize = s.CubeDynPages = 0;
            }
            // Keep at most the initial tier. VkReserveCubes will size larger arrays from
            // this world's occupied span, without copying faces from the previous world.
            if (s.CubePages > LocalCubePages(1, 0, _cubeLights, _cubeSize) && !s.Cubes.IsNull)
            {
                log.Info($"CasterPass: [cube-edge] retiring {s.CubePages} local shadow pages");
                vk.Destroy(s.Cubes);
                s.Cubes = default;
                s.CubeSize = s.CubePages = 0;
            }
        }
        if (!s.SunDyn.IsNull)
        {
            bool sunDynActive = FrameInputs.HasSun && !FrameInputs.Interior && CascadeCount > 0;
            if (sunDynActive)
            {
                sunDynActive = false;
                for (int i = 0; i < _cascades; i++) if (SunDynMask[i] > 0f) { sunDynActive = true; break; }
            }
            if (sunDynActive) s.SunDynIdle = 0;
            else if (++s.SunDynIdle >= SunDynIdleFrames)
            {
                vk.Destroy(s.SunDyn);
                s.SunDyn = default;
                s.DynSize = s.DynLayers = 0;
                s.SunDynIdle = 0;
                SunMoversGone();
            }
        }
        else s.SunDynIdle = 0;
        s.Baked = s.Chunks = 0;
        s.GrassStatic = s.GrassDyn = 0;
        if (!CasterGatherVk.Ensure(vk, log)) { s.Failed = true; return false; }
        int moves = VkMoves(vk, s);
        if (moves != s.Moves) { s.Moves = moves; _invalidate = true; }
        bool building = s.Links.Count != 0 && VkPollCasterLinks(s);
        building |= s.DepthWaits != 0 && VkPollDepthPipes(vk, s);
        if (s.PendingContent.Count != 0) VkPollPendingContent(vk, s);
        if (AlloyRenderer.VkCastStampMade(vk)) _invalidate = true;
        // the maps are kept without the casters these draw, or with plain ones
        if (building || s.PendingContent.Count != 0) LoadProgress.BuildWaits("the shadow maps");
        // the bounds FIRST: sizing them here keeps every dispatch below naming a live id
        AlloyRenderer.VkRecordCasterBounds(vk, s.Cmds);
        long n = CasterGatherVk.BoundsStanding ? 0L : CasterGatherVk.NoteNoBounds();
        if (n > 0)
            log.Always($"CasterGatherVk: no colour build has published cull bounds yet -- this frame's bake sits out "
                     + $"and the next one with a published generation has them ({n} such frames this session)");
        return true;
    }

    /// <summary>Clear one layer of a Vulkan depth array without a bake: the static faces of a roaming light. An
    /// uncleared layer is not "empty", it is last frame's depth.</summary>
    private static bool VkClearLayer(CasterMap map, int layer)
    {
        var s = _vk;
        if (!VkArmed || s.Cmds == null) return false;
        ImageId img = VkMapOf(map);
        return !img.IsNull && VkClearLayers(s.Cmds, img, new Span<int>(ref layer));
    }

    /// <summary>Layers <paramref name="layers"/> of <paramref name="img"/> cleared to the far plane, recorded by Rust
    /// (<c>cx_alloy::caster::layers</c>): sorted in place, one transfer clear per contiguous run. True with no layer;
    /// false when Rust refused the recording.</summary>
    private static bool VkClearLayers(CommandList cl, ImageId img, Span<int> layers)
    {
        RustAlloyCasterLayersOut o = default;
        byte rec;
        fixed (int* p = layers) rec = RustHost.cxrs_alloy_caster_clears(img.Value, p, layers.Length, GlDepth.Clear, &o);
        if (rec == RustHost.PassIdle) return true;
        if (rec != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        return true;
    }

    /// <summary>Stage the frame's caster source for the Vulkan gather, delta-uploading only modified records and
    /// newly appended tail records when the standing staging stayed intact.</summary>
    private static bool VkGatherBegin(int drawN, CasterSrcRec* src, bool full, ReadOnlySpan<int> dirtyRecs, int appendFrom)
        => _vk.Cmds != null && _vk.Dev is VkBackend vk && CasterGatherVk.Begin(vk, _vk.Cmds, drawN, _gGroups, src, full, dirtyRecs, appendFrom);

    /// <summary>The frame's dynamic source.</summary>
    private static bool VkDynamicSource(int m, CasterSrcRec* dst)
        => _vk.Cmds != null && _vk.Dev is VkBackend vk && CasterGatherVk.DynamicSource(vk, _vk.Cmds, m, dst);

    /// <summary>No dynamic source this frame.</summary>
    private static void StandDynamicSource()
    {
        CasterGatherVk.StandDynamic();
    }

    /// <summary>The frame queued more views than the queue holds. GL falls back to the per-view path; Vulkan has
    /// none, so the view is refused and the frame publishes nothing -- said once.</summary>
    private static bool VkQueueFull()
    {
        if (!_vk.OverflowSaid)
        {
            _vk.OverflowSaid = true;
            _log?.Always($"CasterPass: more than {MaxBakeViews} views queued in one Vulkan frame -- the rest are "
                       + "refused and nothing is published for the frame; the blanket re-bakes it");
        }
        return false;
    }

    /// <summary>Rebuild or drop compiled Vulkan caster shader modules and pipelines on <paramref name="vk"/> while preserving depth arrays and vertex layouts.</summary>
    internal static void VkDropPrograms(VkBackend vk, ExtenderLog? log = null)
    {
        CasterVkState s = _vk;
        if (s.Dev != vk) return;
        s.Failed = false;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassCaster);
        VkFreeContentPipes(vk, s);
        s.PendingContent.Clear();
        // Caster stages are embedded-only (never splice content overrides), so intact pipelines stay live.
        if (s.Plain != null && s.Mask != null && !s.Cuts.IsNull) return;
        if (log != null && !s.Layouts[0].IsNull)
        {
            VkCastProg? nextPlain = VkCastGet(vk, ProgEffect.CasterDepth);
            VkCastProg? nextMask = VkCastGet(vk, ProgEffect.CasterMasked);
            if (nextPlain != null && nextMask != null)
            {
                VkCastFree(vk, ref s.Plain);
                VkCastFree(vk, ref s.Mask);
                s.Plain = nextPlain;
                s.Mask = nextMask;
                if (VkEnsureCuts(vk, s)) return;
            }
            else
            {
                VkCastFree(vk, ref nextPlain);
                VkCastFree(vk, ref nextMask);
                if (s.Plain != null && s.Mask != null && !s.Cuts.IsNull) return;
            }
        }
        VkCastFree(vk, ref s.Plain);
        VkCastFree(vk, ref s.Mask);
    }

    private static bool VkEnsureCuts(VkBackend vk, CasterVkState s)
    {
        int stride = RustHost.cxrs_alloy_caster_cut_stride(s.Plain?.Bytes ?? 0, s.Mask?.Bytes ?? 0, vk.UniformAlign);
        if (stride <= 0) return false;
        s.CutStride = stride;
        long need = (long)stride * CutKinds;
        if (s.Cuts.IsNull || need > s.CutCap)
        {
            vk.Destroy(s.Cuts);
            s.Cuts = vk.CreateBuffer(new BufferDesc(need, BufferUse.Uniform, MemoryKind.Upload, "caster cut blocks"));
            s.CutCap = s.Cuts.IsNull ? 0 : need;
        }
        return !s.Cuts.IsNull;
    }

    internal static void VkCastFree(VkBackend vk, ref VkCastProg? p)
    {
        if (p == null) return;
        // its pipelines are Rust's, and go with it ahead of the modules they were made of
        if (p.Rust != 0 && p.RustDev == vk.Handle) RustHost.cxrs_alloy_colour_prog_remove(vk.Handle, p.Rust);
        p.Rust = 0;
        p.RustDev = 0;
        RustHost.ProgFree(vk.Handle, p.Handle);
        p = null;
    }

    private static void VkFreeContentPipes(VkBackend vk, CasterVkState s)
    {
        foreach (ContentPipeSet set in s.ContentPipes.Values)
            foreach (PipelineId pipe in set.Pipes.Values) vk.Destroy(pipe);
        s.Links.Clear();
        s.ContentPipes.Clear();
    }

    /// <summary>The three plain depth programs, the vertex layouts and the cut blocks, once per device.</summary>
    private static bool VkMakePrograms(VkBackend vk, ExtenderLog log)
    {
        var s = _vk;
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            if (s.Layouts[f].IsNull)
                s.Layouts[f] = vk.CreateVertexLayout(MeshArena.VkLayout((MeshArena.Fmt)f));
            if (s.Layouts[f].IsNull) { log.Always($"CasterPass: the Vulkan device REFUSED arena layout {(MeshArena.Fmt)f}"); return false; }
        }
        s.Plain = VkCastGet(vk, ProgEffect.CasterDepth);
        s.Mask = VkCastGet(vk, ProgEffect.CasterMasked);
        if (s.Plain == null || s.Mask == null || !VkEnsureCuts(vk, s))
        {
            VkCastFree(vk, ref s.Plain);
            VkCastFree(vk, ref s.Mask);
            log.Always("CasterPass: a Vulkan caster depth program or its cut block was REFUSED (logged above) -- no Alloy "
                     + "shadow is baked this session");
            return false;
        }
        log.Info("CasterPass: the Vulkan caster depth programs are built -- the solid stage and the bindless "
               + "mask, each layered off the view table");
        return true;
    }

    /// <summary>Depth program <paramref name="id"/> of Rust's table; null when refused, said there.</summary>
    private static VkCastProg? VkCastGet(VkBackend vk, ProgEffect id) => VkCastOf(vk, SlotPrograms.Get(vk, (uint)id));

    /// <summary>What a depth program needs here: its modules, and where its loose block's members sit.</summary>
    internal static VkCastProg? VkCastOf(VkBackend vk, ProgGot got)
    {
        if (AlloyRenderer.VkProgViewOf(vk, got) is not { } v) return null;
        ulong loose = RustHost.cxrs_alloy_loose_of(vk.Handle, got.Handle);
        LooseMember[] members = RustHost.LooseMembers(vk.Handle, loose);
        RustHost.cxrs_alloy_loose_remove(vk.Handle, loose);
        return new VkCastProg
        {
            Handle = got.Handle, Label = v.Label, Vs = new ShaderId(v.Shaders[0]), Fs = new ShaderId(v.Shaders[1]),
            Bytes = v.BlockBytes, AtDither = At("uDither"), AtEnv = At("uEnvAlpha"),
        };

        int At(string name) => Array.FindIndex(members, m => m.Name == name) is >= 0 and int i ? members[i].Offset : -1;
    }

    /// <summary>The cut kinds' loose blocks for this frame -- the dither each kind asks for and whether its alpha is
    /// left out of it -- into the device's copy, once per flush, recorded by Rust (<c>cx_alloy::caster::layers</c>). False when
    /// Rust refused them (a block past the masked program's layout), and the flush bakes nothing.</summary>
    private static bool VkCutBlocks(CommandList cl)
    {
        var s = _vk;
        var c = new RustAlloyCasterCuts { Cuts = s.Cuts, Stride = s.CutStride, AtDither = s.Mask!.AtDither, AtEnv = s.Mask.AtEnv };
        for (int k = 0; k < CutKinds; k++) c.Dither[k] = DitherFor((CasterCut)k);
        RustAlloyCasterLayersOut o = default;
        if (RustHost.cxrs_alloy_caster_cuts(&c, &o) != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        return true;
    }

    /// <summary>The queued views on Vulkan, one layered pass per distinct target. False = nothing usable was
    /// recorded, so the caller publishes nothing this frame.</summary>
    private static bool VkFlushLayered(CommandList cl, int n, bool trace)
    {
        var s = _vk;
        if (!VkArmed || _vk.Dev is not VkBackend vk) return false;
        if (!VkCutBlocks(cl))
        {
            s.Failed = true;
            _log?.Always("CasterPass: Rust REFUSED the Vulkan caster cut blocks -- no Alloy shadow is baked this session");
            return false;
        }
        VkPrepareContentCasters(vk, cl);
        AlloyRenderer.VkRustCasterBinds(out s.FrameBinds);
        if (VkRustCast(vk, s.Plain!) == 0 || VkRustCast(vk, s.Mask!) == 0)
        {
            s.Failed = true;
            _log?.Always("CasterPass: Rust REFUSED a Vulkan caster depth program -- no Alloy shadow is baked this session");
            return false;
        }
        // one chunk ceiling for the frame, so every chunk's dispatch sizes the layered buffers alike
        int chunk = Math.Min(Math.Max(1, MaxLayerCmds / Math.Max(_gDrawN, 1)), MaxBakeViews);
        Span<CasterMap> seen = stackalloc CasterMap[8];
        int nt = 0;
        for (int k = 0; k < n; k++)
        {
            bool dup = false;
            for (int t = 0; t < nt && !dup; t++) dup = seen[t] == CasterBakes.Targets[k].Map;
            if (dup) continue;
            if (nt >= seen.Length) return false;
            seen[nt++] = CasterBakes.Targets[k].Map;
        }
        for (int t = 0; t < nt; t++)
        {
            if (trace)
            {
                cl.EndLabel();
                cl.BeginLabel(ShadowTargetLabel(seen[t]));
            }
            if (!VkFlushTarget(vk, cl, seen[t], n, chunk)) return false;
        }
        if (trace)
        {
            cl.EndLabel();
            cl.BeginLabel("shadow finish"u8);
        }
        if (!s.Live)
        {
            s.Live = true;
            _log?.Always($"CasterPass: the Vulkan caster bake is LIVE -- {s.Baked} views over {nt} depth arrays in "
                       + $"{s.Chunks} layered passes, selected by the gather on Vulkan");
        }
        return true;
    }

    /// <summary>Hand every depth array over for sampling, outside every pass: the colour bracket's first bind of
    /// one may land after a draw of a program that does not declare it, where no barrier can be placed.</summary>
    private static void VkHandOver(CommandList cl)
    {
        var s = _vk;
        ReadOnlySpan<ImageId> maps = [s.Cascades, s.SunDyn, s.Cubes, s.CubeDyn, s.Sky, s.Bake];
        cl.ReadImages(maps);
    }

    /// <summary>One target's queued views: the stale layers cleared by one transfer clear per contiguous run, then one
    /// layered pass per chunk over the whole array, the stages routing by <c>gl_Layer</c> out of the chunk's view
    /// table. A layered attachment clears every layer at once, fresh ones included, so the stale set cannot be a
    /// pass's own clear -- but it needs as many clears as it has gaps, not one per layer.</summary>
    private static bool VkFlushTarget(VkBackend vk, CommandList cl, CasterMap map, int n, int chunk)
    {
        if (map == CasterMap.CubeDyn)
        {
            int needPages = 0;
            for (int k = 0; k < n; k++)
                if (CasterBakes.Targets[k].Map == CasterMap.CubeDyn)
                    needPages = Math.Max(needPages, CasterBakes.Targets[k].Layer / CubeFaces + 1);
            if (needPages > 0 && !VkReserveCubeDyn(cl, needPages)) return false;
        }
        ImageId img = VkMapOf(map);
        if (img.IsNull) return false;
        int size = 0, views = 0;
        bool clamp = map is CasterMap.SunStatic or CasterMap.SunDyn or CasterMap.Sky;
        for (int k = 0; k < n; k++)
        {
            CasterBakes.Target t = CasterBakes.Targets[k];
            if (t.Map != map) continue;
            size = t.Size;
            _clrLayer[views++] = t.Layer;
        }
        if (!VkClearLayers(cl, img, _clrLayer.AsSpan(0, views))) return false;
        _vk.Baked += views;
        if ((_vk.Said & (1 << (int)map)) == 0)
        {
            _vk.Said |= 1 << (int)map;
            _log?.Always($"CasterPass: the Vulkan bake's {map} array is live -- {views} view(s) at {size}px into "
                       + $"{_gGroups} batch(es) off {_gDrawN} staged casters");
        }
        if (size <= 0) return true;
        int k2 = 0;
        while (true)
        {
            int vn = 0, sets = 0;
            fixed (CasterViewRec* vs = _viewStage)
                while (k2 < n && vn < chunk)
                { if (CasterBakes.Targets[k2].Map == map) { sets |= 1 << CasterBakes.Targets[k2].Set; vs[vn++] = CasterBakes.Views[k2]; } k2++; }
            if (vn == 0) break;
            bool ok;
            fixed (CasterViewRec* vs = _viewStage)
                ok = CasterGatherVk.DispatchLayer(vk, cl, vs, vn, sets == 1 << CasterGather.SetDynamic, chunk);
            if (!ok || !VkRecordChunk(vk, cl, img, size, vn, sets, clamp, CasterGatherVk.LayerCommands, CasterGatherVk.LayerCounts,
                                       CasterGatherVk.Views))
                return false;
            _vk.Chunks++;
        }
        return true;
    }

    /// <summary>The live GPU texture name for a masked batch of registry slot <paramref name="id"/>: re-read, so a reset, preview
    /// replacement or retirement cannot submit a dead GL name. <paramref name="staged"/> for a batch without one.</summary>
    internal static int ResolveBatchTex(TexId id, int staged)
        => id.IsNull ? staged : TexRegistry.TryDrawable(id, out uint live, out _) ? (int)live : 0;

    /// <summary>Stage loose and <c>CxEngine</c> UBO slices for every content caster twin in the current staging,
    /// ahead of the layered render passes.</summary>
    private static void VkPrepareContentCasters(VkBackend vk, CommandList cl)
    {
        CasterVkState s = _vk;
        s.PreparedContent.Clear();
        s.NBinds = s.NSampled = s.NImages = 0;
        for (int g = 0; g < _gGroups; g++)
        {
            if (!IsContentStage(_gBatch[g].Stage)) continue;
            int feat = _gBatch[g].Content, dither = ContentDitherFor(_gBatch[g].Cut);
            var key = (feat, dither);
            if (s.PreparedContent.ContainsKey(key)) continue;
            if (vk.Fake?.Twin is { } twin)
            {
                if (twin(feat) == true) s.PreparedContent[key] = new PreparedContent(default, default, ContentPrograms.Epoch(feat), "", 0, 0, s.NBinds++);
                else if (twin(feat) == null) s.PendingContent.Add(feat);
                continue;
            }
            if (AlloyRenderer.VkContentCasterPrepare(cl, feat, dither, _mapSize, out ShaderId vs, out ShaderId fs,
                                                     out int epoch, out string label, out int looseAt, out int engAt, out bool compiling))
                s.PreparedContent[key] = new PreparedContent(vs, fs, epoch, label, looseAt, engAt, VkContentBind(vk, s, feat, looseAt, engAt));
            else if (compiling)
                s.PendingContent.Add(feat);
        }
    }

    /// <summary>Where the cut sits in the translated push block. It is the only member a caster depth stage names; the rest
    /// stay at the zero no draw here writes.</summary>
    private static readonly int CutPushAt = PushAlphaCutAt();

    private static int PushAlphaCutAt()
    {
        var p = new RustAlloyWorldPush();
        return Std140.At(ref p, ref p.AlphaCut);
    }

    /// <summary>Depth program <paramref name="p"/> as Rust holds it on <paramref name="vk"/>, handed over the first
    /// time; 0 when Rust refused it. Cold: once per program and device.</summary>
    private static ulong VkRustCast(VkBackend vk, VkCastProg p)
    {
        if (p.RustDev == vk.Handle) return p.Rust;
        p.Rust = RustHost.cxrs_alloy_colour_prog_add(vk.Handle, p.Handle);
        p.RustDev = vk.Handle;
        return p.Rust;
    }

    /// <summary>Content twin <paramref name="feat"/>'s bind for this flush, its own images after the ones before it;
    /// -1 when Rust holds no program for it.</summary>
    private static int VkContentBind(VkBackend vk, CasterVkState s, int feat, int looseAt, int engAt)
    {
        int ns = s.NSampled, ni = s.NImages;
        if (!AlloyRenderer.VkRustContentCaster(vk, feat, ref s.Sampled, ref ns, ref s.Images, ref ni, out ulong prog, out int looseLen))
            return -1;
        if (s.NBinds == s.Binds.Length) Array.Resize(ref s.Binds, s.Binds.Length * 2);
        s.Binds[s.NBinds] = new RustAlloyCasterBind
        {
            Prog = prog, LooseAt = looseAt, LooseLen = looseLen, EngineAt = engAt,
            OwnAt = s.NSampled, OwnN = ns - s.NSampled, ImagesAt = s.NImages, ImagesN = ni - s.NImages,
        };
        s.NSampled = ns;
        s.NImages = ni;
        return s.NBinds++;
    }

    /// <summary>One chunk's layered pass, recorded by Rust (<c>cx_alloy::caster</c>): every batch one indirect-count
    /// draw for all the chunk's views, the solid and masked programs bound at their cut block and a content twin with
    /// its own set where it answered. The shim resolves which twins answered (their pipelines are its own, linked off
    /// the frame thread) and hands the rest over in one call, the gather's <paramref name="commands"/>, <paramref name="counts"/>
    /// and <paramref name="views"/> drawn from. False when Rust refused the recording (said by it).</summary>
    private static bool VkRecordChunk(VkBackend vk, CommandList cl, ImageId img, int size, int vn, int sets, bool clamp,
                                      BufferId commands, BufferId counts, BufferId views)
    {
        CasterVkState s = _vk;
        int n = _gGroups;
        if (s.Batches.Length < n) s.Batches = new RustAlloyCasterBatch[Math.Max(n, s.Batches.Length * 2)];
        RustAlloyCasterBatch[] bs = s.Batches;
        for (int g = 0; g < n; g++)
        {
            int fmt = _gBatch[g].Vao - AlloyRenderer.DbVaoBase;
            bool hasFmt = (uint)fmt < MeshArena.Formats && !MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull;
            int stage = StageOf(g);
            CasterCut cut = _gBatch[g].Cut;
            ref RustAlloyCasterBatch b = ref bs[g];
            b = new RustAlloyCasterBatch
            {
                Start = _gBatch[g].Start, Len = _gBatch[g].Len, DynN = _gBatch[g].Moving, Bind = -1, AlphaCut = Threshold(cut),
                Fmt = hasFmt ? (sbyte)fmt : (sbyte)-1, Stage = (byte)stage, Cut = (byte)cut,
            };
            // a twin is asked for only where it would draw, so an idle batch starts no link
            if (IsContentStage(stage) && hasFmt && (_gBatch[g].Sets & sets) != 0
                && s.PreparedContent.TryGetValue((_gBatch[g].Content, ContentDitherFor(cut)), out PreparedContent pc) && pc.Bind >= 0
                && VkTryDrawCaster(_gBatch[g].Content, in pc, fmt, clamp, out PipelineId twin))
            {
                b.Twin = 1;
                b.Pipe = twin;
                b.Bind = pc.Bind;
            }
        }
        var f = new RustAlloyCasterFrame
        {
            Depth = new DepthAttachment(img, 0, -1, LoadOp.Load, StoreOp.Store, GlDepth.Clear),
            Size = size, Views = vn, Sets = sets,
            Index = MeshArena.VkEbo, Commands = commands, Counts = counts, ViewTbl = views, ViewSlot = SsboSlots.ViewTbl,
            Cuts = s.Cuts, CutStride = s.CutStride, CutPushAt = CutPushAt,
            Plain = s.Plain!.Rust, Mask = s.Mask!.Rust, PlainBytes = s.Plain.Bytes, MaskBytes = s.Mask.Bytes,
            Arena = AlloyRenderer.VkArenaBuffer, EngineBytes = AlloyRenderer.EngineBytes,
            Clamp = clamp ? (byte)1 : (byte)0,
        };
        for (int k = 0; k < MeshArena.Formats; k++)
        {
            f.Layouts[k] = s.Layouts[k];
            f.Vertices[k] = MeshArena.VkVbo((MeshArena.Fmt)k);
        }
        if (vk.Fake is { } fake) return fake.Casters?.Invoke(f, bs[..n]) == true;
        RustAlloyCasterOut o = default;
        byte rec;
        fixed (RustAlloyCasterBatch* pb = bs)
        fixed (RustAlloyCasterBind* pd = s.Binds)
        fixed (ImageBinding* ps = s.Sampled)
        fixed (ImageBinding* pi = s.Images)
        fixed (RustAlloyFrameBinds* pf = &s.FrameBinds)
        {
            var lists = new RustAlloyCasterLists
            {
                Batches = pb, Binds = pd, Sampled = ps, Images = pi,
                NBatches = n, NBinds = s.NBinds, NSampled = s.NSampled, NImages = s.NImages,
            };
            rec = RustHost.cxrs_alloy_caster_record(vk.Handle, &f, &lists, pf, &o);
        }
        if (rec != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        s.DepthWaits |= o.Waits << (clamp ? ClampedWaits : 0);
        _mdiCalls += o.Drawn;
        _mdiSkipped += o.Skipped;
        VkBindTally.Count(VkBindBy.Casters, o.Binds);
        return true;
    }

    /// <summary>Under the loading hold: each depth program's unclamped pipeline, a lamp cube's, for every arena format
    /// holding a mesh, so a caster first seen past the hold finds it built. The sun's maps bake under the hold and ask for
    /// their own clamped ones. False once the prewarm's budget since <paramref name="since"/> is spent.</summary>
    internal static bool VkPrewarm(VkBackend vk, long since)
    {
        var s = _vk;
        if (s.Dev != vk || s.Failed) return true;
        foreach (VkCastProg? p in (ReadOnlySpan<VkCastProg?>)[s.Plain, s.Mask])
        {
            if (p == null) continue;
            ulong h = VkRustCast(vk, p);
            if (h == 0) continue;
            for (int f = 0; f < MeshArena.Formats; f++)
            {
                if (MeshArena.VkVbo((MeshArena.Fmt)f).IsNull || s.Layouts[f].IsNull) continue;
                RustHost.cxrs_alloy_caster_pipeline(vk.Handle, h, s.Layouts[f].Value, f, 0);
                if (AlloyRenderer.VkPrewarmSpent(since)) return false;
            }
        }
        return true;
    }

    /// <summary>A custom content caster's pipeline. False while it is still to be made: its batches take the plain stage, and the
    /// maps bake anew once one of <see cref="CasterVkState.Links"/> is done, which asks for the rest again.</summary>
    private static bool VkTryDrawCaster(int feat, in PreparedContent pc, int fmt, bool clamp, out PipelineId id)
    {
        CasterVkState s = _vk;
        var key = (feat, fmt, clamp);
        id = default;
        if (s.Links.TryGetValue(key, out CasterLink old))
        {
            if (old.Epoch == pc.Epoch) return false;
            s.Links.Remove(key);
        }
        id = VkCastContentPipeline(feat, pc.Epoch, pc.Vs, pc.Fs, pc.Label, fmt, clamp, out VkStatus at);
        if (!at.AskAgain()) return true;
        if (s.Links.Count < MaxPendingCasterLinks) s.Links.Add(key, new(pc.Epoch, pc.Vs, pc.Fs, pc.Label));
        return false;
    }

    /// <summary>The depth pipelines still to be made, asked for once a frame: the layers kept without their casters bake anew when
    /// one is there. True while a worker builds one.</summary>
    private static bool VkPollDepthPipes(VkBackend vk, CasterVkState s)
    {
        bool building = false;
        for (int bit = 0; bit < 2 * ClampedWaits; bit++)
        {
            if ((s.DepthWaits & 1 << bit) == 0) continue;
            int fmt = bit % MeshArena.Formats;
            VkCastProg? p = bit / MeshArena.Formats % 2 == 0 ? s.Plain : s.Mask;
            byte got = p == null ? (byte)0
                : RustHost.cxrs_alloy_caster_pipeline(vk.Handle, VkRustCast(vk, p), s.Layouts[fmt].Value, fmt, bit >= ClampedWaits ? (byte)1 : (byte)0);
            building |= got == RustHost.PipelineWaits;
            if (got is RustHost.PipelineWaits or RustHost.PipelineLater) continue;
            s.DepthWaits &= ~(1 << bit);
            if (got != 0) _invalidate = true;
        }
        return building;
    }

    /// <summary><see cref="VkPollDepthPipes"/> for the content twins' pipelines, whose casters the kept layers have plain.</summary>
    private static bool VkPollCasterLinks(CasterVkState s)
    {
        Span<(int Feat, int Fmt, bool Clamp)> done = stackalloc (int, int, bool)[MaxPendingCasterLinks];
        int n = 0;
        bool building = false;
        foreach (var (key, link) in s.Links)
        {
            int feat = key.Feat;
            if (ContentPrograms.Epoch(feat) == link.Epoch && ContentPrograms.ProgramOf(feat, ContentVariant.CasterLayer) != 0)
            {
                VkCastContentPipeline(feat, link.Epoch, link.Vs, link.Fs, link.Label, key.Fmt, key.Clamp, out VkStatus at);
                building |= at == VkStatus.NotYet;
                if (at.AskAgain()) continue;
            }
            done[n++] = key;
        }
        for (int i = 0; i < n; i++) s.Links.Remove(done[i]);
        if (n != 0) _invalidate = true;
        return building;
    }

    /// <summary>The layered twins on their way, looked at once a frame: the maps bake anew when one is there, was refused, or is gone with its
    /// pair. A pair that is still drawn is asked for again by that bake.</summary>
    private static void VkPollPendingContent(VkBackend vk, CasterVkState s)
    {
        Span<int> done = stackalloc int[Math.Min(s.PendingContent.Count, 32)];
        int n = 0;
        foreach (int feat in s.PendingContent)
            if (n < done.Length && !(vk.Fake?.Twin is { } twin ? twin(feat) == null : ContentPrograms.Compiling(feat, ContentVariant.CasterLayer))) done[n++] = feat;
        for (int i = 0; i < n; i++) s.PendingContent.Remove(done[i]);
        if (n != 0) _invalidate = true;
    }

    /// <summary>Depth-only pipeline for content pair <paramref name="feat"/>'s layered caster twin, null for a refused one; and there
    /// is none yet while <paramref name="at"/> is <see cref="VkStatusAnswers.AskAgain"/>.</summary>
    private static PipelineId VkCastContentPipeline(int feat, int epoch, ShaderId vs, ShaderId fs, string label,
                                                    int fmt, bool clamp, out VkStatus at)
    {
        at = VkStatus.Ok;
        CasterVkState s = _vk;
        if (!s.ContentPipes.TryGetValue(feat, out ContentPipeSet? set))
            s.ContentPipes[feat] = set = new ContentPipeSet { Epoch = epoch };
        else if (set.Epoch != epoch)
        {
            foreach (PipelineId old in set.Pipes.Values) s.Dev!.Destroy(old);
            set.Pipes.Clear();
            set.Epoch = epoch;
        }
        int key = fmt | (clamp ? 1 << 8 : 0);
        if (set.Pipes.TryGetValue(key, out PipelineId id)) return id;
        var d = new PipelineDesc
        {
            Vs = vs, Fs = fs, Layout = s.Layouts[fmt], Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None, DepthClamp: clamp),
            Depth = new DepthState(true, true, GlDepth.NearerOrEqual),
            Label = $"vk {label} {(MeshArena.Fmt)fmt}{(clamp ? " clamped" : "")}",
        };
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        at = s.Dev!.CreatePipelineAsync(in d, out id);
        if (!at.AskAgain()) set.Pipes[key] = id;
        return id;
    }

    /// <summary>Off-device GPU golden helper: builds a depth-only content caster pipeline with GL depth state.</summary>
    internal static PipelineId VkCreateContentCasterPipeForCheck(VkBackend vk, ShaderId vs, ShaderId fs, VertexLayoutId layout, string label)
    {
        var d = new PipelineDesc
        {
            Vs = vs, Fs = fs, Layout = layout, Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None, DepthClamp: false),
            Depth = new DepthState(true, true, GlDepth.NearerOrEqual),
            Label = label,
        };
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        return vk.CreatePipeline(in d);
    }

    /// <summary>Off-device GPU golden helper: depth clear attachment using GL shadow depth.</summary>
    internal static DepthAttachment VkDepthClearForCheck(ImageId img, int layer)
        => new(img, 0, layer, LoadOp.Clear, StoreOp.Store, GlDepth.Clear);

    /// <summary>Off-device GPU golden helper: comparison sampler for shadow stand-in declarations.</summary>
    internal static SamplerId VkShadowSamplerForCheck(VkBackend vk)
        => vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp, GlDepth.NearerOrEqual));

    /// <summary>The lightmap bake's scratch cubes on Vulkan, as the last flush left them; null before the first.</summary>
    internal static ImageId VkBakeCubes => _vk.Bake;

    /// <summary>The last flush drew every caster with its own pipeline: none is still to be made. A map is drawn anew when one is,
    /// but what is lit by those cubes meanwhile keeps the light that came through the caster.</summary>
    internal static bool VkCastersMade => _vk.DepthWaits == 0 && _vk.Links.Count == 0 && _vk.PendingContent.Count == 0;

    /// <summary>Bytes of video memory those cubes hold: four a texel, as <see cref="VkArray"/> makes them.</summary>
    internal static long VkBakeCubeBytes => (long)_vk.BakeCubes * CubeFaces * _vk.BakeSize * _vk.BakeSize * 4;

    /// <summary>The lightmap bake is idle: its cube array goes back, and the next queued cube remakes it.</summary>
    internal static void VkDropBakeCubes()
    {
        _vk.Dev?.Destroy(_vk.Bake);
        _vk.Bake = default; _vk.BakeSize = 0; _vk.BakeCubes = 0;
    }

    /// <summary>Queue one light step's static cube for the lightmap bake on Vulkan: the six faces of the static set
    /// from <paramref name="pos"/> into slot <paramref name="slot"/> of the bake's own <paramref name="cubes"/>-cube
    /// array, flushed with the frame's views at full detail. False = not
    /// queued (nothing staged, a reach inside the near plane, or the queue full).</summary>
    internal static bool VkBakeCube(int slot, int cubes, int size, Vector3 pos, float near, float far)
    {
        near = MathF.Max(near, CubeNear);
        if (!_gStaged || !VkArmed || !(far > near)) return false;
        _vk.BakeWant = cubes; _vk.BakeSizeWant = size;
        CasterBakes.Ask ask = _reuse.By;
        Say(ref ask, CasterBakes.Asks.Armed, true);
        bool baked = CasterBakes.BakeLightmap(&ask, pos, near, far, size, slot);
        BakeAnswers();
        return baked;
    }

    /// <summary>Grow in tiers so a single new torch cannot force a new allocation every frame.
    /// Delegates to Verus-verified Rust (<c>caster_local_cube_pages_sized</c>).</summary>
    internal static int LocalCubePages(int used, int held, int limit, int faceSize = 512)
        => RustHost.P18PassLightCasterLocalCubePagesSized(used, held, limit, faceSize);

    /// <summary>Heap-aware cube array tiering for small local VRAM heaps (<c>caster_local_cube_pages_for_heap</c>).</summary>
    internal static int LocalCubePagesForHeap(int used, int held, int limit, int faceSize, long heapMib)
        => RustHost.P18PassLightCasterLocalCubePagesForHeap(used, held, limit, faceSize, heapMib);

    /// <summary>Reserve before the first clear or bake. On growth keep existing depth, including
    /// every fading slot the receiver can still sample. No readback and no change to the light ranking.
    /// A slot that is not baked is not copied: its layers hold nothing defined until they are cleared or baked, which is
    /// what <see cref="CasterBakes.Room.Another"/> tells Rust.</summary>
    private static CasterBakes.Room VkReserveCubes(int span)
    {
        var s = _vk;
        if (!VkArmed || s.Cmds == null) return CasterBakes.Room.None;
        bool sameSize = !s.Cubes.IsNull && s.CubeSize == _cubeSize;
        if (sameSize && s.CubePages >= span) return CasterBakes.Room.Same;
        int pages = LocalCubePagesForHeap(span, sameSize ? s.CubePages : 0, _cubeLights, _cubeSize,
            AlloyRenderer.VramTotalMib);
        ImageId next = default;
        int size = 0, count = 0;
        if (VkArray(ref next, ref size, ref count, ImageKind.CubeArray, _cubeSize, pages,
                    "vk light cubes", copySrc: true).IsNull) return CasterBakes.Room.None;

        bool copiedAny = false;
        if (sameSize)
        {
            for (int j = 0; j < s.CubePages; j++)
            {
                if (!CasterBakes.CubeOf[j].Baked) continue;
                copiedAny = true;
                for (int face = 0; face < CubeFaces; face++)
                {
                    var r = new ImageRegion(0, 0, 0, j * CubeFaces + face);
                    s.Cmds.CopyImage(new CopyImageCmd(s.Cubes, r, next, r, size, size, 1));
                }
            }
        }
        else for (int j = 0; j < MaxCubes; j++) (CasterBakes.CubeOf[j].Baked, CasterBakes.CubeOf[j].BakedAt) = (false, -1);
        s.CubeCopyPending |= copiedAny;
        s.PriorCubes = s.Cubes;
        s.Cubes = next;
        s.CubeSize = size;
        s.CubePages = count;
        return CasterBakes.Room.Another;
    }

    private static int CubeDynTierPages(int need, int held, int limit)
    {
        if (limit <= 0 || need <= 0) return 0;
        if (need > limit) need = limit;
        if (held >= need && held <= limit) return held;
        int tier = ((need + CubeDynTier - 1) / CubeDynTier) * CubeDynTier;
        return Math.Min(tier, limit);
    }

    /// <summary>Reserve the moving-caster cube array in <see cref="CubeDynTier"/>-page tiers, copying already-valid
    /// mover pages on growth so skipped/held mover shadows survive a tier bump.</summary>
    private static bool VkReserveCubeDyn(CommandList cl, int span)
    {
        var s = _vk;
        if (!VkArmed || s.Dev == null || _cubeDynPages <= 0) return false;
        int limit = Math.Min(_cubeDynPages, MaxCubes);
        bool sameSize = !s.CubeDyn.IsNull && s.CubeDynSize == _cubeDynSize;
        if (sameSize && s.CubeDynPages >= span && s.CubeDynPages <= limit) return true;
        int pages = CubeDynTierPages(span, sameSize ? s.CubeDynPages : 0, limit);
        if (pages <= 0) return false;
        ImageId next = default;
        int size = 0, count = 0;
        if (VkArray(ref next, ref size, ref count, ImageKind.CubeArray, _cubeDynSize, pages,
                    "vk mover cubes", copySrc: true).IsNull) return false;

        if (sameSize)
        {
            int copyPages = Math.Min(s.CubeDynPages, count);
            for (int p = 0; p < copyPages && p < MaxCubes; p++)
            {
                if (!CasterBakes.PageOf[p].Baked) continue;
                for (int face = 0; face < CubeFaces; face++)
                {
                    var r = new ImageRegion(0, 0, 0, p * CubeFaces + face);
                    cl.CopyImage(new CopyImageCmd(s.CubeDyn, r, next, r, size, size, 1));
                }
            }
        }
        else for (int p = 0; p < MaxCubes; p++) CasterBakes.PageOf[p].Baked = false;
        if (!s.PriorCubeDyn.IsNull) s.Dev.Destroy(s.PriorCubeDyn);
        s.PriorCubeDyn = s.CubeDyn;
        s.CubeDyn = next;
        s.CubeDynSize = size;
        s.CubeDynPages = count;
        return true;
    }

    /// <summary>The image behind a queued view's target key. CubePass already reserved the local array.</summary>
    private static ImageId VkMapOf(CasterMap map)
    {
        var s = _vk;
        return map switch
        {
            // #617: the cover map rides the static array's last layer, as it does on GL
            // the weather cover copies the cover layer out of this one array
            CasterMap.SunStatic => VkArray(ref s.Cascades, ref s.SunSize, ref s.SunLayers, ImageKind.Tex2DArray,
                                           _mapSize, _cascades + CoverLayers, "vk sun cascades", copySrc: true),
            CasterMap.SunDyn => VkArray(ref s.SunDyn, ref s.DynSize, ref s.DynLayers, ImageKind.Tex2DArray,
                                        _mapSize, _cascades, "vk sun movers"),
            CasterMap.Cubes => s.Cubes,
            CasterMap.CubeDyn => s.CubeDyn,
            CasterMap.Sky => VkArray(ref s.Sky, ref s.SkySize, ref s.SkyLayers, ImageKind.Tex2DArray, SkyView.MapSize, 1, "vk sky view"),
            CasterMap.Bake => VkArray(ref s.Bake, ref s.BakeSize, ref s.BakeCubes, ImageKind.CubeArray, s.BakeSizeWant, s.BakeWant,
                                      "vk lightmap bake cubes"),
            _ => default,
        };
    }

    /// <summary>One depth array, remade when the size or layer count moved. Zero layers is no array at all -- the
    /// mover pool that <c>/shadow dyncount 0</c> switches off.</summary>
    /// <param name="copySrc">Whether a layer of this array is copied out of it, which the others do not ask for.</param>
    private static ImageId VkArray(ref ImageId id, ref int madeSize, ref int madeLayers, ImageKind kind, int size,
                                   int layers, string label, bool copySrc = false)
    {
        if (layers <= 0 || size <= 0) return default;
        if (!id.IsNull && madeSize == size && madeLayers == layers) return id;
        var s = _vk;
        if (s.DownUntil != 0 && s.Dev!.Frame < s.DownUntil) return default;
        // shared with the async queue, whose fog samples the sun and cube maps -- concurrent sharing in place of an
        // ownership transfer, as the beside G-buffer pass samples them at the same time
        ImageId made = s.Dev!.CreateImage(new ImageDesc(kind, Format.D32F, size, size, 1, 1, layers, 1,
                                             // CopyDst: the stale layers clear as a transfer, not as a pass per layer
                                             ImageUse.DepthTarget | ImageUse.Sampled | ImageUse.Async | ImageUse.CopyDst
                                             | (copySrc ? ImageUse.CopySrc : ImageUse.None), label));
        if (made.IsNull && s.Dev.LastRefusalWasRoom)
        {
            s.DownUntil = s.Dev.Frame + VkBackend.MoveBackPeriod;
            if (!s.DownSaid)
                _log?.Always($"CasterPass: {StandDownNowTag}: no heap took a {size}x{size} {kind} of {layers} layers for {label} "
                           + "-- no Alloy shadow is baked until the next move back tries it again");
            s.DownSaid = true;
            return default;
        }
        if (made.IsNull)
        {
            s.Failed = true;
            _log?.Always($"CasterPass: {StandDownSessionTag}: the Vulkan device REFUSED a {size}x{size} {kind} of {layers} layers for {label} "
                       + "-- no Alloy shadow is baked this session");
            return default;
        }
        s.Dev.Destroy(id);
        id = made;
        s.DownUntil = 0;
        madeSize = size; madeLayers = layers;
        return id;
    }
}
