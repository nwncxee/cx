#include "cx_pass.glsl"
layout(std430, binding = 8) readonly buffer CxLightBuf { vec4 uLights[]; };
// THREE words per cluster, two 16-bit counts each, over the list cx_lightbuild lays out as
// [0, liveCand) [.., live) [.., live + refl) [.., coldCand) [.., kept) [.., n): word 0 = n | live, word 1 =
// refl | liveCand, word 2 = coldCand | kept. live leads the cold statics; refl is R4's water-film picks (0 on
// every frame with no film); kept ends what light.relevance can leave lit at an on-screen fragment, and the
// two candidate runs are the only lights that can be a fragment's brightest. Read through the CxCluster*
// accessors, never raw.
layout(std430, binding = 9) readonly buffer CxClusterCount { uint uClCount[]; };
layout(std430, binding = 10) readonly buffer CxClusterIdx { uint uClIdx[]; };
// CasterPass.CubeDynSphere: CX_DYN_SPHERES spheres (xyz, r; r < 0 unused) per cube slot round the movers
// its dyn page holds -- a hot light owes nothing outside their shadow cones
layout(std430, binding = 11) readonly buffer CxDynMovers { vec4 uDynMovers[]; };
const int CX_DYN_SPHERES = $DYNSPH$;
// CX-43: the cluster terms (uGrid, uTile, uZ) and the curve (uFalloff, uAtten, uHot, uReach, uWrap,
// uWrapN, uSss) ride the pass block; cx_pass.glsl says what each lane is.
// Mirrored lights (light.hidden): x = on, y = the roughness ceiling a surface counts as glossy under.
uniform vec2 uLightOcc;
bool CxGlossy(float rough) { return uLightOcc.x > 0.0 && rough < uLightOcc.y; }
// 0 = no local-light shadow lands on this fragment (CX_SLOT_NOSHADOW); the lit stage clears it per record.
float cxRecvShadow = 1.0;
// 0..1 share of local-light shadow contrast applied to diffuse (water scales this with opacity while keeping specular glints shadowed).
float cxDiffShadow = 1.0;
// /alloy viz 51: hot lights this fragment ray-tested (x) and the ones whose ray hit a mover (y)
vec2 cxHotViz = vec2(0.0);
// CX-188 budget (light.fullmodel): this light's LIGHTING LOD -- 1 = the full model, 0 = the engine's own curve
// and nothing else. It scales the three refinements that are shaped by a light you are standing in rather than
// by the fifth lamp down the street: the near-field core (#142), the sphere-sized specular lobe (#139's
// spread) and the subsurface leak (#375). The cluster walk sets it per light from the light's own share of the
// pixel's brightest; every other caller of this library -- the bake, the shadow record, cx_material's film,
// the mover debt -- leaves it 1, which is the pre-LOD body term for term.
float cxLod = 1.0;
/// The entries this fragment's full walk took from its list: what the deferred stage counts onto its period line.
uint cxWalkN = 0u;
/// The full walk's ambient-class lights (tile lights), already inside its result: a caller that lights them as stock
/// does takes them back out of the diffuse and into its ambient term; one that does not (a stage written before the
/// split) draws them through the diffuse, as every light was drawn before.
vec3 cxAmbWalk = vec3(0.0);
// inc_lighting.shd:336-341's per-light surface fade: xyz the GEOMETRIC normal, w fSurfaceFadeModifier (w 0 = off --
// the bake, the fog, every surface with no normal or height map). CxPointLight spends it on the wrapped dot.
vec4 cxSurfFade = vec4(0.0);
float CxSurfFade(vec3 L) { return cxSurfFade.w > 0.0 ? clamp(dot(cxSurfFade.xyz, L) * cxSurfFade.w, 0.0, 1.0) : 1.0; }
// inc_material.shd:283's SURFACE_FADE_POINT_MIN: the fade's floor, where the height says the surface is fully open.
const float CX_SURF_FADE_MIN = 0.1;
// inc_material.shd:312: the fade from the height map's own occlusion (1 = open, SetupOcclusionBase's 1 / 0.1)
float CxSurfFadeOf(float heightAo) { return 1.0 / mix(1.0, CX_SURF_FADE_MIN, heightAo * heightAo); }
// inc_lighting.shd:336: the fade compiles in above quality 1; 0 is cxSurfFade's "none"
float CxSurfFadeFor(int quality, float heightAo)
{
    return quality > 1 ? CxSurfFadeOf(heightAo) : 0.0;
}
#include "cx_surfaceframe.glsl"
// the share of a baked light's highlight the mirror lobes carry, the pages' one lobe the rest: 0 at the ceiling,
// 1 at half of it. A cut there swapped the baked shadow for one cube tap wherever rain crossed the ceiling.
float CxGlossW(float rough) { return uLightOcc.x > 0.0 ? 1.0 - smoothstep(0.5 * uLightOcc.y, uLightOcc.y, rough) : 0.0; }
// linear luminance under which a glossy lobe is not worth the fragment's one mirror tap
const float CX_MIRROR_FLOOR = 0.002;
const uint CX_CLUSTER_CAP = $CAP$u;
const int CX_CAP_MAX = 2;   // #336: the shadow cap's ceiling -- two NAMED candidates, no arrays
// The engine's own sRGB->linear conversion (Ghidra RenderInterface::GetColorSpaceFromSRGB: powf(c,
// 2.2) per channel, identity at 0 and 1). Textures and material colours both arrive non-linear --
// the stock shaders apply the same curve via ApplyColorSpace before lighting them.
// ponytail: unconditional. The engine gates it on GetGlobalShaderParami(0), the gamma pipeline the
// ship config runs and the shipped .shd assume (GAMMA_CORRECTION 1); plumb that param through if a
// legacy-pipeline build ever needs the Alloy path.
vec3 CxLinear(vec3 c) { return pow(max(c, vec3(0.0)), vec3($SRGB$)); }
/// A linear colour back to display space, CxLinear's inverse: what a stage writes into the 8-bit glow layer.
vec3 CxDisplay(vec3 c)
{
    return pow(max(c, vec3(0.0)), vec3(1.0 / $SRGB$));
}
/// A LIGHT's colour to linear, as GetColorSpaceFromSRGB @0x45d850 takes it: a positive channel on the sRGB curve,
/// a zero or negative one unchanged. A negative light (the Darkness spell's) stays negative and subtracts.
vec3 CxLightLinear(vec3 c)
{
    return mix(c, pow(max(c, vec3(0.0)), vec3($SRGB$)), greaterThan(c, vec3(0.0)));
}
/// The light a lit total keeps: never under black. A negative light subtracts from the whole sum it reaches, and
/// stock floors the sum (inc_lighting.shd:612 at a zero scene ambient, then the framebuffer), never one light.
vec3 CxLitFloor(vec3 t)
{
    return max(t, vec3(0.0));
}

