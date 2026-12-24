using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Alpha-weighted cutout mip chains backed by the Verus-verified Rust core (<c>cxrs</c>). Hole colour
/// comes from coarser levels, and binary alpha holds level 0's coverage share across mips.</summary>
internal static unsafe partial class MipChain
{
    [DllImport("cxrs")]
    private static extern int cxrs_mip_has_holes(byte* rgba, nuint rgbaLen);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_build_inplace(byte* chain, nuint chainLen, uint w, uint h, byte forceCoverage);

    [DllImport("cxrs")]
    private static extern int cxrs_mip_rewrite_bc3(byte* chain, nuint chainLen, uint w, uint h, uint levels, byte forceCoverage);

    /// <summary>The texel at column <paramref name="x"/>, row <paramref name="y"/> of a level <paramref name="w"/> wide.</summary>
    internal static int Cell(int w, int x, int y) => y * w + x;

    /// <summary>The mips of a chain buffer whose level 0 is already in it, rewritten alpha-weighted in place; false
    /// for a sheet with no holes, whose levels the caller fills its own way.</summary>
    internal static bool Chained(Span<byte> chain, int w, int h, bool forceCoverage = false)
    {
        if (w <= 0 || h <= 0) return false;
        fixed (byte* p = chain)
            return cxrs_mip_build_inplace(p, (nuint)chain.Length, (uint)w, (uint)h, forceCoverage ? (byte)1 : (byte)0) != 0;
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
}
