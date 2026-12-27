// The area change's look. A server ships its own cx_areachange.shd to replace it: this one function, which answers the
// colour of one pixel (display space) from what cx_areachangein hands it.
//
// The stock looks, by a.style:
//   mist    the old area breaks into flakes, the far ones first, that stream past the camera; the way between is drifting
//           mist in the colours of the area; the new area's flakes stream out of it into place, the near ones first
//   tiles   the areas are taken down and put up tile by tile, over a floor of light
//   sketch  the colour runs out of the old area and leaves it a drawing; the new one is drawn, then coloured
//   embers  the old area burns away, and the new one burns through the ash
//   fade    the old area sinks into its own colours and the new one rises out of them; nothing moves
const int CX_FLAKE_STEPS = 12;
float CxHash(vec2 p)
{
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
float CxSoft(vec2 p)
{
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(CxHash(i), CxHash(i + vec2(1, 0)), f.x), mix(CxHash(i + vec2(0, 1)), CxHash(i + vec2(1, 1)), f.x), f.y);
}
float CxSoft4(vec2 p) { return CxSoft(p) * 0.5 + CxSoft(p * 2.03 + 17.1) * 0.27 + CxSoft(p * 4.1 + 5.7) * 0.15 + CxSoft(p * 8.3 + 41.0) * 0.08; }

/// The picture's colours with every shape gone: a coarse grid of averages, smoothly joined.
vec3 CxWash(bool fresh, vec2 uv)
{
    const vec2 GRID = vec2(4.0, 3.0);
    vec2 g = clamp(uv, 0.0, 1.0) * GRID - 0.5, i = floor(g), f = smoothstep(0.0, 1.0, g - i);
    vec3 sum = vec3(0.0);
    for (int n = 0; n < 16; n++)
    {
        vec2 node = vec2(n & 1, (n >> 1) & 1), tap = vec2((n >> 2) & 1, n >> 3) * 0.44 - 0.22;
        vec2 at = clamp((i + node + 0.5 + tap) / GRID, 0.02, 0.98);
        vec2 w = mix(1.0 - f, f, node);
        sum += (fresh ? CxAreaNew(at) : CxAreaOld(at)) * w.x * w.y * 0.25;
    }
    return sum;
}

/// The mist between the areas: three sheets of it growing towards the camera, one always coming as another passes.
float CxMist(vec2 p, float t, float seed)
{
    float sum = 0.0;
    for (int n = 0; n < 3; n++)
    {
        float life = fract(t * 0.16 + float(n) / 3.0), turn = floor(t * 0.16 + float(n) / 3.0);
        float size = mix(3.4, 0.9, life * life * (3.0 - 2.0 * life));
        vec2 q = p * size + vec2(float(n) * 7.3 + turn * 3.1, seed * 57.0);
        q += (vec2(CxSoft(q * 0.9 + t * 0.10), CxSoft(q * 0.9 + 9.2 - t * 0.08)) - 0.5) * 1.3;
        sum += CxSoft4(q) * sin(life * 3.14159);
    }
    return sum / 1.8;
}

/// Motes in the mist, passing the camera.
float CxMotes(vec2 p, float t, float seed)
{
    float sum = 0.0;
    for (int n = 0; n < 4; n++)
    {
        float life = fract(t * 0.22 + float(n) * 0.25), turn = floor(t * 0.22 + float(n) * 0.25);
        vec2 q = p * mix(11.0, 2.2, life) + vec2(turn * 5.7 + float(n) * 13.0, seed * 91.0);
        vec2 i = floor(q);
        float h = CxHash(i + 3.7), k = CxHash(i + 71.3);
        vec2 at = i + 0.5 + 0.3 * vec2(sin(h * 40.0 + t * 0.9), cos(k * 40.0 + t * 0.7));
        float r = length(q - at), size = 0.03 + 0.05 * k * k;
        sum += step(0.62, h) * smoothstep(size, 0.0, r) * sin(life * 3.14159);
    }
    return sum;
}

/// Which way a flake at p drifts: past the camera, upwards a little, and never straight.
vec2 CxDrift(vec2 p, float seed)
{
    vec2 swirl = vec2(CxSoft(p * 3.1 + seed * 31.0), CxSoft(p * 3.1 + 11.0 - seed * 17.0)) - 0.5;
    return p * 0.42 + swirl * 0.38 + vec2(0.0, -0.10);
}

