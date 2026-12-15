using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Verified fluid water quality tier ripple grid, coverage, substep, particle, snap, and subdivision edge limits.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidQualitySpec
{
    public uint GridSize;
    public uint WorldSpanM;
    public uint MaxSubsteps;
    public uint ParticleCap;
    public uint SnapCells;
    public uint MaxEdgeMm;
}

/// <summary>Per-frame fluid water simulation summary returned from Rust <c>FluidWaterCore</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidFrameSummary
{
    public uint GridSize;
    public uint WorldSpanM;
    public uint ParticleCap;
    public uint Substeps;
    public uint MaxEdgeMm;
    public float OriginWx;
    public float OriginWy;
    public int ShiftX;
    public int ShiftY;
    public byte NeedsReset;
    public byte FftInitDirty;
    public byte FftReady;
    public byte QualityChanged;
    public byte ObsDirty;
    public byte ObsReady;
    private byte _pad0;
    private byte _pad1;
}

/// <summary>4-lane 32-bit integer vector matching GLSL std140 <c>ivec4</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidInt4
{
    public int X;
    public int Y;
    public int Z;
    public int W;
}

/// <summary>16-element mover vector table for <see cref="CxFluidBlockRaw"/>.</summary>
[InlineArray(16)]
public struct CxFluidMoverArray
{
    private Vector4 _element0;
}

/// <summary>Exact 656-byte (<c>(9 + 32) * 16</c>) std140 <c>CxFluid</c> UBO matching Rust <c>FluidBlockRaw</c> and <c>cx_fluidblk.glsl</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidBlockRaw
{
    /// <summary>(originWx, originWy, worldSpanM, invSpan) -> uFlOrigin</summary>
    public Vector4 Origin;
    /// <summary>(substepDtSec, simTimeSec, cellSizeM, rainRate) -> uFlTime</summary>
    public Vector4 Time;
    /// <summary>(shiftX, shiftY, gridSize, invGrid) -> uFlShift</summary>
    public Vector4 Shift;
    /// <summary>(windDirX, windDirY, windSpeed, waveHeightScale) -> uFlWind</summary>
    public Vector4 Wind;
    /// <summary>(clarity, caustics, foam, splashStrength) -> uFlLook</summary>
    public Vector4 Look;
    /// <summary>(moverCount, particleCap, flags, frameSeed) -> uFlCounts</summary>
    public CxFluidInt4 Counts;
    /// <summary>(oceanL0M, oceanL1M, chopScale, refWaterZ) -> uFlOcean</summary>
    public Vector4 Ocean;
    /// <summary>(obsMinX, obsMinY, obsSpanM, invObsSpan) -> uFlObsBounds</summary>
    public Vector4 ObsBounds;
    /// <summary>(riverVx, riverVy, turbulence, foamMult) -> uFlRiver</summary>
    public Vector4 River;
    /// <summary>Mover world positions and radii: (x, y, z, radiusM) -> uFlMoverPos</summary>
    public CxFluidMoverArray MoverPos;
    /// <summary>Mover velocities and wake strengths: (vx, vy, vz, strength) -> uFlMoverVel</summary>
    public CxFluidMoverArray MoverVel;
}

/// <summary>Sanitized per-run MTR river/fluid flow uniforms (<c>uFlFlow</c> + <c>uFlFlowTune</c>, 32 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidFlowParams
{
    /// <summary>(dirX, dirY, speedMps, flowSpace) -> uFlFlow</summary>
    public Vector4 Flow;
    /// <summary>(turbulence, foamMult, mode, hasFlowMap) -> uFlFlowTune</summary>
    public Vector4 Tune;
}

/// Per-object submersion wetness step output returned from Rust <c>step_wet_object_f32</c> (32 bytes).
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidWetStep
{
    public uint LevelMs;
    public uint LineRelMm;
    public uint WetQ;
    public uint WetTopZQ;
    public float Wetness;
    public float WetTopZ;
    public float DripRate;
    public uint Active;
}

