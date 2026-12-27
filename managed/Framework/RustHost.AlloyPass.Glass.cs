using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One glass layer's copies, matching <c>cx_alloy::glass::GlassFrame</c> (20 bytes; checked against
/// <c>cxrs_alloy_glass_abi_size</c> by <c>AlloyRenderer.VkGlassSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGlassFrame
{
    public uint Hdr, Depth;
    public int W, H;
    public byte First, LastTry;
    private byte _p0, _p1;
}

/// <summary>What a layer's copies answer, matching <c>cx_alloy::glass::GlassOut</c> (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGlassOut
{
    public byte Status, Mips;
    private byte _p0, _p1;
    public uint Col, Depth, Snap;
    public int Bytes;
}

/// <summary>A pane's box in the world and its batch, matching <c>cx_core::alloy::pass::glass::Pane</c> (32 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGlassPane
{
    public Vector3 Min;
    public int Batch;
    public Vector3 Max;
    private int _p0;
}

/// <summary>The glass pass's exports (<c>rust/cx_ffi/src/alloy/pass_glass.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_core::alloy::pass::glass::MAX_LAYERS</c>: how many ends a plan writes.</summary>
    internal const int GlassMaxLayers = 8;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_glass_plan(RustAlloyGlassPane* panes, nuint n, Matrix4x4* vp, nuint layers, int* order, int* ends);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_glass_record(nint dev, RustAlloyGlassFrame* frame, RustAlloyGlassOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_glass_abi_size(byte which);
}
