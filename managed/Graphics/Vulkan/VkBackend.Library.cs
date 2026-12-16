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

    /// <summary>The libraries by part key, the keys each stage's libraries sit under, who still holds each library,
    /// the worker's dedicated pipeline cache, and its two queues.</summary>
    private sealed class LibraryState
    {
        public readonly Dictionary<string, VkPipeline> Libs = new();
        public readonly Dictionary<uint, List<string>> ByShader = new();
        /// <summary>Every library alive, by handle, with how many linked pipelines and queued links hold it. Vulkan
        /// keeps a library in use for as long as a pipeline linked from it is, so a library goes with its last
        /// holder and never with the stage alone.</summary>
        public readonly Dictionary<ulong, int> Users = new();
        /// <summary>Libraries whose stage is gone or whose specialization turned over: no new link takes them, and
        /// each is destroyed when its last holder lets go.</summary>
        public readonly HashSet<ulong> Orphans = new();
        /// <summary>The libraries each linked pipeline, by handle, was linked from.</summary>
        public readonly Dictionary<ulong, VkPipeline[]> LinkedFrom = new();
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
        VkPipeline pipe = Build(d, dyn, Part.None, libs, 4, what, out _);
        if (pipe.IsNotNull) HoldLibraries(pipe, [libs[0], libs[1], libs[2], libs[3]]);
        return pipe;
    }

    /// <summary><paramref name="pipe"/> was linked from <paramref name="libs"/>, which now live at least as long as it does.</summary>
    private void HoldLibraries(VkPipeline pipe, VkPipeline[] libs)
    {
        LibraryState l = _lib;
        l.LinkedFrom[pipe.Handle] = libs;
        foreach (VkPipeline lib in libs) l.Users[lib.Handle] = l.Users.GetValueOrDefault(lib.Handle) + 1;
    }

    /// <summary>One holder of <paramref name="libs"/> is gone; an orphaned library nobody holds any more is destroyed
    /// behind whatever was queued before this call, its last linked pipeline included.</summary>
    private void ReleaseLibraries(VkPipeline[] libs)
    {
        LibraryState l = _lib;
        foreach (VkPipeline lib in libs)
        {
            int left = l.Users.GetValueOrDefault(lib.Handle) - 1;
            l.Users[lib.Handle] = left;
            if (left <= 0 && l.Orphans.Contains(lib.Handle)) DestroyLibrary(lib);
        }
    }

    /// <summary><paramref name="lib"/> takes no new link: destroyed now if nobody holds it, else with its last holder.</summary>
    private void OrphanLibrary(VkPipeline lib)
    {
        LibraryState l = _lib;
        if (l.Users.GetValueOrDefault(lib.Handle) <= 0) DestroyLibrary(lib);
        else l.Orphans.Add(lib.Handle);
    }

    private void DestroyLibrary(VkPipeline lib)
    {
        LibraryState l = _lib;
        l.Users.Remove(lib.Handle);
        l.Orphans.Remove(lib.Handle);
        Later(() => _vkd.vkDestroyPipeline(lib));
    }

    /// <summary>Destroy a graphics pipeline once the GPU is past it, and let go of the libraries it was linked from.</summary>
    private void RetirePipeline(VkPipeline pipe)
    {
        if (pipe.IsNull) return;
        Later(() => _vkd.vkDestroyPipeline(pipe));
        if (_lib.LinkedFrom.Remove(pipe.Handle, out VkPipeline[]? libs)) ReleaseLibraries(libs);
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
        l.Users[lib.Handle] = 0;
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
        VkPipeline[] held = [libs[0], libs[1], libs[2], libs[3]];
        foreach (VkPipeline lib in held) l.Users[lib.Handle] = l.Users.GetValueOrDefault(lib.Handle) + 1;
        l.Jobs.Enqueue(new LinkJob(obj, d, dyn, held, null, default, what, _specGen));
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
                if (job.Libs != null) ReleaseLibraries(job.Libs);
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
                if (job.Libs != null) ReleaseLibraries(job.Libs);
                continue;
            }
            // the job's hold on its libraries passes to the pipeline it made
            if (job.Libs != null) l.LinkedFrom[fresh.Handle] = job.Libs;
            o.Handle = fresh;
            o.Optimised = true;
            if (l.WorkerCache.IsNotNull) l.WorkerCacheDirty = true;
            _pipeCacheDirty = true;
            Name(VkObjectType.Pipeline, fresh.Handle, old.IsNotNull ? job.What + " (optimised)" : job.What);
            RetirePipeline(old);
        }
        if (l.InFlight == 0 && l.WorkerCacheDirty && l.WorkerCache.IsNotNull && _pipeCache.IsNotNull && !PipeCacheSaveInFlight)
        {
            l.WorkerCacheDirty = false;
            VkPipelineCache wc = l.WorkerCache;
            _vkd.vkMergePipelineCaches(_pipeCache, 1, &wc);
            _pipeCacheDirty = true;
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
            if (l.Libs.Remove(k, out VkPipeline lib)) OrphanLibrary(lib);
    }

    /// <summary>How many libraries are alive, and how many of them <paramref name="p"/>'s pipeline holds: the
    /// self-checks' view of a library's lifetime.</summary>
    internal int LibrariesAlive => _lib.Users.Count;

    internal int LibrariesHeldBy(PipelineId p)
    {
        if (!_pipelines.TryGet(p.Value, out VkPipe v) || !_lib.LinkedFrom.TryGetValue(v.Obj.Handle.Handle, out VkPipeline[]? libs)) return 0;
        int n = 0;
        foreach (VkPipeline lib in libs)
            if (_lib.Users.GetValueOrDefault(lib.Handle) > 0) n++;
        return n;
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
        foreach (ulong lib in l.Users.Keys) _vkd.vkDestroyPipeline(new VkPipeline(lib));
        foreach (VkShaderModule m in l.ShaderGrave) _vkd.vkDestroyShaderModule(m);
        l.Libs.Clear();
        l.Users.Clear();
        l.Orphans.Clear();
        l.LinkedFrom.Clear();
        l.ShaderGrave.Clear();
        l.Wake.Dispose();
    }
}
