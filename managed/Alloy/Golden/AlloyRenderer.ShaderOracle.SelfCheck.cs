using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;
using Case = CX.Alloy.ShaderOracle.Case;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Every program the renderer builds from the text it ships, by the composition its own build uses, once per
    /// value a device can give it: wave operations or none, both group sizes, packed or wide bloom, each SMAA preset. In
    /// the order the table records them.</summary>
    internal static IEnumerable<Case> ShaderOracleCases(ExtenderLog log)
    {
        foreach (ProgId id in Enum.GetValues<ProgId>())
            yield return Case.Pair($"world {id}", SlotPrograms.Text(id, log));
        yield return OracleHook(log);
        foreach (Case c in OracleDispatches()) yield return c;
        foreach (Case c in OraclePlainDispatches()) yield return c;
        foreach (Case c in OracleEffects(log)) yield return c;
        foreach (Case c in OraclePost()) yield return c;
        foreach (Case c in OracleGui(log)) yield return c;
        foreach (Case c in OracleSkyEngine(log)) yield return c;
    }

    /// <summary>The lit stage with a hak's display hook in it, whose <c>inc_standard</c> is the bridge's stand-in.</summary>
    private static Case OracleHook(ExtenderLog log)
    {
        var saved = ShaderResource.FreshLooseOverride;
        try
        {
            ShaderResource.FreshLooseOverride = (r, type) => type == ShaderResource.ResTypeShd && r == "cx_lit_hooks"
                ? System.Text.Encoding.UTF8.GetBytes("#include \"inc_standard\"\nvec3 CxDisplayHook(vec3 c) { return c * vec3(1.0, 0.5, 0.25); }\n") : null;
            return Case.Pair("world Lit under a hak's display hook", SlotPrograms.Text(ProgId.Lit, log));
        }
        finally { ShaderResource.FreshLooseOverride = saved; }
    }

    /// <summary>Program <paramref name="id"/> by the renderer's own ladder, each text it tries compiled and then offered to
    /// <see cref="RustHost.ProgTaker"/>: what drew, or null.</summary>
    internal static string? ShaderOracleBuild(ProgId id, bool allowEmbeddedFallback)
        => SlotPrograms.Get(null, (uint)id, allowEmbeddedFallback ? 0 : RustHost.ProgGetNoFallback) is { Made: true } got
            ? got.Embedded ? "the embedded program" : "the program" : null;

    private static Case OracleSlot(string name, byte pass, uint slot, ProgAt at = default) => Case.Compute("compute " + name, SlotPrograms.Text(pass, slot, at));

    /// <summary>The dispatches a resource may override.</summary>
    private static IEnumerable<Case> OracleDispatches()
    {
        foreach (bool w in (bool[])[false, true])
        {
            string on = w ? " [CX_WALK_WAVE 1]" : "";
            yield return OracleSlot(DeferredShadows.ShdCs + on, RustHost.PassDeferred, RustHost.DefSlotShadow, new ProgAt(Wave: w));
            yield return OracleSlot(DeferredLights.ShdCs + on, RustHost.PassDeferred, w ? RustHost.DefSlotWave : RustHost.DefSlotWalk);
            yield return OracleSlot($"{DeferredLights.ShdCs} [CX_FILM_PASS 1{(w ? ", CX_WALK_WAVE 1" : "")}]", RustHost.PassDeferred, w ? RustHost.DefSlotWaveFilm : RustHost.DefSlotFilm);
            yield return OracleSlot($"{DeferredLights.ShdCs} [CX_KIND_WALK 1{(w ? ", CX_WALK_WAVE 1" : "")}]", RustHost.PassDeferred, w ? RustHost.DefSlotKindWave : RustHost.DefSlotKind);
            yield return OracleSlot(MoverDebt.ShdCs + on, RustHost.PassDeferred, RustHost.DefSlotDebt, new ProgAt(Wave: w));
            yield return OracleSlot(ShdOitFolCs + on, RustHost.PassOit, w ? RustHost.OitSlotFoliageWave : RustHost.OitSlotFoliage);
            yield return OracleSlot($"{Weather.ShdWeatherCull} [CX_WX_REC_CAP {VkWxRecCap}u{(w ? ", CX_WX_WAVE 1" : "")}]", RustHost.PassWeather, 0, new ProgAt(Wave: w));
        }
        yield return OracleSlot(DeferredLights.ShdCs + " [CX_SH_INLOOP 1]", RustHost.PassDeferred, RustHost.DefSlotInLoop);
        yield return OracleSlot("cx_bakeenc_c [CX_BAKEENC_LAYER 1]", RustHost.PassLightmap, RustHost.LightmapSlotEncoder);
        yield return Case.Compute("compute cx_probe_ggx", SlotPrograms.Text(RustHost.PassProbe, 1)) with { PushTail = ["uLevel"] };
        yield return OracleSlot($"{AirScene.ShdCs} [CX_AIR_DIV {AirScene.DustDiv}]", RustHost.PassAir, RustHost.AirSlotDust);
        yield return OracleSlot(MoverDebt.ApplyCs, RustHost.PassOwned, (uint)ProgOwned.MoverApply);
        yield return OracleSlot(ShdDefSunCs, RustHost.PassDeferred, RustHost.DefSlotSun);
        yield return OracleSlot(AlloyLights.ShdClusterCs, RustHost.PassLightGrid, RustHost.LightGridSlotCluster);
        yield return OracleSlot(ShdLightVol, RustHost.PassLightGrid, RustHost.LightGridSlotVolume);
        yield return OracleSlot("cx_probe_box_c", RustHost.PassProbe, 0);
        yield return OracleSlot("cx_probe_sh", RustHost.PassProbe, 2);
        yield return OracleSlot(SkyView.Shd, RustHost.PassSkyView, 0);
        foreach ((string resref, ProgOwned slot) in new[]
        {
            (FluidWater.ShdFftInitCs, ProgOwned.FftInit), (FluidWater.ShdFftSpecCs, ProgOwned.FftSpec), (FluidWater.ShdFftHCs, ProgOwned.FftH),
            (FluidWater.ShdFftVCs, ProgOwned.FftV), (FluidWater.ShdFftPackCs, ProgOwned.FftPack), (FluidWater.ShdObsCs, ProgOwned.Obstacle),
            (FluidWater.ShdObsDiffCs, ProgOwned.ObsDiffuse), (FluidWater.ShdObsApplyCs, ProgOwned.ObsApply), (FluidWater.ShdFlowIterCs, ProgOwned.FlowIter),
            (FluidWater.ShdFlowGradCs, ProgOwned.FlowGrad), (FluidWater.ShdNsAdvCs, ProgOwned.NsAdvect), (FluidWater.ShdNsDivCs, ProgOwned.NsDivergence),
            (FluidWater.ShdNsSorCs, ProgOwned.NsSor), (FluidWater.ShdNsPrjCs, ProgOwned.NsProject), (FluidWater.ShdRipCs, ProgOwned.Ripple),
            (FluidWater.ShdWetCs, ProgOwned.GroundWet), (FluidWater.ShdPartCs, ProgOwned.Particles), (FluidWater.ShdBobCs, ProgOwned.Bob),
        })
            yield return OracleSlot(resref, RustHost.PassOwned, (uint)slot);
        yield return OracleSlot(FogVolume.ShdLightCs, RustHost.PassFog, VkFogSlotLight);
        yield return OracleSlot(FogVolume.ShdSumCs, RustHost.PassFog, VkFogSlotSum);
        yield return OracleSlot(Weather.ShdSplashCs, RustHost.PassOwned, (uint)ProgOwned.SplashPre);
        foreach ((string resref, byte slot) in new[]
        {
            ("cx_wx_scat_c", RustHost.WxSlotScatter), ("cx_wx_int_c", RustHost.WxSlotIntegrate), ("cx_wx_shel_c", RustHost.WxSlotShelter),
            ("cx_wx_noise_c", RustHost.WxSlotNoise), ("cx_wx_ripl_c", RustHost.WxSlotRipple), ("cx_wx_snowdn_c", RustHost.WxSlotSnowDown),
            ("cx_wx_snowblur_c", RustHost.WxSlotSnowBlur), ("cx_wx_clump_c", RustHost.WxSlotClump),
        })
            yield return OracleSlot(resref, RustHost.PassWxSurface, slot);
        yield return OracleSlot("cx_snowsheet_c", RustHost.PassSnowSheet, RustHost.SheetSlotVertices);
        yield return OracleSlot("grass scatter", RustHost.PassOwned, (uint)ProgOwned.GrassScatter);
        yield return OracleSlot("grass tufts", RustHost.PassOwned, (uint)ProgOwned.GrassTufts);
    }

    private static Case OraclePlain(string name, byte pass, uint slot, ProgAt at = default) => Case.Raw("plain " + name, SlotPrograms.Text(pass, slot, at).Cs);

    /// <summary>The dispatches written in Vulkan GLSL, which only the backend's own respelling reaches.</summary>
    private static IEnumerable<Case> OraclePlainDispatches()
    {
        yield return OraclePlain("frustum cull", RustHost.PassCull, RustHost.CullSlotCull);
        yield return OraclePlain("rank sort", RustHost.PassCull, RustHost.CullSlotSort);
        yield return OraclePlain("hi-Z level", RustHost.PassCull, RustHost.CullSlotHiZ);
        yield return OraclePlain("hi-Z first level", RustHost.PassCull, RustHost.CullSlotHiZFirst);
        yield return OraclePlain("caster cull", RustHost.PassCasterGather, RustHost.GatherSlotView);
        yield return OraclePlain("layered caster cull", RustHost.PassCasterGather, RustHost.GatherSlotLayer);
        yield return OraclePlain("ssao half depth", RustHost.PassSsao, SsaoPassVk.SlotHalfDepth);
        yield return Case.Raw("plain halo occlusion", ShaderSource.Get(Halos.OccCs + ".glsl"));
        yield return Case.Raw("plain frame tap copy", FrameTap.ReadbackCs(FrameTap.ColourWords));
        yield return OraclePlain("spd", RustHost.PassSsr, RustHost.SsrSlotMip);
        yield return OraclePlain("spd hi-Z", RustHost.PassSsr, RustHost.SsrSlotHiZ);
        yield return OraclePlain("spd half hi-Z", RustHost.PassSsr, RustHost.SsrSlotHiZHalf);
        yield return OraclePlain("spill", RustHost.PassOwned, (uint)ProgOwned.Spill);
        foreach (int group in (int[])[8, 16])
        {
            yield return OraclePlain($"oit resolve [group {group}]", RustHost.PassOit, RustHost.OitSlotComposite, new ProgAt(group));
            yield return OraclePlain($"display encode [group {group}]", RustHost.PassHdrSpace, RustHost.HdrSpaceSlot, new ProgAt(group));
            yield return OraclePlain($"ssr dry scan [group {group}]", RustHost.PassSsr, RustHost.SsrSlotDry, new ProgAt(group));
            foreach (Format f in (Format[])[PackedColour.Packed, PackedColour.Wide])
                yield return OraclePlain($"bloom [group {group}, {f}]", RustHost.PassBloom, RustHost.BloomSlotChain, PostChainVk.BloomAt(f, group));
        }
    }

    /// <summary>The effect draws: halos, beams, particles, weather, storm, air, fluid, the bake, casters and SSAO.</summary>
    private static IEnumerable<Case> OracleEffects(ExtenderLog log)
    {
        foreach ((string name, ProgEffect id) in new[]
        {
            ("halos", ProgEffect.Halos), ("highlight glow", ProgEffect.HighlightGlow), ("beams", ProgEffect.Beams),
            ("particles", ProgEffect.Particles), ("particle velocity", ProgEffect.ParticleMotion),
            ("particle effects", ProgEffect.ParticleEffect),
            ("rain", ProgEffect.Rain), ("rain mesh", ProgEffect.RainMesh),
            ("snow", ProgEffect.Snow), ("snow mesh", ProgEffect.SnowMesh),
            ("splashes", ProgEffect.Splashes), ("weather velocity", ProgEffect.RainMotion),
            ("storm sky", ProgEffect.StormSky), ("storm bolts", ProgEffect.StormBolts),
            ("air particles", ProgEffect.AirParticles), ("air ribbons", ProgEffect.AirRibbons), ("air dust up", ProgEffect.AirDustUp),
            ("fluid splash", ProgEffect.FluidSplash), ("spill velocity", ProgEffect.SpillMotion), ("fluid underwater", ProgEffect.FluidUnderwater),
            ("near snow surface", ProgEffect.SnowSheet), ("near snow surface depth", ProgEffect.SnowSheetDepth),
        })
        {
            VkProgramText t = SlotPrograms.Text(id, log);
            yield return id is ProgEffect.RainMesh or ProgEffect.SnowMesh ? Case.Mesh("effect " + name, t) : Case.Pair("effect " + name, t);
        }
        VkProgramText bake = SlotPrograms.Gl(ProgEffect.LightmapBake, log);   // its geometry stage comes in the compute field
        yield return Case.Pair("effect lightmap bake", SlotPrograms.Vulkan(ProgEffect.LightmapBake, bake), bake.Cs);
        yield return Case.Pair("effect casters", SlotPrograms.Text(ProgEffect.CasterDepth, log));
        yield return Case.Pair("effect masked casters", SlotPrograms.Text(ProgEffect.CasterMasked, log));
        yield return Case.Pair("effect ssao", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotVisibility));
        yield return Case.Pair("effect ssao blur", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotBlur));
        yield return Case.Pair("effect ssao accumulate", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotAccumulate));
        yield return Case.Pair("effect camera velocity", SlotPrograms.Text(RustHost.PassMotion, MotionVectors.SlotCamera));
        yield return Case.Pair("effect id view", SlotPrograms.Text(ProgEffect.IdView, log));
    }

    /// <summary>The names <c>cx_resolve_f</c> pushes, in the block's order: Rust declares them to the translator, and the row
    /// says where the module holds each.</summary>
    private static readonly string[] OracleResolvePush =
    [
        "uSkyRaw", "uSkyBare", "uSkyCover", "uSkyFogged", "uStrength", "uMode", "uKnee", "uExposure", "uAcesMix", "uDither", "uViz",
        "uOverlayOn", "uGlowOn", "uGamma", "uVibrance",
    ];

    private static Case OraclePostCase(string name, byte pass, uint slot) => Case.Pair("post " + name, SlotPrograms.Text(pass, slot));

    /// <summary>The full-screen chain. The hosted post chain is built at option mask 0 and each sharpen quality the
    /// engine's options reach; its stage without a chain to host is what is recorded.</summary>
    private static IEnumerable<Case> OraclePost()
    {
        yield return Case.Pair("post resolve", SlotPrograms.Text(RustHost.PassResolve, 0)) with { PushTail = OracleResolvePush };
        yield return OraclePostCase("bloom down", RustHost.PassBloom, RustHost.BloomSlotDown);
        yield return OraclePostCase("bloom up", RustHost.PassBloom, RustHost.BloomSlotUp);
        yield return OraclePostCase("oit resolve", RustHost.PassOit, RustHost.OitSlotResolve);
        yield return OraclePostCase("oit reactive", RustHost.PassOit, RustHost.OitSlotReact);
        yield return OraclePostCase("coverage seed", RustHost.PassCover, RustHost.CoverSlotSeed);
        yield return OraclePostCase("coverage resolve", RustHost.PassCover, RustHost.CoverSlotResolve);
        yield return OraclePostCase("highlight composite", RustHost.PassHighlight, RustHost.HlComp);
        yield return OraclePostCase("highlight resolve", RustHost.PassHighlight, RustHost.HlResolve);
        yield return OraclePostCase("trigger highlight", RustHost.PassHighlight, RustHost.HlTrig);
        yield return OraclePostCase("cx_ssrtrace_f.glsl", RustHost.PassSsr, RustHost.SsrSlotTrace);
        yield return OraclePostCase("cx_ssrres_f.glsl", RustHost.PassSsr, RustHost.SsrSlotResolve);
        yield return OraclePostCase("cx_ssrhist_f.glsl", RustHost.PassSsr, RustHost.SsrSlotHist);
        yield return OraclePostCase(PostStack.SkyCoverFs, RustHost.PassPostAux, RustHost.PostAuxCover);
        yield return OraclePostCase(PostStack.SkyFogFs, RustHost.PassPostAux, RustHost.PostAuxSkyFog);
        yield return OraclePostCase(PostStack.DofSkyFs, RustHost.PassPostAux, RustHost.PostAuxDofSky);
        yield return OraclePostCase("taa resolve", RustHost.PassPostAux, RustHost.PostAuxTaa);
        yield return OraclePostCase("movie", RustHost.PassPostAux, RustHost.PostAuxMovie);
        yield return OraclePostCase("world alpha", RustHost.PassPostAux, RustHost.PostAuxOpaque);
        yield return OraclePostCase("steady depth", RustHost.PassPostAux, RustHost.PostAuxSteadyDepth);
        foreach (string r in PostStack.OracleStages())
            if (r != FbPostStage.ShdFs) yield return OraclePostCase($"stack {r}", RustHost.PassStack, PostStack.OracleSlot(r));
        yield return OraclePostCase("stack sharpen+vibrance", RustHost.PassStack, RustHost.StackSharpVib);
        for (int q = 0; q < 3; q++)
        {
            FbPostStage.Arm(0, q);
            yield return OraclePostCase($"stack {FbPostStage.ShdFs} [quality {q}]", RustHost.PassStack, PostStack.FbPostSlot);
        }
        FbPostStage.DropProgram();
        for (byte l = 0; l < RustHost.StackSmaaWeight - RustHost.StackSmaaEdge; l++)
        {
            yield return OraclePostCase($"smaa edges [{SmaaStage.PresetName(l)}]", RustHost.PassStack, (uint)(RustHost.StackSmaaEdge + l));
            yield return OraclePostCase($"smaa weights [{SmaaStage.PresetName(l)}]", RustHost.PassStack, (uint)(RustHost.StackSmaaWeight + l));
        }
        yield return OraclePostCase("smaa blend", RustHost.PassStack, PostStack.OracleSlot(SmaaStage.ShdBlendFs));
    }

    private static IEnumerable<Case> OracleGui(ExtenderLog log)
    {
        foreach ((string label, uint id) in ((string, uint)[])
                 [("Alloy GUI", RustHost.GuiProgGui), ("Alloy model view solve", RustHost.GuiProgSolve), ("Alloy theme transition", RustHost.GuiProgTheme), ("Alloy area change", RustHost.GuiProgAreaSwap),
                  ("model OIT resolve", RustHost.GuiProgModelResolve), ("model coverage seed", RustHost.GuiProgCoverSeed), ("model coverage resolve", RustHost.GuiProgCoverResolve)])
            yield return Case.Pair($"gui {label}", SlotPrograms.Text(RustHost.PassGui, id));
        foreach (bool front in (bool[])[true, false])
            yield return Case.Pair(front ? "gui model front" : "gui model accumulation",
                                   GuiPassVk.OracleWeighted(GuiPassVk.Text("cx_gui_v.glsl", log), GuiPassVk.Text("cx_gui_f.glsl", log), front)
                                   ?? new VkProgramText { Error = "no weighted text" });
        for (int k = 0; k < GuiPassVk.KindCount; k++)
            yield return Case.Pair($"gui window {(UiDrawKind)k}", GuiPassVk.WindowText((UiDrawKind)k));
    }

    /// <summary>CX's own sky engine: its stage over the view and the passes its <c>cx_pass</c> lines declare, built as a
    /// module's native stage is. The one native stage that reads no resource chain.</summary>
    private static IEnumerable<Case> OracleSkyEngine(ExtenderLog log)
    {
        StageResources.Forget();
        int id = StageResources.Declare(SkyStage.ShdEngine, log, embedded: true);
        foreach (string p in StageResources.OraclePasses(id))
            yield return Case.Compute($"sky pass {p}", RustHost.ProgStagePassText(p, $"oracle {p}", StageResources.VkImageList(id, -1), VulkanToolchain.ScalarBlocks));
        string stage = SkyStage.ShdEngine[StageResources.Prefix.Length..];
        VkProgramText? made = RustHost.SkyText(SkyStage.Names("", stage, false, true, cover: true), StageResources.VkImageList(id, -1), VulkanToolchain.ScalarBlocks);
        VkProgramText dome = made == null ? new VkProgramText { Error = "no sky text" } : made;
        dome.Fs = ShaderOracleContent.Pinned(dome.Fs);
        yield return Case.Pair("sky engine dome", dome);
        StageResources.Forget();
    }
}
