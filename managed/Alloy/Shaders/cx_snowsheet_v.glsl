// The near surface: snow as geometry over the ground round the camera's focus, drawn with the lit ground's own fragment stage
// (CX_SNOW_SHEET) and, ahead of it, into the depth prepass. No vertex buffer: a vertex is its number, and what stands there
// comes from cx_snowsheet_c's image. First the two grids' triangles, then the lumps broken snow leaves.
#version 460 core
uniform mat4 uVP;
uniform int uDrawBase;         // the record the surface is lit by
layout(binding = 47) uniform sampler2D uSnowSheet;
#include "cx_wx_hash.glsl"
#include "cx_snowsheet.glsl"
invariant gl_Position;
out vec2 vUV;
out vec3 vWorld;
out vec3 vNrm;
out vec4 vTan;
out float vDepth;
out vec2 vChart;
flat out int vDraw;
flat out float vLodGain;

const int CX_SHEET_GRID_VERTS = CX_SHEET_CELLS * CX_SHEET_CELLS * 6;
/// The lumps: one to a cell of the world at most, CX_LUMP_SIDE cells a side round the focus, each CX_LUMP_TRIS triangles.
const int CX_LUMP_SIDE = 56;
const int CX_LUMP_TRIS = 8;
const float CX_LUMP_CELL_M = 0.4;
const float CX_LUMP_FAR_M = 11.0;

vec4 CxSheetTexel(int grid, ivec2 v) { return texelFetch(uSnowSheet, ivec2(grid * CX_SHEET_VERTS + v.x, v.y), 0); }
vec4 CxSheetHead(int i) { return texelFetch(uSnowSheet, ivec2(i, CX_SHEET_VERTS), 0); }

/// `up`, here and for a lump: how far over the ground.
bool CxSheetCorner(int n, out vec3 p, out vec3 nrm, out float up)
{
    p = vec3(0.0); nrm = vec3(0.0, 0.0, 1.0); up = 0.0;
    int grid = n / CX_SHEET_GRID_VERTS, cell = (n % CX_SHEET_GRID_VERTS) / 6, k = n % 6;
    ivec2 c = ivec2(cell % CX_SHEET_CELLS, cell / CX_SHEET_CELLS);
    vec4 at = CxSheetHead(grid);
    if (grid == 1)
    {
        // the outer grid leaves the inner one's place to it, but for one cell all round that hides where they meet
        vec4 inner = CxSheetHead(0);
        vec2 q = at.xy + (vec2(c) + 0.5) * at.z - inner.xy;
        float far = inner.z * float(CX_SHEET_CELLS) - at.z;
        if (all(greaterThan(q, vec2(at.z))) && all(lessThan(q, vec2(far)))) return false;
    }
    vec4 s[4];
    for (int i = 0; i < 4; i++) s[i] = CxSheetTexel(grid, c + ivec2(i & 1, i >> 1));
    // the cell is cut along its flatter diagonal, counter-clockwise from above either way
    bool other = abs((s[1].x + s[1].y) - (s[2].x + s[2].y)) < abs((s[0].x + s[0].y) - (s[3].x + s[3].y));
    const int one[6] = int[6](0, 1, 3, 0, 3, 2), two[6] = int[6](0, 1, 2, 1, 3, 2);
    int first = k < 3 ? 0 : 3;
    ivec3 tri = other ? ivec3(two[first], two[first + 1], two[first + 2]) : ivec3(one[first], one[first + 1], one[first + 2]);
    vec3 ground = vec3(s[tri.x].x, s[tri.y].x, s[tri.z].x), snow = vec3(s[tri.x].y, s[tri.y].y, s[tri.z].y);
    float low = min(min(snow.x, snow.y), snow.z), high = max(max(snow.x, snow.y), snow.z);
    if (low <= CX_SHEET_NONE || high <= 0.01 - CX_SHEET_DIVE_M) return false;
    if (max(max(ground.x, ground.y), ground.z) - min(min(ground.x, ground.y), ground.z) > CxSheetLedge(at.z)) return false;
    int mine = tri[k - first];
    up = s[mine].y;
    p = vec3(at.xy + vec2(c + ivec2(mine & 1, mine >> 1)) * at.z, s[mine].x + up);
    nrm = CxSheetUnpackN(s[mine].w);
    return true;
}