/// One picture as flakes: colour, and how much of the pixel they cover. t runs the picture's breaking up, 0 whole.
vec4 CxFlakes(CxAreaChange a, bool fresh)
{
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    vec2 drift = CxDrift(p, a.seed) * (fresh ? -1.0 : 1.0);
    vec4 sum = vec4(0.0);
    for (int n = 0; n < CX_FLAKE_STEPS && sum.a < 0.99; n++)
    {
        float m = float(n) / float(CX_FLAKE_STEPS - 1);
        m *= m;   // the steps lie close together where the flakes are slow
        vec2 q = p - drift * m, uv = q / vec2(a.aspect, 1.0) + 0.5;
        if (any(greaterThan(abs(uv - 0.5), vec2(0.5)))) continue;
        vec4 at = fresh ? CxAreaNewAt(uv) : CxAreaOldAt(uv);
        float far = at.w > 0.0 ? 1.0 - exp(-length(at.xyz) / 14.0) : 1.0;
        float grain = CxSoft(q * 46.0) * 0.6 + CxSoft(q * 110.0) * 0.4, patchy = CxSoft(q * 7.0 + a.seed * 9.0);
        float gone;   // how far this flake is from home: 0 in place, 1 dissolved
        if (fresh) gone = 1.0 - clamp((a.arrive + 0.10 - far * 0.52 - patchy * 0.14) / 0.36, 0.0, 1.0);
        else gone = clamp((a.time - (1.0 - far) * 0.13 - patchy * 0.07 + 0.03) / 0.33, 0.0, 1.0);
        // the drift is gone squared, so in gone itself the steps are even
        float here = clamp(1.0 - abs(gone - float(n) / float(CX_FLAKE_STEPS - 1)) * float(CX_FLAKE_STEPS - 1), 0.0, 1.0);
        float left = gone <= 0.0 ? 1.0 : smoothstep(gone * 1.15 - 0.12, gone * 1.15, grain);
        vec3 col = fresh ? CxAreaNew(uv) : CxAreaOld(uv);
        col *= 1.0 + 0.9 * gone * (1.0 - gone) * 2.0;
        float cover = here * left * (1.0 - sum.a);
        sum += vec4(col * cover, cover);
    }
    return sum;
}

vec3 CxLookMist(CxAreaChange a)
{
    // front to back: the area coming, the area going, and the mist behind both where they leave any of the pixel
    vec4 sum = a.arrive > 0.0 ? CxFlakes(a, true) : vec4(0.0);
    if (sum.a > 0.99) return sum.rgb / sum.a;
    if (a.leave < 1.0)   // gone by then: past it the game may hold a frame for a second, and only mist may stand still
    {
        vec4 old = CxFlakes(a, false);
        sum += old * (1.0 - sum.a);
        if (sum.a > 0.99) return sum.rgb / sum.a;
    }
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    vec3 wash = CxWash(false, a.uv);
    if (a.arrive > 0.0) wash = mix(wash, CxWash(true, a.uv), smoothstep(0.0, 0.6, a.arrive));
    float mist = CxMist(p, a.time + 3.0, a.seed);
    float ahead = exp(-dot(p, p) * 3.5) * (0.25 + 0.75 * a.progress);   // a light ahead that grows with the loading bar
    vec3 col = (wash + 0.012) * (0.22 + 2.6 * mist * mist) * (1.0 + 0.7 * ahead);
    col += (wash * 1.6 + 0.05) * CxMotes(p, a.time + 5.0, a.seed);
    return sum.rgb + col * (1.0 - sum.a);
}

// ---- tiles ----
const float CX_TILE = 10.0, CX_SLAB = 2.5;   // metres: the game's own tile, and the slabs it goes and comes in

