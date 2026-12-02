// The dust lying over a crypt's floor and the night mist over water, one invocation per CX_AIR_DIV-square block of the
// main view after the world's last pass: it marches the eye's ray through the block's middle pixel across the heights the
// air lies between (AirScene, packed by GroundMist.Pack), reads the dust and the mist there from the four nearest
// columns of the field by cx_air's profile, and stores the light each scatters on the way and the share of the surface
// it keeps -- the dust lit by the area's ambient, the mist by the ambient and, where no shadow falls on it, the sun or
// moon outdoors and by the ambient indoors, both by the lamps where the air is, and every step fogged as a surface there
// would be. cx_airdustup lays it over the HDR target at full resolution.
#version 460 core
layout(local_size_x = 16, local_size_y = 16) in;

#include "cx_pass.glsl"
#include "cx_defblk.glsl"
#include "cx_fogterms.glsl"
#include "cx_fog.glsl"
#include "cx_sunshadow.glsl"
#include "cx_air.glsl"

layout(binding = 7) uniform sampler2D uGbDepth;
layout(rgba16f, binding = 0) uniform writeonly image2D uAirOut;
layout(std430, binding = 8) readonly buffer CxLightBuf { vec4 uLights[]; };
/// The field: its corner (x, y), its side in columns and 1 while anything shows; the lowest floor and the highest top
/// the air reaches, 1 indoors and the mist's height; how far the air has travelled across the ground, metres, and how
/// far its noise has turned in place; then per column its floor, its mist's depth, its dust's depth and the height that
/// dust reaches, metres; then per column how its floor climbs along x and y, metres a metre, and how far its centre
/// lies from its floor's edge, metres.
layout(std430, binding = 12) readonly buffer CxAirBuf { vec4 uAirHead; vec4 uAirSlab; vec4 uAirWind; vec4 uAirCells[]; };
/// The air's noise, a tiling field of smooth value noise (AirNoise), sampled with repeat: bound by name, at a G-buffer
/// unit this stage leaves free.
layout(binding = 4) uniform sampler3D uAirNoise;

/// Steps along the part of the ray the air lies across, and the farthest the march looks, metres.
const int CX_AIR_STEPS = 24;
const float CX_AIR_FAR = 64.0;
/// How strongly a metre of dust per metre of path dims and scatters, per unit of the profile: the floor 10 m off a
/// standing eye stays in sight through the dust.
const float CX_AIR_SIGMA = 0.5;
/// The share of the light the dust, and an interior's mist, dim that they scatter back toward the eye: a dark floor stays dark.
const float CX_AIR_ALBEDO = 0.4;
/// The share of the sun or moon a unit of outdoor mist scatters toward the eye, over the light a floor takes from it: a
/// floor's light is the sun's irradiance over pi, a medium's 1 over 4 pi of it, times the phase.
const float CX_AIR_SUN_SHARE = 0.25;
/// The mist's phase: mostly forward with a little back, the volumetric fog's shape (cx_vfog_cs), its mean 1.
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
/// The metres one tile of the air's noise spans in its broad patches and its fine ones, and the broad's share where the
/// two are laid together; AirScene.TravelWrap is a whole number of both.
const float CX_AIR_BROAD = 24.0;
const float CX_AIR_FINE = 18.0;
const float CX_AIR_BROAD_SHARE = 0.6;
/// How far the noise thickens and thins the mist about its mean, as a share of it, and the share of its height the
/// mist's top comes down where the noise is highest: the mist lies in patches under an uneven top.
const float CX_AIR_LUMP = 1.2;
const float CX_AIR_VARY = 0.5;
/// Points along the air a ray crosses where the lamps' light is taken, and lamps of the rig each walks.
const int CX_AIR_PROBES = 4;
const int CX_AIR_LAMPS = 32;
/// The side of the block of the main view one ray stands for, pixels: AirScene.DustDiv, defined by the build and shared
/// with cx_airdustup; an override built without it takes 4.
#ifndef CX_AIR_DIV
#define CX_AIR_DIV 4
#endif

