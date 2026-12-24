//=============================================================================
//
// cx_se_planets.glsl
//
// The planets of Realmspace, each a feature of its own (ANADIA .. HCATHA):
//
//   Anadia   amber desert cut by canyons, green hills round the poles
//   Coliar   a giant of air in grey and white bands of cloud
//   Toril    oceans, lands, ice and weather: the world from outside
//   Karpri   a sapphire ocean, great polar caps, a belt of seaweed
//   Chandos  shallow seas and islands that rise and sink
//   Glyth    burnt green-brown land, dead ice, four rings, two moons
//   Garden   drifting earth bound together by one enormous plant
//   H'Catha  a flat disc of water, the Spindle at its hub
//
// A planet stands where it is placed (the compass and the horizon, or the
// midnight sky it turns with: PLANETS_TURN) and is drawn on a plane square to
// that direction, its radius a unit: x to the viewer's right, y up, z toward
// the viewer. Its light is the sun's, wherever the sun stands, or one of its
// own (PLANETS_LIGHT), so its phase falls out. The surfaces are the sky's
// noise volumes read on the sphere, at the detail its size on screen can show;
// a planet smaller than a few pixels is a steady point of light, as Toril sees
// the Dawn Heralds and the Five Wanderers.
//=============================================================================

#ifndef CX_SE_PLANETS
#define CX_SE_PLANETS

#include "cx_se_wonders.glsl"

const float PLANET_GAIN = 0.85;             // display brightness of white ground in full light
const float PLANET_SPIN_HZ = 1.0 / 2400.0;  // turns a second at PLANETS_SPIN 1

/// What a planet's painter reads and a pixel's place on it.
struct PlanetPixel
{
    vec2 p;         // on its plane, radii
    float aa;       // a pixel, radii
    vec3 light;     // unit, toward its light, in the plane's frame
    vec3 pole;      // its axis, likewise
    float spin;     // rad
    vec3 c1, c2, c3;
};

vec4 PlanetGas(vec3 q, float aa, float f) { return textureLod(skyGas, q * f, max(log2(aa * f * 128.0), 0.0)); }

/// `share` of a planet's spin, rad: a clock of its own, so a slow one closes its circle with the sky's day too.
float PlanetTurn(float share) { return SKY_TAU * fract(SkyLoopCycles(SKY_TIME, PLANETS_SPIN * PLANET_SPIN_HZ * share)); }

/// A point or direction of the plane's frame in the planet's own: y along its axis, turned by its spin.
vec3 PlanetBody(vec3 v, PlanetPixel k)
{
    vec3 y = k.pole, x = normalize(vec3(y.z, 0.0, -y.x) + vec3(1e-4, 0.0, 0.0)), z = cross(x, y);
    vec3 b = vec3(dot(v, x), dot(v, y), dot(v, z));
    float cs = cos(k.spin), sn = sin(k.spin);
    return vec3(b.x * cs + b.z * sn, b.y, b.z * cs - b.x * sn);
}

/// How much light falls on ground facing `n`: a soft terminator, and never quite black (PLANETS_DARK).
float PlanetDay(vec3 n, vec3 light)
{
    float d = dot(n, light);
    float day = max(d, 0.0) * smoothstep(-0.12, 0.3, d);
    return PLANETS_DARK + (1.0 - PLANETS_DARK) * (day + 0.006 * smoothstep(-0.25, 0.1, d));
}

/// A ball's shading put together: ground `alb` under cloud, its glint, and the air round its limb, `air` in colour and
/// `thick` 0..1. rgb premultiplied, a its cover. Outside the disc only the air's glow.
vec4 PlanetBall(PlanetPixel k, vec3 n, vec3 alb, float glint, vec3 air, float thick)
{
    float r = length(k.p);
    float disc = 1.0 - smoothstep(1.0 - k.aa, 1.0 + k.aa, r);
    vec3 col = vec3(0.0);
    thick *= PLANETS_AIR;
    if (disc > 0.0)
    {
        float day = PlanetDay(n, k.light);
        col = alb * day * mix(1.0, 0.82, pow(1.0 - n.z, 3.0));
        if (glint > 0.0)
        {
            vec3 h = normalize(k.light + vec3(0.0, 0.0, 1.0));
            col += vec3(1.0, 0.96, 0.88) * (glint * (0.55 * pow(max(dot(n, h), 0.0), 90.0) + 0.12 * pow(max(dot(n, h), 0.0), 12.0))
                                            * step(0.0, dot(n, k.light)));
        }
        // the air over the ground: a veil that thickens to the limb, warm where the light grazes it
        float limb = pow(1.0 - n.z, 2.2);
        float graze = smoothstep(-0.25, 0.1, dot(n, k.light)) * (1.0 - smoothstep(0.1, 0.45, dot(n, k.light)));
        vec3 veil = mix(air, vec3(1.0, 0.45, 0.2), 0.45 * graze);
        col += veil * (thick * (0.06 + 0.75 * limb) * smoothstep(-0.25, 0.4, dot(n, k.light)));
    }
    float e = max(r - 1.0, 0.0);
    float lit = smoothstep(-0.45, 0.6, dot(k.p / max(r, 1e-3), k.light.xy) + 0.3 * k.light.z);
    vec3 glow = air * (thick * lit * (0.55 * exp(-e / 0.018) + 0.13 * exp(-e / 0.09))) * (1.0 - disc);
    return vec4(col * disc + glow, disc);
}

