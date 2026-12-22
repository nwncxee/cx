//=============================================================================
// cx_se_flash -- sky pass, every frame: the light of the storm's strike inside
// the clouds (skyFlash, a quarter of the view's resolution).
//
// A strike is a point of light in the deck (SKY_STRIKE: how far, how high, a
// bolt or a sheet, how far a sheet wanders), SKY_FLASH_POWER bright. Each
// texel marches the stretch of its ray that passes near the light, through the
// same cloud the march draws (CloudBase, its detail as a mean): the light falls off with distance
// (LIGHTNING_REACH), dims through the cloud between it and each sample (thick
// cloud in front stays a silhouette, a thin edge glares), and the cloud and air
// between the eye and that stretch take their share. No history: the image is
// this frame's alone, so a stroke never ghosts through the clouds' temporal
// reprojection. With no strike (power 0) or a dry strike (heat lightning, no
// cloud to light) the pass stores nothing and the dome does not read it.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyFlash;

const int FLASH_STEPS = 28;     // samples over the lit stretch of a ray
const int FLASH_FRONT = 6;      // coarse taps over the cloud in front of it
const float FLASH_SPAN = 4.0;   // the lit stretch: this many LIGHTNING_REACH round the light
// Light diffuses through a cloud rather than crossing it: the march's extinction would black out a light a kilometre
// into a storm deck, so the flash's light is attenuated by this share of it -- thin cloud barely, a deck's kilometres
// still to a silhouette.
const float FLASH_DIFFUSE = 0.03;

/// Where the strike's light is now, km: east, north and height, a sheet wandering about its point.
vec3 FlashLight()
{
    float az = radians(SKY_FLASH_AZIMUTH);
    vec3 L = vec3(cxEye.xy * 0.001 + vec2(sin(az), cos(az)) * SKY_STRIKE.x, SKY_STRIKE.y);
    if (SKY_STRIKE.z < 0.5)
    {
        float a = SKY_TIME * 2.3 + SKY_STRIKE_COL.w * 6.2832;
        L.xy += SKY_STRIKE.w * 0.5 * vec2(sin(a) * cos(0.37 * a + 1.1), sin(0.71 * a + 2.0));
    }
    return L;
}

// A flash's light spreads through the cloud it is in: it is marched through a cloud blurred by this much, which a few
// long steps can follow; the crisp edge is the dome's own.
const float FLASH_SOFT = 0.5;

/// The cloud's density at `p`, its detail taken as a mean and its surface softened.
float Mass(vec3 p, SkyClouds c, float lod) { return CloudMean(CloudBase(p, c, lod), c, FLASH_SOFT); }

void main()
{
    ivec2 b = ivec2(gl_GlobalInvocationID.xy);
    ivec2 size = imageSize(skyFlash);
    if (any(greaterThanEqual(b, size)) || SKY_FLASH_POWER <= 0.0 || SKY_STRIKE.z > 1.5)
        return;
    // what is stored: the light the cloud on this ray scatters toward the eye, and that cloud's cover. The dome blurs
    // both and takes the one per unit of the other (StrikeLight), to lay over its own sharper cover: neither the
    // quarter-resolution edges nor the steps' dither show
    vec3 dir = CloudViewDir((vec2(b) + 0.5) / vec2(size));
    SkyClouds c = SkyCloudsNow();
    float r0 = SkyEyeR(), mu = dir.z;
    vec3 L = FlashLight();
    float reach = max(LIGHTNING_REACH, 0.05);
    float span = FLASH_SPAN * reach + 0.5 * SKY_STRIKE.w;
    // the ray's nearest pass by the light, on a flat ground (near enough within the span)
    vec3 v = L - vec3(cxEye.xy * 0.001, r0 - SKY_RG);
    float tc = dot(v, dir), miss2 = dot(v, v) - tc * tc;
    float half_ = sqrt(max(span * span - miss2, 0.0));
    float t0 = max(SkyRaySphere(r0, mu, SKY_RG + c.low), 0.0);
    float t1 = min(SkyRaySphere(r0, mu, SKY_RG + c.top + c.lift), CLOUD_MAX_KM);
    float ta = max(t0, tc - half_), tb = min(t1, tc + half_);
    if (c.cover <= 0.001 || dir.z < -0.03 || half_ <= 0.0 || tb <= ta)
    {
        imageStore(skyFlash, b, vec4(0.0));
        return;
    }
    vec2 eyeKm = cxEye.xy * 0.001;
    // the ordered 4 x 4 pattern: any 4 x 4 texels hold all sixteen offsets, which is what the dome's blur averages
    ivec2 o1 = b & 1, o2 = (b >> 1) & 1;
    float jitter = (float(((o1.x ^ o1.y) << 3) | (o1.y << 2) | ((o2.x ^ o2.y) << 1) | o2.y) + 0.5) / 16.0;
    float ext = c.ext * FLASH_DIFFUSE;
    // the cloud in front of the lit stretch
    float T = 1.0;
    if (ta > t0)
    {
        float df = (ta - t0) / float(FLASH_FRONT);
        for (int i = 0; i < FLASH_FRONT; i++)
        {
            float t = t0 + df * (float(i) + jitter);
            float h = sqrt(r0 * r0 + t * t + 2.0 * r0 * mu * t) - SKY_RG;
            float lod = clamp(log2(1.0 + t / CLOUD_LOD_KM), 0.0, CLOUD_LOD_MAX) + 1.0;
            T *= exp(-Mass(vec3(eyeKm + dir.xy * t, h), c, lod) * ext * df);
        }
    }
    float acc = 0.0, T0 = T;
    float dt = (tb - ta) / float(FLASH_STEPS);
    for (int i = 0; i < FLASH_STEPS && T > CLOUD_OPAQUE; i++)
    {
        float t = ta + dt * (float(i) + jitter);
        float h = sqrt(r0 * r0 + t * t + 2.0 * r0 * mu * t) - SKY_RG;
        vec3 p = vec3(eyeKm + dir.xy * t, h);
        float lod = clamp(log2(1.0 + t / CLOUD_LOD_KM), 0.0, CLOUD_LOD_MAX);
        float d = Mass(p, c, lod);
        if (d <= 0.0)
            continue;
        float se = d * ext;
        float r = distance(p, L);
        // the cloud between this sample and the light, two taps; the light scattered round inside softens it
        float tau = (Mass(mix(p, L, 0.33), c, lod + 1.0) + Mass(mix(p, L, 0.67), c, lod + 1.0))
                  * ext * r * 0.5;
        float occ = mix(exp(-tau), exp(-0.2 * tau), 0.3);
        float Tr = exp(-se * dt);
        // falls off as a point light's does, with the square of the distance (the core a channel's width, so a sample
        // on the channel is not infinitely bright), and then some: the light the deck soaks up on the way
        float q = r * (3.5 / reach);
        acc += T * (1.0 - Tr) * occ * exp(-0.5 * r / reach) / (1.0 + q * q);
        T *= Tr;
    }
    // the air between the eye and the light
    acc *= exp(-max(tc, 0.0) / (CLOUD_AP_KM / SkyMieScale()));
    imageStore(skyFlash, b, vec4(acc, 1.0 - T, T0, 1.0));
}