using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Water wave-normal golden: executes the shipped <c>CxWaterNormal</c> from <c>cx_water_fmain.glsl</c> on vertical,
/// tilted, and horizontal planes to verify exact-zero <c>N.z</c> stays finite and stencil offsets sample the same
/// shifted wave coordinates as the centre tap.
/// </summary>
internal static partial class GpuGolden
{
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct WaterNormalCase(float Nx, float Ny, float Nz, float NoiseMode, float ArealVariation);

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct WaterNormalOut(float X, float Y, float Z);

    private static void WaterNormalSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string waterMain = ShaderSource.Get("cx_water_fmain.glsl");
        string sqr = Function(waterMain, "float CxSqr(");
        string sampleNoise = Function(waterMain, "float CxMainWaveSampleNoise(");
        string mainWave = Function(waterMain, "float CxMainWaveWithNoise(");
        string tail = Function(waterMain, "float CxWavesTail(");
        string normal = Function(waterMain, "vec3 CxWaterNormal(vec3 vPos,");
        bool have = sqr.Length > 0 && sampleNoise.Length > 0 && mainWave.Length > 0 && tail.Length > 0 && normal.Length > 0;
        check.Expect(have, "water normal: cx_water_fmain declares CxSqr, CxMainWaveSampleNoise, CxMainWaveWithNoise, CxWavesTail, and CxWaterNormal");
        if (!have) return;

        string waterFns = (sqr + sampleNoise + mainWave + tail + normal)
            .Replace("texture(uNoise,", "CxGoldenNoise(", StringComparison.Ordinal);

        string src = Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(5, 3)
            + """
              float fTick = 0.0;
              float fAreaWindForce = 1.0;
              vec3 vAreaWindDirection = vec3(1.0, 0.0, 0.0);
              vec3 vAreaWindDirectionDistorted = vec3(1.0, 0.0, 0.0);
              float fMainWaveAmplitude = 0.0;
              float fMainWavePeriod = 0.75;
              float fMainWaveSpeed = 0.65;
              float fMainWaveNoiseModifier = 0.28;
              float fMainWaveNoiseFrequency = 0.1;
              float fMainWaveNoiseDisplacement = 0.75;
              float fArealVariation = 0.0;
              vec3 vSurfaceNormalWorld = vec3(0.0, 0.0, 1.0);
              int gNoiseMode = 0;
              float CxImpWaterRipple(vec3 pos) { return 0.0; }
              vec4 CxGoldenNoise(vec2 uv)
              {
                  if (gNoiseMode == 0) return vec4(0.5, 0.0, 0.0, 1.0);
                  if (gNoiseMode == 1) return vec4(uv.x > 0.3 ? 0.9 : 0.5, 0.0, 0.0, 1.0);
                  return vec4(0.5 + 0.25 * sin(uv.x * 6.2831853 + uv.y * 6.2831853), 0.0, 0.0, 1.0);
              }
              """
            + "\n" + waterFns
            + """
              void main()
              {
                  uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                  uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                  vSurfaceNormalWorld = normalize(vec3(uIn[i], uIn[i + 1u], uIn[i + 2u]));
                  gNoiseMode = int(uIn[i + 3u]);
                  fArealVariation = uIn[i + 4u];
                  vec3 pos = vec3(0.0, 0.0, 1.0);
                  vec3 p0 = pos;
                  float m0 = CxMainWaveWithNoise(p0, 0.0);
                  vec3 n = CxWaterNormal(pos, 0.0, m0, p0, true, 3);
                  uOut[o] = n.x;
                  uOut[o + 1u] = n.y;
                  uOut[o + 2u] = n.z;
              }
              """;

        PipelineId pipe = vk.CreateCompute(src, "golden water normal");
        if (pipe.IsNull) { check.Expect(false, "water normal: compute stage refused"); return; }

