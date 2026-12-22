//=============================================================================
//
// cx_se_nebula.glsl
//
// The sky engine's nebula (NEBULA_*): luminous gas behind the stars -- a
// nebula, the Milky Way, the Astral's drifting colour. It lives in the star
// frame, so it rises and sets with the stars, and is cut from the clouds'
// own noise volume (skyShape) read along the star-frame direction: a broad
// layer warped by its own channels, a finer one for the threads, both
// smooth at any resolution (mip-mapped, read at the pixel's footprint).
//
// The gas is the broad density, its threads the finer layer's contour lines
// (NEBULA_SHAPE), its two colours mixed across them, dust lanes cut through
// it (NEBULA_DUST), and the whole gathered into a band across the sky when
// NEBULA_BAND is set. Its light is in display terms, like the stars', so it
// reads the same at any exposure; the dome adds it behind the stars, under
// the same air, cloud, sun and Selune that hide them (cx_skyengine).
//=============================================================================

#ifndef CX_SE_NEBULA
#define CX_SE_NEBULA

const float NEBULA_GAIN = 0.45;            // display brightness of the densest gas at NEBULA 1
const float NEBULA_TILE = 0.3;             // skyShape tiles a radian at NEBULA_SCALE 1: some 4 clouds a tile
const float NEBULA_DRIFT_HZ = 1.0 / 2400.0; // turns of the drift's loop a second at NEBULA_DRIFT 1

/// The gas toward one direction: its light (display rgb), the share of the stars behind its dust it hides, and how many
/// more stars it holds (a factor on their density).
struct SkyNebula
{
    vec3 light;
    float dust;
    float stars;
};

/// The gas toward star-frame direction `ds` (SkyStarFrame).
SkyNebula Nebula(vec3 ds, SkyPixel px)
{
    SkyNebula o;
    o.light = vec3(0.0);
    o.dust = 0.0;
    o.stars = 1.0;

    float f = max(NEBULA_SCALE, 0.05) * NEBULA_TILE;
    float lod = max(log2(px.pix * f * 128.0), 0.0);
    // the drift: the two layers circle through the noise on planes of their own, so the gas roils rather than slides,
    // and come round to where they began as the day does
    float ph = SKY_TAU * SkyLoopCycles(px.time, NEBULA_DRIFT * NEBULA_DRIFT_HZ);
    vec3 d1 = vec3(cos(ph), sin(ph), 0.0) * 0.35;
    vec3 d2 = vec3(0.0, cos(ph), -sin(ph)) * 0.6;

    // the band: the gas, its dust and its extra stars gather within NEBULA_BAND degrees about the band's great
    // circle, its edge wandering with the gas; its dust lanes run along it
    vec3 axis = vec3(0.0, 0.0, 1.0);
    float band = 1.0, banded = 0.0;
    if (NEBULA_BAND > 0.0 && dot(NEBULA_BAND_AXIS, NEBULA_BAND_AXIS) > 1e-6)
    {
        axis = normalize(NEBULA_BAND_AXIS);
        banded = 1.0;
    }

    vec3 p = ds * f;
    vec4 a = textureLod(skyShape, p + vec3(0.31, 0.77, 0.13) + d1, lod);
    vec3 warp = vec3(a.g - a.b, a.b - a.a, a.a - a.g);
    vec3 pw = p + warp * 0.12;
    vec4 b = textureLod(skyShape, pw * 2.3 + vec3(0.61, 0.17, 0.43) + d2, lod + 1.2);
    vec4 c = textureLod(skyShape, pw * 6.3 + vec3(0.07, 0.53, 0.89) - d1, lod + 2.7);
    // the dust's own read: across the band squeezed, so its lanes run along it
    vec3 pd = (ds + axis * (dot(ds, axis) * 3.0 * banded)) * (f * 1.6);
    vec4 dl = textureLod(skyShape, pd + warp * 0.15 + vec3(0.83, 0.29, 0.57) + d2, lod + 0.8);

    if (banded > 0.0)
    {
        float lat = asin(clamp(dot(ds, axis), -1.0, 1.0)) * (180.0 / SKY_PI);
        float hw = 0.5 * NEBULA_BAND;
        lat += (a.r - 0.5) * hw * 0.9;
        band = exp(-0.693 * (lat * lat) / (hw * hw));
    }

    float stringy = SkySat(NEBULA_SHAPE.x), contrast = SkySat(NEBULA_SHAPE.y);
    // the haze: the broad layer's clouds over the whole sky; in a band, a glow along it that the clouds mottle
    float body = 0.65 * a.r + 0.35 * b.r;
    float lo = mix(0.25, 0.45, contrast), hi = mix(0.75, 0.62, contrast);
    float clouds = smoothstep(lo, hi, body);
    float haze = mix(clouds, band * (0.3 + 0.7 * clouds) * (0.55 + 0.45 * band), banded);
    // the threads: ridges of the warped layer, thinner the stringier, broken where its second channel thins
    float ridge = 1.0 - abs(2.0 * b.r - 1.0);
    float thread = pow(SkySat(ridge), mix(3.0, 14.0, stringy)) * smoothstep(0.35, 0.75, b.g);
    // the fine mottling of star clouds, sharper the more contrast
    float mottle = mix(1.0, 0.3 + 1.4 * c.r, mix(0.45, 0.9, contrast));
    float glow = haze * mottle * (mix(1.0, 0.5, stringy) + mix(0.3, 2.4, stringy) * thread);
    glow = pow(glow, mix(0.85, 1.5, contrast));
    // the dust: dark lanes, densest where the gas is
    float lane = smoothstep(0.45, 0.7, dl.r * 0.75 + dl.g * 0.25 + 0.15 * (c.g - 0.5));
    float dust = SkySat(NEBULA_DUST) * lane * smoothstep(0.0, 0.35, haze) * mix(1.0, 0.4 + 0.6 * band, banded);
    glow *= 1.0 - 0.9 * dust;

    // the two colours across the broad layer, the threads leaning to the second
    float t = smoothstep(0.25, 0.75, a.g + 0.3 * thread);
    vec3 col = mix(ApplyColorSpace(NEBULA_COL), ApplyColorSpace(NEBULA_COL2), t);
    o.light = col * (NEBULA * NEBULA_GAIN * glow);
    o.dust = dust * 0.85;
    o.stars = 1.0 + NEBULA_STARS * haze;
    return o;
}

#endif