vec4 PaintAnadia(PlanetPixel k, vec3 n)
{
    vec3 s = PlanetBody(n, k), l = PlanetBody(k.light, k);
    vec4 a = PlanetGas(s + 3.1, k.aa, 0.42), b = PlanetGas(s + 1.7, k.aa, 1.15), c = PlanetGas(s, k.aa, 3.1);
    float lat = abs(s.y) + 0.2 * (a.r - 0.5) + 0.08 * (b.r - 0.5);
    float pole = smoothstep(0.7, 0.8, lat);
    // canyons: threads worn into the desert, their near walls in shadow
    float cut = smoothstep(0.42, 0.75, b.g + 0.25 * (a.b - 0.5));
    float far = smoothstep(0.42, 0.75, PlanetGas(s + 1.7 + l * 0.035, k.aa, 1.15).g + 0.25 * (a.b - 0.5));
    vec3 sand = k.c1 * mix(0.62, 1.2, SkySat(0.6 * a.r + 0.4 * c.r)) * mix(vec3(1.0), vec3(1.08, 0.85, 0.7), a.b);
    vec3 col = mix(sand, k.c3, cut * 0.85) * (1.0 + 0.9 * (far - cut));
    vec3 hills = k.c2 * mix(0.6, 1.35, c.r) * mix(vec3(1.0), vec3(1.3, 1.15, 0.6), SkySat(1.0 - (lat - 0.72) * 6.0));
    col = mix(col, hills, pole);
    float lake = smoothstep(0.66, 0.7, b.b + 0.1 * (c.r - 0.5)) * pole;
    col = mix(col, vec3(0.03, 0.13, 0.3), lake);
    col = mix(col, vec3(0.9), smoothstep(0.93, 0.96, lat + 0.06 * (c.r - 0.5)));
    return PlanetBall(k, n, col, 0.4 * lake, vec3(1.0, 0.72, 0.42), 0.45);
}

vec4 PaintColiar(PlanetPixel k, vec3 n)
{
    vec3 s = PlanetBody(n, k);
    vec4 a = PlanetGas(s + 0.7, k.aa, 0.5), b = PlanetGas(s * vec3(1.0, 2.6, 1.0) + 2.3, k.aa, 0.8);
    // the bands wander, and curl where two winds shear past each other
    float y = s.y + 0.07 * (a.r - 0.5) + 0.045 * (b.b - 0.5);
    vec4 row = textureLod(skyGas, vec3(0.37, y * 0.62, 0.81), max(log2(k.aa * 80.0), 0.0));
    float t = 0.5 + 0.5 * sin(y * 17.0 + 7.0 * row.r);
    vec4 c = PlanetGas(vec3(s.x, y * 3.2, s.z) + (b.rgb - 0.5) * 0.1, k.aa, 1.9);
    t += 0.55 * (c.r - 0.5) + 0.35 * (c.g - 0.35);
    vec3 col = mix(k.c3, k.c1, smoothstep(0.02, 0.45, t));
    col = mix(col, k.c2, smoothstep(0.5, 0.95, t));
    col *= 0.86 + 0.28 * row.b;
    // two great storms, coiled
    for (int i = 0; i < 2; i++)
    {
        vec3 at = i == 0 ? normalize(vec3(0.5, -0.38, 0.78)) : normalize(vec3(-0.85, 0.3, -0.2));
        vec3 e = normalize(cross(vec3(0.0, 1.0, 0.0), at)), u = cross(at, e);
        vec2 q = vec2(dot(s, e) / 1.7, dot(s, u)) / (i == 0 ? 0.13 : 0.08);
        float r = length(q);
        if (dot(s, at) > 0.0 && r < 1.5)
        {
            float coil = 0.5 + 0.5 * sin(2.0 * atan(q.y, q.x) + 9.0 * r + 3.0 * c.r);
            vec3 storm = mix(k.c1 * 0.8, k.c2 * 1.05, coil * (1.0 - 0.5 * r));
            col = mix(col, storm, 1.0 - smoothstep(0.8, 1.3, r + 0.4 * (c.r - 0.5)));
        }
    }
    return PlanetBall(k, n, col, 0.0, vec3(0.78, 0.86, 1.0), 0.6);
}

