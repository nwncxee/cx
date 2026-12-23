// Fullscreen physically-based underwater camera & half-underwater split-lens dome meniscus pass
// (paired with cx_post_vs.glsl): evaluates the live 3D dual-cascade FFT + ripple heightfield at the
// camera near plane for a millimeter-aligned split-lens waterline with refractive glass-edge meniscus,
// dark TIR core, and bright upper sky-glint rim; applies Beer-Lambert RGB absorption, depth-aware
// in-scattering in the water's own colour, animated world-space underwater caustics, crepuscular sun shafts,
// 3D-parallax suspended marine snow/micro-bubbles, subtle immersion vignette, and emerging wet-lens
// gravity droplets & runoff streaks.
#version 460 core

in vec2 vUV;

#include "cx_pass.glsl"
#include "cx_fluidblk.glsl"
#include "cx_reactive.glsl"

uniform sampler2D uFbColor;    // linear HDR scene snapshot
uniform sampler2D uFbDepth;    // reversed-Z scene depth snapshot (near = 1.0, far = 0.0)
uniform sampler2D uNoise;      // repeating solid_noise texture
uniform sampler2D uFlOceanC0;  // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC1;  // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlSim;      // local interactive ripple/wake clipmap: (h, vh, foam, energy)
uniform sampler2D uFlObstacle; // top-down obstacle & fetch map: wet=(localWaterZ, wallAng, openness, wallEdge)

uniform mat4 uInvVp;           // inverse of jittered reversed-Z main VP (s.MainInvVp)
uniform vec3 uEye;             // world-space camera eye position
uniform vec2 uNearFar;         // (near, far) clip planes (m)
uniform vec4 uUnderParams;     // x = baseWaterZ, y = lensWet (0..1), z = overWater (0 or 1), w = submergeFrac (0..1)
uniform vec3 uUnderTint;       // the water's own colour (linear): the average of the diffuse its surface is drawn with
uniform vec3 uUnderCamRight;   // world-space camera right unit vector
uniform vec3 uUnderCamUp;      // world-space camera up unit vector

out vec4 frag;

/// Unproject screen UV [0..1] and Vulkan reversed-Z depth [0..1] (near=1, far=0) to world space.
vec3 CxUnderUnproject(vec2 uv, float depth)
{
    vec4 h = uInvVp * vec4(uv * 2.0 - 1.0, depth, 1.0);
    float safeW = h.w >= 0.0 ? max(h.w, 1e-7) : min(h.w, -1e-7);
    return h.xyz / safeW;
}

/// Wet-only bilinear read of base water Z and basin fetch openness [0..1] from uFlObstacle.
/// Falls back cleanly to fallbackZ / 0.65 under bridges, overhangs, or outside the obstacle clipmap.
void CxUnderObs(vec2 worldXY, float fallbackZ, out float baseZ, out float openness)
{
    baseZ = fallbackZ;
    openness = 0.65;
    if ((uFlCounts.z & 8) == 0) return;
    vec2 uv = CxFluidObsUv(worldXY);
    float mask = CxFluidObsMask(uv);
    if (mask <= 1e-4) return;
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
    if (wSum <= 1e-4) return;
    float zRaw = (s00.r * w00 + s10.r * w10 + s01.r * w01 + s11.r * w11) / wSum;
    float oRaw = (s00.b * w00 + s10.b * w10 + s01.b * w01 + s11.b * w11) / wSum;
    if (!isnan(zRaw) && !isinf(zRaw)) baseZ = mix(fallbackZ, zRaw, mask);
    if (!isnan(oRaw) && !isinf(oRaw)) openness = mix(0.65, clamp(oRaw, 0.0, 1.0), mask);
}

