using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What a colour pass draws, field by field, over one fixed script, held to a table recorded once
/// (<c>Fixtures/BatchOracle.tsv</c>, whose head says how to read a row and when one may change): every batch and every draw, the sweep for
/// what moves, what stands in the caches for the next pass, what is sent and what is counted. The scenes are <see cref="OrderOracle"/>'s
/// and some more, run as those are.</summary>
internal static class BatchOracle
{
    /// <summary>The table against the script. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BatchOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> rows = RecipeOracle.BatchRows(check, log, null);
        TexOracle.Compare(check, rows, "golden/BatchOracle", "batch-oracle", said => RecipeOracle.BatchRows(check, log, said));
        log.Info(check.Ok ? $"BatchOracle.SelfCheck: passed ({rows.Count} rows)" : "BatchOracle.SelfCheck: FAILED");
    }

    /// <summary>A pass that the pool stages is drawn as one that the main thread does. Oracle: the rows of the main thread alone.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void WorkersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BatchOracle.WorkersSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> alone = RecipeOracle.BatchRows(check, log, null), pool = RecipeOracle.BatchRows(check, log, null, AlloyRenderer.StagedBy.Pool);
        int at = alone.Zip(pool).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(alone.Count == pool.Count && at == alone.Count, $"the pool leaves `{pool.ElementAtOrDefault(at)}` for `{alone.ElementAtOrDefault(at)}`");
        log.Info(check.Ok ? "BatchOracle.WorkersSelfCheck: passed" : "BatchOracle.WorkersSelfCheck: FAILED");
    }

    /// <summary>What a kept pass is made of is told, each thing by itself. Oracle: what is told before and after each moves.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void KeysSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BatchOracle.KeysSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: it turns the session's own switches"); return; }
        AlloyRenderer.OrderForCheck.KeysSaid(log, check.Expect);
        log.Info(check.Ok ? "BatchOracle.KeysSelfCheck: passed" : "BatchOracle.KeysSelfCheck: FAILED");
    }

    /// <summary>What is wrong with either of a frame's two kept passes is found by the audit as the game runs it.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void AuditSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BatchOracle.AuditSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        RecipeOracle.AuditTurns(check, log);
        log.Info(check.Ok ? "BatchOracle.AuditSelfCheck: passed" : "BatchOracle.AuditSelfCheck: FAILED");
    }
}
