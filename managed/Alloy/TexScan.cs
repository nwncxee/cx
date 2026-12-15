using System;
using System.Buffers;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// What the texture consumers need, computed from the engine's decoded image at the upload funnel where it is
/// still in memory: the cutout hole fraction the caster pass masks on, the mean colour the fog converges on, and
/// the RGBA copy the BCn transcode encodes from. No <c>glGetTexImage</c> on the owned path: on radeonsi a readback
/// of a texture the engine's context also draws with re-lays it out and the driver reports a GPU reset.
/// </summary>
internal static unsafe class TexScan
{
    /// <summary>The pool a load's pixels go through, and it alone: <see cref="DropPixelPool"/> lets go of everything it kept.</summary>
    private sealed class PixelPoolState
    {
        public volatile ArrayPool<byte> Pool = NewPixelPool();
    }

    private static readonly PixelPoolState _pixels = new();
    private const int PooledPerSize = 8;
    private static ArrayPool<byte> NewPixelPool() => ArrayPool<byte>.Create(1 << 28, PooledPerSize);

    /// <summary>Pixels on their way to the encoder. A load reuses its arrays across the decode workers instead of leaving
    /// each as garbage; the shared pool would keep them for the session, so this one goes when the load has.</summary>
    internal static ArrayPool<byte> PixelPool => _pixels.Pool;

    /// <summary>A quiet moment after a load: what the pool kept becomes garbage. An array still rented returns to the new
    /// pool, which holds the same sizes.</summary>
    internal static void DropPixelPool() => _pixels.Pool = NewPixelPool();

    /// <summary>The engine's own format indices into its format translation table; it never uploads DXT3. An
    /// uncompressed sheet is cut into cells, compressed data is one image.</summary>
    private const int FmtDxt1 = 7, FmtDxt5 = 8;
    /// <summary>The last engine format code the compressed branch did not recognise; for the funnel diagnostic.</summary>
    internal static int LastRefusedFormat = -1;

    internal struct Result
    {
        /// <summary>Fraction of texels whose alpha falls under the cutout threshold; 0 = a slab.</summary>
        public float Holes;
        /// <summary>Fraction of texels whose alpha is neither under the cutout threshold nor opaque (&gt;= 248):
        /// the part of the image a 0.2 alpha test turns into solid that vanilla's blend keeps soft.</summary>
        public float Graded;
        /// <summary>Mean colour, 0..1 in the texture's own (sRGB) encoding; valid when <see cref="MeanOk"/>.</summary>
        public Vector3 Mean;
        public bool MeanOk;
        /// <summary>The cell as RGBA8, top row first as the engine uploads it; null when not asked for or the image
        /// is not 3- or 4-byte uncompressed. Rented from ArrayPool with room for the whole mip chain
        /// (<see cref="ChainBytes"/>), so the transcode builds its mips in place; W*H*4 bytes are valid. Whoever
        /// drops it returns it.</summary>
        public byte[]? Rgba;
        public int W, H;
        /// <summary>The engine asked for a mip chain on this texture.</summary>
        public bool Mips;
    }

    /// <summary>What the ENGINE says this texture is, straight off its own virtuals -- the counterpart to
    /// what the device holds. When the two disagree the upload is the
    /// suspect; when they agree the resource is.</summary>
    internal static string Describe(IntPtr tex)
    {
        if (tex == IntPtr.Zero) return "eng=?";
        var t = new CAurTexture(tex);
        return $"eng {t.GetWidth()}x{t.GetHeight()} bpp={t.GetBPP()} cells={t.GetNumX()}x{t.GetNumY()} "
             + $"cmp={t.GetCompressedSize()} fmt={t.GetCompressionFormat()} mips={t.GetMipMap() & MipCountMask} img={(t.GetImage() != IntPtr.Zero ? 1 : 0)}";
    }

    /// <summary>The mip-chain count occupies the low byte of what <c>GetMipMap</c> returns.</summary>
    private const int MipCountMask = 0xff;   // not-an-offset: the low byte of the mip word

