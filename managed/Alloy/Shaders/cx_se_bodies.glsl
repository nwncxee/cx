//=============================================================================
//
// cx_se_bodies.glsl
//
// The sun and Selune for the sky engine (cx_skyengine).
//
// The sun is an HDR disc: limb-darkened, coloured by the air it shines through
// (the transmittance LUT -- gold low, white high), bright enough to bloom, with
// a tight aureole the sky-view LUT is too coarse to hold. An eclipse dims it,
// and with it the whole sky, by the share of the disc Selune covers.
//
// Selune's disc is a sphere lit by the real sun direction, so every phase and
// the tilt of the terminator fall out of the model. Her surface -- seas, a
// mottled highland, craters whose walls catch the light at the terminator --
// lit as regolith (Lommel-Seeliger, with the opposition surge that makes a
// full moon flat and bright), earthshine on the dark limb, and a lunar eclipse
// where the sun, Toril and Selune line up: a penumbral dimming, then the
// copper of Toril's umbra.
//=============================================================================

#ifndef CX_SE_BODIES
#define CX_SE_BODIES

#include "cx_se_luts.glsl"

// ---- The sun ----------------------------------------------------------------
/// A sun's disc, `R` rad in radius and tinted by `tint`, and its aureole toward the pixel, display-linear. `sunEye` is
/// its light at the eye. SUN_DISC_PEAK is
/// the disc's brightest channel (it blooms), SUN_AUREOLE the aureole's share of the light, scaled by `aureole` (an
/// eclipse's disc takes its share of it) and drawn in `tight` times.
vec3 SunDiscAt(SkyPixel px, vec3 S, float R, vec3 tint, vec3 sunEye, float aureole, float tight)
{
    float K = px.K, pix = px.pix;
    float c = dot(px.dir, S);
    float ang = acos(clamp(c, -1.0, 1.0));
    vec3 col = sunEye * K * SUN_AUREOLE * aureole
             * SkyMiePhase(tight == 1.0 ? c : cos(min(ang * tight, SKY_PI)), SUN_AUREOLE_G);
    if (ang < R + 2.0 * pix)
    {
        float x = min(ang / R, 1.0);
        float mu = sqrt(max(1.0 - x * x, 0.0));
        float limb = 1.0 - SUN_LIMB.x * (1.0 - mu) - SUN_LIMB.y * (1.0 - mu) * (1.0 - mu);
        float disc = 1.0 - smoothstep(R - 1.5 * pix, R + 1.5 * pix, ang);
        vec3 hue = sunEye / max(max(sunEye.r, max(sunEye.g, sunEye.b)), 1e-6);
        // brightness follows the light that gets through, but never past the peak: a channel past 1
        // would clip the low sun to yellow-white instead of the deep gold it is
        float lum = SUN_DISC_PEAK * smoothstep(0.0, SUN_DISC_RAMP, max(sunEye.r, max(sunEye.g, sunEye.b)));
        col += hue * lum * limb * disc * tint;
    }
    return col;
}

/// The first sun's.
vec3 SunDisc(SkyPixel px, vec3 S, vec3 sunEye, float aureole)
{
    return SunDiscAt(px, S, SUN_ANG_RADIUS, SUN_TINT, sunEye, aureole, 1.0);
}

/// The extra suns' discs (SUN2 .. SUN4) toward the pixel, cut off at the horizon. A small sun's glare hugs its disc.
vec3 SunsMore(SkyPixel px)
{
    vec3 col = vec3(0.0);
    for (int i = 0; i < SUN_MORE; i++)
    {
        if (SunMoreGain(i) <= 0.0)
            continue;
        vec4 eye = SkyConst(SKYC_SUN_MORE + i);
        float R = SunMoreRadius(i);
        col += SunDiscAt(px, SunMoreDir(i), R, vec3(1.0), eye.rgb, 1.0, clamp(0.07 / R, 1.0, 8.0));
    }
    return col * smoothstep(-0.012, 0.004, px.dir.z);
}

