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
uniform vec4 uFlMatter;         // x = viscosity (0 = water .. 1 = syrup), y = thickness, z = clarity mult, w = texture weight (fragment stage)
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

/// Smooth wet-only average of basin fetch openness [0..1] and wall proximity [0..1].
/// Water mesh vertices that extend slightly behind a quay wall, ship hull, or piling inherit
/// the adjacent wet basin's openness instead of pinning to a hardcoded low amplitude, preventing
/// water from glueing/hanging onto vertical walls or forming sharp 3D ridges across wave troughs.
float CxFlVsOpenness(vec2 worldXY, float worldZ, out float wallProx)
{
    wallProx = 0.0;
    if ((uFlCounts.z & 8) == 0) return 1.0;
    float obsZBot = uFlOcean.w - CX_FL_OBS_Z_BELOW + 0.05;
    float obsZTop = uFlOcean.w + CX_FL_OBS_Z_ABOVE - 0.05;
    if (worldZ < obsZBot || worldZ > obsZTop) return 1.0;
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

    float e00 = s00.a < -0.5 ? 1.0 : clamp(s00.a, 0.0, 1.0);
    float e10 = s10.a < -0.5 ? 1.0 : clamp(s10.a, 0.0, 1.0);
    float e01 = s01.a < -0.5 ? 1.0 : clamp(s01.a, 0.0, 1.0);
    float e11 = s11.a < -0.5 ? 1.0 : clamp(s11.a, 0.0, 1.0);
    float eRaw = mix(mix(e00, e10, f.x), mix(e01, e11, f.x), f.y);
    wallProx = (isnan(eRaw) || isinf(eRaw)) ? 0.0 : clamp(eRaw, 0.0, 1.0) * mask;

    float w00 = (s00.a >= -0.5) ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float w10 = (s10.a >= -0.5) ? f.x * (1.0 - f.y) : 0.0;
    float w01 = (s01.a >= -0.5) ? (1.0 - f.x) * f.y : 0.0;
    float w11 = (s11.a >= -0.5) ? f.x * f.y : 0.0;
    float wSum = w00 + w10 + w01 + w11;
    if (wSum > 1e-4)
    {
        float open = (s00.b * w00 + s10.b * w10 + s01.b * w01 + s11.b * w11) / wSum;
        if (isnan(open) || isinf(open)) return 1.0;
        return mix(1.0, clamp(open, 0.0, 1.0), mask);
    }

    // Dry-side vertex inside a wall, quay lip, piling, or hull: inherit the nearest adjacent wet
    // basin's openness (up to 1.0 m = 4 texels) so triangles crossing the wall heave uniformly.
    const ivec2 ring1[8] = ivec2[8](
        ivec2( 2,  0), ivec2(-2,  0), ivec2( 0,  2), ivec2( 0, -2),
        ivec2( 2,  2), ivec2(-2,  2), ivec2( 2, -2), ivec2(-2, -2)
    );
    float oSum = 0.0;
    float oCnt = 0.0;
    for (int i = 0; i < 8; i++)
    {
        vec4 s = texelFetch(uFlObstacle, clamp(c0 + ring1[i], ivec2(0), ivec2(511)), 0);
        if (s.a >= -0.5 && !isnan(s.b) && !isinf(s.b))
        {
            oSum += clamp(s.b, 0.0, 1.0);
            oCnt += 1.0;
        }
    }
    if (oCnt > 0.5)
        return mix(1.0, oSum / oCnt, mask);

    const ivec2 ring2[8] = ivec2[8](
        ivec2( 4,  0), ivec2(-4,  0), ivec2( 0,  4), ivec2( 0, -4),
        ivec2( 3,  3), ivec2(-3,  3), ivec2( 3, -3), ivec2(-3, -3)
    );
    for (int i = 0; i < 8; i++)
    {
        vec4 s = texelFetch(uFlObstacle, clamp(c0 + ring2[i], ivec2(0), ivec2(511)), 0);
        if (s.a >= -0.5 && !isnan(s.b) && !isinf(s.b))
        {
            oSum += clamp(s.b, 0.0, 1.0);
            oCnt += 1.0;
        }
    }
    if (oCnt > 0.5)
        return mix(1.0, oSum / oCnt, mask);

    return 1.0 - mask;
}

void main()
{
    int id = int(aDraw + 0.5);
    CxDraw d = uDraw[id];

    vec3 baseWorld = (d.model * vec4(aPos, 1.0)).xyz;
    vec3 rawNrm = mat3(d.model) * aNrm;
    vec3 baseNrm = dot(rawNrm, rawNrm) > 1e-8 ? normalize(rawNrm) : vec3(0.0, 0.0, 1.0);

    float flatFactor = smoothstep(0.76, 0.96, abs(baseNrm.z));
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

    // Resolve basin openness and wall proximity once: in auto mode (0) with authored flow, narrow
    // channels (openness <= 0.18) run pure river physics while open harbors/seas (openness >= 0.58)
    // ignore river data and heave with FFT swells. Mode 4 = waterfall (boundary-pinned curtain billow).
    bool isWaterfall = flMode == 4;
    float wallProx = 0.0;
    float openness = flMode == 3 ? 1.0
                   : (flMode == 1 || flMode == 2 || isWaterfall) ? 0.0
                   : (flatFactor > 0.01 ? CxFlVsOpenness(baseWorld.xy, baseWorld.z, wallProx) : 0.0);
    float riverW = flMode == 2 ? 1.0
                 : (flMode == 0 && hasAuthFlow) ? (1.0 - smoothstep(0.18, 0.58, openness))
                 : 0.0;
    float oceanAmp = (flMode == 1 || flMode == 2 || isWaterfall) ? 0.0 : openness * (1.0 - riverW);

    vec3 oceanDisp = vec3(0.0);
    if ((uFlCounts.z & 4) != 0 && oceanAmp > 1e-4)
    {
        vec4 c0 = textureLod(uFlOceanC0, baseWorld.xy / max(uFlOcean.x, 1.0), 0.0);
        vec4 c1 = textureLod(uFlOceanC1, baseWorld.xy / max(uFlOcean.y, 1.0), 0.0);
        if (any(isnan(c0)) || any(isinf(c0))) c0 = vec4(0.0);
        if (any(isnan(c1)) || any(isinf(c1))) c1 = vec4(0.0);

        // Keep vertical wave heave (Z) at full oceanAmp right against walls so waves rise and fall
        // naturally along vertical quays and ship hulls without glueing; gently calm horizontal XY chop
        // right at solid edges so flush tile boundaries never pull open gaps away from dock walls.
        float chop = uFlOcean.z * clamp(0.65 + uFlWind.z * 0.45, 0.65, 1.20) * mix(1.0, 0.25, wallProx);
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

    // A viscous material (cx_fluid_viscosity) barely heaves: swells, riffles and wakes all flatten with it.
    float matCalm = 1.0 - 0.9 * clamp(uFlMatter.x, 0.0, 1.0);
    oceanDisp *= matCalm;
    fold *= matCalm;
    riffZ *= matCalm;
    rip.r *= matCalm;

    if (isWaterfall)
    {
        // Keep vertical/sloped waterfall curtain vertices at their exact authored positions so
        // mesh wings tucked behind canyon cliff walls never poke out through grazing rock faces;
        // horizontal lip vertices still ride the interactive ripple field.
        disp = vec3(0.0, 0.0, rip.r * flatFactor * distFade);
    }
    else
    {
        disp = (oceanDisp + vec3(0.0, 0.0, riffZ + rip.r)) * (flatFactor * distFade);
    }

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
