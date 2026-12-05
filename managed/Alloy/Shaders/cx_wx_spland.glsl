#ifndef CX_WX_SPLAND
#define CX_WX_SPLAND
// CX-102: constants and cover-map landing/visibility helpers shared between cx_splash_cs (per-crown compute
// pre-pass) and cx_wx_spmain (per-part vertex stage).

/// Beads off one crown's lip. The last is dropped on its own hash, so a crown throws three or four.
const int CX_SPLASH_BEADS = 4;
/// Parts per crown: the ring on the ground (index 0), the sheet or the rebound column (1), then the beads. The C#
/// side sizes the draw by this.
const int CX_SPLASH_PARTS = CX_SPLASH_BEADS + 2;
/// The ring's own reach, metres. Pinned to the puddle rings' CX_RIPPLE_REACH_M -- the same drop makes both,
/// so the one on the water and the one on the stone beside it may not be different sizes (Weather.SelfCheck).
const float CX_SPLASH_RING_M = 0.08;
/// Share of the area ambient a crown takes with the sun straight behind it: the floor that keeps an impact
/// readable in dim light. Premultiplied scatter means it can only ADD -- where the area ambient is nothing
/// so is the splash, so this never becomes a grey film in the dark.
const float CX_SPLASH_AMB = 0.3;
/// Metres the ring quad stands off the surface under it, against z-fighting with that surface.
const float CX_SPLASH_LIFT = 0.02;
/// The ring's crest, as a share of its reach: what the ring's own footprint fade is measured against, and
/// what cx_splash_f draws it as.
const float CX_SPLASH_CREST = 0.3;
/// Crest widths on screen: under the first the ring is gone, past the second it is at full strength. The
/// ring's WORLD size never moves with distance -- this only fades it, which is the whole point of CX-102.
const vec2 CX_SPLASH_PX = vec2(1.0, 2.5);
/// Screen size the crown's quad is never drawn smaller than, in pixels. A crown a couple of centimetres tall is under
/// a pixel past a few tens of metres, and a sub-pixel quad does not dim -- it FLICKERS; the quad grows to this and the
/// crown's light is divided by the area that added. The ring never moves.
const float CX_SPLASH_MINPX = 1.2;
/// View depths, metres, over which a crown fades in from the lens: nearer than the first it is not drawn. A
/// world-sized crown that close is a screen-wide smear, which is what a camera inside a wall sees.
const vec2 CX_SPLASH_NEAR = vec2(0.5, 1.0);
/// Metres the landing point may stand off the plane through its four cover-texel neighbours before it is an
/// edge and draws nothing. A plane's filtered depth is exact, so this only has to clear depth precision.
const float CX_SPLASH_FLAT_M = 0.02;
/// The steepest surface a crown stands on, as the normal's z: about 80 degrees. Past it the fall grazes the
/// face, and the cover map sees it edge-on.
const float CX_SPLASH_STEEP = 0.17;
/// How far past a landing point the frame may show the scene before the point hangs in the air: metres, plus a
/// share of the view depth for the spread a grazing view puts across one pixel.
const vec2 CX_SPLASH_CONTACT = vec2(0.25, 0.02);
/// A viz 6 dot's radius, metres: big enough to read from the game's camera.
const float CX_SPLASH_FATE_DOT_M = 0.1;
/// Crowns one footfall throws, scattered over the sole (Weather.FootCrowns).
const int CX_FOOT_CROWNS = 4;
/// A foot crown's life and the spread of its births, seconds (Weather.FootLifeSec / FootStaggerSec).
const float CX_FOOT_LIFE = 0.3;
const float CX_FOOT_STAGGER = 0.06;
/// Metres over which a footfall's crowns scatter about the foot.
const float CX_FOOT_SPREAD = 0.12;
/// Metres the cover map's hit under a footfall may sit from the foot and still be the ground it stands on;
/// farther, it is a roof over the foot, and the crown keeps world up.
const float CX_FOOT_GROUND_M = 0.3;
/// A footfall crown's size, as a share of a rain crown's: damp ground (x) flicks, standing water (y) throws.
const vec2 CX_FOOT_V0 = vec2(0.9, 1.6);
/// Ring reach, as a share of a rain drop's: a foot displaces far more water.
const vec2 CX_FOOT_RING = vec2(1.5, 3.0);
/// Wetness at the foot from which a crown starts to show, and at which it is full.
const vec2 CX_FOOT_WET = vec2(0.15, 0.6);

