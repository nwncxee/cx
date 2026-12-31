using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The live source of a <c>.mtr</c>'s render hint: a mesh with no <c>renderhint</c> of its own still gets a
/// tangent frame when the material it names carries one, and only a resource lookup can say so. The hint is
/// wanted on the PARSE WORKER while a lookup is game-thread-only, so a name the cache does not hold yet answers
/// 0 and is queued; the game thread drains the queue at the next model load, and every miss is counted.
/// </summary>
internal static unsafe class MtrFeed
{
    /// <summary>The <c>.mtr</c> restype, measured: scanning <c>nwn_base.key</c> for a resource whose bytes are
    /// <c>.mtr</c> text lands on 2072 and nothing else; 2069 is the neighbouring <c>.shd</c>.</summary>
    internal const ushort MtrResType = 2072;   // not-an-offset: a resource type id
    /// <summary>Materials resolved per pump: the game thread is doing a model read anyway, and a
    /// <c>.mtr</c> is a few hundred bytes.</summary>
    private const int Budget = 32;
    private const int MaxQueued = 4096;

    private static readonly object Gate = new();
    /// <summary>Name -> render hint, 0 when there is no such material. The answer the parse wants.</summary>
    private static readonly Dictionary<string, int> _hint = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Name -> its bytes, so <see cref="MtrDef.Resolve"/> (the parts stream's own consumer) reads
    /// the same cache instead of asking a resource manager from whatever thread it is on.</summary>
    private static readonly Dictionary<string, byte[]?> _bytes = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Name -> the text of a content shader a read material names (<c>customShaderVS</c>/<c>customShaderFS</c>),
    /// null when there is no such file: what <see cref="ContentPrograms.Register"/> tells a stock-shaped pair by.</summary>
    private static readonly Dictionary<string, string?> _shd = new(StringComparer.OrdinalIgnoreCase);
    private sealed class MatShaderState
    {
        /// <summary>Material name -> normalized (VS, FS) shader pair names recorded when the material was parsed.</summary>
        public readonly Dictionary<string, (string Vs, string Fs)> ByMat = new(StringComparer.OrdinalIgnoreCase);
    }

    private static readonly MatShaderState _matShaders = new();
    /// <summary>Module-edge generation and game-thread handback queue for materials read on <c>cx-model</c> workers.</summary>
    private sealed class WorkerMtrState
    {
        public int Gen;
        public readonly Queue<string> Late = new();
        public readonly ThreadLocal<Dictionary<string, int>?> Hints = new();
        /// <summary>Main-thread synchronous <see cref="Hint"/> opt-in for batch model compilation (MDL-MESH-041).</summary>
        public readonly ThreadLocal<bool> SyncHint = new();
    }
    private static readonly WorkerMtrState _worker = new();
    private static readonly Queue<string> _want = new();
    private static readonly HashSet<string> _queued = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Names <see cref="Cached"/> answered "not read yet": something was built without the material, so its
    /// landing is a change <see cref="OverrideReset"/> carries to everything built from the name.</summary>
    private static readonly HashSet<string> _early = new(StringComparer.OrdinalIgnoreCase);

    private sealed class ContentState
    {
        /// <summary>No area of this module has loaded yet: what the cache holds was answered at the main menu, or on
        /// the way in, where the module's haks may not have been there.</summary>
        public bool BeforeFirstArea = true;
        /// <summary><see cref="NwSyncReader.ContentEdge"/> as the last area load saw it.</summary>
        public long Edge;
    }
    private static readonly ContentState _content = new();

    private static ExtenderLog? _log;
    private static bool _armed;
    internal static bool Armed => _armed;
    internal static int Generation { get { lock (Gate) return _worker.Gen; } }

    /// <summary>True when <paramref name="name"/> is already cached (present or confirmed absent).</summary>
    internal static bool IsKnown(string name)
    {
        if (!_armed || name.Length == 0) return true;
        lock (Gate) return _bytes.ContainsKey(name);
    }

    /// <summary>Game thread: record that no <c>.mtr</c> resource exists for <paramref name="name"/> so neither
    /// the parse worker nor <see cref="Warm"/> re-probes the engine's resource table.</summary>
    internal static void NoteAbsent(string name)
    {
        if (!_armed || name.Length == 0) return;
        lock (Gate)
        {
            if (_bytes.ContainsKey(name)) return;
            _hint[name] = 0;
            _bytes[name] = null;
            _early.Remove(name);
            _absent++;
        }
    }

    /// <summary>Worker thread (<c>cx-model</c>): install a per-thread speculative render-hint map for the duration
    /// of one model's <c>MdlParser.Parse</c> so tangents build off-thread before main-thread container validation.</summary>
    internal static void SetWorkerHints(Dictionary<string, int>? hints) => _worker.Hints.Value = hints;

    /// <summary>Main thread (validated): cache a content shader text read off-thread on a <c>cx-model</c> worker.</summary>
    internal static void AcceptWorkerShader(string name, string? text, int gen)
    {
        if (!_armed || name.Length == 0) return;
        lock (Gate)
        {
            if (gen != _worker.Gen || _shd.ContainsKey(name)) return;
            _shd[name] = text;
        }
    }

    /// <summary>True when <paramref name="name"/> already has a cached shader entry (present or absent).</summary>
    internal static bool IsShaderKnown(string name)
    {
        if (!_armed || name.Length == 0) return true;
        lock (Gate) return _shd.ContainsKey(name);
    }

    /// <summary>Worker or validated main thread: ingest a pre-located <c>.mtr</c>'s bytes so the render hint and
    /// tangent frame are built off the main thread. Materials declaring custom shaders file into <see cref="_bytes"/>
    /// here only when <paramref name="allowWithCachedShaders"/> is true and every referenced shader half is already
    /// cached; otherwise they publish only their hint and defer full shader resolution to game-thread <see cref="Warm"/>.</summary>
    internal static void AcceptWorkerBytes(string name, byte[]? data, int gen, bool allowWithCachedShaders = false)
    {
        if (!_armed || name.Length == 0) return;
        if (data is null or { Length: 0 })
        {
            lock (Gate)
            {
                if (gen != _worker.Gen || _bytes.ContainsKey(name)) return;
                _hint[name] = 0;
                _bytes[name] = null;
                _early.Remove(name);
                _absent++;
            }
            return;
        }
        MtrDef m = MtrDef.Parse(data, name);
        bool hasCustomShaders = m.ShaderVs.Length > 0 && m.ShaderFs.Length > 0;
        bool filed = false;
        lock (Gate)
        {
            if (gen != _worker.Gen || _bytes.ContainsKey(name)) return;
            _hint[name] = m.RenderHint;
            bool shadersReady = !hasCustomShaders
                || (allowWithCachedShaders
                    && _shd.ContainsKey(m.ShaderVs) && _shd.ContainsKey(m.ShaderFs)
                    && (!StageResources.Fits(m.ShaderVs) || _shd.ContainsKey(StageResources.Prefix + m.ShaderVs))
                    && (!StageResources.Fits(m.ShaderFs) || _shd.ContainsKey(StageResources.Prefix + m.ShaderFs)));
            if (shadersReady)
            {
                _bytes[name] = data;
                if (hasCustomShaders) _matShaders.ByMat[name] = (m.ShaderVs, m.ShaderFs);
                else _matShaders.ByMat.Remove(name);
                _loaded++;
                if (_early.Remove(name)) _worker.Late.Enqueue(name);
                filed = true;
            }
        }
        if (filed) DrawRecipe.MaterialLanded(name);
    }

    /// <summary>Game thread: deliver any late-material override resets queued by worker pre-reads.</summary>
    private static void DrainWorkerSideEffects()
    {
        while (true)
        {
            string? late;
            lock (Gate) late = _worker.Late.Count > 0 ? _worker.Late.Dequeue() : null;
            if (late == null) return;
            OverrideReset.Landed(late);
        }
    }
    private static int _misses, _loaded, _absent, _dropped;
    /// <summary>Materials that exist but could not be read: their meshes draw the bitmap as a texture, so this
    /// is said loudly rather than counted alone.</summary>
    private static int _unreadable;

    /// <summary>Wire both halves. A client where the lookup cannot answer keeps the parser's hint unwired,
    /// which is the loud case the parse already counts.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        if (!ResLocate.Attach(out string? why))
        {
            log.Always($"MtrFeed: stood down -- {why}; a mesh whose render hint lives in a .mtr gets no tangent frame");
            return;
        }
        _armed = true;
        MdlParser.MaterialHint = Hint;
        MtrDef.Bytes = Cached;
        MtrDef.Answered = Answered;
        MtrDef.Reread = Reread;
        MtrDef.Warm = WarmOne;
        TileBuild.WarmMaterials = Warm;
    }

