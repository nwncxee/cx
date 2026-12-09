// cx.shader slot "ai": how the lit stage scales a draw's height and normal maps. `derived` is the record's leaf.z
// (AlloyRenderer.DbWriteLeaf): the normal map is one a cx.texture plugin derived. A plugin's splice defines the same
// three functions. This default is the stock look: the material's relief depth, else CX_RELIEF_DEPTH, every map as made.
#define CX_RELIEF_DEPTH 0.6

/// The parallax depth: the material's own (matDepth, 0 when it sets none) or the default.
float CxPlugReliefDepth(float matDepth, bool derived)
{
    return matDepth != 0.0 ? matDepth : CX_RELIEF_DEPTH;
}

/// The height map's self-occlusion term before it is clamped and squared.
float CxPlugReliefOcclusion(float o, bool derived)
{
    return o;
}

/// The tangent-space normal's xy as sampled, before z is rebuilt from it.
vec2 CxPlugNormalXY(vec2 xy, bool derived)
{
    return xy;
}