vec4 PaintToril(PlanetPixel k, vec3 n)
{
    vec3 s = PlanetBody(n, k), l = PlanetBody(k.light, k);
    vec4 a = PlanetGas(s + 5.3, k.aa, 0.36), b = PlanetGas(s + 0.4, k.aa, 0.95), c = PlanetGas(s, k.aa, 2.7);
    float h = 0.62 * a.r + 0.26 * b.r + 0.12 * c.r;
    float land = smoothstep(0.525, 0.54, h), lat = abs(s.y);
    vec3 sea = k.c1 * mix(0.55, 1.0, smoothstep(0.3, 0.52, h)) + vec3(0.0, 0.1, 0.1) * smoothstep(0.47, 0.53, h);
    float dry = SkySat(1.5 * a.b - 0.35 + 0.5 * (b.b - 0.5) - 1.1 * abs(lat - 0.3));
    vec3 ground = mix(k.c2 * mix(0.55, 1.25, c.r), vec3(0.5, 0.38, 0.2), dry);
    ground = mix(ground, vec3(0.33, 0.29, 0.25), smoothstep(0.62, 0.72, h));
    ground *= 1.0 + 2.2 * (h - 0.62 * PlanetGas(s + 5.3 + l * 0.04, k.aa, 0.36).r - 0.26 * PlanetGas(s + 0.4 + l * 0.02, k.aa, 0.95).r - 0.12 * c.r);
    vec3 col = mix(sea, ground, land);
    float ice = smoothstep(0.84, 0.88, lat + 0.12 * (b.r - 0.5));
    col = mix(col, k.c3 * 0.92, ice);
    // the weather goes by a little faster than the ground, wound into spirals by the same threads as the gas
    float w = PlanetTurn(0.25);
    vec3 v = vec3(s.x * cos(w) + s.z * sin(w), s.y * 1.35, s.z * cos(w) - s.x * sin(w));
    vec4 d = PlanetGas(v + 2.9, k.aa, 0.55), e = PlanetGas(v + (d.rgb - 0.5) * 0.35, k.aa, 1.5);
    float cloud = smoothstep(0.56, 0.92, 0.55 * d.r + 0.28 * e.r + 0.42 * e.g);
    col = mix(col * (1.0 - 0.3 * cloud), k.c3, 0.92 * cloud);
    return PlanetBall(k, n, col, (1.0 - land) * (1.0 - ice) * (1.0 - cloud), vec3(0.3, 0.58, 1.0), 1.0);
}

vec4 PaintKarpri(PlanetPixel k, vec3 n)
{
    vec3 s = PlanetBody(n, k);
    vec4 a = PlanetGas(s + 1.9, k.aa, 0.5), b = PlanetGas(s + 4.2, k.aa, 1.6), c = PlanetGas(s, k.aa, 4.0);
    float lat = abs(s.y);
    vec3 sea = k.c1 * mix(0.45, 1.25, smoothstep(0.25, 0.8, 0.6 * a.r + 0.4 * b.r));
    // the seaweed: a ragged belt of threads round the equator, thinning away from it
    float belt = exp(-pow((s.y + 0.1 * (a.b - 0.5)) / 0.15, 2.0));
    float weed = belt * smoothstep(0.2, 0.65, 0.5 * b.g + 0.35 * c.g + 0.35 * a.g);
    vec3 col = mix(sea, k.c3 * mix(0.6, 1.4, c.r), 0.9 * weed);
    // the caps: great sheets, cracked, breaking into floes at the edge
    float edge = lat + 0.14 * (a.r - 0.5) + 0.05 * (b.r - 0.5);
    float cap = smoothstep(0.66, 0.68, edge);
    float floes = smoothstep(0.6, 0.67, edge) * smoothstep(0.5, 0.6, c.r + 0.2 * b.r);
    vec3 ice = k.c2 * (1.0 - 0.3 * smoothstep(0.45, 0.8, b.g) - 0.12 * c.a);
    col = mix(col, ice, max(cap, 0.85 * floes));
    float haze = smoothstep(0.55, 0.9, PlanetGas(s * vec3(1.0, 1.8, 1.0) + 7.7, k.aa, 0.8).r);
    col = mix(col, k.c2, 0.4 * haze);
    return PlanetBall(k, n, col, (1.0 - cap) * (1.0 - weed), vec3(0.25, 0.5, 1.0), 0.95);
}

vec4 PaintChandos(PlanetPixel k, vec3 n)
{
    vec3 s = PlanetBody(n, k), l = PlanetBody(k.light, k);
    // the piles of rock shift without end: their field circles slowly through the noise, so islands rise and sink
    float ph = SKY_TAU * SkyLoopCycles(SKY_TIME, 1.0 / 3600.0);
    vec3 drift = 0.09 * vec3(cos(ph), sin(ph), -cos(ph));
    vec4 a = PlanetGas(s + 2.6, k.aa, 0.55), b = PlanetGas(s + 0.9 + drift, k.aa, 1.7), c = PlanetGas(s + drift * 0.5, k.aa, 4.6);
    float h = 0.45 * b.r + 0.3 * b.g + 0.25 * c.r + 0.3 * (a.b - 0.5);
    float up = 0.45 * PlanetGas(s + 0.9 + drift + l * 0.015, k.aa, 1.7).r + 0.3 * b.g + 0.25 * PlanetGas(s + drift * 0.5 + l * 0.01, k.aa, 4.6).r
             + 0.3 * (a.b - 0.5);
    float isle = smoothstep(0.575, 0.595, h), shoal = smoothstep(0.44, 0.58, h);
    vec3 sea = mix(k.c1 * mix(0.55, 0.95, a.r), k.c1 * 1.5 + vec3(0.02, 0.09, 0.07), shoal);
    vec3 rock = k.c2 * mix(0.6, 1.3, c.r) * (1.0 + 4.0 * (h - up));
    float surf = smoothstep(0.55, 0.575, h) * (1.0 - smoothstep(0.58, 0.6, h));
    vec3 col = mix(mix(sea, rock, isle), k.c3, 0.65 * surf * smoothstep(0.3, 0.6, c.a + 0.3));
    vec4 e = PlanetGas(s * vec3(1.0, 1.7, 1.0) + 6.1 + drift, k.aa, 0.75);
    float cloud = smoothstep(0.62, 0.95, 0.65 * e.r + 0.45 * e.g);
    col = mix(col, k.c3, 0.7 * cloud);
    return PlanetBall(k, n, col, (1.0 - isle) * (1.0 - cloud), vec3(0.45, 0.8, 0.85), 0.8);
}

