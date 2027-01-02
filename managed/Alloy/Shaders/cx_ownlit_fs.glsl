#include "cx_ownlit_head.glsl"
#ifndef CX_OIT_FOLIAGE
#ifndef CX_GLOW_WRITE
#include "cx_localshadow.glsl"
#endif
#include "cx_lightfrag.glsl"
#ifndef CX_GLOW_WRITE
#include "cx_sunshadow.glsl"
#if defined(CX_KIND_LIGHT) && !defined(CX_DEFERRED_SUN)
#include "cx_skinsun.glsl"
#endif
#include "cx_wx_lib.glsl"
#include "cx_material.glsl"
#include "cx_pane.glsl"
#ifdef CX_GLASS
#include "cx_glass.glsl"
#endif
#endif
#include "cx_keyfog.glsl"
#include "cx_vanenv_f.glsl"
#ifdef CX_GLASS
// the engine block's camera: uVP may leave the frame's sub-pixel jitter to the viewport, and the scene was drawn with it
vec4 CxScreenClip(vec3 p) { return uEngProj * (uEngView * vec4(p, 1.0)); }
#endif
#include "cx_target.glsl"
#include "cx_hook_f.glsl"
#include "cx_overlays.glsl"
#ifndef CX_GLOW_WRITE
#include "cx_host_f.glsl"
#include "cx_spill_relief.glsl"
#include "cx_spill_sunk.glsl"
#include "cx_spill_blade.glsl"
#endif
#else
#include "cx_surfaceframe.glsl"
#include "cx_keyhole.glsl"
#endif
#include "cx_ownlit_main.glsl"
