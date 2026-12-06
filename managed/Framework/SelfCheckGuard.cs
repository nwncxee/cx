using System;
using System.Collections.Generic;
using System.Threading;

namespace CX.Framework;

/// <summary>Gates self-checks out of real player launches and isolates every suite's configuration mutations.
/// In a real client, suites stand down unless <c>CX_SELFCHECK=1</c>; whenever a suite runs, any knob, bag,
/// <see cref="Settings"/> table or <see cref="KnobFile"/> write it leaks is logged as a FAIL and restored.</summary>
public static class SelfCheckGuard
{
    private sealed class GuardState
    {
        public int Depth;
    }

    private static readonly GuardState _state = new();

    /// <summary>True while inside an <see cref="Isolate(string, ExtenderLog, Action)"/> scope.</summary>
    public static bool Active => Volatile.Read(ref _state.Depth) > 0;

    /// <summary>True when self-checks run this launch: always off-device, or in a real client only when asked.</summary>
    public static bool Enabled => ShouldRun(EngineLink.InClient(), HostEnv.SelfChecksRequested);

    /// <summary>Pure gate decision, separated so a self-check can prove every branch without touching the host.</summary>
    internal static bool ShouldRun(bool inClient, bool requested) => !inClient || requested;

    /// <summary>Runs <paramref name="body"/> only when <see cref="Enabled"/>, isolated by a config snapshot.</summary>
    public static void Run(string name, ExtenderLog log, Action body)
    {
        if (!Enabled) return;
        Isolate(name, log, body);
    }

    /// <summary>Runs <paramref name="body"/> only when <see cref="Enabled"/>, returning <c>true</c> when skipped.</summary>
    public static bool Run(string name, ExtenderLog log, Func<bool> body)
        => !Enabled || Isolate(name, log, body);

    /// <summary>Runs <paramref name="body"/> unconditionally (for boot safety gates), isolated by a config snapshot.</summary>
    public static T Isolate<T>(string name, ExtenderLog log, Func<T> body)
    {
        ConfigSnapshot snap = Capture();
        Interlocked.Increment(ref _state.Depth);
        try { return body(); }
        finally
        {
            Interlocked.Decrement(ref _state.Depth);
            snap.VerifyAndRestore(name, log);
        }
    }

    /// <summary>Runs <paramref name="body"/> unconditionally, isolated by a config snapshot.</summary>
    public static void Isolate(string name, ExtenderLog log, Action body)
    {
        ConfigSnapshot snap = Capture();
        Interlocked.Increment(ref _state.Depth);
        try { body(); }
        finally
        {
            Interlocked.Decrement(ref _state.Depth);
            snap.VerifyAndRestore(name, log);
        }
    }

    /// <summary>Takes a point-in-time snapshot of every registered knob, bag, <see cref="Settings"/> table and write counter.</summary>
    internal static ConfigSnapshot Capture() => ConfigSnapshot.Take();

    /// <summary>Compares two case-insensitive key/value snapshots and describes any drift, or returns null when identical.</summary>
    internal static string? DescribePairDiff(string owner, KeyValuePair<string, string>[] before, KeyValuePair<string, string>[] after)
    {
        if (before.Length == 0 && after.Length == 0) return null;
        var bMap = new Dictionary<string, string>(before.Length, StringComparer.OrdinalIgnoreCase);
        foreach (var kv in before) bMap[kv.Key] = kv.Value;
        var aMap = new Dictionary<string, string>(after.Length, StringComparer.OrdinalIgnoreCase);
        foreach (var kv in after) aMap[kv.Key] = kv.Value;

        List<string>? diffs = null;
        foreach (var kv in bMap)
        {
            if (!aMap.TryGetValue(kv.Key, out string? now))
                (diffs ??= new()).Add($"removed {kv.Key} (was {kv.Value})");
            else if (!string.Equals(now, kv.Value, StringComparison.Ordinal))
                (diffs ??= new()).Add($"{kv.Key}={now} (was {kv.Value})");
        }
        foreach (var kv in aMap)
        {
            if (!bMap.ContainsKey(kv.Key))
                (diffs ??= new()).Add($"added {kv.Key}={kv.Value}");
        }
        if (diffs == null) return null;
        int show = Math.Min(diffs.Count, 4);
        string tail = diffs.Count > show ? $" (+{diffs.Count - show} more)" : "";
        return $"{owner}: {string.Join(", ", diffs.GetRange(0, show))}{tail}";
    }

