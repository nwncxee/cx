namespace CX.Ui;

/// <summary>A themed chrome colour (<c>0xRRGGBBAA</c>) from <see cref="Theme"/>. Implicitly converts to 24-bit
/// <c>0xRRGGBB</c> for RGB-only callers, while <see cref="PanelChrome"/> and <see cref="UiText"/> overloads
/// multiply its alpha channel into every flat fill, outline and glyph.</summary>
internal readonly struct ChromeCol
{
    internal readonly uint Rgba;
    internal ChromeCol(uint rgba) => Rgba = rgba;
    internal uint Rgb => Rgba >> 8;
    internal float A => (Rgba & 0xFF) / 255f;
    internal static ChromeCol Opaque(uint rgb) => new((rgb << 8) | 0xFFu);
    public static implicit operator uint(ChromeCol c) => c.Rgb;
}

/// <summary>The current <see cref="Theme"/> colours by role, and the fill / outline primitives every flat window draws
/// with. Brought into scope with <c>using static</c>.</summary>
internal static class PanelChrome
{
    internal static ChromeCol PanelBg => new(Theme.Rgba(Role.PanelBg));
    internal static ChromeCol Border => new(Theme.Rgba(Role.Border));
    internal static ChromeCol HeaderBg => new(Theme.Rgba(Role.HeaderBg));
    internal static ChromeCol CatBg => new(Theme.Rgba(Role.CatBg));
    internal static ChromeCol SubBg => new(Theme.Rgba(Role.SubBg));
    internal static ChromeCol ColBorder => new(Theme.Rgba(Role.ColBorder));
    internal static ChromeCol NavOn => new(Theme.Rgba(Role.NavOn));
    internal static ChromeCol Accent => new(Theme.Rgba(Role.Accent));
    internal static ChromeCol Accent2 => new(Theme.Rgba(Role.Accent2));
    internal static ChromeCol Input => new(Theme.Rgba(Role.Input));
    internal static ChromeCol Selected => new(Theme.Rgba(Role.Selected));
    internal static ChromeCol Tx => new(Theme.Rgba(Role.Tx));
    internal static ChromeCol Tx2 => new(Theme.Rgba(Role.Tx2));
    internal static ChromeCol Tx3 => new(Theme.Rgba(Role.Tx3));
    internal static ChromeCol Grip => new(Theme.Rgba(Role.Grip));
    internal static ChromeCol Hi => new(Theme.Rgba(Role.Hi));
    internal static ChromeCol ToggleOff => new(Theme.Rgba(Role.ToggleOff));
    internal static ChromeCol Frame => new(Theme.Rgba(Role.Frame));
    internal static ChromeCol Frame2 => new(Theme.Rgba(Role.Frame2));
    internal static ChromeCol Track => new(Theme.Rgba(Role.Track));
    internal static ChromeCol ListBg => new(Theme.Rgba(Role.ListBg));
    internal static ChromeCol MasterBg => new(Theme.Rgba(Role.MasterBg));
    internal static ChromeCol StripBg => new(Theme.Rgba(Role.StripBg));
    internal static ChromeCol StripBorder => new(Theme.Rgba(Role.StripBorder));
    internal static ChromeCol Warn => new(Theme.Rgba(Role.Warn));
    internal static ChromeCol Off => new(Theme.Rgba(Role.Off));
    internal static ChromeCol BadgeFrame => new(Theme.Rgba(Role.BadgeFrame));
    internal static ChromeCol Ok => new(Theme.Rgba(Role.Ok));

    internal static (float r, float g, float b, float a) C(uint rgb, float a = 1f)
        => (((rgb >> 16) & 0xFF) / 255f, ((rgb >> 8) & 0xFF) / 255f, (rgb & 0xFF) / 255f, a);

    internal static (float r, float g, float b, float a) C(ChromeCol col, float a = 1f)
        => C(col.Rgb, col.A * a);

    internal static void Fill(VertexBatch b, float x0, float y0, float x1, float y1, uint rgb, float a = 1f)
    {
        var c = C(rgb, a);
        b.Rect(x0, y0, x1, y1, c.r, c.g, c.b, c.a);
    }

    internal static void Fill(VertexBatch b, float x0, float y0, float x1, float y1, ChromeCol col, float a = 1f)
        => Fill(b, x0, y0, x1, y1, col.Rgb, col.A * a);

    /// <summary>A 1 px frame just inside the rect.</summary>
    internal static void Outline(VertexBatch b, float x0, float y0, float x1, float y1, uint rgb, float a = 1f)
    {
        Fill(b, x0, y0, x1, y0 + 1f, rgb, a); Fill(b, x0, y1 - 1f, x1, y1, rgb, a);
        if (y1 - y0 > 2f) { Fill(b, x0, y0 + 1f, x0 + 1f, y1 - 1f, rgb, a); Fill(b, x1 - 1f, y0 + 1f, x1, y1 - 1f, rgb, a); }
    }

    /// <summary>A 1 px frame just inside the rect.</summary>
    internal static void Outline(VertexBatch b, float x0, float y0, float x1, float y1, ChromeCol col, float a = 1f)
        => Outline(b, x0, y0, x1, y1, col.Rgb, col.A * a);
}
