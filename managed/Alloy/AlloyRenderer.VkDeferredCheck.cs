using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Every set-0 binding the deferred dispatches may declare, by kind, written out by hand from
    /// <c>cx_deferred_cs</c>, <c>cx_defshadow_cs</c> and the air dust stages, whose march reads the sun's shadow and the fog -- the contract <see cref="VkDefBindFill"/> implements. A
    /// stage that decorates one not listed here is a descriptor the host leaves unwritten.</summary>
    private static readonly (VkBindKind Kind, uint[] Bindings)[] VkDefContract =
    [
        (VkBindKind.UniformBlock, [UboSlots.Pass, UboSlots.ProbeSh, UboSlots.Deferred, VkGlsl.LooseBinding, UboSlots.Impulses]),
        (VkBindKind.StorageBlock, [SsboSlots.Draw, SsboSlots.DrawIdx, SsboSlots.Lights, SsboSlots.ClusterCount,
                                   SsboSlots.ClusterIdx, SsboSlots.Movers, SsboSlots.Chart,
                                   SsboSlots.DeferredStats, SsboSlots.Air]),
        (VkBindKind.Sampled, [TextureSlots.LocalShadow, TextureSlots.Gbuf0, TextureSlots.Gbuf1, TextureSlots.Gbuf2,
                              TextureSlots.MoverOcc, TextureSlots.GbufDepth, TextureSlots.ShadowVis, TextureSlots.ShadowKey,
                              TextureSlots.LocalShadowDyn, TextureSlots.LocalShadowRaw, TextureSlots.LocalShadowDynRaw,
                              LightmapBake.UnitA, LightmapBake.UnitB, LightmapBake.UnitC,
                              TextureSlots.SunShadow, TextureSlots.SunShadowDyn, TextureSlots.SunShadowRaw,
                              TextureSlots.SunShadowDynRaw, TextureSlots.VFog, TextureSlots.LightVol,
                              TextureSlots.SkyMap, TextureSlots.WetMap, TextureSlots.CoverEsm, Weather.ShelterUnit]),
        (VkBindKind.StorageImage, [0, 1]),
    ];

    /// <summary>The deferred path's three compute stages translated and compiled off the device. Oracles: shaderc's
    /// own verdict on each text; <see cref="VkDefContract"/>, a hand-written binding list, against what the
    /// translator gathered; the GLSL's own image-format qualifiers against the formats the pass allocates; and the
    /// compiled module's loose block against the translator's member list, a second artifact.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkDeferredSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkDeferredSelfCheck");
        check.Expect(!NeedsSurfaceRecords(0, false, false, false) && NeedsSurfaceRecords(1, false, false, false)
            && NeedsSurfaceRecords(0, true, false, false) && NeedsSurfaceRecords(0, false, true, false)
            && NeedsSurfaceRecords(0, false, false, true) && NeedsSurfaceRecords(0, false, false, false, true),
            "only a frame with no light, film, debt, tile volume or deferred sun can discard the three surface records");
        for (int mask = 0; mask < 64; mask++)
        {
            bool reader = NeedsDecalRecord((mask & 1) != 0, (mask & 2) != 0, (mask & 4) != 0, (mask & 8) != 0);
            bool full = FullLightRecord(reader, (mask & 16) != 0, (mask & 32) != 0, 1728, 985);
            check.Expect(reader == ((mask & 15) == 9) && full == (mask == 9 || mask >= 16),
                $"the walk keeps a full record for fallback decals and external stages (mask {mask})");
        }
        check.Expect(FullLightRecord(false, false, false, 1, 1), "a one-pixel viewport never aliases the unused record");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the Vulkan deferred path builds its stages at its first frame"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }

        string def = ShaderStages.Source(DeferredLights.ShdCs), sh = ShaderStages.Source(DeferredShadows.ShdCs),
               sun = ShaderStages.Source(ShdDefSunCs), fol = ShaderStages.Source(ShdOitFolCs);
        check.Expect(def.Contains("layout(rgba16f, binding = 0) uniform image2D uHdr;")
                  && def.Contains("layout(rgba32ui, binding = 1) uniform writeonly uimage2D uLightRec;"),
            "the walk stores into an rgba16f scene colour and an rgba32ui light record, the formats the pass allocates");
        check.Expect(sun.Contains("layout(rgba16f, binding = 0) uniform image2D uHdr;")
                  && sun.Contains("cxFragNormal = (g.flags & CX_GB_NORMALMAP) != 0u;"),
            "the deferred sun pass stores into rgba16f uHdr and honours the G-buffer normal-map flag");
        check.Expect(fol.Contains("layout(rgba16f, binding = 0) uniform image2D uAccum;")
                  && fol.Contains("layout(binding = 3) uniform sampler2D uFolAlbedo;")
                  && fol.Contains("layout(binding = 4) uniform sampler2D uFolNormal;"),
            "the OIT foliage light pass reads uFolAlbedo/uFolNormal and accumulates into rgba16f uAccum");
        check.Expect(sh.Contains("layout(rgba8, binding = 0) uniform writeonly image2D uOutVis;")
                  && sh.Contains("layout(rg32ui, binding = 1) uniform writeonly uimage2D uOutKey;"),
            "the record writer stores into an rgba8 visibility lane and an rg32ui key, the formats the pass allocates");
        string dust = ShaderStages.Source(AirScene.ShdCs), up = ShaderStages.Source(AirScene.DustUpFs);
        check.Expect(dust.Contains("layout(rgba16f, binding = 0) uniform writeonly image2D uAirOut;")
                  && dust.Contains("layout(rg32f, binding = 1) uniform writeonly image2D uAirDepth;")
                  && up.Contains("layout(binding = 8) uniform sampler2D uAirDust;")
                  && up.Contains("layout(binding = 9) uniform sampler2D uAirDepth;")
                  && !up.Contains("fragReact", StringComparison.Ordinal),
            "the air dust stage stores into rgba16f/rg32f block images the lay-over stage samples without stamping a reactive mask, the formats the pass allocates");

        foreach ((string Ref, string? Define, string Label) s in (ReadOnlySpan<(string, string?, string)>)
                 [(DeferredLights.ShdCs, null, "deferred walk"), (DeferredLights.ShdCs, "CX_FILM_PASS 1", "deferred film"),
                  (ShdDefSunCs, null, "deferred sun"),
                  (ShdOitFolCs, null, "oit foliage light"),
                  (ShdOitFolCs, VkDefWave, "oit foliage light (wave)"),
                  (DeferredShadows.ShdCs, null, "deferred shadow record"),
                  (MoverDebt.ShdCs, null, "mover debt"), (MoverDebt.ApplyCs, null, "mover debt apply"),
                  (AirScene.ShdCs, VkAirDiv, "air dust")])
        {
            if (VkDefText(s.Ref, s.Define, s.Label, log) is not ({ } t, { } src)) { check.Expect(false, $"{s.Label}: its record contract holds"); continue; }
            if (t.Error != null) { check.Expect(false, $"{s.Label} translates -- {t.Error}"); continue; }
            byte[]? spirv = VulkanToolchain.Compile(VkBackend.Translate(t.Cs), s.Label, ShaderStage.Compute, out string e);
            check.Expect(spirv != null, $"{s.Label} compiles for Vulkan -- {e}");
            if (spirv == null) continue;
            foreach (VkOpaque o in t.Opaques)
            {
                if (o.Set != 0) continue;
                uint[]? listed = Array.Find(VkDefContract, r => r.Kind == o.Kind).Bindings;
                check.Expect(listed != null && Array.IndexOf(listed, o.Binding) >= 0,
                    $"{s.Label}: {o.Name} declares {o.Kind} binding {o.Binding}, which VkDefBindFill has no row for");
            }
            // the apply stage walks no light, and the air dust stage reads the lamps from its own buffer, so the lighting libraries' loose terms are not its to carry
            if (s.Ref is MoverDebt.ApplyCs or AirScene.ShdCs) continue;
            var names = new List<string>(t.Loose.Count);
            foreach (VkLoose u in t.Loose) names.Add(u.Name);
            var block = VkSpirv.Block(spirv, 0, VulkanToolchain.UniformBase + VkGlsl.LooseBinding, names);
            check.Expect(block is { } b && b.Members.Count == names.Count,
                $"{s.Label}'s compiled loose block carries every one of the {names.Count} members the translator gathered");
            if (s.Ref == ShdDefSunCs)
            {
                foreach (string term in (ReadOnlySpan<string>)["uMaterial", "uSunMedia"])
                    check.Expect(names.Contains(term), $"{s.Label}'s loose block carries {term}, which the per-frame fill writes");
                check.Expect(t.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Deferred),
                    $"{s.Label} reads the CxDeferred block the pass stages");
                continue;
            }
            if (s.Ref == ShdOitFolCs)
            {
                foreach (string term in (ReadOnlySpan<string>)["uLocalCubes", "uMaterial", "uLightOcc", "uLightVolMap", "uLightVolLive", "uWeather", "uWeatherLook", "uDisplayBlend", "uSkyTerm"])
                    check.Expect(names.Contains(term), $"{s.Label}'s loose block carries {term}, which the per-frame fill writes");
                check.Expect(t.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Deferred),
                    $"{s.Label} reads the CxDeferred block the pass stages");
                continue;
            }
            foreach (string term in (ReadOnlySpan<string>)["uLocalCubes", "uMaterial", "uLightOcc", "uLmMovers"])
                check.Expect(names.Contains(term), $"{s.Label}'s loose block carries {term}, which the per-frame fill writes");
            if (s.Ref == DeferredShadows.ShdCs)
                foreach (string term in (ReadOnlySpan<string>)["uRect", "uInvVp", "uProj", "uShSize", "uShRes"])
                    check.Expect(names.Contains(term), $"{s.Label}'s loose block carries {term}, which the per-frame fill writes");
            else
                check.Expect(t.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Deferred),
                    $"{s.Label} reads the CxDeferred block the pass stages");
        }
        foreach ((string Vs, string Fs, string? Define, string Label) g in (ReadOnlySpan<(string, string, string?, string)>)
                 [(AirScene.PartVs, AirScene.PartFs, null, "air particles"),
                  (AirScene.RibbonVs, AirScene.RibbonFs, null, "air ribbons"),
                  ("cx_fullscreen_v", AirScene.DustUpFs, VkAirDiv, "air dust up")])
        {
            string fsSrc = ShaderSource.Get(g.Fs + ".glsl");
            if (g.Define != null) fsSrc = ShaderStages.WithDefine(fsSrc, g.Define);
            VkProgramText gt = WorldDepth.Translate(ShaderResource.Tokens(ShaderSource.Get(g.Vs + ".glsl")),
                                                    ShaderResource.Tokens(fsSrc), VkPrograms.Units);
            check.Expect(gt.Error == null, $"{g.Label} translates -- {gt.Error}");
            if (gt.Error != null) continue;
            byte[]? vsSpv = VulkanToolchain.Compile(VkBackend.Translate(gt.Vs), g.Label + " vs", ShaderStage.Vertex, out string ve);
            byte[]? fsSpv = VulkanToolchain.Compile(VkBackend.Translate(gt.Fs), g.Label + " fs", ShaderStage.Fragment, out string fe);
            check.Expect(vsSpv != null, $"{g.Label} VS compiles for Vulkan -- {ve}");
            check.Expect(fsSpv != null, $"{g.Label} FS compiles for Vulkan -- {fe}");
        }
        CX.Rhi.BufferId lights = new(1), counts = new(2), idx = new(3), movers = new(4);
        check.Expect(VkLitTable(SsboSlots.Lights, false, lights, counts, idx, movers) == lights
                  && VkLitTable(SsboSlots.ClusterCount, false, lights, counts, idx, movers) == counts
                  && VkLitTable(SsboSlots.ClusterIdx, false, lights, counts, idx, movers) == idx
                  && VkLitTable(SsboSlots.Movers, false, lights, counts, idx, movers) == movers,
                     "a forward-lit stage of the world frame walks the frame's lights and froxel table");
        check.Expect(VkLitTable(SsboSlots.Lights, true, lights, counts, idx, movers) == null
                  && VkLitTable(SsboSlots.ClusterCount, false, lights, default, idx, movers) == null
                  && VkLitTable(SsboSlots.Draw, false, lights, counts, idx, movers) == null,
                     "a capture, a frame with no table and every other binding keep the stand-in");
        check.Expect(RustHost.cxrs_alloy_light_grid_abi_size(0) == (nuint)sizeof(RustAlloyClusterFrame)
                  && RustHost.cxrs_alloy_light_grid_abi_size(1) == (nuint)sizeof(RustAlloyVolumeFrame)
                  && RustHost.cxrs_alloy_light_grid_abi_size(2) == (nuint)sizeof(RustAlloyLightGridOut)
                  && RustHost.cxrs_alloy_light_grid_abi_size(3) == (nuint)sizeof(RustAlloyLightGridView),
                     "the light grid's mirrors are the sizes Rust reads");
        check.Expect(RustHost.cxrs_alloy_oit_abi_size(0) == (nuint)sizeof(RustAlloyOitFrame)
                  && RustHost.cxrs_alloy_oit_abi_size(1) == (nuint)sizeof(RustAlloyOitFoliageFrame)
                  && RustHost.cxrs_alloy_oit_abi_size(2) == (nuint)sizeof(RustAlloyOitOut),
                     "the OIT composite's and foliage walk's mirrors are the sizes Rust reads");
        check.Expect(RustHost.cxrs_alloy_cover_abi_size(0) == (nuint)sizeof(RustAlloyCoverArm)
                  && RustHost.cxrs_alloy_cover_abi_size(1) == (nuint)sizeof(RustAlloyCoverFrame)
                  && RustHost.cxrs_alloy_cover_abi_size(2) == (nuint)sizeof(RustAlloyCoverOut),
                     "the coverage layer's mirrors are the sizes Rust reads");
        check.Expect(RustHost.cxrs_alloy_ssr_abi_size(0) == (nuint)sizeof(RustAlloySsrArm)
                  && RustHost.cxrs_alloy_ssr_abi_size(1) == (nuint)sizeof(RustAlloySsrFrame)
                  && RustHost.cxrs_alloy_ssr_abi_size(2) == (nuint)sizeof(RustAlloySsrOut),
                     "the reflections' mirrors are the sizes Rust reads");
        check.Expect(RustHost.cxrs_alloy_hdr_space_abi_size() == (nuint)sizeof(RustAlloyHdrSpaceOut),
                     "the HDR colour-space bracket's mirror is the size Rust reads");
        check.Expect(RustHost.cxrs_alloy_probe_abi_size(0) == (nuint)sizeof(RustAlloyProbeLayout)
                  && RustHost.cxrs_alloy_probe_abi_size(1) == (nuint)sizeof(RustAlloyProbeFrame)
                  && RustHost.cxrs_alloy_probe_abi_size(2) == (nuint)sizeof(RustAlloyProbeOut)
                  && RustHost.cxrs_alloy_probe_abi_size(3) == (nuint)sizeof(RustAlloyProbeView),
                     "the environment probe's mirrors are the sizes Rust reads");
        log.Info(check.Ok ? "AlloyRenderer.VkDeferredSelfCheck: passed" : "AlloyRenderer.VkDeferredSelfCheck: FAILED");
    }
}
