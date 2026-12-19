using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One call of the highlight's full-screen draws, matching <c>cx_alloy::highlight::HlFrame</c> (296 bytes;
/// checked against <c>cxrs_alloy_highlight_abi_size</c> by <c>Highlight.SelfCheck</c>). Each op reads the terms it
/// names.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyHlFrame
{
    /// <summary><c>uInvVP</c>: <see cref="VpClean"/> inverted; read only where <see cref="InvOk"/>.</summary>
    public Matrix4x4 InvVp;
    /// <summary>The unjittered view-projection: a resolve's <c>uPrevVP</c> on the frame after.</summary>
    public Matrix4x4 VpClean;
    /// <summary><c>uUnjitter</c>.</summary>
    public Vector2 Unjitter;
    /// <summary><c>uFill</c>: the outline's fill opacity.</summary>
    public float Fill;
    /// <summary>The frame's number: the glow's history carries over from the frame before.</summary>
    public int Frame;
    /// <summary>Where on <see cref="Screen"/> the composite and the trigger highlight draw.</summary>
    public int DisplayX, DisplayY, DisplayW, DisplayH;
    /// <summary>The mask's size (<see cref="RustHost.HlArm"/>) or the glow layer's (<see cref="RustHost.HlGlow"/>).</summary>
    public int W, H;
    /// <summary>The staged triggers and their outline points (<see cref="RustHost.HlTrigger"/>).</summary>
    public int TrigCount, TrigPoints;
    /// <summary>The depth, the velocity, the samplers and stand-ins; the pass sets the rest.</summary>
    public RustAlloyPostImages Images;
    public uint Screen, Glow;
    /// <summary>The uniform arena's generation.</summary>
    public uint Seq;
    /// <summary>A <c>RustHost.Hl*</c> op.</summary>
    public byte Op;
    public byte ScreenFmt, GlowFmt;
    /// <summary>1: <see cref="InvVp"/> holds the inverse.</summary>
    public byte InvOk;
    /// <summary>1: this frame's mask drew.</summary>
    public byte Drawn;
    /// <summary>1: the glow's history starts over.</summary>
    public byte Reset;
    public byte LastTry;
    private byte _pad0, _pad1, _pad2, _pad3, _pad4;
}

/// <summary>What a highlight call answers, matching <c>cx_alloy::highlight::HlOut</c> (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyHlOut
{
    public byte Status;
    /// <summary><c>RustHost.PassNeedPrograms</c>: the slots to load, a bit each.</summary>
    public byte Need;
    /// <summary>1: a draw sat out.</summary>
    public byte Skipped;
    private byte _pad;
    /// <summary>The bytes pending for <c>CommandList.AppendRust</c> after a record.</summary>
    public int Bytes;
    public int Binds;
    /// <summary>The mask (arm), or the resolved image (highlight, glow); 0 when none.</summary>
    public uint Image;
}

/// <summary>The highlight's exports (<c>rust/cx_ffi/src/alloy/pass_highlight.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_HIGHLIGHT</c>.</summary>
    internal const byte PassHighlight = 65;
    /// <summary><c>cx_core::alloy::pass::highlight::SLOT_*</c>: the outline composite, the resolve (the outline's and the
    /// glow's) and the trigger highlight.</summary>
    internal const byte HlComp = 0, HlResolve = 1, HlTrig = 2, HlSlots = 3;
    /// <summary><c>cx_alloy::highlight::OP_*</c>.</summary>
    internal const byte HlArm = 0, HlHighlight = 1, HlGlow = 2, HlTrigger = 3;

    // makes images and pipelines and logs through the managed callback, so it keeps the GC transition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_highlight_record(nint dev, RustAlloyHlFrame* frame, byte* stage, nuint stageLen,
                                                            RustAlloyHlOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_highlight_abi_size();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_highlight_out_size();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern float cxrs_alloy_highlight_keep();
}
