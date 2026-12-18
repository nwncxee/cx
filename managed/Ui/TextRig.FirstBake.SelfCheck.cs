using System.Collections.Generic;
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
        string said = RefusedFontText("Bad\nFont\0" + new string('x', 200), "glyph 3: its bounding box is inside out");
        check.Expect(said.StartsWith("The UI font \"BadFont" + new string('x', DialogNameChars - 7) + "\" is not valid", StringComparison.Ordinal)
                     && said.Contains("glyph 3: its bounding box is inside out") && said.Contains("built-in font is used instead"),
                     "the refused-font dialog names the font without control characters, cut short, with the step and the fallback");
        check.Expect(Sfnt.RefusalForStb(new byte[32]) is string zeroed && zeroed.Length > 0 && !Sfnt.ValidateForStb(new byte[32]),
                     "a zeroed header is refused with a step in words");
        log.Info(check.Ok ? "TextRig.FirstBakeSelfCheck: passed" : "TextRig.FirstBakeSelfCheck: FAILED");
    }
}
