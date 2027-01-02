/// Is this fragment outside a split part's solid interior? Coverage times the part's own opacity, so a ghost has none.
bool CxSolidCut(float coverage, float alpha)
{
    return uSolid != 0 && coverage * alpha < CX_SOLID_ALPHA;
}

// The coverage discards: the cutout's, an OIT fragment's at zero coverage, a split part's interior (uSolid).
// One test, so main's early ask of a plain diffuse can never discard a texel the full one keeps.
bool CxCoverCut(float coverage, float alpha)
{
    float s = coverage * alpha;
    return uAlphaCut >= 0.0 && coverage <= uAlphaCut
        || uOit != 0 && s <= 0.0
        || CxSolidCut(coverage, alpha);
}

/// The colour map at a pixel: two samples a quarter pixel either side on the diagonal, each with a footprint half the
/// area, so grain finer than a pixel stays steady as the camera moves without softening what one sample resolves.
vec4 CxColourTap(vec2 uv, vec2 dx, vec2 dy)
{
#ifdef CX_DEFERRED
    return textureGrad(uTex, uv, dx, dy);
#else
    vec2 off = 0.25 * (dx + dy);
    return 0.5 * (textureGrad(uTex, uv + off, 0.7071 * dx, 0.7071 * dy) + textureGrad(uTex, uv - off, 0.7071 * dx, 0.7071 * dy));
#endif
}

/// The material's AO map at `uv`, white when it declares none. `occl` takes its R unless `off` is 1 (/ao map 0);
/// the returned texel stays whole, since a CxOrm map's G and B are roughness and metalness.
vec3 CxMapOrm(int slots, vec2 uv, vec2 dx, vec2 dy, float off, inout float occl)
{
    vec3 orm = (slots & CX_SLOT_AO) != 0 ? textureGrad(uAoTex, uv, dx, dy).rgb : vec3(1.0);
    occl *= mix(orm.r, 1.0, off);
    return orm;
}

/// inc_displacement.shd's DisplaceTextureCoords: the height map's relief marched along the view ray in tangent
/// space, the step count by view angle, distance and screen height. `om` is the material's DisplacementOffset and
/// DisplacementMultiplier (0 = the stock 1), which shift the march's start and scale its reach and its steps.
/// Explicit gradients: the count differs per fragment, so implicit ones would be undefined in the loop.
/// One departure from stock: the relief fades out below 4 steps, where each step turns height-map grain into shimmer.
vec2 CxDisplace(vec2 uv, mat3 tsb, vec3 V, float depth, float screenH, vec2 du1, vec2 du2, vec2 om, float cap)
{
    float mul = om.y != 0.0 ? om.y : 1.0;
    float m = 1.0 - 0.5 * dot(V, tsb[2]);
    m *= m / (max(depth, 1e-4) * 0.125);
    float steps = cap * mul * clamp(m * screenH / 1080.0, 0.0, 1.0);
    float it = floor(steps + 0.5);
    if (it < 1.0) return uv;
    vec2 start = uv;
    vec3 v = transpose(tsb) * V;
    float zh = 0.5 * v.z + 0.5;
    vec2 disp = v.xy * 0.05 * ((1.0 - v.z) / max(zh * zh, 1e-4) + 1.0);
    uv += om.x * disp;
    disp *= mul;
    float seg = 1.0 / it;
    float cur = clamp((1.0 - textureGrad(uHeightTex, uv, du1, du2).r) * seg, 0.0, 1.0);
    for (int i = int(it); i > 1; i--)
    {
        float dd = 1.0 - textureGrad(uHeightTex, uv - disp * cur, du1, du2).r - cur;
        if (dd < 0.0) { dd /= max(cur, 1e-4); seg *= 0.5; }
        else dd /= max(1.0 - cur, 1e-4);
        cur = clamp(cur + dd * seg, 0.0, 1.0);
    }
    return mix(start, uv - disp * cur, smoothstep(0.5, 4.0, steps));
}

#ifdef CX_DECAL_WRITE
// the layer's writer draws no views, so every lit input only a view reads folds out of it
#define uViz 0
#elif !defined(CX_GLOW_WRITE) && !defined(CX_OIT_FOLIAGE)
/// CX-273: the decal layer's reader -- any surface the nearest decal lies on (the prepassed ground, or a cutout or wash
/// interior drawn over it) takes the decals' albedo over its own, before anything is lit, so they shade as one.
/// `own` is d.emi.w: 1 on a tileset's own surface, the only kind a dipping or slope-bridging decal folds into.
/// Returns how much of the albedo the decals took.
float CxDecalFold(inout vec3 albedo, float own)
{
    if (uDecal != 1 && uDecal != 4 && uDecal != 6) return 0.0;
    ivec2 dp = ivec2(gl_FragCoord.xy);
    vec4 dl = imageLoad(uDecalLayer, dp);
    bool tileSurf = own > 0.5;
    if (!(dl.a < 1.0 && CxDecalOn(gl_FragCoord.z, imageLoad(uDecalSurf, dp).g, tileSurf ? CX_DECAL_DIP : CX_DECAL_TOL, tileSurf ? CX_DECAL_TILE_M : CX_DECAL_TOL_M)))
        return 0.0;
    albedo = albedo * dl.a + dl.rgb;
    return 1.0 - dl.a;
}
#ifdef CX_CONTENT_PROGRAM
/// CX-273: where a content pair's own body drew the folded decals, their normal and material go over the surface's
/// too: that sheet had relief and gloss of its own, and hides those of the grass below it. `base` is the folded
/// albedo as CxSpecColor takes it. Hosted ground alone: in the stock program it costs every G-buffer pixel of every
/// area (0.1 ms at 2544x1371 on an RTX 3070), so stock ground keeps its own relief under any decal.
void CxDecalMaterial(inout vec3 N, inout vec3 pbr, vec3 base)
{
    ivec2 dp = ivec2(gl_FragCoord.xy);
    vec4 n = imageLoad(uDecalNrm, dp);
    if (n.a >= 1.0) return;
    vec3 m = imageLoad(uDecalPbr, dp).rgb, s = N * n.a + n.rgb;
    N = s * inversesqrt(max(dot(s, s), 1e-12));
    SpecularColor = mix(CxSpecColor(vec4(0.0), base, m.z / (1.0 - n.a), 0), SpecularColor, n.a);
    pbr = pbr * n.a + m;
}
#endif
#endif

