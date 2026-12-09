#version 460 core
layout(location = 0) in vec3 vBary;
layout(location = 1) in vec3 vNrm;
layout(location = 2) flat in vec3 vW0;
layout(location = 3) flat in vec3 vW1;
layout(location = 4) flat in vec3 vW2;
uniform vec4 uBakeLight;   // xyz = position, w = the lit radius (GetLightAdjustedRadius)
uniform vec3 uBakeColor;   // the walk's colour, linearised in CxPointLight exactly as the loop does
uniform int uBakeMode;     // 0 = coverage only (A' alpha 1), 1 = one light's contribution, additive
uniform int uBakeChan;     // CX-56: the light's place in the rect's pick 0..3; 4 = not picked (LightmapBake.Channels)
uniform int uBakeCube;     // the scratch cube this light's shadow is in: slot 0 on GL, the step's own on Vulkan
uniform vec4 uBakePlug;    // cx.bake: the owning plugin's vector, read by cx_plug_bake.glsl; zero with none
layout(location = 0) out vec4 oA;   // sum rgb, coverage alpha
layout(location = 1) out vec4 oB;   // sum luminance * direction
layout(location = 2) out vec4 oC;   // CX-56: per channel, the luminance a mover can take back (all but the floor)
#define CX_PIXEL gl_FragCoord.xy
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_plug_bake.glsl"

// Medium-scale static crevice openness (0.30 in tight corners/contacts .. 1.0 in open shadow)
// measured continuously from how close the static shadow cube's occluder sits to the receiver.
float CxBakeCrevice(int slot, vec3 worldPos)
{
    if (uLocalCubes <= 0 || slot < 0 || slot >= uLocalCubes) return 1.0;
    vec4 L = uLocalLight[slot];
    float far = L.w, near = uLocalPlane.x;
    vec3 d = worldPos - L.xyz;
    float m = max(max(abs(d.x), abs(d.y)), abs(d.z));
    if (far <= near || m <= near + CX_LOCAL_BIAS || m >= far) return 1.0;
    float mb = CxCubeDist(texture(uLocalShadowRaw, vec4(d, float(slot))).r, near, far);
    return mix(0.30, 1.0, smoothstep(0.0, 2.5, max(m - mb, 0.0)));
}

void main()
{
    if (uBakeMode == 0) { oA = vec4(0.0, 0.0, 0.0, 1.0); oB = vec4(0.0); oC = vec4(0.0); return; }
    // a pushed texel shades the face's nearest interior point: barycentrics clamped back into the triangle
    vec3 b = max(vBary, vec3(0.0));
    b /= max(b.x + b.y + b.z, 1e-6);
    vec3 vWorld = b.x * vW0 + b.y * vW1 + b.z * vW2;
    vec3 N = normalize(vNrm);
    vec3 c, L; float att, f2, ndlRaw, ndl;
    // past the light's authored reach nothing lands, a plugin's term included: the builder's dark stays dark (ADR 0038)
    if (!CxPointLight(uBakeLight, uBakeColor, vWorld, N, c, L, att, f2, ndlRaw, ndl)) discard;
    bool front = ndl > 0.0;
    if (!front && !CxPlugBakeBackLit(uBakePlug)) discard;
    // the step's slot of the scratch array: the same receiver the frame's cube slots go through
    float sh = front ? CxLocalShadow(uBakeCube, vWorld, N, ndlRaw, 0.0, 0.0) : 0.0;
    vec3 unsh = CxPointDiffuse(c, att, ndlRaw, ndl);
    if (!front) unsh = vec3(0.0);   // a back face takes the plugin's term alone, as it took nothing before
    vec3 lit = unsh * mix(uLocalFloor, 1.0, sh);
    vec3 direct = unsh * sh;
    float gi = uLocalSoft.w;
    if (gi > 0.0)
    {
        float crevice = sh < 0.99 ? CxBakeCrevice(uBakeCube, vWorld) : 1.0;
        // Crevice-occluded indirect fill on shadowed front-facing surfaces (never leaks through roofs/walls).
        float fill = max(uLocalFloor, gi * 0.25) * mix(1.0, crevice, clamp(gi * 2.0, 0.0, 1.0));
        lit = direct + max(unsh, vec3(0.0)) * ((1.0 - sh) * fill);
    }
    // the plugin's light added to this texel, from the light's colour and falloff alone; zero by default
    vec3 bounce = CxPlugBakeAdd(uBakePlug, c, att);
    float directLum = dot(direct, vec3(0.2126, 0.7152, 0.0722));
    float lum = dot(lit, vec3(0.2126, 0.7152, 0.0722));
    float lumB = dot(bounce, vec3(0.2126, 0.7152, 0.0722));
    oA = vec4(lit + bounce, 0.0);
    // Keep the light direction vector continuous across shadow edges so uLmB and CxSurfFade never snap; the
    // plugin's term arrives along the texel's own normal, so a texel lit only by it decodes facing out, not black
    oB = vec4(lum * L + lumB * N, 0.0);
    // what a mover standing in this light's path removes: only direct light (the plugin's term and baked GI stay)
    float mover = gi > 0.0 ? directLum : (lum - uLocalFloor * dot(unsh, vec3(0.2126, 0.7152, 0.0722)));
    oC = uBakeChan < 4 ? vec4(equal(ivec4(uBakeChan), ivec4(0, 1, 2, 3))) * max(mover, 0.0) : vec4(0.0);
}
