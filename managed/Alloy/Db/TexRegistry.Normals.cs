using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Services.Plugins.Host;

namespace CX.Alloy.Db;

/// <summary>
/// The cx.texture derived-map seam: a normal, height or roughness map a plugin derives from a diffuse that has none
/// (<see cref="TextureHost.MapsProvided"/>). The slot keys as the diffuse at <see cref="NormalCell"/> (or its twins); it
/// lands a flat map at once and its background upgrade replaces that with the plugin's, kept as BC1 in the disk cache.
/// Where the plugin makes none it stays flat.
/// </summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>The key cell that marks a slot as the derived normal map of the diffuse named by its resref.</summary>
    internal const int NormalCell = MaxCells - 1;
    /// <summary>The key cell that marks a slot as the derived HEIGHT map of its resref, built with the normals.</summary>
    internal const int HeightCell = MaxCells - 2;
    /// <summary>...and its derived ROUGHNESS map, from the same run.</summary>
    internal const int RoughCell = MaxCells - 3;
    /// <summary>The stock generated roughness (cx_matsynth's CX_ROUGH_MAX) as a texel: a bare surface's look, the placeholder.</summary>
    private const byte RoughStock = 140;
    /// <summary>The smallest side a diffuse takes a derived map at: a tiny texture is a flat colour or a gradient.</summary>
    private const int MapMinSide = 32;
    /// <summary>The largest side a plugin is handed: a larger diffuse is halved first (a derived map needs less).</summary>
    private const int MapMaxSide = 1024;
    /// <summary>Bumped whenever CX's side of a derived map changes, so no older cache file is read.</summary>
    private const ulong NormalVersion = 2;
    /// <summary>The flat tangent-space normal, as stored.</summary>
    private const byte NormalFlatXY = 128, NormalFlatZ = 255;
    private const int NormalFlatSide = 4;

    /// <summary>Job <paramref name="j"/>, a derived-map slot: its cached map, or a flat one and a queued build.
    /// Only a DDS (BC1 or BC3), a TGA or a PLT diffuse is read; anything else fails the slot, which then binds nothing.</summary>
    private static void DecodeNormal(Job j, ReadOnlySpan<byte> raw)
    {
        j.Cov = TexCoverage.Opaque;
        j.CovWhy = "derived normal map (cx.texture) -> Opaque, unscanned";
        j.Cuts = false;
        bool plt = j.Kind == TexKind.Plt;
        // water is found by its .txi, after the recipe asked: its own ripple maps are the surface
        if (j.BumpyShiny) { j.Why = "water takes no derived normal map"; return; }
        byte[] src;
        int w, h;
        DdsReader.Fmt fmt = DdsReader.Fmt.None;
        if (plt)
        {
            // armour and clothing: the PLT's intensity channel is the surface's own shading, which a model reads as relief
            byte* rg = PltImage.Decode(raw, out w, out h, out _, out string? pw);
            if (rg == null) { j.Why = pw ?? "not a PLT"; return; }
            ReadOnlySpan<byte> texels = new(rg, w * h * PltImage.BytesPerPixel);
            src = new byte[w * h * 4];
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                {
                    byte v = texels[TexelOf(x, y, w, PltImage.BytesPerPixel, 0)];
                    src[At(x, y, w, 0)] = v; src[At(x, y, w, 1)] = v; src[At(x, y, w, 2)] = v; src[At(x, y, w, 3)] = 255;
                }
            NativeMemory.Free(rg);
        }
        else if (j.Loc.ResType == TgaResType)
        {
            byte* px = RasterReader.PrepareTga(raw, out RasterReader.Raster r, out string? tw);
            if (px == null) { j.Why = tw ?? "the TGA was refused"; return; }
            w = r.W; h = r.H;
            src = new byte[w * h * 4];
            ReadOnlySpan<byte> sheet = new(px, r.Bytes);
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    for (int c = 0; c < 4; c++)
                        src[At(x, y, w, c)] = c == 3 ? (byte)255 : sheet[TexelOf(x, y, w, r.Px, Math.Min(c, r.Px - 1))];
            NativeMemory.Free(px);
        }
        else
        {
            if (!DdsReader.Parse(raw, out DdsReader.Info info, out string? dw)) { j.Why = dw ?? "the DDS was refused"; return; }
            if (info.Faces != 1 || info.Format is not (DdsReader.Fmt.Bc1 or DdsReader.Fmt.Bc3))
            { j.Why = $"{info.Format} takes no derived normal map"; return; }
            w = info.W; h = info.H; fmt = info.Format;
            src = raw.Slice(info.DataOffset, DdsReader.LevelSize(w, h, info.Channels)).ToArray();
        }
        if (Math.Min(w, h) < MapMinSide) { j.Why = "too small to take a derived normal map"; return; }
        ulong key = NormalKey(src, w, h, j.Clamp);
        if (!NormalCached(j, key)) NormalFlat(j, src, w, h, fmt, key);
        if (j.Height) j.CovWhy = "derived height map (cx.texture) -> Opaque, unscanned";
    }

    /// <summary>The cache key of a derived map: the diffuse's bytes, its size and sampler, and the plugin's maps variant.</summary>
    private static ulong NormalKey(byte[] src, int w, int h, bool clamp)
    {
        ulong k = 14695981039346656037UL;
        foreach (byte b in src) k = (k ^ b) * 1099511628211UL;
        foreach (ulong t in (ReadOnlySpan<ulong>)[NormalVersion, (ulong)w, (ulong)h, clamp ? 1UL : 0, TextureHost.MapsVariant])
            k = (k ^ t) * 1099511628211UL;
        return k;
    }

    private static string NormalPath(string resref, ulong key, bool height = false, bool rough = false)
        => System.IO.Path.Combine(UserFolders.Cache, "textures", $"{resref.ToLowerInvariant()}-{key:x16}.{(rough ? "rgh" : height ? "hgt" : "nrm")}");

    /// <summary>The cached BC1 chain on <paramref name="j"/>; false when the cache does not hold it.</summary>
    private static bool NormalCached(Job j, ulong key)
    {
        if (CacheFile.Read(NormalPath(j.Resref, key, j.Height, j.Rough)) is not { Length: > UpscaleHeader } blob) return false;
        int w = BitConverter.ToInt32(blob, 0), h = BitConverter.ToInt32(blob, 4), levels = BitConverter.ToInt32(blob, 8);
        if (w <= 0 || h <= 0 || levels != Levels(w, h)) return false;
        NormalChain(j, blob.AsSpan(UpscaleHeader), w, h, levels);
        return true;
    }

    /// <summary>A BC1 chain as <paramref name="j"/>'s upload.</summary>
    private static void NormalChain(Job j, ReadOnlySpan<byte> bc1, int w, int h, int levels)
    {
        var chain = new NativeBuffer<byte>();
        chain.TakeExact(bc1.Length);
        bc1.CopyTo(chain.Span);
        j.Data = chain.Pointer; j.Native = true;
        j.W = w; j.H = h; j.Levels = levels; j.Bytes = chain.Length;
        j.Channels = 3; j.GlFmt = DdsReader.GlFormat(DdsReader.Fmt.Bc1); j.Compressed = true; j.GenMips = false;
    }

    /// <summary>A flat map as <paramref name="j"/>'s upload, and the build of the real one queued behind it.</summary>
    private static void NormalFlat(Job j, byte[] src, int w, int h, DdsReader.Fmt fmt, ulong key)
    {
        var flat = new NativeBuffer<byte>();
        flat.TakeExact(NormalFlatSide * NormalFlatSide * 4);
        Span<byte> px = flat.Span;
        for (int y = 0; y < NormalFlatSide; y++)
            for (int x = 0; x < NormalFlatSide; x++)
            {
                // a flat normal, or a height map at its top everywhere: no relief, so nothing slides before the real one lands
                byte xy = j.Rough ? RoughStock : j.Height ? (byte)255 : NormalFlatXY;
                px[At(x, y, NormalFlatSide, 0)] = xy; px[At(x, y, NormalFlatSide, 1)] = xy;
                px[At(x, y, NormalFlatSide, 2)] = j.Rough ? RoughStock : NormalFlatZ; px[At(x, y, NormalFlatSide, 3)] = 255;
            }
        j.Data = flat.Pointer; j.Native = true; j.W = j.H = NormalFlatSide; j.Levels = Levels(NormalFlatSide, NormalFlatSide);
        j.Channels = 4; j.GlFmt = EngineTokens.RGBA8; j.Compressed = false; j.GenMips = true; j.Bytes = flat.Length;
        if (TextureHost.MapsProvided == 0) return;
        Job u = Rent();
        u.Slot = j.Slot; u.Gen = j.Gen; u.Revision = j.Revision; u.Resref = j.Resref; u.Kind = j.Kind; u.Loc = j.Loc;
        u.Data = null; u.Chained = false; u.Cuts = false; u.DataTexture = false; u.Why = null;
        u.W = w; u.H = h; u.Levels = 0; u.Bytes = 0; u.Channels = 0; u.GlFmt = 0;
        u.Compressed = true; u.GenMips = false; u.Clamp = j.Clamp; u.Nearest = j.Nearest; u.Mip = j.Mip;
        u.Cov = j.Cov; u.CovWhy = j.CovWhy; u.Mean = default; u.MeanOk = false; u.BumpyShiny = false; u.EnvMap = false;
        u.Fast = false; u.Tail = false; u.Native = false; u.GridX = 1; u.GridY = 1; u.FullW = 0; u.Cycle = false;
        u.Pixels = null; u.Arturo = default; u.Ripple = null;
        u.Upgrade = true; u.Normal = true; u.Height = j.Height; u.Rough = j.Rough; u.UpSource = src; u.UpFmt = fmt; u.UpKey = key;
        u.UpAsked = true; u.UpVariant = TextureHost.MapsVariant;
        lock (_gate) { _inUp.Enqueue(u); Monitor.PulseAll(_gate); }
    }

    /// <summary>The background build: the source halved to <see cref="MapMaxSide"/>, the plugin's maps
    /// (<see cref="TextureHost.MapsPoint"/>), each as a BC1 chain in the cache, and this slot's left on the job. A plugin
    /// that makes none fails the upgrade and the flat map stays.</summary>
    private static void NormalWork(Job j)
    {
        // the twin slot's build may have written this one's map already: one run makes them all
        if (NormalCached(j, j.UpKey)) { j.UpSource = null; j.UpNote = j.Height ? "height map from the cache" : "normal map from the cache"; return; }
        byte[] src = j.UpFmt == DdsReader.Fmt.None ? j.UpSource! : DecodeRgba(j.UpSource, j.W, j.H, j.UpFmt);
        j.UpSource = null;
        int w = j.W, h = j.H;
        while (Math.Max(w, h) > MapMaxSide) src = Halve(src, w, h, out w, out h);
        uint mine = j.Rough ? TextureHost.MapRough : j.Height ? TextureHost.MapHeight : TextureHost.MapNormal;
        byte[]?[] maps = new byte[]?[4];
        int[] mw = new int[4], mh = new int[4];
        ulong variant = j.UpVariant;
        uint flags = (j.Clamp ? 0 : TextureHost.FlagWrap) | (j.Loc.ResType == TgaResType ? TextureHost.FlagTga : 0);
        TextureHost.Run(TextureHost.MapsPoint, j.Resref, TextureHost.KindRgba8, w, h, flags, TextureHost.MapsProvided, src, ref variant,
                        maps, mw, mh, out string note, out string why);
        int at = TextureHost.BufferOf((int)mine);
        if (maps[at] == null) { j.Why = why.Length > 0 ? why : "the plugin made no map"; return; }
        byte[]? mineFile = null;
        foreach ((uint bit, bool isHeight, bool isRough) in (ReadOnlySpan<(uint, bool, bool)>)
                 [(TextureHost.MapNormal, false, false), (TextureHost.MapHeight, true, false), (TextureHost.MapRough, false, true)])
        {
            int b = TextureHost.BufferOf((int)bit);
            if (maps[b] is not { } img) continue;
            // box mips shorten a bumpy texel's xy, which the shader reads as flatter: the right answer far away
            byte[] file = EncodeChainFile(img, mw[b], mh[b], false, out _);
            string path = NormalPath(j.Resref, j.UpKey, isHeight, isRough);
            System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
            CacheFile.Write(path, file);
            if (bit == mine) mineFile = file;
        }
        NormalChain(j, mineFile.AsSpan(UpscaleHeader), mw[at], mh[at], Levels(mw[at], mh[at]));
        j.UpNote = $"{(j.Rough ? "roughness" : j.Height ? "height" : "normal")} map derived at {mw[at]}x{mh[at]} ({(note.Length > 0 ? note : "plugin")})";
    }

    /// <summary>Channel <paramref name="c"/> of texel (<paramref name="x"/>, <paramref name="y"/>) in a raster of
    /// <paramref name="px"/> bytes a texel.</summary>
    private static int TexelOf(int x, int y, int w, int px, int c) => (y * w + x) * px + c;
}
