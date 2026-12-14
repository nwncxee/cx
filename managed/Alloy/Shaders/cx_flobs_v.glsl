// Waterline-aware top-down solid obstacle depth vertex stage (FluidObs).
// Transforms solid world geometry into the reversed-depth top-down orthographic obstacle map
// and carries world Z and rotated diffuse UVs so cx_flobs_f can discard overhead overhangs
// above local waterZ and alpha-test Cutout geometry accurately.
#version 460 core
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec2 aUV;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
#include "cx_bone_v.glsl"
uniform mat4 uVP;
uniform int uDrawBase;
invariant gl_Position;
out vec2 vUV;
out float vWorldZ;
flat out int vDraw;
void main()
{
    int id = CxSlot(uDrawBase + gl_DrawID);
    CxDraw d = uDraw[id];
    vDraw = id;
    vUV = vec2(d.rot.x * aUV.x - d.rot.y * aUV.y, d.rot.y * aUV.x + d.rot.x * aUV.y);
    vec4 pos = vec4(aPos, 1.0);
    int bb = CxBoneBase(d);
    if (bb >= 0) pos = CxSkinMat(bb) * vec4(aPos, 1.0);
    vec4 wpos = d.model * pos;
    vWorldZ = wpos.z;
    if (bb >= 0) gl_Position = uVP * d.model * pos;
    else gl_Position = uVP * d.model * vec4(aPos, 1.0);
}