    /// <summary>For a self-check: arm the feed (or not, <paramref name="on"/>) as the material provider over
    /// <see cref="TexRegistry.ResourceStandIn"/>, forgetting what it read, and answer whether it was armed before. The
    /// caller puts that back the same way and keeps <see cref="MtrDef"/>'s providers itself.</summary>
    internal static bool ArmForCheck(bool on)
    {
        bool was = _armed;
        ModuleEdge();
        _armed = on;
        if (on) { MtrDef.Bytes = Cached; MtrDef.Answered = Answered; MtrDef.Reread = Reread; MtrDef.Warm = WarmOne; }
        return was;
    }

    /// <summary>Has this material been ANSWERED -- read, or established absent? A name only
    /// <see cref="Hint"/> has queued has not, and a part built against it may still gain a material.</summary>
    private static bool Answered(string name)
    {
        lock (Gate) return _bytes.ContainsKey(name);
    }

    /// <summary>GAME thread: read <paramref name="name"/> again from the resource table as it stands now, over what
    /// the cache held for it -- its bytes, its hint, or the answer that there is no such file. False when the file
    /// exists and could not be read: the cache keeps what it held, and the caller asks again later.</summary>
    private static bool Reread(string name) => !_armed || Read(name, keepUnreadable: true);

    /// <summary>Main thread only: opt the calling thread into synchronous <c>.mtr</c> reads inside
    /// <see cref="Hint"/> (returns the previous state). Background parse workers keep async queueing.</summary>
    internal static bool SetThreadSyncHint(bool enabled)
    {
        bool prev = _worker.SyncHint.Value;
        _worker.SyncHint.Value = enabled;
        return prev;
    }