    /// <summary>Scan one cell of the texture's decoded image. False = no image to read (already freed, or a
    /// layout this scanner does not know), and the consumers fall back to their safe verdicts.</summary>
    internal static bool Scan(IntPtr tex, int cell, float alphaCut, bool wantPixels, out Result r)
    {
        r = default;
        if (tex == IntPtr.Zero) return false;
        var t = new CAurTexture(tex);
        byte* px = (byte*)t.GetImage();
        if (px == null) return false;
        int w = t.GetWidth(), h = t.GetHeight();
        if (w <= 0 || h <= 0) return false;
        r.Mips = (t.GetMipMap() & MipCountMask) != 0;
        int cut = (int)(alphaCut * 255f);
        if (t.GetCompressedSize() > 0)
        {
            int fmt = t.GetCompressionFormat();
            int hdr = t.GetNumMipHeaderBytes();
            r.W = w; r.H = h;
            if (DdsReader.Lookup(px, out DdsReader.Info dds) && !DdsReader.EngineUploads(dds.Format))
                return ScanDecoded(px, hdr, w, h, dds.Format, cut, ref r);
            if (fmt == FmtDxt1) ScanDxt(DxtTop(px, hdr, w, h, false), w, h, false, cut, ref r);
            else if (fmt == FmtDxt5) ScanDxt(DxtTop(px, hdr, w, h, true), w, h, true, cut, ref r);
            else { LastRefusedFormat = fmt; return false; }
            return true;
        }
        int bpp = t.GetBPP(), nx = t.GetNumX(), ny = t.GetNumY();
        if (!RustHost.P18SaTexScanCellBounds(w, h, bpp, nx, ny, cell, out RustSaTexScanCellBounds cb) || cb.Valid == 0)
            return false;
        int cw = cb.Cw, ch = cb.Ch, x0 = cb.X0, y0 = cb.Y0;
        long stride = (long)cb.Stride;
        var image = new ReadOnlySpan<byte>(px, (int)cb.ImageBytes);
        ScanRaw(image, stride, bpp, x0, y0, cw, ch, cut, ref r);
        r.W = cw; r.H = ch;
        if (wantPixels && bpp >= 3)
        {
            byte[] o = PixelPool.Rent((int)ChainBytes(cw, ch, r.Mips));
            for (int y = 0; y < ch; y++)
            {
                ReadOnlySpan<byte> s0 = image.Slice((int)((y0 + y) * stride + (long)x0 * bpp));
                Span<byte> d0 = o.AsSpan((int)((long)y * cw * 4));
                for (int x = 0; x < cw; x++)
                { ReadOnlySpan<byte> s = s0.Slice(x * bpp); Span<byte> d = d0.Slice(x * 4); d[0] = s[0]; d[1] = s[1]; d[2] = s[2]; d[3] = bpp == 4 ? s[3] : (byte)255; }
                }
            r.Rgba = o;
        }
        return true;
    }

