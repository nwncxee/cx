// Local interactive 256x256 Verlet ripple, advected physical foam & wave-strike splash solver (uFlSim).
// Strictly CFL-safe damped 2D wave equation resting cleanly at vec4(0.0) when undisturbed,
// with Neumann wall reflections & backwash off uFlObstacle, diffused semi-Lagrangian advected
// impact/wake/whitecap foam trails, and physical wave-vs-wall/post/hull splash bursts & overtopping
// spill-over with lingering water puddles onto quays/decks.
// State channels (RGBA16F): R = h (ripple height, m), G = vh (vertical velocity, m/s),
// B = foam (advected physical foam 0..1), A = energy (disturbance energy 0..1).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlSimOut;
uniform sampler2D uFlSim;       // prev ripple state: (h, vh, foam, energy)
uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC0N;  // FFT Cascade 0: (sx0, sy0, Vx0, Vy0)
uniform sampler2D uFlOceanC1;   // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlObstacle;  // Top-down obstacle & fetch map: dry=(solidZ,0,0,-1), wet=(localWaterZ,wallAng,openness,wallEdge>=0)
uniform sampler2D uFlFlowField; // Baked 128x128 2D Laplace channel-flow field (RG=unitDir, B=Venturi boost, A=wet)
uniform sampler2D uFlVel;       // Live 256x256 2D NS + vorticity velocity clipmap (RG=vel m/s, B=omega 1/s, A=wet)

#include "cx_fluidblk.glsl"
#include "cx_impulses.glsl"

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

