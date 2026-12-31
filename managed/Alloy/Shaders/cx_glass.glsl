// Glass: a material that declares CxTransmission lets the scene behind it through instead of being blended over it.
// The pass hands the stage a copy of the frame so far (uFbColor, mipped, linear HDR) and the scene's depth (uFbDepth),
// and the composed pixel goes out whole: nothing is left for the blend unit but a fading part's own alpha.
// The record carries it in the words a glass material has no other use for: ext0 (transmission, perceptual roughness,
// index of refraction, thickness in metres) and ext1 (attenuation colour, attenuation distance in metres). A solid body
// (CxSolid) is as thick as it is, so its ext0.w helps to say where it lies.
#ifndef CX_GLASS_LIB
#define CX_GLASS_LIB
#include "cx_reactive.glsl"

layout(binding = 33) uniform sampler2D uFbColor;
layout(binding = 34) uniform sampler2D uFbDepth;

/// The least index of refraction a pane may have: vacuum's.
const float CX_GLASS_IOR_MIN = 1.0;
/// The texture alpha below which a pane thins out into a hole.
const float CX_GLASS_HOLE = 1.0 / 16.0;
/// The taps of a frosted pane's blur, and how many texels of its mip they reach: a linear mip is a box, and one tap of
/// it shows the box.
const int CX_GLASS_TAPS = 8;
const float CX_GLASS_REACH = 1.6;
/// The screen march of a pane's reflection: steps out to the reach, and halvings once it has crossed something.
const int CX_GLASS_STEPS = 20, CX_GLASS_REFINE = 5;
const float CX_GLASS_MARCH_M = 30.0;
/// The roughness past which a reflection is the probe's alone: a wide lobe's one ray stands for nothing.
const float CX_GLASS_SSR_ROUGH = 0.5;

/// What the synthesis leaves the composition: the share let through, the perceptual roughness ahead of the specular
/// anti-aliasing, and the tint of what comes through.
float gGlassT, gGlassRough;
vec3 gGlassTint;

/// What a glass record says in place of a specular colour (cx_core alloy::db::glass::look), whole numbers all four: which
/// texels are pane, the share of the scattered light that comes from the far side, and the room behind the pane, its
/// albedo, the light it gives off and its depth in metres (0 = none, the scene shows). In a solid body's record (solid: 1
/// rounded, 2 cut, 0 = none) the last three words say where the body is instead (CxGlassBodyOf), and it has no room.
struct CxGlassLook { int word; float far; vec3 room; vec3 glow; float deep; int solid; };

/// A colour of 24 bits: 16 steps to a doubling, 255 = 16, 0 = none.
vec3 CxGlassColour(float word)
{
    int w = int(word);
    vec3 q = vec3(w & 255, (w >> 8) & 255, (w >> 16) & 255);
    return exp2((q - 255.0) / 16.0 + 4.0) * step(0.5, q);
}
CxGlassLook CxGlassLookOf(vec4 rec)
{
    int word = int(rec.x), solid = (int(rec.w) >> 14) & 3;
    float far = float(word >> CX_PANE_BITS) / 31.0;
    if (solid != 0) return CxGlassLook(word, far, vec3(0.0), vec3(0.0), 0.0, solid);
    return CxGlassLook(word, far, CxGlassColour(rec.y), CxGlassColour(rec.z), float(int(rec.w) & 16383) * 0.01, 0);
}

/// The reflectance at normal incidence of one surface between air and index <paramref name="ior"/>.
float CxGlassF0(float ior)
{
    float r = (ior - 1.0) / (ior + 1.0);
    return r * r;
}

/// What both faces of a flat pane reflect, bounces between them included, from what one does.
float CxGlassPane(float f) { return 2.0 * f / (1.0 + f); }

