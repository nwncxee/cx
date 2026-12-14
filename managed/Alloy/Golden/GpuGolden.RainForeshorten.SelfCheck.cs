using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Rain streak foreshortening and nadir basis golden: the shipped <c>CxWxQuad</c> from <c>cx_wx_quad</c> evaluated
/// across viewing angles off the fall axis (90°, 30°, 2°, 0°) and snow at the exact nadir. Oracle: exact projected
/// lengths <c>0.003 + 1.5 * 12 / 60 * sin(theta)</c> and unit camera-facing basis dot <c>1.0</c>, written by hand.
/// </summary>
internal static partial class GpuGolden
{
    private const int RainForeshortenIn = 4;
    private const int RainForeshortenOut = 4;

    private static void RainForeshortenSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string quad = ShaderSource.Get("cx_wx_quad.glsl");
        bool have = Function(quad, "CxWxCorner CxWxQuad(").Length > 0;
        check.Expect(have, "rain foreshorten: cx_wx_quad declares CxWxQuad");
        if (!have) return;

        string src = Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(RainForeshortenIn, RainForeshortenOut) + """
            const mat4 uView = mat4(1.0);
            const vec3 uEye = vec3(0.0);
            const vec2 uQuad = vec2(0.05, 0.05);
            const float uSpeed = 12.0;
            const float uBlur = 1.5;
            const float uPxScale = 1247.0;
            vec3 uFall;
            int uKind;
            """ + quad + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                uKind = int(uIn[i]);
                uFall = vec3(uIn[i + 1u], uIn[i + 2u], uIn[i + 3u]);
                vec4 r0 = vec4(0.0, 0.0, -2.0, 0.05);
                vec4 r1 = vec4(1.0, 1.0, 1.0, 1.0);
                vec4 r2 = vec4(0.0);
                vec4 r3 = vec4(0.0, 0.0, 1.0, 1.0);
                vec4 r4 = vec4(0.0, 0.0, 0.0, 1.0);
                CxWxCorner bl = CxWxQuad(r0, r1, r2, r3, r4, vec2(-1.0, -1.0));
                CxWxCorner br = CxWxQuad(r0, r1, r2, r3, r4, vec2( 1.0, -1.0));
                CxWxCorner tl = CxWxQuad(r0, r1, r2, r3, r4, vec2(-1.0,  1.0));
                uOut[o]      = length(tl.pos - bl.pos);
                uOut[o + 1u] = length(br.pos - bl.pos);
                uOut[o + 2u] = dot(cross(tl.side, tl.up), vec3(0.0, 0.0, 1.0));
                uOut[o + 3u] = tl.seed;
            }
            """;

        PipelineId pipe = vk.CreateCompute(src, "golden rain foreshorten");
        float sin2 = MathF.Sin(2f * MathF.PI / 180f);
        float cos2 = MathF.Cos(2f * MathF.PI / 180f);
        float[] cases =
        [
            1f, 0f, -1f,    0f,                 // 0: rain side-on (90°)
            1f, 0f, -0.5f, -0.8660254f,         // 1: rain 30° off fall axis
            1f, 0f, -sin2, -cos2,               // 2: rain 2° off fall axis (near vanishing point)
            1f, 0f,  0f,   -1f,                 // 3: rain 0° along fall axis (vanishing point)
            2f, 0f,  0f,   -1f,                 // 4: snow at exact nadir
        ];
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 5, cases, 5 * RainForeshortenOut, "golden rain foreshorten");
        vk.Destroy(pipe);
        check.Expect(got != null, "rain foreshorten: the stage was refused (logged above)");
        if (got == null) return;

        int o0 = 0, o1 = RainForeshortenOut, o2 = 2 * RainForeshortenOut, o3 = 3 * RainForeshortenOut, o4 = 4 * RainForeshortenOut;
        log.Info(FormattableString.Invariant(
            $"GpuGolden: rain foreshorten, 90° {got[o0] * 1000:F1}x{got[o0 + 1] * 1000:F2} mm, 30° {got[o1] * 1000:F1} mm, 2° {got[o2] * 1000:F1} mm, 0° {got[o3] * 1000:F2}x{got[o3 + 1] * 1000:F2} mm, snow nadir {got[o4] * 1000:F1}x{got[o4 + 1] * 1000:F1} mm"));

        check.Expect(MathF.Abs(got[o0] - 0.303f) < 0.002f && MathF.Abs(got[o0 + 1] - 0.003f) < 0.0005f
                  && MathF.Abs(got[o0 + 2] - 1f) < 1e-4f && got[o0 + 3] > 0f,
            FormattableString.Invariant($"rain foreshorten 90°: expected 303x3 mm and unit eye basis, got {got[o0] * 1000:F1}x{got[o0 + 1] * 1000:F2} mm, dot {got[o0 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o1] - 0.153f) < 0.002f && MathF.Abs(got[o1 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"rain foreshorten 30°: expected 153 mm streak, got {got[o1] * 1000:F1} mm, dot {got[o1 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o2] - 0.0135f) < 0.001f && got[o2] * 0.5f < 2f * sin2 && MathF.Abs(got[o2 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"rain foreshorten 2°: expected ~13.5 mm (never crossing vanishing ray), got {got[o2] * 1000:F1} mm, dot {got[o2 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o3] - 0.003f) < 0.0005f && MathF.Abs(got[o3 + 1] - 0.003f) < 0.0005f
                  && MathF.Abs(got[o3 + 2] - 1f) < 1e-4f && got[o3 + 3] > 0f,
            FormattableString.Invariant($"rain foreshorten 0°: looking straight down fall axis must collapse to a 3 mm bead, got {got[o3] * 1000:F2}x{got[o3 + 1] * 1000:F2} mm, dot {got[o3 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o4] - 0.05f) < 0.001f && MathF.Abs(got[o4 + 1] - 0.05f) < 0.001f
                  && MathF.Abs(got[o4 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"snow nadir: expected 50x50 mm quad with valid basis, got {got[o4] * 1000:F1}x{got[o4 + 1] * 1000:F1} mm, dot {got[o4 + 2]:F4}"));
    }
}
