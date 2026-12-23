using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One list of the air pass, matching <c>cx_alloy::air::AirDraw</c> (56 bytes): its colour program, its records,
/// its loose block in the arena and its instances.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyAirDraw
{
    public ulong Prog;
    public BufferBinding Storage;
    public int LooseAt, LooseLen, Verts, Insts;
    public byte React;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>The air pass's frame, matching <c>cx_alloy::air::AirFrame</c> (176 bytes; checked against
/// <c>cxrs_alloy_air_abi_size</c> by <c>AlloyRenderer.AirOrderSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyAirFrame
{
    public ImageId Color, React, Depth;
    public int W, H, DustW, DustH;
    public ImageId Read0, Read1, Read2;
    private uint _p0;
    public float DepthClear;
    public ulong UpProg;
    public RustAlloyAirDraw Ribbons, Parts;
    public byte Compare, UpReact, DepthCopied;
    private byte _p1, _p2, _p3, _p4, _p5;
}

/// <summary>What an air record answers, matching <c>cx_alloy::air::AirOut</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyAirOut
{
    public byte Status, Dust;
    private byte _p0, _p1;
    public int Drawn, Bytes;
}

/// <summary>Bridge to the Rust air pass (<c>rust/cx_alloy/src/air</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_air.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_AIR</c>, and the dust march's slot for <c>cxrs_prog_load</c>.</summary>
    internal const byte PassAir = 56;
    internal const byte AirSlotDust = 0;

    /// <summary>The set a draw binds with <paramref name="own"/> over the frame's <paramref name="binds"/>, as every record resolves
    /// it, into <paramref name="set"/>; 1 when it resolved. For the self-checks, whose device records nothing.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_colour_set(RustAlloyPlanEntry* plan, nuint nPlan, RustAlloyFogBindSet* own, RustAlloyFrameBinds* binds,
                                                      RustAlloyFogBindSet* set);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_air_record(nint dev, RustAlloyAirFrame* frame, RustAlloyFogBindSet* march,
                                                      RustAlloyFogBindSet* lift, RustAlloyFrameBinds* binds,
                                                      int arenaFrom, RustAlloyAirOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_air_abi_size(byte which);
}