// The diffuse N.L every light takes: stock's softened curve (inc_lighting.shd:324-347 at quality 2), which
// already reaches a little past the terminator, over a dot widened by `w` and divided by (1 + w) -- the
// half-Lambert generalisation #143 added for NWN's low-poly, smooth-normal meshes, whose terminator otherwise
// lands mid-facet as a hard crease. The peak stays at 1 whatever `w` is, so only the band moves.
// ponytail: one global wrap for every material. The modern refinement is pre-integrated skin
// (Penner 2011) -- a curvature-driven terminator LUT -- but it is per-material by nature and NWN
// carries no "this part is skin" tag; on armour and stone it reads wrong. Tag materials first.
// inc_config.shd's LIGHT_SOFTENING_VALUE: how far past the terminator the stock softened N.L reaches
const float CX_SOFTEN = 0.25;
// true on a normal-mapped fragment, where stock gates the softened term at the terminator (FRAGMENT_NORMAL)
bool cxFragNormal = false;
// w = 0 is the stock curve exactly: 0.43 at N.L 0.5, 0.056 at the terminator, 0 from -0.25 (from 0 when normal-mapped).
float CxWrap(float ndl, float w)
{
    float t = w <= 0.0 ? ndl : (ndl + w) / (1.0 + w);
    if (!(t > (cxFragNormal ? 0.0 : -CX_SOFTEN))) return 0.0;
    return min(smoothstep(0.0, 2.0, t * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0);
}

#ifdef CX_KIND_LIGHT
/// What the pixel is marked as, cx_gbuf's CX_GB_LAYER_SKIN or _STRAND; 0 = neither. And skin's own three numbers, 0 to 1, which
/// say nothing on a pixel of any other kind: ask CxSkinOn first.
uint cxKind = 0u;
vec3 cxKindOwn = vec3(0.0);
/// The share of the grey soft term (uSss) the walk adds: skin has its own in place of the rest (CxSkinLamps).
float cxLeak = 1.0;
#ifndef CX_SHADOW_SOURCE
/// The lights the walk tapped a cube for and what each answered, distance fade and all; cxWalkAll where it tapped every one.
ivec2 cxWalkSlot = ivec2(-1);
vec2 cxWalkSh = vec2(1.0);
bool cxWalkAll = false;
#endif
#endif

// 1 - the part's own opacity (rot.w), never the texel's: what inc_lighting.shd:305-319 lets through from behind
float cxTransl = 0.0;
// True when the fragment carries a clear-coat or sheen layer (cx_ownlit_light sets it ahead of the walk).
bool cxHasSpecLayer = false;
// The light a transparent surface takes from a light behind it, unshadowed: the surface would shadow itself.
vec3 CxTranslucent(vec3 c, float att, float ndlRaw)
{
    float back = -ndlRaw;
    return c * (att * (back > 0.0 ? back : 0.0) * cxTransl);
}

// The area sun's diffuse on N, through the softened, wrapped dot and the light through a transparent part
// (inc_lighting.shd:426-429); `spec` the light its highlight takes, softened but never wrapped.
vec3 CxSunLight(vec3 N, float vis, float fade, out vec3 spec)
{
    float ndl = dot(N, uAreaDir);
    spec = uAreaDiffuse * (CxWrap(ndl, 0.0) * vis * fade);
    return uAreaDiffuse * (CxWrap(ndl, uWrapN) * vis * fade) + CxTranslucent(uAreaDiffuse, 1.0, ndl);
}

// #132: there is no encode here any more, and no highlight shoulder either. Every Alloy stage
// writes LINEAR into PostChain's own target and the resolve does the one encode for the whole frame
// -- one conversion per screen pixel instead of one per fragment, gated on the engine's own gamma
// parameter, and the only order in which blended compositing is correct. A stage that re-encoded
// here would be encoded twice. The pass stands down to vanilla outright on the frames PostChain
// cannot arm (see PostChain.Begin): a linear Alloy frame with no resolve is wrong by a gamma, and
// there is no display-space variant of these stages left to fall back to.

// Cluster of this fragment: screen tile from gl_FragCoord, depth slice from the interpolated view
// depth (gl_Position.w, which for a perspective projection IS the linear view depth -- no dependence
// on the projection's handedness convention). Must mirror the compute pass's slice mapping exactly.
// gl_FragCoord is WINDOW-relative, so the viewport origin comes out first -- the engine's reflection
// subframes do not all render at (0,0). A VERTEX stage composing this library (#336: particles light
// per vertex) has no gl_FragCoord and defines CX_CLUSTER_XY itself, in tile units, before the lib.
// Only a fragment stage is guaranteed to sit inside its froxel, which is what the build's bounds assume.
#ifndef CX_CLUSTER_XY
#define CX_CLUSTER_XY ((gl_FragCoord.xy - uTile.xy) / uTile.zw)
#define CX_CLUSTER_FRAG
#endif
uint CxClusterN(uint cl) { return min(uClCount[cl * 3u] & 0xffffu, CX_CLUSTER_CAP); }
uint CxClusterLive(uint cl) { return min(uClCount[cl * 3u] >> 16u, CX_CLUSTER_CAP); }
/// light.relevance's floor candidates: [0, CxClusterLiveCand) and [CxClusterLive, CxClusterColdCand).
uint CxClusterLiveCand(uint cl) { return min(uClCount[cl * 3u + 1u] >> 16u, CX_CLUSTER_CAP); }
uint CxClusterColdCand(uint cl) { return min(uClCount[cl * 3u + 2u] & 0xffffu, CX_CLUSTER_CAP); }
/// The light volume's entries, which end the two live runs: x of them end [0, CxClusterLiveCand), y end
/// [CxClusterLiveCand, CxClusterLive). A count the build clamped leaves the rest of them ahead of the run it names.
uvec2 CxClusterVol(uint cl) { uint w = uClCount[cl * 3u + 1u]; return uvec2(w & 0xffu, w >> 8u & 0xffu); }
/// How far this stage walks the whole list: the kept prefix for a fragment of the view the table was built for,
/// every entry for a vertex stage or a pass that reuses another view's table (the planar mirror).
/// Entry <paramref name="k"/> of froxel <paramref name="cl"/>'s list.
uint CxClusterAt(uint cl, uint k) { return uClIdx[cl * CX_CLUSTER_CAP + k]; }
uint CxClusterWalk(uint cl)
{
#ifdef CX_CLUSTER_FRAG
    if (uBounds > 0.5) return min(uClCount[cl * 3u + 2u] >> 16u, CX_CLUSTER_CAP);
#endif
    return CxClusterN(cl);
}
// CX-188: the walk's LIST SOURCE. Every count the walk reads and every index it fetches goes through these,
// so one body serves two sources: a fragment's own froxel from the table above, or the per-tile list the
// deferred compute pass culls for itself (cx_deferred_cs) over the same uLights. A stage that defines
// CX_LIGHT_LIST supplies the seven after this library and gets its own source; every other program leaves it
// undefined and reads the froxel table, term for term as before.
#ifdef CX_LIGHT_LIST
uint CxListN(uint cl);
uint CxListLive(uint cl);
uint CxListLiveCand(uint cl);
uint CxListColdCand(uint cl);
uint CxListWalk(uint cl);
uint CxListIdx(uint cl, uint k);
#else
uint CxListN(uint cl) { return CxClusterN(cl); }
uint CxListLive(uint cl) { return CxClusterLive(cl); }
uint CxListLiveCand(uint cl) { return CxClusterLiveCand(cl); }
uint CxListColdCand(uint cl) { return CxClusterColdCand(cl); }
uint CxListWalk(uint cl) { return CxClusterWalk(cl); }
uint CxListIdx(uint cl, uint k) { return CxClusterAt(cl, k); }
#endif
// CX-188 step 3: the walk's SHADOW SOURCE. A stage that has already evaluated this pixel's shadows once --
// cx_deferred_cs, off the per-pixel visibility record cx_defshadow_cs wrote -- defines CX_SHADOW_SOURCE and
// supplies this; it answers `have` false for a light the record does not hold. The visibility carries the
// BUDGET's own dissolve (cx_shrec's CxShFade: a lane near the budget's edge is already faded toward 1, which
// is what makes membership continuous) and nothing else -- not dfade, which the walk applies itself, so a
// record shared between pixels never carries one pixel's distance fade to another. The budget's fade is a
// function of position, so sharing it across a half-resolution block is the same bargain the visibility
// already is. Undefined -- every forward program -- compiles the per-fragment cap below, term for term.
#ifdef CX_SHADOW_SOURCE
float CxShadowFetch(int slot, out bool have);
/// CX-188 budget: 1 = this pixel has NO usable record, so the walk falls back to one hardware tap per shadowing
/// light -- the pre-budget path, for the slivers the record misses (counted, never silent). 0 = the record IS
/// the pixel's shadow budget and a light it does not hold is lit UNSHADOWED, which is what ends the hardware
/// tap for a pixel's fifth-and-later shadowed light. The source sets it per pixel before the walk.
float cxShMiss = 1.0;
#endif
/// CX-188 budget: how many lights may shadow one pixel, from <c>shadow.perpixel</c> (uShBudget) and capped at
/// <paramref name="ceiling"/>, the walk's own structural limit. 0 on the knob -- and <c>shadow.cap 0</c>, the
/// "every light, one hardware tap" escape -- means no budget, and the caller then reads back the ceiling.
int CxShadowBudget(int ceiling)
{
    return uShBudget > 0.0 ? int(min(uShBudget, float(ceiling))) : ceiling;
}
/// The SCORE every per-pixel shadow budget ranks by -- higher is stronger, and the forward cap, the deferred
/// record and the hot-light cap all order their candidates with this one function: a budget ranked one way and
/// filled another does not hold what it says.
/// <para>The quantity is the light's IRRADIANCE at the pixel -- the engine curve's <paramref name="att"/> times
/// the linear colour's luminance -- and it is deliberately nothing else. It is a function of POSITION alone, so
/// the contour that separates the lights keeping a shadow from the ones that do not is smooth in space and has
/// the scale of a light's falloff. N.L is NOT in it, nor the subsurface leak, nor the relevance weight: a
/// per-pixel SURFACE term would hang that contour off the normal map, and a budget whose membership follows
/// bump detail speckles. (The caller takes the score before <c>relW</c> scales the colour, for the same
/// reason.) The near-field core inside <c>att</c> carries the lighting LOD's weight when <c>light.hot</c> and
/// <c>light.fullmodel</c> are both on, and the record evaluates it with <c>cxLod</c> 1 where the walk does not;
/// the core has compact support inside <c>uHot.y</c> of the range, so the two scores can differ only for a
/// light the pixel is standing inside, which is the one both rank first anyway. That is the whole extent of
/// "one ranking" not being literally one number.</para>
/// <para>With the budget OFF the score is <c>-f2</c>, which orders candidates exactly as the pre-budget cap and
/// record did: negation is exact in IEEE, so `-f2 > -best` and `f2 < best` are the same comparison, ties
/// included. That is what makes every knob's off position bit-identical to the pre-budget frame.</para>
float CxLightRank(float att, vec3 cLin, float f2)
{
    return uShBudget > 0.0 ? att * dot(cLin, vec3(0.2126, 0.7152, 0.0722)) : -f2;
}
/// The score's own "nothing yet", below every value it can take (-f2 reaches -1 at a light's own reach).
const float CX_RANK_NONE = -1e30;
// A walk written against an older library counts into this; the library itself counts nothing, so it stays zero.
#ifdef CX_WALK_STATS
vec3 cxWalkStats = vec3(0.0);
#endif
/// The froxel slice a fragment at linear view depth <paramref name="viewDepth"/> reads.
int CxClusterSlice(float viewDepth)
{
    float k = log(max(viewDepth, uZ.x) / uZ.x) / log(uZ.y / uZ.x);
    return clamp(int(k * float(uGrid.z)), 0, uGrid.z - 1);
}
uint CxCluster(float viewDepth)
{
    vec2 tile = CX_CLUSTER_XY;
    int gx = clamp(int(tile.x), 0, uGrid.x - 1);
    int gy = clamp(int(tile.y), 0, uGrid.y - 1);
    return uint(gx + uGrid.x * (gy + uGrid.y * CxClusterSlice(viewDepth)));
}

// light.brdf (ADR 0026): x = 1 runs the modern material model, 0 the engine's own lobe exactly. A program
// that never uploads it (water, grass, particles) reads 0 and keeps the engine's lobe.
// y = directional ambient strength, z = specular anti-aliasing on, w = 1 drops the grazing rise on legacy materials.
uniform vec4 uMaterial;

#include "cx_lobe.glsl"

#if defined(CX_LIT_MATERIAL) && !defined(CX_GLOW_WRITE)
// ADR 0026: one light's full specular radiance per unit irradiance, from the engine lobe `lobe` -- the
// view-side normalisation, the specular colour and the clear-coat and sheen layers folded in. Defined
// by cx_material.glsl from the fragment's own material; only the lit stage defines CX_LIT_MATERIAL.
vec3 CxLoopSpec(float lobe, vec3 N, vec3 V, vec3 L, float spread);
#define CX_LOOP_SPEC(lobe, N, V, L, spread) CxLoopSpec(lobe, N, V, L, spread)
vec3 CxLoopSpecH(float lobe, vec3 H, float NoH, float NoL, float NoV, float VoH, float fv, float spread);
#define CX_LOOP_SPEC_H(lobe, H, NoH, NoL, NoV, VoH, fv, spread) CxLoopSpecH(lobe, H, NoH, NoL, NoV, VoH, fv, spread)
#else
#define CX_LOOP_SPEC(lobe, N, V, L, spread) vec3(lobe)
#define CX_LOOP_SPEC_H(lobe, H, NoH, NoL, NoV, VoH, fv, spread) vec3(lobe)
#endif

// Karis 2013 ("Real Shading in UE4", the sphere-light normalisation): a light is not a point. It is the
// SPHERE of radius uWrap x uFalloff.y that #139's diffuse wrap already models with the same number, and a
// specular lobe cannot be narrower than the image of the source it reflects. Alpha therefore widens by
// this at distance `dist` -- half the sine of the half-angle the sphere subtends -- and the lobe dims to
// match, so the peak is bounded by the source's real size instead of running to 1/alpha^2.
// <para>This is what made a lamp a hand's breadth off wet ground read as a blinding flare: a water film's
// alpha is 0.02-0.05, whose punctual peak is one to two thousand times the irradiance, and bloom then
// spread it over the screen. It changes dry glossy surfaces near lights too -- their highlights are
// broader, dimmer and bounded -- which is the same physical correction #139 already made to the diffuse
// terminator, and 0 on the wrap knob turns both back off together.</para>
float CxSrcSpread(float dist) { return uWrap <= 0.0 ? 0.0 : uWrap * uFalloff.y * 0.5 / max(dist, 1e-3); }


// CX-188 budget (light.floor): where a light stops being SEEN, as against where its authored radius ends. The
// engine's curve is RANGE-NORMALISED and reaches zero only at f2 = 1, so a lamp whose overbright surplus went
// into a 38 m radius is binned, walked and shadowed across all 38 m. uLightFloor is an ABSOLUTE display-linear
// brightness; this solves the light's own on-screen importance for the f2 at which it falls to that floor:
//     lum * (1 - f2) / (at.x + at.y * f2) = uLightFloor  ->  f2 = (lum - floor * at.x) / (lum + floor * at.y)
// with lum the master gain times the daylight dim times the LINEAR luma of the colour. Linear, not
// CxLightImportance's sRGB luma: that one is only ever read as a ratio, where the curve cancels, and an
// absolute floor has to be in the units the display shows. The near-field core (uHot) has compact support
// inside uHot.y of the range, a fraction of any cut, so it can only raise importance well inside the cut and
// never move it.
// <para>Radius-free by construction: the curve is normalised on the authored R, so the cut is a SHARE of every
// light's own reach and the world radius is R * sqrt(cut). That is also why the cut is carried as a window on
// f2 and the curve keeps the authored R -- shrinking the R the curve divides by would change the falloff's
// SHAPE, which is the look, not the budget.</para>
/// The f2 at which `cLin` (the light's LINEAR colour) drops under <c>light.floor</c>; 1e30 = no cut, which is
/// what a zero floor reads as, so the window below is then exactly the pre-floor one.
float CxReachCut(vec3 cLin)
{
    if (uLightFloor <= 0.0) return 1e30;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float lum = uFalloff.x * uDayDim * dot(cLin, vec3(0.2126, 0.7152, 0.0722));
    return clamp((lum - uLightFloor * at.x) / max(lum + uLightFloor * at.y, 1e-8), 0.0, 1.0);
}

/// Smooth distance fade for light.fardist (uBorderColor.w; 0 = off), measured to the light's effective sphere
/// surface via viewDepth so every stage (fragment, vertex, compute) shares one definition.
float CxLightFarFade(float viewDepth, float radius, float rw)
{
    float lFar = uBorderColor.w;
    if (lFar <= 0.0) return 1.0;
    float rEff = radius * sqrt(clamp(rw, 0.0, 1.0));
    return 1.0 - smoothstep(lFar * 0.75, lFar, max(viewDepth - rEff, 0.0));
}

// light.relevance: how brightly light `li` could reach `worldPos` -- CxPointLight's curve and reach fade
// times the colour's luma, zero at and past the reach. Continuous in position, so a per-fragment cut on
// it has no edge to draw. Ratios only: the global gain and the rim exponent cancel out of them.
float CxLightImportance(uint li, vec3 worldPos)
{
    vec4 pr = uLights[li * 2u];
    vec3 d = pr.xyz - worldPos;
    float f2 = dot(d, d) / max(pr.w * pr.w, 1e-8);
    if (f2 >= 1.0) return 0.0;
    float fade = 1.0 - f2;
    if (uReach > 0.0)
    {
        float r2 = uReach * uReach;
        if (f2 > r2) return 0.0;
        fade *= min((r2 - f2) / (r2 * 0.3), 1.0);
    }
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    return fade / (at.x + at.y * f2) * dot(abs(uLights[li * 2u + 1u].rgb), vec3(0.299, 0.587, 0.114));
}

// #674: one light's colour, attenuation and geometry -- the per-light body, shared by the cluster loop
// below and the bake stage (LightmapBake.BakeFs), so a baked texel and a live one are ONE code path.
// False = out of reach (nothing to add). `c` is the linearised colour, `att` the engine's curve (#140,
// #142) already floored at 0, `f2` the range-normalised distance squared (the cap's ranking term),
// `ndlRaw` the geometric dot and `ndl` the wrapped one (#139 sphere wrap, #143 floor) times the surface fade.
bool CxPointLight(vec4 pr, vec3 c0, vec3 worldPos, vec3 N,
                  out vec3 c, out vec3 L, out float att, out float f2, out float ndlRaw, out float ndl)
{
    c = vec3(0.0); L = vec3(0.0); att = 0.0; f2 = 0.0; ndlRaw = 0.0; ndl = 0.0;
    // pr.w is GetLightAdjustedRadius: the engine's own R, overbright surplus already spent
    // on it. Squared here because the engine's own cull is the same test on the same value
    // (SetLightGL @0x4c1007 uploads exactly R*R as lightQuadraticAtten).
    float rr = pr.w * pr.w;
    vec3 d = pr.xyz - worldPos;
    float dd = dot(d, d);
    if (dd > rr) return false;
    // The walk already divided an overbright colour down by its max channel (spending the
    // surplus on radius, as GetLightAdjustedColor does), so every channel is <= 1 here. Signed: a
    // negative light's colour subtracts, and every cut below reads its magnitude.
    c = CxLightLinear(c0);
    // #140: the ENGINE's curve, range-normalised -- inc_lighting.shd's ComputePointLightSource
    // at GAMMA_CORRECTION == 1, verbatim. The authored range IS the shape here, which is the
    // whole reason a dim cave glow and a torch can share one formula: the glow's R is small and
    // its colour dim, the torch's R is large (its overbright surplus went there), and neither
    // needs a global gain to rescue it. The rim fade reaches exactly 0 at f2 = 1, so no separate
    // cutoff window is needed and a light still cannot pop against its own cull sphere.
    f2 = dd / rr;
    float fade = 1.0 - f2;
    // The walk's WINDOW on f2, whichever is tighter: light.binreach's share of every light's authored radius,
    // and light.floor's own per-light perceptual cut (CxReachCut). Both fade to exactly 0 at their edge over
    // the last 30% of the window, so neither can draw a ring -- the one mechanism, now with a per-light source
    // for the number. 1e30 from both (binreach 0 with reachfade off, floor 0) is the pre-window curve, term for
    // term: the floor's window is its own knob's, not /light reachfade's.
    float rw = min(uReach > 0.0 ? uReach * uReach : 1e30, CxReachCut(abs(c)));
    // a light whose own brightness is already under the floor has NO reach: out before the fade divides by it
    // (rw and f2 are both 0 at the light's own centre, and 0/0 is a NaN that would poison the whole pixel)
    if (rw <= 0.0) return false;
    if (rw < 1e29)
    {
        if (f2 > rw) return false;
        fade *= min((rw - f2) / (rw * 0.3), 1.0);   // to zero over the last 30% of the window (in f2)
    }
    // Uniform-valued branch, so it is coherent across the whole draw and free -- and at the
    // shipped 1.0 the pow is not merely cheap but exactly skipped, which is what makes "vanilla"
    // bit-exact rather than approximately right.
    if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    att = uFalloff.x * fade / (at.x + at.y * f2);
    // #142: the near-field core -- a compact-support bump reaching uHot.y of the range and
    // exactly nothing past it, so the body above owns the whole tail and the gain that was
    // calibrated against vanilla cannot drift. Peak is uHot.x / at.x, so gain + hot = 1 puts
    // the very centre at the engine's own peak.
    if (uHot.x > 0.0)
    {
        float t = max(1.0 - f2 / (uHot.y * uHot.y), 0.0);
        att += cxLod * uHot.x * fade * t * t / at.x;   // light.fullmodel: a faint light keeps the tail, not the core
    }
    att = max(att, 0.0);
    float invD = inversesqrt(max(dd, 1e-8));
    L = d * invD;
    ndlRaw = dot(N, L);
    // #139: the light is a SPHERE of radius uFalloff.y -- the same radius the attenuation
    // plateau above already models it with -- not a point. `s` is the sine of the half-angle it
    // subtends here, and wrapping N.L by it softens the terminator by exactly the amount the
    // source's own size would. The (1 + s) divide is what keeps this a redistribution rather
    // than free energy. Far away s -> 0 and the whole expression IS max(dot(N, L), 0.0) again,
    // so placed lights read exactly as they did; only a light held at arm's length differs --
    // which is the case where a punctual terminator cuts a low-poly facet in half.
    float s = uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0);
    // max, not sum: at arm's length the sphere term is already at full strength and adding the
    // #143 floor on top of it would wrap past the point of looking lit at all.
    // the fade rides the lit term alone: stock's subsurface leak (ndlRaw) and the ambient class never take it
    ndl = CxWrap(ndlRaw, max(s, uWrapN)) * CxSurfFade(L);
    return true;
}
// light.bounce: the ground under a surface the lightmap does not hold sends back a share of the light that reaches it.
// The ground is taken as a level plane as brightly lit as the surface itself, so a face turned down sees all of it, an
// upright one half and one turned up none. 0 where it is off, and on a floor, whose walk then pays nothing for it.
float CxGroundShare(vec3 N, bool on) { float g = on ? uBounce * (0.5 - 0.5 * N.z) : 0.0; return g > 0.01 ? g : 0.0; }
// The unshadowed diffuse of one light: the wrapped Lambert term plus the stock subsurface leak.
vec3 CxPointDiffuse(vec3 c, float att, float ndlRaw, float ndl)
{
    // the leak is the second of light.fullmodel's three refinements (cxLod; 1 everywhere but the walk's tail)
#ifdef CX_KIND_LIGHT
    return c * (att * ndl) + c * (att * max(ndlRaw + uSss.x, 0.0) * uSss.y * cxLod) * cxLeak;
#else
    return c * (att * ndl) + c * (att * max(ndlRaw + uSss.x, 0.0) * uSss.y * cxLod);
#endif
}

