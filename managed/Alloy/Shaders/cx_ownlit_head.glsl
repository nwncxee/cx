#version 460 core
#define CX_FS 1   // #642: gl_FragCoord is in reach for the shadow lib's dither
#define CX_LIT_MATERIAL 1   // ADR 0026: the light loop folds the material's own lobe in (CxLoopSpec)
#ifndef CX_GLASS
#define CX_STRANDS_LIT 1    // ...and the bands of a surface made of strands (cx_strand)
#endif
#define CX_SUN_SOFT 1   // CX-49: the LIT surface is the one sun receiver that takes the blocker search + disc
#define CX_SKY_VIEW 1   // CX-290: ...and the one that scales the area ambient by the sky its point can see
#if !defined(CX_GLOW_WRITE) && !defined(CX_GLASS) && !defined(CX_OIT_FOLIAGE) && !defined(CX_DEPTH_ONLY) && !defined(CX_DECAL_WRITE)
#define CX_KIND_LIGHT 1   // a pixel may be skin or a strand of hair (cx_lightfrag's cxKind), with a light of its own
#endif
in vec2 vUV;
in vec3 vWorld;
in vec3 vNrm;
in vec4 vTan;                  // CX-221: the supplied world tangent, handedness in w (0 = none supplied)
in float vDepth;
in vec2 vChart;                // #674: chart UV in atlas texels
flat in int vDraw;             // this fragment's CxDraw record: the material colours live there now
#include "cx_lodalpha.glsl"
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#ifndef CX_OIT_FOLIAGE
#include "cx_keyfogdecl.glsl"
#include "cx_chartbuf.glsl"
#include "cx_plt.glsl"
#include "cx_conbuf.glsl"
#else
uniform vec4 uFogParams;
uniform vec4 uFogColor;
uniform vec3 uFogSky;
uniform vec3 uFogSkyColor;
uniform vec3 uEyePos;
uniform vec3 uKeyholeDia;
uniform vec2 uKeyholeCam;
uniform vec3 uPixel;
#endif
uniform sampler2D uTex;
#define CX_ARRIVE_SECONDS 0.6   // CX-52: a streamed diffuse's fade-in, see the diffuse sample
#define CX_ARRIVE_MIPS 6.0      // ...starting this many mips blurred
uniform sampler2D uFlowTex;    // #123 slot 6 (texUnit6), only ever bound on a content pair's part
// #120: the five stock .mtr slots beyond the diffuse, on units 3..7 (1 and 2 are the shadow maps).
// Sampled only where the record's slot mask says the material actually bound one.
uniform sampler2D uNrmTex;     // slot 1: tangent-space normal, xy in rg
uniform sampler2D uSpecTex;    // slot 2: specularity in r
uniform sampler2D uRoughTex;   // slot 3: roughness in r
uniform sampler2D uHeightTex;  // slot 4: height, marched for parallax and read for surface occlusion
uniform sampler2D uIllumTex;   // slot 5: self-illumination
uniform sampler2D uAoTex;      // #146 slot 7: baked ambient occlusion in r
// CX-43: uAreaAmbient / uAreaDiffuse / uAreaDir ride the pass block.
#include "cx_pass.glsl"
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
#include "cx_skyview.glsl"
#endif
uniform mat4 uVP;              // this frame's view-projection, shared with cx_ownlit_v for content m_vp / m_vp_inv
uniform int uViz;              // /alloy viz, see OwnedLitFsMain
// #121: the per-area IBL probe, holding LINEAR radiance (EnvProbe captures with uCapture = 1, which
// is what skips the display-space encode below). uProbeMips 0 = nothing captured yet, so no ambient
// specular at all -- the pre-#121 behaviour, never a half-written cube.
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
uniform samplerCube uProbe;
#endif
// uProbeMips / uProbeGain / uSceneEnv ride the pass block (cx_pass).
uniform int uCapture;          // 1 = this draw IS the probe capture: stay linear, never sample uProbe; 2 = the planar reflection's mirrored draw
#ifdef CX_DEFERRED
#define uCapture 0             // the deferred twin draws the screen alone: read from the block, the capture's branches cost it registers
#endif
uniform float uMirrorZ;        // uCapture 2: the mirror plane's world z -- what lies under it would mirror up over the reflection
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
uniform sampler2D uSsao;       // #379: this frame's screen-space visibility (SsaoPass), at gl_FragCoord
#endif
uniform int uSsaoOn;           // >0 when this BATCH is in the depth SsaoPass read; <0 names why not (viz 35)
uniform int uSsaoHalf;         // post.halfres: 1 = uSsao is half the frame's extent, read bilaterally
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
uniform sampler2D uSceneDepth; // the prepass depth SsaoPass read, to check the pixel is OURS (viz 37)
#endif
uniform float uAoDirect;       // /ao direct: how much of the screen-space occlusion the DIRECT terms take (ADR 0061)
uniform int uShaderQuality;    // the engine's SHADER_QUALITY_MODE
uniform float uAoMapOff;       // /ao map 0: 1 takes the material AO map out of the occlusion factor
uniform float uAoCutout;       // /ao cutout: how much of it a CUTOUT receiver takes (leaf cards over leaf cards)
// #126: the engine's fAlphaDiscardValue, per batch -- 0.2 on the cutout and blended classes,
// -1.0 (no test) on opaque and additive.
uniform float uAlphaCut;
// 1 = a split part's (Issue.SplitsSolid) solid interior alone, drawn with the cutouts -- the blended pass draws
// the part under GL_LESS against the depth that leaves
uniform int uSolid;
const float CX_SOLID_ALPHA = 0.99;
layout(location = 0) out vec4 frag;
#ifdef CX_OIT_FOLIAGE
layout(location = 2) out vec4 oFolAlbedo;
layout(location = 3) out vec4 oFolNormal;
#endif
#if defined(CX_DEPTH_ONLY) && !defined(CX_CAST)
// a content pair's depth twin doubles as its outline-highlight mask and its glow occluder: location 0 takes the
// root's colour there, at full alpha or (a > 0, a blended occluder) at the part's own, and nothing in the prepass,
// whose draw buffer 0 is NONE or masked off
uniform vec4 uHlColor;
#endif
#ifdef CX_CAST
// Shadow caster twins run the same ordered 4x4 Bayer dither as the plain masked stage on the
// stage's own computed coverage x CxCastAlpha, so soft-alpha blended custom shaders cast proportional shadows.
uniform int uCastDither;
#include "cx_castalpha.glsl"
float CxCastHash(uvec2 p)
{
    const float m[16] = float[16](0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.);
    return (m[(p.y & 3u) * 4u + (p.x & 3u)] + 0.5) / 16.0;
}
#endif
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
#include "cx_ssr.glsl"
#include "cx_depthlin.glsl"
#include "cx_reflrec.glsl"
// CX-188 (ADR 0029): the deferred G-buffer's lanes. CX_GBUF_OUT -- which only the CX_DEFERRED twin is built
// with -- is what turns its two outputs on at locations 4..5; without it this is the reader's half alone.
#include "cx_gbuf.glsl"
#endif
/// The water standing over this fragment, 0 none to 1 the puddle-depth setting: the weather splice sets it, the
/// deferred twin records it for the rain splash that lands here.
float cxWxStand = 0.0;
// CX-188: the deferred pass's light record, read by a forward fragment lying on a deferred surface (blended only)
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
layout(binding = 26) uniform usampler2D uLightRec;
#endif
uniform int uLightRecOn;
// The baked tile lights' volume, as the blended walk reads it (CX_BLENDED_LIT in cx_lightfrag.glsl):
// TextureSlots.LightVolBlended, the unit past every one the lit and content stages claim.
#ifndef CX_OIT_FOLIAGE
layout(binding = 35) uniform sampler3D uLightVol;
#endif
uniform vec4 uLightVolMap;   // xyz: world corner of texel (0, 0, 0); w: 1 / cell, 0 = no volume this frame
uniform int uLightVolLive;   // the lights ahead of the baked ones' records: the ones the walk still adds itself
// Fluid water wave-spillage & overflow ground-wetness clipmap (RG16F: R=wet, G=wet*topZ; 60 s drying).
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
#include "cx_fluidblk.glsl"
layout(binding = 28) uniform sampler2D uFlGroundWet;
#endif
// 1 while the scene HDR target is temporarily display-encoded for vanilla-parity alpha blending.
uniform int uDisplayBlend;
// 1 when mover debt is inactive on this deferred frame, so G-buffer writers skip sampling uLmC.
uniform int uLmMoverOff;
// CX-273: the deferred decal layer (DecalLayer). Before the opaque pass a ground decal over-blends its albedo,
// coverage-weighted, into uDecalLayer (alpha = the share of the surface left showing); uDecalSurf keeps the prepass
// depth it was judged on (.r) and the nearest decal's view depth (.g). Every surface lying under that decal -- the
// prepassed ground, a cutout drawn over it, a wash's interior -- folds the layer into its albedo and is lit once.
// uDecalNrm and uDecalPbr take the shading normal and (spec, rough, metal) of a decal its content pair's own body
// drew, weighted alike (alpha = the share they leave to the surface); a stock decal leaves both alone.
uniform int uDecal;      // 1 = fold the layer into this surface; 2 = a decal batch whose on-surface fragments the layer took;
                         // 4 = as 1, and a content pair's own body drew some of the layer: uDecalNrm and uDecalPbr hold it
                         // 5 = a free fluid lies in uDecalNrm and uDecalPbr (cx_spill_lit); 6 = 4 and 5