/// The group's lamps: where each stands and its reach, and its colour made linear, read once for every ray of the group.
shared vec4 sLampAt[CX_AIR_LAMPS];
shared vec3 sLampLin[CX_AIR_LAMPS];

/// The cell of column c, or a cell with no floor off the field.
vec4 CxAirCell(ivec2 c)
{
    int side = int(uAirHead.z);
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, ivec2(side)))) return vec4(-1e9, 0.0, 0.0, 0.0);
    return uAirCells[c.y * side + c.x];
}

/// The plane of column c: how its floor climbs along x and y, and how far its centre lies from its floor's edge; a
/// column off the field has none, half a column past the edge of the floor beside it.
vec4 CxAirPlane(ivec2 c)
{
    int side = int(uAirHead.z);
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, ivec2(side)))) return vec4(0.0, 0.0, -0.5, 0.0);
    return uAirCells[side * side + c.y * side + c.x];
}

/// Do neighbouring columns a and b, b one column along d from a, with planes pa and pb, blend: their floors, each run
/// along its own slope to where the two meet, one floor; or one of them has none.
bool CxAirBlends(vec4 a, vec4 pa, vec4 b, vec4 pb, vec2 d)
{
    return CxAirJoined(a.x + 0.5 * dot(pa.xy, d), b.x - 0.5 * dot(pb.xy, d), CX_AIR_STEP) || min(a.x, b.x) < CX_AIR_WALL;
}

/// The dust profile's mean over heights h give or take hz, or its value at h on a level step.
float CxAirProfile(float h, float hz, float top)
{
    return hz > 1e-4 ? CxAirDustSpan(h, hz, top) : CxAirDust(h, top);
}

/// The dust (x) and mist (y) per metre one cell centred at centre lays at p, over heights p.z give or take hz, by
/// its share w, along its floor's plane; the dust reaching tops.x of its height and the mist tops.y of the slab's.
/// None on a ray that ends in a drop below it.
vec2 CxAirLayer(vec4 cell, vec4 plane, vec2 centre, float w, vec3 p, float hz, float end, vec2 tops)
{
    if (w <= 0.0 || end < cell.x - CX_AIR_DROP) return vec2(0.0);
    float h = p.z - (cell.x + dot(plane.xy, p.xy - centre));
    return w * vec2(cell.z * CxAirProfile(h, hz, cell.w * tops.x), cell.y * CxAirProfile(h, hz, uAirSlab.w * tops.y));
}

/// The share w of a cell when it has a floor, nothing when it has none: the floored cells' shares, which the air they
/// lay is spread over, so the fade alone thins it toward a column with none.
float CxAirFloored(vec4 cell, float w)
{
    return cell.x < CX_AIR_WALL ? 0.0 : w;
}

/// The air's noise at ground point at, carried along the air's travel: its broad patches with the fine laid in (x),
/// and the fine alone (y), each 0 to 1.
vec2 CxAirNoise(vec2 at)
{
    vec2 a = at - uAirWind.xy;
    float broad = textureLod(uAirNoise, vec3(a / CX_AIR_BROAD, uAirWind.z), 0.0).r;
    float fine = textureLod(uAirNoise, vec3(a / CX_AIR_FINE, uAirWind.z + 0.5), 0.0).r;
    return vec2(mix(fine, broad, CX_AIR_BROAD_SHARE), fine);
}

