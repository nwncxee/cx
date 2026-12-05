// The highlight mask resolved over frames, the way the upscaler resolves the scene: the mask is drawn with the
// jittered camera at the render size, so a single frame's edge steps by up to a render texel between jitter
// phases. Each pixel keeps last frame's resolved coverage, reprojected along the nearest surface's velocity around
// it (through the camera alone on a frame with no velocity) and clamped to this frame's 3x3 neighbourhood, and
// blends this frame's in. The composite reads the result instead of the mask. On an FSR frame the glow layer, drawn
// the same way and joining after the upscale, takes this resolve too.
#version 460 core
in vec2 vUV;
uniform sampler2D uMask;   // this frame's mask, jittered, render size
uniform sampler2D uHist;   // last frame's resolved mask, unjittered, render size
uniform sampler2D uDepth;  // this frame's world depth, jittered
uniform sampler2D uVel;    // this frame's velocity, render pixels, prev - cur, the movers in it
uniform int uVelOn;        // 1 = uVel was painted this frame
uniform vec2 uUnjitter;    // the mask's camera jitter in uv, read back out
uniform mat4 uInvVP;       // this frame's unjittered camera, inverted
uniform mat4 uPrevVP;      // last frame's unjittered camera
uniform float uKeep;       // the history's weight; 0 when there is none
out vec4 frag;

/// One pixel's resolved coverage: last frame's, held inside this frame's neighbourhood [lo, hi], weighted keep.
vec4 CxHlResolve(vec4 hist, vec4 cur, vec4 lo, vec4 hi, float keep)
{
    return mix(cur, clamp(hist, lo, hi), keep);
}

/// The nearer of the surface so far, best = (depth, velocity), and one neighbour's: the nearest surface round a
/// pixel moves it, so the edge an object walked off goes with the object and not the ground it uncovered.
vec3 CxHlNearer(vec3 best, float d, vec2 v)
{
    return d > best.x ? vec3(d, v) : best;
}

/// Where the coverage at uv at stood last frame: back along velPx, render pixels prev - cur, texels ts.
vec2 CxHlPrev(vec2 at, vec2 velPx, vec2 ts)
{
    return at + velPx * ts;
}

void main()
{
    vec2 ts = 1.0 / vec2(textureSize(uMask, 0));
    vec2 uv = vUV + uUnjitter;
    vec4 cur = texture(uMask, uv);
    vec4 lo = cur, hi = cur;
    for (int y = -1; y <= 1; y++)
        for (int x = -1; x <= 1; x++)
        {
            if (x == 0 && y == 0) continue;
            vec4 n = texture(uMask, uv + vec2(x, y) * ts);
            lo = min(lo, n);
            hi = max(hi, n);
        }
    if (all(equal(lo, hi)))
    {
        frag = cur;
        return;
    }
    vec2 prev = vUV;
    if (uVelOn != 0)
    {
        ivec2 at = ivec2(uv / ts), last = textureSize(uMask, 0) - 1;
        vec3 near = vec3(-1.0, 0.0, 0.0);
        for (int y = -1; y <= 1; y++)
            for (int x = -1; x <= 1; x++)
            {
                ivec2 q = clamp(at + ivec2(x, y), ivec2(0), last);
                near = CxHlNearer(near, texelFetch(uDepth, q, 0).r, texelFetch(uVel, q, 0).rg);
            }
        prev = CxHlPrev(vUV, near.yz, ts);
    }
    else
    {
        float d = texture(uDepth, uv).r;
        if (d > 0.0)
        {
            vec4 w = uInvVP * vec4(vUV * 2.0 - 1.0, d, 1.0);
            vec4 p = uPrevVP * vec4(w.xyz / w.w, 1.0);
            if (abs(p.w) > 1e-6) prev = p.xy / p.w * 0.5 + 0.5;
        }
    }
    bool inside = all(greaterThanEqual(prev, vec2(0.0))) && all(lessThanEqual(prev, vec2(1.0)));
    frag = CxHlResolve(texture(uHist, prev), cur, lo, hi, inside ? uKeep : 0.0);
}
