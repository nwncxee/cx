// cx.shader slot "ice" (cx_water_fmain, file scope): what freezes the owned water stage. This default leaves the water
// open; a plugin's splice (cx.shader) replaces the whole file and defines the same three functions.

/// How much of this fragment is ice (x) and frost (y), 0..1 each; depth = metres of water over the bed here.
vec2 CxPlugIceCover(vec3 world, float depth) { return vec2(0.0); }

/// How open the shore is: 1 keeps the foam line and the soft edge, 0 is a crusted, frozen edge.
float CxPlugIceShore() { return 1.0; }

/// The lit colour with the ice and frost of cover over it. refr = the bed seen through, refl = the reflection,
/// fresnel = its weight, shaded = the surface's own specular, light = ambient plus diffuse at the fragment.
vec3 CxPlugIceShade(vec3 lit, vec2 cover, vec3 refr, vec3 refl, float fresnel, vec3 shaded, vec3 light) { return lit; }