/// What became of a rain crown, for /weather viz 6: it draws, the cover map holds no surface under it, its four cover
/// neighbours are no plane, the surface is too steep, or the frame shows the scene well past it.
const vec3 CX_FATE_DRAWN = vec3(0.0, 1.0, 0.0), CX_FATE_NO_HIT = vec3(0.0, 0.3, 1.0), CX_FATE_EDGE = vec3(1.0, 1.0, 0.0),
           CX_FATE_STEEP = vec3(1.0, 0.5, 0.0), CX_FATE_UNSEEN = vec3(1.0, 0.0, 0.0);
/// The verdict the last CxSplashLand reached.
vec3 cxLandFate = CX_FATE_NO_HIT;

vec3 CxCoverWorld(vec2 uv, float d)
{
    vec4 w = uCoverVpInv * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    return w.xyz / w.w;
}

vec3 CxCoverAt(vec2 uv) { return CxCoverWorld(uv, texture(uCoverDepth, uv).r); }

/// Where the rain lands over `xy`, and the normal of the surface it lands on: the cover view's first hit
/// along the fall. Two passes, the second a Newton step -- the first projection has to guess the height and
/// the reconstruction knows it, so re-projecting at the real Z takes out the lateral error the fall's lean
/// caused (the map scatter's own trick). `ok` false = no map, outside its fit, nothing stood in that ray,
/// or the hit is no plane a crown can stand on (an edge, or steeper than CX_SPLASH_STEEP).
vec3 CxSplashLand(vec2 xy, out vec3 up, out bool ok)
{
    ok = false;
    up = vec3(0.0, 0.0, 1.0);
    vec3 p = vec3(xy, uSplashC.z);
    if (uCoverVp[3][3] == 0.0) return p;
    vec2 uv;
    for (int i = 0; i < 2; i++)
    {
        vec4 c = uCoverVp * vec4(xy, p.z, 1.0);
        vec3 n = c.xyz / c.w;
        if (any(greaterThan(abs(n.xy), vec2(1.0)))) return p;
        uv = n.xy * 0.5 + 0.5;
        float d = texture(uCoverDepth, uv).r;
        if (d >= 1.0) return p;
        p = CxCoverWorld(uv, d);
    }
    // the filtered depth is exact on a plane and a blend across an edge: off the plane its four neighbours
    // span, the point hangs between a roof and the ground under it
    vec2 e = 1.0 / vec2(textureSize(uCoverDepth, 0));
    vec3 xp = CxCoverAt(uv + vec2(e.x, 0.0)), xn = CxCoverAt(uv - vec2(e.x, 0.0));
    vec3 yp = CxCoverAt(uv + vec2(0.0, e.y)), yn = CxCoverAt(uv - vec2(0.0, e.y));
    cxLandFate = CX_FATE_EDGE;
    if (length(xp + xn - 2.0 * p) + length(yp + yn - 2.0 * p) > CX_SPLASH_FLAT_M) return p;
    up = normalize(cross(xp - xn, yp - yn));
    if (up.z < 0.0) up = -up;
    ok = up.z >= CX_SPLASH_STEEP;
    cxLandFate = ok ? CX_FATE_DRAWN : CX_FATE_STEEP;
    return p;
}

#include "cx_depthlin.glsl"

/// False when the frame shows the scene well past `p`: the cover map has a surface there the frame never drew
/// (a wall the keyhole dissolved) and a crown on it would hang in the air. Off screen there is nothing to
/// test, and a point something nearer hides is the depth test's to clip.
bool CxSplashSeen(vec3 p)
{
    vec4 v = uView * vec4(p, 1.0);
    vec4 c = uProj * v;
    if (c.w <= 0.0 || any(greaterThan(abs(c.xy), vec2(c.w)))) return true;
    float ndc = texture(uSceneDepth, c.xy / c.w * 0.5 + 0.5).r;
    float scene = CxDepthViewZ(ndc, uProj);
    return scene + v.z < CX_SPLASH_CONTACT.x - CX_SPLASH_CONTACT.y * v.z;
}
#endif
