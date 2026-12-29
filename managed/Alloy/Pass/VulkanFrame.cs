using System;
using System.Diagnostics;
using System.Globalization;
using System.Collections.Generic;
using System.Text;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The world frame on Vulkan: Vulkan culls, draws the colour bracket into its own scene
/// targets and encodes them into the screen, which the GUI then draws over and Vulkan presents.</summary>
internal static class VulkanFrame
{
    /// <summary>Zero-alloc CPU phase ticks collected inside <see cref="AlloyRenderer.VkRecordFrame"/> for the
    /// slow-frame breakdown.</summary>
    internal struct RecordPhaseTicks
    {
        public long Uploads, Shadow, Lightmap, Scene, Grass, Rest, Screen, Post, Probe;
        public long Reflections, Blend, Water, Add, Air, Particles, Weather, Mask;
    }

    private sealed class FrameState
    {
        public CommandList? Cmds;
        public bool Live;
        public int Frames;
        public long LastSlowLogTick;
        public RecordPhaseTicks Rec;
    }

    /// <summary>Frames between pipeline-cache writes: each is a no-op unless a pipeline was made since the last.</summary>
    private const int CacheSavePeriod = 3600;
    /// <summary>Wall-clock threshold (ms) for logging a per-phase breakdown of a single slow <see cref="Run"/> frame
    /// outside the loading hold, and minimum interval (ms) between breakdown lines so area edges cannot flood the log.</summary>
    private const double SlowFrameLogMs = 30.0;
    private const double SlowLogCooldownMs = 1000.0;

    private static readonly FrameState _s = new();

    /// <summary>The frame list's first arena: past the cull's source and sphere uploads in a typical area, so the
    /// growth line is the exception.</summary>
    private const int FrameArenaBytes = 4 << 20;

    /// <summary>Frames between two GPU-time lines.</summary>
    private const int GpuPeriod = 300;

    /// <summary>What the GUI draws over once the frame is sent: the world's camera and depth, and a screen the world
    /// covered. While the scene targets wait there is neither: no anchor is tested, and the GUI clears the screen. It clears
    /// it too on a frame whose resolve sat out.</summary>
    internal static unsafe void NoteWorld(Matrix4x4 vp, Matrix4x4 proj, int* viewport)
    {
        UiScene.NoteVk(&vp, &proj, viewport, AlloyRenderer.VkSceneDepth);
        if (!AlloyRenderer.VkSceneWaits && !PostChainVk.ResolveSat) PostChain.Painted();
    }

