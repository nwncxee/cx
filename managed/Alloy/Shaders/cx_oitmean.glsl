vec4 CxOitMean(ivec2 p, float reveal)
{
    if (!(reveal < 1.0)) discard;   // also NaN: nothing well-formed wrote here
    reveal = max(reveal, 0.0);
    vec4 accum = texelFetch(uAccum, p, 0);
    vec3 c = accum.rgb / max(accum.a, 1e-5);
    if (any(isinf(c)) || any(isnan(c))) c = vec3(0.0);
    return vec4(c, reveal);
}
