//=============================================================================
//
// cx_se_wonders.glsl
//
// The two great nebulae of Realmspace, and a comet that hangs among them for
// weeks (HAIRSTAR), each a feature of its own:
//
//   GALLEON     a cloud of many colours in the shape of a ship under full
//               sail, running before a wind of its own over a sea of gas;
//   COLORSPRAY  a fan of clashing colours bursting from one bright point,
//               like the spell.
//
// Each is drawn on the sky's tangent plane where it is placed: a shape, torn
// and threaded by the nebulae's noise (skyGas) read in a few layers that
// slide over each other, so it reads as gas that happens to look like a ship
// and not as a picture of one. SkyGas is the whole of what glows behind the
// stars -- the nebula (cx_se_nebula) and these -- weighed by how far the
// night shows it.
//=============================================================================

#ifndef CX_SE_WONDERS
#define CX_SE_WONDERS

#include "cx_se_nebula.glsl"

const float WONDER_GAIN = 0.85;     // display brightness at GALLEON or COLORSPRAY 1
const int WONDER_LAYERS = 6;

/// A soft-edged bar from `a` to `b`, `w` half thick.
float WonderBar(vec2 p, vec2 a, vec2 b, float w)
{
    vec2 d = b - a;
    float t = SkySat(dot(p - a, d) / dot(d, d));
    return exp(-dot(p - a - d * t, p - a - d * t) / (w * w));
}

/// A point of light at `c`: a hard core `s` wide and a wide faint glow.
float WonderSpark(vec2 p, vec2 c, float s)
{
    float d2 = dot(p - c, p - c);
    return exp(-d2 / (s * s)) + 0.07 * exp(-sqrt(d2) / (s * 3.5));
}

/// One square sail between heights `y0` and `y1` on a mast at `x`, `w` half wide, bellied forward by the wind: x how much
/// of it stands at `p`, y how far up it, z how far across (-1 aft .. 1 fore).
vec3 GalleonSail(vec2 p, float x, float y0, float y1, float w)
{
    float v = (p.y - y0) / (y1 - y0);
    float belly = sin(SKY_PI * SkySat(v)) * 0.055;
    float h = w * mix(1.08, 0.86, SkySat(v));
    float u = (p.x - x - belly) / h;
    float foot = 0.16 * (1.0 - u * u) * step(abs(u), 1.0);     // the foot arches up between its corners
    float e = 0.16;
    float m = smoothstep(foot - 0.02, foot + e, v) * (1.0 - smoothstep(1.0 - 0.5 * e, 1.04, v))
            * (1.0 - smoothstep(0.82, 1.04, abs(u)));
    return vec3(m, v, u);
}