/// The surface at a place: x = the ground, y = the snow over it, z = how broken it is; no snow where neither grid reaches.
vec3 CxSheetAt(vec2 xy)
{
    for (int grid = 0; grid < 2; grid++)
    {
        vec4 at = CxSheetHead(grid);
        vec2 q = (xy - at.xy) / at.z;
        if (any(lessThan(q, vec2(0.0))) || any(greaterThanEqual(q, vec2(float(CX_SHEET_CELLS))))) continue;
        ivec2 c = ivec2(q);
        vec2 f = q - vec2(c);
        return mix(mix(CxSheetTexel(grid, c).xyz, CxSheetTexel(grid, c + ivec2(1, 0)).xyz, f.x),
                   mix(CxSheetTexel(grid, c + ivec2(0, 1)).xyz, CxSheetTexel(grid, c + 1).xyz, f.x), f.y);
    }
    return vec3(0.0, CX_SHEET_NONE, 0.0);
}

/// A lump's vertex: an uneven octahedron, half sunk. Where it lies, its size and its turn go by its place in the world alone.
bool CxSheetLump(int n, out vec3 p, out vec3 nrm, out float up)
{
    p = vec3(0.0); nrm = vec3(0.0, 0.0, 1.0); up = 0.0;
    int lump = n / (3 * CX_LUMP_TRIS), tri = (n / 3) % CX_LUMP_TRIS, corner = n % 3;
    vec4 focus = CxSheetHead(2);
    if (focus.w <= 0.0) return false;
    ivec2 cell = ivec2(floor(focus.xy / CX_LUMP_CELL_M)) + ivec2(lump % CX_LUMP_SIDE, lump / CX_LUMP_SIDE) - CX_LUMP_SIDE / 2;
    uint seed = uint(cell.x & 0xffff) | uint(cell.y & 0xffff) << 16u;
    vec3 a = CxHash3(seed * 3u + 1u), b = CxHash3(seed * 3u + 2u), c = CxHash3(seed * 3u + 3u);
    vec2 xy = (vec2(cell) + 0.1 + 0.8 * a.xy) * CX_LUMP_CELL_M;
    vec3 s = CxSheetAt(xy);
    float here = s.z * focus.w * (1.0 - smoothstep(0.6 * CX_LUMP_FAR_M, CX_LUMP_FAR_M, distance(xy, focus.xy)));
    if (s.y < 0.01 || a.z >= here) return false;
    float size = mix(0.011, 0.03, b.x * b.x) * smoothstep(0.0, 0.2, here - a.z);
    float turn = b.y * 6.2831853;
    vec2 cs = vec2(cos(turn), sin(turn));
    vec3 far = 0.7 + 0.6 * c, near = 0.7 + 0.6 * vec3(c.z, c.x, b.z);
    vec3 side = vec3((tri & 1) == 0 ? 1.0 : -1.0, (tri & 2) == 0 ? 1.0 : -1.0, (tri & 4) == 0 ? 1.0 : -1.0);
    vec3 r = mix(near, far, greaterThan(side, vec3(0.0))) * side * vec3(1.0, 1.0, 0.75) * size;
    vec3 v[3] = vec3[3](vec3(r.x * cs, 0.0), vec3(-r.y * cs.y, r.y * cs.x, 0.0), vec3(0.0, 0.0, r.z));
    bool flip = side.x * side.y * side.z < 0.0;
    vec3 face = normalize(cross(v[1] - v[0], v[2] - v[0])) * (flip ? -1.0 : 1.0);
    p = vec3(xy, s.x + s.y + size * 0.2) + v[flip && corner > 0 ? 3 - corner : corner];
    up = p.z - s.x;
    // a lump this small scatters the light it takes: half its faces' own slope is all that shows
    nrm = normalize(face + vec3(0.0, 0.0, 1.0));
    return true;
}

void main()
{
    vec3 p, n;
    float up;
    bool drawn = gl_VertexID < 2 * CX_SHEET_GRID_VERTS ? CxSheetCorner(gl_VertexID, p, n, up) : CxSheetLump(gl_VertexID - 2 * CX_SHEET_GRID_VERTS, p, n, up);
    // what is not drawn has all its corners in one place
    if (drawn) gl_Position = uVP * vec4(p, 1.0);
    else gl_Position = vec4(2.0, 2.0, 0.0, 1.0);
    vWorld = p;
    vNrm = n;
    vDepth = gl_Position.w;
    vUV = vec2(0.0);
    vTan = vec4(0.0);
    vChart = vec2(up, 0.0);   // it has no chart: what was spilled on it is measured from the ground (cx_spill_lit)
    vDraw = uDrawBase;
    vLodGain = 0.0;
}
