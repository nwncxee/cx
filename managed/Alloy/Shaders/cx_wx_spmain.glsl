// CX-102: the splash. One instanced quad per crown part, placed where the rain actually lands -- the cover
// map is an orthographic depth view along the fall vector, so its depth over a point IS the first surface
// the rain reaches there: a roof, a ledge, a wall top, the ground, and never anything under shelter. The
// owner's complaint was that impacts only showed where a puddle happened to be reflecting a light; this
// draws them wherever rain falls, lit like the drops and independent of any reflection.
// When uSplashPre != 0 (cx_splash_cs compute pre-pass), landing, visibility, wetness map lookup, sky and
// lighting come pre-evaluated once per crown from uSplashIn; otherwise the per-vertex fallback path runs.

#include "cx_wx_spland.glsl"

/// The water standing where a crown lands at `p`, as the deferred twin recorded it under that pixel; 0 off screen or
/// when this frame recorded none. Used only in the non-compute fallback path.
float CxSplashStanding(vec3 p)
{
    if (uStandOn == 0) return 0.0;
    vec4 c = uProj * (uView * vec4(p, 1.0));
    if (c.w <= 0.0 || any(greaterThan(abs(c.xy), vec2(c.w)))) return 0.0;
    return float(textureLod(uWxStand, c.xy / c.w * 0.5 + 0.5, 0.0).r & 255u) / 255.0;   // CxGbWater
}