// #674: a static light's record carries its cube slot PLUS this when it is in the lightmap pages
// (AlloyLights.LightStatic), and CX-56 its bake-set index PLUS ONE times CX_LIGHT_SET above that
// (AlloyLights.LightSetStride; 0 = no entry). Decode: w >= 128 is static, set = (w - 128) / 512 - 1,
// slot = w - 256 - 512 * (set + 1).
const float CX_LIGHT_STATIC = 256.0;
const int CX_LIGHT_SET = 512;
/// Is this record a static light (in the lightmap pages)? The one test of the encoding above.
bool CxLightIsStatic(int w)
{
    return w >= 128;
}
int CxLightSet(int w) { return CxLightIsStatic(w) ? (w - 128) / CX_LIGHT_SET - 1 : -1; }
int CxLightSlot(int w) { return CxLightIsStatic(w) ? w - 256 - CX_LIGHT_SET * (CxLightSet(w) + 1) : w; }
#if !defined(CX_LIGHT_LITE) && !defined(CX_GLOW_WRITE)
// How much of the ground a surface looks down on does the lamp reach? Four points round one a step out from it, against
// the still cube alone: the figure's own shadow is not what keeps a room dark, and one point's answer would draw the
// edge of a pillar's shadow across a back that faces away from it.
float CxBounceSeen(int slot, vec3 worldPos, vec3 N)
{
    if (slot < 0) return 1.0;
    vec3 p = worldPos + vec3(N.xy * 0.4, 0.0);
    return 0.25 * (CxLocalShadowHardStatic(slot, p + vec3(0.6, 0.2, 0.0), N, 0.0, 1.0)
                 + CxLocalShadowHardStatic(slot, p + vec3(-0.2, 0.6, 0.0), N, 0.0, 1.0)
                 + CxLocalShadowHardStatic(slot, p + vec3(-0.6, -0.2, 0.0), N, 0.0, 1.0)
                 + CxLocalShadowHardStatic(slot, p + vec3(0.2, -0.6, 0.0), N, 0.0, 1.0));
}
#endif
/// light.bounce: what the lamps' light on the ground sends back up, `share` of it (CxGroundShare). A walk of its own over
/// the surface's list, so that the walks that light it carry nothing for it and a frame without it pays one branch. The
/// two brightest lamps that own a shadow cube get the taps their walls take; the others with one count as behind a wall,
/// or a corridor's torches would light a back through it.
vec3 CxLampBounce(float share, vec3 worldPos, vec3 N, float viewDepth, float dfade)
{
    uint cl = CxCluster(viewDepth), n = CxListWalk(cl);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    vec3 open = vec3(0.0), rest = vec3(0.0), a = vec3(0.0), b = vec3(0.0);
    float la = 0.0, lb = 0.0, lc = 0.0;
    int sa = -1, sb = -1;
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u], cs = uLights[li * 2u + 1u];
        int slot = CxLightSlot(int(cs.w));
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d), f2 = dd / max(pr.w * pr.w, 1e-8);
        if (slot == -2 || f2 >= 1.0) continue;   // an ambient-class light is on every side as it is
        vec3 e = CxLightLinear(cs.rgb);
        float rw = min(uReach > 0.0 ? uReach * uReach : 1e30, CxReachCut(abs(e)));
        if (rw <= 0.0 || f2 > rw) continue;
        float fade = (1.0 - f2) * (rw < 1e29 ? min((rw - f2) / (rw * 0.3), 1.0) : 1.0);
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        if (uBorderColor.w > 0.0) fade *= CxLightFarFade(viewDepth, pr.w, min(rw, 1.0));
        // How squarely it lights the ground, which a figure's surfaces stand about a metre over: a lamp post almost fully,
        // a fire on the floor a few steps away hardly at all (and not nothing: the ground next to it is lit well)
        float ground = clamp((d.z + 0.9) * inversesqrt(max(dd, 1e-4)), 0.2, 1.0);
        e *= uFalloff.x * fade * ground / (at.x + at.y * f2);
        if (slot < 0) { open += e; continue; }
        float l = dot(e, vec3(0.2126, 0.7152, 0.0722));
        if (l > la) { rest += b; lc = lb; b = a; lb = la; sb = sa; a = e; la = l; sa = slot; }
        else if (l > lb) { rest += b; lc = lb; b = e; lb = l; sb = slot; }
        else { rest += e; lc = max(lc, l); }
    }
