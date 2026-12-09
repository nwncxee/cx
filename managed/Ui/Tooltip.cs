using System;
using System.Diagnostics;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// CX's tooltip: the owner says what the pointer rests on (<see cref="Hover"/>) and when it leaves; after the
/// <c>ui.tipdelay</c> dwell the text fades in, in a box under the anchor wrapped to <see cref="MaxW"/>, and fades out
/// after <see cref="Leave"/>. A new key while one shows skips the dwell. No input of its own: hovering changes only pixels.
/// </summary>
public sealed class Tooltip
{
    /// <summary>Default dwell before the text shows, and the fade times; <c>ui.tipdelay</c>/<c>tipfadein</c>/<c>tipfadeout</c> set them.</summary>
    public const float DelaySec = 0.45f, FadeInSec = 0.12f, FadeOutSec = 0.15f;
    /// <summary>The live timings in seconds, from the <c>ui</c> group; the self-checks substitute fixed ones.</summary>
    internal static Func<(float Delay, float In, float Out)> Timing = () => (UiKnobs.TipDelay.V, UiKnobs.TipFadeIn.V, UiKnobs.TipFadeOut.V);
    /// <summary>Seconds that replace the player's dwell and fades for this tooltip alone; below 0 keeps the player's.</summary>
    public float DelayOverride = -1f, FadeInOverride = -1f, FadeOutOverride = -1f;
    public float Delay => DelayOverride >= 0f ? DelayOverride : Timing().Delay;
    private float FadeIn => FadeInOverride >= 0f ? FadeInOverride : UiMotion.ScaleSec(Timing().In);
    private float FadeOut => FadeOutOverride >= 0f ? FadeOutOverride : UiMotion.ScaleSec(Timing().Out);
    /// <summary>The marker text drawn beside a label.</summary>
    public const string Marker = "(?)";
    /// <summary>Marker alpha: faint, so it reads as an affordance, not a label.</summary>
    public const float MarkerAlpha = 0.45f;
    /// <summary>Widest text box before wrapping.</summary>
    public static float MaxW => 280f * Metrics.Scale;
    public static float Pad => 6f * Metrics.Scale;

    /// <summary>Time source; the self-check substitutes a fake clock. Stopwatch ticks.</summary>
    internal static Func<long> Clock = Stopwatch.GetTimestamp;

    private object? _key;
    private string _text = "";
    private float _x, _top, _bottom;
    private long _since, _leftAt;
    private float _leftAlpha;
    private bool _shownAtTick;

    /// <summary>What the pointer rests on, or null.</summary>
    public object? Key => _key;
    public string Text => _text;
    public bool Hovering => _key != null;
    /// <summary>True once the dwell has elapsed on the current key.</summary>
    public bool Visible => _key != null && Clock() - _since >= Ticks(Delay);
    /// <summary>The box's opacity now: 0 in the dwell, rising over the fade-in, falling over the fade-out after a leave.</summary>
    public float Alpha
    {
        get
        {
            long now = Clock();
            if (_key == null)
                return _leftAlpha <= 0f ? 0f : FadeOut <= 0f ? 0f : Math.Max(0f, _leftAlpha * (1f - (float)(now - _leftAt) / Ticks(FadeOut)));
            long t = now - _since - Ticks(Delay);
            return t < 0 ? 0f : FadeIn <= 0f ? 1f : Math.Min(1f, (float)t / Ticks(FadeIn));
        }
    }

    private static long Ticks(float sec) => (long)(sec * Stopwatch.Frequency);

    /// <summary>The pointer rests on <paramref name="key"/>'s marker: left edge <paramref name="x"/>, its row
    /// band <paramref name="top"/>..<paramref name="bottom"/> (the box hangs under the band, or sits above it
    /// when it would run past the draw's clamp). A new key restarts the dwell; the same key just tracks the
    /// anchor. Returns true when the key changed.</summary>
    public bool Hover(object key, string text, float x, float top, float bottom)
    {
        if (ReferenceEquals(key, _key)) { _x = x; _top = top; _bottom = bottom; return false; }
        float shown = Alpha;
        _x = x; _top = top; _bottom = bottom;
        _key = key; _text = text; _shownAtTick = false; _leftAlpha = 0f;
        _since = Clock() - (shown > 0f ? Ticks(Delay) + (long)(shown * Ticks(FadeIn)) : 0);
        return true;
    }

