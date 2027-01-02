// CX-303: the environment a CONTENT fragment stage compiles in -- the `customShaderFS` of a .mtr pair. ContentStage
// splices this ahead of the stage's own text, inside its pair's own programs, and #undefs every macro here after
// it, so nothing below reaches Alloy's own code.
//
// The stage runs as a SURFACE MODIFIER: stock setup has already run (FragmentColor is the texel, vFragmentNormal the
// shading normal, the material globals synthesised), the body edits them, and Alloy lights what it leaves. Its
// ApplyStandardShader is the stand-in's no-op; what follows the call runs on the lit colour (CxHostPost). A stage that
// inlines that function and calls ComputeLighting itself is lit at that call (CxConLitBegin).
//
// The engine's vocabulary (inc_common, inc_uniforms, the GLRender prologue) comes in three kinds here: a name
// mapped onto the Alloy value that IS it, a name with no Alloy source held at the value it has on a world part
// the engine draws with nothing set, and a stock helper function. Every helper is guarded, so a stage that
// defines its own copy (the flowmaps inline SetupTSB and friends) keeps it: the translator defines
// CX_CON_HAS_<name> for each function the stage defines.
//
// "View space" is true camera view space (uEngView / uEngViewInv) on main world passes so vPosView.z == -vDepth,
// mat3(m_view) rotates world directions into camera space, and m_proj * (m_view * worldPos) matches screen clip.
// On probe/mirror captures (uCapture != 0), shadow casters (CX_CAST), and GUI twins (CX_GUI_TWIN), it falls back to
// camera-centred world space (world axes, origin at uEyePos) so both transforms remain self-consistent.

// ---- the prologue GLRender::LoadAndCompileSingleShader (@0x4d34b0) puts ahead of every content stage. The
// build numbers ride the per-program block ContentStage emits; GAMMA_CORRECTION, texture2D and textureCube are
// cx_vanenv_defs'.
#define mediump
#define lowp
#define highp
#define MAX_NUM_LIGHTS 32
#define MAX_NUM_BONES 64
#define FRAGMENT_LIGHTING 1
// The Alloy lobe is GGX + Schlick geometric shadowing unconditionally, which is the stock high setting.
#define SHADER_QUALITY_MODE 2
#define KEYHOLING_ENABLED 1
#define SHADER_DEBUG_MODE 0
// One program per stage, so the engine's per-draw NO_DISCARD permutation is the discarding one.
#define NO_DISCARD 0
#define POSTPROCESSING_TYPES_ENABLED 0
#define varying in
#define attribute in
// inc_common's colour constants beyond the COLOR_WHITE cx_vanenv_defs carries
#define COLOR_BLACK vec4(0.0, 0.0, 0.0, 1.0)
#define COLOR_GREY vec4(0.5, 0.5, 0.5, 1.0)
#define COLOR_RED vec4(1.0, 0.0, 0.0, 1.0)
#define COLOR_GREEN vec4(0.0, 1.0, 0.0, 1.0)
#define COLOR_BLUE vec4(0.0, 0.0, 1.0, 1.0)
#define COLOR_MAGENTA vec4(1.0, 0.0, 1.0, 1.0)
#define COLOR_YELLOW vec4(1.0, 1.0, 0.0, 1.0)
#define COLOR_CYAN vec4(0.0, 1.0, 1.0, 1.0)

// ---- the stock varyings, off the lit stage's own inputs
#undef vTexCoords
#define vTexCoords cxConUV
#define vVertexTexCoords vUV
#define vVertexNormal (normalize(mat3(m_view) * vNrm))
#define vPosView ((m_view * vec4(vWorld, 1.0)).xyz)
#define vVertexTangent (mat3(m_view) * vTan.xyz)
#define fTextureHandedness (vTan.w)
#define fFogFragCoord vDepth
#define vVertexTexCoordsEnvironment (CxConSphereUV(vFragmentNormal))
#define vVertexTexCoordsEnvironmentCube (reflect(normalize(vPosView), vFragmentNormal))
// A varying the stage's own vertex half writes reaches it under its own name (the translator drops the macro); these
// are what the two names read under a stock vertex half -- the world height every content stage that writes
// fVertexHeight computes, and the keyhole offset SetupKeyholeFactors would have handed over.
#define fVertexHeight (vWorld.z)
#define fFragCamOffset (vDepth - uKeyholeCam.x + (90.0 - uKeyholeCam.y) / 45.0)

