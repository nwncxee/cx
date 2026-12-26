using System;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>The one PNG CX draws outside a NUI window: the image a drag or a hold carries. The game's texture loader reads no PNG,
/// so its pixels are a picture of ours under a texture name of ours, painted like a still view's stand-in.</summary>
internal static unsafe partial class NuiModelView
{
    /// <summary>Can this client draw a PNG outside a NUI window? Only where it draws model views.</summary>
    internal static bool DrawsPng => _s.Ready;

    /// <summary>Is the picture <see cref="ShowPng"/> painted gone, with the device that held it or with every picture of the last server?</summary>
    internal static bool PngLost => _s.PngPicture == 0 || _s.PngGeneration != CX.Alloy.GuiPassVk.PictureGeneration;

    /// <summary>The texture that shows PNG <paramref name="resref"/> from the next GUI flush, drawn up to <paramref name="px"/> long, in place of the
    /// one before; its rows run bottom to top. 0 with <paramref name="why"/> null when the game reads <paramref name="resref"/> itself or there is no
    /// such texture, else with the reason. Game thread, cold.</summary>
    internal static uint ShowPng(string resref, int px, out int w, out int h, out string? why)
    {
        w = h = 0;
        why = null;
        ViewState s = _s;
        DropPng();
        if (!CX.Alloy.OwnedTextures.IsPng(resref)) return 0;
        if (!s.Ready) { why = "this client draws no model views, and they draw it"; return 0; }
        byte[]? file = CX.Alloy.Db.TexRegistry.ReadResourceBytes(resref, ResTypes.Png, out why);
        if (file == null) { why ??= "it is gone"; return 0; }
        uint[]? pixels = RustHost.PngPixels(file, px, out w, out h);
        if (pixels == null) { why = "it is damaged, interlaced or over 1024 px"; return 0; }
        if (s.PngTex == 0) s.PngTex = CX.Alloy.VkTextures.NewName();
        s.PngPicture = RustHost.NuiStillOwnPicture + ++s.Painted;
        s.PngGeneration = CX.Alloy.GuiPassVk.PictureGeneration;
        Queue(s, new TexJob(TexOp.Paint, Px: pixels, W: w, H: h, Picture: s.PngPicture));
        Queue(s, new TexJob(TexOp.Show, Tex: s.PngTex, Picture: s.PngPicture));
        return s.PngTex;
    }

    /// <summary>Frees the picture <see cref="ShowPng"/> painted, if there is one.</summary>
    internal static void DropPng()
    {
        ViewState s = _s;
        if (s.PngPicture == 0) return;
        Queue(s, new TexJob(TexOp.Show, Tex: s.PngTex));
        Queue(s, new TexJob(TexOp.Drop, Picture: s.PngPicture));
        s.PngPicture = 0;
    }
}
