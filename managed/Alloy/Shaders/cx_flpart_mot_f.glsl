// The parcels of the free fluids in the velocity field, each point of a thread by its own fall, and in the depth beside it:
// frame generation takes the vector of what is nearest, and a thread a pixel wide would otherwise move with the wall behind it.
#version 460 core

in vec2 vQuad;
flat in float vKind;
flat in vec3 vStr;
in vec4 vCur;
in vec4 vPrev;
out vec2 frag;

#include "cx_motionout.glsl"

void main()
{
    if (vKind < 5.5) discard;
    // as cx_flpart_fs draws it, without the unevenness: how far past an end, and half as wide there
    float len = vStr.x, thin = max(vStr.y, 1e-5), s = vQuad.y, x = vQuad.x * vStr.z, px = max(fwidth(x), 1e-6);
    float past = s < 0.0 ? s : max(s - len, 0.0);
    float body = thin * mix(1.0, 1.35 - 0.95 * clamp(s / max(len, 1e-5), 0.0, 1.0), smoothstep(2.0, 12.0, len / thin));
    if (abs(past) >= body || abs(x) > max(sqrt(body * body - past * past), 0.75 * px)) discard;
    frag = CxMotionVec(vCur, vPrev);
}
