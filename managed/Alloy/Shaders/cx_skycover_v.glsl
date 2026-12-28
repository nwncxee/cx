// The sky engine's vertex stage: one triangle over the whole view, no vertex buffer and no draw record. The engine needs
// a ray and nothing of the area's dome, whose model may be open at the top or end above the horizon.
#version 460 core
uniform mat4 uVP;
uniform mat4 uViewInv;         // column 3 is the eye, which the fragment stage takes its ray from
out vec2 vUV;
out vec3 vWorld;
// How far along its ray vWorld stands, in metres: far enough that the eye's own size takes nothing from the direction.
const float CX_COVER_REACH = 1000.0;
void main()
{
    vec2 uv = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    vec2 ndc = uv * 2.0 - 1.0;
    // clip x, y and w are linear in the ray from the eye, so the ray of unit view depth is linear in ndc: exact at every
    // pixel, jitter included, and in a probe's face and a mirrored view as in the main one
    vec3 ray = inverse(mat3(uVP[0].xyw, uVP[1].xyw, uVP[2].xyw)) * vec3(ndc, 1.0);
    vUV = uv;
    vWorld = uViewInv[3].xyz + ray * CX_COVER_REACH;
    gl_Position = vec4(ndc, 0.0, 1.0);
}
