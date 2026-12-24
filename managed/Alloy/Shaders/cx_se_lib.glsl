//=============================================================================
//
// cx_se_lib.glsl
//
// The core of the CX sky engine (cx_skyengine and its passes): the atmosphere, the weather, the two lights, the
// day and night bands, and the small numeric helpers every pass shares. Every value it reads is the CxSky block's
// (cx_se_block.glsl): the blended profile and the state the engine resolves each frame. Where the sun, Selune and
// the stars stand comes in as directions and a rotation; no shader here keeps any astronomy of its own.
//
// Units: kilometres for the atmosphere and the clouds; the world is metres,
// +X east, +Y north, +Z up. Radiance is RELATIVE: a sun of illuminance 1.
// The exposure (SkyExposure) takes it to the display-referred linear values
// the host presents a sky pixel at (no tonemap, no auto-exposure).
//
// Model: Hillaire 2020, "A Scalable and Production Ready Sky and Atmosphere
// Rendering Technique" -- a transmittance LUT, a multiple-scattering LUT and a
// sky-view LUT, each a compute pass (cx_se_trans, cx_se_multi, cx_se_view).
//=============================================================================

#ifndef CX_SE_LIB
#define CX_SE_LIB

// The CxSky block's binding point: UboSlots.Sky, which the self-check holds this literal to.
#define CX_SKY_BINDING 7
#include "cx_se_block.glsl"

// The host's frame, set by name on every program that declares it (docs/shader-overrides.md, "The frame"): the
// dome and every pass read the camera the player looks through.
uniform int cxFrame;            // the frame counter, one per presented frame
uniform int cxMain;             // 1 drawn into the main view, 0 into a probe face or a reflection
uniform int cxFresh;            // 1 when this sky's history is garbage: its images just made, or after a gap
uniform mat4 cxInvVp;           // the main view's unjittered inverse view-projection: clip -> world
uniform mat4 cxPrevVp;          // ...and its view-projection one frame ago
uniform vec3 cxEye;             // the main view's eye, world space
uniform ivec2 cxView;           // the main view's render size, pixels

const float SUNM_PI = 3.14159265;
const float SKY_PI = SUNM_PI;
const float SKY_TAU = 2.0 * SUNM_PI;

// The planet and its air (SKY_RG .. SKY_GROUND_ALBEDO, km and per km), the lights (the sun is the unit, and
// the only light on the AIR; Selune's, SKY_MOON_ILLUM, reaches only the clouds) and the exposure are the sky
// profile's, blended into the CxSky block.

// ---- Small helpers ----------------------------------------------------------
float SkySat(float x) { return clamp(x, 0.0, 1.0); }
vec3  SkySat(vec3 x)  { return clamp(x, 0.0, 1.0); }
float SkyRemap(float x, float a, float b, float c, float d) { return c + (x - a) / (b - a) * (d - c); }
float SkyLuma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

/// PCG3D: 32 random bits per lane, a full-avalanche hash (no sin() precision games).
uvec3 SkyPcg3(uvec3 v)
{
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return v;
}
vec3 SkyHash3(ivec3 c) { return vec3(SkyPcg3(uvec3(c + 32768))) * (1.0 / 4294967295.0); }

/// Interleaved gradient noise: a cheap, well-spread per-pixel offset for a march start.
float SkyIgn(vec2 px) { return fract(52.9829189 * fract(dot(px, vec2(0.06711056, 0.00583715)))); }

