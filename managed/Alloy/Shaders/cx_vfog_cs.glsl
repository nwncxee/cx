// The volumetric fog's first pass (FogVolume): one invocation per froxel of the main view. It writes packed
// in-scattered radiance per metre (rgb * CX_VF_PACK, LINEAR) and total extinction (a = haze + wall) at a point
// jittered inside the froxel, blended with last frame's answer re-projected onto the same point of the world, so the
// grid's steps average out over frames. cx_vfogsum_cs unpacks and integrates the result.
// The extinction also carries the far rain veil (cx_vfrain), gated by the cover map; a rain-only build carries
// the veil alone, with no haze and no lamp glow, and the area's own fog ramp still draws under it.
#version 460 core
layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// The light libraries' cluster lookup takes this froxel's tile, in tile units, from here (no gl_FragCoord). A froxel
// lies inside its own light cluster -- the same frustum, cut coarser -- which is what the build's bounds assume.
vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_CLUSTER_FRAG
// cx_lightfrag's slim walk: nothing here is a baked receiver; the loop below calls only its per-light body.
#define CX_LIGHT_LITE 1
#define CX_LOCAL_NO_DYN 1
#include "cx_pass.glsl"
#include "cx_impulses.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_noise.glsl"
#include "cx_vfogmed.glsl"

layout(rgba16f, binding = 0) uniform writeonly image3D uVfOut;
uniform sampler3D uVfHist;  // last frame's output of this pass
uniform vec2 uVfHeight;     // (haze floor world Z, haze falloff per metre above it)
uniform vec2 uVfNoise;      // (patchiness 0..1, 1 / patch size)
uniform vec3 uVfDrift;      // how far the patches have travelled, metres
uniform vec3 uVfAmbient;    // LINEAR light the medium scatters, over every direction and shade: the area's fog colour
uniform vec4 uVfSky;        // xyz: LINEAR sky colour for altitude/elevation pull; w: pull strength (0 indoors or sky=0)
uniform vec4 uVfSun;        // w: the share of it the sun's beam brings, through the cascades and the phase; rgb: the sun's hue times w
uniform vec3 uVfLocal;      // (point-light strength, 1 = their cube shadows reach the fog, how far reach sets halo size)
uniform float uVfPhase;     // forward lobe's anisotropy g
uniform vec3 uVfJitter;     // this frame's sample offset inside the froxel: xy in [-0.5, 0.5), z in [0, 1)
uniform mat4 uVfPrevVp;     // last frame's unjittered view-projection
uniform vec4 uVfPrevZ;      // (last near, 1 / last log(far / near), history weight, 0 = invalid, 1 = even frame, 2 = odd frame)
uniform vec2 uVfRain;       // (share of one whole rain the far veil carries, 1 = this build draws the fog's own haze too)
uniform sampler2DArrayShadow uCover;   // the sun array; the rain cover map is layer uVfCoverLayer
uniform mat4 uVfCoverVp;    // world -> the cover view's clip space; zero matrix = no map this frame
uniform float uVfCoverLayer;
uniform int uVfHidden[32];  // bit x of row y is set where tile (x, y) of the area is dark: unexplored, or solid filler
uniform ivec3 uVfTiles;     // the area's grid, tiles (zero = nothing is dark); z: 1 = the air past its edge is dark

// A second, backward lobe and its share: a camera looking down on a lit scene sees back-scattered light, which a
// forward lobe alone leaves almost black.
const float CX_VF_BACK_G = -0.3;
const float CX_VF_BACK_W = 0.3;
// Points the area fog wall is averaged over per froxel slice so thin ramps never step across a slice edge.
const int CX_VF_WALL_TAPS = 4;
// Subtle height-attenuated air-scattering baseline so nearby lamps form localized halos even at default vfog.haze = 0.
const float CX_VF_LAMP_AIR = 0.020;
// Calibration factor aligning localized lamp halo scatter with the existing vfog.lights slider range.
const float CX_VF_LAMP_GAIN = 3.0;
// Soft-knee linear radiance ceiling preventing multi-lamp street overlaps from blowing out into flat monochrome fog.
const float CX_VF_LAMP_CAP = 0.35;
// Cap on local lamp scattering density so high vfog.haze values never over-amplify lamp glow.
const float CX_VF_LAMP_SIGMA_MAX = 0.06;
// Maximum forward anisotropy applied to point lamps so high sunbeam anisotropy does not turn lamps into spotlights.
const float CX_VF_LAMP_MAX_G = 0.45;
// Conservative volumetric scatter weight for non-shadow-casting lamps (usually ambient/bounce fill lights).
const float CX_VF_UNSHADOWED_W = 0.45;
// Shadow factor floor past shadow.cubedist so distant behind-wall lamps do not pop unshadowed through walls.
const float CX_VF_FAR_SHADOW_W = 0.35;
// Half-float overflow guard for packed in-scattered radiance per metre.
const float CX_VF_PACK_MAX = 60000.0;
// The cover map's depth bias, as the precipitation pass's own cover test takes it.
const float CX_VF_COVER_BIAS = 0.002;
// A tile's edge, metres.
const float CX_VF_TILE = 10.0;

