using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Which lights a frame has and what it is told of each, over one fixed script, held to a table recorded once
/// (<c>Fixtures/LightOracle.tsv</c>, whose head says how to read a row and when one may change): the lights and casters in their order,
/// the area's terms, the bake's set, the cubes, the focus, and what is filed.</summary>
internal static class LightOracle
{
    /// <summary>The table against the script, twice: what a second run records may not hang on the first. Oracle: the recorded rows,
    /// which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own lights"); return; }
        List<string> rows = RecipeOracle.LightRows(check, log, null), again = RecipeOracle.LightRows(check, log, null);
        int at = rows.Zip(again).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count, $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        TexOracle.Compare(check, rows, "golden/LightOracle", "light-oracle", said => RecipeOracle.LightRows(check, log, said));
        log.Info(check.Ok ? $"LightOracle.SelfCheck: passed ({rows.Count} rows)" : "LightOracle.SelfCheck: FAILED");
    }
}
