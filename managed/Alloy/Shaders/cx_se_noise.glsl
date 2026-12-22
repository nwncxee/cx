//=============================================================================
// cx_se_noise -- sky pass, once: the clouds' two noise volumes.
//   skyShape  128^3  r = Perlin-Worley (the billowing body), gba = Worley fBm
//                    at 4, 8, 16 cells -- the lumps on a cloud's surface
//   skyDetail 128^3  the surface's fine relief, bright where cloud is kept:
//                    r, g = billows (Worley fBm at 4 and 10 cells), the
//                    cauliflower of a rising top; b, a = wisps, the seams
//                    between cells drawn out along a curl field: the torn,
//                    combed look of a base and of thin cloud
//=============================================================================
#include "cx_se_noisefn.glsl"

layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;
layout(rgba8) uniform writeonly image3D skyShape;
layout(rgba8) uniform writeonly image3D skyDetail;

/// A swirl without sources (the curl of a potential of Perlin noise, by differences), periodic in `period` cells.
vec3 NzCurl(vec3 p, int period)
{
    const float e = 0.1;
    vec3 q = p + 2.0;   // clear of zero: NzWrap
    vec3 a1 = vec3(NzPerlin(q + vec3(0.0, e, 0.0), period), NzPerlin(q + vec3(0.0, 0.0, e), period),
                   NzPerlin(q + vec3(e, 0.0, 0.0), period));
    vec3 a0 = vec3(NzPerlin(q - vec3(0.0, e, 0.0), period), NzPerlin(q - vec3(0.0, 0.0, e), period),
                   NzPerlin(q - vec3(e, 0.0, 0.0), period));
    vec3 r = q.zxy + 0.5 * float(period);
    vec3 b1 = vec3(NzPerlin(r + vec3(0.0, e, 0.0), period), NzPerlin(r + vec3(0.0, 0.0, e), period),
                   NzPerlin(r + vec3(e, 0.0, 0.0), period));
    vec3 b0 = vec3(NzPerlin(r - vec3(0.0, e, 0.0), period), NzPerlin(r - vec3(0.0, 0.0, e), period),
                   NzPerlin(r - vec3(e, 0.0, 0.0), period));
    return ((a1 - a0) - (b1 - b0).yzx) / (2.0 * e);
}

void main()
{
    ivec3 g = ivec3(gl_GlobalInvocationID);
    ivec3 size = imageSize(skyShape);
    if (any(greaterThanEqual(g, size)))
        return;
    vec3 p = (vec3(g) + 0.5) / vec3(size);
    // five Worley octaves, each shared by the fBms that need it
    float w4 = NzWorley(p * 4.0, 4), w8 = NzWorley(p * 8.0, 8), w16 = NzWorley(p * 16.0, 16);
    float w32 = NzWorley(p * 32.0, 32), w64 = NzWorley(p * 64.0, 64);
    float f4 = NzInvFbm(w4, w8, w16), f8 = NzInvFbm(w8, w16, w32), f16 = NzInvFbm(w16, w32, w64);
    float perlin = NzPerlinFbm(p * 4.0, 4, 4);
    // Schneider's Perlin-Worley: perlin's broad masses, rounded by the Worley billows -- then
    // stretched over 0..1 (its raw range is about 0.5..0.92), so the density remap has room to cut
    float pw = SkyRemap(perlin, 0.0, 1.0, f4, 1.0);
    pw = clamp(SkyRemap(pw, 0.52, 0.92, 0.0, 1.0), 0.0, 1.0);
    imageStore(skyShape, g, vec4(pw, f4, f8, f16));

    // the detail volume, the same size: billows off a second set of cells, stretched over 0..1, and the curled wisps
    float b5 = NzWorley(p * 5.0, 5), b10 = NzWorley(p * 10.0, 10), b20 = NzWorley(p * 20.0, 20), b40 = NzWorley(p * 40.0, 40);
    // each octave nearly as strong as the one before: bumps on bumps, not one size of bead
    vec2 billow = 1.0 - vec2(b5 * 0.46 + b10 * 0.32 + b20 * 0.22, b10 * 0.46 + b20 * 0.32 + b40 * 0.22);
    vec3 c = p + 1.0 + NzCurl(p * 4.0, 4) * 0.045 + NzCurl(p * 9.0, 9) * 0.014;
    float s6 = NzWorley(c * 6.0, 6), s12 = NzWorley(c * 12.0, 12), s24 = NzWorley(c * 24.0, 24);
    vec2 wisp = vec2(s6 * 0.65 + s12 * 0.35, s12 * 0.6 + s24 * 0.4);
    imageStore(skyDetail, g, vec4(clamp((billow - 0.25) / 0.6, 0.0, 1.0), clamp((wisp - 0.15) / 0.65, 0.0, 1.0)));
}
