using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One draw of a post stack stage or a SMAA pass, matching <c>cx_alloy::stack::StageFrame</c> (272 bytes). The
/// program writes the terms <see cref="Terms"/> names and it declares.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyStageFrame
{
    /// <summary><c>uProj</c>, raw engine bytes; read under <see cref="RustHost.StackTermsToon"/>.</summary>
    public Matrix4x4 Proj;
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
    public uint Into;
    public byte Slot, Fmt, Load, LastTry;
    /// <summary>Where <see cref="Param"/> goes: 0 nowhere, 1 <c>uGamma</c>, 2 <c>uVibrance</c>, 3 <c>uSharp</c>.</summary>
    public byte ParamAt;
    /// <summary>A <c>RustHost.StackTerms*</c> mask.</summary>
    public byte Terms;
    private ushort _pad;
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

    /// <summary>Creates pipelines and logs, so no <c>SuppressGCTransition</c>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_record(nint dev, RustAlloyStageFrame* frame, RustAlloyResolveOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_stack_declares(nint dev, byte slot, byte* name, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_stack_abi_size();
}
