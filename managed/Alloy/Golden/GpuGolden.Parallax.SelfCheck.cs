using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The parallax golden: <c>CxDisplace</c>, the march Alloy's lit stage walks a height map with, against the stock
/// engine's own <c>inc_displacement.shd</c>. Both sides are handed the same analytic height field, so the march
/// is the only thing that can differ -- angle, distance and screen height set the step count, and the tangent
/// frame orders the march's axes.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The height field both sides evaluate, as GLSL and (in <see cref="Height"/>) as C#: a ripple
    /// steep enough that a wrong step count or a swapped axis moves the answer, and smooth everywhere.</summary>
    private const string HeightGlsl = "0.5 + 0.4 * sin(12.566371 * p.x) * cos(18.849556 * p.y)";

    private static double Height(double x, double y) => 0.5 + 0.4 * Math.Sin(12.566371 * x) * Math.Cos(18.849556 * y);

    /// <summary>One march to check: the texture coordinate, the tangent frame's three columns (T, B, N), the
    /// surface-to-eye direction, the view depth and the screen height in pixels.</summary>
    private readonly record struct DisplaceCase(float U, float V, Vector3 T, Vector3 B, Vector3 N,
                                                Vector3 Eye, float Depth, float ScreenH);

    /// <summary>Hand-written marches: head-on and grazing, two tangent frames that permute the axes (so a
    /// transpose the wrong way round shows), and near and far enough that the step count falls to one and to
    /// none. Floats of 16 per case, as <c>CX_GOLD_IN</c> says.</summary>
    private static readonly DisplaceCase[] DisplaceCases =
    [
        new(0.3f, 0.7f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0.7071068f, 0f, 0.7071068f), 3f, 1080f),
        new(0.15f, 0.4f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0f, -0.9848078f, 0.1736482f), 10f, 1080f),
        new(0.6f, 0.2f, new(0, 1, 0), new(-1, 0, 0), new(0, 0, 1), new(0.5f, 0.3f, 0.8124038f), 6f, 2160f),
        new(0.9f, 0.55f, new(1, 0, 0), new(0, 0, 1), new(0, -1, 0), new(0.3f, -0.8f, 0.5196152f), 40f, 1080f),
        new(0.42f, 0.13f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0.5f, 0f, 0.8660254f), 200f, 1080f),
        // E11, a plain regression because stock already holds here (the rest of the fade is GpuGolden.DisplacementFadeApprovedExamples):
        // Given the same floor at 20 metres
        // When it draws
        // Then its relief moves the texture exactly as stock parallax does
        new(0.15f, 0.4f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0f, -0.9848078f, 0.1736482f), 20f, 1080f),
    ];

    /// <summary>Floats in and out per case: the frame and the march's terms, then the coordinate it lands on.</summary>
    private const int DisplaceIn = 16, DisplaceOut = 2;

    /// <summary>Oracle: <see cref="StockDisplace"/>, which is <c>inc_displacement.shd</c>'s own march written out
    /// here -- a second shader, never ours. The subject is the shipped <c>CxDisplace</c> and the step count the
    /// shipped <c>CxDisplaceCap</c> gives it, both read out of the embedded GLSL.</summary>
    private static void ParallaxSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string synth = ShaderSource.Get("cx_ownlit_synth.glsl"), head = ShaderSource.Get("cx_ownlit_head.glsl");
        string march = Function(synth, "vec2 CxDisplace("), steps = Function(head, "float CxDisplaceCap(");
        check.Expect(march.Length > 0 && steps.Length > 0,
            "cx_ownlit_synth declares CxDisplace and cx_ownlit_head CxDisplaceCap");
        if (march.Length == 0 || steps.Length == 0) return;

        // the macro drops its `t`, so no height sampler reaches the compiler and both sides march one field
        string src = Version + "layout(local_size_x = 1) in;\n" + steps
                   + $"float cxH(vec2 p) {{ return {HeightGlsl}; }}\n"
                   + "#define textureGrad(t, p, a, b) vec4(cxH(p))\n" + march
                   + CaseBlocks(DisplaceIn, DisplaceOut) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         mat3 tsb = mat3(uIn[b + 2], uIn[b + 3], uIn[b + 4], uIn[b + 5], uIn[b + 6], uIn[b + 7],
                                         uIn[b + 8], uIn[b + 9], uIn[b + 10]);
                         vec2 r = CxDisplace(vec2(uIn[b], uIn[b + 1]), tsb, vec3(uIn[b + 11], uIn[b + 12], uIn[b + 13]),
                                             uIn[b + 14], uIn[b + 15], vec2(0.0), vec2(0.0), vec2(0.0), CxDisplaceCap(2));
                         uOut[o] = r.x; uOut[o + 1] = r.y;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden parallax");
        check.Expect(!pipe.IsNull, "the parallax golden's stage builds for the device");
        if (!pipe.IsNull)
        {
            int n = DisplaceCases.Length;
            var cases = new float[n * DisplaceIn];
            for (int k = 0; k < n; k++)
            {
                DisplaceCase c = DisplaceCases[k];
                int b = k * DisplaceIn;
                cases[b] = c.U;
                cases[b + 1] = c.V;
                Lanes(cases, b + 2, c.T);
                Lanes(cases, b + 5, c.B);
                Lanes(cases, b + 8, c.N);
                Lanes(cases, b + 11, c.Eye);
                cases[b + 14] = c.Depth;
                cases[b + 15] = c.ScreenH;
            }
            float[]? got = RunCases(vk, log, pipe, n, cases, n * DisplaceOut, "golden parallax");
            check.Expect(got != null, "the parallax golden dispatches and reads back");
            if (got != null)
            {
                double worst = 0;
                int moved = 0;
                for (int k = 0; k < n; k++)
                {
                    DisplaceCase c = DisplaceCases[k];
                    (double wu, double wv) = FadedStock(c);
                    double err = Math.Max(Math.Abs(got[k * DisplaceOut] - wu), Math.Abs(got[k * DisplaceOut + 1] - wv));
                    worst = Math.Max(worst, err);
                    if (wu != c.U || wv != c.V) moved++;
                    check.Expect(err <= DisplaceTol,
                        $"parallax case {k}: ({got[k * DisplaceOut]:F6}, {got[k * DisplaceOut + 1]:F6}), "
                      + $"inc_displacement.shd says ({wu:F6}, {wv:F6})");
                }
                check.Expect(moved >= n - 1, $"only {moved} of {n} parallax cases displaced at all -- the fixture stopped marching");
                log.Info($"GpuGolden: parallax, {n} cases, {moved} displaced, within {worst:E2} of inc_displacement.shd");
            }
        }
        vk.Destroy(pipe);
        ParallaxPeakSelfCheck(vk, check, log, march, steps);
    }

    /// <summary>Regression golden for <c>CxDisplace</c> on height maps that reach 1.0 next to 0.96: the march must
    /// keep <c>cur</c> within [0, 1] without dividing by zero or marching backwards above the surface.</summary>
    private static void ParallaxPeakSelfCheck(VkBackend vk, Checker check, ExtenderLog log, string march, string steps)
    {
        // Step height field: 1.0 to the left of u = 0.298 (crossed during the -dx march from u = 0.30) and 0.96 elsewhere.
        string src = Version + "layout(local_size_x = 1) in;\n" + steps
                   + "float cxH(vec2 p) { return p.x <= 0.298 ? 1.0 : 0.96; }\n"
                   + "#define textureGrad(t, p, a, b) vec4(cxH(p))\n" + march
                   + CaseBlocks(DisplaceIn, DisplaceOut) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         mat3 tsb = mat3(uIn[b + 2], uIn[b + 3], uIn[b + 4], uIn[b + 5], uIn[b + 6], uIn[b + 7],
                                         uIn[b + 8], uIn[b + 9], uIn[b + 10]);
                         vec2 r = CxDisplace(vec2(uIn[b], uIn[b + 1]), tsb, vec3(uIn[b + 11], uIn[b + 12], uIn[b + 13]),
                                             uIn[b + 14], uIn[b + 15], vec2(0.0), vec2(0.0), vec2(0.0), CxDisplaceCap(2));
                         uOut[o] = r.x; uOut[o + 1] = r.y;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden parallax peak");
        check.Expect(!pipe.IsNull, "parallax peak: stage builds");
        if (pipe.IsNull) return;
        // Grazing along +T (dx > 0, dy = 0): march moves u in [u0 - dx, u0].
        // Case 0 starts on h = 0.96 right beside h = 1.0 (old code drove cur < 0, overshooting u > u0).
        // Case 1 starts directly on h = 1.0 (cur == 0, where unguarded dd / cur divides 0 / 0).
        DisplaceCase[] peakCases =
        [
            new(0.30f, 0.5f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0.9848078f, 0f, 0.1736482f), 3f, 1080f),
            new(0.29f, 0.5f, new(1, 0, 0), new(0, 1, 0), new(0, 0, 1), new(0.9848078f, 0f, 0.1736482f), 3f, 1080f),
        ];
        var input = new float[peakCases.Length * DisplaceIn];
        for (int k = 0; k < peakCases.Length; k++)
        {
            DisplaceCase c = peakCases[k];
            int b = k * DisplaceIn;
            input[b] = c.U; input[b + 1] = c.V;
            Lanes(input, b + 2, c.T); Lanes(input, b + 5, c.B); Lanes(input, b + 8, c.N); Lanes(input, b + 11, c.Eye);
            input[b + 14] = c.Depth; input[b + 15] = c.ScreenH;
        }
        float[]? got = RunCases(vk, log, pipe, peakCases.Length, input, peakCases.Length * DisplaceOut, "golden parallax peak");
        vk.Destroy(pipe);
        check.Expect(got != null, "parallax peak: dispatches and reads back");
        if (got == null) return;
        // Max positive displacement dx for Eye = (0.9848078, 0, 0.1736482): zh = 0.5868241, dx = 0.9848078 * 0.05 * (0.8263518 / zh^2 + 1) ~ 0.1674.
        const float maxDx = 0.17f;
        for (int k = 0; k < peakCases.Length; k++)
        {
            ReadOnlySpan<float> r = got.AsSpan(k * DisplaceOut, DisplaceOut);
            float u = r[0], v = r[1];
            DisplaceCase c = peakCases[k];
            check.Expect(float.IsFinite(u) && float.IsFinite(v),
                         FormattableString.Invariant($"parallax peak case {k}: finite UV ({u:G6}, {v:G6})"));
            check.Expect(u <= c.U + 1e-6f && u >= c.U - maxDx,
                         FormattableString.Invariant($"parallax peak case {k}: u={u:F6} stays within [{c.U - maxDx:F4}, {c.U:F4}] (no backward cur < 0 overshoot)"));
            check.Expect(MathF.Abs(v - c.V) <= 1e-6f,
                         FormattableString.Invariant($"parallax peak case {k}: v={v:F6} unchanged ({c.V:F4})"));
        }
    }

    /// <summary>A direction's three components into the case row at <paramref name="at"/>.</summary>
    private static void Lanes(float[] row, int at, Vector3 v)
    {
        row[at] = v.X;
        row[at + 1] = v.Y;
        row[at + 2] = v.Z;
    }

    /// <summary>What a march may differ by and still be the same march: the GPU runs it in single precision over
    /// up to 32 dependent steps, where the oracle runs in double.</summary>
    private const double DisplaceTol = 1e-4;

    /// <summary>The stock march's landing with Alloy's one departure written out by hand: the shift is whole from 4
    /// steps up and reaches nothing at the half step where stock stops marching.</summary>
    private static (double U, double V) FadedStock(in DisplaceCase c)
    {
        double m = 1.0 - 0.5 * Dot(c.Eye, c.N);
        m *= m / (c.Depth * 0.125);
        double t = Math.Clamp((32.0 * Math.Clamp(m * c.ScreenH / 1080.0, 0.0, 1.0) - 0.5) / 3.5, 0.0, 1.0);
        double fade = t * t * (3.0 - 2.0 * t);
        (double u, double v) = StockDisplace(c);
        return (c.U + (u - c.U) * fade, c.V + (v - c.V) * fade);
    }

    /// <summary><c>inc_displacement.shd</c>'s <c>DisplaceTextureCoords</c> at SHADER_QUALITY_MODE 2 with the identity
    /// texture matrix -- the oracle, written from the stock shader: <paramref name="offset"/> and <paramref name="mult"/> are
    /// the material's <c>DisplacementOffset</c> and <c>DisplacementMultiplier</c>, a multiplier of 0 the 1.0 default.
    /// Returns the case's own coordinate where the stock march takes no step.</summary>
    private static (double U, double V) StockDisplace(in DisplaceCase c, double offset = 0.0, double mult = 0.0, double maxSteps = 32.0)
    {
        double dm = mult != 0.0 ? mult : 1.0;
        double m = 1.0 - 0.5 * Dot(c.Eye, c.N);   // 1 + 0.5 * dot(vViewToSurface_n, ng)
        m *= m / (c.Depth * 0.125);               // -vPosView.z
        double it = maxSteps * dm * Math.Clamp(m * c.ScreenH / 1080.0, 0.0, 1.0);
        if (!(it > 0.5)) return (c.U, c.V);
        // transpose(mTSB) * -vViewToSurface_n: the frame's columns against the eye direction
        double vdT = Dot(c.T, c.Eye), vdB = Dot(c.B, c.Eye), vdN = Dot(c.N, c.Eye);
        it = Math.Floor(it + 0.5);
        double seg = 1.0 / it;
        double zh = 0.5 * vdN + 0.5;
        double k = 0.05 * ((1.0 - vdN) / (zh * zh) + 1.0);
        double dx = vdT * k, dy = vdB * k;
        double u0 = c.U + offset * dx, v0 = c.V + offset * dy;
        dx *= dm; dy *= dm;
        double cur = (1.0 - Height(u0, v0)) * seg;
        for (int i = (int)it; i > 1; i--)
        {
            double delta = 1.0 - Height(u0 - dx * cur, v0 - dy * cur) - cur;
            if (delta < 0.0) { delta /= cur; seg *= 0.5; }
            else delta /= 1.0 - cur;
            cur += delta * seg;
        }
        return (u0 - dx * cur, v0 - dy * cur);
    }

    /// <summary>A dot product in double, so the oracle's precision is the oracle's and not the march's.</summary>
    private static double Dot(Vector3 a, Vector3 b) => (double)a.X * b.X + (double)a.Y * b.Y + (double)a.Z * b.Z;
}
