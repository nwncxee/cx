using System;
using CX.Framework;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>Off-device self-check for <c>VK_NV_low_latency2</c> / <c>VK_AMD_anti_lag</c> extension selection,
    /// unusual-GPU isolation, monotonic present/submit IDs, and NV timing accumulation, asked of the Rust rules
    /// (<c>cxrs_p16_vk_*</c>) the device runs.
    /// Oracle: hand-written PCI vendor IDs and feature matrices for NVIDIA, AMD, Intel, Apple, Qualcomm, and software GPUs.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LatencySelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // NVIDIA (0x10DE): requires VK_NV_low_latency2 + VK_KHR_present_id + presentId feature.
        check.Expect(Pick(0x10DE, true, true, true, false, false) == LowLatencyKind.NvLowLatency2,
            "NVIDIA GPU with VK_NV_low_latency2 + VK_KHR_present_id + presentId selects NvLowLatency2");
        check.Expect(Pick(0x10DE, true, false, false, false, false) == LowLatencyKind.None,
            "NVIDIA GPU missing VK_KHR_present_id refuses NvLowLatency2");
        check.Expect(Pick(0x10DE, true, true, false, false, false) == LowLatencyKind.None,
            "NVIDIA GPU with presentId feature false refuses NvLowLatency2");

        // AMD (0x1002): requires VK_AMD_anti_lag + antiLag feature.
        check.Expect(Pick(0x1002, false, false, false, true, true) == LowLatencyKind.AmdAntiLag,
            "AMD GPU with VK_AMD_anti_lag + antiLag feature selects AmdAntiLag");
        check.Expect(Pick(0x1002, false, false, false, true, false) == LowLatencyKind.None,
            "AMD GPU with antiLag feature false refuses AmdAntiLag");

        // Dual-extension hosts (e.g. Vulkan layers): pick native vendor extension first.
        check.Expect(Pick(0x10DE, true, true, true, true, true) == LowLatencyKind.NvLowLatency2,
            "NVIDIA GPU advertising both extensions prefers NvLowLatency2");
        check.Expect(Pick(0x1002, true, true, true, true, true) == LowLatencyKind.AmdAntiLag,
            "AMD GPU advertising both extensions prefers AmdAntiLag");
        check.Expect(Pick(0x1002, true, true, true, true, false) == LowLatencyKind.NvLowLatency2,
            "AMD GPU with antiLag feature false falls back to a valid layer-provided NvLowLatency2");

        // Unusual / integrated / software GPUs (Intel 0x8086, Apple 0x106B, Qualcomm 0x5143, lavapipe 0x10005).
        check.Expect(Pick(0x8086, false, false, false, false, false) == LowLatencyKind.None
                  && Pick(0x106B, false, false, false, false, false) == LowLatencyKind.None
                  && Pick(0x5143, false, false, false, false, false) == LowLatencyKind.None
                  && Pick(0x10005, false, false, false, false, false) == LowLatencyKind.None,
            "Intel, Apple, Qualcomm and software GPUs with neither extension stay on LowLatencyKind.None");
        check.Expect(Pick(0x8086, true, true, false, true, false) == LowLatencyKind.None,
            "Intel GPU with partial/unfeatured extensions refuses both paths");
        check.Expect(Pick(0x8086, false, false, false, true, true) == LowLatencyKind.AmdAntiLag,
            "Intel GPU with an explicit layer offering VK_AMD_anti_lag + antiLag feature activates cleanly");

        // Present ID strict monotonicity (VkPresentIdKHR) and submit ID non-decreasing monotonicity (VkLatencySubmissionPresentIdNV).
        check.Expect(RustHost.P16VkNextPresentId(1, 0) == 1 && RustHost.P16VkNextPresentId(5, 4) == 5 && RustHost.P16VkNextPresentId(5, 5) == 6
                  && RustHost.P16VkNextPresentId(3, 10) == 11 && RustHost.P16VkNextPresentId(0, 0) == 1,
            "NextPresentId stays non-zero and strictly greater than the last presented ID");
        check.Expect(RustHost.P16VkNextSubmitPresentId(1, 0) == 1 && RustHost.P16VkNextSubmitPresentId(5, 5) == 5 && RustHost.P16VkNextSubmitPresentId(6, 5) == 6
                  && RustHost.P16VkNextSubmitPresentId(4, 5) == 5 && RustHost.P16VkNextSubmitPresentId(0, 0) == 1,
            "NextSubmitPresentId stays non-zero and monotonically non-decreasing across submits");

        // NV hardware latency timing report accumulation: deduplication, mode-toggle filtering, in-flight skip, and zero-underflow clamp.
        var acc = default(RustP16VkNvTimingAccum);
        // Pre-toggle frame (presentId <= minPresentId=10) ignored.
        RustHost.P16VkAccumulateNvTiming(10, 1000, 3000, 5000, 13000, 10, ref acc);
        check.Expect(acc.SampleCount == 0 && acc.LastPresentId == 0, "pre-toggle timing report at or below minPresentId is ignored");
        // Valid frame #11: render = 13000 - 1000 = 12000 us, queue = 5000 - 3000 = 2000 us.
        RustHost.P16VkAccumulateNvTiming(11, 1000, 3000, 5000, 13000, 10, ref acc);
        // Duplicate frame #11 ignored.
        RustHost.P16VkAccumulateNvTiming(11, 1000, 3000, 5000, 13000, 10, ref acc);
        // In-flight frame #12 (gpuEndUs == 0) ignored without advancing lastId.
        RustHost.P16VkAccumulateNvTiming(12, 20000, 22000, 0, 0, 10, ref acc);
        check.Expect(acc.SampleCount == 1 && acc.LastPresentId == 11 && acc.RenderUsSum == 12000 && acc.QueueUsSum == 2000,
            "in-flight report is skipped without advancing lastId and duplicates are ignored");
        // Next poll: frame #12 completed with GPU starting before final submit marker closed (queue clamps to 0, no underflow).
        RustHost.P16VkAccumulateNvTiming(12, 20000, 23000, 22500, 30000, 10, ref acc);
        check.Expect(acc.SampleCount == 2 && acc.LastPresentId == 12 && acc.RenderUsSum == 22000 && acc.QueueUsSum == 2000,
            "completed report picked up on subsequent poll with overlapping GPU start clamped to 0 queue wait");

        log.Info(check.Ok ? "VkBackend.LatencySelfCheck: passed" : "VkBackend.LatencySelfCheck: FAILED");
    }

    /// <summary>The extension the device would pick for a GPU of <paramref name="vendor"/> offering what is named.</summary>
    private static LowLatencyKind Pick(uint vendor, bool nv, bool presentIdExt, bool presentIdFeature, bool amd, bool amdFeature)
        => (LowLatencyKind)RustHost.P16VkPickLowLatency(vendor, nv, presentIdExt, presentIdFeature, amd, amdFeature);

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

    /// <summary>What <c>cxrs_vk_lat_has_sleep_sem</c> answers: the sleep timeline semaphore exists, or does not
    /// (below zero: the device would not say).</summary>
    private const int SleepSemHeld = 1, SleepSemNone = 0;

    /// <summary>The status line's ending while the device's low-latency extension is switched off.</summary>
    private const string StatusOff = "(off)";

    /// <summary>On-device headless check: the sleep timeline semaphore exists exactly on a <c>VK_NV_low_latency2</c>
    /// device, and toggling low-latency on/off and exercising frame-bracket calls without a swapchain causes zero
    /// faults and leaves the device healthy, switched as it was found. Oracles: the device's own semaphore handle
    /// (<c>cxrs_vk_lat_has_sleep_sem</c>) against its extension, and the fault count before vs after.</summary>
    internal void LatencyDeviceCheck(Checker check, ExtenderLog log)
    {
        int faultsBefore = Faults;
        // the status line is the one place the device says whether it is switched on; a device with no extension
        // has no switch to put back
        bool savedEnabled = !LowLatencyStatus.EndsWith(StatusOff, StringComparison.Ordinal);
        try
        {
            int sem = OnThread("LatencyDeviceCheck") ? cxrs_vk_lat_has_sleep_sem(_dev) : -1;
            if (LowLatency == LowLatencyKind.NvLowLatency2)
                check.Expect(sem == SleepSemHeld, $"VK_NV_low_latency2 device holds a live sleep timeline semaphore (answered {sem})");
            else
                check.Expect(sem == SleepSemNone, $"non-NV low-latency device allocates no sleep timeline semaphore (answered {sem})");

            BeginRenderSubmit(true);
            LowLatencySleep(true);
            BeginRenderSubmit(false);
            LowLatencySleep(false);
            BeginRenderSubmit(true);
            LowLatencySleep(true);
            TakeWaitMs(out _, out _, out double sleepMs);
            bool hasTimings = TakeLatencyTimingsMs(out int timingCount, out _, out _);
            check.Expect(Faults == faultsBefore && sleepMs >= 0.0 && !hasTimings && timingCount == 0,
                $"headless low-latency toggling caused no device faults (faults {Faults - faultsBefore}, status={LowLatencyStatus})");
            log.Info($"GpuGolden: low-latency, {LowLatencyStatus}");
        }
        finally
        {
            // the bracket call is what carries the switch to the device
            BeginRenderSubmit(savedEnabled);
        }
    }
}
