using System.Collections.Generic;
using System.Linq;
using System.Text;
using CX.Framework;

namespace CX.Alloy;

internal static partial class ContentStage
{
    /// <summary>Hand-written content stages and their one include -- the fixture <c>tools/content_stage.py</c> holds too,
    /// so the offline mirror and this translation answer to the same facts.</summary>
    internal static readonly Dictionary<string, string> Fixture = new()
    {
        ["cx_fixwide"] = "#include \"inc_standard\"\n"
                       + string.Concat(Enumerable.Range(0, 1025).Select(i => $"uniform float p{i};\n"))
                       + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                       + "    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixture"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\n#include \"cx_fixinc\"\n"
                       + "uniform float fScale = 2.0;\nuniform int iMode;\nuniform vec4 vTint;\nuniform vec3 vNever;\n"
                       + "uniform sampler2D texUnit3;\nuniform sampler2D texMask;\nvarying float fVertexHeight;\n"
                       + "in vec3 vOwnVarying;\nin vec2 vNobody;\nfloat FixHelper(float x) { return x * fScale; }\n"
                       + "void main ()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                       + "    FragmentColor.rgb *= vTint.rgb * FixHelper(fVertexHeight) + vOwnVarying + vNobody.x;\n"
                       + "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, texture2D(texUnit3, vTexCoords).r);\n}\n",
        ["cx_fixinc"] = "#ifndef FIX_INC\n#define FIX_INC\nfloat FixShared() { return 1.0; }\n#endif\n",
        ["cx_fixvs"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nuniform float fSway;\nuniform float fScale = 2.0;\n"
                     + "uniform highp mat4 m_bones[MAX_NUM_BONES];\n"
                     + "out float fVertexHeight;\nvarying vec3 vOwnVarying;\nvarying vec3 vPosView;\n"
                     + "void main()\n{\n    ApplyStandardShader();\n    fVertexHeight = (m_m * vPos).z;\n"
                     + "    vOwnVarying = (m_bones[int(vIndex.x)] * vPos).xyz * fSway;\n}\n",
        ["cx_fixpost"] = "#define KEYHOLING 0\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                       + "    SetupStandardShaderInputs();\n    float glow = 0.5, other = 1.0;\n    FragmentColor.rgb *= other;\n"
                       + "    ApplyStandardShader();\n    FragmentColor.rgb += vec3(glow) * float(numLights);\n"
                       + "    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixcutpre"] = "#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                         + "    SetupStandardShaderInputs();\n    float fAlphaFromTexture = texture2D(texUnit1, vTexCoords.xy).a;\n"
                         + "    if (fAlphaFromTexture < 0.6)\n    {\n        discard;\n    }\n    ApplyStandardShader();\n"
                         + "    gl_FragColor = vec4(FragmentColor.rgb, fAlphaFromTexture);\n}\n",
        ["cx_fixsetsglobal"] = "#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                             + "    ApplyStandardShader();\n    fRoughness = 0.5;\n    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n",
        ["cx_fixcallshelper"] = "#include \"inc_standard\"\nfloat FixAlpha() { FragmentColor.r = 0.0; return 0.5; }\nvoid main()\n{\n"
                              + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                              + "    gl_FragColor = vec4(FragmentColor.rgb, FixAlpha());\n}\n",
        ["cx_fixalphaoflit"] = "#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                             + "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, FragmentColor.g);\n}\n",
        ["cx_fixnocall"] = "#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                         + "    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n",
        ["cx_fixpostalpha"] = "#include \"inc_standard\"\nvoid ApplyAreaFlagShader() { FragmentColor.rgb *= 0.9; }\nvoid main()\n{\n"
                            + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                            + "    float fAlphaFromTexture = texture2D(texUnit1, vTexCoords.xy).a;\n"
                            + "    if (fAlphaFromTexture < 0.2) { discard; }\n    ApplyStandardShader();\n"
                            + "    ApplyAreaFlagShader();\n    gl_FragColor = vec4(FragmentColor.rgb, fAlphaFromTexture);\n}\n",
        ["cx_fixenv"] = "#define ENVIRONMENT_MAP 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                      + "    SetupStandardShaderInputs();\n    ApplyStandardShader();\n}\n",
        // A Havoc-shaped stage: its own copy of ApplyStandardShader under another name, with a glow added after the lighting.
        ["cx_fixinline"] = "#define LIGHTING 1\n#define KEYHOLING 1\n#define FOG 1\n#include \"inc_standard\"\nuniform vec4 slotM;\n"
                         + "void ApplyOwnShader(vec3 emission)\n{\n#if LIGHTING == 1\n#if FRAGMENT_LIGHTING == 1\n"
                         + "    ComputeLighting(FragmentColor, vFragmentNormal);\n#else\n    FragmentColor *= VertexColor;\n#endif\n#endif\n"
                         + "    FragmentColor.rgb += ApplyColorSpace(emission);\n#if KEYHOLING == 1\n    ApplyKeyhole(FragmentColor);\n#endif\n"
                         + "    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n#if FOG == 1\n    ApplyFog(FragmentColor);\n#endif\n"
                         + "    ApplyDebugModeOutput(FragmentColor);\n}\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                         + "    SetupStandardShaderInputs();\n    FragmentColor = vec4(slotM.rgb, 1.0);\n    ApplyOwnShader(vec3(slotM.a));\n"
                         + "    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n",
        // The same call with an edit of the lit colour after it, which only a colour that exists can take.
        ["cx_fixinlinegrade"] = "#define LIGHTING 1\n#include \"inc_standard\"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                              + "    SetupStandardShaderInputs();\n    FragmentColor = vec4(slotM.rgb, 1.0);\n"
                              + "    ComputeLighting(FragmentColor, vFragmentNormal);\n    FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);\n"
                              + "    FragmentColor.rgb *= 0.5;\n    gl_FragColor = vec4(FragmentColor.rgb, 0.5);\n}\n",
        ["cx_fixwhole"] = "void main()\n{\n    gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n",
        // The engine-named set declared the way stock content declares it: inc_uniforms' whole block, inc_sunm's
        // lone scalar, fswater's wind loop, vs_beamvol's inline m_proj.
        ["cx_fixeng"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nconst int MAX_WINDS = 128;\n"
                      + "uniform int moduleYear;\nuniform float moduleTimeIntoTransition;\nuniform int windPointSourcesCount;\n"
                      + "uniform vec3 windPointSourcesPosition[MAX_WINDS];\nuniform float windPointSourcesRadius[MAX_WINDS];\n"
                      + "uniform mat4 m_proj;\nvoid main ()\n{\n    FragmentColor = vec4(1.0);\n"
                      + "    SetupStandardShaderInputs();\n"
                      + "    float g = float(moduleYear) + moduleTimeIntoTransition + m_proj[3][3];\n"
                      + "    for (int i = 0; i < windPointSourcesCount; i++)\n"
                      + "        g += windPointSourcesRadius[i] * length(windPointSourcesPosition[i] - vPosView);\n"
                      + "    FragmentColor.rgb *= g;\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixengv"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nuniform mat4 m_proj;\nuniform float fWave;\n"
                       + "void main()\n{\n    ApplyStandardShader();\n    vPosView += vec3(0.0, 0.0, fWave);\n"
                       + "    gl_Position = m_proj * vec4(vPosView, 1.0);\n}\n",
        ["cx_fixown"] = "vec3 ApplyColorSpace(vec3 c) { return c * c; }\nvoid main()\n{\n    gl_FragColor = vec4(ApplyColorSpace(vec3(0.5)), 1.0);\n}\n",
        ["cx_fixmulti"] = "#include \"inc_standard\"\nuniform float rgbP0; uniform float rgbP1;\nvoid main()\n{\n"
                        + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                        + "    gl_FragColor = vec4(FragmentColor.rgb * (rgbP0 + rgbP1), 1.0);\n}\n",
        ["cx_fixtint"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#define ENVIRONMENT_MAP 1\n#include \"inc_standard\"\n"
                       + "uniform vec4 vDye;\nuniform vec4 vSlot;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                       + "    SetupStandardShaderInputs();\n    fEnvMapLevel = 1.0 - vDye.a;\n    vec3 c = ApplyColorSpace(vDye.rgb);\n"
                       + "#if ENVIRONMENT_MAP == 1 && SPECULAR_LIGHT != 1\n"
                       + "    c = mix(c, SampleEnvironmentMapCube(vFragmentNormal, 0.0), fEnvMapLevel);\n#endif\n"
                       + "    FragmentColor = vec4(c, 1.0);\n"
                       + "#if LIGHTING == 1 && (FRAGMENT_LIGHTING == 1 || NORMAL_MAP == 1) && SPECULAR_LIGHT == 1\n"
                       + "    SetupSpecularity(FragmentColor.rgb * materialFrontDiffuse.rgb);\n"
                       + "    if (vSlot.x > 0.0) MATERIAL_SPECULARITY_VALUE = vSlot.x;\n"
                       + "    if (vSlot.y > 0.0) MATERIAL_ROUGHNESS_VALUE = vSlot.y;\n#endif\n"
                       + "    ApplyStandardShader();\n    gl_FragColor = vec4(FragmentColor.rgb, materialFrontDiffuse.a);\n}\n",
        ["cx_fixplain"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#define NO_TEXTURE 1\n#include \"inc_standard\"\n"
                        + "uniform vec4 vDye;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                        + "    FragmentColor.rgb *= vDye.rgb;\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixcasttex2b"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\n"
                            + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                            + "    float a = texture2D(texUnit2, vTexCoords.xy).b;\n    ApplyStandardShader();\n"
                            + "    gl_FragColor = vec4(FragmentColor.rgb, a);\n}\n",
        ["cx_fixcastpre"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\n"
                          + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                          + "    FragmentColor.a = texture2D(texUnit2, vTexCoords.xy).b;\n    ApplyStandardShader();\n"
                          + "    gl_FragColor = FragmentColor;\n}\n",
        // an RGB-slot part's glow: its own self-illumination under CX_SELFILLUM ahead of the call, the stock add after it
        ["cx_fixselfillum"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nuniform vec4 slotM;\nvoid main()\n{\n"
                            + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                            + "    vec3 display = RevertColorSpace(FragmentColor.rgb);\n    FragmentColor.rgb = ApplyColorSpace(display);\n"
                            + "#ifdef CX_SELFILLUM\n    if (slotM.w > 0.0)\n        cxSelfIllum = ApplyColorSpace(display * slotM.w);\n#endif\n"
                            + "    ApplyStandardShader();\n    FragmentColor.a = 1.0;\n    if (slotM.z > 0.0)\n        FragmentColor.a = 1.0 - slotM.z;\n"
                            + "#ifndef CX_SELFILLUM\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                            + "    gl_FragColor = FragmentColor;\n}\n",
        // a sheen and a clear coat on one half of the surface, and the colour stock has where a build has neither
        ["cx_fixlayers"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                         + "    SetupStandardShaderInputs();\n#ifdef CX_LAYERS\n    if (vTexCoords.x < 0.5)\n    {\n"
                         + "        cxSheenColor = vec3(1.0, 0.25, 0.0);\n        cxSheenRoughness = 0.5;\n"
                         + "        cxClearcoat = 0.8;\n        cxClearcoatRoughness = 0.2;\n    }\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                         + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        // hair on one half of the surface, and the colour stock has where a build has no strands
        ["cx_fixstrands"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                          + "    SetupStandardShaderInputs();\n#ifdef CX_STRANDS\n    if (vTexCoords.x < 0.5)\n    {\n"
                          + "        cxStrandStrength = 1.0;\n        cxStrandRoughness = 0.4;\n"
                          + "        cxStrandAngle = 90.0;\n        cxStrandSecond = 0.5;\n    }\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                          + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        // skin where the texture says so, thinnest at one edge, and the colour stock has where a build knows no skin
        ["cx_fixskin"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                       + "    SetupStandardShaderInputs();\n#ifdef CX_SKIN\n    cxSkin = FragmentColor.a;\n    cxSkinSoftness = 0.6;\n"
                       + "    cxThinness = 1.0 - vTexCoords.x;\n#else\n    FragmentColor.rgb *= 0.5;\n#endif\n"
                       + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixglowpost"] = "#include \"inc_standard\"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                           + "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n    ApplyStandardShader();\n"
                           + "    FragmentColor.a = 1.0;\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n    gl_FragColor = FragmentColor;\n}\n",
        // a glow guarded on a capability this build does not define: both branches count, as an older build counts CX_SELFILLUM
        ["cx_fixglowunknown"] = "#include \"inc_standard\"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                              + "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n"
                              + "#ifdef CX_FUTURECAP\n    cxFutureTerm = display;\n#endif\n    ApplyStandardShader();\n"
                              + "#ifndef CX_FUTURECAP\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                              + "    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixglowelse"] = "#define LIGHTING 1\n#include \"inc_standard\"\nuniform vec4 slotM;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                           + "    SetupStandardShaderInputs();\n    vec3 display = RevertColorSpace(FragmentColor.rgb);\n"
                           + "#if LIGHTING == 1\n#if defined(CX_ALLOY)\n    cxSelfIllum = ApplyColorSpace(display * max(slotM.w, 0.0));\n#else\n"
                           + "    display *= 0.5;\n#endif\n#endif\n    ApplyStandardShader();\n"
                           + "#if !defined(CX_ALLOY)\n#if LIGHTING == 1\n    FragmentColor.rgb += display * max(slotM.w, 0.0);\n#endif\n"
                           + "#elif LIGHTING == 1\n    FragmentColor.a = 1.0;\n#endif\n"
                           + "#ifdef CX_ALLOY\n    FragmentColor.a = clamp(FragmentColor.a, 0.0, 1.0);\n#else\n    FragmentColor.rgb *= 2.0;\n#endif\n"
                           + "    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixao"] = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nuniform float aoBlend;\nvoid main()\n{\n"
                     + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                     + "#ifdef CX_AO\n    cxAo = mix(cxAo, 0.25, aoBlend);\n#endif\n"
                     + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixskyinc"] = "#ifndef FIX_SKY_INC\n#define FIX_SKY_INC\n"
                         + "vec3 FixSkySun() { return max(dot(lightAreaDiffuseDirection, vec3(0.0, 0.0, 1.0)), 0.0) * lightAreaDiffuse + lightAreaAmbient; }\n"
                         + "#endif\n",
        ["cx_fixskyv"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nuniform float fSkyScale = 1.5;\n"
                       + "varying mediump vec3 vSkyDir;\nvoid main()\n{\n"
                       + "    TransformMainCoordinates();\n    vSkyDir = normalize(vPos.xyz) * fSkyScale;\n}\n",
        ["cx_fixskyf"] = "#define SHADER_TYPE 2\n#define NO_TEXTURE 1\n#include \"inc_standard\"\n#include \"inc_fog\"\n"
                       + "#include \"cx_fixskyinc\"\nuniform float fSkyScale = 1.5;\nuniform vec4 vSkyTint = vec4(0.2, 0.4, 0.8, 1.0);\n"
                       + "uniform sampler2D texUnit10;\nuniform sampler2D texUnitNoise;\nvarying mediump vec3 vSkyDir;\n"
                       + "out vec4 outSkyCol;\nvoid main()\n{\n    FragmentColor = COLOR_WHITE;\n    SetupStandardShaderInputs();\n"
                       + "    vec3 dir = normalize(vSkyDir);\n    vec3 col = FixSkySun() * vSkyTint.rgb * fSkyScale;\n"
                       + "    if (texture0Bound == 1) col *= texture2D(texUnit0, vTexCoords.xy).rgb;\n"
                       + "    if (texture10Bound == 1) col += texture2D(texUnit10, dir.xy).rgb;\n"
                       + "    if (texNoiseBound == 1) col *= 0.9 + 0.1 * texture2D(texUnitNoise, dir.xy).r;\n"
                       + "    FragmentColor = vec4(col, 1.0);\n    ApplyStandardShader();\n    outSkyCol = FragmentColor;\n}\n",
        ["cx_fixdualinc"] = "#if SHADER_TYPE == 1\nvarying vec3 vDualCol;\nvoid main()\n{\n    ApplyStandardShader();\n    vDualCol = vec3(1.0);\n}\n"
                          + "#else\nvarying vec3 vDualCol;\nuniform float fDualDark;\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                          + "    SetupStandardShaderInputs();\n    vec4 t = texture2D(texUnit0, vTexCoords);\n    FragmentColor.rgb = t.rgb * vDualCol;\n"
                          + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n    if (fDualDark > 0.0) gl_FragColor.a = 0.9;\n}\n#endif\n",
        ["cx_fixdualv"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\n#include \"cx_fixdualinc\"\n",
        ["cx_fixdualf"] = "#define SHADER_TYPE 2\n#define NORMAL_MAP 0\n#define SPECULAR_MAP 0\n#include \"inc_standard\"\n#include \"cx_fixdualinc\"\n",
        ["cx_fixredef"] = "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#define SPECULAR_MAP 1\n"
                        + "vec2 HelperUV() { return vVertexTexCoords; }\n#define vVertexTexCoords HelperUV()\n#include \"inc_standard\"\n"
                        + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixfbv"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nvarying vec3 vRayOrigin;\nvoid main()\n{\n"
                      + "    ApplyStandardShader();\n    vRayOrigin = (m_view_inv * vec4(0.0, 0.0, 0.0, 1.0)).xyz;\n"
                      + "    gl_Position.z = -0.9999 * gl_Position.w;\n}\n",
        ["cx_fixfbf"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nvarying vec3 vRayOrigin;\nvoid main()\n{\n"
                      + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
                      + "    vec2 uv = gl_FragCoord.xy / vec2(1024.0, 768.0);\n"
                      + "    vec3 bg = texture2D(texFBColor, uv).rgb + textureLod(texFBColor, uv, 0.0).rgb"
                      + " + texelFetch(texFBColor, ivec2(gl_FragCoord.xy), 0).rgb;\n"
                      + "    float d = texture2D(texFBDepth, uv).x;\n"
                      + "    vec3 nW = mat3(m_view_inv) * vFragmentNormal;\n"
                      + "    FragmentColor = vec4(bg * max(nW.z, 0.0) + vRayOrigin * 0.0, 1.0);\n"
                      + "    gl_FragDepth = d;\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixunlitinc"] = "void mainImage(inout vec4 fragColor)\n{\n"
                           + "    float t = float(worldtimerTimeOfDay) / 1000.0;\n"
                           + "    vec2 uv = 20.0 * vPosWorld.xy / (vPosWorld.z + 100.0);\n"
                           + "    vec3 c = cos(vec3(t * 0.1) + vec3(uv, 0.0)) * 0.5 + 0.5;\n"
                           + "    fragColor = vec4(c, 1.0);\n}\n",
        ["cx_fixunlit"] = "#define SHADER_TYPE 2\n#define POSITION_WORLD 1\n#include \"inc_standard\"\n"
                        + "#include \"cx_fixunlitinc\"\nuniform lowp vec4 globalColor;\nvoid main()\n{\n"
                        + "    FragmentColor = globalColor;\n    SetupStandardShaderInputs();\n"
                        + "    ApplyStandardShader();\n    mainImage(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixunlitdir"] = "#define SHADER_TYPE 2\n#define LIGHTING 0\n#include \"inc_standard\"\n"
                           + "vec3 ProcCol(vec2 p) { return vec3(sin(p.x), cos(p.y), 0.5) * 0.5 + 0.5; }\nvoid main()\n{\n"
                           + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                           + "    vec3 col = ProcCol(vPosWorld.xy);\n    gl_FragColor = vec4(col, 1.0);\n}\n",
        ["cx_fixunlitread"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\n"
                            + "void Tint(inout vec4 fragColor) { fragColor = vec4(fragColor.rgb * 0.5, 1.0); }\nvoid main()\n{\n"
                            + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                            + "    Tint(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixunlitcond"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nuniform float fGlow;\nvoid main()\n{\n"
                            + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                            + "    if (fGlow > 0.5) { FragmentColor = vec4(1.0, 0.8, 0.2, 1.0); }\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixunlitcut"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nuniform float fFade;\n"
                           + "void Paint(out vec4 fragColor) { fragColor = vec4(1.0, 0.2, 0.8, fFade); }\nvoid main()\n{\n"
                           + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                           + "    Paint(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixshadow"] = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nuniform float rowSkin = 0.25;\n"
                         + "vec3 SampleTint(float rowSkin) { return vec3(rowSkin); }\n"
                         + "void main()\n{\n    FragmentColor = vec4(SampleTint(rowSkin), 1.0);\n"
                         + "    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                         + "    ApplyTargetGroundHighlighting(FragmentColor);\n    gl_FragColor = FragmentColor;\n}\n",
        ["cx_fixppbrace"] = "#define SHADER_TYPE 1\n#include \"inc_standard\"\n"
                          + "float Helper(float x) {\n#ifdef ALT\n    if (x > 0.0) {\n#else\n    if (x < 0.0) {\n#endif\n"
                          + "        return x;\n    }\n    return 0.0;\n}\n"
                          + "uniform sampler2D texUnit0;\nuniform sampler2D texFBColor;\nuniform sampler2D texExtra;\n"
                          + "void main()\n{\n    TransformMainCoordinates();\n"
                          + "    gl_Position.x += Helper(texture2D(texExtra, vTcIn).r + texture2D(texFBColor, vTcIn).r);\n}\n",
    };

    /// <summary>A fixture stage's text by resref, for a golden that runs one on the device; null for any other name.</summary>
    internal static string? FixtureText(string resref) => Fixture.GetValueOrDefault(resref);

    /// <summary>Off-device. Oracle: the fixtures' own text and the facts written out by hand -- which uniform takes which
    /// lane across the pair, which varying crosses it, what a declaration the environment supplies or no upload fits
    /// becomes, where main splits and what it hoists, whether the stage cuts -- never a second run of the translation.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string litFs = SlotPrograms.Gl(ProgEffect.ContentLit, log).Fs;
        Result vs = Translate("cx_fixvs", false, FixtureText, AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        check.Expect(vs.Refused == null, $"the vertex fixture was refused: {vs.Refused}");
        Result r = Translate("cx_fixture", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37, vs);
        check.Expect(r.Refused == null, $"the fixture was refused: {r.Refused}");
        if (r.Refused != null || vs.Refused != null) { log.Info("ContentStage.SelfCheck: FAILED"); return false; }
        check.Expect(vs.Params.SequenceEqual(new Param[] { new("fSway", ParamKind.Float, 0), new("fScale", ParamKind.Float, 1) }),
                     $"the vertex lanes are {string.Join(", ", vs.Params)}, not fSway/Float/0, fScale/Float/1");
        check.Expect(r.Params.SequenceEqual(new Param[] { new("fSway", ParamKind.Float, 0), new("fScale", ParamKind.Float, 1),
                                                          new("iMode", ParamKind.Int, 2), new("vTint", ParamKind.Vec4, 3) }),
                     $"the pair's lanes are {string.Join(", ", r.Params)}, not the vertex pair then iMode/Int/2, vTint/Vec4/3");
        check.Expect(r.Host.Contains("float fScale;")
                     && r.Host.Contains("fScale = (CxCpOn(1) ? CxCp(1).x : (2.0));")
                     && r.Host.Contains("CxConInitParams();"),
                     "fScale does not read the lane its vertex half took, or its default is not its own initialiser");
        check.Expect(vs.Outputs.SetEquals(["fVertexHeight", "vOwnVarying"]),
                     $"the vertex half's own varyings are {string.Join(", ", vs.Outputs)}, not fVertexHeight and vOwnVarying");
        check.Expect(vs.Host.Contains("out float fVertexHeight;") && vs.Host.Contains("out vec3 vOwnVarying;")
                     && !vs.Host.Contains("out vec3 vPosView"),
                     "a vertex half's own varying is not an output, or a stock one it redeclares kept its declaration");
        check.Expect(vs.Host.Contains("CxConBoneAt(int(vIndex.x))") && !vs.Host.Contains("mat4 m_bones")
                     && !vs.Host.Contains("CxConBoneAt(MAX_NUM_BONES)")
                     && vs.Host.Contains("void CxContentVertexMain()")
                     && vs.Host.Contains("bool CxHostVertex(CxDraw d, int id, int bb)"),
                     "m_bones[i] is not the draw's bone slice, or main is not renamed and wrapped");
        check.Expect(r.Host.Contains("#undef fVertexHeight") && r.Host.Contains("in float fVertexHeight;")
                     && r.Host.Contains("in vec3 vOwnVarying;") && r.Host.Contains("vec2 vNobody = vec2(0);"),
                     "a varying the vertex half writes does not reach the fragment half as itself, or one it does not is not zeroed");
        check.Expect(r.Host.Contains("vec3 vNever;") && r.Host.Contains("vNever = vec3(0);"),
                     "a vec3, which no .mtr upload fits, is not held at its default");
        check.Expect(r.Host.Contains("#define texMask uTex") && !r.Host.Contains("uniform sampler2D texUnit3"),
                     "a custom sampler is not unit 0, or the supplied texUnit3 kept its declaration");
        check.Expect(r.Cuts, "a coverage written after the stock opener does not take the part out of the prepass");
        check.Expect(r.Post && r.Host.Contains("void CxContentPost()") && r.Host.Contains("#define CX_CONTENT_POST 1")
                     && !r.Host.Contains("gl_FragColor"),
                     "an edit after ApplyStandardShader does not run on the lit colour, or gl_FragColor survives");
        check.Expect(r.Host.Contains("#define CX_CON_HAS_FixHelper") && r.Host.Contains("float FixShared()"),
                     "a function the stage defines is not guarded against the environment's, or its include did not resolve");
        check.Expect(r.Host.Contains("#define CX_CONTENT_PROGRAM 1") && r.Host.Contains("cxConRow = CxContentRow(vDraw);"),
                     "the region does not mark its program a content one, or does not resolve the row its lanes read");
        Result miss = Translate("cx_fixture", true, n => n == "cx_fixinc" ? null : FixtureText(n), AlloyRenderer.ContentEnvFs,
                                AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(miss.Refused != null && miss.Refused.Contains("cx_fixinc"),
                     "an include the chain cannot answer does not refuse the stage, as it fails it in the engine");
        Result post = Translate("cx_fixpost", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(post.Refused == null && post.Post && !post.Cuts && !post.SetsAlpha && post.NoKeyhole && post.ReadsLights,
                     "the post fixture does not edit the lit colour, cuts, sets alpha, keeps its keyhole, or reads no light arrays");
        check.Expect(post.Host.Contains("float cxHoist_glow;") && post.Host.Contains("cxHoist_glow = 0.5;")
                     && post.Host.Contains("float other = 1.0;") && post.Host.Contains("FragmentColor.rgb += vec3(cxHoist_glow)")
                     && post.Host.Contains("CxConFillLights();"),
                     "a local the post body reads is not hoisted and renamed, one it does not read moved, or the lights are not filled");
        // Given a material whose fragment shader changes the colour after ApplyStandardShader
        // When the shader is translated
        // Then cx.log calls it forward only, as it does today
        check.Expect(post.ForwardOnly && post.RouteNote.Contains("edits on the lit colour (forward only)") && !post.AlphaPost,
                     $"a stage that edits its lit colour routes as '{post.RouteNote}'");
        // Given a transparent material on a shader that is forward only
        // When it draws
        // Then all of it blends, as it does today
        check.Expect(!Issue.SplitsSolid(wash: 0, twin: false, decal: false, Issue.AuroraSrcAlpha, Issue.AuroraOneMinusSrcAlpha), "a pair with no twin splits");
        // Given a ground decal on a shader with a deferred twin
        // When it draws
        // Then it goes to the decal layer, as it does today, and has no solid middle
        check.Expect(!Issue.SplitsSolid(wash: 0, twin: true, decal: true, Issue.AuroraSrcAlpha, Issue.AuroraOneMinusSrcAlpha), "a ground decal splits");
        // Given an additive material on a shader with a deferred twin
        // When it draws
        // Then all of it adds, as it does today
        check.Expect(!Issue.SplitsSolid(wash: 0, twin: true, decal: false, Issue.AuroraSrcAlpha, Issue.AuroraOne), "an additive part splits");
        check.Expect(!Issue.SplitsSolid(AlloyRenderer.WashWhole, twin: true, decal: false, Issue.AuroraSrcAlpha, Issue.AuroraOneMinusSrcAlpha), "a whole wash splits");
        check.Expect(Issue.SplitsSolid(AlloyRenderer.WashSplit, twin: false, decal: false, Issue.AuroraSrcAlpha, Issue.AuroraOneMinusSrcAlpha), "a split wash stops splitting");
        check.Expect(Issue.SplitsSolid(AlloyRenderer.WashBody, twin: false, decal: false, Issue.AuroraSrcAlpha, Issue.AuroraOneMinusSrcAlpha), "a blended body draws all of itself blended");
        Result Plain(string n) => Translate(n, true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        Result global = Plain("cx_fixsetsglobal");
        check.Expect(global.Refused == null && global.ForwardOnly, "a post body writing a global beside its alpha gets a twin");
        Result helper = Plain("cx_fixcallshelper");
        check.Expect(helper.Refused == null && helper.ForwardOnly, "a post body calling the stage's own function gets a twin");
        Result ofLit = Plain("cx_fixalphaoflit");
        check.Expect(ofLit.Refused == null && ofLit.ForwardOnly, "an alpha read off the lit colour gets a twin");
        Result noCall = Plain("cx_fixnocall");
        check.Expect(noCall.Refused == null && noCall.ForwardOnly, "a stage that never asks for the lighting gets a twin");
        // A skinned part whose stage cuts on the normal map's alpha at its own literal, ahead of the lighting call:
        // the threshold is the stage's, carried through translation, so no table of coverage sources holds one for it.
        Result cutPre = Plain("cx_fixcutpre");
        check.Expect(cutPre.Refused == null && cutPre.Cuts && cutPre.Host.Contains("0.6"),
                     $"a stage's own cut threshold survives translation ('{cutPre.Refused}')");
        int body = cutPre.Host.IndexOf("void CxContentMain()", StringComparison.Ordinal);
        // from the body's own opening: the environment spliced ahead of it discards too
        int cutAt = body < 0 ? -1 : cutPre.Host.IndexOf("discard;", body, StringComparison.Ordinal);
        int postAt = body < 0 ? -1 : cutPre.Host.IndexOf("void CxContentPost()", body, StringComparison.Ordinal);
        check.Expect(cutAt > body && cutAt < postAt,
                     "a pre-apply cut lands in the body the depth and caster twins run, not the post half");
        check.Expect(cutPre.Refused == null && cutPre.AlphaPost && cutPre.SetsAlpha && !cutPre.ForwardOnly,
                     $"a pre-apply cut routes as '{cutPre.RouteNote}'");
        Result postAlpha = Plain("cx_fixpostalpha");
        check.Expect(postAlpha.Refused == null && postAlpha.Post && !postAlpha.AlphaPost && postAlpha.ForwardOnly
                     && postAlpha.SetsAlpha && postAlpha.Cuts,
                     $"a forward-only post stage that writes alpha still reports SetsAlpha and Cuts ({postAlpha.Refused ?? postAlpha.RouteNote})");
        Result envStage = Translate("cx_fixenv", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(envStage.Refused == null && envStage.Host.Contains("#define CX_CONTENT_ENVMAP 1")
                     && !r.Host.Contains("CX_CONTENT_ENVMAP"),
                     "a stage's own ENVIRONMENT_MAP 1 does not make its diffuse alpha an env level, or one without it does");
        // Given an area with characters dyed by a shader that rebuilds its own shine
        // When the shader's pair line is written to cx.log
        // Then the line does not say forward only
        Result tint = Translate("cx_fixtint", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(tint.Refused == null && GetsDeferredTwin(tint, litFs)
                     && !tint.RouteNote.Contains("forward only"),
                     $"a stage that rebuilds its shine and sets its alpha after the lighting call routes as '{tint.RouteNote}' ({tint.Refused})");
        Result whole = Translate("cx_fixwhole", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(whole.Refused == null && whole.Post && !whole.Cuts && !whole.SetsAlpha
                     && !whole.Host.Contains("#define CX_CONTENT_OWN_ALPHA 1")
                     && postAlpha.Host.Contains("#define CX_CONTENT_OWN_ALPHA 1")
                     && whole.Host.Contains("void CxContentMain()\n{\n}") && whole.Notes.Any(n => n.Contains("lights itself")),
                     "CX_CONTENT_OWN_ALPHA or whole-post routing drifted");
        Result inline = Plain("cx_fixinline");
        check.Expect(inline.Refused == null && GetsDeferredTwin(inline, litFs) && inline.AlphaPost
                     && inline.Host.Contains("#define CX_CONTENT_SELFILLUM 1") && inline.Host.Contains("    CxConLitBegin(CX_LIT_ADDS);\n    CxContentRun();"),
                     $"a stage that only adds light after its own ComputeLighting call is not deferred ({inline.Refused ?? inline.RouteNote})");
        Result grade = Plain("cx_fixinlinegrade");
        check.Expect(grade.Refused == null && grade.ForwardOnly && !grade.SelfIllum && grade.SetsAlpha
                     && grade.Host.Contains("    CxConLitReplay();\n    CxContentRun();"),
                     $"a stage that edits the colour after its own ComputeLighting call does not run again on the lit colour ({grade.Refused ?? grade.RouteNote})");
        Result mine = Translate("cx_fixown", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs,
                                "vec3 ApplyColorSpace(vec3 c) { return c; }\n", 8193, 37);
        check.Expect(mine.Refused == null && mine.Host.Contains("vec3 CxConOwn_ApplyColorSpace(vec3 c) { return c * c; }")
                     && mine.Host.Contains("vec4(CxConOwn_ApplyColorSpace(vec3(0.5)), 1.0)")
                     && !mine.Host.Contains("vec3 ApplyColorSpace(vec3 c) { return c * c; }"),
                     "a function the stage defines over one the program already has is not renamed, with its calls");
        Result wide = Translate("cx_fixwide", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(wide.Refused == null && wide.Params.Length == 1024 && wide.Params[79] == new Param("p79", ParamKind.Float, 79)
                     && wide.Notes.Any(n => n.Contains("declares more than 1024") && n.Contains("p1024")),
                     $"a 1025-uniform pair does not keep 1024 lanes and name the one held at its default: {wide.Refused ?? wide.Params.Length.ToString()}");
        Result multi = Translate("cx_fixmulti", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(multi.Refused == null
                     && multi.Params.SequenceEqual(new Param[] { new("rgbP0", ParamKind.Float, 0), new("rgbP1", ParamKind.Float, 1) }),
                     $"two uniforms on one line do not both take a lane: {multi.Refused}");
        Result engv = Translate("cx_fixengv", false, FixtureText, AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        Result eng = Translate("cx_fixeng", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37,
                               engv.Refused == null ? engv : null);
        check.Expect(engv.Refused == null && eng.Refused == null,
                     $"an engine-named fixture was refused: {engv.Refused ?? eng.Refused}");
        check.Expect(!eng.Host.Contains("uniform int moduleYear") && !eng.Host.Contains("uniform float moduleTimeIntoTransition")
                     && !eng.Host.Contains("uniform int windPointSourcesCount") && !eng.Host.Contains("[MAX_WINDS]")
                     && !eng.Host.Contains("uniform mat4 m_proj") && !engv.Host.Contains("uniform mat4 m_proj")
                     // the environment's own MAX_WINDS, and only it
                     && eng.Host.Split("const int MAX_WINDS").Length == 2,
                     "a stage's own declaration of a name the CxEngine block carries is not stripped, so it would collide");
        check.Expect(eng.Host.Contains("windPointSourcesRadius[i]") && eng.Host.Contains("m_proj[3][3]")
                     && engv.Host.Contains("m_proj * vec4(vPosView, 1.0)"),
                     "the engine-named reads do not stand as the stage wrote them");
        Result glow = Plain("cx_fixselfillum");
        check.Expect(glow.Refused == null && glow.Post && glow.AlphaPost && !glow.ForwardOnly && glow.SelfIllum
                     && !glow.RouteNote.Contains("forward only"),
                     $"a glow guarded off the lit colour routes as '{glow.RouteNote}' ({glow.Refused})");
        check.Expect(glow.Host.Contains("#define CX_CONTENT_SELFILLUM 1") && glow.Host.Contains("    cxSelfIllum = vec3(0.0);\n    fEnvMapLevel")
                     && glow.Host.Contains("cxSelfIllum = ApplyColorSpace(display * slotM.w);")
                     && !glow.Host.Contains("+= display") && !glow.Host.Contains("cxHoist_display"),
                     "the CX branch's term is not set ahead of the lights and zeroed first, or the stock glow after the call survived");
        LayersCheck(check, glow);
        StrandsCheck(check, glow);
        Result unguarded = Plain("cx_fixglowpost");
        check.Expect(unguarded.Refused == null && unguarded.ForwardOnly && !unguarded.SelfIllum
                     && !unguarded.Host.Contains("CX_CONTENT_SELFILLUM") && !unguarded.Host.Contains("    cxSelfIllum = vec3(0.0);\n    fEnvMapLevel"),
                     "an unguarded glow after the call gets a twin, or a stage that never names the term gets it");
        const string SelfIllumDefine = "#define CX_SELFILLUM 1\n";
        string staleEnv = AlloyRenderer.ContentEnvFs.Replace(SelfIllumDefine, "");
        Result stale = Translate("cx_fixselfillum", true, FixtureText, staleEnv, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(staleEnv.Length < AlloyRenderer.ContentEnvFs.Length && stale.Refused == null && stale.ForwardOnly
                     && stale.Host.Contains("#ifndef CX_SELFILLUM"),
                     "under an environment override with no CX_SELFILLUM, a stage guarded on it loses its stock branch or gets a twin");
        Result unknown = Plain("cx_fixglowunknown");
        check.Expect(unknown.Refused == null && unknown.ForwardOnly && !unknown.SelfIllum && unknown.Host.Contains("#ifndef CX_FUTURECAP")
                     && unknown.Host.Contains("#ifdef CX_FUTURECAP"),
                     "a glow guarded on a capability this build does not define loses a branch or gets a twin");
        Result other = Plain("cx_fixglowelse");
        check.Expect(other.Refused == null && other.AlphaPost && !other.ForwardOnly && other.SelfIllum
                     && !other.Host.Contains("display *= 0.5;") && !other.Host.Contains("FragmentColor.rgb *= 2.0;")
                     && !other.Host.Contains("+= display")
                     && other.Host.Contains("#if LIGHTING == 1\n    FragmentColor.a = 1.0;")
                     && other.Host.Contains("FragmentColor.a = clamp(FragmentColor.a, 0.0, 1.0);"),
                     $"#else, #elif and nested CX_ALLOY branches: '{other.RouteNote}' ({other.Refused})");
        Result ao = Plain("cx_fixao");
        check.Expect(ao.Refused == null && !ao.ForwardOnly && ao.Ao
                     && ao.Host.Contains("#define CX_CONTENT_AO 1")
                     && ao.Host.Contains("    cxAo = CxHostAo;\n    fEnvMapLevel")
                     && ao.Host.Contains("cxAo = mix(cxAo, 0.25, aoBlend);"),
                     $"a stage writing cxAo under CX_AO must stay deferred and seed cxAo from CxHostAo ({ao.Refused})");
        check.Expect(!unguarded.Ao && !unguarded.Host.Contains("CX_CONTENT_AO") && !unguarded.Host.Contains("cxAo = CxHostAo;"),
                     "a stage that never names cxAo gets CX_CONTENT_AO wiring");
        const string AoDefine = "#define CX_AO 1\n";
        string staleAoEnv = AlloyRenderer.ContentEnvFs.Replace(AoDefine, "");
        Result staleAo = Translate("cx_fixao", true, FixtureText, staleAoEnv, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(staleAoEnv.Length < AlloyRenderer.ContentEnvFs.Length && staleAo.Refused == null && !staleAo.Ao
                     && !staleAo.Host.Contains("CX_CONTENT_AO") && !staleAo.Host.Contains("cxAo = CxHostAo;")
                     && staleAo.Host.Contains("#ifdef CX_AO"),
                     "under an environment override with no CX_AO, a stage guarded on it must not emit cxAo wiring or strip the guard");
        check.Expect(StockShaped(Stock.Vs, false) && StockShaped(Stock.Fs, true) && !StockShaped(Fixture["cx_fixvs"], false)
                     && !StockShaped(Stock.Fs.Replace("#include \"inc_standard\"", "#include \"my_inc\""), true)
                     && !StockShaped(Stock.Fs.Replace("ApplyStandardShader();", "ApplyStandardShader();\n    FragmentColor.r = 1.0;"), true),
                     "a stage that adds nothing to stock is not read as stock, or one that adds an include or a line is");
        string skyHost = ShaderStages.Source(SkyStage.ShdFs);
        string skyAhead = skyHost[..skyHost.IndexOf("// $VANILLA-MAIN", System.StringComparison.Ordinal)];
        string litVs = AlloyRenderer.OwnedLitVs;
        int hostAt = litVs.IndexOf(ShaderSource.LibMark + "cx_host_v\n", System.StringComparison.Ordinal);
        Result skyV = Translate("cx_fixskyv", false, FixtureText, AlloyRenderer.ContentEnvVs, "",
                                hostAt < 0 ? litVs : litVs[..hostAt], 8193, 37, partner: "cx_fixskyf", sky: true);
        Result skyF = Translate("cx_fixskyf", true, FixtureText, AlloyRenderer.SkyEnvFs, "", skyAhead, 8193, 37,
                                skyV.Refused == null ? skyV : null, "cx_fixskyv", sky: true);
        check.Expect(skyV.Refused == null && skyF.Refused == null,
                     $"the sky fixture pair was refused: {skyV.Refused ?? skyF.Refused}");
        check.Expect(skyV.Params.SequenceEqual(new Param[] { new("fSkyScale", ParamKind.Float, 0) })
                     && skyF.Params.SequenceEqual(new Param[] { new("fSkyScale", ParamKind.Float, 0), new("vSkyTint", ParamKind.Vec4, 1) }),
                     $"sky lanes do not share fSkyScale / append vSkyTint ({string.Join(", ", skyF.Params)})");
        check.Expect(skyV.Outputs.SetEquals(["vSkyDir"]) && skyV.Host.Contains("out mediump vec3 vSkyDir;")
                     && skyF.Host.Contains("in vec3 vSkyDir;"),
                     "sky custom varying vSkyDir did not cross from VS to FS");
        check.Expect(skyV.Host.Contains("cxConV = CxConView(-uEyePos);") && !skyV.Host.Contains("uCapture == 0 ? uEngView"),
                     "sky VS half did not stay in camera-centred world space to match cx_skyenv_f");
        check.Expect(skyF.Host.Contains("void CxVanMain()") && skyF.Host.Contains("#define outSkyCol CxVanOut")
                     && skyF.Host.Contains("uniform vec4 cxSkyP0;") && skyF.Host.Contains("uniform int cxSkyOn1;")
                     && !skyF.Host.Contains("CxContentBody") && !skyF.Host.Contains("CxHostSurface"),
                     "sky FS translation did not use CxVanMain/CxVanOut or cxSkyP/On loose uniforms, or emitted content wrappers");
        Result dualV = Translate("cx_fixdualv", false, FixtureText, AlloyRenderer.ContentEnvVs, "", "", 8193, 37, partner: "cx_fixdualf");
        Result dualF = Translate("cx_fixdualf", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37,
                                 dualV.Refused == null ? dualV : null, "cx_fixdualv");
        check.Expect(dualV.Refused == null && dualF.Refused == null && dualV.Outputs.SetEquals(["vDualCol"])
                     && dualF.Post && dualF.AlphaPost && !dualF.ForwardOnly
                     && dualF.Host.Contains("void CxContentMain()") && dualF.Host.Contains("void CxContentPost()")
                     && dualF.Host.Contains("CxTexUnit0(vTexCoords)") && dualF.Host.Contains("#define CX_CONTENT_SLOT_MASK (~31 | 0)"),
                     $"dual-stage SHADER_TYPE include / texUnit0 / slot mask failed: {dualV.Refused ?? dualF.Refused}");
        Result redef = Plain("cx_fixredef");
        int helperAt = redef.Host.IndexOf("vec2 HelperUV()", System.StringComparison.Ordinal);
        int undefAt = redef.Host.IndexOf("#undef vVertexTexCoords\n#define vVertexTexCoords HelperUV()", System.StringComparison.Ordinal);
        check.Expect(redef.Refused == null && helperAt >= 0 && undefAt > helperAt
                     && redef.Host.IndexOf("#undef vVertexTexCoords\n", System.StringComparison.Ordinal) == undefAt
                     && redef.Host.Contains("#define CX_CONTENT_SLOT_MASK (~31 | 3)"),
                     $"mid-file #define vVertexTexCoords or map slot mask failed: {redef.Refused}");
        Result fbV = Translate("cx_fixfbv", false, FixtureText, AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37, partner: "cx_fixfbf");
        Result fbF = Translate("cx_fixfbf", true, FixtureText, AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37,
                               fbV.Refused == null ? fbV : null, "cx_fixfbv");
        check.Expect(fbV.Refused == null && fbF.Refused == null,
                     $"framebuffer / depth / near-plane fixture pair was refused: {fbV.Refused ?? fbF.Refused}");
        check.Expect(fbV.Host.Contains("CxConUnfoldVp(") && fbV.Host.Contains("0.5 * (gl_Position.w - gl_Position.z)")
                     && fbV.Host.Contains("cxConV = "),
                     "vertex wrapper did not unfold/refold gl_Position.z or establish camera view matrix");
        check.Expect(fbF.WritesDepth && fbF.ForwardOnly
                     && fbF.RouteNote.Contains("writes its own depth (forward only)")
                     && !r.WritesDepth && !r.Host.Contains("CX_CONTENT_FRAGDEPTH"),
                     "gl_FragDepth write did not mark WritesDepth/ForwardOnly/RouteNote or leaked into non-depth stage");
        check.Expect(fbF.Host.Contains("CxTexFBColor(uv)") && fbF.Host.Contains("CxTexFBColorLod(uv, 0.0)")
                     && fbF.Host.Contains("CxTexFBColorFetch(ivec2(gl_FragCoord.xy), 0)")
                     && fbF.Host.Contains("CxGlDepth(texFBDepth, uv)")
                     && fbF.Host.Contains("float cxContentFragDepth = -1.0;")
                     && fbF.Host.Contains("cxContentFragDepth = d;")
                     && fbF.Host.Contains("#define CX_CONTENT_FRAGDEPTH 1")
                     && !fbF.Host.Contains("gl_FragDepth")
                     && fbF.Host.Contains("mat3 cxConViewR = mat3(m_view);")
                     && fbF.Host.Contains("vFragmentNormal = cxConViewR * vFragmentNormal;")
                     && fbF.Host.Contains("mat3 cxConViewInvR = mat3(m_view_inv);")
                     && fbF.Host.Contains("vFragmentNormal = cxConViewInvR * vFragmentNormal;"),
                     "texFBColor/texFBDepth/gl_FragDepth/view-space normal rewrites failed");
        string synth = ShaderSource.Get("cx_ownlit_synth.glsl"), tail = ShaderSource.Get("cx_ownlit_tail.glsl");
        int synthMain = synth.IndexOf("void main()", System.StringComparison.Ordinal);
        int synthInit = synthMain >= 0 ? synth.IndexOf("gl_FragDepth = gl_FragCoord.z;", synthMain, System.StringComparison.Ordinal) : -1;
        int firstViz = synthMain >= 0 ? synth.IndexOf("if (uViz ==", synthMain, System.StringComparison.Ordinal) : -1;
        check.Expect(synthInit > synthMain && synthInit < firstViz
                     && synth.Contains("clamp(1.0 - cxContentFragDepth, 0.0, 1.0)")
                     && tail.Contains("clamp(1.0 - cxContentFragDepth, 0.0, 1.0)"),
                     "CX_CONTENT_FRAGDEPTH must initialize gl_FragDepth before early returns and clamp custom depth writes to [0, 1]");
        Result unlit = Plain("cx_fixunlit");
        check.Expect(unlit.Refused == null && unlit.Post && unlit.UnlitPost && !unlit.AlphaPost && !unlit.ForwardOnly
                     && unlit.SetsAlpha && !unlit.Cuts && GetsDeferredTwin(unlit, litFs)
                     && unlit.Host.Contains("#define CX_CONTENT_UNLIT_POST 1")
                     && unlit.Host.Contains("#define CX_CONTENT_OWN_ALPHA 1"),
                     $"an inout helper that overwrites FragmentColor without reading it routes as '{unlit.RouteNote}' ({unlit.Refused})");
        Result unlitDir = Plain("cx_fixunlitdir");
        check.Expect(unlitDir.Refused == null && unlitDir.Post && unlitDir.UnlitPost && !unlitDir.ForwardOnly
                     && unlitDir.SetsAlpha && !unlitDir.Cuts && GetsDeferredTwin(unlitDir, litFs),
                     $"a direct post overwrite of gl_FragColor without reading FragmentColor routes as '{unlitDir.RouteNote}' ({unlitDir.Refused})");
        Result unlitRead = Plain("cx_fixunlitread");
        check.Expect(unlitRead.Refused == null && unlitRead.Post && !unlitRead.UnlitPost && unlitRead.ForwardOnly
                     && !unlitRead.Host.Contains("CX_CONTENT_UNLIT_POST"),
                     $"an inout helper that reads fragColor before writing it must stay forward-only ({unlitRead.RouteNote})");
        Result unlitCond = Plain("cx_fixunlitcond");
        check.Expect(unlitCond.Refused == null && unlitCond.Post && !unlitCond.UnlitPost && unlitCond.ForwardOnly
                     && !unlitCond.Host.Contains("CX_CONTENT_UNLIT_POST"),
                     $"a conditional post overwrite must stay forward-only ({unlitCond.RouteNote})");
        Result unlitCut = Plain("cx_fixunlitcut");
        check.Expect(unlitCut.Refused == null && unlitCut.Post && unlitCut.UnlitPost && !unlitCut.ForwardOnly
                     && unlitCut.SetsAlpha && unlitCut.Cuts,
                     $"an unlit post overwrite with non-1.0 alpha must mark Cuts as well as SetsAlpha ({unlitCut.RouteNote})");
        // VertexPrimitiveFlat::SetupArrays binds .mdl colors (+0x29c, VDO 0x80) to vCustomColor and static lighting
        // (+0x90, VDO 0x01) to vColor; both default to (0, 0, 0, 1) when disabled.
        string envV = AlloyRenderer.ContentEnvVs;
        check.Expect(envV.Contains("#define vCustomColor aPaint", System.StringComparison.Ordinal)
                     && envV.Contains("#define vColor COLOR_BLACK", System.StringComparison.Ordinal)
                     && !envV.Contains("#define vCustomColor COLOR_WHITE", System.StringComparison.Ordinal)
                     && !envV.Contains("#define vColor aPaint", System.StringComparison.Ordinal),
                     "cx_content_v must map vCustomColor to aPaint (.mdl colors) and vColor to COLOR_BLACK");
        const string VColStage = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nattribute vec4 vCustomColor;\n"
                               + "attribute vec4 vColor;\nvarying float fWind;\nvoid main()\n{\n    ApplyStandardShader();\n"
                               + "    fWind = vCustomColor.r + vColor.r;\n}\n";
        Result vcol = Translate("cx_sc_vcol", false, n => n == "cx_sc_vcol" ? VColStage : null,
                                AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        check.Expect(vcol.Refused == null && !vcol.Host.Contains("attribute vec4 vCustomColor")
                     && !vcol.Host.Contains("attribute vec4 vColor")
                     && vcol.Host.Contains("fWind = vCustomColor.r + vColor.r;")
                     && !vcol.Notes.Any(n => n.Contains("vCustomColor") || n.Contains("vColor")),
                     $"vertex stage reading vCustomColor/vColor failed translation: {vcol.Refused}");
        // UV sets 1..3: StaticUv/SkinnedUv carry aUV1..3 at locations 11..13, while Static/Skinned read (0, 0) via FeatW.
        check.Expect(envV.Contains("#define vTcIn1 (CxConHasUvSets ? aUV1 : vec2(0.0))", System.StringComparison.Ordinal)
                     && envV.Contains("#define vTcIn2 (CxConHasUvSets ? aUV2 : vec2(0.0))", System.StringComparison.Ordinal)
                     && envV.Contains("#define vTcIn3 (CxConHasUvSets ? aUV3 : vec2(0.0))", System.StringComparison.Ordinal)
                     && !envV.Contains("#define vTcIn1 aUV", System.StringComparison.Ordinal)
                     && !envV.Contains("#define vTcIn2 aUV", System.StringComparison.Ordinal)
                     && !envV.Contains("#define vTcIn3 aUV", System.StringComparison.Ordinal),
                     "cx_content_v must map vTcIn1..3 to aUV1..3 gated on CxConHasUvSets, never UV0");
        const string MultiUvVs = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nattribute vec2 vTcIn1;\n"
                               + "attribute vec2 vTcIn2;\nattribute vec2 vTcIn3;\nvarying vec3 vMask;\nvoid main()\n{\n"
                               + "    vMask = vec3(vTcIn1.x, vTcIn2.x, vTcIn3.x);\n    ApplyStandardShader();\n}\n";
        Result multiUv = Translate("cx_sc_multiuv", false, n => n == "cx_sc_multiuv" ? MultiUvVs : null,
                                   AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        check.Expect(multiUv.Refused == null && !multiUv.Host.Contains("attribute vec2 vTcIn")
                     && multiUv.Host.Contains("vMask = vec3(vTcIn1.x, vTcIn2.x, vTcIn3.x);")
                     && !multiUv.Notes.Any(n => n.Contains("vTcIn")),
                     $"vertex stage reading vTcIn1..3 failed translation: {multiUv.Refused}");
        // #ifndef MATERIAL_SPECULAR_COLOR_VALUE before inc_standard must not be shadowed by cx_vanenv_defs,
        // and dead #ifdef branches guarding gl_FragDepth must not force forward-only routing.
        const string SpecAndDeadDepthFs = "uniform float wmSpec;\n#define SHADER_TYPE 2\n#define LIGHTING 1\n"
            + "#ifndef MATERIAL_SPECULAR_COLOR_VALUE\n#define MATERIAL_SPECULAR_COLOR_VALUE vec3(clamp(wmSpec, 0.0, 1.0))\n#endif\n"
            + "#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
            + "    ApplyStandardShader();\n    if (FragmentColor.a <= 0.001) discard;\n    FragmentColor.a = 1.0;\n"
            + "#ifdef WM_TYPE0_DEPTH_SNAPSHOT\n    gl_FragDepth = 0.5;\n#endif\n    gl_FragColor = FragmentColor;\n}\n";
        Result specDead = Translate("cx_sc_specdead", true, n => n == "cx_sc_specdead" ? SpecAndDeadDepthFs : null,
                                    AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        int undefMatBefore = specDead.Host.IndexOf("#undef MATERIAL_SPECULAR_COLOR_VALUE\n", System.StringComparison.Ordinal);
        int stageGuardAt = specDead.Host.IndexOf("#ifndef MATERIAL_SPECULAR_COLOR_VALUE\n", System.StringComparison.Ordinal);
        int undefMatAfter = specDead.Host.LastIndexOf("#undef MATERIAL_SPECULAR_COLOR_VALUE\n", System.StringComparison.Ordinal);
        int restoreVanillaAt = specDead.Host.LastIndexOf("#define MATERIAL_SPECULAR_COLOR_VALUE SpecularColor", System.StringComparison.Ordinal);
        check.Expect(specDead.Refused == null && undefMatBefore >= 0 && stageGuardAt > undefMatBefore
                     && undefMatAfter > stageGuardAt && restoreVanillaAt > undefMatAfter
                     && !specDead.WritesDepth && specDead.AlphaPost && !specDead.ForwardOnly
                     && !specDead.Host.Contains("CX_CONTENT_FRAGDEPTH"),
                     $"#ifndef MATERIAL_SPECULAR_COLOR_VALUE or dead #ifdef gl_FragDepth translation failed "
                     + $"(refused={specDead.Refused}, writesDepth={specDead.WritesDepth}, alphaPost={specDead.AlphaPost}, fwd={specDead.ForwardOnly})");
        Result liveDepth = Translate("cx_sc_livedepth", true,
                                     n => n == "cx_sc_livedepth" ? "#define WM_TYPE0_DEPTH_SNAPSHOT 1\n" + SpecAndDeadDepthFs : null,
                                     AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(liveDepth.Refused == null && liveDepth.WritesDepth && liveDepth.ForwardOnly
                     && liveDepth.Host.Contains("CX_CONTENT_FRAGDEPTH"),
                     $"live #ifdef gl_FragDepth must still mark WritesDepth and ForwardOnly ({liveDepth.Refused})");
        // A post body whose overwrite calls down a 6,000-function chain: the chain's depth costs the reader walk no
        // stack. Oracle: the last link is written here to read the lit colour, or not to.
        static string Chain(string last)
        {
            var sb = new StringBuilder("#define SHADER_TYPE 2\n#include \"inc_standard\"\n");
            sb.Append("float c6000() { return ").Append(last).Append("; }\n");
            for (int i = 5999; i >= 0; i--) sb.Append("float c").Append(i).Append("() { return c").Append(i + 1).Append("(); }\n");
            return sb.Append("void main()\n{\n    ApplyStandardShader();\n    gl_FragColor = vec4(c0());\n}\n").ToString();
        }
        string chainRead = Chain("gl_FragColor.r"), chainOwn = Chain("0.5");
        Result deepRead = Translate("cx_sc_deep", true, n => n == "cx_sc_deep" ? chainRead : null,
                                    AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        Result deepOwn = Translate("cx_sc_deep", true, n => n == "cx_sc_deep" ? chainOwn : null,
                                   AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(deepRead.Refused == null && deepRead.Post && !deepRead.UnlitPost
                     && deepOwn.Refused == null && deepOwn.Post && deepOwn.UnlitPost,
                     $"a 6,000-deep call chain is not read to its end (reads lit: unlit={deepRead.UnlitPost} {deepRead.Refused}; "
                     + $"own colour: unlit={deepOwn.UnlitPost} {deepOwn.Refused})");
        string big = "#define SHADER_TYPE 2\n#include \"inc_standard\"\n// " + new string('x', 1 << 19)
                   + "\nvoid main()\n{\n    ApplyStandardShader();\n}\n";
        Result oversize = Translate("cx_sc_big", true, n => n == "cx_sc_big" ? big : null,
                                    AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(oversize.Refused != null && oversize.Refused.Contains("characters"),
                     $"a stage over half a million characters is not refused ({oversize.Refused})");
        const string LayerStage = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nvoid main()\n{\n    ApplyStandardShader();\n"
                                + "    gl_Layer = 3;\n}\n";
        Result layer = Translate("cx_sc_layer", false, n => n == "cx_sc_layer" ? LayerStage : null,
                                 AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        Result layerNote = Translate("cx_sc_layer", false, n => n == "cx_sc_layer" ? LayerStage.Replace("    gl_Layer = 3;", "    // gl_Layer") : null,
                                     AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        check.Expect(layer.Refused != null && layer.Refused.Contains("gl_Layer") && layerNote.Refused == null,
                     $"a vertex stage writing gl_Layer is not refused, or one naming it in a comment is ({layer.Refused} / {layerNote.Refused})");
        Hostile(check);
        // Helper parameter shadowing a custom uniform name must not macro-expand into a syntax error, and
        // ApplyTargetGroundHighlighting must be provided as a guarded stub by cx_content_f when no server
        // inc_target.shd preceded it, and suppressed via CX_CON_HAS_* when one already defined it ahead.
        Result shadow = Plain("cx_fixshadow");
        check.Expect(shadow.Refused == null
                     && shadow.Host.Contains("float rowSkin;")
                     && shadow.Host.Contains("vec3 SampleTint(float rowSkin)")
                     && !shadow.Host.Contains("#define rowSkin ")
                     && shadow.Host.Contains("void ApplyTargetGroundHighlighting(inout vec4 c)"),
                     $"parameter-shadowing or target-highlight stub check failed: {shadow.Refused}");
        const string SplicedTargetAhead = "vec3 ApplyColorSpace(vec3 c) { return c; }\n"
                                        + "vec3 RevertColorSpace(vec3 c) { return c; }\n"
                                        + "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) {}\n";
        Result withTarget = Translate("cx_fixture", true, FixtureText, AlloyRenderer.ContentEnvFs,
                                      AlloyRenderer.VanillaEnvDefs, SplicedTargetAhead, 8193, 37);
        check.Expect(withTarget.Refused == null
                     && withTarget.Host.Contains("#define CX_CON_HAS_ApplyTargetGroundHighlighting\n")
                     && !withTarget.Host.Contains("#define CX_CON_HAS_ApplyColorSpace\n")
                     && !withTarget.Host.Contains("#define CX_CON_HAS_RevertColorSpace\n"),
                     $"spliced inc_target ahead must guard ApplyTargetGroundHighlighting without suppressing color-space overloads: {withTarget.Refused}");
        // Unbalanced braces across #ifdef/#else must not prevent subsequent uniform sampler declarations from
        // being stripped, and vertex stages must map unknown sampler2D to CxConUnit(0) (not fragment-only uTex).
        Result ppv = Translate("cx_fixppbrace", false, FixtureText, AlloyRenderer.ContentEnvVs, "", "", 8193, 37);
        check.Expect(ppv.Refused == null
                     && !ppv.Host.Contains("uniform sampler2D texUnit0")
                     && !ppv.Host.Contains("uniform sampler2D texFBColor")
                     && ppv.Host.Contains("#define texExtra CxConUnit(0)")
                     && !ppv.Host.Contains("#define texExtra uTex"),
                     $"#ifdef/#else brace drift or vertex texFBColor/sampler2D rewrite failed: {ppv.Refused}");
        log.Info(check.Ok ? "ContentStage.SelfCheck: passed" : "ContentStage.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Does a pair with this fragment half fill the G-buffer on the lit stage of <paramref name="litFs"/>?</summary>
    internal static bool GetsDeferredTwin(Result r, string litFs) => !r.ForwardOnly && litFs.Contains("CxGbufWrite(g)", StringComparison.Ordinal);

    /// <summary>Server text the translation must survive. Oracle: the text read by hand. What each of its scans answers on text
    /// a server never ends is <c>cx_core</c>'s own tests'.</summary>
    private static void Hostile(Checker check)
    {
        // a constructor the text ends inside, its last comma the last character: no last argument to read
        const string Open = "gl_FragColor = vec4(0.0, 0.0,";
        Result open = Translate("cx_sc_open", true, n => n == "cx_sc_open" ? "#define SHADER_TYPE 2\n#include \"inc_standard\"\n"
                                + "void main()\n{\n    ApplyStandardShader();\n    " + Open : null,
                                AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(open.Refused == null || !open.Refused.Contains("did not translate", StringComparison.Ordinal),
                     $"a stage ending inside a constructor is read, not thrown on ({open.Refused})");
    }

    /// <summary>The shape of the bif's own <c>vslit_nm</c>/<c>fslit_nm</c>, hand-written. The oracle for every
    /// stock-shape verdict, <see cref="ContentPrograms.StockPair"/>'s included.</summary>
    internal static class Stock
    {
        internal const string Vs = "// header\n#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n#include \"inc_standard\"\n"
                                 + "void main ()\n{\n    ApplyStandardShader();\n}\n";
        internal const string Fs = "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nvoid main ()\n{\n"
                                 + "    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n"
                                 + "    gl_FragColor = FragmentColor;\n}\n";
    }
}
