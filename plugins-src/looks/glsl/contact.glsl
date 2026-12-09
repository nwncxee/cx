// looks: contact shadows (cx.shader slot "contact", lit stage). A short march toward the sun through the prepass depth
// catches the small occluders (feet, props, creases) a cascade texel is too coarse for. 1 = clear, 0 = blocked. uVP is
// the jittered matrix the prepass drew with. CX_PLUG_LOOKLIT.w is the ray's length in metres.
#include "cx_plug_params.glsl"
#define CX_CONTACT_STEPS 12
/// Depth this far in front of the ray blocks it (metres); anything deeper is a surface behind, not a blocker.
const float CX_CONTACT_THICK = 0.3;

float CxPlugContact(vec3 world, vec3 ng, float viewW)
{
    float reach = CX_PLUG_LOOKLIT.w;
    if (reach <= 0.0) return 1.0;
    vec2 size = vec2(textureSize(uSceneDepth, 0));
    // interleaved gradient noise: the steps land differently per pixel, and TAA/FSR averages the banding away
    float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec3 start = world + ng * (0.02 + viewW * 0.002);   // off the surface, more with distance as depth precision falls
    for (int i = 0; i < CX_CONTACT_STEPS; i++)
    {
        vec4 q = uVP * vec4(start + uAreaDir * (reach * (float(i) + jitter) / float(CX_CONTACT_STEPS)), 1.0);
        if (q.w <= 0.0) break;
        vec2 uv = q.xy / q.w * 0.5 + 0.5;
        if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) break;
        float scene = CxDepthViewZ(texelFetch(uSceneDepth, ivec2(uv * size), 0).r, uDecalZ);
        float dz = q.w - scene;
        if (dz > 0.02 && dz < CX_CONTACT_THICK) return 0.0;
    }
    return 1.0;
}
