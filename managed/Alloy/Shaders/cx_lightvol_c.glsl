// The light volume's fill (AlloyRenderer.VkLightVolume): each texel of a world-space grid holds the summed
// colour x attenuation (LINEAR rgb) of the baked ambient-class lights at its centre, through cx_lightfrag's own
// CxPointLight. Those lights have no normal, shadow or view term, so the sum depends on the position alone and the
// deferred pass takes one sample of it in place of the walk. The daylight dim is the reader's. Runs only when the
// baked set, its grid or the light curve changes.
#version 460 core
layout(local_size_x = 8, local_size_y = 8, local_size_z = 8) in;

#define CX_CLUSTER_XY vec2(0.0)
#define CX_CLUSTER_FRAG
#define CX_LIGHT_LITE 1
#define CX_LOCAL_NO_DYN 1
#include "cx_pass.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"

layout(rgba16f, binding = 0) uniform writeonly image3D uLvOut;
uniform vec4 uLvMap;      // xyz: world corner of texel (0, 0, 0); w: 1 / cell
uniform ivec2 uLvRange;   // the baked lights' records: [x, y) of uLights

/// Lights one group lists; a group more of them reach walks the whole range per texel instead.
const uint CX_LV_CAP = 256u;
shared uint sHit[CX_LV_CAP];
shared uint sHits;

vec3 CxVolumeLight(uint li, vec3 p)
{
    vec3 c, L; float att, f2, ndlRaw, ndl;
    return CxPointLight(uLights[li * 2u], uLights[li * 2u + 1u].rgb, p, vec3(0.0, 0.0, 1.0), c, L, att, f2, ndlRaw, ndl)
         ? c * att : vec3(0.0);
}

void main()
{
    uint lane = gl_LocalInvocationIndex;
    if (lane == 0u) sHits = 0u;
    barrier();
    float cell = 1.0 / uLvMap.w;
    vec3 lo = uLvMap.xyz + vec3(gl_WorkGroupID * gl_WorkGroupSize) * cell;
    vec3 hi = lo + vec3(gl_WorkGroupSize) * cell;
    uint first = uint(uLvRange.x), end = uint(uLvRange.y);
    for (uint li = first + lane; li < end; li += gl_WorkGroupSize.x * gl_WorkGroupSize.y * gl_WorkGroupSize.z)
    {
        vec4 pr = uLights[li * 2u];
        vec3 d = pr.xyz - clamp(pr.xyz, lo, hi);
        if (dot(d, d) > pr.w * pr.w) continue;
        uint k = atomicAdd(sHits, 1u);
        if (k < CX_LV_CAP) sHit[k] = li;
    }
    barrier();

    ivec3 id = ivec3(gl_GlobalInvocationID);
    if (any(greaterThanEqual(id, imageSize(uLvOut)))) return;
    vec3 p = uLvMap.xyz + (vec3(id) + 0.5) * cell;
    vec3 sum = vec3(0.0);
    if (sHits <= CX_LV_CAP)
        for (uint k = 0u; k < sHits; k++) sum += CxVolumeLight(sHit[k], p);
    else
        for (uint li = first; li < end; li++) sum += CxVolumeLight(li, p);
    imageStore(uLvOut, id, vec4(min(sum, vec3(65504.0)), 0.0));
}