/// The ship at `p` (half its length to a unit, x toward the bow, y up): x its hull, y its sails, z the warm light along
/// its rails and rigging, w how far the sails lean to their second colour.
vec4 GalleonShape(vec2 p)
{
    // the hull: a sheer that sweeps up to a high stern and a lower bow, over a rounded keel
    float x = p.x;
    float deck = -0.3 + 0.13 * x * x + 0.17 * smoothstep(-0.36, -0.47, x) + 0.08 * smoothstep(-0.6, -0.68, x)
               + 0.07 * smoothstep(0.42, 0.52, x);
    float keel = -0.6 + 0.34 * pow(min(abs(x + 0.03) / 0.76, 1.2), 3.6);
    float ends = smoothstep(-0.79, -0.74, x) * (1.0 - smoothstep(0.66, 0.78, x + 0.25 * (deck - p.y)));
    float hull = smoothstep(keel - 0.02, keel + 0.035, p.y) * (1.0 - smoothstep(deck - 0.02, deck + 0.02, p.y)) * ends;
    float rails = exp(-pow((p.y - deck) / 0.012, 2.0)) * ends
                + 0.6 * exp(-pow((p.y - mix(deck, keel, 0.36)) / 0.009, 2.0)) * ends;

    // three masts and the bowsprit
    float spars = WonderBar(p, vec2(-0.46, -0.1), vec2(-0.46, 0.44), 0.008) + WonderBar(p, vec2(0.0, -0.3), vec2(0.0, 0.78), 0.009)
                + WonderBar(p, vec2(0.42, -0.25), vec2(0.42, 0.6), 0.008) + WonderBar(p, vec2(0.62, -0.16), vec2(1.0, 0.07), 0.009);
    float lines = WonderBar(p, vec2(0.0, 0.78), vec2(0.42, 0.3), 0.004) + WonderBar(p, vec2(-0.46, 0.44), vec2(0.0, 0.1), 0.004)
                + WonderBar(p, vec2(0.42, 0.6), vec2(1.0, 0.07), 0.005) + WonderBar(p, vec2(-0.46, 0.44), vec2(-0.74, -0.04), 0.004);

    vec3 best = vec3(0.0);
    vec3 s[8];
    s[0] = GalleonSail(p, 0.0, -0.2, 0.17, 0.2);
    s[1] = GalleonSail(p, 0.0, 0.2, 0.48, 0.16);
    s[2] = GalleonSail(p, 0.0, 0.51, 0.7, 0.115);
    s[3] = GalleonSail(p, 0.42, -0.16, 0.14, 0.165);
    s[4] = GalleonSail(p, 0.42, 0.17, 0.38, 0.13);
    s[5] = GalleonSail(p, 0.42, 0.41, 0.54, 0.09);
    s[6] = GalleonSail(p, -0.46, -0.02, 0.2, 0.14);
    s[7] = GalleonSail(p, -0.46, 0.23, 0.38, 0.1);
    for (int i = 0; i < 8; i++)
        best = s[i].x > best.x ? s[i] : best;
    // the jibs: two long triangles from the bowsprit to the foremast
    for (int i = 0; i < 2; i++)
    {
        vec2 tack = i == 0 ? vec2(0.98, 0.05) : vec2(0.8, -0.05), head = i == 0 ? vec2(0.6, 0.42) : vec2(0.59, 0.2);
        vec2 clew = i == 0 ? vec2(0.68, 0.0) : vec2(0.6, -0.12);
        vec3 k = vec3(dot(p - tack, normalize(vec2(head.y - tack.y, tack.x - head.x))),
                      dot(p - head, normalize(vec2(clew.y - head.y, head.x - clew.x))),
                      dot(p - clew, normalize(vec2(tack.y - clew.y, clew.x - tack.x))));
        float jib = 1.0 - smoothstep(-0.03, 0.012, max(k.x, max(k.y, k.z)));
        if (jib > best.x)
            best = vec3(jib, 0.4, 0.4);
    }
    // pennants stream forward from the mastheads
    float flags = 0.0;
    for (int i = 0; i < 3; i++)
    {
        vec2 q = p - (i == 0 ? vec2(-0.46, 0.45) : i == 1 ? vec2(0.0, 0.79) : vec2(0.42, 0.61));
        float w = 0.018 * (1.0 - q.x / 0.24);
        flags += step(0.0, q.x) * step(q.x, 0.24) * (1.0 - smoothstep(0.5 * w, w + 0.004, abs(q.y - 0.018 * sin(q.x * 38.0 + float(i)) * q.x / 0.12)));
    }
    return vec4(hull, best.x, rails + spars + 0.45 * lines + flags,
                SkySat(0.5 + 0.35 * best.z + 0.5 * (best.y - 0.5)));
}

