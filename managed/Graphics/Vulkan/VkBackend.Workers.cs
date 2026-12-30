using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>The device's worker threads. The device in Rust owns no threads: it queues the work and exposes a worker entry point
/// for each kind, and these threads call them -- the pipeline builders, the pipeline cache writer and the FSR context
/// build. Every worker entry point refuses with <see cref="VkStatus.Closing"/> once the device is
/// closed, so <see cref="Dispose"/> closes first and joins these after.</summary>
internal sealed unsafe partial class VkBackend
{
    private sealed class WorkerState
    {
        /// <summary><c>cx-pipelines</c>, each started with the first build the ones before it are too few for.</summary>
        public readonly Linker?[] Linkers = new Linker?[Math.Clamp(Environment.ProcessorCount / 3, 1, 4)];
        public volatile bool Stop;
        /// <summary><c>cx-pipecache</c> while it writes a snapshot.</summary>
        public Thread? CacheWriter;
        /// <summary><c>cx-fsr</c> while it builds a requested context.</summary>
        public Thread? Fsr;
    }

    /// <summary>One of <c>cx-pipelines</c>. A wake-up of its own: a shared one would wake whichever sleeps, once.</summary>
    private sealed class Linker
    {
        public Thread? Thread;
        public readonly AutoResetEvent Wake = new(false);
    }

    private readonly WorkerState _work = new();

    /// <summary>A build is queued: wake as many of <c>cx-pipelines</c> as there are builds queued or running, which leaves an
    /// idle one for each queued. Allocates nothing once they run.</summary>
    private void WakeLinker() => WakeLinkers(Math.Max(1, cxrs_vk_pipe_jobs_pending(_dev)));

    /// <summary>Wake <c>cx-pipelines</c> when Rust holds a queued build. Every call that can queue one ends with this:
    /// a pipeline linked from libraries queues its optimised link, a changed diagnostic view queues one per
    /// rebuilt pipeline, and a native stage's set queues all its passes.</summary>
    internal void WakeLinkerIfQueued()
    {
        uint pending = cxrs_vk_pipe_jobs_pending(_dev);
        if (pending != 0) WakeLinkers(pending);
    }

    private void WakeLinkers(uint builds)
    {
        WorkerState w = _work;
        if (w.Stop) return;
        for (int i = 0; i < w.Linkers.Length && i < builds; i++)
        {
            Linker? l = w.Linkers[i];
            if (l == null)
            {
                Linker made = w.Linkers[i] = l = new Linker();
                made.Thread = new Thread(() => LinkWorker(made)) { IsBackground = true, Name = "cx-pipelines" };
                made.Thread.Start();
            }
            l.Wake.Set();
        }
    }

    /// <summary>Run queued builds until none is left, then sleep until the next wake; out at close.</summary>
    private void LinkWorker(Linker self)
    {
        Affinity.ClearThis();   // created by the (possibly pinned) main thread; the builds must not share its core
        WorkerState w = _work;
        while (!w.Stop)
        {
            byte ran = 1;
            while (!w.Stop && ran != 0)
            {
                ran = 0;
                VkStatus s = (VkStatus)cxrs_vk_pipe_job_run(_dev, &ran);
                if (s == VkStatus.Closing || s == VkStatus.Lost) return;
                if (s != VkStatus.Ok) ran = 0;
            }
            self.Wake.WaitOne();
        }
    }

    /// <summary>Every worker joined. The device is already closed, so a running entry point returns and no new one
    /// starts.</summary>
    private void StopWorkers()
    {
        WorkerState w = _work;
        w.Stop = true;
        foreach (Linker? l in w.Linkers) l?.Wake.Set();
        foreach (Linker? l in w.Linkers) l?.Thread!.Join();
        Array.Clear(w.Linkers);
        w.CacheWriter?.Join();
        w.CacheWriter = null;
        w.Fsr?.Join();
        w.Fsr = null;
    }

    /// <summary>Write the pipeline cache back when a pipeline was made since the last write; cheap otherwise. Called on
    /// a cadence by the frame and at teardown. The snapshot is taken here; the workers' caches are merged in and the file
    /// written on <c>cx-pipecache</c>, or on this thread when <paramref name="wait"/> -- teardown, where no later cadence
    /// comes.</summary>
    internal void SavePipelineCache(bool wait = false)
    {
        WorkerState w = _work;
        if (w.CacheWriter is { IsAlive: true } busy)
        {
            if (!wait) return;   // one write at a time; the next cadence takes what this one missed
            busy.Join();
        }
        w.CacheWriter = null;
        if (!OnThread("SavePipelineCache") || cxrs_vk_pipe_cache_save_begin(_dev) == 0) return;
        if (wait)
        {
            cxrs_vk_pipe_cache_save_run(_dev);
            return;
        }
        w.CacheWriter = new Thread(() =>
        {
            // the worker inherits the frame thread's affinity, which may be pinned: cleared HERE, on the worker
            Affinity.ClearThis();
            cxrs_vk_pipe_cache_save_run(_dev);
        })
        { IsBackground = true, Name = "cx-pipecache", Priority = ThreadPriority.BelowNormal };
        w.CacheWriter.Start();
    }

