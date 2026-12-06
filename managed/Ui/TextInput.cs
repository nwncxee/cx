using System;
using System.Diagnostics;
using CX.Engine;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>
/// Shared single-line CX UI text input with caret, selection, word navigation, clipboard (Ctrl+A/C/X/V),
/// click-to-place-caret, drag-to-select, horizontal caret-tracking scroll, and zero-alloc rendering.
/// Leaves Enter, Escape, and Tab to the owning window so dialogs and search bars keep their own commit rules.
/// </summary>
public sealed class TextInput
{
    private const uint KeyBackspace = 0x08;  // not-an-offset: SDL keycode
    private const uint KeyDelete = 0x7F;     // not-an-offset: SDL keycode
    private const uint KeyRight = 0x4000004F; // not-an-offset: SDL keycode
    private const uint KeyLeft = 0x40000050;  // not-an-offset: SDL keycode
    private const uint KeyHome = 0x4000004A;  // not-an-offset: SDL keycode
    private const uint KeyEnd = 0x4000004D;   // not-an-offset: SDL keycode
    private const uint KeyA = 'a', KeyC = 'c', KeyV = 'v', KeyX = 'x';

    internal static Func<string, bool> CopyText = SelectableText.Copy;
    internal static Func<string?> PasteText = SelectableText.Paste;

    private string _text = "";
    private int _caret;
    private int _anchor;
    private int _scroll;
    private bool _dragging;
    private long _blinkResetTick;

    public int MaxLength { get; set; } = 240;
    public Func<char, bool>? AllowChar { get; set; }

    public string Text => _text;
    public int Length => _text.Length;
    public int Caret => _caret;
    public int Anchor => _anchor;
    public int Scroll => _scroll;
    public bool HasSelection => _anchor != _caret;
    public bool Dragging => _dragging;

    public void Set(string? value, bool selectAll = false)
    {
        string s = value ?? "";
        if (s.Length > MaxLength) s = s[..MaxLength];
        _text = s;
        _caret = s.Length;
        _anchor = selectAll ? 0 : s.Length;
        _scroll = 0;
        _dragging = false;
        ResetBlink();
    }

    public void Clear()
    {
        _text = "";
        _caret = 0;
        _anchor = 0;
        _scroll = 0;
        _dragging = false;
        ResetBlink();
    }

    public void SelectAll()
    {
        _anchor = 0;
        _caret = _text.Length;
        ResetBlink();
    }

    public void CollapseToEnd()
    {
        _caret = _anchor = _text.Length;
        _dragging = false;
        ResetBlink();
    }

    /// <summary>Insert typed or pasted text at the caret (replacing any active selection).</summary>
    public bool Insert(string? s)
    {
        if (string.IsNullOrEmpty(s)) return false;
        Span<char> clean = s.Length <= 256 ? stackalloc char[s.Length] : new char[s.Length];
        int n = 0;
        foreach (char c in s)
        {
            if (c >= ' ' && c != '\n' && c != '\r' && (AllowChar == null || AllowChar(c)))
                clean[n++] = c;
        }
        if (n == 0) return false;

        bool deleted = DeleteSelection();
        int room = MaxLength - _text.Length;
        if (room <= 0) return deleted;
        if (n > room)
        {
            n = room;
            if (n > 0 && char.IsHighSurrogate(clean[n - 1])) n--;
            if (n <= 0) return deleted;
        }

        _text = _text.Insert(_caret, new string(clean[..n]));
        _caret += n;
        _anchor = _caret;
        ResetBlink();
        return true;
    }

