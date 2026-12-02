            if (wxSnow > 0.0)
            {
                // scatter: the terminator wraps past the sun-facing edge without blowing out sunlit mound relief
                float wxWrap = max(dot(N, uAreaDir) + uSnowLight.x, 0.0) / (1.0 + uSnowLight.x);
                diffuse += uAreaDiffuse * sunVis * (wxWrap * (1.0 - sunRaw * 0.5)) * (uSnowLight.x * 0.75 * wxSnow);
                // the sky fills the shade: what makes a snow shadow blue -- never brighter than the sun it stands
                // in for, or a pale fog sky under a low sun draws the shadow lighter than the lit snow beside it
                vec3 wxFill = uFogSkyColor * (uSnowLight.y * occl);
                const vec3 wxLuma = vec3(0.2126, 0.7152, 0.0722);
                wxFill *= min(1.0, dot(uAreaDiffuse * matDiffuse, wxLuma) * sunNdl * dirOcc / max(dot(wxFill, wxLuma), 1e-4));
                ambient += wxFill * (1.0 - sunVis) * wxSnow;
                // sparkle: smooth micro-facet glints faded by pixel footprint so distant snow never crawls
                if (uSnowLook.x > 0.0)
                {
                    float wxGl = CxSnowSparkle(vWorld, N, V, uAreaDir, wxPx);
                    if (wxGl > 0.0)
                        specLight += (uAreaDiffuse * sunVis + point * 0.75 + uAreaAmbient * 0.15) * (wxGl * uSnowLook.x * wxSnow * 5.0);
                }
            }
