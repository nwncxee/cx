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

uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlSim;       // Local interactive ripple state: (h, vh, foam, energy)
uniform sampler2D uFlObstacle;  // Top-down obstacle map: dry=(solidZ,0,0,-1), wet=(localWaterZ,wallNx,wallNy,wallEdge>=0)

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

vec4 CxPartObs(vec2 worldXY, bool obsReady, out bool inBounds)
{
    vec2 uv = CxFluidUv(worldXY);
    inBounds = obsReady && uv.x > 0.004 && uv.x < 0.996 && uv.y > 0.004 && uv.y < 0.996;
    if (!inBounds) return vec4(uFlOcean.w, 0.0, 0.0, 0.0);
    ivec2 otc = clamp(ivec2(floor(uv * 256.0)), ivec2(0), ivec2(255));
    vec4 o = texelFetch(uFlObstacle, otc, 0);
    if (any(isnan(o)) || any(isinf(o)))
        return vec4(uFlOcean.w, 0.0, 0.0, 0.0);
    return o;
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
    if (p.velLife.w <= 0.0 || any(isnan(p.posAge)) || any(isnan(p.velLife)))
    {
        p.velLife.w = 0.0;
        uFlParts[id] = p;
        return;
    }

    bool obsReady = (uFlCounts.z & 8) != 0;
    float kind = p.aux.y;
    float dt = clamp(uFlTime.x, 0.0, 0.05);
    p.posAge.w += dt;

    if (p.posAge.w >= p.velLife.w)
    {
        // Overtopping foam wash (kind 4) settles seamlessly into a lingering standing water puddle (kind 2)
        // on flat dry quays/decks instead of simply disappearing.
        if (kind >= 3.5)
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
        bool isDry = inBounds && obs.a < -0.5;
        float localWaterZ = (inBounds && obs.a >= 0.0) ? obs.r : uFlOcean.w;
        float waterZ = CxPartWaterZ(p.posAge.xy, localWaterZ);
        float floorZ = isDry ? obs.r : waterZ;

        if (p.velLife.z < 0.0 && p.posAge.z <= floorZ + 0.03)
        {
            if (isDrop)
            {
                if (isDry)
                {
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
                p.posAge.z = floorZ + 0.05;
                p.velLife.z = max(p.velLife.z * -0.10, 0.0);
                p.velLife.xy *= 0.84;
            }
        }
    }
    else if (kind < 2.5)
    {
        // Kind 2: lingering standing water puddle stays seated flush on solidTopZ + 0.015.
        p.posAge.z = p.aux.w + 0.015;
    }
    else if (kind < 3.5)
    {
        // Kind 3: water impact ring rides smoothly on top of the live 3D FFT + ripple surface.
        p.posAge.z = CxPartWaterZ(p.posAge.xy, p.aux.w) + 0.015;
    }
    else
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

    uFlParts[id] = p;

    uint slot = atomicAdd(uFlInstanceCount, 1u);
    if (slot < cap) uFlLiveIdx[slot] = id;
}
