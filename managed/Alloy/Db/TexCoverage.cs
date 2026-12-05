using System;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Alloy.DdsReader;

namespace CX.Alloy.Db;

/// <summary>What a texture's alpha channel means for draw classification (opaque, alpha-tested cutout, or blended).
/// Answered once per texture at decode on <c>cx-tex</c> and propagated to dependent recipes.</summary>
internal enum TexCoverage : byte
{
    /// <summary>Not decided yet (still loading), or the decode could not answer. A caller keeps its own
    /// conservative guess and is told again at arrival.</summary>
    Unknown,
    /// <summary>Every texel is fully opaque: the draw may go in the opaque class and the early-Z prepass.</summary>
    Opaque,
    /// <summary>BINARY alpha -- every texel is in or out, nothing in between. An alpha-tested cutout: still
    /// depth-correct, still prepassable, no sorting needed.</summary>
    Cutout,
    /// <summary>Fractional alpha somewhere: the draw has to blend, and therefore to sort.</summary>
    Blended,
}

/// <summary>The coverage verdict derived from decoded pixels via the Verus-verified Rust core (<c>cxrs</c>).
/// Zero heap allocation across raster and every BCn format.</summary>
internal static unsafe class TexCoverageOf
{
    /// <summary>Alpha &lt;= <see cref="CutoutAt"/> is out, &gt;= <see cref="OpaqueAt"/> is in, anything between
    /// is fractional (tolerance absorbs BCn alpha-ramp quantization).</summary>
    internal const int CutoutAt = 2, OpaqueAt = 253;

    /// <summary>A texture is <see cref="TexCoverage.Blended"/> only once more than <c>1 / SoftDenom</c> (0.5%) of its
    /// texels carry fractional alpha, so a BC3 binary cutout with a few ramp-artifact texels stays a cutout.</summary>
    internal const int SoftDenom = 200;

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern byte cxrs_tex_cov_raster(byte* px, nuint pxLen, uint w, uint h, uint stride);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern byte cxrs_tex_cov_bcn(byte* blocks, nuint blocksLen, uint w, uint h, byte fmt);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_tex_cov_stats_raster(byte* px, nuint pxLen, uint w, uint h, uint stride);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_tex_cov_stats_bcn(byte* blocks, nuint blocksLen, uint w, uint h, byte fmt);

    /// <summary>Does <paramref name="soft"/> fractional texels out of <paramref name="total"/> cross the soft-alpha floor?</summary>
    internal static bool IsSoft(long soft, long total) => soft > total / SoftDenom;

    /// <summary>The verdict for an RGBA8 image, read off the alpha channel at <paramref name="stride"/>-byte
    /// intervals. <paramref name="stride"/> 1 or 3 means there is no alpha channel at all.</summary>
    internal static TexCoverage OfRaster(ReadOnlySpan<byte> px, int w, int h, int stride)
    {
        if (stride < 4) return TexCoverage.Opaque;
        if (w <= 0 || h <= 0) return TexCoverage.Unknown;
        fixed (byte* p = px)
            return (TexCoverage)cxrs_tex_cov_raster(p, (nuint)px.Length, (uint)w, (uint)h, (uint)stride);
    }

    /// <summary>The verdict for a BCn level 0. Streaming in Rust for every format (zero scratch allocation).</summary>
    internal static TexCoverage OfBcn(ReadOnlySpan<byte> blocks, int w, int h, Fmt f, ref byte[] scratch)
    {
        _ = scratch;
        uint uw = w > 0 ? (uint)w : 0u;
        uint uh = h > 0 ? (uint)h : 0u;
        fixed (byte* p = blocks)
            return (TexCoverage)cxrs_tex_cov_bcn(p, (nuint)blocks.Length, uw, uh, (byte)f);
    }

