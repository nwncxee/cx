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

    /// <summary>What a dispatch's declarations were resolved to: each slot's kind, and what a sampler falls back to.</summary>
    private static void OracleDispatchPlan(OracleRun r, string name, VkDefStage st)
    {
        VkDefBindPlan p = st.Plan ??= VkDefBindPlan.Build(st);
        var sb = new StringBuilder();
        foreach (VkDefUboEntry e in p.Ubos) sb.Append(CultureInfo.InvariantCulture, $"u{e.Binding}={e.Kind}; ");
        foreach (VkDefSsboEntry e in p.Ssbos) sb.Append(CultureInfo.InvariantCulture, $"s{e.Binding}={e.Kind}; ");
        foreach (VkDefSampledEntry e in p.Sampled) sb.Append(e.Kind).Append(' ').Append(OracleEntry(in e.Fallback, st.Opaques));
        foreach (VkDefImageEntry e in p.Images) sb.Append(CultureInfo.InvariantCulture, $"i{e.Binding}={(e.IsSlot0 ? "first" : "second")}; ");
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

    /// <summary>What a dispatch reads beside the frame's own, as <see cref="VkDefBindFill"/> takes it.</summary>
    private readonly record struct OracleReads(ImageId Hist = default, bool Shadow = false, bool MoverOcc = false, bool Depth = true, ImageId LightVol = default,
                                               ImageId FolAlbedo = default, ImageId FolNormal = default);

    /// <summary>One dispatch's set, its loose block at <paramref name="loose"/>.</summary>
    private static void OracleDispatchBind(OracleRun r, string name, VkDefStage st, ImageId img0, ImageId img1, int loose, int pass, OracleReads reads = default)
    {
        r.To.Check.Expect(loose >= 0 && pass >= 0, $"{name}'s blocks fit the arena");
        (r.Loose, r.Pass, r.LooseLen) = (loose, pass, st.Block.Length);
        var ubo = new BufferBinding[UboSlots.Budget];
        var ssbo = new BufferBinding[SsboSlots.Budget];
        var tex = new ImageBinding[VkBackend.SampledSlots];
        var img = new ImageBinding[VkBackend.ImageSlots];
        (int nu, int ns, int nt, int ni) = VkDefBindFill(st, img0, img1, loose, pass, _vkc.Slots, ubo, ssbo, tex, img, reads.Hist, reads.Shadow, reads.MoverOcc, reads.Depth,
                                                         reads.LightVol, reads.FolAlbedo, reads.FolNormal);
        r.To.Say("bind", name, OracleBinds(r, ubo.AsSpan(0, nu), ssbo.AsSpan(0, ns), tex.AsSpan(0, nt), img.AsSpan(0, ni)));
    }

    private static readonly string[] OracleDefNames = ["shadow record", "walk", "film", "mover debt", "sun", "walk in loop", "walk by wave", "film by wave"];

    private static void OracleDispatches(OracleRun r)
    {
        var def = new List<(int Slot, string Name, VkDefStage St)>();
        for (int k = 0; k < OracleDefNames.Length; k++)
        {
            uint slot = (uint)k;
            string name = "deferred " + OracleDefNames[k];
            if (OracleDispatch(r, name, () => VkDefReflection(SlotPrograms.Dispatch(r.Vk, RustHost.PassDeferred, slot, new ProgAt(Wave: slot >= 6)))) is { } st) def.Add((k, name, st));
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
                    int at = -1;
                    r.To.Taps(name, () => at = VkOitFoliageBlock(f, st.Full, r.Viewport, OracleNear, OracleFar, st.DisplayBlend));
                    OracleDispatchBind(r, name, f, OracleImage(r.Vk, "blended colour"), default, at, VkArenaPass(),
                                       new OracleReads(Depth: false, LightVol: st.Full ? _vkLightVol.Image : default, FolAlbedo: _vkOit.FolAlbedo, FolNormal: _vkOit.FolNormal));
                }
            OracleLightTables(r, st, volume, table);
            OracleFog(r, st, fog);
            OracleAir(r, st, air);
        }
    }

    /// <summary>One stage of the deferred frame as <see cref="VkDeferred"/> fills and binds it.</summary>
    private static void OracleDeferred(OracleRun r, OracleState st, int slot, string name, VkDefStage s)
    {
        VkDeferredState d = _vkdef;
        VkColourState c = _vkc;
        Matrix4x4 view = r.View, proj = r.Proj;
        r.To.Check.Expect(Matrix4x4.Invert(r.Vp, out Matrix4x4 inv), "the view inverts");
        bool walk = slot is RustHost.DefSlotWalk or RustHost.DefSlotInLoop or RustHost.DefSlotWave, film = slot is RustHost.DefSlotFilm or RustHost.DefSlotWaveFilm;
        bool vol = st.Full && (walk || film);
        var map = new Vector4(-3f, 5f, 0.5f, 0.25f);
        int loose = -1, pass = -1;
        r.To.Taps(name, () => VkDefBlocks(s, slot == RustHost.DefSlotShadow, r.Viewport, OracleNear, OracleFar, in inv, in proj, in view, 640, 360, 2, st.Full ? 37 : 0, st.Full ? 2 : 0,
                                          out loose, ref pass, count: walk && st.Full, moverOccOn: walk && st.Gbuf, lightVol: vol && walk ? map : default, cutLights: vol,
                                          sunMedia: slot == RustHost.DefSlotSun ? 0f : 1f));
        (ImageId a, ImageId b) = slot == RustHost.DefSlotShadow ? (d.ShVis, d.ShKey) : slot == RustHost.DefSlotDebt ? (d.MoverOcc, default)
                               : slot == RustHost.DefSlotSun ? (c.Hdr, default) : (c.Hdr, d.LightRec);
        OracleDispatchBind(r, name, s, a, b, loose, pass, walk ? new OracleReads(Shadow: st.Full, MoverOcc: st.Gbuf, LightVol: vol ? _vkLightVol.Image : default) : new OracleReads());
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
            int loose = -1, pass = -1;
            r.To.Taps(name, () => VkLightVolBlocks(in v, r.Viewport, OracleNear, OracleFar, out loose, ref pass));
            OracleDispatchBind(r, name, fill, volume.Image, default, loose, pass, new OracleReads(Depth: false));
        }
        if (table.Build is not { } b || st.Oit) return;
        var t = new AlloyLights.BuildTerms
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
        int loose = -1, pass = -1, sum = -1;
        r.To.Taps($"fog, {st.Name}", () => VkFogBlocks(fog, l, m, in t, r.Viewport, OracleNear, OracleFar, _vkc.ArenaUsed, out loose, out pass, out sum));
        OracleDispatchBind(r, $"fog light, {st.Name}", l, cur, default, loose, pass, new OracleReads(Hist: prev));
        OracleDispatchBind(r, $"fog sum, {st.Name}", m, cur, total, sum, pass);
    }

    private static void OracleAir(OracleRun r, OracleState st, VkAirState s)
    {
        if (s.Dust is not { } dust || s.DustUpProg is not { } up) return;
        VkColourState c = _vkc;
        ImageId depth = OracleImage(r.Vk, "scene depth copy");
        int loose = -1, pass = -1;
        r.To.Taps($"air dust, {st.Name}", () => VkAirDustBlocks(s, dust, new Vector4(0.6f, 0.8f, 3.5f, 0.75f), new Vector4(-11f, -7f, 83f, 61f), r.Viewport, OracleNear, OracleFar, out loose, ref pass));
        (r.Loose, r.Pass, r.LooseLen) = (loose, pass, dust.Block.Length);
        (int nu, int ns, int nt, int ni) = VkAirBindCompute(s, c, dust, s.DustLo, depth, loose, pass);
        r.To.Say("bind", $"air dust, {st.Name}", OracleBinds(r, s.MarchUbo.AsSpan(0, nu), s.MarchSsbo.AsSpan(0, ns), s.MarchSampled.AsSpan(0, nt), s.MarchImages.AsSpan(0, ni)));
        (nu, ns, nt) = VkAirBindDustUp(s, c, up, depth);
        r.To.Say("bind", $"air dust lift, {st.Name}", OracleBinds(r, s.LiftUbo.AsSpan(0, nu), s.LiftSsbo.AsSpan(0, ns), s.LiftSampled.AsSpan(0, nt), default));
        var reads = default(RustAlloyReads);
        foreach ((string name, VkAirGfxSlot g, uint slot) in ((string, VkAirGfxSlot, uint)[])[("air ribbons", s.Ribbons, SsboSlots.AirRibbons), ("air particles", s.Parts, SsboSlots.AirParts)])
        {
            RustAlloyAirDraw d = default;
            r.To.Taps($"{name}, {st.Name}", () => VkAirStageGfx(r.Vk, g, c, slot, r.View, r.Proj, 4.75f, r.Viewport, OracleNear, OracleFar, ref pass, 4, 7, ref reads, out d));
            r.To.Say("own", $"{name}, {st.Name}", string.Create(CultureInfo.InvariantCulture, $"{d.Verts} x {d.Insts}{(d.React != 0 ? " reactive" : "")}, {d.LooseLen} bytes: s{d.Storage.Slot}={OracleBufferText(r, d.Storage)}"));
        }
        r.To.Say("reads", $"air, {st.Name}", string.Create(CultureInfo.InvariantCulture, $"u {reads.Ubo:x} s {reads.Ssbo:x} t {reads.Sampled:x} images {reads.Images != 0}"));
    }
}