void main()
{
    // every /alloy viz view returns ahead of CxOitOut, and an output left unwritten is garbage on Vulkan
    oReveal = 1.0;
#ifdef CX_GLASS
    fragReact = 0.0;
#endif
#if defined(CX_CONTENT_FRAGDEPTH) && !defined(CX_DEFERRED)
    // GLSL 4.60 §7.1.5: any stage that statically writes gl_FragDepth must write it on every non-discard path
    gl_FragDepth = gl_FragCoord.z;
#endif
#ifdef CX_GLOW_WRITE
    CxGlowMain();
#elif defined(CX_OIT_FOLIAGE)
    CxOitFolMain();
#else
    if (uCapture == 2 && vWorld.z < uMirrorZ) discard;
    // inc_standard.shd:182-183: a back face's frame, march and lighting all take the flipped normal
    vec3 N = CxFaceNormal(vNrm, gl_FrontFacing);
    vec3 Ng = N;
    // /alloy viz: attribute a dim frame to a TERM instead of guessing from the composite.
    // 1 = point-light diffuse alone (torch bright here but the frame dark => the torch is fine and
    //     something else lost intensity); 2 = cluster occupancy, green empty -> red full (a black
    //     froxel where the torch stands means the binning, not the light, is at fault).
    // 4 = coverage: every Alloy draw flat, so what STAYS textured is what the engine still draws.
    //     Cyan lit / magenta fullbright, so the two Alloy variants are told apart too.
    if (uViz == 4) { frag = vec4(0.0, 1.0, 1.0, 1.0); return; }
    // 5 = the LOCAL cube term alone: white lit, black occluded, flat white where no cube-bearing
    //     light reaches. A pillar that casts nothing here is not writing depth; one that is black
    //     here but bright in the composite is being washed out by a second light.
    if (uViz == 5) { frag = vec4(vec3(CxLocalShadowViz(vWorld, N, vDepth)), 1.0); return; }
    // CX-188: the one viz here that calls the walk, and the twin is never bound under /alloy viz -- left in,
    // it would keep CxClusteredLightLm's registers alive in exactly the program built to be rid of them.
#ifndef CX_DEFERRED
    if (uViz == 1) { frag = vec4(CxClusteredDiffuse(vWorld, N, vDepth), 1.0); return; }
#endif
    if (uViz == 2)
    {
        float n = float(CxClusterN(CxCluster(vDepth))) / float(CX_CLUSTER_CAP);
        frag = vec4(n, 1.0 - n, 0.0, 1.0);
        return;
    }
    // Every explicit derivative BEFORE the first discard: a killed lane leaves its quad neighbours' dFdx
    // undefined, and the anchor and keyhole discards below are per-fragment.
    float aoSlope = fwidth(gl_FragCoord.z);
    float aaKernel = CxSpecAAKernel(CxFaceNormal(vNrm, true));
    vec3 dp1 = dFdx(vWorld), dp2 = dFdy(vWorld);
    cxShadowNg = CxPlaneNormal(cross(dp1, dp2), Ng);
    vec2 du1 = dFdx(vUV), du2 = dFdy(vUV);
    CxDraw d = uDraw[vDraw];
    int feat = int(d.feat.x);
    // #330: the keyhole verdict FIRST. It used to sit at the very end, so every fragment inside the
    // aperture paid the whole lit stage -- the cluster loop and the cube taps -- and then discarded;
    // under a keyhole through stacked roofs that was every layer at every pixel of the hole. The
    // probe capture never dissolves (a hole baked into the cube is permanent in every reflection),
    // and nor does a content pair's shadow caster, which bakes from the light, not the camera.
#ifdef CX_CAST
    float kh = 1.0;
#else
    float kh = uCapture != 0 ? 1.0 : CxKeyhole(d.rot.z, vWorld, vDepth);
#endif
    if (kh < 0.0) discard;
    // CX-273: a decal fragment the layer already folded into the surface under it draws nothing here
    if (uDecal == 2 && CxDecalOn(imageLoad(uDecalSurf, ivec2(gl_FragCoord.xy)).r, vDepth, CX_DECAL_DIP, d.emi.w > 0.5 ? CX_DECAL_TILE_M : CX_DECAL_TOL_M)) discard;
    int slots = int(d.pbr.w);
#ifdef CX_CONTENT_SLOT_MASK
    // A content fragment stage only uses texture1..5 as stock PBR maps when it #defines the matching *_MAP 1;
    // otherwise those units carry custom data (PLT masks, palettes) and must not drive Alloy's map taps.
    slots &= CX_CONTENT_SLOT_MASK;
#endif
    cxFragNormal = (slots & CX_SLOT_NORMAL) != 0;
    cxTransl = 1.0 - clamp(d.rot.w, 0.0, 1.0);
    // 22 = normal-map coverage: magenta where the material's map REACHED the shader, grey where it
    // did not. The one thing viz 7 cannot say, because a mesh normal and a mapped one paint the same
    // way there -- and a map that dropped out at the per-slot re-fetch looks exactly like content
    // that never declared one.
    if (uViz == 22) { frag = vec4((slots & CX_SLOT_NORMAL) != 0 ? vec3(1.0, 0.0, 1.0) : vec3(0.25), 1.0); return; }
    // A pass that discards on coverage asks it of a plain diffuse (no env, no PLT) here,
    // ahead of the maps, SSAO and the sun's taps. Uniform-gated: opaque skips it.
    // CX-303: a content stage's program samples but does not cut -- its setup stand-in makes the stock stage's own cut (cx_constd_f).
    // Every later test reuses this alpha, the one the depth prepass tested: a sample taken after the discard picks its
    // mip from undefined quad derivatives, the colour taps read a finer footprint off the pixel's centre, and either
    // drops edge texels the prepass kept, which leaves the clear colour in their holes.
    float earlyA = -1.0;
    vec4 earlyTex = vec4(-1.0);
    if ((uAlphaCut >= 0.0 || uOit != 0 || uSolid != 0) && (slots & CX_SLOT_ENV) == 0 && !CxPltOn(vDraw))
    {
#if defined(CX_BLENDED_LIT) || defined(CX_DEFERRED)
        earlyTex = texture(uTex, vUV, uLodBias);
        earlyA = CxLodAlpha(earlyTex.a);
#if !defined(CX_CONTENT_OWN_ALPHA) && !defined(CX_CONTENT_ENVMAP)
        if (CxCoverCut(earlyA, d.rot.w)) discard;
#endif
#else
        earlyA = CxLodAlpha(texture(uTex, vUV, uLodBias).a);
#if !defined(CX_CONTENT_OWN_ALPHA) && !defined(CX_CONTENT_ENVMAP)
        if (CxCoverCut(earlyA, d.rot.w)) discard;
#endif
#endif
    }
    float cxOitDz = -1.0;
#if defined(CX_BLENDED_LIT) && !defined(CX_CONTENT_PROGRAM)
    // A layer lying past 0.55 behind the front blended surface (uOitDepth) takes under 0.14% of CxOitOut's weight,
    // so its lit colour cannot show: it hands over its revealage at the alpha the tail would write, and nothing else.
    // Env-mapped draws (non-PLT) always have coverage 1.0 (alpha is reflectivity), so they qualify without a diffuse tap.
    if (uOit != 0 && uViz == 0)
    {
        float buriedA = earlyA >= 0.0 ? earlyA : ((slots & CX_SLOT_ENV) != 0 && !CxPltOn(vDraw) ? 1.0 : -1.0);
        if (buriedA >= 0.0)
        {
            float fd = texelFetch(uOitDepth, ivec2(gl_FragCoord.xy), 0).r;
            cxOitDz = fd > gl_FragCoord.z && fd > 1e-6 ? (1.0 - gl_FragCoord.z / fd) / max(gl_FragCoord.w, 1e-5) : 0.0;
            if (cxOitDz > CX_OIT_BURIED) { frag = vec4(0.0); oReveal = clamp(buriedA * d.rot.w, 0.0, 1.0); return; }
        }
    }
#endif
    vec2 uv = vUV;
    // A displaced coordinate's derivatives jump with the relief, so every material tap takes the surface's footprint
    vec2 tapDx = du1 * exp2(uLodBias), tapDy = du2 * exp2(uLodBias);
    vec3 V = normalize(uEyePos - vWorld);
    float surfAo = 1.0;   // the height map's own occlusion alone (stock's fAmbientOcclusionModifier)
    float surfH = 0.5;    // the material's own height sample, shared with the weather splice
    vec2 sunk = vec2(0.0); // how far the height map moved the texel seen here from the one that lies here
    float screenAo = 1.0; // the screen-space term alone: the one share of occl the direct terms take
    // #379: the screen-space term, a lighting input like the map (ADR 0061)
    // ...and only where the visibility at this pixel was computed from THIS surface. The buffer comes
    // from the depth prepass, so a fragment the prepass never drew -- a blended door, anything the
    // sweep skipped, anything drawn over a hole -- would otherwise wear the occlusion of whatever
    // stands behind it. #119 makes the two passes agree on gl_Position character-for-character, so
    // for a prepassed fragment this equality is exact and the epsilon is only for the depth encode. A coarse
    // fragment's z sits at its area's centre, half a pixel off the texel it fetches: half its own slope covers that.
    float aoDepth = uSsaoOn > 0 ? texelFetch(uSceneDepth, ivec2(gl_FragCoord.xy), 0).r : 0.0;
    float aoDz = abs(aoDepth - gl_FragCoord.z);
    bool aoMine = uSsaoOn > 0 && aoDz < CX_AO_DEPTH_EPS + 0.5 * aoSlope;
    if (aoMine) screenAo = mix(1.0, CxSsaoAt(ivec2(gl_FragCoord.xy), aoDepth, aoSlope), uAlphaCut >= 0.0 ? uAoCutout : 1.0);
    float occl = screenAo;
#ifdef CX_BLENDED_LIT
    if ((slots & CX_SLOT_NORMAL) != 0)
#else
    if ((slots & CX_SLOT_NORMAL) != 0 || ((slots & CX_SLOT_HEIGHT) != 0 && vDepth < 64.0))
#endif
    {
        // CX-221: the frame the MESH supplied, from the arena's packed tangent word, or -- for a mesh
        // whose word is zero, which is how "no tangent pool" arrives -- a cotangent frame from
        // screen-space derivatives (Mikkelsen). The supplied one is per VERTEX and interpolated, so a
        // curved surface's highlight stops stepping per triangle; the derivative one needs no stream and
        // gets mirrored UVs right for free.
        vec3 T, B;
        float inv;
        CxSurfaceFrame(N, vTan, dp1, dp2, du1, du2, T, B, inv);
#ifndef CX_BLENDED_LIT
        if ((slots & CX_SLOT_HEIGHT) != 0 && vDepth < 64.0)
        {
            // inc_standard.shd:213-217: the displaced UV is what every later tap of the material reads;
            // the pass's own viewport height (uTile is the viewport over the grid), not a sampler only SSAO binds
#ifndef CX_CON_HAS_DisplaceTextureCoords
            // Far material LOD: fade POM smoothly out across 32..45 m and skip the ray march completely past 45 m.
            if (vDepth < 45.0)
            {
                // the gradients carry the bias a textureGrad tap cannot take
                float lodScale = pow(2.0, uLodBias);
                vec2 dispUv = CxDisplace(uv, mat3(T * inv, B * inv, N), V, vDepth, uTile.w * float(uGrid.y), du1 * lodScale, du2 * lodScale,
                                         vec2(d.amb.w, d.dif.w), CxDisplaceCap(uShaderQuality));
                sunk = (dispUv - uv) * (1.0 - smoothstep(32.0, 45.0, vDepth));
                uv += sunk;
            }
#endif
            // inc_material.shd:307-311's SetupOcclusionFromTexture: the height against a blurrier tap of itself
            // IS the local self-occlusion, the blur shrinking with distance (OCCLUSION_VICINITT_RANGE 7.0
            // - log2 of the view depth), clamped to 0.9 and squared; faded out across 48..64 m.
            float far = max(0.0, CX_OCCL_VICINITY - log2(max(vDepth, 1e-4)));
            surfH = textureGrad(uHeightTex, uv, tapDx, tapDy).r;
            float o = textureGrad(uHeightTex, uv, tapDx * exp2(far), tapDy * exp2(far)).r - surfH;
            float a = 1.0 - clamp(o, 0.0, 0.9);
            surfAo = mix(a * a, 1.0, smoothstep(48.0, 64.0, vDepth));
            occl *= surfAo;
        }
#endif
        if ((slots & CX_SLOT_NORMAL) != 0)
        {
            vec3 nm = CxNormalSample(textureGrad(uNrmTex, uv, tapDx, tapDy).rg);
            // 23 = the TANGENT-SPACE normal as sampled, before the frame touches it. Flat lavender
            //      means the map carries no signal (or is not the map we think it is), which viz 7
            //      cannot tell apart from a frame throwing the perturbation away.
            if (uViz == 23) { frag = vec4(nm * 0.5 + 0.5, 1.0); return; }
            // Green is NOT inverted here, and that was measured, not assumed: a lit frame rendered
            // both ways against a vanilla frame of the same shot, correlated over the pixels the
            // choice actually moves, matches vanilla UNFLIPPED (+0.50 against +0.34, and the gap
            // widens the more the flip matters). Which is what the RE says too -- SetupTSB's
            // bitangent works out to +dP/dv, the same axis the frame below builds.
            N = CxMappedNormal(N, T, B, inv, nm);
        }
    }
    // inc_material.shd:312: the surface fade every light takes (cx_lightfrag), on any surface of an _nm stage, which
    // a tangent frame or a map marks -- SetupOcclusionBase's 1 / 0.1 where no height map says otherwise
    if (vTan.w != 0.0 || (slots & (CX_SLOT_NORMAL | CX_SLOT_HEIGHT)) != 0)
        cxSurfFade = vec4(Ng, CxSurfFadeFor(uShaderQuality, surfAo));
    // #146: outside the normal/height branch, at its displaced UV -- a material may declare an AO map and nothing
    // else, and the engine's screen-space SSAO (an FB effect, downstream of this pass entirely) does
    // not see the contact detail a baked map carries.
    // ADR 0026: ...and on a CxOrm material the same texel is glTF's packed occlusion/roughness/metallic,
    // R still the occlusion, so the one fetch serves both readings.
    vec3 orm = CxMapOrm(slots, uv, tapDx, tapDy, uAoMapOff, occl);
    float ormOn = (int(d.ext2.y) & 1) != 0 && (slots & CX_SLOT_AO) != 0 ? 1.0 : 0.0;
    // 7 = the SHADING NORMAL as colour, AFTER the normal map. Flat wedges with straight edges
    //     here are the mesh's own normals: no diffuse term, #143's wrap included, can hide a
    //     DISCONTINUITY in N, and nothing else tells that apart from a terminator crossing a facet.
    if (uViz == 7) { frag = vec4(N * 0.5 + 0.5, 1.0); return; }
    if (uViz == 38)
    {   // lights per pixel, from the froxel this fragment reads: black 0, blue 8, green 16, yellow 24, red 32+
        float t = clamp(float(CxClusterN(CxCluster(vDepth))) / 32.0, 0.0, 1.0);
        vec3 h = t < 0.25 ? mix(vec3(0.0), vec3(0.0, 0.0, 1.0), t * 4.0)
               : t < 0.5 ? mix(vec3(0.0, 0.0, 1.0), vec3(0.0, 1.0, 0.0), (t - 0.25) * 4.0)
               : t < 0.75 ? mix(vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 0.0), (t - 0.5) * 4.0)
               : mix(vec3(1.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), (t - 0.75) * 4.0);
        frag = vec4(h, 1.0); return;
    }
    // 35 = why this fragment has no screen-space AO. GREEN in the prepass depth and taking it;
    //      RED excluded as a cutout, BLUE by an out-of-prepass feature, YELLOW as a blended batch,
    //      MAGENTA as a keyhole batch the keyed depth sweep did not run for.
    //      Grey means the pass is not running at all.
    // 36 = the SCREEN-SPACE term alone, straight off SsaoPass, with neither the #146 map nor the
    //      height term in it. viz 8 cannot answer "does the AO buffer know this object is there",
    //      because a material that ships an AO map reads occluded in it either way.
    // 37 = whose occlusion is at this pixel. GREEN this surface's own (the prepass drew it here),
    //      RED another surface's -- the AO buffer holds geometry BEHIND this fragment, which is what
    //      "AO renders through doors" looks like from the inside. Grey where the pass is not running.
    if (uViz == 37)
    {
        frag = vec4(uSsaoOn <= 0 ? vec3(0.25) : aoMine ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0), 1.0);
        return;
    }
    if (uViz == 36)
    {
        frag = vec4(vec3(aoMine ? CxSsaoAt(ivec2(gl_FragCoord.xy), aoDepth, aoSlope) : 1.0), 1.0);
        return;
    }
    if (uViz == 35)
    {
        vec3 c = uSsaoOn > 0 ? vec3(0.0, 1.0, 0.0)
               : uSsaoOn == -1 ? vec3(1.0, 0.0, 0.0)
               : uSsaoOn == -2 ? vec3(0.0, 0.0, 1.0)
               : uSsaoOn == -3 ? vec3(1.0, 1.0, 0.0)
               : uSsaoOn == -4 ? vec3(1.0, 0.0, 1.0) : vec3(0.25);
        frag = vec4(c, 1.0); return;
    }
    float sunDot = dot(N, uAreaDir);
    float sunRaw = clamp(sunDot, 0.0, 1.0);
    float sunNdl = CxWrap(dot(N, uAreaDir), uWrapN);
