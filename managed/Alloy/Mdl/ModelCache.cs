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
    [StructLayout(LayoutKind.Sequential)]
    private struct DelRefOutcome { public byte Valid, OverRelease, BecameIdle, ShouldEvict; }
    [StructLayout(LayoutKind.Sequential)]
    private struct EvictOutcome { public byte Evicted; public int SuperSlot; }
    [StructLayout(LayoutKind.Sequential)]
    private struct BeginChainOutcome { public byte Action; }
    [StructLayout(LayoutKind.Sequential)]
    private struct LinkSuperOutcome { public byte Linked, Cycle; public int Depth; }

    [DllImport("cxrs")] private static extern int cxrs_model_strcasecmp(byte* a, nuint aLen, byte* b, nuint bLen);
    [DllImport("cxrs")] private static extern IntPtr cxrs_model_table_new();
    [DllImport("cxrs")] private static extern void cxrs_model_table_clear(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_model_table_resident(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_model_table_sorted_slot(IntPtr t, int idx);
    [DllImport("cxrs")] private static extern long cxrs_model_table_bytes(IntPtr t);
    [DllImport("cxrs")] private static extern long cxrs_model_table_idle_bytes(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_model_table_loaders(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_model_table_refs(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern int cxrs_model_table_depth(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern int cxrs_model_table_is_live(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern int cxrs_model_table_binary_search(IntPtr t, byte* name, nuint nameLen, int lo, int hi);
    [DllImport("cxrs")] private static extern int cxrs_model_table_insert(IntPtr t, byte* name, nuint nameLen, long bytes, long drip);
    [DllImport("cxrs")] private static extern void cxrs_model_table_acquire_ref(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern void cxrs_model_table_del_ref(IntPtr t, int slot, DelRefOutcome* outRes);
    [DllImport("cxrs")] private static extern void cxrs_model_table_drop_loader_ref(IntPtr t, int slot, DelRefOutcome* outRes);
    [DllImport("cxrs")] private static extern int cxrs_model_table_find_expired_loader(IntPtr t, long drip, long grace);
    [DllImport("cxrs")] private static extern int cxrs_model_table_detach_at(IntPtr t, int sortedIdx);
    [DllImport("cxrs")] private static extern void cxrs_model_table_evict_slot(IntPtr t, int slot, EvictOutcome* outRes);
    [DllImport("cxrs")] private static extern int cxrs_model_table_lru_victim(IntPtr t);
    [DllImport("cxrs")] private static extern void cxrs_model_table_begin_chain(IntPtr t, int slot, BeginChainOutcome* outRes);
    [DllImport("cxrs")] private static extern void cxrs_model_table_end_chain_guard(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern void cxrs_model_table_mark_chain_root(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern int cxrs_model_table_record_chain_miss(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern void cxrs_model_table_link_super(IntPtr t, int slot, int supSlot, LinkSuperOutcome* outRes);

    /// <summary>Verus-verified model index, refcount/loader/detach state, idle LRU, byte totals, and chain guard.</summary>
    private static readonly IntPtr _tbl = cxrs_model_table_new();
    /// <summary>Managed <see cref="ModelDef"/> per native slot index; null while the slot is free.</summary>
    private static readonly List<ModelDef?> _defs = new();
    /// <summary>Slot index by model identity, for <see cref="Release"/> and the binding cache.</summary>
    private static readonly Dictionary<ModelDef, int> _bySlot = new(ReferenceEqualityComparer.Instance);
    private const int StackNameBytes = 128;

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
    /// <summary>Bumped on every source change, stamped on every job: a parse that was in flight across the
    /// change describes bytes from a world that is gone, and is dropped rather than filed.</summary>
    private static int _sourceGen;
    /// <summary><see cref="Pump"/> calls, i.e. frames with a drip: the loader-reference clock.</summary>
    private static long _drip;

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

    private static long _hits, _misses, _parsed, _waitTicks, _evicted, _absent, _cycles, _missingSupers,
                        _overRelease, _timeouts, _nosource, _prefetched, _prefetchHits, _renamed, _stale,
                        _staleSource, _loaderDropped, _offerHits;
    /// <summary>Models a worker refused that the source's game-thread <see cref="IModelSource.Recover"/> read instead.</summary>
    private sealed class RecoveryState { public long Count; }
    private static RecoveryState _recovery = new();
    /// <summary>What no model came of, by name: the source is asked whether the file is still the one refused, so a
    /// scene that wants such a model on every frame has it read and parsed once. It lasts as long as what the cache
    /// holds does: a reload of the name, a module edge and a new source each forget it.</summary>
    private sealed class RefusalState
    {
        public readonly Dictionary<string, (object Token, string Why)> ByName = new(StringComparer.Ordinal);
        /// <summary>Requests answered from <see cref="ByName"/>.</summary>
        public long Repeats;
        /// <summary>For the self-checks only: <see cref="WaitMs"/> in less time than a person would wait.</summary>
        public int? WaitMs;
    }
    private static readonly RefusalState _refusals = new();

    /// <summary>Resident models whose supermodel is still being parsed after a wait for it ran out. That is no miss:
    /// the wait is not repeated, and <see cref="Publish"/> chains them when the supermodel is filed.</summary>
    private sealed class LateChainState { public readonly HashSet<ModelDef> Waiting = new(ReferenceEqualityComparer.Instance); }
    private static readonly LateChainState _lateChain = new();

    /// <summary>Optional foreground I/O priority callbacks bracketed around synchronous <see cref="Load"/> waits
    /// so <c>Alloy/Mdl/</c> stays engine-free while signaling background texture streams to yield disk queue depth.</summary>
    private sealed class SyncWaitHooks { public Action? Enter, Exit; }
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
        _sourceGen++;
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
        int n = Resident;
        ModelDef[]? defs = null;
        if (n > 0)
        {
            defs = new ModelDef[n];
            for (int i = 0; i < n; i++) defs[i] = SortedDef(i);
        }
        cxrs_model_table_clear(_tbl);
        _defs.Clear();
        _bySlot.Clear();
        if (defs != null)
        {
            for (int i = defs.Length - 1; i >= 0; i--)
            {
                ModelDef d = defs[i];
                NoteResidentMeshes(d, -1);
                Forget(d);
                NotifyEvicting(d);
                d.Super = null;
                _evicted++;
            }
        }
        ClearBindings();
        ClearResidentMeshes();
        _refusals.ByName.Clear();
        _lateChain.Waiting.Clear();
        lock (Gate)
        {
            _urgent.Urgent.Clear();
            _queue.Clear();
            _flight.Clear();
            _done.Clear();
            _sourceGen++;   // anything the worker is mid-parse on publishes under the old generation
            Monitor.PulseAll(Gate);
        }
    }

    /// <summary>The module edge: the next module resolves every resref through its own haks and NWSync
    /// manifest, so no model read for the previous one may answer a lookup. Idle models are evicted now; one
    /// still held leaves the name index and is evicted at its last release, so held models are never pulled
    /// from under their objects. Parses in flight are abandoned. Returns (evicted, detached).</summary>
    public static (int Evicted, int Detached) ModuleEdge()
    {
        while (cxrs_model_table_loaders(_tbl) > 0)
        {
            int ls = cxrs_model_table_find_expired_loader(_tbl, _drip, 0);
            if (ls < 0) break;
            DropLoaderRef(ls);
        }
        int evicted = 0, detached = 0;
        for (int i = Resident - 1; i >= 0; i--)
        {
            if (i >= Resident) continue;   // an eviction's supermodel release may shrink the table under us
            int slot = cxrs_model_table_sorted_slot(_tbl, i);
            if (slot < 0) continue;
            if (cxrs_model_table_refs(_tbl, slot) == 0) { EvictSlot(slot); evicted++; continue; }
            if (cxrs_model_table_detach_at(_tbl, i) != 0) detached++;
        }
        _refusals.ByName.Clear();
        _lateChain.Waiting.Clear();
        lock (Gate)
        {
            _urgent.Urgent.Clear();
            _queue.Clear();
            _flight.Clear();
            _done.Clear();
            _sourceGen++;
            Monitor.PulseAll(Gate);
        }
        return (evicted, detached);
    }

    /// <summary>Hot-reload invalidation for one model resref: cancel any pending async parse, evict when idle,
    /// or detach from the sorted index so active references stay valid until released.</summary>
    internal static bool Invalidate(string? resref)
    {
        string? n = Norm(resref);
        if (n == null) return false;
        _refusals.ByName.Remove(n);
        bool removedFlight = false;
        lock (Gate)
        {
            if (_flight.TryGetValue(n, out Job? fj))
            {
                fj.Cancelled = true;
                _flight.Remove(n);
                removedFlight = true;
            }
            if (_urgent.Urgent.Count > 0)
            {
                int uCount = _urgent.Urgent.Count;
                for (int k = 0; k < uCount; k++)
                {
                    Job job = _urgent.Urgent.Dequeue();
                    if (!string.Equals(job.Name, n, StringComparison.Ordinal)) _urgent.Urgent.Enqueue(job);
                    else { job.Cancelled = true; removedFlight = true; }
                }
            }
            if (_queue.Count > 0)
            {
                int qCount = _queue.Count;
                for (int k = 0; k < qCount; k++)
                {
                    Job job = _queue.Dequeue();
                    if (!string.Equals(job.Name, n, StringComparison.Ordinal)) _queue.Enqueue(job);
                    else { job.Cancelled = true; removedFlight = true; }
                }
            }
            if (_done.Count > 0)
            {
                int count = _done.Count;
                for (int k = 0; k < count; k++)
                {
                    Job job = _done.Dequeue();
                    if (!string.Equals(job.Name, n, StringComparison.Ordinal)) _done.Enqueue(job);
                    else { job.Cancelled = true; removedFlight = true; }
                }
            }
        }
        int i = BinarySearchModel(n, 0, Resident - 1);
        if (i < 0) return removedFlight;
        int slot = cxrs_model_table_sorted_slot(_tbl, i);
        if (slot < 0) return removedFlight;
        // Drop any prefetch/loader reference first so a loader-only slot evicts rather than detaching permanently.
        DropLoaderRef(slot);
        if (cxrs_model_table_is_live(_tbl, slot) == 0) return true;
        i = BinarySearchModel(n, 0, Resident - 1);
        if (i < 0) return true;
        slot = cxrs_model_table_sorted_slot(_tbl, i);
        if (slot < 0) return true;
        if (cxrs_model_table_refs(_tbl, slot) == 0) EvictSlot(slot);
        else cxrs_model_table_detach_at(_tbl, i);
        return true;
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
                ModelDef d = SortedDef(i);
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
    {
        if (model == null || !_bySlot.TryGetValue(model, out int slot)) return false;
        if (cxrs_model_table_is_live(_tbl, slot) == 0) return false;
        cxrs_model_table_acquire_ref(_tbl, slot);
        return true;
    }

    private static int EncodeName(string s, Span<byte> stack, out byte[]? rented)
    {
        int max = Encoding.UTF8.GetMaxByteCount(s.Length);
        if (max <= stack.Length)
        {
            rented = null;
            return Encoding.UTF8.GetBytes(s.AsSpan(), stack);
        }
        rented = Encoding.UTF8.GetBytes(s);
        return rented.Length;
    }

    private static ModelDef SortedDef(int i) => _defs[cxrs_model_table_sorted_slot(_tbl, i)]!;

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
        Span<byte> sa = stackalloc byte[StackNameBytes];
        Span<byte> sb = stackalloc byte[StackNameBytes];
        int na = EncodeName(a, sa, out byte[]? ra);
        int nb = EncodeName(b, sb, out byte[]? rb);
        fixed (byte* pa = ra == null ? sa : ra.AsSpan())
        fixed (byte* pb = rb == null ? sb : rb.AsSpan())
            return cxrs_model_strcasecmp(pa, (nuint)na, pb, (nuint)nb);
    }

    /// <summary>The engine's <c>BinarySearchModel(name, lo, hi)</c>: the index of the slot whose name matches,
    /// or -1. Inclusive bounds, as the engine's are.</summary>
    internal static int BinarySearchModel(string name, int lo, int hi)
    {
        Span<byte> buf = stackalloc byte[StackNameBytes];
        int len = EncodeName(name, buf, out byte[]? rented);
        fixed (byte* p = rented == null ? buf : rented.AsSpan())
            return cxrs_model_table_binary_search(_tbl, p, (nuint)len, lo, hi);
    }

    /// <summary>The engine's <c>BinaryInsertModel</c>: inserts <paramref name="m"/> in sorted order carrying a
    /// loader reference so a read-ahead cannot be evicted before its caller arrives.</summary>
    internal static void InsertModel(ModelDef m)
    {
        Span<byte> buf = stackalloc byte[StackNameBytes];
        int len = EncodeName(m.Name, buf, out byte[]? rented);
        int slot;
        fixed (byte* p = rented == null ? buf : rented.AsSpan())
            slot = cxrs_model_table_insert(_tbl, p, (nuint)len, Footprint(m), _drip);
        if (slot < 0) return;
        while (_defs.Count <= slot) _defs.Add(null);
        _defs[slot] = m;
        _bySlot[m] = slot;
        NoteResidentMeshes(m, 1);
    }

    /// <summary>The model named <paramref name="resref"/> if it is resident, WITHOUT taking a reference: the
    /// engine's <c>BinaryFindModel</c>. Its supermodel chain is resolved once <see cref="Acquire"/> or
    /// <see cref="Resolve"/> has needed it.</summary>
    public static ModelDef? FindModel(string? resref)
    {
        string? n = Norm(resref);
        if (n == null) return null;
        int i = BinarySearchModel(n, 0, Resident - 1);
        return i < 0 ? null : SortedDef(i);
    }

    /// <summary>True while <paramref name="model"/> is still held in the table (including slots detached from
    /// lookup after <see cref="Invalidate"/>).</summary>
    public static bool Holds(ModelDef? model) => model != null && _bySlot.ContainsKey(model);

    /// <summary>Snapshot every resident model currently in the sorted name index. Main thread.</summary>
    public static ModelDef[] SnapshotResident()
    {
        Drain();
        int n = Resident;
        if (n <= 0) return Array.Empty<ModelDef>();
        var list = new ModelDef[n];
        for (int i = 0; i < n; i++) list[i] = SortedDef(i);
        return list;
    }

    // ---- refcounts ----

    /// <summary>The engine's <c>Model::DelRef</c>, minus the delete: zero references means idle, not dead.</summary>
    private static void DelRefSlot(int slot)
    {
        DelRefOutcome res;
        cxrs_model_table_del_ref(_tbl, slot, &res);
        if (res.OverRelease != 0)
        {
            string name = (uint)slot < (uint)_defs.Count && _defs[slot] != null ? _defs[slot]!.Name : "?";
            _overRelease++;
            Say("overrelease", $"ModelCache: {name} released with no reference held -- the release is dropped");
            return;
        }
        if (res.ShouldEvict != 0) EvictSlot(slot);
    }

    /// <summary>Drop one reference taken by <see cref="Acquire"/>. Trims the resident set afterwards, which is
    /// what makes "released by refcount on an area change" give the memory back and not just the reference.</summary>
    public static void Release(ModelDef model)
    {
        if (model == null) return;
        if (!_bySlot.TryGetValue(model, out int slot))
        {
            _overRelease++;
            Say("orphan-release", $"ModelCache: {model.Name} released but is not in the table -- the release is dropped");
            return;
        }
        DelRefSlot(slot);
        Trim();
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
        Drain();
        int i = BinarySearchModel(n, 0, Resident - 1);
        if (i < 0)
        {
            _misses++;
            if (!Load(n, out why)) return null;
            i = BinarySearchModel(n, 0, Resident - 1);
            if (i < 0) { why = "parsed, but the table does not hold it"; return null; }
        }
        else _hits++;
        int slot = cxrs_model_table_sorted_slot(_tbl, i);
        ModelDef def = _defs[slot]!;
        cxrs_model_table_acquire_ref(_tbl, slot);
        Chain(slot);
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
        if (BinarySearchModel(n, 0, Resident - 1) >= 0) { _offerHits++; return; }
        if (Start(n, out _, urgent: urgent) != null) _prefetched++;
    }

    /// <summary>File every parse the worker finished, read ahead for the supermodels they named, retire the
    /// read-aheads nothing asked for, and trim. Cheap when nothing finished: one lock and one count. Called
    /// from the frame drip and from every <see cref="Acquire"/>.</summary>
    public static void Pump()
    {
        _drip++;
        Drain();
        RetireLoaderRefs();
        Trim();
    }

    /// <summary>Just the publish half of <see cref="Pump"/>: what an <see cref="Acquire"/> needs, without the
    /// drip clock or a trim that could evict the very read-ahead it is about to take.</summary>
    private static void Drain()
    {
        while (true)
        {
            Job? j;
            lock (Gate) j = _done.Count > 0 ? _done.Dequeue() : null;
            if (j == null) return;
            Publish(j);
        }
    }

    /// <summary>One finished job onto the table, then the read-ahead for its supermodel. The insert comes
    /// BEFORE the chain is resolved, as <c>Model::Model</c> has it, so a cycle finds the half-built model
    /// instead of recursing.</summary>
    private static void Publish(Job j)
    {
        lock (Gate) if (_flight.TryGetValue(j.Name, out Job? f) && ReferenceEquals(f, j)) _flight.Remove(j.Name);
        if (j.Published) return;
        j.Published = true;
        if (j.Cancelled || j.Gen != _sourceGen)
        {
            if (!j.Cancelled)
            {
                _staleSource++;
                Say("stale-source", $"ModelCache: {j.Name}: parsed against a source that has since been replaced -- dropped");
            }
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
            _refusals.ByName[j.Name] = (j.Token, j.Why ?? "no model");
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
        if (BinarySearchModel(j.Name, 0, Resident - 1) >= 0) return;   // two jobs raced; the first one won
        // Filed under the resref that was ASKED for. A model file whose internal name disagrees is what the
        // engine logs as "Model Names Differ" (@0x44c5f0) and then keeps the FILE's name for, so every later
        // lookup of the requested resref misses and re-reads it. CX keys on the request and counts the gap.
        string inner = j.Def.Name;
        if (inner.Length != 0 && Strcasecmp(inner, j.Name) != 0)
        {
            _renamed++;
            Say("name-differs", $"ModelCache: model names differ: the file says {inner}, it was asked for as "
                              + $"{j.Name} -- filed under {j.Name}");
        }
        j.Def.Name = j.Name;
        InsertModel(j.Def);
        if (j.Def.SuperName.Length != 0) Prefetch(j.Def.SuperName, urgent: j.Urgent);
        ChainWaiting(j.Name);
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
        Job? j = Start(name, out why, urgent: true);
        if (j == null) return false;
        int limit = _refusals.WaitMs ?? WaitMs;
        lock (Gate)
            if (j.Late && !j.Finished)
            {
                why = $"the parse worker has had it for more than {limit} ms";
                return false;
            }
        if (j.Queued) _prefetchHits++;
        long t0 = Stopwatch.GetTimestamp();
        bool ok;
        _syncWait.Enter?.Invoke();
        try
        {
            lock (Gate)
            {
                long deadline = Environment.TickCount64 + limit;
                while (!j.Finished)
                {
                    int left = (int)(deadline - Environment.TickCount64);
                    if (left <= 0) break;
                    Monitor.Wait(Gate, left);
                }
                ok = j.Finished;
                j.Late = !ok;
            }
        }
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
        Publish(j);
        if (BinarySearchModel(name, 0, Resident - 1) >= 0) return true;
        why = j.Why ?? "the parse produced no model";
        return false;
    }

    // ---- supermodel chains ----

    /// <summary>Resolve <paramref name="slot"/>'s supermodel chain via the verified cycle/depth guard in
    /// <see cref="_tbl"/>, latching only on a settled answer so transient misses retry.</summary>
    private static void Chain(int slot)
    {
        if ((uint)slot >= (uint)_defs.Count || _defs[slot] is not ModelDef def) return;
        string sup = def.SuperName;
        if (Norm(sup) == null)
        {
            cxrs_model_table_mark_chain_root(_tbl, slot);
            return;
        }
        BeginChainOutcome beg;
        cxrs_model_table_begin_chain(_tbl, slot, &beg);
        if (beg.Action == 0) return;
        if (beg.Action == 2)
        {
            _cycles++;
            Say("chain-cap", $"ModelCache: {def.Name}: supermodel chain deeper than {MaxChain} -- cut at {sup}");
            return;
        }
        ModelDef? super;
        try { super = Acquire(sup); }
        finally { cxrs_model_table_end_chain_guard(_tbl, slot); }
        if (cxrs_model_table_is_live(_tbl, slot) == 0 || (uint)slot >= (uint)_defs.Count || !ReferenceEquals(_defs[slot], def))
            return;
        if (super == null && StillComing(sup))
        {
            _lateChain.Waiting.Add(def);
            return;
        }
        if (super == null)
        {
            _missingSupers++;
            bool latched = cxrs_model_table_record_chain_miss(_tbl, slot) != 0;
            Say("nosuper", $"ModelCache: {def.Name}: supermodel {sup} did not load -- its animations are "
                         + (latched ? "unavailable" : "unavailable for now; the next acquire retries"));
            return;
        }
        if (!_bySlot.TryGetValue(super, out int supSlot))
        {
            cxrs_model_table_mark_chain_root(_tbl, slot);
            Release(super);
            return;
        }
        LinkSuperOutcome lk;
        cxrs_model_table_link_super(_tbl, slot, supSlot, &lk);
        if (lk.Cycle != 0)
        {
            _cycles++;
            Say("cycle", $"ModelCache: {def.Name}: supermodel {sup} closes a cycle -- the link is cut");
            Release(super);
            return;
        }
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
        if (_lateChain.Waiting.Remove(def)) RefreshBelow(slot, def);
    }

    /// <summary>A wait for the model ran out and its parse has not been filed yet: neither there nor refused.</summary>
    private static bool StillComing(string name)
    {
        lock (Gate) return Norm(name) is string n && _flight.TryGetValue(n, out Job? j) && j.Late;
    }

    /// <summary>Chain the models that waited for <paramref name="super"/>, which has just been filed.</summary>
    private static void ChainWaiting(string super)
    {
        if (_lateChain.Waiting.Count == 0) return;
        foreach (ModelDef def in new List<ModelDef>(_lateChain.Waiting))
            if (Norm(def.SuperName) == super) EnsureChained(def);
    }

    /// <summary>What the models chained to <paramref name="super"/> took from it before its own chain was there, taken
    /// again: depth, node numbers and resolved animations, down to the last of them.</summary>
    private static void RefreshBelow(int superSlot, ModelDef super)
    {
        for (int slot = 0; slot < _defs.Count; slot++)
        {
            if (_defs[slot] is not ModelDef def || !ReferenceEquals(def.Super, super)) continue;
            LinkSuperOutcome lk;
            cxrs_model_table_link_super(_tbl, slot, superSlot, &lk);
            MdlNodes.Resync(def, super);
            ForgetResolution(def);
            RefreshBelow(slot, def);
        }
    }

    /// <summary>Models whose node numbers were re-keyed off their supermodel. On the period line because a
    /// zero here with chained models present would mean the part trees are numbering off file order.</summary>
    private static long _resynced;

    /// <summary>Resolve the chain of <paramref name="model"/> if the cache owns it. What keeps a
    /// <see cref="FindModel"/> or read-ahead handle from memoising a chain-less animation set.</summary>
    private static void EnsureChained(ModelDef model)
    {
        if (_bySlot.TryGetValue(model, out int slot)) Chain(slot);
    }

    // ---- the resident set ----

    /// <summary>Drop the read-ahead reference of anything nothing has asked for in
    /// <see cref="LoaderGraceDrips"/> drips so an unused area offer cannot pin memory past the budget.</summary>
    private static void RetireLoaderRefs()
    {
        while (cxrs_model_table_loaders(_tbl) > 0)
        {
            int slot = cxrs_model_table_find_expired_loader(_tbl, _drip, LoaderGraceDrips);
            if (slot < 0) break;
            DropLoaderRef(slot);
        }
    }

    /// <summary>Give up one read-ahead's own reference.</summary>
    private static void DropLoaderRef(int slot)
    {
        DelRefOutcome res;
        cxrs_model_table_drop_loader_ref(_tbl, slot, &res);
        if (res.Valid == 0) return;
        _loaderDropped++;
        if (res.ShouldEvict != 0) EvictSlot(slot);
    }

    /// <summary>Evict idle models, least recently used first, until the zero-reference tail fits the budget.</summary>
    private static void Trim()
    {
        long cap = BudgetBytes;
        while (cxrs_model_table_idle_bytes(_tbl) > cap)
        {
            int victim = cxrs_model_table_lru_victim(_tbl);
            if (victim < 0) break;
            EvictSlot(victim);
        }
    }

    /// <summary>Evict the least recently used idle model, for a budget or the recipe table; false when no model is idle.
    /// Game thread, like <see cref="Trim"/>: its textures are released through <see cref="Evicting"/>.</summary>
    internal static bool EvictLeastRecent()
    {
        int victim = cxrs_model_table_lru_victim(_tbl);
        if (victim < 0) return false;
        EvictSlot(victim);
        return true;
    }

    /// <summary>Let one model go: remove from <see cref="_tbl"/>, notify <see cref="Evicting"/> and drop its
    /// bindings, then release the reference it held on its supermodel.</summary>
    private static void EvictSlot(int slot)
    {
        EvictOutcome ev;
        cxrs_model_table_evict_slot(_tbl, slot, &ev);
        if (ev.Evicted == 0) return;
        ModelDef? def = (uint)slot < (uint)_defs.Count ? _defs[slot] : null;
        if ((uint)slot < (uint)_defs.Count) _defs[slot] = null;
        if (def != null)
        {
            _bySlot.Remove(def);
            _lateChain.Waiting.Remove(def);
            NoteResidentMeshes(def, -1);
            Forget(def);
            NotifyEvicting(def);
            def.Super = null;
        }
        if (ev.SuperSlot >= 0) DelRefSlot(ev.SuperSlot);
        _evicted++;
    }

    /// <summary>An approximate CPU footprint: what the budget is spent on. Vertex, index and key data dominate
    /// by orders of magnitude, so the arrays are measured and the per-object overhead is only estimated.
    /// Allocation-free: every loop is over an array.</summary>
    private static long Footprint(ModelDef m)
    {
        long n = 512;
        foreach (NodeDef nd in m.Nodes)
        {
            n += 256;
            MeshDef? mesh = nd.Mesh;
            if (mesh != null)
            {
                n += (long)mesh.Positions.Length * 12 + (long)mesh.Normals.Length * 12
                   + (long)mesh.Tangents.Length * 16 + (long)mesh.Colors.Length * 4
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
            foreach (AnimNode an in a.Nodes)
            {
                n += 96;
                foreach (ControllerTrack c in an.Controllers) n += (long)c.Times.Length * 4 + (long)c.Values.Length * 4;
            }
        }
        return n;
    }

    // ---- the worker ----

    private static readonly object Gate = new();
    private sealed class UrgentQueueState { public readonly Queue<Job> Urgent = new(); }
    private static readonly UrgentQueueState _urgent = new();
    private static readonly Queue<Job> _queue = new();
    private static readonly Queue<Job> _done = new();
    private static readonly Dictionary<string, Job> _flight = new(StringComparer.Ordinal);
    /// <summary>Background parse workers (2..4 threads, scaling with CPU cores) for the process's life. Blocked on
    /// <see cref="Gate"/> when idle; each worker uses thread-static <see cref="Handles"/>.</summary>
    private static int WorkerCount => Math.Clamp(Environment.ProcessorCount / 2, 2, 6);
    private static Thread[]? _workers;

    /// <summary>One parse in flight. The token is whatever the source's main-thread half resolved: nothing in
    /// it may point into engine memory, because the worker reads it.</summary>
    private sealed class Job
    {
        public string Name = "";
        public object Token = null!;
        public ModelDef? Def;
        public string? Why;
        /// <summary>The source generation this job was queued under (see <see cref="_sourceGen"/>).</summary>
        public int Gen;
        /// <summary>True once a read-ahead queued it, so a later wait counts as a read-ahead HIT rather than a
        /// cold miss.</summary>
        public bool Queued;
        /// <summary>Set by the one <see cref="Publish"/> that files it: the waiter and the pump race.</summary>
        public bool Published;
        /// <summary>The worker is done with it. Guarded by <see cref="Gate"/> and announced with a pulse, so a
        /// waiter needs no per-job event to dispose (and none to leak).</summary>
        public bool Finished;
        /// <summary>A waiter gave up on it, so no other waits: one slow parse holds the game thread once. The pump files
        /// the model when it comes. Guarded by <see cref="Gate"/>.</summary>
        public bool Late;
        /// <summary>Set under <see cref="Gate"/> once a worker dequeues the job so urgent promotion of an already
        /// queued prefetch never parses the same job twice.</summary>
        public bool Claimed;
        /// <summary>Set by <see cref="Invalidate"/> so an in-flight parse cannot overwrite a fresh reload.</summary>
        public volatile bool Cancelled;
        /// <summary>True when queued on the urgent lane so its supermodel prefetch inherits urgency on publish.</summary>
        public bool Urgent;
    }

    /// <summary>Locate on this thread (the half that may touch the engine), then queue. Returns the job already
    /// in flight for the same name rather than queueing a second read of the same file. Synchronous acquires pass
    /// <paramref name="urgent"/> so they jump ahead of background prefetches.</summary>
    private static Job? Start(string name, out string? why, bool urgent = false)
    {
        why = null;
        lock (Gate)
        {
            if (_flight.TryGetValue(name, out Job? already))
            {
                already.Queued = true;
                if (urgent && !already.Urgent)
                {
                    already.Urgent = true;
                    if (!already.Claimed && !already.Finished)
                    {
                        _urgent.Urgent.Enqueue(already);
                        Monitor.PulseAll(Gate);
                    }
                }
                return already;
            }
        }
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
        if (_refusals.ByName.TryGetValue(name, out (object Token, string Why) refused))
        {
            if (_source.StillRefused(refused.Token, token))
            {
                _refusals.Repeats++;
                why = refused.Why;
                return null;
            }
            _refusals.ByName.Remove(name);
        }
        var j = new Job { Name = name, Token = token, Gen = _sourceGen, Urgent = urgent };
        lock (Gate)
        {
            _flight[name] = j;
            if (urgent) _urgent.Urgent.Enqueue(j);
            else _queue.Enqueue(j);
            if (_workers == null)
            {
                int n = WorkerCount;
                _workers = new Thread[n];
                for (int i = 0; i < n; i++)
                {
                    _workers[i] = new Thread(WorkerLoop) { IsBackground = true, Name = $"cx-model-{i}" };
                    _workers[i].Start();
                }
            }
            Monitor.PulseAll(Gate);
        }
        return j;
    }

    /// <summary>The parse thread. Reads and parses through <see cref="IModelSource"/> and touches nothing
    /// else: no engine memory, no GL, no table.</summary>
    private static void WorkerLoop()
    {
        while (true)
        {
            Job j;
            lock (Gate)
            {
                while (true)
                {
                    while (_urgent.Urgent.Count == 0 && _queue.Count == 0) Monitor.Wait(Gate);
                    j = _urgent.Urgent.Count > 0 ? _urgent.Urgent.Dequeue() : _queue.Dequeue();
                    if (j.Claimed) continue;
                    j.Claimed = true;
                    break;
                }
            }
            IModelSource? src = _source;
            try
            {
                if (j.Cancelled) j.Why = "cancelled";
                else if (src == null) j.Why = "the model source was withdrawn";
                else j.Def = src.Parse(j.Token, out j.Why);
            }
            catch (Exception e) { j.Def = null; j.Why = e.Message; }
            Interlocked.Increment(ref _parsed);
            lock (Gate)
            {
                _done.Enqueue(j);
                j.Finished = true;
                Monitor.PulseAll(Gate);
            }
        }
    }

    // ---- reporting ----

    /// <summary>Resident models, references held and bytes, for the census and the self-checks.</summary>
    internal static int Resident => cxrs_model_table_resident(_tbl);
    /// <summary>Parses the worker has finished but nothing has filed yet. The self-checks wait on it;
    /// nothing else reads it.</summary>
    internal static int Finished { get { lock (Gate) return _done.Count; } }
    internal static int RefsOf(ModelDef m) => _bySlot.TryGetValue(m, out int slot) ? cxrs_model_table_refs(_tbl, slot) : 0;
    /// <summary>The cache keeps <paramref name="m"/> and nothing holds a reference to it: no area uses it.</summary>
    internal static bool Idle(ModelDef m) => _bySlot.TryGetValue(m, out int slot) && cxrs_model_table_refs(_tbl, slot) == 0;
    internal static int DepthOf(ModelDef m) => _bySlot.TryGetValue(m, out int slot) ? cxrs_model_table_depth(_tbl, slot) : -1;
    internal static long Hits => _hits;
    internal static long Misses => _misses;
    internal static long Parsed => _parsed;
    internal static long Cycles => _cycles;
    internal static long MissingSupers => _missingSupers;
    internal static long OverReleases => _overRelease;
    internal static long Evictions => _evicted;
    internal static long Renamed => _renamed;
    internal static long StaleResources => _stale;
    internal static long StaleSources => _staleSource;
    internal static long LoaderDropped => _loaderDropped;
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
        long bytes = cxrs_model_table_bytes(_tbl);
        long idleBytes = cxrs_model_table_idle_bytes(_tbl);
        string s = $"models resident {Resident} ({bytes >> 20} MiB, {idleBytes >> 20} idle) parsed {_parsed} "
                 + $"hits {_hits} misses {_misses} waitms {wait.ToString("F1", CultureInfo.InvariantCulture)} evicted {_evicted}";
        if (_prefetched + _offerHits != 0) s += $" offers {_prefetched + _offerHits} (parsed {_prefetched}, already cached {_offerHits}, waited-on {_prefetchHits})";
        if (_loaderDropped != 0) s += $" unasked {_loaderDropped}";
        if (_absent != 0) s += $" absent {_absent}";
        if (_refusals.Repeats != 0) s += $" stillrefused {_refusals.Repeats}";
        if (_recovery.Count != 0) s += $" recovered {_recovery.Count}";
        if (_renamed != 0) s += $" namediffer {_renamed}";
        if (_stale != 0) s += $" stale {_stale}";
        if (_staleSource != 0) s += $" stalesource {_staleSource}";
        if (_resynced != 0) s += $" resynced {_resynced}";
        if (_cycles != 0) s += $" cycles {_cycles}";
        if (_missingSupers != 0) s += $" nosuper {_missingSupers}";
        if (_overRelease != 0) s += $" overrelease {_overRelease}";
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
        while (cxrs_model_table_loaders(_tbl) > 0)
        {
            int ls = cxrs_model_table_find_expired_loader(_tbl, _drip, 0);
            if (ls < 0) break;
            DropLoaderRef(ls);
        }
        int held = 0;
        int n = Resident;
        for (int i = 0; i < n; i++)
        {
            int slot = cxrs_model_table_sorted_slot(_tbl, i);
            if (slot >= 0 && cxrs_model_table_refs(_tbl, slot) > 0) held++;
        }
        Trim();
        RunVerify?.Invoke();
        _log?.Info($"[models] resident={Resident} held={held} parsed={_parsed} hits={_hits} misses={_misses} "
                 + $"waitms={(_waitTicks * 1000.0 / Stopwatch.Frequency).ToString("F1", CultureInfo.InvariantCulture)} "
                 + $"evicted={_evicted} {CensusClause()}");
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
        _hits = _misses = _parsed = _waitTicks = _evicted = _absent = _cycles = _missingSupers = 0;
        _overRelease = _timeouts = _nosource = _prefetched = _prefetchHits = _renamed = _stale = _offerHits = 0;
        _staleSource = _loaderDropped = _resynced = 0;
        _recovery = new();
        _refusals.Repeats = 0;
        RestoreResolveCounters(0, 0);
        _said.Clear();
        _drip = 0;
    }
}
