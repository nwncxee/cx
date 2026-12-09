// The snow layer's vertex stage (cx.pass at after.deferred_lights): no attributes -- the grid is generated from the
// vertex index around the focus. The cx_* includes are CX's; the snow_* ones the plugin splices before handing it over.
#version 460 core
#include "cx_featdecl.glsl"
uniform mat4 uVP;
uniform vec4 uSnowGrid;    // xy = this ring's world origin, z = its cell in metres, w = cells across
uniform vec4 uSnowHole;    // the inner ring's world rect (min xy, max xy) the outer ring leaves out; zero = none
uniform vec4 uSnowRing;    // x = 1 when prints carve this ring, y = the next coarser ring's cell (the border's morph step), z = 1 when that ring carves
// CX-43: uAreaAmbient / uAreaDiffuse / uAreaDir ride the pass block.
#include "cx_pass.glsl"
#include "cx_ssr.glsl"
uniform int uOit;          // the weather library's OIT gate: this pass never composites, so it reads 0
out vec3 vWorld;
out vec3 vNrm;
out float vDepth;
out float vPacked;          // how pressed the snow is here, 0..1
out float vSnow;            // metres of snow standing here
out float vBase;            // metres of snow before prints carve it: scales their slope
flat out float vCarve;      // 1 on a ring prints carve
invariant gl_Position;
vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_wx_lib.glsl"
#include "snow_lib.glsl"
#include "snow_vmain.glsl"
