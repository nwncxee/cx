using System;
using System.Threading;

namespace CX.Framework;

public static unsafe partial class Affinity
{
    /// <summary>A worker of a pinned thread gets back exactly the CPUs the thread had before the pin, on throwaway
    /// threads. Oracle: the kernel's own mask, read before the pin and again inside the worker, under a launch mask
    /// with a gap and no CPU 0 where the machine has the cores for one.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Affinity.SelfCheck");
        if (OperatingSystem.IsWindows()) { check.Skip("the main-thread pin is Linux only"); return; }
        byte[]? launch = null, pinned = null, worker = null, again = null;
        bool unpinnedLeft = false, pinOk = false, clearOk = false;
        int cpu = -1;
        OnThread(() =>
        {
            launch = Restrict();
            if (launch == null) return;
            var s = new PinState();
            unpinnedLeft = ClearThis(s) && Same(MaskOfThis(), launch);
            cpu = First(launch);
            pinOk = PinThis(s, cpu);
            pinned = MaskOfThis();
            OnThread(() => { clearOk = ClearThis(s); worker = MaskOfThis(); });
            // a second pin must not take the first one's single CPU for the launch mask
            PinThis(s, cpu);
            OnThread(() => { ClearThis(s); again = MaskOfThis(); });
        });
        check.Expect(launch != null, "the kernel gave no affinity mask");
        if (launch != null)
        {
            check.Expect(unpinnedLeft, "with nothing pinned a worker's mask changed");
            check.Expect(pinOk && pinned != null && Count(pinned) == 1 && First(pinned) == cpu, $"the pin did not hold the thread on cpu {cpu}");
            check.Expect(clearOk && Same(worker, launch), $"a pinned thread's worker has {Text(worker)}, not the launch's {Text(launch)}");
            check.Expect(Same(again, launch), $"after a second pin a worker has {Text(again)}, not the launch's {Text(launch)}");
        }
        if (check.Ok) log.Info($"Affinity.SelfCheck: passed (launch mask {Text(launch)})");
    }

    /// <summary>The calling thread cut to every other CPU it has past the first, when it has four or more; its mask then.</summary>
    private static byte[]? Restrict()
    {
        if (MaskOfThis() is not { } all) return null;
        if (Count(all) < 4) return all;
        var cut = new byte[MaskBytes];
        int seen = 0;
        for (int c = 0; c < MaskBytes * 8; c++)
            if (Has(all, c) && (seen++ & 1) == 1) cut[c >> 3] |= (byte)(1 << (c & 7));
        fixed (byte* m = cut) return sched_setaffinity(0, MaskBytes, m) == 0 ? MaskOfThis() : all;
    }

    private static void OnThread(Action body)
    {
        var t = new Thread(() => body()) { IsBackground = true, Name = "cx-affinity-check" };
        t.Start();
        t.Join();
    }

    private static bool Has(byte[] mask, int cpu) => (mask[cpu >> 3] & (1 << (cpu & 7))) != 0;

    private static bool Same(byte[]? a, byte[]? b) => a != null && b != null && a.AsSpan().SequenceEqual(b);

    private static int Count(byte[] mask)
    {
        int n = 0;
        for (int c = 0; c < MaskBytes * 8; c++) if (Has(mask, c)) n++;
        return n;
    }

    private static int First(byte[] mask)
    {
        for (int c = 0; c < MaskBytes * 8; c++) if (Has(mask, c)) return c;
        return -1;
    }

    private static string Text(byte[]? mask)
    {
        if (mask == null) return "no mask";
        var cpus = new System.Collections.Generic.List<int>();
        for (int c = 0; c < MaskBytes * 8; c++) if (Has(mask, c)) cpus.Add(c);
        return string.Join(",", cpus);
    }
}
