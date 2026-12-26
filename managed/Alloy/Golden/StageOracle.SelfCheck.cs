using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What a colour pass stages for the draw seats over one fixed script, held to a table recorded once
/// (<c>Fixtures/StageOracle.tsv</c>, whose head says how to read a row and when one may change). The scenes run the frame's fold,
/// the pose publish, the stage and the uploads' bookkeeping on <see cref="RecipeOracle"/>'s host; every pass sees every seat.</summary>
internal static class StageOracle
{
    /// <summary>The table against the script as the main thread stages it alone. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "StageOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        List<string> rows = Both(null);
        TexOracle.Compare(check, rows, "golden/StageOracle", "stage-oracle", said => Both(said));
        log.Info(check.Ok ? $"StageOracle.SelfCheck: passed ({rows.Count} rows)" : "StageOracle.SelfCheck: FAILED");

        List<string> Both(StringBuilder? said) => [.. RecipeOracle.StageRows(check, log, said), .. AsTheGame(RecipeOracle.StageRows(check, log, said, asTheGame: true))];
    }

    /// <summary>One row for each scene and kind of <paramref name="rows"/>.</summary>
    private static IEnumerable<string> AsTheGame(List<string> rows)
        => rows.GroupBy(static r => (Kind: r[..r.IndexOf('\t')], Scene: Key(r).Split('\t')[1].Split(": ")[0]))
               .Select(static g => $"as the game\t{g.Key.Scene}: {g.Key.Kind}\t{g.Count()} rows {Db.TexRegistry.OracleHost.Digest(string.Join('\n', g))}");

    /// <summary>Whoever stages a pass leaves the same words: four chunks one after the other, the other way about, and the pool.
    /// Oracle: the rows of the main thread alone, but for the order in which records were marked.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void WorkersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "StageOracle.WorkersSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        foreach (bool asTheGame in (bool[])[false, true])
        {
            List<string> alone = [.. RecipeOracle.StageRows(check, log, null, asTheGame: asTheGame).Where(static r => !r.StartsWith("order\t", StringComparison.Ordinal))];
            foreach (AlloyRenderer.StagedBy by in (AlloyRenderer.StagedBy[])[AlloyRenderer.StagedBy.Chunks, AlloyRenderer.StagedBy.ChunksBackwards, AlloyRenderer.StagedBy.Pool])
            {
                List<string> rows = RecipeOracle.StageRows(check, log, null, by, asTheGame);
                Dictionary<string, string> now = rows.ToDictionary(Key, static r => r);
                string[] apart = [.. alone.Where(r => now.GetValueOrDefault(Key(r)) != r)];
                check.Expect(rows.Count == alone.Count && apart.Length == 0, $"{by} leaves the {alone.Count} rows the main thread alone does; it left {rows.Count}, and {apart.Length} of the main thread's are other or none");
                foreach (string r in apart.Take(Shown)) check.Expect(false, $"{by}: `{now.GetValueOrDefault(Key(r), "nothing")}` for `{r}`");
            }
        }
        log.Info(check.Ok ? "StageOracle.WorkersSelfCheck: passed" : "StageOracle.WorkersSelfCheck: FAILED");
    }

    /// <summary>What C# says to Rust of a part and of a pass, and what it takes off the lists a pass leaves: things the rows do not
    /// show, or not for every part they can happen to. Oracle: how each part was made.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void FactsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "StageOracle.FactsSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own seats"); return; }
        RecipeOracle.StageFacts(check, log);
        log.Info(check.Ok ? "StageOracle.FactsSelfCheck: passed" : "StageOracle.FactsSelfCheck: FAILED");
    }

    private const int Shown = 60;

    /// <summary>The kind and the step of a row, which no two rows share.</summary>
    private static string Key(string row) => row[..row.IndexOf('\t', row.IndexOf('\t') + 1)];
}
