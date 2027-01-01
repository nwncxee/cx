#version 460 core
#include "cx_pass.glsl"
vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_air.glsl"

layout(std430, binding = 15) readonly buffer CxAirParts { vec4 uParts[]; };

uniform mat4 uView;
uniform mat4 uProj;
uniform vec3 uEyePos;
uniform float uNow;
uniform int uIndoors;

out vec2 vUv;
out vec4 vColor;
out vec3 vWorld;
out float vViewZ;
out float vSeed;
flat out int vKind;
flat out float vExtra;

vec3 CxSafeNorm(vec3 v, vec3 fallback)
{
    float l = dot(v, v);
    return l > 1e-8 ? v * inversesqrt(l) : fallback;
}

mat3 CxEulerRot(float yaw, float pitch, float roll)
{
    float cy = cos(yaw), sy = sin(yaw);
    float cp = cos(pitch), sp = sin(pitch);
    float cr = cos(roll), sr = sin(roll);
    return mat3(
        vec3(cy * cp, sy * cp, -sp),
        vec3(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr),
        vec3(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr)
    );
}

void main()
{
    uint b = uint(gl_InstanceID) * 4u;
    vec4 posSize = uParts[b];
    vec4 velKind = uParts[b + 1u];
    vec4 tintAlpha = uParts[b + 2u];
    vec4 rotPhase = uParts[b + 3u];

    vec3 center = posSize.xyz;
    float radius = posSize.w;
    int kind = int(velKind.w + 0.5);
    vec2 corner = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, (gl_VertexID & 2) == 0 ? -1.0 : 1.0);

    vec3 camRight = vec3(uView[0][0], uView[1][0], uView[2][0]);
    vec3 camUp = vec3(uView[0][1], uView[1][1], uView[2][1]);
    vec3 toEye = uEyePos - center;
    float camDist = length(toEye);
    vec3 viewDir = camDist > 1e-4 ? toEye / camDist : vec3(0.0, 0.0, 1.0);

    vec3 world = center;
    vec3 N = viewDir;
    float areaScale = 1.0;

    if (kind == 3)
    {
        // 3D tumbling leaf card with real orientation normal for sunlit subsurface bounce.
        mat3 rot = CxEulerRot(rotPhase.x, rotPhase.y, rotPhase.w);
        vec3 local = rot * vec3(corner.x * radius * 0.68, corner.y * radius * 1.24, 0.0);
        world = center + local;
        N = rot * vec3(0.0, 0.0, 1.0);
    }
    else if (kind == 4)
    {
        // Velocity-aligned wispy spindrift filament.
        vec3 axis = CxSafeNorm(velKind.xyz, camRight);
        vec3 side = CxSafeNorm(cross(viewDir, axis), camUp);
        world = center + axis * (corner.x * rotPhase.w) + side * (corner.y * radius);
        N = viewDir;
    }
    else if (kind == 7)
    {
        // 3D world-sized curling footstep dust/sand wisp with hemispherical volume normal.
        world = center + (camRight * corner.x + camUp * corner.y) * radius;
        N = CxSafeNorm(viewDir + 0.50 * (camRight * corner.x + camUp * corner.y) + vec3(0.0, 0.0, 0.35), viewDir);
    }
    else
    {
        // Billboards (0 = lamp mote, 1 = golden pollen, 2 = downy seed fluff, 5 = ember/firefly,
        // 6 = ambient grains, 8 = ballistic footstep dirt/sand grit, 9 = clod of snow) with energy-conserving angular floor.
        float minR = camDist * (kind >= 8 ? 0.0012 : kind == 0 ? 0.00095 : kind == 5 ? 0.0012 : kind == 6 ? 0.0013 : (kind == 1 ? 0.0014 : 0.0016));
        float effR = min(max(radius, minR), radius * (kind == 0 ? 1.8 : kind >= 8 ? 2.0 : kind == 5 ? 2.0 : kind == 6 ? 2.1 : 2.2));
        areaScale = (radius * radius) / max(effR * effR, 1e-8);
        world = center + (camRight * corner.x + camUp * corner.y) * effR;
        N = CxSafeNorm(viewDir + 0.35 * (camRight * corner.x + camUp * corner.y), viewDir);
    }

    vec4 vp = uView * vec4(world, 1.0);
    float viewZ = max(-vp.z, 1e-3);
    vec4 cv = uView * vec4(center, 1.0);
    vec4 cc = uProj * cv;
    cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);

    vec3 lamps = CxClusteredDiffuse(center, N, max(-cv.z, 1e-3));
    vec3 shPos = kind >= 7 ? center + vec3(0.0, 0.0, 0.04) : center;
    float sunVis = uIndoors != 0 ? 0.0 : CxSunShadow(shPos, uAreaDir, 1.0, 1.0);
    float mie = uIndoors != 0 ? 0.0 : pow(max(dot(-viewDir, uAreaDir), 0.0), kind == 7 ? 3.0 : 4.0) * sunVis;

    vec3 lit;
    if (kind == 0)
    {
        // Matte crypt dust specks: softly lit by local lamps and room ambient where light reaches,
        // compressed under the bloom knee so bright braziers never turn dust into glowing fireflies.
        float lampLum = dot(lamps, vec3(0.2126, 0.7152, 0.0722));
        float litGate = smoothstep(0.0, 0.05, lampLum);
        vec3 rawLit = CxAirLit(uAreaAmbient * (0.35 * litGate), lamps * 0.78, 0.0, 1.0);
        lit = rawLit / (vec3(1.0) + rawLit * 1.15);
        areaScale *= clamp(0.28 * litGate + lampLum * 1.40, 0.0, 1.0);
    }
    else if (kind == 3)
    {
        float twoSided = mix(abs(dot(N, uAreaDir)), max(dot(N, uAreaDir), 0.0), 0.50);
        vec3 sun = uAreaDiffuse * (sunVis * (0.20 + 0.70 * twoSided + 0.35 * mie));
        vec3 sky = CxAirSky(uAreaAmbient * 0.65, sun);
        lit = CxAirLit(sky, lamps, 0.0, 1.0);
    }
    else if (kind == 4)
    {
        vec3 sun = uAreaDiffuse * (sunVis * (0.35 + 0.75 * mie));
        vec3 sky = CxAirSky(uAreaAmbient * 0.65, sun);
        lit = CxAirLit(sky, lamps * 0.55, 0.0, 1.0);
    }
    else if (kind == 5)
    {
        // Self-luminous glowing embers and fireflies (distance-fogged in the fragment stage).
        lit = vec3(1.65);
    }
    else if (kind == 7)
    {
        // Soft 3D footstep dust/sand wisp: grounded ambient, shadowed sun with subtle backlit Mie rim, and nearby lamps.
        vec3 sun = uAreaDiffuse * (sunVis * (0.75 + 0.65 * mie));
        vec3 sky = CxAirSky(uAreaAmbient, sun);
        lit = CxAirLit(sky, lamps, 0.0, 1.0);
    }
    else if (kind >= 8)
    {
        // Crisp ballistic dirt/sand grit grain or clod of snow; sunlit sand catches a subtle mineral glint as it tumbles.
        float glint = rotPhase.w > 0.5 ? 1.0 + 0.55 * sunVis * pow(max(sin(uNow * 11.0 + rotPhase.z * 53.0), 0.0), 6.0) : 1.0;
        vec3 sun = uAreaDiffuse * (sunVis * (0.85 + 0.45 * mie) * glint);
        vec3 sky = CxAirSky(uAreaAmbient, sun);
        lit = CxAirLit(sky, lamps, 0.0, 1.0);
    }
    else
    {
        vec3 sun = uAreaDiffuse * (sunVis * (0.45 + 1.15 * mie));
        vec3 sky = CxAirSky(uAreaAmbient * 0.90, sun);
        lit = CxAirLit(sky, lamps, 0.0, 1.0);
    }

    gl_Position = uProj * vp;
    vUv = corner;
    vColor = vec4(tintAlpha.rgb * lit, clamp(tintAlpha.a * areaScale, 0.0, 1.0));
    vWorld = world;
    vViewZ = viewZ;
    vSeed = rotPhase.z;
    vKind = kind;
    vExtra = kind == 7 ? rotPhase.y : kind == 9 ? rotPhase.x : rotPhase.w;
}
