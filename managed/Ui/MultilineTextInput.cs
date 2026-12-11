using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>
/// Reusable multiline, word-wrapped, vertically scrollable CX text editor with caret, multi-line selection,
/// clipboard (Ctrl+A/C/X/V preserving newlines), word navigation, Up/Down/Home/End/PgUp/PgDn, mouse drag-select,
/// bounded undo/redo, and zero-alloc steady-frame rendering. Supports arbitrarily long text (default 64 KiB) so
/// legacy servers using map pins as free-text input fields work without truncation.
/// Leaves Escape, Tab, and Ctrl+Enter to the owning window.
/// </summary>
public sealed class MultilineTextInput
{
    private const uint KeyBackspace = 0x08;   // not-an-offset: SDL keycode
    private const uint KeyReturn = 0x0D;      // not-an-offset: SDL keycode
    private const uint KeyUp = 0x40000052;    // not-an-offset: SDL keycode
    private const uint KeyHome = 0x4000004A;  // not-an-offset: SDL keycode
    private const uint KeyEnd = 0x4000004D;   // not-an-offset: SDL keycode
    private const uint KeyC = 'c', KeyY = 'y', KeyZ = 'z';

    private const int UndoCap = 64;

    private readonly record struct Snapshot(string Text, int Caret, int Anchor);

    internal static Func<string, bool> CopyText = SelectableText.Copy;
    internal static Func<string?> PasteText = SelectableText.Paste;

    private string _text = "";
    private int _caret;
    private int _anchor;
    private int _textGen = 1;
    private bool _dragging;
    private float _desiredX = -1f;
    private bool _scrollToCaret;
    private long _blinkResetTick;

    private readonly List<RustWrapRow> _rows = new(32);
    private int _layoutGen = -1;
    private float _layoutWrapW = -1f;
    private GlyphAtlas? _layoutAtlas;

    private readonly List<Snapshot> _undo = new(16);
    private readonly List<Snapshot> _redo = new(16);

    public readonly ScrollColumn Scroll = new() { Smooth = true };

    public int MaxLength { get; set; } = 65535;
    public string Text => _text;
    public int Length => _text.Length;
    public int Caret => _caret;
    public int Anchor => _anchor;
    public bool HasSelection => _anchor != _caret;
    public bool Dragging => _dragging;
    public int RowCount => _rows.Count;

    public void Set(string? value, bool selectAll = false)
    {
        string norm = Normalize(value ?? "");
        if (norm.Length > MaxLength)
        {
            int cut = RustHost.UiTextTruncateFit(norm.AsSpan(), MaxLength);
            norm = norm[..cut];
        }
        _text = norm;
        _caret = norm.Length;
        _anchor = selectAll ? 0 : norm.Length;
        _dragging = false;
        _desiredX = -1f;
        _undo.Clear();
        _redo.Clear();
        Scroll.Reset();
        _textGen++;
        _scrollToCaret = true;
        ResetBlink();
    }

    public void Clear() => Set("");

    public void SelectAll()
    {
        _anchor = 0;
        _caret = _text.Length;
        _desiredX = -1f;
        ResetBlink();
    }

    public bool Insert(string? s)
    {
        if (string.IsNullOrEmpty(s)) return false;
        string clean = Normalize(s);
        if (clean.Length == 0) return false;

        PushUndo();
        bool deleted = DeleteSelectionCore();
        int room = MaxLength - _text.Length;
        if (room <= 0)
        {
            if (!deleted) PopLastUndo();
            else { _textGen++; _scrollToCaret = true; ResetBlink(); }
            return deleted;
        }
        if (clean.Length > room)
        {
            int n = RustHost.UiTextTruncateFit(clean.AsSpan(), room);
            if (n <= 0)
            {
                if (!deleted) PopLastUndo();
                else { _textGen++; _scrollToCaret = true; ResetBlink(); }
                return deleted;
            }
            clean = clean[..n];
        }
        _text = _text.Insert(_caret, clean);
        _caret += clean.Length;
        _anchor = _caret;
        _desiredX = -1f;
        _textGen++;
        _scrollToCaret = true;
        ResetBlink();
        return true;
    }

