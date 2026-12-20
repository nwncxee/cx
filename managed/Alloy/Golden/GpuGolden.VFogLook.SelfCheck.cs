using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Volumetric fog rework golden: verifies <c>CxVfLampTint</c>, <c>CxVfStep</c>, <c>CxVfBank</c>, <c>CxVfTopFor</c>,
/// <c>CxVfVeilTop</c>, <c>CxVfAerial</c>, <c>CxVfWall</c>, <c>CxVfProx</c>, and <c>CxVfLampSegAvg</c> from the shipped
/// GLSL against independent hand-worked oracles (white/negative preservation, anti-olive amber shift with conserved
/// luminance, wall-decoupled radiance integration without zero-sigma NaN, a ground-anchored bank that thins
/// exponentially and grows with the fog's distance, the bounded aerial layer above it, camera-side wall masking, and
/// exact closed-form segment-averaged distant lamp scatter without Z-jitter strobing).
/// </summary>
internal static partial class GpuGolden
{
    private static void VFogLookSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string vfogCs = ShaderSource.Get("cx_vfog_cs.glsl");
        string vfogSum = ShaderSource.Get("cx_vfogsum_cs.glsl");
        string vfogMed = ShaderSource.Get("cx_vfogmed.glsl");

        string tintFn = Function(vfogCs, "vec3 CxVfLampTint(");
        string atanFn = Function(vfogCs, "float CxVfAtanDiff(");
        string segFn = Function(vfogCs, "float CxVfLampSegAvg(");
        string stepFn = Function(vfogSum, "void CxVfStep(");
        string bankFn = Function(vfogMed, "float CxVfBank(");
        string cullCs = ShaderSource.Get("cx_cull_c.glsl");
        string cullFn = Function(cullCs, "float CxCullBankDepth(") + Function(cullCs, "float CxCullBank(");
        string veilFn = Function(vfogMed, "float CxVfVeilTop(");
        string aerialFn = Function(vfogMed, "float CxVfAerial(");
        string consts = Declaration(vfogMed, "const float CX_VF_AERIAL_MAX") + Declaration(vfogMed, "const float CX_VF_AERIAL_TAIL");
        string wallFn = Function(vfogMed, "float CxVfWall(");
        string proxFn = Function(vfogMed, "float CxVfProx(");
        bool have = tintFn.Length > 0 && atanFn.Length > 0 && segFn.Length > 0
                 && stepFn.Length > 0 && bankFn.Length > 0 && cullFn.Length > 0 && veilFn.Length > 0 && aerialFn.Length > 0
                 && wallFn.Length > 0 && proxFn.Length > 0;
        check.Expect(have, "vfog look: cx_vfog_cs, cx_vfogsum_cs and cx_vfogmed declare CxVfLampTint, CxVfAtanDiff, CxVfLampSegAvg, CxVfStep, CxVfBank, CxVfVeilTop, CxVfAerial, CxVfWall and CxVfProx, and cx_cull_c CxCullBank");
        if (!have) return;

        check.Expect(vfogCs.Contains("CxListN(cl)", StringComparison.Ordinal)
                  && vfogCs.Contains("CxLightFarFade(", StringComparison.Ordinal)
                  && vfogCs.Contains("CxVfLampSegAvg(", StringComparison.Ordinal)
                  && vfogCs.Contains("cxClusterXY = cuv * vec2(uGrid.xy);", StringComparison.Ordinal),
            "vfog look: cx_vfog_cs integrates distant lamps analytically on the unjittered froxel segment, walks CxListN, and applies CxLightFarFade");

