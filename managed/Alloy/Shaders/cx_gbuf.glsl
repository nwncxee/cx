// CX-188 (ADR 0029): the deferred G-buffer -- the colour pass's CX_DEFERRED twin writes it beside the colour on
// draw buffers 4..5 (opaque and cutout, main view only), and cx_deferred_cs reads it back per pixel to add the
// point lights the twin no longer walks. This file IS the format: the writer and the reader both include it (a
// reader includes cx_chartbuf ahead of it), and docs/spec/deferred-lighting.md says what every lane
// means. Change a lane here or nowhere.
// 40 bytes a pixel: two RGBA32UI words, G0 the header every reader takes (flags, normal, depth, the lobe's
// scalars, the draw's slot) and G1 the transfer weights only the light walk and the debt read, and one RG32UI, G2,
// the surface fade the walk and the debt spend per light and the ambient-class lights' weight. What the reader can
// rebuild is not stored: cxSpecScale (CxSpecScaleOf, off N, V, rough, coat and the one colour each model's lobe
// reads), and the per-draw sheen and lightmap record, fetched by slot from the same buffers the twin read them from.
// 4 bytes more, G3 (R32UI), on a frame something reads them: the standing water, and what a pixel is of its own
// (CX_GB_LAYER_*) -- a stage that sets a layer per pixel writes one, and so does a material marked as skin or strands.
// A frame with neither leaves the target out of the pass.
// A pixel no twin draw covered holds G0 = 0, which reads back as flags 0 -- "not mine" -- so the sky, grass and
// every forward-lit class are left alone by construction.
// A forward draw that lands on a pixel a twin already wrote (a hosted or viz batch, a non-prepassed LEQUAL batch)
// writes no G-buffer and leaves that record behind; the record therefore carries the twin's own view depth and
// the reader drops it when the frame's depth no longer agrees -- the same test Ssr's record takes (CX_SSR_RECORD).
#ifndef CX_GBUF
#define CX_GBUF
#include "cx_ssrrec.glsl"
#include "cx_depthlin.glsl"

/// G0.x's flag byte. CX_GB_DEFERRED is the only bit the reader gates on; the rest select the walk's branches
/// exactly as the forward loop's own arguments did (baked, onMover, the film statics, cxRecvShadow == 0).
const uint CX_GB_DEFERRED = 1u, CX_GB_BAKED = 2u, CX_GB_ONMOVER = 4u, CX_GB_FILM = 8u, CX_GB_NOSHADOW = 16u,
           CX_GB_STOCKLOBE = 32u, CX_GB_NORMALMAP = 64u, CX_GB_DEFERRED_SUN = 128u;
/// How far (a share of view depth) the record's depth may sit off the frame's before a later draw is judged to
/// have covered it.
const float CX_GB_RECORD = 0.01;
/// G0.w's slot lane: ownership slots up to 2^18 - 1 (AlloyRenderer.MaxOwned is held under it by a self-check).
const uint CX_GB_SLOT_BITS = 18u;
/// G2's fade lane: fSurfaceFadeModifier in 8 bits over [0, this] -- 1 / SURFACE_FADE_POINT_MIN, its ceiling.
const float CX_GB_FADE_MAX = 10.0;

