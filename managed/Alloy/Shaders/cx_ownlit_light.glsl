    vec3 base = albedo * matDiffuse;
    vec3 specColor = SpecularColor;
    vec3 F0 = specColor * spec;
    cxFresnel = max(cxFresnel, wxWet * (1.0 - wxPoro));   // rain on a bare SEALED surface is authored wet: the grazing sheen; porous ground drinks it
    // ADR 0026: the loop's per-fragment material state. Under light.brdf 0 this is the engine's split
    // exactly -- the view-side normalisation and the specular colour, applied per light instead of once
    // over the sum, which is the same product. Under 1 it adds multiple scattering and the two layers.
    float NoV = max(dot(N, V), 0.0);
    // at 0 the lobe is inf x 0 (Smith k 0, CxSpecBase 0): NaN over every flat triangle, where aaKernel is 0 too
    rough = max(rough, CX_ALPHA_MIN);
    // after normal mapping, hosted surface overrides and weather ripples, so high-frequency shading normals
    // widen both base and coat roughness alongside geometric curvature (cx_ownlit_synth's pre-discard aaKernel)
    if (uMaterial.z > 0.5)
    {
        aaKernel = max(aaKernel, CxSpecAAKernel(N));
        rough = sqrt(min(rough * rough + aaKernel, 1.0));
    }
#ifdef CX_STRANDS_LIT
    // hair or thread: bands across the strands take the round highlight's place by this much (cx_strand)
    CxGbStrand strand = CxGbStrand(vec3(0.0), 0.0, 1.0, 0.0);
#ifdef CX_CONTENT_STRAND
    vec4 hair = vec4(cxStrandStrength, cxStrandRoughness, cxStrandAngle / 360.0, cxStrandSecond);
#else
    vec4 hair = CxGbMark(d.ext1) == CX_GB_LAYER_STRAND ? vec4(d.ext1.xyz, d.ext1.w - 3.0) : vec4(0.0);
#endif
    if (uMaterial.x > 0.5) strand.strength = CxGbStrandShare(hair.x, CX_GB_STRAND_SHARE);
    if (strand.strength > 0.0)
    {
        strand.dir = CxStrandAlong(N, CxFaceNormal(vNrm, true), vTan, dp1, dp2, du1, du2, hair.z * 6.2831853);
        if (strand.dir == vec3(0.0)) strand.strength = 0.0;   // a surface with no texture coordinates has no way for them to run
    }
    if (strand.strength > 0.0)
    {
        float sp = clamp(hair.y, CX_GB_STRAND_SMOOTH, 1.0);
        strand.rough = sp * sp;
        // a band is as thin as any highlight: it takes the same specular AA
        if (uMaterial.z > 0.5) strand.rough = sqrt(min(strand.rough * strand.rough + aaKernel, 1.0));
        strand.second = CxGbStrandShare(hair.w, CX_GB_STRAND_SECOND);
        if (strand.second > 0.0)
        {
            // a strand light goes through is no metal: its reflectance is one number, which leaves the G-buffer's colour
            // words to the second band
            spec = max(F0.r, max(F0.g, F0.b)); specColor = vec3(1.0); F0 = vec3(spec);
        }
        // strands smear what they mirror along their bands, so no lamp's mirror image is left in them (CxGlossy)
        rough = mix(rough, max(rough, uLightOcc.y), strand.strength);
    }
#endif
    cxCoat = 0.0; cxCoatRough = 0.0;
#ifdef CX_KIND_LIGHT
    // what the pixel is: its material's mark, or the stage's own word. One kind, a strand over skin over cloth
#ifdef CX_CONTENT_SKIN
    cxKindOwn = clamp(vec3(cxSkin, cxSkinSoftness, cxThinness), 0.0, 1.0);
#else
    cxKindOwn = CxGbMark(d.ext1) == CX_GB_LAYER_SKIN ? d.ext1.xyz : vec3(0.0);
#endif
    cxKind = strand.strength > 0.0 ? CX_GB_LAYER_STRAND : cxKindOwn.x > 0.0 ? CX_GB_LAYER_SKIN : CX_GB_LAYER_NONE;
    if (CxSkinOn()) cxLeak = 1.0 - cxKindOwn.x;
