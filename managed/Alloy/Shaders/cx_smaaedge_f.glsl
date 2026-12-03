// Pass 1: luma edges of the resolved frame, plus depth-predicated low-contrast edges so SMAA still catches
// silhouettes and grass blades veiled underneath low-contrast mist/fog, RG = (left, top) edge flags.
#version 460 core
in vec2 vUV;
out vec4 frag;
uniform sampler2D uSrc;      // the resolved frame, DISPLAY space -- SMAA wants perceptual luma
uniform sampler2D uDepth;    // scene depth (render res == display res under SMAA), reversed-Z
#include "cx_smaadefs.glsl"

float CxMax3(vec3 v) { return max(max(v.r, v.g), v.b); }

/// Silhouette / thin-geometry depth discontinuities against left and top neighbours, zero on any flat sloped plane.
vec2 CxSmaaDepthEdge(vec2 uv, vec4 off[3])
{
    float dC = textureLod(uDepth, uv, 0.0).r;
    float dL = textureLod(uDepth, off[0].xy, 0.0).r;
    float dT = textureLod(uDepth, off[0].zw, 0.0).r;
    float dR = textureLod(uDepth, off[1].xy, 0.0).r;
    float dB = textureLod(uDepth, off[1].zw, 0.0).r;
    float dLL = textureLod(uDepth, off[2].xy, 0.0).r;
    float dTT = textureLod(uDepth, off[2].zw, 0.0).r;

    vec2 lt = vec2(dL, dT);
    vec2 stepD = abs(vec2(dC) - lt);
    vec2 curvC = abs(lt - 2.0 * vec2(dC) + vec2(dR, dB));
    vec2 curvN = abs(vec2(dC) - 2.0 * lt + vec2(dLL, dTT));
    vec2 rel = min(stepD, min(curvC, curvN)) / max(max(vec2(dC), lt), vec2(1e-6));
    return step(vec2(0.004), rel);
}

vec2 CxSmaaEdge(vec2 uv, vec4 off[3])
{
    const vec3 weights = vec3(0.2126, 0.7152, 0.0722);
    vec3 C = textureLod(uSrc, uv, 0.0).rgb;
    vec3 Cleft = textureLod(uSrc, off[0].xy, 0.0).rgb;
    vec3 Ctop = textureLod(uSrc, off[0].zw, 0.0).rgb;

    vec2 colDelta = vec2(CxMax3(abs(C - Cleft)), CxMax3(abs(C - Ctop)));
    float subThresh = max(SMAA_THRESHOLD * 0.12, 0.01);
    if (colDelta.x < subThresh && colDelta.y < subThresh) discard;

    float L = dot(C, weights);
    float Lleft = dot(Cleft, weights);
    float Ltop = dot(Ctop, weights);
    vec2 lumaDelta = abs(vec2(L) - vec2(Lleft, Ltop));
    vec2 lumaEdges = step(vec2(SMAA_THRESHOLD), lumaDelta);

    vec2 subEdges = vec2(0.0);
    if (!all(greaterThan(lumaEdges, vec2(0.5))))
        subEdges = CxSmaaDepthEdge(uv, off) * step(vec2(subThresh), colDelta);

    vec2 edges = max(lumaEdges, subEdges);
    if (dot(edges, vec2(1.0)) == 0.0) discard;

    vec3 Cright = textureLod(uSrc, off[1].xy, 0.0).rgb;
    vec3 Cbottom = textureLod(uSrc, off[1].zw, 0.0).rgb;
    vec3 Cleftleft = textureLod(uSrc, off[2].xy, 0.0).rgb;
    vec3 Ctoptop = textureLod(uSrc, off[2].zw, 0.0).rgb;

    if (any(greaterThan(subEdges, vec2(0.5))))
    {
        vec2 colRB = vec2(CxMax3(abs(C - Cright)), CxMax3(abs(C - Cbottom)));
        vec2 colLLTT = vec2(CxMax3(abs(Cleft - Cleftleft)), CxMax3(abs(Ctop - Ctoptop)));
        vec2 maxD = max(max(colDelta, colRB), colLLTT);
        float finalDelta = max(maxD.x, maxD.y);
        edges *= step(finalDelta, SMAA_LOCAL_CONTRAST_ADAPTATION_FACTOR * colDelta);
    }
    else
    {
        vec2 lumaRB = abs(vec2(L) - vec2(dot(Cright, weights), dot(Cbottom, weights)));
        vec2 lumaLLTT = abs(vec2(Lleft, Ltop) - vec2(dot(Cleftleft, weights), dot(Ctoptop, weights)));
        vec2 maxD = max(max(lumaDelta, lumaRB), lumaLLTT);
        float finalDelta = max(maxD.x, maxD.y);
        edges *= step(finalDelta, SMAA_LOCAL_CONTRAST_ADAPTATION_FACTOR * lumaDelta);
    }
    return edges;
}

void main()
{
    vec4 off[3];
    SMAAEdgeDetectionVS(vUV, off);
    frag = vec4(CxSmaaEdge(vUV, off), 0.0, 1.0);
}