    private static TexCoverage UnpackStats(uint packed, out byte holes, out byte graded)
    {
        holes = (byte)((packed >> 8) & 0xFFu);
        graded = (byte)((packed >> 16) & 0xFFu);
        return (TexCoverage)(packed & 0xFFu);
    }

    /// <summary>Verdict plus quantized hole and graded fractions for an RGBA8 image.</summary>
    internal static TexCoverage OfRasterStats(ReadOnlySpan<byte> px, int w, int h, int stride, out byte holes, out byte graded)
    {
        holes = 0; graded = 0;
        if (stride < 4) return TexCoverage.Opaque;
        if (w <= 0 || h <= 0) return TexCoverage.Unknown;
        fixed (byte* p = px)
            return UnpackStats(cxrs_tex_cov_stats_raster(p, (nuint)px.Length, (uint)w, (uint)h, (uint)stride), out holes, out graded);
    }

    /// <summary>Verdict plus hole and graded fractions in <c>[0, 1]</c> for an RGBA8 image.</summary>
    internal static TexCoverage OfRasterStats(ReadOnlySpan<byte> px, int w, int h, int stride, out float holes, out float graded)
    {
        var cov = OfRasterStats(px, w, h, stride, out byte h8, out byte g8);
        holes = h8 * (1f / 255f);
        graded = g8 * (1f / 255f);
        return cov;
    }

    /// <summary>Verdict plus quantized hole and graded fractions for a BCn level 0.</summary>
    internal static TexCoverage OfBcnStats(ReadOnlySpan<byte> blocks, int w, int h, Fmt f, ref byte[] scratch, out byte holes, out byte graded)
    {
        _ = scratch;
        uint uw = w > 0 ? (uint)w : 0u;
        uint uh = h > 0 ? (uint)h : 0u;
        fixed (byte* p = blocks)
            return UnpackStats(cxrs_tex_cov_stats_bcn(p, (nuint)blocks.Length, uw, uh, (byte)f), out holes, out graded);
    }

    /// <summary>Verdict plus hole and graded fractions in <c>[0, 1]</c> for a BCn level 0.</summary>
    internal static TexCoverage OfBcnStats(ReadOnlySpan<byte> blocks, int w, int h, Fmt f, ref byte[] scratch, out float holes, out float graded)
    {
        var cov = OfBcnStats(blocks, w, h, f, ref scratch, out byte h8, out byte g8);
        holes = h8 * (1f / 255f);
        graded = g8 * (1f / 255f);
        return cov;
    }

    /// <summary>The <c>texcov:</c> note's text naming the decode route and its cutout impact.</summary>
    internal static string Why(string route, TexCoverage cov) => cov switch
    {
        TexCoverage.Opaque => $"{route} -> Opaque: the cutout test is off for it, so nothing is discarded",
        TexCoverage.Unknown => $"{route} -> Unknown: the decode could not answer, so it keeps the 0.2 cutout",
        _ => $"{route} -> {cov}",
    };

