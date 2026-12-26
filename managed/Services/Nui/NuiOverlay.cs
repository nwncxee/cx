using System;
using System.Collections.Generic;
using System.Text;
using System.Threading;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>
/// What a server lays over its NUI elements, by their JSON id: timers (<c>timer.&lt;id&gt;</c>), flipbooks and flashes
/// (<c>flip.&lt;id&gt;</c>), live filters (<c>filter.&lt;input id&gt;</c>), the press opt-out (<c>press.&lt;id&gt;</c>) and the
/// text fields that wrap by CX's rows (<c>wrap.&lt;id&gt;</c>, <c>cx_host::services::nui::text_wrap</c>).
/// <c>cx_host::services::nui::overlay</c> reads the values, finds the elements and says what to draw; this registers the
/// keys and draws it, above the NUI and below CX's own windows. Form: <c>docs/ui-policy-contract.md</c>.
/// </summary>
internal static partial class NuiOverlay
{
    /// <summary>The families as <c>cx_host::services::nui::overlay</c> numbers them.</summary>
    private const uint Timer = 0, Flip = 1, Filter = 2, Press = 3, Wrap = 4;

    /// <summary>The room for a frame's operations, and what it grows to when a frame fills it.</summary>
    private const int FirstOps = 512, MaxOps = 4096;
    private const int TextCap = 96;
    /// <summary>A timer's text at size 1, before the game's UI scale.</summary>
    private const float TextPx = 16f;
    /// <summary>Between a text and the element's edge it stands at, before the game's UI scale.</summary>
    private const float TextPad = 2f;
    /// <summary>The most text sizes baked for overlays; a text of one more size draws in the UI's own.</summary>
    private const int MaxFaces = 8;
    private const int MaxNames = 1024;
    private const string FaceOwner = "nuioverlay";

    private sealed class OverlayState
    {
        public RustNuiOverlayOp[]? Ops;
        public VertexBatch? Batch, Image;
        /// <summary>The faces asked for, by size, and the UI scale they were asked at.</summary>
        public readonly List<float> Faces = new();
        public float FaceScale;
        /// <summary>The texture names drawn so far, so a frame's name becomes a string once.</summary>
        public readonly HashSet<string> Names = new(StringComparer.Ordinal);
    }
    private static readonly OverlayState _s = new();

    internal static void Init()
    {
        Own(Timer, "timer.", "timers");
        Own(Flip, "flip.", "flipbooks");
        Own(Filter, "filter.", "filters");
        Own(Press, "press.", "press opt-outs");
        Own(Wrap, "wrap.", "wrapped fields");
        Capabilities.Register("timer", 1, static () => Live);
        Capabilities.Register("flipbook", 1, static () => Live);
        Capabilities.Register("filter", 1, static () => Live && NuiColorHooks.Armed);
        Capabilities.Register("press", 1, static () => Live);
        Capabilities.Register("textwrap", 1, static () => Live && NuiColorHooks.Armed && RustHost.NuiTextWrapArmed());
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
    }

    private static bool Live => NuiKnobs.Enabled.V && NuiHitTest.Armed;

    private static void Own(uint family, string prefix, string what)
        => ServerPolicy.Handle(prefix, (key, value) =>
        {
            string? why = RustHost.NuiOverlaySet(family, key.Trim(), value);
            if (why == null) return true;
            PolicyRefusals.Add(RefusalKind.Property, prefix + key.Trim(), value, why);
            return false;
        }, released => RustHost.NuiOverlayRelease(family, prefix, released),
        () => $"{what}: {RustHost.NuiOverlayCount(family)} key(s)");

    /// <summary>Has a filter faded the element out? It takes no hover card then.</summary>
    internal static bool Faded(in NuiHit hit) => RustHost.NuiOverlayFaded(hit.Element);

