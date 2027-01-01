#ifndef CX_WX_TRACK
#define CX_WX_TRACK
// Footprints on snow, sand, dirt, mud, and CxFootprints-forced surfaces (Weather.Tracks): one world-tiling RGBA32F
// texture the CPU stamps at each real foot contact.
//   x = depth 0..1 (or -1.0 for a 1-texel sentinel halo around stamped prints so CxTrack can early-out in 1 fetch)
//   y = when it was pressed (uWxRun.z's clock)
//   z = packed integer tag: (tileX + 512) | ((tileY + 512) << 10) | (kind << 20)
//       kind: 0 = weather snow, 1 = terrain snow, 2 = sand, 3 = dirt, 4 = mud
//   w = world Z of the footfall (metres), so prints never bleed onto roofs or decks above/below.
// Needs uWxRun (cx_wx_lib): z = clock now, w = refill rate per second (0 = no live prints),
// and uTrackBounds: live world-XY AABB so far surfaces skip all track fetches.
layout(binding = 27) uniform sampler2D uWxTrack;
uniform vec4 uTrackBounds;
const int CX_TRACK_SIZE = 1024;
const float CX_TRACK_PERIOD_M = 12.8;
const int CX_TRACK_TILE_BIAS = 512;
const int CX_TRACK_TILE_MASK = 1023;
const int CX_TRACK_KIND_SHIFT = 20;
const int CX_TRACK_KIND_MASK = 7;
/// Vertical tolerance (metres) between a fragment's world Z and the stamped foot height.
const float CX_TRACK_Z_TOL = 0.75;
/// Surface kinds packed into the track texel's tag (z bits 20..22).
const int CX_TRACK_WEATHER_SNOW = 0;
const int CX_TRACK_SNOW = 1;
const int CX_TRACK_SAND = 2;
const int CX_TRACK_DIRT = 3;
const int CX_TRACK_MUD = 4;
/// Material CxFootprints modes packed into d.ext2.y bits 1..3: 0 = auto, 1 = off, 2 = on, 3..6 = snow/sand/dirt/mud.
const int CX_FP_AUTO = 0;
const int CX_FP_OFF = 1;
const int CX_FP_ON = 2;
/// Share of lying weather snow cover a full-depth print packs away: the ground starts to show through a trampled path.
const float CX_WX_TRACK_BARE = 0.28;
/// Metres a full-depth snow print sinks, for the tilt of its walls.
const float CX_WX_TRACK_DENT = 0.075;
/// Share of its brightness a full-depth print's floor loses: packed snow is cooler and deeper than loose powder.
const float CX_WX_TRACK_DARK = 0.26;

/// The loose snow thrown up round the print CxTrack last read, 0..1: its rim stands this share above the cover.
float cxTrackRim = 0.0;

float CxTrackEval(vec4 t, ivec2 tile, float worldZ, inout float bestDepth, inout int bestKind)
{
    if (t.x <= 0.0) return 0.0;
    int tag = int(t.z);
    int tx = (tag & CX_TRACK_TILE_MASK) - CX_TRACK_TILE_BIAS;
    int ty = ((tag >> 10) & CX_TRACK_TILE_MASK) - CX_TRACK_TILE_BIAS;
    if (tx != tile.x || ty != tile.y) return 0.0;
    if (abs(worldZ - t.w) > CX_TRACK_Z_TOL) return 0.0;
    float d = t.x * clamp(1.0 - (uWxRun.z - t.y) * uWxRun.w, 0.0, 1.0);
    if (d > bestDepth)
    {
        bestDepth = d;
        bestKind = (tag >> CX_TRACK_KIND_SHIFT) & CX_TRACK_KIND_MASK;
    }
    return d;
}

float CxTrackTexel(ivec2 g, float worldZ, inout float bestDepth, inout int bestKind)
{
    ivec2 tile = ivec2(floor(vec2(g) / float(CX_TRACK_SIZE)));
    return CxTrackEval(texelFetch(uWxTrack, g - tile * CX_TRACK_SIZE, 0), tile, worldZ, bestDepth, bestKind);
}

vec2 CxTrackRow(ivec2 c, int oy, float worldZ, vec3 wx, vec3 dwx, inout float bestD, inout int kind)
{
    vec3 r = vec3(CxTrackTexel(c + ivec2(-1, oy), worldZ, bestD, kind),
                  CxTrackTexel(c + ivec2( 0, oy), worldZ, bestD, kind),
                  CxTrackTexel(c + ivec2( 1, oy), worldZ, bestD, kind));
    return vec2(dot(wx, r), dot(dwx, r));
}