/// Smooth noise around a circle: `s` in cells, `n` cells to the turn (so it closes on itself), each cell's value
/// drawn afresh at every whole `tick` and blended across; `ticks` draws make a day (SkyLoopCycles), so the last of
/// the day blends into the first. `seed` chooses the draw. 0..1.
float SkyRingNoise(float s, float n, float tick, float ticks, uint seed)
{
    float i = floor(s), f = s - i;
    float k = floor(tick), g = smoothstep(0.0, 1.0, tick - k);
    uint a = uint(mod(i, n)), b = uint(mod(i + 1.0, n));
    uint k0 = uint(mod(k, max(ticks, 1.0))), k1 = uint(mod(k + 1.0, max(ticks, 1.0)));
    float h = 1.0 / 4294967295.0;
    float a0 = float(SkyPcg3(uvec3(a, k0, seed)).x) * h, a1 = float(SkyPcg3(uvec3(a, k1, seed)).x) * h;
    float b0 = float(SkyPcg3(uvec3(b, k0, seed)).x) * h, b1 = float(SkyPcg3(uvec3(b, k1, seed)).x) * h;
    return mix(mix(a0, a1, g), mix(b0, b1, g), smoothstep(0.0, 1.0, f));
}

// The eclipse feature (ECLIPSE_*): the dark disc over the sun (cx_se_lib's SkySunCover says where), its corona and
// the diamond ring's bead. The corona is drawn in display terms, so a total eclipse reads the same however far
// ECLIPSE_DIM darkens the sky; it grows in as the cover nears total, as a real one shows only then.
const float ECLIPSE_SHIMMER_HZ = 0.35;     // the corona's fine rays redrawn a second at ECLIPSE_SHIMMER 1
const float ECLIPSE_RING = 0.035;          // the inner ring's width, sun radii

