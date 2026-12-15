// CX-188 (ADR 0029): the deferred point-light pass -- one invocation per render pixel of the main view. It reads
// the G-buffer the colour pass's CX_DEFERRED twin wrote (cx_gbuf), reconstructs the pixel's world position from
// the frame depth, and adds the point lights' diffuse, specular, film highlight and hot-light debt into the HDR
// target. The arithmetic IS the forward loop's: this stage composes cx_lightfrag and cx_material and calls
// CxClusteredLightLm and CxFilmStatics on the lanes the twin wrote, so there is no second copy of either to
// drift. docs/spec/deferred-lighting.md is the contract; cx_gbuf.glsl is the format.
// Two light LISTS, and light.deferredtiles is the A/B between them. ON -- the default -- each group gathers the
// froxels its own pixels read, tests every entry against the view-space slab between its nearest and farthest
// pixel, and writes one list in index order that every pixel of the tile walks in step: no wave walks two lists
// where a sloped floor crosses a slice. OFF, each pixel walks its own froxel's list, the forward loop's own input,
// which is what makes that mode the parity case. See light.deferredtiles' own declaration.
#version 460 core
// L1: a wave walks the tile's list in lockstep, the light index broadcast from one lane so the record it names is
// loaded once a wave. Defined by the host on a device whose subgroups offer ballot; the walk is the same without it.
#ifdef CX_WALK_WAVE
#extension GL_KHR_shader_subgroup_ballot : require
#extension GL_KHR_shader_subgroup_arithmetic : require
#endif
layout(local_size_x = 16, local_size_y = 16) in;

// cx_material's material SYNTHESIS belongs to a fragment stage (the lit stage's slot constants, a screen
// derivative). The material here came off the G-buffer, already synthesised; the lobes are what this needs.
#define CX_NO_SYNTH 1
// ADR 0026: the light loop folds the material's own lobe in (CxLoopSpec), exactly as the lit stage does.
#define CX_LIT_MATERIAL 1
// ...and takes its light list from the CxList* this file defines, not from cx_lightfrag's froxel default.
#define CX_LIGHT_LIST 1
// The walk's hot branch is compiled out here: a baked receiver treats a static light with a mover under it as it
// treats any cold one, and cx_moverdebt takes the mover's shadow back out afterwards. A macro and not a uniform,
// because the registers the branch costs are charged to every pixel of the dispatch whether or not one is hot.
#define CX_NO_HOT 1
// CX-188 step 3: ...and its shadows from the per-pixel visibility record cx_defshadow_cs wrote, not from the
// walk's own per-fragment cap. CxShadowFetch below is what the walk calls.
#define CX_SHADOW_SOURCE 1

/// This invocation's pixel CENTRE in window pixels -- the gl_FragCoord.xy of the fragment that wrote the record,
/// which is what the froxel lookup and the shadow dither are both defined in terms of. Set first in main.
vec2 cxPixel;
#define CX_PIXEL cxPixel
// The froxel that fragment read, off the same viewport origin and in the same tile units. CX_CLUSTER_FRAG
// because the pixel does lie inside its own froxel -- which is what the build's bounds assume.
#define CX_CLUSTER_XY ((cxPixel - uTile.xy) / uTile.zw)
#define CX_CLUSTER_FRAG

#include "cx_pass.glsl"
#include "cx_ssr.glsl"
#include "cx_drawbuf.glsl"
#include "cx_chartbuf.glsl"
#include "cx_gbuf.glsl"
#include "cx_shrec.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_material.glsl"

layout(binding = 3) uniform usampler2D uGb0;
layout(binding = 4) uniform usampler2D uGb1;
layout(binding = 5) uniform usampler2D uGb2;
/// The frame depth AFTER the cutout pass -- the prepass plus any colour-pass write -- which is both the surface
/// this pass reconstructs and the record's ownership test (cx_gbuf's CX_GB_RECORD).
layout(binding = 7) uniform sampler2D uGbDepth;
/// CX-188 step 3: the visibility record (cx_shrec) -- the four verdicts and the surface key cx_defshadow_cs
/// wrote for the pixel, or for its 2x2 block at half resolution.
layout(binding = 8) uniform sampler2D uShVis;
layout(binding = 9) uniform usampler2D uShKey;
layout(rgba16f, binding = 0) uniform image2D uHdr;
#ifndef CX_FILM_PASS
layout(rgba32ui, binding = 1) uniform writeonly uimage2D uLightRec;   // cx_gbuf's light record, full size only for a reader
layout(binding = 6) uniform sampler2D uMoverOcc;
/// Non-zero when cx_moverdebt wrote half-res mover occlusion this frame: folded into walk epilogue.
uniform int uMoverOccOn;
/// The baked ambient-class lights (cx_lightvol_c): LINEAR colour x attenuation on a world-space grid. Their records sit
/// past uLightCount, so neither list source names one while the volume is bound.
layout(binding = 28) uniform sampler3D uLightVol;
uniform vec4 uLightVolMap;   // xyz: world corner of texel (0, 0, 0); w: 1 / cell, 0 = no volume this frame

/// The baked ambient-class light at <paramref name="p"/>, daylight dim applied; zero outside the grid.
vec3 CxLightVolume(vec3 p)
{
    if (uLightVolMap.w <= 0.0) return vec3(0.0);
    vec3 at = (p - uLightVolMap.xyz) * uLightVolMap.w / vec3(textureSize(uLightVol, 0));
    if (any(lessThan(at, vec3(0.0))) || any(greaterThan(at, vec3(1.0)))) return vec3(0.0);
    return textureLod(uLightVol, at, 0.0).rgb * uDayDim;
}

/// Depth difference, as a share of the pixel's view depth, past which a half-resolution texel has no say.
const float CX_DEBT_DEPTH = 0.02;

/// Bilateral half-res upsample of cx_moverdebt's occlusion, matching cx_moverapply's weighting term for term.
float CxDeferredMoverOwe(ivec2 id, float viewDepth)
{
    ivec2 q = id >> 1, s = (id & 1) * 2 - 1;
    vec2 inv = 1.0 / vec2(textureSize(uMoverOcc, 0));
    vec2 uv = (vec2(q + min(s, ivec2(0))) + 1.0) * inv;
    vec4 occ = textureGather(uMoverOcc, uv, 0);
    if (occ.x + occ.y + occ.z + occ.w <= 0.0) return 0.0;
    float cut = 1.0 / (CX_DEBT_DEPTH * viewDepth);
    vec4 dep = textureGather(uMoverOcc, uv, 1);
    vec4 dw = max(1.0 - abs(dep - viewDepth) * cut, vec4(0.0));
    vec2 wx = (id.x & 1) == 0 ? vec2(0.25, 0.75) : vec2(0.75, 0.25);
    vec2 wy = (id.y & 1) == 0 ? vec2(0.25, 0.75) : vec2(0.75, 0.25);
    vec4 w = vec4(wx.x * wy.y, wx.y * wy.y, wx.y * wy.x, wx.x * wy.x) * dw;
    float sum = w.x + w.y + w.z + w.w;
    if (!(sum > 0.0)) return 0.0;
    return max(dot(w, occ) / sum, 0.0);
}
#endif

#include "cx_defblk.glsl"

/// Lights a tile may hold: twice the froxel cap, since a tile's list is the union of the froxels its pixels read.
/// A kilobyte of shared memory at the shipped 128, beside the record window's 3.6 KB.
const uint CX_TILE_CAP = 2u * CX_CLUSTER_CAP;
/// Words per bucket bitmask covering CX_TILE_CAP tile lights (4 at ClusterCap=64, 8 at ClusterCap=128).
const uint CX_TILE_BKT_WORDS = (CX_TILE_CAP + 31u) / 32u;
/// Lights the tile gather's bitmasks span. The host walks the froxel lists per pixel past it (DeferredLights.TileLights).
const uint CX_TILE_LIGHTS = 4096u;
/// Float slack on the tile's view-space box, both sides: cx_lightbuild's own, and for its reason -- the walk
/// measures in world space and the cull in view space.
const float CX_TILE_SLACK = 1e-3;

shared uint sList[CX_TILE_CAP];
/// The gather's two runs as one bit a light, so each comes out in index order whichever froxel named it first.
shared uint sLiveBits[CX_TILE_LIGHTS / 32u], sColdBits[CX_TILE_LIGHTS / 32u];
/// Pre-linearized light cache filled cooperatively after CxTileCompact: .xyz = worldPos, .w = 1 / R^2.
shared vec4 sTilePosR[CX_TILE_CAP];
/// Packed linear colour and squared reach window per tile light: .x = half2(lin.r, lin.g), .y = half2(lin.b, rw).
shared uvec2 sTileLinRW[CX_TILE_CAP];
/// Precomputed reciprocal reach-fade span 1 / (rw * 0.3), or 0 when rw is unbounded.
shared float sTileInvFade[CX_TILE_CAP];
/// Packed metadata per tile light: bits 0..14 = slot + 16, bit 15 = static flag, bits 16..31 = fp16 importance luma.
shared uint sTileMeta[CX_TILE_CAP];
/// The list's compacted runs: [0, sLive) live lights, [sLive, sN) cold statics; Walk also partitions candidates at sLiveCand / sColdCand.
shared uint sLive, sN;
#ifndef CX_FILM_PASS
shared uint sLiveCand, sColdCand, sTileHasCube;
shared uint sLiveFloorBits, sColdFloorBits, sLiveFloorBits1, sColdFloorBits1;
shared uint sBkt0[CX_TILE_BKT_WORDS], sBkt1[CX_TILE_BKT_WORDS], sBkt2[CX_TILE_BKT_WORDS], sBkt3[CX_TILE_BKT_WORDS];
#endif
/// Lights this tile could not hold, the min/max of its DEFERRED pixels' linear view depth as float bits
/// (every depth here is positive, where the bit order is the float order), and the 2-band depth split
/// bounds/masks used when a tile straddles a depth discontinuity (tileZHi > tileZLo * 1.35).
shared uint sDrop, sMinZ, sMaxZ, sZMask, sNearMaxZ, sFarMinZ, sNearMask, sFarMask;
/// CX-188 step 3: this tile's deferred pixels that found no usable visibility record -- a half-resolution
/// texel whose own pixel was not deferred, or one no depth/normal weight accepted. They fall back to borrowing
/// the nearest valid record texel in shipped walk (or one hardware tap in CX_SH_INLOOP); counted all the same.
shared uint sMiss;
/// Non-zero when any thread in this tile owns a deferred pixel (used to gate CxShLoad when uTiles == 0).
shared uint sAnyMine;
/// The period line's count without wave operations: this tile's walking pixels, the entries they walked, the most one walked.
shared uint sWalkPx, sWalkSum, sWalkMax;

