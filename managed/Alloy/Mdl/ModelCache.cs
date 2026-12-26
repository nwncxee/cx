using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The model cache over <see cref="MdlParser"/> -- the engine's <c>FindModel</c> @0x44c2a0,
/// refcounts, supermodel chains and animation lookup. Game-thread API, parses on its worker, bytes through
/// <see cref="IModelSource"/> so it stays engine-free. Zero references does NOT free a model: it enters a
/// byte-budgeted resident set (<see cref="ModelKnobs.Budget"/>), and a supermodel cycle is CUT, loudly.</summary>
public static unsafe partial class ModelCache
{
    /// <summary>A model file's chain cannot be longer than this. The engine has no ceiling because it relies on
    /// insert-before-parse to terminate; CX resolves the chain after the parse, so it needs one.</summary>
    private const int MaxChain = 64;
    /// <summary>Attempts to resolve a chain whose supermodel does not load before the model settles for what it
    /// has. Three, because the interesting transient is a read that lost a race, not a hundred of them.</summary>
    private const int MaxChainTries = 3;
    /// <summary>How long <see cref="Acquire"/> will wait for its own worker before giving up. A wait that long
    /// is a broken mechanism, not a slow disk, and it is reported rather than hung on.</summary>
    private const int WaitMs = 10_000;
    /// <summary>Lines one CAUSE prints before it only counts. Per cause, not one budget for all of them: a
    /// chatty cause used to be able to spend the whole budget and hide every other refusal in the session.</summary>
    private const int LogCapPerCause = 4;
    /// <summary>Drips a read-ahead's own reference survives unasked-for. ~10 s at 60 fps, which is past any
    /// area load; the same argument as <c>ModelLoad</c>'s sweep age.</summary>
    private const int LoaderGraceDrips = 600;

    private static ExtenderLog? _log;
    private static IModelSource? _source;
    /// <summary>Fired just before a model leaves the cache, so whoever holds arena or texture references on its
    /// behalf (<c>TileBuild.Forget</c>, <c>DrawRecipe.Forget</c>, <c>MeshBvh.Evict</c>) can release them first.
    /// Eviction, NOT refcount zero, is the edge (ADR 0028 section 3): a model at zero references is still resident
    /// and still drawable.</summary>
    public static Action<ModelDef>? Evicting;

    private sealed class EvictTailState { public Action<ModelDef>? After; }
    private static readonly EvictTailState _evictTail = new();

    /// <summary>Fired right AFTER <see cref="Evicting"/> has run for a leaving model, so <c>MeshArena.Forget</c>
    /// always inspects refcounts and clears mesh shortcuts after <c>TileBuild</c> and <c>DrawRecipe</c> have
    /// released their arena ranges.</summary>
    public static Action<ModelDef>? EvictingAfter
    {
        get => _evictTail.After;
        set => _evictTail.After = value;
    }

    private static void NotifyEvicting(ModelDef def)
    {
        try { Evicting?.Invoke(def); }
        catch (Exception e) { Say("evict-hook", $"ModelCache: {def.Name}: the evict hook threw -- {e.Message}"); }
        try { _evictTail.After?.Invoke(def); }
        catch (Exception e) { Say("evict-hook", $"ModelCache: {def.Name}: the post-evict hook threw -- {e.Message}"); }
    }

    private static long _waitTicks, _absent, _timeouts, _nosource, _prefetched, _prefetchHits, _stale, _staleSource;
    /// <summary>Models a worker refused that the source's game-thread <see cref="IModelSource.Recover"/> read instead.</summary>
    private sealed class RecoveryState { public long Count; }
    private static RecoveryState _recovery = new();
    /// <summary>Optional foreground I/O priority callbacks bracketed around synchronous <see cref="Load"/> waits
    /// so <c>Alloy/Mdl/</c> stays engine-free while signaling background texture streams to yield disk queue depth.</summary>
    private sealed class SyncWaitHooks
    {
        public Action? Enter, Exit;
        /// <summary>For the self-checks only: <see cref="WaitMs"/> in less time than a person would wait.</summary>
        public int? Ms;
    }
    private static readonly SyncWaitHooks _syncWait = new();

    /// <summary>Wire foreground I/O priority callbacks for synchronous <see cref="Acquire"/> misses.</summary>
    internal static void SetSyncWaitHooks(Action? enter, Action? exit)
    {
        _syncWait.Enter = enter;
        _syncWait.Exit = exit;
    }

    // ---- lifecycle ----