uint CxRipHash(uint x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

float CxRipRand(uvec3 p)
{
    uint h = CxRipHash(p.x ^ CxRipHash(p.y ^ CxRipHash(p.z)));
    return float(h & 0x00ffffffu) * (1.0 / 16777216.0);
}

// Tallest bow hump a wader holds on the height field (m).
const float CX_RIP_BOW_MAX = 0.17;
// 2*pi over the 1.1 m a stride covers.
const float CX_RIP_STRIDE_K = 5.712;

vec4 CxRipFetchObs(vec2 simUv, float refWaterZ)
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

vec4 CxRipReadPrev(ivec2 coord, ivec2 shift, int gridN)
{
    ivec2 prev = coord + shift;
    if (prev.x < 0 || prev.y < 0 || prev.x >= gridN || prev.y >= gridN)
        return vec4(0.0);
    vec4 s = texelFetch(uFlSim, prev, 0);
    if (any(isnan(s)) || any(isinf(s)))
        return vec4(0.0);
    return s;
}

/// Bilinear foam tap on uFlSim.b with exact [fMin, fMax] bounds for clipped MacCormack advection.
float CxRipSampleFoam(vec2 sampleUv, int gridN, float fallback, out float fMin, out float fMax)
{
    if (sampleUv.x < 0.002 || sampleUv.y < 0.002 || sampleUv.x > 0.998 || sampleUv.y > 0.998)
    {
        fMin = 0.0;
        fMax = 0.0;
        return 0.0;
    }
    vec2 fc = clamp(sampleUv * float(gridN) - 0.5, vec2(0.0), vec2(float(gridN) - 1.001));
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = fract(fc);
    float f00 = texelFetch(uFlSim, c0, 0).b;
    float f10 = texelFetch(uFlSim, c0 + ivec2(1, 0), 0).b;
    float f01 = texelFetch(uFlSim, c0 + ivec2(0, 1), 0).b;
    float f11 = texelFetch(uFlSim, c0 + ivec2(1, 1), 0).b;
    if (isnan(f00) || isinf(f00)) f00 = fallback;
    if (isnan(f10) || isinf(f10)) f10 = fallback;
    if (isnan(f01) || isinf(f01)) f01 = fallback;
    if (isnan(f11) || isinf(f11)) f11 = fallback;
    f00 = clamp(f00, 0.0, 1.0);
    f10 = clamp(f10, 0.0, 1.0);
    f01 = clamp(f01, 0.0, 1.0);
    f11 = clamp(f11, 0.0, 1.0);
    fMin = min(min(f00, f10), min(f01, f11));
    fMax = max(max(f00, f10), max(f01, f11));
    return mix(mix(f00, f10, f.x), mix(f01, f11, f.x), f.y);
}

/// Read neighbor ripple height with exact Neumann reflection (dh/dn = 0) at dry solid boundaries
/// and across water elevation cliffs (upper waterfall tier vs. lower plunge pool). `carry` is how far (uv) the
/// current moved the centre's water this substep: the neighbour is read from the same moved water, or the
/// Laplacian gains a slope term that pumps waves running upstream and kills those running down.
float CxRipReadNbH(ivec2 nbCoord, ivec2 shift, vec2 carry, int gridN, float hCenter, bool obsReady, float refWaterZ, float selfWaterZ, float invN)
{
    if (obsReady)
    {
        vec2 nbUv = clamp((vec2(nbCoord) + 0.5) * invN, vec2(0.001), vec2(0.999));
        vec4 nbObs = CxRipFetchObs(nbUv, refWaterZ);
        if (nbObs.a < -0.5 || abs(nbObs.r - selfWaterZ) > 0.45)
            return hCenter;
    }
    if (dot(carry, carry) > 0.0)
    {
        float h = textureLod(uFlSim, (vec2(nbCoord + shift) + 0.5) * invN - carry, 0.0).r;
        return (isnan(h) || isinf(h)) ? hCenter : clamp(h, -0.28, 0.28);
    }
    return clamp(CxRipReadPrev(nbCoord, shift, gridN).r, -0.28, 0.28);
}

void CxRipSpawn(uint cap, vec3 pos, vec3 vel, float life, float size, float kind, float seed, float floorZ)
{
    if (cap == 0u) return;
    uint slot = atomicAdd(uFlSpawnCursor, 1u) % cap;
    CxFluidPart p;
    p.posAge  = vec4(pos, 0.0);
    p.velLife = vec4(vel, life);
    p.aux     = vec4(size, kind, seed, floorZ);
    uFlParts[slot] = p;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    int gridN = max(int(uFlShift.z + 0.5), 16);
    if (tc.x >= gridN || tc.y >= gridN) return;

    if ((uFlCounts.z & 1) != 0)
    {
        imageStore(uFlSimOut, tc, vec4(0.0));
        return;
    }

    ivec2 shift = ivec2(round(uFlShift.xy));
    float dt = clamp(uFlTime.x, 1e-4, 0.025);
    float dx = max(uFlTime.z, 0.04);
    float invN = uFlShift.w;
    vec2 uv = (vec2(tc) + 0.5) * invN;
    vec2 worldXY = uFlOrigin.xy + uv * uFlOrigin.z;
    float refWaterZ = uFlOcean.w;

    bool splashesOn = (uFlCounts.z & 2) != 0 && uFlLook.w > 0.01 && uFlCounts.y > 0;
    bool fftReady   = (uFlCounts.z & 4) != 0;
    bool obsReady   = (uFlCounts.z & 8) != 0;
    bool nsReady    = (uFlCounts.z & 32) != 0;

    // Exact nearest fetch from uFlObstacle: A < -0.5 unambiguously marks dry land / void at ANY elevation.
    // On dry texels directly bordering wet water, mirror the adjacent wet ripple height into R (with vh=0,
    // foam=0, energy=0) so bilinear vertex/normal reads at wall contacts observe Neumann dh/dn = 0 without
    // pinching water height toward 0 at solid boundaries.
    vec4 obs = obsReady ? CxRipFetchObs(uv, refWaterZ) : vec4(refWaterZ, 0.0, 0.0, 0.0);
    if (obsReady && obs.a < -0.5)
    {
        const ivec2 card[4] = ivec2[4](ivec2(-1, 0), ivec2(1, 0), ivec2(0, -1), ivec2(0, 1));
        float hSum = 0.0;
        float hCnt = 0.0;
        for (int i = 0; i < 4; i++)
        {
            ivec2 nb = tc + card[i];
            if (nb.x < 0 || nb.y < 0 || nb.x >= gridN || nb.y >= gridN) continue;
            vec2 nbUv = (vec2(nb) + 0.5) * invN;
            if (CxRipFetchObs(nbUv, refWaterZ).a >= -0.5)
            {
                hSum += clamp(CxRipReadPrev(nb, shift, gridN).r, -0.28, 0.28);
                hCnt += 1.0;
            }
        }
        float dryH = hCnt > 0.5 ? (hSum / hCnt) : 0.0;
        imageStore(uFlSimOut, tc, vec4(dryH, 0.0, 0.0, 0.0));
        return;
    }

    // Wet texels carry localWaterZ in R, encoded wall normal angle in G (>0.5 => atan2+4), basin fetch openness in B, wallEdge in A.
    float localWaterZ = obsReady ? obs.r : refWaterZ;
    bool hasWallN = obsReady && obs.g > 0.5;
    float wallAng = obs.g - 4.0;
    vec2 wallN = hasWallN ? vec2(cos(wallAng), sin(wallAng)) : vec2(0.0);
    float wallNLen = hasWallN ? 1.0 : 0.0;
    float openness = obsReady ? clamp(obs.b, 0.0, 1.0) : 1.0;
    float wallEdge = obsReady ? clamp(obs.a, 0.0, 1.0) : 0.0;

    // Focus-area river velocity following the baked 2D Laplace channel streamlines (slowed by bank friction).
    // In auto mode (uFlRiver.z >= 0), open harbors/seas (openness >= 0.58) stop advecting as rivers;
    // explicit cx_fluid_mode 2 (river) encodes negative uFlRiver.z and forces river advection everywhere.
    float riverBankSlow = mix(1.0, 0.42, wallEdge);
    float ripRiverGate = (obsReady && uFlRiver.z >= 0.0)
        ? (1.0 - smoothstep(0.18, 0.58, openness))
        : 1.0;
    float rawRiverSpd = length(uFlRiver.xy) * ripRiverGate;
    vec2 riverVel = (uFlRiver.xy * ripRiverGate) * riverBankSlow;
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
                riverVel = curDir * curSpd;
            }
        }
    }
    float riverSpd = length(riverVel);
    float riverFoamMult = clamp(uFlRiver.w, 0.0, 2.0);

    vec2 nsVel = vec2(0.0);
    float nsVort = 0.0;
    float nsMask = 0.0;
    if (nsReady)
    {
        vec4 ns = textureLod(uFlVel, clamp(uv, vec2(0.004), vec2(0.996)), 0.0);
        if (!any(isnan(ns)) && !any(isinf(ns)) && ns.a > 0.05)
        {
            nsVel = ns.xy;
            nsVort = ns.z;
            nsMask = clamp(ns.a, 0.0, 1.0);
        }
    }

    // Sample 3D FFT ocean displacement, folding, and exact 3D orbital velocity (Vx0, Vy0, Vz0).
    vec4 oceanC0  = vec4(0.0);
    vec4 oceanC0N = vec4(0.0);
    vec4 oceanC1  = vec4(0.0);
    if (fftReady)
    {
        vec2 uv0 = worldXY / max(uFlOcean.x, 1.0);
        vec2 uv1 = worldXY / max(uFlOcean.y, 1.0);
        oceanC0  = textureLod(uFlOceanC0,  uv0, 0.0);
        oceanC0N = textureLod(uFlOceanC0N, uv0, 0.0);
        oceanC1  = textureLod(uFlOceanC1,  uv1, 0.0);
        if (any(isnan(oceanC0))  || any(isinf(oceanC0)))  oceanC0  = vec4(0.0);
        if (any(isnan(oceanC0N)) || any(isinf(oceanC0N))) oceanC0N = vec4(0.0);
        if (any(isnan(oceanC1))  || any(isinf(oceanC1)))  oceanC1  = vec4(0.0);
    }
    vec2 velXY = oceanC0N.zw * openness;
    float Dz0  = oceanC0.z * openness;
    float fold = clamp(oceanC0.w, 0.0, 1.0) * openness;
    float Dz1  = oceanC1.x * openness;
    float Vz0  = oceanC1.w * openness;

    vec4 prevC = CxRipReadPrev(tc, shift, gridN);
    float hC  = clamp(prevC.r, -0.28, 0.28);
    float vhC = clamp(prevC.g, -3.5, 3.5);
    vec2 ripCarry = vec2(0.0);
    vec2 ripAdvVel = nsMask > 0.05 ? mix(riverVel, nsVel, nsMask) : riverVel;
    if (length(ripAdvVel) > 0.05)
    {
        // Advect local ripple wakes downstream along the live current (strictly CFL-safe).
        vec2 ripAdvStep = clamp(ripAdvVel * (0.80 * dt), vec2(-2.5 * dx), vec2(2.5 * dx));
        vec2 ripAdvUv = uv + vec2(shift) * invN - ripAdvStep * uFlOrigin.w;
        if (ripAdvUv.x > 0.004 && ripAdvUv.x < 0.996 && ripAdvUv.y > 0.004 && ripAdvUv.y < 0.996)
        {
            vec2 advHV = textureLod(uFlSim, ripAdvUv, 0.0).rg;
            if (!any(isnan(advHV)) && !any(isinf(advHV)))
            {
                hC  = clamp(advHV.r, -0.28, 0.28);
                vhC = clamp(advHV.g, -3.5, 3.5);
                ripCarry = ripAdvStep * uFlOrigin.w;
            }
        }
    }
    float hL  = CxRipReadNbH(tc - ivec2(1, 0), shift, ripCarry, gridN, hC, obsReady, refWaterZ, localWaterZ, invN);
    float hR  = CxRipReadNbH(tc + ivec2(1, 0), shift, ripCarry, gridN, hC, obsReady, refWaterZ, localWaterZ, invN);
    float hD  = CxRipReadNbH(tc - ivec2(0, 1), shift, ripCarry, gridN, hC, obsReady, refWaterZ, localWaterZ, invN);
    float hU  = CxRipReadNbH(tc + ivec2(0, 1), shift, ripCarry, gridN, hC, obsReady, refWaterZ, localWaterZ, invN);

    // ---- 1. Strictly CFL-Safe Damped 2D Verlet Wave Integration -----------------------------
    const float waveSpeed = 2.4;
    float c2 = min(waveSpeed * waveSpeed, 0.22 * (dx * dx) / (dt * dt));
    float lap = (hL + hR + hD + hU - 4.0 * hC) / (dx * dx);

    vec2 spLo = smoothstep(vec2(0.0), vec2(0.05), uv);
    vec2 spHi = smoothstep(vec2(0.0), vec2(0.05), vec2(1.0) - uv);
    float sponge = spLo.x * spLo.y * spHi.x * spHi.y;

    float damp = mix(6.5, 1.35, sponge);
    float restore = mix(4.0, 0.35, sponge);

    // Inside the focus viscous body (cx_fluid_viscosity) waves travel slower and die sooner: a wake in
    // blood or tar is a short, heavy bulge instead of rings that run to the bank. Slowing only lowers c2,
    // so the CFL bound above still holds.
    vec2 viscIn = smoothstep(uFlViscBox.xy - vec2(0.5), uFlViscBox.xy, worldXY)
                * (vec2(1.0) - smoothstep(uFlViscBox.zw, uFlViscBox.zw + vec2(0.5), worldXY));
    float visc = clamp(uFlVisc.x, 0.0, 1.0) * viscIn.x * viscIn.y;
    c2 *= mix(1.0, 0.16, visc);
    damp += 9.0 * visc;

    // Centrifugal Rankine vortex depression in spinning eddies.
    float vortMag = (nsReady && nsMask > 0.05 && sponge > 0.08) ? abs(nsVort) * nsMask : 0.0;
    float vortDimple = -clamp(vortMag * vortMag * 0.0042, 0.0, 0.042);

    float vh = vhC + (c2 * lap - restore * (hC - vortDimple)) * dt;
    vh *= exp(-damp * dt);

    // Physical reflected backwash ripples radiating outward when waves slap walls/posts/hulls.
    float vIntoWall = wallNLen > 1e-3 ? max(dot(velXY, -wallN), 0.0) : 0.0;
    if (obsReady && fftReady && wallEdge > 0.25 && vIntoWall > 0.12)
    {
        float bwAmp = clamp((vIntoWall - 0.12) * 0.72 + max(Vz0, 0.0) * 0.35, 0.0, 1.15) * wallEdge;
        float bwPhase = clamp(Dz0 * 3.5 + Vz0 * 0.65, -0.6, 1.0);
        vh += bwAmp * bwPhase * (1.85 * dt);
    }

    // ---- 2. Interactive Perturbations: Wading Movers, Spell Shockwaves, Rain ----------------
    float foamAdd = 0.0;
    float splashDrive = 0.0;
    vec2 splashDir = vec2(0.0);

    // (a) Wading movers: ONLY when the mover ITSELF stands in real water at water elevation
    // (never when walking on dry cobblestones, quay lips, piers, or bridges over water).
    // A wader is a free-surface disturbance, so all of it lands here and none in the 2D velocity solver:
    //   bow hump + stern trough  held on the height field; the wave equation radiates them as rings below the
    //                            wave speed and as a V that narrows with speed above it.
    //   aeration (foam)          only where the bow wave breaks, by the leg's Froude number.
    //   spray                    droplets, from the same speed law.
    // Every term is a continuous function of speed, so a slowed, hasted or monk-fast creature needs no case.
    float holdRate = 0.0;
    float holdSum = 0.0;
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
                vec4 mObs = CxRipFetchObs(mUv, refWaterZ);
                if (mObs.a < -0.5) continue; // Mover is standing on dry land!
                mWaterZ = mObs.r;
            }
        }
        // Reject characters standing above water on quays/bridges or deep below in cellars;
        // allow full wading from ankle-deep down to neck-deep (-2.5 m).
        float zRel = mp.z - mWaterZ;
        if (zRel > 0.16 || zRel < -2.5) continue;
        float zGate = (1.0 - smoothstep(0.02, 0.16, zRel)) * (1.0 - smoothstep(1.8, 2.5, max(-zRel, 0.0)));
        if (zGate <= 1e-3) continue;

        // Ankle-deep feet slap the surface and displace nothing; from the shin down the legs part the water,
        // and from the waist down the trunk does.
        float immersed = max(-zRel, 0.0);
        float wading = smoothstep(0.03, 0.55, immersed) * zGate;
        float bodyR = max(mp.w, 0.28) * mix(0.58, 0.95, smoothstep(0.45, 1.2, immersed));
        // A body narrower than the grid resolves is widened, and its hump lowered to keep the displaced volume.
        float r = max(bodyR, dx * 1.3);
        float resolved = (bodyR * bodyR) / (r * r);

        vec2 d = worldXY - mp.xy;
        float outer = r * 3.6;
        float d2 = dot(d, d);
        if (d2 >= outer * outer) continue;

        float dist = sqrt(max(d2, 1e-6));
        vec2 rad = dist > 1e-3 ? d / dist : vec2(1.0, 0.0);
        vec2 relVel = mv.xy - riverVel;
        float spd = length(relVel);
        float gCore = exp(-d2 / (r * r * 0.52));
        float ringD = (dist - r * 1.05) / (r * 0.44);
        float gRing = exp(-ringD * ringD);

        if (spd > 0.15)
        {
            vec2 fwd = relVel / spd;
            float along = dot(d, fwd);
            float across = dot(d, vec2(-fwd.y, fwd.x));
            float align = dot(rad, fwd);

            // Bow hump ahead, equal trough astern (zero net volume). Its height is 0.8 of the stagnation head
            // v^2 / 2g, saturating at CX_RIP_BOW_MAX: past that the water leaves the surface as spray.
            float head = spd * spd * (0.8 / (2.0 * 9.81));
            float bow = CX_RIP_BOW_MAX * (1.0 - exp(-head / CX_RIP_BOW_MAX)) * wading * resolved;
            // Each stride pumps the hump. The phase is the mover's position, not time, so a change of speed
            // changes the stride rate without a phase jump.
            float stride = 0.5 + 0.25 * (sin(mp.x * CX_RIP_STRIDE_K) + sin(mp.y * CX_RIP_STRIDE_K));
            float sig = r * 0.75;
            float holdH = bow * (0.55 + 0.9 * stride) * 1.6487 * (along / sig) * exp(-d2 / (2.0 * sig * sig));
            // Holding the surface to the profile bounds the wake at every speed, where an added force would
            // resonate as the mover crosses the wave speed.
            float rate = 16.0 * smoothstep(0.15, 0.8, spd) * exp(-d2 / (4.5 * sig * sig)) * zGate;
            holdRate += rate;
            holdSum += rate * holdH;

            // Aeration: a walk breaks no water. Foam starts where the bow wave breaks (about 1.8 m/s for a leg)
            // and is laid as a collar at the bow and a short churned patch astern, never the whole footprint.
            float aer = smoothstep(1.8, 5.5, spd) * smoothstep(0.02, 0.35, immersed) * zGate;
            if (aer > 1e-3)
            {
                float trail = exp(-(across * across) / (r * r))
                            * smoothstep(-2.6 * r, -0.6 * r, along) * (1.0 - smoothstep(-0.4 * r, 0.3 * r, along));
                float churn = clamp(gRing * (0.25 + 0.75 * max(align, 0.0)) + 0.8 * trail, 0.0, 1.0);
                float foamCap = 0.7 * aer;
                foamAdd += 7.0 * aer * churn * max(0.0, 1.0 - prevC.b / max(foamCap, 0.05));
            }

            float spray = smoothstep(1.8, 5.0, spd) * zGate;
            if (spray > 0.02)
            {
                float mSpl = (gRing * (0.50 + 0.50 * max(align, 0.0)) + gCore * 0.25) * (3.2 * spray);
                splashDrive += mSpl;
                splashDir += (rad * 0.72 + fwd * 0.45) * mSpl;
            }
        }

        // Entry and shallows: the hit of a body meeting the surface. Two things drive it. Feet coming down through
        // the surface (a jump, a bank, a step: judged by where the feet were a step ago, so a drop straight to the
        // knee still counts), and feet running through water too shallow to part, where each footfall slaps it.
        // Both plunge a dimple, throw a ring, froth the spot and splash. Shin-deep and deeper, the bow wake above
        // takes over.
        float wasImmersed = max(immersed + mv.z * dt, 0.0);
        float shallow = 1.0 - smoothstep(0.10, 0.45, min(immersed, wasImmersed));
        float footfall = max(sin(mp.x * CX_RIP_STRIDE_K) + sin(mp.y * CX_RIP_STRIDE_K), 0.0) * 0.5;
        float slap = smoothstep(1.8, 5.0, spd) * (0.45 + 0.75 * footfall);
        float sink = clamp(-mv.z * 0.45 + slap, 0.0, 1.6) * shallow * zGate;
        if (sink > 0.18)
        {
            vh += (-gCore * 1.6 + gRing * 1.2) * sink * (4.0 * dt);
            foamAdd += sink * 2.8 * (gCore + 0.5 * gRing) * max(0.0, 1.0 - prevC.b / 0.55);
            float pSpl = sink * (gRing + 0.4 * gCore) * 1.6;
            splashDrive += pSpl;
            splashDir += rad * pSpl;
        }
    }

    // (b) WorldImpulses spell shockwaves & fast wakes (only on wet texels near local water Z).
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
            float bandW = max(0.75, wp.w * 0.20);
            float cd = (dist - wp.w) / bandW;
            float ring = exp(-cd * cd);
            float cavity = 1.0 - smoothstep(max(wp.w - 0.65, 0.0), wp.w + 0.30, dist);
            float w = str * impGain * zGate * wallGate;

            vh += (pm.z * ring * 4.8 - pm.y * cavity * 3.0) * w * dt;
            // The front crosses every texel inside the blast, so foam laid without a cap leaves a solid white disc.
            float ringCap = 0.45 * min(w, 1.0), cavCap = 0.20 * min(w, 1.0);
            foamAdd += w * (pm.z * ring * 3.8 * max(0.0, 1.0 - prevC.b / max(ringCap, 0.05))
                          + pm.y * cavity * 1.2 * max(0.0, 1.0 - prevC.b / max(cavCap, 0.05)));
            float wSpl = w * pm.z * ring * 2.5;
            splashDrive += wSpl;
            splashDir += rad * wSpl;
        }

        // A walker's wake capsule is its air slipstream and outlives the walker by seconds; in water the walker is
        // a mover above, so only projectile and combat wakes stir the surface here.
        int kn = min(uImpCounts.y, 8);
        for (int i = 0; i < kn; i++)
        {
            if (((uImpCounts.w >> (8 + i)) & 1) != 0) continue;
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
                    && CxRipFetchObs(wUv, refWaterZ).a < -0.5)
                    continue;
            }
            float zRel = closest.z - localWaterZ;
            float zGate = CxFluidWakeGate(zRel);
            if (zGate <= 1e-3) continue;

            vec2 off = worldXY - closest.xy;
            float outer = ws.w + 0.85;
            float d2 = dot(off, off);
            if (d2 >= outer * outer) continue;

            float dist = sqrt(max(d2, 1e-6));
            float m = 1.0 - dist / outer;
            m = m * m;
            vec2 rad = dist > 1e-3 ? off / dist : vec2(1.0, 0.0);
            vec2 along = segLen2 > 1e-6 ? seg * inversesqrt(segLen2) : vec2(0.0);
            float w = we.w * impGain * zGate * m;

            vh += (m - 0.35) * w * (1.9 * dt);
            // Air moving over the water dents it; only what reaches the water froths it and throws drops.
            float touch = 1.0 - smoothstep(0.15, 0.75, zRel);
            foamAdd += w * touch * 0.45 * max(0.0, 1.0 - prevC.b / 0.35);
            float kSpl = w * touch * 0.35;
            splashDrive += kSpl;
            splashDir += (rad * 0.7 + along * 0.4) * kSpl;
        }
    }

    // (c) Subtle random raindrop micro-plops only when actively raining.
    float rainRate = clamp(uFlTime.w, 0.0, 1.0);
    if (rainRate > 0.05 && sponge > 0.15)
    {
        float rRain = CxRipRand(uvec3(uvec2(tc), uint(uFlCounts.w) * 13u + 7u));
        if (rRain < rainRate * 0.0028)
            vh -= 0.14 + 0.12 * rainRate;
    }

    // (d) Continuous waterfall plunge boil, radiating ripples, high-density churn foam, and outward plunge drift.
    vec2 fallOutVel = vec2(0.0);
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
            vec2 off = worldXY - closest;
            float dist = length(off);
            if (dist > 3.2) continue;

            float drop = max(topZ - botZ, 0.45);
            float fallE = clamp(sqrt(drop) * 0.46, 0.40, 1.50);
            float boilBand = exp(-(dist * dist) / (0.95 * 0.95));
            float foamApron = 1.0 - smoothstep(0.45, 3.15, dist);

            if (boilBand > 0.02)
            {
                float rChop = CxRipRand(uvec3(uvec2(tc), uint(uFlCounts.w) * 29u + uint(f) * 71u + 3u)) * 2.0 - 1.0;
                float osc = sin(segT * 19.0 + uFlTime.y * 11.5 + float(f) * 2.3) * 0.55 + rChop * 0.85;
                vh += osc * boilBand * fallE * (5.2 * dt);
            }
            if (foamApron > 0.01)
            {
                float targetFoam = clamp(0.92 * boilBand + 0.48 * foamApron * fallE, 0.0, 0.98);
                foamAdd += (4.4 * boilBand + 1.35 * foamApron) * fallE * max(0.0, 1.0 - prevC.b / max(targetFoam, 0.05));
                fallOutVel += outDir * (foamApron * 1.25 * fallE);
            }
        }
    }

    // (e) Vorticity-driven eddy chop behind piers, boulders, and plunge pools. Rotation alone aerates nothing,
    // so an eddy lays no foam: foam comes from where the surface breaks.
    if (vortMag > 0.50)
        vh += sin(worldXY.x * 3.7 - worldXY.y * 2.9 + uFlTime.y * 7.5) * clamp((vortMag - 0.50) * 0.26, 0.0, 0.65) * dt;

    vh = clamp(vh, -3.5, 3.5);
    float hNew = clamp(hC + vh * dt, -0.28, 0.28);
    if (holdRate > 1e-4)
        hNew = clamp(mix(hNew, holdSum / holdRate, 1.0 - exp(-holdRate * dt)), -0.28, 0.28);

    if (abs(hNew) < 1e-5 && abs(vh) < 1e-4)
    {
        hNew = 0.0;
        vh = 0.0;
    }

    // ---- 3. Clipped MacCormack Advected Persistent Physical Foam ---------------------------
    // Backtrace sharply along live NS velocity / river current / wave drift without 5-tap blur so
    // curling foam streaks roll up into crisp spirals instead of washing out in <0.5 s.
    vec2 baseAdv = riverSpd > 0.05 ? riverVel * 0.90 : velXY * 0.42;
    vec2 liveAdv = riverSpd > 0.05
        ? mix(baseAdv, nsVel * 0.95, nsMask)
        : (baseAdv * (1.0 - 0.55 * nsMask) + nsVel * (1.05 * nsMask));
    vec2 advVel = liveAdv + wallN * (wallEdge * 0.42 * (1.0 - nsMask)) + fallOutVel * (1.0 - 0.75 * nsMask);
    vec2 advStep = clamp(advVel * dt, vec2(-2.5 * dx), vec2(2.5 * dx));
    vec2 prevUv = uv + vec2(shift) * invN - advStep * uFlOrigin.w;
    float fMin, fMax;
    float fHat = CxRipSampleFoam(prevUv, gridN, prevC.b, fMin, fMax);
    float prevFoam = fHat;
    if (prevUv.x > 0.008 && prevUv.x < 0.992 && prevUv.y > 0.008 && prevUv.y < 0.992
        && wallEdge < 0.45 && sponge > 0.15)
    {
        float dMin, dMax;
        float fFwd = CxRipSampleFoam(prevUv + advStep * uFlOrigin.w, gridN, fHat, dMin, dMax);
        prevFoam = clamp(fHat + 0.5 * (prevC.b - fFwd), fMin, fMax);
    }

    // (i) Waves colliding with / surging past columns, wooden pilings, boulders, quays, or ship hulls.
    // Zero constant +0.05 bias so calm corners stay crystal-clear and only active wave impacts emit foam.
    if (obsReady && fftReady && wallEdge > 0.15 && openness > 0.15 && riverSpd <= 0.05)
    {
        float vWallHit = wallNLen > 1e-3 ? max(dot(velXY + nsVel * nsMask, -wallN), 0.0) : 0.0;
        float waveSlap = max(vWallHit - 0.16, 0.0) * 1.45
                       + max(Vz0 - 0.18, 0.0) * 1.15
                       + max(Dz0 - 0.07, 0.0) * 3.2;
        if (waveSlap > 0.05)
        {
            float slapTarget = clamp(waveSlap * 0.58 * wallEdge * openness, 0.0, 0.86);
            foamAdd += clamp(waveSlap * 2.4, 0.0, 3.6) * (wallEdge * openness)
                     * max(0.0, 1.0 - prevFoam / max(slapTarget, 0.05));
        }
    }

    // (i-b) Fast river current colliding head-on with protruding rocks/piers (smooth parallel banks stay clean).
    if (obsReady && riverSpd > 0.85 && wallEdge > 0.32 && riverFoamMult > 0.01 && wallNLen > 1e-3)
    {
        vec2 rDir = riverVel / riverSpd;
        float rockHit = smoothstep(0.48, 0.88, dot(rDir, -wallN));
        float rTarget = clamp((riverSpd - 0.80) * 0.36 * rockHit * wallEdge * riverFoamMult, 0.0, 0.62);
        if (rTarget > 0.04)
            foamAdd += (rTarget * 4.5) * max(0.0, 1.0 - prevFoam / max(rTarget, 0.05));
    }

    // (ii) Waves washing over half-submerged beams, rocks, and ledges inside open water (zero static floor).
    bool isShallowSub = obsReady && wallNLen < 0.05 && wallEdge > 0.24 && openness > 0.25;
    if (isShallowSub && fftReady)
    {
        float washDrive = max(length(velXY + nsVel * nsMask) - 0.18, 0.0) * 0.95
                        + max(abs(Vz0) - 0.12, 0.0) * 1.15
                        + max(Dz0 - 0.04, 0.0) * 3.2;
        if (washDrive > 0.05)
            foamAdd += clamp(washDrive * 1.8, 0.0, 2.8) * (wallEdge * openness);
    }

    // (iii) Breaking ocean whitecap crests & tall steep swells (generous patches for NS to stretch & curl).
    if (fftReady && openness > 0.25 && ((fold > 0.34 && Dz0 > 0.075) || (Dz0 > 0.18 && Vz0 > 0.22)))
    {
        float capBoost = clamp(mix(0.45, 1.15, smoothstep(0.0, 1.8, uFlWind.z)) * openness, 0.0, 1.20);
        float breakDrive = max((fold - 0.34) * 2.4, 0.0) + max(Dz0 - 0.18, 0.0) * 3.8;
        foamAdd += clamp(breakDrive, 0.0, 2.2) * capBoost * max(0.0, 1.0 - prevFoam / 0.85);
    }

    // Thin foam is a film of bubbles that bursts in about a second on fresh water and lasts longer on an open
    // sea; only a dense raft (a whitecap, a plunge pool) holds together. So a runner's lace is gone moments
    // after they pass, and no speed leaves a long white trail.
    float thinDecay = mix(1.6, 0.9, openness);
    float raftDecay = mix(thinDecay, 0.24, smoothstep(0.45, 0.85, prevFoam));
    float foamDecay = mix(max(0.70, raftDecay), raftDecay, sponge);
    float foam = clamp(prevFoam * exp(-foamDecay * dt) + foamAdd * (1.0 - visc) * dt, 0.0, 1.0);
    float instEnergy = clamp(abs(hNew) * 6.0 + abs(vh) * 0.55 + foam * 0.5, 0.0, 1.0);
    float energy = clamp(mix(prevC.a * exp(-1.8 * dt), instEnergy, clamp(5.0 * dt, 0.0, 1.0)), 0.0, 1.0);

    // ---- 4. Physical Wave-Strike, Overtopping Spill-Over & Interactive Splash Emission ------
    if (splashesOn && sponge > 0.08)
    {
        uint cap = uint(uFlCounts.y);
        uint seedBase = uint(uFlCounts.w) * 31u + 17u;
        float surfZ = localWaterZ + Dz0 + Dz1 * 0.45 + hNew;

        // (A) Wave-vs-Obstacle Impacts & Low Quay / Ship Deck Overtopping Spill-Over (open basins only;
        //     tight ponds & narrow creeks stay tranquil unless disturbed by wading creatures or spells).
        if (obsReady && fftReady && wallEdge > 0.38 && wallNLen > 1e-3 && openness > 0.35)
        {
            vec2 perp = vec2(-wallN.y, wallN.x);
            float obsStep = 0.25 * uFlOrigin.w; // 1 obstacle texel (0.25 m) expressed in sim UV units
            vec4 obsA = CxRipFetchObs(clamp(uv - wallN * (obsStep * 1.1), vec2(0.004), vec2(0.996)), refWaterZ);
            vec4 obsB = CxRipFetchObs(clamp(uv - wallN * (obsStep * 2.1), vec2(0.004), vec2(0.996)), refWaterZ);
            vec4 obsC = CxRipFetchObs(clamp(uv - wallN * (obsStep * 3.1), vec2(0.004), vec2(0.996)), refWaterZ);
            vec4 obsL = CxRipFetchObs(clamp(uv - wallN * (obsStep * 2.1) - perp * (obsStep * 1.6), vec2(0.004), vec2(0.996)), refWaterZ);
            vec4 obsR = CxRipFetchObs(clamp(uv - wallN * (obsStep * 2.1) + perp * (obsStep * 1.6), vec2(0.004), vec2(0.996)), refWaterZ);

            bool hasDryWall = (obsA.a < -0.5) || (obsB.a < -0.5);
            float zA = obsA.a < -0.5 ? obsA.r : (localWaterZ - CX_FL_OBS_Z_BELOW);
            float zB = obsB.a < -0.5 ? obsB.r : (localWaterZ - CX_FL_OBS_Z_BELOW);
            float wallTopZ = max(zA, zB);

            // Require a genuinely wide, flat dry quay/deck (excludes narrow wooden bollards, steep rocks, and voids).
            bool flatLedge = (obsB.a < -0.5) && (obsC.a < -0.5) && (obsL.a < -0.5) && (obsR.a < -0.5)
                          && zB > localWaterZ - 0.02 && zB < refWaterZ + 3.2
                          && abs(obsC.r - zB) < 0.18
                          && abs(obsL.r - zB) < 0.18
                          && abs(obsR.r - zB) < 0.18;

            float waveZ = localWaterZ + Dz0 + Dz1 * 0.5;
            float vUp = max(Vz0, 0.0);
            float strike = vIntoWall * 0.85 + vUp * 1.15;

            if (hasDryWall && strike > 0.32 && Dz0 > 0.035 && wallTopZ > localWaterZ - 0.02 && wallTopZ < refWaterZ + 3.2)
            {
                uint burstTick = uint(floor(uFlTime.y * 2.8));
                float patchGate = CxRipRand(uvec3(uvec2(tc / 4), burstTick + 97u));
                float rTrig = CxRipRand(uvec3(uvec2(tc), seedBase + 41u));
                float burstMult = patchGate > 0.58 ? 1.35 : 0.10;
                float trigProb = clamp((strike - 0.32) * 0.014 * uFlLook.w * wallEdge * burstMult, 0.0, 0.020);

                if (rTrig < trigProb)
                {
                    float rPick = CxRipRand(uvec3(uvec2(tc), seedBase + 42u));
                    bool isOvertop = flatLedge && (waveZ >= wallTopZ - 0.22) && (wallTopZ < localWaterZ + 0.55);

                    if (isOvertop)
                    {
                        // Case A: Overtopping water arcs + spray + foam wash + lingering standing water puddle!
                        int nDrops = 2 + int(rPick * 2.5);
                        for (int k = 0; k < 4; k++)
                        {
                            if (k >= nDrops) break;
                            uint ks = seedBase + 50u + uint(k) * 7u;
                            float ra = CxRipRand(uvec3(uvec2(tc), ks + 1u));
                            float rb = CxRipRand(uvec3(uvec2(tc), ks + 2u));
                            float rc = CxRipRand(uvec3(uvec2(tc), ks + 3u));
                            vec2 horiz = -wallN * (0.38 + 0.65 * ra) + perp * ((rb - 0.5) * 0.85);
                            float upSpd = 0.85 + 0.95 * clamp(strike, 0.32, 1.6) * (0.65 + 0.45 * rc);
                            vec3 pPos = vec3(worldXY + perp * ((rb - 0.5) * dx * 1.2),
                                             max(surfZ, wallTopZ - 0.12) + 0.04);
                            CxRipSpawn(cap, pPos, vec3(horiz, upSpd), mix(0.45, 0.95, rc),
                                       mix(0.026, 0.052, ra), 0.0, rc, localWaterZ);
                        }

                        // Soft frothy spray plume curling over the stone curb / ship rail.
                        float ra = CxRipRand(uvec3(uvec2(tc), seedBase + 91u));
                        float rb = CxRipRand(uvec3(uvec2(tc), seedBase + 92u));
                        float rc = CxRipRand(uvec3(uvec2(tc), seedBase + 93u));
                        vec2 horiz = -wallN * (0.40 + 0.52 * ra) + perp * ((rb - 0.5) * 0.65);
                        vec3 sPos = vec3(worldXY + perp * ((rb - 0.5) * dx), max(surfZ, wallTopZ - 0.06) + 0.08);
                        CxRipSpawn(cap, sPos, vec3(horiz, 0.75 + 0.80 * clamp(strike, 0.32, 1.5)),
                                   mix(0.55, 1.05, rc), mix(0.16, 0.28, ra), 1.0, rb, wallTopZ);

                        // Frothy receding foam wash sheet spilling onto the wet quay lip / ship deck.
                        float rd = CxRipRand(uvec3(uvec2(tc), seedBase + 111u));
                        float re = CxRipRand(uvec3(uvec2(tc), seedBase + 112u));
                        float rf = CxRipRand(uvec3(uvec2(tc), seedBase + 113u));
                        vec2 spillXY = worldXY - wallN * (0.34 + 0.42 * rd) + perp * ((re - 0.5) * 0.32);
                        vec3 washPos = vec3(spillXY, wallTopZ + 0.022);
                        vec3 washVel = vec3(-wallN * (0.36 + 0.28 * rf) + perp * ((re - 0.5) * 0.18), 0.0);
                        CxRipSpawn(cap, washPos, washVel, mix(2.0, 3.2, rd),
                                   mix(0.30, 0.50, rf), 4.0, re, wallTopZ);

                        // Lingering glistening standing water puddle pooled directly where the wave spilled over.
                        vec3 pudPos = vec3(spillXY - wallN * (0.20 + 0.28 * rf), wallTopZ + 0.015);
                        CxRipSpawn(cap, pudPos, vec3(0.0), mix(16.0, 24.0, rd),
                                   mix(0.54, 0.92, rf), 2.0, fract(re + 0.37), wallTopZ);
                    }
                    else
                    {
                        // Case B: High stone wall, wooden piling, boulder, or ship hull impact splash!
                        int nDrops = 2 + int(rPick * 2.2);
                        for (int k = 0; k < 4; k++)
                        {
                            if (k >= nDrops) break;
                            uint ks = seedBase + 120u + uint(k) * 7u;
                            float ra = CxRipRand(uvec3(uvec2(tc), ks + 1u));
                            float rb = CxRipRand(uvec3(uvec2(tc), ks + 2u));
                            float rc = CxRipRand(uvec3(uvec2(tc), ks + 3u));
                            vec2 horiz = wallN * (0.35 + 0.75 * ra) + perp * ((rb - 0.5) * 0.95);
                            float upSpd = 0.95 + 1.35 * clamp(strike, 0.32, 1.6) * (0.60 + 0.50 * rc);
                            vec3 pPos = vec3(worldXY + wallN * 0.06 + perp * ((rb - 0.5) * dx), surfZ + 0.04);
                            CxRipSpawn(cap, pPos, vec3(horiz, upSpd), mix(0.45, 0.95, rc),
                                       mix(0.024, 0.048, ra), 0.0, rc, localWaterZ);
                        }

                        // Crisp rebounding spray mist puff.
                        float ra = CxRipRand(uvec3(uvec2(tc), seedBase + 151u));
                        float rb = CxRipRand(uvec3(uvec2(tc), seedBase + 152u));
                        float rc = CxRipRand(uvec3(uvec2(tc), seedBase + 153u));
                        vec2 horiz = wallN * (0.35 + 0.50 * ra) + perp * ((rb - 0.5) * 0.65);
                        vec3 mPos = vec3(worldXY + wallN * 0.08, surfZ + 0.08);
                        CxRipSpawn(cap, mPos, vec3(horiz, 0.75 + 0.95 * clamp(strike, 0.32, 1.5)),
                                   mix(0.50, 0.95, rc), mix(0.14, 0.24, rb), 1.0, ra, localWaterZ);
                    }
                }
            }
        }

        // (A2) Shallow half-submerged wooden beams & rocks: only churn splashes on strong crests/storms.
        if (isShallowSub && fftReady && Dz0 > 0.07)
        {
            float subChurn = length(velXY) * 0.65 + max(Vz0, 0.0) * 1.1;
            if (subChurn > 0.42)
            {
                float rSub = CxRipRand(uvec3(uvec2(tc), seedBase + 171u));
                float subProb = clamp((subChurn - 0.42) * 0.012 * uFlLook.w, 0.0, 0.012);
                if (rSub < subProb)
                {
                    float ra = CxRipRand(uvec3(uvec2(tc), seedBase + 172u));
                    float rb = CxRipRand(uvec3(uvec2(tc), seedBase + 173u));
                    float rc = CxRipRand(uvec3(uvec2(tc), seedBase + 174u));
                    float ang = ra * 6.2831853;
                    vec2 outDir = vec2(cos(ang), sin(ang));
                    vec3 pPos = vec3(worldXY, surfZ + 0.03);
                    CxRipSpawn(cap, pPos, vec3(outDir * mix(0.45, 1.25, rb), mix(1.0, 2.2, rc)),
                               mix(0.45, 0.95, rc), mix(0.020, 0.042, rb), 0.0, ra, localWaterZ);
                    if (rb > 0.55)
                    {
                        CxRipSpawn(cap, pPos + vec3(0.0, 0.0, 0.05),
                                   vec3(outDir * 0.35 + velXY * 0.35, mix(0.65, 1.25, rc)),
                                   mix(0.50, 0.95, ra), mix(0.14, 0.24, rc), 1.0, rb, localWaterZ);
                    }
                }
            }
        }

        // (B) Wading creatures & spell shockwave plumes (none at a walk, droplets rising with speed, mist at a sprint).
        float evt = splashDrive * uFlLook.w;
        if (evt > 0.24)
        {
            float r0 = CxRipRand(uvec3(uvec2(tc), seedBase + 11u));
            float prob = clamp((evt - 0.24) * 0.065, 0.0, 0.16);
            if (r0 < prob)
            {
                float r1 = CxRipRand(uvec3(uvec2(tc), seedBase + 12u));
                float r2 = CxRipRand(uvec3(uvec2(tc), seedBase + 13u));
                float r3 = CxRipRand(uvec3(uvec2(tc), seedBase + 14u));
                float r4 = CxRipRand(uvec3(uvec2(tc), seedBase + 15u));

                float ang = r1 * 6.2831853;
                vec2 rndDir = vec2(cos(ang), sin(ang));
                vec2 baseDir = dot(splashDir, splashDir) > 1e-4 ? normalize(splashDir) : rndDir;
                vec2 outDir = normalize(mix(baseDir, rndDir, 0.38));

                float eClamp = clamp(evt, 0.24, 2.2);
                float upSpd = mix(0.95, 2.8, clamp(r2 * 0.50 + (eClamp - 0.24) * 0.35, 0.0, 1.0));
                float horizSpd = mix(0.55, 1.75, r3) * (0.62 + 0.32 * eClamp);
                vec3 pPos = vec3(worldXY + (vec2(r1, r2) - 0.5) * dx, surfZ + 0.03);
                CxRipSpawn(cap, pPos, vec3(outDir * horizSpd + nsVel * (0.45 * nsMask), upSpd), mix(0.42, 0.85, r4),
                           mix(0.022, 0.044, r3), 0.0, r4, localWaterZ);

                // Subtle frothy spray mist on brisk sprinting or spell shockwaves (never heavy fog clouds from walking).
                if (evt > 0.78 && r3 > 0.65)
                {
                    vec3 mVel = vec3(outDir * (horizSpd * 0.40) + nsVel * (0.45 * nsMask), mix(0.60, 1.35, r2));
                    CxRipSpawn(cap, pPos + vec3(0.0, 0.0, 0.04), mVel, mix(0.38, 0.75, r4),
                               mix(0.11, 0.20, r1), 1.0, r2, localWaterZ);
                }
            }
        }

        // (C) High-wind breaking FFT crests: sea spray torn off live steep whitecaps in genuine storms only.
        if (fftReady && uFlWind.z > 0.85 && fold > 0.62 && Dz0 > 0.12)
        {
            float r0 = CxRipRand(uvec3(uvec2(tc), seedBase + 29u));
            float crestProb = clamp((fold - 0.52) * (uFlWind.z - 0.65) * 0.018 * uFlLook.w, 0.0, 0.022);
            if (r0 < crestProb)
            {
                float r1 = CxRipRand(uvec3(uvec2(tc), seedBase + 30u));
                float r2 = CxRipRand(uvec3(uvec2(tc), seedBase + 31u));
                float r3 = CxRipRand(uvec3(uvec2(tc), seedBase + 32u));
                vec2 wDir = length(uFlWind.xy) > 1e-4 ? normalize(uFlWind.xy) : vec2(0.82, 0.57);
                float angOff = (r1 - 0.5) * 0.85;
                float cs = cos(angOff), sn = sin(angOff);
                vec2 outDir = vec2(wDir.x * cs - wDir.y * sn, wDir.x * sn + wDir.y * cs);
                vec3 pPos = vec3(worldXY, surfZ + 0.03);
                vec3 pVel = vec3(outDir * mix(1.0, 2.5, r2), mix(1.0, 2.2, r3));
                CxRipSpawn(cap, pPos, pVel, mix(0.40, 0.85, r3), mix(0.018, 0.036, r2), 0.0, r3, localWaterZ);
            }
        }
    }

    vec4 outState = vec4(hNew, vh, foam, energy);
    if (any(isnan(outState)) || any(isinf(outState)))
        outState = vec4(0.0);

    imageStore(uFlSimOut, tc, outState);
}
