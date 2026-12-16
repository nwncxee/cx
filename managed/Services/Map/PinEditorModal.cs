using System;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Map;

/// <summary>
/// Full multiline modal map-pin editor (64 KiB cap, word wrap, vertical scroll, clipboard paste,
/// selection, undo/redo). Preserves the exact vanilla networking contract for legacy servers that
/// use player map pins as an ad-hoc free-text input field for long notes, books, and bios.
/// </summary>
internal sealed class PinEditorModal
{
    private const uint KeyEscape = 0x1B;  // not-an-offset: SDLK_ESCAPE
    private const uint KeyReturn = 0x0D;  // not-an-offset: SDLK_RETURN
    private const uint KeyKpEnter = 0x40000058; // not-an-offset: SDLK_KP_ENTER
    private const byte BtnLeft = 1;

    private static float ChromeScale => Metrics.Scale * MapKnobs.Scale.V;

    private readonly MultilineTextInput _editor = new() { MaxLength = 65535 };

    public bool Open { get; private set; }
    public bool IsEditing { get; private set; }
    public uint PinId { get; private set; }
    public float Wx { get; private set; }
    public float Wy { get; private set; }
    public float Wz { get; private set; }
    public string Text => _editor.Text;

    // Layout rects (computed on open and each draw)
    private bool _layoutValid;
    private float _x, _y, _w, _h;
    private float _edX, _edY, _edW, _edH;
    private float _saveX0, _saveY0, _saveX1, _saveY1;
    private float _cancelX0, _cancelY0, _cancelX1, _cancelY1;
    private float _delX0, _delY0, _delX1, _delY1;
    private float _closeX0, _closeY0, _closeX1, _closeY1;
    private int _hoverBtn; // 0 none, 1 save, 2 cancel, 3 delete, 4 close
    private int _pressBtn;
    private bool _scrollHot;
    private long _lastDrawTick;

    // Cached strings so steady frames allocate nothing.
    private string _coordText = "";
    private int _cachedChars = -1, _cachedLines = -1;
    private string _cachedStatus = "";

    public Action<bool, uint, float, float, float, string>? OnSave;
    public Action<uint>? OnDelete;
    public Action? OnClose;

