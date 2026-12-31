// The colour of the ground seen from above (GroundColour), for the grass that takes its own from there: what the highest solid
// surface of each texel is painted, display space, its material's tint in it, and in alpha how high it stands. Alpha 0 is a
// texel nothing covers.
#version 460 core
in vec2 vUV;
in float vWorldZ;
flat in int vDraw;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_plt.glsl"
#include "cx_slotbits.glsl"
uniform sampler2D uTex;
uniform float uAlphaCut;
layout(location = 0) out vec4 frag;
void main()
{
    vec4 texel = CxDiffuse(uTex, vUV, 0.0, vDraw);
    // the lit stage multiplies the tint over the colour made linear
    vec3 tint = pow(clamp(uDraw[vDraw].dif.rgb, 0.0, 1.0), vec3(1.0 / $SRGB$));
    frag = vec4(texel.rgb * tint, max(gl_FragCoord.z, 1.0 / 255.0));
}