/// The dust (x) and mist (y) per metre at world point p, over its heights give or take hz, on a ray that ends at height
/// end, from the four nearest columns that have a floor, faded out over the last CX_AIR_FADE metres before its
/// floor's edge along a line the fine noise frays, the mist's top coming down as it goes; the mist in the noise's patches.
vec2 CxAirAt(vec3 p, float hz, float end)
{
    vec2 q = p.xy - uAirHead.xy - 0.5;
    ivec2 c = ivec2(floor(q));
    vec2 f = q - vec2(c);
    vec4 c00 = CxAirCell(c), c10 = CxAirCell(c + ivec2(1, 0)), c01 = CxAirCell(c + ivec2(0, 1)), c11 = CxAirCell(c + ivec2(1, 1));
    vec4 p00 = CxAirPlane(c), p10 = CxAirPlane(c + ivec2(1, 0)), p01 = CxAirPlane(c + ivec2(0, 1)), p11 = CxAirPlane(c + ivec2(1, 1));
    vec2 x0 = CxAirPair(f.x, CxAirBlends(c00, p00, c10, p10, vec2(1.0, 0.0))), x1 = CxAirPair(f.x, CxAirBlends(c01, p01, c11, p11, vec2(1.0, 0.0)));
    vec2 y0 = CxAirPair(f.y, CxAirBlends(c00, p00, c01, p01, vec2(0.0, 1.0))), y1 = CxAirPair(f.y, CxAirBlends(c10, p10, c11, p11, vec2(0.0, 1.0)));
    vec4 w = vec4(x0.x * y0.x, x0.y * y1.x, x1.x * y0.y, x1.y * y1.y);
    float edge = dot(w, vec4(p00.z, p10.z, p01.z, p11.z));
    if (edge <= 0.0) return vec2(0.0);
    vec2 n = CxAirNoise(p.xy);
    float fade = clamp((edge - CX_AIR_RAGGED * n.y) / CX_AIR_FADE, 0.0, 1.0);
    if (fade <= 0.0) return vec2(0.0);
    float floored = CxAirFloored(c00, w.x) + CxAirFloored(c10, w.y) + CxAirFloored(c01, w.z) + CxAirFloored(c11, w.w);
    if (floored <= 0.0) return vec2(0.0);
    vec2 tops = vec2(1.0, mix(CX_AIR_LOW, 1.0, fade) * (1.0 - CX_AIR_VARY * n.x));
    vec2 o = uAirHead.xy + vec2(c) + 0.5;
    vec2 air = CxAirLayer(c00, p00, o, w.x, p, hz, end, tops) + CxAirLayer(c10, p10, o + vec2(1.0, 0.0), w.y, p, hz, end, tops)
             + CxAirLayer(c01, p01, o + vec2(0.0, 1.0), w.z, p, hz, end, tops) + CxAirLayer(c11, p11, o + vec2(1.0, 1.0), w.w, p, hz, end, tops);
    return fade / floored * vec2(air.x, air.y * max(1.0 + CX_AIR_LUMP * (2.0 * n.x - 1.0), 0.0));
}

/// The share of its light a lamp of reach pr.w lays at world point at: the lit stage's own falloff over the engine's
/// attenuation pair, its master gain and light.binreach's window, with no surface to turn toward the lamp.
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

/// The light the lamps of the rig lay on air at world point at, each colour made linear as the lights take it.
vec3 CxAirLamps(vec3 at)
{
    vec3 lamps = vec3(0.0);
    int n = min(uLightCount, CX_AIR_LAMPS);
    // ponytail: no wall shades a lamp here, so a lamp past a wall lights this side's air too; a cube tap per lamp lifts it
    for (int i = 0; i < n; i++)
        lamps += sLampLin[i] * CxAirLamp(sLampAt[i], at);
    return lamps * uDayDim;
}

/// Henyey-Greenstein at cosine c, scaled so its mean over the sphere is 1.
float CxAirHg(float c, float g)
{
    float d = max(1.0 + g * g - 2.0 * g * c, 1e-4);
    return (1.0 - g * g) / (d * sqrt(d));
}

/// The mist's phase for the sun or moon seen along dir, the eye's ray.
float CxAirPhase(vec3 dir)
{
    float c = dot(uAreaDir, dir);
    return mix(CxAirHg(c, CX_AIR_PHASE_G), CxAirHg(c, CX_AIR_BACK_G), CX_AIR_BACK_W);
}

/// The step offset block q reads its columns at, 0 to 1: interleaved gradient noise, so neighbouring blocks read
/// the floor's columns at different places along their rays and the steps' rings break into an even grain.
float CxAirJitter(ivec2 q)
{
    return fract(52.9829189 * fract(dot(vec2(q), vec2(0.06711056, 0.00583715))));
}

