// What the light rig at a lit particle's vertex makes of its colour. Untinted emitters draw unlit in stock,
// so 1.0 is their floor (a dark area leaves them at authored brightness and light past 1 brightens and tints).
// Emitters with m_isTinted (e.g. fx_step_dust, smoke, debris) take scene lighting in stock via
// LightManager::GetEmitterLighting, so they take the full light rig down to 0 and darken naturally at night
// and in shadows instead of glowing at full brightness.
vec3 CxPartLight(vec3 rig, bool tinted)
{
    return tinted ? CxLitFloor(rig) : max(rig, vec3(1.0));
}


vec3 CxSafeNorm(vec3 v)
{
    float l = dot(v, v);
    return l > 0.0 ? v * inversesqrt(l) : vec3(0.0);
}

void main()
{
    int corner = gl_VertexID % 6;
    CxParticle p = particles[partIdx[gl_VertexID / 6]];

    // (A, B, C, C, B, D) as sign pairs: sx picks the right axis, sy picks the up axis AND which
    // end of a stretched pair the vertex sits on.
    const vec2 SIGNS[6] = vec2[6](vec2( 1.0,  1.0), vec2(-1.0,  1.0), vec2( 1.0, -1.0),
                                  vec2( 1.0, -1.0), vec2(-1.0,  1.0), vec2(-1.0, -1.0));
    vec2 sg = SIGNS[corner];
    bool near = sg.y > 0.0;

    vec3 base = near ? p.posCol.xyz : p.farColFar.xyz;
    vec3 world = base + sg.x * p.rightSoft.xyz + sg.y * p.upType.xyz;

    vec3 rn = CxSafeNorm(p.rightSoft.xyz);
    vec3 un = CxSafeNorm(p.upType.xyz);
    vec3 facing = CxSafeNorm(uEye - p.centre.xyz);

    vColor = unpackUnorm4x8(floatBitsToUint(near ? p.posCol.w : p.farColFar.w));
    vUv = vec2(sg.x > 0.0 ? p.uv.y : p.uv.x, near ? p.uv.w : p.uv.z);
    vWorld = world;
    vNrm = CxSafeNorm(sg.x * rn + sg.y * un + facing);
    vSoft = p.rightSoft.w;
    vType = int(p.upType.w);
#ifdef CX_EFFECT
    vFx = p.fx;
    vCell = p.uv;
    vNext = unpackUnorm2x16(floatBitsToUint(p.prev.w));
    vBall = vec4(p.centre.xyz, length(p.rightSoft.xyz));
    vSun = vec3(0.0);
    vRoom = vec3(1.0);
    if (uFxVolume.x > 0.0)
    {
        // a card across the front of the ball, wide enough for its outline; with the eye in the ball, one right before the eye
        vec3 to = p.centre.xyz - uEye;
        float dist = length(to), front = max(dist - vBall.w, 0.15);
        vec3 fwd = dist > 1e-3 ? to / dist : -vec3(uView[0][2], uView[1][2], uView[2][2]);
        float reach = dist > vBall.w * 1.02 ? front * vBall.w / sqrt(dist * dist - vBall.w * vBall.w) : front * 5.0;
        vec3 side = normalize(cross(fwd, abs(fwd.z) < 0.99 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
        world = uEye + fwd * front + (sg.x * side + sg.y * cross(side, fwd)) * min(reach, front * 5.0);
        vWorld = world;
    }
#endif
    vec4 vp = uView * vec4(world, 1.0);
    vViewZ = -vp.z;
    gl_Position = uProj * vp;

#ifdef CX_MOTION
    // CX-48: the velocity arm. The whole quad moves by its centre's own step -- which is what the stretched
    // and linked types do too, whose far end is another point entirely -- so the previous corner is this
    // corner translated back. The size and the facing basis are this frame's.
    vCur = gl_Position;
    vPrev = uPrevVP * vec4(world - (p.centre.xyz - p.prev.xyz), 1.0);
    return;
#endif

    // #148's terms, the ones grass runs, on the hemispherical billboard normal -- per vertex (#336).
    // Only the alpha-blended class is lit: smoke, dust and fog are media a torch should pick out,
    // while additive and punch-through emit their own light and were never lit in vanilla either.
    vLight = vec3(1.0);
    if (uLit != 0)
    {
        // The cluster is the particle CENTRE's, for all six corners: a quad at the camera has corners
        // behind the eye and off the screen, and a corner clamped to an edge tile reads a different
        // light list from its neighbours -- a vertex popping dark as the smoke drifts, i.e. flicker.
        vec4 cv = uView * vec4(p.centre.xyz, 1.0);
        vec4 cc = uProj * cv;
        cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
        float ndl = clamp(dot(vNrm, uAreaDir), 0.0, 1.0);
        vec3 sun = uAreaDiffuse * (ndl * CxSunShadow(world, vNrm, ndl, ndl));
        vec3 point = CxClusteredDiffuse(world, vNrm, max(-cv.z, 1e-3));
        // the 0.15 floor and the sun-facing wrap, as every other owned stage runs them (a content
        // lighting fork's term; stock's ambient is flat)
#ifdef CX_EFFECT
        // what glows is a term of its own there, so what covers is a body in the room like any other
        const bool tinted = true;
#else
        bool tinted = p.centre.w > 0.5;
#endif
        vLight = CxPartLight(uAreaAmbient * mix(0.15, 1.0, ndl) + sun + point, tinted);
#ifdef CX_EFFECT
        if (uFxVolume.x > 0.0)
        {
            // each step through the ball works out how much of either reaches it
            vSun = uAreaDiffuse * CxSunShadow(p.centre.xyz, uAreaDir, 1.0, 1.0);
            vRoom = CxLitFloor(uAreaAmbient + CxClusteredDiffuse(p.centre.xyz, facing, max(-cv.z, 1e-3)));
        }
#endif
    }
}