/// Everything the point-light walk reads off the fragment, plus the transfer weights that carry its result into
/// the finished pixel. Field names follow the lit stage's own variables.
struct CxGbuf
{
    uint flags;
    vec3 N;            // the shading normal the forward loop was handed
    float rough;       // the loop's `rough` (after the wet splice and specular AA)
    float spec;        // cxSpec / the loop's `specularity`
    float fresnel;     // cxFresnel
    float coat;        // cxCoat (film included)
    float coatRough;   // cxCoatRough (an alpha)
    vec3 specC;        // cxF0 under the modern model, the specular colour under the engine's (CxSpecScaleOf's c); on strands
                       // with a second band that band's colour, their F0 being the one number `spec` (CxGbStrandOf)
    int slot;          // the draw's ownership slot: uDraw[slot].ext1 is its sheen where the pixel has no layer of its own,
                       // uChart[slot] its lightmap record
    float specT;       // P: d(final pixel)/d(pointSpec) -- dirOcc, the ghost divide, keyhole, fog transmittance
    vec3 diffT;        // Wd: d(final pixel)/d(point) -- albedo, matDiffuse, kd, coatT, wxTransmit, dirOcc, the env
                       // pattern and coat-probe couplings, keyhole, fog transmittance
    float lmLum;       // luminance of the UNDIMMED lightmap term `lm` (the lmSub.x denominator); 0 = not baked
    float lmTexel;     // CxLmTexelWorld(chart.rec) -- read side only, from uChart[slot]
    vec4 lmMover;      // CxLightmapMover(chart.rec, vChart)
    vec4 lmPick;       // chart.pick (-1 = no channel) -- read side only, from uChart[slot]
    float viewDepth;   // the twin's own linear view depth (1 / gl_FragCoord.w), the record's ownership test
    vec3 lmShare;      // L: the baked term's whole contribution to the final pixel (diffuse and its lobe), which the
                       // hot-light debt scales back: final -= L * min(lmSub.x / lmLum + lmSub.y, 1)
    vec4 surfFade;     // cxSurfFade: the geometric normal and the per-light surface fade, w 0 = none
    vec3 ambT;         // Wa: d(final pixel)/d(cxAmbWalk) -- albedo, matAmbient, occlusion, kd, coatT, wxTransmit, the
                       // env pattern and coat-probe couplings, keyhole, fog transmittance
    float water;       // cxWxStand: the water standing over the surface, 0 none to 1 the puddle-depth setting
};

/// sqrt-encoded unorm for the small alphas and the colour, where a linear code would lose a film's 0.02.
float CxGbSq(float x) { return sqrt(clamp(x, 0.0, 1.0)); }
float CxGbUnsq(float x) { return x * x; }

/// Shared-exponent RGB (GL's RGB9_E5 layout, which GLSL has no pack builtin for): non-negative, 9 mantissa bits
/// against the largest channel -- the weights' own range, half floats' dynamic range in one word.
uint CxGbPack9e5(vec3 c)
{
    c = clamp(c, vec3(0.0), vec3(65408.0));
    int e;
    frexp(max(c.r, max(c.g, c.b)), e);
    e = max(e, -15) + 15;
    uvec3 m = uvec3(min(floor(c * exp2(float(24 - e)) + 0.5), vec3(511.0)));
    return m.r | (m.g << 9u) | (m.b << 18u) | (uint(e) << 27u);
}
vec3 CxGbUnpack9e5(uint p)
{
    return vec3(p & 511u, (p >> 9u) & 511u, (p >> 18u) & 511u) * exp2(float(int(p >> 27u)) - 24.0);
}

/// G3: bits 0..7 the standing water, 8..9 the KIND of the pixel's own layer and 10..31 what that kind says of it. A
/// pixel is one kind -- cloth, skin or a strand of hair, never two -- which is why they share the word. NONE, which a
/// cleared pixel reads as and every stage that sets no layer writes, leaves the pixel its draw record's layers.
/// The numbers are cx_core::alloy::db::kind's.
const uint CX_GB_LAYER_NONE = 0u, CX_GB_LAYER_CLOTH = 1u, CX_GB_LAYER_SKIN = 2u, CX_GB_LAYER_STRAND = 3u;

/// What a draw's material marks it as. The mark is the whole part of its record's ext1.w, past any roughness a sheen has there,
/// and the rest of ext1 is that kind's own numbers, 0 to 1. Never ask it of glass, whose ext1 is something else.
uint CxGbMark(vec4 ext1) { return ext1.w >= float(CX_GB_LAYER_SKIN) ? min(uint(ext1.w), CX_GB_LAYER_STRAND) : CX_GB_LAYER_NONE; }