    /// <summary>Write <paramref name="blob"/> to <paramref name="path"/>, or log that the next session rebuilds its
    /// pipelines. False when it was not written.</summary>
    internal static bool WriteCacheFile(ReadOnlySpan<byte> blob, string path, ExtenderLog log)
    {
        if (CacheFile.Write(path, blob)) return true;
        log.Always($"VkBackend: the pipeline cache was NOT saved to {path}; the next session rebuilds its pipelines");
        return false;
    }

    /// <summary>The pipeline cache saved at <paramref name="path"/>, or empty when there is none to read.</summary>
    internal static byte[] PipelineSeed(string path) => CacheFile.Read(path) ?? [];

    /// <summary>FSR's jitter sequence length for a <paramref name="renderW"/>-wide frame on a
    /// <paramref name="displayW"/> display, as its library counts it. Touches no device.</summary>
    internal static int FsrPhaseCount(int renderW, int displayW) => cxrs_vk_fx_fsr_phase_count(renderW, displayW);

    /// <summary>Build the FSR context for these sizes on <c>cx-fsr</c> once the window's size is known, so its
    /// compute pipelines overlap module loading instead of stalling the first world frame.</summary>
    internal void PrewarmFsr(int maxW, int maxH, int displayW, int displayH)
    {
        WorkerState w = _work;
        if (!OnThread("PrewarmFsr") || w.Fsr != null || w.Stop) return;
        if ((VkStatus)cxrs_vk_fx_fsr_prewarm_begin(_dev, maxW, maxH, displayW, displayH) != VkStatus.Ok) return;
        w.Fsr = new Thread(() =>
        {
            Affinity.ClearThis();
            cxrs_vk_fx_fsr_prewarm_run(_dev);
        })
        { IsBackground = true, Name = "cx-fsr" };
        w.Fsr.Start();
    }

    /// <summary>Is FSR ready on this device for frames up to <paramref name="maxW"/> x <paramref name="maxH"/> upscaled
    /// to <paramref name="displayW"/> x <paramref name="displayH"/>? Null when it is; otherwise why not, or
    /// <see cref="Settling"/> while a new size has not held. A prewarm still building is waited for first.</summary>
    internal string? FsrReady(int maxW, int maxH, int displayW, int displayH)
    {
        if (!OnThread("FsrReady")) return LastFault;
        WorkerState w = _work;
        if (w.Fsr != null)
        {
            w.Fsr.Join();
            w.Fsr = null;
        }
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_fx_fsr_ready(_dev, maxW, maxH, displayW, displayH, why, WhyCap, &len) != 0 ? null : Refused(why, len);
    }

    /// <summary>Is FidelityFX DoF ready on this device for <paramref name="w"/> x <paramref name="h"/> frames? Null when
    /// it is; otherwise why not, or <see cref="Settling"/> while a new size has not held.</summary>
    internal string? DofReady(int w, int h)
    {
        if (!OnThread("DofReady")) return LastFault;
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_fx_dof_ready(_dev, w, h, why, WhyCap, &len) != 0 ? null : Refused(why, len);
    }

    /// <summary>Is frame generation ready on this device for worlds up to <paramref name="maxW"/> x <paramref name="maxH"/>
    /// shown at <paramref name="displayW"/> x <paramref name="displayH"/>? Null when it is, and this frame then draws into the
    /// spare screen; otherwise why not, <see cref="Settling"/> while a new size has not held, or <see cref="ScreenTaken"/>.</summary>
    internal string? FrameGenReady(int maxW, int maxH, int displayW, int displayH)
    {
        if (!OnThread("FrameGenReady")) return LastFault;
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_fx_frame_gen_ready(_dev, maxW, maxH, displayW, displayH, why, WhyCap, &len) != 0 ? null : Refused(why, len);
    }

    /// <summary>Generated frames queued for the window so far.</summary>
    internal ulong GeneratedFrames => cxrs_vk_fx_frame_gen_shown(_dev);

    /// <summary>Frames generated so far from the depth and motion FSR dilated; the others took a pass of their own.</summary>
    internal ulong SharedFrames => cxrs_vk_fx_frame_gen_shared(_dev);

    /// <summary>The frame a present would generate of the one last submitted, with no window to show it on, for the goldens.
    /// Null when none was prepared or the device refused (logged). The next present ends the frame.</summary>
    internal ImageId GenerateUnseen() => OnThread("GenerateUnseen") ? new ImageId(cxrs_vk_chk_generate(_dev)) : default;

    /// <summary>Why a device reporting these features cannot run FidelityFX DoF, or null. AMD's blur asks the
    /// subgroup's lanes to vote and to agree on a maximum, and its depth is read through a filtering sampler.</summary>
    internal static string? DofRefusalOf(bool waves, bool linearDepth)
    {
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_fx_dof_refusal_of(B(waves), B(linearDepth), why, WhyCap, &len) != 0 ? Refused(why, len) : null;
    }

    /// <summary>The refusal text Rust wrote, or a stand-in when it wrote none: a not-ready answer is never null.</summary>
    private static string Refused(byte* why, nuint len)
        => len == 0 ? "the device gave no reason" : Utf8(why, Math.Min(len, (nuint)WhyCap));
}
