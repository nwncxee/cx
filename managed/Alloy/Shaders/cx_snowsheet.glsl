#ifndef CX_SNOWSHEET
#define CX_SNOWSHEET
// The near surface's vertices as cx_snowsheet_c leaves them for cx_snowsheet_v: two square grids round the camera's focus, the
// inner one three times as fine as the outer (cx_core's alloy::pass::snow_sheet lays them out), side by side in one
// RGBA32F image. A texel is a vertex:
//   x = the height of the ground there, y = how far above it the snow's surface stands (m; a little below 0 where there is
//   no snow, so that the surface goes under the ground instead of ending over it, and CX_SHEET_NONE where there is no ground),
//   z = how broken the snow is, w = the surface's normal (CxSheetUnpackN)
// The row under them says where the grids lie: texel 0 and 1 each grid's corner (xy) and its spacing (z), texel 2 the focus
// (xy) and how strongly snow breaks into lumps (w).
const int CX_SHEET_CELLS = 126;               // a side, in cells: the inner grid is 42 cells of the outer one
const int CX_SHEET_VERTS = CX_SHEET_CELLS + 1;
const float CX_SHEET_NONE = -1000.0;
/// Metres a side of the map of the ground's height (alloy::pass::snow_sheet's GROUND_SIDE_M).
const float CX_SHEET_GROUND_M = 38.4;
/// How far under the ground the surface runs where it has no snow to show.
const float CX_SHEET_DIVE_M = 0.045;
/// Neighbours further apart in height than this are a step or a wall, not a slope; a wide cell allows a steep slope's rise.
const float CX_SHEET_LEDGE_M = 0.25;
float CxSheetLedge(float cell) { return max(CX_SHEET_LEDGE_M, 1.5 * cell); }

float CxSheetPackN(vec3 n)
{
    ivec2 q = ivec2(round(clamp(n.xy, -1.0, 1.0) * 1023.0)) + 1023;
    return float(q.x + q.y * 2048);
}

vec3 CxSheetUnpackN(float w)
{
    int q = int(w + 0.5);
    vec2 xy = (vec2(float(q & 2047), float(q >> 11)) - 1023.0) / 1023.0;
    return normalize(vec3(xy, sqrt(max(1.0 - dot(xy, xy), 0.0025))));
}
#endif
