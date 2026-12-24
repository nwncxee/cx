using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>What the texture registry decides over one fixed script of asks, files, results and losses, held to a table
/// recorded once (<c>Fixtures/TexOracle.tsv</c>, whose head says how to read a row and when one may change). The script goes
/// in through the registry's own entry points, with files, a device and a clock that answer from memory.</summary>
internal static class TexOracle
{
    private const string Fixture = "golden/TexOracle";

    /// <summary>Failures said one by one; past these the count says enough, and the folder holds every row.</summary>
    private const int Said = 12;

    /// <summary>The table against the script as it runs now, twice: what a second run records may not hang on the first.
    /// Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own textures"); return; }
        List<string> rows = TexRegistry.OracleRows(null, kept => check.Expect(false, kept)), again = TexRegistry.OracleRows(null);
        int at = rows.Zip(again).TakeWhile(r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count,
            $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        Compare(check, rows, Fixture, "tex-oracle", static said => TexRegistry.OracleRows(said));
        log.Info(check.Ok ? $"TexOracle.SelfCheck: passed ({rows.Count} rows)" : "TexOracle.SelfCheck: FAILED");
    }

    /// <summary><paramref name="got"/> against the table embedded as <paramref name="fixture"/>. What differs goes to
    /// <paramref name="folder"/> of the shader cache, with what <paramref name="more"/> writes beside it.</summary>
    internal static void Compare(Checker check, List<string> got, string fixture, string folder, Action<StringBuilder>? more)
    {
        using Stream? s = typeof(TexOracle).Assembly.GetManifestResourceStream(fixture);
        string recorded = s == null ? "" : new StreamReader(s).ReadToEnd();
        List<string> want = recorded.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0 && l[0] != '#').ToList();
        check.Expect(want.Count > 0, "the recorded table is embedded and holds rows");
        if (want.SequenceEqual(got)) return;
        string dir = Path.Combine(ShaderCache.Dir, folder);
        Directory.CreateDirectory(dir);
        File.WriteAllLines(Path.Combine(dir, "actual.tsv"), got);
        if (more != null)
        {
            var said = new StringBuilder();
            more(said);
            File.WriteAllText(Path.Combine(dir, "values.txt"), said.ToString());
        }
        static string Key(string row) => string.Join(' ', row.Split('\t', 3)[..2]);
        ILookup<string, string> wantBy = want.ToLookup(Key), gotBy = got.ToLookup(Key);
        check.Expect(wantBy.Count == want.Count && gotBy.Count == got.Count, "no two rows of the table name one thing");
        List<string> bad = [.. got.Where(r => wantBy[Key(r)].FirstOrDefault() != r).Select(r => $"{Key(r)}: {Differs(wantBy[Key(r)].FirstOrDefault(), r)}"),
                            .. wantBy.Where(w => !gotBy.Contains(w.Key)).Select(w => $"{w.Key} is recorded, and nothing produced it")];
        if (bad.Count == 0) bad.Add("the rows come in another order");
        foreach (string b in bad.Take(Said)) check.Expect(false, b);
        check.Expect(false, $"{bad.Count} of {want.Count} recorded rows differ, the first one the cause as a rule -- {dir} holds every row as it is now");
    }

    /// <summary>The words where two rows of one step part.</summary>
    private static string Differs(string? want, string got)
    {
        if (want == null) return "is not in the recorded table";
        string[] x = want.Split('\t')[2].Split(' '), y = got.Split('\t')[2].Split(' ');
        int at = 0;
        while (at < x.Length && at < y.Length && x[at] == y[at]) at++;
        int from = Math.Max(0, at - 3);
        return $"recorded `{string.Join(' ', x.Skip(from).Take(10))}`, got `{string.Join(' ', y.Skip(from).Take(10))}`";
    }
}
