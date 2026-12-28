using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// The boot read of <c>cx.cfg</c> (ADR 0025): one flat <c>key=value</c> file, read once pre-main, that every
/// <see cref="Knob{T}"/> binds its saved value from and <see cref="KnobFile"/> writes back. The PATH is latched
/// here, not lazily: <see cref="EngineLink.ConfigPath"/> answers differently before and after the engine exists and
/// boot knobs are read at both moments, so <see cref="Load"/> runs once, pre-main, beside <c>nwn.ini</c>.
/// </summary>
public static class Settings
{
    /// <summary>The one settings file (ADR 0025): read here once, pre-main; written back by
    /// <see cref="KnobFile"/> from the knob registry.</summary>
    public const string FileName = "cx.cfg";

    private static readonly Dictionary<string, string> _values = new(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<string, string> _retired = new(StringComparer.OrdinalIgnoreCase);
    private static string _path = "";

    /// <summary>The file <see cref="Load"/> actually read, resolved at that one pre-main moment. Reported
    /// rather than re-resolved: <see cref="EngineLink.ConfigPath"/> answers differently once the engine exists,
    /// so asking it again at command time would name a file nothing reads.</summary>
    public static string Path => _path;

    /// <summary>True once <see cref="Load"/> has run. A read before that gets defaults, which is a wiring
    /// bug rather than a user error -- hence the log line.</summary>
    public static bool Loaded { get; private set; }

    /// <summary>Whether <see cref="Load"/> found a <c>cx.cfg</c>: the player upgraded CX rather than installed it.</summary>
    public static bool Existed { get; private set; }

    /// <summary>Read the file. Once, from the host, before any service is constructed. Missing or unreadable
    /// file means "every default stands", and a missing one is created by the next <see cref="KnobFile"/> write;
    /// a malformed line is skipped, per <see cref="ConfigFile.ForEachPair"/>.</summary>
    public static void Load(ExtenderLog? log)
    {
        if (Loaded) return;
        Loaded = true;
        // ReadTextNow, ungated: waiting for the engine user dir here would mean the capability gates never
        // see their own settings.
        Read(ConfigFile.ReadTextNow(FileName, log, out _path));
        Existed = File.Exists(_path);
        if (_values.Count > 0) log?.Info($"settings: {_values.Count} key(s) from {_path}");
        // On-device only: off-device the path is the real user's, and the demo never writes it.
        if (!Existed && EngineLink.InClient()) KnobFile.ArmFirstRun();
    }

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe byte cxrs_settings_is_retired_key(byte* ptr, nuint len);

    private static unsafe bool IsRetiredKey(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* p = kb) return cxrs_settings_is_retired_key(p, (nuint)kb.Length) != 0;
    }

    /// <summary>Keys an older CX wrote for a setting that is gone: dropped on read, so the next write leaves them out.</summary>
    internal static readonly string[] RetiredKeys = ["chase.actionkey", "topdown.actionkey", "driving.actionkey", "general.logs", "walls.margin", "walls.armin", "walls.armout", "walls.armradius", "walls.fade", "walls.floor", "walls.radius", "vfog.mist", "chat.complete", "water.rect", "free.enabled", "free.exitoncombat", "free.togglekey", "free.upkey", "free.downkey", "free.rollleftkey", "free.rollrightkey", "free.speed", "free.leash", "free.fov", "free.sens", "free.turn", "free.roll"];

    /// <summary>Retired keys whose value carries on in a live key: an older cx.cfg's ground mist switch is the Air
    /// switch now, and <c>chat.complete</c> (0/1) maps into <c>chat.tab</c> (off/complete names). A file that also
    /// sets the live key keeps its own value. Photo mode was the free camera: each <c>free.*</c> key carries on as the
    /// <c>photo.*</c> key of the same name.</summary>
    internal static readonly (string From, string To)[] RetiredInto = [("vfog.mist", "air.enabled"), ("chat.complete", "chat.tab"), .. FreeIntoPhoto()];

    private static IEnumerable<(string From, string To)> FreeIntoPhoto()
    {
        foreach (string k in RetiredKeys)
            if (k.StartsWith("free.", StringComparison.Ordinal)) yield return (k, "photo." + k["free.".Length..]);
    }

    /// <summary>Take every pair of <paramref name="text"/>, in <c>cx.cfg</c>'s own format, into the loaded table,
    /// less the <see cref="RetiredKeys"/>, which go aside for <see cref="Retired"/>.</summary>
    internal static void Read(string text)
    {
        var carried = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        ConfigFile.ForEachPair(text, (k, v) =>
        {
            if (!IsRetiredKey(k))
            {
                _values[k] = v;
                set.Add(k);
                return;
            }
            _retired[k] = v;
            int into = Array.FindIndex(RetiredInto, r => string.Equals(r.From, k, StringComparison.OrdinalIgnoreCase));
            if (into >= 0) carried[RetiredInto[into].To] = v;
        });
        foreach (var (key, v) in carried)
            if (!set.Contains(key)) _values[key] = v;
    }

