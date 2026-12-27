using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>Frame generation's frame, matching <c>cx_alloy::frame_gen::FrameGenFrame</c> (48 bytes; checked against
/// <c>cxrs_alloy_frame_gen_abi_size</c> by <c>FrameGen.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFrameGenFrame
{
    /// <summary>The screen holding everything but the UI, and the render-size depth and velocity.</summary>
    public uint Screen, Depth, Motion;
    public int RenderW, RenderH;
    public float Near, Far, FovY;
    /// <summary>The game's frame delta in seconds, read when <see cref="ClockReady"/>.</summary>
    public float DeltaS;
    public byte ClockReady;
    /// <summary>0 the frame, 1 AMD's debug overlay on the made frames, 2 made frames alone.</summary>
    public byte View;
    private byte _pad0, _pad1;
    /// <summary><c>AreaClock.Epoch</c>.</summary>
    public ulong Epoch;
}

/// <summary>Frame generation's exports (<c>rust/cx_ffi/src/alloy/pass_frame_gen.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    // takes the pass's lock and records: no SuppressGCTransition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_frame_gen_record(RustAlloyFrameGenFrame* frame);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_frame_gen_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_frame_gen_abi_size();
}
