// Subdivided 3D fluid water fragment stage (water.fluid): crisp, glassy, photographic 3D ocean
// and harbor optics over dual-cascade 256x256 JONSWAP GPU FFT ocean waves (uFlOceanC0 / C0N / C1),
// 2-octave derivative-AA micro-capillary ripples, top-down solid obstacle map (uFlObstacle),
// and local interactive backwash/wading/shockwave ripples & advected foam (uFlSim).
// Features pre-divided Jacobian-corrected FFT slopes, razor-sharp wet capillary detail,
// rich jewel-like teal/navy deep troughs & clear emerald refracted shallows with sun + firelight
// caustics, F0=0.02->1.0 mirror-like Fresnel SSR + sky/fire reflections, sparkling GGX glints,
// and multi-source lacy sea foam (advected impact trails, surging obstacle contact, whitecaps).
#version 460 core
#define CX_FS 1
#define CX_LIGHT_LITE 1

in vec2 vUV;
in vec3 vWorld;
in vec2 vBaseXY;
in vec3 vNrm;
in float vDepth;
in float vDispZ;
in float vFold;
flat in int vDraw;

#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
#include "cx_pass.glsl"
#include "cx_impulses.glsl"
#include "cx_border.glsl"
#include "cx_fluidblk.glsl"

uniform sampler2D uTex;        // material diffuse: its average hue tints water, and uFlMatter.w draws the texture itself
uniform sampler2D uFbColor;    // linear HDR scene snapshot
uniform sampler2D uFbDepth;    // reversed scene depth (read only via CxMarchZ / CxRayIntersect / CxReflectionCoords)
uniform sampler2D uNoise;      // engine solid_noise texture
uniform samplerCube uProbe;    // Alloy IBL environment probe
uniform sampler2D uFlEnvMap;   // fallback scene sphere-map env when probe unavailable
uniform sampler2D uFlOceanC0;  // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC0N; // FFT Cascade 0 pre-corrected slopes & velocity: (sx0, sy0, Vx0, Vy0)
uniform sampler2D uFlOceanC1;  // FFT Cascade 1 detail & vertical vel: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlSim;      // Local interactive ripple/wake/foam clipmap: (h, vh, foam, energy)
uniform sampler2D uFlObstacle; // Top-down solid obstacle map: (localWaterZ, wallAng, openness, wallEdge)
uniform sampler2D uFlHull;     // Dry hulls: R = signed distance to the hull's opening (> 0.5 inside), G = its height above the water (7 bits) and riding flag (bit 0)
uniform sampler2D uFlFlowMap;  // Optional MTR texture12 RG flowmap (RG=dir, B=speed, A=foam)
uniform sampler2D uFlFlowField;// Baked 128x128 2D Laplace channel-flow field (RG=unitDir, B=Venturi boost, A=wet)
uniform sampler2D uFlVel;      // Live 256x256 2D NS + vorticity velocity clipmap (RG=vel m/s, B=omega 1/s, A=wet)

uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uNearFar;
uniform vec4 uFlFlow;          // xy = unit flow dir, z = speed (m/s), w = space (0=channel, 1=local, 2=world, 3=uv)
uniform vec4 uFlFlowTune;      // x = turbulence, y = foamMult, z = mode (0=auto, 1=calm, 2=river, 3=ocean), w = hasFlowMap
uniform vec4 uFlMatter;        // x = viscosity (0 = water .. 1 = syrup), y = thickness (0 = see-through .. 1 = opaque body), z = clarity mult, w = texture weight (0 = average hue only .. 1 = the diffuse texture is the body; < 0 = follow thickness)
uniform int uEnvOk;
uniform int uViz;
uniform int uCapture;
uniform float uAlphaCut;

out vec4 frag;

#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_wx_impact.glsl"
#include "cx_keyfog.glsl"
#include "cx_vanenv_f.glsl"
#include "cx_target.glsl"
#include "cx_hook_f.glsl"
#include "cx_overlays.glsl"
#include "cx_raymarch.glsl"
#include "cx_reactive.glsl"

const float CX_FL_REFR_MAX    = 4.0;
const float CX_FL_ENV_LOD_MOD = 24.0;
const float CX_FL_ENV_LOD_OFF = -1.0;
const float CX_FL_ENV_LOD_MAX = 10.0;
const float CX_FL_SSS_WRAP    = 1.0;
const float CX_FL_SSS_ENERGY  = 2.0 * (1.0 + CX_FL_SSS_WRAP) / (2.0 + 3.14159265 * CX_FL_SSS_WRAP);
const vec2  CX_FL_BODY_SHADOW = vec2(0.95, 0.995);

/// Stock water's absorption per metre (cx_water_fmain's exp2 term as a natural exponent): the same in every
/// channel, set by the diffuse texture's average alpha.
const float CX_FL_STOCK_SIGMA = 0.25 * 0.69314718;

/// How far a water material's average colour (linear) reads as blue sea: 0 for brown, olive, red or grey water,
/// 1 from a slight blue on. Relative to the colour's own brightness, because every water texture is dark. The base
/// game's blue waters measure (b - r) / max >= 0.17, its swamp, sewer and rural waters <= 0.
float CxFlSeaHue(vec3 base)
{
    float peak = max(base.r, max(base.g, base.b));
    return smoothstep(0.0, 0.15, (base.b - base.r) / max(peak, 1e-4));
}

float CxFlBodyShadow(float tr)
{
    return smoothstep(CX_FL_BODY_SHADOW.x, CX_FL_BODY_SHADOW.y, clamp(1.0 - tr, 0.0, 1.0));
}

vec2 CxFlEnvCoords(vec3 nView, vec3 posView)
{
    vec2 r = nView.xy / (1.0 + abs(nView.z));
    r += 0.5 * (posView.xy / (-posView.z + 0.2));
    return 0.5 * r + vec2(0.5, 0.25);
}

float CxFlFogAlpha(vec3 viewPos, float depth)
{
    if (uFogParams.x == 0.0) return 0.0;
    float d = uFogOrigin.w > 0.0 ? distance(viewPos, (uView * vec4(uFogOrigin.xyz, 1.0)).xyz) : depth;
    return clamp((d - uFogParams.y) * uFogParams.w, 0.0, 1.0);
}

/// Two-octave crisp wind-driven surface ripples (0.8..1.8 m scale), strictly footprint-AA'd
/// and scaled by basin openness + wind speed: keeps mid-distance swells textured without waxy flatness.
vec2 CxFlCapillarySlope(vec2 worldXY, float t, vec2 windDir, float windMag, float openness, float viewDist, float foot)
{
    float distA = 1.0 - smoothstep(28.0, 92.0, viewDist);
    if (distA <= 1e-3) return vec2(0.0);
    float distB = 1.0 - smoothstep(16.0, 46.0, viewDist);

    float aaA = clamp(1.0 - smoothstep(0.10, 0.46, foot), 0.0, 1.0) * distA;
    float aaB = clamp(1.0 - smoothstep(0.035, 0.15, foot), 0.0, 1.0) * distB;
    vec2 wPerp = vec2(-windDir.y, windDir.x);

    float spd = 0.12 + 0.18 * clamp(windMag, 0.0, 2.5);
    vec2 uvA = worldXY * 0.52 - windDir * (t * spd) + wPerp * (t * 0.04);
    vec2 uvB = worldXY * 1.18 - (windDir * 0.80 - wPerp * 0.60) * (t * spd * 1.50) + vec2(2.1, 3.7);

    const float eps = 0.034;
    vec2 gA = vec2(0.0);
    if (aaA > 1e-3)
    {
        float a0 = texture(uNoise, uvA).r;
        gA = vec2(texture(uNoise, uvA + vec2(eps, 0.0)).r - a0,
                  texture(uNoise, uvA + vec2(0.0, eps)).r - a0) * (1.0 / eps);
    }

    vec2 gB = vec2(0.0);
    if (aaB > 1e-3)
    {
        float b0 = texture(uNoise, uvB).r;
        gB = vec2(texture(uNoise, uvB + vec2(eps, 0.0)).r - b0,
                  texture(uNoise, uvB + vec2(0.0, eps)).r - b0) * (1.0 / eps);
    }

    float windW = clamp(0.42 + 0.42 * smoothstep(0.0, 1.8, windMag), 0.42, 0.95);
    float openW = mix(0.04, 1.0, openness);
    return (gA * (0.048 * aaA) + gB * (0.025 * aaB)) * (windW * openW);
}

/// Smooth, distortion-free dual-phase world-space advected glassy river current slopes.
/// Advects world XY directly along the curved 2D Laplace streamline `flowDir` (never projecting
/// worldXY onto a spatially varying basis, so 90-degree river bends have ZERO marbling or swirling),
/// using cosine phase blending and gentle liquid-glass normal gradients (0.04..0.14 rad).
vec2 CxFlRiverSlope(vec2 worldXY, float t, vec2 flowDir, float speed, float turb, float viewDist, float foot)
{
    float distFade = 1.0 - smoothstep(32.0, 96.0, viewDist);
    if (distFade <= 1e-3 || speed <= 0.02 || turb <= 1e-3) return vec2(0.0);

    float aaA = clamp(1.0 - smoothstep(0.09, 0.44, foot), 0.0, 1.0) * distFade;
    float aaB = clamp(1.0 - smoothstep(0.032, 0.14, foot), 0.0, 1.0) * (1.0 - smoothstep(18.0, 52.0, viewDist));

    // Calm ~3.6 s advection cycle with smooth cosine crossfade (zero visible pulsing or texture stretching).
    const float cycleRate = 0.28;
    float ph0 = fract(t * cycleRate);
    float ph1 = fract(t * cycleRate + 0.5);
    float blend = 0.5 + 0.5 * cos(6.2831853 * ph0);
    float travel = clamp(speed / cycleRate, 0.35, 3.6) * 0.48;

    // Layer 1: Broad cohesive glassy river swells (~2.4 m scale, wide eps for silky liquid curvature).
    const float scA = 0.24;
    const float epsA = 0.095;
    vec2 gA = vec2(0.0);
    if (aaA > 1e-3)
    {
        vec2 q0 = (worldXY - flowDir * (ph0 * travel)) * scA;
        vec2 q1 = (worldXY - flowDir * (ph1 * travel)) * scA + vec2(3.71, 5.19);
        float a0 = texture(uNoise, q0).r;
        vec2 d0 = vec2(texture(uNoise, q0 + vec2(epsA, 0.0)).r - a0,
                       texture(uNoise, q0 + vec2(0.0, epsA)).r - a0) * (1.0 / epsA);
        float a1 = texture(uNoise, q1).r;
        vec2 d1 = vec2(texture(uNoise, q1 + vec2(epsA, 0.0)).r - a1,
                       texture(uNoise, q1 + vec2(0.0, epsA)).r - a1) * (1.0 / epsA);
        gA = mix(d0, d1, blend) * aaA;
    }

    // Layer 2: Crisp fine downstream shimmer (~0.95 m scale, slightly faster phase for natural wave dispersion).
    const float scB = 0.58;
    const float epsB = 0.085;
    vec2 gB = vec2(0.0);
    if (aaB > 1e-3)
    {
        const float cycleRateB = 0.38;
        float phB0 = fract(t * cycleRateB + 0.25);
        float phB1 = fract(t * cycleRateB + 0.75);
        float bBlend = 0.5 + 0.5 * cos(6.2831853 * phB0);
        float travelB = travel * 0.72;
        vec2 fPerp = vec2(-flowDir.y, flowDir.x);
        vec2 r0 = (worldXY - (flowDir * 0.94 + fPerp * 0.16) * (phB0 * travelB)) * scB + vec2(1.93, 2.41);
        vec2 r1 = (worldXY - (flowDir * 0.94 - fPerp * 0.16) * (phB1 * travelB)) * scB + vec2(6.17, 4.83);
        float b0 = texture(uNoise, r0).r;
        vec2 e0 = vec2(texture(uNoise, r0 + vec2(epsB, 0.0)).r - b0,
                       texture(uNoise, r0 + vec2(0.0, epsB)).r - b0) * (1.0 / epsB);
        float b1 = texture(uNoise, r1).r;
        vec2 e1 = vec2(texture(uNoise, r1 + vec2(epsB, 0.0)).r - b1,
                       texture(uNoise, r1 + vec2(0.0, epsB)).r - b1) * (1.0 / epsB);
        gB = mix(e0, e1, bBlend) * aaB;
    }

    // Elongate slopes smoothly in GRADIENT space (zero coordinate distortion on bends!) and keep liquid-glass amplitude.
    vec2 rawG = gA * 0.022 + gB * 0.011;
    vec2 fPerp = vec2(-flowDir.y, flowDir.x);
    float gAlong = dot(rawG, flowDir);
    float gAcross = dot(rawG, fPerp);
    vec2 anisoG = flowDir * (gAlong * 0.68) + fPerp * (gAcross * 1.18);

    float amp = clamp(0.45 + speed * 0.34, 0.40, 1.35) * turb;
    vec2 slope = anisoG * amp;
    float sl = length(slope);
    if (sl > 0.24) slope *= 0.24 / sl;
    return slope;
}

