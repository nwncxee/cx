using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Water body shadow attenuation golden: verifies <c>CxWaterBodyShadow</c> from the shipped <c>cx_water_fmain.glsl</c>
/// stays 0 when shallow water transmits the already-shadowed riverbed, rises smoothly through mid-opacity water, and
/// reaches 1 when water opacity hides the bed.
/// </summary>
internal static partial class GpuGolden
{
    private static void WaterShadowSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string waterMain = ShaderSource.Get("cx_water_fmain.glsl");
        string decl = Declaration(waterMain, "CX_WATER_BODY_SHADOW");
        string fn = Function(waterMain, "float CxWaterBodyShadow(");
        bool have = decl.Length > 0 && fn.Length > 0;
        check.Expect(have, "water shadow: cx_water_fmain declares CX_WATER_BODY_SHADOW and CxWaterBodyShadow");
        if (!have) return;

        string src = Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(1, 1)
            + decl + fn
            + """
              void main()
              {
                  uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                  uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                  uOut[o] = CxWaterBodyShadow(uIn[i]);
              }
              """;

        PipelineId pipe = vk.CreateCompute(src, "golden water shadow");
        if (pipe.IsNull) { check.Expect(false, "water shadow: compute stage refused"); return; }

        float[] input = [0.90f, 0.35f, 0.15f, 0.04f, 0.025f, 0.015f, 0.005f, 0.0f];
        float[]? got = RunCases(vk, log, pipe, input.Length, input, input.Length, "golden water shadow");
        vk.Destroy(pipe);
        check.Expect(got != null, "water shadow: the stage was refused (logged above)");
        if (got == null) return;

        bool clearBedOff = MathF.Abs(got[0]) < 1e-5f && MathF.Abs(got[1]) < 1e-5f
                        && MathF.Abs(got[2]) < 1e-5f && MathF.Abs(got[3]) < 1e-5f;
        bool midRamp = got[4] > 0f && got[4] < 1f && got[5] > got[4] && got[5] < 1f;
        bool deepFull = MathF.Abs(got[6] - 1f) < 1e-5f && MathF.Abs(got[7] - 1f) < 1e-5f;
        check.Expect(clearBedOff && midRamp && deepFull,
            $"water shadow: visible bed clears ({got[0]:F3},{got[1]:F3},{got[2]:F3},{got[3]:F3}), deep ramps ({got[4]:F3} < {got[5]:F3}), opaque fills ({got[6]:F3},{got[7]:F3})");
    }
}
