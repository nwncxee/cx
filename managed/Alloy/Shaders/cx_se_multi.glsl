//=============================================================================
// cx_se_multi -- sky pass: the multiple-scattering LUT (skyMulti).
// Hillaire 2020, section 5.5: from each (light zenith, height), integrate the
// second-order scattering over the whole sphere with an isotropic phase, and
// sum the geometric series of higher orders as 1 / (1 - f_ms).
//=============================================================================
#define CX_SE_WRITING_MULTI
#include "cx_se_luts.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform image2D skyMulti;

const int MS_DIRS = 8;     // 8 x 8 directions over the sphere
const int MS_STEPS = 20;

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyMulti);
    if (any(greaterThanEqual(px, size)))
        return;
    // the LUT depends on nothing but the haze: rebuilt only when the weather moved it (alpha keeps
    // the haze it was built for), so a steady sky costs one load per texel
    float mie = SkyMieScale();
    if (cxFresh == 0 && abs(imageLoad(skyMulti, px).a - mie) < 0.002 * mie)
        return;
    vec2 uv = SkyLutUv(px, size);
    float muL = uv.x * 2.0 - 1.0;
    float r = SKY_RG + max(uv.y, 0.002) * (SKY_RT - SKY_RG);
    vec3 L = vec3(0.0, sqrt(max(1.0 - muL * muL, 0.0)), muL);
    const float iso = 1.0 / (4.0 * SKY_PI);

    vec3 lum = vec3(0.0), fms = vec3(0.0);
    for (int i = 0; i < MS_DIRS; i++)
    for (int j = 0; j < MS_DIRS; j++)
    {
        float phi = (float(i) + 0.5) / float(MS_DIRS) * 2.0 * SKY_PI;
        float cz = 1.0 - 2.0 * (float(j) + 0.5) / float(MS_DIRS);
        float sz = sqrt(max(1.0 - cz * cz, 0.0));
        vec3 dir = vec3(cos(phi) * sz, sin(phi) * sz, cz);
        bool ground = SkyHitsGround(r, cz);
        float tMax = ground ? SkyRaySphere(r, cz, SKY_RG) : SkyRaySphere(r, cz, SKY_RT);
        // a ray from outside the ground sphere: the near hit
        if (ground)
        {
            float disc = r * r * (cz * cz - 1.0) + SKY_RG * SKY_RG;
            tMax = -r * cz - sqrt(max(disc, 0.0));
        }
        tMax = max(tMax, 0.0);
        float dt = tMax / float(MS_STEPS);
        vec3 T = vec3(1.0), Ld = vec3(0.0), Fd = vec3(0.0);
        for (int k = 0; k < MS_STEPS; k++)
        {
            float s = (float(k) + 0.5) * dt;
            vec3 p = vec3(0.0, 0.0, r) + dir * s;
            float rp = length(p);
            SkyMedium m = SkyMediumAt(rp - SKY_RG, mie);
            vec3 scat = m.scatR + vec3(m.scatM);
            vec3 Tl = SkyLightTrans(rp, dot(p / rp, L));
            vec3 Tr = exp(-m.ext * dt);
            vec3 S = Tl * scat * iso;
            Ld += T * (S - S * Tr) / max(m.ext, vec3(1e-6));
            Fd += T * (scat - scat * Tr) / max(m.ext, vec3(1e-6));
            T *= Tr;
        }
        if (ground)
        {
            vec3 pg = vec3(0.0, 0.0, r) + dir * tMax;
            vec3 n = normalize(pg);
            float nl = max(dot(n, L), 0.0);
            Ld += T * SkyLightTrans(SKY_RG, dot(n, L)) * nl * SKY_GROUND_ALBEDO / SKY_PI;
        }
        lum += Ld;
        fms += Fd;
    }
    float n = float(MS_DIRS * MS_DIRS);
    lum /= n;
    fms /= n;
    imageStore(skyMulti, px, vec4(lum / (1.0 - min(fms, vec3(0.99))), mie));
}
