using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>CPU BC1/BC3 block encoders backed by <c>cxrs</c>: bounding-box endpoints with a 1/16 inset, matte-alpha
/// exclusion, and nearest-palette indices. Cold load path, no allocation.</summary>
internal static unsafe class BcnEncode
{
    /// <summary>Texels at or below the engine's <c>fAlphaDiscardValue</c> (0.2) stay out of BC1 endpoint fitting.</summary>
    private const int MatteAlpha = 51;

    [DllImport("cxrs")]
    private static extern int cxrs_bcn_level_size(uint w, uint h, byte bc3);

    [DllImport("cxrs")]
    private static extern int cxrs_bcn_encode_level(byte* src, nuint srcLen, uint w, uint h, byte bc3, byte* dst, nuint dstLen);

    /// <summary>Encoded byte size of one level: ceil-to-block grid times 8 (BC1) or 16 (BC3).</summary>
    internal static int LevelSize(int w, int h, bool bc3)
        => w <= 0 || h <= 0 ? 0 : cxrs_bcn_level_size((uint)w, (uint)h, (byte)(bc3 ? 1 : 0));

    /// <summary>Encode one RGBA8 level into <paramref name="out"/> (sized by <see cref="LevelSize"/>).</summary>
    internal static void EncodeLevel(ReadOnlySpan<byte> src, int w, int h, bool bc3, Span<byte> @out)
    {
        if (w <= 0 || h <= 0) return;
        fixed (byte* s = src, d = @out)
            cxrs_bcn_encode_level(s, (nuint)src.Length, (uint)w, (uint)h, (byte)(bc3 ? 1 : 0), d, (nuint)@out.Length);
    }

    /// <summary>Off-device: round-trip the encoders through a spec-faithful decode. Solid blocks come back exact
    /// at 565/8-bit precision; gradients stay within one quantization step.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        Span<Rgba8> rgba = stackalloc Rgba8[16];
        Span<byte> blk = stackalloc byte[16];
        Span<Rgba8> outPx = stackalloc Rgba8[16];

        // The codecs read the engine's raster by reinterpreting it, so a texel has to be exactly its four
        // bytes in upload order and a three-byte one exactly its three: a padding byte would shear the image.
        Span<byte> raw = stackalloc byte[] { 1, 2, 3, 4, 5, 6, 7, 8 };
        ReadOnlySpan<Rgba8> asRgba = MemoryMarshal.Cast<byte, Rgba8>(raw);
        ReadOnlySpan<Rgb8> asRgb = MemoryMarshal.Cast<byte, Rgb8>(raw);
        bool cast = asRgba.Length == 2 && asRgba[0] == new Rgba8(1, 2, 3, 4) && asRgba[1] == new Rgba8(5, 6, 7, 8)
                 && asRgb.Length == 2 && asRgb[0] == new Rgb8(1, 2, 3) && asRgb[1] == new Rgb8(4, 5, 6);

        // Solid colour + solid alpha: both endpoints collapse, every pixel decodes to the quantized colour.
        rgba.Fill(new Rgba8(96, 160, 224, 200));
        EncodeLevel(MemoryMarshal.AsBytes(rgba), 4, 4, true, blk);
        DecodeBc3(blk, outPx);
        bool ok = cast;
        var want = new Rgba8((byte)((96 >> 3) * 255 / 31), (byte)((160 >> 2) * 255 / 63), (byte)((224 >> 3) * 255 / 31), 200);
        for (int i = 0; i < 16; i++) ok &= outPx[i] == want;