    /// <summary>Take the log and read the knobs. Called FIRST and unconditionally, before any source is
    /// installed: a session where the feed cannot attach is exactly the session whose refusals have to be
    /// readable, and a null log here would have dropped every one of them.</summary>
    public static void Attach(ExtenderLog log)
    {
        _log = log;
        _ = ModelKnobs.Budget;
    }

    /// <summary>Install the source every parse reads through. A source change clears the cache and invalidates
    /// every parse in flight: the bytes behind a resident model are no longer its own.</summary>
    public static void SetSource(IModelSource? source)
    {
        if (ReferenceEquals(_source, source)) return;
        if (_source != null) Clear();
        _source = source;
        AbandonReads();
        // A new source is a new set of causes, so the per-cause log budget starts over. Without this the
        // self-check fixtures (which install a source of their own at boot) spend the whole session's budget
        // on names from a fixture, and the live session's refusals -- the ones a crash report needs -- are
        // silent.
        _said.Clear();
    }

    /// <summary>Drop the whole table, references and all, and abandon every parse in flight: a module unload or
    /// a source change, where every resident model names content that is gone. Each model's
    /// <see cref="Evicting"/> still fires.</summary>
    public static void Clear()
    {
        // Those a reload or a module edge left to their holders go last
        ModelDef[] defs = [.. Detached(), .. Residents()];
        cxrs_models_clear(Store);
        Array.Clear(_store.Models);
        for (int i = defs.Length - 1; i >= 0; i--) Left(defs[i]);
        ClearBindings();
        ClearResidentMeshes();
        _refusals.ForgetAll();
        AbandonReads();
    }

    /// <summary>What waits to be read or filed is dropped, and what a worker reads comes back stale.</summary>
    private static void AbandonReads()
    {
        cxrs_model_jobs_abandon();
        _jobs.Sweep();
    }

    /// <summary>The module edge: the next module resolves every resref through its own haks and NWSync
    /// manifest, so no model read for the previous one may answer a lookup. Idle models are evicted now; one
    /// still held leaves the name index and is evicted at its last release, so held models are never pulled
    /// from under their objects. Parses in flight are abandoned. Returns (evicted, detached).</summary>
    public static (int Evicted, int Detached) ModuleEdge()
    {
        RetireReadAheads(0);
        int evicted = 0, detached = 0, at = Resident;
        ModelId victim;
        for (Edge edge; (edge = cxrs_models_module_edge(Store, &at, &victim)) != Edge.Done;)
        {
            if (edge == Edge.Detached) detached++;
            else { Evict(victim); evicted++; }
        }
        _refusals.ForgetAll();
        AbandonReads();
        return (evicted, detached);
    }

    /// <summary>Hot-reload invalidation for one model resref: cancel any pending async parse, evict when idle,
    /// or detach from the sorted index so active references stay valid until released.</summary>
    internal static bool Invalidate(string? resref)
    {
        string? n = Norm(resref);
        if (n == null) return false;
        _refusals.Forget(n);
        NameBytes name = new(n, stackalloc byte[StackNameBytes]);
        ModelId victim;
        bool reading, resident;
        fixed (byte* p = name)
        {
            reading = cxrs_model_jobs_cancel(p, name.Length) != 0;
            resident = cxrs_models_reload(Store, p, name.Length, &victim) != 0;
        }
        if (reading) _jobs.Sweep();
        if (resident && !victim.IsNone) Evict(victim);
        return reading || resident;
    }

    /// <summary>Expand <paramref name="keys"/> to a fixed point with any resident model names whose <see cref="ModelDef.Super"/>
    /// chain references an invalidated name, so idle child models never retain stale <see cref="ModelDef.Super"/> links.</summary>
    internal static void InvalidateSuperDependents(HashSet<string> keys)
    {
        if (keys.Count == 0) return;
        bool added;
        do
        {
            added = false;
            int count = Resident;
            for (int i = 0; i < count; i++)
            {
                ModelDef d = Nth(i);
                if (keys.Contains(d.Name)) continue;
                for (ModelDef? cur = d; cur != null; cur = cur.Super)
                {
                    if ((!ReferenceEquals(cur, d) && keys.Contains(cur.Name))
                        || (cur.SuperName.Length > 0 && keys.Contains(cur.SuperName)))
                    {
                        if (keys.Add(d.Name)) added = true;
                        break;
                    }
                }
            }
        } while (added);
    }

    /// <summary>Take an additional table reference on an already-live <see cref="ModelDef"/> instance without
    /// re-searching by name (false when the instance is outside the cache).</summary>
    internal static bool TryAddRef(ModelDef? model)
        => model != null && cxrs_models_add_ref(Store, model.StoreId) != 0;

    // ---- the engine's three members ----