    /// <summary>Handle editing and navigation keys. Returns true when consumed; leaves Escape, Tab, and Ctrl+Enter to caller.</summary>
    public bool Key(uint sdlKey, int sdlMods, GlyphAtlas? atlas, float wrapW, float viewH, out bool textChanged)
    {
        textChanged = false;
        byte act = RustHost.UiTextKeyClassify(sdlKey, sdlMods, multiline: true);
        if (act == RustHost.UiTextActNone) return false;

        bool altGr = (sdlMods & SdlKeymod.LCtrl) != 0 && (sdlMods & SdlKeymod.RAlt) != 0;
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0 && !altGr;
        bool shift = (sdlMods & SdlKeymod.Shift) != 0;

        switch (act)
        {
            case RustHost.UiTextActSelectAll:
                SelectAll();
                return true;

            case RustHost.UiTextActCopy:
                if (_anchor != _caret)
                {
                    RustHost.UiTextSelBounds(_anchor, _caret, _text.Length, out int a, out int z);
                    CopyText(_text.Substring(a, z - a));
                }
                return true;

            case RustHost.UiTextActCut:
                if (_anchor != _caret)
                {
                    RustHost.UiTextSelBounds(_anchor, _caret, _text.Length, out int a, out int z);
                    CopyText(_text.Substring(a, z - a));
                    PushUndo();
                    textChanged = DeleteSelectionCore();
                    if (textChanged) { _textGen++; _scrollToCaret = true; }
                    _desiredX = -1f;
                    ResetBlink();
                }
                return true;

            case RustHost.UiTextActPaste:
                if (PasteText() is { Length: > 0 } clip)
                    textChanged = Insert(clip);
                return true;

            case RustHost.UiTextActUndo:
                textChanged = Undo();
                return true;

            case RustHost.UiTextActRedo:
                textChanged = Redo();
                return true;

            case RustHost.UiTextActNewline:
                textChanged = Insert("\n");
                return true;

            case RustHost.UiTextActBackspace:
                PushUndo();
                if (ctrl && _anchor == _caret) _anchor = WordLeft(_text, _caret);
                textChanged = DeleteSelectionCore() || BackspaceCore();
                if (!textChanged) PopLastUndo();
                else { _textGen++; _scrollToCaret = true; }
                _desiredX = -1f;
                ResetBlink();
                return true;

            case RustHost.UiTextActDelete:
                PushUndo();
                if (ctrl && _anchor == _caret) _anchor = WordRight(_text, _caret);
                textChanged = DeleteSelectionCore() || DeleteCore();
                if (!textChanged) PopLastUndo();
                else { _textGen++; _scrollToCaret = true; }
                _desiredX = -1f;
                ResetBlink();
                return true;

            case RustHost.UiTextActLeft:
                if (!shift && _anchor != _caret)
                {
                    RustHost.UiTextSelBounds(_anchor, _caret, _text.Length, out int lo, out _);
                    _caret = _anchor = lo;
                }
                else
                {
                    _caret = ctrl ? WordLeft(_text, _caret) : PrevChar(_text, _caret);
                    if (!shift) _anchor = _caret;
                }
                _desiredX = -1f;
                _scrollToCaret = true;
                ResetBlink();
                return true;

            case RustHost.UiTextActRight:
                if (!shift && _anchor != _caret)
                {
                    RustHost.UiTextSelBounds(_anchor, _caret, _text.Length, out _, out int hi);
                    _caret = _anchor = hi;
                }
                else
                {
                    _caret = ctrl ? WordRight(_text, _caret) : NextChar(_text, _caret);
                    if (!shift) _anchor = _caret;
                }
                _desiredX = -1f;
                _scrollToCaret = true;
                ResetBlink();
                return true;

            case RustHost.UiTextActUp:
                MoveVertical(atlas, wrapW, -1, shift);
                return true;

            case RustHost.UiTextActDown:
                MoveVertical(atlas, wrapW, 1, shift);
                return true;

            case RustHost.UiTextActPageUp:
            {
                int lines = atlas != null && atlas.LineHeight > 0f ? Math.Max(1, (int)(viewH / atlas.LineHeight)) : 5;
                MoveVertical(atlas, wrapW, -lines, shift);
                return true;
            }

            case RustHost.UiTextActPageDown:
            {
                int lines = atlas != null && atlas.LineHeight > 0f ? Math.Max(1, (int)(viewH / atlas.LineHeight)) : 5;
                MoveVertical(atlas, wrapW, lines, shift);
                return true;
            }

            case RustHost.UiTextActHome:
                if (ctrl) _caret = 0;
                else
                {
                    EnsureLayout(atlas, wrapW);
                    int r = FindCaretRow(_caret);
                    _caret = r >= 0 && r < _rows.Count ? _rows[r].Start : 0;
                }
                if (!shift) _anchor = _caret;
                _desiredX = -1f;
                _scrollToCaret = true;
                ResetBlink();
                return true;

            case RustHost.UiTextActEnd:
                if (ctrl) _caret = _text.Length;
                else
                {
                    EnsureLayout(atlas, wrapW);
                    int r = FindCaretRow(_caret);
                    _caret = r >= 0 && r < _rows.Count ? _rows[r].End : _text.Length;
                }
                if (!shift) _anchor = _caret;
                _desiredX = -1f;
                _scrollToCaret = true;
                ResetBlink();
                return true;

            default:
                return false;
        }
    }