    /// <summary>What the pointer rests on is now <paramref name="key"/>, for an owner that swaps its content under a pointer that has not moved:
    /// the dwell and the fade carry on as they were. Does nothing unless something is hovered.</summary>
    public void Retarget(object key)
    {
        if (_key != null) _key = key;
    }

    /// <summary>The pointer left the anchor: a shown box fades out (<see cref="Cut"/> drops it at once). Returns true
    /// when something was being hovered.</summary>
    public bool Leave()
    {
        if (_key == null) return false;
        _leftAlpha = Alpha; _leftAt = Clock();
        _key = null; _shownAtTick = false;
        return true;
    }

    /// <summary>Hide now, no fade: a press, a closed window.</summary>
    public void Cut() { Leave(); _leftAlpha = 0f; }

    /// <summary>Per-frame poll for owners that rebuild on change: true exactly once, on the frame the dwell
    /// elapses and the text becomes due. Zero-alloc.</summary>
    public bool Tick()
    {
        if (_shownAtTick || !Visible) return false;
        _shownAtTick = true;
        return true;
    }

    /// <summary>Advance width of the marker in this face.</summary>
    public static float MarkerW(GlyphAtlas atlas) => UiText.Measure(atlas, Marker);

    /// <summary>Draw the faint marker with its left edge at <paramref name="x"/>.</summary>
    public static void DrawMarker(VertexBatch b, GlyphAtlas atlas, float x, float baseline, uint rgb)
        => UiText.Draw(b, atlas, Marker, x, baseline, rgb, float.MaxValue, MarkerAlpha);

    internal static void DrawMarker(VertexBatch b, GlyphAtlas atlas, float x, float baseline, ChromeCol col)
        => UiText.Draw(b, atlas, Marker, x, baseline, col, float.MaxValue, MarkerAlpha);

    /// <summary>Draw the text box using the active <see cref="Theme"/> (<see cref="PanelChrome.SubBg"/> and
    /// <see cref="PanelChrome.Tx"/>) and required <paramref name="skin"/> (pass <see cref="UiChrome.FlatOnly"/>
    /// only when deliberately flat-only). Zero-alloc.</summary>
    public void DrawThemed(VertexBatch b, GlyphAtlas atlas, Skin? skin,
                           float clampRight = float.MaxValue, float clampBottom = float.MaxValue,
                           float maxW = 0f, bool centered = false)
        => Draw(b, atlas, atlas.Ascent, PanelChrome.C(PanelChrome.SubBg), PanelChrome.Tx,
                clampRight, clampBottom, skin, maxW, centered);

    /// <summary>Draw the text box under the anchor at <see cref="Alpha"/>: word-wrapped to <paramref name="maxW"/>
    /// (default <see cref="MaxW"/>), kept left of <paramref name="clampRight"/>, flipped above the row past
    /// <paramref name="clampBottom"/>; <paramref name="baseDrop"/> is the baseline offset from a line's top. With
    /// <paramref name="skin"/> the box is the game's own window art over black -- NUI has no tooltip part.
    /// <paramref name="skin"/> is required (pass <see cref="UiChrome.FlatOnly"/> to deliberately opt out). Zero-alloc.</summary>
    public void Draw(VertexBatch b, GlyphAtlas atlas, float baseDrop,
                     (float r, float g, float b, float a) bg, uint textRgb,
                     float clampRight, float clampBottom, Skin? skin,
                     float maxW = 0f, bool centered = false)
        => Draw(b, atlas, baseDrop, bg, textRgb, 1f, clampRight, clampBottom, skin, maxW, centered);

    internal void Draw(VertexBatch b, GlyphAtlas atlas, float baseDrop,
                       (float r, float g, float b, float a) bg, ChromeCol text,
                       float clampRight, float clampBottom, Skin? skin,
                       float maxW = 0f, bool centered = false)
        => Draw(b, atlas, baseDrop, bg, text.Rgb, text.A, clampRight, clampBottom, skin, maxW, centered);

