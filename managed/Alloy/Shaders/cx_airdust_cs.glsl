// The dust lying over a crypt's floor, sunlit forest haze, and night mist over water: marched one invocation per
// CX_AIR_DIV-square block of the main view, domain-warped and wind-sheared by the area's wind and local walkmesh
// flow, sculpted along vertical crests with energy conservation, and lit by clustered shadowed lamps and sunlit haze.
#version 460 core
layout(local_size_x = 16, local_size_y = 16) in;

#include "cx_pass.glsl"
#include "cx_defblk.glsl"
#include "cx_fogterms.glsl"
#include "cx_fog.glsl"
vec2 cxClusterXY = vec2(0.0);
#define CX_CLUSTER_XY cxClusterXY
#define CX_CLUSTER_FRAG
#define CX_LIGHT_LITE 1
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_air.glsl"
#include "cx_impulses.glsl"

layout(binding = 7) uniform sampler2D uGbDepth;
layout(rgba16f, binding = 0) uniform writeonly image2D uAirOut;
layout(rg32f, binding = 1) uniform writeonly image2D uAirDepth;
layout(std430, binding = 12) readonly buffer CxAirBuf { vec4 uAirHead; vec4 uAirSlab; vec4 uAirWind; vec4 uAirCells[]; };
layout(binding = 4) uniform sampler3D uAirNoise;

uniform vec4 uAirWindDir;   // xy = unit wind dir, z = wind speed (m/s), w = ambient wave strength
uniform vec4 uAirPlaceTint; // rgb = place ground scatter tint, w = warm low-altitude ash scatter
uniform vec4 uAirBoundsXY;  // active mist/dust XY bounds (minX, minY, maxX, maxY); max < min = empty; vec4(0) = unclipped
uniform int uAirHidden[32]; // bit x of row y set where interior tile (x, y) is dark (blank wall or fog-of-war)
uniform ivec3 uAirTiles;    // xy = interior tile grid size (0 = mask off), z = 1 when outside grid is dark

/// Steps along the part of the ray the air lies across, and the farthest the march looks, metres.
const int CX_AIR_STEPS = 16;
// What the first walk leaves the second of a step. A struct, not two arrays of vec4: shaderc gives a local vec4[16] the
// layout of a uniform block's, which no valid module may hold.
struct CxAirStep
{
    vec4 data;  // .xy = tau, .z = midT, .w = floorAt
    vec4 span;  // .x = stepT0, .y = stepT1, .z = tallAt
};
const float CX_AIR_FAR = 64.0;
/// The finest step the march takes, metres, and the fewest it makes. A step lays the exact mean of the layer over its height
/// whatever its length (CxAirDustSpan), and the noise is no finer than this: a short way through thin air takes fewer steps, not shorter ones.
const float CX_AIR_FINEST = 0.2;
const int CX_AIR_FEWEST = 4;
/// Sub-step ceilings for the density march: near steps (< CX_AIR_SPLIT_FAR) keep up to four base sub-steps
/// and refine steep ledges up to six sub-steps; far grazing steps (>= CX_AIR_SPLIT_FAR) stay at two base
/// sub-steps with no split, capping worst-case grazing-angle march work and wave divergence.
const int CX_AIR_NEAR_SUB_MAX = 4;
const int CX_AIR_SUB_MAX = 2;
const int CX_AIR_SPLIT_MAX = 6;
const float CX_AIR_SPLIT_FAR = 24.0;
/// How strongly a metre of dust per metre of path dims and scatters, per unit of the profile.
const float CX_AIR_SIGMA = 0.5;
/// The share of the light the dust, and an interior's mist, dim that they scatter back toward the eye.
const float CX_AIR_ALBEDO = 0.4;
/// The share of the light outdoor night/swamp mist scatters toward the eye, below 1.0 so bright ambient/sky never washes it milky white.
const float CX_AIR_MIST_ALBEDO = 0.70;
/// Conservative scatter weight for unshadowed/ambient-class lamps (slot < 0) so wide fill lights do not flood ground mist white.
const float CX_AIR_UNSHADOWED_W = 0.5;
/// Radius past which a lamp is treated as a wide area fill light and smoothly confined by physical distance so
/// 40-192 m fill lights cannot overpower local torches across a courtyard.
const float CX_AIR_LAMP_WIDE = 10.0;
const float CX_AIR_LAMP_HALO = 8.0;
/// Eye-distance band (m) over which clustered local-lamp scatter in mist smoothly fades to zero so grazing rays
/// skip froxel light walks past CX_AIR_LAMP_FAR while keeping near/mid-field lighting unchanged.
const float CX_AIR_LAMP_FADE = 32.0;
const float CX_AIR_LAMP_FAR = 48.0;
/// Soft-knee ceiling on cumulative ray optical depth: Beer-Lambert is untouched below CX_AIR_TAU_KNEE (~74% opacity)
/// and rolls off smoothly below CX_AIR_TAU_MAX (~86% max opacity) so dense fog and grazing views never form an opaque slab.
const float CX_AIR_TAU_KNEE = 1.35;
const float CX_AIR_TAU_MAX = 1.95;
/// Soft-knee ceiling on ambient light feeding ground dust (linear luma): dark crypts pass untouched below
/// CX_AIR_DUST_AMB_KNEE, while bright neutral area ambient rolls off below CX_AIR_DUST_AMB_MAX so dust never looks white/gray.
const float CX_AIR_DUST_AMB_KNEE = 0.06;
const float CX_AIR_DUST_AMB_MAX = 0.14;
/// Hue-preserving soft-knee ceilings on steady scattered radiance (linear luma): tighter on ground dust so bright
/// ambient and overlapping lights never wash the floor gray/white, higher on sunlit outdoor mist to keep sun/shadow contrast.
const float CX_AIR_DUST_LIT_KNEE = 0.09;
const float CX_AIR_DUST_LIT_MAX = 0.20;
const float CX_AIR_LIT_KNEE = 0.24;
const float CX_AIR_LIT_MAX = 0.42;
/// The share of the sun or moon a unit of outdoor mist scatters toward the eye.
const float CX_AIR_SUN_SHARE = 0.25;
/// The mist's phase: mostly forward with a little back, its mean 1.
const float CX_AIR_PHASE_G = 0.4;
const float CX_AIR_BACK_G = -0.3;
const float CX_AIR_BACK_W = 0.3;
/// The rise between neighbouring columns past which their floors do not join (GroundMist.MaxStep), metres.
const float CX_AIR_STEP = 1.0;
/// How far under a column's floor a ray may end before that floor is the lip of a drop its air does not hang over.
const float CX_AIR_DROP = 2.0;
/// A column whose floor lies below this has none: the air beside it fades out across it, a column wide.
const float CX_AIR_WALL = -1e8;
/// The metres the air thins over to nothing before its floor's edge, how far inland the fine noise frays that line,
/// metres, and the share of its height the mist keeps where it is gone.
const float CX_AIR_FADE = 2.0;
const float CX_AIR_RAGGED = 0.6;
const float CX_AIR_LOW = 0.3;
/// Both noise tile spans divide AirScene.TravelWrap = 72.0 evenly so wrap seams never show.
const float CX_AIR_BROAD = 24.0;
const float CX_AIR_FINE = 18.0;
const float CX_AIR_BROAD_SHARE = 0.6;
/// Mist and dust breakup scales, domain warp strength in metres, and sunlit forest haze scatter.
const float CX_AIR_LUMP = 1.2;
const float CX_AIR_VARY = 0.5;
const float CX_AIR_WARP = 1.6;
const float CX_AIR_DUST_LUMP = 0.55;
const float CX_AIR_HAZE_SUN = 0.45;
const float CX_AIR_STIR = 0.05;
/// Soft-knee ceiling on direct sun/moon scatter in ground-hugging mist/dust as a multiple of ambient luminance
/// (with a tiny night-sky floor) so bright moonlit mist never turns dark ground shadows into flat grey slabs.
const float CX_AIR_SUN_RATIO = 2.0;
const float CX_AIR_AMB_FLOOR = 0.0015;
/// Height above the local tilted floor (m) where ground-hugging mist/dust tests sun shadows so low-angle
/// shadows stay aligned with the ground rather than detaching metres away; tall canopy haze keeps 3D height.
const float CX_AIR_SH_LIFT = 0.12;
/// Fixed height above the local tilted floor (m) where ground-hugging mist/dust tests local point-light shadow cubes:
/// clears floor-mesh vs walkmesh offset and grazing cube-texel self-shadowing while keeping walls, pillars, and
/// statues shadowed and preventing vertical camera-motion drift in shadow height.
const float CX_AIR_LAMP_SH_LIFT = 0.32;
/// Maximum ray span (m) per sun-shadow sub-tap inside an active march step, distance (m) past which far mist takes
/// a single midpoint tap, and maximum near sun-shadow sub-taps per step.
const float CX_AIR_SH_STEP = 0.5;
const float CX_AIR_SH_FAR = 20.0;
const int CX_AIR_SH_MAX = 2;
#ifndef CX_AIR_DIV
#define CX_AIR_DIV 4
#endif

