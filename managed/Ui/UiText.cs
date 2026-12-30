using System;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>One-line string draw + measure over a <see cref="GlyphAtlas"/>, shared by the settings panel and the
/// primitives (scroll column, dropdown, tooltip). Text reads NWN's colour tokens (<see cref="ColorTokens"/>) the way the
/// game's does; typed text (<see cref="DrawTyped"/>) shows them as typed. Zero-alloc: safe on the render thread.</summary>
public static class UiText
{
    /// <summary>Draw one string clipped at <paramref name="clipX"/>, its colour tokens applied over
    /// <paramref name="rgb"/>, returning the pen x it ended at. Snaps glyph positions to whole pixels for sharp edges.</summary>
    public static float Draw(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline,
                             uint rgb, float clipX, float alpha = 1f)
        => Draw(b, atlas, s, startX, baseline, rgb, clipX, alpha, true, 0f);

    internal static float Draw(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline,
                               ChromeCol col, float clipX, float alpha = 1f)
        => Draw(b, atlas, s, startX, baseline, col.Rgb, clipX, alpha * col.A, true, 0f);

    /// <summary>Draw one string with a crisp 1 px dark drop shadow (for headers and button captions).</summary>
    public static float DrawShadowed(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline,
                                     uint rgb, float clipX, float alpha = 1f, float shadowAlpha = 0.65f)
    {
        float prev = b.ShadowAlpha;
        b.ShadowAlpha = shadowAlpha;
        try { return Draw(b, atlas, s, startX, baseline, rgb, clipX, alpha, true, 0f); }
        finally { b.ShadowAlpha = prev; }
    }

    internal static float DrawShadowed(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline,
                                       ChromeCol col, float clipX, float alpha = 1f, float shadowAlpha = 0.65f)
        => DrawShadowed(b, atlas, s, startX, baseline, col.Rgb, clipX, alpha * col.A, shadowAlpha);

    /// <summary>Typed text from the UTF-16 index <paramref name="from"/> on, colour tokens and all, as an edit field
    /// shows it: a text box draws the tail it is typing into.</summary>
    public static float DrawTyped(VertexBatch b, GlyphAtlas atlas, string s, int from, float startX, float baseline,
                                  uint rgb, float clipX, float alpha = 1f)
        => DrawTyped(b, atlas, s.AsSpan(from), startX, baseline, rgb, clipX, alpha);

    /// <summary>Typed span draw (zero-alloc for wrapped multiline rows).</summary>
    public static float DrawTyped(VertexBatch b, GlyphAtlas atlas, ReadOnlySpan<char> s, float startX, float baseline,
                                  uint rgb, float clipX, float alpha = 1f)
    {
        float r = ((rgb >> 16) & 0xFF) / 255f, g = ((rgb >> 8) & 0xFF) / 255f, bl = (rgb & 0xFF) / 255f;
        float penX = startX, y = RustHost.UiSnapCoord(baseline, true);
        foreach (Rune ru in s.EnumerateRunes())
        {
            if (penX >= clipX) break;
            if (atlas.TryGet(ru.Value, out Glyph gl)) { b.Glyph(gl, RustHost.UiSnapCoord(penX, true), y, r, g, bl, alpha); penX += gl.Advance; }
            else penX += atlas.AdvanceOf(ru);
        }
        return penX;
    }

    internal static float DrawTyped(VertexBatch b, GlyphAtlas atlas, ReadOnlySpan<char> s, float startX, float baseline,
                                    ChromeCol col, float clipX, float alpha = 1f)
        => DrawTyped(b, atlas, s, startX, baseline, col.Rgb, clipX, alpha * col.A);

    internal static float DrawTyped(VertexBatch b, GlyphAtlas atlas, string s, int from, float startX, float baseline,
                                    ChromeCol col, float clipX, float alpha = 1f)
        => DrawTyped(b, atlas, s, from, startX, baseline, col.Rgb, clipX, alpha * col.A);

    /// <summary>Draws a number that changes while it is on screen: as <see cref="DrawTyped(VertexBatch, GlyphAtlas, ReadOnlySpan{char}, float, float, uint, float, float)"/>,
    /// with each digit centred in the widest one's cell, so a count or a timer never shifts what stands beside it. The game's
    /// own font has digits of different widths. Zero-alloc.</summary>
    internal static float DrawFigures(VertexBatch b, GlyphAtlas atlas, ReadOnlySpan<char> s, float startX, float baseline,
                                      ChromeCol col, float clipX, float alpha = 1f)
    {
        uint rgb = col.Rgb;
        float r = ((rgb >> 16) & 0xFF) / 255f, g = ((rgb >> 8) & 0xFF) / 255f, bl = (rgb & 0xFF) / 255f;
        float penX = startX, y = RustHost.UiSnapCoord(baseline, true);
        foreach (Rune ru in s.EnumerateRunes())
        {
            if (penX >= clipX) break;
            float cell = FigureCell(atlas, ru, out float inset);
            if (atlas.TryGet(ru.Value, out Glyph gl)) b.Glyph(gl, RustHost.UiSnapCoord(penX + inset, true), y, r, g, bl, alpha * col.A);
            penX += cell;
        }
        return penX;
    }

