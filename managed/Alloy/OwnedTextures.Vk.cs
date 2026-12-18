using System;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Each upload site's bytes into <see cref="VkTextures"/> (thin Vulkan API glue; residency and
/// size/bounds validation live in Rust).</summary>
internal static unsafe partial class OwnedTextures
{
    private static SamplerDesc VkSampler(in Sampler s) => VkTextures.Sampler(s.Min, s.Mag, s.WrapS, s.WrapT, s.Aniso ? Db.TexRegistry.Aniso : 1f);

    private static void MirrorRaw(uint dst, byte* img, int w, int cx, int cy, int cw, int ch, int bpp, in Sampler s, bool mip)
    {
        if (VkTextures.Device(_log) is not VkBackend vk) return;
        bool grey = bpp == 1;
        int levels = mip ? EngineLevels(cw, ch) : 1;
        byte[] px = VkTextures.Pack(img, w, cx, cy, cw, ch, bpp, nibbles: bpp == 2, out Format f);
        if (px.Length == 0) return;
        ImageId id = VkTextures.Create(vk, dst, f, cw, ch, levels, grey, VkSampler(s), $"owned {dst}");
        if (id.IsNull && !VkTextures.Has(dst)) return;
        if (f == Format.Rgba8 && !id.IsNull && MirrorRasterChain(vk, dst, id, px, cw, ch, levels)) return;
        if (!VkTextures.Upload(vk, dst, 0, px)) { VkTextures.Forget(dst); return; }
        if (levels > 1) VkTextures.GenerateMips(vk, dst);
    }

    private static void MirrorCompressed(uint dst, CAurTexture t, uint glFmt, int w, int h, int levels, in Sampler s, bool red)
    {
        if (VkTextures.Device(_log) is not VkBackend vk) return;
        Format f = VkTextures.Compressed(glFmt);
        if (f == Format.Unknown) { VkTextures.Refuse($"owned {dst}: GL format 0x{glFmt:x}"); return; }
        ImageId id = VkTextures.Create(vk, dst, f, w, h, levels, red, VkSampler(s), $"owned {dst}");
        if (id.IsNull && !VkTextures.Has(dst)) return;
        if (f == Format.Bc3 && levels > 1 && !id.IsNull && StoredCuts(t, w, h))
        {
            var chain = new NativeBuffer<byte>();
            try
            {
                if (StoredChain(t, w, h, levels, ref chain)) { MirrorStoredChain(vk, dst, id, chain.Span, w, h, levels); return; }
            }
            finally { chain.Free(); }
        }
        for (int l = 0; l < levels; l++)
        {
            byte* level = t.CompressedLevel(l, out _, out _, out int size);
            if (level == null || size <= 0 || !VkTextures.Upload(vk, dst, l, new ReadOnlySpan<byte>(level, size)))
            {
                VkTextures.Forget(dst);
                return;
            }
        }
    }

    private static void MirrorDds(uint dst, byte* chain, in DdsReader.Info i, int levels, in Sampler s, bool red)
    {
        if (VkTextures.Device(_log) is not VkBackend vk) return;
        if (chain == null || i.ChainBytes <= 0 || i.ChainBytes > int.MaxValue) return;
        Format f = VkTextures.Compressed(DdsReader.GlFormat(i.Format));
        if (f == Format.Unknown) { VkTextures.Refuse($"owned {dst}: DDS {i.Format}"); return; }
        ImageId id = VkTextures.Create(vk, dst, f, i.W, i.H, levels, red, VkSampler(s), $"owned {dst}");
        if (id.IsNull && !VkTextures.Has(dst)) return;
        var all = new ReadOnlySpan<byte>(chain, (int)i.ChainBytes);
        long off = 0;
        for (int l = 0, w = i.W, h = i.H; l < levels; l++, w = Math.Max(1, w >> 1), h = Math.Max(1, h >> 1))
        {
            long sz = RustHost.P19TexDdsLevelSize(w, h, i.Channels);
            if (sz <= 0 || off > all.Length - sz || !VkTextures.Upload(vk, dst, l, all.Slice((int)off, (int)sz)))
            {
                VkTextures.Forget(dst);
                return;
            }
            off += sz;
        }
    }

    private static void MirrorSolid(uint dst, int w, int h, uint rgba, in SamplerDesc s)
    {
        if (VkTextures.Device(_log) is VkBackend vk) MirrorSolid(vk, dst, w, h, rgba, in s);
    }

    internal static void MirrorSolid(VkBackend vk, uint dst, int w, int h, uint rgba, in SamplerDesc s)
    {
        int bytes = RustHost.P19TexValidateSolidBytes(w, h, MaxTexSize());
        if (bytes <= 0) return;
        ImageId id = VkTextures.Create(vk, dst, Format.Rgba8, w, h, 1, false, s, $"owned {dst}");
        if (id.IsNull && !VkTextures.Has(dst)) return;
        byte[] px = new byte[bytes];
        if (rgba != 0) for (int k = 0; k < px.Length; k += 4) { px[k] = (byte)rgba; px[k + 1] = (byte)(rgba >> 8); px[k + 2] = (byte)(rgba >> 16); px[k + 3] = (byte)(rgba >> 24); }
        if (!VkTextures.Upload(vk, dst, 0, px)) VkTextures.Forget(dst);
    }

    private static SamplerDesc NearestSampler => new(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Repeat);

    private static void MirrorTranscode(uint src, uint dst, bool bc3, int levels, int[] lw, int[] lh, long[] off, byte[] blocks)
    {
        if (VkTextures.Device(_log) is not VkBackend vk || VkTextures.SamplerOf(src) is not SamplerDesc s) return;
        ImageId id = VkTextures.Create(vk, dst, bc3 ? Format.Bc3 : Format.Bc1, lw[0], lh[0], levels, false, s, $"owned {dst}");
        if (id.IsNull && !VkTextures.Has(dst)) return;
        for (int l = 0; l < levels; l++)
        {
            long sz = RustHost.P19TexDdsLevelSize(lw[l], lh[l], bc3 ? 4 : 3);
            if (sz <= 0 || off[l] < 0 || off[l] > blocks.Length - sz
                || !VkTextures.Upload(vk, dst, l, blocks.AsSpan((int)off[l], (int)sz)))
            {
                VkTextures.Forget(dst);
                return;
            }
        }
        if (RustHost.P19TexIsEngineHeld(src)) VkTextures.Clone(dst, src, in s);
    }
}
