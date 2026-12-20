#version 460 core
layout(local_size_x = 64) in;   // GroupSize
layout(std430, binding = 8) readonly buffer CxCullSrc     { uint uSrc[]; };
layout(std430, binding = 9) readonly buffer CxCullSphere  { vec4 uSph[]; };
layout(std430, binding = 10) writeonly buffer CxCullCmd    { uint uCmd[]; };
layout(std430, binding = 11) writeonly buffer CxCullOutIdx { int  uOut[]; };
layout(std430, binding = 12) buffer CxCullCount            { uint uCnt[]; };
layout(std430, binding = 13) buffer CxCullKey              { float uKey[]; };
layout(std430, binding = 14) buffer CxCullRej              { uint uRejBuf[]; };
struct CxCullBoxRec { vec4 lo; vec4 hi; };
layout(std430, binding = 15) readonly buffer CxCullBox     { CxCullBoxRec uBox[]; };
#include "cx_cullblk.glsl"
// MeshLod.LeafRadius: a leaf-card level is picked by distance alone, as if the part were a sphere this size
const float CX_LEAF_RADIUS = 12.5;
layout(binding = 12) uniform sampler2D uPyramid;   // TextureSlots.HiZ: Vulkan has no sampler uniform to set

// One pyramid tap, addressed through the LEVEL-0 grid rather than the level's own.
// This is the fix for #243's first live bug. `textureLod(uv, L)` maps uv across the width of level
// L, which is floor(w0 / 2^L) -- and for a non-power-of-two screen that is NOT w0 / 2^L. At level 8
// of a 1272-wide pyramid the level is 4 texels representing 1024 source columns, so uv 0.9 (source
// column 1145) samples the texel covering columns 768..1023: a completely different part of the
// screen, with a completely unrelated max depth. Large screen boxes take the high LODs, and a
// distant tile's bounding cube IS a large screen box -- which is why the artefact was distant
// tileset geometry vanishing while near geometry (whose box leaves the screen and exits above)
// stayed. Converting to a level-0 texel first and shifting keeps the correspondence exact.
float CxPyr(vec2 uv, int lod)
{
    ivec2 lsz = max(ivec2(uPyrSize) >> lod, ivec2(1));
    ivec2 t = clamp(ivec2(uv * uPyrSize) >> lod, ivec2(0), lsz - ivec2(1));
    return texelFetch(uPyramid, t, lod).r;
}

// #287: sub-pixel / small-prop cull. The sphere's screen radius is r * uLodScale / depth, and the
// clip w of its centre IS that depth under a perspective projection. A scale of zero means the pass
// is not perspective and the test cannot be trusted.
bool CxSubPixel(vec3 c, float r, float minPx)
{
    if (minPx <= 0.0 || uLodScale <= 0.0) return false;
    float w = (uVP * vec4(c, 1.0)).w;
    return w > 0.0 && r * uLodScale < minPx * w;
}

// Tight world-AABB hi-Z occlusion test with screen-edge NDC clamping and adaptive anisotropic
// multi-tap sampling (5x2 or 2x5 on elongated horizon silhouettes so wide thin tiles/walls drop
// 2 mip levels vertically without skipping any mip texel).
bool CxOccluded(vec3 bLo, vec3 bHi)
{
    vec2 lo = vec2(1e30), hi = vec2(-1e30);
    float near = 1e30;
    for (int i = 0; i < 8; i++)
    {
        vec3 p = vec3((i & 1) != 0 ? bHi.x : bLo.x,
                      (i & 2) != 0 ? bHi.y : bLo.y,
                      (i & 4) != 0 ? bHi.z : bLo.z);
        vec4 cp = uPyrVP * vec4(p, 1.0);
        // Straddling the eye plane: the screen box is meaningless there, so do not cull.
        if (cp.w <= 0.0) return false;
        vec3 ndc = cp.xyz / cp.w;
        lo = min(lo, ndc.xy); hi = max(hi, ndc.xy); near = min(near, ndc.z);
    }
    lo = clamp(lo, vec2(-1.0), vec2(1.0));
    hi = clamp(hi, vec2(-1.0), vec2(1.0));
    if (lo.x >= hi.x || lo.y >= hi.y) return false;
    vec2 uv0 = lo * 0.5 + 0.5, uv1 = hi * 0.5 + 0.5;
    vec2 px = (uv1 - uv0) * uPyrSize;
    int nx = px.x > px.y * 1.5 ? 5 : 2;
    int ny = px.y > px.x * 1.5 ? 5 : 2;
    // Step <= 2^lod guarantees adjacent taps differ by at most 1 texel at mip `lod`, so every
    // covered texel in [uv0, uv1] is sampled conservatively.
    float span = max(px.x / float(nx - 1), px.y / float(ny - 1));
    int lod = int(clamp(ceil(log2(max(span, 1.0))), 0.0, uMaxLod));
    vec2 invN = vec2(1.0 / float(nx - 1), 1.0 / float(ny - 1));
    float d = 0.0;
    for (int iy = 0; iy < ny; iy++)
    {
        float ty = float(iy) * invN.y;
        for (int ix = 0; ix < nx; ix++)
            d = max(d, CxPyr(mix(uv0, uv1, vec2(float(ix) * invN.x, ty)), lod));
    }
    return near * 0.5 + 0.5 > d;
}

