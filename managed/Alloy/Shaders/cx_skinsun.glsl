// The sun in skin: cx_skin's light for a stage that has the sun's cascades (cx_sunshadow) as well.
#ifndef CX_SKINSUN_GLSL
#define CX_SKINSUN_GLSL
/// Is the way to the sun open from <paramref name="depth"/> off the point? <paramref name="none"/> where no cascade holds it.
/// Two texels aside (CxSkinAside), for its four taps reach further than a lamp's one.
float CxSunOpen(vec3 worldPos, vec3 N, float depth, float none)
{
    vec3 p = worldPos + uAreaDir * depth, aside = 2.0 * CxSkinAside(N, uAreaDir);
    for (int i = 0; i < uSunCascades; i++)
    {
        vec3 ndc = CxSunNdc(i, p, aside, 0.0);
        if (!all(lessThanEqual(abs(ndc.xy), vec2(CX_SUN_BORDER))) || !(abs(ndc.z) <= 1.0)) continue;
#ifdef CX_SUN_SOFT
        cxSunState = 0;
#endif
        return CxSunTaps(i, ndc, 0.0, 1.0 / vec2(textureSize(uSunShadow, 0).xy));
    }
    return none;
}

/// The sun's soft term on skin, from the <paramref name="grey"/> one it takes the place of. The side that faces the sun has the
/// surface's own shadow, <paramref name="sunVis"/>; the one turned from it is looked up from past the part itself, which is why
/// the gate of the surface's shadow (CxSunShadowGate) has no need to reach as far as the red does.
vec3 CxSkinSun(vec3 grey, vec3 worldPos, vec3 N, float ndl, float sunVis)
{
    vec3 wrap = CxSkinWrap(), soft = CxSkinSoft(ndl, wrap);
    float front = smoothstep(0.0, CX_SKIN_TURN, ndl), thin = cxKindOwn.z * max(-ndl, 0.0);
    bool maps = uSunCascades > 0 && cxRecvShadow > 0.0;
    vec3 lit = soft * (front * sunVis);
    float clouds = front < 1.0 && cxRecvShadow > 0.0 ? CxCloudShade(worldPos) : 1.0;
    if (front < 1.0 && soft.r > 0.0)
        lit += soft * ((1.0 - front) * clouds * (maps ? CxSunOpen(worldPos, N, CxSkinDepth(ndl), 1.0) : 1.0));
    if (maps && thin > 0.0) lit += CX_SKIN_THROUGH * (thin * clouds * CxSunOpen(worldPos, vec3(0.0), CX_SKIN_THIN, 0.0));
    return mix(grey, uAreaDiffuse * lit, cxKindOwn.x);
}
#endif
