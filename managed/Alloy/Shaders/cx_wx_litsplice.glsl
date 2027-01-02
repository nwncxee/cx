            // #618/#619 + R2/R3: the weather on exposed surfaces. WHERE comes from the area wetness map
            // where it has reached (one fetch: the latched top-down surface's height, the basin's water
            // level and its relief) and from the cover map plus the CPU integrators everywhere else. Snow
            // keeps the older reads whole. Every surface takes it, a hosted weather body (td_ground_fs)
            // included.
            float wxWet = 0.0, wxSnow = 0.0, wxThick = 0.0, wxFilm = 0.0, wxPile = 0.0, wxFilmRough = 0.0, wxShore = 0.0, wxPoro = 0.0, wxPx = 1.0;
            vec2 wxDriftDir = vec2(0.0);
            vec3 wxTrack = vec3(0.0);
            int wxTrackKind = CX_TRACK_WEATHER_SNOW;
            bool wxTrackSampled = false;
            int wxFpMode = (abs(int(d.ext2.y)) >> 1) & 7;
            if (abs(uWeather.w - 4.0) < 0.5)
            {
                // /weather viz 4: the map. Red the damp wetness, green the basin's level, blue the metres of
                // standing water over this point; BLACK where the cover view has not latched this texel yet.
                vec4 vm = CxWetMap(vWorld.xy);
                frag = vec4(CxWetMapped(vm) ? vec3(vm.x, vm.y, CxWetDepth(vm) / max(uWxMapP.x, 1e-4)) : vec3(0.0), 1.0);
                return;
            }
            if (abs(uWeather.w - 3.0) < 0.5) { frag = d.emi.w < -0.5 ? vec4(1.0, 0.0, 0.0, 1.0) : d.emi.w > 0.5 ? vec4(0.0, 0.0, 1.0, 1.0) : vec4(0.0, 1.0, 0.0, 1.0); return; }
            if (uWeather.x > 0.0 || uWeather.y > 0.0 || abs(uWeather.w - 2.0) < 0.5)
            {
                // /weather viz 2 paints exposure: bimodal snow field when snowing, rain shelter cache otherwise.
                if (abs(uWeather.w - 2.0) < 0.5)
                {
                    float vOpen = uWeather.y > 0.0 && uWeather.x <= 0.0
                        ? CxSnowOpen(vWorld, Ng, 1.0, uOit == 0)
                        : CxWetOpenFast(vWorld, Ng, 1.0);
                    frag = vec4(vec3(vOpen), 1.0);
                    return;
                }
                float up = clamp(Ng.z, 0.0, 1.0);
            #ifdef CX_SNOW_SHEET
                float wxGeoUp = up;   // its faces are the snow's own, and what it lies on is its normal's to say
            #else
                vec3 wxFace = cross(dp1, dp2);
                float wxFaceL2 = dot(wxFace, wxFace);
                float wxGeoUp = wxFaceL2 > 1e-16 ? abs(wxFace.z) * inversesqrt(wxFaceL2) : up;
            #endif
                bool wxWantWet = uWeather.x > 0.0 && (slots & CX_SLOT_NOWET) == 0;
                bool wxWantSnow = uWeather.y > 0.0 && d.emi.w >= -0.5 && !(uSnowPom.z > 0.5 && d.emi.w > 0.5)
                               && (slots & (CX_SLOT_NOSHADOW | CX_SLOT_NOSNOW)) == 0
                               && !CxSnowSlopeZero(up, wxGeoUp, uSnowLook.w);
                if (wxWantWet || wxWantSnow)
                {
                    vec4 wxNz = vec4(0.5);
                    float wxShelFb = 1.0, wxWetExp = 1.0, wxLum = 0.0, wxRough0 = rough;
                    bool wxKnown = false;
                    if (wxWantWet)
                    {
                        // the area map's record first: where it has latched, rain needs no coarse variance read at all
                        vec4 wxM = CxWetMap(vWorld.xy);
                        bool wxMapped = CxWetMapped(wxM);
                        wxShelFb = wxMapped ? CxWetShelter(wxM, vWorld.z) : 1.0;
                        // rain wets a face as much as the fall strikes it, relative to open ground: a wall parallel to the
                        // fall stays dry, a windward one takes the lean. The fall is the cover view's axis (it is baked along it).
                        vec3 wxFall = uCoverVp[3][3] == 0.0 ? vec3(0.0, 0.0, -1.0) : normalize(vec3(uCoverVp[0][2], uCoverVp[1][2], uCoverVp[2][2]));
                        if (wxFall.z > 0.0) wxFall = -wxFall;
                        float wxFallDot = clamp(dot(Ng, -wxFall) / max(-wxFall.z, 0.2), 0.0, 1.0);
                        float wxWetAmt = clamp(wxMapped ? wxM.x * uWxMapXf.w : uWeather.x, 0.0, 1.0);
                        if ((wxFallDot <= 0.0 && up <= 0.5) || wxWetAmt <= 0.0)
                        {
                            wxWetExp = 0.0;
                        }
                        else
                        {
                        #ifdef CX_BLENDED_LIT
                            if (wxMapped)
                            {
                                wxWetExp = wxShelFb;
                            }
                            else if (uCoverVp[3][3] == 0.0 || uWxEdge.x <= 0.0)
                            {
                                wxWetExp = 1.0;
                            }
                            else
                            {
                                vec4 wxClip = uCoverVp * vec4(vWorld + Ng * CX_WX_EDGE_BIAS_M, 1.0);
                                vec3 wxNdc = wxClip.xyz / wxClip.w;
                                wxWetExp = any(greaterThan(abs(wxNdc.xy), vec2(1.0))) || abs(wxNdc.z) > 1.0
                                         ? wxShelFb
                                         : texture(uSunShadow, vec4(wxNdc.xy * 0.5 + 0.5, uCoverLayer.x, wxNdc.z * 0.5 + 0.5 - CX_WX_EDGE_EPS));
                            }
                        #else
                            wxWetExp = CxWetOpenFast(vWorld, Ng, wxShelFb);
                        #endif
                        }
                        wxWet = wxWetAmt * wxWetExp * wxFallDot;
                        if (up < CX_WX_WALL_UP && wxWet > 0.0)
                        {
                            // R5: rain does not wet a wall evenly -- it strikes it, then RUNS DOWN, so the wet is streaky,
                            // and the run-off collects in a dark band at the foot.
                            float wxStreak = CxWxEdgeNoise(vec2(dot(vWorld.xy, vec2(3.1, 2.7)), vWorld.z * CX_WX_STREAK_Z));
                            wxWet *= mix(1.0, CX_WX_STREAK_MIN + (1.0 - CX_WX_STREAK_MIN) * 2.0 * wxStreak, uWxRun.x);
                        #ifndef CX_BLENDED_LIT
                            vec4 wxFoot = CxWetMap(vWorld.xy + Ng.xy * CX_WX_FOOT_M);
                            if (CxWetMapped(wxFoot))
                            {
                                float wxBand = 1.0 - smoothstep(0.0, CX_WX_FOOT_M, vWorld.z - wxFoot.z);
                                wxWet = max(wxWet, wxBand * wxWetAmt * wxWetExp * uWxRun.x);
                            }
                        #endif
                            wxWet = min(wxWet, 1.0);
                        }
                        // What the water does on THIS surface. Its maps or its declaration say how smooth it is
                        // where they exist; where nothing does, its brightness stands in (cx_wx_look).
                        wxKnown = physical || (slots & (CX_SLOT_SPEC | CX_SLOT_ROUGH | CX_SLOT_ENV)) != 0 || d.pbr.x > 0.0 || d.pbr.y > 0.0;
                        wxLum = dot(albedo, CX_WX_SOAK_LUMA);
                        wxPoro = CxWxPoroOf(rough, spec, metal, wxLum, wxKnown);
                    #ifndef CX_BLENDED_LIT
                        if (up > 0.5 && wxGeoUp > 0.5 && wxWetExp > 0.0)
                        {
                            float wxFlat = smoothstep(0.9, 0.98, min(up, wxGeoUp));
                            if (wxMapped)
                            {
                                wxPx = CxWeatherImpactPx(vWorld, V);
                                wxNz = CxWxNoise(vWorld.xy, CxWxNoiseLod(wxPx));
                                float wxDepth = CxWetDepth(wxM);
                                float wxFine = wxNz.y;
                                if ((slots & CX_SLOT_HEIGHT) != 0) wxFine = surfH;
                                else if (!wxKnown && !CxPltOn(vDraw) && wxDepth > 0.0 && wxWetExp > 0.0)
                                {
                                    wxFine = CxWxFineLum(dot(texel.rgb, CX_WX_SOAK_LUMA),
                                                         dot(textureGrad(uTex, uv, du1 * CX_WX_NEAR_GRAD, du2 * CX_WX_NEAR_GRAD).rgb, CX_WX_SOAK_LUMA));
                                }
                                float wxMicro = CxWxMicro(uWxMapP.x, uWxMapP.w, wxNz.x, wxFine, wxPoro);
                                float wxD = wxDepth - wxMicro;
                                wxFilm = wxWetExp * wxFlat * CxWxStanding(wxDepth, wxMicro, uWxMapP.y);
                                // R5: the SHORELINE.
                                wxShore = wxWetExp * wxFlat * (1.0 - wxFilm)
                                        * smoothstep(-CX_WX_SHORE * uWxMapP.x, 0.0, wxD) * uWxRun.y;
                            }
                            else if (uWeather.z > 0.0)
                            {
                                wxPx = CxWeatherImpactPx(vWorld, V);
                                wxNz = CxWxNoise(vWorld.xy, CxWxNoiseLod(wxPx));
                                float conc = clamp((1.0 - occl) * 1.5 + CxWeatherHollow(vWorld), 0.0, 1.0);
                                float m = conc * 0.5 + wxNz.x * 0.6 + wxNz.y * 0.15 - 0.2;
                                wxFilm = uWeather.z * wxFlat * wxWetExp * smoothstep(0.5 - uWeatherLook.z, 0.5 + uWeatherLook.z, m);
                            }
                        }
                    #endif
                        wxWet = clamp(max(wxWet, wxShore * wxWetAmt), 0.0, 1.0);
                        cxWxStand = wxFilm;
                    }
                    CxSnowGround wxGround = CxSnowGround(1.0, 0.5, 0.0, 0.0);
                    vec4 wxClump = vec4(0.5, 0.5, 1.0, 0.5);
                    vec4 wxRiseBy = vec4(0.0);
                    float wxPacked = 0.0, wxBare = 0.0, wxTrod = 0.0, wxLumps = 0.0, wxLumpsLost = 0.0, wxTrackRim = 0.0;
                    // the amount is asked once more: a frame cut of its snow loses the whole block by it
                    if (uWeather.y > 0.0 && wxWantSnow)
                    {
                        wxPx = CxWeatherImpactPx(vWorld, V);
                        wxNz = CxWxNoise(vWorld.xy + uSnowArea.xy, CxWxNoiseLod(wxPx));
                        // what the surface is made of holds no more than its own share
                        float wxOwn = CxSnowOwnHold(d.feat.w, cxDecalCover);
                        // The snow's relief, and how it changes a step along the world's x and y: xy = its mounds a metre, zw = its
                        // depth. Out of the screen's derivatives it would turn with the camera, and the light on it would too.
                        float wxStep = max(0.0625, 1.5 * wxPx), wxLod = CxWxNoiseLod(wxPx);
                        CxSnowGround wxGroundX, wxGroundY;
                        wxGround = CxSnowGroundAt(vWorld.xy, wxStep, wxGroundX, wxGroundY);
                        vec2 wxAt = vWorld.xy + uSnowArea.xy, wxRise = CxSnowRelief(uWeather.y, wxGround, wxOwn, wxNz, uSnowLight.w);
                        vec2 wxRiseX = CxSnowRelief(uWeather.y, wxGroundX, wxOwn, CxWxNoise(wxAt + vec2(wxStep, 0.0), wxLod), uSnowLight.w);
                        vec2 wxRiseY = CxSnowRelief(uWeather.y, wxGroundY, wxOwn, CxWxNoise(wxAt + vec2(0.0, wxStep), wxLod), uSnowLight.w);
                        wxRiseBy = vec4(wxRiseX - wxRise, wxRiseY - wxRise).xzyw / wxStep;
                        wxGround = CxSnowUneven(wxGround, wxNz, uSnowLight.w);
                        wxGround.holds = min(wxGround.holds, wxOwn);
                        vec4 wxSnowField = CxSnowFieldSample(vWorld, Ng, wxShelFb, uOit == 0, uSnowLook.z > 0.0 && up > 0.72);
                        float wxSnowOpen = wxSnowField.x;
                        if (wxSnowOpen > 0.001)
                        {
                            float wxSlope = CxSnowSlope(up, wxGeoUp, uSnowLook.w, wxNz.x);
                            wxPile = wxSnowField.y * uSnowLook.z * smoothstep(0.72, 0.94, up);
                            wxDriftDir = wxSnowField.zw;
                            // the surface's own crests come through first; an occlusion map is light nearly everywhere
                            float wxSurfH = (slots & CX_SLOT_HEIGHT) != 0 ? surfH : (slots & CX_SLOT_AO) != 0 ? orm.r - 0.3 : 0.5;
                            float wxFell = uWeather.y * wxSnowOpen * wxSlope;
                            float wxMargin = CxSnowMargin(CxSnowSupply(wxFell, wxGround.holds, wxGround.heat),
                                                          wxGround.drift + wxPile * 0.35, CxSnowRough(wxSurfH, wxNz.y));
                            if (wxMargin > 0.0)
                            {
                                wxPacked = 1.0 - wxGround.holds;
                                if (uWxRun.w > 0.0 && wxFpMode != CX_FP_OFF && up > 0.5 && vDepth < 34.0)
                                {
                                    wxTrack = CxTrack(vWorld, wxTrackKind);
                                    wxTrackRim = cxTrackRim;
                                    wxTrackSampled = true;
                                }
                                wxTrod = max(wxGround.broken, CxSnowPrintLumps(wxTrack.x, wxTrackRim));
                                float wxWhole = min(uSnowForm.x * 1.4, 1.0) * CxSnowLumpNear(wxPx, vDepth);
                                wxLumps = uSnowForm.x * CxSnowBroken(wxMargin, wxTrod);
                                if (wxWhole > 0.0 && wxLumps > 0.0) wxClump = CxSnowClumpAt(vWorld.xy, wxNz.z, wxPx);
                            #ifdef CX_SNOW_SHEET
                                float wxCov = 1.0;   // what stands up is snow all through, however thin the map has it here
                            #else
                                float wxCov = CxSnowCover(wxMargin, wxClump.a, wxWhole);
                            #endif
                                wxLumps *= wxCov;
                                wxLumpsLost = wxLumps * (1.0 - CxSnowLumpNear(wxPx, vDepth));
                                wxLumps -= wxLumpsLost;
                            #ifdef CX_SNOW_SHEET
                                float wxPressed = 1.0;
                            #else
                                // a foot goes through to the ground only where little lies on it
                                float wxPressed = 1.0 - CX_WX_TRACK_BARE * wxTrack.x * (1.0 - smoothstep(0.5, 1.5, wxMargin / CX_SNOW_EDGE));
                            #endif
                                float wxWear = clamp(0.3 + 0.5 * wxGround.broken + (wxNz.w - 0.5) * 0.6 + (wxNz.y - 0.5) * 0.4 + (wxSurfH - 0.5) * 0.9, 0.0, 1.0);
                                wxSnow = wxCov * CxSnowPackedHides(uWeather.y, wxPacked, wxWear) * wxPressed;
                                wxThick = smoothstep(0.0, 0.45, wxMargin) * (1.0 - 0.65 * wxPacked) * wxPressed;
                                wxBare = 1.0 - wxCov;
                            }
                            else wxBare = smoothstep(-0.06, 0.0, wxMargin);
                            // a deep hollow needs next to nothing to keep snow: it is no darker until some has fallen
                            wxBare *= smoothstep(0.0, 0.1, wxFell);
                        #ifdef CX_SNOW_SHEET
                            wxBare = 0.0;
                        #endif
                        }
                    }
                    // ground at the foot of the snow lies in its shade, and damp from it
                    albedo *= 1.0 - 0.42 * wxBare;
                    if (wxSnow > 0.0)
                    {
                        float wxDepthScale = clamp(uSnowPom.x / 0.25, 0.0, 2.0);
                        float wxH0 = CxSnowHeight(wxNz, uSnowLight.w, wxPile);
                        // the tilt of the mounds, and of the snow's own depth: its drifts, its banks and the side it ends in
                        float wxBumpFade = smoothstep(45.0, 26.0, vDepth) * wxThick * wxDepthScale, wxSide = length(wxRiseBy.zw);
                        vec2 wxMound = CxSnowSoft(wxRiseBy.xy * 0.30, 0.65) * (uSnowLook.y * 3.4 * wxBumpFade * step(wxH0, 0.999));
                        vec2 wxBank = CxSnowSoft(wxRiseBy.zw * 1.4, 1.0) * smoothstep(60.0, 35.0, vDepth);
                        // lumps: each its own shade, the cracks between them in the blue of the snow's shadow
                        float wxCrack = wxLumps * (1.0 - smoothstep(0.0, 0.45, wxClump.b));
                        vec3 wxSnowCol = CxSnowTint(uWeatherLook.y, wxH0, wxPile) * CxSnowPackedTint(uWeather.y, wxPacked)
                                       * (1.0 + (wxClump.a - 0.5) * 0.14 * wxLumps) * mix(vec3(1.0), vec3(0.74, 0.83, 0.96), wxCrack)
                                       * CxSnowSideTint(wxSide * smoothstep(60.0, 35.0, vDepth));
                        // packed snow shines a little, and so does the crust the wind polishes onto what nothing trod; lumps too
                        // small to see are roughness
                        float wxGlaze = uSnowArea.z * smoothstep(0.45, 0.80, wxNz.w) * (1.0 - wxTrod) * (1.0 - wxPacked);
                        float wxSnowRough = mix(0.58, 0.40, wxPacked) - 0.12 * wxGlaze + 0.05 * wxLumps + 0.14 * wxLumpsLost;
                        albedo = mix(albedo, wxSnowCol, wxSnow);
                        rough = mix(rough, wxSnowRough, wxSnow); spec = mix(spec, 0.048, wxSnow);
                        metal = mix(metal, 0.0, wxSnow);
                        SpecularColor = mix(SpecularColor, vec3(1.0), wxSnow);
                        envLevel = mix(envLevel, 0.0, wxSnow);
                        cxFresnel = max(cxFresnel, wxSnow * 0.12);
                        occl = mix(occl, screenAo, wxSnow);
                        occl *= mix(1.0, 0.80 + 0.24 * wxH0, clamp(wxBumpFade * uSnowLook.y, 0.0, 1.0));
                        occl *= 1.0 - 0.45 * wxCrack * wxSnow;
                        if (wxWantWet) wxPoro = CxWxPoroOf(rough, spec, metal, wxLum, true);
                        float wxDriftLen = length(wxDriftDir);
                        vec2 wxDriftUnit = wxDriftLen > 1e-4 ? wxDriftDir / max(wxDriftLen, 0.12) : vec2(0.0);
                        vec2 wxLean = vec2(dot(uCoverVp[0].xy, wxDriftUnit), dot(uCoverVp[1].xy, wxDriftUnit));
                        wxLean /= max(length(uCoverVp[0].xy), 1e-5);
                        // deep snow buries the surface's own relief; a road's shows through what is packed on it
                        float wxBury = wxSnow * mix(0.55 + 0.45 * smoothstep(0.0, 0.5, wxThick), 0.35, wxPacked);
                        N = normalize(mix(N, Ng, wxBury) - vec3(wxMound + wxBank * wxSnow, 0.0) - vec3(wxLean * (wxPile * 0.42 * wxThick * min(wxDepthScale, 1.5)), 0.0));
                        if (wxTrack.x > 0.0 || wxTrackRim > 0.0)
                        {
                            N = normalize(N + vec3(CxSnowSoft(wxTrack.yz * CX_WX_TRACK_DENT, 0.8) * wxSnow, 0.0));
                            albedo *= mix(vec3(1.0), vec3(0.82, 0.88, 0.95), wxTrack.x * wxSnow);
                            albedo *= 1.0 + 0.06 * wxTrackRim * wxSnow;
                            rough = mix(rough, 0.48, wxTrack.x * wxSnow);
                        }
                        // powder gives way in soft clods, a crust in tilted plates
                        N = normalize(N + vec3((wxClump.rg * 2.0 - 1.0) * (wxLumps * wxSnow * mix(0.55, 1.10, uSnowArea.z)), 0.0));
                        if ((slots & CX_SLOT_NORMAL) != 0) sunRaw = mix(sunRaw, clamp(dot(Ng, uAreaDir), 0.0, 1.0), wxSnow);
                    }
                    if (wxWet > 0.0)
                    {
                        rough = max(mix(rough, rough * mix(0.6, CX_WX_PORO_ROUGH, wxPoro), wxWet), min(rough, uLightOcc.y));
                    }
                #ifndef CX_BLENDED_LIT
                    if (wxFilm > 0.0)
                    {
                        vec3 wxLook = CxWxFilmLook(wxFilm, wxLum, wxRough0, wxKnown, max(uWeatherLook.w, CX_ALPHA_MIN));
                        wxFilm = wxLook.x;
                        wxFilmRough = wxLook.y;
                        wxFilmRough = mix(wxFilmRough, max(wxFilmRough, CX_WX_FILM_FAR_A), smoothstep(CX_WX_FILM_FAR_M.x, CX_WX_FILM_FAR_M.y, vDepth));
                        N = normalize(mix(N, Ng, wxLook.z));
                    }
                #endif
                    if (wxWet > 0.0 || wxFilm > 0.0)
                    {
                        albedo = CxWetSoak(albedo, uWeatherLook.x * (wxPoro * wxWet + wxFilm));
                    }
                #ifndef CX_BLENDED_LIT
                    if (uCoverLayer.w > 0.0 && wxFilm > 0.0 && up > 0.9)
                    {
                        float wxRing, wxAmp = wxWetExp * wxFilm;
                        N = normalize(N + vec3(CxWeatherRipple(vWorld.xy, uCoverLayer.w, wxPx, wxRing) * wxAmp, 0.0));
                        wxFilmRough = CxWeatherRippleRough(wxFilmRough, wxRing, wxAmp, uCoverLayer.w);
                    }
                #endif
                }
            }
            // Water submersion wetness (fluid water): bits 4..9 = 6-bit wetness, bits 10..23 = 14-bit world waterline Z
            // in 5 cm steps biased by 8192 (exact 24-bit integer in f32 d.ext2.y; bits 0..3 stay CxOrm/CxFootprints).
            // Below zero it speaks of the blood on a weapon instead (cx_spill_blade).
