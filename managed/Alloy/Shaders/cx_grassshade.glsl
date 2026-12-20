// The sun's shadow on a blade past uShade. Inside it a blade takes the cascade taps per fragment; #355 stops
// them there, the frame's costliest term on a blade a few pixels tall. Past it the blade takes ONE answer,
// asked at its root in the vertex stage (vSun): the shade of the ground it stands on, which is what a far
// field has to agree with -- a tree's or a wall's shadow, never a neighbouring blade's. Without it a far field
// stood fully sunlit on shadowed ground. The two cross-fade over the last stretch of uShade, so the hand-over
// draws no ring; the vertex stage asks only from where the fade begins.
const float CX_GRASS_SHADE_LO = 0.8;
// 0 = the fragment's own taps, 1 = the root's answer
float CxGrassRootShade(float dist) { return smoothstep(CX_GRASS_SHADE_LO * uShade, uShade, dist); }