    /// <summary>The engine's <c>FindModel</c> name gate: a null, empty or <c>"NULL"</c> name is not a model
    /// (<c>strcasecmp(name, "NULL")</c> @0x44c2fd), and every other name is the lower-cased resref the table is
    /// keyed on. Allocation-free for a name that is already lower-case, which every name the engine and CX pass
    /// is -- a hit must not cost a string.</summary>
    private static string? Norm(string? resref)
    {
        if (string.IsNullOrEmpty(resref)) return null;
        bool upper = false;
        for (int i = 0; i < resref.Length; i++) if ((uint)(resref[i] - 'A') < 26u) { upper = true; break; }
        string n = upper ? resref.ToLowerInvariant() : resref;
        return n == "null" ? null : n;
    }

    /// <summary><c>strcasecmp</c>, byte for byte: lower-case each ASCII character and subtract. .NET's
    /// <c>OrdinalIgnoreCase</c> UPPER-cases, which orders <c>'_'</c> (0x5f) on the other side of the letters --
    /// a consistent table either way, but this one is the engine's.</summary>
    internal static int Strcasecmp(string a, string b)
    {
        NameBytes na = new(a, stackalloc byte[StackNameBytes]), nb = new(b, stackalloc byte[StackNameBytes]);
        fixed (byte* pa = na)
        fixed (byte* pb = nb)
            return cxrs_model_strcasecmp(pa, na.Length, pb, nb.Length);
    }

    /// <summary>The model named <paramref name="resref"/> if it is resident, WITHOUT taking a reference: the
    /// engine's <c>BinaryFindModel</c>. Its supermodel chain is resolved once <see cref="Acquire"/> or
    /// <see cref="Resolve"/> has needed it.</summary>
    public static ModelDef? FindModel(string? resref)
    {
        string? n = Norm(resref);
        if (n == null) return null;
        ModelId id = Find(n);
        return id.IsNone ? null : Model(id);
    }

    /// <summary>True while <paramref name="model"/> is still held in the table (including slots detached from
    /// lookup after <see cref="Invalidate"/>).</summary>
    public static bool Holds(ModelDef? model) => model != null && cxrs_models_holds(Store, model.StoreId) != 0;

    /// <summary>Snapshot every resident model currently in the sorted name index. Main thread.</summary>
    public static ModelDef[] SnapshotResident()
    {
        Drain();
        return Residents();
    }

    private static ModelDef[] Residents()
    {
        var all = new ModelDef[Resident];
        for (int i = 0; i < all.Length; i++) all[i] = Nth(i);
        return all;
    }

    /// <summary>Models that no lookup finds any more and somebody still holds.</summary>
    private static List<ModelDef> Detached()
    {
        var all = new List<ModelDef>();
        for (int i = 0; i < cxrs_models_slots(Store); i++)
        {
            ModelId id = cxrs_models_in_slot(Store, i);
            if (!id.IsNone && Find(Model(id).Name) != id) all.Add(Model(id));
        }
        return all;
    }

    // ---- refcounts ----

    /// <summary>The engine's <c>Model::DelRef</c>, minus the delete: zero references means idle, not dead. What does not fit
    /// <paramref name="budget"/> any more leaves. False when nothing has that id.</summary>
    private static bool GiveBack(ModelId id, long budget)
    {
        ReleasedRow r;
        cxrs_models_release(Store, id, budget, &r);
        if (r.Gave == Gave.TooOften)
            Say("overrelease", $"ModelCache: {Model(id).Name} released with no reference held -- the release is dropped");
        if (!r.Victim.IsNone) { Evict(r.Victim); Trim(budget); }
        return r.Gave != Gave.Nothing;
    }

    /// <summary>Drop one reference taken by <see cref="Acquire"/>. Trims the resident set afterwards, which is
    /// what makes "released by refcount on an area change" give the memory back and not just the reference.</summary>
    public static void Release(ModelDef model)
    {
        if (model == null) return;
        if (!GiveBack(model.StoreId, BudgetBytes))
            Say("orphan-release", $"ModelCache: {model.Name} released but is not in the table -- the release is dropped");
    }

    // ---- acquire ----

    /// <summary>The model named <paramref name="resref"/> with its supermodel chain resolved, one reference
    /// added; null when no such model exists or it failed to parse (logged once per cause). Synchronous,
    /// because <c>NewCAurObject</c> wants its model now: a miss queues the parse on the worker and WAITS. The
    /// main thread never parses -- a parse that cannot be handed over is a counted refusal.</summary>
    public static ModelDef? Acquire(string resref) => Acquire(resref, out _);

