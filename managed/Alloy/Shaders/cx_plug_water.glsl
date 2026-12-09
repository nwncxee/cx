// cx.shader slot "water" (the owned water stage, cx_water_fmain), four functions, each the identity by default:
//   vec3 CxPlugWaterNormal(vec3 N, vec2 surf, float tick, vec3 surfN) -- the wave normal, after the stock waves;
//        <surf> the surface coordinates, <tick> the stage's clock, <surfN> the mesh's world normal
//   float CxPlugWaterAlpha(float a) -- the water texture's alpha the depth transmission reads
//   float CxPlugWaterSpec(float f) -- the Fresnel specularity the reflection is weighted by
//   vec3 CxPlugWaterShore(vec3 lit, float depth, float open, float ice, vec3 light, vec2 screen, float tick) -- the
//        composite at the edge: <depth> metres of water, <open> 1 unfrozen to 0 frozen, <ice> the ice cover here,
//        <light> ambient plus diffuse, <screen> the pixel's uv in the copy CxFbColor reads; never in a capture
vec3 CxPlugWaterNormal(vec3 N, vec2 surf, float tick, vec3 surfN) { return N; }
float CxPlugWaterAlpha(float a) { return a; }
float CxPlugWaterSpec(float f) { return f; }
vec3 CxPlugWaterShore(vec3 lit, float depth, float open, float ice, vec3 light, vec2 screen, float tick) { return lit; }
