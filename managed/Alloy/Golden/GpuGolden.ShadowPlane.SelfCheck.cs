using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// #244, #265: a wall lit at a grazing angle does not shadow itself through the wide shadow filters, and a real caster
/// still does. Oracle: geometry. The map the filters read is worked out per texel from a flat wall and an optional plate
/// held off it, so a wall with nothing before it is lit at every point and one behind the plate is dark at every point.
/// A box's face turned from the light stands in the box's own shadow, right up to the edge the light passes.
/// The control switches both corrections off in the libraries' own text: the faults as reported.
/// </summary>
internal static partial class GpuGolden
{
    private static void ShadowPlaneSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string cube = ShaderSource.Get("cx_localshadow.glsl"), sun = ShaderSource.Get("cx_sunshadow.glsl");
        string lib = Declaration(cube, "const float CX_LOCAL_NORMAL_OFFSET") + Declaration(cube, "const float CX_LOCAL_BIAS")
                   + Declaration(cube, "const float CX_LOCAL_SLOPE_OFFSET") + Declaration(cube, "const float CX_LOCAL_SLOPE_MAX")
                   + Declaration(cube, "const float CX_LOCAL_DYN_NEAR") + Declaration(cube, "const float CX_LOCAL_DISC_MIN")
                   + Declaration(cube, "const float CX_LOCAL_DISC_WORLD_MAX") + Declaration(cube, "const int CX_LOCAL_SEARCH")
                   + Declaration(cube, "const int CX_LOCAL_FAST_TAPS") + Declaration(cube, "const int CX_VOGEL_MAX") + Declaration(cube, "const vec2 CX_GOLDEN")
                   + Declaration(cube, "vec3 cxShadowNg")
                   + Function(cube, "int CxSearchTaps(") + Function(cube, "vec2 CxVogelTurn(") + Function(cube, "mat2 CxSpin(")
                   + Function(cube, "float CxCubeDist(") + Function(cube, "float CxDynNear(") + Function(cube, "vec3 CxShadowPlaneN(") + Function(cube, "float CxTapDist(")
                   + Function(cube, "float CxFaceSide(") + Function(cube, "float CxLocalSide(")
                   + Function(cube, "float CxPenumbra(") + Function(cube, "float CxLocalShadowQ(")
                   + Function(cube, "float CxLocalShadowFast(")
                   + Declaration(sun, "const int CX_SUN_SEARCH") + Declaration(sun, "const float CX_SUN_DISC_MIN")
                   + Declaration(sun, "const float CX_SUN_NORMAL_OFFSET") + Declaration(sun, "const float CX_SUN_SLOPE_OFFSET")
                   + "int cxSunState = 0;\nvec3 cxSunNg = vec3(0.0);\n"
                   + Function(sun, "vec3 CxSunNdc(") + Function(sun, "float CxSunTaps(") + Function(sun, "vec2 CxSunPlane(")
                   + Function(sun, "float CxSunPenumbra(") + Function(sun, "float CxSunDisc(") + Function(sun, "float CxSunRadius(")
                   + Function(sun, "float CxSunCarry(") + Function(sun, "float CxSunFilter(")
                   + Declaration(sun, "const float CX_SUN_BORDER") + Declaration(sun, "const float CX_SUN_FADE_LO")
                   + Declaration(sun, "const float CX_SUN_FADE_HI") + Declaration(sun, "const float CX_SUN_SLOPE_MAX")
                   + Function(sun, "float CxSunCast(");
        bool whole = lib.Contains("CxTapDist") && lib.Contains("CxSunPlane");
        // the control's switch, in front of each correction's own stand-down
        foreach ((string from, string to) in new[] { ("if (uLocalMedia > 0.5", "if (gOld || uLocalMedia > 0.5"), ("if (!(nz < 0.0)", "if (gOld || !(nz < 0.0)"),
                                                     ("if (uSunMedia <= 0.5) N *=", "if (!gOld && uSunMedia <= 0.5) N *=") })
        {
            whole &= lib.Contains(from);
            lib = lib.Replace(from, to);
        }
        check.Expect(whole, "shadow plane: the two libraries hold CxTapDist, CxLocalSide, CxSunPlane and the sun's offset, each with its stand-down");
        if (!whole) return;

