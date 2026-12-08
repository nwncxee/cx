using System;
using System.Globalization;
using CX.Engine;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>The panel's text entry and keys: a field or list item being typed (with caret, selection, clipboard and
/// key-row function keys), its commit, and the keys the panel takes while it owns the keyboard.</summary>
public sealed partial class KnobPanel
{
    /// <summary>The panel wants typed text: a field edit, an open searchable list, or the header search box.</summary>
    public bool Editing => _editRow != null || Drop.Searching || _searchFocused;
    public string EditText => _editText;
    public int EditCaret => _editCaret;
    public int EditAnchor => _editAnchor;
    public bool EditingRow(Row r) => ReferenceEquals(_editRow, r);

    private void BeginEdit(Row r, string seed)
    {
        _editRow = r; _editText = seed;
        _editCaret = seed.Length; _editAnchor = seed.Length; _editScroll = 0;
        _grab = null;
    }

    private void ClearEdit() { _editRow = null; _editText = ""; _editCaret = 0; _editAnchor = 0; _editScroll = 0; }

    /// <summary>Longest text a box takes: a field or a consumer's label (a quickbar key row holds twelve chords), and
    /// a list item (a chat shortcut holds a whole emote).</summary>
    public const int EditMax = 240, ItemMax = 240;

    /// <summary>Typed text (finished UTF-8 from the host): inserted at the caret (replacing any selection), capped at
    /// <see cref="EditMax"/> chars (<see cref="ItemMax"/> in a list item).</summary>
    public void EditInsert(string s)
    {
        if (Drop.Searching) { Drop.Type(s); return; }
        if (_searchFocused) { if (_search.Insert(s)) OnSearchTextChanged(); return; }
        if (_editRow == null || string.IsNullOrEmpty(s)) return;
        int max = _editRow.Kind == RowKind.Item ? ItemMax : EditMax;
        Span<char> clean = s.Length <= 256 ? stackalloc char[s.Length] : new char[s.Length];
        int n = 0;
        foreach (char c in s)
            if (c >= ' ' && c != '\n' && c != '\r') clean[n++] = c;
        if (n == 0) return;
        DeleteSelection();
        int room = max - _editText.Length;
        if (room <= 0) return;
        if (n > room)
        {
            n = room;
            if (n > 0 && char.IsHighSurrogate(clean[n - 1])) n--;
            if (n <= 0) return;
        }
        _editText = _editText.Insert(_editCaret, new string(clean[..n]));
        _editCaret += n;
        _editAnchor = _editCaret;
    }

    public void EditBackspace()
    {
        if (Drop.Searching) { Drop.Backspace(); return; }
        if (_searchFocused) { if (_search.Backspace()) OnSearchTextChanged(); return; }
        if (_editRow == null) return;
        if (DeleteSelection()) return;
        if (_editCaret <= 0) return;
        int prev = PrevChar(_editText, _editCaret);
        _editText = _editText.Remove(prev, _editCaret - prev);
        _editCaret = _editAnchor = prev;
    }

    public void EditDelete()
    {
        if (_editRow == null) return;
        if (DeleteSelection()) return;
        if (_editCaret >= _editText.Length) return;
        int next = NextChar(_editText, _editCaret);
        _editText = _editText.Remove(_editCaret, next - _editCaret);
        _editAnchor = _editCaret;
    }

    private bool DeleteSelection()
    {
        if (_editAnchor == _editCaret) return false;
        int a = Math.Min(_editAnchor, _editCaret), z = Math.Max(_editAnchor, _editCaret);
        _editText = _editText.Remove(a, z - a);
        _editCaret = _editAnchor = a;
        return true;
    }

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

    /// <summary>A press inside the active edit box places the caret without committing. False when the press landed
    /// elsewhere.</summary>
    private bool ClickInEditBox(float mx, float my)
    {
        Row? r = _editRow;
        if (r == null || my < List.Y || my >= List.Y + List.H) return false;
        float top = RowTop(r), x0, x1, y0, y1, tx0, tclip;
        if (r.Kind == RowKind.Item)
        {
            ItemRect(r, top, out x0, out x1, out y0, out y1);
            tx0 = x0 + 0.4f * Em; tclip = x1 - 0.3f * Em;
        }
        else if (r.Ctl == KnobKind.Slider)
        {
            ValueRect(r, top, out x0, out x1, out y0, out y1);
            tx0 = x0 + 0.3f * Em; tclip = x1 - 0.2f * Em;
        }
        else
        {
            BoxRect(r, top, out x0, out x1, out y0, out y1);
            tx0 = x0 + 0.4f * Em; tclip = x1 - 0.3f * Em;
        }
        if (!In(mx, my, x0, x1, y0, y1)) return false;
        if (Body != null)
        {
            _editScroll = UiText.ScrollToCaret(Body, _editText, _editCaret, _editScroll, MathF.Max(0f, tclip - tx0 - 2f));
            _editCaret = _editAnchor = UiText.IndexAt(Body, _editText, _editScroll, mx - tx0);
        }
        return true;
    }

