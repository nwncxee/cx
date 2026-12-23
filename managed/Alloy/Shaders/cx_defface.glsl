// The face a deferred pixel lies on, rebuilt from the depth buffer: the receiver's plane the shadow taps compare against
// (cx_localshadow's cxShadowNg), which the G-buffer does not store. Composed after the stage's own uInvVp and uRect.
#ifndef CX_DEF_FACE
#define CX_DEF_FACE
/// The world point window pixel `px` shows at depth `z`.
vec3 CxDefWorld(vec2 px, float z)
{
    vec4 h = uInvVp * vec4(2.0 * (px + 0.5 - vec2(uRect.xy)) / vec2(uRect.zw) - 1.0, z, 1.0);
    return h.xyz / h.w;
}

/// The face pixel `p` lies on, as an unnormalised cross product: on each axis the neighbour whose depth is nearer
/// `z`, so a silhouette takes the side that is still the same surface. `P` = the pixel's own world point.
vec3 CxDefFace(sampler2D depth, ivec2 p, float z, vec3 P)
{
    ivec2 lo = uRect.xy, hi = uRect.xy + uRect.zw - 1;
    ivec2 a = max(p - 1, lo), b = min(p + 1, hi);
    float xa = texelFetch(depth, ivec2(a.x, p.y), 0).r, xb = texelFetch(depth, ivec2(b.x, p.y), 0).r;
    float ya = texelFetch(depth, ivec2(p.x, a.y), 0).r, yb = texelFetch(depth, ivec2(p.x, b.y), 0).r;
    bool r = a.x == p.x || (b.x != p.x && abs(xb - z) < abs(xa - z));
    bool u = a.y == p.y || (b.y != p.y && abs(yb - z) < abs(ya - z));
    vec3 dx = r ? CxDefWorld(vec2(b.x, p.y), xb) - P : P - CxDefWorld(vec2(a.x, p.y), xa);
    vec3 dy = u ? CxDefWorld(vec2(p.x, b.y), yb) - P : P - CxDefWorld(vec2(p.x, a.y), ya);
    return cross(dx, dy);
}
#endif
