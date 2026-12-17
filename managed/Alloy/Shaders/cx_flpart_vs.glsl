// GPU fluid splash particle vertex stage (TriangleStrip, 4 vertices/instance via DrawIndirect).
// Renders gleaming airborne water droplets (kind 0), frothy spray plumes (kind 1),
// glistening wet stone/deck puddles (kind 2), expanding concentric water impact rings (kind 3),
// and horizontal overtopping frothy foam wash sheets on quays & ship decks (kind 4).
#version 460 core
invariant gl_Position;

#include "cx_fluidblk.glsl"
#include "cx_pass.glsl"
#include "cx_featdecl.glsl"
#include "cx_keyfogdecl.glsl"

struct CxFluidPart
{
    vec4 posAge;    // xyz = world position, w = age (s)
    vec4 velLife;   // xyz = velocity (m/s), w = lifetime (s); <= 0 means dead
    vec4 aux;       // x = size (m), y = kind (0=droplet, 1=spray plume, 2=wet puddle, 3=water ring, 4=overtop foam wash), z = seed [0..1], w = floorZ (m)
};

layout(std430, binding = 14) readonly buffer CxFluidParts
{
    CxFluidPart uFlParts[];
};

layout(std430, binding = 15) readonly buffer CxFluidCmd
{
    uint uFlVertexCount;
    uint uFlInstanceCount;
    uint uFlFirstVertex;
    uint uFlFirstInstance;
    uint uFlSpawnCursor;
    uint uFlLiveCount;
    uint uFlPad0;
    uint uFlPad1;
    uint uFlLiveIdx[];
};

uniform mat4 uVP;
uniform mat4 uView;
uniform vec3 uCamRight;
uniform vec3 uCamUp;

out vec2 vQuad;
out vec3 vWorld;
out float vDepth;
out float vAgeNorm;
flat out float vKind;
flat out float vSeed;
out vec3 vVel;

void main()
{
    uint pIdx = uFlLiveIdx[gl_InstanceID];
    CxFluidPart p = uFlParts[pIdx];

    if (p.velLife.w <= 0.0)
    {
        gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
        vQuad = vec2(0.0);
        vWorld = vec3(0.0);
        vDepth = 1.0;
        vAgeNorm = 1.0;
        vKind = 0.0;
        vSeed = 0.0;
        vVel = vec3(0.0);
        return;
    }

    vec2 corner = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0,
                       (gl_VertexID & 2) == 0 ? -1.0 : 1.0);
    float ageNorm = clamp(p.posAge.w / max(p.velLife.w, 1e-4), 0.0, 1.0);
    float kind = p.aux.y;
    float baseSize = max(p.aux.x, 0.016);
    float camDist = max(length(p.posAge.xyz - uEyePos), 0.5);
    // Keep airborne droplets crisp (~2.1 px minimum) so splash arcs read sharply from isometric camera distance.
    float minPxWorld = camDist * max(uPixel.y, 1.0 / 2160.0) * 2.1;

    vec3 worldPos;
    if (kind < 0.5)
    {
        // Kind 0: camera-facing gleaming water droplet stretched along screen-projected velocity.
        vec3 camFwd = normalize(cross(uCamRight, uCamUp));
        vec2 vScr = vec2(dot(p.velLife.xyz, uCamRight), dot(p.velLife.xyz, uCamUp));
        float vScrLen = length(vScr);
        vec3 axisY = vScrLen > 0.05 ? normalize(uCamRight * vScr.x + uCamUp * vScr.y) : uCamUp;
        vec3 axisX = normalize(cross(axisY, camFwd));
        float w = max(baseSize * mix(1.05, 0.72, ageNorm), minPxWorld);
        float h = max(w * (1.0 + clamp(vScrLen * 0.30, 0.0, 3.2)), w);
        worldPos = p.posAge.xyz + axisX * (corner.x * w) + axisY * (corner.y * h);
    }
    else if (kind < 1.5)
    {
        // Kind 1: frothy expanding airborne spray plume with subtle spin.
        float ang = p.aux.z * 6.2831853 + ageNorm * 0.70;
        float cs = cos(ang), sn = sin(ang);
        vec2 rotC = vec2(corner.x * cs - corner.y * sn, corner.x * sn + corner.y * cs);
        float rad = baseSize * mix(0.65, 2.25, sqrt(ageNorm));
        worldPos = p.posAge.xyz + uCamRight * (rotC.x * rad) + uCamUp * (rotC.y * rad);
    }
    else if (kind < 2.5)
    {
        // Kind 2: horizontal glistening dark wet stone/deck puddle.
        float spread = mix(0.45, 1.08, smoothstep(0.0, 0.07, ageNorm));
        float dryShrink = mix(1.0, 0.85, smoothstep(0.65, 1.0, ageNorm));
        float rad = baseSize * spread * dryShrink;
        worldPos = p.posAge.xyz + vec3(corner.x * rad, corner.y * rad, 0.0);
    }
    else if (kind < 3.5)
    {
        // Kind 3: horizontal expanding concentric water-surface impact ring.
        float rad = baseSize * mix(0.20, 1.55, sqrt(ageNorm));
        worldPos = p.posAge.xyz + vec3(corner.x * rad, corner.y * rad, 0.0);
    }
    else if (kind < 4.5)
    {
        // Kind 4: horizontal overtopping frothy foam wash sheet sliding over stone quay / ship deck.
        float vLen = length(p.velLife.xy);
        float ang = p.aux.z * 6.2831853;
        vec2 fwd = vLen > 0.04 ? (p.velLife.xy / vLen) : vec2(cos(ang), sin(ang));
        vec2 side = vec2(-fwd.y, fwd.x);
        float rush = mix(0.48, 1.48, smoothstep(0.0, 0.55, ageNorm));
        float recede = mix(1.0, 0.82, smoothstep(0.65, 1.0, ageNorm));
        float radSide = baseSize * rush * recede;
        float radFwd  = radSide * mix(1.32, 1.08, ageNorm);
        vec2 offXY = side * (corner.x * radSide) + fwd * (corner.y * radFwd);
        worldPos = p.posAge.xyz + vec3(offXY, 0.0);
    }
    else
    {
        // Kind 5: compact, airy atmospheric waterfall mist wisp hugging the plunge base.
        float ang = p.aux.z * 6.2831853 + ageNorm * 0.28 * (p.aux.z > 0.5 ? 1.0 : -1.0);
        float cs = cos(ang), sn = sin(ang);
        vec2 rotC = vec2(corner.x * cs - corner.y * sn, corner.x * sn + corner.y * cs);
        float rad = baseSize * mix(0.65, 1.40, sqrt(ageNorm));
        worldPos = p.posAge.xyz + uCamRight * (rotC.x * rad) + uCamUp * (rotC.y * rad);
    }

    vec4 clip = uVP * vec4(worldPos, 1.0);
    gl_Position = clip;
    vQuad = corner;
    vWorld = worldPos;
    vDepth = max(-(uView * vec4(worldPos, 1.0)).z, 0.001);
    vAgeNorm = ageNorm;
    vKind = kind;
    vSeed = p.aux.z;
    vVel = p.velLife.xyz;
}
