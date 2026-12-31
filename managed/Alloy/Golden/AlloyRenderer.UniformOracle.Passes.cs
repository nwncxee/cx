using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    // --- what a world pass is handed beside its blocks and binds: its order, its depth rules and its attachments

    /// <summary>The program, targets, blend and depth rule of a batch as it is handed over.</summary>
    private readonly record struct OracleBatch(VkProg Prog, VkTargets Targets, int Blend, DepthState Depth);

    /// <summary>The world passes <paramref name="run"/> flushes, each answered as recorded or, without <paramref name="recorded"/>, refused.</summary>
    private static List<RustAlloyWorldFrame> OracleFlushed(OracleRun r, bool recorded, Action run)
    {
        var frames = new List<RustAlloyWorldFrame>();
        r.Vk.Fake!.World = f => { frames.Add(f); return recorded; };
        try { run(); }
        finally { r.Vk.Fake.World = null; r.Cl.Reset(); }
        return frames;
    }

    /// <summary>Does the pass last gathered hold <paramref name="want"/>, in that order?</summary>
    private static bool OracleBatches(params OracleBatch[] want)
    {
        VkWorldState w = _vkWorld;
        if (w.NBatches != want.Length) return false;
        for (int i = 0; i < want.Length; i++)
        {
            ref RustAlloyWorldBatch b = ref w.Batches[i];
            if (w.Binds[b.Bind].Prog != want[i].Prog.Rust || b.Targets != (byte)want[i].Targets || b.Blend != want[i].Blend || b.Depth != want[i].Depth) return false;
        }
        return true;
    }

    /// <summary>The precipitation's passes: the fall and the drips, then the crowns over them, tested against the scene's depth
    /// and writing none; after the resolve the same draws under no depth target and no depth test.</summary>
    private static void OracleWeatherPass(OracleRun r, OracleEffectState e)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkWxState s = e.Wx;
        VkColourState c = _vkc;
        pins.Hold(_vkWx, v => _vkWx = v, s);
        // in the scene, whatever the settings pinned ask for; and nothing said of a pass no device draws
        pins.Hold(s.LateFailed, v => s.LateFailed = v, true);
        s.SaidPath = Weather.WxPath.Mesh;
        s.LateSaid = Weather.Site.AfterUpscale;
        VkArenaRewind();
        VkProg fall = s.MeshState!.Prog[0]!, crowns = s.Prog[VkSplashProg]!;
        var tested = new DepthState(Test: true, Write: false, CompareOp.GreaterEqual);
        var untested = new DepthState(Test: false, Write: false);

        bool ok = false;
        List<RustAlloyWorldFrame> f = OracleFlushed(r, true, () => ok = VkWeatherPass(r.Vk, r.Cl, c, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, true, r.Log));
        r.To.Check.Expect(ok && f.Count == 1 && f[0].Depth.Image == c.Depth && f[0].Depth.Load == LoadOp.Load, "the rain draws in one pass over the scene's depth");
        r.To.Check.Expect(OracleBatches(In(fall), In(fall), In(crowns)), "...the fall and the drips, then the crowns, tested against that depth and writing none");

        s.Late = true;
        s.LateFailed = false;
        ImageId into = OracleImage(r.Vk, "resolved frame");
        foreach (bool mesh in (bool[])[true, false])
        {
            s.Mesh = mesh;
            VkProg p = mesh ? fall : s.Prog[0]!;
            f = OracleFlushed(r, true, () => ok = VkWeatherLate(r.Vk, r.Cl, into, clear: false, OracleW, OracleH, OracleNear, OracleFar, r.Log));
            string path = mesh ? "by mesh" : "from the cull's records";
            r.To.Check.Expect(ok && f.Count == 1 && f[0].Depth.Image.IsNull && f[0].Colors[0].Image == into, $"the late rain {path} draws in one pass with no depth target");
            r.To.Check.Expect(OracleBatches(Late(p), Late(p), Late(crowns)), $"...the fall and the drips {path}, then the crowns, with no depth test");
        }
        s.Late = false;
        VkArenaRewind();

        OracleBatch In(VkProg p) => new(p, VkTargets.Particles, VkWxBlend, tested);
        OracleBatch Late(VkProg p) => new(p, VkTargets.WeatherLate, VkWxBlend, untested);
    }

    /// <summary>The grass's colour pass: the cards leave their depth, the blades write theirs, and the cards' fringe blends over
    /// the core; without the prepass the cards write their own depth.</summary>
    private static void OracleGrassPass(OracleRun r, VkGrassState g)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        var head = default(NativeBuffer<byte>);
        var info = default(NativeBuffer<byte>);
        head.Take(64);
        info.Take(EngineLayout.GrassInfoStride);
        try
        {
            var list = new EngineList((IntPtr)head.Pointer) { Items = (IntPtr)info.Pointer, Count = 1 };
            GrassField.UniformOracleSlot(pins, list, OracleTexA);
            var f = new GrassField.VkFrame(Patches: 1, Split: 1, Mats: 1, BladeNear: 4000, BladeFar: 9000, Slots: 1);
            pins.Hold(g.Prepass, v => g.Prepass = v, true);
            var writes = new DepthState(Test: true, Write: true, CompareOp.GreaterEqual);
            OracleBatch blades = new(g.Blades!, VkTargets.Forward, 0, writes), farther = new(g.BladesFar!, VkTargets.Forward, 0, writes);
            r.To.Check.Expect(Gather() && OracleBatches(new(g.CardDepth!, VkTargets.ForwardDepth, 0, new DepthState(Test: true, Write: true, CompareOp.Greater)), blades, farther,
                                                        new(g.Cards!, VkTargets.Forward, 2, writes with { Write = false })),
                              "the cards' prepass writes depth ahead of the blades, and their fringe blends over it");
            g.Prepass = false;
            r.To.Check.Expect(Gather() && OracleBatches(blades, farther, new(g.Cards!, VkTargets.Forward, 0, writes)), "cards with no prepass write their own depth");
            pins.Hold(g.BladesFar, v => g.BladesFar = v, null);
            r.To.Check.Expect(Gather() && OracleBatches(blades, blades, new(g.Cards!, VkTargets.Forward, 0, writes)), "with no stage of their own the far blades draw as the near ones do");
            OracleGrassSitsOut(r, g, f);

            bool Gather()
            {
                VkArenaRewind();
                VkWorldBegin(WorldKindGrass);
                Matrix4x4 vp = r.Vp;
                bool ok = VkGrassColour(g, in f, &vp, r.Viewport, OracleNear, OracleFar, true, true, default, default);
                _vkWorld.Collecting = false;
                return ok;
            }
        }
        finally { head.Free(); info.Free(); }
        VkArenaRewind();
    }

    /// <summary>An obstacle capture clears its target, one that draws nothing too, and is owed again when the device refuses it or
    /// the arena has no room for its block.</summary>
    private static void OracleObstaclePass(OracleRun r)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkFluidWaterState s = _vkFluid;
        VkColourState c = _vkc;
        VkProg? p = VkGet(r.Vk, ProgId.FluidObs);
        r.To.Check.Expect(p != null, "the obstacle program builds");
        if (p == null) return;
        (s.ObsOrderCount, s.ObsOrderOff, s.ObsOrderBase, s.ObsSlots) = ([6], [0], [0], OracleBuffer(r.Vk, "obstacle slots"));
        ImageId into = OracleImage(r.Vk, "obstacle depth");
        var clears = new DepthAttachment(into, 0, 0, LoadOp.Clear, StoreOp.Store, 0f);

        VkArenaRewind();
        r.To.Check.Expect(Capture([1], true) && _vkWorld.NBatches == 1, "a capture that was recorded is done");
        r.To.Check.Expect(Capture([], true) && _vkWorld.NBatches == 0, "...and so is one of nothing");
        r.To.Check.Expect(!Capture([1], false) && !Capture([], false), "a capture the device refused is owed again");
        VkArenaRewind();
        c.ArenaUsed = ArenaCap;
        r.To.Check.Expect(!Capture([1], true) && _vkWorld.NBatches == 0, "a capture the arena had no room for is owed again, though it was recorded");
        VkArenaRewind();

        bool Capture(int[] whole, bool recorded)
        {
            bool done = false;
            Matrix4x4 vp = r.Vp;
            List<RustAlloyWorldFrame> f = OracleFlushed(r, recorded, () => done = VkFluidObsDepth(r.Cl, s, c, p, in vp, r.Viewport, [0], whole, default, default, into));
            r.To.Check.Expect(f.Count == 1 && f[0].Depth == clears, "a capture clears its target to the far plane");
            return done;
        }
    }
}
