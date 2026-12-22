using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The alpha-to-coverage layer (<see cref="PassId.CoverageOwned"/>) on Vulkan: <see cref="CoverageLayer"/>'s run --
/// the MSAA colour target fast-cleared to zero and only depth seeded from the scene, the <c>NWN_ALPHA_MODE 2</c> tail
/// drawn forward with hardware alpha-to-coverage, then a single resolve pass compositing covered samples over the lit
/// frame, marking partial pixels in the reactive mask, and writing back the half-covered depth -- scissored to the
/// tail's rect. The pair, both programs, their pipelines and the seed's and resolve's records are
/// <c>cx_alloy::cover</c>'s; this shim hands over the frame, the stages' text and the tail's batches.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>What the frame's tail needs of Rust's layer on one device.</summary>
    private sealed class VkCoverState
    {
        public VkBackend? Dev;
        /// <summary>The multisampled pair this frame's tail draws into.</summary>
        public ImageId Col, Dep;
        /// <summary>The count the layer's pipelines are made at (0: none); the tail's pipelines bake it.</summary>
        public int Samples;
        /// <summary>This frame's run: armed, and its viewport-space rectangle.</summary>
        public bool Armed;
        public int Rx, Ry, Rw, Rh;
    }

    private static VkCoverState _vkCover = new();

    private static VkCoverState VkCoverOn(VkBackend vk)
    {
        if (_vkCover.Dev != vk) _vkCover = new VkCoverState { Dev = vk };
        return _vkCover;
    }

    /// <summary>Drop compiled Vulkan coverage layer programs and pipelines on <paramref name="vk"/> while preserving MSAA targets.</summary>
    private static void VkCoverDropPrograms(VkBackend vk)
    {
        if (_vkCover.Dev != vk) return;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassCover);
        _vkCover.Samples = 0;
    }

    /// <summary>The knob's terms for arming or warming the layer at <paramref name="w"/> x <paramref name="h"/>.</summary>
    private static RustAlloyCoverArm VkCoverTerms(VkBackend vk, int w, int h) => new()
    {
        W = w, H = h, Requested = Renderer.A2c.V, Limit = (int)vk.Caps.MaxSamples,
        Knob = CoverageLayer.Armed ? (byte)1 : (byte)0,
    };

    /// <summary>Does the coverage tail wait for the layer this frame? GL's gate -- a tail, no capture, the layer armed --
    /// with the targets made at the render size. False leaves the tail in the cutout pass, cut.</summary>
    private static bool VkCoverArm(VkBackend vk, in Matrix4x4 vp, int* viewport, ExtenderLog log)
    {
        VkCoverState c = VkCoverOn(vk);
        c.Armed = false;
        if (!VkCoverReady(vk, viewport[2], viewport[3], _capturing, _gA2cStart < _gOpaqueEnd, log)) return false;
        Matrix4x4 m = vp;
        CoverageRect(&m, viewport, out c.Rx, out c.Ry, out c.Rw, out c.Rh);
        c.Rx -= viewport[0]; c.Ry -= viewport[1];
        c.Armed = c.Rw > 0 && c.Rh > 0;
        return true;
    }

    /// <summary>Rust's layer armed at <paramref name="w"/> x <paramref name="h"/> for a frame that is
    /// <paramref name="capturing"/> and <paramref name="hasTail"/>: the programs loaded and the pair made, room made for
    /// it as asked. True with the pair in <see cref="VkCoverState.Col"/> and <see cref="VkCoverState.Dep"/>.</summary>
    private static bool VkCoverReady(VkBackend vk, int w, int h, bool capturing, bool hasTail, ExtenderLog log)
    {
        VkCoverState c = VkCoverOn(vk);
        RustAlloyCoverArm a = VkCoverTerms(vk, w, h);
        a.Capturing = capturing ? (byte)1 : (byte)0;
        a.HasTail = hasTail ? (byte)1 : (byte)0;
        RustAlloyCoverOut r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            a.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_cover_arm(vk.Handle, &a, &r);
            if (r.Status == RustHost.PassNeedPrograms) VkCoverLoad(vk, r.Need, log);
            else if (r.Status != RustHost.PassNeedRoom
                     || !vk.MakeRoom((long)w * h * Math.Max(r.Samples, 1) * 12, ref evictions, ref lastTry)) break;
        }
        c.Samples = r.Samples;
        if (r.Status != RustHost.PassReady) return false;
        c.Col = new ImageId(r.Col);
        c.Dep = new ImageId(r.Dep);
        return true;
    }

    /// <summary>The stages Rust asked for, built and handed over: each slot ends loaded or refused, so the next call does
    /// not ask again. Cold: once per device and shader reload.</summary>
    private static void VkCoverLoad(VkBackend vk, byte need, ExtenderLog log)
    {
        if ((need & (1 << RustHost.CoverSlotSeed)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassCover, RustHost.CoverSlotSeed, VkCoverSource(RustHost.CoverSlotSeed), last: true, log);
        if ((need & (1 << RustHost.CoverSlotResolve)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassCover, RustHost.CoverSlotResolve, VkCoverSource(RustHost.CoverSlotResolve), last: true, log);
        vk.WakeLinkerIfQueued();
    }

    /// <summary>The coverage pass's program for <paramref name="slot"/>.</summary>
    private static PostChainVk.PostSource VkCoverSource(byte slot)
        => slot == RustHost.CoverSlotSeed ? new(PostChain.FullscreenVs, CoverageLayer.SeedFs, "a2c seed")
                                          : new(PostChain.FullscreenVs, CoverageLayer.ResolveFs, "a2c resolve");

    /// <summary>The run, after the deferred walk lit the frame: depth-only seed and coverage tail in one multisampled
    /// pass (colour target fast-cleared to zero), then one unified resolve pass for colour, reactive mask, and
    /// half-covered depth write-back. False when a record failed (the arena full).</summary>
    private static bool VkCoverPass(CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport, float near, float far,
                                    bool indirect)
    {
        VkCoverState c = _vkCover;
        if (!c.Armed) return true;
        int w = viewport[2], h = viewport[3];
        if (!VkCoverOpen(cl, s, w, h, out RustAlloyCoverFrame f, out int arena0)) return false;
        var b = new VkBound { Tex = -1 };
        var cover = new VkRange(false, true, false, false, VkTargets.Cover, false, VkDecalFold);
        // the tail gathers for Rust, which records its batches after the seed, inside the pass opened here
        VkWorldBegin(WorldKindCover);
        if (!VkIssue(ref b, _gA2cStart, _gOpaqueEnd, cover, vp, viewport, near, far, indirect))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        ReadOnlySpan<ColorAttachment> ms = [new(c.Col, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        var msDepth = new DepthAttachment(c.Dep, 0, 0, LoadOp.DontCare, StoreOp.Store, WorldDepth.Clear);
        if (!VkWorldRecord(s, arena0, ms, in msDepth, w, h, indirect, CullPassVk.PhaseColour, inside: true)) return false;
        VkFlushPass(cl, s.Side!, arena0, new RenderPassDesc(ms, msDepth), rust: _vkWorld.Bytes);
        return VkCoverClose(cl, s, ref f, w, h);
    }

    /// <summary>The run up to the pair's pass: an override's blocks and the scene depth's read into
    /// <paramref name="cl"/> with the frame's other reads, then the depth seed into the side list the pass flushes, its
    /// arena from <paramref name="arena0"/>.</summary>
    private static bool VkCoverOpen(CommandList cl, VkColourState s, int w, int h, out RustAlloyCoverFrame f, out int arena0)
    {
        VkCoverState c = _vkCover;
        VkBackend vk = c.Dev!;
        f = new RustAlloyCoverFrame
        {
            Depth = s.Depth.Value, Hdr = s.Hdr.Value, React = s.React.Value, Raw = s.Raw.Value,
            StandIn2D = VkStandIn2D.Value, StandIn3D = VkStandIn3D.Value, W = w, H = h,
            Rx = c.Rx, Ry = c.Ry, Rw = c.Rw, Rh = c.Rh, Seq = PostChainVk.Gen,
            A2cMask = Renderer.A2cMask.V ? (byte)1 : (byte)0,
        };
        arena0 = s.ArenaUsed;
        RustAlloyCoverOut r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (RustAlloyCoverFrame* pf = &f) RustHost.cxrs_alloy_cover_reads(vk.Handle, pf, &r);
            if (r.Status != RustHost.PassNeedRoom || !vk.MakeRoom(32 << 10, ref evictions, ref lastTry)) break;
        }
        if (r.Status != RustHost.PassRecorded) return false;
        cl.AppendRust(r.Bytes);
        VkHandOverReads(cl, s);
        CommandList side = s.Side!;
        side.Reset();
        fixed (RustAlloyCoverFrame* pf = &f)
            if (RustHost.cxrs_alloy_cover_seed(vk.Handle, pf, &r) != RustHost.PassRecorded) return false;
        side.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Effects, r.Binds);
        return true;
    }

    /// <summary>The run after the pair's pass: the resolve, a pass of its own over the scene colour, the reactive mask
    /// and the scene depth, which it writes like a world pass.</summary>
    private static bool VkCoverClose(CommandList cl, VkColourState s, ref RustAlloyCoverFrame f, int w, int h)
    {
        VkCoverState c = _vkCover;
        RustAlloyCoverOut r = default;
        fixed (RustAlloyCoverFrame* pf = &f)
            if (RustHost.cxrs_alloy_cover_resolve(c.Dev!.Handle, pf, &r) != RustHost.PassRecorded) return false;
        // the resolve's own pass writes the half-covered depth into the scene's, as VkFlushPass counts one
        s.Snapshot.Wrote();
        s.WorldPasses++;
        cl.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Effects, r.Binds);
        CoverageLayer.CountVk(c.Samples, (long)c.Rw * c.Rh, (long)w * h);
        return true;
    }

    /// <summary>Both pipelines built ahead under the hold, a stage per step within <paramref name="deadline"/>; a refusal
    /// leaves the frame one ordinary attempt.</summary>
    private static void VkWarmCoverage(VkBackend vk, ExtenderLog log, long deadline)
    {
        VkCoverState c = VkCoverOn(vk);
        RustAlloyCoverArm a = VkCoverTerms(vk, 0, 0);
        RustAlloyCoverOut r = default;
        for (int step = 0; step <= RustHost.CoverSlotResolve + 1; step++)
        {
            RustHost.cxrs_alloy_cover_warm(vk.Handle, &a, &r);
            if (r.Status != RustHost.PassNeedPrograms) break;
            VkCoverLoad(vk, (byte)(r.Need & -r.Need), log);
            if (Stopwatch.GetTimestamp() >= deadline) return;
        }
        c.Samples = r.Samples;
    }
}
