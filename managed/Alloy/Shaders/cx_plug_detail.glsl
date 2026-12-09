// cx.shader slot "detail" (lit stage): vec3 CxPlugDetail(vec3 N, vec2 uv, vec2 tapDx, vec2 tapDy, vec3 dp1, vec3 dp2,
// vec2 du1, vec2 du2, int feat, int slots, int draw) -- the shading normal of a surface whose material binds no normal or
// height map, from its diffuse uTex at <uv>. CxCotangentFrame builds a frame from the derivatives. The default keeps N.
vec3 CxPlugDetail(vec3 N, vec2 uv, vec2 tapDx, vec2 tapDy, vec3 dp1, vec3 dp2, vec2 du1, vec2 du2, int feat, int slots, int draw)
{
    return N;
}
