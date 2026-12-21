// Whole-stage vanilla fragment sky environment: spliced ahead of a hosted sky's customShaderFS inside cx_sky_fs
// (under // $VANILLA-SKY). cx_sky_f.glsl already includes cx_stageenv.glsl (cx_envblk.glsl, ApplyColorSpace,
// RevertColorSpace, COLOR_WHITE, PI, GAMMA_CORRECTION, texture2D, textureCube, calendar/weather/wind macros) and
// cx_pass.glsl (uAreaAmbient, uAreaDiffuse, uAreaDir, uAtten), and defines texUnit0, vTexCoords, vVertexTexCoords,
// vPosWorld, m_view_inv, and VertexColor.

#define mediump
#define lowp
#define highp
#define MAX_NUM_LIGHTS 32
#define MAX_NUM_BONES 64
#define SHADER_TYPE 2
#define FRAGMENT_LIGHTING 0
#define SHADER_QUALITY_MODE 2
#define KEYHOLING_ENABLED 0
#define SHADER_DEBUG_MODE 0
#define NO_DISCARD 0
#define POSTPROCESSING_TYPES_ENABLED 0
#define POSITION_WORLD 1
#define POSITION_VIEW 0
#define LIGHTING 0
#define FOG 0
#define KEYHOLING 0
#define VERTEX_COLOR 0
#define varying in
#define attribute in
#define COLOR_BLACK vec4(0.0, 0.0, 0.0, 1.0)
#define COLOR_GREY vec4(0.5, 0.5, 0.5, 1.0)
#define COLOR_RED vec4(1.0, 0.0, 0.0, 1.0)
#define COLOR_GREEN vec4(0.0, 1.0, 0.0, 1.0)
#define COLOR_BLUE vec4(0.0, 0.0, 1.0, 1.0)
#define COLOR_MAGENTA vec4(1.0, 0.0, 1.0, 1.0)
#define COLOR_YELLOW vec4(1.0, 1.0, 0.0, 1.0)
#define COLOR_CYAN vec4(0.0, 1.0, 1.0, 1.0)
#define CX_GAMMA $SRGB$
#define NWAREA_FLAG_INTERIOR 1
#define NWAREA_FLAG_UNDERGROUND 2
#define NWAREA_FLAG_NATURAL 4

uniform mat4 uVP;
uniform vec4 globalColor;
uniform vec3 uKeyholeDia;
uniform vec2 uKeyholeCam;
uniform vec3 uPixel;
uniform int uSkyTexMask;
uniform int uSkyNoiseBound;
uniform sampler2D texUnit1;
uniform sampler2D texUnit2;
uniform sampler2D texUnit3;
uniform sampler2D texUnit4;
uniform sampler2D texUnit5;
uniform sampler2D texUnit6;
uniform sampler2D texUnit7;
uniform sampler2D texUnit8;
uniform sampler2D texUnit9;
uniform sampler2D texUnit10;
uniform sampler2D texUnitNoise;
uniform samplerCube uProbe;

#include "cx_conhelp.glsl"

// Varyings & coordinates off cx_sky_f's vWorld / vUV
#define vPosView (vWorld - uEyePos)
#define vVertexNormal (normalize(vWorld - uEyePos))
#define vVertexTangent (vec3(1.0, 0.0, 0.0))
#define fTextureHandedness 1.0
#define fFogFragCoord length(vWorld - uEyePos)
#define vVertexTexCoordsEnvironment (CxSkySphereUV(vVertexNormal))
#define vVertexTexCoordsEnvironmentCube (reflect(normalize(vWorld - uEyePos), vVertexNormal))
#define fVertexHeight (vWorld.z)
#define fFragCamOffset 0.0

// Matrices (m_view_inv is uViewInv in cx_sky_f; m_proj is uEngProj in cx_envblk)
#define m_view (CxConView(-uEyePos))
#define m_m mat4(1.0)
#define m_mv (CxConView(-uEyePos))
#define m_mvp uVP
#define m_normal mat3(1.0)
#define m_vp uVP
#define m_vp_inv (inverse(uVP))
#define m_proj_inv (inverse(m_proj))
#define m_texture mat4(1.0)

