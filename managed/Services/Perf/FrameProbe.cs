using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Frame-time &amp; model-view CPU percentile probe thin wrapper backed by <c>cx_host::services::frame_probe</c>.</summary>
public sealed class FrameProbe : IExtenderService
{
    /// <summary>Frames the rings hold; a window closes when they fill or 5 s has passed.</summary>
    internal const int Cap = 1024;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _ = General.FrameTimes;
        SelfCheckGuard.Run("FrameProbe.SelfCheck", log, () => SelfCheck(log));
    }

    /// <summary>Is the recorder on? The brackets read the clock only then.</summary>
    internal static bool On => RustHost.FrameProbeIsOn;

    /// <summary>Move a span: add the time since <paramref name="t"/> to this frame's model-view CPU, and restart it when
    /// <paramref name="running"/>, stop it otherwise. A span starts from 0.</summary>
    internal static void Lap(ref long t, bool running) => RustHost.FrameProbeLap(ref t, running);

    /// <summary>One presented frame of <paramref name="dt"/> ticks, folded in; closes and logs the window when it is full or old.</summary>
    internal static void Frame(long dt) => RustHost.FrameProbeFrame(dt);

    /// <summary>The nearest-rank percentile of the first <paramref name="n"/> values of ascending <paramref name="sorted"/>.</summary>
    internal static long Nearest(long[] sorted, int n, int pct) => RustHost.FrameProbeNearest(sorted, n, pct);

    /// <summary>Oracle: ranks worked out by hand on twenty literals and five literals.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        long[] twenty = { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 100 };
        check.Expect(Nearest(twenty, 20, 50) == 10, "p50 of twenty is the 10th value");
        check.Expect(Nearest(twenty, 20, 95) == 19, "p95 of twenty is the 19th value");
        check.Expect(Nearest(twenty, 20, 99) == 100, "p99 of twenty is the 20th value, the outlier");
        check.Expect(Nearest(twenty, 20, 100) == 100, "max of twenty is the 20th value");
        long[] five = { 2, 4, 6, 8, 1000 };
        check.Expect(Nearest(five, 5, 50) == 6, "p50 of five is the 3rd value");
        check.Expect(Nearest(five, 5, 95) == 1000, "p95 of five is the 5th value");
        check.Expect(Nearest(five, 3, 99) == 6, "only the first n values count");
        check.Expect(Nearest(five, 0, 50) == 0, "no values read as 0");
        log.Info(check.Ok ? "FrameProbe.SelfCheck: passed" : "FrameProbe.SelfCheck: FAILED");
    }
}
