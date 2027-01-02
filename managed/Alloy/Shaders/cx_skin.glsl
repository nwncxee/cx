// Light in skin (docs/shader-overrides.md: cxSkin, cxSkinSoftness, cxThinness). It goes in, spreads and comes out a little way
// off, red the furthest. So the soft light that every surface has round its terminator (uSss, a grey one) reaches further in red
// than in blue on skin, and a thin part, an ear or a nostril, glows from a light behind it. Both come from N.L and the pixel's own
// three numbers: there is no blur pass, and no curvature is guessed from screen derivatives.
// It is a walk of its own over the lights, which only a pixel of skin takes: the walk that lights everything carries nothing for it.
#ifndef CX_SKIN_GLSL
#define CX_SKIN_GLSL
/// How far each colour spreads past the terminator at softness 1, in units of the grey term's own reach (uSss.x).
const vec3 CX_SKIN_WRAP = vec3(4.0, 2.0, 0.8);
/// What is left of white light that has crossed a thin part.
const vec3 CX_SKIN_THROUGH = vec3(1.0, 0.35, 0.2);
/// The N.L from which a surface is lit from in front alone. Under it the shadow maps hold the surface itself as the blocker.
const float CX_SKIN_TURN = 0.2;
/// World units. What counts as a thin part; and a body's own depth, for the lookup of a point that has turned from the light: on a
/// round part of radius r it lies 2 r sin behind the lit side.
const float CX_SKIN_THIN = 0.03, CX_SKIN_BODY = 0.3;

/// Is this pixel lit as skin? Not under the engine's own model (light.brdf 0), which has no such thing, nor with light.sss at 0.
bool CxSkinOn() { return cxKind == CX_GB_LAYER_SKIN && cxKindOwn.x > 0.0 && uSss.y > 0.0 && uMaterial.x > 0.5; }

/// The reach of each colour past the terminator, as a cosine.
vec3 CxSkinWrap() { return min(CX_SKIN_WRAP * (uSss.x * cxKindOwn.y), vec3(1.0)); }

/// The grey term with a reach for each colour. Over a whole sphere every one of them sends back what the grey one does.
vec3 CxSkinSoft(float ndl, vec3 wrap)
{
    float was = 1.0 + uSss.x;
    vec3 now = 1.0 + wrap;
    return max(ndl + wrap, vec3(0.0)) * (was * was * uSss.y) / (now * now);
}

/// How near the light the shadow of a point is asked that has turned from it: past the part itself, and no further, or a light
/// would show through a wall that the part stands at.
float CxSkinDepth(float ndl) { return CX_SKIN_THIN + CX_SKIN_BODY * clamp(-ndl, 0.0, 1.0); }

/// The part of the normal that lies across the light's way. A tap is as wide as the map's texels, and by a part's outline it would
/// take in the lit side, which lies nearer the light than any depth steps past: so it moves that way, off the part. Never back from
/// the light. What comes through a thin part is asked without it: past a head's outline its back would catch the light.
vec3 CxSkinAside(vec3 N, vec3 L) { return N - L * dot(N, L); }

/// Is the way from the light in <paramref name="slot"/> open up to <paramref name="depth"/> before the point? One tap of each
/// map, a texel of the coarser one aside. `N` 0 asks at the point itself.
float CxSkinOpen(int slot, vec3 worldPos, vec3 N, float depth)
{
    vec4 L = uLocalLight[slot];
    vec3 d = worldPos - L.xyz;
    float far = L.w, near = uLocalPlane.x, pg = uLocalDynPage[slot], dnear = pg > 0.5 ? CxDynNear(slot) : near;
    float m = max(max(abs(d.x), abs(d.y)), abs(d.z));
    if (far <= near || m >= far) return 1.0;
    d += CxSkinAside(N, normalize(d)) * (2.0 * m * max(uLocalPlane.y, pg > 0.5 ? 1.0 / float(textureSize(uLocalDynShadow, 0).x) : 0.0));
    m = max(max(abs(d.x), abs(d.y)), abs(d.z));
    m = min(m * (1.0 - depth * inversesqrt(max(dot(d, d), 1e-8))) - CX_LOCAL_BIAS, far);
    if (m <= dnear) return 1.0;
    float v = m > near ? texture(uLocalShadow, vec4(d, float(slot)), far / (far - near) * (1.0 - near / m)) : 1.0;
    return pg > 0.5 ? min(v, texture(uLocalDynShadow, vec4(d, pg - 1.0), far / (far - dnear) * (1.0 - dnear / m))) : v;
}

