#version 460 core
// CX-189: single-pass coverage resolve -- composites covered MSAA samples over the lit frame,
// marks partially covered pixels in the reactive mask, and writes back the half-covered depth.
// Uncovered pixels (uColMs fast-cleared to zero) discard before reading depth or touching any target.
#include "cx_reactive.glsl"
uniform sampler2DMS uColMs;
uniform sampler2DMS uDepthMs;
layout(location = 0) out vec4 frag;
void main()
{
    ivec2 p = ivec2(gl_FragCoord.xy);
    int n = clamp(textureSamples(uColMs), 1, 8);
    vec3 sum = vec3(0.0);
    int k = 0;
    int bgIdx = -1;
    for (int i = 0; i < n; i++)
    {
        vec4 s = texelFetch(uColMs, p, i);
        if (s.a > 0.0) { sum += s.rgb; k++; }
        else if (bgIdx < 0) bgIdx = i;
    }
    if (k == 0) discard;
    float share = float(k) / float(n);
    frag = vec4(sum / float(n), share);
    fragReact = CxReactive(min(share, 1.0 - share));
    if (k * 2 < n && bgIdx >= 0)
    {
        gl_FragDepth = texelFetch(uDepthMs, p, bgIdx).r;
        return;
    }
    float d[8];
    for (int i = 0; i < n; i++)
    {
        float v = texelFetch(uDepthMs, p, i).r;
        int j = i;
        for (; j > 0 && d[j - 1] < v; j--) d[j] = d[j - 1];   // nearest first: the world depth is reversed
        d[j] = v;
    }
    gl_FragDepth = d[max(n / 2 - 1, 0)];
}
