//=============================================================================
// cx_se_view -- sky pass: the sky-view LUT (skyView).
// The radiance of the clear air toward every direction from the viewer, lit by
// the sun alone -- in the Realms a night is dark whatever Selune's phase -- and
// dimmed through an eclipse by the share of the sun it covers (and greyed by the
// eclipse feature, ECLIPSE_DIM). Compass azimuth
// across, elevation down with the texels packed near the horizon.
//=============================================================================
#define CX_SE_WRITING_VIEW
#include "cx_se_luts.glsl"

// declared here, by the one stage that reads it, and not in the library: a stage has slots for 12 sampled images and
// every declaration it includes takes one, read or not
uniform sampler2D skyMulti;
/// The multiple-scattering source at radius r under a unit light at cos(zenith) muL.
vec3 SkyMultiScat(float r, float muL)
{
    vec2 uv = vec2(muL * 0.5 + 0.5, (r - SKY_RG) / (SKY_RT - SKY_RG));
    return textureLod(skyMulti, SkyLutTex(uv, textureSize(skyMulti, 0)), 0.0).rgb;
}

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyView;

const int VIEW_STEPS = 32;
const float VIEW_REACH_KM = 400.0;   // the view march stops here: past it the haze is whole

/// One light's in-scattering at a sample: single scattering with the real phase, plus the
/// multiple-scattering source (isotropic by construction).
vec3 Inscatter(vec3 p, float rp, SkyMedium m, vec3 dir, vec3 L, vec3 E)
{
    float muL = dot(p / rp, L);
    float c = dot(dir, L);
    vec3 single = SkyLightTrans(rp, muL)
                * (m.scatR * SkyRayleighPhase(c) + vec3(m.scatM * SkyMiePhase(c, SKY_MIE_G)));
    return E * (single + SkyMultiScat(rp, muL) * (m.scatR + vec3(m.scatM)));
}

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyView);
    if (any(greaterThanEqual(px, size)))
        return;
    vec3 dir = SkyViewDir((vec2(px) + 0.5) / vec2(size));
    float r = SkyEyeR(), mu = dir.z;
    bool ground = SkyHitsGround(r, mu);
    float tMax = SkyRaySphere(r, mu, SKY_RT);
    if (ground)
        tMax = -r * mu - sqrt(max(r * r * (mu * mu - 1.0) + SKY_RG * SKY_RG, 0.0));
    tMax = min(max(tMax, 0.0), VIEW_REACH_KM);

    // the suns alone light the air: by the setting's rule a night is dark whatever Selune's phase
    vec3 S = SkySunDir();
    vec3 Es = SkySunIllum();
    float mie = SkyMieScale();
    bool more = SunMoreAny();
    vec3 T = vec3(1.0), L = vec3(0.0), Lmore = vec3(0.0);
    float tPrev = 0.0;
    for (int i = 0; i < VIEW_STEPS; i++)
    {
        // quadratic spacing: dense near the eye, where the air is thickest
        float f = (float(i) + 1.0) / float(VIEW_STEPS);
        float t = tMax * f * f;
        float dt = t - tPrev;
        float s = tPrev + 0.5 * dt;
        tPrev = t;
        vec3 p = vec3(0.0, 0.0, r) + dir * s;
        float rp = length(p);
        SkyMedium m = SkyMediumAt(rp - SKY_RG, mie);
        vec3 src = Inscatter(p, rp, m, dir, S, Es);
        vec3 Tr = exp(-m.ext * dt);
        L += T * (src - src * Tr) / max(m.ext, vec3(1e-6));
        if (more)
        {
            src = vec3(0.0);
            for (int k = 0; k < SUN_MORE; k++)
                if (SunMoreGain(k) > 0.0)
                    src += Inscatter(p, rp, m, dir, SunMoreDir(k), SunMoreIllum(k));
            Lmore += T * (src - src * Tr) / max(m.ext, vec3(1e-6));
        }
        T *= Tr;
    }
    // an eclipse greys the air as it dims the sun (SkySunIllum): grey light alone would leave the sky's blue
    if (ECLIPSE > 0.0)
        L = SkyEclipseGrey(L);
    imageStore(skyView, px, vec4(L + Lmore, 1.0));
}
