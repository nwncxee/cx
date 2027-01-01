using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Snow ground-cover arithmetic on the GPU: the shipped functions in <c>cx_wx_snow.glsl</c> over hand-written cases.
/// Oracles: vertical doorway planes carrying upward vertex normals at both 55° and 85° slope limits, ceilings,
/// curved hills, crevice-before-crest edges, how much of the ground each depth of cover leaves bare, roads, lumps,
/// trough/crest tinting, and distance-filtered sparkle.
/// </summary>
internal static partial class GpuGolden
{
    private const int SnowSurfIn = 12, SnowSurfOut = 15;

    private static void SnowSurfaceSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string snow = ShaderSource.Get("cx_wx_snow.glsl");
        string shape = ShaderSource.Get("cx_wx_shape.glsl");
        string hash = Function(ShaderSource.Get("cx_wx_ring.glsl"), "float CxWeatherHash(");
        string fieldEval = Function(shape, "float CxSnowFieldEval(");
        bool have = hash.Length > 0 && fieldEval.Length > 0
                 && Function(snow, "bool CxSnowSlopeZero(").Length > 0
                 && Function(snow, "float CxSnowSlope(").Length > 0
                 && Function(snow, "float CxSnowMargin(").Length > 0
                 && Function(snow, "float CxSnowCover(").Length > 0
                 && Function(snow, "vec3 CxSnowTint(").Length > 0
                 && Function(snow, "float CxSnowSparkle(").Length > 0;
        check.Expect(have, "snow surface: cx_wx_snow declares all snow surface functions, cx_wx_shape declares CxSnowFieldEval, and cx_wx_ring declares CxWeatherHash");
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
                float lie = CxSnowLie(0.5, 0.5, nMed, vary);
                float margin = CxSnowMargin(CxSnowSupply(amount * open * slope, 1.0, 0.0), lie + pile * 0.35, CxSnowRough(surfH, nFine));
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
                uOut[o + 2u] = margin;
                uOut[o + 3u] = CxSnowCover(margin, 0.5, 0.0);
                uOut[o + 4u] = CxSnowBroken(margin, 0.0);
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
            // 9: mid feathered canopy edge (open 0.39, neutral relief 0.5)
            1.0f, 1.0f, cos55, 1.0f, 0.39f, 0.0f, 0.0f, 0.5f, 0.5f, 0.5f, 0.004f, 0f,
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

        // Full open cover stays solid, and whole, even on high stone relief
        check.Expect(got[o5 + 3] == 1f && got[o5 + 4] == 0f,
            FormattableString.Invariant($"snow surface: full open ground cov={got[o5 + 3]:F3} broken={got[o5 + 4]:F3} (want 1, 0)"));

        // Edge breaks by surface relief: crevices fill well before raised stones go under
        check.Expect(got[o6 + 3] > 0.45f && got[o7 + 3] < 0.35f && got[o6 + 3] - got[o7 + 3] > 0.15f,
            FormattableString.Invariant($"snow surface: a cover of 0.35 fills crevice cov={got[o6 + 3]:F3} (>0.45) more than raised stone cov={got[o7 + 3]:F3} (<0.35)"));

        // Snow thins out towards a shelter: none well under it, and part of a cover on the way there
        int o8 = 8 * SnowSurfOut, o9 = 9 * SnowSurfOut;
        check.Expect(got[o8 + 3] == 0f && got[o9 + 3] > 0.2f && got[o9 + 3] < 0.9f,
            FormattableString.Invariant($"snow surface: shelter edge cov(0.18)={got[o8 + 3]:F3} (want 0), cov(0.39)={got[o9 + 3]:F3} (want part)"));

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