    /// <summary>Render this frame into the screen. A frame that cannot -- no backend, no screen, a refused
    /// submit -- fails Alloy loudly: the screen would otherwise hold a stale frame.</summary>
    internal static unsafe void Run(ExtenderLog? log, in Matrix4x4 vp, in Matrix4x4 vpClean, in Matrix4x4 view, in Matrix4x4 proj,
                                    int* viewport, int* display, float near, float far,
                                    bool lightingOn, bool perspective, int groups)
    {
        // a failed Alloy records nothing more: every submit after it would stage uploads no recording ever commits
        if (log == null || AlloyGate.Failed) return;
        if (AlloyDevice.Vulkan(log) is not VkBackend vk || !vk.HasScreen)
        {
            AlloyGate.Fail("the Vulkan frame has no backend or no screen (logged above)");
            return;
        }
        long tFrame0 = Stopwatch.GetTimestamp();
        ulong tracyFrame = RustHost.TracyZoneBegin("Alloy.Frame"u8);
        bool frameSent = false;
        try
        {
        CommandList cl = _s.Cmds ??= new CommandList("vulkan frame", FrameArenaBytes, log);
        cl.Reset();
        vk.BeginFrameRecording(cl);
        vk.TimeFrame = true;
        vk.TimeOps = (_s.Frames & 63) == 0;
        vk.UnderHold = LightmapBake.Held;
        // the workers build what is missing; only a frame that is seen, as one under a silent hold is, stands still, for what
        // nothing stands in for
        RustHost.cxrs_alloy_colour_waits(StageResources.Covered ? DrawWaits.None : DrawWaits.Bare);
        vk.ShaderViz = AlloyRenderer.VizAsked;
        cl.BeginLabel("cull"u8);
        if (!CullPassVk.Record(vk, cl, log, AlloyRenderer._dSrcVersion, AlloyRenderer._dSrcDirtyStart))
        {
            AlloyGate.Fail("the Vulkan cull did not record (logged above) -- Alloy has no visibility test");
            return;
        }
        cl.EndLabel();
        long tCull1 = Stopwatch.GetTimestamp();
        _s.Rec = default;
        if (!AlloyRenderer.VkRecordFrame(vk, cl, default, vp, vpClean, view, proj, viewport, display, near, far,
                                         lightingOn, perspective, groups, log, ref _s.Rec))
        {
            AlloyGate.Fail("the Vulkan colour bracket did not record (logged above)");
            return;
        }
        vk.WakeLinkerIfQueued();   // what the frame's draws left to the workers
        long tSubmit0 = Stopwatch.GetTimestamp();
        bool submitted = FrameTap.Armed ? vk.Submit(cl) : vk.HoldForPresent(cl);
        frameSent = submitted;
        vk.EndFrameRecording(submitted);
        long tSubmit1 = Stopwatch.GetTimestamp();
        vk.TimeOps = false;
        if (!submitted)
        {
            AlloyGate.Fail("the Vulkan frame's submit was refused (logged above)");
            return;
        }
        vk.FrameTimed();
        NoteWorld(vp, proj, viewport);
        AlloyRenderer.VkFrameTap(vk);
        if (++_s.Frames % CacheSavePeriod == 0) vk.SavePipelineCache();
        if (_s.Frames % GpuPeriod == 0 && vk.TakeGpuMs(out int n) is var ms && n > 0)
        {
            vk.TakeWaitMs(out double gpu, out double acquire, out double sleep);
            double translate = vk.TakeTranslateMs(out int sets, out int made, out int retired, out int draws, out int lists, out int barriers);
            string sleepNote = sleep > 0
                ? string.Create(CultureInfo.InvariantCulture, $", and {sleep / GpuPeriod:F2} ms/frame in low-latency sleep")
                : "";
            string latencyNote = vk.TakeLatencyTimingsMs(out int latN, out double latRenderMs, out double latQueueMs)
                ? string.Create(CultureInfo.InvariantCulture, $"; NV render latency {latRenderMs:F2} ms (queue {latQueueMs:F2} ms, n={latN}, {vk.LowLatencyStatus})")
                : "";
            log.Always(string.Create(CultureInfo.InvariantCulture, $"VulkanFrame: [vkgpu] {ms:F2} ms GPU per frame over {n} frames on the graphics queue (bake, cull, prepass, "
                     + $"hi-Z, AO, decals, G-buffer, opaque, cutout, sky, the deferred dispatches, blended; not the async froxel build "
                     + $"and fog); the CPU waited "
                     + $"{gpu / GpuPeriod:F2} ms/frame on the GPU timeline, {acquire / GpuPeriod:F2} ms/frame on the swapchain acquire{sleepNote}, "
                     + $"and spent {translate / GpuPeriod:F2} ms/frame translating {(float)draws / GpuPeriod:F0} draws and "
                     + $"{(float)sets / GpuPeriod:F0} bind sets ({(float)made / GpuPeriod:F1} written, the rest reused; {retired} pool(s) "
                     + $"retired this period) over {(float)lists / GpuPeriod:F1} lists into vkCmd calls, "
                     + $"{(float)barriers / GpuPeriod:F0} of them barriers; upload staging holds {vk.Staging.Blocks} block(s), "
                     + $"{vk.Staging.Bytes >> 20} MiB{latencyNote}"));
            log.Always($"VulkanFrame: [vkgpu] translation by op, ms/frame: {TopOps(vk, n)}; {Updates(vk, n)}");
            if (TopPasses(vk, n) is { } passes)
                log.Always($"VulkanFrame: [vkpass] GPU ms/frame (n={n}): {passes}");
        }
        if (_s.Frames % GpuPeriod == 0) log.Always($"VulkanFrame: {vk.PipelinePeriod()}");
        long tEnd = Stopwatch.GetTimestamp();
        if (tracyFrame != 0)
            RustHost.TracyPlot("Alloy CPU ms\0"u8, (tEnd - tFrame0) * (1000.0 / Stopwatch.Frequency));
        if (!vk.UnderHold)
        {
            double toMs = 1000.0 / Stopwatch.Frequency;
            double totalMs = (tEnd - tFrame0) * toMs;
            if (totalMs >= SlowFrameLogMs && (_s.LastSlowLogTick == 0 || (tEnd - _s.LastSlowLogTick) * toMs >= SlowLogCooldownMs))
            {
                _s.LastSlowLogTick = tEnd;
                ref readonly RecordPhaseTicks r = ref _s.Rec;
                VkBackend.SubmitPhaseTicks h = vk.LastSubmitTicks;
                string restCpu = r.Rest * toMs >= 5.0
                    ? string.Create(CultureInfo.InvariantCulture,
                        $" [restcpu] reflections={r.Reflections * toMs:F2} blend={r.Blend * toMs:F2} water={r.Water * toMs:F2} "
                        + $"add={r.Add * toMs:F2} air={r.Air * toMs:F2} particles={r.Particles * toMs:F2} "
                        + $"weather={r.Weather * toMs:F2} mask={r.Mask * toMs:F2}")
                    : "";
                log.Always(string.Create(CultureInfo.InvariantCulture,
                    $"VulkanFrame: [slow] {totalMs:F1} ms = cull {(tCull1 - tFrame0) * toMs:F1} "
                    + $"up {r.Uploads * toMs:F1} shd {r.Shadow * toMs:F1} lm {r.Lightmap * toMs:F1} "
                    + $"scene {r.Scene * toMs:F1} grass {r.Grass * toMs:F1} rest {r.Rest * toMs:F1} "
                    + $"scr {r.Screen * toMs:F1} post {r.Post * toMs:F1} probe {r.Probe * toMs:F1} "
                    + $"hold {(tSubmit1 - tSubmit0) * toMs:F1} (prev {h.SubmitHeld * toMs:F1} slot {h.Slot * toMs:F1} "
                    + $"opt {h.SwapOpt * toMs:F1} flush {h.Flush * toMs:F1} beg {h.BeginOther * toMs:F1} "
                    + $"body {h.Body * toMs:F1} trim {h.Trim * toMs:F1} fin {h.Finish * toMs:F1}) "
                    + $"tail {(tEnd - tSubmit1) * toMs:F1}{restCpu}"));
            }
        }
        if (!_s.Live)
        {
            _s.Live = true;
            log.Always("VulkanFrame: LIVE -- Vulkan bakes the shadow maps, culls, draws the prepass with its vis-ID "
                     + "target, the AO estimate, the decal layer, the G-buffer, the sky and the opaque, cutout and blended "
                     + "batches, and shades the deferred point lights; Vulkan presents the screen itself");
        }
        }
        finally
        {
            RustHost.cxrs_alloy_colour_waits(DrawWaits.All);
            // a frame that returned before its submit: the hold must not outlive the recording
            if (!frameSent) vk.EndFrameRecording(false);
            RustHost.TracyZoneEnd(tracyFrame);
        }
    }

