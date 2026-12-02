using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Where an area load's resources are actually read from: backed by lock-free atomic tallies in
/// <c>cx_host::services::engine_zones</c>.
/// </summary>
internal static class ResSources
{
    private enum Src { None, Key, Erf, Dir, NwSync, Other }

    private const int KindNone = 0, KindKey = 1, KindErf = 2, KindDir = 3, KindNwSync = 5;

    private static int Bucket(int kind) => RustHost.ResSourcesBucket(kind);

    /// <summary>File one demand, nested ones included. <paramref name="texture"/> = its restype is DDS, TGA or PLT.</summary>
    internal static void Note(int kind, bool texture) => RustHost.ResSourcesNote(kind, texture);

    /// <summary>Start an area load's tally over.</summary>
    internal static void Reset() => RustHost.ResSourcesReset();

    /// <summary>The tally as one clause, buckets that saw nothing left out; empty when nothing was filed. Cold.</summary>
    internal static string Line()
    {
        RustResSourcesSnap s = RustHost.ResSourcesSnapshot();
        long t = s.Tex0 + s.Tex1 + s.Tex2 + s.Tex3 + s.Tex4 + s.Tex5;
        long r = s.Rest0 + s.Rest1 + s.Rest2 + s.Rest3 + s.Rest4 + s.Rest5;
        if (t + r == 0) return "";
        var sb = new System.Text.StringBuilder($"demands {t + r} ({t} texture)");
        ReadOnlySpan<long> tex = stackalloc long[] { s.Tex0, s.Tex1, s.Tex2, s.Tex3, s.Tex4, s.Tex5 };
        ReadOnlySpan<long> rest = stackalloc long[] { s.Rest0, s.Rest1, s.Rest2, s.Rest3, s.Rest4, s.Rest5 };
        for (int i = 0; i < 6; i++)
        {
            if (tex[i] + rest[i] == 0) continue;
            sb.Append($" {(Src)i} {tex[i] + rest[i]} ({tex[i]} tex)");
        }
        return sb.ToString();
    }

    /// <summary>Off-device: the bucket map against the four kinds the engine dispatches on, the unknown
    /// catch-all, and that the line counts textures inside the total rather than beside it.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ResSources.SelfCheck");
        check.Expect(Bucket(KindKey) == (int)Src.Key && Bucket(KindErf) == (int)Src.Erf
                     && Bucket(KindDir) == (int)Src.Dir && Bucket(KindNwSync) == (int)Src.NwSync
                     && Bucket(KindNone) == (int)Src.None, "a RESID kind lands in the wrong bucket");
        check.Expect(Bucket(4) == (int)Src.Other && Bucket(-1) == (int)Src.Other && Bucket(99) == (int)Src.Other,
                     "a kind the engine does not dispatch on is not filed as Other");
        Reset();
        check.Expect(Line().Length == 0, "an empty tally prints nothing at all");
        Note(KindKey, true); Note(KindKey, false); Note(KindNwSync, true); Note(7, false);
        string line = Line();
        check.Expect(line.StartsWith("demands 4 (2 texture)"), $"the totals are wrong: {line}");
        check.Expect(line.Contains("Key 2 (1 tex)") && line.Contains("NwSync 1 (1 tex)") && line.Contains("Other 1 (0 tex)")
                     && !line.Contains("Dir"), $"the per-bucket clause is wrong: {line}");
        Reset();
        if (check.Ok) log.Info("ResSources.SelfCheck: passed");
        return check.Ok;
    }
}