#if !defined(CX_LIGHT_LITE) && !defined(CX_GLOW_WRITE)
    // Behind a wall a lamp still counts at shadow.floor, the share of it that the walk and the bake let arrive there. The
    // second lamp's own answer fades in over the third's strength, so that no edge shows where the two change places.
    if (dfade > 0.0)
    {
        float own = clamp((lb - lc) * 4.0 / max(lb, 1e-8), 0.0, 1.0);
        a *= mix(1.0, mix(uLocalFloor, 1.0, CxBounceSeen(sa, worldPos, N)), dfade);
        b *= mix(1.0, mix(uLocalFloor, 1.0, own > 0.0 ? own * CxBounceSeen(sb, worldPos, N) : 0.0), dfade);
        rest *= mix(1.0, uLocalFloor, dfade);
    }
#endif
    return (open + a + b + rest) * share;
}
// CX-56: which of the surface's four mover shares is this light's -- its place in the record's pick, 4 = none.
int CxPickChan(int set, vec4 pick)
{
    if (set < 0) return 4;
    float f = float(set);
    return pick.x == f ? 0 : pick.y == f ? 1 : pick.z == f ? 2 : pick.w == f ? 3 : 4;
}
// CX-56: what a baked receiver owes a hot static light's movers. With a channel the bake's own answer --
// the share of the texel a mover in this light's path takes back (lmSub.y, a fraction); with none (not one
// of the four the surface's pick holds) the live estimate (lmSub.x, luminance). `soft` false = one tap per map.
#ifndef CX_GLOW_WRITE
void CxMoverOwe(int slot, int ch, float lum, float ndlRaw, bool soft, vec3 worldPos, vec3 N, float dfade,
                vec4 lmMover, float lmTexel, inout vec3 lmSub)
{
    if (slot < 0) return;
    if (ch < 4) lmSub.y += lmMover[ch] * dfade * uLocalFade[slot] * (1.0 - CxMoverVisQ(slot, worldPos, N, ndlRaw, soft));
    else if (lum > 0.0) lmSub.x += lum * dfade * (1.0 - CxLocalDynShadowQ(slot, worldPos, N, ndlRaw, soft, lmTexel));
}
#endif
// #674: lightmap.movers -- 1 = a HOT static light (a mover under it this frame) takes its mover's
// shadow back out of the baked term; 0 = baked receivers skip static lights outright; 2 = hot lights run the ray test
// and stop there (lightmap.movertaps 0, a diagnostic). Unset reads
// 0, the off position, which is what a stale content override degrades to.
uniform int uLmMovers;
// A stage that defines CX_NO_HOT has the whole HOT branch compiled OUT of the walk below --
// no 16-sphere ray test, no dyn-page taps for a static light on a baked receiver, no hot tap cap, and `lmSub`
// comes back zero. A hot static light then behaves exactly as a cold one here, and the debt it owes is taken
// in screen space instead (cx_moverdebt). The DEFERRED stage defines it; the forward loop does not, so the
// A/B keeps today's path for the captures, the transparents and every /alloy viz mode.

