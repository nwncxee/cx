using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Background SPIR-V compiler and loose-block layout cache for content shader pairs: moves shaderc compilation and
/// SPIR-V reflection off the main/render thread onto a dedicated <c>cx-shaders</c> worker so main-thread
/// <c>VkContent</c> only creates shader modules and pipelines from cached bytes.
/// </summary>
internal static class VkContentCompile
{
    /// <summary>Compiled CPU output for one content program variant and epoch: SPIR-V modules, reflected loose-block
    /// layout, opaque bindings, and stage attachment ids.</summary>
    internal sealed class CompiledContent
    {
        public required int Feat { get; init; }
        public required ContentVariant Variant { get; init; }
        public required int Epoch { get; init; }
        public required string Label { get; init; }
        public required int NativeVs { get; init; }
        public required int NativeFs { get; init; }
        public byte[]? VsSpirv { get; init; }
        public byte[]? FsSpirv { get; init; }
        public VkProgramText? Text { get; init; }
        public LooseBlock.Member[] Members { get; init; } = [];
        public int BlockBytes { get; init; }
        public Dictionary<string, int> Names { get; init; } = new();
        public VkOpaque[] Opaques { get; init; } = [];
        public bool Refl { get; init; }
        public bool React { get; init; }
        public bool ReadsEngine { get; init; }
        public bool ReadsPass { get; init; }
        public bool TexBound { get; init; }
        public string? Error { get; init; }
        public bool StageUnitFailed { get; init; }
        public bool Ok => VsSpirv != null && FsSpirv != null && Error == null;
    }

    private sealed class WorkItem(int feat, int variant, int epoch, int nativeVs, int nativeFs, int gen,
                                  string label, string splicedVs, string splicedFs)
    {
        public readonly int Feat = feat, Variant = variant, Epoch = epoch, NativeVs = nativeVs, NativeFs = nativeFs, Gen = gen;
        public readonly string Label = label;
        public readonly string SplicedVs = splicedVs, SplicedFs = splicedFs;
        public bool Done;
    }

    private sealed class CompileState
    {
        public readonly ConcurrentDictionary<(int Feat, int Variant), CompiledContent> Cache = new();
        public readonly ConcurrentDictionary<(int Feat, int Variant), WorkItem> Pending = new();
        /// <summary>Priority queue for <see cref="ContentVariant.Deferred"/> pairs (and water-class forward
        /// refraction pairs) so primary shaders compile ahead of depth/caster twin backlogs.</summary>
        public readonly ConcurrentQueue<WorkItem> HighQueue = new();
        public readonly ConcurrentQueue<WorkItem> Queue = new();
        public readonly AutoResetEvent Wake = new(false);
        public readonly object WorkerLock = new();
        public Thread? Worker;
        public int Generation;
    }

    private static readonly CompileState _s = new();

    /// <summary>Kick off background SPIR-V compilation for <paramref name="feat"/> / <paramref name="variant"/>
    /// without blocking the caller.</summary>
    internal static void Prequeue(int feat, ContentVariant variant, ExtenderLog? log = null)
        => TryGetOrQueue(feat, (int)variant, sync: false, out _, log);

    /// <summary>True when <paramref name="feat"/> / <paramref name="variant"/> has settled in the compile cache for
    /// its current epoch (succeeded or refused), without queueing new work.</summary>
    internal static bool IsSettled(int feat, ContentVariant variant)
    {
        CompileState s = _s;
        int epoch = ContentPrograms.Epoch(feat);
        return s.Cache.TryGetValue((feat, (int)variant), out CompiledContent? cached) && cached.Epoch == epoch;
    }

