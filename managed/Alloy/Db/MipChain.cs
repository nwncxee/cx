using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Alpha-weighted cutout mip chains backed by the Verus-verified Rust core (<c>cxrs</c>). Hole colour
/// comes from coarser levels, and binary alpha holds level 0's coverage share across mips.</summary>
internal static unsafe class MipChain
{
    /// <summary>The engine's 0.2 discard as a byte: a texel at or under it is a hole.</summary>
    private const int Hole = 51;
    private const int Bpp = 4;

    [DllImport("cxrs")]
    private static extern int cxrs_mip_has_holes(byte* rgba, nuint rgbaLen);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_build_copy(byte* rgba, nuint rgbaLen, uint w, uint h, byte* chain, nuint chainLen, byte forceCoverage);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_build_inplace(byte* chain, nuint chainLen, uint w, uint h, byte forceCoverage);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_box_chain(byte* level0, nuint len, int w, int h, int channels, byte* dst, nuint dstLen);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_rewrite_bc3(byte* chain, nuint chainLen, uint w, uint h, uint levels, byte forceCoverage);

    /// <summary>The texel at column <paramref name="x"/>, row <paramref name="y"/> of a level <paramref name="w"/> wide.</summary>
    internal static int Cell(int w, int x, int y) => y * w + x;

    /// <summary>The whole RGBA8 chain of a sheet with holes; null for one with none.</summary>
    internal static byte[]? Raster(ReadOnlySpan<byte> rgba, int w, int h, bool forceCoverage = false)
    {
        if (w <= 0 || h <= 0 || !HasHoles(rgba)) return null;
        long need = TexScan.ChainBytes(w, h, true);
        if (need <= 0) return null;
        var chain = new byte[need];
        fixed (byte* src = rgba, dst = chain)
            if (cxrs_mip_build_copy(src, (nuint)rgba.Length, (uint)w, (uint)h, dst, (nuint)chain.Length, forceCoverage ? (byte)1 : (byte)0) == 0)
                return null;
        return chain;
    }