    /// <summary>A retired key's value as the file held it, or null: what a setting that replaced it carries over once.</summary>
    internal static string? Retired(string key) => _retired.TryGetValue(key, out string? v) ? v : null;

    /// <summary>Drop <paramref name="key"/> from the loaded table: a self-check takes back what it fed <see cref="Read"/>.</summary>
    internal static void Forget(string key) { _values.Remove(key); _retired.Remove(key); }

    /// <summary>Snapshot of the loaded and retired tables, for <see cref="SelfCheckGuard"/>.</summary>
    internal sealed record TableSnapshot(KeyValuePair<string, string>[] Values, KeyValuePair<string, string>[] Retired);

    /// <summary>Captures both the loaded and retired key tables.</summary>
    internal static TableSnapshot CaptureTables() => new(CopyPairs(_values), CopyPairs(_retired));

    /// <summary>Compares against <paramref name="saved"/>; restores both tables silently and names any drift.</summary>
    internal static string? RestoreTablesIfChanged(TableSnapshot saved)
    {
        string? vDiff = SelfCheckGuard.DescribePairDiff("Settings.Values", saved.Values, CopyPairs(_values));
        string? rDiff = SelfCheckGuard.DescribePairDiff("Settings.Retired", saved.Retired, CopyPairs(_retired));
        if (vDiff == null && rDiff == null) return null;
        _values.Clear();
        foreach (var kv in saved.Values) _values[kv.Key] = kv.Value;
        _retired.Clear();
        foreach (var kv in saved.Retired) _retired[kv.Key] = kv.Value;
        return vDiff != null && rDiff != null ? vDiff + "; " + rDiff : vDiff ?? rDiff;
    }

    private static KeyValuePair<string, string>[] CopyPairs(Dictionary<string, string> src)
    {
        if (src.Count == 0) return Array.Empty<KeyValuePair<string, string>>();
        var a = new KeyValuePair<string, string>[src.Count];
        int i = 0;
        foreach (var kv in src) a[i++] = kv;
        return a;
    }

    /// <summary>One key straight from the file, before <see cref="Load"/>: what the host's first line reads.</summary>
    public static string? Peek(string key)
    {
        string? found = null;
        ConfigFile.ForEachPair(ConfigFile.ReadTextNow(FileName, null, out _), (k, v) =>
        {
            if (string.Equals(k, key, StringComparison.OrdinalIgnoreCase)) found = v;
        });
        return found;
    }

    /// <summary>The value as loaded, or null when unset. The knob registry's bind: a <see cref="Knob{T}"/>
    /// parses this itself.</summary>
    public static string? Raw(string key) => _values.TryGetValue(key, out string? v) ? v : null;

    /// <summary>Every loaded pair, verbatim: what <see cref="KnobFile"/> preserves when no declaration
    /// claims the key.</summary>
    public static IEnumerable<KeyValuePair<string, string>> Pairs => _values;

    /// <summary>Every set key starting with <paramref name="prefix"/> (case-folded), with its value RAW --
    /// not lowercased, because the values are paths.</summary>
    public static List<(string Key, string Value)> Prefixed(string prefix)
    {
        var r = new List<(string, string)>();
        foreach (var kv in _values)
            if (kv.Key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) && kv.Value.Length > 0)
                r.Add((kv.Key.ToLowerInvariant(), kv.Value));
        r.Sort((a, b) => string.CompareOrdinal(a.Item1, b.Item1));
        return r;
    }

    /// <summary>The prefixed read, off-device. Runs against the live table, so it uses keys no real setting
    /// claims and leaves none behind.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        _values["cx-selfcheck-pfx.Mixed"] = "/Case/Kept.ttf";
        var pf = Prefixed("cx-selfcheck-pfx.");
        check.Expect(pf.Count == 1 && pf[0].Key == "cx-selfcheck-pfx.mixed" && pf[0].Value == "/Case/Kept.ttf",
            "a prefixed read keeps the value's case and folds the key");
        _values.Remove("cx-selfcheck-pfx.Mixed");
        check.Expect(Raw("cx-selfcheck-pfx.Mixed") == null, "the check leaves no probe behind");

        log.Info(check.Ok ? "Settings.SelfCheck: passed" : "Settings.SelfCheck: FAILED");
    }
}
