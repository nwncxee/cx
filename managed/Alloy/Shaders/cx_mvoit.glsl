#include "cx_oitweight.glsl"
layout(binding = 14) uniform sampler2D uModelFront;
layout(location = 1) out float oReveal;
void main()
{
    CxModelShade();
    float a = clamp(frag.a, 0.0, 1.0);
    if (!(a > 0.0)) discard;
    float z = 1.0 / max(gl_FragCoord.w, 1e-5);
    float front = texelFetch(uModelFront, ivec2(gl_FragCoord.xy), 0).r;
    float dz = front > 0.0 ? max(0.0, z - front) : 0.0;
    oReveal = a;
    frag = vec4(frag.rgb * a, a) * CxOitWeight(a, z, dz);
}
