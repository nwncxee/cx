using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Case = CX.Alloy.ShaderOracle.Case;

namespace CX.Alloy;

/// <summary>The programs a server's stages become, from the fixtures the content suites translate: a pair hosted in all
/// five variants, a sky pair, the GUI twins and a native stage's passes. The client build the stages are told of is
/// written here, so a new game build moves no row.</summary>
internal static class ShaderOracleContent
{
    internal const int BuildVersion = 8193, BuildRevision = 37;
    private const string End = "// $VANILLA-END";

    internal static ContentStage.Result Translate(string stage, bool fragment, string ahead, ContentStage.Result? vertex = null,
                                                  string partner = "", bool sky = false, Func<string, string?>? chain = null)
        => ContentStage.Translate(stage, fragment, chain ?? ContentStage.FixtureText,
                                  !fragment ? AlloyRenderer.ContentEnvVs : sky ? AlloyRenderer.SkyEnvFs : AlloyRenderer.ContentEnvFs,
                                  fragment && !sky ? AlloyRenderer.VanillaEnvDefs : "", ahead, BuildVersion, BuildRevision, vertex, partner, sky);

    internal static IEnumerable<Case> Cases(ExtenderLog log)
        => Lit(log).Concat(Sky(log)).Concat(Gui(log)).Concat(PostChainHost(log)).Concat(StageResources.OracleCases());

    /// <summary><paramref name="text"/>'s region under <paramref name="mark"/> filled with <paramref name="body"/>'s answer
    /// to the text ahead of it.</summary>
    private static string Fill(string text, string mark, Func<string, string> body)
    {
        int at = text.IndexOf(mark, StringComparison.Ordinal), start = text.IndexOf('\n', at) + 1,
            end = text.IndexOf(End, start, StringComparison.Ordinal);
        return text[..start] + body(text[..start]) + text[end..];
    }

    private static IEnumerable<Case> Lit(ExtenderLog log)
    {
        const string V = "cx_fixvs", F = "cx_fixture";
        (string litVs, string litFs) = VkPrograms.LitPair(log);
        ContentStage.Result? vr = null;
        string vs = ShaderStages.AfterVersion(
            Fill(ContentPrograms.WithRegion(litVs, ContentPrograms.VsLib, VanillaShader.ContentVsMark, V, F, ContentPrograms.VsStub)!,
                 VanillaShader.ContentVsMark, ahead => (vr = Translate(V, false, ahead, partner: F)).Host), AlloyRenderer.BindlessPrologue);
        string region = ContentPrograms.WithRegion(litFs, ContentPrograms.FsLib, VanillaShader.ContentMark, F, V, ContentPrograms.RegionStub)!;
        string fs = Fill(region, VanillaShader.ContentMark, ahead => Translate(F, true, ahead, vr, V).Host);
        foreach (Case c in Variants("content pair", vs, fs, log)) yield return c;
        // the pair as it draws when both halves are refused: the stubs
        string bare = ShaderStages.AfterVersion(
            ContentPrograms.WithRegion(litVs, ContentPrograms.VsLib, VanillaShader.ContentVsMark, V, F, ContentPrograms.VsStub)!, AlloyRenderer.BindlessPrologue);
        foreach (Case c in Variants("content stub", bare, region, log)) yield return c;
        // a server's inc_target is spliced ahead of the pair, which then leaves its own stand-in out
        const string Target = "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) { FragmentColor.rgb *= 1.0; }\n";
        string server = Fill(Fill(region, VanillaShader.Override + TargetOverride.Resref, _ => Target + TargetOverride.Adapter(Target, null)),
                             VanillaShader.ContentMark, ahead => Translate(F, true, ahead, vr, V).Host);
        yield return Variant("content pair under a server's inc_target", vs, server, ContentVariant.Forward, log);
    }

    /// <summary>One variant of a pair by the renderer's own steps: the splice once for the pair, the variant's defines on
    /// the spliced texts, then the translation its worker runs.</summary>
    private static Case Variant(string name, string vs, string fs, ContentVariant v, ExtenderLog log)
    {
        (string splicedVs, string splicedFs) = VkPrograms.Splice(vs, fs, log, "shader oracle");
        (string variantVs, string variantFs) = ContentPrograms.VariantText(splicedVs, splicedFs, v);
        return Case.Pair(name, VkPrograms.ContentTranslateSpliced(variantVs, variantFs, v, -1, -1, out _));
    }