vec4 CxAirCell(ivec2 c)
{
    int side = int(uAirHead.z);
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, ivec2(side)))) return vec4(-1e9, 0.0, 0.0, 0.0);
    return uAirCells[c.y * side + c.x];
}

vec4 CxAirPlane(ivec2 c)
{
    int side = int(uAirHead.z);
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, ivec2(side)))) return vec4(0.0, 0.0, -0.5, 0.0);
    return uAirCells[side * side + c.y * side + c.x];
}

bool CxAirDarkTile(vec2 xy)
{
    if (uAirTiles.x <= 0) return false;
    ivec2 tc = ivec2(floor(xy * 0.1));
    if (any(lessThan(tc, ivec2(0))) || any(greaterThanEqual(tc, uAirTiles.xy))) return uAirTiles.z != 0;
    return ((uAirHidden[tc.y] >> tc.x) & 1) != 0;
}

bool CxAirBlends(vec4 a, vec4 pa, vec4 b, vec4 pb, vec2 d)
{
    return CxAirJoined(a.x + 0.5 * dot(pa.xy, d), b.x - 0.5 * dot(pb.xy, d), CX_AIR_STEP) || min(a.x, b.x) < CX_AIR_WALL;
}

float CxAirProfile(float h, float hz, float top)
{
    return hz > 1e-4 ? CxAirDustSpan(h, hz, top) : CxAirDust(h, top);
}

vec2 CxAirLayer(vec4 cell, vec4 plane, vec2 centre, float w, vec3 p, float hz, float end, vec2 tops, float zRef)
{
    if (w <= 0.0 || cell.x < CX_AIR_WALL || end < cell.x - CX_AIR_DROP) return vec2(0.0);
    vec2 d = p.xy - centre;
    float zCap = cell.x + dot(plane.xy, clamp(d, vec2(-0.5), vec2(0.5)));
    float z = zRef >= CX_AIR_WALL
        ? clamp(cell.x + dot(plane.xy, d), min(zCap, zRef), max(zCap, zRef))
        : zCap;
    float h = p.z - z;
    return w * vec2(cell.z * CxAirProfile(h, hz, cell.w * tops.x), cell.y * CxAirProfile(h, hz, uAirSlab.w * tops.y));
}

float CxAirFloored(vec4 cell, float w)
{
    return cell.x < CX_AIR_WALL ? 0.0 : w;
}

float CxAirNoise(vec2 travelled, vec2 f1, vec2 flow, float heightAboveFloor)
{
    vec2 windDir = uAirWindDir.xy;
    float windSpeed = uAirWindDir.z;
    // Lean upper mist/dust crests downwind with wind speed and local walkmesh flow.
    vec2 advected = travelled - flow * 0.85 - windDir * (max(heightAboveFloor, 0.0) * clamp(windSpeed * 0.25, 0.0, 0.65));
    vec2 warp = vec2(f1.g - 0.5, f1.r - 0.5) * CX_AIR_WARP;
    vec2 warped = advected + warp;

    // Anisotropic stretch along wind direction so wisps elongate into wind streaks.
    vec2 stretch = warped;
    float alongScale = 1.0 + clamp(windSpeed * 0.28, 0.0, 0.55);
    if (dot(windDir, windDir) > 0.5)
    {
        float dAlong = dot(warped, windDir);
        stretch = warped + windDir * (dAlong * (1.0 / alongScale - 1.0));
    }
    vec2 f2 = textureLod(uAirNoise, vec3(stretch / CX_AIR_BROAD, uAirWind.z), 0.0).rg;
    return mix(f2.g, f2.r, CX_AIR_BROAD_SHARE);
}

int CxAirWaveCount() { return (uImpCounts.w & 1) != 0 ? uImpCounts.x : 0; }
int CxAirWakeCount() { return (uImpCounts.w & 1) != 0 ? uImpCounts.y : 0; }

/// The most the live waves can raise the air along this ray, metres (CxAirWaveRoom).
float cxAirRoom = 0.0;

/// The most any live wave can raise the air on the ray from the eye along dir between t0 and t1, metres: the lift of
/// CxAirWaveSample at its largest (a wisp of 0.65 + 0.70, against a wall), in CxAirAt's scale and under its cap. It dies with
/// the crest, seconds before the wave itself does, and a wave farther off than its band (radius + 2.8) raises nothing here.
float CxAirWaveRoom(vec3 dir, float t0, float t1)
{
    int wn = CxAirWaveCount();
    if (wn <= 0) return 0.0;
    if (abs(dir.z) > 1e-6)
    {
        float ta = (uAirSlab.x - uEyePos.z) / dir.z, tb = (uAirSlab.y + 2.2 - uEyePos.z) / dir.z;
        t0 = max(t0, min(ta, tb));
        t1 = min(t1, max(ta, tb));
    }
    if (t1 <= t0) return 0.0;
    vec2 o = uEyePos.xy + dir.xy * t0, s = dir.xy * (t1 - t0);
    float len2 = dot(s, s), crest = 0.0;
    for (int i = 0; i < wn; i++)
    {
        vec2 q = o - uImpWavePos[i].xy;
        q += s * (len2 > 1e-8 ? clamp(-dot(q, s) / len2, 0.0, 1.0) : 0.0);
        float band = uImpWavePos[i].w + 2.8;
        if (dot(q, q) < band * band) crest = max(crest, uImpWaveParam[i].z * clamp(uImpWaveTint[i].w * uImpScale.x, 0.0, 2.0));
    }
    return min(crest * (1.35 * 1.35 + 0.35) * 1.35, 2.2);
}