    /// <summary>Parse worker (or synchronous main-thread compile): the hint, or 0 and a queued read.</summary>
    private static int Hint(string name)
    {
        if (name.Length == 0) return 0;
        lock (Gate)
        {
            if (_hint.TryGetValue(name, out int h)) return h;
        }
        if (_armed && _worker.SyncHint.Value)
        {
            Read(name, keepUnreadable: false);
            lock (Gate)
            {
                if (_hint.TryGetValue(name, out int synced)) return synced;
            }
            return 0;
        }
        Dictionary<string, int>? workerHints = _worker.Hints.Value;
        if (workerHints != null && workerHints.TryGetValue(name, out int wh)) return wh;
        lock (Gate)
        {
            bool known = _hint.TryGetValue(name, out int h);
            byte dec = RustHost.P18SaMtrFeedEnqueueDecision(_want.Count, _queued.Contains(name), known);
            if (dec == RustHost.SaMtrQueueAlreadyKnown) return h;
            if (dec == RustHost.SaMtrQueueDroppedFull) { _dropped++; return 0; }
            if (dec == RustHost.SaMtrQueueEnqueue) { _queued.Add(name); _want.Enqueue(name); }
        }
        Interlocked.Increment(ref _misses);
        return 0;
    }

    /// <summary>Whatever the cache already holds; null for a name no pump has reached, which is queued for the
    /// next one and remembered as asked early. Never reads.</summary>
    private static byte[]? Cached(string name)
    {
        lock (Gate)
        {
            if (_bytes.TryGetValue(name, out byte[]? b)) return b;
            if (name.Length > 0 && _early.Count < MaxQueued) _early.Add(name);
        }
        Hint(name);
        return null;
    }

