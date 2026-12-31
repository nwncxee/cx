using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    // --- the grass, the fluid water and the lightmap bake

    private static void OracleSurfaces(OracleRun r)
    {
        VkBackend vk = r.Vk;
        var g = new VkGrassState { Dev = vk, Mats = OracleBuffer(vk, "grass materials"), Out = OracleBuffer(vk, "grass records"), Tufts = OracleBuffer(vk, "grass tufts"), Patches = OracleBuffer(vk, "grass patches"), Ground = OracleImage(vk, "grass ground") };
        bool grass = VkGrassEnsure(vk, g, r.Log) && g.Blades != null && g.BladesFar != null && g.CardDepth != null && g.BladeDepth != null && g.CardMotion != null && g.BladeMotion != null;
        r.To.Check.Expect(grass, "the grass programs build");
        if (grass)
        {
            OracleDispatchPlan(r, "grass scatter", g.Scatter!);
            OracleDispatchPlan(r, "grass tufts", g.Tuft!);
            foreach ((string name, VkProg? p) in ((string, VkProg?)[])
                     [("grass cards", g.Cards), ("grass blades", g.Blades), ("grass blades far", g.BladesFar), ("grass card depth", g.CardDepth), ("grass blade depth", g.BladeDepth), ("grass card motion", g.CardMotion), ("grass blade motion", g.BladeMotion)])
                OraclePlan(r, name, p!);
        }
        var solver = new Dictionary<ProgOwned, VkDefStage>();
        for (ProgOwned slot = ProgOwned.MoverApply; slot <= ProgOwned.Bob; slot++)
            if (slot != ProgOwned.MoverApply && OracleDispatch(r, $"fluid {slot}", () => VkDefOwned(vk, slot)) is { } st) solver[slot] = st;
        var lm = new VkLmState { Dev = vk, Bake = VkGet(vk, ProgEffect.LightmapBake), Enc = VkDefLoaded(vk, RustHost.PassLightmap, RustHost.LightmapSlotEncoder) };
        r.To.Check.Expect(lm.Bake != null && lm.Enc != null, "the lightmap's bake and encoder build");
        if (lm.Bake != null && lm.Enc != null)
        {
            VkLmEncoderBinds(lm);
            OraclePlan(r, "lightmap bake", lm.Bake);
            r.To.Say("plan", "lightmap encoder", string.Create(CultureInfo.InvariantCulture, $"u {lm.EncUbo:x}; t {lm.EncTex:x}; i {lm.EncImg:x}"));
        }

        foreach (OracleState st in OracleStates)
        {
            if (st.Capturing) continue;
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            if (grass) OracleGrass(r, st, g);
            OracleFluidWater(r, st, solver);
            if (lm.Bake != null && lm.Enc != null) OracleLightmap(r, st, lm);
        }
        OracleFluidAsked(r);
        OracleObstaclePass(r);
        if (grass) OracleGrassPass(r, g);
        if (grass) OracleGrassFrame(r, g);
        if (grass && lm.Bake != null && lm.Enc != null) OracleGrassAllocates(r, g, lm);
    }

    /// <summary>The dither's phase, which no row holds (a stack that draws is a game's): the frame's while the temporal pass
    /// reconstructs from it, still in a cascade, which is held across frames, and for a stack that does not draw.</summary>
    private static void OracleGrassFrame(OracleRun r, VkGrassState g)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(false, PostStack.StockGettersFixture, true);
        pins.Hold(Post.Stack.V, Post.Stack.SetTransient, true);
        pins.Hold(Post.Aa.V, Post.Aa.SetTransient, Post.AaFsr);
        pins.Hold(Post.Scale.V, Post.Scale.SetTransient, 1.5f);   // past 1 the temporal pass reconstructs, not FSR
        VkArenaRewind();
        r.To.Check.Expect(PostChain.TaaOn, "the temporal pass is on");
        foreach ((GrassDraw kind, VkProg p, int want) in ((GrassDraw, VkProg, int)[])
                 [(GrassDraw.Colour, g.Cards!, OracleFrame & 63), (GrassDraw.Prepass, g.CardDepth!, OracleFrame & 63), (GrassDraw.Cast, g.CardDepth!, 0), (GrassDraw.Motion, g.CardMotion!, OracleFrame & 63)])
            r.To.Check.Expect(Frame(kind, p) == want, $"the grass's {kind} dithers by phase {want} ({Frame(kind, p)})");
        Post.Stack.SetTransient(false);
        r.To.Check.Expect(Frame(GrassDraw.Colour, g.Cards!) == 0, "...and holds still under a stack that does not draw");
        VkArenaRewind();
        OracleGrassSlots(r, g);

        int Frame(GrassDraw kind, VkProg p)
        {
            Matrix4x4 now = r.Vp, was = UniformPins.Mat(3);
            var d = new VkGrassView(kind, &now, kind == GrassDraw.Motion ? &was : null, r.Viewport, OracleNear, OracleFar, true, true, soft: true);
            RustAlloyGrassTerms t = VkGrassTerms(in d, true, out RustAlloyFeatTerms f);
            int at = VkEffect(p, in t, &f);
            return at < 0 ? -1 : MemoryMarshal.Read<int>(_vkc.ArenaBytes.Slice(at + Array.Find(VkMembers(p), m => m.Name == "uFrame").Offset, 4));
        }
    }

    /// <summary>Two card slots of one pass have each their own colours, atlas and commands, in the slots' order, over one set of
    /// shared terms.</summary>
    private static void OracleGrassSlots(OracleRun r, VkGrassState g)
    {
        VkWorldState w = _vkWorld;
        Matrix4x4 now = r.Vp;
        var d = new VkGrassView(GrassDraw.Colour, &now, null, r.Viewport, OracleNear, OracleFar, true, true, soft: false);
        (g.Slot[0], g.Tid[0], g.Matter[0]) = (2, OracleTexA, new GrassMatter(new(0.1f, 0.2f, 0.3f), new(0.4f, 0.5f, 0.6f)));
        (g.Slot[1], g.Tid[1], g.Matter[1]) = (5, OracleTexB, new GrassMatter(new(0.7f, 0.8f, 0.9f), new(1.1f, 1.2f, 1.3f)));
        int from = _vkc.ArenaUsed;
        VkWorldBegin(WorldKindParticles);
        VkProg p = g.Cards!;
        bool ok = VkGrassBinds(g, p, 2, in d, true, VkTargets.Forward, -1, default, default, default);
        r.To.Check.Expect(ok && w.NBinds == 2 && w.NBatches == 2, "two card slots are two draws of their own binds");
        if (ok && w.NBinds == 2)
        {
            ReadOnlySpan<byte> a = _vkc.ArenaBytes.Slice(w.Binds[0].LooseAt, p.BlockBytes), b = _vkc.ArenaBytes.Slice(w.Binds[1].LooseAt, p.BlockBytes);
            int dif = Array.Find(VkMembers(p), m => m.Name == "uMatDiffuse").Offset, amb = Array.Find(VkMembers(p), m => m.Name == "uMatAmbient").Offset, lod = Array.Find(VkMembers(p), m => m.Name == "uLod").Offset;
            r.To.Check.Expect(MemoryMarshal.Read<Vector3>(a[dif..]) == g.Matter[0].Diffuse && MemoryMarshal.Read<Vector3>(a[amb..]) == g.Matter[0].Ambient
                              && MemoryMarshal.Read<Vector3>(b[dif..]) == g.Matter[1].Diffuse && MemoryMarshal.Read<Vector3>(b[amb..]) == g.Matter[1].Ambient,
                              "each card slot is lit by its own material");
            r.To.Check.Expect(MemoryMarshal.Read<Vector4>(a[lod..]) != default && a.Slice(lod, 16).SequenceEqual(b.Slice(lod, 16)), "the slots of a pass share its terms");
        }
        VkWorldAbandon(from);
        VkArenaRewind();
    }

    /// <summary>The grass's draws and dispatches, and the lightmap's steps, take nothing from the heap.</summary>
    private static void OracleGrassAllocates(OracleRun r, VkGrassState g, VkLmState lm)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_vkLm, v => _vkLm = v, lm);
        ImageId cubes = OracleImage(r.Vk, "lightmap cube");
        Frames(2);
        AllocMark before = AllocMark.Start();
        int sat = Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(sat == 0 && took == 0, $"the grass and the bake allocate nothing ({took} bytes over 8 frames, {sat} sat out)");
        VkArenaRewind();

        int Frames(int n)
        {
            int sat = 0;
            BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
            ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
            Matrix4x4 now = r.Vp, was = UniformPins.Mat(3);
            RustAlloyLightmapView view = default;
            for (int f = 0; f < n; f++)
            {
                VkArenaRewind();
                RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
                VkDispatchFrame(in g.Scatter!.Reads, _vkc.Slots, out RustAlloyDispatchFrame frame);
                RustAlloyGrassScatterTerms t = GrassField.VkScatterTerms(in now);
                if (!VkGrassScatter(g, in frame, ref t, f & 1, &set, out _)) sat++;
                VkDispatchFrame(in g.Tuft!.Reads, _vkc.Slots, out frame);
                var seen = new VkGrassView(GrassDraw.Colour, &now, null, r.Viewport, OracleNear, OracleFar, true, true, soft: false);
                set = new VkSetRoom(ub, sb, tb, ib)[0];
                if (!VkGrassTuft(g, in seen, in frame, default, &set, out _)) sat++;
                VkWorldBegin(WorldKindParticles);
                (g.Slot[0], g.Tid[0], g.Slot[1], g.Tid[1]) = (0, OracleTexA, 1, OracleTexB);
                var d = new VkGrassView(GrassDraw.Colour, &now, null, r.Viewport, OracleNear, OracleFar, true, true, soft: false);
                if (!VkGrassBinds(g, g.Cards!, 2, in d, true, VkTargets.Forward, -1, default, default, default)) sat++;
                if (!VkGrassBinds(g, g.Blades!, 2, in d, false, VkTargets.Forward, -1, default, default, default)) sat++;
                var m = new VkGrassView(GrassDraw.Motion, &now, &was, r.Viewport, OracleNear, OracleFar, true, true, soft: false);
                if (!VkGrassBinds(g, g.CardMotion!, 1, in m, true, VkTargets.Velocity, -1, default, default, default)) sat++;
                _vkWorld.Collecting = false;
                // the device records nothing, so neither answers that it was baked
                VkLmBake(r.Cl, ref view, 2, new Vector4(12f, 14f, 3f, 9f), new Vector3(0.9f, 0.8f, 0.6f), 5, cubes, 512, 640, default);
                VkLmEncode(r.Cl, ref view, 3, 16, 32, 64, 48, 640);
                r.Cl.Reset();
            }
            return sat;
        }
    }

    /// <summary>With the player's own switch off, a material that asks turns its water into the fluid: the surface and the
    /// frame's resources as under the switch. With none asking, the frame has no fluid to read.</summary>
    private static void OracleFluidAsked(OracleRun r)
    {
        foreach (bool asked in (bool[])[true, false])
        {
            OracleState st = OracleStates[0] with { Name = asked ? "asked for" : "not asked for" };
            using UniformPins pins = OraclePins(r, st);
            FluidWater.UniformOracleAsk(pins, asked);
            VkArenaRewind();
            r.To.Check.Expect(FluidWater.Active == asked, $"the simulation runs only for the material that asks ({asked})");
            // the world drew before the water: a pass given up here must not take the frame's own block with it
            StagePass(r.Viewport, OracleNear, OracleFar);
            r.To.Check.Expect(VkArenaPass() >= 0, "the frame's pass block is staged");
            if (asked) OracleFluidSurface(r, st);
            r.Cl.TakePending();
            VkArenaRewind();
            OracleFrameBinds(r, st.Name);
        }
    }

    private static void OracleGrass(OracleRun r, OracleState st, VkGrassState g)
    {
        VkColourState c = _vkc;
        Matrix4x4 vp = r.Vp, prev = UniformPins.Mat(3);
        ReadOnlySpan<BufferBinding> records = [new(SsboSlots.GrassMats, g.Mats), new(SsboSlots.GrassInst, g.Out), new(SsboSlots.GrassTuft, g.Tufts)];
        BufferBinding[] storage = records.ToArray();
        ImageBinding[] own = [new(TextureSlots.GrassPush, g.Push, g.Clamp), new(TextureSlots.GrassGround, st.Full ? g.Ground : c.Tex2D, g.Clamp), new(TextureSlots.GrassTerrain, c.Tex2D, g.Clamp)];
        foreach ((string name, bool cards, GrassDraw kind, VkProg? prog) in ((string, bool, GrassDraw, VkProg?)[])
                 [("cards", true, GrassDraw.Colour, g.Cards), ("blades", false, GrassDraw.Colour, g.Blades), ("card prepass", true, GrassDraw.Prepass, g.CardDepth),
                  ("card shadows", true, GrassDraw.Cast, g.CardDepth), ("blade shadows", false, GrassDraw.Cast, g.BladeDepth),
                  ("card motion", true, GrassDraw.Motion, g.CardMotion), ("blade motion", false, GrassDraw.Motion, g.BladeMotion)])
            foreach (bool far in cards || kind == GrassDraw.Motion ? (bool[])[false] : [false, true])
                OracleGathered(r, $"grass {name}{(far ? " far" : "")}, {st.Name}", far && kind == GrassDraw.Colour ? g.BladesFar! : prog!, () =>
                {
                    Matrix4x4 now = vp, was = prev;
                    var d = new VkGrassView(kind, &now, kind == GrassDraw.Motion ? &was : null, r.Viewport, OracleNear, OracleFar, st.Full, st.Full, soft: st.Full);
                    (g.Slot[0], g.Tid[0], g.Matter[0]) = (far ? 1 : 0, OracleTexA, new GrassMatter(UniformPins.Vec(3), UniformPins.Vec(4)));
                    Span<ImageBinding> cast = stackalloc ImageBinding[CastOwnMax];
                    VkGrassBinds(g, prog!, 1, in d, cards, VkTargets.Forward, -1, default, kind == GrassDraw.Cast ? cast[..VkGrassCastOwn(prog!, g, c, cast)] : own, storage);
                });
        {
            string name = $"grass tufts, {st.Name}";
            BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
            ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
            RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
            RustAlloyFogBindSet* ps = &set;
            VkDispatchFrame(in g.Tuft!.Reads, c.Slots, out RustAlloyDispatchFrame frame);
            RustAlloyStaged at = default;
            r.To.Taps(name, () =>
            {
                Matrix4x4 now = vp;
                var d = new VkGrassView(GrassDraw.Colour, &now, null, r.Viewport, OracleNear, OracleFar, st.Full, st.Full, soft: st.Full);
                r.To.Check.Expect(VkGrassTuft(g, in d, in frame, [own[0], own[2]], ps, out at), $"{name} fits the arena");
            });
            r.Loose = at.Loose;
            r.LooseLen = g.Tuft.BlockBytes;
            r.To.Say("bind", name, OracleBinds(r, set.UniformsFilled, set.StorageFilled, set.SampledFilled, set.ImagesFilled));
        }
        foreach (int clamp in (int[])[0, 3])
        {
            string name = $"grass scatter{(clamp > 0 ? " clamp" : "")}, {st.Name}";
            RustAlloyGrassScatterTerms t = GrassField.VkScatterTerms(WorldDepth.Unfold(vp));
            BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
            ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
            RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
            RustAlloyFogBindSet* ps = &set;
            VkDispatchFrame(in g.Scatter!.Reads, c.Slots, out RustAlloyDispatchFrame frame);
            RustAlloyStaged at = default;
            r.To.Taps(name, () => r.To.Check.Expect(VkGrassScatter(g, in frame, ref t, clamp, ps, out at), $"{name} fits the arena"));
            r.Loose = at.Loose;
            r.LooseLen = g.Scatter.BlockBytes;
            r.To.Say("bind", name, OracleBinds(r, set.UniformsFilled, set.StorageFilled, set.SampledFilled, set.ImagesFilled));
        }
    }

    /// <summary>The water's draws under differing flows, the splashes, the lens, and every solver dispatch's set as the solver
    /// makes it.</summary>
    private static void OracleFluidWater(OracleRun r, OracleState st, Dictionary<ProgOwned, VkDefStage> solver)
    {
        VkFluidWaterState s = _vkFluid;
        VkColourState c = _vkc;
        VkBackend vk = r.Vk;
        Matrix4x4 vp = r.Vp, view = r.View;
        if (st.Full)
            (s.PartsBuf, s.CmdBuf, s.BobInBuf, s.BobDevBuf, s.WallSlice, s.SolidDep) =
                (OracleBuffer(vk, "fluid parts"), OracleBuffer(vk, "fluid commands"), OracleBuffer(vk, "fluid bobs"), OracleBuffer(vk, "fluid bobs answered"), OracleImage(vk, "fluid wall slice"), OracleImage(vk, "fluid solid depth"));
        OracleFluidSurface(r, st);
        r.Cl.TakePending();
        if (st.Full)
        {
            r.To.Check.Expect(VkFluidSplashEnsure(vk, s, r.Log) && solver.TryGetValue(ProgOwned.Particles, out s.PartCs), "the fluid splashes build");
            r.To.Taps($"fluid splashes, {st.Name}", () => VkFluidSplashPass(vk, r.Cl, c, in vp, in view, r.Viewport, OracleNear, OracleFar, r.Log));
            r.Cl.TakePending();
            var fly = new VkSpillState { Vp = vp, View = view, Since = 0.016f };
            r.To.Check.Expect(VkSpillMovesEnsure(vk, fly, r.Log), "the parcels' velocity builds");
            r.To.Taps($"spill velocity, {st.Name}", () => VkSpillMovesBlock(fly, UniformPins.Mat(3), r.Viewport, OracleNear, OracleFar));
            VkProgFree(vk, fly.Moves);
        }
        r.To.Check.Expect(VkFluidUnderwaterEnsure(vk, s, r.Log) && VkFluidCamBasis(in view, out Vector3 right, out Vector3 up) && OracleLens(r, st, s, c, right, up), "the lens is filled");

        ImageId a = OracleImage(vk, "fluid reads"), b = OracleImage(vk, "fluid writes 0"), b1 = OracleImage(vk, "fluid writes 1"), b2 = OracleImage(vk, "fluid writes 2"), b3 = OracleImage(vk, "fluid writes 3");
        foreach ((ProgOwned slot, VkDefStage cs) in solver)
            OracleSet(r, $"fluid {slot}, {st.Name}", cl =>
            {
                switch (slot)
                {
                    case ProgOwned.FftPack: VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, b1, b2, b3); break;
                    case ProgOwned.NsDivergence: VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, b1, readVel: a, readPres: OracleImage(vk, "fluid pressure")); break;
                    case ProgOwned.NsAdvect: VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, readVel: a); break;
                    case ProgOwned.NsSor or ProgOwned.NsProject:
                        VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, readVel: slot == ProgOwned.NsProject ? a : default, readDiv: OracleImage(vk, "fluid divergence"), readPres: OracleImage(vk, "fluid pressure"));
                        break;
                    case ProgOwned.ObsDiffuse or ProgOwned.ObsApply or ProgOwned.FlowIter or ProgOwned.FlowGrad: VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, readFlow: a); break;
                    case ProgOwned.GroundWet: VkFluidBindCompute(cl, cs, s, c, 512, 1024, a, b, readWet: OracleImage(vk, "fluid wetness")); break;
                    case ProgOwned.FftSpec or ProgOwned.FftH or ProgOwned.FftV or ProgOwned.FftInit or ProgOwned.Obstacle: VkFluidBindCompute(cl, cs, s, c, 512, 1024, default, b, b1); break;
                    default: VkFluidBindCompute(cl, cs, s, c, 512, 1024, a, b); break;
                }
            });
    }

    /// <summary>The water's own draws, and its falls'.</summary>
    private static void OracleFluidSurface(OracleRun r, OracleState st)
    {
        VkFluidWaterState s = _vkFluid;
        VkColourState c = _vkc;
        VkBackend vk = r.Vk;
        Matrix4x4 vp = r.Vp;
        r.To.Check.Expect(VkFluidWaterProgramEnsure(vk, r.Log), "the fluid water program builds");
        var flowMap = new ImageBinding(TextureSlots.FluidFlowMap, OracleImage(vk, "flow map"), OracleSampler(vk, "flow map"));
        FluidDraw[] draws =
        [
            new() { Count = 6, Tex = OracleTexA, Tune = new(1f, 1f, 0f, 0f), Matter = FluidWater.WaterMatter },
            new() { First = 6, Count = 6, Tex = OracleTexB, Flow = UniformPins.Vec4(1), Tune = UniformPins.Vec4(2), Matter = UniformPins.Vec4(3), FlowMap = flowMap },
            new() { First = 12, Count = 3, Tex = OracleTexB, Flow = UniformPins.Vec4(1), Tune = UniformPins.Vec4(2), Matter = UniformPins.Vec4(3), FlowMap = flowMap },
            new() { First = 15, Count = 3, Tex = OracleTexParked, Tune = new(1f, 1f, 0f, 0f), Matter = FluidWater.WaterMatter },
        ];
        foreach (bool falls in (bool[])[false, true])
            OracleGathered(r, $"fluid {(falls ? "falls" : "water")}, {st.Name}", s.WaterProg!, () => VkFluidWaterDraws(r.Cl, c, s, s.WaterProg!, in vp, r.Viewport, OracleNear, OracleFar, draws, falls));
    }

    private static bool OracleLens(OracleRun r, OracleState st, VkFluidWaterState s, VkColourState c, Vector3 right, Vector3 up)
    {
        using var pin = new UniformPins();
        pin.Hold(c.MainInvVp, v => c.MainInvVp = v, UniformPins.Mat(5));
        int at = -1;
        r.To.Taps($"fluid lens, {st.Name}", () => at = VkFluidLensBlock(s.UnderProg!, c, right, up, r.Viewport, OracleNear, OracleFar));
        return at >= 0;
    }

    /// <summary>The lightmap's coverage and light steps and its encoder, each up to the recording the device would have made.</summary>
    private static void OracleLightmap(OracleRun r, OracleState st, VkLmState lm)
    {
        using var pin = new UniformPins();
        pin.Hold(_vkLm, v => _vkLm = v, lm);
        RustAlloyLightmapView view = default;
        ImageId cubes = OracleImage(r.Vk, "lightmap cube");
        foreach (int step in (int[])[0, 2])
        {
            string name = $"lightmap {(step == 0 ? "coverage" : "light")}, {st.Name}";
            int from = _vkc.ArenaUsed;
            r.To.Taps(name, () => VkLmBake(r.Cl, ref view, step, new Vector4(12f, 14f, 3f, 9f), new Vector3(0.9f, 0.8f, 0.6f), 5, cubes, 512, 640, default));
            r.Loose = r.Pass = -1;
            // the bake packs a pass block of its own, the first thing it takes of the arena
            int at = (from + _vkc.Align - 1) / _vkc.Align * _vkc.Align;
            r.To.Block($"{name}, pass", _vkc.ArenaBytes.Slice(at, PassBytes));
            int own = (step == 0 ? 0 : 2) + lm.Bake!.Plan.Count(e => e.Class == RustAlloyPlanEntry.Sampled && (VkSampledKind)e.Kind == VkSampledKind.CustomName);
            r.To.Say("own", name, OracleBinds(r, default, default, OracleOwn(lm.Bake!, lm.Own.AsSpan(0, own), []), default));
        }
        r.To.Taps($"lightmap encode, {st.Name}", () => VkLmEncode(r.Cl, ref view, 3, 16, 32, 64, 48, 640));
        r.Cl.TakePending();
    }
}
