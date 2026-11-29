using System;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>One line of the voice command menu: the child index a click selects, the letter that picks it and its text.</summary>
internal readonly record struct VoiceEntry(int Index, char Key, string Text);

/// <summary>The voice command menu the chatbox draws in place of the stock panel: its rows, fade, place (centred on the main
/// chat window, dimmed behind it, or a floating window dragged by its title), scroll and pointer handling. Engine-free;
/// <c>VoiceMenu</c> feeds it.</summary>
internal sealed class VoicePanel
{
    internal const float Pad = 6f, KeyGap = 8f, MinW = 180f, EdgeW = 6f, FadeInMs = 180f, FadeOutMs = 140f;
    /// <summary>The share of the main chat window's width and height the menu takes over it, and the dimming's alpha there.</summary>
    internal const float Share = 0.8f, DimA = 0.5f;
    /// <summary>The longest frame step the fade takes, so a stall does not jump it.</summary>
    private const long MaxStepMs = 250;

    /// <summary>The rows the menu shows now, the stock menu's order.</summary>
    public VoiceEntry[] Entries { get; private set; } = [];
    /// <summary>The engine's menu is open.</summary>
    public bool Open;
    /// <summary>The interface is hidden (H, a cutscene): nothing draws or takes the pointer, the menu stays open.</summary>
    public bool Hidden;
    /// <summary>In its own window, with a title to drag it by; otherwise over the main chat window.</summary>
    public bool Floating;
    /// <summary>The floating window's title.</summary>
    public string Title = "Voice commands";
    /// <summary>Where a click on a row goes: the row's child index.</summary>
    public Action<int>? Select;
    /// <summary>Where a finished drag goes: the floating window's new left, top and bottom edge.</summary>
    public Action<float, float, float>? Placed;
    /// <summary>Where a finished drag of the floating window's right edge goes: the width the player gave it.</summary>
    public Action<float>? Resized;

    public float Alpha { get; private set; }
    public float X { get; private set; }
    public float Y { get; private set; }
    public float W { get; private set; }
    public float H { get; private set; }
    public int Hover { get; private set; } = -1;
    public bool Dragging { get; private set; }
    public bool Resizing { get; private set; }

    private readonly VertexBatch _batch = new(0f, 0f);
    private float _lineH = 20f, _keyW, _textW, _dx, _dy, _vpW, _vpH, _fit, _want, _scroll, _mx, _my;
    private (float X, float Y, float W, float H) _chat;
    private bool _measured;
    private long _last = -1;

    /// <summary>Show <paramref name="entries"/> in place of the current rows.</summary>
    public void Show(VoiceEntry[] entries) { Entries = entries; Hover = -1; _scroll = 0f; _measured = false; }

    /// <summary>The height of the floating window's title band; none over the chat window.</summary>
    public float TitleH => Floating ? _lineH + 2f * Pad : 0f;

    /// <summary>Drop any active title drag or edge resize, as when the menu closes or hides mid-drag.</summary>
    public void CancelGrab() { Dragging = false; Resizing = false; }

    /// <summary>Advance the fade to <paramref name="nowMs"/>: toward shown while open, toward gone after; hidden, it is gone at once.</summary>
    public void Step(long nowMs)
    {
        long dt = _last < 0 ? 0 : Math.Clamp(nowMs - _last, 0, MaxStepMs);
        _last = nowMs;
        if (!Open || Hidden) CancelGrab();
        if (Hidden) { Alpha = 0f; return; }
        float goal = Open ? 1f : 0f;
        Alpha = goal > Alpha ? MathF.Min(goal, Alpha + dt / FadeInMs) : MathF.Max(goal, Alpha - dt / FadeOutMs);
    }