    /// <summary>Captured user configuration across all registered groups, bags, loaded tables and write counters.</summary>
    internal sealed class ConfigSnapshot
    {
        private readonly (Knob Knob, object? State)[] _knobs;
        private readonly (KnobBag Bag, KeyValuePair<string, string>[] Pairs)[] _bags;
        private readonly int _groupCount;
        private readonly Settings.TableSnapshot _tables;
        private readonly int _writes;
        private readonly int _fires;

        private ConfigSnapshot((Knob, object?)[] knobs, (KnobBag, KeyValuePair<string, string>[])[] bags,
                               int groupCount, Settings.TableSnapshot tables, int writes, int fires)
        {
            _knobs = knobs;
            _bags = bags;
            _groupCount = groupCount;
            _tables = tables;
            _writes = writes;
            _fires = fires;
        }

        internal static ConfigSnapshot Take()
        {
            IReadOnlyList<KnobGroup> groups = KnobGroup.All;
            int kc = 0, bc = 0;
            for (int i = 0; i < groups.Count; i++) { kc += groups[i].Knobs.Count; bc += groups[i].Bags.Count; }
            var knobs = kc == 0 ? Array.Empty<(Knob, object?)>() : new (Knob, object?)[kc];
            var bags = bc == 0 ? Array.Empty<(KnobBag, KeyValuePair<string, string>[])>() : new (KnobBag, KeyValuePair<string, string>[])[bc];
            int ki = 0, bi = 0;
            for (int i = 0; i < groups.Count; i++)
            {
                KnobGroup g = groups[i];
                for (int j = 0; j < g.Knobs.Count; j++) knobs[ki++] = (g.Knobs[j], g.Knobs[j].CaptureState());
                for (int j = 0; j < g.Bags.Count; j++) bags[bi++] = (g.Bags[j], g.Bags[j].Pairs);
            }
            return new ConfigSnapshot(knobs, bags, groups.Count, Settings.CaptureTables(), KnobFile.Writes, KnobFile.Fires);
        }

        /// <summary>Verifies nothing drifted; restores any leaked knob, bag or table and logs a FAIL on <paramref name="log"/>.</summary>
        internal bool VerifyAndRestore(string unit, ExtenderLog log)
        {
            var check = new Checker(log, "SelfCheckGuard.SelfCheck");
            for (int i = 0; i < _knobs.Length; i++)
            {
                string? kDiff = _knobs[i].Knob.RestoreIfChanged(_knobs[i].State);
                if (kDiff != null) check.Expect(kDiff == null, $"{unit} leaked configuration: {kDiff}");
            }
            IReadOnlyList<KnobGroup> groupsNow = KnobGroup.All;
            for (int i = _groupCount; i < groupsNow.Count; i++)
            {
                KnobGroup g = groupsNow[i];
                for (int j = 0; j < g.Knobs.Count; j++)
                {
                    Knob k = g.Knobs[j];
                    if (k.BootMoved || k.Enforced || !k.BootIntact)
                        check.Expect(!k.BootMoved && !k.Enforced && k.BootIntact,
                            $"{unit} mutated newly-declared knob {k.Key}: V={k.Format()} (boot {k.FormatBoot()})");
                }
            }
            for (int i = 0; i < _bags.Length; i++)
            {
                string? bDiff = _bags[i].Bag.RestoreIfChanged(_bags[i].Pairs);
                if (bDiff != null) check.Expect(bDiff == null, $"{unit} leaked configuration: {bDiff}");
            }
            string? tDiff = Settings.RestoreTablesIfChanged(_tables);
            if (tDiff != null) check.Expect(tDiff == null, $"{unit} leaked configuration: {tDiff}");
            if (KnobFile.Writes != _writes || KnobFile.Fires != _fires)
                check.Expect(KnobFile.Writes == _writes && KnobFile.Fires == _fires,
                    $"{unit} leaked configuration: KnobFile writes {_writes}->{KnobFile.Writes}, fires {_fires}->{KnobFile.Fires}");
            return check.Ok;
        }
    }
}
