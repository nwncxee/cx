//=============================================================================
//
// cx_se_cloudlib.glsl
//
// The volumetric cloud layer of the sky engine: a shell of air between
// a base and a top over a curved planet, filled from a weather map and two noise
// volumes and marched toward the eye, with the light marched toward the sun (or
// Selune).
// What grows in it: heaps (flat base, domed top, from small and low to tall),
// towers with a spreading anvil (storms), rolled layers, flat sheets, and torn
// scud under a storm's base. The weather map says where, a height curve of its
// own gives each kind its shape (CloudBase), and a look turns each up or off
// (CLOUD_HEAPS, CLOUD_TOWERS, CLOUD_ROLLS, CLOUD_SHEETS, CLOUD_SCUD).
// Shared by cx_se_cloud and cx_se_cloudr (the view, at half resolution,
// accumulated over frames) and cx_se_pano (a small panorama for the probe
// faces).
//
// What the weather (SKY_COVER, SKY_STORM, SKY_CLOUD_TINT) means here:
//   cover  how much of the sky is cloud. The weather map is equalised, so a
//          threshold of 1 - cover clouds that share of it; 0 is a sky with no
//          cloud at all, exactly.
//   storm  how dark and heavy: the deck sits lower, towers higher, scatters
//          less and absorbs more. Darkness comes from that, not from a palette.
//   tint   the day-fog colour, carried into the cloud body.
//
// Light: Beer-Lambert along a short march toward the light, three octaves of
// multiple scattering (Wrenninge 2013 / Hillaire 2016), a two-lobe phase so
// thin edges toward the sun glow silver, a two-stream term for the light that
// diffuses down through a thick deck, and the sky's own ambient from above
// with the ground's bounce below. Distant cloud fades into the air between
// (aerial perspective, off the sky-view LUT).
//
// Light of their own (off unless a profile sets it): the body glows by its
// density (CLOUD_GLOW, gathered in the cores by CLOUD_GLOW_CORE) and takes
// light from below the deck (CLOUD_UNDERLIGHT), dying up the layer and through
// the cloud above the base (CLOUD_UNDERLIGHT_FALL). Both are in display terms,
// added after the exposure, so a glow set for the day still reads at night;
// both are seen through the cloud in front like the light it scatters. Veins
// of light (VEINS) run through the body the same way: CloudVeins.
//=============================================================================

#ifndef CX_SE_CLOUDLIB
#define CX_SE_CLOUDLIB

#include "cx_se_luts.glsl"

uniform sampler3D skyDetail;
uniform sampler2D skyWeather;

// The layer's scales, drift and coverage knots are the profile's (CLOUD_*_KM, CLOUD_COVER_KNOTS). Keep the drift
// steady: the offset is speed x clock, so any live change to either would teleport the whole deck. The coverage
// knots are quantile-matched over this file's clouds.
// The march's cost: a sample's mip grows with distance (one level per CLOUD_LOD_KM, at most CLOUD_LOD_MAX), the fine
// volume erodes only within CLOUD_DETAIL_REACH_KM, the light march starts at CLOUD_LIGHT_STRIDE_KM and its strides
// grow, and a ray stops once CLOUD_OPAQUE of the light gets through. How many steps and taps: CloudCostNow.
const float CLOUD_LOD_KM = 8.0;
const float CLOUD_LOD_MAX = 3.0;
const float CLOUD_DETAIL_REACH_KM = 40.0;
const float CLOUD_LIGHT_STRIDE_KM = 0.03;
const float CLOUD_OPAQUE = 0.01;
const float CLOUD_LIGHT_FRONT = 0.4;    // how much of the view must still get through for a sample to be lit anew
const int CLOUD_UNDER_TAPS = 4;          // down to the base, for the light from below
const float CLOUD_FINE_TAP_KM = 0.25;   // the longest light tap that reads the detail
const float CLOUD_FINE_KM = 20.0;       // past here the light march reads no detail
const float CLOUD_HANG_KM = 0.9;        // km up into the layer over which the light from below fades
const float CLOUD_DECK_TAU = 24.0;      // the optical depth a closed deck comes to on the whole
const float CLOUD_EDGE_BLUR = 0.07;     // how much softer a cloud's edge is drawn for each km it is off
const int CLOUD_HALVINGS = 2;           // of a stride, to find the surface in it
const float CLOUD_PIXEL = 0.0022;   // rad a texel of the half-resolution view covers

// How much the clouds may cost, by SKY_CLOUD_QUALITY: 0 low, 1 the default, 2 high, 3 photo (a still taken at
// leisure). It buys strides across the layer, taps toward the light and how short the steps inside cloud are; the
// clouds stand in the same places at every level.

struct CloudCost
{
    int steps, taps;            // the view's strides through the layer, and each lit sample's taps toward the light
    float growth;               // how much longer each of those taps reaches than the one before: 2 km and more in all
    int panoSteps, panoTaps;    // the same for the probes' panorama
    float depth;                // the optical depth one step inside cloud takes, about
};

CloudCost CloudCostNow()
{
    if (SKY_CLOUD_QUALITY < 0.5)
        return CloudCost(40, 3, 5.0, 14, 2, 1.1);
    if (SKY_CLOUD_QUALITY < 1.5)
        return CloudCost(56, 4, 3.3, 18, 2, 0.75);
    if (SKY_CLOUD_QUALITY < 2.5)
        return CloudCost(112, 6, 2.15, 28, 3, 0.5);
    return CloudCost(224, 9, 1.65, 40, 4, 0.3);
}

struct SkyClouds
{
    float cover, storm;
    float base, top;        // km above the ground: the lowest base, and the top of the lowest cloud
    float lift;             // km a cloud's base may sit above `base` -- none once the deck closes
    float ext;              // extinction per km at density 1
    float albedo;
    float absorb;           // what a wet deck swallows per unit of optical depth, on top of scattering
    vec3 tint;
    float deck;             // km: how tall a common heap grows, and what a layer's thickness is a share of
    float low;              // km above the ground: where the lowest cloud hangs (scud, under the base)
    float need;             // the share of the map the forecast leaves clear: the threshold on its equalised fields
    float tower;            // how far the storm's towers have grown, 0..1
    float scud;             // and its torn scud
    float sag;              // km a layer's underside rolls, up and down
};

const float CLOUD_HEAP_TALLEST = 1.25;  // the tallest heap, in decks
const float CLOUD_HEAP_SLOPE = 0.38;    // how far above the forecast's threshold the map must stand for a heap's full height
const float CLOUD_SCUD_DROP = 0.32;     // km the scud hangs under the base
const float CLOUD_WALL_DROP = 0.2;      // km the deck sags under a storm's towers

/// How much of a cloud kind there is: `called` is what the weather calls for (0..1), `k` the look's column for that
/// kind (CLOUD_HEAPS, CLOUD_TOWERS, ...) -- 0 never, 1 as the weather says, 2 always.
float CloudKind(float called, float k)
{
    return k <= 1.0 ? called * k : mix(called, 1.0, SkySat(k - 1.0));
}

