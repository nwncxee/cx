using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The shading-parity examples that held before the change (so they carry no approved-spec mark): a placed light
/// keeps the diffuse weight, an opaque part lets no light through, a raised Diffuse wrap widens the band without
/// moving the peak, and a wall with no displacement terms keeps its relief. Oracles: the hand-written weights and
/// literals below, and <see cref="StockDisplace"/>.
/// </summary>
internal static partial class GpuGolden
{
    private static void ShadingParitySelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given the same red-ambient, blue-diffuse material, lit only by a white placed light facing it
        // When it draws, with Deferred point lights on and with it off
        // Then it shades blue, as before
        DeferredRigScene placed = ParityScene(Vector3.UnitZ, -1f, 1f,
                                              p => p with { DiffT = new Vector3(0f, 0f, 1f), AmbT = new Vector3(1f, 0f, 0f) });
        if (ParityCentre(vk, check, log, placed, "CX-447 E2 a placed light on red ambient, blue diffuse") is { } c)
            check.Expect(c.Z > 1e-3f && c.X < 1e-5f,
                         FormattableString.Invariant($"CX-447 E2: a placed light shades the wall blue, not red ({c.X:F4}, {c.Y:F4}, {c.Z:F4})"));

        // Given a fully opaque part, with one placed light straight behind it
        // When it draws
        // Then its near face receives nothing from that light, as before
        if (ParityCentre(vk, check, log, ParityScene(-Vector3.UnitZ, -1f, 1f, p => p with { DiffT = Vector3.One }),
                         "CX-449 E12 an opaque wall, the lamp behind") is { } opaque)
            check.Expect(opaque.Y < 1e-5f, FormattableString.Invariant($"CX-449 E12: the lamp behind an opaque wall gives {opaque.Y:F5}, not 0"));

        // Given a smooth surface lit by one distant placed light, with Diffuse wrap at 1
        // When the surface faces 90 degrees off the light
        // Then it receives more than the 0.056 it gets with Diffuse wrap at 0, and head-on it still receives exactly the head-on brightness
        if (WrapCases(vk, check, log, [0f, 1f, 0f, 1f, 1f, 0f]) is { } band)
            check.Expect(band[0] > 0.056f && band[1] == 1f,
                         FormattableString.Invariant($"CX-448 E10: wrap 1 gives {band[0]:F4} at 90 degrees (over 0.056) and {band[1]:F4} head-on (exactly 1)"));

        // Given a height-mapped wall whose .mtr sets neither parameter
        // When it draws
        // Then its relief is the same as before this change
        if (DisplaceRuns(vk, check, log, [0f, 0f, 0.5f, 2f]) is not { } got) return;
        (double U, double V) plain = StockDisplace(DisplaceWall), both = StockDisplace(DisplaceWall, 0.5, 2.0);
        check.Expect(DisplacedTo(got, 0, plain),
                     FormattableString.Invariant($"CX-450 E19: no terms land on ({got[0]:F5}, {got[1]:F5}), stock ({plain.U:F5}, {plain.V:F5})"));
        // stock shifts the start by the unscaled reach, then scales the march
        check.Expect(DisplacedTo(got, 1, both),
                     FormattableString.Invariant($"CX-450: offset 0.5 with multiplier 2 lands on ({got[2]:F5}, {got[3]:F5}), stock ({both.U:F5}, {both.V:F5})"));