    /// <summary>Off-device: the two tolerances, each format's verdict and the three raster shapes.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"TexCoverage.SelfCheck: {what}");
        }
        static byte[] Rgba(params byte[] alphas)
        {
            var b = new byte[alphas.Length * 4];
            for (int i = 0; i < alphas.Length; i++) b[i * 4 + 3] = alphas[i];
            return b;
        }
        Expect(OfRaster(Rgba(255, 255, 255, 255), 2, 2, 4) == TexCoverage.Opaque, "all-255 alpha is not Opaque");
        Expect(OfRaster(Rgba(255, 0, 255, 0), 2, 2, 4) == TexCoverage.Cutout, "0/255 alpha is not Cutout");
        Expect(OfRaster(Rgba(255, 128, 255, 255), 2, 2, 4) == TexCoverage.Blended, "a 128 texel is not Blended");
        Expect(OfRaster(Rgba(255, 254, 253, 2), 2, 2, 4) == TexCoverage.Cutout,
            $"the tolerance is wrong: >= {OpaqueAt} must read as in and <= {CutoutAt} as out");
        Expect(OfRaster(Rgba(255, 252, 255, 255), 2, 2, 4) == TexCoverage.Blended,
            $"alpha {OpaqueAt - 1} must be fractional");
        Expect(OfRaster(Rgba(3, 3, 3, 3), 2, 2, 4) == TexCoverage.Blended,
            $"alpha {CutoutAt + 1} must be fractional");
        var noisyA = new byte[32 * 32];
        noisyA.AsSpan(512).Fill(255);
        noisyA[0] = 128;
        Expect(OfRaster(Rgba(noisyA), 32, 32, 4) == TexCoverage.Cutout,
            "a binary cutout with a single fractional texel (below 1/SoftDenom) stays Cutout");
        noisyA.AsSpan(0, 10).Fill(128);
        Expect(OfRaster(Rgba(noisyA), 32, 32, 4) == TexCoverage.Blended,
            "a sheet above the fractional-texel floor becomes Blended");
        Expect(OfRaster(new byte[4], 2, 2, 1) == TexCoverage.Opaque, "a one-byte raster has no alpha to read");
        Expect(OfRaster(new byte[12], 2, 2, 3) == TexCoverage.Opaque, "a three-byte raster has no alpha to read");
        Expect(OfRaster(Rgba(255), 4, 4, 4) == TexCoverage.Unknown, "a short raster was not refused");

        var scratch = Array.Empty<byte>();
        // A 4x4 BC1 block in punchthrough mode (c0 <= c1) whose indices all name slot 3 -- the one case the
        // format calls transparent, and the one the sampler never returns, because Alloy uploads BC1 as RGB.
        var bc1 = new byte[8];
        bc1[0] = 0x00; bc1[1] = 0x00; bc1[2] = 0xFF; bc1[3] = 0xFF;   // c0 = 0x0000 <= c1 = 0xffff
        bc1[4] = bc1[5] = bc1[6] = bc1[7] = 0xFF;                      // every index = 3
        Expect(OfBcn(bc1, 4, 4, Fmt.Bc1, ref scratch) == TexCoverage.Opaque,
            "a fully punchthrough BC1 block is not Opaque -- which is the measured sampler behaviour");
        Expect(OfBcn(new byte[8], 4, 4, Fmt.Bc4, ref scratch) == TexCoverage.Opaque, "BC4 has no alpha");
        Expect(OfBcn(new byte[16], 4, 4, Fmt.Bc5, ref scratch) == TexCoverage.Opaque, "BC5 has no alpha");
        // A BC2 block: the first eight bytes are 4-bit alpha per texel. All 0xf = opaque; 0x0/0xf = cutout;
        // an 0x8 nibble is fractional.
        var bc2 = new byte[16];
        for (int i = 0; i < 8; i++) bc2[i] = 0xFF;
        Expect(OfBcn(bc2, 4, 4, Fmt.Bc2, ref scratch) == TexCoverage.Opaque, "an all-0xf BC2 alpha block is not Opaque");
        bc2[0] = 0x0F;
        Expect(OfBcn(bc2, 4, 4, Fmt.Bc2, ref scratch) == TexCoverage.Cutout, "a 0x0 BC2 nibble is not Cutout");
        bc2[0] = 0x8F;
        Expect(OfBcn(bc2, 4, 4, Fmt.Bc2, ref scratch) == TexCoverage.Blended, "a 0x8 BC2 nibble is not Blended");
        // A BC3 block: a0/a1 then 3-bit indices. a0 = a1 = 255 is opaque whatever the indices say.
        var bc3 = new byte[16];
        bc3[0] = 255; bc3[1] = 255;
        Expect(OfBcn(bc3, 4, 4, Fmt.Bc3, ref scratch) == TexCoverage.Opaque,
            "a BC3 block with both alpha endpoints at 255 is not Opaque");
        bc3[0] = 255; bc3[1] = 0;
        byte[] idx1 = { 0x49, 0x92, 0x24, 0x49, 0x92, 0x24 };   // not-an-offset: packed 3-bit index fields
        idx1.CopyTo(bc3, 2);
        Expect(OfBcn(bc3, 4, 4, Fmt.Bc3, ref scratch) == TexCoverage.Cutout,
            "a BC3 block of 255/0 endpoints read at index 1 is not Cutout");
        byte[] idx2 = { 0x92, 0x24, 0x49, 0x92, 0x24, 0x49 };   // not-an-offset: packed 3-bit index fields
        idx2.CopyTo(bc3, 2);
        var noDecode = Array.Empty<byte>();
        Expect(OfBcn(bc3, 4, 4, Fmt.Bc3, ref noDecode) == TexCoverage.Blended,
            "a BC3 ramp texel between the endpoints is not Blended");
        Expect(noDecode.Length == 0, "the BC3 verdict took a decode buffer -- its alpha blocks say it alone");
        Expect(OfBcn(new byte[4], 4, 4, Fmt.Bc3, ref scratch) == TexCoverage.Unknown, "a short BC3 block was not refused");
        Expect(OfBcn(new byte[16], 4, 4, Fmt.None, ref scratch) == TexCoverage.Unknown, "an unknown format answered");

        const string route = "DDS Bc1, 3 channel(s)";
        Expect(Why(route, TexCoverage.Opaque).StartsWith(route, StringComparison.Ordinal)
               && Why(route, TexCoverage.Opaque).Contains("the cutout test is off", StringComparison.Ordinal),
            "the Opaque note does not name its route and say the test is off");
        Expect(Why(route, TexCoverage.Unknown).Contains("keeps the 0.2 cutout", StringComparison.Ordinal),
            "the Unknown note does not say the part keeps the cutout");
        Expect(Why(route, TexCoverage.Cutout).Contains("Cutout", StringComparison.Ordinal)
               && !Why(route, TexCoverage.Cutout).Contains("cutout test is off", StringComparison.Ordinal),
            "a Cutout verdict must not claim the test is off -- its alpha IS tested");

        Expect(OfRasterStats(Rgba(255, 255, 255, 255), 2, 2, 4, out float rH, out float rG) == TexCoverage.Opaque
               && rH == 0f && rG == 0f, "Opaque raster stats mismatch");
        Expect(OfRasterStats(Rgba(255, 0, 255, 0), 2, 2, 4, out rH, out rG) == TexCoverage.Cutout
               && Math.Abs(rH - 128f / 255f) < 1e-5f && rG == 0f, "Cutout raster stats mismatch");
        Expect(OfRasterStats(Rgba(255, 51, 52, 244), 2, 2, 4, out rH, out rG) == TexCoverage.Blended
               && Math.Abs(rH - 64f / 255f) < 1e-5f && Math.Abs(rG - 128f / 255f) < 1e-5f,
            "Blended raster stats mismatch");
        Expect(OfBcnStats(bc1, 4, 4, Fmt.Bc1, ref scratch, out float bH, out float bG) == TexCoverage.Opaque
               && bH == 0f && bG == 0f, "BC1 stats mismatch");
        idx1.CopyTo(bc3, 2);
        Expect(OfBcnStats(bc3, 4, 4, Fmt.Bc3, ref scratch, out bH, out bG) == TexCoverage.Cutout
               && bH == 1f && bG == 0f, "BC3 cutout stats mismatch");
        idx2.CopyTo(bc3, 2);
        Expect(OfBcnStats(bc3, 4, 4, Fmt.Bc3, ref scratch, out bH, out bG) == TexCoverage.Blended
               && bH == 0f && bG == 1f, "BC3 graded stats mismatch");

        log.Info(ok ? "TexCoverage.SelfCheck: passed" : "TexCoverage.SelfCheck: FAILED");
        return ok;
    }
}