/// Henyey-Greenstein, scaled so the isotropic medium (g = 0) is 1 everywhere: its mean over the sphere is 1.
float CxVfHg(float c, float g)
{
    float d = max(1.0 + g * g - 2.0 * g * c, 1e-4);
    return (1.0 - g * g) / (d * sqrt(d));
}

/// The medium's phase for light arriving along `L` (point -> light) and leaving toward an eye looking along `V`.
float CxVfPhase(vec3 L, vec3 V, float g)
{
    float c = dot(L, V);
    return mix(CxVfHg(c, g), CxVfHg(c, CX_VF_BACK_G), CX_VF_BACK_W);
}

/// Drifting 3D patchiness factor around 1.0.
float CxVfPatch(vec3 world)
{
    if (uVfNoise.x <= 0.0) return 1.0;
    vec3 p = (world - uVfDrift) * uVfNoise.y;
    float n = uVfMed.x <= 0.0
        ? CxNoise3D(p)
        : 0.65 * CxNoise3D(p) + 0.35 * CxNoise3D(p * 2.03 + vec3(17.1, 3.7, 9.2));
    return max(1.0 + uVfNoise.x * n, 0.0);
}

/// The haze's extinction at `world`: thinning above the floor, dispersed near player/eye, broken into drifting patches.
float CxVfHaze(vec3 world)
{
    float h = uVfMed.x * exp(-uVfHeight.y * max(world.z - uVfHeight.x, 0.0));
    if (h <= 0.0) return 0.0;
    return h * CxVfProx(world, length(world - uVfEye), 0.25) * CxVfPatch(world);
}

#define CX_VFRAIN_HAZE 1
#include "cx_vfrain.glsl"

/// 1 = open sky above this point along the fall vector, 0 = roofed. No map, or a point past its edge, is open --
/// the verdict the precipitation pass's own cover test gives there.
float CxVfOpen(vec3 world)
{
    if (uVfCoverVp[3][3] == 0.0) return 1.0;
    vec4 c = uVfCoverVp * vec4(world, 1.0);
    vec3 n = c.xyz / c.w * 0.5 + 0.5;
    if (any(lessThan(n.xy, vec2(0.0))) || any(greaterThan(n.xy, vec2(1.0)))) return 1.0;
    return texture(uCover, vec4(n.xy, uVfCoverLayer, n.z - CX_VF_COVER_BIAS));
}

/// 1 = tile `c` is lit. A cell past the area's edge is its border ring's: lit, or dark where nothing stands there.
float CxVfSeenCell(ivec2 c)
{
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, uVfTiles.xy))) return float(1 - uVfTiles.z);
    return 1.0 - float((uVfHidden[c.y] >> c.x) & 1);
}

/// The share of the air at `world` that is lit: 1 over a lit tile and out to its edge, falling to 0 by the centre of
/// a dark one beside it. The engine draws a dark tile black, and the air over it is no brighter.
float CxVfSeen(vec3 world)
{
    if (uVfTiles.x <= 0) return 1.0;
    vec2 p = world.xy / CX_VF_TILE - 0.5;
    vec2 b = floor(p), f = p - b;
    ivec2 i = ivec2(b);
    float lit = mix(mix(CxVfSeenCell(i), CxVfSeenCell(i + ivec2(1, 0)), f.x),
                    mix(CxVfSeenCell(i + ivec2(0, 1)), CxVfSeenCell(i + ivec2(1, 1)), f.x), f.y);
    return min(2.0 * lit, 1.0);
}

