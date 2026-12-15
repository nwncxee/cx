// CX-188 step 3 (ADR 0029): the deferred path's SHADOW pass -- one invocation per record texel, run between the
// cutout pass and cx_deferred_cs. For each deferred pixel it picks the shadow.perpixel shadow-casting lights
// contributing most to that pixel, evaluates each one's cube visibility ONCE through the cheap filter
// (CxLocalShadowFast), fades a lane sitting near the budget's edge toward unshadowed (CxShFade, so the budget's
// membership step is invisible rather than a crawling contour), and writes the four verdicts plus the surface's
// own depth and normal into the visibility record (cx_shrec). cx_deferred_cs's light walk then READS a light's shadow out of that record instead of
// filtering it inline per candidate, which is what the forward loop had to do for every material that might
// need one.
// <para>The choice is per PIXEL, never per tile or froxel (#336: a per-cluster choice draws the grid on screen),
// and it is ranked by CxLightRank -- the light's irradiance at the pixel, a function of POSITION only, which is
// the one score the forward cap and the hot-light cap also order by. No surface term is in it: the contour that
// separates the lights keeping a shadow from the ones that do not must not follow the normal map. With the
// budget off the score is -f2, which is the pre-budget order exactly.</para>
// Its light list is the FROXEL table, the forward loop's own input, so the record's top-N is the top-N the
// forward path would have shadowed. Matched by slot, so the two lists need not agree. The walk's tile list is the
// union of the froxels its pixels read, so a light it holds that reaches a pixel is in that pixel's froxel too,
// and so a candidate here; only the no-table fallback (every light tested per tile) can hold one this list never
// saw, which is then lit UNSHADOWED there and not counted, never having been a candidate.
#version 460 core
#ifdef CX_WALK_WAVE
#extension GL_KHR_shader_subgroup_ballot : require
#extension GL_KHR_shader_subgroup_arithmetic : require
#endif
layout(local_size_x = 8, local_size_y = 8) in;

/// This invocation's SCREEN pixel centre -- the gl_FragCoord.xy of the fragment that wrote the record it reads.
/// The froxel lookup is defined in terms of it. Set first in main.
vec2 cxPixel;
#define CX_PIXEL cxPixel
#define CX_CLUSTER_XY ((cxPixel - uTile.xy) / uTile.zw)
#define CX_CLUSTER_FRAG

#include "cx_pass.glsl"
#include "cx_chartbuf.glsl"
#include "cx_gbuf.glsl"
#include "cx_shrec.glsl"
#include "cx_localshadow.glsl"
// The walk's own library, for ONE reason: CxLightSlot, CxLightImportance and CxPointLight are the rules this
// pass has to mirror, and a second transcription of the engine's light curve is what ADR 0029 exists to avoid.
// CxClusteredLightLm itself is unreferenced here and compiles out.
#include "cx_lightfrag.glsl"
#include "cx_shpick.glsl"

layout(binding = 3) uniform usampler2D uGb0;
layout(binding = 7) uniform sampler2D uGbDepth;
layout(rgba8, binding = 0) uniform writeonly image2D uOutVis;
layout(rg32ui, binding = 1) uniform writeonly uimage2D uOutKey;

uniform ivec4 uRect;     // the render viewport: xy = origin in window pixels, zw = size
uniform mat4 uInvVp;     // inverse of the JITTERED view-projection the prepass rasterised with
uniform mat4 uProj;      // ...and that projection, whose depth row linearises the buffer
uniform mat4 uView;      // world -> view matrix for the cooperative tile sphere cull
uniform ivec2 uShSize;   // the record's own size in texels
uniform int uShRes;      // shadow.deferredres: the record's divisor, 1 = full resolution, 2 = half
uniform int uLightCount; // uploaded lights this frame; cooperative tile gather runs up to 512
uniform int uTiles;      // 0 = froxel list parity mode; non-zero = cooperative tile cube list

/// [3] shadow-casting lights left UNSHADOWED past shadow.perpixel's budget (the walk hardware-taps them only on
/// a pixel with no record at all). A budget with a counter, never a budget with a silence. Shared with
/// cx_deferred_cs (DeferredLights owns the buffer).
layout(std430, binding = 14) buffer CxDeferredStats { uint uDefStats[]; };