/// Do the light's maps hold the part itself? A creature is on its page alone, and a light short of one would shine through the
/// whole of it. With no page, the still cube answers for a part that never moves: it is in it, or just behind what is.
float CxSkinHeld(int slot, vec3 worldPos)
{
    return uLocalDynPage[slot] > 0.5 ? 1.0 : 1.0 - CxSkinOpen(slot, worldPos, vec3(0.0), -CX_SKIN_THIN - CX_LOCAL_BIAS);
}

/// The light of one lamp with a shadow cube on the side that is turned from it: the soft term's tail and what comes through.
/// <paramref name="own"/> is how far the lamp keeps its tap (CxSkinLamps): at 0 it counts as behind a wall.
vec3 CxSkinBehind(int slot, vec3 soft, vec3 thin, float ndl, float own, vec3 worldPos, vec3 N, float dfade)
{
    vec3 lit = vec3(0.0);
    if (soft != vec3(0.0))
    {
        float v = mix(1.0, CxSkinOpen(slot, worldPos, N, CxSkinDepth(ndl)), uLocalFade[slot]) * own;
        lit = soft * mix(1.0, mix(uLocalFloor, 1.0, v), dfade);
    }
    float through = own * dfade * uLocalFade[slot];
    if (thin != vec3(0.0) && through > 0.0)
        lit += thin * (through * CxSkinOpen(slot, worldPos, vec3(0.0), CX_SKIN_THIN) * CxSkinHeld(slot, worldPos));
    return lit;
}

/// The visibility the walk gave the light in <paramref name="slot"/>, distance fade and all, for the side that faces it.
float CxSkinSeen(int slot, vec3 worldPos, vec3 N, float ndl, float onMover, float viewDepth, float dfade)
{
#ifdef CX_SHADOW_SOURCE
    bool have; float v = CxShadowFetch(slot, have);
#ifdef CX_SH_INLOOP
    if (!have && (cxShMiss > 0.0 || uShBudget <= 0.0)) v = CxLocalShadowQ(slot, worldPos, N, ndl, onMover, viewDepth, false);
#endif
    return mix(1.0, v, dfade);
#else
    return slot == cxWalkSlot.x ? cxWalkSh.x : slot == cxWalkSlot.y ? cxWalkSh.y
         : cxWalkAll ? mix(1.0, CxLocalShadowQ(slot, worldPos, N, ndl, onMover, viewDepth, false), dfade) : 1.0;
#endif
}