/// Perceptual fog-scatter tinting: preserves negative lights and neutral whites, warms dim greenish-yellow
/// scatter away from olive/mustard, and progressively desaturates toward Mie mist away from the source.
vec3 CxVfLampTint(vec3 c, float dLight, float haloR)
{
    if (min(c.r, min(c.g, c.b)) < 0.0) return c;
    float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    if (lum <= 1e-6) return c;
    float yellowMask = clamp((min(c.r, c.g) - c.b) / max(max(c.r, c.g), 1e-5), 0.0, 1.0);
    float oliveMask = yellowMask * smoothstep(0.45, 0.85, c.g / max(c.r, 1e-5)) * smoothstep(0.5, 0.9, c.r / max(c.g, 1e-5));
    c.g *= mix(1.0, 0.74, oliveMask);
    c.b = max(c.b, lum * mix(0.0, 0.10, oliveMask));
    float t = clamp(dLight / max(haloR * 1.5, 1.0), 0.0, 1.0);
    float sat = mix(0.78, 0.52, t);
    float newLum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    c = mix(vec3(newLum), c, sat);
    return c * (lum / max(newLum, 1e-6));
}

/// Difference `atan(u1 / sp) - atan(u0 / sp)` without catastrophic cancellation when `u0` and `u1` share a sign.
float CxVfAtanDiff(float u0, float u1, float sp)
{
    float a = u0 / sp, b = u1 / sp;
    float ab = a * b;
    return ab >= 0.0 ? atan((b - a) / (1.0 + ab)) : atan(b) - atan(a);
}

/// Exact closed-form average of `(1 - dd/rr) / (atx + aty * dd/rr) * (haloR > 0 ? 1 / (1 + dd/haloR^2) : 1)` over a
/// ray segment of length `segLen` whose chord inside the light's sphere spans `[u0, u1]` around closest approach,
/// regularized in the denominator by `cellR2` (the froxel's transverse Nyquist half-width squared) so sub-froxel
/// distant point lights neither strobe under per-frame Z-jitter nor twinkle across XY froxel centres when panning.
float CxVfLampSegAvg(float dPerp2, float cellR2, float u0, float u1, float segLen, float rr, float atx, float aty, float haloR)
{
    float len = max(segLen, 1e-4);
    float du = u1 - u0;
    if (du <= 0.0 || rr <= 0.0) return 0.0;
    float ay = max(aty, 1e-4);
    float p = (atx * rr) / ay + dPerp2 + cellR2;
    float sp = sqrt(max(p, 1e-6));
    float ip = CxVfAtanDiff(u0, u1, sp) / sp;
    float num = max(rr - dPerp2, 0.0);
    if (haloR <= 0.0)
        return max(((num + p) * ip - du) / (ay * len), 0.0);
    float hr2 = haloR * haloR;
    float q = hr2 + dPerp2 + cellR2;
    if (abs(q - p) > 1e-3 * max(p, q))
    {
        float sq = sqrt(max(q, 1e-6));
        float iq = CxVfAtanDiff(u0, u1, sq) / sq;
        return max(((num + p) * ip - (num + q) * iq) * hr2 / ((q - p) * ay * len), 0.0);
    }
    float endTerm = u1 / (u1 * u1 + p) - u0 / (u0 * u0 + p);
    float i1 = 0.5 * (endTerm + ip) / max(p, 1e-6);
    float i2 = 0.5 * (ip - endTerm);
    return max((num * i1 - i2) * hr2 / (ay * len), 0.0);
}

