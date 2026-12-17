// The cluster build. One invocation per froxel: reconstruct the froxel's eye-space AABB from the
// projection diagonal (x = ndc.x * depth / P00), then a sphere-vs-AABB test per light. O(clusters *
// lights) with no CPU involvement -- 31104 * ~120 tests scales cleanly on the GPU and, unlike the engine's
// CPU prioritizer, its cost does not grow with draw count.
#version 460 core
layout(local_size_x = $GROUP$) in;
layout(std430, binding = 8) readonly buffer LightBuf { vec4 uLights[]; };
layout(std430, binding = 9) writeonly buffer ClusterCount { uint uClCount[]; };
layout(std430, binding = 10) buffer ClusterIdx { uint uClIdx[]; };
// [0] froxels that overflowed CAP; [1..3] a sampled build's entry totals -- binned, the kept prefix a
// fragment walks, and the floor candidates its light.relevance search reads
layout(std430, binding = 14) buffer Stats { uint uStats[]; };
// CasterPass.CubeDynSphere, the lit stage's own mover spheres (xyz, r; r < 0 unused), $DYNSPH$ per cube slot
layout(std430, binding = 11) readonly buffer DynMovers { vec4 uDynMovers[]; };
uniform mat4 uView;
uniform vec2 uProjXY;
uniform vec2 uZ;
uniform ivec3 uGrid;
uniform int uLightCount;
uniform float uReach;
// CX-188 budget: x = light.floor, y = the lit stage's master gain (uFalloff.x) -- the two terms of ReachCut
uniform vec2 uLightFloor;
// light.fardist: camera distance past which a light's effective sphere is dropped from binning (0 = off)
uniform float uLightFar;
uniform int uBinCap;
// light.tilevolume: one more than the index of the first light the volume holds (they sit at the back of the light
// order), 0 = none. Their entries are gathered at the end of each live run, for the walk that reads the volume instead.
uniform int uVolLive;
uniform vec2 uAtten;
// per cube slot: its dyn page plus one (0 = no mover near the light), as the lit stage's uLocalDynPage
uniform float uDynPage[$CUBES$];
// x = lightmap.movers (1 = a static light can go hot), y = shadow.cubedist (0 = no cut)
uniform vec2 uHot;
// x = light.relevance's cut, the SAME snapshot the lit stage's uRelevance.x carries this frame (0 = no bounds);
// y = the lit stage's uReach, so Importance() is CxLightImportance term for term (0 = no reach fade)
uniform vec2 uRel;
// one pixel of this pass's viewport in NDC: the bounds' box is padded by it for the TAA jitter
uniform vec2 uPad;
// 1 = add this build's entry totals to uStats[1..3] (a sampled frame)
uniform int uTally;
const uint CAP = $CAP$u;
const uint SORT = $SORT$u;
const int DYNSPH = $DYNSPH$;
const int CUBES = $CUBES$;
// Transient entry flags, stripped before the pass ends: a light index never reaches bit 28.
const uint FLAG_LIVE = 0x80000000u, FLAG_CULL = 0x40000000u, FLAG_CAND = 0x20000000u, FLAG_VOL = 0x10000000u, IDX_MASK = 0x0fffffffu;
// float slack on both sides of the bounds: the lit stage measures in world space, this pass in view space
const float SLACK = 1e-3;

shared uint sTally[3];
shared vec4 sLViewR2[$GROUP$];
shared vec4 sLWorldR[$GROUP$];
shared vec4 sLColW[$GROUP$];
// Two alternating pairs of 32 bits. A group wholly inside one depth slice has
// the same [lo.z,hi.z] for all its froxels. Reject a light once for that whole
// slice row, then keep the original sphere test and ordering for every survivor.
shared uint sSliceBits[4];