/// Max shadow-casting lights held in a tile's shared cache; falls back to CxShRank if exceeded.
const uint CX_SH_TILE_CAP = 128u;
const float CX_SH_TILE_SLACK = 1e-3;

shared uint sDrop, sMinZ, sMaxZ, sZMask, sNearMaxZ, sFarMinZ, sNearMask, sFarMask, sShCount;
shared vec4 sShPosR[CX_SH_TILE_CAP];
shared vec4 sShLinRW[CX_SH_TILE_CAP];
shared uint sShMeta[CX_SH_TILE_CAP];

/// View-space bounding box of the screen area spanned by this 8x8 record workgroup across [<paramref name="zLo"/>, <paramref name="zHi"/>].
void CxShTileBoxRange(float zLo, float zHi, out vec3 lo, out vec3 hi)
{
    vec2 sz = vec2(uRect.zw);
    vec2 t0 = vec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy * uint(uShRes));
    vec2 t1 = min(t0 + vec2(gl_WorkGroupSize.xy * uint(uShRes)), sz);
    vec2 pad = 2.0 / sz;
    vec2 n0 = 2.0 * t0 / sz - 1.0 - pad, n1 = 2.0 * t1 / sz - 1.0 + pad;
    float d0 = zLo * (1.0 - CX_SH_TILE_SLACK);
    float d1 = zHi * (1.0 + CX_SH_TILE_SLACK);
    lo = vec3(1e30); hi = vec3(-1e30);
    for (int c = 0; c < 8; c++)
    {
        float d = (c & 4) == 0 ? d0 : d1;
        vec3 p = vec3(((c & 1) == 0 ? n0.x : n1.x) * d / uProj[0].x,
                      ((c & 2) == 0 ? n0.y : n1.y) * d / uProj[1].y,
                      -d);
        lo = min(lo, p); hi = max(hi, p);
    }
}

/// Active depth-slice overlap test for one light against one depth band.
bool CxShBandSliceHit(float ez, float rEff, float zSlack, float zLo, float zHi, uint zMask)
{
    float dMin = max(-ez - rEff - zSlack, zLo);
    float dMax = min(-ez + rEff + zSlack, zHi);
    if (!(dMin <= dMax)) return false;
    uint z0 = uint(clamp(CxClusterSlice(dMin), 0, 23));
    uint z1 = uint(clamp(CxClusterSlice(dMax), 0, 23));
    return (zMask & ((2u << max(z0, z1)) - (1u << z0))) != 0u;
}

/// <see cref="CxPointLight"/> reading pre-linearized colour and reach cutoff from the workgroup cache.
/// <paramref name="conePad"/> widens the facing check by CX_SH_CONE_SIN at half resolution while leaving ndlRaw exact.
bool CxShPointLight(vec4 pr, vec4 linRW, vec3 worldPos, vec3 N, float conePad,
                    out vec3 c, out float att, out float f2, out float ndlRaw, out float ndl)
{
    c = vec3(0.0); att = 0.0; f2 = 0.0; ndlRaw = 0.0; ndl = 0.0;
    float rr = pr.w * pr.w;
    vec3 d = pr.xyz - worldPos;
    float dd = dot(d, d);
    if (rr <= 0.0 || dd > rr) return false;
    float rw = linRW.w;
    if (rw <= 0.0) return false;
    f2 = dd / rr;
    float fade = 1.0 - f2;
    if (rw < 1e29)
    {
        if (f2 > rw) return false;
        fade *= min((rw - f2) / (rw * 0.3), 1.0);
    }
    c = linRW.rgb;
    if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    att = uFalloff.x * fade / (at.x + at.y * f2);
    if (uHot.x > 0.0)
    {
        float t = max(1.0 - f2 / (uHot.y * uHot.y), 0.0);
        att += uHot.x * fade * t * t / at.x;
    }
    att = max(att, 0.0);
    float invD = inversesqrt(max(dd, 1e-8));
    vec3 L = d * invD;
    ndlRaw = dot(N, L);
    float s = uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0);
    float surfFade = cxSurfFade.w > 0.0 ? clamp((dot(cxSurfFade.xyz, L) + conePad) * cxSurfFade.w, 0.0, 1.0) : 1.0;
    ndl = CxWrap(ndlRaw + conePad, max(s, uWrapN)) * surfFade;
    return true;
}

