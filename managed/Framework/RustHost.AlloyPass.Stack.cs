using System.Numerics;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One draw of a post stack stage or a SMAA pass, matching <c>cx_alloy::stack::StageFrame</c> (304 bytes). The
/// program writes the terms <see cref="Terms"/> names and it declares.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyStageFrame
{
    /// <summary><c>uProj</c>, raw engine bytes; read under <see cref="RustHost.StackTermsToon"/>.</summary>
    public Matrix4x4 Proj;
    /// <summary>The engine block staged this frame, for a program that reads it; a null buffer for none.</summary>
    public BufferBinding Engine;
    /// <summary>The grade the taa stage's precipitation takes: <c>uMode</c>, <c>uKnee</c>, <c>uExposure</c>, <c>uAcesMix</c>.</summary>
    public int Mode;
    public float Knee, Exposure, AcesMix;
    /// <summary><c>uRt</c>: SMAA's (1/w, 1/h, w, h).</summary>
    public Vector4 Rt;
    public float Bands, Ink, Edge, DepthThresh, ColorThresh, Hardness;
    public Vector2 DepthLin;
    public float Dither, Param, SharpAa;
    public int WxOn;
    public uint Seq;
    public int RectX, RectY, RectW, RectH;
    public RustAlloyPostImages Images;
    /// <summary>The frame's <c>CxImpulses</c> block; 0 for none.</summary>
    public uint Impulses;
    public uint Into;
    public byte Slot, Fmt, Load, LastTry;
    /// <summary>Where <see cref="Param"/> goes: 0 nowhere, 1 <c>uGamma</c>, 2 <c>uVibrance</c>, 3 <c>uSharp</c>.</summary>
    public byte ParamAt;
    /// <summary>A <c>RustHost.StackTerms*</c> mask.</summary>
    public byte Terms;
    private ushort _pad;
    private uint _pad1;
}

/// <summary>The post stack stages' exports (<c>rust/cx_ffi/src/alloy/pass_stack.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_STACK</c>.</summary>
    internal const byte PassStack = 32;
    /// <summary>The stack's slots past its stages (which take their place in the stack): the fused sharpen and vibrance,
    /// then SMAA's edge and weight passes, four presets each.</summary>
    internal const byte StackSharpVib = 7, StackSmaaEdge = 8, StackSmaaWeight = 12, StackSlots = 16;
    /// <summary><c>cx_alloy::stack::terms</c>.</summary>
    internal const byte StackTermsSharpen = 1, StackTermsToon = 2, StackTermsWx = 4, StackTermsRt = 8;
    /// <summary><c>cx_alloy::reflect::SKIP_*</c>, why a draw sat out: its refusal stands, or the device builds its pipeline
    /// again and the next frame asks again.</summary>
    internal const byte SkipStands = 1, SkipWaits = 2;
    /// <summary><c>cx_alloy::stack::READS_ENGINE</c>.</summary>
    internal const byte StackReadsEngine = 4;

    /// <summary>Creates pipelines and logs, so no <c>SuppressGCTransition</c>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_record(nint dev, RustAlloyStageFrame* frame, RustAlloyResolveOut* output);
    /// <summary>Whether a stack slot can draw into one <paramref name="fmt"/> target now: 0, <see cref="SkipStands"/> or
    /// <see cref="SkipWaits"/>, plus <see cref="StackReadsEngine"/>. Creates pipelines and logs, so no
    /// <c>SuppressGCTransition</c>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_ready(nint dev, byte slot, byte fmt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_declares(nint dev, byte slot, byte* name, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_stack_abi_size();
}