        string src = Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(6, 4)
            + "const vec3 uVfOrigin = vec3(0.0, 0.0, 10.0);\n"
            + "const vec4 uVfBank = vec4(3.75, 4.5, 15.0, 15.0);\n"
            + "const vec4 uFogBank = vec4(37.5, 22.5, 3.75, 4.5);\n"
            + "const float uVfAerial = 0.5;\n"
            + "const vec3 uVfZ = vec3(1.0, 100.0, 4.605);\n"
            + "const vec4 uVfMed = vec4(0.0, 0.2, 15.0, 60.0);\n"
            + consts + tintFn + atanFn + segFn + stepFn + bankFn + cullFn + veilFn + wallFn + aerialFn + proxFn
            + """
              void main()
              {
                  uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                  uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                  vec3 v = vec3(uIn[i], uIn[i + 1u], uIn[i + 2u]);
                  float p0 = uIn[i + 3u], p1 = uIn[i + 4u], mode = uIn[i + 5u];
                  if (mode < -1.5)
                  {
                      uOut[o] = CxVfAerial(v, normalize(vec3(p0, p1, 0.0)));
                      uOut[o + 1u] = 0.0;
                      uOut[o + 2u] = 0.0;
                      uOut[o + 3u] = 0.0;
                  }
                  else if (mode < -0.5)
                  {
                      uOut[o] = CxVfWall(v, normalize(vec3(p0, p1, 0.0)));
                      uOut[o + 1u] = 0.0;
                      uOut[o + 2u] = 0.0;
                      uOut[o + 3u] = 0.0;
                  }
                  else if (mode < 0.5)
                  {
                      vec3 res = CxVfLampTint(v, p0, p1);
                      uOut[o] = res.r;
                      uOut[o + 1u] = res.g;
                      uOut[o + 2u] = res.b;
                      uOut[o + 3u] = dot(res, vec3(0.2126, 0.7152, 0.0722));
                  }
                  else if (mode < 1.5)
                  {
                      vec3 s = vec3(0.0);
                      float t = 1.0;
                      CxVfStep(s, t, v, p0, p1);
                      uOut[o] = s.r;
                      uOut[o + 1u] = s.g;
                      uOut[o + 2u] = s.b;
                      uOut[o + 3u] = t;
                  }
                  else if (mode < 2.5)
                  {
                      uOut[o] = CxVfBank(vec3(0.0, 0.0, p0));
                      uOut[o + 1u] = CxCullBank(p0 - 10.0, p1);
                      uOut[o + 2u] = CxVfVeilTop(vec3(0.0, 0.0, p0));
                      uOut[o + 3u] = 0.0;
                  }
                  else if (mode < 3.5)
                  {
                      uOut[o] = CxVfProx(vec3(v.x, 0.0, 10.0), p0, p1);
                      uOut[o + 1u] = 0.0;
                      uOut[o + 2u] = 0.0;
                      uOut[o + 3u] = 0.0;
                  }
                  else
                  {
                      // v = (dPerp2, cellR2, u0), p0 = u1, p1 = rr, mode = 4 + haloR (4.0 => haloR 0 ambient)
                      float haloR = mode - 4.0;
                      uOut[o] = CxVfLampSegAvg(v.x, v.y, v.z, p0, max(p0 - v.z, 1e-4), p1, 0.41, 136.33, haloR);
                      uOut[o + 1u] = 0.0;
                      uOut[o + 2u] = 0.0;
                      uOut[o + 3u] = 0.0;
                  }
              }
              """;

        PipelineId pipe = vk.CreateCompute(src, "golden vfog look");
        if (pipe.IsNull) { check.Expect(false, "vfog look: compute stage refused"); return; }

