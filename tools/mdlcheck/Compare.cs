using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using CX.Alloy;
using CX.Alloy.Mdl;

namespace CX.MdlCheck;

/// <summary>Holds the C# and the Rust model parser against each other: over the models of an install, over damaged models, and
/// by the clock. It says which field of which model differs and never what is in it.</summary>
internal static class Compare
{
    /// <summary>A larger file could take more memory than this tool allows itself.</summary>
    private const int MaxBytes = 32 << 20;

    private const int Said = 200;

    /// <summary>The render hint of a material, made of its name, so every path of the tangent pass is walked without reading one.</summary>
    private static int Hint(string material) => (int)(MdlFields.Digest(material.AsSpan()) % 4);

    /// <summary>Every model under <paramref name="folders"/> through both parsers. With <paramref name="outDir"/> the differences go
    /// to <c>differ.tsv</c> there, and <c>now.txt</c> names the model being read, should a parser take the process down.</summary>
    internal static int Installs(List<string> folders, string? outDir, int limit)
    {
        if (outDir != null) Directory.CreateDirectory(outDir);
        using StreamWriter? list = outDir == null ? null : new StreamWriter(Path.Combine(outDir, "differ.tsv"));
        string? now = outDir == null ? null : Path.Combine(outDir, "now.txt");
        int models = 0, refused = 0, differ = 0, same = 0, large = 0, empty = 0;
        long bytes = 0, peak = 0;
        var seen = new HashSet<(ulong, int)>();
        var from = new Dictionary<string, int>();
        var clock = Stopwatch.StartNew();
        long told = 0;
        bool compiledSeen = false, textSeen = false;
        foreach (string folder in folders)
        {
            if (!Directory.Exists(folder)) { Console.WriteLine($"compare: no folder {folder}"); return 1; }
            var install = new Install(folder);
            foreach (Install.Found f in install.Models())
            {
                if (models >= limit) break;
                if (f.Bytes > MaxBytes) { large++; continue; }
                byte[]? file = f.Read();
                if (file == null || file.Length == 0) { empty++; continue; }
                if (file.Length > MaxBytes) { large++; continue; }
                if (!seen.Add((MdlParser.ContentHash(file), file.Length))) { same++; continue; }
                if (now != null) File.WriteAllText(now, $"{f.Container}\t{f.Name}\n");
                models++;
                bytes += file.Length;
                from[f.Container] = from.GetValueOrDefault(f.Container) + 1;
                if (file.Length >= 4 && BitConverter.ToInt32(file, 0) == 0) compiledSeen = true; else textSeen = true;
                MdlOracle.Played old = MdlOracle.Play(file, MdlOracle.Old, f.Name, Hint), rust = MdlOracle.Play(file, MdlOracle.New, f.Name, Hint);
                if (!old.Accepted) refused++;
                if (First(old, rust) is { } field)
                {
                    differ++;
                    list?.WriteLine($"{f.Container}\t{f.Name}\t{field}");
                    if (differ <= Said) Console.WriteLine($"  differs: {f.Container}: {f.Name}: {field}");
                }
                if (clock.ElapsedMilliseconds - told < 5000) continue;
                told = clock.ElapsedMilliseconds;
                peak = Math.Max(peak, Process.GetCurrentProcess().WorkingSet64);
                Console.WriteLine($"  {models} models, {differ} differ, {bytes >> 20} MB, {told / 1000} s, now in {f.Container}");
            }
            foreach (string u in install.Unread.Distinct().Take(20)) Console.WriteLine($"  not read: {u}");
            empty += install.Unread.Count;
        }
        peak = Math.Max(peak, Process.GetCurrentProcess().PeakWorkingSet64);
        foreach ((string container, int n) in from.OrderByDescending(c => c.Value).Take(40)) Console.WriteLine($"  {n,7} from {container}");
        Console.WriteLine($"compare: {models} models ({(compiledSeen ? "compiled" : "no compiled")}, {(textSeen ? "text" : "no text")}), {differ} differ, {refused} refused by the C# parser; "
                          + $"{same} more are the same file again, {large} over {MaxBytes >> 20} MB left out, {empty} unread or empty");
        Console.WriteLine($"compare: {bytes >> 20} MB in {clock.Elapsed.TotalSeconds:F0} s, {clock.Elapsed.TotalSeconds * 1000 / Math.Max(1, models):F1} s per 1,000 models, at most {peak >> 20} MB of memory");
        if (now != null) File.Delete(now);
        return differ == 0 && models > 0 ? 0 : 1;
    }

