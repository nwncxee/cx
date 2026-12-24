//=============================================================================
//
// cx_se_optics.glsl
//
// What drops and ice do with the sun's light and Selune's (the optics group):
//
//   RAINBOW   the bow opposite the sun, 42 degrees about the point its shadow
//             falls on, red outside; the fainter second bow at 51 degrees with
//             its colours turned round, and the darker sky between the two
//   HALO      the ring 22 degrees round the light, red on its inner edge; the
//             two mock lights level with it (HALO_DOGS), which move out from
//             the ring as it climbs; the pillar over a low one (HALO_PILLAR)
//   CORONA    small coloured rings close about Selune, and faintly the sun
//
// The angles are the real ones, so the bows sink as the sun climbs: the first is
// gone when it stands 42 degrees high, the second at about 53. Nothing at 0 costs more than its test.
//=============================================================================

#ifndef CX_SE_OPTICS
#define CX_SE_OPTICS

const float RAINBOW_AT = 42.4, RAINBOW_WIDE = 2.1;      // degrees from the antisolar point to its red edge, and its width
const float RAINBOW2_AT = 50.2, RAINBOW2_WIDE = 3.4;
const float HALO_AT = 21.7;                             // degrees from the light to its inner edge
const float ICE = 1.309;                                // how strongly ice bends light: what puts the halo there

/// A bow's colours from its red edge (0) to its violet one (1), linear; nothing past either.
vec3 SkyBow(float x)
{
    vec3 a = (vec3(x) - vec3(0.14, 0.43, 0.72)) / vec3(0.19, 0.17, 0.17);
    vec3 c = exp(-a * a);
    c.r += 0.28 * exp(-(x - 0.93) * (x - 0.93) / 0.012);
    return c;
}

/// The rainbow over `col`. `sunEye` is the sun's light at the eye, its colour the bow's: a low sun's bow is red and gold.
vec3 SkyRainbow(vec3 col, vec3 dir, vec3 S, vec3 sunEye, float day)
{
    if (RAINBOW <= 0.0 || !SkySunSent() || S.z <= 0.0)
        return col;
    float ang = degrees(acos(clamp(-dot(dir, S), -1.0, 1.0)));
    if (ang > RAINBOW2_AT + 1.6 * RAINBOW2_WIDE)
        return col;
    float first = SkySat(RAINBOW), up = smoothstep(0.0, 0.05, S.z) * smoothstep(-0.01, 0.03, dir.z);
    vec3 hue = sunEye / max(max(sunEye.r, max(sunEye.g, sunEye.b)), 1e-4);
    vec3 bow = SkyBow((RAINBOW_AT - ang) / RAINBOW_WIDE) + SkyBow((ang - RAINBOW2_AT) / RAINBOW2_WIDE) * RAINBOW_SECOND;
    // inside the bow every drop still sends some light back; between the two none does
    float within = 0.1 * smoothstep(0.0, 1.0, (RAINBOW_AT - RAINBOW_WIDE - ang) / 3.0 + 1.0) * smoothstep(10.0, 40.0, ang);
    float between = smoothstep(RAINBOW_AT, RAINBOW_AT + 1.2, ang) * (1.0 - smoothstep(RAINBOW2_AT - 1.2, RAINBOW2_AT, ang));
    col *= 1.0 - 0.14 * first * between * up * min(RAINBOW_SECOND * 3.0, 1.0);
    return col + (bow * 0.2 + within * vec3(1.0)) * hue * (RAINBOW * up * mix(0.35, 1.0, day));
}