/// The Galleon toward `p` on its plane: rgb its light, a what its dust hides.
vec4 Galleon(vec2 p, float lod, float time)
{
    float r2 = dot(p * vec2(0.72, 0.9), p * vec2(0.72, 0.9));
    float fade = 1.0 - smoothstep(0.42, 0.98, r2);
    if (fade <= 0.0)
        return vec4(0.0);
    vec3 c1 = ApplyColorSpace(GALLEON_COL), c2 = ApplyColorSpace(GALLEON_COL2), c3 = ApplyColorSpace(GALLEON_COL3);
    float ph = SKY_TAU * SkyLoopCycles(time, 1.0 / 1800.0);
    vec3 L = vec3(0.0);
    float T = 1.0, dz = 1.0 / float(WONDER_LAYERS);
    for (int i = 0; i < WONDER_LAYERS; i++)
    {
        float z = (float(i) + 0.5) * dz;
        vec3 at = vec3(p * (0.6 + 0.12 * z), 0.21 + 0.2 * z);
        vec4 a = textureLod(skyGas, at + 0.02 * vec3(cos(ph), sin(ph), 0.0), lod);
        vec4 b = textureLod(skyGas, vec3(p * 1.9, 0.5 + 0.23 * z) + (a.rgb - 0.5) * 0.16, lod + 1.6);
        vec4 c = textureLod(skyGas, vec3(p * 4.6, 0.3 + 0.31 * z) + (b.rgb - 0.5) * 0.2, lod + 2.9);
        // each layer tears the ship its own way, the far ones most: near the eye it is drawn, behind it is smoke
        vec2 tear = (vec2(a.b, a.r) - 0.5) * mix(0.05, 0.3, z) + (vec2(b.r, b.b) - 0.5) * mix(0.035, 0.12, z)
                  + (vec2(c.b, c.r) - 0.5) * 0.03;
        vec2 q = p + tear;
        vec4 s = GalleonShape(q);
        // the gas in it: threads and holes, never a flat fill
        float thread = 0.1 + 1.5 * b.g * b.g + 1.1 * c.g * b.r + 0.25 * c.a;
        float holes = smoothstep(0.2, 0.62, 0.55 * a.r + 0.45 * b.r + 0.12);
        float hot = SkySat(0.9 * a.b + 0.6 * b.b - 0.35);

        // the hull smoulders: brightest under the rail, sinking to embers and smoke at the keel
        float low = SkySat((-0.24 - q.y) * 2.8);
        vec3 ember = mix(c1 * vec3(1.15, 1.25, 1.3), c1 * vec3(0.55, 0.16, 0.3), low);
        float plank = 0.6 + 0.4 * sin(q.y * 80.0 + 7.0 * q.x * q.x + 5.0 * b.r);
        vec3 light = ember * (s.x * holes * plank * thread * mix(1.7, 0.7, low));
        // the sails are thin gas lit from behind: bright where they fold at the edges, nearly clear between
        float edge = s.y * (1.0 - s.y) * 4.0;
        vec3 cloth = mix(c2, c3, smoothstep(0.35, 0.85, 0.6 * s.w + 0.75 * hot));
        cloth = mix(cloth, c1, 0.6 * smoothstep(0.62, 0.95, b.b + 0.2 * s.w));
        light += cloth * (s.y * holes * thread * 0.8 + edge * (0.12 + 1.1 * b.g * b.g));
        light += mix(vec3(1.0), c1, 0.45) * (s.z * (1.0 - z) * (1.0 - z) * (0.25 + 0.9 * b.g));

        // the cloud she is drawn out of, thick about the hull and trailing astern, and the sea she runs on
        float swell = q.y + 0.52 + 0.06 * sin(q.x * 6.0 + 3.0 * a.r) + 0.025 * sin(q.x * 17.0 + 4.0 * b.r);
        float sea = exp(-pow(max(swell * 2.2, -swell * 0.8) / 0.17, 2.0)) * exp(-1.3 * q.x * q.x);
        float round = exp(-2.1 * dot(q * vec2(0.8, 1.05) + vec2(0.12, 0.1), q * vec2(0.8, 1.05) + vec2(0.12, 0.1)));
        float mass = smoothstep(0.42, 0.85, 0.6 * a.r + 0.4 * b.r + 0.1 * round);
        light += mix(mix(c2, c3, hot), c1 * 0.7, SkySat(0.7 * a.g - 0.15)) * (0.42 * round * mass * (0.3 + 1.6 * thread));
        light += mix(c3, c2, SkySat(b.b * 1.7 - 0.45)) * (sea * (0.05 + 0.95 * thread * holes));

        L += T * dz * light;
        // smoke in front of it: dark rents through hull and sail alike
        float sheet = smoothstep(0.5, 0.63, 0.5 * b.b + 0.3 * b.a + 0.25 * a.a + 0.1 * (c.a - 0.4)) * (0.35 + 0.65 * max(s.x, round));
        T *= exp(-1.6 * sheet * dz * 4.0 * (0.3 + 0.7 * mass));
    }
    // lanterns and masthead stars
    vec3 spark = vec3(1.0, 0.86, 0.62);
    L = L * 2.1 + spark * (1.5 * (WonderSpark(p, vec2(-0.76, 0.0), 0.01) + WonderSpark(p, vec2(0.0, 0.79), 0.01)
                         + 0.7 * WonderSpark(p, vec2(-0.46, 0.45), 0.008) + 0.7 * WonderSpark(p, vec2(0.42, 0.61), 0.008)
                         + 0.9 * WonderSpark(p, vec2(1.0, 0.07), 0.009)));
    return vec4(L * fade, (1.0 - T) * fade);
}

