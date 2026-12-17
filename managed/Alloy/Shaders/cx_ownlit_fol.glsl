/// Ultra-lean OIT material accumulation stage for stock-shader soft-alpha foliage (<c>VkPrograms.Id.LitOitFoliage</c>,
/// <c>CX_OIT_FOLIAGE</c>). Writes weighted albedo, world normal, linear view depth, and shared revealage per layer so
/// <c>cx_oitfol_cs</c> lights the weighted-average surface once per pixel instead of once per overlapping leaf card.
const float CX_OIT_FOL_DEPTH_SCALE = 0.0625; // 1 / 16: keeps W * vDepth * scale safe in Rgba16F across 1000+ layers

vec3 CxFolLinear(vec3 c)
{
    return pow(max(c, vec3(0.0)), vec3($SRGB$));
}

bool CxFolCoverCut(float coverage, float alpha)
{
    float s = coverage * alpha;
    return uAlphaCut >= 0.0 && coverage <= uAlphaCut
        || uOit != 0 && s <= 0.0
        || uSolid != 0 && s < CX_SOLID_ALPHA;
}

void CxOitFolMain()
{
    frag = vec4(0.0);
    oReveal = 1.0;
    oFolAlbedo = vec4(0.0);
    oFolNormal = vec4(0.0);

    // Explicit derivatives ahead of every per-fragment discard so quad gradients stay defined.
    vec2 du1 = dFdx(vUV), du2 = dFdy(vUV);
    vec3 dp1 = dFdx(vWorld), dp2 = dFdy(vWorld);
    CxDraw d = uDraw[vDraw];

    float kh = CxKeyhole(d.rot.z, vWorld, vDepth);
    if (kh < 0.0) discard;

    // Diffuse tap and coverage discard, matching LitBlended's early cut and leaf-card LOD alpha gain.
    float arrive = d.ext2.z > 0.0 ? clamp((uNow - d.ext2.z) / CX_ARRIVE_SECONDS, 0.0, 1.0) : 1.0;
    vec4 texel;
    if (arrive < 1.0)
    {
        float arriveBias = uLodBias + (1.0 - arrive) * (1.0 - arrive) * CX_ARRIVE_MIPS;
        float lodScale = exp2(uLodBias);
        texel = textureGrad(uTex, vUV, du1 * exp2(arriveBias), du2 * exp2(arriveBias));
        texel.a = textureGrad(uTex, vUV, du1 * lodScale, du2 * lodScale).a;
        texel.rgb = mix(vec3(1.0), texel.rgb, smoothstep(0.0, 0.35, arrive));
    }
    else
    {
        texel = texture(uTex, vUV, uLodBias);
    }

    float coverage = CxLodAlpha(texel.a);
    if (CxFolCoverCut(coverage, d.rot.w)) discard;

    float a = clamp(coverage * d.rot.w, 0.0, 1.0);
    float z = 1.0 / max(gl_FragCoord.w, 1e-5);
    float fd = texelFetch(uOitDepth, ivec2(gl_FragCoord.xy), 0).r;
    float dz = fd > gl_FragCoord.z && fd > 1e-6 ? z * (1.0 - gl_FragCoord.z / fd) : 0.0;
    if (dz > CX_OIT_BURIED)
    {
        oReveal = a;
        return;
    }

    vec3 N = CxFaceNormal(vNrm, gl_FrontFacing);
    int slots = int(d.pbr.w);
    if ((slots & CX_SLOT_NORMAL) != 0)
    {
        vec3 T, B;
        float inv;
        CxSurfaceFrame(N, vTan, dp1, dp2, du1, du2, T, B, inv);
        float lodScale = exp2(uLodBias);
        vec3 nm = CxNormalSample(textureGrad(uNrmTex, vUV, du1 * lodScale, du2 * lodScale).rg);
        N = CxMappedNormal(N, T, B, inv, nm);
    }

    vec3 albedo = CxFolLinear(texel.rgb) * d.dif.rgb;
    if (uBorderBox.z > 0.5)
    {
        bool cxBorder = (slots & CX_SLOT_BORDER) != 0
            || (d.emi.w >= 0.0
                && (uBorderBox.z >= 1.5 ? CxBorderDist(vWorld) > 0.0
                                        : (d.emi.w < 0.5 && CxBorderDist(d.model[3].xyz) > 0.0)));
        if (cxBorder)
        {
            vec3 cxBorderMul;
            float cxBorderSpec, cxBorderHaze;
            CxBorderTerms(vWorld, cxBorderMul, cxBorderSpec, cxBorderHaze);
            albedo *= cxBorderMul;
        }
    }
    if (d.ext2.w > 0.0)
    {
        float rev = 1.0 - d.ext2.w;
        albedo *= rev * rev;
    }
    albedo *= kh;

    float w = CxOitWeight(a, z, dz);
    float wa = a * w;
    oReveal = a;
    oFolAlbedo = vec4(albedo * wa, wa);
    oFolNormal = vec4(N * wa, (vDepth * CX_OIT_FOL_DEPTH_SCALE) * wa);
}
