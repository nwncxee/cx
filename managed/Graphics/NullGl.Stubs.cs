using System;
using CX.Framework;

namespace CX.Graphics;

public sealed unsafe partial class NullGl
{
    private const uint GlAlpha = 0x1906, GlRgb = 0x1907, GlBgra = 0x80E1;

    /// <summary>A <paramref name="w"/> x <paramref name="h"/> unsigned-byte block, rows padded to <paramref name="align"/>
    /// and <paramref name="rowLen"/> texels long (0 = <paramref name="w"/>), widened to RGBA8 into <paramref name="dst"/>
    /// (<paramref name="dstW"/> texels wide) at (<paramref name="x"/>, <paramref name="y"/>), the way GL expands each format.</summary>
    internal static void Widen(ReadOnlySpan<byte> src, int x, int y, int w, int h, int dstW, uint fmt, int bpp, int align, int rowLen,
                               byte[] dst)
    {
        if (bpp <= 0) return;
        _ = RustHost.P16NullGlUnpackRgba8(src, x, y, w, h, dstW, fmt, align, rowLen, dst);
    }

    /// <summary>The engine texture <paramref name="name"/> as the Rust stubs hold it: RGBA8 level 0 and its sampler state,
    /// or null when the engine never uploaded a kept format under it. A copy, so the caller may hold it past a re-upload.</summary>
    internal static byte[]? TakeTexture(uint name, out int w, out int h, out int min, out int mag, out int wrapS, out int wrapT)
        => RustHost.P16NullGlReadTexture(name, out w, out h, out min, out mag, out wrapS, out wrapT);

    /// <summary>The native Rust stub answering GL entry <paramref name="name"/>: its own where the engine acts on the
    /// answer, else the no-op that returns 0. Never null, so GLEW finds every entry it asks for.</summary>
    internal static IntPtr Proc(string name) => RustHost.P16NullGlProc(name);
}