SkyClouds SkyCloudsNow()
{
    SkyClouds c;
    c.cover = SkyCover();
    c.storm = SkyStorm();
    c.base = mix(CLOUD_BASE_KM.x, CLOUD_BASE_KM.y, smoothstep(CLOUD_BASE_KM.w, 1.0, c.cover)) - CLOUD_BASE_KM.z * c.storm;
    c.deck = mix(CLOUD_DEPTH_KM.x, CLOUD_DEPTH_KM.y, c.cover);
    c.tower = CloudKind(smoothstep(CLOUD_TOWER_STORM.x, CLOUD_TOWER_STORM.y, c.storm), CLOUD_TOWERS);
    c.top = c.base + c.deck * CLOUD_HEAP_TALLEST + CLOUD_DEPTH_KM.z * c.tower;
    c.scud = CloudKind(smoothstep(0.35, 0.8, c.storm) * smoothstep(0.4, 0.8, c.cover), CLOUD_SCUD);
    c.sag = CLOUD_UNDULATE * c.deck * (1.0 + 0.6 * c.storm);
    c.low = max(c.base - max(CLOUD_SCUD_DROP * c.scud, 0.6 * c.sag + CLOUD_WALL_DROP * c.tower), 0.3 * c.base);
    float k = c.cover * 10.0;
    int i = min(int(k), 9);
    c.need = 1.0 - mix(CLOUD_COVER_KNOTS(i), CLOUD_COVER_KNOTS(i + 1), k - float(i));
    c.lift = CLOUD_LIFT_KM * (1.0 - smoothstep(CLOUD_LIFT_CLOSE.x, CLOUD_LIFT_CLOSE.y, c.cover));
    c.ext = mix(CLOUD_EXTINCTION.x, CLOUD_EXTINCTION.y, c.storm);
    c.albedo = mix(CLOUD_ALBEDO.x, CLOUD_ALBEDO.y, c.storm);
    c.absorb = mix(CLOUD_ABSORB.x, CLOUD_ABSORB.y, smoothstep(CLOUD_ABSORB.z, CLOUD_ABSORB.w, c.storm));
    c.tint = SkyCloudTint();
    return c;
}

/// How far a field of the weather map stands above what the forecast leaves clear, at one point: above 0 there is
/// cloud, more of it the further above. The fields are equalised (uniform 0..1), so a threshold of 1 - coverage clouds
/// about the forecast's share of the sky; a deck near total cover closes regardless.
float CloudCoverage(float field, SkyClouds c)
{
    return (field - 0.5) * (CLOUD_COVER_SPREAD / 0.9) + 0.5 - c.need
         + 0.35 * smoothstep(COVER_SEAL_START, 1.0, c.cover) - 0.3 * (1.0 - smoothstep(0.0, CLOUD_COVER_FADE_IN, c.cover));
}

/// Where a sample sits in the layer, carried from the base density to its detail erosion so the
/// second step does not redo the first's fetches.
struct CloudSample
{
    float d;        // the base density: weather, kind and shape, no detail yet
    float hf;       // height in the layer, 0 base .. 1 top
    vec3 q;         // the noise-domain point
    vec3 sgba;      // the shape volume's Worley octaves there (the detail's warp)
    float v;        // how far inside its cloud's surface the point lies, before the detail: 0 at the surface
    float hard;     // how fast the density climbs from the surface: heaps are crisp, layers and anvils soft
    float body;     // the density the cloud climbs to
    float heap;     // 1 in heaped cloud .. 0 in layers, anvils and scud: which detail its surface takes
};

/// The density `x` of the way from a cloud's surface to its body: heaps are crisp, the rest thickens gently.
float CloudRamp(float x, float heap) { x = SkySat(x); return mix(x * x * (3.0 - 2.0 * x), x, heap); }

/// Where `p` (km: over the ground, and above it) lies in the clouds' own field now: the wind has carried the field along
/// and turned it to lie with its streets, and it boils (SKY_CLOUD_FIELD, SKY_CLOUD_LEAN).
vec3 CloudField(vec3 p)
{
    vec4 f = SKY_CLOUD_FIELD;
    return vec3(f.x * p.x - f.y * p.y + f.z, f.y * p.x + f.x * p.y + f.w, p.z + SKY_CLOUD_LEAN.z);
}

/// The way the clouds' field runs, a world direction over the ground: `v` is one in the field.
vec2 CloudFieldToWorld(vec2 v)
{
    vec4 f = SKY_CLOUD_FIELD;
    return vec2(f.x * v.x + f.y * v.y, f.x * v.y - f.y * v.x);
}

