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
/// seven variants, a sky pair, the GUI twins and a native stage's passes. The client build the stages are told of is
/// written here, so a new game build moves no row.</summary>
internal static class ShaderOracleContent
{
    internal const int BuildVersion = 8193, BuildRevision = 37;

    internal static ContentStage.Result Translate(string stage, bool fragment, string ahead, ContentStage.Result? vertex = null,
                                                  string partner = "", bool sky = false, Func<string, string?>? chain = null)
        => ContentStage.Translate(stage, fragment, chain ?? ContentStage.FixtureText,
                                  !fragment ? AlloyRenderer.ContentEnvVs : sky ? AlloyRenderer.SkyEnvFs : AlloyRenderer.ContentEnvFs,
                                  fragment && !sky ? AlloyRenderer.VanillaEnvDefs : "", ahead, BuildVersion, BuildRevision, vertex, partner, sky);

    internal static IEnumerable<Case> Cases(ExtenderLog log)
        => Lit().Concat(Sky(log)).Concat(Gui(log)).Concat(PostChainHost(log)).Concat(StageResources.OracleCases());

    /// <summary>A program told of the client build the table is recorded for.</summary>
    private static Case Hosted(string name, VkProgramText t)
    {
        (t.Vs, t.Fs) = (Pinned(t.Vs), Pinned(t.Fs));
        return Case.Pair(name, t);
    }

    private static IEnumerable<Case> Lit()
    {
        const string V = "cx_fixvs", F = "cx_fixture";
        foreach (bool host in (bool[])[true, false])
        {
            VkProgramText[] all = HostedFixture.Pair(V, F, ContentStage.FixtureText, host);
            // the pair, and as it draws when both halves are refused: the stubs
            foreach (ContentVariant v in Enum.GetValues<ContentVariant>())
                yield return Hosted($"content {(host ? "pair" : "stub")} {v}", host ? Unmarked(all[(int)v]) : all[(int)v]);
        }
        // a server's inc_target is spliced ahead of the pair, which then leaves its own stand-in out; the splice ends its last line
        const string Target = "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) { FragmentColor.rgb *= 1.0; }";
        yield return Hosted("content pair under a server's inc_target",
                            Unmarked(HostedFixture.Pair(V, F, n => n == TargetOverride.Resref ? Target : ContentStage.FixtureText(n), server: true)[(int)ContentVariant.Forward]));
    }

    /// <summary>A hosted pair without the two marks around each half's environment, which the table was recorded without: the
    /// renderer writes them for a hak's copy of that library to land between. A half that lacks them is an error.</summary>
    private static VkProgramText Unmarked(VkProgramText t)
    {
        if (t.Error != null) return t;
        (string? vs, string? fs) = (Without(t.Vs, "cx_content_v"), Without(t.Fs, "cx_content_f"));
        if (vs == null || fs == null) return new VkProgramText { Error = "a half's environment is not marked once as a library" };
        (t.Vs, t.Fs) = (vs, fs);
        return t;

        static string? Without(string text, string lib)
        {
            string[] open = text.Split("\n" + ShaderSource.LibMark + lib + "\n");
            string[] close = open.Length == 2 ? open[1].Split("\n" + ShaderSource.EndMark + lib + "\n") : [];
            return close.Length == 2 ? $"{open[0]}\n{close[0]}\n{close[1]}" : null;
        }
    }

    /// <summary>A server's hosted sky by the renderer's own path, the resource chain answering with the fixtures.</summary>
    private static IEnumerable<Case> Sky(ExtenderLog log)
    {
        const string V = "cx_fixskyv", F = "cx_fixskyf", Native = "sc_nat_sky";
        const string Text = "#pragma cx_image uSkyLut tex2d 16 16 rgba16f\nlayout(rgba16f) uniform writeonly image2D uSkyLut;\n"
                          + "void main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 1.0) + vec4(lightAreaDiffuse, 0.0); }\n";
        yield return Hosted("sky pair", HostedFixture.Sky(V, F, false, ContentStage.FixtureText, log));
        yield return Hosted("sky stock vertex", HostedFixture.Sky("", F, false, ContentStage.FixtureText, log));
        yield return Hosted("sky native stage", HostedFixture.Sky("", Native, true, n => n == StageResources.Prefix + Native ? Text : null, log));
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
        static VkProgramText? Text(bool made, string vs, string fs) => made ? RustHost.GlslPair(vs, fs, new Dictionary<string, uint>(), scalarBlocks: VulkanToolchain.ScalarBlocks) : null;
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
        yield return Case.Pair("gui engine pair", RustHost.GlslPair(evs, efs, GuiContent.VkUnits, scalarBlocks: VulkanToolchain.ScalarBlocks));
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
