#version 460 core
in vec2 vUV;
flat in float vAlpha;
flat in float vHidden;
in vec3 vWorld;
flat in int vDraw;
uniform sampler2D uTex;
uniform float uLodBias;        // #391
uniform int uViz;
// The sky draws set this to the horizon band's width in ray-elevation (dir.z): every ray at or
// below the horizon is FULLY fogged, fading to the raw dome by that much above it. 0 = an ordinary
// unlit part, which is never fogged. Culled ground reveals the dome's lower half, and this is what
// makes that half the exact colour the ground had converged to (CullPass.FogCull).
uniform float uSkyFog;
// #126: the engine's fAlphaDiscardValue -- 0.2 on the classes it draws under Enable(1), -1.0 (i.e.
// no test at all) on the rest. A uniform here because the class is a per-batch fact.
uniform float uAlphaCut;
// #222: the constant colour PartTriMesh::Mat sets before the draw. White for every ordinary unlit
// part; the SCENE'S FOG COLOUR for a part whose gob carries the +0x19 tint byte, which is what the
// skyfade gob is. A uniform rather than a per-draw record field because the whole unlit class shares
// one value and the sky changes it at most once per role.
uniform vec3 uTint;
uniform int uDisplayBlend;
layout(location = 0) out vec4 frag;
#ifndef CX_GLOW_WRITE
#define CX_GLOW_WRITE 0
#endif
// The scene target is LINEAR, so the texel's display-space encode comes off; the 8-bit glow layer holds
// display space as the stock target does, so there the texel goes in as it is. CxLinear's exponent.
vec3 CxOwnedAlbedo(vec3 tinted, bool glow)
{
    return glow ? tinted : pow(max(tinted, vec3(0.0)), vec3($SRGB$));
}
#include "cx_fogdecl.glsl"
#include "cx_fogmix.glsl"
#include "cx_oitout.glsl"
void main()
{
    if (uViz == 4) { frag = vec4(1.0, 0.0, 1.0, 1.0); return; }
    vec4 t = texture(uTex, vUV, uLodBias);
    if (uAlphaCut >= 0.0 && t.a <= uAlphaCut) discard;
    bool disp = CX_GLOW_WRITE != 0 || uDisplayBlend != 0;
    vec3 rgb = CxOwnedAlbedo(t.rgb * uTint, disp);
    // the sky's horizon band only -- an unlit PART is never fogged (vanilla compiles it FOG 0)
    if (uSkyFog > 0.0) rgb = CxFogSky(rgb, vWorld, uSkyFog);
    // Fog of war still hides unlit parts on unexplored tiles and static placeables (vHidden == 0 everywhere else).
    if (vHidden > 0.0)
    {
        float reveal = 1.0 - vHidden;
        float dist = uFogOrigin.w > 0.0 ? distance(vWorld, uFogOrigin.xyz) : distance(vWorld, uEyePos);
        float start = reveal * uFogParams.y;
        float end = reveal * uFogParams.z + 0.1;
        float f = clamp((dist - start) / max(end - start, 1e-4), 0.0, 1.0);
        if (CX_GLOW_WRITE != 0) rgb *= (1.0 - f);
        else
        {
            vec3 g = vec3(1.0 / $SRGB$);
            vec3 target = pow(max(uFogColor.rgb * (reveal * reveal), vec3(0.0)), g);
            if (disp) rgb = mix(rgb, target, f);
            else rgb = pow(max(mix(pow(max(rgb, vec3(0.0)), g), target, f), vec3(0.0)), vec3($SRGB$));
        }
    }
    frag = CxOitOut(vec4(rgb, t.a * vAlpha));
}