/// Every clustered point light's scatter contribution integrated analytically along the unjittered froxel segment
/// `[p0, p0 + cV * segLen]` (view depths `[d0, d1]`, ray length per depth unit `rayLen`, transverse Nyquist radius
/// `cellR`), attenuated by medium extinction `sigmaLocal` and compressed with a peak-biased soft combiner.
/// Walks `CxListN` (all binned lights) and applies `CxLightFarFade` so distant lamps never blink across relevance
/// or distance boundaries. Ambient-class lights (`slot == -2`) stay unshadowed and unphased as area colour modifiers.
vec3 CxVfLamps(vec3 p0, vec3 cV, float segLen, float d0, float dMid, float rayLen, float cellR, float sigmaLocal)
{
    uint cl = CxCluster(dMid);
    uint n = CxListN(cl);
    if (n == 0u) return vec3(0.0);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    float rMax2 = rMax * rMax;
    float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
    float hotY2 = uHot.y * uHot.y;
    float cellR2 = cellR * cellR;
    float invRayLen = 1.0 / max(rayLen, 1e-4);
    float sigmaClamped = min(sigmaLocal, 0.25);
    vec3 acc = vec3(0.0);
    vec3 peak = vec3(0.0);
    vec3 negAcc = vec3(0.0);
    float peakLum = 0.0;
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u];
        float rr = pr.w * pr.w;
        if (rr <= 0.0) continue;
        vec3 toL = pr.xyz - p0;
        float tProj = dot(toL, cV);
        float dPerp2 = max(dot(toL, toL) - tProj * tProj, 0.0);
        if (dPerp2 >= rr * rMax2) continue;
        vec4 cs = uLights[li * 2u + 1u];
        vec3 c = CxLightLinear(cs.rgb);
        float rw = min(r2, CxReachCut(abs(c)));
        float effCut = min(rMax2, rw);
        if (rw <= 0.0 || dPerp2 >= rr * effCut) continue;
        float halfChord = sqrt(max(rr * effCut - dPerp2, 0.0));
        float s0 = max(0.0, tProj - halfChord);
        float s1 = min(segLen, tProj + halfChord);
        if (s1 <= s0) continue;
        float tEval = clamp(tProj, s0, s1);
        float dEval = d0 + tEval * invRayLen;
        if (uBorderColor.w > 0.0)
        {
            float farW = CxLightFarFade(dEval, pr.w, rw);
            if (farW <= 0.0) continue;
            c *= farW;
        }
        vec3 pEval = p0 + cV * tEval;
        vec3 d = pr.xyz - pEval;
        float dd = dot(d, d);
        float f2 = dd / rr;
        float reachFade = rw < 1e29 ? clamp((rw - f2) / (rw * 0.3), 0.0, 1.0) : 1.0;
        float fallPow = uFalloff.z != 1.0 ? pow(max(1.0 - f2, 0.0), uFalloff.z - 1.0) : 1.0;
        float u0 = s0 - tProj, u1 = s1 - tProj;
        int slot = CxLightSlot(int(cs.w));
        float luma = dot(abs(c), vec3(0.2126, 0.7152, 0.0722));
        float invD = inversesqrt(max(dd, 1e-8));
        float dLight = dd * invD;
        vec3 L = d * invD;
        float hotTerm = 0.0;
        if (uHot.x > 0.0)
        {
            float th = max(1.0 - f2 / hotY2, 0.0);
            hotTerm = uHot.x * max(1.0 - f2, 0.0) * reachFade * fallPow * th * th / at.x * ((s1 - s0) / max(segLen, 1e-4));
        }
        if (slot == -2)
        {
            float att = uFalloff.x * reachFade * fallPow * CxVfLampSegAvg(dPerp2, cellR2, u0, u1, segLen, rr, at.x, at.y, 0.0) + hotTerm;
            if (att * luma < 0.002) continue;
            float beer = exp(-sigmaClamped * dLight);
            vec3 tc = CxVfLampTint(c, dLight, max(pr.w * 0.5, 1.0)) * (att * beer);
            if (min(c.r, min(c.g, c.b)) < 0.0) { negAcc += tc; continue; }
            acc += tc;
            float lum = dot(tc, vec3(0.2126, 0.7152, 0.0722));
            if (lum > peakLum) { peakLum = lum; peak = tc; }
            continue;
        }
        float haloR = mix(3.5, clamp(sqrt(max(pr.w, 1.0)) * 1.4, 2.5, 8.0), uVfLocal.z);
        float attConf = uFalloff.x * reachFade * fallPow * CxVfLampSegAvg(dPerp2, cellR2, u0, u1, segLen, rr, at.x, at.y, haloR)
                      + hotTerm / (1.0 + (dd + cellR2) / (haloR * haloR));
        if (attConf * luma < 0.002) continue;
        float beer = exp(-sigmaClamped * dLight);
        float sh = slot >= 0 ? 1.0 : CX_VF_UNSHADOWED_W;
        // `false` is a literal, so the blocker search and both discs fold out of the inlined body
        if (uVfLocal.y > 0.0 && slot >= 0)
        {
            float dfade = uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, dEval) : 1.0;
            sh = dfade > 0.0 ? mix(CX_VF_FAR_SHADOW_W, CxLocalShadowQ(slot, pEval, L, 1.0, 0.0, dEval, false), dfade) : CX_VF_FAR_SHADOW_W;
        }
        float phase = mix(1.0, CxVfPhase(L, cV, min(uVfPhase, CX_VF_LAMP_MAX_G)), 0.65);
        vec3 contrib = CxVfLampTint(c, dLight, haloR) * (attConf * beer * sh * phase);
        if (min(c.r, min(c.g, c.b)) < 0.0) { negAcc += contrib; continue; }
        acc += contrib;
        float lum = dot(contrib, vec3(0.2126, 0.7152, 0.0722));
        if (lum > peakLum) { peakLum = lum; peak = contrib; }
    }
    vec3 excess = max(acc - peak, vec3(0.0));
    float exLum = dot(excess, vec3(0.2126, 0.7152, 0.0722));
    vec3 lamps = peak + excess * (0.55 / (1.0 + exLum * 2.5)) + negAcc;
    return lamps * uDayDim;
}

