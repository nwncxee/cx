//=============================================================================
//
// cx_se_luts.glsl
//
// Readers for the atmosphere's look-up images, shared by every stage of the
// sky engine. A pass that WRITES one of them defines CX_SE_WRITING_<X>
// before including this file, so that image is declared there as an image and
// not here as a sampler (one name, one kind, per program).
//
//   skyTrans  transmittance to the top of the air      (cx_se_trans)
//   skyMulti  multiple-scattering transfer, Hillaire    (cx_se_multi)
//   skyView   the sky's radiance by direction           (cx_se_view)
//   skyConst  the frame's few scalars and colours       (cx_se_const)
//=============================================================================

#ifndef CX_SE_LUTS
#define CX_SE_LUTS

#include "cx_se_lib.glsl"

// skyConst texels: what each holds (relative radiance unless said).
const int SKYC_SUN_EYE = 0;     // the sun's light at the viewer (.a = sun elevation)
const int SKYC_MOON_EYE = 1;    // Selune's light at the viewer, dimmed by the air in grey (.a = moon elevation)
const int SKYC_AMBIENT = 2;     // irradiance from the upper sky hemisphere
const int SKYC_HORIZON = 3;     // mean radiance along the horizon
const int SKYC_FRAME = 4;       // (exposure, SkyDayness, SkyStarNight, eclipse cover)
const int SKYC_SUN_CLOUD = 5;   // the sun's light at mid-cloud height
const int SKYC_MOON_CLOUD = 6;  // Selune's light at mid-cloud height
const int SKYC_ZENITH = 7;      // the zenith's radiance
const int SKYC_FOG = 8;         // the horizon as the dome draws it, exposed: the fog's colour (cx_fog)
const int SKYC_LENS = 9;        // the sun for the flare: where the light of it the dome showed last frame is centred on
                                // screen (uv), its disc's radius in screen heights, and the share of the disc it showed
                                // (0: none, or behind the camera)

/// A soft shoulder for the air and the clouds, which a sky pixel's present does not tonemap: linear
/// up to SKY_SHOULDER, then rolling off toward 1 on the brightest channel (hue kept). The sun and the moon
/// are added after it, so they stay HDR and bloom. NIGHT_GLOW is the night's own glow toward the horizon,
/// display space (cx_skyengine's NightGlow, at its brightest).
vec3 Shoulder(vec3 c)
{
    float m = max(c.r, max(c.g, c.b));
    if (m <= SKY_SHOULDER)
        return c;
    float k = 1.0 - SKY_SHOULDER;
    return c * ((SKY_SHOULDER + k * (1.0 - exp(-(m - SKY_SHOULDER) / k))) / m);
}

#ifndef CX_SE_WRITING_TRANS
uniform sampler2D skyTrans;
/// Transmittance from radius r along cos(zenith) mu to the top of the air (the ground is not tested).
vec3 SkyTransmittance(float r, float mu)
{
    return textureLod(skyTrans, SkyLutTex(SkyTransUv(r, mu), textureSize(skyTrans, 0)), 0.0).rgb;
}
/// The share of a light at cos(zenith) muL that reaches radius r: the air, and the planet's limb.
vec3 SkyLightTrans(float r, float muL)
{
    return SkyTransmittance(r, muL) * SkyLimbVisible(r, muL);
}
#endif

#ifndef CX_SE_WRITING_MULTI
uniform sampler2D skyMulti;
/// The multiple-scattering source at radius r under a unit light at cos(zenith) muL.
vec3 SkyMultiScat(float r, float muL)
{
    vec2 uv = vec2(muL * 0.5 + 0.5, (r - SKY_RG) / (SKY_RT - SKY_RG));
    return textureLod(skyMulti, SkyLutTex(uv, textureSize(skyMulti, 0)), 0.0).rgb;
}
#endif

#ifndef CX_SE_WRITING_VIEW
uniform sampler2D skyView;
/// The sky's radiance toward a world direction (sun and Selune both), before exposure.
vec3 SkyViewRadiance(vec3 dir)
{
    vec2 uv = SkyViewUv(dir);
    float h = float(textureSize(skyView, 0).y);
    uv.y = clamp(uv.y, 0.5 / h, 1.0 - 0.5 / h);
    return textureLod(skyView, uv, 0.0).rgb;
}
#endif

/// The cloud shape volume, also the sky's free 3D noise (Selune's face, the night's wisps).
uniform sampler3D skyShape;

#ifndef CX_SE_WRITING_CONST
uniform sampler2D skyConst;
vec4 SkyConst(int i) { return texelFetch(skyConst, ivec2(i, 0), 0); }
#endif

#endif
