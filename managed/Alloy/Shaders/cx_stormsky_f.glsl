#version 460 core
// Fullscreen thunderstorm sky & aerial scatter pass (two pipelines over one program via uStormMode):
//  - Mode 0 (sky-only, hardware depth-tested right after VkRecordSky before SkyFog/blended/water/particles):
//    rolling cumulonimbus anvil cloud shading and backlit sheet-lightning illumination on bare sky pixels so
//    water reflections capture storm clouds and foreground particles/halos/SkyFog draw cleanly in front.
//  - Mode 1 (post-effects, after halos with reactive target): distant aerial flash scatter on world pixels
//    plus reactive-mask writes for both sky and world flashes so FSR/TAA never ghosts sudden lightning flashes.
#include "cx_scenedepth.glsl"
#include "cx_noise.glsl"
#include "cx_reactive.glsl"
#include "cx_tonemap.glsl"

in vec2 vUV;

uniform mat4 uStormInvVp;
uniform vec3 uEyePos;
uniform vec4 uStormParams; // (stormMoodStrength, skyFlashIntensity, isSheet01, stormTime)
uniform vec4 uFlashDir;    // xyz = unit ray toward cloud strike origin, w = angular spread
uniform vec3 uFlashColor;  // linear lightning peak colour
uniform vec3 uFlashTail;   // linear saturated deep-cloud scatter colour
uniform vec2 uWindDrift;   // accumulated cloud-deck UV drift
uniform vec4 uSkyGrade;    // (skyRaw01, exposure, tmKnee, acesMix)
uniform int uSkyTone;      // Post.Tonemap mode for bare-sky flash compression under Post.SkyRaw
uniform int uStormMode;    // 0 = sky clouds + backlit flash (after sky dome), 1 = aerial scatter + reactive (after halos)

/// Three-octave billowing storm-cloud density (0..1) and ridge structure on the curved sky canopy.
vec2 CxStormClouds(vec2 uv, float t)
{
    vec3 p = vec3(uv, t * 0.018);
    float n1 = CxNoise3D(p);
    float n2 = CxNoise3D(p * 2.13 + vec3(7.3, -4.1, 1.9));
    float n3 = CxNoise3D(p * 4.41 + vec3(-3.7, 9.2, -2.4));
    float fbm = 0.55 * n1 + 0.30 * n2 + 0.15 * n3;
    float billow = clamp(fbm * 0.55 + 0.52, 0.0, 1.0);
    // Sharp anvil ridges for internal sheet-lightning veining and backlit silver cloud rims.
    float ridge = pow(1.0 - clamp(abs(n2 * 0.65 + n3 * 0.35), 0.0, 1.0), 3.0);
    return vec2(billow, ridge);
}

void main()
{
    fragReact = 0.0;
    float mood = uStormParams.x;
    float flash = uStormParams.y;
    if (mood <= 0.001 && flash <= 0.001) discard;

    vec4 clip = vec4(vUV * 2.0 - 1.0, 0.0, 1.0);
    vec4 wp = uStormInvVp * clip;
    float safeW = wp.w >= 0.0 ? max(wp.w, 1e-7) : min(wp.w, -1e-7);
    vec3 ray = normalize(wp.xyz / safeW - uEyePos);

    if (uStormMode != 0)
    {
        // Post-effects mode: only active during flashes. Adds aerial scatter over distant world geometry and
        // reports reactive weight for both world scatter and bare-sky flashes without disturbing HDR on sky pixels.
        if (flash <= 0.005) discard;
        float rawD = texture(uSceneDepth, vUV).r;
        if (rawD > 0.0)
        {
            float viewZ = CxSceneViewZ(vUV);
            float distShare = smoothstep(14.0, 95.0, viewZ);
            if (distShare <= 0.001) discard;
            float cosAng = clamp(dot(ray, uFlashDir.xyz), -1.0, 1.0);
            float phase = 0.32 + 0.68 * pow(max(cosAng, 0.0), 2.5);
            vec3 aerial = uFlashColor * (flash * distShare * phase * 0.13);
            frag = vec4(aerial, 0.0);
            fragReact = CxReactive(clamp(flash * distShare * 0.45, 0.0, 0.7));
            return;
        }
        float elevSky = smoothstep(-0.01, 0.18, ray.z);
        if (elevSky <= 0.001) discard;
        frag = vec4(0.0);
        fragReact = CxReactive(clamp(flash * elevSky * 0.85, 0.0, 1.0));
        return;
    }

    // Mode 0 (sky-only pass, hardware depth-tested at WorldDepth.Clear): fade cleanly right at the horizon.
    float elev = smoothstep(-0.01, 0.18, ray.z);
    if (elev <= 0.001) discard;

    vec2 domeUv = ray.xy / (max(ray.z, 0.03) + 0.24) * 0.46 + uWindDrift;
    vec2 cloud = CxStormClouds(domeUv, uStormParams.w);
    float dens = cloud.x;
    float ridge = cloud.y;

    // 1) Brooding storm anvil overcast: gently deepens overhead sky into heavy rolling slate clouds.
    float overcastAlpha = mood * elev * smoothstep(0.24, 0.88, dens) * 0.44;
    vec3 overcastCol = vec3(0.016, 0.022, 0.036) * (0.65 + 0.35 * (1.0 - dens));

    // 2) Lightning sky & backlit cloud illumination.
    vec3 flashAdd = vec3(0.0);
    if (flash > 0.001)
    {
        float cosAng = clamp(dot(ray, uFlashDir.xyz), -1.0, 1.0);
        float spread = max(uFlashDir.w, 0.15);
        float angDist = acos(cosAng);
        float radial = exp(-(angDist * angDist) / (2.0 * spread * spread));
        float wideGlow = exp(-angDist * 1.45) * 0.32;
        float coreBurst = exp(-(angDist * angDist) / 0.022) * (1.0 - 0.55 * uStormParams.z);

        // Dense cloud bellies stay moody silhouettes while thin pockets & rims ignite with backlit scatter.
        float thinScatter = exp(-dens * 2.15);
        float rimGlow = smoothstep(0.32, 0.68, dens) * (1.0 - smoothstep(0.66, 0.96, dens));
        float sheetVeins = uStormParams.z * ridge * smoothstep(0.35, 0.85, radial) * 0.85;

        float cloudLight = (thinScatter * 0.95 + rimGlow * 1.35 + sheetVeins) * (radial + wideGlow)
                         + coreBurst * (0.85 + 0.55 * thinScatter);

        vec3 tint = mix(uFlashColor, uFlashTail, dens * 0.55);
        flashAdd = tint * (flash * cloudLight * elev * 1.45);
        if (uSkyGrade.x > 0.5)
            flashAdd = CxTonemap(flashAdd * uSkyGrade.y, uSkyTone, uSkyGrade.z, uSkyGrade.w);
    }

    vec3 outRgb = overcastCol * overcastAlpha + flashAdd;
    float outA = clamp(overcastAlpha, 0.0, 0.72);
    if (outA <= 0.001 && max(outRgb.r, max(outRgb.g, outRgb.b)) <= 0.0005) discard;

    frag = vec4(outRgb, outA);
}
