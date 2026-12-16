using System;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// Alloy's own 2D upload: sampler, mip-level, format-table, and cell-bounds decisions delegated to
/// Verus-verified Rust (<c>cx_core::alloy::tex_owned::load_decode</c>).
/// </summary>
internal static unsafe partial class OwnedTextures
{
    /// <summary>Alloy's upload stands in for the engine's right now.</summary>
    internal static bool OwnsUploads => Armed && RustHost.P19TexIsSingle() && _origCreate != null && FramePump.Available;

    /// <summary>The sampler state the engine gives one texture; <see cref="Aniso"/> = the player's level.</summary>
    private readonly record struct Sampler(int Min, int Mag, int WrapS, int WrapT, int WrapR, bool Aniso);

    /// <summary><c>GLRender::SetTextureParameters</c> @0x4ca180 via Verus-verified Rust.</summary>
    private static Sampler EngineSampler(int clamp, bool linear, bool mip)
    {
        RustOwnedSamplerPod s = RustHost.P19TexEngineSampler(clamp, linear, mip);
        return new Sampler(s.Min, s.Mag, s.WrapS, s.WrapT, s.WrapR, s.Aniso != 0);
    }

    /// <summary>The levels a mipped texture gets down to 1x1 via Verus-verified Rust.</summary>
    private static int EngineLevels(int w, int h) => RustHost.P19TexEngineLevels(w, h);

    private enum Decline
    {
        None,
        Oversize,
        EngineToo,
        Refused,
    }

    private static uint UploadOwn(IntPtr tex, int cell, out uint err, out Decline why)
    {
        err = 0; why = Decline.Refused;
        var t = new CAurTexture(tex);
        byte* img = (byte*)t.GetImage();
        int w = t.GetWidth(), h = t.GetHeight(), bpp = t.GetBPP();
        if (w <= 0 || h <= 0) { why = Decline.EngineToo; return 0; }
        bool compressed = t.GetCompressedSize() > 0;
        int nx = Math.Max(t.GetNumX(), 1), ny = Math.Max(t.GetNumY(), 1);
        int lw = compressed ? w : w / nx, lh = compressed ? h : h / ny;
        int maxTex = MaxTexSize();
        if (lw > maxTex || lh > maxTex) { why = Decline.Oversize; return 0; }
        bool mip = (t.GetMipMap() & MipByte) != 0;
        Sampler s = EngineSampler(t.GetClamp(), t.GetFilter() != 0, mip);
        uint dst;
        DdsReader.Info dds = default;
        bool ddsFormat = img != null && DdsReader.Lookup(img, out dds) && !DdsReader.EngineUploads(dds.Format);
        if (ddsFormat)
            dst = UploadDdsFormat(img, dds, s, mip, bpp == 1);
        else if (img != null && compressed)
        {
            if (EngineFormat(t.GetCompressionFormat()) == 0) { why = Decline.EngineToo; return 0; }
            dst = UploadCompressed(t, w, h, s, mip, bpp == 1);
        }
        else
            dst = UploadRaw(t, img, cell, w, h, bpp, s, mip);
        if (ddsFormat && dst != 0)
        {
            RustHost.P19TexNoteDdsFmtResult(err == 0, out _, out long failed);
            if (err != 0 && failed <= BcnFailCap)
                _log?.Always($"OwnedTextures: {dds.Format} {dds.W}x{dds.H} REFUSED by the driver (0x{err:x}) -- the engine's same-sized upload stands and draws as garbage");
        }
        if (err == 0 && dst != 0) { why = Decline.None; return dst; }
        if (dst != 0) VkTextures.Forget(dst);
        return 0;
    }

    private static uint EngineFormat(int fi) => RustHost.P19TexDdsEngineFormat(fi);

    private const int MipByte = 0xff;   // not-an-offset: a byte mask

    private static bool RawBpp(int bpp) => RustHost.P19TexRawBppValid(bpp);

    private static uint UploadRaw(CAurTexture t, byte* img, int cell, int w, int h, int bpp, in Sampler s, bool mip)
    {
        RustUploadCellCheckOut chk = RustHost.P19TexValidateUploadRawCell(
            w, h, t.GetNumX(), t.GetNumY(), cell, bpp, MaxTexSize(), mip);
        if (chk.Ok == 0) return 0;
        uint n = VkTextures.NewName();
        MirrorRaw(n, img, w, chk.Cx, chk.Cy, chk.Cw, chk.Ch, bpp, s, mip);
        return VkTextures.Has(n) ? n : 0;
    }

    private static uint UploadEmpty(IntPtr tex)
    {
        var t = new CAurTexture(tex);
        int w = t.GetWidth(), h = t.GetHeight();
        int nx = Math.Max(t.GetNumX(), 1), ny = Math.Max(t.GetNumY(), 1);
        int cw = Math.Max(w / nx, 1), ch = Math.Max(h / ny, 1);
        if (RustHost.P19TexValidateSolidBytes(cw, ch, MaxTexSize()) <= 0) return 0;
        Sampler s = EngineSampler(t.GetClamp(), t.GetFilter() != 0, mip: false);
        uint n = VkTextures.NewName();
        MirrorSolid(n, cw, ch, 0, VkSampler(s));
        return VkTextures.Has(n) ? n : 0;
    }

    private static uint UploadCompressed(CAurTexture t, int w, int h, in Sampler s, bool mip, bool red)
    {
        uint fmt = EngineFormat(t.GetCompressionFormat());
        if (fmt == 0) return 0;
        int levels = mip ? EngineLevels(w, h) : 1;
        uint n = VkTextures.NewName();
        MirrorCompressed(n, t, fmt, w, h, levels, s, red);
        return VkTextures.Has(n) ? n : 0;
    }

    private static uint UploadDdsFormat(byte* chain, in DdsReader.Info i, in Sampler s, bool mip, bool red)
    {
        int levels = mip ? Math.Min(Math.Max(i.Levels, 1), EngineLevels(i.W, i.H)) : 1;
        uint n = VkTextures.NewName();
        MirrorDds(n, chain, i, levels, s, red);
        return VkTextures.Has(n) ? n : 0;
    }

    private static string DdsFormatNote(in RustOwnedStatsSnap s)
        => $", {s.DdsFmtUploads} DDS-format uploads ({s.DdsFmtFailed} REFUSED)";
}
