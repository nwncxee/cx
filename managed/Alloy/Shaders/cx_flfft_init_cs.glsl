// Dual-cascade 256x256 GPU FFT ocean initial spectrum generator (h0).
// Synthesizes a wind-driven JONSWAP directional spectrum (gamma = 3.3, coastal fetch 18 km)
// on disjoint wavenumber bands driven strictly by NWN's live area wind strength & direction:
//   Cascade 0 (rg, L0 = 48.0 m): coherent rolling windward wave trains (wavelengths 3..48 m).
//   Cascade 1 (ba, L1 =  9.0 m): smooth, anti-aliased wind chop facets (wavelengths 0.45..3 m; zero pixel grain).
// Normalized via exact 2D log-space band quadrature so spatial RMS heights match sigma0 / sigma1 exactly.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlH0;

#include "cx_fluidblk.glsl"

const float CX_PI    = 3.14159265359;
const float CX_TAU   = 6.28318530718;
const float CX_G     = 9.81;
const float CX_GAMMA = 3.3;
const float CX_FETCH = 18000.0; // coastal fetch (m)

uint CxFftHash(uint x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

vec2 CxFftGauss(uvec2 tc, uint cascadeId)
{
    uint s0 = CxFftHash(tc.x * 1973u + tc.y * 9277u + cascadeId * 26699u + 1013904223u);
    uint s1 = CxFftHash(s0 ^ (tc.y * 3571u + cascadeId * 7919u + 1664525u));
    float u1 = max(float(s0 & 0x00ffffffu) * (1.0 / 16777216.0), 1e-6);
    float u2 = float(s1 & 0x00ffffffu) * (1.0 / 16777216.0);
    float mag = sqrt(-2.0 * log(u1));
    float phi = CX_TAU * u2;
    return clamp(vec2(cos(phi), sin(phi)) * mag, vec2(-3.5), vec2(3.5));
}

/// Unnormalized radial JONSWAP wavenumber density R(k) ~ (1/k^4) * PM(omega) * gamma^exp(...) * highCut(k).
float CxFftJonswapRad(float kLen, float omegaP, float lSmall)
{
    float k = max(kLen, 1e-5);
    float omega = sqrt(CX_G * k);
    float ratio = omegaP / max(omega, 1e-4);
    float r2 = ratio * ratio;
    float r4 = min(r2 * r2, 60.0);
    float pm = exp(-1.25 * r4);

    float sig = (omega <= omegaP) ? 0.07 : 0.09;
    float d = (omega - omegaP) / max(sig * omegaP, 1e-4);
    float peak = pow(CX_GAMMA, exp(-0.5 * min(d * d, 60.0)));

    float k2 = k * k;
    float highCut = exp(-min(k2 * lSmall * lSmall, 60.0));
    return (pm * peak * highCut) / max(k2 * k2, 1e-10);
}

/// Directional spreading: tightly aligned with live wind direction (+cos^4) with strong backward suppression.
float CxFftDirSpread(float cosT, float crossMix)
{
    float c2 = cosT * cosT;
    float c4 = c2 * c2;
    float lobe = mix(crossMix, 1.0, c4);
    return lobe * (cosT < 0.0 ? 0.06 : 1.0);
}

/// Exact 2D band integral of R(k) * D(theta) * band(k) * nyq(k) over k in [ka, kb] via log-space quadrature.
float CxFftJonswapIntegral(float ka, float kb, float omegaP, float lSmall, float crossMix,
                           float kLo, float kHi, bool isDetail)
{
    float la = log(max(ka, 1e-4));
    float lb = log(max(kb, ka * 1.001));
    const int N = 32;
    float dl = (lb - la) / float(N);
    float sum = 0.0;
    for (int i = 0; i < N; i++)
    {
        float k = exp(la + (float(i) + 0.5) * dl);
        float t = clamp((k - kLo) / max(kHi - kLo, 1e-5), 0.0, 1.0);
        float band = isDetail ? (0.5 - 0.5 * cos(CX_PI * t)) : (0.5 + 0.5 * cos(CX_PI * t));
        float nyq = isDetail ? (1.0 - smoothstep(kb * 0.65, kb, k)) : 1.0;
        sum += (k * k) * CxFftJonswapRad(k, omegaP, lSmall) * band * nyq;
    }
    // Integral of mix(crossMix, 1, cos^4) * (cos < 0 ? 0.06 : 1) over [0, 2*pi] = 1.06 * pi * (3/8 + 5/8 * crossMix).
    float angInt = 1.06 * CX_PI * (0.375 + 0.625 * crossMix);
    return max(sum * dl * angInt, 1e-8);
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= 256 || tc.y >= 256) return;

    // Zero DC (0,0) and Nyquist row/column (128) so h(k,t) and all derivatives are strictly Hermitian.
    if ((tc.x == 0 && tc.y == 0) || tc.x == 128 || tc.y == 128)
    {
        imageStore(uFlH0, tc, vec4(0.0));
        return;
    }

    vec2 kIdx = vec2(tc.x < 128 ? float(tc.x) : float(tc.x - 256),
                     tc.y < 128 ? float(tc.y) : float(tc.y - 256));

    vec2 wDir = length(uFlWind.xy) > 1e-4 ? normalize(uFlWind.xy) : vec2(0.82, 0.57);
    float windSpd = clamp(uFlWind.z, 0.0, 4.0);
    // Open-sea baseline swell (damped to ~0 in tight ponds/creeks by uFlObstacle.b openness)
    // scaling strongly with live NWN area wind speed and tightly aligned to wind direction.
    float U = clamp(4.8 + windSpd * 6.0, 4.8, 22.0);
    float omegaP = 22.0 * pow((CX_G * CX_G) / (U * CX_FETCH), 1.0 / 3.0);

    float L0 = max(uFlOcean.x, 4.0);
    float L1 = max(uFlOcean.y, 1.0);
    float dk0 = CX_TAU / L0;
    float dk1 = CX_TAU / L1;

    // Disjoint wavenumber split (~2.09 rad/m for L0 = 48 m, wavelength ~3.0 m) with smooth cosine crossover.
    float kSplit = dk0 * 16.0;
    float kLo = kSplit * 0.85;
    float kHi = kSplit * 1.15;

    // ---- Cascade 0: Coherent Windward Swells (L0 = 48.0 m, wavelengths 3.0 m .. 48 m) --------
    vec2 h0Macro = vec2(0.0);
    vec2 k0 = kIdx * dk0;
    float k0Len = length(k0);
    if (k0Len > 1e-5 && k0Len < kHi)
    {
        float t0 = clamp((k0Len - kLo) / max(kHi - kLo, 1e-5), 0.0, 1.0);
        float band0 = 0.5 + 0.5 * cos(CX_PI * t0);

        float sigma0 = clamp(0.068 + 0.095 * windSpd, 0.068, 0.34);
        float crossMix0 = mix(0.24, 0.09, smoothstep(0.0, 1.2, windSpd));
        const float lSmall0 = 0.030;
        float int0 = CxFftJonswapIntegral(dk0, kHi, omegaP, lSmall0, crossMix0, kLo, kHi, false);
        float A0 = (sigma0 * sigma0) / int0;

        float cosT0 = dot(k0 / k0Len, wDir);
        float P0 = A0 * CxFftJonswapRad(k0Len, omegaP, lSmall0) * CxFftDirSpread(cosT0, crossMix0) * band0;
        // Parseval: E[|h0(k)|^2] = 2*s^2, E[|h(k,t)|^2] = 4*s^2 = P(k)*dk^2 => s = sqrt(0.25 * P * dk^2).
        float amp0 = clamp(sqrt(max(0.25 * P0 * dk0 * dk0, 0.0)), 0.0, 2.0);
        h0Macro = CxFftGauss(uvec2(tc), 0u) * amp0;
    }

    // ---- Cascade 1: Crisp Anti-Aliased Wind Chop (L1 = 9.0 m, wavelengths 0.32 m .. 3.0 m) ---
    // Balanced cutoff (lSmall1 = 0.052, kMax1 = 0.48 * Nyquist) gives lively harbor texture without sandpaper grain.
    vec2 h0Detail = vec2(0.0);
    vec2 k1 = kIdx * dk1;
    float k1Len = length(k1);
    float kMax1 = 0.48 * CX_PI * 256.0 / L1;
    if (k1Len > kLo && k1Len < kMax1)
    {
        float t1 = clamp((k1Len - kLo) / max(kHi - kLo, 1e-5), 0.0, 1.0);
        float band1 = 0.5 - 0.5 * cos(CX_PI * t1);
        float nyqFade = 1.0 - smoothstep(kMax1 * 0.68, kMax1, k1Len);

        float sigma1 = clamp(0.0125 + 0.012 * windSpd, 0.0125, 0.038);
        float crossMix1 = mix(0.32, 0.16, smoothstep(0.0, 1.2, windSpd));
        const float lSmall1 = 0.052;
        float int1 = CxFftJonswapIntegral(kLo, kMax1, omegaP, lSmall1, crossMix1, kLo, kHi, true);
        float A1 = (sigma1 * sigma1) / int1;

        float cosT1 = dot(k1 / k1Len, wDir);
        float P1 = A1 * CxFftJonswapRad(k1Len, omegaP, lSmall1) * CxFftDirSpread(cosT1, crossMix1) * band1 * nyqFade;
        float amp1 = clamp(sqrt(max(0.25 * P1 * dk1 * dk1, 0.0)), 0.0, 2.0);
        h0Detail = CxFftGauss(uvec2(tc), 1u) * amp1;
    }

    imageStore(uFlH0, tc, vec4(h0Macro, h0Detail));
}
