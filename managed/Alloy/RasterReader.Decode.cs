using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>The pure half of <see cref="RasterReader"/>: resource bytes in, the engine's pixels out via the verified
/// Rust core (<c>cxrs</c>). No engine reads, so <c>tools/rastercheck</c> runs it standalone.</summary>
public sealed unsafe partial class RasterReader
{
    /// <summary>The 18-byte TGA file header, little-endian as the file is.</summary>
    [StructLayout(LayoutKind.Sequential, Pack = 1)]
    internal struct TgaHeader
    {
        /// <summary>Bytes of image id between the header and the colour map.</summary>
        public byte IdLength;
        /// <summary>1 when a colour map follows.</summary>
        public byte ColorMapType;
        /// <summary>The image type: 1/9 colour-mapped, 2/10 true colour, 3/11 greyscale; 9, 10 and 11 are RLE.</summary>
        public byte ImageType;
        /// <summary>Index of the first colour-map entry.</summary>
        public ushort ColorMapFirst;
        /// <summary>Entries in the colour map.</summary>
        public ushort ColorMapLength;
        /// <summary>Bits per colour-map entry.</summary>
        public byte ColorMapBits;
        /// <summary>Image origin, unused.</summary>
        public ushort XOrigin, YOrigin;
        /// <summary>Image size in pixels.</summary>
        public ushort Width, Height;
        /// <summary>Bits per pixel.</summary>
        public byte PixelBits;
        /// <summary>Descriptor bits, unused.</summary>
        public byte Descriptor;
    }
    /// <summary><c>ReadUnmappedRLETGA</c>'s refusal: more decoded bytes than this and the demand fails.</summary>
    private const uint TgaRleMax = 0x0fffffff;   // not-an-offset: a size cap
    /// <summary>One PLT layer's palette row: 256 four-byte entries (<c>ImageDecode</c>'s <c>row &lt;&lt; 10</c>).</summary>
    private const int PltRowBytes = 1024;
    /// <summary><c>ImageDecode</c>'s stack cache holds 15 rows; more overrun it.</summary>
    private const int PltMaxLayers = 15;

    internal enum Verdict { Pixels, Rejects, Unchecked }

    internal struct Tga
    {
        public int W, H, Type;
        /// <summary>Bytes per pixel out: the header's bits over 8, or the colour-map entry's bytes.</summary>
        public int Px;
        /// <summary>Where the pixel, index or RLE packet stream starts: after header, id and colour map.</summary>
        public int Offset;
        /// <summary>A colour-mapped file's map: entry bytes (0 = true-colour), first index, entry count, offset.</summary>
        public int Cmap, CmapFirst, CmapLen, CmapAt;
        /// <summary>The pixels' byte size; fits an int whenever the verdict is <see cref="Verdict.Pixels"/>.</summary>
        public int Bytes => W * H * Px;
        /// <summary>A file the engine does not decode faithfully and Alloy does (colour-mapped or type 11).</summary>
        public bool Beyond => Cmap != 0 || Type == 11;
        /// <summary>RLE packets rather than a verbatim pixel run.</summary>
        public bool Rle => Type == 10 || Type == 11;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeTgaInfo
    {
        public int W, H, ImgType, Px, Offset, Cmap, CmapFirst, CmapLen, CmapAt;
        public byte Verdict, Err, CmapType, CmapBits, PixelBits;
        public long ErrDetail, ErrAvail;
    }

    [DllImport("cxrs")]
    private static extern byte cxrs_tga_parse(byte* raw, nuint rawLen, NativeTgaInfo* info);
    [DllImport("cxrs")]
    private static extern int cxrs_tga_decode(byte* raw, nuint rawLen, NativeTgaInfo* info, byte* dst, nuint dstLen);
    [DllImport("cxrs")]
    private static extern int cxrs_tga_decode_inplace(byte* pixels, nuint pixelsLen, NativeTgaInfo* info);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_strays(byte* pairs, nuint len, int layers);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_composite(byte* pairs, nuint pairsLen, byte* palette, nuint paletteLen, int* rows, nuint rowsLen, uint* dst, nuint dstLen);

    private static NativeTgaInfo ToNative(in Tga t) => new()
    {
        W = t.W, H = t.H, ImgType = t.Type, Px = t.Px, Offset = t.Offset,
        Cmap = t.Cmap, CmapFirst = t.CmapFirst, CmapLen = t.CmapLen, CmapAt = t.CmapAt,
        Verdict = (byte)Verdict.Pixels,
    };