    private void Draw(VertexBatch b, GlyphAtlas atlas, float baseDrop,
                      (float r, float g, float b, float a) bg, uint textRgb, float textAlpha,
                      float clampRight, float clampBottom, Skin? skin, float maxW, bool centered)
    {
        float alpha = Alpha;
        if (alpha <= 0f || _text.Length == 0) return;
        float pad = Pad, lh = atlas.LineHeight;
        float limit = maxW > 0f ? maxW : MaxW;
        float wrapW = clampRight < float.MaxValue ? MathF.Min(limit, MathF.Max(40f, clampRight - 2f * pad)) : limit;
        int lines = 0; float widest = 0f;
        Wrap(atlas, _text, wrapW, null, 0f, 0f, 0f, 0, ref lines, ref widest);
        if (lines == 0) return;
        float w = widest + 2f * pad, h = lines * lh + 2f * pad;
        float x0 = _x, y0 = _bottom + 2f;
        if (y0 + h > clampBottom && _top - 2f - h >= 0f) y0 = _top - 2f - h;
        if (clampBottom < float.MaxValue && y0 + h > clampBottom) y0 = MathF.Max(0f, clampBottom - h);
        if (x0 + w > clampRight) x0 = clampRight - w;
        if (x0 < 0f) x0 = 0f;
        float bgOp = UiKnobs.TipOpacity.V;
        if (skin != null) skin.Draw(NativeChrome.Frame, x0 - 1f, y0 - 1f, x0 + w + 1f, y0 + h + 1f, NativeChrome.White(alpha * bgOp));
        else
        {
            PanelChrome.Outline(b, x0 - 1f, y0 - 1f, x0 + w + 1f, y0 + h + 1f, PanelChrome.Tx2, alpha);
            b.Rect(x0, y0, x0 + w, y0 + h, bg.r, bg.g, bg.b, bgOp * bg.a * alpha);
            PanelChrome.Bevel(b, x0 - 1f, y0 - 1f, x0 + w + 1f, y0 + h + 1f, raised: true, alpha * bgOp);
        }
        PanelChrome.DropShadowClamped(b, x0 - 1f, y0 - 1f, x0 + w + 1f, y0 + h + 1f, clampRight, clampBottom, alpha * bgOp, MathF.Max(3f, MathF.Round(4f * Metrics.Scale)));
        int drawn = 0; float _ = 0f;
        Wrap(atlas, _text, wrapW, b, x0 + pad, y0 + pad + baseDrop, lh, textRgb, ref drawn, ref _, alpha * textAlpha, widest, centered);
    }

    /// <summary>Greedy word wrap: one pass counts lines and the widest line (no batch), the same pass with a
    /// batch draws them. Honours hard breaks (<c>\n</c>, <c>\r</c>, <c>\r\n</c>) including empty lines, breaks soft
    /// wraps at spaces (a word wider than the box is cut at the box), and carries colour tokens across every break.</summary>
    private static void Wrap(GlyphAtlas atlas, string s, float maxW, VertexBatch? b, float x, float baseline, float lh,
                             uint rgb, ref int lines, ref float widest, float alpha = 1f, float boxW = 0f, bool centered = false)
    {
        var pen = new ColorTokens.Pen(stackalloc uint[ColorTokens.MaxDepth], rgb);
        float lineW = 0f, wordW = 0f;
        int lineStart = 0, wordStart = 0, i = 0;
        while (i < s.Length)
        {
            int token = ColorTokens.At(s, i, out _, out _);
            if (token > 0) { i += token; continue; }
            Rune.DecodeFromUtf16(s.AsSpan(i), out Rune ru, out int len);
            if (ru.Value is '\r' or '\n')
            {
                Emit(atlas, s, lineStart, i, b, x, baseline + lines * lh, ref pen, alpha, ref widest, lineW + wordW, boxW, centered);
                lines++;
                int next = i + len;
                if (ru.Value == '\r' && next < s.Length && s[next] == '\n') next++;
                lineStart = wordStart = next;
                lineW = wordW = 0f;
                i = next;
                continue;
            }
            float adv = atlas.AdvanceOf(ru);
            if (ru.Value == ' ')
            {
                lineW += wordW + adv; wordW = 0f; wordStart = i + len;
            }
            else
            {
                if (lineW + wordW + adv > maxW && lineW > 0f)
                {
                    Emit(atlas, s, lineStart, wordStart, b, x, baseline + lines * lh, ref pen, alpha, ref widest, lineW, boxW, centered);
                    lines++;
                    lineStart = wordStart; lineW = 0f;
                }
                else if (lineW + wordW + adv > maxW)
                {
                    Emit(atlas, s, lineStart, i, b, x, baseline + lines * lh, ref pen, alpha, ref widest, wordW, boxW, centered);
                    lines++;
                    lineStart = i; wordStart = i; wordW = 0f;
                }
                wordW += adv;
            }
            i += len;
        }
        if (i > lineStart)
        {
            Emit(atlas, s, lineStart, i, b, x, baseline + lines * lh, ref pen, alpha, ref widest, lineW + wordW, boxW, centered);
            lines++;
        }
    }