    /// <summary>Handle standard text-editing keys: Ctrl+A/C/X/V, Backspace, Delete, Left/Right, Home/End,
    /// Shift selection, and Ctrl word-step/word-delete. Returns true when handled.</summary>
    public bool Key(uint sdlKey, int sdlMods, out bool textChanged)
    {
        textChanged = false;
        bool altGr = (sdlMods & SdlKeymod.LCtrl) != 0 && (sdlMods & SdlKeymod.RAlt) != 0;
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0 && !altGr;
        bool shift = (sdlMods & SdlKeymod.Shift) != 0;
        bool alt = (sdlMods & SdlKeymod.LAlt) != 0 && !altGr;

        if (ctrl && !alt)
        {
            switch (sdlKey)
            {
                case KeyA:
                    _anchor = 0;
                    _caret = _text.Length;
                    ResetBlink();
                    return true;
                case KeyC:
                    if (_anchor != _caret)
                    {
                        int a = Math.Min(_anchor, _caret), z = Math.Max(_anchor, _caret);
                        CopyText(_text.Substring(a, z - a));
                    }
                    return true;
                case KeyX:
                    if (_anchor != _caret)
                    {
                        int a = Math.Min(_anchor, _caret), z = Math.Max(_anchor, _caret);
                        CopyText(_text.Substring(a, z - a));
                        textChanged = DeleteSelection();
                        ResetBlink();
                    }
                    return true;
                case KeyV:
                    if (PasteText() is { Length: > 0 } clip)
                        textChanged = Insert(clip);
                    return true;
            }
        }

        switch (sdlKey)
        {
            case KeyBackspace:
                if (ctrl && _anchor == _caret)
                {
                    _anchor = WordLeft(_text, _caret);
                    textChanged = DeleteSelection();
                }
                else
                {
                    textChanged = Backspace();
                }
                ResetBlink();
                return true;

            case KeyDelete:
                if (ctrl && _anchor == _caret)
                {
                    _anchor = WordRight(_text, _caret);
                    textChanged = DeleteSelection();
                }
                else
                {
                    textChanged = Delete();
                }
                ResetBlink();
                return true;

            case KeyLeft:
                if (!shift && _anchor != _caret)
                {
                    _caret = _anchor = Math.Min(_anchor, _caret);
                }
                else
                {
                    _caret = ctrl ? WordLeft(_text, _caret) : PrevChar(_text, _caret);
                    if (!shift) _anchor = _caret;
                }
                ResetBlink();
                return true;

            case KeyRight:
                if (!shift && _anchor != _caret)
                {
                    _caret = _anchor = Math.Max(_anchor, _caret);
                }
                else
                {
                    _caret = ctrl ? WordRight(_text, _caret) : NextChar(_text, _caret);
                    if (!shift) _anchor = _caret;
                }
                ResetBlink();
                return true;

            case KeyHome:
                _caret = 0;
                if (!shift) _anchor = 0;
                ResetBlink();
                return true;

            case KeyEnd:
                _caret = _text.Length;
                if (!shift) _anchor = _caret;
                ResetBlink();
                return true;

            default:
                return false;
        }
    }

    public bool Backspace()
    {
        if (DeleteSelection()) return true;
        if (_caret <= 0) return false;
        int prev = PrevChar(_text, _caret);
        _text = _text.Remove(prev, _caret - prev);
        _caret = _anchor = prev;
        return true;
    }

    public bool Delete()
    {
        if (DeleteSelection()) return true;
        if (_caret >= _text.Length) return false;
        int next = NextChar(_text, _caret);
        _text = _text.Remove(_caret, next - _caret);
        _anchor = _caret;
        return true;
    }

    /// <summary>Place the caret at <paramref name="mx"/> (or extend selection with Shift, or select all on double-click).</summary>
    public void MouseDown(GlyphAtlas? atlas, float tx0, float tclip, float mx, bool shift = false, bool doubleClick = false)
    {
        if (doubleClick)
        {
            SelectAll();
            _dragging = false;
            return;
        }
        int idx = _text.Length;
        if (atlas != null)
        {
            _scroll = UiText.ScrollToCaret(atlas, _text, _caret, _scroll, MathF.Max(0f, tclip - tx0 - 2f));
            idx = UiText.IndexAt(atlas, _text, _scroll, mx - tx0);
        }
        _caret = idx;
        if (!shift) _anchor = idx;
        _dragging = true;
        ResetBlink();
    }