#ifdef CX_LIGHT_LITE
/// CX-188 step 5: the walk the FORWARD consumers get -- grass cards and blades, water, particles, weather.
/// Same signature and same per-light arithmetic as the full walk below; what it leaves out is everything that
/// exists for a BAKED opaque receiver, which now goes deferred (ADR 0029).
/// <para>Two surface terms stay with the full walk too: the ambient class is not reported in cxAmbWalk, so a tile
/// light lights grass, water and particles through their diffuse, and no light comes through from behind. None of
/// these stages has a material ambient colour or a part opacity of its own to spend them on.</para>
/// <para>Unreachable here, so not compiled: every one of these calls arrives through CxClusteredLight or
/// CxClusteredDiffuse, whose `baked` is 0, so `inPages` is false and with it the hot-light branch, its
/// 16-sphere mover ray test, the CxMoverOwe debt and the mirror walk of baked statics -- `lmSub` is 0 by
/// construction. The glossy mirror CANDIDATE goes too: none of these programs uploads uLightOcc, so it reads
/// (0, 0) and CxGlossy is already false at every one of them, light.hidden or not.</para>
/// <para>The shadow is ONE hardware tap per shadowing light -- no blocker search, no Vogel disc, no
/// two-candidate cap to rank them with. That is the full walk's own `shadow.cap 0` path, which the lightbench
/// measured cheaper than two PCSS candidates, and it shadows EVERY light rather than the cap's strongest two,
/// so an evicted light here is shadowed where the full walk drew it lit. /shadow cubedist, /shadow floor, the
/// per-slot fade, light.relevance and the program's own uLocalCubes (/particles shadows 0, the grass shadow
/// knob) all still apply, term for term.</para>
/// <para>CX-188 budget: <c>shadow.perpixel</c> does NOT reach this walk. What makes the budget invisible on the
/// deferred path is the record dissolving its own edge (cx_shrec's CxShFade), and that needs the best score
/// that did NOT fit -- which means ranking every candidate before any of them is tapped, i.e. named candidate
/// slots, the registers step 5 exists to take back from these nine programs. A budget here without the
/// dissolve would be the hard shadow boundary the dissolve exists to prevent. The receivers are grass, water,
/// particles and raindrops, whose shadow is already the cheapest the pipeline has, and the measured cost the
/// budget was for was the DEFERRED opaque walk's taps, not these.</para>
vec3 CxClusteredLightLm(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                        float rough, float specularity, float baked, float lmTexel, vec4 lmMover, vec4 lmPick, out vec3 spec, out vec3 lmSub)
{
    spec = vec3(0.0); lmSub = vec3(0.0);
    uint cl = CxCluster(viewDepth);
    uint n = CxListWalk(cl);
    if (n == 0u) return vec3(0.0);
    vec3 acc = vec3(0.0);
    float NoV = clamp(dot(N, V), 1e-4, 1.0);
    // shadow.cubedist, as above: a far fragment pays no cube fetch at all, the last quarter fades the cut out
    float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
    bool farSh = dfade <= 0.0;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    float rMax2 = rMax * rMax;
    float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
    float hotY2 = uHot.y * uHot.y;
    bool rel = uRelevance.x > 0.0 || uFullModel > 0.0;
    float relMax = 0.0;
    if (rel)
    {
#ifdef CX_CLUSTER_FRAG
        if (uBounds > 0.5)
        {
            for (uint k = 0u, e = CxListLiveCand(cl); k < e; k++) relMax = max(relMax, CxLightImportance(CxListIdx(cl, k), worldPos));
            for (uint k = CxListLive(cl), e = CxListColdCand(cl); k < e; k++) relMax = max(relMax, CxLightImportance(CxListIdx(cl, k), worldPos));
        }
        else
#endif
        for (uint k = 0u, nAll = CxListN(cl); k < nAll; k++) relMax = max(relMax, CxLightImportance(CxListIdx(cl, k), worldPos));
    }
    float invRelMax = rel ? 1.0 / max(relMax, 1e-8) : 0.0;
    int capN = !farSh && uLocalCubes > 0 ? (uLocalSoft.w > 0.0 ? min(int(uLocalSoft.w), CxShadowBudget(CX_CAP_MAX)) : CxShadowBudget(CX_CAP_MAX)) : 0;
    float aLum = CX_RANK_NONE, bLum = CX_RANK_NONE;
    int aSlot = -1, bSlot = -1;
    float aNdl = 0.0, bNdl = 0.0;
    vec3 aLit = vec3(0.0), aSpc = vec3(0.0), bLit = vec3(0.0), bSpc = vec3(0.0);
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u];
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float rr = pr.w * pr.w;
        if (rr <= 0.0 || dd > rr * rMax2) continue;
        vec4 cs = uLights[li * 2u + 1u];
        float f2 = dd / rr;
        float rFade = 1.0 - f2;
        float relW = 1.0;
        cxLod = 1.0;
        if (rel)
        {
            float impFade = uReach > 0.0 ? rFade * clamp((r2 - f2) / (r2 * 0.3), 0.0, 1.0) : rFade;
            float share = (impFade / (at.x + at.y * f2) * dot(abs(cs.rgb), vec3(0.299, 0.587, 0.114))) * invRelMax;
            if (uRelevance.x > 0.0)
            {
                relW = smoothstep(uRelevance.x, uRelevance.y, share);
                if (relW <= 0.0) continue;
            }
            if (uFullModel > 0.0) cxLod = smoothstep(uFullModel * 0.5, uFullModel, share);
        }
        vec3 cLin = CxLightLinear(cs.rgb);
        float rw = min(r2, CxReachCut(abs(cLin)));
        if (rw <= 0.0 || (rw < 1e29 && f2 > rw)) continue;
        if (uBorderColor.w > 0.0)
        {
            float farW = CxLightFarFade(viewDepth, pr.w, rw);
            if (farW <= 0.0) continue;
            cLin *= farW;
        }
        int slot = CxLightSlot(int(cs.w));
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        float ndlCut = cxFragNormal ? 0.0 : -CX_SOFTEN;
        if (tWrap <= ndlCut && slot != -2) continue;
        float fade = rw < 1e29 ? rFade * clamp((rw - f2) / (rw * 0.3), 0.0, 1.0) : rFade;
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        float att = uFalloff.x * fade / (at.x + at.y * f2);
        if (uHot.x > 0.0)
        {
            float t = max(1.0 - f2 / hotY2, 0.0);
            att += cxLod * uHot.x * fade * t * t / at.x;
        }
        att = max(att, 0.0);
        vec3 c = cLin * relW;
        if (slot == -2) { acc += c * att; continue; }   // the ambient class: c*att, no N.L, no shadow (vanilla)
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0) * CxSurfFade(L);
        if (ndl <= 0.0) continue;
        vec3 dif = c * (att * ndl);
        float spread = CxSrcSpread(dd * invD) * cxLod;
        vec3 H = normalize(V + L);
        float NoH = clamp(dot(N, H), 0.0, 1.0);
        float VoH = clamp(dot(H, V), 0.0, 1.0);
        float fv = CxFresnel(VoH);
        float NoL = clamp(ndlRaw, 0.0, 1.0);
        float lobe = CxSpecLobeH(NoH, NoL, fv, rough, specularity, spread);
        vec3 spc = dif * CX_LOOP_SPEC_H(lobe, H, NoH, NoL, NoV, VoH, fv, spread);
        vec3 unsh = CxPointDiffuse(c, att, ndlRaw, ndl);
        float lum = dot(abs(cLin), vec3(0.2126, 0.7152, 0.0722));
        if (slot < 0 || capN <= 0 || att * relW * lum < 0.002) { acc += unsh; spec += spc; continue; }
        float rank = CxLightRank(att, cLin, f2);
        if (rank > aLum)
        {
            if (capN >= 2) { if (bSlot >= 0) { acc += bLit; spec += bSpc; }
                             bLum = aLum; bSlot = aSlot; bNdl = aNdl; bLit = aLit; bSpc = aSpc; }
            else if (aSlot >= 0) { acc += aLit; spec += aSpc; }
            aLum = rank; aSlot = slot; aNdl = ndlRaw; aLit = unsh; aSpc = spc;
        }
        else if (capN >= 2 && rank > bLum)
        {
            if (bSlot >= 0) { acc += bLit; spec += bSpc; }
            bLum = rank; bSlot = slot; bNdl = ndlRaw; bLit = unsh; bSpc = spc;
        }
        else { acc += unsh; spec += spc; }
    }
    if (aSlot >= 0)
    {
        float sh = mix(1.0, CxLocalShadowQ(aSlot, worldPos, N, aNdl, onMover, viewDepth, false), dfade);
        acc += aLit * mix(uLocalFloor, 1.0, mix(1.0, sh, cxDiffShadow));
        spec += aSpc * sh;
    }
    if (bSlot >= 0)
    {
        float sh = mix(1.0, CxLocalShadowQ(bSlot, worldPos, N, bNdl, onMover, viewDepth, false), dfade);
        acc += bLit * mix(uLocalFloor, 1.0, mix(1.0, sh, cxDiffShadow));
        spec += bSpc * sh;
    }
    cxLod = 1.0;   // the walk's last light must not shade a later caller of the shared body (cx_material's film)
    spec *= uDayDim;
    return acc * uDayDim;
}
#elif defined(CX_GLOW_WRITE)
// Ultra-lean diffuse-only forward walk for additive glow draws (Id.LitGlow): single pass over the cluster list
// with no relMax pre-walk, no cube-shadow taps, and no specular lobes. Range and facing tests run ahead of the
// per-light gamma decode so out-of-reach or back-facing lights skip pow() altogether.
vec3 CxClusteredLightLm(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                        float rough, float specularity, float baked, float lmTexel, vec4 lmMover, vec4 lmPick, out vec3 spec, out vec3 lmSub)
{
    spec = vec3(0.0); lmSub = vec3(0.0);
    uint cl = CxCluster(viewDepth);
    uint n = baked > 0.5 ? CxListLive(cl) : CxListWalk(cl);
    cxWalkN = n;
    cxAmbWalk = vec3(0.0);
    if (n == 0u) return vec3(0.0);
    vec3 acc = vec3(0.0);
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    float rMax2 = rMax * rMax;
    float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
    float hotY2 = uHot.y * uHot.y;
    float ndlCut = cxFragNormal ? 0.0 : -CX_SOFTEN;
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u];
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float rr = pr.w * pr.w;
        if (rr <= 0.0 || dd > rr * rMax2) continue;
        vec4 cs = uLights[li * 2u + 1u];
        int w = int(cs.w);
        if (baked > 0.5 && CxLightIsStatic(w)) continue;
        int slot = CxLightSlot(w);
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        if (tWrap <= ndlCut && cxTransl <= 0.0 && slot != -2) continue;
        float f2 = dd / rr;
        vec3 cLin = CxLightLinear(cs.rgb);
        float rw = min(r2, CxReachCut(abs(cLin)));
        if (rw <= 0.0 || (rw < 1e29 && f2 > rw)) continue;
        if (uBorderColor.w > 0.0)
        {
            float farW = CxLightFarFade(viewDepth, pr.w, rw);
            if (farW <= 0.0) continue;
            cLin *= farW;
        }
        float rFade = 1.0 - f2;
        float fade = rw < 1e29 ? rFade * clamp((rw - f2) / (rw * 0.3), 0.0, 1.0) : rFade;
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        float att = uFalloff.x * fade / (at.x + at.y * f2);
        if (uHot.x > 0.0)
        {
            float t = max(1.0 - f2 / hotY2, 0.0);
            att += uHot.x * fade * t * t / at.x;
        }
        att = max(att, 0.0);
        if (slot == -2) { acc += cLin * att; cxAmbWalk += cLin * att; continue; }
        acc += CxTranslucent(cLin, att, ndlRaw);
        if (tWrap <= ndlCut) continue;
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0);
        if (ndl <= 0.0) continue;
        acc += CxPointDiffuse(cLin, att, ndlRaw, ndl);
    }
    cxAmbWalk *= uDayDim;
    return acc * uDayDim;
}
#elif defined(CX_BLENDED_LIT)
// The baked ambient-class tile lights (cx_lightvol_c), read as cx_deferred_cs reads them: LINEAR colour x attenuation on
// a world-space grid. Their records sit at and past uLightVolLive in the light order, and the froxel table still
// names them, so the walk below steps over each one and takes their sum from here in one tap. The lit stage's head
// declares uLightVol and its two terms: the compute stages that compose this library bind a volume of their own.