/// [0] tiles whose list overflowed, [1] the lights they dropped, [2] pixels with no usable shadow record,
/// [3] lights cx_defshadow_cs left unshadowed past shadow.perpixel's budget; [4..7] an older walk's census;
/// [8] pixels the walk lit, [9] the list entries they walked, [10] the most one pixel walked.
layout(std430, binding = 14) buffer CxDeferredStats { uint uDefStats[]; };
/// 1 on the frame the host samples the counters: the walk counts its lights per pixel then and only then.
uniform int uWalkCount;
/// light.bincap: 0 when froxel lists are uncapped, enabling direct uLights gather for small/medium areas.
uniform int uBinCap;

// ---- the list source ------------------------------------------------------------------------------------
// cx_lightfrag declares these; the walk reads nothing else. uTiles is a uniform, so the branch is coherent
// across the whole dispatch and the two modes share one program.
uint CxListN(uint cl) { return uTiles != 0 ? sN : CxClusterN(cl); }
uint CxListLive(uint cl) { return uTiles != 0 ? sLive : CxClusterLive(cl); }
#ifdef CX_FILM_PASS
uint CxListLiveCand(uint cl) { return uTiles != 0 ? sLive : CxClusterLiveCand(cl); }
uint CxListColdCand(uint cl) { return uTiles != 0 ? sN : CxClusterColdCand(cl); }
#else
uint CxListLiveCand(uint cl) { return uTiles != 0 ? sLiveCand : CxClusterLiveCand(cl); }
uint CxListColdCand(uint cl) { return uTiles != 0 ? sColdCand : CxClusterColdCand(cl); }
#endif
uint CxListWalk(uint cl) { return uTiles != 0 ? sN : CxClusterWalk(cl); }
uint CxListIdx(uint cl, uint k)
{
#ifdef CX_WALK_WAVE
    // every lane still in the loop is at the same k of the same list: one lane's read is the wave's
    if (uTiles != 0) return subgroupBroadcastFirst(sList[min(k, CX_TILE_CAP - 1u)]);
#endif
    return uTiles != 0 ? sList[min(k, CX_TILE_CAP - 1u)] : uClIdx[cl * CX_CLUSTER_CAP + k];
}

// ---- the shadow source ----------------------------------------------------------------------------------
// CX-188 step 3: the pixel's four (slot, visibility) pairs, merged once in main and then read by the walk
// through CxShadowFetch. EIGHT scalars live across the loop, not the four gathered texels' thirty-six: the
// walk's register budget is the reason this pass exists at all, and a record that cost it back would be a
// strange way to spend the move.
/// The merged record: the four cube slots this pixel's shadows were evaluated for, -1 where no record texel
/// answered, and each one's visibility.
ivec4 cxShSlot = ivec4(-1);
vec4 cxShVis = vec4(1.0);
/// Any record at all answered here. False on a deferred pixel that was owed one is what the miss counter counts.
bool cxShHave = false;
/// The nearest record texel's slot set, whether or not its surface matched: what a missed pixel borrows.
ivec4 cxShNear = ivec4(-1);
/// The nearest record texel's visibilities, matching <see cref="cxShNear"/> lane for lane.
vec4 cxShNearVis = vec4(1.0);

/// One decoded record texel's slots and weight, 0 where it holds no record (<paramref name="rd"/> 0) or another
/// surface's; true when the weight is positive and its visibilities are wanted. <paramref name="w"/> is the
/// bilinear share before the bilateral terms.
bool CxShWeigh(float rd, vec3 rn, uint slots, float w, float viewDepth, vec3 N, inout ivec4 sl, inout float wo)
{
    if (!(rd > 0.0)) return false;   // no record was written there
    // set before the bilateral test: a rejected texel still names its lights for cxShNear
    sl = CxShUnpackSlots(slots);
    float dw = 1.0 - min(abs(rd - viewDepth) / max(viewDepth * CX_SH_DEPTH, 1e-4), 1.0);
    wo = w * dw * smoothstep(CX_SH_NORMAL.x, CX_SH_NORMAL.y, dot(rn, N));
    return wo > 0.0;
}

/// One record texel fetched and weighed: its slots, its visibilities and its weight (CxShWeigh).
void CxShTap(ivec2 q, float w, float viewDepth, vec3 N, out ivec4 sl, out vec4 vi, out float wo)
{
    sl = ivec4(-1); vi = vec4(1.0); wo = 0.0;
    if (any(lessThan(q, ivec2(0))) || any(greaterThanEqual(q, uShSize))) return;
    uvec2 k = texelFetch(uShKey, q, 0).xy;
    float rd; vec3 rn;
    CxShUnpackKey(k.y, rd, rn);
    // load vi for any valid record texel so a missed pixel borrowing cxShNear also gets its stored visibilities
    if (rd > 0.0) vi = texelFetch(uShVis, q, 0);
    CxShWeigh(rd, rn, k.x, w, viewDepth, N, sl, wo);
}

/// One texel folded into the pixel's own four lanes: its visibility for each slot <paramref name="want"/>
/// names, matched by INDEX and never by lane -- two texels whose light sets differ by one entry still answer
/// each other, which a plain bilinear blend of the lanes could not do.
void CxShFold(ivec4 sl, vec4 vi, float w, ivec4 want, inout vec4 num, inout vec4 den)
{
    if (w <= 0.0) return;
    vec4 m;
    m = vec4(equal(sl, ivec4(want.x))); num.x += w * dot(m, vi); den.x += w * dot(m, vec4(1.0));
    m = vec4(equal(sl, ivec4(want.y))); num.y += w * dot(m, vi); den.y += w * dot(m, vec4(1.0));
    m = vec4(equal(sl, ivec4(want.z))); num.z += w * dot(m, vi); den.z += w * dot(m, vec4(1.0));
    m = vec4(equal(sl, ivec4(want.w))); num.w += w * dot(m, vi); den.w += w * dot(m, vec4(1.0));
}

/// Fills any empty (-1) lane of <paramref name="want"/> with slots recorded by an accepted neighbour
/// (<paramref name="w"/> &gt; 0), so a half-resolution primary texel that dropped a grazing light does not leave
/// a sibling pixel unshadowed when an adjacent texel did record it.
void CxShFillWant(ivec4 sl, float w, inout ivec4 want)
{
    if (!(w > 0.0) || want.w >= 0) return;
    for (int i = 0; i < 4; i++)
    {
        int s = sl[i];
        if (s < 0) break;
        if (any(equal(want, ivec4(s)))) continue;
        if (want.x < 0) want.x = s;
        else if (want.y < 0) want.y = s;
        else if (want.z < 0) want.z = s;
        else { want.w = s; return; }
    }
}

/// The half-resolution record texels this group's taps can reach: its own half-size square and the ring either side.
const int CX_SH_WIN = int(gl_WorkGroupSize.x) / 2 + 2;
/// Packed record window decoded once a group: sShNRD = (half2(rn.xy), half2(rn.z, rd)) with rd 0 = no record,
/// sShSV = (packed slots, packUnorm4x8(visibilities)).
shared uvec2 sShNRD[CX_SH_WIN * CX_SH_WIN];
shared uvec2 sShSV[CX_SH_WIN * CX_SH_WIN];

/// This group's record window, one texel a lane, at half resolution only (a full-resolution pixel taps its own
/// texel alone). Every lane calls it inside a uniform surface gate ahead of a barrier.
void CxShLoad(uint lane)
{
    if (uShRes != 2 || uLocalCubes <= 0 || lane >= uint(CX_SH_WIN * CX_SH_WIN)) return;
    ivec2 q = ivec2(gl_WorkGroupID.xy) * (CX_SH_WIN - 2) - 1 + ivec2(int(lane) % CX_SH_WIN, int(lane) / CX_SH_WIN);
    float rd = 0.0; vec3 rn = vec3(0.0); uint sl = 0u; vec4 vi = vec4(1.0);
    if (all(greaterThanEqual(q, ivec2(0))) && all(lessThan(q, uShSize)))
    {
        uvec2 k = texelFetch(uShKey, q, 0).xy;
        CxShUnpackKey(k.y, rd, rn);
        sl = k.x;
        vi = texelFetch(uShVis, q, 0);
    }
    sShNRD[lane] = uvec2(packHalf2x16(rn.xy), packHalf2x16(vec2(rn.z, clamp(rd, 0.0, 65504.0))));
    sShSV[lane] = uvec2(sl, packUnorm4x8(vi));
}

/// <see cref="CxShTap"/> off the group's decoded window.
void CxShTapWin(ivec2 q, float w, float viewDepth, vec3 N, out ivec4 sl, out vec4 vi, out float wo)
{
    sl = ivec4(-1); vi = vec4(1.0); wo = 0.0;
    ivec2 t = q - (ivec2(gl_WorkGroupID.xy) * (CX_SH_WIN - 2) - 1);
    int i = t.y * CX_SH_WIN + t.x;
    uvec2 nrd = sShNRD[i];
    uvec2 sv = sShSV[i];
    vec2 nxy = unpackHalf2x16(nrd.x);
    vec2 nzd = unpackHalf2x16(nrd.y);
    if (nzd.y > 0.0) vi = unpackUnorm4x8(sv.y);
    CxShWeigh(nzd.y, vec3(nxy, nzd.x), sv.x, w, viewDepth, N, sl, wo);
}

