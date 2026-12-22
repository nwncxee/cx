#version 460 core
// 3D forked lightning bolt fragment stage: analytical capsule plasma discharge with incandescent white-hot
// core (driving HDR bloom), ionized blue-violet sheath, atmospheric halo, cooling beading and depth-contact fade.
#include "cx_scenedepth.glsl"
#include "cx_reactive.glsl"
#include "cx_tonemap.glsl"

uniform vec4 uStormBolt;   // (boltIntensity, afterglowShare, stormTime, stormStrength)
uniform vec3 uFlashColor;  // linear lightning peak/sheath colour
uniform vec3 uFlashTail;   // linear deep saturated outer-halo colour
uniform vec2 uScreen;
uniform vec4 uSkyGrade;    // (skyRaw01, exposure, tmKnee, acesMix)
uniform int uSkyTone;      // Post.Tonemap mode for bare-sky continuity under Post.SkyRaw
uniform int uBoltFar;      // 1 under the CX sky engine: the strike is kilometres off, behind everything the area draws

in vec2 vLocal;
in float vHalfBody;
in float vCapUnits;
in float vHaloScale;
in float vViewZ;
in vec4 vMeta;             // (brightness, branchOrder, along01, seed)

void main()
{
    fragReact = 0.0;
    float master = uStormBolt.x;
    if (master <= 0.001) discard;

    // Exact distance from the capsule's spine in halo-radius units (0 on spine, 1 at quad edge).
    float dx = max(abs(vLocal.x) - vHalfBody, 0.0);
    float d = length(vec2(dx, vLocal.y));
    if (d >= 1.0) discard;

    // Secondary branches and twigs flash crisply and fade slightly faster than the hot main return-stroke trunk.
    float order = vMeta.y;
    float branchEnv = pow(clamp(master, 0.0, 1.5), 1.0 + order * 0.42) * vMeta.x;

    // Subtle plasma beading along the cooling ionized channel during afterglow.
    float beadWave = 0.5 + 0.5 * sin(vLocal.x * 5.5 + vMeta.w * 43.0 + uStormBolt.z * 18.0);
    float bead = mix(1.0, 0.55 + 0.75 * beadWave, uStormBolt.y * (0.45 + 0.35 * order));

    float d2 = d * d;
    float edgeFade = 1.0 - smoothstep(0.55, 1.0, d);
    // Smoothly taper sheath and halo inside the clamped axial cap so segment kinks never cut hard or pile up.
    float capFade = 1.0 - smoothstep(vCapUnits * 0.35, vCapUnits, dx);
    // Three-tier physical discharge: white-hot core, electric inner sheath, soft atmospheric scatter halo.
    float core = exp(-d2 * 58.0);
    float sheath = exp(-d2 * 9.5) * capFade;
    float halo = exp(-d * 3.4) * edgeFade * capFade * vHaloScale;

    vec3 coreCol = mix(uFlashColor, vec3(1.0, 0.99, 1.0), 0.72);
    vec3 sheathCol = uFlashColor;
    vec3 haloCol = mix(uFlashColor, uFlashTail, 0.65);

    vec3 rgb = (coreCol * (core * 15.0) + sheathCol * (sheath * 3.6) + haloCol * (halo * 0.65))
             * branchEnv * bead;

    // Soft contact fade where a bolt passes right beside buildings, towers or terrain (sky depth = 0 passes clean).
    vec2 screenUv = gl_FragCoord.xy / uScreen;
    float rawD = texture(uSceneDepth, screenUv).r;
    if (rawD > 0.0)
    {
        // drawn at a stand-in distance, so the depths do not compare: a far cliff would cut the channel in pieces
        if (uBoltFar != 0) discard;
        float sceneZ = CxSceneViewZ(screenUv);
        float gap = sceneZ - vViewZ;
        if (gap <= 0.0) discard;
        rgb *= smoothstep(0.0, 1.6, gap);
    }

    // Distance extinction through heavy storm rain veil: luminous megawatt arc punches through, softening at range.
    float ext = exp(-vViewZ * (0.0028 + 0.0032 * uStormBolt.w));
    rgb *= ext;

    // Under Post.SkyRaw, bare-sky pixels bypass resolve exposure + tonemapping; apply the same tone curve here so
    // a bolt crossing from sky down in front of buildings has zero brightness or hue discontinuity at the roofline.
    if (rawD <= 0.0 && uSkyGrade.x > 0.5)
        rgb = CxTonemap(rgb * uSkyGrade.y, uSkyTone, uSkyGrade.z, uSkyGrade.w);

    float peak = max(rgb.r, max(rgb.g, rgb.b));
    if (peak <= 0.0005) discard;

    frag = vec4(rgb, 0.0);
    fragReact = CxReactive(clamp(peak * 0.65, 0.0, 1.0));
}
