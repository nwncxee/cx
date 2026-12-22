//=============================================================================
// cx_se_weather -- sky pass, once: the cloud weather map (skyWeather), which
// decides what grows where. Four fields, each EQUALISED (uniform 0..1 over the
// map), so a threshold of 1 - c leaves a share c of it clouded and the
// on-screen cover tracks the forecast (SKY_COVER) by design:
//   r  heaps: separate cells of unequal size, many small and few large,
//      gathered by broad masses and drawn into streets along the wind, with
//      open sky between -- where cumulus grows, and how large each one is
//   g  layers: long rolls across the wind, breaking up into cells -- the
//      thick and thin of stratocumulus and overcast
//   b  the kind of cloud, very broad: low leans to layers, high to heaps; a
//      cloud's own base height comes of it too (WEATHER_LIFT)
//   a  towers: a few large cells far apart -- the storm's
// The map tiles every CLOUD_WEATHER_KM (cx_se_cloudlib): far enough that the
// air hides the repeat from the ground.
//=============================================================================
#include "cx_se_noisefn.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba8) uniform writeonly image2D skyWeather;

// Each raw field's measured quantiles (offline, over this generator's own output) at 0, 10, ..., 100 percent: a
// piecewise-linear inverse CDF -> a uniform 0..1.
const float Q_HEAP[11] = float[11](-0.557, -0.180, -0.096, -0.030, 0.029, 0.090, 0.157, 0.240, 0.351, 0.533, 1.503);
const float Q_LAYER[11] = float[11](0.273, 0.510, 0.562, 0.605, 0.646, 0.687, 0.728, 0.772, 0.824, 0.889, 1.253);
const float Q_KIND[11] = float[11](0.142, 0.360, 0.405, 0.437, 0.464, 0.490, 0.514, 0.541, 0.573, 0.622, 0.820);
const float Q_TOWER[11] = float[11](-0.566, -0.271, -0.198, -0.141, -0.086, -0.031, 0.028, 0.089, 0.162, 0.260, 0.604);

float Equalise(float x, float q[11])
{
    for (int i = 0; i < 10; i++)
        if (x <= q[i + 1])
            return (float(i) + clamp((x - q[i]) / max(q[i + 1] - q[i], 1e-5), 0.0, 1.0)) / 10.0;
    return 1.0;
}

/// Cells of unequal size, one to a lattice square: how far inside the nearest cell's rim `p` lies, in squares
/// (below 0 outside every cell). A cell's reach runs from `r.x` to `r.y`, most of them near the small end.
float Cells(vec2 p, int period, vec2 r, int salt)
{
    ivec2 i = ivec2(floor(p));
    vec2 f = fract(p);
    float v = -2.0;
    for (int y = -1; y <= 1; y++)
    for (int x = -1; x <= 1; x++)
    {
        vec3 h = SkyHash3(NzWrap(ivec3(i + ivec2(x, y), salt), period));
        float d = length(vec2(x, y) + h.xy - f);
        v = max(v, mix(r.x, r.y, h.z * h.z) - d);
    }
    return v;
}

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyWeather);
    if (any(greaterThanEqual(px, size)))
        return;
    vec2 uv = (vec2(px) + 0.5) / vec2(size);
    // the fields are bent before they are read: no cell is a disc, no roll a straight line
    vec2 bend = vec2(NzPerlinFbm(vec3(uv * 24.0, 11.3), 24, 3), NzPerlinFbm(vec3(uv * 24.0, 17.7), 24, 3)) - 0.5;
    vec2 p = uv + 1.0 + bend * 0.022;
    float masses = NzPerlinFbm(vec3(uv * 9.0, 0.37), 9, 4) - 0.5;
    // the streets: bands along the wind (CLOUD_WIND_DIR runs at about (-5, -12)), 13 to the map
    float street = sin(2.0 * SKY_PI * (dot(uv, vec2(12.0, -5.0)) + bend.x * 1.6));

    // heaps, in map units / 40: large, middling and small cells, a rim's distance for all three
    float heap = max(max(2.0 * Cells(p * 20.0, 20, vec2(0.12, 0.72), 3), Cells(p * 40.0, 40, vec2(0.1, 0.7), 5)),
                     0.5 * Cells(p * 80.0, 80, vec2(0.05, 0.6), 7) - 0.03);
    heap = max(heap, -0.8) + masses * 0.5 + street * 0.12;

    // layers: rolls at right angles to the wind, 24 to the map, where the broad masses let them; cells between
    float roll = 0.5 + 0.5 * sin(2.0 * SKY_PI * (dot(uv, vec2(9.0, 22.0)) + bend.y * 3.0 + bend.x * 1.5));
    float cell = 1.0 - NzWorley(vec3(p * 32.0, 0.61), 32);
    float broad = NzPerlinFbm(vec3(uv * 20.0, 5.3), 20, 5);
    float layer = broad * 1.1 + 0.16 * roll * smoothstep(0.4, 0.6, broad + masses * 0.3) + 0.22 * cell;

    float kind = NzPerlinFbm(vec3(uv * 6.0, 1.9), 6, 3);
    float tower = Cells(p * 7.0, 7, vec2(0.2, 0.62), 9) + 0.16 * masses;
    imageStore(skyWeather, px, vec4(Equalise(heap, Q_HEAP), Equalise(layer, Q_LAYER), Equalise(kind, Q_KIND),
                                    Equalise(tower, Q_TOWER)));
}