/// A glass material in the engine's units, (specularity, roughness, metallicness), its specular colour beside it.
/// The metal of a packed ORM map is the lead between the panes: it lets nothing through and reflects its own colour.
/// A pane is clear unless the content says how rough it is: the roughness the engine makes up for a material that
/// names none would frost every window that only declares CxTransmission.
vec3 CxGlassPbr(vec4 m0, float stockRough, bool roughMap, float ormOn, vec3 orm, vec3 legacy, vec3 base, out vec3 specColor)
{
    bool orms = ormOn > 0.5;
    float metal = orms ? clamp(orm.b, 0.0, 1.0) : 0.0;
    float rough = 0.0;
    if (m0.y >= 0.0 || orms) rough = clamp((m0.y >= 0.0 ? m0.y : 1.0) * (orms ? orm.g : 1.0), 0.0, 1.0);
    else if (roughMap || stockRough > 0.0) rough = sqrt(clamp(legacy.y, 0.0, 1.0));
    float f = CxGlassF0(max(m0.z, CX_GLASS_IOR_MIN));
    if (m0.w <= 0.0) f = CxGlassPane(f);
    vec3 f0 = mix(vec3(f), base, metal);
    float spec = max(max(f0.r, f0.g), max(f0.b, 1e-4));
    specColor = f0 / spec;
    gGlassT = clamp(m0.x, 0.0, 1.0) * (1.0 - metal);
    gGlassRough = rough;
    gGlassTint = clamp(base, vec3(0.0), vec3(1.0));
    return vec3(spec, max(rough * rough, CX_ALPHA_MIN), metal);
}

/// A texel that is glass by <paramref name="pane"/> and the surface around it by the rest: each (specularity, roughness,
/// metallicness) with its specular colour beside it, the reflectance of the two mixed as light. The frame lets nothing through.
vec3 CxGlassFrame(float pane, vec3 frame, vec3 frameSpec, vec3 glass, inout vec3 glassSpec)
{
    vec3 f0 = mix(frameSpec * frame.x, glassSpec * glass.x, pane);
    float spec = max(max(f0.r, f0.g), max(f0.b, 1e-4));
    glassSpec = f0 / spec;
    gGlassT *= pane;
    gGlassRough = mix(sqrt(max(frame.y, 0.0)), gGlassRough, pane);
    return vec3(spec, mix(frame.yz, glass.yz, pane));
}

/// The light on the far side of a pane, as its near side takes its own: the ambient, the sun and the lamps that face it.
/// The maps' occlusion is the near side's and stays out.
vec3 CxGlassFar(vec3 P, vec3 N, vec3 Ng, float viewDist, bool shaded, vec3 matAmbient, vec3 matDiffuse)
{
    // what the walks read of the surface is turned round for as long as they run
    vec3 plane = cxShadowNg, near = cxAmbWalk;
    vec4 fade = cxSurfFade;
    cxShadowNg = -plane; cxSurfFade.xyz = -fade.xyz;
    float d = dot(-N, uAreaDir), raw = clamp(d, 0.0, 1.0), ndl = CxWrap(d, uWrapN);
    vec3 sun = uAreaDiffuse * (ndl * CxSurfFade(uAreaDir) * (shaded ? CxSunShadow(P, -N, ndl, raw) : 1.0));
    vec3 lamps = CxClusteredDiffuse(P, -N, viewDist);
    vec3 always = cxAmbWalk;   // the lamps of the ambient class, which have no side
    cxShadowNg = plane; cxSurfFade = fade; cxAmbWalk = near;
    vec3 shape = vec3(mix(1.0 - uAmbWrap, 1.0, raw));
    if (uMaterial.y > 0.0 && uProbeMips > 0.0) shape = mix(shape, max(CxAmbientShape(-N), vec3(0.15)), uMaterial.y);
    return (uAreaAmbient * shape * CxSkyView(P, -Ng) + always) * matAmbient + (sun + lamps - always) * matDiffuse;
}

