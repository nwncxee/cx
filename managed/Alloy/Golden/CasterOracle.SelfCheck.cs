using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Who casts into which shadow map, field by field, over one fixed script, held to a table recorded once
/// (<c>Fixtures/CasterOracle.tsv</c>, whose head says how to read a row and when one may change): the list of casters and its batches, what
/// is queued for the sun, the lamps, the cover and the sky, what is sent of it, what is published to the receivers, what is kept for the
/// next frame and what is counted.</summary>
internal static class CasterOracle
{
    /// <summary>The table against the script. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CasterOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> rows = RecipeOracle.CasterRows(check, log, null);
        TexOracle.Compare(check, rows, "golden/CasterOracle", "caster-oracle", said => RecipeOracle.CasterRows(check, log, said));
        log.Info(check.Ok ? $"CasterOracle.SelfCheck: passed ({rows.Count} rows)" : "CasterOracle.SelfCheck: FAILED");
    }

    /// <summary>What the pool stages casts as what the main thread does, given that the seats it touched are told in one order: workers tell them
    /// in any, and the list, the balls of its movers and what is sent of it follow that order. Oracle: the rows of the main thread alone.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void WorkersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CasterOracle.WorkersSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> alone = RecipeOracle.CasterRows(check, log, null, inOrder: true), pool = RecipeOracle.CasterRows(check, log, null, AlloyRenderer.StagedBy.Pool, inOrder: true);
        int at = alone.Zip(pool).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(alone.Count == pool.Count && at == alone.Count, $"the pool leaves `{pool.ElementAtOrDefault(at)}` for `{alone.ElementAtOrDefault(at)}`");
        log.Info(check.Ok ? "CasterOracle.WorkersSelfCheck: passed" : "CasterOracle.WorkersSelfCheck: FAILED");
    }

    /// <summary>A lamp is carried while the cubes move into a larger map. Its own cube is empty, so it is not among those that are copied, and it
    /// has to be cleared there: else the lamp stands in the shadow of whatever that memory held until it is put down. Oracle: the layers
    /// of its slot, by name among what the device is told in that frame.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void GrowthSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CasterOracle.GrowthSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        RecipeOracle.CasterGrowth(check, log);
        log.Info(check.Ok ? "CasterOracle.GrowthSelfCheck: passed" : "CasterOracle.GrowthSelfCheck: FAILED");
    }
}
