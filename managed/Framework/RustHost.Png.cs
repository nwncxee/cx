using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>A PNG's pixels (<c>cx_core::formats::png</c>). Bridge to <c>cx_ffi::formats::png</c>.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_png_size(byte* file, nuint len, uint want, uint* w, uint* h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_png_read(byte* file, nuint len, uint want, uint* px, nuint count);

    /// <summary>The RGBA pixels of <paramref name="file"/>, bottom row first, halved while it is at least twice as long as
    /// <paramref name="want"/>, the length it is drawn at. Null when it is no PNG CX reads: damaged, interlaced or over 1024 px.</summary>
    internal static uint[]? PngPixels(ReadOnlySpan<byte> file, int want, out int w, out int h)
    {
        uint pw = 0, ph = 0;
        w = h = 0;
        fixed (byte* f = file)
        {
            if (cxrs_png_size(f, (nuint)file.Length, (uint)want, &pw, &ph) == 0) return null;
            uint[] px = new uint[pw * ph];
            fixed (uint* p = px)
                if (cxrs_png_read(f, (nuint)file.Length, (uint)want, p, (nuint)px.Length) == 0) return null;
            w = (int)pw; h = (int)ph;
            return px;
        }
    }
}
