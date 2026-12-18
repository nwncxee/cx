using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>The device's worker threads. Rust owns no threads: it queues the work and exposes a worker entry point
/// for each kind, and these threads call them -- the pipeline linker, the pipeline cache writer, the compute warm-up
/// and the FSR context build. Every worker entry point refuses with <see cref="VkStatus.Closing"/> once the device is
/// closed, so <see cref="Dispose"/> closes first and joins these after.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>The most warm-compute workers, whatever the core count.</summary>
    private const int MaxWarmWorkers = 8;

    private sealed class WorkerState
    {
        /// <summary><c>cx-pipelines</c>, started on the first queued link.</summary>
        public Thread? Linker;
        public readonly AutoResetEvent Wake = new(false);
        public volatile bool Stop;
        /// <summary><c>cx-pipecache</c> while it writes a snapshot.</summary>
        public Thread? CacheWriter;
        /// <summary><c>cx-fsr</c> while it builds a requested context.</summary>
        public Thread? Fsr;
        /// <summary>Compute SPIR-V handed over off the device's thread, begun on it at the next merge.</summary>
        public List<byte[]>? WarmPending;
        public readonly object WarmLock = new();
    }

    private readonly WorkerState _work = new();

    /// <summary>A link is queued: start <c>cx-pipelines</c> on the first and wake it.</summary>
    private void WakeLinker()
    {
        WorkerState w = _work;
        if (w.Stop) return;
        if (w.Linker == null)
        {
            w.Linker = new Thread(LinkWorker) { IsBackground = true, Name = "cx-pipelines" };
            w.Linker.Start();
        }
        w.Wake.Set();
    }

    /// <summary>Wake <c>cx-pipelines</c> when Rust holds a queued link. Every call that can queue one ends with this:
    /// a pipeline linked from libraries queues its optimised link, and a changed diagnostic view queues one per
    /// rebuilt pipeline. Allocates nothing once the thread runs.</summary>
    internal void WakeLinkerIfQueued()
    {
        if (cxrs_vk_pipe_jobs_pending(_dev) != 0) WakeLinker();
    }

    /// <summary>Run queued links until none is left, then sleep until the next wake; out at close.</summary>
    private void LinkWorker()
    {
        Affinity.ClearThis();   // created by the (possibly pinned) main thread; the links must not share its core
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
            w.Wake.WaitOne();
        }
    }

    /// <summary>Every worker joined. The device is already closed, so a running entry point returns and no new one
    /// starts.</summary>
    private void StopWorkers()
    {
        WorkerState w = _work;
        w.Stop = true;
        w.Wake.Set();
        w.Linker?.Join();
        w.Linker = null;
        w.CacheWriter?.Join();
        w.CacheWriter = null;
        w.Fsr?.Join();
        w.Fsr = null;
    }

    /// <summary>True when the on-disk pipeline cache seeded this device's: the warm-ups have nothing to make.</summary>
    internal bool PipelineCacheSeeded => cxrs_vk_pipe_cache_seeded(_dev) != 0;

    /// <summary>Write the pipeline cache back when a pipeline was made since the last write; cheap otherwise. Called on
    /// a cadence by the frame and at teardown. The snapshot is taken here; the write runs on <c>cx-pipecache</c>, or on
    /// this thread when <paramref name="wait"/> -- teardown, where no later cadence comes.</summary>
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

    /// <summary>Make the compute pipelines of <paramref name="spirvs"/> ahead of their first use, across the cores.
    /// On the device's thread with <paramref name="mergeNow"/> it builds them and merges them now; from another thread
    /// (<paramref name="mergeNow"/> false) it hands them over, and <see cref="MergeWarmComputeCaches"/> builds them.
    /// No-op when the pipeline cache was seeded.</summary>
    internal void WarmComputePipelines(IReadOnlyList<byte[]> spirvs, bool mergeNow = true)
    {
        if (spirvs.Count == 0 || PipelineCacheSeeded) return;
        if (!OnOwnThread)
        {
            if (mergeNow) { Fault("WarmComputePipelines merging off the device's thread"); return; }
            lock (_work.WarmLock) (_work.WarmPending ??= new List<byte[]>(spirvs.Count)).AddRange(spirvs);
            return;
        }
        BuildWarmCompute(spirvs);
        if (mergeNow) cxrs_vk_pipe_warm_compute_merge(_dev);
    }

    /// <summary>Build what <see cref="WarmComputePipelines"/> was handed off the device's thread, and merge every
    /// built warm-up into the device's pipeline cache.</summary>
    internal void MergeWarmComputeCaches()
    {
        if (!OnThread("MergeWarmComputeCaches")) return;
        List<byte[]>? pending;
        lock (_work.WarmLock)
        {
            pending = _work.WarmPending;
            _work.WarmPending = null;
        }
        if (pending != null) BuildWarmCompute(pending);
        cxrs_vk_pipe_warm_compute_merge(_dev);
    }

    /// <summary>Hand <paramref name="spirvs"/> to Rust (it copies them) and build them on <c>cx-vkcomp-N</c> workers,
    /// each running the batch's entry point until the batch is used up; joined before return.</summary>
    private void BuildWarmCompute(IReadOnlyList<byte[]> spirvs)
    {
        int n = spirvs.Count;
        var pins = new GCHandle[n];
        var blobs = new SpirvBlobFfi[n];
        byte s;
        try
        {
            for (int i = 0; i < n; i++)
            {
                pins[i] = GCHandle.Alloc(spirvs[i], GCHandleType.Pinned);
                blobs[i] = new SpirvBlobFfi { Ptr = pins[i].AddrOfPinnedObject(), Len = (nuint)spirvs[i].Length };
            }
            fixed (SpirvBlobFfi* b = blobs) s = cxrs_vk_pipe_warm_compute_begin(_dev, b, (nuint)n);
        }
        finally
        {
            for (int i = 0; i < n; i++)
                if (pins[i].IsAllocated) pins[i].Free();
        }
        if (!Ok(s)) return;
        int workers = Math.Clamp(Math.Min(n, Environment.ProcessorCount), 1, MaxWarmWorkers);
        var threads = new Thread[workers];
        for (int i = 0; i < workers; i++)
        {
            threads[i] = new Thread(() =>
            {
                Affinity.ClearThis();
                // each call builds the next blob under Rust's jobs lock; 0 once none is left
                while (cxrs_vk_pipe_warm_compute_run(_dev) != 0) { }
            })
            { IsBackground = true, Name = $"cx-vkcomp-{i}" };
            threads[i].Start();
        }
        foreach (Thread t in threads) t.Join();
    }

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