#ifdef CX_DEFERRED_SUN
    float sunVis = 1.0;
#else
    // the widest sun-lit band, not sunNdl alone -- every term that multiplies sunVis (the wrap,
    // sunSss, snow scatter) must still sample the cascade, or a normal-mapped terminator band
    // (-uSss.x .. 0, where CxWrap already hit 0) short-circuits sunVis to 1 and glows through casters
    float sunGate = CxSunShadowGate(sunNdl, sunDot, uSss, uWeather.y > 0.0 ? uSnowLight.x : 0.0);
    float sunVis = (slots & CX_SLOT_NOSHADOW) != 0 ? 1.0 : CxSunShadow(vWorld, N, sunGate, sunRaw);
#endif
    if ((slots & CX_SLOT_NOSHADOW) != 0) cxRecvShadow = 0.0;
    // 3 = sun visibility alone: white lit, black shadowed. A frame that looks unshadowed reads here
    //     as "the cascades are empty" or "nothing selected a cascade", which the composite cannot say.
    if (uViz == 3) { frag = vec4(vec3(sunVis), 1.0); return; }
    // Material colours go in RAW: inc_lighting.shd uses materialFrontAmbient (512), materialFrontDiffuse
    // (524) and materialFrontEmissive (603) with no ApplyColorSpace. Only the TEXTURE is linearised
    // (inc_standard.shd:256). Linearising the material terms too double-darkened every non-white material.
    vec3 matAmbient = d.amb.rgb;
    vec3 matDiffuse = d.dif.rgb;
    // CX-52: a diffuse that streamed in over the white stand-in fades in rather than cutting: from the
    // stand-in through its blurred top mips to full detail. Alpha stays sharp -- a cutout's shape does not blur.
    float arrive = d.ext2.z > 0.0 ? clamp((uNow - d.ext2.z) / CX_ARRIVE_SECONDS, 0.0, 1.0) : 1.0;
    // CX-117: a PLT part's diffuse is RESOLVED from the pair texture and the master palette here, per
    // instance, rather than composited per creature. Asked ONCE per fragment: a resolve is up to eight texel
    // fetches, so the three diffuse reads below take one resolve between them where the sampler path takes
    // three samples.
    bool plt = CxPltOn(vDraw);
    float arriveBias = uLodBias + (1.0 - arrive) * (1.0 - arrive) * CX_ARRIVE_MIPS;