// ---- matrices, in camera view space (or camera-centred world space on captures / casters / GUI)
#undef m_view
#undef m_view_inv
#undef m_proj
#define m_view (CxConViewMat())
#define m_view_inv (CxConViewInvMat())
#define m_proj (CxConProjMat())
#define m_m (uDraw[vDraw].model)
#define m_mv (m_view * uDraw[vDraw].model)
#define m_mvp (m_vp * uDraw[vDraw].model)
#define m_normal (mat3(m_mv))
#define m_vp (CxConUnfoldMat(CxConScreenVp()))
#define m_vp_inv (inverse(m_vp))
#define m_proj_inv (inverse(m_proj))
#define m_texture (CxConTexMat(uDraw[vDraw].rot.xy))

// ---- the material units (GLRender::ConnectShaderData @0x4ce8e0 pins texUnitN to unit N) and their flags
#define texUnit1 uNrmTex
#define texUnit2 uSpecTex
#define texUnit3 uRoughTex
#define texUnit4 uHeightTex
#define texUnit5 uIllumTex
#define texture0Bound 1
#define texture1Bound CxConBound(CX_SLOT_NORMAL)
#define texture2Bound CxConBound(CX_SLOT_SPEC)
#define texture3Bound CxConBound(CX_SLOT_ROUGH)
#define texture4Bound CxConBound(CX_SLOT_HEIGHT)
#define texture5Bound CxConBound(CX_SLOT_ILLUM)
#define texture6Bound CxConBound(CX_SLOT_FLOW)
// The per-area probe is what Alloy reflects in place of the material's own env map, and it holds linear radiance.
#define texUnitEnvCube uProbe
#define texEnvCubeBound CxConBound(CX_SLOT_ENV)
#define envMapCube 1
#define texUnitEnv uTex
#define texEnvBound 0
// Framebuffer snapshot units for sample_framebuffer 2 content stages (TextureSlots.ContentFbColor/ContentFbDepth).
// Depth and GUI twins never read the world framebuffer copy and keep safe fallbacks.
#if !defined(CX_GUI_TWIN) && !defined(CX_DEPTH_ONLY)
layout(binding = 33) uniform sampler2D uFbColor;
layout(binding = 34) uniform sampler2D uFbDepth;
uniform int uFbBound;
#define texFBColor uFbColor
#define texFBDepth uFbDepth
#define texFBColorBound uFbBound
#define texFBDepthBound uFbBound
#else
#define texFBColor uTex
#define texFBDepth uSceneDepth
#define texFBColorBound 0
#define texFBDepthBound 0
#endif
// The engine's solid_noise, the texture its own water samples here, as the handle the CxEngine block carries.
#ifdef CX_BINDLESS
// a null handle is a GPU fault on AMD's driver, so a program bound before its handle went up samples the diffuse's
#define texUnitNoise (sampler2D(uConNoise != uvec2(0u) ? uConNoise : CxTexHandle(uTexH[vDraw << 3])))
#define texNoiseBound (uConNoise != uvec2(0u) ? 1 : 0)
#else
// a GUI twin binds by unit and has no handle table (cx_guicon_f), so its noise unit reads the diffuse
#define texUnitNoise uTex
#define texNoiseBound 0
#endif

