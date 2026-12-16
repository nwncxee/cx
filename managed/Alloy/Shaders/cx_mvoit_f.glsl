#version 460 core
layout(binding = 0) uniform sampler2D uAccum;
layout(binding = 1) uniform sampler2D uReveal;
out vec4 frag;
#include "cx_oitmean.glsl"
void main()
{
    ivec2 p = ivec2(gl_FragCoord.xy);
    frag = CxOitMean(p, texelFetch(uReveal, p, 0).r);
}