/// Dual-layer animated underwater caustic filaments matching cx_flwater_fs.glsl.
float CxFlUnderCaustics(vec2 bedXY, float t, vec2 windDir)
{
    vec2 wPerp = vec2(-windDir.y, windDir.x);
    vec2 uvA = bedXY * 0.26 + windDir * (t * 0.068);
    vec2 uvB = bedXY * 0.34 - (windDir * 0.52 - wPerp * 0.85) * (t * 0.052);
    float n0 = texture(uNoise, uvA).r;
    float n1 = texture(uNoise, uvB + vec2(n0 * 0.14, -n0 * 0.11)).r;
    float d = clamp(1.0 - abs(n0 - n1) * 2.85, 0.0, 1.0);
    return d * d * d;
}

/// World-locked 3D-parallax suspended marine snow & micro-bubble layer (subtle & organic).
float CxUnderMoteLayer(vec3 pWorld, float cellScale, float t, float seed)
{
    vec3 q = pWorld * cellScale + vec3(sin(t * 0.28 + seed) * 0.32, cos(t * 0.23 - seed) * 0.32, -t * 0.16);
    vec3 cell = floor(q);
    vec3 f = fract(q);
    vec3 h = fract(sin(vec3(
        dot(cell, vec3(127.1, 311.7, 74.7)),
        dot(cell, vec3(269.5, 183.3, 246.1)),
        dot(cell, vec3(113.5, 271.9, 124.6))
    )) * 43758.5453);
    if (h.x > 0.20) return 0.0;
    vec3 center = vec3(0.22 + 0.56 * h.y, 0.22 + 0.56 * h.z, 0.22 + 0.56 * fract(h.x * 19.7));
    float d = length(f - center);
    float rad = mix(0.028, 0.062, fract(h.y * 13.3));
    return (1.0 - smoothstep(rad * 0.15, rad, d)) * mix(0.45, 1.0, fract(h.z * 7.1));
}

