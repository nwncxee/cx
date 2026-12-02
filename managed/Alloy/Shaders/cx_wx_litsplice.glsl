            // #618/#619 + R2/R3: the weather on exposed surfaces. WHERE comes from the area wetness map
            // where it has reached (one fetch: the latched top-down surface's height, the basin's water
            // level and its relief) and from the cover map plus the CPU integrators everywhere else. Snow
            // keeps the older reads whole. Every surface takes it, a hosted weather body (td_ground_fs)
            // included.
            float wxWet = 0.0, wxSnow = 0.0, wxThick = 0.0, wxFilm = 0.0, wxPile = 0.0, wxFilmRough = 0.0, wxShore = 0.0, wxPoro = 0.0, wxPx = 1.0;
            vec2 wxDriftDir = vec2(0.0), wxP = vWorld.xy;
            vec3 wxTrack = vec3(0.0);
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
                // /weather viz 2 paints the test that decides exposure -- the shelter cache where this is the
                // surface weather lands on, the live disk (cx_wx_edge) everywhere else.
                if (abs(uWeather.w - 2.0) < 0.5) { frag = vec4(vec3(CxWetOpenFast(vWorld, Ng, 1.0)), 1.0); return; }
                float up = clamp(Ng.z, 0.0, 1.0);
                vec3 wxFace = cross(dp1, dp2);
                float wxFaceL2 = dot(wxFace, wxFace);
                float wxGeoUp = wxFaceL2 > 1e-16 ? abs(wxFace.z) * inversesqrt(wxFaceL2) : up;
                bool wxWantWet = uWeather.x > 0.0;
                bool wxWantSnow = uWeather.y > 0.0 && d.emi.w >= -0.5 && !(uSnowPom.z > 0.5 && d.emi.w > 0.5)
                               && (slots & CX_SLOT_NOSHADOW) == 0
                               && !CxSnowSlopeZero(up, wxGeoUp, uSnowLook.w);
                if (wxWantWet || wxWantSnow)
                {
                    wxPx = CxWeatherImpactPx(vWorld, V);
                    float wxLod = CxWxNoiseLod(wxPx);
                    vec4 wxNz = CxWxNoise(vWorld.xy, wxLod);
                    float n1 = wxNz.x, n2 = wxNz.y;
                    vec4 wxShel = vec4(1.0, 0.0, 0.0, 0.0);
                    float wxWetExp = 1.0, wxLum = 0.0, wxRough0 = rough;
                    bool wxKnown = false;
                    if (wxWantWet)
                    {
                        // the area map's record first: where it has latched, rain needs no coarse variance read at all
                        vec4 wxM = CxWetMap(vWorld.xy);
                        bool wxMapped = CxWetMapped(wxM);
                        float wxShelFb = wxMapped ? CxWetShelter(wxM, vWorld.z) : 1.0;
                        if (wxWantSnow) { wxShel = CxWxOpenDrift(vWorld, Ng, wxShelFb, uSnowLook.z > 0.0); wxWetExp = wxShel.x; }
                        else wxWetExp = CxWetOpenFast(vWorld, Ng, wxShelFb);
                        // rain wets a face as much as the fall strikes it, relative to open ground: a wall parallel to the
                        // fall stays dry, a windward one takes the lean. The fall is the cover view's axis (it is baked along it).
                        vec3 wxFall = uCoverVp[3][3] == 0.0 ? vec3(0.0, 0.0, -1.0) : normalize(vec3(uCoverVp[0][2], uCoverVp[1][2], uCoverVp[2][2]));
                        if (wxFall.z > 0.0) wxFall = -wxFall;
                        float wxWetAmt = clamp(wxMapped ? wxM.x * uWxMapXf.w : uWeather.x, 0.0, 1.0);
                        wxWet = wxWetAmt * wxWetExp * clamp(dot(Ng, -wxFall) / max(-wxFall.z, 0.2), 0.0, 1.0);
                        if (up < CX_WX_WALL_UP && wxWet > 0.0)
                        {
                            // R5: rain does not wet a wall evenly -- it strikes it, then RUNS DOWN, so the wet is streaky,
                            // and the run-off collects in a dark band at the foot.
                            float wxStreak = CxWxEdgeNoise(vec2(dot(vWorld.xy, vec2(3.1, 2.7)), vWorld.z * CX_WX_STREAK_Z));
                            wxWet *= mix(1.0, CX_WX_STREAK_MIN + (1.0 - CX_WX_STREAK_MIN) * 2.0 * wxStreak, uWxRun.x);
                            vec4 wxFoot = CxWetMap(vWorld.xy + Ng.xy * CX_WX_FOOT_M);
                            if (CxWetMapped(wxFoot))
                            {
                                float wxBand = 1.0 - smoothstep(0.0, CX_WX_FOOT_M, vWorld.z - wxFoot.z);
                                wxWet = max(wxWet, wxBand * wxWetAmt * wxWetExp * uWxRun.x);
                            }
                            wxWet = min(wxWet, 1.0);
                        }
                        // What the water does on THIS surface. Its maps or its declaration say how smooth it is
                        // where they exist; where nothing does, its brightness stands in (cx_wx_look).
                        wxKnown = physical || (slots & (CX_SLOT_SPEC | CX_SLOT_ROUGH | CX_SLOT_ENV)) != 0 || d.pbr.x > 0.0 || d.pbr.y > 0.0;
                        wxLum = dot(albedo, CX_WX_SOAK_LUMA);
                        wxPoro = CxWxPoroOf(rough, spec, metal, wxLum, wxKnown);
                        if (up > 0.5 && wxGeoUp > 0.5)
                        {
                            float wxFlat = smoothstep(0.9, 0.98, min(up, wxGeoUp));
                            if (wxMapped)
                            {
                                float wxFine = n2;
                                if ((slots & CX_SLOT_HEIGHT) != 0) wxFine = surfH;
                                else if (!wxKnown && !CxPltOn(vDraw))
                                {
                                    wxFine = CxWxFineLum(dot(texel.rgb, CX_WX_SOAK_LUMA),
                                                         dot(textureGrad(uTex, uv, du1 * CX_WX_NEAR_GRAD, du2 * CX_WX_NEAR_GRAD).rgb, CX_WX_SOAK_LUMA));
                                }
                                float wxMicro = CxWxMicro(uWxMapP.x, uWxMapP.w, n1, wxFine, wxPoro);
                                float wxD = CxWetDepth(wxM) - wxMicro;
                                wxFilm = wxWetExp * wxFlat * CxWxStanding(CxWetDepth(wxM), wxMicro, uWxMapP.y);
                                // R5: the SHORELINE.
                                wxShore = wxWetExp * wxFlat * (1.0 - wxFilm)
                                        * smoothstep(-CX_WX_SHORE * uWxMapP.x, 0.0, wxD) * uWxRun.y;
                            }
                            else if (uWeather.z > 0.0)
                            {
                                float conc = clamp((1.0 - occl) * 1.5 + CxWeatherHollow(vWorld), 0.0, 1.0);
                                float m = conc * 0.5 + n1 * 0.6 + n2 * 0.15 - 0.2;
                                wxFilm = uWeather.z * wxFlat * wxWetExp * smoothstep(0.5 - uWeatherLook.z, 0.5 + uWeatherLook.z, m);
                            }
                        }
                        wxWet = clamp(max(wxWet, wxShore * wxWetAmt), 0.0, 1.0);
                        cxWxStand = wxFilm;
                    }
                    else if (wxWantSnow)
                    {
                        wxShel = CxWxOpenDrift(vWorld, Ng, 1.0, uSnowLook.z > 0.0);
                    }
                    bool wxMoved = false;
                    if (wxWantSnow && wxShel.x > 0.001)
                    {
                        float wxSlope = CxSnowSlope(up, wxGeoUp, uSnowLook.w, n1);
                        wxPile = uSnowLook.z > 0.0 ? smoothstep(0.0, 0.6, wxShel.y) * uSnowLook.z * up : 0.0;
                        wxDriftDir = wxShel.zw;
                        float wxBudget = CxSnowBudget(uWeather.y, wxShel.x, wxSlope, wxPile, uSnowLight.w, wxNz.z);
                        if (wxBudget > 0.005)
                        {
                            // Query surface micro-height only inside the transition band; above CX_SNOW_EDGE_HI, coverage is 1.
                            float wxSurfH = 0.5;
                            if (wxBudget < CX_SNOW_EDGE_HI)
                            {
                                if ((slots & CX_SLOT_HEIGHT) != 0) wxSurfH = surfH;
                                else if ((slots & CX_SLOT_AO) != 0) wxSurfH = orm.r;
                                else if (!CxPltOn(vDraw))
                                {
                                    wxSurfH = CxWxFineLum(dot(texel.rgb, CX_WX_SOAK_LUMA),
                                                          dot(textureGrad(uTex, uv, tapDx * CX_WX_NEAR_GRAD, tapDy * CX_WX_NEAR_GRAD).rgb, CX_WX_SOAK_LUMA));
                                }
                            }
                            vec2 wxSm = CxSnowMask(wxBudget, wxSurfH, n1, n2);
                            wxSnow = wxSm.x; wxThick = wxSm.y;
                            // Smooth, distance-faded, pixel-adaptive parallax relief without any edge cutoff seam.
                            if (uSnowPom.x > 0.0 && wxThick > 0.05 && up > 0.65 && vDepth < 22.0)
                            {
                                float pomFade = smoothstep(0.65, 0.90, up) * smoothstep(0.05, 0.55, wxThick) * (1.0 - smoothstep(10.0, 22.0, vDepth));
                                float amp = uSnowPom.x * wxThick * pomFade;
                                float vn = max(dot(V, Ng), 0.25);
                                vec2 pomOff = V.xy * (amp / vn);
                                float pomPx = length(pomOff) / max(wxPx, 1e-4);
                                if (pomPx <= 3.0)
                                {
                                    wxP = vWorld.xy + pomOff * CxSnowHeight(wxNz, uSnowLight.w, wxPile);
                                    wxMoved = true;
                                }
                                else
                                {
                                    vec2 top = vWorld.xy + pomOff;
                                    float pileTop = wxPile > 0.01 ? smoothstep(0.0, 0.6, CxWxDriftAt(vec3(top, vWorld.z)).x) * uSnowLook.z * up : wxPile;
                                    int steps = clamp(int(ceil(pomPx * 0.4)), 2, max(int(uSnowPom.y), 2));
                                    float fn = float(steps), prevH = 1.0, prevS = 1.0, s = 1.0;
                                    vec2 p = top;
                                    for (int i = 1; i <= steps; i++)
                                    {
                                        s = 1.0 - float(i) / fn;
                                        p = mix(vWorld.xy, top, s);
                                        float hs = CxSnowHeight(CxWxNoise(p, wxLod), uSnowLight.w, mix(wxPile, pileTop, s));
                                        if (s <= hs)
                                        {
                                            float t = (prevS - prevH) / max((prevS - prevH) - (s - hs), 1e-4);
                                            s = mix(prevS, s, t);
                                            break;
                                        }
                                        prevH = hs; prevS = s;
                                    }
                                    wxP = mix(vWorld.xy, top, s);
                                    wxPile = mix(wxPile, pileTop, s);
                                    wxMoved = true;
                                }
                            }
                            if (wxSnow > 0.0 && uWxRun.w > 0.0 && up > 0.5 && vDepth < 34.0)
                            {
                                wxTrack = CxTrack(wxP);
                                wxSnow *= 1.0 - CX_WX_TRACK_BARE * wxTrack.x;
                                wxThick *= 1.0 - CX_WX_TRACK_BARE * wxTrack.x;
                            }
                        }
                    }
                    if (wxSnow > 0.0)
                    {
                        vec4 wxNzP = wxMoved ? CxWxNoise(wxP, wxLod) : wxNz;
                        float wxH0 = CxSnowHeight(wxNzP, uSnowLight.w, wxPile);
                        vec2 wxG = vec2(0.0);
                        float wxBumpFade = smoothstep(45.0, 28.0, vDepth) * wxThick;
                        if (uSnowLook.y > 0.0 && wxBumpFade > 0.01)
                        {
                            float wxStep = max(0.04, wxPx * 0.75);
                            wxG = vec2(CxSnowHeight(CxWxNoise(wxP + vec2(wxStep, 0.0), wxLod), uSnowLight.w, wxPile) - wxH0,
                                       CxSnowHeight(CxWxNoise(wxP + vec2(0.0, wxStep), wxLod), uSnowLight.w, wxPile) - wxH0)
                                * (0.10 / wxStep);
                        }
                        albedo = mix(albedo, CxSnowTint(uWeatherLook.y, wxH0, wxPile), wxSnow);
                        rough = mix(rough, 0.62, wxSnow); spec = mix(spec, 0.045, wxSnow);
                        cxFresnel = max(cxFresnel, wxSnow * 0.35);
                        occl *= mix(1.0, 0.88 + 0.14 * wxH0, wxBumpFade * uSnowLook.y);
                        if (wxWantWet) wxPoro = CxWxPoroOf(rough, spec, metal, wxLum, true);
                        vec2 wxLean = vec2(dot(uCoverVp[0].xy, wxDriftDir), dot(uCoverVp[1].xy, wxDriftDir));
                        wxLean = length(wxLean) > 1e-5 ? normalize(wxLean) : vec2(0.0);
                        N = normalize(mix(N, Ng, wxThick * 0.72) - vec3(wxG * (uSnowLook.y * 3.0 * wxBumpFade), 0.0) - vec3(wxLean * (wxPile * 0.8 * wxSnow), 0.0));
                        if (wxTrack.x > 0.0)
                        {
                            N = normalize(N + vec3(wxTrack.yz * (CX_WX_TRACK_DENT * wxSnow), 0.0));
                            albedo *= 1.0 - CX_WX_TRACK_DARK * wxTrack.x * wxSnow;
                        }
                    }
                    if (wxWet > 0.0)
                    {
                        albedo = CxWetSoak(albedo, uWeatherLook.x * wxPoro * wxWet);
                        rough = max(mix(rough, rough * mix(0.6, CX_WX_PORO_ROUGH, wxPoro), wxWet), min(rough, uLightOcc.y));
                    }
                    if (wxFilm > 0.0)
                    {
                        vec3 wxLook = CxWxFilmLook(wxFilm, wxLum, wxRough0, wxKnown, max(uWeatherLook.w, CX_ALPHA_MIN));
                        wxFilm = wxLook.x;
                        wxFilmRough = wxLook.y;
                        wxFilmRough = mix(wxFilmRough, max(wxFilmRough, CX_WX_FILM_FAR_A), smoothstep(CX_WX_FILM_FAR_M.x, CX_WX_FILM_FAR_M.y, vDepth));
                        N = normalize(mix(N, Ng, wxLook.z));
                        albedo = CxWetSoak(albedo, uWeatherLook.x * wxFilm);
                    }
                    if (uCoverLayer.w > 0.0 && wxFilm > 0.0 && up > 0.9)
                    {
                        float wxRing, wxAmp = wxWetExp * wxFilm;
                        N = normalize(N + vec3(CxWeatherRipple(vWorld.xy, uCoverLayer.w, wxPx, wxRing) * wxAmp, 0.0));
                        wxFilmRough = CxWeatherRippleRough(wxFilmRough, wxRing, wxAmp, uCoverLayer.w);
                    }
                }
            }
