using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Where everything stands over one fixed script, held to a table recorded once (<c>Fixtures/TransformOracle.tsv</c>, whose head
/// says how to read a row and when one may change): the world matrix of every object and part by its bits, who hangs on whom, who is
/// posed, put off or held out of view, what is marked dirty and how often.</summary>
internal static class TransformOracle
{
    /// <summary>The table against the script, twice: what a second run records may not hang on the first. Oracle: the recorded rows,
    /// which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TransformOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own scene"); return; }
        List<string> rows = TransformScript.Run(check, log, null), again = TransformScript.Run(check, log, null);
        int at = rows.Zip(again).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count, $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        if (!EmitterOracle.MathsAsRecorded(out string maths)) check.Skip($"the C library's sine, cosine and power, or how the processor rounds a turn, are not those the table was recorded with ({maths}), and a matrix is said to its last bit");
        else TexOracle.Compare(check, rows, "golden/TransformOracle", "transform-oracle", said => TransformScript.Run(check, log, said));
        log.Info(check.Ok ? $"TransformOracle.SelfCheck: passed ({rows.Count} rows)" : "TransformOracle.SelfCheck: FAILED");
    }
}
