// The near surface's vertices, one invocation each, every frame it draws. The cover map looks down on the world along the
// fall, so its depth under a vertex is the height of what the snow lies on; how deep the snow lies there is the area's own
// (CxSnowDepthM), less what feet have trodden down. cx_snowsheet.glsl has what is written, cx_snowsheet_v draws it.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba32f, binding = 0) writeonly uniform image2D uSheetOut;
uniform sampler2D uCoverDepth;
uniform sampler2DArrayShadow uSunShadow;
uniform vec3 uEyePos;
uniform mat4 uCoverVpInv;
uniform vec4 uWeather;         // y = the snow cover
uniform vec4 uSnowLook;        // w = the slope snow stops at
uniform vec4 uSnowLight;       // w = how unevenly it lies
uniform vec4 uSnowPom;         // w = the clock prints in lying snow fill by
uniform vec4 uWxRun;           // the other prints' clock (cx_wx_track)
uniform vec4 uSheetGrid[2];    // xy = a grid's corner, z = its spacing
uniform vec4 uSheetFocus;      // xyz = the camera's focus, w = the deepest the snow stands (m)
uniform vec4 uSheetArea;       // the area's corners
uniform ivec2 uSheetCount;     // how many of each below
uniform vec4 uSheetWaterBox[4];
uniform vec4 uSheetWaterZ;     // the height of the water lying in each box
uniform vec4 uSheetItem[64];   // what is to stay clear of snow, seen from above: its middle and half its sides
uniform vec4 uSheetItemZ[16];  // the heights of their feet
layout(binding = 24) uniform sampler2D uWxNoise;   // the weather noise tile, 32 m (cx_wx_lib)
float CxClock() { return 0.0; }   // cx_wx_ring's rings, of which only the hash cx_wx_snow takes is read here
#include "cx_wx_ring.glsl"
#include "cx_wx_edge.glsl"
#include "cx_wx_snow.glsl"
#include "cx_wx_snowmap.glsl"
#include "cx_wx_track.glsl"
#include "cx_snowsheet.glsl"

const float CX_SHEET_VOID = -1e6;
/// Half the distance a vertex's slope is measured over: both grids measure the same one, so they shade alike where they meet.
const float CX_SHEET_SLOPE_M = 0.225;
/// Metres over which the surface runs out at the area's edge, and before the outer grid's.
const float CX_SHEET_FADE_M = 1.2;
/// Snow stands above the ground only where the ground is already white all over: it rises between these shares of the
/// supply that closes its cover.
const vec2 CX_SHEET_RISE = vec2(1.0, 2.0);
/// What a full-depth print leaves under the foot: this share of the snow, and no more than so many metres.
const vec2 CX_SHEET_PACKED = vec2(0.35, 0.025);

