using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>What a weather surface begin answers, matching <c>cx_alloy::wx_surface::SurfaceBegin</c> (4 bytes; checked
/// against <c>cxrs_alloy_wx_surface_abi_size</c> by <c>Weather</c>'s self-check).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWxSurfaceBegin
{
    public byte Status, Need;
    private byte _p0, _p1;
}

/// <summary>What a weather surface record answers, matching <c>cx_alloy::wx_surface::SurfaceOut</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWxSurfaceOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Bytes, Binds;
}

/// <summary>One surface dispatch, matching <c>cx_ffi::alloy::pass_wx_surface::WxStep</c> (64 bytes): its bindings, its
/// stage's slot, the texels it covers and the map it writes.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWxStep
{
    public RustAlloyFogBindSet Set;
    public byte Slot;
    private byte _p0, _p1, _p2;
    public int W, H;
    public uint Target;
}

/// <summary>Bridge to the Rust weather surface maps (<c>rust/cx_alloy/src/wx_surface</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_wx_surface.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_WX_SURFACE</c>, and its program slots for <c>cxrs_prog_load</c>.</summary>
    internal const byte PassWxSurface = 55;
    internal const byte WxSlotScatter = 0, WxSlotIntegrate = 1, WxSlotShelter = 2, WxSlotNoise = 3, WxSlotRipple = 4,
                        WxSlotSnowDown = 5, WxSlotSnowBlur = 6, WxSlotClump = 7;
    /// <summary><c>cx_core::alloy::pass::wx_surface::MAX_STEPS</c>: the most dispatches one record takes.</summary>
    internal const int WxMaxSteps = 9;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_wx_surface_begin(nint dev, RustAlloyWxSurfaceBegin* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_wx_surface_record(CopyImageCmd* copy, RustAlloyWxStep* steps, uint n,
                                                             RustAlloyWxSurfaceOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_wx_surface_ripple_due(long now, long freq);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_wx_surface_ripple_reset();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_wx_surface_abi_size(byte which);
}
