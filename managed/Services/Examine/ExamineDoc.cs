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
        /// <summary>How it is laid out, and where its name ends and its value starts (runes; both <see cref="Start"/> without a name).</summary>
        public byte Shape;
        public int LabelEnd, ValueAt;
        public float Y, H, NoteW;
        internal bool Entry => Shape == RustHost.ExamineShapeEntry;
    }

    /// <summary>One run of text on one line. A table row has two on its first, the name's and the value's.</summary>
    internal readonly record struct Line(int Start, int End, float X, float Y, int Row);

    /// <summary>The ground behind the rows <c>[From, To)</c> of a table.</summary>
    internal readonly record struct Card(int From, int To, float Y, float H);

    internal readonly byte Kind;
    internal readonly bool CanIdentify;
    internal readonly uint Oid;
    internal readonly string Name, Icon;
    /// <summary>The stock panel the text came off, or none for a trap, a spell and a feat: a server cannot disable those.</summary>
    internal readonly GuiPanel Panel;
    /// <summary>The server had <see cref="Panel"/> disabled when it sent this. The client asks about a disable only before it
    /// sends an examine of its own, never when an answer arrives, so a server that disables the panel can still show it: it
    /// examines the object for the player, and the stock panel opens.</summary>
    internal readonly bool OverDisable;
    internal readonly List<Rune> Runes = new();
    internal readonly List<uint> Colours = new();
    internal readonly List<Row> Rows = new();
    internal readonly List<Line> Lines = new();
    internal readonly List<Card> Cards = new();
    internal bool Marked;
    internal float ContentH;

    internal ExamineDoc(byte kind, uint oid, string name, string icon, IReadOnlyList<Source> rows, bool canIdentify)
    {
        Kind = kind; Oid = oid; Icon = icon; CanIdentify = canIdentify;
        Panel = kind switch
        {
            RustHost.ExamineItem => GuiPanel.ExamineItem,
            RustHost.ExamineCreature => GuiPanel.ExamineCreature,
            RustHost.ExaminePlaceable => GuiPanel.ExaminePlaceable,
            RustHost.ExamineDoor => GuiPanel.ExamineDoor,
            _ => GuiPanel.None,
        };
        OverDisable = GuiPanels.Disabled(Panel, oid);
        Add(new Source(name, RustHost.ExamineBody, ""));
        Name = Rows[0].Plain;
        foreach (Source r in rows) Add(r);
        Shape();
    }

    private void Shape()
    {
        string text = Lay(out RustExamineLine[] lines);
        var shapes = new RustExamineShape[lines.Length];
        RustHost.ExamineShapes(text, lines, shapes);
        Rows[0].LabelEnd = Rows[0].ValueAt = Rows[0].Start;
        for (int i = 0; i < shapes.Length; i++)
        {
            Row r = Rows[i + 1];
            r.Shape = shapes[i].Shape;
            r.LabelEnd = r.Start + RuneCount(r.Plain, (int)shapes[i].Label);
            r.ValueAt = r.Start + RuneCount(r.Plain, (int)shapes[i].Value);
        }
    }

    private static int RuneCount(string s, int units)
    {
        int n = 0;
        foreach (Rune _ in s.AsSpan(0, Math.Min(units, s.Length)).EnumerateRunes()) n++;
        return n;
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

    /// <summary>Lay the text out <paramref name="width"/> wide. The name, in <paramref name="title"/>, and the text after it
    /// flow around the picture: beside it for as long as it lasts, and over the whole width under it. A table takes the whole width, names in one column and values in
    /// the next. Content coordinates: y is 0 at the top.</summary>
    internal void Layout(GlyphAtlas body, GlyphAtlas title, float width, float picW, float picH, float unit)
    {
        Lines.Clear();
        Cards.Clear();
        float lh = body.LineHeight, gap = 8f * unit;
        float side = picW > 0f ? picW + 1.5f * gap : 0f, y = 0f;
        float under = picW > 0f ? picH + MathF.Round(gap * 0.5f) : 0f;
        Flow(title, 0, side, under, width, ref y);
        Rows[0].H = y;
        float nameEnd = y;
        bool beside = picW > 0f;
        int i = 1;
        while (i < Rows.Count)
        {
            Row r = Rows[i];
            r.Y = y;
            r.H = 0f;
            if (r.Shape == RustHost.ExamineShapeBlank)
            {
                // A space between two paragraphs; beside a table the table's own margin is the space.
                Lines.Add(new Line(r.Start, r.Start, y < under ? side : 0f, y, i));
                if (Beyond(i, -1) == RustHost.ExamineShapeText && Beyond(i, 1) == RustHost.ExamineShapeText) y += r.H = MathF.Round(lh * 0.6f);
                i++;
                continue;
            }
            bool text = r.Shape == RustHost.ExamineShapeText;
            if (beside && !text)
            {
                beside = false;
                Centre(nameEnd, y, picH);
                y = MathF.Max(y, picH);
            }
            if (text)
            {
                if (y == nameEnd) y += MathF.Round(gap * 0.5f);
                else if (Beyond(i, -1) == RustHost.ExamineShapeEntry) y += gap;
                r.Y = y;
                Flow(body, i, side, under, width, ref y);
                r.H = y - r.Y;
                i++;
            }
            else if (r.Shape == RustHost.ExamineShapeHeading)
            {
                r.Y = y += MathF.Round(1.5f * gap);
                Wrap(body, i, r.Start, r.End, 0f, width, ref y);
                r.H = y - r.Y;
                i++;
            }
            else i = Table(body, i, width, gap, unit, Rows[i - 1].Shape == RustHost.ExamineShapeHeading ? 0.5f * gap : gap, ref y);
        }
        if (beside) { Centre(nameEnd, y, picH); y = MathF.Max(y, picH); }
        ContentH = y;
    }

    /// <summary>The shape of the nearest row with something in it, or blank past either end.</summary>
    private byte Beyond(int i, int step)
    {
        for (i += step; i > 0 && i < Rows.Count; i += step)
            if (Rows[i].Shape != RustHost.ExamineShapeBlank) return Rows[i].Shape;
        return RustHost.ExamineShapeBlank;
    }

    /// <summary>A name with nothing beside the picture but itself stands at the picture's middle.</summary>
    private void Centre(float nameEnd, float y, float picH)
    {
        float down = MathF.Round((picH - nameEnd) * 0.5f);
        if (y > nameEnd || down <= 0f) return;
        for (int i = 0; i < Lines.Count; i++) Lines[i] = Lines[i] with { Y = Lines[i].Y + down };
        Rows[0].Y = down;
    }

    /// <summary>The table that starts at row <paramref name="from"/>; returns the row after it.</summary>
    private int Table(GlyphAtlas atlas, int from, float width, float gap, float unit, float margin, ref float y)
    {
        int to = from;
        float names = 0f;
        for (; to < Rows.Count && Rows[to].Entry && Rows[to].Section == Rows[from].Section; to++)
            if (Rows[to].LabelEnd > Rows[to].Start) names = MathF.Max(names, Width(atlas, Rows[to].Start, Rows[to].LabelEnd));
        names = MathF.Min(names, width * 0.5f);
        y += margin;
        float top = y, pad = MathF.Round(3f * unit), lh = atlas.LineHeight;
        for (int i = from; i < to; i++)
        {
            Row r = Rows[i];
            r.Y = y;
            float x = gap + (r.Icon.Length > 0 ? lh + gap : 0f), end = width - gap;
            if (r.Note.Length > 0) end -= gap + (r.NoteW = MathF.Min(UiText.Measure(atlas, r.Note), width * 0.4f));
            float at = y + pad, value = x + names + 1.5f * gap;
            if (r.LabelEnd > r.Start && Width(atlas, r.Start, r.LabelEnd) <= names)
            {
                Lines.Add(new Line(r.Start, r.LabelEnd, x, at, i));
                if (r.ValueAt < r.End) Wrap(atlas, i, r.ValueAt, r.End, value, end - value, ref at);
                else at += lh;
            }
            else Wrap(atlas, i, r.Start, r.End, x, end - x, ref at);
            y = at + pad;
            r.H = y - r.Y;
        }
        Cards.Add(new Card(from, to, top, y - top));
        return to;
    }

    private float Width(GlyphAtlas atlas, int from, int to)
    {
        float w = 0f;
        for (int k = from; k < to; k++) w += atlas.AdvanceOf(Runes[k]);
        return w;
    }

    /// <summary>Wrap a whole row, its lines that start above <paramref name="under"/> indented by <paramref name="side"/>.</summary>
    private void Flow(GlyphAtlas atlas, int row, float side, float under, float width, ref float y)
    {
        int from = Rows[row].Start, to = Rows[row].End;
        if (y < under)
        {
            foreach (TextWrapper.LineSpan s in TextWrapper.WrapRunes(Runes.GetRange(from, to - from), MathF.Max(width - side, atlas.LineHeight), atlas.AdvanceOfCached))
            {
                if (y >= under) { Wrap(atlas, row, from + s.Start, to, 0f, width, ref y); return; }
                Lines.Add(new Line(from + s.Start, from + s.End, side, y, row));
                y += atlas.LineHeight;
            }
            if (to > from) return;
        }
        Wrap(atlas, row, from, to, y < under ? side : 0f, y < under ? width - side : width, ref y);
    }

    private void Wrap(GlyphAtlas atlas, int row, int from, int to, float x, float room, ref float y)
    {
        List<TextWrapper.LineSpan> spans = TextWrapper.WrapRunes(Runes.GetRange(from, to - from), MathF.Max(room, atlas.LineHeight), atlas.AdvanceOfCached);
        if (spans.Count == 0) Lines.Add(new Line(from, from, x, y, row));
        for (int k = 0; k < spans.Count; k++)
            Lines.Add(new Line(from + spans[k].Start, from + spans[k].End, x, y + k * atlas.LineHeight, row));
        y += Math.Max(1, spans.Count) * atlas.LineHeight;
    }

    /// <summary>The rune gap nearest a content point: the start above the text, the end below it.</summary>
    internal int IndexAt(GlyphAtlas body, GlyphAtlas title, float x, float y, List<float> edges)
    {
        if (Lines.Count == 0 || y < 0f) return 0;
        if (y >= ContentH) return Runes.Count;
        int at = 0;
        for (int i = 1; i < Lines.Count && Lines[i].Y <= y; i++) at = i;
        // On a table row's first line the name stands left of the value.
        if (at > 0 && x < Lines[at].X && Lines[at - 1].Row == Lines[at].Row && Lines[at - 1].Y == Lines[at].Y) at--;
        Line l = Lines[at];
        SelectableText.RowEdges(l.Row == 0 ? title : body, Runes, l.Start, l.End, l.X, 0f, edges);
        return SelectableText.RowHitIndex(edges, l.Start, l.End - l.Start, x);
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
