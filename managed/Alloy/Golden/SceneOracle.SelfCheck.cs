using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>What the scene database makes of one fixed script of engine calls, held to a table recorded once
/// (<c>Fixtures/SceneOracle.tsv</c>, whose head says how to read a row and when one may change). The script goes in through the
/// functions the game calls and through the fold the publisher runs, so it needs no GPU and no game.</summary>
internal static class SceneOracle
{
    private const string Fixture = "golden/SceneOracle";

    /// <summary>Failures said one by one; past these the count says enough, and the folder holds every row.</summary>
    private const int Said = 12;

    /// <summary>The table against the script as it runs now, twice: what a second run records may not hang on the first.
    /// Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SceneOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own scene"); return; }
        List<string> rows = SceneFeedScript.Run(check, log, null);
        List<string> again = SceneFeedScript.Run(check, log, null);
        check.Expect(rows.Count == again.Count, $"a second run has the first one's {rows.Count} rows, not {again.Count}");
        int at = rows.Zip(again).TakeWhile(r => r.First == r.Second).Count();
        check.Expect(at == Math.Min(rows.Count, again.Count),
            $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        Compare(check, log, rows);
        log.Info(check.Ok ? $"SceneOracle.SelfCheck: passed ({rows.Count} rows)" : "SceneOracle.SelfCheck: FAILED");
    }

    /// <summary>The recorded rows against <paramref name="got"/>. What differs is written beside the shader cache, with every
    /// value of every column that moved.</summary>
    private static void Compare(Checker check, ExtenderLog log, List<string> got)
    {
        using Stream? s = typeof(SceneOracle).Assembly.GetManifestResourceStream(Fixture);
        string recorded = s == null ? "" : new StreamReader(s).ReadToEnd();
        List<string> want = recorded.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0 && l[0] != '#').ToList();
        check.Expect(want.Count > 0, "the recorded table is embedded and holds rows");
        Dictionary<string, string> wantBy = Keyed(want), gotBy = Keyed(got);
        check.Expect(wantBy.Count == want.Count && gotBy.Count == got.Count, "no two rows of the table name one thing");
        var bad = new List<string>();
        foreach ((string key, string row) in gotBy)
            if (!wantBy.TryGetValue(key, out string? rec)) bad.Add($"{key} is not in the recorded table");
            else if (rec != row) bad.Add($"{key}: {Differs(rec, row)}");
        foreach (string key in wantBy.Keys)
            if (!gotBy.ContainsKey(key)) bad.Add($"{key} is recorded, and nothing produced it");
        if (bad.Count == 0 && want.SequenceEqual(got)) return;
        if (bad.Count == 0) bad.Add("the rows come in another order");
        string dir = Path.Combine(ShaderCache.Dir, "scene-oracle");
        Directory.CreateDirectory(dir);
        File.WriteAllLines(Path.Combine(dir, "actual.tsv"), got);
        var said = new StringBuilder();
        SceneFeedScript.Run(check, log, said);
        File.WriteAllText(Path.Combine(dir, "values.txt"), said.ToString());
        for (int i = 0; i < bad.Count && i < Said; i++) check.Expect(false, bad[i]);
        check.Expect(false, $"{bad.Count} of {want.Count} recorded rows differ, the first one the cause as a rule -- {dir} holds every row and every value as they are now");
    }

    private static Dictionary<string, string> Keyed(List<string> rows)
    {
        var d = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string row in rows) { string[] f = row.Split('\t', 3); d[$"{f[0]} {f[1]}"] = row; }
        return d;
    }

    /// <summary>What two rows of one step differ in: the columns by name, else the words from where they part.</summary>
    private static string Differs(string want, string got)
    {
        string[] w = want.Split('\t'), g = got.Split('\t');
        if (w[0] == "columns" && g[0] == "columns")
        {
            Dictionary<string, string> a = Digests(w[2]), b = Digests(g[2]);
            string[] moved = [.. a.Keys.Union(b.Keys).Where(k => a.GetValueOrDefault(k) != b.GetValueOrDefault(k))];
            return string.Join(", ", moved.Take(8).Select(k => a.ContainsKey(k) ? b.ContainsKey(k) ? $"{k} holds other values" : $"{k} no longer moves" : $"{k} moves now"))
                 + (moved.Length > 8 ? $" and {moved.Length - 8} more" : "");
        }
        string[] x = w[2].Split(' '), y = g[2].Split(' ');
        int at = 0;
        while (at < x.Length && at < y.Length && x[at] == y[at]) at++;
        int from = Math.Max(0, at - 3);
        return $"recorded `{string.Join(' ', x.Skip(from).Take(10))}`, got `{string.Join(' ', y.Skip(from).Take(10))}`";
    }

    private static Dictionary<string, string> Digests(string list)
        => list == "-" ? [] : list.Split(' ').ToDictionary(c => c[..c.IndexOf(':')], c => c[(c.IndexOf(':') + 1)..], StringComparer.Ordinal);
}
