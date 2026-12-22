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

    /// <summary>The two fixtures that call <c>ComputeLighting()</c> themselves, through the shipped translator and lighting
    /// helpers on the device: <c>cx_fixinline</c> adds a glow after it, as self-illumination, and <c>cx_fixinlinegrade</c>
    /// halves the display colour, on a second run. Oracle: worked by hand, the lit colour plus <c>glow^2.2</c>, and the
    /// lit colour times <c>0.5^2.2</c>, at the alpha each writes.</summary>
    private static void ContentInlineSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        InlineCase[] cases = [new(new Vector3(0.5f, 0.25f, 1f), 0.5f, new Vector3(0.1f, 0.2f, 0.3f)),
                              new(new Vector3(0.5f, 0.25f, 1f), 0f, Vector3.Zero)];
        InlineAnswer[]? glow = ContentInlineRun(vk, check, log, "cx_fixinline", cases);
        InlineAnswer[]? grade = ContentInlineRun(vk, check, log, "cx_fixinlinegrade", cases);
        if (glow == null || grade == null) return;
        log.Info(FormattableString.Invariant($"GpuGolden: content inlined lighting, surface {glow[0].Surface}, glow {glow[0].Drawn}, dark {glow[1].Drawn}, graded {grade[0].Drawn}"));
        foreach (InlineAnswer a in new[] { glow[0], grade[0] })
            check.Expect(InlineNear(a.Surface, new Vector4(0.5f, 0.25f, 1f, 0.5f)),
                         FormattableString.Invariant($"the surface is what the stage hands ComputeLighting at the alpha it ends on, not {a.Surface}"));
        // 0.5^2.2 = 0.217638
        check.Expect(InlineNear(glow[0].Drawn, new Vector4(0.317638f, 0.417638f, 0.517638f, 0.5f)),
                     FormattableString.Invariant($"a glow of 0.5 lands on the lit colour as (0.3176, 0.4176, 0.5176), not {glow[0].Drawn}"));
        check.Expect(InlineNear(glow[1].Drawn, new Vector4(0f, 0f, 0f, 0.5f)),
                     FormattableString.Invariant($"a stage with no glow draws black in the dark, not {glow[1].Drawn}"));
        check.Expect(InlineNear(grade[0].Drawn, new Vector4(0.021764f, 0.043528f, 0.065291f, 0.5f)),
                     FormattableString.Invariant($"half the display colour is the lit one times 0.2176, not {grade[0].Drawn}"));
    }

    private static bool InlineNear(Vector4 a, Vector4 b) => Vector4.Distance(a, b) <= 2e-4f;

    /// <summary>Fixture <paramref name="resref"/> run as the lit program runs it: its surface body, the lit colour with the
    /// stage's self-illumination added, then its post body. Null, with the check failed, when a piece is gone or refused.</summary>
    private static InlineAnswer[]? ContentInlineRun(VkBackend vk, Checker check, ExtenderLog log, string resref, InlineCase[] cases)
    {
        string env = ShaderSource.Get("cx_content_f.glsl"), term = Declaration(env, "vec3 " + ContentStage.SelfIllumName);
        int from = env.IndexOf("#define CX_LIT_SURFACE 1", StringComparison.Ordinal);
        int to = from < 0 ? -1 : env.IndexOf("#ifndef CX_CON_HAS_ApplyTargetGroundHighlighting", from, StringComparison.Ordinal);
        string feat = ShaderSource.Get("cx_featdecl.glsl");
        int featAt = feat.IndexOf("#define CX_FEAT_CONTENT0", StringComparison.Ordinal);
        bool found = to > from && featAt >= 0 && term.Length > 0;
        check.Expect(found, "the content environment lost its inlined-lighting helpers, or the feature list its content id");
        if (!found) return null;
        ContentStage.Result r = ContentStage.Translate(resref, true, ContentStage.FixtureText, TintEnv + term + env[from..to], "", "", 8193, 37);
        check.Expect(r.Refused == null, $"{resref} was refused: {r.Refused}");
        if (r.Refused != null) return null;
        int inF = Unsafe.SizeOf<InlineCase>() / sizeof(float), outF = Unsafe.SizeOf<InlineAnswer>() / sizeof(float);
        string label = "golden content inlined lighting " + resref;
        // the stand-in's coverage cut is a discard, which a compute stage refuses; TintEnv's CxCoverCut never takes it
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n#define discard return\n" + CaseBlocks(inF, outF)
            + feat[featAt..(feat.IndexOf('\n', featAt) + 1)] + r.Host
            + "void main()\n{\n    int i = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;\n"
            + "    cxGoldDye = vec4(uIn[i], uIn[i + 1], uIn[i + 2], uIn[i + 3]);\n    cxGoldSlot = vec4(0.0);\n"
            + "    vDraw = 0; uDraw[0].rot = vec4(1.0); uDraw[0].pbr = vec4(0.0); uDraw[0].spc = vec4(0.0);\n"
            + "    CxHostTexel = vec4(1.0); CxHostUV = vec2(0.0); CxHostMat = vec4(0.0);\n"
            + "    FragmentColor = vec4(1.0); vFragmentNormal = vec3(0.0, 0.0, 1.0);\n"
            + "    CxHostSurface(CX_FEAT_CONTENT0);\n    vec4 s = FragmentColor;\n"
            + $"    vec4 c = CxHostPost(vec4(vec3(uIn[i + 4], uIn[i + 5], uIn[i + 6]) + {ContentStage.SelfIllumName}, 1.0));\n"
            + "    for (int k = 0; k < 4; k++) { uOut[o + k] = s[k]; uOut[o + 4 + k] = c[k]; }\n}\n", label);
        float[]? got = pipe.IsNull ? null
                     : RunCases(vk, log, pipe, cases.Length, MemoryMarshal.Cast<InlineCase, float>(cases), cases.Length * outF, label);
        vk.Destroy(pipe);
        check.Expect(got != null, $"the inlined-lighting golden's {resref} stage was refused (logged above)");
        return got == null ? null : MemoryMarshal.Cast<float, InlineAnswer>(got).ToArray();
    }
}