#ifdef CX_SNOW_SHEET
    vec4 texel = vec4(1.0);   // the near surface is no mesh's: it has no texture to read
#elif defined(CX_BLENDED_LIT) || defined(CX_DEFERRED)
    vec4 texel = plt ? CxPltResolve(uTex, uv, arriveBias, vDraw)
               : arrive < 1.0 ? textureGrad(uTex, uv, du1 * exp2(arriveBias), du2 * exp2(arriveBias))
               : earlyTex.a >= 0.0 && (slots & CX_SLOT_HEIGHT) == 0 ? earlyTex
               : textureGrad(uTex, uv, tapDx, tapDy);
#else
    vec4 texel = plt ? CxPltResolve(uTex, uv, arriveBias, vDraw)
               : arrive < 1.0 ? textureGrad(uTex, uv, du1 * exp2(arriveBias), du2 * exp2(arriveBias))
               : CxColourTap(uv, tapDx, tapDy);
#endif
    if (arrive < 1.0)
    {
        // A PLT's alpha comes out of the palette, not out of a mip of the pair texture, so the sharp-alpha
        // re-read the stand-in fade wants is already in `texel` -- one resolve, not two.
#ifndef CX_SNOW_SHEET
        if (!plt) texel.a = textureGrad(uTex, uv, tapDx, tapDy).a;
#endif
        texel.rgb = mix(vec3(1.0), texel.rgb, smoothstep(0.0, 0.35, arrive));
    }
    if (earlyA >= 0.0) texel.a = earlyA;
    // CX-117 PLT forensics: 47 = the resolve forced to level 0 (mips out of the picture), 48 = the pair texel
    // itself (R intensity, G layer x 25), 49 = this texel's master-palette row over 1792, 50 = the PLT flag.
    // Not 40..46: those are the vis-ID, SSR and lightmap views, and this early return hid them.
    if (uViz == 47) { frag = vec4(plt ? CxPltBilinear(uTex, uv, 0, vDraw, CxPltClamps(vDraw)).rgb : vec3(0.0), 1.0); return; }
    if (uViz == 48) { vec2 rg = texture(uTex, uv).rg; frag = vec4(rg.r, rg.g * 25.5, 0.0, 1.0); return; }
    if (uViz == 49)
    {
        float row = plt ? float(CxPltRow(vDraw, min(int(texture(uTex, uv).g * 255.0 + 0.5), 9))) / 1792.0 : 0.0;
        frag = vec4(vec3(row), 1.0); return;
    }
    if (uViz == 50) { frag = vec4(plt ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0), 1.0); return; }
    // #294: what the diffuse alpha MEANS here, asked once and spent once. On an env-mapped material
    // it is REFLECTIVITY, not coverage -- it becomes envLevel four lines down -- and the engine is
    // explicit about not spending it twice: inc_standard.shd:290 multiplies only `.rgb` through on
    // the ENVIRONMENT_MAP branch where :294 multiplies all four components on the other, and its
    // AlphaDiscard (:176) tests the MATERIAL alpha there, never the texel's. Alloy spent it as
    // reflectivity AND again as opacity, so the more reflective a surface was authored the more
    // invisible it drew -- the #294 crystal reads bright and solid in vanilla and as a ghost here.
    // CasterPass already knew this and lowered its own env threshold for the same reason; the
    // colour path's turn.
    bool alphaIsEnv = (slots & CX_SLOT_ENV) != 0;
    vec4 cxPaneTexel = texel;   // as stored: what CxPaneMask measures