    /// <inheritdoc cref="Acquire(string)"/>
    /// <param name="why">Why a null answer is null. The caller decides what a refusal of ITS model means (the
    /// seam tells "no such model" from "CX could not read one the engine would have"), and the cache's own log
    /// is capped per cause.</param>
    public static ModelDef? Acquire(string resref, out string? why)
    {
        why = null;
        string? n = Norm(resref);
        if (n == null) { why = "the name is empty or the literal \"NULL\""; return null; }
        HeldRow held;
        NameBytes name = new(n, stackalloc byte[StackNameBytes]);
        fixed (byte* p = name)
        {
            Asked asked;
            while ((asked = cxrs_models_ask(Store, p, name.Length, &held)) == Asked.FileFirst) Drain();
            if (asked == Asked.Miss)
            {
                if (!Load(n, out why)) return null;
                if (cxrs_models_take(Store, p, name.Length, &held) == 0) { why = "parsed, but the table does not hold it"; return null; }
            }
        }
        ModelDef def = Model(held.Id);
        if (held.Unchained != 0) Chain(def);
        return def;
    }

    /// <summary>Read-ahead from the area message, where <c>ModelLoad</c> already has the tile and static
    /// placeable lists before the engine does: queue the parse now so the later <see cref="Acquire"/> is a hit.
    /// Never waits.</summary>
    public static void Prefetch(string resref, bool urgent = false)
    {
        string? n = Norm(resref);
        if (n == null || _source == null) return;
        // Already resident: the second thing that wants this model does not re-read or re-parse it. Counted,
        // because that IS the cache's perf claim -- a tile grid offers the same model once per placement, and
        // a second area (or a re-entry) offers it again.
        NameBytes name = new(n, stackalloc byte[StackNameBytes]);
        fixed (byte* p = name) if (cxrs_models_offer(Store, p, name.Length) != 0) return;
        if (Start(n, urgent, out _, out _) != null) _prefetched++;
    }

    /// <summary>File every parse the worker finished, read ahead for the supermodels they named, retire the
    /// read-aheads nothing asked for, and trim. Cheap when nothing finished: one lock and one count. Called
    /// from the frame drip and from every <see cref="Acquire"/>.</summary>
    public static void Pump()
    {
        long budget = BudgetBytes;
        if (cxrs_models_tick(Store, budget) == 0) return;
        Drain();
        RetireReadAheads(LoaderGraceDrips);
        Trim(budget);
    }

    /// <summary>GAME THREAD, once a frame, before anything of the frame reads a model and with nothing of ours further up the
    /// stack: lets go of the memory of models nobody holds, which the workers then give back. Not while a stage worker is out: it
    /// may be reading one.</summary>
    internal static void FrameEdge() => KeptBlock.FrameEdge(CX.Alloy.StagePool.Quiet);

    /// <summary>Just the publish half of <see cref="Pump"/>: what an <see cref="Acquire"/> needs, without the
    /// drip clock or a trim that could evict the very read-ahead it is about to take.</summary>
    private static void Drain()
    {
        DoneRow done;
        while (cxrs_model_jobs_next_done(&done) != 0) Publish(_jobs.Take(done.Seat), done);
    }

    /// <summary>One finished job onto the table, then the read-ahead for its supermodel. The insert comes
    /// BEFORE the chain is resolved, as <c>Model::Model</c> has it, so a cycle finds the half-built model
    /// instead of recursing.</summary>
    private static void Publish(Job j, DoneRow done)
    {
        if (done.Verdict == Verdict.Cancelled) return;
        if (done.Verdict == Verdict.Stale)
        {
            _staleSource++;
            Say("stale-source", $"ModelCache: {j.Name}: parsed against a source that has since been replaced -- dropped");
            return;
        }
        if (j.Def == null && _source != null)
        {
            j.Def = _source.Recover(j.Token, out string? second);
            if (j.Def != null)
            {
                _recovery.Count++;
                Say("recovered", $"ModelCache: {j.Name}: the worker's read failed ({j.Why ?? "no model"}) -- read through the engine instead");
            }
            else if (second != null) j.Why = $"{j.Why ?? "no model"}; {second}";
        }
        if (j.Def == null)
        {
            _absent++;
            _refusals.Add(j.Name, j.Token, j.Why ?? "no model");
            Say("parse-refused", $"ModelCache: {j.Name}: {j.Why ?? "no model"}");
            return;
        }
        // The resource may have been aliased or the tables rebuilt while the worker read: the source re-proves
        // its own token here, on this thread, and a model whose bytes are no longer the ones asked for is
        // dropped rather than filed under a name it does not belong to.
        if (_source != null && !_source.StillValid(j.Token, out string? why))
        {
            _stale++;
            Say("stale-resource", $"ModelCache: {j.Name}: {why ?? "the resource moved while it was read"} -- dropped");
            return;
        }
        // Filed under the resref that was ASKED for. A model file whose internal name disagrees is what the
        // engine logs as "Model Names Differ" (@0x44c5f0) and then keeps the FILE's name for, so every later
        // lookup of the requested resref misses and re-reads it. CX keys on the request and counts the gap.
        FiledRow filed = FileModel(j.Def, j.Name);
        if (filed.Filing == Filing.Already) return;   // two jobs raced; the first one won
        if (filed.Renamed != 0)
            Say("name-differs", $"ModelCache: model names differ: the file says {j.Def.Name}, it was asked for as "
                              + $"{j.Name} -- filed under {j.Name}");
        j.Def.Name = j.Name;
        if (filed.Filing == Filing.Filed) NoteResidentMeshes(j.Def, 1);
        if (j.Def.SuperName.Length != 0) Prefetch(j.Def.SuperName, urgent: done.Urgent != 0);
    }