vec2 CxUnderHash2(vec2 p)
{
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

/// Procedural cellular wet-lens water droplets & gravity-sliding runoff streaks.
/// Returns droplet coverage mask [0..1] and outputs convex normal xy (in screen-right / screen-up space).
float CxUnderDropLayer(vec2 pUp, float t, float wet, vec2 grid, float speed, float seed, out vec2 dropNrm)
{
    dropNrm = vec2(0.0);
    if (wet <= 0.005) return 0.0;

    vec2 st = pUp * grid;
    float colId = floor(st.x);
    vec2 colHash = CxUnderHash2(vec2(colId, seed));
    // Slide speed eases from 1.0 to 0.40 as the lens dries, so the distance is the time integral of
    // (0.40 + 0.60 * wet) and never total time times that factor: wet falls every frame, and total time is
    // large, so the product shrinks and the beads run up the glass. wet dries linearly from 1 to 0 over
    // 4.5 s (LENS_WET_MAX_MS), which gives the integral of wet in closed form from wet alone.
    float sinceWet = 4.5 * (1.0 - wet);
    float wetRun = sinceWet - sinceWet * sinceWet * (1.0 / 9.0);
    float slide = speed * (0.45 + 0.65 * colHash.x) * (0.40 * t + 0.60 * wetRun) + colHash.y * 11.7;
    st.y += slide;

    vec2 cell = floor(st);
    vec2 f = fract(st) - vec2(0.5);
    vec2 h = CxUnderHash2(cell + vec2(seed * 7.3, seed * 13.1));

    // Drop density scales naturally with remaining lens wetness so beads evaporate cleanly to zero.
    float presence = smoothstep(0.965 - wet * 0.50, 0.995 - wet * 0.36, h.x);
    if (presence <= 1e-3) return 0.0;

    // Organic per-cell placement + slight sinusoidal meander as droplets slide down the glass.
    float cx = (h.y - 0.5) * 0.62 + sin(st.y * 2.1 + h.x * 6.28318) * 0.06;
    float cy = (fract(h.x * 17.3) - 0.5) * 0.56;
    vec2 d = f - vec2(cx, cy);
    // Elongate gently into a teardrop shape along gravity.
    vec2 dShape = vec2(d.x, d.y * 0.76);
    float rad = mix(0.08, 0.21, fract(h.y * 11.1)) * mix(0.60, 1.0, wet);
    float dist = length(dShape);
    float bead = (1.0 - smoothstep(rad * 0.25, rad, dist)) * presence;

    // Thin trailing water streak left above a sliding bead (pUp.y increases upward -> d.y > 0 is above bead).
    float trailY = smoothstep(0.0, 0.08, d.y) * (1.0 - smoothstep(0.12, 0.48, d.y));
    float trailX = 1.0 - smoothstep(rad * 0.08, rad * 0.42, abs(d.x));
    float trail = trailY * trailX * presence * 0.42 * smoothstep(0.15, 0.85, wet);

    float mask = clamp(max(bead, trail), 0.0, 1.0);
    if (mask > 1e-3)
    {
        vec2 nBead = dShape / max(rad, 1e-4);
        vec2 nTrail = vec2(d.x / max(rad * 0.42, 1e-4), 0.12);
        dropNrm = mix(nTrail, nBead, smoothstep(0.05, 0.35, bead)) * mask;
    }
    return mask;
}

void main()
{
    float simT = uFlTime.y;
    vec2 windDir = dot(uFlWind.xy, uFlWind.xy) > 1e-4 ? normalize(uFlWind.xy) : vec2(0.82, 0.57);

    // ---- 1. Live 3D Wave-Driven Waterline at the Camera Near Plane (P_near) -----------------
    vec3 nearWorld = CxUnderUnproject(vUV, 1.0);
    float baseZ, openness;
    CxUnderObs(nearWorld.xy, uUnderParams.x, baseZ, openness);

    float waveZ = 0.0;
    if ((uFlCounts.z & 4) != 0)
    {
        float invL0 = 1.0 / max(uFlOcean.x, 1.0);
        float invL1 = 1.0 / max(uFlOcean.y, 1.0);
        float fetchAmp = mix(0.04, 1.0, openness);
        float chop = uFlOcean.z * clamp(0.65 + uFlWind.z * 0.45, 0.65, 1.20);
        // 1-step Gerstner horizontal inverse so split-lens wave curve aligns to millimeter accuracy with 3D mesh.
        vec4 c0Guess = textureLod(uFlOceanC0, nearWorld.xy * invL0, 0.0);
        if (any(isnan(c0Guess)) || any(isinf(c0Guess))) c0Guess = vec4(0.0);
        vec2 xy0 = nearWorld.xy - c0Guess.xy * (chop * fetchAmp);
        vec4 c0 = textureLod(uFlOceanC0, xy0 * invL0, 0.0);
        vec4 c1 = textureLod(uFlOceanC1, xy0 * invL1, 0.0);
        if (any(isnan(c0)) || any(isinf(c0))) c0 = vec4(0.0);
        if (any(isnan(c1)) || any(isinf(c1))) c1 = vec4(0.0);
        waveZ = (c0.z + c1.x * 0.45) * fetchAmp;
    }

    float ripEdge;
    float ripZ = CxFluidRead(uFlSim, nearWorld.xy, ripEdge).r;
    if (isnan(ripZ) || isinf(ripZ)) ripZ = 0.0;

    // Subtle organic lens-adhesion capillary wobble (~5 mm) across the glass dome.
    float capWobble = 0.0032 * sin(vUV.x * 19.0 + simT * 2.4)
                    + 0.0018 * cos(vUV.x * 37.0 - simT * 3.1 + vUV.y * 5.0);
    float waterSurfZ = baseZ + waveZ + ripZ + capWobble;

    bool overWater = uUnderParams.z > 0.5;
    float h = overWater ? (nearWorld.z - waterSurfZ) : 10.0;

    // Screen-space derivatives in uniform control flow for exact meniscus width, UV orientation, and aspect ratio.
    float dhx = dFdx(h);
    float dhy = dFdy(h);
    float dh = max(length(vec2(dhx, dhy)), 1e-4);
    vec2 dUvX = dFdx(vUV);
    vec2 dUvY = dFdy(vUV);
    vec2 gradUv = dUvX * dhx + dUvY * dhy;
    float gUvLen = length(gradUv);
    vec2 menDirUv = gUvLen > 1e-7 ? (gradUv / gUvLen) : vec2(0.0, -1.0);

    float menHalf = clamp(0.024, dh * 4.5, dh * 18.0);
    float mNorm = h / max(menHalf, 1e-4);
    float underMask = overWater ? (1.0 - smoothstep(-menHalf * 0.42, menHalf * 0.42, h)) : 0.0;

    // Split-lens curved glass-water meniscus weights (bright upper lip -> dark TIR core -> bright lower underwater edge).
    float menGate = (overWater && abs(mNorm) < 2.2) ? 1.0 : 0.0;
    float menBand = exp(-mNorm * mNorm * 1.75) * menGate;
    float tirArg  = (mNorm + 0.14) * 2.55;
    float rimArg  = (mNorm - 0.48) * 3.10;
    float subArg  = (mNorm + 0.76) * 3.15;
    float menTir  = exp(-tirArg * tirArg) * menGate;
    float menRim  = exp(-rimArg * rimArg) * menGate;
    float menSubRim = exp(-subArg * subArg) * menGate;

    // ---- 2. Underwater Wave Wobble & Meniscus Glass-Edge Refraction UVs ---------------------
    vec2 eLo = smoothstep(vec2(0.0), vec2(0.06), vUV);
    vec2 eHi = smoothstep(vec2(0.0), vec2(0.06), vec2(1.0) - vUV);
    float edgeTaper = eLo.x * eLo.y * eHi.x * eHi.y;
    float menTaper = smoothstep(0.0, 1.25, -mNorm);

    vec2 wOff = vec2(
        sin(vUV.y * 14.0 + simT * 1.55) * 0.62 + cos(vUV.x * 9.0 - vUV.y * 23.0 - simT * 2.10) * 0.38,
        cos(vUV.x * 13.0 - simT * 1.35) * 0.62 + sin(vUV.y * 19.0 + vUV.x * 7.0 + simT * 1.85) * 0.38
    ) * (0.0022 * edgeTaper * menTaper * underMask);
    // Guard refracted UV so underwater wobble never pulls an above-water pixel across the meniscus.
    float airProj = dot(wOff, menDirUv);
    if (airProj > 0.0) wOff -= menDirUv * airProj;

    float menPinch = -sin(clamp(mNorm, -1.5, 1.5) * 2.0943951) * menBand;
    vec2 menRefrUv = menDirUv * (menPinch * 0.0105);
    vec2 menDispUv = menDirUv * (0.0035 * menBand);

    vec2 underUv = clamp(vUV + wOff + menRefrUv * underMask, vec2(0.002), vec2(0.998));

    // Reconstruct scene world position in uniform control flow so dFdx/dFdy surface normals are valid everywhere.
    float rawD = textureLod(uFbDepth, underUv, 0.0).r;
    bool isSky = rawD <= 1e-6;
    vec3 nearRefr = CxUnderUnproject(underUv, 1.0);
    vec3 rayDir;
    vec3 sceneWorld;
    float rayDist;
    if (isSky)
    {
        rayDir = normalize(nearRefr - uEye);
        rayDist = min(uNearFar.y, 48.0);
        sceneWorld = nearRefr + rayDir * rayDist;
    }
    else
    {
        sceneWorld = CxUnderUnproject(underUv, rawD);
        vec3 toScene = sceneWorld - nearRefr;
        rayDist = length(toScene);
        rayDir = rayDist > 1e-4 ? (toScene / rayDist) : normalize(nearRefr - uEye);
    }

    vec3 dPdx = dFdx(sceneWorld);
    vec3 dPdy = dFdy(sceneWorld);
    vec3 rawCross = cross(dPdx, dPdy);
    float cLen = length(rawCross);
    vec3 surfN = cLen > 1e-6 ? (rawCross / cLen) : vec3(0.0, 0.0, 1.0);
    if (dot(surfN, -rayDir) < 0.0) surfN = -surfN;
    // Gracefully suppress grazing/silhouette depth-discontinuity derivative spikes.
    float maxDeriv = max(length(dPdx), length(dPdy));
    float silGuard = 1.0 - smoothstep(rayDist * 0.18 + 0.25, rayDist * 0.45 + 0.70, maxDeriv);
    surfN = normalize(mix(vec3(0.0, 0.0, 1.0), surfN, silGuard));

    // Aspect ratio & world-up screen orientation in uniform control flow for emerging wet-lens droplets.
    float aspect = clamp(abs(dUvY.y) / max(abs(dUvX.x), 1e-6), 0.5, 4.0);
    float dNearZdy = dFdy(nearWorld.z);
    float upUvSign = (dNearZdy * dUvY.y >= 0.0) ? 1.0 : -1.0;

    // Shared area lighting terms.
    float sunElev = smoothstep(0.0, 0.35, uAreaDir.z);
    vec3 waterLight = uAreaDiffuse * (0.26 + 0.54 * sunElev) + uAreaAmbient * 0.88;

    // ---- 3. Underwater World Optics (Beer-Lambert, Caustics, God-Rays, Marine Snow) ---------
    vec3 litUnder = vec3(0.0);
    // Every tint below is the water's own colour, only darker with depth: a swamp is brown from below too.
    vec3 waterTint = max(uUnderTint, vec3(0.0));
    vec3 deepScatterTint = waterTint * 0.45;
    vec3 waterHue = waterTint / max(max(waterTint.r, max(waterTint.g, waterTint.b)), 1e-3);
    if (underMask > 0.001)
    {
        vec2 radial = vUV - vec2(0.5);
        vec2 caOff = radial * (0.00075 * underMask * edgeTaper) + menDispUv * 0.5;
        vec2 uvR = clamp(underUv + caOff, vec2(0.002), vec2(0.998));
        vec2 uvB = clamp(underUv - caOff, vec2(0.002), vec2(0.998));
        vec3 underCol = vec3(
            textureLod(uFbColor, uvR, 0.0).r,
            textureLod(uFbColor, underUv, 0.0).g,
            textureLod(uFbColor, uvB, 0.0).b
        );

        // World-space animated underwater sun/moon caustics on submerged seabeds, rocks, and piers.
        float causticGain = clamp(uFlLook.y, 0.0, 2.0);
        if (causticGain > 0.005 && !isSky && sceneWorld.z < waterSurfZ - 0.05 && rayDist < 24.0)
        {
            float subDepth = max(waterSurfZ - sceneWorld.z, 0.0);
            vec2 caustXY = sceneWorld.xy + subDepth * 0.16 * uAreaDir.xy;
            float cNet = CxFlUnderCaustics(caustXY, simT, windDir);
            float upCatch = smoothstep(-0.12, 0.45, surfN.z) * 0.72 + smoothstep(-0.25, 0.15, surfN.z) * 0.28;
            float depthFade = exp(-subDepth * 0.22) * smoothstep(0.05, 0.24, subDepth);
            float distFade = 1.0 - smoothstep(10.0, 22.0, rayDist);
            vec3 cLight = uAreaDiffuse * (sunElev * 1.45) + uAreaAmbient * 0.26;
            underCol += (underCol * 0.82 + vec3(0.065)) * cNet * cLight * (upCatch * depthFade * distFade * causticGain);
        }

        // Beer-Lambert absorption, even across the channels, & depth-aware in-scattering.
        float clarity = clamp(uFlLook.x, 0.25, 2.5);
        float sigma = 0.17 / clarity;
        float transmittance = exp(-rayDist * sigma);

        float camSubDepth = max(waterSurfZ - uEye.z, 0.0);
        float midSubDepth = max(waterSurfZ - (nearRefr.z + rayDir.z * min(rayDist, 14.0) * 0.5), 0.0);
        float depthMix = clamp(smoothstep(0.0, 7.0, midSubDepth) * 0.75 + smoothstep(0.0, 5.0, camSubDepth) * 0.25, 0.0, 1.0);
        vec3 scatterTint = mix(waterTint, deepScatterTint, depthMix);
        vec3 inScatter = scatterTint * waterLight;
        litUnder = underCol * transmittance + inScatter * (1.0 - transmittance);

        // Crepuscular underwater god-rays / sun forward scatter through animated wave-projected shafts.
        float sunCos = clamp(dot(rayDir, uAreaDir), 0.0, 1.0);
        float upBias = smoothstep(-0.15, 0.75, rayDir.z);
        float shaftDist = smoothstep(0.5, 8.0, rayDist);
        float shaftDepth = exp(-camSubDepth * 0.14);
        vec2 shaftUv = (nearRefr.xy + rayDir.xy * 3.5) * 0.18 + windDir * (simT * 0.08);
        float s0 = texture(uNoise, shaftUv).r;
        float s1 = texture(uNoise, shaftUv * 1.9 - windDir * (simT * 0.05) + vec2(3.1, 1.7)).r;
        float shaftPat = smoothstep(0.32, 0.84, s0 * 0.62 + s1 * 0.38);
        float phase = pow(sunCos, 4.0) * 0.65 + pow(sunCos, 16.0) * 0.55 + 0.12;
        litUnder += mix(waterHue, vec3(1.0), 0.35) * 0.70 * uAreaDiffuse
                  * (sunElev * shaftDist * shaftDepth * upBias * phase * shaftPat * 0.28 * clamp(clarity, 0.5, 1.5));

        // 2 parallax layers of suspended marine snow / micro-bubbles (strictly occluded by solid depth).
        float mNear = 0.0;
        if (rayDist > 1.8)
        {
            vec3 pNear = nearRefr + rayDir * 2.2;
            if (pNear.z < waterSurfZ - 0.08)
                mNear = CxUnderMoteLayer(pNear, 1.65, simT, 1.3) * smoothstep(1.8, 2.5, rayDist);
        }
        float mMid = 0.0;
        if (rayDist > 4.6)
        {
            vec3 pMid = nearRefr + rayDir * 5.5;
            if (pMid.z < waterSurfZ - 0.08)
                mMid = CxUnderMoteLayer(pMid, 0.95, simT * 0.85, 4.7) * smoothstep(4.6, 6.0, rayDist);
        }
        vec3 moteCol = mix(scatterTint * 2.4, vec3(0.67), 0.35) * waterLight;
        litUnder += moteCol * (mNear * 0.28 + mMid * 0.16);

        // Subtle immersion edge vignette (~10% at screen corners when submerged).
        vec2 vCtr = (vUV - vec2(0.5)) * vec2(1.15, 1.0);
        float vig = 1.0 - smoothstep(0.32, 0.88, dot(vCtr, vCtr)) * (0.10 * underMask);
        litUnder *= vig;
    }

    // ---- 4. Above-Water Scene + Emerging Wet-Lens Droplets & Water Runoff -------------------
    vec3 airCol = vec3(0.0);
    float dropMask = 0.0;
    if (underMask < 0.999)
    {
        float wet = clamp(uUnderParams.y, 0.0, 1.0) * (1.0 - underMask);
        if (wet > 0.005)
        {
            float yUp = upUvSign > 0.0 ? vUV.y : (1.0 - vUV.y);
            vec2 pUp = vec2(vUV.x * aspect, yUp);
            vec2 nBig, nSmall;
            float mBig   = CxUnderDropLayer(pUp, simT, wet, vec2(6.5, 4.5), 0.34, 1.7, nBig);
            float mSmall = CxUnderDropLayer(pUp + vec2(0.37, 0.19), simT, wet, vec2(14.0, 9.5), 0.18, 5.3, nSmall);
            dropMask = clamp(max(mBig, mSmall * 0.78), 0.0, 1.0);
            vec2 dropN = nBig + nSmall * 0.65;

            // Convert convex droplet normal into texture UV offset (screen-right = +X, screen-up = upUvSign * Y).
            vec2 uvBend = vec2(dropN.x / aspect, dropN.y * upUvSign) * (-0.017 * wet);
            vec2 dropUv = clamp(vUV + uvBend, vec2(0.002), vec2(0.998));
            airCol = textureLod(uFbColor, dropUv, 0.0).rgb;

            // Subtle convex droplet darkening at outer contact rim + pinpoint specular glint from sun/sky.
            vec2 sunScr = vec2(dot(uAreaDir, uUnderCamRight), dot(uAreaDir, uUnderCamUp));
            vec2 light2D = length(sunScr) > 1e-3 ? normalize(sunScr) : normalize(vec2(0.35, 0.85));
            float nLen = length(dropN);
            vec2 nDir = nLen > 1e-4 ? (dropN / nLen) : vec2(0.0, 1.0);
            float spec = pow(max(dot(nDir, light2D), 0.0), 10.0) * smoothstep(0.18, 0.85, nLen) * dropMask;
            float rimShade = smoothstep(0.45, 0.95, nLen) * dropMask;
            airCol *= (1.0 - rimShade * 0.16 * wet);
            vec3 dropSpecCol = uAreaDiffuse * (0.50 + 0.55 * sunElev) + uAreaAmbient * 0.85 + airCol * 0.60;
            airCol += dropSpecCol * (spec * 0.62 * wet);
        }
        else
        {
            airCol = textureLod(uFbColor, vUV, 0.0).rgb;
        }
    }

    // ---- 5. Composite Underwater + Split-Lens Meniscus Band ---------------------------------
    vec3 col = mix(airCol, litUnder, underMask);

    if (menBand > 0.001)
    {
        // Refractive glass-edge bend with RGB chromatic split across the curved water-glass ribbon.
        vec2 mUvG = clamp(vUV + menRefrUv, vec2(0.002), vec2(0.998));
        vec2 mUvR = clamp(mUvG + menDispUv, vec2(0.002), vec2(0.998));
        vec2 mUvB = clamp(mUvG - menDispUv, vec2(0.002), vec2(0.998));
        vec3 menCol = vec3(
            textureLod(uFbColor, mUvR, 0.0).r,
            textureLod(uFbColor, mUvG, 0.0).g,
            textureLod(uFbColor, mUvB, 0.0).b
        );
        col = mix(col, menCol, menBand * 0.65);

        // Dark total-internal-reflection core inside the curved water-glass meniscus.
        vec3 tirCore = deepScatterTint * waterLight * 0.28;
        col = mix(col, tirCore, menTir * 0.84);

        // Crisp bright sky/firelight specular rim along the upper meniscus lip + subtle lower refracted rim.
        float lipRipple = 0.74 + 0.26 * sin(vUV.x * 47.0 + simT * 3.8);
        float sunGlint = pow(max(dot(normalize(nearWorld - uEye), uAreaDir), 0.0), 12.0) * sunElev;
        vec3 localSheen = max(menCol, vec3(0.09)) * 1.35;
        vec3 rimCol = (localSheen + uAreaAmbient * 1.15 + uAreaDiffuse * (0.58 * sunElev + 1.35 * sunGlint))
                    * 0.94;
        col += rimCol * (menRim * lipRipple * 0.78);
        col += (mix(waterHue, vec3(1.0), 0.35) * 0.50 * max(waterLight, vec3(0.18)) + localSheen * 0.35)
             * (menSubRim * lipRipple * 0.45);
    }

    frag = vec4(max(col, vec3(0.0)), 1.0);
    // Mark meniscus ribbon, underwater pixels, and wet-lens droplets reactive for FSR 3.1 / TAA.
    fragReact = clamp(max(menBand * 0.92, max(underMask * 0.35, dropMask * 0.65)), 0.0, 0.92);
}
