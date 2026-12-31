// The cutout, then #363's dither: the body every masked depth stage runs.
    float t = texture(uTex, vUV).a;
    if (t <= uAlphaCut) discard;
    // the colour pass's own blend weight: coverage (1 where the diffuse alpha is no weight) x the shadow's alpha (CxCastAlpha)
    float a = (uEnvAlpha != 0 ? 1.0 : t) * vAlpha;
    if (uDither > 0 && cxHash(uvec2(gl_FragCoord.xy) / uDither) > a) discard;
