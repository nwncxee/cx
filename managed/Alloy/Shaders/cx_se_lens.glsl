//=============================================================================
// cx_se_lens -- sky pass, every frame: the sun's flare in the camera's
// glass (skyLens, half resolution). The host adds it over the whole frame,
// sky and scene alike, after its tone curve (#pragma cx_overlay).
//
// What a lens does with a sun in frame: the aperture's six blades draw a
// starburst around it, the glass's faint inner reflections draw ghosts of the
// aperture down the line through the frame's centre -- each with its coating's
// tint and a fringe where the glass splits the colours -- one wide ring, and a
// veil of scattered light over everything. All of it follows the disc the dome
// draws: its colour and brightness through the air, the part of it the dome
// showed last frame (skyConst's SKYC_LENS: behind a roof, a tree, the player,
// the hills on the horizon or a cloud, it showed less), and an eclipse. The
// flare comes from that part -- a sun half behind a wall flares from the half
// in view -- and fades faster than the disc is covered. It reddens and dims as
// the sun sets, and goes as a cloud crosses. Off while the engine turns the
// flare off (SKY_LENS = 0).
//=============================================================================
#include "cx_se_bodies.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyLens;

// The flare's look is the profile's sun layer: LENS_BLADES_ROT the aperture's turn, LENS_SPIKES and
// LENS_SPIKE_LEN the starburst, LENS_RAYS the glare rays, LENS_RING, LENS_VEIL, LENS_FRINGE the glass's colour split,
// LENS_SHARE_POW the flare against the share of the disc in view. The rest of its look -- the aperture's rounding,
// the ghosts' places, sizes, strengths and coatings, the starburst's width and colour split, the rays, the ring and the
// veil -- is the profile's global look (LENS_APERTURE_ROUND, LENS_GHOST_*, ...).

/// A regular hexagon of apothem `r`, its corners rounded by LENS_APERTURE_ROUND of it: the aperture's shape. Signed:
/// < 0 inside.
float SdAperture(vec2 p, float r)
{
    const vec3 k = vec3(-0.866025404, 0.5, 0.577350269);
    float round = LENS_APERTURE_ROUND * r;
    p = abs(p);
    p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
    p -= vec2(clamp(p.x, -k.z * (r - round), k.z * (r - round)), r - round);
    return length(p) * sign(p.y) - round;
}

/// One aperture ghost at `centre` with apothem `r`: a soft fill whose rim catches more light.
float Ghost(vec2 p, vec2 centre, float r)
{
    vec2 q = p - centre;
    float cs = cos(LENS_BLADES_ROT), sn = sin(LENS_BLADES_ROT);
    q = vec2(cs * q.x - sn * q.y, sn * q.x + cs * q.y);
    float d = SdAperture(q, r);
    float soft = LENS_GHOST_SOFT.x * r + LENS_GHOST_SOFT.y;
    float fill = 1.0 - smoothstep(-soft, soft, d);
    return fill * mix(LENS_GHOST_RIM.x, 1.0, smoothstep(-LENS_GHOST_RIM.y * r, 0.0, d));
}

/// A ghost at `pos` on the line from the sun (1) through the centre (0) and beyond (< 0), `r` its apothem in
/// screen heights, `gain` its strength per unit of the disc's light, `tint` its coating's -- split red to blue
/// along the line by the glass. Called with the defaults' constants, so each ghost compiles to its own.
vec3 GhostAt(vec2 P, vec2 Q, float pos, float r, float gain, vec3 tint)
{
    vec2 at = Q * pos;
    float split = LENS_FRINGE * abs(pos) + LENS_FRINGE_BASE;
    // a hexagon's corner is 1.155 apothems out; past that and the fringe's reach, this ghost adds nothing
    if (length(P - at) > r * 1.3 + split * length(at) + 0.01)
        return vec3(0.0);
    return tint * gain * vec3(Ghost(P, at * (1.0 + split), r * (1.0 + 0.5 * split)),
                              Ghost(P, at, r),
                              Ghost(P, at * (1.0 - split), r * (1.0 - 0.5 * split)));
}