    public void OpenAdd(float wx, float wy, float wz, string initial = "")
    {
        IsEditing = false;
        PinId = 0;
        Wx = wx; Wy = wy; Wz = wz;
        _coordText = $"({wx:F1}, {wy:F1})";
        _cachedChars = -1;
        _editor.Set(initial);
        Open = true;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw > 0 && vh > 0) Layout(vw, vh);
        else _layoutValid = false;
    }

    public void OpenEdit(uint pinId, float wx, float wy, float wz, string currentText)
    {
        IsEditing = true;
        PinId = pinId;
        Wx = wx; Wy = wy; Wz = wz;
        _coordText = $"({wx:F1}, {wy:F1})";
        _cachedChars = -1;
        _editor.Set(currentText ?? "");
        Open = true;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw > 0 && vh > 0) Layout(vw, vh);
        else _layoutValid = false;
    }

    public void Close(bool playSound = true)
    {
        if (!Open) return;
        Open = false;
        _layoutValid = false;
        _hoverBtn = 0;
        _pressBtn = 0;
        _lastDrawTick = 0;
        if (playSound) UiSound.PlayClose();
        OnClose?.Invoke();
    }

    public void Commit()
    {
        if (!Open) return;
        bool editing = IsEditing;
        uint id = PinId;
        float wx = Wx, wy = Wy, wz = Wz;
        string text = _editor.Text;
        Open = false;
        _layoutValid = false;
        _pressBtn = 0;
        _lastDrawTick = 0;
        UiSound.PlayButton();
        OnSave?.Invoke(editing, id, wx, wy, wz, text);
        OnClose?.Invoke();
    }

    public void DeleteCurrent()
    {
        if (!Open || !IsEditing) return;
        uint id = PinId;
        Open = false;
        _layoutValid = false;
        _pressBtn = 0;
        _lastDrawTick = 0;
        UiSound.PlayButton();
        OnDelete?.Invoke(id);
        OnClose?.Invoke();
    }

    public bool Contains(float px, float py) => Open; // Modal scrim absorbs clicks while open

    public void Layout(int vw, int vh)
    {
        float s = ChromeScale;
        _w = Math.Clamp(480f * s, 320f * s, MathF.Max(320f * s, vw - 40f * s));
        _h = Math.Clamp(320f * s, 240f * s, MathF.Max(240f * s, vh - 40f * s));
        _x = MathF.Round((vw - _w) * 0.5f);
        _y = MathF.Round((vh - _h) * 0.5f);

        float pad = 12f * s;
        float hdrH = 30f * s;
        float ftrH = 38f * s;

        _closeX1 = _x + _w - 6f * s;
        _closeX0 = _closeX1 - 22f * s;
        _closeY0 = _y + 4f * s;
        _closeY1 = _y + hdrH - 4f * s;

        _edX = _x + pad;
        _edY = _y + hdrH + 6f * s;
        _edW = _w - pad * 2f;
        _edH = _h - hdrH - ftrH - 12f * s;

        float btnH = 26f * s;
        float btnY0 = _y + _h - ftrH + (ftrH - btnH) * 0.5f;
        float btnY1 = btnY0 + btnH;
        float btnW = 84f * s;
        float gap = 8f * s;

        _saveX1 = _x + _w - pad;
        _saveX0 = _saveX1 - btnW;
        _saveY0 = btnY0; _saveY1 = btnY1;

        _cancelX1 = _saveX0 - gap;
        _cancelX0 = _cancelX1 - btnW;
        _cancelY0 = btnY0; _cancelY1 = btnY1;

        _delX0 = _x + pad;
        _delX1 = _delX0 + 76f * s;
        _delY0 = btnY0; _delY1 = btnY1;
        _layoutValid = true;
    }

    /// <summary>Draw the fullscreen modal backdrop scrim behind the card frame.</summary>
    public void DrawScrim(VertexBatch scrim, int vw, int vh)
    {
        if (!Open) return;
        scrim.Rect(0f, 0f, vw, vh, 0f, 0f, 0f, 0.48f);
    }

    public void Draw(Skin? skin, VertexBatch b, GlyphAtlas text, GlyphAtlas small, int vw, int vh)
    {
        if (!Open) return;
        Layout(vw, vh);
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        float dt = _lastDrawTick != 0 ? Math.Clamp((float)((double)(now - _lastDrawTick) / System.Diagnostics.Stopwatch.Frequency), 0f, 0.1f) : 0f;
        _lastDrawTick = now;

        float s = ChromeScale;
        float bgAlpha = Math.Clamp(MapKnobs.FullOpacity.V, 0.25f, 1f);

        // Card frame & header bar (native art or flat theme palette)
        float hdrH = 30f * s;
        UiChrome.Frame(b, skin, _x, _y, _x + _w, _y + _h, bgAlpha);
        UiChrome.Header(b, skin, _x, _y, _x + _w, _y + hdrH, bgAlpha);

        string title = IsEditing ? "Edit Map Pin" : "Add Map Pin";
        float titleBase = _y + (hdrH - text.LineHeight) * 0.5f + text.Ascent;
        UiText.Draw(b, text, title, _x + 12f * s, titleBase, Hi, _closeX0 - 8f * s);

        float tw = UiText.Measure(text, title);
        float coordBase = _y + (hdrH - small.LineHeight) * 0.5f + small.Ascent;
        UiText.Draw(b, small, _coordText, _x + 20f * s + tw, coordBase, Tx2, _closeX0 - 8f * s);

        // Close button
        UiChrome.Close(b, skin, small, _closeX0, _closeY0, _closeX1, _closeY1, _hoverBtn == 4, 1f, _hoverBtn == 4 && _pressBtn == 4);

        // Multiline text editor
        UiChrome.Edit(b, skin, _edX, _edY, _edX + _edW, _edY + _edH, focused: true, alpha: bgAlpha);
        _editor.Scroll.Native = skin != null;
        _editor.Scroll.Scale = s;
        _editor.Scroll.Smooth = UiMotion.SmoothScroll;
        _editor.Scroll.TickSmooth(dt);
        _editor.Draw(b, small, _edX, _edY, _edW, _edH, 6f * s, 1f, focused: true,
                     placeholder: "Type or paste your map pin note (Enter for newline, Ctrl+Enter to save)...",
                     skin: skin, scrollHot: _scrollHot);

        // Footer status & buttons
        float ftrY = _y + _h - 38f * s;
        if (skin == null)
            Fill(b, _x + 1f, ftrY, _x + _w - 1f, ftrY + 1f, Border, bgAlpha);

        if (IsEditing)
            DrawButton(b, skin, small, _delX0, _delY0, _delX1, _delY1, "Delete", active: false, hot: _hoverBtn == 3, Warn, danger: true, pressed: _hoverBtn == 3 && _pressBtn == 3);

        // Character & line count (helpful for legacy free-text prompt limits)
        int chars = _editor.Length;
        int lines = Math.Max(1, _editor.RowCount);
        if (chars != _cachedChars || lines != _cachedLines)
        {
            _cachedChars = chars;
            _cachedLines = lines;
            _cachedStatus = $"{chars} chars · {lines}L  (Ctrl+Enter: Save)";
        }
        float infoX = IsEditing ? _delX1 + 10f * s : _x + 12f * s;
        float infoY = _saveY0 + (_saveY1 - _saveY0 - small.LineHeight) * 0.5f + small.Ascent;
        UiText.Draw(b, small, _cachedStatus, infoX, infoY, Tx3, _cancelX0 - 8f * s);

        DrawButton(b, skin, small, _cancelX0, _cancelY0, _cancelX1, _cancelY1, "Cancel", active: false, hot: _hoverBtn == 2, Tx, pressed: _hoverBtn == 2 && _pressBtn == 2);
        DrawButton(b, skin, small, _saveX0, _saveY0, _saveX1, _saveY1, IsEditing ? "Save" : "Add Pin", active: true, hot: _hoverBtn == 1, Hi, pressed: _hoverBtn == 1 && _pressBtn == 1);
    }

    private static void DrawButton(VertexBatch b, Skin? skin, GlyphAtlas font, float x0, float y0, float x1, float y1,
                                   string label, bool active, bool hot, ChromeCol fg, bool danger = false, bool pressed = false)
    {
        UiChrome.Button(b, skin, x0, y0, x1, y1, active, hot, danger, pressed: pressed);
        float po = UiChrome.PressOffset(pressed);
        float lw = UiText.Measure(font, label);
        float bx = x0 + (x1 - x0 - lw) * 0.5f + po;
        float by = y0 + (y1 - y0 - font.LineHeight) * 0.5f + font.Ascent + po;
        UiText.Draw(b, font, label, bx, by, hot ? Hi : fg, x1 - 2f);
    }

    public bool MouseButton(bool down, int btn, int mx, int my, int mods, int clicks, GlyphAtlas? small)
    {
        if (!Open) return false;
        if (btn != BtnLeft || !_layoutValid) return true;

        float pad = 6f * ChromeScale;
        if (!down)
        {
            int pressed = _pressBtn;
            _pressBtn = 0;
            _editor.MouseUp();
            if (pressed == 1 && InRect(mx, my, _saveX0, _saveY0, _saveX1, _saveY1)) { Commit(); return true; }
            if ((pressed == 2 && InRect(mx, my, _cancelX0, _cancelY0, _cancelX1, _cancelY1))
                || (pressed == 4 && InRect(mx, my, _closeX0, _closeY0, _closeX1, _closeY1)))
            {
                Close();
                return true;
            }
            if (pressed == 3 && IsEditing && InRect(mx, my, _delX0, _delY0, _delX1, _delY1)) { DeleteCurrent(); return true; }
            return true;
        }
        if (_editor.MouseDown(small, _edX, _edY, _edW, _edH, pad, mx, my, (mods & SdlKeymod.Shift) != 0, clicks))
            return true;

        if (InRect(mx, my, _saveX0, _saveY0, _saveX1, _saveY1)) { _pressBtn = 1; return true; }
        if (InRect(mx, my, _cancelX0, _cancelY0, _cancelX1, _cancelY1)) { _pressBtn = 2; return true; }
        if (IsEditing && InRect(mx, my, _delX0, _delY0, _delX1, _delY1)) { _pressBtn = 3; return true; }
        if (InRect(mx, my, _closeX0, _closeY0, _closeX1, _closeY1)) { _pressBtn = 4; return true; }

        // Clicking outside modal card keeps modal open so an accidental misclick never loses a long note.
        return true;
    }

    public bool MouseMove(int mx, int my, GlyphAtlas? small)
    {
        if (!Open) return false;
        if (!_layoutValid) return true;
        float pad = 6f * ChromeScale;
        _scrollHot = _editor.Scroll.Contains(mx, my);
        if (_editor.MouseMove(small, _edX, _edY, _edW, _edH, pad, mx, my))
            return true;

        _hoverBtn = InRect(mx, my, _saveX0, _saveY0, _saveX1, _saveY1) ? 1
                  : InRect(mx, my, _cancelX0, _cancelY0, _cancelX1, _cancelY1) ? 2
                  : (IsEditing && InRect(mx, my, _delX0, _delY0, _delX1, _delY1)) ? 3
                  : InRect(mx, my, _closeX0, _closeY0, _closeX1, _closeY1) ? 4
                  : 0;
        return true;
    }

    public bool MouseWheel(int dy, GlyphAtlas? small)
    {
        if (!Open) return false;
        _editor.MouseWheel(dy, small);
        return true;
    }

    /// <summary>Escape, the window's <see cref="Window.OnEscape"/>: closes the editor unsaved. False while it is shut,
    /// so Escape falls to the window below.</summary>
    public bool Escape()
    {
        if (!Open) return false;
        Close();
        return true;
    }

    /// <summary>The game window lost focus: ends a text-selection or scrollbar drag and a held button whose release
    /// will not arrive. The note stays open, as a misclick never loses it.</summary>
    public void CancelPointer()
    {
        _pressBtn = 0;
        _editor.MouseUp();
    }

    public bool Key(uint sdlKey, int sdlMods, GlyphAtlas? small)
    {
        if (!Open) return false;
        if (sdlKey == KeyEscape) return Escape();
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0;
        if (ctrl && (sdlKey == KeyReturn || sdlKey == KeyKpEnter))
        {
            Commit();
            return true;
        }
        float pad = 6f * ChromeScale;
        _editor.Key(sdlKey, sdlMods, small, _editor.WrapWidth(_edW, pad), MathF.Max(20f, _edH - pad * 2f), out _);
        return true;
    }

    public void Type(string s)
    {
        if (!Open || string.IsNullOrEmpty(s)) return;
        _editor.Insert(s);
    }

    private static bool InRect(float px, float py, float x0, float y0, float x1, float y1)
        => px >= x0 && px <= x1 && py >= y0 && py <= y1;
}
