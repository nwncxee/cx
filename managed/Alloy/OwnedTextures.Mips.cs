using System;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The chain a cut-out sheet goes up with: an alpha-weighted one, built here with Verus-verified
/// Rust bounds checks on level and chain sizes.</summary>
internal static unsafe partial class OwnedTextures
{
    internal static bool MirrorRasterChain(VkBackend vk, uint dst, ImageId id, ReadOnlySpan<byte> level0, int w, int h, int levels)
    {
        long bytes = TexScan.ChainBytes(w, h, true);
        long top = RustHost.P19TexValidateRasterChain(w, h, levels, level0.Length, bytes);
        if (top <= 0) return false;
        int topInt = (int)top;
        if (!MipChain.HasHoles(level0[..topInt])) return false;
        var chain = new NativeBuffer<byte>();
        try
        {
            if (!chain.Take((int)bytes)) return false;
            level0[..topInt].CopyTo(chain.Span);
            if (!MipChain.Chained(chain.Span, w, h)) return false;
            if (UploadChain(vk, dst, id, chain.Span, Format.Rgba8, w, h, levels))
                RustHost.P19TexBorrowIncCutoutChains();
            return true;
        }
        finally { chain.Free(); }
    }

    internal static bool MirrorStoredChain(VkBackend vk, uint dst, ImageId id, Span<byte> chain, int w, int h, int levels)
    {
        bool rebuilt = MipChain.Dds(chain, w, h, levels, DdsReader.Fmt.Bc3);
        if (!UploadChain(vk, dst, id, chain, Format.Bc3, w, h, levels)) return false;
        if (rebuilt) RustHost.P19TexBorrowIncCutoutChains();
        return true;
    }

    private static bool UploadChain(VkBackend vk, uint dst, ImageId id, ReadOnlySpan<byte> chain, Format f, int w, int h, int levels)
    {
        long at = 0;
        for (int l = 0, lw = w, lh = h; l < levels; l++, lw = Math.Max(1, lw >> 1), lh = Math.Max(1, lh >> 1))
        {
            long size = ChainLevel(f, lw, lh);
            if (size <= 0 || at > chain.Length - size || !vk.Upload(id, l, 0, chain.Slice((int)at, (int)size)))
            {
                VkTextures.Forget(dst);
                return false;
            }
            at += size;
        }
        return true;
    }

    private static long ChainLevel(Format f, int w, int h)
        => f == Format.Bc3 ? RustHost.P19TexDdsLevelSize(w, h, 4) : (long)w * h * 4;

    private static bool StoredCuts(CAurTexture t, int w, int h)
    {
        byte[] noDecode = Array.Empty<byte>();
        return TexCoverageOf.OfBcn(t.CompressedBytes(0, out _, out _), w, h, DdsReader.Fmt.Bc3, ref noDecode)
               is TexCoverage.Cutout or TexCoverage.Blended;
    }

    private static bool StoredChain(CAurTexture t, int w, int h, int levels, ref NativeBuffer<byte> buf)
    {
        long total = RustHost.P19TexDdsChainBytes(w, h, levels, 4);
        if (total <= 0 || total > int.MaxValue || !buf.Take((int)total)) return false;
        long at = 0;
        for (int l = 0, expW = w, expH = h; l < levels; l++, expW = Math.Max(1, expW >> 1), expH = Math.Max(1, expH >> 1))
        {
            ReadOnlySpan<byte> level = t.CompressedBytes(l, out int lw, out int lh);
            long expSz = RustHost.P19TexDdsLevelSize(expW, expH, 4);
            if (lw != expW || lh != expH || expSz <= 0 || level.Length != expSz || at + level.Length > total)
                return false;
            level.CopyTo(buf.Span.Slice((int)at, level.Length));
            at += level.Length;
        }
        return true;
    }
}