/// The pixel's record. Full resolution is its own texel and nothing else; half resolution reads the 2x2
/// neighbourhood, each texel weighted as if it sat at the CENTRE of its own 2x2 block of pixels -- so every
/// pixel sits three quarters along each axis toward its own texel and the weights are 9/16, 3/16, 3/16, 1/16.
/// That is also what mixes the four fixed disc rotations cx_defshadow_cs interleaves across a 2x2 block of
/// texels, so the record's cheap four-tap disc reads as sixteen tap positions a pixel rather than a pattern.
/// <para>The SLOT SET starts from the pixel's own texel -- the nearest sample and the heaviest share -- or from
/// the strongest accepted neighbour where it holds no record; any remaining empty (-1) lanes are backfilled from
/// the other accepted 2x2 neighbours before folding.</para>
void CxShGather(ivec2 p, float viewDepth, vec3 N)
{
    if (uShRes <= 0) return;
    ivec4 s0, s1 = ivec4(-1), s2 = ivec4(-1), s3 = ivec4(-1);
    vec4 v0, v1 = vec4(1.0), v2 = vec4(1.0), v3 = vec4(1.0), w = vec4(0.0);
    if (uShRes == 1) CxShTap(p, 1.0, viewDepth, N, s0, v0, w.x);
    else if (uShRes == 2)
    {
        ivec2 q = p >> 1;
        ivec2 s = (p & 1) * 2 - 1;   // -1 toward the previous texel, +1 toward the next
        CxShTapWin(q,                 0.5625, viewDepth, N, s0, v0, w.x);
        CxShTapWin(q + ivec2(s.x, 0), 0.1875, viewDepth, N, s1, v1, w.y);
        CxShTapWin(q + ivec2(0, s.y), 0.1875, viewDepth, N, s2, v2, w.z);
        CxShTapWin(q + s,             0.0625, viewDepth, N, s3, v3, w.w);
    }
    else
    {
        // a divisor the window was not sized for: the half-resolution taps, fetched rather than read from the window
        ivec2 q = p >> 1;
        ivec2 s = (p & 1) * 2 - 1;
        CxShTap(q,                 0.5625, viewDepth, N, s0, v0, w.x);
        CxShTap(q + ivec2(s.x, 0), 0.1875, viewDepth, N, s1, v1, w.y);
        CxShTap(q + ivec2(0, s.y), 0.1875, viewDepth, N, s2, v2, w.z);
        CxShTap(q + s,             0.0625, viewDepth, N, s3, v3, w.w);
    }
    cxShHave = any(greaterThan(w, vec4(0.0)));
#ifndef CX_SH_INLOOP
    // Fast path: when every neighbor visibility sample is fully lit (1.0) and at least one neighbor matched,
    // every light resolves to 1.0 without slot merging or bilateral folding.
    if (cxShHave && all(greaterThanEqual(min(min(v0, v1), min(v2, v3)), vec4(1.0))))
    {
        cxShSlot = ivec4(-1);
        cxShVis = vec4(1.0);
        return;
    }
#endif
    ivec4 want = s0;
    if (w.x <= 0.0) want = w.y >= w.z && w.y >= w.w ? s1 : w.z >= w.w ? s2 : s3;
    if (uShRes > 1)
    {
        CxShFillWant(s1, w.y, want);
        CxShFillWant(s2, w.z, want);
        CxShFillWant(s3, w.w, want);
    }
    vec4 num = vec4(0.0), den = vec4(0.0);
    CxShFold(s0, v0, w.x, want, num, den);
    CxShFold(s1, v1, w.y, want, num, den);
    CxShFold(s2, v2, w.z, want, num, den);
    CxShFold(s3, v3, w.w, want, num, den);
    cxShVis = num / max(den, vec4(1e-6));
    cxShSlot = want;
    // a lane nothing answered for is absent, so the walk takes its own tap there. An empty lane carries -1,
    // which no light the walk reaches this source with can be.
    if (den.x <= 0.0) cxShSlot.x = -1;
    if (den.y <= 0.0) cxShSlot.y = -1;
    if (den.z <= 0.0) cxShSlot.z = -1;
    if (den.w <= 0.0) cxShSlot.w = -1;
    bool n0 = s0.x >= 0, n1 = s1.x >= 0, n2 = s2.x >= 0;
    cxShNear = n0 ? s0 : n1 ? s1 : n2 ? s2 : s3;
    cxShNearVis = n0 ? v0 : n1 ? v1 : n2 ? v2 : v3;
}

#ifdef CX_SH_INLOOP
/// A missed pixel's own verdict for <paramref name="slot"/>: the one hardware tap, no ranking and no disc.
float CxShHard(int slot, vec3 worldPos, vec3 N, float onMover, float viewDepth)
{
    if (slot < 0 || slot >= uLocalCubes) return 1.0;
    float ndlRaw = dot(N, normalize(uLocalLight[slot].xyz - worldPos));
    return CxLocalShadowQ(slot, worldPos, N, ndlRaw, onMover, viewDepth, false);
}
#endif

/// cx_lightfrag's shadow source: the UNFADED visibility of the light in <paramref name="slot"/>. The record
/// holds each slot at most once, so the matching lane IS the answer. `have` false = the record does not hold
/// this light, and the walk takes the single hardware tap itself.
float CxShadowFetch(int slot, out bool have)
{
    bvec4 eq = equal(cxShSlot, ivec4(slot));
    have = any(eq);
    return have ? dot(vec4(eq), cxShVis) : 1.0;
}

// ---- the tile cull --------------------------------------------------------------------------------------

/// cx_lightbuild's HotReach over this TILE's bounding sphere: could a baked static light in cube slot
/// <paramref name="slot"/> go hot anywhere in it -- could the walk's own per-fragment ray test pass for a point
/// inside? Every such point lies in the cone from the light tangent to the inflated mover sphere, so a sphere
/// that misses every cone holds no such point. Exact in effect rather than merely conservative: a pixel whose
/// ray test passes lies in both the cone and this sphere, so the intersection is non-empty and this says yes.
/// CX-188 step 4: compiled out with the hot branch itself -- no static light can be LIVE on a baked receiver
/// here any more, so the 16-sphere loop this ran per light per tile goes with it.
#ifndef CX_NO_HOT
bool CxTileHot(int slot, vec3 l, vec3 fc, float fr)
{
    if (slot < 0 || slot >= uLocalCubes || uLocalDynPage[slot & 63] < 0.5) return false;
    for (int q = 0; q < CX_DYN_SPHERES; q++)
    {
        vec4 ms = uDynMovers[slot * CX_DYN_SPHERES + q];
        if (ms.w < 0.0) break;   // CasterPass writes a slot's spheres from 0 up, unused ones after
        vec3 ax = ms.xyz - l;
        float rr = ms.w, d = length(ax);
        // the walk's test also passes a centre up to rr BEHIND the light along the ray, reachable only while
        // the light is within sqrt(2) rr of it: every direction, then
        if (d * d <= 2.0 * rr * rr) return true;
        ax /= d;
        float sn = rr / d, cs = sqrt(1.0 - sn * sn);
        vec3 v = fc - l;
        float along = dot(v, ax);
        if (along < -fr) continue;   // the tile is wholly behind the light
        float perp = sqrt(max(dot(v, v) - along * along, 0.0));
        if (cs * perp - along * sn <= fr) return true;
    }
    return false;
}
#endif

/// This group's view-space box across depth range [<paramref name="zLo"/>, <paramref name="zHi"/>], from its
/// padded NDC rect, plus the world-space bounding sphere <see cref="CxTileHot"/> tests against. The rect is padded
/// by one pixel each way: the projection is JITTERED, which translates NDC by a sub-pixel amount this pass does not undo.
void CxTileBoxRange(float zLo, float zHi, out vec3 lo, out vec3 hi, out vec3 fcw, out float fr)
{
    vec2 sz = vec2(uRect.zw);
    vec2 t0 = vec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy), t1 = min(t0 + vec2(gl_WorkGroupSize.xy), sz);
    vec2 pad = 2.0 / sz;
    vec2 n0 = 2.0 * t0 / sz - 1.0 - pad, n1 = 2.0 * t1 / sz - 1.0 + pad;
    float d0 = zLo * (1.0 - CX_TILE_SLACK), d1 = zHi * (1.0 + CX_TILE_SLACK);
    lo = vec3(1e30); hi = vec3(-1e30);
    for (int c = 0; c < 8; c++)
    {
        float d = (c & 4) == 0 ? d0 : d1;
        vec3 p = vec3(((c & 1) == 0 ? n0.x : n1.x) * d / uProj[0].x,
                      ((c & 2) == 0 ? n0.y : n1.y) * d / uProj[1].y,
                      -d);
        lo = min(lo, p); hi = max(hi, p);
    }
    vec3 fc = 0.5 * (lo + hi);
    fr = 0.5 * length(hi - lo);
    fcw = transpose(mat3(uView)) * (fc - uView[3].xyz);
}

/// Coarse sphere vs one depth band's view-space AABB and active depth slices.
bool CxTileReachesBand(vec4 pr, vec3 e, float rr, float rMax, vec3 lo, vec3 hi, uint zMask, float zHiBand, out float d2Out)
{
    vec3 dv = e - clamp(e, lo, hi);
    float d2 = dot(dv, dv);
    d2Out = d2;
    if (d2 > rr * (rMax * rMax)) return false;
    float rCut = pr.w * rMax;
    float zPad = CX_TILE_SLACK * max(zHiBand, pr.w);
    int lz0 = clamp(CxClusterSlice(max(-e.z - rCut - zPad, uZ.x)), 0, 23);
    int lz1 = clamp(CxClusterSlice(max(-e.z + rCut + zPad, uZ.x)), 0, 23);
    uint lm = (lz1 >= 23 ? 0xffffffffu : ((1u << uint(lz1 + 1)) - 1u)) & ~((1u << uint(lz0)) - 1u);
    return (zMask & lm) != 0u;
}

