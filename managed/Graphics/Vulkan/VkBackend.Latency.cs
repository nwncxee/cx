using System;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>Driver low-latency frame-pacing extension chosen for a Vulkan device.</summary>
internal enum LowLatencyKind : byte
{
    /// <summary>Neither <c>VK_NV_low_latency2</c> nor <c>VK_AMD_anti_lag</c> is active on this device.</summary>
    None = 0,
    /// <summary><c>VK_NV_low_latency2</c> paired with <c>VK_KHR_present_id</c>.</summary>
    NvLowLatency2 = 1,
    /// <summary><c>VK_AMD_anti_lag</c> with <c>antiLag</c> enabled.</summary>
    AmdAntiLag = 2,
}

internal sealed unsafe partial class VkBackend
{
    private const uint VendorNvidia = 0x10DE, VendorAmd = 0x1002;
    private static ReadOnlySpan<byte> NvLowLatency2Ext => "VK_NV_low_latency2\0"u8;
    private static ReadOnlySpan<byte> PresentIdExt => "VK_KHR_present_id\0"u8;
    private static ReadOnlySpan<byte> AntiLagExt => "VK_AMD_anti_lag\0"u8;

    /// <summary>Device- and swapchain-scoped state for <c>VK_NV_low_latency2</c> and <c>VK_AMD_anti_lag</c>.</summary>
    private sealed class LatencyState
    {
        public LowLatencyKind Kind;
        /// <summary>Live enable requested by the knob (defaults on; synced on the render thread).</summary>
        public bool Enabled = true;
        /// <summary>The live swapchain was created with <c>VkSwapchainLatencyCreateInfoNV.latencyModeEnable = true</c>.</summary>
        public bool SwapchainArmed;
        /// <summary>Last mode sent to the driver: -1 none, 0 off, 1 on.</summary>
        public int AppliedMode = -1;
        /// <summary>Dedicated timeline semaphore signalled by <c>vkLatencySleepNV</c> and waited by the host.</summary>
        public VkSemaphore SleepSem;
        /// <summary>Strictly increasing timeline counter for <see cref="SleepSem"/>.</summary>
        public ulong SleepVal;
        /// <summary>Monotonic frame/present identifier (&gt;= 1) shared across sleep, markers, submits and present.</summary>
        public ulong FrameId = 1;
        /// <summary>Last non-zero present ID passed to <c>VkPresentIdKHR</c> on the live swapchain.</summary>
        public ulong LastPresentId;
        /// <summary>Last non-zero present ID passed to <c>VkLatencySubmissionPresentIdNV</c> on the graphics queue.</summary>
        public ulong LastSubmitPresentId;
        /// <summary>True once a present succeeded since the last sleep/input call, preventing back-to-back sleeps without a present.</summary>
        public bool PresentedSinceSleep;
        /// <summary>True after <c>VK_ANTI_LAG_STAGE_INPUT_AMD</c> ran for <see cref="FrameId"/> and awaits its matching present stage.</summary>
        public bool AmdInputSent;
        /// <summary>True between <c>SIMULATION_START</c> and <c>SIMULATION_END</c> for <see cref="FrameId"/>.</summary>
        public bool InSimulation;
        /// <summary>True between <c>RENDERSUBMIT_START</c> and <c>RENDERSUBMIT_END</c> for <see cref="FrameId"/>.</summary>
        public bool InRenderSubmit;
        /// <summary>True when <c>vkGetLatencyTimingsNV</c> resolved on this device.</summary>
        public bool CanTimings;
        /// <summary>Last completed <c>presentID</c> folded into the current timing period.</summary>
        public ulong LastTimingPresentId;
        /// <summary>Ignore timing reports at or below this <c>presentID</c> (set on live mode toggle to avoid mixing on/off samples).</summary>
        public ulong TimingMinPresentId;
        /// <summary>Accumulated NV driver-measured render latency (<c>gpuRenderEnd - simStart</c>) in microseconds.</summary>
        public ulong TimingRenderUs;
        /// <summary>Accumulated NV driver-measured render-queue wait (<c>gpuRenderStart - renderSubmitEnd</c>) in microseconds.</summary>
        public ulong TimingQueueUs;
        /// <summary>Completed frame reports accumulated since the last <see cref="TakeLatencyTimingsMs"/> call.</summary>
        public int TimingSamples;
        /// <summary>Present counter used to poll <c>vkGetLatencyTimingsNV</c> every 32 presents (ring holds 64).</summary>
        public int TimingPollTick;
        /// <summary>Reason low-latency stood down at runtime, or null while healthy.</summary>
        public string? StoodDownWhy;
    }

