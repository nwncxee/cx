#version 460 core
// The sky coverage the resolve grades an FSR frame by: at display size, how much of each pixel FSR built from sky.
// This frame's share is read where the jitter laid it and joins the reprojected history the way FSR's colour does,
// the history held to the coverage this frame's neighbourhood can give: sky an object walked off is sky again at once.
in vec2 vUV;
out float frag;
uniform sampler2D uDepth;   // this frame's world depth, render size, reversed; the sky sits at exactly 0.0
uniform sampler2D uHist;    // last frame's coverage, display size
uniform sampler2D uVel;     // render pixels, prev - cur
uniform vec2 uRenderSize;   // the render size, pixels
uniform vec2 uJitterPx;     // this frame's jitter, render pixels
uniform float uBlend;       // this frame's share: 1 starts the history over

void main()
{
    // a render texel holds the scene a jitter's width behind its centre, so the unjittered point sits a jitter ahead
    vec2 p = vUV * uRenderSize + uJitterPx - 0.5;
    vec2 fi = floor(p);
    vec2 f = p - fi;
    vec2 inv = 1.0 / uRenderSize;
    vec4 dC = textureGather(uDepth, (fi + 1.0) * inv, 0);
    vec4 sC = vec4(lessThanEqual(dC, vec4(0.0)));
    float cur = mix(mix(sC.w, sC.z, f.x), mix(sC.x, sC.y, f.x), f.y);
    if (uBlend >= 1.0) { frag = cur; return; }
    // All four centre depth samples > 0 plus two opposite outer corners > 0 means an interior geometry 4x4 block.
    if (all(greaterThan(dC, vec4(0.0)))
        && textureLod(uDepth, (fi - 0.5) * inv, 0.0).r > 0.0
        && textureLod(uDepth, (fi + 2.5) * inv, 0.0).r > 0.0)
    {
        frag = 0.0;
        return;
    }
    vec4 q00 = vec4(lessThanEqual(textureGather(uDepth, fi * inv, 0), vec4(0.0)));
    vec4 q10 = vec4(lessThanEqual(textureGather(uDepth, (fi + vec2(2.0, 0.0)) * inv, 0), vec4(0.0)));
    vec4 q01 = vec4(lessThanEqual(textureGather(uDepth, (fi + vec2(0.0, 2.0)) * inv, 0), vec4(0.0)));
    vec4 q11 = vec4(lessThanEqual(textureGather(uDepth, (fi + 2.0) * inv, 0), vec4(0.0)));
    vec4 mn = min(min(q00, q10), min(q01, q11));
    vec4 mx = max(max(q00, q10), max(q01, q11));
    float lo = min(min(mn.x, mn.y), min(mn.z, mn.w));
    float hi = max(max(mx.x, mx.y), max(mx.z, mx.w));
    if (lo == hi) { frag = lo; return; }
    float hist = clamp(texture(uHist, vUV + texture(uVel, vUV).rg * inv).r, lo, hi);
    frag = mix(hist, cur, uBlend);
}
