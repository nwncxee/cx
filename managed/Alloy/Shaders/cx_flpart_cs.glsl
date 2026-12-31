// GPU fluid splash particle integrator & live-list compactor.
// Integrates airborne droplets (kind 0) and spray plumes (kind 1) under gravity/wind/drag,
// detects landing against either dry stone quays/ship decks (uFlObstacle.a < -0.5 -> persistent
// standing water puddle kind 2 or frothy overtopping foam wash kind 4) OR the live 3D FFT + ripple
// water surface (uFlObstacle.a >= 0.0 -> expanding concentric impact ring kind 3), advances sliding
// overtop foam wash sheets across solidTopZ and converts them seamlessly into lingering standing
// water puddles when they settle, and compacts DrawIndirect indices.
#version 460 core
layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

#include "cx_fluidblk.glsl"

layout(rg16f, binding = 0) uniform image2D uFlGroundWetOut;
uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlSim;       // Local interactive ripple state: (h, vh, foam, energy)
uniform sampler2D uFlObstacle;  // Top-down obstacle map: dry=(solidZ,0,0,-1), wet=(localWaterZ,wallNx,wallNy,wallEdge>=0)
uniform sampler2D uFlHull;      // Dry hulls of boats and ships: R > 0.5 inside, falling by 0.1 every 0.1 m outward
uniform sampler2D uFlSolidDep;  // Top-down solid terrain/rock depth (512x512 D32F) for exact waterfall rock-ledge impacts

struct CxFluidPart
{
    vec4 posAge;    // xyz = world position, w = age (s)
    vec4 velLife;   // xyz = velocity (m/s), w = lifetime (s); <= 0 means dead
    vec4 aux;       // x = size (m), y = kind (0=droplet, 1=spray plume, 2=wet puddle, 3=water ring, 4=overtop foam wash), z = seed [0..1], w = floorZ (m)
};

layout(std430, binding = 14) buffer CxFluidParts
{
    CxFluidPart uFlParts[];
};

layout(std430, binding = 15) buffer CxFluidCmd
{
    uint uFlVertexCount;
    uint uFlInstanceCount;
    uint uFlFirstVertex;
    uint uFlFirstInstance;
    uint uFlSpawnCursor;
    uint uFlLiveCount;
    uint uFlPad0;
    uint uFlPad1;
    uint uFlLiveIdx[];
};

float CxPartWaterZ(vec2 worldXY, float baseZ)
{
    float oceanDz = 0.0;
    if ((uFlCounts.z & 4) != 0)
    {
        float dz = textureLod(uFlOceanC0, worldXY / max(uFlOcean.x, 1.0), 0.0).z;
        if (!isnan(dz) && !isinf(dz)) oceanDz = clamp(dz, -1.5, 1.5);
    }
    float edge;
    float ripH = CxFluidRead(uFlSim, worldXY, edge).r;
    if (isnan(ripH) || isinf(ripH)) ripH = 0.0;
    return baseZ + oceanDz + ripH;
}