/// <see cref="CxShRank"/> reading only cube-casting lights pre-culled and pre-linearized in shared memory.
uint CxShRankTile(vec3 worldPos, vec3 N, float baked, float conePad, out ivec4 ks, out vec4 kn, out vec4 kw, out float rDrop)
{
    vec4 kf = vec4(CX_RANK_NONE); ks = ivec4(-1); kn = vec4(0.0);
    int kN = CxShadowBudget(CX_SH_MAX);
    uint cand = 0u;
    float k5 = 0.0;
    uint count = min(sShCount, CX_SH_TILE_CAP);
    for (uint k = 0u; k < count; k++)
    {
        uint meta = sShMeta[k];
        if (baked > 0.5 && (meta & 0x80000000u) != 0u) continue;
        int slot = int(meta & 0x7fffffffu);
        vec3 c; float att, f2, ndlRaw, ndl;
        if (!CxShPointLight(sShPosR[k], sShLinRW[k], worldPos, N, conePad, c, att, f2, ndlRaw, ndl)) continue;
        if (!(ndl > 0.0)) continue;
        cand++;
        CxShKeep(slot, ndlRaw, CxLightRank(att, c, f2), kf, ks, kn, k5);
    }
    return CxShFinish(kf, k5, kN, cand, ks, kw, rDrop);
}

void main()
{
    uint lane = gl_LocalInvocationIndex;
    if (lane == 0u)
    {
        sDrop = 0u; sMinZ = 0xffffffffu; sMaxZ = 0u; sZMask = 0u;
        sNearMaxZ = 0u; sFarMinZ = 0xffffffffu; sNearMask = 0u; sFarMask = 0u;
        sShCount = 0u;
    }
    barrier();

    ivec2 r = ivec2(gl_GlobalInvocationID.xy);
    bool mine = all(lessThan(r, uShSize));
    ivec2 p = r * uShRes + uRect.xy;
    cxPixel = vec2(p) + 0.5;

    bool needRec = false;
    float viewDepth = 0.0, baked = 0.0, onMover = 0.0;
    vec3 worldPos = vec3(0.0), N = vec3(0.0);
    if (mine)
    {
        // The screen pixel this texel READS: at half resolution the top-left of its 2x2 block. The reader
        // weights the texel as if it sat at the block's CENTRE, which buys symmetric weights -- four texels
        // at 9/16, 3/16, 3/16 and 1/16 for every pixel -- at the price of shifting the half-resolution shadow
        // field by half a full-resolution pixel on each axis. A uniform sub-pixel shift, against a weighting
        // that would otherwise read one texel alone for a quarter of the pixels and mix none of the rotations.
        float ndcZ = texelFetch(uGbDepth, p, 0).r;
        viewDepth = CxDepthViewZ(ndcZ, uProj);
        CxGbuf g;
        if (CxGbufReadHead(texelFetch(uGb0, p, 0), viewDepth, uGbDepth, p, uProj, g))
        {
            cxRecvShadow = (g.flags & CX_GB_NOSHADOW) != 0u ? 0.0 : 1.0;
            cxFragNormal = (g.flags & CX_GB_NORMALMAP) != 0u;
            // shadow.cubedist and the receiver's own flag, exactly as the walk computes them: a pixel that owes
            // no cube read at all gets no record, and the walk's own dfade then reads 1 for every light.
            float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0)
                        * cxRecvShadow;
            // shadow.cap 0 means "every light, one hardware tap", so it stands the record -- and with it the
            // per-pixel budget -- down outright. Otherwise the deferred budget is shadow.perpixel up to the
            // record's CX_SH_MAX, not the forward cap's two named slots.
            if (dfade > 0.0 && uLocalSoft.w > 0.0)
            {
                vec4 h = uInvVp * vec4(2.0 * (cxPixel - vec2(uRect.xy)) / vec2(uRect.zw) - 1.0, ndcZ, 1.0);
                if (abs(h.w) > 1e-6)
                {
                    worldPos = h.xyz / h.w;
                    N = g.N;
                    baked = (g.flags & CX_GB_BAKED) != 0u ? 1.0 : 0.0;
                    onMover = (g.flags & CX_GB_ONMOVER) != 0u ? 1.0 : 0.0;
                    needRec = true;
                }
            }
        }
    }

    bool canTile = uTiles != 0 && uLocalCubes > 0 && uLightCount <= 512;
    uint zBit = 0u;
    if (canTile && needRec)
    {
        zBit = 1u << uint(clamp(CxClusterSlice(viewDepth), 0, 23));
        if (baked < 0.5) zBit |= 0x01000000u;
    }
