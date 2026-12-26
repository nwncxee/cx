using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What the draw seats, the per-frame fold and the two grids make of one fixed script, held to a table recorded once
/// (<c>Fixtures/SeatOracle.tsv</c>, whose head says how to read a row and when one may change). The scenes run the renderer's
/// own seat, release and stage calls on <see cref="RecipeOracle"/>'s host, whose files, device and clock answer from memory.</summary>
internal static class SeatOracle
{
    /// <summary>The table against the script as it runs now, twice: what a second run records may not hang on the first.
    /// Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SeatOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> rows = RecipeOracle.SeatRows(check, log, null), again = RecipeOracle.SeatRows(check, log, null);
        int at = rows.Zip(again).TakeWhile(r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count,
            $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        TexOracle.Compare(check, rows, "golden/SeatOracle", "seat-oracle", said => RecipeOracle.SeatRows(check, log, said));
        log.Info(check.Ok ? $"SeatOracle.SelfCheck: passed ({rows.Count} rows)" : "SeatOracle.SelfCheck: FAILED");
    }

    /// <summary>What no row of the table shows, on the same host: a frame that throws half way, what goes with a tenant
    /// and what is asked again. Oracle: what is said of each case beside it.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LinesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SeatOracle.LinesSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the scenes would run through the session's own seats"); return; }
        RecipeOracle.SeatLines(check, log);
        log.Info(check.Ok ? "SeatOracle.LinesSelfCheck: passed" : "SeatOracle.LinesSelfCheck: FAILED");
    }
}
