// looks: ground blended across tile edges (cx.shader slot "tblend", reflection history pass). NWN's tiles meet on a 10 m
// grid, and two different ground textures meet along it as a ruled line. A ground pixel near that line takes the far
// side's colour as seen at its mirror image, over a band its own noise bends, at the colour chain's coarse level -- its
// own fine detail stays. CX_PLUG_LOOKLIT.z is the strength; the parameters are loose in this pass (CX_PLUG_LOOSE).
#include "cx_plug_params.glsl"
const float CX_TB_BAND = 1.2, CX_TB_TILE = 10.0;   // the band each side of a grid line at full strength, NWN's tile (m)
/// The mirrored point's floor must sit this close (metres) to the pixel's own: ground across the line, not a wall or a figure.
const float CX_SEAM_LEVEL = 0.15;
/// A ground pixel's normal z at least, rebuilt from depth.
const float CX_SEAM_UP = 0.85;
/// How far the far side's brightness may be pulled toward this side's: textures differ in tone, light should not cross.
const vec2 CX_SEAM_LIGHT = vec2(0.6, 1.6);

vec3 CxSeamWorld(ivec2 p, vec2 size)
{
    vec2 uv = (vec2(p) + 0.5) / size;
    vec4 v = uInvProj * vec4(uv * 2.0 - 1.0, texelFetch(uDepth, p, 0).r, 1.0);
    return (uInvView * vec4(v.xyz / v.w, 1.0)).xyz;
}

float CxSeamNoise(float t)
{
    float i = floor(t), f = fract(t);
    float a = fract(sin(i * 127.1) * 43758.5453), b = fract(sin((i + 1.0) * 127.1) * 43758.5453);
    return mix(a, b, f * f * (3.0 - 2.0 * f));
}

vec3 CxPlugTileBlend(ivec2 px, vec2 size)
{
    float k = CX_PLUG_LOOKLIT.z;
    if (k <= 0.0 || texelFetch(uDepth, px, 0).r <= 0.0) return vec3(0.0);
    vec3 P = CxSeamWorld(px, size);
    vec3 dx = CxSeamWorld(min(px + ivec2(1, 0), ivec2(size) - 1), size) - P, dy = CxSeamWorld(min(px + ivec2(0, 1), ivec2(size) - 1), size) - P;
    vec3 N = normalize(cross(dx, dy));
    if (abs(N.z) < CX_SEAM_UP) return vec3(0.0);
    // the nearer grid line, its distance and the coordinate running along it
    vec2 cell = P.xy / CX_TB_TILE, off = (cell - floor(cell + 0.5)) * CX_TB_TILE;
    bool onX = abs(off.x) < abs(off.y);
    float d = onX ? off.x : off.y, along = onX ? P.y : P.x;
    float band = CX_TB_BAND * (0.55 + 0.9 * CxSeamNoise(along * 0.9) - 0.25 * CxSeamNoise(along * 3.1));
    if (abs(d) >= band) return vec3(0.0);
    vec3 M = P;
    if (onX) M.x -= 2.0 * d; else M.y -= 2.0 * d;
    vec4 c = uCurVp * vec4(M, 1.0);
    if (c.w <= 0.0) return vec3(0.0);
    vec2 muv = c.xy / c.w * 0.5 + 0.5;
    if (any(lessThan(muv, vec2(0.0))) || any(greaterThan(muv, vec2(1.0)))) return vec3(0.0);
    // the far side's own floor must be where the mirror says: across the line on the same ground
    vec3 F = CxSeamWorld(clamp(ivec2(muv * size), ivec2(0), ivec2(size) - 1), size);
    if (abs(F.z - P.z) > CX_SEAM_LEVEL || distance(F.xy, M.xy) > 0.5) return vec3(0.0);
    vec2 uv = (vec2(px) + 0.5) / size;
    float w = 0.5 * (1.0 - smoothstep(0.0, band, abs(d))) * k;
    vec3 far = textureLod(uColor, muv, 0.0).rgb, own = textureLod(uColor, uv, 0.0).rgb;
    // the far side's colour at about this side's brightness: its hue and texture cross the line, a shadow lying over
    // there (or a lit patch) does not, so nothing mirrors
    const vec3 lw = vec3(0.2126, 0.7152, 0.0722);
    far *= clamp(dot(own, lw) / max(dot(far, lw), 1e-4), CX_SEAM_LIGHT.x, CX_SEAM_LIGHT.y);
    return (far - own) * w;
}
