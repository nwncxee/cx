using System;
using System.Text;
using System.Text.Unicode;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Quickbar;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Drawing pieces the CX HUD panels share (the action queue, the active effects): decoding a Rust snapshot's
/// UTF-8 text into a reused char buffer, short duration strings, ellipsized text, the backdrop, the icon placeholder
/// tile, progress bars and the drag grip. Zero-alloc except <see cref="ResrefCache.Get"/> on a miss.</summary>
internal static class HudPanelDraw
{
    /// <summary>The ellipsis a cut label ends in (the glyph atlas carries it).</summary>
    internal const char Ellipsis = '…';
    private static readonly char[] EllipsisText = { Ellipsis };

    /// <summary>The UTF-8 run at <paramref name="off"/>/<paramref name="len"/> of <paramref name="buf"/> as UTF-16 in
    /// <paramref name="dst"/>; returns the chars written (0 for an empty or out-of-range span, a cut tail when
    /// <paramref name="dst"/> is short).</summary>
    internal static int Decode(ReadOnlySpan<byte> buf, uint off, uint len, Span<char> dst)
    {
        if (len == 0 || off > (uint)buf.Length || len > (uint)buf.Length - off) return 0;
        Utf8.ToUtf16(buf.Slice((int)off, (int)len), dst, out _, out int written, replaceInvalidSequences: true);
        return written;
    }

    /// <summary>The UTF-8 run as bytes, or empty when out of range.</summary>
    internal static ReadOnlySpan<byte> Bytes(ReadOnlySpan<byte> buf, uint off, uint len)
        => len == 0 || off > (uint)buf.Length || len > (uint)buf.Length - off ? default : buf.Slice((int)off, (int)len);

    /// <summary>Writes <paramref name="s"/> at <paramref name="at"/>; returns the new end (cut at the buffer's end).</summary>
    internal static int Put(Span<char> dst, int at, ReadOnlySpan<char> s)
    {
        int n = Math.Min(s.Length, dst.Length - at);
        if (n <= 0) return at;
        s[..n].CopyTo(dst[at..]);
        return at + n;
    }

    internal static int Put(Span<char> dst, int at, uint v)
        => at < dst.Length && v.TryFormat(dst[at..], out int n) ? at + n : at;

    /// <summary>A short duration: "4.2s" under ten seconds, "42s" under a minute, "3:05" under an hour, then "1h05m".</summary>
    internal static int Duration(Span<char> dst, int at, uint ms)
    {
        uint s = ms / 1000;
        if (s < 10)
        {
            at = Put(dst, at, s);
            at = Put(dst, at, ".");
            at = Put(dst, at, ms / 100 % 10);
            return Put(dst, at, "s");
        }
        if (s < 60) return Put(dst, Put(dst, at, s), "s");
        if (s < 3600)
        {
            at = Put(dst, at, s / 60);
            at = Put(dst, at, ":");
            if (s % 60 < 10) at = Put(dst, at, "0");
            return Put(dst, at, s % 60);
        }
        at = Put(dst, at, s / 3600);
        at = Put(dst, at, "h");
        if (s / 60 % 60 < 10) at = Put(dst, at, "0");
        at = Put(dst, at, s / 60 % 60);
        return Put(dst, at, "m");
    }

    /// <summary>The snapshot text buffer for the next frame: <paramref name="buf"/> while it held everything, else a
    /// buffer at least <paramref name="need"/> bytes and twice the old size, so a long text grows it once.</summary>
    internal static byte[] Grown(byte[] buf, uint need)
        => need <= (uint)buf.Length ? buf : new byte[Math.Max((int)Math.Min(need, (uint)int.MaxValue / 2), buf.Length * 2)];

    /// <summary>The same duration appended to a builder (tooltips).</summary>
    internal static StringBuilder Duration(StringBuilder sb, uint ms)
    {
        Span<char> tmp = stackalloc char[16];
        return sb.Append(tmp[..Duration(tmp, 0, ms)]);
    }