/// How much of Glyth's four rings lies at `r` radii from its centre.
float GlythRings(float r, float aa)
{
    float on = 0.0, soft = 0.012 + aa;
    vec4 a = vec4(1.38, 1.62, 1.93, 2.32), b = vec4(1.55, 1.86, 2.24, 2.42), d = vec4(0.45, 0.95, 0.7, 0.35);
    for (int i = 0; i < 4; i++)
        on = max(on, d[i] * smoothstep(a[i] - soft, a[i] + soft, r) * (1.0 - smoothstep(b[i] - soft, b[i] + soft, r)));
    float fine = textureLod(skyGas, vec3(r * 1.9, 0.33, 0.7), max(log2(aa * 240.0), 0.0)).g;
    return on * (0.55 + 0.75 * fine);
}

/// A small bare moon of radius `r` at `c` on the plane, over `o`.
vec4 PlanetMoonlet(PlanetPixel k, vec4 o, vec3 c, float r, vec3 col)
{
    vec2 q = (k.p - c.xy) / r;
    float d = length(q), aa = k.aa / r;
    float m = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, d);
    // behind the planet
    if (m <= 0.0 || (c.z < 0.0 && dot(k.p, k.p) < 1.0))
        return o;
    vec3 n = vec3(q, sqrt(max(1.0 - d * d, 0.0)));
    float lump = 0.6 + 0.8 * textureLod(skyGas, (n + c) * 0.7, max(log2(aa * 90.0), 0.0)).r;
    return vec4(mix(o.rgb, col * lump * PlanetDay(n, k.light), m), max(o.a, m));
}

/// A point on a circle `r` radii round the planet, square to its axis, `a` turns along.
vec3 PlanetOrbit(PlanetPixel k, float r, float a)
{
    vec3 x = normalize(vec3(k.pole.y, -k.pole.x, 0.0) + vec3(1e-4, 0.0, 0.0)), z = cross(x, k.pole);
    return r * (x * cos(SKY_TAU * a) + z * sin(SKY_TAU * a));
}

vec4 PaintGlyth(PlanetPixel k, vec3 n)
{
    vec4 o = vec4(0.0);
    float r = length(k.p);
    vec3 pole = k.pole;
    float pz = abs(pole.z) < 0.03 ? (pole.z < 0.0 ? -0.03 : 0.03) : pole.z;
    if (r < 1.6)
    {
        vec3 s = PlanetBody(n, k), l = PlanetBody(k.light, k);
        vec4 a = PlanetGas(s + 4.4, k.aa, 0.45), b = PlanetGas(s + 1.2, k.aa, 1.3), c = PlanetGas(s, k.aa, 3.4);
        float lat = abs(s.y) + 0.1 * (b.r - 0.5);
        vec3 col = k.c1 * mix(0.45, 1.25, 0.55 * a.r + 0.45 * c.r);
        float scar = smoothstep(0.35, 0.75, 0.6 * b.g + 0.5 * a.b - 0.05);
        col = mix(col, k.c2 * mix(0.45, 1.1, c.r), scar);
        col = mix(col, k.c1 * vec3(1.5, 1.7, 1.1) + 0.05, 0.55 * smoothstep(0.62, 0.68, a.b + 0.15 * (b.r - 0.5)));   // the jelly seas
        col *= 1.0 + 1.6 * (b.r - PlanetGas(s + 1.2 + l * 0.025, k.aa, 1.3).r);
        float ice = smoothstep(0.8, 0.84, lat);
        col = mix(col, vec3(0.62, 0.66, 0.66) * (0.75 + 0.4 * c.r), ice);
        // the rings' shadow across the ground
        float t = -dot(n, pole) / (dot(k.light, pole) + (dot(k.light, pole) < 0.0 ? -1e-3 : 1e-3));
        if (t > 0.0)
            col *= 1.0 - 0.7 * GlythRings(length(n + k.light * t), k.aa + 0.02);
        o = PlanetBall(k, n, col, 0.0, vec3(0.62, 0.72, 0.36), 0.6);
    }
    // the rings: where this line of sight crosses their plane, in front of the planet or behind it
    float z = -dot(k.p, pole.xy) / pz;
    float rr = length(vec3(k.p, z));
    if (rr > 1.3 && rr < 2.5 && (z > 0.0 || r > 1.0))
    {
        vec3 q = vec3(k.p, z);
        float ring = GlythRings(rr, k.aa / max(abs(pz), 0.15));
        float along = dot(q, k.light);
        float shade = along < 0.0 ? smoothstep(0.96, 1.03, length(q - k.light * along)) : 1.0;
        // ice shines brightest with the light ahead of it
        float face = 0.55 + 0.35 * abs(dot(k.light, pole)) + 0.5 * pow(max(-k.light.z, 0.0), 3.0);
        vec3 col = k.c3 * (face * max(shade, 0.04));
        float a = SkySat(ring);
        o = vec4(mix(o.rgb, col, a), max(o.a, a));
    }
    o = PlanetMoonlet(k, o, PlanetOrbit(k, 2.85, 0.13 + PlanetTurn(0.35) / SKY_TAU), 0.085, vec3(0.62, 0.58, 0.54));
    return PlanetMoonlet(k, o, PlanetOrbit(k, 3.2, 0.58 + PlanetTurn(0.25) / SKY_TAU), 0.06, vec3(0.52, 0.45, 0.4));
}