#endif
#ifdef CX_GLASS
    cxSheen = vec3(0.0); cxSheenRough = 0.0;   // glass has neither layer: their words of the record are its own
#elif defined(CX_CONTENT_SHEEN)
    vec4 ownSheen = clamp(vec4(cxSheenColor, cxSheenRoughness), 0.0, 1.0);
#ifdef CX_KIND_LIGHT
    if (cxKind != CX_GB_LAYER_NONE) ownSheen = vec4(0.0);
#endif
    CxSheenOf(ownSheen, cxSheen, cxSheenRough);
#elif defined(CX_CONTENT_SKIN) && defined(CX_KIND_LIGHT)
    CxSheenOf(cxKind != CX_GB_LAYER_NONE ? vec4(0.0) : d.ext1, cxSheen, cxSheenRough);
#else
    CxSheenOf(d.ext1, cxSheen, cxSheenRough);
#endif
#ifdef CX_STRANDS_LIT
    if (strand.strength > 0.0) { cxSheen = vec3(0.0); cxSheenRough = 0.0; }   // a pixel is one kind (cx_gbuf)
#endif
    vec3 msc = vec3(1.0);
    if (uMaterial.x > 0.5)
    {
        msc = CxMultiScatter(F0, NoV, sqrt(rough));
#ifndef CX_GLASS
#ifdef CX_CONTENT_COAT
        cxCoat = clamp(cxClearcoat, 0.0, 1.0);
        float cp = clamp(cxClearcoatRoughness, 0.0, 1.0);
#else
        cxCoat = CxPaneCoat(d.ext0.z, cxPaneTexel, slots, uv, tapDx, tapDy);
        float cp = d.ext0.w >= 0.0 ? d.ext0.w : CX_COAT_ROUGH_DEFAULT;
#endif
        if (cxCoat > 0.0) cxCoatRough = max(cp * cp, CX_ALPHA_MIN);
#endif
    }
    // R3: standing water is a clear coat on ANY material, the engine model included -- the one layer the
    // film is, over a damp base it does not rewrite. The thicker layer sets the roughness.
    if (wxFilm > 0.0)
    {
        if (wxFilm >= cxCoat) cxCoatRough = wxFilmRough;
        cxCoat = max(cxCoat, wxFilm);
    }
    // ...and the coat's lobe takes the same specular-AA kernel the base does (Kaplanyan & Hoffman 2016).
    // A film's alpha sits near the CX_ALPHA_MIN floor -- far narrower than a pixel of plaza -- and a lobe
    // that narrow on a normal field with any variance across the pixel does not draw a highlight, it draws
    // a thin bright curve that crawls as the camera moves.
    if (cxCoatRough > 0.0 && uMaterial.z > 0.5) cxCoatRough = sqrt(min(cxCoatRough * cxCoatRough + aaKernel, 1.0));
    // what the coat reflects never reaches the layer under it
    float coatT = CxCoatT(cxCoat, NoV);
    cxF0 = F0; cxSpec = spec;
    cxHasSpecLayer = cxCoat > 0.0 || cxSheenRough > 0.0;
    cxSpecScale = CxSpecScaleOf(uMaterial.x > 0.5 ? F0 : specColor, NoV, rough, cxCoat);
#ifdef CX_STRANDS_LIT
    if (strand.strength > 0.0)
    {
        CxStrandSet(strand.dir, strand.strength, strand.rough, clamp(base, 0.0, 1.0) * strand.second, NoV);
        cxHasSpecLayer = true;
    }
#endif
    // the diffuse share: the engine's 1 - fEnvironmentSpecularity (inc_lighting.shd:549, :603-609), the
    // specularity raised toward 1 by the view Fresnel and pulled back by sqrt(roughness); a physical metal has
    // none at all. The max() keeps a dielectric at 0.96 and still lets the wet splice's specularity take its share.
    float kd = physical ? (1.0 - metal) * (1.0 - max(spec * (1.0 - metal), CX_DIELECTRIC_F0))
                        : 1.0 - mix(mix(spec, 1.0, CxFresnel(NoV) * cxFresnel), spec, sqrt(rough));

    // the sun is a light like any other to the surface fade (inc_lighting.shd:486); its subsurface leak is not.
    // The wrap is a DIFFUSE fix, so the highlight takes the softened dot unwrapped (CxSunLight).
    float sunFade = CxSurfFade(uAreaDir);
    vec3 sunSpec;
