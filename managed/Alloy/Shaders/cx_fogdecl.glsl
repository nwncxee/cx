// #124: the uniforms behind the camera dissolve and scene fog, in both fragment stages. All
// four come straight out of the engine's own globals -- the same values GLRender::SetUniforms
// @0x4ccbf0 hands its own shaders -- so nothing here is a reconstruction of engine state.
// #341: the fog block on its own, so a stage can fog without declaring the keyhole's
// uniforms. uEyePos lives here rather than in each stage's own head because the fog target is
// direction-dependent now and every fogging stage needs the same view ray.
#include "cx_fogterms.glsl"
uniform vec3 uEyePos;          // #120: this pass's camera, for the view vector