    private static IEnumerable<Case> Variants(string name, string vs, string fs, ExtenderLog log)
        => Enum.GetValues<ContentVariant>().Select(v => Variant($"{name} {v}", vs, fs, v, log));

    private static Case SkyCase(string name, string vs, string fs, bool native, Func<string, string?> chain, ExtenderLog log)
    {
        var saved = ShaderResource.FreshLooseOverride;
        try
        {
            StageResources.Forget();
            ContentStage.Forget();
            ShaderResource.FreshLooseOverride = (r, type) => type == ShaderResource.ResTypeShd && chain(r) is { } text
                ? System.Text.Encoding.UTF8.GetBytes(text) : null;
            int stage = native ? StageResources.Declare(StageResources.Prefix + fs, log) : -1;
            VkProgramText t = VkPrograms.SkyText(vs, fs, false, native, -1, stage, log, out _) ?? new VkProgramText { Error = "no sky text" };
            (t.Vs, t.Fs) = (Pinned(t.Vs), Pinned(t.Fs));
            return Case.Pair(name, t);
        }
        finally
        {
            ShaderResource.FreshLooseOverride = saved;
            StageResources.Forget();
            ContentStage.Forget();
        }
    }

    /// <summary>A server's hosted sky by the renderer's own path, the resource chain answering with the fixtures.</summary>
    private static IEnumerable<Case> Sky(ExtenderLog log)
    {
        const string V = "cx_fixskyv", F = "cx_fixskyf", Native = "sc_nat_sky";
        const string Text = "#pragma cx_image uSkyLut tex2d 16 16 rgba16f\nlayout(rgba16f) uniform writeonly image2D uSkyLut;\n"
                          + "void main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 1.0) + vec4(lightAreaDiffuse, 0.0); }\n";
        yield return SkyCase("sky pair", V, F, false, ContentStage.FixtureText, log);
        yield return SkyCase("sky stock vertex", "", F, false, ContentStage.FixtureText, log);
        yield return SkyCase("sky native stage", "", Native, true, n => n == StageResources.Prefix + Native ? Text : null, log);
    }

    private const string TwinNoise = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nuniform sampler2D texUnitNoise;\n"
        + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    if (texNoiseBound == 0) FragmentColor.rgb *= texture(texUnitNoise, vec2(0.0)).rgb;\n"
        + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";
    private const string ModelVs = "#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nattribute vec4 vCustomColor;\nattribute vec2 vTcIn1;\n"
        + "varying vec2 coverageUV;\nuniform float amplitude = 0.01;\nvoid main() {\n    ApplyStandardShader();\n    coverageUV = vTcIn1;\n"
        + "    vPosView.x += amplitude * vCustomColor.r * sin(float(worldtimerTimeOfDay) * 0.001);\n    gl_Position = m_proj * vec4(vPosView, 1.0);\n}\n";
    private const string ModelFs = "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nuniform sampler2D texUnit9;\nvarying vec2 coverageUV;\n"
        + "void main() {\n    SetupStandardShaderInputs();\n    FragmentColor.a = texture2D(texUnit9, coverageUV).b;\n    if (FragmentColor.a < 0.01) discard;\n    ApplyStandardShader();\n}\n";
    private const string EngineVs = "#version 330 core\n#define attribute in\n#define varying out\nattribute vec4 vPos;\nattribute vec2 vTcIn;\nuniform mat4 m_mvp;\n"
        + "varying vec2 vUv;\nvoid main() { vUv = vTcIn; gl_Position = m_mvp * vPos; }\n";
    private const string EngineFs = "#version 330 core\n#define varying in\n#define texture2D texture\nuniform sampler2D texUnit0;\nuniform float fGain;\nvarying vec2 vUv;\n"
        + "out vec4 cxFrag;\nvoid main() { cxFrag = texture2D(texUnit0, vUv) * fGain; }\n";

