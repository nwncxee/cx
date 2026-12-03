#version 460 core
#include "cx_pass.glsl"
vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_air.glsl"

layout(std430, binding = 14) readonly buffer CxAirRibbons { vec4 uRibbons[]; };

uniform mat4 uView;
uniform mat4 uProj;
uniform vec3 uEyePos;
uniform float uNow;
uniform int uIndoors;
uniform vec3 uAirRibbonTint;

out vec2 vUv;
out vec4 vColor;
out vec3 vWorld;
out float vViewZ;
out float vSeed;

const int CX_RIBBON_SEGS = 20;

void main()
{
    int rib = gl_InstanceID;
    int seg = gl_VertexID >> 1;
    float side = (gl_VertexID & 1) == 0 ? -1.0 : 1.0;

    uint base = uint(rib * CX_RIBBON_SEGS + seg) * 2u;
    vec4 posWidth = uRibbons[base];
    vec4 tanAlpha = uRibbons[base + 1u];

    vec3 pos = posWidth.xyz;
    float hw = posWidth.w;
    float tLen = length(tanAlpha.xyz);
    vec3 tanDir = tLen > 1e-4 ? tanAlpha.xyz / tLen : vec3(1.0, 0.0, 0.0);

    vec3 toEye = uEyePos - pos;
    float camDist = length(toEye);
    vec3 viewDir = camDist > 1e-4 ? toEye / camDist : vec3(0.0, 0.0, 1.0);
    vec3 right = cross(tanDir, viewDir);
    float rl = length(right);
    float edgeOn = smoothstep(0.20, 0.50, rl);
    right = rl > 1e-4 ? right / rl : vec3(0.0, 0.0, 1.0);

    vec3 world = pos + right * (side * hw);
    vec4 vp = uView * vec4(world, 1.0);
    float viewZ = max(-vp.z, 1e-3);

    vec4 cc = uProj * (uView * vec4(pos, 1.0));
    cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);

    vec3 lamps = CxClusteredDiffuse(pos, viewDir, viewZ);
    float sunVis = uIndoors != 0 ? 0.0 : CxSunShadow(pos, uAreaDir, 1.0, 1.0);
    float rim = uIndoors != 0 ? 0.0 : pow(max(dot(-viewDir, uAreaDir), 0.0), 2.5) * sunVis;
    vec3 sun = uAreaDiffuse * (sunVis * (0.35 + 0.75 * rim));
    vec3 sky = CxAirSky(uAreaAmbient * 0.65, sun);
    vec3 airTint = mix(vec3(0.84, 0.92, 0.98), vec3(1.0, 0.97, 0.90), rim);
    vec3 lit = CxAirLit(sky, lamps * 0.55, 0.0, 1.0) * airTint * uAirRibbonTint;

    gl_Position = uProj * vp;
    vUv = vec2(float(seg) / float(CX_RIBBON_SEGS - 1), side * 0.5 + 0.5);
    vColor = vec4(lit, tanAlpha.w * edgeOn);
    vWorld = world;
    vViewZ = viewZ;
    vSeed = float(rib) * 1.6180339;
}
