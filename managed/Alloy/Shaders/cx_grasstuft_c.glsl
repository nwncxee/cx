// The frame's own answers for every tuft of blades the scatter kept, one invocation each: a tuft is some fifty vertices,
// and what it stands on, what shades it and what pushes it are the same for all of them. Runs each frame over the
// records in place, which a still camera leaves standing (cx_grasstuft.glsl has the layout).
#version 460 core
layout(local_size_x = 64) in;
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
#include "cx_grasstuft.glsl"
#include "cx_gbladebuf.glsl"
layout(std430, binding = 15) readonly buffer CxGrassInst { vec4 uGrassInst[]; };
layout(std430, binding = 12) readonly buffer CxGrassCount { uint uGrassCount[]; };   // DrawArraysIndirectCommand each
layout(std430, binding = 13) writeonly buffer CxGrassTuftOut { uint uTuftOut[]; };
uniform mat4 uVP;
uniform sampler2D uPushTex;
uniform float uPushGain;
uniform vec3 uPushWindow;
uniform sampler2D uTerrain;    // the colour of the ground seen from above, and how high it lies (cx_ground_f)
uniform vec4 uTerrainAt;       // xy its corner, z 1 / its side, w how far the grass takes its colour
uniform vec2 uTerrainZ;        // x the height alpha 0 stands for, y the metres alpha 1 stands over it
uniform int uVLit;
uniform int uLit;
uniform vec2 uSnow;            // y = winter look
uniform vec4 uLook;            // z rain wetness where the map has not reached
uniform float uShade;          // past this, the sun's shadow is asked once per tuft, here (cx_grassshade.glsl)
#include "cx_pass.glsl"
#include "cx_impulses.glsl"
#define CX_SKY_VIEW 1
#include "cx_skyview.glsl"
#include "cx_border.glsl"
#include "cx_wx_map.glsl"
vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1   // CX-188: cx_lightfrag's slimmed walk -- not a baked receiver, one shadow tap per light
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_grassshade.glsl"
#include "cx_wx_edge.glsl"
#include "cx_fog.glsl"
const float CX_KH_PUNCH = 0.3, CX_KH_SIZE = 12.5;   // cx_keyhole.glsl's own

// cx_keyhole.glsl's aperture, asked once per tuft at its root: a tuft is punched out whole or not at all,
// which keeps the fragment stage free of discard (and so of the early-Z it would cost).
bool CxBladeKeyholed(vec3 root, vec4 clip)
{
    float depth = clip.w;
    float off = depth - uKeyholeCam.x + (90.0 - uKeyholeCam.y) / 45.0;
    if (off >= 0.0 || depth <= 0.0) return false;
    float r = clamp((uKeyholeDia.y - uKeyholeDia.x) * uKeyholeDia.x * CX_KH_SIZE / depth + uKeyholeDia.x,
                    uKeyholeDia.x, uKeyholeDia.y);
    vec2 cv = clip.xy / clip.w;
    if (uPixel.x < uPixel.y) cv.x *= uPixel.z; else cv.y /= uPixel.z;
    float lvl = 1.0 - dot(cv, cv) / (r * r) + 0.5 / off;
    lvl *= clamp(root.z + 0.5 - uKeyholeDia.z - uPlayerPos.z, 0.0, 1.0);
    return lvl >= CX_KH_PUNCH;
}

// The ground's colour at `root`, display space, and in w how far it is to be believed: the map holds the highest solid
// surface, so where something stands over the grass its neighbours are asked, and where they are covered too nothing is known.
vec4 CxTerrain(vec3 root)
{
    vec2 uv = (root.xy - uTerrainAt.xy) * uTerrainAt.z, edge = min(uv, 1.0 - uv);
    float inside = smoothstep(0.0, 0.04, min(edge.x, edge.y));
    if (uTerrainAt.w <= 0.0 || inside <= 0.0) return vec4(0.0);
    vec2 px = 1.5 / vec2(textureSize(uTerrain, 0));
    const vec2 at[5] = vec2[](vec2(0.0), vec2(1.0, 0.4), vec2(-1.0, -0.4), vec2(-0.4, 1.0), vec2(0.4, -1.0));
    vec4 sum = vec4(0.0);
    for (int k = 0; k < 5 && sum.w < 0.5; k++)
    {
        vec4 g = textureLod(uTerrain, uv + at[k] * px, 0.0);
        float off = abs(uTerrainZ.x + g.a * uTerrainZ.y - root.z);
        sum += vec4(g.rgb, 1.0) * (g.a > 0.0 ? 1.0 - smoothstep(0.7, 1.6, off) : 0.0);
    }
    return sum.w > 0.0 ? vec4(sum.rgb / sum.w, min(sum.w * 2.0, 1.0) * inside * uTerrainAt.w) : vec4(0.0);
}