/// Does light <paramref name="i"/> reach either of this tile's depth bands, and is it LIVE there? The radius is the
/// light's own SUPPORT -- past it CxPointLight returns false at every pixel of the tile, so the test drops nothing the
/// walk would have lit. Live = not a static, or a static the movers can make hot here.
bool CxTileReaches(int i, vec3 lo0, vec3 hi0, vec3 fcw0, float fr0, uint zMask0, float zHi0, bool needCold0,
                   bool hasBand1, vec3 lo1, vec3 hi1, vec3 fcw1, float fr1, uint zMask1, float zHi1, bool needCold1,
                   bool hotOn, out bool live)
{
    live = false;
    vec4 pr = uLights[i * 2];
    float rr = pr.w * pr.w;
    if (rr <= 0.0) return false;
    // Coarse sphere vs band AABB(s) and active depth slices FIRST: skips uLights[i*2+1], pow() and CxReachCut().
    vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    float rCut = pr.w * rMax;
    if (uBorderColor.w > 0.0 && max(length(e) - rCut, 0.0) >= uBorderColor.w) return false;
    float d20 = 1e30, d21 = 1e30;
    bool hit0 = CxTileReachesBand(pr, e, rr, rMax, lo0, hi0, zMask0, zHi0, d20);
    bool hit1 = hasBand1 && CxTileReachesBand(pr, e, rr, rMax, lo1, hi1, zMask1, zHi1, d21);
    if (!hit0 && !hit1) return false;
    vec4 cs = uLights[i * 2 + 1];
    int w = int(cs.w);
#ifdef CX_NO_HOT
    live = !CxLightIsStatic(w);   // CX-188 step 4: a static light is never live on a baked receiver of this stage
#else
    live = !CxLightIsStatic(w)
        || (hotOn && ((hit0 && CxTileHot(CxLightSlot(w), pr.xyz, fcw0, fr0))
                   || (hit1 && CxTileHot(CxLightSlot(w), pr.xyz, fcw1, fr1))));
#endif
    // Skip pow/CxReachCut for cold statics when the hit band(s) hold only baked matte surfaces.
    if (!live)
    {
        hit0 = hit0 && needCold0;
        hit1 = hit1 && needCold1;
        if (!hit0 && !hit1) return false;
    }
    // CX-188 budget: light.floor's own per-light cut as well, tested in squared space without sqrt().
    if (uLightFloor > 0.0)
    {
        float rc = CxReachCut(abs(CxLightLinear(cs.rgb)));
        if (rc <= 0.0) return false;
        if (rc < 1.0)
        {
            float d2Min = min(hit0 ? d20 : 1e30, hit1 ? d21 : 1e30);
            if (d2Min > rr * rc) return false;
        }
    }
    return true;
}

/// Light <paramref name="i"/> into the tile's live or cold bitmask when it reaches either depth band.
void CxTileMark(int i, vec3 lo0, vec3 hi0, vec3 fcw0, float fr0, uint zMask0, float zHi0, bool needCold0,
                bool hasBand1, vec3 lo1, vec3 hi1, vec3 fcw1, float fr1, uint zMask1, float zHi1, bool needCold1,
                bool hotOn)
{
    bool live;
    if (!CxTileReaches(i, lo0, hi0, fcw0, fr0, zMask0, zHi0, needCold0,
                       hasBand1, lo1, hi1, fcw1, fr1, zMask1, zHi1, needCold1, hotOn, live)) return;
    if (live) atomicOr(sLiveBits[i >> 5], 1u << uint(i & 31));
    else atomicOr(sColdBits[i >> 5], 1u << uint(i & 31));
}

/// L2: the froxels this tile's pixels read -- every column its rect crosses, every slice between its nearest and
/// farthest deferred pixel -- each walked to its kept prefix, every entry tested against the tile's own band box(es).
void CxTileGather(uint lane, vec3 lo0, vec3 hi0, vec3 fcw0, float fr0, uint zMask0, float zHi0, bool needCold0,
                  bool hasBand1, vec3 lo1, vec3 hi1, vec3 fcw1, float fr1, uint zMask1, float zHi1, bool needCold1,
                  bool hotOn, uint zMaskAll, bool needColdAll)
{
    vec2 a = vec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy + uvec2(uRect.xy)) + 0.5;
    vec2 b = min(a + vec2(gl_WorkGroupSize.xy) - 1.0, vec2(uRect.xy + uRect.zw) - 0.5);
    ivec2 c0 = clamp(ivec2((a - uTile.xy) / uTile.zw), ivec2(0), uGrid.xy - 1);
    ivec2 c1 = clamp(ivec2((b - uTile.xy) / uTile.zw), ivec2(0), uGrid.xy - 1);
    int z1 = CxClusterSlice(uintBitsToFloat(sMaxZ));
    for (int z = CxClusterSlice(uintBitsToFloat(sMinZ)); z <= z1; z++)
    {
        if ((zMaskAll & (1u << uint(clamp(z, 0, 23)))) == 0u) continue;
        for (int y = c0.y; y <= c1.y; y++)
            for (int x = c0.x; x <= c1.x; x++)
            {
                uint cl = uint(x + uGrid.x * (y + uGrid.y * z));
                uint n = needColdAll ? CxClusterWalk(cl) : CxClusterLive(cl);
                for (uint k = lane; k < n; k += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
                {
                    uint li = uClIdx[cl * CX_CLUSTER_CAP + k];
                    if (li >= min(uint(uLightCount), CX_TILE_LIGHTS)) continue;
                    uint wIdx = li >> 5u, wBit = 1u << (li & 31u);
                    if (((sLiveBits[wIdx] | sColdBits[wIdx]) & wBit) != 0u) continue;
                    CxTileMark(int(li), lo0, hi0, fcw0, fr0, zMask0, zHi0, needCold0,
                               hasBand1, lo1, hi1, fcw1, fr1, zMask1, zHi1, needCold1, hotOn);
                }
            }
    }
}

/// The two bitmasks into sList, the live run first and each in index order, one bitmask word a lane; lane 0 settles
/// the counts and the overflow.
void CxTileCompact(uint lane)
{
    uint words = min((uint(uLightCount) + 31u) / 32u, CX_TILE_LIGHTS / 32u);
    if (lane >= words) return;
    uint liveAll = 0u, coldAll = 0u, liveAt = 0u, coldAt = 0u;
    for (uint w = 0u; w < words; w++)
    {
        uint l = uint(bitCount(sLiveBits[w])), c = uint(bitCount(sColdBits[w]));
        if (w < lane) { liveAt += l; coldAt += c; }
        liveAll += l; coldAll += c;
    }
    coldAt += liveAll;
    for (uint m = sLiveBits[lane]; m != 0u; m &= m - 1u, liveAt++)
        if (liveAt < CX_TILE_CAP) sList[liveAt] = lane * 32u + uint(findLSB(m));
    for (uint m = sColdBits[lane]; m != 0u; m &= m - 1u, coldAt++)
        if (coldAt < CX_TILE_CAP) sList[coldAt] = lane * 32u + uint(findLSB(m));
    if (lane != 0u) return;
    sLive = min(liveAll, CX_TILE_CAP);
    sN = min(liveAll + coldAll, CX_TILE_CAP);
    sDrop = liveAll + coldAll - sN;
#ifndef CX_FILM_PASS
    // the overflow is a budget with a counter, not a budget with a silence (the VAO drip's lesson)
    if (sDrop != 0u) { atomicAdd(uDefStats[0], 1u); atomicAdd(uDefStats[1], sDrop); }
#endif
}

#ifdef CX_FILM_PASS
/// Cooperatively pre-linearize every compacted film static light and precompute 1/R^2 and 1/(rw*0.3).
void CxTilePreloadFilm(uint lane)
{
    uint start = sLive;
    uint total = min(sN, CX_TILE_CAP);
    for (uint k = start + lane; k < total; k += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
    {
        uint li = sList[k];
        vec4 pr = uLights[li * 2u];
        vec4 cs = uLights[li * 2u + 1u];
        vec3 cLin = clamp(CxLightLinear(cs.rgb), vec3(-65504.0), vec3(65504.0));
        float rw = clamp(min(uReach > 0.0 ? uReach * uReach : 65504.0, CxReachCut(abs(cLin))), 0.0, 65504.0);
        if (uBorderColor.w > 0.0)
        {
            vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
            float rEff = pr.w * sqrt(clamp(rw, 0.0, 1.0));
            float farW = 1.0 - smoothstep(uBorderColor.w * 0.75, uBorderColor.w, max(length(e) - rEff, 0.0));
            cLin *= farW;
            if (farW <= 0.0) rw = 0.0;
        }
        float invRR = 1.0 / max(pr.w * pr.w, 1e-8);
        sTilePosR[k] = vec4(pr.xyz, invRR);
        sTileLinRW[k] = uvec2(packHalf2x16(cLin.rg), packHalf2x16(vec2(cLin.b, rw)));
        sTileInvFade[k] = rw > 0.0 && rw < 65000.0 ? 1.0 / max(rw * 0.3, 1e-8) : 0.0;
        int w = int(cs.w);
        bool isStatic = CxLightIsStatic(w);
        int slot = CxLightSlot(w);
        sTileMeta[k] = uint(clamp(slot + 16, 0, 0x7fff)) | (isStatic ? 0x8000u : 0u);
    }
}

/// <see cref="CxFilmStatics"/> walking the workgroup's pre-linearized shared cache over [sLive, sN).
vec3 CxFilmStaticsCached(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float coat, float coatRough, float onMover)
{
    vec3 acc = vec3(0.0), bSpc = vec3(0.0);
    float bLum = 0.0, bNdl = 0.0;
    int bSlot = -1;
    vec3 R = reflect(-V, N);
    float NoV = clamp(dot(N, V), 1e-4, 1.0);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float hotY2 = uHot.y * uHot.y;
    for (uint k = sLive; k < sN; k++)
    {
#ifdef CX_WALK_WAVE
        vec4 pr = subgroupBroadcastFirst(sTilePosR[k]);
        uvec2 pLinRW = subgroupBroadcastFirst(sTileLinRW[k]);
        float invFade = subgroupBroadcastFirst(sTileInvFade[k]);
        uint meta = subgroupBroadcastFirst(sTileMeta[k]);
#else
        vec4 pr = sTilePosR[k];
        uvec2 pLinRW = sTileLinRW[k];
        float invFade = sTileInvFade[k];
        uint meta = sTileMeta[k];
#endif
        if ((meta & 0x8000u) == 0u) continue;
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float f2 = dd * pr.w;
        if (f2 >= 1.0) continue;
        vec2 lrw1 = unpackHalf2x16(pLinRW.y);
        float rw = lrw1.y;
        if (rw <= 0.0 || (invFade > 0.0 && f2 > rw)) continue;
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        float spread = CxSrcSpread(dd * invD);
        float apCoat = min(coatRough + spread, 1.0);
        // Conservative reflection-cone cull for glossy puddles (coatRough >= 0.25 covers nearly the whole hemisphere).
        if (coatRough < 0.25 && dot(R, L) < 1.0 - 4.0 * apCoat) continue;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        if (!(tWrap > (cxFragNormal ? 0.0 : -CX_SOFTEN))) continue;
        float rFade = 1.0 - f2;
        float fade = invFade > 0.0 ? rFade * clamp((rw - f2) * invFade, 0.0, 1.0) : rFade;
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        float att = uFalloff.x * fade / (at.x + at.y * f2);
        if (uHot.x > 0.0)
        {
            float t = max(1.0 - f2 / hotY2, 0.0);
            att += uHot.x * fade * t * t / at.x;
        }
        att = max(att, 0.0);
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0) * CxSurfFade(L);
        if (!(ndl > 0.0)) continue;
        vec2 lrw0 = unpackHalf2x16(pLinRW.x);
        vec3 c = vec3(lrw0, lrw1.x);
        vec3 H = normalize(V + L);
        float NoH = clamp(dot(N, H), 0.0, 1.0);
        float VoH = clamp(dot(H, V), 0.0, 1.0);
        float fv = CxFresnel(VoH);
        vec3 spc = c * (att * ndl) * (coat * CxCoatLobeH(NoH, VoH, fv, coatRough, spread));
        spc = min(spc, vec3(CX_FILM_LIGHT_MAX));
        acc += spc;
        float lum = dot(spc, vec3(0.2126, 0.7152, 0.0722));
        int slot = int(meta & 0x7fffu) - 16;
        if (slot >= 0 && lum > bLum) { bLum = lum; bSlot = slot; bNdl = ndlRaw; bSpc = spc; }
    }
    if (bSlot >= 0)
    {
        float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
        if (dfade > 0.0)
            acc -= bSpc * (dfade * (1.0 - CxLocalShadowQ(bSlot, worldPos, N, bNdl, onMover, viewDepth, false)));
    }
    return acc * uDayDim;
}
#else
/// Importance helper reading cached tile light (`sTilePosR.xyz`, `sTilePosR.w = 1/R^2`, `sTileMeta`).
float CxTileImpCached(uint k, vec3 worldPos, vec2 at, float r2, float impSpan)
{
#ifdef CX_WALK_WAVE
    vec4 pr = subgroupBroadcastFirst(sTilePosR[k]);
    uint meta = subgroupBroadcastFirst(sTileMeta[k]);
#else
    vec4 pr = sTilePosR[k];
    uint meta = sTileMeta[k];
#endif
    float imp = unpackHalf2x16(meta >> 16u).x;
    vec3 d = pr.xyz - worldPos;
    float f2 = dot(d, d) * pr.w;
    if (f2 >= 1.0 || f2 > r2) return 0.0;
    float fade = 1.0 - f2;
    if (impSpan > 0.0) fade *= min((r2 - f2) * impSpan, 1.0);
    return fade / (at.x + at.y * f2) * imp;
}

