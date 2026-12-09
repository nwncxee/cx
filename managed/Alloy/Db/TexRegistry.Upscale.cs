using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Services.Plugins.Host;

namespace CX.Alloy.Db;

/// <summary>
/// The cx.texture upscale seam (<see cref="TextureHost"/>): a model's colour texture a plugin offers to rebuild, swapped for
/// the disk cache's rebuild at once or upgraded in the background by the plugin's pixels, then the full chain re-encoded
/// in the texture's own BC format (cutout mips kept as <see cref="MipChain.Dds"/> keeps them). Only what
/// <see cref="Job.Cuts"/> marks (a model's diffuse slot) is offered; nothing happens unless a plugin hooks both points.
/// </summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>Bumped whenever CX's side of a rebuild (the key, the file, the encode) changes, so no older cache file is read.</summary>
    private const ulong UpscaleVersion = 5;
    /// <summary>Bytes ahead of the chain in a cache file: width, height and levels.</summary>
    private const int UpscaleHeader = 12;

    /// <summary>The plugin's settings changed: every upscaled texture is read again on the next game tick. A plugin asks
    /// from any thread, so the flag carries it over.</summary>
    private sealed class UpscaleReloadState { public volatile bool Wanted; }
    private static readonly UpscaleReloadState _upReload = new();

    /// <summary>cx.texture's <c>reload</c>: any thread.</summary>
    internal static void UpscaleChanged() => _upReload.Wanted = true;

    /// <summary>The reload <see cref="UpscaleChanged"/> asked for, on the game thread. The cache answers the upscaled
    /// images at once and the originals read as fast as ever, so the switch shows within a few frames.</summary>
    private static void ApplyUpscaleReload()
    {
        if (!_upReload.Wanted) return;
        _upReload.Wanted = false;
        lock (_lock)
        {
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
            {
                if (_resref[i] == null || cxrs_tex_slot_detached(_tbl, i) != 0 || (!_cuts[i] && _kind[i] != TexKind.Plt)
                    || _state[i] == TexState.Free) continue;
                ReloadLocked(i);
            }
        }
    }

    /// <summary>cx.texture's flags for job <paramref name="j"/>.</summary>
    private static uint UpFlags(Job j)
        => (j.Clamp ? 0 : TextureHost.FlagWrap) | (j.Cov == TexCoverage.Cutout ? TextureHost.FlagCutout : 0)
           | (j.EnvMap ? TextureHost.FlagEnvMap : 0) | (j.Loc.ResType == TgaResType ? TextureHost.FlagTga : 0);

    /// <summary>A plain model colour texture, one cell, read whole: what the upscale offer may cover.</summary>
    private static bool UpscaleShape(Job j)
        => TextureHost.Upscales && j.Cuts && !j.DataTexture && !j.Tail && !j.Upgrade && j.GridX * j.GridY <= 1 && !j.Cycle
           && !ScreenTexture(j.Resref);

    /// <summary>The variant a plugin wants job <paramref name="j"/> upscaled under, asked once per job; 0 for none.</summary>
    private static ulong UpscaleOffer(Job j, int kind)
    {
        if (!j.UpAsked)
        {
            j.UpAsked = true;
            j.UpVariant = TextureHost.Offer(j.Resref, kind, j.W, j.H, UpFlags(j));
        }
        return j.UpVariant;
    }

    /// <summary>Does the upscale offer cover job <paramref name="j"/>, a <paramref name="f"/> DDS?</summary>
    private static bool UpscaleWanted(Job j, DdsReader.Fmt f)
        => UpscaleShape(j) && f is DdsReader.Fmt.Bc1 or DdsReader.Fmt.Bc2 or DdsReader.Fmt.Bc3 or DdsReader.Fmt.Bc7
           && UpscaleOffer(j, TextureHost.KindRgba8) != 0;

    /// <summary>The cache key of an upscale, before its variant: the original level 0's bytes and every term CX reads.</summary>
    private static ulong UpscaleKey(ReadOnlySpan<byte> level0, Job j, DdsReader.Fmt f)
    {
        ulong h = 14695981039346656037UL;
        foreach (byte b in level0) h = (h ^ b) * 1099511628211UL;
        foreach (ulong t in (ReadOnlySpan<ulong>)[UpscaleVersion, (ulong)f, (ulong)j.W, (ulong)j.H, j.Clamp ? 1UL : 0,
                                                  j.Cov == TexCoverage.Cutout ? 1UL : 0, j.EnvMap ? 1UL : 0])
            h = (h ^ t) * 1099511628211UL;
        return h;
    }

    /// <summary>The cache key with the plugin's variant folded in, so one setting's rebuild never answers for another's.</summary>
    private static ulong UpscaleKeyOf(ulong key, ulong variant) => (key ^ variant) * 1099511628211UL;

    private static string UpscalePath(string resref, ulong key)
        => System.IO.Path.Combine(UserFolders.Cache, "textures", $"{resref.ToLowerInvariant()}-{key:x16}.up");

    /// <summary>Job <paramref name="j"/>'s chain (<paramref name="stored"/>, format <paramref name="f"/>) swapped for its
    /// upscaled one when the disk cache holds it; true when it did. A miss is <see cref="QueueUpgrade"/>'s to build.</summary>
    private static bool UpscaleDds(Job j, DdsReader.Fmt f, ReadOnlySpan<byte> stored)
    {
        if (!UpscaleWanted(j, f)) return false;
        ulong key = UpscaleKey(stored[..DdsReader.LevelSize(j.W, j.H, j.Channels)], j, f);
        if (!UpscaleCached(j, key, out int w2, out int h2, out int levels, out NativeBuffer<byte> chain)) return false;
        DdsReader.FreePrepared(j.Data);
        j.Data = chain.Pointer; j.Native = true;
        j.W = w2; j.H = h2; j.Levels = levels; j.Bytes = chain.Length;
        if (UpscaleOut(f) != f) BcChain(j, UpscaleOut(f));
        return true;
    }

    /// <summary>The format a rebuild of a <paramref name="f"/> texture is encoded in: BC1 stays BC1, and BC2, BC3 and BC7,
    /// which carry alpha, become BC3 -- the encoder's alpha format.</summary>
    private static DdsReader.Fmt UpscaleOut(DdsReader.Fmt f) => f == DdsReader.Fmt.Bc1 ? DdsReader.Fmt.Bc1 : DdsReader.Fmt.Bc3;

    /// <summary><paramref name="key"/> with a source kind folded in.</summary>
    private static ulong UpscaleKindOf(ulong key, ulong kind) => (key ^ kind) * 1099511628211UL;

    /// <summary>The disk cache's rebuild of job <paramref name="j"/> under <paramref name="key"/> and the offer's variant: its
    /// size, levels and chain, copied into a native buffer the job takes. False when the cache holds none that fits.</summary>
    private static bool UpscaleCached(Job j, ulong key, out int w2, out int h2, out int levels, out NativeBuffer<byte> chain)
    {
        chain = default;
        w2 = h2 = levels = 0;
        if (CacheFile.Read(UpscalePath(j.Resref, UpscaleKeyOf(key, j.UpVariant))) is not { Length: > UpscaleHeader } blob) return false;
        w2 = BitConverter.ToInt32(blob, 0); h2 = BitConverter.ToInt32(blob, 4); levels = BitConverter.ToInt32(blob, 8);
        if (!TextureHost.UpscaleFits(j.W, j.H, w2, h2) || levels != Levels(w2, h2)) return false;
        chain = new NativeBuffer<byte>();
        chain.TakeExact(blob.Length - UpscaleHeader);
        blob.AsSpan(UpscaleHeader).CopyTo(chain.Span);
        return true;
    }

    /// <summary>Does the upscale offer cover a TGA model texture of <paramref name="px"/> channels: colour, not data, one cell, no ripple.</summary>
    private static bool UpscaleTgaWanted(Job j, int px)
        => px is 3 or 4 && UpscaleShape(j) && !j.Arturo.On && UpscaleOffer(j, TextureHost.KindRgba8) != 0;

    /// <summary>A decoded TGA job (<paramref name="sheet"/>, <paramref name="px"/> channels) swapped for its cached rebuild,
    /// a BC chain, or queued for one; true when it was swapped. Its rebuild is BC3 with alpha and BC1 without.</summary>
    private static bool UpscaleTga(Job j, ReadOnlySpan<byte> sheet, int px)
    {
        if (!UpscaleTgaWanted(j, px)) return false;
        byte[] rgba = new byte[j.W * j.H * 4];
        for (int i = 0, o = 0; o < rgba.Length; i += px, o += 4)
        {
            rgba[o] = sheet[i]; rgba[o + 1] = sheet[i + 1]; rgba[o + 2] = sheet[i + 2]; rgba[o + 3] = px == 4 ? sheet[i + 3] : (byte)255;
        }
        DdsReader.Fmt f = px == 4 ? DdsReader.Fmt.Bc3 : DdsReader.Fmt.Bc1;
        ulong key = UpscaleKindOf(UpscaleKey(rgba, j, f), UpscaleKindTga);
        if (!UpscaleCached(j, key, out int w2, out int h2, out int levels, out NativeBuffer<byte> chain)) { QueueUpgradeFrom(j, rgba, f, key); return false; }
        NativeMemory.Free(j.Data);
        j.Data = chain.Pointer; j.Native = true;
        j.W = w2; j.H = h2; j.Levels = levels; j.Bytes = chain.Length;
        BcChain(j, f);
        return true;
    }

    /// <summary>Job <paramref name="j"/> now holds a full BC chain in format <paramref name="f"/>, however it was read.</summary>
    private static void BcChain(Job j, DdsReader.Fmt f)
    {
        j.GlFmt = DdsReader.GlFormat(f); j.Compressed = true; j.GenMips = false; j.Chained = false;
        j.Channels = f == DdsReader.Fmt.Bc3 ? 4 : 3;
    }

    /// <summary>A finished job the offer covers and the cache did not hold: its level 0 copied into a background upgrade,
    /// which <see cref="UpgradeWork"/> has the plugin rebuild on the upgrade thread and whose upload replaces this one.</summary>
    private static void QueueUpgrade(Job j, DdsReader.Fmt f, ReadOnlySpan<byte> stored)
    {
        if (j.Native || j.Why != null || !UpscaleWanted(j, f)) return;
        ReadOnlySpan<byte> level0 = stored[..DdsReader.LevelSize(j.W, j.H, j.Channels)];
        QueueUpgradeFrom(j, level0.ToArray(), f, UpscaleKey(level0, j, f));
    }

    /// <summary>An upgrade of job <paramref name="j"/> from <paramref name="source"/> (DDS blocks, TGA RGBA or PLT pairs, by
    /// the job's kind) under cache key <paramref name="key"/>, queued for <see cref="UpgradeWork"/>.</summary>
    private static void QueueUpgradeFrom(Job j, byte[] source, DdsReader.Fmt f, ulong key)
    {
        if (j.Native || j.Why != null) return;
        Job u = Rent();
        u.Slot = j.Slot; u.Gen = j.Gen; u.Revision = j.Revision; u.Resref = j.Resref; u.Kind = j.Kind; u.Loc = j.Loc;
        u.Data = null; u.Chained = false; u.Cuts = j.Cuts; u.DataTexture = false; u.Why = null;
        u.W = j.W; u.H = j.H; u.Levels = 0; u.Bytes = 0; u.Channels = j.Channels; u.GlFmt = j.GlFmt;
        u.Compressed = true; u.GenMips = false; u.Clamp = j.Clamp; u.Nearest = j.Nearest; u.Mip = j.Mip;
        u.Cov = j.Cov; u.CovWhy = j.CovWhy; u.Mean = j.Mean; u.MeanOk = j.MeanOk; u.BumpyShiny = j.BumpyShiny; u.EnvMap = j.EnvMap;
        u.Fast = false; u.Tail = false; u.Native = false; u.GridX = 1; u.GridY = 1; u.FullW = 0; u.Cycle = false;
        u.Pixels = null; u.Arturo = default; u.Ripple = null;
        u.PltLayers = j.PltLayers; u.Upgrade = true; u.Normal = false; u.Height = false; u.Rough = false; u.UpSource = source; u.UpFmt = f; u.UpKey = key;
        u.UpAsked = true; u.UpVariant = j.UpVariant;
        lock (_gate) { _inUp.Enqueue(u); Monitor.PulseAll(_gate); }
    }

    /// <summary>The background rebuild: decode, the plugin's upscale (<see cref="TextureHost.UpscalePoint"/>), the full chain
    /// re-encoded (cutout mips kept as <see cref="MipChain.Dds"/> keeps them), written to the disk cache, and left on the
    /// job for its upload.</summary>
    private static void UpgradeWork(Job j)
    {
        if (j.Kind == TexKind.Plt) { PltWork(j); return; }
        DdsReader.Fmt f = j.UpFmt, outFmt = UpscaleOut(f);
        bool bc3 = outFmt == DdsReader.Fmt.Bc3;
        bool tga = j.Loc.ResType == TgaResType;
        byte[] src = tga ? j.UpSource! : DecodeRgba(j.UpSource, j.W, j.H, f);
        j.UpSource = null;
        if (!PluginUpscale(j, TextureHost.KindRgba8, src, out byte[] level, out int w2, out int h2, out string note)) return;
        byte[] file = EncodeChainFile(level, w2, h2, bc3, out int levels);
        Span<byte> chainOut = file.AsSpan(UpscaleHeader);
        if (!j.EnvMap) MipChain.Dds(chainOut, w2, h2, levels, outFmt);
        WriteUpscale(j, file);
        var chain = new NativeBuffer<byte>();
        chain.TakeExact(chainOut.Length);
        chainOut.CopyTo(chain.Span);
        j.Data = chain.Pointer; j.Native = true;
        j.UpNote = $"upscaled {(tga ? "TGA " : "")}{j.W}x{j.H} -> {w2}x{h2} ({note})";
        j.W = w2; j.H = h2; j.Levels = levels; j.Bytes = chain.Length;
        if (tga || outFmt != f) BcChain(j, outFmt);
    }

    /// <summary>The plugin's upscale of job <paramref name="j"/>'s level 0 <paramref name="src"/> (layout
    /// <paramref name="kind"/>); false, with the job failed, when it made none. The job's variant becomes what was made.</summary>
    private static bool PluginUpscale(Job j, int kind, byte[] src, out byte[] level, out int w2, out int h2, out string note)
    {
        byte[]?[] images = new byte[]?[4];
        int[] iw = new int[4], ih = new int[4];
        ulong variant = j.UpVariant;
        bool ok = TextureHost.Run(TextureHost.UpscalePoint, j.Resref, kind, j.W, j.H, UpFlags(j), 0, src, ref variant, images, iw, ih,
                                  out note, out string why);
        level = images[0] ?? [];
        w2 = iw[0]; h2 = ih[0];
        if (!ok || images[0] == null) { j.Why = why.Length > 0 ? why : "the plugin made no upscale"; return false; }
        j.UpVariant = variant;
        if (note.Length == 0) note = "plugin";
        return true;
    }

    /// <summary>A whole BC chain of RGBA8 <paramref name="level"/> in the cache's file layout (size, levels, chain): each mip
    /// box-halved from the one above.</summary>
    private static byte[] EncodeChainFile(byte[] level, int w, int h, bool bc3, out int levels)
    {
        levels = Levels(w, h);
        long bytes = 0;
        for (int l = 0, lw = w, lh = h; l < levels; l++, lw = Math.Max(lw / 2, 1), lh = Math.Max(lh / 2, 1))
            bytes += BcnEncode.LevelSize(lw, lh, bc3);
        byte[] file = new byte[UpscaleHeader + bytes];
        BitConverter.TryWriteBytes(file.AsSpan(0, 4), w);
        BitConverter.TryWriteBytes(file.AsSpan(4, 4), h);
        BitConverter.TryWriteBytes(file.AsSpan(8, 4), levels);
        Span<byte> chainOut = file.AsSpan(UpscaleHeader);
        int at = 0;
        for (int l = 0, lw = w, lh = h; l < levels; l++)
        {
            int n = BcnEncode.LevelSize(lw, lh, bc3);
            BcnEncode.EncodeLevel(level, lw, lh, bc3, chainOut.Slice(at, n));
            at += n;
            if (l + 1 < levels) level = Halve(level, lw, lh, out lw, out lh);
        }
        return file;
    }

    /// <summary>The upgrade's cache file, under the variant the plugin made it with.</summary>
    private static void WriteUpscale(Job j, byte[] file)
    {
        string path = UpscalePath(j.Resref, UpscaleKeyOf(j.UpKey, j.UpVariant));
        System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
        CacheFile.Write(path, file);
    }

    /// <summary>Level 0 of a BC1 or BC3 image as RGBA8. The decoder answers BC1 as RGB, three bytes a texel (the engine
    /// never sees its alpha), so that is widened here with alpha 255; read as RGBA it was scrambled colour and black.</summary>
    internal static byte[] DecodeRgba(ReadOnlySpan<byte> blocks, int w, int h, DdsReader.Fmt f)
    {
        int px = BcnDecode.PixelBytes(f);
        byte[] raw = new byte[w * h * px];
        BcnDecode.Unpack(blocks, w, h, f, raw);
        if (px == 4) return raw;
        byte[] rgba = new byte[w * h * 4];
        for (int i = 0, o = 0; i < raw.Length; i += 3, o += 4)
        {
            rgba[o] = raw[i]; rgba[o + 1] = raw[i + 1]; rgba[o + 2] = raw[i + 2]; rgba[o + 3] = 255;
        }
        return rgba;
    }

    /// <summary>Channel <paramref name="c"/> of texel (<paramref name="x"/>, <paramref name="y"/>) in a <paramref name="w"/>
    /// wide RGBA8 image.</summary>
    private static int At(int x, int y, int w, int c) => (y * w + x) * 4 + c;

    /// <summary>One box-filtered mip below RGBA8 <paramref name="src"/>.</summary>
    private static byte[] Halve(byte[] src, int w, int h, out int w2, out int h2)
    {
        w2 = Math.Max(w / 2, 1); h2 = Math.Max(h / 2, 1);
        byte[] d = new byte[w2 * h2 * 4];
        for (int y = 0; y < h2; y++)
            for (int x = 0; x < w2; x++)
                for (int c = 0; c < 4; c++)
                {
                    int x0 = Math.Min(x * 2, w - 1), x1 = Math.Min(x * 2 + 1, w - 1);
                    int y0 = Math.Min(y * 2, h - 1), y1 = Math.Min(y * 2 + 1, h - 1);
                    d[At(x, y, w2, c)] = (byte)((src[At(x0, y0, w, c)] + src[At(x1, y0, w, c)]
                                                     + src[At(x0, y1, w, c)] + src[At(x1, y1, w, c)] + 2) >> 2);
                }
        return d;
    }

    /// <summary>Off-device: CX's half of a rebuild. A plugin's image re-encodes keeping its brightness and its alpha where
    /// it was, the formats map as the encoder can carry them, a cached size is checked against the source, and the
    /// textures no plugin is offered are told apart. The pixel work itself is the plugin's own check.</summary>
    internal static bool UpscaleSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        foreach (DdsReader.Fmt f in (ReadOnlySpan<DdsReader.Fmt>)[DdsReader.Fmt.Bc1, DdsReader.Fmt.Bc3])
        {
            bool bc3 = f == DdsReader.Fmt.Bc3;
            // a 2x image as a plugin hands it back (nearest, so the oracle is the source itself), through the chain encode
            byte[] img = new byte[64 * 64 * 4];
            for (int y = 0; y < 64; y++)
                for (int x = 0; x < 64; x++)
                {
                    img[At(x, y, 64, 0)] = (byte)(60 + x / 2 * 4); img[At(x, y, 64, 1)] = (byte)(90 + y / 2 * 3);
                    img[At(x, y, 64, 2)] = 70; img[At(x, y, 64, 3)] = bc3 && x < 16 ? (byte)0 : (byte)255;
                }
            byte[] file = EncodeChainFile(img, 64, 64, bc3, out int levels);
            check.Expect(levels == Levels(64, 64) && BitConverter.ToInt32(file, 0) == 64 && BitConverter.ToInt32(file, 8) == levels,
                         $"{f}: the cache file says its size and levels");
            byte[] back = DecodeRgba(file.AsSpan(UpscaleHeader), 64, 64, f);
            long sum0 = 0, sum1 = 0;
            for (int i = 0; i < img.Length; i += 4) sum0 += img[i] + img[i + 1] + img[i + 2];
            for (int i = 0; i < back.Length; i += 4) sum1 += back[i] + back[i + 1] + back[i + 2];
            double mean0 = sum0 / (64.0 * 64 * 3), mean1 = sum1 / (64.0 * 64 * 3);
            check.Expect(Math.Abs(mean0 - mean1) < 6, $"{f}: a plugin's image keeps its brightness through the encode ({mean0:F1} -> {mean1:F1})");
            check.Expect(back[At(40, 20, 64, 3)] == 255 && (!bc3 || back[At(4, 20, 64, 3)] == 0),
                         $"{f}: alpha stays where it was through the encode");
        }
        check.Expect(UpscaleOut(DdsReader.Fmt.Bc1) == DdsReader.Fmt.Bc1 && UpscaleOut(DdsReader.Fmt.Bc2) == DdsReader.Fmt.Bc3
                     && UpscaleOut(DdsReader.Fmt.Bc7) == DdsReader.Fmt.Bc3, "DXT1 rebuilds as DXT1; DXT3 and BC7, which carry alpha, as DXT5");
        check.Expect(TextureHost.UpscaleFits(256, 128, 512, 256) && TextureHost.UpscaleFits(256, 128, 1024, 512)
                     && !TextureHost.UpscaleFits(256, 128, 512, 512) && !TextureHost.UpscaleFits(256, 128, 256, 128)
                     && !TextureHost.UpscaleFits(256, 128, 1280, 640) && !TextureHost.UpscaleFits(256, 128, 600, 300),
                     "an upscale is the same whole 2x..4x on both sides");
        check.Expect(UpscaleKeyOf(1, 2) != UpscaleKeyOf(1, 3) && UpscaleKeyOf(1, 2) != UpscaleKeyOf(2, 2), "the variant keys the cache file");
        ScreenHeadSelfCheck(check);
        log.Info(check.Ok ? "TexRegistry.UpscaleSelfCheck: passed" : "TexRegistry.UpscaleSelfCheck: FAILED");
        return check.Ok;
    }
}
