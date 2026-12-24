//=============================================================================
//
// cx_se_night.glsl
//
// The night's point art for the sky engine (cx_skyengine): the field stars,
// the Faerunian constellations, the Tears of Selune and the comet. WHERE they
// sit is the first half of this file -- the turning star frame, the figures,
// the Tears' layout, the comet's flight. How they are drawn is the second: to
// the pixel rather than at a fixed size, so a star is a crisp point at any
// resolution that neither shimmers when the camera turns nor falls between
// pixels, dimmed in grey by the thick air near the horizon.
//=============================================================================

#ifndef CX_SE_NIGHT
#define CX_SE_NIGHT

#include "cx_se_luts.glsl"

// ---- Where the night art sits -------------------------------------------------
// The firmament ROTATES: the whole star field turns about SKY_STAR_AXIS by SKY_STAR_ANGLE, which the engine
// advances through the day and the year. A renderer rotates its LOOKUP ray (Rodrigues), so stars rise in the east
// and set in the west like everything else.
vec3 SkyStarFrame(vec3 dirSky)
{
    vec3 pole = normalize(SKY_STAR_AXIS);
    float skyTheta = SKY_STAR_ANGLE;
    return dirSky * cos(skyTheta)
         + cross(pole, dirSky) * sin(skyTheta)
         + pole * dot(pole, dirSky) * (1.0 - cos(skyTheta));
}

/// Star `i`'s art-space place: the profile's (SKY_CONST_STARS, three floats a star).
vec2 SkyConstArt(int i)
{
    return vec2(SKY_CONST_STARS(3 * i), SKY_CONST_STARS(3 * i + 1));
}

/// Art space at a point, as a star-frame direction.
vec3 SkyArtDir(vec2 art)
{
    float az = (art.x / 10.0 - 0.5) * (2.0 * SUNM_PI), el = art.y * SUNM_PI / 5.0;
    return vec3(cos(el) * cos(az), cos(el) * sin(az), sin(el));
}

/// A figure's centre in art space: the mean of its stars (SKY_CONST_CENTRES).
vec2 SkyConstFigureCentre(int fig)
{
    return vec2(SKY_CONST_CENTRES(2 * fig), SKY_CONST_CENTRES(2 * fig + 1));
}

/// A constellation: where it stands, worked out once for all its stars.
struct SkyFigure
{
    vec2 ctr;           // its middle in art space
    vec3 c, ea, ee;     // the same as a direction, and the tangent plane's axes there
};

SkyFigure SkyConstFigureAt(int fig)
{
    SkyFigure f;
    f.ctr = SkyConstFigureCentre(fig);
    f.c = SkyArtDir(f.ctr);
    float az = (f.ctr.x / 10.0 - 0.5) * (2.0 * SUNM_PI);
    f.ea = vec3(-sin(az), cos(az), 0.0);
    f.ee = cross(f.c, f.ea);
    return f;
}

/// Star `i` as a star-frame direction, in its figure `f`. Art space is only equal-angle near the star
/// frame's equator: up by Mystra's ring (some 80 degrees) a unit across is a sixth of a unit up, so a figure placed
/// in it squashes into a sliver. Each star is its art-space offset from the figure's centre, laid on the sky's
/// tangent plane there, so every figure keeps its authored shape.
vec3 SkyConstStarDir(int i, SkyFigure f)
{
    vec2 off = (SkyConstArt(i) - f.ctr) * (SUNM_PI / 5.0);
    return normalize(f.c + tan(off.x) * f.ea + tan(off.y) * f.ee);
}

/// The Tears' layout seed: a whole number the engine changes once a day (SKY_TEARS.y), which reshuffles the swarm.
float SkyTearsSeedDay() { return SKY_TEARS.y; }

/// A cluster's bearing round the disc and its distance out, rad. Each cluster takes its own:
/// on one straight line off the disc they read as a comet tail painted away from the moon
/// rather than as a swarm sharing her orbit (in-game 2026-07-19). TEARS_CLUSTER_DIST: 0.055..0.17 rad
/// keeps the whole swarm inside ~10 degrees, close enough to be obviously hers (0.09..0.38 read as its
/// own constellation somewhere near the moon).
void SkyTearsCluster(int cluster, float seedDay, out float bearing, out float dist)
{
    float ch = fract(sin((float(cluster) + 1.0 + seedDay * 7.0) * 27.61) * 43758.5453);
    bearing = 6.2831853 * ch;
    dist = mix(TEARS_CLUSTER_DIST.x, TEARS_CLUSTER_DIST.y, fract(ch * 5.31));
}

