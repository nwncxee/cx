// Pure Red-Black SOR pressure Poisson half-step for the live 256x256 Navier-Stokes solver.
// Zero obstacle fetches and zero UBOs: reads precomputed face mask and RHS from uFlNsDiv.
// Alternates parity automatically via uFlNsPres.g (+1.0 -> update Red, -1.0 -> update Black).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rg32f, binding = 0) uniform writeonly image2D uFlNsPresOut;
uniform sampler2D uFlNsDiv;  // RG32F: R = rhs, G = packed 8-bit mask (-32768 if dry)
uniform sampler2D uFlNsPres; // RG32F: R = pressure, G = parity sign (+1 or -1)

const int CX_FL_NS_N = 256;

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_NS_N || tc.y >= CX_FL_NS_N) return;

    vec2 prevP = texelFetch(uFlNsPres, tc, 0).rg;
    int wantParity = prevP.g >= 0.0 ? 0 : 1;
    float nextSign = prevP.g >= 0.0 ? -1.0 : 1.0;

    vec2 divM = texelFetch(uFlNsDiv, tc, 0).rg;
    if (divM.g < -16384.0)
    {
        imageStore(uFlNsPresOut, tc, vec4(0.0, nextSign, 0.0, 0.0));
        return;
    }

    float pCur = (isnan(prevP.r) || isinf(prevP.r)) ? 0.0 : clamp(prevP.r, -25.0, 25.0);
    if (((tc.x + tc.y) & 1) != wantParity)
    {
        imageStore(uFlNsPresOut, tc, vec4(pCur, nextSign, 0.0, 0.0));
        return;
    }

    int mask = int(round(divM.g));
    float pSum = 0.0;
    float deg = 0.0;

    if ((mask & 1) != 0) { pSum += texelFetch(uFlNsPres, tc + ivec2(-1, 0), 0).r; deg += 1.0; }
    if ((mask & 2) != 0) { pSum += texelFetch(uFlNsPres, tc + ivec2(1, 0), 0).r; deg += 1.0; }
    if ((mask & 4) != 0) { pSum += texelFetch(uFlNsPres, tc + ivec2(0, -1), 0).r; deg += 1.0; }
    if ((mask & 8) != 0) { pSum += texelFetch(uFlNsPres, tc + ivec2(0, 1), 0).r; deg += 1.0; }
    if ((mask & 16) != 0) deg += 1.0;
    if ((mask & 32) != 0) deg += 1.0;
    if ((mask & 64) != 0) deg += 1.0;
    if ((mask & 128) != 0) deg += 1.0;

    float pNew = 0.0;
    if (deg >= 0.5)
    {
        float gs = (pSum - divM.r) / (deg + 0.002);
        pNew = clamp(mix(pCur, gs, 1.60), -25.0, 25.0);
        if (isnan(pNew) || isinf(pNew)) pNew = 0.0;
    }
    imageStore(uFlNsPresOut, tc, vec4(pNew, nextSign, 0.0, 0.0));
}