        const int Cases = 26;
        float[] input =
        [
            // 0: neutral white -> identity
            1f, 1f, 1f, 2f, 3.5f, 0f,
            // 1: negative darkness light -> untouched
            -1f, -1f, -1f, 2f, 3.5f, 0f,
            // 2: low-blue dim yellow -> anti-olive amber shift, luminance conserved
            1f, 0.793f, 0.047f, 0.5f, 3.5f, 0f,
            // 3: pure orange -> hue order preserved, luminance conserved
            1f, 0.27f, 0.015f, 1f, 3.5f, 0f,
            // 4: cool blue -> hue order preserved, luminance conserved
            0.2f, 0.5f, 1f, 1f, 3.5f, 0f,
            // 5: CxVfStep zero sigma -> s = scatter * dl, t = 1
            0.05f, 0.03f, 0.02f, 0f, 4f, 1f,
            // 6: CxVfStep dense wall (sigma = 0.25 /m, dl = 4 m), fixed lamp scatter -> strictly less than clear air
            0.05f, 0.03f, 0.02f, 0.25f, 4f, 1f,
            // 7: CxVfStep atmospheric wall scatter (0.4,0.5,0.6) * 0.25 -> (0.4,0.5,0.6) * (1 - exp(-1))
            0.1f, 0.125f, 0.15f, 0.25f, 4f, 1f,
            // 8: ground Z (10 m == uVfOrigin.z), eye 2 m up -> bank 1, the cull's share 1 (a ray inside the floor), veil 1
            1f, 0f, 0f, 10f, 2f, 2f,
            // 9: 8.25 m above origin (3.75 m floor + one 4.5 m scale), eye 2 m up -> bank 1/e, the cull's share the
            //    top's own 1/e (the ray climbs), veil 1 - smoothstep(5.25, 17.25, 8.25) = 0.84375
            1f, 0f, 0f, 18.25f, 2f, 2f,
            // 10: CxVfProx near player (2 m from origin, 6 m from eye) -> 0 (dispersed)
            2f, 0f, 0f, 6f, 0.55f, 3f,
            // 11: CxVfProx midground (25 m from origin, 25 m from eye) -> 1 (full)
            25f, 0f, 0f, 25f, 0.55f, 3f,
            // 12: CxVfLampSegAvg distant 6m lamp across 5m slice (dPerp=0.3, cellR=0.5, u=[-2,3], haloR=3.5) -> 0.184313
            0.09f, 0.25f, -2f, 3f, 36f, 7.5f,
            // 13: CxVfLampSegAvg ambient light haloR=0 (dPerp2=0.5, cellR2=0.1, u=[-2,4], R=10) -> 0.311532
            0.5f, 0.1f, -2f, 4f, 100f, 4.0f,
            // 14: CxVfLampSegAvg repeated pole p==q (rr=4076 -> atx*rr/aty=12.25==3.5^2, u=[-3,3]) -> 1.48373
            1f, 0.04f, -3f, 3f, 4076f, 7.5f,
            // 15: CxVfLampSegAvg large cellR > R stays finite and positive (dPerp2=0.1, cellR2=4, u=[-0.5,0.5], rr=1) -> 0.001069
            0.1f, 4f, -0.5f, 0.5f, 1f, 7.5f,
            // 16: CxVfWall camera-side point (y=-30, origin y=0, ray +y) -> 0 even past uVfMed.z (15 m)
            0f, -30f, 10f, 0f, 1f, -1f,
            // 17: CxVfWall outward mid-ramp (y=+37.5, midpoint of 15..60, ray +y) -> 0.5 * 0.2 = 0.1
            0f, 37.5f, 10f, 0f, 1f, -1f,
            // 18: CxVfWall outward at end (y=+60, ray +y) -> full 0.2
            0f, 60f, 10f, 0f, 1f, -1f,
            // 19: 18 m above origin, eye 30 m up -> bank exp(-14.25 / 4.5) = 0.042144, veil 0, the cull's share the
            //     mean from 18 to 30 m: 4.5 * (0.042144 - exp(-26.25 / 4.5)) / 12 = 0.014706
            1f, 0f, 0f, 28f, 30f, 2f,
            // 20: ground Z, eye 12.75 m up -> the mean from 0 to 12.75 m: (3.75 + 4.5 * (1 - exp(-2))) / 12.75 = 0.599293
            1f, 0f, 0f, 10f, 12.75f, 2f,
            // 21: CxVfAerial mid-ramp at ground (y=+37.5, ray +y) -> 0.5 * 0.17 * 0.2 * 0.5 = 0.0085
            0f, 37.5f, 10f, 0f, 1f, -2f,
            // 22: CxVfAerial at the fog end, 36 m up (r = hypot(48, 36) = 60) -> 0.017 * exp(-36 / 15) = 0.0015422
            0f, 48f, 46f, 0f, 1f, -2f,
            // 23: CxVfAerial halfway down its tail (y=+71.25 of 60..82.5) -> 0.0085
            0f, 71.25f, 10f, 0f, 1f, -2f,
            // 24: CxVfAerial past its tail (y=+90) -> 0
            0f, 90f, 10f, 0f, 1f, -2f,
            // 25: CxVfAerial camera-side point (y=-37.5, ray +y) -> 0
            0f, -37.5f, 10f, 0f, 1f, -2f,
        ];
        float[]? got = RunCases(vk, log, pipe, Cases, input, Cases * 4, "golden vfog look");
        vk.Destroy(pipe);
        check.Expect(got != null, "vfog look: the stage was refused (logged above)");
        if (got == null) return;