void CxAirWaveSample(vec2 pxy, float baseFloor, vec2 f1, out vec2 waveDisp, out float waveClear, out float waveBoost, out float waveLift)
{
    waveDisp = vec2(0.0);
    waveClear = 0.0;
    waveBoost = 0.0;
    waveLift = 0.0;
    int wn = CxAirWaveCount();
    float impScale = uImpScale.x;
    for (int i = 0; i < wn; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = clamp(uImpWaveTint[i].w * impScale, 0.0, 2.0);
        vec2 d = pxy - wp.xy;
        float d2 = dot(d, d);
        float bandOuter = wp.w + 2.8;
        if (d2 >= bandOuter * bandOuter) continue;
        float zGate = 1.0 - smoothstep(2.0, 3.6, abs(baseFloor - wp.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        float maxReach = CxImpWaveReach(i, d);
        float wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, dist);
        if (wallGate <= 0.001) continue;

        vec2 radial = dist > 1e-4 ? d / dist : vec2(1.0, 0.0);
        vec2 tang = vec2(-radial.y, radial.x);
        float ang = atan(d.y, d.x);
        float lobe = 0.55 * sin(3.0 * ang + pm.w) + 0.30 * sin(5.0 * ang - 1.7 * pm.w) + 0.15 * cos(7.0 * ang + 0.9 * pm.w);
        float nEdge = f1.r - 0.5;
        float rEff = max(wp.w * (1.0 + 0.14 * lobe + 0.10 * nEdge), 0.3);

        float rimSoft = mix(0.65, 1.55, 1.0 - pm.y);
        float cMask = 1.0 - smoothstep(rEff - rimSoft, rEff + 0.45, dist + nEdge * 0.85 * (1.0 - pm.y));
        float cavStrength = pm.y * str * zGate * wallGate * cMask * (0.94 + 0.06 * (1.0 - f1.g));
        waveClear = 1.0 - (1.0 - waveClear) * (1.0 - clamp(cavStrength, 0.0, 1.0));

        float crestCenter = min(rEff + 0.55, maxReach + 0.15);
        float crestWidth = mix(0.95, 1.75, 1.0 - pm.z);
        float cd = (dist - crestCenter) / crestWidth;
        float rimGaussian = exp(-cd * cd);
        float wallHit = smoothstep(maxReach - 1.2, maxReach, rEff) * smoothstep(maxReach - 1.4, maxReach - 0.1, dist) * wallGate;
        float wisp = 0.65 + 0.70 * f1.r;
        float crestFactor = pm.z * str * zGate * wallGate * rimGaussian;
        waveBoost += crestFactor * (1.85 * wisp + 0.60 * wallHit);
        waveLift = max(waveLift, crestFactor * (1.35 * wisp + 0.35 * wallHit));

        float advBand = exp(-0.35 * cd * cd) + 0.35 * cMask;
        float pushOut = (pm.y * 1.15 + pm.z * 1.65) * str * zGate * wallGate * advBand;
        float curlTwist = (lobe * 0.45 + nEdge * 0.65) * pm.z * str * zGate * wallGate * rimGaussian;
        waveDisp += radial * pushOut + tang * curlTwist;
    }
    int kn = CxAirWakeCount();
    for (int i = 0; i < kn; i++)
    {
        vec4 ws = uImpWakeStart[i];
        vec4 we = uImpWakeEnd[i];
        vec4 wt = uImpWakeTint[i];
        vec2 seg = we.xy - ws.xy;
        float segLen2 = dot(seg, seg);
        float tProj = segLen2 > 1e-6 ? clamp(dot(pxy - ws.xy, seg) / segLen2, 0.0, 1.0) : 1.0;
        vec3 closest = mix(ws.xyz, we.xyz, tProj);
        vec2 off = pxy - closest.xy;
        float outer = ws.w + 1.4;
        float d2 = dot(off, off);
        if (d2 >= outer * outer) continue;
        float zGate = 1.0 - smoothstep(1.8, 3.0, abs(baseFloor - closest.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        vec2 radial = dist > 1e-4 ? off / dist : (segLen2 > 1e-6 ? vec2(-seg.y, seg.x) / sqrt(segLen2) : vec2(1.0, 0.0));
        float effR = ws.w * (0.85 + 0.30 * f1.r);
        float clearMask = 1.0 - smoothstep(0.20 * effR, effR, dist);
        float wStr = clamp(we.w * impScale, 0.0, 2.0);
        float clearAmt = wStr * zGate * clearMask * 0.82;
        waveClear = 1.0 - (1.0 - waveClear) * (1.0 - clamp(clearAmt, 0.0, 1.0));
        float rd = (dist - ws.w * 0.92) / (ws.w * 0.55);
        float ridge = exp(-rd * rd) * wStr * zGate * wt.w;
        waveBoost += ridge * (0.45 + 0.55 * f1.g);
        waveLift = max(waveLift, ridge * 0.35);
        waveDisp += radial * (wStr * zGate * 0.75 * (clearMask + ridge));
    }
}

vec2 CxAirAt(vec3 p, vec3 dir, float dl, float end, bool allowSplit, out bool needSplit, out float floorZ, out float topH)
{
    needSplit = false;
    floorZ = 0.0;
    topH = 0.0;
    vec2 q = p.xy - uAirHead.xy - 0.5;
    ivec2 c = ivec2(floor(q));
    vec2 f = q - vec2(c);
    vec4 c00 = CxAirCell(c), c10 = CxAirCell(c + ivec2(1, 0)), c01 = CxAirCell(c + ivec2(0, 1)), c11 = CxAirCell(c + ivec2(1, 1));
    if (uAirSlab.z > 0.5)
    {
        float hereFloor = f.y < 0.5 ? (f.x < 0.5 ? c00.x : c10.x) : (f.x < 0.5 ? c01.x : c11.x);
        if (hereFloor < CX_AIR_WALL || CxAirDarkTile(p.xy)) return vec2(0.0);
    }
    if (c00.z + c10.z + c01.z + c11.z + c00.y + c10.y + c01.y + c11.y <= 0.0) return vec2(0.0);
    float minFloor = min(min(c00.x > CX_AIR_WALL ? c00.x : 1e9, c10.x > CX_AIR_WALL ? c10.x : 1e9),
                         min(c01.x > CX_AIR_WALL ? c01.x : 1e9, c11.x > CX_AIR_WALL ? c11.x : 1e9));
    float maxFloor = max(max(c00.x, c10.x), max(c01.x, c11.x));
    float maxTop = max(max(max(c00.w, c10.w), max(c01.w, c11.w)), uAirSlab.w);
    float slopeBound = 3.0 + 2.1 * dl;
    if (p.z >= maxFloor + maxTop + slopeBound + cxAirRoom || p.z <= minFloor - slopeBound) return vec2(0.0);
    vec4 p00 = CxAirPlane(c), p10 = CxAirPlane(c + ivec2(1, 0)), p01 = CxAirPlane(c + ivec2(0, 1)), p11 = CxAirPlane(c + ivec2(1, 1));
    bool jx0 = CxAirBlends(c00, p00, c10, p10, vec2(1.0, 0.0));
    bool jx1 = CxAirBlends(c01, p01, c11, p11, vec2(1.0, 0.0));
    bool jy0 = CxAirBlends(c00, p00, c01, p01, vec2(0.0, 1.0));
    bool jy1 = CxAirBlends(c10, p10, c11, p11, vec2(0.0, 1.0));
    vec2 x0 = CxAirPair(f.x, jx0), x1 = CxAirPair(f.x, jx1);
    vec2 y0 = CxAirPair(f.y, jy0), y1 = CxAirPair(f.y, jy1);
    vec4 w = vec4(x0.x * y0.x, x0.y * y1.x, x1.x * y0.y, x1.y * y1.y);
    float edge = dot(w, vec4(p00.z, p10.z, p01.z, p11.z));
    if (edge <= 0.0) return vec2(0.0);

    float floored = CxAirFloored(c00, w.x) + CxAirFloored(c10, w.y) + CxAirFloored(c01, w.z) + CxAirFloored(c11, w.w);
    if (floored <= 0.0) return vec2(0.0);
    bool onDropLip = !(jx0 && jx1 && jy0 && jy1) || edge < 0.5;
    float dropEnd = onDropLip ? end : 1e9;
    if (dropEnd < minFloor - CX_AIR_DROP) return vec2(0.0);

    float hz00 = 0.5 * abs(dir.z - dot(p00.xy, dir.xy)) * dl;
    float hz10 = 0.5 * abs(dir.z - dot(p10.xy, dir.xy)) * dl;
    float hz01 = 0.5 * abs(dir.z - dot(p01.xy, dir.xy)) * dl;
    float hz11 = 0.5 * abs(dir.z - dot(p11.xy, dir.xy)) * dl;
    float maxHz = max(max(hz00, hz10), max(hz01, hz11));
    float maxTilt = max(max(abs(p00.x) + abs(p00.y), abs(p10.x) + abs(p10.y)),
                        max(abs(p01.x) + abs(p01.y), abs(p11.x) + abs(p11.y)));
    float pad = 0.5 * maxTilt;
    if (p.z - maxHz >= maxFloor + maxTop + pad + cxAirRoom) return vec2(0.0);
    if (p.z + maxHz <= minFloor - pad) return vec2(0.0);
    if (allowSplit && (maxTilt > 0.8 || !(jx0 && jx1 && jy0 && jy1)))
    {
        needSplit = true;
        return vec2(0.0);
    }

    vec2 travelled = p.xy - uAirWind.xy;
    vec2 f1 = textureLod(uAirNoise, vec3(travelled / CX_AIR_FINE, uAirWind.z + 0.5), 0.0).rg;
    float fade = clamp((edge - CX_AIR_RAGGED * f1.r) / CX_AIR_FADE, 0.0, 1.0);
    if (fade <= 0.0) return vec2(0.0);

    vec2 flow = (CxAirFloored(c00, w.x) * unpackHalf2x16(floatBitsToUint(p00.w))
               + CxAirFloored(c10, w.y) * unpackHalf2x16(floatBitsToUint(p10.w))
               + CxAirFloored(c01, w.z) * unpackHalf2x16(floatBitsToUint(p01.w))
               + CxAirFloored(c11, w.w) * unpackHalf2x16(floatBitsToUint(p11.w))) / floored;
    float baseFloor = (CxAirFloored(c00, w.x) * c00.x + CxAirFloored(c10, w.y) * c10.x
                     + CxAirFloored(c01, w.z) * c01.x + CxAirFloored(c11, w.w) * c11.x) / floored;
    floorZ = baseFloor;

    vec2 waveDisp = vec2(0.0);
    float waveClear = 0.0;
    float waveBoost = 0.0;
    float waveLift = 0.0;
    if (CxAirWaveCount() > 0 || CxAirWakeCount() > 0)
        CxAirWaveSample(p.xy, baseFloor, f1, waveDisp, waveClear, waveBoost, waveLift);

    float hAbove = max(p.z - baseFloor, 0.0);
    vec2 n = vec2(CxAirNoise(travelled - waveDisp, f1, flow, hAbove), f1.r);

    vec2 tops = vec2(mix(0.85, 1.0, fade) * (1.0 - 0.25 * CX_AIR_VARY * n.y), mix(CX_AIR_LOW, 1.0, fade) * (1.0 - CX_AIR_VARY * n.x));
    vec2 o = uAirHead.xy + vec2(c) + 0.5;
    vec4 hC = f.y < 0.5 ? (f.x < 0.5 ? c00 : c10) : (f.x < 0.5 ? c01 : c11);
    vec4 hP = f.y < 0.5 ? (f.x < 0.5 ? p00 : p10) : (f.x < 0.5 ? p01 : p11);
    vec2 hO = o + vec2(f.x < 0.5 ? 0.0 : 1.0, f.y < 0.5 ? 0.0 : 1.0);
    float hW = f.y < 0.5 ? (f.x < 0.5 ? w.x : w.y) : (f.x < 0.5 ? w.z : w.w);
    float liftM = min(waveLift * 1.35, 2.2);
    if (liftM > 0.0)
    {
        tops.x *= 1.0 + liftM / max(hC.w, 0.4);
        tops.y *= 1.0 + liftM / max(uAirSlab.w, 0.4);
    }
    float zRef = (hW > 0.0 && hC.x >= CX_AIR_WALL && dropEnd >= hC.x - CX_AIR_DROP)
        ? hC.x + dot(hP.xy, clamp(p.xy - hO, vec2(-0.5), vec2(0.5)))
        : -1e9;
    floorZ = zRef >= CX_AIR_WALL ? max(baseFloor, zRef) : baseFloor;
    topH = (CxAirFloored(c00, w.x) * c00.w + CxAirFloored(c10, w.y) * c10.w
          + CxAirFloored(c01, w.z) * c01.w + CxAirFloored(c11, w.w) * c11.w) / floored;
    vec2 air = CxAirLayer(c00, p00, o, w.x, p, hz00, dropEnd, tops, zRef)
             + CxAirLayer(c10, p10, o + vec2(1.0, 0.0), w.y, p, hz10, dropEnd, tops, zRef)
             + CxAirLayer(c01, p01, o + vec2(0.0, 1.0), w.z, p, hz01, dropEnd, tops, zRef)
             + CxAirLayer(c11, p11, o + vec2(1.0, 1.0), w.w, p, hz11, dropEnd, tops, zRef);

    float stir = 0.5 * (sin(1.1 * p.x + 0.5 * p.y - 0.31 * uAirWind.w) + sin(-0.4 * p.x + 1.2 * p.y - 0.23 * uAirWind.w + 1.3));
    float scale = fade / floored;
    float waveGain = max(1.0 - waveClear, 0.0) * (1.0 + waveBoost);
    float dustD = air.x * (1.0 + CX_AIR_STIR * stir) * scale * max(1.0 + CX_AIR_DUST_LUMP * (2.0 * n.x - 1.0), 0.15) * waveGain;
    float mistD = air.y * scale * max(1.0 + CX_AIR_LUMP * (2.0 * n.x - 1.0), 0.0) * waveGain;
    return vec2(dustD, mistD);
}

float CxAirLamp(vec4 pr, vec3 at)
{
    vec3 d = pr.xyz - at;
    float dd = dot(d, d);
    float f2 = dd / max(pr.w * pr.w, 1e-8);
    if (f2 >= 1.0) return 0.0;
    float fade = 1.0 - f2;
    if (uReach > 0.0)
    {
        float r2 = uReach * uReach;
        if (f2 > r2) return 0.0;
        fade *= min((r2 - f2) / (r2 * 0.3), 1.0);
    }
    vec2 pair = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float att = uFalloff.x * fade / (pair.x + pair.y * f2);
    if (pr.w > CX_AIR_LAMP_WIDE)
    {
        float wide = clamp((pr.w - CX_AIR_LAMP_WIDE) / CX_AIR_LAMP_WIDE, 0.0, 1.0);
        float confine = (CX_AIR_LAMP_WIDE / pr.w) / (1.0 + dd / (CX_AIR_LAMP_HALO * CX_AIR_LAMP_HALO));
        att *= mix(1.0, confine, wide);
    }
    return att;
}

/// Exact segment-averaged point-light attenuation over `[p0, p0 + dir * span]`, falling back to `CxAirLamp(pr, mid)`
/// for thin near-floor steps (`span <= 0.05 m`) so coarse steps over pit rims or tall slabs never alias or bend
/// across a point light's narrow attenuation peak.
float CxAirLampSeg(vec4 pr, vec3 p0, vec3 dir, float span, vec3 mid)
{
    if (span <= 0.05) return CxAirLamp(pr, mid);
    float rr = pr.w * pr.w;
    if (rr <= 1e-8) return 0.0;
    float rMax2 = uReach > 0.0 ? min(uReach * uReach, 1.0) : 1.0;
    vec3 toL = pr.xyz - p0;
    float tProj = dot(toL, dir);
    if (tProj + pr.w < 0.0 || tProj - pr.w > span) return 0.0;
    float dPerp2 = max(dot(toL, toL) - tProj * tProj, 0.0);
    if (dPerp2 >= rr * rMax2) return 0.0;
    float halfChord = sqrt(max(rr * rMax2 - dPerp2, 0.0));
    float s0 = max(0.0, tProj - halfChord);
    float s1 = min(span, tProj + halfChord);
    if (s1 <= s0) return 0.0;
    float u0 = s0 - tProj, u1 = s1 - tProj;
    float tEval = clamp(tProj, s0, s1);
    float uEval = tEval - tProj;
    float ddEval = dPerp2 + uEval * uEval;
    float f2Eval = ddEval / rr;
    vec2 pair = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float ay = max(pair.y, 1e-4);
    float p = (pair.x * rr) / ay + dPerp2;
    float sp = sqrt(max(p, 1e-6));
    float a = u0 / sp, b = u1 / sp;
    float ab = a * b;
    float ip = (ab >= 0.0 ? atan((b - a) / (1.0 + ab)) : atan(b) - atan(a)) / sp;
    float num = max(rr - dPerp2, 0.0);
    float att = uFalloff.x * max(((num + p) * ip - (u1 - u0)) / (ay * span), 0.0);
    if (uReach > 0.0)
        att *= clamp((rMax2 - f2Eval) / (rMax2 * 0.3), 0.0, 1.0);
    if (pr.w > CX_AIR_LAMP_WIDE)
    {
        float wide = clamp((pr.w - CX_AIR_LAMP_WIDE) / CX_AIR_LAMP_WIDE, 0.0, 1.0);
        float confine = (CX_AIR_LAMP_WIDE / pr.w) / (1.0 + ddEval / (CX_AIR_LAMP_HALO * CX_AIR_LAMP_HALO));
        att *= mix(1.0, confine, wide);
    }
    return att;
}

float CxAirLampVis(int slot, vec3 at, float viewDepth)
{
    vec3 d = uLocalLight[slot].xyz - at;
    float l = length(d);
    vec3 L = l > 1e-4 ? d / l : vec3(0.0, 0.0, 1.0);
    float m = max(max(abs(d.x), abs(d.y)), abs(d.z));
    float near = uLocalPlane.x;
    // uLocalMedia = 1 zeroes surface normal/slope offset, so pull slightly toward the light by a cube-texel-scaled
    // bias without crossing the shadow cube's near plane and feather the near-plane box edge smoothly.
    float bias = min(2.0 * m * uLocalPlane.y, 0.12);
    vec3 sampleAt = at + L * min(bias, max(l - near - 0.04, 0.0));
    float vis = CxLocalShadowQ(slot, sampleAt, L, 1.0, 0.0, viewDepth, false);
    float nearFeather = smoothstep(near + 0.02, near + 0.25, m);
    return mix(uLocalFloor, 1.0, mix(1.0, vis, nearFeather));
}

/// Clustered point-light scatter over active ray step `[p0, p0 + dir * span]` (midpoint `at`, view depth `viewD`):
/// walks all binned lights in the froxel (`CxListN`) so nearby bright/flickering lights never hard-cull neighbours
/// across cluster boundaries, integrates lamp attenuation analytically along the step, shadows cube-shadowed lamps
/// at floor-anchored height (`CX_AIR_LAMP_SH_LIFT`, sub-stepped across wide near steps), preserves negative lights,
/// and uses a peak-biased soft combiner so overlapping lamps keep the nearest torch's hue.
vec3 CxAirLamps(vec3 at, vec3 p0, vec3 dir, float span, float estFloor, float tall, float viewD)
{
    if (uLightCount <= 0 || uGrid.x <= 0 || uGrid.y <= 0 || uGrid.z <= 0) return vec3(0.0);
    vec3 fromEye = at - uEyePos;
    float eyeD2 = dot(fromEye, fromEye);
    if (eyeD2 >= CX_AIR_LAMP_FAR * CX_AIR_LAMP_FAR) return vec3(0.0);
    float distFade = eyeD2 > CX_AIR_LAMP_FADE * CX_AIR_LAMP_FADE
        ? 1.0 - smoothstep(CX_AIR_LAMP_FADE, CX_AIR_LAMP_FAR, sqrt(eyeD2))
        : 1.0;
    uint cl = CxCluster(viewD);
    uint n = CxListN(cl);
    if (n == 0u) return vec3(0.0);
    float shFade = uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewD) : 1.0;
    bool subSh = span > 0.8 && viewD < 12.0;
    float shZ = estFloor + CX_AIR_LAMP_SH_LIFT;
    vec3 shAt = vec3(at.xy, mix(shZ, at.z, tall));
    vec3 shA = shAt, shB = shAt;
    if (subSh)
    {
        vec3 pa = p0 + dir * (0.25 * span);
        vec3 pb = p0 + dir * (0.75 * span);
        shA = vec3(pa.xy, mix(shZ, pa.z, tall));
        shB = vec3(pb.xy, mix(shZ, pb.z, tall));
    }
    vec3 acc = vec3(0.0);
    vec3 peak = vec3(0.0);
    vec3 negAcc = vec3(0.0);
    float peakLum = 0.0;
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u];
        float att = CxAirLampSeg(pr, p0, dir, span, at);
        if (att <= 1e-4) continue;
        vec4 cc = uLights[li * 2u + 1u];
        vec3 c = CxLightLinear(cc.rgb);
        vec3 contrib = c * att;
        float rawLum = dot(abs(contrib), vec3(0.2126, 0.7152, 0.0722));
        int slot = CxLightSlot(int(cc.w));
        if (slot >= 0 && slot < uLocalCubes)
        {
            if (shFade > 0.0 && rawLum >= 0.004)
            {
                float vis = (subSh && rawLum > 0.03)
                    ? 0.5 * (CxAirLampVis(slot, shA, viewD) + CxAirLampVis(slot, shB, viewD))
                    : CxAirLampVis(slot, shAt, viewD);
                contrib *= mix(1.0, vis, shFade);
            }
        }
        else if (slot < 0)
            contrib *= CX_AIR_UNSHADOWED_W;
        if (min(c.r, min(c.g, c.b)) < 0.0) { negAcc += contrib; continue; }
        acc += contrib;
        float lum = dot(contrib, vec3(0.2126, 0.7152, 0.0722));
        if (lum > peakLum) { peakLum = lum; peak = contrib; }
    }
    vec3 excess = max(acc - peak, vec3(0.0));
    float exLum = dot(excess, vec3(0.2126, 0.7152, 0.0722));
    vec3 lamps = peak + excess * (0.45 / (1.0 + exLum * 2.5)) + negAcc;
    return max(lamps, vec3(0.0)) * (uDayDim * distFade);
}

