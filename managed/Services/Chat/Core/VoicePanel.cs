using System;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>One line of the voice command menu: the child index a click selects, the letter that picks it and its text.</summary>
internal readonly record struct VoiceEntry(int Index, char Key, string Text);

/// <summary>The voice command menu the chatbox draws in place of the stock panel: its rows, fade, place (over the main
/// chat window, or a floating window dragged by its title) and pointer handling. Engine-free; <c>VoiceMenu</c> feeds it.</summary>
internal sealed class VoicePanel
{
    internal const float Pad = 6f, KeyGap = 8f, MinW = 180f, FadeInMs = 180f, FadeOutMs = 140f;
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
    /// <summary>Where a finished drag goes: the floating window's new top-left.</summary>
    public Action<float, float>? Placed;

    public float Alpha { get; private set; }
    public float X { get; private set; }
    public float Y { get; private set; }
    public float W { get; private set; }
    public float H { get; private set; }
    public int Hover { get; private set; } = -1;
    public bool Dragging { get; private set; }

    private readonly VertexBatch _batch = new(0f, 0f);
    private float _lineH = 20f, _keyW, _textW, _dx, _dy, _vpW, _vpH;
    private bool _measured;
    private long _last = -1;

    /// <summary>Show <paramref name="entries"/> in place of the current rows.</summary>
    public void Show(VoiceEntry[] entries) { Entries = entries; Hover = -1; _measured = false; }

    /// <summary>The height of the floating window's title band; none over the chat window.</summary>
    public float TitleH => Floating ? _lineH + 2f * Pad : 0f;

    /// <summary>Advance the fade to <paramref name="nowMs"/>: toward shown while open, toward gone after; hidden, it is gone at once.</summary>
    public void Step(long nowMs)
    {
        long dt = _last < 0 ? 0 : Math.Clamp(nowMs - _last, 0, MaxStepMs);
        _last = nowMs;
        if (Hidden) { Alpha = 0f; return; }
        float goal = Open ? 1f : 0f;
        Alpha = goal > Alpha ? MathF.Min(goal, Alpha + dt / FadeInMs) : MathF.Max(goal, Alpha - dt / FadeOutMs);
    }

    /// <summary>Lay the menu out: over the top of the main chat window <paramref name="chat"/>, or in its own window at
    /// <paramref name="spot"/> (the screen's middle when null), kept on the <paramref name="vpW"/> x <paramref name="vpH"/> screen.</summary>
    public void Layout(GlyphAtlas atlas, (float X, float Y, float W, float H) chat, (float X, float Y)? spot, float vpW, float vpH)
    {
        Measure(atlas);
        _vpW = vpW; _vpH = vpH;
        H = TitleH + 2f * Pad + Entries.Length * _lineH;
        if (!Floating) { X = chat.X; Y = chat.Y; W = chat.W; return; }
        W = MathF.Max(MinW, MathF.Ceiling(2f * Pad + _keyW + KeyGap + MathF.Max(_textW, UiText.Measure(atlas, Title))));
        if (Dragging) { Clamp(); return; }
        (float x, float y) = spot ?? (MathF.Round((vpW - W) / 2f), MathF.Round((vpH - H) / 2f));
        X = x; Y = y;
        Clamp();
    }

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
    public bool Hit(float x, float y) => Open && !Hidden && Alpha > 0f && x >= X && x < X + W && y >= Y && y < Y + H;

    /// <summary>The row under <paramref name="y"/>, or -1.</summary>
    public int RowAt(float y)
    {
        float top = Y + TitleH + Pad;
        if (y < top) return -1;
        int i = (int)((y - top) / _lineH);
        return i < Entries.Length ? i : -1;
    }

    /// <summary>A press: on the floating title it starts a drag, on a row it selects it. True when the menu took it.</summary>
    public bool Press(float x, float y)
    {
        if (!Hit(x, y)) return false;
        if (Floating && y < Y + TitleH) { Dragging = true; _dx = x - X; _dy = y - Y; return true; }
        int row = RowAt(y);
        if (row >= 0) Select?.Invoke(Entries[row].Index);
        return true;
    }

    /// <summary>The pointer moved: a drag follows it, otherwise the row under it lights. True when the menu took it.</summary>
    public bool Motion(float x, float y)
    {
        if (Dragging) { X = x - _dx; Y = y - _dy; Clamp(); return true; }
        bool hit = Hit(x, y);
        Hover = hit ? RowAt(y) : -1;
        return hit;
    }

    /// <summary>A release: a drag ends and its spot is handed to <see cref="Placed"/>. True when the menu took it.</summary>
    public bool Release(float x, float y)
    {
        if (!Dragging) return Hit(x, y);
        Dragging = false;
        Placed?.Invoke(X, Y);
        return true;
    }

    /// <summary>The menu's quads for this frame, in a batch reused frame to frame; valid until the next build.</summary>
    public ReadOnlySpan<float> Build(GlyphAtlas atlas)
    {
        _batch.Reset(atlas.SolidU, atlas.SolidV);
        Rect(X, Y, X + W, Y + H, Theme.Rgb(Role.PanelBg), 0.92f);
        if (Floating)
        {
            Rect(X, Y, X + W, Y + TitleH, Theme.Rgb(Role.HeaderBg), 1f);
            UiText.Draw(_batch, atlas, Title, X + Pad, Y + Pad + atlas.Ascent, Theme.Rgb(Role.Tx), X + W - Pad);
        }
        _batch.ClipX(X, X + W);
        float top = Y + TitleH + Pad;
        for (int i = 0; i < Entries.Length; i++)
        {
            float rowY = top + i * _lineH;
            if (i == Hover) Rect(X, rowY, X + W, rowY + _lineH, Theme.Rgb(Role.Hi), 0.35f);
            float baseline = rowY + atlas.Ascent;
            UiText.Draw(_batch, atlas, KeyLabel(Entries[i].Key), X + Pad, baseline, Theme.Rgb(Role.Accent), X + W);
            UiText.Draw(_batch, atlas, Entries[i].Text, X + Pad + _keyW + KeyGap, baseline, Theme.Rgb(Role.Tx), X + W - Pad);
        }
        _batch.ClearClip();
        return _batch.AsSpan();
    }

    private void Rect(float x0, float y0, float x1, float y1, uint rgb, float a)
        => _batch.Rect(x0, y0, x1, y1, ((rgb >> 16) & 0xFF) / 255f, ((rgb >> 8) & 0xFF) / 255f, (rgb & 0xFF) / 255f, a);
}