    public bool MouseDown(GlyphAtlas? atlas, float x, float y, float w, float h, float pad, float mx, float my, bool shift, int clicks)
    {
        Scroll.SetRect(x, y, w, h);
        if (Scroll.MouseDown(mx, my)) return true;
        if (!Scroll.Contains(mx, my)) return false;

        float wrapW = WrapWidth(w, pad);
        EnsureLayout(atlas, wrapW);
        int idx = HitIndex(atlas, x + pad, y + pad, mx, my);

        if (clicks >= 3)
        {
            RustHost.UiTextParagraphBounds(_text, idx, out int start, out int end);
            _anchor = start;
            _caret = end;
            _dragging = false;
        }
        else if (clicks == 2)
        {
            SelectWordAt(idx);
            _dragging = false;
        }
        else
        {
            _caret = idx;
            if (!shift) _anchor = idx;
            _dragging = true;
        }
        _desiredX = -1f;
        _scrollToCaret = true;
        ResetBlink();
        return true;
    }

    public bool MouseMove(GlyphAtlas? atlas, float x, float y, float w, float h, float pad, float mx, float my)
    {
        Scroll.SetRect(x, y, w, h);
        if (Scroll.MouseMove(mx, my)) return true;
        if (!_dragging) return false;
        float wrapW = WrapWidth(w, pad);
        EnsureLayout(atlas, wrapW);
        _caret = HitIndex(atlas, x + pad, y + pad, mx, my);
        _desiredX = -1f;
        _scrollToCaret = true;
        ResetBlink();
        return true;
    }

    public bool MouseUp()
    {
        bool had = Scroll.MouseUp() || _dragging;
        _dragging = false;
        return had;
    }

    public bool MouseWheel(int dy, GlyphAtlas? atlas)
    {
        float step = (atlas != null && atlas.LineHeight > 0f ? atlas.LineHeight : 16f) * 2.5f;
        return Scroll.MouseWheel(dy, step);
    }

