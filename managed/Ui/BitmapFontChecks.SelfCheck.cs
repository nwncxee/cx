using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Chat.Core;
using static CX.Ui.FontRegistryApprovedExamples;

namespace CX.Ui;

/// <summary>The game's classic bitmap fonts in the Typeface lists and the glyph sheet (issue 427), over a font drawn here:
/// the game's own cannot ship with the check. Oracle: <see cref="Texel"/>, the function that paints the atlas, and the
/// literals written here.</summary>
internal static class BitmapFontChecks
{
    /// <summary>The fixture's atlas: 16 by 16 cells of 8 texels, glyphs 5 wide, on a line of 8 with the baseline at 6.</summary>
    private const int Cell = 8, Cols = 16, Side = Cell * Cols, GlyphW = 5, Baseline = 6;
    private const string Dialog = "Classic Dialog", Galahad = "Classic Galahad";
    /// <summary>One vertex as <see cref="VertexBatch"/> lays it out.</summary>
    private readonly record struct Vert(float X, float Y, float U, float V, float R, float G, float B, float A);

    /// <summary>The UI's text size at UI scale 1, in px.</summary>
    private const float DesignPx = 18f;

    /// <summary>What the atlas holds at a texel of a slot's cell: a white stem two texels wide, <paramref name="tall"/> rows
    /// plus one to three by slot, and a black outline at alpha 204 right of it.</summary>
    private static (byte Lum, byte Alpha) Texel(int slot, int x, int y, int tall)
        => slot == ' ' || y >= tall + slot % 3 ? ((byte)0, (byte)0) : x switch { 1 or 2 => ((byte)255, (byte)255), 3 => ((byte)0, (byte)204), _ => ((byte)0, (byte)0) };

    private static byte[] Txi()
    {
        var sb = new StringBuilder("numchars 256\nfontheight 0.08\nbaselineheight 0.06\ntexturewidth 1.28\n");
        foreach ((string list, int dx, int dy) in new[] { ("upperleftcoords", 0, 0), ("lowerrightcoords", GlyphW, Cell) })
        {
            sb.Append($"{list} 256\n");
            for (int i = 0; i < 256; i++)
                sb.Append(CultureInfo.InvariantCulture, $"{(i % Cols * Cell + dx) / (float)Side} {1f - (i / Cols * Cell + dy) / (float)Side} 0\n");
        }
        return Encoding.ASCII.GetBytes(sb.ToString());
    }

    private static byte[] Tga(int tall)
    {
        var b = new byte[18 + Side * Side * 4];
        b[2] = 2; b[12] = b[14] = Side; b[16] = 32;
        for (int row = 0; row < Side; row++)
            for (int x = 0; x < Side; x++)
            {
                int y = Side - 1 - row;   // the file's first row is the picture's bottom
                (byte lum, byte alpha) = Texel(y / Cell * Cols + x / Cell, x % Cell, y % Cell, tall);
                int at = 18 + (row * Side + x) * 4;
                b[at] = b[at + 1] = b[at + 2] = lum;
                b[at + 3] = alpha;
            }
        return b;
    }

    private static byte[] Font(int tall = 2)
        => RustHost.BitmapFontBuild(Txi(), Tga(tall), false, out string? why) ?? throw new InvalidOperationException(why);

    private static FontCatalog Stock(params (string, FontSource, byte[])[] more)
        => FontCatalog.FromContent(new[] { ("fnt_dialog", FontSource.Game, Font()), ("fnt_galahad14", FontSource.Game, Font()) }.Concat(more));

    private static AtlasSheet? Sheet(byte[] font, float px, ExtenderLog log)
        => AtlasSheet.Bake(new[] { new FaceRequest("bitmap", font, px) }, new[] { (0x20, 0x7E, "Basic Latin", false) }, ("none", null), 64, log);

    /// <summary>True when 'A' in <paramref name="sheet"/> is the atlas's own cell, each texel <paramref name="k"/> pixels a
    /// side, in its place against the pen: the ink over the black layer leaves what one blended texel does.</summary>
    private static bool DrawsTheAtlas(AtlasSheet sheet, float px, int k, int tall)
    {
        if (!sheet.TryFace("bitmap", px, out GlyphAtlas face) || !face.TryGet('A', out Glyph g) || !g.HasUnder) return false;
        int ink = Origin(g, sheet.Side), under = Origin(g.Under, sheet.Side);
        for (int y = -Baseline * k; y < (Cell - Baseline) * k; y++)
            for (int x = 0; x < GlyphW * k; x++)
            {
                (byte lum, byte alpha) = Texel('A', x / k, y / k + Baseline - (y % k < 0 ? 1 : 0), tall);
                int bx = x - g.XOff, by = y - g.YOff;
                bool inBox = bx >= 0 && by >= 0 && bx < g.W && by < g.H;
                byte i = inBox ? sheet.Pixels[ink + by * sheet.Side + bx] : (byte)0, u = inBox ? sheet.Pixels[under + by * sheet.Side + bx] : (byte)0;
                if (i != (lum == 255 ? alpha : 0) || u != (lum == 0 ? alpha : 0)) return false;
            }
        return g.Advance == GlyphW * k && face.LineHeight == Cell * k && face.Ascent == Baseline * k;
    }

    private static int Origin(in Glyph g, int side) => (int)MathF.Round(g.V0 * side) * side + (int)MathF.Round(g.U0 * side);

