using System;
using System.Collections.Generic;
using CX.Framework;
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
        foreach (VkPrograms.Id id in Enum.GetValues<VkPrograms.Id>())
            yield return Case.Pair($"world {id}", VkPrograms.Text(id, log));
        yield return OracleHook(log);
        foreach (Case c in OracleDispatches(log)) yield return c;
        foreach (Case c in OraclePlainDispatches()) yield return c;
        foreach (Case c in OracleEffects(log)) yield return c;
        foreach (Case c in OraclePost(log)) yield return c;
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
            return Case.Pair("world Lit under a hak's display hook", VkPrograms.Text(VkPrograms.Id.Lit, log));
        }
        finally { ShaderResource.FreshLooseOverride = saved; }
    }

    /// <summary>Overridable dispatch <paramref name="resref"/> as its build translates it now.</summary>
    internal static VkProgramText ShaderOracleDispatch(string resref, ExtenderLog log)
        => VkDefText(resref, null, "shader oracle", log) is ({ } t, _) ? t : new VkProgramText { Error = "record contract" };

    /// <summary>Program <paramref name="id"/> by the renderer's own ladder, each text it tries compiled and then offered to
    /// <paramref name="device"/> as (text, vertex module, fragment module): what drew, or null.</summary>
    internal static string? ShaderOracleBuild(VkPrograms.Id id, ExtenderLog log, bool allowEmbeddedFallback, Func<VkProgramText, byte[], byte[], bool> device)
        => VkBuild(id, log, false, allowEmbeddedFallback, null,
                   t => VkCompile(t, $"{id}", log, out byte[] vs, out byte[] fs) && device(t, vs, fs) ? new VkProg() : null) is { } p
            ? p.Embedded ? "the embedded program" : "the program" : null;

    /// <summary>Dispatch <paramref name="resref"/> by its overridable build, its module offered to <paramref name="load"/>.</summary>
    internal static string ShaderOracleDispatchBuild(string resref, string? define, ExtenderLog log, Func<byte[], bool, bool> load)
        => VkDefBuild(null!, resref, define, "shader oracle dispatch", log, ShaderResource.Override(resref, log), out bool content, default, load) is { } st
            ? $"{(content ? "the override" : "the embedded stage")}{(st.External ? ", external" : "")}" : "nothing";

    private static Case OracleDef(string resref, string? define, ExtenderLog log, VkPushTail tail = default)
    {
        string name = $"compute {resref}{(define == null ? "" : $" [{define.Replace("\n", ", ")}]")}";
        return Case.Compute(name, VkDefText(resref, define, name, log, tail) is ({ } t, _) ? t : new VkProgramText { Error = "record contract" });
    }

    private static Case OracleSlot(string name, byte pass, uint slot, ProgAt at = default) => Case.Compute("compute " + name, SlotPrograms.Text(pass, slot, at));

    /// <summary>The dispatches a resource may override.</summary>
    private static IEnumerable<Case> OracleDispatches(ExtenderLog log)
    {
        foreach (bool w in (bool[])[false, true])
        {
            string on = w ? " [CX_WALK_WAVE 1]" : "";
            yield return OracleSlot(DeferredShadows.ShdCs + on, RustHost.PassDeferred, RustHost.DefSlotShadow, new ProgAt(Wave: w));
            yield return OracleSlot(DeferredLights.ShdCs + on, RustHost.PassDeferred, w ? RustHost.DefSlotWave : RustHost.DefSlotWalk);
            yield return OracleSlot($"{DeferredLights.ShdCs} [CX_FILM_PASS 1{(w ? ", CX_WALK_WAVE 1" : "")}]", RustHost.PassDeferred, w ? RustHost.DefSlotWaveFilm : RustHost.DefSlotFilm);
            yield return OracleSlot(MoverDebt.ShdCs + on, RustHost.PassDeferred, RustHost.DefSlotDebt, new ProgAt(Wave: w));
            yield return OracleSlot(ShdOitFolCs + on, RustHost.PassOit, w ? RustHost.OitSlotFoliageWave : RustHost.OitSlotFoliage);
            yield return OracleSlot($"{Weather.ShdWeatherCull} [CX_WX_REC_CAP {VkWxRecCap}u{(w ? ", CX_WX_WAVE 1" : "")}]", RustHost.PassWeather, 0, new ProgAt(Wave: w));
        }
        yield return OracleSlot(DeferredLights.ShdCs + " [CX_SH_INLOOP 1]", RustHost.PassDeferred, RustHost.DefSlotInLoop);
        yield return OracleSlot("cx_bakeenc_c [CX_BAKEENC_LAYER 1]", RustHost.PassLightmap, RustHost.LightmapSlotEncoder);
        VkProgramText ggx = SlotPrograms.Text(RustHost.PassProbe, 1);
        ggx.Tail = OracleGgxTail();
        yield return Case.Compute("compute cx_probe_ggx", ggx);
        yield return OracleSlot($"{AirScene.ShdCs} [CX_AIR_DIV {AirScene.DustDiv}]", RustHost.PassAir, RustHost.AirSlotDust);
        yield return OracleSlot(MoverDebt.ApplyCs, RustHost.PassOwned, (uint)ProgOwned.MoverApply);
        yield return OracleSlot(ShdDefSunCs, RustHost.PassDeferred, RustHost.DefSlotSun);
        yield return OracleSlot(AlloyLights.ShdClusterCs, RustHost.PassLightGrid, RustHost.LightGridSlotCluster);
        yield return OracleSlot(ShdLightVol, RustHost.PassLightGrid, RustHost.LightGridSlotVolume);
        yield return OracleSlot("cx_probe_box_c", RustHost.PassProbe, 0);
        yield return OracleSlot("cx_probe_sh", RustHost.PassProbe, 2);
        yield return OracleSlot(SkyView.Shd, RustHost.PassSkyView, 0);
        foreach (string resref in (string[])
                 [FluidWater.ShdFftInitCs, FluidWater.ShdFftSpecCs, FluidWater.ShdFftHCs, FluidWater.ShdFftVCs, FluidWater.ShdFftPackCs,
                  FluidWater.ShdObsCs, FluidWater.ShdObsDiffCs, FluidWater.ShdObsApplyCs, FluidWater.ShdFlowIterCs, FluidWater.ShdFlowGradCs,
                  FluidWater.ShdNsAdvCs, FluidWater.ShdNsDivCs, FluidWater.ShdNsSorCs, FluidWater.ShdNsPrjCs, FluidWater.ShdRipCs,
                  FluidWater.ShdWetCs, FluidWater.ShdPartCs, FluidWater.ShdBobCs])
            yield return OracleDef(resref, null, log);
        yield return OracleSlot(FogVolume.ShdLightCs, RustHost.PassFog, VkFogSlotLight);
        yield return OracleSlot(FogVolume.ShdSumCs, RustHost.PassFog, VkFogSlotSum);
        yield return OracleSlot(Weather.ShdSplashCs, RustHost.PassOwned, (uint)ProgOwned.SplashPre);
        foreach ((string resref, byte slot) in new[]
        {
            ("cx_wx_scat_c", RustHost.WxSlotScatter), ("cx_wx_int_c", RustHost.WxSlotIntegrate), ("cx_wx_shel_c", RustHost.WxSlotShelter),
            ("cx_wx_noise_c", RustHost.WxSlotNoise), ("cx_wx_ripl_c", RustHost.WxSlotRipple), ("cx_wx_snowdn_c", RustHost.WxSlotSnowDown),
            ("cx_wx_snowblur_c", RustHost.WxSlotSnowBlur),
        })
            yield return OracleSlot(resref, RustHost.PassWxSurface, slot);
        yield return Case.Compute("compute grass scatter", VkGrassScatterText(out _));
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
        foreach ((string name, VkPrograms.Effect id) in new[]
        {
            ("halos", VkPrograms.Effect.Halos), ("highlight glow", VkPrograms.Effect.HighlightGlow), ("beams", VkPrograms.Effect.Beams),
            ("particles", VkPrograms.Effect.Particles), ("particle velocity", VkPrograms.Effect.ParticleMotion),
            ("rain", VkPrograms.Effect.Rain), ("rain mesh", VkPrograms.Effect.RainMesh),
            ("snow", VkPrograms.Effect.Snow), ("snow mesh", VkPrograms.Effect.SnowMesh),
            ("splashes", VkPrograms.Effect.Splashes), ("weather velocity", VkPrograms.Effect.RainMotion),
            ("storm sky", VkPrograms.Effect.StormSky), ("storm bolts", VkPrograms.Effect.StormBolts),
            ("air particles", VkPrograms.Effect.AirParticles), ("air ribbons", VkPrograms.Effect.AirRibbons), ("air dust up", VkPrograms.Effect.AirDustUp),
            ("fluid splash", VkPrograms.Effect.FluidSplash), ("fluid underwater", VkPrograms.Effect.FluidUnderwater),
        })
        {
            VkProgramText t = VkPrograms.Text(id, log);
            yield return id is VkPrograms.Effect.RainMesh or VkPrograms.Effect.SnowMesh ? Case.Mesh("effect " + name, t) : Case.Pair("effect " + name, t);
        }
        VkProgramText bake = VkLmText(log, out string gs);
        yield return Case.Pair("effect lightmap bake", bake, gs);
        yield return Case.Pair("effect casters", CasterPass.VkCastText(CasterPass.CastLayerVs, CasterPass.CastFs));
        yield return Case.Pair("effect masked casters", CasterPass.VkCastText(CasterPass.CastLayerMaskVs, CasterPass.CastLayerMaskFs));
        yield return Case.Pair("effect ssao", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotVisibility));
        yield return Case.Pair("effect ssao blur", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotBlur));
        yield return Case.Pair("effect ssao accumulate", SlotPrograms.Text(RustHost.PassSsao, SsaoPassVk.SlotAccumulate));
        yield return Case.Pair("effect camera velocity", SlotPrograms.Text(RustHost.PassMotion, MotionVectors.SlotCamera));
        yield return Case.Pair("effect id view", VkIdVizText());
    }

    /// <summary>The name <c>cx_probe_ggx</c> pushes, the level it writes, as <see cref="OracleResolveTail"/>.</summary>
    private static VkPushTail OracleGgxTail()
    {
        var p = new OracleGgxPush();
        return VkPushTail.Of<OracleGgxPush>(VkPush.Of("int", "uLevel", ref p, ref p.Level));
    }

    private struct OracleGgxPush
    {
        public int Level;
    }

    /// <summary>The names <c>cx_resolve_f</c> pushes, each beside the field that fills it: Rust declares them to the
    /// translator, and the row says where the module holds each.</summary>
    private static VkPushTail OracleResolveTail()
    {
        var p = new RustAlloyResolvePush();
        return VkPushTail.Of<RustAlloyResolvePush>(
            VkPush.Of("int", "uSkyRaw", ref p, ref p.SkyRaw),
            VkPush.Of("int", "uSkyBare", ref p, ref p.SkyBare),
            VkPush.Of("int", "uSkyCover", ref p, ref p.SkyCover),
            VkPush.Of("int", "uSkyFogged", ref p, ref p.SkyFogged),
            VkPush.Of("float", "uStrength", ref p, ref p.Strength),
            VkPush.Of("int", "uMode", ref p, ref p.Mode),
            VkPush.Of("float", "uKnee", ref p, ref p.Knee),
            VkPush.Of("float", "uExposure", ref p, ref p.Exposure),
            VkPush.Of("float", "uAcesMix", ref p, ref p.AcesMix),
            VkPush.Of("float", "uDither", ref p, ref p.Dither),
            VkPush.Of("int", "uViz", ref p, ref p.Viz),
            VkPush.Of("int", "uOverlayOn", ref p, ref p.OverlayOn),
            VkPush.Of("int", "uGlowOn", ref p, ref p.GlowOn),
            VkPush.Of("float", "uGamma", ref p, ref p.Gamma),
            VkPush.Of("float", "uVibrance", ref p, ref p.Vibrance));
    }

    private static Case OraclePostCase(string name, byte pass, uint slot) => Case.Pair("post " + name, SlotPrograms.Text(pass, slot));

    /// <summary>The full-screen chain. The hosted post chain is built at option mask 0 and each sharpen quality the
    /// engine's options reach; its stage without a chain to host is what is recorded.</summary>
    private static IEnumerable<Case> OraclePost(ExtenderLog log)
    {
        VkProgramText resolve = SlotPrograms.Text(RustHost.PassResolve, 0);
        resolve.Tail = OracleResolveTail();
        yield return Case.Pair("post resolve", resolve);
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
                 [("Alloy GUI", RustHost.GuiProgGui), ("Alloy model view solve", RustHost.GuiProgSolve), ("Alloy theme transition", RustHost.GuiProgTheme),
                  ("model OIT resolve", RustHost.GuiProgModelResolve), ("model coverage seed", RustHost.GuiProgCoverSeed), ("model coverage resolve", RustHost.GuiProgCoverResolve)])
            yield return Case.Pair($"gui {label}", SlotPrograms.Text(RustHost.PassGui, id));
        foreach (bool front in (bool[])[true, false])
            yield return Case.Pair(front ? "gui model front" : "gui model accumulation",
                                   GuiPassVk.OracleWeighted(GuiPassVk.Text("cx_gui_v.glsl", log), GuiPassVk.Text("cx_gui_f.glsl", log), front)
                                   ?? new VkProgramText { Error = "no weighted text" });
        for (int k = 0; k < GuiPassVk.KindCount; k++)
            yield return Case.Pair($"gui window {(UiDrawKind)k}", GuiPassVk.WindowText((UiDrawKind)k));
    }

    /// <summary>CX's own sky engine: its dome and the passes its <c>cx_pass</c> lines declare, built as a module's native
    /// stage is. The one native stage that reads no resource chain.</summary>
    private static IEnumerable<Case> OracleSkyEngine(ExtenderLog log)
    {
        StageResources.Forget();
        ContentStage.Forget();
        int id = StageResources.Declare(SkyStage.ShdEngine, log, embedded: true);
        string wrapper = ShaderStages.Source(StageResources.ShdPassCs);
        foreach (string p in StageResources.OraclePasses(id))
            yield return Case.Compute($"sky pass {p}", StageResources.PassText(wrapper, p, id, $"oracle {p}", log, out string why) ?? new VkProgramText { Error = why });
        string stage = SkyStage.ShdEngine[StageResources.Prefix.Length..];
        VkProgramText dome = VkPrograms.SkyText("", stage, false, true, -1, id, log, out _) ?? new VkProgramText { Error = "no sky text" };
        dome.Fs = ShaderOracleContent.Pinned(dome.Fs);
        yield return Case.Pair("sky engine dome", dome);
        StageResources.Forget();
        ContentStage.Forget();
    }
}
