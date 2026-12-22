//=============================================================================
//
// cx_se_aurora.glsl
//
// The sky engine's aurora (AURORA_*): curtains of light hanging in the upper
// air. They stand in the world, not among the stars, and the dome adds them
// in front of the stars and the nebula and behind the clouds (cx_skyengine).
//
// AURORA_SHEETS curtains stand one behind another, each a ribbon of light
// ringing the viewer at a distance that bends with the compass bearing
// (AURORA_FOLD): seen from below, a curtain's lower edge is a wavy line on
// the sky at the elevation its distance puts it, and it reaches up to
// AURORA_TALL times that height above the ground, so a far curtain is a low
// thin band and a near one stands high and tall. Where a curtain bends
// toward or away from the viewer it is seen edge-on, through more of its
// light, and burns brighter. Its light is brightest at its sharp lower edge
// and fades upward, crossed by fine vertical rays (AURORA_RAYS) that ripple
// along it. Every motion is a loop of the day (SkyLoopCycles), so nothing
// jumps where the clock wraps. The light is in display terms, like the
// stars', so it reads the same at any exposure.
//=============================================================================

#ifndef CX_SE_AURORA
#define CX_SE_AURORA

const int AURORA_SHEETS = 3;
const float AURORA_TALL = 3.0;              // a curtain's top over its lower edge, in height above the ground
const float AURORA_GAIN = 0.45;             // display brightness of a curtain's lower edge at AURORA 1
const float AURORA_TURN_HZ = 1.0 / 5400.0;  // turns of the folds about the compass a second at AURORA_SPEED 1
const float AURORA_ROIL_HZ = 1.0 / 600.0;   // the folds' own change, loops a second
const float AURORA_RAY_HZ = 0.25;           // the rays redrawn a second
const float AURORA_RAY_SLIDE = 0.6;         // ray cells a second the rays slide along a curtain

/// A gradient noise on the plane at `x`, seeded: .x its value (about -0.7..0.7), .yz its gradient. Four hashes, half
/// the work of the clouds' volume noise, which is all a curve along the compass needs.
vec3 AuroraNoise(vec2 x, uint seed)
{
    vec2 i = floor(x), f = x - i;
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    vec2 du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    uvec2 c = uvec2(ivec2(i) + 32768);
    const float h = 2.0 / 4294967295.0;
    vec2 ga = vec2(SkyPcg3(uvec3(c, seed)).xy) * h - 1.0;
    vec2 gb = vec2(SkyPcg3(uvec3(c + uvec2(1u, 0u), seed)).xy) * h - 1.0;
    vec2 gc = vec2(SkyPcg3(uvec3(c + uvec2(0u, 1u), seed)).xy) * h - 1.0;
    vec2 gd = vec2(SkyPcg3(uvec3(c + uvec2(1u, 1u), seed)).xy) * h - 1.0;
    float va = dot(ga, f), vb = dot(gb, f - vec2(1.0, 0.0)), vc = dot(gc, f - vec2(0.0, 1.0)), vd = dot(gd, f - 1.0);
    float k1 = vb - va, k2 = vc - va, k3 = va - vb - vc + vd;
    float v = va + k1 * u.x + k2 * u.y + k3 * u.x * u.y;
    vec2 d = ga + (gb - ga) * u.x + (gc - ga) * u.y + (ga - gb - gc + gd) * (u.x * u.y)
           + du * vec2(k1 + k3 * u.y, k2 + k3 * u.x);
    return vec3(v, d);
}

/// AuroraNoise along a circle of `radius` about `at` at bearing `a` (rad): .x its value, .y its rate per rad of bearing.
vec2 AuroraRing(float a, float radius, vec2 at, uint seed)
{
    vec2 r = vec2(cos(a), sin(a));
    vec3 n = AuroraNoise(r * radius + at, seed);
    return vec2(n.x, dot(n.yz, vec2(-r.y, r.x)) * radius);
}

/// One curtain's bend at compass bearing `az` (rad): .x its lower edge's offset, about -1..1, .y its slope (per rad).
/// The folds' own change (`roil`) moves the circle through the noise, so they slide along it and reshape at once.
vec2 AuroraFold(float az, float radius, float turn, float roil, uint seed)
{
    vec2 n1 = AuroraRing(az + turn, radius, vec2(0.6, 0.8) * roil, seed);
    vec2 n2 = AuroraRing(az - 1.7 * turn, 2.3 * radius, vec2(-0.8, 0.6) * (1.3 * roil), seed + 1u);
    return 1.4 * (n1 + 0.35 * n2);
}

