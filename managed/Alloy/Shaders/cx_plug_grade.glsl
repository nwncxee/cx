// Splice slot "grade" (cx.shader): a plugin's colour grade in cx_resolve_f, on the display-linear colour after the
// tonemap and before the overlay and the encode. It reads its values as CX_GRADE, the vec4 a plugin sets through
// cx.grade (all zero until set). The default leaves the colour as it is.
vec3 CxPlugGrade(vec3 c) { return c; }