/// The baked ambient-class light at <paramref name="p"/>, daylight dim applied; zero outside the grid or with no volume.
vec3 CxLightVolume(vec3 p)
{
    if (uLightVolMap.w <= 0.0) return vec3(0.0);
    vec3 at = (p - uLightVolMap.xyz) * uLightVolMap.w / vec3(textureSize(uLightVol, 0));
    if (any(lessThan(at, vec3(0.0))) || any(greaterThan(at, vec3(1.0)))) return vec3(0.0);
    return textureLod(uLightVol, at, 0.0).rgb * uDayDim;
}

// Lean forward walk for blended/OIT surfaces: keeps baked static-light skipping, ambient-class separation
// (cxAmbWalk), backlit translucency, and 1-slot ranked cube shadow tap while dropping the relMax pre-walk,
// culling out-of-range/back-facing lights before gamma decode, and skipping per-light specular on bare matte
// surfaces (such as soft-alpha foliage). The tile lights the volume holds are read from it, as the deferred walk
// reads them for the solid texels of the same part: every overlapping see-through layer would otherwise add each one again.
vec3 CxClusteredLightLm(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                        float rough, float specularity, float baked, float lmTexel, vec4 lmMover, vec4 lmPick, out vec3 spec, out vec3 lmSub)
{
    spec = vec3(0.0); lmSub = vec3(0.0);
    uint cl = CxCluster(viewDepth);
    uint n = baked > 0.5 ? CxListLive(cl) : CxListWalk(cl);
    cxWalkN = n;
    // ambient class, so it joins both sums; already dimmed, so it stays out of the uDayDim multiply at the end
    vec3 vol = CxLightVolume(worldPos);
    cxAmbWalk = vol;
    if (n == 0u) return vol;
    cxAmbWalk = vec3(0.0);
    uint volLive = uLightVolMap.w > 0.0 ? uint(max(uLightVolLive, 0)) : 0xffffffffu;
    // the build gathers the volume's entries at the end of each live run: step over both runs whole. The test on
    // each index below stays, for an entry past a clamped count and a table built for another light order.
    uint volTo0 = CxClusterLiveCand(cl), volTo1 = CxClusterLive(cl);
    uvec2 volRun = uLightVolMap.w > 0.0 ? min(CxClusterVol(cl), uvec2(volTo0, volTo1 - volTo0)) : uvec2(0u);
    uint volAt0 = volTo0 - volRun.x, volAt1 = volTo1 - volRun.y;
    vec3 acc = vec3(0.0);
    float NoV = clamp(dot(N, V), 1e-4, 1.0);
    float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
    bool farSh = dfade <= 0.0;
    vec2 at = uAtten.x > 0.0 ? uAtten : vec2(1.0, 1.0);
    float rMax = uReach > 0.0 ? min(uReach, 1.0) : 1.0;
    float rMax2 = rMax * rMax;
    float r2 = uReach > 0.0 ? uReach * uReach : 1e30;
    float hotY2 = uHot.y * uHot.y;
    float ndlCut = cxFragNormal ? 0.0 : -CX_SOFTEN;
    // Bare un-authored matte blended surfaces (spec = CX_SPEC_MIN 0.04, rough = CX_ROUGH_MAX 0.55, no Fresnel/coat/sheen)
    // contribute < 1% specular on average; skip per-light GGX/Fresnel math for them while keeping full lobes on
    // authored, env-mapped, wet, or physical blended materials.
    bool wantSpec = cxModern > 0.5 || cxFresnel > 0.0 || cxHasSpecLayer
                 || specularity > 0.041 || rough < 0.549;
    int capN = !farSh && uLocalCubes > 0 ? (uLocalSoft.w > 0.0 ? min(int(uLocalSoft.w), CxShadowBudget(1)) : CxShadowBudget(1)) : 0;
    float aLum = CX_RANK_NONE;
    int aSlot = -1;
    float aNdl = 0.0;
    vec3 aLit = vec3(0.0), aSpc = vec3(0.0);
    for (uint k = 0u; k < n; k++)
    {
        if (k == volAt0) k = volTo0;
        if (k == volAt1) k = volTo1;
        if (k >= n) break;
        uint li = CxListIdx(cl, k);
        if (li >= volLive) continue;
        vec4 pr = uLights[li * 2u];
        vec3 d = pr.xyz - worldPos;
        float dd = dot(d, d);
        float rr = pr.w * pr.w;
        if (rr <= 0.0 || dd > rr * rMax2) continue;
        vec4 cs = uLights[li * 2u + 1u];
        int w = int(cs.w);
        if (baked > 0.5 && CxLightIsStatic(w)) continue;
        int slot = CxLightSlot(w);
        float invD = inversesqrt(max(dd, 1e-8));
        vec3 L = d * invD;
        float ndlRaw = dot(N, L);
        float wWrap = max(uWrap <= 0.0 ? 0.0 : clamp(uWrap * uFalloff.y * invD, 0.0, 1.0), uWrapN);
        float tWrap = wWrap <= 0.0 ? ndlRaw : (ndlRaw + wWrap) / (1.0 + wWrap);
        if (tWrap <= ndlCut && cxTransl <= 0.0 && slot != -2) continue;
        float f2 = dd / rr;
        vec3 cLin = CxLightLinear(cs.rgb);
        float rw = min(r2, CxReachCut(abs(cLin)));
        if (rw <= 0.0 || (rw < 1e29 && f2 > rw)) continue;
        if (uBorderColor.w > 0.0)
        {
            float farW = CxLightFarFade(viewDepth, pr.w, rw);
            if (farW <= 0.0) continue;
            cLin *= farW;
        }
        float rFade = 1.0 - f2;
        float fade = rw < 1e29 ? rFade * clamp((rw - f2) / (rw * 0.3), 0.0, 1.0) : rFade;
        if (uFalloff.z != 1.0) fade = pow(max(fade, 0.0), uFalloff.z);
        float att = uFalloff.x * fade / (at.x + at.y * f2);
        if (uHot.x > 0.0)
        {
            float t = max(1.0 - f2 / hotY2, 0.0);
            att += uHot.x * fade * t * t / at.x;
        }
        att = max(att, 0.0);
        if (slot == -2) { acc += cLin * att; cxAmbWalk += cLin * att; continue; }
        acc += CxTranslucent(cLin, att, ndlRaw);
        if (tWrap <= ndlCut) continue;
        float ndl = min(smoothstep(0.0, 2.0, tWrap * (1.0 / (1.0 + CX_SOFTEN)) + CX_SOFTEN / (1.0 + CX_SOFTEN)) * 2.0, 1.0) * CxSurfFade(L);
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
            spc = dif * CX_LOOP_SPEC_H(lobe, H, NoH, NoL, NoV, VoH, fv, spread);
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
        float sh = mix(1.0, CxLocalShadowQ(aSlot, worldPos, N, aNdl, onMover, viewDepth, false), dfade);
        acc += aLit * mix(uLocalFloor, 1.0, sh); spec += aSpc * sh;
#ifdef CX_KIND_LIGHT
        cxWalkSlot.x = aSlot; cxWalkSh.x = sh;
#endif
    }
    // a creature that fades is rigid parts as well as skin, so onMover would light its head and not its back
    float gnd = CxGroundShare(N, baked < 0.5);
    if (gnd > 0.0) acc += CxLampBounce(gnd, worldPos, N, viewDepth, dfade);
    spec *= uDayDim;
    cxAmbWalk = cxAmbWalk * uDayDim + vol;
    return acc * uDayDim + vol;
}
#else
// Diffuse AND specular contribution of every light binned into this fragment's cluster, in ONE walk:
// both terms want the same per-light colour, attenuation, N.L and cube-shadow fetch, and running the
// cluster twice would pay for all four again. World space throughout: the Alloy pass has world
// positions and normals in hand, so there is no eye-space round trip.
// #674: `baked` > 0.5 = this fragment reads its static light from the lightmap pages, so every static
// light is skipped here -- except a HOT one under lightmap.movers, whose mover shadow (the dyn page
// alone, never the static half: the bake already holds that) accumulates into `lmSub` as the part of the
// baked term to take back: y a fraction of it (CX-56, the light's mover channel `lmMover`), x a luminance
// (a light with no channel: the live estimate, see CxMoverOwe).
vec3 CxClusteredLightLm(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                        float rough, float specularity, float baked, float lmTexel, vec4 lmMover, vec4 lmPick, out vec3 spec, out vec3 lmSub)
{
    spec = vec3(0.0); lmSub = vec3(0.0);
    uint cl = CxCluster(viewDepth);
    bool glossy = CxGlossy(rough);
    float glossW = CxGlossW(rough);
    // a baked receiver with no mirror to take skips every cold static outright -- they trail the list
    uint n = baked > 0.5 && !glossy ? CxListLive(cl) : CxListWalk(cl);
    cxWalkN = n;
    cxAmbWalk = vec3(0.0);
    if (n == 0u) return vec3(0.0);
    vec3 acc = vec3(0.0);
    // #336: /shadow cap -- the cube taps a fragment may pay, chosen PER FRAGMENT by its CONTRIBUTION there
    // (CxLightRank, the unshadowed diffuse's luminance): the capN lights lighting this fragment most strongly
    // get a cube fetch, the rest draw unshadowed. Per fragment, never per froxel -- a per-froxel choice put the
    // seam on the cluster grid, squares glued to the screen wherever four cube lights overlapped. The
    // candidates are kept sorted; an evicted one is added unshadowed.
    // EXPERIMENT: the candidates used to be five local arrays indexed by a runtime variable in a
    // while loop -- what a shader compiler spills to scratch memory. Two named slots, A the strongest.
    // CX-188 budget: this walk's TWO named slots are its structural ceiling, so shadow.perpixel can only ever
    // tighten the cap here -- the deferred record is where a budget of four lives.
    int capN = min(int(min(uLocalSoft.w, float(CX_CAP_MAX))), CxShadowBudget(CX_CAP_MAX));
#if defined(CX_KIND_LIGHT) && !defined(CX_SHADOW_SOURCE)
    cxWalkAll = capN <= 0;
#endif
    // shadow.cubedist: a far fragment pays no cube fetch at all (the old pipeline's distance cut), the
    // last quarter fades so the cut has no edge; uLocalPcss.w = 0 is every fragment
    float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
    bool farSh = dfade <= 0.0;
    float aLum = CX_RANK_NONE, bLum = CX_RANK_NONE; int aSlot = -1, bSlot = -1; float aNdl = 0.0, bNdl = 0.0;
    // the MIRROR candidate (light.hidden): the strongest lobe on a glossy fragment with a cube to tap.
    // ONE extra tap per fragment, after the loop, and only when the cap did not shadow it already --
    // a tap per lobe over the floor was the frame (rain = every ground fragment x every light).
    float mLum = CX_MIRROR_FLOOR; int mSlot = -1; float mNdl = 0.0; vec3 mSpc = vec3(0.0);
    vec3 R = reflect(-V, N);
    vec3 aLit = vec3(0.0), aSpc = vec3(0.0), bLit = vec3(0.0), bSpc = vec3(0.0);
#ifndef CX_NO_HOT
    // the same cap over HOT lights: the capN strongest get the soft dyn shadow, the rest one tap per map
    // (uncapped, 15 hot lights x 8 taps was the frame). CX-188 budget: hA/hB are the shared SCORE the cap
    // orders by and hALum/hBLum the luminance the debt is actually taken out of -- one number used to do both
    // jobs, which is why a change of ranking silently changed the debt.
    float hA = 0.0, hB = 0.0; int hASlot = -1, hBSlot = -1, hACh = 4, hBCh = 4; float hANdl = 0.0, hBNdl = 0.0;
    float hALum = 0.0, hBLum = 0.0;
#endif
    // light.relevance: the brightest light reaching this fragment, over the WHOLE list -- the live prefix moves
    // per froxel, the whole list only by lights that contribute exactly nothing here, so this is continuous.
    // A fragment reads the build's floor candidates alone: no other entry can be the brightest here. Always its
    // OWN froxel's, whatever list the walk below takes: a max is order-free, so a tile's list keeps this brightest.
    // CX-188 budget: the pre-walk also feeds light.fullmodel, whose cut is a share of the same brightest
    float relMax = 0.0;
    if (uRelevance.x > 0.0 || uFullModel > 0.0)
    {
#ifdef CX_CLUSTER_FRAG
        if (uBounds > 0.5)
        {
            for (uint k = 0u, e = CxClusterLiveCand(cl); k < e; k++) relMax = max(relMax, CxLightImportance(CxClusterAt(cl, k), worldPos));
            for (uint k = CxClusterLive(cl), e = CxClusterColdCand(cl); k < e; k++) relMax = max(relMax, CxLightImportance(CxClusterAt(cl, k), worldPos));
        }
        else
#endif
        for (uint k = 0u, nAll = CxClusterN(cl); k < nAll; k++) relMax = max(relMax, CxLightImportance(CxClusterAt(cl, k), worldPos));
    }
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        // this light's share of the pixel's brightest: light.relevance's own quantity, and with it
        // light.fullmodel's. Continuous in position and in the light set, so neither cut has an edge to draw
        // and no light can POP as the ordering changes -- the share moves, it does not step.
        float share = uRelevance.x > 0.0 || uFullModel > 0.0 ? CxLightImportance(li, worldPos) / max(relMax, 1e-8) : 1.0;
        float relW = uRelevance.x > 0.0 ? smoothstep(uRelevance.x, uRelevance.y, share) : 1.0;
        if (relW <= 0.0) continue;
        // ...and the LIGHTING LOD: the full model above uFullModel of the brightest, fading in over the octave
        // below it, so a light drifting across the cut loses its core, spread and leak gradually.
        cxLod = uFullModel > 0.0 ? smoothstep(uFullModel * 0.5, uFullModel, share) : 1.0;
        vec4 pr = uLights[li * 2u];
        vec4 cs = uLights[li * 2u + 1u];
        // the record's spare w carries this light's cube slot (-1 = it casts no shadow this frame),
        // and the #674 static bit above it
        int w = int(cs.w);
        bool isStatic = CxLightIsStatic(w);
        int slot = CxLightSlot(w);
        int ch = CxPickChan(CxLightSet(w), lmPick);
        // a static light on a baked receiver is in the pages already: a cold one costs nothing here,
        // a HOT one (a mover under it) owes its mover's shadow and nothing else...
        bool inPages = isStatic && baked > 0.5;
        // ...except on a GLOSSY receiver (wet ground, metal), which owes each light's own mirror image:
        // the pages hold the diffuse, and the one lobe along their blended direction is a highlight of
        // a lamp that is nowhere. Spec only, occluded by the source's visibility, never a cube tap.
        bool mirror = inPages && glossy;
        // and only while a mover stands under it (a dyn page this frame): a static light with no
        // mover is in the pages and costs this fragment nothing -- with the check on the mover knob
        // alone, 74 baked-away lights of 92 still ran the point-light body per fragment (run 8)
#ifdef CX_NO_HOT
        // CX-188 step 4: no hot branch in this stage at all -- the debt dispatch owes what it owes.
        const bool hot = false;
#else
        bool hot = inPages && !(farSh || uLmMovers == 0 || slot < 0 || uLocalDynPage[slot] < 0.5);
#endif
        if (inPages && !hot && !mirror) continue;
        // an ambient-class light adds no lobe, so on a baked receiver (where its share is in the pages) a glossy
        // pixel's mirror pass has nothing to take from it: out before the cone test and the light body
        if (inPages && slot == -2) continue;
        // ...and only a light the reflection vector points near: the lobe of a light outside that cone
        // is under the floor, and the point body is what 74 baked-away lights cost per fragment (run 8).
        // The cone widens with roughness: 20 deg at a puddle's 0.03, the hemisphere at the 0.5 ceiling.
        if (mirror && !hot && dot(R, normalize(pr.xyz - worldPos)) < 1.0 - 2.0 * rough) continue;
#ifndef CX_NO_HOT
        if (hot)
        {   cxHotViz.x += 1.0;
            // the light-to-fragment ray misses every mover sphere: nothing on the page can shadow here,
            // and the eight taps below are the opaque pass on a plaza (run 20: 15 hot lights, 7-8 ms)
            vec3 lp = uLocalLight[slot].xyz;
            vec3 dp = worldPos - lp; float dl = max(length(dp), 1e-4);
            bool near = false;
            for (int q = 0; q < CX_DYN_SPHERES && !near; q++)
            {
                vec4 ms = uDynMovers[slot * CX_DYN_SPHERES + q];
                if (ms.w < 0.0) break;   // a slot's spheres run from 0 up, unused ones after
                vec3 dc = ms.xyz - lp; float t = dot(dc, dp) / dl;
                float rr = ms.w;   // published with the shadow read's own reach (CasterPass.HotPad)
                near = t > -rr && t < dl + rr && dot(dc, dc) - t * t <= rr * rr;
            }
            if (!near) { if (!mirror) continue; hot = false; }
            else
            {
                cxHotViz.y += 1.0;
                if (uLmMovers == 2) { if (!mirror) continue; hot = false; }   // lightmap.movertaps 0: the ray test alone
            }
        }
#endif
        vec3 c, L; float att, f2, ndlRaw, ndl;
        if (!CxPointLight(pr, cs.rgb, worldPos, N, c, L, att, f2, ndlRaw, ndl)) continue;
        if (uBorderColor.w > 0.0)
        {
            float farW = CxLightFarFade(viewDepth, pr.w, min(uReach > 0.0 ? uReach * uReach : 1.0, CxReachCut(abs(c))));
            if (farW <= 0.0) continue;
            c *= farW;
        }
        // CX-188 budget: every budget's score, taken HERE -- before relW scales the colour and before any
        // surface term joins it, which is what keeps the membership contour low-frequency (see CxLightRank).
        float rank = CxLightRank(att, c, f2);
        c *= relW;
        // slot -2 = ambient class: vanilla adds c*att to the ambient term, no N.L, no shadow
        if (slot == -2) { if (!inPages) { acc += c * att; cxAmbWalk += c * att; } continue; }
        if (!inPages) acc += CxTranslucent(c, att, ndlRaw);
        if (ndl <= 0.0) continue;   // facing away: no light, and no reason to pay for a cube fetch
#ifndef CX_NO_HOT
        if (hot)
        {
            // lmSub.x = the luminance a mover occludes, over the static lights with a mover under
            // them; the caller takes it off the baked term's own luminance, so a mover's shadow from
            // one light darkens only that light's share. ponytail: where the static bake already
            // shadowed that light at this texel the subtraction overshoots (clamped at the caller);
            // the exact total needs every static light evaluated live, which was the opaque pass.
            float lum = dot(CxPointDiffuse(c, att, ndlRaw, ndl), vec3(0.2126, 0.7152, 0.0722));
            // CX-188 budget: this cap ORDERS by the shared score and still CARRIES `lum`, the luminance the
            // debt is taken out of -- two different jobs that used to be one number. With the budget off the
            // score is -f2, which would re-order this cap, so off keeps its own pre-budget quantity and the
            // frame is bit-identical there.
            float hr = uShBudget > 0.0 ? rank : lum;
            int eSlot = slot, eCh = ch; float eNdl = ndlRaw, eLum = lum;   // the light this one displaces: itself by default; hard tap, as above
            if (capN > 0 && hr > hA)
            {
                if (capN >= 2) { eSlot = hBSlot; eCh = hBCh; eNdl = hBNdl; eLum = hBLum;
                                 hB = hA; hBSlot = hASlot; hBCh = hACh; hBNdl = hANdl; hBLum = hALum; }
                else { eSlot = hASlot; eCh = hACh; eNdl = hANdl; eLum = hALum; }
                hA = hr; hASlot = slot; hACh = ch; hANdl = ndlRaw; hALum = lum;
            }
            else if (capN >= 2 && hr > hB)
            {
                eSlot = hBSlot; eCh = hBCh; eNdl = hBNdl; eLum = hBLum;
                hB = hr; hBSlot = slot; hBCh = ch; hBNdl = ndlRaw; hBLum = lum;
            }
            CxMoverOwe(eSlot, eCh, eLum, eNdl, false, worldPos, N, dfade, lmMover, lmTexel, lmSub);
            if (!mirror) continue;
        }
#endif
        vec3 dif = c * (att * ndl);
        // the source's own size, from what the curve already computed: dd = f2 * R^2, so the distance is
        // sqrt(f2) * R and no second length() is paid for it
        float spread = CxSrcSpread(sqrt(f2) * pr.w) * cxLod;   // the third refinement (light.fullmodel)
        float lobe = CxSpecLobe(N, V, L, rough, specularity, spread);
        vec3 spc = dif * CX_LOOP_SPEC(lobe, N, V, L, spread);
        if (mirror) spc *= glossW;
        // a glossy surface's lobe is the mirror image of the source, and the source must be in view of
        // the FRAGMENT: a lamp on a terrace mirrors in the street from where the ground first sees over
        // the parapet, not from the wall's foot. That is the light's own shadow, so the strongest lobe
        // takes its cube tap whether or not the cap below would have given it one. A rough lobe is
        // untouched: too broad to be an image of anything. (light.hidden)
        if (glossy && slot >= 0 && !farSh)
        {
            float l = dot(dif, vec3(0.2126, 0.7152, 0.0722)) * lobe;   // engine units: the floor is tuned in them
            if (l > mLum) { mLum = l; mSlot = slot; mNdl = ndlRaw; mSpc = spc; }
        }
        if (mirror) { spec += spc; continue; }
        // ponytail: a light behind the surface (ndl <= 0, continued above) skips its subsurface leak
        // rather than being fetched unshadowed; stock has no shadow to lose there, Alloy does
        vec3 unsh = CxPointDiffuse(c, att, ndlRaw, ndl);
        if (slot < 0 || farSh) { acc += unsh; spec += spc; continue; }
#ifdef CX_SHADOW_SOURCE
        {
            // CX-188 step 3: the pixel's visibility was chosen and filtered once, before this walk. Matched by
            // SLOT, so a light the record does not hold is one the record's own budget ranked out.
            // CX-188 budget: and a light past the budget lights the pixel UNSHADOWED. That is not a step: the
            // record already faded the lane holding the budget's WEAKEST light toward unshadowed as its score
            // fell toward the best score that did not fit (CxShFade), so the light leaving the record had
            // dissolved before it left. Membership is the RECORD's alone -- this walk never re-ranks, which is
            // what keeps the half-resolution record's choice and the full-resolution walk's from disagreeing.
            // The hardware tap is compiled only into CX_SH_INLOOP, the variant the "every light" escapes run
            // (shadow.cap 0, shadow.perpixel 0, or no record this frame), where dropping the lights past the
            // record would be a hole rather than a budget. The shipped program has no tap in this loop at all:
            // a pixel the record missed fills its own before the walk (cx_deferred_cs), because the tap's mere
            // presence here cost the pass 2.7 ms while it ran on ~1% of pixels.
            bool have; float v = CxShadowFetch(slot, have);
#ifdef CX_SH_INLOOP
            if (!have && (cxShMiss > 0.0 || uShBudget <= 0.0))
            {
                v = CxLocalShadowQ(slot, worldPos, N, ndlRaw, onMover, viewDepth, false);
            }
#endif
            float sh = mix(1.0, v, dfade);
            acc += unsh * mix(uLocalFloor, 1.0, sh); spec += spc * sh;
            if (mSlot == slot) mSlot = -1;   // shadowed here: no mirror tap owed
            continue;
        }
#else
        // cap 0 = every light, at the hardware tap: a soft shadow INSIDE the loop is inlined per light
        // and its registers are the loop's (lightbench: -23% on the lit stage with only hard taps here)
        if (capN <= 0)
        {
            float sh = mix(1.0, CxLocalShadowQ(slot, worldPos, N, ndlRaw, onMover, viewDepth, false), dfade);
            acc += unsh * mix(uLocalFloor, 1.0, sh); spec += spc * sh;   // floor on diffuse only: a floored highlight is a wrong highlight
            if (mSlot == slot) mSlot = -1;   // shadowed here: no mirror tap owed
            continue;
        }
        // CX-188 budget: ranked by CxLightRank, the one score the record and the hot cap also order by -- with
        // the budget off that score IS -f2, so this chain is the pre-budget one, comparison for comparison.
        if (rank > aLum)
        {   // new strongest: A moves to B (capN 2) or is evicted unshadowed (capN 1); old B is evicted
            if (capN >= 2) { if (bSlot >= 0) { acc += bLit; spec += bSpc; }
                             bLum = aLum; bSlot = aSlot; bNdl = aNdl; bLit = aLit; bSpc = aSpc; }
            else if (aSlot >= 0) { acc += aLit; spec += aSpc; }
            aLum = rank; aSlot = slot; aNdl = ndlRaw; aLit = unsh; aSpc = spc;
        }
        else if (capN >= 2 && rank > bLum)
        {
            if (bSlot >= 0) { acc += bLit; spec += bSpc; }
            bLum = rank; bSlot = slot; bNdl = ndlRaw; bLit = unsh; bSpc = spc;
        }
        else { acc += unsh; spec += spc; }
#endif
    }