/// The room behind a pane that has one (CxBacking): boxes of CX_ROOM_M wide and high and <paramref name="look"/>.deep deep,
/// set side by side behind the face. It is laid out from the world and not the texture, whose scale and turn say nothing of
/// metres: along the face from the middle of the map's tile (a tile's mesh may be one of many merged into one), or from
/// the model's own place for anything that can move, and up from the world's ground. Only the face's plane is asked of the
/// mesh, by its vertex normal where that is the triangle's own: a normal from screen derivatives has the last bits of the
/// position in it, and over a few metres the room would shiver.
const float CX_ROOM_M = 3.0;
vec3 CxGlassRoom(CxGlassLook look, vec3 P, vec3 V, vec3 Ng, vec3 dp1, vec3 dp2, vec4 place, float rough)
{
    vec3 c = cross(dp1, dp2);
    float l2 = dot(c, c);
    vec3 n = l2 > 0.0 ? c * inversesqrt(l2) : Ng;
    if (abs(dot(n, Ng)) > 0.95) n = Ng;
    if (dot(n, V) < 0.0) n = -n;
    vec3 across = normalize(cross(abs(n.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(0.0, 1.0, 0.0), n)), up = cross(n, across);
    // half a metre behind the face, for walls stand on the very edge of their tile
    vec3 from = place.w > 0.5 ? vec3(floor((P.xy - 0.5 * n.xy) * 0.1) * 10.0 + 5.0, 0.0) : place.xyz;
    vec2 at = vec2(dot(P - from, across), dot(P - from, up));
    vec3 ray = vec3(dot(-V, across), dot(-V, up), max(dot(V, n), 1e-3));
    vec2 in01 = fract(at / CX_ROOM_M);
    vec2 to = (step(vec2(0.0), ray.xy) - in01) * CX_ROOM_M / mix(vec2(-1.0), vec2(1.0), step(vec2(0.0), ray.xy))
              / max(abs(ray.xy), vec2(1e-4));
    float back = look.deep / ray.z, t = min(back, min(to.x, to.y));
    // the back wall faces the window; a floor takes more of its light than a ceiling, and one side wall more than the other
    float shade = t >= back ? 0.85 : to.y <= to.x ? (ray.y < 0.0 ? 1.0 : 0.45) : (ray.x < 0.0 ? 0.7 : 0.6);
    shade *= 1.0 - 0.65 * clamp(t * ray.z / look.deep, 0.0, 1.0);
    // a frosted pane shows no corners, and a room smaller than a few pixels has none to show
    float px = max(length(dp1), length(dp2)) / CX_ROOM_M;
    shade = mix(shade, 0.5, max(smoothstep(0.0, 0.6, rough), smoothstep(0.1, 0.4, px)));
    // lamps stand at uDayDim of their strength by day (1 at night and indoors); a lit window gives way to the sun twice over
    return (look.room * uAreaAmbient + look.glow * (uDayDim * uDayDim)) * shade;
}

/// The frame so far at <paramref name="uv"/>, blurred as roughness <paramref name="rough"/> scatters it.
vec3 CxGlassScene(vec2 uv, float rough)
{
    float lod = rough * float(textureQueryLevels(uFbColor) - 1);
    if (lod < 0.05) return textureLod(uFbColor, uv, 0.0).rgb;
    vec2 px = uPixel.xy * exp2(lod) * CX_GLASS_REACH;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < CX_GLASS_TAPS; i++)
    {
        // Vogel's spiral, half a step in: even over the disc at any count
        float r = sqrt((float(i) + 0.5) / float(CX_GLASS_TAPS)), a = float(i) * 2.39996323;
        sum += textureLod(uFbColor, uv + r * vec2(cos(a), sin(a)) * px, lod).rgb;
    }
    return sum / float(CX_GLASS_TAPS);
}

/// World point <paramref name="p"/> in the clip space the scene copy was drawn in (cx_ownlit_fs, past the engine block).
vec4 CxScreenClip(vec3 p);

/// The screen place of world point <paramref name="p"/>, its view distance in z.
vec3 CxGlassScreen(vec3 p)
{
    vec4 c = CxScreenClip(p);
    return vec3(c.xy / max(c.w, 1e-4) * 0.5 + 0.5, c.w);
}

/// Is <paramref name="uv"/> on the screen?
bool CxGlassOn(vec2 uv) { return all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0))); }

/// What the scene behind a point of glass sends through it. A flat pane bends light back on its way out, so it shows
/// what is straight behind; a solid one is entered at <paramref name="N"/> and left after its thickness along the bent
/// ray. A bent ray that lands on something nearer than the glass, or off the screen, reads straight through.
vec3 CxGlassBehind(vec3 P, vec3 V, vec3 N, float viewDist, float ior, float thickness, float rough)
{
    vec2 uv = gl_FragCoord.xy * uPixel.xy;
    if (thickness > 0.0)
    {
        vec3 at = CxGlassScreen(P + refract(-V, N, 1.0 / ior) * thickness);
        if (at.z > 0.0 && CxGlassOn(at.xy) && CxDepthViewZ(textureLod(uFbDepth, at.xy, 0.0).r, uDecalZ) >= viewDist)
            uv = at.xy;
    }
    return CxGlassScene(uv, rough);
}

/// Beer and Lambert: what is left of light that crossed <paramref name="dist"/> metres of a body that turns white into
/// <paramref name="att"/>'s colour every <c>att.w</c> metres. No distance, no loss.
vec3 CxGlassAbsorb(vec4 att, float dist)
{
    return att.w > 0.0 && dist > 0.0 ? pow(max(att.rgb, vec3(1e-4)), vec3(dist / att.w)) : vec3(1.0);
}

