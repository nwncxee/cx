//=============================================================================
// cx_se_shade -- sky pass, every frame: how much of the sun's light (Selune's by
// night) comes through the clouds, on a map of the country round the eye
// (skyShade, CLOUD_SHADE_KM across). Its mips are the mean about a point.
// The shafts of light are marched through it (cx_se_shafts); with SHAFTS 0
// nothing is.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(r16f) uniform writeonly image2D skyShade;

void main()
{
    ivec2 i = ivec2(gl_GlobalInvocationID.xy);
    vec3 Ld;
    if (SHAFTS <= 0.0 || CLOUDS <= 0.0 || CloudShadeLight(Ld) <= 0.0)
        return;
    vec2 at = CloudShadeMid() + ((vec2(i) + 0.5) / CLOUD_SHADE_SIDE - 0.5) * CLOUD_SHADE_KM;
    imageStore(skyShade, i, vec4(CloudSunThrough(vec3(at, 0.0), Ld, SkyCloudsNow(), 8)));
}