// Garden: eight pieces of drifting earth, xyz where each floats and w how big it is.
const int GARDEN_ROCKS = 8;
const vec4 GARDEN_ROCK[GARDEN_ROCKS] = vec4[GARDEN_ROCKS](
    vec4(-0.06, -0.1, 0.05, 0.42), vec4(-0.6, 0.3, 0.15, 0.24), vec4(-0.32, 0.74, -0.2, 0.13), vec4(0.42, 0.36, -0.1, 0.27),
    vec4(0.8, 0.62, -0.25, 0.12), vec4(0.62, -0.3, 0.25, 0.17), vec4(0.3, -0.76, -0.1, 0.14), vec4(-0.74, -0.42, 0.1, 0.16));
// the piece each one's main stem grows from
const int GARDEN_FROM[GARDEN_ROCKS] = int[GARDEN_ROCKS](3, 0, 1, 0, 3, 0, 5, 0);

vec3 GardenRock(int i)
{
    vec3 c = GARDEN_ROCK[i].xyz;
    float a = 0.55 * sin(PlanetTurn(0.5));     // it sways rather than turns, so it never closes up to a line
    float cs = cos(a), sn = sin(a);
    return vec3(c.x * cs + c.z * sn, c.y, c.z * cs - c.x * sn);
}

vec4 PaintGarden(PlanetPixel k)
{
    float r = length(k.p);
    // the air they share
    vec4 mist = textureLod(skyGas, vec3(k.p * 0.4, 0.6), max(log2(k.aa * 51.0), 0.0));
    vec3 air = mix(vec3(0.35, 0.7, 0.75), k.c2, 0.4) * (PLANETS_AIR * (0.13 * exp(-1.6 * r * r) * (1.0 - smoothstep(1.0, 1.55, r)) * (0.4 + 1.1 * mist.r))
             * (0.35 + 0.65 * smoothstep(-0.8, 0.8, dot(vec3(k.p, 0.4), k.light))));
    vec4 o = vec4(air, 0.0);
    float top = -9.0;
    for (int i = 0; i < GARDEN_ROCKS; i++)
    {
        vec3 c = GardenRock(i);
        float R = GARDEN_ROCK[i].w;
        vec2 q = (k.p - c.xy) / R;
        if (dot(q, q) > 2.0)
            continue;
        // a lump, broad on top and drawn out to a root below
        vec4 g = textureLod(skyGas, vec3(q * 0.33, float(i) * 0.37), max(log2(k.aa / R * 42.0), 0.0));
        vec2 w = vec2(q.x * (1.0 + 0.55 * SkySat(-q.y)), q.y * (q.y > 0.0 ? 1.35 : 0.8));
        float d = length(w) + 0.5 * (g.r - 0.5) + 0.25 * (g.g - 0.4), aa = k.aa / R;
        float m = 1.0 - smoothstep(0.98 - aa, 1.0 + aa, d);
        float z = c.z + R * sqrt(max(1.0 - d * d, 0.0));
        if (m <= 0.0 || z < top)
            continue;
        vec3 n = normalize(vec3(w + (vec2(g.b, g.r) - 0.5) * 0.9, sqrt(max(1.0 - d * d, 0.02))));
        float green = smoothstep(-0.12, 0.2, q.y + 0.7 * (g.b - 0.5));
        vec3 col = mix(k.c1 * mix(0.35, 1.2, g.r), k.c2 * mix(0.35, 1.5, g.a), green);
        o = vec4(mix(o.rgb, col * PlanetDay(n, k.light), m), max(o.a, m));
        top = m > 0.5 ? z : top;
    }
    // Yggdrasil's Child: stems that arch out from the largest piece to the next and on, and two that close the round
    for (int i = 0; i < GARDEN_ROCKS + 2; i++)
    {
        int j = i < GARDEN_ROCKS ? i : i == GARDEN_ROCKS ? 2 : 6;
        vec3 a = GardenRock(j), b = GardenRock(i < GARDEN_ROCKS ? GARDEN_FROM[i] : i == GARDEN_ROCKS ? 3 : 7);
        vec3 mid = (a + b) * 0.5 + normalize(vec3(a.y - b.y, b.x - a.x, 0.35)) * (0.22 * length(a - b));
        float best = 9.0, zb = 0.0, tb = 0.0;
        vec2 last = a.xy;
        for (int s = 1; s <= 8; s++)
        {
            float t = float(s) / 8.0;
            vec3 q = mix(mix(a, mid, t), mix(mid, b, t), t);
            vec2 e = q.xy - last, f = k.p - last;
            float h = SkySat(dot(f, e) / max(dot(e, e), 1e-6)), d = length(f - e * h);
            if (d < best)
            {
                best = d;
                tb = t - (1.0 - h) / 8.0;
                zb = mix(mix(a.z, mid.z, tb), mix(mid.z, b.z, tb), tb);
            }
            last = q.xy;
        }
        float leafy = textureLod(skyGas, vec3(k.p * 1.6, float(i) * 0.21), max(log2(k.aa * 205.0), 0.0)).a;
        float w = 0.013 + 0.012 * (1.0 - sin(SKY_PI * tb));
        float stem = 1.0 - smoothstep(w - k.aa, w + k.aa, best);
        float clump = SkySat(1.6 * textureLod(skyGas, vec3(k.p * 0.7, 0.4 + float(i) * 0.13), max(log2(k.aa * 90.0), 0.0)).b - 0.3);
        float leaf = (1.0 - smoothstep(0.35, 0.6, best / (0.02 + 0.1 * clump) + 0.62 - 0.9 * leafy)) * 0.95;
        float m = max(stem, leaf);
        if (m <= 0.0 || zb + 0.1 < top)
            continue;
        // rounded: lit on the side of the stem the light is on
        vec3 n = normalize(vec3((k.p - mix(mix(a, mid, tb), mix(mid, b, tb), tb).xy) / max(w * 2.0, best), 0.8));
        vec3 col = mix(k.c2 * mix(0.35, 1.7, leafy), k.c3 * mix(0.7, 1.5, leafy), stem * (1.0 - 0.6 * leaf)) * PlanetDay(n, k.light);
        o = vec4(mix(o.rgb, col, m), max(o.a, m));
    }
    // its twelve small moons
    for (int i = 0; i < 12; i++)
    {
        vec3 h = SkyHash3(ivec3(i, 5, 9));
        float t = SKY_TAU * h.x + PlanetTurn(0.3 + 0.4 * h.y);
        vec3 c = vec3(cos(t), (h.z - 0.5) * 0.9 + 0.25 * sin(t + h.y * 6.0), sin(t)) * (1.12 + 0.35 * h.y);
        if (c.z < 0.0 && o.a > 0.5)
            continue;
        float s = 0.012 + 0.014 * h.z, w = max(s, 0.7 * k.aa);
        float m = exp(-dot(k.p - c.xy, k.p - c.xy) / (w * w)) * (s * s) / (w * w);
        o.rgb += vec3(0.75, 0.72, 0.62) * (m * PlanetDay(vec3(0.0, 0.0, 1.0), k.light));
    }
    return o;
}

