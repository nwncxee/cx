//=============================================================================
//
// cx_se_motes.glsl
//
// The sky engine's motes (MOTES_*): embers, ash, sand or spores drifting in
// the air in front of the sky. The dome draws them last, over the clouds and
// the painted horizon, in the main view only; anything in the world in front
// of the sky hides them as it hides the sky.
//
// Three layers of them, each a shell about the eye at its own distance
// (MOTES_DEPTH: the nearest, the farthest and their geometric mean). The air
// is cut into cubes MOTE_CELL of the layer's distance on a side, with at most
// one mote to a cube, set inside it with room to sway (MOTES_SWIRL), to streak
// and to be drawn whole; a pixel walks the few cubes its ray crosses within
// its shell. Each mote has its own size, life and phase from its cube's hash,
// and fades in and out at the shell's edges and as MOTES_GATHER thins it, so
// none pops. The cubes drift with MOTES_DRIFT: the field is the drift times
// the clock, modulo MOTE_SPAN, which every layer's cubes tile, so it keeps
// its grain all day and only jumps where the clock wraps at midnight. A mote
// sits at its true place in the world: near layers sweep past as the camera
// circles the player, far ones hang in the distance.
//
// Glowing motes (MOTES_GLOW) add their light in display terms after the
// shoulder, so they read by day and by night; dull ones are lit like the
// clouds -- the sky's light and the sun's, less under a closed deck, kept at
// night only as much as the clouds' own (NIGHT_CLOUD_LIGHT) -- and cover what
// is behind them.
//=============================================================================

#ifndef CX_SE_MOTES
#define CX_SE_MOTES

const float MOTE_CELL = 0.08;       // a cube's side over its layer's distance
const float MOTE_SPAN = 4096.0;     // m: the drift wraps at this; every layer's cubes tile it
const float MOTE_BAND = 0.6;        // a shell's half-thickness, in cubes
const int MOTE_WALK = 5;            // cubes a ray walks through a shell: its 1.2 cubes cross at most 4 walls
const float MOTE_ROOM = 0.1;        // a mote's reach (radius, sway, streak) inside its cube, in cubes
const float MOTE_STREAK = 0.06;     // s of its motion a glowing mote smears over

/// How far the field has drifted at clock `time` (s), modulo MOTE_SPAN in each axis. The clock is split at 1024 s so
/// no product grows past the float's grain: the motes move smoothly at any hour.
vec3 MoteShift(float time)
{
    float hi = floor(time / 1024.0);
    float lo = time - hi * 1024.0;
    vec3 whole = mod(mod(MOTES_DRIFT * 1024.0, MOTE_SPAN) * hi, MOTE_SPAN);
    return mod(whole + MOTES_DRIFT * lo, MOTE_SPAN);
}

/// Distance from the origin to the segment a..b.
float MoteSegDist(vec3 a, vec3 b)
{
    vec3 ab = b - a;
    float k = SkySat(-dot(a, ab) / max(dot(ab, ab), 1e-12));
    return length(a + ab * k);
}

