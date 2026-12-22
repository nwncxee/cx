//=============================================================================
// cx_se_ground -- sky pass, every frame: the clouds' shadow on the ground round
// the eye (skyGround, 32 x 32 cells and a row that places them), for the world's
// own lighting.
//
// Each cell is the share of the sun's light (Selune's by night) that reaches
// the ground there, CLOUD_SHADOW deep at most. The extender reads the grid back
// (cx_shade) and every surface the area's sun lights takes it (CxCloudShade).
// The cells stand on whole multiples of their size in the world, so the grid
// never swims with the camera. CLOUD_SHADOW_SCALE shrinks the pattern on the
// ground about the world's origin.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 11) in;
layout(r32f) uniform writeonly image2D skyGround;

const int SIDE = 32;                // cells across, and the row below them that says where they are
const float CELL = 16.0;            // metres
const float LOW_SUN = 0.15;         // the light's elevation sine no shadow stretches past
const float OVERCAST = 0.55;        // the light left under a closed deck, which casts no shadow of its own

void main()
{
    ivec2 i = ivec2(gl_GlobalInvocationID.xy);
    if (i.x >= SIDE || i.y > SIDE)
        return;
    vec3 Ld;
    float deep = CloudShadeLight(Ld) * CLOUD_SHADOW * CLOUDS;
    SkyClouds c = SkyCloudsNow();
    bool on = deep > 0.0 && c.cover > 0.001;
    vec2 corner = (floor(cxEye.xy / CELL) - float(SIDE / 2)) * CELL;
    Ld = normalize(vec3(Ld.xy, max(Ld.z, LOW_SUN)));
    if (i.y == SIDE)
    {
        float place[5] = float[5](corner.x, corner.y, on ? 1.0 / CELL : 0.0, Ld.x / Ld.z, Ld.y / Ld.z);
        imageStore(skyGround, i, vec4(i.x < 5 ? place[i.x] : 0.0));
        return;
    }
    float through = 1.0;
    if (on)
    {
        // four points to a cell: a small cloud's edge crosses it smoothly
        through = 0.0;
        for (int k = 0; k < 4; k++)
        {
            vec2 at = corner + (vec2(i) + vec2(k & 1, k >> 1) * 0.5 - 0.25) * CELL;
            through += 0.25 * CloudSunThrough(vec3(at * (0.001 / max(CLOUD_SHADOW_SCALE, 0.1)), 0.0), Ld, c, Ld.z > 0.5 ? 6 : 10);
        }
        through = mix(1.0, mix(through, OVERCAST, SkyDeckClosed()), deep);
    }
    imageStore(skyGround, i, vec4(through));
}