/// Single-tap jittered static sun shadow: temporal history (~0.9) smooths cascade edges across frames.
float CxVfSunShadow(vec3 world)
{
    if (uSunCascades <= 0) return 1.0;
    for (int i = 0; i < uSunCascades; i++)
    {
        vec4 clip = uSunVp[i] * vec4(world, 1.0);
        vec3 ndc = clip.xyz / clip.w;
        if (any(greaterThan(abs(ndc.xy), vec2(CX_SUN_BORDER))) || abs(ndc.z) > 1.0) continue;
        vec2 texel = 1.0 / vec2(textureSize(uSunShadow, 0).xy);
        vec2 uv = ndc.xy * 0.5 + 0.5 + uVfJitter.xy * texel;
        float ref = ndc.z * 0.5 + 0.5 - uSunBias[i];
        return texture(uSunShadow, vec4(uv, float(i), ref));
    }
    return 1.0;
}

void main()
{
    ivec3 id = ivec3(gl_GlobalInvocationID);
    if (any(greaterThanEqual(id, uVfGrid))) return;
    vec2 grid = vec2(uVfGrid.xy);
    vec2 cuv = (vec2(id.xy) + 0.5) / grid;
    vec3 cRay = CxVfRay(cuv);
    float dMid = CxVfDepth(float(id.z) + 0.5);
    // the froxel's CENTRE, where last frame's grid stored its own average of this froxel
    vec3 centre = uVfEye + cRay * dMid;
    vec3 p = vec3(-1.0);
    bool inFrustum = false;
    if (uVfPrevZ.w > 0.5)
    {
        vec4 c = uVfPrevVp * vec4(centre, 1.0);
        if (c.w > 0.0)
        {
            p = vec3(c.xy / c.w * 0.5 + 0.5, log(max(c.w, uVfPrevZ.x) / uVfPrevZ.x) * uVfPrevZ.y);
            inFrustum = all(greaterThanEqual(p, vec3(0.0))) && all(lessThanEqual(p, vec3(1.0)));
        }
    }
    // local_size = (8, 8, 1) holds id.z constant across the workgroup so alternating Z-slices skip with zero warp divergence
    if (inFrustum && id.z >= 4 && (((id.z ^ (uVfPrevZ.w > 1.5 ? 1 : 0)) & 1) != 0))
    {
        imageStore(uVfOut, id, texture(uVfHist, p));
        return;
    }
    vec2 uv = (vec2(id.xy) + 0.5 + uVfJitter.xy) / grid;
    float depth = CxVfDepth(float(id.z) + uVfJitter.z);
    vec3 world = uVfEye + CxVfRay(uv) * depth;
    vec3 toEye = world - uVfEye;
    float dist = length(toEye);
    vec3 V = toEye / max(dist, 1e-4);
    float d0 = CxVfDepth(float(id.z));
    float d1 = CxVfDepth(float(id.z + 1));
    float rayLen = length(cRay);
    vec3 cV = cRay / max(rayLen, 1e-4);
    cxClusterXY = cuv * vec2(uGrid.xy);   // the light grid spans the same viewport in tile units
    float open = uVfRain.x > 0.0 ? CxVfOpen(world) : 1.0;
    // rain thins across vfog.top, so a ray climbing to the sky leaves the veil behind
    float rain = uVfRain.x * CxVfVeilTop(world);
    float wall = 0.0;
    if (uVfMed.y > 0.0)
    {
        for (int j = 0; j < CX_VF_WALL_TAPS; j++)
        {
            vec3 tap = uVfEye + cRay * mix(d0, d1, (float(j) + 0.5) / float(CX_VF_WALL_TAPS));
            wall += CxVfWall(tap, cV) + CxVfAerial(tap, cV);
        }
        wall /= float(CX_VF_WALL_TAPS);
    }
    float haze = CxVfDensity(world, dist, open, rain, uVfRain.y);
    float impDens = (uImpScale.w > 0.0 && (uImpCounts.x > 0 || uImpCounts.y > 0)) ? CxImpFogDensity(world) : 1.0;
    haze *= impDens;
    float sigma = haze + wall;
    float alt = max(world.z - uVfOrigin.z, 0.0);
    float skyPull = uVfSky.w * clamp(max(smoothstep(2.0, max(uVfBank.w, 3.0), alt), smoothstep(0.0, 0.22, V.z)), 0.0, 1.0);
    vec3 amb = mix(uVfAmbient, uVfSky.rgb, skyPull);
    vec3 atmo = amb * (1.0 - uVfSun.w);
    if (uVfSun.w > 0.0) atmo += amb * uVfSun.rgb * (CxVfPhase(uAreaDir, V, uVfPhase) * CxVfSunShadow(world) * CxCloudShade(world));
    vec3 lampScatter = vec3(0.0);
    // a rain-only build gathers no lamps at all: uVfLocal.x is 0 there, so the walk folds out here
    if (uVfRain.y > 0.0 && uVfLocal.x > 0.0)
    {
        float cDist = dMid * rayLen;
        float lampProx = CxVfProx(centre, cDist, 0.55);
        float hasFog = (uVfMed.y > 0.0 || uVfMed.x > 0.0) ? 1.0 : 0.0;
        float airH = exp(-uVfHeight.y * max(centre.z - uVfHeight.x, 0.0));
        float patchVal = hasFog > 0.0 ? CxVfPatch(centre) : 1.0;
        float lampHaze = uVfMed.x > 0.0 ? uVfMed.x * airH * CxVfProx(centre, cDist, 0.25) * patchVal * impDens : 0.0;
        float lampSigma = min(hasFog * CX_VF_LAMP_AIR * airH * patchVal + 0.5 * lampHaze, CX_VF_LAMP_SIGMA_MAX) * lampProx;
        if (lampSigma > 1e-5)
        {
            float segLen = max((d1 - d0) * rayLen, 1e-4);
            vec3 cRayDx = CxVfRay(cuv + vec2(1.0 / grid.x, 0.0)) - cRay;
            float cellR = 0.6 * dMid * length(cRayDx);
            vec3 lamps = uVfLocal.x * CxVfLamps(uVfEye + cRay * d0, cV, segLen, d0, dMid, rayLen, cellR, sigma);
            float lLum = dot(max(lamps, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
            if (lLum > 1e-5) lamps *= CX_VF_LAMP_CAP / (lLum + CX_VF_LAMP_CAP);
            lampScatter = lamps * (lampSigma * CX_VF_LAMP_GAIN);
        }
    }
    vec3 scatter = CxLitFloor(CxVfScatter(atmo * sigma, lampScatter, uVfRain.y)) * CxVfSeen(centre);
    vec4 v = vec4(min(scatter * CX_VF_PACK, vec3(CX_VF_PACK_MAX)), sigma);
    if (inFrustum)
    {
        vec4 hist = texture(uVfHist, p);
        float drop = clamp((hist.a - v.a) / max(hist.a, 0.01), 0.0, 1.0);
        float impFlush = impDens != 1.0 ? 0.55 : 0.0;
        float w = id.z >= 4 ? uVfPrevZ.z * uVfPrevZ.z : uVfPrevZ.z;
        v = mix(v, hist, w * (1.0 - max(0.85 * drop, impFlush)));
    }
    imageStore(uVfOut, id, v);
}