    /// <summary>Draw the multiline editor contents, selection, blinking caret, and scrollbar. Zero-alloc on steady frames.</summary>
    public void Draw(VertexBatch b, GlyphAtlas atlas, float x, float y, float w, float h, float pad,
                     float alpha, bool focused, Skin? skin = null, bool scrollHot = false, string placeholder = "")
    {
        float lh = MathF.Max(1f, atlas.LineHeight);
        float wrapW = WrapWidth(w, pad);
        EnsureLayout(atlas, wrapW);

        Scroll.SetRect(x, y, w, h);
        Scroll.ContentH = MathF.Max(lh, _rows.Count * lh + pad * 2f);
        Scroll.Clamp();

        if (_scrollToCaret)
        {
            _scrollToCaret = false;
            EnsureCaretVisible(lh, pad, h);
        }

        float viewX0 = x + pad;
        float viewX1 = x + w - pad - (Scroll.Overflows ? Scroll.Width + 2f : 0f);
        if (viewX1 < viewX0) viewX1 = viewX0;

        b.ClipX(x + 1f, viewX1 + 2f);
        b.ClipY(y + 1f, y + h - 1f);

        float dispOff = Scroll.DisplayOffset;

        if (_text.Length == 0 && placeholder.Length > 0)
        {
            float baseY = y + pad - dispOff + atlas.Ascent;
            UiText.Draw(b, atlas, placeholder, viewX0, baseY, Tx3, viewX1, (focused ? 0.55f : 0.85f) * alpha);
        }

        int selA = Math.Min(_anchor, _caret), selZ = Math.Max(_anchor, _caret);
        int firstRow = Math.Max(0, (int)MathF.Floor((dispOff - pad) / lh));
        int lastRow = Math.Min(_rows.Count - 1, (int)MathF.Ceiling((dispOff + h - pad) / lh));

        for (int r = firstRow; r <= lastRow; r++)
        {
            RustWrapRow row = _rows[r];
            float rowTop = y + pad + r * lh - dispOff;
            float baseY = rowTop + atlas.Ascent;

            if (focused && selA != selZ && selZ >= row.Start && selA <= row.End)
            {
                int ra = Math.Max(selA, row.Start);
                int rz = Math.Min(selZ, row.End);
                float sx0 = viewX0 + UiText.MeasureTyped(atlas, _text.AsSpan(row.Start, ra - row.Start));
                float sx1 = viewX0 + UiText.MeasureTyped(atlas, _text.AsSpan(row.Start, rz - row.Start));
                if (selZ > row.End) sx1 = MathF.Min(viewX1, MathF.Max(sx1 + 5f, sx0 + 5f));
                if (sx1 > sx0) Fill(b, sx0, rowTop, sx1, rowTop + lh, Selected, alpha);
            }

            if (row.End > row.Start)
                UiText.DrawTyped(b, atlas, _text.AsSpan(row.Start, row.End - row.Start), viewX0, baseY, Tx, viewX1 + 2f, alpha);
        }

        if (focused)
        {
            long elapsed = Stopwatch.GetTimestamp() - _blinkResetTick;
            bool caretOn = ((elapsed * 2L) / Stopwatch.Frequency & 1L) == 0;
            if (caretOn)
            {
                int cr = FindCaretRow(_caret);
                if (cr >= 0 && cr < _rows.Count)
                {
                    RustWrapRow row = _rows[cr];
                    float rowTop = y + pad + cr * lh - dispOff;
                    int col = RustHost.UiTextClampColInRow(_caret, row.Start, row.End);
                    float cx = viewX0 + UiText.MeasureTyped(atlas, _text.AsSpan(row.Start, col));
                    if (cx > viewX1) cx = viewX1;
                    Fill(b, cx, rowTop + 1f, cx + 1.5f, rowTop + lh - 1f, Hi, alpha);
                }
            }
        }

        b.ClearClip();
        Scroll.Draw(b, C(Grip, alpha), skin, scrollHot);
    }

    public float WrapWidth(float boxW, float pad)
    {
        float gutter = Scroll.Width + 4f;
        return MathF.Max(24f, boxW - pad * 2f - gutter);
    }