    public bool MouseMove(GlyphAtlas? atlas, float tx0, float tclip, float mx)
    {
        if (!_dragging || atlas == null) return false;
        _scroll = UiText.ScrollToCaret(atlas, _text, _caret, _scroll, MathF.Max(0f, tclip - tx0 - 2f));
        _caret = UiText.IndexAt(atlas, _text, _scroll, mx - tx0);
        ResetBlink();
        return true;
    }

    public void MouseUp() => _dragging = false;

    /// <summary>Draw the text input contents (placeholder, selection highlight, scrolled text, and caret bar).
    /// Zero-alloc: safe on the render thread.</summary>
    public void Draw(VertexBatch b, GlyphAtlas atlas, float tx0, float tclip, float y0, float y1,
                     float baseY, float alpha, bool focused, string placeholder = "")
    {
        if (_text.Length == 0 && !focused)
        {
            if (placeholder.Length > 0)
                UiText.Draw(b, atlas, placeholder, tx0, baseY, Tx3, tclip, 0.85f * alpha);
            return;
        }

        float viewW = MathF.Max(0f, tclip - tx0 - 2f);
        _scroll = UiText.ScrollToCaret(atlas, _text, _caret, _scroll, viewW);
        float padY = MathF.Max(2f, (y1 - y0) * 0.14f);

        if (focused && _anchor != _caret)
        {
            int a = Math.Min(_anchor, _caret), z = Math.Max(_anchor, _caret);
            float sx0 = a <= _scroll ? tx0 : tx0 + UiText.MeasureTyped(atlas, _text.AsSpan(_scroll, a - _scroll));
            float sx1 = z <= _scroll ? tx0 : tx0 + UiText.MeasureTyped(atlas, _text.AsSpan(_scroll, z - _scroll));
            if (sx0 < tx0) sx0 = tx0;
            if (sx1 > tclip) sx1 = tclip;
            if (sx1 > sx0) Fill(b, sx0, y0 + padY, sx1, y1 - padY, Selected, alpha);
        }

        if (_text.Length > 0)
            UiText.DrawTyped(b, atlas, _text, _scroll, tx0, baseY, Tx, tclip, alpha);
        else if (placeholder.Length > 0)
            UiText.Draw(b, atlas, placeholder, tx0, baseY, Tx3, tclip, 0.55f * alpha);

        if (focused)
        {
            long elapsed = Stopwatch.GetTimestamp() - _blinkResetTick;
            bool caretOn = ((elapsed * 2L) / Stopwatch.Frequency & 1L) == 0;
            if (caretOn)
            {
                float cx = tx0 + UiText.MeasureTyped(atlas, _text.AsSpan(_scroll, _caret - _scroll));
                if (cx > tclip) cx = tclip;
                Fill(b, cx, y0 + padY, cx + 1.5f, y1 - padY, Hi, alpha);
            }
        }
    }

    private bool DeleteSelection()
    {
        if (_anchor == _caret) return false;
        int a = Math.Min(_anchor, _caret), z = Math.Max(_anchor, _caret);
        _text = _text.Remove(a, z - a);
        _caret = _anchor = a;
        return true;
    }

    private void ResetBlink() => _blinkResetTick = Stopwatch.GetTimestamp();

    private static int PrevChar(string s, int i)
    {
        if (i <= 0) return 0;
        int p = i - 1;
        if (p > 0 && char.IsLowSurrogate(s[p]) && char.IsHighSurrogate(s[p - 1])) p--;
        return p;
    }

    private static int NextChar(string s, int i)
    {
        if (i >= s.Length) return s.Length;
        int p = i + 1;
        if (p < s.Length && char.IsHighSurrogate(s[i]) && char.IsLowSurrogate(s[p])) p++;
        return p;
    }

    private static int WordLeft(string s, int p)
    {
        while (p > 0 && char.IsWhiteSpace(s[p - 1])) p--;
        while (p > 0 && !char.IsWhiteSpace(s[p - 1])) p--;
        return p;
    }

    private static int WordRight(string s, int p)
    {
        while (p < s.Length && char.IsWhiteSpace(s[p])) p++;
        while (p < s.Length && !char.IsWhiteSpace(s[p])) p++;
        return p;
    }
}