    /// <summary>Advance width of <paramref name="s"/> as <see cref="DrawFigures"/> sets it (no draw); zero-alloc.</summary>
    internal static float MeasureFigures(GlyphAtlas atlas, ReadOnlySpan<char> s)
    {
        float w = 0f;
        foreach (Rune ru in s.EnumerateRunes()) w += FigureCell(atlas, ru, out _);
        return w;
    }

    /// <summary>The room a character of a changing number takes, and how far into it its glyph starts.</summary>
    internal static float FigureCell(GlyphAtlas atlas, Rune ru, out float inset)
    {
        float advance = atlas.AdvanceOf(ru);
        float cell = GlyphAtlas.IsFigure(ru.Value) ? MathF.Max(atlas.FigureAdvance, advance) : advance;
        inset = (cell - advance) * 0.5f;
        return cell;
    }

    /// <summary>
    /// As <see cref="Draw(VertexBatch, GlyphAtlas, string, float, float, uint, float, float)"/>, laid down the way a NUI skin
    /// lays its text: <paramref name="spacing"/> extra px after each glyph, and with <paramref name="snap"/> every glyph and
    /// the baseline on a whole pixel, so a bitmap glyph is sampled texel for pixel and stays sharp.
    /// </summary>
    public static float Draw(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline, uint rgb, float clipX,
                             float alpha, bool snap, float spacing)
    {
        Span<uint> stack = stackalloc uint[ColorTokens.MaxDepth];
        Span<ushort> cpTable = stackalloc ushort[128];
        RustHost.UiTextFillCodepageTable(cpTable, s);
        int depth = 0;
        uint activeRgb = rgb;
        float penX = startX, y = RustHost.UiSnapCoord(baseline, snap);
        ReadOnlySpan<char> span = s.AsSpan();
        int i = 0;
        while (i < span.Length && penX < clipX)
        {
            int token = RustHost.UiTextColorTokenAt(span, i, cpTable, out bool open, out uint tokRgb);
            if (token > 0)
            {
                activeRgb = RustHost.UiTextColorPenApply(stack, ref depth, rgb, token, open, tokRgb);
                i += token;
                continue;
            }
            Rune.DecodeFromUtf16(span[i..], out Rune ru, out int used);
            i += used;
            uint c = activeRgb;
            if (atlas.TryGet(ru.Value, out Glyph gl))
            {
                b.Glyph(gl, RustHost.UiSnapCoord(penX, snap), y, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, alpha);
                penX += gl.Advance;
            }
            else penX += atlas.AdvanceOf(ru);
            penX += spacing;
        }
        return penX;
    }

    internal static float Draw(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline, ChromeCol col, float clipX,
                               float alpha, bool snap, float spacing)
        => Draw(b, atlas, s, startX, baseline, col.Rgb, clipX, alpha * col.A, snap, spacing);