    /// <summary>GAME thread: resolve up to <see cref="Budget"/> queued materials. Called from the model-load
    /// funnel, which is the one place a material is about to be wanted and the thread is already on I/O.</summary>
    internal static void Pump() => Pump(Budget);

    /// <summary>GAME thread: resolve up to <paramref name="budget"/> queued materials.</summary>
    internal static void Pump(int budget)
    {
        if (!_armed) return;
        DrainWorkerSideEffects();
        for (int i = 0; i < budget; i++)
        {
            string? name;
            lock (Gate)
            {
                if (_want.Count == 0) return;
                name = _want.Dequeue();
                _queued.Remove(name);
                if (_bytes.ContainsKey(name)) continue;
            }
            Read(name);
        }
    }

    /// <summary>GAME thread: read every material <paramref name="model"/>'s meshes and emitters draw with that the cache
    /// does not know yet, so the part tree built next resolves them instead of drawing the bitmap as a
    /// texture. Cold: object creation, one read per new name per module.</summary>
    internal static void Warm(ModelDef model)
    {
        if (!_armed) return;
        MaterialRows.Sync();
        DrainWorkerSideEffects();
        foreach (NodeDef n in model.Nodes)
        {
            string name = n.Mesh != null ? MaterialOf(n.Mesh) : n.Emitter?.Texture ?? "";
            if (name.Length == 0) continue;
            bool known;
            lock (Gate) known = _bytes.ContainsKey(name);
            if (!known) Read(name);
        }
        LateTangents(model);
    }

    /// <summary>GAME thread: ensure <paramref name="name"/> is cached, reading it synchronously once if absent.
    /// Cold: runtime <c>Gob::ReplaceTexture</c> / <c>RestoreTexture</c> may name a <c>.mtr</c> no loaded model mentioned.</summary>
    internal static void WarmOne(string name)
    {
        if (!_armed || name.Length == 0) return;
        DrainWorkerSideEffects();
        bool known;
        lock (Gate) known = _bytes.ContainsKey(name);
        if (!known) Read(name);
    }

    /// <summary><c>GetMaterialName</c>: <c>materialname</c>, or <c>texture0</c> when it is empty.</summary>
    private static string MaterialOf(MeshDef m) => m.MaterialName.Length > 0 ? m.MaterialName : m.Textures[0];

    /// <summary>The parse worker asked for a hint the cache could not answer, so <see cref="MdlParser.Tangents"/>
    /// skipped the mesh; the read above has the answer now. Re-runs that one step -- never the whole
    /// post-process, which would re-weld an already welded model -- BEFORE the part tree takes the mesh's
    /// arena range, which is the order both callers of <see cref="Warm"/> hold.</summary>
    private static void LateTangents(ModelDef model)
    {
        int late = 0;
        bool danglyGrew = false;
        foreach (NodeDef n in model.Nodes)
        {
            MeshDef? m = n.Mesh;
            if (m == null || m.Tangents.Length != 0 || m.Positions.Length == 0) continue;
            string name = MaterialOf(m);
            if (name.Length == 0) continue;
            int hint;
            lock (Gate) if (!_hint.TryGetValue(name, out hint)) hint = 0;
            if (MaterialRows.Over(model, n, m, name) is { Length: > 0 } over && MtrDef.Resolve(over) is { RenderHint: not 0 } laid) hint = laid.RenderHint;
            if (hint is not (2 or 3)) continue;
            int prevVerts = m.Positions.Length;
            // A handedness split DUPLICATES vertices, and the skin, dangly and animmesh per-vertex arrays
            // follow it inside Tangents -- the same extra-vertex path the parse takes.
            MdlParser.Tangents(m, n);
            if (n.Kind == NodeKind.Dangly && n.Dangly != null && n.Rig != null && m.Positions.Length != prevVerts)
                danglyGrew = true;
            if (m.Tangents.Length != 0) late++;
        }
        if (danglyGrew) Physics.DanglyRig.BuildAll(model);
        if (late > 0)
            _log?.Info($"MtrFeed: '{model.Name}' -- {late} mesh(es) got their tangent frame from a late .mtr read");
    }