/// How far to trust a place on the screen: less and less over its outer tenth, past which there is nothing.
float CxGlassEdge(vec2 uv)
{
    vec2 edge = smoothstep(vec2(0.0), vec2(0.1), uv) * (1.0 - smoothstep(vec2(0.9), vec2(1.0), uv));
    return edge.x * edge.y;
}

/// What the screen shows along <paramref name="R"/> from world point <paramref name="P"/>, its alpha how far to trust it:
/// none where the ray leaves the screen, meets nothing or comes back at the eye. <paramref name="far"/> is how many metres
/// off it met something, or how far it was followed.
vec4 CxGlassMarch(vec3 P, vec3 R, vec3 V, float rough, out float far)
{
    far = CX_GLASS_MARCH_M;
    float keep = (1.0 - smoothstep(0.5 * CX_GLASS_SSR_ROUGH, CX_GLASS_SSR_ROUGH, rough)) * (1.0 - smoothstep(0.25, 0.75, dot(R, V)));
    if (keep <= 0.0) return vec4(0.0);
    float t0 = 0.0;
    for (int i = 1; i <= CX_GLASS_STEPS; i++)
    {
        // squared: close steps where a reflection touches what it mirrors, long ones past it
        float f = float(i) / float(CX_GLASS_STEPS), t1 = CX_GLASS_MARCH_M * f * f;
        vec3 at = CxGlassScreen(P + R * t1);
        if (at.z <= 0.0 || !CxGlassOn(at.xy)) return vec4(0.0);
        if (at.z > CxDepthViewZ(textureLod(uFbDepth, at.xy, 0.0).r, uDecalZ))
        {
            float a = t0, b = t1;
            for (int k = 0; k < CX_GLASS_REFINE; k++)
            {
                float m = 0.5 * (a + b);
                vec3 q = CxGlassScreen(P + R * m);
                if (q.z > CxDepthViewZ(textureLod(uFbDepth, q.xy, 0.0).r, uDecalZ)) b = m; else a = m;
            }
            vec3 hit = CxGlassScreen(P + R * b);
            // a ray that passed behind something, rather than onto it, is still this far under it after the halvings
            float under = hit.z - CxDepthViewZ(textureLod(uFbDepth, hit.xy, 0.0).r, uDecalZ);
            if (under > 0.1 + 0.02 * hit.z + 2.0 * (b - a)) return vec4(0.0);
            far = b;
            return vec4(min(CxGlassScene(hit.xy, rough), vec3(CX_SSR_MAX)), keep * CxGlassEdge(hit.xy) * (1.0 - f * f));
        }
        t0 = t1;
    }
    return vec4(0.0);
}
vec4 CxGlassReflect(vec3 P, vec3 R, vec3 V, float rough) { float far; return CxGlassMarch(P, R, V, rough, far); }

/// Where a solid body is in its mesh's own space (cx_core alloy::db::glass::body): the middle and the half sides of its
/// box, which the ellipsoid that stands for it fits.
struct CxGlassBody { vec3 at; vec3 size; float dispersion; };
CxGlassBody CxGlassBodyOf(vec4 rec, float third)
{
    ivec3 w = ivec3(vec3(rec.yz, third));
    int last = int(rec.w);
    ivec3 half10 = (w & 63) | ((ivec3(last, last >> 4, last >> 8) & 15) << 6);
    vec3 size = exp2(vec3(half10) / 60.0 - 10.0);
    return CxGlassBody((vec3(w >> 6) - 131072.0) / 128.0 * size, size, float(last >> 16) / 255.0);
}

/// Light through a solid body, followed back from the eye: where it comes out, which way it goes on, for red and for blue
/// too, and the metres it went inside.
struct CxGlassRay { vec3 from; vec3 along; vec3 red; vec3 blue; float went; };

