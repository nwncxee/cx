using System;
using System.Threading;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>One line of the voice command menu: the child index a click selects, the letter that picks it and its text.</summary>
internal readonly record struct VoiceEntry(int Index, char Key, string Text);

/// <summary>The voice command menu the chatbox draws in place of the stock panel: layout, fade, scroll and pointer
/// state live in <c>cx_core::chat_voice::VoicePanelCore</c>; this shell measures glyphs and emits quads.</summary>
internal sealed class VoicePanel : IDisposable
{
    internal const float Pad = 6f, KeyGap = 8f, MinW = 180f, EdgeW = 6f, FadeInMs = 180f, FadeOutMs = 140f;
    /// <summary>The share of the main chat window's width and height the menu takes over it, and the dimming's alpha there.</summary>
    internal const float Share = 0.8f, DimA = 0.5f;

    private nint _handle = RustHost.VoicePanelNew();
    private RustVoicePanelSnapshot _snap;
    private bool _open, _hidden, _floating;

    public VoicePanel() => Refresh();

    ~VoicePanel()
    {
        nint h = Interlocked.Exchange(ref _handle, 0);
        if (h != 0) RustHost.VoicePanelFree(h);
    }

    public void Dispose()
    {
        nint h = Interlocked.Exchange(ref _handle, 0);
        if (h != 0) RustHost.VoicePanelFree(h);
        GC.SuppressFinalize(this);
    }

    /// <summary>The rows the menu shows now, the stock menu's order.</summary>
    public VoiceEntry[] Entries { get; private set; } = [];
    /// <summary>The engine's menu is open.</summary>
    public bool Open { get => _open; set { if (_open == value) return; _open = value; SyncFlags(); } }
    /// <summary>The interface is hidden (H, a cutscene): nothing draws or takes the pointer, the menu stays open.</summary>
    public bool Hidden { get => _hidden; set { if (_hidden == value) return; _hidden = value; SyncFlags(); } }
    /// <summary>In its own window, with a title to drag it by; otherwise over the main chat window.</summary>
    public bool Floating { get => _floating; set { if (_floating == value) return; _floating = value; SyncFlags(); } }
    /// <summary>The floating window's title.</summary>
    public string Title = "Voice commands";
    /// <summary>Background opacity (0.25..1.0).</summary>
    public float Opacity = 0.92f;
    /// <summary>Where a click on a row goes: the row's child index.</summary>
    public Action<int>? Select;
    /// <summary>Where a finished drag goes: the floating window's new left, top and bottom edge.</summary>
    public Action<float, float, float>? Placed;
    /// <summary>Where a finished drag of the floating window's right edge goes: the width the player gave it.</summary>
    public Action<float>? Resized;

    public float Alpha => _snap.Alpha;
    public float X => _snap.X;
    public float Y => _snap.Y;
    public float W => _snap.W;
    public float H => _snap.H;
    public int Hover => _snap.Hover;
    public bool Dragging => _snap.Dragging != 0;
    public bool Resizing => _snap.Resizing != 0;

    private readonly VertexBatch _batch = new(0f, 0f);
    private readonly VertexBatch _dimBatch = new(0f, 0f);
    private float _lineH = 20f, _keyW, _textW;
    private bool _measured;

    private void SyncFlags()
    {
        try
        {
            RustHost.VoicePanelSetFlags(_handle, _open, _hidden, _floating);
            Refresh();
        }
        finally { GC.KeepAlive(this); }
    }

