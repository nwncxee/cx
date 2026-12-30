using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One step of the fluid effects, matching <c>cx_alloy::fluid_fx::FluidFxFrame</c> (96 bytes; checked against
/// <c>cxrs_alloy_fluid_fx_abi_size</c> by <c>AlloyRenderer.FluidFxSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFluidFxFrame
{
    public ImageId Color, React, Depth;
    public int W, H;
    public float DepthClear;
    public ulong Prog;
    public BufferBinding Parts, Cmd;
    public BufferId Commands;
    public int LooseAt, LooseLen;
    public byte Step, Compare, WritesReact, Warm;
}

/// <summary>What a fluid effects record answers, matching <c>cx_alloy::fluid_fx::FluidFxOut</c> (12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFluidFxOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Drawn, Bytes;
}

/// <summary>Bridge to the Rust fluid effects (<c>rust/cx_alloy/src/fluid_fx</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_fluid_fx.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_FLUID_FX</c>, and its four steps (<c>cx_core::alloy::pass::fluid_fx</c>).</summary>
    internal const byte PassFluidFx = 58;
    internal const byte FluidFxSplash = 1, FluidFxLens = 2, FluidFxLate = 4, FluidFxMoves = 8;
    /// <summary><c>FluidFxFrame::warm</c>: have a worker make the pipeline; a check waits for the first and not for the
    /// second.</summary>
    internal const byte FluidFxWarm = 1, FluidFxWarmAhead = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fluid_fx_record(nint dev, RustAlloyFluidFxFrame* frame, RustAlloyFrameBinds* binds,
                                                           int arenaFrom, RustAlloyFluidFxOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_fluid_fx_abi_size(byte which);
}
