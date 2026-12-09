#ifndef CX_PLUG_BAKE_GLSL
#define CX_PLUG_BAKE_GLSL
bool CxPlugBakeBackLit(vec4 p) { return p.x > 0.0; }
vec3 CxPlugBakeAdd(vec4 p, vec3 c, float att) { return p.x * c * att; }
#endif