/// The Color Spray toward `p` on its plane (half its length to a unit): it bursts from the left end.
vec4 ColorSpray(vec2 p, float lod, float time)
{
    float t = (p.x + 1.0) * 0.5;                                // 0 at the point it bursts from, 1 at its far end
    // the ragged fan reaches past its length and wider than its rays: it thins out before the plane ends (WonderPlane)
    float fade = (1.0 - smoothstep(0.9, 1.38, abs(p.y))) * (1.0 - smoothstep(0.95, 1.38, p.x));
    if (t < -0.3 || fade <= 0.0)
        return vec4(0.0);
    vec3 c1 = ApplyColorSpace(COLORSPRAY_COL), c2 = ApplyColorSpace(COLORSPRAY_COL2), c3 = ApplyColorSpace(COLORSPRAY_COL3);
    vec3 L = vec3(0.0);
    float hide = 0.0, flow = SkyLoopCycles(time, 1.0 / 600.0);
    float ang = atan(p.y, p.x + 1.0), r = length(vec2(p.x + 1.0, p.y)) * 0.5;
    for (int i = 0; i < WONDER_LAYERS; i++)
    {
        float z = (float(i) + 0.5) / float(WONDER_LAYERS);
        vec4 a = textureLod(skyGas, vec3(p * 0.55, 0.37 + 0.2 * z), lod);
        // across the fan, -1..1, its edges ragged; the noise is read along rays, so the colours streak outward
        float q = (ang + (a.b - 0.5) * 0.3 * (0.4 + r)) / 0.44;
        vec4 b = textureLod(skyGas, vec3(q * 0.62, r * 0.42 - flow, 0.13 + 0.31 * z), lod + 0.6);
        vec4 c = textureLod(skyGas, vec3(q * 1.7, r * 0.8 - 2.0 * flow, 0.71 + 0.2 * z), lod + 1.8);
        float ray = 0.2 + 1.5 * pow(b.g, 1.5) + 0.9 * c.g * c.g;
        float fan = 1.0 - smoothstep(0.62, 1.12, abs(q) + 0.35 * (b.r - 0.5));
        float reach = smoothstep(0.0, 0.05, r) * (1.0 - smoothstep(0.5, 1.02, r + 0.45 * (a.r - 0.5) + 0.25 * (b.b - 0.5)));
        // the colours clash rather than blend: each ray leans hard to one of them, white where two cross
        float h = q * 0.5 + 0.5 + 0.55 * (b.b - 0.5) + 0.25 * (c.b - 0.5);
        vec3 col = h < 0.5 ? mix(c1, c2, smoothstep(0.2, 0.42, h)) : mix(c2, c3, smoothstep(0.5, 0.72, h));
        float m = fan * reach * ray;
        L += col * m * mix(2.6, 0.85, SkySat(r * 1.3)) + vec3(1.0) * (0.35 * m * m * exp(-5.0 * r));
        hide += fan * reach * smoothstep(0.55, 0.75, b.a) * 0.6;
    }
    L /= float(WONDER_LAYERS);
    L += vec3(1.0, 0.95, 0.9) * (3.0 * WonderSpark(p, vec2(-1.0, 0.0), 0.018)
                                 + 0.3 * exp(-dot(p + vec2(1.0, 0.0), p + vec2(1.0, 0.0)) / 0.012));
    return vec4(L, SkySat(hide / float(WONDER_LAYERS))) * fade;
}