// ---- the material and draw terms, off the record
#define materialFrontAmbient (vec4(uDraw[vDraw].amb.rgb, 1.0))
#define materialFrontDiffuse (vec4(uDraw[vDraw].dif.rgb, uDraw[vDraw].rot.w))
#define materialFrontSpecular (vec4(uDraw[vDraw].spc.rgb, 1.0))
#define materialFrontEmissive (vec4(uDraw[vDraw].emi.rgb, 1.0))
#define materialFrontShininess 0.0
#define frontLightModelProductSceneColor (vec4(0.0, 0.0, 0.0, 1.0))
#define globalColor COLOR_WHITE
#define fAlphaDiscardValue uAlphaCut
#define blendMode 0
#define subvariant 0
#define skinmesh (CxSkinned(uDraw[vDraw].feat) ? 1 : 0)
#define keyholeCanDissolve (int(uDraw[vDraw].rot.z))
#define keyholeDiameterMin (uKeyholeDia.x)
#define keyholeDiameterMax (uKeyholeDia.y)
#define keyholeMinZOffset (uKeyholeDia.z)
#define bboxMin (vec3(0.0))
#define bboxMax (vec3(0.0))
#define DisplacementOffset (uDraw[vDraw].amb.w)

// ---- lighting: Alloy lights the surface after the body. A stage that reads the engine's per-light arrays itself (its
// own lighting) gets them filled from the lights binned at this fragment, in the engine's gamma-correcting layout:
// the position camera-centred, the colour linear with the squared reach in .a, negative for an ambient light.
#define numLights cxConNumLights
#define lightAreaAmbient uAreaAmbient
#define lightAreaDiffuse uAreaDiffuse
#define lightAreaDiffuseDirection (mat3(m_view) * uAreaDir)
#define staticLighting 0
#define FragmentLighting 1
#define GammaCorrection 1
#define lightCutoffRangeMultiplier 1.0
#define lightFalloffFactor (uAtten.y)
#define lightMaxIntensityInv (uAtten.x)
#define lightPosition cxConLightPos
#define lightColor cxConLightCol
#define lightDiffuse cxConLightCol
#define lightAmbient cxConLightAmb
#define lightQuadraticAtten cxConLightAtt
int cxConNumLights;
vec4 cxConLightPos[MAX_NUM_LIGHTS];
vec4 cxConLightCol[MAX_NUM_LIGHTS];
vec4 cxConLightAmb[MAX_NUM_LIGHTS];
float cxConLightAtt[MAX_NUM_LIGHTS];

// ---- fog, camera, scene. A constant stand-in carries the type the engine declares the uniform with: content
// passes these to built-ins, and in GLSL 4.60 an int where a float was declared is an ambiguous overload
// (the double overloads count) that NVIDIA refuses at link.
#define fogParams uFogParams
// inc_common's shorthands over fogParams
#define fogEnabled (uFogParams.x)
#define fogStart (uFogParams.y)
#define fogEnd (uFogParams.z)
#define fogInvEndMinusStart (uFogParams.w)
#define cameraPosition uCamPos
#define playerCameraDist (uKeyholeCam.x)
#define cameraPitch (uKeyholeCam.y)
#define cameraYaw 0.0
#define cameraViewAngle 0.0
#define cameraDialogState 0
#define playerOrientation (vec3(0.0))
#define playerInCutscene 0
#define pixelParams uPixel
#define screenParams (vec2(1.0) / uPixel.xy)
#define clipParams (CxConClip())
// inc_common's shorthands over those two
#define screenWidth (screenParams.x)
#define screenHeight (screenParams.y)
#define vPixelSize (uPixel.xy)
#define invScreenWidth (uPixel.x)
#define invScreenHeight (uPixel.y)
#define fAspectRatio (uPixel.z)
#define fNDCToView (uEngProj[1][1] > 1e-4 ? 1.0 / uEngProj[1][1] : 0.414214)
#define fPixelToDistanceCoeffModifier (2.0 * fNDCToView)
#define nearClip (clipParams.x)
#define farClip (clipParams.y)
#define fDepthToLinearModifier (clipParams.z)
#define fFOV (2.0 * atan(fNDCToView))
#define areaGlobalWind uAreaWind
#define areaFlags uAreaFlags
#define particleSoftness 0.0