    /// <summary>Read <paramref name="name"/> into the cache. False only with <paramref name="keepUnreadable"/>, for a file
    /// that exists and could not be read: the cache is left as it was rather than told there is no such file.</summary>
    private static bool Read(string name, bool keepUnreadable = false)
    {
        bool unreadable = false;
        byte[]? data = null;
        try
        {
            data = TexRegistry.ReadResourceBytes(name, MtrResType, out string? why);
            if (data == null && why != null)
            {
                unreadable = true;
                _unreadable++;
                if (_unreadable <= 8) _log?.Always($"MtrFeed: '{name}'.mtr exists but was NOT READ -- {why}; its meshes draw their bitmap as a texture");
            }
            if (data is { Length: 0 }) data = null;
        }
        catch (Exception e)
        {
            _log?.Info($"MtrFeed: '{name}' faulted -- {e.Message}");
        }
        if (unreadable && keepUnreadable) return false;
        int hint = 0;
        string matVs = "", matFs = "";
        if (data != null)
        {
            MtrDef m = MtrDef.Parse(data, name);
            hint = m.RenderHint;
            matVs = m.ShaderVs;
            matFs = m.ShaderFs;
            if (m.ShaderVs.Length > 0 && m.ShaderFs.Length > 0)
            {
                // Each half's native stage FIRST: once the plain halves are known, whether either has one is too, and the
                // pair's stock test (ContentPrograms.Register, on another thread) can trust a missing native text.
                ReadNative(m.ShaderVs); ReadNative(m.ShaderFs);
                ReadShader(m.ShaderVs); ReadShader(m.ShaderFs);
            }
        }
        bool late;
        lock (Gate)
        {
            if (data != null) _loaded++; else _absent++;
            _hint[name] = hint;
            _bytes[name] = data;
            if (matVs.Length > 0 || matFs.Length > 0) _matShaders.ByMat[name] = (matVs, matFs);
            else _matShaders.ByMat.Remove(name);
            late = _early.Remove(name) && data != null && !keepUnreadable;
        }
        // A recipe interned before this read took its coverage mode and its declared-water term from a
        // material that was not there yet; this is the edge that lets the next reclassify re-ask them.
        if (data != null) DrawRecipe.MaterialLanded(name);
        // ...and whatever was built while it was missing works it out again; a reread is an override's own reset
        if (late) OverrideReset.Landed(name);
        return true;
    }

    private static void ReadNative(string half)
    {
        if (StageResources.Fits(half)) ReadShader(StageResources.Prefix + half);
    }

    /// <summary>GAME thread: the text of a content shader a material names, once per name.</summary>
    private static void ReadShader(string name)
    {
        lock (Gate) if (_shd.ContainsKey(name)) return;
        string? text = null;
        try
        {
            byte[]? b = TexRegistry.ReadResourceBytes(name, ShaderResource.ResTypeShd, out _);
            if (b is { Length: > 0 }) text = System.Text.Encoding.UTF8.GetString(b).TrimStart('\uFEFF');
        }
        catch (Exception e)
        {
            _log?.Info($"MtrFeed: '{name}'.shd faulted -- {e.Message}");
        }
        lock (Gate) _shd[name] = text;
    }

    /// <summary>A content shader's text as the feed read it beside its material, or null when it has not (or there is no
    /// such file). Never reads.</summary>
    internal static string? ShaderText(string name)
    {
        lock (Gate) return _shd.TryGetValue(name, out string? t) ? t : null;
    }

