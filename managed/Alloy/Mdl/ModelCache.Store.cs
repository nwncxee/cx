using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The cache's side of its Rust store (<c>rust/cx_ffi/src/alloy/model_store.rs</c>): names, references, eviction
/// order, chains, refusals and the reads on their way are decided there. The parsed models, the source's tokens and the
/// reasons are kept here, under the numbers it gives out.</summary>
public static unsafe partial class ModelCache
{
    private enum Asked : byte { FileFirst, Hit, Miss }
    private enum Gave : byte { Nothing, TooOften, Back }
    private enum Filing : byte { Filed, Already, Full }
    private enum Edge : byte { Done, Leaves, Detached }
    private enum ChainStep : byte { Settled, Ask, TooDeep }
    private enum Link : byte { Linked, Gone, Missed, GaveUp, Cycle }
    private enum Verdict : byte { File, Cancelled, Stale }

    [StructLayout(LayoutKind.Sequential)] private struct HeldRow { public ModelId Id; public byte Unchained; }
    [StructLayout(LayoutKind.Sequential)] private struct ReleasedRow { public ModelId Victim; public Gave Gave; }
    [StructLayout(LayoutKind.Sequential)] private struct FiledRow { public ModelId Id; public Filing Filing; public byte Renamed; }
    [StructLayout(LayoutKind.Sequential)] private struct DoneRow { public int Seat; public Verdict Verdict; public byte Urgent; }
    [StructLayout(LayoutKind.Sequential)]
    private struct CountsRow
    {
        public long Hits, Misses, Evicted, OfferHits, Unasked, OverRelease, Renamed, Cycles, MissingSupers, Repeats, Worn;
    }

    [DllImport("cxrs")] private static extern int cxrs_model_strcasecmp(byte* a, nuint aLen, byte* b, nuint bLen);

