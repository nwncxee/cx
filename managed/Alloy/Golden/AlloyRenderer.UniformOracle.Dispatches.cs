using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    // --- the compute stages that shade: the deferred walk and its helpers, the light tables, the fog and the air

    /// <summary><c>cx_alloy::deferred::plan::kind</c>, in order.</summary>
    private enum OracleDefUbo : byte { Zero, Loose, Pass, Deferred, Impulses, ProbeSh }
    private enum OracleDefSsbo : byte { Zero, Draw, DrawIdx, Lights, DeferredStats, ClusterCount, ClusterIdx, Movers, Chart }
    private enum OracleDefSampled : byte { Colour, MoverOcc, Gbuf0, Gbuf1, Gbuf2, GbufDepth, ShadowVis, ShadowKey, VfHist, LightVol, FolAlbedo, FolNormal, Gbuf3 }

    /// <summary>What Rust resolved a dispatch's declarations to: each slot's kind, and what a sampler falls back to.</summary>
    private static void OracleDispatchPlan(OracleRun r, string name, VkDefStage st)
    {
        var kinds = new byte[st.Declared.Length];
        fixed (byte* pk = kinds)
            r.To.Check.Expect(RustHost.cxrs_alloy_dispatch_kinds(_vkc.ArenaKey, VkDispatchOf(st, _vkc), pk, (nuint)kinds.Length) == (nuint)kinds.Length,
                              $"{name}'s plan is Rust's, entry for entry");
        var sb = new StringBuilder();
        void Say(byte of, Func<RustAlloyPlanEntry, byte, string> text)
        {
            for (int i = 0; i < kinds.Length; i++) if (st.Declared[i].Class == of) sb.Append(text(st.Declared[i], kinds[i]));
        }
        Say(RustAlloyPlanEntry.Uniform, (e, k) => string.Create(CultureInfo.InvariantCulture, $"u{e.Binding}={(OracleDefUbo)k}; "));
        Say(RustAlloyPlanEntry.Storage, (e, k) => string.Create(CultureInfo.InvariantCulture, $"s{e.Binding}={(OracleDefSsbo)k}; "));
        Say(RustAlloyPlanEntry.Sampled, (e, k) => $"{(OracleDefSampled)k} {OracleEntry(in e, st.Opaques)}");
        Say(RustAlloyPlanEntry.Image, (e, k) => string.Create(CultureInfo.InvariantCulture, $"i{e.Binding}={(k == 0 ? "first" : "second")}; "));
        r.To.Say("plan", name, sb.Length == 0 ? "nothing" : sb.ToString(0, sb.Length - 2));
    }

    /// <summary>A loaded dispatch and its plan's row, or null and a failure.</summary>
    private static VkDefStage? OracleDispatch(OracleRun r, string name, Func<VkDefStage?> load)
    {
        VkDefStage? st = load();
        r.To.Check.Expect(st != null, $"{name} loads");
        if (st != null) OracleDispatchPlan(r, name, st);
        return st;
    }

    /// <summary>One of the renderer's own dispatches, into set <paramref name="set"/>'s arrays.</summary>
    private delegate bool OracleStage(RustAlloyFogBindSet* set, out RustAlloyStaged at);

    /// <summary>One dispatch as the renderer fills, stages and binds it: its block's row and its set's.</summary>
    private static void OracleDispatched(OracleRun r, string name, VkDefStage st, OracleStage stage)
    {
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
        RustAlloyStaged at = default;
        bool ok = false;
        RustAlloyFogBindSet* ps = &set;
        r.To.Taps(name, () => ok = stage(ps, out at));
        r.To.Check.Expect(ok && at.Loose >= 0 && at.Pass >= 0, $"{name}'s blocks fit the arena");
        if (at.Pass >= 0)
        {
            float mips = BitConverter.ToSingle(_vkc.ArenaBytes[(at.Pass + PbProbeMips)..]);
            r.To.Check.Expect(mips == _vkProbe.View.Mips, $"{name}'s pass block says how many mips the probe has ({mips}, pinned {_vkProbe.View.Mips})");
        }
        OracleSet(r, name, st, in set, at);
    }

    private static void OracleSet(OracleRun r, string name, VkDefStage st, in RustAlloyFogBindSet set, RustAlloyStaged at)
    {
        (r.Loose, r.Pass, r.LooseLen) = (at.Loose, at.Pass, st.BlockBytes);
        r.To.Say("bind", name, OracleBinds(r, set.UniformsFilled, set.StorageFilled, set.SampledFilled, set.ImagesFilled));
    }

    private static readonly string[] OracleDefNames = ["shadow record", "walk", "film", "mover debt", "sun", "walk in loop", "walk by wave", "film by wave",
                                                      "walk with kinds", "walk with kinds by wave"];

    private static void OracleDispatches(OracleRun r)
    {
        var def = new List<(int Slot, string Name, VkDefStage St)>();
        for (int k = 0; k < OracleDefNames.Length; k++)
        {
            uint slot = (uint)k;
            string name = "deferred " + OracleDefNames[k];
            if (OracleDispatch(r, name, () => VkDefReflection(SlotPrograms.Dispatch(r.Vk, RustHost.PassDeferred, slot, new ProgAt(Wave: slot is RustHost.DefSlotWave or RustHost.DefSlotWaveFilm or RustHost.DefSlotKindWave)))) is { } st) def.Add((k, name, st));
        }
        VkDefStage?[] foliage =
        [
            OracleDispatch(r, "foliage light", () => VkDefLoaded(r.Vk, RustHost.PassOit, RustHost.OitSlotFoliage)),
            OracleDispatch(r, "foliage light by wave", () => VkDefReflection(SlotPrograms.Dispatch(r.Vk, RustHost.PassOit, RustHost.OitSlotFoliageWave, new ProgAt(Wave: true)))),
        ];
        var volume = new VkLightVolState { Dev = r.Vk };
        VkLightVolLoad(r.Vk, volume);
        if (volume.Fill != null) OracleDispatchPlan(r, "light volume", volume.Fill);
        var table = new VkClusterState { Dev = r.Vk };
        VkClusterLoad(r.Vk, table);
        if (table.Build != null) OracleDispatchPlan(r, "light table", table.Build);
        var fog = new VkFogState { Dev = r.Vk };
        VkFogLoad(r.Vk, fog, (1 << VkFogSlotLight) | (1 << VkFogSlotSum), r.Log);
        if (fog.Light != null && fog.Sum != null) { OracleDispatchPlan(r, "fog light", fog.Light); OracleDispatchPlan(r, "fog sum", fog.Sum); }
        r.To.Check.Expect(volume.Fill != null && table.Build != null && fog.Light != null && fog.Sum != null, "the light volume, the light table and the fog load");
        var air = new VkAirState { Dev = r.Vk, Def = OracleBuffer(r.Vk, "air deferred block") };
        air.Parts.Buf = OracleBuffer(r.Vk, "air particles");
        air.Ribbons.Buf = OracleBuffer(r.Vk, "air ribbons");
        r.To.Check.Expect(VkAirEnsureDust(r.Vk, air, OracleW, OracleH, r.Log) && VkAirEnsureGfx(r.Vk, air.Parts, ProgEffect.AirParticles, "vk air particles", r.Log)
                          && VkAirEnsureGfx(r.Vk, air.Ribbons, ProgEffect.AirRibbons, "vk air ribbons", r.Log), "the air's stages build");
        if (air.Dust != null) OracleDispatchPlan(r, "air dust", air.Dust);
        if (air.DustUpProg != null) OraclePlan(r, "air dust lift", air.DustUpProg);

        foreach (OracleState st in OracleStates)
        {
            if (st.Capturing) continue;
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            foreach ((int slot, string name, VkDefStage s) in def) OracleDeferred(r, st, slot, $"{name}, {st.Name}", s);
            for (int k = 0; k < foliage.Length; k++)
                if (foliage[k] is { } f)
                {
                    string name = $"foliage light{(k == 1 ? " by wave" : "")}, {st.Name}";
                    OracleDispatched(r, name, f, (RustAlloyFogBindSet* set, out RustAlloyStaged at)
                        => VkOitFoliageDispatch(f, st.Full, r.Viewport, OracleNear, OracleFar, st.DisplayBlend, OracleImage(r.Vk, "blended colour"), _vkc.Slots, set, out at));
                }
            OracleLightTables(r, st, volume, table);
            OracleFog(r, st, fog);
            OracleAir(r, st, air);
        }
        OracleBinCaps(r, def);
        OracleFogQueue(r, fog);
        OracleDispatchAllocates(r, def, foliage[0], volume, table, fog);
    }

    /// <summary>One stage of the deferred frame as <see cref="VkDeferred"/> fills and binds it.</summary>
    private static void OracleDeferred(OracleRun r, OracleState st, int slot, string name, VkDefStage s)
    {
        r.To.Check.Expect(Matrix4x4.Invert(r.Vp, out Matrix4x4 inv), "the view inverts");
        bool walk = slot is RustHost.DefSlotWalk or RustHost.DefSlotInLoop or RustHost.DefSlotWave or RustHost.DefSlotKind or RustHost.DefSlotKindWave, film = slot is RustHost.DefSlotFilm or RustHost.DefSlotWaveFilm;
        bool vol = st.Full && (walk || film);
        var g = new VkDefShare
        {
            Rw = 640, Rh = 360, Div = 2, ShadowLights = st.Full ? 37 : 0, ShadowTiles = st.Full ? 2 : 0, Count = st.Full, Debt = st.Gbuf, Shadow = st.Full,
            Vol = vol, LightVolMap = vol ? new Vector4(-3f, 5f, 0.5f, 0.25f) : default,
        };
        g.S.Add(s);
        Matrix4x4 view = r.View, proj = r.Proj;
        // the rows of the stages beside the walk were recorded with no scene depth, which every one of them reads in a frame:
        // that is asked first, and the row filled without
        using var pin = new UniformPins();
        if (!walk)
        {
            OracleDepth(r, name, s, slot, ref g, in inv, in proj, in view);
            pin.Hold(_vkc.Depth, v => _vkc.Depth = v, default);
        }
        VkDefShared(ref g, in inv, in proj, in view, r.Viewport, OracleNear, OracleFar, _vkc.Slots);
        OracleDispatched(r, name, s, (RustAlloyFogBindSet* set, out RustAlloyStaged at) => VkDefDispatch(s, slot, ref g, _vkdef.LightRec, set, out at));
    }

    /// <summary>A stage that declares the scene's depth reads it, unfiltered.</summary>
    private static void OracleDepth(OracleRun r, string name, VkDefStage s, int slot, ref VkDefShare g, in Matrix4x4 inv, in Matrix4x4 proj, in Matrix4x4 view)
    {
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
        VkDefShared(ref g, in inv, in proj, in view, r.Viewport, OracleNear, OracleFar, _vkc.Slots);
        bool declared = false, bound = false;
        foreach (RustAlloyPlanEntry e in s.Declared) declared |= e.Class == RustAlloyPlanEntry.Sampled && e.Binding == OracleDepthSlot;
        r.To.Check.Expect(VkDefDispatch(s, slot, ref g, _vkdef.LightRec, &set, out _), $"{name} is staged with the scene's depth");
        foreach (ImageBinding b in set.SampledFilled) bound |= b == new ImageBinding(OracleDepthSlot, _vkc.Depth);
        r.To.Check.Expect(!_vkc.Depth.IsNull && declared && bound, $"{name} reads the scene's depth");
    }

    /// <summary>The cap on a froxel's lights, where the frame picks it: the walk and the film that leave the baked lights to
    /// their volume take the cap of the lights left, every other dispatch the whole rig's. Every recorded state sets the cap, so no
    /// row tells the two apart.</summary>
    private static void OracleBinCaps(OracleRun r, List<(int Slot, string Name, VkDefStage St)> def)
    {
        const int All = 40, Live = 24;
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        AlloyLights.UniformOracleCaps(pins, All, Live);
        Matrix4x4 view = r.View, proj = r.Proj, inv = UniformPins.Mat(1);
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        int seen = 0;
        VkArenaRewind();
        for (int k = 0; k < 2; k++)
        {
            bool vol = k == 1;
            var g = new VkDefShare { Vol = vol };
            foreach ((int _, string _, VkDefStage s) in def) g.S.Add(s);
            VkDefShared(ref g, in inv, in proj, in view, r.Viewport, OracleNear, OracleFar, _vkc.Slots);
            foreach ((int slot, string name, VkDefStage s) in def)
            {
                if (Array.FindIndex(s.Members, m => m.Name == "uBinCap") is not (>= 0 and int at)) continue;
                bool shades = slot is not (RustHost.DefSlotShadow or RustHost.DefSlotDebt or RustHost.DefSlotSun);
                RustAlloyFogBindSet set = room[0];
                bool ok = VkDefDispatch(s, slot, ref g, default, &set, out RustAlloyStaged to);
                int cap = ok ? BitConverter.ToInt32(_vkc.ArenaBytes.Slice(to.Loose + s.Members[at].Offset, sizeof(int))) : -1, want = vol && shades ? Live : All;
                r.To.Check.Expect(cap == want, $"{name} walks a froxel up to {want} lights {(vol ? "beside the volume" : "without one")} (got {cap})");
                if (vol && shades) seen++;
            }
        }
        r.To.Check.Expect(seen >= 2, $"the walk and the film take the cap ({seen})");
        VkArenaRewind();
    }

    /// <summary>The slot every deferred stage declares the scene's depth on.</summary>
    private const uint OracleDepthSlot = 7;

    /// <summary>Frames of every kind of dispatch take nothing from the heap.</summary>
    private static void OracleDispatchAllocates(OracleRun r, List<(int Slot, string Name, VkDefStage St)> def, VkDefStage? foliage, VkLightVolState volume, VkClusterState table, VkFogState fog)
    {
        if (foliage == null || volume.Fill == null || table.Build is not { } build || fog.Light is not { } l || fog.Sum is not { } m) return;
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, _frameSeq);
        pins.Hold(_vkLightVol, v => _vkLightVol = v, volume);
        ImageId colour = OracleImage(r.Vk, "blended colour"), cur = OracleImage(r.Vk, "fog scatter", ImageKind.Tex3D), total = OracleImage(r.Vk, "fog volume", ImageKind.Tex3D);
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        Matrix4x4 view = r.View, proj = r.Proj, inv = UniformPins.Mat(1);
        int sat = Frames(2);
        AllocMark before = AllocMark.Start();
        sat += Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(sat == 0 && took == 0, $"the shading dispatches allocate nothing ({took} bytes over 8 frames, {sat} sat out)");
        VkArenaRewind();

        int Frames(int n)
        {
            int refused = 0;
            for (int f = 0; f < n; f++)
            {
                _frameSeq++;
                VkArenaRewind();
                var g = new VkDefShare { Rw = 640, Rh = 360, Div = 2, ShadowLights = 37, ShadowTiles = 2, Count = true, Debt = true, Shadow = true };
                foreach ((int _, string _, VkDefStage s) in def) g.S.Add(s);
                VkDefShared(ref g, in inv, in proj, in view, r.Viewport, OracleNear, OracleFar, _vkc.Slots);
                RustAlloyFogBindSet a = room[0], b = room[1];
                foreach ((int slot, string _, VkDefStage s) in def)
                {
                    a = room[0];
                    if (!VkDefDispatch(s, slot, ref g, _vkdef.LightRec, &a, out _)) refused++;
                }
                var v = new RustLightVolumeOut { Cell = 0.75f, Width = 64, Height = 48, Depth = 16, Live = 9, Baked = 21 };
                a = room[0];
                if (!VkLightVolDispatch(in v, ref g.S, &a, out _)) refused++;
                a = room[0];
                if (!VkOitFoliageDispatch(foliage, true, r.Viewport, OracleNear, OracleFar, false, colour, _vkc.Slots, &a, out _)) refused++;
                a = room[0];
                RustAlloyFogTerms t = default;
                if (!VkFogDispatches(l, m, ref t, r.Viewport, OracleNear, OracleFar, cur, default, total, _vkc.Slots, _vkc.ArenaUsed, &a, &b, out _, out _)) refused++;
                RustAlloyTableTerms lights = default;
                if (VkClusterBlock(build, in lights) < 0) refused++;
            }
            return refused;
        }
    }

    private static void OracleLightTables(OracleRun r, OracleState st, VkLightVolState volume, VkClusterState table)
    {
        if (volume.Fill is { } fill)
        {
            string name = $"light volume, {st.Name}";
            using var pin = new UniformPins();
            volume.Image = OracleImage(r.Vk, "light volume");
            pin.Hold(_vkLightVol, v => _vkLightVol = v, volume);
            var v = new RustLightVolumeOut { Origin = new Vector3(-4f, 6f, 1.5f), Cell = 0.75f, Width = 64, Height = 48, Depth = 16, Live = st.Full ? 9 : 0, Baked = 21, Generation = 3 };
            VkShade g = default;
            g.Add(fill);
            VkShadeRead(ref g, r.Viewport, OracleNear, OracleFar, _vkc.Slots);
            OracleDispatched(r, name, fill, (RustAlloyFogBindSet* set, out RustAlloyStaged at) => VkLightVolDispatch(in v, ref g, set, out at));
        }
        if (table.Build is not { } b || st.Oit) return;
        var t = new RustAlloyTableTerms
        {
            View = r.View, GridX = 32, GridY = 18, GridZ = 24, LightCount = 37, BinCap = 48, Tally = st.Full ? 1 : 0, VolLive = st.Full ? 10 : 0,
            ProjX = 1.1f, ProjY = 1.9f, Near = OracleNear, Far = OracleFar, Reach = 1.25f, Floor = 0.004f, Gain = 1.5f, LightFar = 90f,
            AttenX = 0.9f, AttenY = 1.7f, HotX = 0.3f, HotY = 0.7f, RelX = 0.06f, RelY = 0.08f, PadX = 0.02f, PadY = 0.03f,
        };
        r.To.Taps($"light table, {st.Name}", () => r.To.Check.Expect(VkClusterBlock(b, in t) >= 0, "the light table's block fits"));
    }

    private static void OracleFog(OracleRun r, OracleState st, VkFogState fog)
    {
        if (fog.Light is not { } l || fog.Sum is not { } m) return;
        var t = new RustAlloyFogTerms
        {
            W = 160, H = 90, D = 96, LogZ = 5.2f, Near = OracleNear, Far = OracleFar, Phase = 0.35f, Rain = st.Full ? 0.8f : 0f, InvVp = UniformPins.Mat(1), PrevVp = UniformPins.Mat(2),
            Eye = UniformPins.Vec(1), Fwd = UniformPins.Vec(2), Origin = UniformPins.Vec(3), Ambient = UniformPins.Vec(4), Jit = UniformPins.Vec(5), Drift = UniformPins.Vec(6), Local = UniformPins.Vec(7),
            Medium = UniformPins.Vec4(1), SkyColor = UniformPins.Vec4(2), Sun = UniformPins.Vec4(3), PrevZ = UniformPins.Vec4(4), Height = new Vector2(0.4f, 0.6f), Noise = new Vector2(1.4f, 0.2f),
            Veil = st.Veil ? 1u : 0u, TilesW = st.Full ? 12 : 0, TilesH = st.Full ? 8 : 0, OutsideDark = st.Indoors ? 1u : 0u, Bank = UniformPins.Vec4(5), Aerial = 0.45f,
        };
        ImageId cur = OracleImage(r.Vk, "fog scatter", ImageKind.Tex3D), prev = st.Full ? OracleImage(r.Vk, "fog scatter before", ImageKind.Tex3D) : default, total = OracleImage(r.Vk, "fog volume", ImageKind.Tex3D);
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet light = room[0], sum = room[1];
        RustAlloyFogBindSet* pl = &light, ps = &sum;
        RustAlloyStaged atLight = default, atSum = default;
        bool ok = false;
        r.To.Taps($"fog, {st.Name}", () => ok = VkFogDispatches(l, m, ref t, r.Viewport, OracleNear, OracleFar, cur, prev, total, _vkc.Slots, _vkc.ArenaUsed, pl, ps, out atLight, out atSum));
        r.To.Check.Expect(ok, "the fog's blocks fit the arena");
        OracleSet(r, $"fog light, {st.Name}", l, in light, atLight);
        OracleSet(r, $"fog sum, {st.Name}", m, in sum, atSum);
    }

    /// <summary>The fog's list may run on another queue beside the graphics list that uploaded this view's pass block, so it
    /// binds a copy of its own. Oracle: where the fog's own upload starts.</summary>
    private static void OracleFogQueue(OracleRun r, VkFogState fog)
    {
        if (fog.Light is not { } l || fog.Sum is not { } m) return;
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        ImageId cur = OracleImage(r.Vk, "fog scatter", ImageKind.Tex3D), total = OracleImage(r.Vk, "fog volume", ImageKind.Tex3D);
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        VkArenaRewind();
        StagePass(r.Viewport, OracleNear, OracleFar);
        int graphics = VkArenaPass();
        // from the arena's start the fog finds the graphics list's copy: the guard is all that keeps it off
        r.To.Check.Expect(graphics >= 0 && Run(0, out RustAlloyStaged shared, out _) && shared.Pass == graphics, "the fog's view is the one the graphics list staged");
        int arena0 = _vkc.ArenaUsed;
        bool ok = Run(arena0, out RustAlloyStaged atLight, out RustAlloyStaged atSum);
        r.To.Check.Expect(ok && atLight.Pass >= arena0 && atSum.Pass >= arena0,
                          $"the fog binds a pass block its own list uploads, from {arena0} on (the light's at {atLight.Pass}, the sum's at {atSum.Pass}, the graphics list's at {graphics})");
        VkArenaRewind();

        bool Run(int from, out RustAlloyStaged atLight, out RustAlloyStaged atSum)
        {
            RustAlloyFogBindSet light = room[0], sum = room[1];
            RustAlloyFogTerms t = default;
            return VkFogDispatches(l, m, ref t, r.Viewport, OracleNear, OracleFar, cur, default, total, _vkc.Slots, from, &light, &sum, out atLight, out atSum);
        }
    }

    private static void OracleAir(OracleRun r, OracleState st, VkAirState s)
    {
        if (s.Dust is not { } dust || s.DustUpProg is not { } up) return;
        VkColourState c = _vkc;
        ImageId depth = OracleImage(r.Vk, "scene depth copy");
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet march = room[0], own = room[1], lift = room[0];
        RustAlloyFogBindSet* pm = &march;
        var at = new RustAlloyStaged { Loose = -1, Pass = -1 };
        bool ok = false;
        r.To.Taps($"air dust, {st.Name}", () => ok = VkAirDustDispatch(s, new Vector4(0.6f, 0.8f, 3.5f, 0.75f), new Vector4(-11f, -7f, 83f, 61f), depth, r.Viewport, OracleNear, OracleFar, pm, out at));
        r.To.Check.Expect(ok, "the dust's blocks fit the arena");
        OracleSet(r, $"air dust, {st.Name}", dust, in march, at);
        VkAirLiftOwn(s, up, depth, ref own);
        VkRustBinds(c, in up.Reads, at.Pass, -1, c.Slots, out RustAlloyFrameBinds binds);
        fixed (RustAlloyPlanEntry* plan = up.Plan)
            r.To.Check.Expect(RustHost.cxrs_alloy_colour_set(plan, (nuint)up.Plan.Length, &own, &binds, &lift) != 0, "the lift's set resolves");
        r.To.Say("bind", $"air dust lift, {st.Name}", OracleBinds(r, lift.UniformsFilled, lift.StorageFilled, lift.SampledFilled, lift.ImagesFilled));
        var reads = default(RustAlloyReads);
        RustAlloyAirTerms t = VkAirTerms(r.View, r.Proj, 4.75f, r.Viewport, OracleNear, OracleFar, out RustAlloyFeatTerms feat);
        RustAlloyFeatTerms* pf = &feat;
        foreach ((string name, VkAirGfxSlot g, uint slot) in ((string, VkAirGfxSlot, uint)[])[("air ribbons", s.Ribbons, SsboSlots.AirRibbons), ("air particles", s.Parts, SsboSlots.AirParts)])
        {
            RustAlloyAirDraw d = default;
            r.To.Taps($"{name}, {st.Name}", () => VkAirStageGfx(r.Vk, g, slot, in t, pf, ref at.Pass, 4, 7, ref reads, out d));
            r.To.Say("own", $"{name}, {st.Name}", string.Create(CultureInfo.InvariantCulture, $"{d.Verts} x {d.Insts}{(d.React != 0 ? " reactive" : "")}, {d.LooseLen} bytes: s{d.Storage.Slot}={OracleBufferText(r, d.Storage)}"));
        }
        r.To.Say("reads", $"air, {st.Name}", string.Create(CultureInfo.InvariantCulture, $"u {reads.Ubo:x} s {reads.Ssbo:x} t {reads.Sampled:x} images {reads.Images != 0}"));
        if (st != OracleStates[0]) return;
        OracleAirAllocates(r, s, depth);
        OracleQuiet();
        OracleSitsOut(r, "the air's dust", VkSit.AirDust, 0, () => VkAirRecord(r.Cl, s, c, OracleImage(r.Vk, "mask"), dust: true, 0, 0, default, default, default, 0f, r.View, r.Proj,
                                                                              r.Viewport, OracleNear, OracleFar, out bool laid) && !laid);
    }

    /// <summary>The air's blocks and sets take nothing from the heap.</summary>
    private static void OracleAirAllocates(OracleRun r, VkAirState s, ImageId depth)
    {
        Frames(2);
        AllocMark before = AllocMark.Start();
        int sat = Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(sat == 0 && took == 0, $"the air allocates nothing ({took} bytes over 8 frames, {sat} sat out)");
        VkArenaRewind();

        int Frames(int n)
        {
            int sat = 0;
            BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
            ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
            for (int f = 0; f < n; f++)
            {
                VkArenaRewind();
                var room = new VkSetRoom(ub, sb, tb, ib);
                RustAlloyFogBindSet march = room[0], own = room[1];
                if (!VkAirDustDispatch(s, default, default, depth, r.Viewport, OracleNear, OracleFar, &march, out RustAlloyStaged at)) sat++;
                VkAirLiftOwn(s, s.DustUpProg!, depth, ref own);
                var reads = default(RustAlloyReads);
                RustAlloyAirTerms t = VkAirTerms(r.View, r.Proj, f, r.Viewport, OracleNear, OracleFar, out RustAlloyFeatTerms feat);
                VkAirStageGfx(r.Vk, s.Ribbons, SsboSlots.AirRibbons, in t, &feat, ref at.Pass, 4, 7, ref reads, out RustAlloyAirDraw a);
                VkAirStageGfx(r.Vk, s.Parts, SsboSlots.AirParts, in t, &feat, ref at.Pass, 4, 7, ref reads, out RustAlloyAirDraw b);
                if (a.LooseAt < 0 || b.LooseAt < 0) sat++;
            }
            return sat;
        }
    }
}