    /// <summary>Drop cached shader text for <paramref name="name"/> (and any <c>cx_</c> native pair, or all when null/empty).</summary>
    internal static void InvalidateShader(string? name)
    {
        lock (Gate)
        {
            if (string.IsNullOrEmpty(name)) { _shd.Clear(); return; }
            _shd.Remove(name);
            if (name.StartsWith(StageResources.Prefix, StringComparison.OrdinalIgnoreCase))
                _shd.Remove(name.Substring(StageResources.Prefix.Length));
            else
                _shd.Remove(StageResources.Prefix + name);
        }
    }

    /// <summary>Collect every known material name currently cached by the feed into <paramref name="dst"/>.</summary>
    internal static void CollectKnownNames(HashSet<string> dst)
    {
        lock (Gate)
        {
            foreach (string k in _bytes.Keys)
                if (!string.IsNullOrEmpty(k)) dst.Add(k);
        }
    }

    /// <summary>Collect every cached material that declares custom shaders (so included <c>.shd</c> edits refresh them too).</summary>
    internal static void CollectMaterialsWithCustomShaders(HashSet<string> outMtrs)
    {
        lock (Gate)
        {
            foreach (string key in _matShaders.ByMat.Keys)
                outMtrs.Add(key);
        }
    }

    /// <summary>The world edge: a new area's materials may come from other containers.</summary>
    internal static void AreaEdge()
    {
        // The area edge is a load screen: drain whatever the area's models asked for, so the NEXT area (and
        // anything that re-parses this one) finds the cache warm instead of one model behind. Bounded, so a
        // hostile name list cannot hold the edge.
        Pump(MaxQueued);
        lock (Gate)
        {
            _want.Clear();
            _queued.Clear();
        }
    }

    /// <summary>GAME thread, at <c>LoadArea</c>'s entry, before any of the area's models is asked for: with the first
    /// area of a module, or once <paramref name="contentEdge"/> (<see cref="NwSyncReader.ContentEdge"/>) has moved, every
    /// remembered answer goes. A mod turned on or off at the main menu has its materials read again there, where a
    /// server's content is not mounted, and "no such file" would otherwise hold for the server's own <c>.mtr</c>s. What was
    /// asked early or landed late stays queued, so what is drawn already still gets its material.</summary>
    internal static void AreaLoads(long contentEdge)
    {
        ContentState c = _content;
        if (!_armed || (!c.BeforeFirstArea && c.Edge == contentEdge)) return;
        (c.BeforeFirstArea, c.Edge) = (false, contentEdge);
        lock (Gate) ForgetAnswers();
        MtrDef.Forget();
    }

    /// <summary>Under <see cref="Gate"/>: drop every answer, and any a worker is still reading.</summary>
    private static void ForgetAnswers()
    {
        _worker.Gen++;
        _hint.Clear();
        _bytes.Clear();
        _shd.Clear();
        _matShaders.ByMat.Clear();
    }

    /// <summary>The module edge: the next module's materials come from its own haks and NWSync manifest, so every
    /// remembered answer (a stock <c>.mtr</c>, or "absent") goes.</summary>
    internal static void ModuleEdge()
    {
        _content.BeforeFirstArea = true;
        lock (Gate)
        {
            ForgetAnswers();
            _worker.Late.Clear();
            _want.Clear();
            _queued.Clear();
            _early.Clear();
        }
    }

    /// <summary>A period clause: what the cache holds and what it could not answer in time.</summary>
    internal static string Stats()
    {
        if (!_armed) return "";
        lock (Gate)
            return $"[mtr] {_hint.Count} known, {_loaded} read, {_absent} absent, {_misses} asked early"
                   + (_dropped != 0 ? $", {_dropped} dropped" : "") + (_unreadable != 0 ? $", {_unreadable} UNREADABLE" : "");
    }
}
