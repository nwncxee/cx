using CX.Framework;
using CX.Ui;

namespace CX.Services.Examine;

/// <summary>Off-device proof of the examine windows' text: what is shown is what the server sent, a selection copies
/// exactly that, and two items are marked where they differ. Oracle: strings written out by hand.</summary>
internal static class ExamineSelfCheck
{
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "Examine.SelfCheck");
        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        for (char c = ' '; c < 127; c++) atlas.SetTestGlyph(c, 10f);

        string token = "<c" + (char)255 + (char)1 + (char)1 + ">";
        const string body = "A blade.  Two spaces, and a red word.";
        ExamineDoc doc = Item("Long Sword +1", 7, [body.Replace("red", token + "red</c>", StringComparison.Ordinal), "", "Weight: 4.0 lbs"],
                              ["Damage Bonus: Fire 1d6", "Attack Bonus: +1"]);
        check.Expect(doc.AllText() == "Long Sword +1\n" + body + "\n\nWeight: 4.0 lbs\nDamage Bonus: Fire 1d6\nAttack Bonus: +1",
            "every line is there as sent, blank ones and double spaces too, without colour tokens");
        int red = doc.AllText().IndexOf("red", StringComparison.Ordinal);
        check.Expect(doc.Colours[red] >> 16 == 255 && doc.Colours[red + 3] == ExamineDoc.ThemeColour && doc.Colours[0] == ExamineDoc.ThemeColour,
            "a token colours its own text and nothing after it");
        check.Expect(doc.Text(red, red + 3) == "red" && doc.Text(5, 2) == "" && doc.Text(-4, 4) == "Long", "a range copies its runes, clamped");

        doc.Layout(atlas, 200f, 40f, 60f, 1f);
        int nameLines = LinesOfRow(doc, 0);
        check.Expect(doc.Lines[0].X == 48f && doc.HeadH == 68f, "the name stands beside the picture and the text starts under both");
        bool inside = true;
        foreach (ExamineDoc.Line l in doc.Lines) inside &= l.X + (l.End - l.Start) * 10f <= 200f;
        check.Expect(inside && doc.ContentH == 68f + 20f * (doc.Lines.Count - nameLines), "lines wrap inside the width and the height counts them");
        var edges = new List<float>();
        check.Expect(doc.IndexAt(atlas, 0f, -1f, edges) == 0 && doc.IndexAt(atlas, 999f, 9999f, edges) == doc.Runes.Count, "past the text is its start or its end");
        ExamineDoc.Line first = doc.Lines[nameLines];
        check.Expect(doc.IndexAt(atlas, 21f, first.Y + 1f, edges) == first.Start + 2, "a point picks the nearest gap in its line");
        check.Expect(doc.WordAt(red + 1) == (red, red + 3) && doc.RowRange(red) == (doc.Rows[1].Start, doc.Rows[1].End), "a double-click takes the word, a triple the line");

        ExamineDoc other = Item("Long Sword +3", 8, ["A better blade.", "Weight: 4.0 lbs"], ["Damage Bonus: Fire 2d6", "Attack Bonus: +3", "Keen"]);
        doc.CompareTo(other);
        other.CompareTo(doc);
        check.Expect(Note(doc, "Weight: 4.0 lbs") == "" && Note(doc, body) == "", "equal lines and the description carry no mark");
        check.Expect(Note(doc, "Attack Bonus: +1") == "-2" && Note(other, "Attack Bonus: +3") == "+2", "a number says by how much, mirrored on the two sides");
        check.Expect(Note(doc, "Damage Bonus: Fire 1d6") == "vs 2d6", "a line without one number shows what the other holds");
        check.Expect(Note(other, "Keen") == "only here", "a property only one has says so");
        doc.ClearMarks();
        check.Expect(!doc.Marked && Note(doc, "Attack Bonus: +1") == "", "closing the other window takes the marks off");
        check.Expect(ExamineDoc.Delta(new RustExamineMark { Delta = -15, Decimals = 1, Percent = 1 }) == "-1.5%", "a delta keeps its decimals and percent");

        ExamineDoc spell = new(RustHost.ExamineSpell, 0, "Bless", "", [], false, false), feat = new(RustHost.ExamineFeat, 0, "Bless", "", [], false, false);
        check.Expect(ExamineService.Subject(spell) != ExamineService.Subject(feat) && ExamineService.Subject(doc) != ExamineService.Subject(other),
            "a spell, a feat and each object are subjects of their own");
        check.Expect(ExamineService.Subject(Item("", GuiPanels.AnyTarget, [], ["Keen"])) != ExamineService.Subject(Item("", GuiPanels.AnyTarget, [], ["Haste"])),
            "two items the client was never sent are two subjects");
        log.Info(check.Ok ? "Examine.SelfCheck: passed" : "Examine.SelfCheck: FAILED");
    }

    private static ExamineDoc Item(string name, uint oid, string[] text, string[] properties)
    {
        var rows = new List<ExamineDoc.Source>();
        foreach (string s in text) rows.Add(new(s, s.StartsWith("Weight", StringComparison.Ordinal) ? RustHost.ExamineStat : RustHost.ExamineBody, ""));
        foreach (string s in properties) rows.Add(new(s, RustHost.ExamineProperty, ""));
        return new ExamineDoc(RustHost.ExamineItem, oid, name, "", rows, false, false);
    }

    private static int LinesOfRow(ExamineDoc d, int row)
    {
        int n = 0;
        foreach (ExamineDoc.Line l in d.Lines) if (l.Row == row) n++;
        return n;
    }

    private static string Note(ExamineDoc d, string line) => d.Rows.Find(r => r.Plain == line)?.Note ?? "(no such line)";
}
