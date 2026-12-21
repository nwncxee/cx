#version 460 core
in vec2 vUV;
in vec3 vWorld;
in float vDepth;
flat in int vDraw;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
uniform sampler2D uTex;
uniform float uAlphaCut;
uniform vec4 uHlColor;   // rgb unused by the glow; a > 0 on a blended batch, whose coverage is its alpha
out vec4 frag;
#include "cx_lodalpha.glsl"
#include "cx_keyhole.glsl"
#include "cx_plt.glsl"
// How much of the pixel the highlighted object's own surface hides: whole where the colour pass draws it solid, its
// alpha where it blends. The batches lay over each other as One, 1 - a, so alpha ends as 1 - the product of (1 - a).
void main()
{
    if (CxKeyhole(uDraw[vDraw].rot.z, vWorld, vDepth) < 0.0) discard;
    float a = (int(uDraw[vDraw].pbr.w) & 64) != 0 ? 1.0 : CxLodAlpha(CxDiffuse(uTex, vUV, uLodBias, vDraw).a);
    // the colour pass cuts on the texture's alpha alone, so a faded draw still hides its share
    if (uAlphaCut >= 0.0 && a <= uAlphaCut) discard;
    float cover = uHlColor.a > 0.0 ? clamp(a * uDraw[vDraw].rot.w, 0.0, 1.0) : 1.0;
    if (cover <= 0.0) discard;
    frag = vec4(uHlColor.rgb * cover, cover);
}
