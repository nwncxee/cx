/// Ultra-lean forward stage for additive lit glow draws (<c>VkPrograms.Id.LitGlow</c>, <c>CX_GLOW_WRITE</c>).
/// Additive meshes blend into the display-space glow layer (<c>VkTargets.Glow</c>), so screen-space AO, shadow
/// maps, environment probes, weather, decals, OIT, and PBR specular/coat/sheen lobes are compiled out. Zero-alpha
/// and pure-black diffuse texels discard ahead of lighting, and pure-emissive materials skip the cluster walk.
void CxGlowMain()
{
    vec3 N = CxFaceNormal(vNrm, gl_FrontFacing);
    if (uViz == 4) { frag = vec4(0.0, 1.0, 1.0, 1.0); return; }
    if (uViz == 1) { frag = vec4(CxClusteredDiffuse(vWorld, N, vDepth), 1.0); return; }
    if (uViz == 2)
    {
        float n = float(CxClusterN(CxCluster(vDepth))) / float(CX_CLUSTER_CAP);
        frag = vec4(n, 1.0 - n, 0.0, 1.0);
        return;
    }
    if (uViz == 38)
    {
        float t = clamp(float(CxClusterN(CxCluster(vDepth))) / 32.0, 0.0, 1.0);
        vec3 h = t < 0.25 ? mix(vec3(0.0), vec3(0.0, 0.0, 1.0), t * 4.0)
               : t < 0.5 ? mix(vec3(0.0, 0.0, 1.0), vec3(0.0, 1.0, 0.0), (t - 0.25) * 4.0)
               : t < 0.75 ? mix(vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 0.0), (t - 0.5) * 4.0)
               : mix(vec3(1.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), (t - 0.75) * 4.0);
        frag = vec4(h, 1.0);
        return;
    }

    // Explicit derivatives ahead of every per-fragment discard so quad gradients stay defined.
    vec2 du1 = dFdx(vUV), du2 = dFdy(vUV);
    vec3 dp1 = dFdx(vWorld), dp2 = dFdy(vWorld);
    CxDraw d = uDraw[vDraw];
    float kh = CxKeyhole(d.rot.z, vWorld, vDepth);
    if (kh < 0.0) discard;

    int slots = int(d.pbr.w);
    cxFragNormal = (slots & CX_SLOT_NORMAL) != 0;
    cxTransl = 1.0 - clamp(d.rot.w, 0.0, 1.0);

    float arrive = d.ext2.z > 0.0 ? clamp((uNow - d.ext2.z) / CX_ARRIVE_SECONDS, 0.0, 1.0) : 1.0;
    bool plt = CxPltOn(vDraw);
    float lodScale = exp2(uLodBias);
    vec2 tapDx = du1 * lodScale, tapDy = du2 * lodScale;
    float arriveBias = uLodBias + (1.0 - arrive) * (1.0 - arrive) * CX_ARRIVE_MIPS;
    vec4 texel = plt ? CxPltResolve(uTex, vUV, arriveBias, vDraw)
               : arrive < 1.0 ? textureGrad(uTex, vUV, du1 * exp2(arriveBias), du2 * exp2(arriveBias))
               : textureGrad(uTex, vUV, tapDx, tapDy);
    if (arrive < 1.0)
    {
        if (!plt) texel.a = textureGrad(uTex, vUV, tapDx, tapDy).a;
        texel.rgb = mix(vec3(1.0), texel.rgb, smoothstep(0.0, 0.35, arrive));
    }

    bool alphaIsEnv = (slots & CX_SLOT_ENV) != 0;
    float coverage = alphaIsEnv ? 1.0 : texel.a;
    float outAlpha = coverage * d.rot.w;
    if (uAlphaCut >= 0.0 && (coverage <= uAlphaCut || (uAlphaCut == 0.0 && outAlpha <= 0.0))) discard;
    if (alphaIsEnv) texel.rgb = mix(texel.rgb, CX_ENV_GREY, 1.0 - texel.a);

    bool hasIllum = (slots & CX_SLOT_ILLUM) != 0;
    // Black diffuse texels on an additive draw add zero radiance (additive fog attenuates rather than adding haze).
    if (uViz == 0 && !hasIllum && max(texel.r, max(texel.g, texel.b)) <= 0.0) discard;

    vec3 albedo = CxLinear(texel.rgb);
    if (uViz == 31) { frag = vec4(albedo, 1.0); return; }

    vec3 matAmbient = d.amb.rgb;
    vec3 matDiffuse = d.dif.rgb;
    vec3 cxBorderMul = vec3(1.0);
    float cxBorderSpec = 1.0, cxBorderHaze = 0.0;
    bool cxBorder = uBorderBox.z > 0.5
        && ((slots & CX_SLOT_BORDER) != 0
            || (d.emi.w >= 0.0
                && (uBorderBox.z >= 1.5 ? CxBorderDist(vWorld) > 0.0
                                        : (d.emi.w < 0.5 && CxBorderDist(d.model[3].xyz) > 0.0))));
    if (cxBorder)
    {
        CxBorderTerms(vWorld, cxBorderMul, cxBorderSpec, cxBorderHaze);
        matAmbient *= cxBorderMul;
        matDiffuse *= cxBorderMul;
    }

    vec3 lit = vec3(0.0);
    if (max(matDiffuse.r, max(matDiffuse.g, matDiffuse.b)) > 0.0
        || max(matAmbient.r, max(matAmbient.g, matAmbient.b)) > 0.0)
    {
        if (cxFragNormal)
        {
            vec3 T, B;
            float inv;
            if (vTan.w != 0.0)
            {
                T = normalize(vTan.xyz);
                B = cross(N, T) * vTan.w;
                inv = 1.0;
            }
            else
            {
                vec3 p2 = cross(dp2, N), p1 = cross(N, dp1);
                T = p2 * du1.x + p1 * du2.x;
                B = p2 * du1.y + p1 * du2.y;
                float uvDet = du1.x * du2.y - du1.y * du2.x;
                inv = inversesqrt(max(max(dot(T, T), dot(B, B)), 1e-12)) * (uvDet < 0.0 ? -1.0 : 1.0);
            }
            vec3 nm;
            nm.xy = textureGrad(uNrmTex, vUV, tapDx, tapDy).rg * 2.0 - 1.0;
            nm.z = sqrt(max(1.0 - dot(nm.xy, nm.xy), 0.0));
            N = normalize(mat3(T * inv, B * inv, N) * nm);
        }
        if (uViz == 7) { frag = vec4(N * 0.5 + 0.5, 1.0); return; }

        float sunDot = dot(N, uAreaDir);
        float sunRaw = clamp(sunDot, 0.0, 1.0);
        vec3 sunSpec;
        vec3 sun = CxSunLight(N, 1.0, 1.0, sunSpec);
        vec3 sunSss = uAreaDiffuse * (max(sunDot + uSss.x, 0.0) * uSss.y);

        vec3 lmIrr, lmDir, lmSub, pointSpec;
        float lmDirLen;
        CxChart chart = uChart[vDraw];
        bool baked = CxLightmap(chart.rec, vChart, lmIrr, lmDir, lmDirLen);
        vec3 point = CxClusteredLightLm(vWorld, N, vec3(0.0, 0.0, 1.0), vDepth, 0.0, 1.0, 0.0,
                                        baked ? 1.0 : 0.0, 0.0, vec4(0.0), vec4(-1.0), pointSpec, lmSub);
        point -= cxAmbWalk;
        if (baked)
            point += CxLightmapLit(lmIrr, lmDir, lmDirLen, N, normalize(vNrm)) * uDayDim;

        vec3 diffuse = sun + sunSss + point;
        vec3 ambient = (uAreaAmbient * mix(1.0 - uAmbWrap, 1.0, sunRaw) + cxAmbWalk) * matAmbient;
        lit = albedo * CxLitFloor(ambient + diffuse * matDiffuse + d.emi.rgb);
    }
    else
    {
        if (uViz == 7) { frag = vec4(N * 0.5 + 0.5, 1.0); return; }
        lit = albedo * CxLitFloor(d.emi.rgb);
    }

    if (hasIllum)
        lit += CxLinear(textureGrad(uIllumTex, vUV, tapDx, tapDy).rgb) * (uMaterial.x > 0.5 && d.ext2.x >= 0.0 ? d.ext2.x : 1.0);

    if (uViz == 0 && max(lit.r, max(lit.g, lit.b)) <= 0.0) discard;

    // Additive fog attenuates radiance by transmittance rather than adding fog colour onto the glow target.
    float fade = kh * (1.0 - CxFogRevealFactor(vWorld, vDepth, d.ext2.w)) * (1.0 - cxBorderHaze);
    if (uViz == 0 && fade <= 0.0) discard;
    vec3 outRgb = CxDisplayOverlays(lit * fade);
    frag = vec4(CxDisplay(outRgb), outAlpha);
}