/// The air over block q: the light it adds (rgb) and the share of the surface behind it it keeps (a).
vec4 CxAirMarch(ivec2 q)
{
    if (uAirHead.w < 0.5) return vec4(0.0, 0.0, 0.0, 1.0);
    ivec2 px = min(q * CX_AIR_DIV + CX_AIR_DIV / 2, uRect.zw - 1);
    float d = texelFetch(uGbDepth, px + uRect.xy, 0).r;
    vec4 w = uInvVp * vec4(2.0 * (vec2(px) + 0.5) / vec2(uRect.zw) - 1.0, d, 1.0);
    vec3 surf = w.xyz / w.w;
    vec3 ray = surf - uEyePos;
    float len = min(length(ray), CX_AIR_FAR);
    if (len <= 0.0) return vec4(0.0, 0.0, 0.0, 1.0);
    vec3 dir = normalize(ray);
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
    vec2 tau[CX_AIR_STEPS];
    int first = -1, last = -1;
    for (int k = 0; k < CX_AIR_STEPS; k++)
    {
        vec2 at = uEyePos.xy + dir.xy * (t0 + dl * (float(k) + jitter));
        float z = uEyePos.z + dir.z * (t0 + dl * (float(k) + 0.5));
        tau[k] = CxAirAt(vec3(at, z), hz, surf.z) * (CX_AIR_SIGMA * dl);
        if (tau[k].x + tau[k].y <= 0.0) continue;
        if (first < 0) first = k;
        last = k;
    }
    if (first < 0) return vec4(0.0, 0.0, 0.0, 1.0);
    float span = float(last - first);
    vec3 probe[CX_AIR_PROBES];
    for (int i = 0; i < CX_AIR_PROBES; i++)
        probe[i] = CxAirLamps(uEyePos + dir * (t0 + dl * (float(first) + span * float(i) / float(CX_AIR_PROBES - 1) + 0.5)));
    bool indoors = uAirSlab.z > 0.5;
    vec3 dust = CxAirLit(uAreaAmbient, vec3(0.0), 0.0, 0.0), lit = vec3(0.0);
    vec3 sun = indoors ? vec3(0.0) : uAreaDiffuse * (CX_AIR_SUN_SHARE * CxAirPhase(dir));
    float mistAlbedo = indoors ? CX_AIR_ALBEDO : 1.0;
    float keep = 1.0;
    for (int k = first; k <= last; k++)
    {
        float all = tau[k].x + tau[k].y;
        if (all <= 0.0) continue;
        float s = span > 0.0 ? float(k - first) / span * float(CX_AIR_PROBES - 1) : 0.0;
        int i = min(int(s), CX_AIR_PROBES - 2);
        vec3 lamp = mix(probe[i], probe[i + 1], s - float(i));
        vec3 p = uEyePos + dir * (t0 + dl * (float(k) + 0.5));
        float shade = indoors || tau[k].y <= 0.0 ? 0.0 : CxSunShadow(p, uAreaDir, 1.0, 1.0);
        vec3 sky = indoors ? dust : CxAirSky(uAreaAmbient, sun * shade);
        vec3 l = (tau[k].x * CX_AIR_ALBEDO * (dust + lamp) + tau[k].y * mistAlbedo * (sky + lamp)) / all;
        lit += keep * (1.0 - exp(-all)) * CxFog(l, p, -(uView * vec4(p, 1.0)).z);
        keep *= exp(-all);
    }
    return vec4(lit, keep);
}

void main()
{
    uint l = gl_LocalInvocationIndex;
    if (int(l) < min(uLightCount, CX_AIR_LAMPS))
    {
        sLampAt[l] = uLights[l * 2u];
        sLampLin[l] = pow(max(uLights[l * 2u + 1u].rgb, vec3(0.0)), vec3($SRGB$));
    }
    barrier();
    ivec2 q = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(q, imageSize(uAirOut)))) return;
    imageStore(uAirOut, q, CxAirMarch(q));
}