#ifdef CX_CONTENT_ENVMAP
    // a content stage's own ENVIRONMENT_MAP 1 is the define stock reads, whatever the material says
    alphaIsEnv = alphaIsEnv || feat >= CX_FEAT_CONTENT0;
#endif
    // the early alpha already carries a leaf-card level's gain; a PLT's, read here for the first time, takes it now
    float coverage = alphaIsEnv ? 1.0 : earlyA >= 0.0 ? texel.a : CxLodAlpha(texel.a);
#ifdef CX_GLASS
    // glass mirrors by its index, not by an env map: the alpha that said how much is still how much of the pane the
    // texture's colour covers, but a texel that was all mirror is clear glass, never a hole
    if (alphaIsEnv) coverage = max(texel.a, CX_GLASS_HOLE);
    // Off the pane the surface is the stock one: its env map mirrors by its alpha again, and an alpha that cuts still cuts,
    // so a window painted on a see-through square keeps its outline. An alpha that tells the pane from its frame is spent on
    // that, and says nothing of how much of the pane is painted.
    CxGlassLook look = CxGlassLookOf(d.spc);
    float pane = CxPaneOf(look.word, cxPaneTexel, slots, uv, tapDx, tapDy);
    if ((look.word & CX_PANE_MODES) == CX_PANE_ALPHA) coverage = 1.0;
    else if (alphaIsEnv) coverage = mix(1.0, coverage, pane);
    alphaIsEnv = alphaIsEnv && pane < 1.0;
