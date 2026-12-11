// Dual-cascade GPU FFT spatial unpacker, Jacobian slope & folding foam evaluator, and 3D orbital velocity packer.
// Reads the 4 IFFT spatial tiles (256x1024) and packs clean REPEAT-sampled cascade maps:
//   uFlOutC0  = (Dx0, Dy0, Dz0, fold)
//   uFlOutC0N = (sx0, sy0, Vx0, Vy0)
//   uFlOutC1  = (Dz1, Sx1, Sy1, Vz0)
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform readonly  image2D uFlSpecIn;  // 256x1024
layout(rgba16f, binding = 1) uniform writeonly image2D uFlOutC0;   // 256x256
layout(rgba16f, binding = 2) uniform writeonly image2D uFlOutC0N;  // 256x256
layout(rgba16f, binding = 3) uniform writeonly image2D uFlOutC1;   // 256x256

#include "cx_fluidblk.glsl"

vec4 CxClean4(vec4 v, float lim)
{
    if (any(isnan(v)) || any(isinf(v))) return vec4(0.0);
    return clamp(v, vec4(-lim), vec4(lim));
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= 256 || tc.y >= 256) return;

    // Tile 0: (Dz0, Dx0, Dy0, Sx0)
    // Tile 1: (Sy0, Jxx0, Jyy0, Jxy0)
    // Tile 2: (Dz1, Sx1, Sy1, Div1)
    // Tile 3: (Vx0, Vy0, Vz0, 0)
    vec4 t0 = CxClean4(imageLoad(uFlSpecIn, tc),                 4.0);
    vec4 t1 = CxClean4(imageLoad(uFlSpecIn, tc + ivec2(0, 256)), 4.0);
    vec4 t2 = CxClean4(imageLoad(uFlSpecIn, tc + ivec2(0, 512)), 4.0);
    vec4 t3 = CxClean4(imageLoad(uFlSpecIn, tc + ivec2(0, 768)), 8.0);

    float chop = uFlOcean.z * clamp(0.65 + uFlWind.z * 0.45, 0.65, 1.20);
    float jxx = 1.0 + chop * t1.y;
    float jyy = 1.0 + chop * t1.z;
    float jxy = chop * t1.w;
    float det = jxx * jyy - jxy * jxy;

    // Exact Jacobian-corrected macro slopes pre-divided for displaced Gerstner crests.
    float sx0Corr = clamp(t0.w / max(jxx, 0.35), -2.5, 2.5);
    float sy0Corr = clamp(t1.x / max(jyy, 0.35), -2.5, 2.5);

    // Combine macro Jacobian folding with subtle detail crest convergence.
    float fold0 = clamp((0.76 - det) * 1.5, 0.0, 1.0);
    float fold  = max(fold0, clamp(-t2.w * 0.40 - 0.18, 0.0, 1.0) * 0.55);

    imageStore(uFlOutC0,  tc, vec4(t0.y, t0.z, t0.x, fold));
    imageStore(uFlOutC0N, tc, vec4(sx0Corr, sy0Corr, t3.x, t3.y));
    imageStore(uFlOutC1,  tc, vec4(t2.x, t2.y, t2.z, t3.z));
}