#ifdef CX_DEFERRED_SUN
    vec3 sun = CxTranslucent(uAreaDiffuse, 1.0, dot(N, uAreaDir));
    sunSpec = vec3(0.0);
    vec3 sunSss = vec3(0.0);
#else
    vec3 sun = CxSunLight(N, sunVis, sunFade, sunSpec);
    vec3 sunSss = uAreaDiffuse * (sunVis * max(dot(N, uAreaDir) + uSss.x, 0.0) * uSss.y);
#ifdef CX_KIND_LIGHT
    if (CxSkinOn()) sunSss = CxSkinSun(sunSss, vWorld, N, dot(N, uAreaDir), sunVis);
#endif
#endif
    vec3 pointSpec;
    // #308 follow-up: 1 on a creature fragment (skinmesh, or the dangly marker in feat.w) -- the
    // local receiver's carrier-band gate, so a creature takes no dyn-pool self-shadow up close.
    float onMover = (CxSkinned(d.feat) || d.feat.w < 0.0) ? 1.0 : 0.0;
    // #674: the baked term. A surface whose bake landed reads its static light from the pages --
    // irradiance baked against the VERTEX normal, rebalanced here for the shading normal (Unity's
    // directional decode) -- and the loop skips every static light for it; a hot light's mover shadow
    // comes back out through lmSub. One specular lobe along the dominant direction with the
    // irradiance as its radiance stands in for the per-light lobes the loop no longer runs.
    vec3 lmIrr, lmDir, lmSub;
    float lmDirLen;
#ifdef CX_SNOW_SHEET
    CxChart chart = CxChart(vec4(-1.0, 0.0, 0.0, 0.0), vec4(-1.0));   // nothing was baked onto the near surface
#else
    CxChart chart = uChart[vDraw];
#endif
    bool baked = CxLightmap(chart.rec, vChart, lmIrr, lmDir, lmDirLen);
    // CX-51: the mirrored draw of the planar reflection skips the loop, its cube shadows and the re-binning they need:
    // the lightmap still brings every static light, and a reflection is the last place a torch's own lobe shows
    vec3 point = vec3(0.0);
    pointSpec = vec3(0.0); lmSub = vec3(0.0);
#ifdef CX_DEFERRED
    // CX-188 (ADR 0029): the walk is COMPILED OUT here, not branched over -- its registers are the whole
    // reason the twin exists. `point` and `pointSpec` stay zero and every term downstream keeps the value
    // that gives; what the walk would have added, the deferred compute pass adds back through the transfer
    // weights this stage writes into the G-buffer (cx_ownlit_tail).
    float gLmLum = 0.0;         // luminance of the UNDIMMED baked term: the lmSub.x denominator
    vec3 gLmSpec = vec3(0.0);   // the baked term's own lobe, i.e. the whole of pointSpec in the twin
#else
    // CX-188: a fragment lying on a surface the deferred walk already lit (a floor decal) takes that walk's answer
    bool fromRec = false;
    float owe = 0.0;
#ifdef CX_STRANDS_LIT
    if (uLightRecOn != 0 && uCapture == 0 && strand.strength <= 0.0)   // the record's highlight is the scalp's, not the hair's over it
#else
    if (uLightRecOn != 0 && uCapture == 0)
#endif
    {
        fromRec = CxLightRecRead(texelFetch(uLightRec, ivec2(gl_FragCoord.xy), 0), vDepth, baked, point, pointSpec, owe);
        if (fromRec) lmSub = vec3(0.0, owe, 0.0);
        else { point = vec3(0.0); pointSpec = vec3(0.0); }
    }
    // 52 = where a forward fragment's light came from: green the deferred record (darker by the movers' debt it
    // carries), yellow baked and walked, red unbaked and walked
    vec3 cxLightFrom = fromRec ? vec3(0.0, 1.0 - 0.8 * owe, 0.0) : baked ? vec3(1.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0);
    if (!fromRec && uCapture != 2)
    {
        point = CxClusteredLightLm(vWorld, N, V, vDepth, onMover, rough, spec, baked ? 1.0 : 0.0, CxLmTexelWorld(chart.rec),
                                   baked ? CxLightmapMover(chart.rec, vChart) : vec4(0.0), chart.pick, pointSpec, lmSub);
        point -= cxAmbWalk;   // the ambient class joins `ambient` below, as stock's AmbientLight does
#ifdef CX_KIND_LIGHT
        if (CxSkinOn()) point += CxSkinLamps(vWorld, N, vDepth, onMover, baked ? 1.0 : 0.0);
#endif
    }