#endif
    // #126: the cutout, on the FINAL diffuse alpha and ahead of every other branch -- a discarded
    // fragment must cost neither the material synthesis nor a probe sample, and the probe capture
    // has to punch the same holes the screen does or the cube reflects solid foliage.
#ifndef CX_CONTENT_OWN_ALPHA
    if (CxCoverCut(coverage, d.rot.w)) discard;
#endif
    // #121: the diffuse ALPHA is the reflectivity mask on env-mapped content (inc_standard.shd:248,
    // fEnvMapLevel = 1 - alpha). A diffuse with no alpha channel reads 1.0, i.e. level 0 -- which is
    // why this costs nothing on the parts that are not env-mapped.
    float envLevel = alphaIsEnv ? 1.0 - texel.a : 0.0;
#ifdef CX_GLASS
    envLevel *= 1.0 - pane;
#endif
    texel.rgb = mix(texel.rgb, CX_ENV_GREY, envLevel);
    vec3 albedo = CxLinear(texel.rgb);
#ifdef CX_SNOW_SHEET
    // snow all through: where the weather's own cover thins, the same snow is under it
    albedo = CxSnowTint(uWeatherLook.y, 0.5, 0.0);
#endif
#if !defined(CX_DECAL_WRITE) && !defined(CX_CONTENT_PROGRAM)
    float cxDecalCover = CxDecalFold(albedo, d.emi.w);
    // 53 = the decal layer: how much of this surface's albedo the folded decals took, black where none did
    if (uViz == 53) { frag = vec4(vec3(cxDecalCover), 1.0); return; }
#endif
    // #122: the maps are sampled here and the synthesis itself is a pure function -- it has to fold
    // to a constant off-device (check-shaders.py) for the declared-beats-synthesised rule to be
    // checkable at all. A slot with nothing bound is not sampled, exactly as before.
    float specTexel = (slots & CX_SLOT_SPEC) != 0 ? textureGrad(uSpecTex, uv, tapDx, tapDy).r : 0.0;
    float roughTexel = (slots & CX_SLOT_ROUGH) != 0 ? textureGrad(uRoughTex, uv, tapDx, tapDy).r : 0.0;
    vec3 pbr = CxSynthPbr(d.pbr.xyz, slots, envLevel, specTexel, roughTexel);
    // #350/CX-303: a content pair's fragment half, AFTER synthesis -- the point its stock body runs, with
    // SetupStandardShaderInputs's outputs in the engine's own names. The material globals are filled first
    // because a body may READ them before it writes them (`min(MATERIAL_ROUGHNESS_VALUE, WET_ROUGHNESS)` is a
    // comparison); the specular colour is synthesised from the PRE-body albedo because SetupSpecularity runs
    // before the body in stock.
    CxHostTexel = vec4(albedo, coverage);
    CxHostUV = uv;
    CxHostDu = vec4(du1, du2);
    FragmentColor = vec4(1.0);      // stock main's own opener, for a body that skips it
    vFragmentNormal = N;
    vSurfaceNormal = normalize(vNrm);
    vViewToSurface_n = normalize(vWorld - uEyePos);
    fSpecularity = pbr.x; fRoughness = pbr.y; fMetallicness = pbr.z;
