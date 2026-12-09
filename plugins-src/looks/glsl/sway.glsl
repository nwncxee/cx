#include "decode.glsl"
// looks: foliage sway (cx.shader slot "sway", vertex stages, after decode.glsl). No parameters: the depth, cast and
// motion programs bind no pass block, so the knobs reach it through the lanes' code (Classifier.Lanes).
#define CX_SWAY_AMP 0.035        // metres a leaf at the canopy's rim travels in still air
#define CX_SWAY_WIND 2.0         // ...times this much more in a full area wind

/// The rim moves and the core holds, each leaf on its own phase so the canopy ripples rather than rocking whole, leaning
/// with the area's wind. Zero for any record that is not swaying foliage.
vec3 CxPlugSway(CxDraw d, vec3 p)
{
    vec3 c;
    float r;
    bool sways;
    if (!CxLookCanopy(d.leaf, c, r, sways) || !sways) return vec3(0.0);
    float reach = clamp(length(p - c) / max(r, 0.1), 0.0, 1.0);
    float t = CxClock() * 0.001;
    float ph = dot(p, vec3(0.73, 0.91, 0.37));
    float wind = clamp(length(uAreaWind), 0.0, 1.0);
    vec3 dir = dot(uAreaWind.xy, uAreaWind.xy) > 1e-6 ? normalize(vec3(uAreaWind.xy, 0.0)) : vec3(0.7071, 0.7071, 0.0);
    float side = 0.65 * sin(t * 1.3 + ph) + 0.35 * sin(t * 2.9 + ph * 1.7);
    float lift = 0.3 * sin(t * 3.7 + ph * 2.3);
    return (dir * side + vec3(0.0, 0.0, lift)) * (CX_SWAY_AMP * (1.0 + CX_SWAY_WIND * wind) * reach);
}
