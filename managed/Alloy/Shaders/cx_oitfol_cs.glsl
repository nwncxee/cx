// CX-786: once-per-pixel deferred lighting for stock-shader soft-alpha foliage accumulated by LitOitFoliage.
// Reads the weighted-average foliage albedo, normal, and linear view depth from uFolAlbedo/uFolNormal, evaluates
// sun + sun shadow, ambient + sky view + probe directional shape, tile-cached point lights + light volume + 1-slot
// cube shadow, rain wetness, area border haze, and scene/volumetric fog once per covered pixel, then adds the
// weighted lit colour into uAccum so the existing OIT resolve composites foliage and forward blended layers together.
#version 460 core
#ifdef CX_WALK_WAVE
#extension GL_KHR_shader_subgroup_ballot : require
#extension GL_KHR_shader_subgroup_arithmetic : require
#endif
layout(local_size_x = 16, local_size_y = 16) in;

#define CX_NO_SYNTH 1
#define CX_LIT_MATERIAL 1
#define CX_BLENDED_LIT 1
#define CX_NO_HOT 1
#define CX_SKY_VIEW 1

vec2 cxPixel;
#define CX_PIXEL cxPixel
#define CX_CLUSTER_XY ((cxPixel - uTile.xy) / uTile.zw)
#define CX_CLUSTER_FRAG

#include "cx_pass.glsl"
#include "cx_ssr.glsl"
#include "cx_skyview.glsl"
#include "cx_localshadow.glsl"
#include "cx_sunshadow.glsl"

layout(binding = 28) uniform sampler3D uLightVol;
uniform vec4 uLightVolMap;
uniform int uLightVolLive;

#include "cx_lightfrag.glsl"
#include "cx_material.glsl"
#include "cx_defblk.glsl"
#include "cx_fogterms.glsl"
#include "cx_fog.glsl"
#include "cx_border.glsl"
#include "cx_wx_map.glsl"
#include "cx_wx_edge.glsl"
#include "cx_wx_look.glsl"

layout(binding = 3) uniform sampler2D uFolAlbedo;
layout(binding = 4) uniform sampler2D uFolNormal;
layout(rgba16f, binding = 0) uniform image2D uAccum;

uniform vec4 uWeather;
uniform vec4 uWeatherLook;
uniform int uDisplayBlend;

const float CX_OIT_FOL_INV_DEPTH_SCALE = 16.0;
const float CX_FOL_SPEC = 0.04;
const float CX_FOL_ROUGH = 0.55;
const float CX_FOL_MID_GREY = 0.2176;
const vec3 CX_FOL_ENV_GREY_LIN = vec3(0.4098);
const float CX_FOL_PORO_ROUGH = 0.85;

const uint CX_FOL_TILE_CAP = 2u * CX_CLUSTER_CAP;
const uint CX_FOL_TILE_LIGHTS = 4096u;
const float CX_FOL_TILE_SLACK = 1e-3;

shared uint sList[CX_FOL_TILE_CAP];
shared uint sBits[CX_FOL_TILE_LIGHTS / 32u];
shared vec4 sTilePosR[CX_FOL_TILE_CAP];
shared uvec2 sTileLinRW[CX_FOL_TILE_CAP];
shared float sTileInvFade[CX_FOL_TILE_CAP];
shared uint sTileMeta[CX_FOL_TILE_CAP];
shared uint sN, sMinZ, sMaxZ, sZMask, sAnyMine;

void CxFolTileBox(out vec3 lo, out vec3 hi)
{
    vec2 sz = vec2(uRect.zw);
    vec2 t0 = vec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy), t1 = min(t0 + vec2(gl_WorkGroupSize.xy), sz);
    vec2 pad = 2.0 / sz;
    vec2 n0 = 2.0 * t0 / sz - 1.0 - pad, n1 = 2.0 * t1 / sz - 1.0 + pad;
    float d0 = uintBitsToFloat(sMinZ) * (1.0 - CX_FOL_TILE_SLACK), d1 = uintBitsToFloat(sMaxZ) * (1.0 + CX_FOL_TILE_SLACK);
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

