#version 460 core
#define CX_FS 1
#include "cx_scenedepth.glsl"
#include "cx_fogdecl.glsl"
#include "cx_fog.glsl"
#include "cx_reactive.glsl"

uniform float uNow;
uniform int uSoftOn;
uniform int uIndoors;

in vec2 vUv;
in vec4 vColor;
in vec3 vWorld;
in float vViewZ;
in float vSeed;
flat in int vKind;

void main()
{
    fragReact = 0.0;
    float alpha = vColor.a;
    vec3 rgb = vColor.rgb;
    float r2 = dot(vUv, vUv);

    if (vKind == 0)
    {
        // Warm defocused bokeh lamp mote with gentle ring halo.
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float core = exp(-r2 * 5.2);
        float ring = 0.30 * exp(-pow((r - 0.62) * 5.0, 2.0));
        float edge = 1.0 - smoothstep(0.68, 1.0, r);
        float twinkle = 0.80 + 0.20 * sin(uNow * 3.1 + vSeed * 23.0);
        alpha *= (core + ring) * edge * twinkle;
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
        vec2 depthUv = gl_FragCoord.xy / vec2(textureSize(uSceneDepth, 0));
        float rawD = texture(uSceneDepth, depthUv).r;
        if (uIndoors != 0 && rawD <= 0.0) discard;
        float sceneZ = CxDepthViewZ(rawD, uProj);
        float gap = sceneZ - vViewZ;
        float range = vKind == 3 ? 0.08 : 0.30;
        float soft = clamp(gap / range, 0.0, 1.0);
        alpha *= soft * soft;
    }

    alpha *= smoothstep(0.35, 1.10, vViewZ);
    if (alpha <= 0.002) discard;

    vec3 fogged = CxFog(rgb, vWorld, vViewZ);
    frag = vec4(fogged * alpha, alpha);
    fragReact = CxReactive(CxReactiveShare(frag.rgb, alpha, false));
}
