using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using CX.Rhi;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>Pipelines the frame thread built since the last period line, under the loading hold or past it, and
    /// the material pipelines past it in the first seconds after a hold lifted.</summary>
    private sealed class TallyState
    {
        public int Frame, Material, Held;
        public double FrameMs, WorstMs;
        /// <summary>The timestamp the last hold lifted at, 0 once its window's line is written; and the material
        /// pipelines built on the frame since.</summary>
        public long LiftedAt;
        public int AfterLift, OthersAfterLift;
        public bool UnderHold;
        /// <summary>The first material pipelines the window counted, by label: what the prewarm missed; and the first
        /// of the rest, which no prewarm builds yet.</summary>
        public readonly List<string> Missed = new(), Others = new();
        /// <summary>Per <see cref="Features"/> entry, the pipelines built from the last hold's start: under it, and on
        /// the frame in the window after it.</summary>
        public readonly int[] FeatHeld = new int[Features.Length], FeatFrame = new int[Features.Length];
    }

    /// <summary>The passes the by-feature line counts, each told by the label prefix its pipelines carry.</summary>
    private static readonly (string Name, string Prefix)[] Features =
        [("grass", PipeFeatures.Grass), ("particles", PipeFeatures.Particles), ("environment probe", PipeFeatures.Probe),
         ("CX windows", PipeFeatures.CxWindow)];

    /// <summary>The <see cref="Features"/> entry pipeline <paramref name="what"/> belongs to, or -1.</summary>
    private static int FeatureOf(string what) => RustHost.P16VkTallyFeatureOf(what);

    private readonly TallyState _tally = new();

    /// <summary>The window after a loading screen lifts in which a material pipeline built on the frame means the
    /// prewarm missed it.</summary>
    private const double AfterLiftSeconds = 10;

    /// <summary>The loading hold is up: a pipeline built now is counted apart, as the hold's own work. Set every frame;
    /// the frame the hold lifts opens the window <see cref="AfterLiftSeconds"/> long.</summary>
    internal bool UnderHold
    {
        get => _tally.UnderHold;
        set
        {
            TallyState t = _tally;
            switch (RustHost.P16VkTallyHoldTransition(t.UnderHold, value, t.LiftedAt != 0))
            {
                case RustHost.P16VkHoldTransLift:
                    t.LiftedAt = Stopwatch.GetTimestamp();
                    t.AfterLift = t.OthersAfterLift = 0;
                    t.Missed.Clear();
                    t.Others.Clear();
                    break;
                case RustHost.P16VkHoldTransEnterAndClose:
                    CloseWindow(t);
                    Array.Clear(t.FeatHeld);
                    Array.Clear(t.FeatFrame);
                    break;
                case RustHost.P16VkHoldTransEnter:
                    Array.Clear(t.FeatHeld);
                    Array.Clear(t.FeatFrame);
                    break;
            }
            t.UnderHold = value;
        }
    }

    /// <summary>The window after the last lift is still open.</summary>
    private bool InWindow(TallyState t) => t.LiftedAt != 0 && Stopwatch.GetElapsedTime(t.LiftedAt).TotalSeconds < AfterLiftSeconds;

    /// <summary>One pipeline the frame thread just built, from <paramref name="since"/>; <paramref name="material"/>
    /// for one the area's prewarm owns, named <paramref name="what"/>.</summary>
    private void Tallied(long since, bool material, string what = "")
    {
        TallyState t = _tally;
        int feat = FeatureOf(what);
        RustP16VkTallyRecordPlan plan = RustHost.P16VkTallyRecordPipeline(
            t.UnderHold, InWindow(t), material, feat, t.Missed.Count, t.Others.Count);
        if (plan.IncHeld != 0)
        {
            t.Held++;
            if (plan.IncFeatHeld != 0) t.FeatHeld[feat]++;
            return;
        }
        if (plan.IncFeatFrame != 0) t.FeatFrame[feat]++;
        double ms = Stopwatch.GetElapsedTime(since).TotalMilliseconds;
        t.Frame++;
        t.FrameMs += ms;
        if (ms > t.WorstMs) t.WorstMs = ms;
        if (plan.IncMaterial != 0) t.Material++;
        if (plan.IncAfterLift != 0)
        {
            t.AfterLift++;
            if (plan.PushMissed != 0) t.Missed.Add(what);
        }
        if (plan.IncOthersAfterLift != 0)
        {
            t.OthersAfterLift++;
            if (plan.PushOthers != 0) t.Others.Add(what);
        }
    }

    /// <summary>The by-feature line the window after a lift closes with: each <see cref="Features"/> entry's pipelines
    /// built from the last hold's start, under it and on the frame since it lifted.</summary>
    internal string FeatureLine
    {
        get
        {
            TallyState t = _tally;
            var feats = new string[Features.Length];
            for (int i = 0; i < feats.Length; i++)
                feats[i] = $"{Features[i].Name} {t.FeatHeld[i]} under the hold, {t.FeatFrame[i]} on the frame";
            return $"[vkpipe] by feature, from the hold to {AfterLiftSeconds:F0} s after it: {string.Join("; ", feats)}";
        }
    }

    /// <summary>The window after the last lift's lines to the log (pipelines, features, shader compiles), and the window
    /// shut: when it has run its length, or when the next hold begins first, before that hold's counts start again.</summary>
    private void CloseWindow(TallyState t)
    {
        _log.Always($"VkBackend: [vkpipe] after the loading screen: {t.AfterLift} material pipeline{(t.AfterLift == 1 ? "" : "s")} "
                  + $"built on the frame in the first {AfterLiftSeconds:F0} s"
                  + (t.Missed.Count > 0 ? $", the first {string.Join("; ", t.Missed)}" : "")
                  + $"; {t.OthersAfterLift} other pipeline{(t.OthersAfterLift == 1 ? "" : "s")}"
                  + (t.Others.Count > 0 ? $", the first {string.Join("; ", t.Others)}" : ""));
        _log.Always($"VkBackend: {FeatureLine}");
        int fresh = VulkanToolchain.FreshCompiles;
        _log.Always($"VkBackend: [vkshader] {fresh} shader stage{(fresh == 1 ? "" : "s")} compiled since launch");
        t.LiftedAt = 0;
    }

    /// <summary>The period's line: pipelines built on the frame, their milliseconds and the slowest, the material ones
    /// among them, and those built under the loading hold; once the window after a lift has closed, its own line goes
    /// to the log first. Starts the next period.</summary>
    internal string PipelinePeriod()
    {
        TallyState t = _tally;
        if (t.LiftedAt != 0 && !InWindow(t)) CloseWindow(t);
        string line = $"[vkpipe] {t.Frame} pipeline{(t.Frame == 1 ? "" : "s")} built on the frame in {t.FrameMs:F2} ms "
                    + $"(worst {t.WorstMs:F2} ms), {t.Material} of them a material's; {t.Held} under the loading hold";
        t.Frame = t.Material = t.Held = 0;
        t.FrameMs = t.WorstMs = 0;
        return line;
    }
}