/// The curtains toward `px.dir`, display rgb, before the clouds in front of them.
vec3 Aurora(SkyPixel px)
{
    vec3 dir = px.dir;
    if (dir.z <= 0.0)
        return vec3(0.0);
    float el = asin(min(dir.z, 0.9995));
    float lo = radians(clamp(AURORA_HEIGHT.x, 0.5, 88.0));
    float hi = max(radians(clamp(AURORA_HEIGHT.y, 0.5, 88.0)), lo + 0.01);
    float depth = radians(max(AURORA_FOLD.y, 0.0));
    // the farthest curtain's lower edge rests at the band's foot; the nearest is the one whose top reaches its head
    float near = max(atan(tan(hi) / AURORA_TALL), lo);
    if (el < lo - depth - 0.02 || el > atan(AURORA_TALL * tan(min(near + depth, 1.4))) + 0.02)
        return vec3(0.0);

    float az = atan(dir.x, dir.y);
    float reach = AURORA_TOWARD.y;
    float place = 1.0;
    if (reach < 179.5)
    {
        float off = abs(mod(degrees(az) - AURORA_TOWARD.x + 540.0, 360.0) - 180.0);
        place = 1.0 - smoothstep(max(reach, 1.0) * 0.5, max(reach, 1.0), off);
        if (place <= 0.0)
            return vec3(0.0);
    }

    float speed = max(AURORA_SPEED, 0.0);
    float turn = SKY_TAU * SkyLoopCycles(px.time, speed * AURORA_TURN_HZ);
    float roil = 0.9 * sin(SKY_TAU * SkyLoopCycles(px.time, speed * AURORA_ROIL_HZ));
    float rayRate = speed * AURORA_RAY_HZ;
    float tick = SkyLoopCycles(px.time, rayRate), ticks = SkyLoopTicks(rayRate);
    float radius = max(AURORA_FOLD.x, 0.0) / SKY_TAU;
    float te = tan(el);
    vec3 cLow = ApplyColorSpace(AURORA_COL), cHigh = ApplyColorSpace(AURORA_COL2);
    vec3 sum = vec3(0.0);
    // a curtain's lower edge strays at most this far from its rest (AuroraFold's two octaves at their extremes)
    float stray = depth * 1.5 * 1.4;
    for (int j = 0; j < AURORA_SHEETS; j++)
    {
        float fj = float(j) / float(AURORA_SHEETS - 1);
        uint seed = uint(3 * j + 101);
        float base = mix(lo, near, fj);
        // a pixel this curtain cannot reach, however it bends, costs nothing more
        if (el < base - stray - 0.01 || te > AURORA_TALL * tan(min(base + stray, 1.45)))
            continue;
        // where along the compass the curtain is lit at all: long gaps between its ribbons, brightest mid-ribbon
        float ln = 1.4 * AuroraRing(az + turn, 0.7 * radius + 0.5, vec2(-0.5 * roil, 0.0), seed + 2u).x;
        float lit = smoothstep(-0.2, 0.3, ln) * (0.4 + 1.2 * smoothstep(0.1, 0.55, ln));
        if (lit <= 0.0)
            continue;
        vec2 fold = AuroraFold(az, radius, turn, roil, seed);
        float eb = max(base + depth * 1.5 * fold.x, radians(0.3));
        float tb = tan(eb);
        // how high up the curtain this pixel looks: 0 its lower edge, 1 its top
        float x = (te / tb - 1.0) / (AURORA_TALL - 1.0);
        if (x < -0.05 || x > 1.0)
            continue;
        // the lower edge: sharp, a pixel or two at any distance
        float dxdel = (1.0 + te * te) / (tb * (AURORA_TALL - 1.0));
        float e = px.pix * dxdel * 1.2 + 0.006;
        float prof = smoothstep(-e, e, x) * (0.6 * exp(-30.0 * x) + 0.6 * exp(-3.5 * x) + 0.2 * exp(-1.0 * x))
                   * (1.0 - smoothstep(0.45, 1.0, x));
        // edge-on where it bends: the light of more of it along the line of sight
        float slope = depth * 1.5 * fold.y / max(sin(eb) * cos(eb), 0.05);
        float edgeOn = min(sqrt(1.0 + slope * slope), 4.0);
        // the rays: more of them a degree the farther the curtain, rippling along it; thinned out where a pixel
        // spans them
        float n = max(floor(max(AURORA_RAYS, 0.0) * 360.0 * tan(near) / tan(base) + 0.5), 8.0);
        float cells = n * px.pix / (SKY_TAU * max(cos(el), 0.02));
        float ray = 0.5;
        if (cells < 0.6)
        {
            float slide = n * SkyLoopCycles(px.time, speed * AURORA_RAY_SLIDE / n);
            float s = ((az + turn) / SKY_TAU + 0.5) * n + slide;
            ray = 0.65 * SkyRingNoise(s, n, tick, ticks, uint(17 + j))
                + 0.35 * SkyRingNoise(3.0 * s, 3.0 * n, tick, ticks, uint(29 + j));
            ray = mix(ray, 0.5, smoothstep(0.2, 0.6, cells));
        }
        float rays = mix(1.0, 2.8 * ray * ray + 0.1, 0.75 + 0.25 * SkySat(2.0 * x));
        vec3 col = mix(cLow, cHigh, smoothstep(0.0, 0.7, x));
        sum += col * (prof * edgeOn * lit * rays * mix(0.7, 1.0, fj));
    }
    return sum * (AURORA * AURORA_GAIN * place);
}

#endif
