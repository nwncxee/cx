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
            new("a term of the lit stage alone, in a pass begun without a rewind",
                () => { Weather.WetDark.SetTransient(Weather.WetDark.V * 0.5f); VkWorldBegin(WorldKindGbuf); }, true, false, false),
            new("a term of every stage, in a pass begun without a rewind", () => { s.FrameNow = 13.25f; VkWorldBegin(WorldKindGbuf); }, true, true, false),
            new("the footprints' clock, in the next frame",
                () => { _frameSeq++; HeldInputs.S.TrackNow += 0.5f; VkArenaRewind(); VkWorldBegin(WorldKindGbuf); }, true, false, false),
            new("another view's pass block", () => { int* v = stackalloc int[4]; (v[2], v[3]) = (64, 64); StagePass(v, 1f, 2f); }, false, false, false),
        ];
        foreach (OracleMove m in moves)
            foreach ((VkProg p, bool reached) in ((VkProg, bool)[])[(lit, m.Lit), (unlit, m.Unlit), (glow, m.Glow), (behind, m.Behind)])
            {
                using UniformPins pins = OraclePins(r, OracleStates[0]);
                pins.Hold(r.Rect[2], v => r.Rect[2] = v, OracleW);
                pins.Hold(_frameSeq, v => _frameSeq = v, OracleFrame);
                (vp, near, far) = (r.Vp, OracleNear, OracleFar);
                m.Before?.Invoke();
                Anew();
                (int at, byte[] was, _) = Bind(p);
                (int again, _, _) = Bind(p);
                r.To.Check.Expect(at >= 0 && again == at, $"{p.Label} keeps its block while nothing moves ({at}, {again})");
                m.Set();
                (_, byte[] now, byte[] pass) = Bind(p);
                Anew();
                (_, byte[] fresh, byte[] freshPass) = Bind(p);
                _vkWorld.Collecting = false;
                r.To.Check.Expect(now.AsSpan().SequenceEqual(fresh) && pass.AsSpan().SequenceEqual(freshPass),
                                  $"{m.Name} moves inside a pass: {p.Label}'s next bind reads what a program filled anew reads");
                r.To.Check.Expect(!reached || !now.AsSpan().SequenceEqual(was), $"{m.Name} reaches {p.Label}'s block");
            }
        OracleReuseAllocates(r, [lit, unlit, glow, behind]);
        OracleWaterReuse(r);

        // a pass with nothing kept from the one before it: neither a block nor the terms read for one
        void Anew()
        {
            VkArenaRewind();
            s.Terms.Valid = false;
            s.Terms.Tracks.Frame = -1;
            VkWorldBegin(WorldKindGbuf);
        }
        (int At, byte[] Loose, byte[] Pass) Bind(VkProg p)
        {
            bool ok = VkStageProgram(p, in vp, r.Viewport, near, far, out int loose, out int pass);
            r.To.Check.Expect(ok, $"{p.Label} is staged");
            return !ok ? (-1, [], []) : (loose, s.ArenaBytes.Slice(loose, p.BlockBytes).ToArray(), pass < 0 ? [] : s.ArenaBytes.Slice(pass, PassBytes).ToArray());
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

    /// <summary>The stock water keeps its block while its terms stand, the obstacle captures draw every run they are handed, and
    /// neither they nor the fluid's draws take anything from the heap.</summary>
    private static void OracleWaterReuse(OracleRun r)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkArenaRewind();
        VkColourState c = _vkc;
        Matrix4x4 vp = r.Vp;
        r.To.Check.Expect(VkFluidWaterProgramEnsure(r.Vk, r.Log), "the fluid water program builds");
        if (VkGet(r.Vk, ProgId.Water) is not { } stock || VkGet(r.Vk, ProgId.FluidObs) is not { } solid || _vkFluid.WaterProg is not { } fluid) return;
        int Bind() => VkStageProgram(stock, in vp, r.Viewport, OracleNear, OracleFar, out int at, out _) ? at : -1;
        int first = Bind();
        r.To.Check.Expect(first >= 0 && Bind() == first, "a water bind keeps its block while nothing moves");
        _vkWater.EnvLive = !_vkWater.EnvLive;
        int moved = Bind();
        r.To.Check.Expect(moved > first && Bind() == moved, "...and takes a new one when the environment goes");
        _vkWater.EnvLive = !_vkWater.EnvLive;

        VkFluidWaterState s = _vkFluid;
        (s.ObsOrderCount, s.ObsOrderOff, s.ObsOrderBase, s.ObsSlots) = ([6, 9, 12, 3], [0, 12, 30, 54], [0, 4, 8, 12], OracleBuffer(r.Vk, "obstacle slots"));
        ImageId into = OracleImage(r.Vk, "obstacle depth");
        Capture([2, 1], [1, 0]);
        VkWorldState w = _vkWorld;
        r.To.Check.Expect(w.Kind == WorldKindFluidObstacles && w.NBinds == 1 && w.NBatches == 3 && w.Slots == s.ObsSlots && w.Counts == s.ObsOrderCount
                          && Is(0, 0, 0, 2, -1f) && Is(1, 1, 2, 1, -1f) && Is(2, 0, 3, 1, AlloyClasses.Discard((int)AlloyClass.Cutout)),
                          "a capture draws each format's run, the cut ones after the whole and at their own cut");
        Capture([], []);
        r.To.Check.Expect(w.NBinds == 0 && w.NBatches == 0, "a capture of nothing binds nothing: it clears");

        FluidDraw[] draws = [new() { Count = 6, Tex = OracleTexA }, new() { First = 6, Count = 6, Tex = OracleTexB, Flow = UniformPins.Vec4(1) }];
        Frames(2);
        AllocMark before = AllocMark.Start();
        Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(took == 0, $"the water's binds allocate nothing ({took} bytes over 8 frames)");
        VkArenaRewind();

        void Capture(ReadOnlySpan<int> whole, ReadOnlySpan<int> cut)
        {
            VkFluidObsDepth(r.Cl, s, c, solid, in vp, r.Viewport, [0, 2], whole, [3, 4], cut, into);
            r.Cl.Reset();
        }
        bool Is(int k, int fmt, int start, int len, float cut)
        {
            ref RustAlloyWorldBatch b = ref w.Batches[k];
            return b.Bind == 0 && b.Layout == c.Layouts[fmt] && b.Start == start && b.Len == len && b.Push.AlphaCut == cut && b.Sorted == 1
                && b.Targets == (byte)VkTargets.OitDepth && b.Raster == new RasterState(CullMode.None) && b.Depth == new DepthState(true, true, WorldDepth.NearerOrEqual);
        }
        void Frames(int n)
        {
            for (int f = 0; f < n; f++)
            {
                VkArenaRewind();
                Bind();
                Capture([2, 1], [1, 0]);
                VkFluidWaterDraws(r.Cl, c, s, fluid, in vp, r.Viewport, OracleNear, OracleFar, draws, falls: f % 2 != 0);
                r.Cl.Reset();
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
        int one = VkMvStageLoose(mover, in vp, in prev, default, OracleW, OracleH, 640, 32),
            two = VkMvStageLoose(mover, in vp, in prev, default, OracleW, OracleH, 704, 16);
        LooseMember at = Array.Find(VkMembers(mover), m => m.Name == "uDangly");
        r.To.Check.Expect(one >= 0 && two > one, "two swaying parts have a block each");
        if (one < 0 || two < 0) return;
        ReadOnlySpan<int> a = MemoryMarshal.Cast<byte, int>(_vkc.ArenaBytes.Slice(one + at.Offset, 8)), b = MemoryMarshal.Cast<byte, int>(_vkc.ArenaBytes.Slice(two + at.Offset, 8));
        r.To.Check.Expect(a.SequenceEqual([640, 32]) && b.SequenceEqual([704, 16]), "a swaying part's block says where it stood");

        // the recorded rows walk the mesh path with a field that has not fallen: what it fell, and how many it walks, are each draw's own
        VkProg mesh = e.Wx.MeshState!.Prog[0]!;
        VkWorldBegin(WorldKindWeather);
        float stepWas = e.Wx.Step;
        e.Wx.Step = 0.04f;
        bool drew = VkWxMeshDraw(e.Wx, 0, 1, 777, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, true, false);
        e.Wx.Step = 0.07f;
        drew &= VkWxMeshDraw(e.Wx, 0, 3, 333, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, true, false);
        e.Wx.Step = stepWas;
        r.To.Check.Expect(drew && _vkWorld.NBinds == 2 && Of("uFallStep", 0) == BitConverter.SingleToInt32Bits(0.04f) && Of("uFallStep", 1) == BitConverter.SingleToInt32Bits(0.07f)
                          && Of("uCount", 0) == 777 && Of("uCount", 1) == 333, "a mesh draw's block says how far its field fell and how much of it to walk");
        r.To.Check.Expect(_vkWorld.Batches[0].Len == 25 && _vkWorld.Batches[1].Len == 11, "a task workgroup walks 32 lattice points");
        _vkWorld.Collecting = false;

        int Of(string name, int bind)
            => MemoryMarshal.Read<int>(_vkc.ArenaBytes.Slice(_vkWorld.Binds[bind].LooseAt + Array.Find(VkMembers(mesh), m => m.Name == name).Offset, 4));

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
            BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
            ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
            RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
            for (int f = 0; f < n; f++)
            {
                VkArenaRewind();
                VkWorldBegin(WorldKindParticles);
                VkMvStageLoose(mover, in m, in prev, default, OracleW, OracleH, f, 32);
                VkStormDrawSky(e.Storm, in m, in p, 0, in look);
                VkStormDrawBolts(e.Storm, in v, in p, OracleW, OracleH, 9, in look);
                for (int g = 0; g < 4; g++) e.Part.Emissive[g] = g;
                VkPartBlocks(e.Part, &v, &p, _eyePos, 0, 4, false, false, true, r.Viewport, OracleNear, OracleFar);
                VkPartMotionBlock(e.Part, e.Part.Motion!, false, in prev, OracleW, OracleH);
                VkWxMotionDraw(e.Wx, 1, 0, OracleW, OracleH, &m, in prev);
                VkWxDraw(e.Wx, 0, 1, 0, v, p, r.Viewport, OracleNear, OracleFar, true, false);
                VkWxMeshDraw(e.Wx, 1, 2, 777, v, p, r.Viewport, OracleNear, OracleFar, true, false);
                VkSplashPre(r.Vk, r.Cl, e.Wx, _vkc, v, p, r.Viewport, OracleNear, OracleFar, true, r.Log, out int crowns, out _);
                VkSplashDraw(e.Wx, _vkc, v, p, r.Viewport, OracleNear, OracleFar, true, false, crowns, true);
                VkDispatchFrame(in e.Wx.Cull!.Reads, default, out RustAlloyDispatchFrame frame);
                RustAlloyFogBindSet to = set;
                VkWxCullStage(e.Wx, in frame, 1, 4096, 0, 0.04f, v, p, r.Viewport, OracleNear, OracleFar, true, default, &to, out _);
                e.Surf.NSteps = 0;
                VkWxStep(r.Cl, e.Surf, RustHost.WxSlotSnowDown, e.Surf.SnowDn!, Weather.SnowDown(512), e.Surf.Esm1, e.Surf.CoverDepth, 512, 512);
                r.Cl.Reset();
                _vkWorld.Collecting = false;
            }
        }
    }
}