/// The water of a G3 word, 0 none to 1 the puddle-depth setting.
float CxGbWater(uint g3) { return float(g3 & 255u) / 255.0; }
uint CxGbWaterPack(float water) { return uint(clamp(int(round(clamp(water, 0.0, 1.0) * 255.0)), 0, 255)) & 255u; }

/// Cloth: the sheen's linear colour, 5 sqrt-coded bits a channel, then its perceptual roughness in 7. Black is a
/// pixel with no sheen, whatever its draw's record says.
uint CxGbClothPack(vec3 sheen, float rough)
{
    uvec3 c = uvec3(clamp(ivec3(round(vec3(CxGbSq(sheen.r), CxGbSq(sheen.g), CxGbSq(sheen.b)) * 31.0)), 0, 31)) & 31u;
    uint r = uint(clamp(int(round(clamp(rough, 0.0, 1.0) * 127.0)), 0, 127)) & 127u;
    return (CX_GB_LAYER_CLOTH << 8u) | (c.r << 10u) | (c.g << 15u) | (c.b << 20u) | (r << 25u);
}

/// The sheen a pixel is lit with, as CxSheenOf takes it (linear colour, perceptual roughness): a cloth word's own, none for
/// skin and strands, else <paramref name="ext1"/>, its draw record's, untouched.
vec4 CxGbClothOf(uint g3, vec4 ext1)
{
    uint kind = (g3 >> 8u) & 3u;
    if (kind == CX_GB_LAYER_NONE) return ext1;
    if (kind != CX_GB_LAYER_CLOTH) return vec4(0.0);
    vec3 c = vec3((uvec3(g3) >> uvec3(10u, 15u, 20u)) & 31u) / 31.0;
    return vec4(c * c, float(g3 >> 25u) / 127.0);
}

/// Skin: the kind's three numbers, 0 to 1, in 7 bits each. Strands have a fourth, and a word of their own (CxGbStrandPack).
uint CxGbMarkPack(uint kind, vec3 own)
{
    uvec3 v = uvec3(clamp(ivec3(round(clamp(own, 0.0, 1.0) * 127.0)), 0, 127)) & 127u;
    return (kind << 8u) | (v.x << 10u) | (v.y << 17u) | (v.z << 24u);
}

/// Is the pixel skin or a strand, and which: its kind, with the kind's numbers in <paramref name="own"/>. 0 for any other.
uint CxGbMarkOf(uint g3, out vec3 own)
{
    uint kind = (g3 >> 8u) & 3u;
    own = vec3((uvec3(g3) >> uvec3(10u, 17u, 24u)) & 127u) / 127.0;
    return kind >= CX_GB_LAYER_SKIN ? kind : 0u;
}

/// G0.x's normal lane, bits 8..31: octahedral, two 12-bit snorms, 0 exact (a flat floor stays flat).
uint CxGbNormalPack(vec3 N)
{
    vec2 enc = CxOctEncode(N);
    if (any(isnan(enc))) enc = vec2(0.0);
    uvec2 n = uvec2(clamp(ivec2(round(clamp(enc, -1.0, 1.0) * 2047.0)) + 2048, 0, 4095)) & 4095u;
    return (n.x << 8u) | (n.y << 20u);
}
ivec2 CxGbNormalCode(uint g0x) { return ivec2((g0x >> 8u) & 4095u, g0x >> 20u) - 2048; }
vec3 CxGbNormalOf(uint g0x) { return CxOctDecode(vec2(CxGbNormalCode(g0x)) / 2047.0); }

