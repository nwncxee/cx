// grade: slot "haze", the fog (cx_fog). Guarded: a stage may take more than one slot that reads the parameters.
#ifndef CX_PLUG_PARAMS_IN
#define CX_PLUG_PARAMS_IN
#include "cx_plug_params.glsl"
#endif
float CxHazeT(vec3 world)
{
    float k = uFogHaze.x * CX_PLUG_HAZE.x;
    return k > 0.0 ? exp(-distance(world, uEyePos) * k) : 1.0;
}
// toward the sky's colour with distance, brighter looking toward the sun (a Henyey-Greenstein lobe, 1 at g 0)
vec3 CxHaze(vec3 lin, vec3 world)
{
    float k = uFogHaze.x * CX_PLUG_HAZE.x;
    if (k <= 0.0) return lin;
    vec3 v = world - uEyePos;
    float d = length(v);
    float t = exp(-d * k);
    float g = CX_PLUG_HAZE.z;
    float mu = dot(v / max(d, 1e-4), uFogSun.xyz);
    float lobe = (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * mu, 1e-4), 1.5);
    return lin * t + uFogHazeColor * (1.0 + CX_PLUG_HAZE.y * lobe) * (1.0 - t);
}