    /// <summary>Look up compiled CPU artifacts for content pair <paramref name="feat"/> / <paramref name="variant"/>, or
    /// queue background compilation on <c>cx-shaders</c>. Returns true once settled (<paramref name="ready"/> non-null on
    /// build/refusal, or null when GL does not carry that variant); returns false when async compilation is in flight.</summary>
    internal static bool TryGetOrQueue(int feat, int variant, bool sync, out CompiledContent? ready, ExtenderLog? log = null)
    {
        CompileState s = _s;
        var cv = (ContentVariant)variant;
        int epoch = ContentPrograms.Epoch(feat);
        var key = (feat, variant);
        if (s.Cache.TryGetValue(key, out CompiledContent? cached) && cached.Epoch == epoch)
        {
            ready = cached.Text == null ? null : cached;
            return true;
        }
        if (s.Pending.TryGetValue(key, out WorkItem? inFlight) && inFlight.Epoch == epoch)
        {
            if (!sync)
            {
                ready = null;
                return false;
            }
            lock (inFlight)
            {
                while (!inFlight.Done && Volatile.Read(ref s.Generation) == inFlight.Gen)
                    Monitor.Wait(inFlight);
            }
            if (s.Cache.TryGetValue(key, out cached) && cached.Epoch == ContentPrograms.Epoch(feat))
            {
                ready = cached.Text == null ? null : cached;
                return true;
            }
            epoch = ContentPrograms.Epoch(feat);
        }

        log ??= KnobGroup.Log;
        string label = $"content {feat} {cv}";
        (int na, int nb) = ContentPrograms.NativeStages(feat);
        int gen = Volatile.Read(ref s.Generation);

        if (sync)
        {
            if (VkPrograms.ContentText(feat, cv, na, nb, log) is not { } t)
            {
                s.Cache[key] = new CompiledContent { Feat = feat, Variant = cv, Epoch = epoch, Label = label, NativeVs = na, NativeFs = nb };
                ready = null;
                return true;
            }
            if (t.Error != null)
            {
                var err = new CompiledContent
                {
                    Feat = feat, Variant = cv, Epoch = epoch, Label = label, NativeVs = na, NativeFs = nb,
                    Text = t, Error = $"AlloyRenderer: the Vulkan {label} program did not translate -- {t.Error}",
                };
                s.Cache[key] = err;
                ready = err;
                return true;
            }
            CompiledContent compiled = CompileSync(feat, cv, epoch, na, nb, label, t);
            if (Volatile.Read(ref s.Generation) == gen) s.Cache[key] = compiled;
            ready = compiled;
            return true;
        }

        if (ContentPrograms.SplicedTexts(feat, cv) is not { } spliced)
        {
            s.Cache[key] = new CompiledContent { Feat = feat, Variant = cv, Epoch = epoch, Label = label, NativeVs = na, NativeFs = nb };
            ready = null;
            return true;
        }

        var item = new WorkItem(feat, variant, epoch, na, nb, gen, label, spliced.Vs, spliced.Fs);
        ConcurrentQueue<WorkItem> targetQueue = cv is ContentVariant.Deferred or ContentVariant.DeferredNoSun or ContentVariant.Forward or ContentVariant.Decal ? s.HighQueue : s.Queue;
        if (s.Pending.TryAdd(key, item))
        {
            targetQueue.Enqueue(item);
            EnsureWorker(s);
            s.Wake.Set();
        }
        else if (s.Pending.TryGetValue(key, out WorkItem? existing) && existing.Epoch != epoch)
        {
            s.Pending[key] = item;
            targetQueue.Enqueue(item);
            EnsureWorker(s);
            s.Wake.Set();
        }
        ready = null;
        return false;
    }

    /// <summary>Discard cached content compilation results and wake any sync waiters (e.g. on context loss or module unload).</summary>
    internal static void Clear()
    {
        CompileState s = _s;
        Interlocked.Increment(ref s.Generation);
        while (s.HighQueue.TryDequeue(out WorkItem? dropped))
        {
            s.Pending.TryRemove(KeyValuePair.Create((dropped.Feat, dropped.Variant), dropped));
            lock (dropped) { dropped.Done = true; Monitor.PulseAll(dropped); }
        }
        while (s.Queue.TryDequeue(out WorkItem? dropped))
        {
            s.Pending.TryRemove(KeyValuePair.Create((dropped.Feat, dropped.Variant), dropped));
            lock (dropped) { dropped.Done = true; Monitor.PulseAll(dropped); }
        }
        foreach (WorkItem w in s.Pending.Values)
            lock (w) { w.Done = true; Monitor.PulseAll(w); }
        s.Pending.Clear();
        s.Cache.Clear();
    }

    private static void EnsureWorker(CompileState s)
    {
        if (Volatile.Read(ref s.Worker) != null) return;
        lock (s.WorkerLock)
        {
            if (s.Worker != null) return;
            var t = new Thread(WorkerLoop) { IsBackground = true, Name = "cx-shaders", Priority = ThreadPriority.BelowNormal };
            s.Worker = t;
            t.Start();
        }
    }

