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
        var g = new VkGrassState { Dev = vk, Mats = OracleBuffer(vk, "grass materials"), Out = OracleBuffer(vk, "grass records"), Patches = OracleBuffer(vk, "grass patches"), Ground = OracleImage(vk, "grass ground") };
        bool grass = VkGrassEnsure(vk, g, r.Log) && g.Blades != null && g.CardDepth != null && g.BladeDepth != null && g.CardMotion != null && g.BladeMotion != null;
        r.To.Check.Expect(grass, "the grass programs build");
        if (grass)
        {
            OracleDispatchPlan(r, "grass scatter", g.Scatter!);
            foreach ((string name, VkProg? p) in ((string, VkProg?)[])
                     [("grass cards", g.Cards), ("grass blades", g.Blades), ("grass card depth", g.CardDepth), ("grass blade depth", g.BladeDepth), ("grass card motion", g.CardMotion), ("grass blade motion", g.BladeMotion)])
                OraclePlan(r, name, p!);
        }
        var solver = new Dictionary<ProgOwned, VkDefStage>();
        for (ProgOwned slot = ProgOwned.MoverApply; slot <= ProgOwned.Bob; slot++)
            if (slot != ProgOwned.MoverApply && OracleDispatch(r, $"fluid {slot}", () => VkDefOwned(vk, slot)) is { } st) solver[slot] = st;
        var lm = new VkLmState { Dev = vk, Bake = VkGet(vk, ProgEffect.LightmapBake), Enc = VkDefLoaded(vk, RustHost.PassLightmap, RustHost.LightmapSlotEncoder) };
        r.To.Check.Expect(lm.Bake != null && lm.Enc != null, "the lightmap's bake and encoder build");
        if (lm.Bake != null && lm.Enc != null)
        {
            VkLmLocs(lm, lm.Bake);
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
        if (grass) OracleGrassFrame(r, g);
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

        int Frame(GrassDraw kind, VkProg p)
        {
            Matrix4x4 now = r.Vp, was = UniformPins.Mat(3);
            var d = new VkGrassView(kind, &now, kind == GrassDraw.Motion ? &was : null, r.Viewport, OracleNear, OracleFar, true, true, soft: true);
            GrassField.VkLocs l = kind switch { GrassDraw.Colour => g.LC, GrassDraw.Motion => g.LCM, _ => g.LCD };
            int at = VkGrassBlock(p, l, in d, true, false, default, default);
            return at < 0 ? -1 : MemoryMarshal.Read<int>(_vkc.ArenaBytes.Slice(at + Array.Find(p.Members, m => m.Name == "uFrame").Offset, 4));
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
        ReadOnlySpan<BufferBinding> records = [new(SsboSlots.GrassMats, g.Mats), new(SsboSlots.GrassInst, g.Out)];
        BufferBinding[] storage = records.ToArray();
        ImageBinding[] own = [new(TextureSlots.GrassPush, g.Push, g.Clamp), new(TextureSlots.GrassGround, st.Full ? g.Ground : c.Tex2D, g.Clamp)];
        foreach ((string name, bool cards, GrassDraw kind, VkProg? prog, GrassField.VkLocs locs) in ((string, bool, GrassDraw, VkProg?, GrassField.VkLocs)[])
                 [("cards", true, GrassDraw.Colour, g.Cards, g.LC), ("blades", false, GrassDraw.Colour, g.Blades, g.LB), ("card prepass", true, GrassDraw.Prepass, g.CardDepth, g.LCD),
                  ("card shadows", true, GrassDraw.Cast, g.CardDepth, g.LCD), ("blade shadows", false, GrassDraw.Cast, g.BladeDepth, g.LBD),
                  ("card motion", true, GrassDraw.Motion, g.CardMotion, g.LCM), ("blade motion", false, GrassDraw.Motion, g.BladeMotion, g.LBM)])
            foreach (bool far in cards || kind == GrassDraw.Motion ? (bool[])[false] : [false, true])
                OracleGathered(r, $"grass {name}{(far ? " far" : "")}, {st.Name}", prog!, () =>
                {
                    Matrix4x4 now = vp, was = prev;
                    var d = new VkGrassView(kind, &now, kind == GrassDraw.Motion ? &was : null, r.Viewport, OracleNear, OracleFar, st.Full, st.Full, soft: st.Full);
                    int at = VkGrassBlock(prog!, locs, in d, cards, far, UniformPins.Vec(3), UniformPins.Vec(4));
                    int pass = kind == GrassDraw.Colour ? VkArenaPass() : -1;
                    Span<ImageBinding> cast = stackalloc ImageBinding[CastOwnMax];
                    VkWorldOwnBind(prog!, at, storage, pass, cards ? OracleTexA : 0, kind == GrassDraw.Cast ? cast[..VkGrassCastOwn(prog!, g, c, cast)] : own);
                });
        foreach (int clamp in (int[])[0, 3])
        {
            string name = $"grass scatter{(clamp > 0 ? " clamp" : "")}, {st.Name}";
            r.To.Taps(name, () => { Matrix4x4 now = WorldDepth.Unfold(vp); r.Loose = VkGrassScatterBlock(g, &now, clamp); });
            r.LooseLen = g.Scatter!.Block.Length;
            OracleSet(r, name, cl => VkGrassScatterBind(cl, g, c, r.Loose));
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