        SunShadowGateSelfCheck(vk, check, log);
    }

    /// <summary>Regression golden for the normal-mapped terminator sun-shadow leak: <c>CxWrap</c> cuts at 0 on a
    /// normal-mapped surface while <c>sunSss</c> still reaches <c>-uSss.x</c> (and snow scatter <c>-uSnowLight.x</c>).
    /// <c>CxSunShadowGate</c> must keep the cascade test active across the union of those bands and drop to 0 past it.</summary>
    private static void SunShadowGateSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string lf = ShaderSource.Get("cx_lightfrag.glsl");
        string ss = ShaderSource.Get("cx_sunshadow.glsl");
        string wrap = Function(lf, "float CxWrap(");
        string gate = Function(ss, "float CxSunShadowGate(");
        check.Expect(wrap.Length > 0 && gate.Length > 0, "cx_lightfrag declares CxWrap and cx_sunshadow declares CxSunShadowGate");
        if (wrap.Length == 0 || gate.Length == 0) return;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(6, 2) + Declaration(lf, "CX_SOFTEN")
            + "bool cxFragNormal = false;\n" + wrap + gate + """
            void main()
            {
                uint i = gl_WorkGroupID.x;
                uint b = i * uint(CX_GOLD_IN);
                float sunDot = uIn[b];
                float wrapN = uIn[b + 1u];
                cxFragNormal = uIn[b + 2u] > 0.5;
                vec2 sss = vec2(uIn[b + 3u], uIn[b + 4u]);
                float snowWrap = uIn[b + 5u];
                float sunNdl = CxWrap(sunDot, wrapN);
                uOut[i * uint(CX_GOLD_OUT)] = sunNdl;
                uOut[i * uint(CX_GOLD_OUT) + 1u] = CxSunShadowGate(sunNdl, sunDot, sss, snowWrap);
            }
            """, "golden sun shadow gate");
        float sssK = AlloyLights.SssK(0.25f);
        float sssKWide = AlloyLights.SssK(0.5f);
        // (sunDot, wrapN, normalMapped, sssWrap, sssEnergy, snowWrap):
        // 0: normal-mapped at -0.10 with default sss 0.25 -> CxWrap=0, gate=0.15 > 0 (must sample shadow)
        // 1: normal-mapped at -0.10 with sss off & snow off -> CxWrap=0, gate=0 (skip shadow)
        // 2: normal-mapped at -0.30 past sss 0.25 & snow off -> CxWrap=0, gate=0 (skip shadow)
        // 3: non-normal-mapped at -0.35 with raised sss 0.5 -> CxWrap=0, gate=0.15 > 0 (must sample shadow)
        // 4: normal-mapped at -0.30 with sss off & snow scatter 0.4 -> CxWrap=0, gate=0.10 > 0 (must sample shadow)
        // 5: normal-mapped with NaN dot -> CxWrap=0 (never 1 via min(NaN, 1)), gate=0
        // 6: non-normal-mapped with NaN dot & wrap 0.5 -> CxWrap=0, gate=0
        float[] cases =
        [
            -0.10f, 0f,    1f, 0.25f, sssK,     0f,
            -0.10f, 0f,    1f, 0.25f, 0f,       0f,
            -0.30f, 0f,    1f, 0.25f, sssK,     0f,
            -0.35f, 0f,    0f, 0.50f, sssKWide, 0f,
            -0.30f, 0f,    1f, 0.25f, 0f,       0.40f,
            float.NaN, 0f, 1f, 0.25f, sssK,     0.40f,
            float.NaN, 0.5f, 0f, 0.25f, sssK,   0f,
        ];
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 7, cases, 14, "golden sun shadow gate");
        vk.Destroy(pipe);
        check.Expect(got != null, "the CxSunShadowGate stage was refused (logged above)");
        if (got == null) return;
        check.Expect(got[0] == 0f && MathF.Abs(got[1] - 0.15f) < 1e-4f,
                     FormattableString.Invariant($"sun shadow gate normal-mapped SSS band: wrap={got[0]:F4} gate={got[1]:F4} (expected 0 / 0.15)"));
        check.Expect(got[2] == 0f && got[3] == 0f,
                     FormattableString.Invariant($"sun shadow gate with SSS off: wrap={got[2]:F4} gate={got[3]:F4} (expected 0 / 0)"));
        check.Expect(got[4] == 0f && got[5] == 0f,
                     FormattableString.Invariant($"sun shadow gate past SSS band: wrap={got[4]:F4} gate={got[5]:F4} (expected 0 / 0)"));
        check.Expect(got[6] == 0f && MathF.Abs(got[7] - 0.15f) < 1e-4f,
                     FormattableString.Invariant($"sun shadow gate non-NM wide SSS: wrap={got[6]:F4} gate={got[7]:F4} (expected 0 / 0.15)"));
        check.Expect(got[8] == 0f && MathF.Abs(got[9] - 0.10f) < 1e-4f,
                     FormattableString.Invariant($"sun shadow gate snow scatter band: wrap={got[8]:F4} gate={got[9]:F4} (expected 0 / 0.10)"));
        check.Expect(got[10] == 0f && got[11] == 0f,
                     FormattableString.Invariant($"sun shadow gate normal-mapped NaN dot: wrap={got[10]:F4} gate={got[11]:F4} (expected 0 / 0)"));
        check.Expect(got[12] == 0f && got[13] == 0f,
                     FormattableString.Invariant($"sun shadow gate wrapped NaN dot: wrap={got[12]:F4} gate={got[13]:F4} (expected 0 / 0)"));
    }
}
