using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Rain streak foreshortening, axial visibility, and nadir basis golden: the shipped <c>CxWxQuad</c> from
/// <c>cx_wx_quad</c> evaluated across viewing angles off the fall axis (90°, 30°, 2°, 0° near and 0° at 10 m) and snow
/// at the exact nadir. Oracle: hand-computed projected streak lengths, conserved visibility bounds, and unit
/// camera-facing basis dot <c>1.0</c>.
/// </summary>
internal static partial class GpuGolden
{
    private const int RainForeshortenIn = 5;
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
                float dist = uIn[i + 4u];
                vec4 r0 = vec4(0.0, 0.0, -dist, 0.05);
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
            1f, 0f, -1f,    0f,          2f,    // 0: rain side-on (90°) at 2 m
            1f, 0f, -0.5f, -0.8660254f,  2f,    // 1: rain 30° off fall axis at 2 m
            1f, 0f, -sin2, -cos2,        2f,    // 2: rain 2° off fall axis at 2 m (near vanishing point)
            1f, 0f,  0f,   -1f,          2f,    // 3: rain 0° along fall axis at 2 m (vanishing point)
            1f, 0f,  0f,   -1f,         10f,    // 4: rain 0° along fall axis at 10 m (mid-distance visibility)
            2f, 0f,  0f,   -1f,          2f,    // 5: snow at exact nadir
        ];
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 6, cases, 6 * RainForeshortenOut, "golden rain foreshorten");
        vk.Destroy(pipe);
        check.Expect(got != null, "rain foreshorten: the stage was refused (logged above)");
        if (got == null) return;

        int o0 = 0, o1 = RainForeshortenOut, o2 = 2 * RainForeshortenOut, o3 = 3 * RainForeshortenOut,
            o4 = 4 * RainForeshortenOut, o5 = 5 * RainForeshortenOut;
        log.Info(FormattableString.Invariant(
            $"GpuGolden: rain foreshorten, 90° {got[o0] * 1000:F1}x{got[o0 + 1] * 1000:F2} mm seed {got[o0 + 3]:F2}, 30° {got[o1] * 1000:F1} mm, 2° {got[o2] * 1000:F1} mm, 0°@2m {got[o3] * 1000:F2}x{got[o3 + 1] * 1000:F2} mm seed {got[o3 + 3]:F2}, 0°@10m {got[o4] * 1000:F1}x{got[o4 + 1] * 1000:F1} mm seed {got[o4 + 3]:F2}, snow nadir {got[o5] * 1000:F1}x{got[o5 + 1] * 1000:F1} mm"));

        check.Expect(MathF.Abs(got[o0] - 0.303f) < 0.002f && MathF.Abs(got[o0 + 1] - 0.003f) < 0.0005f
                  && MathF.Abs(got[o0 + 2] - 1f) < 1e-4f && MathF.Abs(got[o0 + 3] - 1f) < 1e-3f,
            FormattableString.Invariant($"rain foreshorten 90°: expected 303x3 mm seed 1.0 and unit eye basis, got {got[o0] * 1000:F1}x{got[o0 + 1] * 1000:F2} mm seed {got[o0 + 3]:F3}, dot {got[o0 + 2]:F4}"));

        check.Expect(got[o1] > 0.14f && got[o1] < 0.22f && MathF.Abs(got[o1 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"rain foreshorten 30°: expected foreshortened streak in 140..220 mm, got {got[o1] * 1000:F1} mm, dot {got[o1 + 2]:F4}"));

        check.Expect(got[o2] > 0.010f && got[o2] < 0.025f && got[o2] * 0.5f < 2f * sin2 && MathF.Abs(got[o2 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"rain foreshorten 2°: expected short streak in 10..25 mm (never crossing vanishing ray), got {got[o2] * 1000:F1} mm, dot {got[o2 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o3] - 0.003f) < 0.0005f && MathF.Abs(got[o3 + 1] - 0.003f) < 0.0005f
                  && MathF.Abs(got[o3 + 2] - 1f) < 1e-4f && got[o3 + 3] >= 1f && got[o3 + 3] <= 1.4f,
            FormattableString.Invariant($"rain foreshorten 0°@2m: must collapse to 3 mm bead with bounded seed, got {got[o3] * 1000:F2}x{got[o3 + 1] * 1000:F2} mm seed {got[o3 + 3]:F2}, dot {got[o3 + 2]:F4}"));

        // At 10 m on a 1440p view (px = 8 mm), an axial drop must stay round, clear the disc-mask pixel-center floor (> 1.4 px),
        // and conserve enough shutter exposure (seed >= 0.8) so rain stays clearly visible when looking along the fall direction.
        float px10 = 10f / 1247f;
        check.Expect(MathF.Abs(got[o4] - got[o4 + 1]) < 0.0005f && got[o4] >= 1.5f * px10 && got[o4] <= 2.2f * px10
                  && got[o4 + 3] >= 0.8f && got[o4 + 3] <= 1.4f && MathF.Abs(got[o4 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"rain foreshorten 0°@10m: expected ~1.8 px round bead with seed 0.8..1.4, got {got[o4] / px10:F2}x{got[o4 + 1] / px10:F2} px seed {got[o4 + 3]:F2}, dot {got[o4 + 2]:F4}"));

        check.Expect(MathF.Abs(got[o5] - 0.05f) < 0.001f && MathF.Abs(got[o5 + 1] - 0.05f) < 0.001f
                  && MathF.Abs(got[o5 + 2] - 1f) < 1e-4f,
            FormattableString.Invariant($"snow nadir: expected 50x50 mm quad with valid basis, got {got[o5] * 1000:F1}x{got[o5 + 1] * 1000:F1} mm, dot {got[o5 + 2]:F4}"));
    }
}
