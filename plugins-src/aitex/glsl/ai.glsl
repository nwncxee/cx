#include "cx_plug_params.glsl"
// aitex: CX_PLUG_AITEX.x is the relief depth where a material sets none, .y how strongly a derived map shapes the surface
float CxPlugReliefDepth(float matDepth, bool derived)
{
    return (matDepth != 0.0 ? matDepth : CX_PLUG_AITEX.x) * (derived ? CX_PLUG_AITEX.y : 1.0);
}
float CxPlugReliefOcclusion(float o, bool derived)
{
    return o * (derived ? CX_PLUG_AITEX.y : 1.0);
}
vec2 CxPlugNormalXY(vec2 xy, bool derived)
{
    return derived ? xy * CX_PLUG_AITEX.y : xy;
}