        // Black-to-white gradient with a ramping alpha: every decoded texel within one palette step.
        for (int i = 0; i < 16; i++)
        {
            byte v = (byte)(i * 17);
            rgba[i] = new Rgba8(v, v, v, (byte)(255 - i * 16));
        }
        EncodeLevel(MemoryMarshal.AsBytes(rgba), 4, 4, true, blk);
        DecodeBc3(blk, outPx);
        for (int i = 0; i < 16; i++)
        {
            int e = rgba[i].R - outPx[i].R;
            int a = rgba[i].A - outPx[i].A;
            // ALPHA everywhere, colour only where the texel is visible: the endpoint fit stops at
            // MatteAlpha on purpose (see there), so a texel under it has no colour promise to keep.
            ok &= (a < 0 ? -a : a) <= 24;                             // one BC4 palette step
            if (rgba[i].A > MatteAlpha) ok &= (e < 0 ? -e : e) <= 48;   // one BC1 palette step
        }

        // #357: the matte. Half a foliage block is dark leaf, half is the white the artist left under
        // alpha 0. Every VISIBLE texel has to come back dark -- fitted over all sixteen, the endpoint goes
        // white and the leaf edge decodes as the white rim this check exists to keep out.
        for (int i = 0; i < 16; i++)
        {
            bool leaf = i < 8;
            byte v = leaf ? (byte)40 : (byte)255;
            rgba[i] = new Rgba8(v, v, v, leaf ? (byte)255 : (byte)0);
        }
        EncodeLevel(MemoryMarshal.AsBytes(rgba), 4, 4, true, blk);
        DecodeBc3(blk, outPx);
        for (int i = 0; i < 8; i++) ok &= outPx[i].R < 80;

        // The edge clamp: a 5x5 level is four blocks whose overhang repeats the last row/column, so a solid
        // image stays solid and the size math agrees with the block grid.
        ok &= LevelSize(5, 5, false) == 4 * 8 && LevelSize(4, 4, true) == 16 && LevelSize(1, 1, false) == 8;

        // Transcode sizes its scratch by summing this over every level, so the block grid has to stay right
        // when the two axes bottom out at different levels -- a strip's tail sums as halves, not quarters,
        // and a ratio over level 0 would come up short.
        ok &= LevelSize(512, 16, true) == 128 * 4 * 16 && LevelSize(32, 1, true) == 8 * 16
              && LevelSize(1, 4096, false) == 1024 * 8;

        log.Info(ok ? "BcnEncode.SelfCheck: passed" : "BcnEncode.SelfCheck: FAILED");
        return ok;
    }

    /// <summary>Spec-faithful BC3 decode of one block, for the self-check only.</summary>
    private static void DecodeBc3(ReadOnlySpan<byte> blk, Span<Rgba8> outPx)
    {
        int a0 = blk[0], a1 = blk[1];
        ulong aIdx = 0;
        for (int b = 0; b < 6; b++) aIdx |= (ulong)blk[2 + b] << (b * 8);
        int c0 = blk[8] | (blk[9] << 8), c1 = blk[10] | (blk[11] << 8);
        uint cIdx = (uint)(blk[12] | (blk[13] << 8) | (blk[14] << 16) | (blk[15] << 24));
        for (int i = 0; i < 16; i++)
        {
            int ai = (int)((aIdx >> (i * 3)) & 7);
            byte a = (byte)(ai == 0 ? a0 : ai == 1 ? a1 : ((8 - ai) * a0 + (ai - 1) * a1) / 7);
            int ci = (int)((cIdx >> (i * 2)) & 3);
            outPx[i] = new Rgba8(Lerp(ci, Chan(c0, 0), Chan(c1, 0)), Lerp(ci, Chan(c0, 1), Chan(c1, 1)),
                                  Lerp(ci, Chan(c0, 2), Chan(c1, 2)), a);
        }
    }

    /// <summary>One channel off the BC1 palette at index <paramref name="ci"/>.</summary>
    private static byte Lerp(int ci, int e0, int e1)
        => (byte)(ci == 0 ? e0 : ci == 1 ? e1 : ci == 2 ? (2 * e0 + e1) / 3 : (e0 + 2 * e1) / 3);

    private static int Chan(int c565, int ch) => ch == 0 ? ((c565 >> 11) & 31) * 255 / 31
        : ch == 1 ? ((c565 >> 5) & 63) * 255 / 63 : (c565 & 31) * 255 / 31;
}