/// How often light is thrown back inside a body before it is let out whatever its angle.
const int CX_GLASS_BOUNCES = 2;
/// Follows the view through a body entered at world point <paramref name="P"/> of a mesh whose normal there is
/// <paramref name="N"/>. The body is a sphere of radius 1 once its half sides are divided out, and a mesh that is no
/// ellipsoid is entered where the line from the middle to P meets it: a chord from a point s of that sphere along d ends
/// at -2 (s.d)/(d.d), which no angle makes unreal. A cut stone lets light out through facets: the directions from its middle
/// snapped to a lattice, so they are the body's and turn with it. <paramref name="px"/> is the metres a pixel spans, for
/// facets smaller than a few of those would only sparkle at random. A port of it is tested in cx_core alloy::db::glass;
/// change both.
CxGlassRay CxGlassThrough(CxGlassBody b, int solid, mat4 model, vec3 P, vec3 V, vec3 N, float ior, float px)
{
    mat3 turn = inverse(mat3(model)), back = transpose(turn);
    vec3 s = (turn * (P - model[3].xyz) - b.at) / b.size;
    float l2 = dot(s, s);
    s = l2 > 1e-8 ? s * inversesqrt(l2) : vec3(0.0, 0.0, 1.0);
    vec3 d = refract(-V, N, 1.0 / ior);
    if (dot(d, d) < 0.5) d = -V;
    float blunt = smoothstep(0.1, 0.4, px / max(length(model[0].xyz) * max(b.size.x, max(b.size.y, b.size.z)), 1e-4));
    float went = 0.0;
    vec3 face, on;
    for (int i = 0; i <= CX_GLASS_BOUNCES; i++)
    {
        vec3 ds = turn * d / b.size;
        float t = max(-2.0 * dot(s, ds) / max(dot(ds, ds), 1e-12), 0.0);
        s = normalize(s + t * ds);
        went += t;
        face = normalize(back * (s / b.size));
        if (solid == 2)
        {
            vec3 f = normalize(back * (normalize(floor(2.0 * s + 0.5)) / b.size));
            if (dot(d, f) > 0.05) face = normalize(mix(f, face, blunt));
        }
        on = refract(d, -face, ior);
        if (dot(on, on) > 0.0 || i == CX_GLASS_BOUNCES) break;
        d = reflect(d, -face);
    }
    CxGlassRay r;
    r.from = (model * vec4(b.at + s * b.size, 1.0)).xyz;
    r.along = dot(on, on) > 0.0 ? on : d;
    r.red = r.blue = r.along;
    r.went = went;
    if (b.dispersion > 0.0)
    {
        // KHR_materials_dispersion: the index of the green lies halfway between those of red and blue
        float apart = (ior - 1.0) * 0.025 * b.dispersion;
        vec3 red = refract(d, -face, ior - apart), blue = refract(d, -face, ior + apart);
        if (dot(red, red) > 0.0) r.red = red;
        if (dot(blue, blue) > 0.0) r.blue = blue;
    }
    return r;
}

/// What the scene sends along a ray out of a body: rgb already weighted by its alpha, which is how much of it the screen
/// could answer, and in <paramref name="env"/> what the area's probe has there, or <paramref name="standin"/> without one.
/// Red and blue are followed no further than green: they take the screen where they would be after as many metres.
vec4 CxGlassLeave(CxGlassRay r, vec3 V, float rough, float shade, vec3 standin, bool split, out vec3 env)
{
    float far;
    vec4 near = CxGlassMarch(r.from, r.along, V, rough, far);
    vec4 sum = vec4(near.rgb * near.a, near.a);
    // past everything it could have met, away from the eye: the sky or a far hill, which is on the screen where the ray points
    float away = smoothstep(0.0, 0.2, -dot(r.along, V));
    if (near.a < 1.0 && away > 0.0)
    {
        vec3 at = CxGlassScreen(r.from + r.along * CX_GLASS_MARCH_M);
        if (at.z > 0.0 && CxGlassOn(at.xy) && at.z <= CxDepthViewZ(textureLod(uFbDepth, at.xy, 0.0).r, uDecalZ))
        {
            float a = (1.0 - near.a) * away * CxGlassEdge(at.xy);
            sum += vec4(min(CxGlassScene(at.xy, rough), vec3(CX_SSR_MAX)) * a, a);
        }
    }
    bool probe = uProbeMips > 0.0;
    float lod = rough * (uProbeMips - 1.0);
    env = probe ? CxProbeFetch(uProbe, r.from, r.along, lod) * shade : standin;
    if (split)
    {
        vec3 red = CxGlassScreen(r.from + r.red * far), blue = CxGlassScreen(r.from + r.blue * far);
        if (sum.a > 0.0 && red.z > 0.0 && CxGlassOn(red.xy)) sum.r = min(CxGlassScene(red.xy, rough).r, CX_SSR_MAX) * sum.a;
        if (sum.a > 0.0 && blue.z > 0.0 && CxGlassOn(blue.xy)) sum.b = min(CxGlassScene(blue.xy, rough).b, CX_SSR_MAX) * sum.a;
        if (probe)
        {
            env.r = CxProbeFetch(uProbe, r.from, r.red, lod).r * shade;
            env.b = CxProbeFetch(uProbe, r.from, r.blue, lod).b * shade;
        }
    }
    return sum;
}
#endif