/// Shard `i`'s place in the moon's frame (rad), size, its four hashes (SkyTearsNear reads h.w) and
/// the seed its glitter keys off.
void SkyTearsShard(int i, float seedDay, out vec2 pos, out float size, out vec4 h, out float fi)
{
    fi = float(i) + 64.0 * seedDay;             // day-seeded layout
    h.x = fract(sin(fi * 12.9898) * 43758.5453);
    h.y = fract(sin(fi * 78.233)  * 43758.5453);
    h.z = fract(sin(fi * 41.777)  * 43758.5453);
    h.w = fract(sin(fi * 91.317)  * 43758.5453);
    float bearing, dist;
    SkyTearsCluster(int(floor(float(i) / TEARS_PER_CLUSTER)), seedDay, bearing, dist);
    // Spread within the cluster: an arc, not a blob, so it still reads as
    // rocks strung along an orbit rather than a cloud of dots.
    float a0 = bearing + (h.x - 0.5) * TEARS_ARC;
    float r0 = max(dist + (h.y - 0.5) * TEARS_RADIAL, MOON_ANG_RADIUS * TEARS_CLEAR);
    pos = vec2(cos(a0), sin(a0)) * r0;
    pos += (vec2(h.z, fract(h.y * 7.3)) - 0.5) * TEARS_SPRAY;  // irregular spray, loose
    // Shrunk ~40% from 0.0022/0.0062: against the (now larger) disc the old
    // shards read bigger than Selune herself.
    size = TEARS_SIZE.x + TEARS_SIZE.y * h.z * h.z;          // chunky, still small-biased
}

/// A shard's rocky silhouette at offset `q` from its centre (rad): the core and the faint aura of
/// lit rock, and the distance the mist falls off over. The local frame is rotated and squashed per
/// shard and the edge wobbles with the polar angle, so the outline is a lumpy tumbling chunk.
void SkyTearsShape(vec2 q, float size, vec4 h, out float core, out float aura, out float d)
{
    float ang = 6.2832 * h.x;
    q = vec2(cos(ang) * q.x - sin(ang) * q.y, sin(ang) * q.x + cos(ang) * q.y);
    q.x *= 1.0 + TEARS_SQUASH * h.y;             // mild squash: chunk, not sliver
    d = length(q);
    float a = atan(q.y, q.x);
    float edge = size * (TEARS_EDGE.x + TEARS_EDGE.y * cos(TEARS_LOBES.x * a + 6.2832 * h.z)
                                      + TEARS_EDGE.z * cos(TEARS_LOBES.y * a + 6.2832 * h.y));
    // Fuzzy falloff past the silhouette + a faint aura: lit rock, not a
    // cut-out. The lumpy edge still shapes it; the glow softens it.
    core = 1.0 - smoothstep(TEARS_CORE.x * edge, TEARS_CORE.y * edge, d);
    aura = (1.0 - smoothstep(edge, TEARS_AURA.x * edge, d)) * TEARS_AURA.y;
}

/// A near-side shard: about a third orbit NEARER than Selune and cross in front of her disc; the
/// rest pass behind it. The split reshuffles with the daily reseed.
bool SkyTearsNear(vec4 h) { return h.w < TEARS_NEAR_SHARE; }

/// How far from its cluster's distance a shard's light reaches, rad: half its radial spread, its spray across both
/// axes and its mist round the largest shard. The dome culls by it, so a wider swarm is never clipped.
float SkyTearsBand()
{
    return 0.5 * TEARS_RADIAL + 0.5 * sqrt(2.0) * TEARS_SPRAY + TEARS_MIST.x * (TEARS_SIZE.x + TEARS_SIZE.y);
}

/// How far from Selune's centre any of her Tears' light reaches, rad.
float SkyTearsReach()
{
    return max(TEARS_CLUSTER_DIST.y, MOON_ANG_RADIUS * TEARS_CLEAR) + SkyTearsBand();
}