    /// <summary>Advance width of a string with <paramref name="spacing"/> extra px after each glyph (no draw); its
    /// colour tokens take no room.</summary>
    public static float Measure(GlyphAtlas atlas, string s, float spacing)
        => RustHost.UiTextMeasureColored(s.AsSpan(), spacing, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>Advance width of a coloured span (no draw); zero-alloc.</summary>
    public static float Measure(GlyphAtlas atlas, ReadOnlySpan<char> s, float spacing = 0f)
        => RustHost.UiTextMeasureColored(s, spacing, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>Advance width of typed text (no colour-token stripping, matching <see cref="DrawTyped"/>). Zero-alloc.</summary>
    public static float MeasureTyped(GlyphAtlas atlas, ReadOnlySpan<char> s)
        => RustHost.UiTextMeasureTyped(s, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>The first UTF-16 index of the longest tail of typed <paramref name="s"/> that fits in
    /// <paramref name="width"/> (0 when all of it fits); never splits a surrogate pair.</summary>
    public static int TailFrom(GlyphAtlas atlas, string s, float width)
        => RustHost.UiTextTailFrom(s.AsSpan(), width, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>Adjust the first visible UTF-16 index <paramref name="scroll"/> so <paramref name="caret"/> sits inside
    /// a <paramref name="width"/> px view, pulling back toward 0 when the tail fits with room to spare. Zero-alloc.</summary>
    public static int ScrollToCaret(GlyphAtlas atlas, string s, int caret, int scroll, float width)
        => RustHost.UiTextScrollToCaret(s.AsSpan(), caret, scroll, width, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>The UTF-16 caret index in typed <paramref name="s"/> (drawn from <paramref name="from"/>) closest to
    /// <paramref name="offsetX"/> px from the text start. Zero-alloc.</summary>
    public static int IndexAt(GlyphAtlas atlas, string s, int from, float offsetX)
        => RustHost.UiTextIndexAt(s.AsSpan(), from, offsetX, atlas.DenseAdv, atlas.DenseOk, atlas.SparseCp, atlas.SparseAdv, atlas.SpaceAdvance);

    /// <summary>Advance width of a string (no draw); its colour tokens take no room.</summary>
    public static float Measure(GlyphAtlas atlas, string s) => Measure(atlas, s, 0f);

    /// <summary>Off-device. Oracle: a hand-built face of 10 px glyphs and a token string worked out by hand -- the
    /// tokens take no room and no quad, each glyph's vertices carry its token's colour, typed text keeps them.</summary>
    internal static void SelfCheck(CX.Framework.ExtenderLog log)
    {
        var check = new CX.Framework.Checker(log);
        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        foreach (char ch in "<>/cAB\u00ff\u0080\u0001") atlas.SetTestGlyph(ch, 10f, 8, 12);
        string s = "A<c\u00ff\u0080\u0001>B</c>A";
        check.Expect(Measure(atlas, s) == 30f, $"three glyphs measure 30 px, the tokens none ({Measure(atlas, s)})");
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV);
        float end = Draw(b, atlas, s, 0f, 15f, 0x336699, float.MaxValue);
        float[] v = b.ToArray();
        check.Expect(end == 30f && b.VertexCount == 18, $"three quads, pen at 30 ({b.VertexCount} vertices, pen {end})");
        static bool Col(float[] v, int quad, float r, float g, float bl) =>
            v.Length >= (quad + 1) * 6 * VertexBatch.Floats && v[quad * 6 * VertexBatch.Floats + 4] == r
            && v[quad * 6 * VertexBatch.Floats + 5] == g && v[quad * 6 * VertexBatch.Floats + 6] == bl;
        check.Expect(Col(v, 0, 0x33 / 255f, 0x66 / 255f, 0x99 / 255f), "text before a token keeps the caller's colour");
        check.Expect(Col(v, 1, 1f, 0x80 / 255f, 1f / 255f), "the token's three bytes colour the glyph inside it");
        check.Expect(Col(v, 2, 0x33 / 255f, 0x66 / 255f, 0x99 / 255f), "the close goes back to the caller's colour");
        check.Expect(v.Length >= 3 * 6 * VertexBatch.Floats && v[2 * 6 * VertexBatch.Floats] == 20f, "the last glyph sits at 20 px");
        b.Clear();
        check.Expect(DrawTyped(b, atlas, s, 0, 0f, 15f, 0x336699, float.MaxValue) == 130f, "typed text draws its tokens as typed");
        b.Clear();
        Draw(b, atlas, s, 0f, 15f, 0x336699, float.MaxValue);
        AllocMark before = AllocMark.Start();
        for (int k = 0; k < 100; k++) { b.Clear(); Draw(b, atlas, s, 0f, 15f, 0x336699, float.MaxValue); Measure(atlas, s); }
        long delta = before.Delta();
        check.Expect(delta == 0, $"100 token draws allocate nothing ({delta} bytes)");
        // digits of two widths, as the game's own font has: a changing number keeps its width and its other characters' places
        var uneven = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        uneven.SetTestGlyph('1', 6f, 6, 12);
        uneven.SetTestGlyph('8', 10f, 10, 12);
        uneven.SetTestGlyph(':', 4f, 4, 12);
        check.Expect(MeasureFigures(uneven, "1:11") == 34f && MeasureFigures(uneven, "8:88") == 34f && Measure(uneven, "1:11") == 22f,
                     $"a number is as wide whatever its digits ({MeasureFigures(uneven, "1:11")}, {MeasureFigures(uneven, "8:88")})");
        b.Clear();
        float penEnd = DrawFigures(b, uneven, "1:8", 0f, 15f, ChromeCol.Opaque(0x336699), float.MaxValue);
        v = b.ToArray();
        check.Expect(penEnd == 24f && v[0] == 2f && v[6 * VertexBatch.Floats] == 10f && v[12 * VertexBatch.Floats] == 14f,
                     $"a narrow digit stands in the middle of the widest one's cell ({v[0]}, {v[6 * VertexBatch.Floats]}, {v[12 * VertexBatch.Floats]}, pen {penEnd})");
        log.Info(check.Ok ? "UiText.SelfCheck: passed" : "UiText.SelfCheck: FAILED");
    }
}