    /// <summary>Draw the active edit text scrolled to keep the caret in view, with any selection highlight and the
    /// caret bar. Zero-alloc: safe on the render thread.</summary>
    private void DrawEditText(VertexBatch b, GlyphAtlas body, float tx0, float tclip, float by0, float by1, float baseY, float alpha)
    {
        float em = Em;
        float viewW = MathF.Max(0f, tclip - tx0 - 2f);
        _editScroll = UiText.ScrollToCaret(body, _editText, _editCaret, _editScroll, viewW);
        if (_editAnchor != _editCaret)
        {
            int a = Math.Min(_editAnchor, _editCaret), z = Math.Max(_editAnchor, _editCaret);
            float sx0 = a <= _editScroll ? tx0 : tx0 + UiText.MeasureTyped(body, _editText.AsSpan(_editScroll, a - _editScroll));
            float sx1 = z <= _editScroll ? tx0 : tx0 + UiText.MeasureTyped(body, _editText.AsSpan(_editScroll, z - _editScroll));
            if (sx0 < tx0) sx0 = tx0;
            if (sx1 > tclip) sx1 = tclip;
            if (sx1 > sx0) Fill(b, sx0, by0 + 0.2f * em, sx1, by1 - 0.2f * em, Selected, alpha);
        }
        UiText.DrawTyped(b, body, _editText, _editScroll, tx0, baseY, Tx, tclip, alpha);
        float cx = tx0 + UiText.MeasureTyped(body, _editText.AsSpan(_editScroll, _editCaret - _editScroll));
        if (cx > tclip) cx = tclip;
        Fill(b, cx, by0 + 0.2f * em, cx + 1.5f, by1 - 0.2f * em, Hi, alpha);
    }

    /// <summary>Commit: a searching list accepts its top match; a consumer text row hands the text to
    /// <see cref="CommitLabel"/> and a consumer slider parses it for <see cref="ApplyValue"/>; a knob's text goes
    /// through its own Parse (a slider clamps, a swatch wants rrggbbaa, a channel row takes 0–255); a list item
    /// replaces its entry, appends from the add box, or is removed by an empty commit. Else the old value stands.</summary>
    public void CommitEdit() => Commit();

    /// <summary><see cref="CommitEdit"/>; true when a list gained or lost an item, so every row below it moved.</summary>
    private bool Commit()
    {
        if (Drop.Searching)
        {
            Row? dr = Drop.Tag as Row;
            int i = Drop.Accept();
            if (i >= 0 && dr != null) PickChoice(dr, i);
            return false;
        }
        Row? r = _editRow; string t = _editText;
        ClearEdit();
        if (r == null) return false;
        if (r.Kind == RowKind.Item) return CommitItem(r, t.Trim());
        if (t.Length == 0) return false;
        if (r.K == null)
        {
            if (r.Ctl == KnobKind.Text) CommitLabel?.Invoke(r, t);
            else if (float.TryParse(t, NumberStyles.Float, CultureInfo.InvariantCulture, out float v)) Apply(r, v);
            return false;
        }
        if (r.Kind == RowKind.Channel)
        {
            if (int.TryParse(t, NumberStyles.Integer, CultureInfo.InvariantCulture, out int v)) SetChannel(r, v);
            return false;
        }
        if (r.K.Parse(t))
        {
            r.Dirty = true;
            if (r.K.Effect == Effect.Restart) RefreshRestartSummary();
        }
        return false;
    }

    /// <summary>A list item's edit as a set of the whole list, then a relayout; true when the item count changed.</summary>
    private bool CommitItem(Row r, string t)
    {
        if (r.K is not Knob<TextList> kl) return false;
        TextList v = kl.V;
        TextList next = r.Item >= v.Count ? v.Add(t) : v.With(r.Item, t);
        if (!next.Equals(v)) kl.Set(next);
        LayoutRows();
        return next.Count != v.Count;
    }

    /// <summary>Enter in a list's add box after an append: open the new add box, scrolled into view, so entries can be
    /// typed one after another.</summary>
    private void KeepAdding(Knob k)
    {
        Row? add = null;
        foreach (Row r in _rows) if (r.Kind == RowKind.Item && r.Adds && ReferenceEquals(r.K, k)) add = r;
        if (add == null) return;
        if (add.Top + add.H > List.Offset + List.H) { List.Offset = add.Top + add.H - List.H; List.Clamp(); }
        BeginEdit(add, "");
    }

    /// <summary>Escape: backs out of an edit, else closes an open list.</summary>
    public void CancelEdit()
    {
        if (_editRow != null) { ClearEdit(); return; }
        if (Drop.Open) Drop.Close();
    }