bool CxFolTileReaches(int i, vec3 lo, vec3 hi, uint zMask)
{
    vec4 pr = uLights[i * 2];
    vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
    vec3 dv = e - clamp(e, lo, hi);
    float d2 = dot(dv, dv);
    float rr = pr.w * pr.w;
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    if (rr <= 0.0 || d2 > rr * (rMax * rMax)) return false;
    float rCut = pr.w * rMax;
    if (uBorderColor.w > 0.0 && max(length(e) - rCut, 0.0) >= uBorderColor.w) return false;
    float zPad = CX_FOL_TILE_SLACK * max(uintBitsToFloat(sMaxZ), pr.w);
    int lz0 = clamp(CxClusterSlice(max(-e.z - rCut - zPad, uZ.x)), 0, 23);
    int lz1 = clamp(CxClusterSlice(max(-e.z + rCut + zPad, uZ.x)), 0, 23);
    uint lm = (lz1 >= 23 ? 0xffffffffu : ((1u << uint(lz1 + 1)) - 1u)) & ~((1u << uint(lz0)) - 1u);
    if ((zMask & lm) == 0u) return false;
    if (uLightFloor > 0.0)
    {
        vec4 cs = uLights[i * 2 + 1];
        float rc = CxReachCut(abs(CxLightLinear(cs.rgb)));
        if (rc <= 0.0 || (rc < 1.0 && d2 > rr * rc)) return false;
    }
    return true;
}