#ifdef CX_WALK_WAVE
    if (canTile)
    {
        uint zLo = subgroupMin(needRec ? floatBitsToUint(viewDepth) : 0xffffffffu);
        uint zHi = subgroupMax(needRec ? floatBitsToUint(viewDepth) : 0u);
        uint zm = subgroupOr(zBit);
        if (subgroupElect())
        {
            atomicMin(sMinZ, zLo);
            atomicMax(sMaxZ, zHi);
            if (zm != 0u) atomicOr(sZMask, zm);
        }
    }
#else
    if (canTile && needRec)
    {
        uint zd = floatBitsToUint(viewDepth);
        atomicMin(sMinZ, zd);
        atomicMax(sMaxZ, zd);
        atomicOr(sZMask, zBit);
    }
#endif
    barrier();

    bool tiled = canTile && sMinZ <= sMaxZ;
    float tileZLo = tiled ? uintBitsToFloat(sMinZ) : 0.0;
    float tileZHi = tiled ? uintBitsToFloat(sMaxZ) : 0.0;
    bool splitZ = tiled && tileZHi > tileZLo * 1.35;
    if (splitZ)
    {
        float zMid = sqrt(tileZLo * tileZHi);
        bool inNear = needRec && viewDepth <= zMid;
        bool inFar = needRec && viewDepth > zMid;
#ifdef CX_WALK_WAVE
        uint nHi = subgroupMax(inNear ? floatBitsToUint(viewDepth) : 0u);
        uint fLo = subgroupMin(inFar ? floatBitsToUint(viewDepth) : 0xffffffffu);
        uint nM = subgroupOr(inNear ? zBit : 0u);
        uint fM = subgroupOr(inFar ? zBit : 0u);
        if (subgroupElect())
        {
            if (nHi != 0u) atomicMax(sNearMaxZ, nHi);
            if (fLo != 0xffffffffu) atomicMin(sFarMinZ, fLo);
            if (nM != 0u) atomicOr(sNearMask, nM);
            if (fM != 0u) atomicOr(sFarMask, fM);
        }
#else
        if (inNear) { atomicMax(sNearMaxZ, floatBitsToUint(viewDepth)); atomicOr(sNearMask, zBit); }
        else if (inFar) { atomicMin(sFarMinZ, floatBitsToUint(viewDepth)); atomicOr(sFarMask, zBit); }
#endif
        barrier();
    }
    if (tiled)
    {
        bool hasBand1 = splitZ && sMinZ <= sNearMaxZ && sFarMinZ <= sMaxZ;
        float zHi0 = hasBand1 ? uintBitsToFloat(sNearMaxZ) : tileZHi;
        float zLo1 = hasBand1 ? uintBitsToFloat(sFarMinZ) : tileZLo;
        uint mask0 = hasBand1 ? sNearMask : sZMask;
        uint mask1 = hasBand1 ? sFarMask : 0u;
        uint tileZMask0 = mask0 & 0x00ffffffu;
        uint tileZMask1 = mask1 & 0x00ffffffu;
        bool anyUnbaked0 = (mask0 & 0x01000000u) != 0u;
        bool anyUnbaked1 = (mask1 & 0x01000000u) != 0u;
        vec3 lo0, hi0, lo1 = vec3(0.0), hi1 = vec3(0.0);
        CxShTileBoxRange(tileZLo, zHi0, lo0, hi0);
        if (hasBand1) CxShTileBoxRange(zLo1, tileZHi, lo1, hi1);
        float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
        float r2Cut = uReach > 0.0 ? uReach * uReach : 1e30;
        float zSlack0 = CX_SH_TILE_SLACK * zHi0;
        float zSlack1 = CX_SH_TILE_SLACK * tileZHi;
        int nLights = max(uLightCount, 0);
        for (int i = int(lane); i < nLights; i += int(gl_WorkGroupSize.x * gl_WorkGroupSize.y))
        {
            vec4 cs = uLights[i * 2 + 1];
            int w = int(cs.w);
            int slot = CxLightSlot(w);
            bool isStatic = CxLightIsStatic(w);
            bool want0 = !isStatic || anyUnbaked0;
            bool want1 = hasBand1 && (!isStatic || anyUnbaked1);
            if (slot < 0 || (!want0 && !want1)) continue;
            vec4 pr = uLights[i * 2];
            float rr = pr.w * pr.w;
            if (rr <= 0.0) continue;
            vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
            float d20 = 1e30, d21 = 1e30;
            if (want0)
            {
                vec3 dv0 = e - clamp(e, lo0, hi0);
                d20 = dot(dv0, dv0);
                want0 = d20 <= rr * (rMax * rMax);
            }
            if (want1)
            {
                vec3 dv1 = e - clamp(e, lo1, hi1);
                d21 = dot(dv1, dv1);
                want1 = d21 <= rr * (rMax * rMax);
            }
            if (!want0 && !want1) continue;
            vec3 cLin = CxLightLinear(cs.rgb);
            float rw = min(r2Cut, CxReachCut(abs(cLin)));
            if (rw <= 0.0) continue;
            if (rw < 1e29)
            {
                want0 = want0 && d20 <= rr * rw;
                want1 = want1 && d21 <= rr * rw;
                if (!want0 && !want1) continue;
            }
            float rEff = pr.w * min(sqrt(rw), rMax);
            bool sliceHit = (want0 && CxShBandSliceHit(e.z, rEff, zSlack0, tileZLo, zHi0, tileZMask0))
                         || (want1 && CxShBandSliceHit(e.z, rEff, zSlack1, zLo1, tileZHi, tileZMask1));
            if (!sliceHit) continue;
            uint idx = atomicAdd(sShCount, 1u);
            if (idx < CX_SH_TILE_CAP)
            {
                sShPosR[idx] = pr;
                sShLinRW[idx] = vec4(cLin, rw);
                sShMeta[idx] = uint(slot) | (isStatic ? 0x80000000u : 0u);
            }
        }
    }
    barrier();

    bool useTile = tiled && sShCount <= CX_SH_TILE_CAP;
    vec4 vis = vec4(1.0);
    uvec2 rec = uvec2(0u);
    uint drop = 0u;
    if (needRec)
    {
        if (tiled && sShCount == 0u)
        {
            rec = uvec2(0u, CxShPackKey(viewDepth, N));
        }
        else
        {
            ivec4 ks; vec4 kn, kw; float rDrop;
            float conePad = uShRes > 1 ? CX_SH_CONE_SIN : 0.0;
            drop = useTile
                ? CxShRankTile(worldPos, N, baked, conePad, ks, kn, kw, rDrop)
                : CxShRank(worldPos, N, viewDepth, baked, conePad, ks, kn, kw, rDrop);
            // the reader's bilateral upsample mixes the four interleaved rotations: 16 distinct tap
            // positions per screen 2x2 at half resolution
            vis = CxShTapRecord(ks, kn, kw, rDrop, worldPos, N, onMover, viewDepth, CxShRot(r));
            rec = uvec2(CxShPackSlots(ks), CxShPackKey(viewDepth, N));
        }
    }
    if (mine)
    {
        imageStore(uOutVis, r, vis);
        // a record with no key is no record: the reader drops it rather than reading a stale texel
        imageStore(uOutKey, r, uvec4(rec, 0u, 0u));
    }
    if (drop != 0u) atomicAdd(sDrop, drop);
    barrier();
    if (lane == 0u && sDrop != 0u) atomicAdd(uDefStats[3], sDrop);
}
