using System.Numerics;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Alloy.Db;

/// <summary>Selecting and copying in the game's own examine, spell and feat panels (<c>ui.textedit</c>). Their text boxes are read-only,
/// so the engine gives them neither caret nor keyboard: a click here places the hidden caret itself, and <see cref="TextQuads"/> draws the
/// selection without one. Without Alloy there is no highlight, and Ctrl+C copies the whole panel.</summary>
internal static unsafe class ReadSelect
{
    private const uint KeyA = 'a', KeyC = 'c';

    private sealed class ReadState
    {
        /// <summary>The text last clicked; its generation says whether it is still there.</summary>
        public DbId Id;
        public bool Dragging;
    }

    private static readonly ReadState _r = new();

    private static bool Text(out TextDoc d)
    {
        TextDoc? doc = _r.Id.IsNull ? null : TextObjects.Of(_r.Id);
        d = doc!;
        return doc != null;
    }

    /// <summary>A click reached <paramref name="edit"/>: true when it is a stock examine panel's text, which it then selects in.</summary>
    internal static bool Down(nint edit, nint guiMan, int mods)
    {
        if (guiMan == 0 || edit == 0 || !UiKnobs.TextEdit.V || !RustHost.ExamineStockUp()) return false;
        var box = new CGuiEdit(edit);
        if (box.ReadOnly == 0) return false;
        DbId id = Facade.StringId(box.String.Ptr);
        if (id.IsNull || TextObjects.Of(id) is not { } d) return false;
        bool extend = (mods & SdlKeymod.Shift) != 0 && id.Equals(_r.Id) && d.SelAnchor >= 0;
        if (!extend) Clear();
        _r.Id = id;
        var gm = new CGuiMan(guiMan);
        Place(id, gm);
        int at = EditSelect.CaretAt(d);
        d.Reading = true;
        _r.Dragging = gm.DoubleClick == 0;
        if (gm.DoubleClick != 0)
        {
            var (from, to) = EditSelect.WordAt(EditSelect.Joined(d), at);
            EditSelect.SetCaret(id, d, to);
            d.SelAnchor = from;
        }
        else if (!extend) d.SelAnchor = at;
        TextObjects.Stale(d);
        return true;
    }

    /// <summary>The pointer moved: a held drag takes the selection along.</summary>
    internal static void Move(nint guiMan)
    {
        if (!_r.Dragging) return;
        if (!Text(out TextDoc d)) { _r.Dragging = false; return; }
        var gm = new CGuiMan(guiMan);
        if (gm.HitObject == 0) return;
        Place(_r.Id, gm);
        TextObjects.Stale(d);
    }

    internal static void Up() => _r.Dragging = false;

    private static void Place(DbId id, CGuiMan gm)
    {
        Span<float> p = gm.HitPoint;
        _ = TextSlots.MoveCaretTo(id, new Vector3(p[0], p[1], p[2]));
    }

    private static void Clear()
    {
        if (Text(out TextDoc d)) { d.SelAnchor = -1; d.Reading = false; TextObjects.Stale(d); }
        _r.Id = default;
        _r.Dragging = false;
    }

    /// <summary>Ctrl+C and Ctrl+A while a stock examine panel is up. True when consumed.</summary>
    internal static bool OnKey(uint key, int mods)
    {
        if ((mods & SdlKeymod.Ctrl) == 0 || key is not (KeyA or KeyC) || !UiKnobs.TextEdit.V || !RustHost.ExamineStockUp()) return false;
        bool clicked = Text(out TextDoc d);
        if (key == KeyA)
        {
            if (!clicked) return false;
            EditSelect.SetCaret(_r.Id, d, EditSelect.Total(d));
            d.SelAnchor = 0;
            d.Reading = true;
            TextObjects.Stale(d);
            return true;
        }
        _ = SelectableText.Copy(EditSelect.Decode(clicked && Selected(d) is { Length: > 0 } part ? part : RustHost.ExamineStockText()));
        return true;
    }

    /// <summary>The selected bytes as they read: the box's own line breaks kept, its wrapping and colour tokens not.</summary>
    internal static byte[] Selected(TextDoc d)
    {
        int caret = EditSelect.CaretAt(d), anchor = Math.Min(d.SelAnchor, EditSelect.Total(d));
        if (!d.Reading || anchor < 0 || anchor == caret) return [];
        int[] lens = new int[d.LineCount];
        for (int i = 0; i < lens.Length; i++) lens[i] = d.Lines[i].Length;
        return RustHost.ExamineCopyText(EditSelect.Joined(d), lens, Math.Min(anchor, caret), Math.Max(anchor, caret));
    }
}