    /// <summary>Parse <paramref name="name"/> now: queue it (or join the read-ahead already in flight) and
    /// wait. False means the model is not available, the reason has been counted and <paramref name="why"/>
    /// names it.</summary>
    private static bool Load(string name, out string? why)
    {
        why = null;
        if (_source == null)
        {
            _nosource++;
            why = "no model source is installed";
            Say("nosource", "ModelCache: no model source installed -- nothing can be parsed");
            return false;
        }
        Job? j = Start(name, urgent: true, out why, out bool joined);
        if (j == null) return false;
        if (joined) _prefetchHits++;
        int limit = _syncWait.Ms ?? WaitMs;
        long t0 = Stopwatch.GetTimestamp();
        bool ok;
        _syncWait.Enter?.Invoke();
        try { ok = cxrs_model_workers_wait(j.Seat, limit) != 0; }
        finally { _syncWait.Exit?.Invoke(); }
        _waitTicks += Stopwatch.GetTimestamp() - t0;
        if (!ok)
        {
            _timeouts++;
            why = $"the parse worker did not answer in {limit} ms";
            Say("timeout", $"ModelCache: {name}: the parse worker did not answer in {limit} ms -- the model is refused");
            return false;
        }
        Drain();
        if (!Find(name).IsNone) return true;
        why = j.Why ?? "the parse produced no model";
        return false;
    }

    // ---- supermodel chains ----

    /// <summary>Resolve <paramref name="def"/>'s supermodel chain under the store's cycle and depth guard, latching only on a
    /// settled answer so transient misses retry.</summary>
    private static void Chain(ModelDef def)
    {
        string sup = def.SuperName;
        int slot;
        ChainStep step = cxrs_models_chain_begin(Store, def.StoreId, Norm(sup) == null ? 0 : 1, &slot);
        if (step == ChainStep.TooDeep)
            Say("chain-cap", $"ModelCache: {def.Name}: supermodel chain deeper than {MaxChain} -- cut at {sup}");
        if (step != ChainStep.Ask) return;
        ModelDef? super;
        try { super = Acquire(sup); }
        finally { cxrs_models_chain_end(Store, slot); }
        Link link = cxrs_models_link(Store, def.StoreId, super?.StoreId ?? default);
        if (link is Link.Missed or Link.GaveUp)
            Say("nosuper", $"ModelCache: {def.Name}: supermodel {sup} did not load -- its animations are "
                         + (link == Link.GaveUp ? "unavailable" : "unavailable for now; the next acquire retries"));
        if (link == Link.Cycle) Say("cycle", $"ModelCache: {def.Name}: supermodel {sup} closes a cycle -- the link is cut");
        if (super == null) return;
        if (link != Link.Linked) { Release(super); return; }
        def.Super = super;
        // The engine's beginmodelgeom @0x447f90 runs MaxTree::SynchronizeTree(model, supermodel) at PARSE
        // time, re-keying the model's node numbers off its supermodel's by name. CX's parser has no chain to
        // do that against, so it is the cache's job and it belongs exactly here: the recursive Acquire above
        // returned a supermodel whose own chain is already resolved, so its numbers are already the chain's.
        if (!def.NodeIdsSynced)
        {
            MdlNodes.Resync(def, super);
            _resynced++;
        }
        ForgetResolution(def);   // a memo taken before the chain existed answered a shorter chain
    }

    /// <summary>Models whose node numbers were re-keyed off their supermodel. On the period line because a
    /// zero here with chained models present would mean the part trees are numbering off file order.</summary>
    private static long _resynced;