    /// <summary>May a press on <paramref name="hit"/> be shown and heard? <c>press.&lt;id&gt;</c> decides, else
    /// <c>nui.&lt;window id&gt;.press</c>.</summary>
    internal static bool PressAllowed(in NuiHit hit)
    {
        Span<byte> buf = stackalloc byte[TextCap];
        ReadOnlySpan<byte> window = buf[..RustHost.NuiHitWindowId(hit.Window, buf)];
        int own = RustHost.NuiOverlayPress(window, hit.Token());
        if (own >= 0) return own != 0;
        return window.IsEmpty || ServerPolicy.Bool($"nui.{Encoding.UTF8.GetString(window)}.press", true);
    }

    /// <summary>Draws the overlays of the frame just built. Runs in the window above the NUI; allocation-free once every text
    /// size and texture name was seen and the buffer holds the fullest frame.</summary>
    internal static void Draw()
    {
        if (RustHost.NuiOverlayCount(Timer) == 0 && RustHost.NuiOverlayCount(Flip) == 0) return;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || !TextRig.Ready) return;
        RustNuiOverlayOp[] ops = _s.Ops ??= new RustNuiOverlayOp[FirstOps];
        int n = RustHost.NuiOverlayOps(ops, UiMotion.Enabled);
        while (n == ops.Length && n < MaxOps)
        {
            _s.Ops = ops = new RustNuiOverlayOp[n * 2];
            n = RustHost.NuiOverlayOps(ops, UiMotion.Enabled);
        }
        VertexBatch b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        for (int i = 0; i < n; i++)
        {
            ref readonly RustNuiOverlayOp op = ref ops[i];
            if (i > 0 && !SameClip(in op, in ops[i - 1])) Flush(b, in ops[i - 1]);
            if (op.Kind == RustNuiOverlayOp.Image)
            {
                Flush(b, in op);
                DrawImage(in op);
            }
            else Emit(b, in op, atlas);
        }
        if (n > 0) Flush(b, in ops[n - 1]);
    }

    private static bool SameClip(in RustNuiOverlayOp a, in RustNuiOverlayOp b)
        => a.ClipX0 == b.ClipX0 && a.ClipY0 == b.ClipY0 && a.ClipX1 == b.ClipX1 && a.ClipY1 == b.ClipY1;

    private static void Flush(VertexBatch b, in RustNuiOverlayOp at)
    {
        if (b.VertexCount == 0) return;
        Clip(in at, out int x, out int y, out int w, out int h);
        if (w > 0 && h > 0) TextRig.DrawBatch(b.AsSpan(), b.VertexCount, clip: true, cx: x, cy: y, cw: w, ch: h);
        b.Clear();
    }

    private static void Clip(in RustNuiOverlayOp op, out int x, out int y, out int w, out int h)
    {
        x = (int)MathF.Round(op.ClipX0);
        y = (int)MathF.Round(op.ClipY0);
        w = (int)MathF.Round(op.ClipX1) - x;
        h = (int)MathF.Round(op.ClipY1) - y;
    }

    private static ChromeCol ColorOf(in RustNuiOverlayOp op)
        => new(op.Role == 0 ? op.Color : Theme.Rgba((Role)(op.Role - 1), (byte)op.Color));

    /// <summary>A fill, a sweep or a text into <paramref name="b"/>.</summary>
    internal static void Emit(VertexBatch b, in RustNuiOverlayOp op, GlyphAtlas ui)
    {
        ChromeCol col = ColorOf(in op);
        float a = col.A * op.Alpha;
        if (a <= 0f) return;
        float r = ((col.Rgb >> 16) & 0xFF) / 255f, g = ((col.Rgb >> 8) & 0xFF) / 255f, bl = (col.Rgb & 0xFF) / 255f;
        switch (op.Kind)
        {
            case RustNuiOverlayOp.Fill:
                b.Rect(op.X0, op.Y0, op.X1, op.Y1, r, g, bl, a);
                break;
            case RustNuiOverlayOp.Fan:
                (float cx, float cy) = op.Point(0);
                for (int i = 2; i < op.Count; i++)
                {
                    (float px, float py) = op.Point(i - 1);
                    (float qx, float qy) = op.Point(i);
                    b.Tri(cx, cy, px, py, qx, qy, r, g, bl, a);
                }
                break;
            case RustNuiOverlayOp.Text:
                Span<char> buf = stackalloc char[TextCap];
                ReadOnlySpan<char> text = op.Chars(buf);
                GlyphAtlas face = FaceAt(op.Size) ?? ui;
                float pad = TextPad * Metrics.GameUiScale;
                float w = UiText.MeasureTyped(face, text);
                (float x, float y) = Place(op.Place, op.X0 + pad, op.Y0 + pad, op.X1 - pad, op.Y1 - pad, w, face.LineHeight);
                b.ShadowAlpha = op.Shadow != 0 ? 0.85f : 0f;
                UiText.DrawTyped(b, face, text, x, y + face.Ascent, col.Rgb, float.MaxValue, a);
                b.ShadowAlpha = 0f;
                break;
        }
    }

    /// <summary>Where a text of <paramref name="w"/> by <paramref name="h"/> starts in a box, by
    /// <c>cx_core::nui::timers::Place</c>.</summary>
    internal static (float X, float Y) Place(uint place, float x0, float y0, float x1, float y1, float w, float h)
    {
        float x = place switch { 3 or 5 or 7 => x0, 4 or 6 or 8 => x1 - w, _ => (x0 + x1 - w) * 0.5f };
        float y = place switch { 1 or 5 or 6 => y0, 2 or 7 or 8 => y1 - h, _ => (y0 + y1 - h) * 0.5f };
        return (x, y);
    }

    /// <summary>The UI typeface at a text's size, or null until it is baked, which the thread pool does.</summary>
    private static GlyphAtlas? FaceAt(float size)
    {
        float scale = Metrics.GameUiScale;
        if (_s.FaceScale != scale)
        {
            foreach (float old in _s.Faces) TextRig.ReleaseFace(old, FaceOwner);
            _s.Faces.Clear();
            _s.FaceScale = scale;
        }
        float px = MathF.Round(Math.Clamp(TextPx * size * scale, TextRig.MinFontPx, TextRig.AtlasMaxPx));
        if (!_s.Faces.Contains(px) && _s.Faces.Count < MaxFaces)
        {
            _s.Faces.Add(px);
            ThreadPool.QueueUserWorkItem(static p => TextRig.Face(p, FaceOwner), px, preferLocal: false);
        }
        return TextRig.BakedFace(px);
    }

    private static void DrawImage(in RustNuiOverlayOp op)
    {
        Span<char> buf = stackalloc char[TextCap];
        ReadOnlySpan<char> chars = op.Chars(buf);
        if (!_s.Names.GetAlternateLookup<ReadOnlySpan<char>>().TryGetValue(chars, out string? name))
        {
            if (_s.Names.Count >= MaxNames) _s.Names.Clear();
            name = chars.ToString();
            _s.Names.Add(name);
        }
        int tid = TextRig.ResolveTextureTid(name);
        if (tid == 0) return;
        ChromeCol tint = ColorOf(in op);
        VertexBatch b = _s.Image ??= new VertexBatch(0f, 0f);
        b.Clear();
        b.Tex(op.X0, op.Y0, op.X1, op.Y1, 0f, 1f, 1f, 0f,
              ((tint.Rgb >> 16) & 0xFF) / 255f, ((tint.Rgb >> 8) & 0xFF) / 255f, (tint.Rgb & 0xFF) / 255f, tint.A * op.Alpha);
        Clip(in op, out int x, out int y, out int w, out int h);
        if (w > 0 && h > 0) TextRig.DrawSkin(tid, b.AsSpan(), b.VertexCount, clip: true, cx: x, cy: y, cw: w, ch: h);
    }
}