// Could a baked static light in cube slot `slot` go HOT anywhere in this froxel -- could the lit stage's
// per-fragment ray test (cx_lightfrag: the light-to-fragment segment within a mover sphere, padded at publish) pass
// for a point in it? Every such point lies in the cone from the light tangent to the inflated sphere, so a
// froxel whose bounding sphere (fc, fr) misses every slot's cone cannot hold one. Conservative by design.
// WORLD space (l the light, fc the froxel centre): the spheres are, and a rigid view keeps every distance.
bool HotReach(int slot, vec3 l, vec3 fc, float fr)
{
    if (slot < 0 || slot >= CUBES || uDynPage[slot] < 0.5) return false;
    for (int q = 0; q < DYNSPH; q++)
    {
        vec4 ms = uDynMovers[slot * DYNSPH + q];
        if (ms.w < 0.0) break;   // CasterPass writes a slot's spheres from 0 up, unused ones after
        vec3 ax = ms.xyz - l;
        float rr = ms.w, d = length(ax);
        // the lit test also passes a centre up to rr BEHIND the light along the ray, reachable only while the
        // light is within sqrt(2) rr of it: every direction, then
        if (d * d <= 2.0 * rr * rr) return true;
        ax /= d;
        float sn = rr / d, cs = sqrt(1.0 - sn * sn);
        vec3 v = fc - l;
        float along = dot(v, ax);
        if (along < -fr) continue;   // the froxel is wholly behind the light
        float perp = sqrt(max(dot(v, v) - along * along, 0.0));
        if (cs * perp - along * sn <= fr) return true;
    }
    return false;
}

// CX-188 budget: cx_lightfrag's CxReachCut -- the f2 at which this light's own brightness falls under
// light.floor, and so where its binned radius ends. CONSERVATIVE on purpose: the build must never drop a light
// the walk would light, while a light it bins that the walk then windows out costs one list entry and nothing
// else. Two things make `lum` here an upper bound on the walk's:
//  - max(c, c*c*c) per channel, which is >= the walk's c^2.2 for EVERY c >= 0 (c >= c^2.2 below 1, c^3 >= c^2.2
//    above it). The plain sRGB value alone is not the bound: an overbright channel above 1 linearises UP, and
//    this pass must not have to trust that the walk already divided the colour down.
//  - uDayDim is not in it, and uDayDim is at most 1 (it is 1/the daylight ratio).
// 1e30 = no cut, so `min(uReach, sqrt(...))` is exactly uReach when the floor is off.
float ReachCut(vec3 col)
{
    if (uLightFloor.x <= 0.0) return 1e30;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    vec3 c = abs(col);   // a negative light reaches as far as its magnitude
    float lum = uLightFloor.y * dot(max(c, c * c * c), vec3(0.2126, 0.7152, 0.0722));
    return clamp((lum - uLightFloor.x * at.x) / max(lum + uLightFloor.x * at.y, 1e-8), 0.0, 1.0);
}
/// The radius this build bins light `pr` by: the smaller of light.binreach's share of the authored radius and
/// light.floor's perceptual cut.
float ReachR(vec4 pr, vec3 col) { return pr.w * min(uReach, sqrt(ReachCut(col))); }

// cx_lightfrag's CxLightImportance at squared distance dd: non-increasing in dd, so the nearest point of a
// box bounds it from above over the box and the farthest point from below.
float Importance(vec4 pr, vec3 col, float dd, vec2 at)
{
    float f2 = dd / max(pr.w * pr.w, 1e-8);
    if (f2 >= 1.0) return 0.0;
    float fade = 1.0 - f2;
    if (uRel.y > 0.0)
    {
        float r2 = uRel.y * uRel.y;
        if (f2 > r2) return 0.0;
        fade *= min((r2 - f2) / (r2 * 0.3), 1.0);
    }
    return fade / (at.x + at.y * f2) * dot(abs(col), vec3(0.299, 0.587, 0.114));
}

// cx_vanenv_f's CxVisionLight term for one light, also non-increasing in dd: that walk is a max with no
// relevance cut, so a culled light must not be able to win it either.
float Vision(vec4 pr, vec3 col, float dd, vec2 at)
{
    float rr = pr.w * pr.w;
    if (dd > rr) return 0.0;
    float f2 = dd / max(rr, 1e-8);
    return (1.0 - f2) / (at.x + at.y * f2) * dot(pow(max(col, vec3(0.0)), vec3($SRGB$)), vec3(0.299, 0.587, 0.114));
}

void Swap(uint a, uint b)
{
    uint t = uClIdx[a]; uClIdx[a] = uClIdx[b]; uClIdx[b] = t;
}