/// The halo, its mock lights and its pillar about a light at `L`, display-linear per unit of its light.
vec3 SkyHaloAt(vec3 dir, vec3 L)
{
    vec3 col = vec3(0.0);
    float ang = degrees(acos(clamp(dot(dir, L), -1.0, 1.0)));
    if (HALO > 0.0 && ang < 40.0)
    {
        float x = ang - HALO_AT, ring = smoothstep(-0.25, 0.35, x) * exp(-max(x - 0.35, 0.0) / 2.4);
        col += mix(vec3(1.0, 0.5, 0.3), vec3(0.93, 0.97, 1.0), smoothstep(-0.1, 1.1, x)) * (HALO * 0.24 * ring);
    }
    float el = degrees(asin(clamp(L.z, -1.0, 1.0)));
    if ((HALO_DOGS > 0.0 || HALO_PILLAR > 0.0) && el < 60.0 && length(dir.xy) > 1e-3)
    {
        float high = degrees(asin(clamp(dir.z, -1.0, 1.0))) - el;
        float side = degrees(acos(clamp(dot(normalize(dir.xy), normalize(L.xy + 1e-6)), -1.0, 1.0)));
        // light slants through the upright faces of flat crystals as through denser ice (Bravais), so the two move out
        // past the ring as it climbs and are gone past 60 degrees
        float slant = sqrt(ICE * ICE - L.z * L.z) / max(cos(radians(el)), 0.4);
        float x = side - (2.0 * degrees(asin(min(0.5 * slant, 1.0))) - 60.0);
        float dog = smoothstep(-0.7, 0.5, x) * exp(-max(x - 0.5, 0.0) / 2.8) * exp(-high * high / (0.9 + 0.12 * max(x, 0.0)));
        vec3 hue = mix(vec3(1.0, 0.36, 0.16), vec3(1.0, 0.86, 0.6), smoothstep(-0.6, 0.6, x));
        hue = mix(hue, vec3(0.88, 0.95, 1.0), smoothstep(0.5, 2.2, x));
        col += hue * (HALO_DOGS * 0.75 * dog * (1.0 - smoothstep(35.0, 60.0, el)));
        float thin = side * cos(radians(el + high));
        float pillar = exp(-thin * thin / 0.8) * exp(-abs(high) / (high > 0.0 ? 6.5 : 3.0)) * (1.0 - smoothstep(7.0, 18.0, el));
        col += vec3(HALO_PILLAR * 0.5 * pillar);
    }
    return col;
}

/// The corona about a light `R` rad in radius at `L`, likewise.
vec3 SkyCoronaAt(vec3 dir, vec3 L, float R)
{
    float x = (degrees(acos(clamp(dot(dir, L), -1.0, 1.0)) - R)) / 2.6;
    if (x > 2.6)
        return vec3(0.0);
    vec3 a = (vec3(x) - vec3(0.95, 1.35, 1.8)) / vec3(0.2, 0.17, 0.2);
    a = exp(-a * a);
    return vec3(0.72, 0.85, 1.0) * (0.55 * exp(-0.9 * max(x, 0.0)) * (1.0 - smoothstep(0.55, 1.05, x)))
         + vec3(0.62, 0.34, 0.18) * (0.36 * a.x) + vec3(0.14, 0.3, 0.28) * (0.15 * a.y) + vec3(0.36, 0.2, 0.16) * (0.13 * a.z);
}

/// All of these about the sun and Selune toward `dir`, display-linear; `through` is what the clouds let by, `night`
/// SkyStarNight. High ice hangs over the clouds they hide behind; a corona is drawn by thin cloud itself.
vec3 SkyOptics(vec3 dir, vec3 S, vec3 sunEye, float through, float night)
{
    vec3 col = vec3(0.0);
    bool halo = HALO + HALO_DOGS + HALO_PILLAR > 0.0;
    float up = SkySunSent() ? smoothstep(-0.02, 0.06, S.z) : 0.0;
    if (up > 0.0)
    {
        vec3 hue = sunEye / max(max(sunEye.r, max(sunEye.g, sunEye.b)), 1e-4) * (up * exp2(-ECLIPSE_DIM_STOPS * SkyEclipseDark()));
        if (halo)
            col += SkyHaloAt(dir, S) * hue * through;
        if (CORONA > 0.0)
            col += SkyCoronaAt(dir, S, SUN_ANG_RADIUS) * hue * (0.35 * CORONA * through);
    }
    if (night > 0.0 && MoonVisible())
    {
        vec3 M = SkyMoonDir();
        float lit = SkyMoonLit(), moon = night * lit * lit * smoothstep(-0.01, 0.1, M.z);
        if (halo)
            col += SkyHaloAt(dir, M) * vec3(0.8, 0.9, 1.0) * (0.17 * moon * through);
        if (CORONA > 0.0)
            col += SkyCoronaAt(dir, M, MOON_ANG_RADIUS) * (0.3 * CORONA * moon * mix(1.0, through, 0.6));
    }
    return col;
}

#endif // CX_SE_OPTICS
