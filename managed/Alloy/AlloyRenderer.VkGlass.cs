using System;
using System.Diagnostics;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The glass class (<see cref="AlloyClass.Glass"/>): each pane reads a copy of the scene drawn before it, bent, blurred
/// and tinted, in place of what is behind it. Rust sorts the panes into layers and records the copies
/// (<c>cx_alloy::glass</c>); the program and the batches are gathered here for Rust's world pass.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The glass class's state on one device, replaced whole with it.</summary>
    private sealed class VkGlassState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        /// <summary>The program was refused: the class stands down.</summary>
        public bool Failed;
        /// <summary>The size of the frame whose copy was refused: the class stands down until there is another.</summary>
        public (int W, int H) RefusedAt;
        /// <summary>An area on this device has had glass, so the loading hold builds for it.</summary>
        public bool Wanted;
        /// <summary>The copy holds this layer's scene, and the glass binds may read it.</summary>
        public bool Ready;
        public ImageId Col, Depth;
        public SamplerId Snap;
        public int W, H, PrewarmMask, LayersDrawn, PanesDrawn;
        public RustAlloyGlassPane[] Panes = [];
        public int[] Order = [];
    }

    private static VkGlassState _vkGlass = new();

    /// <summary><c>cx_alloy::world::kind::GLASS</c>.</summary>
    private const byte WorldKindGlass = 34;

    /// <summary>A pane goes out composed: the engine's pair SrcAlpha / OneMinusSrcAlpha, by a fading part's alpha alone.</summary>
    private const int GlassBlend = 1 + Issue.AuroraSrcAlpha * 8 + Issue.AuroraOneMinusSrcAlpha;

    /// <summary>Did the pass's program or copies fail here? Then <see cref="Glass.Draws"/> hands its materials back.</summary>
    internal static bool VkGlassFailed => _vkGlass.Failed || _vkGlass.RefusedAt != default && _vkGlass.RefusedAt == (_vkc.W, _vkc.H);

    internal static string VkGlassDescribe()
        => !Glass.Enabled.V ? "off" : VkGlassFailed ? "not available here (see cx.log)"
         : _vkGlass.PanesDrawn == 0 ? "no glass in view" : $"{_vkGlass.PanesDrawn} panes in {_vkGlass.LayersDrawn} layers";

    private static VkGlassState VkGlassOn(VkBackend vk)
    {
        VkGlassState s = _vkGlass;
        if (s.Dev != vk) _vkGlass = s = new VkGlassState { Dev = vk };
        return s;
    }

    /// <summary>Drop the glass program on <paramref name="vk"/>; on a content edge the standing one stays when its spliced
    /// text has not changed.</summary>
    private static void VkGlassDropPrograms(VkBackend vk, bool contentEdge = false)
    {
        VkGlassState s = _vkGlass;
        if (s.Dev != vk) return;
        if (contentEdge && s.Prog != null)
        {
            VkProg? next = VkGet(vk, ProgId.Glass, reuse: s.Prog);
            if (ReferenceEquals(next, s.Prog)) return;
            if (next != null) { VkProgFree(vk, s.Prog); s.Prog = next; s.PrewarmMask = 0; s.Failed = false; return; }
        }
        VkProgFree(vk, s.Prog);
        s.Prog = null;
        s.PrewarmMask = 0;
        s.Failed = false;
    }

    private static bool VkGlassProgramEnsure(VkBackend vk, VkGlassState s, ExtenderLog log)
    {
        if (s.Failed) return false;
        if (s.Prog != null) return true;
        s.Prog = VkGet(vk, ProgId.Glass);
        if (s.Prog != null) return true;
        s.Failed = true;
        VkGlassSayStoodDown("program did not build", log);
        return false;
    }

    private static void VkGlassSayStoodDown(string why, ExtenderLog log)
        => log.Always($"AlloyRenderer: the Vulkan glass {why} (logged above) -- materials with CxTransmission draw as plain transparent surfaces");

    /// <summary>Under the loading hold, for an area with glass: its program, then its pipelines, one per arena format
    /// holding a mesh, until <paramref name="deadlineTicks"/>. True when done.</summary>
    private static bool VkGlassPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        VkGlassState s = VkGlassOn(vk);
        VkColourState c = _vkc;
        if (!s.Wanted || c.Dev != vk) return true;
        bool made = s.Prog == null;
        if (!VkGlassProgramEnsure(vk, s, log)) return true;
        if (made && Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            if ((s.PrewarmMask & (1 << f)) != 0 || MeshArena.VkVbo((MeshArena.Fmt)f).IsNull || c.Layouts[f].IsNull) continue;
            VkWorldIndexedPipeline(vk, s.Prog!, f, VkTargets.Particles, GlassBlend);
            s.PrewarmMask |= 1 << f;
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        return true;
    }

    /// <summary>Glass batches <paramref name="from"/>..<paramref name="to"/> over the finished scene, far to near, a layer
    /// at a time. False when the frame's recording failed; a refusal of the pass's own only stands the class down.</summary>
    private static bool VkGlassPass(VkBackend vk, CommandList cl, VkColourState c, int from, int to, in Matrix4x4 vp, int* viewport,
                                    float near, float far, bool indirect, ExtenderLog log)
    {
        VkGlassState s = VkGlassOn(vk);
        s.PanesDrawn = s.LayersDrawn = 0;
        if (from >= to || !Glass.Draws) return true;
        s.Wanted = true;
        if (!VkGlassProgramEnsure(vk, s, log)) return true;
        int n = to - from;
        VkRustRoom(ref s.Panes, n);
        VkRustRoom(ref s.Order, n);
        for (int k = 0; k < n; k++) s.Panes[k] = VkGlassPane(from + k);
        int* ends = stackalloc int[RustHost.GlassMaxLayers];
        int layers;
        fixed (RustAlloyGlassPane* p = s.Panes)
        fixed (int* o = s.Order)
        fixed (Matrix4x4* m = &vp)
            layers = (int)RustHost.cxrs_alloy_glass_plan(p, (nuint)n, m, (nuint)Glass.Layers.V, o, ends);
        if (layers == 0) return true;
        VkCopyDepth(cl, c);
        Span<ColorAttachment> colors = stackalloc ColorAttachment[2];
        colors[0] = new ColorAttachment(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default);
        colors[1] = VkReactiveAttach(c);
        for (int layer = 0, k = 0; layer < layers; k = ends[layer++])
        {
            if (!VkGlassCopy(vk, cl, s, c, layer == 0))
            {
                s.RefusedAt = (c.W, c.H);
                VkGlassSayStoodDown($"pass has no room for its copy of the scene at {c.W}x{c.H}", log);
                break;
            }
            s.Ready = true;
            bool ok = VkGlassLayer(cl, s, c, k, ends[layer], colors, in vp, viewport, near, far, indirect);
            s.Ready = false;
            if (!ok) return false;
            s.LayersDrawn++;
        }
        return true;
    }

    /// <summary>One layer's panes, <paramref name="k"/>..<paramref name="end"/> of the plan's order, in one pass.</summary>
    private static bool VkGlassLayer(CommandList cl, VkGlassState s, VkColourState c, int k, int end, ReadOnlySpan<ColorAttachment> colors,
                                     in Matrix4x4 vp, int* viewport, float near, float far, bool indirect)
    {
        VkProg p = s.Prog!;
        int arena0 = c.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        var push = new VkBatchPush { AlphaCut = AlloyClasses.Discard((int)AlloyClass.Glass) };
        var state = new DepthState(true, true, WorldDepth.NearerOrEqual);
        VkWorldBegin(WorldKindGlass);
        for (; k < end; k++)
        {
            int g = s.Order[k];
            VkWorldBatch(ref b, p, g, VkTargets.Particles, GlassBlend, state, VkRaster(g), c.Slots, p.TexBound ? _batch[g].Tex : 0, in push,
                         in vp, viewport, near, far, indirect);
        }
        if (_vkWorld.NBatches == 0) { VkWorldAbandon(arena0); return true; }
        var depth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        if (!VkWorldFlush(cl, c, arena0, colors, in depth, c.W, c.H, indirect, CullPassVk.PhaseColour)) return false;
        // a kind of its own, so its tallies are this pass's to add: each of its batches is one draw
        int drawn = _vkWorld.DrawnDraws;
        s.PanesDrawn += drawn;
        c.Drawn += drawn;
        Counters._batches += drawn;
        Counters._draws += drawn;
        Counters._drawsByClass[(int)AlloyClass.Glass] += drawn;
        return true;
    }

    /// <summary>Batch <paramref name="g"/>'s box: its one draw's own, or its sphere's before there is one.</summary>
    private static RustAlloyGlassPane VkGlassPane(int g)
    {
        int slot = _dSlot[_batch[g].Start];
        if (HasBox(in _oBox[slot])) return new RustAlloyGlassPane { Min = _oBox[slot].Min, Max = _oBox[slot].Max, Batch = g };
        var r = new Vector3(_dSph[slot].Radius);
        return new RustAlloyGlassPane { Min = _dSph[slot].Center - r, Max = _dSph[slot].Center + r, Batch = g };
    }

    /// <summary>The scene so far into the pass's copy, and its depth with the frame's <paramref name="first"/>, spliced into
    /// <paramref name="cl"/>; the room Rust asks for is made here. False when it was refused.</summary>
    private static bool VkGlassCopy(VkBackend vk, CommandList cl, VkGlassState s, VkColourState c, bool first)
    {
        var f = new RustAlloyGlassFrame { Hdr = c.Hdr.Value, Depth = c.Depth.Value, W = c.W, H = c.H, First = first ? (byte)1 : (byte)0 };
        RustAlloyGlassOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < WaterSnapRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            byte status = RustHost.cxrs_alloy_glass_record(vk.Handle, &f, &o);
            if (status == RustHost.PassRecorded)
            {
                cl.AppendRust(o.Bytes);
                (s.Col, s.Depth, s.Snap, s.W, s.H) = (new ImageId(o.Col), new ImageId(o.Depth), new SamplerId(o.Snap), c.W, c.H);
                return true;
            }
            // the colour with its mips, a third over, and the depth
            if (status != RustHost.PassNeedRoom || !vk.MakeRoom((long)c.W * c.H * 15, ref evictions, ref lastTry)) return false;
        }
        return false;
    }

    /// <summary>Off-device: Rust's mirrors, and the plan's order for a pane behind another.</summary>
    internal static void VkGlassSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkGlassSelfCheck");
        check.Expect(RustHost.cxrs_alloy_glass_abi_size(0) == (nuint)sizeof(RustAlloyGlassFrame)
                  && RustHost.cxrs_alloy_glass_abi_size(1) == (nuint)sizeof(RustAlloyGlassOut)
                  && RustHost.cxrs_alloy_glass_abi_size(2) == (nuint)sizeof(RustAlloyGlassPane), "the glass mirrors are Rust's sizes");
        // a camera at the origin down +Y; the farther pane is batch 7
        var vp = new Matrix4x4(1f, 0f, 0f, 0f, 0f, 0f, 0f, 1f, 0f, 1f, 0f, 0f, 0f, 0f, 1f, 0f);
        RustAlloyGlassPane* panes = stackalloc RustAlloyGlassPane[2]
        {
            new() { Min = new Vector3(-1f, 2f, -1f), Max = new Vector3(1f, 2f, 1f), Batch = 6 },
            new() { Min = new Vector3(-1f, 5f, -1f), Max = new Vector3(1f, 5f, 1f), Batch = 7 },
        };
        int* order = stackalloc int[2], ends = stackalloc int[RustHost.GlassMaxLayers];
        nuint two = RustHost.cxrs_alloy_glass_plan(panes, 2, &vp, 4, order, ends);
        check.Expect(two == 2 && order[0] == 7 && order[1] == 6 && ends[0] == 1 && ends[1] == 2, "a pane behind another is drawn first, in a layer of its own");
        nuint one = RustHost.cxrs_alloy_glass_plan(panes, 2, &vp, 1, order, ends);
        check.Expect(one == 1 && order[0] == 7 && order[1] == 6 && ends[0] == 2, "one layer keeps them far to near");
        log.Info(check.Ok ? "AlloyRenderer.VkGlassSelfCheck: passed" : "AlloyRenderer.VkGlassSelfCheck: FAILED");
    }
}