        const float InvSqrt2 = 0.70710678f;
        const float TiltedXY = 0.8f, TiltedZ = 0.6f;
        WaterNormalCase[] cases =
        [
            // Flat noise: exact vertical planes (z == 0) must preserve their unit normal instead of producing NaN.
            new(0f, -1f, 0f, 0f, 0f),
            new(0f, 1f, 0f, 0f, 0f),
            new(1f, 0f, 0f, 0f, 0f),
            new(-InvSqrt2, -InvSqrt2, 0f, 0f, 0f),
            // Flat noise: tilted (positive and negative z) and horizontal upward planes.
            new(TiltedXY, 0f, TiltedZ, 0f, 0f),
            new(TiltedXY, 0f, -TiltedZ, 0f, 0f),
            new(0f, -TiltedXY, -TiltedZ, 0f, 0f),
            new(0f, 0f, 1f, 0f, 0f),
            // Step noise with areal-variation shift (+2.5 along +X): all stencil taps sit on the 0.9 plateau -> flat (0,0,1).
            new(0f, 0f, 1f, 1f, 0.5f),
            // Smooth varying noise on a vertical plane (0,-1,0): finite unit normal gently rippled around (0,-1,0).
            new(0f, -1f, 0f, 2f, 0f),
        ];
        ReadOnlySpan<float> input = MemoryMarshal.Cast<WaterNormalCase, float>(cases.AsSpan());
        float[]? raw = RunCases(vk, log, pipe, cases.Length, input, cases.Length * 3, "golden water normal");
        vk.Destroy(pipe);
        check.Expect(raw != null, "water normal: the stage was refused (logged above)");
        if (raw == null) return;
        ReadOnlySpan<WaterNormalOut> got = MemoryMarshal.Cast<float, WaterNormalOut>(raw.AsSpan());

        bool verticalOk = true;
        for (int c = 0; c < 4; c++)
            verticalOk &= UnitMatches(got[c], cases[c], 1e-4f);
        check.Expect(verticalOk,
            $"water normal: exact vertical planes stay finite and match surface normal (got ({got[0].X:F3},{got[0].Y:F3},{got[0].Z:F3}) for (0,-1,0))");

        bool tiltedOk = true;
        for (int c = 4; c < 8; c++)
            tiltedOk &= UnitMatches(got[c], cases[c], 1e-4f);
        check.Expect(tiltedOk, "water normal: tilted and horizontal planes preserve their unit normal on flat noise");

        WaterNormalOut s = got[8];
        bool stencilOk = UnitMatches(s, cases[8], 1e-4f);
        check.Expect(stencilOk,
            $"water normal: stencil taps share the shifted coordinate field with the centre tap (got ({s.X:F4},{s.Y:F4},{s.Z:F4}))");

        WaterNormalOut r = got[9];
        float rLen = MathF.Sqrt(r.X * r.X + r.Y * r.Y + r.Z * r.Z);
        bool rippledOk = float.IsFinite(rLen) && MathF.Abs(rLen - 1f) < 1e-3f
                      && -r.Y > 0.9f && (MathF.Abs(r.X) > 1e-4f || MathF.Abs(r.Z) > 1e-4f);
        check.Expect(rippledOk,
            $"water normal: vertical plane receives finite ripple perturbation around (0,-1,0) (got ({r.X:F4},{r.Y:F4},{r.Z:F4}))");
        log.Info($"GpuGolden: water normal, vertical ({got[0].X:F3}, {got[0].Y:F3}, {got[0].Z:F3}), stencil ({s.X:F3}, {s.Y:F3}, {s.Z:F3}), rippled ({r.X:F4}, {r.Y:F4}, {r.Z:F4})");

        static bool UnitMatches(WaterNormalOut o, WaterNormalCase e, float tol)
        {
            if (!float.IsFinite(o.X) || !float.IsFinite(o.Y) || !float.IsFinite(o.Z)) return false;
            float len = MathF.Sqrt(o.X * o.X + o.Y * o.Y + o.Z * o.Z);
            float dot = o.X * e.Nx + o.Y * e.Ny + o.Z * e.Nz;
            return MathF.Abs(len - 1f) < tol && dot > 1f - tol;
        }
    }
}
