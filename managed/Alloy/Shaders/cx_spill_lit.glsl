// A free fluid on this surface (cx_spill_cs left it in the decal layer's images): a clear layer with a colour of its own.
// Its depth is measured to the material's own relief under this very texel, so it stands in the joints and crevices, and
// what it ran off keeps a skin. Light goes through it to the stone and back: a thin film tints the stone, a deep one hides
// it and goes dark. Over that lies the clear coat that standing rain has, with its reflections.
#ifndef CX_NO_STAINS
            if (d.ext2.y < 0.0)
            {
                CxBladeBlood(-int(d.ext2.y), d.model, vWorld, physical, albedo, spec, SpecularColor, metal, rough, wxFilm, wxFilmRough, cxFresnel);
            }
#ifndef CX_BLENDED_LIT
            if (uDecal >= 5)
            {
                float spRim = 0.0, spOn = 0.0;
                ivec2 spAt = CxSpillPixel(sunk, du1, du2);
                vec4 spN = imageLoad(uDecalNrm, spAt);
#ifdef CX_SNOW_SHEET
                // the film was measured to the ground, and lies on the snow that stands vChart.x over it
                spN.z += vChart.x * 1000.0;
                if (spN.a >= CX_SPILL_MARK + CX_SPILL_RAISED) spN.a -= CX_SPILL_RAISED;
#endif
                if (spN.a >= CX_SPILL_MARK && spN.a < CX_SPILL_MARK + CX_SPILL_RAISED)
                {
                    vec4 spC = imageLoad(uDecalPbr, spAt);
                    float spCode = floor((spN.a - CX_SPILL_MARK) * 128.0 + 0.5);
                    float spStain = floor(spCode / 16.0) / 15.0, spGloss = mod(spCode, 16.0) / 15.0;
                    float spHigh = CxSpillHeight(slots, uv, tapDx, tapDy, vec2(length(dp1), length(dp2)));
                    // mm of film over this texel, and the skin where it was: the grain of the stone frays its edge
                    float spDeep = max(spN.z + (1.0 - spHigh) * CX_SPILL_RELIEF * 1000.0, 0.0);
                    float spSkin = smoothstep(0.3, 0.7, spStain + (0.5 - spHigh) * 0.4);
                    spOn = smoothstep(0.0, 1.0, spDeep);
                    float spMm = spDeep + spSkin * 0.55;
                    // the light of its own colour goes farthest through it; a black fluid has none
                    vec3 spTint = CxLinear(spC.rgb);
                    float spMost = max(spTint.r, max(spTint.g, spTint.b));
                    vec3 spTakes = 1.0 - 0.85 * smoothstep(0.0, 0.08, spMost) * spTint / max(spMost, 1e-4);
                    vec3 spThru = pow(vec3(1.0 - min(spC.a, 0.995)), spTakes * spMm * 1.5);
                    float spWet = max(spOn, spSkin);
                    albedo = CxWetSoak(albedo, spWet * 0.6 * (1.0 - metal));
                    albedo = albedo * spThru + spTint * mix(0.16, 0.5, exp(-0.6 * spMm)) * (1.0 - spThru);
                    metal *= spThru.g;
                    occl = mix(occl, screenAo, spOn);
                    float spCoat = max(spOn, spSkin * 0.3) * spGloss;
                    float spCoatRough = max(mix(0.12, 0.02, spOn), CX_ALPHA_MIN);
                    if (spCoat >= wxFilm) wxFilmRough = spCoatRough;
                    wxFilm = max(wxFilm, spCoat);
                    cxFresnel = max(cxFresnel, spCoat * 0.5);
                    // a skin follows the stone, a pool lies level
                    N = normalize(mix(N, CxSpillUnfold(spN.xy), smoothstep(0.1, 1.5, spDeep) * 0.95));
                    spRim = 1.0 - exp(-0.5 * spDeep);
                }
                // its edge bends down to the stone
                vec2 spD = vec2(dFdx(spRim), dFdy(spRim));
                vec3 spUp = cross(dp1, dp2);
                float spDet = dot(spUp, spUp);
                if (spOn > 0.0 && spDet > 1e-18)
                {
                    // how fast it thins along the surface, per metre
                    vec3 spG = (cross(dp2, spUp) * spD.x + cross(spUp, dp1) * spD.y) / spDet;
                    N = normalize(N - clamp(spG * 0.002, vec3(-0.35), vec3(0.35)) * spOn);
                }
            }
#endif
#endif