    private void EnsureLayout(GlyphAtlas? atlas, float wrapW)
    {
        if (_layoutGen == _textGen && MathF.Abs(_layoutWrapW - wrapW) < 0.5f && ReferenceEquals(_layoutAtlas, atlas))
            return;
        _layoutGen = _textGen;
        _layoutWrapW = wrapW;
        _layoutAtlas = atlas;
        _rows.Clear();

        if (_text.Length == 0)
        {
            _rows.Add(new RustWrapRow(0, 0, false));
            return;
        }

        int i = 0;
        int len = _text.Length;
        while (i <= len)
        {
            int nl = _text.IndexOf('\n', i);
            int segEnd = nl >= 0 ? nl : len;
            bool hard = nl >= 0;

            if (segEnd == i)
            {
                _rows.Add(new RustWrapRow(i, i, hard));
            }
            else if (atlas == null || wrapW <= 0f)
            {
                _rows.Add(new RustWrapRow(i, segEnd, hard));
            }
            else
            {
                int rowStart = i;
                while (rowStart < segEnd)
                {
                    float pen = 0f;
                    int lastBreak = -1;
                    int pos = rowStart;
                    while (pos < segEnd)
                    {
                        Rune.DecodeFromUtf16(_text.AsSpan(pos, segEnd - pos), out Rune ru, out int used);
                        float adv = atlas.AdvanceOf(ru);
                        if (pos > rowStart && pen + adv > wrapW)
                        {
                            int cut = lastBreak > rowStart ? lastBreak : pos;
                            _rows.Add(new RustWrapRow(rowStart, cut, false));
                            rowStart = cut;
                            while (rowStart < segEnd && _text[rowStart] == ' ' && lastBreak > 0 && rowStart == lastBreak)
                                rowStart++;
                            goto nextWrap;
                        }
                        pen += adv;
                        pos += used;
                        if (ru.Value == ' ') lastBreak = pos;
                    }
                    _rows.Add(new RustWrapRow(rowStart, segEnd, hard));
                    break;
                nextWrap:;
                }
            }

            if (!hard) break;
            i = nl + 1;
            if (i == len)
            {
                _rows.Add(new RustWrapRow(len, len, false));
                break;
            }
        }

        if (_rows.Count == 0) _rows.Add(new RustWrapRow(0, 0, false));
    }

    private int FindCaretRow(int caret)
        => RustHost.UiTextFindCaretRow(CollectionsMarshal.AsSpan(_rows), caret);

    private void MoveVertical(GlyphAtlas? atlas, float wrapW, int deltaRows, bool shift)
    {
        EnsureLayout(atlas, wrapW);
        if (_rows.Count == 0) return;
        int cur = FindCaretRow(_caret);
        if (_desiredX < 0f)
        {
            RustWrapRow row = _rows[cur];
            int col = RustHost.UiTextClampColInRow(_caret, row.Start, row.End);
            _desiredX = atlas != null ? UiText.MeasureTyped(atlas, _text.AsSpan(row.Start, col)) : col * 8f;
        }
        int dst = RustHost.UiTextClampVerticalRow(cur, deltaRows, _rows.Count);
        if (dst == cur)
        {
            _caret = deltaRows < 0 ? 0 : _text.Length;
            _desiredX = -1f;
        }
        else
        {
            RustWrapRow target = _rows[dst];
            _caret = IndexInRow(atlas, target, _desiredX);
        }
        if (!shift) _anchor = _caret;
        _scrollToCaret = true;
        ResetBlink();
    }

    private int HitIndex(GlyphAtlas? atlas, float textX, float textY, float mx, float my)
    {
        if (_rows.Count == 0) return 0;
        float lh = atlas != null && atlas.LineHeight > 0f ? atlas.LineHeight : 16f;
        float contentY = my - textY + Scroll.DisplayOffset;
        int r = Math.Clamp((int)MathF.Floor(contentY / lh), 0, _rows.Count - 1);
        return IndexInRow(atlas, _rows[r], mx - textX);
    }