    /// <summary>The mips of a chain buffer whose level 0 is already in it, rewritten alpha-weighted in place; false
    /// for a sheet with no holes, whose levels the caller fills its own way.</summary>
    internal static bool Chained(Span<byte> chain, int w, int h, bool forceCoverage = false)
    {
        if (w <= 0 || h <= 0) return false;
        fixed (byte* p = chain)
            return cxrs_mip_build_inplace(p, (nuint)chain.Length, (uint)w, (uint)h, forceCoverage ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>The whole chain of a picture of one or four channels, each texel the mean of the four above it; null for one that
    /// is not that.</summary>
    internal static byte[]? Box(ReadOnlySpan<byte> level0, int w, int h, int channels)
    {
        if (w <= 0 || h <= 0 || channels <= 0) return null;
        long total = 0;
        for (int l = 0; l < TexRegistry.Levels(w, h); l++) total += (long)Math.Max(1, w >> l) * Math.Max(1, h >> l) * channels;
        var chain = new byte[total];
        fixed (byte* p = level0, d = chain)
            return cxrs_mip_box_chain(p, (nuint)level0.Length, w, h, channels, d, (nuint)chain.Length) != 0 ? chain : null;
    }

    /// <summary>A stored BC3 chain with holes, its mips rewritten in place and its level 0 blocks kept; false when it
    /// stays as stored: no mips, no holes, or another format. Non-punchthrough soft-alpha chains rewrite only RGB,
    /// leaving stored BC3 alpha blocks untouched.</summary>
    internal static bool Dds(Span<byte> chain, int w, int h, int levels, DdsReader.Fmt f, bool forceCoverage = false)
    {
        if (levels < 2 || f != DdsReader.Fmt.Bc3 || w <= 0 || h <= 0) return false;
        fixed (byte* p = chain)
            return cxrs_mip_rewrite_bc3(p, (nuint)chain.Length, (uint)w, (uint)h, (uint)levels, forceCoverage ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>Does any texel fall at or under the cut? What makes a chain worth rebuilding.</summary>
    internal static bool HasHoles(ReadOnlySpan<byte> rgba)
    {
        fixed (byte* p = rgba)
            return cxrs_mip_has_holes(p, (nuint)rgba.Length) != 0;
    }

    /// <summary>Off-device: a sheet with no holes keeps the device's chain and a level 0 leaf keeps its texels. Oracle: hand-painted texels.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MipChain.SelfCheck");
        var stone = new byte[8 * 8 * Bpp];
        MemoryMarshal.Cast<byte, Rgba8>(stone.AsSpan()).Fill(new Rgba8(90, 90, 90, 255));
        check.Expect(Raster(stone, 8, 8) == null, "an opaque sheet was rebuilt");
        var edge = new byte[8 * 8 * Bpp];
        MemoryMarshal.Cast<byte, Rgba8>(edge.AsSpan()).Fill(new Rgba8(90, 90, 90, Hole + 1));
        check.Expect(Raster(edge, 8, 8) == null, "a sheet with every texel just past the cut was rebuilt");
        var leaf = new byte[8 * 8 * Bpp];
        Span<Rgba8> t = MemoryMarshal.Cast<byte, Rgba8>(leaf.AsSpan());
        t.Fill(new Rgba8(200, 200, 200, 0));
        t[0] = new Rgba8(10, 20, 30, 255);
        byte[]? chain = Raster(leaf, 8, 8);
        check.Expect(chain != null && chain[0] == 10 && chain[1] == 20 && chain[2] == 30 && chain[3] == 255, "level 0's leaf texel changed");
        check.Expect(chain != null && chain.Length == (64 + 16 + 4 + 1) * Bpp, $"8x8 chain is {chain?.Length} bytes");
        check.Expect(!Dds(stackalloc byte[16], 4, 4, 1, DdsReader.Fmt.Bc3), "a one-level file was rebuilt");
        check.Expect(!Dds(stackalloc byte[16], 4, 4, 3, DdsReader.Fmt.Bc7), "a BC7 file was rebuilt");
        check.Expect(!Dds(stackalloc byte[16], 4, 4, 3, DdsReader.Fmt.Bc1), "a BC1 file was rebuilt");
        // the chain a decoded cell is encoded from: level 0 kept, the level under it the leaf's own colour
        var buf = new byte[TexScan.ChainBytes(8, 8, true)];
        leaf.CopyTo(buf.AsSpan());
        check.Expect(Chained(buf, 8, 8), "a chain buffer whose sheet has holes was left alone");
        Span<Rgba8> made = MemoryMarshal.Cast<byte, Rgba8>(buf.AsSpan());
        check.Expect(made[0].R == 10 && made[0].G == 20 && made[0].B == 30, "level 0's leaf texel changed in place");
        Rgba8 under = made[Cell(8, 0, 8)];   // one row past the 8x8 level: the first texel of the level under it
        check.Expect(under.R == 10 && under.G == 20 && under.B == 30,
            $"the level under it reads {under.R},{under.G},{under.B}, not the leaf's colour alone");
        // The coverage rescale, which binary alpha alone takes. Oracle: the box mean of one 255 and three 0s is
        // alpha 64, of 255 and 150 is 101, and only the rescale moves a level off its mean.
        var soft = (byte[])leaf.Clone();
        MemoryMarshal.Cast<byte, Rgba8>(soft.AsSpan())[1] = new Rgba8(10, 20, 30, 150);
        byte[]? gradedChain = Raster(soft, 8, 8);
        int lvl1 = Cell(8, 0, 8);
        byte binA = chain == null ? (byte)0 : MemoryMarshal.Cast<byte, Rgba8>(chain.AsSpan())[lvl1].A;
        byte gradA = gradedChain == null ? (byte)0 : MemoryMarshal.Cast<byte, Rgba8>(gradedChain.AsSpan())[lvl1].A;
        check.Expect(binA != 64, $"binary alpha: the level under reads the box mean {binA}, so no coverage was held");
        check.Expect(gradA == 101, $"fractional alpha: the level under reads {gradA}, not the box mean 101 -- its opacity was rescaled");
        byte[]? punchChain = Raster(soft, 8, 8, forceCoverage: true);
        byte punchA = punchChain == null ? (byte)0 : MemoryMarshal.Cast<byte, Rgba8>(punchChain.AsSpan())[lvl1].A;
        check.Expect(punchA != 101, $"punchthrough soft alpha: the level under reads {punchA}, not rescaled off box mean 101");
        stone.CopyTo(buf.AsSpan());
        check.Expect(!Chained(buf, 8, 8), "an opaque sheet's chain was rebuilt");
        check.Expect(!Chained(leaf, 8, 8), "a buffer holding level 0 alone was treated as a whole chain");
        // Worker box-filter mip chain: 4x4 RGBA8 checkerboard and non-square 4x2 R8.
        var cb = new byte[4 * 4 * Bpp];
        Span<Rgba8> cbp = MemoryMarshal.Cast<byte, Rgba8>(cb.AsSpan());
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 4; x++)
                cbp[Cell(4, x, y)] = ((x + y) & 1) == 0 ? new Rgba8(0, 40, 80, 255) : new Rgba8(200, 120, 40, 255);
        byte[]? boxRgba = Box(cb, 4, 4, 4);
        check.Expect(boxRgba is { Length: (16 + 4 + 1) * Bpp }, $"4x4 RGBA8 box chain is {boxRgba?.Length} bytes");
        if (boxRgba != null)
        {
            int l1 = 16 * Bpp, l2 = (16 + 4) * Bpp;
            check.Expect(boxRgba[0] == 0 && boxRgba[1] == 40 && boxRgba[2] == 80 && boxRgba[3] == 255, "box chain altered level 0");
            check.Expect(boxRgba[l1] == 100 && boxRgba[l1 + 1] == 80 && boxRgba[l1 + 2] == 60 && boxRgba[l1 + 3] == 255,
                $"4x4 RGBA8 box mip 1 read {boxRgba[l1]},{boxRgba[l1 + 1]},{boxRgba[l1 + 2]},{boxRgba[l1 + 3]}, expected 100,80,60,255");
            check.Expect(boxRgba[l2] == 100 && boxRgba[l2 + 1] == 80 && boxRgba[l2 + 2] == 60 && boxRgba[l2 + 3] == 255,
                $"4x4 RGBA8 box mip 2 read {boxRgba[l2]},{boxRgba[l2 + 1]},{boxRgba[l2 + 2]},{boxRgba[l2 + 3]}, expected 100,80,60,255");
        }
        byte[] grey4x2 = [10, 30, 50, 70, 90, 110, 130, 150];
        byte[]? boxGrey = Box(grey4x2, 4, 2, 1);
        check.Expect(boxGrey is { Length: 8 + 2 + 1 }, $"4x2 R8 box chain is {boxGrey?.Length} bytes");
        if (boxGrey != null)
            check.Expect(boxGrey[8] == 60 && boxGrey[9] == 100 && boxGrey[10] == 80,
                $"4x2 R8 box mips read {boxGrey[8]},{boxGrey[9]} -> {boxGrey[10]}, expected 60,100 -> 80");
        log.Info(check.Ok ? "MipChain.SelfCheck: passed" : "MipChain.SelfCheck: FAILED");
        return check.Ok;
    }
}