// Texture unit bound flags (bits 0..10 in uSkyTexMask; noise in uSkyNoiseBound)
#define CxSkyBound(k) ((uSkyTexMask & (1 << (k))) != 0 ? 1 : 0)
#define texture0Bound CxSkyBound(0)
#define texture1Bound CxSkyBound(1)
#define texture2Bound CxSkyBound(2)
#define texture3Bound CxSkyBound(3)
#define texture4Bound CxSkyBound(4)
#define texture5Bound CxSkyBound(5)
#define texture6Bound CxSkyBound(6)
#define texture7Bound CxSkyBound(7)
#define texture8Bound CxSkyBound(8)
#define texture9Bound CxSkyBound(9)
#define texture10Bound CxSkyBound(10)
#define texNoiseBound uSkyNoiseBound
#define texUnitEnvCube uProbe
#define texEnvCubeBound 0
#define envMapCube 1
#define texUnitEnv uTex
#define texEnvBound 0
#define texFBColor uTex
#define texFBDepth uTex
#define texFBColorBound 0
#define texFBDepthBound 0

// Material & draw terms
#define materialFrontAmbient COLOR_WHITE
#define materialFrontDiffuse globalColor
#define materialFrontSpecular COLOR_WHITE
#define materialFrontEmissive vec4(0.0, 0.0, 0.0, 1.0)
#define materialFrontShininess 0.0
#define frontLightModelProductSceneColor vec4(0.0, 0.0, 0.0, 1.0)
#define fAlphaDiscardValue 0.0
#define blendMode 0
#define subvariant 0
#define skinmesh 0
#define keyholeCanDissolve 0
#define keyholeDiameterMin (uKeyholeDia.x)
#define keyholeDiameterMax (uKeyholeDia.y)
#define keyholeMinZOffset (uKeyholeDia.z)
#define bboxMin vec3(0.0)
#define bboxMax vec3(0.0)
#define DisplacementOffset 0.0

// Area & fallback light terms (from cx_pass.glsl)
#define numLights 0
#define lightAreaAmbient uAreaAmbient
#define lightAreaDiffuse uAreaDiffuse
#define lightAreaDiffuseDirection uAreaDir
#define staticLighting 0
#define FragmentLighting 0
#define GammaCorrection 1
#define lightCutoffRangeMultiplier 1.0
#define lightFalloffFactor (uAtten.y)
#define lightMaxIntensityInv (uAtten.x)
#define lightAmbient cxConLight4
#define lightDiffuse cxConLight4
#define lightPosition cxConLight4
#define lightColor cxConLight4
#define lightQuadraticAtten cxConLight1
vec4 cxConLight4[MAX_NUM_LIGHTS];
float cxConLight1[MAX_NUM_LIGHTS];

// Fog, camera & screen terms
#define fogParams uFogParams
#define fogEnabled (uFogParams.x)
#define fogStart (uFogParams.y)
#define fogEnd (uFogParams.z)
#define fogInvEndMinusStart (uFogParams.w)
#define playerCameraDist (uKeyholeCam.x)
#define cameraPitch (uKeyholeCam.y)
#define cameraYaw 0.0
#define cameraViewAngle 0.0
#define cameraDialogState 0
#define playerOrientation vec3(0.0)
#define playerInCutscene 0
#define pixelParams uPixel
#define screenParams (vec2(1.0) / max(uPixel.xy, vec2(1e-6)))
#define clipParams (CxSkyClip())
#define screenWidth (screenParams.x)
#define screenHeight (screenParams.y)
#define vPixelSize (uPixel.xy)
#define invScreenWidth (uPixel.x)
#define invScreenHeight (uPixel.y)
#define fAspectRatio (uPixel.z)
#define nearClip (clipParams.x)
#define farClip (clipParams.y)
#define fDepthToLinearModifier (clipParams.z)
#define fFOV (2.0 * atan(uEngProj[1][1] > 1e-4 ? 1.0 / uEngProj[1][1] : 0.414214))
#define particleSoftness 0.0
#define projectionSource vec4(0.0)
#define projectionWorldZClip 0.0