/// The base density at a point: x, y = km over the map, z = km above the ground. Every kind of cloud is a surface: a
/// field of the weather map says how much cloud there is at that point of the map, and the kind's own height curve
/// takes from it going up -- a heap's narrows to a dome over a flat base, a tower's spreads again into its anvil, a
/// layer's is a slab with a rolling underside. What is left is how far inside the cloud the point lies (`v`); the 3D
/// noise moves the surface in and out, and the density climbs from it. The nearest kind wins, so kinds merge where
/// they meet. Enough on its own for far light taps and empty-space tests.
CloudSample CloudBase(vec3 p, SkyClouds c, float lod)
{
    CloudSample o;
    o.d = 0.0;
    o.v = -9.0;
    o.hard = 1.0;
    o.body = 0.0;
    o.heap = 0.0;
    o.sgba = vec3(0.0);
    float thick = c.top - c.base;
    float h = p.z - c.base;
    o.hf = h / thick;
    if (p.z <= c.low || o.hf >= 1.0 + c.lift / thick)
        return o;
    vec3 q = CloudField(p);
    q.xy += SKY_CLOUD_LEAN.xy * (o.hf * CLOUD_SHEAR);   // shear: the tops run ahead of the bases
    o.q = q;
    vec4 w = textureLod(skyWeather, q.xy / CLOUD_WEATHER_KM, 0.0);
    // this cloud's own base, somewhere above the layer's: the whole column rides up, top and all
    h -= smoothstep(WEATHER_LIFT.x, WEATHER_LIFT.y, w.b) * c.lift;
    o.hf = h / thick;

    // which kinds this part of the map grows: 0 flat layers .. 1 heaps
    float type = SkySat(w.b * CLOUD_TYPE.x + CLOUD_TYPE.y - CLOUD_TYPE.z * smoothstep(CLOUD_TYPE_FLATTEN, 1.0, c.cover)
                        + CLOUD_TYPE.w * c.storm);
    float heaps = CloudKind(smoothstep(0.35, 0.6, type), CLOUD_HEAPS);
    float rolls = CloudKind(smoothstep(0.1, 0.35, type) * (1.0 - smoothstep(0.55, 0.8, type)), CLOUD_ROLLS);
    float sheets = CloudKind(1.0 - smoothstep(0.15, 0.4, type), CLOUD_SHEETS);
    float layers = max(rolls, sheets);
    float rolled = rolls / max(rolls + sheets, 1e-3) * (1.0 - smoothstep(COVER_SEAL_START, 1.0, c.cover));

    // heaps: flat base, steep sides, a dome; a small cell of the map stays a small, low cloud
    float field = mix(w.g, w.r, CLOUD_FIELD_MIX);
    float cov = CloudCoverage(field, c);
    // as tall as the map lets it and as it is broad: a narrow heap is a low one, never a stalk
    float grow = mix(0.45, CLOUD_HEAP_TALLEST, w.a * w.a) * mix(0.45, 1.0, SkySat(cov / 0.4)) * c.deck;
    float y = max(h / grow - CLOUD_CUMULUS.y, 0.0) / (1.0 - CLOUD_CUMULUS.y);
    float vh = min(cov / CLOUD_HEAP_SLOPE, 1.05) - pow(y, 1.25) - (1.0 - heaps) * 1.3;
    // towers: a column that leans in a little, then the anvil spreads over it
    float vt = -2.0, yt = h / thick, core = w.a - 1.0 + mix(0.02, 0.36, c.cover);
    if (c.tower > 0.0)
        vt = min(core / 0.22, 1.2) - 0.45 * smoothstep(0.0, 0.6, yt)
           + 1.5 * CLOUD_ANVIL * smoothstep(0.62, 0.86, yt) - 4.0 * smoothstep(0.93, 1.03, yt) - (1.0 - c.tower * smoothstep(0.05, 0.4, c.cover)) * 1.6;
    // layers: a slab as thick as the map says
    float sl = CloudCoverage(w.g, c);
    float vl = min(sl / 0.2, 1.3) - (1.0 - layers) * 1.6;
    // torn scud under the base, off the heaps' small cells
    float vs = -2.0;
    if (c.scud > 0.0 && h < 0.25)
    {
        float ys = (h + 0.1) / 0.22;
        vs = (w.r - 0.45) * 1.6 - ys * ys - (1.0 - c.scud);
    }
    // nothing the noise could still bring up to the surface: no volume fetch
    float reach = max(max(vh, vt), max(vl, vs));
    if (reach <= -0.6)
        return o;

    vec4 s = textureLod(skyShape, q / CLOUD_SHAPE_KM, lod);
    o.sgba = s.gba;
    float lumps = (s.b * 0.65 + s.a * 0.35 - 0.475) * 1.7 * CLOUD_BILLOWS;
    // the underside rolls and hangs in lumps instead of lying flat: a layer's always, a heap's as the storm grows
    float roll = clamp((s.r - 0.55) * 0.8 + (s.b - 0.47) * 0.9 + (s.a - 0.47) * 0.8, -0.6, 0.6) * c.sag
               + CLOUD_WALL_DROP * c.tower * smoothstep(-0.12, 0.06, core);
    // (the noise moves a surface; it does not strew crumbs through the clear air about it)
    vh += (lumps * 1.3 + (s.r - 0.5) * 0.35) * smoothstep(-0.45, 0.1, vh);
    vt += ((s.g * 0.5 + s.b * 0.5 - 0.475) * 2.2 * CLOUD_BILLOWS + (s.r - 0.5) * 0.3) * smoothstep(-0.45, 0.1, vt);
    float torn = 1.0 + 4.0 * c.storm;   // a storm's base is no floor: it frays over some hundred metres
    float hl = h + roll;
    float slab = CLOUD_STRATUS.z * c.deck * (0.35 + 0.75 * w.g + 0.6 * s.r);
    float yl = hl / slab;
    vl += (s.r - 0.5) * mix(0.5, 0.9, rolled) + lumps * 0.5 * rolled
        - 1.6 * smoothstep(CLOUD_STRATUS.y / CLOUD_STRATUS.z, 1.0, yl) - max(yl - 1.0, 0.0) * 3.0
        - 1.5 * (1.0 - smoothstep(0.0, CLOUD_STRATUS.x / CLOUD_STRATUS.z * torn, yl));
    vs += (s.r - 0.6) * 1.6 + lumps;
    // the flat base of heaps and towers
    float floorAt = (h + roll * c.storm) / max(CLOUD_CUMULUS.x * c.deck * torn, 1e-3);
    float foot = 1.3 * (1.0 - SkySat(floorAt + lumps * 0.6)) + max(-floorAt, 0.0);
    vh -= foot;
    vt -= foot;

    float vu = max(vh, vt), vf = max(vl, vs);
    o.v = max(vu, vf);
    o.heap = mix(0.6 * rolled * (vl > vs ? 1.0 : 0.0), vt > vh ? 1.0 - 0.7 * smoothstep(0.65, 0.85, yt) : 1.0, smoothstep(-0.25, 0.25, vu - vf));
    o.hard = mix(1.3, mix(6.0, 2.5, c.storm), o.heap);
    o.body = mix((0.25 + 0.5 * s.g) * mix(0.4, 1.0, smoothstep(0.05, 0.5, w.g)), 1.0, o.heap) * mix(1.0, CLOUD_STORM_DENSITY, c.storm);
    o.d = CloudRamp(o.v * o.hard, o.heap) * o.body;
    return o;
}

/// How deep the detail cuts: all of CLOUD_EROSION into heaps and a storm's torn deck, less into a calm sheet.
float CloudFray(CloudSample o, SkyClouds c) { return mix(0.6 + 0.4 * c.storm, 1.0, o.heap); }

/// A base sample's surface cut back by the fine volume: curled wisps at the base and in thin cloud, billows on the
/// heaps' sides and tops. `lod` is the fine volume's own.
float CloudDetail(CloudSample o, SkyClouds c, float lod)
{
    vec4 n = textureLod(skyDetail, o.q / CLOUD_DETAIL_KM + o.sgba * CLOUD_DETAIL_WARP, lod);
    float billow = n.r * 0.65 + n.g * 0.35, wisp = n.b * 0.65 + n.a * 0.35;
    float m = mix(wisp, billow, o.heap * SkySat(o.hf * CLOUD_DETAIL_FLIP + 0.15));
    // here a smooth swelling, there a crumbled one, as the larger lumps go: one even grain all over reads as beads
    float rough = mix(1.0, SkySat(o.sgba.z * 2.2 - 0.45) * 1.4, o.heap);
    return CloudRamp((o.v - mix(0.5, 1.0 - m, rough) * CLOUD_EROSION * CloudFray(o, c)) * o.hard, o.heap) * o.body;
}

/// What the detail leaves of a base sample on average, blurred over `soft` (in `v`): the density of a far, wide light
/// tap, which does not read the fine volume and must not print a sharp edge on what it shades.
float CloudMean(CloudSample o, SkyClouds c, float soft)
{
    float edge = 1.0 / o.hard + soft;
    return CloudRamp((o.v - 0.5 * CLOUD_EROSION * CloudFray(o, c) + 0.5 * soft) / edge, o.heap) * o.body;
}

/// The optical depth from `p` toward the light at unit `Ld`: taps on a growing stride (`growth`) from a few tens of
/// metres to a couple of kilometres, so one mass shades another. With `fine` the short ones see the detail, so its
/// bumps shade each other; the long ones each stand for the air about them, and are blurred by as much.
float CloudShade(vec3 p, vec3 Ld, SkyClouds c, float lod, int taps, float growth, bool fine)
{
    float tau = 0.0, ls = CLOUD_LIGHT_STRIDE_KM, at = 0.0;
    for (int j = 0; j < taps; j++)
    {
        vec3 pl = p + Ld * (at + 0.5 * ls);
        if (pl.z > c.top + c.lift)
            break;
        CloudSample cs = CloudBase(pl, c, lod + max(log2(ls / 0.09), 0.0));
        if (!fine || ls > CLOUD_FINE_TAP_KM)
            tau += CloudMean(cs, c, ls * mix(0.7, 1.3, cs.heap)) * ls;
        else if (cs.d > 0.0)
            tau += CloudDetail(cs, c, lod + log2(ls / CLOUD_LIGHT_STRIDE_KM)) * ls;
        at += ls;
        ls *= growth;
    }
    return tau * c.ext;
}