        PipelineId pipe = vk.CreateCompute(Version + """
            layout(local_size_x = 1) in;
            #define CX_SUN_SOFT 1
            #define samplerCubeArray uint
            #define sampler2DArrayShadow int
            #define sampler2DArray uvec2
            #define texture CxGoldTex
            #define textureSize(s, l) ivec3(1024)
            const uint uLocalShadowRaw = 0u, uLocalDynShadowRaw = 1u;
            const float uLocalShadow = 0.0, uLocalDynShadow = 1.0;
            const int uSunShadow = 0, uSunDynShadow = 1;
            const uvec2 uSunShadowRaw = uvec2(0u), uSunDynShadowRaw = uvec2(1u);
            const int uLocalCubes = 1;
            const float uLocalSoftWorld = 0.0, uLocalMedia = 0.0, uSunMedia = 0.0, uSearchTaps = 0.0;
            const vec3 uLocalPlane = vec3(0.05, 1.0 / 512.0, 0.0);
            const vec4 uLocalLight[1] = vec4[1](vec4(0.0, 0.0, 0.5, 12.0));
            const vec4 uLocalDynNear[1] = vec4[1](vec4(0.0));
            const float uLocalDynPage[1] = float[1](0.0), uLocalFade[1] = float[1](1.0);
            const vec4 uLocalSoft = vec4(4.0, 0.0, 0.0, 1.0);
            vec4 uLocalPcss = vec4(0.0, 0.0, 8.0, 0.0);
            // a 30 m cascade of 1024 texels, its depth spanning the same 30 m
            const float CX_GOLD_HALF = 15.0;
            const float uSunTexel[2] = float[2](30.0 / 1024.0, 120.0 / 1024.0), uSunBias[2] = float[2](0.0002, 0.0002);
            const float uSunDyn[2] = float[2](0.0, 0.0);
            const float uSunPenum = 9.4723;
            mat4 uSunVp[2];
            const int uSunCascades = 1;
            const float uSunRadius[2] = float[2](0.0, 0.0);
            const vec3 uSunFocus = vec3(0.0);
            vec3 uAreaDir = vec3(0.0);
            float CxShadowNoise(vec3 p) { return 0.37; }
            // The plate's height over the wall, 0 = no plate. The cube's wall is z = 0, the sun's is x = 0.
            float gPlate = 0.0;
            // 1 = the maps hold a box instead: x 3..5, z 0.6..1 for the cube; x -2..0, y -5..5, z -5..5 for the sun
            float gBox = 0.0;
            bool gOld = false;
            const float CX_GOLD_N = 0.05, CX_GOLD_F = 12.0;

            // The cube map's stored depth through the texel centre nearest `uv` on the face whose major axis is x.
            float CxGoldCube(ivec2 t)
            {
                vec2 uv = (vec2(t) + 0.5) * (2.0 / 512.0) - 1.0;
                float m = uv.y < 0.0 ? (0.5 - gPlate) / -uv.y : CX_GOLD_F;
                if (gBox > 0.0) m = uv.y * 3.0 > 0.5 || uv.y * 5.0 < 0.1 ? CX_GOLD_F : max(3.0, 0.1 / uv.y);
                return CX_GOLD_F / (CX_GOLD_F - CX_GOLD_N) * (1.0 - CX_GOLD_N / clamp(m, CX_GOLD_N, CX_GOLD_F));
            }
            vec2 CxGoldFace(vec3 d) { return (d.yz / d.x * 0.5 + 0.5) * 512.0; }
            vec4 CxGoldTex(uint map, vec4 d) { return vec4(CxGoldCube(ivec2(floor(CxGoldFace(d.xyz))))); }
            float CxGoldTex(float map, vec4 d, float ref)
            {
                vec2 p = CxGoldFace(d.xyz) - 0.5, f = fract(p);
                ivec2 t = ivec2(floor(p));
                vec4 lit = step(vec4(ref), vec4(CxGoldCube(t), CxGoldCube(t + ivec2(1, 0)), CxGoldCube(t + ivec2(0, 1)), CxGoldCube(t + ivec2(1, 1))));
                return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
            }

            // The cascade's stored depth at a texel's centre: where the sun's ray through it meets the wall or the plate.
            float CxGoldSun(ivec2 t)
            {
                vec2 ndc = (vec2(t) + 0.5) * (2.0 / 1024.0) - 1.0;
                mat3 m = transpose(mat3(uSunVp[0]));
                float s2 = CX_GOLD_HALF * CX_GOLD_HALF;
                vec3 p = (m[0] * ndc.x + m[1] * ndc.y) * s2;
                float z = (gPlate - p.x) / (m[2].x * s2);
                if (gBox > 0.0)
                {
                    vec3 r = m[2] * s2, a = (vec3(-2.0, -5.0, -5.0) - p) / r, b = (vec3(0.0, 5.0, 5.0) - p) / r;
                    vec3 e = min(a, b), f = max(a, b);
                    z = max(e.x, max(e.y, e.z));
                    if (z > min(f.x, min(f.y, f.z))) z = 1.0;
                }
                return clamp(z * 0.5 + 0.5, 0.0, 1.0);
            }
            vec4 CxGoldTex(uvec2 map, vec3 uv) { return vec4(CxGoldSun(ivec2(floor(uv.xy * 1024.0)))); }
            float CxGoldTex(int map, vec4 uv)
            {
                vec2 p = uv.xy * 1024.0 - 0.5, f = fract(p);
                ivec2 t = ivec2(floor(p));
                vec4 lit = step(vec4(uv.w), vec4(CxGoldSun(t), CxGoldSun(t + ivec2(1, 0)), CxGoldSun(t + ivec2(0, 1)), CxGoldSun(t + ivec2(1, 1))));
                return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
            }

            """ + lib + CaseBlocks(3, 8) + """
            void main()
            {
                int o = int(gl_WorkGroupID.x) * CX_GOLD_OUT, c = int(gl_WorkGroupID.x) * CX_GOLD_IN;
                gPlate = uIn[c];
                gOld = uIn[c + 1] > 0.5;
                // read, not written out: a driver that unrolls 64 of these filters runs out of memory
                int steps = int(uIn[c + 2]);
                vec3 s = normalize(vec3(0.2, 0.9, 0.4)), x = normalize(cross(vec3(0.0, 0.0, 1.0), s)), y = cross(s, x);
                mat3 rows = mat3(x, y, -s) * (1.0 / CX_GOLD_HALF);
                uSunVp[0] = mat4(transpose(rows)); uSunVp[1] = uSunVp[0];
                vec3 lo = vec3(1.0), hi = vec3(0.0);
                for (int k = 0; k < steps; k++)
                {
                    // the wall's points at uneven steps, so every phase against the texel grid is met
                    float a = fract(float(k) * 0.618034), b = fract(float(k) * 0.754878);
                    vec3 N = vec3(0.0, 0.0, 1.0), P = vec3(3.0 + 2.0 * a, b, 0.0);
                    cxShadowNg = N;
                    float ndl = dot(N, normalize(uLocalLight[0].xyz - P));
                    uLocalPcss.x = 0.0;
                    vec3 v;
                    v.x = CxLocalShadowFast(0, P, N, ndl, 0.0, 5.0, a, false, CX_LOCAL_FAST_TAPS);
                    uLocalPcss.x = 0.3;
                    v.y = CxLocalShadowQ(0, P, N, ndl, 0.0, 5.0, true);
                    // and at the ceiling radius, which a driver with no raw depth view always takes: the search finds a
                    // disc under the cutoff for a gap as small as the wall's own, so only this one shows the fault
                    uLocalPcss.x = 0.0;
                    float wide = CxLocalShadowQ(0, P, N, ndl, 0.0, 5.0, true);
                    vec2 q = vec2(min(v.y, wide), max(v.y, wide));

                    N = vec3(1.0, 0.0, 0.0); P = vec3(0.0, 3.0 * a, 3.0 * b);
                    ndl = dot(N, s);
                    float slope = min(sqrt(1.0 - ndl * ndl) / max(ndl, 0.1), 2.0);
                    cxSunNg = N;
                    cxSunState = 0;
                    vec2 texel = vec2(1.0 / 1024.0);
                    // the widest disc, as a leaf far up the ray asks for, over the wall's own depths
                    v.z = CxSunFilter(0, CxSunNdc(0, P, N, slope), P, slope, texel, 4.0);
                    lo = min(lo, vec3(v.x, q.x, v.z)); hi = max(hi, vec3(v.x, q.y, v.z));
                }
                // the faces turned away: the box's top over the light, and its +x side under a sun from behind it
                gBox = 1.0;
                s = normalize(vec3(-0.1, 0.9, 0.4)); x = normalize(cross(vec3(0.0, 0.0, 1.0), s)); y = cross(s, x);
                uSunVp[0] = mat4(transpose(mat3(x, y, -s) * (1.0 / CX_GOLD_HALF))); uSunVp[1] = uSunVp[0];
                uAreaDir = s;
                vec2 leak = vec2(0.0);
                for (int k = 0; k < steps; k++)
                {
                    float a = fract(float(k) * 0.618034), b = fract(float(k) * 0.754878);
                    vec3 N = vec3(0.0, 0.0, 1.0), P = vec3(3.05 + 0.35 * a, b, 1.0);
                    cxShadowNg = N;
                    leak.x = max(leak.x, CxLocalShadowFast(0, P, N, dot(N, normalize(uLocalLight[0].xyz - P)), 0.0, 5.0, a, false, 0));
                    N = vec3(1.0, 0.0, 0.0); P = vec3(0.0, 4.8 - 0.5 * a, 3.0 * b);
                    cxShadowNg = N;
                    leak.y = max(leak.y, CxSunCast(P, N, 1.0, dot(N, s)));
                }
                uOut[o + 6] = leak.x; uOut[o + 7] = leak.y;
                uOut[o] = lo.x; uOut[o + 1] = lo.y; uOut[o + 2] = lo.z;
                uOut[o + 3] = hi.x; uOut[o + 4] = hi.y; uOut[o + 5] = hi.z;
            }
            """, "golden shadow plane");
        // the wall alone; the wall alone without the corrections; the wall behind a plate 0.25 m off it
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 3, [0f, 0f, 64f, 0f, 1f, 64f, 0.25f, 0f, 64f], 24, "golden shadow plane");
        vk.Destroy(pipe);
        check.Expect(got != null, "shadow plane: the stage was refused (logged above)");
        if (got == null) return;
        log.Info(FormattableString.Invariant(
            $"GpuGolden: shadow plane, darkest lit point: record {got[0]:F3} forward {got[1]:F3} sun {got[2]:F3}; without the plane {got[8]:F3} {got[9]:F3} {got[10]:F3}; brightest behind a plate {got[19]:F3} {got[20]:F3} {got[21]:F3}; brightest on a turned face: light {got[6]:F3} sun {got[7]:F3}, pushed outwards {got[14]:F3} {got[15]:F3}"));
        string[] name = ["a point light's record", "a point light's forward filter", "the sun's disc"];
        for (int i = 0; i < 3; i++)
        {
            check.Expect(got[i] > 0.999f, FormattableString.Invariant($"shadow plane: {name[i]} leaves a bare grazing wall fully lit ({got[i]:F3})"));
            check.Expect(got[8 + i] < 0.95f, FormattableString.Invariant($"shadow plane: {name[i]} without the plane shadows that wall with itself, so this scene shows the fault ({got[8 + i]:F3})"));
            check.Expect(got[19 + i] < 0.001f, FormattableString.Invariant($"shadow plane: {name[i]} keeps a plate's shadow on the wall ({got[19 + i]:F3})"));
        }
        for (int i = 0; i < 2; i++)
        {
            string light = i == 0 ? "a point light" : "the sun";
            check.Expect(got[6 + i] < 0.001f, FormattableString.Invariant($"shadow plane: a box's face turned from {light} is dark up to its edge ({got[6 + i]:F3})"));
            check.Expect(got[14 + i] > 0.05f, FormattableString.Invariant($"shadow plane: pushed outwards that face leaks {light}, so this scene shows the fault ({got[14 + i]:F3})"));
        }
    }
}