    /// <summary>The interface's hosted pairs: a twin inside Alloy's program, a model view's pair, and a pair compiled as
    /// the engine compiles it.</summary>
    private static IEnumerable<Case> Gui(ExtenderLog log)
    {
        const string Noise = "cx_sc_twinnoise", V = "cx_test_mdl_v", F = "cx_test_mdl_f";
        static Case Twin(string name, VkProgramText? t)
        {
            if (t == null) return Case.Pair(name, new VkProgramText { Error = "refused (logged)" });
            (t.Vs, t.Fs) = (Pinned(t.Vs), Pinned(t.Fs));
            return Case.Pair(name, t);
        }
        static VkProgramText? Text(bool made, string vs, string fs) => made ? VkGlsl.Translate(vs, fs, new Dictionary<string, uint>()) : null;
        bool twin = GuiContent.TwinText("vslit", Noise, [], n => n == Noise ? TwinNoise : null, log, false, out string vs, out string fs);
        yield return Twin("gui twin", Text(twin, vs, fs));
        foreach (bool front in (bool[])[true, false])
            yield return Twin(front ? "gui twin front" : "gui twin accumulation", GuiPassVk.OracleWeighted(vs, fs, front));
        static string? Chain(string n) => n == V ? ModelVs : n == F ? ModelFs : null;
        // the pair's lanes, which the renderer reads off the pair's facts
        ContentStage.Param[] lanes = ContentStage.ModelVertex(V, F, Chain, ShaderSource.Get("cx_model_v.glsl"), log).Params;
        bool model = GuiContent.TwinText(V, F, lanes, Chain, log, true, out string mvs, out string mfs);
        yield return Twin("gui model pair", Text(model, mvs, mfs));
        (string evs, string efs) = GuiContent.EnginePair(EngineVs, EngineFs);
        yield return Case.Pair("gui engine pair", VkGlsl.Translate(evs, efs, GuiContent.VkUnits));
    }

    internal const string ChainInc = "uniform float scriptableFloat1;\nvec3 CxOracleGrade(vec3 c) { return c * (1.0 + scriptableFloat1); }\n",
        ChainFs = "#define SHADER_TYPE 2\n#include \"inc_common\"\n#include \"inc_oracle\"\nuniform sampler2D texFBColor;\nvoid main()\n{\n"
                + "    vec4 c = texture2D(texFBColor, vVertexTexCoords);\n    gl_FragColor = vec4(CxOracleGrade(c.rgb), c.a);\n}\n",
        NativeFs = "#pragma cx_image cxGlare view 2 rgba16f\nuniform sampler2D cxGlare;\nvoid main() { gl_FragColor = texture(cxGlare, vec2(0.5)); }\n";

    /// <summary>The hosted post stage as a server's chain fills it: the chain's own stage with an include, and its native
    /// twin, whose image takes a unit of its own.</summary>
    private static IEnumerable<Case> PostChainHost(ExtenderLog log)
    {
        foreach (bool native in (bool[])[false, true])
        {
            var saved = ShaderResource.FreshLooseOverride;
            VkProgramText t;
            try
            {
                StageResources.Forget();
                ShaderResource.FreshLooseOverride = (r, type) => type != ShaderResource.ResTypeShd ? null : r switch
                {
                    FbPostStage.ChainStage => System.Text.Encoding.UTF8.GetBytes(ChainFs),
                    "inc_oracle" => System.Text.Encoding.UTF8.GetBytes(ChainInc),
                    StageResources.Prefix + FbPostStage.ChainStage when native => System.Text.Encoding.UTF8.GetBytes(NativeFs),
                    _ => null,
                };
                t = PostStack.OracleHosted(2, log);
            }
            finally
            {
                ShaderResource.FreshLooseOverride = saved;
                FbPostStage.Forget();
                StageResources.Forget();
            }
            yield return Case.Pair(native ? "post chain, native stage" : "post chain", t);
        }
    }

    /// <summary><paramref name="text"/> told of the recorded client build in place of the one this process carries.</summary>
    internal static string Pinned(string text)
        => string.Join('\n', text.Split('\n').Select(l => l.StartsWith("#define BUILD_VERSION ", StringComparison.Ordinal) ? $"#define BUILD_VERSION {BuildVersion}"
                                                        : l.StartsWith("#define BUILD_REVISION ", StringComparison.Ordinal) ? $"#define BUILD_REVISION {BuildRevision}" : l));
}
