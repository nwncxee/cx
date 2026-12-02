using System.Diagnostics;
using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Model-load timing brackets thin wrapper backed by <c>cx_host::services::model_zones</c>.</summary>
public sealed class ModelZonesService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("ModelZones.SelfCheck", log, () => SelfCheck(log));
        RustHost.ModelZonesInit(hooks);
    }

    /// <summary>Called by <see cref="CX.Alloy.TexStream"/> either side of <c>LoadArea</c>.</summary>
    internal static void MarkLoadStart() => RustHost.ModelZonesMarkLoadStart();
    internal static void MarkLoadEnd() => RustHost.ModelZonesMarkLoadEnd();

    /// <summary>What <c>LoadArea</c> itself spent on models; empty when nothing was hooked or nothing loaded.</summary>
    internal static string LoadClause()
        => RustHost.ModelZonesLoadDelta(out RustModelZonesSnap d) ? Clause(true, in d) : "";

    /// <summary>What loaded after <c>LoadArea</c> returned -- the object spawns on the way to placement.</summary>
    internal static string AfterClause()
        => RustHost.ModelZonesAfterDelta(out RustModelZonesSnap d) ? Clause(true, in d) : "";

    private static string Clause(bool armed, in RustModelZonesSnap d)
    {
        if (!armed) return "";
        if (d.Calls == 0 && d.Misses == 0) return "";
        double ms = Stopwatch.Frequency / 1000.0;
        return $"models {d.Misses} miss ({d.Binary} binary / {d.Ascii} ASCII, "
             + $"{d.Tile} tile / {d.Super} super / {d.Other} other) of {d.Calls} calls ({d.Hits} cached), "
             + $"read {d.Read / ms:F0} ms, parse {d.Parse / ms:F0} ms "
             + $"(ASCII {d.AsciiParse / ms:F0} ms), nested tex {d.Tex / ms:F0} ms"
             + (d.Deep > 0 ? $" ({d.Deep} nested past the depth cap, untimed)" : "");
    }

    /// <summary>Off-device: the nesting arithmetic driven through an isolated Rust <c>ModelZonesCore::close</c>.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ModelZones.SelfCheck");
        long elapsed = 100;
        RustHost.ModelZonesSelfCheckClose(10, 40, 5, 30, elapsed, 20, out long childParse, out long parse, out RustModelZonesSnap snap);

        check.Expect(childParse == 25, $"the nested parse is {childParse}, not 25");
        check.Expect(parse == 10, $"the outer parse is {parse}, not 10");
        check.Expect(snap.Read == 40, $"the reads sum to {snap.Read}, not 40");
        check.Expect(snap.Tex == 25, $"the texture demands sum to {snap.Tex}, not 25");
        check.Expect(snap.Parse == 35, $"the parses sum to {snap.Parse}, not 35");
        check.Expect(snap.Read + snap.Parse + snap.Tex == elapsed, "the three totals do not add up to the outermost elapsed time");
        check.Expect(snap.AsciiParse == 25, $"the ASCII share is {snap.AsciiParse}, not 25");
        check.Expect(snap.Ascii == 1 && snap.Binary == 0, "the sniffed child counts as one ASCII model and no binary one");

        RustModelZonesSnap a = default;
        var b = new RustModelZonesSnap { Calls = 7, Hits = 4, Misses = 3, Binary = 1, Ascii = 2, Tile = 1, Super = 1, Other = 1 };
        string line = Clause(true, in b);
        check.Expect(Clause(true, in a).Length == 0, "an area that loaded no model still prints a clause");
        check.Expect(line.StartsWith("models 3 miss (1 binary / 2 ASCII, 1 tile / 1 super / 1 other) of 7 calls (4 cached),"),
                     $"the clause reads wrong: {line}");

        if (check.Ok) log.Info("ModelZones.SelfCheck: passed");
        return check.Ok;
    }
}