// ---- the scene terms the engine hands every program by NAME -- the module calendar, the frame counter, the weather
// kind, the mouse and the wind's point sources (Alloy's own wind), in the one block every environment shares
#include "cx_envblk.glsl"
#define NWAREA_FLAG_INTERIOR 1
#define NWAREA_FLAG_UNDERGROUND 2
#define NWAREA_FLAG_NATURAL 4
#define NWAREA_WEATHER_CLEAR 0
#define NWAREA_WEATHER_RAIN 1
#define NWAREA_WEATHER_SNOW 2
#define projectionSource (vec4(0.0))
#define projectionWorldZClip 0.0

// ---- stock globals a stage may read or write beyond what the lit stage already declares
vec2 cxConUV;
float fEnvMapLevel;
float fOcclusion;
// CX's own, no stock name: LINEAR light a stage sets under #ifdef CX_SELFILLUM ahead of its ApplyStandardShader(). The
// host zeroes it first, and the lit stage adds it where the self-illumination map lands, forward, deferred and GUI.
vec3 cxSelfIllum = vec3(0.0);
// the capability content tests for the term: an older build defines CX_ALLOY without it
#define CX_SELFILLUM 1
// CX's own, no stock name: ambient-only occlusion a stage reads or sets under #ifdef CX_AO ahead of its
// ApplyStandardShader(). Seeded from texture11 R (1.0 when unbound) and applied after the body runs, disabled by
// /ao map 0; screen-space GTAO and direct light stay separate (ADR 0061).
float cxAo = 1.0;
#define CX_AO 1
// ...and the layers over the surface, which a stage may set for each pixel under #ifdef CX_LAYERS ahead of the same call:
// a LINEAR sheen colour, the strength of a clear coat, and how rough each is, as the .mtr's parameters have it. The lit
// stage has them start as its material's own. A GUI part has neither layer.
vec3 cxSheenColor = vec3(0.0);
float cxSheenRoughness = 0.5;
float cxClearcoat = 0.0;
float cxClearcoatRoughness = 0.15;
#define CX_LAYERS 1
// ...and strands, hair or thread, which a stage may set likewise under #ifdef CX_STRANDS: how far bands across them take the
// round highlight's place, how rough the bands are, which way the strands run, in degrees from the texture's u axis toward
// its v axis, and the strength of the second band, which takes the surface's colour. A surface with strands has no sheen.
float cxStrandStrength = 0.0;
float cxStrandRoughness = 0.35;
float cxStrandAngle = 0.0;
float cxStrandSecond = 0.0;
#define CX_STRANDS 1
// ...and how much of a pixel is skin, under #ifdef CX_SKIN ahead of the same call: 0 none of it to 1, how far light spreads in
// it, and how thin the part is there, which lets a light behind it through. They start as the .mtr's too, and a GUI part has none.
float cxSkin = 0.0;
float cxSkinSoftness = 0.5;
float cxThinness = 0.0;
#define CX_SKIN 1

// ---- helpers the macros above use
int CxConBound(int bit) { return (int(uDraw[vDraw].pbr.w) & bit) != 0 ? 1 : 0; }
// (near, far, 1 - near/far) off the folded projection's own depth terms (always uEngProj, never unfolded m_proj).
vec3 CxConClip()
{
    float a = uEngProj[2][2], b = uEngProj[3][2];
    float n = b / (a + 1.0), f = b / a;
    return vec3(n, f, 1.0 - n / f);
}

