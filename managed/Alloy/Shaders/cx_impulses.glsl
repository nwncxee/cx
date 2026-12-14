// Global world impulse block (WorldImpulses, UboSlots.Impulses = 5): live shockwaves and continuous wakes
// from spell detonations, projectiles, creatures, and combat blows shared across grass, water, weather,
// volumetric fog, and air.
#ifndef CX_IMPULSES_BLOCK
#define CX_IMPULSES_BLOCK
layout(std140, binding = 5) uniform CxImpulses
{
    ivec4 uImpCounts;            // x = waveCount, y = wakeCount, z = prevWaveCount, w = flags (bit 0 = airWavesOn, bits 8..15 = walkerWakeMask)
    vec4  uImpScale;             // x = master, y = grass, z = water, w = weather/fog
    vec4  uImpWavePos[8];        // xyz = center, w = current expanding front radius (rFront)
    vec4  uImpWaveParam[8];      // x = targetR, y = cavity [0..1], z = crest [0..1], w = angular seed
    vec4  uImpWaveTint[8];       // rgb = linear glow * envelope, w = strength
    vec4  uImpWaveReachA[8];     // octant 0..3 max walkable blast reach (m)
    vec4  uImpWaveReachB[8];     // octant 4..7 max walkable blast reach (m)
    vec4  uImpPrevWavePos[8];    // xyz = previous-frame center, w = previous rFront
    vec4  uImpPrevWaveParam[8];  // x = targetR, y = prev cavity, z = prev crest, w = strength
    vec4  uImpWakeStart[8];      // xyz = wake segment start, w = radius (m)
    vec4  uImpWakeEnd[8];        // xyz = wake segment end, w = decayed strength [0..1+]
    vec4  uImpWakeTint[8];       // rgb = linear slipstream glow (0 for walkers/combat), w = crest boost
};

float CxImpLane4(vec4 v, int k)
{
    if (k == 0) return v.x;
    if (k == 1) return v.y;
    if (k == 2) return v.z;
    return v.w;
}

float CxImpWaveReach(int i, vec2 d)
{
    if (dot(d, d) < 1e-8) return uImpWaveParam[i].x + 3.5;
    float ang = atan(d.y, d.x);
    if (ang < 0.0) ang += 6.283185307;
    float f = ang * (8.0 / 6.283185307);
    int k0 = int(floor(f)) & 7;
    int k1 = (k0 + 1) & 7;
    float t = f - floor(f);
    float r0 = k0 < 4 ? CxImpLane4(uImpWaveReachA[i], k0) : CxImpLane4(uImpWaveReachB[i], k0 - 4);
    float r1 = k1 < 4 ? CxImpLane4(uImpWaveReachA[i], k1) : CxImpLane4(uImpWaveReachB[i], k1 - 4);
    return mix(r0, r1, t);
}

