using System.Globalization;
using System.Text;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Examine;

/// <summary>What one examine window shows: the server's text line for line, its name first, and where each line of it is
/// laid out. Selection counts in <see cref="Runes"/>, which is also exactly what a copy gives.</summary>
internal sealed class ExamineDoc
{
    /// <summary>A colour no token can spell: the text takes the theme's.</summary>
    internal const uint ThemeColour = 0x0100_0000;   // not-an-offset: above every 0xRRGGBB
    private const int LongestDifference = 16;

    internal readonly record struct Source(string Text, byte Section, string Icon);

    internal sealed class Row
    {
        public required string Plain;
        public required byte Section;
        public required string Icon;
        public int Start, End;
        public RustExamineMark Mark;
        /// <summary>What the right-hand column says about the other item, and the tooltip behind it.</summary>
        public string Note = "", Tip = "";
        public float Y, H;
    }

    internal readonly record struct Line(int Start, int End, float X, float Y, int Row);

    internal readonly byte Kind;
    internal readonly bool Waiting, CanIdentify;
    internal readonly uint Oid;
    internal readonly string Name, Icon;
    internal readonly List<Rune> Runes = new();
    internal readonly List<uint> Colours = new();
    internal readonly List<Row> Rows = new();
    internal readonly List<Line> Lines = new();
    internal bool Marked;
    internal float ContentH, NoteW, HeadH;

    internal ExamineDoc(byte kind, uint oid, string name, string icon, IReadOnlyList<Source> rows, bool canIdentify, bool waiting)
    {
        Kind = kind; Oid = oid; Icon = icon; CanIdentify = canIdentify; Waiting = waiting;
        Add(new Source(name, RustHost.ExamineBody, ""));
        Name = Rows[0].Plain;
        foreach (Source r in rows) Add(r);
    }

    private void Add(Source src)
    {
        if (Rows.Count > 0) { Runes.Add(new Rune('\n')); Colours.Add(ThemeColour); }
        int start = Runes.Count;
        var pen = new ColorTokens.Pen(stackalloc uint[ColorTokens.MaxDepth], ThemeColour);
        string s = src.Text;
        var plain = new StringBuilder(s.Length);
        for (int i = 0; i < s.Length;)
        {
            int token = pen.Step(s, i);
            if (token > 0) { i += token; continue; }
            _ = Rune.DecodeFromUtf16(s.AsSpan(i), out Rune rune, out int used);
            i += Math.Max(1, used);
            Runes.Add(rune);
            Colours.Add(pen.Rgb);
            plain.Append(rune.ToString());
        }
        Rows.Add(new Row { Plain = plain.ToString(), Section = src.Section, Icon = src.Icon, Start = start, End = Runes.Count });
    }

    /// <summary>The text of <c>[from, to)</c>.</summary>
    internal string Text(int from, int to)
    {
        from = Math.Clamp(from, 0, Runes.Count);
        to = Math.Clamp(to, from, Runes.Count);
        var sb = new StringBuilder(to - from);
        for (int i = from; i < to; i++) sb.Append(Runes[i].ToString());
        return sb.ToString();
    }

    internal string AllText() => Text(0, Runes.Count);

    // ---- comparison ----

    internal void ClearMarks()
    {
        Marked = false;
        foreach (Row r in Rows) { r.Mark = default; r.Note = r.Tip = ""; }
    }

    /// <summary>Mark each line against <paramref name="other"/>'s. The name is not compared.</summary>
    internal void CompareTo(ExamineDoc other)
    {
        ClearMarks();
        string mine = Lay(out RustExamineLine[] a), theirs = other.Lay(out RustExamineLine[] b);
        var marks = new RustExamineMark[a.Length];
        RustHost.ExamineCompare(mine, a, theirs, b, marks);
        for (int i = 0; i < marks.Length; i++)
        {
            Row r = Rows[i + 1];
            r.Mark = marks[i];
            Row? o = marks[i].Other >= 0 && marks[i].Other + 1 < other.Rows.Count ? other.Rows[marks[i].Other + 1] : null;
            (r.Note, r.Tip) = Describe(r, o, other.Name);
            Marked |= r.Note.Length > 0;
        }
    }

    private static (string Note, string Tip) Describe(Row r, Row? other, string otherName)
    {
        if (r.Mark.State == RustHost.ExamineMarkOnly) return ("only here", $"{otherName} does not have this.");
        if (r.Mark.State != RustHost.ExamineMarkChanged || other == null) return ("", "");
        string tip = $"{otherName}: {other.Plain.Trim()}";
        if (r.Mark.HasDelta != 0) return (Delta(r.Mark), tip);
        string held = RustHost.ExamineDifference(r.Plain, other.Plain);
        return (held.Length is > 0 and <= LongestDifference ? "vs " + held : "differs", tip);
    }