    private readonly LatencyState _lat = new();

    /// <summary>Active low-latency extension kind on this device.</summary>
    internal LowLatencyKind LowLatency => _lat.Kind;

    /// <summary>Human-readable summary of low-latency state for boot and status lines.</summary>
    internal string LowLatencyStatus => _lat.Kind switch
    {
        LowLatencyKind.NvLowLatency2 => _lat.Enabled ? "VK_NV_low_latency2 (on)" : "VK_NV_low_latency2 (off)",
        LowLatencyKind.AmdAntiLag => _lat.Enabled ? "VK_AMD_anti_lag (on)" : "VK_AMD_anti_lag (off)",
        _ => _lat.StoodDownWhy != null ? $"stood down ({_lat.StoodDownWhy})" : "unavailable",
    };

    /// <summary>Choose at most one low-latency extension from the device's vendor and verified extension/feature set.
    /// <c>VK_NV_low_latency2</c> requires <c>VK_KHR_present_id</c> with its <c>presentId</c> feature;
    /// <c>VK_AMD_anti_lag</c> requires its <c>antiLag</c> feature. Devices offering neither stay untouched.</summary>
    internal static LowLatencyKind PickLowLatency(uint vendorId, bool hasNvExt, bool hasPresentIdExt,
                                                  bool hasPresentIdFeature, bool hasAmdExt, bool hasAmdFeature)
    {
        bool nvOk = hasNvExt && hasPresentIdExt && hasPresentIdFeature;
        bool amdOk = hasAmdExt && hasAmdFeature;
        if (vendorId == VendorAmd) return amdOk ? LowLatencyKind.AmdAntiLag : nvOk ? LowLatencyKind.NvLowLatency2 : LowLatencyKind.None;
        if (vendorId == VendorNvidia) return nvOk ? LowLatencyKind.NvLowLatency2 : amdOk ? LowLatencyKind.AmdAntiLag : LowLatencyKind.None;
        return nvOk ? LowLatencyKind.NvLowLatency2 : amdOk ? LowLatencyKind.AmdAntiLag : LowLatencyKind.None;
    }

    /// <summary>Next strictly increasing non-zero <c>VkPresentIdKHR</c> value for the live swapchain.</summary>
    internal static ulong NextPresentId(ulong frameId, ulong lastPresentId)
        => frameId > lastPresentId ? frameId : lastPresentId + 1;

    /// <summary>Next monotonically non-decreasing non-zero <c>VkLatencySubmissionPresentIdNV</c> value for the graphics queue.</summary>
    internal static ulong NextSubmitPresentId(ulong frameId, ulong lastSubmitId)
        => frameId >= lastSubmitId && frameId > 0 ? frameId : Math.Max(lastSubmitId, 1ul);

    /// <summary>True when <c>VK_NV_low_latency2</c> is bound to the live swapchain (markers and hardware timing reports run in both on and off sleep modes for live A/B measurement).</summary>
    private bool NvSwapArmed => _lat.Kind == LowLatencyKind.NvLowLatency2 && _lat.SwapchainArmed && _swap.Chain.IsNotNull;