/// Moderate shimmer: rocks mostly hold their light; deep blinking reads as stars.
float SkyTearsGlitter(float time, float fi)
{
    return TEARS_GLITTER.x + TEARS_GLITTER.y * cos(TEARS_GLITTER.z * time + fi * 2.7);
}

void SkyCometPath(float seed, float progress, out vec2 start, out vec2 head, out vec2 dir, out float scale)
{
    start = vec2(COMET_START.x + COMET_START.y * fract(seed * 13.73), COMET_START.z + COMET_START.w * fract(seed * 7.31));
    float side = fract(seed * 3.17) < 0.5 ? 1.0 : -1.0;   // veer left or right
    vec2 end   = vec2(clamp(start.x + side * (COMET_SIDE.x + COMET_SIDE.y * fract(seed * 5.53)), COMET_BOUNDS.x, COMET_BOUNDS.y),
                      start.y - (COMET_DROP.x + COMET_DROP.y * fract(seed * 4.11))); // steep drop, little sideways
    // Front-loaded travel: shoots fast. The fade snuffs it out at ~60% of life,
    // while it is still moving quickly and before the decelerating tail can crawl.
    float travel = pow(progress, COMET_EASE);
    head = mix(start, end, travel);
    scale = 1.0 - COMET_SHRINK * travel;            // 1 near -> 0.2 far: the "distance" shrink
    dir = normalize(end - start);                   // motion direction in art space
}

/// The streak's length behind the head: short, so a stubby streak can't show the dome's bow.
float SkyCometTail(float progress, float scale) { return COMET_TAIL.x * scale * smoothstep(0.0, COMET_TAIL.y, progress); }

/// Gentle, star-like twinkle: two slow cosines, shallow depth (never near-zero, so it shimmers
/// instead of clipping on and off). The whole thing fades in fast and burns out by ~70% of life.
float SkyCometFade(float seed, float progress)
{
    float twinkle = COMET_TWINKLE.x + COMET_TWINKLE.y * cos(progress * COMET_TWINKLE_RATE.x + seed * 30.0)
                                    + COMET_TWINKLE.z * cos(progress * COMET_TWINKLE_RATE.y - seed * 17.0);
    return smoothstep(0.0, COMET_FADE.x, progress)
         * (1.0 - smoothstep(COMET_FADE.y, COMET_FADE.z, progress))
         * twinkle;
}

/// Pale blue-white, cool like a real meteor; slight seed variation.
vec3 SkyCometTint(float seed) { return mix(COMET_TINT_A, COMET_TINT_B, fract(seed * 9.19)); }

float SkyNightArtShow(float occlusion)
{
    return 1.0 - smoothstep(NIGHT_ART_SHOW.x, NIGHT_ART_SHOW.y, occlusion);
}

// ---- How it is drawn ------------------------------------------------------------

/// A star's colour from a 0..1 draw: mostly white and pale gold, some orange, a few blue. The warm (gold) and cool
/// (blue) tints are the profile's display colours; the rest are linear.
vec3 starTintWarm, starTintCool;

/// How far a bright Selune drowns the faint stars (SkyMoonWash), 0..1.
float starWash = 0.0;

/// The two shared tints in this sky's linear light, and the wash, worked out once per pixel rather than once per star.
void StarTintsLoad()
{
    starWash = SkyMoonWash();
    starTintWarm = ApplyColorSpace(STAR_TINT_WARM);
    starTintCool = ApplyColorSpace(STAR_TINT_COOL);
}

vec3 StarTint(float r)
{
    return r < STAR_TINT_SHARES.x ? STAR_TINT_WARMEST : r < STAR_TINT_SHARES.y ? starTintWarm
         : r < STAR_TINT_SHARES.z ? STAR_TINT_WHITE : starTintCool;
}

/// A point of light: peak `b`, spread over its own sigma or about a pixel, whichever is wider -- so a
/// star is a crisp dot at any resolution and never falls between pixels.
float StarPsf(float ang, float pix, float b)
{
    float s = max(STAR_SIGMA, 0.55 * pix);
    return b * exp(-0.5 * ang * ang / (s * s));
}

