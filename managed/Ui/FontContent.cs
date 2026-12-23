using System;
using System.Collections.Generic;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Framework;
using CX.Services.NuiItems;

namespace CX.Ui;

/// <summary>The engine half of the fonts the game's own data, a hak, the module or NWSync supply: every <c>.ttf</c>
/// resource and every bitmap font (<c>fnt_*.txi</c> and its atlas), read again whenever the content changes and handed to <see cref="FontRegistry.UseContent"/>. Main thread,
/// outside any resman hook.</summary>
internal static class FontContent
{
    private sealed class ScanState { public long Key = long.MinValue; }

    private static readonly ScanState _scan = new();

    /// <summary>The restypes a bitmap font's atlas may win the engine's format race with, and the start of its resref: the
    /// game names every font so, and the <c>.txi</c> of an ordinary texture is not worth opening.</summary>
    private const ushort DdsResType = 0x7f1, TgaResType = 3;   // not-an-offset: restype ids
    private const string BitmapPrefix = "fnt_";

    /// <summary>Force the next <see cref="Tick"/> to re-read the fonts from the resource manager.</summary>
    internal static void Invalidate() => _scan.Key = long.MinValue;

    /// <summary>Re-reads the content's fonts once the module or the NWSync content moves; a frame with no move costs a compare.</summary>
    internal static void Tick()
    {
        long key = RustHost.UiFontContentEdgeKey(NwSyncReader.ContentEdge, GameGate.InModule);
        if (key == _scan.Key) return;
        _scan.Key = key;
        var found = new List<(string, FontSource, byte[])>();
        int left = 0;
        foreach (string resref in ResLocate.OfType(NuiSkinFontLoad.TtfResType))
            if (NuiSkinFontLoad.Read(resref, NuiSkinFontLoad.TtfResType, out byte[]? b, out _, out FontSource source)
                && Sfnt.ValidateUntrustedForStb(b))
                found.Add((resref, source, b!));
            else left++;
        int ttf = found.Count;
        var refused = new List<string>();
        foreach (string resref in ResLocate.OfType(TextFontLoad.ResTxi))
        {
            if (!resref.StartsWith(BitmapPrefix, StringComparison.Ordinal)) continue;
            if (ReadBitmap(resref, out FontSource source, out string? why) is byte[] font) found.Add((resref, source, font));
            else refused.Add($"{resref} ({why})");
        }
        FontCatalog content = FontCatalog.FromContent(found);
        FontRegistry.UseContent(content);
        KnobGroup.Log?.Info($"FontContent: {ttf} .ttf read ({left} unreadable), {found.Count - ttf} bitmap fonts; not offered: {string.Join(", ", refused)}; game's: {string.Join(", ", content.GameFamilies)}; families: {string.Join(", ", content.Families)}");
        UiHostService.ApplyTypeface();
        TextRig.Refont();
    }

    /// <summary>The bitmap font <paramref name="resref"/> packed from its <c>.txi</c> and the atlas the engine would load
    /// for it, a <c>.dds</c> or a <c>.tga</c>; null with the reason when it is none the UI can draw.</summary>
    private static unsafe byte[]? ReadBitmap(string resref, out FontSource source, out string? why)
    {
        source = FontSource.Loose;
        if (!NuiSkinFontLoad.Read(resref, TextFontLoad.ResTxi, out byte[]? txi, out why, out FontSource txiSource)) return null;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        TexRegistry.ResRef(resref, name);
        ushort format;
        fixed (byte* p = name) format = TexLoad.Winner(p, out _, out _);
        if (format is not (DdsResType or TgaResType)) { why = format == 0 ? "it has no atlas" : "its atlas is neither a .dds nor a .tga"; return null; }
        if (!NuiSkinFontLoad.Read(resref, format, out byte[]? atlas, out why, out FontSource atlasSource)) return null;
        source = (FontSource)RustHost.BitmapFontSource((byte)txiSource, (byte)atlasSource);
        return RustHost.BitmapFontBuild(txi!, atlas!, format == DdsResType, out why);
    }
}