    /// <summary>Ops shown on the by-op line, the costliest first; the rest are summed after them.</summary>
    private const int TopOpCount = 6;
    /// <summary>Top-level GPU pass labels shown on the <c>[vkpass]</c> line before summing the rest.</summary>
    private const int TopPassCount = 12;
    /// <summary>Buffer labels shown on the buffer-update half of that line.</summary>
    private const int TopUploadCount = 4;

    private static string? TopPasses(VkBackend vk, int frames)
        => FormatTopPasses(vk.TakePassMs(), frames);

    internal static string? FormatTopPasses(IReadOnlyList<VkBackend.PassCost> passes, int frames)
    {
        if (passes.Count == 0 || frames <= 0) return null;
        var sb = new StringBuilder();
        double rest = 0;
        for (int k = 0; k < passes.Count; k++)
        {
            // Split shadow targets and deferred lighting sub-passes are always shown so small
            // breakdowns (e.g. def debt, def film) are never hidden inside "other".
            string label = passes[k].Label;
            bool alwaysShow = (label.StartsWith("shadow ", StringComparison.Ordinal) && label != "shadow bake")
                || label.StartsWith("def ", StringComparison.Ordinal);
            if (k >= TopPassCount && !alwaysShow) { rest += passes[k].Ms; continue; }
            if (sb.Length > 0) sb.Append(", ");
            sb.Append(CultureInfo.InvariantCulture, $"{label} {passes[k].Ms / frames:F2}");
        }
        if (rest > 0) sb.Append(CultureInfo.InvariantCulture, $", other {rest / frames:F2}");
        return sb.ToString();
    }