#ifndef CX_SHADOW_SOURCE
    if (aSlot >= 0)
    {
        float sh = mix(1.0, CxLocalShadow(aSlot, worldPos, N, aNdl, onMover, viewDepth), dfade);
        acc += aLit * mix(uLocalFloor, 1.0, sh); spec += aSpc * sh;
#ifdef CX_KIND_LIGHT
        cxWalkSlot.x = aSlot; cxWalkSh.x = sh;
#endif
    }
    if (bSlot >= 0)
    {
        float sh = mix(1.0, CxLocalShadow(bSlot, worldPos, N, bNdl, onMover, viewDepth), dfade);
        acc += bLit * mix(uLocalFloor, 1.0, sh); spec += bSpc * sh;
#ifdef CX_KIND_LIGHT
        cxWalkSlot.y = bSlot; cxWalkSh.y = sh;
#endif
    }
#endif
#ifndef CX_NO_HOT
    CxMoverOwe(hASlot, hACh, hALum, hANdl, true, worldPos, N, dfade, lmMover, lmTexel, lmSub);
    CxMoverOwe(hBSlot, hBCh, hBLum, hBNdl, true, worldPos, N, dfade, lmMover, lmTexel, lmSub);
#endif
    // the mirror tap: the strongest lobe's shadow, taken back out of the unshadowed sum it went into. The
    // hardware tap alone -- a highlight has no penumbra worth a blocker search
    if (mSlot >= 0 && mSlot != aSlot && mSlot != bSlot)
    {
#ifdef CX_SHADOW_SOURCE
        bool mHave; float mv = CxShadowFetch(mSlot, mHave);
#ifdef CX_SH_INLOOP
        if (!mHave && (cxShMiss > 0.0 || uShBudget <= 0.0))
            mv = CxLocalShadowQ(mSlot, worldPos, N, mNdl, onMover, viewDepth, false);
#endif
        spec -= mSpc * (1.0 - mix(1.0, mv, dfade));
#else
        spec -= mSpc * (1.0 - mix(1.0, CxLocalShadowQ(mSlot, worldPos, N, mNdl, onMover, viewDepth, false), dfade));
#endif
    }
    // a baked shadow keeps uLocalFloor of its light (cx_bake_f), so a mover's takes back only the rest
    // (the channel shares in y were baked without the floor already)
    lmSub.x *= 1.0 - uLocalFloor;
    // the daylight ratio; lmSub stays in the undimmed units the caller's baked term is compared in
    float gnd = CxGroundShare(N, baked < 0.5);
    if (gnd > 0.0) acc += CxLampBounce(gnd, worldPos, N, viewDepth, dfade);
    cxLod = 1.0;   // the walk's last light must not shade a later caller of the shared body (cx_material's film)
    spec *= uDayDim;
    cxAmbWalk *= uDayDim;
    return acc * uDayDim;
}
#endif
#ifdef CX_KIND_LIGHT
/// The brightest light of the surface's list at the point, which light.relevance and light.fullmodel weigh the others against.
float CxListBrightest(uint cl, vec3 worldPos)
{
    float top = 0.0;
#ifdef CX_CLUSTER_FRAG
    if (uBounds > 0.5)
    {
        for (uint k = 0u, e = CxListLiveCand(cl); k < e; k++) top = max(top, CxLightImportance(CxListIdx(cl, k), worldPos));
        for (uint k = CxListLive(cl), e = CxListColdCand(cl); k < e; k++) top = max(top, CxLightImportance(CxListIdx(cl, k), worldPos));
        return top;
    }
#endif
    for (uint k = 0u, n = CxListN(cl); k < n; k++) top = max(top, CxLightImportance(CxListIdx(cl, k), worldPos));
    return top;
}
#include "cx_skin.glsl"
#endif
// The pre-#674 signature: an unbaked receiver, every light live.
vec3 CxClusteredLight(vec3 worldPos, vec3 N, vec3 V, float viewDepth, float onMover,
                        float rough, float specularity, out vec3 spec)
{
    vec3 sub;
    return CxClusteredLightLm(worldPos, N, V, viewDepth, onMover, rough, specularity, 0.0, 0.0, vec4(0.0), vec4(-1.0), spec, sub);
}

