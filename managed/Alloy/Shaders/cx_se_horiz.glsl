//=============================================================================
//
// cx_se_horiz.glsl
//
// The painted horizon: the silhouette a sky profile's horizon layer describes by its kind, height, roughness and
// haze (HORIZON_KIND .. HORIZON_HAZE), each kind's look from its HORIZON_<KIND>* values. Up to three rows of it stand one
// behind another (HORIZON2_*, HORIZON3_*), each on its own part of the compass (HORIZON_FACE). The dome (cx_skyengine)
// asks SkyHorizonRow for each and lights the row's colour (HORIZON_COLOUR) as it lights the land.
//=============================================================================

#ifndef CX_SE_HORIZ
#define CX_SE_HORIZ

#include "cx_se_lib.glsl"

// The painted horizon's kinds, as the profile's HORIZON_KIND numbers them.
const int HORIZON_KIND_NONE = 0;
const int HORIZON_KIND_RIDGES = 1;
const int HORIZON_KIND_DUNES = 2;
const int HORIZON_KIND_TREELINE = 3;
const int HORIZON_KIND_SKYLINE = 4;
const int HORIZON_KIND_SPIRES = 5;
const int HORIZON_KIND_SEA = 6;

const float SKY_HORIZON_TURN = 6.2831853;

/// 0..1, the same for the same cell and seed.
float SkyHorizonHash(float cell, float seed)
{
    return fract(sin(cell * 12.9898 + seed * 78.233) * 43758.5453);
}

/// Smooth value noise along the horizon with `cells` (a whole number) cells in the turn, so it meets itself.
float SkyHorizonNoise(float turn, float cells, float seed)
{
    float x = turn * cells;
    float cell = floor(x);
    float f = x - cell;
    float a = SkyHorizonHash(cell, seed);
    float b = SkyHorizonHash(mod(cell + 1.0, cells), seed);
    return mix(a, b, f * f * (3.0 - 2.0 * f));
}

/// A crease where the noise crosses its middle: a sharp crest.
float SkyHorizonCrest(float noise)
{
    return 1.0 - abs(2.0 * noise - 1.0);
}

/// Mountains: broad masses, sharp crests, and broken rock as roughness grows.
float SkyHorizonRidges(float turn, float roughness)
{
    vec3 cells = HORIZON_RIDGES_CELLS;
    vec4 look = HORIZON_RIDGES;
    float mass = SkyHorizonNoise(turn, cells.x, 1.0);
    float crest = SkyHorizonCrest(SkyHorizonNoise(turn, cells.y, 2.0));
    float rock = SkyHorizonCrest(SkyHorizonNoise(turn, cells.z, 3.0));
    return look.x + look.y * mass + look.z * crest + look.w * roughness * rock;
}

/// Sand: long rounded swells, rippled as roughness grows.
float SkyHorizonDunes(float turn, float roughness)
{
    vec2 cells = HORIZON_DUNES_CELLS;
    vec3 look = HORIZON_DUNES;
    float swell = SkyHorizonNoise(turn, cells.x, 4.0);
    float ripple = 0.5 + 0.5 * sin(turn * SKY_HORIZON_TURN * cells.y);
    return look.x + look.y * swell * swell * (3.0 - 2.0 * swell) + look.z * roughness * ripple;
}

/// Woods: one tree to a cell over a low undergrowth, round crowns turning to pointed ones as roughness grows.
float SkyHorizonTreeline(float turn, float roughness)
{
    vec2 cells = HORIZON_TREELINE_CELLS;
    vec3 look = HORIZON_TREELINE;
    float x = turn * cells.x;
    float cell = floor(x);
    float across = x - cell - 0.5;
    float crown = sqrt(max(1.0 - 4.0 * across * across, 0.0));
    float point = 1.0 - 2.0 * abs(across);
    float tree = (look.x + (1.0 - look.x) * SkyHorizonHash(cell, 5.0)) * mix(crown, point, roughness);
    return max(tree, look.y + look.z * SkyHorizonNoise(turn, cells.y, 6.0));
}

/// A city: towers with gaps between them over lower roofs, a spire on some towers as roughness grows.
float SkyHorizonSkyline(float turn, float roughness)
{
    vec2 cells = HORIZON_SKYLINE_CELLS;
    vec4 look = HORIZON_SKYLINE;
    vec4 spires = HORIZON_SKYLINE_SPIRE;
    float x = turn * cells.x;
    float cell = floor(x);
    float across = x - cell;
    float tower = (look.x + look.y * SkyHorizonHash(cell, 7.0)) * step(spires.x, across) * step(across, 1.0 - spires.x);
    float spire = step(1.0 - spires.y * roughness, SkyHorizonHash(cell, 9.0)) * step(abs(across - 0.5), spires.z);
    float roofs = look.z + look.w * SkyHorizonHash(floor(turn * cells.y), 8.0);
    return max(max(tower, roofs), (tower + spires.w) * spire);
}