    /// <summary>Resolve the chain of <paramref name="model"/> if the cache owns it. What keeps a
    /// <see cref="FindModel"/> or read-ahead handle from memoising a chain-less animation set.</summary>
    private static void EnsureChained(ModelDef model)
    {
        if (cxrs_models_unchained(Store, model.StoreId) != 0) Chain(model);
    }

    // ---- the resident set ----

    /// <summary>Drop the read-ahead reference of anything nothing has asked for in <paramref name="grace"/> drips so an unused
    /// area offer cannot pin memory past the budget.</summary>
    private static void RetireReadAheads(long grace)
    {
        ModelId victim;
        while (cxrs_models_retire(Store, grace, &victim) != 0)
            if (!victim.IsNone) Evict(victim);
    }

    /// <summary>Evict idle models, least recently used first, until the zero-reference tail fits the budget.</summary>
    private static void Trim() => Trim(BudgetBytes);

    private static void Trim(long budget)
    {
        for (ModelId victim; !(victim = cxrs_models_over(Store, budget)).IsNone;) Evict(victim);
    }

    /// <summary>Evict the least recently used idle model, for a budget or the recipe table; false when no model is idle.
    /// Game thread, like <see cref="Trim()"/>: its textures are released through <see cref="Evicting"/>.</summary>
    internal static bool EvictLeastRecent()
    {
        ModelId victim = cxrs_models_least_recent(Store);
        if (victim.IsNone) return false;
        Evict(victim);
        return true;
    }

    /// <summary>Let one model go: its id is dead from here on. Its holders are told, then it gives back the reference it held
    /// on its supermodel.</summary>
    private static void Evict(ModelId id)
    {
        ModelId sup;
        if (cxrs_models_evict(Store, id, &sup) == 0) return;
        ModelDef def = Model(id);
        _store.Models[id.Place] = null;
        Left(def);
        if (!sup.IsNone) GiveBack(sup, long.MaxValue);
    }

    /// <summary>The store let go of <paramref name="def"/>: everything here that is about it goes too.</summary>
    private static void Left(ModelDef def)
    {
        NoteResidentMeshes(def, -1);
        Forget(def);
        NotifyEvicting(def);
        def.Super = null;
    }

    /// <summary>An approximate CPU footprint: what the budget is spent on. Vertex, index and key data dominate
    /// by orders of magnitude, so the arrays are measured and the per-object overhead is only estimated. The estimate has room for
    /// the names of any ordinary model; what they take beyond it is added.
    /// Allocation-free: every loop is over an array.</summary>
    private static long Footprint(ModelDef m)
    {
        long n = 512, objects = 512 + 256L * m.Nodes.Length;
        foreach (NodeDef nd in m.Nodes)
        {
            n += 256;
            MeshDef? mesh = nd.Mesh;
            if (mesh != null)
            {
                n += (long)mesh.Positions.Length * 12 + (long)mesh.Normals.Length * 12
                   + (long)mesh.Tangents.Length * 16 + (long)mesh.Colors.Length * 4 + (long)mesh.Room.Length * 4
                   + (long)mesh.Indices.Length * 4 + (long)mesh.Faces.Length * 56;
                for (int i = 0; i < mesh.Uv.Length; i++) n += (long)mesh.Uv[i].Length * 8;
            }
            SkinDef? sk = nd.Skin;
            if (sk != null) n += (long)sk.Weights.Length * 16 + (long)sk.Bones.Length * 4;
            AnimMeshDef? am = nd.AnimMesh;
            if (am != null)
                for (int i = 0; i < am.Positions.Length; i++) n += (long)am.Positions[i].Length * 12;
            AabbDef? ab = nd.Aabb;
            if (ab != null) n += (long)ab.Tree.Length * 44;
            foreach (ControllerTrack c in nd.Controllers) n += (long)c.Times.Length * 4 + (long)c.Values.Length * 4;
        }
        foreach (AnimDef a in m.Anims)
        {
            n += 128 + (long)a.Events.Length * 32;
            objects += 128 + (long)a.Events.Length * 32 + (long)a.Nodes.Length * 96;
            foreach (AnimNode an in a.Nodes)
            {
                n += 96;
                foreach (ControllerTrack c in an.Controllers) n += (long)c.Times.Length * 4 + (long)c.Values.Length * 4;
            }
        }
        return n + Math.Max(0, m.NameBytes - objects);
    }

    // ---- the worker ----