    private int IndexInRow(GlyphAtlas? atlas, RustWrapRow row, float offsetX)
    {
        if (offsetX <= 0f || row.End <= row.Start) return row.Start;
        if (atlas == null) return Math.Clamp(row.Start + (int)MathF.Round(offsetX / 8f), row.Start, row.End);
        float pen = 0f;
        int i = row.Start;
        while (i < row.End)
        {
            Rune.DecodeFromUtf16(_text.AsSpan(i, row.End - i), out Rune ru, out int used);
            float a = atlas.AdvanceOf(ru);
            if (offsetX < pen + a * 0.5f) return i;
            pen += a;
            i += used;
        }
        return row.End;
    }

    private void EnsureCaretVisible(float lh, float pad, float viewH)
    {
        int r = FindCaretRow(_caret);
        if (r < 0) return;
        Scroll.Offset = RustHost.UiTextEnsureCaretVisible(r, lh, pad, viewH, Scroll.Offset, Scroll.ContentH);
        Scroll.Clamp();
        Scroll.SnapSmooth();
    }

    private void SelectWordAt(int idx)
    {
        RustHost.UiTextSelectWordAt(_text, idx, out int a, out int z);
        _anchor = a;
        _caret = z;
    }

    private bool DeleteSelectionCore()
    {
        if (_anchor == _caret) return false;
        RustHost.UiTextSelBounds(_anchor, _caret, _text.Length, out int a, out int z);
        _text = _text.Remove(a, z - a);
        _caret = _anchor = a;
        return true;
    }

    private bool BackspaceCore()
    {
        if (_caret <= 0) return false;
        int prev = PrevChar(_text, _caret);
        _text = _text.Remove(prev, _caret - prev);
        _caret = _anchor = prev;
        return true;
    }

    private bool DeleteCore()
    {
        if (_caret >= _text.Length) return false;
        int next = NextChar(_text, _caret);
        _text = _text.Remove(_caret, next - _caret);
        _anchor = _caret;
        return true;
    }

    private void PushUndo()
    {
        if (_undo.Count >= UndoCap) _undo.RemoveAt(0);
        _undo.Add(new Snapshot(_text, _caret, _anchor));
        _redo.Clear();
    }

    private void PopLastUndo()
    {
        if (_undo.Count > 0) _undo.RemoveAt(_undo.Count - 1);
    }

    private bool Undo()
    {
        if (_undo.Count == 0) return false;
        _redo.Add(new Snapshot(_text, _caret, _anchor));
        Snapshot s = _undo[^1];
        _undo.RemoveAt(_undo.Count - 1);
        _text = s.Text; _caret = s.Caret; _anchor = s.Anchor;
        _desiredX = -1f;
        _textGen++;
        _scrollToCaret = true;
        ResetBlink();
        return true;
    }

    private bool Redo()
    {
        if (_redo.Count == 0) return false;
        _undo.Add(new Snapshot(_text, _caret, _anchor));
        Snapshot s = _redo[^1];
        _redo.RemoveAt(_redo.Count - 1);
        _text = s.Text; _caret = s.Caret; _anchor = s.Anchor;
        _desiredX = -1f;
        _textGen++;
        _scrollToCaret = true;
        ResetBlink();
        return true;
    }

    private static string Normalize(string s) => RustHost.UiTextNormalizeMultiline(s);

    private void ResetBlink() => _blinkResetTick = Stopwatch.GetTimestamp();

    private static int PrevChar(string s, int i) => RustHost.UiTextPrevChar(s, i);

    private static int NextChar(string s, int i) => RustHost.UiTextNextChar(s, i);

    private static int WordLeft(string s, int p) => RustHost.UiTextWordLeft(s, p);

    private static int WordRight(string s, int p) => RustHost.UiTextWordRight(s, p);

