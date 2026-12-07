#version 460 core
// In-place colour-space bracket for the HDR scene target around display-space blended draws: converts linear
// radiance to display-encoded values (pow(c, 1/$SRGB$)) before hardware blending and back (pow(c, $SRGB$))
// after, preserving HDR > 1 and leaving alpha untouched.
#ifndef CX_HDRSPACE_GROUP
#define CX_HDRSPACE_GROUP 16
#endif
layout(local_size_x = CX_HDRSPACE_GROUP, local_size_y = CX_HDRSPACE_GROUP) in;
layout(rgba16f, binding = 0) uniform image2D uHdr;
layout(push_constant) uniform CxHdrSpace { int uToDisplay; };

vec3 CxHdrSpaceMap(vec3 c, bool toDisplay)
{
    return pow(max(c, vec3(0.0)), vec3(toDisplay ? 1.0 / $SRGB$ : $SRGB$));
}

void main()
{
    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = imageSize(uHdr);
    if (any(greaterThanEqual(p, sz))) return;
    vec4 h = imageLoad(uHdr, p);
    imageStore(uHdr, p, vec4(CxHdrSpaceMap(h.rgb, uToDisplay != 0), h.a));
}