/// The floor the player stands on where the pixel's line of sight meets it: metres from the player, and 1; 0 above the horizon.
vec4 CxFloor(bool fresh, vec2 uv)
{
    mat4 inv = fresh ? uNewInvVp : uOldInvVp;
    vec3 player = fresh ? uNewAt.xyz : uOldAt.xyz;
    vec2 at = vec2(uv.x, 1.0 - uv.y) * 2.0 - 1.0;
    vec4 a = inv * vec4(at, 1.0, 1.0), b = inv * vec4(at, 0.02, 1.0);
    vec3 from = a.xyz / a.w - player, dir = b.xyz / b.w - player - from;
    float t = dir.z < -1e-5 ? -from.z / dir.z : -1.0;
    return t > 0.0 ? vec4(from + dir * t, 1.0) : vec4(0.0);
}
/// One picture's tiles: colour, and how much of it stands. The far ones are first to go and last to come.
vec4 CxTiles(CxAreaChange a, bool fresh)
{
    vec4 at = fresh ? CxAreaNewAt(a.uv) : CxAreaOldAt(a.uv);
    vec3 player = fresh ? uNewAt.xyz : uOldAt.xyz;
    vec2 slab = floor((at.xy + player.xy) / CX_SLAB);
    float far = at.w > 0.0 ? 1.0 - exp(-length((slab + 0.5) * CX_SLAB - player.xy) / 12.0) : 1.0;
    float order = clamp(far * 0.72 + CxHash(slab + a.seed * 97.0) * 0.28, 0.0, 1.0);
    float t = fresh ? (a.arrive * 1.05 - order * 0.72) / 0.30 : 1.0 - (a.time / 0.42 - (1.0 - order) * 0.62) / 0.36;
    if (at.w <= 0.0) t = fresh ? (a.arrive - 0.45) / 0.35 : 1.0 - a.leave * 2.2;
    // a tile stands from the ground up: its tops go first and come last
    float up = at.w > 0.0 ? clamp(at.z / 7.0 + 0.25, 0.0, 1.0) : 0.5;
    float line = clamp(t, 0.0, 1.0) * 1.25 - up, there = at.w > 0.0 ? smoothstep(0.0, 0.10, line) : clamp(t, 0.0, 1.0);
    vec3 col = fresh ? CxAreaNew(a.uv) : CxAreaOld(a.uv);
    float lit = at.w > 0.0 && t < 1.0 ? exp(-abs(line - 0.05) * 14.0) * smoothstep(0.0, 0.08, t) : 0.0;
    vec3 glow = CxWash(fresh, a.uv) * 1.8 + vec3(0.14, 0.20, 0.30);
    return vec4(col * there + glow * lit, clamp(there + lit * 0.6, 0.0, 1.0));
}
/// The bare grid the tiles stand on, its fields lighting up in turn.
vec3 CxGrid(CxAreaChange a, bool fresh, vec3 wash)
{
    vec4 at = CxFloor(fresh, a.uv);
    vec3 col = wash * 0.16 * (1.0 - 0.5 * a.uv.y) + vec3(0.006, 0.009, 0.014);
    if (at.w <= 0.0) return col;
    float haze = exp(-length(at.xy) / 26.0);
    vec2 g = (at.xy + (fresh ? uNewAt.xy : uOldAt.xy)) / CX_SLAB, slab = floor(g), w = max(fwidth(g), 1e-4);
    vec2 e = abs(fract(g - 0.5) - 0.5) / w, big = g * CX_SLAB / CX_TILE, f = abs(fract(big - 0.5) - 0.5) * CX_TILE / CX_SLAB / w;
    float seen = clamp(0.35 / max(w.x, w.y), 0.0, 1.0);
    float line = (1.0 - smoothstep(0.4, 1.8, min(e.x, e.y))) * 0.35 * seen + (1.0 - smoothstep(0.8, 2.6, min(f.x, f.y))) * 0.75;
    float h = CxHash(slab + 13.0 + a.seed * 31.0), beat = 0.5 + 0.5 * sin(a.time * (1.1 + 1.3 * h) + h * 40.0);
    vec2 inner = abs(fract(g) - 0.5);
    float field = smoothstep(0.49, 0.40, max(inner.x, inner.y)) * pow(beat, 5.0) * seen;
    vec3 light = wash * 2.2 + vec3(0.07, 0.11, 0.17);
    return col + light * haze * (line + field * (0.55 + 0.35 * a.progress));
}
vec3 CxLookTiles(CxAreaChange a)
{
    vec3 wash = CxWash(false, a.uv);
    vec3 back = CxGrid(a, false, wash) * smoothstep(0.0, 0.3, a.time);
    if (a.arrive > 0.0) back = mix(back, CxGrid(a, true, CxWash(true, a.uv)), smoothstep(0.0, 0.35, a.arrive));
    vec4 top = a.arrive > 0.0 ? CxTiles(a, true) : a.leave < 1.0 ? CxTiles(a, false) : vec4(0.0);
    return top.rgb + back * (1.0 - top.a);
}