/// How much of the nebula placed at `at` its height lets show (NEBULAE_RISE): none with its middle under the horizon.
float WonderRisen(vec2 at)
{
    if (NEBULAE_RISE <= 0.0)
        return 1.0;
    // the zenith as the sky stands at midnight, for a place that is given there
    vec3 top = NEBULAE_TURN > 0.5 ? SkyAtMidnight(vec3(0.0, 0.0, 1.0)) : vec3(0.0, 0.0, 1.0);
    return smoothstep(0.0, sin(radians(NEBULAE_RISE)), dot(top, SkyPlace(at)));
}

/// `dir` on the plane of a thing `size` degrees long placed at `at` and rolled by `roll`: half its length to a unit, and
/// in z how long a unit is, rad. False when it stands behind the viewer or out of reach.
bool WonderPlane(vec3 dir, vec2 at, float size, float roll, out vec3 p)
{
    vec3 c = SkyPlace(at), right, up;
    float k = dot(dir, c), unit = tan(radians(min(size, 160.0) * 0.5));
    p = vec3(0.0, 0.0, unit);
    if (k <= 0.05)
        return false;
    if (NEBULAE_TURN > 0.5 && NEBULAE_UPRIGHT > 0.5)
    {
        // as it stands at its highest: the zenith is then on the pole's side of it, or beyond it
        vec3 pole = normalize(SKY_STAR_AXIS);
        SkyFaceTo(c, dot(pole, c) < pole.z ? pole : -pole, roll, right, up);
    }
    else
        SkyFace(c, roll, right, up);
    p.xy = vec2(dot(dir, right), dot(dir, up)) / (k * unit);
    return max(abs(p.x), abs(p.y)) < 1.4;
}

