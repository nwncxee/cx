/// The display-space overlays in ONE encode bracket and in inc_standard.shd's own order: the content's hooks
/// (noir desat, racial vision), then the targeting shape last, so a caster reads its colour over a monochrome
/// scene. All run on display colour; a content inc_target whose stock entry point vanilla runs on working colour
/// gets that colour back inside the CxTargetApply adapter.
vec3 CxDisplayOverlays(vec3 lin)
{
    float strength = CxTargetStrength();
#ifdef CX_DISPLAY_HOOK_NOOP
    if (strength <= 0.0) return lin;
    vec4 c = vec4(pow(max(lin, vec3(0.0)), vec3(1.0 / $SRGB$)), 1.0);
#else
    vec4 c = vec4(pow(max(lin, vec3(0.0)), vec3(1.0 / $SRGB$)), 1.0);
    c.rgb = CxDisplayHook(c.rgb);
#endif
    CxTargetApply(c, strength);
    return pow(max(c.rgb, vec3(0.0)), vec3($SRGB$));
}

/// The CONTENT half alone, for a stage whose stock counterpart runs the hooks but not the targeting shape.
/// `fswater.shd` is the case: its tail calls ApplyNoirDesat and ApplyRacialVision and stops there, so the
/// shape on Alloy's water would paint a reticle vanilla never painted. Same encode bracket, one term short.
vec3 CxDisplayContent(vec3 lin)
{
#ifdef CX_DISPLAY_HOOK_NOOP
    return lin;
#else
    vec3 c = pow(max(lin, vec3(0.0)), vec3(1.0 / $SRGB$));
    c = CxDisplayHook(c);
    return pow(max(c, vec3(0.0)), vec3($SRGB$));
#endif
}