#ifndef CX_NO_STAINS
            int subWetQ = d.ext2.y < 0.0 ? 0 : (int(d.ext2.y) >> 4) & 63;
            if (subWetQ > 0 && (slots & CX_SLOT_NOWET) == 0)
            {
                float subWetRaw = float(subWetQ) * (1.0 / 63.0);
                float subTopZ = (float((int(d.ext2.y) >> 10) & 16383) - 8192.0) * 0.05;
                float subHMask = 1.0 - smoothstep(subTopZ - 0.18, subTopZ + 0.08, vWorld.z);
                float subWet = subWetRaw * subHMask;
                if (subWet > 0.001)
                {
                    float subDark = clamp(subWet * (1.0 - wxWet * 0.45), 0.0, 1.0);
                    albedo = CxWetSoak(albedo, subDark * (1.0 - metal * 0.65));
                    rough = mix(rough, min(rough, 0.12), subWet * 0.85);
                    float subFilm = subWet * 0.90;
                    if (subFilm >= wxFilm)
                    {
                        wxFilmRough = max(mix(0.06, 0.018, subWet), CX_ALPHA_MIN);
                    }
                    wxFilm = max(wxFilm, subFilm);
                    cxFresnel = max(cxFresnel, subWet * 0.85);
                    wxWet = max(wxWet, subWet);
                }
            }
