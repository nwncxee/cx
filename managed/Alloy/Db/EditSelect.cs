using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Seam;
using CX.Ui;

namespace CX.Alloy.Db;

/// <summary>Wires <see cref="EditSelect"/>'s hooks: the selection lives on CX's own text document and the
/// highlight is drawn by <see cref="TextQuads"/>.</summary>
public sealed class EditSelectService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks) => EditSelect.Install(log, hooks);
}

/// <summary>Modern editing in the engine's own edit boxes (<c>CGuiEdit</c> and subclasses), <c>ui.textedit</c>: selection, Ctrl+C/X, typing over
/// it, word-wise Ctrl+arrow/Backspace/Delete. The selection is CX state on the edit's <see cref="TextDoc"/>, the caret the engine's; text is only
/// ever REMOVED, through the focused object's key handler one backspace at a time, so a subclass's length cap and formatting still run.
/// ponytail: no undo (vanilla has none either); add an EditBuffer-style snapshot ring if players ask.</summary>
internal static unsafe class EditSelect
{
    /// <summary>The <c>CGuiMan::HandleKeyPress</c> code for Backspace on <paramref name="windows"/>.</summary>
    internal static int BackspaceKey(bool windows) => RustHost.P17DbEditBackspaceKey(windows);

    private const uint KeyReturn = 0x0D, KeyEsc = 0x1B, KeyBackspace = 0x08, KeyDelete = 0x7F, KeyTab = 0x09;  // not-an-offset: SDL key/event code
    private const uint KeyA = 0x61, KeyC = 0x63, KeyV = 0x76, KeyX = 0x78;  // not-an-offset: SDL key/event code
    private const uint KeyRight = 0x4000004F, KeyLeft = 0x40000050, KeyDown = 0x40000051, KeyUp = 0x40000052;  // not-an-offset: SDL key/event code
    private const uint KeyHome = 0x4000004A, KeyEnd = 0x4000004D;  // not-an-offset: SDL key/event code