    /// <summary>True when <c>VK_NV_low_latency2</c> sleep pacing is actively armed on the live swapchain.</summary>
    private bool NvSleepActive => NvSwapArmed && _lat.Enabled && _lat.AppliedMode == 1;

    /// <summary>Fold one completed <c>VkLatencyTimingsFrameReportNV</c> into period accumulators without double-counting or mixing pre-toggle frames.</summary>
    internal static void AccumulateNvTimingReport(
        ulong presentId, ulong simStartUs, ulong renderSubmitEndUs, ulong gpuStartUs, ulong gpuEndUs,
        ulong minPresentId, ref ulong lastPresentId, ref ulong renderUsSum, ref ulong queueUsSum, ref int sampleCount)
    {
        if (presentId == 0 || presentId <= lastPresentId || presentId <= minPresentId) return;
        if (simStartUs == 0 || gpuEndUs <= simStartUs) return;
        ulong renderUs = gpuEndUs - simStartUs;
        ulong queueUs = renderSubmitEndUs > 0 && gpuStartUs > renderSubmitEndUs ? gpuStartUs - renderSubmitEndUs : 0;
        lastPresentId = presentId;
        renderUsSum += renderUs;
        queueUsSum += queueUs;
        sampleCount++;
    }

    private static bool HasProc(PFN_vkVoidFunction fn) => fn.Value != null;

    /// <summary>Verify device entry points and create the NV sleep timeline semaphore; stand down cleanly if any part is absent.</summary>
    private void InitLatency(LowLatencyKind kind)
    {
        if (kind == LowLatencyKind.None) return;
        if (kind == LowLatencyKind.NvLowLatency2)
        {
            if (!HasProc(_vkd.vkSetLatencySleepModeNV_ptr) || !HasProc(_vkd.vkLatencySleepNV_ptr) || !HasProc(_vkd.vkSetLatencyMarkerNV_ptr))
            {
                StandDownLatency("driver advertised VK_NV_low_latency2 without its device entry points");
                return;
            }
            VkResult r = TryMakeTimeline(out VkSemaphore sem);
            if (r != VkResult.Success)
            {
                StandDownLatency($"latency sleep timeline semaphore refused ({r})");
                return;
            }
            _lat.SleepSem = sem;
            _lat.CanTimings = HasProc(_vkd.vkGetLatencyTimingsNV_ptr);
            _lat.Kind = LowLatencyKind.NvLowLatency2;
            return;
        }
        if (kind == LowLatencyKind.AmdAntiLag)
        {
            if (!HasProc(_vkd.vkAntiLagUpdateAMD_ptr))
            {
                StandDownLatency("driver advertised VK_AMD_anti_lag without vkAntiLagUpdateAMD");
                return;
            }
            _lat.Kind = LowLatencyKind.AmdAntiLag;
        }
    }

    /// <summary>Permanently stand down low-latency pacing for this device without affecting rendering or presentation.</summary>
    private void StandDownLatency(string why)
    {
        _lat.Kind = LowLatencyKind.None;
        _lat.StoodDownWhy ??= why;
        _lat.SwapchainArmed = false;
        _lat.CanTimings = false;
        _lat.AppliedMode = -1;
        _lat.AmdInputSent = false;
        _lat.InSimulation = false;
        _lat.InRenderSubmit = false;
        _lat.PresentedSinceSleep = false;
        ResetTimingAccumulators();
        _log.Always($"VkBackend: low-latency stood down -- {why}; rendering continues normally");
    }

    /// <summary>Apply live knob changes on the render thread, re-arming or disabling driver pacing as needed.</summary>
    private void SyncLowLatency(bool enabled)
    {
        _lat.Enabled = enabled;
        if (_lat.Kind == LowLatencyKind.None) return;
        if (_lat.Kind == LowLatencyKind.NvLowLatency2)
        {
            if (_swap.Chain.IsNull) return;
            if (enabled && !_lat.SwapchainArmed)
            {
                // Swapchain was built while low-latency was off; remake it once with VkSwapchainLatencyCreateInfoNV.
                _swap.Stale = true;
                return;
            }
            int want = enabled ? 1 : 0;
            if (_lat.SwapchainArmed && _lat.AppliedMode != want)
                ApplyNvSleepMode(enabled);
            return;
        }
        if (_lat.Kind == LowLatencyKind.AmdAntiLag && !enabled && _lat.AppliedMode == 1)
            SendAmdOff();
    }

