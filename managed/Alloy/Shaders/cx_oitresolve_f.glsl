#version 460 core
#ifdef CX_OIT_REACT_ONLY
layout(location = 0) out float fragReact;
uniform sampler2D uReveal;
uniform int uBlendDepth;
void main()
{
    ivec2 p = ivec2(gl_FragCoord.xy);
    float reveal = texelFetch(uReveal, p, 0).r;
    if (!(reveal < 1.0)) discard;
    float cov = clamp(1.0 - max(reveal, 0.0), 0.0, 1.0);
    float reactCov = uBlendDepth != 0 ? min(cov, (1.0 - cov) * 2.0) : cov;
    fragReact = clamp(reactCov, 0.0, 0.9);
}
#else
out vec4 frag;
#include "cx_reactive.glsl"
uniform sampler2D uAccum;
uniform sampler2D uReveal;
uniform int uViz;
uniform int uBlendDepth;
void main()
{
    ivec2 p = ivec2(gl_FragCoord.xy);
    float reveal = texelFetch(uReveal, p, 0).r;
    fragReact = 0.0;
    if (uViz == 1) { frag = vec4(vec3(reveal), 1.0); return; }
    if (uViz == 2) { vec4 a = texelFetch(uAccum, p, 0); frag = vec4(a.rgb / max(a.a, 1e-5), 1.0); return; }
    if (uViz == 3) { frag = vec4(vec3(texelFetch(uAccum, p, 0).a * 0.1), 1.0); return; }
    if (!(reveal < 1.0)) discard;   // also NaN: nothing well-formed wrote here
    reveal = max(reveal, 0.0);
    vec4 accum = texelFetch(uAccum, p, 0);
    vec3 c = accum.rgb / max(accum.a, 1e-5);
    if (any(isinf(c)) || any(isnan(c))) c = vec3(0.0);
    frag = vec4(c, reveal);
    float cov = clamp(1.0 - reveal, 0.0, 1.0);
    // With VkBlendDepth active, dense coverage owns the pixel's depth and motion vector, so only semi-transparent
    // fringes suppress FSR/TAA temporal history.
    float reactCov = uBlendDepth != 0 ? min(cov, (1.0 - cov) * 2.0) : cov;
    fragReact = CxReactiveAlpha(reactCov);
}
#endif
