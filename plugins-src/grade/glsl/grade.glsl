// grade: slot "grade", the resolve (cx_resolve_f). Reads CX_GRADE, never the parameters: the post chain binds no pass block.
vec3 CxPlugGrade(vec3 c)
{
    vec4 g = CX_GRADE;
    if (g.y != 0.0) c = max(mix(vec3(dot(c, vec3(0.2126, 0.7152, 0.0722))), c, 1.0 + g.y), vec3(0.0));
    // contrast pivots on 18% grey in log2, so mid-tones hold and the ends spread or gather
    if (g.x != 0.0) c = min(exp2((log2(max(c, vec3(1e-5))) - log2(0.18)) * (1.0 + g.x) + log2(0.18)), vec3(1.0));
    return c;
}
