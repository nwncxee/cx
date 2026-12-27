// How high the floor's material stands, 0 in its deepest crevice and 1 at its top, for the fluids that run into them. The
// height map tells it, each texel measured between the lowest and the highest one round it: maps are drawn at any contrast,
// and a joint is what lies under the stones beside it. The paint has a say too: a joint is painted darker than the stones, and
// a stone lighter in its middle. Without a height map the slopes of the normal map are summed inwards from a ring.
// du, dv: the footprint; metres: what each of its two sides spans on the ground. Every blur is a size on the ground, so the
// floor the fluid ran over (cx_spfloor_f) is the one it is drawn on, from any distance.
float CxSpillPaint(vec2 uv, vec2 du, vec2 dv, vec2 metres, float size)
{
    vec2 k = max(vec2(1.0), size / max(metres, vec2(1e-6)));
    return dot(textureGrad(uTex, uv, du * k.x, dv * k.y).rgb, vec3(0.3, 0.59, 0.11));
}
float CxSpillMapped(vec2 uv, vec2 du, vec2 dv, vec2 metres, float size)
{
    vec2 k = max(vec2(1.0), size / max(metres, vec2(1e-6)));
    return textureGrad(uHeightTex, uv, du * k.x, dv * k.y).r;
}
float CxSpillHeight(int slots, vec2 uv, vec2 du, vec2 dv, vec2 metres)
{
    float round = CxSpillPaint(uv, du, dv, metres, 0.35) + 0.02;
    float joint = 0.5 * (CxSpillPaint(uv, du, dv, metres, 0.022) + CxSpillPaint(uv, du, dv, metres, 0.045)) / round;
    float dome = CxSpillPaint(uv, du, dv, metres, 0.11) / round;
    float paint = 0.7 * smoothstep(0.45, 1.05, joint) + 0.3 * smoothstep(0.72, 1.12, dome);
    float perM = length(du) / max(metres.x, 1e-6);
    if ((slots & CX_SLOT_HEIGHT) != 0)
    {
        float own = CxSpillMapped(uv, du, dv, metres, 0.015), low = own, high = own;
        for (int i = 0; i < 14; i++)
        {
            bool near = i < 6;
            float turn = near ? float(i) * 1.0471976 : (float(i) - 5.5) * 0.7853982;
            float v = CxSpillMapped(uv + vec2(cos(turn), sin(turn)) * (near ? 0.07 : 0.16) * perM, du, dv, metres, near ? 0.03 : 0.05);
            low = min(low, v);
            high = max(high, v);
        }
        // a map flatter than this is grain, not stones
        float t = 1.0 - (high - own) / max(high - low, 0.06);
        return 0.5 * (paint + 0.8 * smoothstep(0.1, 0.6, t) + 0.2 * t);
    }
    if ((slots & CX_SLOT_NORMAL) != 0)
    {
        const vec3 at = vec3(0.005, 0.013, 0.028), wide = vec3(0.007, 0.011, 0.02);
        float up = 0.0;
        for (int r = 0; r < 3; r++)
        {
            vec2 tap = max(vec2(length(du), length(dv)), vec2(at[r] * 0.7 * perM));
            for (int i = 0; i < 6; i++)
            {
                float turn = (float(i) + 0.5 * float(r & 1)) * 1.0471976;
                vec2 way = vec2(cos(turn), sin(turn));
                vec3 n = CxNormalSample(textureGrad(uNrmTex, uv + way * at[r] * perM, vec2(tap.x, 0.0), vec2(0.0, tap.y)).rg);
                up += wide[r] * dot(n.xy, way) / max(n.z, 0.2) / 6.0;
            }
        }
        return 0.5 * (paint + clamp(0.6 + up / 0.006, 0.0, 1.0));
    }
    return paint;
}
