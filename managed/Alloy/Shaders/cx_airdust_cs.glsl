// The dust lying over a crypt's floor, sunlit forest haze, and night mist over water: marched one invocation per
// CX_AIR_DIV-square block of the main view, domain-warped and wind-sheared by the area's wind and local walkmesh
// flow, sculpted along vertical crests with energy conservation, lit by clustered shadowed lamps and sunlit haze,
// and stabilized by depth-gated temporal reprojection.
#version 460 core
layout(local_size_x = 16, local_size_y = 16) in;

#include "cx_pass.glsl"
#include "cx_defblk.glsl"
#include "cx_fogterms.glsl"
#include "cx_fog.glsl"
vec2 cxClusterXY = vec2(0.0);
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_air.glsl"

layout(binding = 7) uniform sampler2D uGbDepth;
layout(rgba16f, binding = 0) uniform writeonly image2D uAirOut;
layout(r32f, binding = 1) uniform writeonly image2D uAirDepthOut;
layout(std430, binding = 12) readonly buffer CxAirBuf { vec4 uAirHead; vec4 uAirSlab; vec4 uAirWind; vec4 uAirCells[]; };
layout(binding = 4) uniform sampler3D uAirNoise;
layout(binding = 5) uniform sampler2D uAirPrev;
layout(binding = 9) uniform sampler2D uAirPrevDepth;

uniform mat4 uPrevVP;
uniform int uAirFrame;
uniform int uAirHistValid;
uniform vec4 uAirWindDir;   // xy = unit wind dir, z = wind speed (m/s), w = ambient wave strength
uniform int uAirHidden[32]; // bit x of row y set where interior tile (x, y) is dark (blank wall or fog-of-war)
uniform ivec3 uAirTiles;    // xy = interior tile grid size (0 = mask off), z = 1 when outside grid is dark

/// Steps along the part of the ray the air lies across, and the farthest the march looks, metres.
const int CX_AIR_STEPS = 16;
const float CX_AIR_FAR = 64.0;
/// How strongly a metre of dust per metre of path dims and scatters, per unit of the profile.
const float CX_AIR_SIGMA = 0.5;
/// The share of the light the dust, and an interior's mist, dim that they scatter back toward the eye.
const float CX_AIR_ALBEDO = 0.4;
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
/// Points along the air a ray crosses where the lamps' light is taken, and lamps of the rig each walks.
const int CX_AIR_PROBES = 4;
const int CX_AIR_LAMPS = 32;
#ifndef CX_AIR_DIV
#define CX_AIR_DIV 4
#endif

shared vec4 sLampAt[CX_AIR_LAMPS];
shared vec3 sLampLin[CX_AIR_LAMPS];
shared int sLampSlot[CX_AIR_LAMPS];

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

