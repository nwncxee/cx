#ifndef CX_WX_SNOWMAP
#define CX_WX_SNOWMAP
// What the snow lies on and how it lies there, the same for every player in the area (Weather.SnowGround): one map over the
// whole area, worked out once from its tiles, walkmesh, doors and fires, and the lumps disturbed snow breaks into.
//   uSnowMap   r = how well the ground holds snow (1 open ground .. 0 a swept road), g = the drifts (0 scoured, 0.5 even, 1 deep),
//              b = how trodden the snow is (0 untouched .. 1 broken into lumps), a = how much a fire or a doorway melts it
//   uSnowClump rg = a lump's tilt (0.5 = level), b = its height 0..1 (the creases between lumps are 0), a = the lump's own random number
#include "cx_wx_snowlay.glsl"
layout(binding = 36) uniform sampler2D uSnowMap;
layout(binding = 37) uniform sampler2D uSnowClump;
uniform vec4 uSnowArea;    // xy = the area's own offset into the patterns (m), z = 0 powder .. 1 crust, w = the wind's heading (radians)
uniform vec4 uSnowMapXf;   // xy = the map's origin (m), z = uv per metre, w = 1 while the map is held
uniform vec4 uSnowForm;    // x = how strongly snow breaks into lumps, y = how clear roads are kept, z = metres of snow at full cover, w = 1 while the near surface covers the deep snow round the eye, for the grass

/// Metres the clump tile spans before it repeats, and a texel of its base level.
const float CX_SNOW_CLUMP_TILE_M = 4.0;
const float CX_SNOW_CLUMP_TEXEL_M = CX_SNOW_CLUMP_TILE_M / 1024.0;
/// Metres from the eye within which the near surface, while it draws, covers the ground wherever snow lies deep.
const float CX_SNOW_SHEET_M = 6.0;

struct CxSnowGround { float holds, drift, broken, heat; };

/// The map at a world position; open, even, untouched ground where the area has none.
CxSnowGround CxSnowGroundAt(vec2 xy)
{
    if (uSnowMapXf.w <= 0.5) return CxSnowGround(1.0, 0.5, 0.0, 0.0);
    vec4 m = textureLod(uSnowMap, (xy - uSnowMapXf.xy) * uSnowMapXf.z, 0.0);
    return CxSnowGround(mix(1.0, m.r, clamp(uSnowForm.y, 0.0, 1.0)), m.g, m.b, m.a);
}

/// `g` with the area's own unevenness worked into its drifts, which is what the cover and the depth go by. `noise` is the
/// weather noise tile at `xy + uSnowArea.xy`.
CxSnowGround CxSnowUneven(CxSnowGround g, vec4 noise, float vary)
{
    g.drift = CxSnowLie(g.drift, noise.z, noise.x, vary);
    return g;
}

/// Metres of untrodden snow standing at a point, for cover 0..1 that the shelter and the slope have already cut.
float CxSnowDepthM(float cover, CxSnowGround g)
{
    return CxSnowMetres(uSnowForm.z, cover, g.drift, g.holds, g.heat);
}

/// The lump at a world position, for a pixel `px` metres wide. The slow noise shifts the tile about by up to half a metre, so
/// its repeat does not line up; a crust breaks into larger plates than powder.
vec4 CxSnowClumpAt(vec2 xy, float nBroad, float px)
{
    float size = mix(1.0, 1.4, uSnowArea.z);
    vec2 at = (xy + (nBroad - 0.5) * vec2(1.1, -0.8)) / size;
    return textureLod(uSnowClump, at / CX_SNOW_CLUMP_TILE_M, max(log2(max(px / size, 1e-6) / CX_SNOW_CLUMP_TEXEL_M), 0.0));
}
#endif