uniform vec2 uDecalZ;    // the folded projection's (M33, M43), as CxDepthViewZ takes them
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
layout(rgba16f, binding = 6) readonly uniform image2D uDecalLayer;
layout(rg32f, binding = 7) readonly uniform image2D uDecalSurf;
layout(rgba16f, binding = 4) readonly uniform image2D uDecalNrm;
layout(rgba8, binding = 5) readonly uniform image2D uDecalPbr;
#include "cx_spill.glsl"
#endif
/// How high above a surface a decal may lie and still fold into it: metres, plus a share of view depth for the
/// reversed-Z D32F depth buffer's own precision (5e-5 = 0.5 mm at 10 m, ~400x D32F ULP; keeps ~1 cm rugs from
/// folding lower decals as distance grows). Tileset ground sheets on slopes bridge opposite quad diagonals above
/// their own tile's terrain (up to ~0.46 m on rural road slopes), so tileset decals and tileset ground surfaces
/// take CX_DECAL_TILE_M while objects and creatures stay at CX_DECAL_TOL_M.
const float CX_DECAL_TOL_M = 0.1, CX_DECAL_TILE_M = 0.5, CX_DECAL_TOL = 5e-5;
/// How far UNDER tileset ground a decal may lie and still fold into it, as a share of view depth. A tileset's road
/// and splotch sheets are cut coarser than the ground they cover and dip millimetres under it in places (a road
/// sheet 6 mm under its own tile's ground is ordinary content); at CX_DECAL_TOL alone each dip is a hole in the road.
/// No other surface takes it: an object lying on a decal -- a rug -- must not fold the decal under it over itself.
const float CX_DECAL_DIP = 0.001;
/// The window depth no decal takes: uDecalSurf clears to it where no writer reached the pixel, and a fragment
/// at it lies on the world's near plane. Not a far plane -- the world's is 0.
const float CX_DECAL_UNWRITTEN = 1.0;
/// Does a decal at linear view depth <paramref name="d"/> lie on the surface whose window depth is <paramref name="z"/>?
/// As HEIGHT off that surface (a grazing ray stretches depth without bound), one-sided: a surface over the decal (a foot
/// on it) never takes it, beyond <paramref name="dip"/>, the share of view depth the decal may lie under it, and at most
/// <paramref name="above"/> metres above it. The writer and the blended pass ask it of the same inputs, so one of them
/// takes each decal fragment; neither knows whose surface the prepass depth is, so both ask with CX_DECAL_DIP and their
/// own <c>d.emi.w</c> height cap. A surface folding the layer asks it of the nearest decal and knows what it is: tileset
/// ground folds a dipping or slope-bridging decal, anything else keeps the tight margins.
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
bool CxDecalOn(float z, float d, float dip, float above)
{
    if (!(z > 0.0 && z < CX_DECAL_UNWRITTEN)) return false;
    float s = CxDepthViewZ(z, uDecalZ);
    float h = (s - d) / max(d, 1e-4) * abs(dot(vWorld - uEyePos, normalize(vNrm)));
    float eps = CX_DECAL_TOL * s;
    return h > -max(dip, CX_DECAL_TOL) * s && h < above + eps;
}
#endif
#include "cx_oitout.glsl"
#include "cx_slotbits.glsl"
#include "cx_border.glsl"
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
#include "cx_silhouettemix.glsl"
#endif
/// the depth encode's own rounding, nothing more: #119 makes a prepassed fragment's depth EQUAL
const float CX_AO_DEPTH_EPS = 1e-5;
/// The half-res upsample's depth tolerance, in fragment depth SLOPES: a neighbour more than this
/// many pixels' worth of the surface's own slope away is another surface, not this one.
const float CX_AO_UP_SLOPES = 8.0;
// inc_material.shd:301's OCCLUSION_VICINITT_RANGE: the height-occlusion tap's mip bias at a view depth of 1.
const float CX_OCCL_VICINITY = 7.0;
// inc_displacement.shd:29-33's fDisplacementMaximumIterations: the parallax march's cap at a shader quality.
float CxDisplaceCap(int quality)
{
    return quality > 1 ? 32.0 : 16.0;
}
// inc_standard.shd:250-252: the albedo is desaturated toward this grey in proportion to reflectivity,
// so the reflection is not counted twice. DISPLAY space -- the engine does it before the :253 linearise.
const vec3 CX_ENV_GREY = vec3(0.666667);
// inc_lighting.shd:586-588: CX_ENV_GREY linearised, the env map's mean level -- vanilla's own constant where no env
// texture is bound. Scales the lit legacy reflection (cx_ownlit_tail).
const vec3 CX_ENV_GREY_LIN = vec3(0.4098);
// the ceiling on the probe pattern over its mean: a torch in an otherwise black night probe is a spike, not a mirror
const float CX_ENV_PAT_MAX = 4.0;