    /// <summary>SDL keycodes the panel acts on.</summary>
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeyKpEnter = 0x40000058, KeyBackspace = 0x08;  // not-an-offset: SDL key/event code
    private const uint KeyDelete = 0x7F, KeyRight = 0x4000004F, KeyLeft = 0x40000050;  // not-an-offset: SDL key/event code
    private const uint KeyHome = 0x4000004A, KeyEnd = 0x4000004D;  // not-an-offset: SDL key/event code
    private const uint KeyA = 'a', KeyC = 'c', KeyV = 'v', KeyX = 'x';
    private const uint KeyF1 = 0x4000003A, KeyF12 = 0x40000045;  // not-an-offset: SDL key/event code

    /// <summary>A key while the panel owns the keyboard. Escape backs out of an edit, then the list, then the panel.
    /// Returns true when the panel is still open afterwards.</summary>
    public bool Key(uint sdlKey, int sdlMods = 0)
    {
        if (!Open) return false;
        if (_keyKnob != null) { WaitingKey(sdlKey, sdlMods); return Open; }
        bool altGr = (sdlMods & SdlKeymod.LCtrl) != 0 && (sdlMods & SdlKeymod.RAlt) != 0;
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0 && !altGr;
        bool shift = (sdlMods & SdlKeymod.Shift) != 0;
        bool alt = (sdlMods & SdlKeymod.LAlt) != 0 && !altGr;
        if (HasSearchBox && ((ctrl && !alt && sdlKey == KeyF)
            || (!ctrl && !alt && !shift && sdlKey == KeySlash && _editRow == null && !Drop.Searching && !_searchFocused)))
        {
            FocusSearch();
            return Open;
        }
        if (_searchFocused)
        {
            KeySearch(sdlKey, sdlMods);
            return Open;
        }
        if (sdlKey == KeyEscape)
        {
            if (_editRow != null || Drop.Open) CancelEdit();
            else if (SearchActive) ClearSearch();
            else Close();
            return Open;
        }
        if (sdlKey is KeyReturn or KeyKpEnter)
        {
            Knob? adding = _editRow is { Kind: RowKind.Item, Adds: true } ar && _editText.Trim().Length > 0 ? ar.K : null;
            Commit();
            if (adding != null) KeepAdding(adding);
            return Open;
        }
        if (Drop.Searching)
        {
            if (sdlKey == KeyBackspace) Drop.Backspace();
            return Open;
        }
        if (_editRow == null) return Open;
        if (ctrl && !alt)
        {
            switch (sdlKey)
            {
                case KeyA: _editAnchor = 0; _editCaret = _editText.Length; return Open;
                case KeyC:
                    if (_editAnchor != _editCaret)
                    {
                        int a = Math.Min(_editAnchor, _editCaret), z = Math.Max(_editAnchor, _editCaret);
                        CopyText(_editText.Substring(a, z - a));
                    }
                    return Open;
                case KeyX:
                    if (_editAnchor != _editCaret)
                    {
                        int a = Math.Min(_editAnchor, _editCaret), z = Math.Max(_editAnchor, _editCaret);
                        CopyText(_editText.Substring(a, z - a));
                        DeleteSelection();
                    }
                    return Open;
                case KeyV:
                    if (PasteText() is { Length: > 0 } clip) EditInsert(clip);
                    return Open;
            }
        }
        switch (sdlKey)
        {
            case KeyBackspace:
                if (ctrl && _editAnchor == _editCaret) { _editAnchor = WordLeft(_editText, _editCaret); DeleteSelection(); }
                else EditBackspace();
                break;
            case KeyDelete:
                if (ctrl && _editAnchor == _editCaret) { _editAnchor = WordRight(_editText, _editCaret); DeleteSelection(); }
                else EditDelete();
                break;
            case KeyLeft:
                if (!shift && _editAnchor != _editCaret) _editCaret = _editAnchor = Math.Min(_editAnchor, _editCaret);
                else { _editCaret = ctrl ? WordLeft(_editText, _editCaret) : PrevChar(_editText, _editCaret); if (!shift) _editAnchor = _editCaret; }
                break;
            case KeyRight:
                if (!shift && _editAnchor != _editCaret) _editCaret = _editAnchor = Math.Max(_editAnchor, _editCaret);
                else { _editCaret = ctrl ? WordRight(_editText, _editCaret) : NextChar(_editText, _editCaret); if (!shift) _editAnchor = _editCaret; }
                break;
            case KeyHome:
                _editCaret = 0;
                if (!shift) _editAnchor = 0;
                break;
            case KeyEnd:
                _editCaret = _editText.Length;
                if (!shift) _editAnchor = _editCaret;
                break;
            default:
                if (_editRow.K?.BindsKey != null && sdlKey >= KeyF1 && sdlKey <= KeyF12)
                {
                    string prefix = (ctrl ? "Ctrl+" : "") + (shift ? "Shift+" : "") + (alt ? "Alt+" : "");
                    EditInsert(prefix + "F" + (sdlKey - KeyF1 + 1).ToString(CultureInfo.InvariantCulture));
                }
                break;
        }
        return Open;
    }
}
