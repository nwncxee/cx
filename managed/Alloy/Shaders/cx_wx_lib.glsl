// The lit stage's weather reads, composed after AlloyLights.SunShadowLib (they sample
// the sun array's cover layer). Exposure is a four-tap PCF like a cascade's; the hollow test is eight
// compares against this point's own depth minus a step -- a neighbour standing higher fails it.
#include "cx_wx_impact.glsl"
#include "cx_wx_map.glsl"
#include "cx_wx_edge.glsl"
#include "cx_wx_look.glsl"
#include "cx_wx_snow.glsl"
// ---- #617/#618/#619: weather on surfaces --------------------------------------------------------
uniform vec4 uWeather;         // x wetness, y snow, z puddle fill (all 0..1), w = /weather viz
// A frame with no rain, no snow or neither draws with a text cut for it (cx_core::alloy::shader::surfaces). The parts it is cut
// of are zero in such a frame, so they read as the zero they are and the compiler drops all they gate.
#if defined(CX_NO_RAIN) && defined(CX_NO_SNOW)
#define uWeather vec4(0.0)
#elif defined(CX_NO_SNOW)
#define uWeather vec4(uWeather.x, 0.0, uWeather.z, 0.0)
#elif defined(CX_NO_RAIN)
#define uWeather vec4(0.0, uWeather.y, 0.0, 0.0)
#endif
uniform vec4 uWeatherLook;     // x wet darkening, y snow albedo, z puddle edge, w the film alpha at its glossiest
// uCoverVp / uCoverLayer are declared by cx_wx_edge above: the shelter test owns them now, and the reads
// below share them.
uniform vec4 uSnowLook;        // x sparkle, y mound relief, z drift against walls, w = cos(steepest slope snow holds to)
uniform vec4 uSnowLight;       // x scatter wrap, y sky in the shade, z drift width in cover uv, w ground variation
uniform vec4 uSnowPom;         // x relief height in metres (0 = off), y march steps, z = 1 when tileset parts take no cover, w = the prints' fill clock (cx_wx_track)
// R5, the realism terms the splice reads: x = run-off down walls and the band at their foot,
// y = the puddle shoreline's rim; zw = the footprint clock and refill rate (cx_wx_track).
uniform vec4 uWxRun;
#include "cx_wx_track.glsl"
#include "cx_wx_snowmap.glsl"
#include "cx_wx_snowhold.glsl"

/// Up-facing enough to be ground rather than a wall: past this a face takes the even wetting, under it
/// the run-off streaks.
const float CX_WX_WALL_UP = 0.85;
/// Metres of fall the streak noise spans down a wall -- a run-off streak is long and thin, so the noise
/// is slack along z and tight across the face.
const float CX_WX_STREAK_Z = 0.5;
/// The driest a streak leaves a wall, as a share of the even wetting. The bright side goes as far the
/// other way, so the streaks REDISTRIBUTE the wetness rather than removing it.
const float CX_WX_STREAK_MIN = 0.35;
/// Metres up the wall the run-off band at its foot reaches, and metres out along the face the ground's
/// own height is read from (the map texel under the wall holds the wall's top, not the floor).
const float CX_WX_FOOT_M = 0.35;
/// The shoreline rim's width, as a share of the puddle-depth knob: ground this far under the water's own
/// level, in depth terms, is soaked through without being covered.
const float CX_WX_SHORE = 0.6;
/// A film seen from afar is a mirror at grazing angles and the trace behind it is coarse, so it loses the
/// illusion: its alpha rises to this over the view depths (m) below, and the puddle reads as water with a bed.
const float CX_WX_FILM_FAR_A = 0.12;
const vec2 CX_WX_FILM_FAR_M = vec2(12.0, 40.0);
/// The share of its roughness a soaked POROUS surface keeps (a sealed one keeps 0.6): water in the pores
/// smooths dirt a little, a sealed stone a lot.
const float CX_WX_PORO_ROUGH = 0.85;

float CxWeatherExposure(vec3 worldPos, vec3 N)
{
    return CxSnowOpen(worldPos, N, 1.0, uCoverEsmP.z > 0.5 && uOit == 0);
}

float CxWeatherHollow(vec3 worldPos)
{
    if (uCoverVp[3][3] == 0.0) return 0.0;
    vec4 clip = uCoverVp * vec4(worldPos, 1.0);
    vec3 ndc = clip.xyz / clip.w;
    if (any(greaterThan(abs(ndc.xy), vec2(1.0))) || abs(ndc.z) > 1.0) return 0.0;
    vec2 uv = ndc.xy * 0.5 + 0.5;
    float ref = ndc.z * 0.5 + 0.5 - uCoverLayer.y;
    vec2 o = 4.0 / vec2(textureSize(uSunShadow, 0).xy);
    float L = uCoverLayer.x, s = 0.0;
    for (int i = 0; i < 8; i++)
    {
        float a = float(i) * 0.7853982;
        s += texture(uSunShadow, vec4(uv + vec2(cos(a), sin(a)) * o, L, ref));
    }
    return 1.0 - s * 0.125;
}

// The weather noise tile (Weather.Shelter): four value-noise fields baked once into a 32 m world tile, so the
// splice and the snow relief march read a texel where they used to hash four lattice corners per octave.
//   x the soak / puddle micro-relief (0.75 /m), y its fine octave (3.125 /m), z the snow's ground variation
//   (0.25 /m), w the snow mound field 0.3 + 0.45 n(1.6875 /m) + 0.25 n(6 /m)
// The frequencies are the old ones rounded to whole cells per tile, so the tile repeats seamlessly.
layout(binding = 24) uniform sampler2D uWxNoise;
const float CX_WX_NOISE_TILE_M = 32.0;
/// Metres per texel of the tile's base level: the LOD a footprint reads at.
const float CX_WX_NOISE_TEXEL_M = CX_WX_NOISE_TILE_M / 1024.0;

/// The mip a footprint of <c>px</c> metres reads the tile at. Explicit, because the relief march samples it
/// inside a loop that breaks per pixel, where implicit derivatives are undefined.
float CxWxNoiseLod(float px) { return max(log2(max(px, 1e-6) / CX_WX_NOISE_TEXEL_M), 0.0); }

vec4 CxWxNoise(vec2 worldXY, float lod) { return textureLod(uWxNoise, worldXY / CX_WX_NOISE_TILE_M, lod); }

// The snow relief, 0..1 of the depth knob: the tile's mound field under its ground-variation patches, plus
// the drift banked against the wall (from the shelter cache, interpolated by the caller along the ray).
float CxSnowHeight(vec4 nz, float vary, float pile)
{
    float m = nz.w * (1.0 - vary * smoothstep(0.35, 0.75, nz.z) * 0.55);
    return clamp(m * 0.72 + pile * 0.58, 0.0, 1.0);
}