/// One star layer on a cube-sphere grid: up to one star per cell, its neighbours searched so a star
/// near a cell edge is never clipped. `n` cells per face edge, `dens` = share holding one.
vec3 StarLayer(vec3 d, SkyPixel px, float n, float dens, float bright, float twinkle, uint seed)
{
    vec3 a = abs(d);
    int face;
    vec2 uv;
    if (a.x >= a.y && a.x >= a.z) { face = d.x > 0.0 ? 0 : 1; uv = d.yz / a.x; }
    else if (a.y >= a.z)          { face = d.y > 0.0 ? 2 : 3; uv = d.xz / a.y; }
    else                          { face = d.z > 0.0 ? 4 : 5; uv = d.xy / a.z; }
    // a star sits within 0.35 of a cell of its cell's centre and spreads under half a cell, so only the
    // 2 x 2 cells around this point can reach it
    vec2 g = (uv * 0.5 + 0.5) * n;
    ivec2 c = ivec2(floor(g - 0.5));
    vec3 col = vec3(0.0);
    for (int y = 0; y <= 1; y++)
    for (int x = 0; x <= 1; x++)
    {
        ivec2 cc = c + ivec2(x, y);
        if (any(lessThan(cc, ivec2(0))) || any(greaterThanEqual(cc, ivec2(int(n)))))
            continue;
        uvec3 h = SkyPcg3(uvec3(uvec2(cc), uint(face) * 7919u + seed));
        vec3 r = vec3(h) * (1.0 / 4294967295.0);
        if (r.x > dens)
            continue;
        uvec3 h2 = SkyPcg3(h);
        vec3 r2 = vec3(h2) * (1.0 / 4294967295.0);
        vec2 sp = ((vec2(cc) + 0.15 + 0.7 * r2.xy) / n) * 2.0 - 1.0;
        vec3 sd = face == 0 ? vec3(1.0, sp) : face == 1 ? vec3(-1.0, sp)
                : face == 2 ? vec3(sp.x, 1.0, sp.y) : face == 3 ? vec3(sp.x, -1.0, sp.y)
                : face == 4 ? vec3(sp, 1.0) : vec3(sp, -1.0);
        sd = normalize(sd);
        float ang = length(d - sd);
        if (ang > 0.02)
            continue;
        // most stars are faint: brightness falls as a steep power of the draw
        float b = bright * (STAR_BRIGHT_SPREAD.x + (1.0 - STAR_BRIGHT_SPREAD.x) * pow(r.y, STAR_BRIGHT_SPREAD.y));
        // under a bright Selune only the bright ones are left
        b *= 1.0 - starWash * (1.0 - 0.75 * smoothstep(0.55, 0.98, r.y));
        float tw = 1.0 + twinkle * sin(px.time * (STAR_TWINKLE_RATES.x + STAR_TWINKLE_RATES.y * r2.z) + r.z * 6283.0)
                                 * sin(px.time * (STAR_TWINKLE_RATES.z + STAR_TWINKLE_RATES.w * r.z) + r2.x * 917.0);
        col += StarTint(r2.z) * StarPsf(ang, px.pix, b * tw);
    }
    return col;
}

/// The field stars, before the night gate and the air's extinction. `ds` is the star frame; `more` multiplies how many
/// there are (a nebula's band holds more), 1 for the profile's own.
vec3 StarField(vec3 ds, SkyPixel px, float twinkle, float more)
{
    vec3 col = vec3(0.0);
    // STAR_LAYERS_HDR: each layer's cells per cube face edge, the share holding a star, and its brightness
    col += StarLayer(ds, px, STAR_LAYERS_HDR(0), min(STAR_LAYERS_HDR(1) * more, 1.0), STAR_LAYERS_HDR(2), twinkle, 11u);
    col += StarLayer(ds, px, STAR_LAYERS_HDR(3), min(STAR_LAYERS_HDR(4) * more, 1.0), STAR_LAYERS_HDR(5), twinkle, 23u);
    col += StarLayer(ds, px, STAR_LAYERS_HDR(6), min(STAR_LAYERS_HDR(7) * more, 1.0), STAR_LAYERS_HDR(8), twinkle, 37u);
    return col * STAR_GAIN;
}

