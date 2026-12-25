using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What the recipe table, the content rows and the material parser make of one fixed script, held to a table recorded
/// once (<c>Fixtures/RecipeOracle.tsv</c>, whose head says how to read a row and when one may change). The script goes in
/// through their own entry points, over materials, textures, meshes and a clock that answer from memory.</summary>
internal static partial class RecipeOracle
{
    /// <summary>The table against the script as it runs now, twice: what a second run records may not hang on the first.
    /// Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "RecipeOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own recipes"); return; }
        List<string> left = [], rows = Script.Rows(left), again = Script.Rows([]);
        int at = rows.Zip(again).TakeWhile(r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count,
            $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        left.RemoveAll(static l => l.EndsWith(": ", StringComparison.Ordinal));
        // two scenes make what the audit is there to find: proxies no part draws, and rows of objects that never were
        check.Expect(left is ["proxies:  private recipes undrawn 2", "rows grow:  rows without an object 400"],
            $"no other scene ends with a dead id, and none leaves a count behind: {string.Join("; ", left)}");
        TexOracle.Compare(check, rows, "golden/RecipeOracle", "recipe-oracle", null);
        log.Info(check.Ok ? $"RecipeOracle.SelfCheck: passed ({rows.Count} rows)" : "RecipeOracle.SelfCheck: FAILED");
    }
}