/// The depth of bank under `h` metres above the fog's origin: its share (whole to uFogBank.z, then thinning by e
/// every uFogBank.w) summed from the origin up.
float CxCullBankDepth(float h)
{
    float f = uFogBank.z, s = uFogBank.w;
    return h <= f ? h : f + s * (1.0 - exp(-(h - f) / s));
}

/// The least share of the bank a ray keeps from an eye `eye` metres above the fog's origin to a draw whose top is
/// `top` above it: the top's own share where the ray climbs, the mean along it where it falls -- the wall thickens
/// toward the far end, the lower one, so the mean never overstates what hides the draw.
float CxCullBank(float top, float eye)
{
    if (top >= eye) return exp(-max(top - uFogBank.z, 0.0) / uFogBank.w);
    return (CxCullBankDepth(eye) - CxCullBankDepth(top)) / (eye - top);
}

void main()
{
    uint i = gl_GlobalInvocationID.x;
    if (i >= uint(uDrawN)) return;
    uint b = i * 10u;
    uint batch = uSrc[b + 4u];
    // #290: batches at or above uCompactBelow belong to the blended/water/additive tail; only those
    // needing back-to-front order (outside [uNoSortFrom, uNoSortTo) and below uSortEnd) defer to
    // cx_cullsort_c.glsl. Order-independent OIT, water and additive batches compact directly here.
    bool isBlended = batch >= uint(uCompactBelow);
    bool needsSort = isBlended && batch < uint(uSortEnd)
                     && !(batch >= uint(uNoSortFrom) && batch < uint(uNoSortTo));
    // #489: phase two is the marked rejects alone. Blended batches are never re-tested because phase
    // one never hi-Z tests them (below), so a mark on one cannot exist.
    if (uRej == 2 && (isBlended || uRejBuf[i] == 0u)) return;
    int slot = int(uSrc[b + 3u]);
    vec4 s = uSph[slot];
    vec4 bMin = uBox[slot].lo;
    vec4 bMax = uBox[slot].hi;
    uint boxFlags = bMax.w > 0.5 ? uint(bMax.w + 0.5) : 0u;
    bool isSmallProp = (boxFlags & 1u) != 0u;
    bool isCharacter = (boxFlags & 2u) != 0u;
    bool isPlayer = (boxFlags & 4u) != 0u;
    bool keep = true;
    bool hiz = false;

    // Tier 3 HLOD chunk-switch: members (mode 1) and 4x4 proxies (mode 2) decode the identical chunk
    // centre and partition on cd >= uHlodDist vs cd < uHlodDist -- zero cracks and zero overlap.
    uint hbits = floatBitsToUint(bMin.w);
    uint hmode = (hbits >> 16u) & 3u;
    if (keep && hmode != 0u)
    {
        if (uHlodDist <= 0.0)
        {
            if (hmode == 2u) keep = false;
        }
        else
        {
            float hcx = (float(int(hbits & 0xffu) - 128) + 0.5) * 40.0;
            float hcy = (float(int((hbits >> 8u) & 0xffu) - 128) + 0.5) * 40.0;
            float cd = length(vec2(hcx, hcy) - uCullEye.xy);
            if (hmode == 1u && cd >= uHlodDist) keep = false;
            if (hmode == 2u && cd < uHlodDist) keep = false;
        }
    }

    bool hasBox = all(lessThanEqual(bMin.xyz, bMax.xyz)) && (bMin.xyz != vec3(0.0) || bMax.xyz != vec3(0.0));
    vec3 bLo = hasBox ? bMin.xyz : s.xyz - vec3(s.w);
    vec3 bHi = hasBox ? bMax.xyz : s.xyz + vec3(s.w);

    if (keep && s.w < 1e29)
    {
        for (int p = 0; p < 6 && keep; p++)
        {
            if (hasBox)
            {
                vec3 pv = mix(bLo, bHi, greaterThan(uPlanes[p].xyz, vec3(0.0)));
                if (dot(uPlanes[p].xyz, pv) + uPlanes[p].w < 0.0) keep = false;
            }
            else
            {
                if (dot(uPlanes[p].xyz, s.xyz) + uPlanes[p].w < -s.w) keep = false;
            }
        }
        // #290: sub-pixel / small-prop culling is for the OPAQUE/CUTOUT range alone. A blended or
        // additive draw is routinely larger on screen than its bounding radius (bloomed sprite).
        if (keep && !isBlended)
        {
            float effLodPx = (isSmallProp && uSmallPx > 0.0) ? max(uLodPx, uSmallPx) : uLodPx;
            if (CxSubPixel(s.xyz, s.w, effLodPx)) keep = false;
        }
        if ((hasBox ? bHi.z : s.z + s.w) < uClipZ) keep = false;
        // #489: a blended draw is not tested against the stale pyramid in phase one.
        if (keep && uHiZ != 0 && !(isBlended && uRej == 1) && CxOccluded(bLo, bHi)) { keep = false; hiz = true; }
        // #341: past the fog's opaque distance AND entirely below the eye -- see CullPass.FogCull
        // for why both. The distance is the fog's own metric (CxFogFactor), and the radius is
        // subtracted so a sphere reaching back inside the fog is kept whole.
        float top = hasBox ? bHi.z : s.z + s.w;
        if (keep && uFogCull > 0.0 && uFogBank.w > 0.0 && uFogOrigin.w > 0.0)
        {
            // the volumetric fog thins with height, so the distance it hides a draw at grows with the draw's top
            float share = CxCullBank(top - uFogOrigin.z, uCullEye.z - uFogOrigin.z);
            float reach = max(uFogCull, uFogBank.x + uFogBank.y / max(share, 1e-4));
            if (length(s.xyz - uFogOrigin.xyz) - s.w > reach) keep = false;
        }
        else if (keep && uFogCull > 0.0 && top < uCullEye.z)
        {
            float d = uFogOrigin.w > 0.0 ? length(s.xyz - uFogOrigin.xyz) : (uVP * vec4(s.xyz, 1.0)).w;
            if (d - s.w > uFogCull) keep = false;
        }
    }
    // #489: the mark is "rejected by the stale hi-Z and nothing else" -- a frustum, LOD or fog
    // verdict is same-frame and needs no second look.
    if (uRej == 1) uRejBuf[i] = hiz ? 1u : 0u;
    if (needsSort)
    {
        // The key, and the verdict carried in its sign: squared distance from this pass's eye,
        // which is exactly what the CPU's EyeDist2 measures, so the two orders agree.
        vec3 d = s.xyz - uCullEye.xyz;
        uKey[i] = keep ? dot(d, d) : -1.0;
        // The count is the batch's SURVIVOR count -- the sort compacts as well as orders.
        if (keep) atomicAdd(uCnt[batch], 1u);
        return;
    }
    if (!keep) return;
    uint cnt = uSrc[b];
    uint first = uSrc[b + 1u];
    // A level's count is the low 24 bits; above it rides a leaf-card level's gain (CullPass.Pack), 0 for a
    // simplified one. The draw takes the gain of the level picked as its baseInstance, which is how its stages
    // learn it (cx_ownlit_v.glsl): a draw on its base run, or on a simplified one, carries 0.
    uint cnt1 = uSrc[b + 6u] & 0xffffffu, cnt2 = uSrc[b + 8u] & 0xffffffu;
    uint gain1 = uSrc[b + 6u] >> 24u, gain2 = uSrc[b + 8u] >> 24u;
    uint gain = 0u;
    bool skipLod = isPlayer && uPlayerFull != 0;
    float lodPx1 = skipLod ? 0.0 : (isCharacter ? uCharLodPx1 : uLodPx1);
    float lodPx2 = skipLod ? 0.0 : (isCharacter ? uCharLodPx2 : uLodPx2);
    if (lodPx1 > 0.0 && uLodScale > 0.0 && s.w < 1e29 && (cnt1 != 0u || cnt2 != 0u))
    {
        float dist = length(s.xyz - uCullEye.xyz);
        if (dist > 0.0)
        {
            float px = 2.0 * ((gain1 | gain2) != 0u ? CX_LEAF_RADIUS : s.w) * uLodScale / dist;
            if (px < lodPx2 && cnt2 != 0u) { cnt = cnt2; first = uSrc[b + 9u]; gain = gain2; }
            else if (px < lodPx1 && cnt1 != 0u) { cnt = cnt1; first = uSrc[b + 7u]; gain = gain1; }
        }
    }
    uint o = uSrc[b + 5u] + atomicAdd(uCnt[batch], 1u);
    uint c = o * 5u;
    uCmd[c] = cnt;            // count (at selected LOD)
    uCmd[c + 1u] = 1u;        // instanceCount
    uCmd[c + 2u] = first;     // firstIndex (at selected LOD)
    uCmd[c + 3u] = uSrc[b + 2u];   // baseVertex
    uCmd[c + 4u] = gain;      // baseInstance: the picked level's gain
    uOut[o] = slot;
}
