using System;
using System.Text;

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
        float penX = startX, y = MathF.Round(baseline);
        foreach (Rune ru in s.EnumerateRunes())
        {
            if (penX >= clipX) break;
            if (atlas.TryGet(ru.Value, out Glyph gl)) { b.Glyph(gl, MathF.Round(penX), y, r, g, bl, alpha); penX += gl.Advance; }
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

    /// <summary>
    /// As <see cref="Draw(VertexBatch, GlyphAtlas, string, float, float, uint, float, float)"/>, laid down the way a NUI skin
    /// lays its text: <paramref name="spacing"/> extra px after each glyph, and with <paramref name="snap"/> every glyph and
    /// the baseline on a whole pixel, so a bitmap glyph is sampled texel for pixel and stays sharp.
    /// </summary>
    public static float Draw(VertexBatch b, GlyphAtlas atlas, string s, float startX, float baseline, uint rgb, float clipX,
                             float alpha, bool snap, float spacing)
    {
        var pen = new ColorTokens.Pen(stackalloc uint[ColorTokens.MaxDepth], rgb);
        float penX = startX, y = snap ? MathF.Round(baseline) : baseline;
        int i = 0;
        while (i < s.Length && penX < clipX)
        {
            int token = pen.Step(s, i);
            if (token > 0) { i += token; continue; }
            Rune.DecodeFromUtf16(s.AsSpan(i), out Rune ru, out int used);
            i += used;
            uint c = pen.Rgb;
            if (atlas.TryGet(ru.Value, out Glyph gl))
            {
                b.Glyph(gl, snap ? MathF.Round(penX) : penX, y, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, alpha);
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
    {
        float w = 0f;
        int i = 0;
        while (i < s.Length)
        {
            int token = ColorTokens.At(s, i, out _, out _);
            if (token > 0) { i += token; continue; }
            Rune.DecodeFromUtf16(s.AsSpan(i), out Rune ru, out int used);
            i += used;
            w += atlas.AdvanceOf(ru) + spacing;
        }
        return w;
    }

    /// <summary>Advance width of typed text (no colour-token stripping, matching <see cref="DrawTyped"/>). Zero-alloc.</summary>
    public static float MeasureTyped(GlyphAtlas atlas, ReadOnlySpan<char> s)
    {
        float w = 0f;
        foreach (Rune ru in s.EnumerateRunes()) w += atlas.AdvanceOf(ru);
        return w;
    }

    /// <summary>The first UTF-16 index of the longest tail of typed <paramref name="s"/> that fits in
    /// <paramref name="width"/> (0 when all of it fits); never splits a surrogate pair.</summary>
    public static int TailFrom(GlyphAtlas atlas, string s, float width)
    {
        float w = 0f;
        int i = s.Length;
        while (i > 0)
        {
            int j = i - 1;
            if (j > 0 && char.IsLowSurrogate(s[j]) && char.IsHighSurrogate(s[j - 1])) j--;
            float a = Rune.TryGetRuneAt(s, j, out Rune ru) ? atlas.AdvanceOf(ru) : 0f;
            if (w + a > width) break;
            w += a; i = j;
        }
        return i;
    }

    /// <summary>Adjust the first visible UTF-16 index <paramref name="scroll"/> so <paramref name="caret"/> sits inside
    /// a <paramref name="width"/> px view, pulling back toward 0 when the tail fits with room to spare. Zero-alloc.</summary>
    public static int ScrollToCaret(GlyphAtlas atlas, string s, int caret, int scroll, float width)
    {
        if (caret < 0) caret = 0;
        else if (caret > s.Length) caret = s.Length;
        if (scroll < 0) scroll = 0;
        else if (scroll > caret) scroll = caret;
        if (scroll > 0 && scroll < s.Length && char.IsLowSurrogate(s[scroll]) && char.IsHighSurrogate(s[scroll - 1])) scroll--;
        if (MeasureTyped(atlas, s.AsSpan(scroll, caret - scroll)) > width)
        {
            float w = 0f;
            int i = caret;
            while (i > 0)
            {
                int j = i - 1;
                if (j > 0 && char.IsLowSurrogate(s[j]) && char.IsHighSurrogate(s[j - 1])) j--;
                float a = Rune.TryGetRuneAt(s, j, out Rune ru) ? atlas.AdvanceOf(ru) : 0f;
                if (w + a > width) break;
                w += a; i = j;
            }
            scroll = i;
        }
        else if (scroll > 0)
        {
            float tailW = MeasureTyped(atlas, s.AsSpan(scroll));
            while (scroll > 0)
            {
                int j = scroll - 1;
                if (j > 0 && char.IsLowSurrogate(s[j]) && char.IsHighSurrogate(s[j - 1])) j--;
                float a = Rune.TryGetRuneAt(s, j, out Rune ru) ? atlas.AdvanceOf(ru) : 0f;
                if (tailW + a > width) break;
                tailW += a; scroll = j;
            }
        }
        return scroll;
    }

    /// <summary>The UTF-16 caret index in typed <paramref name="s"/> (drawn from <paramref name="from"/>) closest to
    /// <paramref name="offsetX"/> px from the text start. Zero-alloc.</summary>
    public static int IndexAt(GlyphAtlas atlas, string s, int from, float offsetX)
    {
        if (from < 0) from = 0;
        else if (from > s.Length) from = s.Length;
        if (offsetX <= 0f) return from;
        float pen = 0f;
        int i = from;
        while (i < s.Length)
        {
            Rune.DecodeFromUtf16(s.AsSpan(i), out Rune ru, out int used);
            float a = atlas.AdvanceOf(ru);
            if (offsetX < pen + a * 0.5f) return i;
            pen += a;
            i += used;
        }
        return s.Length;
    }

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
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int k = 0; k < 100; k++) { b.Clear(); Draw(b, atlas, s, 0f, 15f, 0x336699, float.MaxValue); Measure(atlas, s); }
        long delta = GC.GetAllocatedBytesForCurrentThread() - before;
        check.Expect(delta == 0, $"100 token draws allocate nothing ({delta} bytes)");
        log.Info(check.Ok ? "UiText.SelfCheck: passed" : "UiText.SelfCheck: FAILED");
    }
}