    /// <summary>Runs over the font suite's fixture folder and catalog, which <paramref name="dir"/> holds.</summary>
    internal static void SelfCheck(Checker check, string dir, ExtenderLog log)
    {
        FontCatalog noto = FontCatalog.Scan(null, new[] { Path.Combine(dir, "narrow") });

        Example(check, "B1 every Typeface list offers the bitmap fonts among the game's, by readable names", () => WithFonts(noto, Stock(), () =>
        {
            string[] c = UiKnobs.Typeface.Choices;
            return c.Take(3).SequenceEqual(new[] { FontRegistry.DefaultName, Dialog, Galahad })
                && Window("cx-fontcheck-b1").Typeface.Choices.Contains(Dialog) && !c.Any(n => n.StartsWith("fnt_", StringComparison.Ordinal));
        }));

        Example(check, "B2 at the default size a glyph is the atlas pixel for pixel, black outline included", () =>
            Sheet(Font(), DesignPx, log) is { } s && DrawsTheAtlas(s, DesignPx, 1, 2));

        Example(check, "B3 a larger UI draws the glyphs at a whole multiple", () =>
            Sheet(Font(), 2 * DesignPx, log) is { } s && DrawsTheAtlas(s, 2 * DesignPx, 2, 2)
            && Sheet(Font(), 1.25f * DesignPx, log) is { } between && DrawsTheAtlas(between, 1.25f * DesignPx, 1, 2));

        Example(check, "B4 a weight or a style leaves a bitmap font as it is", () => WithFonts(noto, Stock(), () =>
            WithUi(Dialog, 700, FontRegistry.StyleItalic, () => FontRegistry.Bytes(FontRegistry.UiFace()) is byte[] b
                && b.AsSpan().SequenceEqual(Font()) && Drawn(FontRegistry.UiFace()) == "fnt_dialog.txi#0@400")));

        Example(check, "B5 a hak's own atlas replaces the game's, under the same name", () =>
        {
            byte[] hak = Font(tall: 4);
            return !hak.AsSpan().SequenceEqual(Font()) && WithFonts(noto, Stock(("fnt_dialog", FontSource.Server, hak)), () =>
                UiKnobs.Typeface.Choices.Count(n => n == Dialog) == 1
                && FontRegistry.Bytes(ChatService.FaceName(Chat(Dialog))) is byte[] b && b.AsSpan().SequenceEqual(hak)
                && Sheet(b, DesignPx, log) is { } s && DrawsTheAtlas(s, DesignPx, 1, 4));
        });

        Example(check, "B6 a picked bitmap font survives a restart", () =>
            WithFonts(noto, FontCatalog.Empty, () => UiKnobs.Typeface.TryParse(Dialog, out string v) && v == Dialog)
            && WithFonts(noto, Stock(), () => WithUi(Dialog, FontRegistry.Regular, FontRegistry.StyleNormal, () => Drawn(FontRegistry.UiFace()) == "fnt_dialog.txi#0@400")));

        Example(check, "B7 a loose bitmap font is not listed, and a hak's own keeps its resref", () =>
        {
            string[] f = FontCatalog.FromContent(new[] { ("fnt_dialog", FontSource.Loose, Font()), ("fnt_oldfell", FontSource.Server, Font()) }).Families;
            return f.SequenceEqual(new[] { "fnt_oldfell" });
        });

        Example(check, "B8 the black layer goes under the letters, once, and the player's outline replaces it", () =>
        {
            if (Sheet(Font(), DesignPx, log) is not { } s || !s.TryFace("bitmap", DesignPx, out GlyphAtlas face) || !face.TryGet('A', out Glyph g)) return false;
            const int Quad = 6;
            Vert[] Draw(float outline, float shadow)
            {
                var b = new VertexBatch(0f, 0f) { Outline = outline, ShadowAlpha = shadow };
                b.Glyph(g, 10f, 20f, 1f, 0.5f, 0.25f, 1f);
                b.Glyph(g, 15f, 20f, 1f, 0.5f, 0.25f, 1f);
                return MemoryMarshal.Cast<float, Vert>(b.ToArray()).ToArray();
            }
            Vert[] v = Draw(0f, 0f), blacks = v.Take(2 * Quad).ToArray(), letters = v.Skip(2 * Quad).ToArray();
            return v.Length == 4 * Quad && blacks.All(p => p is { R: 0f, G: 0f, B: 0f, A: 1f }) && letters.All(p => p is { R: 1f, G: 0.5f, B: 0.25f, A: 1f })
                && blacks[0].U == g.Under.U0 && letters[0].U == g.U0 && blacks[0].X == letters[0].X && blacks[0].Y == letters[0].Y
                && v.SequenceEqual(Draw(0f, 0.5f)) && Draw(1f, 0f).All(p => p.U == g.U0 || p.U == g.U1);
        });

        Example(check, "B9 what is no font is refused with a reason", () =>
            RustHost.BitmapFontBuild(Encoding.ASCII.GetBytes("mipmap 0\n"), Tga(2), false, out string? table) == null && table == "its .txi has no glyph table"
            && RustHost.BitmapFontBuild(Txi(), new byte[4], false, out string? atlas) == null && atlas == "its atlas could not be decoded"
            && !RustHost.BitmapFontIs(Fixture("DejaVuSans.ttf")) && RustHost.BitmapFontIs(Font()));
    }
}