void CxFolTileGather(uint lane, vec3 lo, vec3 hi, uint zMask)
{
    uint limit = min(uint(uLightCount), CX_FOL_TILE_LIGHTS);
    if (uTiles == 2)
    {
        for (uint li = lane; li < limit; li += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
            if (CxFolTileReaches(int(li), lo, hi, zMask))
                atomicOr(sBits[li >> 5u], 1u << (li & 31u));
        return;
    }
    vec2 a = vec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy + uvec2(uRect.xy)) + 0.5;
    vec2 b = min(a + vec2(gl_WorkGroupSize.xy) - 1.0, vec2(uRect.xy + uRect.zw) - 0.5);
    ivec2 c0 = clamp(ivec2((a - uTile.xy) / uTile.zw), ivec2(0), uGrid.xy - 1);
    ivec2 c1 = clamp(ivec2((b - uTile.xy) / uTile.zw), ivec2(0), uGrid.xy - 1);
    int z1 = CxClusterSlice(uintBitsToFloat(sMaxZ));
    for (int z = CxClusterSlice(uintBitsToFloat(sMinZ)); z <= z1; z++)
    {
        if ((zMask & (1u << uint(clamp(z, 0, 23)))) == 0u) continue;
        for (int y = c0.y; y <= c1.y; y++)
            for (int x = c0.x; x <= c1.x; x++)
            {
                uint cl = uint(x + uGrid.x * (y + uGrid.y * z));
                uint n = CxClusterWalk(cl);
                for (uint k = lane; k < n; k += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
                {
                    uint li = uClIdx[cl * CX_CLUSTER_CAP + k];
                    if (li >= limit) continue;
                    uint wIdx = li >> 5u, wBit = 1u << (li & 31u);
                    if ((sBits[wIdx] & wBit) != 0u) continue;
                    if (CxFolTileReaches(int(li), lo, hi, zMask))
                        atomicOr(sBits[wIdx], wBit);
                }
            }
    }
}

void CxFolTileCompact(uint lane)
{
    uint words = min((uint(uLightCount) + 31u) / 32u, CX_FOL_TILE_LIGHTS / 32u);
    if (lane >= words) return;
    uint allN = 0u, at = 0u;
    for (uint w = 0u; w < words; w++)
    {
        uint c = uint(bitCount(sBits[w]));
        if (w < lane) at += c;
        allN += c;
    }
    for (uint m = sBits[lane]; m != 0u; m &= m - 1u, at++)
        if (at < CX_FOL_TILE_CAP) sList[at] = lane * 32u + uint(findLSB(m));
    if (lane == 0u) sN = min(allN, CX_FOL_TILE_CAP);
}

void CxFolTilePreload(uint lane)
{
    uint total = min(sN, CX_FOL_TILE_CAP);
    float r2 = uReach > 0.0 ? uReach * uReach : 65504.0;
    for (uint k = lane; k < total; k += gl_WorkGroupSize.x * gl_WorkGroupSize.y)
    {
        uint li = sList[k];
        vec4 pr = uLights[li * 2u];
        vec4 cs = uLights[li * 2u + 1u];
        vec3 cLin = clamp(CxLightLinear(cs.rgb), vec3(-65504.0), vec3(65504.0));
        float rw = clamp(min(r2, CxReachCut(abs(cLin))), 0.0, 65504.0);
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
        int slot = CxLightSlot(int(cs.w));
        sTileMeta[k] = uint(clamp(slot + 16, 0, 0x7fff));
    }
}

vec3 CxFolWalkTile(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float rough, float specularity,
                   bool wantSpec, out vec3 spec)
{
    spec = vec3(0.0);
    vec3 vol = CxLightVolume(worldPos);
    uint n = sN;
    if (n == 0u) { cxAmbWalk = vol; return vol; }
    cxAmbWalk = vec3(0.0);
    vec3 acc = vec3(0.0);
    float NoV = clamp(dot(N, V), 1e-4, 1.0);
    float dfade = uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0;
    bool farSh = dfade <= 0.0;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float hotY2 = uHot.y * uHot.y;
    int capN = !farSh && uLocalCubes > 0 ? (uLocalSoft.w > 0.0 ? min(int(uLocalSoft.w), CxShadowBudget(1)) : CxShadowBudget(1)) : 0;
    float aLum = CX_RANK_NONE;
    int aSlot = -1;
    float aNdl = 0.0;
    vec3 aLit = vec3(0.0), aSpc = vec3(0.0);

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
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float f2 = dd * pr.w;
        if (f2 >= 1.0) continue;
        vec2 lrw1 = unpackHalf2x16(pLinRW.y);
        float rw = lrw1.y;
        if (rw <= 0.0 || (invFade > 0.0 && f2 > rw)) continue;
        int slot = int(meta & 0x7fffu) - 16;
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        if (tWrap <= -CX_SOFTEN && slot != -2) continue;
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
        vec2 lrw0 = unpackHalf2x16(pLinRW.x);
        vec3 cLin = vec3(lrw0, lrw1.x);
        if (slot == -2) { acc += cLin * att; cxAmbWalk += cLin * att; continue; }
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0);
        if (ndl <= 0.0) continue;
        vec3 unsh = CxPointDiffuse(cLin, att, ndlRaw, ndl);
        vec3 spc = vec3(0.0);
        if (wantSpec)
        {
            vec3 dif = cLin * (att * ndl);
            float spread = CxSrcSpread(dd * invD);
            vec3 H = normalize(V + L);
            float NoH = clamp(dot(N, H), 0.0, 1.0);
            float VoH = clamp(dot(H, V), 0.0, 1.0);
            float fv = CxFresnel(VoH);
            float NoL = clamp(ndlRaw, 0.0, 1.0);
            float lobe = CxSpecLobeH(NoH, NoL, fv, rough, specularity, spread);
            spc = dif * CX_LOOP_SPEC_H(lobe, NoH, NoL, NoV, VoH, fv, spread);
        }
        if (slot < 0 || capN <= 0) { acc += unsh; spec += spc; continue; }
        float lum = dot(abs(cLin), vec3(0.2126, 0.7152, 0.0722));
        if (att * lum < 0.002) { acc += unsh; spec += spc; continue; }
        float rank = CxLightRank(att, cLin, f2);
        if (rank > aLum)
        {
            if (aSlot >= 0) { acc += aLit; spec += aSpc; }
            aLum = rank; aSlot = slot; aNdl = ndlRaw; aLit = unsh; aSpc = spc;
        }
        else { acc += unsh; spec += spc; }
    }
    if (aSlot >= 0)
    {
        float sh = mix(1.0, CxLocalShadowQ(aSlot, worldPos, N, aNdl, 0.0, viewDepth, false), dfade);
        acc += aLit * mix(uLocalFloor, 1.0, sh); spec += aSpc * sh;
    }
    spec *= uDayDim;
    cxAmbWalk = cxAmbWalk * uDayDim + vol;
    return acc * uDayDim + vol;
}

