using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Bridge to the Rust dry hull finder (<c>cx_core::alloy::sims::fluid_hull</c>).</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_fluid_hulls_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_hulls_free(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_hulls_clear(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fluid_hulls_begin_pass(nint ptr, CxFluidWaterSliceBand* water, uint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_hulls_begin_object(nint ptr, ulong key, ulong sig);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_hulls_add_mesh(
        nint ptr,
        float* verts,
        uint vertStrideFloats,
        uint vertCount,
        ushort* indices,
        uint indexCount,
        float* model4x4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fluid_hulls_commit(nint ptr, ulong key, ulong sig, byte riding);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_fluid_hulls_compose(
        nint ptr,
        float obsOx,
        float obsOy,
        float obsSpan,
        uint mapRes,
        byte* map,
        uint mapLen,
        uint wallRes,
        byte* walls,
        uint wallsLen);

    public static nint FluidHullsNew() => cxrs_fluid_hulls_new();

    public static void FluidHullsFree(nint ptr) => cxrs_fluid_hulls_free(ptr);

    /// <summary>Forget every cached hull.</summary>
    public static void FluidHullsClear(nint ptr) => cxrs_fluid_hulls_clear(ptr);

    /// <summary>Start one capture over <paramref name="water"/>; only objects opened after this are composed.</summary>
    public static void FluidHullsBeginPass(nint ptr, ReadOnlySpan<CxFluidWaterSliceBand> water)
    {
        fixed (CxFluidWaterSliceBand* wp = water)
            cxrs_fluid_hulls_begin_pass(ptr, wp, (uint)water.Length);
    }

    /// <summary>Open one object; true when its cached answer still holds, which needs no meshes and no commit.</summary>
    public static bool FluidHullsBeginObject(nint ptr, ulong key, ulong sig) => cxrs_fluid_hulls_begin_object(ptr, key, sig) != 0;

    /// <summary>Add one mesh of the open object.</summary>
    public static bool FluidHullsAddMesh(nint ptr, ReadOnlySpan<float> verts, int vertStrideFloats, int vertCount,
                                         ReadOnlySpan<ushort> indices, in Matrix4x4 model)
    {
        if (vertStrideFloats < 3 || vertCount <= 0 || (long)vertCount * vertStrideFloats > verts.Length)
            return false;
        Matrix4x4 m = model;
        fixed (float* vp = verts)
        fixed (ushort* ip = indices)
            return cxrs_fluid_hulls_add_mesh(ptr, vp, (uint)vertStrideFloats, (uint)vertCount,
                                             ip, (uint)indices.Length, (float*)&m) != 0;
    }

    /// <summary>Close the open object and cache its answer; true when it is a hull. <paramref name="riding"/> marks one
    /// that bobs, whose opening then moves with the water beside it.</summary>
    public static bool FluidHullsCommit(nint ptr, ulong key, ulong sig, bool riding)
        => cxrs_fluid_hulls_commit(ptr, key, sig, riding ? (byte)1 : (byte)0) != 0;

    /// <summary>Write this pass's hulls into <paramref name="map"/> (cleared first) and mark their interiors solid in
    /// <paramref name="walls"/>. Returns how many hulls touch the window.</summary>
    public static int FluidHullsCompose(nint ptr, float obsOx, float obsOy, float obsSpan,
                                        int mapRes, Span<byte> map, int wallRes, Span<byte> walls)
    {
        fixed (byte* mp = map)
        fixed (byte* wp = walls)
            return (int)cxrs_fluid_hulls_compose(ptr, obsOx, obsOy, obsSpan, (uint)mapRes, mp, (uint)map.Length,
                                                 (uint)wallRes, wp, (uint)walls.Length);
    }
}
