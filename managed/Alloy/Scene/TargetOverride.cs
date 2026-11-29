using System.Text.RegularExpressions;
using CX.Framework;

namespace CX.Alloy;

/// <summary>A CONTENT <c>inc_target.shd</c> run in Alloy's lit stages. Alloy calls the shape as a strength and an
/// apply (<c>CxTargetStrength</c>, <c>CxTargetApply</c>); a content copy names its own entry points, so this writes
/// the two-line adapter between them. Pure text in, text out, which is what lets <see cref="SelfCheck"/> pin it.</summary>
internal static class TargetOverride
{
    /// <summary>The resref the override region names.</summary>
    internal const string Resref = "inc_target";

    /// <summary>A precision qualifier a parameter may carry.</summary>
    private const string Prec = @"(?:(?:lowp|mediump|highp)\s+)?";

    /// <summary>The engine's own entry point, which stock <c>inc_standard.shd</c> calls once on the working colour,
    /// before it reverts the colour space.</summary>
    private static readonly Regex Stock = new(@"\bvoid\s+ApplyTargetGroundHighlighting\s*\(\s*inout\s+" + Prec + @"vec4\s+\w+\s*\)",
                                              RegexOptions.Compiled);

    /// <summary>The SPLIT a content copy may make of it, so the strength is read before the scene is recoloured
    /// and laid over after: a strength with no arguments, then an apply of a colour at that strength.</summary>
    private static readonly Regex SplitStrength = new(@"\bfloat\s+GetTargetGroundHighlightStrength\s*\(\s*(?:void)?\s*\)",
                                                      RegexOptions.Compiled);
    private static readonly Regex SplitApply = new(@"\bvoid\s+ApplyTargetGroundHighlight\s*\(\s*inout\s+" + Prec + @"vec4\s+\w+\s*,\s*"
                                                   + @"(?:in\s+)?" + Prec + @"float\s+\w+\s*\)", RegexOptions.Compiled);

    /// <summary>A call of the split's strength: what an <c>inc_standard.shd</c> that runs the split does.</summary>
    private static readonly Regex CallsSplit = new(@"\bGetTargetGroundHighlightStrength\s*\(", RegexOptions.Compiled);

    /// <summary>The adapter for <paramref name="text"/> under the winning <paramref name="standard"/>, or null -- the
    /// region then compiles Alloy's own. The entry point is the one that <c>inc_standard.shd</c> calls, as under
    /// vanilla, and <paramref name="text"/> must define it outside a comment.</summary>
    internal static string? Adapter(string text, string? standard)
    {
        string code = ContentStage.Comments.Replace(text, " ");
        if (standard != null && CallsSplit.IsMatch(ContentStage.Comments.Replace(standard, " ")))
            return SplitStrength.IsMatch(code) && SplitApply.IsMatch(code)
                 ? "float CxTargetStrength() { return GetTargetGroundHighlightStrength(); }\n"
                 + "void CxTargetApply(inout vec4 c, float s) { ApplyTargetGroundHighlight(c, s); }\n"
                 : null;
        // CxTargetApply gets display colour, and the stock entry point runs on the working colour
        return Stock.IsMatch(code)
             ? "float CxTargetStrength() { return 1.0; }\n"
             + "void CxTargetApply(inout vec4 c, float s) { c.rgb = ApplyColorSpace(c.rgb); ApplyTargetGroundHighlighting(c); "
             + "c.rgb = RevertColorSpace(c.rgb); }\n"
             : null;
    }

    /// <summary>Oracle: hand-written (content, inc_standard) pairs and the entry-point names vanilla's stage calls --
    /// stock <c>inc_standard.shd</c> calls <c>ApplyTargetGroundHighlighting</c> before <c>RevertColorSpace</c>, a split
    /// one calls <c>GetTargetGroundHighlightStrength</c> and <c>ApplyTargetGroundHighlight</c>.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TargetOverride.SelfCheck");
        const string stock = "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor)\n{\n}\n";
        const string split = "float GetTargetGroundHighlightStrength()\n{ return 0.0; }\n"
                           + "void ApplyTargetGroundHighlight(inout vec4 FragmentColor, float fStrength)\n{\n}\n";
        const string stockStd = "void main() { ApplyTargetGroundHighlighting(FragmentColor); "
                              + "FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb); }\n";
        const string splitStd = "void main() { float t = GetTargetGroundHighlightStrength(); "
                              + "FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb); ApplyTargetGroundHighlight(FragmentColor, t); }\n";
        string? a = Adapter(stock, stockStd);
        check.Expect(a != null && a.Contains("c.rgb = ApplyColorSpace(c.rgb); ApplyTargetGroundHighlighting(c); c.rgb = RevertColorSpace(c.rgb);")
                     && a.Contains("return 1.0;"), "stock entry point under stock inc_standard: called on the working colour, strength 1");
        string? b = Adapter(split, splitStd);
        check.Expect(b != null && b.Contains("return GetTargetGroundHighlightStrength();")
                     && b.Contains("{ ApplyTargetGroundHighlight(c, s); }"), "the split under a split inc_standard: both halves, on display colour");
        check.Expect(Adapter(stock + split, stockStd)?.Contains("ApplyTargetGroundHighlighting(c);") == true,
                     "a copy carrying both under stock inc_standard: the stock entry point");
        check.Expect(Adapter(stock + split, splitStd)?.Contains("ApplyTargetGroundHighlight(c, s);") == true,
                     "a copy carrying both under a split inc_standard: the split");
        check.Expect(Adapter(stock, splitStd) == null, "a split inc_standard over a stock-only copy: no adapter");
        check.Expect(Adapter(split, stockStd) == null, "stock inc_standard over a split-only copy: no adapter");
        check.Expect(Adapter(stock, null)?.Contains("ApplyTargetGroundHighlighting(c);") == true,
                     "no inc_standard text: the engine's own entry point");
        check.Expect(Adapter(stock + "// GetTargetGroundHighlightStrength() ApplyTargetGroundHighlight(c, s)\n", stockStd + "// GetTargetGroundHighlightStrength();\n")
                     ?.Contains("ApplyTargetGroundHighlighting(c);") == true,
                     "the split named only in comments: the stock entry point");
        check.Expect(Adapter("/* void ApplyTargetGroundHighlighting(inout vec4 c) {} */\n", stockStd) == null,
                     "the stock entry point only in a block comment: no adapter");
        check.Expect(Adapter("// float GetTargetGroundHighlightStrength() {}\n// void ApplyTargetGroundHighlight(inout vec4 c, float s) {}\n", splitStd) == null,
                     "the split only in line comments: no adapter");
        check.Expect(Adapter("void ApplyTargetGroundHighlighting(inout highp vec4 c) {}\n", stockStd) != null,
                     "a precision qualifier on the colour: still the stock entry point");
        check.Expect(Adapter("float GetTargetGroundHighlightStrength(void) { return 0.0; }\n"
                             + "void ApplyTargetGroundHighlight(inout mediump vec4 c, in highp float s) {}\n", splitStd) != null,
                     "precision and in on the split's parameters: still the split");
        check.Expect(Adapter("float GetTargetGroundHighlightStrength() { return 0.0; }\n", splitStd) == null,
                     "half the split: no adapter");
        check.Expect(Adapter("void ApplyTargetGroundHighlighting(vec4 c) {}\n", stockStd) == null,
                     "a signature the stage cannot call: no adapter");
        check.Expect(Adapter("", stockStd) == null, "nothing: no adapter");
        log.Info(check.Ok ? "TargetOverride.SelfCheck: passed" : "TargetOverride.SelfCheck: FAILED");
        return check.Ok;
    }
}
