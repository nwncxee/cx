using CX.Framework;

namespace CX.Ui;

/// <summary>The game's classic bitmap fonts in the sheet: their glyphs are texels already, so a bake copies them.</summary>
public sealed unsafe partial class AtlasSheet
{
    /// <summary>Measure a packed bitmap font's face: one box for a glyph's ink, and one after it for the black under it.
    /// A codepoint it has no glyph for, and every icon, joins <paramref name="missing"/>.</summary>
    private static bool MeasureBitmap(in FaceRequest r, int f, (int lo, int hi, string name, bool icon)[] ranges, ExtenderLog? log,
                                      GlyphAtlas[] faces, List<Box> boxes, List<(int Face, int Cp, int Range, float Advance)> missing)
    {
        if (!RustHost.BitmapFontMetrics(r.Font, r.Px, out RustBitmapMetrics m))
        {
            log?.Always($"AtlasSheet: refused bitmap font '{r.Typeface}' at {r.Px} px: its packed bytes are damaged");
            return false;
        }
        GlyphAtlas face = faces[f] = new GlyphAtlas { LineHeight = m.Line, Ascent = m.Ascent, SpaceAdvance = m.Space };
        for (int ri = 0; ri < ranges.Length; ri++)
            for (int cp = ranges[ri].lo; cp <= ranges[ri].hi; cp++)
            {
                if (r.IconsOnly && !ranges[ri].icon) continue;
                if (ranges[ri].icon || !RustHost.BitmapFontGlyph(r.Font, r.Px, cp, default, default, out RustBitmapGlyph g)
                    || g.W + 2 * SdfPad > MaxGlyphDim || g.H + 2 * SdfPad > MaxGlyphDim)
                {
                    missing.Add((f, cp, ri, m.Space));
                    continue;
                }
                if (g.W <= 0) { face.Store(cp, new Glyph { Advance = g.Advance }); continue; }
                byte[] ink = new byte[g.W * g.H], under = new byte[g.W * g.H];
                RustHost.BitmapFontGlyph(r.Font, r.Px, cp, ink, under, out g);
                var box = new Box
                {
                    Face = f, Cp = cp, W = g.W + 2 * SdfPad, H = g.H + 2 * SdfPad, X0 = g.XOff - SdfPad, Y0 = g.YOff - SdfPad,
                    Advance = g.Advance, Texels = ink,
                };
                boxes.Add(box);
                if (g.Under != 0) boxes.Add(box with { Texels = under, Under = true });
            }
        return true;
    }

    /// <summary>Copy a placed bitmap box into both planes, inside its <see cref="SdfPad"/> margin, and record the glyph,
    /// or for a black layer where it lies from the glyph's own box.</summary>
    private static void PlaceBitmap(in Box b, byte[] pixels, byte[] field, int side, GlyphAtlas face)
    {
        int w = b.W - 2 * SdfPad, h = b.H - 2 * SdfPad;
        for (int y = 0; y < h; y++)
        {
            ReadOnlySpan<byte> row = b.Texels.AsSpan(y * w, w);
            int at = (b.Y + SdfPad + y) * side + b.X + SdfPad;
            row.CopyTo(pixels.AsSpan(at, w));
            row.CopyTo(field.AsSpan(at, w));
        }
        (float u0, float v0, float u1, float v1) = RustHost.UiGlyphUvRect(b.X, b.Y, b.W, b.H, side);
        Glyph g = default;
        if (!b.Under) g = new Glyph { U0 = u0, V0 = v0, U1 = u1, V1 = v1, W = b.W, H = b.H, XOff = b.X0, YOff = b.Y0, Advance = b.Advance };
        else if (face.TryGet(b.Cp, out g)) { g.UnderU = u0 - g.U0; g.UnderV = v0 - g.V0; }
        face.Store(b.Cp, g);
    }
}