/// Skin's own light from the lamps, in place of the grey term's share that the walk left out (cxLeak): call it after the walk and
/// add it to what that answered. On the side turned from the lamps the two strongest with a cube are looked up from past the part
/// itself; any other with a cube counts as behind a wall, or a torch in the next room would redden a cheek.
vec3 CxSkinLamps(vec3 worldPos, vec3 N, float viewDepth, float onMover, float baked)
{
    uint cl = CxCluster(viewDepth), n = baked > 0.5 ? CxListLive(cl) : CxListWalk(cl);
    vec3 wrap = CxSkinWrap();
    float dfade = (uLocalPcss.w > 0.0 ? 1.0 - smoothstep(uLocalPcss.w * 0.75, uLocalPcss.w, viewDepth) : 1.0) * cxRecvShadow;
    bool rel = uRelevance.x > 0.0 || uFullModel > 0.0;
    float top = rel ? 1.0 / max(CxListBrightest(cl, worldPos), 1e-8) : 0.0;
    vec3 acc = vec3(0.0), rest = vec3(0.0), aSoft = vec3(0.0), aThin = vec3(0.0), bSoft = vec3(0.0), bThin = vec3(0.0);
    float la = 0.0, lb = 0.0, lc = 0.0, aNdl = 0.0, bNdl = 0.0;
    int sa = -1, sb = -1;
    for (uint k = 0u; k < n; k++)
    {
        uint li = CxListIdx(cl, k);
        vec4 pr = uLights[li * 2u], cs = uLights[li * 2u + 1u];
        int w = int(cs.w), slot = CxLightSlot(w);
        // an ambient-class light has no side, and the pages hold a baked surface's still lights with the grey term in them
        if (slot == -2 || (baked > 0.5 && CxLightIsStatic(w))) continue;
        // the walk's own weights for a faint light (light.relevance, light.fullmodel), so that a light leaves both at once
        float share = rel ? CxLightImportance(li, worldPos) * top : 1.0;
        float relW = uRelevance.x > 0.0 ? smoothstep(uRelevance.x, uRelevance.y, share) : 1.0;
        if (relW <= 0.0) continue;
        cxLod = uFullModel > 0.0 ? smoothstep(uFullModel * 0.5, uFullModel, share) : 1.0;
        vec3 c, L; float att, f2, ndl, ndlWrap;
        if (!CxPointLight(pr, cs.rgb, worldPos, N, c, L, att, f2, ndl, ndlWrap)) continue;
        if (uBorderColor.w > 0.0) c *= CxLightFarFade(viewDepth, pr.w, min(uReach > 0.0 ? uReach * uReach : 1.0, CxReachCut(abs(c))));
        c *= att * relW;
        vec3 soft = c * CxSkinSoft(ndl, wrap) * cxLod;
        vec3 thin = max(c, vec3(0.0)) * CX_SKIN_THROUGH * (cxKindOwn.z * max(-ndl, 0.0));
        if (slot < 0 || slot >= uLocalCubes || dfade <= 0.0) { acc += soft; continue; }   // no map to say that anything comes through
        float front = smoothstep(0.0, CX_SKIN_TURN, ndl);
        if (front > 0.0) acc += soft * (front * mix(uLocalFloor, 1.0, CxSkinSeen(slot, worldPos, N, ndl, onMover, viewDepth, dfade)));
        soft *= 1.0 - front;
        float l = dot(abs(soft) + thin, vec3(0.2126, 0.7152, 0.0722));
        if (!(l > 0.0)) continue;
        if (l > la)
        {
            rest += bSoft; lc = lb;
            bSoft = aSoft; bThin = aThin; lb = la; sb = sa; bNdl = aNdl;
            aSoft = soft; aThin = thin; la = l; sa = slot; aNdl = ndl;
        }
        else if (l > lb) { rest += bSoft; lc = lb; bSoft = soft; bThin = thin; lb = l; sb = slot; bNdl = ndl; }
        else { rest += soft; lc = max(lc, l); }
    }
    cxLod = 1.0;
    acc += rest * mix(1.0, uLocalFloor, dfade);
    if (sa >= 0) acc += CxSkinBehind(sa, aSoft, aThin, aNdl, 1.0, worldPos, N, dfade);
    // the second lamp's tap fades in over the third's strength, so that no edge shows where the two change places
    if (sb >= 0) acc += CxSkinBehind(sb, bSoft, bThin, bNdl, clamp((lb - lc) * 4.0 / max(lb, 1e-8), 0.0, 1.0), worldPos, N, dfade);
    return acc * (cxKindOwn.x * uDayDim);
}
#endif
