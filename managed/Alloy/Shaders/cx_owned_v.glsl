#version 460 core
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec2 aUV;
#include "cx_drawbuf.glsl"
#include "cx_featdecl.glsl"
uniform mat4 uVP;
uniform int uDrawBase;
invariant gl_Position;
out vec2 vUV;
flat out float vAlpha;         // #126: the per-draw alpha multiplier, forwarded rather than re-read
flat out float vHidden;        // fog-of-war hidden term (1 - reveal), 0 everywhere outside unexplored tiles/statics
out vec3 vWorld;               // the sky band's ray
flat out int vDraw;            // the record slot, which is also what the bindless rewrite samples by
#include "cx_bone_v.glsl"
#ifdef CX_UNLIT_ENV
layout(location = 2) in vec3 aNrm;
out vec3 vEnv;                 // where the reflected map is read; z: 0 reflects nothing, 1 no map to read, 2 a map
#include "cx_slotbits.glsl"
#include "cx_envcoords.glsl"
// The view's axes and place come out of the projection the draw goes through, jitter and all: its clip w is the view
// depth, so the last row is the view's z, and the first two are x and y with a share of z.
vec2 CxOwnedEnvUv(vec3 n)
{
    mat3 rows = transpose(mat3(uVP));
    vec3 z = -vec3(uVP[0].w, uVP[1].w, uVP[2].w);
    vec2 lean = vec2(dot(rows[0], z), dot(rows[1], z));
    vec3 x = normalize(rows[0] - lean.x * z), y = cross(z, x);
    vec2 pos = (gl_Position.xy + lean * gl_Position.w) / vec2(dot(rows[0], x), dot(rows[1], y));
    n /= max(length(n), 1e-8);
    return CxEnvCoords(vec3(dot(n, x), dot(n, y), dot(n, z)), vec3(pos, -gl_Position.w));
}
#endif
void main()
{
    int id = CxSlot(uDrawBase + gl_DrawID);
    CxDraw d = uDraw[id];
    vDraw = id;
    vec4 pos = vec4(aPos, 1.0);
    int bb = CxBoneBase(d);
    if (bb >= 0) pos = CxSkinMat(bb) * vec4(aPos, 1.0);
    // The skinned arm and the rigid one are the depth stage's own, character for character (#262), so the
    // prepass re-tests the same sequence of operations under `invariant`.
    if (bb >= 0) gl_Position = uVP * d.model * pos;
    else gl_Position = uVP * d.model * vec4(aPos, 1.0);
    vUV = vec2(d.rot.x * aUV.x - d.rot.y * aUV.y, d.rot.y * aUV.x + d.rot.x * aUV.y);
    vAlpha = d.rot.w;
    vHidden = d.ext2.w;
    vWorld = (d.model * pos).xyz;
#ifdef CX_UNLIT_ENV
    int slots = int(d.pbr.w);
    vEnv = vec3(0.0);
    if ((slots & CX_SLOT_ENV) != 0)
        vEnv = vec3(CxOwnedEnvUv(mat3(d.model) * (bb >= 0 ? mat3(CxSkinMat(bb)) * aNrm : aNrm)), (slots & CX_SLOT_FLOW) != 0 ? 2.0 : 1.0);
#endif
}