float CxAirTauCap(float tau)
{
    if (tau <= CX_AIR_TAU_KNEE) return tau;
    float over = tau - CX_AIR_TAU_KNEE;
    float span = CX_AIR_TAU_MAX - CX_AIR_TAU_KNEE;
    return CX_AIR_TAU_KNEE + span * (over / (over + span));
}

vec3 CxAirCapSoft(vec3 c, float knee, float cap)
{
    float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    if (lum <= knee) return c;
    float over = lum - knee;
    float span = cap - knee;
    float eff = knee + span * (over / (over + span));
    return c * (eff / lum);
}

vec3 CxAirCapLit(vec3 c)
{
    return CxAirCapSoft(c, CX_AIR_LIT_KNEE, CX_AIR_LIT_MAX);
}

/// Peak-normalized chromatic tint from the area's fog color (<= 1.0 per channel): neutral (1,1,1) when fog is off,
/// black, or gray, and tints ground dust's ambient base toward strongly colored area fog (e.g. Hell red) without
/// ever brightening dust or overriding nearby colored lamps.
vec3 CxAirFogHue()
{
    if (uFogParams.x <= 0.5) return vec3(1.0);
    float fMax = max(uFogColor.r, max(uFogColor.g, uFogColor.b));
    if (fMax <= 1e-4) return vec3(1.0);
    float fMin = min(uFogColor.r, min(uFogColor.g, uFogColor.b));
    float fSat = clamp((fMax - fMin) / fMax, 0.0, 1.0);
    return mix(vec3(1.0), uFogColor.rgb / fMax, 0.90 * fSat);
}

