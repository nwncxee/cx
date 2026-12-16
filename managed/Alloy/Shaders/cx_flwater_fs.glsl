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

uniform sampler2D uTex;        // water diffuse (low-mip sample preserves biome/lava/swamp/sea hue)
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
uniform sampler2D uFlFlowMap;  // Optional MTR texture12 RG flowmap (RG=dir, B=speed, A=foam)
uniform sampler2D uFlFlowField;// Baked 128x128 2D Laplace channel-flow field (RG=unitDir, B=Venturi boost, A=wet)

uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uNearFar;
uniform vec4 uFlFlow;          // xy = unit flow dir, z = speed (m/s), w = space (0=channel, 1=local, 2=world, 3=uv)
uniform vec4 uFlFlowTune;      // x = turbulence, y = foamMult, z = mode (0=auto, 1=calm, 2=river, 3=ocean), w = hasFlowMap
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
    float cycleRate = clamp(0.20 + speed * 0.075, 0.20, 0.48);
    float ph0 = fract(t * cycleRate);
    float ph1 = fract(t * cycleRate + 0.5);
    float blend = 0.5 - 0.5 * cos(6.2831853 * ph0);
    float travel = clamp(speed / max(cycleRate, 0.15), 0.4, 4.2) * 0.52;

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
        float phB0 = fract(t * cycleRate * 1.35 + 0.25);
        float phB1 = fract(t * cycleRate * 1.35 + 0.75);
        float bBlend = 0.5 - 0.5 * cos(6.2831853 * phB0);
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

/// Scrolling flow slope for tilted/vertical waterfalls only (never used on flat ocean water).
vec2 CxFlWaterfallSlope(vec2 uv, float t, float speedMult, float strength)
{
    if (strength <= 1e-4) return vec2(0.0);
    float rate = clamp(0.35 * speedMult, 0.20, 1.45);
    float f0 = fract(t * rate);
    float f1 = fract(t * rate + 0.5);
    float blend = abs(2.0 * f0 - 1.0);
    vec2 p0 = uv - vec2(0.0, f0 * 3.2);
    vec2 p1 = uv - vec2(0.0, f1 * 3.2) + vec2(2.7, 4.1);
    const float eps = 0.07;
    const float sc = 0.22;
    float a0 = texture(uNoise, p0 * sc).r;
    vec2 g0 = vec2(texture(uNoise, (p0 + vec2(eps, 0.0)) * sc).r - a0,
                   texture(uNoise, (p0 + vec2(0.0, eps)) * sc).r - a0) * (1.0 / eps);
    float a1 = texture(uNoise, p1 * sc).r;
    vec2 g1 = vec2(texture(uNoise, (p1 + vec2(eps, 0.0)) * sc).r - a1,
                   texture(uNoise, (p1 + vec2(0.0, eps)) * sc).r - a1) * (1.0 / eps);
    return mix(g0, g1, blend) * strength;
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
    vec2 a = p * 0.36 - drift * (t * 0.14);
    float wx = texture(uNoise, a).r - 0.5;
    float wy = texture(uNoise, a + vec2(3.7, 5.1)).r - 0.5;
    return vec2(wx, wy) * 0.56;
}

