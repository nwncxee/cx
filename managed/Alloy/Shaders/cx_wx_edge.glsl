#ifndef CX_WX_EDGE
#define CX_WX_EDGE
#include "cx_wx_shape.glsl"
// The SHELTER test: how open to the falling rain a point is. Composed after the sun-shadow library, whose
// array carries the cover layer (CasterPass.CoverLayer), into every stage that wets a surface -- the lit
// splice, the grass cards and the procedural blades -- so all three draw ONE boundary.
//
// It is deliberately not the area wetness map's single fetch (CxWetShelter). That map is fitted to the
// area and capped at 512 texels a side, so a large area gets around 1.6 texels per metre and its shelter
// test drew the dry strip under an eave as half-metre stair steps. The cover map is the sun shadow map's
// own resolution over 2 x coverrange -- about six centimetres a texel, five to six times finer -- and an
// edge belongs at the resolution of the thing that casts it. The area map keeps what only it can answer:
// how much water has soaked in, how much has dried, and how deep a basin stands.
//
// It is not the filtered (VSM) read cx_wx_lib still makes for snow either. Chebyshev's bound sets the
// width of its ramp from the blur kernel's DEPTH variance, so one knob setting drew a two-centimetre
// edge under a five-metre roof and a ten-centimetre one under a two-metre roof; and the bleed cut that
// every variance map needs -- smoothstep(0.2, 1.0, ...) -- clips what is left back into a step. A
// world-space kernel of hardware compares has a width in METRES that is the same under every roof, and
// no bleed to cut.
uniform mat4 uCoverVp;        // world -> the cover view's clip space; zero = no map (fully exposed)
uniform vec4 uCoverLayer;     // x = the sun-array layer holding the map, y = the hollow step in depth units, z = the edge feather in uv, w = rain impact rate (0 = none)
// x = uv per metre in the cover view, y = the kernel's world radius (m), z = the breakup amount,
// w = how many taps of the disk to run. x <= 0 stands the test down to its caller's own fallback.
uniform vec4 uWxEdge;

/// The ceiling the tap loop is written to; <c>uWxEdge.w</c> picks how many of them actually run, so the
/// knob costs taps and not a recompile.
const int CX_WX_EDGE_TAPS = 12;
/// Precomputed unit Vogel disk offsets: <c>sqrt(i + 0.5) * (cos, sin)(i * CX_WX_EDGE_GOLD)</c>, scaled at
/// runtime by <c>r / sqrt(taps)</c> and rotated once per fragment by <c>a0</c>.
const vec2 CX_WX_VOGEL[CX_WX_EDGE_TAPS] = vec2[CX_WX_EDGE_TAPS](
    vec2( 0.707106781,  0.000000000),
    vec2(-0.903088562,  0.827303481),
    vec2( 0.138231484, -1.575084778),
    vec2( 1.138285903,  1.484690272),
    vec2(-2.088893089, -0.369493795),
    vec2( 1.978780120, -1.258741131),
    vec2(-0.661860315,  2.462100917),
    vec2(-1.262249780, -2.430375587),
    vec2( 2.738570484,  1.000115844),
    vec2(-2.849021913,  1.176041724),
    vec2( 1.373411253, -2.934917636),
    vec2( 1.014929140,  3.235725396)
);
/// The shelter cache (Weather.Shelter): per cover texel, the shelter test already run for the surface the
/// rain lands on there (x), and the snow drift banked against higher ground beside it (y, its uv direction
/// in zw). Baked once per cover bake; uWxCache = 1 while it belongs to the bound cover view.
layout(binding = 23) uniform sampler2D uWxShelter;
uniform float uWxCache;
/// Up-facing enough for rain to read the cache: the bake treats every top surface as level, so a slope keeps the
/// live disk and its rise-over-the-kernel lift. Snow reads the bimodal snow field directly across all slopes.
const float CX_WX_TOP_UP = 0.75;
/// Bimodal snow shelter field (Weather.Esm), on the snapshot-depth unit (14):
///   .x = d_top, .y = d_bot, .z = f_open (0..1).
/// uCoverEsmP: x = softZ (depth units), y = baseLift (depth units), z = 1 when bound & valid, w = slopeLift (depth units).
uniform sampler2D uCoverEsm;
uniform vec4 uCoverEsmP;