// ---- sketch ----
float CxLuma(vec3 c) { return dot(c, vec3(0.30, 0.59, 0.11)); }
/// How much ink the pixel holds: the outlines of what stands there, and hatching where it is dark.
float CxInk(CxAreaChange a, bool fresh)
{
    // drawn again a few times a second, never twice with quite the same hand
    float hand = floor(a.time * 5.0);
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    vec2 slip = (vec2(CxSoft(p * 9.0 + hand * 7.1), CxSoft(p * 9.0 + 31.0 + hand * 3.7)) - 0.5) * 0.0045;
    vec2 uv = a.uv + slip, px = vec2(1.0 / a.aspect, 1.0) * 0.0013;
    vec4 c = fresh ? CxAreaNewAt(uv) : CxAreaOldAt(uv);
    float edge = 0.0, tone = 0.0, here = c.w > 0.0 ? length(c.xyz) : 400.0;
    for (int n = 0; n < 2; n++)
    {
        vec2 o = n == 0 ? vec2(px.x, 0.0) : vec2(0.0, px.y);
        vec4 l = fresh ? CxAreaNewAt(uv - o) : CxAreaOldAt(uv - o), r = fresh ? CxAreaNewAt(uv + o) : CxAreaOldAt(uv + o);
        float dl = l.w > 0.0 ? length(l.xyz) : 400.0, dr = r.w > 0.0 ? length(r.xyz) : 400.0;
        edge = max(edge, abs(1.0 / dl + 1.0 / dr - 2.0 / here) * here);
        float tl = CxLuma(fresh ? CxAreaNew(uv - o * 1.5) : CxAreaOld(uv - o * 1.5)), tr = CxLuma(fresh ? CxAreaNew(uv + o * 1.5) : CxAreaOld(uv + o * 1.5));
        tone = max(tone, abs(tl - tr));
    }
    float ink = max(smoothstep(0.012, 0.06, edge), smoothstep(0.05, 0.22, tone) * 0.75);
    float lit = CxLuma(fresh ? CxAreaNew(uv) : CxAreaOld(uv)), dark = (1.0 - smoothstep(0.02, 0.34, lit)) * smoothstep(0.003, 0.03, lit);
    vec2 q = p + slip * 1.5;
    // strokes of uneven weight that start and stop, none where there is nothing to shade
    vec2 bend = vec2(CxSoft(q * 5.0), CxSoft(q * 5.0 + 23.0)) * 0.05;
    float along = CxSoft(vec2((q.x - q.y) * 7.0, floor((q.x + q.y + bend.x) * 58.0) * 3.7 + hand));
    float one = abs(fract((q.x + q.y + bend.x) * 58.0) - 0.5), two = abs(fract((q.x * 0.35 - q.y + bend.y) * 66.0) - 0.5);
    float press = smoothstep(0.30, 0.62, along) * (c.w > 0.0 ? 1.0 : 0.3);
    ink = max(ink, smoothstep(0.24, 0.05, one) * smoothstep(0.30, 0.75, dark) * 0.50 * press);
    ink = max(ink, smoothstep(0.20, 0.05, two) * smoothstep(0.72, 0.98, dark) * 0.34 * press * smoothstep(0.35, 0.7, CxSoft(q * 6.0 + 50.0)));
    return ink;
}
vec3 CxLookSketch(CxAreaChange a)
{
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    float grain = CxSoft(p * 210.0) * 0.5 + CxSoft(p * 34.0) * 0.5, blot = CxSoft4(p * 3.2 + a.seed * 40.0);
    vec3 paper = vec3(0.58, 0.51, 0.41) * (0.88 + 0.16 * grain) * (1.0 - 0.42 * dot(p, p));
    const vec3 INK = vec3(0.13, 0.095, 0.075);
    // what was drawn wears off while the way is long, but some of it always stays to look at
    float worn = 0.55 * smoothstep(0.35, 0.75, CxSoft4(p * 2.1 + vec2(0.0, a.time * 0.05) + a.seed * 9.0)) * smoothstep(0.8, 3.0, a.time);
    vec3 pic;
    float ink, soak;
    if (a.arrive > 0.0)
    {
        vec4 at = CxAreaNewAt(a.uv);
        float far = at.w > 0.0 ? 1.0 - exp(-length(at.xyz) / 16.0) : 1.0;
        ink = CxInk(a, true) * smoothstep(0.0, 0.12, a.arrive * 1.7 - far * 0.45);
        soak = smoothstep(0.0, 0.30, a.arrive * 1.55 - 0.18 - far * 0.35 - blot * 0.45);
        pic = CxAreaNew(a.uv);
        // the old drawing goes as the new one comes
        if (a.arrive < 0.35) ink = max(ink, CxInk(a, false) * (1.0 - worn) * (1.0 - smoothstep(0.0, 0.35, a.arrive)));
    }
    else
    {
        ink = CxInk(a, false) * (1.0 - worn);
        soak = 1.0 - smoothstep(0.0, 0.32, a.time * 1.75 - blot * 0.42);
        pic = CxAreaOld(a.uv);
    }
    vec3 page = mix(paper, INK, ink * 0.92);
    // colour dries last at a blot's rim
    float rim = soak * (1.0 - soak) * 4.0;
    return mix(page, pic, soak) * (1.0 - 0.25 * rim);
}