/// How much of a far light's own beam (the sun's, Selune's; unit `Ld` toward it) comes through the clouds to `p` (x, y =
/// km over the map, z = km above the ground), 0..1: what a cloud's shadow on the ground or a shaft of light in the air
/// takes. `taps` base-density samples and no detail, closest together low in the layer, where most cloud is: 6 are
/// enough for a shadow under a high sun, 10 for a low one.
float CloudSunThrough(vec3 p, vec3 Ld, SkyClouds c, int taps)
{
    if (c.cover <= 0.001)
        return 1.0;
    float up = max(Ld.z, 0.05);
    float from = max(c.low - p.z, 0.0) / up, len = (c.top + c.lift - p.z) / up - from;
    if (len <= 0.0)
        return 1.0;
    float tau = 0.0;
    for (int j = 0; j < taps; j++)
    {
        float a = float(j) / float(taps), b = float(j + 1) / float(taps), m = 0.5 * (a + b);
        float dt = (b * sqrt(b) - a * sqrt(a)) * len;
        tau += CloudMean(CloudBase(p + Ld * (from + m * sqrt(m) * len), c, 1.0), c, 0.4) * dt;
    }
    return exp(-tau * c.ext);
}

/// The far light the clouds throw shadows from now (unit `Ld` toward it) -- the one that lights them (CloudMarchFar) --
/// and how much of it there is to take: 0 as it rises, sets, or hands over to the other.
float CloudShadeLight(out vec3 Ld)
{
    vec3 S = SkySunDir();
    bool sun = S.z > -CLOUD_SUN_KEY;
    Ld = sun ? S : SkyMoonDir();
    float up = smoothstep(0.0, 0.08, Ld.z);
    return sun ? up : MoonVisible() ? up * smoothstep(CLOUD_SUN_KEY, CLOUD_SUN_KEY + 0.08, -SkySunElev()) : 0.0;
}

// The map of that light under the clouds (skyShade, cx_se_shade): this many km across, centred on the eye to the whole
// texel -- so it holds still as the eye moves -- at sea level: a point in the air reads the texel its light comes down to.
const float CLOUD_SHADE_KM = 64.0;
const float CLOUD_SHADE_SIDE = 256.0;
vec2 CloudShadeMid() { float s = CLOUD_SHADE_KM / CLOUD_SHADE_SIDE; return floor(cxEye.xy * 0.001 / s) * s; }

/// Whether the clouds carry light of their own (CLOUD_GLOW, CLOUD_UNDERLIGHT, VEINS): one test, the same for every pixel.
bool CloudLit() { return CLOUD_GLOW > 0.0 || CLOUD_UNDERLIGHT > 0.0 || VEINS > 0.0; }

/// Gradient noise and its gradient (value, d/dx, d/dy, d/dz), the value about -1..1 (Quilez's analytic form). The
/// veins' field: its zero sheets are the veins, and the gradient turns |value| into a distance to them.
vec4 CloudVeinNoise(vec3 x)
{
    ivec3 i = ivec3(floor(x));
    vec3 f = fract(x);
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    vec3 du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    vec3 ga = SkyHash3(i) * 2.0 - 1.0;
    vec3 gb = SkyHash3(i + ivec3(1, 0, 0)) * 2.0 - 1.0;
    vec3 gc = SkyHash3(i + ivec3(0, 1, 0)) * 2.0 - 1.0;
    vec3 gd = SkyHash3(i + ivec3(1, 1, 0)) * 2.0 - 1.0;
    vec3 ge = SkyHash3(i + ivec3(0, 0, 1)) * 2.0 - 1.0;
    vec3 gf = SkyHash3(i + ivec3(1, 0, 1)) * 2.0 - 1.0;
    vec3 gg = SkyHash3(i + ivec3(0, 1, 1)) * 2.0 - 1.0;
    vec3 gh = SkyHash3(i + ivec3(1, 1, 1)) * 2.0 - 1.0;
    float va = dot(ga, f);
    float vb = dot(gb, f - vec3(1.0, 0.0, 0.0));
    float vc = dot(gc, f - vec3(0.0, 1.0, 0.0));
    float vd = dot(gd, f - vec3(1.0, 1.0, 0.0));
    float ve = dot(ge, f - vec3(0.0, 0.0, 1.0));
    float vf = dot(gf, f - vec3(1.0, 0.0, 1.0));
    float vg = dot(gg, f - vec3(0.0, 1.0, 1.0));
    float vh = dot(gh, f - vec3(1.0, 1.0, 1.0));
    float k1 = vb - va, k2 = vc - va, k3 = ve - va, k4 = va - vb - vc + vd;
    float k5 = va - vc - ve + vg, k6 = va - vb - ve + vf, k7 = -va + vb + vc - vd + ve - vf - vg + vh;
    vec3 g1 = gb - ga, g2 = gc - ga, g3 = ge - ga, g4 = ga - gb - gc + gd;
    vec3 g5 = ga - gc - ge + gg, g6 = ga - gb - ge + gf, g7 = -ga + gb + gc - gd + ge - gf - gg + gh;
    float v = va + k1 * u.x + k2 * u.y + k3 * u.z + k4 * u.x * u.y + k5 * u.y * u.z + k6 * u.z * u.x
            + k7 * u.x * u.y * u.z;
    vec3 d = ga + g1 * u.x + g2 * u.y + g3 * u.z + g4 * u.x * u.y + g5 * u.y * u.z + g6 * u.z * u.x
           + g7 * u.x * u.y * u.z
           + du * vec3(k1 + k4 * u.y + k6 * u.z + k7 * u.y * u.z,
                       k2 + k5 * u.z + k4 * u.x + k7 * u.z * u.x,
                       k3 + k6 * u.x + k5 * u.y + k7 * u.x * u.y);
    return vec4(v, d);
}

// The veins' fixed shape: how far the cloud's shape volume bends them (noise units), the way the web creeps (mostly up
// through the cloud, so from below it crawls in place), the finer cracks' frequency over the rivers', how far from a
// river they reach and how far its halo spreads (noise units), and a texel of the half-resolution view (rad), which a
// vein is never drawn thinner than.
const float VEIN_WARP = 0.9;
const vec3 VEIN_CREEP_DIR = vec3(0.28, 0.16, -0.95);
const float VEIN_FINE = 2.31;
const float VEIN_FINE_REACH = 0.22;
const float VEIN_HALO_REACH = 0.2;
const float VEIN_PIXEL = 0.003;