/// How open to the rain this point is: 1 out in the open, 0 well under a roof, a ragged world-space ramp
/// between. A Vogel disk of hardware depth compares over a radius in METRES, so the fraction of the
/// kernel that is open IS the soft strip wind-driven rain and splash-back leave under an eave -- the same
/// taps buy the edge and the falloff, and the ramp's width does not depend on how high the roof is.
/// The disk is rotated by smooth world-space noise (<c>CxWxEdgeAngle</c>): continuous everywhere so high-contrast
/// snow edges never tile into cell squares, and world-locked so it never crawls with the camera.
/// <paramref name="fallback"/> is what a point outside the cover view's window reads -- the coarse answer its
/// caller has out there.
float CxWetOpen(vec3 worldPos, vec3 N, float fallback)
{
    if (uCoverVp[3][3] == 0.0 || uWxEdge.x <= 0.0) return 1.0;
    // On ground slopes lift vertically by the bank rise over the kernel without shifting horizontally (avoiding
    // a spatial jump against uWxShelter); on near-vertical walls push outward along N so the wall does not shelter itself.
    float slope = sqrt(max(1.0 - N.z * N.z, 0.0));
    float ground = smoothstep(0.15, 0.55, N.z);
    float outN = CX_WX_EDGE_BIAS_M * (1.0 - N.z) + uWxEdge.y * (1.0 - ground);
    float rise = uWxEdge.y * slope * ground / max(N.z, 0.5);
    vec4 clip = uCoverVp * vec4(worldPos + vec3(N.xy * outN, CX_WX_EDGE_BIAS_M * N.z + rise), 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc.xy), vec2(1.0))) || abs(ndc.z) > 1.0) return fallback;
    vec2 uv = ndc.xy * 0.5 + 0.5;
    float ref = ndc.z * 0.5 + 0.5 - CX_WX_EDGE_EPS;
    float r = uWxEdge.y * uWxEdge.x;
    int taps = clamp(int(uWxEdge.w), 1, CX_WX_EDGE_TAPS);
    vec3 toCam = worldPos - uEyePos;
    float camD2 = dot(toCam, toCam);
    if (camD2 > 1600.0) taps = 1;
    else if (camD2 > 625.0) taps = min(taps, 4);
    float open = 0.0;
    if (taps == 1)
    {
        open = texture(uSunShadow, vec4(uv, uCoverLayer.x, ref));
    }
    else
    {
        float a0 = CxWxEdgeAngle(worldPos.xy);
        vec2 cs = vec2(cos(a0), sin(a0));
        mat2 rot = mat2(cs.x, cs.y, -cs.y, cs.x) * (r * inversesqrt(float(taps)));
        for (int i = 0; i < taps; i++)
            open += texture(uSunShadow, vec4(uv + rot * CX_WX_VOGEL[i], uCoverLayer.x, ref));
        open /= float(taps);
    }
    return CxWetOpenShape(open, worldPos.xy, uWxEdge.z);
}

/// Is this point the surface the rain lands on -- nothing in the cover view above it, by the cover map's
/// own hardware compare? Then the cache's answer for that surface is its answer, at the uv returned. A
/// point under a roof, beside one (the compare's bilinear footprint straddles the edge) or outside the
/// window is not, and runs the live test.
bool CxWxTop(vec3 worldPos, out vec2 uv)
{
    uv = vec2(0.0);
    if (uWxCache < 0.5 || uCoverVp[3][3] == 0.0) return false;
    vec4 clip = uCoverVp * vec4(worldPos + vec3(0.0, 0.0, CX_WX_EDGE_BIAS_M), 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc.xy), vec2(1.0))) || abs(ndc.z) > 1.0) return false;
    uv = ndc.xy * 0.5 + 0.5;
    return texture(uSunShadow, vec4(uv, uCoverLayer.x, ndc.z * 0.5 + 0.5 - CX_WX_EDGE_EPS)) >= 0.999;
}

