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

        // Around a 40 x 40 picture, with an 8 px gap: lines that start above 44 are at 52, those under it have the whole 400.
        doc.Layout(atlas, atlas, 400f, 40f, 40f, 1f);
        bool inside = true, beside = true;
        foreach (ExamineDoc.Line l in doc.Lines)
        {
            inside &= l.X + (l.End - l.Start) * 10f <= 400f;
            if (l.Row <= 1) beside &= l.X == (l.Y < 44f ? 52f : 0f);
        }
        check.Expect(inside && beside && doc.Lines[1].Row == 1 && doc.Lines[2] is { Row: 1, X: 0f, Y: 44f },
            "the name and the first paragraph wrap around the picture, and every line ends inside the width");
        ExamineDoc.Line fire = LineOf(doc, "Damage Bonus:"), attack = LineOf(doc, "Attack Bonus:"), one = LineOf(doc, "+1");
        check.Expect(fire.X == 8f && attack.X == 8f && one.X == LineOf(doc, "Fire 1d6").X && one.Y == attack.Y && one.X == 8f + 130f + 12f,
            "a table has the names in one column and the values in the next");
        check.Expect(doc.Cards.Count == 2 && doc.Cards[0].Y >= 64f && doc.Cards[1].H == 2 * 26f && doc.ContentH == doc.Cards[1].Y + doc.Cards[1].H,
            "statistics and properties are a table each, under the picture");
        var edges = new List<float>();
        check.Expect(doc.IndexAt(atlas, atlas, 0f, -1f, edges) == 0 && doc.IndexAt(atlas, atlas, 999f, 9999f, edges) == doc.Runes.Count,
            "past the text is its start or its end");
        check.Expect(doc.IndexAt(atlas, atlas, attack.X + 21f, attack.Y + 1f, edges) == attack.Start + 2
                     && doc.IndexAt(atlas, atlas, one.X + 11f, one.Y + 1f, edges) == one.Start + 1, "a point picks the nearest gap in its column");
        check.Expect(doc.Text(attack.Start, one.End) == "Attack Bonus: +1", "a selection over both columns copies the line as sent");
        doc.Layout(atlas, atlas, 120f, 0f, 0f, 1f);
        check.Expect(LineOf(doc, "Damage Bonus:").End == 0, "a name wider than half the table runs into its value");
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

        ExamineDoc spell = new(RustHost.ExamineSpell, 0, "Bless", "", [], false), feat = new(RustHost.ExamineFeat, 0, "Bless", "", [], false);
        check.Expect(ExamineService.Subject(spell) != ExamineService.Subject(feat) && ExamineService.Subject(doc) != ExamineService.Subject(other),
            "a spell, a feat and each object are subjects of their own");
        check.Expect(ExamineService.Subject(Item("", GuiPanels.AnyTarget, [], ["Keen"])) != ExamineService.Subject(Item("", GuiPanels.AnyTarget, [], ["Haste"])),
            "two items the client was never sent are two subjects");

        // Every window is offered every press and wheel notch, wherever they are.
        var win = new ExamineWindow(0, static () => true);
        win.Show(doc, 1, 1);
        (win.Win.X, win.Win.Y, win.Win.W, win.Win.H) = (100f, 100f, 200f, 200f);
        bool outside = false, over = true;
        foreach (int button in stackalloc[] { 1, 2, 3 })
        {
            outside |= win.Down(button, 50f, 150f, 1, 0) || win.Down(button, 150f, 350f, 1, 0);
            if (button != 1) over &= win.Down(button, 150f, 150f, 1, 0);
        }
        check.Expect(!outside && !win.Wheel(1, 50f, 150f), "a press or a wheel notch outside the window is left to the world");
        check.Expect(over && win.Wheel(1, 150f, 150f), "one over the window is the window's");
        win.Close(sound: false);

        // The server has the item panel disabled, and examines an item for the player itself.
        using (var engine = new FakeDisabledPanels())
            UiHost.Alone(() =>
            {
                var shown = new ExamineWindow(0, static () => true);
                engine.Disable(GuiPanel.ExamineItem);
                shown.Show(Item("Rope", 7, ["Fifty feet."], []), 1, 1);
                UiHost.SyncPanelBlocks();
                check.Expect(shown.Open && !shown.Win.PanelBlocked, "what the server sends over its own disable is shown");
                engine.Enable(GuiPanel.ExamineItem);
                shown.Show(Item("Rope", 7, ["Fifty feet."], []), 1, 2);
                engine.Disable(GuiPanel.ExamineItem);
                UiHost.SyncPanelBlocks();
                check.Expect(shown.Win.PanelBlocked, "a disable that comes after the text takes the window away");
                shown.Close(sound: false);
            });

        // A feat examined from the level-up panel, which is a stock modal: the window stands in for the stock feat panel,
        // which opens over the level-up panel and is what Esc closes first.
        UiHost.Alone(() =>
        {
            int modals = 1;
            var shown = new ExamineWindow(0, static () => true, () => modals);
            shown.Win.OnEscape = () => { shown.Close(sound: false); return true; };
            shown.Show(feat, 1, 1);
            check.Expect(shown.Win.Band == UiLayer.BelowNui, $"a feat examined from the level-up panel shows over it ({shown.Win.Band})");
            modals = 2;
            check.Expect(shown.Win.Band == UiLayer.UnderGui && !EscOrderApprovedExamples.Press(modal: true) && shown.Open,
                "a stock prompt that opens later draws over the window and takes Esc");
            modals = 1;
            shown.SettleModals();
            check.Expect(shown.Win.Band == UiLayer.BelowNui && EscOrderApprovedExamples.Press(modal: true) && !shown.Open,
                "with the prompt gone, Esc closes the window and never reaches the level-up panel");
            shown.Show(feat, 1, 2);
            modals = 0;
            shown.SettleModals();
            modals = 1;
            check.Expect(shown.Win.Band == UiLayer.UnderGui && !EscOrderApprovedExamples.Press(modal: true) && shown.Open,
                "a stock modal opened after the level-up panel closed is over the window");
            shown.Close(sound: false);
        });
        log.Info(check.Ok ? "Examine.SelfCheck: passed" : "Examine.SelfCheck: FAILED");
    }

    private static ExamineDoc Item(string name, uint oid, string[] text, string[] properties)
    {
        var rows = new List<ExamineDoc.Source>();
        foreach (string s in text) rows.Add(new(s, s.StartsWith("Weight", StringComparison.Ordinal) ? RustHost.ExamineStat : RustHost.ExamineBody, ""));
        foreach (string s in properties) rows.Add(new(s, RustHost.ExamineProperty, ""));
        return new ExamineDoc(RustHost.ExamineItem, oid, name, "", rows, false);
    }

    /// <summary>The laid-out line that reads exactly <paramref name="text"/>, or an empty one.</summary>
    private static ExamineDoc.Line LineOf(ExamineDoc d, string text) => d.Lines.Find(l => d.Text(l.Start, l.End) == text);

    private static string Note(ExamineDoc d, string line) => d.Rows.Find(r => r.Plain == line)?.Note ?? "(no such line)";
}
