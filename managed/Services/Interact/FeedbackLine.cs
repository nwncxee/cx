using System;
using System.Diagnostics;
using System.Threading;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Interact;

/// <summary>The line an Interact press shows when nothing qualifies: red text at the top centre that holds, then fades.
/// A new line takes the old one's place and restarts the hold. Baked once per change; the draw allocates nothing.</summary>
internal static class FeedbackLine
{
    /// <summary>The line on screen, set on the input thread and drawn on the present thread.</summary>
    private sealed class LineState
    {
        internal readonly VertexBatch Batch = new(0f, 0f);
        internal string? Text;
        /// <summary>The Stopwatch timestamp of the press that showed <see cref="Text"/>; 0 while nothing shows.</summary>
        internal long ShownAt;
        internal string? BakedText;
        internal float BakedW, BakedScale, HeldPx;
        internal int BakedEpoch = -1;
    }

    private static readonly LineState S = new();
    private const string FaceOwner = "interact";

    /// <summary>Seconds the line holds at full strength, then the seconds it fades over.</summary>
    internal const float Hold = 2.5f, Fade = 0.6f;
    /// <summary>The text size, the box's top and height and the shadow's offset, at GUI scale 1.</summary>
    private const float Px = 24f, Top = 250f, BoxH = 44f, Shadow = 1f;
    private const uint FaceRgb = 0xFF3030;   // not-an-offset: a colour
    /// <summary>The game's main text face, the family name fnt_maintext.ttf in the base game's data holds; the default
    /// typeface when this install has no such face.</summary>
    private const string Typeface = "NWN_Main_Text";

    private static float ScaledPx(float scale)
        => MathF.Round(Math.Clamp(Px * scale, TextRig.MinFontPx, TextRig.AtlasMaxPx));

    private static void EnsureFace(float px)
    {
        if (px == S.HeldPx) return;
        if (S.HeldPx > 0f) TextRig.ReleaseFace(Typeface, S.HeldPx, FaceOwner);
        S.HeldPx = px;
        TextRig.Face(Typeface, px, FaceOwner);
    }

    /// <summary>Puts the line's window in the UI layer and asks for its face. Cold: service start.</summary>
    internal static void Register()
    {
        new Window(0, 0, 0, 0) { Focusable = false, DrawContent = Draw };
        EnsureFace(ScaledPx(Metrics.Scale));
    }

    /// <summary>Shows <paramref name="text"/> from now, in place of any line still up. Cold: a press.</summary>
    internal static void Show(string text)
    {
        float px = ScaledPx(Metrics.Scale);
        EnsureFace(px);
        if (TextRig.BakedFace(Typeface, px) == null) TextRig.Face(Typeface, px, FaceOwner);
        Volatile.Write(ref S.Text, text);
        Volatile.Write(ref S.ShownAt, Stopwatch.GetTimestamp());
    }

    /// <summary>The line's strength <paramref name="age"/> seconds after its press: 1 through the hold, then down to 0.</summary>
    internal static float Alpha(float age) => age < Hold ? 1f : age >= Hold + Fade ? 0f : 1f - (age - Hold) / Fade;

    /// <summary>Per-frame draw (present thread, hot).</summary>
    private static void Draw()
    {
        long at = Volatile.Read(ref S.ShownAt);
        if (at == 0 || !GameGate.InGame) return;
        float a = Alpha((float)Stopwatch.GetElapsedTime(at).TotalSeconds);
        if (a <= 0f) { Interlocked.CompareExchange(ref S.ShownAt, 0, at); return; }
        string? text = Volatile.Read(ref S.Text);
        float w = TextRig.ViewportW, scale = Metrics.Scale;
        GlyphAtlas? atlas = TextRig.BakedFace(Typeface, ScaledPx(scale)) ?? TextRig.Atlas;
        if (text == null || atlas == null || w <= 0f) return;
        if (!ReferenceEquals(text, S.BakedText) || w != S.BakedW || scale != S.BakedScale || TextRig.AtlasEpoch != S.BakedEpoch)
            Bake(atlas, text, w, scale);
        TextRig.DrawBatch(S.Batch.AsSpan(), S.Batch.VertexCount, a);
    }

    /// <summary>Centres <paramref name="text"/> in the box, a black copy one shadow step down and right under the red.</summary>
    private static void Bake(GlyphAtlas atlas, string text, float w, float scale)
    {
        S.BakedText = text; S.BakedW = w; S.BakedScale = scale; S.BakedEpoch = TextRig.AtlasEpoch;
        S.Batch.Reset(atlas.SolidU, atlas.SolidV);
        float x0 = (w - UiText.Measure(atlas, text)) * 0.5f, off = Shadow * scale;
        float top = TextRig.ViewportH > 0 ? MathF.Min(Top * scale, TextRig.ViewportH * 0.30f) : Top * scale;
        float baseline = MathF.Max(atlas.Ascent, top + (BoxH * scale - atlas.LineHeight) * 0.5f + atlas.Ascent);
        Run(atlas, text, x0 + off, baseline + off, shadow: true);
        Run(atlas, text, x0, baseline, shadow: false);
    }

    /// <summary>One pass of the line: the shadow all black, the face red under its colour tokens.</summary>
    private static void Run(GlyphAtlas atlas, string text, float x, float baseline, bool shadow)
    {
        var pen = new ColorTokens.Pen(stackalloc uint[ColorTokens.MaxDepth], FaceRgb);
        int i = 0;
        while (i < text.Length)
        {
            int token = pen.Step(text, i);
            if (token > 0) { i += token; continue; }
            System.Text.Rune.DecodeFromUtf16(text.AsSpan(i), out System.Text.Rune ru, out int used);
            i += used;
            uint c = shadow ? 0u : pen.Rgb;
            if (atlas.TryGet(ru.Value, out Glyph gl))
            {
                S.Batch.Glyph(gl, x, baseline, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, 1f);
                x += gl.Advance;
            }
            else x += atlas.AdvanceOf(ru);
        }
    }
}
