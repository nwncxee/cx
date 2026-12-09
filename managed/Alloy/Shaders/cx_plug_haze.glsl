// Splice slot "haze" (cx.shader): a plugin's outdoor air in cx_fog, laid on a lit LINEAR colour under the author's
// fog. It may read uEyePos, uFogSun and uFogHaze (x = 1 outdoors under a measured sky, else 0; uFogHazeColor = that
// sky's LINEAR colour). The default is clear air.
/// How much of a surface at world survives the air between it and the eye; 1 = all of it. Additive emitters and the
/// deferred lamps fade by this.
float CxHazeT(vec3 world) { return 1.0; }
/// The air over a lit LINEAR colour at world.
vec3 CxHaze(vec3 lin, vec3 world) { return lin; }
