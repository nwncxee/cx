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

    /// <summary>The reflections' colour downsampler into its slot.</summary>
    internal static void ShaderOracleSpd(ExtenderLog log)
        => VkSsrLoadSpd(null!, RustHost.SsrSlotMip, "vk ssr colour chain", t => t, true, log);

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
            yield return OracleDef(Weather.ShdWeatherCull, VkWxCullDefine(wave != null), log);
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
        yield return Case.Compute("compute grass scatter", VkGrassScatterText(out _));
    }

    /// <summary>The dispatches written in Vulkan GLSL, which only the backend's own respelling reaches.</summary>
    private static IEnumerable<Case> OraclePlainDispatches()
    {
        yield return Case.Raw("plain frustum cull", CullPass.CullCs);
        yield return Case.Raw("plain rank sort", CullPass.SortCs);
        string spd = ShaderStages.Source(SpdCs);
        yield return Case.Raw("plain hi-Z level", CullPassVk.HiZCs);
        yield return Case.Raw("plain hi-Z first level", CullPassVk.HiZFirstCs);
        yield return Case.Raw("plain caster cull", CasterGather.GatherCs);
        yield return Case.Raw("plain layered caster cull", CasterGather.LayerCs);
        yield return Case.Raw("plain ssao half depth", SsaoPassVk.HalfDepthCs());
        yield return Case.Raw("plain halo occlusion", ShaderSource.Get(Halos.OccCs + ".glsl"));
        yield return Case.Raw("plain frame tap copy", FrameTap.ReadbackCs(FrameTap.ColourWords));
        yield return Case.Raw("plain spd", spd);
        yield return Case.Raw("plain spd hi-Z", SpdHiZText(spd));
        yield return Case.Raw("plain spd half hi-Z", VkSsrHiZHalfText(spd) ?? "#error the half hi-Z base was not found\n");
        foreach (int group in (int[])[8, 16])
        {
            yield return Case.Raw($"plain oit resolve [group {group}]", VkOitResolveText(group));
            yield return Case.Raw($"plain display encode [group {group}]", VkHdrSpaceText(group));
            yield return Case.Raw($"plain ssr dry scan [group {group}]", VkSsrDryText(group));
            foreach (Format f in (Format[])[PackedColour.Packed, PackedColour.Wide])
                yield return Case.Raw($"plain bloom [group {group}, {f}]", PostChainVk.BloomText(ShaderStages.Source(PostChain.ShdBloomCs), f, group));
        }
    }

    /// <summary>The effect draws: halos, beams, particles, weather, storm, air, fluid, the bake, casters and SSAO.</summary>
    private static IEnumerable<Case> OracleEffects(ExtenderLog log)
    {
        (string vs, string fs) = Halos.VkTexts(log);
        yield return Case.Pair("effect halos", VkHaloText(vs, fs));
        yield return Case.Pair("effect highlight glow", VkGlowText());
        yield return Case.Pair("effect beams", VkBeamText());
        yield return Case.Pair("effect particles", VkPartText());
        yield return Case.Pair("effect particle velocity", VkPartMotionText());
        foreach (bool snow in (bool[])[false, true])
        {
            (vs, fs) = Weather.VkTexts(snow, log);
            yield return Case.Pair(snow ? "effect snow" : "effect rain", VkPrograms.Own(vs, fs));
            (string ts, string ms, fs) = Weather.VkMeshTexts(snow, log);
            yield return Case.Mesh(snow ? "effect snow mesh" : "effect rain mesh", VkWxMeshText(ts, ms, fs));
        }
        (vs, fs) = Weather.VkSplashTexts(log);
        yield return Case.Pair("effect splashes", VkPrograms.Own(vs, fs));
        yield return Case.Pair("effect weather velocity", VkWxMotionText(Weather.VkTexts(false, log).Vs));
        string post = ShaderStages.Source(PostChain.ShdPostVs);
        yield return Case.Pair("effect storm sky", VkPrograms.Own(post, ShaderStages.Source(Weather.ShdStormSkyFs)));
        yield return Case.Pair("effect storm bolts", VkPrograms.Own(ShaderStages.Source(Weather.ShdStormVs), ShaderStages.Source(Weather.ShdStormFs)));
        yield return Case.Pair("effect air particles", VkAirGfxText(AirScene.PartVs, AirScene.PartFs));
        yield return Case.Pair("effect air ribbons", VkAirGfxText(AirScene.RibbonVs, AirScene.RibbonFs));
        yield return Case.Pair("effect air dust up", VkAirGfxText("cx_fullscreen_v", AirScene.DustUpFs, VkAirDiv));
        yield return Case.Pair("effect fluid splash", VkFluidSplashText());
        yield return Case.Pair("effect fluid underwater", VkFluidUnderwaterText());
        VkProgramText bake = VkLmText(log, out string gs);
        yield return Case.Pair("effect lightmap bake", bake, gs);
        yield return Case.Pair("effect casters", CasterPass.VkCastText(CasterPass.CastLayerVs, CasterPass.CastFs));
        yield return Case.Pair("effect masked casters", CasterPass.VkCastText(CasterPass.CastLayerMaskVs, CasterPass.CastLayerMaskFs));
        yield return Case.Pair("effect ssao", SsaoPassVk.Text(post, ShaderStages.Source(SsaoPass.ShdSsaoFs)));
        yield return Case.Pair("effect ssao blur", SsaoPassVk.Text(post, ShaderStages.Source(SsaoPass.ShdSsaoBlurFs)));
        yield return Case.Pair("effect ssao accumulate", SsaoPassVk.Text(PostChain.FullscreenVs, SsaoPass.AccumFs));
        yield return Case.Pair("effect camera velocity", MotionVectors.CameraText());
        yield return Case.Pair("effect id view", VkIdVizText());
    }

    private static Case OraclePostCase(string name, in PostChainVk.PostSource p, ExtenderLog log)
        => Case.Pair("post " + name, PostChainVk.Text(in p, -1, log, out string why) ?? new VkProgramText { Error = why });

    /// <summary>The full-screen chain. The hosted post chain is built at option mask 0 and each sharpen quality the
    /// engine's options reach; its stage without a chain to host is what is recorded.</summary>
    private static IEnumerable<Case> OraclePost(ExtenderLog log)
    {
        yield return OraclePostCase("resolve", PostChainVk.ResolveSource(), log);
        yield return OraclePostCase("bloom down", PostChainVk.BloomSource(RustHost.BloomSlotDown, out _), log);
        yield return OraclePostCase("bloom up", PostChainVk.BloomSource(RustHost.BloomSlotUp, out _), log);
        yield return OraclePostCase("oit resolve", VkOitSource(RustHost.OitSlotResolve), log);
        yield return OraclePostCase("oit reactive", VkOitSource(RustHost.OitSlotReact), log);
        yield return OraclePostCase("coverage seed", VkCoverSource(RustHost.CoverSlotSeed), log);
        yield return OraclePostCase("coverage resolve", VkCoverSource(RustHost.CoverSlotResolve), log);
        yield return OraclePostCase("highlight composite", VkHlSource(RustHost.HlComp), log);
        yield return OraclePostCase("highlight resolve", VkHlSource(RustHost.HlResolve), log);
        yield return OraclePostCase("trigger highlight", VkHlSource(RustHost.HlTrig), log);
        yield return OraclePostCase("cx_ssrtrace_f.glsl", VkSsrSource(RustHost.SsrSlotTrace), log);
        yield return OraclePostCase("cx_ssrres_f.glsl", VkSsrSource(RustHost.SsrSlotResolve), log);
        yield return OraclePostCase("cx_ssrhist_f.glsl", VkSsrSource(RustHost.SsrSlotHist), log);
        yield return OraclePostCase(PostStack.SkyCoverFs, PostStack.AuxSource(RustHost.PostAuxCover), log);
        yield return OraclePostCase(PostStack.SkyFogFs, PostStack.AuxSource(RustHost.PostAuxSkyFog), log);
        yield return OraclePostCase(PostStack.DofSkyFs, PostStack.AuxSource(RustHost.PostAuxDofSky), log);
        yield return OraclePostCase("taa resolve", PostStack.AuxSource(RustHost.PostAuxTaa), log);
        yield return OraclePostCase("movie", MovieService.VkSource(), log);
        foreach (string r in PostStack.OracleStages())
            if (r != FbPostStage.ShdFs) yield return OraclePostCase($"stack {r}", PostStack.OracleStage(r), log);
        yield return OraclePostCase("stack sharpen+vibrance", PostStack.SharpVibSource(), log);
        for (int q = 0; q < 3; q++)
        {
            FbPostStage.Arm(0, q);
            yield return OraclePostCase($"stack {FbPostStage.ShdFs} [quality {q}]", PostStack.OracleStage(FbPostStage.ShdFs), log);
        }
        FbPostStage.DropProgram();
        int level = SmaaStage.Level;
        for (byte l = 0; l < RustHost.StackSmaaWeight - RustHost.StackSmaaEdge; l++)
        {
            yield return OraclePostCase($"smaa edges [{SmaaStage.PresetName(l)}]", SmaaStage.VkSource((byte)(RustHost.StackSmaaEdge + l), out _), log);
            yield return OraclePostCase($"smaa weights [{SmaaStage.PresetName(l)}]", SmaaStage.VkSource((byte)(RustHost.StackSmaaWeight + l), out _), log);
        }
        SmaaStage.Level = level;
        yield return OraclePostCase("smaa blend", PostStack.OracleStage(SmaaStage.ShdBlendFs), log);
    }

    private static IEnumerable<Case> OracleGui(ExtenderLog log)
    {
        foreach (GuiPassVk.GuiProgram st in GuiPassVk.AllPrograms)
            yield return Case.Pair($"gui {st.Label}", GuiPassVk.Text(in st, log, false, out _, out _));
        foreach (bool front in (bool[])[true, false])
            yield return Case.Pair(front ? "gui model front" : "gui model accumulation",
                                   GuiPassVk.VariantText(GuiPassVk.Text("cx_gui_v.glsl", log), GuiPassVk.Text("cx_gui_f.glsl", log), front, log)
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