/// Gravity-accelerated multi-layer waterfall flow: returns (slopeX, slopeY, ribbonFoam).
/// Evaluates in shear-free waterfall arc-length coordinates (across-width u, downhill v) with a
/// strictly spatially constant physical fall speed (~2.2..3.6 m/s) and long 4-6 s crossfade cycles
/// so crests, falling ribbons, and plunge froth tumble gracefully downward with zero strobing.
vec3 CxFlWaterfallRibbons(vec2 uv, float t, float speedMult, float tFall, float strength)
{
    if (strength <= 1e-4) return vec3(0.0);
    // Physical world fall speed (m/s): ~2.3 m/s on a 2 m drop, ~3.4 m/s on a 6 m drop.
    // Long UV cycle amplitudes (6.0 / 7.5) keep phase crossfades slow (~0.17-0.28 Hz) with zero strobing.
    float worldSpd = clamp(1.35 * speedMult, 1.35, 3.60);
    float rate = (worldSpd * 0.44) / 6.0;
    float f0 = fract(t * rate);
    float f1 = fract(t * rate + 0.5);
    float blend = abs(2.0 * f0 - 1.0);

    // Anisotropic coordinates: fine across curtain width (x), elongated along fall direction (+y = downhill).
    // Modest cross-warp keeps streaks gravity-aligned like real falling water rather than curling smoke.
    vec2 aniso = vec2(uv.x * 1.35, uv.y * 0.40);
    float tWarp = mod(t * (worldSpd * 0.18 * 0.85), 64.0);
    float tWarpB = mod(t * (worldSpd * 0.30 * 0.90), 64.0);
    float warpA = texture(uNoise, vec2(uv.x * 0.28, uv.y * 0.18 - tWarp)).r - 0.5;
    float warpB = texture(uNoise, vec2(uv.x * 0.52 + 2.3, uv.y * 0.30 - tWarpB)).r - 0.5;
    vec2 p0 = aniso + vec2(warpA * 0.18 + warpB * 0.08, -f0 * 6.0);
    vec2 p1 = aniso + vec2(-warpA * 0.16 + warpB * 0.08 + 2.7, -f1 * 6.0 + 4.1);

    const float eps = 0.065;
    const float sc = 0.26;
    float a0 = texture(uNoise, p0 * sc).r;
    vec2 g0 = vec2(texture(uNoise, (p0 + vec2(eps, 0.0)) * sc).r - a0,
                   texture(uNoise, (p0 + vec2(0.0, eps)) * sc).r - a0) * (1.0 / eps);
    float a1 = texture(uNoise, p1 * sc).r;
    vec2 g1 = vec2(texture(uNoise, (p1 + vec2(eps, 0.0)) * sc).r - a1,
                   texture(uNoise, (p1 + vec2(0.0, eps)) * sc).r - a1) * (1.0 / eps);

    // Slightly faster fine droplet/streak veil (~1.28x world speed) layered over the broader falling sheets.
    float fineRate = (worldSpd * 1.28 * 0.68) / 7.5;
    float f2 = fract(t * fineRate + 0.23);
    float f3 = fract(t * fineRate + 0.73);
    float b2 = abs(2.0 * f2 - 1.0);
    vec2 fineBase = vec2(uv.x * 2.6 + warpA * 0.20, uv.y * 0.68);
    float s0 = texture(uNoise, (fineBase + vec2(0.0, -f2 * 7.5)) * 0.32).r;
    float s1 = texture(uNoise, (fineBase + vec2(1.9, -f3 * 7.5 + 3.1)) * 0.32).r;
    float broad = mix(a0, a1, blend);
    float fine = mix(s0, s1, b2);
    // Slightly fuller aeration as the sheet accelerates toward the plunge base.
    float aero = mix(0.86, 1.12, clamp(tFall, 0.0, 1.0));
    float rib = clamp(smoothstep(0.32, 0.86, (broad * 0.56 + fine * 0.52) * aero), 0.0, 1.0);

    vec2 grad = mix(g0, g1, blend) * strength;
    return vec3(grad, rib);
}

/// Tumbling downhill cellular foam lace in shear-free waterfall (u=across, v=downhill) coordinates.
/// Velocity-matched to CxFlWaterfallRibbons (~2.3..3.6 m/s) so foam wisps and normals move as one body.
float CxFlWaterfallFoamLace(vec2 fallUV, float t, float speedMult)
{
    float worldSpd = clamp(1.35 * speedMult, 1.35, 3.60);
    float rate = (worldSpd * 0.46) / 6.0;
    float f0 = fract(t * rate);
    float f1 = fract(t * rate + 0.5);
    float blend = abs(2.0 * f0 - 1.0);

    float tWarp = mod(t * (worldSpd * 0.22 * 0.85), 64.0);
    float wX = texture(uNoise, vec2(fallUV.x * 0.32, fallUV.y * 0.22 - tWarp)).r - 0.5;
    vec2 baseA = vec2(fallUV.x * 1.25 + wX * 0.18, fallUV.y * 0.46);
    vec2 p0 = baseA + vec2(0.0, -f0 * 6.0);
    vec2 p1 = baseA + vec2(2.9, -f1 * 6.0 + 4.3);
    const mat2 rotW = mat2(0.86, -0.51, 0.51, 0.86);
    float c0 = texture(uNoise, p0 * 0.30).r * 0.46
             + texture(uNoise, (rotW * p0) * 0.82).r * 0.34
             + texture(uNoise, p0 * vec2(1.95, 1.15)).r * 0.20;
    float c1 = texture(uNoise, p1 * 0.30).r * 0.46
             + texture(uNoise, (rotW * p1) * 0.82).r * 0.34
             + texture(uNoise, p1 * vec2(1.95, 1.15)).r * 0.20;
    float raw = mix(c0, c1, blend);
    float web = 1.0 - abs(raw * 2.0 - 1.0);
    return clamp(mix(raw, web * web, 0.42), 0.0, 1.0);
}

/// Lively outward-boiling frothy foam for waterfall plunge pools: scrolls actively away from
/// the waterfall foot (~1.65 m/s) with soft bubbly texture (no harsh dark cow-spot holes).
float CxFlPlungeFoamLace(vec2 relXY, vec2 outDir, float t, out float surgeWarp)
{
    vec2 tang = vec2(-outDir.y, outDir.x);
    vec2 plUV = vec2(dot(relXY, tang), dot(relXY, outDir));

    // Outward-surging edge warp (~1.5 m/s) makes the scalloped foam rim continuously billow & pulse.
    float tEdge = mod(t * 0.45, 64.0);
    float eA = texture(uNoise, vec2(plUV.x * 0.40, plUV.y * 0.34 - tEdge)).r - 0.5;
    float eB = texture(uNoise, vec2(plUV.x * 0.82 + 3.1, plUV.y * 0.58 - tEdge * 1.45)).r - 0.5;
    surgeWarp = eA * 0.65 + eB * 0.35;

    // Two phase-blended frothy bubble layers rushing outward along +outDir (~1.65 m/s).
    const float outRate = (1.65 * 0.55) / 5.5;
    float f0 = fract(t * outRate);
    float f1 = fract(t * outRate + 0.5);
    float blend = abs(2.0 * f0 - 1.0);
    vec2 baseP = vec2(plUV.x * 0.78 + surgeWarp * 0.35, plUV.y * 0.55);
    vec2 p0 = baseP + vec2(0.0, -f0 * 5.5);
    vec2 p1 = baseP + vec2(2.7, -f1 * 5.5 + 3.9);
    const mat2 rotP = mat2(0.82, -0.57, 0.57, 0.82);
    float n0 = texture(uNoise, p0 * 0.45).r * 0.46
             + texture(uNoise, (rotP * p0) * 1.15).r * 0.34
             + texture(uNoise, p0 * vec2(2.4, 2.0)).r * 0.20;
    float n1 = texture(uNoise, p1 * 0.45).r * 0.46
             + texture(uNoise, (rotP * p1) * 1.15).r * 0.34
             + texture(uNoise, p1 * vec2(2.4, 2.0)).r * 0.20;
    float raw = mix(n0, n1, blend);
    float web = 1.0 - abs(raw * 2.0 - 1.0);
    return clamp(mix(raw, web, 0.28), 0.0, 1.0);
}

/// Crisp dual-sample animated underwater caustic filaments (4 taps with chromatic shift).
vec3 CxFlCaustics(vec2 bedXY, float t, vec2 windDir, vec2 sunXY)
{
    vec2 wPerp = vec2(-windDir.y, windDir.x);
    vec2 uvA = bedXY * 0.26 + windDir * (t * 0.068);
    vec2 uvB = bedXY * 0.34 - (windDir * 0.52 - wPerp * 0.85) * (t * 0.052);
    vec2 disp = (dot(sunXY, sunXY) > 1e-4 ? normalize(sunXY) : windDir) * 0.011;

    float nG0 = texture(uNoise, uvA).r;
    vec2 warp = vec2(nG0 * 0.14, -nG0 * 0.11);
    float nG1 = texture(uNoise, uvB + warp).r;
    float nR1 = texture(uNoise, uvB - disp + warp).r;
    float nB1 = texture(uNoise, uvB + disp + warp).r;

    vec3 d = clamp(vec3(1.0) - abs(vec3(nG0) - vec3(nR1, nG1, nB1)) * 2.85, vec3(0.0), vec3(1.0));
    return d * d * d;
}

/// Smooth 2D world-space domain warp (2 taps) so 256x256 advected foam & obstacle edges read as organic wisps.
vec2 CxFlFoamWarp(vec2 p, vec2 drift, float t)
{
    float f0 = fract(t * 0.14);
    float f1 = fract(t * 0.14 + 0.5);
    float blend = 0.5 + 0.5 * cos(6.2831853 * f0);
    vec2 a0 = (p - drift * (f0 * 1.4)) * 0.36;
    vec2 a1 = (p - drift * (f1 * 1.4)) * 0.36 + vec2(3.7, 5.1);
    vec2 w0 = vec2(texture(uNoise, a0).r, texture(uNoise, a0 + vec2(2.3, 4.1)).r) - 0.5;
    vec2 w1 = vec2(texture(uNoise, a1).r, texture(uNoise, a1 + vec2(2.3, 4.1)).r) - 0.5;
    return mix(w0, w1, blend) * 0.56;
}

/// Is this piece of the surface inside a boat? It is when the line from it to the eye leaves through the hull's
/// opening. Testing there and not at the water keeps the edge at the gunwale under flared sides and waves.
bool CxFlInHull(vec3 p, float restZ, vec3 V, float eyeDist)
{
    vec2 uv = CxFluidObsUv(p.xy);
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThanEqual(uv, vec2(1.0)))) return false;
    int cap = int(texelFetch(uFlHull, ivec2(uv * CX_FL_HULL_RES), 0).g * 255.0 + 0.5);
    if (cap == 0) return false;
    float lift = float(cap >> 1) * CX_FL_HULL_CAP_STEP;
    // a boat riding the waves carries its opening with the water beside it
    if ((cap & 1) == 0) lift += restZ - p.z;
    float t = V.z > 1e-3 ? clamp(lift / V.z, 0.0, eyeDist) : eyeDist;
    return textureLod(uFlHull, uv + V.xy * (t * uFlObsBounds.w), 0.0).r > 0.5;
}

/// Sample smooth obstacle wall proximity, wet-only basin fetch openness [0..1], and optional outward wall normal
/// in one 4-tap fetch: dry texels (a < -0.5) count as wall proximity 1.0 and are excluded from the openness average.
/// Passing <c>wantWallN = false</c> skips the 4x sin/cos wall-normal decode on calm ocean/harbor pixels.
float CxFlObsSample(vec2 worldXY, float worldZ, bool wantWallN, out float openness, out vec2 wallN)
{
    openness = 1.0;
    wallN = vec2(0.0);
    float obsZBot = uFlOcean.w - CX_FL_OBS_Z_BELOW + 0.05;
    float obsZTop = uFlOcean.w + CX_FL_OBS_Z_ABOVE - 0.05;
    if (worldZ < obsZBot || worldZ > obsZTop) return 0.0;
    vec2 uv = CxFluidObsUv(worldXY);
    float mask = CxFluidObsMask(uv);
    if (mask <= 1e-4) return 0.0;
    vec2 fc = clamp(uv * CX_FL_OBS_RES - 0.5, vec2(0.0), vec2(CX_FL_OBS_RES - 1.001));
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = fract(fc);
    vec4 s00 = texelFetch(uFlObstacle, c0, 0);
    vec4 s10 = texelFetch(uFlObstacle, c0 + ivec2(1, 0), 0);
    vec4 s01 = texelFetch(uFlObstacle, c0 + ivec2(0, 1), 0);
    vec4 s11 = texelFetch(uFlObstacle, c0 + ivec2(1, 1), 0);

    float w00 = s00.a < -0.5 ? 1.0 : clamp(s00.a, 0.0, 1.0);
    float w10 = s10.a < -0.5 ? 1.0 : clamp(s10.a, 0.0, 1.0);
    float w01 = s01.a < -0.5 ? 1.0 : clamp(s01.a, 0.0, 1.0);
    float w11 = s11.a < -0.5 ? 1.0 : clamp(s11.a, 0.0, 1.0);
    float e = mix(mix(w00, w10, f.x), mix(w01, w11, f.x), f.y);

    float ow00 = (s00.a >= -0.5) ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float ow10 = (s10.a >= -0.5) ? f.x * (1.0 - f.y) : 0.0;
    float ow01 = (s01.a >= -0.5) ? (1.0 - f.x) * f.y : 0.0;
    float ow11 = (s11.a >= -0.5) ? f.x * f.y : 0.0;
    float owSum = ow00 + ow10 + ow01 + ow11;
    if (owSum > 1e-4)
    {
        float openRaw = (s00.b * ow00 + s10.b * ow10 + s01.b * ow01 + s11.b * ow11) / owSum;
        if (!isnan(openRaw) && !isinf(openRaw))
            openness = mix(1.0, clamp(openRaw, 0.0, 1.0), mask);
        if (wantWallN)
        {
            vec2 nSum = vec2(0.0);
            if (s00.a >= -0.5 && s00.g > 0.5) { float a = s00.g - 4.0; nSum += vec2(cos(a), sin(a)) * ow00; }
            if (s10.a >= -0.5 && s10.g > 0.5) { float a = s10.g - 4.0; nSum += vec2(cos(a), sin(a)) * ow10; }
            if (s01.a >= -0.5 && s01.g > 0.5) { float a = s01.g - 4.0; nSum += vec2(cos(a), sin(a)) * ow01; }
            if (s11.a >= -0.5 && s11.g > 0.5) { float a = s11.g - 4.0; nSum += vec2(cos(a), sin(a)) * ow11; }
            float nL = length(nSum);
            if (nL > 1e-4) wallN = nSum / nL;
        }
    }
    else
    {
        // Warped shoreline lookup landed on 4 dry texels: inherit nearby wet basin openness instead
        // of defaulting to 1.0 so calm fountain/creek rims never synthesize spurious ocean surf foam.
        const ivec2 card[4] = ivec2[4](ivec2(2, 0), ivec2(-2, 0), ivec2(0, 2), ivec2(0, -2));
        float oSum = 0.0;
        float oCnt = 0.0;
        for (int i = 0; i < 4; i++)
        {
            vec4 nb = texelFetch(uFlObstacle, clamp(c0 + card[i], ivec2(0), ivec2(511)), 0);
            if (nb.a >= -0.5 && !isnan(nb.b) && !isinf(nb.b))
            {
                oSum += clamp(nb.b, 0.0, 1.0);
                oCnt += 1.0;
            }
        }
        openness = mix(1.0, oCnt > 0.5 ? (oSum / oCnt) : 0.0, mask);
    }
    return (isnan(e) || isinf(e)) ? 0.0 : e * mask;
}

