using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What arms the coverage layer for a frame, or warms it ahead, matching <c>cx_alloy::cover::CoverArm</c>
/// (20 bytes; checked against <c>cxrs_alloy_cover_abi_size</c> by <c>AlloyRenderer.VkDeferredSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCoverArm
{
    /// <summary>The render size the pair is made at.</summary>
    public int W, H;
    /// <summary><c>alloy.a2c</c>'s sample count, and the device's limit.</summary>
    public int Requested, Limit;
    /// <summary>A frame capture runs; the frame gathered a coverage tail; <c>CoverageLayer.Armed</c>.</summary>
    public byte Capturing, HasTail, Knob, LastTry;
}

/// <summary>One run of the coverage layer, matching <c>cx_alloy::cover::CoverFrame</c> (56 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCoverFrame
{
    /// <summary>The scene depth, the scene colour and the reactive mask.</summary>
    public uint Depth, Hdr, React;
    /// <summary>The nearest clamped sampler both stages fetch through.</summary>
    public uint Raw;
    /// <summary>What a declaration with nothing to read binds: 2D, then 3D.</summary>
    public uint StandIn2D, StandIn3D;
    public int W, H;
    /// <summary>The tail's rect in the viewport, the scissor of both draws.</summary>
    public int Rx, Ry, Rw, Rh;
    /// <summary>The frame the pass's uniform arena starts over by (<c>PostChainVk.Gen</c>).</summary>
    public uint Seq;
    /// <summary><c>alloy.a2cmask</c>, said in the LIVE line.</summary>
    public byte A2cMask, LastTry;
    private byte _pad0, _pad1;
}

/// <summary>What a coverage call answers, matching <c>cx_alloy::cover::CoverOut</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCoverOut
{
    public byte Status, Need;
    private byte _pad0, _pad1;
    /// <summary>The count the layer's pipelines are made at (0: none), on every answer.</summary>
    public int Samples;
    /// <summary>The multisampled pair the tail draws into.</summary>
    public uint Col, Dep;
    public int Bytes, Binds;
}

/// <summary>The alpha-to-coverage layer's exports (<c>rust/cx_ffi/src/alloy/pass_cover.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_COVER</c>: two reflected slots.</summary>
    internal const byte PassCover = 61;
    /// <summary><c>cx_core::alloy::pass::cover::SLOT_*</c>.</summary>
    internal const byte CoverSlotSeed = 0, CoverSlotResolve = 1;

    // these make images and pipelines and say lines through the log callback, so they keep the GC transition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cover_arm(nint dev, RustAlloyCoverArm* arm, RustAlloyCoverOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cover_warm(nint dev, RustAlloyCoverArm* arm, RustAlloyCoverOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cover_reads(nint dev, RustAlloyCoverFrame* frame, RustAlloyCoverOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cover_seed(nint dev, RustAlloyCoverFrame* frame, RustAlloyCoverOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cover_resolve(nint dev, RustAlloyCoverFrame* frame, RustAlloyCoverOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_cover_abi_size(byte which);
}
