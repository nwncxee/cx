// looks: tile-edge normals (cx.shader slot "seam", lit stage). Each tile smoothed its normals over its own triangles
// only, so two tiles disagree at their shared edge and the light folds along the grid. Near the line a tile's ground
// leans toward its true face normal, which the two sides share wherever the ground itself runs on.
// CX_PLUG_LOOKLIT.z is the tile blend's strength.
#include "cx_plug_params.glsl"
// NWN's tile, the band a seam's normals blend over (metres), the most they lean, and the ground's normal z at least
const float CX_TILE_M = 10.0, CX_SEAM_INNER = 0.15, CX_SEAM_OUTER = 0.9, CX_SEAM_LEAN = 0.8, CX_SEAM_GROUND = 0.7;

vec3 CxPlugSeam(vec3 N, vec3 dp1, vec3 dp2, vec3 world, int draw)
{
    float k = CX_PLUG_LOOKLIT.z;
    if (k <= 0.0 || uDraw[draw].emi.w <= 0.5) return N;
    vec2 off = world.xy / CX_TILE_M;
    off = abs(off - floor(off + 0.5)) * CX_TILE_M;
    vec3 nf = normalize(cross(dp1, dp2));
    if (dot(nf, N) < 0.0) nf = -nf;
    float w = k * CX_SEAM_LEAN * (1.0 - smoothstep(CX_SEAM_INNER, CX_SEAM_OUTER, min(off.x, off.y)));
    return w > 0.0 && nf.z > CX_SEAM_GROUND ? normalize(mix(N, nf, w)) : N;
}