/// <c>CxWetOpen</c> through the cache: one compare and one fetch for a level surface the rain
/// lands on, the live disk for everything else.
float CxWetOpenFast(vec3 worldPos, vec3 N, float fallback)
{
    vec2 uv;
    if (N.z >= CX_WX_TOP_UP && CxWxTop(worldPos, uv)) return textureLod(uWxShelter, uv, 0.0).x;
    return CxWetOpen(worldPos, N, fallback);
}

/// The snow drift the cache baked under this point: x the height (1 at the wall), yz the cover-uv direction
/// toward the higher ground. Zero with no cache: no drift is the safe side.
vec3 CxWxDriftAt(vec3 worldPos)
{
    if (uWxCache < 0.5 || uCoverVp[3][3] == 0.0) return vec3(0.0);
    vec4 clip = uCoverVp * vec4(worldPos, 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc.xy), vec2(1.0)))) return vec3(0.0);
    return textureLod(uWxShelter, ndc.xy * 0.5 + 0.5, 0.0).yzw;
}

/// Evaluates one bimodal texel <c>(d_top, d_bot, f_open)</c> at compare depth <c>ref</c>.
float CxSnowFieldEval(vec4 q, float ref, float softZ)
{
    float belowTop = smoothstep(q.x - softZ, q.x + softZ, ref);
    float belowBot = smoothstep(q.y - softZ, q.y + softZ, ref);
    return mix(mix(1.0, q.z, belowTop), 0.0, belowBot);
}

