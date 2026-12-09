// painted water's ice is a plugin's (cx.shader slot "icepaint"), at file scope ahead of main
#include "cx_plug_icepaint.glsl"
#include "cx_ownlit_synth.glsl"
#include "cx_wx_litsplice.glsl"
    // cx.shader slot "wlook": painted water's layer, after the weather splice so it rides that film rather than racing it
    CxPlugWaterLook(d, V, N, albedo, wxFilm, wxFilmRough, cxFilmF0);
#include "cx_ownlit_light.glsl"
#include "cx_wx_litprobe.glsl"
#include "cx_ownlit_tail.glsl"
