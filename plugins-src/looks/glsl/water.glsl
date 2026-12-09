// looks: the open-water look (cx.shader slot "water", owned water stage). CX_PLUG_LOOKWATER = (clarity, shore, ripples,
// shine), each 0 = the stock port.
#include "cx_plug_params.glsl"
const float CX_CLEAR_ALPHA = 0.75;     // the transparency a solid water texture takes at full clarity
const float CX_SHORE_SOFT = 0.3;       // metres of water over which the edge fades into the bank
const vec3 CX_FOAM = vec3(0.85);
const float CX_FINE_AMP = 0.05;        // fine ripple height, metres per unit of noise
const float CX_SHINE_MAX = 0.5;        // the head-on reflection at full shine

/// Two fine ripple trains off the noise texture, crossing and drifting: the surface's tilt (minus the height gradient).
vec2 CxFineRipple(vec2 p, float t)
{
    float du = 1.0 / float(textureSize(uNoise, 0).x);
    vec2 g = vec2(0.0);
    for (int i = 0; i < 2; i++)
    {
        float f = i == 0 ? 0.6 : 1.4;
        vec2 dir = i == 0 ? vec2(0.8, 0.6) : vec2(-0.5, 0.87);
        vec2 uv = p * f + dir * t * (i == 0 ? 0.03 : 0.045);
        float h0 = texture(uNoise, uv).r;
        g += vec2(texture(uNoise, uv + vec2(du, 0.0)).r - h0, texture(uNoise, uv + vec2(0.0, du)).r - h0) * (f / du) * (i == 0 ? 1.0 : 0.6);
    }
    return -g * CX_FINE_AMP;
}

/// The stock field is the wind's alone, so calm water stood still; these move whatever the wind.
vec3 CxPlugWaterNormal(vec3 N, vec2 surf, float tick, vec3 surfN)
{
    float k = CX_PLUG_LOOKWATER.z;
    return k > 0.0 && surfN.z > 0.9 ? normalize(N + vec3(CxFineRipple(surf, tick) * k, 0.0)) : N;
}

/// A solid water texture (alpha 1) hides its bed outright in stock; it takes a clear liquid's alpha.
float CxPlugWaterAlpha(float a)
{
    float c = CX_PLUG_LOOKWATER.x;
    return a >= 0.999 && c > 0.0 ? mix(0.999, CX_CLEAR_ALPHA, c) : a;
}

/// The shine's head-on floor under the Fresnel specularity.
float CxPlugWaterSpec(float f) { return max(f, CX_PLUG_LOOKWATER.w * CX_SHINE_MAX); }

/// A broken foam line just inside the edge, then the edge fading into the bank over the water's thickness; ice has no
/// foam and a frozen edge is crusted, not faded.
vec3 CxPlugWaterShore(vec3 lit, float depth, float open, float ice, vec3 light, vec2 screen, float tick)
{
    float k = CX_PLUG_LOOKWATER.y;
    if (k <= 0.0) return lit;
    float foamN = texture(uNoise, vWorld.xy * 0.7 + vAreaWindDirection.xy * tick * 0.01).r;
    float band = smoothstep(0.0, 0.04, depth) * (1.0 - smoothstep(0.08, 0.35, depth));
    float foam = band * smoothstep(0.45, 0.8, foamN) * k * (1.0 - ice);
    lit = mix(lit, CX_FOAM * light, foam);
    return mix(CxFbColor(screen), lit, mix(1.0, smoothstep(0.0, CX_SHORE_SOFT, depth), k * open));
}