vec4 PaintHcatha(PlanetPixel k)
{
    // seen from under the disc the Spindle stands away from the viewer; either way the near face is the one drawn
    vec3 up = k.pole;
    float side = up.z < 0.0 ? -1.0 : 1.0;
    vec3 a = up * side;
    float az = max(a.z, 0.06);
    const float THICK = 0.055;
    vec4 o = vec4(0.0);
    vec3 x = normalize(vec3(a.y, -a.x, 0.0) + vec3(1e-4, 0.0, 0.0)), y = cross(a, x);

    // the fog that falls from the rim and hangs below it
    vec3 q0 = vec3(k.p, -dot(k.p, a.xy) / az);
    float rr = length(q0);
    vec4 f = textureLod(skyGas, vec3(atan(dot(q0, y), dot(q0, x)) * 0.5, rr * 0.7, 0.4 + 0.04 * sin(PlanetTurn(1.0))), max(log2(k.aa * 60.0), 0.0));
    float day = max(0.25 + 0.75 * SkySat(dot(a, k.light) * side * 0.5 + 0.5), PLANETS_DARK);
    float fog = exp(-pow(max(rr - 1.0, 0.0) / (0.16 + 0.2 * f.r), 2.0) * 1.6) * (0.35 + 0.9 * f.r) * smoothstep(0.8, 1.02, rr);
    o.rgb = k.c3 * (fog * day * 0.5 * PLANETS_AIR);
    o.a = 0.45 * SkySat(fog);

    // the disc: its near face, or its rim where the face is missed
    vec3 hit = vec3(0.0);
    float on = 0.0, rim = 0.0;
    for (int i = 0; i < 6; i++)
    {
        float h = THICK * (1.0 - 0.4 * float(i));
        vec3 q = vec3(k.p, (h - dot(k.p, a.xy)) / az);
        float d = length(q - a * h), aa = k.aa / az;
        float m = 1.0 - smoothstep(1.0 - min(aa, 0.2), 1.0, d);
        if (m > on)
        {
            on = m;
            hit = q;
            rim = float(i) / 5.0;
        }
        if (on >= 1.0)
            break;
    }
    if (on > 0.0)
    {
        vec2 u = vec2(dot(hit, x), dot(hit, y));
        float r = length(u), th = atan(u.y, u.x) + PlanetTurn(0.6);
        vec2 turned = r * vec2(cos(th), sin(th));
        vec4 g = textureLod(skyGas, vec3(turned * 0.8, 0.2), max(log2(k.aa * 102.0), 0.0));
        vec4 g2 = textureLod(skyGas, vec3(turned * 2.6, 0.7), max(log2(k.aa * 333.0), 0.0));
        // a wagon wheel: eight broad currents run out from the hub to the rim, and slow swells ring it
        float spoke = pow(0.5 + 0.5 * cos(8.0 * (th + 0.35 * r + 0.25 * (g.r - 0.5))), 3.0);
        float swell = 0.5 + 0.5 * sin(r * 46.0 + 5.0 * g.r);
        vec3 deep = k.c1 * k.c1 * vec3(0.35, 0.55, 0.7);
        vec3 water = mix(deep, k.c1, SkySat(0.25 + 0.5 * spoke * smoothstep(0.1, 0.4, r) + 0.12 * swell + 0.5 * (g.r - 0.5)));
        water = mix(water, vec3(0.1, 0.55, 0.36), 0.35 * smoothstep(0.5, 0.8, g.b));     // the emerald it is said to show
        water += k.c3 * (0.16 * smoothstep(0.6, 0.95, g2.g) * (0.3 + spoke));
        float nl = dot(a, k.light);
        float lit = max(0.12 + 0.95 * pow(max(side * dot(up, k.light) * side, 0.0), 0.6), PLANETS_DARK);
        if (nl < 0.0)
            lit = max(0.1, PLANETS_DARK);                       // lit from behind: light through clear water
        vec3 col = water * lit;
        // the Spindle's shadow across it
        if (side > 0.0 && nl > 0.02)
        {
            vec2 thrown = -vec2(dot(k.light, x), dot(k.light, y)) / nl * 0.85;
            float t = SkySat(dot(u, thrown) / max(dot(thrown, thrown), 1e-5));
            float w = 0.1 * (1.0 - t);
            col *= 1.0 - 0.6 * (1.0 - smoothstep(w * 0.8, w + 0.02 + k.aa, length(u - thrown * t)));
        }
        vec3 mid = normalize(k.light + vec3(0.0, 0.0, 1.0));
        vec3 nb = normalize(a + x * (g2.r - 0.5) * 0.35 + y * (g2.b - 0.5) * 0.35);
        col += vec3(1.0, 0.98, 0.95) * (0.9 * pow(max(dot(nb, mid), 0.0), 60.0) * step(0.0, nl));
        // the water pours over the rim
        vec3 pour = mix(k.c1, k.c3, 0.5 + 0.5 * f.r) * (day * mix(0.8, 0.35, rim));
        col = mix(col, pour, max(step(0.01, rim), smoothstep(0.95, 0.995, r)));
        o = vec4(mix(o.rgb, col, on), max(o.a, on));
        // fog creeps in over the edge
        float creep = smoothstep(0.78, 1.0, r + 0.25 * (g.r - 0.5)) * (0.3 + 0.7 * f.r);
        o.rgb = mix(o.rgb, k.c3 * day * 0.85, 0.7 * creep * on);
    }
    // the Spindle: a mountain as tall as the disc is broad from hub to rim
    vec2 tip = up.xy * 0.85;
    float len = max(dot(tip, tip), 1e-5), t = dot(k.p, tip) / len;
    vec2 off = k.p - tip * SkySat(t);
    float across = dot(off, normalize(vec2(tip.y, -tip.x) + vec2(1e-5, 0.0)));
    vec4 g = textureLod(skyGas, vec3(k.p * 1.8, 0.9), max(log2(k.aa * 230.0), 0.0));
    float w = 0.125 * pow(1.0 - SkySat(t), 1.25) * (0.85 + 0.35 * g.r) + 0.004;
    float m = (1.0 - smoothstep(w - k.aa, w + k.aa, length(off))) * (side > 0.0 ? 1.0 : 1.0 - on);
    if (m > 0.0)
    {
        vec3 n = normalize(normalize(vec3(tip.y, -tip.x, 0.0) + vec3(1e-5, 0.0, 0.0)) * (across / w) + vec3(0.0, 0.0, 0.7)
                           + (vec3(g.r, g.g, g.b) - 0.5) * 0.9);
        vec3 rock = mix(k.c2 * mix(0.45, 1.2, g.r), vec3(0.95), smoothstep(0.55, 0.7, t + 0.3 * (g.r - 0.5)));
        o = vec4(mix(o.rgb, rock * PlanetDay(n, k.light), m), max(o.a, m));
    }
    o = PlanetMoonlet(k, o, PlanetOrbit(k, 1.55, 0.2 + PlanetTurn(0.5) / SKY_TAU), 0.07, vec3(0.7, 0.68, 0.66));
    return PlanetMoonlet(k, o, PlanetOrbit(k, 2.1, 0.63 + PlanetTurn(0.3) / SKY_TAU), 0.05, vec3(0.6, 0.62, 0.68));
}

