using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The two one-texel stand-ins an owned draw falls back on: the white texel a diffuse with no texture
/// id draws as vanilla draws it, and the transparent-black texel an empty bindless map slot points at.</summary>
internal static unsafe partial class OwnedTextures
{
    internal static int WhiteTid()
    {
        RustHost.P19TexStandInGet(out uint white, out _);
        if (white != 0) return (int)white;
        const uint WhiteRgba = 0xFFFFFFFF;   // not-an-offset: opaque white RGBA8
        uint t = VkTextures.NewName();
        if (t == 0) return 0;
        MirrorSolid(t, 1, 1, WhiteRgba, NearestSampler);
        if (!VkTextures.Has(t)) return 0;
        RustHost.P19TexStandInSetWhite(t);
        _log?.Info($"OwnedTextures: minted the white null-texture stand-in (tid {t}) -- a diffuse with no texture id now draws as vanilla draws it");
        return (int)t;
    }

    internal static int NullTid()
    {
        RustHost.P19TexStandInGet(out _, out uint black);
        if (black != 0) return (int)black;
        uint t = VkTextures.NewName();
        if (t == 0) return 0;
        MirrorSolid(t, 1, 1, 0, NearestSampler);
        if (!VkTextures.Has(t)) return 0;
        RustHost.P19TexStandInSetBlack(t);
        return (int)t;
    }

    /// <summary>The white stand-in's name, 0 until minted; a read, never a mint (stage workers call it).</summary>
    internal static int WhiteName
    {
        get { RustHost.P19TexStandInGet(out uint white, out _); return (int)white; }
    }
}