#endif
    vec3 lm = vec3(0.0);
    if (baked)
    {
        // the static lights' fade along their dominant direction, as stock fades its vertex static light (:479).
        // The divisor is the normal the BAKE used (cx_bake_f: the unflipped varying), so a back face rebalances
        // against the same value its texel was baked with, not against its own flipped frame.
        lm = CxLightmapLit(lmIrr, lmDir, lmDirLen, N, normalize(vNrm)) * CxSurfFade(lmDir);
#ifdef CX_DEFERRED
        // full strength: the hot-light debt is the compute pass's to take, through lmShare. The denominator
        // is the luminance of the term BEFORE uDayDim -- which is the value the forward line below reads.
        gLmLum = dot(lm, vec3(0.2126, 0.7152, 0.0722));
        lm *= uDayDim;
#else
        lm *= (1.0 - min(lmSub.x / max(dot(lm, vec3(0.2126, 0.7152, 0.0722)), 1e-5) + lmSub.y, 1.0)) * uDayDim;
#endif
        point += lm;
        // a glossy receiver took each static light's own lobe in the loop instead, cross-faded (light.hidden)
        // ...and a film's coat took each one's own image in CxFilmStatics below, so the pages' lobe leaves it out
        float lmLobe = CxSpecLobe(N, V, lmDir, rough, spec);
        vec3 lmSpec = lm * lmDirLen * (1.0 - CxGlossW(rough)) * (wxFilm > 0.0 && cxCoat > 0.0 && uCapture != 2
                      ? CxLoopSpecBase(lmLobe, N, V, lmDir, 0.0) : CxLoopSpec(lmLobe, N, V, lmDir));
        pointSpec += lmSpec;
#ifdef CX_DEFERRED
        gLmSpec = lmSpec;
#endif
    }
    // 43 = the lightmap term alone: the baked light on a baked surface, MAGENTA on an unbaked one.
    // 44 = the pages' texel grid over baked surfaces (chart seams and density), magenta unbaked.
    if (uViz == 51) { frag = vec4(cxHotViz.x * 0.25, cxHotViz.y * 0.25, 0.0, 1.0); return; }
    vec3 cxLm = baked ? lm : vec3(1.0, 0.0, 1.0);
    if (uViz == 43 && uOit == 0) { frag = vec4(cxLm, 1.0); return; }   // a blended part shows it through the tail
    if (uViz == 44)
    {
        vec4 rec = chart.rec;
        vec2 t = floor(rec.yz + vChart * rec.w);
        frag = vec4(baked ? vec3(mod(t.x + t.y, 2.0) < 1.0 ? 0.3 : 0.7) : vec3(1.0, 0.0, 1.0), 1.0);
        return;
    }
    // The engine's split: every light accumulates its own lobe, then ONE view-side normalisation
    // (fSpecularBaseModifier) and the material's specular colour scale the sum
    // (inc_lighting.shd:545 and :653). fSpecularity is already inside the lobe via the Fresnel term.
    // ADR 0061: the screen-space term darkens direct light too, as vanilla's pass over the finished frame does;
    // /ao direct is the chat-only dial, 1 as shipped. A material's AO map and the height map stay on the ambient
    // term alone (inc_lighting.shd:599-601). The probe term below picks it up through `diffuse` at no extra cost.
    float dirOcc = mix(1.0, screenAo, uAoDirect);
#ifdef CX_DEFERRED_SUN
    vec3 specLight = pointSpec * dirOcc;
