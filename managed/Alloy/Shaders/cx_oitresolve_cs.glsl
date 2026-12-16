#version 460 core
// Fused OIT composite compute stage (when s.OitOut == 0 and OitPass.Viz == 0): skips opaque
// pixels on the single uReveal read with zero uHdr traffic, and on covered pixels fuses the
// display-space encode, weighted-blended composite, and decode back to linear HDR in registers,
// eliminating both full-screen cx_hdrspace_cs dispatches.
#ifndef CX_OITRESOLVE_GROUP
#define CX_OITRESOLVE_GROUP 16
#endif
layout(local_size_x = CX_OITRESOLVE_GROUP, local_size_y = CX_OITRESOLVE_GROUP) in;
layout(binding = 0) uniform sampler2D uAccum;
layout(binding = 1) uniform sampler2D uReveal;
layout(rgba16f, binding = 0) uniform image2D uHdr;
layout(push_constant) uniform CxOitResolve { int uDisplayBlend; };

vec3 CxHdrSpaceMap(vec3 c, bool toDisplay)
{
    return pow(max(c, vec3(0.0)), vec3(toDisplay ? 1.0 / $SRGB$ : $SRGB$));
}

void main()
{
    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = imageSize(uHdr);
    if (any(greaterThanEqual(p, sz))) return;
    float reveal = texelFetch(uReveal, p, 0).r;
    if (!(reveal < 1.0)) return;   // opaque or NaN: nothing well-formed wrote here
    reveal = max(reveal, 0.0);
    vec4 accum = texelFetch(uAccum, p, 0);
    vec3 c = accum.rgb / max(accum.a, 1e-5);
    if (any(isinf(c)) || any(isnan(c))) c = vec3(0.0);
    vec4 hdr = imageLoad(uHdr, p);
    vec3 outRgb;
    if (uDisplayBlend != 0)
    {
        vec3 dst = CxHdrSpaceMap(hdr.rgb, true);
        outRgb = CxHdrSpaceMap(c * (1.0 - reveal) + dst * reveal, false);
    }
    else
    {
        outRgb = c * (1.0 - reveal) + hdr.rgb * reveal;
    }
    imageStore(uHdr, p, vec4(outRgb, hdr.a));
}
