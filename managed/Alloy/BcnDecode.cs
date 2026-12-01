using System;
using System.Runtime.InteropServices;
using Fmt = CX.Alloy.DdsReader.Fmt;

namespace CX.Alloy;

/// <summary>CPU BC1/BC2/BC3/BC7 block decoders backed by the verified Rust core (<c>cxrs</c>). Rows stay in file
/// order, as the compressed upload would have them. Pure: <c>tools/rastercheck</c> compiles it alone.</summary>
internal static unsafe class BcnDecode
{
    /// <summary>Formats this decoder takes.</summary>
    internal static bool Decodes(Fmt f) => f is Fmt.Bc1 or Fmt.Bc2 or Fmt.Bc3 or Fmt.Bc7;

    /// <summary>A BC2/BC3 or BC7 block, and a BC3 alpha block on its own: an alpha block then a colour block.</summary>
    internal const int BlockBytes = 16;

    [DllImport("cxrs")]
    private static extern int cxrs_bc3_alpha_block(byte* block, nuint blockLen, byte* rampOut, ulong* bitsOut);

    [DllImport("cxrs")]
    private static extern int cxrs_bcn_unpack(byte* blocks, nuint blocksLen, uint w, uint h, byte fmt, byte* dst, nuint dstLen);

    /// <summary>A BC3 alpha block's eight-entry ramp into <paramref name="ramp"/> and its sixteen 3-bit indices
    /// into <paramref name="bits"/>: endpoints then interpolants (or 0/255 when a0 &lt;= a1).</summary>
    internal static void AlphaBlock(ReadOnlySpan<byte> block, Span<byte> ramp, out ulong bits)
    {
        ulong b = 0;
        if (ramp.Length >= 8)
            fixed (byte* src = block, dst = ramp)
                cxrs_bc3_alpha_block(src, (nuint)block.Length, dst, &b);
        bits = b;
    }

    /// <summary>Texel <paramref name="t"/>'s alpha out of the ramp and index bits <see cref="AlphaBlock"/> read.</summary>
    internal static byte AlphaAt(ReadOnlySpan<byte> ramp, ulong bits, int t) => ramp[(int)((bits >> (3 * t)) & 7)];

    /// <summary>Bytes per decoded pixel: BC1 comes out RGB (the engine never sees its alpha), the rest RGBA.</summary>
    internal static int PixelBytes(Fmt f) => f == Fmt.Bc1 ? 3 : 4;

    /// <summary>Level 0 of a <paramref name="f"/> image, <paramref name="w"/> x <paramref name="h"/>, from
    /// <paramref name="blocks"/> into <paramref name="dst"/> (<see cref="PixelBytes"/> per pixel).</summary>
    internal static void Unpack(ReadOnlySpan<byte> blocks, int w, int h, Fmt f, Span<byte> dst)
    {
        if (w <= 0 || h <= 0) return;
        fixed (byte* src = blocks, outPtr = dst)
            cxrs_bcn_unpack(src, (nuint)blocks.Length, (uint)w, (uint)h, (byte)f, outPtr, (nuint)dst.Length);
    }
}
