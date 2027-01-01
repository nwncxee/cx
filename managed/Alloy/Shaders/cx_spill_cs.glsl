// The free fluids on the screen: over one page of film, every pixel whose surface the film lies on takes the fluid's
// normal, its height over that surface and its look into the decal layer's normal and material images, which the lit
// stage folds in (cx_spill_lit).
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
#include "cx_depthlin.glsl"
#include "cx_spill.glsl"
layout(binding = 0) uniform sampler2D uSceneDepth;
layout(rgba16f, binding = 0) writeonly uniform image2D uSpillNrm;
layout(rgba8, binding = 1) writeonly uniform image2D uSpillPbr;
struct CxSpillCell { float surface; uint packed; };
layout(std430, binding = 8) readonly buffer CxSpillPages { CxSpillCell uCell[]; };
layout(std430, binding = 9) readonly buffer CxSpillRows { vec4 uSpillRow[]; };  // (colour, opacity), (gloss, 0, 0, 0)
// uRay: the ray of pixel (0, 0) a view metre deep, from the eye; w = the projection's M33. uRayX, uRayY: what a pixel to the
// right and one down add; w = its M43, and the eye's height. uPage: the page's least corner from the eye, m, and its slot.
// uRect: the pixels, from and past.
// uOver: the way out of the wall the page lies on, and 1. There x runs to the right along it, y up, and a height is how far
// something stands out; the corner and the eye are told in those. 0 for the ground, where w = how high the near snow's surface
// may stand over it, m.
layout(push_constant) uniform CxSpillPush { vec4 uRay; vec4 uRayX; vec4 uRayY; vec4 uPage; ivec4 uRect; vec4 uOver; };
const int PAGE = 128, ROW = PAGE + 2, CELLS = ROW * ROW;
const float CELL = 0.01;
/// Cells with no floor under them take no part.
const float VOID = -500.0;

void main()
{
    ivec2 p = uRect.xy + ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(p, uRect.zw))) return;
    float z = texelFetch(uSceneDepth, p, 0).r;
    if (z <= 0.0) return;
    vec3 at = (uRay.xyz + float(p.x) * uRayX.xyz + float(p.y) * uRayY.xyz) * CxDepthViewZ(z, vec2(uRay.w, uRayX.w));
    if (uOver.z > 0.0) at = vec3(at.y * uOver.x - at.x * uOver.y, at.z, dot(at.xy, uOver.xy));
    vec2 c = (at.xy - uPage.xy) / CELL;
    if (any(lessThan(c, vec2(0.0))) || any(greaterThanEqual(c, vec2(PAGE)))) return;
    // a quadratic spline over the nine cells round the pixel: its slope is continuous, so the film mirrors without facets
    ivec2 ci = min(ivec2(c), ivec2(PAGE - 1));
    vec2 t = c - vec2(ci), u = 1.0 - t, m = t - 0.5;
    vec3 wx = vec3(0.5 * u.x * u.x, 0.75 - m.x * m.x, 0.5 * t.x * t.x), wy = vec3(0.5 * u.y * u.y, 0.75 - m.y * m.y, 0.5 * t.y * t.y);
    vec3 dx = vec3(-u.x, -2.0 * m.x, t.x), dy = vec3(-u.y, -2.0 * m.y, t.y);
    int base = int(uPage.z) * CELLS + ci.y * ROW + ci.x;
    float sum = 0.0, high = 0.0, film = 0.0, stain = 0.0, most = 0.0;
    float held[9];
    float own = uCell[base + ROW + 1].surface;
    uint row = 0u;
    for (int j = 0; j < 3; j++)
        for (int i = 0; i < 3; i++)
        {
            CxSpillCell s = uCell[base + j * ROW + i];
            bool there = s.surface > VOID;
            float w = there ? wx[i] * wy[j] : 0.0, h = float(s.packed & 0xffffu) * (1.0 / 64000.0), st = float(s.packed >> 16 & 0xffu) * (1.0 / 255.0);
            // heights from the eye, so that a float holds a hundredth of a millimetre anywhere in an area
            held[j * 3 + i] = there ? s.surface - uRayY.w : (own > VOID ? own - uRayY.w : 0.0);
            sum += w; high += w * held[j * 3 + i]; film += w * h; stain += w * st;
            float much = w * (h * 1000.0 + st * 0.01);
            if (much > most) { most = much; row = s.packed >> 24; }
        }
    if (most <= 0.0 || sum < 0.05) return;
    high /= sum; film /= sum; stain /= sum;
    float over = high - at.z;
    // another storey, or something that stands in the film or hangs over it
    bool raised = over < -(CX_SPILL_RELIEF + 0.004);
    if (over < -(CX_SPILL_RELIEF + 0.004 + uOver.w) || over > film + CX_SPILL_RELIEF + 0.006) return;
    vec2 slope = vec2(0.0);
    for (int j = 0; j < 3; j++)
        for (int i = 0; i < 3; i++) slope += vec2(dx[i] * wy[j], wx[i] * dy[j]) * held[j * 3 + i];
    vec3 n = normalize(vec3(-slope / CELL, 1.0));
    if (uOver.z > 0.0) n = vec3(n.z * uOver.x - n.x * uOver.y, n.z * uOver.y + n.x * uOver.x, n.y);
    vec4 look = uSpillRow[row * 2u];
    // what dried on is matt
    float gloss = uSpillRow[row * 2u + 1u].x * clamp(film * 20000.0, 0.0, 1.0);
    float code = floor(clamp(stain, 0.0, 1.0) * 15.0 + 0.5) * 16.0 + floor(clamp(gloss, 0.0, 1.0) * 15.0 + 0.5);
    imageStore(uSpillNrm, p, vec4(CxSpillFold(n), over * 1000.0, CX_SPILL_MARK + code / 128.0 + (raised ? CX_SPILL_RAISED : 0.0)));
    imageStore(uSpillPbr, p, look);
}
