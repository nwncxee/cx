using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One frame of the FSR upscale, matching <c>cx_alloy::fsr::FsrFrame</c> (80 bytes; checked against
/// <c>cxrs_alloy_fsr_abi_size(0)</c> by <c>Fsr.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFsrFrame
{
    /// <summary>The render-size colour and depth, the velocity target, and the reactive mask (none: 0).</summary>
    public uint Color, Depth, Motion, Reactive;
    public int RenderW, RenderH, DisplayW, DisplayH;
    /// <summary>The swapchain's size: FSR draws only the full-window view.</summary>
    public int FrameW, FrameH;
    /// <summary>The frame's jitter, in NDC.</summary>
    public float JitterX, JitterY;
    public float Near, Far, FovY;
    /// <summary>The game's frame delta in seconds, read when <see cref="ClockReady"/>.</summary>
    public float DeltaS;
    /// <summary><c>AreaClock.Epoch</c>.</summary>
    public ulong Epoch;
    public byte ClockReady, LastTry;
    private byte _pad0, _pad1, _pad2, _pad3, _pad4, _pad5;
}

/// <summary>What an FSR begin or record answers, matching <c>cx_alloy::fsr::FsrOut</c> (12 bytes; checked against
/// <c>cxrs_alloy_fsr_abi_size(1)</c> by <c>Fsr.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFsrOut
{
    public byte Status;
    /// <summary>With FAILED: 1 the output image, 2 the exposure image.</summary>
    public byte Why;
    /// <summary>A record: this dispatch started FSR's history over.</summary>
    public byte Reset;
    private byte _pad0;
    /// <summary>The bytes pending for <c>CommandList.AppendRust</c>.</summary>
    public int Bytes;
    /// <summary>The display-size image FSR writes, which the frame goes on with.</summary>
    public uint Output;
}

/// <summary>FSR's exports (<c>rust/cx_ffi/src/alloy/pass_fsr.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    internal const byte FsrWhyOutput = 1, FsrWhyExposure = 2;

    // these take the pass's lock, make images, read the settings' mirror or record: no SuppressGCTransition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fsr_begin(nint dev, RustAlloyFsrFrame* frame, RustAlloyFsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fsr_record(nint dev, RustAlloyFsrFrame* frame, RustAlloyFsrOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fsr_take_reset(ulong epoch);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_fsr_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern float cxrs_alloy_fsr_frame_ms(byte ready, float deltaS);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_fsr_command(uint* images, int renderW, int renderH, float jitterX, float jitterY, float frameMs,
                                                       float near, float far, float fovY, byte reset, UpscaleCmd* cmd);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_fsr_abi_size(uint which);
}