float SkyRayleighPhase(float c) { return 3.0 / (16.0 * SKY_PI) * (1.0 + c * c); }
/// Cornette-Shanks, the Mie lobe Hillaire uses.
float SkyMiePhase(float c, float g)
{
    float g2 = g * g;
    return 3.0 / (8.0 * SKY_PI) * (1.0 - g2) * (1.0 + c * c)
         / ((2.0 + g2) * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}
float SkyHg(float c, float g)
{
    float g2 = g * g;
    return (1.0 - g2) / (4.0 * SKY_PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// ---- The weather -------------------------------------------------------------
/// Sky cover now, 0 cloudless .. 1 overcast.
float SkyCover() { return clamp(SKY_COVER, 0.0, 1.0); }
/// Storminess now: cover says how much cloud, storm how dark and wet it is.
float SkyStorm() { return clamp(SKY_STORM, 0.0, 1.0); }
/// The mean-normalized day-fog tint for the clouds; (0,0,0) -> neutral.
vec3 SkyCloudTint()
{
    vec3 t = SKY_CLOUD_TINT;
    return (t.x + t.y + t.z) > 0.0 ? t : vec3(1.0);
}
/// Haze grows with weather: wet, stormy air carries more aerosol, so the horizon
/// whitens and greys exactly when the clouds close in.
float SkyMieScale()
{
    float c = SkyCover(), s = SkyStorm();
    return 1.0 + SKY_HAZE_WEATHER.x * c * c + SKY_HAZE_WEATHER.y * s;
}

// ---- The two lights -----------------------------------------------------------
/// Whether the sun has a direction: a direction is a unit vector, so a zero one never reads as one. A sky with no
/// sun is a clear day sky, its sun standing overhead with no disc, flare or rays drawn.
bool SkySunSent() { return dot(SKY_SUN_DIR, SKY_SUN_DIR) >= 0.25; }
/// The sun's direction this frame (x east, y north, z up); overhead when it has none.
vec3 SkySunDir() { return SkySunSent() ? normalize(SKY_SUN_DIR) : vec3(0.0, 0.0, 1.0); }
/// Selune's direction this frame; straight down when she has none.
vec3 SkyMoonDir()
{
    vec3 m = SKY_MOON_DIR;
    return dot(m, m) < 0.25 ? vec3(0.0, 0.0, -1.0) : normalize(m);
}
/// Is Selune in the sky at all? A negative phase hides her: the moon disc, its glow, the Tears and the eclipse
/// term all gate on this; the sun and the star field keep running.
bool MoonVisible() { return SKY_MOON_PHASE >= 0.0; }
float SkyMoonPhase() { return fract(SKY_MOON_PHASE); }
/// Where the light on Selune's face comes from (SKY_MOON_LIT): the sun itself for a moon the server placed with her
/// phase, else turned about her so her face shows her phase wherever she stands. Eclipses still go by the sun.
vec3 SkyMoonLitDir()
{
    vec3 l = SKY_MOON_LIT;
    return dot(l, l) < 0.25 ? SkySunDir() : normalize(l);
}
/// Whole-disc illuminated fraction: 0 at new, 1 at full.
float SkyMoonLit() { return 0.5 * (1.0 - cos(SKY_TAU * SkyMoonPhase())); }

// ---- More suns, more Selunes (SUN2 .. SUN4, MOON2 .. MOON4) ---------------------------------------------------------
// Each keeps its distance from the first as the sky turns. An extra sun is a sun in all but the eclipses: it lights the
// air (cx_se_view) and the clouds (CloudMarchFar), keeps the day, and flares (cx_se_lens). The world's own light and
// the clouds' shadows on it stay the first sun's.
const int SUN_MORE = 3;
const int MOON_MORE = 3;

/// The direction `apart.x` degrees behind `d` on the path the sky's turn takes it, then `apart.y` degrees nearer the
/// pole it turns about.
vec3 SkyApart(vec3 d, vec2 apart)
{
    vec3 pole = normalize(SKY_STAR_AXIS);
    vec2 a = radians(apart);
    d = d * cos(a.x) + cross(pole, d) * sin(a.x) + pole * dot(pole, d) * (1.0 - cos(a.x));
    vec3 to = pole - d * dot(pole, d);
    float l = length(to);
    return l > 1e-4 ? d * cos(a.y) + to * (sin(a.y) / l) : d;
}

float SunMoreGain(int i) { return i == 0 ? SUN2 : i == 1 ? SUN3 : SUN4; }
bool SunMoreAny() { return SUN2 + SUN3 + SUN4 > 0.0; }
float SunMoreRadius(int i) { return radians(0.5 * (i == 0 ? SUN2_SIZE : i == 1 ? SUN3_SIZE : SUN4_SIZE)); }
vec3 SunMoreDir(int i) { return SkyApart(SkySunDir(), i == 0 ? SUN2_APART : i == 1 ? SUN3_APART : SUN4_APART); }
/// Its illuminance on the air, the first sun's being the unit: its colour at full, times its amount.
vec3 SunMoreIllum(int i)
{
    vec3 c = ApplyColorSpace(i == 0 ? SUN2_COL : i == 1 ? SUN3_COL : SUN4_COL);
    return c * (SunMoreGain(i) / max(max(c.r, max(c.g, c.b)), 1e-3));
}

/// How high the day's light stands, a sine: the highest sun's, a dim one counting for less than its height.
float SkySunElev()
{
    float e = SkySunDir().z;
    if (SunMoreAny())
        for (int i = 0; i < SUN_MORE; i++)
            if (SunMoreGain(i) > 0.0)
                e = max(e, SunMoreDir(i).z - 0.35 * (1.0 - SkySat(2.5 * SkyLuma(SunMoreIllum(i)))));
    return e;
}

/// 0 = full night, 1 = full day. The single day/night authority for the sky.
float SkyDayness() { return smoothstep(SKY_NIGHT_ELEV, SKY_DAY_ELEV, SkySunElev()); }

/// 1 when the sun sits on the horizon, falling off either side: how much of the
/// warm dawn/dusk horizon palette to mix in. Peaks at true sunrise/sunset, not
/// at an integer clock hour.
float SkyTwilight() { return 1.0 - smoothstep(0.0, SKY_TWILIGHT_HALF, abs(SkySunElev())); }

/// 0 = no night bodies (sun up or just set), 1 = stars, Tears and the moon's night look
/// at full. Same elevation source as SkyDayness, deliberately later band.
float SkyStarNight() { return 1.0 - smoothstep(SKY_NIGHT_ELEV, SKY_STARS_ELEV, SkySunElev()); }

// Orthonormal frame around the moon direction. cross(up, moonDir) collapses
// near zenith, so fall back to an east reference axis up there.
void MoonBasis(vec3 moonDir, out vec3 right, out vec3 up)
{
    vec3 axisRef = abs(moonDir.z) > 0.97 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 0.0, 1.0);
    right = normalize(cross(axisRef, moonDir));
    up    = cross(moonDir, right);
}

/// The share of the sun's disc the moon's covers when their centres are `sep` rad apart: the two
/// discs' exact overlap, which dims the glare and the air in an eclipse (an annular one at most).
float SkyDiscOverlap(float sep)
{
    float R = SUN_ANG_RADIUS, r = MOON_ANG_RADIUS;
    if (sep >= R + r)
        return 0.0;
    if (sep <= R - r)
        return (r * r) / (R * R);
    float a = r * r * acos(clamp((sep * sep + r * r - R * R) / (2.0 * sep * r), -1.0, 1.0));
    float b = R * R * acos(clamp((sep * sep + R * R - r * r) / (2.0 * sep * R), -1.0, 1.0));
    float c = 0.5 * sqrt(max((-sep + r + R) * (sep + r - R) * (sep - r + R) * (sep + r + R), 0.0));
    return (a + b - c) / (SUNM_PI * R * R);
}

/// How far a point of Selune's face lies from the axis of Toril's shadow, rad: `p` is the point in disc
/// radii on MoonBasis' `right` and `up`, laid on a true-sized Selune, so a partial eclipse's edge sweeps
/// across her face. Far from opposition, 1.
float SkyLunarShadowDistance(vec2 p, vec3 sunDir, vec3 moonDir, vec3 right, vec3 up)
{
    vec2 axis = vec2(dot(-sunDir, right), dot(-sunDir, up));
    return dot(-sunDir, moonDir) > 0.99 ? length(p * SKY_MOON_TRUE_RAD - axis) : 1.0;
}

/// The penumbra's dimming at that distance: 0 outside it .. 1 at the umbra's edge.
float SkyLunarPenumbra(float anti) { return smoothstep(SKY_PENUMBRA_RAD, SKY_UMBRA_RAD, anti); }

/// Inside the umbra: 1, with a thin soft edge.
float SkyLunarUmbra(float anti)
{
    return 1.0 - smoothstep(SKY_UMBRA_RAD - ECLIPSE_UMBRA_SOFT, SKY_UMBRA_RAD + ECLIPSE_UMBRA_SOFT, anti);
}

// What of the disc the dome shows, for the flare (cx_se_lens): an 8 x 8 grid over it, each cell stamped by the
// pixel that holds its centre with what that pixel lets through and the frame it was drawn on (skySunSeen). One grid for
// each sun, the first's on top.
const int SUN_SEEN_GRID = 8;

/// Two unit axes square to the sun's direction: the disc's own plane.
void SunAxes(vec3 S, out vec3 side, out vec3 up)
{
    side = normalize(cross(S, abs(S.z) < 0.99 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    up = cross(side, S);
}

/// A grid cell's centre on the disc, in disc radii: |c| <= 1 is on it.
vec2 SunSeenCell(ivec2 ij) { return (vec2(ij) + 0.5) / float(SUN_SEEN_GRID) * 2.0 - 1.0; }

/// ...and its direction.
vec3 SunSeenDir(vec3 S, float R, vec3 side, vec3 up, vec2 c)
{
    return normalize(S + (side * c.x + up * c.y) * tan(R));
}

/// Whether the eclipse feature draws Selune's own crossing (ECLIPSE_BODY 1): her true place says what is covered.
bool SkyEclipseSelune() { return ECLIPSE > 0.0 && ECLIPSE_BODY > 0.5 && MoonVisible(); }

/// How much of Selune's own crossing the plain sky still draws: all of it, less what the eclipse feature has taken over.
float SkyEclipsePlain() { return SkyEclipseSelune() ? 1.0 - SkySat(ECLIPSE) : 1.0; }

/// The share of the sun's disc Selune covers right now (the discs' exact overlap): an eclipse dims
/// the whole sky by it, not just the disc.
float SkyEclipse()
{
    float plain = SkyEclipsePlain();
    if (!MoonVisible() || plain <= 0.0)
        return 0.0;
    return plain * SkyDiscOverlap(acos(clamp(dot(SkySunDir(), SkyMoonDir()), -1.0, 1.0)));
}

// ---- The eclipse feature (ECLIPSE_*) --------------------------------------------------------------------------------
// A dark disc slides over the sun from its lower right as ECLIPSE rises and sits centred on it at 1 -- or, with
// ECLIPSE_BODY 1, stands wherever Selune does, and ECLIPSE says how strongly the rest comes out. It is ECLIPSE_SIZE of
// the sun across, a little larger unless a look says otherwise, so a total eclipse hides all of it. The sky's light falls with the share it covers: the sun's
// irradiance -- what lights the air (cx_se_view), the clouds and the ambient light (cx_se_const) -- loses up to
// ECLIPSE_DIM_STOPS stops and most of its colour, so the clouds, the fog and the dome all follow from that one place.
const float ECLIPSE_DIM_STOPS = 6.0;    // stops the sky's light loses at ECLIPSE_DIM 1, at totality
const float ECLIPSE_GREY = 0.85;        // the share of its colour it loses then

/// The share of a disc of radius R that one of radius r covers when their centres are `sep` apart: either may be the
/// larger.
float SkyDiscCover(float sep, float R, float r)
{
    if (sep >= R + r)
        return 0.0;
    if (sep <= abs(R - r))
        return min(r * r / (R * R), 1.0);
    float a = r * r * acos(clamp((sep * sep + r * r - R * R) / (2.0 * sep * r), -1.0, 1.0));
    float b = R * R * acos(clamp((sep * sep + R * R - r * r) / (2.0 * sep * R), -1.0, 1.0));
    float c = 0.5 * sqrt(max((-sep + r + R) * (sep + r - R) * (sep - r + R) * (sep + r + R), 0.0));
    return clamp((a + b - c) / (SUNM_PI * R * R), 0.0, 1.0);
}

/// Where the dark disc's centre sits from the sun's on SunAxes, in sun radii: touching at ECLIPSE 0 and centred at 1,
/// or where Selune herself stands (far off when she is nowhere near).
vec2 SkyEclipseAt()
{
    if (ECLIPSE_BODY < 0.5)
        return vec2(0.8, -0.6) * ((1.0 - SkySat(ECLIPSE)) * (1.0 + ECLIPSE_SIZE));
    vec3 S = SkySunDir(), M = SkyMoonDir(), side, up;
    float c = dot(S, M);
    if (!MoonVisible() || c < 0.5)
        return vec2(99.0);
    SunAxes(S, side, up);
    return vec2(dot(M, side), dot(M, up)) / (c * tan(SUN_ANG_RADIUS));
}

/// The share of the sun's disc the dark disc covers.
float SkySunCover()
{
    if (ECLIPSE <= 0.0)
        return 0.0;
    float cover = SkyDiscCover(length(SkyEclipseAt()), 1.0, ECLIPSE_SIZE);
    return ECLIPSE_BODY < 0.5 ? cover : cover * SkySat(ECLIPSE);
}

/// How dark the eclipse makes the sky, 0..1 of ECLIPSE_DIM_STOPS: the stops the covered share takes from the light, as a
/// real one does (half the sun covered takes one stop, all but a thirty-second five), scaled by ECLIPSE_DIM.
float SkyEclipseDark()
{
    float stops = min(-log2(max(1.0 - SkySunCover(), 1e-6)), ECLIPSE_DIM_STOPS);
    return SkySat(ECLIPSE_DIM) * stops / ECLIPSE_DIM_STOPS;
}

/// Light `c` greyed by the eclipse (SkyEclipseDark): the sky-view LUT's air, whose blue the sun's grey light alone
/// would keep.
vec3 SkyEclipseGrey(vec3 c) { return mix(c, vec3(SkyLuma(c)), ECLIPSE_GREY * SkyEclipseDark()); }

/// The sun's light `c` dimmed and greyed by the eclipse. Nothing at ECLIPSE 0.
vec3 SkyEclipseGrade(vec3 c)
{
    float k = SkyEclipseDark();
    if (k <= 0.0)
        return c;
    return SkyEclipseGrey(c) * exp2(-ECLIPSE_DIM_STOPS * k);
}

/// How far an eclipse brings out the night's art (stars, the gas, the curtains) by day: the share of the light it
/// puts out, eased.
float SkyEclipseNight() { return smoothstep(0.25, 0.9, SkyEclipseDark()); }

/// The sun's illuminance on the air: its colour, less what Selune covers in an eclipse, graded by the eclipse feature.
vec3 SkySunIllum()
{
    vec3 e = SKY_SUN_COLOR * (1.0 - SkyEclipse());
    return ECLIPSE > 0.0 ? SkyEclipseGrade(e) : e;
}
/// Selune's: a full moon is ~4x brighter than a quarter (the opposition surge), a new one is nothing,
/// and inside Toril's shadow -- a lunar eclipse -- almost nothing reaches the air but a copper glow.
vec3 SkyMoonIllum()
{
    if (!MoonVisible())
        return vec3(0.0);
    float lit = SkyMoonLit();
    float anti = acos(clamp(dot(SkyMoonDir(), -SkySunDir()), -1.0, 1.0));
    float shadow = smoothstep(SKY_UMBRA_RAD - SKY_MOON_TRUE_RAD, SKY_PENUMBRA_RAD + SKY_MOON_TRUE_RAD, anti);
    vec3 col = mix(ECLIPSE_MOONLIGHT_HDR, SKY_MOON_COLOR, shadow);
    return col * SKY_MOON_ILLUM * lit * lit;
}

/// How closed the deck is: 0 open sky .. 1 a deck with no gaps.
float SkyDeckClosed() { return smoothstep(UNDER_DECK_CLOSE_HDR, 1.0, SkyCover()); }

/// The clear-air radiance as it is UNDER the deck: a closed deck shades the air below it to the
/// grey the cloud lets through -- darker the wetter it is -- so the horizon under rain is not the
/// bright blue haze of a sunny day.
vec3 SkyUnderDeck(vec3 air)
{
    float closed = SkyDeckClosed();
    float shade = mix(1.0, mix(UNDER_DECK_HDR.x, UNDER_DECK_HDR.y, smoothstep(UNDER_DECK_HDR.z, UNDER_DECK_HDR.w, SkyStorm())),
                      closed);
    return mix(air, vec3(SkyLuma(air)), UNDER_DECK_GREY_HDR * closed) * shade;
}

/// What the air under the clouds takes from their own light (CLOUD_GLOW, CLOUD_UNDERLIGHT), display-linear, looking
/// up at elevation sine `up`: CLOUD_LIT_AIR.x of it times the cover at the horizon, where a look crosses the most
/// air under the deck, fading over CLOUD_LIT_AIR.y toward the zenith -- and from their veins (VEINS) by VEINS_AIR
/// the same way. Nothing with all three off.
vec3 SkyLitAir(float up)
{
    vec3 l = ApplyColorSpace(CLOUD_GLOW_COL) * CLOUD_GLOW + ApplyColorSpace(CLOUD_UNDERLIGHT_COL) * CLOUD_UNDERLIGHT;
    vec3 air = l * (CLOUD_LIT_AIR.x * SkyCover() * exp(-max(up, 0.0) / max(CLOUD_LIT_AIR.y, 1e-3)));
    if (VEINS > 0.0)
        air += ApplyColorSpace(VEINS_COL) * (VEINS * VEINS_AIR.x * SkyCover() * exp(-max(up, 0.0) / max(VEINS_AIR.y, 1e-3)));
    return air;
}

/// How far the night's art -- the stars, the nebula, the aurora -- shows: `night` (SkyStarNight), raised by a feature's
/// `day` survival (NEBULA_DAY, AURORA_DAY) and by an eclipse's darkness.
float SkyArtShow(float night, float day)
{
    float n = ECLIPSE > 0.0 ? max(night, SkyEclipseNight()) : night;
    return mix(n, 1.0, SkySat(day));
}

const float AURORA_AIR = 0.012;     // the share of the curtains' light the air low in the sky takes, all round

/// What the air low in the sky takes from the aurora (AURORA), display-linear, looking up at elevation sine `up`: their
/// lower colour, by the share of the compass they fill, fading toward the zenith -- in the dome and in the fog, as
/// SkyLitAir. Nothing at AURORA 0.
vec3 SkyAuroraAir(float up, float night)
{
    if (AURORA <= 0.0)
        return vec3(0.0);
    float share = AURORA_TOWARD.y >= 179.5 ? 1.0 : SkySat(AURORA_TOWARD.y / 180.0);
    vec3 c = mix(ApplyColorSpace(AURORA_COL), ApplyColorSpace(AURORA_COL2), 0.25);
    return c * (AURORA * AURORA_AIR * share * SkyArtShow(night, AURORA_DAY) * exp(-max(up, 0.0) / 0.25));
}

/// How far a bright Selune washes the faint night out (MOON_WASH): with her full and well up, all of it.
float SkyMoonWash()
{
    if (MOON_WASH <= 0.0 || !MoonVisible())
        return 0.0;
    float lit = SkyMoonLit();
    return SkySat(MOON_WASH) * lit * lit * smoothstep(-0.03, 0.35, SkyMoonDir().z);
}

// ---- Things placed by hand (the planets, the great nebulae) ---------------------------------------------------------
/// The direction at compass bearing `at.x` and height `at.y`, degrees.
vec3 SkyPlace(vec2 at)
{
    vec2 a = radians(at);
    return vec3(sin(a.x) * cos(a.y), cos(a.x) * cos(a.y), sin(a.y));
}

/// `dir` where a thing that turns with the stars is placed: the sky as it stands at midnight on the engine's own
/// clock. A thing placed at P shows where this is P, so P is where it stands at midnight.
vec3 SkyAtMidnight(vec3 dir)
{
    vec3 pole = normalize(SKY_STAR_AXIS);
    float a = SKY_STAR_ANGLE - SKY_PI;
    return dir * cos(a) + cross(pole, dir) * sin(a) + pole * dot(pole, dir) * (1.0 - cos(a));
}

/// Two axes square to unit `c`, rolled clockwise by `roll` degrees as seen from inside the sky: `right` to the
/// viewer's right, `up` toward `top`.
void SkyFaceTo(vec3 c, vec3 top, float roll, out vec3 right, out vec3 up)
{
    vec3 r = normalize(cross(c, abs(dot(c, top)) < 0.995 ? top : abs(c.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
    vec3 u = cross(r, c);
    float cs = cos(radians(roll)), sn = sin(radians(roll));
    right = r * cs - u * sn;
    up = u * cs + r * sn;
}

/// The same with `up` toward the zenith.
void SkyFace(vec3 c, float roll, out vec3 right, out vec3 up) { SkyFaceTo(c, vec3(0.0, 0.0, 1.0), roll, right, up); }

/// The direction through `uv` of the main view: what a texel of an image that covers the view shows.
vec3 SkyPassDir(vec2 uv)
{
    vec4 w = cxInvVp * vec4(uv * 2.0 - 1.0, 1.0, 1.0);
    return normalize(w.xyz / w.w - cxEye);
}

/// What every per-pixel term of the dome reads: where it looks, a pixel's angular size there, the
/// exposure, and the engine's clock, SKY_TIME (cosmetic only: twinkle, glitter, shimmer).
struct SkyPixel
{
    vec3 dir;       // the view direction, world
    float pix;      // rad
    float K;        // relative radiance -> display-linear (SkyExposure)
    float time;     // seconds
};

/// Cycles of a clock running at `rate` a second by `time` (s), the rate rounded so a whole number of cycles fits in a
/// day: where SKY_TIME wraps at midnight the clock reads what it did a day before, so an animation driven by it never
/// jumps. A rate under half a cycle a day stops it.
float SkyLoopCycles(float time, float rate)
{
    return time * (floor(abs(rate) * 86400.0 + 0.5) * sign(rate) / 86400.0);
}

/// How many cycles of that clock make a day.
float SkyLoopTicks(float rate) { return floor(abs(rate) * 86400.0 + 0.5); }

/// Relative radiance -> display-linear, from the sun's elevation (see SKY_EXPOSURE_*).
float SkyExposure()
{
    float e = SkySunElev(), more = 0.0;
    // the eye narrows for the extra suns that are up
    if (SunMoreAny())
        for (int i = 0; i < SUN_MORE; i++)
            more += SunMoreGain(i) > 0.0 ? SkyLuma(SunMoreIllum(i)) * smoothstep(-0.05, 0.25, SunMoreDir(i).z) : 0.0;
    return SKY_EXPOSURE_DAY / (1.0 + 0.55 * more) * exp2(SKY_EXPOSURE_TWILIGHT_STOPS * smoothstep(SKY_EXPOSURE_TWILIGHT_BAND.x,
                                                                               SKY_EXPOSURE_TWILIGHT_BAND.y, e));
}

// ---- Geometry ----------------------------------------------------------------
/// Distance along a unit ray starting at radius r with cos(zenith) mu to the sphere of radius R:
/// the exit when inside it, the entry when outside; -1 for a miss.
float SkyRaySphere(float r, float mu, float R)
{
    float disc = r * r * (mu * mu - 1.0) + R * R;
    if (disc < 0.0)
        return -1.0;
    float s = sqrt(disc);
    float t = (r <= R) ? -r * mu + s : -r * mu - s;
    return t;
}
bool SkyHitsGround(float r, float mu)
{
    return mu < 0.0 && r * r * (mu * mu - 1.0) + SKY_RG * SKY_RG >= 0.0;
}
/// How much of a light at cos(zenith) muL a point at radius r still sees over the planet's limb:
/// soft across the (large) disc, so the earth's shadow sweeps the sky instead of switching.
float SkyLimbVisible(float r, float muL)
{
    float muH = -sqrt(max(1.0 - (SKY_RG * SKY_RG) / (r * r), 0.0));
    return smoothstep(muH - SUN_ANG_RADIUS, muH + SUN_ANG_RADIUS, muL);
}

// ---- The air ------------------------------------------------------------------
struct SkyMedium
{
    vec3 scatR;
    float scatM;
    vec3 ext;
};
SkyMedium SkyMediumAt(float h, float mie)
{
    SkyMedium m;
    float dr = exp(-max(h, 0.0) / SKY_RAY_H);
    float dm = exp(-max(h, 0.0) / SKY_MIE_H) * mie;
    float doz = max(0.0, 1.0 - abs(h - SKY_OZONE_KM.x) / SKY_OZONE_KM.y);
    m.scatR = SKY_RAY_SCAT * dr;
    m.scatM = SKY_MIE_SCAT * dm;
    m.ext = m.scatR + SKY_MIE_EXT * dm + SKY_OZONE_ABS * doz;
    return m;
}

// The transmittance LUT's parameterisation (Bruneton 2017): u = where the ray
// leaves the atmosphere between its shortest and longest exits, v = height.
/// The distance to the top of the air along the horizon from the ground: the table's height axis, from the
/// profile's radii, so a planet of another size keeps its top row on the top of its air.
float SkyH() { return sqrt(max(SKY_RT * SKY_RT - SKY_RG * SKY_RG, 0.0)); }
vec2 SkyTransUv(float r, float mu)
{
    float rho = sqrt(max(r * r - SKY_RG * SKY_RG, 0.0));
    float d = max(0.0, SkyRaySphere(r, mu, SKY_RT));
    float dmin = SKY_RT - r, dmax = rho + SkyH();
    return vec2((d - dmin) / max(dmax - dmin, 1e-4), rho / SkyH());
}
void SkyTransRMu(vec2 uv, out float r, out float mu)
{
    float rho = SkyH() * uv.y;
    r = sqrt(rho * rho + SKY_RG * SKY_RG);
    float dmin = SKY_RT - r, dmax = rho + SkyH();
    float d = dmin + uv.x * (dmax - dmin);
    mu = d <= 0.0 ? 1.0 : clamp((SkyH() * SkyH() - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
}

// The sky-view LUT's parameterisation: u = compass azimuth, v = elevation, with
// half the texels packed into the 20 degrees either side of the horizon where
// the sky changes fastest.
vec2 SkyViewUv(vec3 dir)
{
    float el = asin(clamp(dir.z, -1.0, 1.0));
    float v = 0.5 + 0.5 * sign(el) * sqrt(abs(el) / (0.5 * SKY_PI));
    float u = atan(dir.x, dir.y) / (2.0 * SKY_PI) + 0.5;
    return vec2(u, v);
}
vec3 SkyViewDir(vec2 uv)
{
    float l = (uv.y - 0.5) * 2.0;
    float el = sign(l) * l * l * 0.5 * SKY_PI;
    float az = (uv.x - 0.5) * 2.0 * SKY_PI;
    return vec3(sin(az) * cos(el), cos(az) * cos(el), sin(el));
}

/// A LUT texel's coordinate from its index (edge texels sit exactly on 0 and 1), and back.
vec2 SkyLutUv(ivec2 px, ivec2 size) { return vec2(px) / vec2(size - 1); }
vec2 SkyLutTex(vec2 uv, ivec2 size) { return (clamp(uv, 0.0, 1.0) * vec2(size - 1) + 0.5) / vec2(size); }

// The cloud panorama's parameterisation: u = compass azimuth, v = elevation from
// SKY_PANO_LOW (just under the horizon, for the silhouette's gaps) to the zenith.
vec3 SkyPanoDir(vec2 uv)
{
    float el = mix(SKY_PANO_LOW, 0.5 * SKY_PI, uv.y * uv.y);
    float az = (uv.x - 0.5) * 2.0 * SKY_PI;
    return vec3(sin(az) * cos(el), cos(az) * cos(el), sin(el));
}
vec2 SkyPanoUv(vec3 dir)
{
    float el = asin(clamp(dir.z, -1.0, 1.0));
    float v = sqrt(clamp((el - SKY_PANO_LOW) / (0.5 * SKY_PI - SKY_PANO_LOW), 0.0, 1.0));
    return vec2(atan(dir.x, dir.y) / (2.0 * SKY_PI) + 0.5, v);
}

/// The viewer's radius from the planet's centre.
float SkyEyeR() { return SKY_RG + SKY_EYE_KM; }

#endif // CX_SE_LIB
