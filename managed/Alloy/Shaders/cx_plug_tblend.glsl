// cx.shader slot "tblend" (the reflection history pass, cx_ssrhist_f): vec3 CxPlugTileBlend(ivec2 px, vec2 size) -- a
// colour correction added onto the frame at pixel <px> of a <size> target, under ONE/ONE. In reach: uDepth (the frame
// depth), uColor (the colour chain), uInvProj, uInvView and uCurVp. Parameters are loose here (CX_PLUG_LOOSE). Not
// called in a capture. The default adds nothing.
vec3 CxPlugTileBlend(ivec2 px, vec2 size) { return vec3(0.0); }
