// cx.shader slot "icepaint" (cx_ownlit_main, file scope): what freezes painted water (the wlook slot). This default
// leaves it open; a plugin's splice (cx.shader) replaces the whole file and defines the same three functions.

/// How much of this painted-water fragment is ice (x) and frost (y), 0..1 each.
vec2 CxPlugIcePaintCover(vec3 world) { return vec2(0.0); }

/// The painted water's surface under cover: its normal, the film's coverage and roughness (the reflection's floor).
void CxPlugIcePaintSurface(vec3 world, vec2 cover, inout vec3 N, inout float film, inout float filmRough) {}

/// The painted water's albedo with the ice and frost of cover over it; bed = the dry paint under the water.
vec3 CxPlugIcePaintAlbedo(vec3 albedo, vec3 bed, vec2 cover) { return albedo; }
