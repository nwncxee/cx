// Live 256x256 2D incompressible Navier-Stokes projection & vorticity curl pass.
// Subtracts pressure gradient from vStar, enforces strict no-penetration into solid walls,
// and computes vorticity omega = d(uy)/dx - d(ux)/dy directly from vStar (exact since curl(grad p) == 0).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlVelOut;
uniform sampler2D uFlVel;    // intermediate velocity vStar: (ux, uy, 0, wet)
uniform sampler2D uFlNsDiv;  // RG32F: R = rhs, G = packed 8-bit mask (-32768 if dry)
uniform sampler2D uFlNsPres; // RG32F: R = converged pressure

#include "cx_fluidblk.glsl"

const int   CX_FL_NS_N   = 256;
const float CX_FL_NS_INV = 1.0 / 256.0;

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_NS_N || tc.y >= CX_FL_NS_N) return;

    vec2 divM = texelFetch(uFlNsDiv, tc, 0).rg;
    if (divM.g < -16384.0)
    {
        imageStore(uFlVelOut, tc, vec4(0.0));
        return;
    }

    vec2 uStar = texelFetch(uFlVel, tc, 0).xy;
    if (any(isnan(uStar)) || any(isinf(uStar))) uStar = vec2(0.0);

    int mask = int(round(divM.g));
    bool openL = (mask & 1) != 0;
    bool openR = (mask & 2) != 0;
    bool openD = (mask & 4) != 0;
    bool openU = (mask & 8) != 0;
    bool bordL = (mask & 16) != 0;
    bool bordR = (mask & 32) != 0;
    bool bordD = (mask & 64) != 0;
    bool bordU = (mask & 128) != 0;

    float pC = texelFetch(uFlNsPres, tc, 0).r;
    if (isnan(pC) || isinf(pC)) pC = 0.0;
    float pL = openL ? texelFetch(uFlNsPres, tc + ivec2(-1, 0), 0).r : (bordL ? 0.0 : pC);
    float pR = openR ? texelFetch(uFlNsPres, tc + ivec2(1, 0), 0).r : (bordR ? 0.0 : pC);
    float pD = openD ? texelFetch(uFlNsPres, tc + ivec2(0, -1), 0).r : (bordD ? 0.0 : pC);
    float pU = openU ? texelFetch(uFlNsPres, tc + ivec2(0, 1), 0).r : (bordU ? 0.0 : pC);
    if (isnan(pL) || isinf(pL)) pL = pC;
    if (isnan(pR) || isinf(pR)) pR = pC;
    if (isnan(pD) || isinf(pD)) pD = pC;
    if (isnan(pU) || isinf(pU)) pU = pC;

    float nsDx = max(uFlOrigin.z * CX_FL_NS_INV, 0.08);
    float dxScale = ((openL || bordL) && (openR || bordR)) ? 0.5 : 1.0;
    float dyScale = ((openD || bordD) && (openU || bordU)) ? 0.5 : 1.0;
    vec2 gradP = vec2((pR - pL) * dxScale, (pU - pD) * dyScale) / nsDx;
    vec2 uProj = uStar - gradP;

    // Strict no-penetration into solid walls / elevation cliffs.
    if (!openL && !bordL) uProj.x = max(uProj.x, 0.0);
    if (!openR && !bordR) uProj.x = min(uProj.x, 0.0);
    if (!openD && !bordD) uProj.y = max(uProj.y, 0.0);
    if (!openU && !bordU) uProj.y = min(uProj.y, 0.0);
    if (!openL && !bordL && !openR && !bordR) uProj.x = 0.0;
    if (!openD && !bordD && !openU && !bordU) uProj.y = 0.0;

    // Curl vorticity directly from vStar (dry walls read as zero for physical no-slip shear shedding).
    vec2 uL = openL ? texelFetch(uFlVel, tc + ivec2(-1, 0), 0).xy : (bordL ? uStar : vec2(0.0));
    vec2 uR = openR ? texelFetch(uFlVel, tc + ivec2(1, 0), 0).xy : (bordR ? uStar : vec2(0.0));
    vec2 uD = openD ? texelFetch(uFlVel, tc + ivec2(0, -1), 0).xy : (bordD ? uStar : vec2(0.0));
    vec2 uU = openU ? texelFetch(uFlVel, tc + ivec2(0, 1), 0).xy : (bordU ? uStar : vec2(0.0));
    if (any(isnan(uL)) || any(isinf(uL))) uL = vec2(0.0);
    if (any(isnan(uR)) || any(isinf(uR))) uR = vec2(0.0);
    if (any(isnan(uD)) || any(isinf(uD))) uD = vec2(0.0);
    if (any(isnan(uU)) || any(isinf(uU))) uU = vec2(0.0);
    float omega = ((uR.y - uL.y) - (uU.x - uD.x)) * (0.5 / nsDx);

    float spd = length(uProj);
    if (spd > 6.0) uProj *= 6.0 / spd;
    if (any(isnan(uProj)) || any(isinf(uProj))) uProj = vec2(0.0);
    if (isnan(omega) || isinf(omega)) omega = 0.0;
    omega = clamp(omega, -12.0, 12.0);

    imageStore(uFlVelOut, tc, vec4(uProj, omega, 1.0));
}