// The diffuse half alone, for <c>/alloy viz 1</c> and anything that has no material in hand.
vec3 CxClusteredDiffuse(vec3 worldPos, vec3 N, float viewDepth)
{
    vec3 spec;
    return CxClusteredLight(worldPos, N, N, viewDepth, 0.0, 1.0, 0.0, spec);
}

/// Darkest local-cube term over this fragment's cluster -- white lit, black fully occluded, and
/// exactly 1.0 where no light in reach carries a cube. <c>/alloy viz 5</c>. The composite cannot answer
/// "is the cube occluding anything?" because a lit neighbour washes the term out; this can.
#ifndef CX_GLOW_WRITE
float CxLocalShadowViz(vec3 worldPos, vec3 N, float viewDepth)
{
    uint cl = CxCluster(viewDepth);
    uint n = CxClusterN(cl);
    uint base = cl * CX_CLUSTER_CAP;
    float vis = 1.0;
    for (uint k = 0u; k < n; k++)
    {
        uint li = uClIdx[base + k];
        vec4 pr = uLights[li * 2u];
        int slot = CxLightSlot(int(uLights[li * 2u + 1u].w));
        if (slot < 0) continue;
        vec3 d = pr.xyz - worldPos;
        if (dot(d, d) > pr.w * pr.w) continue;
        vis = min(vis, CxLocalShadow(slot, worldPos, N, dot(N, normalize(d)), 0.0, viewDepth));
    }
    return vis;
}
#endif
