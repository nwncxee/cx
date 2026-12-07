using CX.Framework;

namespace CX.Services.NuiItems;

/// <summary>The NUI skin's default font: what the server's own NUI menu draws its labels in.</summary>
internal static class NuiSkinFont
{
    /// <summary>
    /// The first <c>[[fonts]]</c> entry of a <c>nui_skin.tml</c>, which NUI takes as its default: its resref, lowercase as
    /// the resource tables hold it, and its <c>font_size</c> in px at UI scale 1. False when there is none or either is unreadable.
    /// </summary>
    internal static bool Parse(string skin, out string resref, out float px)
    {
        RustHost.NuiItemsParseSkinFont(skin, out bool ok, out resref, out px, out _, out _, out _);
        return ok;
    }

    /// <summary>How the default font's text is laid down: its <c>spacing_h</c> in px and its <c>pixel_snap</c>.</summary>
    internal static bool Text(string skin, out float spacing, out bool snap)
    {
        RustHost.NuiItemsParseSkinFont(skin, out _, out _, out _, out bool any, out spacing, out snap);
        return any;
    }
}