// Material/standard globals (inc_standard / inc_material vocabulary)
float fRoughness, fSpecularity, fMetallicness;
vec3 SpecularColor;
float fEnvMapLevel = 0.0;
float fOcclusion = 1.0;
vec3 vFragmentNormal = vec3(0.0, 0.0, 1.0);
vec3 vSurfaceNormal = vec3(0.0, 0.0, 1.0);
vec3 vViewToSurface_n = vec3(0.0, 0.0, -1.0);
float fAmbientOcclusionModifier = 1.0;
float fSurfaceFadeModifier = 1.0;
#define MATERIAL_ROUGHNESS_VALUE fRoughness
#define MATERIAL_SPECULARITY_VALUE fSpecularity
#define MATERIAL_METALLICNESS_VALUE fMetallicness
#define MATERIAL_SPECULAR_COLOR_VALUE SpecularColor

vec3 CxSkyClip()
{
    float a = m_proj[2][2], b = m_proj[3][2];
    float n = abs(a + 1.0) > 1e-6 ? b / (a + 1.0) : 0.1;
    float f = abs(a) > 1e-6 ? b / a : 1000.0;
    return vec3(n, f, abs(f) > 1e-6 ? 1.0 - n / f : 1.0);
}
vec2 CxSkySphereUV(vec3 n)
{
    vec3 r = reflect(normalize(vWorld - uEyePos), n);
    float m = 2.0 * sqrt(r.x * r.x + r.y * r.y + (r.z + 1.0) * (r.z + 1.0));
    return r.xy / max(m, 1e-4) + 0.5;
}

#ifndef CX_CON_HAS_AlphaDiscard
void AlphaDiscard(float a) { if (a <= 0.0) discard; }
#endif
#ifndef CX_CON_HAS_ComputeLighting
void ComputeLighting(inout vec4 c, vec3 n) { }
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
#ifndef CX_CON_HAS_SetupViewToSurfaceNormal
void SetupViewToSurfaceNormal() { vViewToSurface_n = normalize(vWorld - uEyePos); }
#endif
#ifndef CX_CON_HAS_SetupSpecularity
void SetupSpecularity(vec3 c) { }
#endif
#ifndef CX_CON_HAS_SetupOcclusion
void SetupOcclusion() { }
#endif
#ifndef CX_CON_HAS_SetupOcclusionBase
void SetupOcclusionBase() { }
#endif
#ifndef CX_CON_HAS_SetupOcclusionFromTexture
void SetupOcclusionFromTexture(vec2 uv, sampler2D height) { }
#endif
#ifndef CX_CON_HAS_SetupTSB
mat3 SetupTSB()
{
    vec3 n = vVertexNormal;
    vec3 t = normalize(abs(n.z) < 0.999 ? cross(vec3(0.0, 0.0, 1.0), n) : vec3(1.0, 0.0, 0.0));
    return mat3(t, cross(n, t), n);
}
#endif
#ifndef CX_CON_HAS_DisplaceTextureCoords
void DisplaceTextureCoords(inout vec2 uv, mat3 tsb) { }
void DisplaceTextureCoords(inout vec2 uv, sampler2D height, mat3 tsb) { }
#endif
#ifndef CX_CON_HAS_CalculateEnvironmentTexCoordsCube
vec3 CalculateEnvironmentTexCoordsCube(vec3 n) { return reflect(normalize(vWorld - uEyePos), n); }
#endif
#ifndef CX_CON_HAS_SampleEnvironmentMapCube
vec3 SampleEnvironmentMapCube(vec3 dir, float lod) { return textureLod(uProbe, dir, lod).rgb; }
#endif
#ifndef CX_CON_HAS_CalculateEnvironmentTexCoords
vec2 CalculateEnvironmentTexCoords(vec3 n) { return CxSkySphereUV(n); }
#endif
#ifndef CX_CON_HAS_SampleEnvironmentMap
vec3 SampleEnvironmentMap(vec2 uv, float lod) { return ApplyColorSpace(vec3(0.5)); }
#endif
#ifndef CX_CON_HAS_GetFog
float GetFog(float d) { return 0.0; }
#endif
#ifndef CX_CON_HAS_GetDepth
float GetDepth(vec2 uv) { return farClip; }
#endif
#ifndef CX_CON_HAS_GetFragmentViewZ
float GetFragmentViewZ() { return -farClip; }
#endif
#ifndef CX_CON_HAS_GetViewZFromDepth
float GetViewZFromDepth(vec2 uv) { return -farClip; }
#endif
