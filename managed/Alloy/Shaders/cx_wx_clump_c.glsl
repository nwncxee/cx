// The lump tile (cx_wx_snowmap's uSnowClump), baked once per device: the angular chunks disturbed snow breaks into, 4 to 16 cm
// across, over an 8 m tile that repeats seamlessly. A heavier lump takes ground from its neighbours, so the sizes mix and
// every border is straight.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
#include "cx_wx_shape.glsl"
layout(rgba8, binding = 0) writeonly uniform image2D uOut;
uniform int uSize;

/// Lumps along the tile before any is swallowed: 8 cm each.
const int CX_CLUMP_CELLS = 100;
/// The heaviest lump's pull, in squared cells.
const float CX_CLUMP_PULL = 1.4;
/// Cells each way a lump's border is looked for in: a seed past it cannot reach.
const int CX_CLUMP_WALK = 2;

/// Cell `c`'s place on the tile, the same one tile over.
vec2 CxClumpWrap(ivec2 c) { return vec2((c + CX_CLUMP_CELLS) % CX_CLUMP_CELLS); }

/// Cell `c`'s lump: where it sits (cells) and its pull.
vec3 CxClumpSeed(ivec2 c)
{
    vec2 w = CxClumpWrap(c);
    vec2 off = vec2(CxWxEdgeHash(w + 3.0), CxWxEdgeHash(w + 131.0)) - 0.5;
    float pull = CxWxEdgeHash(w + 257.0);
    return vec3(vec2(c) + 0.5 + off * 0.9, pull * pull * CX_CLUMP_PULL);
}

/// The tile at `p` cells from its corner: uSnowClump's four channels.
vec4 CxClumpEval(vec2 p)
{
    ivec2 at = ivec2(floor(p)), own = at;
    vec2 mid = p;
    float near = 1e9;
    for (int y = -CX_CLUMP_WALK; y <= CX_CLUMP_WALK; y++)
        for (int x = -CX_CLUMP_WALK; x <= CX_CLUMP_WALK; x++)
        {
            vec3 s = CxClumpSeed(at + ivec2(x, y));
            float d = dot(p - s.xy, p - s.xy) - s.z;
            if (d < near) { near = d; own = at + ivec2(x, y); mid = s.xy; }
        }
    // how far the nearest border is, and which way it lies
    float edge = 1e9;
    vec2 toward = vec2(0.0);
    for (int y = -CX_CLUMP_WALK; y <= CX_CLUMP_WALK; y++)
        for (int x = -CX_CLUMP_WALK; x <= CX_CLUMP_WALK; x++)
        {
            ivec2 c = at + ivec2(x, y);
            if (c == own) continue;
            vec3 s = CxClumpSeed(c);
            vec2 between = s.xy - mid;
            float len = max(length(between), 1e-4);
            float e = (dot(p - s.xy, p - s.xy) - s.z - near) / (2.0 * len);
            if (e < edge) { edge = e; toward = between / len; }
        }
    vec2 w = CxClumpWrap(own);
    float heading = CxWxEdgeHash(w + 641.0) * 6.2831853;
    vec2 tilt = vec2(cos(heading), sin(heading)) * (0.12 + 0.5 * CxWxEdgeHash(w + 769.0))
              + toward * (0.55 * (1.0 - smoothstep(0.0, 0.3, edge)));
    float height = (0.45 + 0.55 * CxWxEdgeHash(w + 523.0)) * smoothstep(0.0, 0.12 + 0.26 * CxWxEdgeHash(w + 887.0), edge);
    return vec4(clamp(tilt * 0.5 + 0.5, 0.0, 1.0), height, CxWxEdgeHash(w + 409.0));
}

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(t, ivec2(uSize)))) return;
    imageStore(uOut, t, CxClumpEval((vec2(t) + 0.5) / float(uSize) * float(CX_CLUMP_CELLS)));
}