/// One sun's flare at pixel `px` of the overlay, `size` wide and high: `sun` is the part of it in view on screen
/// (cx_se_const), `eye` its light at the viewer, `open` the share of it no eclipse covers.
vec3 Flare(ivec2 px, ivec2 size, vec4 sun, vec3 eye, float open)
{
    // the disc's light as SunDisc draws it, less the share covered -- and less again as the disc is hidden: a sun
    // mostly behind something reads as hidden
    float peak = max(eye.r, max(eye.g, eye.b));
    vec3 light = eye / max(peak, 1e-6) * SUN_DISC_PEAK * smoothstep(0.0, LENS_LIGHT_RAMP, peak)
               * pow(sun.w, LENS_SHARE_POW) * open;
    if (max(light.r, max(light.g, light.b)) <= 1e-5)
        return vec3(0.0);
    float aspect = float(cxView.x) / float(cxView.y);
    vec2 uv = (vec2(px) + 0.5) / vec2(size);
    // screen heights from the frame's centre
    vec2 P = (uv - 0.5) * vec2(aspect, 1.0);
    vec2 Q = (sun.xy - 0.5) * vec2(aspect, 1.0);
    float pix = 1.0 / float(cxView.y);
    vec3 col = vec3(0.0);

    // the starburst: six spikes square to the aperture's six edges, from the rim of the part in view (a disc of
    // its area) out, each blade's a little longer or shorter; red reaches further than blue, as diffraction
    // spreads the longer waves wider
    vec2 v = P - Q;
    float r = length(v);
    float rim = max(r - LENS_SPIKE_ROOT * sun.z * sqrt(sun.w), 0.0);
    float a = atan(v.y, v.x) - LENS_BLADES_ROT;
    float sector = a / (SKY_PI / 3.0) + 0.5;
    float off = abs(fract(sector) - 0.5) * (SKY_PI / 3.0);
    float across = r * sin(off);
    float w = LENS_SPIKE_WIDTH.x * pix + LENS_SPIKE_WIDTH.y * rim;
    float spike = exp(-(across * across) / (w * w));
    float len = LENS_SPIKE_LEN * (LENS_SPIKE_VARY.x + LENS_SPIKE_VARY.y * SkyHash3(ivec3(int(floor(sector)) & 7, 11, 0)).x);
    vec3 fall = exp(-rim / (len * LENS_SPIKE_CHROMA));
    col += LENS_SPIKES * spike * fall;
    // ...and the glare's fine rays between them, each its own length
    float bin = (a + SKY_PI) * (180.0 / SKY_PI) * LENS_RAY_BINS;
    float h0 = SkyHash3(ivec3(int(floor(bin)), 37, 0)).x, h1 = SkyHash3(ivec3(int(floor(bin)) + 1, 37, 0)).x;
    float ray = mix(h0, h1, smoothstep(0.0, 1.0, fract(bin)));
    col += LENS_RAYS * pow(ray, LENS_RAY_SHAPE.x) * exp(-rim / (LENS_RAY_SHAPE.y + LENS_RAY_SHAPE.z * ray));

    // the ghosts, sun side first
    for (int i = 0; i < 8; i++)
        col += GhostAt(P, Q, LENS_GHOST_POS(i), LENS_GHOST_SIZE(i), LENS_GHOST_GAIN(i),
                       vec3(LENS_GHOST_TINT(3 * i), LENS_GHOST_TINT(3 * i + 1), LENS_GHOST_TINT(3 * i + 2)));

    // the wide ring about the centre, brightest on the sun's side and split into colour across its width
    float side = length(Q) > 1e-3 && length(P) > 1e-3 ? dot(normalize(P), normalize(Q)) : 1.0;
    vec3 rd = abs(length(P) - LENS_RING_RADIUS * LENS_RING_CHROMA);
    col += LENS_RING * exp(-(rd * rd) / (LENS_RING_WIDTH * LENS_RING_WIDTH))
         * smoothstep(LENS_RING_SIDE.x, LENS_RING_SIDE.y, side) * smoothstep(LENS_RING_FADE.x, LENS_RING_FADE.y, length(Q));

    // the veil: light the glass scatters everywhere, thicker toward the sun
    col += LENS_VEIL / (1.0 + LENS_VEIL_FALL * r);

    return col * light;
}

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyLens);
    if (any(greaterThanEqual(px, size)))
        return;
    vec3 col = vec3(0.0);
    if (SKY_LENS > 0.5)
    {
        col = Flare(px, size, SkyConst(SKYC_LENS), SkyConst(SKYC_SUN_EYE).rgb, 1.0 - SkyConst(SKYC_FRAME).w);
        for (int k = 0; k < SUN_MORE; k++)
            if (SunMoreGain(k) > 0.0)
            {
                vec3 eye = SkyConst(SKYC_SUN_MORE + k).rgb;
                col += Flare(px, size, SkyConst(SKYC_LENS_MORE + k), eye, SkySat(SunMoreGain(k)));
            }
    }
    imageStore(skyLens, px, vec4(col, 1.0));
}