float CxAirHg(float c, float g)
{
    float d = max(1.0 + g * g - 2.0 * g * c, 1e-4);
    return (1.0 - g * g) / (d * sqrt(d));
}

float CxAirPhase(vec3 dir)
{
    float c = dot(uAreaDir, dir);
    return mix(CxAirHg(c, CX_AIR_PHASE_G), CxAirHg(c, CX_AIR_BACK_G), CX_AIR_BACK_W);
}

/// Farthest (smallest reversed-Z) depth in the inner 2x2 of block q, its pixel coord and corner index (0..3), so
/// 1-px grass blades do not flip 4x4 mist blocks under sub-pixel jitter while solid geometry, water and cliffs keep their own depth.
float CxAirBlockDepth(ivec2 q, out ivec2 px, out float corner)
{
    ivec2 lo = uRect.xy;
    ivec2 hi = uRect.xy + uRect.zw - 1;
    ivec2 base = q * CX_AIR_DIV + CX_AIR_DIV / 2;
    ivec2 p0 = clamp(base + ivec2(-1, -1) + lo, lo, hi);
    ivec2 p1 = clamp(base + ivec2( 0, -1) + lo, lo, hi);
    ivec2 p2 = clamp(base + ivec2(-1,  0) + lo, lo, hi);
    ivec2 p3 = clamp(base + ivec2( 0,  0) + lo, lo, hi);
    float d0 = texelFetch(uGbDepth, p0, 0).r;
    float d1 = texelFetch(uGbDepth, p1, 0).r;
    float d2 = texelFetch(uGbDepth, p2, 0).r;
    float d3 = texelFetch(uGbDepth, p3, 0).r;
    float d = d0; px = p0; corner = 0.0;
    if (d1 < d) { d = d1; px = p1; corner = 1.0; }
    if (d2 < d) { d = d2; px = p2; corner = 2.0; }
    if (d3 < d) { d = d3; px = p3; corner = 3.0; }
    return d;
}