        bool whiteOk = MathF.Abs(got[0] - 1f) < 1e-5f && MathF.Abs(got[1] - 1f) < 1e-5f && MathF.Abs(got[2] - 1f) < 1e-5f;
        check.Expect(whiteOk, $"vfog look: white light stays exact identity ({got[0]:F4}, {got[1]:F4}, {got[2]:F4})");

        bool negOk = MathF.Abs(got[4] + 1f) < 1e-5f && MathF.Abs(got[5] + 1f) < 1e-5f && MathF.Abs(got[6] + 1f) < 1e-5f;
        check.Expect(negOk, $"vfog look: negative light stays untouched ({got[4]:F4}, {got[5]:F4}, {got[6]:F4})");

        float yr = got[8], yg = got[9], yb = got[10], ylum = got[11];
        bool yellowOk = yg / yr < 0.72f && yb > 0.06f && MathF.Abs(ylum - 0.783147f) < 1e-3f;
        check.Expect(yellowOk, $"vfog look: low-blue yellow warms away from olive (g/r {yg / yr:F3}, b {yb:F3}, lum {ylum:F4})");

        bool orangeOk = got[12] > got[13] && got[13] > got[14] && MathF.Abs(got[15] - 0.406787f) < 1e-3f;
        check.Expect(orangeOk, $"vfog look: orange stays orange with conserved lum ({got[12]:F3},{got[13]:F3},{got[14]:F3} lum {got[15]:F4})");

        bool blueOk = got[18] > got[17] && got[17] > got[16] && MathF.Abs(got[19] - 0.47232f) < 1e-3f;
        check.Expect(blueOk, $"vfog look: blue stays blue with conserved lum ({got[16]:F3},{got[17]:F3},{got[18]:F3} lum {got[19]:F4})");

        bool zeroSigOk = MathF.Abs(got[20] - 0.20f) < 1e-5f && MathF.Abs(got[21] - 0.12f) < 1e-5f
                      && MathF.Abs(got[22] - 0.08f) < 1e-5f && MathF.Abs(got[23] - 1f) < 1e-5f;
        check.Expect(zeroSigOk, $"vfog look: zero-sigma step integrates scatter*dl without NaN ({got[20]:F4},{got[21]:F4},{got[22]:F4} t={got[23]:F4})");

        bool wallLampOk = got[24] < got[20] && MathF.Abs(got[24] - 0.126424f) < 1e-4f && MathF.Abs(got[27] - 0.367879f) < 1e-4f;
        check.Expect(wallLampOk, $"vfog look: dense wall does not amplify fixed lamp scatter ({got[24]:F4} < {got[20]:F4})");

