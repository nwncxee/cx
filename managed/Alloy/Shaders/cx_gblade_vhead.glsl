// CX-24: the procedural blade vertex head. A tuft is read off the scatter's record by gl_VertexID, uBlades blades of
// 2*uSegments+1 vertices each, root pairs up to a single tip vertex. A near one is one triangle strip, the first and the
// last vertex of a blade twice so that nothing is drawn between it and the next; a far blade is a triangle of a plain list.
#version 460 core
// the velocity pass redraws every blade and keeps only the fragments whose depth equals the colour
// pass's: two programs over this one text, so the clip position must come out bit-identical from both
invariant gl_Position;
layout(location = 2) in vec4 iPos;      // xyz world root, w facing (radians about Z)
layout(location = 3) in vec4 iParam;    // x height, y material*4 + cell plus the metres of snow it stands in, z what the patch it grows in is like 0..1, w bend
layout(location = 4) in vec4 iNrm;      // xyz the ground's normal, w fade (1 = whole, 0 = the ground's colour)
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
#include "cx_gbladebuf.glsl"
#include "cx_gsway.glsl"
#include "cx_grasstuft.glsl"
#include "cx_wx_soak.glsl"
layout(std430, binding = 13) readonly buffer CxGrassTuft { uint uTuftIn[]; };
uniform mat4 uVP;
uniform vec4 uLod;             // x full-density radius, y keep floor, z width exponent, w height exponent
uniform vec2 uSnow;            // y = winter look
uniform float uWindGain;
uniform float uWindSpeed;
uniform int uSegments;         // strip pairs of a blade: 2 near, 1 far
uniform int uBlades;           // blades a tuft
uniform float uTuftKeep;       // how much longer a tuft stands than the ladder alone says: it thins inside first
uniform float uWidth;          // blade width at the root, as a share of its height
uniform int uVLit;
uniform int uCast;
uniform float uCastWidth;
uniform int uLit;
uniform float uShade;          // past this, the sun's shadow is the tuft's one answer (cx_grassshade.glsl)
uniform int uGroundOn;         // 1 = the fade goes out through the ground blend; 0 = the blade shrinks instead
// CX-43: uAreaAmbient / uAreaDiffuse / uAreaDir ride the pass block.
#include "cx_pass.glsl"
out vec3 vLight;               // a near blade's lamps; a far one's colour, fogged
out vec3 vWorld;
out float vRoot;
out float vLookDown;
flat out float vFade;
#ifdef CX_GRASS_FAR
// a far blade's stage lights it, out of the light its tuft took, and what follows only blends that into the ground
uniform vec4 uLook;            // x backlit transmission, y specular sheen, w the wet-darkening exponent scale
uniform float uRootAo;
vec3 vNrm, vColRoot, vColMid, vColTip, vMatDif, vMatAmb;
float vDepth, vDist, vSun;
#else
out vec3 vNrm;
out float vDepth;
out float vDist;
flat out float vSun;           // the sun's visibility at the root, for a blade past uShade (1 inside it)
flat out vec3 vColRoot;
flat out vec3 vColMid;
flat out vec3 vColTip;
flat out vec3 vMatDif;
flat out vec3 vMatAmb;
#endif

float CxGrassKeep(float d)
{
    if (d <= uLod.x) return 1.0;
    float r = uLod.x / d;
    return max(uLod.y, r * r);
}

vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1   // CX-188: cx_lightfrag's slimmed walk -- not a baked receiver, one shadow tap per light