/// Deferred tile walk over the group's pre-linearized shared cache (CX_NO_HOT, CX_SHADOW_SOURCE).
vec3 CxClusteredLightLmCached(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                              float rough, float specularity, float baked, out vec3 spec, out vec3 lmSub)
{
    spec = vec3(0.0); lmSub = vec3(0.0);
    bool glossy = CxGlossy(rough);
    float glossW = CxGlossW(rough);
    bool bakedMatte = baked > 0.5 && !glossy;
    uint n = bakedMatte ? sLive : sN;
    cxWalkN = n;
    cxAmbWalk = vec3(0.0);
    if (n == 0u) return vec3(0.0);
    vec3 acc = vec3(0.0);
    float NoV = clamp(dot(N, V), 1e-4, 1.0);
    float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
    bool farSh = dfade <= 0.0;
    float mLum = CX_MIRROR_FLOOR; int mSlot = -1; float mNdl = 0.0; vec3 mSpc = vec3(0.0);
    vec3 R = reflect(-V, N);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
    float impSpan = uReach > 0.0 ? 1.0 / (r2 * 0.3) : 0.0;
    float hotY2 = uHot.y * uHot.y;
    bool rel = n > 1u && (uRelevance.x > 0.0 || uFullModel > 0.0);
    float relMax = 0.0;
    if (rel)
    {
        uint c0 = sLiveCand;
        uint c1 = bakedMatte ? 0u : (sColdCand - sLive);
        if (c0 == 1u && c1 == 0u)
            relMax = CxTileImpCached(0u, worldPos, at, r2, impSpan);
        else if (c0 == 0u && c1 == 1u)
            relMax = CxTileImpCached(sLive, worldPos, at, r2, impSpan);
        else
        {
            for (uint k = 0u; k < c0; k++) relMax = max(relMax, CxTileImpCached(k, worldPos, at, r2, impSpan));
            for (uint k = sLive; k < sLive + c1; k++) relMax = max(relMax, CxTileImpCached(k, worldPos, at, r2, impSpan));
        }
    }
    float invRelMax = rel ? 1.0 / max(relMax, 1e-8) : 0.0;
    for (uint k = 0u; k < n; k++)
    {
#ifdef CX_WALK_WAVE
        vec4 pr = subgroupBroadcastFirst(sTilePosR[k]);
        uvec2 pLinRW = subgroupBroadcastFirst(sTileLinRW[k]);
        float invFade = subgroupBroadcastFirst(sTileInvFade[k]);
        uint meta = subgroupBroadcastFirst(sTileMeta[k]);
#else
        vec4 pr = sTilePosR[k];
        uvec2 pLinRW = sTileLinRW[k];
        float invFade = sTileInvFade[k];
        uint meta = sTileMeta[k];
#endif
        bool isStatic = (meta & 0x8000u) != 0u;
        int slot = int(meta & 0x7fffu) - 16;
        bool inPages = isStatic && baked > 0.5;
        bool mirror = inPages && glossy;
        if (inPages && !mirror) continue;
        if (inPages && slot == -2) continue;
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float f2 = dd * pr.w;
        if (f2 >= 1.0) continue;
        vec2 lrw1 = unpackHalf2x16(pLinRW.y);
        float rw = lrw1.y;
        if (rw <= 0.0 || (invFade > 0.0 && f2 > rw)) continue;
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        if (mirror && dot(R, L) < 1.0 - 2.0 * rough) continue;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        float ndlCut = cxFragNormal ? 0.0 : -CX_SOFTEN;
        if (!(tWrap > ndlCut) && cxTransl <= 0.0 && slot != -2) continue;
        float invDen = 1.0 / (at.x + at.y * f2);
        float rFade = 1.0 - f2;
        float relW = 1.0;
        cxLod = 1.0;
        if (rel)
        {
            float imp = unpackHalf2x16(meta >> 16u).x;
            float impFade = impSpan > 0.0 ? rFade * clamp((r2 - f2) * impSpan, 0.0, 1.0) : rFade;
            float share = (impFade * invDen * imp) * invRelMax;
            if (uRelevance.x > 0.0)
            {
                relW = smoothstep(uRelevance.x, uRelevance.y, share);
                if (relW <= 0.0) continue;
            }
            if (uFullModel > 0.0) cxLod = smoothstep(uFullModel * 0.5, uFullModel, share);
        }
        float fade = invFade > 0.0 ? rFade * clamp((rw - f2) * invFade, 0.0, 1.0) : rFade;
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        float att = uFalloff.x * fade * invDen;
        if (uHot.x > 0.0)
        {
            float t = max(1.0 - f2 / hotY2, 0.0);
            att += cxLod * uHot.x * fade * t * t / at.x;
        }
        att = max(att, 0.0);
        vec2 lrw0 = unpackHalf2x16(pLinRW.x);
        vec3 c = vec3(lrw0, lrw1.x) * relW;
        if (slot == -2) { if (!inPages) { acc += c * att; cxAmbWalk += c * att; } continue; }
        if (!inPages) acc += CxTranslucent(c, att, ndlRaw);
        if (!(tWrap > ndlCut)) continue;
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0) * CxSurfFade(L);
        if (!(ndl > 0.0)) continue;
        vec3 dif = c * (att * ndl);
        vec3 spc = vec3(0.0);
        // Under light.fullmodel > 0, back-facing wrapped lights (ndlRaw <= 0) and dim tail lights on non-glossy
        // surfaces (cxLod <= 0) skip specular evaluation; glossy surfaces keep full highlights and mirror taps.
        if (uFullModel <= 0.0 || (ndlRaw > 0.0 && (cxLod > 0.0 || glossy)))
        {
            float spread = CxSrcSpread(dd * invD) * cxLod;
            vec3 H = normalize(V + L);
            float NoH = clamp(dot(N, H), 0.0, 1.0);
            float VoH = clamp(dot(H, V), 0.0, 1.0);
            float fv = CxFresnel(VoH);
            float NoL = clamp(ndlRaw, 0.0, 1.0);
            float lobe = CxSpecLobeH(NoH, NoL, fv, rough, specularity, spread);
            spc = dif * CX_LOOP_SPEC_H(lobe, NoH, NoL, NoV, VoH, fv, spread);
            if (!glossy && uFullModel > 0.0) spc *= cxLod;
            if (mirror) spc *= glossW;
            if (glossy && slot >= 0 && !farSh)
            {
                float l = dot(dif, vec3(0.2126, 0.7152, 0.0722)) * lobe;
                if (l > mLum) { mLum = l; mSlot = slot; mNdl = ndlRaw; mSpc = spc; }
            }
        }
        if (mirror) { spec += spc; continue; }
        vec3 unsh = CxPointDiffuse(c, att, ndlRaw, ndl);
        if (slot < 0 || farSh) { acc += unsh; spec += spc; continue; }
        bool have; float v = CxShadowFetch(slot, have);
#ifdef CX_SH_INLOOP
        if (!have && (cxShMiss > 0.0 || uShBudget <= 0.0))
        {
            v = CxLocalShadowQ(slot, worldPos, N, ndlRaw, onMover, viewDepth, false);
        }
#endif
        float sh = mix(1.0, v, dfade);
        acc += unsh * mix(uLocalFloor, 1.0, sh); spec += spc * sh;
        if (mSlot == slot) mSlot = -1;
    }
    if (mSlot >= 0)
    {
        bool mHave; float mv = CxShadowFetch(mSlot, mHave);
#ifdef CX_SH_INLOOP
        if (!mHave && (cxShMiss > 0.0 || uShBudget <= 0.0))
            mv = CxLocalShadowQ(mSlot, worldPos, N, mNdl, onMover, viewDepth, false);
#endif
        spec -= mSpc * (1.0 - mix(1.0, mv, dfade));
    }
    cxLod = 1.0;
    spec *= uDayDim;
    cxAmbWalk *= uDayDim;
    return acc * uDayDim;
}
#endif