    /// <summary>Lay the menu out: centred on the main chat window <paramref name="chat"/> at <see cref="Share"/> of its size, or in
    /// its own window at <paramref name="spot"/> (the screen's middle when null), as wide as <paramref name="userW"/>, its bottom
    /// edge kept when it <paramref name="growUp"/>s; never narrower than its longest line, nor taller than the
    /// <paramref name="vpW"/> x <paramref name="vpH"/> screen, which a longer list scrolls in.</summary>
    public void Layout(GlyphAtlas atlas, (float X, float Y, float W, float H) chat, (float X, float Y, float Bottom)? spot,
                       float userW, bool growUp, float vpW, float vpH)
    {
        Measure(atlas);
        _vpW = vpW; _vpH = vpH;
        _chat = chat;
        float need = TitleH + 2f * Pad + RowsH, titleW = Floating ? UiText.Measure(atlas, Title) : 0f;
        _fit = MathF.Max(MinW, MathF.Ceiling(2f * Pad + _keyW + KeyGap + MathF.Max(_textW, titleW)));
        if (!Floating)
        {
            W = MathF.Max(_fit, MathF.Round(chat.W * Share));
            H = Fit(MathF.Max(need, MathF.Round(chat.H * Share)));
            X = MathF.Round(chat.X + (chat.W - W) / 2f);
            Y = MathF.Round(chat.Y + (chat.H - H) / 2f);
            Clamp();
            return;
        }
        H = Fit(need);
        W = MathF.Max(_fit, Resizing ? _want : userW);
        if (Dragging || Resizing) { Clamp(); return; }
        if (spot is { } s) { X = s.X; Y = growUp ? s.Bottom - H : s.Y; }
        else { X = MathF.Round((vpW - W) / 2f); Y = MathF.Round((vpH - H) / 2f); }
        Clamp();
    }

    /// <summary>A height kept to the screen, the scroll kept inside the rows it then shows.</summary>
    private float Fit(float h)
    {
        if (_vpH > 0f) h = MathF.Min(h, _vpH);
        _scroll = Math.Clamp(_scroll, 0f, MathF.Max(0f, RowsH - (h - TitleH - 2f * Pad)));
        return h;
    }

    private float RowsH => Entries.Length * _lineH;

    /// <summary>The top of the rows' clip band, under the title.</summary>
    private float BandTop => Y + TitleH + Pad;

    /// <summary>The first row's top: under the title, scrolled; over the chat window, centred in the box while the rows fit.</summary>
    private float RowsTop => Floating || RowsH > H - 2f * Pad ? BandTop - _scroll : Y + MathF.Round((H - RowsH) / 2f);

    /// <summary>The rows' left edge: past the padding, or over the chat window the key and text columns centred in the box.</summary>
    private float RowsLeft => Floating ? X + Pad : X + MathF.Max(Pad, MathF.Round((W - _keyW - KeyGap - _textW) / 2f));

    private void Measure(GlyphAtlas atlas)
    {
        if (_measured && _lineH == atlas.LineHeight) return;
        _lineH = atlas.LineHeight;
        _keyW = _textW = 0f;
        foreach (VoiceEntry e in Entries)
        {
            _keyW = MathF.Max(_keyW, UiText.Measure(atlas, KeyLabel(e.Key)));
            _textW = MathF.Max(_textW, UiText.Measure(atlas, e.Text));
        }
        _measured = true;
    }

    /// <summary>The key column as the stock menu writes it: the letter and a colon.</summary>
    private static string KeyLabel(char key) => key + ":";

