#version 460 core
// CX-24: the grass scatter. One workgroup per visible patch; each lane walks the patch's tufts, drops
// the ones whose hashed rank is past the distance ladder's keep (before touching the face, so a far patch's
// thinned-out majority costs a hash each), regenerates the survivors from their face's seed -- nothing is
// baked -- culls them, and appends each to its draw: a tuft of procedural blades near (command 0) or far (1),
// or its material's alpha-tested cards (2 + slot). The record is the card stage's instance layout (iPos, iParam) plus
// the ground's normal and the blade's fade (iNrm). A patch too big for one workgroup is split across Y.
layout(local_size_x = 64) in;
layout(std430, binding = 8) readonly buffer CxGrassFaces { vec4 uFace[]; };      // 3 per face
layout(std430, binding = 9) readonly buffer CxGrassPatches { uvec4 uPatch[]; };  // 2 per visible patch
#include "cx_gbladebuf.glsl"
layout(std430, binding = 10) writeonly buffer CxGrassOut { vec4 uOut[]; };
layout(std430, binding = 11) buffer CxGrassCmd { uint uCmd[]; };                  // DrawArraysIndirectCommand each
const uint CX_GRASS_RECV = 3u;  // GrassField.InstFloats / 4
uniform vec4 uPlanes[6];
uniform vec3 uEyePos;
uniform vec4 uLod;             // x full-density radius, y keep floor
uniform vec2 uFade;            // (fade start, cut-off) in world units
uniform float uSnowThin;       // share of blades gone under snow, by rank
uniform int uClamp;            // > 0: the pass that clamps each command's count to its region, over this many materials
uniform float uNear;           // blades nearer than this take the full-detail strip
uniform vec2 uClump;           // x the size of a patch of like tufts (world units), y how far patches differ 0..1
uniform float uTuftKeep;       // how much longer a tuft of blades stands than a card: it thins inside first
uniform ivec2 uBladeCap;       // records the near and far blade regions hold
uniform sampler2D uPushTex;
uniform vec3 uPushWindow;
uniform vec2 uSnowLies;        // x snow cover 0..1, y how uneven it lies
uniform mat4 uCoverVp;         // world -> the cover view, and the snow shelter field over it (cx_wx_edge)
uniform vec4 uCoverEsmP;
uniform sampler2D uCoverEsm;
layout(binding = 24) uniform sampler2D uWxNoise;   // the weather noise tile, 32 m (cx_wx_lib)
#include "cx_wx_shape.glsl"
#include "cx_wx_snowmap.glsl"

uint CxHash(uint x) { x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16; return x; }
float CxRnd(inout uint st) { st = CxHash(st + 0x9e3779b9u); return float(st >> 8) * (1.0 / 16777216.0); }
// GrassField.Keep, character for character
float CxGrassKeep(float d) { if (d <= uLod.x) return 1.0; float r = uLod.x / d; return max(uLod.y, r * r); }

// A smooth 0..1 over cells of one world unit: what neighbouring tufts have in common.
float CxPatchCorner(ivec2 c)
{
    return float(CxHash(uint(c.x) * 73856093u ^ uint(c.y) * 19349663u) >> 8) * (1.0 / 16777216.0);
}
float CxPatch(vec2 p)
{
    ivec2 c = ivec2(floor(p));
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(CxPatchCorner(c), CxPatchCorner(c + ivec2(1, 0)), f.x),
               mix(CxPatchCorner(c + ivec2(0, 1)), CxPatchCorner(c + ivec2(1, 1)), f.x), f.y);
}