    /// <summary>Level 0 of the texture's decoded image as RGBA8, rows in upload order -- what a GL readback of the
    /// uploaded level gives, read off the engine's own copy: DXT1/DXT5 and the DDS formats with a decoder here, or a
    /// 3- or 4-byte raster. Null when the engine holds no image or the layout is not one of those. Cold, allocates.</summary>
    internal static byte[]? TopRgba(IntPtr tex, out int w, out int h)
    {
        w = h = 0;
        if (tex == IntPtr.Zero) return null;
        var t = new CAurTexture(tex);
        byte* px = (byte*)t.GetImage();
        w = t.GetWidth(); h = t.GetHeight();
        if (px == null || w <= 0 || h <= 0) return null;
        var o = new byte[w * h * 4];
        if (t.GetCompressedSize() > 0)
        {
            int hdr = t.GetNumMipHeaderBytes(), fmt = t.GetCompressionFormat();
            DdsReader.Fmt f = DdsReader.Lookup(px, out DdsReader.Info dds) && !DdsReader.EngineUploads(dds.Format) ? dds.Format
                            : fmt == FmtDxt1 ? DdsReader.Fmt.Bc1 : fmt == FmtDxt5 ? DdsReader.Fmt.Bc3 : DdsReader.Fmt.None;
            if (!BcnDecode.Decodes(f)) return null;
            int lvl = DdsReader.LevelSize(w, h, DdsReader.ChannelsOf(f)), n = BcnDecode.PixelBytes(f);
            var dec = new byte[w * h * n];
            BcnDecode.Unpack(new ReadOnlySpan<byte>(px, hdr + lvl).Slice(hdr), w, h, f, dec);
            Widen(dec, n, o);
            return o;
        }
        int bpp = t.GetBPP();
        if (bpp is not (3 or 4)) return null;
        Widen(new ReadOnlySpan<byte>(px, w * h * bpp), bpp, o);
        return o;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeScanStats
    {
        public float Holes, Graded, MeanR, MeanG, MeanB;
        public byte MeanOk, Pad0, Pad1, Pad2;
    }

    [InlineArray(16)]
    private struct U32x16 { private uint _v; }

    [InlineArray(16)]
    private struct U64x16 { private ulong _v; }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeChainLayout
    {
        public uint Levels;
        public U32x16 Lw;
        public U32x16 Lh;
        public U64x16 Off;
        public ulong Total;
    }

    [DllImport("cxrs")]
    private static extern int cxrs_tex_widen(byte* src, nuint srcLen, uint bpp, byte* dst, nuint dstLen);

    [DllImport("cxrs")]
    private static extern int cxrs_tex_scan_raw(byte* px, nuint pxLen, nuint stride, uint bpp, uint x0, uint y0, uint cw, uint ch, int cut, NativeScanStats* outStats);

    [DllImport("cxrs")]
    private static extern int cxrs_tex_scan_dxt(byte* data, nuint dataLen, uint w, uint h, byte dxt5, int cut, NativeScanStats* outStats);

    [DllImport("cxrs")]
    private static extern int cxrs_tex_scan_bcn(byte* blocks, nuint blocksLen, uint w, uint h, byte fmt, int cut, NativeScanStats* outStats);

    [DllImport("cxrs")]
    private static extern ulong cxrs_mip_chain_bytes(uint w, uint h, byte mips);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_chain_layout(uint w, uint h, byte mips, uint maxLevels, NativeChainLayout* outLayout);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_build_levels(byte* px, nuint pxLen, uint levels, int* lw, int* lh, long* off);

    private static void ApplyStats(in NativeScanStats s, ref Result r)
    {
        r.Holes = s.Holes;
        r.Graded = s.Graded;
        if (s.MeanOk != 0) { r.Mean = new Vector3(s.MeanR, s.MeanG, s.MeanB); r.MeanOk = true; }
    }

    /// <summary>RGB or RGBA texels into RGBA8, alpha 255 where the source has none.</summary>
    internal static void Widen(ReadOnlySpan<byte> src, int bpp, Span<byte> dst)
    {
        if (bpp <= 0) return;
        fixed (byte* s = src, d = dst)
            cxrs_tex_widen(s, (nuint)src.Length, (uint)bpp, d, (nuint)dst.Length);
    }

    /// <summary>A format the engine names by its same-sized stand-in (BC7 as DXT5 and so on) is scanned directly
    /// block-by-block in Rust with zero temporary decode buffer.</summary>
    private static bool ScanDecoded(byte* image, int hdr, int w, int h, DdsReader.Fmt f, int cut, ref Result r)
    {
        if (!BcnDecode.Decodes(f)) { LastRefusedFormat = FmtDecodedBase + (int)f; return false; }
        int lvl = DdsReader.LevelSize(w, h, DdsReader.ChannelsOf(f));
        ReadOnlySpan<byte> blocks = new ReadOnlySpan<byte>(image, hdr + lvl).Slice(hdr);
        NativeScanStats stats = default;
        int ok;
        fixed (byte* p = blocks)
            ok = cxrs_tex_scan_bcn(p, (nuint)blocks.Length, (uint)w, (uint)h, (byte)f, cut, &stats);
        if (ok == 0) return false;
        ApplyStats(in stats, ref r);
        return true;
    }

    /// <summary><see cref="LastRefusedFormat"/> for a DDS format with no decoder: this plus its <see cref="DdsReader.Fmt"/>.</summary>
    private const int FmtDecodedBase = 100;

    /// <summary>The top level of a BC1/BC3 image that begins <paramref name="hdr"/> bytes into <paramref name="image"/>.</summary>
    private static ReadOnlySpan<byte> DxtTop(byte* image, int hdr, int w, int h, bool dxt5)
        => RustHost.P18SaTexScanDxtBytes(hdr, w, h, dxt5, out nuint total)
            ? new ReadOnlySpan<byte>(image, (int)total).Slice(hdr)
            : ReadOnlySpan<byte>.Empty;

    /// <summary>Full-resolution alpha count and strided mean colour via <c>cxrs</c>.</summary>
    private static void ScanRaw(ReadOnlySpan<byte> px, long stride, int bpp, int x0, int y0, int cw, int ch, int cut, ref Result r)
    {
        if (stride < 0 || bpp <= 0 || x0 < 0 || y0 < 0 || cw <= 0 || ch <= 0) return;
        NativeScanStats stats = default;
        fixed (byte* p = px)
            cxrs_tex_scan_raw(p, (nuint)px.Length, (nuint)stride, (uint)bpp, (uint)x0, (uint)y0, (uint)cw, (uint)ch, cut, &stats);
        ApplyStats(in stats, ref r);
    }

    /// <summary>DXT1/DXT5 blocks: alpha per texel and endpoint mean via <c>cxrs</c>.</summary>
    private static void ScanDxt(ReadOnlySpan<byte> data, int w, int h, bool dxt5, int cut, ref Result r)
    {
        if (w <= 0 || h <= 0) return;
        NativeScanStats stats = default;
        fixed (byte* p = data)
            cxrs_tex_scan_dxt(p, (nuint)data.Length, (uint)w, (uint)h, (byte)(dxt5 ? 1 : 0), cut, &stats);
        ApplyStats(in stats, ref r);
    }

    /// <summary>The mean colour alone of a decoded raster (1, 3 or 4 bytes per texel), 0..1 in the image's
    /// own encoding -- the value <see cref="Result.Mean"/> carries, for a texture the registry decoded.</summary>
    internal static bool MeanOfRaster(byte* px, int w, int h, int bpp, out Vector3 mean)
    {
        Result r = default;
        ScanRaw(new ReadOnlySpan<byte>(px, w * h * bpp), (long)w * bpp, bpp, 0, 0, w, h, 0, ref r);
        mean = r.Mean;
        return r.MeanOk;
    }

    /// <summary>...and of a BC1/BC3 top level, from the block endpoints as <see cref="ScanDxt"/> takes it.</summary>
    internal static bool MeanOfDxt(byte* data, int w, int h, bool dxt5, out Vector3 mean)
    {
        Result r = default;
        ScanDxt(DxtTop(data, 0, w, h, dxt5), w, h, dxt5, 0, ref r);
        mean = r.Mean;
        return r.MeanOk;
    }

    /// <summary>Box-filter mip chain in place, colour alpha-weighted: level i+1 written from level i.
    /// <paramref name="off"/> and the sizes are the chain the caller laid out with <see cref="Chain"/>.</summary>
    internal static void BuildMips(byte* px, int levels, int* lw, int* lh, long* off)
    {
        if (levels < 2 || px == null || lw == null || lh == null || off == null) return;
        long total = off[levels - 1] + (long)lw[levels - 1] * lh[levels - 1] * 4;
        if (total <= 0) return;
        cxrs_mip_build_levels(px, (nuint)total, (uint)levels, lw, lh, off);
    }

    /// <summary>RGBA8 bytes of the chain <see cref="Chain"/> lays out (uncapped, so never less).</summary>
    internal static long ChainBytes(int w, int h, bool mips)
        => w <= 0 || h <= 0 ? 0 : (long)cxrs_mip_chain_bytes((uint)w, (uint)h, (byte)(mips ? 1 : 0));

    /// <summary>Lay out a chain from <paramref name="w"/> x <paramref name="h"/> down to 1x1 (one level when
    /// <paramref name="mips"/> is false), capped at <paramref name="max"/> levels.</summary>
    internal static int Chain(int w, int h, bool mips, int max, int* lw, int* lh, long* off, out long total)
    {
        if (w <= 0 || h <= 0 || max <= 0) { total = 0; return 0; }
        NativeChainLayout layout = default;
        int n = cxrs_mip_chain_layout((uint)w, (uint)h, (byte)(mips ? 1 : 0), (uint)max, &layout);
        for (int i = 0; i < n; i++)
        {
            lw[i] = (int)layout.Lw[i];
            lh[i] = (int)layout.Lh[i];
            off[i] = (long)layout.Off[i];
        }
        total = (long)layout.Total;
        return n;
    }

    /// <summary>Off-device: a DXT1 block keyed transparent on index 3 counts its holes, a DXT5 ramp block
    /// counts alpha under the cut exactly, the chain lays out to 1x1, and a 2x2 box of the four corner
    /// colours averages to grey.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        // DXT1: c0 = 0 <= c1 = 0xffff -> 4-colour+key mode; indices all 3 -> every texel transparent
        byte* d1 = stackalloc byte[8] { 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
        Result r = default; ScanDxt(new ReadOnlySpan<byte>(d1, 8), 4, 4, false, 51, ref r);
        check.Expect(r.Holes == 1f, $"dxt1 keyed block: holes {r.Holes}");
        byte* d1s = stackalloc byte[8] { 0xff, 0xff, 0, 0, 0, 0, 0, 0 };   // c0 > c1: opaque mode
        r = default; ScanDxt(new ReadOnlySpan<byte>(d1s, 8), 4, 4, false, 51, ref r);
        check.Expect(r.Holes == 0f && r.MeanOk && MathF.Abs(r.Mean.X - 0.5f) < 0.01f, $"dxt1 opaque block: holes {r.Holes} mean {r.Mean}");
        // DXT5: a0 = 255, a1 = 0, indices: texel 0 -> 1 (alpha 0), the rest 0 (alpha 255)
        byte* d5 = stackalloc byte[16]; d5[0] = 255; d5[1] = 0; d5[2] = 1;
        r = default; ScanDxt(new ReadOnlySpan<byte>(d5, 16), 4, 4, true, 51, ref r);
        check.Expect(MathF.Abs(r.Holes - 1f / 16f) < 1e-6f, $"dxt5 ramp block: holes {r.Holes}");
        int* lw = stackalloc int[16], lh = stackalloc int[16]; long* off = stackalloc long[16];
        int n = Chain(8, 2, true, 16, lw, lh, off, out long total);
        check.Expect(n == 4 && lw[3] == 1 && lh[3] == 1 && total == (16 + 4 + 2 + 1) * 4 && ChainBytes(8, 2, true) == total, $"chain 8x2: {n} levels, {total} bytes");
        check.Expect(Chain(64, 64, false, 16, lw, lh, off, out _) == 1, "no mips = one level");
        // Five texels: the 2x2 base level, then the one texel BuildMips writes for level 1.
        Span<Rgba8> texels = stackalloc Rgba8[4 + 1];
        for (int i = 0; i < 4; i++) texels[i] = new Rgba8((byte)(i * 85), 255, 0, 255);
        n = Chain(2, 2, true, 16, lw, lh, off, out _);
        fixed (byte* px = MemoryMarshal.AsBytes(texels)) BuildMips(px, n, lw, lh, off);
        check.Expect(texels[4] == new Rgba8(128, 255, 0, 255), $"box mip: {texels[4]}");
        // #499: a transparent black texel must not pull the level's colour toward black -- the alpha-weighted
        // mean keeps the covered colour, and only the alpha averages down.
        for (int i = 0; i < 4; i++) texels[i] = new Rgba8(200, 100, 0, 255);
        texels[3] = default;
        fixed (byte* px = MemoryMarshal.AsBytes(texels)) BuildMips(px, n, lw, lh, off);
        check.Expect(texels[4] == new Rgba8(200, 100, 0, 191), $"alpha-weighted mip: {texels[4]}");
        log.Info(check.Ok ? "TexScan.SelfCheck: passed" : "TexScan.SelfCheck: FAILED");
        return check.Ok;
    }
}