#else
    vec3 specLight = (sunSpec * CxLoopSpec(CxSpecLobe(N, V, uAreaDir, rough, spec), N, V, uAreaDir) + pointSpec)
                     * dirOcc;
#endif
    // R4: the film's own highlights from the baked statics, cold and hot -- the loop gives a matte base the
    // image of neither -- on the coat's lobe, capped at one cube tap. A glossy base's mirror path already
    // walks every static with the coat in its lobe, so it takes none here.
    // CX-188: compiled out of the twin with the walk, for the same reason -- the compute pass adds the film's
    // own highlights back through specT, which is the same weight pointSpec takes (both ride dirOcc).
#if !defined(CX_DEFERRED) && !defined(CX_BLENDED_LIT)
    if (wxFilm > 0.0 && baked && cxCoat > 0.0 && uCapture != 2 && !CxGlossy(rough))
        specLight += CxFilmStatics(vWorld, N, V, vDepth, cxCoat, cxCoatRough, onMover) * dirOcc;
#endif
    vec3 diffuse = (sun + sunSss + point) * dirOcc;
    // stock's ambient is flat, AmbientLight *= materialFrontAmbient (inc_lighting.shd:512); light.ambientwrap
    // takes some of it off the side turned from the sun, the look of one content lighting fork, 0 as shipped.
    // The height map's occlusion scales the AMBIENT, which is the term it is actually occluding
    // ADR 0026 (light.ambientdir): the probe gives that ambient a direction -- sky above, ground below --
    // at the authored level, never under 0.15 of it. Never during the capture itself.
    vec3 ambShape = vec3(mix(1.0 - uAmbWrap, 1.0, sunRaw));
    if (uMaterial.y > 0.0 && uCapture != 1 && uProbeMips > 0.0)
        ambShape = mix(ambShape, max(CxAmbientShape(N), vec3(0.15)), uMaterial.y);
    // Ng, the GEOMETRIC normal: a normal map must not move where the sky lookup lands, and a back face
    // steps off the surface on the side being shaded, not through it.
    // the walk's ambient-class lights join the area ambient before the material and the occlusion, as stock's
    // AmbientLight does (inc_lighting.shd:402-405, :512, :600); the floor, the shape and the sky are the area's
    float skyView = CxSkyView(vWorld, Ng);
    vec3 ambient = (uAreaAmbient * ambShape * skyView + cxAmbWalk) * matAmbient * occl;
    // light.bounce: what the sunlit ground sends back up (CxGroundShare; the lamps' share is the walk's)
    float sunGround = uCapture == 0 ? CxGroundShare(N, !baked) * max(uAreaDir.z, 0.0) : 0.0;
    if (sunGround > 0.0 && dot(uAreaDiffuse, uAreaDiffuse) > 0.0)
        ambient += uAreaDiffuse * (sunGround * CxSunGround(vWorld, N)) * matDiffuse * occl;
    // 34 = the ambient term alone inside `total` (the (1-spec) share of the ambient): the one term a material's
    //      AO map and the height map can move.
    if (uViz == 34) { frag = vec4(ambient * (1.0 - spec), 1.0); return; }
    // ...and the clear coat reflects on its own lobe, on every material that declares one
#ifdef CX_DEFERRED
    vec3 gCoatProbe = vec3(0.0);   // d(specLight)/d(diffuse) through the coat's probe term, for Wd
#endif
    if (cxCoat > 0.0 && uCapture != 1 && uProbeMips > 0.0)
    {
        vec2 cab = CxEnvBrdf(NoV, sqrt(cxCoatRough));
        vec3 cenv = uAreaAmbient;
        if (vDepth < 25.0)
            cenv = CxProbeFetch(uProbe, vWorld, reflect(-V, N), sqrt(cxCoatRough) * (uProbeMips - 1.0));
        // CX-188 split this out of the += so the twin can carry the factor as a transfer weight; it is the
        // same product, parenthesised
        vec3 cw = cenv * (cxCoat * (CX_DIELECTRIC_F0 * cab.x + cab.y)
                  * CxSpecOcclusion(NoV, occl, cxCoatRough)) * uProbeGain;
        specLight += (ambient + diffuse) * cw;
#ifdef CX_DEFERRED
        gCoatProbe = cw;
#endif
    }
