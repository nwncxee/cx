using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// A character closer to a lamp than the lamp's own model reaches casts a whole shadow. Oracle: geometry. The two maps are
/// worked out per texel from a floor 1.5 m under a light, a bowl 0.5 m under it that belongs to the lamp, and a plate that
/// moves; each map holds only what stands past the near plane it was baked with. A point behind the plate is dark and one
/// beside it is lit, whichever filter reads the maps. The controls bake or read the plate's map by the still cube's near
/// plane, which is the fault as reported.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One scene: the plate's distance from the light, the near plane its map was baked with and the published one,
    /// the receiver's distance, and how many points of it are read.</summary>
    private readonly record struct NearMoverCase(float Plate, float Baked, float Published, float Receiver, float Points);

    /// <summary>The brightest point behind the plate and the darkest beside it: the record, the forward filter, the movers' own read.</summary>
    private readonly record struct NearMoverSeen(Vector3 Behind, Vector3 Beside);

    private static void NearMoverSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string cube = ShaderSource.Get("cx_localshadow.glsl");
        string lib = Declaration(cube, "const float CX_LOCAL_NORMAL_OFFSET") + Declaration(cube, "const float CX_LOCAL_BIAS")
                   + Declaration(cube, "const float CX_LOCAL_SLOPE_OFFSET") + Declaration(cube, "const float CX_LOCAL_SLOPE_MAX")
                   + Declaration(cube, "const float CX_LOCAL_DYN_NEAR") + Declaration(cube, "const float CX_LOCAL_DISC_MIN")
                   + Declaration(cube, "const float CX_LOCAL_DISC_WORLD_MAX") + Declaration(cube, "const int CX_LOCAL_SEARCH")
                   + Declaration(cube, "const int CX_LOCAL_FAST_TAPS") + Declaration(cube, "const int CX_VOGEL_MAX") + Declaration(cube, "const vec2 CX_GOLDEN")
                   + Declaration(cube, "vec3 cxShadowNg")
                   + Function(cube, "int CxSearchTaps(") + Function(cube, "vec2 CxVogelTurn(") + Function(cube, "mat2 CxSpin(")
                   + Function(cube, "float CxCubeDist(") + Function(cube, "float CxDynNear(") + Function(cube, "vec3 CxShadowPlaneN(")
                   + Function(cube, "float CxTapDist(") + Function(cube, "float CxFaceSide(") + Function(cube, "float CxLocalSide(")
                   + Function(cube, "float CxPenumbra(") + Function(cube, "float CxLocalShadowQ(")
                   + Function(cube, "float CxLocalShadowFast(") + Function(cube, "float CxMoverVisQ(");

        PipelineId pipe = vk.CreateCompute(Version + """
            layout(local_size_x = 1) in;
            #define samplerCubeArray uint
            #define texture CxGoldTex
            #define textureSize(s, l) ivec3(256)
            const uint uLocalShadowRaw = 0u, uLocalDynShadowRaw = 1u;
            const float uLocalShadow = 0.0, uLocalDynShadow = 1.0;
            const int uLocalCubes = 1;
            const float uLocalSoftWorld = 0.0, uLocalMedia = 0.0, uSearchTaps = 0.0;
            const vec3 uLocalPlane = vec3(1.0, 1.0 / 512.0, 0.0);
            const vec4 uLocalLight[1] = vec4[1](vec4(0.0, 0.0, 1.5, 12.0));
            const float uLocalDynPage[1] = float[1](1.0), uLocalFade[1] = float[1](1.0);
            vec4 uLocalDynNear[1];
            const vec4 uLocalSoft = vec4(4.0, 1.0, 0.0, 1.0);
            const vec4 uLocalPcss = vec4(0.3, 0.0, 8.0, 0.0);
            float CxShadowNoise(vec3 p) { return 0.37; }
            const float CX_GOLD_F = 12.0, CX_GOLD_FLOOR = 1.5, CX_GOLD_BOWL = 0.5, CX_GOLD_HALF = 0.3;
            // the plate's distance under the light, and the near plane its map was baked with
            float gPlate, gNear;

            // The stored depth through a texel's centre on the face that looks down: the nearest thing past the near plane.
            float CxGoldCube(bool dyn, ivec2 t)
            {
                vec2 uv = abs((vec2(t) + 0.5) * (dyn ? 2.0 / 256.0 : 2.0 / 512.0) - 1.0);
                float n = dyn ? gNear : uLocalPlane.x, m = dyn ? CX_GOLD_F : CX_GOLD_FLOOR;
                float at = dyn ? gPlate : CX_GOLD_BOWL;
                if (at >= n && max(uv.x, uv.y) * at < CX_GOLD_HALF) m = at;
                return CX_GOLD_F / (CX_GOLD_F - n) * (1.0 - n / m);
            }
            vec2 CxGoldFace(vec3 d, bool dyn) { return (d.xy / -d.z * 0.5 + 0.5) * (dyn ? 256.0 : 512.0); }
            vec4 CxGoldTex(uint map, vec4 d) { return vec4(CxGoldCube(map == 1u, ivec2(floor(CxGoldFace(d.xyz, map == 1u))))); }
            float CxGoldTex(float map, vec4 d, float ref)
            {
                bool dyn = map > 0.5;
                vec2 p = CxGoldFace(d.xyz, dyn) - 0.5, f = fract(p);
                ivec2 t = ivec2(floor(p));
                vec4 lit = step(vec4(ref), vec4(CxGoldCube(dyn, t), CxGoldCube(dyn, t + ivec2(1, 0)), CxGoldCube(dyn, t + ivec2(0, 1)), CxGoldCube(dyn, t + ivec2(1, 1))));
                return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
            }

            """ + lib + CaseBlocks(5, 6) + """
            void main()
            {
                int o = int(gl_WorkGroupID.x) * CX_GOLD_OUT, c = int(gl_WorkGroupID.x) * CX_GOLD_IN;
                gPlate = uIn[c]; gNear = uIn[c + 1];
                uLocalDynNear[0] = vec4(uIn[c + 2]);
                float under = uIn[c + 3];   // the receiver's distance under the light
                int steps = int(uIn[c + 4]);
                float edge = CX_GOLD_HALF * under / gPlate;
                vec3 N = vec3(0.0, 0.0, 1.0), hi = vec3(0.0), lo = vec3(1.0);
                cxShadowNg = N;
                for (int k = 0; k < steps; k++)
                {
                    float a = fract(float(k) * 0.618034), b = fract(float(k) * 0.754878) - 0.5;
                    for (int side = 0; side < 2; side++)
                    {
                        vec3 P = vec3(edge * (side == 0 ? a - 0.5 : 1.5 + 0.3 * a), edge * b, 1.5 - under);
                        float ndl = dot(N, normalize(uLocalLight[0].xyz - P));
                        vec3 v = vec3(CxLocalShadowFast(0, P, N, ndl, 0.0, 5.0, a, true, CX_LOCAL_FAST_TAPS),
                                      CxLocalShadowQ(0, P, N, ndl, 0.0, 5.0, true), CxMoverVisQ(0, P, N, ndl, true));
                        if (side == 0) hi = max(hi, v); else lo = min(lo, v);
                    }
                }
                uOut[o] = hi.x; uOut[o + 1] = hi.y; uOut[o + 2] = hi.z;
                uOut[o + 3] = lo.x; uOut[o + 4] = lo.y; uOut[o + 5] = lo.z;
            }
            """, "golden near mover");
        (string What, bool Dark)[] scenes =
        [
            ("a plate 0.6 m from a standing lamp, on the floor", true),
            ("the same plate, on a table 0.8 m from the lamp", true),
            ("a plate 1.1 m from a standing lamp, on the floor", true),
            ("a plate 1.1 m from a carried light, whose page has the still cube's near plane", true),
            ("control: the near plate in a map baked from 1 m on", false),
            ("control: a map baked from 0.3 m on, read as the still cube is", false),
        ];
        NearMoverCase[] cases =
        [
            new(0.6f, 0.3f, 0.3f, 1.5f, 48f), new(0.6f, 0.3f, 0.3f, 0.8f, 48f), new(1.1f, 0.3f, 0.3f, 1.5f, 48f),
            new(1.1f, 1f, 1f, 1.5f, 48f), new(0.6f, 1f, 1f, 1.5f, 48f), new(0.6f, 0.3f, 0f, 1.5f, 48f),
        ];
        float[]? got = pipe.IsNull ? null
                     : RunCases(vk, log, pipe, cases.Length, MemoryMarshal.Cast<NearMoverCase, float>(cases), cases.Length * 6, "golden near mover");
        vk.Destroy(pipe);
        check.Expect(got != null, "near mover: the stage was refused (logged above)");
        if (got == null) return;
        ReadOnlySpan<NearMoverSeen> seen = MemoryMarshal.Cast<float, NearMoverSeen>(got);
        for (int i = 0; i < scenes.Length; i++)
        {
            (string what, bool dark) = scenes[i];
            Vector3 behind = seen[i].Behind, beside = seen[i].Beside;
            string read = FormattableString.Invariant($"(record, forward filter, movers' own read: behind the plate {behind.X:F3} {behind.Y:F3} {behind.Z:F3}, beside it {beside.X:F3} {beside.Y:F3} {beside.Z:F3})");
            log.Info($"GpuGolden: near mover, {what} {read}");
            if (dark)
                check.Expect(Vector3.Max(behind, new Vector3(0.001f)) == new Vector3(0.001f) && Vector3.Min(beside, new Vector3(0.999f)) == new Vector3(0.999f),
                             $"near mover: {what}: dark behind the plate and lit beside it {read}");
            else
                check.Expect(Vector3.Min(behind, new Vector3(0.999f)) == new Vector3(0.999f), $"near mover: {what}: lit behind the plate, so this scene shows the fault {read}");
        }
    }
}