    private static void Emit(GlyphAtlas atlas, string s, int from, int to, VertexBatch? b, float x, float baseline,
                             ref ColorTokens.Pen pen, float a, ref float widest, float w, float boxW, bool centered)
    {
        while (to > from && s[to - 1] == ' ') { w -= atlas.SpaceAdvance; to--; }
        if (w < 0f) w = 0f;
        if (w > widest) widest = w;
        if (b == null) return;
        float px = centered ? x + (boxW - w) * 0.5f : x;
        float py = MathF.Round(baseline);
        int i = from;
        while (i < to)
        {
            int token = pen.Step(s, i);
            if (token > 0) { i += token; continue; }
            Rune.DecodeFromUtf16(s.AsSpan(i, to - i), out Rune ru, out int used);
            i += used;
            uint c = pen.Rgb;
            if (atlas.TryGet(ru.Value, out Glyph gl))
            {
                b.Glyph(gl, MathF.Round(px), py, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, a);
                px += gl.Advance;
            }
            else px += atlas.AdvanceOf(ru);
        }
    }

    /// <summary>Off-device proof against hand-worked times (dwell 0.5 s, fade in 0.2 s, out 0.4 s, a fake clock): the
    /// dwell, the fade ramps, a neighbour skipping the dwell, Leave's fade-out and Cut, and a zero-alloc wrapped draw.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        long now = 0, f = Stopwatch.Frequency;
        Func<long> real = Clock;
        var realTiming = Timing;
        float savedScale = Metrics.Scale;
        string savedMotion = UiKnobs.MotionKnob.V;
        UiKnobs.MotionKnob.SetTransient(UiMotion.Full);
        Clock = () => now;
        Timing = () => (0.5f, 0.2f, 0.4f);
        long delay = f / 2, full = delay + f / 5;
        static bool Near(float v, float want) => Math.Abs(v - want) < 0.01f;
        try
        {
            var t = new Tooltip();
            object a = new object(), bKey = new object(), c = new object();
            check.Expect(!t.Hovering && !t.Visible && !t.Tick() && t.Alpha == 0f, "idle: nothing hovered, nothing due");
            check.Expect(t.Hover(a, "Help A", 10f, 20f, 40f) && t.Hovering && !t.Visible, "hover starts the dwell, not yet visible");
            check.Expect(!t.Hover(a, "Help A", 12f, 20f, 40f), "same key: no change reported");
            now = delay - 1;
            check.Expect(!t.Visible && !t.Tick() && t.Alpha == 0f, "just under the dwell: still hidden");
            now = delay;
            check.Expect(t.Visible && t.Tick() && !t.Tick(), "at the dwell: visible, Tick fires exactly once");
            now = delay + f / 10;
            check.Expect(Near(t.Alpha, 0.5f), $"half way through the 0.2 s fade-in: alpha 0.5 ({t.Alpha})");
            now = full;
            check.Expect(t.Alpha == 1f, "the fade-in done: opaque");
            check.Expect(t.Hover(bKey, "Help B", 0f, 0f, 20f) && t.Visible && t.Alpha == 1f && t.Text == "Help B", "a neighbour while one shows: no dwell, no fade");
            check.Expect(t.Leave() && !t.Hovering && !t.Visible && t.Alpha == 1f && !t.Leave(), "Leave clears the key once; the box starts its fade-out");
            now += f / 5;
            check.Expect(Near(t.Alpha, 0.5f), $"half way through the 0.4 s fade-out: alpha 0.5 ({t.Alpha})");
            now += f / 5;
            check.Expect(t.Alpha == 0f, "the fade-out done: gone");
            check.Expect(t.Hover(c, "Help C", 0f, 0f, 20f) && !t.Visible, "after the fade-out a new key waits the dwell again");
            now += full;
            t.Cut();
            check.Expect(t.Alpha == 0f && !t.Hovering, "Cut hides at once");

            // Wrap + zero-alloc draw.
            var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15, SpaceAdvance = 4f };
            atlas.SetTestGlyph(' ', 4f);
            for (char ch = 'a'; ch <= 'z'; ch++) atlas.SetTestGlyph(ch, 10f);
            var vb = new VertexBatch(atlas.SolidU, atlas.SolidV);
            string help = "the quick brown fox jumps over the lazy dog again and again until the box wraps it";
            t.Hover(a, help, 100f, 100f, 120f); now += full;
            check.Expect(t.Visible, "visible for the draw");
            int lines = 0; float widest = 0f;
            Wrap(atlas, help, MaxW, null, 0f, 0f, 0f, 0, ref lines, ref widest);
            check.Expect(lines >= 3 && widest <= MaxW, $"the help wraps into several lines within MaxW (lines={lines}, widest={widest})");
            t.Draw(vb, atlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, float.MaxValue, UiChrome.FlatOnly);
            check.Expect(vb.VertexCount >= 12, "the draw emitted the box");
            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++) { vb.Clear(); t.Draw(vb, atlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, float.MaxValue, UiChrome.FlatOnly); }
            long deltaB = GC.GetAllocatedBytesForCurrentThread() - before;
            check.Expect(deltaB == 0, $"100 tooltip draws allocate nothing ({deltaB} bytes)");
            // Clamp: a box anchored at the right edge slides left to stay on-screen; one at the bottom flips above its row.
            t.Hover(bKey, "abc", 1990f, 10f, 30f); now += full;
            vb.Clear(); t.Draw(vb, atlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, float.MaxValue, UiChrome.FlatOnly);
            float[] v = vb.ToArray();
            check.Expect(vb.VertexCount > 0 && v[0] >= 0f && v[1 * VertexBatch.Floats] <= 2000f + 1.01f, "clamped draw stays left of the right edge");
            t.Hover(a, "abc", 100f, 980f, 1000f); now += full;
            vb.Clear(); t.Draw(vb, atlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, 1000f, UiChrome.FlatOnly);
            v = vb.ToArray();
            check.Expect(vb.VertexCount > 0 && v[1] < 980f, "a box past the bottom clamp flips above its row");

            // Translucent bg: interior quad carries 0.98 * bg.a, and the frame uses 4 border strips rather than a full fill behind it.
            t.Hover(c, "abc", 100f, 10f, 30f); now += full;
            vb.Clear(); t.Draw(vb, atlas, 15f, (0.1f, 0.2f, 0.3f, 0.5f), 0xFFFFFF, 2000f, 1000f, UiChrome.FlatOnly);
            float iw = 30f + 2f * Pad, ih = atlas.LineHeight + 2f * Pad;
            int bodyQuads = 0, outerFillQuads = 0; float bodyAlpha = -1f;
            foreach (QuadVerts q in System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(vb.AsSpan()))
            {
                float qx0 = q[0].X, qy0 = q[0].Y, qx1 = q[2].X, qy1 = q[2].Y;
                if (MathF.Abs(qx0 - 100f) < 0.01f && MathF.Abs(qy0 - 32f) < 0.01f
                    && MathF.Abs(qx1 - (100f + iw)) < 0.01f && MathF.Abs(qy1 - (32f + ih)) < 0.01f)
                { bodyQuads++; bodyAlpha = q[0].A; }
                if (MathF.Abs(qx0 - 99f) < 0.01f && MathF.Abs(qy0 - 31f) < 0.01f
                    && MathF.Abs(qx1 - (101f + iw)) < 0.01f && MathF.Abs(qy1 - (33f + ih)) < 0.01f)
                    outerFillQuads++;
            }
            check.Expect(bodyQuads == 1 && MathF.Abs(bodyAlpha - 0.98f * 0.5f) < 1e-4f && outerFillQuads == 0,
                         "translucent tooltip scales interior alpha by bg.a without a full-interior frame rect behind it");

            // At scale 3x in a narrow viewport, wrap width and both axes clamp inside [0, clampRight] x [0, clampBottom].
            Metrics.Scale = 3f;
            t.Hover(c, help, 420f, 190f, 210f); now += full;
            vb.Clear(); t.Draw(vb, atlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 500f, 400f, UiChrome.FlatOnly);
            v = vb.ToArray();
            bool inside = vb.VertexCount > 0;
            for (int i = 0; i < vb.VertexCount; i++)
            {
                float vx = v[i * VertexBatch.Floats], vy = v[i * VertexBatch.Floats + 1];
                if (vx < -1.01f || vx > 501.01f || vy < -1.01f || vy > 401.01f) { inside = false; break; }
            }
            check.Expect(inside, "at scale 3x a narrow viewport clamps wrap width and bottom edge cleanly");

            // Hard breaks (\n, \r\n), empty lines, trailing space trimming, colour carry-over, centered alignment, zero-alloc draw.
            Metrics.Scale = 1f;
            var boxAtlas = new GlyphAtlas { LineHeight = 20, Ascent = 15, SpaceAdvance = 4f };
            boxAtlas.SetTestGlyph(' ', 4f);
            for (char ch = 'a'; ch <= 'z'; ch++) boxAtlas.SetTestGlyph(ch, 10f, 8, 12);
            int ml = 0; float mw = 0f;
            Wrap(boxAtlas, "ab   \n\ncd\r\nef", MaxW, null, 0f, 0f, 0f, 0, ref ml, ref mw);
            check.Expect(ml == 4 && Near(mw, 20f),
                $"hard breaks (LF + CRLF), empty middle line, and trailing space trim (lines={ml}, widest={mw})");

            // Colour carries across both a hard \n break and a soft wrap.
            string colText = "<c\u00ff\u0020\u0040>aa bb\ncc dd</c> ee";
            var colVb = new VertexBatch(boxAtlas.SolidU, boxAtlas.SolidV);
            t.Hover(a, colText, 100f, 10f, 30f); now += full;
            t.Draw(colVb, boxAtlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0x112233, 2000f, 1000f, UiChrome.FlatOnly, maxW: 30f);
            int colouredGlyphs = 0, defaultGlyphs = 0;
            foreach (QuadVerts q in System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(colVb.AsSpan()))
            {
                if (q[0].U == q[2].U && q[0].V == q[2].V) continue;
                if (Near(q[0].R, 1f) && Near(q[0].G, 0x20 / 255f) && Near(q[0].B, 0x40 / 255f)) colouredGlyphs++;
                else if (Near(q[0].R, 0x11 / 255f) && Near(q[0].G, 0x22 / 255f) && Near(q[0].B, 0x33 / 255f)) defaultGlyphs++;
            }
            check.Expect(colouredGlyphs == 8 && defaultGlyphs == 2,
                $"colour carries across soft wrap and hard newline, then closes (coloured={colouredGlyphs}, default={defaultGlyphs})");

            // Centered lines: "abcd" (40px) widest, "ef" (20px) shifted right by 10px relative to x0 + Pad.
            string cenText = "abcd\nef";
            t.Hover(bKey, cenText, 100f, 10f, 30f); now += full;
            colVb.Clear();
            t.Draw(colVb, boxAtlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, 1000f, UiChrome.FlatOnly, centered: true);
            float line0X = -1f, line1X = -1f;
            foreach (QuadVerts q in System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(colVb.AsSpan()))
            {
                if (q[0].U == q[2].U && q[0].V == q[2].V) continue;
                if (line0X < 0f) line0X = q[0].X;
                else if (q[0].Y > 32f + Pad + 15f) { line1X = q[0].X; break; }
            }
            check.Expect(Near(line0X, 100f + Pad) && Near(line1X, 100f + Pad + 10f),
                $"centered shorter line shifts by (widest-w)/2 (line0X={line0X}, line1X={line1X})");

            string multiCol = "<c\u0081\u0090\u009d>long title line</c>\nshort\n\n<c\u0020\u00cc\u00ff>detail line wrapping across</c>";
            t.Hover(c, multiCol, 100f, 10f, 30f); now += full;
            colVb.Clear();
            t.Draw(colVb, boxAtlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, 1000f, UiChrome.FlatOnly, maxW: 120f, centered: true);
            long beforeMulti = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                colVb.Clear();
                t.Draw(colVb, boxAtlas, 15f, (0.1f, 0.1f, 0.1f, 1f), 0xFFFFFF, 2000f, 1000f, UiChrome.FlatOnly, maxW: 120f, centered: true);
            }
            long deltaMulti = GC.GetAllocatedBytesForCurrentThread() - beforeMulti;
            check.Expect(deltaMulti == 0, $"100 multi-line coloured centered tooltip draws allocate nothing ({deltaMulti} bytes)");
            t.Leave();
        }
        finally { Clock = real; Timing = realTiming; Metrics.Scale = savedScale; UiKnobs.MotionKnob.SetTransient(savedMotion); }

        log.Info(check.Ok ? "Tooltip.SelfCheck: passed" : "Tooltip.SelfCheck: FAILED");
    }
}