// #379: the visibility at this pixel. At full resolution that is one fetch. Under post.halfres the
// pass ran at half the frame's extent, and the four surrounding half-res texels are weighted by the
// BILINEAR share times how closely the depth each was computed from agrees with this fragment's --
// a plain bilinear upsample drags a wall's occlusion out over the floor in front of it. The
// tolerance is the fragment's own depth slope (a steep surface accepts what a flat one rejects), and
// where no tap agrees at all the nearest one is taken whole rather than a blend of four wrong ones.
#if !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
float CxSsaoAt(ivec2 pix, float myDepth, float slope)
{
    if (uSsaoHalf == 0) return texelFetch(uSsao, pix, 0).r;
    ivec2 sz = textureSize(uSsao, 0), dsz = textureSize(uSceneDepth, 0);
    vec2 hp = (vec2(pix) + 0.5) * 0.5 - 0.5;
    ivec2 b = ivec2(floor(hp));
    vec2 f = hp - vec2(b);
    float tol = max(slope * CX_AO_UP_SLOPES, CX_AO_DEPTH_EPS);
    // uSsao uses the ClampToEdge default sampler; gather all 4 bilinear taps in one op (.w=(0,0), .z=(1,0), .x=(0,1), .y=(1,1)).
    vec4 gv = textureGather(uSsao, (vec2(b) + 1.0) / vec2(sz), 0);
    float sv[4] = float[4](gv.w, gv.z, gv.x, gv.y);
    float sum = 0.0, wsum = 0.0, near = 1.0, best = 1e30;
    for (int i = 0; i < 4; i++)
    {
        ivec2 o = ivec2(i & 1, i >> 1);
        ivec2 p = clamp(b + o, ivec2(0), sz - 1);
        float v = sv[i];
        // the full-res texel the half-res pass sampled its depth at: uv (p + 0.5) / (size / 2)
        float dz = abs(texelFetch(uSceneDepth, clamp(p * 2 + 1, ivec2(0), dsz - 1), 0).r - myDepth);
        if (dz < best) { best = dz; near = v; }
        float w = (o.x == 0 ? 1.0 - f.x : f.x) * (o.y == 0 ? 1.0 - f.y : f.y) * max(1.0 - dz / tol, 0.0);
        sum += v * w; wsum += w;
    }
    return wsum > 0.0 ? sum / wsum : near;
}
#endif
