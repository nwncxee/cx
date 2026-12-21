// The volumetric fog's froxel grid and medium, shared by its two passes (cx_vfog_cs lights it, cx_vfogsum_cs
// integrates it). The grid is the main view's frustum: uVfGrid.xy columns across the screen, uVfGrid.z slices
// spaced evenly in log(view depth) from uVfZ.x to uVfZ.y.
#ifndef CX_VFOGMED_LIB
#define CX_VFOGMED_LIB
uniform ivec3 uVfGrid;
uniform vec3 uVfZ;          // (near, far, log(far / near))
uniform mat4 uVfInvVp;      // the main view's unjittered inverse view-projection
uniform vec3 uVfEye;
uniform vec3 uVfFwd;        // the view direction, unit length: view depth is distance along it
// (haze extinction per metre at the haze floor, wall extinction per metre, wall start, wall end) -- the wall is
// the area's fog ramp, radial from uVfOrigin, and reaches its full extinction at the end distance
uniform vec4 uVfMed;
uniform vec3 uVfOrigin;     // where the area's fog is measured from: the player's feet
// The fog bank, metres above uVfOrigin (cx_alloy::fog prepare): x = whole up to here, y = then thinning by e every this
// much, z = its height (vfog.top, raised where the area's fog ends far off), w = vfog.top itself
uniform vec4 uVfBank;
uniform float uVfAerial;    // vfog.aerial, 0..1: how much of CX_VF_AERIAL_MAX the thin air above the bank carries

// The aerial layer: at most this share of the wall's extinction, gone again CX_VF_AERIAL_TAIL of the wall's ramp
// past the fog end, and thinning by e every bank height.
const float CX_VF_AERIAL_MAX = 0.17;
const float CX_VF_AERIAL_TAIL = 0.5;

/// View depth at slice coordinate `k` (0 = the near edge, uVfGrid.z = the far edge).
float CxVfDepth(float k) { return uVfZ.x * exp(uVfZ.z * k / float(uVfGrid.z)); }

/// The world ray through screen point `uv`, scaled to one unit of VIEW DEPTH: eye + ray * depth is the point.
vec3 CxVfRay(vec2 uv)
{
    vec4 p = uVfInvVp * vec4(uv * 2.0 - 1.0, 0.0, 1.0);
    vec3 d = p.xyz / p.w - uVfEye;
    return d / dot(d, uVfFwd);
}

/// The share of the bank still standing at `world`: whole near the ground, then thinning exponentially with
/// height and never ending, so the bank has no lid to read as a line and a ray climbing out of it clears by degrees.
float CxVfBank(vec3 world)
{
    return exp(-max(world.z - uVfOrigin.z - uVfBank.x, 0.0) / max(uVfBank.y, 1e-3));
}

/// The share of the far rain veil standing at `world`: whole below vfog.top, gone above it.
float CxVfVeilTop(vec3 world)
{
    return 1.0 - smoothstep(0.35 * uVfBank.w, 1.15 * uVfBank.w, world.z - uVfOrigin.z);
}

/// Proximity dispersion factor (0..1): parts haze and lamp glow around the player (`uVfOrigin`) and camera
/// (`uVfEye`) so foreground geometry stays crisp and fog disperses smoothly as you walk toward it. Scales with
/// zoom (`uVfZ.x`).
float CxVfProx(vec3 world, float eyeDist, float startScale)
{
    float zoom = max(uVfZ.x, 1.0);
    float rPlayer = distance(world, uVfOrigin);
    float p0 = max(uVfMed.z * startScale, 4.0 * zoom);
    float p1 = max(uVfMed.z * (startScale + 0.65), p0 + 10.0 * zoom);
    return smoothstep(p0, p1, rPlayer) * smoothstep(3.0 * zoom, 10.0 * zoom, eyeDist);
}

// Scale applied to in-scattered radiance per metre in the RGBA16F medium volume so dark night values stay
// normalized in half-float (unpacked in cx_vfogsum_cs).
const float CX_VF_PACK = 256.0;

/// The area fog's own extinction at `world` along unit view ray `dir`: masked out on the camera side of the
/// player (`dot(world - uVfOrigin, dir) < 0`) so a camera sitting past `uVfMed.z` never integrates wall fog
/// between the eye and the player, rising smoothly to `uVfMed.y` from `uVfMed.z` to `uVfMed.w` and thinning
/// away across the bank's top.
float CxVfWall(vec3 world, vec3 dir)
{
    float zoom = max(uVfZ.x, 1.0);
    vec3 fromOrigin = world - uVfOrigin;
    float outward = smoothstep(-0.5 * zoom, 1.5 * zoom, dot(fromOrigin, dir));
    return uVfMed.y * smoothstep(uVfMed.z, uVfMed.w, length(fromOrigin)) * outward * CxVfBank(world);
}

/// The thin air above the bank at `world` along unit view ray `dir`: a small share of the wall's extinction that
/// rises with the wall's ramp, thins a whole bank height at a time and ends shortly past the fog end, where nothing
/// is drawn. Hills and treetops standing out of the bank fade with distance, and the sky behind them loses a bounded
/// share however long its ray.
float CxVfAerial(vec3 world, vec3 dir)
{
    if (uVfAerial <= 0.0) return 0.0;
    float zoom = max(uVfZ.x, 1.0);
    vec3 fromOrigin = world - uVfOrigin;
    float r = length(fromOrigin);
    float outward = smoothstep(-0.5 * zoom, 1.5 * zoom, dot(fromOrigin, dir));
    float shell = smoothstep(uVfMed.z, uVfMed.w, r)
                * (1.0 - smoothstep(uVfMed.w, uVfMed.w + CX_VF_AERIAL_TAIL * (uVfMed.w - uVfMed.z), r));
    return uVfAerial * CX_VF_AERIAL_MAX * uVfMed.y * shell * outward * exp(-max(fromOrigin.z, 0.0) / max(uVfBank.z, 1e-3));
}
#endif
