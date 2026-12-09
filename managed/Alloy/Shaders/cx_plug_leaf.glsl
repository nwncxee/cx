// cx.shader slot "leaf" (lit stage): bool CxPlugLeaf(CxDraw d, vec3 N, vec3 V, float sunVis, float sunFade,
// inout vec3 sun, inout vec3 sunSpec, inout vec3 sunSss, inout float occl, out vec4 viz) -- the sun terms of a record
// its look lanes (d.leaf.xy, cx_leaf.glsl) mark, after the stock sun and subsurface. True draws <viz> as the fragment
// (a diagnostic view). The default changes nothing.
bool CxPlugLeaf(CxDraw d, vec3 N, vec3 V, float sunVis, float sunFade, inout vec3 sun, inout vec3 sunSpec,
                inout vec3 sunSss, inout float occl, out vec4 viz)
{
    viz = vec4(0.0);
    return false;
}
