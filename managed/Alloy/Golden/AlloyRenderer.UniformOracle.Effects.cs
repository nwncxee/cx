using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    // --- the effect passes, which fill a block of their own and hand the world pass their own bindings

    /// <summary>The blocks <paramref name="run"/> fills and the binds it hands a world pass, each naming the block it was given
    /// by the order the pass staged them in.</summary>
    private static void OracleGathered(OracleRun r, string name, VkProg p, Action run)
    {
        VkWorldState w = _vkWorld;
        VkWorldBegin(WorldKindParticles);
        int from = r.To.Fills.Count;
        r.To.Taps(name, run);
        var blocks = new List<int>();
        for (int i = 0; i < w.NBinds; i++)
        {
            ref RustAlloyWorldBind d = ref w.Binds[i];
            r.To.Check.Expect(d.LooseAt >= 0 && d.LooseLen == p.BlockBytes, $"{name}: a bind names its program's block");
            int k = blocks.IndexOf(d.LooseAt);
            if (k < 0)
            {
                k = blocks.Count;
                blocks.Add(d.LooseAt);
                byte[] staged = _vkc.ArenaBytes.Slice(d.LooseAt, d.LooseLen).ToArray();
                bool filled = false;
                for (int f = from; f < r.To.Fills.Count; f++) filled |= r.To.Fills[f].Block.AsSpan().SequenceEqual(staged);
                // a block edited after its capture closed is one no tap saw
                if (!filled) r.To.Fill($"{name}, as staged", VkMembers(p), staged);
            }
            r.Pass = d.PassAt;
            r.To.Check.Expect(d.PassAt < 0 || d.PassAt == _vkc.PassAt, $"{name}: a bind names the frame's pass block");
            r.To.Say("own", name, string.Create(CultureInfo.InvariantCulture, $"block {k + 1}, flags {d.Flags}{(d.PassAt >= 0 ? " PASS" : "")}{(d.EngineAt >= 0 ? " ENGINE" : "")}: ")
                + OracleBinds(r, default, w.Storage.AsSpan(d.StorageAt, d.StorageN), OracleOwn(p, w.Sampled.AsSpan(d.OwnAt, d.OwnN), [d.Tex]), w.Images.AsSpan(d.ImagesAt, d.ImagesN)));
        }
        w.Collecting = false;
    }

    /// <summary>The effect passes' programs, made once and drawn in every state.</summary>
    private sealed class OracleEffectState(VkBackend vk)
    {
        public readonly VkWxState Wx = new() { Dev = vk, Drops = OracleBuffer(vk, "weather drops"), Cmd = OracleBuffer(vk, "weather commands"), Kind = 1 };
        public readonly VkStormState Storm = new() { Dev = vk, DriftX = 12.5, DriftY = -3.25 };
        public readonly VkPartState Part = new() { Dev = vk, Recs = OracleBuffer(vk, "particle records"), Idx = OracleBuffer(vk, "particle order"), DrewEye = new Vector3(33f, 21f, 9f) };
        public readonly VkHaloState Halo = new() { Dev = vk, Recs = OracleBuffer(vk, "halo records") };
        public readonly VkGlowState Glow = new() { Dev = vk, Recs = OracleBuffer(vk, "glow quads"), Mask = OracleImage(vk, "glow mask") };
        public readonly VkMvState Mover = new() { Dev = vk, Dangly = OracleBuffer(vk, "dangly before") };
        public readonly VkBeamState Beam = new() { Dev = vk };
        public readonly VkHlState Mask = new() { Dev = vk };
        public readonly VkWxSurfState Surf = new()
        {
            Dev = vk, Clamp = OracleSampler(vk, "weather clamp"), NearClamp = OracleSampler(vk, "weather nearest"), CoverDepth = OracleImage(vk, "cover depth"), Esm0 = OracleImage(vk, "snow field 0"),
            Esm1 = OracleImage(vk, "snow field 1"), Map = OracleImage(vk, "wetness map"), ShelTex = OracleImage(vk, "shelter cache"), NoiseTex = OracleImage(vk, "weather noise"), RipTex = OracleImage(vk, "ripples"),
            SnowClump = OracleImage(vk, "snow lumps"),
        };
    }

    private static void OracleEffects(OracleRun r)
    {
        VkBackend vk = r.Vk;
        var e = new OracleEffectState(vk);
        bool ok = VkWxEnsure(vk, e.Wx, 0, r.Log) & VkWxEnsure(vk, e.Wx, 1, r.Log) & VkWxEnsure(vk, e.Wx, VkSplashProg, r.Log) & VkSplashPreEnsure(vk, e.Wx, r.Log) & VkWxMotionEnsure(vk, e.Wx, r.Log)
                & VkWxMeshEnsure(vk, e.Wx, 0, r.Log, sync: true) & VkWxMeshEnsure(vk, e.Wx, 1, r.Log, sync: true) & VkStormEnsureSky(vk, e.Storm, r.Log) & VkStormEnsureBolt(vk, e.Storm, r.Log)
                & VkPartEnsure(vk, e.Part, r.Log) & VkPartMotionEnsure(vk, e.Part, r.Log) & VkHaloEnsure(vk, e.Halo, r.Log) & VkGlowEnsure(vk, e.Glow, Format.Bgra8, r.Log) & VkMvEnsure(vk, e.Mover, r.Log)
                & VkBeamEnsure(vk, e.Beam, r.Log) & VkHlPrograms(vk, e.Mask, r.Log);
        VkWxCullLoad(vk, e.Wx);
        VkWxsLoad(vk, e.Surf);
        VkPartFxEnsure(vk, e.Part, r.Log);
        ok &= e.Part.Fx != null && e.Wx.Cull != null && VkWxsHasStages(e.Surf);
        r.To.Check.Expect(ok, "every effect pass's programs build");
        if (!ok) return;
        foreach ((string name, VkProg? p) in ((string, VkProg?)[])
                 [("rain", e.Wx.Prog[0]), ("snow", e.Wx.Prog[1]), ("splashes", e.Wx.Prog[VkSplashProg]), ("weather motion", e.Wx.Motion), ("rain mesh", e.Wx.MeshState!.Prog[0]), ("snow mesh", e.Wx.MeshState.Prog[1]),
                  ("storm sky", e.Storm.SkyProg), ("storm bolts", e.Storm.BoltProg), ("particles", e.Part.Prog), ("particle motion", e.Part.Motion), ("particle effects", e.Part.Fx), ("halos", e.Halo.Prog), ("highlight glow", e.Glow.Prog),
                  ("mover motion", e.Mover.Prog), ("beams", e.Beam.Prog), ("highlight mask", e.Mask.Mask)])
            OraclePlan(r, name, p!);
        foreach ((string name, VkDefStage? s) in ((string, VkDefStage?)[])
                 [("weather cull", e.Wx.Cull), ("splash crowns", e.Wx.SplashPre), ("cover scatter", e.Surf.Scat), ("wetness", e.Surf.Int), ("shelter", e.Surf.Shel), ("noise", e.Surf.Noise), ("ripples", e.Surf.Rip),
                  ("snow field down", e.Surf.SnowDn), ("snow field blur", e.Surf.SnowBlur)])
            OracleDispatchPlan(r, name, s!);
        (e.Wx.View, e.Wx.Proj, e.Part.DrewView, e.Part.DrewProj) = (r.View, r.Proj, r.View, r.Proj);

        foreach (OracleState st in OracleStates)
        {
            if (st.Capturing) continue;
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            OracleWeather(r, st, e);
            OracleWeatherSurface(r, st, e.Surf);
            OracleSprites(r, st, e);
        }
        OracleEffectReuse(r, e);
        OracleWeatherPass(r, e);
        OracleFullArena(r, e);
    }

    private static void OracleWeather(OracleRun r, OracleState st, OracleEffectState e)
    {
        VkWxState s = e.Wx;
        VkColourState c = _vkc;
        bool lit = st.Full;
        Matrix4x4 vp = r.Vp, prev = UniformPins.Mat(3);
        foreach ((string name, int k, int kind) in ((string, int, int)[])[("rain", 0, 1), ("snow", 1, 2), ("drips", 0, 3)])
        {
            string at = $"{name}, {st.Name}";
            OracleGathered(r, at, s.Prog[k]!, () => VkWxDraw(s, k, kind, 1, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, late: st.Oit));
            VkDispatchFrame(in s.Cull!.Reads, c.Slots, out RustAlloyDispatchFrame frame);
            OracleDispatched(r, $"cull {at}", s.Cull, (RustAlloyFogBindSet* set, out RustAlloyStaged where) =>
                VkWxCullStage(s, in frame, kind, 4096 + kind, kind == 3 ? 1 : 0, 0.04f, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, default, set, out where));
            OracleWorldSet(r, $"{name} mesh, {st.Name}", s.MeshState!.Prog[k]!, () => VkWxMeshDraw(s, k, kind, 777, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, false));
            OracleGathered(r, $"{name} motion, {st.Name}", s.Motion!, () => { Matrix4x4 m = vp; VkWxMotionDraw(s, kind, 0, OracleW, OracleH, &m, in prev); });
        }
        int n = 0;
        bool ran = false;
        // the dispatch and its set stand only where a crown lives
        r.To.Taps($"splash crowns, {st.Name}", () => r.To.Check.Expect(VkSplashPre(r.Vk, r.Cl, s, c, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, r.Log, out n, out ran) && ran, "the splash crowns are staged"));
        r.To.Say("count", $"splash parts, {st.Name}", n.ToString(CultureInfo.InvariantCulture));
        VkProg splash = s.Prog[VkSplashProg]!;
        if (n > 0) OracleBoundSet(r, $"splash crowns, {st.Name}", s.SplashPre!);
        else
        {
            // no stage is filled where nothing lands: the terms it would have had are recorded all the same
            r.Cl.TakePending();
            r.To.Taps($"splash crowns, {st.Name}", () => OracleCall(s.SplashPre!, VkSplashPreTerms(r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, out _)));
            r.To.Taps($"splashes by vertex, {st.Name}", () => { int none = 0; VkEffect(splash, VkSplashTerms(s, c, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, false, false, ref none)); });
        }
        OracleGathered(r, $"splashes, {st.Name}", splash, () => VkSplashDraw(s, c, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, late: st.Oit, n, preRan: true));
        OracleGathered(r, $"splashes by vertex, {st.Name}", splash, () => VkSplashDraw(s, c, r.View, r.Proj, r.Viewport, OracleNear, OracleFar, lit, late: false, 0, preRan: false));
    }

    /// <summary>The one set a pass bound on <see cref="OracleRun.Cl"/> for its own dispatch, whose block and pass block are the
    /// arena's last.</summary>
    private static void OracleBoundSet(OracleRun r, string name, VkDefStage st)
    {
        r.LooseLen = st.BlockBytes;
        r.Pass = _vkc.PassAt;
        // where the block went is what the set itself says; the bytes there are the ones the fill's row holds
        r.Loose = -1;
        OracleSet(r, name, _ => { });
        r.To.Check.Expect(r.Loose >= 0 && r.To.Fills[^1].Block.AsSpan().SequenceEqual(_vkc.ArenaBytes.Slice(Math.Max(r.Loose, 0), r.LooseLen)),
                          $"{name}: the set names the block that was filled");
    }

    /// <summary>An effect's dispatch into a set nobody reads.</summary>
    private static void OracleCall<T>(VkDefStage st, in T terms) where T : unmanaged, IRustEffect
    {
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
        VkDispatchFrame(in st.Reads, default, out RustAlloyDispatchFrame frame);
        VkEffectDispatch(st, in terms, true, in frame.Binds, default, default, default, &set, out _);
    }

    /// <summary>The one bind <paramref name="run"/> adds to a world pass, and its set 0 as Rust's record resolves it.</summary>
    private static void OracleWorldSet(OracleRun r, string name, VkProg p, Func<bool> run)
    {
        VkWorldState w = _vkWorld;
        VkWorldBegin(WorldKindWeather);
        r.To.Taps(name, () => r.To.Check.Expect(run() && w.NBinds == 1 && w.NBatches == 1, $"{name} joins the pass"));
        w.Collecting = false;
        if (w.NBinds != 1) return;
        (r.Loose, r.LooseLen, r.Pass) = (w.Binds[0].LooseAt, w.Binds[0].LooseLen, w.Binds[0].PassAt);
        OracleWorldResolved(r, name, p);
    }

    /// <summary>Set 0 of the one bind the world pass gathered, of <paramref name="p"/>, as Rust's record resolves it.</summary>
    private static void OracleWorldResolved(OracleRun r, string name, VkProg p)
    {
        VkWorldState w = _vkWorld;
        // a program that reads the pass block sits its draws out without one
        r.To.Check.Expect((p.Reads.Ubo & 1u << (int)VkUboKind.Pass) == 0 || r.Pass >= 0, $"{name} is handed the pass block it reads");
        VkWorldShared(w, _vkc, out RustAlloyFrameBinds binds, out RustAlloyWorldFrame f);
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
        byte ok;
        fixed (RustAlloyPlanEntry* plan = p.Plan)
        fixed (RustAlloyWorldBind* pd = w.Binds)
        fixed (ImageBinding* ps = w.Sampled, pi = w.Images)
        fixed (BufferBinding* pst = w.Storage)
        {
            var lists = new RustAlloyWorldLists { Binds = pd, Sampled = ps, Images = pi, Storage = pst, NBinds = w.NBinds, NSampled = w.NSampled, NImages = w.NImages, NStorage = w.NStorage };
            ok = RustHost.cxrs_alloy_world_set(plan, (nuint)p.Plan.Length, &f, &lists, &binds, _vkc.Arena.Value, 0, &set);
        }
        r.To.Check.Expect(ok != 0, $"{name}'s set resolves");
        if (ok != 0) r.To.Say("bind", name, OracleBinds(r, set.UniformsFilled, set.StorageFilled, set.SampledFilled, set.ImagesFilled));
    }

    private static readonly string[] OracleSurfaceNames = ["cover scatter", "wetness", "shelter", "noise", "ripples", "snow field down", "snow field blur", "snow lumps"];

    /// <summary>The weather's surface maps, each step as it is queued for Rust.</summary>
    private static void OracleWeatherSurface(OracleRun r, OracleState st, VkWxSurfState s)
    {
        CommandList cl = r.Cl;
        (s.NSteps, s.HasCopy, s.NoiseQueued, s.ClumpQueued) = (0, false, false, false);
        r.To.Taps($"snow field, {st.Name}", () => VkWxFilterRecord(cl, s, st.Full ? CasterPass.VkCascadeMap : OracleImage(r.Vk, "sun cascades"), 3, 1024, 512));
        r.To.Taps($"wetness, {st.Name}", () => VkWxStep(cl, s, RustHost.WxSlotIntegrate, s.Int!, Weather.WetStep(0.25f, clear: !st.Full), s.Map, default, 512, 512));
        r.To.Taps($"cover scatter, {st.Name}", () =>
        {
            Weather.WetScatter(out RustAlloyWetScatterTerms t, out int w, out int h);
            VkWxStep(cl, s, RustHost.WxSlotScatter, s.Scat!, in t, s.Map, s.CoverDepth, w, h);
        });
        r.To.Taps($"shelter, {st.Name}", () =>
        {
            r.To.Check.Expect(Weather.Shelter(256, out RustAlloyShelterTerms t), "the cover view inverts");
            VkWxStep(cl, s, RustHost.WxSlotShelter, s.Shel!, in t, s.ShelTex, s.CoverDepth, 256, 256);
        });
        r.To.Taps($"noise, {st.Name}", () => VkWxNoiseRecord(cl, s, Weather.NoiseSizeVk));
        r.To.Taps($"ripples, {st.Name}", () => VkWxStep(cl, s, RustHost.WxSlotRipple, s.Rip!, Weather.Ripple(Weather.RippleRateVk), s.RipTex, default, Weather.RippleSizeVk, Weather.RippleSizeVk));
        r.To.Taps($"snow lumps, {st.Name}", () => VkWxClumpRecord(cl, s, Weather.ClumpSizeVk));
        cl.TakePending();
        for (int k = 0; k < s.NSteps; k++)
        {
            RustAlloyWxStep q = s.Steps[k];
            Span<BufferBinding> ubo = s.Ubo.AsSpan(k * (int)UboSlots.Budget, (int)q.Set.Nu);
            // each step has a block of its own; what it is told by is the stage it is bound to
            foreach (BufferBinding b in ubo) if (b.Buffer == _vkc.Arena) (r.Loose, r.LooseLen) = ((int)b.Offset, (int)b.Bytes);
            r.To.Say("bind", $"{OracleSurfaceNames[Array.IndexOf(OracleSurfaceSlots, q.Slot)]}, {st.Name}", string.Create(CultureInfo.InvariantCulture, $"{q.W}x{q.H} into {OracleName(q.Target)}: ")
                + OracleBinds(r, ubo, s.Ssbo.AsSpan(k * (int)SsboSlots.Budget, (int)q.Set.Ns), s.Sampled.AsSpan(k * (int)VkBackend.SampledSlots, (int)q.Set.Nt), s.Images.AsSpan(k * (int)VkBackend.ImageSlots, (int)q.Set.Ni)));
        }
        (s.NSteps, s.HasCopy, s.NoiseQueued, s.ClumpQueued) = (0, false, false, false);
    }

    private static readonly byte[] OracleSurfaceSlots =
        [RustHost.WxSlotScatter, RustHost.WxSlotIntegrate, RustHost.WxSlotShelter, RustHost.WxSlotNoise, RustHost.WxSlotRipple, RustHost.WxSlotSnowDown, RustHost.WxSlotSnowBlur, RustHost.WxSlotClump];

    /// <summary>The storm, the particles and their motion, the halos, the highlight's glow and mask, the light shafts and the
    /// movers' velocity.</summary>
    private static void OracleSprites(OracleRun r, OracleState st, OracleEffectState e)
    {
        VkColourState c = _vkc;
        Matrix4x4 view = r.View, proj = r.Proj, vp = r.Vp, prev = UniformPins.Mat(3);
        r.To.Check.Expect(Matrix4x4.Invert(vp, out Matrix4x4 inv), "the view inverts");
        StormLook look = StormLookNow(e.Storm, skyDomeDrew: st.Full);
        for (int mode = 0; mode < 2; mode++)
            OracleGathered(r, $"storm {(mode == 0 ? "clouds" : "scatter")}, {st.Name}", e.Storm.SkyProg!, () => VkStormDrawSky(e.Storm, in inv, in proj, mode, in look));
        OracleGathered(r, $"storm bolts, {st.Name}", e.Storm.BoltProg!, () => VkStormDrawBolts(e.Storm, in view, in proj, OracleW, OracleH, 9, in look));

        VkPartState s = e.Part;
        foreach (bool additive in (bool[])[false, true])
            OracleGathered(r, $"particles{(additive ? " adding" : "")}, {st.Name}", s.Prog!, () =>
            {
                Matrix4x4 v = view, p = proj;
                // as a layer of groups runs: one of its glow, one of another, the plain one, then the first one's again
                (float Glow, uint Tex)[] groups = [(0.5f, OracleTexA), (2f, OracleTexB), (1f, OracleTexParked), (0.5f, 0)];
                s.Lit = groups.Length;
                for (int g = 0; g < groups.Length; g++) s.Emissive[g] = s.Emissive[s.Lit + g] = groups[g].Glow;
                r.To.Check.Expect(VkPartBlocks(s, &v, &p, _eyePos, 0, groups.Length, false, additive, st.Full, r.Viewport, OracleNear, OracleFar)
                    && (additive || VkPartBlocks(s, &v, &p, _eyePos, s.Lit, groups.Length, true, false, st.Full, r.Viewport, OracleNear, OracleFar)), "the particles' blocks are staged");
                for (int g = 0; g < groups.Length; g++)
                {
                    VkPartWorldBind(s, s.Prog!, s.TexSlot, c, s.BlockAt[g], -1, groups[g].Tex, st.Full);
                    if (!additive) VkPartWorldBind(s, s.Prog!, s.TexSlot, c, s.BlockAt[s.Lit + g], VkArenaPass(), groups[g].Tex, st.Full);
                }
            });
        foreach (bool haze in (bool[])[false, true])
            OracleGathered(r, $"particle effects{(haze ? " bending" : "")}, {st.Name}", s.Fx!, () =>
            {
                Matrix4x4 v = view, p = proj;
                VkRustRoom(ref s.FxOwn, 2 * EffectLook.Words);
                for (int i = 0; i < 2 * EffectLook.Words; i++) s.FxOwn[i] = 1f + i * 0.25f;
                r.To.Check.Expect(VkPartFxBlocks(s, &v, &p, _eyePos, 2, haze, !haze && st.Full, st.Full, r.Viewport, OracleNear, OracleFar), "the effects' blocks are staged");
                for (int g = 0; g < 2; g++) VkPartFxBind(s, c, s.FxBlockAt[g], !haze && st.Full ? VkArenaPass() : -1, (uint)(g == 0 ? OracleTexA : OracleTexB), st.Full, null);
            });
        foreach (bool additive in (bool[])[false, true])
            OracleGathered(r, $"particle motion{(additive ? " adding" : "")}, {st.Name}", s.Motion!, () =>
                VkPartWorldBind(s, s.Motion!, s.MTexSlot, c, VkPartMotionBlock(s, s.Motion!, additive, in prev, OracleW, OracleH), -1, OracleTexA, false));

        OracleSet(r, $"halo occlusion, {st.Name}", cl => r.To.Check.Expect(VkHaloOcclude(r.Vk, cl, e.Halo, c, in view, in proj, 11), "the halos' occlusion probe records"));
        OracleGathered(r, $"halos, {st.Name}", e.Halo.Prog!, () =>
        {
            int textured = -1, untextured = -1;
            VkHaloAdd(e.Halo, c, 0, 3, VkTextures.Image(OracleTexA), in view, in proj, ref textured, ref untextured);
            VkHaloAdd(e.Halo, c, 3, 2, default, in view, in proj, ref textured, ref untextured);
            VkHaloAdd(e.Halo, c, 5, 4, VkTextures.Image(OracleTexB), in view, in proj, ref textured, ref untextured);
        });
        OracleGathered(r, $"highlight glow, {st.Name}", e.Glow.Prog!, () =>
        {
            int* display = stackalloc int[4] { 8, 16, 1600, 900 };
            VkGlowRecord(r.Vk, r.Cl, e.Glow, c, OracleImage(r.Vk, "screen"), VkTextures.Image(OracleTexA), OracleSampler(r.Vk, "glow"), st.Full, 6, in view, in proj, display);
        });
        r.Cl.TakePending();
        OracleGathered(r, $"highlight mask, {st.Name}", e.Mask.Mask!, () => VkWorldOwnBind(e.Mask.Mask!, VkEffect(e.Mask.Mask!, new RustAlloyMaskTerms { Vp = vp, Color = new(0.9f, 0.7f, 0.2f) }), default));
        OracleGathered(r, $"beams, {st.Name}", e.Beam.Prog!, () =>
            VkWorldOwnBind(e.Beam.Prog!, VkEffect(e.Beam.Prog!, new RustAlloyBeamTerms { Model = UniformPins.Mat(4), View = view, Proj = proj, Src = UniformPins.Vec4(6), ZClip = 2.75f, Color = UniformPins.Vec4(7) }), default));
        OracleGathered(r, $"mover motion, {st.Name}", e.Mover.Prog!, () =>
        {
            Matrix4x4 m = vp;
            ReadOnlySpan<BufferBinding> own = [new(BindBonesPrev, VkPrevBones), new(BindDanglyPrev, e.Mover.Dangly)];
            VkWorldOwnBind(e.Mover.Prog!, VkMvStageLoose(e.Mover.Prog!, in m, in prev, new(PostChain.JitterX, PostChain.JitterY), OracleW, OracleH, 640, 32), own);
        });
    }
}
