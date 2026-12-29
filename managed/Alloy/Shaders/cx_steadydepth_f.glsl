#version 460 core
// The world depth a stage after FSR reads: at display size, the mean of the depths the jitter laid near each pixel over
// the last frames, so an edge found in it stands still as FSR's colour does. Each frame's depth joins the reprojected
// mean, which is held to the depths this frame's neighbourhood has. The mean of a still pixel stops once it settled, and
// a moving one takes its nearest sample alone: a mean carried along blurs, and the outline drawn from it breaks up.
in vec2 vUV;
out vec2 frag;              // the depth, reversed as the world's is, and the weight of the samples it is the mean of
uniform sampler2D uDepth;   // this frame's world depth, render size, reversed
uniform sampler2D uHist;    // last frame's output, display size, read unfiltered
uniform sampler2D uVel;     // render pixels, prev - cur
uniform vec2 uRenderSize;   // the render size, pixels
uniform vec2 uJitterPx;     // this frame's jitter, render pixels
uniform float uBlend;       // 1 starts the history over

// A sample's weight falls off by its distance from the pixel, in display pixels: upscaled edges stay as thin as the
// jitter can place them. The least keeps a pixel no sample fell near from being empty.
const float CX_SD_FALLOFF = 2.0, CX_SD_LEAST = 0.02;
// The weight a mean settles at.
const float CX_SD_SETTLED = 32.0;
// In render pixels a frame: a pixel slower than the first stands still (the velocity is rebuilt from the depth, and
// rounds), and one as fast as the second keeps no mean.
const float CX_SD_STILL = 1.0 / 128.0, CX_SD_MOVING = 0.25;

void main()
{
    vec2 inv = 1.0 / uRenderSize, size = vec2(textureSize(uHist, 0));
    // a render texel holds the scene a jitter's width behind its centre, so the unjittered point sits a jitter ahead
    vec2 p = vUV * uRenderSize + uJitterPx;
    ivec2 last = ivec2(uRenderSize) - 1, texel = clamp(ivec2(floor(p)), ivec2(0), last);
    float cur = texelFetch(uDepth, texel, 0).r;
    vec2 off = (vec2(texel) + 0.5 - p) * size * inv;
    float w = max(exp(-CX_SD_FALLOFF * dot(off, off)), CX_SD_LEAST);
    frag = vec2(cur, w);
    if (uBlend >= 1.0) return;
    vec2 fi = floor(p - 0.5);
    vec4 q00 = textureGather(uDepth, fi * inv, 0);
    vec4 q10 = textureGather(uDepth, (fi + vec2(2.0, 0.0)) * inv, 0);
    vec4 q01 = textureGather(uDepth, (fi + vec2(0.0, 2.0)) * inv, 0);
    vec4 q11 = textureGather(uDepth, (fi + 2.0) * inv, 0);
    // an edge moves with the nearest of the four texels around the pixel
    float near = max(max(q00.y, q10.x), max(q01.z, q11.w));
    ivec2 o = q00.y == near ? ivec2(0, 0) : q10.x == near ? ivec2(1, 0) : q01.z == near ? ivec2(0, 1) : ivec2(1, 1);
    vec2 vel = texelFetch(uVel, clamp(ivec2(fi) + o, ivec2(0), last), 0).rg;
    float speed = length(vel);
    if (speed >= CX_SD_MOVING) return;
    bool still = speed < CX_SD_STILL;
    vec2 at = still ? vUV : vUV + vel * inv;
    if (any(lessThan(at, vec2(0.0))) || any(greaterThan(at, vec2(1.0)))) return;
    vec4 mn = min(min(q00, q10), min(q01, q11));
    vec4 mx = max(max(q00, q10), max(q01, q11));
    float lo = min(min(mn.x, mn.y), min(mn.z, mn.w));
    float hi = max(max(mx.x, mx.y), max(mx.z, mx.w));
    vec2 hist = textureLod(uHist, at, 0.0).rg;
    if (!still)
    {
        vec2 h = at * size - 0.5, f = fract(h);
        vec4 g = textureGather(uHist, (floor(h) + 1.0) / size, 0);
        hist.r = mix(mix(g.w, g.z, f.x), mix(g.x, g.y, f.x), f.y);
    }
    hist.r = clamp(hist.r, lo, hi);
    // settled: one more sample would ripple the mean, and a stage that tests it against a threshold would flicker
    if (still && hist.g >= CX_SD_SETTLED) { frag = hist; return; }
    float moved = still ? 0.0 : speed / CX_SD_MOVING, sum = min(hist.g + w, CX_SD_SETTLED * (1.0 - moved) + w);
    frag = vec2(mix(hist.r, cur, max(w / sum, moved)), sum);
}