#ifdef CX_GLASS
    SpecularColor = CxSpecColor(vec4(0.0), albedo * matDiffuse, pbr.z, slots);   // the record's own carries the pane's look
#else
    SpecularColor = CxSpecColor(d.spc, albedo * matDiffuse, pbr.z, slots);
#endif
    // ADR 0026: a material that declares the glTF vocabulary is shaded by it under the modern model -- the
    // stock parameters above are its vanilla view, these its Alloy one. Ahead of the hosted body, which
    // edits the result in the engine's units like any other material's.
#ifdef CX_GLASS
    // glass has one model, whichever light.brdf picks: its reflectance is its index's; the frame around a pane has its own
    bool framePhys = uMaterial.x > 0.5 && ormOn > 0.5;
    bool physical = pane >= 0.5 || framePhys;
    if (pane < 1.0)
    {
        vec3 frameSpec = SpecularColor, paneSpec;
        vec3 frame = framePhys ? CxPhysicalPbr(vec4(-1.0), ormOn, orm, pbr, albedo * matDiffuse, frameSpec) : pbr;
        pbr = CxGlassPbr(d.ext0, d.pbr.y, (slots & CX_SLOT_ROUGH) != 0, ormOn, orm, pbr, albedo * matDiffuse, paneSpec);
        pbr = CxGlassFrame(pane, frame, frameSpec, pbr, paneSpec);
        fSpecularity = pbr.x; fRoughness = pbr.y; fMetallicness = pbr.z;
        SpecularColor = paneSpec;
    }
    else
#else
    bool physical = uMaterial.x > 0.5 && CxPhysical(d.ext0, ormOn);
#endif
    if (physical)
    {
        vec3 sc;
#ifdef CX_GLASS
        pbr = CxGlassPbr(d.ext0, d.pbr.y, (slots & CX_SLOT_ROUGH) != 0, ormOn, orm, pbr, albedo * matDiffuse, sc);
#else
        pbr = CxPhysicalPbr(d.ext0, ormOn, orm, pbr, albedo * matDiffuse, sc);
#endif
        fSpecularity = pbr.x; fRoughness = pbr.y; fMetallicness = pbr.z;
        SpecularColor = sc;
    }
    CxHostMat = vec4(specTexel, roughTexel, envLevel, physical ? 1.0 : 0.0);
#ifdef CX_CONTENT_AO
    CxHostAo = orm.r;
#endif
    // the layers a hosted stage may set (cx_content_f) start as its material has them
#if defined(CX_CONTENT_SHEEN) && !defined(CX_GLASS)
    // a material marked as skin or strands has none, and its numbers where the others have theirs
    cxSheenColor = d.ext1.w > 1.0 ? vec3(0.0) : d.ext1.rgb;
    cxSheenRoughness = d.ext1.w > 1.0 || d.ext1.w < 0.0 ? CX_SHEEN_ROUGH_DEFAULT : d.ext1.w;
    vec4 sheenWas = vec4(cxSheenColor, cxSheenRoughness);
#endif
#if defined(CX_CONTENT_STRAND) && !defined(CX_GLASS)
    if (CxGbMark(d.ext1) == CX_GB_LAYER_STRAND)
    {
        cxStrandStrength = d.ext1.x; cxStrandRoughness = d.ext1.y; cxStrandAngle = d.ext1.z * 360.0; cxStrandSecond = d.ext1.w - 3.0;
    }
#endif
#if defined(CX_CONTENT_SKIN) && !defined(CX_GLASS)
    bool skinWas = CxGbMark(d.ext1) == CX_GB_LAYER_SKIN;
    cxSkin = skinWas ? d.ext1.x : 0.0; cxSkinSoftness = skinWas ? d.ext1.y : 0.5; cxThinness = skinWas ? d.ext1.z : 0.0;
#endif
#if defined(CX_CONTENT_COAT) && !defined(CX_GLASS)
    cxClearcoat = CxPaneCoat(d.ext0.z, cxPaneTexel, slots, uv, tapDx, tapDy);
    cxClearcoatRoughness = d.ext0.w >= 0.0 ? d.ext0.w : CX_COAT_ROUGH_DEFAULT;
#endif
#if defined(CX_CONTENT_UNLIT_POST) && defined(CX_DEFERRED)
    vec4 cxUnlitPost = vec4(0.0);
    bool cxHasUnlitPost = false;