/// The star-frame direction `ds` in art units on the sky's tangent plane at art point `o`:
/// equal-angle around `o`, so a figure drawn there in art units keeps its shape.
vec2 ArtLocal(vec3 ds, vec2 o)
{
    vec3 c = SkyArtDir(o);
    float az = (o.x / 10.0 - 0.5) * SKY_TAU;
    vec3 ea = vec3(-sin(az), cos(az), 0.0);
    vec3 ee = cross(c, ea);
    float k = dot(ds, c);
    if (k <= 0.05)
        return vec2(1e4);
    return o + vec2(dot(ds, ea), dot(ds, ee)) / k * (5.0 / SKY_PI);
}

const vec3 CONST_ORANGE = vec3(1.0, 0.42, 0.16), CONST_BLUE = vec3(0.42, 0.62, 1.0);   // a star's own colour, linear
const float CONST_LINE_CLEAR = 0.006;       // rad a line stops short of the stars it joins

/// The light of the line from star `a` to star `b` at `d`, all unit: 0..1, `w` half wide.
float ConstLine(vec3 d, vec3 a, vec3 b, float w)
{
    // along the great circle: a chord would sink under the sky between two stars far apart
    vec3 n = cross(a, b);
    n /= max(length(n), 1e-6);
    float off = dot(d, n), ends = min(dot(d, cross(n, a)), dot(d, cross(b, n)));
    return exp(-off * off / (w * w)) * smoothstep(0.35 * CONST_LINE_CLEAR, CONST_LINE_CLEAR, ends);
}

/// The profile's figures, each on the sky's tangent plane at its centre (SkyConstStarDir): every star as bright and of
/// the colour its row gives it, and, where a look or a glass calls for them (CONST_LINES), the lines that join them.
vec3 Constellations(vec3 ds, SkyPixel px)
{
    float s0 = max(CONST_STAR_SIGMA_HDR.x, CONST_STAR_SIGMA_HDR.y * px.pix);
    float w = max(radians(0.5 * CONST_LINES_WIDTH), 0.75 * px.pix);
    vec3 col = vec3(0.0), plain = ApplyColorSpace(CONST_STAR_COL);
    float lines = 0.0;
    for (int fig = 0; fig < int(SKY_CONST_FIGURES); fig++)
    {
        SkyFigure f = SkyConstFigureAt(fig);
        if (dot(ds, f.c) < SKY_CONST_NEAR(fig))
            continue;
        for (int i = int(SKY_CONST_SPAN(2 * fig)); i < int(SKY_CONST_SPAN(2 * fig + 1)); i++)
        {
            if (int(SKY_CONST_STARS(3 * i + 2) + 0.5) != fig)
                continue;       // another figure's, listed among these
            float mag = SKY_CONST_MAG(i), hue = SKY_CONST_HUE(i);
            float s = max(s0 * mix(1.0, sqrt(max(mag, 0.0)), 0.35), CONST_STAR_SIGMA_HDR.y * px.pix);
            vec3 dv = ds - SkyConstStarDir(i, f);
            float d2 = dot(dv, dv);
            if (d2 > 25.0 * s * s)
                continue;
            // the twinkle keys off the art position
            vec2 art = SkyConstArt(i);
            float tw = 1.0 + CONST_TWINKLE_DEPTH_HDR * cos(CONST_TWINKLE_RATE * px.time + art.x * 37.0 + art.y * 61.0);
            vec3 own = hue < 0.0 ? mix(plain, CONST_ORANGE, -hue) : mix(plain, CONST_BLUE, hue);
            col += own * (mag * (1.0 - 0.5 * starWash / max(mag, 1.0)) * tw * exp(-0.5 * d2 / (s * s)));
        }
        if (CONST_LINES <= 0.0)
            continue;
        for (int i = int(SKY_CONST_LINE_SPAN(2 * fig)); i < int(SKY_CONST_LINE_SPAN(2 * fig + 1)); i++)
        {
            int a = int(SKY_CONST_LINES(2 * i) + 0.5), b = int(SKY_CONST_LINES(2 * i + 1) + 0.5);
            if (int(SKY_CONST_STARS(3 * a + 2) + 0.5) == fig)
                lines = max(lines, ConstLine(ds, SkyConstStarDir(a, f), SkyConstStarDir(b, f), w));
        }
    }
    return col * CONST_STAR_GAIN_HDR + ApplyColorSpace(CONST_LINES_COL) * (0.5 * CONST_LINES * lines);
}