/// Strands of hair or thread, as cx_strand lights them.
struct CxGbStrand
{
    vec3 dir;         // the way they run, square to the normal
    float strength;   // what the bands take of the round highlight's place; 0 = no strands
    float rough;      // the first band's alpha
    float second;     // the second band's strength; 0 = one band, and the pixel's colour words are its own F0
};
/// The least a strand's perceptual roughness can be: under it a band is narrower than the angle's own steps, and than a pixel.
const float CX_GB_STRAND_SMOOTH = 0.25;
/// Steps of each lane: the angle's over a whole turn, since the second band lies on one side of the first.
const float CX_GB_STRAND_TURN = 512.0, CX_GB_STRAND_SHARE = 15.0, CX_GB_STRAND_ROUGH = 63.0, CX_GB_STRAND_SECOND = 7.0;
/// A strength as a pixel has it: 0 for one too small to hold, which is no strands. Every stage asks here, so the forward path
/// drops the sheen of the pixels the G-buffer does.
float CxGbStrandShare(float x, float steps) { return x * steps >= 0.5 ? min(x, 1.0) : 0.0; }

/// Two axes square to the normal a G0.x word holds (Duff et al. 2017). Which of the two forms it takes is told from the word's
/// whole numbers, so the writer and the reader never differ on it, even on a wall, where the normal's z is a rounding error.
void CxGbStrandAxes(uint g0x, out vec3 x, out vec3 y)
{
    ivec2 code = abs(CxGbNormalCode(g0x));
    vec3 n = CxGbNormalOf(g0x);
    float s = code.x + code.y <= 2047 ? 1.0 : -1.0, a = -1.0 / (s + n.z), b = n.x * n.y * a;
    x = vec3(1.0 + s * n.x * n.x * a, s * b, -s * n.x);
    y = vec3(b, s + n.y * n.y * a, -n.y);
}

/// Strands: 9 bits of angle on the axes the pixel's own normal gives, 4 of strength, 6 of perceptual roughness over what
/// CX_GB_STRAND_SMOOTH leaves and 3 of the second band. <paramref name="g0x"/> holds that normal (CxGbNormalPack).
uint CxGbStrandPack(uint g0x, CxGbStrand s)
{
    vec3 x, y;
    CxGbStrandAxes(g0x, x, y);
    vec2 at = vec2(dot(s.dir, x), dot(s.dir, y));
    float turn = dot(at, at) > 0.0 ? atan(at.y, at.x) / 6.2831853 : 0.0;
    uint a = uint(int(round(turn * CX_GB_STRAND_TURN)) & 511);
    uint k = uint(clamp(int(round(clamp(s.strength, 0.0, 1.0) * CX_GB_STRAND_SHARE)), 0, 15));
    float p = (sqrt(max(s.rough, 0.0)) - CX_GB_STRAND_SMOOTH) / (1.0 - CX_GB_STRAND_SMOOTH);
    uint r = uint(clamp(int(round(clamp(p, 0.0, 1.0) * CX_GB_STRAND_ROUGH)), 0, 63));
    uint b = uint(clamp(int(round(clamp(s.second, 0.0, 1.0) * CX_GB_STRAND_SECOND)), 0, 7));
    return (CX_GB_LAYER_STRAND << 8u) | (a << 10u) | (k << 19u) | (r << 23u) | (b << 29u);
}

/// The strands of a pixel, strength 0 for one of another kind.
CxGbStrand CxGbStrandOf(uint g3, uint g0x)
{
    if (((g3 >> 8u) & 3u) != CX_GB_LAYER_STRAND) return CxGbStrand(vec3(0.0), 0.0, 1.0, 0.0);
    vec3 x, y;
    CxGbStrandAxes(g0x, x, y);
    float turn = float((g3 >> 10u) & 511u) * (6.2831853 / CX_GB_STRAND_TURN);
    float p = mix(CX_GB_STRAND_SMOOTH, 1.0, float((g3 >> 23u) & 63u) / CX_GB_STRAND_ROUGH);
    return CxGbStrand(cos(turn) * x + sin(turn) * y, float((g3 >> 19u) & 15u) / CX_GB_STRAND_SHARE, p * p,
                      float(g3 >> 29u) / CX_GB_STRAND_SECOND);
}

