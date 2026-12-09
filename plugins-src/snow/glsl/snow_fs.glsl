// The snow layer's fragment stage (cx.pass at after.deferred_lights), lit as CX's own lit stage is.
#version 460 core
#define CX_FS 1
#define CX_LIGHT_LITE 1   // CX-188: cx_lightfrag's slimmed walk -- one shadow tap per light
#define CX_SKY_VIEW 1
in vec3 vWorld;
in vec3 vNrm;
in float vDepth;
in float vPacked;
in float vSnow;
in float vBase;            // metres of snow before prints carve it: scales their slope
flat in float vCarve;      // 1 on a ring prints carve
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"
uniform int uViz;          // /alloy viz: 3 = sun visibility, 9 = the light arriving, as the lit stage's own
uniform float uShade;      // past this, no shadow or per-fragment cluster taps
uniform int uLit;          // 0 = no cluster build this pass: ambient + sun only
uniform int uOit;          // the weather library's OIT gate: this pass never composites, so it reads 0
// CX-43: uAreaAmbient / uAreaDiffuse / uAreaDir ride the pass block.
#include "cx_pass.glsl"
#include "cx_skyview.glsl"
uniform samplerCube uProbe;
#include "cx_ssr.glsl"
#include "cx_reflrec.glsl"
layout(location = 0) out vec4 frag;
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_wx_lib.glsl"
#include "cx_keyfog.glsl"
#include "cx_vanenv_f.glsl"
#include "cx_target.glsl"
#include "cx_hook_f.glsl"
#include "cx_overlays.glsl"
#include "snow_lib.glsl"
#include "snow_fmain.glsl"