/// The veins at one cloud sample (VEINS_*, off unless VEINS > 0), display-linear. A vein is where a gradient noise
/// crosses zero, riding with the cloud (its noise point, wind and boil included) and bent by its shape volume, so the
/// web wraps its lumps; finer cracks branch off near it. The vein itself is a thin sheet of light: `line` is what it
/// gives per km of the ray, so a ray that crosses it square sees VEINS of its colour and one that runs along it where it
/// folds away from the eye sees far more -- the bright lines are its folds, as cracks in a crust are. Its width is a true
/// distance (the value over its gradient), widened to what the sample covers (the step along the ray, a texel across
/// it) with its light kept, so a far vein dims instead of breaking up. The glow it spreads into the cloud about it is
/// the return value, light the cloud shows as its own. `dens` is the density over the storm's, `t` and `dt` the
/// sample's distance and step (km), `col` and `hot` the decoded colours.
vec3 CloudVeins(CloudSample cs, float dens, float t, float dt, vec3 col, vec3 hot, out vec3 line)
{
    line = vec3(0.0);
    float gather = pow(SkySat(dens), VEINS_GATHER.x) * exp(-VEINS_GATHER.y * SkySat(cs.hf));
    if (gather < 1e-3)
        return vec3(0.0);
    float time = SKY_TIME;
    vec3 x = cs.q / VEINS_SCALE + (cs.sgba - 0.5) * VEIN_WARP
           + VEIN_CREEP_DIR * (time * VEINS_CREEP * 0.001 / VEINS_SCALE);
    vec4 n1 = CloudVeinNoise(x);
    vec4 n2 = CloudVeinNoise(x * VEIN_FINE + vec3(4.7, 1.9, 8.3));
    float d1 = abs(n1.x) / max(length(n1.yzw), 0.2);
    float d2 = abs(n2.x) / (max(length(n2.yzw), 0.2) * VEIN_FINE);
    float foot = max(0.5 * dt, t * VEIN_PIXEL) / VEINS_SCALE;
    float w1 = max(VEINS_WIDTH, foot), w2 = max(0.6 * VEINS_WIDTH, foot);
    // per km: a square crossing of the main vein's profile adds up to 1
    float core = (exp(-(d1 * d1) / (w1 * w1)) / w1
                  + 0.6 * exp(-(d2 * d2) / (w2 * w2)) / w2 * exp(-d1 / VEIN_FINE_REACH)) / (1.7725 * VEINS_SCALE);
    float halo = VEINS_HALO * 0.5 * exp(-d1 / VEIN_HALO_REACH);
    // some runs burn hotter than others: the cloud's own shape octaves pick which
    float heat = SkySat(1.8 * cs.sgba.y - 0.45);
    core *= 0.35 + 0.65 * heat;
    // the beat runs along the web: each place on its own phase, set by where it is
    float phase = dot(x, vec3(0.43, 0.31, 0.57)) + 1.7 * cs.sgba.x;
    float beat = 1.0 - VEINS_PULSE.y * (0.5 + 0.5 * sin(6.2831853 * (fract(VEINS_PULSE.x * time) - phase)));
    // a nervous web: patches flash up and die as a coarse noise runs through time, the rest held dim
    if (VEINS_FLICKER > 0.0)
    {
        float a = CloudVeinNoise(x * 0.55 + vec3(13.1, 7.3, time * 2.7)).x;
        beat *= mix(1.0, 0.12 + 3.2 * smoothstep(0.12, 0.5, a), VEINS_FLICKER);
    }
    float k = VEINS * gather * beat;
    line = mix(col, hot, SkySat(core * dt * heat)) * (core * k);
    return col * (halo * k);
}


/// A closed deck at night takes the scud palette (NIGHT_SCUD_* and STORM_SCUD_*): near-black masses, muted grey-green runs -- blue-cyan and blacker in a thunderstorm.
/// The volume's own light picks mass from run, so the grade keeps its structure.
vec3 ScudGrade(vec3 cloud, float cover, float storm, float night)
{
    if (night <= 0.0)
        return cloud;
    float deck = smoothstep(COVER_CLOSE_START, COVER_CLOSE_FULL, cover) * night * NIGHT_SCUD_STRENGTH;
    if (deck <= 0.0)
        return cloud;
    float thunder = smoothstep(THUNDER_MIX.x, THUNDER_MIX.y, storm);
    vec3 lo = ApplyColorSpace(mix(NIGHT_SCUD_LO, STORM_SCUD_LO, thunder));
    vec3 hi = ApplyColorSpace(mix(NIGHT_SCUD_HI, STORM_SCUD_HI, thunder));
    float t = SkySat(sqrt(SkyLuma(cloud) / max(SkyLuma(hi), 1e-5)));
    return mix(cloud, mix(lo, hi, t), deck);
}

/// What the dome keeps at night of a cloud's own light toward `dir`: NIGHT_CLOUD_LIGHT, all of it within
/// NIGHT_CLOUD_RIM of Selune.
float CloudNightKeep(vec3 dir)
{
    float rim = smoothstep(cos(NIGHT_CLOUD_RIM), 1.0, dot(dir, SkyMoonDir()));
    return mix(NIGHT_CLOUD_LIGHT, 1.0, rim);
}

/// The two-lobe phase: a strong forward peak (the silver lining toward the sun) over a soft back lobe.
float CloudPhase(float c, float k)
{
    return mix(SkyHg(c, CLOUD_PHASE.x * k), SkyHg(c, CLOUD_PHASE.y * k), CLOUD_PHASE.z);
}

/// The height above the ground (km) `t` km along a ray from radius `r0` at cos(zenith) `mu`.
float SkyHeightAt(float r0, float mu, float t) { return sqrt(r0 * r0 + t * t + 2.0 * r0 * mu * t) - SKY_RG; }

/// The point `t` km along a view ray: x, y = km over the map, z = km above the ground.
vec3 CloudAt(float r0, float mu, vec3 dir, float t) { return vec3(cxEye.xy * 0.001 + dir.xy * t, SkyHeightAt(r0, mu, t)); }

/// The shape volume's level `t` km off: as fine as the view can show, and no finer -- the detail volume has the rest.
/// `coarse` = levels more, for a caller that sees less.
float CloudLod(float t, float coarse) { return clamp(log2(1.0 + t / CLOUD_LOD_KM) + coarse, 0.0, CLOUD_LOD_MAX); }

const float CURTAIN_FROM_KM = 1.0;      // nearer than this the falling rain is the world's own
const float CURTAIN_TO_KM = 45.0;

/// The rain, snow and dust that hang under the clouds they fall from (SKY_PRECIP, CLOUD_CURTAINS), toward `dir`: rgb
/// its light, exposed and premultiplied, a how much of what lies behind it hides, `km` about how far off it is (0 where
/// there is none). It falls where the map's cloud stands thickest, from more of it the harder it falls, slanted back
/// up the wind that carries the cloud on, and a light fall dries up before it reaches the ground.
vec4 CloudCurtains(vec3 dir, float jitter, SkyClouds c, int steps, out float km)
{
    km = 0.0;
    float falls = (SKY_PRECIP.x + SKY_PRECIP.y + SKY_PRECIP.z) * CLOUD_CURTAINS;
    float r0 = SkyEyeR(), mu = dir.z;
    if (falls <= 0.0 || mu < -0.03 || mu > 0.9)
        return vec4(0.0);
    float t1 = min(SkyRaySphere(r0, mu, SKY_RG + c.base), CURTAIN_TO_KM);
    if (t1 <= CURTAIN_FROM_KM)
        return vec4(0.0);
    float heavy = SkySat(max(SKY_PRECIP.x, max(SKY_PRECIP.y, SKY_PRECIP.z)));
    float grow = pow(t1 / CURTAIN_FROM_KM, 1.0 / float(steps)) - 1.0;
    vec2 lean = CloudFieldToWorld(SKY_CLOUD_LEAN.xy) * SKY_PRECIP.w;
    // rain is a grey veil; snow is whiter and closes in sooner; dust is the ground's own colour
    vec3 kind = SKY_PRECIP.xyz / max(SKY_PRECIP.x + SKY_PRECIP.y + SKY_PRECIP.z, 1e-3);
    float ext = dot(kind, vec3(0.42, 0.42, 0.3)) * falls;
    vec3 body = vec3(0.3, 0.34, 0.4) * kind.x + vec3(0.95) * kind.y + vec3(0.86, 0.64, 0.42) * kind.z;
    vec3 lit = body * SkyConst(SKYC_AMBIENT).rgb / SKY_PI * mix(1.0, 0.55, c.storm);
    vec3 air = SkyUnderDeck(SkyViewRadiance(dir)), sum = vec3(0.0);
    float T = 1.0, w = 0.0, hidden = 0.0, t = CURTAIN_FROM_KM * (1.0 + grow * jitter);
    for (int i = 0; i < steps && T > 0.02; i++)
    {
        float dt = t * grow;
        vec3 p = CloudAt(r0, mu, dir, t);
        if (p.z >= c.base)
            break;
        vec2 q = CloudField(vec3(p.xy + lean * (c.base - p.z), 0.0)).xy / CLOUD_WEATHER_KM;
        vec4 m = textureLod(skyWeather, q, clamp(log2(dt * 1024.0 / CLOUD_WEATHER_KM) - 1.0, 0.0, 5.0));
        float thick = 0.55 * mix(m.g, m.r, CLOUD_FIELD_MIX) + 0.45 * m.a;
        float d = smoothstep(0.72 - 0.55 * heavy, 0.95 - 0.35 * heavy, thick) * smoothstep(0.0, 0.25, CloudCoverage(mix(m.g, m.r, CLOUD_FIELD_MIX), c) + 0.1);
        // shafts within it, each running down its own line of fall
        d *= 0.12 + 1.9 * smoothstep(0.3, 0.75, textureLod(skyWeather, q * 5.3 + 0.37, clamp(log2(dt * 5.3 * 1024.0 / CLOUD_WEATHER_KM) - 1.0, 0.0, 3.0)).r);
        d *= mix(smoothstep(0.0, 0.6, p.z / c.base), 1.0, smoothstep(0.1, 0.5, heavy)) * smoothstep(CURTAIN_FROM_KM, 2.5 * CURTAIN_FROM_KM, t);
        if (d > 0.0)
        {
            float Tr = exp(-d * ext * dt), a = T * (1.0 - Tr), tap = exp(-t / (0.6 * CLOUD_AP_KM / SkyMieScale()));
            sum += a * mix(air, lit, 0.35 + 0.65 * tap);
            w += a * t;
            hidden += a;
            T *= Tr;
        }
        t += dt;
    }
    float ends = 1.0 - T;
    km = hidden > 1e-3 ? w / hidden : 0.0;
    return vec4(sum * SkyConst(SKYC_FRAME).x, ends);
}