/// How open the sky is over a tuft, 0 under a roof .. 1: the nearest texel of the snow shelter field, which a tuft is no finer than.
float CxTuftOpen(vec3 root)
{
    if (uCoverVp[3][3] == 0.0 || uCoverEsmP.z < 0.5) return 1.0;
    vec4 clip = uCoverVp * vec4(root, 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc), vec3(1.0)))) return 1.0;
    ivec2 sz = textureSize(uCoverEsm, 0);
    vec4 q = texelFetch(uCoverEsm, clamp(ivec2((ndc.xy * 0.5 + 0.5) * vec2(sz)), ivec2(0), sz - 1), 0);
    return smoothstep(0.04, 0.85, CxSnowFieldEval(q, ndc.z * 0.5 + 0.5 - uCoverEsmP.y, max(uCoverEsmP.x, 1e-5)));
}

/// Metres of snow a tuft `dist` from the eye stands in, by the same arithmetic as the ground under it. None where the near
/// surface draws the snow, which covers the grass itself.
float CxTuftBuried(vec3 root, float dist)
{
    if (uSnowLies.x <= 0.0) return 0.0;
    float bare = uSnowForm.w > 0.5 ? smoothstep(0.7 * CX_SNOW_SHEET_M, CX_SNOW_SHEET_M, dist) : 1.0;
    float cover = uSnowLies.x * (bare > 0.0 ? CxTuftOpen(root) : 0.0);
    if (cover <= 0.0) return 0.0;
    vec4 noise = textureLod(uWxNoise, (root.xy + uSnowArea.xy) / 32.0, 0.0);
    return min(bare * CxSnowDepthM(cover, CxSnowUneven(CxSnowGroundAt(root.xy), noise, uSnowLies.y), 0.0), 0.45);
}