    /// <summary>Draw <paramref name="s"/> left-aligned from <paramref name="x"/>, cut with an ellipsis to fit
    /// <paramref name="maxW"/>. Returns the pen x it ended at.</summary>
    internal static float DrawFit(VertexBatch b, GlyphAtlas atlas, ReadOnlySpan<char> s, float x, float baseline,
                                  float maxW, ChromeCol col, float alpha)
    {
        if (s.IsEmpty || maxW <= 0f) return x;
        if (UiText.Measure(atlas, s) <= maxW) return UiText.DrawTyped(b, atlas, s, x, baseline, col, float.MaxValue, alpha);
        float ell = UiText.Measure(atlas, EllipsisText);
        int lo = 0, hi = s.Length;
        while (lo < hi)
        {
            int mid = (lo + hi + 1) / 2;
            if (UiText.Measure(atlas, s[..mid]) + ell <= maxW) lo = mid; else hi = mid - 1;
        }
        float pen = UiText.DrawTyped(b, atlas, s[..lo], x, baseline, col, float.MaxValue, alpha);
        return UiText.DrawTyped(b, atlas, EllipsisText, pen, baseline, col, float.MaxValue, alpha);
    }

    /// <summary>Draw <paramref name="s"/> right-aligned to <paramref name="right"/>; returns its left edge.</summary>
    internal static float DrawRight(VertexBatch b, GlyphAtlas atlas, ReadOnlySpan<char> s, float right, float baseline,
                                    ChromeCol col, float alpha)
    {
        if (s.IsEmpty) return right;
        float x = right - UiText.Measure(atlas, s);
        UiText.DrawTyped(b, atlas, s, x, baseline, col, float.MaxValue, alpha);
        return x;
    }

    /// <summary>The <c>backdrop</c> knob: 0 none, 1 a faint wash, 2 the themed panel (skin art under the native look).</summary>
    internal static void Backdrop(VertexBatch b, Skin? skin, int kind, float x0, float y0, float x1, float y1, float alpha)
    {
        if (alpha <= 0f) return;
        if (kind == 1)
        {
            Fill(b, x0, y0, x1, y1, PanelBg, 0.42f * alpha);
            Outline(b, x0, y0, x1, y1, Border, 0.30f * alpha);
        }
        else if (kind >= 2) UiChrome.Panel(b, skin, x0, y0, x1, y1, alpha);
    }

