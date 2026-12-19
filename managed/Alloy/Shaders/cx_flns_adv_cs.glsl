// Live 256x256 2D incompressible Navier-Stokes advection, vorticity-confinement & forcing pass.
// Runs once per stepping frame on the same world box as uFlOrigin (64 m -> 0.25 m/cell, 128 m -> 0.50 m/cell).
// State (RGBA16F): RG = velocity (m/s), B = vorticity omega (1/s), A = wet mask (1.0 wet, 0.0 dry).
// Combines clipped MacCormack semi-Lagrangian advection, CFL-safe viscosity, vorticity confinement,
// outer-sponge relaxation toward baked uFlFlowField (or gentle wind drift), and momentum forcing from
// wading movers, WorldImpulses spell shockwaves/wakes, and waterfall plunge jets.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlVelOut;
uniform sampler2D uFlVel;       // prev velocity field: (ux, uy, omega, wet)
uniform sampler2D uFlObstacle;  // 512x512 baked obstacle map: dry=(solidZ,0,0,-1), wet=(waterZ,wallAng,openness,wallEdge)
uniform sampler2D uFlFlowField; // 128x128 baked Laplace channel-flow field (RG=unitDir, B=Venturi boost, A=wet)
uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC0N;  // FFT Cascade 0: (sx0, sy0, Vx0, Vy0)
uniform sampler2D uFlOceanC1;   // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)

#include "cx_fluidblk.glsl"
#include "cx_impulses.glsl"

const int   CX_FL_NS_N   = 256;
const float CX_FL_NS_INV = 1.0 / 256.0;