void main()
{
    if (uClamp > 0)
    {
        if (gl_LocalInvocationIndex != 0u) return;
        uCmd[1] = min(uCmd[1], uint(uBladeCap.x));
        uCmd[5] = min(uCmd[5], uint(uBladeCap.y));
        for (int m = 0; m < uClamp; m++)
        {
            vec4 s = uGrassMat[m * CX_GRASS_MATV + 1];
            if (s.y >= 0.0) { uint c = (2u + uint(s.y)) * 4u + 1u; uCmd[c] = min(uCmd[c], uint(s.z)); }
        }
        return;
    }
    uvec4 p = uPatch[gl_WorkGroupID.x * 2u], q = uPatch[gl_WorkGroupID.x * 2u + 1u];
    uint first = p.x, faces = p.y, total = p.z, mat = q.x;
    if (faces == 0u) return;   // the face search below would never end: faces - 1 wraps
    float keepMax = uintBitsToFloat(p.w) * 1.2;   // keep at the patch's nearest point: no blade keeps more
    vec4 prob = CxGrassMat(mat, 0), info = CxGrassMat(mat, 1);
    float height = info.x;
    int cardSlot = int(info.y);
    uint cardCap = uint(info.z), bladeCells = uint(info.w);
    uint lanes = gl_WorkGroupSize.x * gl_NumWorkGroups.y;
    for (uint j = gl_WorkGroupID.y * gl_WorkGroupSize.x + gl_LocalInvocationID.x; j < total; j += lanes)
    {
        // the ladder's rank: uniform per blade and stable frame to frame, so the blades a patch keeps at any
        // distance are a spread sample of it, nested as the distance changes (no reshuffle under a moving eye)
        float rank = float(CxHash(j * 0x9e3779b1u ^ first * 0x85ebca6bu) >> 8) * (1.0 / 16777216.0);
        if (rank > keepMax) continue;
        if (uSnowThin > 0.0 && rank > 1.0 - uSnowThin) continue;
        uint lo = 0u, hi = faces - 1u;
        while (lo < hi) { uint mid = (lo + hi + 1u) >> 1u; if (floatBitsToUint(uFace[(first + mid) * 3u].w) <= j) lo = mid; else hi = mid - 1u; }
        uint f = (first + lo) * 3u;
        vec4 fa = uFace[f], fb = uFace[f + 1u], fc = uFace[f + 2u];
        uint st = CxHash(floatBitsToUint(fb.w) ^ ((j - floatBitsToUint(fa.w)) * 2654435761u));
        // the engine's own three-random normalise and scale jitter (FUN_0x4b3a00)
        float r0 = CxRnd(st), r1 = CxRnd(st), r2 = CxRnd(st), sum = r0 + r1 + r2;
        if (sum <= 0.0) { r0 = 1.0; sum = 1.0; }
        vec3 pos = (fa.xyz * r0 + fb.xyz * r1 + fc.xyz * r2) / sum;
        float rot = CxRnd(st) * 6.2831853;
        float scale = height * ((CxRnd(st) - 0.5) * 0.4 + 1.0);
        // cell 0 is the fallback, as in the engine: a degenerate table must not render another quadrant
        float pick = CxRnd(st), acc = 0.0;
        uint cell = 0u;
        for (uint k = 0u; k < 4u; k++) { acc += prob[k]; if (pick < acc) { cell = k; break; } }
        float bend = 0.7 + CxRnd(st) * 0.6;

        float dist = distance(uEyePos, pos);
        if (dist > uFade.y) continue;
        bool blade = ((bladeCells >> cell) & 1u) != 0u;
        if (!blade && cardSlot < 0) continue;
        float kv = CxGrassKeep(dist);
        if (blade) kv = min(kv * uTuftKeep, 1.0);
        float lod = clamp((kv * 1.2 - rank) / (kv * 0.2), 0.0, 1.0);
        if (lod <= 0.0) continue;
        // a sphere around the card, generous for the far ladder's widening and the sway
        vec3 c = pos + vec3(0.0, 0.0, scale * 0.5);
        float rad = scale * 2.0;
        bool vis = true;
        for (int k = 0; k < 6 && vis; k++) vis = dot(uPlanes[k].xyz, c) + uPlanes[k].w >= -rad * length(uPlanes[k].xyz);
        if (!vis) continue;
        vec2 puv = (pos.xy - uPushWindow.xy) * uPushWindow.z;
        if (puv.x > 0.0 && puv.y > 0.0 && puv.x < 1.0 && puv.y < 1.0
            && textureLod(uPushTex, puv, 0.0).a > mix(0.30, 0.95, fract(bend * 7.31))) continue;

        uint cmd, cap;
        if (blade)
        {
            // tufts near one another share a height and, off the same number, a shade: the field grows in patches
            float like = 0.65 * CxPatch(pos.xy / uClump.x) + 0.35 * CxPatch(pos.yx / (uClump.x * 0.34) + 17.0);
            rank = clamp(0.5 + (like - 0.5) * 2.0 * uClump.y, 0.0, 1.0);
            scale *= 0.55 + 0.9 * rank;
            cmd = dist < uNear ? 0u : 1u;
            cap = uint(cmd == 0u ? uBladeCap.x : uBladeCap.y);
        }
        else { cmd = 2u + uint(cardSlot); cap = cardCap; }
        float buried = CxTuftBuried(pos, dist);
        if (buried > 0.0 && buried >= scale * 1.2) continue;   // gone under, its tallest blade too
        uint idx = atomicAdd(uCmd[cmd * 4u + 1u], 1u);
        if (idx >= cap) continue;
        uint o = (uCmd[cmd * 4u + 3u] + idx) * CX_GRASS_RECV;
        vec3 n = cross(fb.xyz - fa.xyz, fc.xyz - fa.xyz);
        n = length(n) > 0.0 ? normalize(n) : vec3(0.0, 0.0, 1.0);
        if (n.z < 0.0) n = -n;
        uOut[o] = vec4(pos, rot);
        // the whole number names the cell; the fraction is how many metres of snow the tuft stands in
        uOut[o + 1u] = vec4(scale, (blade ? float(mat * 4u + cell) : float(cell)) + buried, rank, bend);
        uOut[o + 2u] = vec4(n, lod * (1.0 - smoothstep(uFade.x, uFade.y, dist)));
    }
}