// Moves the entries of [a, b) carrying `flag` to its front; returns where they end.
uint Partition(uint base, uint a, uint b, uint flag)
{
    uint m = a;
    for (uint k = a; k < b; k++)
        if ((uClIdx[base + k] & flag) != 0u) { if (k != m) Swap(base + k, base + m); m++; }
    return m;
}

// Moves the entries of [a, b) WITHOUT `flag` to its front, in the order they had; returns where they end.
uint PartitionOut(uint base, uint a, uint b, uint flag)
{
    uint m = a;
    for (uint k = a; k < b; k++)
        if ((uClIdx[base + k] & flag) == 0u) { if (k != m) Swap(base + k, base + m); m++; }
    return m;
}

void main()
{
    if (gl_LocalInvocationIndex < 3u) sTally[gl_LocalInvocationIndex] = 0u;
    if (gl_LocalInvocationIndex < 4u) sSliceBits[gl_LocalInvocationIndex] = 0u;
    barrier();
    uint id = gl_GlobalInvocationID.x;
    bool act = id < uint(uGrid.x * uGrid.y * uGrid.z);

    vec3 lo = vec3(0.0), hi = vec3(0.0), plo = vec3(0.0), phi = vec3(0.0), fcw = vec3(0.0);
    float d0 = 0.0, fr = 0.0;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    bool hotOn = false;
    bool bound = uRel.x > 0.0 && uRel.x < 1.0 && uBinCap <= 0;
    float floorI = 0.0, floorV = 0.0;
    uint n = 0u, base = id * CAP, dropped = 0u;
    uint K = uBinCap <= 0 ? CAP : min(uint(uBinCap), SORT);
    float sc[SORT];
    bool full = false;

    if (act)
    {
        int gx = int(id) % uGrid.x;
        int gy = (int(id) / uGrid.x) % uGrid.y;
        int gz = int(id) / (uGrid.x * uGrid.y);

        float lz = log(uZ.y / uZ.x);
        d0 = uZ.x * exp(lz * (float(gz) / float(uGrid.z)));
        float d1 = uZ.x * exp(lz * (float(gz + 1) / float(uGrid.z)));
        float x0 = -1.0 + 2.0 * float(gx) / float(uGrid.x), x1 = -1.0 + 2.0 * float(gx + 1) / float(uGrid.x);
        float y0 = -1.0 + 2.0 * float(gy) / float(uGrid.y), y1 = -1.0 + 2.0 * float(gy + 1) / float(uGrid.y);
        // The bounds' box: the froxel grown by the jitter pixel, and slice 0 from the eye (a fragment nearer than
        // uZ.x clamps into it). Binning keeps the exact box, so the lists themselves are what they were.
        float pd0 = gz == 0 ? 0.0 : d0 * (1.0 - SLACK), pd1 = d1 * (1.0 + SLACK);

        lo = vec3(1e30); hi = vec3(-1e30); plo = vec3(1e30); phi = vec3(-1e30);
        for (int c = 0; c < 8; c++)
        {
            float d = (c & 4) == 0 ? d0 : d1;
            vec3 p = vec3(((c & 1) == 0 ? x0 : x1) * d / uProjXY.x,
                          ((c & 2) == 0 ? y0 : y1) * d / uProjXY.y,
                          -d);
            lo = min(lo, p); hi = max(hi, p);
            float pd = (c & 4) == 0 ? pd0 : pd1;
            vec3 q = vec3(((c & 1) == 0 ? x0 - uPad.x : x1 + uPad.x) * pd / uProjXY.x,
                          ((c & 2) == 0 ? y0 - uPad.y : y1 + uPad.y) * pd / uProjXY.y,
                          -pd);
            plo = min(plo, q); phi = max(phi, q);
        }

        vec3 fc = 0.5 * (lo + hi);
        fr = 0.5 * length(hi - lo);
        fcw = transpose(mat3(uView)) * (fc - uView[3].xyz);   // uView is rigid: its inverse is the transpose
        // Cold statics: a static light is in the pages, and a baked matte receiver owes it nothing unless it goes
        // HOT -- which needs a cube with a dyn page, lightmap.movers, a froxel nearer than the cube distance and a
        // mover whose shadow cone reaches the froxel (HotReach). Everything else is LIVE.
        hotOn = uHot.x > 0.5 && !(uHot.y > 0.0 && d0 >= uHot.y);
    }

    // Cooperative SMEM batching: uLights loads, ReachR and view transform execute once per group of 64 froxels.
    // Barriers run unconditionally at top level so partial final workgroups never diverge.
    bool sliceMask = $GROUP$u == 64u && uLightCount >= 64 && (uGrid.x * uGrid.y) % 64 == 0;
    for (int baseL = 0; baseL < uLightCount; baseL += int($GROUP$u))
    {
        uint bank = (uint(baseL) >> 6u & 1u) * 2u;
        // Clear only the OTHER bank. Reuse the two existing workgroup barriers.
        if (sliceMask && gl_LocalInvocationIndex < 2u)
            sSliceBits[2u - bank + gl_LocalInvocationIndex] = 0u;
        int li = baseL + int(gl_LocalInvocationIndex);
        if (li < uLightCount)
        {
            vec4 pr = uLights[li * 2];
            vec4 cs = uLights[li * 2 + 1];
            float r = ReachR(pr, cs.rgb);
            vec3 ev = (uView * vec4(pr.xyz, 1.0)).xyz;
            float surfDist = max(length(ev) - min(r, pr.w), 0.0);
            float r2 = (uLightFar > 0.0 && surfDist >= uLightFar) ? -1.0 : r * r;
            sLViewR2[gl_LocalInvocationIndex] = vec4(ev, r2);
            sLWorldR[gl_LocalInvocationIndex] = pr;
            sLColW[gl_LocalInvocationIndex] = cs;
            if (sliceMask)
            {
                float dz = ev.z - clamp(ev.z, lo.z, hi.z);
                // Allow rounding at a tangent. Only reject a strict miss, including the
                // original -1 distance sentinel. An uncertain value takes the full test.
                if (!(dz * dz > r2 + max(1e-6, r2 * 1e-5)))
                    atomicOr(sSliceBits[bank + (gl_LocalInvocationIndex >> 5u)], 1u << (gl_LocalInvocationIndex & 31u));
            }
        }
        barrier();
        if (act && !full)
        {
            int endL = min(int($GROUP$u), uLightCount - baseL);
            uvec2 bits = sliceMask ? uvec2(sSliceBits[bank], sSliceBits[bank + 1u]) : uvec2(0u);
            for (int nextL = 0; nextL < endL; nextL++)
            {
                int j = nextL;
                if (sliceMask)
                {
                    if (bits.x != 0u) { j = findLSB(bits.x); bits.x &= bits.x - 1u; }
                    else if (bits.y != 0u) { j = 32 + findLSB(bits.y); bits.y &= bits.y - 1u; }
                    else break;
                }
                vec4 vr = sLViewR2[j];
                vec3 e = vr.xyz;
                vec3 dv = e - clamp(e, lo, hi);
                float dd = dot(dv, dv);
                if (dd > vr.w) continue;
                vec4 pr = sLWorldR[j];
                vec4 cs = sLColW[j];
                int i = baseL + j;
                int w = int(cs.w);
                int set = (w - 128) / 512 - 1;
                bool live = w < 128 || hotOn && HotReach(w - 256 - 512 * (set + 1), pr.xyz, fcw, fr);
                uint entry = uint(i) | (live ? FLAG_LIVE : 0u) | FLAG_CAND | (uVolLive > 0 && i >= uVolLive - 1 ? FLAG_VOL : 0u);
                if (uBinCap <= 0)
                {
                    if (n >= CAP) { dropped = 1u; full = true; break; }
                    uClIdx[base + n] = entry;
                    n++;
                    if (bound)
                    {
                        vec3 fv = max(abs(e - plo), abs(e - phi));
                        float df = dot(fv, fv);
                        floorI = max(floorI, Importance(pr, cs.rgb, df, at));
                        floorV = max(floorV, Vision(pr, cs.rgb, df, at));
                    }
                    continue;
                }
                float f2 = dd / (pr.w * pr.w);
                float s = (1.0 - f2) / (at.x + at.y * f2) * dot(abs(cs.rgb), vec3(0.299, 0.587, 0.114));
                uint kSlot;
                if (n < K) kSlot = n++;
                else if (s > sc[K - 1u]) { kSlot = K - 1u; dropped = 1u; }
                else { dropped = 1u; continue; }
                while (kSlot > 0u && sc[kSlot - 1u] < s)
                {
                    sc[kSlot] = sc[kSlot - 1u]; uClIdx[base + kSlot] = uClIdx[base + kSlot - 1u];
                    kSlot--;
                }
                sc[kSlot] = s; uClIdx[base + kSlot] = entry;
            }
        }
        barrier();
    }

    if (act)
    {
        // Pass 1 runs only over the <= CAP lights already binned into this cluster, eliminating the full-rig scan.
        if (bound && dropped == 0u && n > 0u)
        {
            floorI *= 1.0 - SLACK; floorV *= 1.0 - SLACK;
            for (uint k = 0u; k < n; k++)
            {
                uint entry = uClIdx[base + k];
                uint li = entry & IDX_MASK;
                vec4 pr = uLights[li * 2u];
                vec4 cs = uLights[li * 2u + 1u];
                vec3 e = (uView * vec4(pr.xyz, 1.0)).xyz;
                vec3 nv = e - clamp(e, plo, phi);
                float dn = dot(nv, nv);
                float u = Importance(pr, cs.rgb, dn, at) * (1.0 + SLACK);
                float uv = Vision(pr, cs.rgb, dn, at) * (1.0 + SLACK);
                if (u < floorI) entry &= ~FLAG_CAND;
                if (u <= uRel.x * floorI && (uv < floorV || uv <= 0.0)) entry |= FLAG_CULL;
                uClIdx[base + k] = entry;
            }
        }

        // The layout every walk reads (cx_lightfrag CxCluster*): [0, liveCand) live floor candidates,
        // [liveCand, live) the rest of the live lights, [live, coldCand) cold floor candidates,
        // [.., kept) the other cold statics, [kept, n) the culled. A fragment walks [0, kept) at most;
        // a vertex stage's position can lie outside its froxel, so it walks [0, n) and the bounds owe it nothing.
        // The light volume's entries end each of the two live runs (an ambient-class light is always live), counted
        // in a byte each: the blended walk steps over [liveCand - volCand, liveCand) and [live - volRest, live) whole.
        uint live = 0u, kept = n;
        for (uint mid = 0u; mid < kept;)
        {
            uint e = uClIdx[base + mid];
            if ((e & FLAG_CULL) != 0u) { kept--; Swap(base + mid, base + kept); }
            else if ((e & FLAG_LIVE) != 0u) { if (mid != live) Swap(base + mid, base + live); live++; mid++; }
            else mid++;
        }
        uint liveCand = Partition(base, 0u, live, FLAG_CAND);
        uint coldCand = Partition(base, live, kept, FLAG_CAND);
        uint volCand = 0u, volRest = 0u;
        if (uVolLive > 0)
        {
            volCand = min(liveCand - PartitionOut(base, 0u, liveCand, FLAG_VOL), 255u);
            volRest = min(live - PartitionOut(base, liveCand, live, FLAG_VOL), 255u);
        }
        for (uint k = 0u; k < n; k++) uClIdx[base + k] &= IDX_MASK;

        uClCount[id * 3u] = n | (live << 16u);
        uClCount[id * 3u + 1u] = liveCand << 16u | volRest << 8u | volCand;
        uClCount[id * 3u + 2u] = coldCand | (kept << 16u);
        uint candOut = liveCand + coldCand - live;
        bool overflow = dropped != 0u && uBinCap <= 0;
        if (overflow) atomicAdd(uStats[0], 1u);
        if (uTally != 0) { atomicAdd(sTally[0], n); atomicAdd(sTally[1], kept); atomicAdd(sTally[2], candOut); }
    }
    barrier();
    if (uTally != 0 && gl_LocalInvocationIndex < 3u) atomicAdd(uStats[1u + gl_LocalInvocationIndex], sTally[gl_LocalInvocationIndex]);
}