/// Lateral XY lean and downward press for a grass root at `root` (world space).
/// Set `prev` = true during CX_MOTION to evaluate the exact previous-frame shockwave front.
vec2 CxImpGrassPush(vec3 root, bool prev, out float flatten)
{
    flatten = 0.0;
    float gain = uImpScale.y;
    if (gain <= 0.0) return vec2(0.0);
    vec2 push = vec2(0.0);
    int wn = prev ? uImpCounts.z : uImpCounts.x;
    for (int i = 0; i < wn; i++)
    {
        vec4 wp = prev ? uImpPrevWavePos[i] : uImpWavePos[i];
        vec4 pm = prev ? uImpPrevWaveParam[i] : uImpWaveParam[i];
        float str = prev ? pm.w : uImpWaveTint[i].w;
        vec2 d = root.xy - wp.xy;
        float d2 = dot(d, d);
        float outer = wp.w + 2.6;
        if (d2 >= outer * outer) continue;
        float zGate = 1.0 - smoothstep(2.2, 4.2, abs(root.z - wp.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        float wallGate = 1.0;
        if (!prev)
        {
            float maxReach = CxImpWaveReach(i, d);
            wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, dist);
            if (wallGate <= 0.001) continue;
        }
        vec2 radial = dist > 1e-3 ? d / dist : vec2(1.0, 0.0);
        // Sharp traveling wave crest pushes blades hard outward; trailing cavity holds them pressed down before springing back.
        float bandW = max(1.05, wp.w * 0.24);
        float cd = (dist - wp.w) / bandW;
        float ring = exp(-cd * cd);
        float inside = 1.0 - smoothstep(max(wp.w - 0.6, 0.0), wp.w + 0.5, dist);
        float w = str * gain * zGate * wallGate;
        float bend = w * (pm.z * ring * 0.85 + pm.y * inside * 0.38);
        push += radial * bend;
        flatten = max(flatten, clamp(w * (pm.z * ring * 0.65 + pm.y * inside * 0.55), 0.0, 0.85));
    }
    if (!prev)
    {
        int kn = uImpCounts.y;
        for (int i = 0; i < kn; i++)
        {
            vec4 ws = uImpWakeStart[i];
            vec4 we = uImpWakeEnd[i];
            vec2 seg = we.xy - ws.xy;
            float segLen2 = dot(seg, seg);
            float tProj = segLen2 > 1e-6 ? clamp(dot(root.xy - ws.xy, seg) / segLen2, 0.0, 1.0) : 1.0;
            vec3 closest = mix(ws.xyz, we.xyz, tProj);
            vec2 off = root.xy - closest.xy;
            float outer = ws.w + 0.7;
            float d2 = dot(off, off);
            if (d2 >= outer * outer) continue;
            float zGate = 1.0 - smoothstep(1.8, 3.2, abs(root.z - closest.z));
            if (zGate <= 0.001) continue;
            float dist = sqrt(max(d2, 1e-8));
            float m = 1.0 - dist / outer;
            m = m * m;
            vec2 radial = dist > 1e-3 ? off / dist : vec2(1.0, 0.0);
            vec2 along = segLen2 > 1e-6 ? seg * inversesqrt(segLen2) : vec2(0.0);
            float w = we.w * gain * zGate * m;
            push += (radial * 0.55 + along * 0.35) * (w * 0.65);
            flatten = max(flatten, clamp(w * 0.40, 0.0, 0.75));
        }
    }
    float pLen = length(push);
    if (pLen > 1.15) push *= 1.15 / pLen;
    return push;
}

/// Expanding damped water-surface height ripple from live shockwaves and wakes (world units).
float CxImpWaterRipple(vec3 pos)
{
    float gain = uImpScale.z;
    if (gain <= 0.0 || (uImpCounts.x == 0 && uImpCounts.y == 0)) return 0.0;
    float h = 0.0;
    for (int i = 0; i < uImpCounts.x; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = uImpWaveTint[i].w;
        vec2 d = pos.xy - wp.xy;
        float d2 = dot(d, d);
        float outer = wp.w + 2.8;
        if (d2 >= outer * outer) continue;
        float zGate = 1.0 - smoothstep(1.6, 3.5, abs(pos.z - wp.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        float maxReach = CxImpWaveReach(i, d);
        float wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, dist);
        if (wallGate <= 0.001) continue;
        // Concentric wave packet riding behind the expanding blast front.
        float delta = dist - wp.w;
        float env = exp(-delta * delta / max(1.6, wp.w * 0.32));
        float phase = delta * 5.2 - pm.w * 0.25;
        h += sin(phase) * env * (0.085 * str * gain * pm.z * zGate * wallGate);
    }
    for (int i = 0; i < uImpCounts.y; i++)
    {
        vec4 ws = uImpWakeStart[i];
        vec4 we = uImpWakeEnd[i];
        vec2 seg = we.xy - ws.xy;
        float segLen2 = dot(seg, seg);
        float tProj = segLen2 > 1e-6 ? clamp(dot(pos.xy - ws.xy, seg) / segLen2, 0.0, 1.0) : 1.0;
        vec3 closest = mix(ws.xyz, we.xyz, tProj);
        vec2 off = pos.xy - closest.xy;
        float outer = ws.w + 1.4;
        float d2 = dot(off, off);
        if (d2 >= outer * outer) continue;
        float zGate = 1.0 - smoothstep(1.2, 2.6, abs(pos.z - closest.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        float env = exp(-dist * dist / max(ws.w * ws.w * 0.75, 0.25));
        float ring = sin(dist * 7.5 - (1.0 - we.w) * 10.0);
        h += ring * env * (0.042 * we.w * gain * zGate);
    }
    return clamp(h, -0.18, 0.18);
}

/// 3D displacement offset (metres) applied to falling rain drops and snow flakes near shockwaves and
/// non-walker wakes (projectiles and combat); walking-creature wakes are ignored so player movement
/// never repels precipitation.
vec3 CxImpWeatherDisplace(vec3 pos, bool isSnow)
{
    float gain = uImpScale.w;
    uint wakeCount = uint(clamp(uImpCounts.y, 0, 8));
    uint walkerMask = (uint(uImpCounts.w) >> 8u) & 0xFFu;
    uint weatherWakes = ((1u << wakeCount) - 1u) & ~walkerMask;
    if (gain <= 0.0 || (uImpCounts.x <= 0 && weatherWakes == 0u)) return vec3(0.0);
    float scale = gain * (isSnow ? 1.45 : 0.85);
    vec3 disp = vec3(0.0);
    for (int i = 0; i < uImpCounts.x; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = uImpWaveTint[i].w;
        vec3 d = pos - wp.xyz;
        float outer = wp.w + 3.0;
        if (abs(d.z) > 6.0 || dot(d.xy, d.xy) >= outer * outer) continue;
        float dist = length(d.xy);
        float zGate = 1.0 - smoothstep(2.5, 6.0, abs(d.z));
        float bandW = max(1.3, wp.w * 0.28);
        float cd = (dist - wp.w) / bandW;
        float ring = exp(-cd * cd);
        vec2 radial = dist > 1e-3 ? d.xy / dist : vec2(1.0, 0.0);
        vec2 tang = vec2(-radial.y, radial.x);
        float m = scale * str * pm.z * zGate * ring;
        disp.xy += (radial * 1.45 + tang * (0.35 * sin(pm.w + dist))) * m;
        disp.z += 0.45 * m;
    }
    if (weatherWakes != 0u)
    {
        for (int i = 0; i < int(wakeCount); i++)
        {
            if ((weatherWakes & (1u << uint(i))) == 0u) continue;
            vec4 ws = uImpWakeStart[i];
            vec4 we = uImpWakeEnd[i];
            vec3 seg = we.xyz - ws.xyz;
            float segLen2 = dot(seg, seg);
            float tProj = segLen2 > 1e-6 ? clamp(dot(pos - ws.xyz, seg) / segLen2, 0.0, 1.0) : 1.0;
            vec3 closest = mix(ws.xyz, we.xyz, tProj);
            vec3 off = pos - closest;
            float outer = ws.w + 1.0;
            float d2 = dot(off, off);
            if (d2 >= outer * outer) continue;
            float dist = sqrt(max(d2, 1e-8));
            float m = (1.0 - dist / outer);
            m = m * m * we.w * scale * 0.65;
            vec3 radial = dist > 1e-3 ? off / dist : vec3(0.0, 0.0, 1.0);
            disp += radial * m;
        }
    }
    return disp;
}

/// Volumetric fog density modulation at `world`: cleanly parts the inner cavity and gently compresses the outer rim
/// without injecting artificial coloured cylinder glow.
float CxImpFogDensity(vec3 world)
{
    float gain = uImpScale.w;
    if (gain <= 0.0 || (uImpCounts.x == 0 && uImpCounts.y == 0)) return 1.0;
    float clear = 0.0;
    float boost = 0.0;
    for (int i = 0; i < uImpCounts.x; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = uImpWaveTint[i].w;
        vec3 d = world - wp.xyz;
        float outer = wp.w + 3.0;
        if (abs(d.z) > 5.0 || dot(d.xy, d.xy) >= outer * outer) continue;
        float dist = length(d.xy);
        float zGate = 1.0 - smoothstep(2.0, 5.0, abs(d.z));
        float maxReach = CxImpWaveReach(i, d.xy);
        float wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, dist);
        if (wallGate <= 0.001) continue;
        float w = clamp(gain * str, 0.0, 2.0) * zGate * wallGate;
        float inside = 1.0 - smoothstep(max(wp.w - 1.1, 0.0), wp.w + 0.45, dist);
        clear = 1.0 - (1.0 - clear) * (1.0 - clamp(pm.y * inside * 0.78 * w, 0.0, 0.88));
        float cd = (dist - (wp.w + 0.4)) / max(1.1, wp.w * 0.25);
        float ring = exp(-cd * cd);
        boost += pm.z * ring * 0.55 * w;
    }
    for (int i = 0; i < uImpCounts.y; i++)
    {
        vec4 ws = uImpWakeStart[i];
        vec4 we = uImpWakeEnd[i];
        vec3 seg = we.xyz - ws.xyz;
        float segLen2 = dot(seg, seg);
        float tProj = segLen2 > 1e-6 ? clamp(dot(world - ws.xyz, seg) / segLen2, 0.0, 1.0) : 1.0;
        vec3 closest = mix(ws.xyz, we.xyz, tProj);
        vec3 off = world - closest;
        float outer = ws.w + 1.2;
        float d2 = dot(off, off);
        if (d2 >= outer * outer) continue;
        float dist = sqrt(max(d2, 1e-8));
        float w = clamp(gain * we.w, 0.0, 2.0);
        float core = 1.0 - smoothstep(0.15 * ws.w, ws.w, dist);
        clear = 1.0 - (1.0 - clear) * (1.0 - clamp(core * 0.55 * w, 0.0, 0.75));
    }
    return max(1.0 - clear, 0.12) + boost;
}

/// Ambient Air wind-gust availability at `pos` (1 = full gusts, 0 = suppressed while an impulse plays here).
float CxImpGustMask(vec3 pos)
{
    float master = clamp(uImpScale.x, 0.0, 2.0);
    if (master <= 0.0 || uImpCounts.x == 0) return 1.0;
    float keep = 1.0;
    for (int i = 0; i < uImpCounts.x; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = uImpWaveTint[i].w;
        float zone = max(wp.w, pm.x) + 3.5;
        vec2 d = pos.xy - wp.xy;
        float d2 = dot(d, d);
        if (d2 >= zone * zone) continue;
        float zGate = 1.0 - smoothstep(2.5, 5.0, abs(pos.z - wp.z));
        if (zGate <= 0.001) continue;
        float dist = sqrt(max(d2, 1e-8));
        float spatial = 1.0 - smoothstep(zone * 0.55, zone, dist);
        float live = clamp(max(pm.y, pm.z) * str * master * 1.6, 0.0, 1.0);
        keep *= 1.0 - spatial * live * zGate;
    }
    return keep;
}

#ifdef CX_IMP_AIR_RIP
/// Subtle, faint air-ripping pressure-shell refraction for the HDR resolve pass (no coloured cylinder glow):
/// intersects the pixel's camera ray with each fast-expanding shockwave shell, yielding a tiny sheared UV offset
/// and an ultra-faint neutral compression shimmer along the grazing edge, clipped by walls and foreground depth.
void CxImpAirRip(vec2 uv, vec3 eyePos, mat4 invVP, float sceneDist, out vec2 uvOff, out float sheen)
{
    uvOff = vec2(0.0);
    sheen = 0.0;
    if (uImpCounts.x <= 0 || uImpScale.x <= 0.0) return;
    vec4 fp = invVP * vec4(uv * 2.0 - 1.0, 0.0, 1.0);
    if (abs(fp.w) < 1e-6) return;
    vec3 rayVec = fp.xyz / fp.w - eyePos;
    float rayLen2 = dot(rayVec, rayVec);
    if (rayLen2 < 1e-8) return;
    vec3 rayDir = rayVec * inversesqrt(rayLen2);
    vec3 rx = dFdx(rayDir);
    vec3 ry = dFdy(rayDir);
    float rxL = length(rx), ryL = length(ry);
    vec3 camRight = rxL > 1e-7 ? rx / rxL : vec3(1.0, 0.0, 0.0);
    vec3 camUp = ryL > 1e-7 ? ry / ryL : vec3(0.0, 0.0, 1.0);

    for (int i = 0; i < uImpCounts.x; i++)
    {
        vec4 wp = uImpWavePos[i];
        vec4 pm = uImpWaveParam[i];
        float str = uImpWaveTint[i].w;
        float rRatio = wp.w / max(pm.x, 0.5);
        // Active only during the brisk initial expansion snap; vanishes cleanly as the blast settles.
        float ripEnv = pow(clamp(pm.z, 0.0, 1.0), 2.5) * smoothstep(1.08, 0.22, rRatio);
        if (ripEnv <= 0.005) continue;

        vec3 C = wp.xyz + vec3(0.0, 0.0, 0.75);
        float R = max(wp.w, 0.25);
        vec3 oc = eyePos - C;
        float b = dot(oc, rayDir);
        if (b >= 0.0) continue;
        float tClosest = -b;
        if (sceneDist > 0.0 && sceneDist < tClosest - R * 0.85) continue;

        vec3 radial3 = (eyePos + rayDir * tClosest) - C;
        float dPerp = length(radial3);
        float shellW = clamp(R * 0.085, 0.12, 0.38);
        float delta = (dPerp - R) / shellW;
        if (abs(delta) > 3.2) continue;

        float maxReach = CxImpWaveReach(i, radial3.xy);
        float wallGate = 1.0 - smoothstep(maxReach - 0.35, maxReach + 0.55, length(radial3.xy));
        if (wallGate <= 0.001) continue;

        float depthGate = sceneDist > 0.0 ? smoothstep(tClosest - R * 0.85, tClosest - R * 0.25, sceneDist) : 1.0;
        float ang = atan(radial3.y, radial3.x);
        float shear = 0.62 + 0.38 * sin(ang * 13.0 + pm.w * 2.7 + R * 1.9) * cos(ang * 7.0 - pm.w * 1.3);
        float distAtten = 1.0 / clamp(tClosest * 0.14, 0.75, 3.2);
        float amp = ripEnv * str * uImpScale.x * wallGate * depthGate * shear * distAtten;

        // Sharp bipolar pressure refraction across the thin spherical front.
        float wave = -delta * exp(-0.5 * delta * delta) * 1.65;
        vec2 scrDir = vec2(dot(radial3, camRight), dot(radial3, camUp));
        float sl = length(scrDir);
        if (sl > 1e-5) uvOff += (scrDir / sl) * (wave * amp * 0.0036);
        sheen += exp(-delta * delta * 1.6) * amp * 0.020;
    }
    float uLen = length(uvOff);
    if (uLen > 0.0055) uvOff *= 0.0055 / uLen;
    sheen = min(sheen, 0.040);
}
#endif
#endif