#endif
    // 30 = the hosted body BYPASSED: the plain lit path for every hosted material, the A/B for
    //      "the look is wrong" vs "the handoff is wrong".
    if (uViz != 30 && CxHostSurface(feat))
    {
        albedo = FragmentColor.rgb;
        float hL2 = dot(vFragmentNormal, vFragmentNormal);
        if (hL2 > 1e-12) N = vFragmentNormal * inversesqrt(hL2);
        pbr = vec3(fSpecularity, fRoughness, fMetallicness);
#ifdef CX_CONTENT_AO
        // ADR 0061: ambient-only map/shader AO term; screenAo and direct light stay separate, /ao map 0 turns it off
        float aoVal = clamp(cxAo, 0.0, 1.0);
        orm.r = aoVal;
        occl = screenAo * surfAo * mix(aoVal, 1.0, uAoMapOff);
#endif
#ifdef CX_CONTENT_PROGRAM
        // the reflectivity is the stage's to set, as its colour is: the legacy reflection follows what it left
        envLevel = fEnvMapLevel;
        // CX-303: a content stage's alpha IS its coverage -- a stage that cuts on another map hands that map back --
        // and it made its own cut; what is left is the OIT pass's zero-coverage drop
        coverage = FragmentColor.a;
#ifdef CX_CONTENT_ALPHA_POST
        // this post body sets only the alpha and cuts: both are known before any light, as the depth twin's are
#if !defined(CX_DEFERRED) && !defined(CX_DECAL_WRITE)
        if (uSolid != 0)
#endif
            coverage = CxHostPost(FragmentColor).a;
#elif defined(CX_CONTENT_UNLIT_POST) && defined(CX_DEFERRED)
        // this post body replaces FragmentColor without reading the lit colour, so the deferred twin runs it
        // here for both its final radiance and its coverage, and clears the G-buffer so the light walk skips it
        cxUnlitPost = CxHostPost(FragmentColor);
        cxHasUnlitPost = true;
        coverage = cxUnlitPost.a;
#endif
        if (CxSolidCut(coverage, d.rot.w)) discard;
        if (uOit != 0 && coverage * d.rot.w <= 0.0) discard;
#endif
    }
#ifdef CX_DECAL_WRITE
    // CX-273: the layer's writer, after a content pair's own body: its colour and coverage are what the layer takes.
    // A fragment lying on the prepassed surface goes in at its coverage and is done -- the surface's own lit stage
    // shades it; any other is left to the blended pass.
    {
        float z = texelFetch(uSceneDepth, ivec2(gl_FragCoord.xy), 0).r;
        float c = clamp(coverage * d.rot.w * kh, 0.0, 1.0);
        if (c <= 0.0 || !CxDecalOn(z, vDepth, CX_DECAL_DIP, d.emi.w > 0.5 ? CX_DECAL_TILE_M : CX_DECAL_TOL_M)) discard;
        frag = vec4(albedo * c, c);
        oDecalSurf = vec2(z, vDepth);
#ifdef CX_CONTENT_PROGRAM
        oDecalNrm = vec4(N * c, c);
        oDecalPbr = vec4(clamp(pbr, 0.0, 1.0) * c, c);
#else
        oDecalNrm = oDecalPbr = vec4(0.0);   // blends as nothing: a stock decal lies in the surface's own relief
#endif
        return;
    }
    const float cxDecalCover = 0.0;   // the lit code below is dead here, and still has to compile
#elif defined(CX_CONTENT_PROGRAM)
    // a hosted surface folds the decals over what its body made: the ground's snow or moss is not the road's
    float cxDecalCover = CxDecalFold(albedo, d.emi.w);
    if (uViz == 53) { frag = vec4(vec3(cxDecalCover), 1.0); return; }
    if ((uDecal == 4 || uDecal == 6) && cxDecalCover > 0.0) CxDecalMaterial(N, pbr, albedo * matDiffuse);
#endif
#ifdef CX_DEPTH_ONLY
    // CX-303: a content pair's depth and caster twins stop here, with every discard the colour pass makes made --
    // the stage's own, the stand-in's stock cut, the keyhole -- and nothing lit. A post body cuts too, on the
    // surface colour standing in for the lit one it reads in the colour pass: its alpha, the coverage, is the same.
#ifdef CX_CONTENT_POST
    coverage = CxHostPost(FragmentColor).a;
#endif
#ifdef CX_CAST
    float castA = coverage * CxCastAlpha(d.rot);
    if (uCastDither > 0)
    {
        if (castA <= 0.0 || CxCastHash(uvec2(gl_FragCoord.xy) / uCastDither) > castA) discard;
    }
    else if (uAlphaCut >= 0.0 && castA <= uAlphaCut) discard;
#endif
#ifdef CX_CONTENT_FRAGDEPTH
    if (cxContentFragDepth >= 0.0)
#ifdef CX_CAST
        gl_FragDepth = clamp(cxContentFragDepth, 0.0, 1.0);
#else
        gl_FragDepth = clamp(1.0 - cxContentFragDepth, 0.0, 1.0);
#endif
#endif
#ifndef CX_CAST
    oVisId = CxVisId(vDraw, gl_PrimitiveID);
#endif
#ifndef CX_CAST
    float hlCover = uHlColor.a > 0.0 ? clamp(coverage * d.rot.w, 0.0, 1.0) : 1.0;
    frag = vec4(uHlColor.rgb * hlCover, hlCover);
#endif
    return;
#endif
    cxModern = physical ? 1.0 : 0.0;
    if (!physical && (uMaterial.w > 0.5 || CxBareMaterial(d.pbr.xyz, slots))) cxFresnel = 0.0;
    // 31/32/33 = the surface this fragment shades with -- albedo, shading normal,
    // (spec, rough, metal) -- against 7 (the normal before any body). Emitted AFTER the branch so
    // they describe EVERY material: inside it they answered only on a hosted one and read as
    // identical to viz 0 everywhere else, which is a viz that cannot be trusted to say "no
    // difference".
    if (uViz == 31) { frag = vec4(albedo, 1.0); return; }
    if (uViz == 32) { frag = vec4(N * 0.5 + 0.5, 1.0); return; }
    if (uViz == 33) { frag = vec4(pbr, 1.0); return; }
    float spec = pbr.x, rough = pbr.y, metal = pbr.z;
    // Area border treatment (alloy.borderfade): border tiles (CX_SLOT_BORDER) plus placeables placed past the
    // playable boundary (d.emi.w >= 0 excludes creatures & VFX). Vanilla mode tests placement origin so playable
    // overhanging canopies aren't hard-sliced; smooth mode evaluates continuous world distance across the edge.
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