/// The strays (STRAYS): each where the engine has it now (SKY_STRAYS), drawn as a constellation's star is, so nothing but
/// its place gives it away. `dim` is what is left of the starlight behind the dark they gather.
vec3 Strays(vec3 ds, SkyPixel px, out float dim)
{
    float s0 = max(CONST_STAR_SIGMA_HDR.x, CONST_STAR_SIGMA_HDR.y * px.pix);
    vec3 col = vec3(0.0);
    dim = 1.0;
    for (int i = 0; i < int(STRAYS_COUNT); i++)
    {
        vec3 dv = ds - vec3(SKY_STRAYS(4 * i), SKY_STRAYS(4 * i + 1), SKY_STRAYS(4 * i + 2));
        float d2 = dot(dv, dv), reach = radians(STRAYS_DARK(2 * i));
        if (reach > 0.0 && d2 < 9.0 * reach * reach)
            dim *= 1.0 - SkySat(STRAYS_DARK(2 * i + 1) * STRAYS) * exp(-d2 / (reach * reach));
        float mag = STRAYS_LIGHT(i);
        float s = max(s0 * mix(1.0, sqrt(max(mag, 0.0)), 0.35), CONST_STAR_SIGMA_HDR.y * px.pix);
        if (mag <= 0.0 || d2 > 25.0 * s * s)
            continue;
        float tw = 1.0 + CONST_TWINKLE_DEPTH_HDR * cos(CONST_TWINKLE_RATE * px.time + float(i) * 37.0);
        col += ApplyColorSpace(vec3(STRAYS_COL(3 * i), STRAYS_COL(3 * i + 1), STRAYS_COL(3 * i + 2)))
             * (mag * (1.0 - 0.5 * starWash / max(mag, 1.0)) * tw * exp(-0.5 * d2 / (s * s)));
    }
    return col * CONST_STAR_GAIN_HDR * STRAYS;
}

// A shower's meteors (sky.meteors). The engine counts them (SKY_METEORS.x), so meteor `n` is the same streak at the same
// moment on every client: it starts somewhere over the viewer and flies away from the radiant, longer the further from it.
const float METEOR_LIFE = 0.9;      // s the longest one flies
const float METEOR_TRAIN = 1.4;     // s the train a bright one leaves takes to fade
const int METEOR_MOST = 12;         // looked at in one pixel: the most that can be alive at the greatest rate
const int METEOR_ROUND = 256;       // the count starts over here (the engine's COUNT_ROUND)