        SnowOpenCeilingSelfCheck(vk, check, log);
        SnowSlotGateSelfCheck(vk, check, log);
        SnowNoiseTileSelfCheck(vk, check, log);
        SnowLieSelfCheck(vk, check, log);
        SnowLumpTileSelfCheck(vk, check, log);
        SnowMaterialUnifySelfCheck(vk, check, log);
        SurfaceTrackSelfCheck(vk, check, log);
    }

    /// <summary>Shipped <c>cx_wx_snowblur_c</c> <c>CxSnowOpenCeiling</c> paired with <c>cx_wx_shape</c>
    /// <c>CxSnowFieldEval</c>: verifies on GPU that the conservative 2x2 <c>.w</c> open-ceiling fast path triggers
    /// only when all four bilinear taps evaluate to open snow (&gt;= 0.99), never falsely across canopy or roof edges.</summary>
    private static void SnowOpenCeilingSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int CeilIn = 14, CeilOut = 3;
        string blur = ShaderSource.Get("cx_wx_snowblur_c.glsl");
        string shape = ShaderSource.Get("cx_wx_shape.glsl");
        string skyCut = Declaration(blur, "const float CX_SNOW_SKY_CUT");
        string ceilFn = Function(blur, "float CxSnowOpenCeiling(");
        string evalFn = Function(shape, "float CxSnowFieldEval(");
        bool have = skyCut.Length > 0 && ceilFn.Length > 0 && evalFn.Length > 0;
        check.Expect(have, "snow open ceiling: cx_wx_snowblur_c declares CX_SNOW_SKY_CUT and CxSnowOpenCeiling, cx_wx_shape declares CxSnowFieldEval");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(CeilIn, CeilOut)
            + skyCut + ceilFn + evalFn
            + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                vec3 q00 = vec3(uIn[i + 0u], uIn[i + 1u], uIn[i + 2u]);
                vec3 q10 = vec3(uIn[i + 3u], uIn[i + 4u], uIn[i + 5u]);
                vec3 q01 = vec3(uIn[i + 6u], uIn[i + 7u], uIn[i + 8u]);
                vec3 q11 = vec3(uIn[i + 9u], uIn[i + 10u], uIn[i + 11u]);
                float ref = uIn[i + 12u], softZ = uIn[i + 13u];
                float wMin = min(min(CxSnowOpenCeiling(q00), CxSnowOpenCeiling(q10)),
                                 min(CxSnowOpenCeiling(q01), CxSnowOpenCeiling(q11)));
                float fast = ref <= wMin - softZ ? 1.0 : 0.0;
                float o00 = CxSnowFieldEval(vec4(q00, 0.0), ref, softZ);
                float o10 = CxSnowFieldEval(vec4(q10, 0.0), ref, softZ);
                float o01 = CxSnowFieldEval(vec4(q01, 0.0), ref, softZ);
                float o11 = CxSnowFieldEval(vec4(q11, 0.0), ref, softZ);
                float raw = 0.25 * (o00 + o10 + o01 + o11);
                uOut[o + 0u] = wMin;
                uOut[o + 1u] = fast;
                uOut[o + 2u] = raw;
            }
            """, "golden snow open ceiling");

        // 0: unimodal open ground, sample above ground (fast=1, raw=1)
        // 1: unimodal open ground, sample buried below ground (fast=0, raw=0)
        // 2: bimodal canopy quad, sample above canopy top (fast=1, raw=1)
        // 3: bimodal canopy quad, sample on ground under canopy (fast=0, raw=0.35)
        // 4: roof edge overhanging sky, sample below roof (fast=0, raw=0.30)
        // 5: mixed 2x2 (3 open ground + 1 canopy texel), sample on ground (fast=0, raw=0.8375)
        // 6: mixed 2x2 (3 open ground + 1 canopy texel), sample above canopy (fast=1, raw=1)
        // 7: all sky, sample mid-air (fast=1, raw=1)
        float[] cases =
        [
            0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.50f, 0.01f,
            0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.58f, 0.01f,
            0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.35f, 0.01f,
            0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.40f, 0.70f, 0.35f,  0.55f, 0.01f,
            0.40f, 1.00f, 0.30f,  0.40f, 1.00f, 0.30f,  0.40f, 1.00f, 0.30f,  0.40f, 1.00f, 0.30f,  0.50f, 0.01f,
            0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.40f, 0.70f, 0.35f,  0.50f, 0.01f,
            0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.55f, 0.55f, 1.00f,  0.40f, 0.70f, 0.35f,  0.35f, 0.01f,
            1.00f, 1.00f, 1.00f,  1.00f, 1.00f, 1.00f,  1.00f, 1.00f, 1.00f,  1.00f, 1.00f, 1.00f,  0.50f, 0.01f,
        ];
        const int nCases = 8;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * CeilOut, "golden snow open ceiling");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow open ceiling: the stage was refused (logged above)");
        if (got == null) return;

        bool sound = true;
        for (int c = 0; c < nCases; c++)
        {
            int b = c * CeilOut;
            if (got[b + 1] > 0.5f && got[b + 2] < 0.99f) sound = false;
        }
        check.Expect(sound, "snow open ceiling: fast early-out never fires when 4-tap raw < 0.99");

        void AssertCeil(int idx, string name, float wantFast, float wantRaw)
        {
            int b = idx * CeilOut;
            check.Expect(got[b + 1] == wantFast && MathF.Abs(got[b + 2] - wantRaw) < 1e-4f,
                FormattableString.Invariant($"snow open ceiling: {name} gave fast={got[b + 1]:F0}, raw={got[b + 2]:F4} (want {wantFast:F0}, {wantRaw:F4})"));
        }

        AssertCeil(0, "open ground", 1f, 1f);
        AssertCeil(1, "buried ground", 0f, 0f);
        AssertCeil(2, "canopy top", 1f, 1f);
        AssertCeil(3, "under canopy", 0f, 0.35f);
        AssertCeil(4, "roof edge over sky", 0f, 0.30f);
        AssertCeil(5, "mixed 2x2 ground", 0f, 0.8375f);
        AssertCeil(6, "mixed 2x2 above canopy", 1f, 1f);
        AssertCeil(7, "all sky", 1f, 1f);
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

    /// <summary>
    /// Shipped <c>cx_wx_noise_c</c> 32 m periodic weather noise tile: exact wrap across +32 m X/Y/XY shifts,
    /// smooth continuity across adjacent 1024x1024 wrap texels, and full 32 m fundamental period without sub-tile collapse.
    /// </summary>
    private static void SnowNoiseTileSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int NoiseTileIn = 2, NoiseTileOut = 20;
        string noise = ShaderSource.Get("cx_wx_noise_c.glsl");
        string tileConst = Declaration(noise, "CX_TILE_M") + Declaration(noise, "CX_RIPPLE_ROUND");
        string edgeHashFn = Function(noise, "float CxWxEdgeHash(");
        string floorDivFn = Function(noise, "int CxFloorDiv(");
        string wrapIntFn = Function(noise, "int CxWrapInt(");
        string wrapWindFn = Function(noise, "vec2 CxWrapWind(");
        string pNoiseFn = Function(noise, "float CxPNoise(");
        string pNoise2Fn = Function(noise, "float CxPNoise2(");
        string pNoiseWindFn = Function(noise, "float CxPNoiseWind(");
        string evalFn = Function(noise, "vec4 CxWxNoiseEval(");
        string mainFn = Function(noise, "void main(");

        bool have = tileConst.Length > 0 && edgeHashFn.Length > 0 && floorDivFn.Length > 0 && wrapIntFn.Length > 0
                 && wrapWindFn.Length > 0 && pNoiseFn.Length > 0 && pNoise2Fn.Length > 0 && pNoiseWindFn.Length > 0
                 && evalFn.Length > 0 && mainFn.Contains("CxWxNoiseEval(p)", StringComparison.Ordinal);
        check.Expect(have, "snow noise tile: cx_wx_noise_c declares all lattice-wrap helpers and delegates main to CxWxNoiseEval(p)");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(NoiseTileIn, NoiseTileOut)
            + tileConst + edgeHashFn + floorDivFn + wrapIntFn + wrapWindFn + pNoiseFn + pNoise2Fn + pNoiseWindFn + evalFn
            + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                vec2 p = vec2(uIn[i], uIn[i + 1u]);
                vec4 v0 = CxWxNoiseEval(p);
                vec4 vX = CxWxNoiseEval(p + vec2(CX_TILE_M, 0.0));
                vec4 vY = CxWxNoiseEval(p + vec2(0.0, CX_TILE_M));
                vec4 vXY = CxWxNoiseEval(p + vec2(CX_TILE_M, CX_TILE_M));
                vec4 vSub = CxWxNoiseEval(p + vec2(12.8, 6.4));
                uOut[o + 0u] = v0.x;   uOut[o + 1u] = v0.y;   uOut[o + 2u] = v0.z;   uOut[o + 3u] = v0.w;
                uOut[o + 4u] = vX.x;   uOut[o + 5u] = vX.y;   uOut[o + 6u] = vX.z;   uOut[o + 7u] = vX.w;
                uOut[o + 8u] = vY.x;   uOut[o + 9u] = vY.y;   uOut[o + 10u] = vY.z;  uOut[o + 11u] = vY.w;
                uOut[o + 12u] = vXY.x; uOut[o + 13u] = vXY.y; uOut[o + 14u] = vXY.z; uOut[o + 15u] = vXY.w;
                uOut[o + 16u] = vSub.x; uOut[o + 17u] = vSub.y; uOut[o + 18u] = vSub.z; uOut[o + 19u] = vSub.w;
            }
            """, "golden snow noise tile");

        const float texM = 32f / 1024f;
        float lo = 0.5f * texM, hi = 1023.5f * texM;
        float[] cases =
        [
            lo, 3.7f,   hi, 3.7f,
            lo, 19.9f,  hi, 19.9f,
            5.3f, lo,   5.3f, hi,
            23.1f, lo,  23.1f, hi,
            0f, 0f,     -7.25f, -13.6f,
            1.2f, 2.4f, 4.8f, 11.1f,
            8.7f, 25.3f, 13.4f, 7.9f,
            17.6f, 18.2f, 21.9f, 3.1f,
            26.5f, 14.8f, 30.1f, 28.6f,
        ];
        const int nCases = 18;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * NoiseTileOut, "golden snow noise tile");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow noise tile: the stage was refused (logged above)");
        if (got == null) return;

        bool allFinite = true, inUnitRange = true;
        float maxWrapErr = 0f, minW = float.PositiveInfinity, maxW = float.NegativeInfinity, maxSubDiff = 0f;
        for (int c = 0; c < nCases; c++)
        {
            int b = c * NoiseTileOut;
            for (int k = 0; k < NoiseTileOut; k++)
            {
                float v = got[b + k];
                if (!float.IsFinite(v)) allFinite = false;
                if (v < 0f || v > 1f) inUnitRange = false;
            }
            for (int ch = 0; ch < 4; ch++)
            {
                float v0 = got[b + ch];
                maxWrapErr = MathF.Max(maxWrapErr, MathF.Abs(got[b + 4 + ch] - v0));
                maxWrapErr = MathF.Max(maxWrapErr, MathF.Abs(got[b + 8 + ch] - v0));
                maxWrapErr = MathF.Max(maxWrapErr, MathF.Abs(got[b + 12 + ch] - v0));
            }
            float w = got[b + 3];
            minW = MathF.Min(minW, w);
            maxW = MathF.Max(maxW, w);
            maxSubDiff = MathF.Max(maxSubDiff, MathF.Abs(got[b + 19] - w));
        }

        float maxSeamJump = 0f;
        for (int p = 0; p < 4; p++)
        {
            int b0 = (p * 2) * NoiseTileOut, b1 = (p * 2 + 1) * NoiseTileOut;
            for (int ch = 0; ch < 4; ch++)
                maxSeamJump = MathF.Max(maxSeamJump, MathF.Abs(got[b0 + ch] - got[b1 + ch]));
        }

        check.Expect(allFinite && inUnitRange,
            FormattableString.Invariant($"snow noise tile: outputs finite={allFinite}, in [0,1]={inUnitRange}"));
        check.Expect(maxWrapErr < 1e-4f,
            FormattableString.Invariant($"snow noise tile: max +32 m wrap error {maxWrapErr:E2} (want < 1e-4)"));
        check.Expect(maxSeamJump < 0.12f,
            FormattableString.Invariant($"snow noise tile: max adjacent wrap-texel jump {maxSeamJump:F4} (want < 0.12)"));
        check.Expect(maxW - minW > 0.35f && maxSubDiff > 0.10f,
            FormattableString.Invariant($"snow noise tile: mound contrast {maxW - minW:F3} (>0.35) and sub-shift diff {maxSubDiff:F3} (>0.10)"));

        log.Info(FormattableString.Invariant(
            $"GpuGolden: snow noise tile: maxWrapErr={maxWrapErr:E2}, maxSeamJump={maxSeamJump:F4}, moundRange={minW:F3}..{maxW:F3}, subShiftDiff={maxSubDiff:F3}"));
    }

    /// <summary>The weather noise tile's own functions as <c>cx_wx_noise_c</c> ships them, for a golden to evaluate it by.</summary>
    private static string NoiseTileFunctions()
    {
        string noise = ShaderSource.Get("cx_wx_noise_c.glsl"), all = Declaration(noise, "CX_TILE_M") + Declaration(noise, "CX_RIPPLE_ROUND");
        foreach (string fn in (ReadOnlySpan<string>)["float CxWxEdgeHash(", "int CxFloorDiv(", "int CxWrapInt(", "vec2 CxWrapWind(", "float CxPNoise(",
                                                     "float CxPNoise2(", "float CxPNoiseWind(", "vec4 CxWxNoiseEval("])
            all += Function(noise, fn);
        return all;
    }

    /// <summary>What one 20 m square of ground came to: the share of it under snow, its barest and its fullest spot, how white it
    /// is, the metres of snow on it, and the share of it that lies unbroken.</summary>
    private readonly record struct SnowLie(float Cover, float Least, float Most, float White, float Metres, float Whole);

    /// <summary>
    /// How much of 20 m of open, level ground lies under snow, over the noise tile the game bakes: patches at a light cover
    /// with the hollows filling first, nearly all of it at a heavier one, everything at full; a road always barer and thinner
    /// than the ground beside it, and nothing where a fire melts it. Lumps only where the snow is thin or trodden, each coming
    /// and going whole near the camera, and none left at a pixel too large for them.
    /// </summary>
    private static void SnowLieSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int LieIn = 4, LieOut = 6;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(LieIn, LieOut) + NoiseTileFunctions()
            + Function(ShaderSource.Get("cx_wx_ring.glsl"), "float CxWeatherHash(") + ShaderSource.Get("cx_wx_snow.glsl") + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                float amount = uIn[i], drift = uIn[i + 1u], holds = uIn[i + 2u], heat = uIn[i + 3u];
                float cover = 0.0, least = 1.0, most = 0.0, white = 0.0, metres = 0.0, whole = 0.0;
                for (int y = 0; y < 48; y++)
                    for (int x = 0; x < 48; x++)
                    {
                        vec4 n = CxWxNoiseEval(vec2(float(x), float(y)) * (20.0 / 48.0) + 0.1);
                        float lie = CxSnowLie(drift, n.z, n.x, 0.5);
                        float margin = CxSnowMargin(CxSnowSupply(amount, holds, heat), lie, CxSnowRough(0.5, n.y));
                        float c = CxSnowCover(margin, 0.5, 0.0);
                        cover += c; least = min(least, c); most = max(most, c);
                        white += c * CxSnowPackedHides(amount, 1.0 - holds, n.y);
                        metres += CxSnowMetres(0.1, amount, lie, holds, heat, 0.0);
                        whole += CxSnowBroken(margin, 0.0) == 0.0 ? 1.0 : 0.0;
                    }
                uOut[o] = cover / 2304.0;
                uOut[o + 1u] = least;
                uOut[o + 2u] = most;
                uOut[o + 3u] = white / 2304.0;
                uOut[o + 4u] = metres / 2304.0;
                uOut[o + 5u] = whole / 2304.0;
            }
            """, "golden snow lie");
        float[] amounts = [0.3f, 0.5f, 0.7f, 0.85f, 1f];
        // open ground of even drift at every amount, a road at the same ones, then the special places
        var cases = new System.Collections.Generic.List<float>();
        foreach (float holds in (ReadOnlySpan<float>)[1f, 0f])
            foreach (float a in amounts)
                cases.AddRange([a, 0.5f, holds, 0f]);
        int hollow = cases.Count / LieIn;
        cases.AddRange([0.3f, 0.85f, 1f, 0f]);
        cases.AddRange([0.3f, 0.15f, 1f, 0f]);
        cases.AddRange([1f, 0f, 1f, 0f]);
        cases.AddRange([1f, 0.5f, 1f, 1f]);
        cases.AddRange([0f, 1f, 1f, 0f]);
        int nCases = cases.Count / LieIn;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases.ToArray(), nCases * LieOut, "golden snow lie");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow lie: the stage was refused (logged above)");
        if (got == null) return;
        ReadOnlySpan<SnowLie> lie = MemoryMarshal.Cast<float, SnowLie>(got);

        check.Expect(lie[0].Cover > 0.08f && lie[0].Cover < 0.45f && lie[0].Least == 0f && lie[0].Most == 1f,
            FormattableString.Invariant($"snow lie: a cover of 0.3 takes {lie[0].Cover:F2} of the ground, from {lie[0].Least:F2} to {lie[0].Most:F2} (want patches, bare to whole)"));
        check.Expect(lie[2].Cover > 0.8f && lie[2].Least < 1f,
            FormattableString.Invariant($"snow lie: a cover of 0.7 takes {lie[2].Cover:F2} of the ground, {lie[2].Least:F2} at least (want most of it, thin in places)"));
        check.Expect(lie[4].Least == 1f && lie[hollow + 2].Least == 1f,
            FormattableString.Invariant($"snow lie: full cover leaves {lie[4].Least:F2} at least, {lie[hollow + 2].Least:F2} where the wind scours most (want 1)"));
        check.Expect(lie[hollow].Cover > lie[0].Cover + 0.1f && lie[hollow + 1].Cover < lie[0].Cover - 0.02f,
            FormattableString.Invariant($"snow lie: at 0.3 a hollow takes {lie[hollow].Cover:F2}, even ground {lie[0].Cover:F2}, a scoured crest {lie[hollow + 1].Cover:F2}"));
        check.Expect(lie[hollow + 3].Most == 0f && lie[hollow + 4].Most == 0f,
            FormattableString.Invariant($"snow lie: by a fire {lie[hollow + 3].Most:F2}, with no snow fallen {lie[hollow + 4].Most:F2} (want 0)"));
        for (int k = 0; k < amounts.Length; k++)
        {
            int road = amounts.Length + k;
            check.Expect(lie[road].White < lie[k].White && lie[road].Metres < lie[k].Metres && (k == 0 || lie[k].Cover > lie[k - 1].Cover && lie[k].Metres > lie[k - 1].Metres),
                FormattableString.Invariant($"snow lie: at {amounts[k]:F2} a road is {lie[road].White:F2} white under {lie[road].Metres * 100f:F1} cm, the ground beside it {lie[k].White:F2} under {lie[k].Metres * 100f:F1} cm"));
        }
        check.Expect(lie[4].Whole > 0.95f, FormattableString.Invariant($"snow lie: {lie[4].Whole:F2} of an untouched full cover lies whole (want nearly all)"));
        log.Info(FormattableString.Invariant(
            $"GpuGolden: snow lie: ground under cover at 0.3/0.5/0.7/0.85/1: {lie[0].Cover:F2}/{lie[1].Cover:F2}/{lie[2].Cover:F2}/{lie[3].Cover:F2}/{lie[4].Cover:F2}, a road {lie[5].White:F2}/{lie[6].White:F2}/{lie[7].White:F2}/{lie[8].White:F2}/{lie[9].White:F2} white, depth at 1 {lie[4].Metres * 100f:F1} cm"));
    }

    /// <summary>
    /// The snow's lump tile as <c>cx_wx_clump_c</c> bakes it: the same one tile over, lumps some centimetres across that each
    /// keep one random number and are parted by cracks, and how <c>cx_wx_snow</c> takes them: whole near the camera, smoothed
    /// out at a large footprint.
    /// </summary>
    private static void SnowLumpTileSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int LumpIn = 2, LumpOut = 12;
        string clump = ShaderSource.Get("cx_wx_clump_c.glsl");
        string tile = Declaration(clump, "CX_CLUMP_CELLS") + Declaration(clump, "CX_CLUMP_PULL") + Declaration(clump, "CX_CLUMP_WALK")
                    + Function(clump, "float CxWxEdgeHash(") + Function(clump, "vec2 CxClumpWrap(") + Function(clump, "vec3 CxClumpSeed(") + Function(clump, "vec4 CxClumpEval(");
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(LumpIn, LumpOut) + tile
            + Function(ShaderSource.Get("cx_wx_ring.glsl"), "float CxWeatherHash(") + ShaderSource.Get("cx_wx_snow.glsl") + """
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                vec2 p = vec2(uIn[i], uIn[i + 1u]);
                float side = float(CX_CLUMP_CELLS);
                vec4 at = CxClumpEval(p);
                vec4 apart = max(abs(CxClumpEval(p + vec2(side, 0.0)) - at), abs(CxClumpEval(p + vec2(0.0, side)) - at));
                // a walk across the whole tile: how many lumps it crosses, and how low and how high it goes
                float lumps = 0.0, low = 1.0, high = 0.0, last = -1.0, leastTilt = 1.0, mostTilt = 0.0;
                for (int k = 0; k < 2048; k++)
                {
                    vec4 v = CxClumpEval(vec2(side * (float(k) + 0.5) / 2048.0, p.y));
                    if (abs(v.a - last) > 1e-5) lumps += 1.0;
                    last = v.a;
                    low = min(low, v.b); high = max(high, v.b);
                    leastTilt = min(leastTilt, min(v.r, v.g)); mostTilt = max(mostTilt, max(v.r, v.g));
                }
                float near = CxSnowLumpNear(0.004, 5.0), far = CxSnowLumpNear(0.05, 5.0);
                uOut[o] = max(max(apart.x, apart.y), max(apart.z, apart.w));
                uOut[o + 1u] = lumps;
                uOut[o + 2u] = low;
                uOut[o + 3u] = high;
                uOut[o + 4u] = leastTilt;
                uOut[o + 5u] = mostTilt;
                uOut[o + 6u] = near;
                uOut[o + 7u] = far;
                uOut[o + 8u] = CxSnowCover(CX_SNOW_EDGE * 0.5, 0.2, near);
                uOut[o + 9u] = CxSnowCover(CX_SNOW_EDGE * 0.5, 0.8, near);
                uOut[o + 10u] = CxSnowCover(CX_SNOW_EDGE * 0.5, 0.2, far) - CxSnowCover(CX_SNOW_EDGE * 0.5, 0.8, far);
                uOut[o + 11u] = CxSnowBroken(CX_SNOW_FRINGE, 0.0) + CxSnowPrintLumps(0.0, 0.0) + (1.0 - CxSnowBroken(CX_SNOW_FRINGE, 1.0));
            }
            """, "golden snow lump tile");
        float[] cases = [0.3f, 0.4f, 17.2f, 31.7f, 50.5f, 63.1f, 99.6f, 88.9f];
        int nCases = cases.Length / LumpIn;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * LumpOut, "golden snow lump tile");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow lump tile: the stage was refused (logged above)");
        if (got == null) return;
        for (int c = 0; c < nCases; c++)
        {
            int b = c * LumpOut;
            float chord = 800f / got[b + 1];
            check.Expect(got[b] < 2e-3f, FormattableString.Invariant($"snow lump tile: case {c} differs by {got[b]:E2} one tile over"));
            check.Expect(chord > 3f && chord < 12f, FormattableString.Invariant($"snow lump tile: a walk crosses a lump every {chord:F1} cm (want 3 to 12)"));
            check.Expect(got[b + 2] >= 0f && got[b + 2] < 0.05f && got[b + 3] > 0.8f && got[b + 3] <= 1f,
                FormattableString.Invariant($"snow lump tile: heights run from {got[b + 2]:F2} to {got[b + 3]:F2} (want cracks at 0 and crests near 1)"));
            check.Expect(got[b + 4] >= 0f && got[b + 4] < 0.35f && got[b + 5] > 0.65f && got[b + 5] <= 1f,
                FormattableString.Invariant($"snow lump tile: tilts run from {got[b + 4]:F2} to {got[b + 5]:F2} (want both ways about 0.5)"));
        }
        check.Expect(got[6] == 1f && got[7] == 0f, FormattableString.Invariant($"snow lumps: {got[6]:F2} of them show near, {got[7]:F2} at a large footprint (want 1, 0)"));
        check.Expect(got[8] == 1f && got[9] == 0f && got[10] == 0f,
            FormattableString.Invariant($"snow lumps: half way into the edge one lump is {got[8]:F2} there and another {got[9]:F2}, {got[10]:F2} apart from afar (want 1, 0, 0)"));
        check.Expect(got[11] == 0f, FormattableString.Invariant($"snow lumps: untouched snow is {got[11]:F2} broken (want 0, and 1 where it is trodden)"));
        log.Info(FormattableString.Invariant($"GpuGolden: snow lump tile: a lump every {400f / got[1]:F1} cm, {got[0]:E1} apart one tile over"));
    }

    /// <summary>Shipped <c>cx_wx_litsplice</c> snow-branch unification: suppresses buried <c>metal</c>,
    /// <c>SpecularColor</c> (to dielectric white <c>vec3(1.0)</c>), <c>envLevel</c>, buried material <c>occl</c>
    /// (converging on <c>screenAo</c> before snow-grain relief), and normal-mapped <c>sunRaw</c> (to geometric
    /// <c>Ng</c>) at <c>wxSnow == 1.0</c>, while leaving them intact at <c>wxSnow == 0.0</c>.</summary>
    private static void SnowMaterialUnifySelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int MatUnifyIn = 12, MatUnifyOut = 7;
        string slotBits = ShaderSource.Get("cx_slotbits.glsl");
        string splice = ShaderSource.Get("cx_wx_litsplice.glsl");

        string slotNormalDecl = Declaration(slotBits, "const int CX_SLOT_NORMAL");
        string metalStmt = Declaration(splice, "metal = mix(");
        string specColorStmt = Declaration(splice, "SpecularColor = mix(");
        string envStmt = Declaration(splice, "envLevel = mix(");
        string occlMixStmt = Declaration(splice, "occl = mix(");
        string occlMulStmt = Declaration(splice, "occl *=");
        string sunRawStmt = Declaration(splice, "if ((slots & CX_SLOT_NORMAL) != 0) sunRaw");

        int idxMix = splice.IndexOf("occl = mix(", StringComparison.Ordinal);
        int idxMul = splice.IndexOf("occl *=", StringComparison.Ordinal);
        int idxN = splice.IndexOf("N = normalize(", StringComparison.Ordinal);
        int idxSun = splice.IndexOf("if ((slots & CX_SLOT_NORMAL) != 0) sunRaw", StringComparison.Ordinal);

        bool have = slotNormalDecl.Length > 0 && metalStmt.Length > 0 && specColorStmt.Length > 0
                 && envStmt.Length > 0 && occlMixStmt.Length > 0 && occlMulStmt.Length > 0 && sunRawStmt.Length > 0
                 && idxMix >= 0 && idxMul > idxMix && idxN >= 0 && idxSun > idxN;
        check.Expect(have, "snow material unify: cx_wx_litsplice declares ordered metal, SpecularColor, envLevel, screenAo occl, and CX_SLOT_NORMAL sunRaw unification");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(MatUnifyIn, MatUnifyOut)
            + slotNormalDecl
            + "void main()\n{\n"
            + "    uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);\n"
            + "    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);\n"
            + "    float wxSnow = uIn[i + 0u];\n"
            + "    float metal = uIn[i + 1u];\n"
            + "    vec3 SpecularColor = vec3(uIn[i + 2u], uIn[i + 3u], uIn[i + 4u]);\n"
            + "    float envLevel = uIn[i + 5u];\n"
            + "    float occl = uIn[i + 6u];\n"
            + "    float screenAo = uIn[i + 7u];\n"
            + "    float wxBumpFade = uIn[i + 8u];\n"
            + "    float wxH0 = uIn[i + 9u];\n"
            + "    int slots = int(uIn[i + 10u]);\n"
            + "    float sunRaw = uIn[i + 11u];\n"
            + "    vec3 Ng = normalize(vec3(0.18, -0.10, 0.98));\n"
            + "    vec3 uAreaDir = normalize(vec3(0.43, 0.49, 0.76));\n"
            + "    vec4 uSnowLook = vec4(0.0, 1.0, 0.0, 0.5);\n"
            + metalStmt
            + specColorStmt
            + envStmt
            + occlMixStmt
            + occlMulStmt
            + sunRawStmt
            + "    uOut[o + 0u] = metal;\n"
            + "    uOut[o + 1u] = SpecularColor.r;\n"
            + "    uOut[o + 2u] = SpecularColor.g;\n"
            + "    uOut[o + 3u] = SpecularColor.b;\n"
            + "    uOut[o + 4u] = envLevel;\n"
            + "    uOut[o + 5u] = occl;\n"
            + "    uOut[o + 6u] = sunRaw;\n"
            + "}\n", "golden snow material unify");

        float[] cases =
        [
            1f, 0.85f, 0.2f, 0.4f, 0.8f, 0.6f, 0.15f, 0.82f, 1f, 0.5f, 1f, 0.25f,
            1f, 0.85f, 0.2f, 0.4f, 0.8f, 0.6f, 0.15f, 0.82f, 1f, 0.5f, 0f, 0.25f,
            1f, 0.85f, 0.2f, 0.4f, 0.8f, 0.6f, 0.95f, 0.82f, 1f, 0.5f, 1f, 0.25f,
            0f, 0.85f, 0.2f, 0.4f, 0.8f, 0.6f, 0.15f, 0.82f, 0f, 0.5f, 1f, 0.25f,
        ];
        const int nCases = 4;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * MatUnifyOut, "golden snow material unify");
        vk.Destroy(pipe);
        check.Expect(got != null, "snow material unify: the stage was refused (logged above)");
        if (got == null) return;

        var ng = System.Numerics.Vector3.Normalize(new System.Numerics.Vector3(0.18f, -0.10f, 0.98f));
        var areaDir = System.Numerics.Vector3.Normalize(new System.Numerics.Vector3(0.43f, 0.49f, 0.76f));
        float wantSunRaw = Math.Clamp(System.Numerics.Vector3.Dot(ng, areaDir), 0f, 1f);
        float wantOccl = 0.82f * (0.80f + 0.24f * 0.5f);

        int b0 = 0 * MatUnifyOut, b1 = 1 * MatUnifyOut, b2 = 2 * MatUnifyOut, b3 = 3 * MatUnifyOut;
        check.Expect(MathF.Abs(got[b0 + 0]) < 1e-5f
                  && MathF.Abs(got[b0 + 1] - 1f) < 1e-5f
                  && MathF.Abs(got[b0 + 2] - 1f) < 1e-5f
                  && MathF.Abs(got[b0 + 3] - 1f) < 1e-5f
                  && MathF.Abs(got[b0 + 4]) < 1e-5f
                  && MathF.Abs(got[b0 + 5] - wantOccl) < 1e-5f
                  && MathF.Abs(got[b0 + 6] - wantSunRaw) < 1e-5f,
            FormattableString.Invariant($"snow material unify: covered normal-mapped gave metal={got[b0]:F3}, spec=({got[b0 + 1]:F2},{got[b0 + 2]:F2},{got[b0 + 3]:F2}), env={got[b0 + 4]:F3}, occl={got[b0 + 5]:F4} (want {wantOccl:F4}), sunRaw={got[b0 + 6]:F4} (want {wantSunRaw:F4})"));

        check.Expect(MathF.Abs(got[b1 + 6] - 0.25f) < 1e-5f
                  && MathF.Abs(got[b2 + 5] - got[b0 + 5]) < 1e-5f,
            FormattableString.Invariant($"snow material unify: non-normal-mapped keeps sunRaw={got[b1 + 6]:F3}, differing buried occl converges {got[b2 + 5]:F4} == {got[b0 + 5]:F4}"));

        check.Expect(MathF.Abs(got[b3 + 0] - 0.85f) < 1e-5f
                  && MathF.Abs(got[b3 + 1] - 0.2f) < 1e-5f
                  && MathF.Abs(got[b3 + 2] - 0.4f) < 1e-5f
                  && MathF.Abs(got[b3 + 3] - 0.8f) < 1e-5f
                  && MathF.Abs(got[b3 + 4] - 0.6f) < 1e-5f
                  && MathF.Abs(got[b3 + 5] - 0.15f) < 1e-5f
                  && MathF.Abs(got[b3 + 6] - 0.25f) < 1e-5f,
            FormattableString.Invariant($"snow material unify: bare (wxSnow=0) preserves material metal={got[b3]:F2}, env={got[b3 + 4]:F2}, occl={got[b3 + 5]:F2}, sunRaw={got[b3 + 6]:F2}"));
    }

    /// <summary>Shipped <c>cx_wx_track</c> <c>CxApplySurfaceTrack</c>: verifies on GPU that terrain snow, sand, dry/wet
    /// dirt and mud each tilt the shading normal, darken and occlude the depression, and tune roughness according to
    /// surface type and wetness without inflating dielectric specularity, while zero weight leaves the surface untouched.</summary>
    private static void SurfaceTrackSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int TrackIn = 6, TrackOut = 8;
        string track = ShaderSource.Get("cx_wx_track.glsl");
        string snowConst = Declaration(track, "const int CX_TRACK_SNOW");
        string sandConst = Declaration(track, "const int CX_TRACK_SAND");
        string dirtConst = Declaration(track, "const int CX_TRACK_DIRT");
        string mudConst = Declaration(track, "const int CX_TRACK_MUD");
        string dentConst = Declaration(track, "const float CX_WX_TRACK_DENT");
        string applyFn = Function(track, "void CxApplySurfaceTrack(");
        bool have = snowConst.Length > 0 && sandConst.Length > 0 && dirtConst.Length > 0
                 && mudConst.Length > 0 && dentConst.Length > 0 && applyFn.Length > 0;
        check.Expect(have, "surface track: cx_wx_track declares CX_TRACK_* constants and CxApplySurfaceTrack");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(TrackIn, TrackOut)
            + snowConst + sandConst + dirtConst + mudConst + dentConst + applyFn
            + "void main()\n{\n"
            + "    uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);\n"
            + "    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);\n"
            + "    vec3 tr = vec3(uIn[i + 0u], uIn[i + 1u], uIn[i + 2u]);\n"
            + "    int kind = int(uIn[i + 3u]);\n"
            + "    float wet = uIn[i + 4u];\n"
            + "    float weight = uIn[i + 5u];\n"
            + "    vec3 N = vec3(0.0, 0.0, 1.0);\n"
            + "    vec3 albedo = vec3(0.8, 0.8, 0.8);\n"
            + "    float rough = 0.72, occl = 1.0;\n"
            + "    CxApplySurfaceTrack(tr, kind, wet, weight, N, albedo, rough, occl);\n"
            + "    uOut[o + 0u] = N.x; uOut[o + 1u] = N.y; uOut[o + 2u] = N.z;\n"
            + "    uOut[o + 3u] = albedo.r; uOut[o + 4u] = albedo.g; uOut[o + 5u] = albedo.b;\n"
            + "    uOut[o + 6u] = rough; uOut[o + 7u] = occl;\n"
            + "}\n", "golden surface track");

        // 0: snow, 1: dry sand, 2: dry dirt, 3: wet dirt, 4: mud, 5: zero weight
        float[] cases =
        [
            1f, 4f, 0f, 1f, 0f, 1f,
            1f, 4f, 0f, 2f, 0f, 1f,
            1f, 4f, 0f, 3f, 0f, 1f,
            1f, 4f, 0f, 3f, 1f, 1f,
            1f, 4f, 0f, 4f, 0f, 1f,
            1f, 4f, 0f, 2f, 0f, 0f,
        ];
        const int nCases = 6;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * TrackOut, "golden surface track");
        vk.Destroy(pipe);
        check.Expect(got != null, "surface track: the stage was refused (logged above)");
        if (got == null) return;

        int sn = 0 * TrackOut, sa = 1 * TrackOut, dd = 2 * TrackOut, wd = 3 * TrackOut, mu = 4 * TrackOut, zw = 5 * TrackOut;
        check.Expect(got[sn + 0] > 0.2f && got[sn + 5] > got[sn + 3] && MathF.Abs(got[sn + 6] - 0.42f) < 1e-4f && got[sn + 7] < 0.9f,
            FormattableString.Invariant($"surface track snow: Nx={got[sn]:F3}, rgb=({got[sn + 3]:F2},{got[sn + 4]:F2},{got[sn + 5]:F2}), rough={got[sn + 6]:F2}, occl={got[sn + 7]:F2}"));
        check.Expect(got[sa + 0] > 0.2f && got[sa + 3] < 0.65f && got[sa + 6] >= 0.72f && got[sa + 7] < 0.9f,
            FormattableString.Invariant($"surface track sand: Nx={got[sa]:F3}, r={got[sa + 3]:F2}, rough={got[sa + 6]:F2}, occl={got[sa + 7]:F2}"));
        check.Expect(got[dd + 0] > 0.1f && got[wd + 0] > got[dd + 0] + 0.05f
                  && got[wd + 3] < got[dd + 3] - 0.1f && got[wd + 6] < got[dd + 6] - 0.2f && got[wd + 7] < got[dd + 7],
            FormattableString.Invariant($"surface track dirt wet response: dry(Nx={got[dd]:F3}, r={got[dd + 3]:F2}, rough={got[dd + 6]:F2}) -> wet(Nx={got[wd]:F3}, r={got[wd + 3]:F2}, rough={got[wd + 6]:F2}, occl={got[wd + 7]:F2})"));
        check.Expect(got[mu + 0] > 0.25f && got[mu + 3] < 0.5f && got[mu + 6] < 0.3f && got[mu + 7] < 0.8f,
            FormattableString.Invariant($"surface track mud: Nx={got[mu]:F3}, r={got[mu + 3]:F2}, rough={got[mu + 6]:F2}, occl={got[mu + 7]:F2}"));
        check.Expect(MathF.Abs(got[zw + 0]) < 1e-5f && MathF.Abs(got[zw + 2] - 1f) < 1e-5f
                  && MathF.Abs(got[zw + 3] - 0.8f) < 1e-5f && MathF.Abs(got[zw + 6] - 0.72f) < 1e-5f && MathF.Abs(got[zw + 7] - 1f) < 1e-5f,
            "surface track zero weight leaves normal, albedo, roughness and occlusion untouched");

        TrackFilterSelfCheck(vk, check, log);
    }

    /// <summary>Shipped <c>cx_wx_track</c> <c>CxTrackRow</c>/<c>CxTrack</c>: verifies on GPU that the 3x3 quadratic
    /// B-spline filter is C1-continuous across texel boundaries (no bilinear normal jump), stays bounded in [0, 1] with
    /// zero ringing, points its gradient into the print, skips work outside <c>uTrackBounds</c>, and reports the loose snow
    /// beside a print with its slope in the gradient.</summary>
    private static void TrackFilterSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int InN = 4, OutN = 5;
        string track = ShaderSource.Get("cx_wx_track.glsl");
        string sizeConst = Declaration(track, "const int CX_TRACK_SIZE");
        string periodConst = Declaration(track, "const float CX_TRACK_PERIOD_M");
        string weatherSnowConst = Declaration(track, "const int CX_TRACK_WEATHER_SNOW");
        string sandConst = Declaration(track, "const int CX_TRACK_SAND");
        string dentConst = Declaration(track, "const float CX_WX_TRACK_DENT");
        string rimConst = Declaration(track, "const float CX_WX_TRACK_RIM_M");
        string rowFn = Function(track, "vec4 CxTrackRow(");
        string trackFn = Function(track, "vec3 CxTrack(");
        bool have = sizeConst.Length > 0 && periodConst.Length > 0 && weatherSnowConst.Length > 0
                 && sandConst.Length > 0 && dentConst.Length > 0 && rimConst.Length > 0 && rowFn.Length > 0 && trackFn.Length > 0;
        check.Expect(have, "track filter: cx_wx_track declares size/period/height constants, CxTrackRow and CxTrack");
        if (!have) return;

        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(InN, OutN)
            + "const vec4 uWxRun = vec4(0.0, 0.0, 10.0, 0.01);\n"
            + "const vec4 uTrackBounds = vec4(0.0, 0.0, 1.0, 1.0);\n"
            + sizeConst + periodConst + weatherSnowConst + sandConst + dentConst + rimConst
            + "float cxTrackRim = 0.0;\n"
            + "vec2 CxTrackTexel(ivec2 g, float worldZ, inout float bestDepth, inout int bestKind)\n{\n"
            + "    if (g.x >= 4 && g.x <= 6 && g.y >= 4 && g.y <= 6)\n"
            + "    {\n"
            + "        if (1.0 > bestDepth) { bestDepth = 1.0; bestKind = CX_TRACK_SAND; }\n"
            + "        return vec2(1.0, 0.0);\n"
            + "    }\n"
            // loose snow with no print in it
            + "    if (g.x >= 20 && g.x <= 22) return vec2(0.0, 1.0);\n"
            + "    return vec2(0.0);\n"
            + "}\n"
            + rowFn + trackFn
            + "void main()\n{\n"
            + "    uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);\n"
            + "    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);\n"
            + "    int kind;\n"
            + "    vec3 tr = CxTrack(vec3(uIn[i], uIn[i + 1u], uIn[i + 2u]), kind);\n"
            + "    uOut[o + 0u] = tr.x; uOut[o + 1u] = tr.y; uOut[o + 2u] = tr.z; uOut[o + 3u] = float(kind); uOut[o + 4u] = cxTrackRim;\n"
            + "}\n", "golden track filter");

        float tpm = Weather.TrackSize / Weather.TrackPeriodM;
        float midY = 5.5f / tpm;
        // 0 & 1: straddling texel seam x = 4.0/tpm (just left vs just right)
        // 2: plateau centre x = 5.5/tpm (full depth, zero gradient)
        // 3: far outside slab x = 2.0/tpm (exact zero, no ringing)
        // 4: outside uTrackBounds (early-out zero)
        // 5 & 6: on the near side of a ridge of loose snow, and on its crest
        float[] cases =
        [
            (4.0f - 0.001f) / tpm, midY, 0f, 0f,
            (4.0f + 0.001f) / tpm, midY, 0f, 0f,
            5.5f / tpm,            midY, 0f, 0f,
            2.0f / tpm,            midY, 0f, 0f,
            2.0f,                  midY, 0f, 0f,
            20.0f / tpm,           midY, 0f, 0f,
            21.5f / tpm,           midY, 0f, 0f,
        ];
        const int nCases = 7;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * OutN, "golden track filter");
        vk.Destroy(pipe);
        check.Expect(got != null, "track filter: the stage was refused (logged above)");
        if (got == null) return;

        int l = 0 * OutN, r = 1 * OutN, mid = 2 * OutN, far = 3 * OutN, oob = 4 * OutN;
        float dJump = MathF.Abs(got[r] - got[l]);
        float gJump = MathF.Abs(got[r + 1] - got[l + 1]);
        check.Expect(dJump < 0.003f && gJump < 0.5f && got[l + 1] > 40f && got[r + 1] > 40f,
            FormattableString.Invariant($"track filter C1 seam: d=({got[l]:F4},{got[r]:F4}) gx=({got[l + 1]:F2},{got[r + 1]:F2}) jump={gJump:F3}"));
        check.Expect(MathF.Abs(got[mid] - 1f) < 1e-4f && MathF.Abs(got[mid + 1]) < 1e-3f && MathF.Abs(got[mid + 2]) < 1e-3f && got[mid + 3] == 2f,
            FormattableString.Invariant($"track filter plateau: d={got[mid]:F4}, g=({got[mid + 1]:F4},{got[mid + 2]:F4}), kind={got[mid + 3]:F0}"));
        check.Expect(got[far] == 0f && got[far + 1] == 0f && got[oob] == 0f && got[oob + 1] == 0f,
            "track filter zero ringing outside support and clean bounds early-out");
        int side = 5 * OutN, crest = 6 * OutN;
        check.Expect(got[mid + 4] == 0f && got[far + 4] == 0f && got[oob + 4] == 0f
          && got[side] == 0f && got[side + 4] > 0.3f && got[side + 4] < 0.7f && got[side + 1] < -5f && got[side + 1] > -got[l + 1]
          && MathF.Abs(got[crest + 4] - 1f) < 1e-4f && MathF.Abs(got[crest + 1]) < 1e-3f,
            FormattableString.Invariant($"track filter rim: {got[side + 4]:F3} on its side with gx={got[side + 1]:F2} falling away from it, {got[crest + 4]:F3} on its crest, none in a print"));
        TrackTexelSelfCheck(vk, check, log);
    }

    /// <summary>Shipped <c>cx_wx_track</c> <c>CxTrackEval</c>: one texel, unpacked on GPU as Rust packed it. A print in lying
    /// snow carries its rim and fills by the snow's clock alone, one in sand by the seconds, and neither shows at another
    /// height or, for snow, once the cover is gone.</summary>
    private static void TrackTexelSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int InN = 8, OutN = 4;
        string track = ShaderSource.Get("cx_wx_track.glsl");
        string head = string.Concat(Array.ConvertAll(
            new[] { "int CX_TRACK_TILE_BIAS", "int CX_TRACK_TILE_MASK", "int CX_TRACK_KIND_SHIFT", "int CX_TRACK_KIND_MASK", "float CX_TRACK_Z_TOL",
                    "int CX_TRACK_WEATHER_SNOW", "float CX_TRACK_RIM_STEPS" }, n => Declaration(track, "const " + n)));
        string evalFn = Function(track, "vec2 CxTrackEval(");
        check.Expect(evalFn.Length > 0, "track texel: cx_wx_track declares CxTrackEval");
        if (evalFn.Length == 0) return;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
            + CaseBlocks(InN, OutN)
            + "vec4 uWxRun, uWeather;\n#define CX_TRACK_SNOW_CLOCK uIn[gl_WorkGroupID.x * uint(CX_GOLD_IN) + 6u]\n"
            + head + evalFn
            + "void main()\n{\n"
            + "    uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);\n"
            + "    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);\n"
            + "    uWxRun = vec4(0.0, 0.0, uIn[i + 5u], 0.01);\n"
            + "    uWeather = vec4(0.0, uIn[i + 7u], 0.0, 0.0);\n"
            + "    float best = 0.0;\n    int kind = 7;\n"
            + "    vec2 d = CxTrackEval(vec4(uIn[i], uIn[i + 1u], uIn[i + 2u], uIn[i + 3u]), ivec2(-3, 4), uIn[i + 4u], best, kind);\n"
            + "    uOut[o] = d.x; uOut[o + 1u] = d.y; uOut[o + 2u] = best; uOut[o + 3u] = float(kind);\n"
            + "}\n", "golden track texel");
        float snow = Weather.PackTag(-3, 4, Weather.PrintKind.WeatherSnow), sand = Weather.PackTag(-3, 4, Weather.PrintKind.Sand);
        // depth, stamp, tag, foot height | point's height, seconds now, snow's clock, cover
        float[] cases =
        [
            0.25f + 2f * 63f, 2f, snow, 0f,   0.1f, 500f, 2f,    1f,   // an hour-old print with a full rim, no snow since
            0.25f + 2f * 63f, 2f, snow, 0f,   0.1f, 500f, 2.5f,  1f,   // half filled
            0.25f + 2f * 63f, 2f, snow, 0f,   0.1f, 500f, 2f,    0f,   // the cover melted
            0.25f + 2f * 63f, 2f, snow, 0f,   3.0f, 500f, 2f,    1f,   // a roof above it
            1f,               10f, sand, 0f,  0.1f, 60f,  900f,  1f,   // sand, half its time gone
            -1f,              0f, 0f, 0f,     0.1f, 60f,  0f,    1f,   // beside a print
        ];
        const int nCases = 6;
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, nCases, cases, nCases * OutN, "golden track texel");
        vk.Destroy(pipe);
        check.Expect(got != null, "track texel: the stage was refused (logged above)");
        if (got == null) return;
        int fresh = 0 * OutN, half = 1 * OutN, melted = 2 * OutN, roof = 3 * OutN, old = 4 * OutN, beside = 5 * OutN;
        bool Is(int at, float depth, float rim) => MathF.Abs(got[at] - depth) < 1e-3f && MathF.Abs(got[at + 1] - rim) < 1e-3f;
        check.Expect(Is(fresh, 0.25f, 1f) && got[fresh + 3] == 0f && Is(half, 0.125f, 0.5f) && Is(melted, 0f, 0f) && Is(roof, 0f, 0f),
            FormattableString.Invariant($"track texel snow: ({got[fresh]:F3},{got[fresh + 1]:F3}) fresh, ({got[half]:F3},{got[half + 1]:F3}) half filled, ({got[melted]:F3},{got[melted + 1]:F3}) melted, ({got[roof]:F3},{got[roof + 1]:F3}) on the roof"));
        check.Expect(Is(old, 0.5f, 0f) && got[old + 3] == 2f && Is(beside, 0f, 0f),
            FormattableString.Invariant($"track texel sand: ({got[old]:F3},{got[old + 1]:F3}) kind {got[old + 3]:F0} at half its time"));
    }
}
