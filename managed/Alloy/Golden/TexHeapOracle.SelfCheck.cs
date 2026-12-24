using System;
using System.Collections.Generic;
using System.Linq;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>What the texture table asks of a device whose memory runs out -- what goes up, what waits, what is put out and what
/// comes back -- over one fixed script, held to a table recorded once (<c>Fixtures/TexHeapOracle.tsv</c>, whose head says how to
/// read a row).</summary>
internal static class TexHeapOracle
{
    /// <summary>The table against the script as it runs now. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexHeapOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would take the session's textures off its device"); return; }
        List<string> rows = TexRegistry.LeavesNothing(check, () => TexRegistry.HeapRows(log));
        // Other numbers for the names: no row may hang on them, as other suites take names too.
        for (int n = 0; n < 977; n++) VkTextures.NewName();
        List<string> again = TexRegistry.HeapRows(log);
        int at = rows.Zip(again).TakeWhile(r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count,
            $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        TexOracle.Compare(check, rows, "golden/TexHeapOracle", "tex-heap-oracle", null);
        log.Info(check.Ok ? $"TexHeapOracle.SelfCheck: passed ({rows.Count} rows)" : "TexHeapOracle.SelfCheck: FAILED");
    }
}