vec3 Meteors(vec3 ds, SkyPixel px)
{
    float rate = SKY_METEORS.y;
    if (rate <= 0.0 || SKY_METEORS.z <= 0.0)
        return vec3(0.0);
    vec3 zenith = SkyStarFrame(vec3(0.0, 0.0, 1.0)), east = SkyStarFrame(vec3(1.0, 0.0, 0.0)), north = cross(zenith, east);
    bool given = SKY_RADIANT.w > 0.5;
    vec3 radiant = given ? SKY_RADIANT.xyz : zenith;
    // the lower the radiant stands the fewer come over the horizon
    float share = given ? smoothstep(-0.12, 0.7, dot(radiant, zenith)) : 1.0;
    int last = int(SKY_METEORS.x), n = min(int(ceil(rate * (METEOR_LIFE + METEOR_TRAIN))) + 2, METEOR_MOST);
    vec3 col = vec3(0.0), tint = ApplyColorSpace(METEOR_COL);
    for (int j = 0; j < n; j++)
    {
        int id = (last - j + METEOR_ROUND) % METEOR_ROUND;
        vec3 h = SkyHash3(ivec3(id, int(SKY_METEORS.w), 71)), h2 = SkyHash3(ivec3(id, int(SKY_METEORS.w), 72));
        float age = (SKY_METEORS.x - float(last - j) - 0.9 * h.x) / rate;
        // a few are fireballs, most are faint
        float power = 0.25 + 1.75 * pow(h2.x, 5.0), life = METEOR_LIFE * (0.4 + 0.6 * h2.y);
        if (age < 0.0 || age > life + METEOR_TRAIN || h2.z > share)
            continue;
        // where it lights up: anywhere from 12 to 75 degrees high
        float az = SKY_TAU * h.y, up = mix(0.2, 0.96, h.z), flat_ = sqrt(1.0 - up * up);
        vec3 at = zenith * up + east * (sin(az) * flat_) + north * (cos(az) * flat_);
        float from = dot(at, radiant);
        vec3 way = given ? at * from - radiant : at * from - normalize(vec3(h2.yz - 0.5, h.x - 0.5) + 1e-3);
        way -= at * dot(at, way);
        float far = length(way);
        if (far < 1e-3)
            continue;
        way /= far;
        // foreshortened near the radiant, where it comes straight on
        float reach = (0.08 + 0.3 * h2.y) * mix(0.25, 1.0, SkySat(far));
        float a = dot(ds, at), across = dot(ds, cross(at, way));
        float w = max(0.0011 * (0.7 + 0.5 * power), 0.7 * px.pix);
        if (a < 0.7 || abs(across) > 6.0 * w)
            continue;
        float along = atan(dot(ds, way), a), u = age / life, head = reach * (1.0 - (1.0 - SkySat(u)) * (1.0 - 0.35 * SkySat(u)));
        float side = exp(-across * across / (w * w)), fly = smoothstep(0.0, 0.12, u) * (1.0 - smoothstep(0.75, 1.0, u));
        float tail = 0.45 * reach, back = (head - along) / tail;
        float streak = step(0.0, back) * step(0.0, along) * pow(1.0 - SkySat(back), 1.7);
        float spot = exp(-(dot(vec2(across, along - head), vec2(across, along - head))) / (3.2 * w * w));
        col += mix(tint, vec3(1.0), 0.55) * (2.2 * power * fly * spot) + tint * (1.3 * power * fly * streak * side);
        // the train of a bright one, green with glowing air, thinning and spreading after it has gone
        float train = power > 0.9 ? smoothstep(0.0, 0.1, along) * (1.0 - smoothstep(0.8, 1.0, along / reach)) * step(along, head) : 0.0;
        if (train > 0.0)
        {
            float gone = SkySat((age - 0.5 * life) / METEOR_TRAIN), wide = w * (1.0 + 3.0 * gone);
            col += mix(tint, vec3(0.35, 1.0, 0.6), 0.5)
                 * (0.28 * power * train * (1.0 - gone) * (1.0 - gone) * exp(-across * across / (wide * wide)) * w / wide);
        }
    }
    return col * SKY_METEORS.z;
}

const float TEARS_TRAIL_LONG = 2.2;     // Tears that keep their distance are strung along Selune's path: this much longer,
const float TEARS_TRAIL_THIN = 0.75;    // and this much thinner across it