/// The eclipse toward `px.dir` with the sun at `S`: rgb its light (the disc's colour where it covers, the corona and the
/// bead about it), a how much of what lies behind the dark disc it hides. Nothing far from the sun. `face` is the
/// sun's light at the eye before the eclipse dims it: the light fades with it as the sun sets, as SunDisc's does.
vec4 EclipseSun(SkyPixel px, vec3 S, vec3 face)
{
    float reach = max(ECLIPSE_CORONA.x, 0.0);
    float c = dot(px.dir, S);
    if (c < cos(min(SUN_ANG_RADIUS * (reach + 1.6), 1.5)))
        return vec4(0.0);
    vec3 side, up;
    SunAxes(S, side, up);
    float tr = tan(SUN_ANG_RADIUS);
    vec3 d = px.dir / max(c, 1e-3);
    vec2 p = vec2(dot(d, side), dot(d, up)) / tr;             // sun radii from its centre
    float aa = max(px.pix / tr, 1e-4);                         // a pixel, sun radii
    vec2 at = SkyEclipseAt();                                  // the dark disc's middle
    vec2 toward = dot(at, at) > 1e-6 ? normalize(at) : vec2(0.8, -0.6);
    vec2 q = p - at;
    float rq = length(q), r = length(p);
    float mask = (1.0 - smoothstep(ECLIPSE_SIZE - aa, ECLIPSE_SIZE + aa, rq))
               * (ECLIPSE_BODY < 0.5 ? 1.0 : SkySat(ECLIPSE));
    float cover = SkySunCover();
    vec3 light = ApplyColorSpace(ECLIPSE_COL) * mask;

    // the corona: a soft glow out to ECLIPSE_CORONA.x radii, its streamers each its own length, the fine rays among
    // them stirring with ECLIPSE_SHIMMER, and a thin bright ring hugging the disc's edge
    float show = smoothstep(0.82, 1.0, cover);
    if (show > 0.0 && reach > 0.0)
    {
        float e = max(r - 1.0, 0.0) / reach;                   // 0 at the sun's edge, 1 at the corona's reach
        float th = atan(p.y, p.x);
        float rag = SkySat(ECLIPSE_RAGGED);
        th += rag * 0.45 * e * sin(2.0 * th + 1.7);            // ragged streamers bend as they reach out
        float n = max(floor(ECLIPSE_STREAMERS + 0.5), 0.0);
        float rate = ECLIPSE_SHIMMER_HZ * SkySat(ECLIPSE_SHIMMER);
        float tick = SkyLoopCycles(px.time, rate), ticks = SkyLoopTicks(rate);
        float s = th / SKY_TAU + 0.5;
        float glow = exp(-7.0 * e) * (1.0 - smoothstep(0.7, 1.0, e));
        float streams = 0.0;
        if (n > 0.0)
        {
            float v = SkyRingNoise(s * n, n, 0.0, 1.0, 71u);
            // tidy: every streamer the same, a smooth star; ragged: lengths and strengths of every kind
            float star = pow(0.5 + 0.5 * cos(SKY_TAU * s * n), 2.0);
            float len = mix(0.75, 0.25 + 1.3 * v, rag);
            float lane = mix(star, v * v * (0.6 + 0.8 * star), rag);
            streams = lane * exp(-e / max(0.22 * len, 0.02)) * (1.0 - smoothstep(0.65 * len, len, e));
        }
        float fine = SkyRingNoise(s * max(6.0 * n, 48.0), max(6.0 * n, 48.0), tick, ticks, 73u);
        // the fine rays thin out where a pixel spans them
        float cells = max(6.0 * n, 48.0) * aa / (SKY_TAU * max(r, 1.0));
        fine = mix(fine, 0.5, smoothstep(0.25, 0.6, cells));
        float ring = exp(-pow(max(rq - ECLIPSE_SIZE, 0.0) / max(ECLIPSE_RING, aa), 2.0));
        float body = (0.3 * glow + 0.8 * streams) * (0.7 + 0.6 * fine) + 1.2 * ring;
        light += ApplyColorSpace(ECLIPSE_CORONA_COL) * (ECLIPSE_CORONA.y * show * body * (1.0 - mask));
    }

    // the diamond ring: a bead of the sun's own light where the last of it shows, on the far edge from the disc
    if (ECLIPSE_BEAD > 0.0)
    {
        float db = length(p + toward * 0.97);
        float bead = exp(-pow(db / max(0.08, aa), 2.0)) * 4.0 + exp(-db / 0.45) * 0.9;
        light += ApplyColorSpace(ECLIPSE_CORONA_COL) * (ECLIPSE_BEAD * bead * smoothstep(0.6, 0.95, cover));
    }
    float seen = smoothstep(0.0, SUN_DISC_RAMP, max(face.r, max(face.g, face.b)));
    return vec4(light * seen, mask);
}


// ---- Selune -------------------------------------------------------------------
// MOON_GAIN: a full moon's highlands, display-linear. MOON_EARTHSHINE: Toril's light on the unlit face when Toril
// is full. MOON_HALO: her glare per unit of Mie phase at full.

/// One octave of craters on the moon's unit sphere: (height, albedo change). Craters sit in a
/// share of Worley cells, each a bowl with a raised rim; seas carry fewer.
vec2 Craters(vec3 p, float scale, float share, float depth, uint seed)
{
    vec3 g = p * scale;
    ivec3 i = ivec3(floor(g));
    vec2 out2 = vec2(0.0);
    for (int z = -1; z <= 1; z++)
    for (int y = -1; y <= 1; y++)
    for (int x = -1; x <= 1; x++)
    {
        ivec3 c = i + ivec3(x, y, z);
        vec3 h = vec3(SkyPcg3(uvec3(c + 4096) ^ uvec3(seed))) * (1.0 / 4294967295.0);
        if (h.x > share)
            continue;
        vec3 fp = vec3(c) + 0.2 + 0.6 * vec3(SkyPcg3(uvec3(h * 65535.0))) * (1.0 / 4294967295.0);
        float rr = CRATER_RADIUS.x + CRATER_RADIUS.y * h.y;
        float d = length(g - fp) / rr;
        if (d > 2.0)
            continue;
        float hgt = d < 1.0 ? CRATER_BOWL.x + CRATER_BOWL.y * d * d
                            : CRATER_RIM.x * exp(-(d - 1.0) * (d - 1.0) / CRATER_RIM.y);
        float alb = d < 1.0 ? -CRATER_ALBEDO.x * (1.0 - d)
                            : CRATER_ALBEDO.y * exp(-(d - 1.0) * (d - 1.0) / CRATER_ALBEDO.z);
        out2 += vec2(hgt * depth * rr, alb);
    }
    return out2;
}