    /// <summary>The first thing two answers differ in, by name; null when they are the same.</summary>
    private static string? First(MdlOracle.Played a, MdlOracle.Played b)
    {
        if (a.Accepted != b.Accepted) return a.Accepted ? "refused by Rust only" : "refused by C# only";
        for (int i = 0; i < Math.Min(a.Parts.Count, b.Parts.Count); i++)
        {
            (MdlFields.Part x, MdlFields.Part y) = (a.Parts[i], b.Parts[i]);
            if (x.Where != y.Where) return $"{x.Where} is {y.Where}";
            HashSet<(string, string)> theirs = [.. y.Fields], ours = [.. x.Fields];
            if (x.Fields.Concat(y.Fields).FirstOrDefault(f => !theirs.Contains(f) || !ours.Contains(f)) is { Name: { } name }) return $"{x.Where}: {name}";
        }
        if (a.Parts.Count != b.Parts.Count) return "the number of nodes";
        return a.Answer == b.Answer ? null : a.Accepted ? "what is asked of the host or counted" : "the reason of the refusal";
    }

    /// <summary>Damaged copies of the made models for <paramref name="seconds"/>, a new set for each <paramref name="seed"/>.</summary>
    internal static int Damaged(ulong seed, int seconds, string? outDir)
    {
        var next = new MdlOracle.Mutations(seed, MdlOracle.Mutations.Small(MdlOracle.Cases()));
        (long cases, long compiled, long accepted, int differ) = (0, 0, 0, 0);
        if (outDir != null) Directory.CreateDirectory(outDir);
        for (var clock = Stopwatch.StartNew(); clock.Elapsed.TotalSeconds < seconds && differ < 5; cases++)
        {
            MdlOracle.Case c = next.Next();
            if (c.File.Length >= 4 && BitConverter.ToInt32(c.File, 0) == 0) compiled++;
            MdlOracle.Played old = MdlOracle.Play(c.File, MdlOracle.Old), rust = MdlOracle.Play(c.File, MdlOracle.New);
            if (old.Accepted) accepted++;
            if (old.Digest() == rust.Digest()) continue;
            differ++;
            Console.WriteLine($"  differs: case {cases} of seed {seed}, from `{c.Name}`: {First(old, rust)}");
            if (outDir != null) File.WriteAllBytes(Path.Combine(outDir, $"{seed}-{cases}.mdl"), c.File);
        }
        Console.WriteLine($"damaged: {cases} cases of seed {seed} ({compiled} compiled), {accepted} accepted, {differ} differ");
        return differ == 0 ? 0 : 1;
    }

    /// <summary>Both parsers by the clock over the large models and all the made ones.</summary>
    internal static int Clock()
    {
        Func<string, int>? hints = MdlParser.MaterialHint;
        MdlParser.MaterialHint = static m => m.StartsWith("hint", StringComparison.Ordinal) ? 2 : 0;
        List<MdlOracle.Case> small = MdlOracle.Cases().FindAll(c => c.File.Length < 60_000);
        foreach ((string name, List<MdlOracle.Case> files) in MdlOracle.Large().Select(c => ($"{c.Name}, {c.File.Length >> 20} MB", (List<MdlOracle.Case>)[c])).Append(($"{small.Count} made models", small)))
        {
            Time("C#", static f => MdlParser.Parse(f, "x", out _));
            Time("Rust", static f => MdlRust.Parse(f, "x", out _));

            void Time(string who, Action<byte[]> parse)
            {
                double best = double.MaxValue;
                int n = 0;
                long before = GC.GetAllocatedBytesForCurrentThread();
                var all = Stopwatch.StartNew();
                while (n < 5 || all.ElapsedMilliseconds < 1500)
                {
                    var one = Stopwatch.StartNew();
                    foreach (MdlOracle.Case c in files) parse(c.File);
                    best = Math.Min(best, one.Elapsed.TotalMilliseconds);
                    n++;
                }
                Console.WriteLine($"{who,-4} {name,-45} best {best,8:F2} ms, mean {all.Elapsed.TotalMilliseconds / n,8:F2} ms, {(GC.GetAllocatedBytesForCurrentThread() - before) / n / 1048576.0,7:F2} MB managed");
            }
        }
        MdlParser.MaterialHint = hints;
        return 0;
    }
}
