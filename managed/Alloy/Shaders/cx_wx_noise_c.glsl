// The weather noise tile (cx_wx_lib's uWxNoise), baked once per context: periodic value noise, each octave's
// lattice a whole number of cells across the 32 m tile so the tile repeats without a seam.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
#include "cx_wx_shape.glsl"
layout(rgba16f, binding = 0) writeonly uniform image2D uOut;
uniform int uSize;

const float CX_TILE_M = 32.0;

/// Value noise at <c>p</c> metres on a lattice of <c>cells</c> per tile, wrapped; <c>salt</c> decorrelates octaves.
float CxPNoise(vec2 p, float cells, float salt)
{
    vec2 q = p * (cells / CX_TILE_M);
    vec2 i = floor(q), f = fract(q);
    f = f * f * (3.0 - 2.0 * f);
    vec2 i0 = mod(i, cells), i1 = mod(i + 1.0, cells);
    return mix(mix(CxWxEdgeHash(vec2(i0.x, i0.y) + salt), CxWxEdgeHash(vec2(i1.x, i0.y) + salt), f.x),
               mix(CxWxEdgeHash(vec2(i0.x, i1.y) + salt), CxWxEdgeHash(vec2(i1.x, i1.y) + salt), f.x), f.y);
}

/// Anisotropic quintic-smooth value noise over <c>cells</c> per tile (even integers keep oblique rotated coordinates tile-periodic).
float CxPNoise2(vec2 p, vec2 cells, float salt)
{
    vec2 q = p * (cells / CX_TILE_M);
    vec2 i = floor(q), f = fract(q);
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    vec2 i0 = mod(i, cells), i1 = mod(i + 1.0, cells);
    return mix(mix(CxWxEdgeHash(vec2(i0.x, i0.y) + salt), CxWxEdgeHash(vec2(i1.x, i0.y) + salt), u.x),
               mix(CxWxEdgeHash(vec2(i0.x, i1.y) + salt), CxWxEdgeHash(vec2(i1.x, i1.y) + salt), u.x), u.y);
}

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(t, ivec2(uSize)))) return;
    vec2 p = (vec2(t) + 0.5) / float(uSize) * CX_TILE_M;
    // Rotated periodic wind frame: integer period holds for any even cell counts (10, 20, 16, 56) over 32 m.
    vec2 wp = vec2(p.x + 0.5 * p.y, p.y - 0.5 * p.x);
    vec2 warp = (vec2(CxPNoise2(p, vec2(8.0), 53.0), CxPNoise2(p, vec2(8.0), 61.0)) - 0.5) * 1.6;
    float broad = CxPNoise2(wp + warp, vec2(10.0, 20.0), 73.0);
    broad = broad * broad * (3.0 - 2.0 * broad);
    float ripRaw = CxPNoise2(wp + warp * 0.7, vec2(16.0, 56.0), 89.0);
    float sastrugi = 1.0 - abs(ripRaw * 2.0 - 1.0);
    sastrugi *= sastrugi;
    float powder = CxPNoise2(p + warp * 0.25, vec2(160.0, 160.0), 113.0);
    float mound = clamp(0.10 + 0.52 * broad + 0.28 * sastrugi * (0.45 + 0.55 * broad) + 0.10 * powder, 0.0, 1.0);
    imageStore(uOut, t, vec4(CxPNoise(p, 24.0, 0.0), CxPNoise(p, 100.0, 17.0), CxPNoise(p, 8.0, 41.0), mound));
}
