// Subdivided 3D fluid water vertex stage (water.fluid, 36-byte SubdivWaterVert layout).
// Displaces Rust-subdivided AlloyClass.Water triangles directly using wind-driven dual-cascade
// 256x256 JONSWAP GPU FFT Gerstner ocean waves (uFlOceanC0 + uFlOceanC1), damped by local basin
// fetch/openness (uFlObstacle.b: tight ponds/creeks stay calm, open harbors/seas heave freely),
// layered with the local interactive ripple/wake clipmap (uFlSim).
#version 460 core
invariant gl_Position;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec2 aUV;
layout(location = 2) in vec3 aNrm;
layout(location = 3) in float aDraw;

#include "cx_drawbuf.glsl"
#include "cx_pass.glsl"
#include "cx_featdecl.glsl"
#include "cx_fluidblk.glsl"

uniform mat4 uVP;
uniform vec4 uFlFlow;           // xy = unit flow dir, z = speed (m/s), w = space (0=uv, 1=local, 2=world)
uniform vec4 uFlFlowTune;       // x = turbulence, y = foamMult, z = mode (0=auto, 1=calm, 2=river, 3=ocean), w = hasFlowMap
uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC1;   // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlSim;       // Local interactive ripple/wake clipmap: (h, vh, foam, energy)
uniform sampler2D uFlObstacle;  // Top-down obstacle & fetch map: wet=(localWaterZ, wallAng, openness, wallEdge)

out vec2 vUV;
out vec3 vWorld;
out vec2 vBaseXY;
out vec3 vNrm;
out float vDepth;
out float vDispZ;
out float vFold;
flat out int vDraw;

/// Smooth wet-only average of basin fetch openness [0..1] so shoreline vertices next to open sea keep full waves
/// while narrow creeks and small ponds stay calm and never clip through narrow banks.
float CxFlVsOpenness(vec2 worldXY)
{
    if ((uFlCounts.z & 8) == 0) return 1.0;
    vec2 uv = CxFluidObsUv(worldXY);
    float mask = CxFluidObsMask(uv);
    if (mask <= 1e-4) return 1.0;
    vec2 fc = clamp(uv * CX_FL_OBS_RES - 0.5, vec2(0.0), vec2(CX_FL_OBS_RES - 1.001));
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = fract(fc);
    vec4 s00 = texelFetch(uFlObstacle, c0, 0);
    vec4 s10 = texelFetch(uFlObstacle, c0 + ivec2(1, 0), 0);
    vec4 s01 = texelFetch(uFlObstacle, c0 + ivec2(0, 1), 0);
    vec4 s11 = texelFetch(uFlObstacle, c0 + ivec2(1, 1), 0);
    float w00 = (s00.a >= -0.5) ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float w10 = (s10.a >= -0.5) ? f.x * (1.0 - f.y) : 0.0;
    float w01 = (s01.a >= -0.5) ? (1.0 - f.x) * f.y : 0.0;
    float w11 = (s11.a >= -0.5) ? f.x * f.y : 0.0;
    float wSum = w00 + w10 + w01 + w11;
    if (wSum <= 1e-4) return 0.15;
    float open = (s00.b * w00 + s10.b * w10 + s01.b * w01 + s11.b * w11) / wSum;
    if (isnan(open) || isinf(open)) return 1.0;
    return mix(1.0, clamp(open, 0.0, 1.0), mask);
}

void main()
{
    int id = int(aDraw + 0.5);
    CxDraw d = uDraw[id];

    vec3 baseWorld = (d.model * vec4(aPos, 1.0)).xyz;
    vec3 rawNrm = mat3(d.model) * aNrm;
    vec3 baseNrm = dot(rawNrm, rawNrm) > 1e-8 ? normalize(rawNrm) : vec3(0.0, 0.0, 1.0);

    float flatFactor = smoothstep(0.72, 0.94, abs(baseNrm.z));
    float camDist = length(baseWorld.xy - uCamPos.xy);
    float distFade = 1.0 - smoothstep(45.0, 95.0, camDist);

    float ripEdge;
    vec4 rip = CxFluidRead(uFlSim, baseWorld.xy, ripEdge);
    if (any(isnan(rip)) || any(isinf(rip))) rip = vec4(0.0);

    vec3 disp = vec3(0.0);
    float fold = 0.0;
    int flMode = int(uFlFlowTune.z + 0.5);
    float flowSpd = max(uFlFlow.z, 0.0);
    float flowTurb = clamp(uFlFlowTune.x, 0.0, 2.0);
    bool hasAuthFlow = (flowSpd > 0.05) || (uFlFlowTune.w > 0.5);

    // Resolve basin openness once: in auto mode (0) with authored flow, narrow channels (openness <= 0.18)
    // run pure river physics while open harbors/seas (openness >= 0.58) ignore river data and heave with FFT swells.
    float openness = flMode == 3 ? 1.0
                   : (flMode == 1 || flMode == 2) ? 0.0
                   : (flatFactor > 0.01 ? CxFlVsOpenness(baseWorld.xy) : 0.0);
    float riverW = flMode == 2 ? 1.0
                 : (flMode == 0 && hasAuthFlow) ? (1.0 - smoothstep(0.18, 0.58, openness))
                 : 0.0;
    float oceanAmp = (flMode == 1 || flMode == 2) ? 0.0 : openness * (1.0 - riverW);

    vec3 oceanDisp = vec3(0.0);
    if ((uFlCounts.z & 4) != 0 && oceanAmp > 1e-4)
    {
        vec4 c0 = textureLod(uFlOceanC0, baseWorld.xy / max(uFlOcean.x, 1.0), 0.0);
        vec4 c1 = textureLod(uFlOceanC1, baseWorld.xy / max(uFlOcean.y, 1.0), 0.0);
        if (any(isnan(c0)) || any(isinf(c0))) c0 = vec4(0.0);
        if (any(isnan(c1)) || any(isinf(c1))) c1 = vec4(0.0);

        float chop = uFlOcean.z * clamp(0.65 + uFlWind.z * 0.45, 0.65, 1.20);
        oceanDisp = vec3(c0.x * chop, c0.y * chop, c0.z + c1.x * 0.45) * oceanAmp;
        fold = clamp(c0.w, 0.0, 1.0) * flatFactor * oceanAmp;
    }

    float riffZ = 0.0;
    if (riverW > 1e-3 && flowSpd > 0.05 && flatFactor > 0.01)
    {
        // Gentle subtle river surface heave (max ~1.8 cm, strictly positive so shallow beds never poke through).
        float simT = uFlTime.y;
        float ph = dot(baseWorld.xy, vec2(0.85, 0.72)) - simT * (1.8 + flowSpd * 0.9);
        float riff = (0.5 + 0.5 * sin(ph)) * (0.5 + 0.5 * cos(ph * 0.61 + baseWorld.x * 0.45 - baseWorld.y * 0.38));
        riffZ = riff * clamp(flowSpd * 0.006 * flowTurb, 0.0, 0.018) * riverW;
    }

    disp = (oceanDisp + vec3(0.0, 0.0, riffZ + rip.r)) * (flatFactor * distFade);

    vWorld  = baseWorld + disp;
    vBaseXY = baseWorld.xy;
    vNrm    = baseNrm;
    vUV     = aUV;
    vDraw   = id;
    vDispZ  = disp.z;
    vFold   = fold;

    gl_Position = uVP * vec4(vWorld, 1.0);
    vDepth = gl_Position.w;
}
