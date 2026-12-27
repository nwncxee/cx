using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Which seats a colour pass draws, in which order and in which batches, over one fixed script, held to a table recorded once
/// (<c>Fixtures/OrderOracle.tsv</c>, whose head says how to read a row and when one may change). The scenes run the renderer's own frame,
/// from the fold to the last batch, on <see cref="RecipeOracle"/>'s host and in the game's order.</summary>
internal static class OrderOracle
{
    /// <summary>The table against the script. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "OrderOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> rows = RecipeOracle.OrderRows(check, log, null);
        TexOracle.Compare(check, rows, "golden/OrderOracle", "order-oracle", said => RecipeOracle.OrderRows(check, log, said));
        log.Info(check.Ok ? $"OrderOracle.SelfCheck: passed ({rows.Count} rows)" : "OrderOracle.SelfCheck: FAILED");
    }

    /// <summary>A pass that the pool stages is routed and cut as one that the main thread does. Oracle: the rows of the main thread alone.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void WorkersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "OrderOracle.WorkersSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> alone = RecipeOracle.OrderRows(check, log, null), pool = RecipeOracle.OrderRows(check, log, null, AlloyRenderer.StagedBy.Pool);
        int at = alone.Zip(pool).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(alone.Count == pool.Count && at == alone.Count, $"the pool leaves `{pool.ElementAtOrDefault(at)}` for `{alone.ElementAtOrDefault(at)}`");
        log.Info(check.Ok ? "OrderOracle.WorkersSelfCheck: passed" : "OrderOracle.WorkersSelfCheck: FAILED");
    }

    /// <summary>What the table does not say. Oracle: each scene's own statements.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void FactsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "OrderOracle.FactsSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        RecipeOracle.OrderFacts(check, log);
        log.Info(check.Ok ? "OrderOracle.FactsSelfCheck: passed" : "OrderOracle.FactsSelfCheck: FAILED");
    }
}
