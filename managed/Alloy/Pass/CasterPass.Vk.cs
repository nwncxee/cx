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
    private enum CasterMap : byte { SunStatic, SunDyn, Cubes, CubeDyn, Sky, Bake }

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

    /// <summary>One translated depth program: its modules, the pipelines it has made by state key, and the offsets
    /// of the three loose members a masked stage reads out of its own block.</summary>
    internal sealed class VkCastProg
    {
        public ShaderId Vs, Fs;
        public string Label = "";
        public VkOpaque[] Opaques = [];
        /// <summary>The loose block's size, and the byte offset of each member in it; -1 for one it does not declare.</summary>
        public int Bytes;
        public int AtDither = -1, AtEnv = -1;
        public readonly Dictionary<int, PipelineId> Pipes = new();
    }

    private sealed class ContentPipeSet
    {
        public int Epoch;
        public readonly Dictionary<int, PipelineId> Pipes = new();
    }

    private readonly record struct CasterLink(int Epoch, ShaderId Vs, ShaderId Fs, string Label);
    private readonly record struct PreparedContent(ShaderId Vs, ShaderId Fs, int Epoch, string Label, int LooseAt, int EngAt);

    /// <summary>Maximum concurrent asynchronous custom content caster pipeline links tracked at once.</summary>
    private const int MaxPendingCasterLinks = 32;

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
        /// <summary>A still caster reached the cover view since its last bake, and the frame that bake ran.</summary>
        public bool CoverArrived;
        public int CoverBakedAt;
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
        /// <summary>The three cut kinds' loose blocks, one after another at the device's alignment.</summary>
        public BufferId Cuts;
        public long CutCap;
        public int CutStride;
        public readonly VertexLayoutId[] Layouts = new VertexLayoutId[MeshArena.Formats];
        /// <summary>Views this frame's flush rendered, and chunks it took.</summary>
        public int Baked, Chunks;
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
    private const int CutKinds = 3;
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
            RustHost.P18PassLightCasterMarkVkFlushFailed();
            if (n > 0)
            {
                CascadeCount = 0; CubeCount = 0; SkyRelease();
                Array.Clear(SunDynMask); Array.Clear(CubeDynPage);
                _invalidate = true; _sunScanned = false; _cubeScanned = false;
            }
            return true;
        }
        // the hand-over runs whatever the queue held: a frame that only CLEARED a layer (the static faces of a
        // roaming light) still left that array in its write layout
        bool ok = n == 0 || VkFlushLayered(cl, n, trace);
        // the grass and water roofs into the layers the flush just re-baked, while they are still depth targets
        if (ok && _vk.Dev is VkBackend vk)
        {
            AlloyRenderer.VkGrassShadows(vk, cl, _vk.Cascades, _vk.GrassStatic, _vk.SunDyn, _vk.GrassDyn, _mapSize);
            if (_vk.CoverWaterPending)
            {
                _vk.CoverWaterPending = false;
                if (Weather.WaterRoof.V && CoverVp.M44 != 0f)
                    AlloyRenderer.VkWaterCover(vk, cl, _vk.Cascades, CoverLayer, _mapSize, CoverVp);
            }
            if (_coverNew) CoverReadQueue(vk, cl);
        }
        _vk.GrassStatic = _vk.GrassDyn = 0;
        VkHandOver(cl);
        if (ok)
        {
            RustHost.P18PassLightCasterMarkVkFlushed(_frameSeq);
            return true;
        }
        RustHost.P18PassLightCasterMarkVkFlushFailed();
        _layerFlushFails++;
        CascadeCount = 0; CubeCount = 0; SkyRelease();
        Array.Clear(SunDynMask); Array.Clear(CubeDynPage);
        _invalidate = true; _sunScanned = false; _cubeScanned = false;
        return false;
    }

    /// <summary>The sun cascade array the lit stage samples: cascades plus the cover layer, hardware-PCF filtered.
    /// Null until the first bake makes it. The deferred passes bind this where GL binds <c>CascadeTex</c>.</summary>
    internal static ImageId VkCascadeMap => _vk.Cascades;

    /// <summary>A golden's ask for the sun array on its own device <paramref name="vk"/>, through the bake's own
    /// remake; a new device starts the bake's state over.</summary>
    internal static ImageId VkSunArrayForCheck(VkBackend vk, int size, int layers)
    {
        if (_vk.Dev != vk) _vk = new CasterVkState { Dev = vk };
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
        if (_vk.Dev != vk) _vk = new CasterVkState { Dev = vk };
        var s = _vk;
        if (s.Failed) return false;
        if (s.Plain == null && !VkMakePrograms(vk, log)) { s.Failed = true; return false; }
        s.Cmds ??= new CommandList("vulkan caster bake", 1 << 20, log);
        s.Cmds.Reset();
        if (s.CubeCopyPending)
        {
            // Previous resize bracket was never consumed by the colour pass; re-bake static cube slots.
            s.CubeCopyPending = false;
            Array.Clear(_cubeBaked);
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
            for (int j = 0; j < MaxCubes; j++) FreeCubeSlot(j);
            Array.Clear(_cubeRoam);
            Array.Clear(_dynPageValid);
            Array.Clear(CubeDynPage);
            CubeCount = 0;
            _invalidate = true;
            if (!s.SunDyn.IsNull)
            {
                vk.Destroy(s.SunDyn);
                s.SunDyn = default;
                s.DynSize = s.DynLayers = 0;
                s.SunDynIdle = 0;
                Array.Clear(_sunDynValid);
                Array.Clear(SunDynMask);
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
                Array.Clear(_sunDynValid);
                Array.Clear(SunDynMask);
            }
        }
        else s.SunDynIdle = 0;
        s.Baked = s.Chunks = 0;
        s.GrassStatic = s.GrassDyn = 0;
        if (!CasterGatherVk.Ensure(vk, log)) { s.Failed = true; return false; }
        int moves = VkMoves(vk, s);
        if (moves != s.Moves) { s.Moves = moves; _invalidate = true; }
        if (s.Links.Count != 0) VkPollCasterLinks(s);
        if (s.PendingContent.Count > 0)
        {
            Span<int> done = stackalloc int[Math.Min(s.PendingContent.Count, 32)];
            int nd = 0;
            foreach (int feat in s.PendingContent)
                if (VkContentCompile.IsSettled(feat, ContentVariant.CasterLayer) && nd < done.Length) done[nd++] = feat;
            for (int i = 0; i < nd; i++) s.PendingContent.Remove(done[i]);
            if (nd > 0) _invalidate = true;
        }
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
        if (img.IsNull) return false;
        s.Cmds.BeginRenderPass(new RenderPassDesc(default, new DepthAttachment(img, 0, layer, LoadOp.Clear, StoreOp.Store, GlDepth.Clear)));
        s.Cmds.EndRenderPass();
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
        VkFreeContentPipes(vk, s);
        s.PendingContent.Clear();
        // Caster stages are embedded-only (never splice content overrides), so intact pipelines stay live.
        if (s.Plain != null && s.Mask != null && !s.Cuts.IsNull) return;
        if (log != null && !s.Layouts[0].IsNull)
        {
            VkCastProg? nextPlain = VkCastBuild(vk, CastLayerVs, CastFs, "caster layered depth", log);
            VkCastProg? nextMask = VkCastBuild(vk, CastLayerMaskVs, CastLayerMaskFs, "caster layered masked depth", log);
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
        int align = Math.Max(vk.UniformAlign, 16);
        int stride = Math.Max(Math.Max(s.Plain?.Bytes ?? 0, s.Mask?.Bytes ?? 0), 16);
        stride = (stride + align - 1) & ~(align - 1);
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

    private static void VkCastFree(VkBackend vk, ref VkCastProg? p)
    {
        if (p == null) return;
        foreach (PipelineId pipe in p.Pipes.Values) vk.Destroy(pipe);
        p.Pipes.Clear();
        vk.Destroy(p.Vs);
        vk.Destroy(p.Fs);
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
        s.Plain = VkCastBuild(vk, CastLayerVs, CastFs, "caster layered depth", log);
        s.Mask = VkCastBuild(vk, CastLayerMaskVs, CastLayerMaskFs, "caster layered masked depth", log);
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

    /// <summary>One depth program: translated, compiled, and its loose block's three members located in the module's
    /// own offsets. Null (logged) when it did not translate or compile.</summary>
    internal static VkCastProg? VkCastBuild(VkBackend vk, string vs, string fs, string label, ExtenderLog log)
    {
        var units = new Dictionary<string, uint> { ["uTex"] = 0 };
        VkProgramText t = VkGlsl.Translate(vs, fs, units);
        if (t.Error != null) { log.Always($"CasterPass: the Vulkan {label} program did not translate -- {t.Error}"); return null; }
        byte[]? vb = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderStage.Vertex, out string ve);
        byte[]? fb = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderStage.Fragment, out string fe);
        if (vb == null || fb == null)
        {
            log.Always($"CasterPass: the Vulkan {label} program did not compile -- {(vb == null ? ve : fe)}");
            return null;
        }
        var p = new VkCastProg { Label = label, Opaques = t.Opaques.ToArray() };
        p.Vs = vk.CreateShader(ShaderStage.Vertex, vb, $"vk {label} vs");
        p.Fs = vk.CreateShader(ShaderStage.Fragment, fb, $"vk {label} fs");
        if (p.Vs.IsNull || p.Fs.IsNull)
        {
            vk.Destroy(p.Vs);
            vk.Destroy(p.Fs);
            return null;
        }
        var names = new List<string>(t.Loose.Count);
        foreach (VkLoose u in t.Loose) names.Add(u.Name);
        uint at = VulkanToolchain.UniformBase + VkGlsl.LooseBinding;
        if (names.Count > 0 && (VkSpirv.Block(fb, 0, at, names) ?? VkSpirv.Block(vb, 0, at, names)) is { } l)
        {
            p.Bytes = l.Bytes;
            p.AtDither = l.Members.TryGetValue("uDither", out var d) ? d.Offset : -1;
            p.AtEnv = l.Members.TryGetValue("uEnvAlpha", out var e) ? e.Offset : -1;
        }
        return p;
    }

    /// <summary>The three cut kinds' loose blocks for this frame -- the dither block and the env-alpha flag each kind
    /// asks for -- into the device's copy, once per flush.</summary>
    private static void VkCutBlocks(CommandList cl)
    {
        var s = _vk;
        int stride = s.CutStride;
        Span<byte> all = stackalloc byte[stride * CutKinds];
        all.Clear();
        for (int k = 0; k < CutKinds; k++)
        {
            var kind = (CasterCut)k;
            Span<byte> one = all.Slice(k * stride, stride);
            // the three loose members a masked stage reads; the solid stage declares none and reads this block never
            if (s.Mask!.AtDither >= 0) MemoryMarshal.Write(one[s.Mask.AtDither..], DitherFor(kind));
            if (s.Mask.AtEnv >= 0) MemoryMarshal.Write(one[s.Mask.AtEnv..], kind == CasterCut.EnvAlpha ? 1 : 0);
        }
        cl.UpdateBuffer(s.Cuts, 0, all);
    }

    /// <summary>The queued views on Vulkan, one layered pass per distinct target. False = nothing usable was
    /// recorded, so the caller publishes nothing this frame.</summary>
    private static bool VkFlushLayered(CommandList cl, int n, bool trace)
    {
        var s = _vk;
        if (!VkArmed || _vk.Dev is not VkBackend vk) return false;
        VkCutBlocks(cl);
        VkPrepareContentCasters(cl);
        // one chunk ceiling for the frame, so every chunk's dispatch sizes the layered buffers alike
        int chunk = Math.Min(Math.Max(1, MaxLayerCmds / Math.Max(_gDrawN, 1)), MaxBakeViews);
        Span<CasterMap> seen = stackalloc CasterMap[8];
        int nt = 0;
        for (int k = 0; k < n; k++)
        {
            bool dup = false;
            for (int t = 0; t < nt && !dup; t++) dup = seen[t] == _qMap[k];
            if (dup) continue;
            if (nt >= seen.Length) return false;
            seen[nt++] = _qMap[k];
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

    /// <summary>The queued layers folded into ascending contiguous runs, duplicates dropped. Returns the run count;
    /// -1 = more runs than <paramref name="first"/> holds, which the caller must refuse.</summary>
    private static int ClearRuns(Span<int> layers, Span<int> first, Span<int> count)
    {
        layers.Sort();
        int runs = 0;
        for (int i = 0; i < layers.Length; i++)
        {
            if (i > 0 && layers[i] == layers[i - 1]) continue;
            if (runs > 0 && layers[i] == first[runs - 1] + count[runs - 1]) { count[runs - 1]++; continue; }
            if (runs == first.Length || runs == count.Length) return -1;
            first[runs] = layers[i];
            count[runs] = 1;
            runs++;
        }
        return runs;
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
                if (_qMap[k] == CasterMap.CubeDyn)
                    needPages = Math.Max(needPages, _qLayer[k] / CubeFaces + 1);
            if (needPages > 0 && !VkReserveCubeDyn(cl, needPages)) return false;
        }
        ImageId img = VkMapOf(map);
        if (img.IsNull) return false;
        int size = 0, views = 0;
        bool clamp = map is CasterMap.SunStatic or CasterMap.SunDyn or CasterMap.Sky;
        for (int k = 0; k < n; k++)
        {
            if (_qMap[k] != map) continue;
            size = _qSize[k];
            _clrLayer[views++] = _qLayer[k];
        }
        int runs = ClearRuns(_clrLayer.AsSpan(0, views), _clrFirst, _clrCount);
        if (runs < 0) return false;
        for (int r = 0; r < runs; r++)
            cl.ClearDepthLayers(new ClearDepthCmd(img, _clrFirst[r], _clrCount[r], GlDepth.Clear));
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
                { if (_qMap[k2] == map) { sets |= 1 << _qSet[k2]; StageView(vs, vn++, k2); } k2++; }
            if (vn == 0) break;
            bool ok;
            fixed (CasterViewRec* vs = _viewStage)
                ok = CasterGatherVk.DispatchLayer(vk, cl, vs, vn, sets == 1 << CasterGather.SetDynamic, chunk);
            if (!ok) return false;
            cl.BeginRenderPass(new RenderPassDesc(default, new DepthAttachment(img, 0, -1, LoadOp.Load, StoreOp.Store, GlDepth.Clear)));
            cl.SetViewport(0, 0, size, size);
            if (!MeshArena.VkEbo.IsNull) cl.BindIndexBuffer(MeshArena.VkEbo, IndexType.U16, 0);
            VkDrawLayered(cl, vn, sets, clamp);
            cl.EndRenderPass();
            _vk.Chunks++;
        }
        return true;
    }

    /// <summary>The live GPU texture name for masked batch <paramref name="g"/>: a DB batch re-reads its
    /// registry slot so a reset, preview replacement or retirement cannot submit a dead GL name.</summary>
    internal static int ResolveBatchTex(int g)
    {
        TexId id = _gTexId[g];
        if (!id.IsNull) return TexRegistry.TryDrawable(id, out uint live, out _) ? (int)live : 0;
        return _gTex[g];
    }

    /// <summary>Stage loose and <c>CxEngine</c> UBO slices for every content caster twin in the current staging,
    /// ahead of the layered render passes.</summary>
    private static void VkPrepareContentCasters(CommandList cl)
    {
        CasterVkState s = _vk;
        s.PreparedContent.Clear();
        for (int g = 0; g < _gGroups; g++)
        {
            if (!IsContentStage(_gStage[g])) continue;
            int feat = _gContent[g], dither = DitherFor(_gCut[g]);
            var key = (feat, dither);
            if (s.PreparedContent.ContainsKey(key)) continue;
            if (AlloyRenderer.VkContentCasterPrepare(cl, feat, dither, _mapSize, out ShaderId vs, out ShaderId fs,
                                                     out int epoch, out string label, out int looseAt, out int engAt, out bool compiling))
                s.PreparedContent[key] = new PreparedContent(vs, fs, epoch, label, looseAt, engAt);
            else if (compiling)
                s.PendingContent.Add(feat);
        }
    }

    /// <summary>The layered pass's batch loop: the program and its cut block bound only where they changed
    /// (masked casters sample per-draw bindless handles from <c>CxTexH</c>), then one indirect-count draw per
    /// batch for all the chunk's views.</summary>
    private static void VkDrawLayered(CommandList cl, int vn, int sets, bool clamp)
    {
        var s = _vk;
        int boundFmt = -1, boundMode = -1, boundTex = -1, boundCut = -1;
        PipelineId pipe = default;
        for (int g = 0; g < _gGroups; g++)
        {
            if (BatchIdle(g, sets)) { _mdiSkipped++; continue; }
            int fmt = _gVao[g] - AlloyRenderer.DbVaoBase;
            if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) { _mdiSkipped++; continue; }
            int mode = StageOf(g);
            if (IsContentStage(mode))
            {
                int feat = _gContent[g];
                int cut = (int)_gCut[g];
                int dither = DitherFor((CasterCut)cut);
                if (s.PreparedContent.TryGetValue((feat, dither), out PreparedContent pc)
                    && VkTryDrawCaster(feat, in pc, fmt, clamp, out PipelineId cPipe))
                {
                    if (cPipe.IsNull) { _mdiSkipped++; continue; }
                    // a twin that cannot bind takes the fallback below: drawn over the set an earlier batch
                    // bound, its stage would read that set's bindings, not its own records and bones
                    bool bound = mode == boundMode && cut == boundCut && feat == boundTex;
                    if (!bound && AlloyRenderer.VkBindContentCaster(cl, feat, pc.LooseAt, pc.EngAt, CasterGatherVk.Views))
                    {
                        boundMode = mode; boundCut = cut; boundTex = feat;
                        bound = true;
                    }
                    if (bound)
                    {
                        if (cPipe != pipe) { cl.SetPipeline(cPipe); pipe = cPipe; }
                        if (fmt != boundFmt) { cl.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)fmt)); boundFmt = fmt; }
                        var cPush = new VkContentPush { AlphaCut = Threshold((CasterCut)cut) };
                        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkContentPush>(in cPush)));
                        cl.DrawIndexedIndirect(CasterGatherVk.LayerCommands, (long)_gStart[g] * vn * CasterGather.CmdBytes,
                                               _gLen[g] * vn, CasterGatherVk.LayerCounts, (long)g * sizeof(uint));
                        _mdiCalls++;
                        continue;
                    }
                }
                if (mode == StageContentBlend) { _mdiSkipped++; continue; }
                mode = StageSolid;
            }
            VkCastProg p = mode == StageMask ? s.Mask! : s.Plain!;
            PipelineId want = VkCastPipeline(p, fmt, clamp);
            if (want.IsNull) { _mdiSkipped++; continue; }
            int cutPlain = mode == StageSolid ? 0 : (int)_gCut[g];
            if (mode != boundMode || cutPlain != boundCut || boundTex != 0)
            {
                VkCastBind(cl, p, cutPlain);
                boundMode = mode; boundCut = cutPlain; boundTex = 0;
            }
            if (want != pipe) { cl.SetPipeline(want); pipe = want; }
            if (fmt != boundFmt) { cl.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)fmt)); boundFmt = fmt; }
            var push = new VkCutPush { AlphaCut = mode == StageSolid ? -1f : Threshold((CasterCut)cutPlain) };
            cl.PushConstants(CutPushAt, MemoryMarshal.AsBytes(new ReadOnlySpan<VkCutPush>(in push)));
            cl.DrawIndexedIndirect(CasterGatherVk.LayerCommands, (long)_gStart[g] * vn * CasterGather.CmdBytes,
                                   _gLen[g] * vn, CasterGatherVk.LayerCounts, (long)g * sizeof(uint));
            _mdiCalls++;
        }
    }

    /// <summary>Full fixed push block (<see cref="VkGlsl.Push"/>) for content caster twins so unused fields
    /// (<c>uSolid</c>, <c>uDecal</c>) are always zeroed rather than inheriting prior command-buffer state.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct VkContentPush
    {
        public int DrawBase;
        public float AlphaCut;
        public int SsaoOn;
        public float AoDirect;
        public int Decal;
        public int Solid;
        public int OitGob;
        public float Pull;
    }

    /// <summary>The slice of the translated push block a caster depth stage writes, staged at
    /// <see cref="CutPushAt"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct VkCutPush
    {
        public float AlphaCut;
    }

    /// <summary>Where the cut sits in the translated push block: every member of <c>VkGlsl.Push</c> is four bytes,
    /// so taking the offset from that table rather than restating it is what keeps the two from drifting. The cut is
    /// the only member a caster depth stage names; the rest stay at the zero no draw here writes.</summary>
    private static readonly int CutPushAt = Array.FindIndex(VkGlsl.Push, static x => x.Name == "uAlphaCut") * sizeof(float);

    /// <summary>One program's set 0: the records, bones and bindless handle table the stages read, the chunk's
    /// view table, and the cut kind's loose block, each where the program declares it.</summary>
    private static void VkCastBind(CommandList cl, VkCastProg p, int cut)
    {
        var s = _vk;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[8];
        Span<ImageBinding> sampled = stackalloc ImageBinding[4];
        int nu = 0, ns = 0, nt = 0;
        foreach (VkOpaque o in p.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = o.Binding == UboSlots.Loose && p.Bytes > 0
                              ? new BufferBinding(o.Binding, s.Cuts, (long)cut * s.CutStride, p.Bytes)
                              : new BufferBinding(o.Binding, AlloyRenderer.VkZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, o.Binding switch
                    {
                        SsboSlots.Draw => AlloyRenderer.VkDrawRecords,
                        SsboSlots.Bones => AlloyRenderer.VkBones,
                        SsboSlots.TexH => AlloyRenderer.VkTexH,
                        SsboSlots.ViewTbl => CasterGatherVk.Views,
                        _ => AlloyRenderer.VkZeroSsbo,
                    });
                    break;
                default:
                    sampled[nt++] = new ImageBinding(o.Binding, AlloyRenderer.VkStandIn2D);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Casters);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
    }

    /// <summary>Under the loading hold: each depth program's unclamped pipeline, a lamp cube's, for every arena format
    /// holding a mesh, so a caster first seen past the hold builds none. The sun's maps bake under the hold and build
    /// their own clamped ones. False once the prewarm's budget since <paramref name="since"/> is spent.</summary>
    internal static bool VkPrewarm(VkBackend vk, long since)
    {
        var s = _vk;
        if (s.Dev != vk || s.Failed) return true;
        foreach (VkCastProg? p in (ReadOnlySpan<VkCastProg?>)[s.Plain, s.Mask])
        {
            if (p == null) continue;
            for (int f = 0; f < MeshArena.Formats; f++)
            {
                if (MeshArena.VkVbo((MeshArena.Fmt)f).IsNull || s.Layouts[f].IsNull) continue;
                VkCastPipeline(p, f, clamp: false);
                if (AlloyRenderer.VkPrewarmSpent(since)) return false;
            }
        }
        return true;
    }

    /// <summary>Program <paramref name="p"/>'s depth-only pipeline for arena format <paramref name="fmt"/>, with the
    /// clamp a directional view needs, made on first ask. Null id when the device refused it.</summary>
    private static PipelineId VkCastPipeline(VkCastProg p, int fmt, bool clamp)
    {
        int key = fmt | (clamp ? 1 << 8 : 0);
        if (p.Pipes.TryGetValue(key, out PipelineId id)) return id;
        var s = _vk;
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Layout = s.Layouts[fmt], Topo = Topology.Triangles,
            // #292: cull OFF, deliberately unlike the colour pass -- which face is the front one is the LIGHT's
            // question here, and culling would let the light through a single-sided wall it stands behind
            Raster = new RasterState(CullMode.None, DepthClamp: clamp),
            Depth = new DepthState(true, true, GlDepth.NearerOrEqual),
            Label = $"vk {p.Label} {(MeshArena.Fmt)fmt}{(clamp ? " clamped" : "")}",
        };
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        id = s.Dev!.CreatePipeline(in d);
        p.Pipes[key] = id;
        return id;
    }

    /// <summary>Resolve a custom content caster pipeline without stalling the frame thread outside the loading hold.
    /// Returns false while an asynchronous link is in flight so the draw uses the plain fallback until completion.</summary>
    private static bool VkTryDrawCaster(int feat, in PreparedContent pc, int fmt, bool clamp, out PipelineId id)
    {
        CasterVkState s = _vk;
        if (!AlloyRenderer.Capturing && !s.Dev!.UnderHold)
        {
            var key = (feat, fmt, clamp);
            if (s.Links.TryGetValue(key, out CasterLink old))
            {
                if (old.Epoch == pc.Epoch) { id = default; return false; }
                s.Links.Remove(key);
            }
            if (s.Links.Count < MaxPendingCasterLinks)
            {
                id = VkCastContentPipeline(feat, pc.Epoch, pc.Vs, pc.Fs, pc.Label, fmt, clamp, asyncOnly: true, out bool pending);
                if (pending)
                {
                    s.Links.Add(key, new(pc.Epoch, pc.Vs, pc.Fs, pc.Label));
                    return false;
                }
                if (!id.IsNull) return true;
            }
        }
        id = VkCastContentPipeline(feat, pc.Epoch, pc.Vs, pc.Fs, pc.Label, fmt, clamp, asyncOnly: false, out _);
        return true;
    }

    private static void VkPollCasterLinks(CasterVkState s)
    {
        Span<(int Feat, int Fmt, bool Clamp)> done = stackalloc (int, int, bool)[MaxPendingCasterLinks];
        int n = 0;
        foreach (var (key, link) in s.Links)
        {
            int feat = key.Feat;
            if (ContentPrograms.Epoch(feat) == link.Epoch && ContentPrograms.ProgramOf(feat, ContentVariant.CasterLayer) != 0)
            {
                PipelineId id = VkCastContentPipeline(feat, link.Epoch, link.Vs, link.Fs, link.Label, key.Fmt, key.Clamp, asyncOnly: true, out bool pending);
                if (pending) continue;
                if (id.IsNull)
                    VkCastContentPipeline(feat, link.Epoch, link.Vs, link.Fs, link.Label, key.Fmt, key.Clamp, asyncOnly: false, out _);
            }
            done[n++] = key;
        }
        for (int i = 0; i < n; i++) s.Links.Remove(done[i]);
        if (n != 0) _invalidate = true;
    }

    /// <summary>Depth-only pipeline for content pair <paramref name="feat"/>'s layered caster twin.</summary>
    private static PipelineId VkCastContentPipeline(int feat, int epoch, ShaderId vs, ShaderId fs, string label,
                                                    int fmt, bool clamp, bool asyncOnly, out bool pending)
    {
        pending = false;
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
        if (asyncOnly)
        {
            if (!s.Dev!.CreatePipelineAsync(in d, out id)) return default;
            if (id.IsNull) { pending = true; return default; }
        }
        else id = s.Dev!.CreatePipeline(in d);
        set.Pipes[key] = id;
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
        for (int f = 0; f < CubeFaces; f++)
        {
            Matrix4x4 vp = ShadowMath.PointLightFaceViewProj(pos, f, near, far);
            if (!RenderView(CasterMap.Bake, size, slot * CubeFaces + f, &vp, ShadowMath.CubeFaceForward(f), pos, far, 0f, true,
                            CasterGather.SetStatic, false, false)) return false;
        }
        return true;
    }

    /// <summary>Grow in tiers so a single new torch cannot force a new allocation every frame.
    /// Delegates to Verus-verified Rust (<c>caster_local_cube_pages_sized</c>).</summary>
    internal static int LocalCubePages(int used, int held, int limit, int faceSize = 512)
        => RustHost.P18PassLightCasterLocalCubePagesSized(used, held, limit, faceSize);

    /// <summary>Heap-aware cube array tiering for small local VRAM heaps (<c>caster_local_cube_pages_for_heap</c>).</summary>
    internal static int LocalCubePagesForHeap(int used, int held, int limit, int faceSize, long heapMib)
        => RustHost.P18PassLightCasterLocalCubePagesForHeap(used, held, limit, faceSize, heapMib);

    /// <summary>Reserve before the first clear or bake. On growth keep existing depth, including
    /// every fading slot the receiver can still sample. No readback and no change to the light ranking.</summary>
    private static bool VkReserveCubes(int span)
    {
        var s = _vk;
        if (!VkArmed || s.Cmds == null) return false;
        bool sameSize = !s.Cubes.IsNull && s.CubeSize == _cubeSize;
        if (sameSize && s.CubePages >= span) return true;
        int pages = LocalCubePagesForHeap(span, sameSize ? s.CubePages : 0, _cubeLights, _cubeSize,
            AlloyRenderer.VramTotalMib);
        ImageId next = default;
        int size = 0, count = 0;
        if (VkArray(ref next, ref size, ref count, ImageKind.CubeArray, _cubeSize, pages,
                    "vk light cubes", copySrc: true).IsNull) return false;

        bool copiedAny = false;
        if (sameSize)
        {
            for (int j = 0; j < s.CubePages; j++)
            {
                if (!_cubeBaked[j]) continue;
                copiedAny = true;
                for (int face = 0; face < CubeFaces; face++)
                {
                    var r = new ImageRegion(0, 0, 0, j * CubeFaces + face);
                    s.Cmds.CopyImage(new CopyImageCmd(s.Cubes, r, next, r, size, size, 1));
                }
            }
        }
        else { Array.Clear(_cubeBaked); RustHost.P18PassLightCasterClearCubeBaked(); }
        s.CubeCopyPending |= copiedAny;
        s.PriorCubes = s.Cubes;
        s.Cubes = next;
        s.CubeSize = size;
        s.CubePages = count;
        return true;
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
            for (int p = 0; p < copyPages && p < _dynPageValid.Length; p++)
            {
                if (!_dynPageValid[p]) continue;
                for (int face = 0; face < CubeFaces; face++)
                {
                    var r = new ImageRegion(0, 0, 0, p * CubeFaces + face);
                    cl.CopyImage(new CopyImageCmd(s.CubeDyn, r, next, r, size, size, 1));
                }
            }
        }
        else Array.Clear(_dynPageValid);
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
