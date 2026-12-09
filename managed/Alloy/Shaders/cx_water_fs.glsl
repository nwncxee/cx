#include "cx_water_fhead.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_wx_impact.glsl"
// the footprint field (Weather.Tracks) for the ice slot's snow: zw = its clock and refill rate, xy unused here
uniform vec4 uWxRun;
#include "cx_wx_track.glsl"
#include "cx_keyfog.glsl"
#include "cx_vanenv_f.glsl"
#include "cx_target.glsl"
#include "cx_hook_f.glsl"
#include "cx_overlays.glsl"
#include "cx_water_fmain.glsl"