vec4 CxNsFetchObs(vec2 simUv, float refWaterZ)
{
    vec2 wxy = uFlOrigin.xy + simUv * uFlOrigin.z;
    vec2 obsUv = CxFluidObsUv(wxy);
    if (obsUv.x < 0.0 || obsUv.y < 0.0 || obsUv.x > 1.0 || obsUv.y > 1.0)
        return vec4(refWaterZ, 0.0, 1.0, 0.0);
    ivec2 otc = clamp(ivec2(floor(obsUv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
    vec4 o = texelFetch(uFlObstacle, otc, 0);
    if (any(isnan(o)) || any(isinf(o)))
        return vec4(refWaterZ, 0.0, 0.0, 0.0);
    return o;
}

vec4 CxNsFetchVel(ivec2 tc)
{
    if (tc.x < 0 || tc.y < 0 || tc.x >= CX_FL_NS_N || tc.y >= CX_FL_NS_N)
        return vec4(0.0);
    vec4 v = texelFetch(uFlVel, tc, 0);
    if (any(isnan(v)) || any(isinf(v)))
        return vec4(0.0);
    return v;
}

vec2 CxNsSampleVelWet(vec2 posCell, vec2 fallback, out vec2 uMin, out vec2 uMax, out bool allWet)
{
    vec2 fc = clamp(posCell - 0.5, vec2(0.0), vec2(float(CX_FL_NS_N) - 1.001));
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = fract(fc);

    vec4 s00 = CxNsFetchVel(c0);
    vec4 s10 = CxNsFetchVel(c0 + ivec2(1, 0));
    vec4 s01 = CxNsFetchVel(c0 + ivec2(0, 1));
    vec4 s11 = CxNsFetchVel(c0 + ivec2(1, 1));

    bool w00 = s00.a > 0.5;
    bool w10 = s10.a > 0.5;
    bool w01 = s01.a > 0.5;
    bool w11 = s11.a > 0.5;
    allWet = w00 && w10 && w01 && w11;

    float bw00 = w00 ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float bw10 = w10 ? f.x * (1.0 - f.y) : 0.0;
    float bw01 = w01 ? (1.0 - f.x) * f.y : 0.0;
    float bw11 = w11 ? f.x * f.y : 0.0;
    float wSum = bw00 + bw10 + bw01 + bw11;

    uMin = vec2(1e6);
    uMax = vec2(-1e6);
    if (w00) { uMin = min(uMin, s00.xy); uMax = max(uMax, s00.xy); }
    if (w10) { uMin = min(uMin, s10.xy); uMax = max(uMax, s10.xy); }
    if (w01) { uMin = min(uMin, s01.xy); uMax = max(uMax, s01.xy); }
    if (w11) { uMin = min(uMin, s11.xy); uMax = max(uMax, s11.xy); }

    if (wSum <= 1e-4)
    {
        uMin = fallback;
        uMax = fallback;
        return fallback;
    }
    return (s00.xy * bw00 + s10.xy * bw10 + s01.xy * bw01 + s11.xy * bw11) / wSum;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_NS_N || tc.y >= CX_FL_NS_N) return;

    vec2 uv = (vec2(tc) + 0.5) * CX_FL_NS_INV;
    vec2 worldXY = uFlOrigin.xy + uv * uFlOrigin.z;
    float nsDx = max(uFlOrigin.z * CX_FL_NS_INV, 0.08);
    float dt = clamp(uFlTime.x, 0.0, 0.05);
    float refWaterZ = uFlOcean.w;
    bool fftReady = (uFlCounts.z & 4) != 0;
    bool obsReady = (uFlCounts.z & 8) != 0;

    vec4 obs = obsReady ? CxNsFetchObs(uv, refWaterZ) : vec4(refWaterZ, 0.0, 1.0, 0.0);
    if (obsReady && obs.a < -0.5)
    {
        imageStore(uFlVelOut, tc, vec4(0.0));
        return;
    }

    float localWaterZ = obsReady ? obs.r : refWaterZ;
    bool hasWallN = obsReady && obs.g > 0.5;
    float wallAng = obs.g - 4.0;
    vec2 wallN = hasWallN ? vec2(cos(wallAng), sin(wallAng)) : vec2(0.0);
    float openness = obsReady ? clamp(obs.b, 0.0, 1.0) : 1.0;
    float wallEdge = obsReady ? clamp(obs.a, 0.0, 1.0) : 0.0;

    // Ambient background velocity prior: baked Laplace river streamlines or gentle open-water wind drift.
    float riverBankSlow = mix(1.0, 0.35, wallEdge);
    float ripRiverGate = (obsReady && uFlRiver.z >= 0.0)
        ? (1.0 - smoothstep(0.18, 0.58, openness))
        : 1.0;
    float rawRiverSpd = length(uFlRiver.xy) * ripRiverGate;
    vec2 uBg = (uFlRiver.xy * ripRiverGate) * riverBankSlow;
    if (obsReady && rawRiverSpd > 0.05)
    {
        vec2 fUv = CxFluidObsUv(worldXY);
        float fMask = CxFluidObsMask(fUv);
        if (fMask > 1e-3)
        {
            vec4 cf = textureLod(uFlFlowField, clamp(fUv, vec2(0.004), vec2(0.996)), 0.0);
            if (!any(isnan(cf)) && !any(isinf(cf)) && dot(cf.xy, cf.xy) > 1e-4)
            {
                vec2 baseDir = uFlRiver.xy / max(length(uFlRiver.xy), 1e-4);
                vec2 curDir = normalize(mix(baseDir, normalize(cf.xy), fMask));
                float curSpd = rawRiverSpd * mix(1.0, clamp(cf.z, 0.72, 1.32), fMask) * riverBankSlow;
                uBg = curDir * curSpd;
            }
        }
    }
    else if (rawRiverSpd <= 0.05)
    {
        uBg += uFlWind.xy * (clamp(uFlWind.z, 0.0, 4.0) * 0.08 * openness);
    }

    // Exact integer clipmap shift aligned to uFlOrigin (8, 8, or 4 cells across Low/Med/High).
    ivec2 nsShift = ivec2(round(uFlShift.xy * (float(CX_FL_NS_N) * uFlShift.w)));
    ivec2 prevTc = tc + nsShift;
    bool prevOob = prevTc.x < 0 || prevTc.y < 0 || prevTc.x >= CX_FL_NS_N || prevTc.y >= CX_FL_NS_N;
    vec4 prevVel = prevOob ? vec4(0.0) : CxNsFetchVel(prevTc);
    bool coldSeed = ((uFlCounts.z & 1) != 0) || prevOob || (prevVel.a < 0.5);

    vec2 uPrev = coldSeed ? uBg : prevVel.xy;
    float wC = coldSeed ? 0.0 : prevVel.z;
    vec2 u = uPrev;

    if (dt <= 1e-5)
    {
        float spd0 = length(u);
        if (spd0 > 6.0) u *= 6.0 / spd0;
        if (any(isnan(u)) || any(isinf(u))) u = vec2(0.0);
        imageStore(uFlVelOut, tc, vec4(u, coldSeed ? 0.0 : clamp(wC, -12.0, 12.0), 1.0));
        return;
    }

    vec2 spLo = smoothstep(vec2(0.0), vec2(0.06), uv);
    vec2 spHi = smoothstep(vec2(0.0), vec2(0.06), vec2(1.0) - uv);
    float sponge = spLo.x * spLo.y * spHi.x * spHi.y;

    if (!coldSeed)
    {
        // ---- 1. Clipped MacCormack Semi-Lagrangian Advection (1st-order fallback near walls/rim) ----
        float cflScale = dt / nsDx;
        vec2 backOff = clamp(uPrev * cflScale, vec2(-2.5), vec2(2.5));
        vec2 backPos = vec2(prevTc) + 0.5 - backOff;

        vec2 uMin, uMax;
        bool allWet;
        vec2 uHat = CxNsSampleVelWet(backPos, uPrev, uMin, uMax, allWet);

        if (allWet && wallEdge <= 0.35 && sponge >= 0.2)
        {
            vec2 fwdOff = clamp(uHat * cflScale, vec2(-2.5), vec2(2.5));
            vec2 dummyMin, dummyMax;
            bool fwdWet;
            vec2 uFwd = CxNsSampleVelWet(backPos + fwdOff, uHat, dummyMin, dummyMax, fwdWet);
            u = fwdWet ? clamp(uHat + 0.5 * (uPrev - uFwd), uMin, uMax) : uHat;
        }
        else
        {
            u = uHat;
        }

        // ---- 2. Mild CFL-Safe Viscous Diffusion ----
        vec4 nL = CxNsFetchVel(prevTc + ivec2(-1, 0));
        vec4 nR = CxNsFetchVel(prevTc + ivec2(1, 0));
        vec4 nD = CxNsFetchVel(prevTc + ivec2(0, -1));
        vec4 nU = CxNsFetchVel(prevTc + ivec2(0, 1));
        vec2 nbSum = vec2(0.0);
        float nbCnt = 0.0;
        if (nL.a > 0.5) { nbSum += nL.xy; nbCnt += 1.0; }
        if (nR.a > 0.5) { nbSum += nR.xy; nbCnt += 1.0; }
        if (nD.a > 0.5) { nbSum += nD.xy; nbCnt += 1.0; }
        if (nU.a > 0.5) { nbSum += nU.xy; nbCnt += 1.0; }
        float viscAlpha = min(0.006 * dt / (nsDx * nsDx), 0.10);
        u += viscAlpha * (nbSum - nbCnt * uPrev);

        // ---- 3. Vorticity Confinement (omega = d(uy)/dx - d(ux)/dy) ----
        float wL = nL.a > 0.5 ? nL.z : 0.0;
        float wR = nR.a > 0.5 ? nR.z : 0.0;
        float wD = nD.a > 0.5 ? nD.z : 0.0;
        float wU = nU.a > 0.5 ? nU.z : 0.0;
        vec2 gradW = vec2(abs(wR) - abs(wL), abs(wU) - abs(wD)) * (0.5 / nsDx);
        float gLen = length(gradW);
        if (gLen > 1e-3)
        {
            vec2 N = gradW / gLen;
            float vortGate = (1.0 - smoothstep(0.40, 0.88, wallEdge)) * sponge;
            vec2 fVort = vec2(N.y * wC, -N.x * wC) * (2.15 * nsDx * vortGate);
            float fLen = length(fVort);
            if (fLen > 6.5) fVort *= 6.5 / fLen;
            u += fVort * dt;
        }
    }

    // ---- 4. Sponge Inflow/Outflow Relaxation, Gentle Prior & Wall Drag ----
    float relaxRate = rawRiverSpd > 0.05 ? mix(7.5, 0.18, sponge) : mix(5.5, 0.09, sponge);
    u = mix(u, uBg, 1.0 - exp(-relaxRate * dt));
    u *= exp(-wallEdge * wallEdge * 2.2 * dt);

    // ---- 4b. FFT Ocean Crest Surge & Wall-Impact / Corner-Eddy Coupling ----
    if (fftReady && openness > 0.08 && rawRiverSpd <= 0.05)
    {
        vec2 uv0 = worldXY / max(uFlOcean.x, 1.0);
        vec2 uv1 = worldXY / max(uFlOcean.y, 1.0);
        vec4 oceanC0  = textureLod(uFlOceanC0,  uv0, 0.0);
        vec4 oceanC0N = textureLod(uFlOceanC0N, uv0, 0.0);
        vec4 oceanC1  = textureLod(uFlOceanC1,  uv1, 0.0);
        if (any(isnan(oceanC0))  || any(isinf(oceanC0)))  oceanC0  = vec4(0.0);
        if (any(isnan(oceanC0N)) || any(isinf(oceanC0N))) oceanC0N = vec4(0.0);
        if (any(isnan(oceanC1))  || any(isinf(oceanC1)))  oceanC1  = vec4(0.0);

        vec2 waveVel = oceanC0N.zw * openness;
        float Dz0 = oceanC0.z * openness;
        float Vz0 = oceanC1.w * openness;

        // Open-water crest Stokes surge (additive so wakes and eddies superpose cleanly).
        float crestW = smoothstep(-0.02, 0.22, Dz0);
        u += waveVel * (0.95 * crestW * openness * dt);

        // Wave impact slap & lateral corner-eddy shedding off walls, quays, piers, and ship hulls.
        if (obsReady && wallEdge > 0.12 && hasWallN)
        {
            float vIntoWall = max(dot(waveVel, -wallN), 0.0);
            float slap = clamp(vIntoWall * 1.25 + max(Dz0 - 0.04, 0.0) * 3.4 + max(Vz0 - 0.10, 0.0) * 0.95, 0.0, 2.6);
            if (slap > 0.08)
            {
                vec2 wallT = vec2(-wallN.y, wallN.x);
                float vTang = dot(waveVel, wallT);
                u += (-wallN * (slap * 2.1) + wallT * (vTang * 1.85)) * (wallEdge * openness * dt);
            }
            if (Dz0 < -0.03)
            {
                u += wallN * (clamp((-Dz0 - 0.03) * 3.2, 0.0, 1.5) * wallEdge * openness * dt);
            }
        }
    }

    // ---- 5. Interactive Momentum Forcing: Wading Movers, Spell Impulses, Waterfall Jets ----
    int moverCount = clamp(uFlCounts.x, 0, CX_FLUID_MAX_MOVERS);
    for (int i = 0; i < moverCount; i++)
    {
        vec4 mp = uFlMoverPos[i];
        vec4 mv = uFlMoverVel[i];
        if (mp.w <= 0.01 || mv.w <= 0.001) continue;

        float mWaterZ = localWaterZ;
        if (obsReady)
        {
            vec2 mUv = CxFluidUv(mp.xy);
            if (mUv.x > 0.002 && mUv.x < 0.998 && mUv.y > 0.002 && mUv.y < 0.998)
            {
                vec4 mObs = CxNsFetchObs(mUv, refWaterZ);
                if (mObs.a < -0.5) continue;
                mWaterZ = mObs.r;
            }
        }
        float zRel = mp.z - mWaterZ;
        if (zRel > 0.16 || zRel < -2.5) continue;
        float zGate = (1.0 - smoothstep(0.02, 0.16, zRel)) * (1.0 - smoothstep(1.8, 2.5, max(-zRel, 0.0)));
        if (zGate <= 1e-3) continue;

        vec2 d = worldXY - mp.xy;
        float rNs = max(max(mp.w, 0.36), nsDx * 1.65);
        float outer = rNs * 3.2;
        float d2 = dot(d, d);
        if (d2 >= outer * outer) continue;

        float dist = sqrt(max(d2, 1e-6));
        vec2 rad = dist > 1e-3 ? d / dist : vec2(1.0, 0.0);
        vec2 relV = mv.xy - uBg;
        float spd = length(relV);
        float effStr = clamp(mv.w, 0.35, 1.5);

        if (spd > 0.15)
        {
            vec2 fwd = relV / spd;
            vec2 side = vec2(-fwd.y, fwd.x);
            float along = dot(d, fwd);
            float across = dot(d, side);

            // Strong grid-resolved core momentum entrainment.
            float gCore = exp(-d2 / (rNs * rNs * 0.68));
            float coreBlend = 1.0 - exp(-24.0 * gCore * zGate * effStr * dt);
            u += (mv.xy * 1.25 - u) * coreBlend;

            // Bluff-body bow parting dipole pushing fluid forward & outward around legs.
            float latSign = clamp(across / max(rNs * 0.55, 0.15), -1.0, 1.0);
            if (along > -0.15 * rNs)
            {
                float bowEnv = exp(-((along - 0.55 * rNs) * (along - 0.55 * rNs)) / (rNs * rNs * 0.85))
                             * exp(-(across * across) / (rNs * rNs * 1.45));
                u += (fwd * 0.75 + side * (latSign * 1.45)) * (spd * 1.35 * bowEnv * zGate * effStr * dt);
            }

            // Twin trailing counter-rotating wake eddies with subtle alternating Karman sway.
            if (along < 0.15 * rNs && along > -2.8 * rNs)
            {
                float wakeBack = clamp((-along) / (2.6 * rNs), 0.0, 1.0);
                float wakeEnv = smoothstep(0.0, 0.25, wakeBack)
                              * (1.0 - smoothstep(0.55, 1.0, wakeBack))
                              * exp(-(across * across) / (rNs * rNs * 1.65));
                float sway = 0.28 * sin(uFlTime.y * 7.2 + float(i) * 2.1);
                vec2 wakeJet = fwd * (0.95 - 0.45 * abs(latSign)) - side * (latSign * 0.85 - sway);
                u += wakeJet * (spd * 1.40 * wakeEnv * zGate * effStr * dt);
            }
        }
        if (-mv.z > 0.35)
        {
            u += rad * (clamp(-mv.z * 0.9, 0.0, 2.5) * exp(-d2 / (rNs * rNs * 1.4)) * zGate * dt);
        }
    }

    float impGain = uImpScale.z;
    if (impGain > 0.0)
    {
        int wn = min(uImpCounts.x, 8);
        for (int i = 0; i < wn; i++)
        {
            vec4 wp = uImpWavePos[i];
            vec4 pm = uImpWaveParam[i];
            float str = uImpWaveTint[i].w;
            if (str <= 0.001) continue;
            float dz = abs(wp.z - localWaterZ);
            if (dz >= 3.2) continue;
            float zGate = 1.0 - smoothstep(1.6, 3.2, dz);

            vec2 d = worldXY - wp.xy;
            float outer = wp.w + 2.6;
            float d2 = dot(d, d);
            if (d2 >= outer * outer) continue;

            float dist = sqrt(max(d2, 1e-6));
            float maxReach = CxImpWaveReach(i, d);
            float wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, dist);
            if (wallGate <= 0.001) continue;

            vec2 rad = dist > 1e-3 ? d / dist : vec2(1.0, 0.0);
            vec2 tang = vec2(-rad.y, rad.x);
            float bandW = max(0.75, wp.w * 0.20);
            float cd = (dist - wp.w) / bandW;
            float ring = exp(-cd * cd);
            float w = str * impGain * zGate * wallGate;
            float swirlSign = sin(pm.w);
            u += (rad * (pm.z * ring * 6.5) + tang * (swirlSign * pm.z * ring * 4.5)) * (w * dt);
        }

        int kn = min(uImpCounts.y, 8);
        for (int i = 0; i < kn; i++)
        {
            vec4 ws = uImpWakeStart[i];
            vec4 we = uImpWakeEnd[i];
            vec2 seg = we.xy - ws.xy;
            float segLen2 = dot(seg, seg);
            float tProj = segLen2 > 1e-6 ? clamp(dot(worldXY - ws.xy, seg) / segLen2, 0.0, 1.0) : 1.0;
            vec3 closest = mix(ws.xyz, we.xyz, tProj);
            if (obsReady)
            {
                vec2 wUv = CxFluidUv(closest.xy);
                if (wUv.x > 0.002 && wUv.x < 0.998 && wUv.y > 0.002 && wUv.y < 0.998
                    && CxNsFetchObs(wUv, refWaterZ).a < -0.5)
                    continue;
            }
            float zRel = closest.z - localWaterZ;
            if (zRel > 0.35 || zRel < -2.2) continue;
            float zGate = (1.0 - smoothstep(0.10, 0.35, zRel)) * (1.0 - smoothstep(1.2, 2.2, max(-zRel, 0.0)));
            if (zGate <= 1e-3) continue;

            if (moverCount > 0)
            {
                vec2 dp0 = we.xy - uFlMoverPos[0].xy;
                if (dot(dp0, dp0) < 1.1) continue;
            }
            vec2 off = worldXY - closest.xy;
            float outer = ws.w + 0.85;
            float d2 = dot(off, off);
            if (d2 >= outer * outer) continue;

            float dist = sqrt(max(d2, 1e-6));
            float m = 1.0 - dist / outer;
            m = m * m;
            vec2 along = segLen2 > 1e-6 ? seg * inversesqrt(segLen2) : vec2(0.0);
            float w = we.w * impGain * zGate * m;
            u += along * (3.2 * w * dt);
        }
    }

    int fallCount = clamp(uFlFallCtrl.x, 0, CX_FLUID_MAX_WATERFALLS);
    if (fallCount > 0 && sponge > 0.05)
    {
        for (int f = 0; f < fallCount; f++)
        {
            vec4 seg = uFlFallSeg[f];
            vec4 meta = uFlFallMeta[f];
            float topZ = meta.x;
            float botZ = meta.y;
            if (abs(localWaterZ - botZ) > 0.85) continue;
            vec2 outDir = dot(meta.zw, meta.zw) > 1e-4 ? normalize(meta.zw) : vec2(0.0, 1.0);
            float segT;
            vec2 closest = CxFlClosestOnSeg(worldXY, seg.xy, seg.zw, segT);
            float dist = length(worldXY - closest);
            if (dist > 3.2) continue;

            float drop = max(topZ - botZ, 0.45);
            float fallE = clamp(sqrt(drop) * 0.46, 0.40, 1.50);
            float jetBand = 1.0 - smoothstep(0.55, 3.2, dist);
            u += outDir * (2.6 * fallE * jetBand * dt);
        }
    }

    float spd = length(u);
    if (spd > 6.0) u *= 6.0 / spd;
    if (any(isnan(u)) || any(isinf(u))) u = vec2(0.0);

    imageStore(uFlVelOut, tc, vec4(u, 0.0, 1.0));
}