/// What the second band of a pixel's strands has of each channel. Its colour is in the pixel's colour words, whose F0 is then the one
/// number <paramref name="spec"/>, so this takes it out of them. Black, and the words as they are, for a pixel with no such band.
vec3 CxGbStrandTint(uint g3, float spec, inout vec3 specC)
{
    float second = ((g3 >> 8u) & 3u) == CX_GB_LAYER_STRAND ? float(g3 >> 29u) / CX_GB_STRAND_SECOND : 0.0;
    if (second <= 0.0) return vec3(0.0);
    vec3 tint = specC * second;
    specC = vec3(spec);
    return tint;
}

/// The two words a pixel's record packs into -- the writer's whole half, outside CX_GBUF_OUT so check-shaders.py
/// can round-trip it through the reader.
void CxGbufPack(CxGbuf g, out uvec4 w0, out uvec4 w1, out uvec2 w2)
{
    uint coat = uint(clamp(int(round(clamp(g.coat, 0.0, 1.0) * 127.0)), 0, 127)) & 127u;
    uint coatR = uint(clamp(int(round(CxGbSq(g.coatRough) * 127.0)), 0, 127)) & 127u;
    w0 = uvec4((g.flags & 255u) | CxGbNormalPack(g.N),
               // the half fills bytes 0..1, the two unorms bytes 2..3
               packHalf2x16(vec2(g.viewDepth, 0.0)) | packUnorm4x8(vec4(0.0, 0.0, g.rough, g.spec)),
               packUnorm4x8(vec4(CxGbSq(g.specC.r), CxGbSq(g.specC.g), CxGbSq(g.specC.b), g.fresnel)),
               (uint(g.slot) & ((1u << CX_GB_SLOT_BITS) - 1u)) | (coat << 18u) | (coatR << 25u));
    w1 = uvec4(CxGbPack9e5(g.diffT), CxGbPack9e5(g.lmShare), packHalf2x16(vec2(g.specT, g.lmLum)),
               packUnorm4x8(g.lmMover));
    w2 = uvec2(0u, CxGbPack9e5(g.ambT));
    uint q = uint(clamp(int(round(clamp(g.surfFade.w / CX_GB_FADE_MAX, 0.0, 1.0) * 255.0)), 0, 255)) & 255u;
    if (q != 0u)
    {
        vec2 encNg = CxOctEncode(g.surfFade.xyz);
        if (any(isnan(encNg))) encNg = vec2(0.0);
        uvec2 ng = uvec2(clamp(ivec2(round(clamp(encNg, -1.0, 1.0) * 2047.0)) + 2048, 0, 4095)) & 4095u;
        w2.x = ng.x | (ng.y << 12u) | (q << 24u);
    }
}

#ifdef CX_GBUF_OUT
layout(location = 4) out uvec4 oGb0;   // N + flags, viewDepth + rough + spec, specC + fresnel, slot + coat + coatRough
layout(location = 5) out uvec4 oGb1;   // Wd, L, P + lmLum, lmMover
layout(location = 6) out uvec2 oGb2;   // the geometric normal + the surface fade, Wa
layout(location = 7) out uint oGb3;    // the standing water a rain splash landing here reads, the pixel's own layer

/// The pixel's own layer (CxGbClothPack, CxGbMarkPack, CxGbStrandPack), set ahead of CxGbufWrite by a stage that has one.
uint cxGbLayer = CX_GB_LAYER_NONE;

void CxGbufWrite(CxGbuf g) { CxGbufPack(g, oGb0, oGb1, oGb2); oGb3 = cxGbLayer | CxGbWaterPack(g.water); }
void CxGbufClear() { oGb0 = uvec4(0u); oGb1 = uvec4(0u); oGb2 = uvec2(0u); oGb3 = 0u; }
#endif

