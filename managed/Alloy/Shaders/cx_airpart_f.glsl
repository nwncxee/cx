#version 460 core
#define CX_FS 1
#include "cx_scenedepth.glsl"
#include "cx_fogdecl.glsl"
#include "cx_fog.glsl"
#include "cx_reactive.glsl"

uniform float uNow;
uniform int uSoftOn;

in vec2 vUv;
in vec4 vColor;
in vec3 vWorld;
in float vViewZ;
in float vSeed;
flat in int vKind;
flat in float vExtra;

void main()
{
    fragReact = 0.0;
    float alpha = vColor.a;
    vec3 rgb = vColor.rgb;
    float r2 = dot(vUv, vUv);

    if (vKind == 0)
    {
        // Fine dry dust fleck: slightly irregular, slowly tumbling speck with soft falloff and no bokeh ring.
        if (r2 >= 1.0) discard;
        float ang = vSeed * 6.2831853 + uNow * (0.25 + 0.30 * fract(vSeed * 7.13));
        float ca = cos(ang), sa = sin(ang);
        vec2 p = vec2(ca * vUv.x - sa * vUv.y, sa * vUv.x + ca * vUv.y);
        float aspect = 1.25 + 0.65 * fract(vSeed * 13.7);
        vec2 q = vec2(p.x * aspect, p.y);
        float d2 = dot(q, q);
        if (d2 >= 1.0) discard;
        float grain = 0.88 + 0.12 * sin(atan(q.y, q.x) * 3.0 + vSeed * 19.0);
        float fleck = exp(-d2 * 3.8) * (1.0 - smoothstep(0.55, 1.0, sqrt(d2))) * grain;
        float tumble = 0.72 + 0.28 * sin(uNow * 0.75 + vSeed * 29.0);
        alpha *= fleck * tumble;
    }
    else if (vKind == 1)
    {
        // Crisp sunlit golden pollen speck with airy glint shimmer.
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float core = exp(-r2 * 9.0);
        float halo = 0.35 * (1.0 - smoothstep(0.0, 1.0, r));
        float glint = 0.72 + 0.28 * sin(uNow * 4.7 + vSeed * 31.0);
        alpha *= (core + halo) * glint;
    }
    else if (vKind == 2)
    {
        // Feathery 6-filament dandelion / thistledown seed fluff.
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float ang = atan(vUv.y, vUv.x) + vSeed * 6.2831853 + uNow * 0.45;
        float rays = pow(abs(cos(ang * 3.0)), 6.0);
        float fluff = rays * exp(-r * 1.45) * (1.0 - smoothstep(0.55, 1.0, r));
        float dotSeed = exp(-r2 * 18.0);
        alpha *= clamp(fluff * 0.75 + dotSeed * 0.90, 0.0, 1.0);
    }
    else if (vKind == 3)
    {
        // Anti-aliased slender pointed leaf with subtle curved midrib and diagonal venation.
        float y = vUv.y;
        float bend = 0.07 * sin(y * 3.14159265 + vSeed * 6.2831853);
        float x = vUv.x - bend;
        float halfW = max(0.0, (1.0 - y * y) * mix(0.68, 0.94, smoothstep(-0.95, 0.25, y)));
        float d = abs(x) - halfW;
        float aa = max(fwidth(d), 0.02);
        float mask = clamp(0.5 - d / aa, 0.0, 1.0) * (1.0 - smoothstep(0.86, 1.0, abs(y)));
        if (mask <= 0.002) discard;
        float midrib = 1.0 - 0.16 * exp(-abs(x) * 14.0);
        float veins = 1.0 - 0.06 * smoothstep(0.4, 1.0, sin((y - abs(x) * 1.35) * 16.0));
        float edgeShade = mix(0.90, 0.78, smoothstep(-0.22, 0.0, d));
        rgb *= midrib * veins * edgeShade;
        alpha *= mask;
    }
    else if (vKind == 5)
    {
        // Self-luminous ember (flickering) or swamp firefly (organic slow blink).
        if (r2 >= 1.0) discard;
        float core = exp(-r2 * 10.0);
        float halo = 0.42 * exp(-r2 * 2.4) * (1.0 - smoothstep(0.45, 1.0, sqrt(r2)));
        float pulse = vExtra < 0.5
            ? 0.65 + 0.35 * sin(uNow * 9.0 + vSeed * 43.0)
            : 0.08 + 0.92 * pow(max(sin(uNow * (1.1 + 0.7 * vSeed) + vSeed * 23.0), 0.0), 3.0);
        alpha *= clamp(core + halo, 0.0, 1.0) * pulse;
    }
    else if (vKind == 6)
    {
        // Preset natural grains: tumbling sand/ash flake (0), 6-point frost crystal (1), or soft droplet/spore (2).
        if (r2 >= 1.0) discard;
        if (vExtra < 0.5)
        {
            float ang = vSeed * 6.2831853 + uNow * (0.45 + 0.45 * fract(vSeed * 7.13));
            float ca = cos(ang), sa = sin(ang);
            vec2 p = vec2(ca * vUv.x - sa * vUv.y, sa * vUv.x + ca * vUv.y);
            vec2 q = vec2(p.x * (1.2 + 0.5 * fract(vSeed * 13.7)), p.y);
            float d2 = dot(q, q);
            if (d2 >= 1.0) discard;
            float grain = 0.85 + 0.15 * sin(atan(q.y, q.x) * 3.0 + vSeed * 19.0);
            alpha *= exp(-d2 * 4.2) * (1.0 - smoothstep(0.50, 1.0, sqrt(d2))) * grain;
        }
        else if (vExtra < 1.5)
        {
            float r = sqrt(r2);
            float ang = atan(vUv.y, vUv.x) + vSeed * 6.2831853 + uNow * (0.35 + 0.30 * vSeed);
            float arms = pow(abs(cos(ang * 3.0)), 8.0);
            float crystal = arms * exp(-r * 1.6) * (1.0 - smoothstep(0.55, 1.0, r));
            float core = exp(-r2 * 14.0);
            float sparkle = 0.78 + 0.22 * sin(uNow * 3.6 + vSeed * 27.0);
            alpha *= clamp(crystal * 0.85 + core * 0.85, 0.0, 1.0) * sparkle;
        }
        else
        {
            float r = sqrt(r2);
            alpha *= exp(-r2 * 6.5) * (1.0 - smoothstep(0.45, 1.0, r));
        }
    }
    else if (vKind == 7)
    {
        // Layered 3D curling footstep dust/sand wisp: three softly separating lobes with age-deepening breakup
        // and subtle top-to-bottom dome self-shading so puffs unfold naturally into gossamer wisps.
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float age = clamp(vExtra, 0.0, 1.0);
        float spinDir = vSeed < 0.5 ? 1.0 : -1.0;
        float ang = vSeed * 6.2831853 + age * spinDir * (0.85 + 0.95 * fract(vSeed * 7.13));
        float ca = cos(ang), sa = sin(ang);
        vec2 p = vec2(ca * vUv.x - sa * vUv.y, sa * vUv.x + ca * vUv.y);
        float spread = mix(0.14, 0.32, age);
        float a1 = fract(vSeed * 13.7) * 6.2831853;
        float a2 = a1 + 2.15;
        float a3 = a1 + 4.30;
        vec2 c1 = vec2(cos(a1), sin(a1)) * (spread * 0.85);
        vec2 c2 = vec2(cos(a2), sin(a2)) * spread;
        vec2 c3 = vec2(cos(a3), sin(a3)) * (spread * 0.72);
        vec2 d1 = p - c1, d2 = p - c2, d3 = p - c3;
        float lobes = 0.68 * exp(-dot(d1, d1) * 4.0)
                    + 0.56 * exp(-dot(d2, d2) * 4.8)
                    + 0.48 * exp(-dot(d3, d3) * 5.4);
        float breakup = 0.5 + 0.5 * sin(p.x * 5.8 + vSeed * 23.0 + age * 2.2) * cos(p.y * 6.1 - vSeed * 17.0 - age * 1.8);
        float wisps = mix(1.0, 0.55 + 0.45 * breakup, mix(0.20, 0.50, age));
        float edge = 1.0 - smoothstep(0.45, 1.0, r);
        float puff = clamp(lobes * wisps * edge, 0.0, 1.0);
        // Subtle 3D dome self-shading: brighter top crest, slightly grounded underside.
        rgb *= mix(0.78, 1.08, smoothstep(-0.75, 0.75, vUv.y));
        alpha *= puff;
    }
    else if (vKind == 8)
    {
        // Crisp tumbling dirt/sand grit grain kicked along a short ballistic arc.
        if (r2 >= 1.0) discard;
        float ang = vSeed * 6.2831853 + uNow * (5.5 + 4.5 * fract(vSeed * 7.13));
        float ca = cos(ang), sa = sin(ang);
        vec2 p = vec2(ca * vUv.x - sa * vUv.y, sa * vUv.x + ca * vUv.y);
        vec2 q = vec2(p.x * (1.15 + 0.55 * fract(vSeed * 13.7)), p.y);
        float d2 = dot(q, q);
        if (d2 >= 1.0) discard;
        float d = sqrt(d2);
        float facet = 0.86 + 0.14 * sin(atan(q.y, q.x) * 3.0 + vSeed * 19.0);
        alpha *= (1.0 - smoothstep(0.42, 0.96, d)) * facet;
    }
    else if (vKind == 9)
    {
        // Clod of snow: a lump of five uneven broken faces, turning as it flies, lit from above and blue underneath.
        float d = -1.0;
        float face = 0.0;
        for (int i = 0; i < 5; i++)
        {
            float k = float(i);
            float a = vExtra + (k + 0.45 * fract(vSeed * (13.1 + k * 7.7))) * 1.2566371;
            float e = dot(vUv, vec2(cos(a), sin(a))) - mix(0.50, 0.84, fract(vSeed * (37.3 + k * 11.9)));
            if (e > d) { d = e; face = sin(a); }
        }
        float mask = clamp(0.5 - d / max(fwidth(d), 0.04), 0.0, 1.0);
        if (mask <= 0.002) discard;
        rgb *= mix(vec3(0.64, 0.73, 0.88), vec3(1.06), clamp(0.5 + 0.35 * vUv.y + 0.20 * face, 0.0, 1.0));
        alpha *= mask;
    }
    else
    {
        // Wispy tapered spindrift filament aligned with the wind velocity.
        float along = smoothstep(-1.0, -0.22, vUv.x) * (1.0 - smoothstep(0.22, 1.0, vUv.x));
        float across = exp(-vUv.y * vUv.y * 6.5);
        float shimmer = 0.78 + 0.22 * sin(vUv.x * 7.0 - uNow * 6.0 + vSeed * 17.0);
        alpha *= along * across * shimmer;
    }

    if (uSoftOn != 0)
    {
        float sceneZ = CxSceneViewZ(gl_FragCoord.xy / vec2(textureSize(uSceneDepth, 0)));
        float gap = sceneZ - vViewZ;
        float range = vKind == 9 ? 0.006 : vKind == 8 ? 0.02 : (vKind == 7 ? 0.05 : (vKind == 3 ? 0.08 : (vKind == 5 ? 0.14 : 0.30)));
        float soft = clamp(gap / range, 0.0, 1.0);
        alpha *= soft * soft;
    }

    alpha *= smoothstep(0.35, 1.10, vViewZ);
    if (alpha <= 0.002) discard;

    vec3 fogged = CxFog(rgb, vWorld, vViewZ);
    frag = vec4(fogged * alpha, alpha);
    fragReact = CxReactive(CxReactiveShare(frag.rgb, alpha, false));
}