#endif
#ifndef CX_BLENDED_LIT
            // Fluid water wave-spillage & overflow ground wetness (60 s drying): darkens and glosses stone quays,
            // riverbanks, beaches, pillars, and decks soaked by live wave run-up, splash droplets, foam wash, or puddles.
            // Characters/creatures (d.emi.w < -0.5) use per-object submersion wetness above instead.
            if (uFlOrigin.z > 0.0 && (uFlCounts.z & 8) != 0 && d.emi.w >= -0.5 && (slots & CX_SLOT_NOWET) == 0 && wxSnow <= 0.7 && Ng.z > -0.35)
            {
                vec2 gwUv = CxFluidUv(vWorld.xy);
                float gwEdge = CxFluidEdgeMask(gwUv);
                if (gwEdge > 1e-3)
                {
                    vec2 gw = texture(uFlGroundWet, clamp(gwUv, vec2(0.002), vec2(0.998))).rg;
                    if (gw.x > 0.004 && !any(isnan(gw)) && !any(isinf(gw)))
                    {
                        float gwTopZ = gw.y / gw.x;
                        float gwHMask = 1.0 - smoothstep(gwTopZ - 0.14, gwTopZ + 0.16, vWorld.z);
                        float gwFace = smoothstep(-0.35, 0.05, Ng.z);
                        float gwBase = clamp(gw.x, 0.0, 1.0) * gwEdge * gwHMask * gwFace;
                        if (gwBase > 0.004)
                        {
                            // Organic drying breakup so porous high spots dry slightly ahead of crevices over the 60 s curve.
                            vec2 gwPi = floor(vWorld.xy * 0.90);
                            vec2 gwPf = fract(vWorld.xy * 0.90);
                            vec2 gwU  = gwPf * gwPf * (3.0 - 2.0 * gwPf);
                            float gwN = mix(
                                mix(fract(sin(dot(gwPi + vec2(0.0, 0.0), vec2(127.1, 311.7))) * 43758.5453),
                                    fract(sin(dot(gwPi + vec2(1.0, 0.0), vec2(127.1, 311.7))) * 43758.5453), gwU.x),
                                mix(fract(sin(dot(gwPi + vec2(0.0, 1.0), vec2(127.1, 311.7))) * 43758.5453),
                                    fract(sin(dot(gwPi + vec2(1.0, 1.0), vec2(127.1, 311.7))) * 43758.5453), gwU.x), gwU.y);
                            float gwWet = clamp(gwBase * 1.16 - gwN * 0.22 * (1.0 - gwBase), 0.0, 1.0);
                            if (gwWet > 0.003)
                            {
                                float gwDark = clamp(gwWet * (1.0 - wxWet * 0.45) * mix(1.0, 0.45, wxSnow), 0.0, 1.0);
                                albedo = CxWetSoak(albedo, gwDark * (1.0 - metal * 0.65));
                                rough = mix(rough, min(rough, 0.10), gwWet * 0.88);
                                float gwFilm = gwWet * mix(0.86, 0.55, wxSnow);
                                if (gwFilm >= wxFilm)
                                {
                                    wxFilmRough = max(mix(0.065, 0.018, gwWet), CX_ALPHA_MIN);
                                }
                                wxFilm = max(wxFilm, gwFilm);
                                cxFresnel = max(cxFresnel, gwWet * 0.82);
                                wxWet = max(wxWet, gwWet);
                            }
                        }
                    }
                }
            }
#endif
            if (uWxRun.w > 0.0 && wxFpMode != CX_FP_OFF && d.emi.w >= -0.5 && (slots & CX_SLOT_NOSHADOW) == 0
                && Ng.z > 0.5 && vDepth < 34.0 && wxSnow < 0.99
                && (d.emi.w > 0.5 || wxFpMode >= CX_FP_ON))
            {
                if (!wxTrackSampled)
                {
                    wxTrack = CxTrack(vWorld, wxTrackKind);
                }
                // a print in lying snow is the snow's, and shaded with it
                if (wxTrack.x > 0.0 && wxTrackKind != CX_TRACK_WEATHER_SNOW)
                {
                    int wxSurfKind = wxFpMode >= 3 ? wxFpMode - 2 : wxTrackKind;
                    float wxSurfWeight = (1.0 - wxSnow) * smoothstep(0.5, 0.78, Ng.z) * smoothstep(34.0, 26.0, vDepth);
                    CxApplySurfaceTrack(wxTrack, wxSurfKind, clamp(wxWet + wxFilm, 0.0, 1.0), wxSurfWeight, N, albedo, rough, occl);
                }
            }
