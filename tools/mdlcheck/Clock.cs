using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using CX.Alloy;
using CX.Alloy.Mdl;

namespace CX.MdlCheck;

/// <summary>The parser by the clock over the large models and all the made ones.</summary>
internal static class Clock
{
    internal static int Run()
    {
        Func<string, int>? hints = MdlParser.MaterialHint;
        MdlParser.MaterialHint = static m => m.StartsWith("hint", StringComparison.Ordinal) ? 2 : 0;
        List<MdlOracle.Case> small = MdlOracle.Cases().FindAll(c => c.File.Length < 60_000);
        foreach ((string name, List<MdlOracle.Case> files) in MdlOracle.Large().Select(c => ($"{c.Name}, {c.File.Length >> 20} MB", (List<MdlOracle.Case>)[c])).Append(($"{small.Count} made models", small)))
        {
            double best = double.MaxValue;
            int n = 0;
            long before = GC.GetAllocatedBytesForCurrentThread();
            var all = Stopwatch.StartNew();
            while (n < 5 || all.ElapsedMilliseconds < 1500)
            {
                var one = Stopwatch.StartNew();
                foreach (MdlOracle.Case c in files) MdlParser.Parse(c.File, "x", out _);
                best = Math.Min(best, one.Elapsed.TotalMilliseconds);
                n++;
            }
            Console.WriteLine($"{name,-45} best {best,8:F2} ms, mean {all.Elapsed.TotalMilliseconds / n,8:F2} ms, {(GC.GetAllocatedBytesForCurrentThread() - before) / n / 1048576.0,7:F2} MB managed");
        }
        MdlParser.MaterialHint = hints;
        return 0;
    }
}
