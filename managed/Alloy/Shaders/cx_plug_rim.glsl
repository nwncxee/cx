// cx.shader slot "rim" (lit stage): vec3 CxPlugRim(CxDraw d, vec3 N, vec3 V, float sunVis) -- light added to the sun's
// subsurface term (a creature's record has d.emi.w < 0). The default adds none.
vec3 CxPlugRim(CxDraw d, vec3 N, vec3 V, float sunVis) { return vec3(0.0); }
