using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What arms the screen-space reflections ahead of the colour pass, matching <c>cx_alloy::ssr::SsrArm</c>
/// (28 bytes; checked against <c>cxrs_alloy_ssr_abi_size</c> by <c>AlloyRenderer.VkDeferredSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsrArm
{
    /// <summary>The frame's render size; <c>light.ssrdetail</c>; <c>AlloyRenderer.Viz</c>.</summary>
    public int W, H, Shift, Viz;
    /// <summary>The device's compute invocation limit: the dry scan's group side.</summary>
    public uint MaxInv;
    /// <summary>The record pair's weight format (<c>VkColourState.SsrRecW</c>); the colour pass writes the G-buffer;
    /// <c>light.ssr</c>; a probe capture draws.</summary>
    public byte RecWFmt, Gbuf, Knob, Capturing, LastTry;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>One frame of the reflections, matching <c>cx_alloy::ssr::SsrFrame</c> (280 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsrFrame
{
    /// <summary>The camera, and the view-projection the next frame's history reprojects through.</summary>
    public Matrix4x4 View, Proj, Vp;
    /// <summary>The planes; <c>light.ssrrough</c>; the probe's mips (0: no probe).</summary>
    public float Near, Far, Cap, ProbeMips;
    /// <summary>The scene depth and colour, and the colour state's bilinear sampler.</summary>
    public uint Depth, Hdr, Linear;
    /// <summary>What a declaration with nothing to read binds: 2D, then 3D.</summary>
    public uint StandIn2D, StandIn3D;
    /// <summary>The cube <c>uProbe</c> reads (the live probe, else the stand-in cube) and its sampler.</summary>
    public uint Probe, ProbeSmp;
    /// <summary>What a block the pass does not fill binds.</summary>
    public uint ZeroUbo;
    /// <summary>The probe's harmonics block at its slot (a null buffer: not live).</summary>
    public uint ShSlot, ShBuffer;
    public long ShOffset, ShBytes;
    /// <summary><c>AlloyRenderer.FrameSeq</c>, and the frame the pass's uniform arena starts over by.</summary>
    public int Frame;
    public uint Seq;
    /// <summary>The mirror plane's world z, and whether the mirror drew this frame.</summary>
    public float PlZ;
    public byte PlOn, LastTry;
    private byte _pad0, _pad1;
}

/// <summary>What a reflections call answers, matching <c>cx_alloy::ssr::SsrOut</c> (52 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsrOut
{
    public byte Status, Need;
    private byte _pad0, _pad1;
    /// <summary>The bytes pending for <c>CommandList.AppendRust</c>.</summary>
    public int Bytes;
    /// <summary>The dry scan's callback word (-1: none recorded) and the readback ring it lands in.</summary>
    public int DryArg;
    public uint DryRead;
    /// <summary>Descriptor sets bound, for the bind tally.</summary>
    public int PostBinds, ComputeBinds;
    /// <summary>The dry scan's group side its text is compiled at.</summary>
    public int DryGroup;
    /// <summary>The record pair the colour pass attaches.</summary>
    public uint RecN, RecW;
    /// <summary>The planar mirror's draw target and depth, at its size.</summary>
    public uint PlCol, PlDepth;
    public int PlW, PlH;
}

/// <summary>The screen-space reflections' exports (<c>rust/cx_ffi/src/alloy/pass_ssr.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_SSR</c>: four compute slots, three reflected ones.</summary>
    internal const byte PassSsr = 62;
    /// <summary><c>cx_core::alloy::pass::ssr::SLOT_*</c>.</summary>
    internal const byte SsrSlotHiZ = 0, SsrSlotHiZHalf = 1, SsrSlotMip = 2, SsrSlotDry = 3,
                        SsrSlotTrace = 4, SsrSlotResolve = 5, SsrSlotHist = 6;

    // these make images, buffers and pipelines and say lines through the log callback, so they keep the GC transition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssr_arm(nint dev, RustAlloySsrArm* arm, RustAlloySsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssr_planar(nint dev, int vw, int vh, int div, byte lastTry, RustAlloySsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssr_begin(nint dev, RustAlloySsrFrame* frame, RustAlloySsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssr_record(nint dev, RustAlloySsrFrame* frame, RustAlloySsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_ssr_landed(int arg, byte read, uint hit);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_ssr_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_ssr_abi_size(byte which);
}