    /// <summary>Off-device check that <c>[vkpass]</c> keeps deferred sub-pass labels visible even beyond
    /// <see cref="TopPassCount"/> while folding unrelated small passes into <c>other</c>.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void TopPassesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VulkanFrame.TopPassesSelfCheck");
        var passes = new List<VkBackend.PassCost>
        {
            new("G-buffer", 200),
            new("def walk", 180),
            new("water", 150),
            new("def shadow", 120),
            new("post", 100),
            new("prepass", 90),
            new("blended", 80),
            new("AO", 70),
            new("grass", 60),
            new("reflections", 50),
            new("sky", 40),
            new("air", 30),
            new("def debt", 20),
            new("def film", 10),
            new("beams", 5),
            new("halos", 5),
        };
        string? line = FormatTopPasses(passes, 100);
        check.Expect(line != null
                     && line.Contains("def walk 1.80", StringComparison.Ordinal)
                     && line.Contains("def shadow 1.20", StringComparison.Ordinal)
                     && line.Contains("def debt 0.20", StringComparison.Ordinal)
                     && line.Contains("def film 0.10", StringComparison.Ordinal)
                     && line.Contains("other 0.10", StringComparison.Ordinal)
                     && !line.Contains("beams", StringComparison.Ordinal)
                     && !line.Contains("halos", StringComparison.Ordinal),
            $"deferred sub-passes stay visible past TopPassCount while unrelated small passes fold into other (got: {line})");
        log.Info(check.Ok ? "VulkanFrame.TopPassesSelfCheck: passed" : "VulkanFrame.TopPassesSelfCheck: FAILED");
    }

    /// <summary>The ops that cost the most translation time over the last <paramref name="frames"/>, each with its
    /// commands per frame, and the worst frame's translation.</summary>
    private static string TopOps(VkBackend vk, int frames)
    {
        Span<VkBackend.OpCost> ops = stackalloc VkBackend.OpCost[VkBackend.OpCount];
        vk.TakeOps(ops, out int sampled, out double peak);
        int div = sampled > 0 ? sampled : frames;
        ops.Sort(static (x, y) => y.Ms.CompareTo(x.Ms));
        var sb = new StringBuilder();
        double rest = 0;
        for (int k = 0; k < ops.Length; k++)
        {
            if (k >= TopOpCount) { rest += ops[k].Ms; continue; }
            if (ops[k].N == 0) continue;
            sb.Append($"{ops[k].Op} {ops[k].Ms / div:F3} ({(float)ops[k].N / div:F0}), ");
        }
        return sb.Append($"the rest {rest / div:F3}; the worst frame {peak:F2} ms").ToString();
    }

    /// <summary>Buffer-update bytes per frame over the last <paramref name="frames"/>, inline and staged, the worst
    /// frame's, and the labels that wrote the most. Image uploads go another way and are not in it.</summary>
    private static string Updates(VkBackend vk, int frames)
    {
        List<VkBackend.UploadTop> top = vk.TakeUploads(out long inl, out long staged, out long peak);
        var sb = new StringBuilder($"buffer updates {inl / 1024.0 / frames:F0} KB/frame inline and {staged / 1024.0 / frames:F0} KB "
                                 + $"staged (with the CPU multi-draws), the worst frame {peak / 1024.0:F0} KB, most:");
        for (int k = 0; k < top.Count && k < TopUploadCount; k++)
            sb.Append($"{(k > 0 ? "," : "")} {top[k].Label} {top[k].Bytes / 1024.0 / frames:F0} KB ({(float)top[k].Calls / frames:F1})");
        return sb.ToString();
    }
}
