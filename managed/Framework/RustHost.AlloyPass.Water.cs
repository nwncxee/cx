using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One water snapshot's terms, matching <c>cx_alloy::water::WaterFrame</c> (24 bytes; checked against
/// <c>cxrs_alloy_water_abi_size</c> by <c>AlloyRenderer.VkWaterSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWaterFrame
{
    public uint Hdr, Depth;
    public int W, H;
    public byte Mode, Class, AnyHosted, AnyStock, StockProg, Noise, Env, LastTry;
}

/// <summary>What a snapshot answers, matching <c>cx_alloy::water::WaterOut</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWaterOut
{
    public byte Status, NoiseReady;
    private byte _p0, _p1;
    public uint Col, Dep, Snap, Noise;
    public int Bytes;
}

/// <summary>The water snapshot's exports (<c>rust/cx_ffi/src/alloy/pass_water.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_WATER</c>.</summary>
    internal const byte PassWater = 57;
    /// <summary><c>cx_alloy::status::READY</c>: the samplers alone are made.</summary>
    internal const byte PassWaterReady = 5;
    /// <summary><c>cx_core::alloy::pass::water</c>'s bits: copy the scene colour, copy its depth, hand the copies
    /// over for sampling.</summary>
    internal const byte WaterCopyColour = 1, WaterCopyDepth = 2, WaterRead = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_water_record(nint dev, RustAlloyWaterFrame* frame, RustAlloyWaterOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_water_samplers(nint dev, RustAlloyWaterOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_water_abi_size(byte which);
}
