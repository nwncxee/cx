using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A bitmap font face's line height, ascent and space advance, in px.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBitmapMetrics
{
    public float Line, Ascent, Space;
}

/// <summary>One glyph of a bitmap font face: its trimmed box, the box's offset from the pen, its advance, and whether
/// its ink and the black under it draw anything.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBitmapGlyph
{
    public int W, H, XOff, YOff;
    public float Advance;
    public byte Ink, Under, _p0, _p1;
}

/// <summary>The game's classic bitmap fonts (<c>cx_core::ui::bitmap_font</c>), packed into bytes the font registry
/// carries where a TrueType font carries its file.</summary>
public static unsafe partial class RustHost
{
    /// <summary>The codepage slots 0x80 to 0xFF.</summary>
    private const int BitmapFontHighSlots = 128;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr cxrs_bitmap_font_build(
        byte* txi, nuint txiLen, byte* atlas, nuint atlasLen, byte isDds, ushort* high, nuint* outLen, byte* outRefusal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_bitmap_font_bytes(IntPtr font);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_bitmap_font_free(IntPtr font);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_bitmap_font_refusal_text(byte code, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_bitmap_font_is(byte* font, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_bitmap_font_metrics(byte* font, nuint len, float px, RustBitmapMetrics* outMetrics);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_bitmap_font_glyph(
        byte* font, nuint len, float px, uint code, byte* ink, byte* under, nuint cap, RustBitmapGlyph* outGlyph);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_bitmap_font_family(byte* resref, nuint len, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_bitmap_font_source(byte txi, byte atlas);

    /// <summary>The font <paramref name="txi"/> and its atlas describe, packed under the client's codepage; null, with
    /// the reason in <paramref name="why"/>, when they are no font the UI can draw.</summary>
    internal static byte[]? BitmapFontBuild(byte[] txi, byte[] atlas, bool isDds, out string? why)
    {
        ushort* high = stackalloc ushort[BitmapFontHighSlots];
        FillCodepageTable(high);
        nuint len = 0;
        byte refusal = 0;
        IntPtr font;
        fixed (byte* t = txi)
        fixed (byte* a = atlas)
            font = cxrs_bitmap_font_build(t, (nuint)txi.Length, a, (nuint)atlas.Length, isDds ? (byte)1 : (byte)0, high, &len, &refusal);
        if (font == IntPtr.Zero)
        {
            byte* words = cxrs_bitmap_font_refusal_text(refusal, &len);
            why = Encoding.UTF8.GetString(words, (int)len);
            return null;
        }
        try
        {
            why = null;
            return new ReadOnlySpan<byte>(cxrs_bitmap_font_bytes(font), (int)len).ToArray();
        }
        finally { cxrs_bitmap_font_free(font); }
    }

    /// <summary>True for bytes <see cref="BitmapFontBuild"/> packed.</summary>
    internal static bool BitmapFontIs(byte[] font)
    {
        fixed (byte* p = font) return cxrs_bitmap_font_is(p, (nuint)font.Length) != 0;
    }

    /// <summary>The metrics of a packed font's face at <paramref name="px"/>; false for any other bytes.</summary>
    internal static bool BitmapFontMetrics(byte[] font, float px, out RustBitmapMetrics metrics)
    {
        RustBitmapMetrics m = default;
        bool ok;
        fixed (byte* p = font) ok = cxrs_bitmap_font_metrics(p, (nuint)font.Length, px, &m) != 0;
        metrics = m;
        return ok;
    }

    /// <summary>A packed font's glyph for <paramref name="cp"/> at <paramref name="px"/>; false when it has none. Both
    /// layers are written when the spans hold its <c>W * H</c> bytes, top row first.</summary>
    internal static bool BitmapFontGlyph(byte[] font, float px, int cp, Span<byte> ink, Span<byte> under, out RustBitmapGlyph glyph)
    {
        RustBitmapGlyph g = default;
        bool ok;
        fixed (byte* p = font)
        fixed (byte* i = ink)
        fixed (byte* u = under)
            ok = cxrs_bitmap_font_glyph(p, (nuint)font.Length, px, (uint)cp, i, u, (nuint)Math.Min(ink.Length, under.Length), &g) != 0;
        glyph = g;
        return ok;
    }

    /// <summary>The name the bitmap font <paramref name="resref"/> is listed under.</summary>
    internal static string BitmapFontFamily(string resref)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(resref);
        nuint len = 0;
        fixed (byte* p = utf8)
        {
            byte* name = cxrs_bitmap_font_family(p, (nuint)utf8.Length, &len);
            return name == null ? resref : Encoding.UTF8.GetString(name, (int)len);
        }
    }

    /// <summary>Where a bitmap font comes from (a <c>FontSource</c>), given where its <c>.txi</c> and its atlas do.</summary>
    internal static byte BitmapFontSource(byte txi, byte atlas) => cxrs_bitmap_font_source(txi, atlas);
}