float CxSheetCoverZ(ivec2 t, vec2 size)
{
    float d = texelFetch(uCoverDepth, t, 0).r;
    if (d >= 1.0) return CX_SHEET_VOID;
    vec4 w = uCoverVpInv * vec4((vec2(t) + 0.5) / size * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    return w.z / w.w;
}

/// The height of what the fall strikes at cover `uv`: of the four texels round it as one surface, of the lowest where they
/// are not one.
float CxSheetTop(vec2 uv)
{
    ivec2 size = textureSize(uCoverDepth, 0);
    vec2 at = uv * vec2(size) - 0.5;
    ivec2 i = ivec2(floor(at));
    if (any(lessThan(i, ivec2(0))) || any(greaterThanEqual(i + 1, size))) return CX_SHEET_VOID;
    vec2 f = at - vec2(i), s = vec2(size);
    vec4 z = vec4(CxSheetCoverZ(i, s), CxSheetCoverZ(i + ivec2(1, 0), s), CxSheetCoverZ(i + ivec2(0, 1), s), CxSheetCoverZ(i + 1, s));
    float low = min(min(z.x, z.y), min(z.z, z.w)), high = max(max(z.x, z.y), max(z.z, z.w));
    return high - low > CX_SHEET_LEDGE_M ? low : mix(mix(z.x, z.y, f.x), mix(z.z, z.w, f.x), f.y);
}

/// The rise per metre from `a` over `z` to `b`, CX_SHEET_SLOPE_M apart; a side that is a ledge is left out.
float CxSheetRise(float a, float z, float b)
{
    bool left = abs(z - a) < 1.5 * CX_SHEET_SLOPE_M, right = abs(b - z) < 1.5 * CX_SHEET_SLOPE_M;
    if (left && right) return (b - a) / (2.0 * CX_SHEET_SLOPE_M);
    return left ? (z - a) / CX_SHEET_SLOPE_M : right ? (b - z) / CX_SHEET_SLOPE_M : 0.0;
}

/// How far the snow at `p` is trodden down 0..1, over a cell rather than at a point: a grid that hit or missed a print's wall
/// would crawl. `rim` = what was thrown up round it.
float CxSheetTrodden(vec3 p, float cell, out float rim)
{
    float sum = 0.0;
    rim = 0.0;
    for (int k = 0; k < 5; k++)
    {
        vec2 off = k == 0 ? vec2(0.0) : vec2((k & 1) == 0 ? -0.25 : 0.25, k < 3 ? -0.25 : 0.25) * cell;
        int kind;
        cxTrackRim = 0.0;
        float d = CxTrack(vec3(p.xy + off, p.z), kind).x;
        if (kind != CX_TRACK_WEATHER_SNOW && kind != CX_TRACK_SNOW) continue;
        sum += clamp(d, 0.0, 1.0);
        rim += clamp(cxTrackRim, 0.0, 1.0);
    }
    rim *= 0.2;
    return sum * 0.2;
}

vec4 CxSheetVertex(vec2 xy, float cell, bool outer)
{
    const vec4 none = vec4(0.0, CX_SHEET_NONE, 0.0, CxSheetPackN(vec3(0.0, 0.0, 1.0)));
    vec2 in0 = xy - uSheetArea.xy, in1 = uSheetArea.zw - xy;
    float keep = smoothstep(0.0, CX_SHEET_FADE_M, min(min(in0.x, in0.y), min(in1.x, in1.y)));
    float away = distance(xy, uSheetFocus.xy), reach = 0.5 * float(CX_SHEET_CELLS) * cell - cell;
    if (outer) keep *= 1.0 - smoothstep(reach - CX_SHEET_FADE_M, reach, away);
    if (keep <= 0.0) return none;

    // the fall leans, so where a point lies in the map goes by its height: the first look guesses the focus's, the second knows
    vec2 uv = vec2(0.0);
    float z = uSheetFocus.z;
    for (int i = 0; i < 2; i++)
    {
        uv = (uCoverVp * vec4(xy, z, 1.0)).xy * 0.5 + 0.5;
        z = CxSheetTop(uv);
        if (z <= CX_SHEET_VOID) return none;
    }

    // Beside a ledge the vertex takes the lower ground, so that the surface runs into the foot of a wall and under a fence; on
    // the upper side it runs out before the edge, or it would end there in the air.
    float ledge = CxSheetLedge(cell), low = z, drop = 4.0;
    mat2 perM = 0.5 * mat2(uCoverVp[0].xy, uCoverVp[1].xy);
    for (int k = 0; k < 8; k++)
    {
        float a = float(k) * 0.78539816, was = z;
        vec2 dir = perM * (vec2(cos(a), sin(a)) * cell);
        for (int r = 1; r <= 3; r++)
        {
            float n = CxSheetTop(uv + dir * float(r));
            if (r == 1) low = min(low, n);
            if (was - n > ledge) { drop = min(drop, float(r)); break; }
            was = n;
        }
    }
    if (low <= CX_SHEET_VOID) return none;
    if (z - low > ledge) z = low;
    else keep *= clamp((drop - 2.0) * 0.5, 0.0, 1.0);

    // a roof or a canopy over the focus hides what is under it, and a surface up there would hang over it
    float top = uSheetFocus.z + 1.5 + 0.08 * away;
    keep *= 1.0 - smoothstep(top - 0.4, top, z);
    for (int i = 0; i < uSheetCount.y; i++)
    {
        vec4 b = uSheetWaterBox[i];
        if (xy.x > b.x && xy.y > b.y && xy.x < b.z && xy.y < b.w) keep *= smoothstep(0.02, 0.08, z - uSheetWaterZ[i]);
    }
    for (int i = 0; i < uSheetCount.x && keep > 0.0; i++)
    {
        vec4 o = uSheetItem[i];
        if (abs(z - uSheetItemZ[i >> 2][i & 3]) < 1.0 + min(max(o.z, o.w), 1.0))
            keep *= smoothstep(0.0, 0.35, length(max(abs(xy - o.xy) - o.zw, 0.0)));
    }

    vec2 sx = perM * vec2(CX_SHEET_SLOPE_M, 0.0), sy = perM * vec2(0.0, CX_SHEET_SLOPE_M);
    vec2 rise = vec2(CxSheetRise(CxSheetTop(uv - sx), z, CxSheetTop(uv + sx)), CxSheetRise(CxSheetTop(uv - sy), z, CxSheetTop(uv + sy)));
    vec3 N = normalize(vec3(-rise, 1.0));
    vec3 p = vec3(xy, z);
    // the lit stage's own snow (cx_wx_litsplice), so that both have it in the same places; the slope of its depth is that
    // stage's to shade, and the vertex brings the ground's alone
    vec4 noise = textureLod(uWxNoise, (xy + uSnowArea.xy) / 32.0, 0.0);
    CxSnowGround g = CxSnowUneven(CxSnowGroundAt(xy), noise, uSnowLight.w);
    float fell = uWeather.y * CxSnowFieldSample(p, N, 0.0, true, false).x * CxSnowSlope(N.z, N.z, uSnowLook.w, noise.x);
    float margin = CxSnowMargin(CxSnowSupply(fell, g.holds, g.heat), g.drift, 0.0);
    float depth = min(CxSnowDepthM(fell, g, 0.0) * smoothstep(CX_SHEET_RISE.x, CX_SHEET_RISE.y, margin / CX_SNOW_EDGE), uSheetFocus.w) * keep;

    float rim, trodden = CxSheetTrodden(p, cell, rim);
    float packed = min(depth * CX_SHEET_PACKED.x, CX_SHEET_PACKED.y);
    float h = min(depth - trodden * (depth - packed) + rim * depth * 0.4, uSheetFocus.w);
    h -= CX_SHEET_DIVE_M * (1.0 - smoothstep(0.0, 0.03, depth));
    // clods lie round prints, where the snow thins out, and on the bank swept up beside a road
    float broken = max(CxSnowBroken(margin, max(g.broken, rim)), 0.4 * smoothstep(0.5, 1.0, 4.0 * g.holds * (1.0 - g.holds)));
    return vec4(z, h, broken * smoothstep(0.015, 0.04, depth), CxSheetPackN(N));
}

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    if (t.x >= 2 * CX_SHEET_VERTS || t.y > CX_SHEET_VERTS) return;
    int grid = t.x / CX_SHEET_VERTS;
    vec4 at = uSheetGrid[grid];
    vec4 v;
    if (t.y < CX_SHEET_VERTS) v = CxSheetVertex(at.xy + vec2(t.x - grid * CX_SHEET_VERTS, t.y) * at.z, at.z, grid == 1);
    else v = t.x < 2 ? uSheetGrid[t.x] : vec4(uSheetFocus.xyz, clamp(uSnowForm.x, 0.0, 1.0));
    imageStore(uSheetOut, t, v);
}