// ---- embers ----
vec3 CxFire(float x) { return vec3(1.25, 0.42, 0.10) * x + vec3(0.9, 0.75, 0.35) * x * x * x; }
vec3 CxLookEmbers(CxAreaChange a)
{
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    float n = CxSoft4(p * 4.2 + a.seed * 63.0), fine = CxSoft4(p * 17.0 + 5.0);
    vec3 wash = CxWash(false, a.uv);
    // the bed: ash that breathes, brighter as the load goes on
    float breath = CxSoft(p * 2.2 + vec2(a.time * 0.16, -a.time * 0.11)), vein = 1.0 - abs(n * 2.0 - 1.0);
    vec3 bed = wash * 0.05 + vec3(0.022, 0.018, 0.017) * (0.6 + fine);
    bed += CxFire(pow(vein, 14.0) * breath * breath * (0.30 + 0.30 * a.progress));
    float glow = smoothstep(0.62, 0.30, length(p - vec2(0.0, 0.62)));
    bed += vec3(0.16, 0.045, 0.012) * glow * (0.55 + 0.45 * breath);
    for (int i = 0; i < 3; i++)
    {
        float s = 7.0 + float(i) * 5.0;
        vec2 q = p * s + vec2(sin(a.time * 0.7 + p.y * 3.0 + float(i)) * 0.5, a.time * (1.5 + 0.5 * float(i)));
        vec2 cell = floor(q);
        float h = CxHash(cell + float(i) * 17.0 + 3.0), k = CxHash(cell + 91.0);
        vec2 at = cell + 0.5 + 0.32 * vec2(sin(k * 30.0 + a.time), cos(h * 30.0));
        float life = 0.5 + 0.5 * sin(a.time * (1.5 + 2.0 * k) + h * 50.0);
        bed += CxFire(step(0.80, h) * smoothstep(0.085, 0.0, length(q - at)) * life * smoothstep(-0.45, 0.35, p.y));
    }
    if (a.arrive > 0.0)
    {
        // out from the middle of the screen, where the player stands
        float t = a.arrive * 1.75 - length(p) * 0.85 - n * 0.42 + 0.10, there = smoothstep(0.0, 0.05, t);
        vec3 col = CxAreaNew(a.uv) * (1.0 - 0.6 * smoothstep(0.16, 0.0, t));
        return mix(bed, col, there) + CxFire(exp(-abs(t - 0.02) * 26.0) * (0.55 + 0.6 * fine)) * (1.0 - smoothstep(0.7, 0.95, a.arrive));
    }
    float t = a.time / 0.42 * 1.25 - (0.75 - length(p) * 0.55) - n * 0.62 + 0.10;   // in from the edges
    if (a.leave >= 1.0) return bed;
    vec3 col = CxAreaOld(a.uv) * (1.0 - 0.8 * smoothstep(-0.16, 0.0, t));
    return mix(col, bed, smoothstep(0.0, 0.05, t)) + CxFire(exp(-abs(t - 0.02) * 24.0) * (0.55 + 0.6 * fine)) * smoothstep(0.0, 0.05, a.time);
}

// ---- fade ----
vec3 CxLookFade(CxAreaChange a)
{
    vec2 p = (a.uv - 0.5) * vec2(a.aspect, 1.0);
    vec3 rest = CxWash(false, a.uv) * (0.30 + 0.20 * a.progress) * (1.0 - 0.6 * dot(p, p));
    vec3 col = mix(CxAreaOld(a.uv), rest, smoothstep(0.0, 1.0, a.leave));
    return a.arrive > 0.0 ? mix(col, CxAreaNew(a.uv), smoothstep(0.0, 0.75, a.arrive)) : col;
}

vec3 CxAreaChangeShade(CxAreaChange a)
{
    switch (a.style)
    {
        case CX_AREA_TILES: return CxLookTiles(a);
        case CX_AREA_SKETCH: return CxLookSketch(a);
        case CX_AREA_EMBERS: return CxLookEmbers(a);
        case CX_AREA_FADE: return CxLookFade(a);
        default: return CxLookMist(a);
    }
}