    /// <summary>Configure <c>VK_NV_low_latency2</c> sleep mode on the live swapchain.</summary>
    private void ApplyNvSleepMode(bool enabled)
    {
        var mode = new VkLatencySleepModeInfoNV
        {
            lowLatencyMode = enabled,
            lowLatencyBoost = false,
            minimumIntervalUs = 0,
        };
        VkResult r = _vkd.vkSetLatencySleepModeNV(_swap.Chain, &mode);
        if (r != VkResult.Success)
        {
            StandDownLatency($"vkSetLatencySleepModeNV returned {r}");
            return;
        }
        if (_lat.AppliedMode != -1 && _lat.AppliedMode != (enabled ? 1 : 0))
        {
            // Keep live A/B timing periods pure: ignore frames started under the previous mode.
            _lat.TimingMinPresentId = _lat.FrameId;
            ResetTimingAccumulators();
        }
        _lat.AppliedMode = enabled ? 1 : 0;
    }

    private void ResetTimingAccumulators()
    {
        _lat.TimingRenderUs = 0;
        _lat.TimingQueueUs = 0;
        _lat.TimingSamples = 0;
    }

    /// <summary>Drain completed driver latency reports from <c>vkGetLatencyTimingsNV</c> into the period accumulators.</summary>
    private void PollNvLatencyTimings()
    {
        if (!NvSwapArmed || !_lat.CanTimings) return;
        var q = new VkGetLatencyMarkerInfoNV { timingCount = 0, pTimings = null };
        _vkd.vkGetLatencyTimingsNV(_swap.Chain, &q);
        uint count = q.timingCount;
        if (count == 0) return;
        if (count > 64) count = 64;
        VkLatencyTimingsFrameReportNV* buf = stackalloc VkLatencyTimingsFrameReportNV[(int)count];
        for (int i = 0; i < (int)count; i++) buf[i] = new VkLatencyTimingsFrameReportNV();
        q.timingCount = count;
        q.pTimings = buf;
        _vkd.vkGetLatencyTimingsNV(_swap.Chain, &q);
        uint got = Math.Min(q.timingCount, count);
        for (int i = 0; i < (int)got; i++)
        {
            AccumulateNvTimingReport(
                buf[i].presentID, buf[i].simStartTimeUs, buf[i].renderSubmitEndTimeUs,
                buf[i].gpuRenderStartTimeUs, buf[i].gpuRenderEndTimeUs,
                _lat.TimingMinPresentId, ref _lat.LastTimingPresentId,
                ref _lat.TimingRenderUs, ref _lat.TimingQueueUs, ref _lat.TimingSamples);
        }
    }

    /// <summary>Take average driver-measured NV render latency (<c>simStart -> gpuRenderEnd</c>) and render-queue wait
    /// (<c>renderSubmitEnd -> gpuRenderStart</c>) in milliseconds since the last take. False when no completed reports exist.</summary>
    internal bool TakeLatencyTimingsMs(out int count, out double renderMs, out double queueMs)
    {
        if (OnOwnThread) PollNvLatencyTimings();
        count = _lat.TimingSamples;
        if (count <= 0)
        {
            renderMs = 0;
            queueMs = 0;
            return false;
        }
        double denom = count * 1000.0;
        renderMs = _lat.TimingRenderUs / denom;
        queueMs = _lat.TimingQueueUs / denom;
        ResetTimingAccumulators();
        return true;
    }

