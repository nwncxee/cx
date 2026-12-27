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
flat in vec3 vStr;
flat in uint vTint;

#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
#include "cx_pass.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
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
    else if (vKind > 5.5)
    {
        // ---- Kind 6: A parcel of a free fluid ----------------------------------------------
        // after the upscale there is no depth target to hide it
        if (depthGap < -0.01) discard;
        float len = vStr.x, thin = max(vStr.y, 1e-5), s = vQuad.y, x = vQuad.x * vStr.z;
        float px = max(fwidth(x), 1e-6), own = fract(thin * 91234.7);
        // a thread is uneven, heaviest at its head, thins out backwards, and has round ends; one no longer than thick is a drop
        float past = s < 0.0 ? s : max(s - len, 0.0), drawn = smoothstep(2.0, 12.0, len / thin);
        float body = thin * mix(1.0, 1.35 - 0.95 * clamp(s / max(len, 1e-5), 0.0, 1.0), drawn)
                   * mix(1.0, 0.75 + 0.5 * CxFlPartValueNoise(vec2(s / (thin * 5.0), own * 31.0)), drawn);
        float rho = sqrt(max(body * body - past * past, 0.0));
        // what is thinner than a pixel covers that share of it
        float wide = max(rho, 0.5 * px), share = clamp((wide - abs(x)) / px + 0.5, 0.0, 1.0) * min(1.5 * rho / wide, 1.0);
        if (share <= 0.01) discard;
        float nx = clamp(x / wide, -1.0, 1.0), nz = sqrt(max(1.0 - nx * nx, 0.0025));
        vec3 side = cross(vVel, -V);
        side = dot(side, side) > 1e-4 ? normalize(side) : vec3(1.0, 0.0, 0.0);
        vec3 N = normalize(side * nx - vVel * clamp(past / max(body, 1e-6), -0.9, 0.9) + V * nz);
        vec3 pointSpec;
        vec3 pointDiffuse = CxClusteredLight(vWorld, N, V, vDepth, 0.0, 0.12, 1.0, pointSpec);
        vec3 sun = uAreaDiffuse * CxSunShadow(vWorld, uAreaDir, 1.0, 1.0);
        vec3 lit = uAreaAmbient * (0.8 + 0.2 * N.z) + sun * (0.2 + 0.8 * max(dot(N, uAreaDir), 0.0)) + pointDiffuse;
        // light goes through it as through the film it came from (cx_spill_lit)
        vec4 tint = unpackUnorm4x8(vTint);
        vec3 own3 = CxLinear(tint.rgb);
        float most = max(own3.r, max(own3.g, own3.b)), mm = 2000.0 * rho * nz;
        // so small a thing among coloured lamps would take each one's colour and never show its own: it takes most of their
        // light as white, and shines in the fluid's hue but for the mirror of a drop seen up close
        lit = mix(vec3(dot(lit, vec3(0.2126, 0.7152, 0.0722))), lit, 0.35);
        vec3 hue = mix(vec3(1.0), own3 / max(most, 1e-4), smoothstep(0.0, 0.08, most));
        vec3 takes = 1.0 - 0.85 * smoothstep(0.0, 0.08, most) * own3 / max(most, 1e-4);
        vec3 thru = pow(vec3(1.0 - min(tint.a, 0.995)), takes * mm * 1.5);
        // a mirror's rim shows where the drop is more than a pixel wide; under that it is a share of the whole
        float round = smoothstep(0.8, 2.5, rho / px), rim = 1.0 - nz, rim2 = rim * rim;
        float fres = mix(0.05, 0.02 + 0.98 * rim2 * rim2 * rim, round);
        vec3 shine = CxFlPartSky(reflect(-V, N)) * (0.5 * fres) + sun * (pow(max(dot(N, normalize(V + uAreaDir)), 0.0), 120.0) * mix(0.12, 0.9, round))
                   + pointSpec / (vec3(1.0) + pointSpec) * mix(0.02, 0.12, round);
        shine *= mix(hue, vec3(1.0), 0.2 * round);
        // what comes through from behind is the fluid's colour: against the sky a thread of blood glows red. The blend knows one
        // share for all three colours, so it takes the least and the rest is added here, off the sky or the ground's own light
        float least = min(thru.r, min(thru.g, thru.b));
        vec3 behind = mix(lit * 0.12, CxFlPartSky(-V), smoothstep(40.0, 90.0, sceneZ));
        float hides = clamp(1.0 - least * (1.0 - fres), 0.05, 1.0);
        rgb = (own3 * mix(0.9, 1.5, exp(-0.6 * mm)) * (1.0 - least) * lit + (thru - least) * behind * (1.0 - fres) + shine) / hides;
        alpha = share * hides;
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