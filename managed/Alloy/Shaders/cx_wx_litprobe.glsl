            if (wxSnow > 0.0)
            {
                // scatter: the terminator wraps past the sun-facing edge without blowing out sunlit mound relief
                const vec3 wxLuma = vec3(0.2126, 0.7152, 0.0722);
                vec3 wxSkyCol = max(mix(vec3(dot(uFogSkyColor, wxLuma)), uFogSkyColor, 1.20), vec3(0.0));
#ifndef CX_DEFERRED_SUN
                float wxWrap = max(dot(N, uAreaDir) + uSnowLight.x, 0.0) / (1.0 + uSnowLight.x);
                diffuse += uAreaDiffuse * sunVis * (wxWrap * (1.0 - sunRaw * 0.5)) * (uSnowLight.x * 0.75 * wxSnow);
                // the sky fills the shade with alpine blue -- luminance-clamped against sunlit snow so cast
                // shadows keep clean contrast and never wash out
                vec3 wxFill = wxSkyCol * (uSnowLight.y * occl);
                wxFill *= min(1.0, dot(uAreaDiffuse * matDiffuse, wxLuma) * sunNdl * dirOcc / max(dot(wxFill, wxLuma), 1e-4));
                ambient += wxFill * (1.0 - sunVis) * wxSnow;
#endif
                // grazing powder rim: plush edge scatter on drifted crests and slopes
                float wxRim = pow(clamp(1.0 - NoV, 0.0, 1.0), 3.5) * wxSnow * wxThick;
                if (wxRim > 0.001)
                {
#ifndef CX_DEFERRED_SUN
                    diffuse += uAreaDiffuse * (sunVis * 0.16 * wxRim);
#endif
                    ambient += wxSkyCol * (0.06 * occl * wxRim * uSnowLight.y);
                }
                // sparkle: jittered circular crystal glints under direct sun/torch light only (never ambient dust)
                if (uSnowLook.x > 0.0)
                {
#ifdef CX_DEFERRED_SUN
                    vec3 wxSparkLit = point * 0.85;
#else
                    vec3 wxSparkLit = uAreaDiffuse * sunVis + point * 0.85;
#endif
                    if (dot(wxSparkLit, wxSparkLit) > 1e-6)
                    {
                        float wxGl = CxSnowSparkle(vWorld, N, V, uAreaDir, wxPx);
                        if (wxGl > 0.0)
                            specLight += wxSparkLit * (wxGl * uSnowLook.x * wxSnow * 6.5);
                    }
                }
            }
