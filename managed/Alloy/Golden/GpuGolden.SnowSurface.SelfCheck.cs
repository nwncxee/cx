using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Snow ground-cover arithmetic on the GPU: the shipped functions in <c>cx_wx_snow.glsl</c> over hand-written cases.
/// Oracles: vertical doorway planes carrying upward vertex normals at both 55° and 85° slope limits, ceilings,
/// curved hills, crevice-before-crest edge masking, trough/crest tinting, and distance-filtered sparkle.
/// </summary>
internal static partial class GpuGolden
{
    private const int SnowSurfIn = 12, SnowSurfOut = 15;

    private static void SnowSurfaceSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string snow = ShaderSource.Get("cx_wx_snow.glsl");
        string edge = ShaderSource.Get("cx_wx_edge.glsl");
        string hash = Function(ShaderSource.Get("cx_wx_ring.glsl"), "float CxWeatherHash(");
        string fieldEval = Function(edge, "float CxSnowFieldEval(");
        bool have = hash.Length > 0 && fieldEval.Length > 0
                 && Function(snow, "bool CxSnowSlopeZero(").Length > 0
                 && Function(snow, "float CxSnowSlope(").Length > 0
                 && Function(snow, "float CxSnowBudget(").Length > 0
                 && Function(snow, "vec2 CxSnowMask(").Length > 0
                 && Function(snow, "vec3 CxSnowTint(").Length > 0
                 && Function(snow, "float CxSnowSparkle(").Length > 0;
        check.Expect(have, "snow surface: cx_wx_snow declares all snow surface functions, cx_wx_edge declares CxSnowFieldEval, and cx_wx_ring declares CxWeatherHash");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(SnowSurfIn, SnowSurfOut) + hash + fieldEval + snow + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                float up = uIn[i], geoUp = uIn[i + 1u], cosSlope = uIn[i + 2u];
                float amount = uIn[i + 3u], open = uIn[i + 4u], pile = uIn[i + 5u], vary = uIn[i + 6u];
                float surfH = uIn[i + 7u], nMed = uIn[i + 8u], nFine = uIn[i + 9u], px = uIn[i + 10u];
                bool anti = uIn[i + 11u] > 0.5;
                float slope = CxSnowSlope(up, geoUp, cosSlope, nMed);
                float budget = CxSnowBudget(amount, open, slope, pile, vary, nMed);
                vec2 mask = CxSnowMask(budget, surfH, nMed, nFine);
                vec3 tint = CxSnowTint(0.9, surfH, pile);
                float glMax = 0.0;
                vec3 N = vec3(0.0, 0.0, 1.0);
                vec3 V = normalize(vec3(0.4, 0.3, 0.85));
                vec3 L = normalize(vec3(-0.4, -0.3, 0.85));
                for (int y = 0; y < 24; y++)
                    for (int x = 0; x < 24; x++)
                        glMax = max(glMax, CxSnowSparkle(vec3(float(x) * 0.003, float(y) * 0.003, 0.0), N, V, L, px));
                float antiGl = anti ? CxSnowSparkle(vec3(0.1, 0.2, 0.0), N, vec3(0.0, 0.0, -1.0), N, px) : 0.0;
                uOut[o] = CxSnowSlopeZero(up, geoUp, cosSlope) ? 1.0 : 0.0;
                uOut[o + 1u] = slope;
                uOut[o + 2u] = budget;
                uOut[o + 3u] = mask.x;
                uOut[o + 4u] = mask.y;
                uOut[o + 5u] = tint.r;
                uOut[o + 6u] = tint.g;
                uOut[o + 7u] = tint.b;
                uOut[o + 8u] = glMax;
                uOut[o + 9u] = antiGl;
                uOut[o + 10u] = CxSnowFieldEval(vec4(0.40, 0.70, 0.35, 0.0), 0.38, 0.01);
                uOut[o + 11u] = CxSnowFieldEval(vec4(0.40, 0.70, 0.35, 0.0), 0.55, 0.01);
                uOut[o + 12u] = CxSnowFieldEval(vec4(0.40, 0.70, 0.35, 0.0), 0.75, 0.01);
                uOut[o + 13u] = CxSnowFieldEval(vec4(0.55, 0.55, 1.00, 0.0), 0.53, 0.01);
                uOut[o + 14u] = CxSnowFieldEval(vec4(0.55, 0.55, 1.00, 0.0), 0.57, 0.01);
            }
            """, "golden snow surface");

        float cos55 = MathF.Cos(55f * MathF.PI / 180f);
        float cos85 = MathF.Cos(85f * MathF.PI / 180f);
        float[] cases =
        [
            // 0: vertical doorway plane with authored (0,0,1) normal at default 55°, far sparkle footprint
            1.0f, 0.0f, cos55, 1.0f, 1.0f, 1.0f, 0.5f, 0.1f, 0.5f, 0.5f, 0.040f, 0f,
            // 1: vertical doorway plane with authored (0,0,1) normal at max 85°, near sparkle footprint
            1.0f, 0.0f, cos85, 1.0f, 1.0f, 1.0f, 0.5f, 0.1f, 0.5f, 0.5f, 0.004f, 0f,
            // 2: vertical wall with smoothed normal
            0.75f, 0.0f, cos55, 1.0f, 1.0f, 1.0f, 0.5f, 0.1f, 0.5f, 0.5f, 0.040f, 0f,
            // 3: downward-facing ceiling / overhang
            0.0f, 1.0f, cos55, 1.0f, 1.0f, 1.0f, 0.5f, 0.1f, 0.5f, 0.5f, 0.040f, 0f,
            // 4: curved low-poly slope (up 0.60, geoUp 0.45), antiparallel V = -L safety check
            0.60f, 0.45f, cos55, 1.0f, 1.0f, 0.0f, 0.0f, 0.5f, 0.5f, 0.5f, 0.004f, 1f,
            // 5: full open flat ground over raised stone relief (coverage must reach 1), crest tint
            1.0f, 1.0f, cos55, 1.0f, 1.0f, 0.0f, 0.0f, 0.95f, 1.0f, 1.0f, 0.004f, 0f,
            // 6: transition edge over a crevice (surfH 0.1), trough tint
            1.0f, 1.0f, cos55, 0.35f, 1.0f, 0.0f, 0.0f, 0.10f, 0.5f, 0.5f, 0.004f, 0f,
            // 7: transition edge at same budget over raised stone (surfH 0.85)
            1.0f, 1.0f, cos55, 0.35f, 1.0f, 0.0f, 0.0f, 0.85f, 0.5f, 0.5f, 0.004f, 0f,
            // 8: outer feathered canopy edge (open 0.18, neutral relief 0.5)
            1.0f, 1.0f, cos55, 1.0f, 0.18f, 0.0f, 0.0f, 0.5f, 0.5f, 0.5f, 0.004f, 0f,
            // 9: mid feathered canopy edge (open 0.44, neutral relief 0.5)
            1.0f, 1.0f, cos55, 1.0f, 0.44f, 0.0f, 0.0f, 0.5f, 0.5f, 0.5f, 0.004f, 0f,
        ];
        const int nCases = 10;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * SnowSurfOut, "golden snow surface");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow surface: the stage was refused (logged above)");
        if (got == null) return;

        int o0 = 0 * SnowSurfOut, o1 = 1 * SnowSurfOut, o2 = 2 * SnowSurfOut, o3 = 3 * SnowSurfOut;
        int o4 = 4 * SnowSurfOut, o5 = 5 * SnowSurfOut, o6 = 6 * SnowSurfOut, o7 = 7 * SnowSurfOut;

        // Vertical planes with upward vertex normals & ceilings take strictly zero snow
        check.Expect(got[o0] == 1f && got[o0 + 1] == 0f && got[o0 + 3] == 0f,
            FormattableString.Invariant($"snow surface: vertical doorway with (0,0,1) normal at 55° took slopeZero={got[o0]}, slope={got[o0 + 1]}, cov={got[o0 + 3]} (want 1, 0, 0)"));
        check.Expect(got[o1] == 1f && got[o1 + 1] == 0f && got[o1 + 3] == 0f,
            FormattableString.Invariant($"snow surface: vertical doorway with (0,0,1) normal at 85° took slopeZero={got[o1]}, slope={got[o1 + 1]}, cov={got[o1 + 3]} (want 1, 0, 0)"));
        check.Expect(got[o2] == 1f && got[o2 + 1] == 0f && got[o2 + 3] == 0f,
            FormattableString.Invariant($"snow surface: smoothed vertical wall took slope={got[o2 + 1]}, cov={got[o2 + 3]} (want 0)"));
        check.Expect(got[o3] == 1f && got[o3 + 1] == 0f && got[o3 + 3] == 0f,
            FormattableString.Invariant($"snow surface: ceiling took slope={got[o3 + 1]}, cov={got[o3 + 3]} (want 0)"));

        // Curved low-poly hill smoothly follows vertex normal: smoothstep((0.60 - 0.433576) / 0.28) ~= 0.640
        float wantCurve = 0.59437f * 0.59437f * (3f - 2f * 0.59437f);
        check.Expect(got[o4] == 0f && MathF.Abs(got[o4 + 1] - wantCurve) < 0.01f,
            FormattableString.Invariant($"snow surface: curved hill slope {got[o4 + 1]:F4}, want {wantCurve:F4} with slopeZero={got[o4]}"));

        // Full open cover stays solid even on high stone relief
        check.Expect(got[o5 + 3] == 1f && got[o5 + 4] == 1f,
            FormattableString.Invariant($"snow surface: full open ground cov={got[o5 + 3]:F3} thick={got[o5 + 4]:F3} (want 1, 1)"));

        // Edge breaks by surface relief while feathering gently: crevices fill much faster than raised stones
        check.Expect(got[o6 + 3] > 0.45f && got[o7 + 3] < 0.35f && got[o6 + 3] - got[o7 + 3] > 0.15f,
            FormattableString.Invariant($"snow surface: edge at 0.35 budget fills crevice cov={got[o6 + 3]:F3} (>0.45) more than raised stone cov={got[o7 + 3]:F3} (<0.35)"));

        // Shelter edge feathers smoothly through partial openness without binary cutout collapse
        int o8 = 8 * SnowSurfOut, o9 = 9 * SnowSurfOut;
        check.Expect(got[o8 + 3] > 0.15f && got[o8 + 3] < 0.28f && got[o9 + 3] > 0.44f && got[o9 + 3] < 0.58f,
            FormattableString.Invariant($"snow surface: shelter edge feathers smoothly cov(0.18)={got[o8 + 3]:F3}, cov(0.44)={got[o9 + 3]:F3}"));

        // Trough tint is cooler and dimmer than crest tint
        check.Expect(got[o6 + 7] > got[o6 + 5] && got[o5 + 5] > got[o6 + 5],
            FormattableString.Invariant($"snow surface: trough ({got[o6 + 5]:F3},{got[o6 + 6]:F3},{got[o6 + 7]:F3}) vs crest ({got[o5 + 5]:F3},{got[o5 + 6]:F3},{got[o5 + 7]:F3})"));

        // Sparkle fades strictly to zero past far footprint, glints near, and never NaNs on V == -L
        check.Expect(got[o0 + 8] == 0f && got[o1 + 8] > 0f && float.IsFinite(got[o4 + 9]),
            FormattableString.Invariant($"snow surface: far sparkle={got[o0 + 8]:F4} (want 0), near={got[o1 + 8]:F4} (>0), antiParallel={got[o4 + 9]:F4}"));

        // Bimodal snow field evaluation: roof top = 1, canopy gap = f_open, under roof = 0, single-mode above/below = 1/0
        check.Expect(got[o0 + 10] == 1f
                  && MathF.Abs(got[o0 + 11] - 0.35f) < 1e-4f
                  && got[o0 + 12] == 0f
                  && got[o0 + 13] == 1f
                  && got[o0 + 14] == 0f,
            FormattableString.Invariant($"snow surface: bimodal field roofTop={got[o0 + 10]:F2}, canopy={got[o0 + 11]:F3}, buried={got[o0 + 12]:F2}, open={got[o0 + 13]:F2}, under={got[o0 + 14]:F2}"));

        log.Info(FormattableString.Invariant(
            $"GpuGolden: snow surface: vertical cov={got[o0 + 3]:F2}, curved={got[o4 + 1]:F3}, crevice/stone cov={got[o6 + 3]:F2}/{got[o7 + 3]:F2}, sparkle far/near={got[o0 + 8]:F3}/{got[o1 + 8]:F3}"));

        SnowSlotGateSelfCheck(vk, check, log);
    }

    /// <summary>Shipped <c>cx_wx_litsplice</c> snow and rain-wetness gates and <c>CxSilhouetteAmount</c> on packed float32
    /// <c>slots</c> values: bit 21 (<c>CX_SLOT_NOSNOW</c>) and bit 8 (<c>CX_SLOT_NOSHADOW</c>) suppress snow while bit 22
    /// (<c>CX_SLOT_NOWET</c>) independently suppresses rain wetness even with every unrelated bit (including 8-bit silhouette amount)
    /// set, without perturbing silhouette.</summary>
    private static void SnowSlotGateSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int SnowGateIn = 1, SnowGateOut = 3;
        string slotBits = ShaderSource.Get("cx_slotbits.glsl");
        string silIn = ShaderSource.Get("cx_silhouettein.glsl");
        string splice = ShaderSource.Get("cx_wx_litsplice.glsl");
        string snow = ShaderSource.Get("cx_wx_snow.glsl");

        string noShadowDecl = Declaration(slotBits, "CX_SLOT_NOSHADOW");
        string noSnowDecl = Declaration(slotBits, "CX_SLOT_NOSNOW");
        string noWetDecl = Declaration(slotBits, "CX_SLOT_NOWET");
        string silConst = Declaration(silIn, "CX_SLOT_SILHOUETTE");
        string silFn = Function(silIn, "float CxSilhouetteAmount(");
        string geoMinDecl = Declaration(snow, "CX_SNOW_GEO_MIN");
        string geoSlackDecl = Declaration(snow, "CX_SNOW_GEO_SLACK");
        string slopeZeroFn = Function(snow, "bool CxSnowSlopeZero(");
        string wantWetStmt = Declaration(splice, "bool wxWantWet =");
        string wantSnowStmt = Declaration(splice, "bool wxWantSnow =");

        bool have = noShadowDecl.Length > 0 && noSnowDecl.Length > 0 && noWetDecl.Length > 0
                 && silConst.Length > 0 && silFn.Length > 0
                 && geoMinDecl.Length > 0 && geoSlackDecl.Length > 0
                 && slopeZeroFn.Length > 0 && wantWetStmt.Length > 0 && wantSnowStmt.Length > 0;
        check.Expect(have, "snow slot gate: shipped shaders declare CX_SLOT_NOSHADOW, CX_SLOT_NOSNOW, CX_SLOT_NOWET, CX_SLOT_SILHOUETTE, CxSilhouetteAmount, CxSnowSlopeZero, wxWantWet, and wxWantSnow");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(SnowGateIn, SnowGateOut)
            + noShadowDecl + noSnowDecl + noWetDecl + silConst + silFn
            + geoMinDecl + geoSlackDecl + slopeZeroFn
            + "struct DrawStub { vec4 emi; };\n"
            + "void main()\n{\n"
            + "    uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);\n"
            + "    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);\n"
            + "    int slots = int(uIn[i]);\n"
            + "    vec4 uWeather = vec4(1.0, 1.0, 0.0, 0.0);\n"
            + "    vec4 uSnowPom = vec4(0.0);\n"
            + "    vec4 uSnowLook = vec4(0.0, 0.0, 0.0, 0.5);\n"
            + "    DrawStub d;\n"
            + "    d.emi = vec4(0.0);\n"
            + "    float up = 1.0, wxGeoUp = 1.0;\n"
            + wantWetStmt
            + wantSnowStmt
            + "    uOut[o] = wxWantSnow ? 1.0 : 0.0;\n"
            + "    uOut[o + 1u] = wxWantWet ? 1.0 : 0.0;\n"
            + "    uOut[o + 2u] = CxSilhouetteAmount(slots);\n"
            + "}\n", "golden snow slot gate");

        const int allOther = 255 | (15 << 9) | (255 << 13);
        const int noSnow = 1 << 21;
        const int noWet = 1 << 22;
        const int noShadow = 1 << 8;
        float[] cases =
        [
            0f,
            (float)allOther,
            (float)noSnow,
            (float)noWet,
            (float)(allOther | noSnow | noWet),
            (float)(allOther | noWet),
            (float)noShadow,
        ];
        const int nCases = 7;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * SnowGateOut, "golden snow slot gate");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow slot gate: the stage was refused (logged above)");
        if (got == null) return;

        void AssertCase(int idx, string name, float wantSnow, float wantWet, float wantSil)
        {
            int b = idx * SnowGateOut;
            check.Expect(got[b] == wantSnow && got[b + 1] == wantWet && MathF.Abs(got[b + 2] - wantSil) < 1e-4f,
                FormattableString.Invariant($"snow slot gate: {name} gave snow={got[b]}, wet={got[b + 1]}, sil={got[b + 2]:F4} (want {wantSnow}, {wantWet}, {wantSil:F0})"));
        }

        AssertCase(0, "slots=0", 1f, 1f, 0f);
        AssertCase(1, $"allOther={allOther}", 1f, 1f, 1f);
        AssertCase(2, $"noSnow={noSnow}", 0f, 1f, 0f);
        AssertCase(3, $"noWet={noWet}", 1f, 0f, 0f);
        AssertCase(4, $"allOther|noSnow|noWet={allOther | noSnow | noWet}", 0f, 0f, 1f);
        AssertCase(5, $"allOther|noWet={allOther | noWet}", 1f, 0f, 1f);
        AssertCase(6, $"noShadow={noShadow}", 0f, 1f, 0f);

        log.Info(FormattableString.Invariant(
            $"GpuGolden: snow slot gate: snow/wet 0=({got[0]:F0}/{got[1]:F0}), noSnow=({got[6]:F0}/{got[7]:F0}), noWet=({got[9]:F0}/{got[10]:F0}), both=({got[12]:F0}/{got[13]:F0}), sil={got[5]:F2}/{got[14]:F2}/{got[17]:F2}"));
    }
}