/// The Tears of Selune around her disc, while the engine has them out (SKY_TEARS.x, on unless a sky.tears line
/// says off) and she has a phase; the caller weighs them by the look's TEARS and MOONDISC. `foreground` picks the
/// near-side shards, which cross in front of it. A cluster the pixel is nowhere near is skipped whole.
/// Where the server sets them apart from her (SKY_TEARS_PLACE) they follow on her path, all of them behind it.
vec3 TearsOfSelune(SkyPixel px, bool foreground)
{
    if (!MoonVisible() || SKY_TEARS.x == 0.0 || SKY_TEARS_LIGHT <= 0.0)
        return vec3(0.0);
    bool apart = dot(SKY_TEARS_PLACE.xyz, SKY_TEARS_PLACE.xyz) > 0.25;
    if (apart && foreground)
        return vec3(0.0);
    float spread = max(SKY_TEARS_PLACE.w, 0.05), inner = apart ? 0.8 * TEARS_CLUSTER_DIST.x : 0.0;
    vec2 lay = apart ? spread * vec2(TEARS_TRAIL_LONG, TEARS_TRAIL_THIN) : vec2(spread);
    vec3 M = apart ? SKY_TEARS_PLACE.xyz : SkyMoonDir();
    float c = dot(px.dir, M);
    if (M.z < -TEARS_SET_DEPTH * max(spread, 1.0) || c < cos(min(SkyTearsReach() * max(lay.x, lay.y), SKY_PI)))
        return vec3(0.0);
    vec3 right, up;
    if (apart)
    {
        right = normalize(cross(SKY_STAR_AXIS, M) + vec3(1e-5, 0.0, 0.0));
        up = cross(M, right);
    }
    else
        MoonBasis(M, right, up);
    vec2 f = vec2(dot(px.dir, right), dot(px.dir, up));
    // a wide swarm reaches where the plane would bend it: go by the angle there
    if (apart || spread != 1.0)
        f *= acos(clamp(c, -1.0, 1.0)) / max(length(f), 1e-5);
    float lf = length(f / lay);
    float seedDay = SkyTearsSeedDay();
    float shard = 0.0, mist = 0.0;
    int perCluster = max(int(TEARS_PER_CLUSTER), 1);
    float band = SkyTearsBand();
    for (int cl = 0; cl < int(TEARS_SHARDS) / perCluster; cl++)
    {
        float bearing, dist;
        SkyTearsCluster(cl, seedDay, bearing, dist);
        if (apart ? length(f / lay - vec2(cos(bearing), sin(bearing)) * max(dist - inner, 0.0)) > band + 0.5 * TEARS_ARC * dist + inner
                  : abs(lf - dist) > band)
            continue;
        for (int k = 0; k < perCluster; k++)
        {
            vec2 pos;
            float size, fi;
            vec4 h;
            SkyTearsShard(cl * perCluster + k, seedDay, pos, size, h, fi);
            if (!apart && SkyTearsNear(h) != foreground)
                continue;
            // with no disc to keep clear of they close up about their own middle
            pos *= lay * (apart ? max(1.0 - inner / max(length(pos), 1e-4), 0.0) : 1.0);
            vec2 q = f - pos;
            if (dot(q, q) > TEARS_MIST.x * TEARS_MIST.x * size * size)
                continue;
            float core, aura, d;
            SkyTearsShape(q, size, h, core, aura, d);
            // each shard sets on its own elevation, so the swarm sinks past the skyline piece by piece
            float shardFade = smoothstep(TEARS_SET_FADE.x, TEARS_SET_FADE.y, apart ? px.dir.z : M.z + pos.y);
            shard += (core + aura) * SkyTearsGlitter(px.time, fi) * shardFade;
            mist += (1.0 - smoothstep(0.0, TEARS_MIST.x * size, d)) * TEARS_MIST.y * shardFade;
        }
    }
    return (ApplyColorSpace(TEARS_SHARD_COL) * TEARS_SHARD_GAIN_HDR * shard + ApplyColorSpace(TEARS_MIST_COL) * mist) * SKY_TEARS_LIGHT;
}

/// The comet (SKY_COMET: active, progress, seed, brightness) on its flight (SkyCometPath), drawn on the sky's
/// tangent plane at its start so it does not stretch. The head burns hot enough to bloom; the trail is ionised air.
vec3 Comet(vec3 ds, SkyPixel px)
{
    if (SKY_COMET.x == 0.0)
        return vec3(0.0);
    float progress = SKY_COMET.y;
    if (progress <= 0.0 || progress >= 1.0)
        return vec3(0.0);
    float seed = SKY_COMET.z;
    vec2 start, head, dir;
    float scale;
    SkyCometPath(seed, progress, start, head, dir, scale);
    vec2 art = ArtLocal(ds, start);
    vec2 toUv = art - head;
    float tailLen = SkyCometTail(progress, scale);
    float along = clamp(dot(toUv, -dir), 0.0, tailLen);
    float d = length(art - (head - dir * along));
    float pa = px.pix * 5.0 / SKY_PI;
    float headR = max(COMET_HEAD.x * scale + COMET_HEAD.y, 1.2 * pa);
    float coreW = max(COMET_CORE.x * scale + COMET_CORE.y, 0.8 * pa);
    float headGlow = exp(-dot(toUv, toUv) / (headR * headR));
    // fast division can put along / tailLen a hair past 1 at the tail's end: pow of a negative is NaN
    float tailGlow = exp(-d * d / (coreW * coreW)) * pow(max(1.0 - along / max(tailLen, 0.001), 0.0), COMET_TAIL_CURVE_HDR);
    return (SkyCometTint(seed) * headGlow * COMET_HEAD_GAIN_HDR + ApplyColorSpace(COMET_TAIL_COL) * tailGlow * COMET_TAIL_GAIN_HDR)
         * SkyCometFade(seed, progress) * SKY_COMET.w;
}

#endif // CX_SE_NIGHT