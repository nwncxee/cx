#version 460 core
// 3D procedural forked lightning bolt vertex stage: one camera-facing expanded capsule quad per segment
// from CxStormSegs, with rounded endpoint overlap so sharp fractal kinks join with no gaps.
layout(std430, binding = 14) readonly buffer CxStormSegs { vec4 uSegs[]; };

uniform mat4 uView;
uniform mat4 uProj;
uniform vec3 uEyePos;
uniform vec2 uScreen;

out vec2 vLocal;       // capsule coordinates: x along segment [-(halfBody+cap), +(halfBody+cap)], y across [-1, 1]
out float vHalfBody;   // half-length of segment core in halo-width units
out float vCapUnits;   // clamped axial endpoint cap length in halo-width units (prevents multi-segment additive pileup)
out float vHaloScale;  // overlap-compensated halo gain for dense short fractal segments
out float vViewZ;
out vec4 vMeta;        // (brightness, branchOrder, along01, seed)

// Halo quad expands this many times past the core radius so plasma core, corona and atmospheric glow never clip.
const float CX_STORM_HALO_MULT = 7.0;

void main()
{
    uint base = uint(gl_InstanceID) * 3u;
    vec4 pa = uSegs[base];
    vec4 pb = uSegs[base + 1u];
    vec4 meta = uSegs[base + 2u];

    vec3 A = pa.xyz;
    vec3 B = pb.xyz;
    vec3 seg = B - A;
    float segLen = length(seg);
    vec3 segDir = segLen > 1e-4 ? seg / segLen : vec3(0.0, 0.0, -1.0);

    float endU = (gl_VertexID & 1) == 0 ? 0.0 : 1.0;
    float side = (gl_VertexID & 2) == 0 ? -1.0 : 1.0;

    vec3 P = mix(A, B, endU);
    float coreW = mix(pa.w, pb.w, endU);

    // Ensure distant lightning forks stay cleanly resolved above sub-pixel dropout.
    float dist = length(uEyePos - P);
    float pxWorld = dist / max(abs(uProj[1][1]) * uScreen.y * 0.5, 1.0);
    float haloW = max(coreW * CX_STORM_HALO_MULT, pxWorld * 4.5);

    vec3 viewDir = dist > 1e-4 ? (uEyePos - P) / dist : vec3(0.0, 0.0, 1.0);
    vec3 right = cross(segDir, viewDir);
    float rl = length(right);
    right = rl > 1e-4 ? right / rl : vec3(1.0, 0.0, 0.0);

    // Clamp axial endpoint extension so adjacent angled segments share a smooth round cap without piling 4-6 additive quads per kink.
    float capExt = min(haloW, max(coreW * 2.6, segLen * 0.42));
    float ext = (endU * 2.0 - 1.0) * capExt;
    vec3 world = P + segDir * ext + right * (side * haloW);

    vec4 vp = uView * vec4(world, 1.0);
    gl_Position = uProj * vp;

    float halfBody = (segLen * 0.5) / max(haloW, 1e-4);
    float capUnits = clamp(capExt / max(haloW, 1e-4), 0.12, 1.0);
    vLocal = vec2((endU * 2.0 - 1.0) * (halfBody + capUnits), side);
    vHalfBody = halfBody;
    vCapUnits = capUnits;
    vHaloScale = clamp(segLen / max(haloW * 1.10, 1e-3), 0.35, 1.0);
    vViewZ = max(-vp.z, 1e-3);
    vMeta = meta;
}
