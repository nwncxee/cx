using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Skin's own light on a head with an ear, from a lamp and from the sun: what reaches round the terminator, and what comes through
/// the ear. Oracle: geometry, and the grey term that it takes the place of. The maps are worked out per texel from a ball of 0.1 m, a
/// plate of a centimetre beside it and, in some scenes, a wall half a metre before both. So the ball's soft side is lit as if nothing
/// shaded it, the plate glows and the back of the ball does not; behind the wall nothing glows. The control looks a turned point up
/// where it is, as the surface's own shadow would be: its soft side is then dark.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One scene: under a lamp (0) or the sun (1), its movers' map in use, where the head is (0 nowhere, 1 in the map of movers,
    /// 2 in the still one), the wall, how far off the lamp is, and the texels across the 4 m of the sun's map.</summary>
    private readonly record struct SkinScene(float Sun, float Page, float Held, float Wall, float Away, float Fine);

    /// <summary>What one scene says: the least and the most of its light that the ball's soft side has, the most red at the back of the
    /// ball, the least red and blue behind the ear, how much further red goes than blue, and the least and the most of the grey term's
    /// light that a colour sends back over a whole ball.</summary>
    private readonly record struct SkinSeen(float Low, float High, float Back, float EarRed, float EarBlue, float Wide, float Least, float Most);

    private static void SkinLightSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string skin = ShaderSource.Get("cx_skin.glsl"), sun = ShaderSource.Get("cx_sunshadow.glsl"), cube = ShaderSource.Get("cx_localshadow.glsl");
        const string Body = "CX_SKIN_BODY * clamp(-ndl, 0.0, 1.0)";
        check.Expect(skin.Contains(Body), "skin light: the step past the body is where the control looks for it");
        string Stage(string skinText) => Version + "layout(local_size_x = 1) in;\n" + Declaration(ShaderSource.Get("cx_gbuf.glsl"), "CX_GB_LAYER_SKIN") + """
            uint cxKind = CX_GB_LAYER_SKIN;
            #define CX_KIND_LIGHT 1
            #define texture CxGoldTex
            #define textureSize(s, l) CxGoldSize(s)
            const float uLocalShadow = 0.0, uLocalDynShadow = 1.0;
            const int uSunShadow = 0, uSunDynShadow = 1, uLocalCubes = 1, uSunCascades = 1;
            const vec3 uLocalPlane = vec3(0.05, 1.0 / 512.0, 0.0), uAreaDir = vec3(-1.0, 0.0, 0.0), uAreaDiffuse = vec3(1.0);
            const vec4 uLocalLight[1] = vec4[1](vec4(0.0, 0.0, 0.0, 12.0)), uLocalDynNear[1] = vec4[1](vec4(0.0));
            const vec4 uLocalPcss = vec4(0.0), uBorderColor = vec4(0.0), uMaterial = vec4(1.0, 0.0, 0.0, 0.0);
            const float uLocalFade[1] = float[1](1.0), uLocalFloor = 0.1, uFullModel = 0.0, uReach = 0.0, uDayDim = 1.0, uSunMedia = 0.0;
            const vec2 uSss = vec2(0.25, 0.7181), uRelevance = vec2(0.0);
            float uSunTexel[1], gFine;
            const float uSunBias[1] = float[1](0.0002);
            ivec3 CxGoldSize(float cube) { return ivec3(256); }
            ivec3 CxGoldSize(int sun) { return ivec3(int(gFine)); }
            // across: y and z over 4 m; along: x over 4 m, the sun being towards less of it
            const mat4 uSunVp[1] = mat4[1](mat4(vec4(0.0, 0.0, 0.5, 0.0), vec4(0.5, 0.0, 0.0, 0.0), vec4(0.0, 0.5, 0.0, 0.0), vec4(0.0, 0.0, -1.0, 1.0)));
            float uLocalDynPage[1], uSunDyn[1];
            vec3 cxKindOwn = vec3(1.0, 0.5, 0.0);
            float cxRecvShadow = 1.0, cxLod = 1.0;
            ivec2 cxWalkSlot = ivec2(0, -1);
            vec2 cxWalkSh = vec2(1.0);
            bool cxWalkAll = false;
            // one white lamp at the origin that never fades
            const vec4 uLights[2] = vec4[2](vec4(0.0, 0.0, 0.0, 12.0), vec4(1.0, 1.0, 1.0, 0.0));
            uint CxCluster(float d) { return 0u; }
            uint CxListLive(uint cl) { return 1u; }
            uint CxListWalk(uint cl) { return 1u; }
            uint CxListIdx(uint cl, uint k) { return k; }
            int CxLightSlot(int w) { return w; }
            bool CxLightIsStatic(int w) { return false; }
            float CxListBrightest(uint cl, vec3 p) { return 1.0; }
            float CxLightImportance(uint li, vec3 p) { return 1.0; }
            float CxLightFarFade(float d, float r, float w) { return 1.0; }
            float CxReachCut(vec3 c) { return 1e30; }
            float CxCloudShade(vec3 p) { return 1.0; }
            float CxLocalShadowQ(int slot, vec3 p, vec3 N, float ndl, float m, float d, bool soft) { return 1.0; }
            bool CxPointLight(vec4 pr, vec3 c0, vec3 p, vec3 N, out vec3 c, out vec3 L, out float att, out float f2, out float ndlRaw, out float ndl)
            {
                c = c0; att = 1.0; f2 = 0.0; L = normalize(pr.xyz - p); ndlRaw = dot(N, L); ndl = max(ndlRaw, 0.0);
                return true;
            }
            const float CX_GOLD_R = 0.1, CX_GOLD_F = 12.0, CX_GOLD_N = 0.05;
            float gHeld, gWall, gAway;

            // The x at which the ray from `o` along `r`, whose own x is 1, first meets what a map holds.
            float CxGoldHit(bool movers, vec3 o, vec3 r)
            {
                float x = CX_GOLD_F;
                if (gHeld == (movers ? 1.0 : 2.0))
                {
                    vec3 e = o + r * (gAway - o.x);
                    if (e.y > 0.11 && e.y < 0.17 && abs(e.z) < 0.03) x = gAway;
                    vec3 b = o - vec3(gAway, 0.0, 0.0);
                    float a = dot(r, r), h = dot(b, r), q = h * h - a * (dot(b, b) - CX_GOLD_R * CX_GOLD_R);
                    if (q > 0.0) x = min(x, o.x + (-h - sqrt(q)) / a);
                }
                return !movers && gWall > 0.5 ? min(x, gAway - 0.5) : x;
            }
            float CxGoldCube(bool movers, ivec2 t, float size)
            {
                vec2 uv = (vec2(t) + 0.5) * (2.0 / size) - 1.0;
                return CX_GOLD_F / (CX_GOLD_F - CX_GOLD_N) * (1.0 - CX_GOLD_N / CxGoldHit(movers, vec3(0.0), vec3(1.0, uv)));
            }
            float CxGoldTex(float map, vec4 d, float ref)
            {
                bool movers = map > 0.5;
                float size = movers ? 256.0 : 512.0;
                vec2 p = (d.yz / d.x * 0.5 + 0.5) * size - 0.5, f = fract(p);
                ivec2 t = ivec2(floor(p));
                vec4 lit = step(vec4(ref), vec4(CxGoldCube(movers, t, size), CxGoldCube(movers, t + ivec2(1, 0), size),
                                                CxGoldCube(movers, t + ivec2(0, 1), size), CxGoldCube(movers, t + ivec2(1, 1), size)));
                return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
            }
            float CxGoldSun(bool movers, ivec2 t)
            {
                vec2 yz = ((vec2(t) + 0.5) * (2.0 / gFine) - 1.0) * 2.0;
                return clamp(CxGoldHit(movers, vec3(0.0, yz), vec3(1.0, 0.0, 0.0)) * 0.25, 0.0, 1.0);
            }
            float CxGoldTex(int map, vec4 uv)
            {
                bool movers = map > 0;
                vec2 p = uv.xy * gFine - 0.5, f = fract(p);
                ivec2 t = ivec2(floor(p));
                vec4 lit = step(vec4(uv.w), vec4(CxGoldSun(movers, t), CxGoldSun(movers, t + ivec2(1, 0)), CxGoldSun(movers, t + ivec2(0, 1)), CxGoldSun(movers, t + ivec2(1, 1))));
                return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
            }

            """ + Declaration(cube, "const float CX_LOCAL_BIAS") + Function(cube, "float CxDynNear(") + Declaration(sun, "const float CX_SUN_BORDER") + Declaration(sun, "const float CX_SUN_NORMAL_OFFSET")
                + Declaration(sun, "const float CX_SUN_SLOPE_OFFSET") + Function(sun, "vec3 CxSunNdc(") + Function(sun, "float CxSunTaps(")
                + skinText + ShaderSource.Get("cx_skinsun.glsl") + CaseBlocks(6, 8) + """
            vec3 CxGoldLight(float byTheSun, vec3 P, vec3 N)
            {
                float seen = gWall > 0.5 ? 0.0 : 1.0;
                cxWalkSh.x = seen;
                return byTheSun > 0.5 ? CxSkinSun(vec3(0.0), P, N, dot(N, uAreaDir), seen) : CxSkinLamps(P, N, 2.0, 0.0, 0.0);
            }
            void main()
            {
                int o = int(gl_WorkGroupID.x) * CX_GOLD_OUT, c = int(gl_WorkGroupID.x) * CX_GOLD_IN;
                float bySun = uIn[c];
                uLocalDynPage[0] = uSunDyn[0] = uIn[c + 1];
                gHeld = uIn[c + 2]; gWall = uIn[c + 3]; gAway = uIn[c + 4]; gFine = uIn[c + 5];
                uSunTexel[0] = 4.0 / gFine;
                // the ball, from the side that faces the light to the one that is turned from it
                float lo = 1e9, hi = 0.0, back = 0.0, wide = 0.0;
                // as far as a tap reads, to its corner: the sun's cross reaches 1.5 texels each way, a lamp's one tap 1
                float reach = 1.4143 * (bySun > 0.5 ? 1.5 * uSunTexel[0] : 2.0 * gAway / (uIn[c + 1] > 0.5 ? 256.0 : 512.0));
                for (int k = 0; k < 128; k++)
                {
                    float n = 1.0 - float(k) / 64.0, a = 3.14159 + 2.0 * (fract(float(k) * 0.618034) - 0.5), s = sqrt(max(1.0 - n * n, 0.0));
                    vec3 N = vec3(-n, s * cos(a), s * sin(a)), P = vec3(gAway, 0.0, 0.0) + CX_GOLD_R * N;
                    float ndl = bySun > 0.5 ? n : dot(N, normalize(-P));
                    cxKindOwn.z = 0.0;
                    vec3 got = CxGoldLight(bySun, P, N), want = CxSkinSoft(ndl, CxSkinWrap());
                    if (want.r > 0.02) { lo = min(lo, got.r / want.r); hi = max(hi, got.r / want.r); }
                    if (ndl < -0.05 && ndl > -0.2) wide = max(wide, want.b > 0.0 ? want.r / want.b : 99.0);
                    cxKindOwn.z = 1.0;
                    // where the whole of a tap lies within the ball's outline
                    if (ndl < -0.6 && CX_GOLD_R * s + reach < CX_GOLD_R) back = max(back, CxGoldLight(bySun, P, N).r);
                }
                // the far side of the plate
                vec3 ear = vec3(1e9);
                for (int k = 0; k < 16; k++)
                    ear = min(ear, CxGoldLight(bySun, vec3(gAway + 0.01, 0.14 + 0.03 * (fract(float(k) * 0.618034) - 0.5), 0.03 * (fract(float(k) * 0.754878) - 0.5)), vec3(1.0, 0.0, 0.0)));
                // what a whole ball sends back, against the grey term
                vec3 sum = vec3(0.0);
                float grey = 0.0;
                for (int k = 0; k < 400; k++)
                {
                    float n = (float(k) + 0.5) / 200.0 - 1.0;
                    sum += CxSkinSoft(n, CxSkinWrap());
                    grey += max(n + uSss.x, 0.0) * uSss.y;
                }
                sum /= grey;
                uOut[o] = lo; uOut[o + 1] = hi; uOut[o + 2] = back; uOut[o + 3] = ear.r; uOut[o + 4] = ear.b;
                uOut[o + 5] = wide; uOut[o + 6] = min(sum.r, min(sum.g, sum.b)); uOut[o + 7] = max(sum.r, max(sum.g, sum.b));
            }
            """;
        (string What, SkinScene At)[] scenes =
        [
            ("a lamp over a creature", new(0f, 1f, 1f, 0f, 2f, 1024f)), ("a lamp over a still figure", new(0f, 0f, 2f, 0f, 2f, 1024f)),
            ("a lamp 6 m from a creature", new(0f, 1f, 1f, 0f, 6f, 1024f)), ("a lamp 10 m from a still figure", new(0f, 0f, 2f, 0f, 10f, 1024f)),
            ("the sun", new(1f, 1f, 1f, 0f, 2f, 1024f)), ("the sun in texels of 1.6 cm", new(1f, 1f, 1f, 0f, 2f, 256f)), ("the sun in texels of 3 cm", new(1f, 1f, 1f, 0f, 2f, 128f)),
            ("a lamp behind a wall", new(0f, 1f, 1f, 1f, 2f, 1024f)), ("a lamp 6 m off, behind a wall", new(0f, 1f, 1f, 1f, 6f, 1024f)),
            ("the sun behind a wall", new(1f, 1f, 1f, 1f, 2f, 1024f)), ("a lamp with no map of the creature", new(0f, 0f, 0f, 0f, 2f, 1024f)),
        ];
        SkinScene[] given = Array.ConvertAll(scenes, s => s.At);
        SkinSeen[]? Run(string text, string label)
        {
            PipelineId pipe = vk.CreateCompute(Stage(text), label);
            float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, scenes.Length, MemoryMarshal.Cast<SkinScene, float>(given), scenes.Length * 8, label);
            vk.Destroy(pipe);
            return got == null ? null : MemoryMarshal.Cast<float, SkinSeen>(got).ToArray();
        }
        const string Aside = "return N - L * dot(N, L);";
        check.Expect(skin.Contains(Aside), "skin light: the step aside is where the control looks for it");
        SkinSeen[]? ship = Run(skin, "golden skin light"), old = Run(skin.Replace(Body, "0.0"), "golden skin light, unstepped"),
                    wide = Run(skin.Replace(Aside, "return vec3(0.0);"), "golden skin light, not aside");
        check.Expect(ship != null && old != null && wide != null, "skin light: a stage was refused (logged above)");
        if (ship == null || old == null || wide == null) return;
        for (int i = 0; i < scenes.Length; i++)
        {
            (string what, SkinScene at) = scenes[i];
            (SkinSeen g, float unstepped, float straight) = (ship[i], old[i].Low, wide[i].Low);
            string read = FormattableString.Invariant($"(soft side {g.Low:F3} to {g.High:F3} of its light, back of the head {g.Back:F3}, ear {g.EarRed:F3} red {g.EarBlue:F3} blue)");
            log.Info(FormattableString.Invariant($"GpuGolden: skin light, {what} {read}; unstepped {unstepped:F3}, not aside {straight:F3}; a ball sends back {g.Least:F4} to {g.Most:F4} of the grey term"));
            bool wall = at.Wall > 0f, held = at.Held > 0f, coarse = at.Away > 2f || at.Fine < 1024f;
            float floor = wall ? at.Sun > 0f ? 0f : 0.1f : 1f;
            check.Expect(g.Low > floor - 0.05f && g.High < floor + 0.001f, $"skin light: {what}: the soft side has {floor} of its light, all round the head {read}");
            check.Expect(g.Back < 0.001f, $"skin light: {what}: nothing comes through the head {read}");
            check.Expect(wall || !held ? g.EarRed < 0.001f : g.EarRed > (coarse ? 0.5f : 0.99f) && MathF.Abs(g.EarBlue - 0.2f * g.EarRed) < 0.01f, $"skin light: {what}: {(wall || !held ? "nothing" : "a warm light")} comes through the ear {read}");
            check.Expect(g.Wide > 2f && g.Least > 0.99f && g.Most < 1.01f, $"skin light: {what}: red reaches the furthest ({g.Wide:F2} of blue), and each colour sends back as much as the grey term ({g.Least:F4} to {g.Most:F4})");
            if (!wall && held)
                check.Expect(MathF.Min(unstepped, straight) < 0.8f, $"skin light: {what}: without one of the two steps the soft side stands in the head's own shadow, so this scene shows the fault ({unstepped:F3}, {straight:F3})");
        }
    }
}
