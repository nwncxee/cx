using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Regression goldens for deferred tile lighting, half-res shadow records, and NaN/degenerate-normal safety:
/// <list type="bullet">
/// <item>A1: no 16x16 screen-tile seam when silhouette pixels pull extra distant lights past 8 per tile;</item>
/// <item>A2: <c>CX_CLUSTER_CAP = 128</c> (<c>CX_TILE_CAP = 256</c>) preserves tile lights past index 127;</item>
/// <item>B1: half-res shadow record cone-padding keeps grazing lights in the primary texel and <c>CxShGather</c>
/// backfills empty lanes from accepted 2x2 neighbours;</item>
/// <item>B2: <c>CxFaceNormal</c>, <c>CxTranslucent</c>, and <c>CxSunShadow</c> stay finite and never turn NaN
/// normals into full-bright contributions.</item>
/// </list>
/// </summary>
internal static partial class GpuGolden
{
    private static void DeferredTileRegressionsSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        DeferredTileSeamRegression(vk, check, log);
        DeferredTileCap256Regression(vk, check, log);
        DeferredHalfResShadowProducerRegression(vk, check, log);
        DeferredHalfResShadowGatherRegression(vk, check, log);
        DeferredNanSafetyRegression(vk, check, log);
        log.Info("GpuGolden: deferred tile regressions (A1 seam, A2 cap 256, B1 half-res shadow, B2 NaN safety)");
    }

    /// <summary>Bug A1: adding distant background lights that do not reach a near unbaked surface must not change
    /// the surface's brightness across a 16x16 silhouette tile boundary (where tile light count crosses 8), and
    /// adding cold static lights in an adjacent mixed tile must not create a seam on a baked matte floor.</summary>
    private static void DeferredTileSeamRegression(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Near unbaked wall at z = 2.5 covers x < 30 (tile 0 completely, tile 1 except x = 30..31);
        // far baked wall at z = -14 sits behind it so tile 1's depth slab spans both depths.
        static DeferredRigScene MakeSilhouette(bool withBackgroundLights, bool wave)
        {
            DeferredRigScene sc = DwCamera(new Vector3(0f, 1.5f, 6f), new Vector3(0f, 1.5f, 0f));
            sc.Wave = wave;
            sc.Plain = true;
            DwSurfaces(sc, [
                new(new Vector3(0f, 0f, 2.5f), Vector3.UnitZ, (_, _) => DwStone, (x, _) => x < 30),
                new(new Vector3(0f, 0f, -14f), Vector3.UnitZ, (_, _) => DwStone with { Flags = GbBaked }),
            ]);
            // 1 bright foreground light + 6 dim foreground lights (share 0.035 / 4 = 0.00875 < uRelevance.x 0.01):
            // 7 foreground lights total (<= 8). Optional 4 distant lights at z = -13 (r = 3, 15.5m from z = 2.5)
            // push tile 1 to 11 lights (> 8) while contributing exactly 0 at z = 2.5.
            int count = withBackgroundLights ? 11 : 7;
            sc.Lights = new float[count * DeferredRigScene.LightFloats];
            WriteRigLight(sc.Lights, 0, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(4f, 4f, 4f), -1f);
            for (int i = 1; i < 7; i++)
                WriteRigLight(sc.Lights, i, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(0.035f, 0.035f, 0.035f), -1f);
            for (int i = 7; i < count; i++)
                WriteRigLight(sc.Lights, i, new Vector3(0f, 1.5f, -13.0f), 3f, new Vector3(1f, 1f, 1f), -1f);
            return sc;
        }

        foreach (bool wave in (ReadOnlySpan<bool>)[false, true])
        {
            string mode = wave ? "wave" : "scalar";
            if (DwFrame(vk, check, log, MakeSilhouette(false, wave), $"A1 baseline ({mode})") is not { } basePx
                || DwFrame(vk, check, log, MakeSilhouette(true, wave), $"A1 silhouette ({mode})") is not { } bgPx)
                continue;
            // Compare pixel (16, 32) inside tile 1 with vs without unreachable background lights: must be identical.
            int p16 = (32 * DwW + 16) * 4;
            int p15 = (32 * DwW + 15) * 4;
            float diffBg = MathF.Max(MathF.Abs(bgPx[p16] - basePx[p16]),
                           MathF.Max(MathF.Abs(bgPx[p16 + 1] - basePx[p16 + 1]), MathF.Abs(bgPx[p16 + 2] - basePx[p16 + 2])));
            float tol = DwRel * MathF.Max(MathF.Abs(bgPx[p16]), MathF.Abs(basePx[p16])) + DwAbs;
            check.Expect(bgPx[p16] > 0.01f && diffBg <= tol,
                         FormattableString.Invariant($"A1 ({mode}): unreachable background lights changed silhouette tile pixel (16,32) by {diffBg:G4} (with={bgPx[p16]:G6}, without={basePx[p16]:G6})"));
            // Tile-seam smoothness between adjacent near-wall pixels (15, 32) in tile 0 and (16, 32) in tile 1.
            float seam = MathF.Abs(bgPx[p16] - bgPx[p15]);
            float baseSeam = MathF.Abs(basePx[p16] - basePx[p15]);
            check.Expect(MathF.Abs(seam - baseSeam) <= tol,
                         FormattableString.Invariant($"A1 ({mode}): 16x16 seam jump at x=15|16 shifted from {baseSeam:G4} to {seam:G4}"));
        }

        // Baked matte floor next to an unbaked silhouette: cold static lights pulled into tile 1 must not
        // step the baked matte pixels relative to pure-baked tile 0.
        static DeferredRigScene MakeBakedFloor(bool withColdAndUnbaked)
        {
            DeferredRigScene sc = DwCamera(new Vector3(0f, 1.5f, 6f), new Vector3(0f, 1.5f, 0f));
            sc.Plain = true;
            DwSurfaces(sc, [
                new(new Vector3(0f, 0f, 2.5f), Vector3.UnitZ,
                    (x, _) => withColdAndUnbaked && x >= 30 && x < 32 ? DwStone : DwStone with { Flags = GbBaked }),
            ]);
            int count = withColdAndUnbaked ? 11 : 6;
            sc.Lights = new float[count * DeferredRigScene.LightFloats];
            // 1 bright live + 5 dim live (6 live <= 8), plus 5 cold static lights (word 255 = static, no cube).
            WriteRigLight(sc.Lights, 0, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(4f, 4f, 4f), -1f);
            for (int i = 1; i < 6; i++)
                WriteRigLight(sc.Lights, i, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(0.035f, 0.035f, 0.035f), -1f);
            for (int i = 6; i < count; i++)
                WriteRigLight(sc.Lights, i, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(2f, 2f, 2f), 255f);
            return sc;
        }

        if (DwFrame(vk, check, log, MakeBakedFloor(false), "A1 baked baseline") is { } bakedBase
            && DwFrame(vk, check, log, MakeBakedFloor(true), "A1 baked mixed tile") is { } bakedMixed)
        {
            int p16 = (32 * DwW + 16) * 4;
            float diff = MathF.Abs(bakedMixed[p16] - bakedBase[p16]);
            float tol = DwRel * MathF.Max(MathF.Abs(bakedMixed[p16]), MathF.Abs(bakedBase[p16])) + DwAbs;
            check.Expect(bakedMixed[p16] > 0.01f && diff <= tol,
                         FormattableString.Invariant($"A1 baked floor: mixed tile cold statics shifted baked matte pixel (16,32) by {diff:G4} (mixed={bakedMixed[p16]:G6}, pure={bakedBase[p16]:G6})"));
        }
    }

    /// <summary>Bug A2: with <c>CX_CLUSTER_CAP = 128</c> (<c>CX_TILE_CAP = 256</c>), a tile holding 150 lights
    /// must keep and shade lights at indices 128..149 instead of overflowing 4-word bucket bitmasks and dropping them.</summary>
    private static void DeferredTileCap256Regression(VkBackend vk, Checker check, ExtenderLog log)
    {
        string cap128Walk = ShaderSource.Expand(ShaderStages.Source(DeferredLights.ShdCs), "cx_deferred_cs")
            .Replace("$CAP$", "128", StringComparison.Ordinal);

        DeferredRigScene MakeScene(int greenCount, int redCount, bool wave)
        {
            DeferredRigScene sc = DwCamera(new Vector3(0f, 1.5f, 6f), new Vector3(0f, 1.5f, 0f));
            sc.Wave = wave;
            sc.Plain = true;
            sc.WalkOverride = cap128Walk;
            DwSurfaces(sc, [new(new Vector3(0f, 0f, 2.5f), Vector3.UnitZ, (_, _) => DwStone)]);
            int total = greenCount + redCount;
            sc.Lights = new float[total * DeferredRigScene.LightFloats];
            // Matched luma (~0.047 vs ~0.045) so all 150 lights have share ~ 1.0 and pass uRelevance cleanly.
            for (int i = 0; i < greenCount; i++)
                WriteRigLight(sc.Lights, i, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(0f, 0.08f, 0f), -1f);
            for (int i = 0; i < redCount; i++)
                WriteRigLight(sc.Lights, greenCount + i, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(0.15f, 0f, 0f), -1f);
            return sc;
        }

        foreach (bool wave in (ReadOnlySpan<bool>)[false, true])
        {
            string mode = wave ? "wave" : "scalar";
            DeferredRigScene full = MakeScene(128, 22, wave);
            DeferredRigScene redOnly = MakeScene(0, 22, wave);
            if (DwFrame(vk, check, log, full, $"A2 cap128 150 lights ({mode})") is not { } fullPx
                || DwFrame(vk, check, log, redOnly, $"A2 cap128 22 red ({mode})") is not { } redPx)
                continue;
            check.Expect(full.WalkFromContent && redOnly.WalkFromContent,
                         $"A2 ({mode}): CX_CLUSTER_CAP=128 walk override compiled and ran");
            check.Expect(full.Walked.Most == 150u,
                         $"A2 ({mode}): tile kept all 150 lights past bit 127 (walked.most = {full.Walked.Most})");
            int centre = (DwH / 2 * DwW + DwW / 2) * 4;
            float gotR = fullPx[centre], wantR = redPx[centre];
            float tol = DwRel * MathF.Max(MathF.Abs(gotR), MathF.Abs(wantR)) + DwAbs;
            check.Expect(wantR > 0.01f && MathF.Abs(gotR - wantR) <= tol,
                         FormattableString.Invariant($"A2 ({mode}): lights 128..149 contributed R={gotR:G6} against 22-light oracle {wantR:G6}"));
        }
    }

    /// <summary>Bug B1 (producer): <c>CxShPointLight</c> at half resolution (<c>conePad = CX_SH_CONE_SIN</c>) must
    /// keep grazing normal-mapped and vertex-normal-terminator lights that sibling pixels within the bilateral cone
    /// can face, while leaving <c>ndlRaw</c> unshifted for shadow bias and culling deeply backfacing or NaN inputs.</summary>
    private static void DeferredHalfResShadowProducerRegression(VkBackend vk, Checker check, ExtenderLog log)
    {
        string lf = ShaderSource.Get("cx_lightfrag.glsl");
        string shrec = ShaderSource.Get("cx_shrec.glsl");
        string defsh = ShaderSource.Get("cx_defshadow_cs.glsl");
        string wrap = Function(lf, "float CxWrap(");
        string pt = Function(defsh, "bool CxShPointLight(");
        string cone = Declaration(shrec, "const float CX_SH_CONE_SIN");
        check.Expect(wrap.Length > 0 && pt.Length > 0 && cone.Length > 0,
                     "B1 producer: cx_lightfrag declares CxWrap, cx_defshadow_cs CxShPointLight, cx_shrec CX_SH_CONE_SIN");
        if (wrap.Length == 0 || pt.Length == 0 || cone.Length == 0) return;

        string src = Version + "layout(local_size_x = 1) in;\n"
                   + Declaration(lf, "const float CX_SOFTEN") + cone
                   + "const vec3 uFalloff = vec3(1.0, 0.15, 1.0);\n"
                   + "const vec2 uAtten = vec2(1.0, 1.0);\n"
                   + "const vec2 uHot = vec2(0.0, 0.2);\n"
                   + "const float uWrap = 0.0;\n"
                   + "const float uWrapN = 0.0;\n"
                   + "bool cxFragNormal = true;\n"
                   + "vec4 cxSurfFade = vec4(0.0);\n"
                   + wrap + pt + CaseBlocks(9, 2) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         vec3 N = vec3(uIn[b], uIn[b + 1], uIn[b + 2]);
                         float pad = uIn[b + 3] > 0.5 ? CX_SH_CONE_SIN : 0.0;
                         cxSurfFade = vec4(uIn[b + 4], uIn[b + 5], uIn[b + 6], uIn[b + 7]);
                         cxFragNormal = uIn[b + 8] > 0.5;
                         vec3 c; float att, f2, ndlRaw, ndl;
                         bool ok = CxShPointLight(vec4(2.0, 0.0, 0.0, 10.0), vec4(1.0, 1.0, 1.0, 1.0),
                                                  vec3(0.0), N, pad, c, att, f2, ndlRaw, ndl);
                         uOut[o] = ok ? ndl : -1.0;
                         uOut[o + 1] = ok ? ndlRaw : -1.0;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden b1 shadow producer");
        check.Expect(!pipe.IsNull, "B1 producer: stage builds");
        if (pipe.IsNull) return;

        // Light sits at (+2, 0, 0), surface at (0, 0, 0) so L = (1, 0, 0).
        // 0: N = (-0.20, 0, 0.9798), pad=0 (full res) -> ndl == 0, ndlRaw == -0.20
        // 1: N = (-0.20, 0, 0.9798), pad=1 (half res) -> ndl > 0 (kept!), ndlRaw == -0.20 (bias unshifted)
        // 2: N = (-0.70, 0, 0.7141), pad=1 (past cone) -> ndl == 0 (still culled)
        // 3: N = (+0.10, 0, 0.9950), surfFade = (-0.05, 0, 0.9987, 10), pad=0 -> ndl == 0
        // 4: N = (+0.10, 0, 0.9950), surfFade = (-0.05, 0, 0.9987, 10), pad=1 -> ndl > 0 (terminator kept!)
        // 5: N = (NaN, NaN, NaN), pad=1 -> !(ndl > 0) (never 1)
        float[] cases =
        [
            -0.20f, 0f, 0.9797959f, 0f, 0f, 0f, 1f, 0f, 1f,
            -0.20f, 0f, 0.9797959f, 1f, 0f, 0f, 1f, 0f, 1f,
            -0.70f, 0f, 0.7141428f, 1f, 0f, 0f, 1f, 0f, 1f,
             0.10f, 0f, 0.9949874f, 0f, -0.05f, 0f, 0.9987492f, 10f, 1f,
             0.10f, 0f, 0.9949874f, 1f, -0.05f, 0f, 0.9987492f, 10f, 1f,
            float.NaN, float.NaN, float.NaN, 1f, 0f, 0f, 1f, 0f, 1f,
        ];
        float[]? got = RunCases(vk, log, pipe, 6, cases, 12, "golden b1 shadow producer");
        vk.Destroy(pipe);
        check.Expect(got != null, "B1 producer: dispatches and reads back");
        if (got == null) return;
        check.Expect(got[0] == 0f && MathF.Abs(got[1] - (-0.20f)) < 1e-4f,
                     FormattableString.Invariant($"B1 producer full-res grazing: ndl={got[0]:F4}, ndlRaw={got[1]:F4} (expected 0 / -0.20)"));
        check.Expect(got[2] > 0.1f && MathF.Abs(got[3] - (-0.20f)) < 1e-4f,
                     FormattableString.Invariant($"B1 producer half-res grazing: ndl={got[2]:F4} (>0.1), ndlRaw={got[3]:F4} (expected -0.20)"));
        check.Expect(got[4] == 0f,
                     FormattableString.Invariant($"B1 producer past cone (-0.70): ndl={got[4]:F4} (expected 0)"));
        check.Expect(got[6] == 0f,
                     FormattableString.Invariant($"B1 producer full-res surfFade terminator: ndl={got[6]:F4} (expected 0)"));
        check.Expect(got[8] > 0.05f,
                     FormattableString.Invariant($"B1 producer half-res surfFade terminator: ndl={got[8]:F4} (>0.05)"));
        check.Expect(!(got[10] > 0f),
                     FormattableString.Invariant($"B1 producer NaN normal: ndl={got[10]:G6} (must not be > 0)"));
    }

    /// <summary>Bug B1 (consumer): when a half-res primary shadow texel omits a cube slot (empty lane -1) while an
    /// accepted 2x2 neighbour records that slot as shadowed, <c>CxShGather</c> must backfill the slot from the
    /// neighbour rather than leaving the sibling pixel unshadowed (10x brighter at uLocalFloor = 0.1).</summary>
    private static void DeferredHalfResShadowGatherRegression(VkBackend vk, Checker check, ExtenderLog log)
    {
        DeferredRigScene sc = DwCamera(new Vector3(0f, 1.5f, 6f), new Vector3(0f, 1.5f, 0f));
        sc.Plain = true;
        DwSurfaces(sc, [new(new Vector3(0f, 0f, 2.5f), Vector3.UnitZ, (_, _) => DwStone)]);
        sc.Lights = new float[DeferredRigScene.LightFloats];
        WriteRigLight(sc.Lights, 0, new Vector3(0f, 1.5f, 4.0f), 12f, new Vector3(1f, 1f, 1f), 0f);
        sc.Cubes = [new CubeCaster(new Vector3(0f, 1.5f, 4.0f), 12f)];
        // Half-res texels for x < 64 omit slot 0 (-1); half-res texels for x >= 64 record slot 0 shadowed (vis = 0).
        // Pixel (63, 32) belongs to texel (31, 16) (s0 = -1) with +x neighbour (32, 16) (s1 = 0, vis = 0).
        for (int i = 0; i < sc.Pixels.Length; i++)
        {
            ref RigPixel px = ref sc.Pixels[i];
            if (i % DwW < 64)
            {
                px.ShSlots = new Vector4(-1f, -1f, -1f, -1f);
                px.ShVis = Vector4.One;
            }
            else
            {
                px.ShSlots = new Vector4(0f, -1f, -1f, -1f);
                px.ShVis = new Vector4(0f, 1f, 1f, 1f);
            }
        }

        if (DwFrame(vk, check, log, sc, "B1 half-res shadow gather backfill") is not { } got) return;
        int iUnsh = (32 * DwW + 60) * 4, iBorder = (32 * DwW + 63) * 4, iShadow = (32 * DwW + 64) * 4;
        float unshadowed = got[iUnsh];
        float border = got[iBorder];
        float shadowed = got[iShadow];
        check.Expect(unshadowed > shadowed * 4f && shadowed > 0.001f,
                     FormattableString.Invariant($"B1 gather setup: unshadowed (60,32)={unshadowed:F4} is much brighter than shadowed (64,32)={shadowed:F4}"));
        float tol = DwRel * MathF.Max(border, shadowed) + 5e-4f;
        check.Expect(MathF.Abs(border - shadowed) <= tol,
                     FormattableString.Invariant($"B1 gather backfill: pixel (63,32)={border:F4} matches shadowed neighbour (64,32)={shadowed:F4} (unshadowed={unshadowed:F4})"));
    }

    /// <summary>Bug B2: <c>CxFaceNormal</c>, <c>CxTranslucent</c>, and <c>CxSunShadow</c> stay finite on zero/NaN
    /// normals and never return 1.0 (unshadowed/full-bright) from IEEE NaN comparisons.</summary>
    private static void DeferredNanSafetyRegression(VkBackend vk, Checker check, ExtenderLog log)
    {
        string lf = ShaderSource.Get("cx_lightfrag.glsl");
        string ss = ShaderSource.Get("cx_sunshadow.glsl");
        string face = Function(lf, "vec3 CxFaceNormal(");
        string transl = Function(lf, "vec3 CxTranslucent(");
        string sunNdc = Function(ss, "vec3 CxSunNdc(");
        string sunSh = Function(ss, "float CxSunCast(") + "float CxCloudShade(vec3 p) { return 1.0; }\n" + Function(ss, "float CxSunShadow(");
        check.Expect(face.Length > 0 && transl.Length > 0 && sunNdc.Length > 0 && sunSh.Length > 0,
                     "B2 NaN safety: cx_lightfrag and cx_sunshadow declare CxFaceNormal, CxTranslucent, CxSunNdc, CxSunShadow");
        if (face.Length == 0 || transl.Length == 0 || sunNdc.Length == 0 || sunSh.Length == 0) return;

        string src = Version + "layout(local_size_x = 1) in;\n"
                   + "const int uSunCascades = 1;\n"
                   + "const mat4 uSunVp[1] = mat4[1](mat4(1.0));\n"
                   + "const float uSunTexel[1] = float[1](0.01);\n"
                   + "const float uSunRadius[1] = float[1](0.0);\n"
                   + "const vec3 uSunFocus = vec3(0.0);\n"
                   + "const float uSunMedia = 0.0;\n"
                   + Declaration(ss, "const float CX_SUN_BORDER")
                   + Declaration(ss, "const float CX_SUN_FADE_LO")
                   + Declaration(ss, "const float CX_SUN_FADE_HI")
                   + Declaration(ss, "const float CX_SUN_NORMAL_OFFSET")
                   + Declaration(ss, "const float CX_SUN_SLOPE_OFFSET")
                   + Declaration(ss, "const float CX_SUN_SLOPE_MAX")
                   + "float cxTransl = 1.0;\n"
                   + "#define textureSize(s, l) ivec3(1024, 1024, 1)\n"
                   + "float CxSunRadius(int i, vec3 ndc, float slope, vec2 texel) { return 0.0; }\n"
                   + "float CxSunFilter(int i, vec3 ndc, vec3 worldPos, float slope, vec2 texel, float rs) { return 0.25; }\n"
                   + "float CxSunCarry(int i, float rs) { return rs; }\n"
                   + face + transl + sunNdc + sunSh + CaseBlocks(4, 10) + """
                     void main()
                     {
                         float nan = uIn[0];
                         vec3 f0 = CxFaceNormal(vec3(0.0), true);
                         vec3 f1 = CxFaceNormal(vec3(nan), false);
                         vec3 tr = CxTranslucent(vec3(1.0), 1.0, nan);
                         float shNan = CxSunShadow(vec3(0.0), vec3(nan), 1.0, 1.0);
                         float shOk = CxSunShadow(vec3(0.0), vec3(0.0, 0.0, 1.0), 1.0, 1.0);
                         uOut[0] = f0.x; uOut[1] = f0.y; uOut[2] = f0.z;
                         uOut[3] = f1.x; uOut[4] = f1.y; uOut[5] = f1.z;
                         uOut[6] = tr.x; uOut[7] = tr.y;
                         uOut[8] = shNan; uOut[9] = shOk;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden b2 nan safety");
        check.Expect(!pipe.IsNull, "B2 NaN safety: stage builds");
        if (pipe.IsNull) return;
        float[]? got = RunCases(vk, log, pipe, 1, [float.NaN, 0f, 0f, 0f], 10, "golden b2 nan safety");
        vk.Destroy(pipe);
        check.Expect(got != null, "B2 NaN safety: dispatches and reads back");
        if (got == null) return;
        check.Expect(got[0] == 0f && got[1] == 0f && got[2] == 1f,
                     FormattableString.Invariant($"B2 CxFaceNormal(0, true) = ({got[0]:G4}, {got[1]:G4}, {got[2]:G4}), expected (0, 0, 1)"));
        check.Expect(got[3] == 0f && got[4] == 0f && got[5] == -1f,
                     FormattableString.Invariant($"B2 CxFaceNormal(NaN, false) = ({got[3]:G4}, {got[4]:G4}, {got[5]:G4}), expected (0, 0, -1)"));
        check.Expect(got[6] == 0f && got[7] == 0f,
                     FormattableString.Invariant($"B2 CxTranslucent(NaN) = ({got[6]:G4}, {got[7]:G4}), expected (0, 0)"));
        check.Expect(got[8] == 0f && MathF.Abs(got[9] - 0.25f) < 1e-4f,
                     FormattableString.Invariant($"B2 CxSunShadow(NaN) = {got[8]:G4} (expected 0), finite normal = {got[9]:G4} (expected 0.25)"));
    }

    private static void WriteRigLight(float[] lights, int index, Vector3 pos, float radius, Vector3 colour, float word)
    {
        int at = index * DeferredRigScene.LightFloats;
        lights[at] = pos.X; lights[at + 1] = pos.Y; lights[at + 2] = pos.Z; lights[at + 3] = radius;
        lights[at + 4] = colour.X; lights[at + 5] = colour.Y; lights[at + 6] = colour.Z; lights[at + 7] = word;
    }
}
