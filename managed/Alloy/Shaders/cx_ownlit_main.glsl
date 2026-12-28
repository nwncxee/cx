#ifdef CX_GLOW_WRITE
#include "cx_ownlit_glow.glsl"
#endif
#ifdef CX_OIT_FOLIAGE
#include "cx_ownlit_fol.glsl"
#endif
#include "cx_ownlit_synth.glsl"
#include "cx_wx_litsplice.glsl"
#include "cx_spill_lit.glsl"
#include "cx_ownlit_light.glsl"
#include "cx_wx_litprobe.glsl"
#include "cx_ownlit_tail.glsl"