/// Needles: one spire to a cell, set off its middle, over a jagged floor, narrower as roughness grows.
float SkyHorizonSpires(float turn, float roughness)
{
    vec2 cells = HORIZON_SPIRES_CELLS;
    vec4 look = HORIZON_SPIRES;
    vec2 floorLook = HORIZON_SPIRES_FLOOR;
    float x = turn * cells.x;
    float cell = floor(x);
    float across = x - cell - 0.5;
    float centre = (SkyHorizonHash(cell, 10.0) - 0.5) * look.x;
    float width = look.y - look.z * roughness;
    float flank = clamp(1.0 - abs(across - centre) / width, 0.0, 1.0);
    float needle = (look.w + (1.0 - look.w) * SkyHorizonHash(cell, 11.0)) * flank * flank;
    return max(needle, floorLook.x + floorLook.y * SkyHorizonCrest(SkyHorizonNoise(turn, cells.y, 12.0)));
}

/// Open water: the flat sea line, with a far coast rising over part of the turn, rockier as roughness grows.
float SkyHorizonSea(float turn, float roughness)
{
    vec2 cells = HORIZON_SEA_CELLS;
    vec3 look = HORIZON_SEA;
    float shore = smoothstep(look.x, look.y, SkyHorizonNoise(turn, cells.x, 13.0));
    float land = SkyHorizonNoise(turn, cells.y, 14.0);
    return shore * (look.z + (1.0 - look.z) * mix(land, SkyHorizonCrest(land), roughness));
}

/// A row of the painted horizon, its fields as the profile holds them.
struct SkyHorizonLook
{
    int kind;
    float height, roughness, haze;
    vec3 colour;
    vec2 face;      // the part of the compass it fills: its middle's bearing and how wide it is, degrees
};

const int HORIZON_ROWS = 3;

/// Row `i`: 0 the nearest.
SkyHorizonLook SkyHorizonRowAt(int i)
{
#define CX_ROW(N) SkyHorizonLook(int(N##_KIND + 0.5), N##_HEIGHT, N##_ROUGHNESS, N##_HAZE, N##_COLOUR, N##_FACE)
    return i == 0 ? CX_ROW(HORIZON) : i == 1 ? CX_ROW(HORIZON2) : CX_ROW(HORIZON3);
#undef CX_ROW
}

/// The painted horizon toward `dir` (world, z up). x: how much of the pixel the silhouette covers, everything below its
/// line down to the nadir; y: the share of the air behind it its colour takes, a mist `haze` deep on the horizon line.
/// Its line rises `height` degrees at most, so at 0 it is the flat horizon. Kind none covers nothing, nor does a row
/// outside its part of the compass, where it has sunk to the ground. `row` sets one row's shapes apart from another's.
vec2 SkyHorizonRow(vec3 dir, SkyHorizonLook look, int row)
{
    int kind = look.kind;
    float height = look.height, roughness = look.roughness, haze = look.haze;
    if (kind == HORIZON_KIND_NONE)
        return vec2(0.0);
    float turn = length(dir.xy) > 1e-6 ? fract(atan(dir.y, dir.x) / SKY_HORIZON_TURN + 0.381966 * float(row)) : 0.0;
    float inside = 1.0;
    if (look.face.y < 359.5)
    {
        float off = abs(mod(degrees(atan(dir.x, dir.y)) - look.face.x + 540.0, 360.0) - 180.0), left = 0.5 * look.face.y - off;
        height *= smoothstep(0.0, min(12.0, 0.25 * look.face.y + 0.1), left);
        inside = smoothstep(0.0, 0.5, left);
    }
    float shape = 0.0;
    if (kind == HORIZON_KIND_RIDGES)
        shape = SkyHorizonRidges(turn, roughness);
    else if (kind == HORIZON_KIND_DUNES)
        shape = SkyHorizonDunes(turn, roughness);
    else if (kind == HORIZON_KIND_TREELINE)
        shape = SkyHorizonTreeline(turn, roughness);
    else if (kind == HORIZON_KIND_SKYLINE)
        shape = SkyHorizonSkyline(turn, roughness);
    else if (kind == HORIZON_KIND_SPIRES)
        shape = SkyHorizonSpires(turn, roughness);
    else if (kind == HORIZON_KIND_SEA)
        shape = SkyHorizonSea(turn, roughness);
    float elevation = degrees(asin(clamp(dir.z, -1.0, 1.0)));
    float above = elevation - height * shape;
    float cover = clamp(0.5 - above / max(fwidth(above), 1e-4), 0.0, 1.0);
    vec2 fall = HORIZON_MIST_FALL;
    float mist = haze * exp(-abs(elevation) / max(fall.x, fall.y * height));
    return vec2(cover * inside, mist);
}

#endif // CX_SE_HORIZ
