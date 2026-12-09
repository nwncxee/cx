// looks: character rim light (cx.shader slot "rim", lit stage). A creature's silhouette catches the area's light at
// grazing angles, lifting it off a busy background. CX_PLUG_LOOKLIT.y is its strength.
#include "cx_plug_params.glsl"

vec3 CxPlugRim(CxDraw d, vec3 N, vec3 V, float sunVis)
{
    float rim = CX_PLUG_LOOKLIT.y;
    if (rim <= 0.0 || d.emi.w >= 0.0 || uCapture != 0) return vec3(0.0);
    return (uAreaAmbient + uAreaDiffuse * sunVis) * (rim * pow(1.0 - max(dot(N, V), 0.0), 4.0));
}
