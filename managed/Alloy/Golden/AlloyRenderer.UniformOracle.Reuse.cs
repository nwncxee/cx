using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What <see cref="UniformOracle"/> asks of a block a program keeps from one bind to the next: that it is the block a
/// program filled anew would get, whatever moved between the two. No row is recorded; the oracle is the same renderer in a
/// frame that has nothing to reuse.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One thing that moves between two binds of a pass, and which of the three programs' blocks it reaches.</summary>
    private sealed record OracleMove(string Name, Action Set, bool Lit, bool Unlit, bool Glow)
    {
        /// <summary>What has to stand before the first bind for the move to show.</summary>
        public Action? Before { get; init; }
        /// <summary>It reaches a content pair that reads the frame behind it, and is asked of that one too.</summary>
        public bool Behind { get; init; }
    }

    private static void OracleReuse(OracleRun r)
    {
        VkProg? lit = VkGet(r.Vk, ProgId.Lit), unlit = VkGet(r.Vk, ProgId.Fullbright), glow = VkGet(r.Vk, ProgId.GlowOcclude);
        r.To.Check.Expect(lit != null && unlit != null && glow != null, "the lit, the unlit and the glow occluder program build");
        VkProgramText[] pair = HostedFixture.Pair("cx_fixfbv", "cx_fixfbf", ContentStage.FixtureText);
        VkProg? behind = OracleHostedProg(r, "a pair that reads the frame behind it", pair[(int)ContentVariant.Forward], lit: true);
        if (lit == null || unlit == null || glow == null || behind == null) return;
        VkColourState s = _vkc;
        Matrix4x4 vp = r.Vp;
        float near = OracleNear, far = OracleFar;
        OracleMove[] moves =
        [
            new("the view", () => vp = r.Proj, true, true, true),
            new("the viewport", () => r.Rect[2] = OracleW / 2, true, false, true),
            new("the near plane", () => near = 0.9f, false, false, false),
            new("the far plane", () => far = 90f, false, false, false),
            new("the diagnostic view", () => Renderer.Viz.SetTransient(Renderer.Viz.V == 3 ? 4 : 3), true, true, false),
            new("a capture", () => _capturing = true, true, true, false),
            new("the mirror", () => _planar = true, true, false, false) { Before = () => _capturing = true },
            new("the mirror's plane", () => _mirrorZ = 4.5f, true, false, false),
            new("the light record", () => s.LightRec = !s.LightRec, true, false, false),
            new("the display blend", () => s.DisplayBlend = !s.DisplayBlend, true, true, false),
            new("the order-free pass", () => s.Oit = !s.Oit, true, true, false),
            new("the written G-buffer", () => s.GbufWritten = !s.GbufWritten, true, false, false),
            new("the movers' debt", () => s.MoverDebt = !s.MoverDebt, true, false, false) { Before = () => s.GbufWritten = true },
            new("the water's snapshot", () => _vkWater.Ready = !_vkWater.Ready, false, false, false) { Behind = true },
            new("the fog volume", () => FogVolume.UniformOracleMove(), true, true, false),
            new("the highlight's colour", () => _vkHl.TwinColour = new Vector4(0.1f, 0.3f, 0.6f, 0.4f), false, false, true),
            new("the light volume's place", () => _vkLightVol.FrameMap = new Vector4(0.5f, 0.25f, 0.125f, 1f), true, false, false),
            new("the light volume's lights", () => _vkLightVol.FrameLive++, true, false, false),
            new("another view's pass block", () => { int* v = stackalloc int[4]; (v[2], v[3]) = (64, 64); StagePass(v, 1f, 2f); }, false, false, false),
        ];
        foreach (OracleMove m in moves)
            foreach ((VkProg p, bool reached) in ((VkProg, bool)[])[(lit, m.Lit), (unlit, m.Unlit), (glow, m.Glow), (behind, m.Behind)])
            {
                using UniformPins pins = OraclePins(r, OracleStates[0]);
                pins.Hold(r.Rect[2], v => r.Rect[2] = v, OracleW);
                (vp, near, far) = (r.Vp, OracleNear, OracleFar);
                m.Before?.Invoke();
                VkArenaRewind();
                VkWorldBegin(WorldKindGbuf);
                (int at, byte[] was, _) = Bind(p);
                (int again, _, _) = Bind(p);
                r.To.Check.Expect(at >= 0 && again == at, $"{p.Label} keeps its block while nothing moves ({at}, {again})");
                m.Set();
                (_, byte[] now, byte[] pass) = Bind(p);
                VkArenaRewind();
                VkWorldBegin(WorldKindGbuf);
                (_, byte[] fresh, byte[] freshPass) = Bind(p);
                _vkWorld.Collecting = false;
                r.To.Check.Expect(now.AsSpan().SequenceEqual(fresh) && pass.AsSpan().SequenceEqual(freshPass),
                                  $"{m.Name} moves inside a pass: {p.Label}'s next bind reads what a program filled anew reads");
                r.To.Check.Expect(!reached || !now.AsSpan().SequenceEqual(was), $"{m.Name} reaches {p.Label}'s block");
            }
        OracleReuseAllocates(r, [lit, unlit, glow, behind]);

        (int At, byte[] Loose, byte[] Pass) Bind(VkProg p)
        {
            bool ok = VkStageProgram(p, in vp, r.Viewport, near, far, out int loose, out int pass);
            r.To.Check.Expect(ok, $"{p.Label} is staged");
            return !ok ? (-1, [], []) : (loose, s.ArenaBytes.Slice(loose, p.Block.Length).ToArray(), pass < 0 ? [] : s.ArenaBytes.Slice(pass, PassBytes).ToArray());
        }
    }

    /// <summary>Binds that reuse a block, refill it and stage it anew, over frames and passes, take nothing from the heap.</summary>
    private static void OracleReuseAllocates(OracleRun r, VkProg[] progs)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, _frameSeq);
        Matrix4x4 a = r.Vp, b = r.Proj;
        Frames(2);
        AllocMark before = AllocMark.Start();
        Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(took == 0, $"a world bind allocates nothing ({took} bytes over 8 frames)");
        _vkWorld.Collecting = false;
        VkArenaRewind();

        void Frames(int n)
        {
            for (int f = 0; f < n; f++)
            {
                _frameSeq++;
                VkArenaRewind();
                for (int pass = 0; pass < 3; pass++)
                {
                    VkWorldBegin(WorldKindGbuf);
                    foreach (VkProg p in progs)
                        for (int k = 0; k < 4; k++) VkStageProgram(p, k < 2 ? a : b, r.Viewport, OracleNear, OracleFar, out _, out _);
                }
            }
        }
    }

    /// <summary>A mover's place in the pre-solve positions is its draw's own, and the effects' fills take nothing from the
    /// heap.</summary>
    private static void OracleEffectReuse(OracleRun r, OracleEffectState e)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkArenaRewind();
        Matrix4x4 vp = r.Vp, prev = r.Proj;
        VkProg mover = e.Mover.Prog!;
        int one = VkMvStageLoose(mover, &vp, in prev, OracleW, OracleH, 640, 32), two = VkMvStageLoose(mover, &vp, in prev, OracleW, OracleH, 704, 16);
        LooseBlock.Member at = Array.Find(mover.Members, m => m.Name == "uDangly");
        r.To.Check.Expect(one >= 0 && two > one, "two swaying parts have a block each");
        if (one < 0 || two < 0) return;
        ReadOnlySpan<int> a = MemoryMarshal.Cast<byte, int>(_vkc.ArenaBytes.Slice(one + at.Offset, 8)), b = MemoryMarshal.Cast<byte, int>(_vkc.ArenaBytes.Slice(two + at.Offset, 8));
        r.To.Check.Expect(a.SequenceEqual([640, 32]) && b.SequenceEqual([704, 16]), "a swaying part's block says where it stood");

        Frames(2);
        AllocMark before = AllocMark.Start();
        Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(took == 0, $"the effects' blocks allocate nothing ({took} bytes over 8 frames)");
        VkArenaRewind();

        void Frames(int n)
        {
            Matrix4x4 m = r.Vp, v = r.View, p = r.Proj;
            StormLook look = StormLookNow(e.Storm, skyDomeDrew: true);
            for (int f = 0; f < n; f++)
            {
                VkArenaRewind();
                VkWorldBegin(WorldKindParticles);
                VkMvStageLoose(mover, &m, in prev, OracleW, OracleH, f, 32);
                VkStormDrawSky(e.Storm, in m, in p, 0, in look);
                VkStormDrawBolts(e.Storm, in v, in p, OracleW, OracleH, 9, in look);
                for (int g = 0; g < 4; g++) e.Part.Emissive[g] = g;
                VkPartBlocks(e.Part, &v, &p, _eyePos, 0, 4, false, false, true, r.Viewport, OracleNear, OracleFar);
                VkPartMotionBlock(e.Part, e.Part.Motion!, false, in prev, OracleW, OracleH);
                VkWxMotionDraw(e.Wx, 1, 0, OracleW, OracleH, &m, in prev);
                _vkWorld.Collecting = false;
            }
        }
    }
}