/// <see cref="CxDepthStepSlack"/> at pixel <paramref name="p"/> off the frame depth buffer, linearised by
/// <paramref name="proj"/>'s depth row as every reader linearises its own pixel.
float CxGbufDepthSlack(sampler2D depth, ivec2 p, float z, mat4 proj)
{
    ivec2 hi = textureSize(depth, 0) - 1;
    ivec2 s = (p & 1) * -2 + 1;   // toward the pixel's partner in its aligned 2x2 block, where a coarse fragment lies
    float zx0 = CxDepthViewZ(texelFetch(depth, clamp(p + ivec2(s.x, 0), ivec2(0), hi), 0).r, proj);
    float zx1 = CxDepthViewZ(texelFetch(depth, clamp(p - ivec2(s.x, 0), ivec2(0), hi), 0).r, proj);
    float zy0 = CxDepthViewZ(texelFetch(depth, clamp(p + ivec2(0, s.y), ivec2(0), hi), 0).r, proj);
    float zy1 = CxDepthViewZ(texelFetch(depth, clamp(p - ivec2(0, s.y), ivec2(0), hi), 0).r, proj);
    return CxDepthStepSlack(z, zx0, zx1, zy0, zy1);
}

/// The reader's header: flags, normal, view depth, the lobe's scalars and the slot -- all G0, so a reader that
/// needs no weight (cx_defshadow_cs) fetches 16 bytes. False = no twin draw lit this pixel, or a later draw
/// covered it. <paramref name="frameDepth"/> is the depth buffer's linear view depth, <paramref name="slack"/>
/// the coarse fragment's allowance on top of CX_GB_RECORD (CxGbufDepthSlack).
bool CxGbufReadHead(uvec4 g0, float frameDepth, float slack, out CxGbuf g)
{
    g.flags = g0.x & 255u;
    if ((g.flags & CX_GB_DEFERRED) == 0u) return false;
    vec4 a = unpackUnorm4x8(g0.y);
    g.viewDepth = unpackHalf2x16(g0.y).x;
    if (!(abs(g.viewDepth - frameDepth) < CX_GB_RECORD * max(frameDepth, 1e-6) + slack)) return false;
    g.N = CxGbNormalOf(g0.x);
    g.rough = a.z; g.spec = a.w;
    vec4 c = unpackUnorm4x8(g0.z);
    g.specC = vec3(CxGbUnsq(c.r), CxGbUnsq(c.g), CxGbUnsq(c.b)); g.fresnel = c.w;
    g.slot = int(g0.w & ((1u << CX_GB_SLOT_BITS) - 1u));
    g.coat = float((g0.w >> 18u) & 127u) / 127.0;
    g.coatRough = CxGbUnsq(float(g0.w >> 25u) / 127.0);
    return true;
}

/// What the light walk itself reads: the header, G1's mover lane and the lightmap record the twin read by the
/// same slot -- everything but the transfer weights. <paramref name="g1w"/> is G1.w alone.
bool CxGbufReadWalk(uvec4 g0, uint g1w, float frameDepth, float slack, out CxGbuf g)
{
    if (!CxGbufReadHead(g0, frameDepth, slack, g)) return false;
    g.lmMover = unpackUnorm4x8(g1w);
    CxChart chart = uChart[g.slot];
    g.lmTexel = CxLmTexelWorld(chart.rec);
    g.lmPick = chart.pick;
    return true;
}

/// The slack <paramref name="g0"/>'s record needs: none for a record inside the bare CX_GB_RECORD tolerance, or one
/// that is no deferred record at all, else CxGbufDepthSlack. The slack is never negative, so a record inside the bare
/// tolerance owns the pixel either way: the same verdict, with the four neighbour fetches only where they decide it.
float CxGbufSlackIf(uvec4 g0, float frameDepth, sampler2D depth, ivec2 p, mat4 proj)
{
    bool bare = (g0.x & CX_GB_DEFERRED) == 0u || abs(unpackHalf2x16(g0.y).x - frameDepth) < CX_GB_RECORD * max(frameDepth, 1e-6);
    return bare ? 0.0 : CxGbufDepthSlack(depth, p, frameDepth, proj);
}

