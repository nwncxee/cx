using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Ui;

public static unsafe partial class TextRig
{
    /// <summary>An early face that sinks the first bake is dropped so the default face still bakes, and kept asked when
    /// nothing bakes. Oracle: a bake that refuses any list holding the face named here.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void FirstBakeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TextRig.FirstBakeSelfCheck");
        FaceRequest main = new("cx-firstbake-default", [], 14f), sinks = new("cx-firstbake-sinks", [], 99f);
        var reqs = new List<FaceRequest> { main, sinks };
        string? sheet = FirstBake(reqs, r => r.Contains(sinks) ? null : "sheet");
        check.Expect(sheet == "sheet" && reqs.Count == 1 && reqs[0] == main,
                     $"an early face that sinks the first bake is dropped and the default face bakes: {sheet ?? "no sheet"}, {reqs.Count} request(s)");
        reqs = new List<FaceRequest> { main, sinks };
        sheet = FirstBake<string>(reqs, _ => null);
        check.Expect(sheet == null && reqs.Count == 2 && reqs[1] == sinks,
                     $"with no sheet either way the early face stays asked for the next bake: {reqs.Count} request(s)");
        // A typeface the first bake refuses falls back down the bindings; oracle: a bake that takes only the font bound last.
        string bound = "cx-firstbake-refused";
        var tried = new List<string>();
        bool Rebind(string name) { tried.Add(name); if (name == "cx-firstbake-same") return false; bound = name; return true; }
        string[] bindings = { "cx-firstbake-same", "cx-firstbake-bad", "cx-firstbake-good", "cx-firstbake-unreached" };
        sheet = RescueBake(bindings, Rebind, () => bound == "cx-firstbake-good" ? "sheet" : null, out string? drawn);
        check.Expect(sheet == "sheet" && drawn == "cx-firstbake-good" && tried.Count == 3,
                     $"a refused typeface falls back to the first binding that bakes: {sheet ?? "no sheet"} on {drawn ?? "nothing"} after {tried.Count} rebind(s)");
        sheet = RescueBake<string>(bindings, Rebind, () => null, out drawn);
        check.Expect(sheet == null && drawn == null, "with no binding that bakes there is no sheet and no font named");
        // A font read from new content that sinks the re-bake is given up and the rest bakes; oracle: a bake that refuses one name.
        var faces = new List<string> { "cx-refont-good", "cx-refont-bad" };
        var dropped = new List<string>();
        List<string> live = new(faces);
        List<string> Blame() => live.Where(f => f == "cx-refont-bad").ToList();
        void Reread() => live = faces.Except(dropped).ToList();
        bool baked = BakeWithoutRefused(() => Blame().Count == 0, Blame, dropped.Add, Reread);
        check.Expect(baked && dropped.SequenceEqual(new[] { "cx-refont-bad" }) && live.Count == 1, $"a refused new font is dropped and the rest baked ({dropped.Count} dropped)");
        dropped.Clear();
        baked = BakeWithoutRefused(() => false, () => new List<string>(), dropped.Add, Reread);
        check.Expect(!baked && dropped.Count == 0, "a bake that fails with no font to blame drops none and says so");
        int bakes = 0;
        baked = BakeWithoutRefused(() => { bakes++; return false; }, () => new List<string> { "cx-refont-bad" }, _ => { }, () => { });
        check.Expect(!baked && bakes == DropRounds + 1, $"a font that cannot be dropped does not bake for ever ({bakes} bakes)");
        string said = RefusedFontText("Bad\nFont\0" + new string('x', 200), "glyph 3: its bounding box is inside out");
        check.Expect(said.StartsWith("The UI font \"BadFont" + new string('x', DialogNameChars - 7) + "\" is not valid", StringComparison.Ordinal)
                     && said.Contains("glyph 3: its bounding box is inside out") && said.Contains("built-in font is used instead"),
                     "the refused-font dialog names the font without control characters, cut short, with the step and the fallback");
        check.Expect(Sfnt.RefusalForStb(new byte[32]) is string zeroed && zeroed.Length > 0 && !Sfnt.ValidateForStb(new byte[32]),
                     "a zeroed header is refused with a step in words");
        log.Info(check.Ok ? "TextRig.FirstBakeSelfCheck: passed" : "TextRig.FirstBakeSelfCheck: FAILED");
    }
}