// ---- the stock helpers. Colour space: cx_vanenv_f has the vec3 pair; cx_conhelp carries its other overloads.
#include "cx_conhelp.glsl"
mat4 CxConViewMat()
{
#if !defined(CX_GUI_TWIN) && !defined(CX_CAST)
    if (uCapture == 0) return uEngView;
#endif
    return CxConView(-uEyePos);
}
mat4 CxConViewInvMat()
{
#if !defined(CX_GUI_TWIN) && !defined(CX_CAST)
    if (uCapture == 0) return uEngViewInv;
#endif
    return CxConView(uEyePos);
}
// The view-projection a fragment finds itself on the screen by. On the main view uVP may leave the frame's sub-pixel
// jitter to the viewport, where a stage that projects a point to read the scene there would miss it.
mat4 CxConScreenVp()
{
#if !defined(CX_GUI_TWIN) && !defined(CX_CAST)
    if (uCapture == 0) return uEngProj * uEngView;
#endif
    return uVP;
}
mat4 CxConUnfoldMat(mat4 m)
{
#if defined(CX_GUI_TWIN) || defined(CX_CAST)
    return m;
#else
    m[0][2] = m[0][3] - 2.0 * m[0][2];
    m[1][2] = m[1][3] - 2.0 * m[1][2];
    m[2][2] = m[2][3] - 2.0 * m[2][2];
    m[3][2] = m[3][3] - 2.0 * m[3][2];
    return m;
#endif
}
mat4 CxConProjMat()
{
#if defined(CX_GUI_TWIN) || defined(CX_CAST)
    return uEngProj;
#else
    return m_vp * CxConViewInvMat();
#endif
}
void CxConFillLights()
{
    // a depth or caster twin draws outside the lit bracket -- the caster's points 8..10 hold the gather's buffers,
    // not the lights -- so its stage sees none
#ifdef CX_DEPTH_ONLY
    cxConNumLights = 0;
    return;
#endif
    uint cl = CxCluster(vDepth);
    uint n = min(CxClusterWalk(cl), uint(MAX_NUM_LIGHTS));
    cxConNumLights = int(n);
    for (uint k = 0u; k < n; k++)
    {
        uint li = uClIdx[cl * CX_CLUSTER_CAP + k];
        vec4 pr = uLights[li * 2u], cs = uLights[li * 2u + 1u];
        cxConLightPos[k] = m_view * vec4(pr.xyz, 1.0);
        cxConLightCol[k] = vec4(CxLightLinear(cs.rgb), (CxLightSlot(int(cs.w)) == -2 ? -1.0 : 1.0) * pr.w * pr.w);
        cxConLightAmb[k] = vec4(0.0);
        cxConLightAtt[k] = 0.0;
    }
}
vec2 CxConSphereUV(vec3 n)
{
    vec3 r = reflect(normalize(vPosView), n);
    float m = 2.0 * sqrt(r.x * r.x + r.y * r.y + (r.z + 1.0) * (r.z + 1.0));
    return r.xy / max(m, 1e-4) + 0.5;
}
// Display-space texFBColor reads: Alloy's scene colour snapshot holds linear HDR, while stock content expects
// display-space texels (which CxHostPost converts back to linear on exit).
#if !defined(CX_GUI_TWIN) && !defined(CX_DEPTH_ONLY)
vec4 CxTexFBColor(vec2 uv) { vec4 c = texture(uFbColor, uv); return vec4(RevertColorSpace(max(c.rgb, vec3(0.0))), c.a); }
vec4 CxTexFBColor(vec2 uv, float bias) { vec4 c = texture(uFbColor, uv, bias); return vec4(RevertColorSpace(max(c.rgb, vec3(0.0))), c.a); }
vec4 CxTexFBColorLod(vec2 uv, float lod) { vec4 c = textureLod(uFbColor, uv, lod); return vec4(RevertColorSpace(max(c.rgb, vec3(0.0))), c.a); }
vec4 CxTexFBColorFetch(ivec2 p, int lod) { vec4 c = texelFetch(uFbColor, p, lod); return vec4(RevertColorSpace(max(c.rgb, vec3(0.0))), c.a); }
#else
vec4 CxTexFBColor(vec2 uv) { return texture(texFBColor, uv); }
vec4 CxTexFBColor(vec2 uv, float bias) { return texture(texFBColor, uv, bias); }
vec4 CxTexFBColorLod(vec2 uv, float lod) { return textureLod(texFBColor, uv, lod); }
vec4 CxTexFBColorFetch(ivec2 p, int lod) { return texelFetch(texFBColor, p, lod); }
#endif
// The cut a stock stage makes on the coverage it computed: the batch's own threshold, which is the engine's
// fAlphaDiscardValue (0.2 on the cutout and blended classes, none on the rest).
#ifndef CX_CON_HAS_AlphaDiscard
void AlphaDiscard(float a) { if (uAlphaCut >= 0.0 && a <= uAlphaCut) discard; }
#endif
// A stage that inlines ApplyStandardShader calls ComputeLighting itself, and is lit at that call. Its main runs once for
// the surface it hands the call. Where all it does afterwards is add light, the call answers black, so the colour it
// ends on is its self-illumination and the deferred twin can light it. Where it edits the lit colour, main runs again
// after the lights with the call answering that colour, forward only. The translator picks (cx_core's inline_lighting);
// a stage whose call is compiled out never sets cxConLitSeen, and its colour is drawn as it leaves it.
// ponytail: a global the stage accumulates into without resetting it in main counts both runs.
#define CX_LIT_SURFACE 1
#define CX_LIT_REPLAY 2
#define CX_LIT_ADDS 3
int cxConLitRun = 0;
bool cxConLitSeen = false;
vec4 cxConLit = vec4(0.0), cxConLitPbr = vec4(0.0);
vec3 cxConLitSpec = vec3(0.0), cxConLitN = vec3(0.0), cxConLitN0 = vec3(0.0);
void CxConLitBegin(int run) { cxConLitRun = run; cxConLitSeen = false; cxConLitN0 = vFragmentNormal; }
// the surface is what the call was handed; the alpha stays the one the stage ended on, its coverage
void CxConLitEnd()
{
    if (cxConLitSeen)
    {
        if (cxConLitRun == CX_LIT_ADDS) cxSelfIllum += ApplyColorSpace(FragmentColor.rgb);
        FragmentColor.rgb = cxConLit.rgb;
        vFragmentNormal = cxConLitN;
        fSpecularity = cxConLitPbr.x; fRoughness = cxConLitPbr.y; fMetallicness = cxConLitPbr.z; fEnvMapLevel = cxConLitPbr.w;
        SpecularColor = cxConLitSpec;
    }
    cxConLit.a = FragmentColor.a;
    cxConLitRun = 0;
}
// FragmentColor holds the lit colour in display space here, and the engine's ComputeLighting leaves a linear one
void CxConLitReplay()
{
    cxConLitRun = CX_LIT_REPLAY;
    cxConLit = vec4(ApplyColorSpace(FragmentColor.rgb), FragmentColor.a);
    FragmentColor = vec4(1.0);
    vFragmentNormal = cxConLitN0;
    cxConUV = CxHostUV;
    fEnvMapLevel = CxHostMat.z;
    fOcclusion = 1.0;
}
// What Alloy does itself, after the body: shading, keyholing, fog, the view vector, the specular synthesis.
#ifndef CX_CON_HAS_ComputeLighting
void ComputeLighting(inout vec4 c, vec3 n)
{
    if (cxConLitRun == CX_LIT_REPLAY) { c.rgb = cxConLit.rgb; return; }
    if (cxConLitRun == 0 || cxConLitSeen) return;
    cxConLitSeen = true;
    cxConLit = c;
    cxConLitN = n;
    cxConLitPbr = vec4(fSpecularity, fRoughness, fMetallicness, fEnvMapLevel);
    cxConLitSpec = SpecularColor;
    if (cxConLitRun == CX_LIT_ADDS) c.rgb = vec3(0.0);
}
#endif
#ifndef CX_CON_HAS_ApplyKeyhole
void ApplyKeyhole(inout vec4 c) { }
#endif
#ifndef CX_CON_HAS_ApplyFog
void ApplyFog(inout vec3 c) { }
void ApplyFog(inout vec4 c) { }
#endif
// inc_standard's debug view, off in the shipped client (SHADER_DEBUG_MODE 0); an inlined ApplyStandardShader calls it
#ifndef CX_CON_HAS_ApplyDebugModeOutput
void ApplyDebugModeOutput(inout vec4 c) { }
#endif
#ifndef CX_CON_HAS_ApplyTargetGroundHighlighting
void ApplyTargetGroundHighlighting(inout vec4 c) { }
#endif
#ifndef CX_CON_HAS_GetTargetGroundHighlightStrength
float GetTargetGroundHighlightStrength() { return 0.0; }
#endif
#ifndef CX_CON_HAS_ApplyTargetGroundHighlight
void ApplyTargetGroundHighlight(inout vec4 c, float s) { }
#endif
#ifndef CX_CON_HAS_SetupViewToSurfaceNormal
void SetupViewToSurfaceNormal() { }
#endif
// PLT-aware texUnit0 read: on a PLT draw uTex holds the raw pair texture, so content sampling texUnit0 directly
// resolves through the palette (CxDiffuse / GuiPlt), matching vanilla's baked PLT.
#ifdef CX_GUI_TWIN
vec4 CxTexUnit0(vec2 uv) { int f = int(uGui[cxGuiRec + 13].x); return (f & 32) != 0 ? GuiPlt(cxGuiRec, f, uv) : GuiSampleTex(cxGuiRec, f, uv); }
vec4 CxTexUnit0(vec2 uv, float bias) { return CxTexUnit0(uv); }
#else
vec4 CxTexUnit0(vec2 uv) { return CxDiffuse(uTex, uv, uLodBias, vDraw); }
vec4 CxTexUnit0(vec2 uv, float bias) { return CxDiffuse(uTex, uv, bias, vDraw); }
#endif
// inc_material's rebuild of the generated material, for a stage that changes its reflectivity or its colour after the
// setup call: Alloy's synthesis again, over the reflectivity the stage left and the albedo it passes. A material that
// declares the modern vocabulary keeps what it declared.
#ifndef CX_CON_HAS_SetupSpecularity
void SetupSpecularity(vec3 c)
{
    if (CxHostMat.w > 0.5) return;
    vec4 declared = uDraw[vDraw].pbr;
    int slots = int(declared.w) & CX_CONTENT_SLOT_MASK;
    vec3 pbr = CxSynthPbr(declared.xyz, slots, fEnvMapLevel, CxHostMat.x, CxHostMat.y);
    fSpecularity = pbr.x; fRoughness = pbr.y; fMetallicness = pbr.z;
    SpecularColor = CxSpecColor(uDraw[vDraw].spc, c, pbr.z, slots);
}
#endif
#ifndef CX_CON_HAS_SetupOcclusion
void SetupOcclusion() { }
#endif
// ...and the newer generation's split of it, with the two terms it seeds: Alloy's occlusion is its own, so both read
// "unoccluded" to a stage that consults them
float fAmbientOcclusionModifier = 1.0;
float fSurfaceFadeModifier = 1.0;
#ifndef CX_CON_HAS_SetupOcclusionBase
void SetupOcclusionBase() { }
#endif
#ifndef CX_CON_HAS_SetupOcclusionFromTexture
void SetupOcclusionFromTexture(vec2 uv, sampler2D height) { }
#endif
// The tangent frame in view space: the supplied tangent rotated by m_view where the mesh carries one, else one
// built off the view-space normal (the same fallback the lit stage's normal mapping takes without a frame).
#ifndef CX_CON_HAS_SetupTSB
mat3 SetupTSB()
{
    mat3 vr = mat3(m_view);
    vec3 n = normalize(vr * (gl_FrontFacing ? vNrm : -vNrm));
    vec3 tv = vr * vTan.xyz;
    vec3 t = vTan.w != 0.0 ? normalize(tv - n * dot(n, tv))
           : normalize(abs(n.z) < 0.999 ? cross(vec3(0.0, 0.0, 1.0), n) : vec3(1.0, 0.0, 0.0));
    return mat3(t, cross(n, t) * (vTan.w < 0.0 ? -1.0 : 1.0), n);
}
#endif
// Alloy has already offset the UVs for the height map before the body runs. Both generations' signatures.
#ifndef CX_CON_HAS_DisplaceTextureCoords
void DisplaceTextureCoords(inout vec2 uv, mat3 tsb) { }
void DisplaceTextureCoords(inout vec2 uv, sampler2D height, mat3 tsb) { }
#endif
#ifndef CX_CON_HAS_CalculateEnvironmentTexCoordsCube
vec3 CalculateEnvironmentTexCoordsCube(vec3 n) { return reflect(normalize(vPosView), n); }
#endif
#ifndef CX_CON_HAS_SampleEnvironmentMapCube
vec3 SampleEnvironmentMapCube(vec3 dir, float lod) { return textureLod(uProbe, mat3(m_view_inv) * dir, lod).rgb; }
#endif
#ifndef CX_CON_HAS_CalculateEnvironmentTexCoords
vec2 CalculateEnvironmentTexCoords(vec3 n) { return CxConSphereUV(n); }
#endif
#ifndef CX_CON_HAS_SampleEnvironmentMap
vec3 SampleEnvironmentMap(vec2 uv, float lod) { return CX_ENV_GREY_LIN; }
#endif
#ifndef CX_CON_HAS_GetFog
float GetFog(float d) { return 0.0; }
#endif
#ifndef CX_CON_HAS_GetFogAlpha
float GetFogAlpha(float f) { return clamp(f, 0.0, 1.0); }
#endif
// Linear view depth off the depth buffer the engine binds as texFBDepth.
#ifndef CX_CON_HAS_GetDepth
float GetDepth(vec2 uv) { return nearClip / max(1.0 - CxGlDepth(texFBDepth, uv).x * fDepthToLinearModifier, 1e-6); }
#endif
// The fragment's own view z, which the newer generation rebuilds from gl_FragCoord: Alloy carries it exactly.
#ifndef CX_CON_HAS_GetFragmentViewZ
float GetFragmentViewZ() { return -vDepth; }
#endif
#ifndef CX_CON_HAS_GetViewZFromDepth
float GetViewZFromDepth(vec2 uv) { return -GetDepth(uv); }
#endif
// View-space position at screen UV uv and linear view depth d.
#ifndef CX_CON_HAS_GetViewPositionFromDepth
vec3 GetViewPositionFromDepth(vec2 uv, float d)
{
    vec4 w = inverse(CxConScreenVp()) * vec4(uv * 2.0 - 1.0, 0.5, 1.0);
    return mat3(m_view) * ((w.xyz - uEyePos * w.w) * d);
}
#endif
// Surface normal in view space, reconstructed from the scene depth buffer around screen UV uv.
#ifndef CX_CON_HAS_GetNormalVector
vec3 GetNormalVector(vec2 uv)
{
    vec3 c = GetViewPositionFromDepth(uv, GetDepth(uv));
    vec2 dx = vec2(vPixelSize.x, 0.0), dy = vec2(0.0, vPixelSize.y);
    vec3 rx = GetViewPositionFromDepth(uv + dx, GetDepth(uv + dx)) - c;
    vec3 lx = c - GetViewPositionFromDepth(uv - dx, GetDepth(uv - dx));
    vec3 ty = GetViewPositionFromDepth(uv + dy, GetDepth(uv + dy)) - c;
    vec3 by = c - GetViewPositionFromDepth(uv - dy, GetDepth(uv - dy));
    vec3 hx = dot(rx, rx) < dot(lx, lx) ? rx : lx;
    vec3 vy = dot(ty, ty) < dot(by, by) ? ty : by;
    vec3 n = cross(vy, hx);
    if (dot(n, c) > 0.0) n = -n;
    float l = length(n);
    return l > 1e-6 ? n / l : vec3(0.0, 0.0, 1.0);
}
#endif
