//=============================================================================
// cx_se_shafts -- sky pass, every frame: the shafts of light in the air between
// the clouds and the ground (skyShafts, a quarter of the view's resolution).
//
// The sky's air is lit as if no cloud shaded it. Here each ray is marched
// through that air up to the clouds' base, and what the light there has more or
// less of than the country round it (skyShade against its mean) is added or
// taken: gaps shine, clouds draw dark bands, and a clear sky and a closed deck,
// alike everywhere, change nothing. In relative radiance; may be negative.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyShafts;
uniform sampler2D skyShade;

const int STEPS = 40;
const float REACH = 28.0;           // km along a ray: past it the map runs out and the haze hides what is left
const float FADE = 0.07;            // per km, the air between the eye and a shaft
const float HAZE = 0.13;           // per km, the light the low air scatters
const float HAZE_KM = 2.5;          // the height it thins over
const float MEAN = 5.0;             // the mip that is the country round a point: 8 km a texel

void main()
{
    ivec2 b = ivec2(gl_GlobalInvocationID.xy);
    ivec2 size = imageSize(skyShafts);
    if (any(greaterThanEqual(b, size)))
        return;
    vec3 Ld;
    float light = SHAFTS > 0.0 && CLOUDS > 0.0 ? CloudShadeLight(Ld) : 0.0;
    SkyClouds c = SkyCloudsNow();
    vec3 dir = CloudViewDir((vec2(b) + 0.5) / vec2(size));
    if (light <= 0.0 || c.cover <= 0.001 || dir.z <= 0.0)
    {
        imageStore(skyShafts, b, vec4(0.0));
        return;
    }
    float r0 = SkyEyeR();
    float far = min(SkyRaySphere(r0, dir.z, SKY_RG + c.low), REACH);
    vec2 slope = Ld.xy / max(Ld.z, 0.05), mid = CloudShadeMid();
    float jitter = SkyIgn(vec2(b)), sum = 0.0;
    for (int k = 0; k < STEPS; k++)
    {
        // closer together near the eye
        float a = (float(k) + jitter) / float(STEPS), t = a * sqrt(a) * far;
        vec3 p = CloudAt(r0, dir.z, dir, t);
        p.z = max(p.z, 0.0);
        vec2 uv = (p.xy - slope * p.z - mid) / CLOUD_SHADE_KM + 0.5;
        vec2 rim = abs(uv - 0.5);
        float here = 1.0 - smoothstep(0.42, 0.5, max(rim.x, rim.y));
        float over = textureLod(skyShade, uv, 0.0).r - textureLod(skyShade, uv, MEAN).r;
        sum += over * here * exp(-t * FADE - p.z / HAZE_KM) * 1.5 * sqrt(a) * far / float(STEPS);
    }
    float cosT = min(dot(dir, Ld), 0.94);   // right at the light its own glare is enough
    sum *= smoothstep(0.0, 0.03, dir.z);   // the country past the horizon has air of its own in front
    float phase = mix(SkyHg(cosT, SHAFTS_FOCUS), SkyHg(cosT, 0.0), 0.3);
    vec3 lit = SkyConst(SkySunDir().z > -CLOUD_SUN_KEY ? SKYC_SUN_CLOUD : SKYC_MOON_CLOUD).rgb;
    imageStore(skyShafts, b, vec4(lit * ApplyColorSpace(SHAFTS_COL) * (sum * HAZE * phase * SHAFTS * light * CLOUDS), 1.0));
}
