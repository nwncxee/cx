// The blade's root, and the whole of one on its way out, go into the frame that stood here before the grass.
vec3 CxBladeIntoGround(vec3 col)
{
    if (uGroundOn == 0) return col;
    vec3 g = texture(uGround, gl_FragCoord.xy * uPixel.xy).rgb;
    if (uGroundTint > 0.0) col = mix(g, col, max(smoothstep(0.0, uGroundTint, vRoot), 1.0 - vLookDown));
    // the ladder's thinning edge and the far cut go out INTO the ground, not out of the frame: a blade on
    // its way out takes the colour of what is behind it, so no edge line and no pop
    return mix(g, col, vFade);
}

#ifdef CX_GRASS_FAR
// A far blade was lit where its vertices were made (CxTuftLit).
void main()
{
    CxReflNone();
    frag = vec4(CxDisplayOverlays(CxBladeIntoGround(vLight)), 1.0);
}
#else
void main()
{
    // the cell's own colours, root to tip, off the art (GrassAtlas)
    vec3 ramp = vRoot < 0.5 ? mix(vColRoot, vColMid, vRoot * 2.0) : mix(vColMid, vColTip, vRoot * 2.0 - 1.0);
    vec3 albedo = CxLinear(ramp);
    if (uSnow.y > 0.0)
    {
        float bSnowOpen = CxSnowOpen(vWorld, vec3(0.0, 0.0, 1.0), 1.0, uCoverEsmP.z > 0.5);
        float bSnow = uSnow.y * bSnowOpen;
        float lum = dot(albedo, vec3(0.3, 0.59, 0.11));
        albedo = mix(albedo, lum * vec3(1.15, 0.95, 0.6), uSnow.y * mix(0.35, 1.0, bSnowOpen) * 0.8);
        albedo = mix(albedo, vec3(0.88, 0.91, 0.96), bSnow * smoothstep(0.45, 0.9, vRoot) * 0.85);
    }
    // R5: rain darkens the blade as it darkens the ground under it, off the same wetness map and the same
    // cover-map shelter test the cards and the lit stage read -- a blade under a roof is dry now. The soak
    // is bounded (cx_wx_soak): the linear scale this line used to be went NEGATIVE past a darkening knob
    // of 1 at full wetness, which is the black grass.
    float bWet = 0.0;
    if (uWxMapXf.w > 0.0 || uLook.z > 0.0)
    {
        vec4 bWx = CxWetMap(vWorld.xy);
        bool bMapped = CxWetMapped(bWx);
        float bWetBase = bMapped ? bWx.x * uWxMapXf.w : uLook.z;
        if (bWetBase > 0.0)
        {
            bWet = clamp(bWetBase * CxWetOpenFast(vWorld, vec3(0.0, 0.0, 1.0), bMapped ? CxWetShelter(bWx, vWorld.z) : 1.0), 0.0, 1.0);
            albedo = CxWetSoak(albedo, uLook.w * bWet * CX_WX_LEAF_SOAK);
        }
    }
    vec3 N = normalize(vNrm);
    vec3 V = normalize(uEyePos - vWorld);
    float ndlRaw = dot(N, uAreaDir);
    float ndl = clamp(ndlRaw, 0.0, 1.0);
    bool near = vDist <= uShade;
    // a blade is two-sided: shadow it on its sun-facing side, never skip it as back-facing (lit). Past uShade
    // the shadow is the one its root took in the vertex stage (cx_grassshade.glsl), faded in before the taps stop.
    float sh = near ? mix(CxSunShadow(vWorld, faceforward(N, -uAreaDir, N), 1.0, abs(ndlRaw)), vSun, CxGrassRootShade(vDist)) : vSun;
    if (uViz == 3) { frag = vec4(vec3(sh), 1.0); return; }
    // a little wrap: a blade is thin, light reaches past its terminator
    vec3 sun = uAreaDiffuse * clamp((ndlRaw + 0.3) / 1.3, 0.0, 1.0) * sh;
    vec3 point = uVLit != 0 ? vLight : ((uLit != 0 && near) ? CxClusteredDiffuse(vWorld, N, vDepth) : vec3(0.0));
    // backlit: the sun behind the field shines THROUGH it, tinted by the blade, strongest toward the tip
    float back = pow(clamp(dot(-V, uAreaDir), 0.0, 1.0), 4.0) * uLook.x * (0.35 + 0.65 * vRoot);
    float sheen = pow(clamp(dot(N, normalize(uAreaDir + V)), 0.0, 1.0), 40.0) * uLook.y * vRoot;
    // self-occlusion inside the clump: the root sits in its neighbours' shade
    float ao = mix(1.0 - uRootAo, 1.0, sqrt(vRoot));
    float skyView = CxSkyView(vWorld, CX_SKY_UP);
    vec3 lit = albedo * (CxLitFloor(uAreaAmbient * vMatAmb * skyView + point * vMatDif) * ao
                        + (sun * ao + uAreaDiffuse * sh * back) * vMatDif);
    vec3 bMul = vec3(1.0);
    float bSpec = 1.0, bHaze = 0.0;
    if (uBorderBox.z > 0.5 && CxBorderDist(vWorld) > 0.0) CxBorderTerms(vWorld, bMul, bSpec, bHaze);
    lit = lit * bMul + uAreaDiffuse * sh * (sheen * bSpec);
    // CX-51: a wet blade reflects as the wet ground around it does -- the probe, under the split-sum
    // weight at the roughness the wet splice gives that ground (the generated 0.55, wetted toward 0.35). Without
    // it a reflective patch of ground shows around blades that ignore it, as if glued on. A dry one has none: its
    // neighbours stand between it and the sky, and the sky's grey over so dark a green was most of its colour.
    if (near && bWet > 0.0 && uProbeMips > 0.0)
    {
        float gRough = mix(0.55, 0.35, bWet);
        vec3 Nv = faceforward(N, -V, N);   // two-sided: the face toward the eye
        vec3 R = reflect(-V, Nv);
        vec2 gAb = CxEnvBrdf(max(dot(Nv, V), 1e-3), sqrt(gRough));
        float gW = min((CX_DIELECTRIC_F0 * gAb.x + gAb.y) * uProbeGain, 1.0) * bWet;
        vec3 gEnv = CxProbeFetch(uProbe, vWorld, R, sqrt(gRough) * (uProbeMips - 1.0));
        float gShade = CxReflShade(uAreaAmbient * skyView + sun, uAreaAmbient + uAreaDiffuse);
        lit += gEnv * (gW * gShade * ao * bSpec);
    }
    if (bHaze > 0.0) lit = CxBorderHaze(lit, bHaze);
    CxReflNone();   // the trace leaves a blade alone: the record under it is the ground it covers
    vec3 col = CxFog(lit, vWorld, vDepth);
    col = CxBladeIntoGround(col);
    frag = vec4(CxDisplayOverlays(col), 1.0);
}
#endif
