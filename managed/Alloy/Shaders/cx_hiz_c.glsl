#version 460 core
// One level of the hi-Z pyramid: exact conservative 2x2 max reduction, folding the trailing odd
// column/row only at the destination's far border so sky (1.0) never dilates downward across
// interior horizon texels. CX_HIZ_FIRST reads reversed scene depth (near 1) as GL window depth (far 1).
layout(local_size_x = 8, local_size_y = 8) in;
#ifdef CX_HIZ_FIRST
layout(binding = 0) uniform sampler2D uSrc;
#define CX_SIZE textureSize(uSrc, 0)
#define CX_FETCH(p) (1.0 - texelFetch(uSrc, p, 0).r)
#else
layout(r32f, binding = 1) readonly uniform image2D uSrc;
#define CX_SIZE imageSize(uSrc)
#define CX_FETCH(p) imageLoad(uSrc, p).r
#endif
layout(r32f, binding = 0) writeonly uniform image2D uDst;
void main()
{
    ivec2 o = ivec2(gl_GlobalInvocationID.xy);
    ivec2 dstSz = imageSize(uDst);
    if (any(greaterThanEqual(o, dstSz))) return;
    ivec2 srcSz = CX_SIZE;
    ivec2 lim = srcSz - ivec2(1);
    ivec2 s = o * 2;
    float m = max(max(CX_FETCH(min(s, lim)),                CX_FETCH(min(s + ivec2(1, 0), lim))),
                  max(CX_FETCH(min(s + ivec2(0, 1), lim)), CX_FETCH(min(s + ivec2(1, 1), lim))));
    bool extraX = ((srcSz.x & 1) != 0) && (o.x == dstSz.x - 1) && (srcSz.x > 1);
    bool extraY = ((srcSz.y & 1) != 0) && (o.y == dstSz.y - 1) && (srcSz.y > 1);
    if (extraX)
        m = max(m, max(CX_FETCH(min(s + ivec2(2, 0), lim)), CX_FETCH(min(s + ivec2(2, 1), lim))));
    if (extraY)
        m = max(m, max(CX_FETCH(min(s + ivec2(0, 2), lim)), CX_FETCH(min(s + ivec2(1, 2), lim))));
    if (extraX && extraY)
        m = max(m, CX_FETCH(min(s + ivec2(2, 2), lim)));
    imageStore(uDst, o, vec4(m));
}