vec2 CxAirLayer(vec4 cell, vec4 plane, vec2 centre, float w, vec3 p, float hz, float end, vec2 tops)
{
    if (w <= 0.0 || end < cell.x - CX_AIR_DROP) return vec2(0.0);
    float h = p.z - (cell.x + dot(plane.xy, p.xy - centre));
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

vec2 CxAirAt(vec3 p, float hz, float end, out float floorZ)
{
    floorZ = 0.0;
    vec2 q = p.xy - uAirHead.xy - 0.5;
    ivec2 c = ivec2(floor(q));
    vec2 f = q - vec2(c);
    vec4 c00 = CxAirCell(c), c10 = CxAirCell(c + ivec2(1, 0)), c01 = CxAirCell(c + ivec2(0, 1)), c11 = CxAirCell(c + ivec2(1, 1));
    if (uAirSlab.z > 0.5)
    {
        float hereFloor = f.y < 0.5 ? (f.x < 0.5 ? c00.x : c10.x) : (f.x < 0.5 ? c01.x : c11.x);
        if (hereFloor < CX_AIR_WALL || CxAirDarkTile(p.xy)) return vec2(0.0);
    }
    vec4 p00 = CxAirPlane(c), p10 = CxAirPlane(c + ivec2(1, 0)), p01 = CxAirPlane(c + ivec2(0, 1)), p11 = CxAirPlane(c + ivec2(1, 1));
    vec2 x0 = CxAirPair(f.x, CxAirBlends(c00, p00, c10, p10, vec2(1.0, 0.0))), x1 = CxAirPair(f.x, CxAirBlends(c01, p01, c11, p11, vec2(1.0, 0.0)));
    vec2 y0 = CxAirPair(f.y, CxAirBlends(c00, p00, c01, p01, vec2(0.0, 1.0))), y1 = CxAirPair(f.y, CxAirBlends(c10, p10, c11, p11, vec2(0.0, 1.0)));
    vec4 w = vec4(x0.x * y0.x, x0.y * y1.x, x1.x * y0.y, x1.y * y1.y);
    float edge = dot(w, vec4(p00.z, p10.z, p01.z, p11.z));
    if (edge <= 0.0) return vec2(0.0);

    float floored = CxAirFloored(c00, w.x) + CxAirFloored(c10, w.y) + CxAirFloored(c01, w.z) + CxAirFloored(c11, w.w);
    if (floored <= 0.0) return vec2(0.0);
    if (c00.z + c10.z + c01.z + c11.z + c00.y + c10.y + c01.y + c11.y <= 0.0) return vec2(0.0);

    float maxFloor = max(max(c00.x, c10.x), max(c01.x, c11.x));
    float maxTop = max(max(max(c00.w, c10.w), max(c01.w, c11.w)), uAirSlab.w);
    if (p.z - hz >= maxFloor + maxTop + 0.75) return vec2(0.0);
    float minFloor = min(min(c00.x > CX_AIR_WALL ? c00.x : 1e9, c10.x > CX_AIR_WALL ? c10.x : 1e9),
                         min(c01.x > CX_AIR_WALL ? c01.x : 1e9, c11.x > CX_AIR_WALL ? c11.x : 1e9));
    if (p.z + hz <= minFloor - 0.75 || end < minFloor - CX_AIR_DROP) return vec2(0.0);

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

    float hAbove = max(p.z - baseFloor, 0.0);
    vec2 n = vec2(CxAirNoise(travelled, f1, flow, hAbove), f1.r);

    vec2 tops = vec2(mix(0.85, 1.0, fade) * (1.0 - 0.25 * CX_AIR_VARY * n.y), mix(CX_AIR_LOW, 1.0, fade) * (1.0 - CX_AIR_VARY * n.x));
    vec2 o = uAirHead.xy + vec2(c) + 0.5;
    vec2 air = CxAirLayer(c00, p00, o, w.x, p, hz, end, tops) + CxAirLayer(c10, p10, o + vec2(1.0, 0.0), w.y, p, hz, end, tops)
             + CxAirLayer(c01, p01, o + vec2(0.0, 1.0), w.z, p, hz, end, tops) + CxAirLayer(c11, p11, o + vec2(1.0, 1.0), w.w, p, hz, end, tops);

    float scale = fade / floored;
    float dustD = air.x * scale * max(1.0 + CX_AIR_DUST_LUMP * (2.0 * n.x - 1.0), 0.15);
    float mistD = air.y * scale * max(1.0 + CX_AIR_LUMP * (2.0 * n.x - 1.0), 0.0);
    return vec2(dustD, mistD);
}

float CxAirLamp(vec4 pr, vec3 at)
{
    vec3 d = pr.xyz - at;
    float f2 = dot(d, d) / max(pr.w * pr.w, 1e-8);
    if (f2 >= 1.0) return 0.0;
    float fade = 1.0 - f2;
    if (uReach > 0.0)
    {
        float r2 = uReach * uReach;
        if (f2 > r2) return 0.0;
        fade *= min((r2 - f2) / (r2 * 0.3), 1.0);
    }
    vec2 pair = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    return uFalloff.x * fade / (pair.x + pair.y * f2);
}

vec3 CxAirLamps(vec3 at, float viewDepth)
{
    vec3 lamps = vec3(0.0);
    int bestSlot = -1;
    float bestLum = 0.0;
    vec3 bestLight = vec3(0.0);
    vec3 bestPos = vec3(0.0);
    int n = min(uLightCount, CX_AIR_LAMPS);
    for (int i = 0; i < n; i++)
    {
        float att = CxAirLamp(sLampAt[i], at);
        if (att <= 1e-4) continue;
        vec3 contrib = sLampLin[i] * att;
        lamps += contrib;
        int slot = sLampSlot[i];
        if (slot >= 0 && slot < uLocalCubes)
        {
            float lum = dot(contrib, vec3(0.2126, 0.7152, 0.0722));
            if (lum > bestLum)
            {
                bestLum = lum;
                bestSlot = slot;
                bestLight = contrib;
                bestPos = sLampAt[i].xyz;
            }
        }
    }
    if (bestSlot >= 0)
    {
        vec3 d = bestPos - at;
        float l = length(d);
        vec3 L = l > 1e-4 ? d / l : vec3(0.0, 0.0, 1.0);
        float sh = mix(uLocalFloor, 1.0, CxLocalShadowQ(bestSlot, at, L, 1.0, 0.0, viewDepth, false));
        lamps -= bestLight * (1.0 - sh);
    }
    return lamps * uDayDim;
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

float CxAirJitter(ivec2 q)
{
    ivec2 jq = uAirHistValid != 0 ? q + ivec2(uAirFrame * 5, uAirFrame * 7) : q;
    return fract(52.9829189 * fract(dot(vec2(jq), vec2(0.06711056, 0.00583715))));
}

vec4 CxAirMarch(ivec2 q, out float outDepth)
{
    ivec2 px = min(q * CX_AIR_DIV + CX_AIR_DIV / 2, uRect.zw - 1);
    float d = texelFetch(uGbDepth, px + uRect.xy, 0).r;
    outDepth = d;
    bool indoors = uAirSlab.z > 0.5;
    if (uAirHead.w < 0.5) return vec4(0.0, 0.0, 0.0, 1.0);

    vec4 w = uInvVp * vec4(2.0 * (vec2(px) + 0.5) / vec2(uRect.zw) - 1.0, d, 1.0);
    vec3 surf = w.xyz / w.w;
    vec3 ray = surf - uEyePos;
    float rayLen = length(ray);
    float len = min(rayLen, CX_AIR_FAR);
    if (len <= 0.0) return vec4(0.0, 0.0, 0.0, 1.0);
    vec3 dir = ray / max(rayLen, 1e-6);

    float t0 = 0.0, t1 = len;
    if (abs(dir.z) > 1e-6)
    {
        float ta = (uAirSlab.x - uEyePos.z) / dir.z, tb = (uAirSlab.y - uEyePos.z) / dir.z;
        t0 = max(t0, min(ta, tb));
        t1 = min(t1, max(ta, tb));
    }
    else if (uEyePos.z < uAirSlab.x || uEyePos.z > uAirSlab.y) return vec4(0.0, 0.0, 0.0, 1.0);
    if (t1 <= t0) return vec4(0.0, 0.0, 0.0, 1.0);

    float dl = (t1 - t0) / float(CX_AIR_STEPS), hz = 0.5 * abs(dir.z) * dl, jitter = CxAirJitter(q);
    float endZ = d > 0.0 ? surf.z : 1e9;
    vec2 tau[CX_AIR_STEPS];
    int first = -1, last = -1;
    float firstFloor = 0.0, lastFloor = 0.0;
    for (int k = 0; k < CX_AIR_STEPS; k++)
    {
        vec2 at = uEyePos.xy + dir.xy * (t0 + dl * (float(k) + jitter));
        float z = uEyePos.z + dir.z * (t0 + dl * (float(k) + 0.5));
        float stepFloor;
        tau[k] = CxAirAt(vec3(at, z), hz, endZ, stepFloor) * (CX_AIR_SIGMA * dl);
        if (tau[k].x + tau[k].y <= 0.0) continue;
        if (first < 0)
        {
            first = k;
            firstFloor = stepFloor;
        }
        last = k;
        lastFloor = stepFloor;
    }

    vec4 res = vec4(0.0, 0.0, 0.0, 1.0);
    if (first >= 0)
    {
        float span = float(last - first);
        vec3 probe[CX_AIR_PROBES];
        for (int i = 0; i < CX_AIR_PROBES; i++)
        {
            vec3 prPos = uEyePos + dir * (t0 + dl * (float(first) + span * float(i) / float(CX_AIR_PROBES - 1) + 0.5));
            float viewD = max(-(uView * vec4(prPos, 1.0)).z, 1e-3);
            probe[i] = CxAirLamps(prPos, viewD);
        }
        vec3 p0 = uEyePos + dir * (t0 + dl * (float(first) + 0.5));
        float sun0 = indoors ? 0.0 : CxSunShadow(p0, uAreaDir, 1.0, 1.0);
        float sun1 = sun0;
        if (!indoors && last > first)
        {
            vec3 p1 = uEyePos + dir * (t0 + dl * (float(last) + 0.5));
            sun1 = CxSunShadow(p1, uAreaDir, 1.0, 1.0);
        }
        vec3 dust = CxAirLit(uAreaAmbient, vec3(0.0), 0.0, 0.0), lit = vec3(0.0);
        vec3 sun = indoors ? vec3(0.0) : uAreaDiffuse * (CX_AIR_SUN_SHARE * CxAirPhase(dir));
        float mistAlbedo = indoors ? CX_AIR_ALBEDO : 1.0;
        float keep = 1.0;
        for (int k = first; k <= last; k++)
        {
            float all = tau[k].x + tau[k].y;
            if (all <= 0.0) continue;
            float tFrac = span > 0.0 ? float(k - first) / span : 0.0;
            float s = tFrac * float(CX_AIR_PROBES - 1);
            int i = min(int(s), CX_AIR_PROBES - 2);
            vec3 lamp = mix(probe[i], probe[i + 1], s - float(i));
            float shade = indoors ? 0.0 : mix(sun0, sun1, tFrac);
            vec3 p = uEyePos + dir * (t0 + dl * (float(k) + 0.5));
            float estFloor = mix(firstFloor, lastFloor, tFrac);
            float hf = clamp((p.z - estFloor) / max(uAirSlab.w, 0.35), 0.0, 1.0);
            // Energy-conserving vertical crest sculpting (both terms <= 1.0).
            float crestAmb = mix(0.84, 1.0, hf);
            float crestDir = mix(0.60, 1.0, hf);
            vec3 dustLit = dust * crestAmb + (indoors ? vec3(0.0) : sun * (shade * CX_AIR_HAZE_SUN * crestDir)) + lamp * crestDir;
            vec3 sky = indoors ? dust * crestAmb : CxAirSky(uAreaAmbient * crestAmb, sun * (shade * crestDir));
            vec3 mistLit = sky + lamp * crestDir;
            vec3 l = (tau[k].x * CX_AIR_ALBEDO * dustLit + tau[k].y * mistAlbedo * mistLit) / all;
            lit += keep * (1.0 - exp(-all)) * CxFog(l, p, -(uView * vec4(p, 1.0)).z);
            keep *= exp(-all);
        }
        res = vec4(lit, clamp(keep, 0.0, 1.0));
    }

    if (uAirHistValid != 0)
    {
        vec3 reproj = rayLen > CX_AIR_FAR ? uEyePos + dir * CX_AIR_FAR : surf;
        vec4 prevClip = uPrevVP * vec4(reproj, 1.0);
        if (prevClip.w > 1e-4)
        {
            vec2 prevUv = (prevClip.xy / prevClip.w) * 0.5 + 0.5;
            if (all(greaterThanEqual(prevUv, vec2(0.0))) && all(lessThan(prevUv, vec2(1.0))))
            {
                ivec2 prevSz = textureSize(uAirPrev, 0);
                vec2 pCoord = (prevUv * vec2(uRect.zw) - (float(CX_AIR_DIV / 2) + 0.5)) / float(CX_AIR_DIV);
                ivec2 pb = ivec2(floor(pCoord));
                vec2 pf = clamp(pCoord - vec2(pb), vec2(0.0), vec2(1.0));
                ivec2 p0 = clamp(pb, ivec2(0), prevSz - 1);
                ivec2 p1 = clamp(pb + 1, ivec2(0), prevSz - 1);
                ivec2 p2 = ivec2(p1.x, p0.y), p3 = ivec2(p0.x, p1.y);
                vec4 pd = vec4(texelFetch(uAirPrevDepth, p0, 0).r, texelFetch(uAirPrevDepth, p2, 0).r,
                               texelFetch(uAirPrevDepth, p3, 0).r, texelFetch(uAirPrevDepth, p1, 0).r);
                vec4 rel = abs(pd - d) / max(max(pd, vec4(d)), vec4(1e-6));
                vec4 bw = vec4((1.0 - pf.x) * (1.0 - pf.y), pf.x * (1.0 - pf.y),
                               (1.0 - pf.x) * pf.y, pf.x * pf.y) * step(rel, vec4(0.025));
                float bsum = bw.x + bw.y + bw.z + bw.w;
                if (bsum > 1e-4)
                {
                    vec4 hist = (bw.x * texelFetch(uAirPrev, p0, 0) + bw.y * texelFetch(uAirPrev, p2, 0)
                               + bw.z * texelFetch(uAirPrev, p3, 0) + bw.w * texelFetch(uAirPrev, p1, 0)) / bsum;
                    float hWeight = 0.55 * bsum * (1.0 - smoothstep(0.03, 0.14, abs(hist.a - res.a)));
                    res = mix(res, hist, hWeight);
                }
            }
        }
    }
    return clamp(res, vec4(0.0), vec4(vec3(64.0), 1.0));
}

void main()
{
    uint l = gl_LocalInvocationIndex;
    if (int(l) < min(uLightCount, CX_AIR_LAMPS))
    {
        sLampAt[l] = uLights[l * 2u];
        vec4 cc = uLights[l * 2u + 1u];
        sLampLin[l] = pow(max(cc.rgb, vec3(0.0)), vec3($SRGB$));
        sLampSlot[l] = CxLightSlot(int(cc.w));
    }
    barrier();
    ivec2 q = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(q, imageSize(uAirOut)))) return;
    float surfD;
    vec4 air = CxAirMarch(q, surfD);
    imageStore(uAirOut, q, air);
    imageStore(uAirDepthOut, q, vec4(surfD, 0.0, 0.0, 0.0));
}
