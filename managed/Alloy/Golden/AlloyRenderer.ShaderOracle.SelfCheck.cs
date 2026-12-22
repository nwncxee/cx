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
            return Case.Pair("world Lit under a hak's display hook", VkPrograms.Text(VkPrograms.Id.Lit, log));
        }
        finally { ShaderResource.FreshLooseOverride = saved; }
    }

    /// <summary>Overridable dispatch <paramref name="resref"/> as its build translates it now.</summary>
    internal static VkProgramText ShaderOracleDispatch(string resref, ExtenderLog log)
        => VkDefText(resref, null, "shader oracle", log) is ({ } t, _) ? t : new VkProgramText { Error = "record contract" };

    private static Case OracleDef(string resref, string? define, ExtenderLog log, VkPushTail tail = default)
    {
        string name = $"compute {resref}{(define == null ? "" : $" [{define.Replace("\n", ", ")}]")}";
        return Case.Compute(name, VkDefText(resref, define, name, log, tail) is ({ } t, _) ? t : new VkProgramText { Error = "record contract" });
    }

    /// <summary>The dispatches that go through the overridable compute build.</summary>
    private static IEnumerable<Case> OracleDispatches(ExtenderLog log)
    {
        foreach (string? wave in (string?[])[null, VkDefWave])
        {
            yield return OracleDef(DeferredShadows.ShdCs, wave, log);
            yield return OracleDef(DeferredLights.ShdCs, wave, log);
            yield return OracleDef(DeferredLights.ShdCs, wave == null ? "CX_FILM_PASS 1" : VkDefWaveFilm, log);
            yield return OracleDef(MoverDebt.ShdCs, wave, log);
            yield return OracleDef(ShdOitFolCs, wave, log);
            // what the shader warm-up asks for: without the record cap the text names a constant it does not have, and no build of it compiles
            yield return OracleDef(Weather.ShdWeatherCull, wave, log);
            yield return OracleDef(Weather.ShdWeatherCull, $"CX_WX_REC_CAP {VkWxRecCap}u" + (wave == null ? "" : "\nCX_WX_WAVE 1"), log);
        }
        yield return OracleDef(DeferredLights.ShdCs, "CX_SH_INLOOP 1", log);
        yield return OracleDef(VkLmEncShd, VkLmEncDefine, log);
        yield return OracleDef("cx_probe_ggx", null, log, VkProbeGgxTail());
        yield return OracleDef(AirScene.ShdCs, VkAirDiv, log);
        foreach (string resref in (string[])
                 [MoverDebt.ApplyCs, ShdDefSunCs, AlloyLights.ShdClusterCs, ShdLightVol, "cx_probe_box_c", "cx_probe_sh", SkyView.Shd,
                  FluidWater.ShdFftInitCs, FluidWater.ShdFftSpecCs, FluidWater.ShdFftHCs, FluidWater.ShdFftVCs, FluidWater.ShdFftPackCs,
                  FluidWater.ShdObsCs, FluidWater.ShdObsDiffCs, FluidWater.ShdObsApplyCs, FluidWater.ShdFlowIterCs, FluidWater.ShdFlowGradCs,
                  FluidWater.ShdNsAdvCs, FluidWater.ShdNsDivCs, FluidWater.ShdNsSorCs, FluidWater.ShdNsPrjCs, FluidWater.ShdRipCs,
                  FluidWater.ShdWetCs, FluidWater.ShdPartCs, FluidWater.ShdBobCs, FogVolume.ShdLightCs, FogVolume.ShdSumCs, Weather.ShdSplashCs,
                  "cx_wx_scat_c", "cx_wx_int_c", "cx_wx_shel_c", "cx_wx_noise_c", "cx_wx_ripl_c", "cx_wx_snowdn_c", "cx_wx_snowblur_c"])
            yield return OracleDef(resref, null, log);
        yield return Case.Compute("compute grass scatter", VkGlsl.TranslateCompute(ShaderResource.Tokens(GrassField.ScatterCs), GrassField.VkUnits));
    }

    /// <summary>The dispatches written in Vulkan GLSL, which only the backend's own respelling reaches.</summary>
    private static IEnumerable<Case> OraclePlainDispatches()
    {
        yield return Case.Raw("plain frustum cull", CullPass.CullCs);
        yield return Case.Raw("plain rank sort", CullPass.SortCs);
        string hiz = ShaderSource.Get("cx_hiz_c.glsl"), spd = ShaderStages.Source(SpdCs);
        yield return Case.Raw("plain hi-Z level", hiz);
        yield return Case.Raw("plain hi-Z first level", hiz.Replace(VkGlsl.Version, VkGlsl.Version + "#define CX_HIZ_FIRST\n"));
        yield return Case.Raw("plain caster cull", CasterGather.GatherCs);
        yield return Case.Raw("plain layered caster cull", CasterGather.LayerCs);
        yield return Case.Raw("plain ssao half depth", SsaoPassVk.HalfDepthCs());
        yield return Case.Raw("plain halo occlusion", ShaderSource.Get(Halos.OccCs + ".glsl"));
        yield return Case.Raw("plain frame tap copy", FrameTap.ReadbackCs(FrameTap.ColourWords));
        yield return Case.Raw("plain spd", spd);
        yield return Case.Raw("plain spd hi-Z", ShaderStages.WithDefine(spd, SpdHiZ));
        yield return Case.Raw("plain spd half hi-Z", VkSsrHiZHalfText(spd) ?? "#error the half hi-Z base was not found\n");
        foreach (int group in (int[])[8, 16])
        {
            yield return Case.Raw($"plain oit resolve [group {group}]",
                                  ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_oitresolve_cs.glsl")), $"CX_OITRESOLVE_GROUP {group}"));
            yield return Case.Raw($"plain display encode [group {group}]",
                                  ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_hdrspace_cs.glsl")), $"CX_HDRSPACE_GROUP {group}"));
            yield return Case.Raw($"plain ssr dry scan [group {group}]", VkSsrDryText(group));
            foreach (Format f in (Format[])[PackedColour.Packed, PackedColour.Wide])
                yield return Case.Raw($"plain bloom [group {group}, {f}]", PostChainVk.BloomText(ShaderStages.Source(PostChain.ShdBloomCs), f, group));
        }
    }

    private static Case OracleWorld(string name, string vs, string fs, bool tokens = true)
        => Case.Pair(name, tokens ? WorldDepth.Translate(ShaderResource.Tokens(vs), ShaderResource.Tokens(fs), VkPrograms.Units)
                                  : WorldDepth.Translate(vs, fs, VkPrograms.Units));

    private static Case OracleScreen(string name, string vs, string fs, IReadOnlyDictionary<string, uint> units)
        => Case.Pair(name, VkGlsl.Translate(vs, fs, units));

    /// <summary>The effect draws: halos, beams, particles, weather, storm, air, fluid, the bake, casters and SSAO.</summary>
    private static IEnumerable<Case> OracleEffects(ExtenderLog log)
    {
        (string vs, string fs) = Halos.VkTexts(log);
        yield return Case.Pair("effect halos", WorldDepth.Translate(ShaderResource.Tokens(vs), ShaderResource.Tokens(fs), VkHaloUnits()));
        yield return OracleWorld("effect highlight glow", ShaderSource.Get("cx_gobglow_v.glsl"), ShaderSource.Get("cx_gobglow_f.glsl"));
        yield return OracleWorld("effect beams", Beams.VkVs, Beams.VkFs, tokens: false);
        yield return Case.Pair("effect particles", VkPartText());
        yield return Case.Pair("effect particle velocity", VkPartMotionText());
        foreach (bool snow in (bool[])[false, true])
        {
            (vs, fs) = Weather.VkTexts(snow, log);
            yield return OracleWorld(snow ? "effect snow" : "effect rain", vs, fs);
            (string ts, string ms, fs) = Weather.VkMeshTexts(snow, log);
            yield return Case.Mesh(snow ? "effect snow mesh" : "effect rain mesh",
                                   VkGlsl.TranslateMesh(ShaderResource.Tokens(ts), ShaderResource.Tokens(ms), ShaderResource.Tokens(fs), VkPrograms.Units));
        }
        (vs, fs) = Weather.VkSplashTexts(log);
        yield return OracleWorld("effect splashes", vs, fs);
        yield return OracleWorld("effect weather velocity", ShaderStages.AfterVersion(Weather.VkTexts(false, log).Vs, "#define CX_MOTION 1\n"), Weather.MotionFs);
        string post = ShaderStages.Source(PostChain.ShdPostVs);
        yield return OracleWorld("effect storm sky", post, ShaderStages.Source(Weather.ShdStormSkyFs));
        yield return OracleWorld("effect storm bolts", ShaderStages.Source(Weather.ShdStormVs), ShaderStages.Source(Weather.ShdStormFs));
        yield return OracleWorld("effect air particles", ShaderSource.Get(AirScene.PartVs + ".glsl"), ShaderSource.Get(AirScene.PartFs + ".glsl"));
        yield return OracleWorld("effect air ribbons", ShaderSource.Get(AirScene.RibbonVs + ".glsl"), ShaderSource.Get(AirScene.RibbonFs + ".glsl"));
        yield return OracleWorld("effect air dust up", ShaderSource.Get("cx_fullscreen_v.glsl"),
                                 ShaderStages.WithDefine(ShaderSource.Get(AirScene.DustUpFs + ".glsl"), VkAirDiv));
        yield return OracleWorld("effect fluid splash", ShaderSource.Get(FluidWater.ShdPartVs + ".glsl"), ShaderSource.Get(FluidWater.ShdPartFs + ".glsl"));
        yield return OracleWorld("effect fluid underwater", post, ShaderSource.Get(FluidWater.ShdUnderFs + ".glsl"));
        VkProgramText bake = VkLmText(log, out string gs);
        yield return Case.Pair("effect lightmap bake", bake, gs);
        var tex = new Dictionary<string, uint>(StringComparer.Ordinal) { ["uTex"] = 0 };
        yield return OracleScreen("effect casters", CasterPass.CastLayerVs, CasterPass.CastFs, tex);
        yield return OracleScreen("effect masked casters", CasterPass.CastLayerMaskVs, CasterPass.CastLayerMaskFs, tex);
        yield return OracleScreen("effect ssao", post, ShaderStages.Source(SsaoPass.ShdSsaoFs), VkPrograms.Units);
        yield return OracleScreen("effect ssao blur", post, ShaderStages.Source(SsaoPass.ShdSsaoBlurFs), VkPrograms.Units);
        yield return OracleScreen("effect ssao accumulate", PostChain.FullscreenVs, SsaoPass.AccumFs, VkPrograms.Units);
        yield return OracleScreen("effect camera velocity", PostChain.FullscreenVs, MotionVectors.CameraFs, VkPrograms.Units);
        yield return OracleScreen("effect id view", ShaderSource.Get("cx_fullscreen_v.glsl"), IdTarget.VizFs,
                                  new Dictionary<string, uint>(StringComparer.Ordinal) { ["uId"] = 0 });
    }

    private static Case OraclePostPair(string name, string vs, string fs, VkPushTail tail = default)
    {
        vs = ShaderResource.Tokens(vs);
        fs = ShaderResource.Tokens(fs);
        return Case.Pair("post " + name, VkGlsl.Translate(vs, fs, PostChainVk.UnitsFor(fs), pushTail: tail));
    }

    /// <summary>The full-screen chain. The hosted post chain is built at option mask 0 and each sharpen quality the
    /// engine's options reach; its stage without a chain to host is what is recorded.</summary>
    private static IEnumerable<Case> OraclePost()
    {
        string post = ShaderStages.Source(PostChain.ShdPostVs), full = PostChain.FullscreenVs;
        yield return OraclePostPair("resolve", post, ShaderStages.Source(PostChain.ShdResolveFs), PostChainVk.ResolveTail());
        yield return OraclePostPair("bloom down", post, ShaderStages.Source(PostChain.ShdBloomDownFs));
        yield return OraclePostPair("bloom up", post, ShaderStages.Source(PostChain.ShdBloomUpFs));
        yield return OraclePostPair("oit resolve", full, OitPass.OitResolveFs);
        yield return OraclePostPair("oit reactive", full, ShaderStages.WithDefine(OitPass.OitResolveFs, "CX_OIT_REACT_ONLY 1"));
        yield return OraclePostPair("coverage seed", full, CoverageLayer.SeedFs);
        yield return OraclePostPair("coverage resolve", full, CoverageLayer.ResolveFs);
        yield return OraclePostPair("highlight composite", full, Highlight.HighlightCompFs);
        yield return OraclePostPair("highlight resolve", full, Highlight.HighlightResolveFs);
        yield return OraclePostPair("trigger highlight", full, ShaderSource.Get(TriggerHighlight.Fs));
        foreach (string f in (string[])["cx_ssrtrace_f.glsl", "cx_ssrres_f.glsl", "cx_ssrhist_f.glsl", PostStack.SkyCoverFs, PostStack.SkyFogFs, PostStack.DofSkyFs])
            yield return OraclePostPair(f, full, ShaderSource.Get(f));
        yield return OraclePostPair("taa resolve", full, TaaStage.TaaFs);
        yield return OraclePostPair("movie", full, ShaderSource.Get("cx_movie_vk_f.glsl"));
        foreach (string r in PostStack.OracleStages())
            if (r != FbPostStage.ShdFs) yield return OraclePostPair($"stack {r}", post, ShaderStages.Source(r));
        yield return OraclePostPair("stack sharpen+vibrance", full, PostStack.SharpVibText());
        for (int q = 0; q < 3; q++)
        {
            FbPostStage.Arm(0, q);
            yield return OraclePostPair($"stack {FbPostStage.ShdFs} [quality {q}]", post, ShaderStages.Source(FbPostStage.ShdFs));
        }
        FbPostStage.DropProgram();
        int level = SmaaStage.Level;
        for (int l = 0; l < RustHost.StackSmaaWeight - RustHost.StackSmaaEdge; l++)
        {
            SmaaStage.Level = l;
            yield return OraclePostPair($"smaa edges [{SmaaStage.PresetName(l)}]", post, ShaderStages.Source(SmaaStage.ShdEdgeFs));
            yield return OraclePostPair($"smaa weights [{SmaaStage.PresetName(l)}]", post, ShaderStages.Source(SmaaStage.ShdWeightFs));
        }
        SmaaStage.Level = level;
        yield return OraclePostPair("smaa blend", post, ShaderStages.Source(SmaaStage.ShdBlendFs));
    }

    private static IEnumerable<Case> OracleGui(ExtenderLog log)
    {
        var none = new Dictionary<string, uint>(StringComparer.Ordinal);
        foreach ((_, string v, string f, string label) in GuiPassVk.Stages)
            yield return OracleScreen($"gui {label}", GuiPassVk.Text(v, log), GuiPassVk.Text(f, log), none);
        string full = GuiPassVk.Text("cx_fullscreen_v.glsl", log), gui = GuiPassVk.Text("cx_gui_f.glsl", log);
        yield return OracleScreen("gui model OIT resolve", full, GuiPassVk.Text("cx_mvoit_f.glsl", log), none);
        yield return OracleScreen("gui model coverage resolve", full, GuiPassVk.Text("cx_mvcover_f.glsl", log), none);
        foreach (bool front in (bool[])[true, false])
            yield return OracleScreen(front ? "gui model front" : "gui model accumulation", GuiPassVk.Text("cx_gui_v.glsl", log),
                                      GuiPassVk.WeightedText(gui, front, log) ?? "", none);
        var units = new Dictionary<string, uint>(StringComparer.Ordinal) { ["uTex"] = 0, ["uPal"] = 1, ["uDepth"] = TextureSlots.HiliteDepth };
        for (int k = 0; k < GuiPassVk.KindCount; k++)
            yield return OracleScreen($"gui window {(UiDrawKind)k}", GuiPassVk.Vk460(TextRig.VertexText),
                                      GuiPassVk.Vk460(TextRig.FragmentText((UiDrawKind)k)), units);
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
        yield return Case.Pair("sky engine dome", VkPrograms.SkyText("", stage, false, true, -1, id, log, out _) ?? new VkProgramText { Error = "no sky text" });
        StageResources.Forget();
        ContentStage.Forget();
    }
}