    /// <summary>Classify TGA bytes into <see cref="Verdict.Pixels"/>, <see cref="Verdict.Rejects"/>, or
    /// <see cref="Verdict.Unchecked"/> matching <c>OnResourceServiced</c> and Alloy's colour-mapped/type-11 support.</summary>
    internal static Verdict ParseTga(ReadOnlySpan<byte> raw, out Tga t, out string? why)
    {
        NativeTgaInfo n = default;
        byte v;
        fixed (byte* p = raw) v = cxrs_tga_parse(p, (nuint)raw.Length, &n);
        t = new Tga
        {
            W = n.W, H = n.H, Type = n.ImgType, Px = n.Px, Offset = n.Offset,
            Cmap = n.Cmap, CmapFirst = n.CmapFirst, CmapLen = n.CmapLen, CmapAt = n.CmapAt,
        };
        if (v == (byte)Verdict.Pixels) { why = null; return Verdict.Pixels; }
        why = n.Err switch
        {
            1 => $"{n.ErrAvail} bytes, shorter than the header",
            2 => $"colour map type {n.CmapType}, {n.CmapBits}-bit entries, {n.PixelBits}-bit indices",
            3 => $"colour-mapped, decodes to {n.ErrDetail} bytes",
            4 => "an index outside the colour map, or the stream ends before the pixels do",
            5 => $"type {t.Type} at {t.Px} byte(s)/pixel: the engine's R/B swap reaches past each pixel",
            6 => "0 bytes/pixel",
            7 => $"{n.ErrAvail} bytes, the pixels end at {n.ErrDetail}",
            8 => $"RLE at {t.Px} byte(s)/pixel",
            9 => $"RLE size {n.ErrDetail} wraps the engine's 32-bit product",
            10 => $"RLE decodes to {n.ErrDetail} bytes",
            11 => "the RLE stream ends before the pixels do",
            12 => $"greyscale RLE at {t.Px} byte(s)/pixel",
            13 => $"greyscale RLE decodes to {n.ErrDetail} bytes",
            14 => $"image type {t.Type}",
            _ => "unrecognised TGA shape",
        };
        return (Verdict)v;
    }

    /// <summary>Decode a <see cref="Verdict.Pixels"/> TGA into <paramref name="dst"/> (<see cref="Tga.Bytes"/> long),
    /// routing in-place uncompressed buffers through a dedicated entry point so Rust never sees aliasing slices.
    /// Returns false if the native decoder refused the buffer.</summary>
    internal static bool DecodeTga(ReadOnlySpan<byte> raw, in Tga t, Span<byte> dst)
    {
        NativeTgaInfo nt = ToNative(in t);
        if (!t.Rle && t.Cmap == 0 && t.Offset <= raw.Length && !dst.IsEmpty
            && Unsafe.AreSame(ref MemoryMarshal.GetReference(raw[t.Offset..]), ref MemoryMarshal.GetReference(dst)))
        {
            fixed (byte* dp = dst) return cxrs_tga_decode_inplace(dp, (nuint)dst.Length, &nt) != 0;
        }
        fixed (byte* rp = raw, dp = dst)
            return cxrs_tga_decode(rp, (nuint)raw.Length, &nt, dp, (nuint)dst.Length) != 0;
    }

    /// <summary>The first of the <paramref name="px"/> pairs whose layer has no cached row, or -1.</summary>
    internal static int PltStrays(ReadOnlySpan<byte> px, int layers)
    {
        fixed (byte* p = px) return cxrs_plt_strays(p, (nuint)px.Length, layers);
    }

    /// <summary><c>ImageDecode</c>'s composite into <paramref name="dst"/> (one entry per pixel), for pixels
    /// <see cref="PltStrays"/> passed.</summary>
    internal static void DecodePlt(ReadOnlySpan<byte> px, ReadOnlySpan<byte> palette, ReadOnlySpan<int> rows, Span<uint> dst)
    {
        fixed (byte* pp = px, pal = palette)
        fixed (int* rp = rows)
        fixed (uint* dp = dst)
            cxrs_plt_composite(pp, (nuint)px.Length, pal, (nuint)palette.Length, rp, (nuint)rows.Length, dp, (nuint)dst.Length);
    }
}
