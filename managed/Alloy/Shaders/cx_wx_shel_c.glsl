// The shelter cache (Weather.Shelter): once per cover BAKE, the shelter test and the snow drift for the
// surface the rain lands on at every cover texel -- the work the lit stage, the grass cards and the blades
// used to redo per pixel per frame for a roof that had not moved. A fragment that IS that surface reads
// one texel (CxWxTop); one under a roof, on a wall or on a slope still runs the live disk.
// The disk here has twice the live ceiling of taps and no per-cell rotation: it runs once, so it can afford
// the taps that leave no plateaus, and the dither that hid them is not needed.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
#include "cx_wx_shape.glsl"
layout(rgba16f, binding = 0) writeonly uniform image2D uOut;
uniform sampler2D uCoverDepth;   // the cover layer, plain depth, compare mode off
uniform mat4 uCoverVp;           // world -> the cover view's clip space
uniform mat4 uCoverVpInv;        // ...and back
uniform ivec2 uSize;
// x uv per metre, y the disk's world radius (m), z the breakup, w the drift width in uv (0 = no drift)
uniform vec4 uEdge;
uniform float uHollow;           // the drift's height step, in depth units

const int CX_WX_SHEL_TAPS = 24;

float CxDepth(vec2 uv)
{
    ivec2 s = textureSize(uCoverDepth, 0);
    return texelFetch(uCoverDepth, clamp(ivec2(uv * vec2(s)), ivec2(0), s - 1), 0).r;
}

/// Hardware-equivalent 2x2 bilinear depth compare on plain uCoverDepth: 1 where the cover surface is at or
/// below ref (open), 0 where a roof or higher wall stands above ref. Matches uSunShadow's PCF filter so
/// cached shelter and drift have no point-sampled texel aliasing against thin branches.
float CxCoverPcf(vec2 uv, float ref)
{
    vec2 s = vec2(textureSize(uCoverDepth, 0));
    vec2 p = clamp(uv * s - 0.5, vec2(0.0), s - 1.0);
    vec2 i = floor(p);
    vec2 f = p - i;
    vec4 d = textureGather(uCoverDepth, (i + 1.0) / s, 0);
    vec4 o = step(vec4(ref), d);
    return mix(mix(o.w, o.z, f.x), mix(o.x, o.y, f.x), f.y);
}

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(t, uSize))) return;
    vec2 uv = (vec2(t) + 0.5) / vec2(uSize);
    float d = CxDepth(uv);
    if (d >= 1.0) { imageStore(uOut, t, vec4(1.0, 0.0, 0.0, 0.0)); return; }
    vec4 w = uCoverVpInv * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    vec3 p = w.xyz / w.w;
    // the live test's lift for a level surface: the bias along up, no slope share
    vec4 c = uCoverVp * vec4(p + vec3(0.0, 0.0, CX_WX_EDGE_BIAS_M), 1.0);
    vec3 n = c.xyz / c.w;
    vec2 q = n.xy * 0.5 + 0.5;
    float ref = n.z * 0.5 + 0.5 - CX_WX_EDGE_EPS;
    float r = uEdge.y * uEdge.x, open = 0.0;
    for (int i = 0; i < CX_WX_SHEL_TAPS; i++)
    {
        float s = (float(i) + 0.5) / float(CX_WX_SHEL_TAPS);
        float a = float(i) * CX_WX_EDGE_GOLD;
        open += CxCoverPcf(q + sqrt(s) * r * vec2(cos(a), sin(a)), ref);
    }
    open = CxWetOpenShape(open / float(CX_WX_SHEL_TAPS), p.xy, uEdge.z);
    // the drift: a radially weighted Vogel disk of bilinear compares asking whether higher ground stands beside
    // this point (smooth against sparse tree canopies, rich at solid walls)
    vec3 drift = vec3(0.0);
    if (uEdge.w > 0.0)
    {
        float pileWidthM = uEdge.w / max(uEdge.x, 1e-6);
        float wsum = 0.0;
        for (int i = 0; i < CX_WX_SHEL_TAPS; i++)
        {
            float s = (float(i) + 0.5) / float(CX_WX_SHEL_TAPS);
            float rr = sqrt(s);
            float a = float(i) * CX_WX_EDGE_GOLD;
            vec2 o = vec2(cos(a), sin(a));
            float wk = 1.0 - 0.65 * rr;
            // Require a wall/step steeper than ~31 deg (0.12 m + 0.60 * dist; uHollow = 0.12 m in depth units)
            // so ordinary hillsides do not register as walls while real walls, tree trunks and curbs still bank drifts.
            float href = d - uHollow * (1.0 + 5.0 * pileWidthM * rr);
            float higher = 1.0 - CxCoverPcf(uv + o * (uEdge.w * rr), href);
            drift.x += higher * wk;
            drift.yz += o * higher * wk;
            wsum += wk;
        }
        drift /= max(wsum, 1e-4);
    }
    imageStore(uOut, t, vec4(open, drift));
}