    [DllImport("cxrs")] private static extern IntPtr cxrs_models_new();
    [DllImport("cxrs")] private static extern Asked cxrs_models_ask(IntPtr s, byte* name, nuint len, HeldRow* o);
    [DllImport("cxrs")] private static extern int cxrs_models_tick(IntPtr s, long budget);
    [DllImport("cxrs")] private static extern ModelId cxrs_models_find(IntPtr s, byte* name, nuint len);
    [DllImport("cxrs")] private static extern int cxrs_models_take(IntPtr s, byte* name, nuint len, HeldRow* o);
    [DllImport("cxrs")] private static extern int cxrs_models_add_ref(IntPtr s, ModelId id);
    [DllImport("cxrs")] private static extern int cxrs_models_holds(IntPtr s, ModelId id);
    [DllImport("cxrs")] private static extern int cxrs_models_refs(IntPtr s, ModelId id);
    [DllImport("cxrs")] private static extern int cxrs_models_depth(IntPtr s, ModelId id);
    [DllImport("cxrs")] private static extern int cxrs_models_resident(IntPtr s);
    [DllImport("cxrs")] private static extern ModelId cxrs_models_nth(IntPtr s, int i);
    [DllImport("cxrs")] private static extern int cxrs_models_slots(IntPtr s);
    [DllImport("cxrs")] private static extern ModelId cxrs_models_in_slot(IntPtr s, int i);
    [DllImport("cxrs")] private static extern int cxrs_models_referenced(IntPtr s);
    [DllImport("cxrs")] private static extern long cxrs_models_bytes(IntPtr s);
    [DllImport("cxrs")] private static extern long cxrs_models_idle_bytes(IntPtr s);
    [DllImport("cxrs")] private static extern int cxrs_models_unasked(IntPtr s);
    [DllImport("cxrs")] private static extern void cxrs_models_counts(IntPtr s, CountsRow* o);
    [DllImport("cxrs")] private static extern void cxrs_models_reset_counts(IntPtr s);
    [DllImport("cxrs")] private static extern void cxrs_models_file(IntPtr s, byte* name, nuint len, byte* stated, nuint statedLen, long bytes, FiledRow* o);
    [DllImport("cxrs")] private static extern void cxrs_models_release(IntPtr s, ModelId id, long budget, ReleasedRow* o);
    [DllImport("cxrs")] private static extern ModelId cxrs_models_over(IntPtr s, long budget);
    [DllImport("cxrs")] private static extern ModelId cxrs_models_least_recent(IntPtr s);
    [DllImport("cxrs")] private static extern int cxrs_models_evict(IntPtr s, ModelId id, ModelId* sup);
    [DllImport("cxrs")] private static extern int cxrs_models_retire(IntPtr s, long grace, ModelId* victim);
    [DllImport("cxrs")] private static extern Edge cxrs_models_module_edge(IntPtr s, int* at, ModelId* victim);
    [DllImport("cxrs")] private static extern int cxrs_models_reload(IntPtr s, byte* name, nuint len, ModelId* victim);
    [DllImport("cxrs")] private static extern void cxrs_models_clear(IntPtr s);
    [DllImport("cxrs")] private static extern int cxrs_models_unchained(IntPtr s, ModelId id);
    [DllImport("cxrs")] private static extern ChainStep cxrs_models_chain_begin(IntPtr s, ModelId id, int hasSuper, int* slot);
    [DllImport("cxrs")] private static extern void cxrs_models_chain_end(IntPtr s, int slot);
    [DllImport("cxrs")] private static extern Link cxrs_models_link(IntPtr s, ModelId id, ModelId sup);
    [DllImport("cxrs")] private static extern int cxrs_models_offer(IntPtr s, byte* name, nuint len);
    [DllImport("cxrs")] private static extern int cxrs_models_refusal(IntPtr s, byte* name, nuint len);
    [DllImport("cxrs")] private static extern int cxrs_models_refuse(IntPtr s, byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_models_repeat(IntPtr s);
    [DllImport("cxrs")] private static extern int cxrs_models_forgive(IntPtr s, byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_models_forgive_all(IntPtr s);

    [DllImport("cxrs")] private static extern int cxrs_model_workers_start(int n, delegate* unmanaged<int, void> run);
    [DllImport("cxrs")] private static extern void cxrs_model_workers_by_hand(int on);
    [DllImport("cxrs")] private static extern int cxrs_model_workers_step();
    [DllImport("cxrs")] private static extern int cxrs_model_workers_wait(int seat, int limitMs);
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_rent();
    [DllImport("cxrs")] private static extern void cxrs_model_jobs_queue(int seat, byte* name, nuint len, int urgent);
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_join(byte* name, nuint len, int urgent);
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_next_done(DoneRow* o);
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_finished();
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_cancel(byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_model_jobs_abandon();
    [DllImport("cxrs")] private static extern int cxrs_model_jobs_used(int seat);
    [DllImport("cxrs")] private static extern long cxrs_model_jobs_read();
    [DllImport("cxrs")] private static extern void cxrs_model_jobs_reset_read();

    /// <summary>The store, and the models it holds by the place of their id. The game thread's.</summary>
    private sealed class StoreState
    {
        public readonly IntPtr Rust = cxrs_models_new();
        public ModelDef?[] Models = new ModelDef?[256];
    }
    private static readonly StoreState _store = new();
    private static IntPtr Store => _store.Rust;

    private const int StackNameBytes = 128;

    /// <summary>A name as the store takes it: UTF-8, in the caller's room unless it is longer.</summary>
    private readonly ref struct NameBytes
    {
        private readonly ReadOnlySpan<byte> _bytes;
        public NameBytes(string s, Span<byte> room)
            => _bytes = Encoding.UTF8.GetMaxByteCount(s.Length) <= room.Length ? room[..Encoding.UTF8.GetBytes(s, room)] : Encoding.UTF8.GetBytes(s);
        public nuint Length => (nuint)_bytes.Length;
        public ref readonly byte GetPinnableReference() => ref _bytes.GetPinnableReference();
    }

    private static CountsRow Counts
    {
        get { CountsRow c; cxrs_models_counts(Store, &c); return c; }
    }

    private static ModelId Find(string name)
    {
        NameBytes n = new(name, stackalloc byte[StackNameBytes]);
        fixed (byte* p = n) return cxrs_models_find(Store, p, n.Length);
    }

    /// <summary>The model an id of this moment names.</summary>
    private static ModelDef Model(ModelId id) => _store.Models[id.Place]!;

    private static ModelDef Nth(int i) => Model(cxrs_models_nth(Store, i));

    /// <summary>Files <paramref name="m"/> as <paramref name="name"/>, held by its read-ahead so that it stays until its caller
    /// arrives: the engine's <c>BinaryInsertModel</c>.</summary>
    private static FiledRow FileModel(ModelDef m, string name)
    {
        FiledRow row;
        NameBytes n = new(name, stackalloc byte[StackNameBytes]), stated = new(m.Name, stackalloc byte[StackNameBytes]);
        fixed (byte* p = n)
        fixed (byte* q = stated)
            cxrs_models_file(Store, p, n.Length, q, stated.Length, Footprint(m), &row);
        if (row.Filing != Filing.Filed) return row;
        int at = row.Id.Place;
        if (at >= _store.Models.Length) Array.Resize(ref _store.Models, Math.Max(at + 1, _store.Models.Length * 2));
        _store.Models[at] = m;
        m.StoreId = row.Id;
        return row;
    }

    // ---- the reads on their way ----

    /// <summary>One read in flight. The token is whatever the source's main-thread half resolved: nothing in it may point into
    /// engine memory, because the worker reads it.</summary>
    private sealed class Job
    {
        public string Name = "";
        public object Token = null!;
        public ModelDef? Def;
        public string? Why;
        public int Seat;
    }

    /// <summary>Every job by its seat. Only the game thread adds one, and publishes a longer list whole, so a worker finds the
    /// job it was given the seat of in whichever list it sees.</summary>
    private sealed class JobSeats
    {
        private Job?[] _all = new Job?[64];

        public Job this[int seat] => System.Threading.Volatile.Read(ref _all)[seat]!;

        public void Put(Job j)
        {
            Job?[] all = _all;
            if (j.Seat >= all.Length)
            {
                Array.Resize(ref all, Math.Max(j.Seat + 1, all.Length * 2));
                System.Threading.Volatile.Write(ref _all, all);
            }
            all[j.Seat] = j;
        }

        public Job Take(int seat)
        {
            Job j = _all[seat]!;
            _all[seat] = null;
            return j;
        }

        /// <summary>Lets go of the jobs the queues dropped.</summary>
        public void Sweep()
        {
            for (int i = 0; i < _all.Length; i++)
                if (_all[i] != null && cxrs_model_jobs_used(i) == 0) _all[i] = null;
        }

        /// <summary>For the self-checks: those there are.</summary>
        public Job[] All => Array.FindAll(_all, j => j != null)!;
        /// <summary>For the self-checks.</summary>
        public int Count => All.Length;
    }
    private static readonly JobSeats _jobs = new();

    /// <summary>What no model came of, by the number the store remembers the name under: the source is asked whether the file is
    /// still the one refused, so a scene that wants such a model on every frame has it read and parsed once. It lasts as long
    /// as what the cache holds does: a reload of the name, a module edge and a new source each forget it.</summary>
    private sealed class RefusalState
    {
        private readonly List<(object Token, string Why)> _said = new();

        public (object Token, string Why)? Of(string name)
        {
            NameBytes n = new(name, stackalloc byte[StackNameBytes]);
            fixed (byte* p = n)
            {
                int at = cxrs_models_refusal(Store, p, n.Length);
                return at < 0 ? null : _said[at];
            }
        }

        public void Add(string name, object token, string why)
        {
            NameBytes n = new(name, stackalloc byte[StackNameBytes]);
            int at;
            fixed (byte* p = n) at = cxrs_models_refuse(Store, p, n.Length);
            if (at == _said.Count) _said.Add((token, why)); else _said[at] = (token, why);
        }

        public void Forget(string name)
        {
            NameBytes n = new(name, stackalloc byte[StackNameBytes]);
            int at;
            fixed (byte* p = n) at = cxrs_models_forgive(Store, p, n.Length);
            if (at >= 0) _said[at] = default;
        }

        public void ForgetAll()
        {
            cxrs_models_forgive_all(Store);
            _said.Clear();
        }
    }
    private static readonly RefusalState _refusals = new();
}