// Whether the march can light the clouds with the extra suns. The view's march is built both ways (cx_se_cloud and
// cx_se_cloudsun) and one of them runs: the code alone, on or off, would double what the clouds cost under one sun.
#ifndef CLOUD_SUNS
#define CLOUD_SUNS 1
#endif

/// March one view ray through the layer. rgb = light scattered toward the eye, already faded into the air in
/// front and EXPOSED (display-linear, SKYC_FRAME's exposure): relative radiance at night is ~1e-6, under a half
/// float's normal range, where it keeps a few dozen steps -- grain once the dome exposes it. a = transmittance.
/// `far` = how far off the cloud it shows is, km (0 where it shows none).
vec4 CloudMarchDeck(vec3 dir, float jitter, int steps, int lightSteps, out float far)
{
    far = 0.0;
    SkyClouds c = SkyCloudsNow();
    if (c.cover <= 0.001 || dir.z < -0.03)
        return vec4(0.0, 0.0, 0.0, 1.0);
    float r0 = SkyEyeR(), mu = dir.z;
    float t0 = max(SkyRaySphere(r0, mu, SKY_RG + c.low), 0.0);
    float t1 = min(SkyRaySphere(r0, mu, SKY_RG + c.top + c.lift), CLOUD_MAX_KM);
    if (t1 <= t0)
        return vec4(0.0, 0.0, 0.0, 1.0);

    // The key light: the sun while it still reaches the layer, then Selune.
    vec3 S = SkySunDir(), M = SkyMoonDir();
    bool sunKey = S.z > -CLOUD_SUN_KEY;
    vec3 Ld = sunKey ? S : M;
    vec3 E = sunKey ? SkySunIllum() : SkyMoonIllum();
    // a storm's own anvils and veils stand between the sun and all of it: a break in the deck is lit, not dazzling
    E *= 1.0 - 0.7 * c.storm * smoothstep(0.5, 0.9, c.cover);
    float cosT = dot(dir, Ld);
    float ph0 = CloudPhase(cosT, 1.0), ph1 = CloudPhase(cosT, 0.5), ph2 = CloudPhase(cosT, 0.25);
    vec3 ambIrr = SkyConst(SKYC_AMBIENT).rgb;
    vec3 amb = ambIrr / SKY_PI;
    // what the ground sends up: the sun and sky on 30% albedo -- under a closed deck the ground is in
    // the deck's own shadow, darker the wetter the deck
    float groundLit = (1.0 - CLOUD_GROUND_SHADE.x * SkyDeckClosed()) * mix(1.0, CLOUD_GROUND_SHADE.y, c.storm);
    vec3 bounce = (SkyConst(SKYC_SUN_EYE).rgb * max(S.z, 0.0) + SkyConst(SKYC_AMBIENT).rgb)
                * (SKY_GROUND_ALBEDO / SKY_PI) * (1.0 - 0.5 * c.cover) * groundLit * CLOUD_BOUNCE;

#if CLOUD_SUNS
    // the extra suns (SUN2 .. SUN4): each lights the cloud beside the key light, with a light march of its own
    int suns = 0;
    vec3 sunL[SUN_MORE], sunE[SUN_MORE], sunPh[SUN_MORE];
    float sunTau[SUN_MORE];
    if (SunMoreAny())
        for (int k = 0; k < SUN_MORE; k++)
        {
            vec3 D = SunMoreGain(k) > 0.0 ? SunMoreDir(k) : vec3(0.0, 0.0, -1.0);
            if (D.z <= -CLOUD_SUN_KEY)
                continue;
            float ct = dot(dir, D);
            sunL[suns] = D;
            sunE[suns] = SunMoreIllum(k) * (1.0 - 0.7 * c.storm * smoothstep(0.5, 0.9, c.cover));
            // a softer peak than the key light's: its own march is too coarse for the thin bright rims that would draw
            sunPh[suns] = vec3(CloudPhase(ct, 0.6), CloudPhase(ct, 0.4), CloudPhase(ct, 0.25));
            sunTau[suns] = 0.0;
            bounce += SkyConst(SKYC_SUN_MORE + k).rgb * max(D.z, 0.0)
                    * (SKY_GROUND_ALBEDO / SKY_PI) * (1.0 - 0.5 * c.cover) * groundLit * CLOUD_BOUNCE;
            suns++;
        }
#endif

    // light of the clouds' own, display-linear: off (a cheap test per sample) unless the profile sets it
    bool lit = CloudLit();
    vec3 glow = vec3(0.0), under = vec3(0.0), Esum = vec3(0.0), veinCol = vec3(0.0), veinHot = vec3(0.0);
    if (lit)
    {
        glow = ApplyColorSpace(CLOUD_GLOW_COL) * CLOUD_GLOW;
        under = ApplyColorSpace(CLOUD_UNDERLIGHT_COL) * CLOUD_UNDERLIGHT;
        veinCol = ApplyColorSpace(VEINS_COL);
        veinHot = ApplyColorSpace(VEINS_HOT);
    }
    float dense = mix(1.0, CLOUD_STORM_DENSITY, c.storm);
    float closed = SkyDeckClosed();

    CloudCost cost = CloudCostNow();
    // the panorama's texels are several times the view's: it reads the volumes a level or two down
    float coarse = steps <= cost.panoSteps ? 1.0 : 0.0;
    // The stride grows with the distance, as what a pixel covers does. Every ray takes the same strides through clear
    // air -- each a probe of the base density, which stops at the weather map where nothing grows -- so no cloud is
    // found on one march and missed on the next (a coarser stride over empty air would: the history keeps that
    // hit-or-miss as streaks along the rows). Where a probe lands in cloud, the ray goes back to the surface it
    // passed (halving the stride), and on from there by the density: short steps at a hard edge, long ones in haze.
    float grow = pow(t1 / max(t0, 0.05), 1.0 / float(steps)) - 1.0;
    float T = 1.0, tw = 0.0, wsum = 0.0;
    vec3 Lsum = vec3(0.0);
    float t = max(t0, 0.05) * (1.0 + grow * jitter), clear = t0, tau = -1.0, shut = 0.0;
    CloudSample cs;
    // Three loops, not one with branches: rays that travel together then probe, close in and shade together
    int left = steps * 2;
    while (left > 0 && t < t1 && T >= CLOUD_OPAQUE)
    {
        // through clear air to the first probe that lands in cloud
        cs.d = 0.0;
        for (; left > 0 && t < t1; left--)
        {
            cs = CloudBase(CloudAt(r0, mu, dir, t), c, CloudLod(t, coarse));
            if (cs.d > 0.0)
                break;
            clear = t;
            t += t * grow;
        }
        if (cs.d <= 0.0)
            break;
        // back to the surface
        float a = clear;
        for (int j = 0; j < CLOUD_HALVINGS; j++)
        {
            float m = 0.5 * (a + t);
            if (CloudBase(CloudAt(r0, mu, dir, m), c, CloudLod(m, coarse)).d > 0.0)
                t = m;
            else
                a = m;
        }
        t += (t - a) * jitter;
        // and on through the cloud until it ends or nothing more shows through it
        for (; left > 0 && t < t1 && T >= CLOUD_OPAQUE; left--)
        {
            float wide = t * grow, dt = wide;
            vec3 p = CloudAt(r0, mu, dir, t);
            float h = p.z, lod = CloudLod(t, coarse);
            cs = CloudBase(p, c, lod);
            if (cs.d <= 0.0)
            {
                clear = t;
                t += dt;
                break;
            }
            float dlod = clamp(log2(max(t * CLOUD_PIXEL, 0.12 * wide) / CLOUD_DETAIL_KM * 128.0) + coarse, 0.0, 4.0);
            // an edge no narrower than the texels that sample it, or it would hop from one to the next as the view turns
            cs.hard /= 1.0 + cs.hard * t * CLOUD_EDGE_BLUR;
            float d = t < CLOUD_DETAIL_REACH_KM ? CloudDetail(cs, c, dlod) : CloudMean(cs, c, 0.0);
            dt = d > 0.0 ? clamp(cost.depth * (1.0 + c.storm) / (d * c.ext), wide / 10.0,
                                 wide / mix(1.5, mix(4.0, 3.5, c.storm), cs.heap)) : wide / 4.0;
            if (d > 0.0)
            {
                float se = d * c.ext;
                // the light is looked for where it shows: the first samples carry the picture, and what lies behind them
                // takes the last one's. A far cloud, or one with no detail to speak of, needs no fine taps
                bool front = T > CLOUD_LIGHT_FRONT || tau < 0.0;
                if (front)
                    tau = CloudShade(p, Ld, c, dlod, lightSteps, lightSteps == cost.taps ? cost.growth : 3.4,
                                     cs.heap > 0.15 && t < CLOUD_FINE_KM);
                // in a closed deck light wanders sideways as far as down: thin and thick places even out
            float tl = CLOUD_DECK_TAU * pow(max(tau, 0.01) / CLOUD_DECK_TAU, 1.0 - 0.85 * closed);
            float rs = SKY_RG + h;
                vec3 El = E * SkyLightTrans(rs, Ld.z);
                // three octaves of multiple scattering leave out the higher orders a thick cloud's sunlit
                // side is made of; CLOUD_MS_GAIN puts that light back, so a sunlit flank outshines a base
                vec3 direct = El * CLOUD_MS_GAIN
                            * (ph0 * exp(-tl) + 0.5 * ph1 * exp(-0.5 * tl) + 0.25 * ph2 * exp(-0.25 * tl));
                // powder: a cloud's sun-facing skin is darker seen from the shadow side, where little of
                // the light has yet been scattered back out -- the cue that reads the edges as volume
                float powder = 1.0 - exp(-se * CLOUD_POWDER.x);
                direct *= mix(1.0, powder, CLOUD_POWDER.y * (0.5 - 0.5 * cosT));
                // light that has diffused down through the cloud above: the two-stream slab
                // transmission (slow, 1 / (1 + 3/4 (1-g) tau)) less what a wet cloud absorbs --
                // this is what makes an overcast base grey and a storm base black
                // a heap stands free, so light gets in at its sides too; under a storm all kinds are lit alike, or each
                // would show as a flat patch of its own tone
                float free = cs.heap * (1.0 - smoothstep(0.1, 0.5, c.storm));
                float diff = exp(-c.absorb * tl) / (1.0 + CLOUD_DIFFUSE.x * mix(1.0, 0.85, free) * tl) * (1.0 - exp(-CLOUD_DIFFUSE.y * tl));
                // what hangs lowest catches the light from below and the sides before the recess above it, all the way up; a
                // closed deck's own light comes from above, and there the recess, with less cloud over it, is the paler
                float hang = 1.0 - exp(-max(h - c.low, 0.0) / CLOUD_HANG_KM);
                vec3 diffuse = (El * max(Ld.z, 0.05) + ambIrr) * (0.5 * diff / SKY_PI) * mix(1.0, 0.65 + 0.9 * hang, closed);
#if CLOUD_SUNS
                for (int k = 0; k < suns; k++)
                {
                    if (front)
                        sunTau[k] = CloudShade(p, sunL[k], c, dlod, max(lightSteps - 2, 2), 2.6, false);
                    float tk = CLOUD_DECK_TAU * pow(max(sunTau[k], 0.5) / CLOUD_DECK_TAU, 1.0 - 0.85 * closed);
                    vec3 Ek = sunE[k] * SkyLightTrans(rs, sunL[k].z);
                    direct += Ek * (CLOUD_MS_GAIN * mix(1.0, powder, 0.5) * dot(sunPh[k] * vec3(1.0, 0.5, 0.25), exp(-tk * vec3(1.0, 0.5, 0.25))));
                    diffuse += Ek * (max(sunL[k].z, 0.05) * 0.5 / SKY_PI * exp(-c.absorb * tk) / (1.0 + CLOUD_DIFFUSE.x * tk)
                                     * (1.0 - exp(-CLOUD_DIFFUSE.y * tk)) * mix(1.0, 0.65 + 0.9 * hang, closed));
                }
#endif
                float hf = SkySat(cs.hf);
                float open = mix(1.35 - 0.75 * hang, 1.15 - 0.75 * SkySat(cs.v * 1.5), free);
                // under a storm's deck that light is all there is: two taps below and to the sides tell a hollow between
                // hanging lumps from a lump. Read off how near a cloud's surface each lies, not off its density, which is
                // all or nothing over a few metres and would cut the deck into flat patches
                if (c.storm > 0.1)
                {
                    if (front)
                    {
                        vec3 side = vec3(dir.y, -dir.x, 0.0) / max(length(dir.xy), 0.05) * 0.3;
                        vec3 below = vec3(dir.xy * 0.15, -0.15);
                        shut = 0.5 * (smoothstep(-0.6, 0.9, CloudBase(p + below + side, c, lod + 1.0).v)
                                    + smoothstep(-0.6, 0.9, CloudBase(p + below - side, c, lod + 1.0).v));
                    }
                    open = mix(open, (2.3 - 1.9 * shut) * (1.45 - 0.95 * hang) * (1.35 - 0.95 * SkySat(cs.v * 1.3)), smoothstep(0.1, 0.6, c.storm));
                }
                // its underside sees the bright low sky all round and the sunlit ground
                vec3 ambient = (amb * mix(mix(CLOUD_AMBIENT.x, 0.45, free), 1.0, hf) * exp(-CLOUD_AMBIENT.y * (1.0 - free) * tl)
                              + bounce * ((1.0 - hf) * mix(1.0, 1.2, free))) * open;
                vec3 src = (direct + diffuse + ambient) * (se * c.albedo) * c.tint;
                float Tr = exp(-se * dt);
                if (lit)
                {
                    // the glow by the density (a storm's heavier deck does not glow hotter), and the light from below
                    // through the cloud between this point and the base: a few taps down on the light march's stride
                    vec3 e = glow * pow(SkySat(d / dense), CLOUD_GLOW_CORE);
                    if (CLOUD_UNDERLIGHT > 0.0)
                    {
                        float taub = 0.0, lb = 3.0 * CLOUD_LIGHT_STRIDE_KM;
                        vec3 pb = p;
                        for (int j = 0; j < CLOUD_UNDER_TAPS; j++)
                        {
                            pb.z -= lb;
                            taub += CloudMean(CloudBase(pb, c, lod + 1.0), c, 0.3) * c.ext * lb;
                            lb *= 2.0;
                        }
                        e += under * c.albedo * exp(-CLOUD_UNDERLIGHT_FALL.x * hf - CLOUD_UNDERLIGHT_FALL.y * taub);
                    }
                    if (VEINS > 0.0)
                    {
                        vec3 line;
                        e += CloudVeins(cs, d / dense, t, dt, veinCol, veinHot, line);
                        Esum += T * line * dt;
                    }
                    Esum += T * (1.0 - Tr) * e;
                }
                Lsum += T * (src - src * Tr) / se;
                tw += T * (1.0 - Tr) * t;
                wsum += T * (1.0 - Tr);
                T *= Tr;
            }
            t += dt;
        }
    }
    // the air between the eye and the cloud
    float depth = wsum > 1e-4 ? tw / wsum : t0;
    // the last clouds before the march's end thin out into the air instead of stopping
    far = wsum > 1e-3 ? depth : 0.0;
    float ends = 1.0 - smoothstep(0.6, 1.0, depth / CLOUD_MAX_KM);
    Lsum *= ends;
    Esum *= ends;
    T = mix(1.0, T, ends);
    float tap = exp(-depth * (1.0 + 0.6 * c.storm) / (CLOUD_AP_KM / SkyMieScale()));   // a storm's air is wet
    vec3 air = SkyUnderDeck(SkyViewRadiance(dir));
    if (!lit)
        return vec4((Lsum * tap + air * (1.0 - tap) * (1.0 - T)) * SkyConst(SKYC_FRAME).x, T);
    // A lit cloud is graded here, not in the dome: the night's scud palette and dimming are for the light it
    // scatters, and would grey its own light out. The march grades what it scattered, and adds its own light
    // over that, divided by what the dome's night dimming will take off it (CloudNightKeep).
    vec4 frame = SkyConst(SKYC_FRAME);
    vec3 scat = ScudGrade((Lsum * tap + air * (1.0 - tap) * (1.0 - T)) * frame.x, c.cover, c.storm, frame.z);
    vec3 own = Esum * tap + SkyLitAir(dir.z) * ((1.0 - tap) * (1.0 - T));
    return vec4(scat + own / max(mix(1.0, CloudNightKeep(dir), frame.z), 1e-3), T);
}

