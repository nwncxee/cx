// CX-316: the cull dispatch's terms -- one std140 block both compute stages read, filled once per dispatch
// by CullPass.CullBlock and bound before it. Members are in the block's std140 order, which is also the
// staging struct's field order; CullPass.SelfCheck pins the two together.
#ifndef CX_CULL_BLOCK
#define CX_CULL_BLOCK
layout(std140, binding = 3) uniform CxCull
{
    mat4 uVP;
    // #489: the pyramid's OWN view-projection -- this pass's for the same-frame phases, the prior
    // pass's for phase one, which tests the sphere in the clip space the pyramid was built in.
    mat4 uPyrVP;
    vec4 uPlanes[6];
    vec4 uFogOrigin;  // xyz = the player's feet, w = 1 radial from it, 0 = view depth (as the fog)
    vec4 uCullEye;    // xyz = this pass's eye; w unused
    // The volumetric fog's cull terms (cx_alloy::cull::stage), zero where the ramp draws: the wall hides a ray keeping
    // `share` of the bank past x + y / share metres from uFogOrigin; z = the bank is whole up to here above it,
    // w = then thinning by e every this much.
    vec4 uFogBank;
    vec2 uPyrSize;
    float uMaxLod;
    float uLodPx;
    float uLodScale;
    float uFogCull;   // #341: fog-opaque distance, or 0 for no fog cull
    float uClipZ;     // CX-51: the mirror plane; a sphere wholly below it is not drawn (-1e30 = none)
    int uDrawN;
    int uHiZ;
    // #489: 0 = colour phase; 1 = prepass phase one (WRITE the hi-Z verdict per draw);
    // 2 = prepass phase two (only a marked draw is tested, against the fresh pyramid).
    int uRej;
    int uCompactBelow;
    // Order-independent batches skip cx_cullsort_c.glsl and compact directly: [uNoSortFrom, uNoSortTo)
    // is the contiguous OIT-eligible blended run, and batches >= uSortEnd (water, additive) also compact.
    int uNoSortFrom;
    int uNoSortTo;
    int uSortEnd;
    // Effective GPU mesh LOD screen-diameter thresholds (already divided by Lod.Bias; 0 = off).
    float uLodPx1;
    float uLodPx2;
    // Tier 3 HLOD chunk-switch distance in metres (0 = off: hide proxies, keep members).
    float uHlodDist;
    // Small-prop clutter screen-radius cull threshold in pixels (0 = off).
    float uSmallPx;
    // Effective GPU mesh LOD screen-diameter thresholds for characters (already divided by Lod.Bias; 0 = full detail).
    float uCharLodPx1;
    float uCharLodPx2;
    // Non-zero keeps the player's own character parts (CullBox.hi.w bit 2) at LOD 0.
    int uPlayerFull;
};
#endif