/// One layer at distance `R` toward `dir`, seen from `o`, the eye in the drifting field (m). Adds, front to back,
/// the glowing motes' light to `glow` and the dull ones' cover and light to `flake` (premultiplied rgb, cover).
void MoteLayer(int layer, float R, vec3 o, vec3 dir, float pix, float time, vec3 flakeLit, inout vec3 glow,
               inout vec4 flake)
{
    float n = max(floor(MOTE_SPAN / (MOTE_CELL * R) + 0.5), 1.0);
    int ni = int(n);
    float s = MOTE_SPAN / n;
    float h = MOTE_BAND * s;
    float t0 = max(R - h, 0.0), t1 = R + h;
    vec3 p = o + dir * t0;
    ivec3 c = ivec3(floor(p / s));
    vec3 d = vec3(abs(dir.x) < 1e-6 ? 1e-6 : dir.x, abs(dir.y) < 1e-6 ? 1e-6 : dir.y, abs(dir.z) < 1e-6 ? 1e-6 : dir.z);
    ivec3 stp = ivec3(sign(d));
    vec3 tMax = ((vec3(c) + max(vec3(stp), 0.0)) * s - p) / d;
    vec3 tDel = s / abs(d);
    vec3 toward = MOTES_TOWARD;
    bool aim = dot(toward, toward) > 1e-6;
    toward = aim ? normalize(toward) : toward;
    vec3 col = ApplyColorSpace(MOTES_COL), col2 = ApplyColorSpace(MOTES_COL2);
    float body = 1.0 - SkySat(MOTES_GLOW);
    float tc = 0.0;
    for (int k = 0; k < MOTE_WALK && t0 + tc <= t1; k++)
    {
        ivec3 w = ((c % ni) + ni) % ni;
        vec3 h1 = SkyHash3(w + ivec3(layer * 4099, 0, 0));
        if (h1.x < MOTES)       // a cube that holds no mote at this MOTES costs only its hash
        {
            vec3 h2 = fract(h1.yzx * vec3(61.37, 47.91, 83.13) + h1.zxy * 17.0);
            // its place in the cube, its sway about it, and its streak behind it, all within MOTE_ROOM of the walls
            vec3 sway = MOTES_SWIRL * (0.5 * MOTE_ROOM * s) * sin(time * (0.4 + 0.6 * h2.zxy) + 6.2831853 * h1.yzx);
            vec3 m = (vec3(c) + 2.0 * MOTE_ROOM + (1.0 - 4.0 * MOTE_ROOM) * h2) * s + sway;
            vec3 v = m - o;
            float along = dot(v, dir);
            float dist = length(v);
            float band = SkySat((h - abs(dist - R)) / (0.4 * h));
            vec3 md = v / max(dist, 1e-3);
            float crowd = aim ? exp(MOTES_GATHER * (dot(md, toward) - 1.0)) : exp(-MOTES_GATHER * max(md.z, 0.0));
            float alive = SkySat((MOTES * crowd - h1.x) * 12.0) * band;
            vec3 a = v - dir * along;
            float reach = (MOTES_SIZE * 2.2 + MOTE_ROOM * s) / max(along, 1e-3) * 4.0 + 6.0 * pix;
            if (alive > 0.0 && along > 0.0 && dot(a, a) < reach * reach * along * along)
            {
                // most are small and a few large, as sparks and flakes are
                float r = min(MOTES_SIZE * (0.4 + 1.8 * h1.y * h1.y * h1.y), 0.5 * MOTE_ROOM * s);
                vec3 tail = MOTES_DRIFT * MOTE_STREAK;
                tail *= min(1.0, 0.5 * MOTE_ROOM * s / max(length(tail), 1e-6));
                vec3 b = (v - tail) - dir * dot(v - tail, dir);
                float ang = MoteSegDist(a, b) / along;
                float rad = r / along;
                float sigma = max(rad, 0.7 * pix);
                float len = length(a - b) / along;
                // the same light however small or smeared: a mote under a pixel dims instead of flickering
                float cov = exp(-0.5 * ang * ang / (sigma * sigma)) * (rad * rad) / (sigma * sigma) * sigma / (sigma + 0.4 * len);
                cov *= alive;
                if (MOTES_GLOW > 0.0)
                {
                    // a life: it flares, flickers, cools toward MOTES_COL2 and goes out, each on its own clock
                    float life = fract(time / (2.5 + 3.0 * h1.z) + h2.x);
                    float env = SkySat(life * 6.0) * (1.0 - life) * (1.0 - life) * 1.44;
                    float flick = 0.75 + 0.25 * sin(time * (11.0 + 9.0 * h2.y) + 40.0 * h1.z);
                    float lit = mix(1.0, env * flick, MOTES_TWINKLE);
                    // a hot core and the faint bloom about it
                    float bloom = 3.0 * sigma;
                    float halo = 0.12 * exp(-0.5 * ang * ang / (bloom * bloom)) * (rad * rad) / (sigma * sigma) * alive;
                    glow += (1.0 - flake.a) * mix(col, col2, life * MOTES_TWINKLE) * (MOTES_GLOW * lit * (cov + halo));
                }
                float cover = SkySat(cov * body);
                flake.rgb += (1.0 - flake.a) * cover * flakeLit * (0.7 + 0.6 * h2.y);
                flake.a += (1.0 - flake.a) * cover;
            }
        }
        // the next cube along the ray
        if (tMax.x < tMax.y && tMax.x < tMax.z) { c.x += stp.x; tc = tMax.x; tMax.x += tDel.x; }
        else if (tMax.y < tMax.z) { c.y += stp.y; tc = tMax.y; tMax.y += tDel.y; }
        else { c.z += stp.z; tc = tMax.z; tMax.z += tDel.z; }
    }
}

/// The motes over `col`, the dome's colour so far (after its shoulder): the dull ones cover it, the glowing ones add to
/// it. `S` is the sun's direction, `starNight` how far into the night.
vec3 Motes(SkyPixel px, vec3 col, vec3 S, float starNight)
{
    float time = px.time;
    vec3 o = cxEye - MoteShift(time);
    // a dull mote's light, display-linear: the sky's and the sun's (less under a closed deck) on its colour, kept at
    // night as the clouds keep theirs
    vec3 lightIn = SkyConst(SKYC_AMBIENT).rgb + SkyConst(SKYC_SUN_EYE).rgb * (max(S.z, 0.0) * (1.0 - 0.85 * SkyDeckClosed()));
    vec3 flakeLit = ApplyColorSpace(MOTES_COL) * lightIn * (px.K / SKY_PI) * mix(1.0, NIGHT_CLOUD_LIGHT, starNight);
    vec3 glow = vec3(0.0);
    vec4 flake = vec4(0.0);
    float near = MOTES_DEPTH.x, far = max(MOTES_DEPTH.y, MOTES_DEPTH.x);
    for (int i = 0; i < 3; i++)
        MoteLayer(i, near * pow(far / near, 0.5 * float(i)), o, px.dir, px.pix, time, flakeLit, glow, flake);
    return col * (1.0 - flake.a) + Shoulder(flake.rgb) + glow;
}

#endif // CX_SE_MOTES