/// Sample smooth obstacle wall proximity, wet-only basin fetch openness [0..1], and optional outward wall normal
/// in one 4-tap fetch: dry texels (a < -0.5) count as wall proximity 1.0 and are excluded from the openness average.
/// Passing <c>wantWallN = false</c> skips the 4x sin/cos wall-normal decode on calm ocean/harbor pixels.
float CxFlObsSample(vec2 worldXY, bool wantWallN, out float openness, out vec2 wallN)
{
    openness = 1.0;
    wallN = vec2(0.0);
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
        openness = oCnt > 0.5 ? mix(1.0, oSum / oCnt, mask) : 0.0;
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

void main()
{
    CxDraw d = uDraw[vDraw];
    if (uViz == 4) { frag = vec4(0.0, 0.0, 1.0, 1.0); fragReact = 0.0; return; }

    vec3 baseNrm = normalize(vNrm);
    float flatFactor = smoothstep(0.72, 0.94, abs(baseNrm.z));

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
    float flowTurb = clamp(uFlFlowTune.x, 0.0, 2.0);
    float flowFoamMult = clamp(uFlFlowTune.y, 0.0, 2.0);
    bool hasFlowMap = uFlFlowTune.w > 0.5;
    float baseFlowSpd = max(uFlFlow.z, 0.0);
    bool hasAuthFlow = (baseFlowSpd > 0.01 || hasFlowMap);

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
            CxFlObsSample(vBaseXY, false, preOpen, preWallN);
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

    // Sample obstacle proximity, basin fetch openness & wall normal ONCE (zero extra fetches in the foam stage).
    vec2 windDrift = windDir * (0.14 + 0.14 * min(windMag, 2.0));
    vec2 drift = flowSpeed > 0.05
        ? mix(windDrift, flowDir * clamp(flowSpeed * 0.65, 0.20, 2.2), riverW)
        : windDrift;
    vec2 foamWarp = CxFlFoamWarp(vBaseXY, drift, simT);
    float openness = 1.0;
    vec2 obsWallN = vec2(0.0);
    bool wantWallN = flowSpeed > 0.35 || flowMapFoam > 0.05;
    float obsEdge = (obsReady && flatFactor > 0.01) ? CxFlObsSample(vWorld.xy + foamWarp * 0.65, wantWallN, openness, obsWallN) : 0.0;

    // Bank friction: river flow runs fastest along the center channel and slows naturally along banks & rocks.
    float bankSlow = mix(1.0, 0.42, obsEdge);
    float effFlowSpeed = flowSpeed * bankSlow;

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
        capSlope += CxFlRiverSlope(vBaseXY, simT, flowDir, effFlowSpeed, flowTurb, viewDist, foot);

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

    // Blend vertical/tilted waterfall flow normals cleanly when baseNrm is not horizontal.
    vec3 N = oceanN;
    if (flatFactor < 0.995)
    {
        vec3 surfT = vec3(1.0, 0.0, 0.0);
        vec3 surfB = vec3(0.0, 1.0, 0.0);
        if (abs(baseNrm.z) < 0.99)
        {
            float zSign = baseNrm.z < 0.0 ? -1.0 : 1.0;
            surfT = normalize(zSign * vec3(-baseNrm.y, baseNrm.x, 0.0));
            surfB = cross(baseNrm, surfT);
        }
        vec2 fallUV = vec2(dot(vWorld, surfT), dot(vWorld, surfB));
        float fallFade = 1.0 - smoothstep(18.0, 56.0, viewDist);
        float fallSpd = flowSpeed > 0.05 ? clamp(flowSpeed * 0.65, 0.6, 3.0) : 1.0;
        vec2 fallGrad = CxFlWaterfallSlope(fallUV, simT, fallSpd, 0.22 * fallFade * clamp(flowTurb, 0.4, 1.6));
        vec3 fallN = normalize(baseNrm - surfT * fallGrad.x - surfB * fallGrad.y);
        N = normalize(mix(fallN, oceanN, flatFactor));
    }

    // Active raindrop impact rings (Alloy weather.splash).
    float splashFade = 0.0;
    if (uSplash > 0.01 && flatFactor > 0.5)
        N = normalize(N + vec3(CxWeatherRipple(vWorld.xy, uSplash, CxWeatherImpactPx(vWorld, V), splashFade) * 0.65, 0.0));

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

    float clarity = clamp(uFlLook.x, 0.2, 3.0);
    vec3 pureSigma = vec3(0.48, 0.21, 0.16);
    vec3 biomeSigma = -log(clamp(waterBase.rgb, vec3(0.08), vec3(0.96))) * 0.32;
    vec3 sigma = mix(pureSigma, biomeSigma, 0.28) / clarity;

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

    vec3 transmittance = exp(-sigma * optPath);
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
    rough = sqrt(clamp(rough * rough + nVar * 0.22 + unresolvedCap * 0.024, 0.0012, 0.34));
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
        vec2 caustDrift = flowSpeed > 0.05 ? flowDir * clamp(flowSpeed * 0.9, 0.4, 3.2) : windDir;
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

    // Rich photographic ocean body: luminous cerulean/teal in daylight while preserving exotic
    // biome hues (lava, blood, swamp) and staying naturally dark at night via subsurfaceLight.
    vec3 baseTint = clamp(waterBase.rgb, vec3(0.03), vec3(0.95));
    float seaBias = smoothstep(0.0, 0.18, max(baseTint.b, baseTint.g * 0.85) - baseTint.r * 0.85 + 0.12);
    vec3 shallowBody = mix(baseTint * vec3(0.86, 1.10, 1.12), vec3(0.045, 0.28, 0.34), 0.46 * seaBias);
    vec3 deepBody    = mix(baseTint * vec3(0.28, 0.50, 0.64), vec3(0.016, 0.115, 0.215), 0.68 * seaBias);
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
    vec3 sssTint = vec3(0.022, 0.21, 0.19) + shallowBody * vec3(0.18, 0.78, 0.74);
    vec3 sssLight = uAreaDiffuse * (sunBodyVis * (0.30 + 1.25 * sssView))
                  + pointDiffuse * 0.55
                  + uAreaAmbient * 0.12;
    vec3 sssCol = sssTint * sssLight * sssCrest * clamp(clarity * 0.52, 0.22, 1.0);

    vec3 visTrans = transmittance * (1.0 - CxFogRevealFactor(vWorld, vDepth, d.ext2.w));
    vec3 colorLiquid = mix(bodyAlbedo * subsurfaceLight + colScatter, colorRefraction, visTrans) + sssCol;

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

    // ---- 6. Multi-Source Physical Sea Foam (Advected Impact, Obstacle Contact, Whitecaps) ---
    float foamGain = clamp(uFlLook.z, 0.0, 2.0);
    float foamAlpha = 0.0;
    vec3 foamLit = vec3(0.0);
    if (foamGain > 0.005)
    {
        // Domain-warped lookup of advected wall-impact/wake foam (uFlSim.b) erases all 256x256 grid squares.
        float advEdge;
        float advRaw = CxFluidRead(uFlSim, vWorld.xy + foamWarp, advEdge).b;
        if (isnan(advRaw) || isinf(advRaw)) advRaw = 0.0;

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
        float contactMask = max(shoreBand, obsEdge * (0.82 * min(surfEnergy, 1.0))) * flatFactor;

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

        // Fast early-out skips 6-tap multi-octave lace & foam shading on calm deep open water (~65% of pixels).
        if (advRaw > 0.03 || contactMask > 0.03 || riverFoamMask > 0.03 || seaFoam > 0.08 || flatFactor < 0.99)
        {
            float lace = CxFlFoamLace(vBaseXY + foamWarp * 0.35, drift, simT);
            float advFoam = clamp(advRaw, 0.0, 1.0) * (0.58 + 0.58 * lace) * 1.15;

            float surge = clamp(0.68 + vDispZ * 3.8 + 0.28 * sin(simT * 2.2 - vertDepth * 10.0), 0.25, 1.45);
            float contactFoam = contactMask * surge * smoothstep(0.20, 0.76, lace) * 0.95;

            float riverFoam = 0.0;
            if (riverFoamMask > 0.03)
            {
                // World-space advected froth wisps (never dot(vBaseXY, flowDir), so curved bends never swirl).
                float rfPh0 = fract(simT * 0.32);
                float rfPh1 = fract(simT * 0.32 + 0.5);
                float rfBlend = 0.5 - 0.5 * cos(6.2831853 * rfPh0);
                float rfTr = clamp(effFlowSpeed * 0.95, 0.3, 2.6);
                float n0 = texture(uNoise, (vBaseXY - flowDir * (rfPh0 * rfTr)) * 0.36).r;
                float n1 = texture(uNoise, (vBaseXY - flowDir * (rfPh1 * rfTr)) * 0.36 + vec2(3.1, 4.7)).r;
                float rStreak = 1.0 - abs(mix(n0, n1, rfBlend) * 2.0 - 1.0);
                riverFoam = riverFoamMask * smoothstep(0.24, 0.80, lace * (0.55 + 0.55 * rStreak)) * 0.95;
            }

            // Source 3: Open-sea breaking whitecap crowns + wind-stretched lingering foam trails (Langmuir veils).
            // Non-commensurate ~90 m patch modulation erases 48 m FFT tile repetition across vast horizons.
            float macroPatch = 0.58 + 0.62 * texture(uNoise, vBaseXY * 0.011 - windDir * (simT * 0.012)).r;
            float seaF = clamp(seaFoam * macroPatch, 0.0, 1.25);
            float openSeaGate = smoothstep(0.22, 0.72, effOpenness);
            float seaWindGate = clamp((0.42 + 0.92 * smoothstep(0.05, 1.55, windMag)) * openSeaGate, 0.0, 1.45);
            float distFoam = mix(1.0, 0.68, smoothstep(45.0, 130.0, viewDist));

            float crestElev = smoothstep(-0.04, 0.22, vDispZ);
            float crestCrown = smoothstep(0.28, 0.80, seaF) * (0.35 + 0.65 * crestElev)
                             * smoothstep(0.22, 0.74, lace) * seaWindGate * distFoam * 0.95;

            vec2 wPerpF = vec2(-windDir.y, windDir.x);
            vec2 pWind = vec2(dot(vBaseXY, windDir) * 0.16 - simT * 0.025, dot(vBaseXY, wPerpF) * 0.68);
            float streakN = texture(uNoise, pWind + foamWarp * 0.18).r;
            float streakWeb = 1.0 - abs(streakN * 2.0 - 1.0);
            float foamVeil = smoothstep(0.09, 0.56, seaF) * smoothstep(0.28, 0.84, streakWeb * (0.55 + 0.65 * lace))
                           * seaWindGate * distFoam * 0.52;
            float crestFoam = max(crestCrown, foamVeil);

            // Source 4: Vertical waterfall cascade foam (boosted by MTR flow speed & foam multiplier).
            float fallFoam = (1.0 - flatFactor) * (0.34 + 0.46 * lace) * clamp(flowFoamMult, 0.2, 2.0);

            float rawFoam = clamp((max(max(advFoam, contactFoam), max(crestFoam, riverFoam)) + fallFoam) * foamGain, 0.0, 1.35);
            foamAlpha = clamp(smoothstep(0.16, 0.84, rawFoam * (0.44 + 0.88 * lace)) * min(rawFoam, 1.0), 0.0, 0.86);

            // Crisp cellular foam lit by sun + ambient + warm firelight (golden-cream near braziers, clean bright white in snow/daylight).
            float sunFoam = clamp(dot(upN, uAreaDir) * 0.65 + 0.35, 0.0, 1.0);
            float frothShade = mix(0.88, 1.14, lace);
            vec3 foamAlbedo = mix(vec3(0.88, 0.93, 0.96), waterBase.rgb * 0.18 + vec3(0.78), 0.14) * frothShade;
            vec3 foamSkyFill = envFallback * 0.20;
            foamLit = foamAlbedo * (uAreaDiffuse * (sunFoam * sunVis) + pointDiffuse * 1.12 + uAreaAmbient * 1.22 + foamSkyFill);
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
                tirReflection = mix(tirBase, ssrCol * vec3(0.58, 0.88, 0.94), clamp(reflMod * 0.82, 0.0, 0.85));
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
        vec3 lit = mix(underLit, foamLit * vec3(0.76, 0.92, 0.96), foamAlpha * 0.55);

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
    float envFresnel = clamp(fresnel * roughMask * 0.68, 0.02, distSkyCap);
    float ssrFresnel = clamp(fresnel * roughMask * 0.92, 0.04, 0.62);
    float effFresnel = mix(envFresnel, ssrFresnel, ssrWeight) * (1.0 - foamAlpha * 0.85);
    float specFresnel = clamp(0.04 + 0.58 * (om2 * om2), 0.04, 0.62) * (1.0 - foamAlpha * 0.85);
    vec3 waterLit = CxLitFloor(mix(colorLiquid, colorReflection, effFresnel) + directSpec * specFresnel);
    vec3 lit = mix(waterLit, foamLit, foamAlpha);

    // Smooth 3 cm shoreline edge feathering so water meets stone edges cleanly with zero stair-stepping.
    if (flatFactor > 0.5 && rawDepth < 0.035)
    {
        float feather = smoothstep(0.0, 0.030, rawDepth);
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

    frag = vec4(CxDisplayContent(CxFogReveal(lit * kh, vWorld, vDepth, d.ext2.w)), d.rot.w);
    // Mark animated 3D FFT water reactive for FSR 3.1 / TAA so moving crests & reflections never ghost.
    fragReact = clamp(mix(0.80, 0.90, max(foamAlpha, effFresnel)) * kh * (1.0 - CxFogRevealFactor(vWorld, vDepth, d.ext2.w)), 0.0, 0.90);
}
