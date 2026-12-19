using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One LUT asset's decode, matching <c>cx_alloy::lut::LutLoadOut</c> (52 bytes; checked against
/// <c>cxrs_alloy_lut_abi_size(2)</c> by <c>LutPass.SelfCheck</c>): on success the cube's id, side, source and sampling
/// terms; else why not.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLutLoadOut
{
    /// <summary>0, a <c>.cube</c> parse error (1..13), or a <c>RustHost.LutErrTga*</c>.</summary>
    public byte Err;
    /// <summary><c>RustHost.LutSrc*</c>.</summary>
    public byte Source;
    /// <summary><c>cx_core::formats::tga::ERR_*</c>, with <see cref="RustHost.LutErrTgaInvalid"/>.</summary>
    public byte TgaErr;
    private byte _pad;
    /// <summary>The <c>.cube</c> line a parse error is on, or the entries a truncated one held.</summary>
    public int ErrLine;
    public int Size;
    /// <summary>The TGA's size and bits per pixel.</summary>
    public int W, H, Bits;
    public Vector3 Scale, Bias;
    /// <summary>The cube's id for <see cref="RustAlloyLutFrame.Want"/>; 0 when refused.</summary>
    public uint Id;
}

/// <summary>One frame's LUT terms, matching <c>cx_alloy::lut::LutFrame</c> (32 bytes; checked against
/// <c>cxrs_alloy_lut_abi_size(0)</c> by <c>LutPass.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLutFrame
{
    /// <summary>The seconds clock the fade runs on.</summary>
    public double Now;
    /// <summary>The cube wanted (<see cref="RustAlloyLutLoadOut.Id"/>); 0 for none.</summary>
    public uint Want;
    public float Strength;
    /// <summary>The crossfade's length in seconds; 0 snaps.</summary>
    public float Fade;
    /// <summary>A new content generation drops the volumes and the fade.</summary>
    public int ContentGen;
    /// <summary><see cref="RustHost.LutLaneLive"/> or <see cref="RustHost.LutLaneCheck"/>.</summary>
    public byte Lane;
    public byte LastTry;
    private byte _pad0, _pad1, _pad2, _pad3, _pad4, _pad5;
}

/// <summary>What a LUT prepare answers, matching <c>cx_alloy::lut::LutOut</c> (76 bytes; checked against
/// <c>cxrs_alloy_lut_abi_size(1)</c> by <c>LutPass.SelfCheck</c>): READY with the volumes to bind, IDLE for none.
/// A null volume weighs 0.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLutOut
{
    public byte Status;
    private byte _pad0, _pad1, _pad2;
    public uint Cur, Prev;
    /// <summary>A volume's sampling scale, and its weight in <c>W</c>.</summary>
    public Vector4 CurScaleW, CurBias, PrevScaleW, PrevBias;
}

/// <summary>The 3D colour LUT's exports (<c>rust/cx_ffi/src/alloy/pass_lut.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_core::alloy::pass::lut::KIND_*</c>: what the asset is.</summary>
    internal const byte LutKindCube = 0, LutKindTga = 1;
    /// <summary><c>cx_core::alloy::pass::lut::SRC_*</c>.</summary>
    internal const byte LutSrcCube = 0, LutSrcStrip = 1, LutSrcHald = 2;
    /// <summary><c>cx_core::alloy::pass::lut::LUT_ERR_TGA_*</c>, after the <c>.cube</c> parser's 1..13 (2, too large, is
    /// shared).</summary>
    internal const byte LutErrTooLarge = 2, LutErrTgaShort = 20, LutErrTgaInvalid = 21, LutErrTgaBpp = 22, LutErrTgaDims = 23,
                        LutErrTgaDecode = 24;
    /// <summary><c>cx_alloy::lut::LANE_*</c>: the frame's volumes, and the GPU golden's own.</summary>
    internal const byte LutLaneLive = 0, LutLaneCheck = 1;

    // these take the LUT's lock, decode, make images or log: no SuppressGCTransition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_alloy_lut_load(byte* name, nuint nameLen, byte* raw, nuint rawLen, byte kind, RustAlloyLutLoadOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_lut_drop(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_lut_clear();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lut_prepare(nint dev, RustAlloyLutFrame* frame, RustAlloyLutOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_lut_release(nint dev, byte lane);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_lut_abi_size(uint which);

    /// <summary>Decodes one LUT asset named <paramref name="name"/> (ASCII) and keeps it; cold.</summary>
    internal static RustAlloyLutLoadOut AlloyLutLoad(string name, System.ReadOnlySpan<byte> raw, byte kind)
    {
        System.Span<byte> n = stackalloc byte[16];
        int len = System.Text.Encoding.ASCII.GetBytes(name.AsSpan(0, System.Math.Min(name.Length, 16)), n);
        RustAlloyLutLoadOut o = default;
        fixed (byte* np = n)
        fixed (byte* rp = raw)
            cxrs_alloy_lut_load(np, (nuint)len, rp, (nuint)raw.Length, kind, &o);
        return o;
    }
}
