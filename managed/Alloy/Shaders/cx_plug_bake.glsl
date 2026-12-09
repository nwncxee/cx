// cx.shader slot "bake", included by cx_bake_f.glsl: a plugin's term in one light's lightmap bake step. The default
// adds nothing. p is uBakePlug, the vector the owning plugin sets through cx.bake set_param (zero with none).
#ifndef CX_PLUG_BAKE_GLSL
#define CX_PLUG_BAKE_GLSL

// True to shade texels facing away from the light (inside its reach); they then take CxPlugBakeAdd alone.
bool CxPlugBakeBackLit(vec4 p) { return false; }

// Light added to a texel from this light's linear colour c and falloff att, unshadowed and unfaced.
vec3 CxPlugBakeAdd(vec4 p, vec3 c, float att) { return vec3(0.0); }

#endif