float CxAirSunTap(int i, vec3 ndc)
{
    vec2 uv = ndc.xy * 0.5 + 0.5;
    float layer = float(i);
    float ref = ndc.z * 0.5 + 0.5 - uSunBias[i];
    float vs = texture(uSunShadow, vec4(uv, layer, ref));
    float vd = uSunDyn[i] > 0.5 && vs > 0.0 ? texture(uSunDynShadow, vec4(uv, layer, ref)) : 1.0;
    return min(vs, vd);
}

/// Single-tap hardware bilinear sun shadow for volumetric mist/dust steps (avoids the 4-8 tap surface cross).
float CxAirSunShadow(vec3 worldPos)
{
    if (uSunCascades <= 0) return 1.0;
    for (int i = 0; i < uSunCascades; i++)
    {
        vec3 ndc = CxSunNdc(i, worldPos, uAreaDir, 0.0);
        if (any(greaterThan(abs(ndc.xy), vec2(CX_SUN_BORDER))) || abs(ndc.z) > 1.0) continue;
        float v = CxAirSunTap(i, ndc);
        float R = uSunRadius[i];
        float f = R > 0.0
                  ? clamp((distance(worldPos, uSunFocus) - CX_SUN_FADE_LO * R)
                          / ((CX_SUN_FADE_HI - CX_SUN_FADE_LO) * R), 0.0, 1.0)
                  : 0.0;
        if (f > 0.0 && i + 1 < uSunCascades)
        {
            vec3 n2 = CxSunNdc(i + 1, worldPos, uAreaDir, 0.0);
            if (all(lessThan(abs(n2.xy), vec2(CX_SUN_BORDER))) && abs(n2.z) <= 1.0)
                v = mix(v, CxAirSunTap(i + 1, n2), f);
        }
        return v;
    }
    return 1.0;
}