/// A planet's fields.
struct SkyPlanet
{
    float gain;     // its amount
    vec2 at;        // where it stands, SkyPlace's degrees
    float size;     // degrees across
    vec2 tilt;      // how its axis leans, degrees
    float far;      // how far it is, the sun's distance being 1; 0 for a sun far beyond it
    vec3 c1, c2, c3;
};

/// Planet `i`: 0 Anadia .. 7 H'Catha.
SkyPlanet PlanetAt(int i)
{
#define CX_PLANET(N) SkyPlanet(N, N##_PLACE, N##_SIZE, N##_TILT, N##_FAR, N##_COL, N##_COL2, N##_COL3)
    return i == 0 ? CX_PLANET(ANADIA) : i == 1 ? CX_PLANET(COLIAR) : i == 2 ? CX_PLANET(TORIL) : i == 3 ? CX_PLANET(KARPRI)
         : i == 4 ? CX_PLANET(CHANDOS) : i == 5 ? CX_PLANET(GLYTH) : i == 6 ? CX_PLANET(GARDEN) : CX_PLANET(HCATHA);
#undef CX_PLANET
}

/// Planet `which`, `w`, toward `dir`: rgb its light, premultiplied, a its cover. `L` is the way to its light, in
/// `dir`'s frame.
vec4 Planet(int which, SkyPlanet w, vec3 dir, float pix, vec3 L)
{
    vec3 c = SkyPlace(w.at);
    float R = radians(0.5 * w.size), d = dot(dir, c);
    float reach = which == 5 ? 3.35 : which == 7 ? 2.25 : 1.6;
    // a point of light a boost makes easier to pick out: it swells and burns brighter (PLANETS_BOOST)
    float boost = max(PLANETS_BOOST, 0.0);
    if (d <= 0.05 || d < cos(min(max(R * reach, 8.0 * pix * (1.0 + 1.5 * boost)), 1.5)))
        return vec4(0.0);
    vec3 right, up, c1 = ApplyColorSpace(w.c1), c2 = ApplyColorSpace(w.c2), c3 = ApplyColorSpace(w.c3);
    SkyFace(c, 0.0, right, up);
    float unit = tan(R);
    PlanetPixel k;
    vec2 on = vec2(dot(dir, right), dot(dir, up)) / d;
    // a few pixels wide: a steady point of light
    float px = R / pix, point = 1.0 - smoothstep(1.5, 4.0, px);
    vec4 star = vec4(0.0);
    if (point > 0.0)
    {
        float s = max(0.9 * pix, R) * (1.0 + 0.7 * boost), e = dot(on, on) / (s * s);
        vec3 hue = mix(0.5 * (c1 + c2), vec3(1.0), 0.35);
        star = vec4(hue / max(max(hue.r, max(hue.g, hue.b)), 1e-3) * ((1.7 + 0.8 * boost) * exp(-e) + (0.06 + 0.16 * boost) * exp(-0.35 * sqrt(e))), 0.0) * point;
        if (point >= 1.0)
            return star;
    }
    k.p = on / unit;
    k.aa = max(pix / unit, 1e-4);
    // from the planet to its sun: a near one between us and the sun shows its dark side, a far one its full face
    L -= c * w.far;
    k.light = vec3(dot(L, right), dot(L, up), -dot(L, c));
    k.light /= max(length(k.light), 1e-4);
    vec2 a = radians(w.tilt);
    k.pole = vec3(sin(a.x) * cos(a.y), cos(a.x) * cos(a.y), sin(a.y));
    k.spin = PlanetTurn(1.0) + 1.3 * float(which);
    k.c1 = c1;
    k.c2 = c2;
    k.c3 = c3;
    float r2 = dot(k.p, k.p);
    vec3 n = r2 < 1.0 ? vec3(k.p, sqrt(1.0 - r2)) : vec3(k.p / sqrt(r2), 0.0);
    vec4 o = which == 0 ? PaintAnadia(k, n) : which == 1 ? PaintColiar(k, n) : which == 2 ? PaintToril(k, n)
           : which == 3 ? PaintKarpri(k, n) : which == 4 ? PaintChandos(k, n) : which == 5 ? PaintGlyth(k, n)
           : which == 6 ? PaintGarden(k) : PaintHcatha(k);
    return o * (1.0 - point) + star;
}