void main()
{
    // Every barrier below sits at the top level of main and runs for every invocation, however the tile's own
    // pixels turn out: a group where some lane had returned early would hang on the first one.
    uint lane = gl_LocalInvocationIndex;
    if (lane == 0u)
    {
        sMinZ = 0xffffffffu; sMaxZ = 0u; sZMask = 0u; sNearMaxZ = 0u; sFarMinZ = 0xffffffffu; sNearMask = 0u; sFarMask = 0u;
        sLive = 0u; sN = 0u; sDrop = 0u; sMiss = 0u; sAnyMine = 0u;
        sWalkPx = 0u; sWalkSum = 0u; sWalkMax = 0u;
#ifndef CX_FILM_PASS
        sLiveCand = 0u; sColdCand = 0u; sTileHasCube = 0u;
        sLiveFloorBits = 0u; sColdFloorBits = 0u; sLiveFloorBits1 = 0u; sColdFloorBits1 = 0u;
#endif
    }
#ifndef CX_FILM_PASS
    if (lane < CX_TILE_BKT_WORDS) { sBkt0[lane] = 0u; sBkt1[lane] = 0u; sBkt2[lane] = 0u; sBkt3[lane] = 0u; }
#endif
    if (uTiles != 0)
        for (uint w = lane; w < CX_TILE_LIGHTS / 32u; w += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
        { sLiveBits[w] = 0u; sColdBits[w] = 0u; }
    barrier();

    ivec2 p = ivec2(gl_GlobalInvocationID.xy) + uRect.xy;
    cxPixel = vec2(p) + 0.5;
    float ndcZ = 0.0, viewDepth = 0.0;
    CxGbuf g;
    bool mine = all(lessThan(gl_GlobalInvocationID.xy, uvec2(uRect.zw)));
    bool inRect = mine;
    if (mine)
    {
        uvec4 g0 = texelFetch(uGb0, p, 0);
#ifdef CX_FILM_PASS
        // the film's pixels are the few: its flag first, so every other pixel skips the depth and the record
        if ((g0.x & CX_GB_FILM) == 0u) mine = false;
        else
#endif
        {
            ndcZ = texelFetch(uGbDepth, p, 0).r;
            // the forward stage's vDepth: gl_Position.w, which for a perspective projection IS the linear view depth
            viewDepth = CxDepthViewZ(ndcZ, uProj);
#ifdef CX_NO_HOT
            mine = CxGbufReadHead(g0, viewDepth, uGbDepth, p, uProj, g);
            g.lmTexel = 0.0; g.lmMover = vec4(0.0); g.lmPick = vec4(-1.0);
#else
            mine = CxGbufReadWalk(g0, texelFetch(uGb1, p, 0).w, viewDepth, uGbDepth, p, uProj, g);
#endif
        }
    }
#ifndef CX_FILM_PASS
    // a zero where no walk will run: last frame's record must never read as this one's
    bool writeRecord = all(equal(imageSize(uLightRec), uRect.zw));
    if (writeRecord && inRect && !mine) imageStore(uLightRec, p, uvec4(0u));
#endif
    // Bits 0..23 hold slice occupancy, bit 24 any deferred surface, bit 25 any pixel needing cold statics,
    // bit 26 any baked matte pixel, and bit 27 any cube-shadow receiver within range.
    uint zFlags = 0u;
    if (mine)
    {
        bool bakedMatte = (g.flags & CX_GB_BAKED) != 0u && !CxGlossy(g.rough);
#ifdef CX_FILM_PASS
        bool needCold = true;
        bool surfCube = false;
#else
        bool needCold = !bakedMatte;
        bool surfCube = (g.flags & CX_GB_NOSHADOW) == 0u && uLocalCubes > 0 && uShRes > 0
                     && !(uLocalPcss.w > 0.0 && viewDepth >= uLocalPcss.w);
#endif
        zFlags = 0x01000000u
               | (needCold ? 0x02000000u : 0u)
               | (bakedMatte ? 0x04000000u : 0u)
               | (surfCube ? 0x08000000u : 0u);
        if (uTiles != 0) zFlags |= 1u << uint(clamp(CxClusterSlice(viewDepth), 0, 23));
    }
#ifdef CX_WALK_WAVE
    if (uTiles != 0)
    {
        uint zLo = subgroupMin(mine ? floatBitsToUint(viewDepth) : 0xffffffffu);
        uint zHi = subgroupMax(mine ? floatBitsToUint(viewDepth) : 0u);
        uint zm = subgroupOr(zFlags);
        if (subgroupElect())
        {
            atomicMin(sMinZ, zLo);
            atomicMax(sMaxZ, zHi);
            if (zm != 0u) atomicOr(sZMask, zm);
        }
    }
    else
    {
        uint zm = subgroupOr(zFlags);
        if (zm != 0u && subgroupElect()) atomicOr(sZMask, zm);
    }
#else
    if (mine && uTiles != 0)
    {
        atomicMin(sMinZ, floatBitsToUint(viewDepth));
        atomicMax(sMaxZ, floatBitsToUint(viewDepth));
    }
    if (zFlags != 0u) atomicOr(sZMask, zFlags);
#endif
    barrier();

    // sMinZ > sMaxZ = no deferred pixel in this tile, so there is nothing to cull a light against.
    bool tiled = uTiles != 0 && sMinZ <= sMaxZ;
    bool anySurface = (sZMask & 0x01000000u) != 0u;
    bool needCold = (sZMask & 0x02000000u) != 0u;
    bool anySurfCube = (sZMask & 0x08000000u) != 0u;
    uint sliceMask = sZMask & 0x00ffffffu;
    float tileZLo = tiled ? uintBitsToFloat(sMinZ) : 0.0;
    float tileZHi = tiled ? uintBitsToFloat(sMaxZ) : 0.0;
    // 2-band depth split on depth discontinuities (e.g. foreground columns/tables over far walls):
    // splits at the geometric midpoint into tight near/far sub-boxes so neither band spans empty air
    // and relevance floors stay non-zero across silhouette tiles.
    bool splitZ = tiled && tileZHi > tileZLo * 1.35;
    if (splitZ)
    {
        float zMid = sqrt(tileZLo * tileZHi);
        bool inNear = mine && viewDepth <= zMid;
        bool inFar = mine && viewDepth > zMid;
#ifdef CX_WALK_WAVE
        uint nHi = subgroupMax(inNear ? floatBitsToUint(viewDepth) : 0u);
        uint fLo = subgroupMin(inFar ? floatBitsToUint(viewDepth) : 0xffffffffu);
        uint nM = subgroupOr(inNear ? zFlags : 0u);
        uint fM = subgroupOr(inFar ? zFlags : 0u);
        if (subgroupElect())
        {
            if (nHi != 0u) atomicMax(sNearMaxZ, nHi);
            if (fLo != 0xffffffffu) atomicMin(sFarMinZ, fLo);
            if (nM != 0u) atomicOr(sNearMask, nM);
            if (fM != 0u) atomicOr(sFarMask, fM);
        }
#else
        if (inNear) { atomicMax(sNearMaxZ, floatBitsToUint(viewDepth)); atomicOr(sNearMask, zFlags); }
        else if (inFar) { atomicMin(sFarMinZ, floatBitsToUint(viewDepth)); atomicOr(sFarMask, zFlags); }
#endif
        barrier();
    }
    bool hasBand1 = splitZ && sMinZ <= sNearMaxZ && sFarMinZ <= sMaxZ;
    float zHi0 = hasBand1 ? uintBitsToFloat(sNearMaxZ) : tileZHi;
    float zLo1 = hasBand1 ? uintBitsToFloat(sFarMinZ) : tileZLo;
    uint mask0 = hasBand1 ? sNearMask : sZMask;
    uint mask1 = hasBand1 ? sFarMask : 0u;
    uint sliceMask0 = mask0 & 0x00ffffffu;
    uint sliceMask1 = mask1 & 0x00ffffffu;
    bool needCold0 = (mask0 & 0x02000000u) != 0u;
    bool needCold1 = (mask1 & 0x02000000u) != 0u;

    bool directGather = (uTiles == 2) || (uTiles == 1 && uLightCount <= 512 && uBinCap == 0);
    vec3 lo0 = vec3(0.0), hi0 = vec3(0.0), fcw0 = vec3(0.0);
    vec3 lo1 = vec3(0.0), hi1 = vec3(0.0), fcw1 = vec3(0.0);
    float fr0 = 0.0, fr1 = 0.0;
    // cx_lightbuild's own hot gate, from the pass block: the movers knob, and the tile's NEAR depth against
    // the view depth past which no cube is read (a pixel beyond it has dfade 0 and owes no mover anything).
    bool hotOn = false;
    if (tiled)
    {
        CxTileBoxRange(tileZLo, zHi0, lo0, hi0, fcw0, fr0);
        if (hasBand1) CxTileBoxRange(zLo1, tileZHi, lo1, hi1, fcw1, fr1);
#ifndef CX_NO_HOT
        hotOn = uLmMovers != 0 && !(uLocalPcss.w > 0.0 && tileZLo >= uLocalPcss.w);
#endif
        if (uTiles == 1 && !directGather)
            CxTileGather(lane, lo0, hi0, fcw0, fr0, sliceMask0, zHi0, needCold0,
                         hasBand1, lo1, hi1, fcw1, fr1, sliceMask1, tileZHi, needCold1,
                         hotOn, sliceMask, needCold);
        else for (int i = int(lane); i < min(uLightCount, int(CX_TILE_LIGHTS)); i += int(gl_WorkGroupSize.x * gl_WorkGroupSize.y))
            CxTileMark(i, lo0, hi0, fcw0, fr0, sliceMask0, zHi0, needCold0,
                       hasBand1, lo1, hi1, fcw1, fr1, sliceMask1, tileZHi, needCold1, hotOn);
    }
    barrier();
    if (tiled) CxTileCompact(lane);
    barrier();
#ifdef CX_FILM_PASS
    if (tiled) CxTilePreloadFilm(lane);
    barrier();
#else
    vec4 pPosInvR = vec4(0.0);
    uvec2 pLinRW = uvec2(0u);
    float pInvFade = 0.0;
    uint pMeta = 0u;
    float pNearImp0 = 0.0, pNearImp1 = 0.0;
    bool pKeep0 = false, pKeep1 = false;
    bool pInRel = false;
    bool pValid = tiled && lane < sN;
    if (pValid)
    {
        uint li = sList[lane];
        vec4 pr = uLights[li * 2u];
        vec4 cs = uLights[li * 2u + 1u];
        vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
        vec3 cLin = clamp(CxLightLinear(cs.rgb), vec3(-65504.0), vec3(65504.0));
        float rw = clamp(min(uReach > 0.0 ? uReach * uReach : 65504.0, CxReachCut(abs(cLin))), 0.0, 65504.0);
        float farW = 1.0;
        if (uBorderColor.w > 0.0)
        {
            float rEff = pr.w * sqrt(clamp(rw, 0.0, 1.0));
            farW = 1.0 - smoothstep(uBorderColor.w * 0.75, uBorderColor.w, max(length(e) - rEff, 0.0));
            cLin *= farW;
        }
        float invRR = 1.0 / max(pr.w * pr.w, 1e-8);
        pPosInvR = vec4(pr.xyz, invRR);
        pLinRW = uvec2(packHalf2x16(cLin.rg), packHalf2x16(vec2(cLin.b, rw)));
        pInvFade = rw > 0.0 && rw < 65000.0 ? 1.0 / max(rw * 0.3, 1e-8) : 0.0;
        int w = int(cs.w);
        bool isStatic = CxLightIsStatic(w);
        int slot = CxLightSlot(w);
        float imp = dot(abs(cs.rgb), vec3(0.299, 0.587, 0.114)) * farW;
        pMeta = uint(clamp(slot + 16, 0, 0x7fff)) | (isStatic ? 0x8000u : 0u)
              | (packHalf2x16(vec2(min(imp, 65504.0), 0.0)) << 16u);
        bool isLive = lane < sLive;
        vec3 dv0 = e - clamp(e, lo0, hi0);
        float fMin20 = dot(dv0, dv0) * invRR;
        pKeep0 = farW > 0.0 && rw > 0.0 && (isLive || needCold0) && fMin20 < 1.002 && (rw >= 65000.0 || fMin20 <= rw * 1.002);
        float fMin21 = 1e30;
        if (hasBand1 && farW > 0.0 && rw > 0.0 && (isLive || needCold1))
        {
            vec3 dv1 = e - clamp(e, lo1, hi1);
            fMin21 = dot(dv1, dv1) * invRR;
            pKeep1 = fMin21 < 1.002 && (rw >= 65000.0 || fMin21 <= rw * 1.002);
        }
        bool pKeep = pKeep0 || pKeep1;
        if (pKeep && slot >= 0) atomicOr(sTileHasCube, 1u);
        if (pKeep && sN > 1u && (uRelevance.x > 0.0 || uFullModel > 0.0))
        {
            pInRel = true;
            vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
            float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
            if (pKeep0)
            {
                float f1 = fMin20 < 1.0 && fMin20 <= r2
                    ? (1.0 - fMin20) * (uReach > 0.0 ? min((r2 - fMin20) / (r2 * 0.3), 1.0) : 1.0) / (at.x + at.y * fMin20) * imp
                    : 0.0;
                pNearImp0 = f1 * 1.001;
                vec3 fv0 = max(abs(e - lo0), abs(e - hi0));
                float fMax20 = dot(fv0, fv0) * invRR;
                float f0 = fMax20 < 1.0 && fMax20 <= r2
                    ? (1.0 - fMax20) * (uReach > 0.0 ? min((r2 - fMax20) / (r2 * 0.3), 1.0) : 1.0) / (at.x + at.y * fMax20) * imp
                    : 0.0;
                uint f0Bits = f0 > 0.0 ? floatBitsToUint(f0) : 0u;
                if (isLive) atomicMax(sLiveFloorBits, f0Bits);
                else atomicMax(sColdFloorBits, f0Bits);
            }
            if (pKeep1)
            {
                float f1 = fMin21 < 1.0 && fMin21 <= r2
                    ? (1.0 - fMin21) * (uReach > 0.0 ? min((r2 - fMin21) / (r2 * 0.3), 1.0) : 1.0) / (at.x + at.y * fMin21) * imp
                    : 0.0;
                pNearImp1 = f1 * 1.001;
                vec3 fv1 = max(abs(e - lo1), abs(e - hi1));
                float fMax21 = dot(fv1, fv1) * invRR;
                float f0 = fMax21 < 1.0 && fMax21 <= r2
                    ? (1.0 - fMax21) * (uReach > 0.0 ? min((r2 - fMax21) / (r2 * 0.3), 1.0) : 1.0) / (at.x + at.y * fMax21) * imp
                    : 0.0;
                uint f0Bits = f0 > 0.0 ? floatBitsToUint(f0) : 0u;
                if (isLive) atomicMax(sLiveFloorBits1, f0Bits);
                else atomicMax(sColdFloorBits1, f0Bits);
            }
        }
    }
    barrier();
    // Load the half-res shadow record window after sTileHasCube is finalized, reusing the next barrier.
    if (anySurface && anySurfCube && (uTiles == 0 || sTileHasCube != 0u)) CxShLoad(lane);
    uint pBkt = 4u;
    if (pValid && (pKeep0 || pKeep1))
    {
        bool isLive = lane < sLive;
        bool relLive = sLive > 1u;
        bool anyBakedMatte0 = (mask0 & 0x04000000u) != 0u;
        float floorLive0 = uintBitsToFloat(sLiveFloorBits) * 0.999;
        float floorAll0 = max(uintBitsToFloat(sLiveFloorBits), uintBitsToFloat(sColdFloorBits)) * 0.999;
        float cullFloor0 = isLive ? (anyBakedMatte0 ? (relLive ? floorLive0 : 0.0) : floorAll0) : floorAll0;
        float candFloor0 = isLive ? (anyBakedMatte0 && relLive ? floorLive0 : floorAll0) : floorAll0;
        bool drop0 = !pKeep0 || (pInRel && uRelevance.x > 0.0 && (!isLive || relLive || !anyBakedMatte0) && (pNearImp0 <= uRelevance.x * cullFloor0));
        bool cand0 = pKeep0 && (!pInRel || (pNearImp0 >= candFloor0));

        bool drop1 = true;
        bool cand1 = false;
        if (pKeep1)
        {
            bool anyBakedMatte1 = (mask1 & 0x04000000u) != 0u;
            float floorLive1 = uintBitsToFloat(sLiveFloorBits1) * 0.999;
            float floorAll1 = max(uintBitsToFloat(sLiveFloorBits1), uintBitsToFloat(sColdFloorBits1)) * 0.999;
            float cullFloor1 = isLive ? (anyBakedMatte1 ? (relLive ? floorLive1 : 0.0) : floorAll1) : floorAll1;
            float candFloor1 = isLive ? (anyBakedMatte1 && relLive ? floorLive1 : floorAll1) : floorAll1;
            drop1 = pInRel && uRelevance.x > 0.0 && (!isLive || relLive || !anyBakedMatte1) && (pNearImp1 <= uRelevance.x * cullFloor1);
            cand1 = !pInRel || (pNearImp1 >= candFloor1);
        }

        if (!(drop0 && drop1))
        {
            bool isCand = cand0 || cand1;
            pBkt = isLive ? (isCand ? 0u : 1u) : (isCand ? 2u : 3u);
            uint wIdx = lane >> 5u, bit = 1u << (lane & 31u);
            if (pBkt == 0u) atomicOr(sBkt0[wIdx], bit);
            else if (pBkt == 1u) atomicOr(sBkt1[wIdx], bit);
            else if (pBkt == 2u) atomicOr(sBkt2[wIdx], bit);
            else atomicOr(sBkt3[wIdx], bit);
        }
    }
    barrier();
    if (tiled)
    {
        uint b0 = 0u, b1 = 0u, b2 = 0u, b3 = 0u;
        for (uint w = 0u; w < CX_TILE_BKT_WORDS; w++)
        {
            b0 += uint(bitCount(sBkt0[w]));
            b1 += uint(bitCount(sBkt1[w]));
            b2 += uint(bitCount(sBkt2[w]));
            b3 += uint(bitCount(sBkt3[w]));
        }
        if (pBkt < 4u)
        {
            uint myW = lane >> 5u, loM = (1u << (lane & 31u)) - 1u;
            uint off = 0u;
            for (uint w = 0u; w < myW; w++)
                off += uint(bitCount(pBkt == 0u ? sBkt0[w] : pBkt == 1u ? sBkt1[w] : pBkt == 2u ? sBkt2[w] : sBkt3[w]));
            off += uint(bitCount((pBkt == 0u ? sBkt0[myW] : pBkt == 1u ? sBkt1[myW] : pBkt == 2u ? sBkt2[myW] : sBkt3[myW]) & loM));
            uint dst = off + (pBkt == 0u ? 0u : pBkt == 1u ? b0 : pBkt == 2u ? b0 + b1 : b0 + b1 + b2);
            sTilePosR[dst] = pPosInvR;
            sTileLinRW[dst] = pLinRW;
            sTileInvFade[dst] = pInvFade;
            sTileMeta[dst] = pMeta;
        }
        if (lane == 0u)
        {
            sLiveCand = b0;
            sLive = b0 + b1;
            sColdCand = b0 + b1 + b2;
            sN = b0 + b1 + b2 + b3;
        }
    }
    barrier();
#endif

    // Not an early return: the record-miss reduce below is a barrier every invocation of the group reaches.
    uint miss = 0u, walked = 0u;
    bool walking = false;
    vec4 h = mine ? uInvVp * vec4(2.0 * (cxPixel - vec2(uRect.xy)) / vec2(uRect.zw) - 1.0, ndcZ, 1.0) : vec4(0.0);
    if (mine && abs(h.w) > 1e-6)
    {
        float baked = (g.flags & CX_GB_BAKED) != 0u ? 1.0 : 0.0;
        float onMover = (g.flags & CX_GB_ONMOVER) != 0u ? 1.0 : 0.0;
#ifdef CX_FILM_PASS
        // R4, the film pass: the water film's highlights from the baked statics the walk skips. The gate is the
        // twin's (wxFilm > 0 && baked && cxCoat > 0 && !CxGlossy(rough)), decided there and carried as a flag; every other pixel
        // leaves the target untouched.
        if ((g.flags & CX_GB_FILM) == 0u || (uTiles != 0 && sN <= sLive)) mine = false;
        else
        {
            vec3 worldPos = h.xyz / h.w;
            vec3 V = normalize(uEyePos - worldPos);
            cxCoat = g.coat; cxCoatRough = g.coatRough;
            cxFresnel = g.fresnel;
            cxModern = (g.flags & CX_GB_STOCKLOBE) != 0u ? 0.0 : 1.0;
            cxRecvShadow = (g.flags & CX_GB_NOSHADOW) != 0u ? 0.0 : 1.0;
            cxFragNormal = (g.flags & CX_GB_NORMALMAP) != 0u;
            CxGbufFade(texelFetch(uGb2, p, 0).r, g);
            cxSurfFade = g.surfFade;
            vec3 filmSpec = uTiles != 0
                ? CxFilmStaticsCached(worldPos, g.N, V, viewDepth, g.coat, g.coatRough, onMover)
                : CxFilmStatics(worldPos, g.N, V, viewDepth, g.coat, g.coatRough, onMover);
            if (filmSpec != vec3(0.0))
            {
                CxGbufWeights(texelFetch(uGb1, p, 0), g);
                vec3 add = g.specT * filmSpec;
                vec4 hdr = imageLoad(uHdr, p);
                imageStore(uHdr, p, vec4(CxLitFloor(hdr.rgb + add), hdr.a));
            }
        }
#else
        bool skipWalk = uTiles != 0 && (baked > 0.5 && !CxGlossy(g.rough) ? sLive == 0u : sN == 0u);
        if (skipWalk)
        {
            walking = true;
            float debt = uMoverOccOn != 0 && baked > 0.5 ? CxDeferredMoverOwe(p - uRect.xy, viewDepth) : 0.0;
            vec3 vol = CxLightVolume(h.xyz / h.w);
            if (debt > 0.0 || vol != vec3(0.0))
            {
                vec3 add = vol != vec3(0.0) ? CxGbufAmbT(texelFetch(uGb2, p, 0).g) * vol : vec3(0.0);
                if (debt > 0.0)
                {
                    CxGbufWeights(texelFetch(uGb1, p + ivec2(int(sMaxZ >> 31u), 0), 0), g);
                    add -= g.lmShare * debt;
                }
                if (writeRecord) imageStore(uLightRec, p, CxLightRecPack(vol, vec3(0.0), viewDepth, baked > 0.5, debt));
                vec4 hdr = imageLoad(uHdr, p);
                imageStore(uHdr, p, vec4(CxLitFloor(hdr.rgb + add), hdr.a));
            }
            else
            {
                if (writeRecord) imageStore(uLightRec, p, CxLightRecPack(vec3(0.0), vec3(0.0), viewDepth, baked > 0.5, 0.0));
            }
        }
        else
        {
            vec3 worldPos = h.xyz / h.w;
            vec3 V = normalize(uEyePos - worldPos);

            // The per-fragment material state CxLoopSpec and CxSpecLobe read, as the lit main set it before its first
            // light. cxSpecScale is rebuilt by the lit main's own CxSpecScaleOf, on this V; the sheen comes off the
            // draw's record by slot, through the lit main's own CxSheenOf.
            // g.rough is a unorm8 round-trip, so a fragment whose roughness sits within 1/255 of the light.hidden
            // ceiling can land on the other side of CxGlossy/CxGlossW here than it did forward. A lane's precision,
            // stated in the spec; not for this stage to paper over.
            cxSpecScale = CxSpecScaleOf(g.specC, max(dot(g.N, V), 0.0), g.rough, g.coat);
            cxF0 = g.specC; cxSpec = g.spec;
            cxCoat = g.coat; cxCoatRough = g.coatRough;
            CxSheenOf(uDraw[g.slot].ext1, cxSheen, cxSheenRough);
            cxFresnel = g.fresnel;
            cxModern = (g.flags & CX_GB_STOCKLOBE) != 0u ? 0.0 : 1.0;
            cxRecvShadow = (g.flags & CX_GB_NOSHADOW) != 0u ? 0.0 : 1.0;
            cxFragNormal = (g.flags & CX_GB_NORMALMAP) != 0u;
            cxTransl = 1.0 - clamp(uDraw[g.slot].rot.w, 0.0, 1.0);
            CxGbufFade(texelFetch(uGb2, p, 0).r, g);
            cxSurfFade = g.surfFade;

            // CX-188 step 3: the pixel's shadows, chosen and filtered once before the walk. A live record that
            // answers nothing here is a fallback to the hardware tap, which is counted rather than left silent.
            if (uLocalCubes > 0 && (uTiles == 0 || sTileHasCube != 0u))
            {
                CxShGather(ivec2(gl_GlobalInvocationID.xy), viewDepth, g.N);
                // CX-188 budget: the walk's fallback switch. With a record, the record IS the pixel's shadow budget and
                // a light it does not hold is lit unshadowed; with none, every shadowing light takes the hardware tap,
                // as it did before the budget -- a pixel the record missed must not lose its shadows outright.
                cxShMiss = cxShHave ? 0.0 : 1.0;
                // the record pass's own gate (shadow.cubedist, the receiver flag, shadow.cap), so a pixel that was
                // never owed a record is not counted as having missed one
                if (uShRes > 0 && !cxShHave && uLocalSoft.w > 0.0 && cxRecvShadow > 0.0
                    && (uLocalPcss.w <= 0.0 || viewDepth < uLocalPcss.w)) miss = 1u;
                // A pixel the record missed borrows the nearest texel's slots and visibilities in shipped walk (no
                // CxLocalShadowQ in the program at all); the CX_SH_INLOOP escape taps each slot itself instead.
                if (miss != 0u)
                {
                    cxShSlot = cxShNear;
#ifdef CX_SH_INLOOP
                    cxShVis = vec4(CxShHard(cxShNear.x, worldPos, g.N, onMover, viewDepth),
                                   CxShHard(cxShNear.y, worldPos, g.N, onMover, viewDepth),
                                   CxShHard(cxShNear.z, worldPos, g.N, onMover, viewDepth),
                                   CxShHard(cxShNear.w, worldPos, g.N, onMover, viewDepth));
#else
                    cxShVis = cxShNearVis;
#endif
                    cxShHave = true;
                    cxShMiss = 0.0;
                }
            }
            else
            {
                cxShHave = false;
                cxShMiss = 0.0;
            }
            vec3 spec, lmSub;
            vec3 acc = uTiles != 0
                ? CxClusteredLightLmCached(worldPos, g.N, V, viewDepth, onMover, g.rough, g.spec, baked, spec, lmSub)
                : CxClusteredLightLm(worldPos, g.N, V, viewDepth, onMover, g.rough, g.spec, baked,
                                     g.lmTexel, g.lmMover, g.lmPick, spec, lmSub);
            walking = true;
            walked = cxWalkN;
            vec3 vol = CxLightVolume(worldPos);
            acc += vol; cxAmbWalk += vol;
            float debt = uMoverOccOn != 0 && baked > 0.5 ? CxDeferredMoverOwe(p - uRect.xy, viewDepth) : 0.0;
            if (acc == vec3(0.0) && spec == vec3(0.0) && lmSub == vec3(0.0) && debt <= 0.0)
            {
                if (writeRecord) imageStore(uLightRec, p, CxLightRecPack(vec3(0.0), vec3(0.0), viewDepth, baked > 0.5, 0.0));
            }
            else
            {
                // the weights are fetched again here, after the walk; the offset (0, since a view depth's sign bit is
                // clear) is one the compiler cannot prove, so it cannot merge this fetch with the top one and hold G1 live
                CxGbufWeights(texelFetch(uGb1, p + ivec2(int(sMaxZ >> 31u), 0), 0), g);
                // The exact linear correction the twin's weights were written for (docs/spec/deferred-lighting.md). The
                // film's own term, g.specT x CxFilmStatics, is the CX_FILM_PASS dispatch's: linear, so it adds exactly.
                float owe = min(lmSub.x / max(g.lmLum, 1e-5) + lmSub.y + debt, 1.0);
                // the ambient class leaves the diffuse weight for its own (Wa), as stock's AmbientLight does
                vec3 ambAdd = cxAmbWalk != vec3(0.0)
                            ? CxGbufAmbT(texelFetch(uGb2, p + ivec2(int(sMaxZ >> 31u), 0), 0).g) * cxAmbWalk
                            : vec3(0.0);
                vec3 add = g.diffT * (acc - cxAmbWalk) + g.specT * spec - g.lmShare * owe + ambAdd;
                // stored the moment it exists: carried to the end of main, its four words sat live across the whole walk
                // and the mirror tap's rung went from 0.0 to 2.2 ms (82b7b4e)
                if (writeRecord) imageStore(uLightRec, p, CxLightRecPack(acc, spec, viewDepth, baked > 0.5, owe));
                vec4 hdr = imageLoad(uHdr, p);
                // alpha is the probe capture's 1 / distance, which this pass never runs for: hand it back untouched
                // a negative light's `add` is below zero: the pixel takes it and stops at black, as the framebuffer does
                imageStore(uHdr, p, vec4(CxLitFloor(hdr.rgb + add), hdr.a));
            }
        }
#endif
    }
    if (miss != 0u) atomicAdd(sMiss, miss);
#ifndef CX_FILM_PASS
    // the period line's lights per pixel, reduced a wave (or a tile) before one atomic each reaches the buffer
    if (uWalkCount != 0)
    {
#ifdef CX_WALK_WAVE
        uint wPx = subgroupAdd(walking ? 1u : 0u), wSum = subgroupAdd(walked), wMax = subgroupMax(walked);
        if (subgroupElect() && wPx != 0u)
        { atomicAdd(uDefStats[8], wPx); atomicAdd(uDefStats[9], wSum); atomicMax(uDefStats[10], wMax); }
#else
        if (walking) { atomicAdd(sWalkPx, 1u); atomicAdd(sWalkSum, walked); atomicMax(sWalkMax, walked); }
#endif
    }
#endif
    barrier();
    if (lane == 0u && sMiss != 0u) atomicAdd(uDefStats[2], sMiss);
#if !defined(CX_FILM_PASS) && !defined(CX_WALK_WAVE)
    if (lane == 0u && sWalkPx != 0u)
    { atomicAdd(uDefStats[8], sWalkPx); atomicAdd(uDefStats[9], sWalkSum); atomicMax(uDefStats[10], sWalkMax); }
#endif
}
