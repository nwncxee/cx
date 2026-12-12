// Dual-cascade 256x256 GPU FFT ocean time-evolution spectrum builder.
// Evaluates exact capillary-gravity dispersion omega(k) and packs 15 strictly Hermitian
// real-valued spectral fields (including 3D orbital velocity Vx0, Vy0, Vz0) into 4 vertically
// stacked 256x256 tiles (256x1024 RGBA16F) via F + i*G pairing so 2D IFFT produces exact real
// spatial fields with zero checkerboard flip.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform readonly image2D uFlH0;       // 256x256: rg = h0_macro, ba = h0_detail
layout(rgba16f, binding = 1) uniform writeonly image2D uFlSpecOut; // 256x1024: 4 stacked 256x256 tiles

#include "cx_fluidblk.glsl"

const float CX_TAU = 6.28318530718;
const float CX_G   = 9.81;

vec2 CxCmul(vec2 a, vec2 b)
{
    return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

vec2 CxConj(vec2 a)
{
    return vec2(a.x, -a.y);
}

/// Pack two strictly Hermitian spectra F(k) and G(k) into F(k) + i * G(k).
/// After 2D IFFT, .x = f(x) and .y = g(x) directly.
vec2 CxPackPair(vec2 F, vec2 G)
{
    return vec2(F.x - G.y, F.y + G.x);
}

float CxDispersion(float kLen)
{
    float cap = kLen / 370.0;
    return sqrt(CX_G * kLen * (1.0 + cap * cap));
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= 256 || tc.y >= 256) return;

    // Enforce exact Hermitian zero at DC and Nyquist row/col across all 4 tiles.
    if ((tc.x == 0 && tc.y == 0) || tc.x == 128 || tc.y == 128)
    {
        imageStore(uFlSpecOut, tc,                 vec4(0.0));
        imageStore(uFlSpecOut, tc + ivec2(0, 256), vec4(0.0));
        imageStore(uFlSpecOut, tc + ivec2(0, 512), vec4(0.0));
        imageStore(uFlSpecOut, tc + ivec2(0, 768), vec4(0.0));
        return;
    }

    ivec2 tcConj = ivec2((256 - tc.x) & 255, (256 - tc.y) & 255);
    vec4 h0p = imageLoad(uFlH0, tc);
    vec4 h0m = imageLoad(uFlH0, tcConj);

    vec2 kIdx = vec2(tc.x < 128 ? float(tc.x) : float(tc.x - 256),
                     tc.y < 128 ? float(tc.y) : float(tc.y - 256));

    float L0 = max(uFlOcean.x, 4.0);
    float L1 = max(uFlOcean.y, 1.0);
    float t  = uFlTime.y;

    // ---- Cascade 0 (L0 = 48.0 m): Dz0, Dx0, Dy0, Sx0, Sy0, Jxx0, Jyy0, Jxy0, Vx0, Vy0, Vz0 --
    vec2 k0 = kIdx * (CX_TAU / L0);
    float k0Len = max(length(k0), 1e-6);
    float w0 = CxDispersion(k0Len);
    float ph0 = w0 * t;
    vec2 eNeg0 = vec2(cos(ph0), -sin(ph0)); // e^{-i*w*t} -> waves propagate along +k (with wind)
    vec2 ePos0 = vec2(eNeg0.x, -eNeg0.y);   // e^{+i*w*t}

    vec2 p0  = CxCmul(h0p.rg, eNeg0);
    vec2 m0  = CxCmul(CxConj(h0m.rg), ePos0);
    vec2 h0  = p0 + m0;
    vec2 ih0 = vec2(-h0.y, h0.x); // +i * h0

    // Exact strictly Hermitian time derivative dh0/dt = -i * w0 * (p0 - m0).
    vec2 d0   = p0 - m0;
    vec2 dh0  = vec2(d0.y, -d0.x) * w0;
    vec2 idh0 = vec2(-dh0.y, dh0.x); // +i * dh0

    // Positive +i*(k/|k|)*h0 gives trochoidal Gerstner displacement that pinches crests (+chop*Dx0)
    // and flattens troughs, with dDx/dx = -(kx^2/|k|)*h0 < 0 at crests.
    float invK0 = 1.0 / k0Len;
    vec2 Dz0  = h0;
    vec2 Dx0  = ih0 * (k0.x * invK0);
    vec2 Dy0  = ih0 * (k0.y * invK0);
    vec2 Sx0  = ih0 * k0.x;
    vec2 Sy0  = ih0 * k0.y;
    vec2 Jxx0 = -h0 * (k0.x * k0.x * invK0);
    vec2 Jyy0 = -h0 * (k0.y * k0.y * invK0);
    vec2 Jxy0 = -h0 * (k0.x * k0.y * invK0);

    // Exact 3D orbital wave velocity (Vx0, Vy0, Vz0) = d(Dx0, Dy0, Dz0)/dt.
    vec2 Vx0  = idh0 * (k0.x * invK0);
    vec2 Vy0  = idh0 * (k0.y * invK0);
    vec2 Vz0  = dh0;

    // ---- Cascade 1 (L1 = 9.0 m): Dz1, Sx1, Sy1, Div1 ----------------------------------------
    vec2 k1 = kIdx * (CX_TAU / L1);
    float k1Len = max(length(k1), 1e-6);
    float w1 = CxDispersion(k1Len);
    float ph1 = w1 * t;
    vec2 eNeg1 = vec2(cos(ph1), -sin(ph1));
    vec2 ePos1 = vec2(eNeg1.x, -eNeg1.y);

    vec2 h1 = CxCmul(h0p.ba, eNeg1) + CxCmul(CxConj(h0m.ba), ePos1);
    vec2 ih1 = vec2(-h1.y, h1.x);

    vec2 Dz1  = h1;
    vec2 Sx1  = ih1 * k1.x;
    vec2 Sy1  = ih1 * k1.y;
    vec2 Div1 = -h1 * k1Len; // horizontal convergence Jxx1 + Jyy1 (< 0 on sharp detail crests)

    // Pack pairs into 4 stacked 256x256 tiles.
    imageStore(uFlSpecOut, tc,                 vec4(CxPackPair(Dz0, Dx0),  CxPackPair(Dy0, Sx0)));
    imageStore(uFlSpecOut, tc + ivec2(0, 256), vec4(CxPackPair(Sy0, Jxx0), CxPackPair(Jyy0, Jxy0)));
    imageStore(uFlSpecOut, tc + ivec2(0, 512), vec4(CxPackPair(Dz1, Sx1),  CxPackPair(Sy1, Div1)));
    imageStore(uFlSpecOut, tc + ivec2(0, 768), vec4(CxPackPair(Vx0, Vy0),  CxPackPair(Vz0, vec2(0.0))));
}
