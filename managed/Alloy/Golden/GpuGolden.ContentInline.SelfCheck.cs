using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    /// <summary>One run of the inlined-lighting fixture: its surface colour, its glow, and the linear lit colour Alloy hands back.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct InlineCase(Vector3 Surface, float Glow, Vector3 Lit);

    /// <summary>The surface the stage left for the lights, and the colour it drew once lit.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct InlineAnswer(Vector4 Surface, Vector4 Drawn);

    /// <summary><c>cx_fixinline</c>, a stage that calls <c>ComputeLighting()</c> from its own copy of <c>ApplyStandardShader()</c>,
    /// through the shipped translator and lighting helpers on the device. Oracle: worked by hand, the lit colour plus
    /// <c>glow^2.2</c>, at the alpha the stage writes.</summary>
    private static void ContentInlineSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string env = ShaderSource.Get("cx_content_f.glsl");
        int from = env.IndexOf("int cxConLitRun = 0;", StringComparison.Ordinal);
        int to = from < 0 ? -1 : env.IndexOf("#ifndef CX_CON_HAS_ApplyTargetGroundHighlighting", from, StringComparison.Ordinal);
        string feat = ShaderSource.Get("cx_featdecl.glsl");
        int featAt = feat.IndexOf("#define CX_FEAT_CONTENT0", StringComparison.Ordinal);
        check.Expect(to > from && featAt >= 0, "the content environment lost its inlined-lighting helpers, or the feature list its content id");
        if (to <= from || featAt < 0) return;
        ContentStage.Result r = ContentStage.Translate("cx_fixinline", true, ContentStage.FixtureText, TintEnv + env[from..to], "", "", 8193, 37);
        check.Expect(r.Refused == null, $"cx_fixinline was refused: {r.Refused}");
        if (r.Refused != null) return;
        int inF = Unsafe.SizeOf<InlineCase>() / sizeof(float), outF = Unsafe.SizeOf<InlineAnswer>() / sizeof(float);
        const string Label = "golden content inlined lighting";
        // the stand-in's coverage cut is a discard, which a compute stage refuses; TintEnv's CxCoverCut never takes it
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n#define discard return\n" + CaseBlocks(inF, outF)
            + feat[featAt..(feat.IndexOf('\n', featAt) + 1)] + r.Host
            + "void main()\n{\n    int i = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;\n"
            + "    cxGoldDye = vec4(uIn[i], uIn[i + 1], uIn[i + 2], uIn[i + 3]);\n    cxGoldSlot = vec4(0.0);\n"
            + "    vDraw = 0; uDraw[0].rot = vec4(1.0); uDraw[0].pbr = vec4(0.0); uDraw[0].spc = vec4(0.0);\n"
            + "    CxHostTexel = vec4(1.0); CxHostUV = vec2(0.0); CxHostMat = vec4(0.0);\n"
            + "    FragmentColor = vec4(1.0); vFragmentNormal = vec3(0.0, 0.0, 1.0);\n"
            + "    CxHostSurface(CX_FEAT_CONTENT0);\n    vec4 s = FragmentColor;\n"
            + "    vec4 c = CxHostPost(vec4(uIn[i + 4], uIn[i + 5], uIn[i + 6], 1.0));\n"
            + "    for (int k = 0; k < 4; k++) { uOut[o + k] = s[k]; uOut[o + 4 + k] = c[k]; }\n}\n", Label);
        InlineCase[] cases = [new(new Vector3(0.5f, 0.25f, 1f), 0.5f, new Vector3(0.1f, 0.2f, 0.3f)),
                              new(new Vector3(0.5f, 0.25f, 1f), 0f, Vector3.Zero)];
        float[]? got = pipe.IsNull ? null
                     : RunCases(vk, log, pipe, cases.Length, MemoryMarshal.Cast<InlineCase, float>(cases), cases.Length * outF, Label);
        vk.Destroy(pipe);
        check.Expect(got != null, "the content inlined-lighting golden's stage was refused (logged above)");
        if (got == null) return;
        InlineAnswer[] a = MemoryMarshal.Cast<float, InlineAnswer>(got).ToArray();
        log.Info(FormattableString.Invariant($"GpuGolden: content inlined lighting, surface {a[0].Surface}, drawn {a[0].Drawn}, dark {a[1].Drawn}"));
        check.Expect(Vector4.Distance(a[0].Surface, new Vector4(0.5f, 0.25f, 1f, 0.5f)) <= 2e-4f,
                     FormattableString.Invariant($"the surface is what the stage hands ComputeLighting at the alpha it ends on, not {a[0].Surface}"));
        // 0.5^2.2 = 0.217638
        check.Expect(Vector4.Distance(a[0].Drawn, new Vector4(0.317638f, 0.417638f, 0.517638f, 0.5f)) <= 2e-4f,
                     FormattableString.Invariant($"a glow of 0.5 lands on the lit colour as (0.3176, 0.4176, 0.5176), not {a[0].Drawn}"));
        check.Expect(TintNear(new Vector3(a[1].Drawn.X, a[1].Drawn.Y, a[1].Drawn.Z), Vector3.Zero),
                     FormattableString.Invariant($"a stage with no glow draws black in the dark, not {a[1].Drawn}"));
    }
}