/// The face at a point of the moon's unit sphere (x right, y up, z toward the viewer): (albedo, height).
/// The seas carry the look -- broad, dark, connected, the way the real ones make a face -- and the
/// craters stay sparse and shallow on the highlands, so they read where light grazes them at the
/// terminator and not as a dish of bubbles across a full moon.
vec2 MoonFace(vec3 n)
{
    vec4 a = textureLod(skyShape, n * MOON_SEA_SCALES.x + vec3(0.37, 0.11, 0.73), 0.0);
    vec4 b = textureLod(skyShape, n * MOON_SEA_SCALES.y + vec3(0.13, 0.59, 0.29), 0.0);
    float sea = smoothstep(MOON_SEA_EDGE.x, MOON_SEA_EDGE.y, mix(b.r, a.r, MOON_SEA_MIX));
    float alb = mix(MOON_ALBEDO.x, MOON_ALBEDO.y, sea);
    alb *= MOON_GRAIN.x + MOON_GRAIN.y * textureLod(skyShape, n * MOON_GRAIN.z + vec3(0.7), 0.0).r;
    float share = mix(MOON_CRATER_SHARE.x, MOON_CRATER_SHARE.y, sea);
    vec2 c1 = Craters(n, MOON_CRATERS_WIDE.x, share * MOON_CRATERS_WIDE.y, MOON_CRATERS_WIDE.z, 101u);
    vec2 c2 = Craters(n, MOON_CRATERS_FINE.x, share * MOON_CRATERS_FINE.y, MOON_CRATERS_FINE.z, 211u);
    return vec2(clamp(alb + MOON_CRATER_RELIEF.x * (c1.y + c2.y), MOON_CRATER_RELIEF.y, 1.0), c1.x + c2.x);
}

/// A Selune to draw: the first, or one of MOON2 .. MOON4.
struct SkyMoonDisc
{
    vec3 dir;       // toward her
    float radius;   // rad
    vec3 light;     // the way to the light on her face
    float lit;      // the share of her disc that is lit
    vec3 tint;
    vec3 eye;       // her light at the viewer, over SKY_MOON_ILLUM: her halo's
    bool first;     // the one that eclipses the sun and enters Toril's shadow
};

