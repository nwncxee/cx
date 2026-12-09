// cx.shader slot "sway" (vertex stages): vec3 CxPlugSway(CxDraw d, vec3 p) -- the model-space offset a record's vertex
// at <p> moves by now, read off the record's look lanes (cx_leaf.glsl). No parameters here: the depth, cast and motion
// programs bind no pass block. The default moves nothing.
vec3 CxPlugSway(CxDraw d, vec3 p) { return vec3(0.0); }