    private void Refresh()
    {
        try { _snap = RustHost.VoicePanelSnapshot(_handle); }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>Show <paramref name="entries"/> in place of the current rows.</summary>
    public void Show(VoiceEntry[] entries)
    {
        try
        {
            Entries = entries;
            _measured = false;
            RustHost.VoicePanelShow(_handle, entries.Length);
            Refresh();
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>The height of the floating window's title band; none over the chat window.</summary>
    public float TitleH => _snap.TitleH;

    /// <summary>Drop any active title drag or edge resize, as when the menu closes or hides mid-drag.</summary>
    public void CancelGrab()
    {
        if (!Dragging && !Resizing) return;
        try
        {
            RustHost.VoicePanelCancelGrab(_handle);
            Refresh();
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>Advance the fade to <paramref name="nowMs"/>: toward shown while open, toward gone after; hidden, it is gone at once.</summary>
    public void Step(long nowMs)
    {
        try
        {
            RustHost.VoicePanelStep(_handle, nowMs);
            Refresh();
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>Lay the menu out: centred on the main chat window <paramref name="chat"/> at <see cref="Share"/> of its size, or in
    /// its own window at <paramref name="spot"/> (the screen's middle when null), as wide as <paramref name="userW"/>, its bottom
    /// edge kept when it <paramref name="growUp"/>s; never narrower than its longest line, nor taller than the
    /// <paramref name="vpW"/> x <paramref name="vpH"/> screen, which a longer list scrolls in.</summary>
    public void Layout(GlyphAtlas atlas, (float X, float Y, float W, float H) chat, (float X, float Y, float Bottom)? spot,
                       float userW, bool growUp, float vpW, float vpH)
    {
        try
        {
            Measure(atlas);
            float titleW = _floating ? UiText.Measure(atlas, Title) : 0f;
            bool hasSpot = spot.HasValue;
            (float sx, float sy, float sb) = spot ?? default;
            RustHost.VoicePanelLayout(_handle, _lineH, _keyW, _textW, titleW,
                chat.X, chat.Y, chat.W, chat.H, hasSpot, sx, sy, sb, userW, growUp, vpW, vpH);
            Refresh();
        }
        finally { GC.KeepAlive(this); }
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

    /// <summary>The menu shows at all and takes the pointer at (<paramref name="x"/>, <paramref name="y"/>).</summary>
    public bool Hit(float x, float y) { try { return RustHost.VoicePanelHit(_handle, x, y); } finally { GC.KeepAlive(this); } }

    /// <summary>The row under <paramref name="y"/>, or -1.</summary>
    public int RowAt(float y) { try { return RustHost.VoicePanelRowAt(_handle, y); } finally { GC.KeepAlive(this); } }

    /// <summary>A press: on the floating title it starts a drag, on its right edge a resize, on a row it selects it. True when the menu took it.</summary>
    public bool Press(float x, float y)
    {
        try
        {
            RustVoicePressResult res = RustHost.VoicePanelPress(_handle, x, y);
            Refresh();
            if (res.Handled == 0) return false;
            if (res.SelectRow >= 0 && res.SelectRow < Entries.Length)
            {
                UiSound.PlaySelect();
                Select?.Invoke(Entries[res.SelectRow].Index);
            }
            else if (Dragging || Resizing)
            {
                UiSound.PlayButton();
            }
            return true;
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>The pointer moved: a drag or a resize follows it, otherwise the row under it lights. True when the menu took it.</summary>
    public bool Motion(float x, float y)
    {
        try
        {
            bool taken = RustHost.VoicePanelMotion(_handle, x, y);
            Refresh();
            return taken;
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>The wheel turned <paramref name="dy"/> notches, up when positive: over the menu, a list taller than it scrolls a
    /// line a notch, kept between its first and last line. True when the pointer is over the menu.</summary>
    public bool Wheel(int dy)
    {
        try
        {
            bool taken = RustHost.VoicePanelWheel(_handle, dy);
            Refresh();
            return taken;
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>A release: a drag ends and its spot goes to <see cref="Placed"/>, a resize and its width to <see cref="Resized"/>.
    /// True when the menu took it.</summary>
    public bool Release(float x, float y)
    {
        try
        {
            RustVoiceReleaseResult res = RustHost.VoicePanelRelease(_handle, x, y);
            Refresh();
            if (res.EmitResized != 0) Resized?.Invoke(res.ResizedW);
            if (res.EmitPlaced != 0) Placed?.Invoke(res.PlacedX, res.PlacedY, res.PlacedBottom);
            return res.Handled != 0;
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>The chat-window dimming quad alone, drawn before native skin art flushes so the dimming sits under
    /// the frame. Empty when floating.</summary>
    public ReadOnlySpan<float> BuildDim(GlyphAtlas atlas)
    {
        _dimBatch.Reset(atlas.SolidU, atlas.SolidV);
        if (_floating) return _dimBatch.AsSpan();
        RustVoicePanelSnapshot s = _snap;
        PanelChrome.Fill(_dimBatch, s.ChatX, s.ChatY, s.ChatX + s.ChatW, s.ChatY + s.ChatH, 0x000000u, DimA);
        return _dimBatch.AsSpan();
    }

    /// <summary>The menu's quads for this frame, in a batch reused frame to frame; valid until the next build. Over the chat
    /// window in flat mode the dimming comes first, so the menu draws over it undimmed and fades with it.</summary>
    public ReadOnlySpan<float> Build(GlyphAtlas atlas, Skin? skin = UiChrome.FlatOnly)
    {
        RustVoicePanelSnapshot s = _snap;
        float op = float.IsFinite(Opacity) ? Math.Clamp(Opacity, 0.25f, 1f) : 0.92f;
        _batch.Reset(atlas.SolidU, atlas.SolidV);
        if (!_floating && skin == null)
            PanelChrome.Fill(_batch, s.ChatX, s.ChatY, s.ChatX + s.ChatW, s.ChatY + s.ChatH, 0x000000u, DimA);
        UiChrome.Frame(_batch, skin, s.X, s.Y, s.X + s.W, s.Y + s.H, op, shadow: true);
        if (_floating)
        {
            UiChrome.Header(_batch, skin, s.X, s.Y, s.X + s.W, s.Y + s.TitleH, op);
            UiText.Draw(_batch, atlas, Title, s.X + Pad, s.Y + Pad + atlas.Ascent, PanelChrome.Tx, s.X + s.W - Pad);
        }
        _batch.ClipX(s.X, s.X + s.W);
        _batch.ClipY(s.BandTop, s.Y + s.H - Pad);
        float top = s.RowsTop, left = s.RowsLeft;
        for (int i = 0; i < Entries.Length; i++)
        {
            float rowY = top + i * s.LineH;
            if (i == s.Hover)
            {
                PanelChrome.Fill(_batch, s.X + 1f, rowY, s.X + s.W - 1f, rowY + s.LineH, PanelChrome.Hi, 0.35f);
                if (skin == null) PanelChrome.Bevel(_batch, s.X + 1f, rowY, s.X + s.W - 1f, rowY + s.LineH, raised: true, 0.5f);
            }
            float baseline = rowY + atlas.Ascent;
            UiText.Draw(_batch, atlas, KeyLabel(Entries[i].Key), left, baseline, PanelChrome.Accent, s.X + s.W);
            UiText.Draw(_batch, atlas, Entries[i].Text, left + s.KeyW + KeyGap, baseline, PanelChrome.Tx, s.X + s.W - Pad);
        }
        _batch.ClearClip();
        return _batch.AsSpan();
    }
}
