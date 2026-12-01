using System;
using System.Collections.Generic;

namespace CX.Framework;

/// <summary>Proves <see cref="SelfCheckGuard"/> gates real client launches and detects and restores every kind of
/// leaked configuration (knobs, bags, loaded and retired tables, exceptions). Oracle: hand-written expected gate
/// outcomes, pre-mutation values, and the captured FAIL log lines.</summary>
public static class SelfCheckGuardSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SelfCheckGuard.SelfCheck");

        // Gate truth table: runs off-device always; in a real client only when opted in.
        check.Expect(SelfCheckGuard.ShouldRun(inClient: false, requested: false), "off-device runs self-checks by default");
        check.Expect(SelfCheckGuard.ShouldRun(inClient: false, requested: true), "off-device runs self-checks when requested");
        check.Expect(!SelfCheckGuard.ShouldRun(inClient: true, requested: false), "real client skips self-checks by default");
        check.Expect(SelfCheckGuard.ShouldRun(inClient: true, requested: true), "real client runs self-checks when CX_SELFCHECK=1");

        // Active depth tracking across nested scopes.
        bool outerActive = false, innerActive = false, afterInnerActive = false;
        var quiet = new ExtenderLog { Tap = _ => { } };
        SelfCheckGuard.Isolate("probe.nest", quiet, () =>
        {
            outerActive = SelfCheckGuard.Active;
            SelfCheckGuard.Isolate("probe.inner", quiet, () => innerActive = SelfCheckGuard.Active);
            afterInnerActive = SelfCheckGuard.Active;
        });
        check.Expect(outerActive && innerActive && afterInnerActive, "Active stays true across nested Isolate scopes");

        // Direct Knob<T>.V field write (bypassing Set) is caught and restored.
        Knob<bool> k = General.Commands;
        bool origV = k.V, origBoot = k.Boot, origDis = k.Disabled;
        var lines = new List<string>();
        var tap = new ExtenderLog { Tap = lines.Add };
        SelfCheckGuard.Isolate("probe.directV", tap, () => k.V = !origV);
        check.Expect(k.V == origV, $"direct Knob.V write is restored ({k.V}, want {origV})");
        check.Expect(HasFail(lines, "probe.directV", k.Key), "direct Knob.V leak logs a FAIL naming unit and key");

        // Non-default user value clobbered by Reset() is caught and restored.
        lines.Clear();
        SelfCheckGuard.Isolate("probe.reset", tap, () =>
        {
            k.V = !k.Default;
            SelfCheckGuard.Isolate("probe.reset.inner", tap, () => k.Reset());
            check.Expect(k.V == !k.Default, "Reset() inside inner scope restores non-default value");
        });
        check.Expect(k.V == origV, "outer scope restores original value");
        check.Expect(HasFail(lines, "probe.reset.inner", k.Key), "Reset() leak logs a FAIL");

        // Enforce, Boot, and Disabled leaks are all caught and restored.
        lines.Clear();
        SelfCheckGuard.Isolate("probe.meta", tap, () =>
        {
            k.Enforce(origV ? "0" : "1");
            k.Boot = !origBoot;
            k.Disabled = !origDis;
        });
        check.Expect(!k.Enforced && k.V == origV && k.Boot == origBoot && k.Disabled == origDis,
            "Enforced, V, Boot, and Disabled are all restored");
        check.Expect(HasFail(lines, "probe.meta", "Enforced="), "Enforced leak is reported");
        check.Expect(HasFail(lines, "probe.meta", "Boot="), "Boot leak is reported");
        check.Expect(HasFail(lines, "probe.meta", "Disabled="), "Disabled leak is reported");

        // KnobBag leak is caught and restored.
        KnobBag? bag = FindBag();
        check.Expect(bag != null, "at least one registered KnobBag exists to verify");
        if (bag != null)
        {
            var bagBefore = bag.Pairs;
            lines.Clear();
            SelfCheckGuard.Isolate("probe.bag", tap, () =>
                bag.Replace(new[] { new KeyValuePair<string, string>("cx_probe_key", "leaked") }));
            check.Expect(SelfCheckGuard.DescribePairDiff("bag", bagBefore, bag.Pairs) == null,
                "leaked KnobBag pairs are restored");
            check.Expect(HasFail(lines, "probe.bag", bag.KeyPrefix), "KnobBag leak logs a FAIL");
        }

        // Settings._values and Settings._retired leaks are caught and restored.
        string retiredKey = Settings.RetiredKeys[0];
        string? origRetired = Settings.Retired(retiredKey);
        lines.Clear();
        SelfCheckGuard.Isolate("probe.settings", tap, () =>
            Settings.Read($"cx-selfcheck-guard.probe=1\n{retiredKey}=leaked\n"));
        check.Expect(Settings.Raw("cx-selfcheck-guard.probe") == null && Settings.Retired(retiredKey) == origRetired,
            "leaked Settings._values and Settings._retired entries are restored");
        check.Expect(HasFail(lines, "probe.settings", "Settings.Values"), "Settings.Values leak logs a FAIL");
        check.Expect(HasFail(lines, "probe.settings", "Settings.Retired"), "Settings.Retired leak logs a FAIL");

        // Exception thrown mid-suite still restores leaked state and rethrows.
        lines.Clear();
        bool threw = false;
        try
        {
            SelfCheckGuard.Isolate("probe.throw", tap, () =>
            {
                k.V = !origV;
                throw new InvalidOperationException("boom");
            });
        }
        catch (InvalidOperationException) { threw = true; }
        check.Expect(threw && k.V == origV, "exception propagates and leaked knob is still restored");
        check.Expect(HasFail(lines, "probe.throw", k.Key), "leak before exception still logs a FAIL");

        // Clean suite that restores what it touched emits no FAIL.
        lines.Clear();
        SelfCheckGuard.Isolate("probe.clean", tap, () => { k.V = !origV; k.V = origV; });
        check.Expect(lines.Count == 0, $"clean suite emits no FAIL lines (got {lines.Count})");

        // Notices inside an active self-check still log to the extender log, but never reach Notice.Sink.
        check.Expect(Notice.ShouldSink(guardActive: false) && !Notice.ShouldSink(guardActive: true),
            "Notice.ShouldSink withholds UI chat sinks only while SelfCheckGuard is active");
        lines.Clear();
        Action<string>? savedSink = Notice.Sink;
        bool sunk = false;
        try
        {
            Notice.Sink = _ => sunk = true;
            SelfCheckGuard.Isolate("probe.notice", tap, () => Notice.Show(tap, "probe notice"));
        }
        finally { Notice.Sink = savedSink; }
        check.Expect(!sunk && lines.Exists(l => l.Contains("[notice] probe notice", StringComparison.Ordinal)),
            $"Notice.Show inside an active self-check logs without firing Notice.Sink (sunk={sunk}, lines={lines.Count})");

        log.Info(check.Ok ? "SelfCheckGuard.SelfCheck: passed" : "SelfCheckGuard.SelfCheck: FAILED");
    }

    private static bool HasFail(List<string> lines, string unit, string detail)
    {
        for (int i = 0; i < lines.Count; i++)
            if (lines[i].Contains("FAIL", StringComparison.Ordinal)
                && lines[i].Contains(unit, StringComparison.Ordinal)
                && lines[i].Contains(detail, StringComparison.Ordinal))
                return true;
        return false;
    }

    private static KnobBag? FindBag()
    {
        foreach (KnobGroup g in KnobGroup.All)
            if (g.Bags.Count > 0) return g.Bags[0];
        return null;
    }
}
