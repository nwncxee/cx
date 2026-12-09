#ifndef CX_WX_TRACK
#define CX_WX_TRACK
// Footprints in the snow (Weather.Tracks): one world-tiling RGBA32F texture the CPU stamps a print into at each
// real foot contact. x = depth 0..1, y = when it was pressed (uWxRun.z's clock), zw = which repeat of the tile the
// print belongs to -- the texture repeats every CX_TRACK_PERIOD_M, so each texel names its own repeat and a print
// one period away never shows through here. Needs uWxRun (cx_wx_lib): z = the clock now, w = the refill rate
// per second, 0 = no prints, and uTrackBounds: live world-XY AABB so far snow skips all track fetches.
layout(binding = 27) uniform sampler2D uWxTrack;
uniform vec4 uTrackBounds;
const int CX_TRACK_SIZE = 1024;
const float CX_TRACK_PERIOD_M = 12.8;
/// Share of the cover a full-depth print packs away: the ground starts to show through a trampled path.
const float CX_WX_TRACK_BARE = 0.28;
/// Metres a full-depth print sinks, for the tilt of its walls.
const float CX_WX_TRACK_DENT = 0.075;
/// Share of its brightness a full-depth print's floor loses: packed snow is cooler and deeper than loose powder.
const float CX_WX_TRACK_DARK = 0.26;

float CxTrackTexel(ivec2 g)
{
    ivec2 tile = ivec2(floor(vec2(g) / float(CX_TRACK_SIZE)));
    vec4 t = texelFetch(uWxTrack, g - tile * CX_TRACK_SIZE, 0);
    if (t.z != float(tile.x) || t.w != float(tile.y)) return 0.0;
    return t.x * clamp(1.0 - (uWxRun.z - t.y) * uWxRun.w, 0.0, 1.0);
}

/// x = the print's depth at this point (0..1), yz = its gradient per metre, pointing into the print. A cubic B-spline
/// over the 4x4 texels around the point, by hand -- the tile tags must be compared per texel, never filtered -- so
/// the depth and its gradient are smooth across texel edges and a print's walls show no texel steps.
vec3 CxTrack(vec2 p)
{
    if (uWxRun.w <= 0.0 || p.x < uTrackBounds.x || p.y < uTrackBounds.y || p.x > uTrackBounds.z || p.y > uTrackBounds.w)
        return vec3(0.0);
    const float tpm = float(CX_TRACK_SIZE) / CX_TRACK_PERIOD_M;
    vec2 g = p * tpm - 0.5;
    ivec2 i = ivec2(floor(g));
    vec2 f = g - vec2(i), f2 = f * f, f3 = f2 * f;
    vec4 wx = vec4(1.0 - 3.0 * f.x + 3.0 * f2.x - f3.x, 4.0 - 6.0 * f2.x + 3.0 * f3.x,
                   1.0 + 3.0 * f.x + 3.0 * f2.x - 3.0 * f3.x, f3.x) / 6.0;
    vec4 wy = vec4(1.0 - 3.0 * f.y + 3.0 * f2.y - f3.y, 4.0 - 6.0 * f2.y + 3.0 * f3.y,
                   1.0 + 3.0 * f.y + 3.0 * f2.y - 3.0 * f3.y, f3.y) / 6.0;
    vec4 dx = vec4(-1.0 + 2.0 * f.x - f2.x, -4.0 * f.x + 3.0 * f2.x, 1.0 + 2.0 * f.x - 3.0 * f2.x, f2.x) * 0.5;
    vec4 dy = vec4(-1.0 + 2.0 * f.y - f2.y, -4.0 * f.y + 3.0 * f2.y, 1.0 + 2.0 * f.y - 3.0 * f2.y, f2.y) * 0.5;
    vec3 r = vec3(0.0);
    for (int y = 0; y < 4; y++)
    for (int x = 0; x < 4; x++)
    {
        float v = CxTrackTexel(i + ivec2(x - 1, y - 1));
        r += v * vec3(wx[x] * wy[y], dx[x] * wy[y] * tpm, wx[x] * dy[y] * tpm);
    }
    return r;
}
#endif