void main()
{
    uint lane = gl_LocalInvocationIndex;
    if (lane == 0u)
    {
        sN = 0u;
        sMinZ = 0x7f7fffffu;
        sMaxZ = 0u;
        sZMask = 0u;
        sAnyMine = 0u;
    }
    uint words = min((uint(uLightCount) + 31u) / 32u, CX_FOL_TILE_LIGHTS / 32u);
    if (uTiles != 0 && uLightCount > 0 && lane < words) sBits[lane] = 0u;

    ivec2 p = ivec2(gl_GlobalInvocationID.xy) + uRect.xy;
    bool inBounds = all(lessThan(gl_GlobalInvocationID.xy, uvec2(uRect.zw)));
    vec4 folAlb = vec4(0.0);
    vec4 folNrm = vec4(0.0);
    bool mine = false;
    float viewDepth = 0.0;
    if (inBounds)
    {
        folAlb = texelFetch(uFolAlbedo, p, 0);
        if (folAlb.a > 1e-6 && !isnan(folAlb.a) && !isinf(folAlb.a))
        {
            folNrm = texelFetch(uFolNormal, p, 0);
            viewDepth = (folNrm.w / folAlb.a) * CX_OIT_FOL_INV_DEPTH_SCALE;
            mine = viewDepth > 1e-4 && !isnan(viewDepth) && !isinf(viewDepth);
        }
    }
    barrier();

    if (mine)
    {
        uint zb = floatBitsToUint(viewDepth);
        uint zm = 1u << uint(clamp(CxClusterSlice(viewDepth), 0, 23));
#ifdef CX_WALK_WAVE
        uint wMin = subgroupMin(zb), wMax = subgroupMax(zb), wMask = subgroupOr(zm);
        if (subgroupElect())
        {
            atomicMin(sMinZ, wMin);
            atomicMax(sMaxZ, wMax);
            atomicOr(sZMask, wMask);
            atomicOr(sAnyMine, 1u);
        }
#else
        atomicMin(sMinZ, zb);
        atomicMax(sMaxZ, zb);
        atomicOr(sZMask, zm);
        atomicOr(sAnyMine, 1u);
#endif
    }
    barrier();

    if (sAnyMine == 0u) return;

    if (uTiles != 0 && uLightCount > 0)
    {
        vec3 lo, hi;
        CxFolTileBox(lo, hi);
        CxFolTileGather(lane, lo, hi, sZMask);
        barrier();
        CxFolTileCompact(lane);
        barrier();
        CxFolTilePreload(lane);
        barrier();
    }

    if (!mine) return;

    float wSum = folAlb.a;
    float invW = 1.0 / wSum;
    vec3 albedo = max(folAlb.rgb * invW, vec3(0.0));
    if (any(isnan(albedo)) || any(isinf(albedo))) albedo = vec3(0.0);

    cxPixel = vec2(p) + 0.5;
    float ndcZ = uProj[3].z / viewDepth - uProj[2].z;
    vec4 h = uInvVp * vec4(2.0 * (cxPixel - vec2(uRect.xy)) / vec2(uRect.zw) - 1.0, ndcZ, 1.0);
    if (!(abs(h.w) > 1e-6)) return;
    vec3 worldPos = h.xyz / h.w;
    vec3 V = normalize(uEyePos - worldPos);

    vec3 rawN = folNrm.xyz;
    float nLen2 = dot(rawN, rawN);
    vec3 N = nLen2 > 1e-10 ? rawN * inversesqrt(nLen2) : V;

    // Rain wetness (snow stands the deferred foliage path down to LitBlended on the host).
    float rough = CX_FOL_ROUGH;
    float spec = CX_FOL_SPEC;
    cxModern = 0.0;
    cxFresnel = 0.0;
    float wxWet = 0.0;
    if (uWeather.x > 0.0)
    {
        float up = clamp(N.z, 0.0, 1.0);
        vec4 wxM = CxWetMap(worldPos.xy);
        bool wxMapped = CxWetMapped(wxM);
        float wxShelFb = wxMapped ? CxWetShelter(wxM, worldPos.z) : 1.0;
        vec3 wxFall = uCoverVp[3][3] == 0.0 ? vec3(0.0, 0.0, -1.0)
                    : normalize(vec3(uCoverVp[0][2], uCoverVp[1][2], uCoverVp[2][2]));
        if (wxFall.z > 0.0) wxFall = -wxFall;
        float wxFallDot = clamp(dot(N, -wxFall) / max(-wxFall.z, 0.2), 0.0, 1.0);
        float wxWetAmt = clamp(wxMapped ? wxM.x * uWxMapXf.w : uWeather.x, 0.0, 1.0);
        float wxWetExp = 0.0;
        if ((wxFallDot > 0.0 || up > 0.5) && wxWetAmt > 0.0)
        {
            if (wxMapped) wxWetExp = wxShelFb;
            else if (uCoverVp[3][3] == 0.0 || uWxEdge.x <= 0.0) wxWetExp = 1.0;
            else
            {
                vec4 wxClip = uCoverVp * vec4(worldPos + N * CX_WX_EDGE_BIAS_M, 1.0);
                vec3 wxNdc = wxClip.xyz / wxClip.w;
                wxWetExp = any(greaterThan(abs(wxNdc.xy), vec2(1.0))) || abs(wxNdc.z) > 1.0
                         ? wxShelFb
                         : texture(uSunShadow, vec4(wxNdc.xy * 0.5 + 0.5, uCoverLayer.x, wxNdc.z * 0.5 + 0.5 - CX_WX_EDGE_EPS));
            }
        }
        wxWet = min(wxWetAmt * wxWetExp * wxFallDot, 1.0);
        if (wxWet > 0.0)
        {
            float wxLum = dot(albedo, CX_WX_SOAK_LUMA);
            float wxPoro = CxWxPoroOf(rough, spec, 0.0, wxLum, false);
            rough = max(mix(rough, rough * mix(0.6, CX_FOL_PORO_ROUGH, wxPoro), wxWet), min(rough, uLightOcc.y));
            albedo = CxWetSoak(albedo, uWeatherLook.x * wxPoro * wxWet);
            cxFresnel = max(cxFresnel, wxWet * (1.0 - wxPoro));
        }
    }

    float NoV = max(dot(N, V), 0.0);
    vec3 specColor = vec3(min(1.0, max(albedo.r, max(albedo.g, albedo.b)) / CX_FOL_MID_GREY));
    cxF0 = specColor * spec;
    cxSpec = spec;
    cxCoat = 0.0; cxCoatRough = 0.0;
    cxSheen = vec3(0.0); cxSheenRough = 0.0;
    cxSpecScale = CxSpecScaleOf(specColor, NoV, rough, 0.0);
    float kd = 1.0 - mix(mix(spec, 1.0, CxFresnel(NoV) * cxFresnel), spec, sqrt(rough));

    // Sun + sun shadow (skipped when uAreaDiffuse is zero at night).
    float sunDot = dot(N, uAreaDir);
    float sunRaw = clamp(sunDot, 0.0, 1.0);
    float sunNdl = CxWrap(sunDot, uWrapN);
    float sunGate = CxSunShadowGate(sunNdl, sunDot, uSss, 0.0);
    float sunVis = (dot(uAreaDiffuse, uAreaDiffuse) > 0.0 && sunGate > 0.0)
                 ? CxSunShadow(worldPos, N, sunGate, sunRaw) : 1.0;
    vec3 sunSpec;
    vec3 sun = CxSunLight(N, sunVis, 1.0, sunSpec);
    vec3 sunSss = uAreaDiffuse * (sunVis * max(sunDot + uSss.x, 0.0) * uSss.y);

    // Point lights + baked ambient-class light volume + 1-slot cube shadow.
    bool wantSpec = cxFresnel > 0.0 || rough < 0.549;
    vec3 pointSpec = vec3(0.0);
    vec3 point;
    if (uTiles != 0)
    {
        point = CxFolWalkTile(worldPos, N, V, viewDepth, rough, spec, wantSpec, pointSpec);
    }
    else
    {
        vec3 lmSub;
        point = CxClusteredLightLm(worldPos, N, V, viewDepth, 0.0, rough, spec, 0.0, 0.0, vec4(0.0), vec4(-1.0), pointSpec, lmSub);
    }
    point -= cxAmbWalk;

    vec3 specLight = sunSpec * CxLoopSpec(CxSpecLobe(N, V, uAreaDir, rough, spec), N, V, uAreaDir) + pointSpec;
    vec3 diffuse = sun + sunSss + point;

    float ambDir = mix(0.15, 1.0, sunRaw);
    vec3 ambShape = vec3(ambDir);
    if (uMaterial.y > 0.0 && uProbeMips > 0.0)
        ambShape = mix(ambShape, max(CxAmbientShape(N), vec3(0.15)), uMaterial.y);
    float skyView = CxSkyView(worldPos, N);
    vec3 ambient = uAreaAmbient * ambShape * skyView + cxAmbWalk;

    if (uProbeMips > 0.0)
    {
        vec3 msc = uMaterial.x > 0.5 ? CxMultiScatter(cxF0, NoV, sqrt(rough)) : vec3(1.0);
        vec3 reflF = specColor * mix(mix(spec, 1.0, CxFresnel(NoV) * cxFresnel), spec, sqrt(rough));
        vec3 reflW = min(reflF * msc * CxSpecOcclusion(NoV, 1.0, rough) * uProbeGain, vec3(1.0));
        specLight += (ambient + diffuse) * CX_FOL_ENV_GREY_LIN * reflW;
    }

    vec3 total = CxLitFloor((ambient + diffuse) * kd);
    vec3 lit = CxLitFloor(albedo * total + specLight);

    if (uBorderBox.z >= 1.5 && CxBorderDist(worldPos) > 0.0)
    {
        vec3 bMul;
        float bSpec, bHaze;
        CxBorderTerms(worldPos, bMul, bSpec, bHaze);
        if (bHaze > 0.0) lit = CxBorderHaze(lit, bHaze);
    }

    CxVFogPrime(worldPos);
    vec3 outRgb = CxFog(lit, worldPos, viewDepth);
    if (uDisplayBlend != 0) outRgb = CxDisplay(outRgb);

    vec4 prev = imageLoad(uAccum, p);
    float wOut = prev.a <= 0.0 ? min(wSum, 1024.0) : wSum;
    vec4 combined = vec4(min(prev.rgb + outRgb * wOut, vec3(65000.0)), min(prev.a + wOut, 65000.0));
    imageStore(uAccum, p, combined);
}