/// Selune `m` toward the pixel over the background `bg` (display-linear). `S` is the sun, which eclipses her
/// and which she eclipses; her face is lit from `m.light`: for the first SKY_MOON_LIT (SkyMoonLitDir), the sun's own
/// direction when the server placed her and gave her phase, else the light her phase says. `suns` is the light of the
/// extra suns' discs there, which she hides even by day. `show` is how much of her the
/// cloud in front lets through; `day` 0 night look .. 1 the pale day disc (MOON_DAY_ALPHA);
/// `sky` the clear air there, which is in FRONT of her: her unlit face is that air with
/// only the stars behind it gone, never darker than the sky around her.
vec3 MoonAt(SkyMoonDisc m, vec3 bg, SkyPixel px, vec3 S, vec3 sky, float show, float day, vec3 suns)
{
    vec3 dir = px.dir;
    float K = px.K, pix = px.pix, R = m.radius;
    vec3 M = m.dir;
    if (M.z < -(R * MOON_SET_DEPTH))
        return bg;
    float c = dot(dir, M);
    float ang = acos(clamp(c, -1.0, 1.0));
    float litFrac = m.lit;
    // the halo: the glare close to her (only a night sky can show it) -- her phase, colour and eclipse
    // through the air (`m.eye`), at its own display-linear strength, not the night's
    // exposure: the air around her stays dark
    vec3 halo = m.eye * MOON_HALO * SkyMiePhase(c, MOON_HALO_G) * (1.0 - day) * show;
    bg += halo;
    if (ang > R + 2.0 * pix)
        return bg;

    vec3 right, up;
    MoonBasis(M, right, up);
    vec3 planar = dir - M * c;
    vec2 p = vec2(dot(planar, right), dot(planar, up)) / (m.first ? R : sin(R));
    float r2 = min(dot(p, p), 1.0);
    float muV = sqrt(max(1.0 - r2, 0.0));
    vec3 nl = vec3(p, muV);
    vec2 face = MoonFace(nl);
    // relief: the height field's slope tilts the normal, which shows where light grazes
    const float E = 0.012;
    float hx = MoonFace(normalize(nl + vec3(E, 0.0, 0.0))).y;
    float hy = MoonFace(normalize(nl + vec3(0.0, E, 0.0))).y;
    vec2 slope = vec2(hx - face.y, hy - face.y) / E;
    vec3 n = right * p.x + up * p.y - M * muV;
    vec3 nb = normalize(n - MOON_BUMP * (slope.x * right + slope.y * up));

    vec3 L = m.light;
    float mu0 = dot(nb, L);
    float ls = mu0 > 0.0 ? 2.0 * mu0 / (mu0 + max(muV, 0.05)) : 0.0;
    float phaseAng = acos(clamp(dot(L, -M), -1.0, 1.0));
    float surge = 1.0 + MOON_SURGE.x * exp(-phaseAng / MOON_SURGE.y);
    // the lunar eclipse, at the real scale: this pixel's place on a true-sized Selune against Toril's shadow
    // axis, so a partial eclipse's edge sweeps across her face. The penumbra dims, the umbra leaves only
    // the copper of every sunset at once.
    float anti = m.first ? SkyLunarShadowDistance(p, S, M, right, up) : 1.0;
    float pen = SkyLunarPenumbra(anti);
    float umbra = SkyLunarUmbra(anti);
    vec3 direct = vec3(face.x * ls * surge) * (1.0 - ECLIPSE_PENUMBRA_DIM * pen) * (1.0 - umbra);
    vec3 copper = ECLIPSE_COPPER * face.x * umbra * (ECLIPSE_COPPER_RAMP.x + ECLIPSE_COPPER_RAMP.y * anti / SKY_UMBRA_RAD);
    // earthshine: Toril's phase is the complement of hers, so it fades fast past a crescent; a little
    // bluer than sunlight, off Toril's seas
    vec3 shine = MOON_EARTHSHINE_TINT * face.x * MOON_EARTHSHINE * (1.0 - litFrac) * (1.0 - litFrac);
    // her own light crosses the air to the eye, so low she dims a little -- in grey: Selune keeps her silver
    // down to the horizon, as her Tears do. Overhead she is as authored.
    float r0 = SkyEyeR();
    vec3 ext = vec3(SkyLuma(SkyTransmittance(r0, max(M.z, 0.0))) / max(SkyLuma(SkyTransmittance(r0, 1.0)), 1e-4));
    vec3 night = Shoulder(sky) + halo
               + (shine + (direct + copper) * MOON_GAIN * MOON_LIGHT_TINT) * ext * m.tint;

    // by day: a pale disc the sky partly hides, faded near the sun's glare, dark against it in an eclipse
    float sep = acos(clamp(dot(M, S), -1.0, 1.0));
    float glareFade = smoothstep(MOON_GLARE_FADE.x, MOON_GLARE_FADE.y, sep);
    // (what the eclipse feature draws of her crossing it draws itself: here she stays the pale disc the glare hides)
    float eclipse = m.first ? SkyEclipsePlain() * (1.0 - smoothstep(0.0, 2.0 * R, sep)) : 0.0;
    vec3 dayCol = mix(sky, vec3(face.x) * m.tint * MOON_DAY_GAIN * K * ext, smoothstep(0.0, MOON_DAY_LIT, mu0));
    float dayAlpha = MOON_DAY_ALPHA * glareFade;
    dayCol = mix(dayCol, sky * MOON_ECLIPSE_DARK, eclipse);
    dayAlpha = mix(dayAlpha, 1.0, max(eclipse, SkySat(SkyLuma(suns))));

    float disc = 1.0 - smoothstep(R - 1.2 * pix, R + 1.2 * pix, ang);
    vec3 col = mix(night, dayCol, day);
    float alpha = mix(1.0, dayAlpha, day);
    return mix(bg, col, disc * alpha * show);
}