/// Smoothly filtered snow shelter (x) plus C1-continuous drift mound bank (y) and outward cover-uv
/// drift direction (zw) evaluated solely from the separable bimodal snow field. Eliminates raw cover-texel
/// cliffs under overhangs, walls, and canopies.
vec4 CxSnowFieldSample(vec3 worldPos, vec3 N, float fallback, bool useField, bool wantDrift)
{
    if (uCoverVp[3][3] == 0.0) return vec4(1.0, 0.0, 0.0, 0.0);
    if (!useField || uCoverEsmP.z < 0.5) return vec4(CxWetOpenFast(worldPos, N, fallback), 0.0, 0.0, 0.0);
    // Level top surfaces read the cached shelter/drift map in one hardware compare + one bilinear fetch
    // instead of 4-12 manual RGBA32F texelFetch(uCoverEsm) calls; roofs/overhangs/slopes fall through below.
    vec2 topUv;
    if (N.z >= CX_WX_TOP_UP && CxWxTop(worldPos, topUv))
    {
        vec4 sh = textureLod(uWxShelter, topUv, 0.0);
        return wantDrift ? sh : vec4(sh.x, 0.0, 0.0, 0.0);
    }
    vec4 clip = uCoverVp * vec4(worldPos, 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc.xy), vec2(1.0))) || abs(ndc.z) > 1.0) return vec4(fallback, 0.0, 0.0, 0.0);
    vec2 uv = ndc.xy * 0.5 + 0.5;
    float slope = sqrt(max(1.0 - N.z * N.z, 0.0));
    float ground = smoothstep(0.15, 0.55, N.z);
    float slopeLift = uCoverEsmP.w * slope * ground / max(N.z, 0.5);
    float wallOut = 0.25 * (1.0 - ground);
    if (wallOut > 0.01)
    {
        vec4 cWall = uCoverVp * vec4(worldPos + vec3(N.xy * wallOut, 0.0), 1.0);
        uv = clamp((cWall.xy / cWall.w) * 0.5 + 0.5, vec2(0.0), vec2(1.0));
    }
    float ref = ndc.z * 0.5 + 0.5 - uCoverEsmP.y - slopeLift;
    float softZ = max(uCoverEsmP.x, 1e-5);
    ivec2 sz = textureSize(uCoverEsm, 0);
    vec2 fc = uv * vec2(sz) - 0.5;
    ivec2 i0 = ivec2(floor(fc));
    vec2 f = fc - vec2(i0);
    float o00 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0, ivec2(0), sz - 1), 0), ref, softZ);
    float o10 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(1, 0), ivec2(0), sz - 1), 0), ref, softZ);
    float o01 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(0, 1), ivec2(0), sz - 1), 0), ref, softZ);
    float o11 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(1, 1), ivec2(0), sz - 1), 0), ref, softZ);
    float raw = mix(mix(o00, o10, f.x), mix(o01, o11, f.x), f.y);
    if (raw <= 0.005) return vec4(0.0);
    if (raw >= 0.99) return vec4(1.0, 0.0, 0.0, 0.0);
    float macro = CxWxEdgeNoise(worldPos.xy * 0.45) - 0.5;
    float drifted = clamp(raw + macro * uWxEdge.z * 0.35 * 4.0 * raw * (1.0 - raw), 0.0, 1.0);
    float open = smoothstep(0.04, 0.85, drifted);
    float bank = wantDrift ? smoothstep(0.22, 0.62, raw) * smoothstep(0.99, 0.62, raw) : 0.0;
    vec2 dir = vec2(0.0);
    if (bank > 0.005)
    {
        float om10 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(-1, 0), ivec2(0), sz - 1), 0), ref, softZ);
        float op20 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(2, 0), ivec2(0), sz - 1), 0), ref, softZ);
        float om11 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(-1, 1), ivec2(0), sz - 1), 0), ref, softZ);
        float op21 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(2, 1), ivec2(0), sz - 1), 0), ref, softZ);
        float o0m1 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(0, -1), ivec2(0), sz - 1), 0), ref, softZ);
        float o1m1 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(1, -1), ivec2(0), sz - 1), 0), ref, softZ);
        float o0p2 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(0, 2), ivec2(0), sz - 1), 0), ref, softZ);
        float o1p2 = CxSnowFieldEval(texelFetch(uCoverEsm, clamp(i0 + ivec2(1, 2), ivec2(0), sz - 1), 0), ref, softZ);
        float gx00 = 0.5 * (o10 - om10), gx10 = 0.5 * (op20 - o00);
        float gx01 = 0.5 * (o11 - om11), gx11 = 0.5 * (op21 - o01);
        float gy00 = 0.5 * (o01 - o0m1), gy10 = 0.5 * (o11 - o1m1);
        float gy01 = 0.5 * (o0p2 - o00), gy11 = 0.5 * (o1p2 - o10);
        dir = -vec2(mix(mix(gx00, gx10, f.x), mix(gx01, gx11, f.x), f.y),
                    mix(mix(gy00, gy10, f.x), mix(gy01, gy11, f.x), f.y));
    }
    return vec4(open, bank, dir);
}

/// Smoothly filtered snow shelter 0..1 from the separable bimodal snow field.
float CxSnowOpen(vec3 worldPos, vec3 N, float fallback, bool useField)
{
    return CxSnowFieldSample(worldPos, N, fallback, useField, false).x;
}

/// Shelter openness (x) and cached wall drift (yzw) in one cover projection and one uWxShelter fetch when
/// this fragment is the top surface; runs the live disk on slopes/eaves and fetches drift only when exposed
/// and drift is enabled.
vec4 CxWxOpenDrift(vec3 worldPos, vec3 N, float fallback, bool wantDrift)
{
    vec2 uv;
    if (N.z >= CX_WX_TOP_UP && CxWxTop(worldPos, uv)) return textureLod(uWxShelter, uv, 0.0);
    float open = CxWetOpen(worldPos, N, fallback);
    // Only read cached wall drift when this fragment IS the top cover surface (never an overhead roof/leaf's texel).
    vec3 drift = wantDrift && N.z >= 0.75 && open > 0.25 && CxWxTop(worldPos, uv) ? textureLod(uWxShelter, uv, 0.0).yzw : vec3(0.0);
    return vec4(open, drift);
}
#endif