    /// <summary>Notify <c>VK_AMD_anti_lag</c> that pacing is turned off.</summary>
    private void SendAmdOff()
    {
        var data = new VkAntiLagDataAMD { mode = VkAntiLagModeAMD.OffAMD, maxFPS = 0, pPresentationInfo = null };
        _vkd.vkAntiLagUpdateAMD(&data);
        _lat.AppliedMode = 0;
        _lat.AmdInputSent = false;
    }

    private void MarkNv(VkLatencyMarkerNV marker, ulong presentId)
    {
        if (!NvSwapArmed) return;
        var info = new VkSetLatencyMarkerInfoNV { presentID = presentId, marker = marker };
        _vkd.vkSetLatencyMarkerNV(_swap.Chain, &info);
    }

    /// <summary>End the simulation window and open the render-submit bracket ahead of Alloy's frame recording.</summary>
    internal void BeginRenderSubmit(bool lowLatency)
    {
        if (!OnThread("BeginRenderSubmit")) return;
        SyncLowLatency(lowLatency);
        if (!NvSwapArmed) return;
        if (_lat.InSimulation)
        {
            MarkNv(VkLatencyMarkerNV.SimulationEnd, _lat.FrameId);
            _lat.InSimulation = false;
        }
        else if (!_lat.InRenderSubmit)
        {
            // Keep render-submit markers, submits and present on one strictly-increasing ID on the first frame
            // after swapchain creation or a live off -> on toggle (before LowLatencySleep has run for this frame).
            _lat.FrameId = NextPresentId(_lat.FrameId, _lat.LastPresentId);
        }
        if (!_lat.InRenderSubmit)
        {
            MarkNv(VkLatencyMarkerNV.RendersubmitStart, _lat.FrameId);
            _lat.InRenderSubmit = true;
        }
    }

    /// <summary>Close the NV render-submit bracket once the frame's final graphics submit has been queued.</summary>
    private void EndRenderSubmitMarker()
    {
        if (!NvSwapArmed || !_lat.InRenderSubmit) return;
        MarkNv(VkLatencyMarkerNV.RendersubmitEnd, _lat.FrameId);
        _lat.InRenderSubmit = false;
    }

    /// <summary>Return the monotonic <c>VkLatencySubmissionPresentIdNV</c> value to attach to a frame graphics submit.</summary>
    private bool TryGetNvSubmitPresentId(out ulong presentId)
    {
        if (!NvSwapArmed)
        {
            presentId = 0;
            return false;
        }
        ulong pid = NextSubmitPresentId(_lat.FrameId, _lat.LastSubmitPresentId);
        _lat.LastSubmitPresentId = pid;
        presentId = pid;
        return true;
    }

    /// <summary>Emit pre-present low-latency markers and return the <c>VkPresentIdKHR</c> value (0 when none applies).</summary>
    private ulong BeforeQueuePresent()
    {
        if (_lat.Kind == LowLatencyKind.AmdAntiLag && _lat.Enabled && _lat.AmdInputSent)
        {
            var info = new VkAntiLagPresentationInfoAMD { stage = VkAntiLagStageAMD.PresentAMD, frameIndex = _lat.FrameId };
            var data = new VkAntiLagDataAMD { mode = VkAntiLagModeAMD.OnAMD, maxFPS = 0, pPresentationInfo = &info };
            _vkd.vkAntiLagUpdateAMD(&data);
            _lat.AmdInputSent = false;
            return 0;
        }
        if (NvSwapArmed)
        {
            ulong pid = NextPresentId(_lat.FrameId, _lat.LastPresentId);
            _lat.FrameId = pid;
            MarkNv(VkLatencyMarkerNV.PresentStart, pid);
            return pid;
        }
        return 0;
    }

