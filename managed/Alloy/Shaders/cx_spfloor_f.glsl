// The floor a free fluid runs over, seen from above (SpillFloor): the depth of the highest solid surface, lowered by the
// material's own relief.
#version 460 core
in vec2 vUV;
in float vWorldZ;
flat in int vDraw;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_plt.glsl"
#include "cx_slotbits.glsl"
#include "cx_spill.glsl"
#include "cx_surfaceframe.glsl"
uniform sampler2D uTex;
uniform sampler2D uNrmTex;
uniform sampler2D uHeightTex;
#include "cx_spill_relief.glsl"
/// What a texel of the capture spans, m (cx_core::alloy::sims::spill::field::CELL).
const float CX_SPILL_CELL = 0.01;
uniform float uAlphaCut;
void main()
{
    int slots = int(uDraw[vDraw].pbr.w);
    vec2 du = dFdx(vUV), dv = dFdy(vUV);
    if (uAlphaCut >= 0.0)
    {
        float mul = uDraw[vDraw].rot.w;
        if (mul <= uAlphaCut) discard;
        if ((slots & CX_SLOT_ENV) == 0 && CxDiffuse(uTex, vUV, 0.0, vDraw).a * mul <= uAlphaCut) discard;
    }
    float low = (1.0 - CxSpillHeight(slots, vUV, du, dv, vec2(CX_SPILL_CELL))) * CX_SPILL_RELIEF;
    gl_FragDepth = gl_FragCoord.z - low / CX_SPILL_DEPTH;
}