uint CxPartHash(uint x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

float CxPartRand(uvec3 p)
{
    uint h = CxPartHash(p.x ^ CxPartHash(p.y ^ CxPartHash(p.z)));
    return float(h & 0x00ffffffu) * (1.0 / 16777216.0);
}

vec4 CxPartObs(vec2 worldXY, bool obsReady, out bool inBounds)
{
    vec2 uv = CxFluidObsUv(worldXY);
    inBounds = obsReady && uv.x > 0.002 && uv.x < 0.998 && uv.y > 0.002 && uv.y < 0.998;
    if (!inBounds) return vec4(uFlOcean.w, 0.0, 0.0, 0.0);
    ivec2 otc = clamp(ivec2(floor(uv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
    vec4 o = texelFetch(uFlObstacle, otc, 0);
    if (any(isnan(o)) || any(isinf(o)))
        return vec4(uFlOcean.w, 0.0, 0.0, 0.0);
    return o;
}

/// Is this spot aboard a boat? Water does not pool there, which would read as a leak. Reaches 0.25 m past the
/// opening, for decks that overhang it.
bool CxPartInHull(vec2 worldXY)
{
    vec2 uv = CxFluidObsUv(worldXY);
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThanEqual(uv, vec2(1.0)))) return false;
    return texelFetch(uFlHull, ivec2(uv * CX_FL_HULL_RES), 0).r > 0.25;
}

/// True iff worldXY sits on a wide, flat dry quay/deck (rejects narrow bollards, steep rocks, and off-map voids).
bool CxPartFlatDry(vec2 worldXY, float zRef, bool obsReady)
{
    if (!obsReady || zRef >= uFlOcean.w + 3.2) return false;
    const vec2 offs[4] = vec2[4](vec2(0.24, 0.0), vec2(-0.24, 0.0), vec2(0.0, 0.24), vec2(0.0, -0.24));
    for (int i = 0; i < 4; i++)
    {
        bool ok;
        vec4 nb = CxPartObs(worldXY + offs[i], obsReady, ok);
        if (!ok || nb.a >= -0.5 || abs(nb.r - zRef) > 0.20)
            return false;
    }
    return true;
}

/// Stamp wave-spillage / landing droplet wetness into uFlGroundWetOut (premultiplied RG16F: R=wet, G=wet*topZ).
void CxPartStampWetTexel(ivec2 tc, int gridN, float addWet, float topZ)
{
    if (tc.x < 0 || tc.y < 0 || tc.x >= gridN || tc.y >= gridN || addWet <= 0.01) return;
    vec2 cur = imageLoad(uFlGroundWetOut, tc).rg;
    if (any(isnan(cur)) || any(isinf(cur))) cur = vec2(0.0);
    float curWet = clamp(cur.x, 0.0, 1.0);
    float newWet = max(curWet, clamp(addWet, 0.0, 1.0));
    float newTop = curWet > 1e-4 ? max(cur.y / curWet, topZ) : topZ;
    imageStore(uFlGroundWetOut, tc, vec4(newWet, newWet * newTop, 0.0, 0.0));
}

void CxPartStampWet(vec2 worldXY, float floorZ, float centerWet, float edgeWet)
{
    int gridN = max(int(uFlShift.z + 0.5), 16);
    vec2 uv = CxFluidUv(worldXY);
    if (uv.x <= 0.002 || uv.x >= 0.998 || uv.y <= 0.002 || uv.y >= 0.998 || CxPartInHull(worldXY)) return;
    ivec2 tc = clamp(ivec2(floor(uv * float(gridN))), ivec2(0), ivec2(gridN - 1));
    float topZ = floorZ + 0.14;
    CxPartStampWetTexel(tc, gridN, centerWet, topZ);
    if (edgeWet > 0.02)
    {
        CxPartStampWetTexel(tc + ivec2(1, 0), gridN, edgeWet, topZ);
        CxPartStampWetTexel(tc + ivec2(-1, 0), gridN, edgeWet, topZ);
        CxPartStampWetTexel(tc + ivec2(0, 1), gridN, edgeWet, topZ);
        CxPartStampWetTexel(tc + ivec2(0, -1), gridN, edgeWet, topZ);
    }
}

void main()
{
    uint id = gl_GlobalInvocationID.x;
    uint cap = uint(max(uFlCounts.y, 0));

    // Keep the fixed TriangleStrip quad DrawIndirect fields valid.
    if (id == 0u)
    {
        uFlVertexCount = 4u;
        uFlFirstVertex = 0u;
        uFlFirstInstance = 0u;
    }

    if (id >= cap) return;

    if ((uFlCounts.z & 1) != 0)
    {
        uFlParts[id].velLife.w = 0.0;
        return;
    }

    CxFluidPart p = uFlParts[id];
    float dt = clamp(uFlTime.x, 0.0, 0.05);
    if (p.velLife.w <= 0.0 || any(isnan(p.posAge)) || any(isnan(p.velLife)))
    {
        // Race-free per-thread drip spawning: each frame a sliding window of 2*moverCount dead slots
        // checks dripping wet objects encoded with negative radius (mp.w < -0.01) in uFlMoverPos/Vel: a drop
        // comes up within that radius of mp.xy, between the heights mv.w and mv.x. mp.z is the floor.
        int moverCount = clamp(uFlCounts.x, 0, CX_FLUID_MAX_MOVERS);
        if (moverCount > 0 && (uFlCounts.z & 2) != 0 && uFlLook.w > 0.01 && dt > 1e-4)
        {
            uint dripBase = (uint(uFlCounts.w) * 37u) % cap;
            uint rel = (id + cap - dripBase) % cap;
            if (rel < uint(moverCount) * 2u)
            {
                uint mIdx = rel >> 1u;
                vec4 mp = uFlMoverPos[mIdx];
                vec4 mv = uFlMoverVel[mIdx];
                if (mp.w < -0.01 && mv.y > 0.05 && mv.z > 0.001)
                {
                    uint seed = uint(uFlCounts.w) * 1664525u + id * 1013904223u + mIdx * 2654435761u;
                    float rProb = CxPartRand(uvec3(id, mIdx, seed + 1u));
                    float spawnProb = clamp(mv.z * dt * 11.0 * uFlLook.w, 0.0, 0.85);
                    if (rProb < spawnProb)
                    {
                        float rAng = CxPartRand(uvec3(id, mIdx, seed + 2u));
                        float rRad = CxPartRand(uvec3(id, mIdx, seed + 3u));
                        float rZ = CxPartRand(uvec3(id, mIdx, seed + 4u));
                        float rSz = CxPartRand(uvec3(id, mIdx, seed + 5u));
                        float rVx = CxPartRand(uvec3(id, mIdx, seed + 6u));
                        float rVy = CxPartRand(uvec3(id, mIdx, seed + 7u));
                        float rad = min(-mp.w, 1.2) * (0.25 + 0.55 * sqrt(rRad));
                        float ang = rAng * 6.2831853;
                        vec3 spawnPos = vec3(mp.x + cos(ang) * rad, mp.y + sin(ang) * rad, mix(mv.w, max(mv.x, mv.w), rZ));
                        vec3 spawnVel = vec3((rVx - 0.5) * 0.22, (rVy - 0.5) * 0.22, -0.22 - 0.30 * rSz);
                        p.posAge = vec4(spawnPos, 0.0);
                        p.velLife = vec4(spawnVel, mix(0.55, 0.95, rSz));
                        p.aux = vec4(mix(0.014, 0.023, rSz), 0.0, rAng, mp.z);
                        uFlParts[id] = p;
                        uint slot = atomicAdd(uFlInstanceCount, 1u);
                        if (slot < cap) uFlLiveIdx[slot] = id;
                        return;
                    }
                }
            }
        }
        // Race-free per-thread waterfall plunge & rock-bounce spawner: probes uFlSolidDep directly
        // across the full curved curtain band (so overhead Water24 never hides rock ledges/boulders
        // underneath it) and launches frothy spray plumes (kind 1), arcing droplets (kind 0), and
        // wispy mist (kind 5) directly off the exact 3D rock surface or lower plunge pool.
        int fallCount = clamp(uFlFallCtrl.x, 0, CX_FLUID_MAX_WATERFALLS);
        if (fallCount > 0 && (uFlCounts.z & 2) != 0 && uFlLook.w > 0.01 && dt > 1e-4)
        {
            uint fallBase = (uint(uFlCounts.w) * 53u + 19u) % cap;
            uint fRel = (id + cap - fallBase) % cap;
            uint slotsPerFall = 5u;
            if (fRel < uint(fallCount) * slotsPerFall)
            {
                uint fIdx = fRel / slotsPerFall;
                vec4 seg = uFlFallSeg[fIdx];
                vec4 meta = uFlFallMeta[fIdx];
                float topZ = meta.x;
                float botZ = meta.y;
                float drop = max(topZ - botZ, 0.45);
                vec2 outDir = dot(meta.zw, meta.zw) > 1e-4 ? normalize(meta.zw) : vec2(0.0, 1.0);
                vec2 tang = vec2(-outDir.y, outDir.x);
                float fallE = clamp(sqrt(drop) * 0.48, 0.45, 1.45);

                uint fSeed = uint(uFlCounts.w) * 1664525u + id * 1013904223u + fIdx * 2246822519u;
                float rProb = CxPartRand(uvec3(id, fIdx, fSeed + 1u));
                float spawnProb = clamp(dt * 11.5 * uFlLook.w * clamp(fallE, 0.5, 1.3), 0.0, 0.42);
                if (rProb < spawnProb)
                {
                    float rSeg  = CxPartRand(uvec3(id, fIdx, fSeed + 2u));
                    float rPick = CxPartRand(uvec3(id, fIdx, fSeed + 3u));
                    float rSpd  = CxPartRand(uvec3(id, fIdx, fSeed + 4u));
                    float rSide = CxPartRand(uvec3(id, fIdx, fSeed + 5u)) * 2.0 - 1.0;
                    float rSz   = CxPartRand(uvec3(id, fIdx, fSeed + 6u));
                    float rOff  = CxPartRand(uvec3(id, fIdx, fSeed + 7u));
                    // Span across the curtain width, probing both slightly behind the straight chord
                    // (where curved side wings hit jutting rock ledges) and right on the plunge line.
                    float segU = mix(0.04, 0.96, rSeg);
                    float curveBack = 4.0 * (segU - 0.5) * (segU - 0.5); // 0 at center, 1 at curved side wings
                    float fwdProbe = mix(0.05, -0.58, curveBack) + (rOff - 0.5) * 0.42;
                    vec2 baseXY = mix(seg.xy, seg.zw, segU) + outDir * fwdProbe;

                    // Read exact solid terrain/rock height directly from uFlSolidDep (never masked by
                    // overhead Water24 in uFlObstacle!), falling back to uFlObstacle when needed.
                    float impactZ = botZ;
                    bool isRockBounce = false;
                    bool spawnObsReady = (uFlCounts.z & 8) != 0;
                    if (spawnObsReady)
                    {
                        vec2 sUv = CxFluidObsUv(baseXY);
                        if (sUv.x <= 0.002 || sUv.x >= 0.998 || sUv.y <= 0.002 || sUv.y >= 0.998)
                        {
                            p.velLife.w = 0.0;
                            uFlParts[id] = p;
                            return;
                        }
                        ivec2 stc = clamp(ivec2(floor(sUv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
                        float sD = texelFetch(uFlSolidDep, stc, 0).r;
                        float refZ = uFlOcean.w;
                        float solidZ = (!isnan(sD) && !isinf(sD) && sD > 1e-4)
                            ? mix(refZ - CX_FL_OBS_Z_BELOW, refZ + CX_FL_OBS_Z_ABOVE, clamp(sD, 0.0, 1.0))
                            : (botZ - 2.0);
                        vec4 spObs = texelFetch(uFlObstacle, stc, 0);
                        // High dry canyon wall above the waterfall crest -> reject cleanly.
                        if (solidZ >= topZ - 0.28 || (spObs.a < -0.5 && spObs.r >= topZ - 0.28))
                        {
                            p.velLife.w = 0.0;
                            uFlParts[id] = p;
                            return;
                        }
                        if (solidZ > botZ + 0.08)
                        {
                            // Mid-fall rock ledge or protruding boulder under the falling curtain!
                            impactZ = solidZ;
                            isRockBounce = true;
                            CxPartStampWet(baseXY, solidZ, 0.94, 0.60);
                        }
                        else if (spObs.a < -0.5 && spObs.r > botZ + 0.08 && spObs.r < topZ - 0.28)
                        {
                            impactZ = spObs.r;
                            isRockBounce = true;
                            CxPartStampWet(baseXY, spObs.r, 0.94, 0.60);
                        }
                        else if (spObs.a < -0.5 || abs(spObs.r - botZ) > 0.85)
                        {
                            // Neither a mid-fall rock ledge nor the lower plunge pool (e.g., upper flat pool).
                            p.velLife.w = 0.0;
                            uFlParts[id] = p;
                            return;
                        }
                    }

                    // Rock impacts rebound briskly outward & upward off the ledge and cascade down into the pool.
                    float bounceOut = isRockBounce ? 1.45 : 1.0;
                    float bounceUp  = isRockBounce ? 1.30 : 1.0;

                    if (rPick < 0.16)
                    {
                        // Subtle airy mist hugging the plunge pool or curling off rock bounce ledges (kind 5).
                        vec3 sp = vec3(baseXY + outDir * (isRockBounce ? 0.18 : 0.06), impactZ + 0.14 + rSpd * 0.20);
                        vec3 sv = vec3(outDir * (0.45 + 0.50 * rSpd) * bounceOut + tang * (rSide * 0.22),
                                       (0.08 + 0.16 * rSz) * bounceUp);
                        p.posAge  = vec4(sp, 0.0);
                        p.velLife = vec4(sv, mix(1.0, 1.7, rSz));
                        p.aux     = vec4(mix(0.24, 0.42, rSz), 5.0, rSeg, botZ);
                    }
                    else if (rPick < 0.56)
                    {
                        // Frothy whitewater spray plume bursting directly off the rock ledge or plunge seam (kind 1).
                        vec3 sp = vec3(baseXY + outDir * (isRockBounce ? 0.20 : 0.08), impactZ + 0.10 + rSpd * 0.16);
                        vec3 sv = vec3(outDir * (0.75 + 1.05 * rSpd) * fallE * bounceOut + tang * (rSide * 0.32),
                                       (0.68 + 1.05 * rSz) * fallE * bounceUp);
                        p.posAge  = vec4(sp, 0.0);
                        p.velLife = vec4(sv, mix(0.45, 0.85, rSz));
                        p.aux     = vec4(mix(0.18, 0.34, rSz), 1.0, rSeg, botZ);
                    }
                    else
                    {
                        // Sparkling splash droplet (kind 0) rebounding off rock/boulder & arcing into the lower pool.
                        vec3 sp = vec3(baseXY + outDir * (isRockBounce ? 0.16 : 0.06), impactZ + 0.10 + rSpd * 0.18);
                        vec3 sv = vec3(outDir * (1.05 + 1.75 * rSpd) * fallE * bounceOut + tang * (rSide * 0.45),
                                       (1.35 + 1.95 * rSz) * fallE * bounceUp);
                        p.posAge  = vec4(sp, 0.0);
                        p.velLife = vec4(sv, mix(0.50, 1.05, rSz));
                        p.aux     = vec4(mix(0.030, 0.056, rSz), 0.0, rSeg, botZ);
                    }
                    uFlParts[id] = p;
                    uint slot = atomicAdd(uFlInstanceCount, 1u);
                    if (slot < cap) uFlLiveIdx[slot] = id;
                    return;
                }
            }
        }
        p.velLife.w = 0.0;
        uFlParts[id] = p;
        return;
    }

    bool obsReady = (uFlCounts.z & 8) != 0;
    float kind = p.aux.y;
    p.posAge.w += dt;

    bool pools = (kind > 1.5 && kind < 2.5) || (kind > 3.5 && kind < 4.5);
    if (pools && obsReady && CxPartInHull(p.posAge.xy))
    {
        p.velLife.w = 0.0;
        uFlParts[id] = p;
        return;
    }

    if (p.posAge.w >= p.velLife.w)
    {
        // Overtopping foam wash (kind 4) settles seamlessly into a lingering standing water puddle (kind 2)
        // on flat dry quays/decks instead of simply disappearing.
        if (kind >= 3.5 && kind < 4.5)
        {
            bool inBounds;
            vec4 obs = CxPartObs(p.posAge.xy, obsReady, inBounds);
            if (inBounds && obs.a < -0.5 && CxPartFlatDry(p.posAge.xy, obs.r, obsReady))
            {
                p.posAge.z = obs.r + 0.015;
                p.posAge.w = 0.0;
                p.velLife = vec4(0.0, 0.0, 0.0, mix(14.0, 22.0, p.aux.z));
                p.aux.x = max(p.aux.x * 1.10, mix(0.45, 0.80, p.aux.z));
                p.aux.y = 2.0;
                p.aux.w = obs.r;
                uFlParts[id] = p;
                uint slot = atomicAdd(uFlInstanceCount, 1u);
                if (slot < cap) uFlLiveIdx[slot] = id;
                return;
            }
        }
        p.velLife.w = 0.0;
        uFlParts[id] = p;
        return;
    }

    if (kind < 1.5)
    {
        bool isDrop = kind < 0.5;
        // Gravity + wind advection + air drag.
        p.velLife.z -= (isDrop ? 9.81 : 2.4) * dt;
        vec2 windPush = uFlWind.xy * (uFlWind.z * 0.45);
        float drag = isDrop ? 0.45 : 2.1;
        p.velLife.xy += (windPush - p.velLife.xy * drag) * dt;
        if (!isDrop) p.velLife.z *= exp(-1.5 * dt);

        p.posAge.xyz += p.velLife.xyz * dt;

        bool inBounds;
        vec4 obs = CxPartObs(p.posAge.xy, obsReady, inBounds);
        bool isBodyDrip = isDrop && p.aux.x < 0.0245;
        bool isDry = inBounds ? (obs.a < -0.5) : isBodyDrip;
        float localWaterZ = (inBounds && obs.a >= 0.0) ? obs.r : uFlOcean.w;
        float waterZ = CxPartWaterZ(p.posAge.xy, localWaterZ);
        float floorZ = isDry ? (inBounds ? obs.r : p.aux.w) : waterZ;

        if (p.velLife.z < 0.0 && p.posAge.z <= floorZ + 0.03)
        {
            if (isDrop)
            {
                if (isBodyDrip && isDry)
                {
                    // Body-drip landing on dry ground: stamp a small damp spot into the 60 s ground wetness map
                    // and occasionally spawn a tiny puddle speck (25%), never a large wave wash sheet.
                    if (dt > 1e-4) CxPartStampWet(p.posAge.xy, floorZ, 0.60, 0.0);
                    float dripPick = fract(p.aux.z * 9.17 + float(id & 63u) * 0.015625);
                    bool canSpot = (!inBounds || CxPartFlatDry(p.posAge.xy, obs.r, obsReady)) && dripPick < 0.25;
                    if (canSpot)
                    {
                        p.posAge.z = floorZ + 0.015;
                        p.posAge.w = 0.0;
                        p.velLife = vec4(0.0, 0.0, 0.0, mix(3.5, 6.5, p.aux.z));
                        p.aux.x = mix(0.055, 0.11, p.aux.z);
                        p.aux.y = 2.0;
                        p.aux.w = floorZ;
                    }
                    else
                    {
                        p.velLife.w = 0.0;
                    }
                }
                else if (isDry)
                {
                    // Every wave splash landing on dry stone/wood/deck soaks the ground for 60 s.
                    if (dt > 1e-4) CxPartStampWet(p.posAge.xy, obs.r, 0.94, 0.66);
                    if (CxPartFlatDry(p.posAge.xy, obs.r, obsReady))
                    {
                        // Flat dry stone quay / ship deck landing:
                        // 75% lingering standing water puddle (kind 2), 25% frothy wash (kind 4, which also turns into kind 2).
                        float pick = fract(p.aux.z * 7.31 + float(id & 63u) * 0.015625);
                        if (pick < 0.75)
                        {
                            p.posAge.z = obs.r + 0.015;
                            p.posAge.w = 0.0;
                            p.velLife = vec4(0.0, 0.0, 0.0, mix(11.0, 18.0, p.aux.z));
                            p.aux.x = mix(0.28, 0.56, p.aux.z);
                            p.aux.y = 2.0;
                            p.aux.w = obs.r;
                        }
                        else
                        {
                            p.posAge.z = obs.r + 0.022;
                            p.posAge.w = 0.0;
                            vec2 slide = p.velLife.xy * 0.28;
                            float sLen = length(slide);
                            if (sLen > 0.80) slide *= 0.80 / sLen;
                            p.velLife = vec4(slide, 0.0, mix(2.0, 3.4, p.aux.z));
                            p.aux.x = mix(0.28, 0.50, p.aux.z);
                            p.aux.y = 4.0;
                            p.aux.w = obs.r;
                        }
                    }
                    else
                    {
                        // Narrow wooden piling, wall top, or off-map void -> droplet dissipates cleanly.
                        p.velLife.w = 0.0;
                    }
                }
                else
                {
                    // True open water landing: 18% emit a subtle ripple ring; the rest merge cleanly into the water.
                    float ringPick = fract(p.aux.z * 11.73 + float(id & 31u) * 0.03125);
                    if (ringPick < 0.18)
                    {
                        p.posAge.z = waterZ + 0.015;
                        p.posAge.w = 0.0;
                        p.velLife = vec4(0.0, 0.0, 0.0, mix(0.65, 1.05, p.aux.z));
                        p.aux.x = mix(0.14, 0.28, p.aux.z);
                        p.aux.y = 3.0;
                        p.aux.w = localWaterZ;
                    }
                    else
                    {
                        p.velLife.w = 0.0;
                    }
                }
            }
            else
            {
                // Spray plume skims gently over stone or water as it dissipates.
                if (isDry && dt > 1e-4) CxPartStampWet(p.posAge.xy, floorZ, 0.48, 0.24);
                p.posAge.z = floorZ + 0.05;
                p.velLife.z = max(p.velLife.z * -0.10, 0.0);
                p.velLife.xy *= 0.84;
            }
        }
    }
    else if (kind < 2.5)
    {
        // Kind 2: lingering standing water puddle stays seated flush on solidTopZ + 0.015 and keeps its footprint soaked.
        p.posAge.z = p.aux.w + 0.015;
        if (dt > 1e-4 && p.posAge.w < p.velLife.w * 0.55)
        {
            float puddleWet = p.aux.x > 0.18 ? 0.96 : 0.62;
            float puddleEdge = p.aux.x > 0.24 ? 0.72 : 0.0;
            CxPartStampWet(p.posAge.xy, p.aux.w, puddleWet, puddleEdge);
        }
    }
    else if (kind < 3.5)
    {
        // Kind 3: water impact ring rides smoothly on top of the live 3D FFT + ripple surface.
        p.posAge.z = CxPartWaterZ(p.posAge.xy, p.aux.w) + 0.015;
    }
    else if (kind < 4.5)
    {
        // Kind 4: overtopping frothy foam wash sheet slides gently inland over solidTopZ and decelerates.
        vec2 nextXY = p.posAge.xy + p.velLife.xy * dt;
        bool inBounds;
        vec4 obs = CxPartObs(nextXY, obsReady, inBounds);
        if (inBounds && obs.a < -0.5)
        {
            // Stop sliding into tall vertical curbs/walls (> 0.35 m step up); hug flat/sloped quays & ship decks.
            if (obs.r > p.aux.w + 0.35)
            {
                p.velLife.xy *= 0.25;
            }
            else
            {
                p.posAge.xy = nextXY;
                p.aux.w = obs.r;
                p.posAge.z = obs.r + 0.022;
                if (dt > 1e-4) CxPartStampWet(nextXY, obs.r, 1.0, 0.84);
            }
        }
        else if (inBounds)
        {
            // Slid back off the edge onto water -> ride live water surface.
            p.posAge.xy = nextXY;
            p.posAge.z = CxPartWaterZ(nextXY, obs.r) + 0.020;
        }
        else
        {
            p.posAge.xy = nextXY;
            p.posAge.z = p.aux.w + 0.022;
        }
        p.velLife.xy *= exp(-1.55 * dt);
    }
    else
    {
        // Kind 5: airy waterfall plunge mist drifting softly outward with wind.
        vec2 windPush = uFlWind.xy * (clamp(uFlWind.z, 0.0, 4.0) * 0.65);
        p.velLife.xy += (windPush - p.velLife.xy * 1.15) * dt;
        p.velLife.z *= exp(-1.1 * dt);
        p.posAge.xyz += p.velLife.xyz * dt;
    }

    uFlParts[id] = p;

    uint slot = atomicAdd(uFlInstanceCount, 1u);
    if (slot < cap) uFlLiveIdx[slot] = id;
}