/// <summary>Subdivided water surface vertex matching Rust <c>SubdivWaterVert</c> and <c>cx_flwater_vs</c> (36 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidWaterVert
{
    public float Px;
    public float Py;
    public float Pz;
    public float U;
    public float V;
    public float Nx;
    public float Ny;
    public float Nz;
    public float DrawSlot;
}

/// <summary>Merged world-space XY extent and elevation of one water level band for exact 3D waterline wall slicing (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidWaterSliceBand
{
    public float MinX;
    public float MaxX;
    public float MinY;
    public float MaxY;
    public float WaterZ;
}

/// <summary>One 2D waterline wall contour segment (local or world XY) with encoded wall height code (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFluidWaterWallSegment
{
    public float X0;
    public float Y0;
    public float X1;
    public float Y1;
    public byte Code;
    private byte _pad0;
    private byte _pad1;
    private byte _pad2;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_fluid_water_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_free(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_reset(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_quality_spec(byte tier, CxFluidQualitySpec* outSpec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_fluid_water_ubo_stride(nuint blockBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_fluid_water_ubo_offset(uint sliceIdx, nuint blockBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_frame(
        nint ptr,
        uint sceneId,
        int frameSeq,
        byte qualityTier,
        float focusX,
        float focusY,
        float focusZ,
        float windX,
        float windY,
        float rainRate,
        float dt,
        CxFluidFrameSummary* outSummary);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_set_movers(
        nint ptr,
        Vector4* pos,
        Vector4* vel,
        uint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_pack_block(
        nint ptr,
        uint substepIdx,
        byte consumeReset,
        byte splashesOn,
        float clarity,
        float caustics,
        float foam,
        float splashStrength,
        CxFluidBlockRaw* outBlock);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_take_fft_init_dirty(nint core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_mark_fft_init_dirty(nint core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_set_fft_ready(nint core, byte ready);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_set_water_z(nint core, float waterZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_set_wave_scale(nint core, float waveScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_take_obs_dirty(nint core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_mark_obs_dirty(nint core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_water_set_obs_ready(nint core, byte ready);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_subdiv_count(
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float worldScale,
        float maxEdgeM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_subdiv_next_edge_mm(
        uint curEdgeMm,
        uint exactVerts,
        uint maxVerts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_subdivide(
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float worldScale,
        float maxEdgeM,
        float drawSlot,
        CxFluidWaterVert* outVerts,
        uint outCapVerts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_water_step_wetness(
        uint prevLevelMs,
        uint prevLineRelMm,
        float dtSec,
        byte inWater,
        float submersionM,
        float baseZM,
        CxFluidWetStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_pack_wet_ext2y(
        uint baseLow4,
        uint levelMs,
        float wetTopZM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cx_fluid_camera_submerge_frac_milli(
        int camZMm,
        int waterZMm,
        int nearHalfHMm,
        int waveAmpMm);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cx_fluid_step_camera_lens_wet(
        uint prevMs,
        uint submergedFracMilli,
        uint dtMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cx_fluid_underwater_audio_muffle_milli(uint submergeFracMilli);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cx_fluid_camera_underwater_active(
        byte overWater,
        int camZMm,
        int waterZMm,
        int nearHalfHMm,
        int waveAmpMm,
        uint lensWetMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cx_fluid_flow_solver_iters(uint gridSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_openness_diff_sweeps(uint gridSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cx_fluid_pack_flow_params(
        float dx,
        float dy,
        float speed,
        byte hasSpeed,
        int spaceRaw,
        int modeRaw,
        float turbulence,
        byte hasTurbulence,
        float foamMult,
        byte hasFoam,
        byte hasFlowMap,
        CxFluidFlowParams* outParams);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_slice_mesh(
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float* model4x4,
        CxFluidWaterSliceBand* bands,
        uint bandCount,
        float obsOx,
        float obsOy,
        float obsSpan,
        uint gridRes,
        byte* outMask,
        uint outMaskLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_extract_local_segments(
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float localZSlice,
        float localWaterZ,
        float zScale,
        CxFluidWaterWallSegment* outSegs,
        uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_transform_local_segments(
        CxFluidWaterWallSegment* localSegs,
        uint localCount,
        float* model4x4,
        float localZSlice,
        CxFluidWaterSliceBand* band,
        CxFluidWaterWallSegment* outWorldSegs,
        uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_extract_world_segments(
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float* model4x4,
        CxFluidWaterSliceBand* bands,
        uint bandCount,
        CxFluidWaterWallSegment* outSegs,
        uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_water_rasterize_segments(
        CxFluidWaterWallSegment* segs,
        uint segCount,
        float obsOx,
        float obsOy,
        float obsSpan,
        uint gridRes,
        byte* outMask,
        uint outMaskLen);

    /// <summary>Allocate a new Rust <c>FluidWaterCore</c> simulation controller.</summary>
    public static nint FluidWaterNew() => cxrs_fluid_water_new();

    /// <summary>Release a Rust <c>FluidWaterCore</c> instance.</summary>
    public static void FluidWaterFree(nint ptr) => cxrs_fluid_water_free(ptr);

    /// <summary>Reset clipmap, accumulator, and FFT spectrum state on <paramref name="ptr"/>.</summary>
    public static void FluidWaterReset(nint ptr) => cxrs_fluid_water_reset(ptr);

    /// <summary>Resolve verified simulation grid and cap parameters for <paramref name="tier"/>.</summary>
    public static CxFluidQualitySpec FluidWaterQualitySpec(byte tier)
    {
        CxFluidQualitySpec spec = default;
        _ = cxrs_fluid_water_quality_spec(tier, &spec);
        return spec;
    }

    /// <summary>Compute the 256-byte aligned dynamic UBO slice stride for <paramref name="blockBytes"/>.</summary>
    public static int FluidWaterUboStride(int blockBytes)
        => blockBytes < 0 ? 0 : (int)cxrs_fluid_water_ubo_stride((nuint)blockBytes);

    /// <summary>Compute the 256-byte aligned byte offset of dynamic UBO slice <paramref name="sliceIdx"/>.</summary>
    public static int FluidWaterUboOffset(uint sliceIdx, int blockBytes)
        => blockBytes < 0 ? 0 : (int)cxrs_fluid_water_ubo_offset(sliceIdx, (nuint)blockBytes);

    /// <summary>Advance the fluid simulation controller by one rendered frame.</summary>
    public static bool FluidWaterFrame(
        nint ptr,
        uint sceneId,
        int frameSeq,
        byte qualityTier,
        float focusX,
        float focusY,
        float focusZ,
        float windX,
        float windY,
        float rainRate,
        float dt,
        out CxFluidFrameSummary summary)
    {
        summary = default;
        if (ptr == 0) return false;
        CxFluidFrameSummary s = default;
        if (cxrs_fluid_water_frame(
                ptr, sceneId, frameSeq, qualityTier,
                focusX, focusY, focusZ, windX, windY, rainRate, dt, &s) == 0)
            return false;
        summary = s;
        return true;
    }

    /// <summary>Replace the active creature/object wake mover table (up to 16 entries).</summary>
    public static void FluidWaterSetMovers(nint ptr, ReadOnlySpan<Vector4> pos, ReadOnlySpan<Vector4> vel)
    {
        if (ptr == 0) return;
        int count = Math.Min(pos.Length, vel.Length);
        if (count <= 0)
        {
            cxrs_fluid_water_set_movers(ptr, null, null, 0);
            return;
        }
        fixed (Vector4* pp = pos)
        fixed (Vector4* vp = vel)
            cxrs_fluid_water_set_movers(ptr, pp, vp, (uint)count);
    }

    /// <summary>Pack the 624-byte std140 <c>CxFluid</c> UBO block for <paramref name="substepIdx"/>.</summary>
    public static bool FluidWaterPackBlock(
        nint ptr,
        uint substepIdx,
        bool consumeReset,
        bool splashesOn,
        float clarity,
        float caustics,
        float foam,
        float splashStrength,
        out CxFluidBlockRaw block)
    {
        block = default;
        if (ptr == 0) return false;
        CxFluidBlockRaw b = default;
        if (cxrs_fluid_water_pack_block(
                ptr,
                substepIdx,
                consumeReset ? (byte)1 : (byte)0,
                splashesOn ? (byte)1 : (byte)0,
                clarity,
                caustics,
                foam,
                splashStrength,
                &b) == 0)
            return false;
        block = b;
        return true;
    }

    /// <summary>Consume and clear the pending FFT initial-spectrum re-synthesis flag.</summary>
    public static bool FluidWaterTakeFftInitDirty(nint ptr)
        => ptr != 0 && cxrs_fluid_water_take_fft_init_dirty(ptr) != 0;

    /// <summary>Mark the FFT ocean initial spectrum dirty so the next frame re-synthesizes <c>h0</c>.</summary>
    public static void FluidWaterMarkFftInitDirty(nint ptr)
    {
        if (ptr != 0) cxrs_fluid_water_mark_fft_init_dirty(ptr);
    }

    /// <summary>Record whether the GPU FFT ocean displacement/normal cascade images are populated.</summary>
    public static void FluidWaterSetFftReady(nint ptr, bool ready)
    {
        if (ptr != 0) cxrs_fluid_water_set_fft_ready(ptr, ready ? (byte)1 : (byte)0);
    }

    /// <summary>Set the scene reference water surface elevation in meters (packed into <c>uFlOcean.w</c>).</summary>
    public static void FluidWaterSetWaterZ(nint ptr, float waterZ)
    {
        if (ptr != 0) cxrs_fluid_water_set_water_z(ptr, waterZ);
    }

    /// <summary>Set the fluid water wave height multiplier (0.2..3.0; marks FFT spectrum dirty on change).</summary>
    public static void FluidWaterSetWaveScale(nint core, float waveScale)
    {
        if (core != 0) cxrs_fluid_water_set_wave_scale(core, waveScale);
    }

    /// <summary>Consume and clear the pending top-down solid obstacle capture dirty flag.</summary>
    public static bool FluidWaterTakeObsDirty(nint core)
        => core != 0 && cxrs_fluid_water_take_obs_dirty(core) != 0;

    /// <summary>Mark the top-down solid obstacle capture dirty so the next frame refreshes it.</summary>
    public static void FluidWaterMarkObsDirty(nint core)
    {
        if (core != 0) cxrs_fluid_water_mark_obs_dirty(core);
    }

    /// <summary>Record whether the GPU top-down solid obstacle map is populated and safe to sample.</summary>
    public static void FluidWaterSetObsReady(nint core, bool ready)
    {
        if (core != 0) cxrs_fluid_water_set_obs_ready(core, ready ? (byte)1 : (byte)0);
    }

    /// <summary>Count exact subdivided water vertices that <see cref="FluidWaterSubdivide"/> will emit for one mesh at
    /// <paramref name="maxEdgeM"/> with unbounded capacity, enabling zero-starvation uniform scene budgeting.</summary>
    public static uint FluidWaterSubdivCount(
        ReadOnlySpan<float> verts,
        int vertStrideFloats,
        int vertCount,
        ReadOnlySpan<ushort> indices,
        float worldScale,
        float maxEdgeM)
    {
        if (vertStrideFloats < 8 || vertCount <= 0 || indices.Length < 3)
            return 0;
        long requiredFloats = (long)vertCount * vertStrideFloats;
        if (requiredFloats > verts.Length)
            return 0;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
        {
            return cxrs_fluid_water_subdiv_count(
                vp,
                (uint)vertStrideFloats,
                (uint)vertCount,
                ip,
                (uint)indices.Length,
                worldScale,
                maxEdgeM);
        }
    }

    /// <summary>Advance uniform water target edge length (in millimetres) past bisection power-of-2 cliffs when exact
    /// scene vertices exceed budget, proved strictly monotonic and terminating in Verus.</summary>
    public static uint FluidWaterSubdivNextEdgeMm(uint curEdgeMm, uint exactVerts, uint maxVerts)
        => cxrs_fluid_water_subdiv_next_edge_mm(curEdgeMm, exactVerts, maxVerts);

    /// <summary>Subdivide water triangles via deterministic crack-free longest-edge midpoint bisection in Rust.</summary>
    public static int FluidWaterSubdivide(
        ReadOnlySpan<float> verts,
        int vertStrideFloats,
        int vertCount,
        ReadOnlySpan<ushort> indices,
        float worldScale,
        float maxEdgeM,
        float drawSlot,
        Span<CxFluidWaterVert> outVerts)
    {
        if (vertStrideFloats < 8 || vertCount <= 0 || indices.Length < 3 || outVerts.Length < 3)
            return 0;
        long requiredFloats = (long)vertCount * vertStrideFloats;
        if (requiredFloats > verts.Length)
            return 0;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
        fixed (CxFluidWaterVert* op = outVerts)
        {
            return (int)cxrs_fluid_water_subdivide(
                vp,
                (uint)vertStrideFloats,
                (uint)vertCount,
                ip,
                (uint)indices.Length,
                worldScale,
                maxEdgeM,
                drawSlot,
                op,
                (uint)outVerts.Length);
        }
    }

    /// <summary>Advance one world object's water submersion wetness and 60-second drying state via Verus-verified Rust.</summary>
    public static bool FluidWaterStepWetness(
        uint prevLevelMs,
        uint prevLineRelMm,
        float dtSec,
        bool inWater,
        float submersionM,
        float baseZM,
        out CxFluidWetStep step)
    {
        CxFluidWetStep s = default;
        if (cxrs_fluid_water_step_wetness(
                prevLevelMs,
                prevLineRelMm,
                dtSec,
                inWater ? (byte)1 : (byte)0,
                submersionM,
                baseZM,
                &s) == 0)
        {
            step = default;
            return false;
        }
        step = s;
        return true;
    }

    /// <summary>Pack <c>d.ext2.y</c> bits preserving low-4-bit flags with 6-bit submersion wetness and 14-bit world waterline Z.</summary>
    public static uint FluidWaterPackWetExt2Y(uint baseLow4, uint levelMs, float wetTopZM)
        => cxrs_fluid_water_pack_wet_ext2y(baseLow4, levelMs, wetTopZM);

    /// <summary>Compute camera lens submersion fraction in <c>[0..1000]</c> milli-units across the near-plane and wave band.</summary>
    internal static uint FluidWaterCameraSubmergeFracMilli(int camZMm, int waterZMm, int nearHalfHMm, int waveAmpMm)
        => cx_fluid_camera_submerge_frac_milli(camZMm, waterZMm, nearHalfHMm, waveAmpMm);

    /// <summary>Step the emerging camera wet-lens droplet runoff timer (<c>0..4500</c> ms) via Verus-verified Rust.</summary>
    internal static uint FluidWaterStepCameraLensWet(uint prevMs, uint submergedFracMilli, uint dtMs)
        => cx_fluid_step_camera_lens_wet(prevMs, submergedFracMilli, dtMs);

    /// <summary>Return true when underwater / split-lens / wet-lens camera post-processing should run this frame.</summary>
    internal static bool FluidWaterCameraUnderwaterActive(
        bool overWater,
        int camZMm,
        int waterZMm,
        int nearHalfHMm,
        int waveAmpMm,
        uint lensWetMs)
        => cx_fluid_camera_underwater_active(
            overWater ? (byte)1 : (byte)0,
            camZMm,
            waterZMm,
            nearHalfHMm,
            waveAmpMm,
            lensWetMs) != 0;

    /// <summary>Map camera submersion fraction (<c>0..1000</c> milli) to underwater audio muffle intensity (<c>0..1000</c> milli).</summary>
    internal static uint FluidWaterUnderwaterAudioMuffleMilli(uint submergeFracMilli)
        => cx_fluid_underwater_audio_muffle_milli(submergeFracMilli);

    /// <summary>Verified even Jacobi iteration count for the 2D Laplace channel-flow solver.</summary>
    internal static int FluidWaterFlowSolverIters(int gridSize)
        => (int)cx_fluid_flow_solver_iters((uint)Math.Max(gridSize, 1));

    /// <summary>Verified full Red+Black SOR sweep count for wet-only wave diffraction openness smoothing.</summary>
    internal static int FluidWaterOpennessDiffSweeps(int gridSize)
        => (int)cxrs_fluid_water_openness_diff_sweeps((uint)Math.Max(gridSize, 1));

    /// <summary>Sanitize and pack developer-authored <c>cx_fluid_*</c> MTR parameters via Verus-verified Rust.</summary>
    internal static CxFluidFlowParams FluidWaterPackFlowParams(
        float dx,
        float dy,
        float speed,
        bool hasSpeed,
        int spaceRaw,
        int modeRaw,
        float turbulence,
        bool hasTurbulence,
        float foamMult,
        bool hasFoam,
        bool hasFlowMap)
    {
        CxFluidFlowParams p = default;
        _ = cx_fluid_pack_flow_params(
            dx,
            dy,
            speed,
            hasSpeed ? (byte)1 : (byte)0,
            spaceRaw,
            modeRaw,
            turbulence,
            hasTurbulence ? (byte)1 : (byte)0,
            foamMult,
            hasFoam ? (byte)1 : (byte)0,
            hasFlowMap ? (byte)1 : (byte)0,
            &p);
        return p;
    }

    /// <summary>Slice one solid world mesh against active water elevation bands (<c>Z = waterZ + 0.02 m</c>) and
    /// supercover-rasterize exact 3D waterline wall segments into <paramref name="outMask"/> via verified Rust.</summary>
    public static int FluidWaterSliceMesh(
        ReadOnlySpan<float> verts,
        int vertStrideFloats,
        int vertCount,
        ReadOnlySpan<ushort> indices,
        in Matrix4x4 model,
        ReadOnlySpan<CxFluidWaterSliceBand> bands,
        float obsOx,
        float obsOy,
        float obsSpan,
        int gridRes,
        Span<byte> outMask)
    {
        if (vertStrideFloats < 3 || vertCount <= 0 || indices.Length < 3 || bands.IsEmpty
            || gridRes <= 0 || (long)gridRes * gridRes > outMask.Length)
            return 0;
        long requiredFloats = (long)vertCount * vertStrideFloats;
        if (requiredFloats > verts.Length)
            return 0;
        Matrix4x4 m = model;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
        fixed (CxFluidWaterSliceBand* bp = bands)
        fixed (byte* mp = outMask)
        {
            return (int)cxrs_fluid_water_slice_mesh(
                vp,
                (uint)vertStrideFloats,
                (uint)vertCount,
                ip,
                (uint)indices.Length,
                (float*)&m,
                bp,
                (uint)bands.Length,
                obsOx,
                obsOy,
                obsSpan,
                (uint)gridRes,
                mp,
                (uint)outMask.Length);
        }
    }

    /// <summary>Extract 2D mesh-local waterline contour segments for an upright solid mesh (<c>m10 &gt; 0</c>) at <paramref name="localZSlice"/>.</summary>
    public static int FluidWaterExtractLocalSegments(
        ReadOnlySpan<float> verts,
        int vertStrideFloats,
        int vertCount,
        ReadOnlySpan<ushort> indices,
        float localZSlice,
        float localWaterZ,
        float zScale,
        Span<CxFluidWaterWallSegment> outSegs)
    {
        if (vertStrideFloats < 3 || vertCount <= 0 || indices.Length < 3 || outSegs.IsEmpty)
            return 0;
        long requiredFloats = (long)vertCount * vertStrideFloats;
        if (requiredFloats > verts.Length)
            return 0;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
        fixed (CxFluidWaterWallSegment* op = outSegs)
        {
            return (int)cxrs_fluid_water_extract_local_segments(
                vp,
                (uint)vertStrideFloats,
                (uint)vertCount,
                ip,
                (uint)indices.Length,
                localZSlice,
                localWaterZ,
                zScale,
                op,
                (uint)outSegs.Length);
        }
    }

    /// <summary>Transform cached 2D mesh-local waterline segments for one upright instance into world XY clipped to <paramref name="band"/>.</summary>
    public static int FluidWaterTransformLocalSegments(
        ReadOnlySpan<CxFluidWaterWallSegment> localSegs,
        in Matrix4x4 model,
        float localZSlice,
        in CxFluidWaterSliceBand band,
        Span<CxFluidWaterWallSegment> outWorldSegs)
    {
        if (localSegs.IsEmpty || outWorldSegs.IsEmpty)
            return 0;
        Matrix4x4 m = model;
        CxFluidWaterSliceBand b = band;
        fixed (CxFluidWaterWallSegment* lp = localSegs)
        fixed (CxFluidWaterWallSegment* op = outWorldSegs)
        {
            return (int)cxrs_fluid_water_transform_local_segments(
                lp,
                (uint)localSegs.Length,
                (float*)&m,
                localZSlice,
                &b,
                op,
                (uint)outWorldSegs.Length);
        }
    }

    /// <summary>Extract area-wide 2D world-space waterline contour segments for any solid mesh against <paramref name="bands"/>.</summary>
    public static int FluidWaterExtractWorldSegments(
        ReadOnlySpan<float> verts,
        int vertStrideFloats,
        int vertCount,
        ReadOnlySpan<ushort> indices,
        in Matrix4x4 model,
        ReadOnlySpan<CxFluidWaterSliceBand> bands,
        Span<CxFluidWaterWallSegment> outSegs)
    {
        if (vertStrideFloats < 3 || vertCount <= 0 || indices.Length < 3 || bands.IsEmpty || outSegs.IsEmpty)
            return 0;
        long requiredFloats = (long)vertCount * vertStrideFloats;
        if (requiredFloats > verts.Length)
            return 0;
        Matrix4x4 m = model;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
        fixed (CxFluidWaterSliceBand* bp = bands)
        fixed (CxFluidWaterWallSegment* op = outSegs)
        {
            return (int)cxrs_fluid_water_extract_world_segments(
                vp,
                (uint)vertStrideFloats,
                (uint)vertCount,
                ip,
                (uint)indices.Length,
                (float*)&m,
                bp,
                (uint)bands.Length,
                op,
                (uint)outSegs.Length);
        }
    }

    /// <summary>Supercover-rasterize cached world-space 2D waterline wall segments into <paramref name="outMask"/> via verified Rust.</summary>
    public static int FluidWaterRasterizeSegments(
        ReadOnlySpan<CxFluidWaterWallSegment> segs,
        float obsOx,
        float obsOy,
        float obsSpan,
        int gridRes,
        Span<byte> outMask)
    {
        if (segs.IsEmpty || gridRes <= 0 || (long)gridRes * gridRes > outMask.Length)
            return 0;
        fixed (CxFluidWaterWallSegment* sp = segs)
        fixed (byte* mp = outMask)
        {
            return (int)cxrs_fluid_water_rasterize_segments(
                sp,
                (uint)segs.Length,
                obsOx,
                obsOy,
                obsSpan,
                (uint)gridRes,
                mp,
                (uint)outMask.Length);
        }
    }
}