    private static nint _guiMan;
    private static GuiEditHandleLMouseDownFn* _down;
    private static GuiEditSetFocusFn* _focus;
    private static GuiManHandleMouseMoveFn* _move;
    /// <summary>The edit box last clicked or focused, and its vtable then: live exactly while it still holds the
    /// keyboard (<c>CGuiMan+0x50</c>) under the same vtable -- a freed edit releases the keyboard in its destructor.</summary>
    private static nint _edit, _vtbl;
    private static bool _dragging;
    private static byte[] _joined = new byte[256];

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        if (!Renderer.On) { log.Info("EditSelect: game text boxes keep vanilla editing -- ui.textedit needs the Alloy renderer"); return; }
        _guiMan = Native.Sym(SymbolMap.GuiMan);
        _down = hooks.ChainGuiEditHandleLMouseDown(&OnDown, 0);
        _focus = hooks.ChainGuiEditSetFocus(&OnFocus, 0);
        _move = hooks.ChainGuiManHandleMouseMove(&OnMove, 0);
        bool ok = _guiMan != 0 && _down != null && _focus != null && _move != null && EngineFn.GuiManHandleKeyPress != null;
        if (ok) RustHost.P17DbEditInit(hooks);
        log.Info(ok ? "EditSelect: game text boxes take selection, clipboard and word editing (ui.textedit)"
                    : "EditSelect: a hook or symbol did not resolve -- game text boxes keep vanilla editing");
        if (!ok) _guiMan = 0;
    }

    private static nint GuiMan() => _guiMan == 0 ? 0 : *(nint*)_guiMan;
    private static int Mods() => EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;

    /// <summary>The focused, writable edit box and its document, or false.</summary>
    private static bool Active(out DbId id, out TextDoc d)
    {
        id = default;
        d = null!;
        nint gm = GuiMan();
        if (gm == 0 || _edit == 0 || !UiKnobs.TextEdit.V) return false;
        if (new CGuiMan(gm).KeyboardFocus != _edit || *(nint*)_edit != _vtbl) return false;
        var edit = new CGuiEdit(_edit);
        if (edit.ReadOnly != 0) return false;
        id = Facade.StringId(edit.String.Ptr);
        TextDoc? doc = id.IsNull ? null : TextObjects.Of(id);
        if (doc == null) return false;
        d = doc;
        return true;
    }

    // ---- the engine's hands ----

    /// <summary>Chained <c>CGuiEdit::HandleLMouseDown</c>: the engine places the caret at the hit, then the click
    /// becomes a word (double-click), an extension (shift), or the start of a drag.</summary>
    [UnmanagedCallersOnly]
    private static void OnDown(nint self)
    {
        int oldCaret = -1, oldAnchor = -1;
        if (self == _edit && Active(out _, out TextDoc was)) { oldCaret = CaretAt(was); oldAnchor = was.SelAnchor; }
        if (_down != null && *_down != null) (*_down)(self);
        if (ReadSelect.Down(self, GuiMan(), Mods())) { _dragging = false; return; }
        _edit = self;
        _vtbl = *(nint*)self;
        _dragging = false;
        if (!Active(out DbId id, out TextDoc d)) return;
        int caret = CaretAt(d);
        if (new CGuiMan(GuiMan()).DoubleClick != 0)
        {
            var (a, b) = WordAt(Joined(d), caret);
            SetCaret(id, d, b);
            Anchor(id, d, a);
            return;
        }
        if (oldCaret >= 0 && (Mods() & SdlKeymod.Shift) != 0) { Anchor(id, d, oldAnchor >= 0 ? oldAnchor : oldCaret); return; }
        Anchor(id, d, caret);
        _dragging = true;
    }

    /// <summary>Chained <c>CGuiEdit::SetFocus</c>: Tab or a panel moved the keyboard here; any old selection goes.</summary>
    [UnmanagedCallersOnly]
    private static void OnFocus(nint self)
    {
        if (_focus != null && *_focus != null) (*_focus)(self);
        _edit = self;
        _vtbl = *(nint*)self;
        _dragging = false;
        RustHost.P17DbEditOnFocus(self);
        if (Active(out DbId id, out TextDoc d)) Anchor(id, d, -1);
    }

    /// <summary>Chained <c>CGuiMan::HandleMouseMove</c>: while a drag is held the caret follows the engine's own hit
    /// point, through the same <c>MoveCaretTo</c> a click uses. Over no GUI object at all the caret stays put.</summary>
    [UnmanagedCallersOnly]
    private static void OnMove(nint gm, int x, int y)
    {
        if (_move != null && *_move != null) (*_move)(gm, x, y);
        ReadSelect.Move(gm);
        if (!_dragging) return;
        if (!Active(out DbId id, out TextDoc d)) { _dragging = false; return; }
        var g = new CGuiMan(gm);
        if (g.HitObject == 0) return;
        Span<float> p = g.HitPoint;
        TextSlots.MoveCaretTo(id, new Vector3(p[0], p[1], p[2]));
    }

    /// <summary>The button came up: the drag is over, and a plain click's collapsed anchor clears. From the SDL pump.</summary>
    internal static void MouseUp()
    {
        ReadSelect.Up();
        if (!_dragging) return;
        _dragging = false;
        if (Active(out _, out TextDoc d)) ClearCollapsedAnchor(d);
    }

    /// <summary>Clear <paramref name="d"/>'s anchor when it sits at the caret with no range selected, so an engine
    /// edit (Backspace, Delete, paste) cannot leave a stale selection behind.</summary>
    internal static bool ClearCollapsedAnchor(TextDoc d)
    {
        if (d.SelAnchor < 0) return false;
        int next = RustHost.P17DbEditClearCollapsedAnchor(d.SelAnchor, CaretAt(d), Total(d));
        if (next == d.SelAnchor) return false;
        d.SelAnchor = next;
        TextObjects.Stale(d);
        return true;
    }

    /// <summary>A key the CX windows did not take, before the engine sees it. True when it was consumed here.</summary>
    internal static bool OnKey(uint key, int mods)
    {
        if (!Active(out DbId id, out TextDoc d)) return ReadSelect.OnKey(key, mods);
        bool shift = (mods & SdlKeymod.Shift) != 0, ctrl = (mods & SdlKeymod.Ctrl) != 0;
        int caret = CaretAt(d);
        int anchor = Math.Min(d.SelAnchor, Total(d));
        bool has = anchor >= 0 && anchor != caret;
        int from = Math.Min(anchor, caret), to = Math.Max(anchor, caret);
        if (ctrl)
        {
            switch (key)
            {
                case KeyA: SetCaret(id, d, Total(d)); Anchor(id, d, 0); return true;
                case KeyC: if (has) Copy(d, from, to); return true;
                case KeyX: if (has) { Copy(d, from, to); Delete(id, d, from, to); } return true;
                case KeyV: if (has) Delete(id, d, from, to); else ClearCollapsedAnchor(d); return false;   // the engine pastes
                case KeyBackspace: if (has) Delete(id, d, from, to); else Delete(id, d, WordLeft(Joined(d), caret), caret); return true;
                case KeyDelete: if (has) Delete(id, d, from, to); else Delete(id, d, caret, WordRight(Joined(d), caret)); return true;
                case KeyLeft:
                case KeyRight:
                    int keep = shift ? (anchor >= 0 ? anchor : caret) : -1;
                    SetCaret(id, d, key == KeyLeft ? WordLeft(Joined(d), caret) : WordRight(Joined(d), caret));
                    Anchor(id, d, keep);
                    return true;
            }
        }
        switch (key)
        {
            case KeyBackspace:
            case KeyDelete:
                if (!has) { ClearCollapsedAnchor(d); return false; }
                Delete(id, d, from, to);
                return true;
            case KeyLeft: case KeyRight: case KeyHome: case KeyEnd: case KeyUp: case KeyDown:
                if (shift) { if (anchor < 0) Anchor(id, d, caret); return false; }   // the engine moves the caret
                Anchor(id, d, -1);
                if (!has || key is not (KeyLeft or KeyRight)) return false;
                SetCaret(id, d, key == KeyLeft ? from : to);
                return true;
            case KeyReturn: case KeyTab: case KeyEsc:
                Anchor(id, d, -1);
                return false;
        }
        return false;
    }

    /// <summary>Finished text is about to reach the engine: it replaces the selection, so the selection goes first.</summary>
    internal static void BeforeText()
    {
        if (!Active(out DbId id, out TextDoc d)) return;
        int caret = CaretAt(d), anchor = Math.Min(d.SelAnchor, Total(d));
        if (anchor >= 0 && anchor != caret) Delete(id, d, Math.Min(anchor, caret), Math.Max(anchor, caret));
        else ClearCollapsedAnchor(d);
    }

    private static void Anchor(DbId id, TextDoc d, int at)
    {
        d.SelAnchor = at;
        TextObjects.Stale(d);
    }

    /// <summary>Remove <c>[from, to)</c> as that many backspaces from <c>to</c>, through the focused object's handler.</summary>
    private static void Delete(DbId id, TextDoc d, int from, int to)
    {
        d.SelAnchor = -1;
        if (to <= from) { TextObjects.Stale(d); return; }
        SetCaret(id, d, to);
        nint gm = GuiMan();
        int bs = BackspaceKey(OperatingSystem.IsWindows());
        for (int i = from; i < to; i++) EngineFn.GuiManHandleKeyPress(gm, bs);
        TextObjects.Stale(d);
    }

    internal static void SetCaret(DbId id, TextDoc d, int pos)
    {
        var (line, col) = Locate(d, pos);
        TextSlots.SetCaretLinePos(id, line);
        if (line < d.LineCount) TextSlots.SetCaretColumnPos(id, col);
    }

    /// <summary>The selection's bytes onto the clipboard as UTF-8, each codepage byte through the engine's own
    /// mapping (locale and a module's <c>encoding.2da</c>).</summary>
    private static void Copy(TextDoc d, int from, int to)
    {
        ReadOnlySpan<byte> all = Joined(d);
        _ = SelectableText.Copy(Decode(all[Math.Min(from, all.Length)..Math.Min(to, all.Length)]));
    }

    internal static string Decode(ReadOnlySpan<byte> bytes)
    {
        var sb = new StringBuilder(bytes.Length);
        foreach (byte b in bytes)
        {
            int cp = CX.Framework.Native.Codepoint(b);
            sb.Append(cp is > 0 and < 0x110000 and not (>= 0xD800 and <= 0xDFFF) ? char.ConvertFromUtf32(cp) : "?");
        }
        return sb.ToString();
    }

    // ---- positions: a byte offset into the joined lines (CGuiEdit::GetText's concatenation) ----

    private static int FillLineLens(TextDoc d, Span<int> dst)
    {
        int n = Math.Min(d.LineCount, dst.Length);
        for (int i = 0; i < n; i++) dst[i] = d.Lines[i].Length;
        return n;
    }

    /// <summary>The caret as an offset into the joined lines.</summary>
    internal static int CaretAt(TextDoc d)
    {
        int n = d.LineCount;
        if (n <= 0) return 0;
        if (n <= 256)
        {
            Span<int> lens = stackalloc int[n];
            FillLineLens(d, lens);
            return RustHost.P17DbEditCaretAt(lens, d.Caret.Line, d.Caret.Column);
        }
        int[] heap = new int[n];
        FillLineLens(d, heap);
        return RustHost.P17DbEditCaretAt(heap, d.Caret.Line, d.Caret.Column);
    }

    internal static int Total(TextDoc d)
    {
        int n = d.LineCount;
        if (n <= 0) return 0;
        if (n <= 256)
        {
            Span<int> lens = stackalloc int[n];
            FillLineLens(d, lens);
            return RustHost.P17DbEditTotalBytes(lens);
        }
        int[] heap = new int[n];
        FillLineLens(d, heap);
        return RustHost.P17DbEditTotalBytes(heap);
    }

    /// <summary>Where offset <paramref name="pos"/> sits: a wrapped line's end is the next line's start, and the end
    /// after a final newline is the line one past the last, as the engine's own caret has it.</summary>
    internal static (int Line, int Col) Locate(TextDoc d, int pos)
    {
        int n = d.LineCount;
        if (n <= 0) return (0, 0);
        TextLine last = d.Lines[n - 1];
        bool lastEndsNl = last.Length > 0 && last.Bytes[last.Length - 1] == (byte)'\n';
        if (n <= 256)
        {
            Span<int> lens = stackalloc int[n];
            FillLineLens(d, lens);
            return RustHost.P17DbEditLocate(lens, lastEndsNl, pos);
        }
        int[] heap = new int[n];
        FillLineLens(d, heap);
        return RustHost.P17DbEditLocate(heap, lastEndsNl, pos);
    }

    /// <summary>The document's lines joined, in a scratch buffer valid until the next call.</summary>
    internal static ReadOnlySpan<byte> Joined(TextDoc d)
    {
        int n = Total(d);
        if (_joined.Length < n) _joined = new byte[RustHost.P17DbEditNextBufCap(_joined.Length, n)];
        int at = 0;
        for (int i = 0; i < d.LineCount; i++) { d.Lines[i].Span.CopyTo(_joined.AsSpan(at)); at += d.Lines[i].Length; }
        return _joined.AsSpan(0, n);
    }

    /// <summary>Whitespace-delimited words, as the CX chat line has them.</summary>
    internal static int WordLeft(ReadOnlySpan<byte> s, int p) => RustHost.P17DbEditWordLeft(s, p);

    internal static int WordRight(ReadOnlySpan<byte> s, int p) => RustHost.P17DbEditWordRight(s, p);

    /// <summary>The word, or the whitespace run, under offset <paramref name="p"/> (a double-click).</summary>
    internal static (int From, int To) WordAt(ReadOnlySpan<byte> s, int p) => RustHost.P17DbEditWordAt(s, p);
}