        bool wallAtmoOk = MathF.Abs(got[28] - 0.252848f) < 1e-4f && MathF.Abs(got[29] - 0.316060f) < 1e-4f
                       && MathF.Abs(got[30] - 0.379272f) < 1e-4f && MathF.Abs(got[31] - 0.367879f) < 1e-4f;
        check.Expect(wallAtmoOk, $"vfog look: atmospheric wall scatter converges to atmo*(1-exp(-tau)) ({got[28]:F4},{got[29]:F4},{got[30]:F4})");

        bool bankOk = MathF.Abs(got[32] - 1f) < 1e-5f && MathF.Abs(got[36] - 0.367879f) < 1e-4f && MathF.Abs(got[76] - 0.042144f) < 1e-4f;
        check.Expect(bankOk, $"vfog look: the bank is whole at the ground and thins by e every 0.3 of its height, with no lid ({got[32]:F4}, {got[36]:F4}, {got[76]:F4})");
        bool cullOk = MathF.Abs(got[33] - 1f) < 1e-5f && MathF.Abs(got[37] - 0.367879f) < 1e-4f
                   && MathF.Abs(got[77] - 0.014706f) < 1e-4f && MathF.Abs(got[81] - 0.599293f) < 1e-4f;
        check.Expect(cullOk, $"vfog look: the fog cull takes a climbing ray at its top's share of the bank and a falling one at the mean along it ({got[33]:F4}, {got[37]:F4}, {got[77]:F5}, {got[81]:F4})");
        bool veilOk = MathF.Abs(got[34] - 1f) < 1e-5f && MathF.Abs(got[38] - 0.84375f) < 1e-4f && MathF.Abs(got[78]) < 1e-5f;
        check.Expect(veilOk, $"vfog look: the rain veil keeps its own top across vfog.top ({got[34]:F4}, {got[38]:F4}, {got[78]:F4})");
        bool aerialOk = MathF.Abs(got[84] - 0.0085f) < 2e-5f && MathF.Abs(got[88] - 0.0015422f) < 2e-5f
                     && MathF.Abs(got[92] - 0.0085f) < 2e-5f && MathF.Abs(got[96]) < 1e-6f && MathF.Abs(got[100]) < 1e-6f;
        check.Expect(aerialOk, $"vfog look: the aerial layer rises with the ramp, thins a bank height at a time, ends past the fog end and masks the camera side ({got[84]:F5}, {got[88]:F5}, {got[92]:F5}, {got[96]:F5}, {got[100]:F5})");

        bool proxOk = MathF.Abs(got[40]) < 1e-5f && MathF.Abs(got[44] - 1f) < 1e-5f;
        check.Expect(proxOk, $"vfog look: near-player proximity disperses ({got[40]:F2}), midground keeps full ({got[44]:F2})");

        bool segFarOk = MathF.Abs(got[48] - 0.184313f) < 1e-4f;
        bool segAmbOk = MathF.Abs(got[52] - 0.311532f) < 1e-4f;
        bool segPoleOk = MathF.Abs(got[56] - 1.48373f) < 2e-3f;
        bool segCellOk = MathF.Abs(got[60] - 0.001069f) < 1e-4f;
        check.Expect(segFarOk && segAmbOk && segPoleOk && segCellOk,
            $"vfog look: CxVfLampSegAvg matches exact quadrature (far={got[48]:F6}, amb={got[52]:F6}, pole={got[56]:F5}, cellR>R={got[60]:F6})");

        bool wallNearZero = MathF.Abs(got[64]) < 1e-5f;
        bool wallMidHalf = MathF.Abs(got[68] - 0.1f) < 1e-4f;
        bool wallEndFull = MathF.Abs(got[72] - 0.2f) < 1e-4f;
        check.Expect(wallNearZero && wallMidHalf && wallEndFull,
            $"vfog look: CxVfWall masks camera side ({got[64]:F4}) and keeps outward ramp ({got[68]:F4}, {got[72]:F4})");
    }
}