    /// <summary>The tile under an icon: list ground, a raised bevel and the frame line. With no icon it also carries
    /// the first letter of <paramref name="name"/> so the slot still says what it is.</summary>
    internal static void Tile(VertexBatch b, GlyphAtlas atlas, float x0, float y0, float x1, float y1, float alpha,
                              bool placeholder, ReadOnlySpan<char> name)
    {
        Fill(b, x0, y0, x1, y1, ListBg, 0.85f * alpha);
        Bevel(b, x0, y0, x1, y1, raised: true, 0.8f * alpha);
        Outline(b, x0, y0, x1, y1, Frame, 0.9f * alpha);
        if (!placeholder || name.IsEmpty) return;
        ReadOnlySpan<char> first = name[..(char.IsSurrogate(name[0]) && name.Length > 1 ? 2 : 1)];
        float w = UiText.Measure(atlas, first);
        float baseline = (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent;
        UiText.DrawTyped(b, atlas, first, (x0 + x1 - w) / 2f, baseline, Tx2, float.MaxValue, alpha);
    }

    /// <summary>A horizontal bar: the track, then <paramref name="frac"/> of it filled in <paramref name="col"/>.</summary>
    internal static void Bar(VertexBatch b, float x0, float y0, float x1, float y1, float frac, ChromeCol col, float alpha)
    {
        Fill(b, x0, y0, x1, y1, Track, 0.85f * alpha);
        frac = Math.Clamp(frac, 0f, 1f);
        if (frac > 0f) Fill(b, x0, y0, x0 + (x1 - x0) * frac, y1, col, alpha);
    }

    /// <summary>A glow ring around a rect: <paramref name="amount"/> 0..1 grows it out and fades it.</summary>
    internal static void Glow(VertexBatch b, float x0, float y0, float x1, float y1, float amount, ChromeCol col, float alpha)
    {
        if (amount <= 0.01f) return;
        float g = 3f * Metrics.Scale * amount;
        Outline(b, x0 - g, y0 - g, x1 + g, y1 + g, col, amount * alpha);
        Outline(b, x0 - g * 0.5f, y0 - g * 0.5f, x1 + g * 0.5f, y1 + g * 0.5f, col, 0.6f * amount * alpha);
    }

    /// <summary>The drag grip: a strip of dots along an unlocked panel's header.</summary>
    internal static void Grip(VertexBatch b, float x0, float y0, float x1, float y1, bool hot, float alpha)
    {
        float s = Metrics.Scale;
        float dot = MathF.Max(1f, 1.5f * s), step = 4f * s;
        float cy = (y0 + y1) / 2f - dot / 2f;
        float w = MathF.Min(x1 - x0 - 4f * s, 40f * s);
        float start = (x0 + x1 - w) / 2f;
        ChromeCol col = hot ? Hi : PanelChrome.Grip;
        for (float x = start; x + dot <= start + w; x += step)
            Fill(b, x, cy, x + dot, cy + dot, col, (hot ? 0.95f : 0.6f) * alpha);
    }

    /// <summary>Height of the drag grip, in design px.</summary>
    private const float GripPx = 6f;

    /// <summary>The header (drag grip and preview tag) of a panel whose body, rows and backdrop, starts at
    /// <paramref name="bodyY"/>: above the body, or under it for a panel at the top of the screen
    /// (Rust <c>hud_panel::place_head</c>). A drag (<paramref name="held"/>, the header it began with) keeps the side.
    /// A locked panel has no grip, and stays where the grip put it.</summary>
    internal static PanelHead PlaceHead(float bodyY, float bodyH, float tag, bool locked, int vh, PanelHead? held)
    {
        float grip = GripPx * Metrics.Scale, shown = locked ? 0f : grip;
        bool below = RustHost.HudPlaceHead(bodyY, bodyH, tag + shown, tag + grip, vh, held?.Below, out float y);
        return new PanelHead(y, bodyH, tag, shown, below);
    }

    /// <summary>The header's height for a preview tag this tall, with the grip unless the panel is locked.</summary>
    internal static float HeadH(float tag, bool locked) => tag + (locked ? 0f : GripPx * Metrics.Scale);

    /// <summary>Whether a HUD panel stays where it is: by its own lock, or with every window.</summary>
    internal static bool Locked(Knob<bool> own) => own.V || UiKnobs.LockWindows.V;

    private const string PreviewText = "Preview";

    /// <summary>Height of the "Preview" tag a panel wears past its grip while it shows the scripted preview.</summary>
    internal static float PreviewTagH(GlyphAtlas atlas) => atlas.LineHeight + 4f * Metrics.Scale;

    /// <summary>Width of the "Preview" tag.</summary>
    internal static float PreviewTagW(GlyphAtlas atlas) => UiText.Measure(atlas, PreviewText) + 12f * Metrics.Scale;

    /// <summary>The "Preview" tag at the panel's top-left corner, in the theme's selection colours.</summary>
    internal static void PreviewTag(VertexBatch b, GlyphAtlas atlas, float x0, float y0, float h)
    {
        float s = Metrics.Scale, w = PreviewTagW(atlas);
        Fill(b, x0, y0, x0 + w, y0 + h - s, Selected, 0.92f);
        Outline(b, x0, y0, x0 + w, y0 + h - s, Accent, 1f);
        UiText.DrawTyped(b, atlas, PreviewText, x0 + 6f * s, y0 + (h - s) / 2f - atlas.LineHeight / 2f + atlas.Ascent,
                         Tx, float.MaxValue, 1f);
    }

    /// <summary>The page indicator: "&lt;" and "&gt;" at its ends around "2/3" (<paramref name="page"/> counts from 0);
    /// <paramref name="hot"/> -1 or 1 lights the half under the pointer. <paramref name="tmp"/> is scratch.</summary>
    internal static void Pager(VertexBatch b, GlyphAtlas atlas, Span<char> tmp, float x0, float y0, float x1, float y1,
                               uint page, uint pages, int hot, float alpha)
    {
        float s = Metrics.Scale, mid = (x0 + x1) / 2f;
        Fill(b, x0, y0, x1, y1, StripBg, 0.85f * alpha);
        if (hot < 0) Fill(b, x0, y0, mid, y1, Hi, 0.18f * alpha);
        else if (hot > 0) Fill(b, mid, y0, x1, y1, Hi, 0.18f * alpha);
        Outline(b, x0, y0, x1, y1, BadgeFrame, alpha);
        float baseline = (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent;
        UiText.DrawTyped(b, atlas, "<", x0 + 4f * s, baseline, page > 0 ? (hot < 0 ? Hi : Tx) : Tx3, float.MaxValue, alpha);
        DrawRight(b, atlas, ">", x1 - 4f * s, baseline, page + 1 < pages ? (hot > 0 ? Hi : Tx) : Tx3, alpha);
        int n = Put(tmp, Put(tmp, Put(tmp, 0, page + 1), "/"), pages);
        ReadOnlySpan<char> t = tmp[..n];
        UiText.DrawTyped(b, atlas, t, mid - UiText.Measure(atlas, t) / 2f, baseline, Tx2, float.MaxValue, alpha);
    }

    /// <summary>The default anchor of an unplaced panel (Rust <c>hud_panel::home_anchor</c>): centred across the
    /// screen, its window's bottom edge <see cref="CentreGapPx"/> above the middle (<paramref name="above"/>) or its top
    /// edge as far below, so the action queue and the effects panel meet at the centre without overlapping. Across, it
    /// centres <paramref name="spanX"/> (the full line of a horizontal strip growing from the anchor, so the anchor holds
    /// still as icons come and go) or else the rows' own bounds. Where that box would land on the chat window's first
    /// place it steps sideways just clear of it, so a small screen keeps both readable. <paramref name="head"/> is the tag
    /// and grip above the rows, <paramref name="foot"/> anything below.</summary>
    internal static void CentreAnchor(int vw, int vh, float minX, float minY, float maxX, float maxY, float spanX, int direction,
                                      float pad, float head, bool above, out float ax, out float ay, float foot = 0f)
    {
        float ground = vh - Services.Quickbar.QuickbarService.ChatLift(vw, vh, Metrics.GameUiScale);
        CxRect chat = RustHost.ChatStockWindow(vw, ground, Metrics.GameUiScale, ChatPane.Whole, 0f);
        float bottom = RustHost.ChatStockStrip(vw, ground, Metrics.GameUiScale).Bottom;
        RustHost.HudHomeAnchor(vw, vh, minX, minY, maxX, maxY, spanX, direction, pad, head, foot, CentreGapPx * Metrics.Scale,
                               above, chat.X, chat.Y, chat.W, bottom - chat.Y, out ax, out ay);
    }

    /// <summary>The default anchor under a layout like the game's: where the game queues actions (the top left corner), or
    /// where it shows effects (left of the portrait, growing away from it). An unlocked panel there has its grip
    /// underneath (<see cref="PlaceHead"/>).</summary>
    internal static void GameAnchor(int vw, float minX, float minY, float maxX, bool effects, out float ax, out float ay)
    {
        float gui = Metrics.GameUiScale;
        ax = effects ? vw - PortraitPx * gui - maxX : EdgePx * gui - minX;
        ay = EdgePx * gui - minY;
    }

    /// <summary>GUI px from the screen's edges to the game's first icon, and from the right edge to the portrait's left.</summary>
    private const float EdgePx = 4f, PortraitPx = 83f;

    /// <summary>The room a panel's rows may fill next frame, relative to its anchor, for its layout's <c>room</c>
    /// (Rust <c>hud_panel::panel_room</c>): the screen less the panel's pad, head and foot, and short of the quickbar (each
    /// of its loose rows when they are loose, the nearest one on each side the limit) where it lies past the anchor across the panel's last x span (<paramref name="spanX0"/>..<paramref name="spanX1"/>,
    /// empty for the whole width). A panel at home (<paramref name="home"/>) gets its band above or below the middle;
    /// a placed or dragged one measures from its anchor, which the room never moves. Other fixed HUD (the compass,
    /// the minimap, the party bar) is not a limit. All zero (no limit) before the first frame.</summary>
    internal static void Room(int vw, int vh, bool home, bool above, float ax, float ay, float pad, float head, float foot,
                              float spanX0, float spanX1, out float x0, out float y0, out float x1, out float y1)
    {
        Span<NuiSnapRect> bars = stackalloc NuiSnapRect[QuickbarLayout.Sets + 1];
        var sink = new SnapRectSink(bars, null);
        QuickbarService.WriteSnapRects(ref sink);
        RustHost.HudPanelRoom(vw, vh, home, ax, ay, pad, head, foot, CentreGapPx * Metrics.Scale, above, bars[..sink.Count],
                              spanX0, spanX1, out x0, out y0, out x1, out y1);
    }

    /// <summary>Cut every following quad of both batches to a scrolling or paging panel's window (Rust's frame clip,
    /// anchor-relative x, y, w, h); a zero-size clip lifts the cut. Rows sliding in or out then end at the window's
    /// edge instead of crossing the page indicator or the screen around it.</summary>
    internal static void ClipRows(VertexBatch under, VertexBatch over, float ax, float ay, float cx, float cy, float cw, float ch)
    {
        if (cw <= 0f || ch <= 0f)
        {
            under.ClearClip(); over.ClearClip();
            return;
        }
        under.ClipX(ax + cx, ax + cx + cw); under.ClipY(ay + cy, ay + cy + ch);
        over.ClipX(ax + cx, ax + cx + cw); over.ClipY(ay + cy, ay + cy + ch);
    }

    /// <summary>An icon at screen x, y, w, h, cut to the frame clip (anchor-relative, zero size = uncut) like
    /// <see cref="ClipRows"/> cuts the tiles under it; one wholly outside draws nothing.</summary>
    internal static void Icon(string icon, float x, float y, float w, float h, float alpha,
                              float ax, float ay, float cx, float cy, float cw, float ch)
    {
        if (cw <= 0f || ch <= 0f)
        {
            TextRig.DrawIcon(icon, x, y, w, h, alpha);
            return;
        }
        float l = ax + cx, t = ay + cy;
        if (x >= l + cw || x + w <= l || y >= t + ch || y + h <= t) return;
        int il = (int)MathF.Floor(l), it = (int)MathF.Floor(t);
        TextRig.DrawIconClipped(icon, x, y, w, h, alpha, il, it, (int)MathF.Ceiling(l + cw) - il, (int)MathF.Ceiling(t + ch) - it);
    }

    /// <summary>A hit region cut to the frame clip, so a row half past a scrolling window's edge answers only where it
    /// shows; zero size when it shows nowhere.</summary>
    internal static HitRegion ClippedRegion(float x, float y, float w, float h, float ax, float ay, float cx, float cy, float cw, float ch)
    {
        if (cw <= 0f || ch <= 0f) return new HitRegion(x, y, w, h, CursorKind.Link);
        float x0 = MathF.Max(x, ax + cx), y0 = MathF.Max(y, ay + cy);
        float x1 = MathF.Min(x + w, ax + cx + cw), y1 = MathF.Min(y + h, ay + cy + ch);
        return x1 > x0 && y1 > y0 ? new HitRegion(x0, y0, x1 - x0, y1 - y0, CursorKind.Link) : default;
    }

    /// <summary>The current action's ring: a band of <paramref name="t"/> px in the theme's accent just inside the cell's
    /// edge, so it reads at any icon size and never spills past a scrolling window's cut.</summary>
    internal static void Ring(VertexBatch b, float x0, float y0, float x1, float y1, float t, float a)
    {
        if (x1 - x0 <= 2f * t || y1 - y0 <= 2f * t) return;
        Fill(b, x0, y0, x1, y0 + t, Accent, a); Fill(b, x0, y1 - t, x1, y1, Accent, a);
        Fill(b, x0, y0 + t, x0 + t, y1 - t, Accent, a); Fill(b, x1 - t, y0 + t, x1, y1 - t, Accent, a);
    }

    /// <summary>Half the space between the two panels' default spots, before UI scale.</summary>
    internal const float CentreGapPx = 24f;

    /// <summary>The resrefs <see cref="TextRig.DrawIcon"/> takes as strings: a small ring keyed by content, so a
    /// steady frame finds every icon it drew last frame without allocating.</summary>
    internal sealed class ResrefCache
    {
        private readonly string[] _s;
        private int _next;

        internal ResrefCache(int capacity = 64) => _s = new string[capacity];

        internal string? Get(ReadOnlySpan<byte> utf8)
        {
            if (utf8.IsEmpty) return null;
            for (int i = 0; i < _s.Length; i++)
                if (_s[i] is string s && Same(s, utf8)) return s;
            string made = Encoding.UTF8.GetString(utf8);
            _s[_next] = made;
            _next = (_next + 1) % _s.Length;
            return made;
        }

        private static bool Same(string s, ReadOnlySpan<byte> u)
        {
            if (s.Length != u.Length) return false;
            for (int i = 0; i < u.Length; i++) if (s[i] != u[i]) return false;
            return true;
        }
    }
}

/// <summary>A HUD panel's header, the drag grip next to the body and the preview tag past it, and the body it belongs
/// to. The window holds both.</summary>
internal readonly record struct PanelHead(float BodyY, float BodyH, float Tag, float Grip, bool Below)
{
    public float H => Tag + Grip;
    /// <summary>What the header takes above the body, and under it.</summary>
    public float Above => Below ? 0f : H;
    public float Under => Below ? H : 0f;
    public float WindowY => BodyY - Above;
    public float WindowH => BodyH + H;
    public float BodyBottom => BodyY + BodyH;
    private float Top => Below ? BodyBottom : WindowY;
    public float TagY => Below ? Top + Grip : Top;
    public float GripY => Below ? Top : Top + Tag;
    /// <summary>What a drag leaves out of the window when it snaps and keeps it on the screen: the header, so the body
    /// itself reaches the edges.</summary>
    public FrameMargins DragMargins => new(0f, -Above, 0f, -Under);
    public bool Holds(float py) => py >= Top && py < Top + H;
}
