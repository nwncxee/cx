//=============================================================================
// cx_se_cloudr -- sky pass, every frame: the clouds of the main view
// (skyCloud: half resolution, a history pair), from this frame's marches
// (skyCloudFresh) and last frame's clouds.
//
// Each texel carries last frame's clouds over from where they were: the cloud
// it shows stands at the distance this frame's marches found (skyCloudFar; the
// game's camera circles the player, and a near cloud slides against a far one),
// and the wind has carried it since (skyCloudClock). The fetch is Catmull-Rom,
// which does not blur them as the camera turns -- then, as far as the view
// moved, clipped to the range of this frame's marches around it, so a turn
// cannot leave a smear or a ghost behind. A view at rest is not clipped: each march is one
// noisy sample, and clipping to their range every frame combs thin cloud into
// streaks; the wind and the weather move slower than the blend. The texel marched
// this frame blends its march in a little at a time, so the result settles to
// a smooth, band-free average in a fraction of a second -- with or without the
// host's TAA. While nothing at all changes (a paused sky, a camera at rest) the
// blend turns into a plain average and then stops. A texel last frame did not see (the edge of a turn, the first
// frame) takes this frame's marches around it until its own turn comes.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyCloud;
uniform sampler2D skyCloud_prev;
uniform sampler2D skyCloudFresh;
uniform sampler2D skyCloudFar;
uniform sampler2D skyCloudClock;

const float CLOUD_BLEND = 0.1;   // a fresh march's weight against the carried history
const float CLOUD_BLEND_MOVING = 0.5;   // the same as the view turns: the history is a resample then, and goes stale
const float CLIP_FROM = 0.05;    // texels the history moved: below, it is carried unclipped
const float CLIP_FULL = 0.5;     // and from here, clipped in full
const float CLOCK_JUMP = 1.0;    // s the clouds' clock may run between two frames and still be the wind
const float CLOUD_BLEND_LAPSE = 0.6;   // the march's weight at SKY_LAPSE.y 1: a time-lapse outruns a slow average
const float HELD_FROM = 48.0;    // frames nothing has changed for: from here the history becomes a plain average
const float HELD_STILL = 240.0;  // and from here it is kept as it is: a paused sky stands perfectly still

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyCloud);
    if (any(greaterThanEqual(px, size)))
        return;
    vec2 uv = (vec2(px) + 0.5) / vec2(size);
    vec3 dir = CloudViewDir(uv);
    if (dir.z < -0.05)
    {
        imageStore(skyCloud, px, vec4(0.0, 0.0, 0.0, 1.0));
        return;
    }
    // this frame's marches in the 3 x 3 blocks about this texel's own: the range its clouds may take
    ivec2 b = px >> 1, last = textureSize(skyCloudFresh, 0) - 1;
    vec4 lo = vec4(1e9), hi = vec4(-1e9);
    for (int j = -1; j <= 1; j++)
    for (int i = -1; i <= 1; i++)
    {
        vec4 f = texelFetch(skyCloudFresh, clamp(b + ivec2(i, j), ivec2(0), last), 0);
        lo = min(lo, f);
        hi = max(hi, f);
    }
    int k;
    bool turn = all(equal(min(CloudTurn(b, k), size - 1), px));
    // where what this texel shows was last frame: the cloud its block's march met (or the nearest about it), carried
    // back up the wind; a clock that jumped (a scene set, a timeline scrubbed) carries nothing and clips it all
    float km = texelFetch(skyCloudFar, b, 0).r;
    if (km <= 0.0)
    {
        km = 1e9;
        for (int j = -1; j <= 1; j++)
        for (int i = -1; i <= 1; i++)
        {
            float n = texelFetch(skyCloudFar, clamp(b + ivec2(i, j), ivec2(0), last), 0).r;
            km = n > 0.0 ? min(km, n) : km;
        }
        if (km >= 1e9)
            km = max(SkyRaySphere(SkyEyeR(), dir.z, SKY_RG + SkyCloudsNow().base), 1.0);
    }
    vec4 clock = texelFetch(skyCloudClock, ivec2(0), 0);
    vec2 lapse = SKY_LAPSE;
    float ran = lapse.x != 0.0 ? lapse.x : clock.x - clock.y;
    bool jump = lapse.x == 0.0 && abs(ran) > CLOCK_JUMP;
    // where the field's own point stood a step ago: the field has slid since, and turned about the ground's origin
    vec4 pace = jump ? vec4(0.0) : SKY_CLOUD_PACE * ran;
    vec3 at = cxEye * 0.001 + dir * km;
    float cs = cos(pace.w), sn = sin(pace.w);
    vec3 was = vec3(vec2(cs * at.x - sn * at.y, sn * at.x + cs * at.y) + CloudFieldToWorld(pace.xy), at.z + pace.z);
    vec4 prev = cxPrevVp * vec4(was * 1000.0, 1.0);
    vec2 puv = prev.xy / prev.w * 0.5 + 0.5;
    bool valid = cxFresh == 0 && prev.w > 0.0 && all(greaterThan(puv, vec2(0.0))) && all(lessThan(puv, vec2(1.0)));
    vec4 res;
    if (cxFresh == 0 && clock.w >= HELD_STILL)
        res = texelFetch(skyCloud_prev, px, 0);
    else if (valid)
    {
        vec4 hist = SkyCubic(skyCloud_prev, puv);
        float moved = length((puv - uv) * vec2(size));
        hist = mix(hist, clamp(hist, lo, hi), jump ? 1.0 : smoothstep(CLIP_FROM, CLIP_FULL, moved));
        float keep = mix(CLOUD_BLEND, CLOUD_BLEND_MOVING, SkySat(moved * 2.0));
        if (clock.w > HELD_FROM)
            keep = CLOUD_BLEND * 10.0 / (10.0 + 0.25 * (clock.w - HELD_FROM));   // a turn comes every fourth frame
        res = turn ? mix(hist, texelFetch(skyCloudFresh, b, 0), mix(keep, CLOUD_BLEND_LAPSE, lapse.y)) : hist;
    }
    else
        res = turn ? texelFetch(skyCloudFresh, b, 0) : textureLod(skyCloudFresh, uv, 0.0);
    imageStore(skyCloud, px, res);
}