    /// <summary>This item's number minus the other's, as the player reads it.</summary>
    internal static string Delta(in RustExamineMark m)
    {
        decimal v = m.Delta;
        for (int i = 0; i < m.Decimals; i++) v /= 10m;
        return (v > 0 ? "+" : "") + v.ToString("0.######", CultureInfo.InvariantCulture) + (m.Percent != 0 ? "%" : "");
    }

    private string Lay(out RustExamineLine[] lines)
    {
        var sb = new StringBuilder();
        lines = new RustExamineLine[Rows.Count - 1];
        for (int i = 1; i < Rows.Count; i++)
        {
            Row r = Rows[i];
            lines[i - 1] = new RustExamineLine { Start = (uint)sb.Length, Len = (uint)r.Plain.Length, Section = r.Section };
            sb.Append(r.Plain);
        }
        return sb.ToString();
    }

    // ---- layout ----

    /// <summary>Lay the text out <paramref name="width"/> wide beside a picture of the given size, the name next to the
    /// picture and the rest under both. Content coordinates: y is 0 at the top.</summary>
    internal void Layout(GlyphAtlas atlas, float width, float picW, float picH, float unit)
    {
        Lines.Clear();
        float lh = atlas.LineHeight, gap = 8f * unit;
        NoteW = 0f;
        if (Marked)
            foreach (Row r in Rows)
                if (r.Note.Length > 0) NoteW = MathF.Max(NoteW, UiText.Measure(atlas, r.Note));
        NoteW = MathF.Min(NoteW, width * 0.4f);
        float gutter = Marked ? gap : 0f, y = 0f;
        for (int i = 0; i < Rows.Count; i++)
        {
            Row r = Rows[i];
            float x = i == 0 ? (picW > 0f ? picW + gap : 0f) : gutter + (r.Icon.Length > 0 ? lh + gap * 0.5f : 0f);
            float room = width - x - (i > 0 && r.Note.Length > 0 ? NoteW + gap : 0f);
            List<TextWrapper.LineSpan> spans = TextWrapper.WrapRunes(Runes.GetRange(r.Start, r.End - r.Start), MathF.Max(room, lh), atlas.AdvanceOfCached);
            r.Y = y;
            if (spans.Count == 0) Lines.Add(new Line(r.Start, r.Start, x, y, i));
            for (int k = 0; k < spans.Count; k++)
                Lines.Add(new Line(r.Start + spans[k].Start, r.Start + spans[k].End, x, y + k * lh, i));
            r.H = Math.Max(1, spans.Count) * lh;
            y += r.H;
            if (i == 0) { y = MathF.Max(y, picH) + gap; HeadH = y; }
        }
        ContentH = y;
    }

    /// <summary>The rune gap nearest a content point: the start above the text, the end below it.</summary>
    internal int IndexAt(GlyphAtlas atlas, float x, float y, List<float> edges)
    {
        if (Lines.Count == 0 || y < 0f) return 0;
        int at = LineAt(atlas, y);
        Line l = Lines[at];
        SelectableText.RowEdges(atlas, Runes, l.Start, l.End, l.X, 0f, edges);
        return y >= ContentH ? Runes.Count : SelectableText.RowHitIndex(edges, l.Start, l.End - l.Start, x);
    }

    private int LineAt(GlyphAtlas atlas, float y)
    {
        int at = 0;
        for (int i = 1; i < Lines.Count && Lines[i].Y <= y; i++) at = i;
        return at;
    }

    /// <summary>The row at content height <paramref name="y"/>, or null.</summary>
    internal Row? RowAt(float y)
    {
        foreach (Row r in Rows)
            if (y >= r.Y && y < r.Y + r.H) return r;
        return null;
    }

    /// <summary>The word, or the run of like characters, a double-click at <paramref name="at"/> takes.</summary>
    internal (int From, int To) WordAt(int at)
    {
        if (Runes.Count == 0) return (0, 0);
        at = Math.Clamp(at, 0, Runes.Count - 1);
        if (Runes[at].Value == '\n' && at > 0) at--;
        int kind = Class(Runes[at]), from = at, to = at + 1;
        if (kind == 0) return (at, at);
        while (from > 0 && Class(Runes[from - 1]) == kind) from--;
        while (to < Runes.Count && Class(Runes[to]) == kind) to++;
        return (from, to);
    }

    private static int Class(Rune r)
        => r.Value == '\n' ? 0 : Rune.IsWhiteSpace(r) ? 1 : Rune.IsLetterOrDigit(r) || r.Value is '\'' or '_' or '-' ? 2 : 3;

    /// <summary>The whole line a triple click takes.</summary>
    internal (int From, int To) RowRange(int at)
    {
        foreach (Row r in Rows)
            if (at >= r.Start && at <= r.End) return (r.Start, r.End);
        return (0, 0);
    }
}
