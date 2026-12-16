using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsHlodDecoded
{
    public int Cx;
    public int Cy;
    public int Mode;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsCullSrcRec
{
    public uint IndexCount;
    public uint FirstIndex;
    public uint BaseVertex;
    public uint Slot;
    public uint Batch;
    public uint OutBase;
    public uint IndexCount1;
    public uint FirstIndex1;
    public uint IndexCount2;
    public uint FirstIndex2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsCullBufferSizes
{
    public ulong SrcBytes;
    public ulong CmdBytes;
    public ulong SlotBytes;
    public ulong KeyBytes;
    public ulong RejBytes;
    public ulong CntBytes;
    public ulong SphBytes;
    public ulong BoxBytes;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsCasterAuditOut
{
    public int Want;
    public int DynCount;
    public int Extra;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsStageResFormatOut
{
    public uint GlFormat;
    public int Bpp;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsStagePoolRangeOut
{
    public int From;
    public int To;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsFrameGraphCheckOut
{
    public byte Ok;
    private byte _p0, _p1, _p2;
    public int Phases;
    public int FailCode;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsStd140OffsetOut
{
    public int Offset;
    public int Size;
    public int Align;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsShaderSliceBoundsOut
{
    public int Start;
    public int Len;
    public byte Found;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsSpirvValidateOut
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public int ErrCode;
    public uint Detail0;
    public uint Detail1;
    public int WordCount;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsSkyFitOut
{
    public Matrix4x4 Vp;
    public float ZAt0;
    public float ZPerDepth;
    public float UvPerMetre;
    public Vector3 Centre;
    public float Radius;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsWorldDepthDecodeOut
{
    public float A;
    public float B;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsAirWindWavePod
{
    public float DirX;
    public float DirY;
    public float PrevDirX;
    public float PrevDirY;
    public float Phase;
    public float PrevPhase;
    public float Amp;
    public float PrevAmp;
    public float Clock;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsAirGridBoxOut
{
    public int X0;
    public int X1;
    public int Y0;
    public int Y1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsAirGrainStepParams
{
    public float Dt;
    public float Clock;
    public float DriftX;
    public float DriftY;
    public float WindDirX;
    public float WindDirY;
    public float FrontDirX;
    public float FrontDirY;
    public float FrontStrength;
    public float WaveAmp;
    public float WaveDirX;
    public float WaveDirY;
    public float WavePhase;
    public float FeetX;
    public float FeetY;
    public int Ox;
    public int Oy;
    public int DarkW;
    public int DarkH;
    public byte Layer;
    public byte FrontLive;
    public byte Indoors;
    public byte DarkOutside;
    public byte Laid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsAirDriftStepParams
{
    public float Dt;
    public float WindX;
    public float WindY;
    public float Speed;
    public float DirX;
    public float DirY;
    public float FrontDirX;
    public float FrontDirY;
    public float FrontStrength;
    public float WaveAmp;
    public float WaveDirX;
    public float WaveDirY;
    public float WavePhase;
    public float FeetX;
    public float FeetY;
    public float Due;
    public int Ox;
    public int Oy;
    public int NextSlot;
    public uint Births;
    public byte Place;
    public byte FrontLive;
    public byte Laid;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsAirDriftStepOut
{
    public float Due;
    public int NextSlot;
    public uint Births;
    public byte Any;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsTileFadeBatchParams
{
    public float Dt;
    public float Nx;
    public float Ny;
    public float D;
    public float CamX;
    public float CamY;
    public float CamZ;
    public float FwdX;
    public float FwdY;
    public float FwdZ;
    public int BoxStride;
    public byte Live;
    public byte Always;
    public byte Cull;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsTileFadeBatchStats
{
    public int Fading;
    public int Veiled;
    public int Classified;
    public int FadingOut;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsTileFaceOut
{
    public int V0;
    public int V1;
    public int V2;
    public float Nx;
    public float Ny;
    public float Nz;
    public float Dist;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTailsSeamWorldViewSigOut
{
    public ulong Sig;
    public int WorldCount;
    public byte Odd;
    private byte _p0, _p1, _p2;
}

public static unsafe partial class RustHost
{
    // =======================================================================
    // 1. CullPass, CasterPass.Stage, StageResources & StagePool
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_cull_encode_hlod(int cx, int cy, int mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_cull_decode_hlod(float w, RustTailsHlodDecoded* outDec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_cull_pack_src(
        int idxCount, long byteOff, int baseVertex, int slot, int batch, int batchStart,
        int idxCount1, long byteOff1, int idxCount2, long byteOff2, RustTailsCullSrcRec* outRec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tails_cull_dispatch_groups(uint drawN, uint groupSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_cull_buffer_sizes(uint drawN, uint groupCount, uint sphereSlots, RustTailsCullBufferSizes* outSizes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_cull_extract_planes(float* vp, float* outPlanes24);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_batch_idle(int dynN, int groupLen, int setsMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_use_dyn_src(int moverStaged, int totalStaged, int maxDyn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_inc_can_append(int curN, int addN, int curGroups, int newGroups, int curTailGroups, int maxCasters);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_inc_can_tombstone(int curTombs, int addTombs, int curN, int addN, int maxCasters);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_caster_copy_dyn_src(
        int* moverIdx, nuint moverCount, int* gAt, nuint gAtLen, void* src, nuint srcLen, void* dst, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_audit_dyn_src(
        void* src, nuint srcLen, nuint stagedN, void* dst, nuint dstLen, nuint dynM, RustTailsCasterAuditOut* outAudit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_tally_tex_mask(int* keys, nuint keysLen, int tex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_caster_event_faces_spheres(
        float px, float py, float pz, float far, void* spheres, nuint sphereCount, int initMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_caster_event_faces_indexed(
        float px, float py, float pz, float far, int* indices, nuint idxLen, nuint start,
        float* liveCx, float* liveCy, float* liveCz, float* liveR, nuint liveLen, int initMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_caster_event_faces_raw(
        float px, float py, float pz, float far, float* cx, float* cy, float* cz, float* r, nuint len, int initMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_caster_moving_event_in_fit(
        float cx, float cy, float cz, float dx, float dy, float dz, float radius, float margin, void* spheres, nuint sphereCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_fits(nuint stageLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_gap(int lastFrame, int nowFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_fog_fresh(int ranFrame, int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_alloc_units(uint nextUnit, uint imageCount, uint historyCount, int unitLimit, uint* outNext);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_plain_token(byte* s, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_is_ident(byte* s, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_stage_res_parse_bounded_dec(byte* s, nuint len, int minV, int maxV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_res_parse_format(byte* s, nuint len, RustTailsStageResFormatOut* outFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_stage_pool_clamp_chunks(int requested, int processorCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_stage_pool_chunk_range(int total, int worker, int chunks, RustTailsStagePoolRangeOut* outRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_stage_ring_grow_cap(int cur, int need, int maxCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tails_stage_pool_deadline_ticks(long now, long freq, long limitUs);

    // =======================================================================
    // 2. Core (FrameGraph, FrameInputs, PassRegistry, Std140, Shader*, Slots, Math)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_frame_graph_validate(
        byte* passIds, byte* brackets, nuint len, nuint expectedPasses, int expectedPhases,
        byte postProcessId, byte postStackId, RustTailsFrameGraphCheckOut* outCheck);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_frame_inputs_next_cap(int cur, int need);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_pass_registry_can_register(byte isSealed, int count, int maxPasses);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_std140_block_bytes(int structSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_std140_member_offset(
        byte* body, nuint bodyLen, byte* name, nuint nameLen, byte scalarLayout, RustTailsStd140OffsetOut* outOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shader_budget_take_expansion(int* expansions, byte* exceeded);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shader_budget_take_chars(int* chars, int count, byte* exceeded);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shader_parse_include_line(byte* line, nuint len, RustTailsShaderSliceBoundsOut* outBounds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shader_is_valid_embedded_name(byte* name, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_spirv_is_module(byte* bytes, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_spirv_validate(byte* bytes, nuint len, byte stage, RustTailsSpirvValidateOut* outVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_tex_slots_check_contract();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_tex_slots_find_collision(uint* units, ulong* nameHashes, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_shadow_cascade_radius(int i, int count, float maxDist);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_shadow_sun_penumbra_scale(float angleDeg, int mapSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_latch_up_x(byte upX, float dx, float dy, float dz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_normalize_dir(float vx, float vy, float vz, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_perp_up(float dx, float dy, float dz, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_directional_vp(
        float ldx, float ldy, float ldz, float cx, float cy, float cz, float radius,
        float upstreamMargin, int mapSize, sbyte upXMode, float* outM16);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_point_face_vp(
        float lx, float ly, float lz, int face, float near, float far, float* outM16);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_cube_face_view(float ex, float ey, float ez, int face, float* outM16);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_cube_face_fwd(int face, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_shadow_linearize_face_depth(float sd, float near, float far);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_sphere_in_frustum(
        float px, float py, float pz, float r, float cx, float cy, float cz,
        float lx, float ly, float lz, float fovy, float aspect, float near, float far);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_receiver_planes(
        float cx, float cy, float cz, float fx, float fy, float fz,
        float fovy, float aspect, float near, float far, float slack, float* outPlanes24);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_reaches(
        float* planes24, float p0x, float p0y, float p0z, float r0, float p1x, float p1y, float p1z, float r1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_sun_reaches(
        float* planes24, float cx, float cy, float cz, float r, float dx, float dy, float dz,
        float fx, float fy, float fz, float along);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_cube_reaches(
        float* planes24, float cx, float cy, float cz, float r, float lx, float ly, float lz, float reach);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_camera_ground_focus(
        float cx, float cy, float cz, float qx, float qy, float qz, float qw, float dist, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_shadow_world_to_ndc(float* vp, float wx, float wy, float wz, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_sky_radius(int k, float rangeM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_sky_dir(int j, float* outXy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_sky_openness(float z, float* heights, nuint len, float rangeM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_sky_term(float dz, float open, float strength, float stepM, float coverM, float riseM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_sky_fit(float extentX, float extentY, int mapSize, float padM, RustTailsSkyFitOut* outFit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_sky_uv(float* vp, float px, float py, float pz, float* outXy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_world_depth_decode(float near, float far, RustTailsWorldDepthDecodeOut* outDec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_world_depth_fold(float* gl, float* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_world_depth_unfold(float* folded, float* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_world_depth_fold_gl(float* gl, float* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_world_depth_pull(float near, float far);

    // =======================================================================
    // 3. Air & Db Tails
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_noise_build_all(
        byte* outR, nuint rLen, byte* outG, nuint gLen, byte* outRg, nuint rgLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_noise_sample(byte* field, nuint len, float u, float v, float w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_step_wind_wave(
        RustTailsAirWindWavePod* w, float dt, float windX, float windY, byte active, byte frontLive, float frontStrength);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_wave_surge_raw(
        float amp, float dirX, float dirY, float phase, float x, float y, float gustMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_grid_shift_f32(float* a, nuint len, int dx, int dy, float none);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_lay_mist_rest(
        float* floor, byte* wet, float* spare, float* mistRest, nuint len,
        int fx0, int fx1, int fy0, int fy1, byte swamp, float hold, RustTailsAirGridBoxOut* outBox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_carry_mist(
        float* floor, float* from, float* to, nuint len,
        int fx0, int fx1, int fy0, int fy1, int mx0, int mx1, int my0, int my1,
        float byX, float byY, RustTailsAirGridBoxOut* outBox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_step_dusk(float dusk, byte targetFull, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_mist_shown(
        byte mistOn, float dusk, float mist, float gap, float laid, float sourceDepth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_wrap_span(float v, float minV, float span);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_air_edge_fade(
        float px, float py, float feetX, float feetY, float half, float edge);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_seed_pollen(
        float feetX, float feetY, float clock, byte laid, int ox, int oy, float* floor, nuint floorLen,
        Vector3* pos, Vector3* vel, Vector3* kick, float* spin, Vector3* phase, Vector3* rate,
        byte* dark, uint* births, float* born, float* homeUp, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_step_pollen(
        RustTailsAirGrainStepParams* p, float* floor, nuint floorLen, float* gustMasks, nuint gustLen,
        Vector3* pos, Vector3* vel, Vector3* kick, float* spin, Vector3* phase, Vector3* rate,
        byte* dark, float* homeUp, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_air_pack_pollen(
        float clock, float feetX, float feetY, Vector3* pos, byte* dark, float* born, nuint srcN,
        Vector4* into, nuint intoLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_seed_ambient(
        byte layer, float feetX, float feetY, float clock, byte laid, byte indoors, byte night,
        int ox, int oy, int darkW, int darkH, byte darkOutside, int* darkRows, nuint darkRowsLen,
        float* floor, nuint floorLen, Vector3* pos, Vector3* vel, Vector3* kick, float* spin,
        Vector3* phase, Vector3* rate, byte* dark, uint* births, float* born, float* homeUp, byte* variant, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_step_ambient(
        RustTailsAirGrainStepParams* p, float* floor, nuint floorLen, int* darkRows, nuint darkRowsLen,
        float* gustMasks, nuint gustLen, Vector3* pos, Vector3* vel, Vector3* kick, float* spin,
        Vector3* phase, Vector3* rate, byte* dark, float* born, float* homeUp, byte* variant, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_step_drift(
        RustTailsAirDriftStepParams* p, float* floor, nuint floorLen, float* gustMasks, nuint gustLen,
        Vector3* pos, Vector3* vel, float* age, float* life, float* seed, byte* live, nuint n, RustTailsAirDriftStepOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_deflect_drift(
        float ax, float ay, float az, float radius, Vector3* pos, Vector3* vel, byte* live, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_air_vec3_finite(float x, float y, float z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_tile_plan_bucket_fits(int curVerts, int addVerts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_tile_plan_node_parent_valid(int parent, int nodeIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tails_tile_plan_build_faces(
        Vector3* positions, nuint posLen, uint* indices, nuint idxLen, RustTailsTileFaceOut* outFaces, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_tile_fade_tick_batch(
        RustTailsTileFadeBatchParams* p, int* active, nuint activeLen,
        Vector3* tileBmin, Vector3* tileBmax, byte* tileBoxN, byte* tileFogged,
        float* tileFade, float* tileFadeAcc, float* tileReveal, nuint tableLen,
        Vector3* boxLo, Vector3* boxHi, nuint boxLen, RustTailsTileFadeBatchStats* outStats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tails_text_bake_atlas_bytes(int w, int h, int bpp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_text_bake_next_height(int h, int maxH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tails_text_bake_content_key(long contentEdge, byte inModule);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_text_bake_crop_enhance_rgba(
        byte* cov, nuint covLen, nuint w, nuint h, nuint cropW,
        float contrast, float outBright, float outOpacity, byte* outRgba, nuint rgbaLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_text_bake_scale_changed(float baked, float live);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_tails_text_bake_gui_scale(float raw, float* outGuiToPx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_emitter_ch_of_type(int ctlType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_emitter_ch_slot_offset(int block, int ch, int blockCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_emitter_ch_grow_blocks(int curCap, int maxBlocks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_emitter_ch_blend(
        float cx, float cy, float cz, float cw, float tx, float ty, float tz, float tw,
        float weight, byte isExplosion, int ctlType, float* outXyzw);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tails_seam_draw_find_view(
        uint* sceneVals, uint* camVals, nuint len, uint wantScene, uint wantCam);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tails_seam_draw_world_views_sig(
        byte* worldFlags, uint* sceneVals, uint* camVals, byte* camHasRect, nuint len, RustTailsSeamWorldViewSigOut* outSig);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_tails_seam_draw_order_sig(uint* sceneVals, byte* whys, nuint len);

    // =======================================================================
    // Managed Wrappers (Zero-Alloc Hot Paths)
    // =======================================================================

    internal static float P19TailsCullEncodeHlod(int cx, int cy, int mode)
        => cxrs_p19_tails_cull_encode_hlod(cx, cy, mode);

    internal static void P19TailsCullDecodeHlod(float w, out int cx, out int cy, out int mode)
    {
        RustTailsHlodDecoded d = default;
        if (cxrs_p19_tails_cull_decode_hlod(w, &d) != 0)
        {
            cx = d.Cx; cy = d.Cy; mode = d.Mode;
            return;
        }
        cx = cy = mode = 0;
    }

    internal static void P19TailsCullPackSrc(
        int idxCount, long byteOff, int baseVertex, int slot, int batch, int batchStart,
        int idxCount1, long byteOff1, int idxCount2, long byteOff2, out RustTailsCullSrcRec rec)
    {
        RustTailsCullSrcRec tmp = default;
        cxrs_p19_tails_cull_pack_src(idxCount, byteOff, baseVertex, slot, batch, batchStart,
                                     idxCount1, byteOff1, idxCount2, byteOff2, &tmp);
        rec = tmp;
    }

    internal static uint P19TailsCullDispatchGroups(uint drawN, uint groupSize)
        => cxrs_p19_tails_cull_dispatch_groups(drawN, groupSize);

    internal static void P19TailsCullExtractPlanes(in Matrix4x4 vp, Span<float> outPlanes24)
    {
        if (outPlanes24.Length < 24) return;
        Matrix4x4 copy = vp;
        fixed (float* dst = outPlanes24)
            cxrs_p19_tails_cull_extract_planes((float*)&copy, dst);
    }

    internal static bool P19TailsCasterBatchIdle(int dynN, int groupLen, int setsMask)
        => cxrs_p19_tails_caster_batch_idle(dynN, groupLen, setsMask) != 0;

    internal static bool P19TailsCasterUseDynSrc(int moverStaged, int totalStaged, int maxDyn)
        => cxrs_p19_tails_caster_use_dyn_src(moverStaged, totalStaged, maxDyn) != 0;

    internal static bool P19TailsCasterIncCanAppend(int curN, int addN, int curGroups, int newGroups, int curTailGroups, int maxCasters)
        => cxrs_p19_tails_caster_inc_can_append(curN, addN, curGroups, newGroups, curTailGroups, maxCasters) != 0;

    internal static bool P19TailsCasterIncCanTombstone(int curTombs, int addTombs, int curN, int addN, int maxCasters)
        => cxrs_p19_tails_caster_inc_can_tombstone(curTombs, addTombs, curN, addN, maxCasters) != 0;

    internal static int P19TailsCasterCopyDynSrc(
        ReadOnlySpan<int> moverIdx, ReadOnlySpan<int> gAt, void* src, int srcLen, void* dst, int dstLen)
    {
        fixed (int* pM = moverIdx)
        fixed (int* pA = gAt)
            return cxrs_p19_tails_caster_copy_dyn_src(
                pM, (nuint)moverIdx.Length, pA, (nuint)gAt.Length, src, (nuint)srcLen, dst, (nuint)dstLen);
    }

    internal static bool P19TailsCasterAuditDynSrc(
        void* src, int srcLen, int stagedN, void* dst, int dstLen, int dynM, out RustTailsCasterAuditOut audit)
    {
        RustTailsCasterAuditOut tmp = default;
        bool ok = cxrs_p19_tails_caster_audit_dyn_src(
            src, (nuint)srcLen, (nuint)Math.Max(stagedN, 0), dst, (nuint)dstLen, (nuint)Math.Max(dynM, 0), &tmp) != 0;
        audit = tmp;
        return ok;
    }

    internal static bool P19TailsCasterTallyTexMask(Span<int> keys, int tex)
    {
        fixed (int* p = keys)
            return cxrs_p19_tails_caster_tally_tex_mask(p, (nuint)keys.Length, tex) != 0;
    }

    internal static int P19TailsCasterEventFacesSpheres(Vector3 pos, float far, void* spheres, int count, int initMask)
        => cxrs_p19_tails_caster_event_faces_spheres(pos.X, pos.Y, pos.Z, far, spheres, (nuint)Math.Max(count, 0), initMask);

    internal static int P19TailsCasterEventFacesIndexed(
        Vector3 pos, float far, ReadOnlySpan<int> indices, int start,
        ReadOnlySpan<float> liveCx, ReadOnlySpan<float> liveCy, ReadOnlySpan<float> liveCz, ReadOnlySpan<float> liveR,
        int initMask)
    {
        int liveLen = Math.Min(Math.Min(liveCx.Length, liveCy.Length), Math.Min(liveCz.Length, liveR.Length));
        fixed (int* pi = indices)
        fixed (float* pcx = liveCx)
        fixed (float* pcy = liveCy)
        fixed (float* pcz = liveCz)
        fixed (float* pr = liveR)
            return cxrs_p19_tails_caster_event_faces_indexed(
                pos.X, pos.Y, pos.Z, far, pi, (nuint)indices.Length, (nuint)Math.Max(start, 0),
                pcx, pcy, pcz, pr, (nuint)liveLen, initMask);
    }

    internal static int P19TailsCasterEventFacesRaw(
        Vector3 pos, float far, ReadOnlySpan<float> cx, ReadOnlySpan<float> cy, ReadOnlySpan<float> cz, ReadOnlySpan<float> r,
        int initMask)
    {
        int len = Math.Min(Math.Min(cx.Length, cy.Length), Math.Min(cz.Length, r.Length));
        fixed (float* pcx = cx)
        fixed (float* pcy = cy)
        fixed (float* pcz = cz)
        fixed (float* pr = r)
            return cxrs_p19_tails_caster_event_faces_raw(pos.X, pos.Y, pos.Z, far, pcx, pcy, pcz, pr, (nuint)len, initMask);
    }

    internal static bool P19TailsCasterMovingEventInFit(Vector3 c, Vector3 dir, float radius, float margin, void* spheres, int count)
        => cxrs_p19_tails_caster_moving_event_in_fit(c.X, c.Y, c.Z, dir.X, dir.Y, dir.Z, radius, margin, spheres, (nuint)Math.Max(count, 0)) != 0;

    internal static bool P19TailsStageResFits(int stageLen)
        => stageLen >= 0 && cxrs_p19_tails_stage_res_fits((nuint)stageLen) != 0;

    internal static bool P19TailsStageResGap(int lastFrame, int nowFrame)
        => cxrs_p19_tails_stage_res_gap(lastFrame, nowFrame) != 0;

    internal static bool P19TailsStageResFogFresh(int ranFrame, int frameSeq)
        => cxrs_p19_tails_stage_res_fog_fresh(ranFrame, frameSeq) != 0;

    internal static bool P19TailsStageResAllocUnits(uint nextUnit, uint imageCount, uint historyCount, int unitLimit, out uint newNext)
    {
        uint tmp = nextUnit;
        bool ok = cxrs_p19_tails_stage_res_alloc_units(nextUnit, imageCount, historyCount, unitLimit, &tmp) != 0;
        newNext = tmp;
        return ok;
    }

    private static bool TryUtf8Stack(string s, Span<byte> stack, out byte[]? rented, out int len)
    {
        int max = Encoding.UTF8.GetMaxByteCount(s.Length);
        if (max <= stack.Length)
        {
            rented = null;
            len = Encoding.UTF8.GetBytes(s, stack);
            return true;
        }
        rented = Encoding.UTF8.GetBytes(s);
        len = rented.Length;
        return false;
    }

    internal static bool P19TailsStageResPlainToken(string s)
    {
        Span<byte> buf = stackalloc byte[256];
        if (TryUtf8Stack(s, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) return cxrs_p19_tails_stage_res_plain_token(p, (nuint)len) != 0;
        }
        fixed (byte* p = heap) return cxrs_p19_tails_stage_res_plain_token(p, (nuint)len) != 0;
    }

    internal static bool P19TailsStageResIsIdent(string s)
    {
        Span<byte> buf = stackalloc byte[256];
        if (TryUtf8Stack(s, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) return cxrs_p19_tails_stage_res_is_ident(p, (nuint)len) != 0;
        }
        fixed (byte* p = heap) return cxrs_p19_tails_stage_res_is_ident(p, (nuint)len) != 0;
    }

    internal static bool P19TailsStageResParseBoundedDec(string s, int minV, int maxV, out int val)
    {
        Span<byte> buf = stackalloc byte[64];
        int res;
        if (TryUtf8Stack(s, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) res = cxrs_p19_tails_stage_res_parse_bounded_dec(p, (nuint)len, minV, maxV);
        }
        else
        {
            fixed (byte* p = heap) res = cxrs_p19_tails_stage_res_parse_bounded_dec(p, (nuint)len, minV, maxV);
        }
        val = res >= 0 ? res : 0;
        return res >= 0;
    }

    internal static bool P19TailsStageResParseFormat(string s, out uint fmt, out int bpp)
    {
        Span<byte> buf = stackalloc byte[64];
        RustTailsStageResFormatOut f = default;
        bool ok;
        if (TryUtf8Stack(s, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) ok = cxrs_p19_tails_stage_res_parse_format(p, (nuint)len, &f) != 0;
        }
        else
        {
            fixed (byte* p = heap) ok = cxrs_p19_tails_stage_res_parse_format(p, (nuint)len, &f) != 0;
        }
        fmt = f.GlFormat;
        bpp = f.Bpp;
        return ok;
    }

    internal static int P19TailsStagePoolClampChunks(int requested, int processorCount)
        => cxrs_p19_tails_stage_pool_clamp_chunks(requested, processorCount);

    internal static void P19TailsStagePoolChunkRange(int total, int worker, int chunks, out int from, out int to)
    {
        RustTailsStagePoolRangeOut r = default;
        cxrs_p19_tails_stage_pool_chunk_range(total, worker, chunks, &r);
        from = r.From;
        to = r.To;
    }

    internal static int P19TailsStageRingGrowCap(int cur, int need, int maxCap)
        => cxrs_p19_tails_stage_ring_grow_cap(cur, need, maxCap);

    internal static long P19TailsStagePoolDeadlineTicks(long now, long freq, long limitUs)
        => cxrs_p19_tails_stage_pool_deadline_ticks(now, freq, limitUs);

    internal static bool P19TailsFrameGraphValidate(
        ReadOnlySpan<byte> passIds, ReadOnlySpan<byte> brackets, int expectedPasses, int expectedPhases,
        byte postProcessId, byte postStackId, out int phases)
    {
        RustTailsFrameGraphCheckOut c = default;
        int len = Math.Min(passIds.Length, brackets.Length);
        fixed (byte* pp = passIds)
        fixed (byte* pb = brackets)
            cxrs_p19_tails_frame_graph_validate(
                pp, pb, (nuint)len, (nuint)Math.Max(expectedPasses, 0), expectedPhases, postProcessId, postStackId, &c);
        phases = c.Phases;
        return c.Ok != 0;
    }

    internal static int P19TailsFrameInputsNextCap(int cur, int need)
        => cxrs_p19_tails_frame_inputs_next_cap(cur, need);

    internal static bool P19TailsPassRegistryCanRegister(bool isSealed, int count, int maxPasses)
        => cxrs_p19_tails_pass_registry_can_register(isSealed ? (byte)1 : (byte)0, count, maxPasses) != 0;

    internal static int P19TailsStd140BlockBytes(int structSize)
        => cxrs_p19_tails_std140_block_bytes(structSize);

    internal static int P19TailsStd140MemberOffset(string body, string name, bool scalarLayout, out int size)
    {
        Span<byte> bBuf = stackalloc byte[1024];
        Span<byte> nBuf = stackalloc byte[128];
        bool bStack = TryUtf8Stack(body, bBuf, out byte[]? bHeap, out int bLen);
        bool nStack = TryUtf8Stack(name, nBuf, out byte[]? nHeap, out int nLen);
        RustTailsStd140OffsetOut r = default;
        fixed (byte* pb = bStack ? bBuf : bHeap)
        fixed (byte* pn = nStack ? nBuf : nHeap)
            cxrs_p19_tails_std140_member_offset(pb, (nuint)bLen, pn, (nuint)nLen, scalarLayout ? (byte)1 : (byte)0, &r);
        size = r.Size;
        return r.Offset;
    }

    internal static bool P19TailsShaderTakeExpansion(ref int expansions, ref bool exceeded)
    {
        int e = expansions;
        byte ex = exceeded ? (byte)1 : (byte)0;
        bool ok = cxrs_p19_tails_shader_budget_take_expansion(&e, &ex) != 0;
        expansions = e;
        exceeded = ex != 0;
        return ok;
    }

    internal static bool P19TailsShaderTakeChars(ref int chars, int count, ref bool exceeded)
    {
        int c = chars;
        byte ex = exceeded ? (byte)1 : (byte)0;
        bool ok = cxrs_p19_tails_shader_budget_take_chars(&c, count, &ex) != 0;
        chars = c;
        exceeded = ex != 0;
        return ok;
    }

    internal static string P19TailsShaderParseIncludeLine(string line)
    {
        Span<byte> buf = stackalloc byte[512];
        RustTailsShaderSliceBoundsOut b = default;
        if (TryUtf8Stack(line, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) cxrs_p19_tails_shader_parse_include_line(p, (nuint)len, &b);
            return b.Found != 0 ? Encoding.UTF8.GetString(buf.Slice(b.Start, b.Len)) : "";
        }
        fixed (byte* p = heap) cxrs_p19_tails_shader_parse_include_line(p, (nuint)len, &b);
        return b.Found != 0 && heap != null ? Encoding.UTF8.GetString(heap, b.Start, b.Len) : "";
    }

    internal static bool P19TailsShaderIsValidEmbeddedName(string name)
    {
        Span<byte> buf = stackalloc byte[128];
        if (TryUtf8Stack(name, buf, out byte[]? heap, out int len))
        {
            fixed (byte* p = buf) return cxrs_p19_tails_shader_is_valid_embedded_name(p, (nuint)len) != 0;
        }
        fixed (byte* p = heap) return cxrs_p19_tails_shader_is_valid_embedded_name(p, (nuint)len) != 0;
    }

    internal static bool P19TailsSpirvIsModule(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes)
            return cxrs_p19_tails_spirv_is_module(p, (nuint)bytes.Length) != 0;
    }

    internal static bool P19TailsSpirvValidate(ReadOnlySpan<byte> bytes, byte stage, out RustTailsSpirvValidateOut res)
    {
        RustTailsSpirvValidateOut tmp = default;
        fixed (byte* p = bytes)
            cxrs_p19_tails_spirv_validate(p, (nuint)bytes.Length, stage, &tmp);
        res = tmp;
        return tmp.Valid != 0;
    }

    internal static bool P19TailsTexSlotsCheckContract()
        => cxrs_p19_tails_tex_slots_check_contract() != 0;

    internal static int P19TailsTexSlotsFindCollision(ReadOnlySpan<uint> units, ReadOnlySpan<ulong> nameHashes)
    {
        int n = Math.Min(units.Length, nameHashes.Length);
        fixed (uint* pu = units)
        fixed (ulong* ph = nameHashes)
            return cxrs_p19_tails_tex_slots_find_collision(pu, ph, (nuint)n);
    }

    internal static float P19TailsShadowCascadeRadius(int i, int count, float maxDist)
        => cxrs_p19_tails_shadow_cascade_radius(i, count, maxDist);

    internal static float P19TailsShadowSunPenumbraScale(float angleDeg, int mapSize)
        => cxrs_p19_tails_shadow_sun_penumbra_scale(angleDeg, mapSize);

    internal static bool P19TailsShadowLatchUpX(bool upX, Vector3 lightDir)
        => cxrs_p19_tails_shadow_latch_up_x(upX ? (byte)1 : (byte)0, lightDir.X, lightDir.Y, lightDir.Z) != 0;

    internal static Vector3 P19TailsShadowNormalizeDir(Vector3 v)
    {
        Vector3 o = default;
        cxrs_p19_tails_shadow_normalize_dir(v.X, v.Y, v.Z, (float*)&o);
        return o;
    }

    internal static Vector3 P19TailsShadowPerpUp(Vector3 dir)
    {
        Vector3 o = default;
        cxrs_p19_tails_shadow_perp_up(dir.X, dir.Y, dir.Z, (float*)&o);
        return o;
    }

    internal static Matrix4x4 P19TailsShadowDirectionalVp(
        Vector3 lightDir, Vector3 center, float radius, float upstreamMargin, int mapSize, bool? upX)
    {
        sbyte mode = upX is bool x ? (x ? (sbyte)1 : (sbyte)0) : (sbyte)-1;
        Matrix4x4 m = default;
        cxrs_p19_tails_shadow_directional_vp(
            lightDir.X, lightDir.Y, lightDir.Z, center.X, center.Y, center.Z, radius, upstreamMargin, mapSize, mode, (float*)&m);
        return m;
    }

    internal static Matrix4x4 P19TailsShadowPointFaceVp(Vector3 lightPos, int face, float near, float far)
    {
        Matrix4x4 m = default;
        cxrs_p19_tails_shadow_point_face_vp(lightPos.X, lightPos.Y, lightPos.Z, face, near, far, (float*)&m);
        return m;
    }

    internal static Matrix4x4 P19TailsShadowCubeFaceView(Vector3 eye, int face)
    {
        Matrix4x4 m = default;
        cxrs_p19_tails_shadow_cube_face_view(eye.X, eye.Y, eye.Z, face, (float*)&m);
        return m;
    }

    internal static Vector3 P19TailsShadowCubeFaceFwd(int face)
    {
        Vector3 o = default;
        cxrs_p19_tails_shadow_cube_face_fwd(face, (float*)&o);
        return o;
    }

    internal static float P19TailsShadowLinearizeFaceDepth(float sd, float near, float far)
        => cxrs_p19_tails_shadow_linearize_face_depth(sd, near, far);

    internal static bool P19TailsShadowSphereInFrustum(
        Vector3 p, float r, Vector3 camPos, Vector3 lookAt, float fovy, float aspect, float near, float far)
        => cxrs_p19_tails_shadow_sphere_in_frustum(
            p.X, p.Y, p.Z, r, camPos.X, camPos.Y, camPos.Z, lookAt.X, lookAt.Y, lookAt.Z, fovy, aspect, near, far) != 0;

    internal static void P19TailsShadowReceiverPlanes(
        Vector3 camPos, Vector3 camFwd, float fovy, float aspect, float near, float far, float slack, Span<float> outPlanes24)
    {
        if (outPlanes24.Length < 24) return;
        fixed (float* dst = outPlanes24)
            cxrs_p19_tails_shadow_receiver_planes(
                camPos.X, camPos.Y, camPos.Z, camFwd.X, camFwd.Y, camFwd.Z, fovy, aspect, near, far, slack, dst);
    }

    internal static bool P19TailsShadowReaches(ReadOnlySpan<float> planes24, Vector3 p0, float r0, Vector3 p1, float r1)
    {
        if (planes24.Length < 24) return true;
        fixed (float* pl = planes24)
            return cxrs_p19_tails_shadow_reaches(pl, p0.X, p0.Y, p0.Z, r0, p1.X, p1.Y, p1.Z, r1) != 0;
    }

    internal static bool P19TailsShadowSunReaches(
        ReadOnlySpan<float> planes24, Vector3 c, float r, Vector3 dir, Vector3 focus, float along)
    {
        if (planes24.Length < 24) return true;
        fixed (float* pl = planes24)
            return cxrs_p19_tails_shadow_sun_reaches(pl, c.X, c.Y, c.Z, r, dir.X, dir.Y, dir.Z, focus.X, focus.Y, focus.Z, along) != 0;
    }

    internal static bool P19TailsShadowCubeReaches(ReadOnlySpan<float> planes24, Vector3 c, float r, Vector3 light, float reach)
    {
        if (planes24.Length < 24) return true;
        fixed (float* pl = planes24)
            return cxrs_p19_tails_shadow_cube_reaches(pl, c.X, c.Y, c.Z, r, light.X, light.Y, light.Z, reach) != 0;
    }

    internal static Vector3 P19TailsShadowCameraGroundFocus(Vector3 camPos, Quaternion camRot, float dist)
    {
        Vector3 o = default;
        cxrs_p19_tails_shadow_camera_ground_focus(camPos.X, camPos.Y, camPos.Z, camRot.X, camRot.Y, camRot.Z, camRot.W, dist, (float*)&o);
        return o;
    }

    internal static Vector3 P19TailsShadowWorldToNdc(in Matrix4x4 vp, Vector3 world)
    {
        Matrix4x4 copy = vp;
        Vector3 o = default;
        cxrs_p19_tails_shadow_world_to_ndc((float*)&copy, world.X, world.Y, world.Z, (float*)&o);
        return o;
    }

    internal static float P19TailsSkyRadius(int k, float rangeM)
        => cxrs_p19_tails_sky_radius(k, rangeM);

    internal static Vector2 P19TailsSkyDir(int j)
    {
        Vector2 o = default;
        cxrs_p19_tails_sky_dir(j, (float*)&o);
        return o;
    }

    internal static float P19TailsSkyOpenness(float z, ReadOnlySpan<float> heights, float rangeM)
    {
        fixed (float* p = heights)
            return cxrs_p19_tails_sky_openness(z, p, (nuint)heights.Length, rangeM);
    }

    internal static float P19TailsSkyTerm(float dz, float open, float strength, float stepM, float coverM, float riseM)
        => cxrs_p19_tails_sky_term(dz, open, strength, stepM, coverM, riseM);

    internal static bool P19TailsSkyFit(Vector2 extent, int mapSize, float padM, out RustTailsSkyFitOut fit)
    {
        RustTailsSkyFitOut tmp = default;
        cxrs_p19_tails_sky_fit(extent.X, extent.Y, mapSize, padM, &tmp);
        fit = tmp;
        return tmp.Valid != 0;
    }

    internal static Vector2 P19TailsSkyUv(in Matrix4x4 vp, Vector3 p)
    {
        Matrix4x4 copy = vp;
        Vector2 o = default;
        cxrs_p19_tails_sky_uv((float*)&copy, p.X, p.Y, p.Z, (float*)&o);
        return o;
    }

    internal static (float A, float B) P19TailsWorldDepthDecode(float near, float far)
    {
        RustTailsWorldDepthDecodeOut d = default;
        cxrs_p19_tails_world_depth_decode(near, far, &d);
        return (d.A, d.B);
    }

    internal static Matrix4x4 P19TailsWorldDepthFold(in Matrix4x4 gl)
    {
        Matrix4x4 src = gl, dst = default;
        cxrs_p19_tails_world_depth_fold((float*)&src, (float*)&dst);
        return dst;
    }

    internal static Matrix4x4 P19TailsWorldDepthUnfold(in Matrix4x4 folded)
    {
        Matrix4x4 src = folded, dst = default;
        cxrs_p19_tails_world_depth_unfold((float*)&src, (float*)&dst);
        return dst;
    }

    internal static Matrix4x4 P19TailsWorldDepthFoldGl(in Matrix4x4 gl)
    {
        Matrix4x4 src = gl, dst = default;
        cxrs_p19_tails_world_depth_fold_gl((float*)&src, (float*)&dst);
        return dst;
    }

    internal static float P19TailsWorldDepthPull(float near, float far)
        => cxrs_p19_tails_world_depth_pull(near, far);

    internal static bool P19TailsAirNoiseBuildAll(byte[] outR, byte[] outG, byte[] outRg)
    {
        fixed (byte* pr = outR)
        fixed (byte* pg = outG)
        fixed (byte* prg = outRg)
            return cxrs_p19_tails_air_noise_build_all(
                pr, (nuint)outR.Length, pg, (nuint)outG.Length, prg, (nuint)outRg.Length) != 0;
    }

    internal static float P19TailsAirNoiseSample(byte[] field, float u, float v, float w)
    {
        fixed (byte* p = field)
            return cxrs_p19_tails_air_noise_sample(p, (nuint)field.Length, u, v, w);
    }

    internal static void P19TailsAirStepWindWave(
        ref RustTailsAirWindWavePod w, float dt, Vector2 wind, bool active, bool frontLive, float frontStrength)
    {
        fixed (RustTailsAirWindWavePod* pw = &w)
            cxrs_p19_tails_air_step_wind_wave(
                pw, dt, wind.X, wind.Y, active ? (byte)1 : (byte)0, frontLive ? (byte)1 : (byte)0, frontStrength);
    }

    internal static float P19TailsAirWaveSurgeRaw(float amp, Vector2 dir, float phase, float x, float y, float gustMask)
        => cxrs_p19_tails_air_wave_surge_raw(amp, dir.X, dir.Y, phase, x, y, gustMask);

    internal static void P19TailsAirGridShiftF32(float[] a, int dx, int dy, float none)
    {
        fixed (float* p = a)
            cxrs_p19_tails_air_grid_shift_f32(p, (nuint)a.Length, dx, dy, none);
    }

    internal static RustTailsAirGridBoxOut P19TailsAirLayMistRest(
        float[] floor, ReadOnlySpan<bool> wet, float[] spare, float[] mistRest,
        int fx0, int fx1, int fy0, int fy1, bool swamp, float hold)
    {
        RustTailsAirGridBoxOut box = default;
        int len = Math.Min(Math.Min(floor.Length, wet.Length), Math.Min(spare.Length, mistRest.Length));
        fixed (float* pfl = floor)
        fixed (bool* pwt = wet)
        fixed (float* psp = spare)
        fixed (float* pmr = mistRest)
            cxrs_p19_tails_air_lay_mist_rest(
                pfl, (byte*)pwt, psp, pmr, (nuint)len, fx0, fx1, fy0, fy1, swamp ? (byte)1 : (byte)0, hold, &box);
        return box;
    }

    internal static RustTailsAirGridBoxOut P19TailsAirCarryMist(
        float[] floor, float[] from, float[] to,
        int fx0, int fx1, int fy0, int fy1, int mx0, int mx1, int my0, int my1, Vector2 by)
    {
        RustTailsAirGridBoxOut box = default;
        int len = Math.Min(floor.Length, Math.Min(from.Length, to.Length));
        fixed (float* pfl = floor)
        fixed (float* pfr = from)
        fixed (float* pto = to)
            cxrs_p19_tails_air_carry_mist(
                pfl, pfr, pto, (nuint)len, fx0, fx1, fy0, fy1, mx0, mx1, my0, my1, by.X, by.Y, &box);
        return box;
    }

    internal static float P19TailsAirStepDusk(float dusk, bool targetFull, float dt)
        => cxrs_p19_tails_air_step_dusk(dusk, targetFull ? (byte)1 : (byte)0, dt);

    internal static float P19TailsAirMistShown(bool mistOn, float dusk, float mist, float gap, float laid, float sourceDepth)
        => cxrs_p19_tails_air_mist_shown(mistOn ? (byte)1 : (byte)0, dusk, mist, gap, laid, sourceDepth);

    internal static float P19TailsAirWrapSpan(float v, float minV, float span)
        => cxrs_p19_tails_air_wrap_span(v, minV, span);

    internal static float P19TailsAirEdgeFade(Vector3 p, Vector2 feet, float half, float edge)
        => cxrs_p19_tails_air_edge_fade(p.X, p.Y, feet.X, feet.Y, half, edge);

    internal static void P19TailsAirSeedPollen(
        Vector2 feet, float clock, bool laid, int ox, int oy, float[] floor,
        Vector3[] pos, Vector3[] vel, Vector3[] kick, float[] spin, Vector3[] phase, Vector3[] rate,
        bool[] dark, uint[] births, float[] born, float[] homeUp)
    {
        fixed (float* pfl = floor)
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (Vector3* pk = kick)
        fixed (float* ps = spin)
        fixed (Vector3* pph = phase)
        fixed (Vector3* pr = rate)
        fixed (bool* pd = dark)
        fixed (uint* pbi = births)
        fixed (float* pbo = born)
        fixed (float* phu = homeUp)
            cxrs_p19_tails_air_seed_pollen(
                feet.X, feet.Y, clock, laid ? (byte)1 : (byte)0, ox, oy, pfl, (nuint)floor.Length,
                pp, pv, pk, ps, pph, pr, (byte*)pd, pbi, pbo, phu, (nuint)pos.Length);
    }

    internal static void P19TailsAirStepPollen(
        in RustTailsAirGrainStepParams p, float[] floor, ReadOnlySpan<float> gustMasks,
        Vector3[] pos, Vector3[] vel, Vector3[] kick, float[] spin, Vector3[] phase, Vector3[] rate,
        bool[] dark, float[] homeUp)
    {
        RustTailsAirGrainStepParams copy = p;
        fixed (float* pfl = floor)
        fixed (float* pgm = gustMasks)
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (Vector3* pk = kick)
        fixed (float* ps = spin)
        fixed (Vector3* pph = phase)
        fixed (Vector3* pr = rate)
        fixed (bool* pd = dark)
        fixed (float* phu = homeUp)
            cxrs_p19_tails_air_step_pollen(
                &copy, pfl, (nuint)floor.Length, pgm, (nuint)gustMasks.Length,
                pp, pv, pk, ps, pph, pr, (byte*)pd, phu, (nuint)pos.Length);
    }

    internal static int P19TailsAirPackPollen(
        float clock, Vector2 feet, Vector3[] pos, bool[] dark, float[] born, Span<Vector4> into)
    {
        fixed (Vector3* pp = pos)
        fixed (bool* pd = dark)
        fixed (float* pbo = born)
        fixed (Vector4* pi = into)
            return cxrs_p19_tails_air_pack_pollen(
                clock, feet.X, feet.Y, pp, (byte*)pd, pbo, (nuint)pos.Length, pi, (nuint)into.Length);
    }

    internal static void P19TailsAirSeedAmbient(
        byte layer, Vector2 feet, float clock, bool laid, bool indoors, bool night,
        int ox, int oy, int darkW, int darkH, bool darkOutside, int[] darkRows, float[] floor,
        Vector3[] pos, Vector3[] vel, Vector3[] kick, float[] spin, Vector3[] phase, Vector3[] rate,
        bool[] dark, uint[] births, float[] born, float[] homeUp, byte[] variant)
    {
        fixed (int* pdr = darkRows)
        fixed (float* pfl = floor)
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (Vector3* pk = kick)
        fixed (float* ps = spin)
        fixed (Vector3* pph = phase)
        fixed (Vector3* pr = rate)
        fixed (bool* pd = dark)
        fixed (uint* pbi = births)
        fixed (float* pbo = born)
        fixed (float* phu = homeUp)
        fixed (byte* pvar = variant)
            cxrs_p19_tails_air_seed_ambient(
                layer, feet.X, feet.Y, clock, laid ? (byte)1 : (byte)0, indoors ? (byte)1 : (byte)0,
                night ? (byte)1 : (byte)0, ox, oy, darkW, darkH, darkOutside ? (byte)1 : (byte)0,
                pdr, (nuint)darkRows.Length, pfl, (nuint)floor.Length,
                pp, pv, pk, ps, pph, pr, (byte*)pd, pbi, pbo, phu, pvar, (nuint)pos.Length);
    }

    internal static void P19TailsAirStepAmbient(
        in RustTailsAirGrainStepParams p, float[] floor, int[] darkRows, ReadOnlySpan<float> gustMasks,
        Vector3[] pos, Vector3[] vel, Vector3[] kick, float[] spin, Vector3[] phase, Vector3[] rate,
        bool[] dark, float[] born, float[] homeUp, byte[] variant)
    {
        RustTailsAirGrainStepParams copy = p;
        fixed (float* pfl = floor)
        fixed (int* pdr = darkRows)
        fixed (float* pgm = gustMasks)
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (Vector3* pk = kick)
        fixed (float* ps = spin)
        fixed (Vector3* pph = phase)
        fixed (Vector3* pr = rate)
        fixed (bool* pd = dark)
        fixed (float* pbo = born)
        fixed (float* phu = homeUp)
        fixed (byte* pvar = variant)
            cxrs_p19_tails_air_step_ambient(
                &copy, pfl, (nuint)floor.Length, pdr, (nuint)darkRows.Length, pgm, (nuint)gustMasks.Length,
                pp, pv, pk, ps, pph, pr, (byte*)pd, pbo, phu, pvar, (nuint)pos.Length);
    }

    internal static RustTailsAirDriftStepOut P19TailsAirStepDrift(
        in RustTailsAirDriftStepParams p, float[] floor, ReadOnlySpan<float> gustMasks,
        Vector3[] pos, Vector3[] vel, float[] age, float[] life, float[] seed, bool[] live)
    {
        RustTailsAirDriftStepParams copy = p;
        RustTailsAirDriftStepOut res = default;
        fixed (float* pfl = floor)
        fixed (float* pgm = gustMasks)
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (float* pa = age)
        fixed (float* pl = life)
        fixed (float* ps = seed)
        fixed (bool* plv = live)
            cxrs_p19_tails_air_step_drift(
                &copy, pfl, (nuint)floor.Length, pgm, (nuint)gustMasks.Length,
                pp, pv, pa, pl, ps, (byte*)plv, (nuint)pos.Length, &res);
        return res;
    }

    internal static void P19TailsAirDeflectDrift(Vector3 at, float radius, Vector3[] pos, Vector3[] vel, bool[] live)
    {
        fixed (Vector3* pp = pos)
        fixed (Vector3* pv = vel)
        fixed (bool* plv = live)
            cxrs_p19_tails_air_deflect_drift(at.X, at.Y, at.Z, radius, pp, pv, (byte*)plv, (nuint)pos.Length);
    }

    internal static bool P19TailsAirVec3Finite(Vector3 v)
        => cxrs_p19_tails_air_vec3_finite(v.X, v.Y, v.Z) != 0;

    internal static bool P19TailsTilePlanBucketFits(int curVerts, int addVerts)
        => cxrs_p19_tails_tile_plan_bucket_fits(curVerts, addVerts) != 0;

    internal static bool P19TailsTilePlanNodeParentValid(int parent, int nodeIdx)
        => cxrs_p19_tails_tile_plan_node_parent_valid(parent, nodeIdx) != 0;

    internal static int P19TailsTilePlanBuildFaces(Vector3[] positions, uint[] indices, Span<RustTailsTileFaceOut> outFaces)
    {
        fixed (Vector3* pp = positions)
        fixed (uint* pi = indices)
        fixed (RustTailsTileFaceOut* po = outFaces)
            return (int)cxrs_p19_tails_tile_plan_build_faces(
                pp, (nuint)positions.Length, pi, (nuint)indices.Length, po, (nuint)outFaces.Length);
    }

    internal static RustTailsTileFadeBatchStats P19TailsTileFadeTickBatch(
        in RustTailsTileFadeBatchParams p, ReadOnlySpan<int> active,
        Vector3[] tileBmin, Vector3[] tileBmax, byte[] tileBoxN, bool[] tileFogged,
        float[] tileFade, float[] tileFadeAcc, float[] tileReveal,
        Vector3[] boxLo, Vector3[] boxHi)
    {
        RustTailsTileFadeBatchParams copy = p;
        RustTailsTileFadeBatchStats stats = default;
        int tableLen = Math.Min(Math.Min(tileBmin.Length, tileBmax.Length),
                       Math.Min(Math.Min(tileBoxN.Length, tileFogged.Length),
                                Math.Min(tileFade.Length, Math.Min(tileFadeAcc.Length, tileReveal.Length))));
        int boxLen = Math.Min(boxLo.Length, boxHi.Length);
        fixed (int* pa = active)
        fixed (Vector3* pbmin = tileBmin)
        fixed (Vector3* pbmax = tileBmax)
        fixed (byte* pbn = tileBoxN)
        fixed (bool* pfog = tileFogged)
        fixed (float* ptf = tileFade)
        fixed (float* ptfa = tileFadeAcc)
        fixed (float* ptr = tileReveal)
        fixed (Vector3* pblo = boxLo)
        fixed (Vector3* pbhi = boxHi)
            cxrs_p19_tails_tile_fade_tick_batch(
                &copy, pa, (nuint)active.Length, pbmin, pbmax, pbn, (byte*)pfog,
                ptf, ptfa, ptr, (nuint)tableLen, pblo, pbhi, (nuint)boxLen, &stats);
        return stats;
    }

    internal static long P19TailsTextBakeAtlasBytes(int w, int h, int bpp)
        => cxrs_p19_tails_text_bake_atlas_bytes(w, h, bpp);

    internal static int P19TailsTextBakeNextHeight(int h, int maxH)
        => cxrs_p19_tails_text_bake_next_height(h, maxH);

    internal static long P19TailsTextBakeContentKey(long contentEdge, bool inModule)
        => cxrs_p19_tails_text_bake_content_key(contentEdge, inModule ? (byte)1 : (byte)0);

    internal static bool P19TailsTextBakeCropEnhanceRgba(
        byte* cov, int covLen, int w, int h, int cropW, float contrast, float outBright, float outOpacity,
        byte* outRgba, int rgbaLen)
        => cxrs_p19_tails_text_bake_crop_enhance_rgba(
            cov, (nuint)Math.Max(covLen, 0), (nuint)Math.Max(w, 0), (nuint)Math.Max(h, 0), (nuint)Math.Max(cropW, 0),
            contrast, outBright, outOpacity, outRgba, (nuint)Math.Max(rgbaLen, 0)) != 0;

    internal static bool P19TailsTextBakeScaleChanged(float baked, float live)
        => cxrs_p19_tails_text_bake_scale_changed(baked, live) != 0;

    internal static float P19TailsTextBakeGuiScale(float raw, out float guiToPx)
    {
        float g2p = 0.01f;
        float s = cxrs_p19_tails_text_bake_gui_scale(raw, &g2p);
        guiToPx = g2p;
        return s;
    }

    internal static int P19TailsEmitterChOfType(int ctlType)
        => cxrs_p19_tails_emitter_ch_of_type(ctlType);

    internal static int P19TailsEmitterChSlotOffset(int block, int ch, int blockCount)
        => cxrs_p19_tails_emitter_ch_slot_offset(block, ch, blockCount);

    internal static int P19TailsEmitterChGrowBlocks(int curCap, int maxBlocks)
        => cxrs_p19_tails_emitter_ch_grow_blocks(curCap, maxBlocks);

    internal static Vector4 P19TailsEmitterChBlend(Vector4 cur, Vector4 target, float weight, bool isExplosion, int ctlType)
    {
        Vector4 o = default;
        cxrs_p19_tails_emitter_ch_blend(
            cur.X, cur.Y, cur.Z, cur.W, target.X, target.Y, target.Z, target.W,
            weight, isExplosion ? (byte)1 : (byte)0, ctlType, (float*)&o);
        return o;
    }

    internal static int P19TailsSeamDrawFindView(ReadOnlySpan<uint> sceneVals, ReadOnlySpan<uint> camVals, uint wantScene, uint wantCam)
    {
        int n = Math.Min(sceneVals.Length, camVals.Length);
        fixed (uint* ps = sceneVals)
        fixed (uint* pc = camVals)
            return cxrs_p19_tails_seam_draw_find_view(ps, pc, (nuint)n, wantScene, wantCam);
    }

    internal static RustTailsSeamWorldViewSigOut P19TailsSeamDrawWorldViewsSig(
        ReadOnlySpan<byte> worldFlags, ReadOnlySpan<uint> sceneVals, ReadOnlySpan<uint> camVals, ReadOnlySpan<byte> camHasRect)
    {
        RustTailsSeamWorldViewSigOut res = default;
        int n = Math.Min(Math.Min(worldFlags.Length, sceneVals.Length), Math.Min(camVals.Length, camHasRect.Length));
        fixed (byte* pw = worldFlags)
        fixed (uint* ps = sceneVals)
        fixed (uint* pc = camVals)
        fixed (byte* pr = camHasRect)
            cxrs_p19_tails_seam_draw_world_views_sig(pw, ps, pc, pr, (nuint)n, &res);
        return res;
    }

    internal static ulong P19TailsSeamDrawOrderSig(ReadOnlySpan<uint> sceneVals, ReadOnlySpan<byte> whys)
    {
        int n = Math.Min(sceneVals.Length, whys.Length);
        fixed (uint* ps = sceneVals)
        fixed (byte* pw = whys)
            return cxrs_p19_tails_seam_draw_order_sig(ps, pw, (nuint)n);
    }
}
