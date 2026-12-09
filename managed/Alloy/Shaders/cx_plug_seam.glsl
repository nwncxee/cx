// cx.shader slot "seam" (lit stage): vec3 CxPlugSeam(vec3 N, vec3 dp1, vec3 dp2, vec3 world, int draw) -- the shading
// normal of record <draw> at <world>, given the screen derivatives of the world position. The default keeps N.
vec3 CxPlugSeam(vec3 N, vec3 dp1, vec3 dp2, vec3 world, int draw) { return N; }
