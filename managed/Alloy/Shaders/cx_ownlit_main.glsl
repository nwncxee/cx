#ifdef CX_GLOW_WRITE
#include "cx_ownlit_glow.glsl"
#endif
#include "cx_ownlit_synth.glsl"
#include "cx_wx_litsplice.glsl"
#include "cx_ownlit_light.glsl"
#ifndef CX_DEFERRED_SUN
#include "cx_wx_litprobe.glsl"
#endif
#include "cx_ownlit_tail.glsl"
