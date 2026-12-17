// GPU fluid splash particle fragment stage: linear HDR premultiplied alpha output.
// Shades crisp specular-lit water droplets (kind 0), frothy ambient+firelight spray plumes (kind 1),
// glistening dark wet stone/deck puddles with fire/sky glints (kind 2), expanding water impact
// rings (kind 3), and lacy frothy overtopping foam wash sheets on quays & ship decks (kind 4).
#version 460 core
#define CX_FS 1
#define CX_LIGHT_LITE 1

in vec2 vQuad;
in vec3 vWorld;
in float vDepth;
in float vAgeNorm;
flat in float vKind;
flat in float vSeed;
in vec3 vVel;

#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
#include "cx_pass.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_keyfog.glsl"
#include "cx_depthlin.glsl"
#include "cx_raymarch.glsl"
#include "cx_reactive.glsl"

uniform sampler2D uFbDepth;
uniform samplerCube uProbe;
uniform vec2 uNearFar;

out vec4 frag;

vec3 CxFlPartSky(vec3 dir)
{
    vec3 d = normalize(dir);
    if (uProbeMips > 0.0)
    {
        float lod = clamp(1.0, 0.0, max(uProbeMips - 1.0, 0.0));
        return textureLod(uProbe, d, lod).rgb * clamp(uProbeGain, 0.55, 1.15);
    }
    float up = clamp(d.z * 0.5 + 0.5, 0.0, 1.0);
    vec3 horizon = mix(uAreaAmbient * 0.90, uFogSkyColor * 0.90, 0.50);
    vec3 zenith = uAreaAmbient * 1.15 + uAreaDiffuse * 0.24;
    float sunGlow = pow(max(dot(d, uAreaDir), 0.0), 14.0);
    return mix(horizon, zenith, up) + uAreaDiffuse * (sunGlow * 0.42);
}