    /// <summary>Background parse workers (2..6 threads, scaling with CPU cores) for the process's life: the store's, which
    /// wait in Rust and come here for each job. Each uses thread-static <see cref="Handles"/>.</summary>
    private static int WorkerCount => Math.Clamp(Environment.ProcessorCount / 2, 2, 6);

    /// <summary>Locate on this thread (the half that may touch the engine), then queue. Returns the job already
    /// in flight for the same name rather than queueing a second read of the same file. Synchronous acquires pass
    /// <paramref name="urgent"/> so they jump ahead of background prefetches.</summary>
    private static Job? Start(string name, bool urgent, out string? why, out bool joined)
    {
        why = null;
        int flying;
        NameBytes bytes = new(name, stackalloc byte[StackNameBytes]);
        fixed (byte* p = bytes)
            flying = cxrs_model_jobs_join(p, bytes.Length, urgent ? 1 : 0);
        joined = flying >= 0;
        if (joined) return _jobs[flying];
        object? token;
        try { token = _source!.Locate(name, out why); }
        catch (Exception e) { token = null; why = e.Message; }
        if (token == null)
        {
            _absent++;
            why ??= "not found";
            Say("not-located", $"ModelCache: {name}: {why}");
            return null;
        }
        if (_refusals.Of(name) is (object Token, string Why) refused)
        {
            if (_source.StillRefused(refused.Token, token))
            {
                cxrs_models_repeat(Store);
                why = refused.Why;
                return null;
            }
            _refusals.Forget(name);
        }
        var j = new Job { Name = name, Token = token, Seat = cxrs_model_jobs_rent() };
        _jobs.Put(j);
        cxrs_model_workers_start(WorkerCount, &ReadJob);
        fixed (byte* p = bytes) cxrs_model_jobs_queue(j.Seat, p, bytes.Length, urgent ? 1 : 0);
        return j;
    }

    /// <summary>For the self-checks: the workers take no job by themselves but while the game thread waits for one, and then one
    /// at a time; or they do as they did again.</summary>
    internal static void ByHand(bool on) => cxrs_model_workers_by_hand(on ? 1 : 0);

    /// <summary>For the self-checks: the next queued job, done on the calling thread. False when none is queued.</summary>
    internal static bool StepWorker() => cxrs_model_workers_step() != 0;

    /// <summary>WORKER: reads and parses the job in <paramref name="seat"/> through <see cref="IModelSource"/> and touches
    /// nothing else: no engine memory, no GL, no store. Nothing is thrown out of here.</summary>
    [UnmanagedCallersOnly]
    private static void ReadJob(int seat)
    {
        Job j = _jobs[seat];
        IModelSource? src = _source;
        try
        {
            if (src == null) j.Why = "the model source was withdrawn";
            else j.Def = src.Parse(j.Token, out j.Why);
        }
        catch (Exception e) { j.Def = null; j.Why = e.Message; }
    }

    // ---- reporting ----

    /// <summary>Resident models, references held and bytes, for the census and the self-checks.</summary>
    internal static int Resident => cxrs_models_resident(Store);
    /// <summary>Parses the worker has finished but nothing has filed yet. The self-checks wait on it;
    /// nothing else reads it.</summary>
    internal static int Finished => cxrs_model_jobs_finished();
    internal static int RefsOf(ModelDef m) => Math.Max(cxrs_models_refs(Store, m.StoreId), 0);
    /// <summary>The cache keeps <paramref name="m"/> and nothing holds a reference to it: no area uses it.</summary>
    internal static bool Idle(ModelDef m) => cxrs_models_refs(Store, m.StoreId) == 0;
    internal static int DepthOf(ModelDef m) => cxrs_models_depth(Store, m.StoreId);
    internal static long Hits => Counts.Hits;
    internal static long Misses => Counts.Misses;
    internal static long Parsed => cxrs_model_jobs_read();
    internal static long Cycles => Counts.Cycles;
    internal static long MissingSupers => Counts.MissingSupers;
    internal static long OverReleases => Counts.OverRelease;
    internal static long Evictions => Counts.Evicted;
    internal static long Renamed => Counts.Renamed;
    internal static long StaleResources => _stale;
    internal static long StaleSources => _staleSource;
    internal static long LoaderDropped => Counts.Unasked;
    internal static long Resynced => _resynced;
    internal static long Recovered => _recovery.Count;
    /// <summary>Log a named refusal, each CAUSE up to <see cref="LogCapPerCause"/> times: a quiet hole is never
    /// the answer, a flood is not either, and one shared budget let the chattiest cause hide the rest.
    /// <para><paramref name="cause"/> is a FIXED string per call site, never the reason text: a reason that
    /// carries a model name or a path would make every model its own cause and the cap meaningless.</para></summary>
    private static void Say(string cause, string line)
    {
        _said.TryGetValue(cause, out int n);
        if (n >= LogCapPerCause) return;
        _said[cause] = n + 1;
        _log?.Always(line);
    }

