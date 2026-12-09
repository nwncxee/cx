// cx.shader slot "wake" (the owned water stage, cx_water_fmain, file scope): water a plugin moves -- the rings, wakes and
// splashes of a surface simulation it steps itself (cx.pass compute, its heightfield published through
// cx_plug_images.glsl). This default leaves the water as the waves made it; a plugin's splice replaces the whole file
// and defines the same two functions.

/// The wave normal with the plugin's surface over it, after the stock waves and the "water" slot, before the rain rings
/// and the ice. surf = the surface's world xy, surfN = the mesh's world normal; foam = crest foam 0..1 for the composite.
vec3 CxPlugWakeNormal(vec3 N, vec2 surf, vec3 surfN, out float foam) { foam = 0.0; return N; }

/// The composite with that foam over it: ice = the ice cover here (cx_plug_ice), light = ambient plus diffuse at the
/// fragment. Called only where foam > 0, never in a capture.
vec3 CxPlugWakeFoam(vec3 lit, float foam, float ice, vec3 light) { return lit; }
