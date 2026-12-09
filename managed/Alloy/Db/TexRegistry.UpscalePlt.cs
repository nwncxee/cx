using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Services.Plugins.Host;

namespace CX.Alloy.Db;

/// <summary>
/// The cx.texture upscale seam on PLT textures (armour and clothing parts): the plugin rebuilds the (intensity, layer)
/// pairs, and CX mips the RG8 chain as the decoder mips it, caches it and uploads it. A head's PLT is never offered.
/// Also the names no plugin is offered: heads, portraits and screen textures.
/// </summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>A cache-key salt per source kind, so a TGA or PLT rebuild never answers for a DDS one of the same bytes.</summary>
    private const ulong UpscaleKindTga = 0x7467, UpscaleKindPlt = 0x706c; // not-an-offset: cache kind tags ("gt", "lp")

    /// <summary>A head's texture: faces keep their own look, whatever the armour around them takes.</summary>
    internal static bool HeadTexture(string? resref) => resref != null && resref.Contains("_head", StringComparison.OrdinalIgnoreCase);

    /// <summary>The stock prefixes of textures drawn on the screen, not the world: portraits, panels, buttons, icons,
    /// loading screens and minimap tiles.</summary>
    private static readonly string[] ScreenPrefixes =
        ["po_", "gui_", "ctl_", "ct_", "pnl_", "pb_", "qb_", "load_", "is_", "ir_", "ie_", "iit_", "dm_", "mi_"];

    /// <summary>A portrait or a screen texture: drawn flat at its own size, so it takes neither an upscale nor a derived map.</summary>
    internal static bool ScreenTexture(string? resref)
    {
        if (resref == null) return false;
        if (resref.Contains("loadsc", StringComparison.OrdinalIgnoreCase)) return true;
        foreach (string p in ScreenPrefixes)
            if (resref.StartsWith(p, StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    /// <summary>Is PLT job <paramref name="j"/> offered: any PLT but a head's or a screen texture's, and the plugin wants it.</summary>
    private static bool UpscalePltWanted(Job j)
        => TextureHost.Upscales && j.Kind == TexKind.Plt && !j.Upgrade && !j.Tail && !HeadTexture(j.Resref) && !ScreenTexture(j.Resref)
           && UpscaleOffer(j, TextureHost.KindPlt) != 0;

    /// <summary>A PLT file's level 0 pairs in a managed array, unpacked when the file is RLE; null when it does not parse.</summary>
    private static byte[]? PltLevel0(ReadOnlySpan<byte> raw)
    {
        if (!PltImage.Parse(raw, out int w, out int h, out _, out bool rle, out _)) return null;
        byte[] pairs = new byte[w * h * PltImage.BytesPerPixel];
        if (rle) return PltImage.Unrle(raw[PltImage.HeaderBytes..], pairs, out _) ? pairs : null;
        raw.Slice(PltImage.HeaderBytes, pairs.Length).CopyTo(pairs);
        return pairs;
    }

    /// <summary>A decoded PLT job swapped for its cached rebuild, or queued for one. <paramref name="raw"/> is the file.</summary>
    private static void UpscalePlt(Job j, ReadOnlySpan<byte> raw)
    {
        if (!UpscalePltWanted(j) || PltLevel0(raw) is not { } pairs) return;
        ulong key = UpscaleKindOf(UpscaleKey(pairs, j, DdsReader.Fmt.Bc1), UpscaleKindPlt);
        if (!UpscaleCached(j, key, out int w2, out int h2, out int levels, out NativeBuffer<byte> chain)) { QueueUpgradeFrom(j, pairs, DdsReader.Fmt.Bc1, key); return; }
        NativeMemory.Free(j.Data);
        j.Data = chain.Pointer; j.Native = true;
        j.W = w2; j.H = h2; j.Levels = levels; j.Bytes = chain.Length;
    }

    /// <summary>The PLT rebuild on the upgrade thread: the plugin's pairs, the RG8 chain mipped as the decoder mips it,
    /// cached and left on the job.</summary>
    private static void PltWork(Job j)
    {
        byte[] src = j.UpSource!;
        j.UpSource = null;
        int w = j.W, h = j.H;
        if (!PluginUpscale(j, TextureHost.KindPlt, src, out byte[] level, out int w2, out int h2, out string note)) return;
        int levels = Levels(w2, h2);
        long bytes = PltImage.ChainBytes(w2, h2, levels);
        var chain = new NativeBuffer<byte>();
        chain.TakeExact(checked((int)bytes));
        level.AsSpan().CopyTo(chain.Span);
        PltImage.BuildMips(chain.Pointer, w2, h2, levels);
        byte[] file = new byte[UpscaleHeader + bytes];
        BitConverter.TryWriteBytes(file.AsSpan(0, 4), w2);
        BitConverter.TryWriteBytes(file.AsSpan(4, 4), h2);
        BitConverter.TryWriteBytes(file.AsSpan(8, 4), levels);
        chain.Span.CopyTo(file.AsSpan(UpscaleHeader));
        WriteUpscale(j, file);
        j.Data = chain.Pointer; j.Native = true;
        j.UpNote = $"upscaled PLT {w}x{h} -> {w2}x{h2} ({note})";
        j.W = w2; j.H = h2; j.Levels = levels; j.Bytes = chain.Length;
    }

    /// <summary>Off-device: a head's PLT and the screen textures are told from the world's.</summary>
    private static void ScreenHeadSelfCheck(Checker check)
    {
        check.Expect(HeadTexture("pfh0_head001") && HeadTexture("PMH0_HEAD012") && !HeadTexture("pmh0_chest004") && !HeadTexture(null),
                     "a head's PLT is told from an armour part's");
        check.Expect(ScreenTexture("po_hz_dwm09_S") && ScreenTexture("PO_CLSMONK_T") && ScreenTexture("gui_compass3")
                     && ScreenTexture("mi_trm02_d12_02") && ScreenTexture("hz_loadsc_51") && !ScreenTexture("pmh0_robe219")
                     && !ScreenTexture("trm02_grass01") && !ScreenTexture("plc_wrm_woods") && !ScreenTexture(null),
                     "portraits and screen textures are told from world textures");
    }
}