/// x = the print's depth at this point (0..1), yz = its gradient per metre pointing into the print;
/// kind = the surface kind of the deepest contributing texel. 3x3 quadratic B-spline by hand -- tile tags and heights
/// must be compared per texel, never hardware-filtered -- giving C1-continuous depth and normal gradients with zero ringing.
vec3 CxTrack(vec3 p, out int kind)
{
    kind = CX_TRACK_WEATHER_SNOW;
    if (uWxRun.w <= 0.0 || p.x < uTrackBounds.x || p.y < uTrackBounds.y || p.x > uTrackBounds.z || p.y > uTrackBounds.w)
        return vec3(0.0);
    const float tpm = float(CX_TRACK_SIZE) / CX_TRACK_PERIOD_M;
    vec2 u = p.xy * tpm;
    ivec2 c = ivec2(floor(u));
#ifdef CX_WX_TRACK
    ivec2 cTile = ivec2(floor(vec2(c) / float(CX_TRACK_SIZE)));
    vec4 tc = texelFetch(uWxTrack, c - cTile * CX_TRACK_SIZE, 0);
    if (tc.x == 0.0) return vec3(0.0);
#endif
    vec2 f = u - vec2(c) - 0.5;
    vec2 fm = 0.5 - f;
    vec2 fp = 0.5 + f;
    vec3 wx  = vec3(0.5 * fm.x * fm.x, 0.75 - f.x * f.x, 0.5 * fp.x * fp.x);
    vec3 wy  = vec3(0.5 * fm.y * fm.y, 0.75 - f.y * f.y, 0.5 * fp.y * fp.y);
    vec3 dwx = vec3(-fm.x, -2.0 * f.x, fp.x);
    vec3 dwy = vec3(-fm.y, -2.0 * f.y, fp.y);
    float bestD = 0.0;
    vec2 r0 = CxTrackRow(c, -1, p.z, wx, dwx, bestD, kind);
#ifdef CX_WX_TRACK
    vec3 r1v = vec3(CxTrackTexel(c + ivec2(-1, 0), p.z, bestD, kind),
                    CxTrackEval(tc, cTile, p.z, bestD, kind),
                    CxTrackTexel(c + ivec2( 1, 0), p.z, bestD, kind));
    vec2 r1 = vec2(dot(wx, r1v), dot(dwx, r1v));
#else
    vec2 r1 = CxTrackRow(c,  0, p.z, wx, dwx, bestD, kind);
#endif
    vec2 r2 = CxTrackRow(c,  1, p.z, wx, dwx, bestD, kind);
    vec3 rv = vec3(r0.x, r1.x, r2.x);
    vec3 rx = vec3(r0.y, r1.y, r2.y);
    return vec3(dot(wy, rv), dot(wy, rx) * tpm, dot(dwy, rv) * tpm);
}

/// Shade a footprint pressed directly into a terrain or CxFootprints-forced surface (terrain snow, sand, dirt, mud).
/// Dirt responds to rain wetness (wet 0..1), deepening and turning damper/glossier as the ground soaks.
/// Keeps dielectric F0 intact (never inflates spec); damp sheen comes from roughness alone.
void CxApplySurfaceTrack(vec3 track, int kind, float wet, float weight,
                         inout vec3 N, inout vec3 albedo, inout float rough, inout float occl)
{
    float d = clamp(track.x * weight, 0.0, 1.0);
    if (d <= 0.0) return;
    float dent, targetRough, roughBlend, occlMin;
    vec3 tint;
    if (kind == CX_TRACK_SNOW)
    {
        dent = CX_WX_TRACK_DENT;
        tint = vec3(0.70, 0.78, 0.90);
        targetRough = 0.42;
        roughBlend = d;
        occlMin = 0.85;
    }
    else if (kind == CX_TRACK_MUD)
    {
        dent = 0.078;
        tint = vec3(0.54, 0.52, 0.50);
        targetRough = 0.26;
        roughBlend = d;
        occlMin = 0.76;
    }
    else if (kind == CX_TRACK_DIRT)
    {
        dent = mix(0.044, 0.072, wet);
        tint = mix(vec3(0.78, 0.76, 0.73), vec3(0.56, 0.54, 0.52), wet);
        targetRough = mix(max(rough, 0.75), 0.30, wet);
        roughBlend = d * mix(0.5, 1.0, wet);
        occlMin = mix(0.88, 0.78, wet);
    }
    else
    {
        dent = 0.068;
        tint = mix(vec3(0.70, 0.67, 0.63), vec3(0.56, 0.54, 0.51), wet);
        targetRough = mix(max(rough, 0.78), 0.38, wet);
        roughBlend = d;
        occlMin = 0.82;
    }
    N = normalize(N + vec3(track.yz * (dent * weight), 0.0));
    albedo *= mix(vec3(1.0), tint, d);
    rough = mix(rough, targetRough, roughBlend);
    occl *= mix(1.0, occlMin, d);
}
#endif