bool PlanetsAny() { return ANADIA + COLIAR + TORIL + KARPRI + CHANDOS + GLYTH + GARDEN + HCATHA > 0.0; }

/// The planets toward the pixel over the background `bg` (display-linear): `sky` the clear air there, in front of them,
/// `show` how much the clouds let through, `day` 0 night .. 1 day, `suns` the light of the suns' discs there, which
/// they hide even when pale. `hide` is the share of what lies behind them they hide.
vec3 Planets(vec3 bg, SkyPixel px, vec3 S, vec3 sky, float show, float day, vec3 suns, out float hide)
{
    hide = 0.0;
    vec3 dir = px.dir, L = dot(PLANETS_LIGHT, PLANETS_LIGHT) > 1e-4 ? normalize(PLANETS_LIGHT) : S;
    if (PLANETS_TURN > 0.5)
    {
        dir = SkyAtMidnight(dir);
        L = SkyAtMidnight(L);
    }
    // the air dims them low in the sky, in grey, as it does Selune
    float r0 = SkyEyeR();
    float ext = SkyLuma(SkyTransmittance(r0, max(px.dir.z, 0.0))) / max(SkyLuma(SkyTransmittance(r0, 1.0)), 1e-4);
    float over = show * smoothstep(-0.012, 0.004, px.dir.z);
    vec3 air = Shoulder(sky);
    // one planet at a time through one painter: inlined eight times over it would slow the whole dome, on or off
    for (int i = 7; i >= 0; i--)
    {
        SkyPlanet w = PlanetAt(i);
        if (w.gain <= 0.0)
            continue;
        vec4 o = Planet(i, w, dir, px.pix, L);
        float solid = mix(1.0, SkySat(max(2.0 * PLANETS_DAY, SkyLuma(suns))), day) * min(w.gain, 1.0) * over;
        float a = o.a * solid;
        bg = mix(bg, air, a) + o.rgb * (PLANET_GAIN * w.gain * ext * over * mix(1.0, PLANETS_DAY, day));
        hide = 1.0 - (1.0 - hide) * (1.0 - a);
    }
    return bg;
}

#endif
