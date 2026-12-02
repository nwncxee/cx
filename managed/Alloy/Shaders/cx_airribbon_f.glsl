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

void main()
{
    fragReact = 0.0;
    float along = smoothstep(0.0, 0.22, vUv.x) * (1.0 - smoothstep(0.72, 1.0, vUv.x));
    float edgeMask = sin(clamp(vUv.y, 0.0, 1.0) * 3.14159265);
    float c1 = 0.5 + 0.14 * sin(vUv.x * 9.0 - uNow * 2.2 + vSeed);
    float c2 = 0.5 - 0.16 * sin(vUv.x * 13.0 - uNow * 2.9 + vSeed * 2.1);
    float s1 = exp(-pow((vUv.y - c1) / 0.13, 2.0));
    float s2 = 0.55 * exp(-pow((vUv.y - c2) / 0.10, 2.0));
    float veil = 0.05 * edgeMask;
    float travel = 0.78 + 0.22 * sin(vUv.x * 18.0 - uNow * 5.2 + vSeed);

    float alpha = clamp(vColor.a * along * edgeMask * (s1 + s2 + veil) * travel, 0.0, 0.11);
    if (uSoftOn != 0)
    {
        float sceneZ = CxSceneViewZ(gl_FragCoord.xy / vec2(textureSize(uSceneDepth, 0)));
        float soft = clamp((sceneZ - vViewZ) / 0.35, 0.0, 1.0);
        alpha *= soft * soft;
    }

    alpha *= smoothstep(2.50, 5.50, vViewZ);
    if (alpha <= 0.002) discard;

    vec3 fogged = CxFog(vColor.rgb, vWorld, vViewZ);
    frag = vec4(fogged * alpha, alpha);
    fragReact = CxReactive(CxReactiveShare(frag.rgb, alpha, false));
}