/// <see cref="CxGbufReadWalk"/> with the slack fetched only where it decides ownership (CxGbufSlackIf).
bool CxGbufReadWalk(uvec4 g0, uint g1w, float frameDepth, sampler2D depth, ivec2 p, mat4 proj, out CxGbuf g)
{
    return CxGbufReadWalk(g0, g1w, frameDepth, CxGbufSlackIf(g0, frameDepth, depth, p, proj), g);
}

/// <see cref="CxGbufReadHead"/> with the slack fetched only where it decides ownership (CxGbufSlackIf).
bool CxGbufReadHead(uvec4 g0, float frameDepth, sampler2D depth, ivec2 p, mat4 proj, out CxGbuf g)
{
    return CxGbufReadHead(g0, frameDepth, CxGbufSlackIf(g0, frameDepth, depth, p, proj), g);
}

/// The transfer weights (G1.xyz), for a reader that applies them only once its walk is done: decoded at the
/// top, these seven floats sit live across the whole walk and cost the deferred pass its occupancy.
void CxGbufWeights(uvec4 g1, inout CxGbuf g)
{
    g.diffT = CxGbUnpack9e5(g1.x);
    g.lmShare = CxGbUnpack9e5(g1.y);
    vec2 pl = unpackHalf2x16(g1.z);
    g.specT = pl.x; g.lmLum = pl.y;
}

/// G2.y: the ambient-class lights' weight, for a reader that applies it once its walk is done.
vec3 CxGbufAmbT(uint g2y) { return CxGbUnpack9e5(g2y); }

/// The whole record: the header, the weights, and the lightmap record the twin read by the same slot.
/// G2.x: the surface fade the walk spends per light (cx_lightfrag's cxSurfFade), w 0 where the twin had none.
void CxGbufFade(uint g2, inout CxGbuf g)
{
    g.surfFade = vec4(CxOctDecode(vec2(ivec2(g2 & 4095u, (g2 >> 12u) & 4095u) - 2048) / 2047.0),
                      float(g2 >> 24u) / 255.0 * CX_GB_FADE_MAX);
}

bool CxGbufRead(uvec4 g0, uvec4 g1, float frameDepth, float slack, out CxGbuf g)
{
    if (!CxGbufReadWalk(g0, g1.w, frameDepth, slack, g)) return false;
    CxGbufWeights(g1, g);
    return true;
}

/// The LIGHT RECORD (GBuffer.TexLight, RGBA32UI): what cx_deferred_cs's walk answered at the pixel -- the point
/// and pointSpec sums before the transfer weights, the record's view depth (negative on a baked receiver) and
/// the share of its baked term the movers took back (the walk's own, plus cx_moverdebt's). A blended fragment
/// lying on that same surface reads it instead of walking (cx_ownlit_light). All zero = no record.
uvec4 CxLightRecPack(vec3 point, vec3 spec, float viewDepth, bool baked, float owe)
{
    return uvec4(packHalf2x16(point.rg), packHalf2x16(vec2(point.b, spec.r)), packHalf2x16(spec.gb),
                 packHalf2x16(vec2(baked ? -viewDepth : viewDepth, owe)));
}

/// The reader: false unless the record sits at <paramref name="viewDepth"/> (CX_GB_RECORD, the G-buffer's own
/// ownership test) and was baked exactly as the reader is -- a baked record's walk skipped the static lights
/// the reader's own lightmap may not carry.
bool CxLightRecRead(uvec4 r, float viewDepth, bool baked, out vec3 point, out vec3 spec, out float owe)
{
    vec2 a = unpackHalf2x16(r.x), b = unpackHalf2x16(r.y), c = unpackHalf2x16(r.z), d = unpackHalf2x16(r.w);
    point = vec3(a, b.x); spec = vec3(b.y, c); owe = d.y;
    return (d.x < 0.0) == baked && abs(abs(d.x) - viewDepth) < CX_GB_RECORD * viewDepth;
}
#endif