    /// <summary>Off-device self-check: multiline paste normalization, word-wrap navigation, selection/clipboard, undo/redo,
    /// long-text pin capacity, and zero-alloc draw. Oracle: hand-constructed text & cursor indices.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MultilineTextInput.SelfCheck");
        var atlas = new GlyphAtlas { LineHeight = 18, Ascent = 14 };
        for (char c = ' '; c <= '~'; c++) atlas.SetTestGlyph(c, 8f, 6, 12);

        string clip = "";
        var savedCopy = CopyText;
        var savedPaste = PasteText;
        CopyText = s => { clip = s; return true; };
        PasteText = () => clip;
        try
        {
            var ed = new MultilineTextInput();
            ed.Insert("Hello\r\nWorld");
            check.Expect(ed.Text == "Hello\nWorld" && ed.Caret == 11, "CRLF normalizes to LF on insert");

            ed.Key(KeyReturn, 0, atlas, 200f, 100f, out bool ch);
            check.Expect(ch && ed.Text == "Hello\nWorld\n", "Enter inserts a newline");

            check.Expect(!ed.Key(KeyReturn, SdlKeymod.LCtrl, atlas, 200f, 100f, out _), "Ctrl+Enter yields to dialog submit");

            ed.Insert("Third line");
            ed.Key(KeyUp, 0, atlas, 200f, 100f, out _);
            check.Expect(ed.Caret >= 6 && ed.Caret <= 11, $"Up moves to middle row ({ed.Caret})");

            ed.Key(KeyHome, SdlKeymod.LCtrl, atlas, 200f, 100f, out _);
            check.Expect(ed.Caret == 0, "Ctrl+Home moves to start of document");

            ed.Key(KeyEnd, SdlKeymod.LCtrl | SdlKeymod.Shift, atlas, 200f, 100f, out _);
            check.Expect(ed.Anchor == 0 && ed.Caret == ed.Text.Length, "Ctrl+Shift+End selects full document");

            ed.Key(KeyC, SdlKeymod.LCtrl, atlas, 200f, 100f, out _);
            check.Expect(clip == "Hello\nWorld\nThird line", "Ctrl+C copies multiline text verbatim");

            ed.Key(KeyBackspace, 0, atlas, 200f, 100f, out ch);
            check.Expect(ch && ed.Text.Length == 0, "Backspace deletes full selection");

            ed.Key(KeyZ, SdlKeymod.LCtrl, atlas, 200f, 100f, out ch);
            check.Expect(ch && ed.Text == "Hello\nWorld\nThird line", "Ctrl+Z restores deleted text");

            ed.Key(KeyY, SdlKeymod.LCtrl, atlas, 200f, 100f, out ch);
            check.Expect(ch && ed.Text.Length == 0, "Ctrl+Y redoes deletion");

            // Long text parity (legacy servers repurposing map pins as free-text inputs: multi-thousand chars)
            string longBio = new string('A', 4000) + "\n" + new string('B', 4000);
            ed.Set(longBio);
            check.Expect(ed.Text.Length == 8001, "long 8KB multiline note kept verbatim without truncation");

            // Steady-frame Draw allocates nothing
            var batch = new VertexBatch(atlas.SolidU, atlas.SolidV);
            ed.Draw(batch, atlas, 0f, 0f, 300f, 180f, 6f, 1f, true);
            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 50; i++) { batch.Clear(); ed.Draw(batch, atlas, 0f, 0f, 300f, 180f, 6f, 1f, true); }
            long delta = GC.GetAllocatedBytesForCurrentThread() - before;
            check.Expect(delta == 0, $"50 steady draws allocate nothing ({delta} bytes)");
        }
        finally
        {
            CopyText = savedCopy;
            PasteText = savedPaste;
        }
        log.Info(check.Ok ? "MultilineTextInput.SelfCheck: passed" : "MultilineTextInput.SelfCheck: FAILED");
    }
}