/// The same with what falls from the clouds hung in front of them.
vec4 CloudMarchFar(vec3 dir, float jitter, int steps, int lightSteps, out float far)
{
    vec4 deck = CloudMarchDeck(dir, jitter, steps, lightSteps, far);
    if (CLOUD_CURTAINS <= 0.0 || SKY_PRECIP.x + SKY_PRECIP.y + SKY_PRECIP.z <= 0.0 || SkyCover() <= 0.001)
        return deck;
    float km;
    vec4 fall = CloudCurtains(dir, jitter, SkyCloudsNow(), steps <= CloudCostNow().panoSteps ? 8 : 14, km);
    if (fall.a <= 0.0)
        return deck;
    far = far > 0.0 ? mix(far, km, fall.a) : km;
    return vec4(deck.rgb * (1.0 - fall.a) + fall.rgb, deck.a * (1.0 - fall.a));
}

/// The same, for a caller that does not ask how far.
vec4 CloudMarch(vec3 dir, float jitter, int steps, int lightSteps)
{
    float far;
    return CloudMarchFar(dir, jitter, steps, lightSteps, far);
}

/// An image of clouds at `uv`, Catmull-Rom from nine bilinear taps: a bilinear fetch would blur the history a little
/// more each frame the camera turns, and the half-resolution view once more on its way to the screen. Held to the range
/// of the four texels about it: beside a bright rim the sharp fetch would undershoot into a dark line.
vec4 SkyCubic(sampler2D img, vec2 uv)
{
    vec2 size = vec2(textureSize(img, 0));
    vec2 at = uv * size, t1 = floor(at - 0.5) + 0.5, f = at - t1;
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f)), w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f)), w3 = f * f * (-0.5 + 0.5 * f);
    vec2 w12 = w1 + w2;
    vec2 p0 = (t1 - 1.0) / size, p3 = (t1 + 2.0) / size, p12 = (t1 + w2 / w12) / size;
    vec4 v = (textureLod(img, vec2(p0.x, p0.y), 0.0) * w0.x
            + textureLod(img, vec2(p12.x, p0.y), 0.0) * w12.x
            + textureLod(img, vec2(p3.x, p0.y), 0.0) * w3.x) * w0.y
           + (textureLod(img, vec2(p0.x, p12.y), 0.0) * w0.x
            + textureLod(img, vec2(p12.x, p12.y), 0.0) * w12.x
            + textureLod(img, vec2(p3.x, p12.y), 0.0) * w3.x) * w12.y
           + (textureLod(img, vec2(p0.x, p3.y), 0.0) * w0.x
            + textureLod(img, vec2(p12.x, p3.y), 0.0) * w12.x
            + textureLod(img, vec2(p3.x, p3.y), 0.0) * w3.x) * w3.y;
    ivec2 last = ivec2(size) - 1, i = ivec2(floor(at - 0.5));
    vec4 a = texelFetch(img, clamp(i, ivec2(0), last), 0), b = texelFetch(img, clamp(i + ivec2(1, 0), ivec2(0), last), 0);
    vec4 c = texelFetch(img, clamp(i + ivec2(0, 1), ivec2(0), last), 0), d = texelFetch(img, clamp(i + 1, ivec2(0), last), 0);
    return clamp(v, min(min(a, b), min(c, d)), max(max(a, b), max(c, d)));
}

/// The direction through `uv` of the main view: what a texel of the view's cloud images shows.
vec3 CloudViewDir(vec2 uv) { return SkyPassDir(uv); }

/// Which texel of the 2 x 2 block `b` of the half-resolution view is marched this frame -- 0, 3, 1, 2 in turn, each
/// block on its own phase, so no frame refreshes whole rows -- and `k`, the block's own frame count.
ivec2 CloudTurn(ivec2 b, out int k)
{
    k = cxFrame + int(SkyHash3(ivec3(b, 7)).x * 4.0);
    const int order[4] = int[4](0, 3, 1, 2);
    int c = order[k & 3];
    return 2 * b + ivec2(c & 1, c >> 1);
}

#endif // CX_SE_CLOUDLIB