    private static void WorkerLoop()
    {
        Affinity.ClearThis();
        CompileState s = _s;
        for (;;)
        {
            while (s.HighQueue.TryDequeue(out WorkItem? item) || s.Queue.TryDequeue(out item))
            {
                try
                {
                    if (Volatile.Read(ref s.Generation) == item.Gen && ContentPrograms.Epoch(item.Feat) == item.Epoch)
                    {
                        CompiledContent compiled = CompileBackground(item);
                        if (Volatile.Read(ref s.Generation) == item.Gen && ContentPrograms.Epoch(item.Feat) == item.Epoch)
                            s.Cache[(item.Feat, item.Variant)] = compiled;
                    }
                }
                finally
                {
                    s.Pending.TryRemove(KeyValuePair.Create((item.Feat, item.Variant), item));
                    lock (item) { item.Done = true; Monitor.PulseAll(item); }
                }
            }
            s.Wake.WaitOne();
        }
    }

    private static CompiledContent CompileSync(int feat, ContentVariant cv, int epoch, int na, int nb, string label, VkProgramText t)
    {
        byte[]? vs = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderStage.Vertex, out string ve);
        byte[]? fs = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderStage.Fragment, out string fe);
        return FinalizeCompiled(feat, cv, epoch, na, nb, label, t, vs, fs, ve, fe);
    }

    private static CompiledContent CompileBackground(WorkItem w)
    {
        var cv = (ContentVariant)w.Variant;
        VkProgramText t = VkPrograms.ContentTranslateSpliced(w.SplicedVs, w.SplicedFs, cv, w.NativeVs, w.NativeFs, out bool unitFailed);
        if (t.Error != null)
        {
            return new CompiledContent
            {
                Feat = w.Feat, Variant = cv, Epoch = w.Epoch, Label = w.Label, NativeVs = w.NativeVs, NativeFs = w.NativeFs,
                Text = t, StageUnitFailed = unitFailed,
                Error = $"AlloyRenderer: the Vulkan {w.Label} program did not translate -- {t.Error}",
            };
        }
        byte[]? vs = CompileStageOffThread(VkBackend.Translate(t.Vs), $"vk {w.Label} vs", ShaderStage.Vertex, out string ve);
        byte[]? fs = CompileStageOffThread(VkBackend.Translate(t.Fs), $"vk {w.Label} fs", ShaderStage.Fragment, out string fe);
        return FinalizeCompiled(w.Feat, cv, w.Epoch, w.NativeVs, w.NativeFs, w.Label, t, vs, fs, ve, fe);
    }

    /// <summary>Matches <see cref="VulkanToolchain.Compile"/> without invoking UI <c>CompileNotice</c> off the render thread.</summary>
    private static byte[]? CompileStageOffThread(string source, string name, ShaderStage kind, out string error)
        => VulkanToolchain.CompileOffThread(source, name, kind, out error);

    private static CompiledContent FinalizeCompiled(int feat, ContentVariant cv, int epoch, int na, int nb, string label,
                                                    VkProgramText t, byte[]? vs, byte[]? fs, string ve, string fe)
    {
        if (vs == null || fs == null)
        {
            return new CompiledContent
            {
                Feat = feat, Variant = cv, Epoch = epoch, Label = label, NativeVs = na, NativeFs = nb,
                Text = t, Error = $"AlloyRenderer: the Vulkan {label} program did not compile -- {(vs == null ? ve : fe)}",
            };
        }
        VkOpaque[] opaques = t.Opaques.ToArray();
        LooseBlock.Member[] members = [];
        int blockBytes = 0;
        if (LooseBlock.Layout(t, vs, fs) is { } l) { members = l.Members; blockBytes = l.Bytes; }
        Dictionary<string, int> names = LooseBlock.Index(members);
        return new CompiledContent
        {
            Feat = feat, Variant = cv, Epoch = epoch, Label = label, NativeVs = na, NativeFs = nb,
            VsSpirv = vs, FsSpirv = fs, Text = t,
            Members = members, BlockBytes = blockBytes, Names = names, Opaques = opaques,
            Refl = cv is ContentVariant.Deferred or ContentVariant.DeferredNoSun && t.Fs.Contains("oReflN", StringComparison.Ordinal),
            React = t.Fs.Contains("fragReact", StringComparison.Ordinal),
            ReadsEngine = Array.Exists(opaques, o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Engine),
            ReadsPass = Array.Exists(opaques, o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Pass),
            TexBound = Array.Exists(opaques, o => o.Set == 0 && o.Name == "uTex"),
        };
    }
}