/// Organic multi-octave lacy cellular sea-foam web for shorelines, pilings, wakes, and breaking whitecaps.
float CxFlFoamLace(vec2 p, vec2 drift, float t)
{
    float f0 = fract(t * 0.14);
    float f1 = fract(t * 0.14 + 0.5);
    float blend = abs(2.0 * f0 - 1.0);
    vec2 p0 = p - drift * (f0 * 1.4);
    vec2 p1 = p - drift * (f1 * 1.4) + vec2(3.1, 4.7);

    // Three non-commensurate rotated octaves break up grid repetition into fine sea-foam webs & bubbles.
    const mat2 rotA = mat2(0.80, -0.60, 0.60, 0.80);
    const mat2 rotB = mat2(0.45, 0.893, -0.893, 0.45);
    float c0 = texture(uNoise, p0 * 0.28).r * 0.34
             + texture(uNoise, (rotA * p0) * 0.78).r * 0.38
             + texture(uNoise, (rotB * p0) * 2.05).r * 0.28;
    float c1 = texture(uNoise, p1 * 0.28).r * 0.34
             + texture(uNoise, (rotA * p1) * 0.78).r * 0.38
             + texture(uNoise, (rotB * p1) * 2.05).r * 0.28;
    float raw = mix(c0, c1, blend);
    float web = 1.0 - abs(raw * 2.0 - 1.0);
    return clamp(mix(raw, web * web, 0.66), 0.0, 1.0);
}

vec2 CxFlHash22(vec2 p)
{
    p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
    return fract(sin(p) * 43758.5453123);
}

/// Exact Euclidean bisector distance to the nearest Voronoi cell wall plus analytic height gradient
/// pointing toward the wall crest (zero texture fetches, zero dFdx/dFdy quad artifacts).
float CxFlVoronoiEdge(vec2 p, out vec2 edgeGrad)
{
    vec2 n = floor(p);
    vec2 f = fract(p);

    vec2 mg = vec2(0.0);
    vec2 mr = vec2(0.0);
    float md = 8.0;
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            vec2 g = vec2(float(i), float(j));
            vec2 o = CxFlHash22(n + g);
            vec2 r = g + o - f;
            float d = dot(r, r);
            if (d < md)
            {
                md = d;
                mr = r;
                mg = g;
            }
        }
    }

    float minEdge = 8.0;
    edgeGrad = vec2(0.0);
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            vec2 g = vec2(float(i), float(j));
            if (dot(g - mg, g - mg) < 0.01) continue;
            vec2 o = CxFlHash22(n + g);
            vec2 r = g + o - f;
            vec2 diff = r - mr;
            float dl = length(diff);
            if (dl > 1e-4)
            {
                vec2 dir = diff / dl;
                float edgeD = dot(0.5 * (mr + r), dir);
                if (edgeD < minEdge)
                {
                    minEdge = edgeD;
                    edgeGrad = dir;
                }
            }
        }
    }
    return minEdge;
}

/// Physical 3D cellular sea foam surface: 2-scale domain-warped Voronoi bubble webs with
/// smooth fade-in/out opacity across density, wispy lacy filaments, subsurface bubble cloud,
/// analytic pillow relief, and wet glint sparkle.
void CxFlFoamSurface(vec2 worldP, vec2 drift, float t, float foot, float density,
                     out float cover, out float relief, out vec2 bumpGrad, out float sparkle, out float subCloud)
{
    float d = clamp(density, 0.0, 1.25);
    float d01 = clamp(d, 0.0, 1.0);
    float f0 = fract(t * 0.14);
    float f1 = fract(t * 0.14 + 0.5);
    // 1.0 at f0=0 hides p0 reset (100% p1); 0.0 at f0=0.5 hides p1 reset (100% p0).
    float blend = 0.5 + 0.5 * cos(6.2831853 * f0);

    vec2 p0 = worldP - drift * (f0 * 1.6);
    vec2 p1 = worldP - drift * (f1 * 1.6) + vec2(4.7, 2.9);

    // Organic domain warp breaks up straight Voronoi facets into swirling liquid bubble webs.
    vec2 w0 = (vec2(texture(uNoise, p0 * 0.36).r, texture(uNoise, p0 * 0.36 + vec2(5.3, 1.7)).r) - 0.5) * 0.58;
    vec2 w1 = (vec2(texture(uNoise, p1 * 0.36).r, texture(uNoise, p1 * 0.36 + vec2(2.9, 6.1)).r) - 0.5) * 0.58;

    float dPow = pow(d01, 0.92);
    float wMacro = mix(0.020, 0.19, dPow);
    float wMed   = mix(0.022, 0.17, dPow);

    // Macro cellular bubble web (~0.74 m cells), thresholded per phase before crossfade so thin strands never pulse.
    vec2 gM0, gM1;
    float eM0 = CxFlVoronoiEdge((p0 + w0) * 1.35, gM0);
    float eM1 = CxFlVoronoiEdge((p1 + w1) * 1.35, gM1);
    float mNet0 = 1.0 - smoothstep(wMacro * 0.15, wMacro + 0.13, eM0);
    float mNet1 = 1.0 - smoothstep(wMacro * 0.15, wMacro + 0.13, eM1);
    float macroNet = mix(mNet0, mNet1, blend);
    vec2 gradMacro = mix(gM0 * mNet0, gM1 * mNet1, blend);

    // Medium fine filigree bubble web (~0.29 m cells), AA-faded out at distance.
    float medAA = 1.0 - smoothstep(0.11, 0.20, foot);
    float medNet = 0.0;
    vec2 gradMed = vec2(0.0);
    if (medAA > 1e-3)
    {
        const mat2 rotA = mat2(0.80, -0.60, 0.60, 0.80);
        vec2 gS0, gS1;
        float eS0 = CxFlVoronoiEdge((rotA * (p0 + w0 * 0.55)) * 3.40, gS0);
        float eS1 = CxFlVoronoiEdge((rotA * (p1 + w1 * 0.55)) * 3.40, gS1);
        float sNet0 = 1.0 - smoothstep(wMed * 0.15, wMed + 0.13, eS0);
        float sNet1 = 1.0 - smoothstep(wMed * 0.15, wMed + 0.13, eS1);
        medNet = mix(sNet0, sNet1, blend) * medAA;
        gradMed = (transpose(rotA) * mix(gS0 * sNet0, gS1 * sNet1, blend)) * medAA;
    }

    // Phase-locked cloud/breakup/micro-bubble grain & wet glint texture (derivative-AA faded by foot).
    float micAA = 1.0 - smoothstep(0.06, 0.20, foot);
    float fizAA = 1.0 - smoothstep(0.04, 0.22, foot);
    float cloudN = mix(texture(uNoise, p0 * 0.42).r, texture(uNoise, p1 * 0.42).r, blend) * 0.62
                 + mix(texture(uNoise, p0 * 1.15 + vec2(1.7, 3.1)).r,
                       texture(uNoise, p1 * 1.15 + vec2(1.7, 3.1)).r, blend) * 0.38;
    float breakN = mix(texture(uNoise, p0 * 1.85 + vec2(4.1, 2.3)).r,
                       texture(uNoise, p1 * 1.85 + vec2(4.1, 2.3)).r, blend);
    float nMic = mix(texture(uNoise, p0 * 6.5).r, texture(uNoise, p1 * 6.5).r, blend);
    float microNoise = mix(0.5, nMic, micAA);
    float fineFizz = mix(0.5, mix(texture(uNoise, p0 * 15.0).r, texture(uNoise, p1 * 15.0).r, blend), fizAA);

    // Layer 1: Soft translucent subsurface aerated bubble cloud (fades in earliest and out last).
    subCloud = clamp(smoothstep(0.02, 0.72, d01) * (0.38 + 0.62 * cloudN) * 0.44, 0.0, 0.44);

    // Layer 2: Gradual wispy misty veil + feathered lacy spiderweb filaments (no hard binary cutout).
    float fadeEnv = smoothstep(0.02, 0.62, d01);
    float webRaw = max(macroNet * (0.40 + 0.60 * breakN),
                       medNet * (0.32 + 0.68 * macroNet) * smoothstep(0.08, 0.48, d01));
    float mistVeil = smoothstep(0.05, 0.78, d01) * (0.20 + 0.55 * cloudN) * (0.25 + 0.75 * macroNet) * 0.30;
    float laceMask = smoothstep(0.14, 0.74, webRaw * (0.56 + 0.60 * microNoise));
    float laceCover = laceMask * mix(0.22, 0.70, fadeEnv) * smoothstep(0.02, 0.26, d01);

    // Layer 3: Dense frothy bright mounds strictly at intense fresh crest/impact cores.
    float clumpCore = smoothstep(0.52, 1.02, d + (microNoise - 0.5) * 0.36) * smoothstep(0.42, 0.88, d01);
    float baseCover = max(laceCover, mistVeil);
    cover = clamp(mix(baseCover, 0.84, clumpCore * 0.86), 0.0, 0.86);
    relief = clamp(clumpCore * 0.68 + webRaw * (0.30 + 0.20 * fadeEnv) + (microNoise - 0.42) * 0.28, 0.0, 1.0);
    bumpGrad = (gradMacro * 0.46 + gradMed * 0.30) * (0.32 + 0.68 * relief);
    sparkle = smoothstep(0.68, 0.92, fineFizz) * cover * fizAA;
}

