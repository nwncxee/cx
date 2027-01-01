// The blade vertex main: a quadratic Bezier (root, bend, tip) swept across a tapering width, for each blade of a tuft.

// A tuft's own numbers. The reach of its roots over its height; how far its light is the ground's rather than each
// blade's, so that it shades as one plant; and every third blade or so low and broad, which is what covers the soil.
const float CX_TUFT_REACH = 0.11, CX_TUFT_UP = 0.65, CX_TUFT_BROAD = 2.4;

float CxTuftRnd(uint x)
{
    x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16;
    return float(x >> 8) * (1.0 / 16777216.0);
}

// The blade's curve: a quadratic Bezier over (root, bend, tip) whose tip comes DOWN as the blade leans
// rather than stretching away from it, plus the tangent along it. One text, so last frame's blade is this
// same shape under last frame's lean.
vec3 CxBladeCurve(vec3 root, vec2 lean, float h, float press, float t, out vec3 T)
{
    float ll = min(length(lean), h * 0.95);
    lean = ll > 0.0 ? normalize(lean) * ll : lean;
    vec3 p0 = root, p2 = root + vec3(lean, sqrt(max(h * h - ll * ll, 0.0)) * (1.0 - press));
    vec3 p1 = root + vec3(lean * 0.3, (p2.z - root.z) * 0.65);
    float u = 1.0 - t;
    T = normalize(2.0 * u * (p1 - p0) + 2.0 * t * (p2 - p1) + vec3(0.0, 0.0, 1e-4));
    return u * u * p0 + 2.0 * t * u * p1 + t * t * p2;
}

#ifdef CX_GRASS_FAR
// The colour of a far blade at height `t` seen along `V`: cx_gblade_fmain's terms, over the light its tuft took.
vec3 CxTuftLit(uint rec, float t, vec3 V)
{
    uint w4 = uTuftIn[rec + 4u];
    vec3 light = vec3(unpackHalf2x16(uTuftIn[rec + 3u]), unpackHalf2x16(w4).x);
    vec2 wx = unpackUnorm4x8(w4).zw;   // how wet, how open to snow
    vec3 albedo = CxLinear(t < 0.5 ? vColRoot : vColTip);
    if (uSnow.y > 0.0)
    {
        float lum = dot(albedo, vec3(0.3, 0.59, 0.11));
        albedo = mix(albedo, lum * vec3(1.15, 0.95, 0.6), uSnow.y * mix(0.35, 1.0, wx.y) * 0.8);
        albedo = mix(albedo, vec3(0.88, 0.91, 0.96), uSnow.y * wx.y * smoothstep(0.45, 0.9, t) * 0.85);
    }
    if (wx.x > 0.0) albedo = CxWetSoak(albedo, uLook.w * wx.x * CX_WX_LEAF_SOAK);
    // a triangle runs straight from root to tip where the shade between the stalks lets go sooner
    float ao = mix(1.0 - uRootAo, 1.0, max(t, 0.35));
    float wrap = clamp((dot(vNrm, uAreaDir) + 0.3) / 1.3, 0.0, 1.0);
    float back = pow(clamp(dot(-V, uAreaDir), 0.0, 1.0), 4.0) * uLook.x * (0.35 + 0.65 * t);
    float sheen = pow(clamp(dot(vNrm, normalize(uAreaDir + V)), 0.0, 1.0), 40.0) * uLook.y * t;
    vec3 lit = albedo * (light * ao + uAreaDiffuse * vSun * (wrap * ao + back) * vMatDif) + uAreaDiffuse * vSun * sheen;
    vec4 fog = unpackUnorm4x8(uTuftIn[rec + 5u]);
    if (fog.w > 0.0) lit = CxLinear(mix(pow(max(lit, vec3(0.0)), vec3(1.0 / $SRGB$)), fog.rgb, fog.w));
    vec4 vol = vec4(unpackHalf2x16(uTuftIn[rec + 6u]), unpackHalf2x16(uTuftIn[rec + 7u]));
    return lit * vol.w + vol.rgb;
}
#endif

