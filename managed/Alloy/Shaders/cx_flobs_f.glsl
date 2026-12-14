// Waterline-aware top-down solid obstacle depth fragment stage (FluidObs).
// Where an authored water mesh exists in uFlWaterDep, discards solid fragments floating strictly
// above the waterline slab (bowsprits, yardarms, sails, bridge decks, overhanging pier planks,
// tree canopies, roofs, balconies, flared upper ship decks) so the true underwater seabed and
// low overtoppable shores remain intact, while alpha-testing Cutout batches via CxDiffuse.
#version 460 core
in vec2 vUV;
in float vWorldZ;
flat in int vDraw;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_fluidblk.glsl"
#include "cx_plt.glsl"
uniform sampler2D uTex;
uniform sampler2D uFlWaterDep;
uniform float uAlphaCut;
void main()
{
    ivec2 tc = clamp(ivec2(gl_FragCoord.xy), ivec2(0), ivec2(511));
    float wD = texelFetch(uFlWaterDep, tc, 0).r;
    if (!isnan(wD) && !isinf(wD) && wD > 1e-4)
    {
        float zBot = uFlOcean.w - CX_FL_OBS_Z_BELOW;
        float zTop = uFlOcean.w + CX_FL_OBS_Z_ABOVE;
        float waterZ = mix(zBot, zTop, clamp(wD, 0.0, 1.0));
        if (vWorldZ > waterZ + CX_FL_OBS_SLAB_ABOVE) discard;
    }
    if (uAlphaCut >= 0.0)
    {
        float mul = uDraw[vDraw].rot.w;
        if (mul <= uAlphaCut) discard;
        if ((int(uDraw[vDraw].pbr.w) & 64) == 0)
        {
            if (CxDiffuse(uTex, vUV, 0.0, vDraw).a * mul <= uAlphaCut) discard;
        }
    }
}
