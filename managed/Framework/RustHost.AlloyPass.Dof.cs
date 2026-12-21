using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>Depth of field's focus inputs, matching <c>cx_core::alloy::pass::dof::Scene</c> (28 bytes; checked against
/// <c>cxrs_alloy_dof_abi_size(2)</c> by <c>DepthOfField.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDofScene
{
    public float CamDist, PitchDeg, MouseDepth, AheadU, AheadL, AheadR;
    public byte Dialog, Cutscene;
    private byte _pad0, _pad1;
}

/// <summary>One frame of depth of field, matching <c>cx_alloy::dof::DofFrame</c> (92 bytes; checked against
/// <c>cxrs_alloy_dof_abi_size(0)</c> by <c>DepthOfField.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDofFrame
{
    /// <summary>The HDR colour and the world depth.</summary>
    public uint Color, Depth;
    /// <summary>The colour's size, which the output takes.</summary>
    public int W, H;
    public float Near, Far;
    /// <summary>Seconds since the last frame, for the focus's ease.</summary>
    public float Dt;
    /// <summary>The depth's sub-pixel offset from the colour, in UV, under FSR.</summary>
    public float JitterU, JitterV;
    public RustAlloyDofScene Scene;
    /// <summary>The mouse on the display, rows from the bottom; the display; the depth's size.</summary>
    public int MouseX, MouseY, DisplayW, DisplayH, DepthW, DepthH;
    /// <summary>1: the focus takes the depths last read (the live frame); 0: the scene's own.</summary>
    public byte Landed;
    public byte LastTry;
    private byte _pad0, _pad1;
}

/// <summary>What a depth of field record or focus read answers, matching <c>cx_alloy::dof::DofOut</c> (64 bytes; checked
/// against <c>cxrs_alloy_dof_abi_size(1)</c> by <c>DepthOfField.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDofOut
{
    public byte Status;
    /// <summary>With FAILED: 1 the output image, 2 the read-back buffer.</summary>
    public byte Why;
    private byte _pad0, _pad1;
    /// <summary>The bytes pending for <c>CommandList.AppendRust</c>.</summary>
    public int Bytes;
    /// <summary>A focus read's word for <c>WhenDone</c>, and the buffer it lands in.</summary>
    public int Ticket;
    public uint Read;
    /// <summary>A record's dispatch; its output is the image the frame goes on with.</summary>
    public DofCmd Cmd;
}

/// <summary>Depth of field's exports (<c>rust/cx_ffi/src/alloy/pass_dof.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    internal const byte DofWhyOutput = 1, DofWhyRead = 2;

    // these take the pass's lock, read the settings' mirror or record through the shared encoder: no SuppressGCTransition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_record(nint dev, RustAlloyDofFrame* frame, RustAlloyDofOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_ask(nint dev, RustAlloyDofFrame* frame, RustAlloyDofOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_landed(int ticket, byte ran, float* got);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern float cxrs_alloy_dof_mouse_depth();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_dof_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_dof_reset();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_dof_drop(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_focus(RustAlloyDofScene* scene, float* band);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_ease(float* cur, float* target, float dt, float* band);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_dof_command(uint color, uint depth, uint output, float* band, int height, float near, float far,
                                                       float jitterU, float jitterV, DofCmd* cmd);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_dof_abi_size(uint which);
}