void main()
{
    vLight = vec3(0.0);
    vSun = 1.0;
    vec3 root = iPos.xyz;
    float dist = distance(uEyePos, root);
    vDist = dist;
    vFade = iNrm.w;

    uint pairs = uint(max(uSegments, 1)), per = 2u * pairs + 3u, vid = uint(gl_VertexID), blade;
    if (pairs == 1u) { blade = vid / 3u; vid %= 3u; }
    else { blade = vid / per; vid = uint(clamp(int(vid % per) - 1, 0, int(per) - 3)); }
    float t = min(float(vid >> 1u) / float(pairs), 1.0);
    float side = vid >= 2u * pairs ? 0.0 : ((vid & 1u) == 0u ? -1.0 : 1.0);
    vRoot = t;

    uint rec = uint(gl_BaseInstance + gl_InstanceID) * CX_TUFT_RECV;
    vec4 felt = unpackUnorm4x8(uTuftIn[rec + 1u]);
    // the far ladder's survivors stand in for what it dropped: wider, taller. A tuft loses its own blades first, the
    // last of them narrowing away, and only then does the scatter drop tufts whole.
    float kv = CxGrassKeep(dist), kt = min(kv * uTuftKeep, 1.0);
    float n = float(max(uBlades, 1)), stands = clamp(n * kv / kt - float(blade), 0.0, 1.0);
    if (stands <= 0.0 && blade > 0u || uCast == 0 && felt.w > 0.5)
    {
        vWorld = root; vNrm = iNrm.xyz; vLookDown = 0.0; vDepth = 1.0;
        vColRoot = vColMid = vColTip = vMatDif = vMatAmb = vec3(0.0);
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
#ifdef CX_MOTION
        vCur = vPrev = gl_Position;
#endif
        return;
    }
    uint mat = uint(iParam.y + 0.5) >> 2u, cell = uint(iParam.y + 0.5) & 3u;
    vec4 rootRamp = CxGrassMat(mat, 4 + int(cell) * 3);
    vColRoot = rootRamp.rgb;
    vColMid = CxGrassMat(mat, 5 + int(cell) * 3).rgb;
    vColTip = CxGrassMat(mat, 6 + int(cell) * 3).rgb;
    vMatDif = CxGrassMat(mat, 2).rgb;
    vMatAmb = CxGrassMat(mat, 3).rgb;
    // the blade's own place in the tuft: the golden angle spreads any number of them evenly, each leaning away from the
    // middle, the outer ones shorter and further over
    uint own = floatBitsToUint(root.x) * 73856093u ^ floatBitsToUint(root.y) * 19349663u ^ blade * 83492791u;
    float r0 = CxTuftRnd(own), r1 = CxTuftRnd(own ^ 0x9e3779b9u);
    float turn = iPos.w + float(blade) * 2.3999632 + (r0 - 0.5) * 0.9, reach = sqrt((float(blade) + 0.5) / n);
    vec2 away = vec2(cos(turn), sin(turn));
    bool broad = (blade * 3u) % 8u < 3u;
    vec3 middle = root;
#ifndef CX_GRASS_UNLIT
    // The grass takes the colour of the ground it stands on, and keeps the art's own light and dark from root to tip: the
    // tile's texture was painted to be seen, and a field in another green covers it up.
    vec4 terrain = unpackUnorm4x8(uTuftIn[rec]);
    const vec3 luma = vec3(0.3, 0.59, 0.11);
    float mid = max(dot(vColMid, luma), 0.02);
    // a patch and a tuft lighter or darker than the next, the low broad blades in the shade of the others
    float tone = (0.9 + 0.2 * iParam.z) * (0.94 + 0.12 * CxTuftRnd(own ^ blade * 83492791u)) * (broad ? 0.88 : 1.0);
    vColRoot = tone * mix(vColRoot, terrain.rgb * clamp(dot(vColRoot, luma) / mid, 0.6, 1.5), terrain.w);
    vColMid = tone * mix(vColMid, terrain.rgb, terrain.w);
    vColTip = tone * mix(vColTip, terrain.rgb * clamp(dot(vColTip, luma) / mid, 0.6, 1.5), terrain.w);
    vMatDif = mix(vMatDif, vec3(1.0), terrain.w);
    vMatAmb = mix(vMatAmb, vec3(1.0), terrain.w);
    vSun = felt.x;
#endif
    vLookDown = smoothstep(0.02, 0.12, (uEyePos.z - root.z) / max(distance(uEyePos.xy, root.xy), 0.001));

    // the art's own blade length, not the card's: a card's tallest blade reaches its top, the tuft's mean does not
    float len = iParam.x * max(rootRamp.w, 0.2);
    float widen = pow(kv, -uLod.z) * stands * (broad ? CX_TUFT_BROAD : 1.15);
    // snow: what stands in it is hidden by the ground it lies on, and the rest is beaten down a little under the weight
    float buried = iParam.y - floor(iParam.y + 0.5);
    float h = len * pow(kv, -uLod.w) * (1.0 - min(buried * 2.5, 0.25)) * (1.15 - 0.35 * reach) * (broad ? 0.72 : 0.95 + 0.3 * r1);
    if (uGroundOn == 0) h *= iNrm.w;
    if (uCast != 0) widen *= uCastWidth;
    vec2 out2 = away * reach * iParam.x * CX_TUFT_REACH * pow(kt, -uLod.z);
    root += vec3(out2, -dot(iNrm.xy, out2) / max(iNrm.z, 0.3) - buried);
    vec3 across = vec3(-away.y, away.x, 0.0);
    // the facing turned toward the eye, so the lit side of a two-sided strip is the side you see
    vec2 face = dot(away, uEyePos.xy - root.xy) < 0.0 ? -away : away;

    // rest curvature: a blade leans off its root and droops toward the tip, by its own bend jitter
    float bend = iParam.w + (r1 - 0.5) * 0.4;
    vec2 lean = away * h * (0.1 + 0.5 * reach + 0.25 * (bend - 0.7)) * (broad ? 1.25 : 1.0);
    vec2 dir = uAreaWind.xy;
    float mag = length(dir);
    if (mag < 1e-4) { dir = vec2(0.7071, 0.7071); mag = 0.35; } else dir /= mag;
    float tw = CxClock() * uWindSpeed, phase = dot(middle.xy, vec2(0.21, 0.17));
    // the gust this blade takes, and the same scale last frame's sway takes
    float gust = clamp(bend * mag * uWindGain, 0.0, 1.0) * 0.45 * h;
    float sway = CxGrassSway(tw, phase);
    vec2 gCur = CxAirGrassGust(middle.xy, uAirGust) * (0.42 * h * bend * felt.z);
    lean += dir * sway * gust + gCur + unpackHalf2x16(uTuftIn[rec + 2u]) * h;
    float press = felt.y;
    vec3 T;
    vec3 P = CxBladeCurve(root, lean, h, press, t, T);
    float u = 1.0 - t;

    // wider when seen edge-on, so a blade never thins to a sub-pixel sliver that TAA has to rebuild
    vec3 V = normalize(uEyePos - P);
    float edgeOn = 1.0 - abs(dot(V.xy, face));
    float width = len * uWidth * widen * pow(u, 0.7) * (1.0 + 1.5 * edgeOn * edgeOn);
    P += across * side * width * 0.5;

    // the rounded normal: the strip's own normal tilted across its width (Tsushima's trick), so a flat blade
    // shades as a stalk with a lit and a shaded side. Most of the light is the tuft's, though, a mound over the ground's
    // own normal: lit each by itself, neighbouring blades flicker between light and dark and none belongs to another.
    vec3 nb = normalize(cross(across, T));
    if (dot(nb.xy, face) < 0.0) nb = -nb;
    vec3 N = normalize(nb + across * side * 0.6);
    vec3 mound = normalize(iNrm.xyz + vec3(away * reach * 0.45, 0.0));
    N = normalize(mix(N, mound, max(CX_TUFT_UP, smoothstep(uLod.x * 0.5, uLod.x, dist))));

    vWorld = P;
    vNrm = N;
    gl_Position = uVP * vec4(P, 1.0);
    vDepth = gl_Position.w;
#ifdef CX_MOTION
    // CX-48: last frame's blade -- the same sway at last frame's clock through the same curve, over this
    // frame's width and this frame's push field (which is not kept from frame to frame).
    vec2 gPrev = CxAirGrassGust(middle.xy, uAirGustPrev) * (0.42 * h * bend * felt.z);
    vec2 leanPrev = lean + dir * (CxGrassSway(CxPrevClock() * uWindSpeed, phase) - sway) * gust
                  + (gPrev - gCur) + unpackHalf2x16(uTuftIn[rec + 3u]) * h;
    vec3 Tprev;
    vec3 Pprev = CxBladeCurve(root, leanPrev, h, press, t, Tprev) + across * side * width * 0.5;
    vCur = gl_Position;
    vPrev = uPrevVP * vec4(Pprev, 1.0);
#endif
    // A depth or velocity stage never reads vLight and compiles the rig out: NVIDIA's pipeline compiler
    // crashes eliminating this loop as dead once the fragment half leaves its output unread.
#ifdef CX_GRASS_FAR
    vLight = CxTuftLit(rec, t, V);
#elif !defined(CX_GRASS_UNLIT)
    if (uVLit != 0)
    {
        cxClusterXY = (gl_Position.xy / max(gl_Position.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
        // Grass blades keep unshadowed clustered diffuse and fragment sun shadows, skipping per-vertex shadow-cube taps.
        cxRecvShadow = 0.0;
        vLight = uLit != 0 ? CxClusteredDiffuse(vWorld, vNrm, vDepth) : vec3(0.0);
    }
#endif
}