// The light a far tuft of the record at `at` is drawn in, past the sun's: words 3 to 7, the terms of cx_gblade_fmain taken
// half way up it. In `shade` what an area's border leaves of the sun.
void CxTuftLight(uint at, vec3 root, vec3 N, vec4 ground, out float shade)
{
    vec4 param = uGrassInst[at * 3u + 1u];
    vec3 P = root + vec3(0.0, 0.0, 0.4 * param.x);
    vec4 clip = uVP * vec4(P, 1.0);
    vec3 lamps = vec3(0.0);
    if (uVLit != 0 && uLit != 0)
    {
        cxClusterXY = (clip.xy / max(clip.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
        cxRecvShadow = 0.0;
        lamps = CxClusteredDiffuse(P, N, clip.w);
    }
    uint mat = uint(param.y + 0.5) >> 2u;
    vec3 dif = mix(CxGrassMat(mat, 2).rgb, vec3(1.0), ground.w), amb = mix(CxGrassMat(mat, 3).rgb, vec3(1.0), ground.w);
    vec3 light = CxLitFloor(uAreaAmbient * amb * CxSkyView(P, CX_SKY_UP) + lamps * dif);

    float wet = 0.0, open = uSnow.y > 0.0 ? CxSnowOpen(P, vec3(0.0, 0.0, 1.0), 1.0, uCoverEsmP.z > 0.5) : 0.0;
    if (uWxMapXf.w > 0.0 || uLook.z > 0.0)
    {
        vec4 wx = CxWetMap(P.xy);
        bool mapped = CxWetMapped(wx);
        float base = mapped ? wx.x * uWxMapXf.w : uLook.z;
        if (base > 0.0) wet = clamp(base * CxWetOpenFast(P, vec3(0.0, 0.0, 1.0), mapped ? CxWetShelter(wx, P.z) : 1.0), 0.0, 1.0);
    }

    // CxFog in its two steps: the ramp's mix, which is one of display colours, then the volume's
    float ramp = CxVFogWhole() ? 0.0 : CxFogRamp(P, clip.w);
    vec3 fog = pow(max(CxFogColourLin(P, ramp), vec3(0.0)), vec3(1.0 / $SRGB$));
    vec4 vol = CxVFogOn() ? CxVFogAt(P) : vec4(0.0, 0.0, 0.0, 1.0);

    shade = 1.0;
    if (uBorderBox.z > 0.5 && CxBorderDist(P) > 0.0)
    {
        vec3 mul;
        float spec, haze;
        CxBorderTerms(P, mul, spec, haze);
        light *= mul;
        shade = min(dot(mul, vec3(0.3, 0.59, 0.11)), 1.0);
        vol = vec4(vol.rgb + CxBorderHaze(vec3(0.0), haze) * vol.a, vol.a * (1.0 - haze));
    }

    uint o = at * CX_TUFT_RECV;
    uTuftOut[o + 3u] = packHalf2x16(light.rg);
    uTuftOut[o + 4u] = packHalf2x16(vec2(light.b, 0.0)) | packUnorm4x8(vec4(0.0, 0.0, wet, open));
    uTuftOut[o + 5u] = packUnorm4x8(vec4(fog, ramp));
    uTuftOut[o + 6u] = packHalf2x16(vol.rg);
    uTuftOut[o + 7u] = packHalf2x16(vol.ba);
}

void main()
{
    // the near region's records, then the far one's, each filled from its start
    uint at = gl_GlobalInvocationID.x, split = uGrassCount[7];
    bool far = at >= split;
    if (at - (far ? split : 0u) >= uGrassCount[far ? 5 : 1]) return;
    vec3 root = uGrassInst[at * 3u].xyz, N = uGrassInst[at * 3u + 2u].xyz;
    float dist = distance(uEyePos, root);

    // Past uShade the fragment stage stops its cascade taps and reads this instead: the ground's own shade at
    // the root, on the ground's sun-facing side (cx_grassshade.glsl). One answer for the whole tuft.
    float sun = 1.0;
    if (dist > CX_GRASS_SHADE_LO * uShade)
        sun = CxSunShadow(root, faceforward(N, -uAreaDir, N), 1.0, abs(dot(N, uAreaDir)));

    vec2 push = vec2(0.0), puv = (root.xy - uPushWindow.xy) * uPushWindow.z;
    float press = 0.0;
    if (uPushGain > 0.0 && puv.x > 0.0 && puv.y > 0.0 && puv.x < 1.0 && puv.y < 1.0)
    {
        vec4 field = textureLod(uPushTex, puv, 0.0);
        push = (field.rg * 2.0 - 1.0) * uPushGain;
        press = min(field.b * uPushGain, 0.9);
    }
    float flat_ = 0.0, flatPrev = 0.0;
    vec2 imp = CxImpGrassPush(root, false, flat_), impPrev = CxImpGrassPush(root, true, flatPrev);
    press = max(press, flat_);

    uint o = at * CX_TUFT_RECV;
    vec4 ground = CxTerrain(root);
    float shade = 1.0;
    if (far) CxTuftLight(at, root, N, ground, shade);
    else uTuftOut[o + 3u] = packHalf2x16(impPrev - imp);
    uTuftOut[o] = packUnorm4x8(ground);
    uTuftOut[o + 1u] = packUnorm4x8(vec4(sun * shade, press, CxImpGustMask(root), CxBladeKeyholed(root, uVP * vec4(root, 1.0)) ? 1.0 : 0.0));
    uTuftOut[o + 2u] = packHalf2x16(push + imp);
}