    private static readonly Dictionary<string, int> _said = new(StringComparer.Ordinal);

    /// <summary>The period line's clause. Cold -- once per report.</summary>
    internal static string Stats(int frames)
    {
        double wait = _waitTicks * 1000.0 / Stopwatch.Frequency;
        CountsRow c = Counts;
        long bytes = cxrs_models_bytes(Store);
        long idleBytes = cxrs_models_idle_bytes(Store);
        string s = $"models resident {Resident} ({bytes >> 20} MiB, {idleBytes >> 20} idle) parsed {Parsed} "
                 + $"hits {c.Hits} misses {c.Misses} waitms {wait.ToString("F1", CultureInfo.InvariantCulture)} evicted {c.Evicted}";
        if (_prefetched + c.OfferHits != 0) s += $" offers {_prefetched + c.OfferHits} (parsed {_prefetched}, already cached {c.OfferHits}, waited-on {_prefetchHits})";
        if (c.Unasked != 0) s += $" unasked {c.Unasked}";
        if (_absent != 0) s += $" absent {_absent}";
        if (c.Repeats != 0) s += $" stillrefused {c.Repeats}";
        if (_recovery.Count != 0) s += $" recovered {_recovery.Count}";
        if (c.Renamed != 0) s += $" namediffer {c.Renamed}";
        if (_stale != 0) s += $" stale {_stale}";
        if (_staleSource != 0) s += $" stalesource {_staleSource}";
        if (_resynced != 0) s += $" resynced {_resynced}";
        if (c.Cycles != 0) s += $" cycles {c.Cycles}";
        if (c.MissingSupers != 0) s += $" nosuper {c.MissingSupers}";
        if (c.OverRelease != 0) s += $" overrelease {c.OverRelease}";
        if (_timeouts != 0) s += $" timeouts {_timeouts}";
        if (_nosource != 0) s += $" nosource {_nosource}";
        s += " " + CensusClause();
        string v = VerifyClause?.Invoke() ?? "";
        return v.Length == 0 ? s : s + " " + v;
    }

    /// <summary>The engine-side comparison (<c>CX.Alloy.ModelVerify</c>), installed only in a session: the one
    /// place this stream reads engine memory, kept out of <c>Alloy/Mdl/</c> so the cache and the parser still
    /// build and run with no client at all. Null off-device, and then there is nothing to report.</summary>
    internal static Func<string>? VerifyClause;
    /// <inheritdoc cref="VerifyClause"/>
    internal static Action? RunVerify;

    /// <summary>The area edge: report the census, then let the resident set back down to its budget. Nothing
    /// here RELEASES a reference -- an object's own destroy does that (ADR 0028 section 3) -- so a model still
    /// held after the edge is a counted number on the line, not something this silently frees. The read-ahead
    /// references ARE dropped: the area that offered them is over.</summary>
    internal static void AreaEdge()
    {
        RetireReadAheads(0);
        int held = cxrs_models_referenced(Store);
        Trim();
        RunVerify?.Invoke();
        CountsRow c = Counts;
        _log?.Info($"[models] resident={Resident} held={held} parsed={Parsed} hits={c.Hits} misses={c.Misses} "
                 + $"waitms={(_waitTicks * 1000.0 / Stopwatch.Frequency).ToString("F1", CultureInfo.InvariantCulture)} "
                 + $"evicted={c.Evicted} {CensusClause()}");
    }

    /// <summary>The resident-set budget in bytes. <see cref="BudgetOverride"/> is for the self-checks ONLY:
    /// a check may not <c>Set</c> a knob, because the knob surface persists a set to the user's real
    /// <c>cx.cfg</c>.</summary>
    private static long BudgetBytes => BudgetOverride ?? ((long)ModelKnobs.Budget.V << 20);
    internal static long? BudgetOverride;
    /// <summary>The source every parse reads through, so a self-check that installs its own can put it back.</summary>
    internal static IModelSource? Source => _source;

    /// <summary>Reset every counter. The self-checks run against a clean slate; nothing else calls it.</summary>
    internal static void ResetCounters()
    {
        cxrs_models_reset_counts(Store);
        cxrs_model_jobs_reset_read();
        _waitTicks = _absent = _timeouts = _nosource = _prefetched = _prefetchHits = _stale = _staleSource = _resynced = 0;
        _recovery = new();
        RestoreResolveCounters(0, 0);
        _said.Clear();
    }
}