float CxFlPartHash2(vec2 p)
{
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

float CxFlPartValueNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = CxFlPartHash2(i);
    float b = CxFlPartHash2(i + vec2(1.0, 0.0));
    float c = CxFlPartHash2(i + vec2(0.0, 1.0));
    float d = CxFlPartHash2(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

/// Procedural lacy sea-foam web for frothy spray plumes and overtopping quay/deck wash sheets.
float CxFlPartLace(vec2 p)
{
    float n0 = CxFlPartValueNoise(p);
    float n1 = CxFlPartValueNoise(p * 2.35 + vec2(3.7, -2.1));
    float raw = n0 * 0.55 + n1 * 0.45;
    float web = 1.0 - abs(raw * 2.0 - 1.0);
    return clamp(mix(raw, web * web, 0.65), 0.0, 1.0);
}

void main()
{
    vec3 V = normalize(uEyePos - vWorld);
    vec2 scrUv = clamp(gl_FragCoord.xy * uPixel.xy, vec2(0.001), vec2(0.999));
    float sceneZ = CxMarchZ(uFbDepth, uNearFar, scrUv);
    float depthGap = sceneZ - vDepth;

    vec3 rgb = vec3(0.0);
    float alpha = 0.0;

    if (vKind < 0.5)
    {
        // ---- Kind 0: Crisp, bright specular-lit airborne water droplet ----------------------
        float r2 = dot(vQuad, vQuad);
        if (r2 >= 1.0) discard;
        float z = sqrt(1.0 - r2);
        vec3 upRef = abs(V.z) < 0.95 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
        vec3 rAxis = normalize(cross(upRef, V));
        vec3 uAxis = cross(V, rAxis);
        vec3 N = normalize(rAxis * vQuad.x + uAxis * vQuad.y + V * z);

        vec3 pointSpec;
        vec3 pointDiffuse = CxClusteredLight(vWorld, N, V, vDepth, 0.0, 0.12, 1.0, pointSpec);

        float f0 = clamp(1.0 - z, 0.0, 1.0);
        float f02 = f0 * f0;
        float fres = 0.04 + 0.96 * (f02 * f02 * f0);

        vec3 skyRefl = CxFlPartSky(reflect(-V, N)) * 0.65;
        vec3 body = (CxFlPartSky(-V) * 0.25 + uAreaAmbient * 0.55 + uAreaDiffuse * 0.22 + pointDiffuse * 0.45)
                  * vec3(0.70, 0.82, 0.86);
        vec3 H = normalize(V + uAreaDir);
        float glint = pow(max(dot(N, H), 0.0), 64.0) * 0.60 * fres;
        vec3 fireGlint = (pointSpec / (vec3(1.0) + pointSpec * 0.45)) * (0.24 * fres);

        // Softly bounded translucent water droplets (never blinding HDR welding sparks).
        vec3 dropRaw = mix(body, skyRefl, fres) + uAreaDiffuse * glint + fireGlint;
        rgb = dropRaw / (vec3(1.0) + dropRaw * 0.70);
        float edge = smoothstep(1.0, 0.28, r2);
        float lifeFade = smoothstep(0.0, 0.06, vAgeNorm) * (1.0 - smoothstep(0.72, 1.0, vAgeNorm));
        float softDepth = smoothstep(-0.02, 0.16, depthGap);
        alpha = edge * lifeFade * softDepth * mix(0.28, 0.56, fres);
    }
    else if (vKind < 1.5)
    {
        // ---- Kind 1: Realistic frothy translucent sea-spray plume ---------------------------
        float r = length(vQuad);
        if (r >= 1.0) discard;
        float ang = atan(vQuad.y, vQuad.x);
        float puff = 0.78 + 0.13 * sin(ang * 3.0 + vSeed * 19.3) + 0.08 * cos(ang * 5.0 - vSeed * 11.7);
        float baseMask = smoothstep(puff, 0.06, r);
        if (baseMask <= 0.01) discard;
        float wisp = CxFlPartLace(vQuad * 2.2 + vec2(vSeed * 13.7, vAgeNorm * 1.4));
        float mask = baseMask * baseMask * mix(0.62, 1.25, wisp);

        vec3 N = normalize(mix(vec3(0.0, 0.0, 1.0), V, 0.45));
        vec3 pointDiffuse = CxClusteredDiffuse(vWorld, N, vDepth);
        float fwdScatter = pow(max(dot(-V, uAreaDir), 0.0), 3.0);
        vec3 skyFill = CxFlPartSky(vec3(0.0, 0.0, 1.0)) * 0.42;

        vec3 sprayRaw = uAreaAmbient * 1.02 + skyFill
                      + uAreaDiffuse * (0.44 + 0.50 * fwdScatter)
                      + pointDiffuse * 0.95;
        vec3 sprayLight = sprayRaw / (vec3(1.0) + sprayRaw * 0.45);
        rgb = vec3(0.86, 0.91, 0.95) * sprayLight;

        float lifeFade = smoothstep(0.0, 0.08, vAgeNorm) * (1.0 - smoothstep(0.32, 1.0, vAgeNorm));
        // Tight soft-depth window lets rock-bounce spray sit crisply right on boulders & rock ledges.
        float softDepth = smoothstep(-0.04, 0.14, depthGap);
        alpha = clamp(mask * lifeFade * softDepth * 0.42, 0.0, 0.62);
    }
    else if (vKind < 2.5)
    {
        // ---- Kind 2: Lingering liquid water puddle pooled on stone quay / ship deck ---------
        float r = length(vQuad);
        if (r >= 1.0) discard;

        // Organic irregular puddle contour using world-space noise + angular harmonics (never a geometric oval).
        float ang = atan(vQuad.y, vQuad.x);
        float nPool = CxFlPartValueNoise(vWorld.xy * 2.6 + vec2(vSeed * 11.3, -vSeed * 7.9)) * 0.65
                    + CxFlPartValueNoise(vWorld.xy * 6.2 - vec2(vSeed * 5.1, vSeed * 13.7)) * 0.35;
        float shape = 0.56 + 0.13 * sin(ang * 3.0 + vSeed * 17.3)
                           + 0.08 * cos(ang * 5.0 - vSeed * 23.1)
                           + 0.18 * (nPool - 0.5);
        // Natural evaporation shrinks the pool inward from its shallowest edges over the final 45% of lifetime.
        float evap = smoothstep(0.55, 1.0, vAgeNorm);
        float effShape = max(shape - evap * 0.34, 0.05);
        // Soft wet feathered contour so puddles blend naturally into cobblestone crevices (never hard paint blobs).
        float poolCore = smoothstep(effShape, effShape * 0.22, r);
        float dampHalo = smoothstep(effShape + 0.14, effShape * 0.45, r);
        if (dampHalo <= 0.002) discard;

        // Subtle animated breeze ripples + thin wet meniscus edge slope across the standing pool.
        float tP = CxClock() * 0.001;
        vec2 ripPos = vWorld.xy * 7.5 + vec2(tP * 0.75, -tP * 0.55);
        float rA = CxFlPartValueNoise(ripPos);
        float rBx = CxFlPartValueNoise(ripPos + vec2(0.18, 0.0));
        float rBy = CxFlPartValueNoise(ripPos + vec2(0.0, 0.18));
        vec2 microGrad = vec2(rBx - rA, rBy - rA) * (0.32 * poolCore);

        vec2 rad = r > 1e-4 ? vQuad / r : vec2(1.0, 0.0);
        float meniscus = smoothstep(effShape * 0.65, effShape, r) * (1.0 - smoothstep(effShape, effShape + 0.08, r));
        vec3 N = normalize(vec3(rad * (meniscus * 0.18) + microGrad, 1.0));
        float NdotV = clamp(dot(N, V), 0.0, 1.0);
        float f2 = clamp(1.0 - NdotV, 0.0, 1.0);
        float f22 = f2 * f2;
        float fres = 0.025 + 0.975 * (f22 * f22 * f2);

        vec3 pointSpec;
        vec3 pointDiffuse = CxClusteredLight(vWorld, N, V, vDepth, 0.0, 0.028, 1.0, pointSpec);
        vec3 H = normalize(V + uAreaDir);

        // True dark glossy liquid water: darkens underlying cobblestones via premultiplied alpha while
        // keeping sky & firelight reflections strictly dielectric (never milky/opaque white blobs).
        vec3 rawSky = CxFlPartSky(reflect(-V, N));
        vec3 skyRefl = (rawSky / (vec3(1.0) + rawSky * 1.6)) * clamp(fres * 1.4 + 0.035, 0.035, 0.55);
        vec3 fireGlint = (pointSpec / (vec3(1.0) + pointSpec * 1.4)) * (fres * 0.85);
        vec3 sheenCol = uAreaDiffuse * (pow(max(dot(N, H), 0.0), 120.0) * (fres * 0.90));

        vec3 wetWaterBody = vec3(0.007, 0.022, 0.028) * (uAreaAmbient * 0.55 + pointDiffuse * 0.25 + uAreaDiffuse * 0.20);
        vec3 poolCol = wetWaterBody + skyRefl * poolCore + sheenCol * poolCore + fireGlint * poolCore;
        rgb = poolCol;

        float lifeFade = smoothstep(0.0, 0.04, vAgeNorm) * (1.0 - smoothstep(0.72, 1.0, vAgeNorm));
        // Only render flat puddles where they sit flush on horizontal stone/deck (never hovering off steep rocks).
        float surfaceFit = smoothstep(-0.08, 0.02, depthGap) * (1.0 - smoothstep(0.08, 0.22, depthGap));
        // Translucent darkening water film (cobblestones remain visible underneath, darkened like wet stone).
        float poolAlpha = mix(0.22, 0.54, poolCore);
        alpha = dampHalo * lifeFade * surfaceFit * poolAlpha;
    }
    else if (vKind < 3.5)
    {
        // ---- Kind 3: Subtle translucent water-surface impact ripple sheen -------------------
        float r = length(vQuad);
        if (r >= 1.0) discard;
        float d1 = (r - 0.72) / 0.11;
        float ring1 = exp(-d1 * d1);
        float ringMask = ring1 * smoothstep(1.0, 0.78, r);

        vec2 rad = r > 1e-4 ? vQuad / r : vec2(1.0, 0.0);
        float slope = -d1 * ring1 * 0.28;
        vec3 N = normalize(vec3(rad * slope, 1.0));
        float f3 = clamp(1.0 - clamp(dot(N, V), 0.0, 1.0), 0.0, 1.0);
        float f32 = f3 * f3;
        float fres = 0.03 + 0.97 * (f32 * f32 * f3);

        vec3 pointSpec;
        vec3 pointDiffuse = CxClusteredLight(vWorld, N, V, vDepth, 0.0, 0.09, 1.0, pointSpec);
        vec3 fireGlint = pointSpec / (vec3(1.0) + pointSpec * 0.35);

        vec3 H = normalize(V + uAreaDir);
        float glint = pow(max(dot(N, H), 0.0), 64.0) * 1.1;

        vec3 crestColor = mix(uAreaAmbient * 0.60 + uAreaDiffuse * 0.25 + pointDiffuse * 0.45,
                              CxFlPartSky(reflect(-V, N)) * 0.85, fres);
        rgb = crestColor + uAreaDiffuse * glint + fireGlint * 0.45;
        float omAge = clamp(1.0 - vAgeNorm, 0.0, 1.0);
        float lifeFade = smoothstep(0.0, 0.08, vAgeNorm) * omAge * omAge;
        float softDepth = smoothstep(-0.02, 0.14, depthGap);
        alpha = ringMask * lifeFade * softDepth * 0.18;
    }
    else if (vKind < 4.5)
    {
        // ---- Kind 4: Horizontal lacy frothy overtopping foam wash on quay / ship deck -------
        float r = length(vQuad);
        if (r >= 1.0) discard;
        float ang = atan(vQuad.y, vQuad.x);
        float shape = 0.62 + 0.13 * sin(ang * 3.0 + vSeed * 15.7)
                           + 0.07 * cos(ang * 5.0 - vSeed * 21.3);
        float bodyMask = smoothstep(shape, shape * 0.16, r);

        // Lacy porous overtop surf with subtle leading lip, feathered completely inside the quad.
        float leadLip = smoothstep(-0.15, 0.70, vQuad.y) * smoothstep(shape, shape * 0.48, r) * smoothstep(0.22, shape * 0.68, r);
        float lace = CxFlPartLace(vWorld.xy * 3.4 + vec2(vSeed * 7.3, -vAgeNorm * 0.9));

        // Porous erosion as the overtop wash recedes and drains off the cobblestones/deck.
        float erode = mix(0.28, 0.88, smoothstep(0.25, 1.0, vAgeNorm));
        float frothy = smoothstep(erode, min(erode + 0.30, 1.0), lace + leadLip * 0.35);
        float washMask = clamp(bodyMask * mix(frothy, 1.0, leadLip * 0.32), 0.0, 1.0);

        vec3 N = vec3(0.0, 0.0, 1.0);
        vec3 pointDiffuse = CxClusteredDiffuse(vWorld, N, vDepth);
        float sunFoam = clamp(uAreaDir.z * 0.65 + 0.35, 0.0, 1.0);
        vec3 foamLight = uAreaAmbient * 0.95 + uAreaDiffuse * sunFoam
                       + pointDiffuse * 0.88 + CxFlPartSky(N) * 0.22;
        vec3 foamAlbedo = vec3(0.78, 0.85, 0.90) * mix(0.84, 1.10, lace);
        rgb = foamAlbedo * foamLight;

        float lifeFade = smoothstep(0.0, 0.08, vAgeNorm) * (1.0 - smoothstep(0.35, 1.0, vAgeNorm));
        // Fade cleanly off steep sloped boulders/walls so foam wash only hugs flat quay ledges & decks.
        float surfaceFit = smoothstep(-0.08, 0.02, depthGap) * (1.0 - smoothstep(0.08, 0.24, depthGap));
        alpha = clamp(washMask * lifeFade * surfaceFit * 0.56, 0.0, 0.68);
    }
    else
    {
        // ---- Kind 5: Delicate airy waterfall plunge mist wisp ------------------------------
        float r = length(vQuad);
        if (r >= 1.0) discard;
        float radial = smoothstep(1.0, 0.12, r);
        if (radial <= 0.01) discard;
        float wisp = CxFlPartLace(vQuad * 1.85 + vec2(vSeed * 17.3, -vAgeNorm * 0.85));
        float cloud = radial * radial * mix(0.45, 1.15, wisp);

        vec3 N = normalize(mix(vec3(0.0, 0.0, 1.0), V, 0.55));
        vec3 pointDiffuse = CxClusteredDiffuse(vWorld, N, vDepth);
        float fwdScatter = pow(max(dot(-V, uAreaDir), 0.0), 2.5);
        vec3 skyFill = CxFlPartSky(vec3(0.0, 0.0, 1.0)) * 0.35;
        vec3 mistRaw = uAreaAmbient * 0.90 + skyFill
                     + uAreaDiffuse * (0.36 + 0.45 * fwdScatter)
                     + pointDiffuse * 0.75;
        // Soft HDR rolloff prevents point lights near waterfalls from blooming into white orbs.
        vec3 mistLight = mistRaw / (vec3(1.0) + mistRaw * 0.55);
        rgb = vec3(0.82, 0.89, 0.94) * mistLight;

        float lifeFade = smoothstep(0.0, 0.22, vAgeNorm) * (1.0 - smoothstep(0.32, 1.0, vAgeNorm));
        float softDepth = smoothstep(-0.05, 0.55, depthGap);
        alpha = clamp(cloud * lifeFade * softDepth * 0.13, 0.0, 0.16);
    }

    if (alpha <= 0.002) discard;

    // Apply scene fog to linear colour before premultiplying so particles dissolve seamlessly into distant haze.
    rgb = CxFog(max(rgb, vec3(0.0)), vWorld, vDepth);
    frag = vec4(max(rgb, vec3(0.0)) * alpha, alpha);
    // Mark moving splash droplets, spray, rings, and foam wash reactive so FSR 3.1 / TAA never ghosts them.
    fragReact = (vKind > 1.5 && vKind < 2.5) ? CxReactiveAlpha(alpha * 0.35) : CxReactive(alpha);
}