void main()
{
    uint id = uint(gl_InstanceID);
    uint absCrown = id / uint(CX_SPLASH_PARTS);
    bool foot = id >= uint(uSplashRain);
    if (foot) id -= uint(uSplashRain);
    uint crown = id / uint(CX_SPLASH_PARTS);
    int part = int(id % uint(CX_SPLASH_PARTS));
    float life = uSplashP.y, gain = 1.0, v0k = 1.0, ringM = CX_SPLASH_RING_M;
    // what the water standing where it lands makes of a drop: crown strength, height, ring, rebound column
    vec4 hit = vec4(1.0, 1.0, 1.0, 0.0);
    float standing = 0.0, age = 0.0, slice = 0.0, preSeed = 0.4, preSunVis = 1.0;
    vec3 hc = vec3(0.0);
    vec3 L = vec3(0.0), up = vec3(0.0, 0.0, 1.0);
    vec3 preLamps = vec3(0.0), preLampDir = vec3(0.0, 0.0, 1.0), preSkyLow = vec3(0.0);
    bool alive = false;
    if (uSplashPre != 0)
    {
        uint at = absCrown * 6u;
        vec4 r0 = uSplashIn[at];
        vec4 r1 = uSplashIn[at + 1u];
        L = r0.xyz; age = r0.w;
        up = r1.xyz; gain = r1.w;
        alive = gain > 0.0;
        if (!alive)
        {
            vUV = vec2(0.0); vSeed = 0.0; vAge = 0.0; vPart = 0.0;
            vLight = vec3(0.0); vViewZ = 0.0; vSide = vec3(1.0, 0.0, 0.0); vUp = vec3(0.0, 0.0, 1.0);
            vSkyUp = vec3(0.0); vSkyLow = vec3(0.0); vLampDir = vec3(0.0, 0.0, 1.0); vSunVis = 1.0;
            gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
            return;
        }
        vec4 r2 = uSplashIn[at + 2u];
        vec4 r3 = uSplashIn[at + 3u];
        vec4 r4 = uSplashIn[at + 4u];
        vec4 r5 = uSplashIn[at + 5u];
        if (foot) life = CX_FOOT_LIFE;
        preLamps = r2.xyz; standing = r2.w;
        preLampDir = r3.xyz; preSunVis = r3.w;
        preSkyLow = r4.xyz; ringM = r4.w;
        v0k = r5.x; preSeed = r5.y; slice = r5.z; hc.y = r5.w;
        if (!foot) hit = CxSplashByWater(standing);
    }
    else
    {
        hc = CxHash3(crown * 2654435761u + 7u);
        float ph = uSplashP.x / uSplashP.y + hc.z;
        slice = floor(ph);
        age = fract(ph);
        if (foot)
        {
            // a footfall: its crowns scatter over the sole a few ms apart, sized by the water standing there --
            // a flick off damp stone, a sheet out of a puddle -- and nothing at all where the map says sheltered
            vec4 f = uFoot[min(crown / uint(CX_FOOT_CROWNS), uint(CX_FOOT_MAX - 1))];
            vec3 hf = CxHash3(crown * 374761393u + 11u);
            life = CX_FOOT_LIFE;
            age = (f.w - hf.z * CX_FOOT_STAGGER) / life;
            slice = float(crown);
            float fr = CX_FOOT_SPREAD * sqrt(hf.x), fa = hf.y * 6.2831853;
            L = f.xyz + vec3(cos(fa) * fr, sin(fa) * fr, 0.0);
            vec3 n;
            bool onPlane;
            vec3 ground = CxSplashLand(L.xy, n, onPlane);
            if (onPlane && abs(ground.z - L.z) < CX_FOOT_GROUND_M) { L = ground; up = n; }
            vec4 m = CxWetMap(L.xy);
            bool mapped = CxWetMapped(m);
            float wet = mapped ? clamp(m.x * uWxMapXf.w, 0.0, 1.0) * CxWetShelter(m, L.z) : uFootW.x;
            float pool = mapped ? smoothstep(0.0, max(uWxMapP.y, 1e-4), CxWetDepth(m)) : 0.0;
            v0k = mix(CX_FOOT_V0.x, CX_FOOT_V0.y, pool);
            ringM = CX_SPLASH_RING_M * mix(CX_FOOT_RING.x, CX_FOOT_RING.y, pool);
            gain = uFootW.y * smoothstep(CX_FOOT_WET.x, CX_FOOT_WET.y, wet);
            alive = age >= 0.0 && age < 1.0 && gain > 0.0;
            age = clamp(age, 0.0, 1.0);
        }
        else
        {
            // the landing point is re-drawn every lifetime: one fixed point per instance would read as a sprinkler
            vec3 hp = CxHash3(crown * 374761393u + uint(slice) * 668265263u + 1u);
            float rad = uSplashP.z * sqrt(hp.x);          // sqrt: uniform over the disc's AREA, not its radius
            float ang = hp.y * 6.2831853;
            // off the centre as it stood at this crown's birth, so a crown never rides along with a moving player
            vec2 xy = uSplashC.xy - uSplashV * (age * uSplashP.y) + vec2(cos(ang), sin(ang)) * rad;
            bool ok;
            L = CxSplashLand(xy, up, ok);
            // no edge: the field thins by crown COUNT from three quarters of the disc out, the way the drops do --
            // a brightness ramp on a circle reads as a ring on the ground
            float edge = 1.0 - smoothstep(0.75, 1.0, rad / max(uSplashP.z, 1e-3));
            alive = ok && fract(hp.z * 91.7) <= edge && CxSplashSeen(L);
            if (uViz == CX_SPLASH_FATE_VIZ)
            {
                alive = part == 0 && fract(hp.z * 91.7) <= edge;
                if (cxLandFate == CX_FATE_DRAWN && !CxSplashSeen(L)) cxLandFate = CX_FATE_UNSEEN;
                ringM = CX_SPLASH_FATE_DOT_M;
            }
            standing = CxSplashStanding(L);
            hit = CxSplashByWater(standing);
        }
    }

    vec2 corner = vec2(float((gl_VertexID & 1) * 2 - 1), float((gl_VertexID >> 1) * 2 - 1));
    vec3 P = L, axis = vec3(0.0), side = vec3(0.0);
    // the crown's frame on the surface it hit; on level ground T and B are world x and y
    vec3 T = normalize(cross(vec3(0.0, 1.0, 0.0), up)), B = cross(up, T);
    vec3 N = up;
    float k = hit.y * v0k;
    int kind = CX_PART_RING;
    vec2 quad = vec2(0.0), q = vec2(0.0);
    float seed = 0.4 + 0.6 * fract(hc.x * 7.31);
    if (uSplashPre != 0) seed = preSeed;
    if (part == 1)
    {
        // the crown's sheet, or in standing water the column its dip throws back up: an upright quad over the landing
        // point turned to the camera, the shape itself drawn in the fragment stage
        vec3 hd = CxHash3(crown * 2246822519u + uint(slice) * 3266489917u + 1u);
        bool column = hd.y < hit.w;
        kind = column ? CX_PART_COLUMN : CX_PART_SHEET;
        if (!column) alive = alive && hit.x > 0.01;
        quad = column ? vec2(0.5 * CX_COLUMN.y, CX_COLUMN.x)
                      : vec2(CX_CROWN_R * CX_CROWN_SPREAD, CX_CROWN_H) * k;
        vec3 toCam = uEye - L;
        side = cross(up, toCam);
        side = dot(side, side) > 1e-10 ? normalize(side) : T;
        P = L + up * (0.5 * quad.y);
        seed = column ? 1.0 : hit.x;
    }
    else if (part > 1)
    {
        vec3 hd = CxHash3(crown * 2246822519u + uint(slice) * 3266489917u + uint(part));
        kind = CX_PART_BEAD;
        if ((part == CX_SPLASH_PARTS - 1 && hd.z > 0.5) || fract(hd.z * 13.7) >= hit.x) alive = false;
        float a = (float(part) - 1.5 + hc.y) * 6.2831853 / float(CX_SPLASH_BEADS);
        float v = mix(CX_BEAD_V.x, CX_BEAD_V.y, hd.y) * k, tilt = mix(CX_BEAD_TILT.x, CX_BEAD_TILT.y, hd.x);
        float t = (age - CX_BEAD_BREAK) * life;
        vec2 rim = CxCrownShape(CX_BEAD_BREAK) * k;
        vec2 f = CxBeadFlight(max(t, 0.0), v, tilt, vec2(rim.y, rim.x));
        if (t < 0.0 || f.y < 0.0) alive = false;   // still part of the lip, or landed
        vec3 away = T * cos(a) + B * sin(a);
        P = L + away * f.x + up * f.y;
        vec3 vel = away * (v * cos(tilt)) + up * (v * sin(tilt) - CX_HIT_G * max(t, 0.0));
        axis = normalize(vel);
        side = normalize(cross(axis, uEye - P));
        quad = vec2(length(vel), 0.0);
        // a bead has no surface: the camera-facing direction stands in for its normal, as on a falling drop
        N = normalize(uEye - P);
    }

    vec4 cv = uView * vec4(P, 1.0);
    float px = uSplashP.w / max(-cv.z, 0.05);     // pixels per metre at this part's own depth
    float dim;
    vec3 pos;
    if (part == 0)
    {
        // the ring: a quad in the surface plane over the landing point, its radius run out inside the fragment
        // stage so the quad never changes size. Strictly world-sized -- the footprint only FADES it.
        dim = smoothstep(CX_SPLASH_PX.x, CX_SPLASH_PX.y, ringM * CX_SPLASH_CREST * px) * hit.z;
        pos = P + (T * corner.x + B * corner.y) * (ringM * 1.15) + up * CX_SPLASH_LIFT;
    }
    else if (part == 1)
    {
        float grow = max(CX_SPLASH_MINPX / max(min(2.0 * quad.x, quad.y) * px, 1e-6), 1.0);
        dim = 1.0 / (grow * grow);
        // q is in a full crown's metres, so the fragment stage draws the shipped shape whatever this crown's size
        q = vec2(corner.x * quad.x, (corner.y * 0.5 + 0.5) * quad.y) / (kind == CX_PART_COLUMN ? 1.0 : max(k, 1e-3));
        pos = L + (side * (corner.x * quad.x) + up * ((corner.y * 0.5 + 0.5) * quad.y - 0.5 * quad.y)) * grow
            + up * (0.5 * quad.y);
    }
    else
    {
        vec2 b = CxSplashBeadSize(quad.x, px), truth = CxSplashBeadSize(quad.x, 1.0e9);
        dim = (truth.x * truth.y) / (b.x * b.y);
        pos = P + axis * (corner.y * b.x * 0.5) + side * (corner.x * b.y * 0.5);
    }

    dim *= gain * smoothstep(CX_SPLASH_NEAR.x, CX_SPLASH_NEAR.y, -cv.z);
    vUV = part == 1 ? q : corner;
    vAge = age;
    vPart = float(kind);
    vSeed = seed * dim;
    vLight = uAreaAmbient + uAreaDiffuse * 0.5;
    vSide = side;
    vUp = vec3(0.0, 0.0, 1.0);
    vLampDir = vec3(0.0, 0.0, 1.0);
    vSunVis = 1.0;
    vSkyUp = vec3(0.0);
    vSkyLow = vec3(0.0);
    if (part > 0)
    {
        // the sheet, the column and the beads are water like a falling drop: their axes, the sky over them, the lamps
        vec3 toEye = uEye - P;
        vUp = part == 1 ? up : normalize(cross(toEye, side));
        vSkyUp = CxWxSky(vec3(0.0, 0.0, 1.0));
        vLight = vec3(0.0);
        if (uSplashPre != 0)
        {
            vSkyLow = preSkyLow;
            vLampDir = preLampDir;
            vSunVis = preSunVis;
            if (uLit != 0) vLight = preLamps;
        }
        else
        {
            vec3 low = vec3(-toEye.xy, 0.0);
            low = dot(low, low) > 1e-8 ? normalize(low) : vec3(1.0, 0.0, 0.0);
            vSkyLow = CxWxSky(low);
            if (uLit != 0 && alive)
            {
                vec4 cc = uProj * cv;
                cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
                vLight = CxWxLampsDir(P, max(-cv.z, 1e-3), vLampDir);
                vSunVis = CxSunShadow(P, uAreaDir, 1.0, 1.0);
            }
        }
    }
    else if (uLit != 0 && alive)
    {
        float ndl = clamp(dot(N, uAreaDir), 0.0, 1.0);
        if (uSplashPre != 0)
        {
            vec3 sun = uAreaDiffuse * (ndl * preSunVis);
            vLight = CxLitFloor(uAreaAmbient * mix(CX_SPLASH_AMB, 1.0, ndl) + sun + preLamps * clamp(dot(N, preLampDir), 0.0, 1.0));
        }
        else
        {
            vec4 cc = uProj * cv;
            cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
            vec3 sun = uAreaDiffuse * (ndl * CxSunShadow(P, N, ndl, ndl));
            vLight = CxLitFloor(uAreaAmbient * mix(CX_SPLASH_AMB, 1.0, ndl) + sun + CxClusteredDiffuse(P, N, max(-cv.z, 1e-3)));
        }
    }
    if (uViz == CX_SPLASH_VIZ) vLight = mix(vec3(0.0, 1.0, 0.0), vec3(0.0, 0.3, 1.0), standing);
    if (uViz == CX_SPLASH_FATE_VIZ)
    {
        alive = alive && !foot && part == 0;
        vLight = uSplashPre != 0 ? preLamps : cxLandFate;
        dim = 1.0;
    }
    vec4 pv = uView * vec4(pos, 1.0);
    vViewZ = pv.z;
    gl_Position = alive && dim > 0.0 ? uProj * pv : vec4(2.0, 2.0, 2.0, 1.0);
}
