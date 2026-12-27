// Where the film over the texel seen here is on the screen. cx_spill_cs lays the film out over the polygon, and the height map
// moved the texel by `sunk` texture units along it: a joint seen slantwise is drawn beside its place, and its fluid with it.
ivec2 CxSpillPixel(vec2 sunk, vec2 du1, vec2 du2)
{
    vec2 own = gl_FragCoord.xy;
    vec2 wide = vec2(dFdx(vDepth), dFdy(vDepth));
    float det = du1.x * du2.y - du1.y * du2.x;
    if (dot(sunk, sunk) == 0.0 || abs(det) < 1e-16) return ivec2(own);
    // pixels as if the surface faced the eye, then as it runs away from it
    vec2 to = vec2(sunk.x * du2.y - sunk.y * du2.x, du1.x * sunk.y - du1.y * sunk.x) / det;
    float there = max(vDepth + dot(wide, to), 0.25 * vDepth);
    to *= vDepth / there;
    ivec2 size = textureSize(uSceneDepth, 0);
    for (int i = 0; i < 4; i++)
    {
        ivec2 p = ivec2(own + to);
        // what stands in front of it hides the film there: the nearest that shows is taken
        if (uSsaoOn <= 0) return p;
        if (all(greaterThanEqual(p, ivec2(0))) && all(lessThan(p, size))
            && CxDepthViewZ(texelFetch(uSceneDepth, p, 0).r, uDecalZ) > there - 0.05 - abs(wide.x) - abs(wide.y)) return p;
        to *= 0.5;
        there = 2.0 * there * vDepth / (there + vDepth);
    }
    return ivec2(own);
}