vec4 CxAirMarch(ivec2 q)
{
    ivec2 px;
    float corner;
    float d = CxAirBlockDepth(q, px, corner);
    imageStore(uAirDepth, q, vec4(d, corner, 0.0, 0.0));
    bool indoors = uAirSlab.z > 0.5;
    if (uAirHead.w < 0.5) return vec4(0.0, 0.0, 0.0, 1.0);
    if (uAirBoundsXY.z < uAirBoundsXY.x || uAirBoundsXY.w < uAirBoundsXY.y) return vec4(0.0, 0.0, 0.0, 1.0);

    vec4 w = uInvVp * vec4(2.0 * (vec2(px - uRect.xy) + 0.5) / vec2(uRect.zw) - 1.0, d, 1.0);
    vec3 surf = w.xyz / w.w;
    vec3 ray = surf - uEyePos;
    float rayLen = length(ray);
    float len = min(rayLen, CX_AIR_FAR);
    if (len <= 0.0) return vec4(0.0, 0.0, 0.0, 1.0);
    vec3 dir = ray / max(rayLen, 1e-6);

    float t0 = 0.0, t1 = len;
    if (uAirBoundsXY.z > uAirBoundsXY.x && uAirBoundsXY.w > uAirBoundsXY.y)
    {
        if (abs(dir.x) > 1e-6)
        {
            float tx0 = (uAirBoundsXY.x - uEyePos.x) / dir.x, tx1 = (uAirBoundsXY.z - uEyePos.x) / dir.x;
            t0 = max(t0, min(tx0, tx1));
            t1 = min(t1, max(tx0, tx1));
        }
        else if (uEyePos.x < uAirBoundsXY.x || uEyePos.x > uAirBoundsXY.z) return vec4(0.0, 0.0, 0.0, 1.0);
        if (abs(dir.y) > 1e-6)
        {
            float ty0 = (uAirBoundsXY.y - uEyePos.y) / dir.y, ty1 = (uAirBoundsXY.w - uEyePos.y) / dir.y;
            t0 = max(t0, min(ty0, ty1));
            t1 = min(t1, max(ty0, ty1));
        }
        else if (uEyePos.y < uAirBoundsXY.y || uEyePos.y > uAirBoundsXY.w) return vec4(0.0, 0.0, 0.0, 1.0);
        if (t1 <= t0) return vec4(0.0, 0.0, 0.0, 1.0);
    }
    cxAirRoom = CxAirWaveRoom(dir, t0, t1);
    float slabHi = uAirSlab.y + cxAirRoom;
    if (abs(dir.z) > 1e-6)
    {
        float ta = (uAirSlab.x - uEyePos.z) / dir.z, tb = (slabHi - uEyePos.z) / dir.z;
        t0 = max(t0, min(ta, tb));
        t1 = min(t1, max(ta, tb));
    }
    else if (uEyePos.z < uAirSlab.x || uEyePos.z > slabHi) return vec4(0.0, 0.0, 0.0, 1.0);
    if (t1 <= t0) return vec4(0.0, 0.0, 0.0, 1.0);

    int steps = clamp(int(ceil((t1 - t0) / CX_AIR_FINEST)), CX_AIR_FEWEST, CX_AIR_STEPS);
    float dl = (t1 - t0) / float(steps);
    bool pitDown = d > 0.0 && dir.z < -0.85;
    int nearSub = clamp(int(ceil(dl)), 1, CX_AIR_NEAR_SUB_MAX);
    int farSub = clamp(int(ceil(dl)), 1, CX_AIR_SUB_MAX);
    CxAirStep stepAt[CX_AIR_STEPS];
    int first = -1, last = -1;
    for (int k = 0; k < steps; k++)
    {
        vec2 stepTau = vec2(0.0);
        float stepFloor = 0.0;
        float stepT = 0.0;
        float stepW = 0.0;
        float stepTall = 0.0;
        float tLo = 1e9;
        float tHi = -1e9;
        float tBase = t0 + dl * float(k);
        bool nearStep = tBase < CX_AIR_SPLIT_FAR;
        int nSub = nearStep ? nearSub : farSub, s = 0;
        float subDl = dl / float(nSub);
        bool refined = false;
        bool canSplit = nearStep && subDl > 0.8;
        while (s < nSub)
        {
            float tMid = tBase + subDl * (float(s) + 0.5);
            vec3 pAt = uEyePos + dir * tMid;
            vec2 toSurf = surf.xy - pAt.xy;
            float stepEndZ = (pitDown && dot(toSurf, toSurf) < 0.25) ? surf.z : 1e9;
            bool split = false;
            float fz, th;
            vec2 dAt = CxAirAt(pAt, dir, subDl, stepEndZ, !refined && canSplit, split, fz, th);
            if (split)
            {
                stepTau = vec2(0.0);
                stepFloor = 0.0;
                stepT = 0.0;
                stepW = 0.0;
                stepTall = 0.0;
                tLo = 1e9;
                tHi = -1e9;
                nSub = clamp(int(ceil(1.5 * dl)), nSub + 1, CX_AIR_SPLIT_MAX);
                subDl = dl / float(nSub);
                s = 0;
                refined = true;
                continue;
            }
            dAt *= (CX_AIR_SIGMA * subDl);
            float wAt = dAt.x + dAt.y;
            if (wAt > 0.0)
            {
                stepTau += dAt;
                stepFloor += fz * wAt;
                stepT += tMid * wAt;
                stepW += wAt;
                tLo = min(tLo, max(tMid - 0.5 * subDl, t0));
                tHi = max(tHi, min(tMid + 0.5 * subDl, t1));
                stepTall += smoothstep(1.8, 3.0, th) * dAt.x;
            }
            s++;
        }
        if (stepW <= 0.0)
        {
            stepAt[k] = CxAirStep(vec4(stepTau, 0.0, 0.0), vec4(0.0));
            continue;
        }
        stepAt[k] = CxAirStep(vec4(stepTau, stepT / stepW, stepFloor / stepW), vec4(tLo, tHi, stepTall / stepW, 0.0));
        if (first < 0) first = k;
        last = k;
    }

    vec4 res = vec4(0.0, 0.0, 0.0, 1.0);
    if (first >= 0)
    {
        cxClusterXY = (vec2(px) + 0.5 - uTile.xy) / max(uTile.zw, vec2(1.0));
        vec3 ambRaw = CxAirLit(uAreaAmbient, vec3(0.0), 0.0, 0.0);
        vec3 dust = CxAirCapSoft(ambRaw, CX_AIR_DUST_AMB_KNEE, CX_AIR_DUST_AMB_MAX) * CxAirFogHue();
        vec3 lit = vec3(0.0);
        vec3 sun = indoors ? vec3(0.0) : uAreaDiffuse * (CX_AIR_SUN_SHARE * CxAirPhase(dir));
        float ambLum = max(dot(uAreaAmbient, vec3(0.2126, 0.7152, 0.0722)), CX_AIR_AMB_FLOOR);
        float sunLum = dot(sun, vec3(0.2126, 0.7152, 0.0722));
        float sunCap = ambLum * CX_AIR_SUN_RATIO;
        float knee = 0.5 * sunCap;
        float over = max(sunLum - knee, 0.0);
        float eff = over > 0.0 ? knee + (sunCap - knee) * (over / (over + (sunCap - knee))) : sunLum;
        vec3 groundSun = sunLum > 1e-6 ? sun * (eff / sunLum) : sun;
        bool wantSun = !indoors && uSunCascades > 0 && dot(sun, sun) > 1e-10;
        float mistAlbedo = indoors ? CX_AIR_ALBEDO : CX_AIR_MIST_ALBEDO;
        float keep = 1.0;
        float tauSum = 0.0;
        vec3 prevLamp = vec3(0.0);
        uint prevLampCl = 0xffffffffu;
        float prevLampD = -1e9;
        bool prevLampCanReuse = false;
        for (int k = first; k <= last; k++)
        {
            vec4 sd = stepAt[k].data;
            float all = sd.x + sd.y;
            if (all <= 0.0) continue;
            float prevTau = CxAirTauCap(tauSum);
            tauSum += all;
            float stepTau = CxAirTauCap(tauSum) - prevTau;
            if (stepTau <= 0.0) continue;
            vec4 ss = stepAt[k].span;
            float span = max(ss.y - ss.x, 0.0);
            vec3 p = uEyePos + dir * sd.z;
            vec3 p0 = uEyePos + dir * ss.x;
            float estFloor = sd.w;
            float tall = ss.z;
            vec3 shP = vec3(p.xy, mix(min(p.z, estFloor + CX_AIR_SH_LIFT), p.z, tall));
            float viewD = max(-(uView * vec4(p, 1.0)).z, 1e-3);
            uint stepCl = uLightCount > 0 && uGrid.x > 0 && uGrid.y > 0 && uGrid.z > 0 ? CxCluster(viewD) : 0xffffffffu;
            vec3 lamp;
            if (prevLampCanReuse && viewD >= 14.0 && stepCl == prevLampCl && abs(viewD - prevLampD) <= 4.0)
            {
                lamp = prevLamp;
                prevLampCanReuse = false;
            }
            else
            {
                lamp = CxAirLamps(p, p0, dir, span, estFloor, tall, viewD);
                prevLamp = lamp;
                prevLampCl = stepCl;
                prevLampD = viewD;
                prevLampCanReuse = viewD >= 14.0;
            }
            float shade = indoors ? 0.0 : 1.0;
            if (wantSun)
            {
                int shSub = sd.z >= CX_AIR_SH_FAR ? 1 : clamp(int(ceil(span / CX_AIR_SH_STEP)), 1, CX_AIR_SH_MAX);
                if (shSub <= 1)
                {
                    shade = CxAirSunShadow(shP) * CxCloudShade(shP);
                }
                else
                {
                    float shSum = 0.0, shW = 0.0;
                    float topRef = max(uAirSlab.w, 0.35);
                    for (int j = 0; j < shSub; j++)
                    {
                        float tj = ss.x + span * (float(j) + 0.5) / float(shSub);
                        vec3 pj = uEyePos + dir * tj;
                        vec3 sj = vec3(pj.xy, mix(min(pj.z, estFloor + CX_AIR_SH_LIFT), pj.z, tall));
                        float wj = mix(max(1.0 - max(pj.z - estFloor, 0.0) / topRef, 0.05), 1.0, tall);
                        shSum += CxAirSunShadow(sj) * CxCloudShade(sj) * wj;
                        shW += wj;
                    }
                    shade = shSum / max(shW, 1e-5);
                }
            }
            float hf = clamp((p.z - estFloor) / max(uAirSlab.w, 0.35), 0.0, 1.0);
            // Energy-conserving vertical crest sculpting (both terms <= 1.0).
            float crestAmb = mix(0.84, 1.0, hf);
            float crestDir = mix(0.80, 1.0, hf);
            vec3 dustSun = mix(groundSun, sun, tall);
            vec3 dustLit = dust * crestAmb + (indoors ? vec3(0.0) : dustSun * (shade * CX_AIR_HAZE_SUN * crestDir)) + lamp * crestDir;
            vec3 sky = indoors ? ambRaw * crestAmb : CxAirSky(uAreaAmbient * crestAmb, groundSun * (shade * crestDir));
            vec3 mistLit = sky + lamp * crestDir;
            dustLit *= uAirPlaceTint.rgb;
            mistLit *= uAirPlaceTint.rgb;
            if (uAirPlaceTint.w > 0.0) dustLit += vec3(0.45, 0.14, 0.03) * (uAirPlaceTint.w * (1.0 - 0.6 * hf));
            vec3 dustScatter = CxAirCapSoft(CX_AIR_ALBEDO * dustLit, mix(CX_AIR_DUST_LIT_KNEE, CX_AIR_LIT_KNEE, tall), mix(CX_AIR_DUST_LIT_MAX, CX_AIR_LIT_MAX, tall));
            vec3 mistScatter = CxAirCapLit(mistAlbedo * mistLit);
            vec3 l = (sd.x * dustScatter + sd.y * mistScatter) / all;
            float trans = exp(-stepTau);
            lit += keep * (1.0 - trans) * CxFog(l, p, viewD);
            keep *= trans;
            if (keep < 0.015) break;
        }
        res = vec4(lit, clamp(keep, 0.0, 1.0));
    }

    return clamp(res, vec4(0.0), vec4(vec3(64.0), 1.0));
}

void main()
{
    ivec2 q = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(q, imageSize(uAirOut)))) return;
    imageStore(uAirOut, q, CxAirMarch(q));
}