/// The hairstar toward `dir` (HAIRSTAR_*), display-linear: a burning head in a green-white glow, a straight thin tail of
/// gas streaming directly away from the sun, and a broader one of dust that lags and curves as it spreads. `S` is the
/// sun, `pix` a pixel, rad.
vec3 Hairstar(vec3 dir, vec3 S, float pix, float time)
{
    vec3 c = SkyPlace(HAIRSTAR_PLACE);
    if (NEBULAE_TURN > 0.5)
    {
        dir = SkyAtMidnight(dir);
        S = SkyAtMidnight(S);
    }
    float len = radians(HAIRSTAR_TAIL), head = radians(0.5 * HAIRSTAR_HEAD), k = dot(dir, c);
    if (k < cos(min(1.25 * len + 8.0 * head, 3.0)))
        return vec3(0.0);
    vec3 up = c * dot(S, c) - S, right;
    up = dot(up, up) > 1e-4 ? normalize(up) : vec3(0.0, 0.0, 1.0);
    SkyFaceTo(c, up, HAIRSTAR_ROLL, right, up);
    // angles about the head: x across, y along the tail
    vec2 p = vec2(dot(dir, right), dot(dir, up));
    p *= acos(clamp(k, -1.0, 1.0)) / max(length(p), 1e-6);
    float r = length(p), y = p.y / len;
    vec3 dust = ApplyColorSpace(HAIRSTAR_COL), gas = ApplyColorSpace(HAIRSTAR_COL2), col = vec3(0.0);

    float core = max(0.12 * head, 0.9 * pix);
    col += mix(dust, vec3(1.0), 0.6) * (3.0 * exp(-r * r / (core * core)) + 0.55 * exp(-r / (0.35 * head)));
    // the glow is blown back about the head like water about a stone
    float bow = length(vec2(p.x, p.y > 0.0 ? 0.45 * p.y : 1.3 * p.y));
    col += mix(dust, gas, 0.45) * (0.34 * exp(-bow / head));

    if (y > -0.02 && y < 1.15)
    {
        float yy = max(y, 0.0), lift = smoothstep(-0.01, 0.03, y);
        // the gas: rays that never leave the line from the sun, with knots running out along them
        float wide = head * 0.35 + 0.05 * len * yy, u = p.x / wide;
        float ray = textureLod(skyGas, vec3(u * 0.23, 0.31, 0.6), 0.0).g;
        float knot = textureLod(skyGas, vec3(u * 0.1, 1.2 * yy - SkyLoopCycles(time, 1.0 / 240.0), 0.15), 0.0).r;
        col += gas * (0.5 * lift * exp(-u * u) * (0.35 + 1.3 * ray * ray + 0.7 * (knot - 0.4)) * pow(max(1.0 - y / 1.1, 0.0), 1.4));
        // the dust: it left the head earlier the further out it is, and falls behind
        float bend = 0.3 * len * yy * yy, spread = head * 0.55 + 0.17 * len * yy, v = (p.x - bend) / spread;
        float band = textureLod(skyGas, vec3(v * 0.35 + 0.4, 0.25 * yy, 0.83), 0.0).r;
        float edge = v < 0.0 ? exp(-2.6 * v * v) : exp(-0.9 * v * v);       // sharp where it leads, frayed where it trails
        col += dust * (0.42 * lift * edge * (0.55 + 0.8 * band) * pow(max(1.0 - y / 0.95, 0.0), 1.2));
    }
    return max(col, 0.0) * HAIRSTAR;
}

/// All that glows behind the stars toward `dir`: rgb its light (display-linear), a the share of the stars its dust
/// hides, both as far as the hour shows them. `night` is SkyStarNight.
vec4 SkyGas(vec3 dir, float pix, float time, float night, int steps)
{
    vec4 o = vec4(0.0);
    float wash = 1.0 - 0.92 * SkyMoonWash();
    float show = NEBULA > 0.0 ? SkyArtShow(night, NEBULA_DAY) * wash : 0.0;
    if (show > 0.0)
        o = Nebula(SkyStarFrame(dir), pix, time, steps, 0.5) * vec4(vec3(show), 1.0);
    show = GALLEON + COLORSPRAY > 0.0 ? SkyArtShow(night, NEBULAE_DAY) * wash : 0.0;
    if (show <= 0.0)
        return o;
    vec3 d = NEBULAE_TURN > 0.5 ? SkyAtMidnight(dir) : dir, p;
    float up;
    up = GALLEON > 0.0 ? WonderRisen(GALLEON_PLACE) : 0.0;
    if (up > 0.0 && WonderPlane(d, GALLEON_PLACE, GALLEON_SIZE, GALLEON_ROLL, p))
    {
        vec4 g = Galleon(p.xy, max(log2(pix / p.z * 0.62 * 128.0), 0.0), time) * up;
        o = vec4(o.rgb * (1.0 - g.a) + g.rgb * (GALLEON * WONDER_GAIN * show), 1.0 - (1.0 - o.a) * (1.0 - g.a));
    }
    up = COLORSPRAY > 0.0 ? WonderRisen(COLORSPRAY_PLACE) : 0.0;
    if (up > 0.0 && WonderPlane(d, COLORSPRAY_PLACE, COLORSPRAY_SIZE, COLORSPRAY_ROLL, p))
    {
        vec4 g = ColorSpray(p.xy, max(log2(pix / p.z * 0.55 * 128.0), 0.0), time) * up;
        o = vec4(o.rgb * (1.0 - g.a) + g.rgb * (COLORSPRAY * WONDER_GAIN * show), 1.0 - (1.0 - o.a) * (1.0 - g.a));
    }
    return o;
}

#endif
