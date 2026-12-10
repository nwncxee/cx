using System;
using CX.Framework;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>Off-device self-check for <c>VK_NV_low_latency2</c> / <c>VK_AMD_anti_lag</c> extension selection,
    /// unusual-GPU isolation, monotonic present/submit IDs, and default knob wiring.
    /// Oracle: hand-written PCI vendor IDs and feature matrices for NVIDIA, AMD, Intel, Apple, Qualcomm, and software GPUs.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LatencySelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // NVIDIA (0x10DE): requires VK_NV_low_latency2 + VK_KHR_present_id + presentId feature.
        check.Expect(PickLowLatency(0x10DE, true, true, true, false, false) == LowLatencyKind.NvLowLatency2,
            "NVIDIA GPU with VK_NV_low_latency2 + VK_KHR_present_id + presentId selects NvLowLatency2");
        check.Expect(PickLowLatency(0x10DE, true, false, false, false, false) == LowLatencyKind.None,
            "NVIDIA GPU missing VK_KHR_present_id refuses NvLowLatency2");
        check.Expect(PickLowLatency(0x10DE, true, true, false, false, false) == LowLatencyKind.None,
            "NVIDIA GPU with presentId feature false refuses NvLowLatency2");

        // AMD (0x1002): requires VK_AMD_anti_lag + antiLag feature.
        check.Expect(PickLowLatency(0x1002, false, false, false, true, true) == LowLatencyKind.AmdAntiLag,
            "AMD GPU with VK_AMD_anti_lag + antiLag feature selects AmdAntiLag");
        check.Expect(PickLowLatency(0x1002, false, false, false, true, false) == LowLatencyKind.None,
            "AMD GPU with antiLag feature false refuses AmdAntiLag");

        // Dual-extension hosts (e.g. Vulkan layers): pick native vendor extension first.
        check.Expect(PickLowLatency(0x10DE, true, true, true, true, true) == LowLatencyKind.NvLowLatency2,
            "NVIDIA GPU advertising both extensions prefers NvLowLatency2");
        check.Expect(PickLowLatency(0x1002, true, true, true, true, true) == LowLatencyKind.AmdAntiLag,
            "AMD GPU advertising both extensions prefers AmdAntiLag");
        check.Expect(PickLowLatency(0x1002, true, true, true, true, false) == LowLatencyKind.NvLowLatency2,
            "AMD GPU with antiLag feature false falls back to a valid layer-provided NvLowLatency2");

        // Unusual / integrated / software GPUs (Intel 0x8086, Apple 0x106B, Qualcomm 0x5143, lavapipe 0x10005).
        check.Expect(PickLowLatency(0x8086, false, false, false, false, false) == LowLatencyKind.None
                  && PickLowLatency(0x106B, false, false, false, false, false) == LowLatencyKind.None
                  && PickLowLatency(0x5143, false, false, false, false, false) == LowLatencyKind.None
                  && PickLowLatency(0x10005, false, false, false, false, false) == LowLatencyKind.None,
            "Intel, Apple, Qualcomm and software GPUs with neither extension stay on LowLatencyKind.None");
        check.Expect(PickLowLatency(0x8086, true, true, false, true, false) == LowLatencyKind.None,
            "Intel GPU with partial/unfeatured extensions refuses both paths");
        check.Expect(PickLowLatency(0x8086, false, false, false, true, true) == LowLatencyKind.AmdAntiLag,
            "Intel GPU with an explicit layer offering VK_AMD_anti_lag + antiLag feature activates cleanly");

        // Present ID strict monotonicity (VkPresentIdKHR) and submit ID non-decreasing monotonicity (VkLatencySubmissionPresentIdNV).
        check.Expect(NextPresentId(1, 0) == 1 && NextPresentId(5, 4) == 5 && NextPresentId(5, 5) == 6
                  && NextPresentId(3, 10) == 11 && NextPresentId(0, 0) == 1,
            "NextPresentId stays non-zero and strictly greater than the last presented ID");
        check.Expect(NextSubmitPresentId(1, 0) == 1 && NextSubmitPresentId(5, 5) == 5 && NextSubmitPresentId(6, 5) == 6
                  && NextSubmitPresentId(4, 5) == 5 && NextSubmitPresentId(0, 0) == 1,
            "NextSubmitPresentId stays non-zero and monotonically non-decreasing across submits");

        // NV hardware latency timing report accumulation: deduplication, mode-toggle filtering, in-flight skip, and zero-underflow clamp.
        ulong lastId = 0, renderSum = 0, queueSum = 0;
        int samples = 0;
        // Pre-toggle frame (presentId <= minPresentId=10) ignored.
        AccumulateNvTimingReport(10, 1000, 3000, 5000, 13000, 10, ref lastId, ref renderSum, ref queueSum, ref samples);
        check.Expect(samples == 0 && lastId == 0, "pre-toggle timing report at or below minPresentId is ignored");
        // Valid frame #11: render = 13000 - 1000 = 12000 us, queue = 5000 - 3000 = 2000 us.
        AccumulateNvTimingReport(11, 1000, 3000, 5000, 13000, 10, ref lastId, ref renderSum, ref queueSum, ref samples);
        // Duplicate frame #11 ignored.
        AccumulateNvTimingReport(11, 1000, 3000, 5000, 13000, 10, ref lastId, ref renderSum, ref queueSum, ref samples);
        // In-flight frame #12 (gpuEndUs == 0) ignored without advancing lastId.
        AccumulateNvTimingReport(12, 20000, 22000, 0, 0, 10, ref lastId, ref renderSum, ref queueSum, ref samples);
        check.Expect(samples == 1 && lastId == 11 && renderSum == 12000 && queueSum == 2000,
            "in-flight report is skipped without advancing lastId and duplicates are ignored");
        // Next poll: frame #12 completed with GPU starting before final submit marker closed (queue clamps to 0, no underflow).
        AccumulateNvTimingReport(12, 20000, 23000, 22500, 30000, 10, ref lastId, ref renderSum, ref queueSum, ref samples);
        check.Expect(samples == 2 && lastId == 12 && renderSum == 22000 && queueSum == 2000,
            "completed report picked up on subsequent poll with overlapping GPU start clamped to 0 queue wait");

        log.Info(check.Ok ? "VkBackend.LatencySelfCheck: passed" : "VkBackend.LatencySelfCheck: FAILED");
    }

    /// <summary>Post-init knob contract check: <c>alloy.lowlatency</c> is declared as a live User toggle defaulting on.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void LatencyKnobSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Knob<bool> k = CX.Alloy.Renderer.LowLatency;
        check.Expect(k.Default && k.Tier == Tier.User && k.Effect == Effect.Live,
            $"alloy.lowlatency defaults on as a live User toggle (got default={k.Default}, tier={k.Tier}, effect={k.Effect})");
        log.Info(check.Ok ? "VkBackend.LatencyKnobSelfCheck: passed" : "VkBackend.LatencyKnobSelfCheck: FAILED");
    }

    /// <summary>On-device headless check: toggling low-latency on/off and exercising frame-bracket calls without a
    /// swapchain causes zero faults and leaves the device healthy. Oracle: fault count before vs after.</summary>
    internal void LatencyDeviceCheck(Checker check, ExtenderLog log)
    {
        int faultsBefore = _faults;
        bool savedEnabled = _lat.Enabled;
        try
        {
            if (_lat.Kind == LowLatencyKind.NvLowLatency2)
                check.Expect(_lat.SleepSem.IsNotNull, "VK_NV_low_latency2 device holds a live sleep timeline semaphore");
            else
                check.Expect(_lat.SleepSem.IsNull, "non-NV low-latency device allocates no sleep timeline semaphore");

            BeginRenderSubmit(true);
            LowLatencySleep(true);
            BeginRenderSubmit(false);
            LowLatencySleep(false);
            BeginRenderSubmit(true);
            LowLatencySleep(true);
            TakeWaitMs(out _, out _, out double sleepMs);
            bool hasTimings = TakeLatencyTimingsMs(out int timingCount, out _, out _);
            check.Expect(_faults == faultsBefore && sleepMs >= 0.0 && !hasTimings && timingCount == 0,
                $"headless low-latency toggling caused no device faults (faults {_faults - faultsBefore}, status={LowLatencyStatus}, timings={_lat.CanTimings})");
            log.Info($"GpuGolden: low-latency, {LowLatencyStatus}, timings={_lat.CanTimings}");
        }
        finally
        {
            SyncLowLatency(savedEnabled);
        }
    }
}