void main()
{
    CxDraw d = uDraw[vDraw];
    if (uViz == 4) { frag = vec4(0.0, 0.0, 1.0, 1.0); fragReact = 0.0; return; }

    vec3 baseNrm = normalize(vNrm);
    float flatFactor = smoothstep(0.76, 0.96, abs(baseNrm.z));

    // Screen derivatives of the material UV and of the undisplaced world XY, taken before any branch: together
    // they turn a world-space offset (a flow drift, a wave's lean) into the UV offset that moves the texture by it.
    vec2 texDx = dFdx(vUV), texDy = dFdy(vUV);
    vec2 texWx = dFdx(vBaseXY), texWy = dFdy(vBaseXY);

    vec3 V = normalize(uEyePos - vWorld);
    float viewDist = length(uEyePos - vWorld);
    float baseNdotV = max(dot(baseNrm, V), 0.0);

    float simT = uFlTime.y > 0.0 ? uFlTime.y : CxClock() * 0.001;
    float areaWindLen = length(uAreaWind.xy);
    float windMag = max(uFlWind.z, areaWindLen);
    vec2 windDir = dot(uFlWind.xy, uFlWind.xy) > 1e-4
        ? normalize(uFlWind.xy)
        : (areaWindLen > 1e-3 ? uAreaWind.xy / areaWindLen : vec2(0.82, 0.57));

    vec2 screenUv = clamp(gl_FragCoord.xy * uPixel.xy, vec2(0.001), vec2(0.999));
    vec3 posView = (uView * vec4(vWorld, 1.0)).xyz;
    vec3 viewToSurf = normalize(posView);
    float surfViewZ = max(-posView.z, 0.05);
    float screenBedZ = CxMarchZ(uFbDepth, uNearFar, screenUv);
    float rawDepth = max(screenBedZ - surfViewZ, 0.0);

    // ---- 1. Resolve MTR River / Fluid Flow Field (UV / Local / World + Optional Flowmap) ----
    bool fftReady = (uFlCounts.z & 4) != 0;
    bool obsReady = (uFlCounts.z & 8) != 0;
    int flMode = int(uFlFlowTune.z + 0.5);
    bool isWaterfall = flMode == 4;
    // Backfaces of horizontal/mixed water tiles are only legitimately visible when the camera is
    // genuinely submerged under that same water tier (Snell's window). Reject backfaces viewed from
    // dry land, from a lower waterfall tier, or from tile wings buried inside dry cliff banks.
    if (!gl_FrontFacing && !isWaterfall)
    {
        if (uEyePos.z >= vWorld.z + 0.15) discard;
        if (obsReady)
        {
            vec2 eyeUv = CxFluidObsUv(uEyePos.xy);
            if (CxFluidObsMask(eyeUv) > 1e-4)
            {
                ivec2 etc = clamp(ivec2(floor(eyeUv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
                vec4 eyeObs = texelFetch(uFlObstacle, etc, 0);
                if (eyeObs.a < -0.5 || abs(vWorld.z - eyeObs.r) > 0.65)
                    discard;
            }
            vec2 sUv = CxFluidObsUv(vWorld.xy);
            if (CxFluidObsMask(sUv) > 1e-4)
            {
                vec2 sfc = clamp(sUv * CX_FL_OBS_RES - 0.5, vec2(0.0), vec2(CX_FL_OBS_RES - 1.001));
                ivec2 sc0 = ivec2(floor(sfc));
                bool anyWet = texelFetch(uFlObstacle, sc0, 0).a >= -0.5
                           || texelFetch(uFlObstacle, sc0 + ivec2(1, 0), 0).a >= -0.5
                           || texelFetch(uFlObstacle, sc0 + ivec2(0, 1), 0).a >= -0.5
                           || texelFetch(uFlObstacle, sc0 + ivec2(1, 1), 0).a >= -0.5;
                if (!anyWet) discard;
            }
        }
    }
    if (gl_FrontFacing && !isWaterfall && obsReady && CxFlInHull(vWorld, vWorld.z - vDispZ, V, viewDist)) discard;
    // Per-material matter (cx_fluid_viscosity / cx_fluid_thickness): a viscous liquid carries no riffles
    // and whips up no foam; a thick one hides what lies under it however shallow it is.
    float matVisc = clamp(uFlMatter.x, 0.0, 1.0);
    float matThick = clamp(uFlMatter.y, 0.0, 1.0);
    float matTex = uFlMatter.w < 0.0 ? matThick : clamp(uFlMatter.w, 0.0, 1.0);
    float flowTurb = clamp(uFlFlowTune.x, 0.0, 2.0) * (1.0 - matVisc);
    float flowFoamMult = clamp(uFlFlowTune.y, 0.0, 2.0) * (1.0 - matVisc);
    bool hasFlowMap = !isWaterfall && uFlFlowTune.w > 0.5;
    float baseFlowSpd = isWaterfall ? 0.0 : max(uFlFlow.z, 0.0);
    bool hasAuthFlow = !isWaterfall && (baseFlowSpd > 0.01 || hasFlowMap);

    // Unified waterfall weight: 1.0 for dedicated waterfall runs (flMode == 4) and smoothly 0->1
    // across curved crests and vertical curtains on mixed AlloyClass.Water tiles (e.g. tno01_b82_01).
    float fallW = isWaterfall ? 1.0 : (1.0 - flatFactor);
    int wfIdx = -1;
    float fallTopZ = vWorld.z;
    float fallBotZ = vWorld.z - 1.0;
    float fallSpd = 1.25;
    float tFall = 0.0;
    vec2 fallUV = vec2(0.0);
    float wfRibbon = 0.0;
    if (fallW > 0.005)
    {
        if (isWaterfall)
        {
            fallTopZ = uFlFlow.x;
            fallBotZ = uFlFlow.y;
            fallSpd = clamp(uFlFlow.z, 0.75, 2.8);
            int idx = int(uFlFlowTune.w + 0.5);
            if (idx >= 0 && idx < uFlFallCtrl.x) wfIdx = idx;
            float fallDrop = max(fallTopZ - fallBotZ, 0.35);
            tFall = clamp((fallTopZ - vWorld.z) / fallDrop, 0.0, 1.0);
        }
        else if (uFlFallCtrl.x > 0)
        {
            int fallCount = min(uFlFallCtrl.x, CX_FLUID_MAX_WATERFALLS);
            float bestD2 = 3.5 * 3.5;
            for (int f = 0; f < fallCount; f++)
            {
                vec4 meta = uFlFallMeta[f];
                if (vWorld.z < meta.y - 1.0 || vWorld.z > meta.x + 0.6) continue;
                float segT;
                vec2 cp = CxFlClosestOnSeg(vWorld.xy, uFlFallSeg[f].xy, uFlFallSeg[f].zw, segT);
                vec2 diff = vWorld.xy - cp;
                float d2 = dot(diff, diff);
                if (d2 < bestD2)
                {
                    bestD2 = d2;
                    wfIdx = f;
                }
            }
            if (wfIdx >= 0)
            {
                vec4 meta = uFlFallMeta[wfIdx];
                fallTopZ = meta.x;
                fallBotZ = meta.y;
                float fallDrop = max(fallTopZ - fallBotZ, 0.35);
                fallSpd = clamp(sqrt(2.0 * 9.81 * fallDrop) * 0.26, 0.85, 2.8);
                tFall = clamp((fallTopZ - vWorld.z) / fallDrop, 0.0, 1.0);
            }
            else
            {
                tFall = clamp(1.0 - abs(baseNrm.z), 0.0, 1.0);
            }
        }
        else
        {
            tFall = clamp(1.0 - abs(baseNrm.z), 0.0, 1.0);
        }
    }

    // In auto mode (0), gate river behavior by basin openness: once openness reaches open harbor/sea
    // range (>= 0.58), stop reading river-specific data (flow field, flowmap, river ripples/foam) so
    // shared single-material tilesets keep oceans as oceans while narrow channels flow as rivers.
    float riverW = flMode == 2 ? 1.0 : 0.0;
    if (flMode == 0 && hasAuthFlow)
    {
        if (flatFactor <= 0.01)
        {
            riverW = 1.0;
        }
        else if (obsReady)
        {
            float preOpen;
            vec2 preWallN;
            CxFlObsSample(vBaseXY, vWorld.z - vDispZ, false, preOpen, preWallN);
            riverW = 1.0 - smoothstep(0.18, 0.58, preOpen);
        }
        else
        {
            riverW = 0.0;
        }
    }

    vec2 flowDir = vec2(0.0);
    float flowSpeed = 0.0;
    float flowMapFoam = 0.0;

    if (hasAuthFlow && riverW > 1e-3)
    {
        vec2 localFlowDir = uFlFlow.xy;
        float speedScale = 1.0;
        if (hasFlowMap)
        {
            vec4 fm = texture(uFlFlowMap, vUV);
            vec2 fmDir = fm.rg * 2.0 - 1.0;
            float fmLen = length(fmDir);
            if (fmLen > 0.05)
            {
                localFlowDir = fmDir / fmLen;
                speedScale = fm.b * 2.0;
                if (baseFlowSpd <= 0.01) baseFlowSpd = 1.25;
            }
            flowMapFoam = clamp(fm.a, 0.0, 1.0);
        }

        int flowSpace = int(uFlFlow.w + 0.5);
        vec2 worldFlowDir = vec2(0.0);
        if (flowSpace == 0)
        {
            // Channel mode (default): sample baked 2D Laplace potential-flow velocity field so rivers
            // bend smoothly around banks, peninsulas, and piers with zero NWN tile-rotation seams.
            vec2 fUv = CxFluidObsUv(vBaseXY);
            float fMask = CxFluidObsMask(fUv);
            vec2 fallbackDir = dot(localFlowDir, localFlowDir) > 1e-4 ? localFlowDir : vec2(0.70710678, -0.70710678);
            if ((uFlCounts.z & 8) != 0 && fMask > 1e-3)
            {
                vec4 cf = textureLod(uFlFlowField, clamp(fUv, vec2(0.004), vec2(0.996)), 0.0);
                if (!any(isnan(cf)) && !any(isinf(cf)) && dot(cf.xy, cf.xy) > 1e-4)
                {
                    worldFlowDir = mix(fallbackDir, normalize(cf.xy), fMask);
                    speedScale *= mix(1.0, clamp(cf.z, 0.72, 1.32), fMask);
                }
                else
                {
                    worldFlowDir = fallbackDir;
                }
            }
            else
            {
                worldFlowDir = fallbackDir;
            }
        }
        else if (flowSpace == 2)
        {
            worldFlowDir = localFlowDir;
        }
        else if (flowSpace == 1)
        {
            vec3 dW = mat3(d.model) * vec3(localFlowDir, 0.0);
            worldFlowDir = dW.xy;
        }
        else
        {
            // space == 3 (explicit UV ribbon): screen-space cotangent frame for custom curved ribbon meshes.
            vec3 dPdx = dFdx(vWorld);
            vec3 dPdy = dFdy(vWorld);
            vec2 dUdx = dFdx(vUV);
            vec2 dUdy = dFdy(vUV);
            float det = dUdx.x * dUdy.y - dUdx.y * dUdy.x;
            if (abs(det) > 1e-8)
            {
                float invDet = 1.0 / det;
                vec2 tXY = (dPdx.xy * dUdy.y - dPdy.xy * dUdx.y) * invDet;
                vec2 bXY = (-dPdx.xy * dUdy.x + dPdy.xy * dUdx.x) * invDet;
                float tL = length(tXY);
                float bL = length(bXY);
                if (tL > 1e-5) tXY /= tL;
                if (bL > 1e-5) bXY /= bL;
                worldFlowDir = tXY * localFlowDir.x + bXY * localFlowDir.y;
            }
            else
            {
                vec3 dW = mat3(d.model) * vec3(localFlowDir, 0.0);
                worldFlowDir = dW.xy;
            }
        }
        float wfl = length(worldFlowDir);
        if (wfl > 1e-4)
        {
            flowDir = worldFlowDir / wfl;
            flowSpeed = clamp(baseFlowSpd * speedScale, 0.0, 8.0) * riverW;
        }
        flowMapFoam *= riverW;
    }

    // ---- 1b. Smooth Anti-Aliased Liquid Normal (Wind/Fetch FFT + River Currents + Ripples) --
    float foot = max(length(fwidth(vBaseXY)), 1e-4);

    // Sample live 128x128 NS + vorticity velocity clipmap ONCE (direct fetch avoids border double-attenuation)
    // before computing drift / foamWarp so lace patterns physically rotate and travel with eddies.
    vec2 nsVel = vec2(0.0);
    float nsVort = 0.0;
    float nsW = 0.0;
    float nsEdge = 0.0;
    vec2 nsUv = vec2(0.0);
    if ((uFlCounts.z & 32) != 0 && flatFactor > 0.01)
    {
        nsUv = CxFluidUv(vWorld.xy);
        nsEdge = CxFluidEdgeMask(nsUv);
        if (nsEdge > 1e-4)
        {
            vec4 nsRaw = textureLod(uFlVel, clamp(nsUv, vec2(0.004), vec2(0.996)), 0.0);
            if (!any(isnan(nsRaw)) && !any(isinf(nsRaw)))
            {
                nsVel = nsRaw.xy;
                nsVort = abs(nsRaw.z) * nsEdge;
                nsW = nsEdge * clamp(nsRaw.w, 0.0, 1.0);
            }
        }
    }
    float nsSpd = length(nsVel);

    // Sample obstacle proximity, basin fetch openness & wall normal ONCE (zero extra fetches in the foam stage).
    vec2 windDrift = windDir * (0.14 + 0.14 * min(windMag, 2.0));
    vec2 drift = flowSpeed > 0.05
        ? mix(windDrift, flowDir * clamp(flowSpeed * 0.65, 0.20, 2.2), riverW)
        : windDrift;
    float nsDriftW = nsW * smoothstep(0.06, 0.55, nsSpd);
    drift = mix(drift, nsVel * 0.90, nsDriftW);
    vec2 foamWarp = CxFlFoamWarp(vBaseXY, drift, simT);
    float openness = 1.0;
    vec2 obsWallN = vec2(0.0);
    bool wantWallN = flowSpeed > 0.35 || flowMapFoam > 0.05;
    float obsEdge = (obsReady && flatFactor > 0.01) ? CxFlObsSample(vWorld.xy + foamWarp * 0.65, vWorld.z - vDispZ, wantWallN, openness, obsWallN) : 0.0;

    // Bank friction: river flow runs fastest along the center channel and slows naturally along banks & rocks.
    float bankSlow = mix(1.0, 0.42, obsEdge);
    float effFlowSpeed = flowSpeed * bankSlow;

    vec2 staticFlowDir = flowDir;
    bool isChannelSpace = int(uFlFlow.w + 0.5) == 0;
    if (riverW > 1e-3 && isChannelSpace && nsW > 1e-3)
    {
        vec2 liveVel = mix(flowDir * effFlowSpeed, nsVel, nsW);
        float liveSpd = length(liveVel);
        if (liveSpd > 0.02)
        {
            flowDir = liveVel / liveSpd;
            effFlowSpeed = clamp(liveSpd, 0.0, 6.0);
        }
        else
        {
            effFlowSpeed = 0.0;
        }
    }
    float effFlowTurb = clamp(flowTurb + nsVort * 0.14, 0.2, 2.4);

    float oceanGate = 1.0 - riverW;
    float effOpenness = flMode == 1 ? 0.0
                      : flMode == 2 ? 0.0
                      : flMode == 3 ? 1.0
                      : openness * oceanGate;
    float slopeOpen = flMode == 1 ? 0.0
                    : flMode == 2 ? 0.0
                    : mix(0.025, 1.0, effOpenness) * oceanGate;

    float sx0 = 0.0, sy0 = 0.0;
    float sx1 = 0.0, sy1 = 0.0;
    float detailAA = (1.0 - smoothstep(34.0, 110.0, viewDist)) * (1.0 - smoothstep(0.08, 0.40, foot));

    if (fftReady && flatFactor > 0.01 && slopeOpen > 1e-3)
    {
        vec2 uv0 = vBaseXY / max(uFlOcean.x, 1.0);
        vec2 uv1 = vBaseXY / max(uFlOcean.y, 1.0);
        vec4 c0n = texture(uFlOceanC0N, uv0); // (sx0, sy0, Vx0, Vy0) -- sx0/sy0 already Jacobian-corrected!
        vec4 c1  = texture(uFlOceanC1,  uv1); // (Dz1, Sx1, Sy1, Vz0)
        if (!any(isnan(c0n)) && !any(isinf(c0n)))
        {
            sx0 = c0n.x * slopeOpen;
            sy0 = c0n.y * slopeOpen;
        }
        if (!any(isnan(c1)) && !any(isinf(c1)))
        {
            sx1 = c1.y * (detailAA * slopeOpen);
            sy1 = c1.z * (detailAA * slopeOpen);
        }
    }

    // Smooth wind- & fetch-scaled surface ripples (suppressed on calm/river areas in favor of river current ripples).
    vec2 capSlope = (flatFactor > 0.01 && flMode != 1 && flMode != 2 && oceanGate > 1e-3)
        ? CxFlCapillarySlope(vBaseXY, simT, windDir, windMag, effOpenness, viewDist, foot) * oceanGate
        : vec2(0.0);
    if (flatFactor > 0.01 && effFlowSpeed > 0.03)
    {
        capSlope += CxFlRiverSlope(vBaseXY, simT, flowDir, effFlowSpeed, effFlowTurb, viewDist, foot);
    }
    else if (flatFactor > 0.01 && nsW > 1e-3)
    {
        vec2 wakeVel = nsVel * nsEdge;
        float wakeSpd = length(wakeVel);
        if (wakeSpd > 0.07)
            capSlope += CxFlRiverSlope(vBaseXY, simT, wakeVel / wakeSpd,
                                       clamp((wakeSpd - 0.07) * 1.25, 0.0, 3.0),
                                       clamp(0.95 + nsVort * 0.38, 0.95, 2.3), viewDist, foot);
    }

    // Rankine vortex funnel dimple normal: h = -k * omega^2 => slope = -k * grad(omega^2).
    if (flatFactor > 0.01 && nsW > 1e-3 && (nsVort > 0.28 || nsSpd > 0.25))
    {
        const float nsStep = 1.0 / 256.0;
        float wL = textureLod(uFlVel, clamp(nsUv - vec2(nsStep, 0.0), vec2(0.004), vec2(0.996)), 0.0).z;
        float wR = textureLod(uFlVel, clamp(nsUv + vec2(nsStep, 0.0), vec2(0.004), vec2(0.996)), 0.0).z;
        float wD = textureLod(uFlVel, clamp(nsUv - vec2(0.0, nsStep), vec2(0.004), vec2(0.996)), 0.0).z;
        float wU = textureLod(uFlVel, clamp(nsUv + vec2(0.0, nsStep), vec2(0.004), vec2(0.996)), 0.0).z;
        if (!isnan(wL) && !isnan(wR) && !isnan(wD) && !isnan(wU))
        {
            float nsDx = max(uFlOrigin.z * nsStep, 0.08);
            vec2 vortGrad = vec2(wR * wR - wL * wL, wU * wU - wD * wD) * (0.5 / nsDx);
            capSlope += clamp(-vortGrad * (0.0065 * nsW), vec2(-0.22), vec2(0.22));
        }
    }

    // Local interactive backwash/wading ripple finite-difference slope from uFlSim.r.
    float ripEdge;
    vec4 ripC = CxFluidRead(uFlSim, vWorld.xy, ripEdge);
    if (any(isnan(ripC)) || any(isinf(ripC))) ripC = vec4(0.0);

    float ripSx = 0.0, ripSy = 0.0;
    // Skip 4-tap finite-difference ripple slope on calm open water (~95% of pixels) where disturbance energy is zero.
    if (ripEdge > 1e-3 && flatFactor > 0.01 && ripC.a > 0.005)
    {
        vec2 rUv = CxFluidUv(vWorld.xy);
        float texStep = max(uFlShift.w, 1.0 / 256.0);
        float inv2Dx = 0.5 / max(uFlTime.z, 0.04);
        float hL = textureLod(uFlSim, clamp(rUv - vec2(texStep, 0.0), vec2(0.002), vec2(0.998)), 0.0).r;
        float hR = textureLod(uFlSim, clamp(rUv + vec2(texStep, 0.0), vec2(0.002), vec2(0.998)), 0.0).r;
        float hD = textureLod(uFlSim, clamp(rUv - vec2(0.0, texStep), vec2(0.002), vec2(0.998)), 0.0).r;
        float hU = textureLod(uFlSim, clamp(rUv + vec2(0.0, texStep), vec2(0.002), vec2(0.998)), 0.0).r;
        if (!isnan(hL) && !isnan(hR) && !isnan(hD) && !isnan(hU))
        {
            ripSx = (hR - hL) * inv2Dx * ripEdge;
            ripSy = (hU - hD) * inv2Dx * ripEdge;
        }
    }

    // Distant spell shockwaves outside the local clipmap still register cleanly.
    if (flatFactor > 0.1 && ripEdge < 0.9 && uImpScale.z > 0.0 && (uImpCounts.x > 0 || uImpCounts.y > 0))
    {
        const float epsImp = 0.08;
        float i0 = CxImpWaterRipple(vWorld);
        float ix = CxImpWaterRipple(vWorld + vec3(epsImp, 0.0, 0.0)) - i0;
        float iy = CxImpWaterRipple(vWorld + vec3(0.0, epsImp, 0.0)) - i0;
        float farW = (1.0 - ripEdge) * (1.0 / epsImp);
        ripSx += ix * farW;
        ripSy += iy * farW;
    }

    vec2 oceanSlope = vec2(sx0 + sx1 + capSlope.x + ripSx, sy0 + sy1 + capSlope.y + ripSy);
    float sLen = length(oceanSlope);
    if (sLen > 1.25) oceanSlope *= 1.25 / sLen;
    vec3 oceanN = normalize(vec3(-oceanSlope.x, -oceanSlope.y, 1.0));

    // Blend shear-free waterfall ribbon normals cleanly on both standalone waterfalls and sloped/vertical
    // faces of mixed AlloyClass.Water tiles. Never project vWorld onto a varying vertex normal (which
    // shears by |vWorld| across curved lips); derive fallUV strictly from constant waterfall-frame axes!
    vec3 N = oceanN;
    if (fallW > 0.005)
    {
        vec3 surfT;
        vec3 surfB;
        if (wfIdx >= 0 && wfIdx < uFlFallCtrl.x)
        {
            vec4 wfMeta = uFlFallMeta[wfIdx];
            vec2 wfOut = dot(wfMeta.zw, wfMeta.zw) > 1e-4 ? normalize(wfMeta.zw) : vec2(0.0, 1.0);
            vec2 wfT = vec2(-wfOut.y, wfOut.x);
            vec2 relXY = vWorld.xy - uFlFallSeg[wfIdx].xy;
            // Arc-length downhill coordinate: strictly continuous across flat lip -> curve -> vertical curtain.
            fallUV = vec2(dot(relXY, wfT), dot(relXY, wfOut) + (fallTopZ - vWorld.z));

            vec3 tProj = vec3(wfT, 0.0) - baseNrm * dot(vec3(wfT, 0.0), baseNrm);
            surfT = dot(tProj, tProj) > 1e-5 ? normalize(tProj) : vec3(wfT, 0.0);
            surfB = normalize(cross(baseNrm, surfT));
            if (dot(surfB, vec3(wfOut, -1.0)) < 0.0) surfB = -surfB;
        }
        else
        {
            // Constant world-axis fallback when no plunge line matched: completely free of normal-shear.
            fallUV = vec2(vWorld.x * 0.70710678 - vWorld.y * 0.70710678,
                          -vWorld.z + (vWorld.x + vWorld.y) * 0.35);
            if (abs(baseNrm.z) < 0.99)
            {
                vec2 horizN = normalize(baseNrm.xy);
                surfT = vec3(-horizN.y, horizN.x, 0.0);
                surfB = normalize(cross(baseNrm, surfT));
                if (surfB.z > 0.0) { surfB = -surfB; surfT = -surfT; }
            }
            else
            {
                surfT = vec3(1.0, 0.0, 0.0);
                surfB = vec3(0.0, 1.0, 0.0);
            }
        }
        float fallFade = 1.0 - smoothstep(24.0, 72.0, viewDist);
        vec3 wfSample = CxFlWaterfallRibbons(fallUV, simT, fallSpd, tFall, 0.20 * fallFade * clamp(flowTurb, 0.5, 1.8));
        wfRibbon = wfSample.z;
        vec3 fallN = normalize(baseNrm - surfT * wfSample.x - surfB * wfSample.y);
        if (isWaterfall)
        {
            float lipBlend = flatFactor * (1.0 - smoothstep(0.0, 0.28, tFall)) * 0.60;
            N = normalize(mix(fallN, oceanN, lipBlend));
        }
        else
        {
            // Quadratic flatFactor suppresses horizontal ripples smoothly as water accelerates over the lip.
            N = normalize(mix(fallN, oceanN, flatFactor * flatFactor));
        }
    }

    // Active raindrop impact rings (Alloy weather.splash).
    float splashFade = 0.0;
    if (uSplash > 0.01 && flatFactor > 0.5)
        N = normalize(N + vec3(CxWeatherRipple(vWorld.xy, uSplash, CxWeatherImpactPx(vWorld, V), splashFade) * 0.65, 0.0));

    // Viscosity smooths the whole surface back toward its mesh normal: slow glossy swells instead of chop.
    if (matVisc > 0.001)
        N = normalize(mix(N, baseNrm, matVisc * 0.92));

    bool underView = !gl_FrontFacing && (uEyePos.z < vWorld.z + 0.15);
    vec3 upN = N;
    vec3 upBaseNrm = baseNrm;
    if (underView)
    {
        N = -N;
        baseNrm = -baseNrm;
        baseNdotV = max(dot(baseNrm, V), 0.0);
    }

    // Guard grazing-angle normals from turning away from the camera.
    if (dot(N, V) < 0.02)
        N = normalize(mix(N, baseNrm, 0.35));

    vec3 nView = normalize(mat3(uView) * N);
    vec3 baseNView = normalize(mat3(uView) * baseNrm);
    vec3 nRefrView = dot(nView, -viewToSurf) < 0.04 ? normalize(mix(baseNView, nView, 0.35)) : nView;

    // Preserve module/area liquid biome hue from average diffuse texture (exact same mip-20 average as stock water).
    vec4 baseTexel = textureLod(uTex, vec2(0.5), 20.0);
    vec4 waterBase = vec4(CxLinear(baseTexel.rgb), baseTexel.a);

    // cx_fluid_texture: the material's own diffuse texture as the liquid's body, carried by the liquid -- it leans
    // with the waves and drifts down the current in two half-cycle phases, so a flowing texture never stretches
    // and stays registered to its mesh on average.
    vec3 texBody = waterBase.rgb;
    if (matTex > 0.001)
    {
        float texDet = texWx.x * texWy.y - texWy.x * texWx.y;
        float texSpan = length(texWx) * length(texWy);
        // An upright or edge-on face has no world XY footprint to carry an offset: its texture fades to standing still.
        float texCarry = (texSpan > 1e-12 && abs(texDet) > 1e-12) ? smoothstep(0.004, 0.03, abs(texDet) / texSpan) : 0.0;
        if (texCarry <= 0.0) texDet = 1.0;
        vec2 texLean = N.xy * (0.30 * (1.0 - 0.6 * matVisc) * texCarry);
        vec2 texDrift = effFlowSpeed > 0.03 ? flowDir * (min(effFlowSpeed, 3.0) * texCarry) : vec2(0.0);
        const float texCycle = 0.25;
        float texPh = fract(simT * texCycle);
        vec2 texOff0 = texLean - texDrift * ((texPh - 0.5) / texCycle * 0.5);
        vec2 texOff1 = texLean - texDrift * ((fract(texPh + 0.5) - 0.5) / texCycle * 0.5);
        vec2 texS0 = vec2(texOff0.x * texWy.y - texOff0.y * texWy.x, texOff0.y * texWx.x - texOff0.x * texWx.y) / texDet;
        vec2 texS1 = vec2(texOff1.x * texWy.y - texOff1.y * texWy.x, texOff1.y * texWx.x - texOff1.x * texWx.y) / texDet;
        vec3 tex0 = textureGrad(uTex, vUV + texDx * texS0.x + texDy * texS0.y, texDx, texDy).rgb;
        vec3 texel = tex0;
        if (dot(texDrift, texDrift) > 1e-6)
        {
            vec3 tex1 = textureGrad(uTex, vUV + texDx * texS1.x + texDy * texS1.y, texDx, texDy).rgb;
            texel = mix(tex0, tex1, abs(2.0 * texPh - 1.0));
        }
        texBody = CxLinear(texel);
    }

    float clarity = clamp(uFlLook.x, 0.2, 3.0) * clamp(uFlMatter.z, 0.05, 3.0);
    float seaHue = CxFlSeaHue(waterBase.rgb);
    vec3 pureSigma = vec3(0.48, 0.21, 0.16);
    vec3 biomeSigma = -log(clamp(waterBase.rgb, vec3(0.08), vec3(0.96))) * 0.32;
    // Clear sea water takes the red out of the bed. Murky water hides it evenly, as stock water does: losing red
    // first would turn a brown bed green.
    float stockAlpha = clamp(waterBase.a, 0.0, 0.98);
    vec3 murkSigma = vec3(CX_FL_STOCK_SIGMA * stockAlpha / (1.0 - stockAlpha));
    vec3 liquidSigma = mix(murkSigma, mix(pureSigma, biomeSigma, 0.28), seaHue);
    // A thick material absorbs in its own colour rather than in water's.
    vec3 sigma = mix(liquidSigma, biomeSigma, matThick) / clarity;

    // ---- 2. Ray-Marched Refraction, True Reversed Depth & Beer-Lambert Absorption -----------
    float refrBedZ = screenBedZ;
    float waterDepth = rawDepth;
    float optPath = rawDepth / max(baseNdotV, 0.28);
    vec3 colorRefraction = vec3(0.0);
    if (!underView)
    {
        float minSigma = min(sigma.r, min(sigma.g, sigma.b));
        float estMaxTr = exp(-minSigma * optPath);
        if (estMaxTr < 0.025)
        {
            // Deep opaque water (<2.5% seabed transmittance): skip the multi-step depth ray march.
            colorRefraction = texture(uFbColor, screenUv).rgb;
        }
        else
        {
            vec3 vRefr = refract(viewToSurf, nRefrView, 1.0 / 1.33333);
            vec3 vRefrFlat = refract(viewToSurf, baseNView, 1.0 / 1.33333);
            float shallowRefrScale = smoothstep(0.02, 0.26, rawDepth);
            vRefr = normalize(viewToSurf + (vRefr - vRefrFlat) * shallowRefrScale);

            int refrIter = rawDepth < 0.35 ? 2 : 3;
            vec4 refrCoords = CxRayIntersect(uFbDepth, uProj, uNearFar, posView, vRefr, rawDepth, CX_FL_REFR_MAX, refrIter);
            float refrMod = clamp(1.0 + 10.0 * refrCoords.w, 0.0, 1.0) * shallowRefrScale;
            vec2 refrUv = clamp(mix(screenUv, refrCoords.xy, refrMod), vec2(0.001), vec2(0.999));

            // Guard against refracting above-water foreground objects (stone quays, piers, characters).
            refrBedZ = CxMarchZ(uFbDepth, uNearFar, refrUv);
            if (refrBedZ <= surfViewZ + 0.01)
            {
                refrUv = screenUv;
                refrBedZ = screenBedZ;
            }

            waterDepth = max(refrBedZ - surfViewZ, 0.0);
            optPath = waterDepth / max(baseNdotV, 0.28);
            colorRefraction = texture(uFbColor, refrUv).rgb;
        }
    }

    // Keep falling curtains visibly filled with aerated aqua-emerald water body from cliff wall to
    // cliff wall (effective optical thickness ~0.55..1.45 m) while still letting wet cliff rock behind
    // thinner spots refract softly through.
    float wfOptPath = clamp(optPath, 0.55, mix(1.45, 0.78, wfRibbon));
    float effOptPath = mix(optPath, wfOptPath, fallW);
    vec3 transmittance = exp(-sigma * effOptPath) * (1.0 - matThick);
    float rawTr = dot(transmittance, vec3(0.30, 0.50, 0.20));

    // ---- 3. Smooth Single-Lobe GGX Roughness with Toksvig AA & Analytic Sub-Pixel Floor -----
    // Unresolved sub-pixel capillary ripples convert into micro-roughness at distance instead of
    // snapping back to a flat mirror-smooth wax surface.
    float flowRoughGate = clamp(effFlowSpeed * 0.45 * flowTurb, 0.0, 0.85);
    float unresolvedCap = clamp(1.0 - detailAA, 0.0, 1.0)
                        * max(mix(0.25, 1.0, effOpenness) * clamp(0.45 + 0.55 * smoothstep(0.0, 1.6, windMag), 0.45, 1.0),
                              flowRoughGate);
    float rough = mix(0.028, 0.145, clamp(viewDist / 55.0, 0.0, 1.0));
    vec3 dNdx = dFdx(N);
    vec3 dNdy = dFdy(N);
    float nVar = clamp(dot(dNdx, dNdx) + dot(dNdy, dNdy), 0.0, 0.45);
    rough = sqrt(clamp(rough * rough + nVar * 0.22 + unresolvedCap * 0.024 + nsVort * 0.0045, 0.0012, 0.34));
    if (fallW > 0.01)
        rough = mix(rough, clamp(rough, 0.055, 0.18), fallW);
    if (uSplash > 0.01 && flatFactor > 0.5)
        rough = CxWeatherRippleRough(rough, splashFade, 0.85, uSplash);

    float NdotV = max(dot(N, V), 0.001);
    float sunRaw = clamp(dot(upN, uAreaDir), 0.0, 1.0);
    float sunVis = CxSunShadow(vWorld, upN, sunRaw, sunRaw);
    float bodyShW = underView ? 0.0 : CxFlBodyShadow(rawTr);
    float sunBodyVis = mix(1.0, sunVis, bodyShW);

    vec3 pointSpec;
    cxDiffShadow = bodyShW;
    vec3 pointDiffuse = CxClusteredLight(vWorld, upN, V, vDepth, 0.0, rough, 1.0, pointSpec);
    cxDiffShadow = 1.0;

    // Animated underwater caustics on submerged beds/walls, lit by BOTH sun AND harbor torches/fires.
    float causticGain = clamp(uFlLook.y, 0.0, 2.0);
    if (!underView && causticGain > 0.005 && rawTr > 0.04 && waterDepth > 0.04 && waterDepth < 4.5 && flatFactor > 0.35)
    {
        vec3 bedWorld = uEyePos + (vWorld - uEyePos) * (refrBedZ / surfViewZ);
        bedWorld.xy += N.xy * min(waterDepth * 0.28, 0.75);
        vec2 caustDrift = flowSpeed > 0.05 ? staticFlowDir * clamp(flowSpeed * 0.9, 0.4, 3.2) : windDir;
        vec3 cNet = CxFlCaustics(bedWorld.xy, simT, caustDrift, uAreaDir.xy);
        float cMask = smoothstep(0.04, 0.22, waterDepth) * (1.0 - smoothstep(1.9, 4.3, waterDepth));
        float sunHeight = smoothstep(0.02, 0.30, uAreaDir.z);
        vec3 cLight = uAreaDiffuse * (sunVis * sunHeight * 1.40) + pointDiffuse * 1.15 + uAreaAmbient * 0.24;
        colorRefraction += colorRefraction * cNet * cLight * (0.86 * causticGain * cMask * flatFactor)
                         + cNet * cLight * (0.14 * causticGain * cMask * flatFactor);
    }

    // ---- 4. High-Contrast Jewel-Like Deep Body Scatter & Emerald Crest SSS ------------------
    float sunWrap = max(dot(upBaseNrm, uAreaDir) + CX_FL_SSS_WRAP, 0.0) / (1.0 + CX_FL_SSS_WRAP);
    vec3 subsurfaceLight = (uAreaDiffuse * (sunWrap * sunBodyVis) + pointDiffuse + uAreaAmbient) * CX_FL_SSS_ENERGY;

    bool waterBorder = uBorderBox.z > 0.5
        && ((int(d.pbr.w) & CX_SLOT_BORDER) != 0
            || (d.emi.w >= 0.0
                && (uBorderBox.z >= 1.5 ? CxBorderDist(vWorld) > 0.0
                                        : (d.emi.w < 0.5 && CxBorderDist(d.model[3].xyz) > 0.0))));
    if (waterBorder && uBorderBox.z < 1.5) subsurfaceLight *= uBorderColor.rgb;

    // Rich photographic ocean body: luminous cerulean/teal in daylight for blue water. Any other hue (swamp, sewer,
    // blood, lava) keeps the texture's own average colour, as stock water draws it. Dark at night via subsurfaceLight.
    vec3 baseTint = clamp(waterBase.rgb, vec3(0.03), vec3(0.95));
    float seaBias = smoothstep(0.0, 0.18, max(baseTint.b, baseTint.g * 0.85) - baseTint.r * 0.85 + 0.12);
    vec3 shallowBody = mix(baseTint * vec3(0.86, 1.10, 1.12), vec3(0.045, 0.28, 0.34), 0.46 * seaBias);
    vec3 deepBody    = mix(baseTint * vec3(0.28, 0.50, 0.64), vec3(0.016, 0.115, 0.215), 0.68 * seaBias);
    shallowBody = mix(waterBase.rgb, shallowBody, seaHue);
    deepBody    = mix(waterBase.rgb * 0.75, deepBody, seaHue);
    float troughContrast = mix(0.78, 1.12, smoothstep(-0.22, 0.24, vDispZ));
    vec3 bodyAlbedo = mix(shallowBody, deepBody, smoothstep(0.32, 4.2, waterDepth)) * troughContrast;

    // Volumetric sunlit water-column scattering keeps midday seas vividly blue-teal even toward the horizon.
    float daySun = smoothstep(0.05, 0.35, uAreaDir.z);
    vec3 colScatter = mix(deepBody, shallowBody, 0.36) * uAreaDiffuse
                    * (sunBodyVis * daySun * 0.52 * (0.45 + 0.55 * NdotV));

    // Backlit emerald-jade subsurface glow on raised thin 3D FFT wave crests.
    float sssDot = clamp(dot(V, normalize(-uAreaDir + N * 0.45)), 0.0, 1.0);
    float sssView = sssDot * sssDot * sssDot;
    float sssCrest = smoothstep(0.05, 0.26, vDispZ) * smoothstep(0.15, 1.2, waterDepth) * flatFactor;
    if (fallW > 0.01)
    {
        // Luminous backlit emerald-teal glow through thin aerated falling sheets.
        float fallGlow = mix(0.24, 0.58, wfRibbon) * fallW * (0.45 + 0.55 * smoothstep(0.06, 0.34, tFall));
        sssCrest = max(sssCrest, fallGlow);
    }
    vec3 sssTint = mix(shallowBody * 1.5, vec3(0.022, 0.21, 0.19) + shallowBody * vec3(0.18, 0.78, 0.74), seaHue);
    vec3 sssLight = uAreaDiffuse * (sunBodyVis * (0.30 + 1.25 * sssView))
                  + pointDiffuse * 0.55
                  + uAreaAmbient * 0.12;
    vec3 sssCol = sssTint * sssLight * sssCrest * clamp(clarity * 0.52, 0.22, 1.0);

    // A textured body is lit as the plain surface it is in vanilla (sun, local lights, ambient), not as a
    // scattering water column, so the texture reads in its own colours under the waves and reflections.
    vec3 bodyLit = bodyAlbedo * subsurfaceLight + colScatter;
    if (matTex > 0.001)
    {
        vec3 texLight = uAreaDiffuse * (sunRaw * sunBodyVis) + pointDiffuse + uAreaAmbient;
        if (waterBorder && uBorderBox.z < 1.5) texLight *= uBorderColor.rgb;
        bodyLit = mix(bodyLit, texBody * texLight * troughContrast, matTex);
        sssCol *= 1.0 - matTex;
    }

    vec3 visTrans = transmittance * (1.0 - CxFogRevealFactor(vWorld, vDepth, d.ext2.w));
    vec3 colorLiquid = mix(bodyLit, colorRefraction, visTrans) + sssCol;

    // ---- 5. Rough-Surface Water Fresnel, Crisp Geometry SSR & Restrained Sky IBL ------------
    float om = 1.0 - NdotV;
    float om2 = om * om;
    float fresnel = 0.02 + 0.98 * (om2 * om2 * om);

    vec3 sunSpec = uAreaDiffuse * (sunRaw * sunVis) * CxSpecLobe(N, V, uAreaDir, rough, 1.0);
    vec3 rawDirectSpec = (sunSpec + pointSpec) * CxSpecBase(NdotV, rough);
    // Crisp HDR rolloff preserves sparkling firelight & sunlight specular highlights without white-out glare.
    vec3 directSpec = rawDirectSpec / (vec3(1.0) + rawDirectSpec * 0.32);

    vec3 Rworld = underView ? normalize(-V + N * 0.25) : reflect(-V, N);
    vec3 Rprobe = normalize(vec3(Rworld.xy, max(Rworld.z, 0.04)));
    vec3 probeRefl = vec3(0.0);
    if (uProbeMips > 0.0)
    {
        float pLod = clamp(rough * uProbeMips * 0.78, 0.0, max(uProbeMips - 1.0, 0.0));
        probeRefl = textureLod(uProbe, Rprobe, pLod).rgb * (clamp(uProbeGain, 0.50, 0.92) * 0.72);
    }
    vec3 sceneEnvRefl = vec3(0.0);
    if (uEnvOk != 0)
    {
        float envLod = clamp(rough * CX_FL_ENV_LOD_MOD + CX_FL_ENV_LOD_OFF, 0.0, CX_FL_ENV_LOD_MAX);
        vec3 envTexel = CxLinear(texture(uFlEnvMap, CxFlEnvCoords(nView, posView), envLod).rgb);
        vec3 envLight = uAreaAmbient * 0.68 + uAreaDiffuse * (sunRaw * 0.58) + pointDiffuse * 0.56;
        sceneEnvRefl = envLight * envTexel;
    }
    vec3 skyFallback;
    {
        float skyUp = clamp(Rprobe.z * 0.6 + 0.4, 0.0, 1.0);
        vec3 horizon = mix(uAreaAmbient * 0.65, uFogSkyColor * 0.70, 0.45);
        vec3 zenith  = uAreaAmbient * 0.78 + uAreaDiffuse * 0.14;
        skyFallback = mix(horizon, zenith, skyUp);
    }
    vec3 envFallback = uProbeMips > 0.0
        ? max(probeRefl, sceneEnvRefl * 0.28)
        : (uEnvOk != 0 ? sceneEnvRefl * 0.70 : skyFallback);

    vec3 colorReflection = envFallback;
    float ssrWeight = 0.0;
    vec3 vReflect = reflect(viewToSurf, nView);
    if (!underView && fresnel >= 0.055 && vReflect.z <= 0.78)
    {
        int reflIter = viewDist > 38.0 ? 4 : (viewDist > 18.0 ? 5 : 6);
        vec4 reflCoords = CxReflectionCoords(uFbDepth, uProj, uNearFar, posView, vReflect, rawDepth, reflIter);
        float reflMod = clamp(1.0 - reflCoords.w, 0.0, 1.0);
        if (reflMod > 0.001)
        {
            vec2 ruv = clamp(reflCoords.xy, vec2(0.001), vec2(0.999));
            vec2 edgeLo = smoothstep(vec2(0.0), vec2(0.05), reflCoords.xy);
            vec2 edgeHi = smoothstep(vec2(0.0), vec2(0.05), vec2(1.0) - reflCoords.xy);
            float edgeFade = edgeLo.x * edgeLo.y * edgeHi.x * edgeHi.y;

            vec3 ssrCol = texture(uFbColor, ruv).rgb;
            float reflDepth = -reflCoords.z;
            vec3 reflView = vec3((2.0 * ruv.x - 1.0) / uProj[0][0], (2.0 * ruv.y - 1.0) / uProj[1][1], -1.0) * reflDepth;
            reflMod *= edgeFade * (1.0 - CxFlFogAlpha(reflView, reflDepth));
            if (viewDist <= 26.0)
            {
                vec3 reflNormal = CxMarchNormal(uFbDepth, uProj, uNearFar, uPixel.xy, ruv);
                reflMod *= clamp(0.28 - 3.5 * dot(reflNormal, vReflect), 0.0, 1.0);
            }
            ssrWeight = clamp(reflMod, 0.0, 1.0);
            colorReflection = mix(envFallback, ssrCol, ssrWeight);
        }
    }

    // ---- 6. Multi-Source Physical 3D Cellular Sea Foam & Subsurface Aerated Bubbles -------
    float foamGain = clamp(uFlLook.z, 0.0, 2.0);
    float foamAlpha = 0.0;
    vec3 foamLit = vec3(0.0);
    float subBubble = 0.0;
    vec3 subBubbleCol = vec3(0.0);
    if (foamGain > 0.005)
    {
        // Domain-warped lookup of advected wall-impact/wake foam (uFlSim.b) erases all clipmap grid squares.
        // Gate 2D XY sim foam off vertical waterfall sheets (re-enabling near the plunge base tFall > 0.72)
        // so plunge-pool foam never smears vertically up the falling curtain.
        float advEdge;
        float advRaw = CxFluidRead(uFlSim, vWorld.xy + foamWarp, advEdge).b;
        if (isnan(advRaw) || isinf(advRaw)) advRaw = 0.0;
        if (fallW > 0.01)
            advRaw *= max(flatFactor, smoothstep(0.72, 0.94, tFall));

        // Open harbors/seas carry natural coastal collision foam around columns, pilings, and walls even in calm wind,
        // growing stronger with wind gusts, while narrow creeks and small ponds (openness ~ 0) stay clean and clear.
        float openSurf = smoothstep(0.10, 0.55, effOpenness);
        float windBoost = mix(0.85, 1.35, smoothstep(0.0, 1.5, windMag));
        float surfEnergy = clamp(openSurf * windBoost, 0.0, 1.35);
        // True unrefracted 3D vertical water depth along the view ray keeps contact foam locked tightly
        // onto real scene geometry (ship hulls, quays, boulders) without refraction drift or 2.5D halos.
        float rayZScale = clamp((uEyePos.z - vWorld.z) / max(surfViewZ, 0.05), 0.25, 1.0);
        float vertDepth = rawDepth * rayZScale;
        float shoreBand = (1.0 - smoothstep(0.0, 0.36, vertDepth)) * flatFactor * min(surfEnergy, 1.0);
        // Disable static procedural corner/wall foam inside the live NS clipmap so calm corners stay clean
        // and only active wave impacts and wakes paint foam. An eddy paints none: spin aerates nothing.
        float staticContactGate = 1.0 - nsW;
        float contactMask = max(shoreBand, obsEdge * (0.82 * min(surfEnergy, 1.0))) * flatFactor * staticContactGate;

        // Automatic river whitewater: strictly where physics demands it — protruding rocks/piers facing
        // straight into a brisk current, shallow high-speed shoals/rapids, or author-painted flowmap foam.
        // Smooth parallel snowbanks/earth banks (dot(flowDir, -obsWallN) ~ 0) stay clean and crystal-clear!
        float riverFoamMask = 0.0;
        if ((flowSpeed > 0.35 || flowMapFoam > 0.05) && flatFactor > 0.01)
        {
            float hasWallN = dot(obsWallN, obsWallN) > 0.05 ? 1.0 : 0.0;
            float directHit = hasWallN > 0.5 ? smoothstep(0.45, 0.86, dot(flowDir, -obsWallN)) : 0.0;
            float rockCollar = smoothstep(0.32, 0.76, obsEdge) * directHit * smoothstep(0.95, 2.25, flowSpeed) * 0.72;
            float shallowRapids = (1.0 - smoothstep(0.04, 0.30, vertDepth))
                                * smoothstep(1.35, 2.75, effFlowSpeed) * clamp(flowTurb, 0.2, 2.0) * 0.45;
            float torrentStreaks = smoothstep(2.05, 3.80, effFlowSpeed) * clamp(flowTurb, 0.2, 2.0) * 0.32;
            riverFoamMask = clamp(max(max(rockCollar, shallowRapids), max(torrentStreaks, flowMapFoam))
                                  * flowFoamMult * flatFactor, 0.0, 1.15);
        }

        // Per-pixel persistent FFT whitecap & trailing wake field (covers entire open sea to the horizon).
        float seaFoam = 0.0;
        if (fftReady && openSurf > 0.01 && flatFactor > 0.01)
        {
            vec2 uvFoam = (vBaseXY + foamWarp * 0.45) / max(uFlOcean.x, 1.0);
            float pf = texture(uFlOceanC0, uvFoam).a;
            if (!isnan(pf) && !isinf(pf))
                seaFoam = clamp(pf, 0.0, 1.0) * openSurf;
        }

        // Plunge-pool impact foam collar & lively outward-drifting lacy whitewater apron on the lower
        // horizontal pool right where a waterfall hits, erasing the straight curtain-to-pool seam.
        float poolPlungeMask = 0.0;
        float poolPlungeCollar = 0.0;
        float poolPlungeLace = 0.0;
        if (flatFactor > 0.25 && uFlFallCtrl.x > 0)
        {
            int fallCount = min(uFlFallCtrl.x, CX_FLUID_MAX_WATERFALLS);
            for (int f = 0; f < fallCount; f++)
            {
                vec4 meta = uFlFallMeta[f];
                if (abs(vWorld.z - meta.y) > 0.65) continue;
                vec4 seg = uFlFallSeg[f];
                float segT;
                vec2 cp = CxFlClosestOnSeg(vWorld.xy, seg.xy, seg.zw, segT);
                vec2 off = vWorld.xy - cp;
                float d2 = dot(off, off);
                if (d2 > 3.2 * 3.2) continue;

                vec2 outDir = dot(meta.zw, meta.zw) > 1e-4 ? normalize(meta.zw) : vec2(0.0, 1.0);
                float fwd = dot(off, outDir);
                if (fwd < -0.95) continue;
                float dist = sqrt(max(d2, 1e-6));

                float surgeWarp;
                float plLace = CxFlPlungeFoamLace(vWorld.xy - seg.xy, outDir, simT, surgeWarp);
                float collar = 1.0 - smoothstep(0.05, 0.82, dist + surgeWarp * 0.48);
                float sideDist = length(off - outDir * fwd);
                float apron = smoothstep(-0.35, 0.20, fwd)
                            * (1.0 - smoothstep(0.25, 2.15, fwd + sideDist * 0.55 + surgeWarp * 0.72));
                float wallSoft = 1.0 - smoothstep(0.62, 0.96, obsEdge) * 0.55;
                float dropBoost = clamp(sqrt(max(meta.x - meta.y, 0.45)) * 0.60, 0.60, 1.10);
                float fMask = clamp(max(collar * 0.86, apron * 0.62) * dropBoost * flatFactor * wallSoft, 0.0, 0.95);
                if (fMask > poolPlungeMask)
                {
                    poolPlungeMask = fMask;
                    poolPlungeCollar = clamp(collar * dropBoost * flatFactor * wallSoft, 0.0, 0.92);
                    poolPlungeLace = plLace;
                }
            }
        }

        // Open-sea breaking whitecap crowns + wind-stretched Langmuir veil density.
        float seaDensity = 0.0;
        if (seaFoam > 0.08 && flatFactor > 0.01)
        {
            float macroPatch = 0.58 + 0.62 * texture(uNoise, vBaseXY * 0.011 - windDir * (simT * 0.012)).r;
            float seaF = clamp(seaFoam * macroPatch, 0.0, 1.25);
            float openSeaGate = smoothstep(0.22, 0.72, effOpenness);
            float seaWindGate = clamp((0.42 + 0.92 * smoothstep(0.05, 1.55, windMag)) * openSeaGate, 0.0, 1.45);
            float distFoam = mix(1.0, 0.68, smoothstep(45.0, 130.0, viewDist));
            float crestElev = smoothstep(0.02, 0.26, vDispZ);
            float crestCrown = smoothstep(0.36, 0.86, seaF) * (0.18 + 0.82 * crestElev) * seaWindGate * distFoam * 0.74;
            vec2 wPerpF = vec2(-windDir.y, windDir.x);
            vec2 pWind = vec2(dot(vBaseXY, windDir) * 0.16 - simT * 0.025, dot(vBaseXY, wPerpF) * 0.68);
            float streakN = texture(uNoise, pWind + foamWarp * 0.18).r;
            float streakWeb = 1.0 - abs(streakN * 2.0 - 1.0);
            float foamVeil = smoothstep(0.14, 0.62, seaF) * smoothstep(0.32, 0.84, streakWeb) * seaWindGate * distFoam * 0.30;
            seaDensity = max(crestCrown, foamVeil);
        }

        float advDensity = clamp(advRaw * 0.96, 0.0, 1.05);
        float contactDensity = contactMask * clamp(0.68 + vDispZ * 3.8 + 0.28 * sin(simT * 2.2 - vertDepth * 10.0), 0.25, 1.45);
        float flatDensity = max(max(advDensity, contactDensity), max(max(seaDensity, riverFoamMask), poolPlungeMask)) * foamGain;

        if (flatDensity > 0.015 || fallW > 0.01)
        {
            float flatCover = 0.0;
            float flatRelief = 0.0;
            vec2 foamBump = vec2(0.0);
            float foamSparkle = 0.0;
            if (flatDensity > 0.015 && flatFactor > 0.01)
            {
                float subCloud = 0.0;
                CxFlFoamSurface(vWorld.xy, drift, simT, foot, flatDensity, flatCover, flatRelief, foamBump, foamSparkle, subCloud);
                subBubble = subCloud * flatFactor;
                vec3 seaBubble = mix(shallowBody * 1.38 + vec3(0.03, 0.12, 0.15), vec3(0.26, 0.56, 0.62), 0.46);
                // Air in murky water pales the water's own colour instead of turning it aqua.
                vec3 murkBubble = mix(shallowBody * 1.38, vec3(0.48), 0.30);
                subBubbleCol = mix(murkBubble, seaBubble, seaHue) * subsurfaceLight;
            }

            // Preserve vertical waterfall curtain foam ribbons cleanly on sloped/vertical faces.
            float fallCover = 0.0;
            float fallLace = 0.0;
            if (fallW > 0.01)
            {
                fallLace = CxFlWaterfallFoamLace(fallUV, simT, fallSpd);
                float lipFroth = smoothstep(0.04, 0.24, tFall) * (1.0 - smoothstep(0.20, 0.45, tFall))
                               * mix(0.06, 0.36, wfRibbon) * fallLace;
                float curtainRamp = smoothstep(0.05, 0.26, tFall);
                float midFroth = fallW * curtainRamp * mix(0.24, 0.84, wfRibbon) * (0.48 + 0.72 * fallLace);
                float tPlunge = tFall + (fallLace - 0.5) * 0.18;
                float plungeFroth = fallW * smoothstep(0.68, 0.96, tPlunge) * (0.48 + 0.44 * fallLace);
                float rockHit = 1.0 - smoothstep(0.0, 0.46, rawDepth + (0.5 - fallLace) * 0.24);
                float rockBounceFroth = fallW * rockHit * smoothstep(0.12, 0.30, tFall) * smoothstep(0.18, 0.76, fallLace) * 0.85;
                float fallRaw = max(max(lipFroth, midFroth), max(plungeFroth, rockBounceFroth)) * clamp(flowFoamMult, 0.2, 2.0) * foamGain;
                fallCover = clamp(smoothstep(0.14, 0.80, fallRaw * (0.48 + 0.84 * fallLace)) * min(fallRaw, 1.0), 0.0, 0.88);
            }

            foamAlpha = clamp(max(flatCover * flatFactor, fallCover), 0.0, 0.92);
            float foamRelief = mix(flatRelief, clamp(fallLace * 0.85 + 0.15, 0.0, 1.0), fallW);

            // 3D lumpy pillow relief lighting: cool sea-teal shadowed crevices vs bright sunlit aerated crests,
            // thin-edge backlit scatter, and crisp wet micro-bubble specular glints.
            vec3 foamN = normalize(upN - vec3(foamBump * (0.58 * flatFactor), 0.0));
            float sunFoam = clamp(dot(foamN, uAreaDir) * 0.72 + 0.28, 0.0, 1.0);
            float backScatter = pow(clamp(dot(V, -uAreaDir), 0.0, 1.0), 4.0) * (1.0 - flatRelief * 0.5) * 0.28;
            vec3 creviceTint = mix(mix(vec3(0.72), vec3(0.56, 0.74, 0.80), seaHue), waterBase.rgb * 0.24 + vec3(0.58), 0.15);
            vec3 crestTint   = mix(vec3(0.96, 0.98, 1.0),  waterBase.rgb * 0.12 + vec3(0.86), 0.12);
            vec3 foamAlbedo  = mix(creviceTint, crestTint, smoothstep(0.08, 0.82, foamRelief));
            float bubbleSpec = CxSpecLobe(foamN, V, uAreaDir, 0.34, 1.0) * (0.14 + 0.32 * foamSparkle) * sunFoam * sunVis;
            vec3 foamLight = uAreaDiffuse * ((sunFoam + backScatter) * sunVis) + pointDiffuse * 1.05 + uAreaAmbient * 1.18 + envFallback * 0.22;
            float wfFoamSoft = clamp(max(fallW, poolPlungeMask), 0.0, 1.0);
            vec3 foamLightComp = foamLight / (vec3(1.0) + foamLight * mix(0.26, 0.30, wfFoamSoft));
            foamLit = foamAlbedo * foamLightComp
                    + uAreaDiffuse * bubbleSpec
                    + pointSpec * (0.10 + 0.20 * foamSparkle);
        }
    }

    // ---- 7. Underside Water-to-Air Snell's Window & Total Internal Reflection ---------------
    if (underView)
    {
        float sinT2 = (1.3333 * 1.3333) * max(1.0 - NdotV * NdotV, 0.0);
        float underR;
        if (sinT2 >= 1.0)
        {
            underR = 1.0;
        }
        else
        {
            float cosT = sqrt(max(1.0 - sinT2, 0.0));
            float rs = (1.3333 * NdotV - cosT) / max(1.3333 * NdotV + cosT, 1e-5);
            float rp = (NdotV - 1.3333 * cosT) / max(NdotV + 1.3333 * cosT, 1e-5);
            underR = clamp(0.5 * (rs * rs + rp * rp), 0.02, 1.0);
        }

        // Inside Snell's Window: refract above-water scene with critical-ring chromatic dispersion & overhead sun glow.
        vec3 transmittedSky = envFallback;
        if (underR < 0.999)
        {
            vec2 refrOff = nView.xy * 0.045;
            float dispW = smoothstep(0.35, 0.98, sinT2);
            vec2 dispOff = nView.xy * (0.0035 * dispW);
            vec2 uvG = clamp(screenUv + refrOff, vec2(0.002), vec2(0.998));
            float zG = CxMarchZ(uFbDepth, uNearFar, uvG);
            if (zG < vDepth - 0.02)
            {
                if (screenBedZ >= vDepth - 0.02)
                {
                    transmittedSky = texture(uFbColor, screenUv).rgb;
                }
                else
                {
                    transmittedSky = envFallback;
                }
            }
            else
            {
                vec2 uvR = clamp(uvG + dispOff, vec2(0.002), vec2(0.998));
                vec2 uvB = clamp(uvG - dispOff, vec2(0.002), vec2(0.998));
                if (CxMarchZ(uFbDepth, uNearFar, uvR) < vDepth - 0.02) uvR = uvG;
                if (CxMarchZ(uFbDepth, uNearFar, uvB) < vDepth - 0.02) uvB = uvG;
                transmittedSky = vec3(
                    texture(uFbColor, uvR).r,
                    texture(uFbColor, uvG).g,
                    texture(uFbColor, uvB).b
                );
            }

            vec3 refrAir = refract(-V, N, 1.3333);
            if (dot(refrAir, refrAir) > 1e-4) refrAir = normalize(refrAir);
            else refrAir = normalize(vec3((-V).xy, max((-V).z, 0.05)));
            float sunElev = smoothstep(0.02, 0.28, uAreaDir.z);
            float sunThrough = pow(max(dot(V, -uAreaDir), 0.0), 48.0) * 0.85
                             + pow(max(dot(refrAir, uAreaDir), 0.0), 32.0) * 0.65;
            transmittedSky += uAreaDiffuse * (sunThrough * sunElev * (0.45 + 0.55 * sunVis));
        }

        // Total Internal Reflection: deep turquoise/navy underwater reflection + SSR + critical-angle caustic glint.
        vec3 tirBase = mix(shallowBody, deepBody, 0.65) * subsurfaceLight;
        vec3 tirReflection = tirBase;
        if (underR > 0.25)
        {
            int tirIter = viewDist > 22.0 ? 5 : 7;
            vec4 reflCoords = CxReflectionCoords(uFbDepth, uProj, uNearFar, posView, vReflect, min(rawDepth, 0.35), tirIter);
            float reflMod = clamp(1.0 - reflCoords.w, 0.0, 1.0);
            if (reflMod > 0.001)
            {
                vec2 ruv = clamp(reflCoords.xy, vec2(0.001), vec2(0.999));
                vec2 edgeLo = smoothstep(vec2(0.0), vec2(0.05), reflCoords.xy);
                vec2 edgeHi = smoothstep(vec2(0.0), vec2(0.05), vec2(1.0) - reflCoords.xy);
                float edgeFade = edgeLo.x * edgeLo.y * edgeHi.x * edgeHi.y;
                vec3 ssrCol = texture(uFbColor, ruv).rgb;
                vec3 reflNormal = CxMarchNormal(uFbDepth, uProj, uNearFar, uPixel.xy, ruv);
                reflMod *= edgeFade * clamp(0.28 - 3.5 * dot(reflNormal, vReflect), 0.0, 1.0);
                tirReflection = mix(tirBase, ssrCol * mix(vec3(0.84), vec3(0.58, 0.88, 0.94), seaHue), clamp(reflMod * 0.82, 0.0, 0.85));
            }
        }

        float critD = (sinT2 - 1.0) * 3.8;
        float critRing = exp(-critD * critD);
        vec3 underCaust = CxFlCaustics(vBaseXY, simT, windDir, uAreaDir.xy);
        float sunElevTir = smoothstep(0.02, 0.28, uAreaDir.z);
        tirReflection += underCaust
                       * (uAreaDiffuse * (0.55 * sunElevTir) + uAreaAmbient * 0.22 + pointDiffuse * 0.35)
                       * ((0.12 + 0.48 * critRing) * causticGain);

        vec3 underLit = mix(transmittedSky, tirReflection, underR);
        vec3 lit = mix(underLit, foamLit * mix(vec3(0.89), vec3(0.76, 0.92, 0.96), seaHue), foamAlpha * 0.55);

        if (uViz == 9)  { frag = vec4(transmittedSky, 1.0); fragReact = 0.0; return; }
        if (uViz == 10) { frag = vec4(tirReflection, 1.0); fragReact = 0.0; return; }
        if (uViz == 11) { frag = vec4(vec3(underR), 1.0); fragReact = 0.0; return; }
        if (uViz == 12) { frag = vec4(texture(uFbColor, screenUv).rgb, 1.0); fragReact = 0.0; return; }
        if (uViz == 20) { frag = vec4(N * 0.5 + 0.5, 1.0); fragReact = 0.0; return; }
        if (uCapture != 0) { frag = vec4(lit, 1.0); fragReact = 0.0; return; }

        float kh = CxKeyhole(d.rot.z, vWorld, vDepth);
        if (kh < 0.0) discard;

        // Skip air fog (CxFog) on underView: underwater absorption & fog are applied by cx_flunder_fs.glsl.
        frag = vec4(CxDisplayContent(lit * kh), d.rot.w);
        fragReact = clamp(0.85 * kh, 0.0, 0.90);
        return;
    }

    // ---- 7. Clean Glassy Composite, Shoreline Feathering & Area Border ----------------------
    // Rough-surface grazing Fresnel keeps distant open water predominantly rich ocean blue-teal
    // with a clear sky sheen (never a milky sky mirror), while preserving crisp geometry/fire SSR
    // and sparkling sun/firelight specular glints.
    float roughMask = clamp(1.0 - rough * 1.45, 0.32, 1.0);
    float distSkyCap = mix(0.46, 0.34, smoothstep(10.0, 55.0, viewDist));
    float envFresnel = clamp(fresnel * roughMask * 0.68, 0.02, distSkyCap) * mix(1.0, 0.52, fallW);
    float ssrFresnel = clamp(fresnel * roughMask * 0.92, 0.04, 0.62) * mix(1.0, 0.65, fallW);
    float effFresnel = mix(envFresnel, ssrFresnel, ssrWeight) * (1.0 - foamAlpha * 0.85);
    float specFresnel = clamp(0.04 + 0.58 * (om2 * om2), 0.04, 0.62) * (1.0 - foamAlpha * 0.85);
    vec3 aeratedLiquid = mix(colorLiquid, subBubbleCol, subBubble * (1.0 - foamAlpha * 0.55));
    vec3 waterLit = CxLitFloor(mix(aeratedLiquid, colorReflection, effFresnel) + directSpec * specFresnel);
    vec3 lit = mix(waterLit, foamLit, foamAlpha);

    // Smooth edge feathering: 3 cm shoreline feathering on flat water; soft depth + authored alpha
    // feathering on waterfall curtains so side rock intersections and plunge seams melt cleanly.
    float outAlpha = d.rot.w;
    if (isWaterfall)
    {
        float texAlpha = uFlFlow.w > 0.5 ? texture(uFlFlowMap, vUV).a : 1.0;
        float fadeDepth = mix(0.26, 0.05, flatFactor);
        float depthSoft = smoothstep(0.0, fadeDepth, rawDepth);
        // Keep crest/plunge slightly solid when foam is thick, while still softening hard rock cuts.
        float bodyOpacity = mix(0.76, 0.96, clamp(foamAlpha * 1.15, 0.0, 1.0));
        outAlpha = clamp(texAlpha * depthSoft * bodyOpacity * d.rot.w, 0.0, 1.0);
    }
    else if (fallW > 0.12 && rawDepth < 0.14)
    {
        // Soften the exact rock/ground intersection crease so the falling sheet dissolves into
        // the rebounding 3D spray & bounce foam instead of showing a razor-sharp geometric cut.
        float feather = smoothstep(0.0, 0.12, rawDepth);
        lit = mix(texture(uFbColor, screenUv).rgb, lit, mix(feather, 1.0, foamAlpha * 0.45));
    }
    else if (flatFactor > 0.5 && rawDepth < 0.035)
    {
        // A thick pool is a few millimetres deep everywhere: it keeps its body right up to its edge.
        float feather = max(smoothstep(0.0, 0.030, rawDepth), matThick);
        lit = mix(texture(uFbColor, screenUv).rgb, lit, feather);
    }

    if (waterBorder && uBorderBox.z >= 1.5)
    {
        float wDim, wHaze;
        CxBorderWaterTerms(vWorld, wDim, wHaze);
        lit = CxBorderHaze(lit * wDim, wHaze);
    }

    // ---- 8. /alloy viz Diagnostic Views ------------------------------------------------------
    if (uViz == 9)  { frag = vec4(colorLiquid, 1.0); fragReact = 0.0; return; }
    if (uViz == 10) { frag = vec4(colorReflection, 1.0); fragReact = 0.0; return; }
    if (uViz == 11) { frag = vec4(vec3(fresnel), 1.0); fragReact = 0.0; return; }
    if (uViz == 12) { frag = vec4(texture(uFbColor, screenUv).rgb, 1.0); fragReact = 0.0; return; }
    if (uViz == 13) { frag = vec4(vec3(clamp(screenBedZ / 100.0, 0.0, 1.0)), 1.0); fragReact = 0.0; return; }
    if (uViz == 20) { frag = vec4(N * 0.5 + 0.5, 1.0); fragReact = 0.0; return; }
    if (uViz == 22)
    {
        frag = vec4(clamp(vDispZ * 2.5 + 0.5, 0.0, 1.0),
                    clamp(vFold, 0.0, 1.0),
                    clamp(foamAlpha, 0.0, 1.0), 1.0);
        fragReact = 0.0;
        return;
    }

    if (uCapture != 0) { frag = vec4(lit, 1.0); fragReact = 0.0; return; }

    float kh = CxKeyhole(d.rot.z, vWorld, vDepth);
    if (kh < 0.0) discard;

    frag = vec4(CxDisplayContent(CxFogReveal(lit * kh, vWorld, vDepth, d.ext2.w)), outAlpha);
    // Mark animated 3D FFT water reactive for FSR 3.1 / TAA so moving crests & reflections never ghost.
    fragReact = clamp(mix(0.80, 0.90, max(foamAlpha, effFresnel)) * kh * outAlpha * (1.0 - CxFogRevealFactor(vWorld, vDepth, d.ext2.w)), 0.0, 0.90);
}