    private void Clamp()
    {
        if (_vpW <= 0f || _vpH <= 0f) return;
        X = Math.Clamp(X, 0f, MathF.Max(0f, _vpW - W));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, _vpH - H));
    }

    /// <summary>The menu shows at all and takes the pointer at (<paramref name="x"/>, <paramref name="y"/>).</summary>
    public bool Hit(float x, float y) => Open && Alpha > 0f && x >= X && x < X + W && y >= Y && y < Y + H;

    /// <summary>The row under <paramref name="y"/>, or -1.</summary>
    public int RowAt(float y)
    {
        float top = RowsTop;
        if (y < top || y < BandTop || y >= Y + H - Pad) return -1;
        int i = (int)((y - top) / _lineH);
        return i < Entries.Length ? i : -1;
    }

    /// <summary>A press: on the floating title it starts a drag, on its right edge a resize, on a row it selects it. True when the menu took it.</summary>
    public bool Press(float x, float y)
    {
        if (!Hit(x, y)) return false;
        if (Floating && y < Y + TitleH) { Dragging = true; _dx = x - X; _dy = y - Y; return true; }
        if (Floating && x >= X + W - EdgeW) { Resizing = true; _dx = x - (X + W); _want = W; return true; }
        int row = RowAt(y);
        if (row >= 0) Select?.Invoke(Entries[row].Index);
        return true;
    }

    /// <summary>The pointer moved: a drag or a resize follows it, otherwise the row under it lights. True when the menu took it.</summary>
    public bool Motion(float x, float y)
    {
        _mx = x; _my = y;
        if (Dragging) { X = x - _dx; Y = y - _dy; Clamp(); return true; }
        if (Resizing) { W = _want = Math.Clamp(x - _dx - X, _fit, MathF.Max(_fit, _vpW - X)); return true; }
        bool hit = Hit(x, y);
        Hover = hit ? RowAt(y) : -1;
        return hit;
    }

    /// <summary>The wheel turned <paramref name="dy"/> notches, up when positive: over the menu, a list taller than it scrolls a
    /// line a notch, kept between its first and last line. True when the pointer is over the menu.</summary>
    public bool Wheel(int dy)
    {
        if (!Hit(_mx, _my)) return false;
        _scroll = Math.Clamp(_scroll - dy * _lineH, 0f, MathF.Max(0f, RowsH - (H - TitleH - 2f * Pad)));
        Hover = RowAt(_my);
        return true;
    }

    /// <summary>A release: a drag ends and its spot goes to <see cref="Placed"/>, a resize and its width to <see cref="Resized"/>.
    /// True when the menu took it.</summary>
    public bool Release(float x, float y)
    {
        if (Resizing) { Resizing = false; Resized?.Invoke(_want); Placed?.Invoke(X, Y, Y + H); return true; }
        if (!Dragging) return Hit(x, y);
        Dragging = false;
        Placed?.Invoke(X, Y, Y + H);
        return true;
    }

    /// <summary>The menu's quads for this frame, in a batch reused frame to frame; valid until the next build. Over the chat
    /// window the dimming comes first, so the menu draws over it undimmed and fades with it.</summary>
    public ReadOnlySpan<float> Build(GlyphAtlas atlas)
    {
        _batch.Reset(atlas.SolidU, atlas.SolidV);
        if (!Floating) Rect(_chat.X, _chat.Y, _chat.X + _chat.W, _chat.Y + _chat.H, 0x000000u, DimA);
        Rect(X, Y, X + W, Y + H, Theme.Rgb(Role.PanelBg), 0.92f);
        if (Floating)
        {
            Rect(X, Y, X + W, Y + TitleH, Theme.Rgb(Role.HeaderBg), 1f);
            UiText.Draw(_batch, atlas, Title, X + Pad, Y + Pad + atlas.Ascent, Theme.Rgb(Role.Tx), X + W - Pad);
        }
        _batch.ClipX(X, X + W);
        _batch.ClipY(BandTop, Y + H - Pad);
        float top = RowsTop, left = RowsLeft;
        for (int i = 0; i < Entries.Length; i++)
        {
            float rowY = top + i * _lineH;
            if (i == Hover) Rect(X, rowY, X + W, rowY + _lineH, Theme.Rgb(Role.Hi), 0.35f);
            float baseline = rowY + atlas.Ascent;
            UiText.Draw(_batch, atlas, KeyLabel(Entries[i].Key), left, baseline, Theme.Rgb(Role.Accent), X + W);
            UiText.Draw(_batch, atlas, Entries[i].Text, left + _keyW + KeyGap, baseline, Theme.Rgb(Role.Tx), X + W - Pad);
        }
        _batch.ClearClip();
        return _batch.AsSpan();
    }

    private void Rect(float x0, float y0, float x1, float y1, uint rgb, float a)
        => _batch.Rect(x0, y0, x1, y1, ((rgb >> 16) & 0xFF) / 255f, ((rgb >> 8) & 0xFF) / 255f, (rgb & 0xFF) / 255f, a);
}