    /// <summary>Record post-present markers and arm the next post-present sleep once a present succeeds.</summary>
    private void AfterQueuePresent(ulong presentId, VkResult r)
    {
        bool presented = r == VkResult.Success || r == VkResult.SuboptimalKHR;
        if (presentId != 0)
        {
            if (presented) _lat.LastPresentId = presentId;
            if (NvSwapArmed) MarkNv(VkLatencyMarkerNV.PresentEnd, presentId);
        }
        if (presented)
        {
            _lat.PresentedSinceSleep = true;
            if (NvSwapArmed && _lat.CanTimings && (++_lat.TimingPollTick & 31) == 0)
                PollNvLatencyTimings();
        }
    }

    /// <summary>Pace the start of the next frame right before the engine loops back to input polling.</summary>
    internal void LowLatencySleep(bool lowLatency)
    {
        if (!OnThread("LowLatencySleep")) return;
        SyncLowLatency(lowLatency);
        if (_lat.Kind == LowLatencyKind.None) return;
        if (_swap.Chain.IsNull || _swap.Empty || _swap.Stale || !_lat.PresentedSinceSleep) return;

        if (_lat.Kind == LowLatencyKind.NvLowLatency2)
        {
            if (!_lat.SwapchainArmed) return;
            _lat.FrameId = NextPresentId(_lat.FrameId + 1, _lat.LastPresentId);
            _lat.PresentedSinceSleep = false;
            if (NvSleepActive)
            {
                ulong nextVal = _lat.SleepVal + 1;
                VkResult r = SleepLatencyNv(nextVal);
                if (r != VkResult.Success)
                {
                    if (r != VkResult.ErrorDeviceLost && _swap.Chain.IsNotNull)
                    {
                        var off = new VkLatencySleepModeInfoNV { lowLatencyMode = false, lowLatencyBoost = false, minimumIntervalUs = 0 };
                        _vkd.vkSetLatencySleepModeNV(_swap.Chain, &off);
                    }
                    StandDownLatency($"vkLatencySleepNV returned {r}");
                    return;
                }
            }
            MarkNv(VkLatencyMarkerNV.SimulationStart, _lat.FrameId);
            _lat.InSimulation = true;
            return;
        }

        if (!lowLatency) return;
        if (_lat.Kind == LowLatencyKind.AmdAntiLag)
        {
            _lat.FrameId++;
            _lat.PresentedSinceSleep = false;
            long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
            var info = new VkAntiLagPresentationInfoAMD { stage = VkAntiLagStageAMD.InputAMD, frameIndex = _lat.FrameId };
            var data = new VkAntiLagDataAMD { mode = VkAntiLagModeAMD.OnAMD, maxFPS = 0, pPresentationInfo = &info };
            _vkd.vkAntiLagUpdateAMD(&data);
            _sleepTicks += System.Diagnostics.Stopwatch.GetTimestamp() - t0;
            _lat.AppliedMode = 1;
            _lat.AmdInputSent = true;
        }
    }

    /// <summary>Clear per-swapchain latency state when a swapchain is torn down or replaced.</summary>
    private void ResetSwapchainLatency()
    {
        _lat.SwapchainArmed = false;
        _lat.LastPresentId = 0;
        _lat.AmdInputSent = false;
        _lat.InSimulation = false;
        _lat.InRenderSubmit = false;
        _lat.PresentedSinceSleep = false;
        _lat.LastTimingPresentId = 0;
        _lat.TimingMinPresentId = 0;
        _lat.TimingPollTick = 0;
        ResetTimingAccumulators();
        if (_lat.Kind == LowLatencyKind.NvLowLatency2) _lat.AppliedMode = -1;
    }

    /// <summary>Turn off active AMD Anti-Lag pacing and destroy the NV sleep timeline semaphore at device teardown.</summary>
    private void DisposeLatency()
    {
        if (_lat.Kind == LowLatencyKind.AmdAntiLag && _lat.AppliedMode == 1) SendAmdOff();
        if (_lat.SleepSem.IsNotNull)
        {
            _vkd.vkDestroySemaphore(_lat.SleepSem);
            _lat.SleepSem = default;
        }
    }
}
