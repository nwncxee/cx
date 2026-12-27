#version 460 core
// The area change (cx_core::ui::area_swap): the picture between two areas is the look's (cx_areachange). By the end of the
// arrival it has given way to the frame under it, whatever the look answers.
const int CX_AREA_STILL = 6;
in vec2 vUV;
out vec4 oColor;
#include "cx_areachangein.glsl"
// a compiler's complaint about a look names the line of its own file
#line 0
#include "cx_areachange.glsl"
void main()
{
    CxAreaChange a = CxAreaChange(vec2(vUV.x, 1.0 - vUV.y), uHow.x, uWhen.x, uWhen.y, uWhen.z, uWhen.w, uHow.y, int(uHow.w));
    if (a.style == CX_AREA_STILL)
    {
        // no look at all, whoever ships one: the area left stands as it was, a little darker, over a line for the load
        vec3 col = CxAreaOld(a.uv) * mix(1.0, 0.62, a.leave);
        float line = step(1.0 - 0.004, a.uv.y) * step(a.uv.x, a.progress);
        oColor = vec4(mix(col, vec3(0.75), line * 0.8), uHow.z * (1.0 - smoothstep(0.0, 0.3, a.arrive)));
        return;
    }
    oColor = vec4(CxAreaChangeShade(a), uHow.z * (1.0 - smoothstep(0.75, 1.0, a.arrive)));
}
