using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    /// <summary>One run of the AO fixture: initial map AO (<c>CxHostAo</c>), blend factor, shader target AO, screenAo,
    /// height surfAo, and <c>uAoMapOff</c> (<c>/ao map 0</c>).</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct AoCase(float MapAo, float Blend, float LayerAo, float ScreenAo, float SurfAo, float MapOff);

    /// <summary>What the fixture left: raw written <c>cxAo</c>, clamped AO map value, and combined <c>occl</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct AoAnswer(float RawCxAo, float ClampedAo, float Occl);

    /// <summary><c>cx_fixao</c> through the shipped translator on the device, verifying <c>cxAo</c> seeds from
    /// <c>CxHostAo</c>, clamps to <c>[0, 1]</c>, leaves <c>screenAo</c>/<c>surfAo</c> intact, and turns off under
    /// <c>/ao map 0</c>.</summary>
    private static void ContentAoSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string env = ShaderSource.Get("cx_content_f.glsl");
        string decl = Declaration(env, "float " + ContentStage.AoName);
        const string Capability = "#define CX_AO 1\n";
        if (env.Contains(Capability, StringComparison.Ordinal)) decl += Capability;
        string feat = ShaderSource.Get("cx_featdecl.glsl");
        int featAt = feat.IndexOf("#define CX_FEAT_CONTENT0", StringComparison.Ordinal);
        bool hasTerm = decl.Length > Capability.Length && decl.EndsWith(Capability, StringComparison.Ordinal);
        check.Expect(hasTerm && featAt >= 0, "the content environment lost its cxAo term, or the feature list its content id");
        if (!hasTerm || featAt < 0) return;
        string synth = ShaderSource.Get("cx_ownlit_synth.glsl");
        const string AoOpen = "#ifdef CX_CONTENT_AO\n        // ADR 0061:";
        int aoAt = synth.IndexOf(AoOpen, StringComparison.Ordinal);
        int aoEnd = aoAt < 0 ? -1 : synth.IndexOf("#endif\n", aoAt, StringComparison.Ordinal);
        check.Expect(aoAt >= 0 && aoEnd > aoAt, "cx_ownlit_synth lost its CX_CONTENT_AO block");
        if (aoAt < 0 || aoEnd <= aoAt) return;
        string applyBlock = synth[aoAt..(aoEnd + "#endif\n".Length)];
        const string Stage = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\n"
                           + "uniform vec4 slotM;\nvoid main()\n{\n"
                           + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                           + "#ifdef CX_AO\n    cxAo = mix(cxAo, slotM.y, slotM.x);\n#endif\n"
                           + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";
        string? StageText(string name) => name == "cx_gold_ao" ? Stage : ContentStage.FixtureText(name);
        ContentStage.Result r = ContentStage.Translate("cx_gold_ao", true, StageText, TintEnv + decl, "", "", 8193, 37);
        check.Expect(r.Refused == null && r.Ao && !r.ForwardOnly, $"cx_gold_ao was refused, lacks Ao, or dropped deferred: {r.Refused}");
        if (r.Refused != null) return;
        int inF = Unsafe.SizeOf<AoCase>() / sizeof(float), outF = Unsafe.SizeOf<AoAnswer>() / sizeof(float);
        const string Label = "golden content ao";
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n#define discard return\n" + CaseBlocks(inF, outF)
            + feat[featAt..(feat.IndexOf('\n', featAt) + 1)] + "float CxHostAo = 1.0;\n" + r.Host
            + "void main()\n{\n    int i = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;\n"
            + "    cxGoldDye = vec4(uIn[i + 1], uIn[i + 2], 0.0, 0.0);\n    cxGoldSlot = vec4(0.0);\n"
            + "    vDraw = 0; uDraw[0].rot = vec4(1.0); uDraw[0].pbr = vec4(0.0); uDraw[0].spc = vec4(0.0);\n"
            + "    CxHostTexel = vec4(1.0); CxHostUV = vec2(0.0); CxHostMat = vec4(0.0);\n"
            + "    CxHostAo = uIn[i];\n"
            + $"    {ContentStage.AoName} = 9.0;\n"
            + "    FragmentColor = vec4(1.0); vFragmentNormal = vec3(0.0, 0.0, 1.0);\n"
            + "    float screenAo = uIn[i + 3], surfAo = uIn[i + 4], uAoMapOff = uIn[i + 5];\n"
            + "    vec3 orm = vec3(uIn[i], 1.0, 0.0); float occl = screenAo * surfAo * mix(orm.r, 1.0, uAoMapOff);\n"
            + "    CxHostSurface(CX_FEAT_CONTENT0);\n"
            + applyBlock
            + $"    uOut[o] = {ContentStage.AoName}; uOut[o + 1] = orm.r; uOut[o + 2] = occl;\n}}\n", Label);
        // Case 0: blend 0 leaves map AO; Case 1: blend 1 writes layer AO; Case 2: /ao map 0 disables cxAo; Case 3/4: clamps.
        AoCase[] cases =
        [
            new(0.8f, 0.0f, 0.2f, 0.7f, 0.9f, 0.0f),
            new(0.8f, 0.5f, 0.2f, 0.7f, 0.9f, 0.0f),
            new(0.8f, 1.0f, 0.2f, 0.7f, 0.9f, 1.0f),
            new(0.8f, 1.0f, -0.5f, 1.0f, 1.0f, 0.0f),
            new(0.8f, 1.0f, 1.8f, 1.0f, 1.0f, 0.0f),
        ];
        float[]? got = pipe.IsNull ? null
                     : RunCases(vk, log, pipe, cases.Length, MemoryMarshal.Cast<AoCase, float>(cases), cases.Length * outF, Label);
        vk.Destroy(pipe);
        check.Expect(got != null, "the content ao golden's stage was refused (logged above)");
        if (got == null) return;
        AoAnswer[] a = MemoryMarshal.Cast<float, AoAnswer>(got).ToArray();
        static bool Near(float x, float y) => MathF.Abs(x - y) < 1e-4f;
        check.Expect(Near(a[0].RawCxAo, 0.8f) && Near(a[0].Occl, 0.7f * 0.9f * 0.8f),
                     $"cxAo blend 0 must keep CxHostAo: got ({a[0].RawCxAo}, {a[0].Occl})");
        check.Expect(Near(a[1].RawCxAo, 0.5f) && Near(a[1].Occl, 0.7f * 0.9f * 0.5f),
                     $"cxAo blend 0.5 must write 0.5 into ambient occl: got ({a[1].RawCxAo}, {a[1].Occl})");
        check.Expect(Near(a[2].ClampedAo, 0.2f) && Near(a[2].Occl, 0.7f * 0.9f),
                     $"/ao map 0 must disable cxAo while keeping screenAo/surfAo: got ({a[2].ClampedAo}, {a[2].Occl})");
        check.Expect(Near(a[3].ClampedAo, 0.0f) && Near(a[4].ClampedAo, 1.0f),
                     $"cxAo must clamp to [0, 1]: got ({a[3].ClampedAo}, {a[4].ClampedAo})");
    }
}
