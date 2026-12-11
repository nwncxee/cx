// Vertical 256-point radix-2 Cooley-Tukey 1D IFFT pass over all 256 columns x 4 stacked tiles.
// Dispatch: (256, 4, 1), local_size = (128, 1, 1). Every thread runs 1 butterfly per stage (100% occupancy,
// zero idle threads) across two independent complex FFTs in parallel (.xy and .zw).
#version 460 core
layout(local_size_x = 128, local_size_y = 1, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform readonly image2D uFlSpecIn;
layout(rgba16f, binding = 1) uniform writeonly image2D uFlSpecOut;

const float CX_TAU = 6.28318530718;

shared vec4 sBuf[256];

vec2 CxCmul(vec2 a, vec2 b)
{
    return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

void main()
{
    uint tid = gl_LocalInvocationID.x;
    int x = int(gl_WorkGroupID.x);
    int tile = int(gl_WorkGroupID.y);
    if (x >= 256 || tile >= 4) return;

    int yBase = tile * 256;

    // 8-bit bit-reversal permutation load (2 elements/thread) into fp32 shared memory.
    uint tid1 = tid + 128u;
    uint rev0 = bitfieldReverse(tid)  >> 24u;
    uint rev1 = bitfieldReverse(tid1) >> 24u;
    sBuf[rev0] = imageLoad(uFlSpecIn, ivec2(x, yBase + int(tid)));
    sBuf[rev1] = imageLoad(uFlSpecIn, ivec2(x, yBase + int(tid1)));
    memoryBarrierShared();
    barrier();

    // 8-stage radix-2 Cooley-Tukey IFFT with +2*pi*j/M twiddle factor (all 128 threads active every stage).
    for (uint stage = 0u; stage < 8u; stage++)
    {
        uint halfM = 1u << stage;
        uint block = tid >> stage;
        uint j     = tid & (halfM - 1u);
        uint i0    = (block << (stage + 1u)) + j;
        uint i1    = i0 + halfM;

        float angle = CX_TAU * (float(j) / float(halfM << 1u));
        vec2 w = vec2(cos(angle), sin(angle));

        vec4 a = sBuf[i0];
        vec4 b = sBuf[i1];
        vec4 t = vec4(CxCmul(w, b.xy), CxCmul(w, b.zw));
        sBuf[i0] = a + t;
        sBuf[i1] = a - t;
        memoryBarrierShared();
        barrier();
    }

    imageStore(uFlSpecOut, ivec2(x, yBase + int(tid)),  sBuf[tid]);
    imageStore(uFlSpecOut, ivec2(x, yBase + int(tid1)), sBuf[tid1]);
}