/// The first Selune.
vec3 Moon(vec3 bg, SkyPixel px, vec3 S, vec3 sky, float show, float day, vec3 suns)
{
    if (!MoonVisible())
        return bg;
    SkyMoonDisc m = SkyMoonDisc(SkyMoonDir(), MOON_ANG_RADIUS, SkyMoonLitDir(), SkyMoonLit(), MOON_TINT,
                                SkyConst(SKYC_MOON_EYE).rgb / SKY_MOON_ILLUM, true);
    return MoonAt(m, bg, px, S, sky, show, day, suns);
}

/// The light that makes a Selune at `M` show `phase` (0 new, 0.5 full): the engine's lit_by_phase.
vec3 MoonLight(vec3 M, float phase)
{
    vec3 right, up;
    MoonBasis(M, right, up);
    return M * cos(SKY_TAU * phase) - right * sin(SKY_TAU * phase);
}

/// More Selunes (MOON2 .. MOON4): each her own size, tint and phase, at her own distance from the first -- where the
/// first stands or would stand, so they show in a look or a scene without her.
vec3 MoonsMore(vec3 bg, SkyPixel px, vec3 S, vec3 sky, float show, float day, vec3 suns)
{
    for (int i = 0; i < MOON_MORE; i++)
    {
        float gain = i == 0 ? MOON2 : i == 1 ? MOON3 : MOON4;
        if (gain <= 0.0)
            continue;
        float R = radians(0.5 * (i == 0 ? MOON2_SIZE : i == 1 ? MOON3_SIZE : MOON4_SIZE));
        vec3 M = SkyApart(SkyMoonDir(), i == 0 ? MOON2_APART : i == 1 ? MOON3_APART : MOON4_APART);
        // past her halo's reach she costs a dot product
        if (M.z < -R || (dot(px.dir, M) < 0.5 && R < 0.5))
            continue;
        float phase = fract((MoonVisible() ? SKY_MOON_PHASE : 0.5) + (i == 0 ? MOON2_PHASE : i == 1 ? MOON3_PHASE : MOON4_PHASE));
        float lit = 0.5 * (1.0 - cos(SKY_TAU * phase));
        vec3 tint = ApplyColorSpace(i == 0 ? MOON2_COL : i == 1 ? MOON3_COL : MOON4_COL) * max(gain, 1.0);
        vec3 eye = tint * SKY_MOON_COLOR * (lit * lit * SkyLuma(SkyLightTrans(SkyEyeR(), M.z)) * min(R / 0.04, 1.0));
        SkyMoonDisc m = SkyMoonDisc(M, R, MoonLight(M, phase), lit, tint, eye, false);
        bg = mix(bg, MoonAt(m, bg, px, S, sky, show * smoothstep(-0.012, 0.004, px.dir.z), day, suns), min(gain, 1.0));
    }
    return bg;
}

#endif // CX_SE_BODIES
