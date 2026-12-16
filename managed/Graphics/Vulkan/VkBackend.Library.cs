using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Threading;
using CX.Framework;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// Graphics pipeline libraries: each pipeline's four parts are built once per stage, vertex input and target set and
/// linked on the frame unoptimised, which costs a millisecond or two; a worker thread then links the same libraries
/// optimised, and the result takes over at the head of the next graphics submit, which is where the backend already
/// learns what finished. A device without the extension builds whole pipelines on the frame.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>One worker compile job: either four libraries to link optimised or snapshotted whole-pipeline stages.</summary>
    private sealed class LinkJob(PipeObj obj, PipelineDesc desc, bool dyn, VkPipeline[]? libs, VkShader[]? wholeStages,
                                 VertexLayoutDesc wholeLayout, string what, int gen)
    {
        public readonly PipeObj Obj = obj;
        /// <summary>The specialization generation the job was built at; a result from an older one is dropped.</summary>
        public readonly int Gen = gen;
        public readonly PipelineDesc Desc = desc;
        public readonly bool Dyn = dyn;
        public readonly VkPipeline[]? Libs = libs;
        public readonly VkShader[]? WholeStages = wholeStages;
        public readonly VertexLayoutDesc WholeLayout = wholeLayout;
        public readonly string What = what;
        public VkPipeline Result;
        public string? Error;
    }

    /// <summary>The libraries by part key, the keys each stage's libraries sit under, the libraries a destroyed stage
    /// left until no link can still read them, the worker's dedicated pipeline cache, and its two queues.</summary>
    private sealed class LibraryState
    {
        public readonly Dictionary<string, VkPipeline> Libs = new();
        public readonly Dictionary<uint, List<string>> ByShader = new();
        public readonly List<VkPipeline> Grave = new();
        public readonly List<VkShaderModule> ShaderGrave = new();
        public readonly ConcurrentQueue<LinkJob> Jobs = new(), Done = new();
        public readonly AutoResetEvent Wake = new(false);
        /// <summary>Dedicated pipeline cache written exclusively by <c>LinkWorker</c>, merged into <c>_pipeCache</c>
        /// on the main thread when the worker is idle (<see cref="InFlight"/> == 0) and on dispose.</summary>
        public VkPipelineCache WorkerCache;
        public bool WorkerCacheDirty;
        /// <summary>Jobs queued and not yet swapped in, counted on the frame thread.</summary>
        public int InFlight;
        public Thread? Worker;
        public volatile bool Stop;
    }

    private readonly LibraryState _lib = new();

    /// <summary>The device offers graphics pipeline libraries with fast linking; and whether the backend uses them, which
    /// a refused library turns off for the session.</summary>
    private readonly bool _canLibraries;
    private bool _librariesOn = true;

    /// <summary>First-use pipelines are linked from libraries, the optimised one built on the worker.</summary>
    internal bool Libraries { get => _canLibraries && _librariesOn; set => _librariesOn = value; }

    /// <summary>The open line's words for the pipeline path the device took.</summary>
    internal static string PipelinePathLine(bool libraries)
        => libraries ? "first-use pipelines are linked from libraries" : "pipelines are built whole";

    /// <summary><paramref name="d"/>'s pipeline linked unoptimised from its four libraries, each built at its first ask.</summary>
    private VkPipeline Linked(in PipelineDesc d, bool dyn, string what)
    {
        VkPipeline* libs = stackalloc VkPipeline[4];
        if (!LibrariesOf(d, dyn, what, libs)) return default;
        return Build(d, dyn, Part.None, libs, 4, what, out _);
    }

    /// <summary>The four libraries <paramref name="d"/> links from, into <paramref name="libs"/>; false (logged) when one
    /// was refused.</summary>
    private bool LibrariesOf(in PipelineDesc d, bool dyn, string what, VkPipeline* libs)
    {
        (string vi, string pr, string fs, string fo) = PartKeys(d, dyn);
        libs[0] = Library(d, dyn, Part.VertexInput, vi, what, default);
        libs[1] = Library(d, dyn, Part.PreRaster, pr, what, d.Vs, d.Gs);
        libs[2] = Library(d, dyn, Part.Fragment, fs, what, d.Fs);
        libs[3] = Library(d, dyn, Part.Output, fo, what, default);
        return libs[0].IsNotNull && libs[1].IsNotNull && libs[2].IsNotNull && libs[3].IsNotNull;
    }

    /// <summary>The <paramref name="part"/> library under <paramref name="key"/>, built at its first ask and filed
    /// under the stages it holds, which take it with them when they go.</summary>
    private VkPipeline Library(in PipelineDesc d, bool dyn, Part part, string key, string what, ShaderId a, ShaderId b = default)
    {
        LibraryState l = _lib;
        if (l.Libs.TryGetValue(key, out VkPipeline lib)) return lib;
        lib = Build(d, dyn, part, null, 0, $"{what} ({part} library)", out _);
        if (lib.IsNull) return lib;
        l.Libs[key] = lib;
        foreach (ShaderId s in (ReadOnlySpan<ShaderId>)[a, b])
        {
            if (s.IsNull) continue;
            if (!l.ByShader.TryGetValue(s.Value, out List<string>? keys)) l.ByShader[s.Value] = keys = new List<string>();
            keys.Add(key);
        }
        return lib;
    }

    /// <summary>Create and seed the worker's dedicated pipeline cache on the main thread before starting the worker.</summary>
    private void EnsureWorkerCache()
    {
        LibraryState l = _lib;
        if (l.WorkerCache.IsNotNull) return;
        var ci = new VkPipelineCacheCreateInfo();
        VkPipelineCache cache;
        if (_vkd.vkCreatePipelineCache(&ci, null, &cache) != VkResult.Success) return;
        if (_pipeCache.IsNotNull && l.InFlight == 0 && !PipeCacheSaveInFlight)
        {
            VkPipelineCache main = _pipeCache;
            _vkd.vkMergePipelineCaches(cache, 1, &main);
        }
        l.WorkerCache = cache;
    }

    /// <summary>Hand the worker <paramref name="obj"/>'s optimised link, starting the worker at the first.</summary>
    private void QueueOptimised(PipeObj obj, in PipelineDesc d, bool dyn, string what)
    {
        LibraryState l = _lib;
        VkPipeline* libs = stackalloc VkPipeline[4];
        if (!LibrariesOf(d, dyn, what, libs)) return;
        EnsureWorkerCache();
        l.Jobs.Enqueue(new LinkJob(obj, d, dyn, [libs[0], libs[1], libs[2], libs[3]], null, default, what, _specGen));
        l.InFlight++;
        if (l.Worker == null)
        {
            l.Worker = new Thread(LinkWorker) { IsBackground = true, Name = "cx-pipelines" };
            l.Worker.Start();
        }
        l.Wake.Set();
    }

    /// <summary>Snapshot <paramref name="d"/>'s stages and vertex layout on the main thread and queue a whole-pipeline
    /// compile on <c>LinkWorker</c>.</summary>
    private bool QueueWhole(PipeObj obj, in PipelineDesc d, bool dyn, string what)
    {
        LibraryState l = _lib;
        var list = new List<VkShader>(4);
        if (!d.Ts.IsNull) list.Add(ShaderOf(d.Ts));
        list.Add(ShaderOf(d.Ms.IsNull ? d.Vs : d.Ms));
        if (!d.Gs.IsNull) list.Add(ShaderOf(d.Gs));
        list.Add(ShaderOf(d.Fs));
        VertexLayoutDesc layout = default;
        if (!d.Layout.IsNull) _layouts.TryGet(d.Layout.Value, out layout);
        EnsureWorkerCache();
        l.Jobs.Enqueue(new LinkJob(obj, d, dyn, null, list.ToArray(), layout, what, _specGen));
        l.InFlight++;
        if (l.Worker == null)
        {
            l.Worker = new Thread(LinkWorker) { IsBackground = true, Name = "cx-pipelines" };
            l.Worker.Start();
        }
        l.Wake.Set();
        return true;
    }

    /// <summary>The worker: every queued job's optimised link or whole compile into its dedicated cache, until the backend goes.</summary>
    private void LinkWorker()
    {
        Affinity.ClearThis();   // created by the (possibly pinned) main thread; the links must not share its core
        LibraryState l = _lib;
        while (!l.Stop)
        {
            VkPipelineCache cache = l.WorkerCache;
            while (!l.Stop && l.Jobs.TryDequeue(out LinkJob? job))
            {
                if (job.Libs != null)
                {
                    fixed (VkPipeline* libs = job.Libs)
                        job.Result = Build(job.Desc, job.Dyn, Part.Whole, libs, job.Libs.Length, job.What, out job.Error, cache, onWorker: true);
                }
                else if (job.WholeStages != null)
                {
                    job.Result = Build(job.Desc, job.Dyn, Part.Whole, null, 0, job.What, out job.Error, cache, onWorker: true, job.WholeStages, in job.WholeLayout);
                }
                l.Done.Enqueue(job);
            }
            l.Wake.WaitOne();
        }
    }

    /// <summary>Every optimised or whole pipeline the worker finished takes over, merging the worker's pipeline cache
    /// back into the main cache once no worker job remains in flight. At the head of every graphics submit.</summary>
    internal void SwapOptimised()
    {
        if (!OnThread("SwapOptimised")) return;
        LibraryState l = _lib;
        while (l.Done.TryDequeue(out LinkJob? job))
        {
            l.InFlight--;
            PipeObj o = job.Obj;
            if (job.Result.IsNull)
            {
                if (o.Handle.IsNull)
                {
                    o.Failed = true;
                    if (job.Error != null) Fault(job.Error);
                }
                else
                {
                    _log.Always($"VkBackend: REFUSED {job.Error ?? job.What} -- the linked pipeline stays");
                }
                continue;
            }
            VkPipeline old = o.Handle, fresh = job.Result;
            // a link made before the view turned over carries the specialization of the pipeline Respecialize replaced
            if (o.Dead || job.Gen != _specGen || o.Optimised)
            {
                if (old.IsNull && !o.Optimised && o.Key != null)
                {
                    if (_shared.TryGetValue(o.Key, out PipeObj? cur) && ReferenceEquals(cur, o)) _shared.Remove(o.Key);
                    o.Dead = true;
                }
                Later(() => _vkd.vkDestroyPipeline(fresh));
                continue;
            }
            o.Handle = fresh;
            o.Optimised = true;
            if (l.WorkerCache.IsNotNull) l.WorkerCacheDirty = true;
            _pipeCacheDirty = true;
            Name(VkObjectType.Pipeline, fresh.Handle, old.IsNotNull ? job.What + " (optimised)" : job.What);
            if (old.IsNotNull) Later(() => _vkd.vkDestroyPipeline(old));
        }
        if (l.InFlight == 0 && l.WorkerCacheDirty && l.WorkerCache.IsNotNull && _pipeCache.IsNotNull && !PipeCacheSaveInFlight)
        {
            l.WorkerCacheDirty = false;
            VkPipelineCache wc = l.WorkerCache;
            _vkd.vkMergePipelineCaches(_pipeCache, 1, &wc);
            _pipeCacheDirty = true;
        }
        if (l.InFlight == 0 && l.Grave.Count > 0)
        {
            VkPipeline[] dead = l.Grave.ToArray();
            l.Grave.Clear();
            Later(() => { foreach (VkPipeline p in dead) _vkd.vkDestroyPipeline(p); });
        }
        if (l.InFlight == 0 && l.ShaderGrave.Count > 0)
        {
            foreach (VkShaderModule m in l.ShaderGrave) _vkd.vkDestroyShaderModule(m);
            l.ShaderGrave.Clear();
        }
    }

    /// <summary>Retire a shader module safely: when <c>LinkWorker</c> has jobs in flight, defer destruction until
    /// <see cref="LibraryState.InFlight"/> drains to zero and cancel any pending whole-pipeline entry naming it.</summary>
    private void RetireShaderModule(ShaderId s, VkShaderModule module)
    {
        LibraryState l = _lib;
        if (l.InFlight > 0)
        {
            List<string>? deadKeys = null;
            foreach (KeyValuePair<string, PipeObj> kv in _shared)
            {
                PipeObj o = kv.Value;
                if (o.Handle.IsNotNull) continue;
                if (o.Desc.Vs == s || o.Desc.Fs == s || o.Desc.Gs == s || o.Desc.Ts == s || o.Desc.Ms == s)
                {
                    o.Dead = true;
                    (deadKeys ??= new List<string>()).Add(kv.Key);
                }
            }
            if (deadKeys != null)
                foreach (string k in deadKeys) _shared.Remove(k);
            l.ShaderGrave.Add(module);
            return;
        }
        _vkd.vkDestroyShaderModule(module);
    }

    /// <summary>The worker's optimised pipeline is the one <paramref name="p"/> draws with.</summary>
    internal bool Optimised(PipelineId p) => _pipelines.TryGet(p.Value, out VkPipe v) && v.Obj.Optimised;

    /// <summary>The libraries holding stage <paramref name="s"/>, to the grave: a link in flight may still read them.</summary>
    private void DropLibraries(ShaderId s)
    {
        LibraryState l = _lib;
        if (!l.ByShader.Remove(s.Value, out List<string>? keys)) return;
        foreach (string k in keys)
            if (l.Libs.Remove(k, out VkPipeline lib)) l.Grave.Add(lib);
    }

    /// <summary>Stop the worker, merge its cache, and free its cache and every library, after the device is idle.</summary>
    private void DisposeLibraries()
    {
        LibraryState l = _lib;
        l.Stop = true;
        l.Wake.Set();
        l.Worker?.Join();
        while (l.Done.TryDequeue(out LinkJob? job))
            if (job.Result.IsNotNull) _vkd.vkDestroyPipeline(job.Result);
        if (l.WorkerCache.IsNotNull)
        {
            if (l.WorkerCacheDirty && _pipeCache.IsNotNull)
            {
                l.WorkerCacheDirty = false;
                VkPipelineCache wc = l.WorkerCache;
                _vkd.vkMergePipelineCaches(_pipeCache, 1, &wc);
                _pipeCacheDirty = true;
            }
            _vkd.vkDestroyPipelineCache(l.WorkerCache);
            l.WorkerCache = default;
        }
        foreach (VkPipeline p in l.Libs.Values) _vkd.vkDestroyPipeline(p);
        foreach (VkPipeline p in l.Grave) _vkd.vkDestroyPipeline(p);
        foreach (VkShaderModule m in l.ShaderGrave) _vkd.vkDestroyShaderModule(m);
        l.Libs.Clear();
        l.Grave.Clear();
        l.ShaderGrave.Clear();
        l.Wake.Dispose();
    }
}
